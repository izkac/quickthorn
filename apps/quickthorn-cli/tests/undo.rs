//! Product-loop coverage for `quickthorn-cli undo` against a durable named queue.
//!
//! Each case checks the filesystem and the queried queue outcome. Output text
//! is checked only where it is part of the command's useful status report.

#![allow(clippy::expect_used, clippy::panic)]
// Most tests here need Linux or Windows NTFS undo identity; their helpers
// and imports idle elsewhere.
#![cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(unused_imports, dead_code)
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use quickthorn_api::{ApiErrorKind, ConflictPolicy, JobId, JobState, UndoState};
use quickthorn_cli::{
    run_copy, run_mkdir_queued, run_move, run_new_file_queued, run_rename_queued, run_undo,
    CliError, QueueOptions, QueueSession,
};
use quickthorn_platform::trash::{
    FakeTrash, Trash, TrashError, TrashMoveOutcome, TrashReceipt, TrashRestoreError,
};
use tempfile::TempDir;

fn fixture() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let queue = dir.path().join("queue");
    fs::create_dir(&queue).expect("queue directory");
    (dir, queue)
}

fn put(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("fixture parent");
    }
    fs::write(path, bytes).expect("fixture bytes");
}

fn persistent_queue(path: &Path) -> QueueOptions<'_> {
    QueueOptions {
        location: Some(path),
        wait: true,
    }
}

fn expect_api_kind(error: CliError, kind: ApiErrorKind) {
    assert!(
        matches!(error, CliError::Api(ref api) if api.kind == kind),
        "expected {kind:?}, got {error:?}"
    );
}

fn until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !predicate() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::yield_now();
    }
}

fn workspace_script(root: &Path, queue: &Path, script: &str) -> Output {
    use std::io::Write;

    let stores = tempfile::tempdir().expect("stores");
    let mut child = ProcessCommand::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .arg("workspace")
        .arg("--root")
        .arg(root)
        .arg("--queue")
        .arg(queue)
        .arg("--session-store")
        .arg(stores.path().join("session.toml"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("workspace process");
    child
        .stdin
        .take()
        .expect("workspace stdin")
        .write_all(script.as_bytes())
        .expect("workspace script");
    child.wait_with_output().expect("workspace output")
}

fn undo_process(queue: &Path) -> Output {
    ProcessCommand::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .arg("undo")
        .arg("--queue")
        .arg(queue)
        .output()
        .expect("undo process")
}

#[test]
fn empty_queue_reports_typed_undo_empty_and_changes_nothing() {
    let (dir, queue) = fixture();

    let error = run_undo(&queue).expect_err("an empty queue has nothing to undo");
    expect_api_kind(error, ApiErrorKind::UndoEmpty);
    assert_eq!(
        fs::read_dir(dir.path()).expect("fixture root").count(),
        1,
        "undo must not invent filesystem work"
    );
}

#[test]
fn undo_requires_an_explicit_named_queue_at_the_process_boundary() {
    let output = ProcessCommand::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .arg("undo")
        .output()
        .expect("undo process");

    assert_eq!(
        output.status.code(),
        Some(2),
        "missing flag is a usage error"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--queue"),
        "clap must name the required queue flag"
    );
}

#[test]
fn active_queue_reports_busy_and_does_not_reach_back_to_ready_copy() {
    let (dir, queue) = fixture();
    let older = dir.path().join("older.txt");
    let active = dir.path().join("active.txt");
    let destination = dir.path().join("destination");
    put(&older, b"older");
    put(&active, b"active");
    put(&destination.join("active.txt"), b"occupant");
    run_copy(
        std::slice::from_ref(&older),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("older copy");

    let mut session = QueueSession::open(Some(&queue)).expect("queue");
    let active_job = session
        .submit_copy(
            std::slice::from_ref(&active),
            &destination,
            ConflictPolicy::Ask,
            false,
        )
        .expect("active copy");
    until("copy to park", || {
        session
            .job(active_job)
            .is_ok_and(|job| job.state == JobState::AwaitingDecision)
    });

    let status = session.undo_status().expect("undo status");
    assert_eq!(status.state, UndoState::Busy);
    let error = session
        .submit_undo(false)
        .expect_err("active queue must refuse undo");
    expect_api_kind(error, ApiErrorKind::UndoBusy);
    assert_eq!(
        fs::read(destination.join("older.txt")).expect("older output remains"),
        b"older"
    );
}

#[test]
fn permanent_delete_reports_unsupported_and_never_undoes_an_older_copy() {
    let (dir, queue) = fixture();
    let source = dir.path().join("source.txt");
    let destination = dir.path().join("destination");
    let doomed = dir.path().join("doomed.txt");
    put(&source, b"source");
    put(&doomed, b"doomed");
    fs::create_dir(&destination).expect("destination");
    run_copy(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("older copy");
    let mut session = QueueSession::open(Some(&queue)).expect("queue");
    session
        .submit_delete(&doomed, false, quickthorn_api::ReadOnlyPolicy::Fail, true)
        .expect("permanent delete");
    until("delete barrier to finish arming", || {
        session
            .undo_status()
            .is_ok_and(|status| status.state != UndoState::Busy)
    });
    let status = session.undo_status().expect("undo status");
    assert_eq!(status.state, UndoState::Unavailable);
    assert!(status
        .disabled_reason
        .as_deref()
        .is_some_and(|reason| reason.contains("permanently deleted")));
    drop(session);

    let error = run_undo(&queue).expect_err("permanent delete is an undo barrier");
    expect_api_kind(error, ApiErrorKind::UndoUnsupported);
    assert_eq!(
        fs::read(destination.join("source.txt")).expect("older output remains"),
        b"source"
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn changed_copied_output_returns_stale_and_preserves_external_bytes() {
    let (dir, queue) = fixture();
    let source = dir.path().join("source.txt");
    let destination = dir.path().join("destination");
    put(&source, b"copied");
    fs::create_dir(&destination).expect("destination");
    run_copy(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("copy");
    put(&destination.join("source.txt"), b"external replacement");

    let error = run_undo(&queue).expect_err("changed output must refuse undo");
    expect_api_kind(error, ApiErrorKind::UndoStaleState);
    assert_eq!(
        fs::read(destination.join("source.txt")).expect("changed output"),
        b"external replacement"
    );
    assert_eq!(fs::read(source).expect("source"), b"copied");
}

#[derive(Debug)]
struct RestoreFailsAfterPreflight {
    inner: FakeTrash,
}

impl Trash for RestoreFailsAfterPreflight {
    fn move_to_trash(&self, path: &Path) -> Result<TrashMoveOutcome, TrashError> {
        self.inner.move_to_trash(path)
    }

    fn validate_restore(&self, receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        self.inner.validate_restore(receipt)
    }

    fn restore(&self, receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        Err(TrashRestoreError::Io {
            path: receipt.original_path().display().to_string(),
            reason: "injected restore failure after successful preflight".to_owned(),
        })
    }
}

#[test]
fn failed_reverse_job_exits_nonzero_and_remains_queryable_as_failed_work() {
    let (dir, queue) = fixture();
    let target = dir.path().join("trashed.txt");
    put(&target, b"trash bytes");
    let trash = Arc::new(RestoreFailsAfterPreflight {
        inner: FakeTrash::new(),
    });
    let mut session = QueueSession::open_with_trash(Some(&queue), trash).expect("queue");
    session
        .submit_trash(&target, true)
        .expect("restorable trash original");

    let error = session
        .submit_undo(true)
        .expect_err("reverse restore failure must be a failed CLI outcome");
    assert!(
        error.to_string().contains("injected restore failure"),
        "job failure must stay actionable: {error}"
    );
    let reverse = session
        .job(JobId::new(2))
        .expect("reverse job remains queryable");
    assert_eq!(reverse.verb, "undo");
    assert_eq!(reverse.state, JobState::Failed);
    assert_eq!(reverse.failure_count, 1);
    assert!(
        !target.exists(),
        "failed restore must not fabricate the original"
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn copy_then_undo_removes_output_preserves_source_and_records_reverse_job() {
    let (dir, queue) = fixture();
    let source = dir.path().join("source/report.txt");
    let destination = dir.path().join("destination");
    put(&source, b"source bytes");
    fs::create_dir(&destination).expect("destination");

    run_copy(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("copy must complete");
    assert_eq!(
        fs::read(destination.join("report.txt")).expect("copied output"),
        b"source bytes"
    );
    let mut status_session = QueueSession::open(Some(&queue)).expect("status process");
    let status = status_session.undo_status().expect("ready status");
    assert_eq!(status.state, UndoState::Ready);
    assert_eq!(status.operation_label.as_deref(), Some("copy"));
    assert_eq!(status.source_job_id, Some(JobId::new(1)));
    drop(status_session);

    let output = undo_process(&queue);
    assert!(
        output.status.success(),
        "binary undo failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = String::from_utf8_lossy(&output.stdout);

    assert!(
        report.contains("copy"),
        "status must name the operation: {report}"
    );
    assert!(!destination.join("report.txt").exists());
    assert_eq!(fs::read(&source).expect("source remains"), b"source bytes");
    let mut reopened = QueueSession::open(Some(&queue)).expect("reopen durable queue");
    let reverse = reopened.job(JobId::new(2)).expect("ordinary reverse job");
    assert_eq!(reverse.verb, "undo");
    assert_eq!(reverse.state, JobState::Completed);
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn move_then_restart_and_undo_returns_the_entry_to_its_source() {
    let (dir, queue) = fixture();
    let source = dir.path().join("source/report.txt");
    let destination = dir.path().join("destination");
    put(&source, b"moved and later edited");
    fs::create_dir(&destination).expect("destination");
    run_move(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("move");
    put(&destination.join("report.txt"), b"edit travels back");

    run_undo(&queue).expect("undo after queue reopen");

    assert_eq!(
        fs::read(&source).expect("restored source"),
        b"edit travels back"
    );
    assert!(!destination.join("report.txt").exists());
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn rename_then_undo_restores_the_original_name() {
    let (dir, queue) = fixture();
    let from = dir.path().join("before.txt");
    let to = dir.path().join("after.txt");
    put(&from, b"rename bytes");
    run_rename_queued(&from, &to, false, persistent_queue(&queue)).expect("rename");

    run_undo(&queue).expect("undo rename");

    assert_eq!(fs::read(&from).expect("original name"), b"rename bytes");
    assert!(!to.exists());
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn create_file_and_mkdir_each_undo_through_the_same_global_command() {
    let (dir, queue) = fixture();
    let file = dir.path().join("created.txt");
    run_new_file_queued(&file, persistent_queue(&queue)).expect("create file");
    run_undo(&queue).expect("undo create file");
    assert!(!file.exists());

    let directory = dir.path().join("created-directory");
    run_mkdir_queued(&directory, persistent_queue(&queue)).expect("mkdir");
    run_undo(&queue).expect("undo mkdir");
    assert!(!directory.exists());

    let mut reopened = QueueSession::open(Some(&queue)).expect("queue");
    assert_eq!(
        reopened.job(JobId::new(1)).expect("create job").verb,
        "create-file"
    );
    assert_eq!(
        reopened.job(JobId::new(2)).expect("first undo").verb,
        "undo"
    );
    assert_eq!(
        reopened.job(JobId::new(3)).expect("mkdir job").verb,
        "mkdir"
    );
    assert_eq!(
        reopened.job(JobId::new(4)).expect("second undo").verb,
        "undo"
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn overwrite_undo_restores_exact_prior_bytes() {
    let (dir, queue) = fixture();
    let source = dir.path().join("source/report.txt");
    let destination = dir.path().join("destination");
    put(&source, b"replacement bytes");
    put(&destination.join("report.txt"), b"exact prior bytes\0\xff");

    run_copy(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Overwrite,
        persistent_queue(&queue),
    )
    .expect("overwrite copy");
    assert_eq!(
        fs::read(destination.join("report.txt")).expect("replacement"),
        b"replacement bytes"
    );

    run_undo(&queue).expect("undo overwrite");
    assert_eq!(
        fs::read(destination.join("report.txt")).expect("prior destination"),
        b"exact prior bytes\0\xff"
    );
    assert_eq!(fs::read(source).expect("source"), b"replacement bytes");
}

#[test]
fn supported_trash_receipt_survives_queue_reopen_and_restores_exact_item() {
    let (dir, queue) = fixture();
    let target = dir.path().join("trash-me.txt");
    put(&target, b"trash bytes");
    let trash = Arc::new(FakeTrash::new());
    {
        let mut session = QueueSession::open_with_trash(Some(&queue), trash.clone())
            .expect("first queue process");
        session.submit_trash(&target, true).expect("trash");
    }
    assert!(!target.exists());

    let mut reopened =
        QueueSession::open_with_trash(Some(&queue), trash).expect("reopened queue process");
    let reverse = reopened.submit_undo(true).expect("trash undo");

    assert_eq!(
        fs::read(&target).expect("restored exact item"),
        b"trash bytes"
    );
    assert_eq!(
        reopened.job(reverse).expect("reverse job").state,
        JobState::Completed
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn workspace_multi_rename_persists_receipt_for_later_cli_undo() {
    let (dir, queue) = fixture();
    put(&dir.path().join("alpha.txt"), b"alpha");
    put(&dir.path().join("beta.txt"), b"beta");
    let output = workspace_script(
        dir.path(),
        &queue,
        "exec select.pattern {\"pattern\":\"*.txt\"}\n\
         exec file.multi_rename.apply {\"search\":\".txt\",\"replace\":\"-[C].txt\",\"counter_start\":1,\"counter_width\":1}\n",
    );
    assert!(
        output.status.success(),
        "multi-rename workspace failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(dir.path().join("alpha-1.txt").exists());
    assert!(dir.path().join("beta-2.txt").exists());

    run_undo(&queue).expect("undo persisted multi-rename");

    assert_eq!(
        fs::read(dir.path().join("alpha.txt")).expect("alpha"),
        b"alpha"
    );
    assert_eq!(
        fs::read(dir.path().join("beta.txt")).expect("beta"),
        b"beta"
    );
    assert!(!dir.path().join("alpha-1.txt").exists());
    assert!(!dir.path().join("beta-2.txt").exists());
}

// Linux-only for now: the script navigates by row index, and on Windows the
// second pane does not land in `outbox` (NothingChosen at `file.pack`) — a
// fixture navigation difference, not an undo-identity one.
#[test]
#[cfg(target_os = "linux")]
fn workspace_pack_persists_receipt_and_undo_removes_the_archive() {
    let (dir, queue) = fixture();
    fs::create_dir(dir.path().join("inbox")).expect("inbox");
    fs::create_dir(dir.path().join("outbox")).expect("outbox");
    put(&dir.path().join("inbox/alpha.txt"), b"alpha");
    put(&dir.path().join("inbox/beta.txt"), b"beta");
    // Row 0 is `..`: the left pane opens `outbox`, the right one `inbox`.
    let script = "exec cursor.to {\"index\":2}\n\
                  exec nav.enter\n\
                  exec panel.switch\n\
                  exec cursor.to {\"index\":1}\n\
                  exec nav.enter\n\
                  exec select.pattern {\"pattern\":\"*.txt\"}\n\
                  exec file.pack {\"name\":\"bundle.zip\"}\n";
    let output = workspace_script(dir.path(), &queue, script);
    assert!(
        output.status.success(),
        "pack workspace failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let archive = dir.path().join("outbox/bundle.zip");
    assert!(archive.exists(), "pack must publish its archive");

    run_undo(&queue).expect("undo pack");

    assert!(!archive.exists());
    assert_eq!(
        fs::read(dir.path().join("inbox/alpha.txt")).expect("source"),
        b"alpha"
    );
    assert_eq!(
        fs::read(dir.path().join("inbox/beta.txt")).expect("source"),
        b"beta"
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn occupied_move_source_refuses_and_preserves_both_entries_without_reach_back() {
    let (dir, queue) = fixture();
    let older_source = dir.path().join("older.txt");
    let older_destination = dir.path().join("older-destination");
    put(&older_source, b"older source");
    fs::create_dir(&older_destination).expect("older destination");
    run_copy(
        std::slice::from_ref(&older_source),
        &older_destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("older copy");

    let source = dir.path().join("move-source.txt");
    let destination = dir.path().join("move-destination");
    put(&source, b"moved entry");
    fs::create_dir(&destination).expect("move destination");
    run_move(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("move");
    put(&source, b"new occupant");

    let error = run_undo(&queue).expect_err("occupied original source must refuse");
    expect_api_kind(error, ApiErrorKind::UndoStaleState);
    assert_eq!(fs::read(&source).expect("occupant"), b"new occupant");
    assert_eq!(
        fs::read(destination.join("move-source.txt")).expect("moved entry"),
        b"moved entry"
    );
    assert_eq!(
        fs::read(older_destination.join("older.txt")).expect("older copy remains"),
        b"older source",
        "refusal must not reach around the newer move"
    );
}

#[test]
fn trash_without_exact_receipt_is_a_barrier_and_preserves_older_output() {
    let (dir, queue) = fixture();
    let older_source = dir.path().join("older.txt");
    let older_destination = dir.path().join("destination");
    put(&older_source, b"older");
    fs::create_dir(&older_destination).expect("destination");
    run_copy(
        std::slice::from_ref(&older_source),
        &older_destination,
        ConflictPolicy::Fail,
        persistent_queue(&queue),
    )
    .expect("older copy");

    let target = dir.path().join("trash-target.txt");
    put(&target, b"trashed");
    let trash = Arc::new(FakeTrash::without_receipts(
        "exact restore is unavailable in this backend",
    ));
    let mut session = QueueSession::open_with_trash(Some(&queue), trash).expect("queue");
    session
        .submit_trash(&target, true)
        .expect("trash still succeeds");
    assert!(
        !target.exists(),
        "original trash action must stay successful"
    );
    let status = session.undo_status().expect("undo status");
    assert_eq!(status.state, UndoState::Unavailable);
    assert!(status
        .disabled_reason
        .as_deref()
        .is_some_and(|reason| reason.contains("exact restore")));

    let error = session
        .submit_undo(false)
        .expect_err("unsupported trash restore must refuse");
    expect_api_kind(error, ApiErrorKind::UndoUnsupported);
    assert_eq!(
        fs::read(older_destination.join("older.txt")).expect("older output"),
        b"older",
        "unsupported trash must not reach back to the older copy"
    );
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn partial_original_copy_undoes_only_the_successful_effect() {
    let (dir, queue) = fixture();
    let good = dir.path().join("source/good.txt");
    let refused = dir.path().join("source/refused.txt");
    let destination = dir.path().join("destination");
    put(&good, b"good source");
    put(&refused, b"refused source");
    put(&destination.join("refused.txt"), b"existing destination");

    let mut session = QueueSession::open(Some(&queue)).expect("queue");
    let original = session
        .submit_copy(
            &[good.clone(), refused.clone()],
            &destination,
            ConflictPolicy::Fail,
            false,
        )
        .expect("partial copy submission");
    session
        .settle(original)
        .expect_err("one refused item makes the original non-clean");
    let original_info = session.job(original).expect("original job");
    assert_eq!(original_info.state, JobState::CompletedWithErrors);
    assert_eq!(original_info.failure_count, 1);
    assert_eq!(
        fs::read(destination.join("good.txt")).expect("successful output"),
        b"good source"
    );
    assert_eq!(
        fs::read(destination.join("refused.txt")).expect("refused occupant"),
        b"existing destination"
    );
    until("partial copy receipt to finish arming", || {
        session
            .undo_status()
            .is_ok_and(|status| status.state != UndoState::Busy)
    });
    assert_eq!(
        session.undo_status().expect("undo status").state,
        UndoState::Ready
    );

    let reverse = session.submit_undo(true).expect("safe partial undo");

    assert_eq!(
        session.job(reverse).expect("reverse").state,
        JobState::Completed
    );
    assert!(!destination.join("good.txt").exists());
    assert_eq!(
        fs::read(destination.join("refused.txt")).expect("untouched occupant"),
        b"existing destination"
    );
    assert_eq!(fs::read(good).expect("good source"), b"good source");
    assert_eq!(
        fs::read(refused).expect("refused source"),
        b"refused source"
    );
}
