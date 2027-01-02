use super::ask;
use quickthorn_api::{
    Command, ConflictPolicy, Query, QueryResult, TransferInterpretation, TransferOperation,
    TransferRefusal,
};
use quickthorn_vfs::{
    Capabilities, ListOptions, ListingStream, Metadata, VPath, VfsError, VfsProvider, WriteHandle,
    WriteOptions,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

fn path(s: &str) -> VPath {
    VPath::parse(s).unwrap()
}

struct BlockingProvider {
    inner: Arc<quickthorn_testkit::FakeVfs>,
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
    block_once: AtomicBool,
}
impl VfsProvider for BlockingProvider {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            metadata_no_follow: false,
            read_bounded_no_follow: false,
            ..self.inner.capabilities()
        }
    }
    fn list(&self, p: &VPath, opts: ListOptions) -> Result<ListingStream, VfsError> {
        self.inner.list(p, opts)
    }
    fn metadata(&self, p: &VPath) -> Result<Metadata, VfsError> {
        if p == &path("/blocked") && self.block_once.swap(false, Ordering::AcqRel) {
            self.entered.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(15))
                .expect("test releases provider");
        }
        self.inner.metadata(p)
    }
    fn write(&self, p: &VPath, opts: WriteOptions) -> Result<WriteHandle, VfsError> {
        self.inner.write(p, opts)
    }
}

#[test]
fn transfer_confirmation_blocked_provider_keeps_actual_ask_and_job_progress_usable() {
    blocked_provider(false);
}

#[test]
fn transfer_confirmation_blocked_provider_keeps_async_ipc_and_job_progress_usable() {
    blocked_provider(true);
}

fn blocked_provider(asynchronous: bool) {
    let root = tempfile::tempdir().unwrap();
    let stores = tempfile::tempdir().unwrap();
    let state = Arc::new(crate::test_support::open_isolated(
        root.path(),
        stores.path(),
    ));
    let vfs = Arc::new(
        quickthorn_testkit::FakeVfs::builder()
            .dir("/src")
            .file("/src/a", 3)
            .dir("/out")
            .dir("/blocked")
            .build(),
    );
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let provider = Arc::new(BlockingProvider {
        inner: vfs.clone(),
        entered: entered_tx,
        release: Mutex::new(release_rx),
        block_once: AtomicBool::new(true),
    });
    let mut mounts = quickthorn_vfs::MountTable::new();
    mounts.mount(VPath::root(), provider.clone());
    let mut workspace =
        quickthorn_core::Workspace::new(mounts, path("/src"), path("/out")).unwrap();
    while !workspace
        .column(quickthorn_core::PaneSide::Left)
        .active()
        .file()
        .unwrap()
        .session()
        .is_complete()
    {
        std::thread::yield_now();
    }
    workspace.select_all().unwrap();
    let queue = tempfile::tempdir().unwrap();
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            provider,
            quickthorn_ops::ProviderIdentity::new("fake:desktop-transfer-validation"),
            quickthorn_ops::Journal::open(queue.path().join("queue.jsonl")).unwrap(),
            workspace.job_event_sink(),
        )
        .unwrap(),
    );
    workspace.attach_engine(engine.clone());
    state.with_workspace(|ws, _, _| *ws = workspace);
    let capture = match ask(
        &state,
        Query::PrepareTransfer {
            operation: TransferOperation::Copy,
            same_folder: false,
        },
    )
    .unwrap()
    {
        QueryResult::TransferDraft(draft) => draft.capture,
        other => panic!("unexpected {other:?}"),
    };
    let validation_state = state.clone();
    let validation = std::thread::spawn(move || {
        let command = Command::ConfirmTransfer {
            options: Default::default(),
            alias_expectation: None,
            capture,
            destination: "/blocked".into(),
            interpretation: TransferInterpretation::Directory,
        };
        if asynchronous {
            tauri::async_runtime::block_on(super::dispatch_async(&validation_state, command))
        } else {
            super::dispatch(&validation_state, command)
        }
    });
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("real ask enters blocking metadata");

    let query_state = state.clone();
    let (completed_tx, completed_rx) = mpsc::channel();
    let query = std::thread::spawn(move || {
        let workspace = ask(&query_state, Query::Workspace);
        let queue = ask(&query_state, Query::QueueSummary);
        let busy = ask(
            &query_state,
            Query::ValidateTransfer {
                alias_expectation: None,
                capture,
                destination: "/out/new".into(),
            },
        );
        completed_tx.send((workspace, queue, busy)).unwrap();
    });
    // The separate real queue worker must land its domain effect while the
    // dialog's provider syscall is blocked.
    let id = engine
        .submit(quickthorn_ops::JobSpec::new(
            quickthorn_ops::JobRequest::CreateFile {
                path: path("/out/progress"),
            },
            ConflictPolicy::Fail,
        ))
        .unwrap();
    assert_eq!(engine.wait(id), Some(quickthorn_api::JobState::Completed));
    assert!(vfs.metadata(&path("/out/progress")).is_ok());
    let completed = completed_rx.recv_timeout(Duration::from_secs(5));
    release_tx.send(()).unwrap();
    query.join().unwrap();
    let result = validation
        .join()
        .unwrap()
        .unwrap()
        .expect("typed confirmation result");
    let (workspace, queue, busy) =
        completed.expect("workspace and queue queries finish before provider release");
    assert!(matches!(workspace, Ok(QueryResult::Workspace(_))));
    assert!(matches!(queue, Ok(QueryResult::QueueSummary(_))));
    assert!(
        matches!(busy, Ok(QueryResult::TransferValidation(v)) if v.refusal == Some(TransferRefusal::Busy))
    );
    assert!(
        matches!(result, QueryResult::TransferConfirmation(v) if v.job.is_none() && v.validation.refusal == Some(TransferRefusal::StaleCapture))
    );
}
