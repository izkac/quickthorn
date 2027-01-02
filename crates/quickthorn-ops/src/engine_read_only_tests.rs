//! Read-only items of a permanent delete, driven through the engine worker
//! that runs `Delete` jobs, on a FakeVfs that refuses read-only deletes the
//! way Windows does.

use quickthorn_api::ReadOnlyPolicy;
use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};
use quickthorn_vfs::{SetAttributesRequest, VPath, VfsError, VfsProvider};

use super::super::*;
use super::Question;

fn vp(path: &str) -> VPath {
    VPath::parse(path).expect("test path")
}

/// `files` and `folders` under a refusing FakeVfs, the `read_only` ones flagged.
fn fixture(folders: &[&str], files: &[&str], read_only: &[&str], width: usize) -> Arc<FakeVfs> {
    let mut builder = FakeVfs::builder().parallel_items(width);
    for folder in folders {
        builder = builder.dir(folder);
    }
    for file in files {
        builder = builder.file_with_content(file, b"kept".to_vec());
    }
    let vfs = builder.build().refusing_read_only_deletes();
    for path in read_only {
        set_read_only(&vfs, path, true);
    }
    Arc::new(vfs)
}

fn set_read_only(vfs: &FakeVfs, path: &str, flag: bool) {
    vfs.set_attributes(
        &vp(path),
        &SetAttributesRequest {
            read_only: Some(flag),
            ..Default::default()
        },
    )
    .expect("set read-only");
}

fn exists(vfs: &FakeVfs, path: &str) -> bool {
    vfs.metadata(&vp(path)).is_ok()
}

fn is_read_only(vfs: &FakeVfs, path: &str) -> bool {
    vfs.metadata(&vp(path))
        .is_ok_and(|found| found.attributes.readonly == Some(true))
}

struct Queue {
    engine: Engine,
    dir: tempfile::TempDir,
}

fn open(vfs: &Arc<FakeVfs>, dir: &tempfile::TempDir) -> Engine {
    let journal = Journal::open(dir.path().join("jobs.jsonl")).expect("journal");
    Engine::open(vfs.clone(), journal, |_| {}).expect("engine")
}

fn queue(vfs: &Arc<FakeVfs>) -> Queue {
    let dir = tempfile::tempdir().expect("journal folder");
    Queue {
        engine: open(vfs, &dir),
        dir,
    }
}

fn delete(engine: &Engine, targets: &[&str], recursive: bool, policy: ReadOnlyPolicy) -> JobId {
    engine
        .submit(
            JobSpec::new(
                JobRequest::Delete {
                    targets: targets.iter().map(|target| vp(target)).collect(),
                    recursive,
                },
                ConflictPolicy::Fail,
            )
            .with_read_only_policy(policy),
        )
        .expect("submit")
}

fn failures(engine: &Engine, id: JobId) -> Vec<ItemFailure> {
    engine.failures(id, 0, 100).expect("known job").failures
}

mod delete {
    use super::*;

    #[test]
    fn a_read_only_file_and_folder_fail_by_default_saying_why() {
        let read_only = ["/notes/plan.txt", "/archive"];
        let vfs = fixture(&["/notes", "/archive"], &["/notes/plan.txt"], &read_only, 1);
        let queue = queue(&vfs);
        let id = queue
            .engine
            .submit(JobSpec::new(
                JobRequest::Delete {
                    targets: read_only.iter().map(|path| vp(path)).collect(),
                    recursive: false,
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit");
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        let failed = failures(&queue.engine, id);
        assert_eq!(failed.len(), read_only.len());
        for (path, failure) in read_only.iter().zip(&failed) {
            assert!(exists(&vfs, path) && is_read_only(&vfs, path), "{path}");
            assert_eq!(failure.path, vp(path).display());
            assert!(!matches!(failure.error, VfsError::AccessDenied { .. }));
            assert!(
                failure.error.to_string().contains("read-only"),
                "{}",
                failure.error
            );
        }
    }

    #[test]
    fn skip_leaves_read_only_items_in_place() {
        let read_only = ["/notes/plan.txt", "/archive"];
        let vfs = fixture(&["/notes", "/archive"], &["/notes/plan.txt"], &read_only, 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &read_only, false, ReadOnlyPolicy::Skip);
        // A job that skipped anything says so.
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        let job = queue.engine.job(id).expect("job");
        assert_eq!(job.skipped, read_only.len() as u64);
        assert_eq!(job.failure_count, 0);
        assert!(read_only.iter().all(|path| is_read_only(&vfs, path)));
    }

    #[test]
    fn delete_clears_the_flag_and_removes_the_file_and_the_folder() {
        let read_only = ["/notes/plan.txt", "/archive"];
        let vfs = fixture(&["/notes", "/archive"], &["/notes/plan.txt"], &read_only, 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &read_only, false, ReadOnlyPolicy::Delete);
        assert_eq!(queue.engine.wait(id), Some(JobState::Completed));
        assert!(read_only.iter().all(|path| !exists(&vfs, path)));
    }

    #[test]
    fn the_flag_comes_back_when_the_delete_still_fails() {
        let path = "/notes/plan.txt";
        let vfs = fixture(&["/notes"], &[path], &[path], 1);
        // The first delete is refused for the flag; the one after clearing it fails.
        vfs.schedule(
            FaultRule::fail(
                OpKind::Delete,
                VfsError::Io {
                    message: "the disk went away".into(),
                },
            )
            .on_path(&vp(path))
            .after_calls(1),
        );
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &[path], false, ReadOnlyPolicy::Delete);
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        assert!(exists(&vfs, path) && is_read_only(&vfs, path));
        let failed = failures(&queue.engine, id);
        assert_eq!(failed.len(), 1);
        assert!(matches!(failed[0].error, VfsError::Io { .. }));
    }

    /// Review finding: "Retry failed files" must keep the job's read-only
    /// policy, as it keeps its conflict and error policies.
    #[test]
    fn a_retry_keeps_the_read_only_policy() {
        let path = "/notes/plan.txt";
        // Not read-only yet: the first job fails for an unrelated reason.
        let vfs = fixture(&["/notes"], &[path], &[], 1);
        vfs.schedule(
            FaultRule::fail(
                OpKind::Delete,
                VfsError::Io {
                    message: "the disk went away".into(),
                },
            )
            .on_path(&vp(path)),
        );
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &[path], false, ReadOnlyPolicy::Delete);
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        // Before the retry the disk is back and the file became read-only.
        vfs.clear_faults();
        set_read_only(&vfs, path, true);
        let RetryOutcome::Submitted { job: retry, .. } =
            queue.engine.retry_failed(id, false).expect("retry")
        else {
            panic!("the failed delete must be retryable");
        };
        // Delete policy carried over: removed. Fail would keep it, read-only.
        assert_eq!(queue.engine.wait(retry), Some(JobState::Completed));
        assert!(!exists(&vfs, path));
    }

    #[test]
    fn other_access_denied_failures_keep_their_evidence_and_ask_nothing() {
        let path = "/notes/plan.txt";
        let run = |policy| {
            let vfs = fixture(&["/notes"], &[path], &[], 1);
            vfs.schedule(
                FaultRule::fail(
                    OpKind::Delete,
                    VfsError::AccessDenied {
                        path: vp(path).display(),
                    },
                )
                .on_path(&vp(path)),
            );
            let queue = queue(&vfs);
            let id = delete(&queue.engine, &[path], false, policy);
            let state = queue.engine.wait(id);
            assert!(exists(&vfs, path));
            (state, failures(&queue.engine, id))
        };
        let (plain_state, plain) = run(ReadOnlyPolicy::Fail);
        for policy in [
            ReadOnlyPolicy::Ask,
            ReadOnlyPolicy::Delete,
            ReadOnlyPolicy::Skip,
        ] {
            let (state, failed) = run(policy);
            assert_eq!(state, plain_state);
            assert_eq!(state, Some(JobState::CompletedWithErrors));
            assert_eq!(failed.len(), 1);
            assert!(matches!(failed[0].error, VfsError::AccessDenied { .. }));
            assert!(failed[0].evidence.is_some());
            assert_eq!(failed[0].evidence, plain[0].evidence);
        }
    }

    #[test]
    fn a_parallel_delete_applies_the_policy_to_each_read_only_file() {
        let files = ["/box/a", "/box/b", "/box/c", "/box/d", "/box/e", "/box/f"];
        let read_only = ["/box/b", "/box/d", "/box/e"];
        for policy in [ReadOnlyPolicy::Skip, ReadOnlyPolicy::Delete] {
            let vfs = fixture(&["/box"], &files, &read_only, 4);
            let queue = queue(&vfs);
            let id = delete(&queue.engine, &["/box"], true, policy);
            let state = queue.engine.wait(id);
            let job = queue.engine.job(id).expect("job");
            for file in files {
                let kept = policy == ReadOnlyPolicy::Skip && read_only.contains(&file);
                assert_eq!(exists(&vfs, file), kept, "{file} under {policy:?}");
            }
            if policy == ReadOnlyPolicy::Skip {
                // The folder still holds what was skipped.
                assert_eq!(state, Some(JobState::CompletedWithErrors));
                assert_eq!(job.skipped, read_only.len() as u64);
                let failed = failures(&queue.engine, id);
                assert_eq!(failed.len(), 1);
                assert!(matches!(
                    failed[0].error,
                    VfsError::DirectoryNotEmpty { .. }
                ));
            } else {
                assert_eq!(state, Some(JobState::Completed));
                assert!(!exists(&vfs, "/box"));
            }
        }
    }
}

mod ask {
    use super::*;
    use quickthorn_api::{DecisionAvailability, ReadOnlyDecision};

    /// The question the job is parked on.
    fn question(engine: &Engine, id: JobId) -> quickthorn_api::ReadOnlyQuestion {
        let job = engine.job(id).expect("job");
        assert_eq!(job.state, JobState::AwaitingDecision);
        match job.decisions {
            Some(ParkedDecisions::ReadOnly(question)) => question,
            other => panic!("parked on {other:?}"),
        }
    }

    fn answer(engine: &Engine, id: JobId, decision: ReadOnlyDecision, all: bool) {
        let generation = engine.job(id).expect("job").generation;
        engine
            .resolve_read_only(id, decision, all, Some(generation))
            .expect("answer");
    }

    #[test]
    fn asking_parks_naming_the_item_and_delete_this_one_parks_at_the_next() {
        let files = ["/notes/a.txt", "/notes/b.txt", "/notes/c.txt"];
        let read_only = ["/notes/a.txt", "/notes/c.txt"];
        let vfs = fixture(&["/notes"], &files, &read_only, 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &files, false, ReadOnlyPolicy::Ask);

        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let first = question(&queue.engine, id);
        assert_eq!(first.path, vp(read_only[0]).display().into());
        assert!(!first.is_dir);
        assert_eq!(first.decisions.delete, DecisionAvailability::Available);
        assert_eq!(first.decisions.skip, DecisionAvailability::Available);
        assert!(exists(&vfs, read_only[0]));

        answer(&queue.engine, id, ReadOnlyDecision::Delete, false);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        assert_eq!(
            question(&queue.engine, id).path,
            vp(read_only[1]).display().into()
        );
        assert!(!exists(&vfs, read_only[0]) && !exists(&vfs, "/notes/b.txt"));

        answer(&queue.engine, id, ReadOnlyDecision::Skip, false);
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        assert!(exists(&vfs, read_only[1]) && is_read_only(&vfs, read_only[1]));
        assert_eq!(queue.engine.job(id).expect("job").skipped, 1);
    }

    #[test]
    fn a_read_only_folder_is_asked_about_too() {
        let vfs = fixture(&["/archive"], &[], &["/archive"], 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &["/archive"], false, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let asked = question(&queue.engine, id);
        assert_eq!(asked.path, vp("/archive").display().into());
        assert!(asked.is_dir);
    }

    /// A parallel delete of `/box`: its files, an empty read-only folder in
    /// it, and the `read_only` files.
    fn parallel_box(read_only: &[&str]) -> (Arc<FakeVfs>, Vec<&'static str>) {
        let files = vec!["/box/a", "/box/b", "/box/c", "/box/d", "/box/e", "/box/f"];
        let vfs = fixture(&["/box", "/box/sub"], &files, read_only, 4);
        set_read_only(&vfs, "/box/sub", true);
        (vfs, files)
    }

    #[test]
    fn delete_for_all_later_items_finishes_without_parking_again() {
        let read_only = ["/box/b", "/box/d", "/box/e"];
        let (vfs, files) = parallel_box(&read_only);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &["/box"], true, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let asked = question(&queue.engine, id).path;
        assert!(read_only
            .iter()
            .any(|path| vp(path).display() == asked.as_str()));

        answer(&queue.engine, id, ReadOnlyDecision::Delete, true);
        assert_eq!(queue.engine.wait(id), Some(JobState::Completed));
        assert!(files.iter().all(|file| !exists(&vfs, file)));
        assert!(!exists(&vfs, "/box/sub") && !exists(&vfs, "/box"));
    }

    #[test]
    fn skip_for_all_later_items_keeps_them_and_their_folder_fails_not_empty() {
        let read_only = ["/box/b", "/box/d", "/box/e"];
        let (vfs, files) = parallel_box(&read_only);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &["/box"], true, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));

        answer(&queue.engine, id, ReadOnlyDecision::Skip, true);
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        for file in &files {
            assert_eq!(exists(&vfs, file), read_only.contains(file), "{file}");
        }
        let kept = read_only.len() + 1; // and the read-only folder
        assert_eq!(queue.engine.job(id).expect("job").skipped, kept as u64);
        let failed = failures(&queue.engine, id);
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].path, vp("/box").display());
        assert!(matches!(
            failed[0].error,
            VfsError::DirectoryNotEmpty { .. }
        ));
    }

    #[test]
    fn a_missing_question_and_a_changed_one_are_refused_in_different_words() {
        let path = "/notes/plan.txt";
        let vfs = fixture(&["/notes"], &[path], &[path], 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &[path], false, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let stale = queue.engine.job(id).expect("job").generation - 1;
        let refusal = |generation| {
            queue
                .engine
                .resolve_read_only(id, ReadOnlyDecision::Skip, false, generation)
                .expect_err("refused")
                .to_string()
        };
        assert!(refusal(Some(stale)).contains("question changed"));
        answer(&queue.engine, id, ReadOnlyDecision::Skip, false);
        assert_eq!(queue.engine.wait(id), Some(JobState::CompletedWithErrors));
        assert!(refusal(None).contains("no read-only question"));
    }

    #[test]
    fn an_answer_to_an_older_question_is_refused() {
        let path = "/notes/plan.txt";
        let vfs = fixture(&["/notes"], &[path], &[path], 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &[path], false, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let generation = queue.engine.job(id).expect("job").generation;
        assert!(queue
            .engine
            .resolve_read_only(id, ReadOnlyDecision::Delete, false, Some(generation - 1))
            .is_err());
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        assert!(exists(&vfs, path));
        assert!(queue
            .engine
            .resolve_conflict(id, ConflictDecision::Skip, false)
            .is_err());

        queue
            .engine
            .resolve_read_only(id, ReadOnlyDecision::Delete, false, Some(generation))
            .expect("current answer");
        assert_eq!(queue.engine.wait(id), Some(JobState::Completed));
        assert!(!exists(&vfs, path));
    }

    #[test]
    fn a_parked_job_is_still_parked_after_a_restart() {
        let path = "/notes/plan.txt";
        let vfs = fixture(&["/notes"], &[path], &[path], 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &[path], false, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        let Queue { engine, dir } = queue;
        drop(engine);

        let engine = open(&vfs, &dir);
        assert_eq!(question(&engine, id).path, vp(path).display().into());
        answer(&engine, id, ReadOnlyDecision::Delete, false);
        assert_eq!(engine.wait(id), Some(JobState::Completed));
        assert!(!exists(&vfs, path));
    }

    #[test]
    fn a_standing_answer_survives_a_restart() {
        let files = ["/notes/a.txt", "/notes/b.txt", "/notes/c.txt"];
        let vfs = fixture(&["/notes"], &files, &files, 1);
        let dir = tempfile::tempdir().expect("journal folder");
        let spec = JobSpec::new(
            JobRequest::Delete {
                targets: files.iter().map(|file| vp(file)).collect(),
                recursive: false,
            },
            ConflictPolicy::Fail,
        )
        .with_read_only_policy(ReadOnlyPolicy::Ask);
        let id = JobId::new(1);
        {
            // The process that parked and was answered, killed before it ran on.
            let mut writer = Journal::open(dir.path().join("jobs.jsonl")).expect("journal");
            let plan = crate::scan(vfs.as_ref(), &spec).expect("plan");
            writer.submitted_plan(id, &spec, &plan).expect("submit");
            let asked = Question {
                path: vp(files[0]),
                is_dir: false,
            };
            writer.read_only(id, &asked, None).expect("park");
            writer
                .read_only(id, &asked, Some((ReadOnlyDecision::Delete, true)))
                .expect("answer");
        }
        let engine = open(&vfs, &dir);
        engine.resume_recovered_job(id).expect("resume");
        assert_eq!(engine.wait(id), Some(JobState::Completed));
        assert!(files.iter().all(|file| !exists(&vfs, file)));
    }

    #[test]
    fn cancelling_a_parked_job_keeps_what_it_removed() {
        let files = ["/notes/a.txt", "/notes/b.txt"];
        let vfs = fixture(&["/notes"], &files, &files[1..], 1);
        let queue = queue(&vfs);
        let id = delete(&queue.engine, &files, false, ReadOnlyPolicy::Ask);
        assert_eq!(queue.engine.wait(id), Some(JobState::AwaitingDecision));
        queue.engine.cancel(id).expect("cancel");
        assert_eq!(queue.engine.wait(id), Some(JobState::Cancelled));
        assert!(!exists(&vfs, files[0]));
        assert!(exists(&vfs, files[1]) && is_read_only(&vfs, files[1]));
    }
}
