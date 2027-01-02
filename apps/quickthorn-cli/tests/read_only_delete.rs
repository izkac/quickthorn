//! `delete --delete-read-only` and `queue resolve-read-only`, over real
//! read-only files.
//!
//! Windows only: Linux and macOS remove a read-only file from a writable
//! folder without refusing, so no read-only question ever arises there.
#![cfg(windows)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use quickthorn_api::{JobId, JobState, ReadOnlyPolicy};
use quickthorn_cli::QueueSession;
use quickthorn_ops::{Engine, JobRequest, JobSpec, Journal};
use quickthorn_vfs::{MountedProvider, VPath};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

fn invoke(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .current_dir(dir)
        .env("QUICKTHORN_SETTINGS_FILE", dir.join("settings.toml"))
        .args(args)
        .output()
        .unwrap()
}

fn set_read_only(path: &Path, flag: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(flag);
    fs::set_permissions(path, permissions).unwrap();
}

fn read_only_files(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            fs::write(&path, b"kept").unwrap();
            set_read_only(&path, true);
            path
        })
        .collect()
}

/// A queue whose job 1 is parked on the read-only question for `targets`.
fn parked_delete(dir: &Path, targets: &[PathBuf]) -> PathBuf {
    let queue = dir.join("queue");
    fs::create_dir(&queue).unwrap();
    let journal = Journal::open(queue.join("queue.jsonl")).unwrap();
    let provider = Arc::new(MountedProvider::platform_local());
    let engine = Engine::open(provider, journal, |_| {}).unwrap();
    let targets = targets
        .iter()
        .map(|path| VPath::from_os_path(&fs::canonicalize(path).unwrap()).unwrap())
        .collect();
    let request = JobRequest::Delete {
        targets,
        recursive: false,
    };
    let spec = JobSpec::new(request, quickthorn_api::ConflictPolicy::Fail)
        .with_read_only_policy(ReadOnlyPolicy::Ask);
    let id = engine.submit(spec).unwrap();
    assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
    queue
}

fn job(queue: &Path) -> quickthorn_api::JobInfo {
    QueueSession::open(Some(queue))
        .unwrap()
        .job(JobId::new(1))
        .unwrap()
}

fn resolve(dir: &Path, extra: &[&str]) -> Output {
    let mut args = vec!["queue", "resolve-read-only", "1", "--queue", "queue"];
    args.extend_from_slice(extra);
    invoke(dir, &args)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn delete_keeps_a_read_only_file_unless_told_to_remove_it() {
    let temp = tempfile::tempdir().unwrap();
    let file = read_only_files(temp.path(), &["locked"]).remove(0);

    let refused = invoke(temp.path(), &["delete", "locked", "--yes"]);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(file.exists());
    assert!(stderr(&refused).contains("read-only"), "{refused:?}");

    let removed = invoke(
        temp.path(),
        &["delete", "locked", "--yes", "--delete-read-only"],
    );
    assert!(removed.status.success(), "{removed:?}");
    assert!(!file.exists());
}

#[test]
fn a_parked_job_answered_delete_all_removes_every_read_only_file() {
    let temp = tempfile::tempdir().unwrap();
    let files = read_only_files(temp.path(), &["a", "b"]);
    let queue = parked_delete(temp.path(), &files);

    let shown = invoke(temp.path(), &["queue", "show", "1", "--queue", "queue"]);
    let text = String::from_utf8_lossy(&shown.stdout).into_owned();
    let line = text
        .lines()
        .find(|line| line.starts_with("read_only "))
        .unwrap_or_else(|| panic!("no read-only question line in {text}"));
    assert!(line.contains("kind=file"), "{line}");
    assert!(line.contains("decisions=delete,skip"), "{line}");

    let output = resolve(temp.path(), &["--decision", "delete", "--all", "--json"]);
    assert!(output.status.success(), "{output:?}");
    let info: quickthorn_api::JobInfo = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(info.state, JobState::Completed);
    assert!(files.iter().all(|file| !file.exists()));
    assert_eq!(job(&queue).state, JobState::Completed);
}

#[test]
fn an_answer_without_all_settles_one_item_and_a_stale_one_settles_none() {
    let temp = tempfile::tempdir().unwrap();
    let files = read_only_files(temp.path(), &["a", "b"]);
    let queue = parked_delete(temp.path(), &files);
    let parked = job(&queue);

    let stale = (parked.generation + 1).to_string();
    let refused = resolve(
        temp.path(),
        &["--decision", "delete", "--all", "--generation", &stale],
    );
    assert!(!refused.status.success(), "{refused:?}");
    assert!(stderr(&refused).contains("question changed"), "{refused:?}");
    assert_eq!(job(&queue), parked);
    assert!(files.iter().all(|file| file.exists()));

    // One item only: the job removes it and asks again about the next.
    let output = resolve(temp.path(), &["--decision", "delete"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(job(&queue).state, JobState::AwaitingDecision);
    assert!(!files[0].exists() && files[1].exists());

    let output = resolve(temp.path(), &["--decision", "skip"]);
    assert!(output.status.success(), "{output:?}");
    // A job that skipped anything says so, without recording a failure.
    let done = job(&queue);
    assert_eq!(done.state, JobState::CompletedWithErrors);
    assert_eq!((done.skipped, done.failure_count), (1, 0));
    assert!(files[1].exists());
    set_read_only(&files[1], false);
}

#[test]
fn a_job_without_a_read_only_question_is_refused_as_such() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for folder in ["queue", "out"] {
        fs::create_dir(dir.join(folder)).unwrap();
    }
    fs::write(dir.join("source"), b"mine").unwrap();
    fs::write(dir.join("out/source"), b"theirs").unwrap();
    invoke(
        dir,
        &[
            "copy",
            "source",
            "out",
            "--on-conflict",
            "ask",
            "--queue",
            "queue",
            "--wait",
        ],
    );
    let queue = dir.join("queue");
    let parked = job(&queue);
    assert!(parked.parked_on.is_some(), "{parked:?}");

    let refused = resolve(dir, &["--decision", "delete", "--json"]);
    assert!(!refused.status.success(), "{refused:?}");
    let error: quickthorn_api::ApiError = serde_json::from_slice(&refused.stderr).unwrap();
    assert!(
        error.reason.contains("no read-only question"),
        "{}",
        error.reason
    );
    assert_eq!(job(&queue), parked);
    assert_eq!(fs::read(dir.join("out/source")).unwrap(), b"theirs");
}

#[test]
fn a_workspace_script_whose_delete_parks_on_a_read_only_item_names_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("root");
    let queue = temp.path().join("queue");
    for folder in [root.join("held"), queue.clone()] {
        fs::create_dir_all(folder).unwrap();
    }
    let file = read_only_files(&root.join("held"), &["a"]).remove(0);
    let store = |name: &str| temp.path().join(name);
    let mut child = Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .env("QUICKTHORN_SETTINGS_FILE", store("settings.toml"))
        .arg("workspace")
        .arg("--root")
        .arg(&root)
        .arg("--queue")
        .arg(&queue)
        .arg("--no-auto-reconnect")
        .arg("--session-store")
        .arg(store("session.toml"))
        .arg("--settings-store")
        .arg(store("settings.toml"))
        .arg("--hotlist-store")
        .arg(store("hotlist.toml"))
        .arg("--connections-store")
        .arg(store("connections.toml"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(
        &mut child.stdin.take().unwrap(),
        b"exec select.pattern {\"pattern\":\"held\"}\nexec file.delete_permanent {\"confirmed\":true}\n",
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();

    assert!(!output.status.success(), "{output:?}");
    let text = stderr(&output);
    assert!(
        text.contains("read-only") && text.contains("resolve-read-only"),
        "{text}"
    );
    assert!(!text.contains("collision"), "{text}");
    assert!(file.exists());
    assert!(job(&queue).decisions.is_some_and(|decisions| matches!(
        decisions,
        quickthorn_api::ParkedDecisions::ReadOnly(_)
    )));
    set_read_only(&file, false);
}
