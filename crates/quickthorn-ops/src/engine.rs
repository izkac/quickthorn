//! The queue: jobs, workers, control and progress.
//!
//! # Threading
//!
//! One worker thread per running job, with a configurable maximum that
//! defaults to **one**. Concurrent writes to a single spindle fight each
//! other, and the right default is provider-aware in a way the Phase-5
//! locations model will be able to express and nothing here can. One is the
//! honest default until then, and the field exists so raising it later is
//! configuration rather than redesign.
//!
//! Pause and cancel are an [`Control`] atomic read once per chunk, never a
//! channel and never a lock: the worker reads it while holding a write handle
//! open, and a switch that could block there would be a deadlock waiting for a
//! slow disk.
//!
//! # Events
//!
//! The engine emits invalidation-shaped events — a job id and a monotonic
//! counter, nothing else. A consumer that misses every one of them recovers by
//! querying, which is what ADR-0004 requires of anything that might one day
//! cross a socket, and what stops a progress number existing only in an event
//! nobody caught.
//!
//! The sink is an in-process callback because this boundary is a compile-time
//! link by construction. The prohibition on callbacks is about `quickthorn-api` —
//! the wire — which sits above both this crate and its caller.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, RwLock, TryLockError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use quickthorn_api::{
    HistoryCounts, HistoryFilter, JobId, OpKind, PathDisplay, RetryAvailability, RetryItem,
    RetryOutcome, RetryRefusal, StatusGroup, TransferOperation, VPathRepr,
};
use quickthorn_platform::trash::{OsTrash, Trash};
use quickthorn_vfs::{StagingTag, UndoBackupTag, VPath, VfsError, VfsName, VfsProvider};

use crate::error::{OpsError, Result, RetentionError};
use quickthorn_api::{
    ConflictDecision, ConflictDecisions, ConflictPolicy, DecisionAvailability, FailureDecisions,
    JobState, ParkedDecisions,
};

use crate::job::{op_kind, JobRequest, JobSpec, PlanItem};
use crate::journal::{
    apply_history_retention, system_time_to_unix_secs, BackupState, FailedItemRecord,
    FinishedBatchEntry, ItemOutcome, Journal, LiveHistoryJob, OutcomeStore, PersistedOutcomeRow,
    RecoveredBackup, RetentionPolicy, ReviewedSubmission, TerminalSummary,
    FAILED_ITEMS_RECORDED_MAX,
};
use crate::rate_limiter::{GlobalRate, RateLimiter};
use crate::runner::{
    execute_item_with_split_stream, execute_pack_members, execute_trash_group,
    execute_trash_purge_group, pack_batch_end, BackupCheckpoint, Control, ControlState, Executed,
    ItemContext, ItemMutation, OverwriteBackupContext,
};
use crate::undo_stack::{UndoLimits, UndoStack};
use crate::{
    BackupOwnership, EffectPath, ProviderIdentity, UndoOrigin, UndoReceipt, UndoUnavailable,
};
use crate::{
    ReverseExecutionMode, ReverseItemOutcome, ReversePlan, ReversePlanItem, ReversePreflightError,
    ReverseRefusal,
};

/// Largest number of completed file-outcome rows one job's retention ring
/// keeps, oldest evicted first (task 2.5, `operation-engine` spec's "File
/// observation windows have bounded retention").
pub const MAX_FILE_OUTCOMES_PER_JOB: u64 = 1024;

/// Largest number of completed file-outcome rows the whole engine keeps
/// across every job combined, oldest evicted first regardless of which job
/// owns it.
pub const MAX_FILE_OUTCOMES_PER_ENGINE: u64 = 8192;

/// Largest number of rows one [`Engine::file_outcomes`] call returns, however
/// large `len` the caller asks for — the same shape as
/// [`Engine::queue_window`]/[`Engine::failures`].
pub const MAX_FILE_OUTCOME_WINDOW: u32 = 128;

/// Largest number of byte/time samples [`Engine::observation`]'s rate/ETA
/// math keeps, over the most recent [`TIMING_SAMPLE_WINDOW`] of active
/// transfer — a fixed-size ring, never grown or reallocated per sample (task
/// 2.6, `operation-engine` spec's "Transfer timing uses bounded monotonic
/// samples").
const MAX_TIMING_SAMPLES: usize = 32;

/// How far back a sample may be and still count toward rate/ETA math.
const TIMING_SAMPLE_WINDOW: Duration = Duration::from_secs(5);

/// The minimum span between the oldest and newest kept sample before a rate
/// is shown at all.
const MIN_RATE_SAMPLE_SPAN: Duration = Duration::from_millis(250);

/// How long a read tolerates no fresh transfer sample before rate/ETA are
/// reported unavailable rather than stale.
const RATE_FRESHNESS: Duration = Duration::from_secs(5);

/// Lock a mutex, recovering the inner value even if a prior panic poisoned it.
///
/// The queue's own invariants do not depend on a panicking thread having
/// finished cleanly, and refusing to answer any query for the rest of the
/// process because one item panicked would be a worse failure than the one
/// that caused it.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How far a job has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub items_done: u64,
    pub items_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Planned byte work resolved by skipping; unavailable in legacy retired history.
    pub bytes_skipped: Option<u64>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            items_done: 0,
            items_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            bytes_skipped: Some(0),
        }
    }
}

impl Progress {
    /// Add another job's progress to this one, saturating.
    ///
    /// Saturating rather than wrapping: an aggregate that wrapped would make a
    /// progress bar run backwards, and this crate denies panics.
    fn add(&mut self, other: &Progress) {
        self.items_done = self.items_done.saturating_add(other.items_done);
        self.items_total = self.items_total.saturating_add(other.items_total);
        self.bytes_done = self.bytes_done.saturating_add(other.bytes_done);
        self.bytes_total = self.bytes_total.saturating_add(other.bytes_total);
        self.bytes_skipped = self
            .bytes_skipped
            .zip(other.bytes_skipped)
            .map(|(a, b)| a.saturating_add(b));
    }
}

/// Typed per-item failure classification for trash restore and purge jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrashItemFailureKind {
    MissingOrSpent,
    CrossVolume,
    OriginalVolumeUnavailable,
    Refused,
}

/// One item that did not succeed, and why.
#[derive(Debug, Clone)]
pub struct ItemFailure {
    pub evidence: Option<crate::FailureEvidence>,
    pub path: String,
    pub error: VfsError,
    pub trash_failure: Option<TrashItemFailureKind>,
}

struct JobFailure {
    evidence: Option<crate::FailureEvidence>,
    source: Option<VPath>,
    /// Absent for job-wide errors and legacy failures with no known item.
    target: Option<VPath>,
    error: VfsError,
    trash_failure: Option<TrashItemFailureKind>,
}

/// The path a verification failure names; `None` for every other error.
fn verify_failure_path(error: &VfsError) -> Option<&str> {
    match error {
        VfsError::VerifyMismatch { path } | VfsError::VerifyUnreadable { path, .. } => Some(path),
        _ => None,
    }
}

impl From<&crate::ScanError> for JobFailure {
    fn from(error: &crate::ScanError) -> Self {
        Self {
            evidence: Some(crate::FailureEvidence::scan(&error.error)),
            source: None,
            target: Some(error.path.clone()),
            error: error.error.clone(),
            trash_failure: None,
        }
    }
}

/// Stable identity of unfinished failed work. Scan errors have no plan item.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum FailureIdentity {
    Scan { ordinal: usize },
    Item { index: usize, end: usize },
}

/// Positive evidence from the actual attempt, never inferred from its error.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RetryProof {
    #[default]
    Unknown,
    BeforeMutation,
    SourceUnopened,
    AtomicStagingAbandoned,
    ExactOverwriteRestored,
}

/// The exact unfinished failure, retained independently of the plan cursor.
/// Absence of mutation facts does not prove that the attempt had no effect.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingFailure {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<crate::FailureEvidence>,
    /// Query annotation, computed from the authoritative attempt and plan.
    /// Never persisted or trusted as replay permission.
    #[serde(skip)]
    pub decisions: Option<FailureDecisions>,
    #[serde(default)]
    pub retry_proof: RetryProof,
    #[serde(default)]
    pub attempt_announced_bytes: u64,
    #[serde(default)]
    pub retry_requested: bool,
    pub identity: FailureIdentity,
    pub source: Option<String>,
    pub target: String,
    pub reason: String,
    /// Preserve the live typed error through a Retry, Skip or Abort decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) verify_error: Option<ParkedVerifyFailure>,
    /// Typed trash failure classification when a trash restore or purge item failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_failure: Option<TrashItemFailureKind>,
    /// All failed paths when preparation of this same plan item was incomplete.
    pub scan_coverage: Vec<(String, String)>,
    pub scan_coverage_total: u64,
    pub effects: Vec<crate::UndoEffect>,
    pub unavailable_reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ParkedVerifyFailure {
    pub(crate) kind: crate::journal::VerifyFailure,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_target: Option<crate::journal::PathRecord>,
}

impl PendingFailure {
    /// Verification classification for an observed failure.
    pub fn verification_error(&self) -> Option<VfsError> {
        self.verify_error
            .as_ref()
            .map(|error| error.kind.clone().into_error())
    }

    fn bounded(&self) -> Self {
        // Display limits never change the durable evidence or action paths.
        let display_reason = |reason: &str| reason.chars().take(1024).collect::<String>();
        Self {
            decisions: self.decisions.clone(),
            evidence: self.evidence.clone(),
            retry_proof: self.retry_proof,
            attempt_announced_bytes: self.attempt_announced_bytes,
            retry_requested: self.retry_requested,
            identity: self.identity.clone(),
            source: self.source.clone(),
            target: self.target.clone(),
            reason: display_reason(&self.reason),
            verify_error: self.verify_error.as_ref().map(|error| ParkedVerifyFailure {
                kind: error.kind.clone(),
                retry_target: None,
            }),
            trash_failure: self.trash_failure,
            scan_coverage: self
                .scan_coverage
                .iter()
                .take(128)
                .map(|(path, reason)| (path.clone(), display_reason(reason)))
                .collect(),
            scan_coverage_total: self.scan_coverage_total,
            effects: self.effects.clone(),
            unavailable_reasons: self
                .unavailable_reasons
                .iter()
                .take(128)
                .map(|reason| display_reason(reason))
                .collect(),
        }
    }

    fn queried(&self, items: &[PlanItem]) -> Self {
        let mut failure = self.bounded();
        failure.decisions = Some(failure_decisions(self, items));
        failure
    }
}

pub(crate) fn shift_pending_failures(
    pending: &mut BTreeMap<FailureIdentity, PendingFailure>,
    at: usize,
    added: usize,
) {
    *pending = std::mem::take(pending)
        .into_values()
        .map(|mut failure| {
            if let FailureIdentity::Item { index, end } = &mut failure.identity {
                if *index > at {
                    *index = *index - 1 + added;
                }
                if *end > at {
                    *end = *end - 1 + added;
                }
            }
            (failure.identity.clone(), failure)
        })
        .collect();
}

/// Whether a job's failure details are available to query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureDetails {
    /// The recorded rows are available, subject to the journal's per-job cap.
    Recorded,
    /// The journal has a count for this terminal job but no failure details.
    Unavailable,
}

/// A bounded window over a job's recorded failures.
///
/// ADR-0002 applies to jobs exactly as it does to listings: a job over a
/// hundred thousand entries must not be able to answer a query with a hundred
/// thousand entries. `total` counts all failures, including any without a
/// saved row after recovery.
#[derive(Debug, Clone)]
pub struct FailureWindow {
    pub failures: Vec<ItemFailure>,
    pub total: u64,
}

/// Everything a caller can learn about one job in a bounded payload.
#[derive(Debug, Clone)]
pub struct JobSummary {
    pub id: JobId,
    /// The original job id, which may no longer be held in History.
    pub retry_of: Option<JobId>,
    /// The newest retry still held by the engine.
    pub retried_as: Option<JobId>,
    pub verb: &'static str,
    pub kind: OpKind,
    pub source: Option<PathDisplay>,
    pub destination: Option<String>,
    pub retry: RetryAvailability,
    pub state: JobState,
    pub progress: Progress,
    pub transfer_options: crate::TransferOptions,
    pub filter_counts: Option<crate::FilterCounts>,
    pub filter_matched_nothing: bool,
    pub source_folders_kept: u64,
    /// Files successfully published after a staged SHA-256 comparison.
    pub verified_files: u64,
    pub verify_failed_files: u64,
    /// Monotonic, bumped on every observable change. A consumer compares it
    /// with the last one it saw to know whether its view is stale.
    pub generation: u64,
    /// How many items failed. The failures themselves come through
    /// [`Engine::failures`], which is windowed.
    pub failure_count: u64,
    /// How many items the policy deliberately left alone.
    pub skipped: u64,
    /// The collision this job is parked on, if it is parked.
    pub parked_on: Option<crate::ParkedConflict>,
    /// Current answerable failure; terminal jobs retain evidence only.
    pub parked_failure: Option<PendingFailure>,
    /// Authoritative choices for the current question, with no provider I/O.
    pub decisions: Option<ParkedDecisions>,
    /// Unfinalized failure evidence, also retained after cancellation.
    pub pending_failure_count: u64,
    /// True when this job reopened from the journal and still needs an
    /// explicit [`Engine::resume_recovered_job`] (or bulk
    /// [`Engine::resume_recovered`]) before [`start_next`] may pick it up.
    /// Fresh submissions are never awaiting resume.
    pub awaiting_resume: bool,
    /// The wall-clock moment this job settled — mirrors
    /// [`JobRecord::finish_time`], `None` for exactly the same reason
    /// (not yet terminal, or a recovered/legacy job that has no real finish
    /// moment to report). History renders "Time unavailable" for the latter
    /// rather than a fabricated timestamp.
    pub finish_time: Option<SystemTime>,
    /// Missing parent directories recreated during a trash-restore job (bounded).
    pub recreated_parents: Vec<String>,
}

/// Which paged queue view a caller wants from [`Engine::queue_window`].
///
/// Independent of each other by construction: reading any [`Self::History`]
/// page never changes what [`Self::Active`] reports, and vice versa. That
/// independence is the whole point — see the `engine.rs` module docs' bug
/// report that [`Engine::jobs`] forces a caller to read the whole list to
/// find running work, and a recent-N history window can bury it further.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueView {
    /// Every non-terminal job: awaiting a decision, recovered awaiting
    /// resume, running, paused, then queued, in that order.
    Active,
    /// Every terminal job, newest terminal first.
    History,
}

/// One page of a [`QueueView`].
///
/// `total` is this view's count, not the other view's and not a blended
/// figure — reading a History page must never report a total that implies
/// Active shrank. `order_generation` is [`Engine::queue_window`]'s snapshot
/// of the same counter [`QueueSummary::order_generation`] reports; a caller
/// comparing the two knows whether its page and its summary describe the
/// same membership/order.
#[derive(Debug, Clone)]
pub struct QueueWindow {
    pub jobs: Vec<JobSummary>,
    pub total: u64,
    pub order_generation: u64,
    pub counts: Option<HistoryCounts>,
}

/// One count per [`JobState`] variant, across every job the engine holds —
/// not just the ones in either [`QueueView`]. Fixed size: the closed
/// activity band renders this without paging anything, and its payload
/// cannot grow with the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QueueStateCounts {
    pub queued: u64,
    pub running: u64,
    pub paused: u64,
    pub awaiting_decision: u64,
    pub completed: u64,
    pub completed_with_errors: u64,
    pub failed: u64,
    pub cancelled: u64,
}

/// A fixed-size digest of the whole queue, for a band that must render
/// without paging anything.
///
/// `featured` names at most **two** jobs that need a look — an unfinished
/// job, or a terminal one whose issues this session has not acknowledged
/// (task 2.7). The band shows two individually actionable rows for two such
/// jobs, and one named featured row plus [`Self::counts`] for three or more.
/// Priority: awaiting a decision or a terminal job with unreviewed issues
/// (tied), then running, then paused or recovered (tied), then the next
/// queued job. A terminal job with no unreviewed issues — acknowledged, or
/// never had any — is never featured; [`Self::history_total`] and
/// [`Self::counts`] already account for it.
#[derive(Debug, Clone)]
pub struct QueueSummary {
    pub counts: QueueStateCounts,
    pub active_total: u64,
    pub history_total: u64,
    pub featured: Vec<JobId>,
    /// Every terminal job whose issues are unreviewed in this engine session
    /// (task 2.7's [`unreviewed_issues`] predicate — the exact rule
    /// [`Self::featured`] restricts itself to a two-id cap for), not just the
    /// ones [`Self::featured`] has room to name. `featured` stays capped at
    /// two because it also names *which* job the band's single featured row
    /// shows; this is the honest *count* a header needs when a third or
    /// later unreviewed terminal job would otherwise go uncounted. Computed
    /// with the identical predicate `Engine::has_unreviewed_issues` answers
    /// per-job — never a second definition of "unreviewed".
    pub unreviewed_issue_total: u64,
    pub order_generation: u64,
}

/// A bounded description of the accepted sources. Captured direct children
/// name their parent; other requests use one representative path.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SourceSummary<P = String> {
    pub count: u64,
    pub representative: P,
}

/// What an accepted operation *is*: captured once from the [`JobRequest`]
/// the caller submitted, and read from nothing else. `Engine::observation`
/// derives this straight from [`JobSpec::request`] on every call rather than
/// caching it at submission — equivalent in truth (nothing in this crate
/// ever rewrites a job's `spec.request` after it is inserted; see
/// `tests/observation.rs`'s navigation-independence test) and it means there
/// is no second copy of the route to let drift.
///
/// One arm per [`JobRequest`] variant grouping that shares a real shape —
/// no catch-all: `Copy`/`Move`/`Pack` have a destination, `Rename` has a
/// `to`, `MultiRename` has many `to`s (so it gets its own bounded
/// representative pair), `Delete`/`Trash` have targets and no destination,
/// `Mkdir`/`CreateFile` have one path, and `Undo` names the job it reverses
/// rather than any path — `JobRequest::Undo` carries no path fields at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteSummary<P = String> {
    /// `Copy`, `Move`, `Pack`.
    Transfer {
        sources: SourceSummary<P>,
        destination: P,
    },
    /// `Rename`.
    Rename { from: P, to: P },
    /// `MultiRename`. No single destination — each pair has its own — so
    /// the representative carries both sides of one pair.
    MultiRename {
        pairs: SourceSummary<P>,
        representative_to: P,
    },
    /// `Delete`, `Trash`. No destination.
    Remove { targets: SourceSummary<P> },
    /// `ChangeAttributes`, `TestArchive`. Operates in place; no destination.
    Modify { targets: SourceSummary<P> },
    /// `Mkdir`, `CreateFile`.
    Create { path: P },
    /// `Undo`. Describes the reversal by naming the job it reverses; the
    /// request itself carries nothing else.
    Undo { source_job: JobId },
    /// `Redo`. Names the job whose undone step it applies again.
    Redo { source_job: JobId },
}

/// The two paths History can reveal for one finished job: the first source
/// as its row shows it, and where the operation put that source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevealPaths {
    /// The first source; `None` only for an undo, which names no path.
    pub source: Option<VPath>,
    /// The first source's counterpart that the operation wrote: under the
    /// destination folder by its own name for a copy or move, the exact
    /// target for a pair, rename or copy-to, the archive for a pack, the
    /// created path for a create, the target itself for an attribute change.
    /// `None` for delete, trash and undo, which write nothing.
    pub destination: Option<VPath>,
}

/// Execution's sub-phases, distinct from [`JobState`] — added observation
/// that sits beside state rather than a new state or control transition
/// (`operation-engine` spec, "Transfer observation is engine-owned and
/// truthful").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    AwaitingApproval,
    /// Not yet moving work: queued, parked, paused, or a deferred job whose
    /// plan has not been scanned yet.
    Preparing,
    /// A worker is actively executing items.
    Transferring,
    /// Every item has been handed to its provider action, but the job has
    /// not settled — today this is a pack batch's archive encode-and-publish
    /// window (`runner::execute_pack_members`), the one place this crate
    /// already does real post-transfer work before a job can complete.
    Finalizing,
    /// The job's [`JobState`] is terminal. Phase does not invent a fifth
    /// terminal shape — it agrees with state here by construction.
    Settled,
}

/// Whether a job's progress counts bytes or items — the two have no common
/// unit, and a caller dividing bytes by an item total (or vice versa) would
/// read a meaningless percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkUnit {
    /// `Copy`, `Move`, `Pack` — real byte throughput.
    Bytes,
    /// Every other request: renames, deletes, trash, mkdir, create-file and
    /// undo have no byte stream to report (`operation-engine` spec's
    /// "Rename has no invented throughput" scenario, and the observation
    /// inventory this task read confirms it structurally for every one of
    /// these — see `runner.rs`'s one-syscall-per-item actions).
    Items,
}

/// A total that can be honestly unknown — the gap the bare-`u64` [`Progress`]
/// cannot express. `Unknown` is not zero: a job still scanning has no total
/// yet, and rendering that as 0% or 100% would be a lie in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkTotal {
    Known(u64),
    Unknown,
}

/// Identity, size and transfer progress of the item a job is executing right
/// now — the "current file" track the details dialog draws beside the job's
/// own overall percentage (`operation-engine` spec, "File and overall
/// percentages differ").
///
/// `transferred` is [`WorkTotal::Unknown`] for an item whose action has no
/// byte stream to observe (rename, trash, delete, mkdir, create-file) —
/// deliberately never a fabricated zero or a copied-in-full guess. For an
/// item that does stream bytes (copy, pack member), it starts at
/// `Known(0)` — zero really have moved yet, which is a fact, not a guess —
/// and is updated at the same chunk/segment accounting points that already
/// feed the job's own byte total.
///
/// A pack job batches every consecutive `PackMember` item that shares one
/// archive target into a single run (`runner::pack_batch_end`), and the
/// underlying sink (`quickthorn_vfs::archive::pack`) reports one running total
/// across the *whole* batch, not per member. So for a pack batch this names
/// the batch, not one file: `path` is the shared archive target, and `total`
/// / `transferred` are the batch's summed bytes — matching exactly what the
/// sink reports. Reporting a lone member's size as `total` while the sink's
/// cumulative total keeps climbing across the rest of the batch is exactly
/// the fabricated-over-100%, wrongly-labelled reading this type must not
/// produce.
///
/// `total` is the item's own plan-time size ([`PlanItem::known_bytes`]), or
/// the batch's summed member sizes for a pack. It too can be
/// [`WorkTotal::Unknown`]: a trash item's plan size is a sentinel rather than
/// a measurement (`plan::scan_trash` keeps no size), and reporting that as
/// `Known(0)` would say a real file is empty — the same rule
/// [`FileOutcomeRow::Pending`] follows for the very same items.
///
/// Only ever describes the item actually in flight: cleared the moment that
/// item settles (`run_job`'s per-item checkpoint), before the next item's own
/// entry replaces it — including when the next item is a guarded step that
/// never runs at all (a blocked cross-device-move delete). Between items
/// there is deliberately no "current" item to name, not a stale settled one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentItem {
    pub path: String,
    /// The entry this item reads from, when it has one
    /// ([`crate::job::PlanItem::source`]) — `None` for actions with no
    /// source (mkdir, create-file). Read-only plumbing for [`waiting_ref`]:
    /// a copy can be genuinely blocked on either side of the transfer, and
    /// [`Self::path`] alone (always the *destination*) cannot name the
    /// source's mount (KF10, `workspace-network-recovery` group-4 review,
    /// round 2 — a download's SFTP source was never checked at all, only
    /// its always-local destination).
    pub source: Option<String>,
    pub total: WorkTotal,
    pub transferred: WorkTotal,
    /// Staged destination read-back, tracked separately from published bytes.
    pub verification: Option<VerificationProgress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationProgress {
    pub bytes_read: u64,
    pub total_bytes: u64,
}

/// File outcomes, counted separately from plan-item counters
/// (`design.md` decision 3): directory-creation steps are plan items but are
/// never copied files, so `items_done` is the wrong number for "files
/// copied". `pending` is every file-shaped item this job knows about that has
/// not yet settled — including the one [`Observation::current_item`] names.
///
/// The item that is the guarded delete-half of a cross-device move
/// (`PlanItem::is_guarded`) is deliberately excluded from every field here:
/// its copy half already counted the file once, and counting the cleanup
/// delete too would report one moved file as two.
///
/// # Only safe to read alongside [`Observation::total`] and [`Observation::phase`]
///
/// A deferred job before its scan has `files_total == 0`, which makes this
/// type read as a fully-known zero — `succeeded`/`skipped`/`failed`/`pending`
/// all `0` with [`Self::split_known`] `true`, because there is nothing
/// settled yet to make the split unknown. That reading is honest only in the
/// company of the two fields it never travels with on its own:
/// `Observation::total` is [`WorkTotal::Unknown`] and `Observation::phase` is
/// [`Phase::Preparing`] for that same job, and *together* those three say "not
/// scanned yet", not "zero files". Read alone, this type cannot tell that
/// case apart from a job that genuinely has no files — an unenforced
/// coupling: nothing in this type's own shape stops a caller from taking it
/// out of `Observation` and forwarding it by itself. Any caller that puts
/// this on the wire (groups 3-5 of `workspace-operations-redesign`) must
/// carry `total`/`phase` alongside it, not drop them once this reads as
/// zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileOutcomes {
    pub succeeded: u64,
    pub skipped: u64,
    pub failed: u64,
    pub pending: u64,
    /// Whether `succeeded`/`skipped`/`failed` are a real split of this job's
    /// settled files, or an honest zero standing in for "unknown" (task
    /// 2.8b). `pending` needs no such flag — it is always derivable from the
    /// settled/total boundary the journal keeps faithfully — but a job
    /// recovered from the journal never gets its pre-crash
    /// succeeded/skipped/failed split back: the journal keeps only
    /// aggregate `items_done`/`skipped`/`failures` counts, mixed with
    /// directory-creation and -removal steps that the journal cannot tell
    /// apart from files after the fact, so there is no honest way to derive
    /// the file-only split for anything settled before the crash.
    ///
    /// `false` exactly when this job carries any such un-recovered settled
    /// files — **permanently**, even after it resumes and racks up real
    /// post-resume counts, because the pre-crash portion of the split never
    /// becomes knowable. A bare `0` here would read as "no files
    /// succeeded", which is exactly the fabricated success/failure state
    /// the capability spec forbids.
    pub split_known: bool,
}

/// How one settled file-shaped item's row in a [`FileOutcomeWindow`] came out
/// — the same three terminal shapes [`FileOutcomes`] counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOutcomeResult {
    Succeeded,
    Skipped,
    SkippedEncrypted,
    Failed,
    /// Published after successful staged read-back.
    Verified,
    /// Read-back failed or the staged bytes differed from the source.
    VerifyFailed,
}

/// One row of a [`FileOutcomeWindow`]. Never a guess: a position whose detail
/// is not retained reports [`Self::Expired`], not a fabricated
/// [`Self::Pending`] or a fabricated settled result (`operation-engine`
/// spec's "File observation windows have bounded retention" — a window must
/// not relabel a missing observation as Waiting or Success).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOutcomeRow {
    /// Not yet reached — read straight from the job's own plan/cursor state
    /// (task 2.5's "pending-plan state" reuse), never a second stored copy.
    /// `total` is the item's own plan-time size — [`PlanItem::known_bytes`],
    /// not `PlanItem::bytes` (task 9.3). The two differ exactly where it
    /// matters here: a trash item's `bytes` is `0` as a sentinel for "no byte
    /// contribution" (`plan::scan_trash` reads the target's metadata and
    /// keeps no size), so reporting it as `Known(0)` would state, as a fact,
    /// that a real file with real content is empty. `WorkTotal::Unknown` is
    /// what that case reports instead. Never the currently-transferring
    /// item's *live* bytes either — those belong to
    /// [`Observation::current_item`], read alongside this row by path, not
    /// folded into it.
    Pending { path: String, total: WorkTotal },
    /// The staged destination is being read back before publication.
    Verifying {
        path: String,
        readback: VerificationProgress,
    },
    /// Settled, with its retained detail — including what this row's own
    /// item actually transferred and its known total (task 9.3). Never
    /// borrowed from a different row's [`Observation::current_item`]
    /// progress: `transferred` is captured once, at this item's own
    /// checkpoint (`run_job`'s `Executed::Done`/`Skipped`/`Failed` arms), the
    /// same moment [`push_file_outcome_row`] retains the row at all.
    ///
    /// `transferred` is only ever a *measured* amount. It is
    /// [`WorkTotal::Known`] exactly when this row's own item streamed bytes
    /// and the engine has that item's own measurement:
    ///
    /// - A [`FileOutcomeResult::Succeeded`] row from an action with no byte
    ///   stream — a same-filesystem rename, a delete, a trash — reports
    ///   `Unknown`. Their `Executed::Done` carries `item.bytes()`, the
    ///   pre-scan estimate handed straight back, so repeating it in a field
    ///   called "transferred" would be exactly the fabricated copied-bytes
    ///   the `operation-engine` spec's no-invented-throughput scenario
    ///   forbids — and would contradict [`Observation::current_item`], which
    ///   already reports `Unknown` for the very same item while it runs.
    /// - A succeeded *multi-member pack* row reports `Unknown` too: the pack
    ///   sink (`quickthorn_vfs::archive::pack`) reports one running total across
    ///   the whole batch and `Executed::Done` carries that aggregate, which
    ///   is never split back out per member. Substituting the member's plan
    ///   size would print an estimate as a measurement — and one always
    ///   equal to the `total` beside it. The measured aggregate stays where
    ///   it is honest: the job's own byte total.
    /// - A [`FileOutcomeResult::Failed`] row reports `Unknown`. Bytes may
    ///   well have been read and streamed before the fault (the sink's
    ///   `announced_bytes` counted them), but a failed publish is atomic —
    ///   nothing landed at the destination — so no amount was transferred,
    ///   and no partial figure that column could honestly show exists.
    /// - [`FileOutcomeResult::Skipped`] is the one place a zero is a fact:
    ///   skipped means never attempted, so `WorkTotal::Known(0)` is a real
    ///   measurement (the same "seeded with a real zero" reasoning
    ///   [`CurrentItem`]'s own docs give for a stream that has not moved any
    ///   bytes yet).
    ///
    /// `total` is [`PlanItem::known_bytes`], with the same unknown-size case
    /// [`Self::Pending`]'s doc comment describes.
    Settled {
        path: String,
        result: FileOutcomeResult,
        transferred: WorkTotal,
        total: WorkTotal,
    },
    /// A settled position whose row detail is no longer retained — evicted
    /// under the per-job or engine-wide cap, or (for a job recovered from the
    /// journal) never captured in this process at all. Explicitly not a
    /// success, skip, failure or pending guess, and — task 9.3 — carries no
    /// bytes either: an evicted row has no retained detail to report, and
    /// inventing any number here would be exactly the fabrication this
    /// type's whole shape exists to forbid.
    Expired,
}

/// A bounded page over one job's file outcomes: pending rows straight from
/// plan/cursor state, completed rows from the bounded retention ring,
/// [`FileOutcomeRow::Expired`] for anything outside it. Same shape as
/// [`QueueWindow`]/[`FailureWindow`] — see their docs for why `total` is
/// reported alongside a capped page rather than assumed from `rows.len()`.
#[derive(Debug, Clone)]
pub struct FileOutcomeWindow {
    pub rows: Vec<FileOutcomeRow>,
    /// Every file-shaped item this job knows about, settled or pending —
    /// exactly [`FileOutcomes`]' own denominator.
    pub total: u64,
    /// The first file-index position this call could answer with settled
    /// detail rather than [`FileOutcomeRow::Expired`]. Equals the number of
    /// settled files when nothing has been evicted.
    pub retained_from: u64,
    pub generation: u64,
}

/// One retained completed-file row, kept in per-job insertion order.
/// `file_index` addresses it within its own job's file-shaped item order (for
/// [`Engine::file_outcomes`]); `global_sequence` orders it against every
/// other job's rows for engine-wide oldest-first eviction — the two numbers
/// disagree across jobs by construction, which is exactly why eviction needs
/// its own field rather than reusing `file_index`.
#[derive(Debug, Clone)]
struct FileOutcomeEntry {
    file_index: u64,
    /// The plan index of the item this row settles. Rows are kept in plan
    /// order by it, so items of a parallel batch that settle out of order
    /// still land at the position the serial run gives them.
    item_index: usize,
    global_sequence: u64,
    path: String,
    result: FileOutcomeResult,
    /// What this item actually transferred, captured once at settle time —
    /// see [`FileOutcomeRow::Settled`]'s own doc comment for why this is
    /// never re-derived from `current_item` later (task 9.3).
    transferred: WorkTotal,
    /// This item's own known size, same source [`FileOutcomeRow::Pending`]'s
    /// `total` reads (`PlanItem::bytes`).
    total: WorkTotal,
}

/// Monotonic time source, injectable so tests can control elapsed/rate math
/// deterministically (task 2.6).
///
/// `quickthorn-ops` cannot depend on `quickthorn-core` — that dependency runs the other
/// way (`quickthorn-core` depends on this crate) — so this is a small crate-local
/// trait rather than reusing `quickthorn_core::clock::Clock`, whose own docs
/// independently reach the same crate-local-trait shape for the identical
/// reason. `quickthorn_testkit::TestClock` implements *that* trait, not this one,
/// and `quickthorn-testkit` is only a dev-dependency here in any case; this crate's
/// own tests define their own stepped clock against this trait instead.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;

    /// Wait until the deadline or a control change. A stepped clock can
    /// advance directly to the deadline instead of calling the wall waiter.
    fn wait_for_transfer(&self, deadline: Instant, wait: &mut dyn FnMut(Duration)) {
        wait(deadline.saturating_duration_since(self.now()));
    }

    /// A wall-clock reading, for the one fact this crate needs to render
    /// rather than merely compare: [`JobRecord::finish_time`], stamped once
    /// when a job settles. `Instant` cannot answer this — it is deliberately
    /// not tied to any epoch — so this is a second method rather than a
    /// second trait: one seam, two readings of it, so a caller injecting a
    /// [`Clock`] for elapsed/rate determinism (task 2.6) does not also have
    /// to reimplement a wall-clock stub it never asked for.
    ///
    /// Defaulted to `SystemTime::now()` so every existing implementor —
    /// [`SystemClock`] and this crate's own test `SteppedClock`s — keeps
    /// compiling unchanged; only a caller that actually needs a controlled
    /// wall-clock reading overrides it. Tests exercising finish-time facts
    /// assert *presence*, not an exact value, so the real clock behind this
    /// default is enough — see `queue_views.rs`/`recovery.rs`'s finish-time
    /// tests.
    fn wall_now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// The real wall clock. `Instant` is already monotonic, so this is a
/// zero-cost pass-through — the default every [`Engine`] uses unless
/// [`Engine::with_clock`] overrides it.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall_now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// Cumulative measured stream bytes and settled streamed files, independent
/// of the currently displayed file. Retained only for one live interval.
#[derive(Debug, Clone, Copy)]
struct TimingSample {
    at: Instant,
    bytes: u64,
    files: u64,
}

/// Elapsed time since a job's execution first started **in this process** —
/// not since submission, not since a dialog opened. [`Self::Unavailable`] is
/// not a fabricated zero: it is what a job recovered from the journal reports
/// until it actually resumes running here (`operation-engine` spec: "unknown
/// pre-recovery duration explicit").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElapsedTime {
    Unavailable,
    Known(Duration),
}

/// Elapsed/rate/ETA facts computed at read time from bounded monotonic
/// samples — never advanced by a timer (`operation-engine` spec's
/// "Observation does not amplify transfer events"). Sits beside
/// [`Observation::current_item`]/[`Observation::total`] rather than folded
/// into either, since elapsed applies to every job (bytes or items) while
/// rate/ETA only ever populate for a job that streams bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub elapsed: ElapsedTime,
    /// Bytes per second, floored. `None` while queued, paused, blocked,
    /// finalizing, before two fresh samples span
    /// [`MIN_RATE_SAMPLE_SPAN`], or after [`RATE_FRESHNESS`] without a new
    /// transfer sample.
    pub rate_bytes_per_sec: Option<u64>,
    /// Settled streamed files per second; never rename or skip estimates.
    pub rate_files_per_sec: Option<u64>,
    /// Approximate remaining time. `None` under the same conditions as
    /// [`Self::rate_bytes_per_sec`], or when the byte total is unknown (no
    /// ETA without a denominator).
    pub eta: Option<Duration>,
}

/// The engine-owned observation snapshot: route, phase and work-total facts
/// about one job, independent of anything a frontend is currently looking
/// at. See `Engine::observation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub is_copy_or_move: bool,
    pub route: RouteSummary,
    pub phase: Phase,
    pub unit: WorkUnit,
    pub total: WorkTotal,
    pub current_item: Option<CurrentItem>,
    pub file_outcomes: FileOutcomes,
    pub filter_counts: Option<crate::FilterCounts>,
    pub source_folders_kept: u64,
    pub verified_files: u64,
    pub verify_failed_files: u64,
    /// Configured and effective transfer budgets, in bytes per second.
    pub job_speed_limit: Option<u64>,
    pub global_speed_limit: Option<u64>,
    pub effective_speed_limit: Option<u64>,
    pub waiting_for_speed_limit: bool,
    pub timing: Timing,
    /// A bounded reference to the provider-owned recovery attempt this
    /// job's execution is genuinely blocked on right now — `None` unless
    /// [`Self::phase`] is [`Phase::Transferring`] **and** the provider
    /// backing [`Self::current_item`]'s path reports it is actively
    /// retrying (`operation-engine` spec, "Provider recovery observation
    /// preserves operation safety": "SHALL expose bounded references... when
    /// their execution is actually waiting on it").
    ///
    /// Computed at read time straight from the provider
    /// (`VfsProvider::recovery_attempt`) — the same live fact
    /// [`crate::Engine::jobs_waiting_on`] reads to disclose every job a Stop
    /// retrying would affect. Never a second, engine-maintained copy that
    /// could drift from the provider's own retry state, and never set by a
    /// timer: a terminal or paused job is never labelled waiting (`phase`
    /// alone rules that out — only `Transferring` is ever checked).
    pub waiting: Option<quickthorn_vfs::ProviderRecoveryRef>,
    /// The same authoritative counter [`JobSummary::generation`] reports for
    /// this job, read from the identical field at the identical moment
    /// (task 3.2, `workspace-operations-redesign`) — never a second copy
    /// that could drift out of step with it.
    ///
    /// **What it is for: ordering, not equality.** A details dialog compares
    /// it against the generation it already holds and discards a reply that
    /// is older, instead of stitching an out-of-order snapshot onto a newer
    /// view. That is the guarantee this counter supports.
    ///
    /// **What it is not:** two reads sharing a generation do *not* describe
    /// the same observable state. Several mutations deliberately do not bump
    /// it — starting an item assigns [`Self::current_item`] without a
    /// `touch`, `set_finalizing` clears its flag the same way, and
    /// `Shared::note_order`'s own docs list `resume`, `resolve_conflict`, the
    /// `start_*` Queued-to-Running claim and `resume_recovered` as state
    /// changes that reclassify a job without bumping the per-job counter.
    /// [`Self::timing`] is computed at read time from the clock and is
    /// generation-independent by construction (design decision 5). Do not
    /// build a re-render skip on generation equality.
    pub generation: u64,
}

/// What the engine tells its caller. Identity and staleness, nothing more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobEvent {
    pub job: JobId,
    pub generation: u64,
}

/// One directory path to test against newly settled job mutations.
#[derive(Debug, Clone, Copy)]
pub struct MutationTarget<'a> {
    pub path: &'a quickthorn_vfs::VPath,
    /// When `true`, mutations deeper beneath `path` also match (used for
    /// archive mounts where nested members synthesize or remove implied parent
    /// directories).
    pub include_descendants: bool,
}

/// Pre-indexed target set for matching settled job mutations against many
/// directory targets (e.g. open tabs or hundreds of loaded folder-tree nodes)
/// in a single pass over each job's items (`O(targets * depth + items)`)
/// instead of `O(targets * items)`.
struct TargetMatcher<'a> {
    /// Exact target segments (`entry == t`) and non-empty strict prefixes of
    /// targets (`!entry.is_empty() && t.starts_with(entry)`).
    entry_self_or_ancestor: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>>,
    /// Exact target segments, queried with a direct parent (`entry.len() ==
    /// t.len() + 1 && entry.starts_with(t)`) or with `dir` (`d == t`).
    exact_targets: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>>,
    /// Targets with `include_descendants == true`, keyed by `t`.
    descendant_targets: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>>,
    /// Prefix `&t[..k]` (`0 <= k < t.len()`) mapped to `(&t[k], idx)` for
    /// `TransferChildren` child-segment overlap tests.
    child_segment_targets:
        HashMap<&'a [quickthorn_vfs::VfsName], Vec<(&'a quickthorn_vfs::VfsName, usize)>>,
    matched: Vec<bool>,
    remaining: usize,
}

impl<'a> TargetMatcher<'a> {
    fn new(targets: &[MutationTarget<'a>]) -> Self {
        let mut entry_self_or_ancestor: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>> =
            HashMap::with_capacity(targets.len() * 2);
        let mut exact_targets: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>> =
            HashMap::with_capacity(targets.len());
        let mut descendant_targets: HashMap<&'a [quickthorn_vfs::VfsName], Vec<usize>> =
            HashMap::new();
        let mut child_segment_targets: HashMap<
            &'a [quickthorn_vfs::VfsName],
            Vec<(&'a quickthorn_vfs::VfsName, usize)>,
        > = HashMap::new();

        for (idx, target) in targets.iter().enumerate() {
            let segs = target.path.segments();
            exact_targets.entry(segs).or_default().push(idx);
            entry_self_or_ancestor.entry(segs).or_default().push(idx);
            for k in 1..segs.len() {
                entry_self_or_ancestor
                    .entry(&segs[..k])
                    .or_default()
                    .push(idx);
            }
            for k in 0..segs.len() {
                child_segment_targets
                    .entry(&segs[..k])
                    .or_default()
                    .push((&segs[k], idx));
            }
            if target.include_descendants {
                descendant_targets.entry(segs).or_default().push(idx);
            }
        }

        Self {
            entry_self_or_ancestor,
            exact_targets,
            descendant_targets,
            child_segment_targets,
            matched: vec![false; targets.len()],
            remaining: targets.len(),
        }
    }

    fn is_done(&self) -> bool {
        self.remaining == 0
    }

    fn mark_all(&mut self) {
        self.matched.fill(true);
        self.remaining = 0;
    }

    fn mark_indices(&mut self, indices: &[usize]) {
        for &idx in indices {
            if let Some(slot) = self.matched.get_mut(idx) {
                if !*slot {
                    *slot = true;
                    self.remaining = self.remaining.saturating_sub(1);
                }
            }
        }
    }

    fn mark_dir_segments(&mut self, dir: &[quickthorn_vfs::VfsName]) {
        if self.remaining == 0 {
            return;
        }
        if let Some(indices) = self.exact_targets.get(dir) {
            for &idx in indices {
                if let Some(slot) = self.matched.get_mut(idx) {
                    if !*slot {
                        *slot = true;
                        self.remaining = self.remaining.saturating_sub(1);
                    }
                }
            }
        }
        if self.remaining > 0 && !self.descendant_targets.is_empty() {
            for k in 0..=dir.len() {
                if let Some(indices) = self.descendant_targets.get(&dir[..k]) {
                    for &idx in indices {
                        if let Some(slot) = self.matched.get_mut(idx) {
                            if !*slot {
                                *slot = true;
                                self.remaining = self.remaining.saturating_sub(1);
                            }
                        }
                    }
                    if self.remaining == 0 {
                        return;
                    }
                }
            }
        }
    }

    fn mark_dir(&mut self, dir: &quickthorn_vfs::VPath) {
        self.mark_dir_segments(dir.segments());
    }

    fn mark_entry_segments(&mut self, entry: &[quickthorn_vfs::VfsName]) {
        if self.remaining == 0 {
            return;
        }
        if let Some(indices) = self.entry_self_or_ancestor.get(entry) {
            for &idx in indices {
                if let Some(slot) = self.matched.get_mut(idx) {
                    if !*slot {
                        *slot = true;
                        self.remaining = self.remaining.saturating_sub(1);
                    }
                }
            }
            if self.remaining == 0 {
                return;
            }
        }
        if let Some((_, parent)) = entry.split_last() {
            if let Some(indices) = self.exact_targets.get(parent) {
                for &idx in indices {
                    if let Some(slot) = self.matched.get_mut(idx) {
                        if !*slot {
                            *slot = true;
                            self.remaining = self.remaining.saturating_sub(1);
                        }
                    }
                }
                if self.remaining == 0 {
                    return;
                }
            }
        }
        if !self.descendant_targets.is_empty() {
            for k in 0..=entry.len() {
                if let Some(indices) = self.descendant_targets.get(&entry[..k]) {
                    for &idx in indices {
                        if let Some(slot) = self.matched.get_mut(idx) {
                            if !*slot {
                                *slot = true;
                                self.remaining = self.remaining.saturating_sub(1);
                            }
                        }
                    }
                    if self.remaining == 0 {
                        return;
                    }
                }
            }
        }
    }

    fn mark_entry(&mut self, entry: &quickthorn_vfs::VPath) {
        self.mark_entry_segments(entry.segments());
    }

    fn mark_child_segments(
        &mut self,
        parent: &quickthorn_vfs::VPath,
        names: &[quickthorn_vfs::VfsName],
    ) {
        if self.remaining == 0 {
            return;
        }
        let Some(wanted) = self.child_segment_targets.get(parent.segments()) else {
            return;
        };
        let mut pending_by_name: HashMap<&quickthorn_vfs::VfsName, Vec<usize>> = HashMap::new();
        for &(child, idx) in wanted {
            if !self.matched[idx] {
                pending_by_name.entry(child).or_default().push(idx);
            }
        }
        if pending_by_name.is_empty() {
            return;
        }
        for name in names {
            if let Some(indices) = pending_by_name.remove(name) {
                self.mark_indices(&indices);
                if self.remaining == 0 || pending_by_name.is_empty() {
                    break;
                }
            }
        }
    }

    fn into_matched_indices(self) -> Vec<usize> {
        self.matched
            .into_iter()
            .enumerate()
            .filter_map(|(i, m)| m.then_some(i))
            .collect()
    }
}

fn record_estimated_items(record: &JobRecord) -> u64 {
    let known = record
        .progress
        .items_total
        .max(record.items.len() as u64)
        .max(record.files_total);
    let hint = match &record.spec.request {
        crate::JobRequest::TransferChildren { names, .. }
        | crate::JobRequest::DeleteChildren { names, .. }
        | crate::JobRequest::TrashChildren { names, .. } => names.len() as u64,
        crate::JobRequest::Copy { sources, .. }
        | crate::JobRequest::Move { sources, .. }
        | crate::JobRequest::Pack { sources, .. }
        | crate::JobRequest::Unpack { sources, .. }
        | crate::JobRequest::TestArchive { sources } => sources.len() as u64,
        crate::JobRequest::Delete { targets, .. }
        | crate::JobRequest::Trash { targets }
        | crate::JobRequest::ChangeAttributes { targets, .. } => targets.len() as u64,
        crate::JobRequest::TransferPairs { pairs, .. }
        | crate::JobRequest::CreateLinks { pairs, .. }
        | crate::JobRequest::MultiRename { pairs } => pairs.len() as u64,
        _ => 0,
    };
    known.max(hint)
}

fn match_record_targets(record: &JobRecord, matcher: &mut TargetMatcher<'_>) {
    use crate::{ItemAction, JobRequest};

    match &record.spec.request {
        JobRequest::TransferChildren {
            operation,
            parent,
            names,
            destination,
        } => {
            matcher.mark_dir(destination);
            if *operation == quickthorn_api::TransferOperation::Move {
                matcher.mark_dir(parent);
                matcher.mark_child_segments(parent, names);
            }
        }
        JobRequest::Copy { destination, .. }
        | JobRequest::Unpack { destination, .. }
        | JobRequest::SplitFile {
            destination_dir: destination,
            ..
        } => matcher.mark_dir(destination),
        JobRequest::Move {
            sources,
            destination,
        } => {
            matcher.mark_dir(destination);
            for source in sources {
                matcher.mark_entry(source);
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::CopyTo { target: dest, .. }
        | JobRequest::Pack {
            destination: dest, ..
        }
        | JobRequest::CombineFiles {
            destination: dest, ..
        } => matcher.mark_entry(dest),
        JobRequest::MoveTo {
            source: from,
            target: to,
        }
        | JobRequest::Rename { from, to } => {
            matcher.mark_entry(from);
            matcher.mark_entry(to);
        }
        JobRequest::DeleteChildren { parent, names, .. }
        | JobRequest::TrashChildren { parent, names } => {
            matcher.mark_dir(parent);
            matcher.mark_child_segments(parent, names);
        }
        JobRequest::Delete { targets, .. }
        | JobRequest::Trash { targets }
        | JobRequest::ChangeAttributes { targets, .. } => {
            for path in targets {
                matcher.mark_entry(path);
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::TrashRestore { destination, .. } => {
            if let crate::TrashRestoreDestination::Folder(dir) = destination {
                matcher.mark_dir(dir);
            }
        }
        JobRequest::ElevatedRetry(_) => {
            matcher.mark_all();
            return;
        }
        JobRequest::TrashPurge { .. } | JobRequest::TestArchive { .. } => {}
        JobRequest::TransferPairs { op, pairs } => {
            for (from, to) in pairs {
                matcher.mark_entry(to);
                if *op == quickthorn_api::TransferOperation::Move {
                    matcher.mark_entry(from);
                }
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::CreateLinks { pairs, .. } => {
            for (_, to) in pairs {
                matcher.mark_entry(to);
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::MultiRename { pairs } => {
            for (from, to) in pairs {
                matcher.mark_entry(from);
                matcher.mark_entry(to);
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::Mkdir { path }
        | JobRequest::CreateFile { path }
        | JobRequest::PublishLocalFile { target: path, .. } => matcher.mark_entry(path),
        JobRequest::MkdirAll { path, levels } => {
            let segs = path.segments();
            let count = (*levels as usize).clamp(1, segs.len().max(1));
            let start = segs.len().saturating_sub(count);
            for idx in start..segs.len() {
                matcher.mark_entry_segments(&segs[..=idx]);
                if matcher.is_done() {
                    return;
                }
            }
        }
        JobRequest::Undo { .. } | JobRequest::Redo { .. } => {
            if !engine_redo::for_each_reverse_job_path(record, |path| matcher.mark_entry(path)) {
                matcher.mark_all();
                return;
            }
        }
    }

    if matcher.is_done() {
        return;
    }

    for item in &record.items {
        if matches!(
            item.action(),
            ItemAction::TrashPurge | ItemAction::TestArchive | ItemAction::SkipEncryptedArchive
        ) {
            continue;
        }
        matcher.mark_entry(item.target());
        if item.action() == ItemAction::MoveEntry {
            if let Some(source) = item.source() {
                matcher.mark_entry(source);
            }
        }
        if matcher.is_done() {
            return;
        }
    }
}

fn match_record_folder_targets(record: &JobRecord, matcher: &mut TargetMatcher<'_>) {
    if matches!(
        record.spec.request,
        crate::JobRequest::Undo { .. }
            | crate::JobRequest::Redo { .. }
            | crate::JobRequest::Trash { .. }
            | crate::JobRequest::TrashChildren { .. }
            | crate::JobRequest::TrashRestore { .. }
    ) {
        // These plans identify the affected paths without their entry kind.
        match_record_targets(record, matcher);
        return;
    }
    for item in &record.items {
        if !(item.action().makes_directory() || item.is_directory_step()) {
            continue;
        }
        matcher.mark_entry(item.target());
        if item.action() == crate::ItemAction::MoveEntry {
            if let Some(source) = item.source() {
                matcher.mark_entry(source);
            }
        }
        if matcher.is_done() {
            return;
        }
    }
}

/// Semantic undo facts captured from items that actually mutated storage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobUndoFacts {
    effects: Vec<crate::UndoEffect>,
    unavailable_reasons: Vec<String>,
    managed_relocation: Option<crate::ManagedRelocation>,
    preserved_targets: Vec<crate::PreservedTargetGuard>,
}

/// Bounded, user-facing identity of the operation in the global undo slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineUndoDescriptor {
    source_job_id: JobId,
    origin: UndoOrigin,
    submission_sequence: u64,
}

impl EngineUndoDescriptor {
    pub fn source_job_id(self) -> JobId {
        self.source_job_id
    }

    pub fn origin(self) -> UndoOrigin {
        self.origin
    }

    pub fn submission_sequence(self) -> u64 {
        self.submission_sequence
    }
}

/// Current engine-owned global undo state: the top of the undo stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineUndoStatus {
    Empty,
    Busy,
    Ready(EngineUndoDescriptor),
    Unavailable(UndoUnavailable),
}

/// One undo stack entry, as [`Engine::undo_stack_summary`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineUndoEntry {
    /// A receipt undo can reverse once it reaches the top.
    Ready(EngineUndoDescriptor),
    /// A barrier undo stops at, with its reason.
    Unavailable(UndoUnavailable),
}

impl JobUndoFacts {
    pub fn effects(&self) -> &[crate::UndoEffect] {
        &self.effects
    }

    pub fn unavailable_reasons(&self) -> &[String] {
        &self.unavailable_reasons
    }
}

type ReviewedItem = Arc<
    dyn Fn(&crate::ItemContext<'_>, &PlanItem, JobId, Option<[u8; 16]>) -> Executed + Send + Sync,
>;

struct ReviewedPlan {
    items: Vec<PlanItem>,
    run: ReviewedItem,
    submission: ReviewedSubmission,
}

fn require_independent_relocations(items: &[PlanItem]) -> Result<()> {
    let invalid = || OpsError::InvalidRequest {
        message: "Reviewed relocation sources and destinations must be separate folders.".into(),
    };
    let mut paths = Vec::new();
    for item in items {
        if item.action() != crate::ItemAction::MoveEntry || !item.is_directory_step() {
            return Err(invalid());
        }
        paths.push(item.source().ok_or_else(invalid)?);
        paths.push(item.target());
    }
    paths.sort_unstable_by(|a, b| {
        a.segments()
            .iter()
            .map(quickthorn_vfs::VfsName::as_os_str)
            .cmp(b.segments().iter().map(quickthorn_vfs::VfsName::as_os_str))
    });
    if paths.is_empty()
        || paths
            .windows(2)
            .any(|pair| pair[1].segments().starts_with(pair[0].segments()))
    {
        return Err(invalid());
    }
    Ok(())
}

struct JobRecord {
    elevation: Option<crate::ElevationAudit>,
    archive_test: Option<crate::archive_test::ArchiveTestCheckpoint>,
    archive_passwords: archive_password::ArchiveDecisions,
    read_only: read_only::State,
    pack_password: Option<Arc<quickthorn_vfs::ArchivePassword>>,
    reviewed: Option<ReviewedItem>,
    /// This finished job already fed a stack (or never will again): arming
    /// happens once per job, so an evicted or spent entry cannot come back.
    /// Lives and is pruned with the job record; see [`arm_terminal_job`].
    undo_armed: bool,
    pending_failures: BTreeMap<FailureIdentity, PendingFailure>,
    pending_scan_paths: Vec<VPath>,
    needs_scan: bool,
    spec: Arc<JobSpec>,
    /// Reverse links derived from the `retry_of` values of held jobs.
    retry_ids: BTreeSet<JobId>,
    items: Vec<PlanItem>,
    /// Index of the next item to attempt: the lowest one not yet complete.
    cursor: usize,
    /// Items above [`Self::cursor`] already recorded complete — a batch that
    /// finished them out of order ahead of a lower item that did not. They
    /// are never executed again: [`skip_finished_ahead`] steps the cursor
    /// over them at the one point `run_job` chooses its next item, and
    /// [`nth_pending_file`] leaves them out of the pending view. Seeded from
    /// the journal by [`JobRecord::recovered`]; empty for every other job.
    finished_ahead: BTreeSet<usize>,
    /// Recreated parent directories observed during a trash-restore job (deduplicated, bounded).
    recreated_parents: Vec<String>,
    /// Items that were in flight when this job was recovered — started and
    /// never recorded finished before the process died, so each may already
    /// have published (F18). Its copy is told so, and recognises its own
    /// output instead of treating it as a collision. An index leaves the set
    /// when its item settles. Seeded by [`Engine::open`]; empty for every
    /// other job.
    recovered_in_flight: BTreeSet<usize>,
    /// Set once a batched `MoveEntry` observes cross-device expansion so the
    /// remainder of this job runs moves serially instead of halting batches.
    disable_move_batching: bool,
    /// Lazily populated O(1) index of destination publications for cross-volume
    /// move removal pairing (avoids O(N^2) reverse scans of `undo_facts.effects`
    /// and `items`).
    cross_volume_dest_index: Option<CrossVolumeDestIndex>,
    /// Lazily populated O(N) dependency sets for `MultiRename` jobs (avoids
    /// O(N^2) backward/forward scans in `serial_step` and `internal_move_stage`).
    multi_rename_deps: Option<MultiRenameDeps>,
    recovered_verified_copies: BTreeMap<usize, crate::journal::VerifiedCopy>,
    recovered_move_sources: Option<HashMap<quickthorn_vfs::VPath, quickthorn_vfs::MutationProof>>,
    state: JobState,
    control: Control,
    progress: Progress,
    failures: Vec<JobFailure>,
    /// Recovered failures for which the journal did not save a row.
    unlisted_failures: u64,
    failure_details: FailureDetails,
    /// The plan index of each failure an item recorded, for the trailing
    /// entries of [`Self::failures`] that items recorded — everything before
    /// them (scan errors, failures recovered from the journal) sorts first.
    /// Item failures are kept in item order by it, so a batch whose items
    /// fail out of order lists them as the serial run does.
    failure_items: Vec<usize>,
    skipped: u64,
    /// The last acknowledged failure count, persisted by the journal.
    /// The version is the same count reported by [`FailureWindow::total`].
    acknowledged_issue_version: Option<u64>,
    parked_on: Option<crate::ParkedConflict>,
    /// The plan index of the item [`Self::parked_on`] describes. In a batch
    /// that is not necessarily the cursor: a lower item may have been left
    /// unfinished by a pause while this one parked.
    parked_index: Option<usize>,
    /// A decision about one item — the one the job parked on, by plan index —
    /// that applies to that item only, then clears. `run_job` runs that item
    /// alone before anything else, so no other item can receive it.
    once: Option<(usize, ConflictDecision)>,
    /// A supplied destination belongs to this item and runs first under Ask.
    named_once: Option<usize>,
    /// A decision that applies to every remaining collision in this job.
    ///
    /// Scoped to the job on purpose: "apply to all" means all of *this*
    /// operation, not everything the queue does afterwards, and it does not
    /// reach back to items already resolved.
    for_the_rest: Option<ConflictDecision>,
    generation: u64,
    /// When, and in what [`NotifyMark`], [`Shared::touch`] last let a
    /// notification through for this job — the per-job event throttle's only
    /// memory (design D7). `None` until the first touch. Session-scoped and
    /// never journaled. The job is *dirty* whenever `generation` has moved
    /// past the last notified generation; that needs no field of its own,
    /// because the next notification carries the current generation anyway.
    last_notified: Option<(Instant, NotifyMark)>,
    /// True while a worker thread is executing this job, so a resume does not
    /// start a second one.
    running: bool,
    /// Recovered from the journal and not yet armed by ResumeRecovered.
    ///
    /// Without this, the first explicitly resumed sibling that parks would
    /// let [`start_next`] start every other recovered Queued job — defeating
    /// show-and-wait and racing CLI/`ResumeRecovered` loops that arm ids one
    /// at a time while an earlier worker is already running.
    awaiting_resume: bool,
    undo_facts: JobUndoFacts,
    entry_observations: Vec<(quickthorn_vfs::VPath, quickthorn_vfs::ObjectIdentity)>,
    link_results: Vec<(VPath, quickthorn_vfs::LinkKind, Option<String>)>,
    /// The plan index each of `undo_facts.effects` came from, entry for
    /// entry. Effects are kept ordered by it — reverse execution walks them
    /// backwards and relies on a directory's creation preceding everything
    /// created inside it — whatever order a parallel batch settled in.
    undo_effect_items: Vec<usize>,
    /// True when parallel batches appended undo effects out of plan-index
    /// order so `ordered_undo_effects` sorts them stably once on read.
    undo_effects_unsorted: bool,
    /// Present only for an engine-created undo job.
    reverse_items: Option<Vec<ReversePlanItem>>,
    /// This job's cached queue-ordering classification, as of the last call
    /// to [`Shared::note_order`]. Compared against a freshly computed value
    /// on every observable mutation so [`Shared::order_generation`] bumps
    /// exactly when membership or priority group changes — never on a bare
    /// progress update.
    order_group: ActiveGroup,
    // Live waiting order only. Unranked submissions follow the reordered set.
    queue_rank: usize,
    /// The order this job became terminal, relative to every other job this
    /// engine has ever finished. `None` until it settles. History sorts by
    /// this, newest first, which is why it is a fact recorded once rather
    /// than derived from `id` (submission order and finish order need not
    /// agree once more than one job can be in flight, or after recovery).
    terminal_sequence: Option<u64>,
    /// Lower-cased History filter paths; built once the job is terminal.
    history_search: Option<HistorySearch>,
    /// The wall-clock moment this job settled, stamped once by
    /// [`Shared::note_order`] in the same branch that stamps
    /// [`Self::terminal_sequence`] — `None` until it settles, exactly like
    /// that field, and for the identical recovery reason: a job recovered
    /// from a journal written before this field existed (or one forced
    /// terminal by recovery itself, e.g. an inexact reopen) has no real
    /// finish moment to report, and [`JobRecord::recovered`] leaves this
    /// `None` rather than inventing one from the recovery time or the
    /// best-effort `terminal_sequence` recovery stamps instead. A displayable
    /// timestamp, so [`crate::Clock::wall_now`] — not [`crate::Clock::now`],
    /// which is deliberately not tied to any epoch — is the source.
    finish_time: Option<SystemTime>,
    /// True while a worker is inside `execute_pack_members` for this job's
    /// current batch — reading is done, the archive encode-and-publish is
    /// in flight. The only runtime writer is `run_job`, which sets it just
    /// before that call and clears it right after, whatever the outcome.
    /// Read by [`Phase`]; never affects [`JobState`] or queue ordering.
    finalizing: bool,
    /// The item a worker is executing right now, if any. Set once by symbol
    /// (`item.target()`) when `run_job` takes an item, updated in place by
    /// the same sink closure that folds bytes into `progress.bytes_done`, and
    /// cleared when the job settles. Recovered and reverse (undo) jobs never
    /// populate this — task 2.8's scope, not this one's; see `JobRecord::recovered`.
    current_item: Option<CurrentItem>,
    /// The plan index [`Self::current_item`] describes, when it describes one.
    current_index: Option<usize>,
    /// Items of a parallel batch still running that [`Self::current_item`]
    /// does not name, in the order they started, each with its own live
    /// track. `current_item` is always the most recently started item in
    /// flight; when it settles while others still run, the latest of these
    /// takes its place — never a settled item. Empty outside a batch step.
    other_in_flight: Vec<(usize, CurrentItem)>,
    /// How many plan items are file-shaped (`!action.makes_directory()`,
    /// excluding a cross-device move's guarded delete half) — the
    /// denominator [`FileOutcomes::pending`] is computed against. Grows when
    /// `Executed::Expanded` splices new items in, exactly like
    /// `progress.items_total` does for the item-count aggregate.
    files_total: u64,
    filter_counts: Option<crate::FilterCounts>,
    source_folders_kept: u64,
    verified_files: u64,
    verify_failed_files: u64,
    last_successful_copy: Option<usize>,
    /// How many paths the request named, for a job compaction retired: its
    /// kept request names only the first ([`crate::journal::RetiredTotals`]).
    source_count: Option<u64>,
    files_succeeded: u64,
    files_skipped: u64,
    files_failed: u64,
    /// How many file-shaped items sit before [`Self::cursor`] or in
    /// [`Self::finished_ahead`] — the settled/pending boundary
    /// [`Engine::file_outcomes`] pages against.
    /// Equals `files_succeeded + files_skipped + files_failed` for a job that
    /// has run entirely in this process; a recovered job seeds this from the
    /// plan/cursor truth (`count_file_items(&items[..cursor])`) even though
    /// its outcome *detail* was not journaled per file, so the boundary stays
    /// correct without borrowing the (here, honestly zero) live counters.
    /// Finished-ahead items are counted when they are recorded, never again
    /// when the cursor later steps over them.
    files_settled_total: u64,
    /// Bounded ring of retained completed-file rows, capped at
    /// [`MAX_FILE_OUTCOMES_PER_JOB`], oldest evicted first — the storage
    /// [`Engine::file_outcomes`] serves settled rows from.
    file_outcome_rows: VecDeque<FileOutcomeEntry>,
    /// When a worker first claimed this job to run **in this process** — set
    /// once, by [`mark_execution_started`], at every "claim to run" site
    /// (`start_ready`, `start_job`, `start_next`). `None` for a job recovered
    /// from the journal that has not yet resumed running here: pre-recovery
    /// elapsed time is explicitly unavailable, never a fabricated zero.
    execution_started_at: Option<Instant>,
    /// Frozen elapsed duration captured once when this job reached a terminal
    /// state (or recovered from a format-13 journal), so elapsed time stops
    /// ticking once a job finishes and survives restarts.
    elapsed_at_terminal: Option<Duration>,
    /// Time-spaced job measurements, bounded by count and age.
    samples: VecDeque<TimingSample>,
    measured_bytes: u64,
    measured_files: u64,
    sample_scope: Option<(u64, u64)>,
}

/// Where a job sits for queue-ordering purposes: the five non-terminal
/// priority groups [`QueueView::Active`] orders by, plus `Terminal` for
/// everything [`QueueView::History`] holds instead.
///
/// Separate from [`JobState`]: `Queued` alone does not say whether a job is
/// an ordinary submission or a recovered one still waiting to be armed, and
/// that distinction is exactly what changes its place in Active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveGroup {
    AwaitingDecision,
    /// `Queued` and [`JobRecord::awaiting_resume`].
    RecoveredQueued,
    Running,
    Paused,
    /// `Queued` and not awaiting resume.
    Queued,
    Terminal,
}

/// Classify a job's queue-ordering group from the two fields that decide it.
///
/// A free function, not a method, so every `JobRecord` constructor —
/// including the ones in `reverse_job_record` and `JobRecord::recovered`,
/// which build a record before any [`Shared`] exists to call `note_order`
/// against it — can compute the same answer.
fn active_group(state: JobState, awaiting_resume: bool) -> ActiveGroup {
    match state {
        JobState::AwaitingDecision => ActiveGroup::AwaitingDecision,
        JobState::Queued if awaiting_resume => ActiveGroup::RecoveredQueued,
        JobState::Queued => ActiveGroup::Queued,
        JobState::Running => ActiveGroup::Running,
        JobState::Paused => ActiveGroup::Paused,
        JobState::Completed
        | JobState::CompletedWithErrors
        | JobState::Failed
        | JobState::Cancelled => ActiveGroup::Terminal,
    }
}

/// Active's priority order: lower sorts first. Must agree with
/// [`ActiveGroup`]'s doc order; `Terminal` never appears in an Active window.
fn active_rank(group: ActiveGroup) -> u8 {
    match group {
        ActiveGroup::AwaitingDecision => 0,
        ActiveGroup::RecoveredQueued => 1,
        ActiveGroup::Running => 2,
        ActiveGroup::Paused => 3,
        ActiveGroup::Queued => 4,
        ActiveGroup::Terminal => 5,
    }
}

/// The closed band's featured priority for a non-terminal job: needs
/// attention, then running, then paused/recovered together, then the next
/// queued job.
///
/// Deliberately different from [`active_rank`] — the band wants "paused or
/// recovered" as one tier, where the Active list keeps them as separate
/// groups. `Terminal`'s own arm is never actually read: a terminal
/// candidate's real rank comes from [`unreviewed_issues`] instead (task 2.7
/// resolves the deferral this function's previous docs recorded — a
/// terminal job with unreviewed issues now shares rank 0 with
/// `AwaitingDecision`, both being "needs attention"); the arm exists only so
/// this stays a total function over every [`ActiveGroup`] variant, never a
/// panic, this crate's own rule.
fn featured_rank(group: ActiveGroup) -> u8 {
    match group {
        ActiveGroup::AwaitingDecision => 0,
        ActiveGroup::Running => 1,
        ActiveGroup::Paused | ActiveGroup::RecoveredQueued => 2,
        ActiveGroup::Queued => 3,
        ActiveGroup::Terminal => 4,
    }
}

/// Whether a terminal job has failures beyond the last acknowledged count.
fn unreviewed_issues(record: &JobRecord) -> bool {
    record.state.is_terminal()
        && record.acknowledged_issue_version.unwrap_or(0) < record.failure_count()
}

/// Whether one plan item is file-shaped: not a directory-creation step
/// (`ItemAction::makes_directory`), not a directory-shaped step
/// (`PlanItem::is_directory_step` — a directory `Remove` or a directory
/// `MoveEntry`/`Rename`), and not a cross-device move's guarded delete half
/// (`PlanItem::is_guarded`) — see [`FileOutcomes`]'s docs. The single
/// predicate every counting site uses ([`count_file_items`],
/// [`nth_pending_file`], and `run_job`'s own `count_as_file`), so "a file"
/// cannot mean two different things in two different places. Also the basis
/// [`JobRecord::files_total`] is computed against, at submission, after a
/// deferred scan, after a recovery, and again for each `Executed::Expanded`
/// splice.
pub(crate) fn is_file_item(item: &PlanItem) -> bool {
    !item.action().makes_directory() && !item.is_directory_step() && !item.is_guarded()
}

pub(crate) fn count_file_items(items: &[PlanItem]) -> u64 {
    items.iter().filter(|item| is_file_item(item)).count() as u64
}

/// Single-pass iterator over pending file-shaped items in the existing plan,
/// starting after `skip` pending file items. Yielding a contiguous window takes
/// one pass over `items[cursor..]` instead of `window_len` separate `.nth()` scans.
fn pending_files_from(record: &JobRecord, skip: u64) -> impl Iterator<Item = (usize, &PlanItem)> {
    let cursor = record.cursor;
    record
        .items
        .get(cursor..)
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .filter(move |(offset, item)| {
            !record
                .finished_ahead
                .contains(&cursor.saturating_add(*offset))
                && is_file_item(item)
        })
        .skip(skip as usize)
        .map(move |(offset, item)| (cursor + offset, item))
}

/// Step `record`'s cursor over every item already recorded complete ahead of
/// it (see [`JobRecord::finished_ahead`]), consuming those entries.
///
/// The single point that makes "never execute a completed item again" true:
/// `run_job` calls it immediately before it takes the item at the cursor,
/// whichever checkpoint arm advanced the cursor last. Counters need no
/// update here — a finished-ahead item was counted when it was recorded
/// (`items_done`/`bytes_done` from the journal, `files_settled_total` in
/// [`JobRecord::recovered`]).
fn skip_finished_ahead(record: &mut JobRecord) {
    while record.finished_ahead.remove(&record.cursor) {
        record.cursor = record.cursor.saturating_add(1);
    }
}

/// Keep [`JobRecord::finished_ahead`] naming the same items after the item at
/// `at` is replaced by `added` items (`Executed::Expanded`): every index above
/// `at` moves by `added - 1`, as the plan splice moves the items themselves.
fn shift_finished_ahead(finished_ahead: &mut BTreeSet<usize>, at: usize, added: usize) {
    if finished_ahead.is_empty() {
        return;
    }
    *finished_ahead = std::mem::take(finished_ahead)
        .into_iter()
        .filter(|&index| index != at)
        .map(|index| {
            if index > at {
                index.saturating_sub(1).saturating_add(added)
            } else {
                index
            }
        })
        .collect();
}

/// [`shift_finished_ahead`] for a list of plan indices kept alongside the
/// plan (undo effect tags): every index above `at` moves by `added - 1`.
fn shift_item_indices(indices: &mut [usize], at: usize, added: usize) {
    for index in indices.iter_mut().filter(|index| **index > at) {
        *index = index.saturating_sub(1).saturating_add(added);
    }
}

/// Record that the `count` items starting at `index` are complete. The
/// cursor — the lowest item not complete — advances only when they sit at
/// it, and then steps over everything already finished ahead; items that
/// completed above it, out of order within a parallel batch, wait in
/// [`JobRecord::finished_ahead`] until it catches up.
fn settle_index(record: &mut JobRecord, index: usize, count: usize) {
    for settled in index..index.saturating_add(count) {
        record.recovered_in_flight.remove(&settled);
        record.recovered_verified_copies.remove(&settled);
    }
    if index == record.cursor {
        record.cursor = record.cursor.saturating_add(count);
        skip_finished_ahead(record);
    } else {
        record
            .finished_ahead
            .extend(index..index.saturating_add(count));
    }
}

/// Add item `index`'s undo facts, keeping effects in item-index order: after
/// every effect of an item at or below `index`, before any above it.
fn record_undo_facts(record: &mut JobRecord, index: usize, facts: &JobUndoFacts) {
    if !facts.effects.is_empty() {
        if record
            .undo_effect_items
            .last()
            .is_some_and(|&last| last > index)
        {
            record.undo_effects_unsorted = true;
        }
        record
            .undo_facts
            .effects
            .extend(facts.effects.iter().cloned());
        record
            .undo_effect_items
            .extend(std::iter::repeat_n(index, facts.effects.len()));
    }
    record
        .undo_facts
        .unavailable_reasons
        .extend(facts.unavailable_reasons.iter().cloned());
    record
        .undo_facts
        .preserved_targets
        .extend(facts.preserved_targets.iter().cloned());
}

fn ordered_undo_facts(record: &JobRecord) -> JobUndoFacts {
    let mut facts = record.undo_facts.clone();
    if record.undo_effects_unsorted && facts.effects.len() == record.undo_effect_items.len() {
        let mut order: Vec<usize> = (0..facts.effects.len()).collect();
        order.sort_by_key(|&i| (record.undo_effect_items[i], i));
        let mut sorted = Vec::with_capacity(facts.effects.len());
        let mut raw: Vec<Option<crate::UndoEffect>> = facts.effects.into_iter().map(Some).collect();
        for idx in order {
            if let Some(effect) = raw[idx].take() {
                sorted.push(effect);
            }
        }
        facts.effects = sorted;
    }
    facts
}

/// Name the latest in-flight item without discarding the job's measurements.
/// Pause/conflict claims and changed provider scopes reset the interval.
fn start_in_flight(
    record: &mut JobRecord,
    index: usize,
    item: CurrentItem,
    now: Instant,
    streams_bytes: bool,
) {
    if let (Some(previous), Some(previous_index)) =
        (record.current_item.take(), record.current_index.take())
    {
        record.other_in_flight.push((previous_index, previous));
    }
    record.current_item = Some(item);
    record.current_index = Some(index);
    if streams_bytes && record.samples.is_empty() {
        push_timing_sample(
            &mut record.samples,
            now,
            record.measured_bytes,
            record.measured_files,
        );
    }
}

fn in_flight_entry(record: &JobRecord, index: usize) -> Option<&CurrentItem> {
    if record.current_index == Some(index) {
        return record.current_item.as_ref();
    }
    record
        .other_in_flight
        .iter()
        .find(|(candidate, _)| *candidate == index)
        .map(|(_, item)| item)
}

/// The live track of in-flight item `index`, whether or not it is the one
/// [`JobRecord::current_item`] names.
fn in_flight_entry_mut(record: &mut JobRecord, index: usize) -> Option<&mut CurrentItem> {
    if record.current_index == Some(index) {
        return record.current_item.as_mut();
    }
    record
        .other_in_flight
        .iter_mut()
        .find(|(candidate, _)| *candidate == index)
        .map(|(_, item)| item)
}

/// Retire an item's independent track; a running sibling can take its place.
fn settle_in_flight(record: &mut JobRecord, index: usize, _now: Instant) {
    if record.current_index == Some(index) || record.current_index.is_none() {
        record.current_item = None;
        record.current_index = None;
        if let Some((next_index, next)) = record.other_in_flight.pop() {
            record.current_item = Some(next);
            record.current_index = Some(next_index);
        }
    } else {
        record
            .other_in_flight
            .retain(|(candidate, _)| *candidate != index);
    }
}

/// Nothing is in flight any more: the job settled or stopped.
fn clear_in_flight(record: &mut JobRecord) {
    record.current_item = None;
    record.current_index = None;
    record.other_in_flight.clear();
}

/// Retain one settled file's row, evicting this job's own oldest first once
/// [`MAX_FILE_OUTCOMES_PER_JOB`] is reached. Only ever touches `record` — the
/// caller (`run_job`'s checkpoint block) already holds it mutably borrowed
/// from the jobs map, so this cannot also need `&mut` access to any other
/// job; engine-wide eviction is [`evict_global_outcomes`]'s separate job,
/// called once the per-item checkpoint's own borrow of `record` has ended.
///
/// Counts the file as settled ([`JobRecord::files_settled_total`]). The row is
/// placed by `item_index`: a row settling after rows of later items — a
/// parallel batch finishing out of order — takes the position of the first
/// of them, and they move up one, so once every item has settled the rows
/// read exactly as a serial run leaves them.
fn push_file_outcome_row(
    shared: &Shared,
    record: &mut JobRecord,
    item_index: usize,
    path: String,
    result: FileOutcomeResult,
    transferred: WorkTotal,
    total: WorkTotal,
) {
    if record.file_outcome_rows.len() as u64 >= MAX_FILE_OUTCOMES_PER_JOB {
        record.file_outcome_rows.pop_front();
        shared.total_outcome_rows.fetch_sub(1, Ordering::Relaxed);
    }
    let global_sequence = shared.next_outcome_seq.fetch_add(1, Ordering::Relaxed);
    if record
        .file_outcome_rows
        .back()
        .is_none_or(|last| last.item_index < item_index)
    {
        let file_index = record.files_settled_total;
        record.file_outcome_rows.push_back(FileOutcomeEntry {
            file_index,
            item_index,
            global_sequence,
            path,
            result,
            transferred,
            total,
        });
    } else {
        let at = record
            .file_outcome_rows
            .partition_point(|row| row.item_index < item_index);
        let file_index = record
            .file_outcome_rows
            .get(at)
            .map_or(record.files_settled_total, |row| row.file_index);
        for row in record.file_outcome_rows.range_mut(at..) {
            row.file_index = row.file_index.saturating_add(1);
        }
        record.file_outcome_rows.insert(
            at,
            FileOutcomeEntry {
                file_index,
                item_index,
                global_sequence,
                path,
                result,
                transferred,
                total,
            },
        );
    }
    record.files_settled_total = record.files_settled_total.saturating_add(1);
    shared.total_outcome_rows.fetch_add(1, Ordering::Relaxed);
}

/// Evict rows engine-wide, oldest first, until [`MAX_FILE_OUTCOMES_PER_ENGINE`]
/// is no longer exceeded.
///
/// Each job's own ring keeps rows in plan order (see
/// [`push_file_outcome_row`]), so the front of a job's ring is that job's
/// lowest-indexed surviving row — its oldest too, except within a parallel
/// batch that settled out of order, where it may be a few rows younger.
/// Comparing every job's front therefore finds the engine-wide oldest row,
/// or one settled moments after it, without any structure beyond the maps
/// already in `Shared`. O(job count) per eviction, not per byte or per file:
/// only reached when [`push_file_outcome_row`] has just pushed a row (a
/// per-file event, far coarser than the per-chunk byte-accounting path the
/// hot-path budget actually constrains), and the `while` guard makes the
/// common case — nothing over cap — a single atomic load.
fn evict_global_outcomes(shared: &Shared, jobs: &mut BTreeMap<u64, JobRecord>) {
    while shared.total_outcome_rows.load(Ordering::Relaxed) > MAX_FILE_OUTCOMES_PER_ENGINE {
        let oldest = jobs
            .iter()
            .filter_map(|(id, record)| {
                record
                    .file_outcome_rows
                    .front()
                    .map(|row| (*id, row.global_sequence))
            })
            .min_by_key(|(_, sequence)| *sequence);
        let Some((oldest_id, _)) = oldest else {
            // Nothing retained anywhere (every job's ring is empty) but the
            // counter still claims otherwise. Should not happen; stop rather
            // than spin, since there is nothing left to evict.
            break;
        };
        if let Some(record) = jobs.get_mut(&oldest_id) {
            record.file_outcome_rows.pop_front();
        }
        shared.total_outcome_rows.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Stamp [`JobRecord::execution_started_at`] the first time a worker actually
/// claims this job — call at every "claim to run" site (`start_ready`,
/// `start_job`, `start_next`), right where each already sets `record.running
/// = true; record.state = JobState::Running;`. Idempotent by construction (an
/// `is_none()` guard): a paused-then-resumed or recovered-then-resumed job
/// keeps counting from its first process-local start, which is what
/// "elapsed... including pauses" (`operation-engine` spec) means.
fn mark_execution_started(shared: &Shared, record: &mut JobRecord) {
    record.samples.clear();
    if record.execution_started_at.is_none() {
        record.execution_started_at = Some(shared.clock.now());
    }
}

/// Append one byte/time sample, evicting the oldest first once
/// [`MAX_TIMING_SAMPLES`] is reached or a retained sample falls outside
/// [`TIMING_SAMPLE_WINDOW`] of `at`. Popping before pushing keeps the ring's
/// length at or under [`MAX_TIMING_SAMPLES`]; every `JobRecord` construction
/// site seeds `samples` with `VecDeque::with_capacity(MAX_TIMING_SAMPLES)`,
/// so that capacity is fixed at that size from the very first push, not just
/// once warm-up happens to fill the ring — no growth, no reallocation, no
/// allocation at all on this hot-path (the budget this task's
/// chunk-accounting site must hold to).
fn push_timing_sample(samples: &mut VecDeque<TimingSample>, at: Instant, bytes: u64, files: u64) {
    // Keep enough temporal history even at thousands of updates per second.
    if samples
        .back()
        .is_some_and(|last| at.saturating_duration_since(last.at) < Duration::from_millis(100))
    {
        return;
    }
    if samples.len() >= MAX_TIMING_SAMPLES {
        samples.pop_front();
    }
    samples.push_back(TimingSample { at, bytes, files });
    while let Some(front) = samples.front() {
        if at.saturating_duration_since(front.at) > TIMING_SAMPLE_WINDOW {
            samples.pop_front();
        } else {
            break;
        }
    }
}

/// Rate (bytes/sec, floored) and approximate remaining time from the
/// retained samples, as of `now`. Both `None` when there are not yet two
/// samples spanning [`MIN_RATE_SAMPLE_SPAN`], or when the newest sample is
/// older than [`RATE_FRESHNESS`] relative to `now` — a stalled provider
/// expires its own estimate on the next read, without anything having to
/// notice and emit an event. `eta` is additionally `None` whenever `total` is
/// [`WorkTotal::Unknown`]: no ETA without a denominator.
fn rate_and_eta(
    samples: &VecDeque<TimingSample>,
    now: Instant,
    bytes_done: u64,
    total: WorkTotal,
) -> (Option<u64>, Option<Duration>) {
    let (Some(first), Some(last)) = (samples.front(), samples.back()) else {
        return (None, None);
    };
    if now.saturating_duration_since(last.at) > RATE_FRESHNESS {
        return (None, None);
    }
    if samples.len() < 2 {
        return (None, None);
    }
    let span = last.at.saturating_duration_since(first.at);
    if span < MIN_RATE_SAMPLE_SPAN {
        return (None, None);
    }
    let byte_delta = last.bytes.saturating_sub(first.bytes);
    let rate = byte_delta as f64 / span.as_secs_f64();
    if rate <= 0.0 {
        // No measured throughput yet — showing `0 B/s` would read as a
        // measurement; this is indistinguishable from "nothing to report".
        return (None, None);
    }
    let rate_bytes_per_sec = rate as u64;
    let eta = match total {
        WorkTotal::Known(total_bytes) => {
            let remaining = total_bytes.saturating_sub(bytes_done);
            Duration::try_from_secs_f64(remaining as f64 / rate).ok()
        }
        WorkTotal::Unknown => None,
    };
    (Some(rate_bytes_per_sec), eta)
}

/// The full [`Timing`] snapshot for one job, as of `shared.clock.now()`. A
/// pure read: no lock beyond the one the caller already holds, no event, no
/// mutation (`operation-engine` spec: "a read may compute freshness from the
/// clock, but must not emit an event").
fn timing_snapshot(shared: &Shared, record: &JobRecord, phase: Phase, total: WorkTotal) -> Timing {
    let now = shared.clock.now();
    let elapsed = if record.state.is_terminal() {
        match record.elapsed_at_terminal {
            Some(frozen) => ElapsedTime::Known(frozen),
            None => match record.execution_started_at {
                Some(started) => ElapsedTime::Known(now.saturating_duration_since(started)),
                None => ElapsedTime::Unavailable,
            },
        }
    } else {
        match record.execution_started_at {
            Some(started) => ElapsedTime::Known(now.saturating_duration_since(started)),
            None => ElapsedTime::Unavailable,
        }
    };
    let eta_total = if record.skipped > 0 && record.progress.bytes_skipped.is_none() {
        WorkTotal::Unknown
    } else {
        total
    };
    let (rate_bytes_per_sec, mut eta) = if phase == Phase::Transferring {
        rate_and_eta(
            &record.samples,
            now,
            record
                .progress
                .bytes_done
                .saturating_add(record.progress.bytes_skipped.unwrap_or(0)),
            eta_total,
        )
    } else {
        (None, None)
    };
    let rate_files_per_sec = if phase == Phase::Transferring {
        record
            .samples
            .front()
            .zip(record.samples.back())
            .and_then(|(first, last)| {
                let span = last.at.saturating_duration_since(first.at);
                (span >= MIN_RATE_SAMPLE_SPAN
                    && now.saturating_duration_since(last.at) <= RATE_FRESHNESS
                    && last.files > first.files)
                    .then(|| ((last.files - first.files) as f64 / span.as_secs_f64()) as u64)
            })
    } else {
        None
    };
    if eta.is_none()
        && rate_files_per_sec.is_some()
        && record.progress.bytes_total == 0
        && !record.needs_scan
    {
        if let Some((first, last)) = record.samples.front().zip(record.samples.back()) {
            let rate = last.files.saturating_sub(first.files) as f64
                / last.at.saturating_duration_since(first.at).as_secs_f64();
            eta = Duration::try_from_secs_f64(
                record
                    .files_total
                    .saturating_sub(record.files_settled_total) as f64
                    / rate,
            )
            .ok();
        }
    }
    Timing {
        elapsed,
        rate_bytes_per_sec,
        rate_files_per_sec,
        eta,
    }
}

/// Read time only, never stored: a bounded reference to the provider-owned
/// recovery attempt `record`'s execution is genuinely blocked on right now,
/// or `None`.
///
/// Gated on `phase == Phase::Transferring` first — a `Phase` agrees with
/// [`JobState`] by construction (settled ⇒ `Phase::Settled`), so a terminal
/// or not-yet-running job can never reach the provider check at all
/// (`operation-engine` spec: "Terminal job stays terminal"). Re-parses
/// [`CurrentItem::path`] back into a [`quickthorn_vfs::VPath`] rather than
/// threading a second, parallel path field through every `current_item`
/// assignment/clear site in `run_job` — the display form already round-trips
/// (both come from the same [`quickthorn_vfs::VPath::display`]), and a path that
/// fails to parse (never expected in practice) simply reports no waiting
/// rather than panicking.
///
/// This is a PROXY, not a literal "is this exact op suspended" check:
/// `VfsProvider::recovery_attempt` is keyed by mount, not by path — for
/// [`quickthorn_vfs::SftpProvider`] it ignores its `path` argument entirely and
/// reports the mount's one shared retry, if any, for every path under it.
/// `waiting_ref` therefore links any `Transferring` job whose current
/// item's source or destination routes to a provider that reports a retry,
/// not specifically a job proven to be blocked on that retry. For SFTP this
/// proxy holds exactly: `SftpConnection::run_retry_loop` drops the shared
/// session before it does anything else (see its own doc comment), so every
/// op on that mount really is stuck for the retry's whole duration. A
/// future provider whose retry does NOT imply "every op on this mount is
/// blocked" would need a narrower check here, not just a new match arm.
///
/// Checks [`CurrentItem::source`] before [`CurrentItem::path`] (KF10,
/// `workspace-network-recovery` group-4 review, round 2): every chunk of a
/// copy reads before it writes, so a source that is itself mid-retry is the
/// side actually blocking a fresh chunk. [`CurrentItem::path`] is *always*
/// the destination (`PlanItem::target`), which is why checking it alone
/// worked for every upload (SFTP destination) but never for a download
/// (SFTP source, local destination) — the destination's local provider
/// never has a retry to report. A job whose source and destination are
/// *both* genuinely retrying at once (a cross-mount SFTP→SFTP copy with
/// both connections down) reports the source's attempt — one truthful ref,
/// chosen by the same read-before-write reasoning, not a claim that the
/// other side isn't also stuck.
fn waiting_ref(
    provider: &Arc<dyn VfsProvider + Send + Sync>,
    record: &JobRecord,
    phase: Phase,
) -> Option<quickthorn_vfs::ProviderRecoveryRef> {
    if phase != Phase::Transferring {
        return None;
    }
    let current = record.current_item.as_ref()?;
    if let Some(source) = current.source.as_deref() {
        if let Ok(source) = quickthorn_vfs::VPath::parse(source) {
            if let Some(attempt) = provider.recovery_attempt(&source) {
                return Some(attempt);
            }
        }
    }
    let path = quickthorn_vfs::VPath::parse(&current.path).ok()?;
    provider.recovery_attempt(&path)
}

/// Classify a request once for both observation and History. The caller
/// decides how to represent each path, including captured children.
fn request_route<'a, P: Default>(
    request: &'a JobRequest,
    render: impl Fn(HistoryPath<'a>) -> P,
    render_text: impl Fn(String) -> P,
) -> RouteSummary<P> {
    let display = |path: &'a VPath, child| {
        render(HistoryPath {
            segments: path.segments(),
            child,
        })
    };
    let source_summary = |paths: &'a [VPath]| SourceSummary {
        count: paths.len() as u64,
        representative: paths
            .first()
            .map(|path| display(path, None))
            .unwrap_or_default(),
    };
    match request {
        JobRequest::TransferChildren {
            parent,
            names,
            destination,
            ..
        } => RouteSummary::Transfer {
            sources: SourceSummary {
                count: names.len() as u64,
                representative: display(parent, names.first()),
            },
            destination: display(destination, None),
        },
        JobRequest::Copy {
            sources,
            destination,
        }
        | JobRequest::Move {
            sources,
            destination,
        }
        | JobRequest::Pack {
            sources,
            destination,
        }
        | JobRequest::Unpack {
            sources,
            destination,
            ..
        } => RouteSummary::Transfer {
            sources: source_summary(sources),
            destination: display(destination, None),
        },
        JobRequest::CopyTo { source, target } | JobRequest::MoveTo { source, target } => {
            RouteSummary::Transfer {
                sources: source_summary(std::slice::from_ref(source)),
                destination: display(target, None),
            }
        }
        JobRequest::CreateLinks { pairs, .. } | JobRequest::TransferPairs { pairs, .. } => {
            let (representative, destination) = pairs
                .first()
                .map(|(source, target)| {
                    let segments = target
                        .segments()
                        .split_last()
                        .map_or(&[][..], |(_, parent)| parent);
                    (
                        display(source, None),
                        render(HistoryPath {
                            segments,
                            child: None,
                        }),
                    )
                })
                .unwrap_or_default();
            RouteSummary::Transfer {
                sources: SourceSummary {
                    count: pairs.len() as u64,
                    representative,
                },
                destination,
            }
        }
        JobRequest::SplitFile {
            source,
            destination_dir,
            ..
        } => RouteSummary::Transfer {
            sources: source_summary(std::slice::from_ref(source)),
            destination: display(destination_dir, None),
        },
        JobRequest::CombineFiles {
            source,
            destination,
            ..
        } => {
            let sources = match source {
                crate::CombineSource::Starter(starter) => {
                    source_summary(std::slice::from_ref(starter))
                }
                crate::CombineSource::Parts(parts) => source_summary(parts),
            };
            RouteSummary::Transfer {
                sources,
                destination: display(destination, None),
            }
        }
        JobRequest::Rename { from, to } => RouteSummary::Rename {
            from: display(from, None),
            to: display(to, None),
        },
        JobRequest::MultiRename { pairs } => {
            let count = pairs.len() as u64;
            let (representative, representative_to) = pairs
                .first()
                .map(|(from, to)| (display(from, None), display(to, None)))
                .unwrap_or_default();
            RouteSummary::MultiRename {
                pairs: SourceSummary {
                    count,
                    representative,
                },
                representative_to,
            }
        }
        JobRequest::DeleteChildren { parent, names, .. }
        | JobRequest::TrashChildren { parent, names } => RouteSummary::Remove {
            targets: SourceSummary {
                count: names.len() as u64,
                representative: display(parent, names.first()),
            },
        },
        JobRequest::Delete { targets, .. } => RouteSummary::Remove {
            targets: source_summary(targets),
        },
        JobRequest::Trash { targets } => RouteSummary::Remove {
            targets: source_summary(targets),
        },
        JobRequest::TrashRestore { items, destination } => {
            let representative = items
                .first()
                .map(|item| {
                    render_text(
                        item.proof
                            .display_original_path()
                            .unwrap_or_else(|| item.proof.display_name()),
                    )
                })
                .unwrap_or_default();
            let destination_label = match destination {
                crate::TrashRestoreDestination::Folder(dir) => display(dir, None),
                crate::TrashRestoreDestination::OriginalPath => render_text(
                    items
                        .first()
                        .and_then(|item| item.proof.display_original_path())
                        .unwrap_or_else(|| "Original location".to_owned()),
                ),
            };
            RouteSummary::Transfer {
                sources: SourceSummary {
                    count: items.len() as u64,
                    representative,
                },
                destination: destination_label,
            }
        }
        JobRequest::ElevatedRetry(request) => RouteSummary::Modify {
            targets: SourceSummary {
                count: request.indices.len() as u64,
                representative: Default::default(),
            },
        },
        JobRequest::TrashPurge { items } => {
            let representative = items
                .first()
                .map(|item| {
                    render_text(
                        item.proof
                            .display_original_path()
                            .unwrap_or_else(|| item.proof.display_name()),
                    )
                })
                .unwrap_or_default();
            RouteSummary::Remove {
                targets: SourceSummary {
                    count: items.len() as u64,
                    representative,
                },
            }
        }
        JobRequest::ChangeAttributes { targets, .. }
        | JobRequest::TestArchive { sources: targets } => RouteSummary::Modify {
            targets: source_summary(targets),
        },
        JobRequest::Mkdir { path }
        | JobRequest::MkdirAll { path, .. }
        | JobRequest::CreateFile { path } => RouteSummary::Create {
            path: display(path, None),
        },
        JobRequest::PublishLocalFile { target, .. } => RouteSummary::Modify {
            targets: source_summary(std::slice::from_ref(target)),
        },
        JobRequest::Undo { source_job_id } => RouteSummary::Undo {
            source_job: *source_job_id,
        },
        JobRequest::Redo { source_job_id, .. } => RouteSummary::Redo {
            source_job: *source_job_id,
        },
    }
}

fn route_summary(request: &JobRequest) -> RouteSummary {
    request_route(
        request,
        |path| {
            HistoryPath {
                child: None,
                ..path
            }
            .display()
        },
        |text| text,
    )
}

#[derive(Clone, Copy)]
struct HistoryPath<'a> {
    segments: &'a [VfsName],
    child: Option<&'a VfsName>,
}

impl HistoryPath<'_> {
    fn write_path(self, out: &mut String, write_segment: impl Fn(&mut String, &str)) {
        if self.segments.is_empty() && self.child.is_none() {
            out.push('/');
        }
        for segment in self.segments.iter().chain(self.child) {
            out.push('/');
            write_segment(out, &segment.as_os_str().to_string_lossy());
        }
    }

    fn display(self) -> String {
        let mut path = String::new();
        self.write_path(&mut path, String::push_str);
        path
    }

    fn to_vpath(self) -> VPath {
        VPath::from_segments(self.segments.iter().chain(self.child).cloned().collect())
    }

    /// Append the path lower-cased the way History path filters compare it.
    fn write_lowercase(self, out: &mut String) {
        self.write_path(out, |out, segment| {
            // ASCII lower-cases in place; per-char Unicode tables are much slower.
            if segment.is_ascii() {
                let start = out.len();
                out.push_str(segment);
                out[start..].make_ascii_lowercase();
            } else {
                out.extend(segment.chars().flat_map(char::to_lowercase));
            }
        });
    }
}

fn history_source(
    summary: SourceSummary<Option<HistoryPath<'_>>>,
) -> Option<(HistoryPath<'_>, u64)> {
    if summary.count == 0 {
        return None;
    }
    summary.representative.map(|path| (path, summary.count))
}

fn history_paths(
    request: &JobRequest,
) -> (Option<(HistoryPath<'_>, u64)>, Option<HistoryPath<'_>>) {
    let route = request_route(request, Some, |_| None);
    match route {
        RouteSummary::Transfer {
            sources,
            destination,
        } => (history_source(sources), destination),
        RouteSummary::Rename { from, to } => (from.map(|path| (path, 1)), to),
        RouteSummary::MultiRename {
            pairs,
            representative_to,
        } => (history_source(pairs), representative_to),
        RouteSummary::Remove { targets } | RouteSummary::Modify { targets } => {
            (history_source(targets), None)
        }
        RouteSummary::Create { path } => (path.map(|path| (path, 1)), None),
        RouteSummary::Undo { .. } | RouteSummary::Redo { .. } => (None, None),
    }
}

/// Where `request` put its first source (see [`RevealPaths::destination`]).
fn first_destination(request: &JobRequest) -> Option<VPath> {
    let child = |folder: &VPath, name: Option<&VfsName>| {
        let mut path = folder.clone();
        path.push(name?.clone());
        Some(path)
    };
    match request {
        JobRequest::TransferChildren {
            names, destination, ..
        } => child(destination, names.first()),
        JobRequest::Copy {
            sources,
            destination,
        }
        | JobRequest::Move {
            sources,
            destination,
        } => child(
            destination,
            sources.first().and_then(|source| source.segments().last()),
        ),
        JobRequest::SplitFile {
            source,
            destination_dir,
            ..
        } => first_split_part(source, destination_dir),
        JobRequest::CopyTo { target, .. } | JobRequest::MoveTo { target, .. } => {
            Some(target.clone())
        }
        JobRequest::TransferPairs { pairs, .. }
        | JobRequest::CreateLinks { pairs, .. }
        | JobRequest::MultiRename { pairs } => pairs.first().map(|(_, target)| target.clone()),
        JobRequest::Rename { to, .. } => Some(to.clone()),
        JobRequest::Pack { destination, .. }
        | JobRequest::Unpack { destination, .. }
        | JobRequest::CombineFiles { destination, .. } => Some(destination.clone()),
        JobRequest::Mkdir { path }
        | JobRequest::MkdirAll { path, .. }
        | JobRequest::CreateFile { path }
        | JobRequest::PublishLocalFile { target: path, .. } => Some(path.clone()),
        JobRequest::ChangeAttributes { targets, .. } => targets.first().cloned(),
        JobRequest::TrashRestore {
            destination: crate::TrashRestoreDestination::Folder(dir),
            ..
        } => Some(dir.clone()),
        JobRequest::Delete { .. }
        | JobRequest::DeleteChildren { .. }
        | JobRequest::Trash { .. }
        | JobRequest::TrashChildren { .. }
        | JobRequest::TrashRestore {
            destination: crate::TrashRestoreDestination::OriginalPath,
            ..
        }
        | JobRequest::TrashPurge { .. }
        | JobRequest::ElevatedRetry(_)
        | JobRequest::TestArchive { .. }
        | JobRequest::Undo { .. }
        | JobRequest::Redo { .. } => None,
    }
}

/// The first part file a split writes.
fn first_split_part(source: &VPath, destination_dir: &VPath) -> Option<VPath> {
    let name = source.segments().last()?.display();
    Some(crate::split_combine::child_named(
        destination_dir,
        &crate::split_combine::format_part_name(&name, 1),
    ))
}

#[cfg(test)]
thread_local! {
    /// History search texts built on this thread; see `history_search_tests`.
    static HISTORY_SEARCH_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The paths a History path filter searches: the first source, the
/// destination and the recorded failed items (at most
/// [`FAILED_ITEMS_RECORDED_MAX`]).
fn for_each_history_search_path(record: &JobRecord, mut each: impl FnMut(HistoryPath<'_>)) {
    let (source, destination) = history_paths(&record.spec.request);
    let failed = record
        .failures
        .iter()
        .take(FAILED_ITEMS_RECORDED_MAX)
        .flat_map(|failure| failure.source.iter().chain(failure.target.iter()))
        .map(|path| HistoryPath {
            segments: path.segments(),
            child: None,
        });
    source
        .map(|(path, _)| path)
        .into_iter()
        .chain(destination)
        .chain(failed)
        .for_each(&mut each);
}

/// Separates the paths in [`HistorySearch::text`].
const HISTORY_SEARCH_SEPARATOR: char = '\0';

/// A finished job's History filter paths, lower-cased once. Built when the
/// job becomes terminal or is recovered, so a filter over a large History
/// compares bytes instead of rebuilding every path per query.
#[derive(Debug)]
struct HistorySearch {
    /// `failures.len()` when built; a record whose failures grew since is
    /// searched afresh rather than through stale text.
    failures: usize,
    /// Every path, lower-cased, separated by [`HISTORY_SEARCH_SEPARATOR`].
    /// A needle without that character cannot match across two paths, so
    /// one scan gives the same answer as matching each path on its own.
    text: Box<str>,
}

impl HistorySearch {
    fn build(record: &JobRecord) -> Self {
        #[cfg(test)]
        HISTORY_SEARCH_BUILDS.with(|builds| builds.set(builds.get() + 1));
        let mut text = String::new();
        for_each_history_search_path(record, |path| {
            if !text.is_empty() {
                text.push(HISTORY_SEARCH_SEPARATOR);
            }
            path.write_lowercase(&mut text);
        });
        Self {
            failures: record.failures.len(),
            text: text.into_boxed_str(),
        }
    }

    fn is_current(&self, record: &JobRecord) -> bool {
        self.failures == record.failures.len()
    }

    /// `text.contains(needle)` for a needle without the separator. Compares
    /// bytes directly: the text is short, and `str::contains` sets up a
    /// searcher per call, which cost more than the comparison across a
    /// 100,000-job History. A byte match of valid UTF-8 in valid UTF-8
    /// starts and ends on character boundaries, so it is the same answer.
    fn matches(&self, needle: &str) -> bool {
        let needle = needle.as_bytes();
        let Some(&first) = needle.first() else {
            return true;
        };
        self.text
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.first() == Some(&first) && window == needle)
    }
}

/// Keep a terminal record's [`HistorySearch`] current. Called wherever a job
/// becomes terminal or is recovered, and on every later touch.
fn refresh_history_search(record: &mut JobRecord) {
    if record.order_group == ActiveGroup::Terminal
        && !record
            .history_search
            .as_ref()
            .is_some_and(|search| search.is_current(record))
    {
        record.history_search = Some(HistorySearch::build(record));
    }
}

/// `needle` is already lower-cased. Reads the text built at settlement; only
/// a record changed behind [`refresh_history_search`]'s back is built here.
/// A needle holding the separator (no real file name does) is matched path
/// by path, so it still matches only within one path.
fn history_path_matches(record: &JobRecord, needle: &str) -> bool {
    if needle.contains(HISTORY_SEARCH_SEPARATOR) {
        let mut found = false;
        let mut path_text = String::new();
        for_each_history_search_path(record, |path| {
            path_text.clear();
            path.write_lowercase(&mut path_text);
            found |= path_text.contains(needle);
        });
        return found;
    }
    match &record.history_search {
        Some(search) if search.is_current(record) => search.matches(needle),
        _ => HistorySearch::build(record).matches(needle),
    }
}

/// Compact 32-byte terminal-job entry stored contiguously in [`HistoryIndex`],
/// sorted newest-terminal-first so `QueueView::History` queries avoid walking
/// 100k heavyweight `JobRecord`s or sorting at query time.
struct HistoryIndexEntry {
    terminal_seq: u64,
    id: u64,
    text_start: u32,
    text_len: u32,
    status: Option<StatusGroup>,
    kind: OpKind,
}

#[derive(Default)]
struct HistoryIndex {
    entries: Vec<HistoryIndexEntry>,
    text_arena: Vec<u8>,
    counts: HistoryCounts,
    all_have_search_text: bool,
}

impl HistoryIndex {
    fn rebuild(&mut self, jobs: &BTreeMap<u64, JobRecord>) {
        self.entries.clear();
        self.text_arena.clear();
        self.counts = HistoryCounts::default();
        self.all_have_search_text = true;
        for (&id, record) in jobs {
            if record.order_group != ActiveGroup::Terminal {
                continue;
            }
            let Some(search) = record
                .history_search
                .as_ref()
                .filter(|s| s.is_current(record))
            else {
                self.all_have_search_text = false;
                self.entries.clear();
                self.text_arena.clear();
                return;
            };
            let bytes = search.text.as_bytes();
            let Ok(text_start) = u32::try_from(self.text_arena.len()) else {
                self.all_have_search_text = false;
                self.entries.clear();
                self.text_arena.clear();
                return;
            };
            let Ok(text_len) = u32::try_from(bytes.len()) else {
                self.all_have_search_text = false;
                self.entries.clear();
                self.text_arena.clear();
                return;
            };
            self.text_arena.extend_from_slice(bytes);
            let group = StatusGroup::for_job(record.state, record.failure_count());
            match group {
                Some(StatusGroup::Problems) => self.counts.problems += 1,
                Some(StatusGroup::Completed) => self.counts.completed += 1,
                Some(StatusGroup::Cancelled) => self.counts.cancelled += 1,
                None => {}
            }
            self.entries.push(HistoryIndexEntry {
                terminal_seq: record.terminal_sequence.unwrap_or(0),
                id,
                text_start,
                text_len,
                status: group,
                kind: op_kind(&record.spec.request),
            });
        }
        // Sort newest-terminal-first once so every subsequent query scans in
        // final display order with zero sorting and zero heap allocation.
        self.entries.sort_unstable_by(|a, b| {
            b.terminal_seq
                .cmp(&a.terminal_seq)
                .then_with(|| b.id.cmp(&a.id))
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn query(
        &self,
        jobs: &BTreeMap<u64, JobRecord>,
        offset: u64,
        len: u32,
        status: Option<StatusGroup>,
        kinds: &[OpKind],
        needle: Option<&str>,
        order_generation: u64,
    ) -> QueueWindow {
        let cap = len as usize;
        let mut page_ids: Vec<u64> = Vec::with_capacity(cap.min(256));

        // Unfiltered or status-only fast path: O(1) counts + O(offset + len) early-exit scan.
        if needle.is_none() && kinds.is_empty() {
            let total = match status {
                None => self.entries.len() as u64,
                Some(StatusGroup::Problems) => self.counts.problems,
                Some(StatusGroup::Completed) => self.counts.completed,
                Some(StatusGroup::Cancelled) => self.counts.cancelled,
            };
            if cap > 0 && offset < total {
                let mut seen = 0u64;
                for entry in &self.entries {
                    if status.is_some() && entry.status != status {
                        continue;
                    }
                    if seen >= offset {
                        page_ids.push(entry.id);
                        if page_ids.len() >= cap {
                            break;
                        }
                    }
                    seen += 1;
                }
            }
            let page_jobs = page_ids
                .into_iter()
                .filter_map(|id| jobs.get(&id).map(|record| record.summary(JobId::new(id))))
                .collect();
            return QueueWindow {
                jobs: page_jobs,
                total,
                order_generation,
                counts: Some(self.counts),
            };
        }

        // Filtered scan over contiguous 32-byte entries + contiguous UTF-8 text arena.
        let needle_bytes = needle.map(str::as_bytes);
        let mut counts = HistoryCounts::default();
        let mut total = 0u64;
        for entry in &self.entries {
            if !kinds.is_empty() && !kinds.contains(&entry.kind) {
                continue;
            }
            if let Some(nb) = needle_bytes {
                let start = entry.text_start as usize;
                let end = start.saturating_add(entry.text_len as usize);
                let hay = self.text_arena.get(start..end).unwrap_or(&[]);
                if !bytes_contains(hay, nb) {
                    continue;
                }
            }
            match entry.status {
                Some(StatusGroup::Problems) => counts.problems += 1,
                Some(StatusGroup::Completed) => counts.completed += 1,
                Some(StatusGroup::Cancelled) => counts.cancelled += 1,
                None => {}
            }
            if status.is_some() && entry.status != status {
                continue;
            }
            if total >= offset && page_ids.len() < cap {
                page_ids.push(entry.id);
            }
            total += 1;
        }
        let page_jobs = page_ids
            .into_iter()
            .filter_map(|id| jobs.get(&id).map(|record| record.summary(JobId::new(id))))
            .collect();
        QueueWindow {
            jobs: page_jobs,
            total,
            order_generation,
            counts: Some(counts),
        }
    }
}

#[inline]
fn bytes_contains(hay: &[u8], needle: &[u8]) -> bool {
    let nlen = needle.len();
    if nlen == 0 {
        return true;
    }
    if hay.len() < nlen {
        return false;
    }
    let first = needle[0];
    let last = needle[nlen - 1];
    let last_offset = nlen - 1;
    let limit = hay.len() - last_offset;
    let mut i = 0usize;
    while i < limit {
        if hay[i] == first && hay[i + last_offset] == last && &hay[i..i + nlen] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// `route` with its path count replaced by `count`, when known — a retired
/// job's kept request names only its first path.
fn with_source_count(mut route: RouteSummary, count: Option<u64>) -> RouteSummary {
    if let Some(count) = count {
        match &mut route {
            RouteSummary::Transfer { sources, .. } => sources.count = count,
            RouteSummary::MultiRename { pairs, .. } => pairs.count = count,
            RouteSummary::Remove { targets } | RouteSummary::Modify { targets } => {
                targets.count = count;
            }
            RouteSummary::Rename { .. }
            | RouteSummary::Create { .. }
            | RouteSummary::Undo { .. }
            | RouteSummary::Redo { .. } => {}
        }
    }
    route
}

/// Bytes for the requests that stream bytes; items for everything else. See
/// [`WorkUnit`]'s docs for why the "everything else" list is structural, not
/// an oversight.
fn work_unit(request: &JobRequest) -> WorkUnit {
    match request {
        JobRequest::TransferChildren { .. }
        | JobRequest::Copy { .. }
        | JobRequest::Move { .. }
        | JobRequest::CopyTo { .. }
        | JobRequest::MoveTo { .. }
        | JobRequest::TransferPairs { .. }
        | JobRequest::Pack { .. }
        | JobRequest::Unpack { .. }
        | JobRequest::TestArchive { .. }
        | JobRequest::SplitFile { .. }
        | JobRequest::PublishLocalFile { .. }
        | JobRequest::CombineFiles { .. } => WorkUnit::Bytes,
        JobRequest::Delete { .. }
        | JobRequest::DeleteChildren { .. }
        | JobRequest::Trash { .. }
        | JobRequest::TrashChildren { .. }
        | JobRequest::TrashRestore { .. }
        | JobRequest::TrashPurge { .. }
        | JobRequest::ElevatedRetry(_)
        | JobRequest::Rename { .. }
        | JobRequest::MultiRename { .. }
        | JobRequest::Mkdir { .. }
        | JobRequest::MkdirAll { .. }
        | JobRequest::CreateLinks { .. }
        | JobRequest::CreateFile { .. }
        | JobRequest::ChangeAttributes { .. }
        | JobRequest::Undo { .. }
        | JobRequest::Redo { .. } => WorkUnit::Items,
    }
}

/// [`work_unit`], except that a planned job with no bytes to count at all — a
/// move of empty files — counts items: a byte total of zero has no progress
/// to show, and the band drew it as an endless indeterminate "0 B of 0 B".
fn record_unit(record: &JobRecord) -> WorkUnit {
    match work_unit(&record.spec.request) {
        WorkUnit::Bytes
            if !record.needs_scan
                && !matches!(record.spec.request, JobRequest::TestArchive { .. })
                && record.progress.bytes_total == 0
                && record.progress.items_total > 0 =>
        {
            WorkUnit::Items
        }
        unit => unit,
    }
}

/// The job's total in its own unit, or `Unknown` while a deferred plan has
/// not been scanned yet. `needs_scan` is the same flag `prepare_deferred_plan`
/// clears once `plan::scan` returns — the moment the total stops being a
/// guess and becomes a measured fact, including a truthful zero.
fn work_total(record: &JobRecord) -> WorkTotal {
    if record.needs_scan {
        return WorkTotal::Unknown;
    }
    if matches!(record.spec.request, JobRequest::TestArchive { .. }) {
        return if record.state.is_terminal() {
            WorkTotal::Known(record.progress.bytes_done)
        } else {
            WorkTotal::Unknown
        };
    }
    WorkTotal::Known(match record_unit(record) {
        WorkUnit::Bytes => record.progress.bytes_total,
        WorkUnit::Items => record.progress.items_total,
    })
}

/// This job's current phase. Terminal state wins outright; otherwise a
/// worker actually finalizing (mid `execute_pack_members`) or actually
/// transferring (running, plan already scanned) is reported as such, and
/// everything else — queued, parked, paused, or running a not-yet-scanned
/// deferred plan — is Preparing.
fn phase(record: &JobRecord) -> Phase {
    if record.state.is_terminal() {
        Phase::Settled
    } else if record
        .elevation
        .as_ref()
        .is_some_and(|a| a.consent.is_none())
    {
        Phase::AwaitingApproval
    } else if record.state == JobState::Running && record.finalizing {
        Phase::Finalizing
    } else if record.state == JobState::Running && !record.needs_scan {
        Phase::Transferring
    } else {
        Phase::Preparing
    }
}

impl JobRecord {
    /// The state a recovered job resumes in. A job whose paths could not be
    /// written down faithfully is not resumed: acting on a *nearly* right
    /// path is worse than not acting.
    fn recovered_state(job: &crate::journal::RecoveredJob) -> JobState {
        if job.state.is_terminal() {
            job.state
        } else if job.exact {
            if job.archive_passwords.question.is_some()
                || job.read_only_state.parked.is_some()
                || (!job.pending_failures.values().any(|f| f.retry_requested)
                    && (job.parked.is_some()
                        || job.pending_failures.values().any(|f| !f.retry_requested)))
            {
                JobState::AwaitingDecision
            } else {
                JobState::Queued
            }
        } else {
            JobState::Failed
        }
    }

    /// An answered question lets the job run again.
    fn requeue(&mut self, shared: &Shared) {
        self.state = JobState::Queued;
        self.awaiting_resume = false;
        shared.note_order(self);
    }

    /// Rebuild a record from what the journal remembered.
    fn recovered(mut job: crate::journal::RecoveredJob) -> Self {
        let audit = if let JobRequest::ElevatedRetry(request) = &job.request {
            let mut audit = request.audit();
            for step in &job.elevation {
                audit.record(step);
            }
            if !job.state.is_terminal() {
                job.state = JobState::Failed;
                if audit.consent.is_none() {
                    audit.consent = Some(quickthorn_platform::elevation::Consent::LaunchFailed {
                        reason: "Interrupted before approval was recorded.".into(),
                    });
                }
            }
            job.items_done = audit
                .outcomes
                .iter()
                .filter(|o| **o != quickthorn_platform::elevation::Outcome::Unknown)
                .count() as u64;
            Some(audit)
        } else {
            None
        };
        if job.deferred_scan && job.pending_failures.is_empty() {
            job.items.clear();
            job.finished_beyond_cursor.clear();
        }
        let items_total = if let Some(audit) = &audit {
            audit.indices.len() as u64
        } else if job.reverse_items.is_empty() {
            job.items.len() as u64
        } else {
            job.reverse_items.len() as u64
        };
        let bytes_total = job
            .items
            .iter()
            .fold(0u64, |sum, item| sum.saturating_add(item.bytes()));
        let files_total = count_file_items(&job.items);
        // The settled/pending boundary `Engine::file_outcomes` pages against.
        // Derived from plan/cursor truth rather than seeded from
        // `files_succeeded` (which stays honestly zero below): the cursor
        // already reflects real pre-crash progress even though the per-file
        // succeeded/skipped/failed split was never journaled.
        // Items a batch finished out of order above the cursor settled too,
        // and are counted here once: the cursor steps over them later
        // without counting (`skip_finished_ahead`).
        let files_settled_total = count_file_items(&job.items[..job.cursor.min(job.items.len())])
            .saturating_add(
                job.finished_beyond_cursor
                    .iter()
                    .filter_map(|&index| job.items.get(index))
                    .filter(|item| is_file_item(item))
                    .count() as u64,
            );
        // A retired job's plan is gone; its summary says what it counted.
        let (items_total, bytes_total, files_total, files_settled_total) = match job.retired {
            Some(totals) => (
                totals.items_total,
                totals.bytes_total,
                totals.files_total,
                totals.files_settled,
            ),
            None => (items_total, bytes_total, files_total, files_settled_total),
        };
        let state = Self::recovered_state(&job);
        // Typed verify failures survive in the transfer history; failed-item
        // records keep only their reason text. Typed trash failure kinds
        // survive in `job.trash_failures` keyed by failure ordinal.
        let mut typed: Vec<VfsError> = job
            .transfer_history
            .failures
            .into_iter()
            .map(|(_, error)| error.into_error())
            .collect();
        // A crash can leave a FailedItems record without the terminal
        // checkpoint it belongs to. An active job still replays its counters.
        let (failures, failure_count, failure_details) =
            match job.failed_items.filter(|_| job.state.is_terminal()) {
                Some((items, total)) => (
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(ordinal, item)| {
                            let evidence = item.evidence.clone();
                            let (source, target, message) = item.into_parts();
                            let shown = target.as_ref().map(VPath::display);
                            let error = typed
                                .iter()
                                .position(|error| {
                                    verify_failure_path(error).is_some()
                                        && verify_failure_path(error) == shown.as_deref()
                                })
                                .map_or(VfsError::Other { message }, |at| typed.remove(at));
                            JobFailure {
                                evidence,
                                source,
                                target,
                                error,
                                trash_failure: job.trash_failures.get(&(ordinal as u64)).copied(),
                            }
                        })
                        .collect::<Vec<_>>(),
                    total,
                    FailureDetails::Recorded,
                ),
                // Journals without failed-item records (written before
                // format 12) or non-terminal jobs still list their typed verify
                // and trash failures.
                None => {
                    let mut list: Vec<JobFailure> = typed
                        .into_iter()
                        .map(|error| JobFailure {
                            evidence: None,
                            source: None,
                            target: verify_failure_path(&error)
                                .and_then(|path| VPath::parse(path).ok()),
                            error,
                            trash_failure: None,
                        })
                        .collect();
                    if list.is_empty() && !job.trash_failures.is_empty() {
                        for ordinal in 0..job.failures {
                            list.push(JobFailure {
                                evidence: None,
                                source: None,
                                target: None,
                                error: VfsError::Other {
                                    message: "recorded before the restart".to_owned(),
                                },
                                trash_failure: job.trash_failures.get(&ordinal).copied(),
                            });
                        }
                    }
                    (
                        list,
                        job.failures,
                        if job.state.is_terminal() && job.failures > 0 {
                            FailureDetails::Unavailable
                        } else {
                            FailureDetails::Recorded
                        },
                    )
                }
            };
        let unlisted_failures = failure_count.saturating_sub(failures.len() as u64);
        let (files_succeeded, files_skipped, files_failed) = match (
            job.state.is_terminal(),
            job.files_succeeded,
            job.files_skipped,
            job.files_failed,
        ) {
            (true, Some(succeeded), Some(skipped), Some(failed))
                if succeeded.saturating_add(skipped).saturating_add(failed)
                    == files_settled_total =>
            {
                (succeeded, skipped, failed)
            }
            _ => (0, 0, 0),
        };
        let elapsed_at_terminal = if job.state.is_terminal() {
            job.elapsed_ms.map(Duration::from_millis)
        } else {
            None
        };
        Self {
            elevation: audit,
            archive_test: job.archive_test,
            archive_passwords: job.archive_passwords,
            read_only: job.read_only_state,
            pack_password: None,
            reviewed: None,
            // A job already finished in the journal was armed before the
            // restart, or never will be: only open's reviewed rename re-arms.
            undo_armed: job.state.is_terminal(),
            pending_failures: job.pending_failures.clone(),
            pending_scan_paths: job.pending_scan_paths,
            needs_scan: job.deferred_scan,
            spec: Arc::new(JobSpec {
                request: job.request,
                conflict_policy: job.conflict,
                error_policy: job.error,
                retry_of: job.retry_of,
                transfer_options: job.transfer_options,
                pack_encryption: job.pack_encryption,
                pack_no_compression: job.pack_no_compression,
                read_only_policy: job.read_only,
            }),
            retry_ids: BTreeSet::new(),
            filter_counts: job.filter_counts,
            source_folders_kept: job.transfer_history.kept_folders,
            verified_files: job.transfer_history.verified,
            verify_failed_files: job.transfer_history.verify_failed,
            last_successful_copy: job.last_successful_copy,
            items: job.items,
            cursor: job.cursor,
            finished_ahead: job.finished_beyond_cursor,
            recreated_parents: job.recreated_parents,
            recovered_in_flight: BTreeSet::new(),
            disable_move_batching: false,
            cross_volume_dest_index: None,
            multi_rename_deps: None,
            recovered_verified_copies: job.verified_copies,
            recovered_move_sources: Some(job.verified_move_sources),
            state,
            control: Control::default(),
            progress: Progress {
                items_done: job.items_done,
                items_total,
                bytes_done: job.bytes_done,
                bytes_total,
                bytes_skipped: job.bytes_skipped,
            },
            failures,
            unlisted_failures,
            failure_details,
            skipped: job.skipped,
            // Restore durable acknowledgement from format-10 journals (clamped
            // to the failure count so a corrupt record cannot silence future
            // ones); legacy journals recover `None`.
            acknowledged_issue_version: job
                .acknowledged_issue_version
                .map(|version| version.min(failure_count)),
            failure_items: Vec::new(),
            parked_on: if job.pending_failures.is_empty() {
                job.parked.as_ref().map(|(_, question)| question.clone())
            } else {
                None
            },
            parked_index: job.parked.as_ref().map(|(index, _)| *index),
            once: job.once,
            named_once: job.named_once,
            for_the_rest: job.for_the_rest,
            generation: 1,
            last_notified: None,
            running: false,
            // Non-terminal recoveries wait for an explicit resume command.
            awaiting_resume: !state.is_terminal() && state != JobState::AwaitingDecision,
            // Each recovered effect keeps its item index, so an item run after
            // recovery — one a batch left unfinished below items it finished
            // out of order — merges into item order (`record_undo_facts`).
            undo_effect_items: job.undo_effect_items,
            undo_effects_unsorted: false,
            entry_observations: Vec::new(),
            link_results: Vec::new(),
            undo_facts: JobUndoFacts {
                effects: job.undo_effects,
                unavailable_reasons: job.undo_unavailable_reasons,
                managed_relocation: None,
                preserved_targets: Vec::new(),
            },
            reverse_items: (!job.reverse_items.is_empty()).then_some(job.reverse_items),
            order_group: active_group(state, !state.is_terminal()),
            queue_rank: usize::MAX,
            // Recovered terminal jobs have no recorded finish order — the old
            // journal did not keep one (design.md's migration risk section is
            // explicit that this is not reconstructed). The caller stamps a
            // best-effort sequence, in submission order, right after this
            // returns; a fresh submission always starts `None` and gets its
            // real one from `Shared::note_order`.
            terminal_sequence: None,
            history_search: None,
            // Restore the journaled settlement time when present; legacy
            // journals without one honestly keep `None` ("Time unavailable").
            finish_time: job.finish_time,
            // A crash cannot leave a job mid-finalize durably — that window
            // exists only inside one live worker call and is never journaled.
            finalizing: false,
            // No worker is executing, so there is no current item to name.
            current_item: None,
            current_index: None,
            other_in_flight: Vec::new(),
            // The durable journal keeps aggregate skipped/failure *counts*,
            // not which of them were files versus directory steps — recovery
            // cannot honestly split *that* apart, so the outcome fields below
            // stay at their default (all-zero) rather than presenting a
            // partly-reconstructed, partly-guessed split. Reconstructing that
            // split from journal/request facts is task 2.8's scope, not this
            // one's.
            //
            // The denominator is a different question: `job.items` (cleared
            // above only when `deferred_scan` — an honestly-unknown plan, not
            // a zero-file one) is a structural fact of the recovered plan,
            // free of guessing, exactly like `bytes_total` two lines above.
            // Leaving it 0 while a resumed job increments `files_succeeded`
            // against it is the bug this field exists to prevent: `pending`
            // saturating-subs to 0 while real files are still unresolved,
            // which the capability spec forbids outright.
            files_total,
            source_count: job.retired.map(|totals| totals.source_count),
            files_succeeded,
            files_skipped,
            files_failed,
            files_settled_total,
            // Per-file rows are loaded on demand from the journal's outcome
            // sidecar when queried, keeping startup memory flat.
            file_outcome_rows: VecDeque::new(),
            // No worker has claimed this job in this process yet — see this
            // field's own docs on `JobRecord`.
            execution_started_at: None,
            elapsed_at_terminal,
            samples: VecDeque::with_capacity(MAX_TIMING_SAMPLES),
            measured_bytes: 0,
            measured_files: 0,
            sample_scope: None,
        }
    }

    fn failure_count(&self) -> u64 {
        if let Some(audit) = &self.elevation {
            return if self.state.is_terminal() || audit.ended.is_some() {
                audit.failure_count()
            } else {
                0
            };
        }
        self.unlisted_failures
            .saturating_add(self.failures.len() as u64)
    }

    /// The answers the question a parked job waits on allows.
    fn parked_decisions(&self) -> Option<ParkedDecisions> {
        if self.state != JobState::AwaitingDecision {
            None
        } else if let Some(question) = &self.archive_passwords.question {
            Some(ParkedDecisions::ArchivePassword(question.dto()))
        } else if let Some(question) = &self.read_only.parked {
            Some(ParkedDecisions::ReadOnly(question.dto()))
        } else if let Some(failure) = self.pending_failures.values().find(|f| !f.retry_requested) {
            Some(ParkedDecisions::Failure(failure_decisions(
                failure,
                &self.items,
            )))
        } else {
            collision_item(self)
                .ok()
                .map(|(index, _)| ParkedDecisions::Collision(conflict_decisions(self, index)))
        }
    }

    fn summary(&self, id: JobId) -> JobSummary {
        let (source, destination) = history_paths(&self.spec.request);
        JobSummary {
            id,
            retry_of: self.spec.retry_of,
            retried_as: self.retry_ids.last().copied(),
            verb: self.spec.request.verb(),
            kind: op_kind(&self.spec.request),
            source: source.map(|(path, count)| PathDisplay {
                path: path.display(),
                count: self.source_count.unwrap_or(count),
            }),
            destination: destination.map(HistoryPath::display),
            retry: retry_availability(self),
            state: self.state,
            progress: self.progress,
            transfer_options: self.spec.transfer_options.clone(),
            filter_counts: self.filter_counts,
            filter_matched_nothing: self.filter_counts.is_some()
                && self.items.is_empty()
                && self.failure_count() == 0
                && self.pending_failures.is_empty(),
            source_folders_kept: self.source_folders_kept,
            verified_files: self.verified_files,
            verify_failed_files: self.verify_failed_files,
            generation: self.generation,
            failure_count: self.failure_count(),
            skipped: self.skipped,
            parked_on: self.parked_on.clone(),
            decisions: self.parked_decisions(),
            parked_failure: (self.state == JobState::AwaitingDecision
                && self.archive_passwords.question.is_none())
            .then(|| {
                self.pending_failures
                    .values()
                    .find(|f| !f.retry_requested)
                    .map(|failure| failure.queried(&self.items))
            })
            .flatten(),
            pending_failure_count: self.pending_failures.len() as u64,
            awaiting_resume: self.awaiting_resume,
            finish_time: self.finish_time,
            recreated_parents: self.recreated_parents.clone(),
        }
    }

    /// A terminal state can be visible while the worker is still arming Undo.
    fn terminal_finalized(&self) -> bool {
        self.state.is_terminal() && !self.running
    }

    /// The terminal state this job's outcome deserves.
    fn settle(&self) -> JobState {
        if let Some(audit) = &self.elevation {
            if audit
                .outcomes
                .iter()
                .any(|o| *o != quickthorn_platform::elevation::Outcome::Done)
            {
                return JobState::CompletedWithErrors;
            }
        }
        if self.failure_count() == 0 && self.skipped == 0 {
            JobState::Completed
        } else {
            JobState::CompletedWithErrors
        }
    }
}

fn retry_availability(record: &JobRecord) -> RetryAvailability {
    match RetryPlan::new(record) {
        Ok((_, covered)) => RetryAvailability::Available {
            covered,
            total: record.failure_count(),
        },
        Err(reason) => RetryAvailability::Unavailable { reason },
    }
}

enum RetryKind<'a> {
    Links(quickthorn_vfs::LinkKind, bool),
    Transfer(TransferOperation),
    Delete {
        recursive: bool,
    },
    Trash,
    Attributes {
        recursive: bool,
        attributes: &'a quickthorn_vfs::SetAttributesRequest,
    },
    MultiRename(&'a [(VPath, VPath)]),
    Single {
        source: Option<&'a VPath>,
        target: &'a VPath,
    },
}

/// What a retry submits: a request rebuilt from History alone, or the
/// multi-rename steps that still need to know where each file is now.
enum Rebuilt {
    Request(JobRequest),
    Renames(Vec<RenameStep>),
}

/// One original multi-rename pair to finish: where its file was left, its
/// final name, and whether a recorded failure names it.
struct RenameStep {
    start: VPath,
    to: VPath,
    covered: bool,
}

/// The original pairs the recorded failures name, by index, each with where
/// its failure left the file. Matched by path equality against the request:
/// a failed park or direct rename has the pair's `from` as source, a failed
/// final move has its `to` as target and the temp it read as source, and a
/// scan error names `from`. Temp names are never parsed.
fn rename_failures<'a>(
    pairs: &'a [(VPath, VPath)],
    failures: &'a [JobFailure],
) -> BTreeMap<usize, &'a VPath> {
    let froms: std::collections::HashMap<&VPath, usize> = pairs
        .iter()
        .enumerate()
        .map(|(index, (from, _))| (from, index))
        .collect();
    let tos: std::collections::HashMap<&VPath, usize> = pairs
        .iter()
        .enumerate()
        .map(|(index, (_, to))| (to, index))
        .collect();
    let mut named = BTreeMap::new();
    for failure in failures.iter().take(FAILED_ITEMS_RECORDED_MAX) {
        let found = match (&failure.source, &failure.target) {
            (Some(source), target) => froms
                .get(source)
                .or_else(|| tos.get(target.as_ref()?))
                .map(|&index| (index, source)),
            (None, Some(target)) => froms.get(target).map(|&index| (index, target)),
            (None, None) => None,
        };
        if let Some((index, start)) = found {
            named.entry(index).or_insert(start);
        }
    }
    named
}

/// Every original pair a retry must finish, in request order. Besides the
/// pairs a failure names, a cycle (some `to` is another pair's `from`) parks
/// every file before any reaches its new name, and once a step fails no
/// parked file moves on — so a pair no failure names may still sit at its
/// temp. Such a pair is included from that temp and not counted as covered.
fn rename_steps(pairs: &[(VPath, VPath)], failures: &[JobFailure]) -> Vec<RenameStep> {
    let named = rename_failures(pairs, failures);
    let froms: std::collections::HashSet<&VPath> = pairs.iter().map(|(from, _)| from).collect();
    let cycle = pairs
        .iter()
        .any(|(from, to)| from != to && froms.contains(to));
    let temps = if cycle {
        crate::plan::multi_rename_temps(pairs)
    } else {
        Vec::new()
    };
    pairs
        .iter()
        .enumerate()
        .filter_map(|(index, (from, to))| {
            let (start, covered) = match named.get(&index) {
                Some(&start) => (start.clone(), true),
                None if from != to => (temps.get(index)?.clone()?, false),
                None => return None,
            };
            Some(RenameStep {
                start,
                to: to.clone(),
                covered,
            })
        })
        .collect()
}

/// One selection drives the History count, dry run and actual submission.
/// Counting borrows the recorded paths, so reading History allocates no request.
/// A multi-rename is the exception: History counts the pairs its failures name,
/// and the dry run and submission drop those whose file is gone
/// ([`Engine::renames_left`]), so the History count is an upper bound there.
struct RetryPlan<'a> {
    record: &'a JobRecord,
    kind: RetryKind<'a>,
}

impl<'a> RetryPlan<'a> {
    fn new(record: &'a JobRecord) -> std::result::Result<(Self, u64), RetryRefusal> {
        if !record.state.is_terminal() {
            return Err(RetryRefusal::NotFinished);
        }
        if record.failure_details == FailureDetails::Unavailable {
            return Err(RetryRefusal::DetailsUnavailable);
        }
        let kind = match &record.spec.request {
            JobRequest::Copy { .. } | JobRequest::CopyTo { .. } => {
                RetryKind::Transfer(TransferOperation::Copy)
            }
            JobRequest::Move { .. } | JobRequest::MoveTo { .. } => {
                RetryKind::Transfer(TransferOperation::Move)
            }
            JobRequest::TransferChildren { operation, .. }
            | JobRequest::TransferPairs { op: operation, .. } => RetryKind::Transfer(*operation),
            JobRequest::Delete { recursive, .. } | JobRequest::DeleteChildren { recursive, .. } => {
                RetryKind::Delete {
                    recursive: *recursive,
                }
            }
            JobRequest::Trash { .. } | JobRequest::TrashChildren { .. } => RetryKind::Trash,
            JobRequest::ChangeAttributes {
                recursive,
                attributes,
                ..
            } => RetryKind::Attributes {
                recursive: *recursive,
                attributes,
            },
            JobRequest::MultiRename { pairs } => RetryKind::MultiRename(pairs),
            JobRequest::Rename { from, to } => RetryKind::Single {
                source: Some(from),
                target: to,
            },
            JobRequest::Mkdir { path }
            | JobRequest::MkdirAll { path, .. }
            | JobRequest::CreateFile { path } => RetryKind::Single {
                source: None,
                target: path,
            },
            JobRequest::CreateLinks { kind, relative, .. } => RetryKind::Links(*kind, *relative),
            JobRequest::Pack { .. }
            | JobRequest::PublishLocalFile { .. }
            | JobRequest::Unpack { .. }
            | JobRequest::TestArchive { .. }
            | JobRequest::SplitFile { .. }
            | JobRequest::CombineFiles { .. }
            | JobRequest::TrashRestore { .. }
            | JobRequest::TrashPurge { .. }
            | JobRequest::ElevatedRetry(_)
            | JobRequest::Undo { .. }
            | JobRequest::Redo { .. } => return Err(RetryRefusal::Unsupported),
        };
        let plan = Self { record, kind };
        let covered = match plan.kind {
            RetryKind::MultiRename(pairs) => rename_failures(pairs, &record.failures).len(),
            _ => plan.items().count(),
        } as u64;
        if covered == 0 {
            return Err(RetryRefusal::NothingToRetry);
        }
        Ok((plan, covered))
    }

    fn items(&self) -> impl Iterator<Item = (Option<&VPath>, &VPath)> {
        let limit = if matches!(self.kind, RetryKind::Single { .. }) {
            1
        } else {
            FAILED_ITEMS_RECORDED_MAX
        };
        self.record
            .failures
            .iter()
            .take(FAILED_ITEMS_RECORDED_MAX)
            .filter_map(|item| {
                let target = item.target.as_ref()?;
                match self.kind {
                    RetryKind::Transfer(_) | RetryKind::Links(..) => {
                        Some((Some(item.source.as_ref()?), target))
                    }
                    // Rebuilt from the original pairs by `rename_steps`.
                    RetryKind::MultiRename(_) => None,
                    RetryKind::Single { source, target } => Some((source, target)),
                    _ => Some((None, target)),
                }
            })
            .take(limit)
    }

    fn rebuild(&self) -> Rebuilt {
        let targets = || self.items().map(|(_, target)| target.clone()).collect();
        let pairs = || {
            self.items()
                .filter_map(|(source, target)| Some((source?.clone(), target.clone())))
                .collect()
        };
        Rebuilt::Request(match self.kind {
            RetryKind::Links(kind, relative) => JobRequest::CreateLinks {
                pairs: pairs(),
                kind,
                relative,
            },
            RetryKind::Transfer(op) => JobRequest::TransferPairs { op, pairs: pairs() },
            RetryKind::Delete { recursive } => JobRequest::Delete {
                targets: targets(),
                recursive,
            },
            RetryKind::Trash => JobRequest::Trash { targets: targets() },
            RetryKind::Attributes {
                recursive,
                attributes,
            } => JobRequest::ChangeAttributes {
                targets: targets(),
                recursive,
                attributes: *attributes,
            },
            RetryKind::MultiRename(pairs) => {
                return Rebuilt::Renames(rename_steps(pairs, &self.record.failures))
            }
            RetryKind::Single { .. } => self.record.spec.request.clone(),
        })
    }
}

fn update_retry_link(
    jobs: &mut BTreeMap<u64, JobRecord>,
    original: JobId,
    retry: JobId,
    added: bool,
) -> Option<JobEvent> {
    let record = jobs.get_mut(&original.get())?;
    let previous = record.retry_ids.last().copied();
    if added {
        record.retry_ids.insert(retry);
    } else {
        record.retry_ids.remove(&retry);
    }
    if record.retry_ids.last().copied() == previous {
        return None;
    }
    record.generation = record.generation.saturating_add(1);
    Some(JobEvent {
        job: original,
        generation: record.generation,
    })
}

#[cfg(feature = "test-support")]
struct TerminalFinalizationGate {
    reached: std::sync::mpsc::Sender<JobId>,
    release: std::sync::mpsc::Receiver<()>,
}

/// Number of finished jobs removed, or that a dry run would remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionOutcome {
    pub removed: u64,
}

struct HistoryRemoval {
    removed: u64,
    last_event: Option<JobEvent>,
    original_events: Vec<JobEvent>,
}

#[path = "engine_elevation.rs"]
mod elevated;

struct Shared {
    #[cfg(feature = "test-support")]
    deny_next_copy: std::sync::atomic::AtomicBool,
    elevation: Mutex<Arc<dyn quickthorn_platform::elevation::ElevationPort>>,
    elevation_enabled: std::sync::atomic::AtomicBool,
    archive_mounts: Mutex<Option<quickthorn_vfs::MountedProvider>>,
    archive_password_source: Mutex<Option<Arc<dyn quickthorn_vfs::ArchivePasswordSource>>>,
    provider: Arc<dyn VfsProvider + Send + Sync>,
    provider_identity: Option<ProviderIdentity>,
    /// Whether the provider minted an identity when this engine was opened.
    ///
    /// Such providers can change the storage namespace behind a shared
    /// facade (for example, a mutable mount table), so every undo-sensitive
    /// path must keep comparing the live token with the configured one.
    require_live_provider_identity: bool,
    /// Platform trash port for [`crate::ItemAction::Trash`] items.
    trash: Arc<dyn Trash>,
    jobs: Mutex<BTreeMap<u64, JobRecord>>,
    /// Signalled whenever any job changes state, so [`Engine::wait`] does not
    /// have to poll.
    changed: Condvar,
    next_id: AtomicU64,
    sink: Box<dyn Fn(JobEvent) + Send + Sync>,
    max_concurrent: usize,
    /// The durable record, if this queue has one.
    ///
    /// Behind its own mutex rather than inside the jobs lock: an fsync takes
    /// milliseconds, and holding the queue lock across one would make every
    /// query wait on a disk.
    journal: Mutex<Option<Journal>>,
    outcome_store: Option<OutcomeStore>,
    compaction_finished: Condvar,
    /// Exact obsolete backups still awaiting a durable cleanup completion.
    pending_backup_cleanups: Mutex<Vec<BackupOwnership>>,
    /// Last actionable refusal for each pending cleanup.
    backup_cleanup_failures: Mutex<Vec<BackupCleanupFailure>>,
    /// Exact backup facts known from durable ownership checkpoints, indexed by
    /// `(source_job_id, item_index)` for O(1) transitions under overwrite bursts.
    known_backups: Mutex<HashMap<(u64, usize), RecoveredBackup>>,
    /// Durable undo stack. Active jobs are overlaid as [`EngineUndoStatus::Busy`].
    undo_stack: Mutex<UndoStack>,
    /// Durable redo stack: steps undone since the last ordinary submission.
    redo_stack: Mutex<UndoStack>,
    undo_limits: Mutex<UndoLimits>,
    /// Measured overwrite backup sizes by `(job, item index)` until armed.
    backup_bytes: Mutex<BTreeMap<(u64, usize), u64>>,
    /// Retention can run concurrently with normal submissions, but must
    /// refuse while undo preflights and commits its reverse job.
    undo_submission: RwLock<()>,
    /// Serializes ordinary and undo submission through their active-state check.
    submission_lock: Mutex<()>,
    /// Serializes durable collision publication/answers and cancellation without
    /// holding the jobs lock across journal I/O. Queries never acquire it.
    decision_lock: Mutex<()>,
    #[cfg(feature = "test-support")]
    before_terminal_undo: Mutex<Option<TerminalFinalizationGate>>,
    #[cfg(test)]
    before_stop_publication: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Compact terminal-only index for fast History filtering without walking
    /// 100k heavyweight `JobRecord`s under `self.jobs` on every keystroke or
    /// status-tab switch. Lock ordering: ALWAYS lock `jobs` BEFORE `history_index`.
    history_index: Mutex<HistoryIndex>,
    history_index_dirty: AtomicBool,
    /// Count of non-terminal jobs currently in `self.jobs` so hot workspace
    /// polls can short-circuit `active_bulk_mutated_targets` without locking
    /// or scanning history when the queue is idle.
    active_non_terminal: AtomicUsize,
    /// Bumped whenever any job's [`ActiveGroup`] changes — a job entering or
    /// leaving Active, or moving between its priority groups — and on every
    /// fresh submission. Never bumped by a bare progress update. Read by
    /// [`Engine::queue_window`] and [`Engine::queue_summary`] so a caller can
    /// tell whether two pages still describe the same membership/order.
    order_generation: AtomicU64,
    /// Source of [`JobRecord::terminal_sequence`]. Monotonic across the
    /// engine's lifetime, not per job — that is what makes "newest terminal
    /// first" a total order across every job History holds.
    next_terminal_seq: AtomicU64,
    /// Source of [`FileOutcomeEntry::global_sequence`]. Monotonic across the
    /// engine's lifetime — comparing this value across *different* jobs'
    /// rings is the only way to find the engine-wide oldest row, since each
    /// job's own `file_index` restarts at zero.
    next_outcome_seq: AtomicU64,
    /// Sum of every job's `file_outcome_rows.len()`, kept as a running total
    /// so [`evict_global_outcomes`] does not need to sum every job's ring on
    /// every push to know whether [`MAX_FILE_OUTCOMES_PER_ENGINE`] is
    /// exceeded.
    total_outcome_rows: AtomicU64,
    /// The monotonic time source elapsed/rate/ETA math reads. Defaults to
    /// [`SystemClock`]; tests substitute a stepped clock via
    /// [`Engine::with_clock`].
    clock: Arc<dyn Clock>,
    global_rate: GlobalRate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProviderIdentityIssue {
    Unconfigured,
    Changed,
    /// The drive cannot prove which storage it is.
    Drive,
}

impl ProviderIdentityIssue {
    fn reason(self) -> &'static str {
        match self {
            Self::Unconfigured => "Undo requires a stable storage identity",
            Self::Changed => "Storage locations changed since this action",
            Self::Drive => "Undo does not work on this drive",
        }
    }
}

/// Return the configured identity only while it still names the provider's
/// live storage namespace.
///
/// Providers used by tests and third parties may receive an explicit identity
/// without implementing `stable_undo_identity`; that remains supported. Once
/// a provider has minted a live token, however, losing or changing it must
/// fail closed because paths may now route to different storage.
///
/// Where drives are told apart, each one fails on its own: a drive that came,
/// went or changed says nothing about the others.
fn validated_provider_identity(
    shared: &Shared,
) -> std::result::Result<ProviderIdentity, ProviderIdentityIssue> {
    let configured = shared
        .provider_identity
        .as_ref()
        .ok_or(ProviderIdentityIssue::Unconfigured)?;
    if configured.is_per_drive() {
        return ProviderIdentity::of(&*shared.provider)
            .filter(ProviderIdentity::is_per_drive)
            .map(|live| live.unchanged_since(configured))
            .ok_or(ProviderIdentityIssue::Changed);
    }
    match shared.provider.stable_undo_identity() {
        Some(live) if live != configured.as_str() => Err(ProviderIdentityIssue::Changed),
        Some(_) => Ok(configured.clone()),
        None if shared.require_live_provider_identity => Err(ProviderIdentityIssue::Changed),
        None => Ok(configured.clone()),
    }
}

/// Write a record, and treat failure as fatal to the job it describes.
///
/// An item executed without a durable record is an item recovery cannot clean
/// up, which turns a full disk into exactly the orphan the journal exists to
/// prevent. So the engine stops rather than proceeding un-journaled.
/// Record `id` settled as `state`, then compact the journal in the
/// background if it has grown enough ([`Journal::begin_compaction`]) — never
/// on the path that settles the job.
fn journal_terminal(shared: &Arc<Shared>, id: u64, state: JobState) -> Result<()> {
    journal_terminal_after_failures(shared, id, state, None)
}

fn journal_terminal_after_failures(
    shared: &Arc<Shared>,
    id: u64,
    state: JobState,
    abort: Option<&[FailureIdentity]>,
) -> Result<()> {
    let finished_at = crate::journal::system_time_to_unix_secs(shared.clock.wall_now());
    let (summary, persisted_outcomes) = {
        let mut jobs = lock(&shared.jobs);
        if let Some(record) = jobs.get_mut(&id) {
            let elapsed = record.elapsed_at_terminal.or_else(|| {
                record
                    .execution_started_at
                    .map(|started| shared.clock.now().saturating_duration_since(started))
            });
            record.elapsed_at_terminal = elapsed;
            let split_known = record
                .files_succeeded
                .saturating_add(record.files_skipped)
                .saturating_add(record.files_failed)
                == record.files_settled_total;
            let summary = TerminalSummary {
                elapsed_ms: elapsed
                    .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
                files_succeeded: split_known.then_some(record.files_succeeded),
                files_skipped: split_known.then_some(record.files_skipped),
                files_failed: split_known.then_some(record.files_failed),
            };
            let persisted =
                if shared.outcome_store.is_some() && !record.file_outcome_rows.is_empty() {
                    let retained_from = record
                        .file_outcome_rows
                        .front()
                        .map_or(record.files_settled_total, |row| row.file_index);
                    let rows: Vec<PersistedOutcomeRow> = record
                        .file_outcome_rows
                        .iter()
                        .map(|entry| PersistedOutcomeRow {
                            path: entry.path.clone(),
                            result: entry.result,
                            transferred: entry.transferred,
                            total: entry.total,
                        })
                        .collect();
                    Some((retained_from, record.files_total, rows))
                } else {
                    None
                };
            (summary, persisted)
        } else {
            (TerminalSummary::default(), None)
        }
    };
    if let (Some(store), Some((retained_from, total, rows))) =
        (&shared.outcome_store, persisted_outcomes)
    {
        // Best effort: an auxiliary history file write failure never turns a
        // completed file operation into a failed job.
        let _ = store.write_job(id, retained_from, total, &rows);
    }
    journal_write(shared, |journal| {
        let failed_items = lock(&shared.jobs).get(&id).map(|record| {
            let items = record
                .failures
                .iter()
                .take(FAILED_ITEMS_RECORDED_MAX)
                .map(|failure| {
                    FailedItemRecord::new(
                        failure.source.as_ref(),
                        failure.target.as_ref(),
                        failure.error.to_string(),
                    )
                    .with_evidence(failure.evidence.clone())
                })
                .collect();
            (items, record.failure_count())
        });
        if let Some((items, total)) = failed_items {
            journal.failed_items(JobId::new(id), items, total)?;
        }
        // Replay treats an Abort answer as terminal, even without Terminal.
        // Its failed items therefore need to be on disk before the answer too.
        if let Some(identities) = abort {
            journal.failure_resolved(
                JobId::new(id),
                quickthorn_api::FailureDecision::Abort,
                identities,
            )?;
        }
        journal.terminal_with_summary(JobId::new(id), state, finished_at, summary)
    })?;
    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
        let total = record.failure_count();
        record.failures.truncate(FAILED_ITEMS_RECORDED_MAX);
        record.unlisted_failures = total.saturating_sub(record.failures.len() as u64);
    }
    let snapshot = lock(&shared.journal)
        .as_mut()
        .and_then(Journal::begin_compaction);
    if let Some(snapshot) = snapshot {
        let worker = Arc::clone(shared);
        let spawned = thread::Builder::new()
            .name("quickthorn-journal-compact".to_owned())
            .spawn(move || {
                let prepared = snapshot.prepare();
                if let Some(journal) = lock(&worker.journal).as_mut() {
                    journal.finish_compaction(prepared);
                }
                worker.compaction_finished.notify_all();
            });
        if spawned.is_err() {
            if let Some(journal) = lock(&shared.journal).as_mut() {
                journal.finish_compaction(Ok(None));
            }
            shared.compaction_finished.notify_all();
        }
    }
    Ok(())
}

fn journal_write(
    shared: &Arc<Shared>,
    write: impl FnOnce(&mut Journal) -> Result<()>,
) -> Result<()> {
    let mut slot = lock(&shared.journal);
    match slot.as_mut() {
        Some(journal) => write(journal),
        None => Ok(()),
    }
}

fn remember_backup_checkpoint(
    shared: &Arc<Shared>,
    state: BackupCheckpoint,
    ownership: &BackupOwnership,
) {
    let mut backups = lock(&shared.known_backups);
    let key = (ownership.source_job_id().get(), ownership.item_index());
    match state {
        BackupCheckpoint::Owned => {
            backups.insert(
                key,
                RecoveredBackup {
                    ownership: ownership.clone(),
                    state: BackupState::Recorded,
                },
            );
        }
        BackupCheckpoint::Stashed | BackupCheckpoint::Published => {
            if let Some(backup) = backups.get_mut(&key).filter(|b| b.ownership == *ownership) {
                if state == BackupCheckpoint::Stashed {
                    backup.state = BackupState::Stashed;
                } else if backup.state == BackupState::Stashed {
                    backup.state = BackupState::Published;
                }
            }
        }
    }
}

// Runtime cursor evidence and recreated parent reports are extracted before
// undo binding so irreversible trash restores keep their fast path.
fn take_entry_observations(
    record: &mut JobRecord,
    mutations: &mut Vec<ItemMutation>,
) -> Vec<String> {
    let mut recreated_parents = Vec::new();
    mutations.retain(|mutation| match mutation {
        ItemMutation::LinkCreated {
            target,
            kind,
            created,
        } => {
            record
                .link_results
                .push((target.clone(), *kind, created.stored_target.clone()));
            true
        }
        ItemMutation::ObservedEntry { target, identity } => {
            if record.entry_observations.len() < 16 {
                record.entry_observations.push((target.clone(), *identity));
            }
            false
        }
        ItemMutation::RecreatedParents { parents } => {
            for parent in parents {
                if !recreated_parents.contains(parent) {
                    recreated_parents.push(parent.clone());
                }
                if record.recreated_parents.len() < 128
                    && !record.recreated_parents.contains(parent)
                {
                    record.recreated_parents.push(parent.clone());
                }
            }
            false
        }
        _ => true,
    });
    recreated_parents
}

fn bind_item_mutations<'identity>(
    provider_identity: impl FnOnce() -> std::result::Result<
        &'identity ProviderIdentity,
        ProviderIdentityIssue,
    >,
    mutations: Vec<ItemMutation>,
) -> JobUndoFacts {
    let mut facts = JobUndoFacts::default();
    // Irreversible outcomes bind no storage identity. Do not re-resolve/hash
    // the mount set for every file when there is no effect to authorize.
    if mutations
        .iter()
        .all(|mutation| matches!(mutation, ItemMutation::Irreversible { .. }))
    {
        facts.unavailable_reasons = mutations
            .into_iter()
            .filter_map(|mutation| match mutation {
                ItemMutation::Irreversible { reason } => Some(reason),
                _ => None,
            })
            .collect();
        return facts;
    }
    let provider_identity = provider_identity();
    for mutation in mutations {
        if matches!(
            mutation,
            ItemMutation::ObservedEntry { .. } | ItemMutation::RecreatedParents { .. }
        ) {
            continue;
        }
        let path = match &mutation {
            ItemMutation::LinkCreated { target, .. }
            | ItemMutation::Created { target, .. }
            | ItemMutation::Replaced { target, .. } => target,
            ItemMutation::Relocated { to, .. } | ItemMutation::ManagedRelocated { to, .. } => to,
            ItemMutation::Trashed { original, .. } => original,
            ItemMutation::CrossVolumeSourceRemoved { source, .. } => source,
            ItemMutation::ObservedEntry { .. } | ItemMutation::RecreatedParents { .. } => continue,
            ItemMutation::Irreversible { reason } => {
                facts.unavailable_reasons.push(reason.clone());
                continue;
            }
        };
        let identity = match provider_identity
            .and_then(|identity| identity.at(path).ok_or(ProviderIdentityIssue::Drive))
        {
            Ok(identity) => identity,
            Err(issue) => {
                facts.unavailable_reasons.push(format!(
                    "{} changed, but {}",
                    path.display(),
                    issue.reason().to_lowercase()
                ));
                continue;
            }
        };
        let effect = match mutation {
            ItemMutation::ObservedEntry { .. } | ItemMutation::RecreatedParents { .. } => continue,
            ItemMutation::LinkCreated {
                target, created, ..
            } => {
                let Some(guard) = created.guard else {
                    facts.unavailable_reasons.push(
                        "The provider cannot verify this link for Undo. Delete the link to remove it.".into()
                    );
                    continue;
                };
                crate::UndoEffect::LinkCreated {
                    target: EffectPath::new(identity, target),
                    guard,
                }
            }
            ItemMutation::Created { target, proof } => crate::UndoEffect::Created {
                target: EffectPath::new(identity, target),
                proof,
            },
            ItemMutation::Relocated {
                from,
                to,
                identity: relocation_identity,
            } => crate::UndoEffect::Relocated {
                from: EffectPath::new(identity.clone(), from),
                to: EffectPath::new(identity, to),
                identity: relocation_identity,
            },
            ItemMutation::ManagedRelocated {
                from,
                to,
                identity: relocation_identity,
                receipt,
            } => {
                facts.managed_relocation = Some(receipt);
                crate::UndoEffect::Relocated {
                    from: EffectPath::new(identity.clone(), from),
                    to: EffectPath::new(identity, to),
                    identity: relocation_identity,
                }
            }
            ItemMutation::Replaced {
                target,
                backup,
                proof,
            } => {
                let target = EffectPath::new(identity, target);
                if backup.destination() != &target {
                    facts.unavailable_reasons.push(format!(
                        "replacement backup ownership does not match {}",
                        target.path().display()
                    ));
                    continue;
                }
                crate::UndoEffect::Replaced {
                    target,
                    backup,
                    proof,
                }
            }
            ItemMutation::Trashed { original, receipt } => crate::UndoEffect::Trashed {
                original: EffectPath::new(identity, original),
                receipt,
            },
            ItemMutation::CrossVolumeSourceRemoved { source, .. } => {
                facts.unavailable_reasons.push(format!(
                    "{} was permanently deleted and has no inverse",
                    source.display()
                ));
                continue;
            }
            ItemMutation::Irreversible { reason } => {
                facts.unavailable_reasons.push(reason);
                continue;
            }
        };
        facts.effects.push(effect);
    }
    facts
}

#[derive(Clone)]
struct UndoCandidate {
    source_job_id: JobId,
    origin: UndoOrigin,
    submission_sequence: u64,
    facts: JobUndoFacts,
}

fn undo_origin(request: &crate::JobRequest) -> Option<UndoOrigin> {
    match request {
        JobRequest::TransferChildren {
            operation: quickthorn_api::TransferOperation::Copy,
            ..
        }
        | JobRequest::TransferPairs {
            op: quickthorn_api::TransferOperation::Copy,
            ..
        } => Some(UndoOrigin::Copy),
        JobRequest::TransferChildren {
            operation: quickthorn_api::TransferOperation::Move,
            ..
        }
        | JobRequest::TransferPairs {
            op: quickthorn_api::TransferOperation::Move,
            ..
        } => Some(UndoOrigin::Move),
        crate::JobRequest::Copy { .. } | crate::JobRequest::CopyTo { .. } => Some(UndoOrigin::Copy),
        crate::JobRequest::Move { .. } | crate::JobRequest::MoveTo { .. } => Some(UndoOrigin::Move),
        crate::JobRequest::Delete { .. } | crate::JobRequest::DeleteChildren { .. } => {
            Some(UndoOrigin::PermanentDelete)
        }
        crate::JobRequest::Trash { .. } | crate::JobRequest::TrashChildren { .. } => {
            Some(UndoOrigin::Trash)
        }
        crate::JobRequest::TrashRestore { .. } => Some(UndoOrigin::TrashRestore),
        crate::JobRequest::ElevatedRetry(_) => Some(UndoOrigin::ElevatedRetry),
        crate::JobRequest::TrashPurge { .. } => Some(UndoOrigin::TrashPurge),
        crate::JobRequest::Rename { .. } => Some(UndoOrigin::Rename),
        crate::JobRequest::MultiRename { .. } => Some(UndoOrigin::MultiRename),
        crate::JobRequest::Mkdir { .. } | crate::JobRequest::MkdirAll { .. } => {
            Some(UndoOrigin::Mkdir)
        }
        crate::JobRequest::CreateLinks { .. } => Some(UndoOrigin::CreateLinks),
        crate::JobRequest::CreateFile { .. } => Some(UndoOrigin::CreateFile),
        crate::JobRequest::Pack { .. } => Some(UndoOrigin::Pack),
        crate::JobRequest::Unpack { .. } => Some(UndoOrigin::Unpack),
        crate::JobRequest::ChangeAttributes { .. } => Some(UndoOrigin::ChangeAttributes),
        crate::JobRequest::SplitFile { .. } => Some(UndoOrigin::SplitFile),
        crate::JobRequest::CombineFiles { .. } => Some(UndoOrigin::CombineFiles),
        crate::JobRequest::Undo { .. }
        | crate::JobRequest::Redo { .. }
        | JobRequest::PublishLocalFile { .. }
        | JobRequest::TestArchive { .. } => None,
    }
}

fn terminal_candidate(shared: &Arc<Shared>, id: u64) -> Option<UndoCandidate> {
    let jobs = lock(&shared.jobs);
    let record = jobs.get(&id)?;
    if record.spec.request.is_reverse() {
        return None;
    }
    if !record.state.is_terminal()
        || (record.undo_facts.effects.is_empty()
            && record.undo_facts.unavailable_reasons.is_empty())
    {
        return None;
    }
    let mut facts = ordered_undo_facts(record);
    absorb_superseded_cross_volume_effects(&mut facts.effects);
    Some(UndoCandidate {
        source_job_id: JobId::new(id),
        origin: undo_origin(&record.spec.request)?,
        // Job ids are allocated monotonically at durable submission and are
        // therefore the queue's stable submission sequence.
        submission_sequence: id,
        facts,
    })
}

/// Remove earlier `Created`/`Replaced` effects for destination paths that were
/// later folded into a `MovedCrossVolume` or `MovedCrossVolumeDir` effect in
/// the same job (both live and after journal replay).
fn absorb_superseded_cross_volume_effects(effects: &mut Vec<crate::UndoEffect>) {
    let covered: HashSet<EffectPath> = effects
        .iter()
        .filter_map(|effect| match effect {
            crate::UndoEffect::MovedCrossVolume { to, .. }
            | crate::UndoEffect::MovedCrossVolumeDir { to, .. } => Some(to.clone()),
            _ => None,
        })
        .collect();
    if covered.is_empty() {
        return;
    }
    effects.retain(|effect| match effect {
        crate::UndoEffect::Created { target, .. } | crate::UndoEffect::Replaced { target, .. } => {
            !covered.contains(target)
        }
        _ => true,
    });
}

/// Incremental destination-to-publication index for O(1) cross-volume removal
/// pairing (eliminates O(N^2) backward scans of `undo_facts.effects` and `items`).
#[derive(Default)]
struct CrossVolumeDestIndex {
    indexed_effects: usize,
    file_proofs: HashMap<
        VPath,
        (
            EffectPath,
            quickthorn_vfs::MutationProof,
            Option<BackupOwnership>,
        ),
    >,
    dir_proofs: HashMap<VPath, quickthorn_vfs::MutationProof>,
    /// Earliest plan index of an `EnsureDir` / directory-creating step per target.
    dir_step_first_index: HashMap<VPath, usize>,
    indexed_items_len: usize,
}

impl CrossVolumeDestIndex {
    fn sync_effects(&mut self, effects: &[crate::UndoEffect]) {
        if effects.len() < self.indexed_effects {
            self.file_proofs.clear();
            self.dir_proofs.clear();
            self.indexed_effects = 0;
        }
        for effect in &effects[self.indexed_effects..] {
            match effect {
                crate::UndoEffect::Created { target, proof } => {
                    self.file_proofs
                        .insert(target.path().clone(), (target.clone(), *proof, None));
                    self.dir_proofs.insert(target.path().clone(), *proof);
                }
                crate::UndoEffect::Replaced {
                    target,
                    backup,
                    proof,
                } => {
                    self.file_proofs.insert(
                        target.path().clone(),
                        (target.clone(), *proof, Some(backup.clone())),
                    );
                }
                _ => {}
            }
        }
        self.indexed_effects = effects.len();
    }

    fn sync_dir_steps(&mut self, items: &[PlanItem]) {
        if items.len() != self.indexed_items_len {
            self.dir_step_first_index.clear();
            for (i, item) in items.iter().enumerate() {
                if item.action().makes_directory() {
                    self.dir_step_first_index
                        .entry(item.target().clone())
                        .or_insert(i);
                }
            }
            self.indexed_items_len = items.len();
        }
    }
}

/// Precomputed O(N) dependency sets for `MultiRename` jobs.
struct MultiRenameDeps {
    items_len: usize,
    /// Indices whose `source` equals an earlier `MoveEntry`'s `target`.
    dependent_indices: HashSet<usize>,
    /// Indices whose `target` equals a later `MoveEntry`'s `source`.
    internal_stage_indices: HashSet<usize>,
}

impl MultiRenameDeps {
    fn build(items: &[PlanItem]) -> Self {
        let mut earlier_targets: HashSet<&VPath> = HashSet::new();
        let mut dependent_indices = HashSet::new();
        for (i, item) in items.iter().enumerate() {
            if item.action() == crate::ItemAction::MoveEntry {
                if let Some(src) = item.source() {
                    if earlier_targets.contains(src) {
                        dependent_indices.insert(i);
                    }
                }
                earlier_targets.insert(item.target());
            }
        }
        let mut later_sources: HashSet<&VPath> = HashSet::new();
        let mut internal_stage_indices = HashSet::new();
        for (i, item) in items.iter().enumerate().rev() {
            if item.action() == crate::ItemAction::MoveEntry {
                if later_sources.contains(item.target()) {
                    internal_stage_indices.insert(i);
                }
                if let Some(src) = item.source() {
                    later_sources.insert(src);
                }
            }
        }
        Self {
            items_len: items.len(),
            dependent_indices,
            internal_stage_indices,
        }
    }
}

/// Pair guarded cross-volume source removals with the job's already-recorded
/// destination copy/directory effects. Unpaired removals stay fail-closed.
fn resolve_cross_volume_removals(
    record: &mut JobRecord,
    index: usize,
    mutations: &mut Vec<ItemMutation>,
    provider_identity: &std::result::Result<ProviderIdentity, ProviderIdentityIssue>,
) -> JobUndoFacts {
    let has_cross_volume = mutations
        .iter()
        .any(|m| matches!(m, ItemMutation::CrossVolumeSourceRemoved { .. }));
    if !has_cross_volume {
        return JobUndoFacts::default();
    }
    let dest_index = record
        .cross_volume_dest_index
        .get_or_insert_with(CrossVolumeDestIndex::default);
    dest_index.sync_effects(&record.undo_facts.effects);
    if mutations.iter().any(|m| {
        matches!(
            m,
            ItemMutation::CrossVolumeSourceRemoved { is_dir: true, .. }
        )
    }) {
        dest_index.sync_dir_steps(&record.items);
    }

    let mut resolved = JobUndoFacts::default();
    let mut kept = Vec::with_capacity(mutations.len());
    for mutation in std::mem::take(mutations) {
        let ItemMutation::CrossVolumeSourceRemoved {
            source,
            destination,
            is_dir,
        } = mutation
        else {
            kept.push(mutation);
            continue;
        };
        let Some(identity) = provider_identity
            .as_ref()
            .ok()
            .and_then(|identity| identity.at(&source))
        else {
            kept.push(ItemMutation::Irreversible {
                reason: format!(
                    "{} was permanently deleted and has no inverse",
                    source.display()
                ),
            });
            continue;
        };
        if !is_dir {
            if let Some((to, proof, backup)) = dest_index.file_proofs.get(&destination).cloned() {
                resolved.effects.push(crate::UndoEffect::MovedCrossVolume {
                    from: EffectPath::new(identity.clone(), source),
                    to,
                    proof,
                    backup,
                });
            } else {
                resolved.unavailable_reasons.push(format!(
                    "{} was permanently deleted and has no inverse",
                    source.display()
                ));
            }
        } else {
            let created_proof = dest_index.dir_proofs.get(&destination).copied();
            // A merge by name goes into a folder that was there before.
            let merged = record
                .items
                .get(index)
                .is_some_and(|item| item.action() == crate::ItemAction::RemoveEmptySourceDir);
            let dir_step_present = created_proof.is_some()
                || merged
                || dest_index
                    .dir_step_first_index
                    .get(&destination)
                    .is_some_and(|&first_idx| first_idx < index);
            if dir_step_present {
                resolved
                    .effects
                    .push(crate::UndoEffect::MovedCrossVolumeDir {
                        from: EffectPath::new(identity.clone(), source),
                        to: EffectPath::new(identity.clone(), destination),
                        created_proof,
                    });
            } else {
                resolved.unavailable_reasons.push(format!(
                    "{} was permanently deleted and has no inverse",
                    source.display()
                ));
            }
        }
    }
    *mutations = kept;
    resolved
}

/// Set or clear [`JobRecord::finalizing`]. A no-op if the job has vanished
/// (cancelled/dropped mid-batch) — there is nothing left to mark.
fn set_finalizing(shared: &Arc<Shared>, id: u64, value: bool) {
    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
        record.finalizing = value;
    }
}

fn arm_terminal_job(shared: &Arc<Shared>, id: u64) {
    let review = lock(&shared.jobs)
        .get_mut(&id)
        .and_then(|record| record.reviewed.take());
    drop(review);
    if !claim_arming(shared, id) {
        return;
    }
    engine_redo::arm_reverse_job(shared, id);
    let Some(candidate) = terminal_candidate(shared, id) else {
        return;
    };
    engine_undo::arm(shared, candidate);
}

/// Take a finished job's one chance to feed a stack. Exact per job rather
/// than a sequence watermark, so an older job that finishes late is still
/// armed beneath newer entries; bounded because it lives on the job record.
fn claim_arming(shared: &Shared, id: u64) -> bool {
    lock(&shared.jobs).get_mut(&id).is_some_and(|record| {
        record.state.is_terminal() && !std::mem::replace(&mut record.undo_armed, true)
    })
}

/// Open arms the newest reviewed rename unless the stack already accounts
/// for it (on it, or at or below what it retired: that job is finished).
fn rearm_reviewed(shared: &Arc<Shared>, job: u64) {
    if !lock(&shared.undo_stack).knows(job) {
        if let Some(record) = lock(&shared.jobs).get_mut(&job) {
            record.undo_armed = false;
        }
    }
    arm_terminal_job(shared, job);
}

fn reverse_job_record(
    receipt: &UndoReceipt,
    items: Vec<ReversePlanItem>,
    awaiting_resume: bool,
) -> JobRecord {
    JobRecord {
        elevation: None,
        archive_test: None,
        archive_passwords: Default::default(),
        read_only: Default::default(),
        pack_password: None,
        reviewed: None,
        undo_armed: false,
        needs_scan: false,
        spec: Arc::new(
            JobSpec::new(
                JobRequest::Undo {
                    source_job_id: receipt.source_job_id(),
                },
                ConflictPolicy::Fail,
            )
            .with_error_policy(quickthorn_api::ErrorPolicy::Stop),
        ),
        retry_ids: BTreeSet::new(),
        items: Vec::new(),
        cursor: 0,
        finished_ahead: BTreeSet::new(),
        recreated_parents: Vec::new(),
        recovered_in_flight: BTreeSet::new(),
        disable_move_batching: false,
        cross_volume_dest_index: None,
        multi_rename_deps: None,
        recovered_verified_copies: BTreeMap::new(),
        recovered_move_sources: None,
        state: JobState::Queued,
        control: Control::default(),
        progress: Progress {
            items_done: 0,
            items_total: items.len() as u64,
            bytes_done: 0,
            bytes_total: 0,
            bytes_skipped: Some(0),
        },
        failures: Vec::new(),
        unlisted_failures: 0,
        failure_details: FailureDetails::Recorded,
        skipped: 0,
        acknowledged_issue_version: None,
        failure_items: Vec::new(),
        parked_on: None,
        parked_index: None,
        pending_failures: BTreeMap::new(),
        pending_scan_paths: Vec::new(),
        once: None,
        named_once: None,
        for_the_rest: None,
        generation: 1,
        last_notified: None,
        running: false,
        awaiting_resume,
        undo_facts: JobUndoFacts::default(),
        entry_observations: Vec::new(),
        link_results: Vec::new(),
        undo_effect_items: Vec::new(),
        undo_effects_unsorted: false,
        reverse_items: Some(items),
        order_group: active_group(JobState::Queued, awaiting_resume),
        queue_rank: usize::MAX,
        terminal_sequence: None,
        history_search: None,
        finish_time: None,
        finalizing: false,
        // `run_reverse_job` never calls `ctx.progress` or classifies a
        // reversed action as file-shaped — an undo job's route is always
        // `WorkUnit::Items`, and per-item byte/file accounting for it is out
        // of this unit's `engine.rs`/`runner.rs` scope.
        current_item: None,
        current_index: None,
        other_in_flight: Vec::new(),
        files_total: 0,
        filter_counts: None,
        source_folders_kept: 0,
        verified_files: 0,
        verify_failed_files: 0,
        last_successful_copy: None,
        source_count: None,
        files_succeeded: 0,
        files_skipped: 0,
        files_failed: 0,
        files_settled_total: 0,
        file_outcome_rows: VecDeque::new(),
        execution_started_at: None,
        elapsed_at_terminal: None,
        samples: VecDeque::with_capacity(MAX_TIMING_SAMPLES),
        measured_bytes: 0,
        measured_files: 0,
        sample_scope: None,
    }
}

/// Resolve a preflight item index back to the exact public path it guarded.
fn reverse_preflight_target(
    plan: &ReversePlan,
    error: &ReversePreflightError,
) -> Option<quickthorn_vfs::VPath> {
    let (item_index, refusal) = match error {
        ReversePreflightError::Refused { item_index, reason } => (*item_index, Some(reason)),
        ReversePreflightError::Failed { item_index, .. }
        | ReversePreflightError::TrashFailed { item_index, .. } => (*item_index, None),
    };
    let item = plan.items().get(item_index)?;
    let path = match item {
        ReversePlanItem::RemoveLink { target, .. }
        | ReversePlanItem::RemoveCreated { target, .. }
        | ReversePlanItem::RestoreReplaced { target, .. }
        | ReversePlanItem::CreateDirectory { target } => target.path(),
        ReversePlanItem::Relocate {
            source,
            destination,
            ..
        } => {
            if matches!(refusal, Some(ReverseRefusal::DestinationOccupied)) {
                destination.path()
            } else {
                source.path()
            }
        }
        ReversePlanItem::RestoreTrashed { original, .. } => original.path(),
        ReversePlanItem::RestoreCrossVolumeMove { from, to, .. } => {
            if matches!(refusal, Some(ReverseRefusal::DestinationOccupied)) {
                from.path()
            } else {
                to.path()
            }
        }
    };
    Some(path.clone())
}

fn reverse_plan_matches_provider(plan: &ReversePlan, identity: &ProviderIdentity) -> bool {
    plan.items().iter().all(|item| match item {
        ReversePlanItem::RemoveLink { target, .. }
        | ReversePlanItem::RemoveCreated { target, .. }
        | ReversePlanItem::CreateDirectory { target } => identity.owns(target),
        ReversePlanItem::Relocate {
            source,
            destination,
            ..
        } => identity.owns(source) && identity.owns(destination),
        ReversePlanItem::RestoreReplaced { target, backup, .. } => {
            identity.owns(target) && identity.owns(backup.destination())
        }
        ReversePlanItem::RestoreTrashed { original, .. } => identity.owns(original),
        ReversePlanItem::RestoreCrossVolumeMove {
            from, to, backup, ..
        } => {
            identity.owns(from)
                && identity.owns(to)
                && backup
                    .as_ref()
                    .is_none_or(|b| identity.owns(b.destination()))
        }
    })
}

fn unavailable_status(receipt: &UndoReceipt, reason: impl Into<String>) -> EngineUndoStatus {
    EngineUndoStatus::Unavailable(UndoUnavailable::new(
        receipt.source_job_id(),
        receipt.origin(),
        receipt.submission_sequence(),
        reason,
    ))
}

/// The per-job notification interval (design D7; `operation-engine` spec,
/// "Progress is reported per job and in aggregate"): a job notifies its sink
/// at most once per this much of [`Shared::clock`] unless its state changed.
const JOB_EVENT_INTERVAL: Duration = Duration::from_millis(50);

/// The part of a job's condition whose every change is notified at once,
/// never coalesced: its [`JobState`] (Queued→Running, Running→Paused,
/// AwaitingDecision or a terminal outcome, and back), which item it is parked
/// on, whether it is a recovered job still waiting to be armed, and whether
/// its plan is still being scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NotifyMark {
    state: JobState,
    parked_index: Option<usize>,
    awaiting_resume: bool,
    needs_scan: bool,
}

impl NotifyMark {
    fn of(record: &JobRecord) -> Self {
        Self {
            state: record.state,
            parked_index: record.parked_index,
            awaiting_resume: record.awaiting_resume,
            needs_scan: record.needs_scan,
        }
    }
}

impl Shared {
    /// Bump a job's generation and decide whether to tell the caller. Must be
    /// called with the jobs lock held; the sink runs after it is released.
    /// `None` means the job vanished *or* the notification was coalesced.
    ///
    /// The generation bumps on **every** call — a query always reports the
    /// true generation, which is how a consumer tells a stale view from a
    /// fresh one. Only the notification is throttled (design D7), and only
    /// while the job is [`JobState::Running`]. A touch notifies when
    ///
    /// - the job has never notified through here, or
    /// - the job is in any state other than `Running` (queued with its plan
    ///   just scanned, paused, parked, or terminal — every such touch is a
    ///   transition, and there are a handful per job), or
    /// - its [`NotifyMark`] differs from the one last notified (the first
    ///   touch after Queued→Running, a resume or an answered park), or
    /// - at least [`JOB_EVENT_INTERVAL`] of [`Self::clock`] has passed since
    ///   its last notification.
    ///
    /// So only a `Running` touch inside the interval, with nothing in its mark
    /// changed, is coalesced: the job is left dirty — its generation ahead of
    /// what the sink was last told — and the next notification, which carries
    /// the then-current generation, covers every change in between. What
    /// holds as a result:
    ///
    /// - every touch that leaves a job in a non-`Running` state is notified
    ///   with the generation it produced, so a job that has stopped (settled,
    ///   paused, parked, abandoned, failed) has its latest generation
    ///   notified — including a stop that touches twice (a failing checkpoint,
    ///   then its settle) and a state repeated across a transition that never
    ///   touched (Paused → resume → Paused before any checkpoint);
    /// - a terminal touch on a job that exists always returns `Some` —
    ///   `Engine::cancel` relies on that;
    /// - a caller that drops the event it was handed (a journal refusal right
    ///   after a checkpoint, then `fail_job`) loses nothing final, because the
    ///   touch that settles the job notifies on its own.
    ///
    /// There is no timer. A dirty running job that stays quiet mid-item is
    /// flushed by its next touch after the interval, and a running job is
    /// touched at least at every item checkpoint and after every
    /// [`crate::PROGRESS_STEP`] (1 MiB) of a streaming copy. So a coalesced
    /// change reaches the sink at the first touch landing at least
    /// [`JOB_EVENT_INTERVAL`] after the previous notification — at worst one
    /// progress chunk or one item checkpoint after that interval ends — or
    /// when the job stops, whichever comes first. A consumer that must see
    /// progress on a transfer stalled between chunks queries; the generation
    /// it reads is always current.
    ///
    /// The Finalizing display phase ([`Phase::Finalizing`], set when a pack
    /// batch's last member has been read) is *not* a state change: the touch
    /// that raises it is an ordinary running touch and may be coalesced, so a
    /// frontend may first learn of it at the item's checkpoint. Marking it
    /// would notify twice per small item and defeat the throttle.
    ///
    /// Measured on [`Self::clock`], so a stepped test clock makes the
    /// notification sequence of a width-one job reproducible.
    fn touch(self: &Arc<Self>, jobs: &mut BTreeMap<u64, JobRecord>, id: u64) -> Option<JobEvent> {
        let record = jobs.get_mut(&id)?;
        record.generation += 1;
        self.note_order(record);
        let now = self.clock.now();
        let mark = NotifyMark::of(record);
        let due = match record.last_notified {
            None => true,
            Some((at, last)) => {
                mark.state != JobState::Running
                    || last != mark
                    || now.saturating_duration_since(at) >= JOB_EVENT_INTERVAL
            }
        };
        if !due {
            return None;
        }
        record.last_notified = Some((now, mark));
        Some(JobEvent {
            job: JobId::new(id),
            generation: record.generation,
        })
    }

    /// Re-classify one job's [`ActiveGroup`] and bump [`Self::order_generation`]
    /// exactly when that classification actually changed. Must run after
    /// every mutation of `state` or `awaiting_resume` on a record already in
    /// the map, with the jobs lock held — which is every call site that also
    /// calls [`Self::touch`] (folded in above), plus the handful that change
    /// state without bumping the per-job generation: `resume`,
    /// `resolve_conflict`, the `start_*` functions' Queued→Running claim, and
    /// bulk/one-job `resume_recovered`.
    ///
    /// Stamps [`JobRecord::terminal_sequence`] and [`JobRecord::finish_time`]
    /// the first time a job's group becomes [`ActiveGroup::Terminal`].
    /// Idempotent: calling it again on an already-terminal, already-stamped
    /// record is a no-op — so a job settling for real in this session always
    /// gets a real [`Clock::wall_now`] reading here, exactly once, and a
    /// recovered terminal record (whose `terminal_sequence` a different code
    /// path already stamped directly, bypassing this method — see
    /// `Engine::open_with_optional_provider_identity`) never has this branch
    /// run for it at all, so `finish_time` stays the `None` `JobRecord::recovered`
    /// left it at.
    fn note_order(&self, record: &mut JobRecord) {
        let group = active_group(record.state, record.awaiting_resume);
        if group != record.order_group {
            let was_terminal = record.order_group == ActiveGroup::Terminal;
            let now_terminal = group == ActiveGroup::Terminal;
            if !was_terminal && now_terminal {
                let _ = self.active_non_terminal.try_update(
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                    |n| Some(n.saturating_sub(1)),
                );
            } else if was_terminal && !now_terminal {
                self.active_non_terminal.fetch_add(1, Ordering::Relaxed);
            }
            if group != ActiveGroup::Queued && group != ActiveGroup::Paused {
                record.queue_rank = usize::MAX;
            }
            record.order_group = group;
            self.order_generation.fetch_add(1, Ordering::Relaxed);
        }
        if group == ActiveGroup::Terminal && record.terminal_sequence.is_none() {
            record.pack_password.take();
            record.archive_passwords = Default::default();
            record.terminal_sequence = Some(self.next_terminal_seq.fetch_add(1, Ordering::Release));
            record.finish_time = Some(self.clock.wall_now());
            record.elapsed_at_terminal = record.elapsed_at_terminal.or_else(|| {
                record
                    .execution_started_at
                    .map(|started| self.clock.now().saturating_duration_since(started))
            });
        }
        if group == ActiveGroup::Terminal {
            self.history_index_dirty.store(true, Ordering::Release);
        }
        refresh_history_search(record);
    }

    /// Unconditionally count a brand-new job entering Active. Submission
    /// always changes Active membership, so — unlike [`Self::note_order`],
    /// which must diff against a previous classification — there is nothing
    /// to compare against and nothing to skip.
    fn bump_order(&self) {
        self.order_generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn note_job_inserted(&self, record: &JobRecord) {
        if record.order_group != ActiveGroup::Terminal {
            self.active_non_terminal.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The operation queue.
pub struct Engine {
    shared: Arc<Shared>,
}

/// A single-use, engine-owned request with its durable encoding already built.
/// Preparing reserves an id, but publishes no job and performs no journal I/O.
pub struct PreparedDeferredSubmission {
    owner: std::sync::Weak<Shared>,
    id: JobId,
    spec: JobSpec,
    encoded: crate::journal::PreparedSubmissionRecord,
}

impl PreparedDeferredSubmission {
    /// Core may capture bounded reconciliation facts before admission.
    pub fn request(&self) -> &JobRequest {
        &self.spec.request
    }
}

#[cfg(test)]
mod prepared_admission_tests {
    use super::*;
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::VPath;

    #[test]
    fn ux_d4_failed_durable_admission_publishes_no_job_or_mutation() {
        let vfs = Arc::new(FakeVfs::builder().file("/a", 7).dir("/out").build());
        let dir = tempfile::tempdir().expect("queue");
        let engine = Engine::open_with_provider_identity(
            vfs.clone(),
            ProviderIdentity::new("fake:admission"),
            Journal::open(dir.path().join("queue.jsonl")).expect("journal"),
            |_| {},
        )
        .expect("engine");
        let prepared = engine
            .prepare_deferred_submission(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![VPath::parse("/a").expect("source")],
                    destination: VPath::parse("/out").expect("destination"),
                },
                ConflictPolicy::Fail,
            ))
            .expect("prepared");
        lock(&engine.shared.journal)
            .as_mut()
            .expect("journal")
            .make_read_only_for_test();
        assert!(engine.submit_prepared_deferred(prepared).is_err());
        assert!(engine.jobs().is_empty());
        assert!(vfs
            .metadata(&VPath::parse("/out/a").expect("target"))
            .is_err());
    }
}

/// One obsolete backup whose last cleanup attempt was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupCleanupFailure {
    ownership: BackupOwnership,
    kind: BackupCleanupFailureKind,
    message: String,
}

/// Why an exact obsolete-backup cleanup was retained for a later retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupCleanupFailureKind {
    /// The engine was opened without a stable identity for its provider.
    ProviderIdentityUnconfigured,
    /// The durable ownership names a different provider.
    ProviderIdentityMismatch,
    /// The requested path or tag conflicts with another durable ownership fact.
    OwnershipMismatch,
    /// The provider refused or failed the exact discard.
    Provider,
    /// Cleanup succeeded but its durable completion record failed.
    Journal,
}

impl BackupCleanupFailure {
    pub fn ownership(&self) -> &BackupOwnership {
        &self.ownership
    }

    pub fn kind(&self) -> BackupCleanupFailureKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

fn remember_backup_cleanup_failure(
    shared: &Arc<Shared>,
    ownership: &BackupOwnership,
    kind: BackupCleanupFailureKind,
    message: String,
) {
    let mut failures = lock(&shared.backup_cleanup_failures);
    failures.retain(|failure| failure.ownership != *ownership);
    failures.push(BackupCleanupFailure {
        ownership: ownership.clone(),
        kind,
        message,
    });
}

fn schedule_backup_cleanup_shared(shared: &Arc<Shared>, ownership: BackupOwnership) -> Result<()> {
    journal_write(shared, |journal| {
        journal.record_backup_cleanup_pending(&ownership)
    })?;
    {
        let mut pending = lock(&shared.pending_backup_cleanups);
        if !pending.contains(&ownership) {
            pending.push(ownership.clone());
        }
    }
    attempt_pending_backup_cleanup(shared, &ownership)
}

fn retire_replacement_backup(shared: &Arc<Shared>, ownership: BackupOwnership) {
    let key = (ownership.source_job_id().get(), ownership.item_index());
    let still_owned = lock(&shared.known_backups)
        .get(&key)
        .is_some_and(|pending| pending.ownership == ownership);
    if !still_owned {
        return;
    }
    if let Err(error) = schedule_backup_cleanup_shared(shared, ownership.clone()) {
        let already_visible = lock(&shared.backup_cleanup_failures)
            .iter()
            .any(|failure| failure.ownership == ownership);
        if !already_visible {
            remember_backup_cleanup_failure(
                shared,
                &ownership,
                BackupCleanupFailureKind::Journal,
                error.to_string(),
            );
        }
    }
}

fn attempt_pending_backup_cleanup(shared: &Arc<Shared>, ownership: &BackupOwnership) -> Result<()> {
    discard_owned_backup(shared, &validated_provider_identity(shared), ownership)?;
    let gone = std::slice::from_ref(ownership);
    record_backups_gone(shared, gone, false)?;
    forget_backups(shared, gone);
    Ok(())
}

/// Clean up many backups: discard them side by side and record every group with
/// one flush. A crash in between looks for at most that group again.
fn attempt_pending_backup_cleanups(shared: &Arc<Shared>, backups: &[BackupOwnership]) {
    if backups.is_empty() {
        return;
    }
    let identity = validated_provider_identity(shared);
    let width = shared.provider.parallel_items().min(WINDOWS_CHANGE_WORKERS);
    let mut all_gone = Vec::with_capacity(backups.len());
    for group in backups.chunks(crate::reverse::REVERSE_SYNC_EVERY) {
        let discarded = crate::workers::run_side_by_side(
            width,
            group,
            |_, ownership| discard_owned_backup(shared, &identity, ownership).is_ok(),
            |_| false,
            || false,
        );
        let gone: Vec<_> = group
            .iter()
            .zip(discarded)
            .filter(|(_, discarded)| *discarded)
            .map(|(ownership, _)| ownership.clone())
            .collect();
        if record_backups_gone(shared, &gone, false).is_ok() {
            all_gone.extend(gone);
        }
    }
    forget_backups(shared, &all_gone);
}

fn discard_owned_backup(
    shared: &Arc<Shared>,
    provider_identity: &std::result::Result<ProviderIdentity, ProviderIdentityIssue>,
    ownership: &BackupOwnership,
) -> Result<()> {
    let provider_identity = match provider_identity {
        Ok(identity) => identity,
        Err(issue) => {
            let err = OpsError::InvalidRequest {
                message: format!("{}; exact backup cleanup retained", issue.reason()),
            };
            remember_backup_cleanup_failure(
                shared,
                ownership,
                if *issue == ProviderIdentityIssue::Unconfigured {
                    BackupCleanupFailureKind::ProviderIdentityUnconfigured
                } else {
                    BackupCleanupFailureKind::ProviderIdentityMismatch
                },
                err.to_string(),
            );
            return Err(err);
        }
    };
    if !provider_identity.owns(ownership.destination()) {
        let err = OpsError::InvalidRequest {
            message: format!(
                "backup cleanup provider {} does not match engine provider",
                ownership.destination().provider().as_str()
            ),
        };
        remember_backup_cleanup_failure(
            shared,
            ownership,
            BackupCleanupFailureKind::ProviderIdentityMismatch,
            err.to_string(),
        );
        return Err(err);
    }
    let backup_key = (ownership.source_job_id().get(), ownership.item_index());
    let recorded_mismatch = lock(&shared.known_backups)
        .get(&backup_key)
        .is_some_and(|backup| backup.ownership != *ownership);
    if recorded_mismatch {
        let err = OpsError::InvalidRequest {
            message: format!(
                "backup cleanup path or tag does not match the owned backup for job {} item {}",
                ownership.source_job_id().get(),
                ownership.item_index()
            ),
        };
        remember_backup_cleanup_failure(
            shared,
            ownership,
            BackupCleanupFailureKind::OwnershipMismatch,
            err.to_string(),
        );
        return Err(err);
    }
    if let Err(err) = shared
        .provider
        .discard_undo_backup(ownership.destination().path(), ownership.tag())
    {
        remember_backup_cleanup_failure(
            shared,
            ownership,
            BackupCleanupFailureKind::Provider,
            err.to_string(),
        );
        return Err(err.into());
    }
    Ok(())
}

/// Record that these backups no longer exist: they were discarded, or an undo
/// put them back. Looking for one that was put back searches the whole drive.
/// [`forget_backups`] comes after it.
fn record_backups_gone(
    shared: &Arc<Shared>,
    gone: &[BackupOwnership],
    restored: bool,
) -> Result<()> {
    if gone.is_empty() {
        return Ok(());
    }
    if let Err(err) = journal_write(shared, |journal| {
        if restored {
            gone.iter()
                .try_for_each(|ownership| journal.record_backup_restored(ownership))
        } else {
            journal.record_backup_cleanups_complete(gone)
        }
    }) {
        for ownership in gone {
            remember_backup_cleanup_failure(
                shared,
                ownership,
                BackupCleanupFailureKind::Journal,
                err.to_string(),
            );
        }
        return Err(err);
    }
    Ok(())
}

/// Drop recorded backups from memory, in one pass over what is known.
fn forget_backups(shared: &Shared, gone: &[BackupOwnership]) {
    let key = |owned: &BackupOwnership| (owned.source_job_id().get(), owned.item_index());
    let by_key: HashMap<_, _> = gone.iter().map(|owned| (key(owned), owned)).collect();
    let is_gone = |owned: &BackupOwnership| by_key.get(&key(owned)) == Some(&owned);
    lock(&shared.pending_backup_cleanups).retain(|pending| !is_gone(pending));
    lock(&shared.backup_cleanup_failures).retain(|failure| !is_gone(&failure.ownership));
    let mut backups = lock(&shared.known_backups);
    for ownership in gone {
        let backup_key = (ownership.source_job_id().get(), ownership.item_index());
        if backups
            .get(&backup_key)
            .is_some_and(|backup| backup.ownership == *ownership)
        {
            backups.remove(&backup_key);
        }
    }
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("jobs", &lock(&self.shared.jobs).len())
            .finish_non_exhaustive()
    }
}

impl Engine {
    /// Build an engine over `provider`, reporting changes to `sink`.
    ///
    /// Trash items use [`OsTrash`] by default; tests substitute with
    /// [`Self::with_trash`].
    pub fn new(
        provider: Arc<dyn VfsProvider + Send + Sync>,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Self {
        let require_live_provider_identity = provider.stable_undo_identity().is_some();
        Self {
            shared: Arc::new(Shared {
                #[cfg(feature = "test-support")]
                deny_next_copy: std::sync::atomic::AtomicBool::new(false),
                elevation: Mutex::new(Arc::new(
                    quickthorn_platform::elevation::NativeElevation::default(),
                )),
                elevation_enabled: std::sync::atomic::AtomicBool::new(true),
                archive_password_source: Mutex::new(None),
                archive_mounts: Mutex::new(None),
                provider,
                provider_identity: None,
                require_live_provider_identity,
                trash: Arc::new(OsTrash::new()),
                jobs: Mutex::new(BTreeMap::new()),
                changed: Condvar::new(),
                next_id: AtomicU64::new(1),
                sink: Box::new(sink),
                max_concurrent: 1,
                journal: Mutex::new(None),
                outcome_store: None,
                compaction_finished: Condvar::new(),
                pending_backup_cleanups: Mutex::new(Vec::new()),
                backup_cleanup_failures: Mutex::new(Vec::new()),
                known_backups: Mutex::new(HashMap::new()),
                undo_stack: Mutex::new(UndoStack::default()),
                redo_stack: Mutex::new(UndoStack::default()),
                undo_limits: Mutex::new(UndoLimits::DEFAULT),
                backup_bytes: Mutex::new(BTreeMap::new()),
                undo_submission: RwLock::new(()),
                submission_lock: Mutex::new(()),
                decision_lock: Mutex::new(()),
                #[cfg(feature = "test-support")]
                before_terminal_undo: Mutex::new(None),
                #[cfg(test)]
                before_stop_publication: Mutex::new(None),
                active_non_terminal: AtomicUsize::new(0),
                history_index: Mutex::new(HistoryIndex::default()),
                history_index_dirty: AtomicBool::new(true),
                order_generation: AtomicU64::new(0),
                next_terminal_seq: AtomicU64::new(0),
                next_outcome_seq: AtomicU64::new(0),
                total_outcome_rows: AtomicU64::new(0),
                clock: Arc::new(SystemClock),
                global_rate: GlobalRate::default(),
            }),
        }
    }

    /// Build an engine over an already-opened [`Journal`], recovering whatever
    /// a previous run left in it.
    ///
    /// The journal arrives constructed rather than as a path: `journal.rs` is
    /// the only module licensed to touch a real filesystem, and a constructor
    /// here taking `AsRef<Path>` would spread that licence to the engine.
    ///
    /// Recovery happens here, before any worker starts: staging artefacts left
    /// by a killed process are discarded, jobs that were mid-flight are put
    /// back where they stopped, and a job whose paths could not be recorded
    /// faithfully is failed rather than resumed against a name that might not
    /// be the one it meant.
    ///
    /// # Errors
    ///
    /// [`OpsError::Journal`] if the journal cannot be read or is not one.
    pub fn open(
        provider: Arc<dyn VfsProvider + Send + Sync>,
        journal: Journal,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::open_with_optional_provider_identity(provider, None, journal, sink)
    }

    /// Open a durable engine with the provider identity needed for exact cleanup recovery.
    pub fn open_with_provider_identity(
        provider: Arc<dyn VfsProvider + Send + Sync>,
        provider_identity: ProviderIdentity,
        journal: Journal,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        Self::open_with_optional_provider_identity(provider, Some(provider_identity), journal, sink)
    }

    fn open_with_optional_provider_identity(
        provider: Arc<dyn VfsProvider + Send + Sync>,
        provider_identity: Option<ProviderIdentity>,
        mut journal: Journal,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let require_live_provider_identity = provider.stable_undo_identity().is_some();
        let recovered = journal.take_recovered();

        // Sorted by id (submission order) before assigning terminal
        // sequence below: the old journal recorded no finish order to
        // recover (design.md's migration risk list says so explicitly), so
        // submission order is the best-effort stand-in for jobs that were
        // already terminal before this restart.
        let mut recovered_jobs = recovered.jobs;
        recovered_jobs.sort_by_key(|job| job.id.get());
        let reviewed_undo = recovered_jobs
            .iter()
            .rev()
            .find(|job| {
                recovered
                    .preserve_reviewed_relocations
                    .contains(&job.id.get())
                    && job.exact
                    && matches!(
                        job.request,
                        JobRequest::MultiRename { .. } | JobRequest::Rename { .. }
                    )
                    && ((!job.undo_effects.is_empty()
                        && job
                            .undo_effects
                            .iter()
                            .all(|effect| matches!(effect, crate::UndoEffect::Relocated { .. })))
                        || !job.undo_unavailable_reasons.is_empty())
            })
            .map(|job| job.id.get());
        // A crash can land between a durable Done and arming the undo
        // barrier. Rebuild only missing entries, in submission order.
        let mut elevated_barriers = Vec::new();
        let mut in_flight_items = recovered.in_flight_items;

        let mut jobs = BTreeMap::new();
        let mut retry_links = Vec::new();
        let mut next_terminal_seq = 0u64;
        let mut initial_active = 0usize;
        for job in recovered_jobs {
            // Whatever the kill left is removed before anything runs. The
            // provider knows how it stages; the engine supplies the one fact
            // it cannot have — that this write is no longer in flight.
            // Batch all in-flight tags per job so providers scan each parent
            // directory once instead of O(tags * dir_entries).
            let valid_tags: Vec<(&VPath, StagingTag)> = job
                .in_flight
                .iter()
                .filter_map(|(dest, tag)| StagingTag::new(tag.clone()).ok().map(|t| (dest, t)))
                .collect();
            if !valid_tags.is_empty() {
                let refs: Vec<(&VPath, &StagingTag)> =
                    valid_tags.iter().map(|(dest, tag)| (*dest, tag)).collect();
                let _ = provider.discard_incomplete_batch(&refs);
            }
            let id = job.id.get();
            // A file set aside for its replacement, which never came, goes back.
            // Otherwise the resumed item would find its name free and forget it.
            for backup in recovered.pending_backups.iter().filter(|backup| {
                let owner = &backup.ownership;
                owner.source_job_id().get() == id
                    && backup.state != BackupState::Published
                    && provider_identity
                        .as_ref()
                        .is_some_and(|identity| identity.owns(owner.destination()))
                    && in_flight_items
                        .get(&id)
                        .is_some_and(|items| items.contains(&owner.item_index()))
            }) {
                let target = backup.ownership.destination().path();
                if matches!(
                    provider.metadata_no_follow(target),
                    Err(VfsError::NotFound { .. })
                ) {
                    let _ = provider.restore_undo_backup(target, backup.ownership.tag());
                }
            }
            if let Some(original) = job.retry_of {
                retry_links.push((original, job.id));
            }
            let mut record = JobRecord::recovered(job);
            if record.elevation.as_ref().is_some_and(|audit| {
                audit
                    .outcomes
                    .contains(&quickthorn_platform::elevation::Outcome::Done)
            }) {
                record
                    .undo_facts
                    .unavailable_reasons
                    .push(elevated::UNDO_BARRIER.into());
                elevated_barriers.push(id);
            }
            if !record.needs_scan {
                record.recovered_in_flight = in_flight_items.remove(&id).unwrap_or_default();
                if record.reverse_items.is_some() {
                    // Their checkpoints may not have reached the disk.
                    record
                        .recovered_in_flight
                        .extend(record.cursor..=record.cursor + crate::reverse::REVERSE_SYNC_EVERY);
                }
            }
            if record.order_group == ActiveGroup::Terminal {
                record.terminal_sequence = Some(next_terminal_seq);
                next_terminal_seq += 1;
            } else {
                initial_active += 1;
            }
            refresh_history_search(&mut record);
            jobs.insert(id, record);
        }
        for (original, retry) in retry_links {
            if let Some(record) = jobs.get_mut(&original.get()) {
                record.retry_ids.insert(retry);
            }
        }

        let outcome_store = journal.outcome_store();
        outcome_store.retain_only(&jobs.keys().copied().collect());

        let engine = Self {
            shared: Arc::new(Shared {
                #[cfg(feature = "test-support")]
                deny_next_copy: std::sync::atomic::AtomicBool::new(false),
                elevation: Mutex::new(Arc::new(
                    quickthorn_platform::elevation::NativeElevation::default(),
                )),
                elevation_enabled: std::sync::atomic::AtomicBool::new(true),
                archive_password_source: Mutex::new(None),
                archive_mounts: Mutex::new(None),
                provider,
                provider_identity,
                require_live_provider_identity,
                trash: Arc::new(OsTrash::new()),
                jobs: Mutex::new(jobs),
                changed: Condvar::new(),
                next_id: AtomicU64::new(recovered.last_id + 1),
                sink: Box::new(sink),
                max_concurrent: 1,
                journal: Mutex::new(Some(journal)),
                outcome_store: Some(outcome_store),
                compaction_finished: Condvar::new(),
                pending_backup_cleanups: Mutex::new(recovered.pending_backup_cleanups),
                backup_cleanup_failures: Mutex::new(Vec::new()),
                known_backups: Mutex::new(
                    recovered
                        .pending_backups
                        .into_iter()
                        .map(|backup| {
                            (
                                (
                                    backup.ownership.source_job_id().get(),
                                    backup.ownership.item_index(),
                                ),
                                backup,
                            )
                        })
                        .collect(),
                ),
                undo_stack: Mutex::new(recovered.undo_replay.stack),
                redo_stack: Mutex::new(recovered.undo_replay.redo.stack),
                undo_limits: Mutex::new(UndoLimits::DEFAULT),
                backup_bytes: Mutex::new(recovered.backup_bytes),
                undo_submission: RwLock::new(()),
                submission_lock: Mutex::new(()),
                decision_lock: Mutex::new(()),
                #[cfg(feature = "test-support")]
                before_terminal_undo: Mutex::new(None),
                #[cfg(test)]
                before_stop_publication: Mutex::new(None),
                active_non_terminal: AtomicUsize::new(initial_active),
                history_index: Mutex::new(HistoryIndex::default()),
                history_index_dirty: AtomicBool::new(true),
                order_generation: AtomicU64::new(0),
                next_terminal_seq: AtomicU64::new(next_terminal_seq),
                next_outcome_seq: AtomicU64::new(0),
                total_outcome_rows: AtomicU64::new(0),
                clock: Arc::new(SystemClock),
                global_rate: GlobalRate::default(),
            }),
        };
        engine.recover_consuming_undo()?;
        if let Some(job) = reviewed_undo {
            rearm_reviewed(&engine.shared, job);
        }
        for id in elevated_barriers {
            rearm_reviewed(&engine.shared, id);
        }
        engine.retry_pending_backup_cleanups_once();
        engine.retire_checkpointed_replacement_backups();
        Ok(engine)
    }

    /// Start whatever recovery put back in the queue.
    ///
    /// Separate from [`Self::open`] so a caller can inspect the recovered
    /// queue — or decide not to resume it at all — before work begins. A
    /// restart that started copying before anyone could look would be a
    /// surprising thing for a file manager to do.
    pub fn resume_recovered(&self) {
        {
            let mut jobs = lock(&self.shared.jobs);
            for record in jobs.values_mut() {
                record.awaiting_resume = false;
                self.shared.note_order(record);
            }
        }
        self.start_ready();
    }

    fn retire_checkpointed_replacement_backups(&self) {
        let completed: Vec<BackupOwnership> = lock(&self.shared.jobs)
            .values()
            .filter_map(|record| {
                record
                    .reverse_items
                    .as_ref()
                    .map(|items| (items, record.cursor))
            })
            .flat_map(|(items, cursor)| items.iter().take(cursor))
            .filter_map(|item| match item {
                ReversePlanItem::RestoreReplaced { backup, .. } => Some(backup.clone()),
                ReversePlanItem::RestoreCrossVolumeMove {
                    backup: Some(backup),
                    ..
                } => Some(backup.clone()),
                _ => None,
            })
            .collect();
        for ownership in completed {
            retire_replacement_backup(&self.shared, ownership);
        }
    }

    /// Start one recovered job that reopened as [`JobState::Queued`].
    ///
    /// The per-job form of [`Self::resume_recovered`]: validates that `id`
    /// names a queued recovered job, arms it (clears [`JobSummary::awaiting_resume`]),
    /// then starts **that** job when a concurrency slot is free. Other
    /// recovered siblings stay idle until they are armed too — unlike
    /// [`Self::resume_recovered`], which arms every recovered job then hands
    /// startable work to [`Self::start_ready`]. Refuses unknown ids and
    /// non-queued states — a paused live job still goes through
    /// [`Self::resume`], not this.
    ///
    /// # Errors
    ///
    /// [`OpsError::InvalidRequest`] if the job does not exist or is not
    /// queued.
    pub fn resume_recovered_job(&self, id: JobId) -> Result<()> {
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            if record.state != JobState::Queued {
                return Err(OpsError::InvalidRequest {
                    message: format!("{id} is {:?}, not a recovered queued job", record.state),
                });
            }
            record.awaiting_resume = false;
            self.shared.note_order(record);
        }
        self.start_job(id.get());
        Ok(())
    }

    /// How many jobs may run at once. Default 1 — see the module docs.
    pub fn with_max_concurrent(mut self, max: usize) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.max_concurrent = max.max(1);
        }
        self
    }

    /// Replace the trash port (default [`OsTrash`]). Tests inject
    /// [`quickthorn_platform::trash::FakeTrash`].
    pub fn with_trash(mut self, trash: Arc<dyn Trash>) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.trash = trash;
        }
        self
    }

    /// Set the stable identity persisted beside provider-bound undo facts before live work.
    ///
    /// This builder does not retry cleanup recovered during [`Self::open`]. Use
    /// [`Self::open_with_provider_identity`] when startup cleanup is required.
    pub fn with_provider_identity(mut self, identity: ProviderIdentity) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.provider_identity = Some(identity);
        }
        self
    }

    /// Replace the monotonic clock elapsed/rate/ETA math reads (default
    /// [`SystemClock`]). Tests inject a stepped clock so "two samples 250ms
    /// apart" and "five seconds without a fresh sample" are deterministic
    /// fixtures rather than real sleeps — see this crate's own tests for the
    /// pattern (`quickthorn_testkit::TestClock` implements a different trait and
    /// cannot stand in here; [`Clock`]'s own docs say why).
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        if let Some(shared) = Arc::get_mut(&mut self.shared) {
            shared.clock = clock;
        }
        self
    }

    fn recover_consuming_undo(&self) -> Result<()> {
        engine_redo::recover_consuming(&self.shared, engine_redo::Direction::Undo)?;
        engine_redo::recover_consuming(&self.shared, engine_redo::Direction::Redo)
    }

    /// The VFS provider this engine routes jobs through.
    ///
    /// Frontends that attach an engine to a [`quickthorn_core::Workspace`] must
    /// pass that workspace's shared provider so dynamic mounts (archives)
    /// stay visible to both sides.
    pub fn provider(&self) -> &Arc<dyn VfsProvider + Send + Sync> {
        &self.shared.provider
    }

    /// Actual semantic effects captured from completed items of `job`.
    pub fn undo_facts(&self, job: JobId) -> Option<JobUndoFacts> {
        lock(&self.shared.jobs).get(&job.get()).map(|record| {
            let mut facts = ordered_undo_facts(record);
            absorb_superseded_cross_volume_effects(&mut facts.effects);
            facts
        })
    }

    /// The attached journal must prove that a restore's Undo is obsolete.
    /// A marker's job ID alone never supersedes a live matching relocation.
    pub fn can_retire_relocation_receipt(
        &self,
        from: &VPath,
        to: &VPath,
        receipt: &crate::ManagedRelocation,
        owner: Option<([u8; 16], JobId)>,
    ) -> bool {
        if lock(&self.shared.jobs)
            .values()
            .any(|job| job.running || !job.state.is_terminal())
        {
            return false;
        }
        let stack = lock(&self.shared.undo_stack);
        if engine_undo::holds_relocation(&stack, from, to)
            || engine_undo::holds_relocation(&lock(&self.shared.redo_stack), from, to)
        {
            return false;
        }
        let journal = lock(&self.shared.journal);
        let Some(journal) = journal.as_ref() else {
            return false;
        };
        if !journal.managed_proofs_ready() {
            return false;
        }
        let Some(proofs) = journal.managed_proofs() else {
            return false;
        };
        match owner {
            Some((incarnation, owner)) => {
                journal.incarnation() == Some(incarnation)
                    && journal.durable_undo().proves_obsolete(owner)
                    && proofs.restored(owner, from, to, receipt)
            }
            None => proofs.returned(from, to, receipt),
        }
    }

    pub fn forget_managed_receipt(&self, from: &VPath, to: &VPath, digest: &[u8; 32]) {
        if let Some(proofs) = lock(&self.shared.journal)
            .as_ref()
            .and_then(Journal::managed_proofs)
        {
            let _ = proofs.forget(from, to, digest);
        }
    }

    pub fn managed_receipt_obligations(&self) -> Vec<crate::ManagedReceiptObligation> {
        let proofs = lock(&self.shared.journal)
            .as_ref()
            .and_then(Journal::managed_proofs);
        proofs.map_or_else(Vec::new, |proofs| proofs.obligations())
    }

    /// Hold the next terminal worker after its job is visible but before undo
    /// is armed. Test builds only; dropping the release sender also releases it.
    #[cfg(feature = "test-support")]
    pub fn hold_terminal_finalization(
        &self,
    ) -> (
        std::sync::mpsc::Receiver<JobId>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (reached_tx, reached_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        *lock(&self.shared.before_terminal_undo) = Some(TerminalFinalizationGate {
            reached: reached_tx,
            release: release_rx,
        });
        (reached_rx, release_tx)
    }

    /// Bounded global undo state. Any unfinished mutating job masks the slot as busy.
    pub fn undo_status(&self) -> EngineUndoStatus {
        engine_redo::status(&self.shared, engine_redo::Direction::Undo)
    }

    /// Consume the ready slot and submit its complete inverse as one durable queue job.
    pub fn submit_undo(&self) -> Result<JobId> {
        engine_redo::submit(self, engine_redo::Direction::Undo)
    }

    /// The entries the next undo takes away, each with where it goes: another
    /// path when it is moved back, its own path when it is removed. Entries
    /// undo only brings back are not listed. Empty when nothing is ready.
    pub fn undo_departures(&self) -> Vec<(VPath, VPath)> {
        engine_redo::departures(&self.shared, engine_redo::Direction::Undo)
    }

    /// The top of the redo stack: the most recently undone step. Any
    /// unfinished mutating job masks it as busy.
    pub fn redo_status(&self) -> EngineUndoStatus {
        engine_redo::status(&self.shared, engine_redo::Direction::Redo)
    }

    /// Pop the most recently undone step and submit its forward replay as one
    /// durable queue job, under the same proof, staleness and collision
    /// checks as undo. Its completion pushes a normal undo entry.
    ///
    /// # Errors
    ///
    /// [`OpsError::Redo`] with a typed [`crate::RedoSubmitError`] when nothing
    /// is submitted; [`OpsError::Journal`] when the queue refused a record.
    pub fn submit_redo(&self) -> Result<JobId> {
        engine_redo::submit(self, engine_redo::Direction::Redo)
    }

    /// [`Self::undo_departures`] for the next redo.
    pub fn redo_departures(&self) -> Vec<(VPath, VPath)> {
        engine_redo::departures(&self.shared, engine_redo::Direction::Redo)
    }

    /// Every redo stack entry, newest (next to redo) first.
    pub fn redo_stack_summary(&self) -> Vec<EngineUndoEntry> {
        engine_undo::summary(&lock(&self.shared.redo_stack))
    }

    /// Bound the undo stack, evicting at once whatever no longer fits.
    ///
    /// A journal refusal leaves the over-limit entries in place until the
    /// next eviction; [`Self::set_undo_limits`] reports it.
    pub fn with_undo_limits(self, limits: UndoLimits) -> Self {
        let _ = self.set_undo_limits(limits);
        self
    }

    /// Replace the undo limits live. Entries beyond them are evicted from the
    /// bottom now, durably, and their overwrite backups are discarded.
    ///
    /// # Errors
    ///
    /// [`OpsError::Journal`] if an eviction could not be recorded; entries
    /// not yet evicted stay on the stack.
    pub fn set_undo_limits(&self, limits: UndoLimits) -> Result<()> {
        engine_undo::set_limits(&self.shared, limits)
    }

    pub fn undo_limits(&self) -> UndoLimits {
        *lock(&self.shared.undo_limits)
    }

    /// Every undo stack entry, newest first. Bounded by the step limit.
    pub fn undo_stack_summary(&self) -> Vec<EngineUndoEntry> {
        engine_undo::summary(&lock(&self.shared.undo_stack))
    }

    /// Journal and perform cleanup of one exact obsolete overwrite backup.
    pub fn schedule_backup_cleanup(&self, ownership: BackupOwnership) -> Result<()> {
        schedule_backup_cleanup_shared(&self.shared, ownership)
    }

    /// Exact cleanup records that remain durable after a refusal or crash.
    pub fn pending_backup_cleanups(&self) -> Vec<BackupOwnership> {
        lock(&self.shared.pending_backup_cleanups).clone()
    }

    /// Last refusal for each exact cleanup that remains pending.
    pub fn backup_cleanup_failures(&self) -> Vec<BackupCleanupFailure> {
        lock(&self.shared.backup_cleanup_failures).clone()
    }

    fn retry_pending_backup_cleanups_once(&self) {
        attempt_pending_backup_cleanups(&self.shared, &self.pending_backup_cleanups());
    }

    /// Scan `spec` and queue it. Returns as soon as the job is accepted; the
    /// work happens on a worker thread.
    ///
    /// # Errors
    ///
    /// [`OpsError::InvalidRequest`] if the request cannot mean anything. The
    /// job is not queued and nothing was touched.
    pub fn submit(&self, spec: JobSpec) -> Result<JobId> {
        self.submit_inner(spec, false, None, None)
    }

    /// Rebuild the recorded failed work of a finished job and plan it afresh.
    /// A preview reads History only, except that a multi-rename preview, like
    /// its submission, first checks where each file is now (see
    /// [`Self::renames_left`]). Submitting uses the regular queue and journal.
    pub fn retry_failed(&self, original: JobId, dry_run: bool) -> Result<RetryOutcome> {
        let (rebuilt, covered, conflict_policy, error_policy, read_only_policy, total) = {
            let jobs = lock(&self.shared.jobs);
            let Some(record) = jobs.get(&original.get()) else {
                return Ok(RetryOutcome::Refused(RetryRefusal::NotInHistory));
            };
            let (plan, covered) = match RetryPlan::new(record) {
                Ok(plan) => plan,
                Err(reason) => return Ok(RetryOutcome::Refused(reason)),
            };
            if dry_run && !matches!(plan.kind, RetryKind::MultiRename(_)) {
                let items = plan
                    .items()
                    .map(|(source, target)| RetryItem {
                        source: source.map(|path| VPathRepr::from(path.display())),
                        target: VPathRepr::from(target.display()),
                    })
                    .collect();
                return Ok(RetryOutcome::DryRun { items, covered });
            }
            (
                plan.rebuild(),
                covered,
                record.spec.conflict_policy,
                record.spec.error_policy,
                // Holds a standing answer too: `resolve_read_only` rewrites it.
                record.spec.read_only_policy,
                record.failure_count(),
            )
        };
        let (request, covered) = match rebuilt {
            Rebuilt::Request(request) => (request, covered),
            Rebuilt::Renames(steps) => {
                // Storage is read outside the jobs lock.
                let steps = self.renames_left(steps);
                if steps.is_empty() {
                    return Ok(RetryOutcome::Refused(RetryRefusal::NothingToRetry));
                }
                // A cycle partner left at its temp is still finished when the
                // failed pair's own file is gone; it covers no failure.
                let covered = steps.iter().filter(|step| step.covered).count() as u64;
                if dry_run {
                    let items = steps
                        .iter()
                        .map(|step| RetryItem {
                            source: Some(VPathRepr::from(step.start.display())),
                            target: VPathRepr::from(step.to.display()),
                        })
                        .collect();
                    return Ok(RetryOutcome::DryRun { items, covered });
                }
                let pairs = steps
                    .into_iter()
                    .map(|step| (step.start, step.to))
                    .collect();
                (JobRequest::MultiRename { pairs }, covered)
            }
        };
        let spec = JobSpec {
            request,
            conflict_policy,
            error_policy,
            retry_of: Some(original),
            pack_encryption: None,
            pack_no_compression: false,
            // Verify, speed limit and filters are not carried over: a retry
            // names each failed item exactly, often across several folders.
            transfer_options: crate::TransferOptions::default(),
            read_only_policy,
        };
        let job = self.submit(spec)?;
        // Retrying is acting on the failures: the original no longer needs
        // attention. The retry raises its own issues if it fails again.
        let _ = self.acknowledge_issues(original, total);
        Ok(RetryOutcome::Submitted {
            job,
            covered,
            total,
        })
    }

    /// The multi-rename steps whose file is still where the failed job left
    /// it. A step whose start is gone was finished, or moved by hand, so the
    /// retry leaves it out rather than fail on it. Any other answer keeps the
    /// step, and planning reports it. History counts a job's covered pairs
    /// without reading storage, so its count is an upper bound of this one.
    fn renames_left(&self, steps: Vec<RenameStep>) -> Vec<RenameStep> {
        steps
            .into_iter()
            .filter(|step| {
                !matches!(
                    self.shared.provider.metadata(&step.start),
                    Err(VfsError::NotFound { .. })
                )
            })
            .collect()
    }

    fn validate_transfer_options(&self, spec: &JobSpec) -> Result<()> {
        if let JobRequest::CreateLinks {
            pairs,
            kind,
            relative,
        } = &spec.request
        {
            for (source, link) in pairs {
                if !crate::plan::valid_link_route(
                    self.shared.provider.as_ref(),
                    link,
                    source,
                    *kind,
                    *relative,
                ) {
                    return Err(OpsError::InvalidRequest {
                        message:
                            "Choose a target and link folder on the same computer or connection."
                                .into(),
                    });
                }
            }
            if pairs.is_empty()
                || (*relative && *kind != quickthorn_vfs::LinkKind::Symlink)
                || matches!(
                    spec.conflict_policy,
                    quickthorn_api::ConflictPolicy::Overwrite
                        | quickthorn_api::ConflictPolicy::OverwriteOlder
                )
            {
                return Err(OpsError::InvalidRequest {
                    message: "Links require targets, never overwrite, and only symbolic links can be relative.".into(),
                });
            }
        }
        let options = &spec.transfer_options;
        let Some(destination) = spec.request.transfer_destination() else {
            if *options == crate::TransferOptions::default() {
                return Ok(());
            }
            // Opt-in fast write mode (ADR-0197) is valid on Unpack in addition
            // to Copy/Move; other transfer options still require Copy/Move.
            if matches!(&spec.request, JobRequest::Unpack { .. })
                && options.filter.is_none()
                && !options.verify
                && options.speed_limit.is_none()
            {
                return Ok(());
            }
            return Err(OpsError::InvalidRequest {
                message: "transfer options require a copy or move request".into(),
            });
        };
        options.validate()?;
        if options.verify
            && !self
                .shared
                .provider
                .capabilities_at(destination)?
                .staged_readback
        {
            return Err(OpsError::VerifyUnavailable {
                destination: destination.clone(),
            });
        }
        Ok(())
    }

    /// Accept explicit copy/move/delete/trash or mkdir intent without probing storage.
    /// Planning uses the same bounded worker admission as execution; failures
    /// become job state.
    pub fn submit_deferred(&self, spec: JobSpec) -> Result<JobId> {
        self.submit_prepared_deferred(self.prepare_deferred_submission(spec)?)
    }

    /// Prepare native projection and journal encoding on an off-lock caller.
    pub fn prepare_deferred_submission(&self, spec: JobSpec) -> Result<PreparedDeferredSubmission> {
        self.validate_transfer_options(&spec)?;
        if let JobRequest::TransferChildren { parent, names, .. }
        | JobRequest::DeleteChildren { parent, names, .. }
        | JobRequest::TrashChildren { parent, names } = &spec.request
        {
            crate::plan::validate_transfer_children(&*self.shared.provider, parent, names)?;
        }
        if !matches!(
            &spec.request,
            JobRequest::TransferChildren { names, .. }
                | JobRequest::DeleteChildren { names, .. }
                | JobRequest::TrashChildren { names, .. }
                if !names.is_empty()
        ) && !spec.request.has_exact_target()
            && !matches!(
                &spec.request,
                JobRequest::Mkdir { .. } | JobRequest::MkdirAll { .. }
            )
            && !matches!(
                &spec.request,
                JobRequest::Copy { sources, .. }
                    | JobRequest::Move { sources, .. }
                    | JobRequest::Delete { targets: sources, .. }
                    | JobRequest::Trash { targets: sources }
                    if !sources.is_empty()
            )
        {
            return Err(OpsError::InvalidRequest {
                message:
                    "deferred submission requires mkdir or a nonempty copy, move, delete or trash"
                        .into(),
            });
        }
        crate::plan::validate_exact_projections(&*self.shared.provider, &spec.request)?;
        let id = JobId::new(self.shared.next_id.fetch_add(1, Ordering::Relaxed));
        let encoded = Journal::prepare_submission(id, &spec)?;
        Ok(PreparedDeferredSubmission {
            owner: Arc::downgrade(&self.shared),
            id,
            spec,
            encoded,
        })
    }

    /// Apply confirmed options to an already prepared destination and source set.
    pub fn configure_prepared_transfer(
        &self,
        mut prepared: PreparedDeferredSubmission,
        options: crate::TransferOptions,
    ) -> Result<PreparedDeferredSubmission> {
        self.check_prepared_owner(&prepared)?;
        if prepared.spec.transfer_options != options {
            prepared.spec.transfer_options = options;
            self.validate_transfer_options(&prepared.spec)?;
            prepared.encoded = Journal::prepare_submission(prepared.id, &prepared.spec)?;
        }
        Ok(prepared)
    }

    fn check_prepared_owner(&self, prepared: &PreparedDeferredSubmission) -> Result<()> {
        if !std::sync::Weak::ptr_eq(&prepared.owner, &Arc::downgrade(&self.shared)) {
            return Err(OpsError::InvalidRequest {
                message: "prepared request belongs to another engine".into(),
            });
        }
        Ok(())
    }

    /// Durably accept a prepared intent before publishing its Preparing job.
    pub fn submit_prepared_deferred(&self, prepared: PreparedDeferredSubmission) -> Result<JobId> {
        self.check_prepared_owner(&prepared)?;
        self.submit_inner(
            prepared.spec,
            true,
            Some((prepared.id, prepared.encoded)),
            None,
        )
    }

    /// Queue one exactly reviewed item. The provider-bound execution context
    /// is live-session evidence, so recovery requires a fresh sync review.
    pub fn submit_reviewed(
        &self,
        spec: JobSpec,
        item: PlanItem,
        run: impl Fn(&crate::ItemContext<'_>) -> Executed + Send + Sync + 'static,
    ) -> Result<JobId> {
        self.submit_inner(
            spec,
            false,
            None,
            Some(ReviewedPlan {
                items: vec![item],
                run: Arc::new(move |context, _, _, _| run(context)),
                submission: ReviewedSubmission::default(),
            }),
        )
    }

    /// Queue reviewed items under one journal record and one Undo receipt.
    /// Recovery can recover their observed results. It cannot run the live
    /// proof callback again after a restart.
    pub fn submit_reviewed_batch(
        &self,
        spec: JobSpec,
        items: Vec<PlanItem>,
        incarnation_seed: [u8; 16],
        run: impl Fn(&crate::ItemContext<'_>, &PlanItem) -> Executed + Send + Sync + 'static,
    ) -> Result<JobId> {
        require_independent_relocations(&items)?;
        self.submit_inner(
            spec,
            false,
            None,
            Some(ReviewedPlan {
                items,
                run: Arc::new(move |context, item, _, _| run(context, item)),
                submission: ReviewedSubmission {
                    preserve_relocations: true,
                    incarnation_seed: Some(incarnation_seed),
                },
            }),
        )
    }

    /// Submit a guarded restore whose durable metadata names this journal.
    pub fn submit_reviewed_restore(
        &self,
        spec: JobSpec,
        item: PlanItem,
        incarnation_seed: [u8; 16],
        run: impl Fn(&crate::ItemContext<'_>, JobId, [u8; 16]) -> Executed + Send + Sync + 'static,
    ) -> Result<JobId> {
        require_independent_relocations(std::slice::from_ref(&item))?;
        self.submit_inner(
            spec,
            false,
            None,
            Some(ReviewedPlan {
                items: vec![item],
                run: Arc::new(move |context, _, job, incarnation| match incarnation {
                    Some(incarnation) => run(context, job, incarnation),
                    None => Executed::Failed(VfsError::Io {
                        message: "The durable queue identity is unavailable.".into(),
                    }),
                }),
                submission: ReviewedSubmission {
                    preserve_relocations: true,
                    incarnation_seed: Some(incarnation_seed),
                },
            }),
        )
    }

    fn submit_inner(
        &self,
        spec: JobSpec,
        needs_scan: bool,
        prepared: Option<(JobId, crate::journal::PreparedSubmissionRecord)>,
        reviewed: Option<ReviewedPlan>,
    ) -> Result<JobId> {
        self.submit_inner_with_pack_password(spec, needs_scan, prepared, reviewed, None, false)
    }

    /// Submit an AES-256 pack with a write-only in-memory password.
    pub fn submit_encrypted_pack(
        &self,
        mut spec: JobSpec,
        encrypt_names: bool,
        password: quickthorn_vfs::ArchivePassword,
    ) -> Result<JobId> {
        if password.expose_secret().is_empty() {
            return Err(OpsError::InvalidRequest {
                message: "enter an archive password".into(),
            });
        }
        spec.pack_encryption = Some(encrypt_names);
        self.submit_inner_with_pack_password(
            spec,
            false,
            None,
            None,
            Some(Arc::new(password)),
            false,
        )
    }

    fn submit_inner_with_pack_password(
        &self,
        mut spec: JobSpec,
        mut needs_scan: bool,
        prepared: Option<(JobId, crate::journal::PreparedSubmissionRecord)>,
        reviewed: Option<ReviewedPlan>,
        pack_password: Option<Arc<quickthorn_vfs::ArchivePassword>>,
        elevated: bool,
    ) -> Result<JobId> {
        if matches!(spec.request, JobRequest::ElevatedRetry(_)) != elevated {
            return Err(elevated::invalid(
                "Use the reviewed elevated retry command.",
            ));
        }
        if spec.pack_encryption.is_some() || spec.pack_no_compression {
            let JobRequest::Pack { destination, .. } = &spec.request else {
                return Err(OpsError::InvalidRequest {
                    message: "encryption and no compression require a pack job".into(),
                });
            };
            let kind = destination
                .segments()
                .last()
                .and_then(|name| quickthorn_vfs::pack_kind_from_name(&name.display()))
                .ok_or_else(|| OpsError::InvalidRequest {
                    message: "unsupported pack extension".into(),
                })?;
            if let Some(encrypt_names) = spec.pack_encryption {
                quickthorn_vfs::validate_pack_encryption(kind, encrypt_names)?;
            }
            if spec.pack_no_compression {
                quickthorn_vfs::validate_pack_without_compression(kind)?;
            }
        }
        if prepared.is_none() {
            self.validate_transfer_options(&spec)?;
        }
        if reviewed.is_some() && spec.transfer_options != crate::TransferOptions::default() {
            return Err(OpsError::InvalidRequest {
                message: "transfer options require a job planned by the transfer engine".into(),
            });
        }
        if prepared.is_none() && reviewed.is_none() {
            crate::plan::validate_exact_projections(&*self.shared.provider, &spec.request)?;
        }
        let _submission = lock(&self.shared.submission_lock);
        let (plan, reviewed, submission) = if let Some(reviewed) = reviewed {
            if reviewed.submission.incarnation_seed.is_some()
                && lock(&self.shared.journal).is_none()
            {
                return Err(OpsError::Journal {
                    message: "Undo for this restore requires a durable queue.".into(),
                });
            }
            (
                crate::Plan::new(reviewed.items, Vec::new()),
                Some(reviewed.run),
                reviewed.submission,
            )
        } else if needs_scan || elevated {
            (crate::Plan::default(), None, ReviewedSubmission::default())
        } else {
            let scanned = if matches!(spec.request, JobRequest::Unpack { .. }) {
                let source = lock(&self.shared.archive_password_source).clone();
                crate::unpack::scan_with_access(
                    &*self.shared.provider,
                    &spec.request,
                    &|| false,
                    &|_| quickthorn_vfs::ArchiveAccess {
                        source: source.clone(),
                        skip_encrypted: false,
                    },
                )
            } else {
                crate::plan::scan_until_sync(&*self.shared.provider, &spec, &|| false)
            };
            let plan = match scanned {
                Err(OpsError::Vfs(error)) if archive_password::Question::read(&error).is_some() => {
                    needs_scan = true;
                    crate::Plan::default()
                }
                Ok(plan)
                    if plan
                        .scan_errors()
                        .iter()
                        .any(|entry| archive_password::Question::read(&entry.error).is_some()) =>
                {
                    needs_scan = true;
                    crate::Plan::default()
                }
                other => other?,
            };
            (plan, None, ReviewedSubmission::default())
        };
        let id = prepared.as_ref().map_or_else(
            || self.shared.next_id.fetch_add(1, Ordering::Relaxed),
            |(id, _)| id.get(),
        );

        let audit = if let JobRequest::ElevatedRetry(request) = &mut spec.request {
            request.manifest.job = id;
            Some(request.audit())
        } else {
            None
        };
        let (pending_failures, pending_scan_paths) =
            scan_pending_failures(&plan, spec.error_policy);
        let mut record = JobRecord {
            elevation: audit,
            archive_test: None,
            archive_passwords: Default::default(),
            read_only: Default::default(),
            pack_password,
            reviewed,
            undo_armed: false,
            pending_failures,
            pending_scan_paths,
            needs_scan,
            progress: Progress {
                items_done: 0,
                items_total: plan.item_count(),
                bytes_done: 0,
                bytes_total: plan.total_bytes(),
                bytes_skipped: Some(0),
            },
            // Scan failures are the job's failures: a source that could not be
            // read is work the job will not do, and hiding it until the run
            // finished would make an incomplete copy look clean.
            failures: plan
                .scan_errors()
                .iter()
                .filter(|_| spec.error_policy != quickthorn_api::ErrorPolicy::Ask)
                .map(JobFailure::from)
                .collect(),
            unlisted_failures: 0,
            failure_details: FailureDetails::Recorded,
            items: plan.items().to_vec(),
            spec: Arc::new(spec),
            retry_ids: BTreeSet::new(),
            cursor: 0,
            finished_ahead: BTreeSet::new(),
            recreated_parents: Vec::new(),
            recovered_in_flight: BTreeSet::new(),
            disable_move_batching: false,
            cross_volume_dest_index: None,
            multi_rename_deps: None,
            recovered_verified_copies: BTreeMap::new(),
            recovered_move_sources: None,
            state: JobState::Queued,
            control: Control::default(),
            skipped: 0,
            acknowledged_issue_version: None,
            failure_items: Vec::new(),
            parked_on: None,
            parked_index: None,
            once: None,
            named_once: None,
            for_the_rest: None,
            generation: 1,
            last_notified: None,
            running: false,
            awaiting_resume: false,
            undo_facts: JobUndoFacts::default(),
            entry_observations: Vec::new(),
            link_results: Vec::new(),
            undo_effect_items: Vec::new(),
            undo_effects_unsorted: false,
            reverse_items: None,
            order_group: ActiveGroup::Queued,
            queue_rank: usize::MAX,
            terminal_sequence: None,
            history_search: None,
            finish_time: None,
            finalizing: false,
            current_item: None,
            current_index: None,
            other_in_flight: Vec::new(),
            files_total: count_file_items(plan.items()),
            filter_counts: plan.filter_counts(),
            source_folders_kept: 0,
            verified_files: 0,
            verify_failed_files: 0,
            last_successful_copy: None,
            source_count: None,
            files_succeeded: 0,
            files_skipped: 0,
            files_failed: 0,
            files_settled_total: 0,
            file_outcome_rows: VecDeque::new(),
            execution_started_at: None,
            elapsed_at_terminal: None,
            samples: VecDeque::with_capacity(MAX_TIMING_SAMPLES),
            measured_bytes: 0,
            measured_files: 0,
            sample_scope: None,
        };

        if let Some(audit) = &record.elevation {
            record.progress.items_total = audit.indices.len() as u64;
            record.running = true;
            record.state = JobState::Running;
            mark_execution_started(&self.shared, &mut record);
        }
        engine_redo::clear_for_submission(&self.shared, &record.spec.request)?;
        journal_write(&self.shared, |journal| {
            if let Some((_, encoded)) = prepared {
                return journal.submit_prepared(encoded);
            }
            if needs_scan {
                return journal.submitted_deferred(JobId::new(id), &record.spec, None);
            }
            if record.reviewed.is_some() {
                return journal.submitted_reviewed(
                    JobId::new(id),
                    &record.spec,
                    &record.items,
                    &submission,
                );
            }
            journal.submitted_plan(JobId::new(id), &record.spec, &plan)
        })?;

        let mut jobs = lock(&self.shared.jobs);
        let retry_of = record.spec.retry_of;
        self.shared.note_job_inserted(&record);
        jobs.insert(id, record);
        let original_event = retry_of
            .and_then(|original| update_retry_link(&mut jobs, original, JobId::new(id), true));
        drop(jobs);
        self.shared.bump_order();

        if let Some(event) = original_event {
            self.emit(event);
        }
        self.emit(JobEvent {
            job: JobId::new(id),
            generation: 1,
        });
        if elevated {
            let shared = self.shared.clone();
            spawn_job(shared, id, elevated::run);
        } else {
            self.start_ready();
        }
        Ok(JobId::new(id))
    }

    /// Change the byte budget shared by the engine's active transfers.
    pub fn set_global_speed_limit(&self, limit: Option<u64>) -> Result<()> {
        crate::job::validate_transfer_speed_limit(limit)?;
        let jobs = lock(&self.shared.jobs);
        {
            let mut bucket = lock(&self.shared.global_rate);
            if bucket.as_ref().map(RateLimiter::limit) == limit {
                return Ok(());
            }
            RateLimiter::set(&mut bucket, limit, self.shared.clock.now());
        }
        for record in jobs.values().filter(|record| !record.state.is_terminal()) {
            record.control.refresh_rate(
                record.spec.transfer_options.speed_limit.is_some(),
                limit.is_some(),
            );
        }
        Ok(())
    }

    /// SetJobSpeedLimit changes the current limit of an unfinished transfer.
    pub fn set_job_speed_limit(&self, job: JobId, limit: Option<u64>) -> Result<()> {
        crate::job::validate_transfer_speed_limit(limit)?;
        let event = {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&job.get())
                .ok_or(OpsError::SpeedLimitJobNotFound { job })?;
            if record.state.is_terminal() {
                return Err(OpsError::TerminalTransferSpeedLimit { job });
            }
            if record.spec.request.transfer_destination().is_none() {
                return Err(OpsError::NotTransferJob { job });
            }

            if record.spec.transfer_options.speed_limit == limit {
                return Ok(());
            }
            journal_write(&self.shared, |journal| journal.job_speed_limit(job, limit))?;
            Arc::make_mut(&mut record.spec).transfer_options.speed_limit = limit;
            record.control.set_job_rate(limit);
            let global_limited = lock(&self.shared.global_rate).is_some();
            record.control.refresh_rate(limit.is_some(), global_limited);
            self.shared.touch(&mut jobs, job.get())
        };
        if let Some(event) = event {
            self.emit(event);
        }
        Ok(())
    }

    /// Move by identity, not a row number that could have changed since the drag.
    pub fn move_queued_job(&self, job: JobId, target: JobId) -> Result<()> {
        let event = {
            let mut jobs = lock(&self.shared.jobs);
            let mut order: Vec<_> = jobs
                .iter()
                .filter(|(_, row)| startable(row))
                .map(|(&id, row)| (row.queue_rank, id))
                .collect();
            order.sort_unstable();
            let position = |job: JobId| {
                order
                    .iter()
                    .position(|&(_, id)| id == job.get())
                    .ok_or_else(|| OpsError::InvalidRequest {
                        message: format!("{job} is no longer waiting"),
                    })
            };
            let from = position(job)?;
            let to = position(target)?;
            if from == to {
                return Ok(());
            }
            let moved = order.remove(from);
            order.insert(to, moved);
            for (rank, (_, id)) in order.into_iter().enumerate() {
                if let Some(record) = jobs.get_mut(&id) {
                    // Rank zero is reserved for workers interrupted by Pause all.
                    record.queue_rank = rank + 1;
                }
            }
            self.shared.bump_order();
            self.shared.touch(&mut jobs, job.get())
        };
        if let Some(event) = event {
            self.emit(event);
        }
        Ok(())
    }

    /// Hold waiting work before releasing the lock so it cannot replace a pausing worker.
    pub fn pause_all(&self) {
        self.set_queue_paused(true);
    }

    /// Only paused live jobs qualify. A recovered job needs explicit consent.
    pub fn resume_all(&self) {
        self.set_queue_paused(false);
    }

    fn set_queue_paused(&self, pause: bool) {
        let events = {
            let mut jobs = lock(&self.shared.jobs);
            let mut changed = Vec::new();
            for (&id, record) in jobs.iter_mut() {
                if record.awaiting_resume {
                    continue;
                }
                if pause {
                    if record.state == JobState::Running {
                        record.queue_rank = 0;
                        record.control.pause();
                        continue;
                    }
                    if !startable(record) {
                        continue;
                    }
                    record.control.pause();
                    record.state = JobState::Paused;
                } else {
                    if record.state != JobState::Paused {
                        continue;
                    }
                    record.control.resume();
                    record.state = if record.elevation.is_some() {
                        JobState::Running
                    } else {
                        JobState::Queued
                    };
                }
                changed.push(id);
            }
            changed
                .into_iter()
                .filter_map(|id| self.shared.touch(&mut jobs, id))
                .collect::<Vec<_>>()
        };
        for event in events {
            self.emit(event);
        }
        if !pause {
            self.start_ready();
        }
    }

    /// Ask a running job to stop at the next boundary. Resumable.
    pub fn pause(&self, id: JobId) -> Result<()> {
        self.with_control(id, Control::pause)
    }

    /// Let a paused job continue from where it stopped.
    pub fn resume(&self, id: JobId) -> Result<()> {
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            if record.state != JobState::Paused {
                return Err(OpsError::InvalidRequest {
                    message: format!("{id} is {:?}, not paused", record.state),
                });
            }
            record.control.resume();
            record.state = if record.elevation.is_some() {
                JobState::Running
            } else {
                JobState::Queued
            };
            self.shared.note_order(record);
        }
        self.start_ready();
        Ok(())
    }

    /// Settle the collision a job is parked on and let it continue.
    ///
    /// `apply_to_all` binds every *later* collision in this job to the same
    /// decision. It does not reach other jobs, and it does not reach back to
    /// items already resolved.
    ///
    /// # Errors
    ///
    /// [`OpsError::InvalidRequest`] if the job does not exist or is not parked
    /// — answering a question nobody asked is a caller bug, and silently
    /// accepting it would hide a frontend that had lost track of which job it
    /// was talking about.
    pub fn resolve_conflict(
        &self,
        id: JobId,
        decision: ConflictDecision,
        apply_to_all: bool,
    ) -> Result<()> {
        self.resolve_conflict_observed(id, decision, apply_to_all, None)
    }

    /// Resolve only the parked observation the caller displayed when supplied.
    /// Validation and choice installation share the jobs lock. Generations are
    /// live process observations, not persisted/restart-safe identities.
    pub fn resolve_conflict_observed(
        &self,
        id: JobId,
        decision: ConflictDecision,
        apply_to_all: bool,
        expected_generation: Option<u64>,
    ) -> Result<()> {
        #[cfg(test)]
        {
            let hook = conflict_precedence_tests::BEFORE_CONFLICT_RESOLVE
                .with(|slot| slot.borrow_mut().take());
            if let Some(hook) = hook {
                hook(self);
            }
        }
        let decision_guard = lock(&self.shared.decision_lock);
        {
            let jobs = lock(&self.shared.jobs);
            let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
            if record.state != JobState::AwaitingDecision
                || record.parked_on.is_none()
                || !record.pending_failures.is_empty()
            {
                return Err(OpsError::InvalidRequest {
                    message: format!("{id} is {:?}, not awaiting a decision", record.state),
                });
            }
            if expected_generation.is_some_and(|expected| expected != record.generation) {
                return Err(OpsError::InvalidRequest {
                    message: format!(
                        "{id} conflict changed; dismiss and review the current conflict"
                    ),
                });
            }
            let (index, _) = collision_item(record)?;
            require_available(conflict_availability(record, index, Some(decision)))?;
        }
        journal_write(&self.shared, |journal| {
            journal.resolved(id, decision, apply_to_all)
        })?;
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            if apply_to_all {
                record.for_the_rest = Some(decision);
            } else {
                // Tied to the item the user was shown, not to whatever the
                // cursor points at when the job next runs.
                let index = record.parked_index.unwrap_or(record.cursor);
                record.once = Some((index, decision));
            }
            record.named_once = None;
            record.parked_on = None;
            record.parked_index = None;
            record.state = JobState::Queued;
            record.awaiting_resume = false;
            self.shared.note_order(record);
        }
        drop(decision_guard);
        self.start_ready();
        Ok(())
    }

    /// Answer exactly one collision with a basename beneath its current parent.
    /// The durable target is installed before the job can execute it, and it
    /// always re-enters the ordinary Ask/no-replace publication path.
    pub fn resolve_conflict_named_observed(
        &self,
        id: JobId,
        name: &str,
        expected_generation: Option<u64>,
    ) -> Result<()> {
        if name.is_empty() || matches!(name, "." | "..") || name.contains(['/', '\\', '\0']) {
            return Err(OpsError::InvalidRequest {
                message: "a supplied name must be one nonempty destination basename".to_owned(),
            });
        }
        let decision_guard = lock(&self.shared.decision_lock);
        let (index, target, project_target) =
            {
                let jobs = lock(&self.shared.jobs);
                let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
                if record.state != JobState::AwaitingDecision
                    || !record.pending_failures.is_empty()
                    || expected_generation.is_some_and(|expected| expected != record.generation)
                {
                    return Err(OpsError::InvalidRequest {
                        message: format!("{id} conflict changed; review the current collision"),
                    });
                }
                let (index, item) = collision_item(record)?;
                require_available(conflict_availability(record, index, None))?;
                let (_, parent) = item.target().segments().split_last().ok_or_else(|| {
                    OpsError::InvalidRequest {
                        message: "a provider root cannot be renamed by a collision answer"
                            .to_owned(),
                    }
                })?;
                let mut target = quickthorn_vfs::VPath::from_segments(parent.to_vec());
                target.push(name.into());
                if item.action() == crate::ItemAction::PackMember {
                    crate::plan::require_packable_extension(&target)?;
                }
                let project_target = if item.action() == crate::ItemAction::TrashRestore
                    && item
                        .trash_restore_payload()
                        .is_some_and(|p| p.destination_dir.is_none())
                {
                    quickthorn_vfs::VPath::from_segments(vec![name.into()])
                } else {
                    target.clone()
                };
                (index, target, project_target)
            };
        // Pure provider-owned geometry check: a native path prefix is not a
        // basename, while virtual providers may accept the same spelling.
        match self.shared.provider.project_os_path(&project_target) {
            Ok(_) | Err(VfsError::Unsupported { .. }) => {}
            Err(error) => {
                return Err(OpsError::InvalidRequest {
                    message: format!(
                        "the supplied name is not a destination basename for this provider: {error}"
                    ),
                });
            }
        }
        journal_write(&self.shared, |journal| {
            journal.resolved_named(id, index, &target)
        })?;
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            crate::job::apply_named_target(&mut record.items, index, target);
            record.once = None;
            record.named_once = Some(index);
            record.parked_on = None;
            record.parked_index = None;
            record.state = JobState::Queued;
            record.awaiting_resume = false;
            self.shared.note_order(record);
        }
        drop(decision_guard);
        self.start_ready();
        Ok(())
    }

    /// Answer the current exact failure. The answer is journaled before the
    /// job can resume or publish a terminal state.
    pub fn resolve_failure_observed(
        &self,
        id: JobId,
        decision: quickthorn_api::FailureDecision,
        expected_generation: Option<u64>,
    ) -> Result<()> {
        use quickthorn_api::FailureDecision;
        if decision == FailureDecision::RetryElevated {
            let generation = expected_generation
                .or_else(|| self.job(id).map(|job| job.generation))
                .ok_or_else(|| Self::unknown_job(id))?;
            return self
                .retry_elevated(id, &[], Some(generation), None)
                .map(drop);
        }
        let guard = lock(&self.shared.decision_lock);
        let failures = {
            let jobs = lock(&self.shared.jobs);
            let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
            if elevated::active(&jobs, id).is_some()
                || record.state != JobState::AwaitingDecision
                || record.parked_on.is_some()
                || record.archive_passwords.question.is_some()
                || expected_generation.is_some_and(|expected| expected != record.generation)
            {
                return Err(OpsError::InvalidRequest {
                    message: format!("{id} failure changed; review the current failure"),
                });
            }
            let current = record
                .pending_failures
                .values()
                .find(|failure| !failure.retry_requested)
                .ok_or_else(|| OpsError::InvalidRequest {
                    message: format!("{id} has no unanswered failure"),
                })?;
            if let FailureIdentity::Item { index, end } = current.identity {
                if index < record.cursor
                    || end <= index
                    || end > record.items.len()
                    || record.finished_ahead.contains(&index)
                    || record.items[index].target().display() != current.target
                    || record.items[index].source().map(|path| path.display()) != current.source
                {
                    return Err(OpsError::InvalidRequest {
                        message: format!("{id} exact failed item is unavailable"),
                    });
                }
            }
            require_available(failure_availability(current, &record.items, decision))?;
            if matches!(decision, FailureDecision::Abort | FailureDecision::SkipAll) {
                record
                    .pending_failures
                    .values()
                    .cloned()
                    .collect::<Vec<_>>()
            } else {
                vec![current.clone()]
            }
        };
        let identities = failures
            .iter()
            .map(|failure| failure.identity.clone())
            .collect::<Vec<_>>();
        if decision != FailureDecision::Abort {
            if let Err(error) = journal_write(&self.shared, |journal| {
                journal.failure_resolved(id, decision, &identities)
            }) {
                drop(guard);
                fail_job(&self.shared, id.get(), &error);
                return Err(error);
            }
        }
        let event = {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            if decision == FailureDecision::Retry {
                if let Some(failure) = record.pending_failures.get_mut(&failures[0].identity) {
                    failure.retry_requested = true;
                }
            } else {
                for failure in &failures {
                    record.pending_failures.remove(&failure.identity);
                    finalize_pending_failure(&self.shared, record, failure);
                }
            }
            if decision == FailureDecision::SkipAll {
                Arc::make_mut(&mut record.spec).error_policy =
                    quickthorn_api::ErrorPolicy::Continue;
            }
            record.awaiting_resume = false;
            if decision == FailureDecision::Abort {
                record.control.cancel();
                record.running = true;
                None
            } else {
                record.state =
                    if decision != FailureDecision::Retry && !record.pending_failures.is_empty() {
                        JobState::AwaitingDecision
                    } else {
                        JobState::Queued
                    };
                self.shared.touch(&mut jobs, id.get())
            }
        };
        let event = if decision == FailureDecision::Abort {
            if let Err(error) = journal_terminal_after_failures(
                &self.shared,
                id.get(),
                JobState::Cancelled,
                Some(&identities),
            ) {
                drop(guard);
                fail_job(&self.shared, id.get(), &error);
                return Err(error);
            }
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            record.state = JobState::Cancelled;
            self.shared.touch(&mut jobs, id.get())
        } else {
            event
        };
        drop(guard);
        if decision == FailureDecision::Abort {
            arm_terminal_job(&self.shared, id.get());
            if let Some(record) = lock(&self.shared.jobs).get_mut(&id.get()) {
                record.running = false;
            }
        }
        if let Some(event) = event {
            self.emit(event);
        }
        self.shared.changed.notify_all();
        self.start_ready();
        Ok(())
    }

    /// Stop a job for good. Items already completed stay completed.
    ///
    /// A running job is stopped by its own worker, which settles it through
    /// [`finish`] — journal included. A job with no worker to notice is
    /// settled here instead, and that half used to write nothing durable: the
    /// state changed in memory and the reopened queue saw the job back at
    /// `Queued`, so a frontend that had reported `Cancelled` had told the user
    /// something the next process disagreed with (FINDING-6). `Cancelled` is
    /// terminal, and a terminal state that only ever existed in memory is not
    /// one.
    pub fn cancel(&self, id: JobId) -> Result<()> {
        self.cancel_under_decision_lock(id, lock(&self.shared.decision_lock))
    }

    fn cancel_under_decision_lock(
        &self,
        id: JobId,
        decision_guard: std::sync::MutexGuard<'_, ()>,
    ) -> Result<()> {
        {
            let mut jobs = lock(&self.shared.jobs);
            // The linked worker owns the pending decision. Cancel its
            // prompt or transfer and let its outcome re-park the origin.
            if jobs
                .get(&id.get())
                .is_some_and(|job| job.state == JobState::AwaitingDecision)
            {
                if let Some(child) =
                    elevated::active(&jobs, id).filter(|child| !child.state.is_terminal())
                {
                    child.control.cancel();
                    return Ok(());
                }
            }
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            record.control.cancel();
            if record.running || record.state.is_terminal() {
                return Ok(());
            }
            // Claim finalization so a worker cannot settle the same job.
            record.running = true;
        }

        // Durable before observable, the order and the reason `finish` has:
        // the other order leaves a window in which a caller has been told the
        // job is cancelled and the journal does not yet know. Writing it
        // outside the jobs lock keeps a journal fsync off the path every query
        // waits on.
        if let Err(error) = journal_terminal(&self.shared, id.get(), JobState::Cancelled) {
            drop(decision_guard);
            fail_job(&self.shared, id.get(), &error);
            return Err(error);
        }

        let event = {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            record.state = JobState::Cancelled;
            self.shared.touch(&mut jobs, id.get())
        };
        drop(decision_guard);
        if let Some(event) = event {
            arm_terminal_job(&self.shared, id.get());
            if let Some(record) = lock(&self.shared.jobs).get_mut(&id.get()) {
                record.running = false;
            }
            self.emit(event);
            self.shared.changed.notify_all();
            self.start_ready();
        }
        Ok(())
    }

    /// One job's state, in a bounded payload.
    /// Published link names for this run, including providers without Undo.
    pub fn created_links(
        &self,
        id: JobId,
    ) -> Vec<(VPath, quickthorn_vfs::LinkKind, Option<String>)> {
        lock(&self.shared.jobs)
            .get(&id.get())
            .map(|r| r.link_results.clone())
            .unwrap_or_default()
    }

    /// Bounded runtime observation for a completed named mutation; never undo authority.
    pub fn observed_entry(
        &self,
        id: JobId,
        path: &quickthorn_vfs::VPath,
    ) -> Option<quickthorn_vfs::ObjectIdentity> {
        lock(&self.shared.jobs)
            .get(&id.get())?
            .entry_observations
            .iter()
            .find_map(|(target, identity)| (target == path).then_some(*identity))
    }

    pub fn job(&self, id: JobId) -> Option<JobSummary> {
        lock(&self.shared.jobs)
            .get(&id.get())
            .map(|record| record.summary(id))
    }

    /// The engine-owned observation snapshot for one job: route, phase and
    /// work-total facts, independent of anything a frontend is currently
    /// looking at. `None` for an unknown job, exactly like [`Self::job`].
    ///
    /// Route is derived from [`JobSpec::request`] on every call — that field
    /// is written once, at submission, and nothing in this crate's
    /// production code ever reassigns it afterward, so a query made after
    /// the job has run or completed still describes the accepted request.
    pub fn observation(&self, id: JobId) -> Option<Observation> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        let phase = phase(record);
        let total = work_total(record);
        let job_speed_limit = record.spec.transfer_options.speed_limit;
        let transfer_destination = record.spec.request.transfer_destination();
        let global_speed_limit = transfer_destination.and_then(|_| {
            lock(&self.shared.global_rate)
                .as_ref()
                .map(RateLimiter::limit)
        });
        Some(Observation {
            is_copy_or_move: transfer_destination.is_some(),
            route: with_source_count(route_summary(&record.spec.request), record.source_count),
            phase,
            unit: record_unit(record),
            total,
            current_item: record.current_item.clone(),
            file_outcomes: FileOutcomes {
                succeeded: record.files_succeeded,
                skipped: record.files_skipped,
                failed: record.files_failed,
                // `files_settled_total`, never the succeeded/skipped/failed
                // sum (task 2.8a): for a job that has run entirely in this
                // process the two are always equal (every branch that
                // increments one increments the other in the same lock, see
                // `run_job`'s checkpoint block), but for a job recovered
                // from the journal only `files_settled_total` is seeded from
                // real cursor truth — the three counters below stay honestly
                // zero, and subtracting *them* from `files_total` would
                // overstate pending by exactly the files that settled before
                // the crash. Subtracting the settled total instead is
                // correct for both, and never fabricates zero pending either
                // (the mirror-image bug a reviewer already caught in this
                // change).
                pending: record
                    .files_total
                    .saturating_sub(record.files_settled_total),
                // Whether the three counters above are a real split or an
                // honest zero standing in for "unknown" — see
                // `FileOutcomes::split_known`'s own docs (task 2.8b).
                split_known: record
                    .files_succeeded
                    .saturating_add(record.files_skipped)
                    .saturating_add(record.files_failed)
                    == record.files_settled_total,
            },
            filter_counts: record.filter_counts,
            source_folders_kept: record.source_folders_kept,
            verified_files: record.verified_files,
            verify_failed_files: record.verify_failed_files,
            job_speed_limit,
            global_speed_limit,
            effective_speed_limit: match (job_speed_limit, global_speed_limit) {
                (Some(job), Some(global)) => Some(job.min(global)),
                _ => job_speed_limit.or(global_speed_limit),
            },
            waiting_for_speed_limit: phase == Phase::Transferring
                && record.control.waiting_for_speed_limit(),
            timing: timing_snapshot(&self.shared, record, phase, total),
            waiting: waiting_ref(&self.shared.provider, record, phase),
            // Same field, same lock hold as `summary()`'s `generation:
            // self.generation` a few lines above — so this can never
            // disagree with the `JobSummary` a caller reads for the same
            // job at the same moment.
            generation: record.generation,
        })
    }

    /// Every job whose execution is genuinely blocked on `attempt_id` right
    /// now — the affected-job disclosure a shared-connection Stop retrying
    /// must show **before** it acts (`design.md` decision 3: "stopping a
    /// shared connection retry... clearly show affected jobs and do not
    /// claim this is a harmless view-only action").
    ///
    /// Reads the identical live fact [`Self::observation`]'s
    /// [`Observation::waiting`] does, for every job at once — never a cached
    /// or engine-maintained list that could go stale between disclosure and
    /// the caller acting on it.
    pub fn jobs_waiting_on(&self, attempt_id: u64) -> Vec<JobId> {
        let jobs = lock(&self.shared.jobs);
        jobs.iter()
            .filter(|(_, record)| {
                let phase = phase(record);
                waiting_ref(&self.shared.provider, record, phase)
                    .is_some_and(|waiting| waiting.attempt_id == attempt_id)
            })
            .map(|(id, _)| JobId::new(*id))
            .collect()
    }

    /// Every job the queue holds, oldest first.
    pub fn jobs(&self) -> Vec<JobSummary> {
        lock(&self.shared.jobs)
            .iter()
            .map(|(id, record)| record.summary(JobId::new(*id)))
            .collect()
    }

    /// One page of [`QueueView::Active`] or [`QueueView::History`].
    ///
    /// Bounded the way [`Self::failures`] already bounds its own window: an
    /// explicit `len` from the caller, clamped to what actually exists,
    /// never an unbounded read. The two views are independently paged —
    /// reading any `History` page, at any offset or length, cannot change
    /// what `Active` reports, and cannot make an unfinished job unreachable.
    pub fn queue_window(
        &self,
        view: QueueView,
        offset: u64,
        len: u32,
        filter: Option<&HistoryFilter>,
    ) -> QueueWindow {
        let mut counts = (view == QueueView::History).then(HistoryCounts::default);
        let filter = if counts.is_some() { filter } else { None };
        let status = filter.and_then(|filter| filter.status);
        let kinds = filter.map_or(&[][..], |filter| filter.kinds.as_slice());
        let needle: Option<String> = filter
            .and_then(|filter| filter.path.as_deref())
            .filter(|path| !path.is_empty())
            .map(|path| path.chars().flat_map(char::to_lowercase).collect());
        let jobs = lock(&self.shared.jobs);
        let order_generation = self.shared.order_generation.load(Ordering::Relaxed);
        if view == QueueView::History
            && jobs.len() >= 64
            && needle
                .as_deref()
                .is_none_or(|n| !n.contains(HISTORY_SEARCH_SEPARATOR))
        {
            let mut index = lock(&self.shared.history_index);
            if self
                .shared
                .history_index_dirty
                .swap(false, Ordering::AcqRel)
            {
                index.rebuild(&jobs);
            }
            if index.all_have_search_text {
                return index.query(
                    &jobs,
                    offset,
                    len,
                    status,
                    kinds,
                    needle.as_deref(),
                    order_generation,
                );
            }
        }
        if view == QueueView::History {
            const BOUNDED_HEAP_LIMIT: usize = 2048;
            let requested_end = offset.saturating_add(u64::from(len));
            if requested_end <= BOUNDED_HEAP_LIMIT as u64 {
                let cap = requested_end as usize;
                let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<(u64, u64)>> =
                    std::collections::BinaryHeap::with_capacity(cap.saturating_add(1));
                let mut total = 0u64;
                for (&id, record) in jobs.iter() {
                    if record.order_group != ActiveGroup::Terminal
                        || (!kinds.is_empty() && !kinds.contains(&op_kind(&record.spec.request)))
                        || needle
                            .as_deref()
                            .is_some_and(|needle| !history_path_matches(record, needle))
                    {
                        continue;
                    }
                    let group = StatusGroup::for_job(record.state, record.failure_count());
                    if let Some(counts) = counts.as_mut() {
                        match group {
                            Some(StatusGroup::Problems) => counts.problems += 1,
                            Some(StatusGroup::Completed) => counts.completed += 1,
                            Some(StatusGroup::Cancelled) => counts.cancelled += 1,
                            None => {}
                        }
                    }
                    if status.is_some() && status != group {
                        continue;
                    }
                    total += 1;
                    if cap == 0 {
                        continue;
                    }
                    let key = (record.terminal_sequence.unwrap_or(0), id);
                    if heap.len() < cap {
                        heap.push(std::cmp::Reverse(key));
                    } else if heap.peek().is_some_and(|min_entry| key > min_entry.0) {
                        heap.pop();
                        heap.push(std::cmp::Reverse(key));
                    }
                }
                let mut top: Vec<(u64, u64)> = heap.into_iter().map(|r| r.0).collect();
                top.sort_unstable_by(|a, b| b.cmp(a));
                let start = (offset.min(total)) as usize;
                let end = start.saturating_add(len as usize).min(top.len());
                let page_jobs = top[start..end]
                    .iter()
                    .filter_map(|&(_, id)| {
                        jobs.get(&id).map(|record| record.summary(JobId::new(id)))
                    })
                    .collect();
                return QueueWindow {
                    jobs: page_jobs,
                    total,
                    order_generation,
                    counts,
                };
            }
        }
        let mut rows: Vec<(u64, &JobRecord)> = jobs
            .iter()
            .filter(|(_, record)| {
                let terminal = record.order_group == ActiveGroup::Terminal;
                let Some(counts) = counts.as_mut() else {
                    return !terminal;
                };
                if !terminal
                    || (!kinds.is_empty() && !kinds.contains(&op_kind(&record.spec.request)))
                    || needle
                        .as_deref()
                        .is_some_and(|needle| !history_path_matches(record, needle))
                {
                    return false;
                }
                let group = StatusGroup::for_job(record.state, record.failure_count());
                match group {
                    Some(StatusGroup::Problems) => counts.problems += 1,
                    Some(StatusGroup::Completed) => counts.completed += 1,
                    Some(StatusGroup::Cancelled) => counts.cancelled += 1,
                    None => {}
                }
                status.is_none() || status == group
            })
            .map(|(id, record)| (*id, record))
            .collect();
        match view {
            QueueView::Active => {
                rows.sort_by_key(|(id, record)| {
                    (active_rank(record.order_group), record.queue_rank, *id)
                });
            }
            QueueView::History => {
                // Newest terminal first: highest `terminal_sequence` sorts
                // first. Every row here has `order_group == Terminal`, and
                // `Shared::note_order` stamps `terminal_sequence` in the same
                // update that sets that group, so `unwrap_or(0)` never masks
                // a real job — it only keeps the sort total if that
                // invariant is ever violated, instead of panicking.
                rows.sort_by(|(a_id, a), (b_id, b)| {
                    b.terminal_sequence
                        .unwrap_or(0)
                        .cmp(&a.terminal_sequence.unwrap_or(0))
                        .then_with(|| b_id.cmp(a_id))
                });
            }
        }
        let total = rows.len() as u64;
        let start = (offset.min(total)) as usize;
        let end = start.saturating_add(len as usize).min(rows.len());
        let jobs = rows[start..end]
            .iter()
            .map(|(id, record)| record.summary(JobId::new(*id)))
            .collect();
        QueueWindow {
            jobs,
            total,
            order_generation,
            counts,
        }
    }

    /// A fixed-size digest of the whole queue: state counts, both views'
    /// totals, the featured ids and the ordering generation — everything the
    /// closed activity band needs without paging anything.
    pub fn queue_summary(&self) -> QueueSummary {
        let jobs = lock(&self.shared.jobs);
        let order_generation = self.shared.order_generation.load(Ordering::Relaxed);
        let mut counts = QueueStateCounts::default();
        let mut active_total = 0u64;
        let mut history_total = 0u64;
        let mut unreviewed_issue_total = 0u64;
        for record in jobs.values() {
            match record.state {
                JobState::Queued => counts.queued += 1,
                JobState::Running => counts.running += 1,
                JobState::Paused => counts.paused += 1,
                JobState::AwaitingDecision => counts.awaiting_decision += 1,
                JobState::Completed => counts.completed += 1,
                JobState::CompletedWithErrors => counts.completed_with_errors += 1,
                JobState::Failed => counts.failed += 1,
                JobState::Cancelled => counts.cancelled += 1,
            }
            if record.order_group == ActiveGroup::Terminal {
                history_total += 1;
            } else {
                active_total += 1;
            }
            // The exact count, unbounded by `featured`'s two-id cap — same
            // predicate `has_unreviewed_issues`/`featured`'s own filter use,
            // counted here rather than derived from `featured` afterwards.
            if unreviewed_issues(record) {
                unreviewed_issue_total += 1;
            }
        }
        // A terminal job is only ever a featured candidate while its issues
        // are unreviewed (task 2.7) — the deferral task 2.1 registered
        // against this function, resolved by the `unreviewed_issues` check
        // below rather than the plain `order_group` test alone.
        let mut candidates: Vec<(u64, &JobRecord)> = jobs
            .iter()
            .filter(|(_, record)| {
                record.order_group != ActiveGroup::Terminal || unreviewed_issues(record)
            })
            .map(|(id, record)| (*id, record))
            .collect();
        candidates.sort_by_key(|(id, record)| {
            // Unreviewed terminal issues rank alongside `AwaitingDecision` —
            // both are "needs attention" (`featured_rank`'s own docs).
            let rank = if record.order_group == ActiveGroup::Terminal {
                0
            } else {
                featured_rank(record.order_group)
            };
            (rank, record.queue_rank, *id)
        });
        let featured = candidates
            .into_iter()
            .take(2)
            .map(|(id, _)| JobId::new(id))
            .collect();
        QueueSummary {
            counts,
            active_total,
            history_total,
            featured,
            unreviewed_issue_total,
            order_generation,
        }
    }

    /// First nonterminal job referencing this mount, including reverse plans.
    /// Inspection stays beside queue-owned paths; no plans cross the API boundary.
    pub fn job_using_path(&self, root: &quickthorn_vfs::VPath) -> Option<JobId> {
        use crate::JobRequest;
        let uses = |path: &quickthorn_vfs::VPath| path.segments().starts_with(root.segments());
        // Sources can be directory ancestors of the mount. Moves keep a
        // shallow plan until their worker expands a merge/CrossDevice fallback.
        let overlaps = |path: &quickthorn_vfs::VPath| {
            uses(path) || root.segments().starts_with(path.segments())
        };
        let jobs = lock(&self.shared.jobs);
        jobs.iter().find_map(|(id, record)| {
            if record.state.is_terminal() && !record.running {
                return None;
            }
            let request_uses = match &record.spec.request {
                JobRequest::TransferChildren {
                    parent,
                    names,
                    destination,
                    ..
                } => {
                    uses(destination) || {
                        let p = parent.segments();
                        let r = root.segments();
                        if p.starts_with(r) {
                            !names.is_empty()
                        } else if r.len() > p.len() && r.starts_with(p) {
                            let child = &r[p.len()];
                            names.iter().any(|name| name == child)
                        } else {
                            false
                        }
                    }
                }
                JobRequest::Copy {
                    sources,
                    destination,
                }
                | JobRequest::Move {
                    sources,
                    destination,
                }
                | JobRequest::Pack {
                    sources,
                    destination,
                }
                | JobRequest::Unpack {
                    sources,
                    destination,
                    ..
                } => uses(destination) || sources.iter().any(overlaps),
                JobRequest::DeleteChildren {
                    parent,
                    names,
                    recursive,
                } => {
                    let p = parent.segments();
                    let r = root.segments();
                    if p.starts_with(r) {
                        !names.is_empty()
                    } else if *recursive && r.len() > p.len() && r.starts_with(p) {
                        let child = &r[p.len()];
                        names.iter().any(|name| name == child)
                    } else {
                        false
                    }
                }
                JobRequest::TrashChildren { parent, names } => {
                    let p = parent.segments();
                    let r = root.segments();
                    if p.starts_with(r) {
                        !names.is_empty()
                    } else if r.len() > p.len() && r.starts_with(p) {
                        let child = &r[p.len()];
                        names.iter().any(|name| name == child)
                    } else {
                        false
                    }
                }
                JobRequest::Delete { targets, recursive }
                | JobRequest::ChangeAttributes {
                    targets, recursive, ..
                } => targets
                    .iter()
                    .any(|path| uses(path) || (*recursive && overlaps(path))),
                JobRequest::Trash { targets } | JobRequest::TestArchive { sources: targets } => {
                    targets.iter().any(overlaps)
                }
                JobRequest::TrashRestore { destination, .. } => match destination {
                    crate::TrashRestoreDestination::OriginalPath => false,
                    crate::TrashRestoreDestination::Folder(dir) => uses(dir),
                },
                JobRequest::ElevatedRetry(_) | JobRequest::TrashPurge { .. } => false,
                JobRequest::Rename { from, to }
                | JobRequest::CopyTo {
                    source: from,
                    target: to,
                }
                | JobRequest::MoveTo {
                    source: from,
                    target: to,
                } => overlaps(from) || overlaps(to),
                JobRequest::CreateLinks { pairs, .. }
                | JobRequest::MultiRename { pairs }
                | JobRequest::TransferPairs { pairs, .. } => {
                    pairs.iter().any(|(a, b)| overlaps(a) || overlaps(b))
                }
                JobRequest::Mkdir { path }
                | JobRequest::MkdirAll { path, .. }
                | JobRequest::CreateFile { path }
                | JobRequest::PublishLocalFile { target: path, .. } => uses(path),
                JobRequest::SplitFile {
                    source,
                    destination_dir,
                    ..
                } => overlaps(source) || uses(destination_dir),
                JobRequest::CombineFiles {
                    source,
                    destination,
                    ..
                } => {
                    uses(destination)
                        || match source {
                            crate::CombineSource::Starter(starter) => overlaps(starter),
                            crate::CombineSource::Parts(parts) => parts.iter().any(overlaps),
                        }
                }
                JobRequest::Undo { .. } | JobRequest::Redo { .. } => {
                    engine_redo::reverse_job_touches(record, overlaps)
                }
            };
            (request_uses
                || record.items.iter().any(|item| {
                    if item.action() == crate::ItemAction::TrashPurge {
                        false
                    } else if item.action() == crate::ItemAction::MoveEntry {
                        overlaps(item.target()) || item.source().is_some_and(overlaps)
                    } else {
                        uses(item.target()) || item.source().is_some_and(uses)
                    }
                }))
            .then_some(JobId::new(*id))
        })
    }

    /// The trash backend attached to this engine.
    pub fn trash(&self) -> Arc<dyn Trash> {
        Arc::clone(&self.shared.trash)
    }

    /// Current monotonic terminal-settlement watermark.
    ///
    /// Callers snapshot this once when attaching to an engine, then pass it to
    /// [`Self::settled_mutated_targets`] so only newly settled jobs are tested.
    pub fn terminal_sequence_cursor(&self) -> u64 {
        self.shared.next_terminal_seq.load(Ordering::Acquire)
    }

    /// Returns `true` if any trash-mutating job (`Trash`, `TrashRestore`, or
    /// `TrashPurge`) settled since `since`, paired with the new watermark.
    pub fn settled_trash_mutation_since(&self, since: u64) -> (bool, u64) {
        let current = self.shared.next_terminal_seq.load(Ordering::Acquire);
        if current <= since {
            return (false, since);
        }
        let jobs = lock(&self.shared.jobs);
        let end = self.shared.next_terminal_seq.load(Ordering::Acquire);
        let mutated = jobs.values().any(|record| {
            let Some(seq) = record.terminal_sequence else {
                return false;
            };
            if seq < since || seq >= end {
                return false;
            }
            matches!(
                record.spec.request,
                JobRequest::Trash { .. }
                    | JobRequest::TrashChildren { .. }
                    | JobRequest::TrashRestore { .. }
                    | JobRequest::TrashPurge { .. }
            )
        });
        (mutated, end)
    }

    /// Indices into `targets` whose listings may have been mutated by jobs that
    /// settled since `since`, paired with the new watermark for the next call.
    ///
    /// Fast-paths without taking the jobs lock when no job settled since
    /// `since` or when `targets` is empty (advancing the watermark either way).
    pub fn settled_mutated_targets(
        &self,
        since: u64,
        targets: &[MutationTarget<'_>],
    ) -> (Vec<usize>, u64) {
        self.settled_targets_matching(since, targets, match_record_targets)
    }

    /// Like `settled_mutated_targets`, restricted to plans that affect folder rows.
    pub fn settled_folder_mutations(
        &self,
        since: u64,
        targets: &[MutationTarget<'_>],
    ) -> (Vec<usize>, u64) {
        self.settled_targets_matching(since, targets, match_record_folder_targets)
    }

    /// Indices into `targets` currently being mutated by a running bulk job
    /// (`items >= min_items`). Used by watched tabs to enter coarse watch mode
    /// during large operations so per-file metadata re-stats don't compete with
    /// the job.
    pub fn active_bulk_mutated_targets(
        &self,
        targets: &[MutationTarget<'_>],
        min_items: u64,
    ) -> Vec<usize> {
        if targets.is_empty() || self.shared.active_non_terminal.load(Ordering::Relaxed) == 0 {
            return Vec::new();
        }
        let mut matcher = TargetMatcher::new(targets);
        let jobs = lock(&self.shared.jobs);
        for record in jobs.values() {
            let active =
                record.running || matches!(record.state, JobState::Running | JobState::Queued);
            if !active || record_estimated_items(record) < min_items {
                continue;
            }
            match_record_targets(record, &mut matcher);
            if matcher.is_done() {
                break;
            }
        }
        matcher.into_matched_indices()
    }

    /// Indices into `targets` whose listings were mutated by a bulk job
    /// (`items >= min_items`) that settled since `since`, paired with the new
    /// terminal watermark. Watched tabs use this to run one in-place rescan
    /// after a large operation finishes, guaranteeing consistency even after
    /// coarse watch mode or OS notification overflow.
    pub fn settled_bulk_mutated_targets(
        &self,
        since: u64,
        targets: &[MutationTarget<'_>],
        min_items: u64,
    ) -> (Vec<usize>, u64) {
        let current = self.shared.next_terminal_seq.load(Ordering::Acquire);
        if current <= since {
            return (Vec::new(), since);
        }
        if targets.is_empty() {
            return (Vec::new(), current);
        }
        let mut matcher = TargetMatcher::new(targets);
        let jobs = lock(&self.shared.jobs);
        let end = self.shared.next_terminal_seq.load(Ordering::Acquire);
        for record in jobs.values() {
            let Some(seq) = record.terminal_sequence else {
                continue;
            };
            if seq < since || seq >= end || record_estimated_items(record) < min_items {
                continue;
            }
            match_record_targets(record, &mut matcher);
            if matcher.is_done() {
                break;
            }
        }
        (matcher.into_matched_indices(), end)
    }

    fn settled_targets_matching(
        &self,
        since: u64,
        targets: &[MutationTarget<'_>],
        match_record: impl Fn(&JobRecord, &mut TargetMatcher<'_>),
    ) -> (Vec<usize>, u64) {
        let current = self.shared.next_terminal_seq.load(Ordering::Acquire);
        if current <= since {
            return (Vec::new(), since);
        }
        if targets.is_empty() {
            return (Vec::new(), current);
        }
        let mut matcher = TargetMatcher::new(targets);
        let jobs = lock(&self.shared.jobs);
        let end = self.shared.next_terminal_seq.load(Ordering::Acquire);
        for record in jobs.values() {
            let Some(seq) = record.terminal_sequence else {
                continue;
            };
            if seq < since || seq >= end {
                continue;
            }
            match_record(record, &mut matcher);
            if matcher.is_done() {
                break;
            }
        }
        (matcher.into_matched_indices(), end)
    }

    /// Whether `id`'s terminal issues still need a look in this engine
    /// session (task 2.7). `None` for an unknown job, like [`Self::failures`].
    ///
    /// Never true for a job that is not terminal, or has no recorded
    /// failures — see [`unreviewed_issues`]'s own docs for the exact rule
    /// [`Self::queue_summary`]'s featured selection also uses.
    pub fn has_unreviewed_issues(&self, id: JobId) -> Option<bool> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        Some(unreviewed_issues(record))
    }

    /// The paths `queue.reveal` shows for `id`, read from the same request
    /// History renders its row from. Live copies and moves also expose their route.
    pub fn reveal_paths(&self, id: JobId) -> Option<RevealPaths> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        if record.order_group != ActiveGroup::Terminal
            && !matches!(
                record.spec.request,
                JobRequest::Copy { .. }
                    | JobRequest::Move { .. }
                    | JobRequest::TransferChildren { .. }
                    | JobRequest::CopyTo { .. }
                    | JobRequest::MoveTo { .. }
            )
        {
            return None;
        }
        let request = &record.spec.request;
        let source = history_paths(request).0.map(|(path, _)| path.to_vpath());
        Some(RevealPaths {
            source,
            destination: first_destination(request),
        })
    }

    /// Record that the user has seen `id`'s terminal issues as of `version` —
    /// the failure count [`Self::failures`] reported when the caller looked
    /// (`design.md` decision 4: "Viewing Issues sends acknowledgement for the
    /// version actually displayed").
    ///
    /// Persisted to the journal when attached so reviewed failures stay
    /// acknowledged across restarts, while unreviewed failures from a crash
    /// still surface until looked at. Never lowers an existing acknowledgement
    /// version, and never touches `failures`, `state`, `control`, recovery or
    /// cancellation.
    pub fn acknowledge_issues(&self, id: JobId, version: u64) -> Option<()> {
        let to_persist = {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs.get_mut(&id.get())?;
            // An acknowledgement cannot silence failures that have yet to occur.
            let clamped = version.min(record.failure_count());
            let next = record
                .acknowledged_issue_version
                .map_or(clamped, |prev| prev.max(clamped));
            let changed = record.acknowledged_issue_version != Some(next);
            record.acknowledged_issue_version = Some(next);
            (changed && next > 0).then_some(next)
        };
        if let Some(version) = to_persist {
            let _ = journal_write(&self.shared, |journal| {
                journal.issues_acknowledged(id, version)
            });
        }
        Some(())
    }

    /// Remove one finalized job from History (and durably from the journal).
    ///
    /// Refuses unknown or still-active jobs. Never disturbs the global Undo
    /// slot or any active/paused/parked work.
    pub fn dismiss_history_job(&self, id: JobId) -> Result<()> {
        {
            let jobs = lock(&self.shared.jobs);
            let Some(record) = jobs.get(&id.get()) else {
                return Err(OpsError::InvalidRequest {
                    message: format!("unknown job {id}"),
                });
            };
            if !record.terminal_finalized() {
                return Err(OpsError::InvalidRequest {
                    message: format!(
                        "job {id} is still active or finalizing ({:?}) and cannot be removed from history",
                        record.state
                    ),
                });
            }
        }
        journal_write(&self.shared, |journal| {
            journal.history_dismissed(&[id.get()])
        })?;
        let (removed_gen, original_event) = {
            let mut jobs = lock(&self.shared.jobs);
            let removable = jobs
                .get(&id.get())
                .is_some_and(JobRecord::terminal_finalized);
            if !removable {
                return Err(OpsError::InvalidRequest {
                    message: format!("job {id} is no longer removable from history"),
                });
            }
            if let Some(removed) = jobs.remove(&id.get()) {
                self.shared
                    .history_index_dirty
                    .store(true, Ordering::Release);
                let dropped_rows = removed.file_outcome_rows.len() as u64;
                if dropped_rows > 0 {
                    let _ = self.shared.total_outcome_rows.try_update(
                        Ordering::Relaxed,
                        Ordering::Relaxed,
                        |current| Some(current.saturating_sub(dropped_rows)),
                    );
                }
                self.shared.bump_order();
                let original_event = removed
                    .spec
                    .retry_of
                    .and_then(|original| update_retry_link(&mut jobs, original, id, false));
                (Some(removed.generation.saturating_add(1)), original_event)
            } else {
                (None, None)
            }
        };
        if let Some(event) = original_event {
            self.emit(event);
        }
        if let Some(generation) = removed_gen {
            self.emit(JobEvent {
                job: id,
                generation,
            });
            self.shared.changed.notify_all();
        }
        Ok(())
    }

    /// Remove every finalized job from History (and durably from the journal),
    /// returning how many jobs were cleared.
    ///
    /// Active, queued, paused, and awaiting-decision jobs are untouched, and
    /// the global Undo slot stays intact.
    pub fn clear_history(&self) -> Result<u64> {
        let terminal_ids: Vec<u64> = {
            let jobs = lock(&self.shared.jobs);
            jobs.iter()
                .filter(|(_, record)| record.terminal_finalized())
                .map(|(&id, _)| id)
                .collect()
        };
        if terminal_ids.is_empty() {
            return Ok(0);
        }
        journal_write(&self.shared, |journal| {
            journal.history_dismissed(&terminal_ids)
        })?;
        let removal = self.remove_history_jobs(terminal_ids);
        Ok(self.publish_history_removal(removal))
    }

    /// Preview or apply a retention policy to finished jobs. A preview
    /// leaves both the open journal and the live History untouched.
    pub fn set_history_retention(
        &self,
        policy: RetentionPolicy,
        dry_run: bool,
    ) -> std::result::Result<RetentionOutcome, RetentionError> {
        let (undo_guard, mut journal) = loop {
            let undo_guard = match self.shared.undo_submission.try_read() {
                Ok(guard) => guard,
                Err(TryLockError::Poisoned(err)) => err.into_inner(),
                Err(TryLockError::WouldBlock) => return Err(RetentionError::Busy),
            };
            let journal = lock(&self.shared.journal);
            if dry_run || !journal.as_ref().is_some_and(Journal::is_compacting) {
                break (undo_guard, journal);
            }
            // The background worker owns the adjacent compacted copy until
            // it finishes. Let it publish before preparing another one.
            drop(undo_guard);
            drop(
                self.shared
                    .compaction_finished
                    .wait_while(journal, |journal| {
                        journal.as_ref().is_some_and(Journal::is_compacting)
                    })
                    .unwrap_or_else(PoisonError::into_inner),
            );
        };
        let live_jobs: BTreeMap<_, _> = lock(&self.shared.jobs)
            .iter()
            .map(|(&id, record)| {
                let job = if record.running || !record.state.is_terminal() {
                    LiveHistoryJob::Active
                } else {
                    LiveHistoryJob::Finished(record.finish_time.and_then(system_time_to_unix_secs))
                };
                (id, job)
            })
            .collect();
        let now = system_time_to_unix_secs(self.shared.clock.wall_now());
        let removed = apply_history_retention(journal.as_mut(), policy, now, &live_jobs, dry_run)?;
        if dry_run {
            let count = removed
                .iter()
                .filter(|id| live_jobs.contains_key(id))
                .count();
            return Ok(RetentionOutcome {
                removed: count as u64,
            });
        }
        let removal = self.remove_history_jobs(removed);
        drop(journal);
        drop(undo_guard);
        Ok(RetentionOutcome {
            removed: self.publish_history_removal(removal),
        })
    }

    fn remove_history_jobs(&self, terminal_ids: Vec<u64>) -> HistoryRemoval {
        let (removed, last_event, original_events) = {
            let mut jobs = lock(&self.shared.jobs);
            let mut removed = 0u64;
            let mut dropped_rows = 0u64;
            let mut last_event = None;
            let mut retry_links = Vec::new();
            for id in terminal_ids {
                if jobs.get(&id).is_some_and(JobRecord::terminal_finalized) {
                    if let Some(record) = jobs.remove(&id) {
                        self.shared
                            .history_index_dirty
                            .store(true, Ordering::Release);
                        removed += 1;
                        dropped_rows =
                            dropped_rows.saturating_add(record.file_outcome_rows.len() as u64);
                        if let Some(original) = record.spec.retry_of {
                            retry_links.push((original, JobId::new(id)));
                        }
                        last_event = Some(JobEvent {
                            job: JobId::new(id),
                            generation: record.generation.saturating_add(1),
                        });
                    }
                }
            }
            if dropped_rows > 0 {
                let _ = self.shared.total_outcome_rows.try_update(
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                    |current| Some(current.saturating_sub(dropped_rows)),
                );
            }
            if removed > 0 {
                self.shared.bump_order();
            }
            let original_events: Vec<_> = retry_links
                .into_iter()
                .filter_map(|(original, retry)| {
                    update_retry_link(&mut jobs, original, retry, false)
                })
                .collect();
            (removed, last_event, original_events)
        };
        HistoryRemoval {
            removed,
            last_event,
            original_events,
        }
    }

    fn publish_history_removal(&self, removal: HistoryRemoval) -> u64 {
        for event in removal.original_events {
            self.emit(event);
        }
        if let Some(event) = removal.last_event {
            self.emit(event);
            self.shared.changed.notify_all();
        }
        removal.removed
    }

    /// Bounded exact pending failures, in deterministic identity order.
    pub fn pending_failures(
        &self,
        id: JobId,
        offset: u64,
        len: u32,
    ) -> Option<Vec<PendingFailure>> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        Some(
            record
                .pending_failures
                .values()
                .skip(offset.min(record.pending_failures.len() as u64) as usize)
                .take(len.min(128) as usize)
                .map(|failure| failure.queried(&record.items))
                .collect(),
        )
    }

    /// Whether this job has failure details, or `None` if the job is unknown.
    pub fn failure_details(&self, id: JobId) -> Option<FailureDetails> {
        let jobs = lock(&self.shared.jobs);
        Some(jobs.get(&id.get())?.failure_details)
    }

    /// A bounded window over one job's failure rows, with the full count.
    pub fn failures(&self, id: JobId, offset: u64, len: u32) -> Option<FailureWindow> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        let total = record.failure_count();
        if total > 0 {
            if let (Some(audit), JobRequest::ElevatedRetry(request)) =
                (&record.elevation, &record.spec.request)
            {
                return Some(audit.failure_window(request, offset, len));
            }
        }
        let start = offset.min(record.failures.len() as u64) as usize;
        let end = start
            .saturating_add(len as usize)
            .min(record.failures.len());
        let is_undo = record.spec.request.is_reverse();
        Some(FailureWindow {
            failures: record.failures[start..end]
                .iter()
                .map(|failure| {
                    let path = if is_undo {
                        failure.source.as_ref().or(failure.target.as_ref())
                    } else {
                        failure.target.as_ref()
                    };
                    ItemFailure {
                        evidence: failure.evidence.clone(),
                        path: path.map_or_else(String::new, VPath::display),
                        error: failure.error.clone(),
                        trash_failure: failure.trash_failure,
                    }
                })
                .collect(),
            total,
        })
    }

    /// A bounded page over one job's file outcomes — pending rows read
    /// straight from plan/cursor state, completed rows from the capped
    /// retention ring (`design.md` decision 4, task 2.5). `len` is clamped to
    /// [`MAX_FILE_OUTCOME_WINDOW`] regardless of what the caller asks for.
    /// `None` for an unknown job, like [`Self::observation`].
    pub fn file_outcomes(&self, id: JobId, offset: u64, len: u32) -> Option<FileOutcomeWindow> {
        let len = len.min(MAX_FILE_OUTCOME_WINDOW);
        let persisted_lookup = {
            let jobs = lock(&self.shared.jobs);
            let record = jobs.get(&id.get())?;
            let total = record.files_total;
            let settled = record.files_settled_total;
            let retained_from = record
                .file_outcome_rows
                .front()
                .map_or(settled, |row| row.file_index);
            let start = offset.min(total);
            let end = start.saturating_add(u64::from(len)).min(total);
            if record.state.is_terminal()
                && self.shared.outcome_store.is_some()
                && (record.file_outcome_rows.is_empty() || start < retained_from)
            {
                Some((total, start, end, record.generation))
            } else {
                None
            }
        };
        if let (Some(store), Some((total, start, end, generation))) =
            (&self.shared.outcome_store, persisted_lookup)
        {
            if let Some(page) = store.read_window(id.get(), total, start, end) {
                return Some(FileOutcomeWindow {
                    rows: page.rows,
                    total,
                    retained_from: page.retained_from,
                    generation,
                });
            }
        }
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get())?;
        let total = record.files_total;
        let settled = record.files_settled_total;
        // Nothing retained before this position: either it was evicted, or
        // (a recovered job) it was never captured in this process. Either
        // way, `Expired` — never a guess.
        let retained_from = record
            .file_outcome_rows
            .front()
            .map_or(settled, |row| row.file_index);
        let start = offset.min(total);
        let end = start.saturating_add(u64::from(len)).min(total);
        let mut rows = Vec::with_capacity((end - start) as usize);
        let settled_end = end.min(settled);
        for index in start..settled_end {
            let row = if index < retained_from {
                FileOutcomeRow::Expired
            } else {
                let position = (index - retained_from) as usize;
                match record.file_outcome_rows.get(position) {
                    Some(entry) => FileOutcomeRow::Settled {
                        path: entry.path.clone(),
                        result: entry.result,
                        transferred: entry.transferred,
                        total: entry.total,
                    },
                    // Structural fallback: defends the same invariant as the
                    // pending arm below without panicking in production code.
                    None => FileOutcomeRow::Expired,
                }
            };
            rows.push(row);
        }
        if end > settled {
            let pending_start = start.saturating_sub(settled);
            let pending_count = (end - start.max(settled)) as usize;
            let mut pending = pending_files_from(record, pending_start);
            for _ in 0..pending_count {
                let row = match pending.next() {
                    Some((item_index, item)) => {
                        let path = item.target().display();
                        match in_flight_entry(record, item_index).and_then(|item| item.verification)
                        {
                            Some(readback) => FileOutcomeRow::Verifying { path, readback },
                            None => FileOutcomeRow::Pending {
                                path,
                                total: item.known_bytes(),
                            },
                        }
                    }
                    // Structural fallback: `total`/`settled` promised a
                    // file-shaped item here that the live plan no longer has.
                    // Should not happen; report it as unavailable rather than
                    // fabricating a path or panicking.
                    None => FileOutcomeRow::Expired,
                };
                rows.push(row);
            }
        }
        Some(FileOutcomeWindow {
            rows,
            total,
            retained_from,
            generation: record.generation,
        })
    }

    /// Progress across every job that is not finished.
    ///
    /// Terminal jobs are excluded: an aggregate that kept counting yesterday's
    /// completed copies would climb forever and mean nothing.
    pub fn aggregate(&self) -> Progress {
        let mut total = Progress::default();
        for record in lock(&self.shared.jobs).values() {
            if !record.state.is_terminal() {
                total.add(&record.progress);
            }
        }
        total
    }

    /// Block until `id` stops moving on its own, and report the state it
    /// stopped in.
    ///
    /// Returns `None` for a job that does not exist. Terminal states are the
    /// obvious answer; [`JobState::AwaitingDecision`] and
    /// [`JobState::Paused`] are the other two, because neither ever settles
    /// without the caller doing something — and waiting forever on a job that
    /// is waiting for *you* is a hang, not a wait.
    ///
    /// Learned the hard way: a mutation that let a cancel fail to land turned
    /// a failing assertion into an unbounded hang, which is a far worse way to
    /// find out.
    pub fn wait(&self, id: JobId) -> Option<JobState> {
        self.wait_until(id, |state| {
            matches!(state, JobState::AwaitingDecision | JobState::Paused)
        })
    }

    /// Keep a live reviewed operation's owner waiting through pauses.
    pub fn wait_terminal(&self, id: JobId) -> Option<JobState> {
        self.wait_until(id, |_| false)
    }

    fn wait_until(&self, id: JobId, blocked: impl Fn(JobState) -> bool) -> Option<JobState> {
        let mut jobs = lock(&self.shared.jobs);
        loop {
            let record = jobs.get(&id.get())?;
            let state = record.state;
            if record.terminal_finalized() || blocked(state) {
                return Some(state);
            }
            jobs = self
                .shared
                .changed
                .wait(jobs)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn unknown_job(id: JobId) -> OpsError {
        OpsError::InvalidRequest {
            message: format!("no such job: {id}"),
        }
    }

    fn with_control(&self, id: JobId, apply: impl Fn(&Control)) -> Result<()> {
        let jobs = lock(&self.shared.jobs);
        let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
        apply(&record.control);
        Ok(())
    }

    fn emit(&self, event: JobEvent) {
        (self.shared.sink)(event);
    }

    /// Start workers for queued jobs while under the concurrency cap.
    fn start_ready(&self) {
        while start_next(&self.shared) {}
    }

    /// Start the worker for one specific job when it is startable and under
    /// the concurrency cap. Never selects a different queued sibling.
    fn start_job(&self, id: u64) {
        {
            let jobs = lock(&self.shared.jobs);
            let running = jobs
                .values()
                .filter(|record| record.running && record.elevation.is_none())
                .count();
            if running >= self.shared.max_concurrent {
                return;
            }
            match jobs.get(&id) {
                Some(record) if startable(record) => {}
                _ => return,
            }
        }

        {
            let mut jobs = lock(&self.shared.jobs);
            let running = jobs
                .values()
                .filter(|record| record.running && record.elevation.is_none())
                .count();
            if running >= self.shared.max_concurrent {
                return;
            }
            match jobs.get_mut(&id) {
                Some(record) if startable(record) => {
                    record.running = true;
                    record.state = JobState::Running;
                    mark_execution_started(&self.shared, record);
                    self.shared.note_order(record);
                }
                // Somebody else claimed it between the two locks.
                _ => return,
            }
        }

        let shared = Arc::clone(&self.shared);
        spawn_job(shared, id, run_job);
    }
}

impl Drop for Engine {
    /// Ask every job to stop, **without deciding anything about it**.
    ///
    /// Workers hold their own `Arc<Shared>`, so they finish the item they are
    /// on and exit rather than being killed mid-write — which is what keeps a
    /// dropped engine from leaving a staging artefact behind. Interrupting them
    /// is what makes that "the item they are on" rather than "the whole plan".
    ///
    /// It *cancelled* until FINDING-8, and that was wrong in a way that cost
    /// work. A process ending and a user cancelling are different facts:
    /// `Cancelled` is terminal and durable by design (FINDING-6), so a shutdown
    /// that spelled itself that way journalled a decision nobody made. The job
    /// then came back terminal, `queue recover` would never mention it, nothing
    /// could resume it — and `quickthorn-cli copy --queue DIR` without `--wait`, the
    /// fire-and-forget half of the CLI's own spec, therefore returned exit 0 and
    /// a job id for work that had been destroyed on the way out. Abandoning
    /// writes nothing, so the next open finds an unfinished job and puts it back
    /// as `Queued`, which is exactly what recovery is for.
    fn drop(&mut self) {
        for record in lock(&self.shared.jobs).values() {
            record.control.abandon();
        }
    }
}

/// Scan identities remain separate from items that the partial plan contains.
fn scan_pending_failures(
    plan: &crate::Plan,
    policy: quickthorn_api::ErrorPolicy,
) -> (BTreeMap<FailureIdentity, PendingFailure>, Vec<VPath>) {
    if policy != quickthorn_api::ErrorPolicy::Ask {
        return (BTreeMap::new(), Vec::new());
    }
    plan.scan_errors()
        .iter()
        .enumerate()
        .map(|(ordinal, error)| {
            let identity = FailureIdentity::Scan { ordinal };
            let failure = PendingFailure {
                evidence: Some(crate::FailureEvidence::scan(&error.error)),
                decisions: None,
                retry_proof: RetryProof::Unknown,
                attempt_announced_bytes: 0,
                retry_requested: false,
                identity,
                source: Some(error.path.display()),
                target: error.path.display(),
                reason: error.error.to_string(),
                verify_error: None,
                trash_failure: None,
                scan_coverage: Vec::new(),
                scan_coverage_total: 0,
                effects: Vec::new(),
                unavailable_reasons: Vec::new(),
            };
            ((failure.identity.clone(), failure), error.path.clone())
        })
        .unzip()
}

fn unavailable(reason: &str) -> DecisionAvailability {
    DecisionAvailability::Unavailable {
        reason: reason.to_owned(),
    }
}

fn require_available(availability: DecisionAvailability) -> Result<()> {
    match availability {
        DecisionAvailability::Available => Ok(()),
        DecisionAvailability::Unavailable { reason } => {
            Err(OpsError::InvalidRequest { message: reason })
        }
    }
}

fn collision_item(record: &JobRecord) -> Result<(usize, &PlanItem)> {
    let index = record.parked_index.unwrap_or(record.cursor);
    let item = record
        .items
        .get(index)
        .filter(|item| {
            index >= record.cursor
                && !record.finished_ahead.contains(&index)
                && record.parked_on.as_ref().is_some_and(|parked| {
                    parked.target == item.target().display()
                        && parked.source == item.source().map(|source| source.display())
                })
        })
        .ok_or_else(|| OpsError::InvalidRequest {
            message: "the exact parked collision item is unavailable".into(),
        })?;
    Ok((index, item))
}

fn conflict_availability(
    record: &JobRecord,
    index: usize,
    decision: Option<ConflictDecision>,
) -> DecisionAvailability {
    use crate::ItemAction;
    let Some(item) = record.items.get(index) else {
        return unavailable("the collision item is unavailable");
    };
    if !matches!(
        item.action(),
        ItemAction::CopyFile
            | ItemAction::MoveEntry
            | ItemAction::CreateLink { .. }
            | ItemAction::CreateFile
            | ItemAction::CreateDir
            | ItemAction::EnsureDir
            | ItemAction::PackMember
            | ItemAction::SplitPart
            | ItemAction::SplitManifest
            | ItemAction::CombineFiles
            | ItemAction::TrashRestore
    ) {
        return unavailable("this operation has no destination collision answer");
    }
    if matches!(item.action(), ItemAction::CreateLink { .. })
        && matches!(
            decision,
            Some(ConflictDecision::Overwrite | ConflictDecision::OverwriteOlder)
        )
    {
        return unavailable("Creating links never overwrites an existing entry");
    }
    if item.action() == ItemAction::TrashRestore {
        if matches!(
            decision,
            Some(ConflictDecision::Overwrite | ConflictDecision::OverwriteOlder)
        ) {
            return unavailable("Restoring from Trash never overwrites an existing entry");
        }
        if matches!(decision, None | Some(ConflictDecision::Rename)) {
            let has_parent = item.trash_restore_payload().is_some_and(|payload| {
                payload.destination_dir.is_some()
                    || payload
                        .item
                        .proof
                        .original_path()
                        .and_then(|p| {
                            p.parent()
                                .filter(|parent| !parent.as_os_str().is_empty())
                                .map(|_| ())
                        })
                        .is_some()
            });
            if !has_parent {
                return unavailable("item has no parent folder to restore under another name");
            }
        }
        return DecisionAvailability::Available;
    }
    if matches!(decision, None | Some(ConflictDecision::Rename)) {
        if item.target().segments().is_empty() {
            return unavailable("a provider root cannot be renamed by a collision answer");
        }
        if internal_move_stage(record, index) {
            return unavailable(
                "an internal multi-rename staging destination is the source of a later move",
            );
        }
        if decision == Some(ConflictDecision::Rename)
            && item.action().makes_directory()
            && record.items[index + 1..].iter().any(|later| {
                later.target().segments().len() > item.target().segments().len()
                    && later
                        .target()
                        .segments()
                        .starts_with(item.target().segments())
            })
        {
            return unavailable("derived Rename cannot retarget this directory's planned descendants; supply a name instead");
        }
    }
    if matches!(
        decision,
        Some(ConflictDecision::Overwrite | ConflictDecision::OverwriteOlder)
    ) && record
        .parked_on
        .as_ref()
        .is_some_and(|parked| parked.collision.existing == quickthorn_vfs::FileType::Dir)
    {
        return unavailable("this operation cannot replace an existing directory");
    }
    if decision == Some(ConflictDecision::OverwriteOlder) {
        let comparable = matches!(item.action(), ItemAction::CopyFile | ItemAction::MoveEntry)
            && record.parked_on.as_ref().is_some_and(|parked| {
                let facts = &parked.collision;
                [&facts.incoming, &facts.observed].into_iter().all(|side| {
                    side.as_ref().is_some_and(|side| {
                        side.kind == quickthorn_api::FileInformationKind::File
                            && side.modified.is_some()
                    })
                })
            });
        if !comparable {
            return unavailable("Overwrite older needs modification times for two regular files");
        }
    }
    DecisionAvailability::Available
}

fn internal_move_stage(record: &JobRecord, index: usize) -> bool {
    if !matches!(record.spec.request, JobRequest::MultiRename { .. }) {
        return false;
    }
    if let Some(deps) = &record.multi_rename_deps {
        if deps.items_len == record.items.len() {
            return deps.internal_stage_indices.contains(&index);
        }
    }
    record.items.get(index).is_some_and(|item| {
        item.action() == crate::ItemAction::MoveEntry
            && record.items[index + 1..].iter().any(|later| {
                later.action() == crate::ItemAction::MoveEntry
                    && later.source() == Some(item.target())
            })
    })
}

fn conflict_decisions(record: &JobRecord, index: usize) -> ConflictDecisions {
    ConflictDecisions {
        overwrite: conflict_availability(record, index, Some(ConflictDecision::Overwrite)),
        overwrite_older: Some(conflict_availability(
            record,
            index,
            Some(ConflictDecision::OverwriteOlder),
        )),
        skip: conflict_availability(record, index, Some(ConflictDecision::Skip)),
        rename: conflict_availability(record, index, Some(ConflictDecision::Rename)),
        fail: conflict_availability(record, index, Some(ConflictDecision::Fail)),
        supplied_name: conflict_availability(record, index, None),
    }
}

fn failure_availability(
    failure: &PendingFailure,
    items: &[PlanItem],
    decision: quickthorn_api::FailureDecision,
) -> DecisionAvailability {
    if decision != quickthorn_api::FailureDecision::Retry || retry_available(failure, items) {
        return DecisionAvailability::Available;
    }
    match failure.identity {
        FailureIdentity::Scan { .. } => unavailable("Quickthorn stopped while reading the files. Start the job again instead."),
        FailureIdentity::Item { index, .. } if items.get(index).is_some_and(|item| item.action() == crate::ItemAction::Remove) => {
            unavailable("Part of it may already be deleted, so Quickthorn will not repeat the deletion on its own. Check what is left.")
        }
        _ => unavailable("Part of this step may already be done, so Quickthorn will not repeat it on its own. Check the destination, then start the job again."),
    }
}

fn failure_decisions(failure: &PendingFailure, items: &[PlanItem]) -> FailureDecisions {
    use quickthorn_api::FailureDecision;
    FailureDecisions {
        retry_elevated: None,
        retry: failure_availability(failure, items, FailureDecision::Retry),
        skip: failure_availability(failure, items, FailureDecision::Skip),
        skip_all: failure_availability(failure, items, FailureDecision::SkipAll),
        abort: failure_availability(failure, items, FailureDecision::Abort),
    }
}

pub(crate) fn retry_available(failure: &PendingFailure, items: &[PlanItem]) -> bool {
    let FailureIdentity::Item { index, end } = failure.identity else {
        return false;
    };
    failure.retry_proof != RetryProof::Unknown
        && failure.effects.is_empty()
        && failure.unavailable_reasons.is_empty()
        && items.get(index).is_some_and(|item| {
            let shape = match item.action() {
                crate::ItemAction::PackMember => end == pack_batch_end(items, index),
                crate::ItemAction::CopyFile
                | crate::ItemAction::CreateFile
                | crate::ItemAction::SplitPart
                | crate::ItemAction::SplitManifest
                | crate::ItemAction::CombineFiles => {
                    end == index + 1 && failure.scan_coverage.is_empty()
                }
                crate::ItemAction::MoveEntry => {
                    end == index + 1 && failure.retry_proof == RetryProof::BeforeMutation
                }
                crate::ItemAction::CreateDir
                | crate::ItemAction::EnsureDir
                | crate::ItemAction::Trash
                | crate::ItemAction::TrashRestore
                | crate::ItemAction::TrashPurge
                | crate::ItemAction::SetAttributes => {
                    end == index + 1 && failure.retry_proof == RetryProof::BeforeMutation
                }
                _ => false,
            };
            shape
                && item.target().display() == failure.target
                && item.source().map(|path| path.display()) == failure.source
        })
}

fn finalize_pending_failure(
    shared: &Arc<Shared>,
    record: &mut JobRecord,
    failure: &PendingFailure,
) {
    let error = failure
        .verify_error
        .clone()
        .map(|failure| failure.kind.into_error())
        .unwrap_or_else(|| VfsError::Other {
            message: failure.reason.clone(),
        });
    match failure.identity {
        FailureIdentity::Scan { ordinal } => record.failures.push(JobFailure {
            evidence: failure.evidence.clone(),
            source: None,
            target: record.pending_scan_paths.get(ordinal).cloned(),
            error,
            trash_failure: failure.trash_failure,
        }),
        FailureIdentity::Item { index, end } => {
            let members = record.items[index..end].to_vec();
            let policy = record.spec.error_policy;
            Arc::make_mut(&mut record.spec).error_policy = quickthorn_api::ErrorPolicy::Continue;
            settle_failure(
                shared,
                record,
                index,
                &members,
                end - index,
                is_file_item(&members[0]),
                error,
                failure.trash_failure,
                JobUndoFacts::default(),
                &mut Settled::default(),
                true,
                EvidenceSource::Parked(failure.evidence.clone()),
            );
            Arc::make_mut(&mut record.spec).error_policy = policy;
        }
    }
}

/// Run storage planning outside queue, submission and workspace locks. A
/// cancelled/abandoned request can never reach its first mutation after scan.
fn prepare_deferred_plan(shared: &Arc<Shared>, id: u64) -> bool {
    let pending = {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return false;
        };
        if !record.needs_scan {
            return true;
        }
        if record.control.state() == ControlState::Run {
            Some((record.spec.clone(), record.control.clone()))
        } else {
            None
        }
    };
    let Some((spec, control)) = pending else {
        finish(shared, id);
        return false;
    };
    // Pause/cancel land mid-walk: scanning a large tree takes minutes, and the
    // partial plan a stopped scan returns is discarded below.
    let stop = || control.state() != ControlState::Run;
    let scanned = if matches!(spec.request, JobRequest::Unpack { .. }) {
        crate::unpack::scan_with_access(&*shared.provider, &spec.request, &stop, &|path| {
            archive_password::access(shared, id, path)
        })
    } else {
        crate::plan::scan_until_sync(&*shared.provider, &spec, &stop)
    };
    // Cancellation wins over a scan error and cannot be lost while storage
    // was blocked. Paused/abandoned jobs retain pending intent for resumption.
    let running = lock(&shared.jobs)
        .get(&id)
        .is_some_and(|record| record.control.state() == ControlState::Run);
    if !running {
        finish(shared, id);
        return false;
    }
    let skipped = |error: &VfsError| archive_password::error_is_skipped(shared, id, error);
    let question = match &scanned {
        Err(OpsError::Vfs(error)) if !skipped(error) => archive_password::Question::read(error),
        Ok(plan) => plan
            .scan_errors()
            .iter()
            .filter(|entry| !skipped(&entry.error))
            .find_map(|entry| archive_password::Question::read(&entry.error)),
        _ => None,
    };
    if let Some(question) = question {
        if let Err(error) = archive_password::park(shared, id, question, 0) {
            fail_job(shared, id, &error);
        }
        return false;
    }
    let mut plan = match scanned {
        Ok(plan) => plan,
        Err(OpsError::Vfs(error)) if skipped(&error) => {
            let item = archive_password::Question::read(&error)
                .map(|question| PlanItem::skip_encrypted_archive(question.path));
            crate::Plan::new(item.into_iter().collect(), Vec::new())
        }

        Err(error) => {
            let _ = journal_terminal(shared, id, JobState::Failed);
            fail_job(shared, id, &error);
            return false;
        }
    };
    plan.record_encrypted_scan_skips(skipped);
    let written = {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return false;
        };
        // Take the journal lock while the current limit is known. A limit
        // change must follow this plan write or be included in its request.
        let mut journal = lock(&shared.journal);
        let current_spec = record.spec.clone();
        drop(jobs);
        journal.as_mut().map_or(Ok(()), |journal| {
            journal.submitted_deferred(JobId::new(id), &current_spec, Some(&plan))
        })
    };
    if let Err(error) = written {
        fail_job(shared, id, &error);
        return false;
    }
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return false;
        };
        record.filter_counts = plan.filter_counts();
        record.progress.items_total = plan.item_count();
        record.progress.bytes_total = plan.total_bytes();
        record.files_total = count_file_items(plan.items());
        (record.pending_failures, record.pending_scan_paths) =
            scan_pending_failures(&plan, spec.error_policy);
        record.failures = plan
            .scan_errors()
            .iter()
            .filter(|_| spec.error_policy != quickthorn_api::ErrorPolicy::Ask)
            .map(JobFailure::from)
            .collect();
        record.items = plan.take_items();
        record.needs_scan = false;
        shared.touch(&mut jobs, id)
    };
    if let Some(event) = event {
        (shared.sink)(event);
    }
    true
}

/// Per-job cache of mount-fenced storage identity and per-parent capabilities.
///
/// Re-checks [`validated_provider_identity`] when `provider.routing_revision()`
/// advances (always outside `shared.jobs`), and caches `capabilities_at` by
/// parent directory under the same routing revision so bulk copies/deletes do
/// not probe every mounted drive and walk every ancestor folder per file.
struct JobExecutionCache {
    has_journal: bool,
    identity: Mutex<(
        u64,
        std::result::Result<ProviderIdentity, ProviderIdentityIssue>,
    )>,
    parent_caps: Mutex<(
        u64,
        HashMap<quickthorn_vfs::VPath, quickthorn_vfs::Capabilities>,
    )>,
    local_zip_indices: HashMap<quickthorn_vfs::VPath, Arc<quickthorn_vfs::LocalZipUnpackIndex>>,
}

impl JobExecutionCache {
    fn new(shared: &Shared, request: Option<&JobRequest>) -> Self {
        let has_journal = lock(&shared.journal).is_some();
        let revision = shared.provider.routing_revision();
        let identity = validated_provider_identity(shared);
        let local_zip_indices =
            engine_unpack::build_parallel_zip_indices(shared.provider.as_ref(), request);
        Self {
            has_journal,
            identity: Mutex::new((revision, identity)),
            parent_caps: Mutex::new((revision, HashMap::new())),
            local_zip_indices,
        }
    }

    fn local_zip_index(
        &self,
        archive: &quickthorn_vfs::VPath,
    ) -> Option<&Arc<quickthorn_vfs::LocalZipUnpackIndex>> {
        self.local_zip_indices.get(archive)
    }

    fn validated_identity(
        &self,
        shared: &Shared,
    ) -> std::result::Result<ProviderIdentity, ProviderIdentityIssue> {
        let revision = shared.provider.routing_revision();
        {
            let guard = lock(&self.identity);
            if guard.0 == revision {
                return guard.1.clone();
            }
        }
        let fresh = validated_provider_identity(shared);
        let mut guard = lock(&self.identity);
        if guard.0 != revision {
            *guard = (revision, fresh.clone());
        }
        fresh
    }

    fn capabilities_at(
        &self,
        shared: &Shared,
        target: &quickthorn_vfs::VPath,
    ) -> quickthorn_vfs::Result<quickthorn_vfs::Capabilities> {
        let revision = shared.provider.routing_revision();
        let segments = target.segments();
        let parent = quickthorn_vfs::VPath::from_segments(
            segments[..segments.len().saturating_sub(1)].to_vec(),
        );
        {
            let guard = lock(&self.parent_caps);
            if guard.0 == revision {
                if let Some(caps) = guard.1.get(&parent) {
                    return Ok(*caps);
                }
            }
        }
        let caps = shared.provider.capabilities_at(target)?;
        let mut guard = lock(&self.parent_caps);
        if guard.0 != revision {
            guard.0 = revision;
            guard.1.clear();
        }
        // Only cache once the path's parent chain is settled (avoid caching a
        // transient `strong_mutation_proof == false` before a parent folder exists).
        if caps.strong_mutation_proof || !shared.provider.capabilities().strong_mutation_proof {
            guard.1.insert(parent, caps);
        }
        Ok(caps)
    }
}

/// One job's worker.
/// Run a job on its own thread. A panic there fails the job: left "Running",
/// it would never settle and would hold its place in the queue for ever (F8).
/// The journal gets no final record, so the next start offers to resume it.
fn spawn_job(shared: Arc<Shared>, id: u64, run: fn(Arc<Shared>, u64)) {
    thread::spawn(move || {
        let job = std::panic::AssertUnwindSafe(|| run(Arc::clone(&shared), id));
        if std::panic::catch_unwind(job).is_ok() {
            return;
        }
        let unsettled = lock(&shared.jobs)
            .get(&id)
            .is_some_and(|record| record.state == JobState::Running);
        if unsettled {
            fail_job(
                &shared,
                id,
                &OpsError::Vfs(VfsError::Other {
                    message: "Quickthorn hit an internal error and stopped this job".to_owned(),
                }),
            );
        } else {
            start_next(&shared);
        }
    });
}

fn run_job(shared: Arc<Shared>, id: u64) {
    if let Some(question) = archive_password::require_create_password(&shared, id) {
        if let Err(error) = archive_password::park(&shared, id, question, 0) {
            fail_job(&shared, id, &error);
        }
        return;
    }
    if let Err(error) = archive_password::restore_mounts(&shared, id) {
        if let Some(question) = archive_password::Question::read(&error) {
            if let Err(error) = archive_password::park(&shared, id, question, 0) {
                fail_job(&shared, id, &error);
            }
        } else {
            let _ = journal_terminal(&shared, id, JobState::Failed);
            fail_job(&shared, id, &error.into());
        }
        return;
    }
    if !prepare_deferred_plan(&shared, id) {
        return;
    }

    if lock(&shared.jobs).get(&id).is_some_and(|r| {
        r.pending_failures.values().any(|f| !f.retry_requested)
            && !r.pending_failures.values().any(|f| f.retry_requested)
    }) {
        match publish_stop(&shared, id, None, false) {
            Ok(event) => {
                let superseded = mark_stopped(&shared, id);
                if let (false, Some(event)) = (superseded, event) {
                    (shared.sink)(event);
                }
                shared.changed.notify_all();
            }
            Err(error) => fail_job(&shared, id, &error),
        }
        return;
    }

    if lock(&shared.jobs)
        .get(&id)
        .is_some_and(|record| record.reverse_items.is_some())
    {
        run_reverse_job(shared, id);
        return;
    }
    // Stable for this worker while `routing_revision` holds. Any mount change
    // bumps `routing_revision` and forces a fresh validation outside the jobs
    // lock, avoiding probing every mounted drive twice per file.
    let job_request = lock(&shared.jobs)
        .get(&id)
        .map(|record| record.spec.request.clone());
    let cache = Arc::new(JobExecutionCache::new(&shared, job_request.as_ref()));
    let durable_undo_provider = cache.has_journal && cache.validated_identity(&shared).is_ok();
    let mut workers = crate::workers::JobWorkers::default();
    let mut streams = engine_unpack::ItemStreams::default();
    loop {
        // Drained sibling failures remain parked while the explicitly chosen
        // retry alone runs. They must be answered before normal dispatch.
        let waiting = lock(&shared.jobs).get(&id).is_some_and(|record| {
            record.pending_failures.values().any(|f| !f.retry_requested)
                && !record.pending_failures.values().any(|f| f.retry_requested)
        });
        if waiting {
            match publish_stop(&shared, id, None, false) {
                Ok(event) => {
                    let superseded = mark_stopped(&shared, id);
                    if let (false, Some(event)) = (superseded, event) {
                        (shared.sink)(event);
                    }
                    shared.changed.notify_all();
                }
                Err(error) => fail_job(&shared, id, &error),
            }
            return;
        }
        // Take the next step and the control state together, then release the
        // lock: executing an item can take minutes, and holding the queue lock
        // across it would make every query wait for a copy.
        let taken = {
            let mut jobs = lock(&shared.jobs);
            let Some(record) = jobs.get_mut(&id) else {
                return;
            };
            match record.control.state() {
                ControlState::Run => {
                    skip_finished_ahead(record);
                    let cursor = record.cursor;
                    if record.named_once.is_some_and(|decided| {
                        decided < cursor
                            || decided >= record.items.len()
                            || record.finished_ahead.contains(&decided)
                    }) {
                        record.named_once = None;
                    }
                    // A decision whose item is already complete has nothing
                    // left to answer.
                    if let Some((decided, _)) = record.once {
                        if decided < cursor
                            || decided >= record.items.len()
                            || record.finished_ahead.contains(&decided)
                        {
                            record.once = None;
                        }
                    }
                    let retry = record
                        .pending_failures
                        .values()
                        .find(|f| f.retry_requested)
                        .and_then(|f| match f.identity {
                            FailureIdentity::Item { index, end } => Some((index, end)),
                            _ => None,
                        });
                    if let Some((index, end)) = retry {
                        Some(Step::Serial {
                            members: record.items[index..end].to_vec(),
                            policy: effective_policy(record, index),
                            index,
                        })
                    } else if cursor >= record.items.len() {
                        None
                    } else if let Some(decided) = record.named_once {
                        let end = pack_batch_end(&record.items, decided);
                        Some(Step::Serial {
                            members: record.items[decided..end].to_vec(),
                            policy: ConflictPolicy::Ask,
                            index: decided,
                        })
                    } else if let Some((decided, _)) = record.once {
                        // The item a one-shot decision answers runs alone and
                        // first — before any lower item still unfinished (one
                        // a pause interrupted in the batch that parked), which
                        // must never receive another item's decision.
                        let end = pack_batch_end(&record.items, decided);
                        Some(Step::Serial {
                            members: record.items[decided..end].to_vec(),
                            policy: effective_policy(record, decided),
                            index: decided,
                        })
                    } else {
                        let policy = effective_policy(record, cursor);
                        if let Some(items) = skip_batch(record, cursor) {
                            Some(Step::Skips {
                                items,
                                index: cursor,
                            })
                        } else {
                            match parallel_batch(&shared, record, cursor, &cache) {
                                Some(first) => Some(
                                    copies_beside_removals(&shared, record, &first, &cache)
                                        .map_or_else(
                                            || Step::Batch(ItemBatch::take(record, first, policy)),
                                            |(removals, copies)| Step::MoveAcross {
                                                removals: removals
                                                    .into_iter()
                                                    .map(|run| ItemBatch::take(record, run, policy))
                                                    .collect(),
                                                copies: ItemBatch::take(record, copies, policy),
                                            },
                                        ),
                                ),
                                None => match trash_group(record, cursor) {
                                    Some(indices) => Some(Step::TrashGroup {
                                        items: indices
                                            .iter()
                                            .map(|&index| record.items[index].clone())
                                            .collect(),
                                        indices,
                                        policy,
                                    }),
                                    None => match trash_purge_group(record, cursor) {
                                        Some(indices) => Some(Step::TrashPurgeGroup {
                                            items: indices
                                                .iter()
                                                .map(|&index| record.items[index].clone())
                                                .collect(),
                                            indices,
                                            policy,
                                        }),
                                        None => {
                                            let end = pack_batch_end(&record.items, cursor);
                                            Some(Step::Serial {
                                                members: record.items[cursor..end].to_vec(),
                                                policy,
                                                index: cursor,
                                            })
                                        }
                                    },
                                },
                            }
                        }
                    }
                }
                _ => None,
            }
        };

        let keep_going = match taken {
            None => {
                // An unpacked folder can be renamed once the job says it is done.
                drop(streams);
                finish(&shared, id);
                return;
            }
            Some(Step::Skips { items, index }) => skip_step(
                &shared,
                id,
                &items,
                index,
                durable_undo_provider,
                &cache,
                &mut streams,
            ),
            Some(Step::Serial {
                members,
                policy,
                index,
            }) => serial_step(
                &shared,
                id,
                &members,
                policy,
                index,
                durable_undo_provider,
                &cache,
                &mut streams,
            ),
            Some(Step::Batch(batch)) => {
                let end = batch_step(
                    &mut workers,
                    &shared,
                    id,
                    batch,
                    durable_undo_provider,
                    &cache,
                );
                conclude_batch(&shared, id, end)
            }
            Some(Step::MoveAcross { removals, copies }) => {
                let end = move_across_step(
                    &mut workers,
                    &shared,
                    id,
                    removals,
                    copies,
                    durable_undo_provider,
                    &cache,
                );
                conclude_batch(&shared, id, end)
            }
            Some(Step::TrashGroup {
                indices,
                items,
                policy,
            }) => trash_group_step(&shared, id, &indices, &items, policy, &cache),
            Some(Step::TrashPurgeGroup {
                indices,
                items,
                policy,
            }) => trash_purge_group_step(&shared, id, &indices, &items, policy, &cache),
        };
        if !read_only::goes_on(&shared, id, keep_going) {
            return;
        }
    }
}

/// What `run_job` does next: one barrier item (or one pack batch) alone, or a
/// run of independent small items concurrently (design D6).
enum Step {
    Skips {
        items: Vec<PlanItem>,
        index: usize,
    },
    Serial {
        /// The item at `index` — and, for a pack batch, every consecutive
        /// member sharing its archive target.
        members: Vec<PlanItem>,
        policy: ConflictPolicy,
        /// The cursor, or the item a one-shot decision answers.
        index: usize,
    },
    Batch(ItemBatch),
    /// Removals on one drive beside copies to another (see
    /// [`move_across_step`]).
    MoveAcross {
        removals: Vec<ItemBatch>,
        copies: ItemBatch,
    },
    /// Consecutive trash items handed to the OS trash in one call (see
    /// [`trash_group`]).
    TrashGroup {
        /// Plan indices, ascending, none of them finished ahead.
        indices: Vec<usize>,
        /// `items[n]` is the plan item at `indices[n]`.
        items: Vec<PlanItem>,
        policy: ConflictPolicy,
    },
    /// Consecutive trash-purge items handed to the OS trash in one call (see
    /// [`trash_purge_group`]).
    TrashPurgeGroup {
        /// Plan indices, ascending, none of them finished ahead.
        indices: Vec<usize>,
        /// `items[n]` is the plan item at `indices[n]`.
        items: Vec<PlanItem>,
        policy: ConflictPolicy,
    },
}

struct ItemBatch {
    /// Plan indices, ascending, none of them finished ahead.
    indices: Vec<usize>,
    /// `items[n]` is the plan item at `indices[n]`.
    items: Vec<PlanItem>,
    width: usize,
    policy: ConflictPolicy,
    /// Set to start no more of its items.
    halt: Arc<AtomicBool>,
    /// Removals that [`move_across_step`] runs beside copies.
    beside_copies: bool,
}

/// The plan indices of a batch and how many of them run at once.
type BatchRun = (Vec<usize>, usize);

impl ItemBatch {
    fn take(record: &JobRecord, (indices, width): BatchRun, policy: ConflictPolicy) -> Self {
        Self {
            items: indices
                .iter()
                .map(|&index| record.items[index].clone())
                .collect(),
            indices,
            width,
            policy,
            halt: Arc::default(),
            beside_copies: false,
        }
    }
}

/// When `first` removes moved originals: the removal batches from there on and
/// the copies that follow them, if [`move_across_step`] can run them together.
fn copies_beside_removals(
    shared: &Shared,
    record: &JobRecord,
    first: &BatchRun,
    cache: &JobExecutionCache,
) -> Option<(Vec<BatchRun>, BatchRun)> {
    let mut removals = vec![first.clone()];
    loop {
        let (last, _) = removals.last()?;
        if !removes_moved_source(record, record.items.get(*last.last()?)?) {
            return None;
        }
        let next = (last.last()? + 1..record.items.len())
            .find(|index| !record.finished_ahead.contains(index))?;
        let kind = batch_kind(record, record.items.get(next)?)?;
        let run = parallel_batch(shared, record, next, cache);
        match kind {
            BatchKind::RemoveFile | BatchKind::RemoveDir => {
                removals.push(run.unwrap_or_else(|| (vec![next], 1)));
            }
            BatchKind::FileWork => return Some((removals, run?)),
            BatchKind::Move | BatchKind::EnsureDir => return None,
        }
    }
}

/// Only planned collisions can bypass the normal copy attempt. Recovered
/// in-flight items must first recognise their own publication in the runner.
fn skip_batch(record: &JobRecord, cursor: usize) -> Option<Vec<PlanItem>> {
    if effective_policy(record, cursor) != ConflictPolicy::Skip {
        return None;
    }
    let items: Vec<_> = record
        .items
        .iter()
        .enumerate()
        .skip(cursor)
        .take(MAX_BATCH_ITEMS)
        .take_while(|(index, item)| {
            !record.finished_ahead.contains(index)
                && !record.recovered_in_flight.contains(index)
                && !item.is_guarded()
                && item.action() == crate::ItemAction::CopyFile
                && item.collision().is_some()
                && !item.has_named_target()
        })
        .map(|(_, item)| item.clone())
        .collect();
    (!items.is_empty()).then_some(items)
}

/// Confirm outside the jobs lock. This path performs no filesystem mutation,
/// so it needs no staging tag. Uncertain/absent collisions retain the runner's
/// normal checks and durability fences. Publish only after the group is durable.
fn skip_step(
    shared: &Arc<Shared>,
    id: u64,
    items: &[PlanItem],
    start: usize,
    durable_undo_provider: bool,
    cache: &Arc<JobExecutionCache>,
    streams: &mut engine_unpack::ItemStreams,
) -> bool {
    let control = match lock(&shared.jobs).get(&id) {
        Some(r) => r.control.clone(),
        None => return false,
    };
    let mut count = 0;
    for item in items {
        if control.state() != ControlState::Run
            || !crate::runner::confirmed_collision(&*shared.provider, item.target())
        {
            break;
        }
        count += 1;
    }
    if count == 0 {
        if control.state() != ControlState::Run {
            finish(shared, id);
            return false;
        }
        return serial_step(
            shared,
            id,
            &items[..1],
            ConflictPolicy::Skip,
            start,
            durable_undo_provider,
            cache,
            streams,
        );
    }
    let indices: Vec<_> = (start..start + count).collect();
    if let Err(error) = journal_write(shared, |journal| {
        journal.finished_skips(JobId::new(id), &indices)
    }) {
        fail_job(shared, id, &error);
        return false;
    }
    let identity = cache.validated_identity(shared);
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return false;
        };
        for (offset, item) in items[..count].iter().enumerate() {
            checkpoint_item(
                shared,
                record,
                start + offset,
                std::slice::from_ref(item),
                Executed::Skipped,
                0,
                &identity,
            );
        }
        evict_global_outcomes(shared, &mut jobs);
        shared.touch(&mut jobs, id)
    };
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    true
}

/// Most trash or trash-purge items one OS trash call takes. Large enough to
/// amortize per-batch journal fsyncs, quota checks, and shell notifications,
/// while keeping progress updates and Pause/Cancel responsive.
const TRASH_GROUP_ITEMS: usize = 512;

/// The run of trash items starting at `cursor` worth one grouped OS trash
/// call: consecutive unguarded [`crate::ItemAction::Trash`] items (stepping
/// over items finished ahead), capped at [`TRASH_GROUP_ITEMS`]. `None` when
/// shorter than two. An item in flight at recovery ends the run: it runs
/// alone so its own already-happened check (F25) applies.
fn trash_group(record: &JobRecord, cursor: usize) -> Option<Vec<usize>> {
    let mut indices = Vec::new();
    let mut index = cursor;
    while index < record.items.len() && indices.len() < TRASH_GROUP_ITEMS {
        if record.finished_ahead.contains(&index) {
            index += 1;
            continue;
        }
        let item = &record.items[index];
        if item.action() != crate::ItemAction::Trash
            || item.is_guarded()
            || record.recovered_in_flight.contains(&index)
        {
            break;
        }
        indices.push(index);
        index += 1;
    }
    (indices.len() >= 2).then_some(indices)
}

/// The run of consecutive unguarded [`crate::ItemAction::TrashPurge`] items
/// starting at `cursor` (capped at [`TRASH_GROUP_ITEMS`]). `None` when shorter
/// than two.
fn trash_purge_group(record: &JobRecord, cursor: usize) -> Option<Vec<usize>> {
    let mut indices = Vec::new();
    let mut index = cursor;
    while index < record.items.len() && indices.len() < TRASH_GROUP_ITEMS {
        if record.finished_ahead.contains(&index) {
            index += 1;
            continue;
        }
        let item = &record.items[index];
        if item.action() != crate::ItemAction::TrashPurge
            || item.is_guarded()
            || record.recovered_in_flight.contains(&index)
        {
            break;
        }
        indices.push(index);
        index += 1;
    }
    (indices.len() >= 2).then_some(indices)
}

/// Largest copy a batch runs concurrently (design D6). Anything bigger runs
/// alone: it would hold the batch open long after its siblings drained, and
/// its own throughput does not need company.
const MAX_BATCH_COPY_BYTES: u64 = 16 * 1024 * 1024;

/// Most items one copy/move/mkdir batch takes — the bound on how many staging
/// records one durable write covers and on how long a batch can keep a later
/// barrier waiting.
const MAX_BATCH_ITEMS: usize = 1024;

/// Most items one permanent-delete, copy, or move batch takes. Amortizes
/// `starting_batch` journal fsyncs across large trees and lets copy batches
/// span multiple sibling directories for disjoint NTFS worker scheduling.
const MAX_DELETE_BATCH_ITEMS: usize = 4096;
pub(crate) const MAX_COPY_BATCH_ITEMS: usize = 4096;
const MAX_MOVE_BATCH_ITEMS: usize = 4096;

/// Maximum leaf deletions executed per worker slice inside [`delete_batch_step`].
const DELETE_SLICE_MAX: usize = 256;

/// How many threads change folders at once on Windows, to begin with. NTFS keeps
/// one `$Mft`/`$LogFile` per drive: three at once is fastest for renames and
/// deletes spread over many folders, and a fourth can make them take twice as
/// long. Copies also read and have their bytes scanned, and gain from a fourth.
/// Long jobs find a better number themselves ([`crate::pace`]).
const WINDOWS_CHANGE_WORKERS: usize = 3;
const WINDOWS_COPY_WORKERS: usize = 4;

/// How many workers take the `slices` of a batch that adds, moves or removes
/// small files in `folders` different places.
fn change_pace(
    shared: &Shared,
    kind: BatchKind,
    items: &[PlanItem],
    slices: usize,
    folders: usize,
    width: usize,
) -> crate::pace::Pace {
    use crate::pace::Pace;

    let most = width.min(slices);
    if !cfg!(windows) {
        return Pace::fixed(most);
    }
    let (name, usual) = match kind {
        // One folder has one name index, which only one thread can add to at
        // a time: a second still helps a copy, a third only waits. Two folders
        // already keep all four busy.
        BatchKind::FileWork if folders <= 1 => ("copy into one folder", 2),
        BatchKind::FileWork => ("copy", WINDOWS_COPY_WORKERS),
        BatchKind::Move => ("move", WINDOWS_CHANGE_WORKERS),
        _ => ("delete", WINDOWS_CHANGE_WORKERS),
    };
    let most = most.min(std::thread::available_parallelism().map_or(usual, usize::from));
    let place = |path: &quickthorn_vfs::VPath| {
        use std::hash::{Hash as _, Hasher as _};
        let mut place = std::collections::hash_map::DefaultHasher::new();
        shared.provider.transfer_scope(path).hash(&mut place);
        path.segments().first().hash(&mut place);
        place.finish()
    };
    match items.first() {
        Some(first)
            if most > usual && (folders > WINDOWS_COPY_WORKERS || kind == BatchKind::FileWork) =>
        {
            let to = place(first.target());
            Pace::start((name, first.source().map_or(to, place), to), usual, most)
        }
        _ => Pace::fixed(usual.min(most)),
    }
}

/// Whether most names in the target are taken already. Trying the quick way first
/// is then wasted on a policy that goes on to replace or rename each of them.
struct TakenNames {
    matters: bool,
    most: AtomicBool,
}

/// Whether taken names are replaced in groups, their old files set aside.
fn replaces_in_groups(
    policy: ConflictPolicy,
    caps: Option<quickthorn_vfs::Capabilities>,
    has_journal: bool,
) -> bool {
    has_journal
        && caps.is_some_and(|caps| caps.undo_backup)
        && matches!(
            policy,
            ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder
        )
}

/// The members of a slice that found their name taken, or did not even try.
fn taken_positions<T>(
    tried: &[usize],
    results: Option<&[Option<quickthorn_vfs::Result<T>>]>,
    untried: &[usize],
) -> Vec<usize> {
    let refused = results
        .into_iter()
        .flat_map(|results| tried.iter().zip(results))
        .filter(|(_, result)| matches!(result, Some(Err(VfsError::AlreadyExists { .. }))))
        .map(|(&pos, _)| pos);
    refused.chain(untried.iter().copied()).collect()
}

impl TakenNames {
    fn new(policy: ConflictPolicy) -> Self {
        Self {
            matters: matches!(
                policy,
                ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder | ConflictPolicy::Rename
            ),
            most: AtomicBool::new(false),
        }
    }

    fn most(&self) -> bool {
        self.most.load(Ordering::Relaxed)
    }

    fn count<T>(&self, results: Option<&[Option<quickthorn_vfs::Result<T>>]>) {
        let Some(results) = results.filter(|_| self.matters) else {
            return;
        };
        let taken = results
            .iter()
            .filter(|result| matches!(result, Some(Err(VfsError::AlreadyExists { .. }))))
            .count();
        if taken * 2 > results.len() {
            self.most.store(true, Ordering::Relaxed);
        }
    }
}

/// How many different folders the first items of `slices` go into.
fn folders_of(items: &[PlanItem], slices: &[Vec<usize>]) -> usize {
    slices
        .iter()
        .filter_map(|slice| items.get(*slice.first()?)?.target().segments().split_last())
        .map(|(_, parent)| parent)
        .collect::<HashSet<_>>()
        .len()
}

/// Maximum leaf renames executed per slice inside [`move_batch_step`].
/// Bounded to 64 to match the documented serial move recovery bound.
const MOVE_SLICE_MAX: usize = 64;

/// Homogeneous batch categories allowed to run concurrently in [`batch_step`].
///
/// Keeping batches homogeneous guarantees that directory creation (`EnsureDir`)
/// always completes before file copies inside those directories start, and file
/// deletes always complete before directory removal (`RemoveDir`) starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BatchKind {
    FileWork,
    RemoveFile,
    Move,
    EnsureDir,
    RemoveDir,
}

/// Whether the removal half of a cross-drive tree move may run in a batch:
/// every copy before it is finished and clean, which is all its guard asks
/// (see [`serial_step`]). A removal tied to its own copy, or to a proof of the
/// source, is checked one at a time.
fn removes_moved_source(record: &JobRecord, item: &PlanItem) -> bool {
    item.is_guarded()
        && item.action() == crate::ItemAction::Remove
        && item.expected_source_kind().is_none()
        && !record.spec.transfer_options.verify
        && !record
            .spec
            .transfer_options
            .filter
            .as_ref()
            .is_some_and(crate::TransferFilter::is_active)
        && record.failure_count() == 0
        && record.skipped == 0
}

fn batch_kind(record: &JobRecord, item: &PlanItem) -> Option<BatchKind> {
    if item.is_guarded() && !removes_moved_source(record, item) {
        return None;
    }
    // A taken name is work for a group only where nobody has to be asked.
    let settled = item.collision().is_none()
        || matches!(
            record
                .for_the_rest
                .map_or(record.spec.conflict_policy, ConflictDecision::as_policy),
            ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder
        );
    match item.action() {
        crate::ItemAction::CopyFile if item.bytes() <= MAX_BATCH_COPY_BYTES && settled => {
            Some(BatchKind::FileWork)
        }
        crate::ItemAction::Remove if !item.is_directory_step() => Some(BatchKind::RemoveFile),
        crate::ItemAction::Remove | crate::ItemAction::RemoveEmptySourceDir
            if item.is_directory_step() =>
        {
            Some(BatchKind::RemoveDir)
        }
        crate::ItemAction::EnsureDir if item.collision().is_none() => Some(BatchKind::EnsureDir),
        crate::ItemAction::MoveEntry
            if !record.disable_move_batching
                && !matches!(record.spec.request, JobRequest::MultiRename { .. })
                && settled
                // A folder meeting a folder becomes many steps instead.
                && !item.merges_folder() =>
        {
            Some(BatchKind::Move)
        }
        _ => None,
    }
}

/// Linear-time (`O(depth)` per path) detector for exact or ancestor/descendant
/// overlap among paths in a parallel move or directory batch.
#[derive(Default)]
struct PathOverlapTracker {
    exact: std::collections::HashSet<Vec<u8>>,
    ancestors: std::collections::HashSet<Vec<u8>>,
}

impl PathOverlapTracker {
    fn encode_prefix(
        segments: &[quickthorn_vfs::VfsName],
        len: usize,
        case_insensitive: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for seg in &segments[..len] {
            out.push(0);
            let bytes = seg.as_os_str().as_encoded_bytes();
            if case_insensitive {
                out.extend(bytes.iter().map(u8::to_ascii_lowercase));
            } else {
                out.extend_from_slice(bytes);
            }
        }
        out
    }

    fn conflicts(&self, path: &quickthorn_vfs::VPath, case_insensitive: bool) -> bool {
        let segs = path.segments();
        let full = Self::encode_prefix(segs, segs.len(), case_insensitive);
        if self.exact.contains(&full) || self.ancestors.contains(&full) {
            return true;
        }
        for len in 1..segs.len() {
            if self
                .exact
                .contains(&Self::encode_prefix(segs, len, case_insensitive))
            {
                return true;
            }
        }
        false
    }

    fn insert(&mut self, path: &quickthorn_vfs::VPath, case_insensitive: bool) {
        let segs = path.segments();
        self.exact
            .insert(Self::encode_prefix(segs, segs.len(), case_insensitive));
        for len in 1..segs.len() {
            self.ancestors
                .insert(Self::encode_prefix(segs, len, case_insensitive));
        }
    }

    fn try_add_pair(
        &mut self,
        first: &quickthorn_vfs::VPath,
        second: Option<&quickthorn_vfs::VPath>,
        case_insensitive: bool,
    ) -> bool {
        if self.conflicts(first, case_insensitive) {
            return false;
        }
        if let Some(second) = second {
            if self.conflicts(second, case_insensitive) {
                return false;
            }
            // Reject identical or nested source/target pair.
            let a = Self::encode_prefix(first.segments(), first.segments().len(), case_insensitive);
            let b =
                Self::encode_prefix(second.segments(), second.segments().len(), case_insensitive);
            if a == b {
                return false;
            }
            let min_len = first.segments().len().min(second.segments().len());
            if min_len > 0
                && Self::encode_prefix(first.segments(), min_len, case_insensitive)
                    == Self::encode_prefix(second.segments(), min_len, case_insensitive)
            {
                return false;
            }
            self.insert(first, case_insensitive);
            self.insert(second, case_insensitive);
        } else {
            self.insert(first, case_insensitive);
        }
        true
    }
}

/// The batch starting at `cursor`, if one is worth running: the maximal run of
/// consecutive homogeneous eligible items (stepping over items already finished
/// ahead), capped at [`MAX_BATCH_ITEMS`], and the width to run it at — the
/// smallest width any of its items allows, capped at its length; an item whose
/// width is one ends the run like a barrier. `None` — run the cursor item
/// serially — when the run is shorter than two items, so a provider that
/// reports one executes exactly sequentially.
fn parallel_batch(
    shared: &Shared,
    record: &JobRecord,
    cursor: usize,
    cache: &JobExecutionCache,
) -> Option<(Vec<usize>, usize)> {
    let mut indices = Vec::new();
    let mut width = usize::MAX;
    let mut index = cursor;
    let mut kind: Option<BatchKind> = None;
    let mut overlap = PathOverlapTracker::default();
    let mut case_insensitive = None;
    let mut max_items = MAX_BATCH_ITEMS;
    // Two sources for one name replace each other in the order they were given,
    // and never set the same old file aside twice.
    let replaces = matches!(
        effective_policy(record, cursor),
        ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder
    );
    while index < record.items.len() && indices.len() < max_items {
        if record.finished_ahead.contains(&index) {
            index += 1;
            continue;
        }
        let item = &record.items[index];
        let Some(item_kind) = batch_kind(record, item) else {
            break;
        };
        match kind {
            None => {
                kind = Some(item_kind);
                max_items = match item_kind {
                    BatchKind::RemoveFile | BatchKind::RemoveDir => MAX_DELETE_BATCH_ITEMS,
                    BatchKind::FileWork => MAX_COPY_BATCH_ITEMS,
                    BatchKind::Move => MAX_MOVE_BATCH_ITEMS,
                    BatchKind::EnsureDir => MAX_BATCH_ITEMS,
                };
            }
            Some(expected) if expected != item_kind => break,
            Some(_) => {}
        }
        let item_width =
            engine_unpack::item_width(&*shared.provider, item, &record.spec.request, cache);
        if item_width <= 1 {
            break;
        }
        if matches!(
            item_kind,
            BatchKind::Move | BatchKind::EnsureDir | BatchKind::RemoveDir
        ) || replaces && item_kind == BatchKind::FileWork
        {
            let fold = *case_insensitive
                .get_or_insert_with(|| shared.provider.case_insensitive_names(item.target()));
            let source = item.source().filter(|_| item_kind != BatchKind::FileWork);
            if !overlap.try_add_pair(item.target(), source, fold) {
                break;
            }
        }
        width = width.min(item_width);
        indices.push(index);
        index += 1;
    }
    let width = width.min(indices.len());
    (width >= 2).then_some((indices, width))
}

/// Run one item: journal its staging tag first when `journal_start` (a batch
/// journals its whole batch up front instead), name it in flight, and execute
/// it with no engine lock held. Returns the outcome and the bytes its sink
/// already announced.
///
/// The one per-item preparation both steps use — context, progress sink,
/// backup ownership, proof flag — so serial and batched items cannot drift
/// apart.
#[allow(clippy::too_many_arguments)]
fn run_item(
    shared: &Arc<Shared>,
    id: u64,
    index: usize,
    members: &[PlanItem],
    policy: ConflictPolicy,
    control: Control,
    durable_undo_provider: bool,
    journal_start: bool,
    cache: &JobExecutionCache,
    streams: Option<&mut engine_unpack::ItemStreams>,
) -> Result<(Executed, u64)> {
    let item = &members[0];
    let is_pack_member = item.action() == crate::ItemAction::PackMember;
    let pack_selection = if is_pack_member {
        match archive_password::select_pack_members(shared, id, members) {
            Ok(Some(selection)) if selection.members.is_empty() => {
                return Ok((Executed::SkippedEncrypted, 0))
            }
            Ok(selection) => selection,
            Err(error) => return Ok((Executed::Failed(error), 0)),
        }
    } else {
        None
    };
    let execution_members = pack_selection
        .as_ref()
        .map_or(members, |selection| selection.members.as_slice());
    let recovered_source = lock(&shared.jobs).get(&id).and_then(|record| {
        (item.action() == crate::ItemAction::Remove
            && item.is_guarded()
            && !item.is_directory_step()
            && record.spec.transfer_options.verify)
            .then(|| {
                record
                    .recovered_move_sources
                    .as_ref()
                    .map(|proofs| proofs.get(item.target()).copied())
            })
            .flatten()
    });
    let recovered_copy = lock(&shared.jobs).get(&id).and_then(|record| {
        let copy = record.recovered_verified_copies.get(&index)?;
        control.bind_rate(
            &shared.clock,
            &shared.global_rate,
            record.spec.transfer_options.speed_limit,
        );
        Some(copy.clone())
    });
    if let Some(copy) = recovered_copy {
        // Check before recording another attempt. A second crash while
        // checking the old publication must leave the same evidence intact.
        if let Some(outcome) =
            crate::runner::recognise_verified_publication(&*shared.provider, &control, &copy)
        {
            if matches!(outcome, Executed::Done { .. }) {
                remember_move_source(shared, id, item, copy.source_proof);
            }
            return Ok((outcome, 0));
        }
    }
    // The ordering the whole recovery story rests on: the tag is durable
    // *before* the handle that creates the staging artefact exists. Recorded
    // afterwards, there would be a window in which the artefact is on disk
    // and nothing names it — and that window is exactly where a crash lands.
    let tag = staging_tag_for_item(id, index, item);
    if journal_start {
        if let Some(tag) = tag.as_ref() {
            journal_write(shared, |journal| {
                if item.action() == crate::ItemAction::MoveEntry {
                    journal.starting_move(JobId::new(id), index, tag.as_str(), item.target())
                } else {
                    journal.starting(JobId::new(id), index, tag.as_str(), item.target())
                }
            })?;
        }
    }
    // Whether this item's action has any byte stream to observe at all — copy
    // and pack-member reads/writes do; a same-filesystem rename, trash,
    // delete, mkdir and create-file are one syscall with nothing to chunk
    // (`operation-engine` spec's "Rename has no invented throughput"
    // scenario). Computed once per item, not per chunk.
    let streams_bytes = matches!(
        item.action(),
        crate::ItemAction::CopyFile
            | crate::ItemAction::PackMember
            | crate::ItemAction::TestArchive
            | crate::ItemAction::SplitPart
            | crate::ItemAction::CombineFiles
    );
    // A pack batch's sink (`quickthorn_vfs::archive::pack`) reports one running
    // total across every member sharing the archive target, not per member —
    // so the truthful `total` for the track is the whole batch's summed
    // bytes, not `item.bytes()` (which is only the first member's size).
    // Summed once here, off the per-chunk path: `members` is already a
    // materialised slice of this step's plan items, so this costs one bounded
    // iteration per batch, not per chunk.
    //
    // For a single item the size is [`PlanItem::known_bytes`], not `bytes()`:
    // a trash item's `0` is a sentinel for a size the scan never kept, and
    // reporting it here would tell the details dialog a real file is empty —
    // the same lie `FileOutcomeRow` refuses one field over.
    let current_item_total = if is_pack_member {
        WorkTotal::Known(
            execution_members
                .iter()
                .fold(0u64, |sum, member| sum.saturating_add(member.bytes())),
        )
    } else {
        item.known_bytes()
    };
    let scope = (
        shared
            .provider
            .transfer_scope(item.source().unwrap_or(item.target())),
        shared.provider.transfer_scope(item.target()),
    );
    let mut recovered_in_flight = false;
    {
        let mut jobs = lock(&shared.jobs);
        if let Some(record) = jobs.get_mut(&id) {
            if record.sample_scope != Some(scope) {
                record.samples.clear();
                record.sample_scope = Some(scope);
            }
            recovered_in_flight = record.recovered_in_flight.contains(&index);
            record.recovered_verified_copies.remove(&index);
            start_in_flight(
                record,
                index,
                CurrentItem {
                    path: item.target().display(),
                    source: item.source().map(quickthorn_vfs::VPath::display),
                    total: current_item_total,
                    verification: None,
                    transferred: if streams_bytes {
                        WorkTotal::Known(0)
                    } else {
                        WorkTotal::Unknown
                    },
                },
                shared.clock.now(),
                streams_bytes,
            );
        }
    }
    // Whether a completed read of this track means every member's bytes have
    // now been consumed — the read/publish boundary `Phase::Finalizing` must
    // key off for a pack batch (see the `set_finalizing` comment below).
    // `false` for every other action, so the extra comparison below is always
    // skipped for the hot copy path.
    let announced = Arc::new(Mutex::new(0u64));
    let sink = {
        let shared = Arc::clone(shared);
        let announced = Arc::clone(&announced);
        move |bytes: u64| {
            // Small copies settle their measured bytes with the item below.
            // Avoid a second queue lock/update immediately before checkpoint.
            // Pack still needs each read boundary to enter Finalizing truthfully.
            if !is_pack_member && bytes < crate::PROGRESS_STEP {
                return;
            }
            let delta = {
                let mut last = lock(&announced);
                let delta = bytes.saturating_sub(*last);
                // A second copy after a refused publish starts at zero again;
                // count only what goes past the first one (F2).
                *last = bytes.max(*last);
                delta
            };
            let event = {
                let mut jobs = lock(&shared.jobs);
                if let Some(record) = jobs.get_mut(&id) {
                    record.progress.bytes_done = record.progress.bytes_done.saturating_add(delta);
                    // Same lock, same update shape as the job-total line
                    // above — the current-file track this feeds is the whole
                    // point of task 2.3/2.4, and it costs no extra lock
                    // acquisition to keep in step. Addressed by item index: in
                    // a batch several items stream at once, and every actual stream feeds the job-wide rate samples.

                    let mut updated_transferred = None;
                    // Pack reports cumulative source bytes. Once the planned
                    // bytes have been read, the archive still needs to finish
                    // encoding and publish its staged output.
                    let mut reads_complete = false;
                    if let Some(current) = in_flight_entry_mut(record, index) {
                        if let WorkTotal::Known(so_far) = current.transferred {
                            let so_far = so_far.saturating_add(delta);
                            current.transferred = WorkTotal::Known(so_far);
                            updated_transferred = Some(so_far);
                            if is_pack_member {
                                if let WorkTotal::Known(total) = current.total {
                                    reads_complete = so_far >= total;
                                }
                            }
                        }
                    }
                    if reads_complete {
                        record.finalizing = true;
                    }
                    // One more fixed-size ring push per chunk — no
                    // allocation, no lock beyond the one already held, no lock
                    // held across provider I/O (this closure only runs after a
                    // chunk already landed).
                    if updated_transferred.is_some() {
                        record.measured_bytes = record.measured_bytes.saturating_add(delta);
                        push_timing_sample(
                            &mut record.samples,
                            shared.clock.now(),
                            record.measured_bytes,
                            record.measured_files,
                        );
                    }
                }
                shared.touch(&mut jobs, id)
            };
            if let Some(event) = event {
                (shared.sink)(event);
            }
        }
    };
    // A target that cannot hold an undo backup (e.g. a local disk off
    // Linux) still overwrites; the runner records it as irreversible.
    let can_overwrite = matches!(
        policy,
        ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder | ConflictPolicy::Ask
    );
    let wants_copy_proof = item.action() == crate::ItemAction::CopyFile && durable_undo_provider;
    let target_caps = if cache.has_journal && (can_overwrite || wants_copy_proof) {
        cache.capabilities_at(shared, item.target()).ok()
    } else {
        None
    };
    let backup_identity =
        (cache.has_journal && can_overwrite && target_caps.is_some_and(|caps| caps.undo_backup))
            .then(|| cache.validated_identity(shared))
            .and_then(std::result::Result::ok);
    let backup_ownership = if let Some(provider_identity) = backup_identity {
        let backup_tag = UndoBackupTag::new(format!("j{id}-i{index}")).map_err(OpsError::Vfs)?;
        Some(BackupOwnership::new(
            JobId::new(id),
            index,
            EffectPath::new(provider_identity, item.target().clone()),
            backup_tag,
        ))
    } else {
        None
    };
    let checkpoint_failure = Mutex::new(None);
    let checkpoint = |state: BackupCheckpoint,
                      ownership: &BackupOwnership|
     -> std::result::Result<(), VfsError> {
        let measured = engine_undo::measure_backup(shared, state, ownership);
        let recorded = journal_write(shared, |journal| match state {
            BackupCheckpoint::Owned => journal.record_backup_owned_sized(ownership, measured),
            BackupCheckpoint::Stashed => journal.record_backup_stashed(ownership),
            BackupCheckpoint::Published => journal.record_backup_published(ownership),
        });
        if recorded.is_ok() || !matches!(state, BackupCheckpoint::Owned) {
            remember_backup_checkpoint(shared, state, ownership);
        }
        if let Err(error) = &recorded {
            lock(&checkpoint_failure).get_or_insert_with(|| error.to_string());
        }
        recorded.map_err(|err| VfsError::Other {
            message: err.to_string(),
        })
    };
    let overwrite_backup = backup_ownership.map(|ownership| OverwriteBackupContext {
        ownership,
        checkpoint: &checkpoint,
    });
    let spec = lock(&shared.jobs)
        .get(&id)
        .map(|record| record.spec.clone());
    let fast_write = spec
        .as_deref()
        .is_some_and(|spec| spec.transfer_options.fast_write);
    let require_copy_proof = !fast_write
        && wants_copy_proof
        && target_caps.is_some_and(|capabilities| capabilities.strong_mutation_proof);
    let ctx = ItemContext {
        provider: &*shared.provider,
        policy,
        control,
        progress: Some(&sink),
        staging_tag: tag,
        on_copy_path: None,
        force_generic_copy: false,
        require_copy_proof,
        fast_write,
        source_stays: spec
            .as_deref()
            .is_some_and(|spec| undo_origin(&spec.request) == Some(UndoOrigin::Copy)),
        trash: &*shared.trash,
        overwrite_backup,
    };
    // An explicit rename observes its source before mutation. Bulk moves and
    // copies do not open an identity handle per item.
    let request = spec.as_deref().map(|spec| &spec.request);
    let observe_arrival = matches!(request, Some(JobRequest::Rename { .. }));
    let arrival_identity = if observe_arrival {
        item.source()
            .and_then(|source| shared.provider.observe_identity(source).ok().flatten())
    } else {
        None
    };
    let (reviewed, verify, move_source, verify_retry_target) = lock(&shared.jobs).get(&id).map_or((None, false, false, None), |record| {
        if item.action() == crate::ItemAction::CopyFile {
            record.control.bind_rate(
                &shared.clock,
                &shared.global_rate,
                record.spec.transfer_options.speed_limit,
            );
        }
        (
            record.reviewed.clone(),
            record.spec.transfer_options.verify,
            undo_origin(&record.spec.request) == Some(UndoOrigin::Move),
            record.pending_failures.values().find_map(|failure| {
                (failure.retry_requested
                    && matches!(failure.identity, FailureIdentity::Item { index: at, .. } if at == index))
                .then(|| failure.verify_error.as_ref().and_then(|error| error.retry_target.as_ref()).map(crate::journal::PathRecord::to_vpath))
                .flatten()
            }),
        )
    });
    let report_verification = |readback| {
        let event = {
            let mut jobs = lock(&shared.jobs);
            if let Some(current) = jobs
                .get_mut(&id)
                .and_then(|record| in_flight_entry_mut(record, index))
            {
                current.verification = readback;
            }
            shared.touch(&mut jobs, id)
        };
        if let Some(event) = event {
            (shared.sink)(event);
        }
    };
    let verified_move_proof = Mutex::new(None);
    let checkpoint_verification = |target: &quickthorn_vfs::VPath, bytes, digest, source_proof| {
        *lock(&verified_move_proof) = source_proof;
        let recorded = journal_write(shared, |journal| {
            journal.verified_copy(JobId::new(id), index, target, bytes, digest, source_proof)
        });
        if let Err(error) = &recorded {
            lock(&checkpoint_failure).get_or_insert_with(|| error.to_string());
        }
        recorded.map_err(|error| VfsError::Other {
            message: error.to_string(),
        })
    };
    let start_alternative = |target: &quickthorn_vfs::VPath| {
        let Some(tag) = ctx.staging_tag.as_ref() else {
            return Ok(());
        };
        let recorded = journal_write(shared, |journal| {
            journal.starting(JobId::new(id), index, tag.as_str(), target)
        });
        if let Err(error) = &recorded {
            lock(&checkpoint_failure).get_or_insert_with(|| error.to_string());
        }
        recorded.map_err(|error| VfsError::Other {
            message: error.to_string(),
        })
    };
    let preserved_before = match item.action() {
        crate::ItemAction::MoveEntry => item.source().map(|src| {
            engine_undo::capture_preserved_guards_for_paths(shared, std::slice::from_ref(src))
        }),
        crate::ItemAction::Trash => Some(engine_undo::capture_preserved_guards_for_paths(
            shared,
            std::slice::from_ref(item.target()),
        )),
        _ => None,
    }
    .unwrap_or_default();
    let mut outcome = if let Some(run) = reviewed {
        if ctx.control.state() == ControlState::Run {
            let incarnation = lock(&shared.journal)
                .as_ref()
                .and_then(Journal::incarnation);
            run(&ctx, item, JobId::new(id), incarnation)
        } else {
            Executed::Interrupted
        }
    } else if let Some(proof) = recovered_source {
        if ctx.control.interrupted() {
            Executed::Interrupted
        } else if let Some(done) = recovered_in_flight
            .then(|| crate::runner::already_removed(item, &ctx))
            .flatten()
        {
            done
        } else {
            remove_recovered_move_source(shared, id, index, item, proof)
        }
    } else if is_pack_member {
        // `record.finalizing` is set from inside `sink` above, the moment its
        // cumulative total reaches every member's summed bytes — the real
        // boundary between "still reading" and the archive encode-and-publish,
        // the one place this crate already does real post-transfer work before
        // a job can complete. `Phase::Finalizing` reads this flag; nothing else
        // sets it, and it is cleared here whatever the outcome — including a
        // batch that never reaches full reads (skip, failure, interruption),
        // where `sink` never sets it at all.
        let (encrypt_names, password, no_compression) =
            lock(&shared.jobs)
                .get(&id)
                .map_or((None, None, false), |record| {
                    (
                        record.spec.pack_encryption,
                        record.pack_password.clone(),
                        record.spec.pack_no_compression,
                    )
                });
        let encryption = encrypt_names
            .zip(password.as_deref())
            .map(|(encrypt_names, password)| quickthorn_vfs::PackEncryption {
                password,
                encrypt_names,
            });
        let result = if encrypt_names.is_some() && encryption.is_none() {
            Executed::Interrupted
        } else {
            execute_pack_members(execution_members, &ctx, encryption, no_compression)
        };
        set_finalizing(shared, id, false);
        match (result, pack_selection) {
            (Executed::Done { bytes, mutations }, Some(selection)) => {
                Executed::PackedWithEncryptedSkips {
                    bytes,
                    mutations,
                    skipped: selection.skipped,
                }
            }
            (result, _) => result,
        }
    } else {
        execute_queued_item(
            (shared, id, index),
            request,
            item,
            &ctx,
            recovered_in_flight,
            streams.unwrap_or(&mut engine_unpack::ItemStreams::default()),
            cache,
            (verify || matches!(item.action(), crate::ItemAction::CreateLink { .. })).then_some(
                crate::runner::VerificationHooks {
                    progress: &report_verification,
                    checkpoint: &checkpoint_verification,
                    move_source,
                    retry_target: verify_retry_target.as_ref(),
                    start_alternative: &start_alternative,
                },
            ),
        )?
    };
    if let Executed::Done { mutations, .. } = &mut outcome {
        for mutation in mutations.iter_mut() {
            if let ItemMutation::CrossVolumeSourceRemoved {
                source,
                destination,
                is_dir: false,
            } = mutation
            {
                let regular_file = shared
                    .provider
                    .metadata_no_follow(destination)
                    .is_ok_and(|meta| meta.file_type == quickthorn_vfs::FileType::File);
                if !regular_file {
                    *mutation = ItemMutation::Irreversible {
                        reason: format!(
                            "{} was moved across volumes as a non-regular entry and has no undo inverse",
                            source.display()
                        ),
                    };
                }
            }
        }
    }
    if !preserved_before.is_empty() && matches!(outcome, Executed::Done { .. }) {
        if let Some(record) = lock(&shared.jobs).get_mut(&id) {
            record.undo_facts.preserved_targets.extend(preserved_before);
        }
    }
    if move_source && matches!(outcome, Executed::Done { .. }) {
        remember_move_source(shared, id, item, *lock(&verified_move_proof));
    }
    if let (Some(identity), Executed::Done { mutations, .. }) = (arrival_identity, &mut outcome) {
        mutations.push(ItemMutation::ObservedEntry {
            target: item.target().clone(),
            identity,
        });
    }
    if let Some(message) = lock(&checkpoint_failure).take() {
        let mut mutations = match outcome {
            Executed::Done { mutations, .. }
            | Executed::PackedWithEncryptedSkips { mutations, .. }
            | Executed::FailedWithMutations { mutations, .. } => mutations,
            _ => Vec::new(),
        };
        if let Some(record) = lock(&shared.jobs).get_mut(&id) {
            take_entry_observations(record, &mut mutations);
        }
        let identity = cache.validated_identity(shared);
        let mut facts =
            bind_item_mutations(|| identity.as_ref().map_err(|&issue| issue), mutations);
        facts
            .unavailable_reasons
            .push("an item checkpoint failed; filesystem state requires recovery".to_owned());
        if let Some(record) = lock(&shared.jobs).get_mut(&id) {
            record_undo_facts(record, index, &facts);
        }
        return Err(OpsError::Journal { message });
    }
    let announced_bytes = *lock(&announced);
    if matches!(
        outcome,
        Executed::RetryableFailed {
            proof: RetryProof::ExactOverwriteRestored,
            ..
        } | Executed::RetryableScanFailed(_)
    ) {
        let key = (id, index);
        let restored = lock(&shared.known_backups)
            .remove(&key)
            .map(|backup| backup.ownership);
        if let Some(ownership) = restored {
            journal_write(shared, |journal| {
                journal.record_backup_cleanup_complete(&ownership)
            })?;
        }
    }
    Ok((outcome, announced_bytes))
}

#[cfg(feature = "test-support")]
impl Engine {
    pub fn deny_next_copy_for_test(&self) {
        self.shared.deny_next_copy.store(true, Ordering::Release);
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_queued_item(
    location @ (shared, id, index): (&Arc<Shared>, u64, usize),
    request: Option<&JobRequest>,
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    recovered: bool,
    streams: &mut engine_unpack::ItemStreams,
    cache: &JobExecutionCache,
    verify: Option<crate::runner::VerificationHooks<'_>>,
) -> Result<Executed> {
    #[cfg(feature = "test-support")]
    if item.action() == crate::ItemAction::CopyFile
        && shared.deny_next_copy.swap(false, Ordering::AcqRel)
    {
        return Ok(Executed::RetryableFailed {
            error: VfsError::AccessDenied {
                path: item.target().display(),
            },
            proof: RetryProof::BeforeMutation,
        });
    }
    if item.action() == crate::ItemAction::SkipEncryptedArchive {
        return Ok(Executed::SkippedEncrypted);
    }
    match archive_password::skip_transfer_source(shared, id, item) {
        Ok(true) => return Ok(Executed::SkippedEncrypted),
        Err(error) => return Ok(Executed::Failed(error)),
        Ok(false) => {}
    }
    if item.action() == crate::ItemAction::TestArchive {
        return engine_archive_test::execute(shared, id, index, item, ctx);
    }
    if !recovered && verify.is_none() {
        match streams.try_extract_direct_zip(shared, request, item, ctx, cache) {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => {}
            Err(error) => return Ok(engine_unpack::stream_failure(ctx, error)),
        }
    }
    let outcome = match streams.provider(location, request, item, ctx, cache) {
        Ok(Some(provider)) => {
            let ctx = ItemContext {
                provider: &provider,
                ..ctx.clone()
            };
            execute_item_with_split_stream(item, &ctx, recovered, &mut streams.split, verify)
        }
        Ok(None) => {
            execute_item_with_split_stream(item, ctx, recovered, &mut streams.split, verify)
        }
        Err(error) => engine_unpack::stream_failure(ctx, error),
    };
    Ok(read_only::settle((shared, id, index), item, outcome))
}

fn remember_move_source(
    shared: &Arc<Shared>,
    id: u64,
    item: &PlanItem,
    proof: Option<quickthorn_vfs::MutationProof>,
) {
    if let Some((source, proof)) = item.source().zip(proof) {
        if let Some(proofs) = lock(&shared.jobs)
            .get_mut(&id)
            .and_then(|record| record.recovered_move_sources.as_mut())
        {
            proofs.insert(source.clone(), proof);
        }
    }
}

fn remove_recovered_move_source(
    shared: &Arc<Shared>,
    id: u64,
    index: usize,
    item: &PlanItem,
    proof: Option<quickthorn_vfs::MutationProof>,
) -> Executed {
    let source = item.target();
    let conflict = || {
        Executed::ConflictFailed(VfsError::InvalidInput {
            message: format!(
                "cannot prove {} is the source of the recovered verified move",
                source.display()
            ),
        })
    };
    let Some(proof) = proof else {
        return conflict();
    };
    let tag = match quickthorn_vfs::UndoBackupTag::new(format!("verified-move-{id}-{index}")) {
        Ok(tag) => tag,
        Err(error) => return Executed::Failed(error),
    };
    match shared.provider.delete_if_proof_matches(
        source,
        quickthorn_vfs::DeleteMode::Single,
        &proof,
        &tag,
    ) {
        Ok(quickthorn_vfs::GuardedDeleteOutcome::Deleted) => {
            if let Some(proofs) = lock(&shared.jobs)
                .get_mut(&id)
                .and_then(|record| record.recovered_move_sources.as_mut())
            {
                proofs.remove(source);
            }
            Executed::Done {
                bytes: item.bytes(),
                mutations: if let Some(destination) = item.move_destination() {
                    vec![ItemMutation::CrossVolumeSourceRemoved {
                        source: source.clone(),
                        destination: destination.clone(),
                        is_dir: false,
                    }]
                } else {
                    vec![ItemMutation::Irreversible {
                        reason: format!(
                            "{} was permanently deleted and has no inverse",
                            source.display()
                        ),
                    }]
                },
            }
        }
        Ok(quickthorn_vfs::GuardedDeleteOutcome::Stale) => conflict(),
        Err(error) => Executed::Failed(error),
    }
}

/// What one settled item hands back from its checkpoint for the work done
/// after the jobs lock is released.
#[derive(Default)]
struct Settled {
    /// `Finished` records to journal: index, outcome, bytes, undo facts.
    finished: Vec<(usize, ItemOutcome, u64, JobUndoFacts)>,
    /// A move that fell back to copy-then-delete: the items spliced in at
    /// `index`, for the `Expanded` record.
    expanded: Option<Vec<PlanItem>>,
    /// The item parked on a collision the policy did not settle. Applied to
    /// the record by [`publish_stop`] — at once for a serial item, after the
    /// batch drains for a batched one.
    parked: Option<(usize, crate::ParkedConflict)>,
    /// The item failed under a stop-on-error policy. Applied like `parked`.
    failed_stop: bool,
    failure: Option<PendingFailure>,
    transfer: Option<crate::journal::TransferOutcome>,
    trash_failure: Option<TrashItemFailureKind>,
    recreated_parents: Vec<String>,
}

impl Settled {
    /// Whether the job stops here: parked, or failed under a stop-on-error
    /// policy.
    fn stops(&self) -> bool {
        self.parked.is_some() || self.failure.is_some() || self.failed_stop
    }
}

/// A job just parked: tell observers, and let the next queued job start.
fn announce_park(shared: &Arc<Shared>, event: Option<JobEvent>) {
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    start_next(shared);
}

/// Make the exact question durable before a caller can answer it. A resolver
/// cannot append its answer ahead of this park; cancellation shares the same
/// boundary. Journal I/O runs with no jobs lock held.
fn publish_stop(
    shared: &Arc<Shared>,
    id: u64,
    parked: Option<(usize, crate::ParkedConflict)>,
    failed_stop: bool,
) -> Result<Option<JobEvent>> {
    #[cfg(test)]
    {
        let hook = lock(&shared.before_stop_publication).take();
        if let Some(hook) = hook {
            hook();
        }
    }
    let _decision_guard = lock(&shared.decision_lock);
    let control = {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return Ok(None);
        };
        // A late worker checkpoint cannot replace an already settled outcome.
        if record.state.is_terminal() {
            return Ok(None);
        }
        record.control.state()
    };
    if control == ControlState::Cancelled || failed_stop {
        let state = if control == ControlState::Cancelled {
            JobState::Cancelled
        } else {
            JobState::Failed
        };
        journal_terminal(shared, id, state)?;
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return Ok(None);
        };
        record.state = state;
        record.parked_on = None;
        record.parked_index = None;
        return Ok(shared.touch(&mut jobs, id));
    }
    // Failures are answered first; the item that met something asks again.
    let parked = parked.filter(|_| {
        lock(&shared.jobs)
            .get(&id)
            .is_some_and(|record| record.pending_failures.is_empty())
    });
    // Pause still leaves the real question answerable. Abandon decides
    // nothing, so the same unanswered facts remain available after reopening.
    if let Some((index, question)) = &parked {
        let item = lock(&shared.jobs)
            .get(&id)
            .and_then(|record| record.items.get(*index))
            .cloned();
        if let Some(item) = item {
            journal_write(shared, |journal| {
                journal.parked(JobId::new(id), *index, &item, &question.collision)
            })?;
        }
    }
    let mut jobs = lock(&shared.jobs);
    let Some(record) = jobs.get_mut(&id) else {
        return Ok(None);
    };
    // Clear running with the park so an immediate answer can restart the job.
    if let Some((index, question)) = parked {
        record.running = false;
        record.state = JobState::AwaitingDecision;
        record.parked_on = Some(question);
        record.parked_index = Some(index);
    }
    if !record.pending_failures.is_empty() {
        record.running = false;
        record.state = JobState::AwaitingDecision;
        record.parked_on = None;
        record.parked_index = None;
    }
    Ok(shared.touch(&mut jobs, id))
}

/// Fold one item's outcome back into the record. This is the checkpoint: the
/// item boundary, which is where the provider's atomic publish already makes
/// "done" a durable fact (ADR-0012).
///
/// `index` is the plan index of `members[0]`; `members` is the item — or, for
/// a pack batch, every member — that ran. Everything is addressed by that
/// index, so items of a batch can settle in any order: the cursor advances
/// only over a contiguous finished prefix, file-outcome rows and undo facts
/// land where their item sits in the plan.
fn checkpoint_item(
    shared: &Arc<Shared>,
    record: &mut JobRecord,
    index: usize,
    members: &[PlanItem],
    outcome: Executed,
    announced_bytes: u64,
    provider_identity: &std::result::Result<ProviderIdentity, ProviderIdentityIssue>,
) -> Settled {
    let item = &members[0];
    record.pending_failures.retain(|_, failure| {
        !matches!(failure.identity,
        FailureIdentity::Item { index: at, .. } if at == index && failure.retry_requested)
    });
    let (outcome, encrypted_skips) = match outcome {
        Executed::PackedWithEncryptedSkips {
            bytes,
            mutations,
            skipped,
        } => (Executed::Done { bytes, mutations }, skipped),
        outcome => (outcome, Vec::new()),
    };
    let (outcome, verify_retry_target) = match outcome {
        Executed::RetryableVerifyBeside {
            error,
            proof,
            target,
        } => (
            Executed::RetryableFailed { error, proof },
            Some(crate::journal::PathRecord::of(&target)),
        ),
        outcome => (outcome, None),
    };
    let policy = effective_policy(record, index);
    let retry_proof = match &outcome {
        Executed::RetryableFailed { proof, .. } => *proof,
        Executed::RetryableScanFailed(_) => RetryProof::BeforeMutation,
        _ => RetryProof::Unknown,
    };
    let batch_len = if item.action() == crate::ItemAction::PackMember {
        members.len()
    } else {
        1
    };
    // Whether this item counts toward `FileOutcomes`: a directory-create,
    // directory-remove or directory-move step is a plan item but never a
    // copied, removed or moved file, and the guarded delete half of a
    // cross-device move already had its file counted by the copy half that
    // preceded it — counting it again would report one moved file as two
    // (`FileOutcomes`' own docs, and the design's "Copy-then-delete move"
    // requirement). Delegates to `is_file_item` rather than repeating its
    // three predicates here — see that function's own docs on why "a file"
    // cannot mean two different things in two different places.
    let count_as_file = is_file_item(item);
    let mut settled = Settled::default();
    // The one-shot decision belongs to the item it was given about, whatever
    // became of it once it ran. Leaving it set would silently answer the
    // *next* collision with a decision the caller made about a different
    // file; clearing it when some other item settles would lose the answer.
    if record.once.is_some_and(|(decided, _)| decided == index) {
        record.once = None;
    }
    if record.named_once == Some(index)
        && !(record.spec.error_policy == quickthorn_api::ErrorPolicy::Ask
            && matches!(
                outcome,
                Executed::Failed(_)
                    | Executed::FailedWithKind { .. }
                    | Executed::RetryableFailed { .. }
                    | Executed::FailedWithMutations { .. }
                    | Executed::ScanFailed(_)
                    | Executed::RetryableScanFailed(_)
            ))
        && !matches!(
            outcome,
            Executed::Interrupted | Executed::Expanded(_) | Executed::Parked(_)
        )
    {
        record.named_once = None;
    }
    if matches!(outcome, Executed::Parked(_) | Executed::Interrupted) {
        // It runs again from its first byte, so these bytes will be counted
        // then (F2).
        record.progress.bytes_done = record.progress.bytes_done.saturating_sub(announced_bytes);
    }
    match outcome {
        Executed::Done {
            bytes,
            mut mutations,
        } => {
            let verified =
                item.action() == crate::ItemAction::CopyFile && record.spec.transfer_options.verify;
            if item.action() == crate::ItemAction::CopyFile {
                if verified {
                    record.verified_files = record.verified_files.saturating_add(1);
                    settled.transfer = Some(crate::journal::TransferOutcome::Verified);
                }
                record.last_successful_copy = Some(index);
            }
            if item.action() == crate::ItemAction::RemoveEmptySourceDir && mutations.is_empty() {
                record.source_folders_kept = record.source_folders_kept.saturating_add(1);
                settled.transfer = Some(crate::journal::TransferOutcome::SourceFolderKept);
            }
            settled.recreated_parents = take_entry_observations(record, &mut mutations);
            let mut cross_volume_facts =
                resolve_cross_volume_removals(record, index, &mut mutations, provider_identity);
            let mut facts = bind_item_mutations(
                || provider_identity.as_ref().map_err(|&issue| issue),
                mutations,
            );
            facts.effects.append(&mut cross_volume_facts.effects);
            facts
                .unavailable_reasons
                .append(&mut cross_volume_facts.unavailable_reasons);
            record_undo_facts(record, index, &facts);
            let file_count = (batch_len as u64).saturating_sub(encrypted_skips.len() as u64);
            for (offset, member) in members.iter().enumerate() {
                let outcome = if encrypted_skips.binary_search(&offset).is_ok() {
                    record.skipped = record.skipped.saturating_add(1);
                    record.progress.bytes_skipped = record
                        .progress
                        .bytes_skipped
                        .map(|sum| sum.saturating_add(member.bytes()));
                    ItemOutcome::SkippedEncrypted
                } else {
                    ItemOutcome::Done
                };
                settled.finished.push((
                    index + offset,
                    outcome,
                    if offset == 0 { bytes } else { 0 },
                    std::mem::take(&mut facts),
                ));
            }
            settle_index(record, index, batch_len);
            record.progress.items_done =
                record.progress.items_done.saturating_add(batch_len as u64);
            // The within-item sink already counted what it announced. Top up
            // only the unannounced remainder — works for copy (`PROGRESS_STEP`
            // cadence) and pack (per-member cadence).
            record.progress.bytes_done = record
                .progress
                .bytes_done
                .saturating_add(bytes.saturating_sub(announced_bytes));
            // Same top-up for the current-file track, but only when this item
            // ever had bytes to report: a rename's `Done` reports
            // `item.bytes()` too (the pre-scanned estimate), and topping that
            // up here would be exactly the fabricated "copied bytes" the
            // no-invented-throughput scenario forbids.
            let mut had_stream = false;
            if let Some(current) = in_flight_entry_mut(record, index) {
                if let WorkTotal::Known(_) = current.transferred {
                    current.transferred = WorkTotal::Known(bytes);
                    had_stream = true;
                }
            }
            if had_stream {
                record.measured_bytes = record
                    .measured_bytes
                    .saturating_add(bytes.saturating_sub(announced_bytes));
                if count_as_file {
                    record.measured_files = record.measured_files.saturating_add(file_count);
                }
                push_timing_sample(
                    &mut record.samples,
                    shared.clock.now(),
                    record.measured_bytes,
                    record.measured_files,
                );
            }
            if count_as_file {
                // `bytes` is a *measured* amount for exactly one shape of
                // successful item: a lone item that actually streamed. Two
                // things disqualify it, and both are already decided above,
                // not re-derived here.
                //
                // `had_stream` false — a same-filesystem rename, a delete, a
                // trash — means `Executed::Done` handed the pre-scan
                // `item.bytes()` straight back without reading or writing
                // anything (`runner.rs`'s one-syscall actions). That is the
                // same estimate the top-up above refuses for `current_item`,
                // for the same reason; reporting it here as "transferred"
                // would make this row contradict the current-item track about
                // one item's work.
                //
                // `batch_len > 1` — a multi-member pack — means `bytes` is the
                // sink's one aggregate across the whole batch, which is never
                // split back out per member. Substituting `member.bytes()`
                // would print a plan estimate in a field that means
                // "measured", always equal to the `total` beside it. The
                // aggregate is still reported where it is honest: the job's
                // own `bytes_done`, updated above.
                let transferred = if had_stream && batch_len == 1 {
                    WorkTotal::Known(bytes)
                } else {
                    WorkTotal::Unknown
                };
                for (offset, member) in members.iter().enumerate() {
                    let skipped = encrypted_skips.binary_search(&offset).is_ok();
                    push_file_outcome_row(
                        shared,
                        record,
                        index + offset,
                        member.target().display(),
                        if skipped {
                            FileOutcomeResult::SkippedEncrypted
                        } else if verified {
                            FileOutcomeResult::Verified
                        } else {
                            FileOutcomeResult::Succeeded
                        },
                        if skipped {
                            WorkTotal::Known(0)
                        } else {
                            transferred
                        },
                        member.known_bytes(),
                    );
                }
                record.files_succeeded = record.files_succeeded.saturating_add(file_count);
            }
        }
        Executed::Skipped | Executed::SkippedEncrypted => {
            let encrypted = matches!(outcome, Executed::SkippedEncrypted);
            let planned = members
                .iter()
                .try_fold(0u64, |sum, member| match member.known_bytes() {
                    WorkTotal::Known(bytes) => Some(sum.saturating_add(bytes)),
                    WorkTotal::Unknown => None,
                });
            record.progress.bytes_skipped = record
                .progress
                .bytes_skipped
                .zip(planned)
                .map(|(sum, bytes)| sum.saturating_add(bytes.saturating_sub(announced_bytes)));
            for offset in 0..batch_len {
                settled.finished.push((
                    index + offset,
                    if encrypted {
                        ItemOutcome::SkippedEncrypted
                    } else {
                        ItemOutcome::Skipped
                    },
                    0,
                    JobUndoFacts::default(),
                ));
            }
            settle_index(record, index, batch_len);
            record.skipped = record.skipped.saturating_add(batch_len as u64);
            record.progress.items_done =
                record.progress.items_done.saturating_add(batch_len as u64);
            if count_as_file {
                for (offset, member) in members.iter().enumerate() {
                    push_file_outcome_row(
                        shared,
                        record,
                        index + offset,
                        member.target().display(),
                        if encrypted {
                            FileOutcomeResult::SkippedEncrypted
                        } else {
                            FileOutcomeResult::Skipped
                        },
                        // Never attempted — a real zero, not a guess (see
                        // `FileOutcomeRow::Settled`'s own doc comment).
                        WorkTotal::Known(0),
                        member.known_bytes(),
                    );
                }
                record.files_skipped = record.files_skipped.saturating_add(batch_len as u64);
            }
        }
        Executed::ScanFailed(errors) | Executed::RetryableScanFailed(errors) => {
            if let Some(error) = errors.first() {
                settle_failure(
                    shared,
                    record,
                    index,
                    members,
                    batch_len,
                    count_as_file,
                    error.error.clone(),
                    None,
                    JobUndoFacts::default(),
                    &mut settled,
                    true,
                    EvidenceSource::Scan,
                );
                if let Some(failure) = &mut settled.failure {
                    failure.scan_coverage = errors
                        .iter()
                        .map(|e| (e.path.display(), e.error.to_string()))
                        .collect();
                    failure.scan_coverage_total = failure.scan_coverage.len() as u64;
                    record
                        .pending_failures
                        .insert(failure.identity.clone(), failure.clone());
                }
            }
        }
        Executed::ConflictFailed(error) => {
            settle_failure(
                shared,
                record,
                index,
                members,
                batch_len,
                count_as_file,
                error,
                None,
                JobUndoFacts::default(),
                &mut settled,
                false,
                EvidenceSource::Attempt(retry_proof, policy, true),
            );
        }
        Executed::Failed(error) | Executed::RetryableFailed { error, .. } => {
            settle_failure(
                shared,
                record,
                index,
                members,
                batch_len,
                count_as_file,
                error,
                None,
                JobUndoFacts::default(),
                &mut settled,
                true,
                EvidenceSource::Attempt(retry_proof, policy, true),
            );
        }
        Executed::FailedWithKind { error, kind } => {
            settle_failure(
                shared,
                record,
                index,
                members,
                batch_len,
                count_as_file,
                error,
                Some(kind),
                JobUndoFacts::default(),
                &mut settled,
                true,
                EvidenceSource::Attempt(retry_proof, policy, true),
            );
        }
        Executed::FailedWithMutations {
            error,
            mut mutations,
        } => {
            settled.recreated_parents = take_entry_observations(record, &mut mutations);
            let mut cross_volume_facts =
                resolve_cross_volume_removals(record, index, &mut mutations, provider_identity);
            let mut facts = bind_item_mutations(
                || provider_identity.as_ref().map_err(|&issue| issue),
                mutations,
            );
            facts.effects.append(&mut cross_volume_facts.effects);
            facts
                .unavailable_reasons
                .append(&mut cross_volume_facts.unavailable_reasons);
            record_undo_facts(record, index, &facts);
            settle_failure(
                shared,
                record,
                index,
                members,
                batch_len,
                count_as_file,
                error,
                None,
                facts,
                &mut settled,
                true,
                EvidenceSource::Attempt(RetryProof::Unknown, policy, false),
            );
        }
        // Neither consumed nor recorded: the item stays unfinished and runs
        // again once the decision is made. The park itself is applied by
        // `publish_stop`.
        Executed::Parked(collision) => {
            settled.parked = Some((
                index,
                crate::ParkedConflict {
                    source: item.source().map(|path| path.display()),
                    target: item.target().display(),
                    collision,
                },
            ));
        }
        Executed::Expanded(mut items) => {
            if item.has_named_target() || record.named_once == Some(index) {
                for child in &mut items {
                    child.strict_target();
                }
            }
            // A cross-device move's original `MoveEntry` item is file-shaped
            // and counted in `files_total` already; it expands into a
            // `CopyFile` (file-shaped) and a guarded `Remove` (excluded — see
            // `count_as_file`'s docs), so the net change is "no change" for an
            // ordinary move expansion, and never double-counts the moved file.
            let expanded_files = count_file_items(&items);
            let old_bytes = item.bytes();
            let added_bytes = items
                .iter()
                .fold(0u64, |sum, child| sum.saturating_add(child.bytes()));
            settled.expanded = Some(items.clone());
            let at = index;
            let added = items.len();
            record.items.splice(at..=at, items);
            shift_finished_ahead(&mut record.finished_ahead, at, added);
            shift_pending_failures(&mut record.pending_failures, at, added);
            // The move was in flight, not the items replacing it.
            shift_finished_ahead(&mut record.recovered_in_flight, at, added);
            record.recovered_verified_copies =
                std::mem::take(&mut record.recovered_verified_copies)
                    .into_iter()
                    .filter(|(index, _)| *index != at)
                    .map(|(index, copy)| (if index > at { index - 1 + added } else { index }, copy))
                    .collect();
            shift_item_indices(&mut record.undo_effect_items, at, added);
            record.progress.items_total = record
                .progress
                .items_total
                .saturating_add(added as u64)
                .saturating_sub(1);
            record.progress.bytes_total = record
                .progress
                .bytes_total
                .saturating_sub(old_bytes)
                .saturating_add(added_bytes);
            record.files_total = if count_as_file {
                record
                    .files_total
                    .saturating_add(expanded_files)
                    .saturating_sub(1)
            } else {
                record.files_total.saturating_add(expanded_files)
            };
        }
        // Neither consumed nor recorded: a resumed job redoes this item from
        // the start, which is what an item-boundary checkpoint means. For a
        // pack batch that means the whole archive encode runs again — never a
        // half-published dest.
        Executed::Interrupted
        | Executed::RetryableVerifyBeside { .. }
        | Executed::PackedWithEncryptedSkips { .. } => {}
    }
    // This item has settled (or, for `Interrupted`, will redo from scratch
    // either way) — whatever `current_item` said about it is no longer an
    // honest description of anything in flight. Settled in the same lock
    // already held for this checkpoint: no new lock acquisition. Serially
    // this clears `current_item`, which is what makes the next item's own
    // assignment the only source of truth rather than leaving this settled
    // item's numbers showing during the gap before the next one starts —
    // including when the next item is a guarded step that skips straight to
    // `Executed::Skipped` and never names itself. In a batch it hands the
    // name to the most recently started item still running, if any.
    settle_in_flight(record, index, shared.clock.now());
    if let Some(failure) = &mut settled.failure {
        failure.retry_proof = retry_proof;
        if let Some(error) = &mut failure.verify_error {
            error.retry_target = verify_retry_target;
        }
        failure.attempt_announced_bytes = announced_bytes;
        if retry_proof != RetryProof::Unknown {
            // These bytes never landed. Replay only sums Finished bytes, so
            // retire this attempt here, once, rather than at a later answer.
            record.progress.bytes_done = record.progress.bytes_done.saturating_sub(announced_bytes);
        } else if failure.unavailable_reasons.is_empty() {
            // No typed proof means effects may be unknown, even when no
            // mutation receipt could be captured. An older Undo is unsafe.
            let reason = match item.action() {
                crate::ItemAction::TrashRestore => {
                    crate::TRASH_RESTORE_UNDO_BARRIER_REASON.to_owned()
                }
                crate::ItemAction::TrashPurge => crate::TRASH_PURGE_UNDO_BARRIER_REASON.to_owned(),
                _ => "failed attempt has unknown public effects".to_owned(),
            };
            failure.unavailable_reasons.push(reason.clone());
            record_undo_facts(
                record,
                index,
                &JobUndoFacts {
                    effects: Vec::new(),
                    unavailable_reasons: vec![reason],
                    managed_relocation: None,
                    preserved_targets: Vec::new(),
                },
            );
        }
        record
            .pending_failures
            .insert(failure.identity.clone(), failure.clone());
    }
    settled
}

enum EvidenceSource {
    Attempt(RetryProof, ConflictPolicy, bool),
    Parked(Option<crate::FailureEvidence>),
    Scan,
}

/// The two failure arms of [`checkpoint_item`]: the item failed; the rest of
/// a pack batch was never attempted and is recorded skipped.
#[allow(clippy::too_many_arguments)]
fn settle_failure(
    shared: &Arc<Shared>,
    record: &mut JobRecord,
    index: usize,
    members: &[PlanItem],
    batch_len: usize,
    count_as_file: bool,
    error: VfsError,
    trash_failure: Option<TrashItemFailureKind>,
    facts: JobUndoFacts,
    settled: &mut Settled,
    non_conflict: bool,
    attempt: EvidenceSource,
) {
    let item = &members[0];
    let verify_error = crate::journal::VerifyFailure::from_error(&error);
    let verify_failed = verify_error.is_some();
    let evidence = match attempt {
        EvidenceSource::Parked(evidence) => evidence,
        EvidenceSource::Scan => Some(crate::FailureEvidence::scan(&error)),
        EvidenceSource::Attempt(proof, conflict, atomic) => {
            let mut evidence = crate::FailureEvidence::capture(
                &*shared.provider,
                &record.spec.request,
                item,
                &error,
                proof,
                conflict,
            );
            if !atomic {
                evidence.proof = RetryProof::Unknown;
            }
            Some(evidence)
        }
    };
    if non_conflict && record.spec.error_policy == quickthorn_api::ErrorPolicy::Ask {
        let failure = PendingFailure {
            evidence,
            decisions: None,
            retry_proof: RetryProof::Unknown,
            attempt_announced_bytes: 0,
            retry_requested: false,
            identity: FailureIdentity::Item {
                index,
                end: index + batch_len,
            },
            source: item.source().map(|p| p.display()),
            target: item.target().display(),
            reason: error.to_string(),
            verify_error: verify_error.map(|kind| ParkedVerifyFailure {
                kind,
                retry_target: None,
            }),
            trash_failure,
            scan_coverage: Vec::new(),
            scan_coverage_total: 0,
            effects: facts.effects,
            unavailable_reasons: facts.unavailable_reasons,
        };
        record
            .pending_failures
            .insert(failure.identity.clone(), failure.clone());
        settled.failure = Some(failure);
        return;
    }
    settled.transfer = verify_error.map(crate::journal::TransferOutcome::VerifyFailed);
    settled.trash_failure = trash_failure;
    settled
        .finished
        .push((index, ItemOutcome::Failed, 0, facts));
    for offset in 1..batch_len {
        settled.finished.push((
            index + offset,
            ItemOutcome::Skipped,
            0,
            JobUndoFacts::default(),
        ));
    }
    settle_index(record, index, batch_len);
    record.progress.items_done = record.progress.items_done.saturating_add(batch_len as u64);
    record_item_failure(
        record,
        index,
        JobFailure {
            evidence,
            source: item.source().cloned(),
            target: Some(item.target().clone()),
            error,
            trash_failure,
        },
    );
    if count_as_file {
        let result = if verify_failed {
            record.verify_failed_files = record.verify_failed_files.saturating_add(1);
            FileOutcomeResult::VerifyFailed
        } else {
            FileOutcomeResult::Failed
        };
        push_file_outcome_row(
            shared,
            record,
            index,
            item.target().display(),
            result,
            // Bytes may well have been streamed before the fault —
            // `announced_bytes` counted them — but a failed publish is atomic,
            // so none of them landed at the destination: nothing was
            // transferred, and no partial figure this column could honestly
            // show exists. `Unknown`, never a fabricated `0` or the planned
            // total (see `FileOutcomeRow::Settled`'s own doc comment).
            WorkTotal::Unknown,
            item.known_bytes(),
        );
        for (offset, member) in members.iter().enumerate().skip(1) {
            push_file_outcome_row(
                shared,
                record,
                index + offset,
                member.target().display(),
                FileOutcomeResult::Skipped,
                WorkTotal::Known(0),
                member.known_bytes(),
            );
        }
        record.files_failed = record.files_failed.saturating_add(1);
        // The rest of a failed pack batch is recorded Skipped above (never
        // attempted), so it belongs in the skipped tally, not the succeeded
        // or failed one.
        record.files_skipped = record
            .files_skipped
            .saturating_add(batch_len.saturating_sub(1) as u64);
    }
    settled.failed_stop = record.spec.error_policy == quickthorn_api::ErrorPolicy::Stop;
}

/// Record item `index`'s failure in item order: after every failure an item
/// at or below `index` recorded, before any above it — so failures of one
/// batch that land out of order read as the serial run lists them. Failures
/// no item recorded (scan errors, recovered ones) stay ahead of every item's.
fn record_item_failure(record: &mut JobRecord, index: usize, failure: JobFailure) {
    if record.failure_items.len() > record.failures.len() {
        record.failure_items.clear();
    }
    let base = record.failures.len() - record.failure_items.len();
    let offset = record
        .failure_items
        .partition_point(|&tagged| tagged <= index);
    record.failures.insert(base + offset, failure);
    record.failure_items.insert(offset, index);
}

/// Journal the `Finished` records (and any `Expanded` record) a checkpoint
/// produced. Unsynced: the next durable write covers them.
fn journal_settled(shared: &Arc<Shared>, id: u64, index: usize, settled: &Settled) -> Result<()> {
    for (finished, outcome, bytes, facts) in &settled.finished {
        journal_write(shared, |journal| {
            if let (ItemOutcome::Done, Some(receipt)) = (outcome, &facts.managed_relocation) {
                journal.finished_managed_relocation(
                    JobId::new(id),
                    *finished,
                    *bytes,
                    &facts.effects,
                    &facts.unavailable_reasons,
                    receipt,
                )
            } else {
                journal.finished_with_trash(
                    JobId::new(id),
                    *finished,
                    *outcome,
                    *bytes,
                    &facts.effects,
                    &facts.unavailable_reasons,
                    if *finished == index {
                        settled.transfer.as_ref()
                    } else {
                        None
                    },
                    if *finished == index {
                        settled.trash_failure
                    } else {
                        None
                    },
                    if *finished == index {
                        &settled.recreated_parents
                    } else {
                        &[]
                    },
                )
            }
        })?;
    }
    if let Some(failure) = &settled.failure {
        journal_write(shared, |journal| {
            journal.pending_failure(JobId::new(id), failure)
        })?;
    }
    if let Some(items) = settled.expanded.as_ref() {
        journal_write(shared, |journal| {
            journal.expanded(JobId::new(id), index, items)
        })?;
    }
    Ok(())
}

/// Checkpoint one item under the jobs lock and return the event to emit.
/// Stops are published separately after their journal records are durable;
/// batched items first wait for their siblings to drain.
fn checkpoint_locked(
    shared: &Arc<Shared>,
    id: u64,
    index: usize,
    members: &[PlanItem],
    outcome: Executed,
    announced_bytes: u64,
    cache: &JobExecutionCache,
) -> Option<(Settled, Option<JobEvent>)> {
    // Validate identity outside `shared.jobs` so mount probes never block queue queries.
    let provider_identity = cache.validated_identity(shared);
    let mut jobs = lock(&shared.jobs);
    let record = jobs.get_mut(&id)?;
    let settled = checkpoint_item(
        shared,
        record,
        index,
        members,
        outcome,
        announced_bytes,
        &provider_identity,
    );
    // `record`'s borrow ends above; only `jobs` itself is touched from here,
    // so this may reach into any job's ring, not only the one just
    // checkpointed — exactly what engine-wide (as opposed to per-job) eviction
    // needs. Cheap when nothing is over cap: one atomic load and an early
    // return.
    evict_global_outcomes(shared, &mut jobs);
    let event = shared.touch(&mut jobs, id);
    Some((settled, event))
}

/// One barrier item — or one pack batch — alone, after every earlier item
/// settled. Returns whether the job's loop goes on.
#[allow(clippy::too_many_arguments)]
fn serial_step(
    shared: &Arc<Shared>,
    id: u64,
    members: &[PlanItem],
    policy: ConflictPolicy,
    cursor: usize,
    durable_undo_provider: bool,
    cache: &JobExecutionCache,
    streams: &mut engine_unpack::ItemStreams,
) -> bool {
    let item = &members[0];
    // A guarded item — the removal half of a cross-device move — runs only if
    // the copy phase was clean. Checked here rather than in the runner
    // because only the queue knows what the job has done so far.
    let (guard_blocked, policy) = {
        let mut jobs = lock(&shared.jobs);
        jobs.get_mut(&id).map_or((false, policy), |record| {
            let is_multi_rename = matches!(record.spec.request, JobRequest::MultiRename { .. });
            if is_multi_rename
                && record
                    .multi_rename_deps
                    .as_ref()
                    .is_none_or(|deps| deps.items_len != record.items.len())
            {
                record.multi_rename_deps = Some(MultiRenameDeps::build(&record.items));
            }
            let dependent_rename = is_multi_rename
                && item.action() == crate::ItemAction::MoveEntry
                && record
                    .multi_rename_deps
                    .as_ref()
                    .is_some_and(|deps| deps.dependent_indices.contains(&cursor));
            let filtered_file_cleanup = item.is_guarded()
                && record
                    .spec
                    .transfer_options
                    .filter
                    .as_ref()
                    .is_some_and(crate::TransferFilter::is_active);
            // A file moved by copy-then-delete on its own (a filtered move,
            // or a verified overwrite) carries its kind, and its removal sits
            // right after its own copy. That copy's publication is the proof;
            // another file's failure is not. A tree expansion keeps the
            // whole-job gate so a folder is never left half-moved.
            let file_cleanup = item.is_guarded() && item.expected_source_kind().is_some();
            let blocked = if filtered_file_cleanup || file_cleanup {
                // Its immediately preceding copy must have published successfully.
                !cursor.checked_sub(1).is_some_and(|previous| {
                    record.last_successful_copy == Some(previous)
                        && record.items.get(previous).and_then(PlanItem::source)
                            == Some(item.target())
                })
            } else {
                (item.is_guarded() || dependent_rename)
                    && (record.failure_count() > 0 || record.skipped > 0)
            };
            // Derived names cannot retarget a producer while its dependent
            // move still reads the original temp. Also close submit-time
            // Rename, whose choice did not pass the interactive predicate.
            let policy = if policy == ConflictPolicy::Rename && internal_move_stage(record, cursor)
            {
                ConflictPolicy::Fail
            } else {
                policy
            };
            (blocked, policy)
        })
    };

    // Bytes the within-item sink already reported (absolute, last sink
    // argument). Pack announces per member; copy announces per
    // `PROGRESS_STEP`. Done tops up with `bytes - announced` either way.
    let (outcome, announced_bytes) = if guard_blocked {
        (Executed::Skipped, 0)
    } else {
        let control = {
            let jobs = lock(&shared.jobs);
            match jobs.get(&id) {
                Some(record) => record.control.clone(),
                None => return false,
            }
        };
        match run_item(
            shared,
            id,
            cursor,
            members,
            policy,
            control,
            durable_undo_provider,
            true,
            cache,
            Some(streams),
        ) {
            Ok(ran) => ran,
            Err(err) => {
                fail_job(shared, id, &err);
                return false;
            }
        }
    };

    let outcome = if let Some(question) = archive_password::outcome_question(&outcome) {
        if archive_password::access(shared, id, &question.path).skip_encrypted {
            Executed::SkippedEncrypted
        } else {
            // Release the current decoder and any replay spool before the answer is visible.
            *streams = engine_unpack::ItemStreams::default();
            if let Err(error) = archive_password::park(shared, id, question, announced_bytes) {
                fail_job(shared, id, &error);
            }
            return false;
        }
    } else {
        outcome
    };

    let Some((settled, event)) =
        checkpoint_locked(shared, id, cursor, members, outcome, announced_bytes, cache)
    else {
        return false;
    };
    // A pack settles all its members at once: one grouped write, not one each.
    let settled = [(cursor, settled)];
    let journaled = if members.len() > 1 {
        journal_settled_batch(shared, id, &settled)
    } else {
        journal_settled(shared, id, cursor, &settled[0].1)
    };
    let [(_, settled)] = settled;
    if let Err(err) = journaled {
        fail_job(shared, id, &err);
        return false;
    }
    let event = if settled.stops() {
        match publish_stop(shared, id, settled.parked.clone(), settled.failed_stop) {
            Ok(event) => event,
            Err(err) => {
                fail_job(shared, id, &err);
                return false;
            }
        }
    } else {
        event
    };
    let stop = settled.stops();
    // A terminal stop notifies its own, newer generation (see `mark_stopped`).
    let superseded = stop && mark_stopped(shared, id);
    if let (false, Some(event)) = (superseded, event) {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    !stop
}

/// One grouped OS trash call over `items` ([`execute_trash_group`]). Returns
/// whether the job's loop goes on.
///
/// Journals the group up front as one batch — the same durable record a
/// parallel batch writes, so recovery sees every item as possibly started —
/// then settles the whole group under one jobs lock and one buffered journal
/// write. A stop-on-error failure stops the job after the group settles; the
/// items the OS already trashed are recorded as done, because they are.
fn trash_group_step(
    shared: &Arc<Shared>,
    id: u64,
    indices: &[usize],
    items: &[PlanItem],
    policy: ConflictPolicy,
    cache: &JobExecutionCache,
) -> bool {
    let Some(control) = start_grouped_step(shared, id, indices, items) else {
        return false;
    };
    let ctx = ItemContext {
        provider: &*shared.provider,
        policy,
        control,
        progress: None,
        staging_tag: None,
        on_copy_path: None,
        force_generic_copy: false,
        require_copy_proof: false,
        fast_write: false,
        source_stays: false,
        trash: &*shared.trash,
        overwrite_backup: None,
    };
    let trash_paths: Vec<quickthorn_vfs::VPath> =
        items.iter().map(|i| i.target().clone()).collect();
    let preserved_before = engine_undo::capture_preserved_guards_for_paths(shared, &trash_paths);
    let outcomes = execute_trash_group(items, &ctx);
    settle_grouped_outcomes(
        shared,
        id,
        indices,
        items,
        outcomes,
        cache,
        preserved_before,
    )
}

/// One grouped OS trash-purge call over `items` ([`execute_trash_purge_group`]).
/// Returns whether the job's loop goes on.
fn trash_purge_group_step(
    shared: &Arc<Shared>,
    id: u64,
    indices: &[usize],
    items: &[PlanItem],
    policy: ConflictPolicy,
    cache: &JobExecutionCache,
) -> bool {
    let Some(control) = start_grouped_step(shared, id, indices, items) else {
        return false;
    };
    let ctx = ItemContext {
        provider: &*shared.provider,
        policy,
        control,
        progress: None,
        staging_tag: None,
        on_copy_path: None,
        force_generic_copy: false,
        require_copy_proof: false,
        fast_write: false,
        source_stays: false,
        trash: &*shared.trash,
        overwrite_backup: None,
    };
    let outcomes = execute_trash_purge_group(items, &ctx);
    settle_grouped_outcomes(shared, id, indices, items, outcomes, cache, Vec::new())
}

fn start_grouped_step(
    shared: &Arc<Shared>,
    id: u64,
    indices: &[usize],
    items: &[PlanItem],
) -> Option<Control> {
    let tags: Vec<(usize, StagingTag, &quickthorn_vfs::VPath)> = indices
        .iter()
        .zip(items)
        .filter_map(|(&index, item)| {
            staging_tag_for(id, index).map(|tag| (index, tag, item.target()))
        })
        .collect();
    let started: Vec<(usize, &str, &quickthorn_vfs::VPath)> = tags
        .iter()
        .map(|(index, tag, target)| (*index, tag.as_str(), *target))
        .collect();
    if let Err(err) = journal_write(shared, |journal| {
        journal.starting_batch(JobId::new(id), &started)
    }) {
        fail_job(shared, id, &err);
        return None;
    }
    let mut jobs = lock(&shared.jobs);
    let record = jobs.get_mut(&id)?;
    if let (Some(&first_index), Some(first_item)) = (indices.first(), items.first()) {
        start_in_flight(
            record,
            first_index,
            CurrentItem {
                path: first_item.target().display(),
                source: None,
                total: first_item.known_bytes(),
                verification: None,
                transferred: WorkTotal::Unknown,
            },
            shared.clock.now(),
            false,
        );
    }
    Some(record.control.clone())
}

fn settle_grouped_outcomes(
    shared: &Arc<Shared>,
    id: u64,
    indices: &[usize],
    items: &[PlanItem],
    outcomes: Vec<Executed>,
    cache: &JobExecutionCache,
    preserved_before: Vec<crate::PreservedTargetGuard>,
) -> bool {
    let provider_identity = cache.validated_identity(shared);
    let mut failed_stop = false;
    let mut parked = None;
    let mut settled_items: Vec<(usize, Settled)> = Vec::with_capacity(indices.len());
    let has_pending_failures;

    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return false;
        };
        let mut succeeded_roots: Vec<quickthorn_vfs::VPath> = Vec::new();
        for ((&index, item), mut outcome) in indices.iter().zip(items).zip(outcomes) {
            if !preserved_before.is_empty() && matches!(outcome, Executed::Done { .. }) {
                succeeded_roots.push(item.target().clone());
            }
            // Deduplicate identical TrashPurge undo-barrier reasons once the job
            // already recorded one, avoiding thousands of duplicate journal strings.
            if item.action() == crate::ItemAction::TrashPurge
                && !record.undo_facts.unavailable_reasons.is_empty()
            {
                if let Executed::Done { mutations, .. } = &mut outcome {
                    mutations.retain(|m| !matches!(m, ItemMutation::Irreversible { .. }));
                }
            }
            let settled = checkpoint_item(
                shared,
                record,
                index,
                std::slice::from_ref(item),
                outcome,
                0,
                &provider_identity,
            );
            failed_stop |= settled.failed_stop;
            if parked.is_none() {
                parked.clone_from(&settled.parked);
            }
            settled_items.push((index, settled));
        }
        if !preserved_before.is_empty() && !succeeded_roots.is_empty() {
            let kept: Vec<_> = preserved_before
                .into_iter()
                .filter(|guard| {
                    let target_segs = guard.target.path().segments();
                    succeeded_roots.iter().any(|root| {
                        let root_segs = root.segments();
                        target_segs.len() >= root_segs.len()
                            && target_segs[..root_segs.len()] == *root_segs
                    })
                })
                .collect();
            if !kept.is_empty() {
                record.undo_facts.preserved_targets.extend(kept);
            }
        }
        clear_in_flight(record);
        has_pending_failures = !record.pending_failures.is_empty();
        evict_global_outcomes(shared, &mut jobs);
        shared.touch(&mut jobs, id)
    };

    if let Err(err) = journal_settled_batch(shared, id, &settled_items) {
        fail_job(shared, id, &err);
        return false;
    }
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    if !failed_stop && parked.is_none() && !has_pending_failures {
        return true;
    }
    let event = match publish_stop(shared, id, parked, failed_stop) {
        Ok(event) => event,
        Err(err) => {
            fail_job(shared, id, &err);
            return false;
        }
    };
    // A terminal stop notifies its own, newer generation (see `mark_stopped`).
    let superseded = mark_stopped(shared, id);
    if let (false, Some(event)) = (superseded, event) {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    false
}

/// Write every settled item's `Finished` records in a single buffered journal
/// batch (handling any managed relocations, pending failures, or expansions
/// identically to [`journal_settled`]).
fn journal_settled_batch(
    shared: &Arc<Shared>,
    id: u64,
    settled_items: &[(usize, Settled)],
) -> Result<()> {
    let has_special = settled_items.iter().any(|(_, settled)| {
        settled.expanded.is_some()
            || settled.finished.iter().any(|(_, outcome, _, facts)| {
                *outcome == ItemOutcome::Done && facts.managed_relocation.is_some()
            })
    });
    if has_special {
        for (index, settled) in settled_items {
            journal_settled(shared, id, *index, settled)?;
        }
        return Ok(());
    }
    let mut batch: Vec<FinishedBatchEntry<'_>> = Vec::with_capacity(settled_items.len());
    for (index, settled) in settled_items {
        for (finished, outcome, bytes, facts) in &settled.finished {
            batch.push(FinishedBatchEntry {
                index: *finished,
                outcome: *outcome,
                bytes: *bytes,
                effects: &facts.effects,
                unavailable_reasons: &facts.unavailable_reasons,
                transfer: (*finished == *index)
                    .then_some(settled.transfer.as_ref())
                    .flatten(),
                trash_failure: (*finished == *index)
                    .then_some(settled.trash_failure)
                    .flatten(),
                recreated_parents: if *finished == *index {
                    &settled.recreated_parents
                } else {
                    &[]
                },
            });
        }
    }
    if !batch.is_empty() {
        journal_write(shared, |journal| {
            journal.finished_batch(JobId::new(id), &batch)
        })?;
    }
    for (_, settled) in settled_items {
        if let Some(failure) = &settled.failure {
            journal_write(shared, |journal| {
                journal.pending_failure(JobId::new(id), failure)
            })?;
        }
    }
    Ok(())
}

/// Partition positions `0..items.len()` into directory-sharded slices of at
/// most [`DELETE_SLICE_MAX`] items so parallel workers hit disjoint parent
/// directories on tree deletes and chunk large flat folders cleanly.
fn partition_delete_slices(items: &[PlanItem]) -> Vec<Vec<usize>> {
    let mut slices = Vec::new();
    let mut pos = 0usize;
    while pos < items.len() {
        let parent_segs = items[pos]
            .target()
            .segments()
            .split_last()
            .map(|(_, parent)| parent);
        let start = pos;
        pos += 1;
        while pos < items.len() && (pos - start) < DELETE_SLICE_MAX {
            let next_parent = items[pos]
                .target()
                .segments()
                .split_last()
                .map(|(_, parent)| parent);
            if next_parent == parent_segs {
                pos += 1;
            } else {
                break;
            }
        }
        slices.push((start..pos).collect());
    }
    slices
}

/// Maximum number of small-file sibling copies executed per amortized
/// [`VfsProvider::copy_batch`] slice (keeps open staging handles per worker
/// bounded and gives prompt cancel/pause response).
const COPY_SLICE_MAX: usize = 64;

/// Maximum planned file size routed into [`VfsProvider::copy_batch`]. Larger
/// files skip the sibling small-file open+stat probe and go straight to
/// `fast_copy` / streaming (`run_item`).
const COPY_BATCH_SMALL_FILE_MAX_BYTES: u64 = 64 * 1024;

/// The same for new files that need no read-back check: on Windows the local
/// provider writes somewhat larger ones in one go as well.
const COPY_BATCH_WHOLE_FILE_MAX_BYTES: u64 = if cfg!(windows) {
    256 * 1024
} else {
    COPY_BATCH_SMALL_FILE_MAX_BYTES
};

/// Partition positions `0..items.len()` into `(source_parent, dest_parent)`
/// sibling slices of at most [`COPY_SLICE_MAX`] items, interleaved round-robin
/// across distinct parent-directory pairs so concurrent workers target disjoint
/// directories instead of contending on the same NTFS directory B-tree lock.
/// Returns `(slices, distinct_parent_pairs)`.
fn partition_copy_slices(items: &[PlanItem]) -> (Vec<Vec<usize>>, usize) {
    type ParentPair<'a> = (
        Option<&'a [quickthorn_vfs::VfsName]>,
        Option<&'a [quickthorn_vfs::VfsName]>,
    );
    fn parent_pair(item: &PlanItem) -> ParentPair<'_> {
        let src = item
            .source()
            .and_then(|p| p.segments().split_last().map(|(_, parent)| parent));
        let dst = item
            .target()
            .segments()
            .split_last()
            .map(|(_, parent)| parent);
        (src, dst)
    }
    let mut group_indices: HashMap<ParentPair<'_>, usize> = HashMap::new();
    let mut group_slices: Vec<std::collections::VecDeque<Vec<usize>>> = Vec::new();
    let mut pos = 0usize;
    while pos < items.len() {
        let pair = parent_pair(&items[pos]);
        let start = pos;
        pos += 1;
        while pos < items.len() && (pos - start) < COPY_SLICE_MAX {
            if parent_pair(&items[pos]) == pair {
                pos += 1;
            } else {
                break;
            }
        }
        let slice: Vec<usize> = (start..pos).collect();
        if let Some(&group_idx) = group_indices.get(&pair) {
            group_slices[group_idx].push_back(slice);
        } else {
            let group_idx = group_slices.len();
            group_indices.insert(pair, group_idx);
            let mut deque = std::collections::VecDeque::new();
            deque.push_back(slice);
            group_slices.push(deque);
        }
    }
    let distinct_groups = group_slices.len();
    let total_slices: usize = group_slices
        .iter()
        .map(std::collections::VecDeque::len)
        .sum();
    let mut slices = Vec::with_capacity(total_slices);
    loop {
        let mut pushed_any = false;
        for group in &mut group_slices {
            if let Some(slice) = group.pop_front() {
                slices.push(slice);
                pushed_any = true;
            }
        }
        if !pushed_any {
            break;
        }
    }
    (slices, distinct_groups)
}

/// Partition positions `0..items.len()` into contiguous `(source_parent,
/// dest_parent)` sibling slices of at most [`MOVE_SLICE_MAX`] items.
fn partition_move_slices(items: &[PlanItem]) -> Vec<Vec<usize>> {
    fn parent_pair(
        item: &PlanItem,
    ) -> (
        Option<&[quickthorn_vfs::VfsName]>,
        Option<&[quickthorn_vfs::VfsName]>,
    ) {
        let src = item
            .source()
            .and_then(|p| p.segments().split_last().map(|(_, parent)| parent));
        let dst = item
            .target()
            .segments()
            .split_last()
            .map(|(_, parent)| parent);
        (src, dst)
    }
    let mut slices = Vec::new();
    let mut pos = 0usize;
    while pos < items.len() {
        let pair = parent_pair(&items[pos]);
        let start = pos;
        pos += 1;
        while pos < items.len() && (pos - start) < MOVE_SLICE_MAX {
            if parent_pair(&items[pos]) == pair {
                pos += 1;
            } else {
                break;
            }
        }
        slices.push((start..pos).collect());
    }
    slices
}

/// Fast path for homogeneous no-replace `CopyFile` batches backed by a provider
/// implementing [`VfsProvider::copy_batch`] (local & mounted-local drives).
///
/// Executes each 32-item sibling slice with zero engine locks held, falls back
/// to [`run_item`] for any individual large file (`FastCopyFallback`), collision
/// under `Ask`, or unexpected error, and settles the entire slice under one
/// `shared.jobs` lock and one buffered `journal.finished_batch` write.
#[allow(clippy::too_many_arguments)]
fn copy_batch_step(
    workers: &mut crate::workers::JobWorkers,
    shared: &Arc<Shared>,
    id: u64,
    indices: Vec<usize>,
    items: Vec<PlanItem>,
    width: usize,
    policy: ConflictPolicy,
    durable_undo_provider: bool,
    halt: Arc<AtomicBool>,
    cache: &Arc<JobExecutionCache>,
) -> BatchEnd {
    let tags: Vec<(usize, StagingTag, &quickthorn_vfs::VPath)> = indices
        .iter()
        .zip(&items)
        .filter_map(|(&index, item)| {
            staging_tag_for(id, index).map(|tag| (index, tag, item.target()))
        })
        .collect();
    let started: Vec<(usize, &str, &quickthorn_vfs::VPath)> = tags
        .iter()
        .map(|(index, tag, target)| (*index, tag.as_str(), *target))
        .collect();
    if let Err(err) = journal_write(shared, |journal| {
        journal.starting_batch(JobId::new(id), &started)
    }) {
        return BatchEnd::failed(err);
    }

    let first_target_caps = items
        .first()
        .and_then(|first| cache.capabilities_at(shared, first.target()).ok());
    let scope = items.first().and_then(|first| {
        let src_scope = shared.provider.transfer_scope(first.source()?);
        let dst_scope = shared.provider.transfer_scope(first.target());
        Some((src_scope, dst_scope))
    });
    let (control, error_policy, fast_write, verify, wants_copy_proof) = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return BatchEnd::default();
        };
        if let Some(scope) = scope {
            if record.sample_scope != Some(scope) {
                record.samples.clear();
                record.sample_scope = Some(scope);
            }
        }
        let fast_write = record.spec.transfer_options.fast_write;
        let verify = record.spec.transfer_options.verify;
        let wants_copy_proof = durable_undo_provider && undo_origin(&record.spec.request).is_some();
        (
            record.control.clone(),
            record.spec.error_policy,
            fast_write,
            verify,
            wants_copy_proof,
        )
    };

    let require_copy_proof = !fast_write
        && wants_copy_proof
        && first_target_caps.is_some_and(|caps| caps.strong_mutation_proof);
    let whole_file_max = if verify {
        COPY_BATCH_SMALL_FILE_MAX_BYTES
    } else {
        COPY_BATCH_WHOLE_FILE_MAX_BYTES
    };
    let batch_opts = quickthorn_vfs::CopyBatchOptions {
        no_replace: true,
        require_proof: require_copy_proof,
        direct_new_file: fast_write && !verify,
    };
    let stop_on_error = error_policy != quickthorn_api::ErrorPolicy::Continue;
    let provider_identity = Arc::new(cache.validated_identity(shared));

    let tag_by_pos: Arc<Vec<Option<StagingTag>>> = Arc::new(
        indices
            .iter()
            .map(|&index| staging_tag_for(id, index))
            .collect(),
    );
    let (partitioned_slices, distinct_parent_pairs) = partition_copy_slices(&items);
    let slices = Arc::new(partitioned_slices);
    let indices = Arc::new(indices);
    let items = Arc::new(items);
    let next_slice = Arc::new(AtomicUsize::new(0));
    let parks = Arc::new(Mutex::new(Vec::new()));
    let failed_stop = Arc::new(AtomicBool::new(false));
    let fatal = Arc::new(Mutex::new(None));

    let pace = Arc::new(change_pace(
        shared,
        BatchKind::FileWork,
        &items,
        slices.len(),
        distinct_parent_pairs,
        width,
    ));

    let taken = Arc::new(TakenNames::new(policy));
    let in_groups = !verify && replaces_in_groups(policy, first_target_caps, cache.has_journal);
    let operation = {
        let taken = Arc::clone(&taken);
        let shared = Arc::clone(shared);
        let cache = Arc::clone(cache);
        let provider_identity = Arc::clone(&provider_identity);
        let tag_by_pos = Arc::clone(&tag_by_pos);
        let slices = Arc::clone(&slices);
        let indices = Arc::clone(&indices);
        let items = Arc::clone(&items);
        let next_slice = Arc::clone(&next_slice);
        let pace = Arc::clone(&pace);
        let halt = Arc::clone(&halt);
        let parks = Arc::clone(&parks);
        let failed_stop = Arc::clone(&failed_stop);
        let fatal = Arc::clone(&fatal);
        move || {
            let worker = pace.join();
            let mut worker_streams = engine_unpack::ItemStreams::default();
            let fail = |err: OpsError| {
                halt.store(true, Ordering::SeqCst);
                lock(&fatal).get_or_insert(err);
            };
            loop {
                if halt.load(Ordering::SeqCst)
                    || control.state() != ControlState::Run
                    || control.is_rate_limited()
                    || !pace.go_on(worker)
                {
                    break;
                }
                let slice_idx = next_slice.fetch_add(1, Ordering::Relaxed);
                let Some(slice) = slices.get(slice_idx) else {
                    break;
                };

                // Partition small files for `copy_batch` and send
                // larger planned files directly to `run_item` to avoid a
                // redundant open+stat probe inside `copy_batch_siblings`.
                let mut small_positions: Vec<usize> = Vec::with_capacity(slice.len());
                let mut batch_items: Vec<quickthorn_vfs::CopyBatchItem<'_>> =
                    Vec::with_capacity(slice.len());
                let mut direct_positions: Vec<usize> = Vec::new();
                let mut untried: Vec<usize> = Vec::new();
                for &pos in slice {
                    let Some(item) = items.get(pos) else {
                        continue;
                    };
                    // A ZIP member is a logical path below an archive, never
                    // an OS file. Keep the batched checkpoints but go straight
                    // to the worker's indexed decoder instead of trying an
                    // ordinary copy and falling back on every failed open.
                    if let Some(source) =
                        item.source().filter(|_| cache.local_zip_indices.is_empty())
                    {
                        let known_taken = taken.most() || item.collision().is_some();
                        if item.bytes() <= whole_file_max && !known_taken {
                            small_positions.push(pos);
                            batch_items.push(quickthorn_vfs::CopyBatchItem {
                                source,
                                dest: item.target(),
                                staging_tag: tag_by_pos.get(pos).and_then(Option::as_ref),
                            });
                            continue;
                        }
                        if item.bytes() <= whole_file_max && in_groups {
                            untried.push(pos);
                        }
                    }
                    direct_positions.push(pos);
                }

                // Execute amortized VFS copy_batch (or copy_batch_verified when
                // verification is enabled) with ZERO engine locks held.
                let batch_interrupted = || {
                    halt.load(Ordering::SeqCst)
                        || control.interrupted()
                        || control.is_rate_limited()
                };
                let raw_results = if !batch_items.is_empty() {
                    if verify {
                        let digest_bytes = |bytes: &[u8]| {
                            let mut hasher = crate::hashing::Sha256Hasher::new();
                            hasher.update(bytes);
                            hasher.finalize()
                        };
                        let mut before_publish = |entries: &[(usize, u64, [u8; 32])]| {
                            let journal_entries: Vec<(usize, &VPath, u64, [u8; 32])> = entries
                                .iter()
                                .filter_map(|&(batch_idx, bytes, digest)| {
                                    let pos = *small_positions.get(batch_idx)?;
                                    let plan_index = *indices.get(pos)?;
                                    let item = items.get(pos)?;
                                    Some((plan_index, item.target(), bytes, digest))
                                })
                                .collect();
                            if let Err(err) = journal_write(&shared, |journal| {
                                journal.verified_copy_batch(JobId::new(id), &journal_entries)
                            }) {
                                let msg = err.to_string();
                                // Preserve the fatal journal error and halt so
                                // affected items are never silently retried
                                // after a partial journal write.
                                fail(err);
                                return Err(VfsError::Other { message: msg });
                            }
                            Ok(())
                        };
                        shared.provider.copy_batch_verified(
                            &batch_items,
                            batch_opts,
                            false,
                            &batch_interrupted,
                            &digest_bytes,
                            &mut before_publish,
                        )
                    } else {
                        shared.provider.copy_batch(
                            &batch_items,
                            batch_opts,
                            // Let `copy_batch_step` decide stop-on-error/Ask fallback per item.
                            false,
                            &batch_interrupted,
                        )
                    }
                } else {
                    None
                };

                // Convert fast-path outcomes or run exact single-item `run_item` fallback
                // for any large file (`FastCopyFallback`), conflict under `Ask`, or error.
                // `from_batch` distinguishes direct `copy_batch` completions from `run_item`.
                let mut completed: Vec<(usize, usize, Executed, u64, bool)> =
                    Vec::with_capacity(slice.len());
                let mut slice_stopped = false;

                // Always drain EVERY already-published `Ok` outcome from
                // `raw_results` into `completed` even if an earlier sibling
                // halted/failed/interrupted, so no completed mutation on disk
                // is ever lost from checkpointing or the journal.
                taken.count(raw_results.as_deref());
                let mut replaced = HashMap::new();
                if let (true, Ok(identity)) = (in_groups, &*provider_identity) {
                    let candidates =
                        taken_positions(&small_positions, raw_results.as_deref(), &untried)
                            .into_iter()
                            .filter_map(|pos| {
                                Some(engine_replace::Candidate {
                                    pos,
                                    index: *indices.get(pos)?,
                                    source: items.get(pos)?.source()?,
                                    target: items.get(pos)?.target(),
                                })
                            })
                            .collect();
                    match engine_replace::replace(
                        &shared,
                        id,
                        identity,
                        policy,
                        candidates,
                        |ready| {
                            let batch: Vec<_> = ready
                                .iter()
                                .map(|candidate| quickthorn_vfs::CopyBatchItem {
                                    source: candidate.source,
                                    dest: candidate.target,
                                    staging_tag: tag_by_pos
                                        .get(candidate.pos)
                                        .and_then(Option::as_ref),
                                })
                                .collect();
                            let results = shared.provider.copy_batch(
                                &batch,
                                batch_opts,
                                false,
                                &batch_interrupted,
                            );
                            ready
                                .iter()
                                .zip(results.unwrap_or_default())
                                .map(|(candidate, result)| {
                                    let report = result?.ok()?;
                                    Some(crate::runner::copy_batch_done(
                                        candidate.target,
                                        report.bytes_copied,
                                        report.proof,
                                        fast_write,
                                    ))
                                })
                                .collect()
                        },
                    ) {
                        Ok(done) => replaced = done,
                        Err(error) => fail(error),
                    }
                    for pos in &untried {
                        if let Some(executed) = replaced.remove(pos) {
                            direct_positions.retain(|other| other != pos);
                            if let Some(&index) = indices.get(*pos) {
                                completed.push((*pos, index, executed, 0, true));
                            }
                        }
                    }
                }
                match raw_results {
                    Some(results) => {
                        for (&pos, outcome_opt) in small_positions.iter().zip(results) {
                            let Some(res) = outcome_opt else {
                                continue;
                            };
                            let (Some(&index), Some(item)) = (indices.get(pos), items.get(pos))
                            else {
                                continue;
                            };
                            if let Some(executed) = replaced.remove(&pos) {
                                completed.push((pos, index, executed, 0, true));
                                continue;
                            }
                            match res {
                                Ok(report) => {
                                    let executed = crate::runner::copy_batch_done(
                                        item.target(),
                                        report.bytes_copied,
                                        report.proof,
                                        fast_write,
                                    );
                                    completed.push((pos, index, executed, 0, true));
                                }
                                Err(VfsError::AlreadyExists { .. })
                                    if policy == ConflictPolicy::Skip =>
                                {
                                    if !slice_stopped
                                        && !halt.load(Ordering::SeqCst)
                                        && control.state() == ControlState::Run
                                    {
                                        completed.push((pos, index, Executed::Skipped, 0, true));
                                    }
                                }
                                Err(
                                    err @ (VfsError::VerifyMismatch { .. }
                                    | VfsError::VerifyUnreadable { .. }),
                                ) => {
                                    // Always preserve every returned verification
                                    // failure (even if an earlier sibling stopped
                                    // the slice, halted, or paused) so no genuine
                                    // verification failure is ever dropped or
                                    // silently retried under Ask/Resume.
                                    completed.push((
                                        pos,
                                        index,
                                        Executed::RetryableFailed {
                                            error: err,
                                            proof: crate::RetryProof::AtomicStagingAbandoned,
                                        },
                                        0,
                                        true,
                                    ));
                                    if stop_on_error {
                                        slice_stopped = true;
                                    }
                                }
                                Err(_) => {
                                    if slice_stopped
                                        || halt.load(Ordering::SeqCst)
                                        || control.state() != ControlState::Run
                                        || control.is_rate_limited()
                                    {
                                        slice_stopped = true;
                                        continue;
                                    }
                                    let members = std::slice::from_ref(item);
                                    match run_item(
                                        &shared,
                                        id,
                                        index,
                                        members,
                                        policy,
                                        control.clone(),
                                        durable_undo_provider,
                                        false,
                                        &cache,
                                        Some(&mut worker_streams),
                                    ) {
                                        Ok((outcome, announced)) => {
                                            let stop_now = matches!(
                                                outcome,
                                                Executed::Parked(_) | Executed::Interrupted
                                            ) || (stop_on_error
                                                && matches!(
                                                    outcome,
                                                    Executed::Failed(_)
                                                        | Executed::FailedWithKind { .. }
                                                        | Executed::RetryableFailed { .. }
                                                        | Executed::FailedWithMutations { .. }
                                                ));
                                            completed.push((pos, index, outcome, announced, false));
                                            if stop_now {
                                                slice_stopped = true;
                                            }
                                        }
                                        Err(err) => {
                                            fail(err);
                                            slice_stopped = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None => {
                        direct_positions.splice(0..0, small_positions);
                    }
                }
                if !slice_stopped {
                    for pos in direct_positions {
                        if halt.load(Ordering::SeqCst) || control.state() != ControlState::Run {
                            break;
                        }
                        let (Some(&index), Some(item)) = (indices.get(pos), items.get(pos)) else {
                            continue;
                        };
                        let members = std::slice::from_ref(item);
                        match run_item(
                            &shared,
                            id,
                            index,
                            members,
                            policy,
                            control.clone(),
                            durable_undo_provider,
                            false,
                            &cache,
                            Some(&mut worker_streams),
                        ) {
                            Ok((outcome, announced)) => {
                                let stop_now =
                                    matches!(outcome, Executed::Parked(_) | Executed::Interrupted)
                                        || (stop_on_error
                                            && matches!(
                                                outcome,
                                                Executed::Failed(_)
                                                    | Executed::FailedWithKind { .. }
                                                    | Executed::RetryableFailed { .. }
                                                    | Executed::FailedWithMutations { .. }
                                            ));
                                completed.push((pos, index, outcome, announced, false));
                                if stop_now {
                                    break;
                                }
                            }
                            Err(err) => {
                                fail(err);
                                break;
                            }
                        }
                    }
                }

                if completed.is_empty() {
                    continue;
                }

                let mut settled_items: Vec<(usize, Settled)> = Vec::with_capacity(completed.len());
                let event = {
                    let mut jobs = lock(&shared.jobs);
                    let Some(record) = jobs.get_mut(&id) else {
                        halt.store(true, Ordering::SeqCst);
                        break;
                    };
                    let now = shared.clock.now();
                    for (pos, index, outcome, announced_bytes, from_batch) in completed {
                        let Some(item) = items.get(pos) else {
                            continue;
                        };
                        if from_batch {
                            start_in_flight(
                                record,
                                index,
                                CurrentItem {
                                    path: item.target().display(),
                                    source: item.source().map(VPath::display),
                                    total: item.known_bytes(),
                                    verification: None,
                                    transferred: WorkTotal::Known(0),
                                },
                                now,
                                true,
                            );
                        }
                        let settled = checkpoint_item(
                            &shared,
                            record,
                            index,
                            std::slice::from_ref(item),
                            outcome,
                            announced_bytes,
                            &provider_identity,
                        );
                        if settled.failure.is_some() {
                            halt.store(true, Ordering::SeqCst);
                        }
                        if settled.failed_stop {
                            failed_stop.store(true, Ordering::SeqCst);
                            halt.store(true, Ordering::SeqCst);
                        }
                        if let Some(parked) = settled.parked.clone() {
                            lock(&parks).push(parked);
                            halt.store(true, Ordering::SeqCst);
                        }
                        settled_items.push((index, settled));
                    }
                    evict_global_outcomes(&shared, &mut jobs);
                    shared.touch(&mut jobs, id)
                };

                if let Err(err) = journal_settled_batch(&shared, id, &settled_items) {
                    fail(err);
                }
                if let Some(event) = event {
                    (shared.sink)(event);
                }
                shared.changed.notify_all();
                pace.did(
                    slice
                        .iter()
                        .filter_map(|&pos| items.get(pos))
                        .map(|item| crate::pace::weight(item.bytes()))
                        .sum(),
                );
            }
        }
    };

    if let Err(error) = workers.run(pace.width, operation) {
        return BatchEnd::failed(OpsError::Vfs(VfsError::Other {
            message: format!("cannot run copy batch workers: {error}"),
        }));
    }
    if !halt.load(Ordering::SeqCst) {
        pace.finish();
    }

    let fatal = lock(&fatal).take();
    let parked = lock(&parks).drain(..).min_by_key(|(index, _)| *index);
    BatchEnd {
        fatal,
        failed_stop: failed_stop.load(Ordering::SeqCst),
        parked,
        halted: halt.load(Ordering::SeqCst),
    }
}

/// Fast path for homogeneous no-replace `MoveEntry` batches backed by a
/// provider implementing [`VfsProvider::rename_batch`].
///
/// Executes each sibling slice with zero engine locks held, falls back to
/// [`run_item`] for any directory/symlink/conflict/error, halts cleanly on
/// `CrossDevice` so `run_job` expands the cross-volume move, and settles the
/// entire slice under one `shared.jobs` lock and one `journal_settled_batch`.
#[allow(clippy::too_many_arguments)]
fn move_batch_step(
    workers: &mut crate::workers::JobWorkers,
    shared: &Arc<Shared>,
    id: u64,
    indices: Vec<usize>,
    items: Vec<PlanItem>,
    width: usize,
    policy: ConflictPolicy,
    durable_undo_provider: bool,
    halt: Arc<AtomicBool>,
    cache: &Arc<JobExecutionCache>,
) -> BatchEnd {
    let tags: Vec<(usize, StagingTag, &quickthorn_vfs::VPath)> = indices
        .iter()
        .zip(&items)
        .filter_map(|(&index, item)| {
            staging_tag_for(id, index).map(|tag| (index, tag, item.target()))
        })
        .collect();
    let started: Vec<(usize, &str, &quickthorn_vfs::VPath)> = tags
        .iter()
        .map(|(index, tag, target)| (*index, tag.as_str(), *target))
        .collect();
    if let Err(err) = journal_write(shared, |journal| {
        journal.starting_batch(JobId::new(id), &started)
    }) {
        return BatchEnd::failed(err);
    }

    let (control, error_policy) = {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return BatchEnd::default();
        };
        (record.control.clone(), record.spec.error_policy)
    };

    let stop_on_error = error_policy != quickthorn_api::ErrorPolicy::Continue;
    let provider_identity = Arc::new(cache.validated_identity(shared));
    let batch_opts = quickthorn_vfs::RenameBatchOptions {
        no_replace: true,
        capture_identity: durable_undo_provider,
    };

    let slices = Arc::new(partition_move_slices(&items));
    let indices = Arc::new(indices);
    let items = Arc::new(items);
    let next_slice = Arc::new(AtomicUsize::new(0));
    let parks = Arc::new(Mutex::new(Vec::new()));
    let failed_stop = Arc::new(AtomicBool::new(false));
    let fatal = Arc::new(Mutex::new(None));

    // `LocalProvider::rename_batch` lets only one thread at a time rename in a
    // folder, so these only overlap in different ones.
    let pace = Arc::new(change_pace(
        shared,
        BatchKind::Move,
        &items,
        slices.len(),
        folders_of(&items, &slices),
        width,
    ));

    let taken = Arc::new(TakenNames::new(policy));
    let in_groups = !lock(&shared.jobs)
        .get(&id)
        .is_none_or(|record| record.spec.transfer_options.verify)
        && replaces_in_groups(
            policy,
            items
                .first()
                .and_then(|first| cache.capabilities_at(shared, first.target()).ok()),
            cache.has_journal,
        );
    let operation = {
        let taken = Arc::clone(&taken);
        let shared = Arc::clone(shared);
        let cache = Arc::clone(cache);
        let provider_identity = Arc::clone(&provider_identity);
        let slices = Arc::clone(&slices);
        let indices = Arc::clone(&indices);
        let items = Arc::clone(&items);
        let next_slice = Arc::clone(&next_slice);
        let pace = Arc::clone(&pace);
        let halt = Arc::clone(&halt);
        let parks = Arc::clone(&parks);
        let failed_stop = Arc::clone(&failed_stop);
        let fatal = Arc::clone(&fatal);
        move || {
            let worker = pace.join();
            let mut worker_streams = engine_unpack::ItemStreams::default();
            let fail = |err: OpsError| {
                halt.store(true, Ordering::SeqCst);
                lock(&fatal).get_or_insert(err);
            };
            loop {
                if halt.load(Ordering::SeqCst)
                    || control.state() != ControlState::Run
                    || !pace.go_on(worker)
                {
                    break;
                }
                let slice_idx = next_slice.fetch_add(1, Ordering::Relaxed);
                let Some(slice) = slices.get(slice_idx) else {
                    break;
                };

                let batch_items: Vec<quickthorn_vfs::RenameBatchItem<'_>> = slice
                    .iter()
                    .filter_map(|&pos| {
                        let item = items.get(pos)?;
                        let source = item.source()?;
                        Some(quickthorn_vfs::RenameBatchItem {
                            source,
                            dest: item.target(),
                        })
                    })
                    .collect();

                let batch_sources: Vec<VPath> =
                    batch_items.iter().map(|item| item.source.clone()).collect();
                let preserved_before =
                    engine_undo::capture_preserved_guards_for_paths(&shared, &batch_sources);

                let known_taken = taken.most()
                    || slice.iter().any(|&pos| {
                        items
                            .get(pos)
                            .is_some_and(|item| item.collision().is_some())
                    });
                let raw_results = if batch_items.len() == slice.len() && !known_taken {
                    shared
                        .provider
                        .rename_batch(&batch_items, batch_opts, false, &|| {
                            halt.load(Ordering::SeqCst) || control.interrupted()
                        })
                } else {
                    None
                };

                let mut completed: Vec<(usize, usize, Executed, u64, bool)> =
                    Vec::with_capacity(slice.len());
                let mut succeeded_sources: HashSet<VPath> = HashSet::new();
                let mut slice_stopped = false;

                // Always drain EVERY already-renamed `Ok` outcome from
                // `raw_results` into `completed` even if an earlier sibling
                // hit a conflict/cross-device/interruption, so no committed
                // rename on disk is ever missing from checkpoint or journal.
                taken.count(raw_results.as_deref());
                let mut replaced = HashMap::new();
                if let (true, Ok(identity)) = (in_groups, &*provider_identity) {
                    let untried: &[usize] = if raw_results.is_none() && known_taken {
                        slice
                    } else {
                        &[]
                    };
                    let candidates = taken_positions(slice, raw_results.as_deref(), untried)
                        .into_iter()
                        .filter_map(|pos| {
                            Some(engine_replace::Candidate {
                                pos,
                                index: *indices.get(pos)?,
                                source: items.get(pos)?.source()?,
                                target: items.get(pos)?.target(),
                            })
                        })
                        .collect();
                    match engine_replace::replace(
                        &shared,
                        id,
                        identity,
                        policy,
                        candidates,
                        |ready| {
                            let batch: Vec<_> = ready
                                .iter()
                                .map(|candidate| quickthorn_vfs::RenameBatchItem {
                                    source: candidate.source,
                                    dest: candidate.target,
                                })
                                .collect();
                            let results =
                                shared
                                    .provider
                                    .rename_batch(&batch, batch_opts, false, &|| {
                                        halt.load(Ordering::SeqCst) || control.interrupted()
                                    });
                            ready
                                .iter()
                                .zip(results.unwrap_or_default())
                                .map(|(candidate, result)| {
                                    let report = result?.ok()?;
                                    let bytes = items.get(candidate.pos)?.bytes();
                                    Some(crate::runner::move_batch_done(
                                        candidate.source,
                                        candidate.target,
                                        bytes,
                                        report.identity,
                                    ))
                                })
                                .collect()
                        },
                    ) {
                        Ok(done) => replaced = done,
                        Err(error) => fail(error),
                    }
                    if !preserved_before.is_empty() {
                        succeeded_sources.extend(
                            replaced
                                .iter()
                                .filter(|(_, executed)| matches!(executed, Executed::Done { .. }))
                                .filter_map(|(&pos, _)| items.get(pos)?.source().cloned()),
                        );
                    }
                }
                match raw_results {
                    Some(results) => {
                        for (&pos, outcome_opt) in slice.iter().zip(results) {
                            let Some(res) = outcome_opt else {
                                continue;
                            };
                            let (Some(&index), Some(item)) = (indices.get(pos), items.get(pos))
                            else {
                                continue;
                            };
                            if let Some(executed) = replaced.remove(&pos) {
                                completed.push((pos, index, executed, 0, true));
                                continue;
                            }
                            match res {
                                Ok(report) => {
                                    if let Some(source) = item.source() {
                                        if !preserved_before.is_empty() {
                                            succeeded_sources.insert(source.clone());
                                        }
                                        let executed = crate::runner::move_batch_done(
                                            source,
                                            item.target(),
                                            item.bytes(),
                                            report.identity,
                                        );
                                        completed.push((pos, index, executed, 0, true));
                                    }
                                }
                                Err(VfsError::AlreadyExists { .. })
                                    if policy == ConflictPolicy::Skip =>
                                {
                                    if !slice_stopped
                                        && !halt.load(Ordering::SeqCst)
                                        && control.state() == ControlState::Run
                                    {
                                        completed.push((pos, index, Executed::Skipped, 0, true));
                                    }
                                }
                                Err(VfsError::CrossDevice { .. }) => {
                                    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
                                        record.disable_move_batching = true;
                                    }
                                    halt.store(true, Ordering::SeqCst);
                                    slice_stopped = true;
                                }
                                Err(_) => {
                                    if slice_stopped
                                        || halt.load(Ordering::SeqCst)
                                        || control.state() != ControlState::Run
                                    {
                                        slice_stopped = true;
                                        continue;
                                    }
                                    let members = std::slice::from_ref(item);
                                    match run_item(
                                        &shared,
                                        id,
                                        index,
                                        members,
                                        policy,
                                        control.clone(),
                                        durable_undo_provider,
                                        false,
                                        &cache,
                                        Some(&mut worker_streams),
                                    ) {
                                        Ok((Executed::Expanded(_), _)) => {
                                            if let Some(record) = lock(&shared.jobs).get_mut(&id) {
                                                record.disable_move_batching = true;
                                            }
                                            halt.store(true, Ordering::SeqCst);
                                            slice_stopped = true;
                                        }
                                        Ok((outcome, announced)) => {
                                            let stop_now = matches!(
                                                outcome,
                                                Executed::Parked(_) | Executed::Interrupted
                                            ) || (stop_on_error
                                                && matches!(
                                                    outcome,
                                                    Executed::Failed(_)
                                                        | Executed::FailedWithKind { .. }
                                                        | Executed::RetryableFailed { .. }
                                                        | Executed::FailedWithMutations { .. }
                                                ));
                                            completed.push((pos, index, outcome, announced, false));
                                            if stop_now {
                                                slice_stopped = true;
                                            }
                                        }
                                        Err(err) => {
                                            fail(err);
                                            slice_stopped = true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    None => {
                        for &pos in slice {
                            if let (Some(executed), Some(&index)) =
                                (replaced.remove(&pos), indices.get(pos))
                            {
                                completed.push((pos, index, executed, 0, true));
                            }
                        }
                        for &pos in slice {
                            if completed.iter().any(|(done, ..)| *done == pos) {
                                continue;
                            }
                            if halt.load(Ordering::SeqCst) || control.state() != ControlState::Run {
                                break;
                            }
                            let (Some(&index), Some(item)) = (indices.get(pos), items.get(pos))
                            else {
                                continue;
                            };
                            let members = std::slice::from_ref(item);
                            match run_item(
                                &shared,
                                id,
                                index,
                                members,
                                policy,
                                control.clone(),
                                durable_undo_provider,
                                false,
                                &cache,
                                Some(&mut worker_streams),
                            ) {
                                Ok((Executed::Expanded(_), _)) => {
                                    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
                                        record.disable_move_batching = true;
                                    }
                                    halt.store(true, Ordering::SeqCst);
                                    break;
                                }
                                Ok((outcome, announced)) => {
                                    let stop_now = matches!(
                                        outcome,
                                        Executed::Parked(_) | Executed::Interrupted
                                    ) || (stop_on_error
                                        && matches!(
                                            outcome,
                                            Executed::Failed(_)
                                                | Executed::FailedWithKind { .. }
                                                | Executed::RetryableFailed { .. }
                                                | Executed::FailedWithMutations { .. }
                                        ));
                                    completed.push((pos, index, outcome, announced, false));
                                    if stop_now {
                                        break;
                                    }
                                }
                                Err(err) => {
                                    fail(err);
                                    break;
                                }
                            }
                        }
                    }
                }

                if completed.is_empty() {
                    continue;
                }

                let mut settled_items: Vec<(usize, Settled)> = Vec::with_capacity(completed.len());
                let event = {
                    let mut jobs = lock(&shared.jobs);
                    let Some(record) = jobs.get_mut(&id) else {
                        halt.store(true, Ordering::SeqCst);
                        break;
                    };
                    let now = shared.clock.now();
                    for (pos, index, outcome, announced_bytes, from_batch) in completed {
                        let Some(item) = items.get(pos) else {
                            continue;
                        };
                        if from_batch {
                            start_in_flight(
                                record,
                                index,
                                CurrentItem {
                                    path: item.target().display(),
                                    source: item.source().map(VPath::display),
                                    total: item.known_bytes(),
                                    verification: None,
                                    transferred: WorkTotal::Known(0),
                                },
                                now,
                                false,
                            );
                        }
                        let settled = checkpoint_item(
                            &shared,
                            record,
                            index,
                            std::slice::from_ref(item),
                            outcome,
                            announced_bytes,
                            &provider_identity,
                        );
                        if settled.failure.is_some() {
                            halt.store(true, Ordering::SeqCst);
                        }
                        if settled.failed_stop {
                            failed_stop.store(true, Ordering::SeqCst);
                            halt.store(true, Ordering::SeqCst);
                        }
                        if let Some(parked) = settled.parked.clone() {
                            lock(&parks).push(parked);
                            halt.store(true, Ordering::SeqCst);
                        }
                        settled_items.push((index, settled));
                    }
                    if !preserved_before.is_empty() && !succeeded_sources.is_empty() {
                        record.undo_facts.preserved_targets.extend(
                            preserved_before.into_iter().filter(|guard| {
                                succeeded_sources.iter().any(|src| {
                                    guard.target.path() == src
                                        || guard
                                            .target
                                            .path()
                                            .segments()
                                            .starts_with(src.segments())
                                })
                            }),
                        );
                    }
                    evict_global_outcomes(&shared, &mut jobs);
                    shared.touch(&mut jobs, id)
                };

                if let Err(err) = journal_settled_batch(&shared, id, &settled_items) {
                    fail(err);
                }
                if let Some(event) = event {
                    (shared.sink)(event);
                }
                shared.changed.notify_all();
                pace.did(slice.len() as u64 * crate::pace::weight(0));
            }
        }
    };

    if let Err(error) = workers.run(pace.width, operation) {
        return BatchEnd::failed(OpsError::Vfs(VfsError::Other {
            message: format!("cannot run move batch workers: {error}"),
        }));
    }
    if !halt.load(Ordering::SeqCst) {
        pace.finish();
    }

    let fatal = lock(&fatal).take();
    let parked = lock(&parks).drain(..).min_by_key(|(index, _)| *index);
    BatchEnd {
        fatal,
        failed_stop: failed_stop.load(Ordering::SeqCst),
        parked,
        halted: halt.load(Ordering::SeqCst),
    }
}

/// Fast path for homogeneous permanent-delete batches
/// ([`BatchKind::RemoveFile`] and [`BatchKind::RemoveDir`]): a delete the user
/// asked for, or the originals of a cross-drive move ([`removes_moved_source`]).
/// The first original that cannot be removed ends the batch, and its guard then
/// keeps the ones that are left.
///
/// Shards work by parent directory into slices of at most [`DELETE_SLICE_MAX`]
/// items, executes each slice through [`VfsProvider::delete_batch`] with zero
/// engine locks held, then checkpoints and journals the whole slice in one
/// lock acquisition and one buffered journal write.
#[allow(clippy::too_many_arguments)]
fn delete_batch_step(
    workers: &mut crate::workers::JobWorkers,
    shared: &Arc<Shared>,
    id: u64,
    indices: Vec<usize>,
    items: Vec<PlanItem>,
    width: usize,
    (halt, beside_copies): (Arc<AtomicBool>, bool),
    cache: &Arc<JobExecutionCache>,
) -> BatchEnd {
    let tags: Vec<(usize, StagingTag, &quickthorn_vfs::VPath)> = indices
        .iter()
        .zip(&items)
        .filter_map(|(&index, item)| {
            staging_tag_for(id, index).map(|tag| (index, tag, item.target()))
        })
        .collect();
    let started: Vec<(usize, &str, &quickthorn_vfs::VPath)> = tags
        .iter()
        .map(|(index, tag, target)| (*index, tag.as_str(), *target))
        .collect();
    if let Err(err) = journal_write(shared, |journal| {
        journal.starting_batch(JobId::new(id), &started)
    }) {
        return BatchEnd::failed(err);
    }

    let mode = if items.first().is_some_and(PlanItem::is_directory_step) {
        quickthorn_vfs::DeleteMode::EmptyDirectory
    } else {
        quickthorn_vfs::DeleteMode::Single
    };
    let scope = items.first().map(|first| {
        let s = shared.provider.transfer_scope(first.target());
        (s, s)
    });
    let (control, error_policy) = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return BatchEnd::default();
        };
        // The speed shown is that of the copies running beside.
        if let Some(scope) = scope.filter(|_| !beside_copies) {
            if record.sample_scope != Some(scope) {
                record.samples.clear();
                record.sample_scope = Some(scope);
            }
        }
        if let (Some(&first_index), Some(first_item)) = (indices.first(), items.first()) {
            start_in_flight(
                record,
                first_index,
                CurrentItem {
                    path: first_item.target().display(),
                    source: None,
                    total: first_item.known_bytes(),
                    verification: None,
                    transferred: WorkTotal::Unknown,
                },
                shared.clock.now(),
                false,
            );
        }
        (record.control.clone(), record.spec.error_policy)
    };

    let stop_on_error = error_policy != quickthorn_api::ErrorPolicy::Continue;
    let guarded = items.first().is_some_and(PlanItem::is_guarded);
    // The folders that a move emptied, or did not.
    let after_move = guarded
        || items
            .first()
            .is_some_and(|item| item.action() == crate::ItemAction::RemoveEmptySourceDir);
    let slices = Arc::new(partition_delete_slices(&items));
    let indices = Arc::new(indices);
    let items = Arc::new(items);
    let next_slice = Arc::new(AtomicUsize::new(0));
    let failed_stop = Arc::new(AtomicBool::new(false));
    let fatal = Arc::new(Mutex::new(None));

    // Copies running beside them would blur what there is to learn.
    let folders = if beside_copies {
        1
    } else {
        folders_of(&items, &slices)
    };
    let pace = Arc::new(change_pace(
        shared,
        BatchKind::RemoveFile,
        &items,
        slices.len(),
        folders,
        width,
    ));
    let operation = {
        let shared = Arc::clone(shared);
        let cache = Arc::clone(cache);
        let slices = Arc::clone(&slices);
        let indices = Arc::clone(&indices);
        let items = Arc::clone(&items);
        let next_slice = Arc::clone(&next_slice);
        let pace = Arc::clone(&pace);
        let halt = Arc::clone(&halt);
        let failed_stop = Arc::clone(&failed_stop);
        let fatal = Arc::clone(&fatal);
        move || {
            let worker = pace.join();
            let fail = |err: OpsError| {
                halt.store(true, Ordering::SeqCst);
                lock(&fatal).get_or_insert(err);
            };
            loop {
                if halt.load(Ordering::SeqCst)
                    || control.state() != ControlState::Run
                    || !pace.go_on(worker)
                {
                    break;
                }
                let slice_idx = next_slice.fetch_add(1, Ordering::Relaxed);
                let Some(slice) = slices.get(slice_idx) else {
                    break;
                };
                let slice_paths: Vec<&VPath> = slice
                    .iter()
                    .filter_map(|&pos| items.get(pos).map(PlanItem::target))
                    .collect();
                let mut results = shared.provider.delete_batch(
                    &slice_paths,
                    mode,
                    stop_on_error && !after_move,
                    &|| halt.load(Ordering::SeqCst) || control.interrupted(),
                );
                if guarded {
                    // A read-only original is removed like any other.
                    for (&pos, result) in slice.iter().zip(&mut results) {
                        if let (Some(Err(VfsError::AccessDenied { .. })), Some(item)) =
                            (&result, items.get(pos))
                        {
                            *result = Some(crate::runner::remove_entry(item, &*shared.provider));
                        }
                    }
                }
                let skips = read_only::settle_slice(
                    &shared,
                    id,
                    slice,
                    (&indices[..], &items[..]),
                    &mut results,
                    after_move,
                    &halt,
                );
                let has_errors = results.iter().any(|res| matches!(res, Some(Err(_))));
                let settle_identity =
                    (after_move || has_errors).then(|| cache.validated_identity(&shared));

                let mut journal_rows: Vec<(
                    usize,
                    ItemOutcome,
                    u64,
                    JobUndoFacts,
                    Option<crate::journal::TransferOutcome>,
                )> = Vec::with_capacity(slice.len());
                let mut pending_failures: Vec<PendingFailure> = Vec::new();

                let event = {
                    let mut jobs = lock(&shared.jobs);
                    let Some(record) = jobs.get_mut(&id) else {
                        halt.store(true, Ordering::SeqCst);
                        break;
                    };
                    if let Some(&first_pos) = slice.first() {
                        // Copies may be running beside these; their item stays.
                        let ours = record
                            .current_index
                            .is_none_or(|index| indices.binary_search(&index).is_ok());
                        if let (true, Some(&first_idx), Some(first_item)) =
                            (ours, indices.get(first_pos), items.get(first_pos))
                        {
                            record.current_index = Some(first_idx);
                            record.current_item = Some(CurrentItem {
                                path: first_item.target().display(),
                                source: None,
                                total: first_item.known_bytes(),
                                verification: None,
                                transferred: WorkTotal::Unknown,
                            });
                        }
                    }
                    for (&pos, outcome_opt) in slice.iter().zip(results) {
                        let Some(res) = outcome_opt else {
                            continue;
                        };
                        let (Some(&index), Some(item)) = (indices.get(pos), items.get(pos)) else {
                            continue;
                        };
                        match res {
                            Ok(()) if !after_move => {
                                let bytes = item.bytes();
                                let reason = if record.undo_facts.unavailable_reasons.is_empty() {
                                    let msg = format!(
                                        "{} was permanently deleted and has no inverse",
                                        item.target().display()
                                    );
                                    record.undo_facts.unavailable_reasons.push(msg.clone());
                                    vec![msg]
                                } else {
                                    Vec::new()
                                };
                                settle_index(record, index, 1);
                                record.progress.items_done =
                                    record.progress.items_done.saturating_add(1);
                                record.progress.bytes_done =
                                    record.progress.bytes_done.saturating_add(bytes);
                                if is_file_item(item) {
                                    push_file_outcome_row(
                                        &shared,
                                        record,
                                        index,
                                        item.target().display(),
                                        FileOutcomeResult::Succeeded,
                                        WorkTotal::Unknown,
                                        item.known_bytes(),
                                    );
                                    record.files_succeeded =
                                        record.files_succeeded.saturating_add(1);
                                }
                                let facts = JobUndoFacts {
                                    unavailable_reasons: reason,
                                    ..Default::default()
                                };
                                journal_rows.push((index, ItemOutcome::Done, bytes, facts, None));
                            }
                            res => {
                                let failed = res.is_err();
                                let outcome = match res {
                                    Err(err) if !after_move => skips.executed(pos, err),
                                    res => crate::runner::settle_removal(item, res),
                                };
                                let identity = settle_identity
                                    .as_ref()
                                    .cloned()
                                    .unwrap_or_else(|| cache.validated_identity(&shared));
                                let settled = checkpoint_item(
                                    &shared,
                                    record,
                                    index,
                                    std::slice::from_ref(item),
                                    outcome,
                                    0,
                                    &identity,
                                );
                                if settled.failure.is_some() || (guarded && failed) {
                                    halt.store(true, Ordering::SeqCst);
                                }
                                if settled.failed_stop {
                                    failed_stop.store(true, Ordering::SeqCst);
                                    halt.store(true, Ordering::SeqCst);
                                }
                                for (finished_idx, outcome, bytes, facts) in settled.finished {
                                    journal_rows.push((
                                        finished_idx,
                                        outcome,
                                        bytes,
                                        facts,
                                        settled.transfer.clone().filter(|_| finished_idx == index),
                                    ));
                                }
                                if let Some(failure) = settled.failure {
                                    pending_failures.push(failure);
                                }
                            }
                        }
                    }
                    evict_global_outcomes(&shared, &mut jobs);
                    shared.touch(&mut jobs, id)
                };

                if !journal_rows.is_empty() {
                    let entries: Vec<FinishedBatchEntry<'_>> = journal_rows
                        .iter()
                        .map(
                            |(finished_idx, outcome, bytes, facts, transfer)| FinishedBatchEntry {
                                index: *finished_idx,
                                outcome: *outcome,
                                bytes: *bytes,
                                effects: &facts.effects,
                                unavailable_reasons: &facts.unavailable_reasons,
                                transfer: transfer.as_ref(),
                                trash_failure: None,
                                recreated_parents: &[],
                            },
                        )
                        .collect();
                    if let Err(err) = journal_write(&shared, |journal| {
                        journal.finished_batch(JobId::new(id), &entries)
                    }) {
                        fail(err);
                    }
                }
                for failure in &pending_failures {
                    if let Err(err) = journal_write(&shared, |journal| {
                        journal.pending_failure(JobId::new(id), failure)
                    }) {
                        fail(err);
                    }
                }
                if let Some(event) = event {
                    (shared.sink)(event);
                }
                shared.changed.notify_all();
                pace.did(slice.len() as u64 * crate::pace::weight(0));
            }
        }
    };

    if let Err(error) = workers.run(pace.width, operation) {
        return BatchEnd::failed(OpsError::Vfs(VfsError::Other {
            message: format!("cannot run item workers: {error}"),
        }));
    }
    if !halt.load(Ordering::SeqCst) {
        pace.finish();
    }

    let fatal = lock(&fatal).take();
    BatchEnd {
        fatal,
        failed_stop: failed_stop.load(Ordering::SeqCst),
        parked: None,
        halted: halt.load(Ordering::SeqCst),
    }
}

/// How a batch came to rest once its last worker stopped.
#[derive(Default)]
struct BatchEnd {
    /// The journal refused a record, or no worker could be started.
    fatal: Option<OpsError>,
    /// An item failed and the job stops on errors.
    failed_stop: bool,
    /// The first item that waits for an answer.
    parked: Option<(usize, crate::ParkedConflict)>,
    /// The batch ended before its last item.
    halted: bool,
}

impl BatchEnd {
    fn failed(error: OpsError) -> Self {
        Self {
            fatal: Some(error),
            halted: true,
            ..Self::default()
        }
    }
}

/// Publish how a batch ended. Returns whether the job's loop goes on.
fn conclude_batch(shared: &Arc<Shared>, id: u64, end: BatchEnd) -> bool {
    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
        clear_in_flight(record);
    }
    if let Some(err) = end.fatal {
        fail_job(shared, id, &err);
        return false;
    }
    if !end.failed_stop
        && end.parked.is_none()
        && lock(&shared.jobs)
            .get(&id)
            .is_none_or(|r| r.pending_failures.is_empty())
    {
        return true;
    }
    let event = match publish_stop(shared, id, end.parked, end.failed_stop) {
        Ok(event) => event,
        Err(err) => {
            fail_job(shared, id, &err);
            return false;
        }
    };
    // A terminal stop notifies its own, newer generation (see `mark_stopped`).
    let superseded = mark_stopped(shared, id);
    if let (false, Some(event)) = (superseded, event) {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    false
}

/// Remove the originals of files that are already moved while the next ones
/// are still being copied. The two sides are on different drives, so neither
/// waits for the other. `removals` run in their order, one batch at a time.
fn move_across_step(
    workers: &mut crate::workers::JobWorkers,
    shared: &Arc<Shared>,
    id: u64,
    removals: Vec<ItemBatch>,
    copies: ItemBatch,
    durable_undo_provider: bool,
    cache: &Arc<JobExecutionCache>,
) -> BatchEnd {
    let halt_copies = Arc::clone(&copies.halt);
    let remove = || {
        let mut workers = crate::workers::JobWorkers::default();
        let mut end = BatchEnd::default();
        for mut batch in removals {
            batch.beside_copies = true;
            let indices = batch.indices.clone();
            end = batch_step(
                &mut workers,
                shared,
                id,
                batch,
                durable_undo_provider,
                cache,
            );
            // A folder goes only after all that was in it.
            let all_gone = lock(&shared.jobs).get(&id).is_some_and(|record| {
                indices
                    .iter()
                    .all(|index| *index < record.cursor || record.finished_ahead.contains(index))
            });
            if end.halted || !all_gone {
                halt_copies.store(true, Ordering::SeqCst);
                break;
            }
        }
        end
    };
    std::thread::scope(|scope| {
        let removing = std::thread::Builder::new()
            .name("quickthorn-move".into())
            .spawn_scoped(scope, remove);
        let copied = batch_step(workers, shared, id, copies, durable_undo_provider, cache);
        let removed = match removing.map(std::thread::ScopedJoinHandle::join) {
            Ok(Ok(end)) => end,
            Ok(Err(panic)) => std::panic::resume_unwind(panic),
            Err(error) => BatchEnd::failed(OpsError::Vfs(VfsError::Other {
                message: format!("cannot run item workers: {error}"),
            })),
        };
        BatchEnd {
            fatal: removed.fatal.or(copied.fatal),
            failed_stop: removed.failed_stop || copied.failed_stop,
            parked: copied.parked,
            halted: removed.halted || copied.halted,
        }
    })
}

/// A run of independent small items, `width` at a time (design D6). Returns
/// whether the job's loop goes on.
///
/// The whole batch's staging records are made durable by one journal write
/// *before* any worker exists, so no write handle of the batch can precede
/// its record. Workers then pull the next index from a shared counter, run it
/// with no engine lock held, and checkpoint it through the same
/// [`checkpoint_item`] a serial item uses. The step returns once every
/// dispatched item has settled.
///
/// Stop rules: before taking the next index a worker checks the job's
/// [`Control`] and the batch's `halt` flag. A pause or cancel therefore starts
/// nothing more, while running items finish or observe the interruption
/// within one chunk (the runner's own control checks) and stay unfinished. A
/// park or a stop-on-error failure sets `halt`; once every running item has
/// settled, the job parks on the **lowest-indexed** parked item — the others
/// stay unfinished and run again after the decision, as does the item it
/// answers, serially (see [`parallel_batch`]) — or ends `Failed` exactly as a
/// serial stop-on-error failure does.
fn batch_step(
    workers: &mut crate::workers::JobWorkers,
    shared: &Arc<Shared>,
    id: u64,
    batch: ItemBatch,
    durable_undo_provider: bool,
    cache: &Arc<JobExecutionCache>,
) -> BatchEnd {
    let ItemBatch {
        indices,
        items,
        width,
        policy,
        halt,
        beside_copies,
    } = batch;
    let fast_delete = !items.is_empty()
        && items.iter().all(|item| {
            item.action() == crate::ItemAction::Remove
                && item.is_guarded() == items[0].is_guarded()
                && item.is_directory_step() == items[0].is_directory_step()
        })
        && lock(&shared.jobs).get(&id).is_some_and(|record| {
            record.reviewed.is_none()
                && !indices
                    .iter()
                    .any(|idx| record.recovered_in_flight.contains(idx))
        });
    if fast_delete {
        return delete_batch_step(
            workers,
            shared,
            id,
            indices,
            items,
            width,
            (halt, beside_copies),
            cache,
        );
    }
    let fast_move_batch = !items.is_empty()
        && items.iter().all(|item| {
            item.action() == crate::ItemAction::MoveEntry
                && item.source().is_some()
                && !item.has_named_target()
                && item.expected_source_kind().is_none()
        })
        && shared
            .provider
            .rename_batch(
                &[],
                quickthorn_vfs::RenameBatchOptions::default(),
                false,
                &|| false,
            )
            .is_some()
        && lock(&shared.jobs).get(&id).is_some_and(|record| {
            record.reviewed.is_none()
                && !record.spec.transfer_options.verify
                && !indices
                    .iter()
                    .any(|idx| record.recovered_in_flight.contains(idx))
        });
    if fast_move_batch {
        return move_batch_step(
            workers,
            shared,
            id,
            indices,
            items,
            width,
            policy,
            durable_undo_provider,
            halt,
            cache,
        );
    }
    let fast_copy_batch = !items.is_empty()
        && items
            .iter()
            .all(|item| item.action() == crate::ItemAction::CopyFile && item.source().is_some())
        && items.first().is_some_and(|first| {
            first.source().is_some_and(|src| {
                cache
                    .capabilities_at(shared, src)
                    .is_ok_and(|c| c.fast_copy)
            }) && cache
                .capabilities_at(shared, first.target())
                .is_ok_and(|c| c.fast_copy)
        })
        && lock(&shared.global_rate).is_none()
        && shared
            .provider
            .copy_batch(
                &[],
                quickthorn_vfs::CopyBatchOptions::default(),
                false,
                &|| false,
            )
            .is_some()
        && lock(&shared.jobs).get(&id).is_some_and(|record| {
            let is_move_request = matches!(
                record.spec.request,
                JobRequest::Move { .. }
                    | JobRequest::MoveTo { .. }
                    | JobRequest::TransferChildren {
                        operation: TransferOperation::Move,
                        ..
                    }
            );
            let verify_ok = !record.spec.transfer_options.verify
                || (!is_move_request
                    && shared
                        .provider
                        .copy_batch_verified(
                            &[],
                            quickthorn_vfs::CopyBatchOptions::default(),
                            false,
                            &|| false,
                            &|_| [0u8; 32],
                            &mut |_| Ok(()),
                        )
                        .is_some());
            record.reviewed.is_none()
                && verify_ok
                && record.spec.transfer_options.speed_limit.is_none()
                && !indices.iter().any(|idx| {
                    record.recovered_in_flight.contains(idx)
                        || record.recovered_verified_copies.contains_key(idx)
                })
        });
    if fast_copy_batch {
        return copy_batch_step(
            workers,
            shared,
            id,
            indices,
            items,
            width,
            policy,
            durable_undo_provider,
            halt,
            cache,
        );
    }
    let recognizing: BTreeSet<_> =
        lock(&shared.jobs)
            .get(&id)
            .map_or_else(BTreeSet::new, |record| {
                indices
                    .iter()
                    .copied()
                    .filter(|index| record.recovered_verified_copies.contains_key(index))
                    .collect()
            });
    let tags: Vec<(usize, StagingTag, &quickthorn_vfs::VPath)> = indices
        .iter()
        .zip(&items)
        .filter(|(index, _)| !recognizing.contains(index))
        .filter_map(|(&index, item)| {
            staging_tag_for(id, index).map(|tag| (index, tag, item.target()))
        })
        .collect();
    let started: Vec<(usize, &str, &quickthorn_vfs::VPath)> = tags
        .iter()
        .map(|(index, tag, target)| (*index, tag.as_str(), *target))
        .collect();
    if let Err(err) = journal_write(shared, |journal| {
        journal.starting_batch(JobId::new(id), &started)
    }) {
        return BatchEnd::failed(err);
    }
    let (control, unpack) = {
        let jobs = lock(&shared.jobs);
        match jobs.get(&id) {
            Some(record) => (
                record.control.clone(),
                matches!(record.spec.request, JobRequest::Unpack { .. }),
            ),
            None => return BatchEnd::default(),
        }
    };

    let groups = if cfg!(windows) && unpack {
        engine_unpack::folder_groups(&items, width)
    } else {
        None
    };
    let width = if cfg!(windows)
        && items
            .iter()
            .all(|item| item.action() == crate::ItemAction::EnsureDir)
    {
        width.min(WINDOWS_CHANGE_WORKERS)
    } else {
        width
    };
    let next = AtomicUsize::new(0);
    let parks = Arc::new(Mutex::new(Vec::new()));
    let failed_stop = Arc::new(AtomicBool::new(false));
    let fatal = Arc::new(Mutex::new(None));
    let operation = {
        let shared = Arc::clone(shared);
        let cache = Arc::clone(cache);
        let halt = Arc::clone(&halt);
        let parks = Arc::clone(&parks);
        let failed_stop = Arc::clone(&failed_stop);
        let fatal = Arc::clone(&fatal);
        move || {
            let mut worker_streams = engine_unpack::ItemStreams::default();
            let fail = |err: OpsError| {
                halt.store(true, Ordering::SeqCst);
                lock(&fatal).get_or_insert(err);
            };
            let mut group = [].iter();
            loop {
                if halt.load(Ordering::SeqCst) || control.state() != ControlState::Run {
                    break;
                }
                let position = if let Some(groups) = &groups {
                    if group.len() == 0 {
                        let Some(batch) = groups.get(next.fetch_add(1, Ordering::SeqCst)) else {
                            break;
                        };
                        group = batch.iter();
                    }
                    let Some(&position) = group.next() else { break };
                    position
                } else {
                    next.fetch_add(1, Ordering::SeqCst)
                };
                let (Some(&index), Some(item)) = (indices.get(position), items.get(position))
                else {
                    break;
                };
                let members = std::slice::from_ref(item);
                let (outcome, announced_bytes) = match run_item(
                    &shared,
                    id,
                    index,
                    members,
                    policy,
                    control.clone(),
                    durable_undo_provider,
                    recognizing.contains(&index),
                    &cache,
                    Some(&mut worker_streams),
                ) {
                    Ok(ran) => ran,
                    Err(err) => {
                        fail(err);
                        break;
                    }
                };
                // If a batched same-volume move unexpectedly hits cross-device
                // and wants to expand, splicing mid-batch would shift sibling
                // indices: halt the batch, disable move batching for the rest
                // of this job, and leave this item unfinished so `run_job` runs
                // it serially and expands it cleanly once the batch drains.
                let outcome = match outcome {
                    Executed::Expanded(_) => {
                        if let Some(record) = lock(&shared.jobs).get_mut(&id) {
                            record.disable_move_batching = true;
                        }
                        halt.store(true, Ordering::SeqCst);
                        Executed::Interrupted
                    }
                    other => other,
                };
                // What a failed removal leaves behind keeps its folder.
                if item.is_guarded() && !matches!(outcome, Executed::Done { .. }) {
                    halt.store(true, Ordering::SeqCst);
                }
                let Some((settled, event)) = checkpoint_locked(
                    &shared,
                    id,
                    index,
                    members,
                    outcome,
                    announced_bytes,
                    &cache,
                ) else {
                    halt.store(true, Ordering::SeqCst);
                    break;
                };
                // Halt first, before the journal write: the stop is already
                // visible in the record, and the journal lock is one every
                // sibling contends for — a sibling settling in that window must
                // find the batch halted rather than start another item.
                if settled.failure.is_some() {
                    halt.store(true, Ordering::SeqCst);
                }
                if settled.failed_stop {
                    failed_stop.store(true, Ordering::SeqCst);
                    halt.store(true, Ordering::SeqCst);
                }
                if let Some(parked) = settled.parked.clone() {
                    lock(&parks).push(parked);
                    halt.store(true, Ordering::SeqCst);
                }
                if let Err(err) = journal_settled(&shared, id, index, &settled) {
                    fail(err);
                }
                if let Some(event) = event {
                    (shared.sink)(event);
                }
                shared.changed.notify_all();
            }
        }
    };
    if let Err(error) = workers.run(width, operation) {
        return BatchEnd::failed(OpsError::Vfs(VfsError::Other {
            message: format!("cannot run item workers: {error}"),
        }));
    }

    let fatal = lock(&fatal).take();
    let parked = lock(&parks).drain(..).min_by_key(|(index, _)| *index);
    BatchEnd {
        fatal,
        failed_stop: failed_stop.load(Ordering::SeqCst),
        parked,
        halted: halt.load(Ordering::SeqCst),
    }
}

fn reverse_item_paths(item: &ReversePlanItem) -> (Option<VPath>, VPath) {
    match item {
        ReversePlanItem::RemoveLink { target, .. }
        | ReversePlanItem::RemoveCreated { target, .. }
        | ReversePlanItem::RestoreReplaced { target, .. }
        | ReversePlanItem::CreateDirectory { target } => (None, target.path().clone()),
        ReversePlanItem::Relocate {
            source,
            destination,
            ..
        } => (Some(source.path().clone()), destination.path().clone()),
        ReversePlanItem::RestoreTrashed { original, .. } => (None, original.path().clone()),
        ReversePlanItem::RestoreCrossVolumeMove { from, to, .. } => {
            (Some(to.path().clone()), from.path().clone())
        }
    }
}

fn reverse_failure(outcome: ReverseItemOutcome) -> Option<VfsError> {
    match outcome {
        ReverseItemOutcome::Removed
        | ReverseItemOutcome::Relocated
        | ReverseItemOutcome::ReplacementRestored
        | ReverseItemOutcome::TrashRestored
        | ReverseItemOutcome::DirectoryCreated
        | ReverseItemOutcome::AlreadyRemoved
        | ReverseItemOutcome::AlreadyRelocated
        | ReverseItemOutcome::AlreadyRestored
        | ReverseItemOutcome::AlreadyTrashRestored => None,
        ReverseItemOutcome::Refused(reason) => Some(VfsError::Other {
            message: format!("undo refused: {reason:?}"),
        }),
        ReverseItemOutcome::Failed(error) => Some(error),
        ReverseItemOutcome::TrashFailed(error) => Some(VfsError::Other {
            message: error.to_string(),
        }),
    }
}

/// Execute a reverse plan through the same state, checkpoint and event surface as any job.
// On Windows a `FolderBatch` holds folders open, so the drops below matter there.
// Elsewhere it is empty and Clippy calls them pointless.
#[allow(clippy::drop_non_drop)]
fn run_reverse_job(shared: Arc<Shared>, id: u64) {
    let cache = JobExecutionCache::new(&shared, None);
    let is_redo = lock(&shared.jobs)
        .get(&id)
        .is_some_and(|record| matches!(record.spec.request, JobRequest::Redo { .. }));
    let available = shared.provider.parallel_items();
    let available = if cfg!(windows) {
        available.min(std::thread::available_parallelism().map_or(1, usize::from))
    } else {
        available
    };
    let width = available.min(WINDOWS_CHANGE_WORKERS);
    // Share verified output folders within one run of plain moves.
    // Release them before another step can remove a parent.
    let mut slice = None;
    let mut move_pace: Option<(crate::pace::Pace, usize)> = None;
    loop {
        // The next items that can run side by side, usually just one. They
        // never cross a flush of the journal, so what a power cut leaves
        // unrecorded stays within `REVERSE_SYNC_EVERY` items.
        let next = {
            let jobs = lock(&shared.jobs);
            let Some(record) = jobs.get(&id) else {
                return;
            };
            let from = record.cursor;
            record
                .reverse_items
                .as_ref()
                .and_then(|items| items.get(from..))
                .filter(|items| !items.is_empty() && record.control.state() == ControlState::Run)
                .map(|items| {
                    let count = if is_redo {
                        1
                    } else {
                        let most = if width < 2 {
                            1
                        } else {
                            crate::reverse::REVERSE_SYNC_EVERY
                                - from % crate::reverse::REVERSE_SYNC_EVERY
                        };
                        crate::reverse::window(items, most)
                    };
                    let items: Vec<_> = items[..count]
                        .iter()
                        .enumerate()
                        .map(|(at, item)| {
                            let uncertain = record.recovered_in_flight.contains(&(from + at));
                            (item.clone(), uncertain)
                        })
                        .collect();
                    (items, record.control.clone())
                })
        };
        let Some((items, control)) = next else {
            drop(slice);
            if let Some((pace, _)) = move_pace {
                pace.finish();
            }
            finish(&shared, id);
            return;
        };

        let moving = items.iter().all(|(item, _)| {
            matches!(
                item,
                ReversePlanItem::RestoreCrossVolumeMove { backup: None, .. }
            )
        });
        let batch = quickthorn_platform::file_batch::FolderBatch::default();
        let folders = if moving {
            slice.get_or_insert_default()
        } else {
            slice = None;
            &batch
        };

        let mut redo_preserved = match (is_redo, items.first()) {
            (true, Some((ReversePlanItem::Relocate { source, .. }, _))) => {
                engine_undo::capture_preserved_guards_for_paths(
                    &shared,
                    std::slice::from_ref(source.path()),
                )
            }
            _ => Vec::new(),
        };
        let stop_on_error = lock(&shared.jobs)
            .get(&id)
            .is_some_and(|record| record.spec.error_policy == quickthorn_api::ErrorPolicy::Stop);
        // A journal window is too short to time on its own. Learn over
        // consecutive windows of independent moves to distinct folders.
        let spread = cfg!(windows)
            && available > width
            && moving
            && crate::reverse::separate_move_folders(&items, WINDOWS_COPY_WORKERS);
        if !spread {
            if let Some((pace, _)) = move_pace.take() {
                pace.finish();
            }
        } else if let Some((ReversePlanItem::RestoreCrossVolumeMove { from, to, .. }, _)) =
            items.first()
        {
            move_pace.get_or_insert_with(|| {
                (
                    crate::pace::Pace::start(
                        (
                            "undo-move",
                            shared.provider.transfer_scope(to.path()),
                            shared.provider.transfer_scope(from.path()),
                        ),
                        width,
                        available.min(WINDOWS_COPY_WORKERS),
                    ),
                    0,
                )
            });
        }
        let width = move_pace.as_ref().map_or(width, |(pace, _)| {
            if pace.go_on(pace.width - 1) {
                pace.width
            } else {
                width
            }
        });
        let run = |(item, uncertain): &(ReversePlanItem, bool)| {
            let outcome = match cache.validated_identity(&shared) {
                Ok(provider_identity) => crate::reverse::execute_reverse_item_impl(
                    item,
                    &provider_identity,
                    &*shared.provider,
                    Some(&*shared.trash),
                    if *uncertain {
                        ReverseExecutionMode::RecoveredUncertain
                    } else {
                        ReverseExecutionMode::Fresh
                    },
                    folders,
                ),
                Err(_) => {
                    ReverseItemOutcome::Refused(crate::ReverseRefusal::ProviderIdentityMismatch)
                }
            };
            // Shown now: a group of large files or on a slow drive takes a while.
            let event = {
                let mut jobs = lock(&shared.jobs);
                if let Some(record) = jobs.get_mut(&id) {
                    record.progress.items_done = record.progress.items_done.saturating_add(1);
                }
                shared.touch(&mut jobs, id)
            };
            if let Some(event) = event {
                (shared.sink)(event);
            }
            outcome
        };
        let failed = |outcome: &ReverseItemOutcome| reverse_failure(outcome.clone()).is_some();
        // A stop comes between pairs, not inside one: a name would stay empty.
        let pairs: Vec<_> = items
            .chunk_by(|(before, _), (item, _)| crate::reverse::completes(before, item))
            .collect();
        let outcomes: Vec<_> = crate::workers::run_side_by_side(
            width,
            &pairs,
            // Both halves run: the outcomes have to match the items one to one, and
            // the second one refuses where the first left something in the way.
            |_, pair| pair.iter().map(run).collect::<Vec<_>>(),
            |done| stop_on_error && done.iter().any(failed),
            || control.state() != ControlState::Run,
        )
        .into_iter()
        .flatten()
        .collect();
        if let Some((pace, count)) = &mut move_pace {
            if outcomes.len() == items.len()
                && outcomes
                    .iter()
                    .all(|outcome| matches!(outcome, ReverseItemOutcome::Relocated))
            {
                pace.did(items.len() as u64);
                *count += items.len();
                if *count >= 8 * crate::reverse::REVERSE_SYNC_EVERY {
                    pace.finish();
                    move_pace = None;
                }
            } else {
                move_pace = None;
            }
        }
        drop(batch);
        // Everything that ran is recorded, in order, before a failure among
        // it stops the job.
        let mut stopping = false;
        let mut last_event = None;
        for ((item, _), outcome) in items.into_iter().zip(outcomes) {
            if !redo_preserved.is_empty() && matches!(outcome, ReverseItemOutcome::Relocated) {
                if let Some(record) = lock(&shared.jobs).get_mut(&id) {
                    record
                        .undo_facts
                        .preserved_targets
                        .append(&mut redo_preserved);
                }
            }
            let restored_backup = if matches!(
                outcome,
                ReverseItemOutcome::ReplacementRestored | ReverseItemOutcome::AlreadyRestored
            ) {
                match &item {
                    ReversePlanItem::RestoreReplaced { backup, .. } => Some(backup.clone()),
                    ReversePlanItem::RestoreCrossVolumeMove {
                        backup: Some(backup),
                        ..
                    } => Some(backup.clone()),
                    _ => None,
                }
            } else {
                None
            };
            let relocated = matches!(outcome, ReverseItemOutcome::Relocated);
            let realized = engine_redo::realized(&shared, id, &item, &outcome);
            let failure = reverse_failure(outcome);
            let (event, stop) = {
                let mut jobs = lock(&shared.jobs);
                let Some(record) = jobs.get_mut(&id) else {
                    return;
                };
                engine_redo::note_realized(record, record.cursor, &realized);
                record.cursor = record.cursor.saturating_add(1);
                let stop = if let Some(error) = failure.clone() {
                    let (source, target) = reverse_item_paths(&item);
                    record.failures.push(JobFailure {
                        evidence: None,
                        source,
                        target: Some(target),
                        error,
                        trash_failure: None,
                    });
                    record.spec.error_policy == quickthorn_api::ErrorPolicy::Stop
                } else {
                    false
                };
                (shared.touch(&mut jobs, id), stop)
            };

            if let Err(error) = journal_write(&shared, |journal| {
                let (index, source) = lock(&shared.jobs).get(&id).map_or((0, None), |record| {
                    let source = match record.spec.request {
                        JobRequest::Undo { source_job_id } => Some(source_job_id),
                        _ => None,
                    };
                    (record.cursor.saturating_sub(1), source)
                });
                // Ending the job, however it ends, flushes what is still waiting.
                let sync = is_redo
                    || failure.is_some()
                    || !item.recognisable_when_done()
                    || (index + 1) % crate::reverse::REVERSE_SYNC_EVERY == 0;
                journal.finished_reverse_realized(
                    JobId::new(id),
                    index,
                    failure.is_none(),
                    realized,
                    sync,
                )?;
                if relocated {
                    if let Some(source) = source {
                        journal.record_managed_inverse(source, &item)?;
                    }
                }
                Ok(())
            }) {
                fail_job(&shared, id, &error);
                return;
            }
            if let Some(ownership) = restored_backup {
                let gone = [ownership];
                if record_backups_gone(&shared, &gone, true).is_ok() {
                    forget_backups(&shared, &gone);
                }
            }
            // The last one waits: a stop below brings a newer generation.
            if let Some(event) = std::mem::replace(&mut last_event, event) {
                (shared.sink)(event);
            }
            stopping |= stop;
        }
        // A terminal stop notifies its own, newer generation (see `mark_stopped`).
        let superseded = if stopping {
            drop(slice.take());
            if let Err(error) = publish_stop(&shared, id, None, true) {
                fail_job(&shared, id, &error);
                return;
            }
            mark_stopped(&shared, id)
        } else {
            false
        };
        if let (false, Some(event)) = (superseded, last_event) {
            (shared.sink)(event);
        }
        shared.changed.notify_all();
        if stopping {
            return;
        }
    }
}

/// The journal refused a record, so the job it describes stops.
fn fail_job(shared: &Arc<Shared>, id: u64, err: &OpsError) {
    let event = {
        let mut jobs = lock(&shared.jobs);
        if let Some(record) = jobs.get_mut(&id) {
            record.running = true;
            record.state = JobState::Failed;
            record.failures.push(JobFailure {
                evidence: None,
                source: None,
                target: None,
                error: VfsError::Other {
                    message: err.to_string(),
                },
                trash_failure: None,
            });
            // Terminal: nothing is "current" any more.
            clear_in_flight(record);
        }
        shared.touch(&mut jobs, id)
    };
    arm_terminal_job(shared, id);
    if let Some(record) = lock(&shared.jobs).get_mut(&id) {
        record.running = false;
    }
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    start_next(shared);
}

/// The policy item `index` runs under.
///
/// A one-shot decision about that very item wins over an apply-to-all one,
/// which wins over the policy the job was submitted with. The order matters:
/// a caller that answers one collision individually after having said "apply
/// to all" means the individual answer, and reading it the other way round
/// would make the more specific instruction the one that is ignored. A
/// one-shot decision about a different item does not apply at all.
fn effective_policy(record: &JobRecord, index: usize) -> ConflictPolicy {
    if record.named_once == Some(index) {
        return ConflictPolicy::Ask;
    }
    record
        .once
        .filter(|(decided, _)| *decided == index)
        .map(|(_, decision)| decision)
        .or(record.for_the_rest)
        .map_or(record.spec.conflict_policy, ConflictDecision::as_policy)
}

/// The job ran out of items, or control told it to stop.
fn finish(shared: &Arc<Shared>, id: u64) {
    shared.trash.announce_changes();
    // Decide the outcome, make it durable, *then* let anyone see it. The other
    // order leaves a window in which `wait` has returned a terminal state that
    // the journal does not yet know about — harmless for recovery, which would
    // simply find every item done, but it makes "the journal says what
    // happened" a claim with a race in it.
    let settled = {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return;
        };
        match record.control.state() {
            ControlState::Cancelled => JobState::Cancelled,
            ControlState::Paused => JobState::Paused,
            // Not terminal, so nothing is journalled below and the next open
            // recovers it as `Queued` — which is also what it is called here,
            // because that is what this job now is: work waiting for someone to
            // run it. `Paused` would be a claim about a worker holding station,
            // and the worker is the thing that has just gone away.
            ControlState::Abandoned => JobState::Queued,
            ControlState::Run => record.settle(),
        }
    };
    if settled.is_terminal() {
        if let Err(error) = journal_terminal(shared, id, settled) {
            fail_job(shared, id, &error);
            return;
        }
    }
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return;
        };
        if !settled.is_terminal() {
            record.running = false;
        } else {
            // Terminal: the job that was "current" is done or gone, and
            // resuming a paused/queued job re-sets it fresh at its own item
            // boundary — see `run_item`.
            clear_in_flight(record);
        }
        record.state = settled;
        shared.touch(&mut jobs, id)
    };
    if settled.is_terminal() {
        #[cfg(feature = "test-support")]
        {
            let gate = lock(&shared.before_terminal_undo).take();
            if let Some(gate) = gate {
                let _ = gate.reached.send(JobId::new(id));
                let _ = gate.release.recv_timeout(Duration::from_secs(20));
            }
        }
        arm_terminal_job(shared, id);
        if let Some(record) = lock(&shared.jobs).get_mut(&id) {
            record.running = false;
        }
    }
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    start_next(shared);
}

/// The job stopped in a state the worker already set (parked, or failed under
/// a stop-on-error policy).
///
/// Returns whether it notified the sink — a terminal stop settles the job
/// with one more generation and always does. The caller then drops the event
/// its own checkpoint produced: that one carries an older generation, and
/// handing it to the sink afterwards would make the stale generation the last
/// one a consumer heard.
fn mark_stopped(shared: &Arc<Shared>, id: u64) -> bool {
    shared.trash.announce_changes();
    let decision_guard = lock(&shared.decision_lock);
    let terminal = lock(&shared.jobs)
        .get(&id)
        .is_some_and(|record| matches!(record.state, JobState::Failed | JobState::Cancelled));
    if terminal {
        arm_terminal_job(shared, id);
    }
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return false;
        };
        if terminal {
            record.running = false;
            clear_in_flight(record);
        }
        terminal.then(|| shared.touch(&mut jobs, id)).flatten()
    };
    drop(decision_guard);
    let notified = event.is_some();
    if let Some(event) = event {
        (shared.sink)(event);
    }
    shared.changed.notify_all();
    start_next(shared);
    notified
}

/// Whether this record is one a worker may be started for.
///
/// Queued, nobody on it, and not abandoned.
///
/// The third clause is the one that needs saying. An abandoned job settles as
/// `Queued` (see [`finish`]) while its control switch still says stop, so
/// without this the next `start_next` would hand it straight to a new worker,
/// which would read the switch, settle it as `Queued` again, and start another
/// — a thread-spawning loop that ends only with the process.
///
/// Deliberately **not** "the switch says `Run`", which is the wider rule it
/// looks like it should be. A job that was paused while parked is unparked by
/// `resolve_conflict` and then reaches `Paused` only because a worker is
/// started for it, reads the pause, and settles it: starting jobs whose switch
/// says pause is how a pause is honoured, not a bug. Cancellation is excluded
/// by the record's own terminal state instead.
fn startable(record: &JobRecord) -> bool {
    record.state == JobState::Queued
        && !record.running
        && !record.awaiting_resume
        && record.control.state() != ControlState::Abandoned
}

/// Start the next queued job, now that a slot is free.
fn start_next(shared: &Arc<Shared>) -> bool {
    // Select and claim under the same lock as moves and bulk holds.
    let id = {
        let mut jobs = lock(&shared.jobs);
        if jobs
            .values()
            .filter(|record| record.running && record.elevation.is_none())
            .count()
            >= shared.max_concurrent
        {
            return false;
        }
        let Some((&id, record)) = jobs
            .iter_mut()
            .filter(|(_, record)| startable(record))
            .min_by_key(|(id, record)| (record.queue_rank, **id))
        else {
            return false;
        };
        record.running = true;
        record.state = JobState::Running;
        mark_execution_started(shared, record);
        shared.note_order(record);
        id
    };
    let shared = Arc::clone(shared);
    spawn_job(shared, id, run_job);
    true
}

/// The tag this item's staging artefact carries, so a killed process leaves
/// something recovery can find.
///
/// Derived from the job and the item index, which makes it deterministic: a
/// resumed job computes the same tag for the same item, and group 6 can
/// journal it before the write begins rather than reading it back afterwards.
fn staging_tag_for_item(job: u64, index: usize, item: &PlanItem) -> Option<StagingTag> {
    if matches!(
        item.action(),
        crate::ItemAction::TestArchive | crate::ItemAction::SkipEncryptedArchive
    ) {
        return None;
    }
    staging_tag_for(job, index)
}

fn staging_tag_for(job: u64, item: usize) -> Option<StagingTag> {
    StagingTag::new(format!("j{job}-i{item}")).ok()
}

/// [`effective_policy`]'s precedence, pinned where it can be reached.
///
/// **FINDING-15.** `tests/conflicts.rs` carried a
/// `a_single_decision_overrides_a_standing_apply_to_all` that could not fail:
/// inverting [`effective_policy`] to `for_the_rest.or(once)` left every test
/// in `quickthorn-ops`, `quickthorn-core` and `quickthorn-cli` green, because the test asserted
/// a skip count that holds under both orderings. Its own comment conceded it
/// never reached the case.
///
/// It could not reach it from outside the crate, and neither can anything
/// else: [`Engine::resolve_conflict`] is the only way to set either field, it
/// refuses a job that is not parked, and a job with `for_the_rest` in force
/// never parks again — [`effective_policy`] hands the runner that decision's
/// policy, and only `Ask` parks (`runner::resolve`). So the state the rule
/// arbitrates — both fields set at once — is not reachable through the public
/// API today, which is exactly why the rule is easy to invert unnoticed and
/// why the guard has to live in here, next to the function it is about.
///
/// The standing decision is therefore installed directly on the record — the
/// one thing borrowed from the private side, and the same single field
/// `resolve_conflict(.., apply_to_all = true)` sets; the un-parking that call
/// also does is left to the public call that follows. Everything after it is
/// the shipped path: the one-shot arrives through the public
/// `resolve_conflict`, a real worker reads [`effective_policy`] when it takes
/// the item, and the assertions are what the destination holds afterwards.
#[cfg(test)]
mod conflict_precedence_tests {
    use super::*;
    use crate::job::JobRequest;
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::VPath;

    type ResolutionHook = Box<dyn FnOnce(&Engine)>;
    thread_local! {
        pub(super) static BEFORE_CONFLICT_RESOLVE: std::cell::RefCell<Option<ResolutionHook>> = const { std::cell::RefCell::new(None) };
    }

    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("valid test path")
    }

    fn read(vfs: &FakeVfs, path: &str) -> Vec<u8> {
        vfs.read(&vp(path))
            .expect("read must open")
            .read_to_end()
            .expect("read must drain")
    }

    #[test]
    fn conflict_dialog_engine_refuses_observation_after_another_resolution() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a.txt", b"mine-a".to_vec())
                .file_with_content("/b.txt", b"mine-b".to_vec())
                .dir("/dst")
                .file_with_content("/dst/a.txt", b"theirs-a".to_vec())
                .file_with_content("/dst/b.txt", b"theirs-b".to_vec())
                .build(),
        );
        let engine = Engine::new(Arc::clone(&vfs) as Arc<_>, |_| {});
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a.txt"), vp("/b.txt")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        let displayed = engine.job(id).expect("displayed question");
        // Even a successful frontend precheck is insufficient: another
        // ordinary consumer and the worker can advance after that read.
        assert_eq!(
            engine.job(id).expect("precheck").generation,
            displayed.generation
        );
        BEFORE_CONFLICT_RESOLVE.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move |engine| {
                engine
                    .resolve_conflict(id, ConflictDecision::Skip, false)
                    .expect("other consumer");
                assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
            }))
        });
        let result = engine.resolve_conflict_observed(
            id,
            ConflictDecision::Overwrite,
            false,
            Some(displayed.generation),
        );
        if result.is_ok() {
            engine.wait(id);
        }
        assert_eq!(
            read(&vfs, "/dst/b.txt"),
            b"theirs-b",
            "late resolution must not apply the old decision to the next item"
        );
        assert!(result.is_err(), "outdated observation must refuse");
        let next = engine.job(id).expect("next conflict");
        assert_ne!(
            next.parked_on.as_ref().map(|c| &c.target),
            displayed.parked_on.as_ref().map(|c| &c.target)
        );
        assert_ne!(next.generation, displayed.generation);
        assert_eq!(
            engine.job(id).expect("job").state,
            JobState::AwaitingDecision
        );
        assert_eq!(read(&vfs, "/dst/a.txt"), b"theirs-a");
    }

    /// A one-shot decision taken while an apply-to-all is already standing
    /// governs the item it was given about — and only that item.
    ///
    /// Both halves discriminate the two orderings. Under
    /// `for_the_rest.or(once)` the first item is overwritten instead of
    /// skipped (`/dst/a.txt` becomes `mine-a`, `skipped` stays 0), which is
    /// the more specific instruction being the one that is ignored — with a
    /// file destroyed to show for it. The second item pins the other side of
    /// the same rule: the one-shot is spent at the item boundary, so the
    /// standing decision governs again and `/dst/b.txt` *is* overwritten.
    #[test]
    fn a_one_shot_decision_outranks_a_standing_apply_to_all_for_its_item_only() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a.txt", b"mine-a".to_vec())
                .file_with_content("/b.txt", b"mine-b".to_vec())
                .dir("/dst")
                .file_with_content("/dst/a.txt", b"theirs-a".to_vec())
                .file_with_content("/dst/b.txt", b"theirs-b".to_vec())
                .build(),
        );
        let engine = Engine::new(Arc::clone(&vfs) as Arc<_>, |_| {});

        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a.txt"), vp("/b.txt")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));

        // The standing decision, installed on the parked record exactly as
        // `resolve_conflict(.., true)` would have written it — see this
        // module's doc comment for why it cannot be installed by calling it.
        {
            let mut jobs = lock(&engine.shared.jobs);
            let record = jobs.get_mut(&id.get()).expect("the parked job");
            record.for_the_rest = Some(ConflictDecision::Overwrite);
        }

        // The one-shot, through the public path, answering the collision the
        // job is actually parked on.
        engine
            .resolve_conflict(id, ConflictDecision::Skip, false)
            .expect("resolve");
        // Settled first, asserted last: what the destination holds is the
        // claim this test is making, and it should be what a failure says.
        let settled = engine.wait(id).expect("the job must settle");

        assert_eq!(
            read(&vfs, "/dst/a.txt"),
            b"theirs-a",
            "the one-shot Skip was the closer instruction and must decide this \
             item — an Overwrite here means the standing decision won"
        );
        assert_eq!(
            engine.job(id).expect("job").skipped,
            1,
            "the item the one-shot skipped must be counted as skipped"
        );
        assert_eq!(
            read(&vfs, "/dst/b.txt"),
            b"mine-b",
            "the one-shot is spent at the item boundary: the next collision is \
             governed by the standing apply-to-all again"
        );
        assert_eq!(
            settled,
            JobState::CompletedWithErrors,
            "a job that skipped an item does not end clean"
        );
    }
}

#[cfg(test)]
mod mount_use_tests {
    use super::*;
    use crate::{JobRequest, JobSpec};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::VPath;
    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("path")
    }
    #[test]
    fn disconnect_mount_guard_includes_parked_sources_but_not_siblings_or_terminal_jobs() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/nas/Storage")
                .file_with_content("/nas/Storage/a", vec![1])
                .dir("/dst")
                .file_with_content("/dst/a", vec![2])
                .build(),
        );
        let engine = Engine::new(vfs, |_| {});
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/nas/Storage/a")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        assert_eq!(engine.job_using_path(&vp("/nas/Storage")), Some(id));
        assert_eq!(engine.job_using_path(&vp("/dst")), Some(id));
        assert_eq!(engine.job_using_path(&vp("/nas/Public")), None);
        assert_eq!(engine.job_using_path(&vp("/nas/Stor")), None);
        // Submission scans before queue insertion, but Move retains a shallow
        // plan. Inspect each request shape, including archive children and
        // either side of a rename.
        for request in [
            JobRequest::Move {
                sources: vec![vp("/nas/Storage/a")],
                destination: vp("/dst"),
            },
            JobRequest::Pack {
                sources: vec![vp("/dst/a")],
                destination: vp("/nas/Storage/archive.zip"),
            },
            JobRequest::Delete {
                targets: vec![vp("/nas/Storage/archive.zip/member")],
                recursive: true,
            },
            JobRequest::Trash {
                targets: vec![vp("/nas/Storage/a")],
            },
            JobRequest::Rename {
                from: vp("/dst/a"),
                to: vp("/nas/Storage/b"),
            },
            JobRequest::MultiRename {
                pairs: vec![(vp("/nas/Storage/a"), vp("/dst/b"))],
            },
            JobRequest::Mkdir {
                path: vp("/nas/Storage/new"),
            },
            JobRequest::CreateFile {
                path: vp("/nas/Storage/new"),
            },
        ] {
            {
                let mut jobs = lock(&engine.shared.jobs);
                let record = jobs.get_mut(&id.get()).expect("job");
                Arc::make_mut(&mut record.spec).request = request;
                record.state = JobState::Queued;
                record.items.clear();
            }
            assert_eq!(engine.job_using_path(&vp("/nas/Storage")), Some(id));
            assert_eq!(engine.job_using_path(&vp("/nas/Public")), None);
        }
        {
            let mut jobs = lock(&engine.shared.jobs);
            let record = jobs.get_mut(&id.get()).expect("job");
            Arc::make_mut(&mut record.spec).request = JobRequest::Undo {
                source_job_id: JobId::new(900),
            };
            record.reverse_items = Some(vec![crate::ReversePlanItem::Relocate {
                source: crate::EffectPath::new(
                    crate::ProviderIdentity::new("fixture"),
                    vp("/dst/a"),
                ),
                destination: crate::EffectPath::new(
                    crate::ProviderIdentity::new("fixture"),
                    vp("/nas/Storage/a"),
                ),
                identity: crate::RelocationIdentity::new("fixture-entry").expect("identity"),
                guard_tag: quickthorn_vfs::UndoBackupTag::new("test-guard").expect("tag"),
            }]);
        }
        assert_eq!(engine.job_using_path(&vp("/nas/Storage")), Some(id));
        assert_eq!(engine.job_using_path(&vp("/nas/Public")), None);
        engine.cancel(id).expect("cancel");
        engine.wait(id);
        assert_eq!(engine.job_using_path(&vp("/nas/Storage")), None);
    }
}

/// Minor 1 (task 2.5) of the group-2 review: `Engine::file_outcomes` must
/// never index its retention ring directly. `VecDeque`'s `Index` panics out
/// of bounds, and this crate denies panics in production code. The
/// invariant that keeps `position` in range holds on every real path (the
/// reviewer traced it and confirmed so), so proving the guard needs the same
/// technique `conflict_precedence_tests`/`mount_use_tests` above already
/// use: reach into `JobRecord`'s private fields, from this same module, to
/// construct a state the public API cannot reach on its own.
#[cfg(test)]
mod file_outcome_window_panic_guard_tests {
    use super::*;
    use crate::{JobRequest, JobSpec};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::VPath;

    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("path")
    }

    /// `files_settled_total` says two files settled; the ring is made to
    /// remember only one, without adjusting that count — the exact shape a
    /// future refactor could still produce by accident, since nothing but
    /// this file's own discipline keeps them in step. Row 0 stays genuinely
    /// retained; row 1's `position` now points past the ring's end, and must
    /// read back `Expired`, not panic and not fabricate a guess.
    #[test]
    fn a_desynced_outcome_ring_reports_expired_rather_than_panicking() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a.bin", vec![1, 2, 3])
                .file_with_content("/b.bin", vec![4, 5, 6])
                .dir("/dst")
                .build(),
        );
        let engine = Engine::new(vfs as Arc<_>, |_| {});
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a.bin"), vp("/b.bin")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::Completed));

        {
            let mut jobs = lock(&engine.shared.jobs);
            let record = jobs.get_mut(&id.get()).expect("the completed job");
            assert_eq!(
                record.files_settled_total, 2,
                "fixture precondition: two files must have really settled"
            );
            assert_eq!(
                record.file_outcome_rows.len(),
                2,
                "fixture precondition: both rows still retained before the desync"
            );
            // Desync: forget the ring's second row without telling
            // `files_settled_total` — `retained_from` (derived from the
            // ring's own front, unaffected by a `pop_back`) stays 0, so
            // index 1 now maps to a `position` the ring no longer has.
            record.file_outcome_rows.pop_back();
        }

        let window = engine
            .file_outcomes(id, 0, 2)
            .expect("file outcomes window");
        assert!(
            matches!(window.rows[0], FileOutcomeRow::Settled { .. }),
            "row 0 is still genuinely retained: {:?}",
            window.rows[0]
        );
        assert!(
            matches!(window.rows[1], FileOutcomeRow::Expired),
            "row 1's retained detail is gone; this must read as Expired, \
             never panic and never fabricate a Settled or Pending guess: {:?}",
            window.rows[1]
        );
    }
}

/// Minor 2 (task 2.6) of the group-2 review: `samples` must not grow during
/// a job's first `MAX_TIMING_SAMPLES` chunks. Every `JobRecord` construction
/// site now seeds it with `VecDeque::with_capacity(MAX_TIMING_SAMPLES)`
/// instead of `VecDeque::new()`, so `push_timing_sample`'s doc claim of "no
/// allocation on the steady-state path" is true from the very first push,
/// not only once warm-up happens to have filled the ring. Checked at all
/// three sites `JobRecord` is ever built at: a fresh submission
/// (`Engine::submit_inner`), `JobRecord::recovered`, and
/// `reverse_job_record`.
#[cfg(test)]
mod samples_capacity_tests {
    use super::*;
    use crate::undo::{UndoOrigin, UndoReceipt};
    use crate::{JobRequest, JobSpec};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::VPath;

    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("path")
    }

    #[test]
    fn a_freshly_submitted_jobs_sample_ring_is_pre_sized() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a.bin", vec![1])
                .dir("/dst")
                .build(),
        );
        let engine = Engine::new(vfs as Arc<_>, |_| {});
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a.bin")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit");
        let jobs = lock(&engine.shared.jobs);
        let record = jobs.get(&id.get()).expect("job");
        assert_eq!(
            record.samples.capacity(),
            MAX_TIMING_SAMPLES,
            "a freshly submitted job's ring must start at its final \
             capacity, not grow into it: {}",
            record.samples.capacity()
        );
    }

    #[test]
    fn a_recovered_jobs_sample_ring_is_pre_sized() {
        let record = JobRecord::recovered(crate::journal::RecoveredJob {
            elevation: Vec::new(),
            archive_test: None,
            archive_passwords: Default::default(),
            pack_encryption: None,
            pack_no_compression: false,
            pending_failures: BTreeMap::new(),
            pending_scan_paths: Vec::new(),
            deferred_scan: false,
            transfer_options: crate::TransferOptions::default(),
            filter_counts: None,
            verified_copies: BTreeMap::new(),
            verified_move_sources: HashMap::new(),
            transfer_history: crate::journal::TransferHistory::default(),
            id: JobId::new(1),
            request: JobRequest::Copy {
                sources: Vec::new(),
                destination: vp("/dst"),
            },
            conflict: ConflictPolicy::Fail,
            error: quickthorn_api::ErrorPolicy::Continue,
            read_only: Default::default(),
            read_only_state: Default::default(),
            retry_of: None,
            items: Vec::new(),
            cursor: 0,
            state: JobState::Completed,
            items_done: 0,
            bytes_done: 0,
            bytes_skipped: Some(0),
            failures: 0,
            failed_items: None,
            skipped: 0,
            for_the_rest: None,
            once: None,
            named_once: None,
            parked: None,
            in_flight: Vec::new(),
            finished_beyond_cursor: std::collections::BTreeSet::new(),
            recreated_parents: Vec::new(),
            trash_failures: BTreeMap::new(),
            last_successful_copy: None,
            exact: true,
            undo_effects: Vec::new(),
            undo_effect_items: Vec::new(),
            undo_unavailable_reasons: Vec::new(),
            reverse_items: Vec::new(),
            retired: None,
            acknowledged_issue_version: None,
            finish_time: None,
            elapsed_ms: None,
            files_succeeded: None,
            files_skipped: None,
            files_failed: None,
        });
        assert_eq!(
            record.samples.capacity(),
            MAX_TIMING_SAMPLES,
            "a recovered job's ring must start at its final capacity too: {}",
            record.samples.capacity()
        );
    }

    #[test]
    fn a_reverse_jobs_sample_ring_is_pre_sized() {
        let receipt = UndoReceipt::new(JobId::new(1), UndoOrigin::Copy, 1, Vec::new());
        let record = reverse_job_record(&receipt, Vec::new(), false);
        assert_eq!(
            record.samples.capacity(),
            MAX_TIMING_SAMPLES,
            "an engine-created undo job's ring must start at its final \
             capacity too: {}",
            record.samples.capacity()
        );
    }
}

#[cfg(test)]
mod decision_durability_tests {
    use super::*;
    use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn vp(s: &str) -> quickthorn_vfs::VPath {
        quickthorn_vfs::VPath::parse(s).expect("fixture path")
    }
    fn wait_for_decision_boundary(engine: &Engine) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if engine.shared.decision_lock.try_lock().is_err() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "worker must reach decision boundary"
            );
            thread::yield_now();
        }
    }

    #[test]
    fn journal_keeps_the_query_prefix_with_targetless_failures() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(FakeVfs::builder().file("/exists", 1).build());
        let open = || {
            Engine::open(vfs.clone(), Journal::open(&path).expect("journal"), |_| {})
                .expect("engine")
        };
        let engine = open();
        let id = engine
            .submit(JobSpec::new(
                JobRequest::CreateFile {
                    path: vp("/exists"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        {
            // Missing item paths are possible in recovered scan decisions.
            // Seed one directly before the ordinary failures to test ordering.
            let mut jobs = lock(&engine.shared.jobs);
            let record = jobs.get_mut(&id.get()).expect("job");
            record
                .failures
                .extend((0..=FAILED_ITEMS_RECORDED_MAX).map(|i| JobFailure {
                    evidence: None,
                    source: None,
                    target: (i != 0).then(|| vp(&format!("/item-{i}"))),
                    error: VfsError::Other {
                        message: format!("failure {i}"),
                    },
                    trash_failure: None,
                }));
        }
        let rows = |engine: &Engine| {
            engine
                .failures(id, 0, FAILED_ITEMS_RECORDED_MAX as u32)
                .expect("failure window")
                .failures
                .into_iter()
                .map(|row| (row.path, row.error.to_string()))
                .collect::<Vec<_>>()
        };
        let expected = rows(&engine);
        assert!(expected[0].0.is_empty());
        engine.cancel(id).expect("cancel");
        assert_eq!(engine.wait(id), Some(JobState::Cancelled));
        drop(engine);
        let recovered = rows(&open());
        assert_eq!(recovered.first(), expected.first());
        assert_eq!(recovered.last(), expected.last());
        assert!(
            recovered == expected,
            "recovered rows differ from the live prefix"
        );
    }

    #[test]
    fn cancel_after_collision_checkpoint_wins_before_park_publication_serial() {
        cancel_after_collision_checkpoint(1);
    }

    #[test]
    fn cancel_after_collision_checkpoint_wins_before_park_publication_batch() {
        cancel_after_collision_checkpoint(4);
    }

    fn cancel_after_collision_checkpoint(width: usize) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(
            FakeVfs::builder()
                .parallel_items(width)
                .file_with_content("/a", b"source alpha")
                .file_with_content("/b", b"source bravo distinct")
                .dir("/out")
                .build(),
        );
        vfs.schedule(
            FaultRule::occupy(
                OpKind::NoReplacePublish,
                &vp("/out/a"),
                b"occupant alpha".to_vec(),
            )
            .on_path(&vp("/out/a")),
        );
        let engine = Engine::open(vfs.clone(), Journal::open(&path).expect("journal"), |_| {})
            .expect("engine");
        let (checkpoint_tx, checkpoint_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        *lock(&engine.shared.before_stop_publication) = Some(Box::new(move || {
            checkpoint_tx.send(()).expect("checkpoint reached");
            release_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("release checkpoint");
        }));
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a"), vp("/b")],
                    destination: vp("/out"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        checkpoint_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("real collision checkpoint");
        assert_eq!(
            engine.job(id).expect("before publication").state,
            JobState::Running
        );
        assert!(engine
            .job(id)
            .expect("before publication")
            .parked_on
            .is_none());
        engine
            .cancel(id)
            .expect("cancel wins decision boundary before publication");
        release_tx.send(()).expect("release publisher");
        assert_eq!(engine.wait(id), Some(JobState::Cancelled), "width {width}");
        let job = engine.job(id).expect("cancelled job");
        assert!(job.parked_on.is_none());
        let copied_b = vfs.metadata(&vp("/out/b")).is_ok();
        assert_eq!(job.progress.items_done, u64::from(copied_b));
        assert_eq!(
            vfs.read(&vp("/out/a"))
                .expect("occupant")
                .read_to_end()
                .expect("bytes"),
            b"occupant alpha"
        );
        if copied_b {
            assert_eq!(
                vfs.read(&vp("/out/b"))
                    .expect("completed sibling")
                    .read_to_end()
                    .expect("bytes"),
                b"source bravo distinct"
            );
        }
        assert!(engine
            .resolve_conflict_named_observed(id, "unasked", None)
            .is_err());
        let text = lock(&engine.shared.journal)
            .as_ref()
            .expect("journal")
            .read_text_for_test();
        assert!(!text.contains("\"Parked\""));
        assert_eq!(
            text.contains("\"StartedBatch\""),
            width > 1,
            "actual batch route"
        );
        drop(engine);
        let reopened = Engine::open(
            vfs.clone(),
            Journal::open(&path).expect("reopen journal"),
            |_| {},
        )
        .expect("reopen");
        let job = reopened.job(id).expect("reopened job");
        assert_eq!(job.state, JobState::Cancelled);
        assert!(job.parked_on.is_none());
        assert!(!job.awaiting_resume);
        for (source, source_bytes) in [
            ("/a", b"source alpha".as_slice()),
            ("/b", b"source bravo distinct".as_slice()),
        ] {
            assert_eq!(
                vfs.read(&vp(source))
                    .expect("source")
                    .read_to_end()
                    .expect("source bytes"),
                source_bytes
            );
        }
    }

    #[test]
    fn park_io_never_exposes_an_answerable_question_or_blocks_queries() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a", b"source")
                .dir("/out")
                .file_with_content("/out/a", b"occupant")
                .build(),
        );
        let engine = Arc::new(
            Engine::open(vfs.clone(), Journal::open(&path).expect("journal"), |_| {})
                .expect("engine"),
        );
        // Plan first, then stop the runner at its collision metadata request.
        let spec = JobSpec::new(
            JobRequest::Copy {
                sources: vec![vp("/a")],
                destination: vp("/out"),
            },
            ConflictPolicy::Ask,
        );
        let (rule, gate) = FaultRule::hang(OpKind::Metadata);
        vfs.schedule(rule.on_path(&vp("/out/a")).after_calls(1));
        let id = engine.submit(spec).expect("submit");
        assert!(gate.wait_until_waiting(1, Duration::from_secs(5)));
        let journal_guard = lock(&engine.shared.journal);
        gate.release();
        wait_for_decision_boundary(&engine);
        // Worker is blocked on journal I/O; these queries remain synchronous.
        let observation = engine.job(id).expect("query during park I/O");
        assert_eq!(observation.state, JobState::Running);
        assert!(observation.parked_on.is_none());
        let answerer = Arc::clone(&engine);
        let answer = thread::spawn(move || {
            answerer.resolve_conflict_named_observed(id, "stale", Some(observation.generation))
        });
        drop(journal_guard);
        assert!(answer.join().expect("answer thread").is_err());
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        engine.pause(id).expect("pause");
        engine
            .resolve_conflict_named_observed(id, "chosen", None)
            .expect("answer");
        assert_eq!(engine.wait(id), Some(JobState::Paused));
        let text = lock(&engine.shared.journal)
            .as_ref()
            .expect("journal")
            .read_text_for_test();
        assert!(
            text.find("\"Parked\"").expect("park")
                < text.find("\"NamedResolved\"").expect("answer")
        );
        let replay = crate::replay(&path).expect("replay");
        let job = replay.jobs.iter().find(|j| j.id == id).expect("job");
        assert!(job.parked.is_none());
        assert_eq!(job.items[0].target(), &vp("/out/chosen"));
        assert!(vfs.metadata(&vp("/out/chosen")).is_err());
    }

    #[test]
    fn failed_stop_check_and_terminal_append_share_the_cancel_boundary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a", b"source")
                .dir("/out")
                .file_with_content("/out/a", b"occupant")
                .build(),
        );
        let engine = Arc::new(
            Engine::open(vfs, Journal::open(&path).expect("journal"), |_| {}).expect("engine"),
        );
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a")],
                    destination: vp("/out"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        // Hold the journal so the failed stop can't publish until it is durable.
        let journal_guard = lock(&engine.shared.journal);
        let stopping = Arc::clone(&engine);
        let stop = thread::spawn(move || {
            publish_stop(&stopping.shared, id.get(), None, true).expect("publish stop");
            mark_stopped(&stopping.shared, id.get());
        });
        wait_for_decision_boundary(&engine);
        assert_eq!(
            engine.job(id).expect("query during terminal I/O").state,
            JobState::AwaitingDecision
        );
        let cancelling = Arc::clone(&engine);
        let cancel = thread::spawn(move || cancelling.cancel(id));
        drop(journal_guard);
        stop.join().expect("stop notifier");
        cancel.join().expect("cancel thread").expect("cancel");
        let replay = crate::replay(&path).expect("replay");
        assert_eq!(
            replay
                .jobs
                .iter()
                .find(|job| job.id == id)
                .expect("job")
                .state,
            engine.job(id).expect("live job").state
        );
    }

    #[test]
    fn a_late_park_stop_cannot_overwrite_a_concurrent_cancel_in_the_journal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a", b"source")
                .dir("/out")
                .file_with_content("/out/a", b"occupant")
                .build(),
        );
        let engine =
            Engine::open(vfs, Journal::open(&path).expect("journal"), |_| {}).expect("engine");
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a")],
                    destination: vp("/out"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        engine.cancel(id).expect("cancel published park");
        // Deterministically run the old worker's delayed stop notification
        // after the concurrent control action has settled the visible park.
        mark_stopped(&engine.shared, id.get());
        assert_eq!(engine.job(id).expect("live job").state, JobState::Cancelled);
        let replay = crate::replay(&path).expect("replay");
        assert_eq!(
            replay
                .jobs
                .iter()
                .find(|job| job.id == id)
                .expect("job")
                .state,
            JobState::Cancelled
        );
    }

    #[test]
    fn cancel_serializes_with_answer_io_and_refused_answers_never_replay() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let vfs = Arc::new(
            FakeVfs::builder()
                .file_with_content("/a", b"source")
                .dir("/out")
                .file_with_content("/out/a", b"occupant")
                .build(),
        );
        let engine = Arc::new(
            Engine::open(vfs.clone(), Journal::open(&path).expect("journal"), |_| {})
                .expect("engine"),
        );
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/a")],
                    destination: vp("/out"),
                },
                ConflictPolicy::Ask,
            ))
            .expect("submit");
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        engine.pause(id).expect("pause before answer");
        let journal_guard = lock(&engine.shared.journal);
        let answering = Arc::clone(&engine);
        let answer =
            thread::spawn(move || answering.resolve_conflict_named_observed(id, "accepted", None));
        wait_for_decision_boundary(&engine);
        assert_eq!(
            engine.job(id).expect("query during answer I/O").state,
            JobState::AwaitingDecision
        );
        let cancelling = Arc::clone(&engine);
        let (started_tx, started_rx) = mpsc::channel();
        let cancellation = thread::spawn(move || {
            started_tx.send(()).expect("started");
            cancelling.cancel(id)
        });
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("cancel launched");
        drop(journal_guard);
        answer
            .join()
            .expect("answer thread")
            .expect("accepted answer");
        cancellation.join().expect("cancel thread").expect("cancel");
        assert_eq!(engine.wait(id), Some(JobState::Cancelled));
        assert!(engine
            .resolve_conflict_named_observed(id, "refused", None)
            .is_err());
        let replay = crate::replay(&path).expect("replay");
        let job = replay.jobs.iter().find(|j| j.id == id).expect("job");
        assert_eq!(job.state, JobState::Cancelled);
        assert_eq!(job.items[0].target(), &vp("/out/accepted"));
        assert!(!lock(&engine.shared.journal)
            .as_ref()
            .expect("journal")
            .read_text_for_test()
            .contains("refused"));
        assert_eq!(
            vfs.read(&vp("/out/a"))
                .expect("read")
                .read_to_end()
                .expect("bytes"),
            b"occupant"
        );
    }
}

#[path = "engine_redo.rs"]
mod engine_redo;

#[path = "engine_archive_password.rs"]
pub(crate) mod archive_password;

#[path = "engine_read_only.rs"]
pub(crate) mod read_only;

#[path = "engine_archive_test.rs"]
mod engine_archive_test;
#[path = "engine_replace.rs"]
mod engine_replace;
#[path = "engine_unpack.rs"]
mod engine_unpack;

#[path = "engine_undo.rs"]
mod engine_undo;

#[cfg(test)]
#[path = "failure_parking_tests.rs"]
mod failure_parking_tests;

#[cfg(test)]
#[path = "history_search_tests.rs"]
mod history_search_tests;

#[cfg(test)]
mod phase3_skip_boundary_tests {
    use super::*;
    use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};

    fn vp(path: &str) -> quickthorn_vfs::VPath {
        quickthorn_vfs::VPath::parse(path).expect("path")
    }

    #[test]
    fn phase3_captured_children_name_source_parent() {
        let request = JobRequest::TransferChildren {
            operation: quickthorn_api::TransferOperation::Copy,
            parent: vp("/src"),
            names: vec![
                quickthorn_vfs::VfsName::from("first"),
                quickthorn_vfs::VfsName::from("second"),
            ]
            .into(),
            destination: vp("/dst"),
        };
        let RouteSummary::Transfer { sources, .. } = route_summary(&request) else {
            panic!("transfer route");
        };
        assert_eq!(sources.count, 2);
        assert_eq!(sources.representative, "/src");
    }
    fn fixture() -> Arc<FakeVfs> {
        let mut builder = FakeVfs::builder().dir("/src").dir("/dst");
        for index in 0..10 {
            builder = builder
                .file_with_content(&format!("/src/{index}"), vec![1; 500])
                .file_with_content(&format!("/dst/{index}"), vec![2; 50]);
        }
        Arc::new(builder.build())
    }
    fn request() -> JobSpec {
        JobSpec::new(
            JobRequest::Copy {
                sources: (0..10).map(|index| vp(&format!("/src/{index}"))).collect(),
                destination: vp("/dst"),
            },
            ConflictPolicy::Skip,
        )
    }

    #[test]
    fn phase3_skip_checkpoint_failure_never_publishes_settled_work() {
        let vfs = fixture();
        let (rule, gate) = FaultRule::hang(OpKind::Metadata);
        vfs.schedule(rule.on_path(&vp("/dst/0")).after_calls(1));
        let dir = tempfile::tempdir().expect("tempdir");
        let engine = Engine::open(
            vfs.clone() as Arc<_>,
            Journal::open(dir.path().join("queue.jsonl")).expect("journal"),
            |_| {},
        )
        .expect("engine");
        let id = engine.submit_deferred(request()).expect("submit");
        assert!(gate.wait_until_entered(Duration::from_secs(10)));
        lock(&engine.shared.journal)
            .as_mut()
            .expect("journal")
            .make_read_only_for_test();
        gate.release();
        assert_eq!(engine.wait(id), Some(JobState::Failed));
        let job = engine.job(id).expect("job");
        assert_eq!(job.progress.items_done, 0);
        assert_eq!(job.progress.bytes_skipped, Some(0));
        assert_eq!(job.skipped, 0);
        assert_eq!(vfs.metadata(&vp("/dst/9")).expect("untouched").size, 50);
    }

    #[test]
    fn phase3_cancel_during_skip_confirmation_stops_new_dispatch() {
        let vfs = fixture();
        let (rule, gate) = FaultRule::hang(OpKind::Metadata);
        vfs.schedule(rule.on_path(&vp("/dst/0")).after_calls(1));
        vfs.schedule(
            FaultRule::fail(
                OpKind::Metadata,
                VfsError::Other {
                    message: "unreachable fault".into(),
                },
            )
            .on_path(&vp("/dst/9"))
            .after_calls(1000),
        );
        let engine = Engine::new(vfs.clone() as Arc<_>, |_| {});
        let id = engine.submit_deferred(request()).expect("submit");
        assert!(gate.wait_until_entered(Duration::from_secs(10)));
        engine.cancel(id).expect("cancel");
        gate.release();
        assert_eq!(engine.wait(id), Some(JobState::Cancelled));
        assert!(engine.job(id).expect("job").skipped <= 1);
        assert_eq!(
            vfs.fault_reports()[1].calls_seen,
            1,
            "only the initial scan can inspect the final target"
        );
    }

    #[test]
    fn settled_mutated_targets_tracks_copy_delete_and_archive_descendants() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/src")
                .dir("/dst")
                .dir("/dst/archive.zip")
                .dir("/dst/archive.zip/sub")
                .dir("/other")
                .file_with_content("/src/a.txt", b"hello".to_vec())
                .file_with_content("/src/b.txt", b"world".to_vec())
                .file_with_content("/dst/archive.zip/sub/old.txt", b"old".to_vec())
                .build(),
        );
        let engine = Engine::new(vfs, |_| {});
        let cursor = engine.terminal_sequence_cursor();

        // Copy /src/a.txt -> /dst/archive.zip
        let copy_job = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/src/a.txt")],
                    destination: vp("/dst/archive.zip"),
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit copy");
        assert_eq!(engine.wait(copy_job), Some(JobState::Completed));

        let src_path = vp("/src");
        let dst_path = vp("/dst");
        let archive_path = vp("/dst/archive.zip");
        let other_path = vp("/other");
        let targets = [
            MutationTarget {
                path: &src_path,
                include_descendants: false,
            },
            MutationTarget {
                path: &dst_path,
                include_descendants: false,
            },
            MutationTarget {
                path: &archive_path,
                include_descendants: true,
            },
            MutationTarget {
                path: &other_path,
                include_descendants: false,
            },
        ];
        let (matched, cursor) = engine.settled_mutated_targets(cursor, &targets);
        assert_eq!(
            matched,
            vec![2],
            "copy must match destination archive only, never read-only source or parent dir"
        );

        // Watermark advanced: calling again with no new settled jobs matches nothing.
        let (again, cursor) = engine.settled_mutated_targets(cursor, &targets);
        assert!(again.is_empty());

        // Copy into parent /dst must NOT spuriously match nested /dst/archive.zip.
        let sibling_copy = engine
            .submit(JobSpec::new(
                JobRequest::Copy {
                    sources: vec![vp("/src/b.txt")],
                    destination: vp("/dst"),
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit sibling copy");
        assert_eq!(engine.wait(sibling_copy), Some(JobState::Completed));
        let (matched, cursor) = engine.settled_mutated_targets(cursor, &targets);
        assert_eq!(
            matched,
            vec![1],
            "copying b.txt into /dst must match /dst only, not /dst/archive.zip"
        );

        // Delete inside /dst/archive.zip/sub matches both /dst/archive.zip/sub and archive root
        // (include_descendants: true), but not a non-archive ancestor with include_descendants: false.
        let delete_job = engine
            .submit(JobSpec::new(
                JobRequest::Delete {
                    targets: vec![vp("/dst/archive.zip/sub/old.txt")],
                    recursive: false,
                },
                ConflictPolicy::Fail,
            ))
            .expect("submit delete");
        assert_eq!(engine.wait(delete_job), Some(JobState::Completed));
        let sub_path = vp("/dst/archive.zip/sub");
        let delete_targets = [
            MutationTarget {
                path: &dst_path,
                include_descendants: false,
            },
            MutationTarget {
                path: &archive_path,
                include_descendants: true,
            },
            MutationTarget {
                path: &sub_path,
                include_descendants: true,
            },
        ];
        let (matched, _cursor) = engine.settled_mutated_targets(cursor, &delete_targets);
        assert_eq!(matched, vec![1, 2]);
    }
}

#[cfg(test)]
mod history_route_tests {
    use super::*;
    use quickthorn_api::TransferOperation;
    use quickthorn_vfs::SetAttributesRequest;

    #[test]
    fn history_maps_each_request_to_a_kind_and_route() {
        let path = |value| VPath::parse(value).expect("fixture path");
        let from = || path("/src/first");
        let to = || path("/dst");
        let first = Some(("/src/first", 1));
        let two = Some(("/src/first", 2));
        let destination = Some("/dst");
        let children = |operation| JobRequest::TransferChildren {
            operation,
            parent: path("/src"),
            names: Arc::from([VfsName::from("first"), VfsName::from("second")]),
            destination: to(),
        };
        let sources = || vec![from(), path("/src/second")];
        let cases = [
            (
                children(TransferOperation::Copy),
                OpKind::Copy,
                two,
                destination,
            ),
            (
                children(TransferOperation::Move),
                OpKind::Move,
                two,
                destination,
            ),
            (
                JobRequest::Copy {
                    sources: sources(),
                    destination: to(),
                },
                OpKind::Copy,
                two,
                destination,
            ),
            (
                JobRequest::Move {
                    sources: sources(),
                    destination: to(),
                },
                OpKind::Move,
                two,
                destination,
            ),
            (
                JobRequest::CopyTo {
                    source: from(),
                    target: to(),
                },
                OpKind::Copy,
                first,
                destination,
            ),
            (
                JobRequest::MoveTo {
                    source: from(),
                    target: to(),
                },
                OpKind::Move,
                first,
                destination,
            ),
            (
                JobRequest::Delete {
                    targets: sources(),
                    recursive: false,
                },
                OpKind::DeleteAndTrash,
                two,
                None,
            ),
            (
                JobRequest::Trash { targets: sources() },
                OpKind::DeleteAndTrash,
                two,
                None,
            ),
            (
                JobRequest::Rename {
                    from: from(),
                    to: to(),
                },
                OpKind::Rename,
                first,
                destination,
            ),
            (
                JobRequest::MultiRename {
                    pairs: vec![(from(), to()), (path("/src/second"), path("/dst2"))],
                },
                OpKind::Rename,
                two,
                destination,
            ),
            (
                JobRequest::Mkdir { path: from() },
                OpKind::NewFolder,
                first,
                None,
            ),
            (
                JobRequest::MkdirAll {
                    path: from(),
                    levels: 2,
                },
                OpKind::NewFolder,
                first,
                None,
            ),
            (
                JobRequest::CreateFile { path: from() },
                OpKind::NewFolder,
                first,
                None,
            ),
            (
                JobRequest::ChangeAttributes {
                    targets: sources(),
                    recursive: false,
                    attributes: SetAttributesRequest::default(),
                },
                OpKind::Attributes,
                two,
                None,
            ),
            (
                JobRequest::Pack {
                    sources: sources(),
                    destination: to(),
                },
                OpKind::Archive,
                two,
                destination,
            ),
            (
                JobRequest::SplitFile {
                    source: from(),
                    destination_dir: to(),
                    part_size_bytes: 4096,
                    manifest: crate::SplitManifestKind::None,
                },
                OpKind::Archive,
                first,
                destination,
            ),
            (
                JobRequest::CombineFiles {
                    source: crate::CombineSource::Parts(sources()),
                    destination: to(),
                    verify_manifest: false,
                },
                OpKind::Archive,
                two,
                destination,
            ),
            (
                JobRequest::CombineFiles {
                    source: crate::CombineSource::Starter(from()),
                    destination: to(),
                    verify_manifest: false,
                },
                OpKind::Archive,
                first,
                destination,
            ),
            (
                JobRequest::Undo {
                    source_job_id: JobId::new(1),
                },
                OpKind::Other,
                None,
                None,
            ),
        ];
        for (request, kind, expected_source, expected_destination) in cases {
            assert_eq!(op_kind(&request), kind, "{request:?}");
            let (source, destination) = history_paths(&request);
            let source = source.map(|(path, count)| (path.display(), count));
            assert_eq!(
                source.as_ref().map(|(path, count)| (path.as_str(), *count)),
                expected_source,
                "{request:?}"
            );
            assert_eq!(
                destination.map(HistoryPath::display).as_deref(),
                expected_destination,
                "{request:?}"
            );
        }
    }
    /// `queue.reveal`'s destination per request kind: the first source's
    /// counterpart, never the second source's, and nothing for requests that
    /// write nothing. The source is History's first source.
    #[test]
    fn reveal_destination_is_the_first_sources_counterpart_for_each_kind() {
        let path = |value| VPath::parse(value).expect("fixture path");
        let sources = || vec![path("/src/first"), path("/src/second")];
        let pairs = || {
            vec![
                (path("/src/first"), path("/dst/one")),
                (path("/src/second"), path("/dst/two")),
            ]
        };
        let cases = [
            (
                JobRequest::TransferChildren {
                    operation: TransferOperation::Copy,
                    parent: path("/src"),
                    names: Arc::from([VfsName::from("first"), VfsName::from("second")]),
                    destination: path("/dst"),
                },
                Some("/dst/first"),
            ),
            (
                JobRequest::Copy {
                    sources: sources(),
                    destination: path("/dst"),
                },
                Some("/dst/first"),
            ),
            (
                JobRequest::Move {
                    sources: sources(),
                    destination: path("/dst"),
                },
                Some("/dst/first"),
            ),
            (
                JobRequest::CopyTo {
                    source: path("/src/first"),
                    target: path("/dst/renamed"),
                },
                Some("/dst/renamed"),
            ),
            (
                JobRequest::MoveTo {
                    source: path("/src/first"),
                    target: path("/dst/renamed"),
                },
                Some("/dst/renamed"),
            ),
            (
                JobRequest::TransferPairs {
                    op: TransferOperation::Move,
                    pairs: pairs(),
                },
                Some("/dst/one"),
            ),
            (
                JobRequest::Rename {
                    from: path("/src/first"),
                    to: path("/src/renamed"),
                },
                Some("/src/renamed"),
            ),
            (JobRequest::MultiRename { pairs: pairs() }, Some("/dst/one")),
            (
                JobRequest::Delete {
                    targets: sources(),
                    recursive: false,
                },
                None,
            ),
            (JobRequest::Trash { targets: sources() }, None),
            (
                JobRequest::Mkdir {
                    path: path("/src/new"),
                },
                Some("/src/new"),
            ),
            (
                JobRequest::MkdirAll {
                    path: path("/src/a/b"),
                    levels: 2,
                },
                Some("/src/a/b"),
            ),
            (
                JobRequest::CreateFile {
                    path: path("/src/new.txt"),
                },
                Some("/src/new.txt"),
            ),
            (
                JobRequest::ChangeAttributes {
                    targets: sources(),
                    recursive: false,
                    attributes: SetAttributesRequest::default(),
                },
                Some("/src/first"),
            ),
            (
                JobRequest::Pack {
                    sources: sources(),
                    destination: path("/dst/photos.zip"),
                },
                Some("/dst/photos.zip"),
            ),
            (
                JobRequest::SplitFile {
                    source: path("/src/movie.bin"),
                    destination_dir: path("/dst"),
                    part_size_bytes: 4096,
                    manifest: crate::SplitManifestKind::None,
                },
                Some("/dst/movie.bin.001"),
            ),
            (
                JobRequest::CombineFiles {
                    source: crate::CombineSource::Parts(sources()),
                    destination: path("/dst/joined.bin"),
                    verify_manifest: false,
                },
                Some("/dst/joined.bin"),
            ),
            (
                JobRequest::Undo {
                    source_job_id: JobId::new(1),
                },
                None,
            ),
        ];
        for (request, expected) in cases {
            assert_eq!(
                first_destination(&request)
                    .map(|path| path.display())
                    .as_deref(),
                expected,
                "{request:?}"
            );
            assert_eq!(
                history_paths(&request)
                    .0
                    .map(|(path, _)| path.to_vpath().display()),
                history_paths(&request).0.map(|(path, _)| path.display()),
                "{request:?}"
            );
        }
    }
}
