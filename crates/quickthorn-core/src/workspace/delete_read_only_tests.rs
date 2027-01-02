//! Interactive deletes ask about read-only items (change
//! `delete-read-only-and-share-trash`, task 3.2): `file.delete_permanent` and
//! the no-trash part of a confirmed `file.trash` submit `ReadOnlyPolicy::Ask`,
//! and `Command::ResolveReadOnly` answers the parked job through core.

use std::path::PathBuf;
use std::sync::Arc;

use quickthorn_api::{Command, ParkedDecisions, ReadOnlyDecision};
use quickthorn_ops::{Engine, JobState};
use quickthorn_platform::trash::FakeTrash;
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{MountTable, SetAttributesRequest, VPath, VfsProvider};
use serde_json::{json, Value};

use super::build_registry;
use crate::command::{PaneSide, Registry};
use crate::error::{ConfirmationSubject, CoreError};
use crate::workspace::Workspace;

const SHARE: &str = "/share";

fn vp(path: &str) -> VPath {
    VPath::parse(path).expect("test path")
}

fn child(name: &str) -> String {
    format!("{SHARE}/{name}")
}

struct Fixture {
    vfs: Arc<FakeVfs>,
    ws: Workspace,
    registry: Registry<Workspace>,
    engine: Arc<Engine>,
    trash: Arc<FakeTrash>,
    native_root: PathBuf,
}

/// `/share` holding `folder/inner.txt`, `locked.txt` and `plain.txt`, on a
/// FakeVfs that refuses read-only deletes the way Windows does; `read_only`
/// entries are flagged. The left pane lists `/share`.
fn fixture(read_only: &[&str]) -> Fixture {
    let native_root = std::env::temp_dir().join("quickthorn-read-only-delete-fixture");
    let vfs = FakeVfs::builder()
        .dir(SHARE)
        .dir(&child("folder"))
        .file_with_content(&child("folder/inner.txt"), b"inner".to_vec())
        .file_with_content(&child("locked.txt"), b"locked".to_vec())
        .file_with_content(&child("plain.txt"), b"plain".to_vec())
        .build()
        .refusing_read_only_deletes()
        .with_native_root(native_root.clone());
    for path in read_only {
        vfs.set_attributes(
            &vp(path),
            &SetAttributesRequest {
                read_only: Some(true),
                ..Default::default()
            },
        )
        .expect("set read-only");
    }
    let vfs = Arc::new(vfs);
    let mut mounts = MountTable::new();
    mounts.mount(
        VPath::root(),
        Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>,
    );
    let mut ws = Workspace::new(mounts, vp(SHARE), vp(SHARE)).expect("workspace");
    for side in [PaneSide::Left, PaneSide::Right] {
        let session = ws.column(side).active().file().expect("file tab").session();
        until("listing", || session.is_complete());
    }
    let trash = Arc::new(FakeTrash::new());
    let engine = Arc::new(Engine::new(vfs.clone(), ws.job_event_sink()).with_trash(trash.clone()));
    ws.attach_engine(engine.clone());
    Fixture {
        vfs,
        ws,
        registry: build_registry().expect("registry"),
        engine,
        trash,
        native_root,
    }
}

fn until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !predicate() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::yield_now();
    }
}

impl Fixture {
    fn exec(&mut self, id: &str, args: Value) -> crate::error::Result<()> {
        self.registry.dispatch(&mut self.ws, id, args)
    }

    fn exists(&self, path: &str) -> bool {
        self.vfs.metadata(&vp(path)).is_ok()
    }

    /// The one job the queue holds, once it parked on a read-only question;
    /// with the path that question names.
    fn parked_read_only_job(&self) -> (quickthorn_api::JobId, String) {
        let jobs = self.engine.jobs();
        assert_eq!(jobs.len(), 1, "one job: {jobs:?}");
        let id = jobs[0].id;
        assert_eq!(self.engine.wait(id), Some(JobState::AwaitingDecision));
        let job = self.engine.job(id).expect("job");
        match job.decisions {
            Some(ParkedDecisions::ReadOnly(question)) => (id, question.path.as_str().to_owned()),
            other => panic!("parked on {other:?}"),
        }
    }

    /// Answer the parked job through the command surface: delete, for all.
    fn delete_all_read_only(&mut self, job: quickthorn_api::JobId) {
        let generation = self.engine.job(job).expect("job").generation;
        crate::dispatch::handle_command(
            &mut self.ws,
            &self.registry,
            Command::ResolveReadOnly {
                job,
                decision: ReadOnlyDecision::Delete,
                apply_to_all: true,
                expected_generation: Some(generation),
            },
        )
        .expect("answer");
        assert_eq!(self.engine.wait(job), Some(JobState::Completed));
    }
}

/// "Interactive deletes ask", through the pane selection: the chosen
/// children become one `DeleteChildren` job that parks on the read-only child
/// and, answered, removes every chosen entry.
#[test]
fn read_only_delete_permanent_of_a_selection_parks_and_is_answered_through_core() {
    let locked = child("locked.txt");
    let mut fx = fixture(&[&locked]);
    fx.exec("select.all", Value::Null).expect("select");

    fx.exec("file.delete_permanent", json!({ "confirmed": true }))
        .expect("confirmed delete");

    let (job, path) = fx.parked_read_only_job();
    assert_eq!(fx.engine.job(job).expect("job").verb, "delete");
    assert_eq!(path, locked);
    assert!(fx.exists(&locked), "a parked item stays until answered");
    fx.delete_all_read_only(job);
    for name in ["folder", "locked.txt", "plain.txt"] {
        assert!(!fx.exists(&child(name)), "{name} must be gone");
    }
}

/// A folder and a file in a place without a trash are each refused with the
/// permanent-delete reason; confirmed, each goes to a delete job that asks
/// about its read-only item instead of failing on it.
#[test]
fn read_only_delete_of_no_trash_children_asks_after_the_permanent_fallback() {
    let inner = child("folder/inner.txt");
    let locked = child("locked.txt");
    for (name, asked) in [("folder", &inner), ("locked.txt", &locked)] {
        let mut fx = fixture(&[&inner, &locked]);
        fx.trash.set_no_trash_in(fx.native_root.join("share"));
        fx.exec("select.pattern", json!({ "pattern": name }))
            .expect("select");

        let refused = fx.exec("file.trash", Value::Null).expect_err("must ask");
        assert!(
            matches!(
                &refused,
                CoreError::ConfirmationRequired {
                    subject: ConfirmationSubject::TrashPermanentFallback(target),
                    ..
                } if target.contains(name)
            ),
            "{name}: {refused:?}"
        );
        assert!(fx.engine.jobs().is_empty(), "{name}");
        fx.exec("file.trash", json!({ "confirmed": true }))
            .expect("confirmed");

        let (job, path) = fx.parked_read_only_job();
        assert_eq!(fx.engine.job(job).expect("job").verb, "delete", "{name}");
        assert_eq!(&path, asked, "{name}");
        fx.delete_all_read_only(job);
        assert!(!fx.exists(&child(name)), "{name} must be gone");
        assert!(fx.exists(&child("plain.txt")), "unchosen entry stays");
        assert!(fx.trash.moved_paths().is_empty(), "{name}");
    }
}

/// Search results name paths rather than a folder's children: the no-trash
/// ones go to a `Delete` job, which asks too.
#[test]
fn read_only_delete_of_no_trash_search_results_asks() {
    let locked = child("locked.txt");
    let mut fx = fixture(&[&locked]);
    fx.trash.set_no_trash_in(fx.native_root.join("share"));
    fx.exec("find.start", json!({ "name": "*.txt", "root": SHARE }))
        .expect("find");
    until("find", || fx.ws.find_session().expect("find").is_complete());
    fx.exec("find.feed_to_listbox", Value::Null).expect("feed");
    fx.exec("select.pattern", json!({ "pattern": "locked.txt" }))
        .expect("select");

    fx.exec("file.trash", json!({ "confirmed": true }))
        .expect("confirmed");

    let (job, path) = fx.parked_read_only_job();
    assert_eq!(path, locked);
    fx.delete_all_read_only(job);
    assert!(!fx.exists(&locked));
    assert!(fx.exists(&child("plain.txt")));
}
