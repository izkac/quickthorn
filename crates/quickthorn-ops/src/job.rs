//! What a job is: what was asked for, how it should behave, and what it
//! turned into once scanned.
//!
//! Nothing here executes anything. The types in this module are the vocabulary
//! the rest of the crate speaks, and keeping them free of I/O is what lets the
//! pre-scan, the runner and the journal each be tested without the other two.

use quickthorn_api::{
    ConflictPolicy, ErrorPolicy, JobId, JobState, OpKind, ReadOnlyPolicy, TransferOperation,
};
use quickthorn_platform::edit_temp::StagedEditFile;
use quickthorn_platform::trash::TrashItemRef;

use crate::engine::WorkTotal;
use quickthorn_vfs::{FileType, VPath, VfsName};
use serde::{Deserialize, Serialize};

/// Where a [`JobRequest::TrashRestore`] restores its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrashRestoreDestination {
    /// Restore each item to its recorded original location.
    OriginalPath,
    /// Restore each item into a captured local folder.
    Folder(VPath),
}

/// What the user asked for, before anything looked at the filesystem.
///
/// One variant per thing a person can mean, rather than one generic
/// "operation" with optional fields: a move's destination is a *directory* to
/// move into, a rename's destination is the *new path* itself, and collapsing
/// the two would force every caller to synthesize the difference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobRequest {
    ElevatedRetry(Box<crate::ElevatedRequest>),
    CreateLinks {
        pairs: Vec<(VPath, VPath)>,
        kind: quickthorn_vfs::LinkKind,
        relative: bool,
    },
    /// Captured children of one directory. Names are shared with the capture;
    /// full paths and execution order are prepared on the job worker. Journal
    /// writers encode this as an ordinary Copy/Move request for compatibility.
    TransferChildren {
        operation: quickthorn_api::TransferOperation,
        parent: VPath,
        names: std::sync::Arc<[VfsName]>,
        destination: VPath,
    },
    /// Copy each source into `destination`, which must be a directory.
    Copy {
        sources: Vec<VPath>,
        destination: VPath,
    },
    /// Move each source into `destination`, which must be a directory.
    Move {
        sources: Vec<VPath>,
        destination: VPath,
    },
    /// Copy one source to an exact target, including its directory descendants.
    CopyTo {
        source: VPath,
        target: VPath,
    },
    /// Move one source to an exact target, retaining move queue/undo semantics.
    MoveTo {
        source: VPath,
        target: VPath,
    },
    /// Copy or move several sources, each to its own exact destination.
    TransferPairs {
        op: TransferOperation,
        pairs: Vec<(VPath, VPath)>,
    },
    /// Delete each target.
    ///
    /// `recursive` is the user's intent, not a per-call flag: the engine walks
    /// the tree itself and removes leaves first, because a single recursive
    /// provider call would report no progress and could not be cancelled
    /// partway. With `recursive` false, a populated directory is refused —
    /// caught during the scan, so the job fails before it removes anything.
    Delete {
        targets: Vec<VPath>,
        recursive: bool,
    },
    /// Delete captured children of one directory. Names are shared with the
    /// capture without materializing one full `VPath` per child at submit time.
    DeleteChildren {
        parent: VPath,
        names: std::sync::Arc<[VfsName]>,
        recursive: bool,
    },
    /// Move each target into the OS trash / recycle facility.
    ///
    /// Thin: one plan item per listed target — the platform trash port takes
    /// a directory as a unit, so the engine does not recurse. Execution goes
    /// through `quickthorn-platform`'s trash port when `to_os_path` works; otherwise
    /// (archives) it falls back to [`quickthorn_vfs::VfsProvider::delete`].
    Trash {
        targets: Vec<VPath>,
    },
    /// Move captured children of one directory into the OS trash without
    /// materializing one full `VPath` per child at submit time.
    TrashChildren {
        parent: VPath,
        names: std::sync::Arc<[VfsName]>,
    },
    /// Restore listed items from the OS trash through `quickthorn-platform`'s trash port.
    ///
    /// Thin: one plan item per item reference. Never calls `VfsProvider::delete`
    /// or `VfsProvider::rename`, and never overwrites an occupied destination.
    TrashRestore {
        items: Vec<TrashItemRef>,
        destination: TrashRestoreDestination,
    },
    /// Permanently purge listed items from the OS trash through `quickthorn-platform`'s
    /// trash port.
    ///
    /// Thin: one plan item per item reference. Never calls `VfsProvider::delete`
    /// or `VfsProvider::rename`.
    TrashPurge {
        items: Vec<TrashItemRef>,
    },
    /// Rename one entry in place, to a full destination path.
    Rename {
        from: VPath,
        to: VPath,
    },
    /// Rename many entries as one job: ordered `(from, to)` pairs.
    ///
    /// Planning expands each pair to [`ItemAction::MoveEntry`] items. When a
    /// destination is still occupied by a participant source, the plan parks
    /// sources under unique sibling temps (`.quickthorn-mr-<i>`) then moves to
    /// finals — still one job.
    MultiRename {
        pairs: Vec<(VPath, VPath)>,
    },
    /// Create one directory. Not recursive: the parent must exist, matching
    /// [`quickthorn_vfs::VfsProvider::mkdir`].
    Mkdir {
        path: VPath,
    },
    /// Create `path` together with the missing directories above it among
    /// its last `levels` segments — the folder path a user typed (`a/b/c`
    /// under the current folder is `levels: 3`). Ancestors above those levels
    /// are never created, so a missing current folder still fails exactly as
    /// [`Self::Mkdir`] does. Existing ancestors are kept as they are; only
    /// directories this job created are recorded for Undo.
    MkdirAll {
        path: VPath,
        levels: u32,
    },
    /// Create one empty regular file at `path`.
    ///
    /// Parent must already exist. Execution publishes through
    /// [`quickthorn_vfs::VfsProvider::write`] (task 1.2); until then the runner
    /// fails the item closed so a submitted job cannot silently succeed.
    CreateFile {
        path: VPath,
    },
    /// Atomically publish an editor's private local file to its VFS target.
    PublishLocalFile {
        /// Absent on replay: the journal records the target but not the staging file.
        source: Option<StagedEditFile>,
        target: VPath,
        /// Refuse to replace a target that no longer has these source bytes.
        expected_source_sha256: Option<String>,
        /// Bound the read used to check the original source before publication.
        max_source_bytes: Option<u64>,
    },
    /// Pack sources into a new archive at `destination`.
    ///
    /// `destination`'s extension selects ZIP, 7z, or plain or compressed tar.
    /// Unsupported extensions fail at scan before touching the destination.
    /// Directory sources expand recursively like copy. The runner
    /// batches [`ItemAction::PackMember`] items, encodes once, and publishes
    /// atomically at the destination.
    Pack {
        sources: Vec<VPath>,
        destination: VPath,
    },
    /// Extract archive members into an existing directory.
    Unpack {
        sources: Vec<VPath>,
        destination: VPath,
        each_to_separate_subdir: bool,
        preserve_paths: bool,
        filter: Option<String>,
    },
    /// Verify archive integrity without extracting any members.
    TestArchive {
        sources: Vec<VPath>,
    },
    /// Modify timestamps, Windows attributes, or POSIX permissions on each
    /// target, optionally walking real directories recursively (never
    /// following symlinks).
    ChangeAttributes {
        targets: Vec<VPath>,
        recursive: bool,
        attributes: quickthorn_vfs::SetAttributesRequest,
    },
    /// Split one regular file into fixed-size numbered parts (`<name>.001`, …)
    /// inside `destination_dir`, optionally writing a `.crc` or `.sha256`
    /// integrity manifest.
    SplitFile {
        source: VPath,
        destination_dir: VPath,
        part_size_bytes: u64,
        manifest: crate::SplitManifestKind,
    },
    /// Stream ordered split parts into one atomically published `destination`
    /// file, optionally verifying any companion `.crc` or `.sha256` manifest
    /// before publishing.
    CombineFiles {
        source: crate::CombineSource,
        destination: VPath,
        verify_manifest: bool,
    },
    /// One engine-owned reverse job for a consumed undo receipt.
    ///
    /// Callers create this only through `Engine::submit_undo`; carrying the
    /// source id makes the durable queue record self-describing.
    Undo {
        source_job_id: JobId,
    },
    /// One engine-owned forward job re-applying the most recently undone step.
    ///
    /// Callers create this only through `Engine::submit_redo`. `origin` is the
    /// undone operation's kind, which the redone step's new undo entry keeps.
    Redo {
        source_job_id: JobId,
        origin: crate::UndoOrigin,
    },
}

/// The History group for a request, independent of its execution outcome.
pub fn op_kind(request: &JobRequest) -> OpKind {
    match request {
        JobRequest::TransferChildren {
            operation: TransferOperation::Copy,
            ..
        }
        | JobRequest::Copy { .. }
        | JobRequest::CopyTo { .. }
        | JobRequest::TransferPairs {
            op: TransferOperation::Copy,
            ..
        } => OpKind::Copy,
        JobRequest::TransferChildren {
            operation: TransferOperation::Move,
            ..
        }
        | JobRequest::Move { .. }
        | JobRequest::MoveTo { .. }
        | JobRequest::TransferPairs {
            op: TransferOperation::Move,
            ..
        } => OpKind::Move,
        JobRequest::Delete { .. }
        | JobRequest::DeleteChildren { .. }
        | JobRequest::Trash { .. }
        | JobRequest::TrashChildren { .. }
        | JobRequest::TrashRestore { .. }
        | JobRequest::TrashPurge { .. } => OpKind::DeleteAndTrash,
        JobRequest::Rename { .. } | JobRequest::MultiRename { .. } => OpKind::Rename,
        JobRequest::CreateLinks { .. } => OpKind::CreateLinks,
        JobRequest::Mkdir { .. } | JobRequest::MkdirAll { .. } | JobRequest::CreateFile { .. } => {
            OpKind::NewFolder
        }
        JobRequest::ChangeAttributes { .. } => OpKind::Attributes,
        JobRequest::Pack { .. }
        | JobRequest::Unpack { .. }
        | JobRequest::TestArchive { .. }
        | JobRequest::SplitFile { .. }
        | JobRequest::CombineFiles { .. } => OpKind::Archive,
        JobRequest::ElevatedRetry(_)
        | JobRequest::Undo { .. }
        | JobRequest::Redo { .. }
        | JobRequest::PublishLocalFile { .. } => OpKind::Other,
    }
}

impl JobRequest {
    pub fn transfer_destination(&self) -> Option<&VPath> {
        match self {
            Self::TransferChildren { destination, .. }
            | Self::Copy { destination, .. }
            | Self::Move { destination, .. } => Some(destination),
            Self::CopyTo { target, .. } | Self::MoveTo { target, .. } => Some(target),
            _ => None,
        }
    }

    /// A short, stable label for logs, journal records and error messages.
    pub fn verb(&self) -> &'static str {
        match self {
            Self::TransferChildren {
                operation: quickthorn_api::TransferOperation::Copy,
                ..
            }
            | Self::TransferPairs {
                op: TransferOperation::Copy,
                ..
            } => "copy",
            Self::TransferChildren {
                operation: quickthorn_api::TransferOperation::Move,
                ..
            }
            | Self::TransferPairs {
                op: TransferOperation::Move,
                ..
            } => "move",
            Self::Copy { .. } | Self::CopyTo { .. } => "copy",
            Self::Move { .. } | Self::MoveTo { .. } => "move",
            Self::Delete { .. } | Self::DeleteChildren { .. } => "delete",
            Self::Trash { .. } | Self::TrashChildren { .. } => "trash",
            Self::TrashRestore { .. } => "trash-restore",
            Self::ElevatedRetry(_) => "retry-elevated",
            Self::TrashPurge { .. } => "trash-purge",
            Self::Rename { .. } => "rename",
            Self::MultiRename { .. } => "multi-rename",
            Self::Mkdir { .. } | Self::MkdirAll { .. } => "mkdir",
            Self::CreateLinks { .. } => "create-links",
            Self::CreateFile { .. } => "create-file",
            Self::PublishLocalFile { .. } => "publish-local-file",
            Self::Pack { .. } => "pack",
            Self::Unpack { .. } => "unpack",
            Self::TestArchive { .. } => "test-archive",
            Self::ChangeAttributes { .. } => "change-attributes",
            Self::SplitFile { .. } => "split-file",
            Self::CombineFiles { .. } => "combine-files",
            Self::Undo { .. } => "undo",
            Self::Redo { .. } => "redo",
        }
    }

    /// An engine-owned job that runs a reverse plan: undo or redo.
    pub(crate) fn is_reverse(&self) -> bool {
        matches!(self, Self::Undo { .. } | Self::Redo { .. })
    }

    pub(crate) fn has_exact_target(&self) -> bool {
        matches!(
            self,
            Self::CopyTo { .. } | Self::MoveTo { .. } | Self::TransferPairs { .. }
        )
    }
}

// `ConflictPolicy`, `ConflictDecision`, `ErrorPolicy` and `JobState` live in
// `quickthorn-api` and are re-exported from this crate's root.
//
// Shared rather than mirrored because they carry no engine internals — only
// the choices a caller makes and the states a caller reads — so a pair of
// parallel types would exist solely to be converted between. `SortKey` is
// mirrored instead, and the difference is instructive: `quickthorn-core` would have
// to take a serde dependency to share its version, while `quickthorn-ops` already
// has one for the journal.

/// Basename wildcard patterns using Find's matching rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferFilter {
    pub include: Vec<String>,
    pub exclude_files: Vec<String>,
    pub exclude_folders: Vec<String>,
    pub match_case: bool,
}

impl TransferFilter {
    /// Whether the scan should apply any basename patterns.
    pub fn is_active(&self) -> bool {
        !(self.include.is_empty()
            && self.exclude_files.is_empty()
            && self.exclude_folders.is_empty())
    }

    pub fn validate(&self) -> crate::Result<()> {
        for (field, patterns) in [
            ("include", &self.include),
            ("exclude_files", &self.exclude_files),
            ("exclude_folders", &self.exclude_folders),
        ] {
            if let Some(excess) = patterns.get(quickthorn_api::FIND_MAX_EXCLUDE_PATTERNS) {
                Self::validate_pattern(field, quickthorn_api::FIND_MAX_EXCLUDE_PATTERNS, excess)?;
            }
            for (index, pattern) in patterns.iter().enumerate() {
                Self::validate_pattern(field, index, pattern)?;
            }
        }
        Ok(())
    }

    /// Validate one entry before adding it to a typed filter.
    pub fn validate_pattern(field: &'static str, index: usize, pattern: &str) -> crate::Result<()> {
        use quickthorn_api::{FIND_EXCLUDE_PATTERN_MAX_BYTES, FIND_MAX_EXCLUDE_PATTERNS};

        let invalid = |reason| crate::OpsError::InvalidTransferPattern {
            field,
            index,
            reason,
        };
        if index >= FIND_MAX_EXCLUDE_PATTERNS {
            return Err(invalid("at most 64 patterns are allowed"));
        }
        if pattern.len() > FIND_EXCLUDE_PATTERN_MAX_BYTES {
            return Err(invalid("a pattern may contain at most 255 bytes"));
        }
        if pattern.trim().is_empty() {
            return Err(invalid("a pattern cannot be blank"));
        }
        if pattern.contains(['/', '\\', ';', '\0']) {
            return Err(invalid(
                "use one basename pattern without path separators, semicolons or NUL",
            ));
        }
        Ok(())
    }
}

/// Options shared by all copy and move requests (and opt-in fast write for unpack).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferOptions {
    pub filter: Option<TransferFilter>,
    pub verify: bool,
    /// Bytes per second. `None` turns off the per-job limit.
    pub speed_limit: Option<u64>,
    /// Opt-in fast write mode (ADR-0197): write brand-new unverified files
    /// directly without staging, rename, or per-file undo proofs. Overwrites
    /// and verified transfers always stay staged and atomic.
    #[serde(default)]
    pub fast_write: bool,
}

pub const MIN_TRANSFER_SPEED_LIMIT: u64 = 64 * 1024;
pub const MAX_TRANSFER_SPEED_LIMIT: u64 = 100 * 1024 * 1024 * 1024;

impl TransferOptions {
    pub fn validate(&self) -> crate::Result<()> {
        if let Some(filter) = &self.filter {
            filter.validate()?;
        }
        validate_transfer_speed_limit(self.speed_limit)
    }
}

/// Parse bytes per second with binary K/M/G suffixes, or an explicit off.
/// The inner option is the configured rate. The outer option reports whether the text parsed.
pub fn parse_transfer_speed_limit(value: &str) -> Option<Option<u64>> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("off") {
        return Some(None);
    }
    let (number, unit) = match value.as_bytes().last() {
        Some(b'K' | b'k') => (&value[..value.len() - 1], 1024),
        Some(b'M' | b'm') => (&value[..value.len() - 1], 1024 * 1024),
        Some(b'G' | b'g') => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|number| number.checked_mul(unit))
        .map(Some)
}

/// Validate a per-job or global limit in bytes per second.
pub fn validate_transfer_speed_limit(rate: Option<u64>) -> crate::Result<()> {
    if let Some(limit) = rate {
        if !(MIN_TRANSFER_SPEED_LIMIT..=MAX_TRANSFER_SPEED_LIMIT).contains(&limit) {
            return Err(crate::OpsError::InvalidTransferSpeedLimit { limit });
        }
    }
    Ok(())
}

/// A submitted job: what was asked for, and how it should behave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobSpec {
    pub request: JobRequest,
    pub conflict_policy: ConflictPolicy,
    pub error_policy: ErrorPolicy,
    /// The original job whose failures this submission retries.
    pub retry_of: Option<JobId>,
    pub transfer_options: TransferOptions,
    /// AES-256 pack intent. The value indicates whether to encrypt names.
    pub pack_encryption: Option<bool>,
    /// Pack without compressing.
    pub pack_no_compression: bool,
    /// What a permanent delete does with an item it may not remove because it
    /// is read-only. Only `Delete` and `DeleteChildren` items consult it.
    pub read_only_policy: ReadOnlyPolicy,
}

impl JobSpec {
    /// A spec with the caller's conflict policy and the default error policy.
    pub fn new(request: JobRequest, conflict_policy: ConflictPolicy) -> Self {
        Self {
            request,
            conflict_policy,
            error_policy: ErrorPolicy::default(),
            retry_of: None,
            transfer_options: TransferOptions::default(),
            pack_encryption: None,
            pack_no_compression: false,
            read_only_policy: ReadOnlyPolicy::default(),
        }
    }

    /// Override the read-only policy of a permanent delete.
    pub fn with_read_only_policy(mut self, policy: ReadOnlyPolicy) -> Self {
        self.read_only_policy = policy;
        self
    }

    /// Override the error policy.
    pub fn with_error_policy(mut self, policy: ErrorPolicy) -> Self {
        self.error_policy = policy;
        self
    }

    pub fn with_transfer_options(mut self, options: TransferOptions) -> Self {
        self.transfer_options = options;
        self
    }
}

/// What one item of a plan does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemAction {
    CreateLink {
        kind: quickthorn_vfs::LinkKind,
        relative: bool,
    },
    /// Create a directory at the target, which must not already exist.
    ///
    /// What an explicit "new directory" means: a user who types a name that is
    /// already taken wants to be told, not quietly handed the existing one.
    CreateDir,
    /// Make sure the target *is* a directory, creating it if it is not there.
    ///
    /// What reproducing a tree means. Copying `src/` into a destination that
    /// already holds `src/` merges into it — no data is lost by a directory
    /// that already exists, and every file landing inside still gets its own
    /// collision check. An existing **file** at the target is still a
    /// conflict, because that one cannot be satisfied without destroying
    /// something.
    ///
    /// Split from [`Self::CreateDir`] rather than decided by a flag: the two
    /// make different promises about what the target may already be, and a
    /// boolean would have to be read back to the caller's intent at every
    /// site that consumed it.
    EnsureDir,
    /// Copy the source's bytes to the target.
    CopyFile,
    /// Move the source to the target — by rename where the provider can, by
    /// copy-then-delete where it cannot.
    MoveEntry,
    /// Remove the target. Emitted after everything beneath it, so a directory
    /// is always empty by the time its own item runs.
    Remove,
    /// Move the target into the OS trash. No byte progress — item counts
    /// drive the strip. Distinct from [`Self::Remove`]: trash must never
    /// call [`quickthorn_vfs::VfsProvider::delete`].
    Trash,
    /// Restore one trash item through the platform trash port (no overwrite).
    TrashRestore,
    /// Permanently purge one trash item through the platform trash port.
    TrashPurge,
    /// Create an empty regular file at the target, which must not already
    /// exist under Fail policy. Eventual execute publishes via
    /// [`quickthorn_vfs::VfsProvider::write`] (task 1.2).
    CreateFile,
    /// Stream a private OS file to an atomically published VFS target.
    PublishLocalFile,
    /// Include one source file as a member of a pack job's destination archive.
    ///
    /// `source` is the file to read; `target` is the destination archive path.
    /// Progress is member bytes. Consecutive PackMember items that share a
    /// target are encoded together and published once (cancel before publish
    /// leaves the destination untouched).
    PackMember,
    /// Stream one archive's members through integrity checks.
    TestArchive,
    /// Report a locked archive whose members could not be enumerated.
    SkipEncryptedArchive,
    /// Apply a tri-state [`quickthorn_vfs::SetAttributesRequest`] patch to `target`.
    SetAttributes,
    /// Stream one planned byte range (`offset..offset + length`) from `source`
    /// into a single numbered split part at `target`.
    SplitPart,
    /// Publish the companion `.crc` or `.sha256` integrity manifest for a split
    /// job at `target`.
    SplitManifest,
    /// Stream ordered parts into one atomically published destination file.
    CombineFiles,
    /// Remove an empty source directory after a filtered move. A directory
    /// with remaining entries is a successful no-op.
    RemoveEmptySourceDir,
}

impl ItemAction {
    /// Whether this action reads from a source entry.
    pub fn has_source(self) -> bool {
        matches!(
            self,
            Self::CreateLink { .. }
                | Self::CopyFile
                | Self::MoveEntry
                | Self::PackMember
                | Self::SplitPart
                | Self::SplitManifest
                | Self::CombineFiles
        )
    }

    /// Whether this action puts a directory at its target.
    pub fn makes_directory(self) -> bool {
        matches!(self, Self::CreateDir | Self::EnsureDir)
    }
}

/// An entry already present where an item's target would land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collision {
    /// What kind of entry is in the way — a caller resolving the conflict
    /// needs it, because replacing a file and replacing a directory are not
    /// the same decision.
    pub existing: FileType,
    /// Its size, for a frontend that wants to show what is about to be lost.
    pub size: u64,
    /// Facts observed by the worker for this exact question, absent on old journals.
    pub observed: Option<Box<quickthorn_api::CollisionFacts>>,
    pub incoming: Option<Box<quickthorn_api::CollisionFacts>>,
}

/// The collision a job is parked on, with both sides of the conflict named.
///
/// `source` is absent for actions that have no source (mkdir). Frontends that
/// show an Ask card need both paths when present — destination alone is not
/// enough to confirm which entry is colliding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParkedConflict {
    /// The plan item's source path, when the action has one.
    pub source: Option<String>,
    /// Where the job wanted to write.
    pub target: String,
    pub collision: Collision,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrashRestorePayload {
    pub item: TrashItemRef,
    pub destination_dir: Option<VPath>,
    pub file_name: Option<VfsName>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TrashPurgePayload {
    pub item: TrashItemRef,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalFilePayload {
    pub source: StagedEditFile,
    pub expected_source_sha256: Option<String>,
    pub max_source_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ItemPayload {
    LocalFile(LocalFilePayload),
    Attributes(quickthorn_vfs::SetAttributesRequest),
    SplitPart(crate::split_combine::SplitPartPayload),
    SplitManifest(crate::split_combine::SplitManifestPayload),
    Combine(crate::split_combine::CombineItemPayload),
    TrashRestore(TrashRestorePayload),
    TrashPurge(TrashPurgePayload),
    MoveSourceTarget(VPath),
}

/// One unit of work, and the unit at which progress and checkpoints happen.
///
/// Constructed through the associated functions rather than field-by-field, so
/// that "a `CreateDir` with a source" and "a `CopyFile` without one" are
/// unrepresentable instead of merely wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    action: ItemAction,
    source: Option<VPath>,
    target: VPath,
    bytes: u64,
    collision: Option<Collision>,
    guarded: bool,
    /// Known at scan time for [`ItemAction::Remove`] (the delete walk) and
    /// [`ItemAction::MoveEntry`] (`scan_move`/the `Rename` request arm) —
    /// both already have `Metadata::is_dir`/`FileType` in hand for their
    /// target before the item is built. Meaningless for every other action;
    /// never read except through [`Self::is_directory_step`].
    is_dir: bool,
    /// A supplied name must not silently merge into an existing directory.
    named_target: bool,
    expected_source_kind: Option<MoveLeafKind>,
    /// Action-specific payload for [`ItemAction::SetAttributes`],
    /// [`ItemAction::SplitFile`], and [`ItemAction::CombineFiles`].
    payload: Option<Box<ItemPayload>>,
}

/// The kind selected by a filtered move. A link's target can change
/// independently of the link itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MoveLeafKind {
    File,
    Symlink,
}

impl MoveLeafKind {
    pub(crate) fn from_file_type(file_type: FileType) -> Option<Self> {
        match file_type {
            FileType::File => Some(Self::File),
            FileType::Symlink { .. } => Some(Self::Symlink),
            FileType::Dir => None,
        }
    }
}

impl PlanItem {
    pub fn create_link(
        source: VPath,
        target: VPath,
        kind: quickthorn_vfs::LinkKind,
        relative: bool,
    ) -> Self {
        Self {
            action: ItemAction::CreateLink { kind, relative },
            source: Some(source),
            ..Self::create_file(target)
        }
    }

    /// Create a directory at `target`, which must not already exist.
    pub fn create_dir(target: VPath) -> Self {
        Self {
            action: ItemAction::CreateDir,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Make sure `target` is a directory, tolerating one that already is.
    pub fn ensure_dir(target: VPath) -> Self {
        Self {
            action: ItemAction::EnsureDir,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Give the folder this item creates the permissions of the one it copies.
    ///
    /// The owner keeps full access, or the copy could not be filled.
    // ponytail: a folder its owner may not write stays writable in the copy;
    // restoring that bit needs a step after the folder's last child.
    pub(crate) fn with_folder_mode(mut self, mode: Option<u32>) -> Self {
        self.payload = mode.map(|mode| {
            Box::new(ItemPayload::Attributes(
                quickthorn_vfs::SetAttributesRequest {
                    posix_mode: Some(mode & 0o777 | 0o700),
                    ..Default::default()
                },
            ))
        });
        self
    }

    /// Copy `source` to `target`, `bytes` long.
    pub fn copy_file(source: VPath, target: VPath, bytes: u64) -> Self {
        Self {
            action: ItemAction::CopyFile,
            source: Some(source),
            target,
            bytes,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Move `source` to `target`.
    ///
    /// `bytes` is the entry's own size, which for a directory is not the size
    /// of its contents: a move is planned shallowly because it may well be a
    /// rename, and walking a hundred thousand entries to discover that they
    /// are about to move three bytes sideways would cost more than the move.
    /// A move that falls back to copy-then-delete expands into a sub-plan when
    /// it does so.
    pub fn move_entry(source: VPath, target: VPath, bytes: u64) -> Self {
        Self {
            action: ItemAction::MoveEntry,
            source: Some(source),
            target,
            bytes,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    pub(crate) fn with_expected_source_kind(mut self, kind: Option<MoveLeafKind>) -> Self {
        self.expected_source_kind = kind;
        self
    }

    pub(crate) fn expected_source_kind(&self) -> Option<MoveLeafKind> {
        self.expected_source_kind
    }

    pub(crate) fn with_move_destination(mut self, destination: VPath) -> Self {
        self.payload = Some(Box::new(ItemPayload::MoveSourceTarget(destination)));
        self
    }

    pub(crate) fn move_destination(&self) -> Option<&VPath> {
        match self.payload.as_deref() {
            Some(ItemPayload::MoveSourceTarget(dest)) => Some(dest),
            _ => None,
        }
    }

    /// Remove `target`.
    pub fn remove(target: VPath, bytes: u64) -> Self {
        Self {
            action: ItemAction::Remove,
            source: None,
            target,
            bytes,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    pub(crate) fn remove_empty_source_dir(target: VPath) -> Self {
        let mut item = Self::remove(target, 0).as_directory();
        item.action = ItemAction::RemoveEmptySourceDir;
        item
    }

    /// Move `target` into the OS trash. Always zero *byte progress* — trash
    /// moves an entry, it does not stream content — and the item's own size
    /// is genuinely not known: `plan::scan_trash` reads the target's
    /// metadata only to prove it exists and keeps no size, and a trash item
    /// takes a directory as a single unit, whose own entry size says nothing
    /// about what it holds. So this `0` is a sentinel for "no byte
    /// contribution", never a measured size — [`Self::known_bytes`] is what
    /// reports that difference honestly to anything that *displays* a size.
    pub fn trash(target: VPath) -> Self {
        Self {
            action: ItemAction::Trash,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Restore one item from the OS trash through the platform trash port.
    pub fn trash_restore(
        item: TrashItemRef,
        destination_dir: Option<VPath>,
        file_name: Option<VfsName>,
        target: VPath,
    ) -> Self {
        Self {
            action: ItemAction::TrashRestore,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: file_name.is_some(),
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::TrashRestore(TrashRestorePayload {
                item,
                destination_dir,
                file_name,
            }))),
        }
    }

    /// Permanently purge one item from the OS trash through the platform trash port.
    pub fn trash_purge(item: TrashItemRef, target: VPath) -> Self {
        Self {
            action: ItemAction::TrashPurge,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::TrashPurge(TrashPurgePayload {
                item,
            }))),
        }
    }

    /// Fail-closed placeholder for a malformed trash-restore item without payload.
    /// Keeps `ItemAction::TrashRestore` so the runner refuses it instead of
    /// ever falling back to another action.
    pub(crate) fn invalid_trash_restore(target: VPath) -> Self {
        Self {
            action: ItemAction::TrashRestore,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Fail-closed placeholder for a malformed trash-purge item without payload.
    pub(crate) fn invalid_trash_purge(target: VPath) -> Self {
        Self {
            action: ItemAction::TrashPurge,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    /// Create an empty regular file at `target`. Always zero bytes — the
    /// published file has no content to report as progress.
    pub fn create_file(target: VPath) -> Self {
        Self {
            action: ItemAction::CreateFile,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    pub(crate) fn publish_local_file(
        target: VPath,
        local: Option<LocalFilePayload>,
        bytes: u64,
    ) -> Self {
        let mut item = Self::create_file(target);
        item.action = ItemAction::PublishLocalFile;
        item.bytes = bytes;
        item.payload = local.map(|local| Box::new(ItemPayload::LocalFile(local)));
        item
    }

    pub(crate) fn local_file(&self) -> Option<&LocalFilePayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::LocalFile(local)) => Some(local),
            _ => None,
        }
    }

    /// Pack `source`'s bytes into the archive at `target` (`bytes` long).
    pub fn pack_member(source: VPath, target: VPath, bytes: u64) -> Self {
        Self {
            action: ItemAction::PackMember,
            source: Some(source),
            target,
            bytes,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: None,
        }
    }

    pub(crate) fn test_archive(path: VPath) -> Self {
        let mut item = Self::create_file(path);
        item.action = ItemAction::TestArchive;
        item
    }

    pub(crate) fn skip_encrypted_archive(path: VPath) -> Self {
        let mut item = Self::create_file(path);
        item.action = ItemAction::SkipEncryptedArchive;
        item
    }

    /// Apply a tri-state attribute patch to `target`.
    pub fn set_attributes(target: VPath, attributes: quickthorn_vfs::SetAttributesRequest) -> Self {
        Self {
            action: ItemAction::SetAttributes,
            source: None,
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::Attributes(attributes))),
        }
    }

    /// Stream one planned byte range (`offset..offset + length`) from `source`
    /// into a single split part at `target`.
    pub fn split_part(
        source: VPath,
        target: VPath,
        offset: u64,
        length: u64,
        manifest: crate::SplitManifestKind,
    ) -> Self {
        Self {
            action: ItemAction::SplitPart,
            source: Some(source),
            target,
            bytes: length,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::SplitPart(
                crate::split_combine::SplitPartPayload {
                    offset,
                    length,
                    manifest,
                },
            ))),
        }
    }

    /// Publish the companion `.crc` or `.sha256` manifest for `source` at `target`.
    pub fn split_manifest(
        source: VPath,
        target: VPath,
        kind: crate::SplitManifestKind,
        source_name: String,
        expected_size: u64,
        source_proof: Option<quickthorn_vfs::MutationProof>,
    ) -> Self {
        Self {
            action: ItemAction::SplitManifest,
            source: Some(source),
            target,
            bytes: 0,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::SplitManifest(
                crate::split_combine::SplitManifestPayload {
                    kind,
                    source_name,
                    expected_size,
                    source_proof,
                },
            ))),
        }
    }

    /// Combine ordered `parts` (`bytes` total) atomically into `destination`.
    pub fn combine_files(
        parts: Vec<VPath>,
        destination: VPath,
        verify_manifest: bool,
        bytes: u64,
    ) -> Self {
        let first_source = parts.first().cloned();
        Self {
            action: ItemAction::CombineFiles,
            source: first_source,
            target: destination,
            bytes,
            collision: None,
            guarded: false,
            is_dir: false,
            named_target: false,
            expected_source_kind: None,
            payload: Some(Box::new(ItemPayload::Combine(
                crate::split_combine::CombineItemPayload {
                    parts,
                    verify_manifest,
                },
            ))),
        }
    }

    /// Attribute patch carried by [`ItemAction::SetAttributes`], or the
    /// permissions of a copied folder, if any.
    pub fn attributes(&self) -> Option<quickthorn_vfs::SetAttributesRequest> {
        match self.payload.as_deref() {
            Some(ItemPayload::Attributes(attrs)) => Some(*attrs),
            _ => None,
        }
    }

    pub(crate) fn split_part_payload(&self) -> Option<crate::split_combine::SplitPartPayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::SplitPart(payload)) => Some(*payload),
            _ => None,
        }
    }

    pub(crate) fn split_manifest_payload(
        &self,
    ) -> Option<&crate::split_combine::SplitManifestPayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::SplitManifest(payload)) => Some(payload),
            _ => None,
        }
    }

    pub(crate) fn combine_payload(&self) -> Option<&crate::split_combine::CombineItemPayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::Combine(payload)) => Some(payload),
            _ => None,
        }
    }

    pub(crate) fn trash_restore_payload(&self) -> Option<&TrashRestorePayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::TrashRestore(payload)) => Some(payload),
            _ => None,
        }
    }

    pub(crate) fn trash_purge_payload(&self) -> Option<&TrashPurgePayload> {
        match self.payload.as_deref() {
            Some(ItemPayload::TrashPurge(payload)) => Some(payload),
            _ => None,
        }
    }

    /// Do this only if nothing in the job has failed or been skipped yet.
    ///
    /// Exists for one case, and that case is a data-loss bug caught by the
    /// test written to catch it: a cross-device move expands into copies
    /// followed by removals, and under the default continue-past-errors policy
    /// the removals ran even when their copies had not. The source of a file
    /// that failed to copy was deleted anyway.
    ///
    /// Deliberately coarse — it asks about the *job*, not about this item's
    /// own counterpart. A finer dependency would be more precise and would
    /// have to be right; this errs toward keeping a source that did not need
    /// keeping, which is the direction a file manager should err in.
    pub fn guarded(mut self) -> Self {
        self.guarded = true;
        self
    }

    /// Whether this item is conditional on a clean run so far.
    pub fn is_guarded(&self) -> bool {
        self.guarded
    }

    /// Record that the scan already knows this item's target (a `Remove`) or
    /// source (a `MoveEntry`) is a directory.
    ///
    /// Meaningless on any other action — nothing reads the flag except
    /// [`Self::is_directory_step`], and only `Remove`/`MoveEntry` scan sites
    /// ever call this.
    pub fn as_directory(mut self) -> Self {
        self.is_dir = true;
        self
    }

    /// Whether this item's own entry is a directory rather than a file —
    /// action-agnostic, so it answers the same question for a directory
    /// `Remove` and a directory `MoveEntry`/`Rename` alike.
    ///
    /// A directory-shaped step is a plan item, but it is never a *copied*,
    /// *moved* or *removed file* for [`crate::FileOutcomes`]' purposes — the
    /// same exclusion `ItemAction::makes_directory` already gives the create
    /// side. Only ever `true` where a scan site explicitly bound real
    /// directory metadata via [`Self::as_directory`]; every other item
    /// (including every non-`Remove`/`MoveEntry` action) reads `false`.
    pub fn is_directory_step(&self) -> bool {
        self.is_dir
    }

    /// Record that something already exists where this item would land.
    pub fn with_collision(mut self, collision: Collision) -> Self {
        self.set_collision(collision);
        self
    }

    pub(crate) fn set_collision(&mut self, collision: Collision) {
        self.collision = Some(collision);
    }

    pub fn action(&self) -> ItemAction {
        self.action
    }

    /// The entry this item reads from, for the actions that have one.
    pub fn source(&self) -> Option<&VPath> {
        self.source.as_ref()
    }

    /// Where the item's effect lands: the path created, written or removed.
    pub fn target(&self) -> &VPath {
        &self.target
    }

    pub(crate) fn has_named_target(&self) -> bool {
        self.named_target
    }

    pub(crate) fn strict_target(&mut self) {
        if matches!(
            self.action,
            ItemAction::Remove
                | ItemAction::RemoveEmptySourceDir
                | ItemAction::Trash
                | ItemAction::TrashPurge
        ) {
            return;
        }
        self.named_target = true;
        if self.action == ItemAction::EnsureDir {
            self.action = ItemAction::CreateDir;
        }
    }

    /// The item's contribution to the job's byte total.
    ///
    /// Not the same question as [`Self::known_bytes`]: every item must
    /// contribute *some* number here, so an action with no byte progress
    /// contributes a real `0` — which is correct for a total and wrong for a
    /// displayed size.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The item's own size as a reportable fact, or [`WorkTotal::Unknown`]
    /// when the plan never learned one.
    ///
    /// [`Self::bytes`] cannot answer this: its `0` means two different
    /// things. For [`ItemAction::CreateFile`] it is a real measurement — the
    /// published file genuinely has no content — while for
    /// [`ItemAction::Trash`] it is the sentinel [`Self::trash`] documents,
    /// so a trashed 4 MB file and a trashed empty one are indistinguishable
    /// through it. Any surface that *shows* a size (task 9.3's
    /// `FileOutcomeRow`, and the current-item track beside it) must read it
    /// here instead, so an unknown size renders as unknown rather than as a
    /// confident `0 B` about a file that has real content.
    pub fn known_bytes(&self) -> WorkTotal {
        match self.action {
            ItemAction::Trash
            | ItemAction::TrashRestore
            | ItemAction::TrashPurge
            | ItemAction::TestArchive
            | ItemAction::SkipEncryptedArchive
            | ItemAction::SetAttributes => WorkTotal::Unknown,
            _ => WorkTotal::Known(self.bytes),
        }
    }

    /// Whether this moves a folder onto one that has its name already.
    pub(crate) fn merges_folder(&self) -> bool {
        self.action == ItemAction::MoveEntry
            && self.is_dir
            && self
                .collision
                .as_ref()
                .is_some_and(|found| matches!(found.existing, FileType::Dir))
    }

    /// What the scan found already occupying [`Self::target`], if anything.
    ///
    /// Advisory, never authoritative: the filesystem moves between the scan
    /// and the write, so the runner checks again. A `None` here does not
    /// promise the target is free, and that is the whole reason the check is
    /// repeated rather than cached.
    pub fn collision(&self) -> Option<&Collision> {
        self.collision.as_ref()
    }
}

/// Retarget one collision and its destination subtree. Sources and
/// guarded source cleanup paths retain their original meaning. Replay uses the
/// same transformation as the live decision boundary.
pub(crate) fn apply_named_target(items: &mut [PlanItem], index: usize, target: VPath) {
    let Some(item) = items.get_mut(index) else {
        return;
    };
    let previous = item.target.clone();
    let directory = item.action.makes_directory() || item.is_dir;
    let pack = item.action == ItemAction::PackMember;
    item.target = target.clone();
    item.collision = None;
    item.named_target = true;
    if let Some(ItemPayload::TrashRestore(payload)) = item.payload.as_deref_mut() {
        payload.file_name = target.segments().last().cloned();
    }
    if item.action == ItemAction::EnsureDir {
        // Ordinary copy roots may merge. An explicitly chosen name may not.
        item.action = ItemAction::CreateDir;
    }
    for child in &mut items[index + 1..] {
        if matches!(
            child.action,
            ItemAction::Remove | ItemAction::RemoveEmptySourceDir | ItemAction::Trash
        ) {
            // Expanded move cleanup addresses sources, never destinations,
            // though a guarded move removal records its paired destination for
            // cross-volume undo; retarget that paired destination if it matched.
            if let Some(ItemPayload::MoveSourceTarget(dest)) = child.payload.as_deref_mut() {
                if *dest == previous {
                    *dest = target.clone();
                } else if directory
                    && dest.segments().starts_with(previous.segments())
                    && dest.segments().len() > previous.segments().len()
                {
                    let mut segments = target.segments().to_vec();
                    segments.extend_from_slice(&dest.segments()[previous.segments().len()..]);
                    *dest = VPath::from_segments(segments);
                }
            }
            if directory {
                continue;
            }
        }
        // A later copy root at this path (or one of its ancestors) starts a
        // different selected tree. Within this tree, siblings can appear
        // between a directory's create step and its descendants.
        if directory
            && child.action.makes_directory()
            && previous.segments().starts_with(child.target.segments())
        {
            break;
        }
        let suffix = if pack && child.target == previous {
            &[][..]
        } else if directory
            && child.target.segments().starts_with(previous.segments())
            && child.target.segments().len() > previous.segments().len()
        {
            &child.target.segments()[previous.segments().len()..]
        } else if pack || !directory {
            break;
        } else {
            continue;
        };
        let mut segments = target.segments().to_vec();
        segments.extend_from_slice(suffix);
        child.target = VPath::from_segments(segments);
        child.collision = None;
        child.named_target = true;
    }
}

/// Something the scan could not read, recorded rather than raised.
///
/// One unreadable subdirectory must not abort planning the other four hundred
/// entries — but it must not vanish either, or a job would silently copy less
/// than it was asked to and report success.
#[derive(Debug, Clone)]
pub struct ScanError {
    pub path: VPath,
    pub error: quickthorn_vfs::VfsError,
}

/// Everything a job will do, in the order it will do it.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    items: Vec<PlanItem>,
    scan_errors: Vec<ScanError>,
    filter_counts: Option<FilterCounts>,
}

/// Entries observed and left out by a transfer filter. Pruned directories
/// are counted without enumerating their contents.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterCounts {
    pub files_excluded: u64,
    pub folders_pruned: u64,
    pub folders_not_created: u64,
}

impl Plan {
    pub fn new(items: Vec<PlanItem>, scan_errors: Vec<ScanError>) -> Self {
        Self {
            items,
            scan_errors,
            filter_counts: None,
        }
    }

    pub(crate) fn with_filter_counts(mut self, counts: FilterCounts) -> Self {
        self.filter_counts = Some(counts);
        self
    }

    pub(crate) fn record_encrypted_scan_skips(
        &mut self,
        skipped: impl Fn(&quickthorn_vfs::VfsError) -> bool,
    ) {
        self.scan_errors.retain(|entry| {
            if skipped(&entry.error) {
                self.items
                    .push(PlanItem::skip_encrypted_archive(entry.path.clone()));
                false
            } else {
                true
            }
        });
    }

    pub fn filter_counts(&self) -> Option<FilterCounts> {
        self.filter_counts
    }

    pub fn items(&self) -> &[PlanItem] {
        &self.items
    }

    /// Move the plan's items out without cloning.
    pub(crate) fn take_items(&mut self) -> Vec<PlanItem> {
        std::mem::take(&mut self.items)
    }

    /// What the scan could not read. Non-empty means the job will do less than
    /// was asked, and the caller is entitled to know before it starts.
    pub fn scan_errors(&self) -> &[ScanError] {
        &self.scan_errors
    }

    pub fn item_count(&self) -> u64 {
        self.items.len() as u64
    }

    /// Total bytes the plan expects to move.
    ///
    /// Saturating rather than wrapping: a sum that silently wrapped would make
    /// a progress bar run backwards, and the arithmetic is not worth a panic
    /// in a crate that denies them.
    pub fn total_bytes(&self) -> u64 {
        self.items
            .iter()
            .fold(0u64, |sum, item| sum.saturating_add(item.bytes))
    }

    /// Items whose target was already occupied when the scan ran.
    pub fn collisions(&self) -> impl Iterator<Item = &PlanItem> {
        self.items.iter().filter(|item| item.collision.is_some())
    }
}

/// A job as the queue holds it.
#[derive(Debug, Clone)]
pub struct Job {
    pub id: JobId,
    pub spec: JobSpec,
    pub plan: Plan,
    pub state: JobState,
}

pub(crate) fn valid_transfer_leaf(raw: &std::ffi::OsStr) -> bool {
    !raw.is_empty()
        && raw != "."
        && raw != ".."
        && !raw.as_encoded_bytes().contains(&0)
        && !raw.as_encoded_bytes().contains(&b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("valid test path")
    }

    /// The asymmetry between the two policies, pinned so that adding a
    /// `Default` for `ConflictPolicy` later has to delete this test and say
    /// why.
    #[test]
    fn only_the_error_policy_has_a_default() {
        assert_eq!(ErrorPolicy::default(), ErrorPolicy::Continue);
        let spec = JobSpec::new(JobRequest::Mkdir { path: vp("/d") }, ConflictPolicy::Fail);
        assert_eq!(spec.error_policy, ErrorPolicy::Continue);
        assert_eq!(spec.conflict_policy, ConflictPolicy::Fail);
    }

    #[test]
    fn the_error_policy_is_overridable_on_the_spec() {
        let spec = JobSpec::new(JobRequest::Mkdir { path: vp("/d") }, ConflictPolicy::Ask)
            .with_error_policy(ErrorPolicy::Stop);
        assert_eq!(spec.error_policy, ErrorPolicy::Stop);
    }

    #[test]
    fn every_request_names_itself() {
        let requests = [
            JobRequest::Copy {
                sources: vec![vp("/a")],
                destination: vp("/b"),
            },
            JobRequest::Move {
                sources: vec![vp("/a")],
                destination: vp("/b"),
            },
            JobRequest::Delete {
                targets: vec![vp("/a")],
                recursive: true,
            },
            JobRequest::Rename {
                from: vp("/a"),
                to: vp("/b"),
            },
            JobRequest::MultiRename {
                pairs: vec![(vp("/a"), vp("/b"))],
            },
            JobRequest::Mkdir { path: vp("/a") },
            JobRequest::CreateFile { path: vp("/a") },
            JobRequest::Trash {
                targets: vec![vp("/a")],
            },
            JobRequest::Pack {
                sources: vec![vp("/a")],
                destination: vp("/b.zip"),
            },
        ];
        let verbs: Vec<_> = requests.iter().map(JobRequest::verb).collect();
        assert_eq!(
            verbs,
            vec![
                "copy",
                "move",
                "delete",
                "rename",
                "multi-rename",
                "mkdir",
                "create-file",
                "trash",
                "pack"
            ]
        );
    }

    #[test]
    fn only_source_bearing_actions_report_a_source() {
        assert!(!ItemAction::CreateDir.has_source());
        assert!(!ItemAction::EnsureDir.has_source());
        assert!(!ItemAction::CreateFile.has_source());
        assert!(ItemAction::CopyFile.has_source());
        assert!(ItemAction::MoveEntry.has_source());
        assert!(ItemAction::PackMember.has_source());
        assert!(!ItemAction::Remove.has_source());
        assert!(!ItemAction::Trash.has_source());
    }

    #[test]
    fn a_trash_plan_item_carries_no_byte_progress() {
        let item = PlanItem::trash(vp("/a"));
        assert_eq!(item.action(), ItemAction::Trash);
        assert_eq!(item.bytes(), 0);
        assert!(item.source().is_none());
        assert_eq!(item.target().display(), "/a");
    }

    /// The two zeroes `bytes()` reports are not the same claim: a trashed
    /// file's size was never learned, an empty created file's really is zero.
    #[test]
    fn only_a_trash_items_zero_is_a_sentinel_for_an_unknown_size() {
        assert_eq!(PlanItem::trash(vp("/a")).bytes(), 0);
        assert_eq!(PlanItem::create_file(vp("/a.txt")).bytes(), 0);
        assert_eq!(PlanItem::trash(vp("/a")).known_bytes(), WorkTotal::Unknown);
        assert_eq!(
            PlanItem::create_file(vp("/a.txt")).known_bytes(),
            WorkTotal::Known(0),
            "an empty published file's zero is a real measurement"
        );
        assert_eq!(
            PlanItem::remove(vp("/a"), 10).known_bytes(),
            WorkTotal::Known(10),
            "the delete walk read this size from real metadata"
        );
    }

    #[test]
    fn a_create_file_plan_item_carries_no_byte_progress() {
        let item = PlanItem::create_file(vp("/a.txt"));
        assert_eq!(item.action(), ItemAction::CreateFile);
        assert_eq!(item.bytes(), 0);
        assert!(item.source().is_none());
        assert_eq!(item.target().display(), "/a.txt");
        assert!(!item.action().makes_directory());
    }

    /// The constructors are the only way to build an item, so this holds by
    /// construction — which is the point of asserting it once here rather than
    /// trusting every future call site.
    #[test]
    fn a_constructed_item_agrees_with_its_own_action_about_having_a_source() {
        let items = [
            PlanItem::create_dir(vp("/d")),
            PlanItem::ensure_dir(vp("/d")),
            PlanItem::create_file(vp("/a.txt")),
            PlanItem::copy_file(vp("/a"), vp("/b"), 10),
            PlanItem::move_entry(vp("/a"), vp("/b"), 10),
            PlanItem::pack_member(vp("/a"), vp("/b.zip"), 10),
            PlanItem::remove(vp("/a"), 10),
            PlanItem::trash(vp("/a")),
        ];
        for item in &items {
            assert_eq!(
                item.source().is_some(),
                item.action().has_source(),
                "{:?} disagrees with its action about carrying a source",
                item.action()
            );
        }
    }

    #[test]
    fn a_plan_sums_its_bytes_and_counts_its_items() {
        let plan = Plan::new(
            vec![
                PlanItem::create_dir(vp("/d")),
                PlanItem::copy_file(vp("/a"), vp("/d/a"), 100),
                PlanItem::copy_file(vp("/b"), vp("/d/b"), 250),
            ],
            Vec::new(),
        );
        assert_eq!(plan.item_count(), 3);
        assert_eq!(plan.total_bytes(), 350);
    }

    /// A file manager copies files larger than any plausible sum, and a
    /// progress total that wrapped would run backwards rather than fail.
    #[test]
    fn a_byte_total_that_would_overflow_saturates_instead_of_wrapping() {
        let plan = Plan::new(
            vec![
                PlanItem::copy_file(vp("/a"), vp("/x"), u64::MAX),
                PlanItem::copy_file(vp("/b"), vp("/y"), 4096),
            ],
            Vec::new(),
        );
        assert_eq!(plan.total_bytes(), u64::MAX);
    }

    #[test]
    fn a_plan_reports_only_the_items_that_collided() {
        let collision = Collision {
            existing: FileType::File,
            size: 7,
            incoming: None,
            observed: None,
        };
        let plan = Plan::new(
            vec![
                PlanItem::copy_file(vp("/a"), vp("/d/a"), 1),
                PlanItem::copy_file(vp("/b"), vp("/d/b"), 1).with_collision(collision.clone()),
            ],
            Vec::new(),
        );
        let names: Vec<String> = plan.collisions().map(|i| i.target().display()).collect();
        assert_eq!(names, vec!["/d/b".to_owned()]);
        assert_eq!(
            plan.items()[1].collision(),
            Some(&collision),
            "the collision must carry what is in the way, not merely that something is"
        );
    }
}
