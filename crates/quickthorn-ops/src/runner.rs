//! Executing one item.
//!
//! Everything here is synchronous and single-item: no queue, no threads, no
//! journal. That is deliberate — the unit of work is also the unit of
//! checkpointing (ADR-0012 makes each publish atomic, so "item N is complete"
//! is a fact the provider already guarantees), and keeping the execution of
//! one item free of the machinery around it is what lets the fault matrix aim
//! at exactly one thing at a time.
//!
//! # The collision check happens *here*, not in the plan
//!
//! The pre-scan records what it saw, and by the time an item runs that may be
//! stale in either direction. So every item that could destroy something looks
//! again, immediately before acting. The plan's record is an optimisation that
//! lets a frontend answer most questions up front; it is never the authority.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

use crate::rate_limiter::{GlobalRate, TransferRate};

use quickthorn_platform::trash::{
    Trash, TrashError, TrashMoveOutcome, TrashPurgeError, TrashReceipt, TrashRestoreError,
    TrashRestoreOutcome, TrashRestoreTarget,
};
use quickthorn_vfs::{
    member_names_for_sources, pack_and_publish_with_options, pack_kind_from_name, DeleteMode,
    FastCopyOptions, FastCopyProgress, FileType, GuardedBackupRestoreOutcome, MutationProof,
    PackInput, RenameOptions, StagingTag, UndoBackupTag, VPath, VfsError, VfsProvider,
    WriteOptions,
};

use quickthorn_api::ConflictPolicy;

use crate::hashing::Sha256Hasher;
use crate::job::{Collision, ItemAction, MoveLeafKind, PlanItem};
use crate::{BackupOwnership, RelocationIdentity};
use quickthorn_vfs::{CheckVerdict, CheckedWrite, CheckedWriteError};

/// What a caller has asked a running job to do.
///
/// Three of these are decisions someone made about the *job*; the fourth is
/// something that happened to the *process*, and keeping them apart is the
/// whole point of the type. See [`ControlState::Abandoned`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlState {
    /// Keep going.
    Run,
    /// Stop at the next boundary; the job is resumable.
    Paused,
    /// Stop at the next boundary; the job is over.
    Cancelled,
    /// Stop at the next boundary because the engine is going away. The job is
    /// **not** over.
    ///
    /// A process ending is an interruption, not a decision, and the queue
    /// already knows what to do with an interruption: a job that was not
    /// finished comes back `Queued` and can be resumed. Spelling that as
    /// [`Self::Cancelled`] — as this crate did until FINDING-8 — journals a
    /// terminal state nobody chose, which is how `quickthorn-cli copy --queue DIR`
    /// without `--wait` came to return a job id for work that had been
    /// cancelled from under the caller and could never be run again.
    ///
    /// It stops a worker exactly as the other two do: an item boundary, no
    /// half-written destination, no orphan. What differs is only what is
    /// written down afterwards, which is nothing.
    Abandoned,
}

/// A pause/cancel switch shared between a caller and the worker running a job.
///
/// Workers read the switch atomically at each 64 KiB boundary. A rate-limited
/// copy can also park on its job's condition variable between chunks.
#[derive(Clone, Default)]
pub struct Control(Arc<ControlInner>);

#[derive(Default)]
struct ControlInner {
    state: AtomicU8,
    limited: AtomicBool,
    rate: OnceLock<TransferRate>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("state", &self.state())
            .finish()
    }
}

const CONTROL_RUN: u8 = 0;
const CONTROL_PAUSED: u8 = 1;
const CONTROL_CANCELLED: u8 = 2;
const CONTROL_ABANDONED: u8 = 3;

impl Control {
    pub fn state(&self) -> ControlState {
        match self.0.state.load(Ordering::Relaxed) {
            CONTROL_PAUSED => ControlState::Paused,
            CONTROL_CANCELLED => ControlState::Cancelled,
            CONTROL_ABANDONED => ControlState::Abandoned,
            _ => ControlState::Run,
        }
    }

    pub fn pause(&self) {
        // Never un-cancels: cancellation is terminal, and a pause arriving
        // after it must not resurrect a job the caller has already given up
        // on.
        let _ = self.0.state.compare_exchange(
            CONTROL_RUN,
            CONTROL_PAUSED,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        self.wake_rate();
    }

    pub fn resume(&self) {
        let _ = self.0.state.compare_exchange(
            CONTROL_PAUSED,
            CONTROL_RUN,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }

    pub fn cancel(&self) {
        self.0.state.store(CONTROL_CANCELLED, Ordering::Relaxed);
        self.wake_rate();
    }

    /// The engine is going away: stop at the next boundary, decide nothing.
    ///
    /// **Never overwrites a cancel**, and a cancel arriving afterwards does win
    /// — the same asymmetry [`Self::pause`] has, for the same reason: a
    /// decision outranks a circumstance. Downgrading a cancel to "abandoned"
    /// would resurrect, on the next open, a job the user had stopped.
    ///
    /// # This is defence in depth, not a race that exists today
    ///
    /// Say so plainly, because a guard that quietly describes an unreachable
    /// interleaving is a guard nobody can judge. `Engine::drop` takes
    /// `&mut self` and is this function's only caller; `Engine::cancel` takes
    /// `&self` and is `Control::cancel`'s only caller; `Engine` is neither
    /// `Clone` nor shared behind a handle of its own type. So no cancel can
    /// currently be in flight while the shutdown sweep runs, and the drop holds
    /// the jobs lock across its whole loop besides.
    ///
    /// The guard stays because that is an argument about *today's callers*, not
    /// about the type: `Control` is `pub`, both methods take `&self`, and the
    /// pair of them is exactly the kind of thing a future embedder — or a queue
    /// that grows a second owner — reaches for. `an_abandon_never_downgrades_a_cancel_but_a_cancel_outranks_an_abandon`
    /// in `tests/queue.rs` exercises the two calls directly for the same reason:
    /// driven through the engine, the guard is unreachable and the test would
    /// pass with the guard deleted.
    ///
    /// A compare-exchange loop rather than a store, because that asymmetry
    /// cannot be expressed by a store, and rather than a single
    /// `compare_exchange` from `RUN`, because a *paused* job being abandoned is
    /// the ordinary case for a shutdown and must not be left looking resumable
    /// by a worker that is about to disappear.
    pub fn abandon(&self) {
        let mut current = self.0.state.load(Ordering::Relaxed);
        while current != CONTROL_CANCELLED && current != CONTROL_ABANDONED {
            match self.0.state.compare_exchange_weak(
                current,
                CONTROL_ABANDONED,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    self.wake_rate();
                    return;
                }
                Err(actual) => current = actual,
            }
        }
    }

    pub(crate) fn bind_rate(
        &self,
        clock: &Arc<dyn crate::Clock>,
        global: &GlobalRate,
        limit: Option<u64>,
    ) {
        self.0.rate.get_or_init(|| {
            self.0.limited.store(
                limit.is_some() || crate::engine::lock(global).is_some(),
                Ordering::Relaxed,
            );
            TransferRate::new(clock.clone(), global.clone(), limit)
        });
    }

    pub(crate) fn set_job_rate(&self, limit: Option<u64>) {
        if let Some(rate) = self.0.rate.get() {
            rate.set_job_limit(limit);
        }
    }

    pub(crate) fn refresh_rate(&self, job_limit: bool, global_limit: bool) {
        self.0
            .limited
            .store(job_limit || global_limit, Ordering::Relaxed);
        self.wake_rate();
    }

    fn wake_rate(&self) {
        if let Some(rate) = self.0.rate.get() {
            rate.wake();
        }
    }

    pub(crate) fn waiting_for_speed_limit(&self) -> bool {
        !self.interrupted() && self.rate().is_some_and(TransferRate::is_waiting)
    }

    fn rate(&self) -> Option<&TransferRate> {
        if self.0.limited.load(Ordering::Relaxed) {
            self.0.rate.get()
        } else {
            None
        }
    }

    pub(crate) fn is_rate_limited(&self) -> bool {
        self.0.limited.load(Ordering::Relaxed)
    }

    pub(crate) fn interrupted(&self) -> bool {
        !matches!(self.state(), ControlState::Run)
    }
}

/// Bytes moved per read/write turn.
///
/// 64 KiB: large enough that syscall overhead disappears against real I/O,
/// small enough that pause and cancel — which take effect at a chunk boundary
/// — stay imperceptible, and small enough that a copy of a file larger than
/// memory is still just a loop.
pub(crate) const CHUNK: usize = 64 * 1024;

/// What happened to one item.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub struct ManagedRelocation {
    pub digest: [u8; 32],
    pub restore_generation: Option<[u8; 16]>,
}

#[derive(Debug)]
pub struct ManagedReceiptObligation {
    pub from: VPath,
    pub to: VPath,
    pub receipt: ManagedRelocation,
    pub owner: Option<([u8; 16], quickthorn_api::JobId)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemMutation {
    LinkCreated {
        target: VPath,
        kind: quickthorn_vfs::LinkKind,
        created: quickthorn_vfs::LinkCreated,
    },
    /// Runtime-only entry evidence for cursor arrival, independent of Undo.
    ObservedEntry {
        target: VPath,
        identity: quickthorn_vfs::ObjectIdentity,
    },
    /// A new entry was published with a proof derived by its provider.
    Created { target: VPath, proof: MutationProof },
    /// One exact entry moved between provider paths.
    Relocated {
        from: VPath,
        to: VPath,
        identity: RelocationIdentity,
    },
    /// A guarded directory relocation associated with one exact managed receipt.
    ManagedRelocated {
        from: VPath,
        to: VPath,
        identity: RelocationIdentity,
        receipt: ManagedRelocation,
    },
    /// A published result replaced an entry held under the exact backup tag.
    Replaced {
        target: VPath,
        backup: BackupOwnership,
        proof: MutationProof,
    },
    /// The platform trash port returned an exact portable restore receipt.
    Trashed {
        original: VPath,
        receipt: TrashReceipt,
    },
    /// Missing parent directories recreated while restoring a trash item.
    RecreatedParents { parents: Vec<String> },
    /// Guarded source removal at the end of a cross-volume move. Paired in the
    /// engine with its proven destination copy/directory to form a reversible
    /// cross-volume move effect (or fails closed to an undo barrier if unpaired).
    CrossVolumeSourceRemoved {
        source: VPath,
        destination: VPath,
        is_dir: bool,
    },
    /// Mutation completed, but no complete safe inverse was captured.
    Irreversible { reason: String },
}

/// Undo-status reasons are shown to the user as-is (UX-03): short, plain,
/// and free of internal paths and error text.
pub(crate) const UNPROVEN_RESULT_REASON: &str =
    "Undo is unavailable here: this location cannot prove the new item is unchanged";
const FAST_WRITE_UNPROVEN_REASON: &str =
    "Undo is unavailable: Fast write mode skips per-file undo proofs";
const UNKEPT_REPLACEMENT_REASON: &str = "Undo is unavailable: the replaced item could not be kept";
const ATTRIBUTES_UNDO_UNAVAILABLE_REASON: &str = "Undo is unavailable for attribute changes";
/// Undo barrier reason published after a restore-from-trash job settles.
pub const TRASH_RESTORE_UNDO_BARRIER_REASON: &str =
    "Restored items can be sent to Trash again with F8";
/// Undo barrier reason published after a purge-from-trash or empty-trash job settles.
pub const TRASH_PURGE_UNDO_BARRIER_REASON: &str = "Permanently deleted items cannot be recovered";

fn created_or_unavailable(
    target: &VPath,
    proof: Result<MutationProof, VfsError>,
) -> Vec<ItemMutation> {
    match proof {
        Ok(proof) => vec![ItemMutation::Created {
            target: target.clone(),
            proof,
        }],
        Err(_) => vec![ItemMutation::Irreversible {
            reason: UNPROVEN_RESULT_REASON.to_owned(),
        }],
    }
}

fn created_directory_facts(target: &VPath, ctx: &ItemContext<'_>) -> Vec<ItemMutation> {
    if ctx.fast_write {
        return vec![ItemMutation::Irreversible {
            reason: FAST_WRITE_UNPROVEN_REASON.to_owned(),
        }];
    }
    let mut facts = created_or_unavailable(target, ctx.provider.capture_mutation_proof(target));
    if let Ok(Some(identity)) = ctx.provider.observe_identity(target) {
        facts.push(ItemMutation::ObservedEntry {
            target: target.clone(),
            identity,
        });
    }
    facts
}

pub(crate) fn write_direct_bytes(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    bytes: &[u8],
    folders: &quickthorn_platform::file_batch::FolderBatch,
) -> Option<Executed> {
    if ctx.control.interrupted() {
        return Some(Executed::Interrupted);
    }
    let len = bytes.len() as u64;
    if ctx
        .control
        .rate()
        .is_some_and(|rate| !rate.account_segment(&ctx.control, len))
    {
        return Some(Executed::Interrupted);
    }
    let target = item.target();
    let direct_new_file = ctx.fast_write;
    if !direct_new_file && ctx.staging_tag.is_some() {
        if let Some(result) = ctx.provider.try_publish_member_in(
            target,
            bytes,
            &|| ctx.control.interrupted(),
            folders,
        ) {
            return direct_publication(ctx, target, len, result);
        }
        // No exclusive handle was acquired. Restore the ordinary live
        // symlink check before any fallback write or conflict handling.
        #[cfg(windows)]
        if let Err(error) = crate::unpack::refuse_existing_link(ctx.provider, target) {
            return Some(Executed::Failed(error));
        }
    }
    let mut writer = match ctx.provider.write(
        target,
        WriteOptions {
            staging_tag: ctx.staging_tag.clone(),
            require_proof: !ctx.fast_write,
            no_replace: true,
            direct_new_file,
        },
    ) {
        Ok(writer) => writer,
        Err(err)
            if matches!(
                err,
                VfsError::AlreadyExists { .. } | VfsError::IsADirectory { .. }
            ) || err.is_no_replace_unsupported() =>
        {
            return None;
        }
        Err(err) if is_interrupt(&err) => return Some(Executed::Interrupted),
        Err(error) => {
            let proof = if !direct_new_file
                && ctx
                    .provider
                    .capabilities_at(target)
                    .is_ok_and(|caps| caps.atomic_publish)
            {
                crate::RetryProof::AtomicStagingAbandoned
            } else {
                crate::RetryProof::Unknown
            };
            return Some(if proof == crate::RetryProof::Unknown {
                Executed::Failed(error)
            } else {
                Executed::RetryableFailed { error, proof }
            });
        }
    };
    if let Err(err) = writer.write_all(bytes) {
        return Some(if is_interrupt(&err) {
            Executed::Interrupted
        } else {
            Executed::Failed(err)
        });
    }
    if ctx.control.interrupted() {
        return Some(Executed::Interrupted);
    }
    direct_publication(ctx, target, len, writer.finish_with_proof())
}

fn direct_publication(
    ctx: &ItemContext<'_>,
    target: &VPath,
    len: u64,
    result: Result<quickthorn_vfs::WritePublication, VfsError>,
) -> Option<Executed> {
    match result {
        Ok(publication) => {
            if let Some(sink) = ctx.progress {
                sink(len);
            }
            Some(Executed::Done {
                bytes: len,
                mutations: published_mutation(ctx, target, false, publication.proof),
            })
        }
        Err(err)
            if matches!(
                err,
                VfsError::AlreadyExists { .. } | VfsError::IsADirectory { .. }
            ) || err.is_no_replace_unsupported() =>
        {
            None
        }
        Err(err) if is_interrupt(&err) => Some(Executed::Interrupted),
        Err(error) => Some(Executed::Failed(error)),
    }
}

pub(crate) fn published_mutation(
    ctx: &ItemContext<'_>,
    target: &VPath,
    overwrite: bool,
    proof: Option<MutationProof>,
) -> Vec<ItemMutation> {
    let Some(proof) = proof else {
        return vec![ItemMutation::Irreversible {
            reason: if ctx.fast_write {
                FAST_WRITE_UNPROVEN_REASON.to_owned()
            } else {
                UNPROVEN_RESULT_REASON.to_owned()
            },
        }];
    };
    if !overwrite {
        return vec![ItemMutation::Created {
            target: target.clone(),
            proof,
        }];
    }
    match ctx.overwrite_backup.as_ref() {
        Some(backup) => vec![ItemMutation::Replaced {
            target: target.clone(),
            backup: backup.ownership.clone(),
            proof,
        }],
        None => vec![ItemMutation::Irreversible {
            reason: UNKEPT_REPLACEMENT_REASON.to_owned(),
        }],
    }
}

/// Build an [`Executed::Done`] outcome for a no-replace file copy published by
/// [`quickthorn_vfs::VfsProvider::copy_batch`], matching [`published_mutation`].
pub(crate) fn copy_batch_done(
    target: &VPath,
    bytes: u64,
    proof: Option<MutationProof>,
    fast_write: bool,
) -> Executed {
    let mutations = match proof {
        Some(proof) => vec![ItemMutation::Created {
            target: target.clone(),
            proof,
        }],
        None => vec![ItemMutation::Irreversible {
            reason: if fast_write {
                FAST_WRITE_UNPROVEN_REASON.to_owned()
            } else {
                UNPROVEN_RESULT_REASON.to_owned()
            },
        }],
    };
    Executed::Done { bytes, mutations }
}

/// Build an [`Executed::Done`] outcome for a no-replace same-provider leaf move
/// published by [`quickthorn_vfs::VfsProvider::rename_batch`], matching `execute_move`.
pub(crate) fn move_batch_done(
    source: &VPath,
    target: &VPath,
    bytes: u64,
    identity: Option<String>,
) -> Executed {
    let mutations = match identity.and_then(|id| RelocationIdentity::new(id).ok()) {
        Some(identity) => vec![ItemMutation::Relocated {
            from: source.clone(),
            to: target.clone(),
            identity,
        }],
        None => vec![ItemMutation::Irreversible {
            reason: "Move/rename Undo is unavailable on this provider".to_owned(),
        }],
    };
    Executed::Done { bytes, mutations }
}

/// What happened to one item.
#[derive(Debug)]
pub enum Executed {
    /// The work was done. Carries the bytes actually moved, which for a copy
    /// is what the source turned out to hold rather than what the scan
    /// predicted.
    Done {
        bytes: u64,
        mutations: Vec<ItemMutation>,
    },
    /// One pack published the readable members of its batch.
    PackedWithEncryptedSkips {
        bytes: u64,
        mutations: Vec<ItemMutation>,
        skipped: Vec<usize>,
    },
    /// Nothing was done, deliberately, because the policy said to leave the
    /// destination alone.
    Skipped,
    SkippedEncrypted,
    /// The work could not be done.
    Failed(VfsError),
    /// The work failed with a typed trash-operation failure classification.
    FailedWithKind {
        error: VfsError,
        kind: crate::TrashItemFailureKind,
    },
    /// The runner positively established no remaining public mutation.
    RetryableFailed {
        error: VfsError,
        proof: crate::RetryProof,
    },
    RetryableVerifyBeside {
        error: VfsError,
        proof: crate::RetryProof,
        target: VPath,
    },
    /// An observed collision refused by the conflict policy.
    ConflictFailed(VfsError),
    /// Preparation of the real move item could not cover every source path.
    ScanFailed(Vec<crate::ScanError>),
    /// Expansion scan failed before any child work or retained backup.
    RetryableScanFailed(Vec<crate::ScanError>),
    /// The item failed after a filesystem mutation that cannot be proved
    /// reversible. The failure is still an item failure, while the mutation
    /// fact prevents an older undo slot from remaining usable.
    FailedWithMutations {
        error: VfsError,
        mutations: Vec<ItemMutation>,
    },
    /// A collision the policy did not settle. The caller parks the job and
    /// waits for a decision — the engine cannot ask, because there may be a
    /// socket between it and whoever could answer (ADR-0004).
    Parked(Collision),
    /// A move that could not be a rename. These items do the same job, and
    /// the caller splices them in where this one stood.
    ///
    /// Returned rather than performed inline so that a cross-device move of a
    /// large tree keeps per-item progress and stays cancellable — executing it
    /// here would make one item take minutes and answer nothing while it did.
    Expanded(Vec<PlanItem>),
    /// A pause or a cancel took effect partway through, so nothing was
    /// published and the item was not done.
    ///
    /// The item is not consumed: a resumed job redoes it from the start. That
    /// follows from the checkpoint being the item boundary — there is no
    /// partial file to resume into (ADR-0013), so there is no finer place to
    /// stop and no finer place to continue from.
    Interrupted,
}

/// Everything executing an item needs beyond the item itself.
#[derive(Clone)]
pub struct ItemContext<'a> {
    pub provider: &'a dyn VfsProvider,
    pub policy: ConflictPolicy,
    /// Checked between chunks, so a pause or cancel takes effect within one
    /// 64 KiB write rather than at the end of a four-gigabyte file.
    pub control: Control,
    /// Called as bytes accumulate within one item, every
    /// [`PROGRESS_STEP`] bytes.
    ///
    /// Byte-driven rather than time-driven on purpose. A timer would make the
    /// emission sequence depend on how fast the machine is, which is the
    /// property that turns a progress test into a flaky one and an assertion
    /// into a decoration.
    pub progress: Option<&'a (dyn Fn(u64) + Sync)>,
    /// The tag this item's write is staged under, so a process killed mid-item
    /// leaves something recovery can find (see `vfs-write`). `None` for a
    /// caller that will survive to run its own cleanup.
    pub staging_tag: Option<StagingTag>,
    /// Optional observation of which copy path ran for this item (fast /
    /// generic / fallback). Production leaves this `None`; tests and the CLI
    /// path-log env hook install a sink.
    pub on_copy_path: Option<&'a (dyn Fn(CopyPathKind) + Sync)>,
    /// When true, skip provider fast-copy and use the generic streaming loop.
    /// The `QUICKTHORN_COPY_FORCE_FALLBACK` env var also forces this (product-loop /
    /// e2e); prefer this field in unit tests to avoid process-wide env races.
    pub force_generic_copy: bool,
    /// Require copy publication to return a strong proof. The engine enables
    /// this only for durable work whose live provider identity is valid and
    /// whose target provider advertises strong proof support.
    pub require_copy_proof: bool,
    /// Opt-in fast write mode (ADR-0197): create brand-new unverified files
    /// directly without staging, rename, or per-file undo proofs.
    pub fast_write: bool,
    /// This is a copy and not half of a move. See
    /// [`FastCopyOptions::source_stays`].
    pub source_stays: bool,
    /// Platform trash port for [`ItemAction::Trash`]. Production injects
    /// [`quickthorn_platform::trash::OsTrash`]; tests inject
    /// [`quickthorn_platform::trash::FakeTrash`].
    pub trash: &'a dyn Trash,
    /// Exact durable backup ownership for this item, when the engine has a journal.
    pub overwrite_backup: Option<OverwriteBackupContext<'a>>,
}

/// Durable checkpoints around one overwrite backup mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupCheckpoint {
    Owned,
    Stashed,
    Published,
}

/// Exact ownership and journal callback for one possible item overwrite.
#[derive(Clone)]
pub struct OverwriteBackupContext<'a> {
    pub ownership: BackupOwnership,
    pub checkpoint: &'a dyn Fn(BackupCheckpoint, &BackupOwnership) -> Result<(), VfsError>,
}

/// Which copy path the engine took for one file item (F75 observation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyPathKind {
    /// Provider fast-copy completed.
    Fast,
    /// Generic streaming loop without attempting fast-copy.
    Generic,
    /// Fast-copy attempted, typed fallback, then generic once.
    FallbackAfterFast,
}

/// Do one item's work.
pub fn execute(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    flatten_execute(execute_item_with_split_stream(
        item, ctx, false, &mut None, None,
    ))
}

fn flatten_execute(outcome: Executed) -> Executed {
    match outcome {
        Executed::ConflictFailed(error)
        | Executed::RetryableFailed { error, .. }
        | Executed::FailedWithKind { error, .. } => Executed::Failed(error),
        Executed::ScanFailed(errors) | Executed::RetryableScanFailed(errors) => {
            Executed::Failed(errors[0].error.clone())
        }
        outcome => outcome,
    }
}

/// [`execute`], told whether the item was in flight when its job was
/// recovered — started, and never recorded finished, before the process died.
/// Only the engine knows that, from the journal, and copy, split-part,
/// split-manifest, and combine items use it: their destination may already
/// hold their own publication (see [`recognise_own_publication`]).
#[cfg(test)]
pub(crate) fn execute_item(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    recovered_in_flight: bool,
) -> Executed {
    execute_item_with_split_stream(item, ctx, recovered_in_flight, &mut None, None)
}

type VerificationCheckpoint<'a> =
    dyn Fn(&VPath, u64, [u8; 32], Option<MutationProof>) -> Result<(), VfsError> + 'a;

#[derive(Clone, Copy)]
pub(crate) struct VerificationHooks<'a> {
    pub(crate) progress: &'a dyn Fn(Option<crate::VerificationProgress>),
    pub(crate) checkpoint: &'a VerificationCheckpoint<'a>,
    pub(crate) move_source: bool,
    pub(crate) retry_target: Option<&'a VPath>,
    pub(crate) start_alternative: &'a dyn Fn(&VPath) -> Result<(), VfsError>,
}

type VerificationSink<'a> = Option<VerificationHooks<'a>>;

/// Execute one item with an ephemeral worker-local streaming reader for
/// sequential [`ItemAction::SplitPart`] / [`ItemAction::SplitManifest`] items.
pub(crate) fn execute_item_with_split_stream(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    recovered_in_flight: bool,
    split_stream: &mut Option<crate::split_combine::SplitReadStream>,
    verify: VerificationSink<'_>,
) -> Executed {
    let outcome = execute_item_inner(item, ctx, recovered_in_flight, split_stream, verify);
    capture_incoming(outcome, item, ctx.provider)
}

fn execute_item_inner(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    recovered_in_flight: bool,
    split_stream: &mut Option<crate::split_combine::SplitReadStream>,
    verify: VerificationSink<'_>,
) -> Executed {
    if ctx.control.interrupted() {
        return Executed::Interrupted;
    }
    if item.has_named_target() {
        match ctx.provider.project_os_path(item.target()) {
            Ok(_) | Err(VfsError::Unsupported { .. }) => {}
            Err(error) => {
                return Executed::RetryableFailed {
                    error,
                    proof: crate::RetryProof::BeforeMutation,
                }
            }
        }
    }
    if recovered_in_flight {
        if matches!(item.action(), ItemAction::CreateLink { .. }) {
            // Started is durable before publish. Without a Finished guard,
            // an occupant might also be someone else's new entry. Do not
            // claim it for Undo or repeat the link at another name.
            match ctx.provider.metadata_no_follow(item.target()) {
                Err(VfsError::NotFound { .. }) => {}
                Err(error) => return Executed::Failed(error),
                Ok(_) => return Executed::Failed(VfsError::InvalidInput {
                    message: format!("Link creation was interrupted. Check {} before retrying. Quickthorn cannot verify who created it.", item.target().display()),
                }),
            }
        }
        if let Some(done) = already_removed(item, ctx).or_else(|| already_moved(item, ctx)) {
            return done;
        }
    }
    if item.action() != ItemAction::MoveEntry {
        if let Some(kind) = item.expected_source_kind() {
            let source = item.source().unwrap_or_else(|| item.target());
            if let Err(error) = check_move_leaf(ctx.provider, source, kind) {
                return move_before_mutation_failure(error);
            }
        }
    }
    match item.action() {
        ItemAction::CreateDir => execute_create_dir(item, ctx),
        ItemAction::EnsureDir => execute_ensure_dir(item, ctx),
        ItemAction::CopyFile => {
            execute_copy(item, ctx, recovered_in_flight && verify.is_none(), verify)
        }
        ItemAction::MoveEntry => execute_move(item, ctx, verify),
        ItemAction::Remove | ItemAction::RemoveEmptySourceDir => {
            settle_removal(item, remove_entry(item, ctx.provider))
        }
        ItemAction::Trash => execute_trash(item, ctx),
        ItemAction::TrashRestore => execute_trash_restore(item, ctx),
        ItemAction::TrashPurge => execute_trash_purge(item, ctx),
        ItemAction::CreateLink { kind, relative } => {
            execute_link(item, ctx, kind, relative, verify)
        }
        ItemAction::CreateFile => execute_create_file(item, ctx),
        ItemAction::PublishLocalFile => crate::publish_local::execute(item, ctx),
        // A lone PackMember packs and publishes once. `run_plan` / the engine
        // batch consecutive members targeting the same archive so the dest is
        // published only after every member has been staged in memory.
        ItemAction::PackMember => {
            execute_pack_members(std::slice::from_ref(item), ctx, None, false)
        }
        ItemAction::SkipEncryptedArchive => Executed::SkippedEncrypted,
        ItemAction::TestArchive => {
            match crate::archive_test::verify(
                0,
                item.target(),
                ctx,
                Default::default(),
                None,
                &|_| false,
            ) {
                Ok(Some(report)) => report.outcome(item.target()),
                Ok(None) => Executed::Interrupted,
                Err(error) => Executed::Failed(error),
            }
        }
        ItemAction::SetAttributes => execute_set_attributes(item, ctx),
        ItemAction::SplitPart => {
            crate::split_combine::execute_split_part(item, ctx, recovered_in_flight, split_stream)
        }
        ItemAction::SplitManifest => crate::split_combine::execute_split_manifest(
            item,
            ctx,
            recovered_in_flight,
            split_stream,
        ),
        ItemAction::CombineFiles => {
            crate::split_combine::execute_combine_files(item, ctx, recovered_in_flight)
        }
    }
}

/// Apply one tri-state attribute patch via [`VfsProvider::set_attributes`].
fn execute_set_attributes(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    let Some(attributes) = item.attributes() else {
        return Executed::RetryableFailed {
            error: VfsError::InvalidInput {
                message: format!(
                    "attribute change item for {} has no attribute patch",
                    item.target().display()
                ),
            },
            proof: crate::RetryProof::BeforeMutation,
        };
    };
    match ctx.provider.set_attributes(item.target(), &attributes) {
        Ok(()) => Executed::Done {
            bytes: 0,
            mutations: vec![ItemMutation::Irreversible {
                reason: ATTRIBUTES_UNDO_UNAVAILABLE_REASON.to_owned(),
            }],
        },
        // LocalProvider commits timestamps, Windows flags and POSIX mode
        // in separate OS calls. A permission refusal on one group alone
        // cannot follow an earlier successful write in this patch.
        Err(err @ VfsError::AccessDenied { .. })
            if ctx.provider.is_local_at(item.target())
                && [
                    attributes.requests_times(),
                    attributes.requests_windows_attrs(),
                    attributes.requests_posix_mode(),
                ]
                .into_iter()
                .filter(|v| *v)
                .count()
                    == 1 =>
        {
            Executed::RetryableFailed {
                error: err,
                proof: crate::RetryProof::BeforeMutation,
            }
        }
        // A runtime error during a multi-call patch may follow a write.
        // Only validation or routing failures can rule that out here.
        Err(
            err @ (VfsError::Unsupported { .. }
            | VfsError::InvalidInput { .. }
            | VfsError::NoMount { .. }),
        ) => Executed::RetryableFailed {
            error: err,
            proof: crate::RetryProof::BeforeMutation,
        },
        Err(err) => Executed::FailedWithMutations {
            error: err,
            mutations: vec![ItemMutation::Irreversible {
                reason: ATTRIBUTES_UNDO_UNAVAILABLE_REASON.to_owned(),
            }],
        },
    }
}

/// F25: a remove or trash that was in flight when its job was recovered may
/// already have happened. Its target being gone then means done, not a
/// `NotFound` failure. `None` for every other case, which runs normally.
pub(crate) fn already_removed(item: &PlanItem, ctx: &ItemContext<'_>) -> Option<Executed> {
    if !matches!(
        item.action(),
        ItemAction::Remove | ItemAction::RemoveEmptySourceDir | ItemAction::Trash
    ) {
        return None;
    }
    match ctx.provider.metadata(item.target()) {
        Err(VfsError::NotFound { .. }) => Some(Executed::Done {
            bytes: item.bytes(),
            mutations: vec![ItemMutation::Irreversible {
                reason: format!(
                    "{} was already removed before the job was interrupted;                      if it went to the OS trash, recover it from there",
                    item.target().display()
                ),
            }],
        }),
        _ => None,
    }
}

/// Recognise a move that finished just before the process was killed: the
/// source is gone and its target holds an entry of the planned size (F24).
/// Run again, the policy would treat Quickthorn's own result as a collision.
///
/// Undo is unavailable, as for a recognised copy: the entry is almost
/// certainly the moved one, but nothing recorded proves it.
fn already_moved(item: &PlanItem, ctx: &ItemContext<'_>) -> Option<Executed> {
    let source = item.source()?;
    if item.action() != ItemAction::MoveEntry
        || !matches!(
            ctx.provider.metadata(source),
            Err(VfsError::NotFound { .. })
        )
    {
        return None;
    }
    let moved = ctx.provider.metadata(item.target()).ok()?;
    let fits = match moved.file_type {
        // A folder has no size to go by: one that was there all along is not
        // the moved one.
        FileType::Dir => item.collision().is_none(),
        FileType::File => !item.is_directory_step() && moved.size == item.bytes(),
        FileType::Symlink { .. } => !item.is_directory_step(),
    };
    if !fits {
        return None;
    }
    Some(Executed::Done {
        bytes: item.bytes(),
        mutations: vec![ItemMutation::Irreversible {
            reason: format!(
                "{} was already moved before the job was interrupted; undo leaves it in place",
                item.target().display()
            ),
        }],
    })
}

/// Pack every member into one archive and publish atomically at the shared target.
///
/// Collision policy is checked once against the destination before any encode.
/// Source bytes are read into memory first; the destination write happens only
/// after the full archive blob is ready — cancel/fail before that leaves the
/// dest absent or with its pre-job bytes (provider staging abandon).
pub(crate) fn execute_pack_members(
    items: &[PlanItem],
    ctx: &ItemContext<'_>,
    encryption: Option<quickthorn_vfs::PackEncryption<'_>>,
    no_compression: bool,
) -> Executed {
    let outcome = execute_pack_members_inner(items, ctx, encryption, no_compression);
    match items.first() {
        Some(item) => capture_incoming(outcome, item, ctx.provider),
        None => outcome,
    }
}

fn execute_pack_members_inner(
    items: &[PlanItem],
    ctx: &ItemContext<'_>,
    encryption: Option<quickthorn_vfs::PackEncryption<'_>>,
    no_compression: bool,
) -> Executed {
    if items.is_empty() {
        return Executed::Failed(VfsError::InvalidInput {
            message: "pack batch has no members".to_owned(),
        });
    }
    // Cancel/pause wins before collision or encode so a stopped job never
    // touches the destination — including when the dest already exists.
    if ctx.control.interrupted() {
        return Executed::Interrupted;
    }
    let mut target = items[0].target().clone();
    let mut overwrite = false;
    for item in items {
        if item.action() != ItemAction::PackMember {
            return Executed::Failed(VfsError::InvalidInput {
                message: "pack batch contains a non-PackMember item".to_owned(),
            });
        }
        if item.target() != &target {
            return Executed::Failed(VfsError::InvalidInput {
                message: "pack batch members must share one destination".to_owned(),
            });
        }
    }

    if let Some(found) = occupant(ctx.provider, &target) {
        match resolve(ctx, &target, found, None) {
            Resolution::Proceed => overwrite = true,
            Resolution::Skip => return Executed::Skipped,
            Resolution::Park(found) => return Executed::Parked(found),
            Resolution::Refuse => {
                return Executed::ConflictFailed(VfsError::AlreadyExists {
                    path: target.display(),
                });
            }
            Resolution::Beside(alternative) => target = alternative,
        }
    }

    let file_name = target
        .segments()
        .last()
        .map(quickthorn_vfs::VfsName::display)
        .unwrap_or_default();
    let Some(kind) = pack_kind_from_name(&file_name) else {
        return Executed::Failed(VfsError::InvalidInput {
            message: format!(
                "destination {} has an unsupported pack extension",
                target.display()
            ),
        });
    };

    if let Some(encryption) = encryption {
        if let Err(error) = quickthorn_vfs::validate_pack_encryption(kind, encryption.encrypt_names)
        {
            return Executed::Failed(error);
        }
    }
    let mut sources: Vec<&VPath> = Vec::with_capacity(items.len());
    for item in items {
        let Some(source) = item.source() else {
            return Executed::Failed(VfsError::InvalidInput {
                message: format!("pack member for {} has no source", target.display()),
            });
        };
        sources.push(source);
    }
    let names = member_names_for_sources(&sources);
    let inputs: Vec<PackInput<'_>> = sources
        .iter()
        .zip(names.iter())
        .map(|(source, name)| PackInput {
            member_name: name.as_str(),
            source,
        })
        .collect();

    let interrupt = || ctx.control.interrupted();
    let stashed = if overwrite {
        match stash_overwrite_backup(ctx, &target) {
            Ok(stashed) => stashed,
            Err(err) => return Executed::Failed(err),
        }
    } else {
        false
    };
    match pack_and_publish_with_options(
        ctx.provider,
        &inputs,
        &target,
        kind,
        &interrupt,
        ctx.progress,
        quickthorn_vfs::PackOptions {
            encryption,
            no_compression,
            write: WriteOptions {
                staging_tag: ctx.staging_tag.clone(),
                // The archive's proof becomes its undo fact (`published_mutation`).
                require_proof: true,
                // An occupant that arrives after encoding began is refused.
                no_replace: !overwrite,
                direct_new_file: false,
            },
        },
    ) {
        Ok(publication) => {
            if let Err(err) = record_backup_published(ctx, stashed) {
                return rollback_published_overwrite(
                    ctx,
                    &target,
                    stashed,
                    publication.proof.as_ref(),
                    err,
                );
            }
            Executed::Done {
                bytes: publication.source_bytes,
                mutations: published_mutation(ctx, &target, overwrite, publication.proof),
            }
        }
        Err(err @ VfsError::AlreadyExists { .. })
            if ctx.policy == ConflictPolicy::Ask && !stashed =>
        {
            match occupant(ctx.provider, &target) {
                Some(found) => Executed::Parked(found),
                None => Executed::Failed(err),
            }
        }
        Err(err) if is_interrupt(&err) => restore_after_failed_publish(ctx, &target, stashed, None),
        Err(err) => {
            // This concrete helper only returns Err before its single atomic
            // staged publication succeeds; it has no post-publication work.
            let proof = if target == *items[0].target()
                && ctx
                    .provider
                    .capabilities_at(&target)
                    .is_ok_and(|caps| caps.atomic_publish)
            {
                crate::RetryProof::AtomicStagingAbandoned
            } else {
                crate::RetryProof::Unknown
            };
            failed_publish_with_proof(ctx, &target, stashed, err, proof)
        }
    }
}

/// Consecutive [`ItemAction::PackMember`] items sharing `items[start]`'s target.
pub(crate) fn pack_batch_end(items: &[PlanItem], start: usize) -> usize {
    let Some(first) = items.get(start) else {
        return start;
    };
    if first.action() != ItemAction::PackMember {
        return start.saturating_add(1).min(items.len());
    }
    let target = first.target();
    let mut end = start.saturating_add(1);
    while end < items.len()
        && items[end].action() == ItemAction::PackMember
        && items[end].target() == target
    {
        end += 1;
    }
    end
}

fn execute_link(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    kind: quickthorn_vfs::LinkKind,
    relative: bool,
    hooks: VerificationSink<'_>,
) -> Executed {
    let Some(source) = item.source() else {
        return Executed::Failed(VfsError::InvalidInput {
            message: "Missing link target".into(),
        });
    };
    let mut link = item.target().clone();
    if ctx.provider.different_link_volumes(&link, source) {
        if kind == quickthorn_vfs::LinkKind::Hardlink {
            return Executed::Failed(VfsError::CrossDevice {
                from: source.display(),
                to: link.display(),
            });
        }
        if relative && cfg!(windows) {
            return Executed::Failed(VfsError::InvalidInput {
                message: "A relative link cannot cross drives. Choose an absolute symbolic link."
                    .into(),
            });
        }
    }
    if let Some(found) = occupant(ctx.provider, &link) {
        match resolve(ctx, &link, found, None) {
            Resolution::Skip => return Executed::Skipped,
            Resolution::Park(found) => return Executed::Parked(found),
            Resolution::Beside(path) => {
                if let Some(hooks) = hooks {
                    if let Err(e) = (hooks.start_alternative)(&path) {
                        return Executed::Failed(e);
                    }
                }
                link = path;
            }
            Resolution::Proceed | Resolution::Refuse => {
                return Executed::ConflictFailed(VfsError::AlreadyExists {
                    path: link.display(),
                })
            }
        }
    }
    let text = if relative {
        match quickthorn_vfs::relative_link_text(&link, source) {
            Ok(value) => Some(
                if cfg!(windows) && ctx.provider.project_os_path(&link).is_ok() {
                    value.replace('/', "\\")
                } else {
                    value
                },
            ),
            Err(e) => return Executed::Failed(e),
        }
    } else {
        None
    };
    let staging_tag = match ctx
        .staging_tag
        .clone()
        .map(Ok)
        .unwrap_or_else(|| StagingTag::new("link"))
    {
        Ok(tag) => tag,
        Err(e) => return Executed::Failed(e),
    };
    let target = quickthorn_vfs::LinkTarget {
        path: source.clone(),
        relative: text,
        staging_tag,
    };
    match ctx.provider.create_link(&link, kind, &target) {
        Ok(created) => {
            let mutation = ItemMutation::LinkCreated {
                target: link,
                kind,
                created,
            };
            Executed::Done {
                bytes: 0,
                mutations: vec![mutation],
            }
        }
        Err(e) => Executed::Failed(e),
    }
}

/// Publish an empty regular file at the item target through [`VfsProvider::write`].
///
/// Collision handling mirrors [`execute_create_dir`]: Fail refuses without
/// replacing; Overwrite may replace a *file* but never a directory; Skip /
/// Ask / Rename follow the shared policy table. Desktop create-file submits
/// with Fail; the other arms keep the runner exhaustive.
fn execute_create_file(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    let mut target = item.target().clone();
    let mut overwrite = false;

    if let Some(found) = occupant(ctx.provider, &target) {
        let occupied_by_directory = matches!(found.existing, FileType::Dir);
        match resolve(ctx, &target, found, None) {
            Resolution::Skip => return Executed::Skipped,
            Resolution::Park(found) => return Executed::Parked(found),
            Resolution::Refuse => {
                return Executed::ConflictFailed(VfsError::AlreadyExists {
                    path: target.display(),
                });
            }
            Resolution::Beside(alternative) => target = alternative,
            Resolution::Proceed => {
                // Same position as mkdir: Overwrite may replace a file, never
                // a directory's contents. `write` already refuses directories
                // at open; fail loudly here so the policy decision is visible
                // before a VFS call.
                if occupied_by_directory {
                    return Executed::RetryableFailed {
                        error: VfsError::AlreadyExists {
                            path: target.display(),
                        },
                        proof: crate::RetryProof::BeforeMutation,
                    };
                }
                overwrite = true;
                // An existing file is replaced by a successful empty publish
                // below — that is what Overwrite asked for.
            }
        }
    }

    let stashed = if overwrite {
        match stash_overwrite_backup(ctx, &target) {
            Ok(stashed) => stashed,
            Err(err) => return Executed::Failed(err),
        }
    } else {
        false
    };
    match publish_empty_file(ctx, &target, !overwrite) {
        Ok(proof) => {
            if let Err(err) = record_backup_published(ctx, stashed) {
                return Executed::Failed(err);
            }
            Executed::Done {
                bytes: 0,
                mutations: published_mutation(ctx, &target, overwrite, proof),
            }
        }
        Err(err @ VfsError::AlreadyExists { .. }) if ctx.policy == ConflictPolicy::Ask => {
            match occupant(ctx.provider, &target) {
                Some(found) => Executed::Parked(found),
                None => Executed::Failed(err),
            }
        }
        Err(error) => {
            if !overwrite
                && target == *item.target()
                && ctx
                    .provider
                    .capabilities_at(&target)
                    .is_ok_and(|caps| caps.atomic_publish)
            {
                Executed::RetryableFailed {
                    error,
                    proof: crate::RetryProof::AtomicStagingAbandoned,
                }
            } else {
                Executed::Failed(error)
            }
        }
    }
}

/// Open a VFS write, write nothing, and finish — the atomic empty-file publish.
fn publish_empty_file(
    ctx: &ItemContext<'_>,
    target: &VPath,
    no_replace: bool,
) -> Result<Option<MutationProof>, VfsError> {
    let writer = ctx.provider.write(
        target,
        WriteOptions {
            staging_tag: ctx.staging_tag.clone(),
            // The empty file's proof becomes its undo fact.
            require_proof: !ctx.fast_write,
            // Only an Overwrite answer grants replacement; an entry that
            // arrives after the look is refused.
            no_replace,
            direct_new_file: ctx.fast_write && no_replace,
        },
    )?;
    writer
        .finish_with_proof()
        .map(|publication| publication.proof)
}

/// Resolve trash via the OS trash port when the provider can map to a local
/// path. When [`VfsProvider::to_os_path`] is Unsupported (archives, FakeVfs,
/// other non-local providers), fall back to permanent [`VfsProvider::delete`]
/// so trash-in-archive still removes the member (archive-provider / Phase 4).
///
/// Platform trash refusal after a successful OS-path resolve still fails the
/// item without calling delete (ADR-0025).
fn execute_trash(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    let os_path = match ctx.provider.to_os_path(item.target()) {
        Ok(path) => path,
        Err(VfsError::Unsupported { .. }) => {
            let mode = match ctx.provider.metadata(item.target()) {
                Ok(meta) if meta.file_type == FileType::Dir => DeleteMode::Recursive,
                _ => DeleteMode::Single,
            };
            return match ctx.provider.delete(item.target(), mode) {
                Ok(()) => Executed::Done {
                    bytes: item.bytes(),
                    mutations: vec![ItemMutation::Irreversible {
                        reason: format!(
                            "{} was permanently removed because this provider has no restorable trash path",
                            item.target().display()
                        ),
                    }],
                },
                Err(err) => Executed::Failed(err),
            };
        }
        Err(error) => {
            return Executed::RetryableFailed {
                error,
                proof: crate::RetryProof::BeforeMutation,
            }
        }
    };

    trash_executed(item, ctx.trash.move_to_trash(&os_path))
}

/// Several [`ItemAction::Trash`] items through ONE
/// [`Trash::move_many_to_trash`] call — the OS trash's per-call cost dominated
/// large trash jobs. One outcome per item, in order. Items whose provider has
/// no OS path take [`execute_trash`]'s own permanent-delete fallback one by
/// one, exactly as a lone item would.
pub(crate) fn execute_trash_group(items: &[PlanItem], ctx: &ItemContext<'_>) -> Vec<Executed> {
    if ctx.control.interrupted() {
        return items.iter().map(|_| Executed::Interrupted).collect();
    }
    let mut outcomes: Vec<Option<Executed>> = Vec::with_capacity(items.len());
    let mut grouped = Vec::new();
    for (position, item) in items.iter().enumerate() {
        match ctx.provider.to_os_path(item.target()) {
            Ok(path) => {
                grouped.push((position, path));
                outcomes.push(None);
            }
            Err(VfsError::Unsupported { .. }) => outcomes.push(Some(execute_trash(item, ctx))),
            Err(error) => outcomes.push(Some(Executed::RetryableFailed {
                error,
                proof: crate::RetryProof::BeforeMutation,
            })),
        }
    }
    let paths: Vec<_> = grouped.iter().map(|(_, path)| Clone::clone(path)).collect();
    let mut results = ctx.trash.move_many_to_trash(&paths).into_iter();
    for (position, path) in &grouped {
        let result = results.next().unwrap_or_else(|| {
            Err(TrashError::Io {
                path: path.display().to_string(),
                reason: "the trash returned no outcome for this path".to_owned(),
            })
        });
        outcomes[*position] = Some(trash_executed(&items[*position], result));
    }
    outcomes
        .into_iter()
        .map(|outcome| outcome.unwrap_or(Executed::Interrupted))
        .collect()
}

/// One trash port answer as the item's outcome.
fn trash_executed(item: &PlanItem, result: Result<TrashMoveOutcome, TrashError>) -> Executed {
    match result {
        Ok(TrashMoveOutcome::Restorable(receipt)) => Executed::Done {
            bytes: item.bytes(),
            mutations: vec![ItemMutation::Trashed {
                original: item.target().clone(),
                receipt,
            }],
        },
        Ok(TrashMoveOutcome::MovedWithoutReceipt { reason }) => Executed::Done {
            bytes: item.bytes(),
            mutations: vec![ItemMutation::Irreversible { reason }],
        },
        Err(err) => Executed::Failed(VfsError::Other {
            message: match err {
                TrashError::Unsupported { .. } => {
                    format!("{err}; use Shift+Delete for permanent delete if trash is unavailable")
                }
                _ => err.to_string(),
            },
        }),
    }
}

fn trash_restore_done(outcome: TrashRestoreOutcome) -> Executed {
    let mut mutations = vec![ItemMutation::Irreversible {
        reason: TRASH_RESTORE_UNDO_BARRIER_REASON.to_owned(),
    }];
    if !outcome.recreated_parents.is_empty() {
        mutations.push(ItemMutation::RecreatedParents {
            parents: outcome
                .recreated_parents
                .into_iter()
                .map(|parent| parent.display().to_string())
                .collect(),
        });
    }
    Executed::Done {
        bytes: 0,
        mutations,
    }
}

fn trash_restore_error_executed(err: TrashRestoreError) -> Executed {
    use crate::TrashItemFailureKind as Kind;
    let kind = match &err {
        TrashRestoreError::MissingOrSpent { .. } => Some(Kind::MissingOrSpent),
        TrashRestoreError::CrossVolume { .. } => Some(Kind::CrossVolume),
        TrashRestoreError::OriginalVolumeUnavailable { .. } => {
            Some(Kind::OriginalVolumeUnavailable)
        }
        TrashRestoreError::Refused { .. }
        | TrashRestoreError::Unsupported { .. }
        | TrashRestoreError::UnsupportedReceipt { .. }
        | TrashRestoreError::Ambiguous { .. } => Some(Kind::Refused),
        TrashRestoreError::Collision { .. } | TrashRestoreError::Io { .. } => None,
    };
    let vfs_error = VfsError::Other {
        message: err.to_string(),
    };
    match kind {
        Some(kind) => Executed::FailedWithKind {
            error: vfs_error,
            kind,
        },
        None => Executed::Failed(vfs_error),
    }
}

fn split_name_stem_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

fn is_safe_restore_basename(name: &str) -> bool {
    !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\', '\0'])
}

fn validate_restore_candidate_name(
    provider: &dyn VfsProvider,
    parent_vpath: &VPath,
    candidate: &str,
) -> Result<(), VfsError> {
    if !is_safe_restore_basename(candidate) {
        return Err(VfsError::InvalidInput {
            message: "item name cannot be used as a single destination filename".to_owned(),
        });
    }
    let mut probe = parent_vpath.clone();
    probe.push(candidate.into());
    match provider.project_os_path(&probe) {
        Ok(_) | Err(VfsError::Unsupported { .. }) => Ok(()),
        Err(error) => Err(VfsError::InvalidInput {
            message: format!(
                "generated rename candidate is not a valid filename for this provider: {error}"
            ),
        }),
    }
}

fn execute_trash_restore(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    if ctx.control.interrupted() {
        return Executed::Interrupted;
    }
    if matches!(
        ctx.policy,
        ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder
    ) {
        return Executed::ConflictFailed(VfsError::InvalidInput {
            message: "Restoring from Trash never overwrites an existing entry".to_owned(),
        });
    }
    let Some(payload) = item.trash_restore_payload() else {
        return Executed::Failed(VfsError::InvalidInput {
            message: "trash-restore item is missing its trash reference payload".to_owned(),
        });
    };

    let (target, parent_os_dir) = match &payload.destination_dir {
        Some(folder) => match ctx.provider.to_os_path(folder) {
            Ok(dir) => {
                let file_name = payload
                    .file_name
                    .as_ref()
                    .map(|name| name.as_os_str().to_os_string());
                (
                    TrashRestoreTarget::folder(dir.clone(), file_name),
                    Some(dir),
                )
            }
            Err(error) => {
                return Executed::RetryableFailed {
                    error,
                    proof: crate::RetryProof::BeforeMutation,
                };
            }
        },
        None => match &payload.file_name {
            Some(name) => {
                let Some(orig) = payload.item.proof.original_path() else {
                    return trash_restore_error_executed(
                        TrashRestoreError::OriginalVolumeUnavailable {
                            path: payload.item.proof.display_name(),
                            reason: "item has no recorded original path".to_owned(),
                        },
                    );
                };
                let Some(parent) = orig.parent().filter(|p| !p.as_os_str().is_empty()) else {
                    return trash_restore_error_executed(
                        TrashRestoreError::OriginalVolumeUnavailable {
                            path: orig.display().to_string(),
                            reason: "item original path has no parent folder".to_owned(),
                        },
                    );
                };
                (
                    TrashRestoreTarget::folder(parent, Some(name.as_os_str().to_os_string())),
                    Some(parent.into()),
                )
            }
            None => (
                TrashRestoreTarget::OriginalPath,
                payload.item.proof.original_path().and_then(|orig| {
                    orig.parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .map(Into::into)
                }),
            ),
        },
    };

    match ctx.trash.restore_item(&payload.item, &target) {
        Ok(outcome) => trash_restore_done(outcome),
        Err(TrashRestoreError::Collision { path }) => match ctx.policy {
            ConflictPolicy::Skip => Executed::Skipped,
            ConflictPolicy::Fail => Executed::ConflictFailed(VfsError::AlreadyExists { path }),
            ConflictPolicy::Ask => {
                let collision = occupant(ctx.provider, item.target()).unwrap_or(Collision {
                    existing: FileType::File,
                    size: 0,
                    observed: None,
                    incoming: None,
                });
                Executed::Parked(collision)
            }
            ConflictPolicy::Rename => {
                let Some(parent_dir) = parent_os_dir else {
                    return Executed::ConflictFailed(VfsError::AlreadyExists { path });
                };
                let parent_vpath = payload
                    .destination_dir
                    .clone()
                    .or_else(|| ctx.provider.native_path_to_relative(&parent_dir).ok())
                    .or_else(|| VPath::from_os_path(&parent_dir).ok())
                    .unwrap_or_else(|| {
                        let segs = item.target().segments();
                        VPath::from_segments(segs[..segs.len().saturating_sub(1)].to_vec())
                    });
                let base_name = payload
                    .file_name
                    .as_ref()
                    .map(|name| name.display())
                    .unwrap_or_else(|| payload.item.proof.display_name());
                if let Err(err) =
                    validate_restore_candidate_name(ctx.provider, &parent_vpath, &base_name)
                {
                    return Executed::ConflictFailed(err);
                }
                let (stem, extension) = split_name_stem_ext(&base_name);
                for n in 2..=MAX_RENAME_ATTEMPTS {
                    if ctx.control.interrupted() {
                        return Executed::Interrupted;
                    }
                    let candidate = format!("{stem} ({n}){extension}");
                    if let Err(err) =
                        validate_restore_candidate_name(ctx.provider, &parent_vpath, &candidate)
                    {
                        return Executed::ConflictFailed(err);
                    }
                    let candidate_target =
                        TrashRestoreTarget::folder(parent_dir.clone(), Some(candidate.into()));
                    match ctx.trash.restore_item(&payload.item, &candidate_target) {
                        Ok(outcome) => return trash_restore_done(outcome),
                        Err(TrashRestoreError::Collision { .. }) => continue,
                        Err(other) => return trash_restore_error_executed(other),
                    }
                }
                Executed::ConflictFailed(VfsError::AlreadyExists { path })
            }
            ConflictPolicy::Overwrite | ConflictPolicy::OverwriteOlder => {
                Executed::ConflictFailed(VfsError::InvalidInput {
                    message: "Restoring from Trash never overwrites an existing entry".to_owned(),
                })
            }
        },
        Err(other) => trash_restore_error_executed(other),
    }
}

fn trash_purge_executed(result: Result<(), TrashPurgeError>) -> Executed {
    match result {
        Ok(()) => Executed::Done {
            bytes: 0,
            mutations: vec![ItemMutation::Irreversible {
                reason: TRASH_PURGE_UNDO_BARRIER_REASON.to_owned(),
            }],
        },
        Err(err) => {
            use crate::TrashItemFailureKind as Kind;
            let kind = match &err {
                TrashPurgeError::MissingOrSpent { .. } => Some(Kind::MissingOrSpent),
                TrashPurgeError::Refused { .. } | TrashPurgeError::Unsupported { .. } => {
                    Some(Kind::Refused)
                }
                TrashPurgeError::Io { .. } => None,
            };
            let vfs_error = VfsError::Other {
                message: err.to_string(),
            };
            match kind {
                Some(kind) => Executed::FailedWithKind {
                    error: vfs_error,
                    kind,
                },
                None => Executed::Failed(vfs_error),
            }
        }
    }
}

fn execute_trash_purge(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    if ctx.control.interrupted() {
        return Executed::Interrupted;
    }
    let Some(payload) = item.trash_purge_payload() else {
        return Executed::Failed(VfsError::InvalidInput {
            message: "trash-purge item is missing its trash reference payload".to_owned(),
        });
    };
    trash_purge_executed(ctx.trash.purge_item(&payload.item))
}

/// Permanently remove several [`ItemAction::TrashPurge`] items through ONE
/// [`Trash::purge_many_items`] call, returning one outcome per item in order.
pub(crate) fn execute_trash_purge_group(
    items: &[PlanItem],
    ctx: &ItemContext<'_>,
) -> Vec<Executed> {
    if ctx.control.interrupted() {
        return items.iter().map(|_| Executed::Interrupted).collect();
    }
    let mut outcomes: Vec<Option<Executed>> = Vec::with_capacity(items.len());
    let mut grouped = Vec::with_capacity(items.len());
    for (position, item) in items.iter().enumerate() {
        match item.trash_purge_payload() {
            Some(payload) => {
                grouped.push((position, &payload.item));
                outcomes.push(None);
            }
            None => outcomes.push(Some(Executed::Failed(VfsError::InvalidInput {
                message: "trash-purge item is missing its trash reference payload".to_owned(),
            }))),
        }
    }
    if !grouped.is_empty() {
        let refs: Vec<_> = grouped.iter().map(|(_, r)| (*r).clone()).collect();
        let control = &ctx.control;
        let mut results = ctx
            .trash
            .purge_many_items(&refs, &|| control.interrupted())
            .into_iter();
        for (position, _item_ref) in grouped {
            outcomes[position] = Some(match results.next().flatten() {
                Some(res) => trash_purge_executed(res),
                None => Executed::Interrupted,
            });
        }
    }
    outcomes
        .into_iter()
        .map(|outcome| outcome.unwrap_or(Executed::Interrupted))
        .collect()
}

/// What is at `path` right now, looked at again rather than remembered.
pub(crate) fn occupant(provider: &dyn VfsProvider, path: &VPath) -> Option<Collision> {
    let meta = provider.metadata(path).ok()?;
    Some(Collision {
        existing: meta.file_type,
        size: meta.size,
        observed: Some(Box::new(collision_facts(&meta))),
        incoming: None,
    })
}

/// Same fresh occupant test as the check-first copy. Failure is uncertain,
/// never permission for the non-mutating batch shortcut.
pub(crate) fn confirmed_collision(provider: &dyn VfsProvider, path: &VPath) -> bool {
    occupant(provider, path).is_some()
}

fn collision_facts(meta: &quickthorn_vfs::Metadata) -> quickthorn_api::CollisionFacts {
    use quickthorn_api::FileInformationKind as Kind;
    quickthorn_api::CollisionFacts {
        kind: match meta.file_type {
            FileType::File => Kind::File,
            FileType::Dir => Kind::Directory,
            FileType::Symlink { .. } => Kind::Symlink,
        },
        size: matches!(meta.file_type, FileType::File).then_some(meta.size),
        modified: meta.mtime,
    }
}

// This runs on the worker, before settlement takes the jobs lock. Never
// rediscover these facts from a query or after recovering a parked question.
fn capture_incoming(
    mut outcome: Executed,
    item: &PlanItem,
    provider: &dyn VfsProvider,
) -> Executed {
    let Executed::Parked(collision) = &mut outcome else {
        return outcome;
    };
    use quickthorn_api::FileInformationKind as Kind;
    collision.incoming = match item.action() {
        ItemAction::CopyFile | ItemAction::MoveEntry => item
            .source()
            .and_then(|source| provider.metadata(source).ok())
            .map(|meta| collision_facts(&meta)),
        ItemAction::CreateDir | ItemAction::EnsureDir => Some(quickthorn_api::CollisionFacts {
            kind: Kind::Directory,
            size: None,
            modified: None,
        }),
        ItemAction::CreateLink { .. }
        | ItemAction::CreateFile
        | ItemAction::PublishLocalFile
        | ItemAction::PackMember
        | ItemAction::SplitPart
        | ItemAction::SplitManifest
        | ItemAction::CombineFiles => Some(quickthorn_api::CollisionFacts {
            kind: Kind::File,
            size: match item.action() {
                ItemAction::CreateFile => Some(0),
                ItemAction::SplitPart | ItemAction::PublishLocalFile => Some(item.bytes()),
                _ => None,
            },
            modified: None,
        }),
        ItemAction::Remove
        | ItemAction::RemoveEmptySourceDir
        | ItemAction::Trash
        | ItemAction::TrashRestore
        | ItemAction::TrashPurge
        | ItemAction::TestArchive
        | ItemAction::SkipEncryptedArchive
        | ItemAction::SetAttributes => None,
    }
    .map(Box::new);
    outcome
}

/// How a collision resolves under the job's policy.
pub(crate) enum Resolution {
    /// Go ahead, replacing whatever is there.
    Proceed,
    /// Leave it alone.
    Skip,
    /// Go ahead at this different target instead.
    Beside(VPath),
    /// Stop and ask.
    Park(Collision),
    /// Refuse. Carries no payload: the caller answers it with
    /// `AlreadyExists` naming the target, which says everything a refusal has
    /// to and keeps one shape for "this item failed".
    Refuse,
}

pub(crate) fn resolve(
    ctx: &ItemContext<'_>,
    target: &VPath,
    found: Collision,
    source: Option<&VPath>,
) -> Resolution {
    match ctx.policy {
        ConflictPolicy::Overwrite => Resolution::Proceed,
        ConflictPolicy::OverwriteOlder => {
            // Re-read on the worker for every collision, including after an
            // apply-to-all answer or journal recovery. Unknown is not older.
            let facts = source.and_then(|source| {
                let incoming = ctx.provider.metadata(source).ok()?;
                let existing = ctx.provider.metadata(target).ok()?;
                if incoming.file_type != FileType::File || existing.file_type != FileType::File {
                    return None;
                }
                Some((incoming.mtime?, existing.mtime?))
            });
            match facts {
                Some((incoming, existing)) if existing < incoming => Resolution::Proceed,
                Some(_) => Resolution::Skip,
                None => Resolution::Refuse,
            }
        }
        ConflictPolicy::Skip => Resolution::Skip,
        ConflictPolicy::Ask => Resolution::Park(found),
        ConflictPolicy::Fail => {
            let _ = found;
            Resolution::Refuse
        }
        ConflictPolicy::Rename => match free_name_beside(ctx.provider, target) {
            Some(alternative) => Resolution::Beside(alternative),
            None => Resolution::Refuse,
        },
    }
}

/// `report.txt` → `report (2).txt` → `report (3).txt`, and so on.
///
/// Deterministic by construction: the same collision always yields the same
/// name, so a scripted run is reproducible and a user can predict where their
/// file went. Bounded rather than unbounded — a directory holding a thousand
/// alternatives is a situation to report, not to keep grinding at.
fn free_name_beside(provider: &dyn VfsProvider, target: &VPath) -> Option<VPath> {
    let segments = target.segments();
    let (name, parent) = segments.split_last()?;
    let name = name.display();
    let (stem, extension) = match name.rfind('.') {
        // A leading dot is the whole name of a hidden file, not an extension:
        // `.gitignore` must become `.gitignore (2)`, never ` (2).gitignore`.
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name.as_str(), ""),
    };

    for n in 2..=MAX_RENAME_ATTEMPTS {
        let mut candidate = VPath::from_segments(parent.to_vec());
        candidate.push(format!("{stem} ({n}){extension}").into());
        if provider.metadata(&candidate).is_err() {
            return Some(candidate);
        }
    }
    None
}

/// How far the rename policy counts before giving up and reporting instead.
const MAX_RENAME_ATTEMPTS: u32 = 1000;

/// How a permanent delete or a move's source removal settles its item.
pub(crate) fn settle_removal(item: &PlanItem, removed: Result<(), VfsError>) -> Executed {
    match removed {
        Ok(()) => Executed::Done {
            bytes: item.bytes(),
            mutations: if let Some(destination) = item.move_destination() {
                vec![ItemMutation::CrossVolumeSourceRemoved {
                    source: item.target().clone(),
                    destination: destination.clone(),
                    is_dir: item.is_directory_step(),
                }]
            } else {
                vec![ItemMutation::Irreversible {
                    reason: format!(
                        "{} was permanently deleted and has no inverse",
                        item.target().display()
                    ),
                }]
            },
        },
        Err(VfsError::DirectoryNotEmpty { .. })
            if item.action() == ItemAction::RemoveEmptySourceDir =>
        {
            Executed::Done {
                bytes: 0,
                mutations: Vec::new(),
            }
        }
        // Only move cleanup reports a changed folder as a conflict. A plain
        // Delete keeps ordinary failure handling, so Ask still parks it.
        Err(error @ (VfsError::NotADirectory { .. } | VfsError::DirectoryNotEmpty { .. }))
            if (item.is_directory_step() && item.is_guarded())
                || item.action() == ItemAction::RemoveEmptySourceDir =>
        {
            Executed::ConflictFailed(error)
        }
        Err(err) => Executed::Failed(err),
    }
}

pub(crate) fn remove_entry(item: &PlanItem, provider: &dyn VfsProvider) -> Result<(), VfsError> {
    let target = item.target();
    if item.is_directory_step() || item.action() == ItemAction::RemoveEmptySourceDir {
        return provider.delete(target, DeleteMode::EmptyDirectory);
    }
    let refused = match provider.delete(target, DeleteMode::Single) {
        Err(error @ VfsError::AccessDenied { .. }) if item.is_guarded() => error,
        outcome => return outcome,
    };
    // The source of a move, already copied. A rename moves a read-only file
    // without asking, so moving it to another drive must not stop here and
    // leave it in both places. A plain delete follows the job's read-only
    // policy instead (`engine::read_only`).
    let is_read_only = provider.metadata(target).is_ok_and(|found| {
        found.file_type == FileType::File && found.attributes.readonly == Some(true)
    });
    if !is_read_only {
        return Err(refused);
    }
    clear_and_remove(provider, target, DeleteMode::Single, refused)
}

/// Clear `target`'s read-only flag and remove it, putting the flag back when
/// the removal still fails. `refused` is the answer if the flag stays.
pub(crate) fn clear_and_remove(
    provider: &dyn VfsProvider,
    target: &VPath,
    mode: DeleteMode,
    refused: VfsError,
) -> Result<(), VfsError> {
    let read_only = |read_only| quickthorn_vfs::SetAttributesRequest {
        read_only: Some(read_only),
        ..Default::default()
    };
    if provider.set_attributes(target, &read_only(false)).is_err() {
        return Err(refused);
    }
    provider.delete(target, mode).inspect_err(|_| {
        let _ = provider.set_attributes(target, &read_only(true));
    })
}

/// Create the folder `item` stands for at `target`, with the permissions of the
/// one it copies. Best effort like a file's: not every medium keeps them.
fn make_directory(item: &PlanItem, target: &VPath, ctx: &ItemContext<'_>) -> Result<(), VfsError> {
    ctx.provider.mkdir(target)?;
    if let Some(attributes) = item.attributes() {
        let _ = ctx.provider.set_attributes(target, &attributes);
    }
    Ok(())
}

fn replace_file_with_directory(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    if let Err(error) = ctx.provider.delete(item.target(), DeleteMode::Single) {
        return Executed::Failed(error);
    }
    let mutations = vec![ItemMutation::Irreversible {
        reason: format!(
            "{} replaced an existing entry without a restorable backup",
            item.target().display()
        ),
    }];
    match make_directory(item, item.target(), ctx) {
        Ok(()) => Executed::Done {
            bytes: 0,
            mutations,
        },
        Err(error) => Executed::FailedWithMutations { error, mutations },
    }
}

fn execute_create_dir(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    // An explicit new-directory job: anything already at the name is a
    // collision, including another directory. The user asked for a *new* one.
    if let Some(found) = occupant(ctx.provider, item.target()) {
        let occupied_by_directory = matches!(found.existing, FileType::Dir);
        return match resolve(ctx, item.target(), found, None) {
            Resolution::Skip => Executed::Skipped,
            Resolution::Park(found) => Executed::Parked(found),
            Resolution::Refuse => Executed::ConflictFailed(VfsError::AlreadyExists {
                path: item.target().display(),
            }),
            Resolution::Beside(alternative) => match make_directory(item, &alternative, ctx) {
                Ok(()) => Executed::Done {
                    bytes: 0,
                    mutations: created_directory_facts(&alternative, ctx),
                },
                Err(err) => Executed::Failed(err),
            },
            Resolution::Proceed => {
                // Replacing a *directory* would discard whatever is inside it,
                // which is not something a policy flag may buy — the same
                // position `VfsProvider::rename` takes about an overwrite. The
                // caller deletes it explicitly or does not.
                //
                // Replacing a *file* is exactly what the caller asked for, and
                // refusing it here — as this did until the every-kind sweep
                // pointed it out — made `Overwrite` mean two different things
                // depending on which action reached the destination.
                if occupied_by_directory {
                    return Executed::RetryableFailed {
                        error: VfsError::AlreadyExists {
                            path: item.target().display(),
                        },
                        proof: crate::RetryProof::BeforeMutation,
                    };
                }
                match replace_file_with_directory(item, ctx) {
                    Executed::Done {
                        bytes,
                        mut mutations,
                    } => {
                        if let Ok(Some(identity)) = ctx.provider.observe_identity(item.target()) {
                            mutations.push(ItemMutation::ObservedEntry {
                                target: item.target().clone(),
                                identity,
                            });
                        }
                        Executed::Done { bytes, mutations }
                    }
                    outcome => outcome,
                }
            }
        };
    }
    match make_directory(item, item.target(), ctx) {
        Ok(()) => Executed::Done {
            bytes: 0,
            mutations: created_directory_facts(item.target(), ctx),
        },
        Err(err @ VfsError::AlreadyExists { .. }) if ctx.policy == ConflictPolicy::Ask => {
            match occupant(ctx.provider, item.target()) {
                Some(found) => Executed::Parked(found),
                None => Executed::Failed(err),
            }
        }
        Err(err) => Executed::Failed(err),
    }
}

/// [`make_directory`] and the proof Undo needs to remove the folder again.
fn make_proven_directory(
    item: &PlanItem,
    target: &VPath,
    ctx: &ItemContext<'_>,
) -> Result<Vec<ItemMutation>, VfsError> {
    let proof = if item.attributes().is_some() {
        make_directory(item, target, ctx)?;
        ctx.provider.capture_mutation_proof(target)
    } else {
        ctx.provider.mkdir_with_proof(target)?
    };
    Ok(created_or_unavailable(target, proof))
}

fn execute_ensure_dir(item: &PlanItem, ctx: &ItemContext<'_>) -> Executed {
    // Planned-free fast path: try `mkdir` directly without a pre-stat, falling
    // back to occupant inspection only when something already exists.
    if item.collision().is_none() {
        match make_proven_directory(item, item.target(), ctx) {
            Ok(mutations) => {
                return Executed::Done {
                    bytes: 0,
                    mutations,
                };
            }
            Err(VfsError::AlreadyExists { .. }) => {}
            Err(err) => return Executed::Failed(err),
        }
    }
    match occupant(ctx.provider, item.target()) {
        // Already a directory: the goal state holds, and nothing was
        // destroyed to reach it. Copying a tree into a destination that
        // already has that tree merges — every file inside still gets its own
        // collision check, so this tolerance costs no data.
        Some(found) if matches!(found.existing, FileType::Dir) => Executed::Done {
            bytes: 0,
            mutations: Vec::new(),
        },
        // A *file* in the way cannot be satisfied without destroying it, so it
        // goes through the policy like any other collision.
        Some(found) => match resolve(ctx, item.target(), found, None) {
            Resolution::Skip => Executed::Skipped,
            Resolution::Park(found) => Executed::Parked(found),
            Resolution::Refuse => Executed::ConflictFailed(VfsError::AlreadyExists {
                path: item.target().display(),
            }),
            Resolution::Beside(alternative) => match make_proven_directory(item, &alternative, ctx)
            {
                Ok(mutations) => Executed::Done {
                    bytes: 0,
                    mutations,
                },
                Err(err) => Executed::Failed(err),
            },
            Resolution::Proceed => replace_file_with_directory(item, ctx),
        },
        None => match make_proven_directory(item, item.target(), ctx) {
            Ok(mutations) => Executed::Done {
                bytes: 0,
                mutations,
            },
            Err(err) => Executed::Failed(err),
        },
    }
}

/// Copy one file.
///
/// Publication never replaces anything unless the policy, or an answer, said
/// Overwrite for an occupant that was looked at. Two ways to meet one:
///
/// - **Planned collision** (`item.collision()` is `Some`): read the occupant
///   first and resolve the policy. If it has gone since planning, the item is
///   simply free, as below.
/// - **Planned free** (the common case): copy straight away with a
///   no-replace publish, without stat-ing the destination first. Only if the
///   publication is refused because something now sits there does the runner
///   read the occupant and resolve the policy — the same resolution a planned
///   collision gets — so an entry created after planning is never silently
///   replaced (operation-engine "A destination occupied at publication follows
///   the conflict policy"). Overwrite then copies again with the replacing
///   publish: the refused staged copy is gone, and collisions are rare enough
///   that a second copy is cheaper than keeping staged work alive across a
///   decision.
///
/// A medium that cannot refuse replacement fails the item (F54): looking first
/// and then replacing would lose whatever arrived while the bytes were flowing.
///
/// Every `CopyFile` item reaches this through [`execute`] — planned copies
/// and the copy half of a cross-device move's expansion alike.
///
/// `recovered_in_flight`: on either path, an occupant is first offered to
/// [`recognise_own_publication`], and only goes to the policy if it is not
/// this item's own output.
fn execute_copy(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    recovered_in_flight: bool,
    verify: VerificationSink<'_>,
) -> Executed {
    let Some(source) = item.source() else {
        return Executed::Failed(VfsError::InvalidInput {
            message: format!("a copy of {} has no source", item.target().display()),
        });
    };
    if let Some(target) = verify.and_then(|hooks| hooks.retry_target) {
        return publish_alternative(ctx, source, target.clone(), verify);
    }
    let target = item.target();
    let settle = |found: Collision| {
        if recovered_in_flight {
            if let Some(done) = recognise_own_publication(ctx, source, target, &found) {
                return done;
            }
        }
        settle_collision(ctx, source, target, found, verify)
    };
    if item.collision().is_some() {
        if let Some(found) = occupant(ctx.provider, target) {
            return settle(found);
        }
    }

    let mut retried = false;
    loop {
        let refusal = match copy_bytes_evidenced(ctx, source, target, true, verify, || Ok(())) {
            Ok((bytes, proof)) => {
                return Executed::Done {
                    bytes,
                    mutations: published_mutation(ctx, target, false, proof),
                }
            }
            Err(err) if is_interrupt(&err.error) => return Executed::Interrupted,
            Err(err) => err,
        };
        // "Occupied" arrives as `AlreadyExists` from the publish — or, for a
        // directory, as `IsADirectory` from a streaming write that refuses it
        // at open. Either way the occupant's metadata decides, exactly as a
        // planned collision's would. A medium that cannot refuse replacement
        // says nothing about an occupant, so look: one that is there still
        // gets the policy, and a free name fails with the provider's refusal.
        let refused_as_occupied = matches!(refusal.error, VfsError::AlreadyExists { .. });
        let unsupported = refusal.error.is_no_replace_unsupported();
        if !refused_as_occupied
            && !unsupported
            && !matches!(refusal.error, VfsError::IsADirectory { .. })
        {
            return if refusal.proof == crate::RetryProof::Unknown {
                Executed::Failed(refusal.error)
            } else {
                Executed::RetryableFailed {
                    error: refusal.error,
                    proof: refusal.proof,
                }
            };
        }
        match occupant(ctx.provider, target) {
            Some(found)
                if refused_as_occupied
                    || unsupported
                    || matches!(found.existing, FileType::Dir) =>
            {
                return settle(found)
            }
            // Refused, but nothing is there any more: whatever was in the way
            // left between the refusal and the look. Try again, once.
            None if refused_as_occupied && !retried => retried = true,
            _ => return Executed::Failed(refusal.error),
        }
    }
}

/// Recognise an occupied `target` as this item's own publication (F18).
///
/// Items publish atomically and the engine records them finished afterwards,
/// so a process killed between the two leaves an item in flight whose output
/// already exists. Run again, its no-replace publish is refused by that output
/// and the policy would fail it, ask about it, skip it or rename beside it.
/// Called only for an item that was in flight when its job was recovered.
///
/// The occupant is this item's output when it is a regular file holding
/// exactly the source's bytes: equal sizes, then both streams read side by
/// side and compared chunk for chunk (exact equality — no digest, which would
/// also cost `quickthorn-ops` a hashing dependency its `tests/independence.rs`
/// guard forbids). Then the item is done as if this run had published it:
/// counted, reported copied, nothing written, no policy applied.
///
/// Its undo fact is the one a publish without a proof gets — irreversible —
/// never a `Created` effect. Being in flight does not mean the item got as
/// far as publishing: an item that parked on a pre-existing identical file
/// (or was paused) before the restart is in flight too, and a deletable proof
/// would let undo remove a file the user had before the job. So undo leaves a
/// recognised file in place.
///
/// A decision recorded for the item before the kill (say Rename) does not
/// apply: identical bytes already sit at the planned target, so nothing is
/// left for the decision to settle.
///
/// `None` for anything else — different bytes, a directory, a symlink, an
/// unreadable file, a file that changed while it was compared (where the
/// provider can prove state, a proof taken before the comparison must still
/// match after it) — which the policy then settles exactly as before.
fn recognise_own_publication(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    found: &Collision,
) -> Option<Executed> {
    if !matches!(found.existing, FileType::File) {
        return None;
    }
    let source_meta = ctx.provider.metadata(source).ok()?;
    if !matches!(source_meta.file_type, FileType::File) || source_meta.size != found.size {
        return None;
    }
    let before = ctx.provider.capture_mutation_proof(target).ok();
    let bytes = match same_content(ctx, source, target) {
        Ok(Some(bytes)) => bytes,
        Err(err) if is_interrupt(&err) => return Some(Executed::Interrupted),
        Ok(None) | Err(_) => return None,
    };
    if let Some(before) = before {
        // Replaced while it was being read: not the state compared. An `Err`
        // (the provider cannot re-check) keeps the byte comparison's verdict.
        if matches!(
            ctx.provider.mutation_proof_matches(target, &before),
            Ok(false)
        ) {
            return None;
        }
    }
    Some(Executed::Done {
        bytes,
        mutations: vec![ItemMutation::Irreversible {
            reason: format!(
                "{} was recognised after recovery as already copied; this run cannot \
                 prove it created the file, so undo leaves it in place",
                target.display()
            ),
        }],
    })
}

/// Reserve bytes before provider I/O and return any unused allowance.
fn read_transfer_chunk(
    control: &Control,
    reader: &mut dyn quickthorn_vfs::ReadSource,
    buffer: &mut [u8],
) -> Result<usize, VfsError> {
    let count = if let Some(rate) = control.rate() {
        let allowance = reader
            .remaining_bytes()
            .unwrap_or(buffer.len() as u64)
            .min(buffer.len() as u64);
        if allowance == 0 {
            return Ok(0);
        }
        let permits = rate.reserve(control, allowance).ok_or(INTERRUPTED)?;
        let result = reader.read_chunk(&mut buffer[..allowance as usize]);
        match result {
            Ok(count) if count <= allowance as usize => {
                rate.refund(permits, allowance - count as u64);
                count
            }
            Ok(_) => {
                rate.refund(permits, allowance);
                return Err(VfsError::Io {
                    message: "provider exceeded the reserved transfer buffer".into(),
                });
            }
            Err(error) => {
                rate.refund(permits, allowance);
                return Err(error);
            }
        }
    } else {
        reader.read_chunk(buffer)?
    };
    if count > buffer.len() {
        return Err(VfsError::Io {
            message: "provider read beyond the transfer buffer".into(),
        });
    }
    Ok(count)
}

/// Check the destination against the digest of the bytes verified before
/// the interrupted publish. The source may have changed after that check.
pub(crate) fn recognise_verified_publication(
    provider: &dyn VfsProvider,
    control: &Control,
    copy: &crate::journal::VerifiedCopy,
) -> Option<Executed> {
    let target = copy.target();
    let meta = provider.metadata(&target).ok()?;
    if meta.file_type != FileType::File || meta.size != copy.bytes {
        return None;
    }
    let mut reader = provider.read(&target).ok()?;
    let mut hash = Sha256Hasher::new();
    let mut buffer = vec![0; CHUNK];
    let mut bytes = 0u64;
    loop {
        if control.interrupted() {
            return Some(Executed::Interrupted);
        }
        let count = match read_transfer_chunk(control, &mut reader, &mut buffer) {
            Ok(count) => count,
            Err(error) if is_interrupt(&error) => return Some(Executed::Interrupted),
            Err(_) => return None,
        };
        if count == 0 {
            break;
        }
        bytes = bytes.saturating_add(count as u64);
        if bytes > copy.bytes {
            return None;
        }
        hash.update(buffer.get(..count)?);
    }
    if bytes != copy.bytes
        || hash.finalize() != copy.digest
        || provider.metadata(&target).ok()? != meta
    {
        return None;
    }
    Some(Executed::Done {
        bytes,
        mutations: vec![ItemMutation::Irreversible {
            reason: format!(
                "{} was recognised after recovery as already verified; this run cannot prove it created the file, so undo leaves it in place",
                target.display()
            ),
        }],
    })
}

/// `Some(bytes)` when `a` and `b` hold exactly the same bytes, `None` at the
/// first chunk that differs. Streamed in [`CHUNK`]s, never whole; stops with
/// the interrupt sentinel at a chunk boundary, as a copy does.
fn same_content(ctx: &ItemContext<'_>, a: &VPath, b: &VPath) -> Result<Option<u64>, VfsError> {
    let mut left = ctx.provider.read(a)?;
    let mut right = ctx.provider.read(b)?;
    let mut left_buf = vec![0u8; CHUNK];
    let mut right_buf = vec![0u8; CHUNK];
    let mut total: u64 = 0;
    loop {
        if ctx.control.interrupted() {
            return Err(INTERRUPTED);
        }
        // Fill both to the same length: a reader may return short reads.
        let mut filled = 0;
        while filled < CHUNK {
            let read = left.read(&mut left_buf[filled..])?;
            if read == 0 {
                break;
            }
            filled += read;
        }
        let mut matched = 0;
        while matched < filled {
            let read = right.read(&mut right_buf[matched..filled])?;
            if read == 0 {
                return Ok(None);
            }
            matched += read;
        }
        if left_buf[..filled] != right_buf[..filled] {
            return Ok(None);
        }
        if filled == 0 {
            // `a` is exhausted; equal only if `b` is too.
            return Ok((right.read(&mut right_buf[..1])? == 0).then_some(total));
        }
        total = total.saturating_add(filled as u64);
    }
}

/// Apply the policy to an occupied `target`, then copy as it decided.
///
/// A Rename policy's alternative name is published with no-replace like any
/// free destination: it was free when [`free_name_beside`] looked, which is no
/// more than a planning-time answer.
fn settle_collision(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    found: Collision,
    verify: VerificationSink<'_>,
) -> Executed {
    match resolve(ctx, target, found, Some(source)) {
        Resolution::Proceed => publish_copy(ctx, source, target, true, verify),
        Resolution::Skip => Executed::Skipped,
        Resolution::Park(found) => Executed::Parked(found),
        Resolution::Refuse => Executed::ConflictFailed(VfsError::AlreadyExists {
            path: target.display(),
        }),
        Resolution::Beside(alternative) => {
            let mut outcome = publish_alternative(ctx, source, alternative, verify);
            // Another writer took that name while the bytes were flowing: the
            // next free one serves the policy just as well (F5).
            for _ in 1..MAX_ALTERNATIVE_COPIES {
                if !matches!(outcome, Executed::Failed(VfsError::AlreadyExists { .. })) {
                    break;
                }
                let Some(next) = free_name_beside(ctx.provider, target) else {
                    break;
                };
                outcome = publish_alternative(ctx, source, next, verify);
            }
            outcome
        }
    }
}

/// How often one item is copied again because its new name was taken meanwhile.
/// Each try copies the whole file, so this gives up soon.
const MAX_ALTERNATIVE_COPIES: u32 = 3;

fn publish_alternative(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: VPath,
    verify: VerificationSink<'_>,
) -> Executed {
    if let Some(hooks) = verify {
        if let Err(error) = (hooks.start_alternative)(&target) {
            return Executed::Failed(error);
        }
    }
    match publish_copy(ctx, source, &target, false, verify) {
        Executed::RetryableFailed { error, proof }
            if matches!(
                error,
                VfsError::VerifyMismatch { .. } | VfsError::VerifyUnreadable { .. }
            ) =>
        {
            Executed::RetryableVerifyBeside {
                error,
                proof,
                target,
            }
        }
        Executed::RetryableFailed { error, .. } => Executed::Failed(error),
        outcome => outcome,
    }
}

/// Copy `source` to `target`, stashing the occupant first when `overwrite`.
/// Without `overwrite` the publication refuses to replace anything.
fn publish_copy(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    overwrite: bool,
    verify: VerificationSink<'_>,
) -> Executed {
    let mut stashed = if overwrite && verify.is_none() {
        match stash_overwrite_backup(ctx, target) {
            Ok(stashed) => stashed,
            Err(err) => return Executed::Failed(err),
        }
    } else {
        false
    };

    let mut before_publish = || {
        if overwrite && verify.is_some() {
            stashed = stash_overwrite_backup(ctx, target)?;
        }
        Ok(())
    };
    match copy_bytes_evidenced(ctx, source, target, !overwrite, verify, &mut before_publish) {
        Ok((bytes, proof)) => {
            if let Err(err) = record_backup_published(ctx, stashed) {
                return rollback_published_overwrite(ctx, target, stashed, proof.as_ref(), err);
            }
            let mutations = published_mutation(ctx, target, overwrite, proof);
            Executed::Done { bytes, mutations }
        }
        Err(err) if is_interrupt(&err.error) => {
            restore_after_failed_publish(ctx, target, stashed, None)
        }
        Err(err) => failed_publish_with_proof(ctx, target, stashed, err.error, err.proof),
    }
}

pub(crate) fn failed_publish_with_proof(
    ctx: &ItemContext<'_>,
    target: &VPath,
    stashed: bool,
    error: VfsError,
    proof: crate::RetryProof,
) -> Executed {
    match restore_after_failed_publish(ctx, target, stashed, Some(error)) {
        Executed::Failed(error) if proof != crate::RetryProof::Unknown => {
            Executed::RetryableFailed {
                error,
                proof: if stashed {
                    crate::RetryProof::ExactOverwriteRestored
                } else {
                    proof
                },
            }
        }
        outcome => outcome,
    }
}

pub(crate) fn restore_after_failed_publish(
    ctx: &ItemContext<'_>,
    target: &VPath,
    stashed: bool,
    error: Option<VfsError>,
) -> Executed {
    if !stashed {
        return error.map_or(Executed::Interrupted, Executed::Failed);
    }
    let Some(backup) = ctx.overwrite_backup.as_ref() else {
        return irreversible_failed_publish(
            target,
            error.unwrap_or_else(|| VfsError::Other {
                message: "copy interrupted after losing its overwrite backup context".to_owned(),
            }),
        );
    };
    match ctx
        .provider
        .restore_undo_backup(target, backup.ownership.tag())
    {
        Ok(()) => error.map_or(Executed::Interrupted, Executed::Failed),
        Err(rollback) => irreversible_failed_publish(
            target,
            VfsError::Other {
                message: format!(
                    "publication of {} failed and exact backup rollback also failed ({rollback})",
                    target.display()
                ),
            },
        ),
    }
}

pub(crate) fn rollback_published_overwrite(
    ctx: &ItemContext<'_>,
    target: &VPath,
    stashed: bool,
    proof: Option<&MutationProof>,
    checkpoint_error: VfsError,
) -> Executed {
    if !stashed {
        return Executed::Failed(checkpoint_error);
    }
    let Some(backup) = ctx.overwrite_backup.as_ref() else {
        return irreversible_failed_publish(target, checkpoint_error);
    };
    let Some(proof) = proof else {
        return irreversible_failed_publish(target, checkpoint_error);
    };
    let rollback_tag = match UndoBackupTag::new(format!(
        "publish-rollback-{}-{}",
        backup.ownership.source_job_id().get(),
        backup.ownership.item_index()
    )) {
        Ok(tag) => tag,
        Err(error) => {
            return irreversible_failed_publish(
                target,
                VfsError::Other {
                    message: format!("could not name exact publication rollback: {error}"),
                },
            )
        }
    };
    match ctx.provider.restore_backup_if_proof_matches(
        target,
        backup.ownership.tag(),
        proof,
        &rollback_tag,
    ) {
        Ok(GuardedBackupRestoreOutcome::Restored) => Executed::Failed(checkpoint_error),
        Ok(outcome) => irreversible_failed_publish(
            target,
            VfsError::Other {
                message: format!(
                    "publication checkpoint for {} failed ({checkpoint_error}); guarded rollback refused ({outcome:?})",
                    target.display()
                ),
            },
        ),
        Err(rollback) => irreversible_failed_publish(
            target,
            VfsError::Other {
                message: format!(
                    "publication checkpoint for {} failed ({checkpoint_error}); guarded rollback failed ({rollback})",
                    target.display()
                ),
            },
        ),
    }
}

pub(crate) fn irreversible_failed_publish(target: &VPath, error: VfsError) -> Executed {
    Executed::FailedWithMutations {
        error,
        mutations: vec![ItemMutation::Irreversible {
            reason: format!(
                "failed publication rollback for {} left filesystem state requiring recovery",
                target.display()
            ),
        }],
    }
}

pub(crate) fn stash_overwrite_backup(
    ctx: &ItemContext<'_>,
    target: &VPath,
) -> Result<bool, VfsError> {
    let Some(backup) = ctx.overwrite_backup.as_ref() else {
        return Ok(false);
    };
    if backup.ownership.destination().path() != target {
        return Err(VfsError::InvalidInput {
            message: format!(
                "overwrite backup destination {} does not match {}",
                backup.ownership.destination().path().display(),
                target.display()
            ),
        });
    }
    (backup.checkpoint)(BackupCheckpoint::Owned, &backup.ownership)?;
    ctx.provider
        .stash_undo_backup(target, backup.ownership.tag())?;
    (backup.checkpoint)(BackupCheckpoint::Stashed, &backup.ownership)?;
    Ok(true)
}

pub(crate) fn record_backup_published(
    ctx: &ItemContext<'_>,
    stashed: bool,
) -> Result<(), VfsError> {
    if !stashed {
        return Ok(());
    }
    let Some(backup) = ctx.overwrite_backup.as_ref() else {
        return Err(VfsError::Other {
            message: "stashed overwrite backup lost its journal context".to_owned(),
        });
    };
    (backup.checkpoint)(BackupCheckpoint::Published, &backup.ownership)
}

/// Stream `source` into `target`, publishing only on success.
///
/// Prefers the provider fast-copy hook when advertised (and not forced off);
/// any typed fast-path fallback signal retries once via the generic chunk
/// loop. Never materialises the file in memory.
struct CopyFailure {
    error: VfsError,
    proof: crate::RetryProof,
}

fn copy_bytes_evidenced(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    no_replace: bool,
    verify: VerificationSink<'_>,
    before_publish: impl FnOnce() -> Result<(), VfsError>,
) -> Result<(u64, Option<MutationProof>), CopyFailure> {
    let force_generic = verify.is_some()
        || ctx.control.rate().is_some()
        || ctx.force_generic_copy
        || std::env::var_os("QUICKTHORN_COPY_FORCE_FALLBACK").is_some();
    // Do NOT gate on pathless `capabilities().fast_copy`: MountedProvider
    // intersects every mount, so one non-fast mount would skip LocalProvider's
    // real fast path. Attempt the hook; typed fallback → generic once.
    if !force_generic {
        let mut stop_for_control = false;
        let mut announced: u64 = 0;
        let mut last_segment: u64 = 0;
        let mut on_segment = |progress: FastCopyProgress| -> bool {
            let segment = progress.bytes_copied.saturating_sub(last_segment);
            last_segment = progress.bytes_copied;
            if ctx
                .control
                .rate()
                .is_some_and(|rate| !rate.account_segment(&ctx.control, segment))
                || ctx.control.interrupted()
            {
                stop_for_control = true;
                return false;
            }
            if let Some(sink) = ctx.progress {
                if progress.bytes_copied - announced >= PROGRESS_STEP {
                    announced = progress.bytes_copied;
                    sink(progress.bytes_copied);
                    // A progress sink may synchronously pause or cancel. A
                    // one-shot fast path (for example macOS clonefile) has no
                    // later segment callback to observe that change.
                    if ctx.control.interrupted() {
                        stop_for_control = true;
                        return false;
                    }
                }
            }
            true
        };
        match ctx.provider.fast_copy(
            source,
            target,
            FastCopyOptions {
                staging_tag: ctx.staging_tag.clone(),
                require_proof: !ctx.fast_write && ctx.require_copy_proof,
                // `execute_copy` decides: no-replace for a destination planned
                // free, replacing once the policy has been applied.
                no_replace,
                direct_new_file: ctx.fast_write && no_replace && verify.is_none(),
                source_stays: ctx.source_stays,
            },
            &mut on_segment,
        ) {
            Ok(report) => {
                observe_path(ctx, CopyPathKind::Fast);
                if let Some(sink) = ctx.progress {
                    sink(report.bytes_copied);
                }
                return Ok((report.bytes_copied, report.proof));
            }
            Err(_) if stop_for_control => {
                return Err(CopyFailure {
                    error: INTERRUPTED,
                    proof: crate::RetryProof::Unknown,
                })
            }
            Err(err) if err.is_fast_copy_fallback() => {
                // Unsupported(fast_copy) means the provider never offered the
                // hook (FakeVfs, archives, …) — count as Generic. CrossDevice /
                // FastCopyFallback mean a real attempt failed — FallbackAfterFast.
                let kind = match &err {
                    VfsError::Unsupported { op: "fast_copy" } => CopyPathKind::Generic,
                    _ => CopyPathKind::FallbackAfterFast,
                };
                observe_path(ctx, kind);
            }
            Err(error) => {
                return Err(CopyFailure {
                    error,
                    proof: crate::RetryProof::Unknown,
                })
            }
        }
    } else {
        observe_path(ctx, CopyPathKind::Generic);
    }

    copy_bytes_generic(ctx, source, target, no_replace, verify, before_publish)
}

fn observe_path(ctx: &ItemContext<'_>, kind: CopyPathKind) {
    if let Some(sink) = ctx.on_copy_path {
        sink(kind);
    }
}

fn copy_bytes_generic(
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    no_replace: bool,
    verify: VerificationSink<'_>,
    before_publish: impl FnOnce() -> Result<(), VfsError>,
) -> Result<(u64, Option<MutationProof>), CopyFailure> {
    let control = ctx.control.clone();
    // A pause can race an independent read failure. Only translate errors
    // when the provider actually observed the cancellation request.
    let cancelled = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&cancelled);
    let cancel = Arc::new(move || {
        let stop = control.interrupted();
        if stop {
            observed.store(true, Ordering::Relaxed);
        }
        stop
    });
    let read_error = |error| {
        if cancelled.load(Ordering::Relaxed) {
            INTERRUPTED
        } else {
            error
        }
    };
    let mut reader = ctx
        .provider
        .read_cancellable(source, cancel)
        .map_err(|error| CopyFailure {
            error: read_error(error),
            proof: crate::RetryProof::SourceUnopened,
        })?;
    if verify.is_some_and(|hooks| hooks.move_source) {
        reader.enable_mutation_proof();
    }
    let direct_new_file = ctx.fast_write && no_replace && verify.is_none();
    // The selected destination's contract governs this attempt, not a router's
    // conservative pathless capability intersection.
    let proof = if !direct_new_file
        && ctx
            .provider
            .capabilities_at(target)
            .is_ok_and(|caps| caps.atomic_publish)
    {
        crate::RetryProof::AtomicStagingAbandoned
    } else {
        crate::RetryProof::Unknown
    };
    let failed = |error| CopyFailure { error, proof };
    let mut writer = ctx
        .provider
        .write(
            target,
            WriteOptions {
                staging_tag: ctx.staging_tag.clone(),
                // Always requested in safe mode, unlike `FastCopyOptions::require_proof`:
                // `ctx.require_copy_proof` decides whether a proof is worth giving
                // up the native fast path for, not whether one is consumed. In opt-in
                // fast write mode (ADR-0197), per-file undo proofs are intentionally
                // skipped for brand-new unverified files.
                require_proof: !ctx.fast_write,
                // As for the fast copy above: chosen by `execute_copy`.
                no_replace,
                direct_new_file,
            },
        )
        .map_err(failed)?;

    std::thread_local! {
        static GENERIC_COPY_BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let buf = GENERIC_COPY_BUF.with(|cell| {
        let mut v = std::mem::take(&mut *cell.borrow_mut());
        if v.len() != CHUNK {
            v.resize(CHUNK, 0);
        }
        v
    });
    struct ReturnBuf(Vec<u8>);
    impl std::ops::Deref for ReturnBuf {
        type Target = [u8];
        fn deref(&self) -> &[u8] {
            &self.0
        }
    }
    impl std::ops::DerefMut for ReturnBuf {
        fn deref_mut(&mut self) -> &mut [u8] {
            &mut self.0
        }
    }
    impl Drop for ReturnBuf {
        fn drop(&mut self) {
            let buf = std::mem::take(&mut self.0);
            GENERIC_COPY_BUF.with(|cell| {
                let mut slot = cell.borrow_mut();
                if slot.is_empty() {
                    *slot = buf;
                }
            });
        }
    }
    let mut buf = ReturnBuf(buf);
    let mut source_hash = verify.map(|_| Sha256Hasher::new());
    let mut moved: u64 = 0;
    let mut announced: u64 = 0;
    // Unix permissions come first as well: a private file must not be open to
    // others while its bytes arrive.
    if let Some(facts) = reader.file_facts().filter(|facts| facts.mode().is_some()) {
        writer.carry_file_facts(facts);
    }
    loop {
        // Between chunks, never inside a write: interrupting a write
        // mid-syscall is how orphans are made. Dropping `writer` here
        // abandons the staged content, so an interrupted copy publishes
        // nothing.
        if ctx.control.interrupted() {
            return Err(failed(INTERRUPTED));
        }
        let read = read_transfer_chunk(&ctx.control, &mut reader, &mut buf.0)
            .map_err(|error| failed(read_error(error)))?;
        if read == 0 {
            break;
        }
        writer.write_all(&buf.0[..read]).map_err(failed)?;
        if let Some(hash) = &mut source_hash {
            hash.update(&buf.0[..read]);
        }
        moved = moved.saturating_add(read as u64);

        if let Some(sink) = ctx.progress {
            if moved - announced >= PROGRESS_STEP {
                announced = moved;
                sink(moved);
            }
        }
    }
    writer.carry_rest(&reader).map_err(failed)?;
    // Dropping `writer` on any `?` above abandons the staged content, leaving
    // the destination exactly as it was — the guarantee `WriteHandle` enforces
    // rather than something this loop has to remember.
    let publication = if let (Some(source_hash), Some(verify)) = (source_hash, verify) {
        let report_readback = verify.progress;
        if ctx.control.interrupted() {
            return Err(failed(INTERRUPTED));
        }
        let source_digest = source_hash.finalize();
        let source_proof = verify
            .move_source
            .then(|| reader.mutation_proof())
            .flatten();
        let mut readback = crate::VerificationProgress {
            bytes_read: 0,
            total_bytes: moved,
        };
        report_readback(Some(readback));
        let checked = writer.finish_after_check_before_publish(
            |staged| {
                let mut hash = Sha256Hasher::new();
                loop {
                    if ctx.control.interrupted() {
                        return Err(INTERRUPTED);
                    }
                    let read = read_transfer_chunk(&ctx.control, staged, &mut buf)?;
                    if read == 0 {
                        break;
                    }
                    let bytes = buf.get(..read).ok_or_else(|| VfsError::Io {
                        message: "provider read beyond the staged read-back buffer".into(),
                    })?;
                    hash.update(bytes);
                    readback.bytes_read = readback.bytes_read.saturating_add(read as u64);
                    report_readback(Some(readback));
                }
                Ok(if hash.finalize() == source_digest {
                    CheckVerdict::Match
                } else {
                    CheckVerdict::Mismatch
                })
            },
            || {
                if ctx.control.interrupted() {
                    return Err(INTERRUPTED);
                }
                report_readback(None);
                before_publish()?;
                // An observed no-replace collision cannot be our publication.
                if no_replace {
                    match ctx.provider.metadata(target) {
                        Ok(_) => {
                            return Err(VfsError::AlreadyExists {
                                path: target.display(),
                            })
                        }
                        Err(VfsError::NotFound { .. }) => {}
                        Err(error) => return Err(error),
                    }
                }
                (verify.checkpoint)(target, moved, source_digest, source_proof)?;
                Ok(())
            },
        );
        match checked {
            Ok(CheckedWrite::Published(publication)) => publication,
            Ok(CheckedWrite::Mismatch) => {
                return Err(CopyFailure {
                    error: VfsError::VerifyMismatch {
                        path: target.display(),
                    },
                    proof: crate::RetryProof::AtomicStagingAbandoned,
                })
            }
            Err(CheckedWriteError::Readback(error)) if !is_interrupt(&error) => {
                return Err(CopyFailure {
                    error: VfsError::VerifyUnreadable {
                        path: target.display(),
                        message: error.to_string(),
                    },
                    proof: crate::RetryProof::AtomicStagingAbandoned,
                })
            }
            Err(CheckedWriteError::Publication(error) | CheckedWriteError::Readback(error)) => {
                return Err(failed(error));
            }
        }
    } else {
        writer.finish_with_proof().map_err(failed)?
    };
    Ok((moved, publication.proof))
}

fn move_source_metadata(
    provider: &dyn VfsProvider,
    source: &VPath,
) -> Result<quickthorn_vfs::Metadata, VfsError> {
    match provider.metadata_no_follow(source) {
        // Providers such as ZIP and TAR expose the member itself through
        // ordinary metadata, without offering a separate no-follow operation.
        Err(VfsError::Unsupported { .. }) => provider.metadata(source),
        result => result,
    }
}

fn changed_move_source_kind(source: &VPath) -> VfsError {
    VfsError::InvalidInput {
        message: format!(
            "{} has changed kind since the move was planned",
            source.display()
        ),
    }
}

fn check_move_leaf(
    provider: &dyn VfsProvider,
    source: &VPath,
    expected: MoveLeafKind,
) -> Result<quickthorn_vfs::Metadata, VfsError> {
    let meta = move_source_metadata(provider, source)?;
    if MoveLeafKind::from_file_type(meta.file_type) != Some(expected) {
        return Err(changed_move_source_kind(source));
    }
    Ok(meta)
}

fn move_before_mutation_failure(error: VfsError) -> Executed {
    Executed::RetryableFailed {
        error,
        proof: crate::RetryProof::BeforeMutation,
    }
}

/// Stands in for the proof of an entry that was moved over another. Undo moves
/// it back first, guarded by its identity, and never compares this. Reading the
/// whole moved file for a real proof would make a rename as slow as a copy.
pub(crate) const MOVED_OVER: MutationProof = MutationProof::new(0, [0; MutationProof::TOKEN_LEN]);

fn execute_move(item: &PlanItem, ctx: &ItemContext<'_>, verify: VerificationSink<'_>) -> Executed {
    let Some(source) = item.source() else {
        return Executed::Failed(VfsError::InvalidInput {
            message: format!("a move to {} has no source", item.target().display()),
        });
    };
    let expected_kind = item.expected_source_kind();
    let checked = match expected_kind {
        Some(kind) => check_move_leaf(ctx.provider, source, kind).map(Some),
        None if verify.is_some() => move_source_metadata(ctx.provider, source).map(Some),
        None => Ok(None),
    };
    let checked_kind = match checked {
        Ok(meta) => meta.map(|meta| meta.file_type),
        Err(error) => return move_before_mutation_failure(error),
    };
    let verified_link = verify.is_some() && matches!(checked_kind, Some(FileType::Symlink { .. }));
    let mut target = item.target().clone();
    let mut overwrite = false;

    if source == &target {
        return match ctx.provider.metadata(source) {
            Ok(_) => Executed::Done {
                bytes: item.bytes(),
                mutations: Vec::new(),
            },
            Err(error) => Executed::RetryableFailed {
                error,
                proof: crate::RetryProof::BeforeMutation,
            },
        };
    }

    if let Some(found) = occupant(ctx.provider, &target) {
        // Directory onto directory is a **merge**, not a conflict, and it is
        // not optional: `rename` never replaces a directory (see
        // `VfsProvider::rename`), so this move has to become one move per entry
        // whatever the policy says. Resolving it as a collision would skip or
        // fail a whole tree over its top-level name, where copy in the same
        // situation merges — and the entries inside still meet the policy
        // individually, one at a time, which is where the decision belongs.
        let source_is_dir = ctx
            .provider
            .metadata(source)
            .is_ok_and(|meta| meta.is_dir());
        if source_is_dir && matches!(found.existing, FileType::Dir) && !item.has_named_target() {
            if expected_kind.is_some() {
                return move_before_mutation_failure(changed_move_source_kind(source));
            }
            return match crate::plan::expand_merge(ctx.provider, source, &target) {
                Ok(items) => Executed::Expanded(items),
                Err(errors) => Executed::RetryableScanFailed(errors),
            };
        }
        match resolve(ctx, &target, found, Some(source)) {
            Resolution::Proceed => overwrite = true,
            Resolution::Skip => return Executed::Skipped,
            Resolution::Park(found) => return Executed::Parked(found),
            Resolution::Refuse => {
                return Executed::ConflictFailed(VfsError::AlreadyExists {
                    path: target.display(),
                })
            }
            Resolution::Beside(alternative) => target = alternative,
        }
    }

    // Taking an undo backup would disturb the occupant before the rename
    // can tell us whether this move crosses a device boundary. A verified
    // overwrite with a backup instead preserves the occupant through the
    // copy's staged read-back.
    if verify.is_some()
        && overwrite
        && ctx.overwrite_backup.is_some()
        && checked_kind == Some(FileType::File)
    {
        return expand_move_for_execution(item, ctx, source, &target, Some(MoveLeafKind::File));
    }

    let stashed = if overwrite {
        match stash_overwrite_backup(ctx, &target) {
            Ok(stashed) => stashed,
            Err(err) => return Executed::Failed(err),
        }
    } else {
        false
    };

    // ponytail: the provider rename is not kind-atomic. A replacement can
    // still race between this last stat and the provider's rename itself.
    let rename = expected_kind
        .map_or(Ok(()), |kind| {
            check_move_leaf(ctx.provider, source, kind).map(drop)
        })
        .and_then(|()| {
            ctx.provider.rename_with_undo_facts(
                source,
                &target,
                RenameOptions {
                    // A durably owned overwrite has made the destination vacant.
                    overwrite: overwrite && !stashed,
                },
            )
        });
    match rename {
        Ok(publication) => {
            if let Err(err) = record_backup_published(ctx, stashed) {
                return Executed::Failed(err);
            }
            let mut mutations = if overwrite {
                // A verified link has nothing to verify: same bookkeeping as an
                // unverified move.
                let proof = publication
                    .proof
                    .or(publication.identity.as_ref().map(|_| MOVED_OVER));
                published_mutation(ctx, &target, true, proof)
            } else {
                Vec::new()
            };
            match publication
                .identity
                .and_then(|identity| RelocationIdentity::new(identity).ok())
            {
                Some(identity) => mutations.push(ItemMutation::Relocated {
                    from: source.clone(),
                    to: target,
                    identity,
                }),
                None => mutations.push(ItemMutation::Irreversible {
                    reason: "Move/rename Undo is unavailable on this provider".to_owned(),
                }),
            }
            Executed::Done {
                bytes: item.bytes(),
                mutations,
            }
        }
        // The one rename failure that is not a failure. Expanded into a copy
        // and a delete, which is what a move across a boundary has always
        // been; the source is only removed once the copy has published, so an
        // interruption leaves the original intact.
        Err(error @ VfsError::CrossDevice { .. }) => {
            if let Err(error) = restore_failed_move_backup(ctx, &target, stashed) {
                return Executed::Failed(error);
            }
            if verified_link {
                return if stashed {
                    Executed::RetryableFailed {
                        error,
                        proof: crate::RetryProof::ExactOverwriteRestored,
                    }
                } else {
                    Executed::Failed(error)
                };
            }
            // A verified file expands on its own, so its delete answers to its
            // own copy; a folder or an unverified move keeps the tree expansion.
            let kind = item.expected_source_kind().or_else(|| {
                (verify.is_some() && checked_kind == Some(FileType::File))
                    .then_some(MoveLeafKind::File)
            });
            expand_move_for_execution(item, ctx, source, &target, kind)
        }
        Err(err @ VfsError::AlreadyExists { .. }) if ctx.policy == ConflictPolicy::Ask && !stashed => {
            match occupant(ctx.provider, &target) {
                Some(found) => Executed::Parked(found),
                None => Executed::Failed(err),
            }
        }
        Err(err) => match restore_failed_move_backup(ctx, &target, stashed) {
            Ok(()) => Executed::Failed(err),
            Err(rollback) => Executed::Failed(VfsError::Other {
                message: format!(
                    "move to {} failed ({err}); exact destination backup rollback also failed ({rollback})",
                    target.display()
                ),
            }),
        },
    }
}

fn expand_move_for_execution(
    item: &PlanItem,
    ctx: &ItemContext<'_>,
    source: &VPath,
    target: &VPath,
    kind: Option<MoveLeafKind>,
) -> Executed {
    let expansion = if let Some(kind) = kind {
        match check_move_leaf(ctx.provider, source, kind) {
            Ok(meta) => Ok(crate::plan::expand_move_leaf(
                ctx.provider,
                source,
                target,
                meta.size,
                kind,
            )),
            Err(error) => return move_before_mutation_failure(error),
        }
    } else {
        crate::plan::expand_move(ctx.provider, source, target)
    };
    match expansion {
        Ok(mut items) => {
            if item.has_named_target() {
                if let Err(error) = crate::plan::strict_targets(ctx.provider, &mut items) {
                    return Executed::RetryableFailed {
                        error: VfsError::InvalidInput {
                            message: error.to_string(),
                        },
                        proof: crate::RetryProof::BeforeMutation,
                    };
                }
            }
            Executed::Expanded(items)
        }
        // A derived alternative exists only in this attempt. Its
        // destination is not the durable plan item's target, so a
        // retry could select a different alternative after reopening.
        Err(errors) if target != item.target() => Executed::ScanFailed(errors),
        Err(errors) => Executed::RetryableScanFailed(errors),
    }
}

fn restore_failed_move_backup(
    ctx: &ItemContext<'_>,
    target: &VPath,
    stashed: bool,
) -> Result<(), VfsError> {
    if !stashed {
        return Ok(());
    }
    let backup = ctx
        .overwrite_backup
        .as_ref()
        .ok_or_else(|| VfsError::Other {
            message: "stashed move backup lost its exact ownership context".to_owned(),
        })?;
    ctx.provider
        .restore_undo_backup(target, backup.ownership.tag())
}

/// What running a whole plan produced.
#[derive(Debug, Default)]
pub struct RunReport {
    /// Items that did their work.
    pub done: u64,
    /// Items the policy deliberately left alone.
    pub skipped: u64,
    /// Bytes actually moved.
    pub bytes: u64,
    /// What failed, and where.
    pub failures: Vec<(VPath, VfsError)>,
    /// The collision that parked the run, if one did.
    pub parked: Option<(VPath, Collision)>,
    /// Semantic mutations returned by completed items, in completion order.
    pub mutations: Vec<ItemMutation>,
}

impl RunReport {
    /// True when every item did its work.
    pub fn is_clean(&self) -> bool {
        self.failures.is_empty() && self.skipped == 0 && self.parked.is_none()
    }
}

/// Run every item in order, sequentially, on this thread.
///
/// The simplest thing that can execute a plan, and the shape group 4 grows
/// threading, pause and cancel around. Kept as its own function afterwards
/// because a great many tests want a plan run to completion with nothing in
/// the way, and reaching for the queue to get that would make every one of
/// them a concurrency test by accident.
pub fn run_plan(items: &[PlanItem], ctx: &ItemContext<'_>) -> RunReport {
    let mut report = RunReport::default();
    let mut queue: Vec<PlanItem> = items.to_vec();
    let mut index = 0;
    let mut split_stream = None;

    while index < queue.len() {
        // A guarded item is the removal half of a cross-device move. It runs
        // only if nothing has failed *or been skipped* — a skip means the
        // destination kept content of its own, so removing the source would
        // lose the version the user actually had.
        if queue[index].is_guarded() && !(report.failures.is_empty() && report.skipped == 0) {
            report.skipped += 1;
            index += 1;
            continue;
        }
        // Pack members sharing one destination encode once and publish once.
        // Running them as independent executes would republish after each
        // member (torn archives) or require job-local scratch across items.
        if queue[index].action() == ItemAction::PackMember {
            let end = pack_batch_end(&queue, index);
            let batch = &queue[index..end];
            match execute_pack_members(batch, ctx, None, false) {
                Executed::Done { bytes, mutations } => {
                    report.done = report.done.saturating_add(batch.len() as u64);
                    report.bytes = report.bytes.saturating_add(bytes);
                    report.mutations.extend(mutations);
                    index = end;
                }
                Executed::Skipped | Executed::SkippedEncrypted => {
                    report.skipped = report.skipped.saturating_add(batch.len() as u64);
                    index = end;
                }
                Executed::Failed(err)
                | Executed::FailedWithKind { error: err, .. }
                | Executed::ConflictFailed(err)
                | Executed::RetryableFailed { error: err, .. }
                | Executed::RetryableVerifyBeside { error: err, .. } => {
                    report.failures.push((queue[index].target().clone(), err));
                    index = end;
                }
                Executed::FailedWithMutations { error, mutations } => {
                    report.failures.push((queue[index].target().clone(), error));
                    report.mutations.extend(mutations);
                    index = end;
                }
                Executed::ScanFailed(errors) | Executed::RetryableScanFailed(errors) => {
                    report
                        .failures
                        .extend(errors.into_iter().map(|e| (e.path, e.error)));
                    index = end;
                }
                Executed::Parked(collision) => {
                    report.parked = Some((queue[index].target().clone(), collision));
                    return report;
                }
                Executed::PackedWithEncryptedSkips {
                    bytes,
                    mutations,
                    skipped,
                } => {
                    let skipped = skipped.len() as u64;
                    report.done = report
                        .done
                        .saturating_add((batch.len() as u64).saturating_sub(skipped));
                    report.skipped = report.skipped.saturating_add(skipped);
                    report.bytes = report.bytes.saturating_add(bytes);
                    report.mutations.extend(mutations);
                    index = end;
                }
                Executed::Expanded(_) => {
                    report.failures.push((
                        queue[index].target().clone(),
                        VfsError::Other {
                            message: "pack must not expand into sub-items".to_owned(),
                        },
                    ));
                    index = end;
                }
                Executed::Interrupted => return report,
            }
            continue;
        }
        match flatten_execute(execute_item_with_split_stream(
            &queue[index],
            ctx,
            false,
            &mut split_stream,
            None,
        )) {
            Executed::Done { bytes, mutations }
            | Executed::PackedWithEncryptedSkips {
                bytes, mutations, ..
            } => {
                report.done += 1;
                report.bytes = report.bytes.saturating_add(bytes);
                report.mutations.extend(mutations);
                index += 1;
            }
            Executed::Skipped | Executed::SkippedEncrypted => {
                report.skipped += 1;
                index += 1;
            }
            Executed::Failed(err)
            | Executed::FailedWithKind { error: err, .. }
            | Executed::ConflictFailed(err)
            | Executed::RetryableFailed { error: err, .. }
            | Executed::RetryableVerifyBeside { error: err, .. } => {
                report.failures.push((queue[index].target().clone(), err));
                index += 1;
            }
            Executed::FailedWithMutations { error, mutations } => {
                report.failures.push((queue[index].target().clone(), error));
                report.mutations.extend(mutations);
                index += 1;
            }
            Executed::ScanFailed(errors) | Executed::RetryableScanFailed(errors) => {
                report
                    .failures
                    .extend(errors.into_iter().map(|e| (e.path, e.error)));
                index += 1;
            }
            Executed::Parked(collision) => {
                report.parked = Some((queue[index].target().clone(), collision));
                return report;
            }
            // Splice the expansion in where the move stood, so the items that
            // replace it run next and in order.
            Executed::Expanded(items) => {
                queue.splice(index..=index, items);
            }
            // `run_plan` has no control switch of its own, so this is only
            // reachable through a context the caller wired one into. Stopping
            // where it stopped is the honest answer; the engine, which owns
            // the switch, decides whether that is a pause or a cancel.
            Executed::Interrupted => return report,
        }
    }
    report
}

/// Bytes between within-item progress announcements.
///
/// One mebibyte: fine enough that a large copy visibly advances, coarse enough
/// that a 4 GB file produces four thousand announcements rather than sixty-five
/// thousand. Byte-driven, so the sequence is identical on a fast machine and a
/// slow one.
pub const PROGRESS_STEP: u64 = 1024 * 1024;

/// The sentinel `copy_bytes` returns when control asked it to stop.
///
/// A private marker rather than a public variant: nothing outside this module
/// should be able to construct "the user pressed pause" as a filesystem error,
/// and `execute_copy` turns it back into [`Executed::Interrupted`] before it
/// reaches anyone.
const INTERRUPTED: VfsError = VfsError::Other {
    message: String::new(),
};

fn is_interrupt(err: &VfsError) -> bool {
    matches!(err, VfsError::Other { message } if message.is_empty())
}

#[cfg(test)]
mod tests {

    #[test]
    fn review2_f_failed_reads_return_the_global_grant() {
        use std::time::{Duration, Instant};

        struct StationaryClock(Instant);
        impl crate::Clock for StationaryClock {
            fn now(&self) -> Instant {
                self.0
            }

            fn wait_for_transfer(&self, _: Instant, _: &mut dyn FnMut(Duration)) {
                panic!("a failed read drained the second worker's grant");
            }
        }

        struct BadRead(bool);
        impl quickthorn_vfs::ReadSource for BadRead {
            fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, VfsError> {
                if self.0 {
                    Ok(buf.len() + 1)
                } else {
                    Err(VfsError::Io {
                        message: "provider read failed".into(),
                    })
                }
            }
        }

        struct FullRead;
        impl quickthorn_vfs::ReadSource for FullRead {
            fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, VfsError> {
                buf.fill(42);
                Ok(buf.len())
            }
        }

        for over_count in [false, true] {
            let now = Instant::now();
            let clock: Arc<dyn crate::Clock> = Arc::new(StationaryClock(now));
            let global = GlobalRate::default();
            crate::rate_limiter::RateLimiter::set(
                &mut crate::engine::lock(&global),
                Some(crate::MIN_TRANSFER_SPEED_LIMIT),
                now,
            );
            let first = Control::default();
            let second = Control::default();
            first.bind_rate(&clock, &global, None);
            second.bind_rate(&clock, &global, None);
            let mut buffer = vec![0; CHUNK];
            assert!(read_transfer_chunk(&first, &mut BadRead(over_count), &mut buffer).is_err());
            assert_eq!(
                read_transfer_chunk(&second, &mut FullRead, &mut buffer),
                Ok(buffer.len())
            );
        }
    }

    use super::*;
    use quickthorn_platform::trash::FakeTrash;
    use quickthorn_testkit::FakeVfs;

    /// F25: a remove or trash in flight at recovery whose target is already
    /// gone is done, not a `NotFound` failure — and only when recovered.
    #[test]
    fn a_recovered_remove_or_trash_whose_target_is_gone_counts_as_done() {
        let vfs = FakeVfs::builder().build();
        let trash = FakeTrash::new();
        let ctx = ItemContext {
            provider: &vfs,
            policy: ConflictPolicy::Fail,
            control: Control::default(),
            progress: None,
            staging_tag: None,
            on_copy_path: None,
            force_generic_copy: false,
            require_copy_proof: false,
            fast_write: false,
            source_stays: false,
            trash: &trash,
            overwrite_backup: None,
        };
        let gone = VPath::parse("/gone.txt").expect("path");
        for item in [
            PlanItem::remove(gone.clone(), 1),
            PlanItem::trash(gone.clone()),
        ] {
            assert!(matches!(
                execute_item(&item, &ctx, true),
                Executed::Done { .. }
            ));
            assert!(matches!(
                execute_item(&item, &ctx, false),
                Executed::Failed(_)
            ));
        }
    }

    /// UX-03: an unprovable result's Undo reason is shown verbatim in the
    /// desktop tooltip, so it must not carry the internal path or Rust error
    /// text ("provider published /C/... without a strong mutation proof").
    #[test]
    fn unavailable_undo_reasons_are_short_and_carry_no_path_or_error_text() {
        let vfs = FakeVfs::builder().build();
        let trash = FakeTrash::new();
        let ctx = ItemContext {
            provider: &vfs,
            policy: ConflictPolicy::Fail,
            control: Control::default(),
            progress: None,
            staging_tag: None,
            on_copy_path: None,
            force_generic_copy: false,
            require_copy_proof: false,
            fast_write: false,
            source_stays: false,
            trash: &trash,
            overwrite_backup: None,
        };
        let target = VPath::parse("/C/Users/someone/new.txt").expect("path");
        let reasons: Vec<String> = [
            published_mutation(&ctx, &target, false, None),
            published_mutation(
                &ctx,
                &target,
                true,
                Some(MutationProof::new(1, [0; MutationProof::TOKEN_LEN])),
            ),
            created_or_unavailable(
                &target,
                Err(VfsError::Unsupported {
                    op: "capture_mutation_proof",
                }),
            ),
        ]
        .into_iter()
        .flatten()
        .map(|mutation| match mutation {
            ItemMutation::Irreversible { reason } => reason,
            other => panic!("expected an unavailable reason, got {other:?}"),
        })
        .collect();
        assert_eq!(reasons.len(), 3);
        for reason in reasons {
            assert!(reason.starts_with("Undo is unavailable"), "{reason}");
            assert!(reason.len() <= 90, "{reason}");
            assert!(!reason.contains("/C/"), "{reason}");
            assert!(!reason.contains("proof"), "{reason}");
            assert!(!reason.contains("capture_mutation_proof"), "{reason}");
        }
    }
}
