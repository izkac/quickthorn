//! Product loop for multi-step undo and redo through the `quickthorn-cli` binary.
//!
//! Setup jobs run through the library against a durable named queue; `undo`,
//! `redo` and `undo --list` run as real `quickthorn-cli` processes against the same
//! queue. Every case asserts what is on disk after each step.

#![allow(clippy::expect_used, clippy::panic)]
// Undo of copy, move and rename needs Linux or Windows NTFS identity.
#![cfg(any(target_os = "linux", windows))]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use quickthorn_api::{ConflictPolicy, JobId, UndoState};
use quickthorn_cli::{run_copy, run_mkdir_queued, run_move, QueueOptions, QueueSession};
use serde_json::Value;
use tempfile::TempDir;

struct Fixture {
    dir: TempDir,
    home: TempDir,
    queue: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("work directory");
        let queue = dir.path().join("queue");
        fs::create_dir(&queue).expect("queue directory");
        Self {
            dir,
            home: tempfile::tempdir().expect("home"),
            queue,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, bytes).expect("fixture bytes");
        path
    }

    fn options(&self) -> QueueOptions<'_> {
        QueueOptions {
            location: Some(&self.queue),
            wait: true,
        }
    }

    /// `quickthorn-cli <args> --queue <queue>` with every platform data
    /// directory inside a private home, so the child reads default settings.
    fn cli(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"));
        for key in [
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "LOCALAPPDATA",
            "APPDATA",
        ] {
            command.env(key, self.home.path());
        }
        command
            .args(args)
            .arg("--queue")
            .arg(&self.queue)
            .output()
            .expect("quickthorn-cli runs")
    }

    fn succeed(&self, args: &[&str]) -> String {
        let output = self.cli(args);
        assert!(
            output.status.success(),
            "quickthorn-cli {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("utf-8 stdout")
    }

    /// Run a command that must be refused; answer its stderr.
    fn refuse(&self, args: &[&str]) -> String {
        let output = self.cli(args);
        assert!(
            !output.status.success(),
            "quickthorn-cli {args:?} must be refused: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn session(&self) -> QueueSession {
        QueueSession::open(Some(&self.queue)).expect("queue session")
    }
}

/// A permanent delete arms its barrier just after its job settles.
fn wait_until_not_busy(session: &mut QueueSession) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while session.undo_status().expect("undo status").state == UndoState::Busy {
        assert!(Instant::now() < deadline, "undo stayed busy");
        std::thread::yield_now();
    }
}

#[test]
fn two_undos_reverse_the_last_two_steps_newest_first() {
    let fx = Fixture::new();
    let folder = fx.path("A");
    let moved = fx.put("moved.txt", b"moved bytes");
    let copied = fx.put("copied.txt", b"copied bytes");
    run_mkdir_queued(&folder, fx.options()).expect("mkdir A");
    run_move(
        std::slice::from_ref(&moved),
        &folder,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("move into A");
    run_copy(
        std::slice::from_ref(&copied),
        &folder,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy into A");

    fx.succeed(&["undo"]);
    assert!(!folder.join("copied.txt").exists(), "the copy is undone");
    assert_eq!(fs::read(&copied).expect("copy source"), b"copied bytes");
    assert_eq!(
        fs::read(folder.join("moved.txt")).expect("the move is not undone yet"),
        b"moved bytes"
    );

    fx.succeed(&["undo"]);
    assert_eq!(fs::read(&moved).expect("move undone"), b"moved bytes");
    assert!(!folder.join("moved.txt").exists());
    assert!(folder.is_dir(), "the older mkdir step is still in place");
}

#[test]
fn redo_applies_an_undone_rename_again_and_it_can_be_undone_again() {
    let fx = Fixture::new();
    let before = fx.put("a.txt", b"rename bytes");
    let after = fx.path("b.txt");
    let rename = fx
        .session()
        .submit_rename(&before, &after, false, true)
        .expect("rename");

    fx.succeed(&["undo"]);
    assert_eq!(fs::read(&before).expect("undone"), b"rename bytes");
    assert!(!after.exists());

    let report = fx.succeed(&["redo"]);
    assert_eq!(fs::read(&after).expect("redone"), b"rename bytes");
    assert!(!before.exists());
    assert!(
        report.contains("rename") && report.contains(&rename.get().to_string()),
        "redo names the operation and its job: {report}"
    );

    fx.succeed(&["undo"]);
    assert_eq!(fs::read(&before).expect("undone again"), b"rename bytes");
    assert!(!after.exists());
}

#[test]
fn a_new_change_after_undo_clears_redo_and_redo_touches_nothing() {
    let fx = Fixture::new();
    let before = fx.put("a.txt", b"rename bytes");
    let after = fx.path("b.txt");
    let folder = fx.path("C");
    fx.session()
        .submit_rename(&before, &after, false, true)
        .expect("rename");
    fx.succeed(&["undo"]);
    run_mkdir_queued(&folder, fx.options()).expect("new change");

    let refusal = fx.refuse(&["redo"]);
    assert!(refusal.starts_with("RedoEmpty"), "{refusal}");
    assert_eq!(fs::read(&before).expect("still undone"), b"rename bytes");
    assert!(!after.exists(), "redo must not apply the cleared rename");
    assert!(folder.is_dir(), "redo must not touch the new change");
}

#[test]
fn a_permanent_delete_stops_undo_and_the_older_copy_stays() {
    let fx = Fixture::new();
    let source = fx.put("source.txt", b"source bytes");
    let doomed = fx.put("doomed.txt", b"doomed");
    let destination = fx.path("destination");
    fs::create_dir(&destination).expect("destination");
    run_copy(
        std::slice::from_ref(&source),
        &destination,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy");
    let mut session = fx.session();
    session
        .submit_delete(&doomed, false, quickthorn_api::ReadOnlyPolicy::Fail, true)
        .expect("permanent delete");
    wait_until_not_busy(&mut session);
    drop(session);

    let refusal = fx.refuse(&["undo"]);
    assert!(refusal.starts_with("UndoUnsupported"), "{refusal}");
    assert!(refusal.contains("permanently deleted"), "{refusal}");
    assert_eq!(
        fs::read(destination.join("source.txt")).expect("copy untouched"),
        b"source bytes"
    );
    assert!(!doomed.exists());
}

/// One stack entry as `undo --list --json` reports it.
fn entry(value: &Value) -> (String, u64, bool) {
    (
        value["operation_label"].as_str().expect("label").to_owned(),
        value["source_job_id"].as_u64().expect("job id"),
        value["available"].as_bool().expect("available"),
    )
}

#[test]
fn undo_list_shows_both_stacks_newest_first_with_the_barrier_reason() {
    let fx = Fixture::new();
    let source = fx.put("source.txt", b"source bytes");
    let doomed = fx.put("doomed.txt", b"doomed");
    let destination = fx.path("destination");
    fs::create_dir(&destination).expect("destination");
    let mut session = fx.session();
    let copy = session
        .submit_copy(
            std::slice::from_ref(&source),
            &destination,
            ConflictPolicy::Fail,
            true,
        )
        .expect("copy");
    let delete = session
        .submit_delete(&doomed, false, quickthorn_api::ReadOnlyPolicy::Fail, true)
        .expect("permanent delete");
    wait_until_not_busy(&mut session);
    let mkdir = session
        .submit_mkdir(&fx.path("folder"), true)
        .expect("mkdir");
    let rename = session
        .submit_rename(&source, &fx.path("renamed.txt"), false, true)
        .expect("rename");
    drop(session);
    fx.succeed(&["undo"]);

    let listed: Value =
        serde_json::from_str(&fx.succeed(&["undo", "--list", "--json"])).expect("JSON list");
    let undo: Vec<_> = listed["undo"]
        .as_array()
        .expect("undo")
        .iter()
        .map(entry)
        .collect();
    let redo: Vec<_> = listed["redo"]
        .as_array()
        .expect("redo")
        .iter()
        .map(entry)
        .collect();
    let id = |job: JobId| job.get();
    assert_eq!(
        undo,
        vec![
            ("mkdir".to_owned(), id(mkdir), true),
            ("permanent-delete".to_owned(), id(delete), false),
            ("copy".to_owned(), id(copy), true),
        ]
    );
    assert_eq!(redo, vec![("rename".to_owned(), id(rename), true)]);
    assert_eq!(listed["undo_depth"], undo.len());
    assert_eq!(listed["redo_depth"], redo.len());
    let reason = listed["undo"][1]["reason"]
        .as_str()
        .expect("barrier reason");
    assert!(reason.contains("permanently deleted"), "{reason}");

    let text = fx.succeed(&["undo", "--list"]);
    for (label, job, _) in undo.iter().chain(&redo) {
        assert!(
            text.lines()
                .any(|line| line.contains(label.as_str()) && line.contains(&job.to_string())),
            "{label} job {job} missing from:\n{text}"
        );
    }
    assert!(text.contains("permanently deleted"), "{text}");
    assert_eq!(
        fx.cli(&["undo", "--json"]).status.code(),
        Some(2),
        "--json without --list is a usage error, never an undo"
    );
    assert!(
        source.exists() && fx.path("folder").is_dir() && !doomed.exists(),
        "listing changes nothing on disk"
    );
}

#[test]
fn copy_three_files_then_trash_one_undoes_trash_then_undoes_copy() {
    let fx = Fixture::new();
    let left = fx.path("left");
    let right = fx.path("right");
    fs::create_dir(&left).expect("left");
    fs::create_dir(&right).expect("right");
    let f1 = fx.put("left/one.txt", b"first file");
    let f2 = fx.put("left/two.txt", b"second file");
    let f3 = fx.put("left/three.txt", b"third file");

    run_copy(
        &[f1.clone(), f2.clone(), f3.clone()],
        &right,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy 3 files");
    assert_eq!(
        fs::read(right.join("one.txt")).expect("copied 1"),
        b"first file"
    );
    assert_eq!(
        fs::read(right.join("two.txt")).expect("copied 2"),
        b"second file"
    );
    assert_eq!(
        fs::read(right.join("three.txt")).expect("copied 3"),
        b"third file"
    );

    let mut session = fx.session();
    session
        .submit_trash(&right.join("one.txt"), true)
        .expect("trash one copied file");
    wait_until_not_busy(&mut session);
    drop(session);
    assert!(
        !right.join("one.txt").exists(),
        "trashed file left right pane"
    );

    // Undo #1: restores the trashed file from OS Trash / Recycle Bin.
    fx.succeed(&["undo"]);
    assert_eq!(
        fs::read(right.join("one.txt")).expect("restored from trash"),
        b"first file"
    );

    // Undo #2: undoes the Copy cleanly even though one.txt went through Trash and back.
    fx.succeed(&["undo"]);
    assert!(!right.join("one.txt").exists(), "copy undo removes one.txt");
    assert!(!right.join("two.txt").exists(), "copy undo removes two.txt");
    assert!(
        !right.join("three.txt").exists(),
        "copy undo removes three.txt"
    );
    assert!(
        f1.exists() && f2.exists() && f3.exists(),
        "originals untouched"
    );
}

#[test]
fn copy_then_rename_same_file_undoes_rename_then_undoes_copy() {
    let fx = Fixture::new();
    let left = fx.path("left");
    let right = fx.path("right");
    fs::create_dir(&left).expect("left");
    fs::create_dir(&right).expect("right");
    let src = fx.put("left/doc.txt", b"original doc");

    run_copy(
        std::slice::from_ref(&src),
        &right,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy doc");

    let copied = right.join("doc.txt");
    let renamed = right.join("doc-renamed.txt");
    let mut session = fx.session();
    session
        .submit_rename(&copied, &renamed, false, true)
        .expect("rename copied doc");
    wait_until_not_busy(&mut session);
    drop(session);

    // Undo #1: rename back.
    fx.succeed(&["undo"]);
    assert_eq!(fs::read(&copied).expect("renamed back"), b"original doc");
    assert!(!renamed.exists());

    // Undo #2: undo copy cleanly.
    fx.succeed(&["undo"]);
    assert!(
        !copied.exists(),
        "copy undo removes doc.txt after rename round-trip"
    );
    assert!(src.exists());
}

#[test]
fn copy_then_edit_then_trash_still_refuses_copy_undo_to_preserve_edits() {
    let fx = Fixture::new();
    let left = fx.path("left");
    let right = fx.path("right");
    fs::create_dir(&left).expect("left");
    fs::create_dir(&right).expect("right");
    let src = fx.put("left/note.txt", b"original note");

    run_copy(
        std::slice::from_ref(&src),
        &right,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy note");

    let copied = right.join("note.txt");
    fs::write(&copied, b"user edited note").expect("user edit before trash");

    let mut session = fx.session();
    session
        .submit_trash(&copied, true)
        .expect("trash edited note");
    wait_until_not_busy(&mut session);
    drop(session);

    // Undo #1 restores the user's edited file from Trash.
    fx.succeed(&["undo"]);
    assert_eq!(
        fs::read(&copied).expect("restored edited"),
        b"user edited note"
    );

    // Undo #2 MUST refuse so the user's edits are never deleted.
    let refusal = fx.refuse(&["undo"]);
    assert!(refusal.starts_with("UndoStaleState"), "{refusal}");
    assert_eq!(
        fs::read(&copied).expect("edited file preserved"),
        b"user edited note"
    );
}

#[test]
fn copy_then_rename_then_edit_still_refuses_copy_undo_to_preserve_edits() {
    let fx = Fixture::new();
    let left = fx.path("left");
    let right = fx.path("right");
    fs::create_dir(&left).expect("left");
    fs::create_dir(&right).expect("right");
    let src = fx.put("left/draft.txt", b"original draft");

    run_copy(
        std::slice::from_ref(&src),
        &right,
        ConflictPolicy::Fail,
        fx.options(),
    )
    .expect("copy draft");

    let copied = right.join("draft.txt");
    let renamed = right.join("draft-v2.txt");
    let mut session = fx.session();
    session
        .submit_rename(&copied, &renamed, false, true)
        .expect("rename draft");
    wait_until_not_busy(&mut session);
    drop(session);

    fs::write(&renamed, b"edited while renamed").expect("edit renamed file");

    // Undo #1 relocates the edited file back to draft.txt.
    fx.succeed(&["undo"]);
    assert_eq!(
        fs::read(&copied).expect("relocated edited"),
        b"edited while renamed"
    );

    // Undo #2 MUST refuse so the edits made while renamed are preserved.
    let refusal = fx.refuse(&["undo"]);
    assert!(refusal.starts_with("UndoStaleState"), "{refusal}");
    assert_eq!(
        fs::read(&copied).expect("edited file preserved"),
        b"edited while renamed"
    );
}
