//! The read-only policy of a permanent delete in the journal (format 20).

use std::collections::BTreeMap;

use super::{Journal, PathRecord, Record, RecoveredJob, Result, READ_ONLY_FORMAT_VERSION};
use crate::engine::read_only::Question;
use quickthorn_api::{JobId, ReadOnlyDecision, ReadOnlyPolicy};

/// The default policy is not written, so such a job journals as before.
pub(super) fn is_fail(policy: &ReadOnlyPolicy) -> bool {
    *policy == ReadOnlyPolicy::Fail
}

impl Record {
    pub(super) fn requires_read_only_format(&self) -> bool {
        match self {
            Self::ReadOnly { .. } => true,
            Self::Submitted { read_only, .. } => !is_fail(read_only),
            _ => false,
        }
    }
}

impl Journal {
    /// Park on `question` when `answer` is `None`, or record its answer and
    /// whether it is for every later item. Durable before the caller acts.
    pub(crate) fn read_only(
        &mut self,
        job: JobId,
        question: &Question,
        answer: Option<(ReadOnlyDecision, bool)>,
    ) -> Result<()> {
        self.declare_format(READ_ONLY_FORMAT_VERSION)?;
        self.append(&Record::ReadOnly {
            job: job.get(),
            path: PathRecord::of(&question.path),
            is_dir: question.is_dir,
            decision: answer.map(|(decision, _)| decision),
            apply_to_all: answer.is_some_and(|(_, all)| all),
        })
    }
}

/// Fold one [`Record::ReadOnly`] into its unfinished job.
pub(super) fn replay(jobs: &mut BTreeMap<u64, RecoveredJob>, record: Record) {
    let Record::ReadOnly {
        job,
        path,
        is_dir,
        decision,
        apply_to_all,
    } = record
    else {
        return;
    };
    let Some(entry) = jobs
        .get_mut(&job)
        .filter(|entry| !entry.state.is_terminal())
    else {
        return;
    };
    entry.exact &= path.exact;
    let question = Question {
        path: path.to_vpath(),
        is_dir,
    };
    let state = &mut entry.read_only_state;
    match decision {
        None => state.parked = Some(question),
        Some(decision) => state.answer(&mut entry.read_only, question, decision, apply_to_all),
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::engine::read_only::Question;
    use quickthorn_vfs::VPath;

    const JOB: u64 = 1;

    fn delete_spec(policy: ReadOnlyPolicy) -> JobSpec {
        JobSpec::new(
            JobRequest::Delete {
                targets: vec![VPath::parse("/notes/plan.txt").expect("path")],
                recursive: false,
            },
            ConflictPolicy::Fail,
        )
        .with_read_only_policy(policy)
    }

    fn file(dir: &tempfile::TempDir) -> impl AsRef<Path> + '_ {
        dir.path().join("queue.jsonl")
    }

    /// A journal holding one submitted delete, and the format it declared.
    fn submitted(policy: ReadOnlyPolicy) -> (tempfile::TempDir, u32) {
        let dir = tempfile::tempdir().expect("directory");
        let mut journal = Journal::open(file(&dir)).expect("journal");
        journal
            .submitted_plan(
                JobId::new(JOB),
                &delete_spec(policy),
                &Plan::new(Vec::new(), Vec::new()),
            )
            .expect("submit");
        (dir, journal.format)
    }

    fn encoded(policy: ReadOnlyPolicy) -> String {
        let spec = delete_spec(policy);
        serde_json::to_string(&Record::Submitted {
            deferred_scan: false,
            reviewed: false,
            preserve_reviewed_relocations: false,
            queue_incarnation: None,
            job: JOB,
            request: RequestRecord::for_spec(&spec),
            conflict: spec.conflict_policy,
            error: spec.error_policy,
            retry_of: None,
            transfer_options: None,
            read_only: spec.read_only_policy,
        })
        .expect("encode")
    }

    fn recovered(path: impl AsRef<Path>) -> RecoveredJob {
        replay(path)
            .expect("replay")
            .jobs
            .into_iter()
            .find(|job| job.id.get() == JOB)
            .expect("job recovered")
    }

    fn question() -> Question {
        Question {
            path: VPath::parse("/notes/plan.txt").expect("path"),
            is_dir: false,
        }
    }

    #[test]
    fn a_fail_job_journals_as_before_and_reads_back_as_fail() {
        // Without the field the record is exactly what older builds wrote,
        // so reading it back is reading an old record.
        assert!(!encoded(ReadOnlyPolicy::Fail).contains("read_only"));
        let (dir, format) = submitted(ReadOnlyPolicy::Fail);
        assert!(format < READ_ONLY_FORMAT_VERSION);
        assert_eq!(recovered(file(&dir)).read_only, ReadOnlyPolicy::Fail);

        let prepared =
            Journal::prepare_submission(JobId::new(JOB), &delete_spec(ReadOnlyPolicy::Fail))
                .expect("prepare");
        assert!(!String::from_utf8_lossy(&prepared.line).contains("read_only"));
        assert!(prepared.required_format < READ_ONLY_FORMAT_VERSION);
    }

    #[test]
    fn a_chosen_policy_is_journaled_under_its_format_and_read_back() {
        for policy in [
            ReadOnlyPolicy::Ask,
            ReadOnlyPolicy::Delete,
            ReadOnlyPolicy::Skip,
        ] {
            assert!(encoded(policy).contains(&format!("\"read_only\":\"{policy:?}\"")));
            let (dir, format) = submitted(policy);
            assert_eq!(format, READ_ONLY_FORMAT_VERSION);
            assert_eq!(recovered(file(&dir)).read_only, policy);

            let deferred = tempfile::tempdir().expect("directory");
            let mut journal = Journal::open(file(&deferred)).expect("journal");
            let prepared = Journal::prepare_submission(JobId::new(JOB), &delete_spec(policy))
                .expect("prepare");
            assert_eq!(prepared.required_format, READ_ONLY_FORMAT_VERSION);
            journal.submit_prepared(prepared).expect("submit");
            drop(journal);
            assert_eq!(recovered(file(&deferred)).read_only, policy);
        }
    }

    #[test]
    fn a_parked_question_and_its_standing_answer_survive_a_resume() {
        let (dir, _) = submitted(ReadOnlyPolicy::Ask);
        let path = file(&dir);
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .read_only(JobId::new(JOB), &question(), None)
            .expect("park");
        drop(journal);
        let parked = recovered(&path);
        assert_eq!(parked.read_only_state.parked, Some(question()));
        assert_eq!(parked.read_only, ReadOnlyPolicy::Ask);

        let mut journal = Journal::open(&path).expect("reopen");
        journal
            .read_only(
                JobId::new(JOB),
                &question(),
                Some((ReadOnlyDecision::Delete, true)),
            )
            .expect("answer");
        drop(journal);
        // Opening again, as a restarted process does, keeps the answer.
        drop(Journal::open(&path).expect("restart"));
        let answered = recovered(&path);
        assert_eq!(answered.read_only_state.parked, None);
        assert_eq!(answered.read_only, ReadOnlyPolicy::Delete);
    }

    #[test]
    fn an_answer_for_one_item_keeps_the_policy() {
        let (dir, _) = submitted(ReadOnlyPolicy::Ask);
        let path = file(&dir);
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .read_only(JobId::new(JOB), &question(), None)
            .expect("park");
        journal
            .read_only(
                JobId::new(JOB),
                &question(),
                Some((ReadOnlyDecision::Skip, false)),
            )
            .expect("answer");
        drop(journal);
        let answered = recovered(&path);
        assert_eq!(answered.read_only, ReadOnlyPolicy::Ask);
        assert_eq!(answered.read_only_state.parked, None);
        assert_eq!(
            answered.read_only_state.once,
            Some((question().path, ReadOnlyDecision::Skip))
        );
    }
}
