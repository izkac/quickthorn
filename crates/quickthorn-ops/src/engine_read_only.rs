//! Read-only items of a permanent delete: the job's read-only policy applied
//! where a removal is refused, and the question a job parks on under
//! [`ReadOnlyPolicy::Ask`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use quickthorn_api::{
    DecisionAvailability, JobId, JobState, ReadOnlyDecision, ReadOnlyDecisions, ReadOnlyPolicy,
    ReadOnlyQuestion,
};
use quickthorn_vfs::{DeleteMode, VPath, VfsError};

use super::{
    announce_park, fail_job, journal_write, lock, ControlState, Engine, Executed, JobRequest,
    OpsError, PlanItem, Shared,
};

/// The read-only item a job asks about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) path: VPath,
    pub(crate) is_dir: bool,
}

impl Question {
    pub(super) fn dto(&self) -> ReadOnlyQuestion {
        ReadOnlyQuestion {
            path: self.path.display().into(),
            is_dir: self.is_dir,
            decisions: ReadOnlyDecisions {
                delete: DecisionAvailability::Available,
                skip: DecisionAvailability::Available,
            },
        }
    }
}

/// A job's read-only question and answers. The standing answer lives on the
/// job's spec, as its rewritten [`ReadOnlyPolicy`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct State {
    /// The question the job waits on, durable before it is visible.
    pub(crate) parked: Option<Question>,
    /// An answer for one item only, used when that item is refused again.
    pub(crate) once: Option<(VPath, ReadOnlyDecision)>,
    /// The lowest plan item the running step asked about, parked when the
    /// step ends.
    asked: Option<(usize, Question)>,
}

impl State {
    /// Install the answer to `question`; one for every later item rewrites
    /// the job's `policy`.
    pub(crate) fn answer(
        &mut self,
        policy: &mut ReadOnlyPolicy,
        question: Question,
        decision: ReadOnlyDecision,
        apply_to_all: bool,
    ) {
        self.parked = None;
        if apply_to_all {
            *policy = standing(decision);
        } else {
            self.once = Some((question.path, decision));
        }
    }
}

/// The policy an answer for every later item stands for.
fn standing(decision: ReadOnlyDecision) -> ReadOnlyPolicy {
    match decision {
        ReadOnlyDecision::Delete => ReadOnlyPolicy::Delete,
        ReadOnlyDecision::Skip => ReadOnlyPolicy::Skip,
    }
}

/// What the policy made of one refused removal.
enum Verdict {
    /// Not a read-only refusal: ordinary failure handling, evidence included.
    Keep(VfsError),
    Removed,
    Skipped,
    Failed(VfsError),
    /// Left unfinished until the job's question is answered.
    Asked,
}

/// Apply the job's read-only policy to a refused removal of `item`.
fn refused(shared: &Shared, id: u64, index: usize, item: &PlanItem, error: VfsError) -> Verdict {
    let Some(is_dir) = read_only_refusal(shared, id, item, &error) else {
        return Verdict::Keep(error);
    };
    let target = item.target();
    match policy_for(shared, id, target) {
        ReadOnlyPolicy::Fail => Verdict::Failed(read_only_error(target, is_dir)),
        ReadOnlyPolicy::Skip => Verdict::Skipped,
        ReadOnlyPolicy::Delete => remove_flagged(shared, item, error),
        ReadOnlyPolicy::Ask => {
            let question = Question {
                path: target.clone(),
                is_dir,
            };
            ask(shared, id, index, question)
        }
    }
}

/// Whether `error` refused a permanent delete's item for its read-only flag,
/// and if so whether the item is a folder. Only an access-denied refusal pays
/// for the fresh metadata.
fn read_only_refusal(shared: &Shared, id: u64, item: &PlanItem, error: &VfsError) -> Option<bool> {
    let applies = matches!(error, VfsError::AccessDenied { .. })
        && item.action() == crate::ItemAction::Remove
        && !item.is_guarded()
        && is_permanent_delete(shared, id);
    applies
        .then(|| shared.provider.metadata(item.target()).ok())
        .flatten()
        .filter(|found| found.attributes.readonly == Some(true))
        .map(|found| found.is_dir())
}

fn is_permanent_delete(shared: &Shared, id: u64) -> bool {
    lock(&shared.jobs).get(&id).is_some_and(|record| {
        matches!(
            record.spec.request,
            JobRequest::Delete { .. } | JobRequest::DeleteChildren { .. }
        )
    })
}

fn remove_flagged(shared: &Shared, item: &PlanItem, refused: VfsError) -> Verdict {
    let mode = if item.is_directory_step() {
        DeleteMode::EmptyDirectory
    } else {
        DeleteMode::Single
    };
    match crate::runner::clear_and_remove(&*shared.provider, item.target(), mode, refused) {
        Ok(()) => Verdict::Removed,
        Err(error) => Verdict::Failed(error),
    }
}

/// Remember the question unless the step already asked about a lower item.
fn ask(shared: &Shared, id: u64, index: usize, question: Question) -> Verdict {
    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
        let asked = &mut record.read_only.asked;
        if asked.as_ref().is_none_or(|(lowest, _)| index < *lowest) {
            *asked = Some((index, question));
        }
    }
    Verdict::Asked
}

/// The answer for `target`: its one-item answer, used up here, or the
/// job's standing policy.
fn policy_for(shared: &Shared, id: u64, target: &VPath) -> ReadOnlyPolicy {
    let mut jobs = lock(&shared.jobs);
    let Some(record) = jobs.get_mut(&id) else {
        return ReadOnlyPolicy::Fail;
    };
    match record.read_only.once.take_if(|(path, _)| path == target) {
        Some((_, decision)) => standing(decision),
        None => record.spec.read_only_policy,
    }
}

fn read_only_error(target: &VPath, is_dir: bool) -> VfsError {
    let kind = if is_dir { "folder" } else { "file" };
    VfsError::Other {
        message: format!(
            "The {kind} is read-only, so it was not deleted: {}",
            target.display()
        ),
    }
}

/// One item run on its own: fold the policy into its failed removal.
pub(super) fn settle(
    (shared, id, index): (&Shared, u64, usize),
    item: &PlanItem,
    outcome: Executed,
) -> Executed {
    let Executed::Failed(error) = outcome else {
        return outcome;
    };
    match refused(shared, id, index, item, error) {
        Verdict::Keep(error) | Verdict::Failed(error) => Executed::Failed(error),
        Verdict::Removed => crate::runner::settle_removal(item, Ok(())),
        Verdict::Skipped => Executed::Skipped,
        Verdict::Asked => Executed::Interrupted,
    }
}

/// Positions of one delete slice the policy skipped.
#[derive(Default)]
pub(super) struct Skips(Vec<usize>);

impl Skips {
    /// The outcome of the refused removal at `pos`.
    pub(super) fn executed(&self, pos: usize, error: VfsError) -> Executed {
        if self.0.contains(&pos) {
            Executed::Skipped
        } else {
            Executed::Failed(error)
        }
    }
}

/// One slice of a parallel delete: fold the policy into its `results`. An
/// asked item is left unattempted and stops the batch. The removals after
/// a move keep their own rule (`runner::remove_entry`).
pub(super) fn settle_slice(
    shared: &Shared,
    id: u64,
    slice: &[usize],
    (indices, items): (&[usize], &[PlanItem]),
    results: &mut [Option<Result<(), VfsError>>],
    after_move: bool,
    halt: &AtomicBool,
) -> Skips {
    let mut skips = Skips::default();
    if after_move {
        return skips;
    }
    for (&pos, result) in slice.iter().zip(results.iter_mut()) {
        let (Some(Err(error)), Some(&index), Some(item)) =
            (&*result, indices.get(pos), items.get(pos))
        else {
            continue;
        };
        let error = error.clone();
        *result = match refused(shared, id, index, item, error.clone()) {
            Verdict::Keep(error) | Verdict::Failed(error) => Some(Err(error)),
            Verdict::Removed => Some(Ok(())),
            Verdict::Skipped => {
                skips.0.push(pos);
                Some(Err(error))
            }
            Verdict::Asked => {
                halt.store(true, Ordering::SeqCst);
                None
            }
        };
    }
    skips
}

/// Park the job on the lowest item its last step asked about, durable
/// before it is answerable, under the lock answers and cancel share.
/// Returns whether the job stopped here.
fn park(shared: &Arc<Shared>, id: u64) -> bool {
    // Every step ends here: without a question this costs one lock.
    if lock(&shared.jobs)
        .get(&id)
        .is_none_or(|record| record.read_only.asked.is_none())
    {
        return false;
    }
    let guard = lock(&shared.decision_lock);
    let question = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return false;
        };
        let asked = record.read_only.asked.take();
        // A cancelled job ends the ordinary way; its asked item stays.
        match asked {
            Some((_, question))
                if !record.state.is_terminal()
                    && record.control.state() != ControlState::Cancelled =>
            {
                question
            }
            _ => return false,
        }
    };
    if let Err(error) = journal_write(shared, |journal| {
        journal.read_only(JobId::new(id), &question, None)
    }) {
        drop(guard);
        fail_job(shared, id, &error);
        return true;
    }
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return true;
        };
        record.read_only.parked = Some(question);
        record.state = JobState::AwaitingDecision;
        record.running = false;
        shared.touch(&mut jobs, id)
    };
    drop(guard);
    announce_park(shared, event);
    true
}

/// Whether the job's loop goes on after a step: it stops where the step
/// parked on a read-only question.
pub(super) fn goes_on(shared: &Arc<Shared>, id: u64, keep_going: bool) -> bool {
    keep_going && !park(shared, id)
}

impl Engine {
    /// Answer the read-only question `id` is parked on: `decision` for that
    /// item, or with `apply_to_all` for it and every later read-only item of
    /// the job. `expected_generation` refuses an answer to an older question,
    /// as it does for collisions. Cancel with [`Engine::cancel`].
    pub fn resolve_read_only(
        &self,
        id: JobId,
        decision: ReadOnlyDecision,
        apply_to_all: bool,
        expected_generation: Option<u64>,
    ) -> crate::Result<()> {
        let guard = lock(&self.shared.decision_lock);
        let question = {
            let jobs = lock(&self.shared.jobs);
            let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
            let refuse = |why: &str| OpsError::InvalidRequest {
                message: format!("{id} {why}"),
            };
            let question = record
                .read_only
                .parked
                .clone()
                .filter(|_| record.state == JobState::AwaitingDecision)
                .ok_or_else(|| refuse("has no read-only question to answer"))?;
            if expected_generation.is_some_and(|expected| expected != record.generation) {
                return Err(refuse("read-only question changed; review the current one"));
            }
            question
        };
        journal_write(&self.shared, |journal| {
            journal.read_only(id, &question, Some((decision, apply_to_all)))
        })?;
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            let policy = &mut Arc::make_mut(&mut record.spec).read_only_policy;
            record
                .read_only
                .answer(policy, question, decision, apply_to_all);
            record.requeue(&self.shared);
        }
        drop(guard);
        self.start_ready();
        Ok(())
    }
}

#[cfg(test)]
#[path = "engine_read_only_tests.rs"]
mod tests;
