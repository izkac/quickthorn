//! `select.restore_previous`: the one previous completed-copy selection a
//! tab remembers (`selection-model`'s "Previous copy selection can be
//! explicitly restored", change `pane-operation-reconciliation`, task 1.4).
//!
//! Driven the way a frontend drives it: marks are set with `select.toggle_at`
//! through the command registry, copies go through `Command::SubmitJob`, the
//! snapshot is written by `Workspace::reconcile_completed_operations` (the
//! same terminal-outcome pass `operation_reconciliation.rs` exercises), and
//! restore itself is `Command::Execute { id: "select.restore_previous" }`.
//!
//! One deliberate exception to "read through the wire": marks are read with
//! [`quickthorn_core::Tab::query_window`] directly (`Wire::peek`/`marked_now`)
//! rather than `Query::ListWindow`, because `Query::ListWindow` reconciles as
//! a side effect and a test asserting "the job hasn't reconciled yet" could
//! not otherwise prove it.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use quickthorn_api::{
    ApiError, Command, ConflictPolicy, ErrorPolicy, JobId, JobState, JobSubmission, PaneSide,
    Query, QueryResult, UndoInfo, VPathRepr, WindowResult,
};
use quickthorn_core::{
    build_registry, default_keymap, handle_command, handle_query, Keymap, Registry, Workspace,
};
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{ListOptions, MountTable, VPath, VfsProvider};

// ------------------------------------------------------------- fixtures ---

const SOURCE_DIR: &str = "/left";
const DEST_DIR: &str = "/right";

fn vp(path: &str) -> VPath {
    VPath::parse(path).expect("valid test path")
}

fn rp(path: &str) -> VPathRepr {
    VPathRepr::from(path)
}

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

/// Distinct content per entry, so a copy that lands the wrong bytes — or a
/// same-name replacement that gets treated as the same file — is visible
/// rather than silently equal.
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

fn until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !predicate() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

// ----------------------------------------------------------------- wire ---

struct Wire {
    ws: Workspace,
    registry: Registry<Workspace>,
    keymap: Keymap,
}

impl Wire {
    fn plain(vfs: &Arc<FakeVfs>) -> Self {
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
        let engine = quickthorn_ops::Engine::new(
            Arc::clone(vfs) as Arc<dyn VfsProvider + Send + Sync>,
            wire.ws.job_event_sink(),
        );
        wire.ws.attach_engine(Arc::new(engine));
        wire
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

    /// Like [`Self::execute`], but for a command a test expects to fail
    /// closed rather than panicking on the refusal.
    fn try_execute(&mut self, id: &str, args: serde_json::Value) -> Result<(), ApiError> {
        self.send(Command::Execute {
            binding_chord: None,
            id: id.to_owned(),
            args,
        })
        .map(|_| ())
    }

    fn restore(&mut self) -> Result<(), ApiError> {
        self.try_execute("select.restore_previous", serde_json::Value::Null)
    }

    fn peek(&self) -> WindowResult {
        self.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .query_window(0, 256)
    }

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

    fn settle(&mut self, expected: usize) {
        until("the source listing to settle", || {
            self.peek().total == expected as u64
        });
    }

    fn index_of(&self, name: &str) -> u64 {
        let window = self.peek();
        window
            .rows
            .iter()
            .position(|row| row.name == name)
            .map(|at| at as u64)
            .unwrap_or_else(|| panic!("{name} must be in the source view"))
    }

    fn mark(&mut self, name: &str) {
        let index = self.index_of(name);
        self.execute("select.toggle_at", serde_json::json!({ "index": index }));
    }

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

    fn job(&mut self, id: JobId) -> quickthorn_api::JobInfo {
        match self.ask(Query::Job { job: id }) {
            Ok(QueryResult::Job(Some(info))) => info,
            other => panic!("Query::Job must find {id}, got {other:?}"),
        }
    }

    fn wait_terminal(&mut self, id: JobId) -> JobState {
        until("the job to reach a terminal state", || {
            self.job(id).state.is_terminal()
        });
        self.job(id).state
    }

    fn reconcile(&mut self) -> Vec<quickthorn_core::OperationReconciliation> {
        self.ws.reconcile_completed_operations()
    }

    /// Run a copy of `names` to completion and reconcile it — the one moment
    /// a previous-selection snapshot is ever written.
    fn copy_and_reconcile(&mut self, names: &[&str]) {
        let job = self.copy(names, ConflictPolicy::Fail);
        assert_eq!(self.wait_terminal(job), JobState::Completed);
        let reports = self.reconcile();
        assert_eq!(
            reports.len(),
            1,
            "exactly one capture must reconcile, got {reports:?}"
        );
        assert_eq!(
            reports[0].outcome,
            quickthorn_core::ReconciliationOutcome::Applied,
            "the fixture copy must reconcile cleanly"
        );
    }

    fn jobs_len(&mut self) -> usize {
        match self.ask(Query::Jobs) {
            Ok(QueryResult::Jobs(jobs)) => jobs.len(),
            other => panic!("Query::Jobs must answer a list, got {other:?}"),
        }
    }

    /// The settled undo state: a finished copy keeps it `Busy` for a moment
    /// while its undo record is being saved.
    fn undo_info(&mut self) -> UndoInfo {
        let mut settled = None;
        until("the undo record to be saved", || {
            settled = match self.ask(Query::Undo) {
                Ok(QueryResult::Undo(info)) => {
                    (info.state != quickthorn_api::UndoState::Busy).then_some(info)
                }
                other => panic!("Query::Undo must answer, got {other:?}"),
            };
            settled.is_some()
        });
        settled.expect("until returned")
    }

    /// The source tab's own summary, off `Query::Workspace` — the wire shape
    /// that carries whether a Restore previous selection action should be
    /// offered at all.
    fn tab_snapshot(&mut self) -> quickthorn_api::TabSnapshot {
        let tab = self.ws.column(PaneSide::Left).active().id();
        match self.ask(Query::Workspace) {
            Ok(QueryResult::Workspace(snapshot)) => snapshot
                .left
                .tabs
                .into_iter()
                .find(|found| found.tab == tab)
                .unwrap_or_else(|| panic!("the source tab must be in the left pane's strip")),
            other => panic!("Query::Workspace must answer, got {other:?}"),
        }
    }

    fn restore_available(&mut self) -> bool {
        self.tab_snapshot().restore_previous_available
    }
}

// ------------------------------------------------------------------------ //
//                                 the tests                                 //
// ------------------------------------------------------------------------ //

/// The happy path: a copy clears unchanged marks, and restoring in the same
/// still-valid view re-selects exactly the surviving copied sources —
/// without submitting a job, touching a file, or moving global undo.
#[test]
fn restore_after_a_successful_copy_reselects_the_surviving_sources_without_a_job_or_undo_change() {
    let all = ["a.txt", "b.txt", "c.txt"];
    let copied = ["a.txt", "c.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in all {
        wire.mark(name);
    }

    wire.copy_and_reconcile(&copied);
    assert_eq!(
        wire.marked_after_poll(),
        vec!["b.txt".to_owned()],
        "the fixture must really have cleared the copied marks first"
    );

    let jobs_before = wire.jobs_len();
    let undo_before = wire.undo_info();
    let source_before = names_in(&vfs, SOURCE_DIR);
    let dest_before = names_in(&vfs, DEST_DIR);

    wire.restore()
        .expect("restore must succeed in a still-valid view");

    let mut expected: Vec<String> = copied.iter().map(|n| (*n).to_owned()).collect();
    expected.sort();
    assert_eq!(
        wire.marked_now(),
        expected,
        "restore must re-select exactly the surviving copied sources"
    );
    assert_eq!(
        wire.jobs_len(),
        jobs_before,
        "restore must never submit a job"
    );
    assert_eq!(
        wire.undo_info(),
        undo_before,
        "restore must never touch global undo history"
    );
    assert_eq!(
        names_in(&vfs, SOURCE_DIR),
        source_before,
        "restore must never touch a file"
    );
    assert_eq!(names_in(&vfs, DEST_DIR), dest_before);
}

/// Nothing to restore: refused with a reason, not a silent no-op.
#[test]
fn restore_with_no_snapshot_refuses_with_a_reason() {
    let vfs = tree(&["a.txt"]);
    let mut wire = Wire::plain(&vfs);
    wire.settle(1);

    let err = wire.restore().expect_err("no snapshot exists yet");
    assert!(
        !err.reason.is_empty(),
        "a refusal must carry a real reason, got {err:?}"
    );
    // It must NOT borrow `ContextScopeStale`, whose recovery is "re-prepare
    // the context-menu scope" — a frontend that branches on that kind would
    // take an action that has nothing to do with restoring marks. The kind
    // this refusal really carries is asserted below, in
    // `an_unavailable_restore_carries_its_own_error_kind`.
    assert_ne!(
        err.kind,
        quickthorn_api::ApiErrorKind::ContextScopeStale,
        "a restore refusal must not masquerade as a stale context-menu scope"
    );
    assert!(
        wire.marked_now().is_empty(),
        "restore must not have marked anything"
    );
}

/// Navigating the tab away drops the snapshot outright, even once the tab
/// returns to the same path — `Workspace::navigate_tab` always opens a fresh
/// session (design decision: "generic refresh"/navigation invalidates).
#[test]
fn navigating_the_tab_away_and_back_drops_the_snapshot() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.mark("a.txt");
    wire.copy_and_reconcile(&["a.txt"]);

    wire.ws
        .navigate(PaneSide::Left, vp(DEST_DIR))
        .expect("navigate away");
    wire.ws
        .navigate(PaneSide::Left, vp(SOURCE_DIR))
        .expect("navigate back");
    wire.settle(all.len());

    let err = wire
        .restore()
        .expect_err("navigation must have dropped the snapshot");
    assert!(!err.reason.is_empty());
    assert!(wire.marked_now().is_empty());
}

/// `nav.refresh` re-opens the tab at its current path with a fresh session —
/// a generic refresh, and one of the two things the restore requirement
/// names as invalidating.
#[test]
fn a_generic_refresh_drops_the_snapshot() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.mark("a.txt");
    wire.copy_and_reconcile(&["a.txt"]);

    wire.execute("nav.refresh", serde_json::Value::Null);
    wire.settle(all.len());

    let err = wire
        .restore()
        .expect_err("nav.refresh must have dropped the snapshot");
    assert!(!err.reason.is_empty());
    assert!(wire.marked_now().is_empty());
}

/// A rescan between the copy and the restore attempt keeps every surviving
/// entry's id (UX audit 2026-11-17 reconcile), so the snapshot is still
/// valid and restore re-marks the copied file.
#[test]
fn a_rescan_between_the_copy_and_the_restore_keeps_the_snapshot_usable() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    wire.mark("a.txt");
    wire.copy_and_reconcile(&["a.txt"]);

    let script = vfs.watch_script(&vp(SOURCE_DIR));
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

    wire.restore()
        .expect("a rescan keeps ids, so the snapshot still applies");
    assert_eq!(wire.marked_now(), vec!["a.txt".to_owned()]);
}

/// The load-bearing identity trap: within the SAME epoch, a captured source
/// is deleted and a genuinely different object takes its exact name before
/// restore runs. `EntryId`'s own docs say a freed slot is recycled by a
/// later insert, so "the id still resolves to a row" is not proof it is the
/// SAME row — only an exact captured-row match is. That source must not be
/// selected; a sibling that really did survive still is.
#[test]
fn a_same_name_replacement_is_not_restored_but_a_surviving_sibling_still_is() {
    let all = ["a.txt", "b.txt", "z.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());
    for name in ["a.txt", "b.txt"] {
        wire.mark(name);
    }
    wire.copy_and_reconcile(&["a.txt", "b.txt"]);

    let generation_before = wire
        .ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file fixture")
        .session()
        .enumeration_epoch();
    let original_a_size = wire
        .peek()
        .rows
        .iter()
        .find(|row| row.name == "a.txt")
        .expect("a.txt must still be listed")
        .size;

    // Delete the original a.txt for real (through the engine, against the
    // provider both the tab and the job share), then rename an unrelated,
    // differently-sized file into its exact name — a same-name replacement
    // with no rescan at all.
    //
    // `FakeVfs` mutations do not raise their own watch events (unlike a real
    // filesystem watcher) — this fixture drives the same two events a real
    // watcher would report, exactly like this file's rescan test drives a
    // `Rescan` event, so the *listing* actually observes the replacement
    // rather than merely the provider having done it.
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let delete = wire.submit(
        JobSubmission::Delete {
            targets: vec![rp(&source("a.txt"))],
            recursive: false,
            read_only: quickthorn_api::ReadOnlyPolicy::Fail,
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(delete), JobState::Completed);
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("the deletion to land in the listing", || {
        !wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });

    let rename = wire.submit(
        JobSubmission::Rename {
            from: rp(&source("z.txt")),
            to: rp(&source("a.txt")),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(rename), JobState::Completed);
    // One `Created` event for the new object's name — at this point the old
    // a.txt's slot is the only one in the table's free list, so the fresh
    // insert lands there: a genuinely different object recycled into the
    // exact `EntryId` the original a.txt held. Whether or not it lands in
    // that exact slot, the row's own content identifies it as different —
    // both are the trap this test guards against.
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Created,
    });
    until("the replacement to land in the listing", || {
        wire.peek()
            .rows
            .iter()
            .any(|row| row.name == "a.txt" && row.size != original_a_size)
    });

    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .enumeration_epoch(),
        generation_before,
        "the fixture must reach the replacement without a rescan"
    );

    wire.restore()
        .expect("b.txt still verifies, so restore must partially succeed");
    assert_eq!(
        wire.marked_now(),
        vec!["b.txt".to_owned()],
        "the replacement must not be selected; the surviving sibling must be"
    );
}

/// At most one snapshot per tab: a second successful copy replaces the
/// first outright rather than accumulating a history.
#[test]
fn a_second_snapshot_replaces_the_first_rather_than_accumulating() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    wire.mark("a.txt");
    wire.copy_and_reconcile(&["a.txt"]);

    wire.mark("b.txt");
    wire.copy_and_reconcile(&["b.txt"]);

    wire.restore()
        .expect("the second snapshot must still be restorable");
    assert_eq!(
        wire.marked_now(),
        vec!["b.txt".to_owned()],
        "only the second copy's sources may come back; the first is gone, not remembered"
    );
}

/// Fix round 1, finding 3: `Row` equality is not object identity. `Row` is
/// name + size + is_dir + is_symlink + is_hidden + second-granularity mtime,
/// so a replacement of **equal size written at the same mtime** — `cp -p`,
/// `touch -r`, an rsync `--times` restore, or (here) a deterministic fake
/// filesystem that reports no mtime at all — compares exactly equal to the
/// object the user actually copied.
///
/// The freed `EntryId` slot is recycled by the next insert, so the captured
/// id resolves and the rows match: nothing about the row can tell them apart.
/// Only a per-slot stamp can, and restore must fail closed on it.
#[test]
fn a_same_name_replacement_with_identical_metadata_is_not_restored() {
    // `twin.txt` is built byte-for-byte the same size as `a.txt`, so the
    // replacement's row is indistinguishable from the original's. Both
    // payloads are derived here, not asserted from a constant.
    let same_size = payload(0).len();
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir(SOURCE_DIR)
            .dir(DEST_DIR)
            .file_with_content(&source("a.txt"), vec![1u8; same_size])
            .file_with_content(&source("b.txt"), payload(3))
            .file_with_content(&source("twin.txt"), vec![2u8; same_size])
            .build(),
    );
    let mut wire = Wire::plain(&vfs);
    wire.settle(3);
    for name in ["a.txt", "b.txt"] {
        wire.mark(name);
    }
    wire.copy_and_reconcile(&["a.txt", "b.txt"]);

    let generation_before = wire
        .ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file fixture")
        .session()
        .enumeration_epoch();
    let captured_row = wire
        .peek()
        .rows
        .iter()
        .find(|row| row.name == "a.txt")
        .cloned()
        .expect("a.txt must still be listed");

    // Replace a.txt with a genuinely different object of identical size, with
    // no rescan — the same two watch events a real filesystem watcher would
    // report for a delete followed by a rename into that name.
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let delete = wire.submit(
        JobSubmission::Delete {
            targets: vec![rp(&source("a.txt"))],
            recursive: false,
            read_only: quickthorn_api::ReadOnlyPolicy::Fail,
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(delete), JobState::Completed);
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("the deletion to land in the listing", || {
        !wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });

    let rename = wire.submit(
        JobSubmission::Rename {
            from: rp(&source("twin.txt")),
            to: rp(&source("a.txt")),
        },
        ConflictPolicy::Fail,
    );
    assert_eq!(wire.wait_terminal(rename), JobState::Completed);
    // The new name first, on its own, while the old a.txt's slot is the ONLY
    // one in the table's free list — so the fresh insert recycles exactly the
    // `EntryId` the captured a.txt held. Delivering twin.txt's disappearance
    // in the same batch would free a second slot and the insert would take
    // that one instead, which is how this fixture stops reaching the trap it
    // exists to test.
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Created,
    });
    until("the replacement to land in the listing", || {
        wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("twin.txt")),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("the old name to leave the listing", || {
        !wire.peek().rows.iter().any(|row| row.name == "twin.txt")
    });

    assert_eq!(
        wire.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .enumeration_epoch(),
        generation_before,
        "the fixture must reach the replacement without a rescan"
    );
    // The trap, stated as a fact of the fixture rather than assumed: apart from
    // the object-identity token — which is exactly the signal that now tells
    // them apart — the row the user would see for the replacement is
    // byte-for-byte the row that was captured, so row equality on the visible
    // fields cannot possibly distinguish them.
    let replacement_row = wire
        .peek()
        .rows
        .iter()
        .find(|row| row.name == "a.txt")
        .cloned()
        .expect("the replacement must be listed");
    fn without_object_identity(mut row: quickthorn_api::Row) -> quickthorn_api::Row {
        row.entry_token = None;
        row
    }
    assert_eq!(
        without_object_identity(replacement_row),
        without_object_identity(captured_row),
        "this test is only meaningful while the replacement's visible row is identical"
    );

    wire.restore()
        .expect("b.txt still verifies, so restore must partially succeed");
    assert_eq!(
        wire.marked_now(),
        vec!["b.txt".to_owned()],
        "an object that merely looks identical is not the object that was copied"
    );
}

// ------------------------------------------------------- the pane's signal ---
//
// The pane requirement is "expose a named Restore previous selection action
// WHEN AVAILABLE" (`file-panel`). Availability is a bounded flag on the tab's
// selection summary; the snapshot behind it never crosses the wire.

/// The flag is true exactly when a restore would succeed, and false again the
/// moment a generic refresh invalidates the snapshot. Both halves are proved
/// by actually running the restore, so the flag cannot drift from the command.
#[test]
fn restore_availability_is_true_only_while_a_restore_would_succeed() {
    let all = ["a.txt", "b.txt"];
    let vfs = tree(&all);
    let mut wire = Wire::plain(&vfs);
    wire.settle(all.len());

    assert!(
        !wire.restore_available(),
        "no copy has completed, so there is nothing to restore"
    );
    assert!(
        wire.restore().is_err(),
        "the flag and the command must agree while unavailable"
    );

    wire.mark("a.txt");
    wire.copy_and_reconcile(&["a.txt"]);

    assert!(
        wire.restore_available(),
        "a completed copy that cleared its marks leaves a restorable selection"
    );
    wire.restore().expect("an available restore must succeed");
    assert_eq!(
        wire.marked_now(),
        vec!["a.txt".to_owned()],
        "the restore the flag promised must actually re-select the copied source"
    );

    // A generic refresh re-enumerates the tab and drops the snapshot.
    wire.execute("nav.refresh", serde_json::Value::Null);
    wire.settle(all.len());

    assert!(
        !wire.restore_available(),
        "a refresh invalidates the snapshot, so the action must stop being offered"
    );
    assert!(
        wire.restore().is_err(),
        "the flag and the command must agree while unavailable"
    );
}

/// A restore refusal is its own `ApiErrorKind`, not the generic
/// invalid-arguments fallback it borrowed while none existed. A frontend
/// branches on `kind`; it must not have to parse `reason`.
#[test]
fn an_unavailable_restore_carries_its_own_error_kind() {
    let vfs = tree(&["a.txt"]);
    let mut wire = Wire::plain(&vfs);
    wire.settle(1);

    let err = wire.restore().expect_err("no snapshot exists yet");

    assert_eq!(err.kind, quickthorn_api::ApiErrorKind::RestoreUnavailable);
    assert_ne!(
        err.kind,
        quickthorn_api::ApiErrorKind::InvalidArguments,
        "the interim generic fit must be gone, not merely joined"
    );
}

/// R1 / task 3.10: identity belongs to submission, not the first completion poll.
#[test]
fn a_same_metadata_replacement_before_first_reconcile_is_not_cleared_or_restored() {
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir(SOURCE_DIR)
            .dir(DEST_DIR)
            .file_with_content(&source("a.txt"), vec![1; 8])
            .file_with_content(&source("b.txt"), vec![3; 9])
            .file_with_content("/donor", vec![2; 8])
            .build(),
    );
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(2);
    wire.mark("a.txt");
    wire.mark("b.txt");
    let tab = wire.ws.column(PaneSide::Left).active();
    let (old_ids, epoch) = tab
        .file()
        .expect("file fixture")
        .session()
        .resolve_basenames(&["a.txt"]);
    let original = tab
        .file()
        .expect("file fixture")
        .session()
        .ids_and_rows_within_epoch(epoch, &[old_ids[0].unwrap()])
        .unwrap();
    let job = wire.copy(&["a.txt", "b.txt"], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(
        vfs.read(&vp("/right/a.txt"))
            .unwrap()
            .read_to_end()
            .unwrap(),
        vec![1; 8]
    );
    // Provider work and watch delivery below never query Workspace/ListWindow,
    // so the accepted Copy has not reconciled or captured a restore snapshot.
    vfs.delete(&vp(&source("a.txt")), quickthorn_vfs::DeleteMode::Single)
        .unwrap();
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("old source removal", || {
        !wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });
    vfs.rename(
        &vp("/donor"),
        &vp(&source("a.txt")),
        quickthorn_vfs::RenameOptions::default(),
    )
    .unwrap();
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Created,
    });
    until("same-name replacement", || {
        wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });
    let tab = wire.ws.column(PaneSide::Left).active();
    let (new_ids, new_epoch) = tab
        .file()
        .expect("file fixture")
        .session()
        .resolve_basenames(&["a.txt"]);
    let replacement = tab
        .file()
        .expect("file fixture")
        .session()
        .ids_and_rows_within_epoch(new_epoch, &[new_ids[0].unwrap()])
        .unwrap();
    assert_eq!(new_epoch, epoch, "no epoch escape hatch");
    assert_eq!(new_ids, old_ids, "the exact captured slot must be recycled");
    assert_eq!(
        replacement[0].1, original[0].1,
        "name and metadata are identical"
    );
    assert_ne!(
        replacement[0].2, original[0].2,
        "only the slot stamp distinguishes the objects"
    );
    let reports = wire.reconcile();
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].cleared, 1,
        "completion must not mutate a replacement's mark"
    );
    assert_eq!(wire.marked_now(), vec!["a.txt"]);
    wire.restore().expect("the unchanged b.txt can be restored");
    assert_eq!(
        wire.marked_now(),
        vec!["b.txt"],
        "the replacement cannot enter the snapshot at completion"
    );
}

/// A newer completed Copy replaces older Restore state even with no surviving source.
#[test]
fn a_copy_without_verified_survivors_replaces_the_older_restore_snapshot() {
    let vfs = tree(&["a.txt", "b.txt"]);
    let script = vfs.watch_script(&vp(SOURCE_DIR));
    let mut wire = Wire::plain(&vfs);
    wire.settle(2);
    wire.mark("b.txt");
    wire.copy_and_reconcile(&["b.txt"]);
    assert!(wire.restore_available());
    wire.mark("a.txt");
    let job = wire.copy(&["a.txt"], ConflictPolicy::Fail);
    assert_eq!(wire.wait_terminal(job), JobState::Completed);
    assert_eq!(
        vfs.read(&vp("/right/a.txt"))
            .unwrap()
            .read_to_end()
            .unwrap(),
        payload(0)
    );
    vfs.delete(&vp(&source("a.txt")), quickthorn_vfs::DeleteMode::Single)
        .unwrap();
    script.emit(quickthorn_vfs::WatchEvent {
        path: vp(&source("a.txt")),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    until("the copied source to disappear", || {
        !wire.peek().rows.iter().any(|row| row.name == "a.txt")
    });
    wire.reconcile();
    assert!(
        !wire.restore_available(),
        "the latest Copy cannot expose an older Copy's snapshot"
    );
    assert!(wire.restore().is_err());
    assert!(wire.marked_now().is_empty());
}
