//! Terminal-outcome reconciliation of the marks an operation was submitted
//! with (`selection-model` / `workspace-session`, change
//! `pane-operation-reconciliation`).
//!
//! Everything here is driven the way a frontend drives it: marks are set with
//! `select.toggle_at` through the command registry, jobs are submitted with
//! `Command::SubmitJob` / `file.copy`, job state is read with `Query::Job`,
//! and the reconciled marks are read back through `Query::ListWindow` — the
//! panel poll that reconciliation actually hangs off. Nothing here reaches
//! into `quickthorn_ops::Engine` after construction.
//!
//! Two deliberate exceptions to "read through the wire", both so a test can
//! observe one thing at a time:
//!
//! - view positions for `select.toggle_at` are read through
//!   [`quickthorn_core::Tab::query_window`] directly, because `Query::ListWindow`
//!   reconciles as a side effect and a test that marked a row through it
//!   could not then prove *when* reconciliation ran;
//! - [`quickthorn_core::Workspace::reconcile_completed_operations`] is called
//!   directly where a test asserts on the report rather than on the marks. It
//!   is the same function the poll calls.
//!
//! **Assert work, not wall-clock** (`AGENTS.md`): nothing sleeps for a fixed
//! duration. A job is held still at a gated write, and every wait is a
//! bounded poll on a condition the code under test is what makes true.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use quickthorn_api::{
    ApiError, Command, ConflictPolicy, ErrorPolicy, JobId, JobInfo, JobState, JobSubmission,
    PaneSide, Query, QueryResult, VPathRepr, WindowResult,
};
use quickthorn_core::{
    build_registry, default_keymap, handle_command, handle_query, CursorReconciliation, EntryId,
    Keymap, OperationReconciliation, ReconciliationOutcome, Registry, Workspace,
};
use quickthorn_testkit::{FakeVfs, WatchScript};
use quickthorn_vfs::{ListOptions, MountTable, VPath, VfsError, VfsProvider};

// ------------------------------------------------------------- fixtures ---

/// The pane the marks live in, and the pane a copy lands in.
const SOURCE_DIR: &str = "/left";
const DEST_DIR: &str = "/right";

fn vp(path: &str) -> VPath {
    VPath::parse(path).expect("valid test path")
}

fn rp(path: &str) -> VPathRepr {
    VPathRepr::from(path)
}

/// `"a.txt"` in the source pane, as the wire spells it.
fn source(name: &str) -> String {
    format!("{SOURCE_DIR}/{name}")
}

fn mounts(vfs: Arc<dyn VfsProvider + Send + Sync>) -> MountTable {
    let mut table = MountTable::new();
    table.mount(VPath::from_segments(Vec::new()), vfs);
    table
}

/// A source pane holding `names`, and an empty destination pane.
fn tree(names: &[&str]) -> Arc<FakeVfs> {
    let mut builder = FakeVfs::builder().dir(SOURCE_DIR).dir(DEST_DIR);
    for (n, name) in names.iter().enumerate() {
        builder = builder.file_with_content(&source(name), payload(n));
    }
    Arc::new(builder.build())
}

/// Distinct content per entry, so a copy that lands the wrong bytes is
/// visible rather than silently equal.
fn payload(n: usize) -> Vec<u8> {
    (0..(8 + n)).map(|i| ((i * 17 + n) % 251) as u8).collect()
}

fn names_in(vfs: &FakeVfs, dir: &str) -> Vec<String> {
    let mut out: Vec<String> = vfs
        .list(&vp(dir), ListOptions::default())
        .expect("list")
        .map(|entry| entry.expect("entry").name.display())
        .collect();
    out.sort();
    out
}

/// Block until `predicate` holds, failing rather than hanging. The deadline
/// bounds a *failure*: a passing run leaves as soon as the condition is true.
fn until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !predicate() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// ----------------------------------------------------------------- wire ---

struct Wire {
    ws: Workspace,
    registry: Registry<Workspace>,
    keymap: Keymap,
}

impl Wire {
    /// A workspace over `vfs` with an engine attached, where the engine drives
    /// `engine_provider` — the same tree, optionally behind a gate or a fault.
    fn open(vfs: &Arc<FakeVfs>, engine_provider: Arc<dyn VfsProvider + Send + Sync>) -> Self {
        let ws = Workspace::new(
            mounts(Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>),
            vp(SOURCE_DIR),
            vp(DEST_DIR),
        )
        .expect("workspace must open");
        let mut wire = Self {
            ws,
            registry: build_registry().expect("registry must build"),
            keymap: default_keymap().expect("shipped default keymap must load"),
        };
        let engine = quickthorn_ops::Engine::new(engine_provider, wire.ws.job_event_sink());
        wire.ws.attach_engine(Arc::new(engine));
        wire
    }

    /// A workspace whose engine drives the very same fake tree.
    fn plain(vfs: &Arc<FakeVfs>) -> Self {
        Self::open(vfs, Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>)
    }

    fn send(&mut self, cmd: Command) -> Result<Option<QueryResult>, ApiError> {
        handle_command(&mut self.ws, &self.registry, cmd)
    }

    fn ask(&mut self, q: Query) -> Result<QueryResult, ApiError> {
        handle_query(Some(&mut self.ws), &self.registry, &self.keymap, q)
    }

    fn execute(&mut self, id: &str, args: serde_json::Value) {
        self.send(Command::Execute {
            binding_chord: None,
            id: id.to_owned(),
            args,
        })
        .unwrap_or_else(|error| panic!("{id} must dispatch, got {error:?}"));
    }

    /// The source pane's window WITHOUT going through `Query::ListWindow`, so
    /// reading it never reconciles. See this file's module docs.
    fn peek(&self) -> WindowResult {
        self.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .query_window(0, 256)
    }

    /// The source pane's window through the wire — the panel poll, which is
    /// what reconciliation hangs off.
    fn poll(&mut self) -> WindowResult {
        let tab = self.ws.column(PaneSide::Left).active().id();
        match self.ask(Query::ListWindow {
            tab,
            offset: 0,
            len: 256,
        }) {
            Ok(QueryResult::Window(window)) => window,
            other => panic!("Query::ListWindow must answer a window, got {other:?}"),
        }
    }

    /// Wait until the source pane lists exactly `expected` entries and has
    /// finished: the end of a listing still changes its generation.
    fn settle(&mut self, expected: usize) {
        until("the source listing to settle", || {
            let window = self.peek();
            window.complete && window.total == expected as u64
        });
    }

    /// View index of `name` in the source pane, from the current view order.
    fn index_of(&self, name: &str) -> u64 {
        let window = self.peek();
        window
            .rows
            .iter()
            .position(|row| row.name == name)
            .map(|at| at as u64)
            .unwrap_or_else(|| panic!("{name} must be in the source view"))
    }

    /// Mark `name` in the source pane, exactly as a Insert keystroke does.
    fn mark(&mut self, name: &str) {
        let index = self.index_of(name);
        self.execute("select.toggle_at", serde_json::json!({ "index": index }));
    }

    /// Marked names as the panel poll reports them — the product-visible
    /// answer to "what is still selected".
    fn marked_after_poll(&mut self) -> Vec<String> {
        let mut names: Vec<String> = self
            .poll()
            .rows
            .into_iter()
            .filter(|row| row.selected)
            .map(|row| row.name)
            .collect();
        names.sort();
        names
    }

    /// Marked names without polling, so a test can assert on marks at a
    /// moment of its own choosing.
    fn marked_now(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .peek()
            .rows
            .into_iter()
            .filter(|row| row.selected)
            .map(|row| row.name)
            .collect();
        names.sort();
        names
    }

    fn submit(&mut self, submission: JobSubmission, conflict: ConflictPolicy) -> JobId {
        match self.send(Command::SubmitJob {
            submission,
            conflict,
            error: ErrorPolicy::Continue,
        }) {
            Ok(Some(QueryResult::JobQueued(id))) => id,
            other => panic!("SubmitJob must answer with the queued job's id, got {other:?}"),
        }
    }

    /// Attach an engine with a queue file, which Undo and Redo require. The
    /// returned folder holds that file.
    fn attach_undo_engine(&mut self, vfs: &Arc<FakeVfs>) -> tempfile::TempDir {
        let queue = tempfile::tempdir().expect("queue directory");
        let engine = quickthorn_ops::Engine::open_with_provider_identity(
            Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>,
            quickthorn_ops::ProviderIdentity::new("fake:undo-cursor"),
            quickthorn_ops::Journal::open(queue.path().join("queue.jsonl")).expect("journal"),
            self.ws.job_event_sink(),
        )
        .expect("engine");
        self.ws.attach_engine(Arc::new(engine));
        queue
    }

    /// Run `file.undo` or `file.redo` and return the job it queued.
    fn run_reversal(&mut self, id: &str) -> JobId {
        self.execute(id, serde_json::Value::Null);
        let jobs = self.ws.engine().expect("engine").jobs();
        jobs.iter().map(|job| job.id).max().expect("a queued job")
    }

    /// Copy `names` out of the source pane into the destination pane.
    fn copy(&mut self, names: &[&str], conflict: ConflictPolicy) -> JobId {
        self.submit(
            JobSubmission::Copy {
                options: Default::default(),
                sources: names.iter().map(|name| rp(&source(name))).collect(),
                destination: rp(DEST_DIR),
            },
            conflict,
        )
    }

    fn job(&mut self, id: JobId) -> JobInfo {
        match self.ask(Query::Job { job: id }) {
            Ok(QueryResult::Job(Some(info))) => info,
            other => panic!("Query::Job must find {id}, got {other:?}"),
        }
    }

    /// Wait for `id` to reach a terminal state, reading only `Query::Job` so
    /// nothing reconciles while we wait.
    fn wait_terminal(&mut self, id: JobId) -> JobState {
        until("the job to reach a terminal state", || {
            self.job(id).state.is_terminal()
        });
        self.job(id).state
    }

    fn reconcile(&mut self) -> Vec<OperationReconciliation> {
        self.ws.reconcile_completed_operations()
    }

    /// The source tab's retained report — the only reconciliation answer a
    /// frontend can poll for after the fact (`quickthorn-cli`'s `query
    /// reconciliation` reads exactly this).
    fn retained(&self) -> Option<OperationReconciliation> {
        let tab = self.ws.column(PaneSide::Left).active().id();
        self.ws.last_operation_reconciliation(tab)
    }

    /// Whether every job the queue holds has settled — for the one submission
    /// path that answers `Ok(())` rather than a job id
    /// (`file.multi_rename.apply`).
    fn all_jobs_terminal(&mut self) -> bool {
        match self.ask(Query::Jobs) {
            Ok(QueryResult::Jobs(jobs)) => {
                !jobs.is_empty() && jobs.iter().all(|job| job.state.is_terminal())
            }
            other => panic!("Query::Jobs must answer a list, got {other:?}"),
        }
    }

    // ------------------------------------------------ cursor continuity ---

    /// Names in the source pane's current view order, without polling.
    fn view_names(&self) -> Vec<String> {
        self.peek().rows.into_iter().map(|row| row.name).collect()
    }

    /// Content names in view order. The parent entry is not a file the
    /// fixture created.
    fn content_names(&self) -> Vec<String> {
        self.peek()
            .rows
            .into_iter()
            .filter(|row| !row.is_parent)
            .map(|row| row.name)
            .collect()
    }

    /// A workspace whose left pane is the namespace root, so the view has
    /// no parent entry.
    fn plain_root(vfs: &Arc<FakeVfs>) -> Self {
        let ws = Workspace::new(
            mounts(Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>),
            vp("/"),
            vp("/"),
        )
        .expect("workspace must open");
        let mut wire = Self {
            ws,
            registry: build_registry().expect("registry must build"),
            keymap: default_keymap().expect("shipped default keymap must load"),
        };
        let engine = quickthorn_ops::Engine::new(
            Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>,
            wire.ws.job_event_sink(),
        );
        wire.ws.attach_engine(Arc::new(engine));
        wire
    }

    /// The source pane's cursor id, exactly as the tab holds it — including
    /// an id that no longer names a row, which is what "the cursor was left
    /// alone" has to be asserted on once its entry is gone.
    fn cursor_id(&self) -> Option<EntryId> {
        self.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
    }

    /// The name of the row the source pane's cursor is on, or `None` when
    /// there is no cursor or its id no longer names a row.
    fn cursor_name(&self) -> Option<String> {
        let tab = self.ws.column(PaneSide::Left).active();
        tab.file()
            .expect("file fixture")
            .session()
            .entry(tab.file().expect("file fixture").cursor()?)
            .map(|row| row.name)
    }

    /// Put the cursor on `name`, exactly as a click on that rendered row does.
    fn cursor_to(&mut self, name: &str) {
        let index = self.index_of(name);
        self.execute("cursor.to", serde_json::json!({ "index": index }));
    }

    fn cursor_down(&mut self) {
        self.execute("cursor.down", serde_json::Value::Null);
    }

    /// Move `names` out of the source pane into the destination pane.
    fn move_out(&mut self, names: &[&str]) -> JobId {
        self.submit(
            JobSubmission::Move {
                options: Default::default(),
                sources: names.iter().map(|name| rp(&source(name))).collect(),
                destination: rp(DEST_DIR),
            },
            ConflictPolicy::Fail,
        )
    }

    fn delete(&mut self, names: &[&str]) -> JobId {
        self.submit(
            JobSubmission::Delete {
                targets: names.iter().map(|name| rp(&source(name))).collect(),
                recursive: false,
                read_only: quickthorn_api::ReadOnlyPolicy::Fail,
            },
            ConflictPolicy::Fail,
        )
    }

    /// Deliver the watch event a real filesystem watcher raises when `name`
    /// leaves the source directory, and wait for the listing to drop the row.
    ///
    /// `FakeVfs` raises no events of its own, so a removal the provider
    /// really performed stays invisible to the tab until this runs — which is
    /// exactly what makes the two orderings (watch first, completion first)
    /// separately drivable.
    fn watch_removed(&self, script: &WatchScript, name: &str) {
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp(&source(name)),
            kind: quickthorn_vfs::WatchEventKind::Deleted,
        });
        until(&format!("{name} to leave the listing"), || {
            !self.peek().rows.iter().any(|row| row.name == name)
        });
    }

    /// The `Created` half of the same story, for a name the operation put
    /// there (a rename's destination).
    fn watch_created(&self, script: &WatchScript, name: &str) {
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp(&source(name)),
            kind: quickthorn_vfs::WatchEventKind::Created,
        });
        until(&format!("{name} to appear in the listing"), || {
            self.peek().rows.iter().any(|row| row.name == name)
        });
    }
}

/// The one report a test expects, or a failure naming what came instead.
fn only(reports: Vec<OperationReconciliation>) -> OperationReconciliation {
    assert_eq!(
        reports.len(),
        1,
        "exactly one captured operation must reconcile, got {reports:?}"
    );
    reports.into_iter().next().expect("checked above")
}

fn report_for(reports: &[OperationReconciliation], job: JobId) -> &OperationReconciliation {
    reports
        .iter()
        .find(|report| report.job == job)
        .unwrap_or_else(|| panic!("no report for job {job}, got {reports:?}"))
}

// ----------------------------------------------------------------- gate ---

/// Holds the engine's workers at a chosen number of writes, so a test can
/// observe a job mid-flight instead of racing it.
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    arrivals: u64,
    allow: u64,
    open: bool,
}

impl Gate {
    fn new(allow: u64) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(GateState {
                allow,
                ..GateState::default()
            }),
            changed: Condvar::new(),
        })
    }

    fn arrive(&self) {
        let mut state = self.state.lock().expect("lock");
        state.arrivals += 1;
        self.changed.notify_all();
        while !state.open && state.arrivals > state.allow {
            state = self.changed.wait(state).expect("wait");
        }
    }

    fn arrivals(&self) -> u64 {
        self.state.lock().expect("lock").arrivals
    }

    fn open(&self) {
        self.state.lock().expect("lock").open = true;
        self.changed.notify_all();
    }
}

/// Delegates to a `FakeVfs`, going through the gate once per mutation and
/// failing the writes a test named.
///
/// "Mutation" is write, rename and delete, not just write: a Move between two
/// paths of the same provider is one `rename` call and never writes a byte, so
/// gating writes alone would never hold a Move or a Delete still.
///
/// Deliberately not `FakeVfs`'s own fault injection: `FakeVfs::check` holds
/// its fault mutex across a hang gate, so any other VFS call while a gate is
/// open — including a test's own assertion — blocks forever.
struct StagedProvider {
    inner: Arc<FakeVfs>,
    gate: Option<Arc<Gate>>,
    fail_writes_to: Vec<String>,
    omit_identity: bool,
    explicit_identity: bool,
}

impl StagedProvider {
    fn gated(inner: &Arc<FakeVfs>, gate: &Arc<Gate>) -> Arc<dyn VfsProvider + Send + Sync> {
        Arc::new(Self {
            inner: Arc::clone(inner),
            gate: Some(Arc::clone(gate)),
            fail_writes_to: Vec::new(),
            omit_identity: false,
            explicit_identity: false,
        })
    }

    fn failing(inner: &Arc<FakeVfs>, paths: &[&str]) -> Arc<dyn VfsProvider + Send + Sync> {
        Arc::new(Self {
            inner: Arc::clone(inner),
            gate: None,
            fail_writes_to: paths.iter().map(|path| (*path).to_owned()).collect(),
            omit_identity: false,
            explicit_identity: false,
        })
    }
}

impl VfsProvider for StagedProvider {
    fn watch(&self, path: &VPath) -> Result<quickthorn_vfs::WatchStream, VfsError> {
        self.inner.watch(path)
    }

    fn capabilities(&self) -> quickthorn_vfs::Capabilities {
        quickthorn_vfs::Capabilities {
            metadata_no_follow: false,
            read_bounded_no_follow: false,
            ..self.inner.capabilities()
        }
    }

    fn observe_identity(
        &self,
        path: &VPath,
    ) -> Result<Option<quickthorn_vfs::ObjectIdentity>, VfsError> {
        if self.explicit_identity {
            self.inner.observe_identity(path)
        } else {
            self.metadata(path).map(|metadata| metadata.object_identity)
        }
    }

    fn metadata(&self, path: &VPath) -> Result<quickthorn_vfs::Metadata, VfsError> {
        let mut metadata = self.inner.metadata(path)?;
        if self.omit_identity {
            metadata.object_identity = None;
        }
        Ok(metadata)
    }

    fn list(
        &self,
        path: &VPath,
        opts: ListOptions,
    ) -> Result<quickthorn_vfs::ListingStream, VfsError> {
        let omit_identity = self.omit_identity;
        Ok(quickthorn_vfs::ListingStream::from_iter(
            self.inner.list(path, opts)?.map(move |entry| {
                entry.map(|mut entry| {
                    if omit_identity {
                        entry.metadata.object_identity = None;
                    }
                    entry
                })
            }),
        ))
    }

    fn read(&self, path: &VPath) -> Result<quickthorn_vfs::ReadHandle, VfsError> {
        self.inner.read(path)
    }

    fn write(
        &self,
        path: &VPath,
        opts: quickthorn_vfs::WriteOptions,
    ) -> Result<quickthorn_vfs::WriteHandle, VfsError> {
        if let Some(gate) = self.gate.as_ref() {
            gate.arrive();
        }
        if self.fail_writes_to.iter().any(|bad| *bad == path.display()) {
            return Err(VfsError::Io {
                message: format!("the fixture refuses to write {}", path.display()),
            });
        }
        self.inner.write(path, opts)
    }

    fn mkdir(&self, path: &VPath) -> Result<(), VfsError> {
        self.inner.mkdir(path)
    }

    fn delete(&self, path: &VPath, mode: quickthorn_vfs::DeleteMode) -> Result<(), VfsError> {
        if let Some(gate) = self.gate.as_ref() {
            gate.arrive();
        }
        self.inner.delete(path, mode)
    }

    fn rename(
        &self,
        from: &VPath,
        to: &VPath,
        opts: quickthorn_vfs::RenameOptions,
    ) -> Result<(), VfsError> {
        if let Some(gate) = self.gate.as_ref() {
            gate.arrive();
        }
        self.inner.rename(from, to, opts)
    }

    fn discard_incomplete(
        &self,
        path: &VPath,
        tag: &quickthorn_vfs::StagingTag,
    ) -> Result<(), VfsError> {
        self.inner.discard_incomplete(path, tag)
    }
}

// ------------------------------------------------------------------------ //
//                                 the tests                                 //
// ------------------------------------------------------------------------ //

/// The whole point, in its simplest shape: a copy that succeeds clears the
/// marks of the sources it carried — and *only* those.
///
/// The fixture is discriminating on purpose. Three entries are marked and only
/// two of them are submitted, so an implementation that clears "the selection"
/// on success rather than "the sources this job carried" fails here, and a
/// no-op implementation fails too.
#[test]
fn a_completed_copy_clears_the_marks_of_the_sources_it_carried_and_no_others() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let copied = ["a.txt", "c.txt"];
    let untouched: Vec<String> = all
        .iter()
        .filter(|name| !copied.contains(name))
        .map(|name| (*name).to_owned())
        .collect();

    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }
    assert_eq!(
        wire.marked_now(),
        all.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the fixture must start with every entry marked"
    );

    let job = wire.copy(&copied, ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert_eq!(
        wire.marked_after_poll(),
        untouched,
        "only the marks the job carried may clear"
    );
    let landed = names_in(&vfs, DEST_DIR);
    assert_eq!(
        landed,
        copied.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the copy must actually have moved the bytes it cleared marks for"
    );
}

/// The capture records where the cursor was when the operation was accepted —
/// the "cursor/order position" half of the captured intent.
#[test]
fn the_capture_records_the_cursor_position_the_operation_was_submitted_from() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    // `select.toggle_at` leaves the cursor on the row it toggled, so the
    // expected position is the marked row's own index — derived, not typed.
    let marked = "b.txt";
    wire.mark(marked);
    let expected = wire.index_of(marked);

    let job = wire.copy(&[marked], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(report.job, job);
    assert_eq!(
        report.captured_cursor_index,
        Some(expected),
        "the captured intent must carry the cursor position at submission"
    );
}

/// Partial outcomes: only the source with an explicit `Succeeded` row loses
/// its mark. A failure and a skip are retryable and stay marked.
#[test]
fn a_partial_copy_keeps_the_failed_and_skipped_sources_marked() {
    let all = ["boom.txt", "dupe.txt", "ok.txt"];
    let mut builder = FakeVfs::builder().dir(SOURCE_DIR).dir(DEST_DIR);
    for (n, name) in all.iter().enumerate() {
        builder = builder.file_with_content(&source(name), payload(n));
    }
    // Already at the destination, so `ConflictPolicy::Skip` skips it.
    builder = builder.file_with_content(&format!("{DEST_DIR}/dupe.txt"), payload(99));
    let vfs = Arc::new(builder.build());

    let engine_provider = StagedProvider::failing(&vfs, &[&format!("{DEST_DIR}/boom.txt")]);
    let mut wire = Wire::open(&vfs, engine_provider);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.copy(&all, ConflictPolicy::Skip);
    let state = wire.wait_terminal(job);
    assert_eq!(
        state,
        JobState::CompletedWithErrors,
        "the fixture must produce one real failure alongside the skip"
    );

    let still_marked = wire.marked_after_poll();
    let expected: Vec<String> = all
        .iter()
        .filter(|name| **name != "ok.txt")
        .map(|name| (*name).to_owned())
        .collect();
    assert_eq!(
        still_marked, expected,
        "a failed and a skipped source stay marked; only the succeeded one clears"
    );
}

/// Cancellation: sources the job never reached have no outcome row at all,
/// and "no row" is not proof of success.
#[test]
fn a_cancelled_copy_keeps_the_marks_of_sources_it_never_reached() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(1);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.copy(&all, ConflictPolicy::Fail);
    // The first write went through; the second is held at the gate. Waiting
    // on the job's own item count (not on the gate alone) is what makes "one
    // item really settled" a fact.
    until("the first item to settle behind the gate", || {
        gate.arrivals() >= 2 && wire.job(job).progress.items_done >= 1
    });

    wire.send(Command::CancelJob { job })
        .expect("cancel must be accepted");
    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Cancelled);

    let still_marked = wire.marked_after_poll();
    assert!(
        !still_marked.contains(&"a.txt".to_owned()),
        "the source that finished before the cancel is proven succeeded, got {still_marked:?}"
    );
    assert!(
        still_marked.contains(&"c.txt".to_owned()),
        "a source the cancelled job never reached has no outcome row and stays marked, got \
         {still_marked:?}"
    );
    assert!(
        !names_in(&vfs, DEST_DIR).contains(&"c.txt".to_owned()),
        "the fixture must really have left the last source uncopied"
    );
}

/// Marks belong to the user until the job is terminal: a queued or running
/// job reconciles nothing.
#[test]
fn marks_are_untouched_while_the_job_is_still_running() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }
    let before = wire.marked_now();

    let job = wire.copy(&all, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    assert!(
        wire.reconcile().is_empty(),
        "a job that has not settled must reconcile nothing"
    );
    assert_eq!(
        wire.marked_after_poll(),
        before,
        "a running job must leave every mark exactly as the user left it"
    );

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
}

/// Newer user input wins: marks changed while the job ran are not overwritten
/// by its completion, and the outcome is still reported.
#[test]
fn a_selection_change_while_the_job_runs_beats_its_completion() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let carried = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in carried {
        wire.mark(name);
    }

    let job = wire.copy(&carried, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    // The user changes their mind mid-job.
    wire.mark("c.txt");
    let after_user_input = wire.marked_now();

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(
        report.outcome,
        ReconciliationOutcome::SupersededBySelection,
        "a job whose captured selection revision moved on must not apply"
    );
    assert_eq!(
        report.succeeded,
        carried.len() as u64,
        "the outcome is still reported even though nothing is applied"
    );
    assert_eq!(report.cleared, 0, "a superseded job clears no mark");
    assert_eq!(
        wire.marked_after_poll(),
        after_user_input,
        "the user's newer marks survive the job's completion untouched"
    );
}

/// The other half of "newer input wins": the user changed the *view* rather
/// than the marks. Moving the cursor is enough — nothing before this change
/// had a signal for it (`selection_revision` covers only marks, and the
/// listing generation also bumps on background watch traffic).
#[test]
fn moving_the_cursor_while_the_job_runs_beats_its_completion() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let carried = ["a.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in carried {
        wire.mark(name);
    }
    let before = wire.marked_now();

    let job = wire.copy(&carried, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    // No mark changes here at all — only the cursor moves.
    wire.execute("cursor.down", serde_json::Value::Null);

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(
        report.outcome,
        ReconciliationOutcome::SupersededByContext,
        "a cursor move is the user's context moving on"
    );
    assert_eq!(report.succeeded, carried.len() as u64);
    assert_eq!(report.cleared, 0);
    assert_eq!(
        wire.marked_after_poll(),
        before,
        "the marks the user left stay exactly as they were"
    );
}

/// The same guard, reached through a sort/filter change rather than the
/// cursor — the other two things design decision 4 calls "the user's context".
#[test]
fn changing_the_filter_while_the_job_runs_beats_its_completion() {
    let all = ["a.txt", "b.txt"];
    let carried = ["a.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in carried {
        wire.mark(name);
    }

    let job = wire.copy(&carried, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    // A pattern every fixture entry matches, so the rows stay visible and the
    // only thing that changed is the user's view of them.
    wire.execute("nav.quick_filter", serde_json::json!({ "pattern": ".txt" }));

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::SupersededByContext,
        "a filter change is the user's context moving on"
    );
    assert_eq!(
        wire.marked_after_poll(),
        carried.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the marks the user left stay exactly as they were"
    );
}

/// The re-sort half of the same rule: every row the user was looking at moved,
/// so the captured view is no longer the one in front of them.
#[test]
fn re_sorting_while_the_job_runs_beats_its_completion() {
    let all = ["a.txt", "b.txt"];
    let carried = ["a.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in carried {
        wire.mark(name);
    }

    let job = wire.copy(&carried, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    wire.execute(
        "view.sort",
        serde_json::json!({ "key": "Size", "direction": "Desc" }),
    );

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::SupersededByContext,
        "a re-sort is the user's context moving on"
    );
    assert_eq!(
        wire.marked_after_poll(),
        carried.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the marks the user left stay exactly as they were"
    );
}

/// Two jobs reconciling: the one whose captured revisions went stale must not
/// undo the newer one's work.
#[test]
fn a_stale_job_cannot_erase_the_marks_a_newer_job_left_alone() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let first = ["a.txt", "b.txt"];
    let second = ["c.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in first {
        wire.mark(name);
    }

    let older = wire.copy(&first, ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(older), JobState::Completed);

    // The user marks another entry — this is what makes the older capture
    // stale — and submits a second job while the first has still not
    // reconciled.
    wire.mark("c.txt");
    let newer = wire.copy(&second, ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(newer), JobState::Completed);

    let reports = wire.reconcile();
    assert_eq!(
        reports.len(),
        2,
        "both captures must report, got {reports:?}"
    );
    assert_eq!(
        report_for(&reports, older).outcome,
        ReconciliationOutcome::SupersededBySelection,
        "the older job's captured selection revision no longer matches"
    );
    assert_eq!(report_for(&reports, older).cleared, 0);
    assert_eq!(
        report_for(&reports, newer).outcome,
        ReconciliationOutcome::Applied,
        "the newer job's capture still matches, so it applies"
    );
    assert_eq!(report_for(&reports, newer).cleared, second.len() as u64);

    let expected: Vec<String> = first.iter().map(|name| (*name).to_owned()).collect();
    assert_eq!(
        wire.marked_after_poll(),
        expected,
        "the stale job must not erase the marks the newer job deliberately left"
    );
}

/// Outcome rows name the *destination*, never the source. This is the case
/// that only passes when the capture carried the source→destination pairing
/// itself: an implementation that looked a row up by the source's name finds
/// nothing here and clears no mark.
#[test]
fn a_destination_named_differently_from_its_source_still_clears_that_source() {
    let all = ["keep.txt", "old.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let renamed = source("renamed.txt");
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source("old.txt")),
            to: rp(&renamed),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(
        report.outcome,
        ReconciliationOutcome::Applied,
        "nothing about the capture went stale"
    );
    assert_eq!(
        report.succeeded, 1,
        "the renamed source is proven succeeded through its captured destination"
    );
    assert_eq!(
        report.cleared, 1,
        "matching outcome rows by source name would clear nothing here"
    );
    assert_eq!(report.retained, 0);
    assert_eq!(
        wire.marked_now(),
        vec!["keep.txt".to_owned()],
        "the source that was not part of the job keeps its mark"
    );
}

/// Move: the source is gone from the pane when the job finishes, and its mark
/// goes with it. Asserted on the report rather than on the rows, because the
/// row itself has left the listing by then.
#[test]
fn a_completed_move_clears_the_mark_of_the_source_it_moved() {
    let all = ["a.txt", "b.txt"];
    let moved = ["a.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.submit(
        JobSubmission::Move {
            options: Default::default(),
            sources: moved.iter().map(|name| rp(&source(name))).collect(),
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(report.outcome, ReconciliationOutcome::Applied);
    assert_eq!(report.succeeded, moved.len() as u64);
    assert_eq!(report.cleared, moved.len() as u64);
    assert_eq!(
        names_in(&vfs, DEST_DIR),
        moved.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the fixture must really have moved the file it cleared the mark for"
    );
}

/// Delete: the "destination" of a removal is the path it removed, so the same
/// pairing answers it. The entry that was not part of the job keeps its mark.
#[test]
fn a_completed_delete_clears_the_mark_of_the_entry_it_removed() {
    let all = ["a.txt", "b.txt"];
    let removed = ["a.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.submit(
        JobSubmission::Delete {
            targets: removed.iter().map(|name| rp(&source(name))).collect(),
            recursive: false,
            read_only: quickthorn_api::ReadOnlyPolicy::Fail,
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(report.outcome, ReconciliationOutcome::Applied);
    assert_eq!(report.succeeded, removed.len() as u64);
    assert_eq!(report.cleared, removed.len() as u64);

    let survivors: Vec<String> = all
        .iter()
        .filter(|name| !removed.contains(name))
        .map(|name| (*name).to_owned())
        .collect();
    assert_eq!(
        names_in(&vfs, SOURCE_DIR),
        survivors,
        "the fixture must really have removed the entry it cleared the mark for"
    );
}

/// A rescan between capture and completion keeps the captured ids (UX audit
/// 2026-11-17 reconcile: survivors keep their ids), so reconciliation applies
/// exactly as without the rescan. A same-name replacement would get a new id
/// (listing-engine) and so is never re-marked.
#[test]
fn a_rescan_between_capture_and_completion_still_reconciles_the_marks() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.copy(&all, ConflictPolicy::Fail);
    until("the job to start running", || gate.arrivals() >= 1);

    let generation_before = wire
        .ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file fixture")
        .session()
        .generation();
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(SOURCE_DIR),
        kind: quickthorn_vfs::WatchEventKind::Rescan,
    });
    until("the rescan to land", || {
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation()
            > generation_before
    });

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(report.outcome, ReconciliationOutcome::Applied);
    assert_eq!(report.cleared, all.len() as u64);
    assert!(
        wire.marked_after_poll().is_empty(),
        "the copied sources are unmarked as after any successful copy"
    );
}

/// The source set stays in core. Nothing a frontend can ask for exports it,
/// and the bounded report names counts, not paths.
#[test]
fn the_report_carries_counts_rather_than_the_captured_source_set() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.copy(&all, ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let report = only(wire.reconcile());
    assert_eq!(report.succeeded + report.retained, all.len() as u64);
    assert_eq!(report.cleared, all.len() as u64);

    // A second reconciliation has nothing left to say: the capture is dropped
    // with the job it belonged to, so it can never be replayed onto a later
    // selection.
    assert!(
        wire.reconcile().is_empty(),
        "a reconciled capture must not survive to run again"
    );
}

// ------------------------------------------------------------------------ //
//                 fix round 1 — directory sources and residue              //
// ------------------------------------------------------------------------ //

/// A source pane holding `files` plus one directory `dir` containing
/// `children`, and an empty destination pane.
fn tree_with_directory(files: &[&str], dir: &str, children: &[&str]) -> Arc<FakeVfs> {
    let mut builder = FakeVfs::builder()
        .dir(SOURCE_DIR)
        .dir(DEST_DIR)
        .dir(&source(dir));
    for (n, name) in files.iter().enumerate() {
        builder = builder.file_with_content(&source(name), payload(n));
    }
    for (n, name) in children.iter().enumerate() {
        builder = builder.file_with_content(&format!("{SOURCE_DIR}/{dir}/{name}"), payload(n + 40));
    }
    Arc::new(builder.build())
}

/// The blocker from fix round 1: a marked **directory** is the most common
/// thing a user marks, and the engine emits no per-file outcome row for any
/// directory-shaped plan item — so a per-row proof can never reach one.
///
/// A job that finished *provably clean* proves the whole captured set at
/// once, directories included. Without that second proof path this test fails
/// with `photos` still marked after a completed copy.
#[test]
fn a_clean_copy_clears_a_marked_directorys_mark() {
    let files = ["loose.txt"];
    let dir = "photos";
    let children = ["p0.bin", "p1.bin"];
    let vfs = tree_with_directory(&files, dir, &children);
    let mut wire = Wire::plain(&vfs);
    wire.settle(files.len() + 1);
    wire.mark(dir);
    wire.mark(files[0]);

    let job = wire.submit(
        JobSubmission::Copy {
            options: Default::default(),
            sources: vec![rp(&source(dir)), rp(&source(files[0]))],
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert!(
        wire.marked_after_poll().is_empty(),
        "a clean copy proves every source it carried, directories included"
    );
    let mut landed = names_in(&vfs, &format!("{DEST_DIR}/{dir}"));
    landed.sort();
    assert_eq!(
        landed,
        children.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>(),
        "the fixture must really have copied the directory it cleared the mark for"
    );
}

#[test]
fn phase4_clean_large_copy_clears_and_restores_the_entire_selection() {
    let count = quickthorn_core::MAX_CAPTURED_SOURCES + 1;
    let names = (0..count)
        .map(|index| format!("file-{index:05}.txt"))
        .collect::<Vec<_>>();
    let refs = names.iter().map(String::as_str).collect::<Vec<_>>();
    let vfs = tree(&refs);
    let mut wire = Wire::plain(&vfs);
    wire.settle(count);
    wire.execute("select.all", serde_json::Value::Null);
    let job = wire.copy(&refs, ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.reconcile();
    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .selection()
            .len(),
        0,
        "phase4: clean copy must clear marks beyond the per-item outcome cap"
    );
    wire.execute("select.restore_previous", serde_json::Value::Null);
    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .selection()
            .len(),
        count
    );
    assert_eq!(
        names_in(&vfs, DEST_DIR).len(),
        count,
        "the engine must really copy every source"
    );
}

#[test]
fn phase4_scoped_large_copy_clears_the_shared_captured_selection() {
    let count = quickthorn_core::MAX_CAPTURED_SOURCES + 1;
    let names = (0..count)
        .map(|index| format!("file-{index:05}.txt"))
        .collect::<Vec<_>>();
    let refs = names.iter().map(String::as_str).collect::<Vec<_>>();
    let vfs = tree(&refs);
    let mut wire = Wire::plain(&vfs);
    wire.settle(count);
    wire.execute("select.all", serde_json::Value::Null);
    let draft = wire
        .ws
        .prepare_transfer(quickthorn_api::TransferOperation::Copy)
        .expect("whole captured selection");
    let prepared = wire
        .ws
        .prepare_transfer_confirmation(draft.capture, DEST_DIR.into(), None)
        .expect("confirmation");
    let result = wire
        .ws
        .finish_transfer_confirmation(
            prepared.perform(),
            quickthorn_api::TransferInterpretation::Directory,
        )
        .expect("accepted");
    assert!(result.validation.refusal.is_none());
    let job = result.job.expect("job");
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.reconcile();
    let file = wire
        .ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file");
    assert!(file.selection().is_empty());
    wire.execute("select.restore_previous", serde_json::Value::Null);
    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .selection()
            .len(),
        count
    );
}

#[test]
fn phase4_large_partial_request_or_newer_choice_never_clears_unrelated_marks() {
    let count = quickthorn_core::MAX_CAPTURED_SOURCES + 1;
    let names = (0..count)
        .map(|index| format!("file-{index:05}.txt"))
        .collect::<Vec<_>>();
    let refs = names.iter().map(String::as_str).collect::<Vec<_>>();
    for newer_choice in [false, true] {
        let vfs = tree(&refs);
        let mut wire = Wire::plain(&vfs);
        wire.settle(count);
        wire.execute("select.all", serde_json::Value::Null);
        let carried = if newer_choice {
            &refs[..]
        } else {
            &refs[..count - 1]
        };
        let job = wire.copy(carried, ConflictPolicy::Fail);
        assert_eq!(wire.wait_terminal(job), JobState::Completed);
        if newer_choice {
            wire.execute("select.all", serde_json::Value::Null);
        }
        wire.reconcile();
        let file = wire
            .ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file");
        assert_eq!(file.selection().len(), if newer_choice { count } else { 1 });
    }
}

/// The other half of the same rule: once the job did **not** finish clean the
/// whole-job proof is off, and a directory falls back to the per-row proof —
/// which can never reach it. Its mark stays; a marked *file* that really did
/// get a `Succeeded` row in the same job still clears.
#[test]
fn a_directory_source_keeps_its_mark_when_the_job_did_not_finish_clean() {
    let files = ["ok.txt"];
    let dir = "photos";
    let children = ["p0.bin", "p1.bin"];
    let vfs = tree_with_directory(&files, dir, &children);
    // One child of the directory refuses to be written, so the job settles
    // `CompletedWithErrors` — a completion, but not a clean one.
    let engine_provider =
        StagedProvider::failing(&vfs, &[&format!("{DEST_DIR}/{dir}/{}", children[1])]);
    let mut wire = Wire::open(&vfs, engine_provider);
    wire.settle(files.len() + 1);
    wire.mark(dir);
    wire.mark(files[0]);

    let job = wire.submit(
        JobSubmission::Copy {
            options: Default::default(),
            sources: vec![rp(&source(dir)), rp(&source(files[0]))],
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(
        wire.wait_terminal(job),
        JobState::CompletedWithErrors,
        "the fixture must produce a real failure inside the copied directory"
    );

    assert_eq!(
        wire.marked_after_poll(),
        vec![dir.to_owned()],
        "the directory is unprovable once the job is not clean, but the file that \
         got its own Succeeded row still clears"
    );
}

/// Retention residue: a job larger than the engine's per-job outcome cap that
/// did **not** finish clean can only prove the sources whose rows survived
/// eviction. An evicted row reads as `Expired`, which is the retention limit
/// talking, not an outcome — so that source keeps its mark.
#[test]
fn a_job_whose_rows_expired_keeps_those_marks() {
    // Enough filler items to push the earliest rows out of the per-job ring.
    // Derived from the engine's own published cap, never typed here.
    let filler = (quickthorn_ops::MAX_FILE_OUTCOMES_PER_JOB as usize) + 64;
    let mut builder = FakeVfs::builder()
        .dir(SOURCE_DIR)
        .dir(DEST_DIR)
        .dir(&source("bulk"));
    builder = builder
        .file_with_content(&source("early.txt"), payload(1))
        .file_with_content(&source("late.txt"), payload(2))
        .file_with_content(&source("boom.txt"), payload(3));
    for n in 0..filler {
        builder = builder.file_with_content(&format!("{SOURCE_DIR}/bulk/f{n:05}.bin"), vec![7u8]);
    }
    let vfs = Arc::new(builder.build());

    // `boom.txt` fails, so the job settles `CompletedWithErrors` and the
    // whole-job proof is off — leaving only the per-row proof, which is what
    // retention erodes.
    let engine_provider = StagedProvider::failing(&vfs, &[&format!("{DEST_DIR}/boom.txt")]);
    let mut wire = Wire::open(&vfs, engine_provider);
    // bulk/ + the three files.
    wire.settle(4);
    for name in ["early.txt", "late.txt", "boom.txt"] {
        wire.mark(name);
    }

    // Order matters and is the whole fixture: `early.txt` is planned first,
    // so its row is the first evicted once the ring overflows; `late.txt` is
    // planned after every filler, so its row survives.
    let mut sources = vec![rp(&source("early.txt"))];
    sources.extend((0..filler).map(|n| rp(&format!("{SOURCE_DIR}/bulk/f{n:05}.bin"))));
    sources.push(rp(&source("late.txt")));
    sources.push(rp(&source("boom.txt")));
    let planned_rows = sources.len() as u64;
    assert!(
        planned_rows > quickthorn_ops::MAX_FILE_OUTCOMES_PER_JOB,
        "the fixture must actually overflow the engine's per-job outcome ring"
    );

    let job = wire.submit(
        JobSubmission::Copy {
            options: Default::default(),
            sources,
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::CompletedWithErrors);

    let still_marked = wire.marked_after_poll();
    assert!(
        still_marked.contains(&"early.txt".to_owned()),
        "a source whose row was evicted is not proven succeeded and keeps its mark, got \
         {still_marked:?}"
    );
    assert!(
        !still_marked.contains(&"late.txt".to_owned()),
        "a source whose row survived retention still clears, got {still_marked:?}"
    );
    assert!(
        still_marked.contains(&"boom.txt".to_owned()),
        "the source that failed keeps its mark, got {still_marked:?}"
    );
    assert!(
        names_in(&vfs, DEST_DIR).contains(&"early.txt".to_owned()),
        "the fixture must really have copied the file whose mark stayed — the mark \
         stays because nothing PROVES it, not because it failed"
    );
}

/// A request may legally name the same source twice. The report counts marks,
/// not list entries, so one mark cleared reads as one.
#[test]
fn a_source_named_twice_counts_as_one_mark() {
    let all = ["a.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.mark(all[0]);

    // The second copy of the same source collides with the first, which also
    // keeps the job off the clean-job proof path and forces the per-row
    // proof — where a duplicate would otherwise be counted twice.
    let job = wire.submit(
        JobSubmission::Copy {
            options: Default::default(),
            sources: vec![rp(&source(all[0])), rp(&source(all[0]))],
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Skip,
    );
    let state = wire.wait_terminal(job);
    assert!(
        !state.is_clean_success(),
        "the fixture must not finish clean, or the per-row proof never runs; got {state:?}"
    );
    assert!(
        names_in(&vfs, DEST_DIR).contains(&all[0].to_owned()),
        "the first of the two identical sources must really have landed"
    );

    let report = only(wire.reconcile());
    assert_eq!(
        report.succeeded, 1,
        "one marked entry named twice is still one mark"
    );
    assert_eq!(report.cleared, 1, "and clearing it counts once");
    assert_eq!(report.retained, 0);
}

/// The contract the whole-job proof rests on, pinned here so a change to it
/// in `quickthorn-ops` breaks loudly: a job that merely **skipped** something is
/// not a clean success. Nothing failed in this fixture — one destination was
/// already occupied and `Skip` left it alone — and the job still settles
/// away from `Completed`.
///
/// That is what lets `whole_job_proven` be a state check: a skipped source
/// was never attempted, so it must not be proven, and the state alone says
/// so. Its mark stays; the source that really was copied clears.
#[test]
fn a_job_that_skipped_something_is_not_a_clean_success() {
    let all = ["dupe.txt", "fresh.txt"];
    let mut builder = FakeVfs::builder().dir(SOURCE_DIR).dir(DEST_DIR);
    for (n, name) in all.iter().enumerate() {
        builder = builder.file_with_content(&source(name), payload(n));
    }
    // Already at the destination, so `Skip` leaves it alone. Nothing fails.
    builder = builder.file_with_content(&format!("{DEST_DIR}/dupe.txt"), payload(9));
    let vfs = Arc::new(builder.build());

    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    let job = wire.copy(&all, ConflictPolicy::Skip);
    let state = wire.wait_terminal(job);
    assert!(
        state.is_terminal(),
        "the fixture must settle; got {state:?}"
    );
    assert!(
        !state.is_clean_success(),
        "a skip alone must keep the job off the clean-success state — the whole-job \
         proof relies on exactly this; got {state:?}"
    );

    assert_eq!(
        wire.marked_after_poll(),
        vec!["dupe.txt".to_owned()],
        "the skipped source keeps its mark; the one that really copied clears"
    );
}

// ------------------------------------------------------------------------ //
//                            cursor continuity                             //
//                                                                          //
//  `workspace-session`'s "Operation intent preserves useful cursor         //
//  continuity". Every expected row below is read out of the fixture's own   //
//  view order before the operation runs — no position is typed in.          //
// ------------------------------------------------------------------------ //

/// The audit finding in the shape a user meets it: the current row sits in
/// the middle of the listing and the operation removes it.
///
/// Two assertions, and the second is the actual bug: an absent cursor plus a
/// relative movement lands on the FIRST row of the view (`workspace::cursor`'s
/// documented rule), so a cursor that merely reads as absent sends the next
/// Down back to the top of the folder.
#[test]
fn a_removed_current_row_lands_the_cursor_on_the_survivor_at_its_former_position() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[2].clone();
    let survivor = order[3].clone();
    let next_down = order[4].clone();

    wire.mark(&removed);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(removed.as_str()),
        "select.toggle_at must leave the cursor on the row it toggled"
    );
    let former = wire.index_of(&removed);

    let job = wire.delete(&[&removed]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, &removed);

    let window = wire.poll();
    assert_eq!(
        window.cursor_index,
        Some(former),
        "the survivor now at the removed row's former position becomes current"
    );
    assert_eq!(wire.cursor_name().as_deref(), Some(survivor.as_str()));

    wire.cursor_down();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(next_down.as_str()),
        "the next Down must step on from the reconciled row, not restart at the first"
    );
}

/// The ordinary multi-select shape: the user marks a block, the cursor ends
/// on the last row of it, and the whole block leaves.
///
/// The discriminating part is that rows BEFORE the cursor went too, so the
/// survivor at the cursor's raw former index is no longer the nearest one —
/// `f.txt` sits there, two rows past where the block was. "Its former ordered
/// position" is the position among survivors, which is `e.txt`.
#[test]
fn moving_a_block_out_from_under_the_cursor_lands_on_the_first_survivor_after_it() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let block: Vec<String> = order[1..4].to_vec();
    let nearest = order[4].clone();
    let further = order[5].clone();
    assert_ne!(
        nearest, further,
        "the fixture must be able to tell the nearest survivor from a farther one"
    );

    for name in &block {
        wire.mark(name);
    }
    let last_marked = block.last().expect("the block is not empty").clone();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(last_marked.as_str()),
        "the cursor must end on the last row the user marked"
    );

    let carried: Vec<&str> = block.iter().map(String::as_str).collect();
    let job = wire.move_out(&carried);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    for name in &block {
        wire.watch_removed(&script, name);
    }

    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(nearest.as_str()),
        "the cursor must land on the first survivor after the block, not on \
         whatever ended up at its raw former index"
    );
    assert_eq!(
        window.cursor_index,
        Some(wire.index_of(&nearest)),
        "and the reported cursor index must be that survivor's own position"
    );
}

/// The spec's scenario, verbatim: the last two of six rows are moved out
/// while the current row is in that tail. There is no survivor at the former
/// position any more, so the preceding survivor — the last surviving row —
/// becomes current.
#[test]
fn moving_out_the_tail_the_cursor_sat_in_leaves_the_last_surviving_row_current() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let tail: Vec<String> = order[all.len() - 2..].to_vec();
    let last_survivor = order[all.len() - 3].clone();

    for name in &tail {
        wire.mark(name);
    }
    let carried: Vec<&str> = tail.iter().map(String::as_str).collect();
    let job = wire.move_out(&carried);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    for name in &tail {
        wire.watch_removed(&script, name);
    }

    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(last_survivor.as_str()),
        "the tail is gone, so the preceding survivor becomes current"
    );
    assert_eq!(
        window.cursor_index,
        Some(window.total + u64::from(window.has_parent_entry) - 1)
    );

    wire.cursor_down();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(last_survivor.as_str()),
        "Down at the last row stops there — it must not restart at the first"
    );
}

/// A truly empty listing gets no invented cursor, and the pane keeps keyboard
/// focus: the next Down is a no-op on an empty view, not a jump into another
/// pane.
#[test]
fn emptying_a_root_without_a_parent_row_leaves_no_cursor_and_keeps_the_pane_focused() {
    let vfs = Arc::new(
        FakeVfs::builder()
            .file_with_content("/only.txt", payload(0))
            .build(),
    );
    let script = vfs.watch_script(&vp("/"));
    let mut wire = Wire::plain_root(&vfs);
    wire.settle(1);
    let before = wire.peek();
    assert!(
        !before.has_parent_entry && before.rows.iter().all(|row| !row.is_parent),
        "a namespace root has no parent row"
    );

    let only = wire.content_names()[0].clone();
    wire.mark(&only);
    let side_before = wire.ws.active_side();
    let tab_before = wire.ws.column(side_before).active().id();

    let job = wire.submit(
        JobSubmission::Delete {
            targets: vec![rp("/only.txt")],
            recursive: false,
            read_only: quickthorn_api::ReadOnlyPolicy::Fail,
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp("/only.txt"),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("only.txt to leave the listing", || {
        !wire.peek().rows.iter().any(|row| row.name == "only.txt")
    });

    let window = wire.poll();
    assert_eq!(window.total, 0, "the fixture must really be empty now");
    assert_eq!(window.cursor_index, None, "nothing to be current on");
    assert_eq!(
        wire.cursor_id(),
        None,
        "and no dangling id left behind either"
    );
    assert_eq!(
        wire.ws.active_side(),
        side_before,
        "reconciliation must not move keyboard focus to the other pane"
    );
    assert_eq!(wire.ws.column(side_before).active().id(), tab_before);

    wire.cursor_down();
    assert_eq!(
        wire.cursor_id(),
        None,
        "an empty view has nothing to land on"
    );
}

/// A stored entry named `..` is content. The real parent entry is the row
/// whose flag is set, and it stays at view index 0 when the other content
/// goes. The cursor lands on the stored entry, which is a real row.
#[test]
fn a_stored_dotdot_entry_is_content_and_the_flag_marks_the_parent() {
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir(SOURCE_DIR)
            .dir(DEST_DIR)
            .dir_named(SOURCE_DIR, "..")
            .file_with_content(&source("only.txt"), payload(0))
            .build(),
    );
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(2);

    let before = wire.peek();
    assert!(
        before.has_parent_entry
            && before
                .rows
                .first()
                .is_some_and(|row| row.is_parent && row.name == ".."),
        "the real parent entry leads the view"
    );
    assert!(
        before
            .rows
            .iter()
            .any(|row| row.name == ".." && !row.is_parent),
        "a stored entry named .. is content"
    );

    wire.mark("only.txt");
    let job = wire.delete(&["only.txt"]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, "only.txt");

    let window = wire.poll();
    assert_eq!(window.total, 1, "the stored .. entry remains content");
    assert!(window.rows[0].is_parent && window.rows[0].name == "..");
    let stored = window
        .rows
        .iter()
        .position(|row| row.name == ".." && !row.is_parent)
        .expect("stored .. stays a content row");
    assert_eq!(
        window.cursor_index,
        Some(stored as u64),
        "the cursor lands on the stored content row, not the flagged parent"
    );
    assert!(!window.rows[stored].is_parent);
}

/// Rename follows the destination the job confirmed into its new sort
/// position — and it does so for a cursor-only operation, with nothing marked
/// at all, which is how a rename is actually driven.
#[test]
fn a_confirmed_rename_carries_the_cursor_into_its_new_sort_position() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let renamed_to = "zz.txt";
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let subject = order[0].clone();
    wire.cursor_to(&subject);
    let former = wire.index_of(&subject);
    assert!(
        wire.marked_now().is_empty(),
        "a rename marks nothing — the capture has to come from the cursor"
    );

    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(&subject)),
            to: rp(&source(renamed_to)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    // A real watcher reports the two halves of a rename separately. The
    // destination first, deliberately: delivering the removal first would free
    // the cursor's slot for the new name to be recycled into, and the cursor
    // would then appear to "follow" the rename purely because the id was
    // reused — proving nothing about following a confirmed destination.
    wire.watch_created(&script, renamed_to);
    wire.watch_removed(&script, &subject);

    let landed = wire.index_of(renamed_to);
    assert_ne!(
        landed, former,
        "the rename must actually move the row in sort order, or this proves nothing"
    );
    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(renamed_to),
        "the renamed item stays current, at its new place"
    );
    assert_eq!(window.cursor_index, Some(landed));

    let before_it = wire.view_names()[landed as usize - 1].clone();
    wire.execute("cursor.up", serde_json::Value::Null);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(before_it.as_str()),
        "movement continues from the renamed row's new position"
    );
}

/// Order one of the race the audit flagged: the job's completion is
/// reconciled BEFORE the watch event removing the row arrives. Nothing may be
/// moved while the row is still listed — and the intent must survive to land
/// once the removal does arrive.
#[test]
fn a_completion_that_arrives_before_the_watch_event_still_lands_the_cursor() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[1].clone();
    let survivor = order[2].clone();

    wire.mark(&removed);
    let job = wire.delete(&[&removed]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    // The panel poll reconciles here, while the row is still in the listing.
    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(removed.as_str()),
        "a row that is still listed keeps the cursor — nothing to reconcile yet"
    );
    assert_eq!(window.cursor_index, Some(wire.index_of(&removed)));

    wire.watch_removed(&script, &removed);
    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "once the removal lands, the cursor follows to the nearest survivor"
    );
    assert_eq!(window.cursor_index, Some(wire.index_of(&survivor)));
}

/// The other order: the watch event removes the row while the job is still
/// running, so by the time completion reconciles the row is already gone.
#[test]
fn a_watch_removal_that_lands_before_the_completion_still_lands_the_cursor() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[1].clone();
    let survivor = order[2].clone();

    wire.mark(&removed);
    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);

    // Held at its first write, so this really is the watcher winning the race.
    wire.watch_removed(&script, &removed);
    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the removal having landed first must not cost the cursor its place"
    );
    assert_eq!(window.cursor_index, Some(wire.index_of(&survivor)));
}

/// Newer user input wins: the user moved the cursor while the job ran, so
/// completion leaves it exactly where they put it.
#[test]
fn a_cursor_the_user_moved_while_the_job_ran_is_not_moved_by_its_completion() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[1].clone();
    let chosen = order[3].clone();

    wire.mark(&removed);
    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);

    wire.cursor_to(&chosen);
    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::SupersededByContext,
        "a cursor the user moved is the user's context moving on"
    );
    wire.watch_removed(&script, &removed);
    wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(chosen.as_str()),
        "completion must not pull the cursor back off the row the user chose"
    );
}

/// The same rule reached through a re-sort. The cursor's own row is removed,
/// so "left alone" has to be asserted on the id the tab still holds: an
/// implementation that reconciled anyway would have replaced it.
#[test]
fn re_sorting_while_the_job_runs_leaves_the_cursor_where_the_user_left_it() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let removed = wire.content_names()[1].clone();
    wire.mark(&removed);
    let untouched = wire.cursor_id();
    assert!(untouched.is_some(), "the fixture must start with a cursor");

    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);
    wire.execute(
        "view.sort",
        serde_json::json!({ "key": "Size", "direction": "Desc" }),
    );

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::SupersededByContext
    );
    wire.watch_removed(&script, &removed);
    let window = wire.poll();

    assert_eq!(
        wire.cursor_id(),
        untouched,
        "reconciliation must not touch the cursor of a view the user re-sorted"
    );
    assert_eq!(window.cursor_index, None);
}

/// And through a filter change.
#[test]
fn filtering_while_the_job_runs_leaves_the_cursor_where_the_user_left_it() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let removed = wire.content_names()[1].clone();
    wire.mark(&removed);
    let untouched = wire.cursor_id();

    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);
    // A pattern every fixture row matches: the rows stay visible, and the only
    // thing that changed is the user's view of them.
    wire.execute("nav.quick_filter", serde_json::json!({ "pattern": ".txt" }));

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::SupersededByContext
    );
    wire.watch_removed(&script, &removed);
    let window = wire.poll();

    assert_eq!(
        wire.cursor_id(),
        untouched,
        "reconciliation must not touch the cursor of a view the user filtered"
    );
    assert_eq!(window.cursor_index, None);
}

/// The user navigated the tab away while the job ran. Completion must not
/// pull them back to the directory the operation started in.
#[test]
fn a_tab_that_navigated_away_while_the_job_ran_is_not_pulled_back() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let removed = wire.content_names()[1].clone();
    wire.mark(&removed);
    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);

    let elsewhere = vp("/");
    wire.ws
        .navigate(PaneSide::Left, elsewhere.clone())
        .expect("the user must be able to navigate away");

    // The phase-4 navigation landing owns the new directory's initial cursor.
    until("new directory cursor", || {
        wire.poll();
        wire.cursor_id().is_some()
    });
    let navigation_cursor = wire.cursor_id();
    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    // Navigation moves both revisions the capture recorded — it opens a fresh
    // session (dropping the marks) and it is the user's context moving on — so
    // which guard reports first is not the point. Not applying is.
    let report = only(wire.reconcile());
    assert_ne!(
        report.outcome,
        ReconciliationOutcome::Applied,
        "a capture whose tab the user navigated away must not apply"
    );

    until("the tab to settle where the user navigated", || {
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .is_complete()
    });
    wire.poll();
    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &elsewhere,
        "completion must leave the tab where the user navigated it"
    );
    assert!(
        !wire.content_names().is_empty(),
        "the fixture's new directory has rows for a stray cursor to land on"
    );
    assert_eq!(
        wire.cursor_id(),
        navigation_cursor,
        "the job must preserve the new directory's own initial cursor"
    );
}

/// Reconciling a background tab must not activate its pane or its tab. The
/// background tab's own cursor still follows the removal — that is the point
/// of doing it at all — but focus stays exactly where the user put it.
#[test]
fn reconciling_a_background_tab_moves_no_pane_or_tab_focus() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[1].clone();
    let survivor = order[2].clone();
    wire.mark(&removed);
    let background = wire.ws.column(PaneSide::Left).active().id();

    let job = wire.delete(&[&removed]);

    // The user switches to the other pane's tab while the job runs.
    let chosen = wire.ws.column(PaneSide::Right).active().id();
    wire.ws
        .activate_tab_by_id(chosen)
        .expect("the user must be able to switch panes");

    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, &removed);

    let window = match wire.ask(Query::ListWindow {
        tab: background,
        offset: 0,
        len: 256,
    }) {
        Ok(QueryResult::Window(window)) => window,
        other => panic!("Query::ListWindow must answer a window, got {other:?}"),
    };
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "a background tab's cursor is reconciled like any other"
    );
    assert_eq!(window.cursor_index, Some(wire.index_of(&survivor)));
    assert_eq!(
        wire.ws.active_side(),
        PaneSide::Right,
        "reconciling a background tab must not activate its pane"
    );
    assert_eq!(
        wire.ws.column(PaneSide::Right).active().id(),
        chosen,
        "nor its tab"
    );
}

/// A `Rescan` between submission and completion keeps the captured ids (UX
/// audit 2026-11-17 reconcile), so the cursor stays on its file through the
/// rescan and reconciliation applies; once the move lands, the cursor leaves
/// the moved row for a surviving one.
#[test]
fn a_rescan_between_submission_and_completion_keeps_the_capture_usable() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let gate = Gate::new(0);
    let mut wire = Wire::open(&vfs, StagedProvider::gated(&vfs, &gate));
    wire.settle(all.len());

    let removed = wire.content_names()[1].clone();
    wire.mark(&removed);
    let job = wire.move_out(&[&removed]);
    until("the job to start running", || gate.arrivals() >= 1);

    let generation_before = wire
        .ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file fixture")
        .session()
        .generation();
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(SOURCE_DIR),
        kind: quickthorn_vfs::WatchEventKind::Rescan,
    });
    until("the rescan to land", || {
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation()
            > generation_before
    });

    wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(removed.as_str()),
        "the cursor stays on its file through the rescan"
    );

    gate.open();
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(
        only(wire.reconcile()).outcome,
        ReconciliationOutcome::Applied,
        "a rescan keeps ids, so the capture still applies"
    );

    wire.watch_removed(&script, &removed);
    wire.poll();
    let cursor = wire
        .cursor_name()
        .expect("the cursor lands on a surviving row");
    assert_ne!(cursor, removed, "the cursor leaves the moved row");
}

/// A new file that appears right after the cursor's row is removed must not
/// take over the cursor's `EntryId`: the cursor would silently sit on that
/// stranger instead of landing on the survivor at the former position.
#[test]
fn a_new_file_does_not_take_over_the_cursor_of_a_removed_row() {
    let all = ["a.txt", "b.txt", "c.txt", "z.txt"];
    let stranger = "zzz.txt";
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let removed = order[0].clone();
    let survivor = order[1].clone();
    let renamed = order[3].clone();

    wire.mark(&removed);
    let job = wire.delete(&[&removed]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    // No poll yet: the removal lands first, freeing the cursor's slot.
    wire.watch_removed(&script, &removed);

    // An unrelated rename, reported as a `Created` while the removed row's
    // slot is the only vacant one in the table.
    let rename = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(&renamed)),
            to: rp(&source(stranger)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(rename), JobState::Completed);
    wire.watch_created(&script, stranger);
    wire.watch_removed(&script, &renamed);
    assert_eq!(
        wire.cursor_name(),
        None,
        "the removed row's id must not name the new file"
    );

    let window = wire.poll();
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the cursor lands on the survivor at the former position"
    );
    assert_eq!(window.cursor_index, Some(wire.index_of(&survivor)));
}

// ------------------------------------------- trash and multi-rename marks ---
//
// Both are ordinary removals of the marked source: a trash IS the everyday
// delete in this product, and a multi-rename replaces each marked row with
// its new name. Neither recorded a capture until now, so their marks never
// reconciled.

/// A trash job is the ordinary delete: the marks it proved it removed are
/// cleared, and a marked row it never touched keeps its mark.
#[test]
fn a_completed_trash_clears_only_the_marks_it_removed() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let trashed = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    // Every row marked, so clearing the right subset is a real choice rather
    // than "clear everything".
    for name in all {
        wire.mark(name);
    }
    let untouched: Vec<String> = all
        .iter()
        .filter(|name| !trashed.contains(name))
        .map(|name| (*name).to_owned())
        .collect();
    assert!(
        !untouched.is_empty(),
        "the fixture must keep a marked row the job never names"
    );

    let job = wire.submit(
        JobSubmission::Trash {
            targets: trashed.iter().map(|name| rp(&source(name))).collect(),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    assert_eq!(
        names_in(&vfs, SOURCE_DIR),
        untouched,
        "the trash must really have removed those files"
    );
    assert_eq!(
        wire.marked_after_poll(),
        untouched,
        "exactly the trashed sources lose their marks"
    );
}

/// A multi-rename replaces each renamed row with a new name, so its marks
/// reconcile exactly like a rename's. The rows the rules left `Unchanged` are
/// never part of the job and keep their marks.
#[test]
fn a_completed_multi_rename_clears_only_the_marks_it_renamed() {
    let all = ["alpha.txt", "beta.txt", "gamma.txt"];
    // A literal substring only one basename contains, so the other two rows
    // preview as Unchanged and never enter the job.
    let search = "al";
    let replace = "AL";
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }
    let renamed: Vec<String> = all
        .iter()
        .filter(|name| name.contains(search))
        .map(|name| (*name).to_owned())
        .collect();
    let unchanged: Vec<String> = all
        .iter()
        .filter(|name| !name.contains(search))
        .map(|name| (*name).to_owned())
        .collect();
    assert_eq!(
        renamed.len(),
        1,
        "the fixture must rename some rows and leave others alone"
    );
    assert!(!unchanged.is_empty());

    wire.execute(
        "file.multi_rename.apply",
        serde_json::json!({ "search": search, "replace": replace }),
    );
    until("the multi-rename job to finish", || {
        wire.all_jobs_terminal()
    });

    let after = names_in(&vfs, SOURCE_DIR);
    for name in &renamed {
        assert!(
            !after.contains(name),
            "{name} must have been renamed away, got {after:?}"
        );
        assert!(
            after.contains(&name.replace(search, replace)),
            "the renamed file must exist under its new name, got {after:?}"
        );
    }
    assert_eq!(
        wire.marked_after_poll(),
        unchanged,
        "only the rows the job actually renamed lose their marks"
    );
}

// ----------------------------------------------------- the cursor outcome ---
//
// The report already counts marks. This is the other half the pane needs: a
// bounded statement of which cursor rule fired — never a path, an id, or the
// captured set (repo rule P1).

/// Two operations over one fixture, each reporting its own cursor rule: one
/// that never named the cursor's row at all, and one that took it away.
#[test]
fn the_report_says_which_cursor_rule_applied() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let first = order[0].clone();
    let bystander = order[3].clone();

    // The cursor is on a row this job never names, so there is nothing to
    // reconcile about it.
    wire.mark(&first);
    wire.cursor_to(&bystander);
    let job = wire.delete(&[&first]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, &first);

    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::Unaffected);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(bystander.as_str()),
        "and the cursor really did stay where the user left it"
    );

    // Now the cursor's own row goes, with the listing already caught up.
    let remaining = wire.content_names();
    let subject = remaining[0].clone();
    let survivor = remaining[1].clone();
    wire.mark(&subject);
    wire.cursor_to(&subject);
    let former = wire.index_of(&subject);
    let job = wire.delete(&[&subject]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, &subject);

    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::NearestSurvivor);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the survivor at the removed row's former position took it"
    );
    assert_eq!(wire.index_of(&survivor), former);
}

/// A confirmed rename is its own rule, and the report says so rather than
/// calling it a survivor landing.
#[test]
fn a_followed_rename_is_reported_as_its_own_cursor_rule() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let renamed_to = "zz.txt";
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let subject = wire.content_names()[0].clone();
    wire.cursor_to(&subject);
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(&subject)),
            to: rp(&source(renamed_to)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_created(&script, renamed_to);
    wire.watch_removed(&script, &subject);

    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::FollowedRename);
    assert_eq!(wire.cursor_name().as_deref(), Some(renamed_to));
}

/// The race the audit flagged: the job finished before its own removal
/// reached the listing. The landing is owed, not settled, and the report says
/// that instead of claiming a cursor rule fired.
#[test]
fn a_landing_the_listing_has_not_caught_up_with_is_reported_as_waiting() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let subject = wire.content_names()[0].clone();
    let survivor = wire.content_names()[1].clone();
    wire.mark(&subject);
    wire.cursor_to(&subject);
    let job = wire.delete(&[&subject]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    // Deliberately BEFORE the watch event: the row is still listed.
    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::Waiting);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(subject.as_str()),
        "a cursor must never leave a row the user can still see"
    );

    // And the owed landing still settles on a later poll.
    wire.watch_removed(&script, &subject);
    wire.poll();
    assert_eq!(wire.cursor_name().as_deref(), Some(survivor.as_str()));
}

/// A copy removes nothing, so it owes the cursor nothing.
///
/// Both halves matter. The report is the visible one: `Waiting` means "the
/// operation is finished but its landing is not, so nothing may yet be
/// presented as settled", which is simply false about a clean copy. The second
/// is what a never-settling landing costs — it is retried on every poll, and
/// when the row does eventually go for some other reason it moves the cursor
/// out from under the operation that really removed it, which then reports a
/// refusal instead of the rule that fired.
#[test]
fn a_completed_copy_owes_the_cursor_nothing_and_leaves_the_next_operation_alone() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let subject = order[0].clone();
    let survivor = order[1].clone();

    // `select.toggle_at` leaves the cursor on the row it marked, so this is
    // the ordinary "mark the current file and copy it".
    wire.mark(&subject);
    assert_eq!(wire.cursor_name().as_deref(), Some(subject.as_str()));

    let copy = wire.copy(&[&subject], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(copy), JobState::Completed);
    let report = only(wire.reconcile());
    assert_eq!(report.job, copy);
    assert_eq!(
        report.cursor_outcome,
        CursorReconciliation::Unaffected,
        "a copy leaves its source exactly where it is — there is no landing to owe"
    );
    assert_eq!(
        names_in(&vfs, DEST_DIR),
        vec![subject.clone()],
        "the fixture must really have copied the file it reported on"
    );

    // Nothing touches the cursor, the sort or the filter in between, so
    // anything the copy left owed is still live here. The same row is now
    // removed for real, by an operation driven from the cursor.
    let delete = wire.delete(&[&subject]);
    assert_eq!(wire.wait_terminal(delete), JobState::Completed);
    wire.watch_removed(&script, &subject);

    let report = only(wire.reconcile());
    assert_eq!(report.job, delete);
    assert_eq!(
        report.cursor_outcome,
        CursorReconciliation::NearestSurvivor,
        "the operation that really removed the row is the one that lands the \
         cursor — and it must be able to say so"
    );
    assert_eq!(wire.cursor_name().as_deref(), Some(survivor.as_str()));
}

/// "How far did the cursor's former position slide up" counts rows that
/// really left — not ids that still resolve.
///
/// A predecessor's freed slot is recycled by the very next insert, exactly as
/// the cursor's own row's is, so an id that resolves may name a completely
/// different object. Counting it as a survivor leaves the former position too
/// low and lands the cursor past the survivor it belonged on.
#[test]
fn a_recycled_predecessor_slot_still_counts_as_removed_before_the_cursor() {
    let all = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"];
    let stranger = "zz.txt";
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let order = wire.content_names();
    let predecessor = order[1].clone();
    let subject = order[2].clone();
    let survivor = order[3].clone();
    let renamed = order[4].clone();

    // Marked in view order, so the cursor ends on the lower of the two.
    wire.mark(&predecessor);
    wire.mark(&subject);
    assert_eq!(wire.cursor_name().as_deref(), Some(subject.as_str()));

    let job = wire.delete(&[&predecessor, &subject]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    // The predecessor leaves first, on its own, so its slot is the only one in
    // the table's free list — and an unrelated rename reported as a `Created`
    // then recycles that exact `EntryId` onto a different object.
    wire.watch_removed(&script, &predecessor);
    let rename = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(&renamed)),
            to: rp(&source(stranger)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(rename), JobState::Completed);
    wire.watch_created(&script, stranger);
    wire.watch_removed(&script, &renamed);
    wire.watch_removed(&script, &subject);

    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::NearestSurvivor);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the cursor belongs on the first survivor after the removed block; a \
         recycled slot must not be mistaken for a predecessor that stayed"
    );
}

/// `Waiting` is a promise, not a verdict — "the operation is finished but its
/// landing is not, so nothing may yet be presented as settled". The only
/// thing a frontend can poll for that answer is the tab's retained report
/// (`Workspace::last_operation_reconciliation`, which is exactly what
/// `quickthorn-cli`'s `query reconciliation` reads), so a pane that correctly
/// refuses to present the job as done needs that report to be revised when
/// the owed landing finally settles.
///
/// Everything but the cursor rule must stay as filed: the revision is a
/// second sentence about the same completion, not a second report.
#[test]
fn a_settled_landing_revises_the_report_that_said_it_was_waiting() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let subject = wire.content_names()[0].clone();
    let survivor = wire.content_names()[1].clone();
    wire.cursor_to(&subject);
    let job = wire.delete(&[&subject]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);

    // Deliberately BEFORE the watch event, so the landing really is owed.
    let filed = only(wire.reconcile());
    assert_eq!(filed.cursor_outcome, CursorReconciliation::Waiting);
    assert_eq!(
        wire.retained(),
        Some(filed),
        "the completion files its report the moment it reconciles"
    );

    wire.watch_removed(&script, &subject);
    wire.poll();

    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the owed landing really did settle"
    );
    let revised = wire.retained().expect("the tab keeps exactly one report");
    assert_eq!(
        revised.cursor_outcome,
        CursorReconciliation::NearestSurvivor,
        "and the retained report names the rule that actually fired"
    );
    assert_eq!(
        OperationReconciliation {
            cursor_outcome: filed.cursor_outcome,
            ..revised
        },
        filed,
        "nothing else about the completion's report may change"
    );
}

/// The revision belongs to the completion that filed the intent, and to no
/// other. A copy that finishes while an older landing is still owed files its
/// own report over the tab's single retained slot; when the older intent then
/// settles it must leave that newer report alone.
///
/// Discriminating by construction: the two rules differ
/// (`NearestSurvivor` for the delete's owed landing, `Unaffected` for the
/// copy), so a revision that ignored which job it belonged to would relabel
/// the copy as having landed the cursor.
#[test]
fn an_owed_landing_never_relabels_a_newer_completions_report() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    let subject = wire.content_names()[0].clone();
    let survivor = wire.content_names()[1].clone();
    wire.cursor_to(&subject);
    let delete = wire.delete(&[&subject]);
    assert_eq!(wire.wait_terminal(delete), JobState::Completed);
    let owed = only(wire.reconcile());
    assert_eq!(owed.job, delete);
    assert_eq!(owed.cursor_outcome, CursorReconciliation::Waiting);

    // A second completion lands while the first one's landing is still owed.
    // It copies a row the cursor is not on, so it owes the cursor nothing.
    // Marked by pattern rather than with `select.toggle_at`, which would move
    // the cursor and so abandon the owed landing this test is about.
    wire.execute("select.pattern", serde_json::json!({ "pattern": survivor }));
    assert_eq!(wire.marked_now(), vec![survivor.clone()]);
    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(subject.as_str()),
        "marking by pattern must leave the cursor where the delete left it"
    );
    let copy = wire.copy(&[&survivor], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(copy), JobState::Completed);
    let newer = only(wire.reconcile());
    assert_eq!(newer.job, copy);
    assert_eq!(newer.cursor_outcome, CursorReconciliation::Unaffected);
    assert_eq!(
        wire.retained(),
        Some(newer),
        "the newer completion owns the tab's retained slot"
    );

    // Now the older landing settles.
    wire.watch_removed(&script, &subject);
    wire.poll();

    assert_eq!(
        wire.cursor_name().as_deref(),
        Some(survivor.as_str()),
        "the older landing really did settle, so there was a revision to make"
    );
    assert_eq!(
        wire.retained(),
        Some(newer),
        "the copy's report is not the delete's to rewrite"
    );
}

#[test]
fn navigating_away_revises_a_waiting_cursor_report_as_superseded() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.cursor_to(all[0]);
    let job = wire.delete(&[all[0]]);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    let filed = only(wire.reconcile());
    assert_eq!(filed.cursor_outcome, CursorReconciliation::Waiting);

    wire.execute("nav.parent", serde_json::Value::Null);
    wire.poll();
    assert_eq!(
        wire.retained(),
        Some(OperationReconciliation {
            cursor_outcome: CursorReconciliation::Superseded,
            ..filed
        }),
        "navigation cancelled the owed landing, so its report cannot stay Waiting"
    );
}

/// Undo and Redo of a rename move the row like the rename did. Without a
/// landing the pane was left with no current row at all.
#[test]
fn undo_and_redo_of_a_rename_keep_the_renamed_item_current() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let renamed_to = "zz.txt";
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    let _queue = wire.attach_undo_engine(&vfs);
    wire.settle(all.len());
    wire.cursor_to(all[0]);

    let follow = |wire: &mut Wire, job, from: &str, to: &str| {
        assert_eq!(wire.wait_terminal(job), JobState::Completed);
        // The arrival first, so the freed slot cannot be reused for it.
        wire.watch_created(&script, to);
        wire.watch_removed(&script, from);
        let index = wire.index_of(to);
        wire.poll();
        assert_eq!(wire.cursor_name().as_deref(), Some(to));
        index
    };
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(all[0])),
            to: rp(&source(renamed_to)),
        },
        ConflictPolicy::Fail,
    );
    let renamed_index = follow(&mut wire, job, all[0], renamed_to);
    let job = wire.run_reversal("file.undo");
    let undone_index = follow(&mut wire, job, renamed_to, all[0]);
    assert_ne!(renamed_index, undone_index, "undo must move the row");
    let job = wire.run_reversal("file.redo");
    follow(&mut wire, job, all[0], renamed_to);
}

#[test]
fn undo_that_removes_the_current_item_lands_on_its_neighbour() {
    let vfs = tree(&["a.txt", "z.txt"]);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    let _queue = wire.attach_undo_engine(&vfs);
    wire.settle(2);
    let job = wire.submit(
        JobSubmission::Copy {
            options: Default::default(),
            sources: vec![rp(&source("a.txt"))],
            destination: rp(DEST_DIR),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    let job = wire.submit(
        JobSubmission::CreateFile {
            path: rp(&source("m.txt")),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_created(&script, "m.txt");
    wire.poll();
    wire.cursor_to("m.txt");

    let job = wire.run_reversal("file.undo");
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_removed(&script, "m.txt");
    wire.poll();
    assert_eq!(wire.cursor_name().as_deref(), Some("z.txt"));
}

#[test]
fn a_rename_never_follows_a_same_name_destination_replacement() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir(SOURCE_DIR)
            .dir(DEST_DIR)
            .file_with_content(&source(all[0]), b"same".to_vec())
            .file_with_content(&source(all[1]), b"same".to_vec())
            .file_with_content(&source(all[2]), b"same".to_vec())
            .build(),
    );
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.cursor_to(all[0]);
    let destination = "zz.txt";
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(all[0])),
            to: rp(&source(destination)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    // Replace the renamed object with an equal-size file before either watch
    // event arrives. Names and displayed metadata cannot distinguish it.
    vfs.delete(
        &vp(&source(destination)),
        quickthorn_vfs::DeleteMode::Single,
    )
    .expect("remove renamed object");
    vfs.rename(
        &vp(&source(all[1])),
        &vp(&source(destination)),
        quickthorn_vfs::RenameOptions::default(),
    )
    .expect("put a different object at destination");
    wire.watch_created(&script, destination);
    wire.watch_removed(&script, all[0]);
    let report = only(wire.reconcile());
    assert_eq!(report.cursor_outcome, CursorReconciliation::Superseded);
    assert_ne!(wire.cursor_name().as_deref(), Some(destination));
}

#[test]
fn a_rename_without_provider_identity_never_claims_to_follow_its_destination() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let provider = Arc::new(StagedProvider {
        inner: Arc::clone(&vfs),
        gate: None,
        fail_writes_to: Vec::new(),
        omit_identity: true,
        explicit_identity: false,
    });
    let provider: Arc<dyn VfsProvider + Send + Sync> = provider;
    let ws = Workspace::new(mounts(Arc::clone(&provider)), vp(SOURCE_DIR), vp(DEST_DIR))
        .expect("workspace");
    let mut wire = Wire {
        ws,
        registry: build_registry().expect("registry"),
        keymap: default_keymap().expect("keymap"),
    };
    wire.ws.attach_engine(Arc::new(quickthorn_ops::Engine::new(
        provider,
        wire.ws.job_event_sink(),
    )));
    wire.settle(all.len());
    wire.cursor_to(all[0]);
    let destination = "zz.txt";
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source(all[0])),
            to: rp(&source(destination)),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_created(&script, destination);
    wire.watch_removed(&script, all[0]);
    assert_eq!(
        only(wire.reconcile()).cursor_outcome,
        CursorReconciliation::Superseded
    );
    assert_ne!(wire.cursor_name().as_deref(), Some(destination));
}

#[test]
fn workspace_query_reconciles_copy_marks_and_restore_without_a_list_window_poll() {
    let vfs = tree(&["a.txt", "b.txt"]);
    let mut wire = Wire::plain(&vfs);
    wire.settle(2);
    wire.mark("a.txt");
    wire.mark("b.txt");
    let job = wire.copy(&["a.txt", "b.txt"], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(wire.marked_now(), ["a.txt", "b.txt"]);

    let snapshot = match wire.ask(Query::Workspace).expect("workspace query") {
        QueryResult::Workspace(snapshot) => snapshot,
        other => panic!("expected workspace, got {other:?}"),
    };
    let active = snapshot
        .left
        .tabs
        .iter()
        .find(|tab| tab.tab == snapshot.left.active_tab)
        .expect("active source tab");
    assert!(
        active.restore_previous_available,
        "terminal Copy must expose Restore through Workspace alone"
    );
    assert!(
        wire.marked_now().is_empty(),
        "Workspace must reconcile source marks even without listing invalidation"
    );
    assert_eq!(names_in(&vfs, DEST_DIR), ["a.txt", "b.txt"]);
}

#[test]
fn context_menu_preparation_does_not_replace_the_previous_copy_selection() {
    let vfs = tree(&["bravo.txt", "delta.txt"]);
    let mut wire = Wire::plain(&vfs);
    wire.settle(2);
    wire.mark("bravo.txt");
    wire.mark("delta.txt");
    let job = wire.copy(&["bravo.txt", "delta.txt"], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.ask(Query::Workspace)
        .expect("workspace reconciliation");
    assert!(wire.marked_now().is_empty());
    wire.execute(
        "select.context_prepare",
        serde_json::json!({"index": wire.index_of("bravo.txt")}),
    );
    assert!(wire.marked_now().is_empty());
    wire.execute("select.restore_previous", serde_json::Value::Null);
    assert_eq!(wire.marked_after_poll(), ["bravo.txt", "delta.txt"]);
}

// Phase 4: Windows-style fast listings omit IDs; one explicit arrival probe
// supplies evidence without changing enumeration cost or accepting names alone.
fn fast_listing_wire(vfs: &Arc<FakeVfs>) -> Wire {
    let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(StagedProvider {
        inner: Arc::clone(vfs),
        gate: None,
        fail_writes_to: Vec::new(),
        omit_identity: true,
        explicit_identity: true,
    });
    let ws = Workspace::new(mounts(Arc::clone(&provider)), vp(SOURCE_DIR), vp(DEST_DIR)).unwrap();
    let mut wire = Wire {
        ws,
        registry: build_registry().unwrap(),
        keymap: default_keymap().unwrap(),
    };
    wire.ws.attach_engine(Arc::new(quickthorn_ops::Engine::new(
        provider,
        wire.ws.job_event_sink(),
    )));
    wire
}

#[test]
fn phase4_named_rename_follows_explicit_identity_from_a_fast_listing() {
    let vfs = tree(&["a.txt", "b.txt"]);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = fast_listing_wire(&vfs);
    wire.settle(2);
    wire.cursor_to("a.txt");
    let job = wire.submit(
        JobSubmission::Rename {
            from: rp(&source("a.txt")),
            to: rp(&source("z.txt")),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    wire.watch_created(&script, "z.txt");
    wire.watch_removed(&script, "a.txt");
    until("verified renamed arrival", || {
        wire.poll();
        wire.cursor_name().as_deref() == Some("z.txt")
    });
    assert_eq!(
        wire.retained().unwrap().cursor_outcome,
        CursorReconciliation::FollowedRename
    );
}

#[test]
fn phase4_new_folder_waits_for_its_watch_and_preserves_newer_input() {
    for newer_input in [false, true] {
        let vfs = tree(&["a.txt", "b.txt"]);
        let script = vfs.watch_script(&vp(SOURCE_DIR));
        let mut wire = fast_listing_wire(&vfs);
        wire.settle(2);
        wire.cursor_to("a.txt");
        let job = wire.submit(
            JobSubmission::Mkdir {
                path: rp(&source("created")),
            },
            ConflictPolicy::Fail,
        );
        assert_eq!(wire.wait_terminal(job), JobState::Completed);
        assert_eq!(
            only(wire.reconcile()).cursor_outcome,
            CursorReconciliation::Waiting
        );
        if newer_input {
            wire.cursor_to("b.txt");
        }
        wire.watch_created(&script, "created");
        until("folder arrival settlement", || {
            wire.poll();
            !matches!(
                wire.retained().unwrap().cursor_outcome,
                CursorReconciliation::Waiting
            )
        });
        assert_eq!(
            wire.cursor_name().as_deref(),
            Some(if newer_input { "b.txt" } else { "created" })
        );
        assert_eq!(
            wire.retained().unwrap().cursor_outcome,
            if newer_input {
                CursorReconciliation::Superseded
            } else {
                CursorReconciliation::CreatedEntry
            }
        );
    }
}

#[test]
fn phase4_new_folder_replacement_cannot_supply_its_own_arrival_evidence() {
    let vfs = tree(&["a.txt"]);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = fast_listing_wire(&vfs);
    wire.settle(1);
    wire.cursor_to("a.txt");
    let job = wire.submit(
        JobSubmission::Mkdir {
            path: rp(&source("created")),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    vfs.delete(&vp(&source("created")), quickthorn_vfs::DeleteMode::Single)
        .unwrap();
    vfs.mkdir(&vp(&source("created"))).unwrap();
    wire.watch_created(&script, "created");
    until("replacement refusal", || {
        wire.poll();
        wire.retained()
            .is_some_and(|report| report.cursor_outcome == CursorReconciliation::Superseded)
    });
    assert_eq!(wire.cursor_name().as_deref(), Some("a.txt"));
}
