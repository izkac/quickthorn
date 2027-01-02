//! Typed core errors — fallible paths never panic.

use quickthorn_vfs::{VPathError, VfsError};
use thiserror::Error;

/// Errors from quickthorn-core operations (listing engine, …).
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CoreError {
    #[error(transparent)]
    FileColors(#[from] crate::file_colors::FileColorError),
    #[error("No file colour rules store is configured")]
    FileColorStoreMissing,
    #[error("{reason}")]
    Managed {
        reason: String,
        setting: Option<String>,
        fix: Option<String>,
    },
    #[error("Confirm {pattern}. This command runs outside Quickthorn Undo.")]
    CmdlineConfirmation { pattern: &'static str },
    #[error("The folder {path} has no local shell path")]
    CmdlineNoLocalFolder { path: String },
    #[error("{}", .0.diagnosis())]
    CmdlineShellNotFound(#[from] quickthorn_platform::shell::ShellNotFound),
    #[error("Shell could not start or finish: {reason}")]
    CmdlineShellFailed { reason: String },
    #[error("Five commands are already running")]
    CmdlineTooManyRuns,
    #[error("Folder not found: {target}")]
    CmdlineNotFound { target: String },
    #[error("Command run {} is no longer available", run.get())]
    CmdlineRunNotFound { run: quickthorn_api::CmdlineRunId },
    #[error("{reason}")]
    CmdlineInsert {
        cause: quickthorn_api::CmdlineInsertProblem,
        reason: String,
    },
    #[error("Could not save command history: {reason}")]
    CmdlineHistoryIo { reason: String },

    /// The required system index cannot search a submitted root.
    #[error("the system index cannot search {root_path}: {detail}", root_path = .root.path)]
    FindIndexUnavailable {
        root: Box<quickthorn_api::FindRoot>,
        reason: quickthorn_api::FindIndexFallbackReason,
        detail: String,
    },

    /// Safe typed favorites import/export failure from shared dispatch.
    #[error("favorites import/export failed: {error:?}")]
    FavoritesInterchange {
        error: Box<quickthorn_api::FavoritesInterchangeError>,
    },
    /// A file-only action or query targeted a catalogue or Trash tab.
    #[error("this action requires a file route")]
    NotFileRoute,
    /// `file.trash` (`F8`/`Delete`) was invoked on a Trash route.
    #[error("items in Trash are already in the trash; use Shift+Delete to delete permanently")]
    AlreadyInTrash,
    /// A Trash action's capture no longer matches the tab's current inventory or selection.
    #[error("the Trash inventory or selection changed; refresh and try again")]
    StaleInventory,
    /// `trash.empty` refused because the retained Trash inventory is truncated.
    #[error(
        "cannot empty Trash while truncated ({retained} of {total_seen} items loaded); delete specific items instead"
    )]
    InventoryTruncated { retained: usize, total_seen: u64 },
    /// `trash.restore_to` targeted a destination that does not resolve to a local OS path.
    #[error("destination `{target}` is not a local folder; Trash items can only be restored to local folders")]
    DestinationNotLocal { target: String },
    /// The current platform does not support in-Quickthorn Trash enumeration or restore.
    #[error("{reason}")]
    TrashUnsupported { reason: String },
    /// Task 2.1 (`workspace-network-recovery`): a file-only action, cursor/
    /// selection query, or destination resolution targeted a tab whose
    /// route is [`quickthorn_api::PaneRoute::Unavailable`] — a known remote
    /// destination that cannot currently be listed. Distinct from
    /// [`Self::NotFileRoute`] (a catalogue route, never remote): this names
    /// a genuine remote endpoint, so the choke point refuses instead of
    /// resolving stale intent against unrelated local data (the F70 hazard
    /// class this state must not widen).
    #[error("the remote route `{target}` is unavailable: {cause:?}")]
    UnavailableRoute {
        /// Why the destination cannot currently be listed.
        cause: quickthorn_api::UnavailableCause,
        /// The destination VPath the caller tried to act on.
        target: String,
    },
    /// Failure originating in the VFS provider.
    #[error(transparent)]
    Vfs(#[from] VfsError),
    /// A wire-level path (`quickthorn_api::VPathRepr`) failed to parse as a
    /// [`quickthorn_vfs::VPath`] (`crate::dispatch`'s `Command::Navigate` handler).
    #[error(transparent)]
    Path(#[from] VPathError),
    /// Task 7.1 dispatch: a [`crate::Query::ListWindow`]'s `tab` names no
    /// tab currently open in the [`crate::workspace::Workspace`] it was
    /// dispatched against — closed since the caller last queried
    /// `Query::Workspace`, or never valid.
    ///
    /// [`crate::Query::ListWindow`]: quickthorn_api::Query::ListWindow
    #[error("no tab is open with id `{0}`")]
    UnknownTab(u64),
    /// Task 3.2: [`crate::Registry::dispatch`] was given an id with no
    /// registered [`crate::CommandMeta`] — no handler runs.
    #[error("no command is registered under id `{0}`")]
    UnknownCommand(String),
    /// Task 3.2/3.5: `id` names a registered [`crate::CommandMeta`] but no
    /// handler has been attached yet ([`crate::Registry::attach_handler`]).
    /// This is the Phase-2A deferral made observable as a typed error
    /// rather than a silent no-op: the navigation/selection ids this change
    /// registers are metadata only, their handlers land in groups 5/6.
    #[error("command `{0}` is registered but has no handler attached")]
    CommandNotWired(String),
    #[error("Open the folder in a pane before running this file command")]
    FileCommandInFolderTree,
    #[error("Close Find results before switching this pane to a folder tree")]
    FolderTreeOverFindResults,
    /// Task 3.2: the arguments given to [`crate::Registry::dispatch`]
    /// failed to deserialize into the handler's registered argument type —
    /// the handler never ran.
    #[error("invalid arguments for command `{id}`: {message}")]
    InvalidArguments {
        /// The command whose arguments were rejected.
        id: String,
        /// Human-readable detail from the failed deserialization.
        message: String,
    },
    /// [`crate::Registry::register_meta`] was called twice for the same
    /// [`crate::CommandId`] — a catalog-construction bug, not a runtime
    /// condition a caller can trigger through normal dispatch.
    #[error("command `{0}` is already registered")]
    DuplicateCommand(String),
    /// Task 4.2: a single key chord string didn't parse — an unrecognized
    /// modifier or key name. Raised directly by [`crate::keymap::Chord`]'s
    /// `FromStr` (e.g. building the default map from catalog strings), and
    /// wrapped with binding-position context as
    /// [`CoreError::KeymapChord`] by the TOML loader.
    #[error("invalid key chord `{chord}`: {reason}")]
    InvalidChord {
        /// The chord text that failed to parse.
        chord: String,
        /// Human-readable reason (unknown modifier, unrecognized key name,
        /// empty chord, …).
        reason: String,
    },
    /// Task 4.1: a TOML keymap document itself isn't valid TOML for the
    /// keymap schema (`[[binding]]` tables of `chord`/`command`/`args`).
    #[error("keymap TOML could not be parsed: {0}")]
    KeymapSyntax(String),
    /// Task 4.1: a keymap binding's `chord` field failed to parse — the
    /// keymap spec's "an unparseable chord fails loading, identifying the
    /// chord and its location" scenario. `binding` is the 1-based position
    /// of the offending `[[binding]]` entry.
    #[error("keymap binding #{binding} has an unparseable chord `{chord}`: {reason}")]
    KeymapChord {
        /// 1-based position of the offending binding in the TOML document.
        binding: usize,
        /// The chord text that failed to parse.
        chord: String,
        /// Human-readable reason, from the underlying chord parse failure.
        reason: String,
    },
    /// Task 4.1: a keymap binding names a command id that isn't registered
    /// in the catalog it was validated against — the keymap spec's "a
    /// binding naming an unregistered command id fails loading, naming the
    /// offending binding" scenario.
    #[error("keymap binding #{binding} (chord `{chord}`) targets unknown command `{command}`")]
    KeymapUnknownCommand {
        /// 1-based position of the offending binding in the TOML document.
        binding: usize,
        /// The chord text of the offending binding.
        chord: String,
        /// The unregistered command id it named.
        command: String,
    },
    /// Task 5.6: [`crate::workspace::Workspace`] refused to close the last
    /// remaining tab in a pane column — the workspace-session spec's "closing
    /// the last tab in a column MUST be refused with a typed error" scenario.
    /// The column (and its one remaining tab) is left completely untouched.
    #[error("cannot close the last remaining tab in the {side} column")]
    LastTabInColumn {
        /// Which column (`"left"`/`"right"`) refused the close.
        side: &'static str,
    },
    /// UX-31: a locked tab refuses to close until it is unlocked.
    #[error("the tab is locked in the {side} column; unlock it to close it")]
    TabLocked {
        /// Which column (`"left"`/`"right"`) holds the locked tab.
        side: &'static str,
    },
    /// Task 5.6: a tab index passed to a pane column's tab-lifecycle
    /// operation (`close`/`set_active`) names no tab currently open in that
    /// column.
    #[error("tab index {index} is out of range for the {side} column ({count} tab(s) open)")]
    TabIndexOutOfRange {
        /// Which column (`"left"`/`"right"`) the index was checked against.
        side: &'static str,
        /// The out-of-range index that was requested.
        index: usize,
        /// How many tabs the column actually has.
        count: usize,
    },
    /// Task 5.9: `hotlist.go` named an entry that was never added via
    /// `hotlist.add` (or added under a different label).
    #[error("no hotlist entry named `{0}`")]
    UnknownHotlistEntry(String),
    /// The hotlist TOML document is malformed or violates its schema.
    #[error("hotlist file `{path}` could not be parsed: {reason}")]
    HotlistSyntax {
        /// File that failed parsing or validation.
        path: String,
        /// Parser or validation detail.
        reason: String,
    },
    /// The hotlist file declares a schema version this build cannot read.
    #[error("hotlist file declares unsupported version {found} (this build supports version {supported})")]
    HotlistUnsupportedVersion {
        /// Version found in the file.
        found: u64,
        /// Version supported by this build.
        supported: u32,
    },
    /// Reading, writing, resolving, or attaching the hotlist store failed.
    #[error("hotlist store I/O error at `{path}`: {reason}")]
    HotlistIo {
        /// Path or logical store target that failed.
        path: String,
        /// I/O or missing-store detail.
        reason: String,
    },
    #[error(transparent)]
    Favorite(crate::FavoriteError),
    #[error("Dynamic favorite target: {error:?}")]
    DynamicTarget {
        error: Box<quickthorn_api::DynamicTargetError>,
    },
    #[error("Alias path refused: {0:?}")]
    AliasPath(Box<quickthorn_api::AliasPathError>),
    #[error("The captured folder tab closed, moved, or navigated. Open Favorites again.")]
    FolderTargetStale,
    #[error("Project place component `{segment}` is a link or not a directory")]
    ProjectPlaceLinkRefused { segment: String },
    #[error("The project place is no longer offered. Open Favorites again.")]
    ProjectPlaceStale,
    #[error("Project places are disabled by navigation.project_places")]
    ProjectPlacesDisabled,
    #[error("Project places are not supported on this route")]
    ProjectPlacesUnsupportedRoute,
    /// Pair activation refused before any pane changed (favorite-places).
    #[error("Pair `{id}` cannot open: {reason}")]
    PairSideInvalid {
        id: String,
        sides: Vec<quickthorn_api::PairSide>,
        dynamic_errors: Vec<quickthorn_api::DynamicPairSideError>,
        reason: String,
    },
    #[error("The pair's resolved destinations changed. Review the new destinations.")]
    PairResolutionChanged {
        resolutions: Box<quickthorn_api::DynamicPairResolutions>,
    },
    /// Pick-only resolution of a pair needs `side`.
    #[error("Choose a side of pair `{id}`: left {left}, right {right}")]
    PairSideRequired {
        id: String,
        left: String,
        right: String,
    },
    #[error("Group `{group_id}` has {eligible} folders to open; at most {limit} open at once")]
    GroupExceedsTabLimit {
        group_id: String,
        eligible: u64,
        limit: u64,
    },
    #[error("Group `{group_id}` has no folder favorites to open as tabs")]
    GroupEmpty { group_id: String },
    /// Open group as tabs where no entry opened, was reused or was accepted;
    /// nothing changed (favorite-places).
    #[error("No folder of group `{group_id}` could be opened")]
    GroupNothingOpened {
        group_id: String,
        detail: Box<quickthorn_api::GroupNothingOpened>,
    },
    #[error("Nothing to undo: no pair or group opening is recorded")]
    NothingToUndoOpen,
    /// A saved-search operation was refused or failed — see
    /// [`crate::SavedSearchError`] for each case. Nothing was written.
    #[error(transparent)]
    SavedSearch(#[from] crate::SavedSearchError),
    /// `Query::RecentSearch` named an index past the end of the
    /// recent-searches history (`len` entries).
    #[error("no recent search at index {index} (the history holds {len})")]
    UnknownRecentSearch {
        /// The index as given.
        index: u32,
        /// Entries the history holds.
        len: usize,
    },
    /// `locations.open` named an id that is not in the current locations
    /// registry (drive cache mapping). The pane path is left unchanged.
    #[error("no location is registered under id `{0}`")]
    UnknownLocation(String),
    /// An open addressed by host/share resolved to more than one mounted
    /// instance. Core never picks one: the caller must open a concrete
    /// `location_id` from `candidates`.
    #[error(
        "share `{share}` on `{host}` is mounted {} times; choose one mount and open it by location id",
        candidates.len()
    )]
    AmbiguousMount {
        /// Requested SMB server.
        host: String,
        /// Requested share name.
        share: String,
        /// Every listed mount instance, with the details a chooser needs.
        candidates: Vec<quickthorn_api::CatalogueMount>,
    },
    /// `locations.connect` had no explicit password and no keychain entry.
    #[error("no credential found for SFTP account `{0}`")]
    CredentialMissing(String),
    /// Group 5 follow-up (cursor movement): `cursor.to` named a row index
    /// that isn't in the active tab's active view right now — rejected
    /// rather than silently clamped, per the workspace-session spec's
    /// cursor-movement addendum. Relative movement (`cursor.up`/`down`/
    /// `first`/`last`/`page_up`/`page_down`) never raises this: it clamps
    /// to the nearest in-range row instead, since it has no caller-supplied
    /// target to have gotten wrong.
    #[error("cursor index {index} is out of range for the active view ({total} row(s))")]
    CursorIndexOutOfRange {
        /// The out-of-range index `cursor.to` was asked to move to.
        index: u64,
        /// How many rows the active view actually has right now.
        total: u64,
    },
    /// `cursor.to` carried the generation of a previously rendered listing,
    /// but the active tab has changed since then. Refused before resolving
    /// the numeric index so it cannot silently name another entry.
    #[error("cursor listing generation mismatch: expected {expected}, actual {actual}")]
    CursorGenerationMismatch {
        /// Generation rendered by the caller.
        expected: u64,
        /// Generation active when core checked the command.
        actual: u64,
    },
    /// A context-menu prepare/validate named a replaced listing, a changed
    /// selection, or a token that is no longer current.
    #[error("the context-menu target or selection is no longer current")]
    ContextScopeStale,
    #[error("recorded transfer exceeds the {field} limit ({max}); choose a smaller batch or use ordinary F5/F6")]
    TransferCaptureLimit { field: String, max: u64 },
    #[error("a transfer request already owns the captured sources; finish or cancel it first")]
    TransferCaptureBusy,
    #[error("cannot record transfer sources: {reason}")]
    TransferSourceInvalid { reason: String },
    /// `file.rename` was handed a destination basename that cannot name one
    /// entry: empty, whitespace-only, containing a path separator, or one of
    /// the `.`/`..` traversal segments.
    ///
    /// A *name* is what the wire type carries and what the inline editor
    /// collects; nothing upstream of the operation engine validates one
    /// ([`quickthorn_vfs::VfsName`] is a deliberate pass-through `OsString`
    /// wrapper), so the refusal lives here rather than in a provider that
    /// would otherwise try to create a path nothing can open. Classifies as
    /// [`quickthorn_api::ApiErrorKind::InvalidPath`], the kind that already means
    /// "the path syntax is wrong" — the actionable field carries the
    /// offending name back to the editor.
    #[error("`{name}` is not a usable file name")]
    InvalidName {
        /// The refused basename, verbatim.
        name: String,
    },
    /// `file.mkdir` was handed a folder name or relative folder path
    /// (`a/b/c`, `a\b\c`) it cannot create: absolute, a `.`/`..` segment,
    /// an empty segment or a NUL byte. `problem` is the user-facing reason.
    /// Classifies as [`quickthorn_api::ApiErrorKind::InvalidPath`].
    #[error("`{path}` is not a usable folder path: {problem}")]
    InvalidFolderPath {
        /// The refused input, verbatim.
        path: String,
        /// Why, in words the New folder dialog shows.
        problem: &'static str,
    },
    /// `crate::dispatch::handle_query` was given a workspace-scoped query
    /// (`Query::ListWindow`/`Query::Workspace`/`Query::Hotlist`/
    /// `Query::Locations`/`Query::TabHistory`) with no live `Workspace` —
    /// `Query::Commands`/`Query::ResolveChord` need none (registry metadata
    /// and chord resolution depend on neither), so `handle_query` accepts
    /// `workspace: None` for those; every other query requires one.
    #[error("this query requires a live workspace, but none was provided")]
    NoWorkspace,
    /// A suggestion command ran while no suggestions store is active.
    /// Nothing was read or written.
    #[error("folder suggestions store is inactive")]
    SuggestionsStoreInactive,
    /// Forget was given a path that is not a local folder. Nothing was written.
    #[error("the folder is not a local path")]
    SuggestionsInvalidPath,
    /// An exclusion pattern was refused. Nothing was written.
    #[error("exclusion pattern `{entry}` is not valid")]
    SuggestionsInvalidPattern {
        /// The refused pattern.
        entry: String,
    },
    /// The exclusion list cannot take another pattern. Nothing was written.
    #[error("the exclusion list is limited to {max} patterns")]
    SuggestionsExclusionLimit {
        /// Most patterns a list may hold.
        max: u32,
    },
    /// The suggestions store lock was not acquired. Both copies keep their records.
    #[error("another process holds the suggestions store lock")]
    SuggestionsLockBusy,
    /// Reading or writing the suggestions file failed. The previous file is unchanged.
    #[error("could not update suggestions file {path}: {message}")]
    SuggestionsIo {
        /// Suggestions file that could not be updated.
        path: String,
        /// Operating-system or encode error.
        message: String,
    },
    /// A job command or query arrived at a workspace with no operation engine
    /// attached.
    ///
    /// Refused explicitly rather than accepted and dropped: a caller that
    /// submitted a copy and got `Ok` back would have every reason to believe
    /// files were moving.
    #[error("no operation engine is attached to this workspace")]
    NoEngine,
    /// A file operation was dispatched with nothing selected and nothing
    /// under the cursor.
    ///
    /// Refused rather than treated as "everything in this directory": a copy
    /// that quietly meant the whole tree is a mistake nobody recovers from.
    #[error("nothing is selected and no entry is under the cursor")]
    NothingChosen,
    /// The operation engine refused the request.
    #[error("operation engine: {0}")]
    Ops(String),
    #[error("{reason}")]
    Transfer {
        kind: Box<quickthorn_api::ApiErrorKind>,
        reason: String,
        target: Option<String>,
    },
    /// `select.restore_previous` (change `pane-operation-reconciliation`,
    /// `selection-model`'s "Previous copy selection can be explicitly
    /// restored") found nothing it could safely restore: no snapshot exists
    /// for this tab, navigation or a rescan invalidated the one it had, or
    /// none of its captured sources can still be verified against the
    /// current listing.
    ///
    /// Classifies as its own [`quickthorn_api::ApiErrorKind::RestoreUnavailable`]
    /// (task 2.4). It no longer borrows the GENERIC refusal kind
    /// [`quickthorn_api::ApiErrorKind::InvalidArguments`] — the command takes no
    /// arguments, so nothing about the caller's request was wrong.
    ///
    /// Deliberately not [`quickthorn_api::ApiErrorKind::ContextScopeStale`], which
    /// was the first attempt: that kind means "a context-menu scope token no
    /// longer matches", and its recovery is to re-prepare that scope — an
    /// action with nothing to do with restoring marks. Borrowing a *specific*
    /// kind that means something else is worse than a generic one, because a
    /// frontend branching on it does the wrong thing silently.
    ///
    /// A frontend should not normally reach this at all: it reads
    /// [`quickthorn_api::SelectionSummary::restore_previous_available`] and offers
    /// the action only when that is true. This is the refusal for the race
    /// between the two, and for callers that never ask.
    #[error("no previous selection can be restored: {0}")]
    RestoreUnavailable(String),
    /// Task 3.1 (`workspace-operations-redesign`): a job-addressed
    /// observation query/command (`Query::TransferDetail`/
    /// `FileOutcomeWindow`, `Command::AcknowledgeIssues`) named a `JobId` no
    /// job currently holds.
    ///
    /// Distinct from [`Self::Ops`], which `Query::JobErrors` still uses for
    /// the identical situation — that arm predates this variant and is kept
    /// byte-identical for compatibility (`quickthorn_api::dispatch`'s "no such
    /// job" arm). Every new job-addressed variant this task adds uses this
    /// typed refusal instead, so a frontend can branch on `kind` rather than
    /// parsing `reason` for "no such job".
    #[error("no such job: {0}")]
    UnknownJob(quickthorn_api::JobId),
    /// A reveal could not reach the folder that holds the item: its provider
    /// failed, or no mount covers it. Neither pane was changed.
    #[error("{location} is unavailable: {reason}")]
    RevealUnavailable {
        /// The folder that could not be reached.
        location: String,
        /// What the provider answered.
        reason: String,
    },
    /// `queue.reveal` asked for a side the job does not have.
    #[error("this job has no {which}")]
    NothingToReveal {
        /// `source` or `destination`.
        which: &'static str,
    },
    /// A bounded row window (`Query::QueueWindow`/`Query::FileOutcomeWindow`)
    /// was asked for more than [`quickthorn_api::MAX_ROW_WINDOW_LEN`] rows.
    /// Refused at the API boundary before the engine is ever asked —
    /// frontend-api spec: "reject oversize requests with typed errors"
    /// (never silently clamp a caller down to fewer rows than it asked for).
    #[error("row window length {requested} exceeds the maximum of {max}")]
    WindowLenExceeded {
        /// The `len` the caller actually asked for.
        requested: u32,
        /// The largest `len` this window accepts.
        max: u32,
    },
    /// No global undo slot is armed, or the prior slot was already spent.
    #[error("there is no ready operation to undo")]
    UndoEmpty,
    /// Another mutating job prevents global undo from running now.
    #[error("file work is still active; wait for it to finish before undo")]
    UndoBusy,
    /// The latest operation has no complete safe inverse.
    #[error("undo is unavailable: {0}")]
    UndoUnsupported(String),
    /// Filesystem state changed or collided with a recorded undo precondition.
    #[error("undo refused because filesystem state changed: {reason}")]
    UndoStaleState {
        /// Affected path when the provider or trash port supplied one.
        target: Option<String>,
        /// Typed preflight refusal rendered for a person.
        reason: String,
    },
    /// The redo stack is empty: nothing was undone, or a new operation
    /// cleared it.
    #[error("there is no undone operation to redo")]
    RedoEmpty,
    /// Another mutating job prevents global redo from running now.
    #[error("file work is still active; wait for it to finish before redo")]
    RedoBusy,
    /// The last undone operation has no safe forward replay.
    #[error("redo is unavailable: {0}")]
    RedoUnsupported(String),
    /// Filesystem state changed or collided with a recorded redo precondition.
    #[error("redo refused because filesystem state changed: {reason}")]
    RedoStaleState {
        /// Affected path when the provider or trash port supplied one.
        target: Option<String>,
        /// Typed preflight refusal rendered for a person.
        reason: String,
    },
    /// A recursive `find` walk stopped making progress for longer than its
    /// [`crate::ListingDeadlinePolicy::hard_deadline`]. Directory listing
    /// itself never raises this: elapsed time alone never fails a listing
    /// (see the listing session's `apply_deadlines` docs) — only `find`
    /// retains a no-progress hard deadline.
    #[error("listing timed out before enumeration finished")]
    ListingTimeout,
    /// Connections TOML could not be parsed for the saved-connection schema.
    #[error("connections TOML could not be parsed: {0}")]
    ConnectionsSyntax(String),
    /// A connections store nickname was not found (delete/get/connect).
    #[error("no saved connection named `{0}`")]
    ConnectionsNotFound(String),
    /// A connections record id was not found (`connections.update` /
    /// `connections.rename` / `connections.forget`). Distinct from
    /// [`Self::ConnectionsNotFound`], which names the legacy nickname key:
    /// the mutating commands address the stable opaque record id, so their
    /// not-found message must say so and must not send the caller looking for
    /// a nickname that may never have existed.
    #[error("no saved connection with id `{0}`")]
    ConnectionsIdNotFound(String),
    /// A create/update/rename would install a nickname that another record
    /// already owns. Distinct from [`Self::ConnectionsSyntax`] — which is a
    /// parse failure — so callers can tell a user-visible naming conflict
    /// from a damaged store.
    #[error("saved connection nickname `{0}` is already used by another record")]
    ConnectionsNicknameTaken(String),
    /// A saved connection used a kind other than the supported set (`sftp`, `smb`).
    #[error("unsupported connection kind `{kind}` (supported kinds are `sftp` and `smb`)")]
    ConnectionsKind {
        /// The unsupported kind string from the store or save request.
        kind: String,
    },
    /// Reading or writing the connections file (or resolving its default path)
    /// failed for an I/O reason other than "file missing" on list.
    #[error("connections store I/O error: {0}")]
    ConnectionsIo(String),
    /// Every connection-attempt admission slot is taken by work still in
    /// flight, so this begin is refused.
    ///
    /// Its own variant rather than the [`Self::InvalidArguments`] text this
    /// used to be: the caller's arguments were fine, the registry was full, and
    /// a frontend must branch on the condition (wait for one to finish) instead
    /// of matching a message. In-flight attempts are never evicted to make
    /// room.
    #[error("at most {limit} connection attempts can be pending at once; wait for one to finish")]
    ConnectionAttemptBusy {
        /// The cap that was reached ([`crate::workspace::MAX_PENDING_ATTEMPTS`]).
        limit: usize,
    },
    /// A different, incompatible mutation of one endpoint is already in
    /// flight, so this begin is refused rather than overlapped.
    ///
    /// Distinct from [`Self::ConnectionAttemptBusy`]: the registry is not full,
    /// this endpoint is serialized. `endpoint` names the identity already being
    /// mutated, so a frontend can say what to wait for instead of reporting a
    /// slot count that was never reached.
    #[error(
        "endpoint {endpoint} already has a connection attempt in flight; wait for it to finish"
    )]
    ConnectionAttemptEndpointBusy {
        /// The endpoint identity already being mutated.
        endpoint: String,
    },
    /// An addressed connection attempt is neither pending nor retained.
    ///
    /// Distinct from [`Self::InvalidArguments`]: the request shape was fine,
    /// the id simply names no live attempt.
    #[error("no connection attempt is recorded under id {attempt}")]
    ConnectionAttemptNotFound {
        /// The unknown attempt id.
        attempt: u64,
    },
    /// One connection attempt already serves its full subscriber complement.
    #[error("connection attempt {attempt} already serves {limit} subscribers")]
    ConnectionAttemptSubscriberLimit {
        /// The attempt that is full.
        attempt: u64,
        /// The cap that was reached
        /// ([`crate::workspace::MAX_ATTEMPT_SUBSCRIBERS`]).
        limit: usize,
    },
    /// A connection-attempt query asked for more rows than
    /// [`crate::workspace::MAX_ATTEMPT_WINDOW`].
    #[error("connection-attempt window {requested} exceeds the maximum of {max}")]
    ConnectionAttemptWindowTooLarge {
        /// What the caller asked for.
        requested: usize,
        /// The largest accepted request.
        max: usize,
    },
    /// The operating system refused the connection-attempt worker thread.
    #[error("could not start the connection worker: {reason}")]
    ConnectionAttemptWorkerSpawn {
        /// The operating system's own refusal text.
        reason: String,
    },
    /// `find.cancel` / `find.jump` / `find.feed_to_listbox` with no active
    /// [`crate::FindSession`] on the workspace.
    #[error("no find session is active")]
    NoFindSession,
    /// `Query::FindStatus` named a find session a newer `find.start`
    /// replaced — refused so the answer never describes another search.
    #[error("find session {expected} was replaced by session {actual}")]
    StaleFindSession {
        /// Session the caller named.
        expected: u64,
        /// Session active when core answered.
        actual: u64,
    },
    /// `Query::FindResults` pinned a result-view generation that a
    /// `find.refine` or a live read has since moved past.
    #[error("find result view {expected} was replaced by view {actual}")]
    StaleFindView {
        /// View generation the caller named.
        expected: u64,
        /// The view's generation when core answered.
        actual: u64,
    },
    /// `find.jump` named a hit index outside the current results.
    #[error("find hit index {index} is out of range ({total} hit(s))")]
    FindHitOutOfRange {
        /// The out-of-range index requested.
        index: u64,
        /// How many hits the active find session currently has.
        total: u64,
    },
    /// `find.start` refused one criterion — malformed, over a limit, or
    /// contradicting another argument (see [`crate::FindCriteria`]). Nothing
    /// was started.
    #[error("invalid find criterion `{field}`: {reason}")]
    InvalidFindCriteria {
        /// The offending argument, as a path into `find.start`'s arguments
        /// (`name_mode`, `roots[2].path`, `modified.timezone`, …).
        field: String,
        /// Typed classification of what is wrong.
        problem: quickthorn_api::FindCriteriaProblem,
        /// Human-readable detail.
        reason: String,
    },
    /// `find.start` with `regex: true` carried a name pattern part that
    /// failed to compile as a regular expression. Refused up front so no
    /// walk worker starts for a search that could never match.
    #[error("invalid find name regex `{pattern}`: {reason}")]
    InvalidNameRegex {
        /// The offending pattern part (split on `;`).
        pattern: String,
        /// Human-readable compile error from the regex engine.
        reason: String,
    },
    /// `view.close` / `view.set_mode` / `view.goto` / viewer queries with no
    /// active [`crate::ViewerSession`] on the workspace.
    #[error("no viewer session is active")]
    NoViewerSession,
    #[error("no active file comparison")]
    NoDiffSession,
    /// Quick View on a file whose content is only in the cloud. Not opened,
    /// because that would download it unasked.
    #[error("This file is online only. Quick View does not download it. Press F3 to download and view it.")]
    OnlineOnly,
    /// `Query::QuickView` while quick-view mode is disabled (distinct from
    /// [`Self::NoViewerSession`], which covers an enabled quick-view with no
    /// preview session — e.g. cursor on a directory).
    #[error("quick-view is disabled")]
    QuickViewDisabled,
    /// A viewer literal search was empty or contained a line break.
    #[error("invalid viewer search needle: {reason}")]
    InvalidViewerSearchNeedle {
        /// Why the literal cannot be searched.
        reason: String,
    },
    /// A viewer regular expression is invalid or exceeds compilation limits.
    #[error("invalid viewer regex: {reason}")]
    InvalidViewerRegex { reason: String },
    /// The operating system refused to start a viewer search thread.
    #[error("viewer search worker could not start: {reason}")]
    ViewerSearchWorkerStart {
        /// Thread-spawn failure detail.
        reason: String,
    },
    /// Search or goto-line was requested for a non-text viewer mode.
    #[error("viewer search is not supported in {mode} mode")]
    UnsupportedViewerSearchMode {
        /// Resolved viewer mode (`hex` or `image`).
        mode: &'static str,
    },
    /// Next/previous was requested before any literal criteria existed.
    #[error("no viewer search criteria are active")]
    NoViewerSearchCriteria,
    /// A one-based goto-line target does not exist in the text file.
    #[error("viewer line {requested} is out of range ({total} line(s))")]
    ViewerLineOutOfRange {
        /// One-based line supplied by the caller.
        requested: u64,
        /// Exact number of lines after indexing reached EOF.
        total: u64,
    },
    /// `file.edit` had no non-empty `tools.editor`, `VISUAL`, or `EDITOR`
    /// override and the current platform has no supported default.
    #[error("external editor not configured: {hint}")]
    EditorNotConfigured {
        /// Human-readable hint naming the overrides available in this context.
        hint: String,
        /// Whether this workspace can persist a `tools.editor` setting.
        has_settings_store: bool,
    },
    /// `file.edit` can neither edit the path locally nor write it back.
    #[error("cannot open `{path}` in an external editor: this path does not support editing")]
    EditorPathUnsupported {
        /// Display form of the refused VPath.
        path: String,
    },
    /// The external editor process could not be started (spawn/refuse).
    #[error("cannot launch external editor: {reason}")]
    EditorLaunch {
        /// Human-readable reason from the platform launcher.
        reason: String,
    },
    /// An external edit copy could not be opened, synced or closed.
    #[error(transparent)]
    EditSession(#[from] crate::EditSessionError),
    /// `shell.open_terminal` ran with neither `QUICKTHORN_TERMINAL` nor a usable
    /// platform default available.
    #[error("external terminal not configured: {hint}")]
    TerminalNotConfigured {
        /// Human-readable hint naming `QUICKTHORN_TERMINAL` and what to set.
        hint: String,
    },
    /// `shell.open_terminal` targeted a pane path whose provider has no local
    /// OS mapping (remote, archive, FakeVfs, …).
    #[error("cannot open a terminal at `{path}`: no local OS path")]
    TerminalPathUnsupported {
        /// Display form of the refused VPath.
        path: String,
    },
    /// The external terminal process could not be started (spawn/refuse).
    #[error("cannot launch external terminal: {reason}")]
    TerminalLaunch {
        /// Human-readable reason from the platform launcher.
        reason: String,
    },
    /// `file.open_system` targeted a path whose provider has no local OS
    /// mapping (remote, archive, FakeVfs, …).
    #[error("cannot open `{path}` with the system viewer: no local OS path")]
    SystemOpenPathUnsupported {
        /// Display form of the refused VPath.
        path: String,
    },
    /// `select.calculate_all_dir_sizes` targeted a non-local provider,
    /// find-results overlay, or unavailable/non-file route.
    #[error("space usage is available on local disks only")]
    SpaceUsageUnsupported,
    /// The platform system-open process could not be started (spawn/refuse/
    /// unsupported platform).
    #[error("cannot open with the system viewer: {reason}")]
    SystemOpenLaunch {
        /// Human-readable reason from the platform opener.
        reason: String,
    },
    /// `file.activate` classified a path as an unsupported runnable form.
    #[error("cannot execute `{path}`: {reason}")]
    ExecutableUnsupported {
        /// Display form of the refused path.
        path: String,
        /// Human-readable reason from platform classification.
        reason: String,
    },
    /// The platform executable launcher could not start the process.
    #[error("cannot launch executable: {reason}")]
    ExecutableLaunch {
        /// Human-readable reason from the platform launcher.
        reason: String,
    },
    /// `file.multi_rename.apply` refused: preview contains Collision or Invalid.
    #[error("multi-rename apply refused: preview has collision or invalid rows")]
    MultiRenameCollision,
    #[error("invalid multi-rename presets at {path}: {reason}")]
    MultiRenamePresetInvalid { path: String, reason: String },
    #[error("no multi-rename preset is named {0:?}")]
    MultiRenamePresetMissing(String),
    #[error("cannot access multi-rename presets at {path}: {reason}")]
    MultiRenamePresetIo { path: String, reason: String },
    #[error("{0}")]
    MultiRenameEditUnavailable(&'static str),
    #[error("cannot access the multi-rename names file: {0}")]
    MultiRenameEditIo(String),
    #[error("expected {expected} edited names, found {actual}")]
    MultiRenameNameCountMismatch { expected: usize, actual: usize },
    #[error("the multi-rename preview is still reading image metadata")]
    MultiRenameMetadataPending,
    #[error("cannot start the multi-rename image metadata reader: {0}")]
    MultiRenameMetadataIo(String),
    /// `file.multi_rename.undo` with no armed undo slot.
    #[error("no multi-rename undo is available")]
    MultiRenameNoUndo,
    /// `file.multi_rename.undo` while the prior apply job is not yet Completed.
    #[error("multi-rename apply job has not completed cleanly yet")]
    MultiRenameApplyIncomplete,
    /// Settings TOML could not be parsed for the settings schema (the
    /// message names the file and the offending key, from
    /// [`crate::SettingsError::Syntax`]).
    #[error("settings TOML could not be parsed: {0}")]
    SettingsSyntax(String),
    /// The settings file declares a schema version this build doesn't
    /// understand.
    #[error("settings file declares unsupported version {found} (this build supports version {supported})")]
    SettingsUnsupportedVersion {
        /// The version read from the file.
        found: u64,
        /// The version this build supports.
        supported: u32,
    },
    /// `Command::UpdateSettings` (or the settings file) named a theme
    /// outside the schema's set. The refused update leaves the stored
    /// settings unchanged.
    #[error(
        "invalid theme `{0}` for key `ui.theme` (expected system | dark | light | night-quickthorn)"
    )]
    SettingsUnknownTheme(String),
    /// `Command::UpdateSettings` (or the settings file) named a value
    /// outside an enumerated field's accepted set — `keymap.preset`,
    /// `viewer.default_mode`, `panel.sort_key`, `panel.sort_direction`
    /// (every enumerated field other than `ui.theme`, which keeps its own
    /// dedicated [`Self::SettingsUnknownTheme`] — that variant predates
    /// this one). The refused update leaves the stored settings unchanged.
    #[error("invalid value `{value}` for key `{key}` (expected {expected})")]
    SettingsInvalidChoice {
        /// The dotted TOML key that failed (e.g. `"panel.sort_key"`).
        key: String,
        /// The unrecognized value that was rejected.
        value: String,
        /// Human-readable description of the accepted set.
        expected: String,
    },
    /// Reading or writing the settings file (or resolving its default path)
    /// failed — or no settings store is configured on the workspace.
    #[error("settings store I/O error: {0}")]
    SettingsIo(String),
    /// Session TOML could not be parsed for the session schema (the message
    /// names the file and the offending key, from
    /// [`crate::SessionError::Syntax`]).
    #[error("session TOML could not be parsed: {0}")]
    SessionSyntax(String),
    /// The session file declares a schema version this build doesn't
    /// understand.
    #[error("session file declares unsupported version {found} (this build supports version {supported})")]
    SessionUnsupportedVersion {
        /// The version read from the file.
        found: u64,
        /// The version this build supports.
        supported: u32,
    },
    /// The session file named an `active_side` outside `left | right`.
    #[error("invalid active_side `{0}` (expected left | right)")]
    SessionUnknownActiveSide(String),
    /// Reading or writing the session file (or resolving its default path)
    /// failed — or no session store is configured on the workspace.
    #[error("session store I/O error: {0}")]
    SessionIo(String),
    /// Reading or writing the user keymap overrides file (`keymap.toml`,
    /// task 2.1/2.4) — or resolving its default path — failed for an I/O
    /// reason other than "file missing" on load. Malformed *contents* (an
    /// unparseable chord, an unregistered command id) surface as
    /// [`CoreError::KeymapChord`]/[`CoreError::KeymapUnknownCommand`]
    /// instead, from the same loader every other keymap document uses.
    #[error("user keymap store I/O error: {0}")]
    KeymapIo(String),
    /// `file.delete_permanent` (Shift+Delete) or `file.trash` (F8/Delete)
    /// was dispatched without explicit confirmation while the governing
    /// `[safety]` setting is on — its default for both. Nothing is
    /// deleted/trashed; `target` names what would have been acted on, so a
    /// frontend can render a prompt and re-issue the SAME command id with
    /// `{"confirmed": true}`. os-trash spec: "Permanent delete requires
    /// explicit confirmation while configured", and (confirm-trash-delete
    /// change) "`file.trash` SHALL accept a confirmation argument" plus the
    /// independent-of-setting refusal for targets that cannot reach the OS
    /// trash at all.
    ///
    /// `subject` distinguishes the three shapes this refusal can take, so
    /// [`confirmation_required_message`] can give each honest wording
    /// instead of collapsing `file.delete_permanent`'s own refusal and
    /// `file.trash`'s ordinary setting-gated refusal onto one message that
    /// happened to claim permanence for both (F-group-3 review finding: a
    /// `file.trash` prompt that says "permanent delete" violates the
    /// os-trash spec's "SHALL NOT claim permanence").
    #[error("{}", confirmation_required_message(target, subject))]
    ConfirmationRequired {
        /// Display form of what would have been acted on (one or more
        /// paths, comma-joined) — the full chosen set, not just the
        /// permanent subset a [`ConfirmationSubject::TrashPermanentFallback`]
        /// names.
        target: String,
        /// Which of the three wordings applies. See
        /// [`ConfirmationSubject`]'s variants for what each covers.
        subject: ConfirmationSubject,
    },
}

/// Which of [`CoreError::ConfirmationRequired`]'s three wordings applies.
///
/// Both `file.delete_permanent` and `file.trash` route through the same
/// error variant (`ApiErrorKind::ConfirmationRequired` has one producer
/// pattern, not one per command), but only `file.delete_permanent` may ever
/// say "permanent" — `file.trash`'s ordinary refusal is fully recoverable
/// (the OS trash), and must say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmationSubject {
    MissingFolder,
    /// `file.delete_permanent`'s own refusal. Wording held byte-identical to
    /// this variant's wording from before `ConfirmationSubject` existed
    /// (existing frontends parse/display it).
    PermanentDelete,
    /// `file.trash`'s ordinary setting-gated refusal — every chosen target
    /// CAN reach the OS trash. The message must never contain "permanent".
    Trash,
    /// `file.trash` found targets whose provider answers `to_os_path` as
    /// `Unsupported` — the ones ADR-0029 sends to permanent
    /// `VfsProvider::delete` instead, regardless of the `confirm_trash`
    /// setting. Display-joined list of just that subset (not the full chosen
    /// set, which `target` above already carries). Wording held exactly as
    /// it was when this was `permanent_subset: Some(..)` —
    /// `quickthorn-tui::mode::confirm_trash_prompt` test-locks its marker phrase.
    TrashPermanentFallback(String),
    /// `file.trash` over more than [`LARGE_TRASH_TARGETS`] chosen items,
    /// refused regardless of `confirm_trash`: the OS trash takes them one at a
    /// time (tens of ms each on Windows, growing as the bin fills), so the
    /// prompt is where the user can switch to a permanent delete instead.
    /// Carries the item count.
    TrashLarge(usize),
    /// `trash.purge` permanent deletion of chosen Trash items (always requires
    /// confirmation regardless of safety settings).
    TrashPurge,
    /// `trash.empty` permanent deletion of every listed Trash item (always
    /// requires confirmation regardless of safety settings).
    TrashEmpty {
        count: u64,
    },
}

/// Chosen-item count above which `file.trash` always asks first — see
/// [`ConfirmationSubject::TrashLarge`]. At the measured 40–100 ms per item on
/// Windows, a thousand items is already a minute or more.
pub const LARGE_TRASH_TARGETS: usize = 1000;

/// [`CoreError::ConfirmationRequired`]'s `Display` text — a free function
/// rather than inline in `#[error(...)]` because the wording genuinely
/// branches on `subject`, not just interpolates it: the `PermanentDelete`
/// case must stay byte-identical to this variant's wording from before
/// `ConfirmationSubject` existed (existing frontends parse/display it), so
/// the branch has to be explicit per case rather than one template.
fn confirmation_required_message(target: &str, subject: &ConfirmationSubject) -> String {
    match subject {
        ConfirmationSubject::MissingFolder => {
            format!("create folder `{target}` requires confirmation")
        }
        ConfirmationSubject::PermanentDelete => {
            format!("permanent delete of `{target}` requires confirmation")
        }
        ConfirmationSubject::Trash => {
            format!("delete to trash of `{target}` requires confirmation")
        }
        ConfirmationSubject::TrashPermanentFallback(subset) => format!(
            "`{subset}` cannot go to the OS trash and would be permanently \
             deleted; confirmation is required"
        ),
        ConfirmationSubject::TrashLarge(count) => format!(
            "{count} items go to the trash one at a time, which can take many \
             minutes. Delete permanently is much faster, but cannot be undone."
        ),
        ConfirmationSubject::TrashPurge => {
            format!("permanently delete `{target}` from Trash? This cannot be undone.")
        }
        ConfirmationSubject::TrashEmpty { count } => {
            if *count == 1 {
                format!("permanently empty Trash (1 item: `{target}`)? This cannot be undone.")
            } else {
                format!(
                    "permanently empty Trash ({count} items: `{target}`)? This cannot be undone."
                )
            }
        }
    }
}

/// Result alias for core fallible paths.
pub type Result<T> = std::result::Result<T, CoreError>;

/// Task 7.5: convert a typed core error into the wire-level
/// [`quickthorn_api::ApiError`] — "errors are representable on the wire": no core
/// failure reaches a frontend as an opaque string.
///
/// `reason` reuses [`CoreError`]'s own `Display` (via `thiserror`) rather
/// than a second, hand-written message per variant — one source of truth for
/// the human-readable text. [`classify`] supplies the machine-readable
/// `kind`/`target`/`action` alongside it.
///
/// Legal by the orphan rule even though neither `ApiError` nor `From` is
/// defined in this crate: `CoreError`, the trait's sole type parameter, is
/// local to `quickthorn-core`, which is what the coherence check requires — the
/// standard escape hatch for "a local error type converts into a foreign
/// one".
impl From<quickthorn_api::FavoritesInterchangeError> for CoreError {
    fn from(error: quickthorn_api::FavoritesInterchangeError) -> Self {
        Self::FavoritesInterchange {
            error: Box::new(error),
        }
    }
}

impl From<CoreError> for quickthorn_api::ApiError {
    fn from(err: CoreError) -> Self {
        let reason = sanitize_display_text(&err.to_string());
        if let CoreError::Managed { setting, fix, .. } = err {
            return quickthorn_api::ApiError {
                kind: if setting.is_some() {
                    quickthorn_api::ApiErrorKind::ManagedSetting
                } else {
                    quickthorn_api::ApiErrorKind::ManagedOperation
                },
                target: setting.as_deref().map(sanitize_display_text),
                reason,
                action: fix.as_deref().map(sanitize_display_text),
            };
        }
        let (kind, target, action) = classify(&err);
        quickthorn_api::ApiError {
            kind,
            target: target.as_deref().map(sanitize_display_text),
            reason,
            action: action.map(sanitize_display_text),
        }
    }
}

/// Sanitize text that a frontend will display: neutralize control characters,
/// redact URL user-info, and redact credential-looking assignments.
///
/// # Why this is not "just a message"
/// A provider, an OS opener or a credential store can put anything into its
/// error text, and some of those things are secrets: a hand-typed
/// `sftp://user:password@host/path`, a `mount.cifs -o password=…` line an
/// opener echoed back, a store diagnostic that inlined the value it rejected.
/// That text reaches a frontend as [`quickthorn_api::ApiError::reason`], so it is
/// sanitized at the one boundary every core failure crosses rather than at
/// each of a hundred call sites.
///
/// What it does, in order:
/// 1. Every control character (`U+0000..=U+001F`, `U+007F`) becomes a space —
///    a display-text guarantee, so a raw `\n`/`\r`/ESC cannot forge output or
///    drive a terminal escape from a server-controlled string.
/// 2. `scheme://user:secret@host` user-info is replaced by
///    `scheme://REDACTED@host`.
/// 3. `key = value` for a credential-shaped `key` (`password`, `passwd`,
///    `pass`, `secret`, `token`, `credential`) is replaced by
///    `key = REDACTED`, covering `password=…`, `--password …` and
///    `-o password = …` spellings.
///
/// It never rewrites anything else, so ordinary diagnostic text (paths,
/// host names, provider messages) crosses unchanged.
pub fn sanitize_display_text(raw: &str) -> String {
    let neutralized: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let userinfo = redact_url_userinfo(&neutralized);
    redact_credential_assignments(&userinfo)
}

/// Credential-shaped key names, lowercased, that [`sanitize_display_text`]
/// redacts a following value for.
const CREDENTIAL_KEYS: [&str; 6] = [
    "password",
    "passwd",
    "pass",
    "secret",
    "token",
    "credential",
];

/// `scheme://user:secret@host` → `scheme://REDACTED@host`.
fn redact_url_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme_at) = rest.find("://") {
        let after_scheme = scheme_at + 3;
        out.push_str(&rest[..after_scheme]);
        let tail = &rest[after_scheme..];
        // The user-info ends at the authority's `@` — whatever `@` appears
        // before the first `/`, `?`, `#` or whitespace.
        let authority_end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '/' | '?' | '#'))
            .unwrap_or(tail.len());
        let authority = &tail[..authority_end];
        match authority.find('@') {
            Some(at) => {
                out.push_str("REDACTED@");
                out.push_str(&authority[at + 1..]);
            }
            None => out.push_str(authority),
        }
        rest = &tail[authority_end..];
    }
    out.push_str(rest);
    out
}

/// `password = hunter2` → `password = REDACTED` (also `password=hunter2`,
/// `--password hunter2`).
fn redact_credential_assignments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let bytes = text.as_bytes();
    'outer: while cursor < text.len() {
        let Some((start, key_len)) = credential_key_at(text, cursor) else {
            let ch = text[cursor..].chars().next().unwrap_or(' ');
            out.push(ch);
            cursor += ch.len_utf8();
            continue;
        };
        out.push_str(&text[cursor..start]);
        out.push_str(&text[start..start + key_len]);
        let mut probe = start + key_len;
        // Skip the separator: `=`, `:`, whitespace, optionally repeated, plus
        // any leading dashes of a `--password` spelling already inside `key`.
        let mut separator_seen = false;
        while probe < bytes.len() {
            match bytes[probe] {
                b'=' | b':' => {
                    separator_seen = true;
                    probe += 1;
                }
                b' ' | b'\t' => probe += 1,
                _ => break,
            }
        }
        // A flag spelling (`--password hunter2`, `mount -o pass Hunter2`)
        // separates its value with whitespace rather than `=`, so a key that
        // arrived as a flag counts the whitespace as the separator. A bare
        // word (`password required`) still has no value to hide.
        let is_flag = credential_key_is_flag(text, start);
        if !separator_seen && !is_flag {
            out.push_str(&text[start + key_len..probe]);
            cursor = probe;
            continue 'outer;
        }
        if !separator_seen && probe == start + key_len {
            // A flag at the very end of the text has no value at all.
            cursor = probe;
            continue 'outer;
        }
        out.push_str(&text[start + key_len..probe]);
        out.push_str("REDACTED");
        // Consume the value: to the next whitespace, or to the end when the
        // value was quoted (a quoted secret may contain spaces).
        if probe < bytes.len() && matches!(bytes[probe], b'"' | b'\'') {
            let quote = bytes[probe];
            probe += 1;
            while probe < bytes.len() && bytes[probe] != quote {
                probe += 1;
            }
            probe = (probe + 1).min(bytes.len());
        } else {
            while probe < bytes.len() && !matches!(bytes[probe], b' ' | b'\t' | b',' | b';') {
                probe += 1;
            }
        }
        cursor = probe;
    }
    out
}

/// The credential-shaped key starting at `at`, if one does, as
/// `(start_of_key, key_len)` — including a leading `-`/`--` of a flag
/// spelling.
fn credential_key_at(text: &str, at: usize) -> Option<(usize, usize)> {
    let rest = &text[at..];
    let (start, word_start) = if rest.starts_with("--") {
        (at, at + 2)
    } else if rest.starts_with('-') {
        (at, at + 1)
    } else {
        (at, at)
    };
    // A key must begin a word: the character before it is not alphanumeric.
    if start > 0 {
        let prev = text[..start].chars().next_back()?;
        if prev.is_alphanumeric() || prev == '_' {
            return None;
        }
    }
    let tail = &text[word_start..];
    let word_len = tail
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(tail.len());
    let word = tail[..word_len].to_ascii_lowercase();
    if CREDENTIAL_KEYS.contains(&word.as_str()) {
        Some((start, word_start - start + word_len))
    } else {
        None
    }
}

/// True when the key at `start` was written as a flag (`--password`,
/// `-passwd`), whose value is whitespace-separated (`--password hunter2`)
/// rather than assigned (`password=hunter2`).
fn credential_key_is_flag(text: &str, start: usize) -> bool {
    text[start..].starts_with('-')
}

/// Convert a [`crate::SettingsError`] into a [`CoreError`] — one arm per
/// variant, mapped faithfully (no collapsing into one stringly variant), so
/// `Query::Settings` / `Command::UpdateSettings` failures reach the wire with
/// their own [`quickthorn_api::ApiErrorKind`] each (see [`classify`]).
impl From<crate::SettingsError> for CoreError {
    fn from(err: crate::SettingsError) -> Self {
        match err {
            crate::SettingsError::Syntax { path, reason } => {
                // The variant's own display already says "could not be
                // parsed" — carry only path + reason here so the phrasing
                // renders once, not twice.
                CoreError::SettingsSyntax(format!("`{path}`: {reason}"))
            }
            crate::SettingsError::UnsupportedVersion { found, supported } => {
                CoreError::SettingsUnsupportedVersion { found, supported }
            }
            crate::SettingsError::UnknownTheme { theme } => CoreError::SettingsUnknownTheme(theme),
            // Phase-7 task 1.1 added `SettingsError::InvalidChoice` for the
            // new enumerated fields (`keymap.preset`, `viewer.default_mode`,
            // `panel.sort_key`/`sort_direction`) and mapped it onto the
            // `SettingsSyntax` bucket as a deliberate placeholder, leaving
            // the wire-level classification to this unit (task 1.3). An
            // out-of-set value is not a syntax error, and `UnknownTheme`
            // already has its own dedicated kind — `InvalidChoice` gets the
            // same treatment via `CoreError::SettingsInvalidChoice` /
            // `ApiErrorKind::SettingsInvalidChoice` rather than staying
            // bucketed with malformed TOML.
            crate::SettingsError::InvalidChoice {
                key,
                value,
                expected,
            } => CoreError::SettingsInvalidChoice {
                key,
                value,
                expected,
            },
            crate::SettingsError::InvalidRange {
                key,
                value,
                min,
                max,
            } => CoreError::SettingsInvalidChoice {
                key,
                value: value.to_string(),
                expected: format!("{min}..={max}"),
            },
            crate::SettingsError::Io { path, reason } => {
                CoreError::SettingsIo(format!("`{path}`: {reason}"))
            }
        }
    }
}

/// Convert a [`crate::SessionError`] into a [`CoreError`] — one arm per
/// variant, mapped faithfully (no collapsing into one stringly variant), so
/// `Query::Session` / `Command::SessionFlush` failures reach the wire with
/// their own [`quickthorn_api::ApiErrorKind`] each (see [`classify`]).
impl From<crate::SessionError> for CoreError {
    fn from(err: crate::SessionError) -> Self {
        match err {
            crate::SessionError::Syntax { path, reason } => {
                CoreError::SessionSyntax(format!("`{path}`: {reason}"))
            }
            crate::SessionError::UnsupportedVersion { found, supported } => {
                CoreError::SessionUnsupportedVersion { found, supported }
            }
            crate::SessionError::UnknownActiveSide { side } => {
                CoreError::SessionUnknownActiveSide(side)
            }
            crate::SessionError::Io { path, reason } => {
                CoreError::SessionIo(format!("`{path}`: {reason}"))
            }
        }
    }
}

/// Preserve each durable-hotlist failure as its own core error so the API
/// boundary never has to parse [`crate::HotlistError`]'s display text.
impl From<crate::HotlistError> for CoreError {
    fn from(err: crate::HotlistError) -> Self {
        match err {
            crate::HotlistError::Syntax { path, reason } => {
                CoreError::HotlistSyntax { path, reason }
            }
            crate::HotlistError::UnsupportedVersion { found, supported } => {
                CoreError::HotlistUnsupportedVersion { found, supported }
            }
            crate::HotlistError::Io { path, reason } => CoreError::HotlistIo { path, reason },
            crate::HotlistError::DynamicTarget { error } => CoreError::DynamicTarget { error },
            other => CoreError::Favorite(other),
        }
    }
}

/// Local `file.open_system` keeps the xdg-open hint. GVfs/GTK/SMB mount
/// failures must not tell the user to install that helper.
fn system_open_launch_action(reason: &str) -> &'static str {
    if system_open_reason_is_gvfs_mount(reason) {
        "check the GVfs/SMB share and try again"
    } else {
        "check that a system opener (e.g. xdg-open) is installed and try again"
    }
}

fn system_open_reason_is_gvfs_mount(reason: &str) -> bool {
    let lower = reason.to_ascii_lowercase();
    lower.contains("gvfs")
        || lower.contains("gtk")
        || lower.contains("`gio`")
        || lower.contains("smb://")
}

/// Machine-readable classification for [`From<CoreError> for ApiError`] —
/// every [`CoreError`] variant maps to its own [`quickthorn_api::ApiErrorKind`],
/// per the group-7 brief's "map them faithfully, do not collapse everything
/// into one stringly variant".
/// [`classify`] for [`crate::SavedSearchError`]: one kind per case, the name
/// or file as the target, and what a user can do about it.
fn saved_search_classification(
    err: &crate::SavedSearchError,
) -> (
    quickthorn_api::ApiErrorKind,
    Option<String>,
    Option<&'static str>,
) {
    use crate::SavedSearchError as E;
    use quickthorn_api::ApiErrorKind as Kind;
    match err {
        E::InvalidName { name, problem } => (
            Kind::SavedSearchNameInvalid {
                problem: problem.clone(),
            },
            Some(name.clone()),
            Some(match problem {
                quickthorn_api::SavedSearchNameProblem::TooLong { .. } => "choose a shorter name",
                quickthorn_api::SavedSearchNameProblem::Empty => "enter a name",
                quickthorn_api::SavedSearchNameProblem::ControlCharacter => {
                    "remove tabs and line breaks from the name"
                }
            }),
        ),
        E::NameTaken { name } => (
            Kind::SavedSearchNameTaken,
            Some(name.clone()),
            Some("choose another name, or save again with overwrite to replace it"),
        ),
        E::NotFound { name } => (
            Kind::UnknownSavedSearch,
            Some(name.clone()),
            Some("re-read Query::SavedSearches for the current names"),
        ),
        E::LimitReached { max } => (
            Kind::SavedSearchLimitReached {
                max: u32::try_from(*max).unwrap_or(u32::MAX),
            },
            None,
            Some("delete a saved search you no longer need, or replace one"),
        ),
        E::Syntax { path, .. } => (
            Kind::SavedSearchSyntax,
            Some(path.clone()),
            Some("fix or remove the saved-searches file; it was left unchanged"),
        ),
        E::UnsupportedVersion {
            path,
            found,
            supported,
        } => (
            Kind::SavedSearchUnsupportedVersion {
                found: *found,
                supported: *supported,
            },
            Some(path.clone()),
            Some("use the Quickthorn version that wrote this file; it was left unchanged"),
        ),
        E::Io { path, .. } => (
            Kind::SavedSearchIo,
            Some(path.clone()),
            Some("check the saved-searches file path and permissions, then retry"),
        ),
    }
}

pub(crate) fn suggestion_failure(err: crate::suggestions::SuggestionStoreError) -> CoreError {
    use crate::suggestions::SuggestionStoreError as StoreError;
    match err {
        StoreError::LockBusy => CoreError::SuggestionsLockBusy,
        StoreError::Inactive => CoreError::SuggestionsStoreInactive,
        StoreError::Io { path, message } => CoreError::SuggestionsIo { path, message },
        StoreError::InvalidPath => CoreError::SuggestionsInvalidPath,
        StoreError::InvalidPattern { entry } => CoreError::SuggestionsInvalidPattern { entry },
        StoreError::ExclusionLimit { max } => CoreError::SuggestionsExclusionLimit { max },
    }
}

/// The wire kind, target and fix for a refused `file.redo`.
fn classify_redo(
    err: &CoreError,
) -> (
    quickthorn_api::ApiErrorKind,
    Option<String>,
    Option<&'static str>,
) {
    use quickthorn_api::ApiErrorKind as Kind;
    match err {
        CoreError::RedoEmpty => (
            Kind::RedoEmpty,
            None,
            Some("undo a file operation first; a new file operation clears redo"),
        ),
        CoreError::RedoBusy => (
            Kind::RedoBusy,
            None,
            Some("wait for active file operations to finish"),
        ),
        CoreError::RedoStaleState { target, .. } => (
            Kind::RedoStaleState,
            target.clone(),
            Some("resolve the changed or occupied path, then retry if it is still safe"),
        ),
        _ => (
            Kind::RedoUnsupported,
            None,
            Some("repeat the operation by hand if you still want it"),
        ),
    }
}

fn classify_edit_session_error(
    err: &CoreError,
) -> (
    quickthorn_api::ApiErrorKind,
    Option<String>,
    Option<&'static str>,
) {
    use quickthorn_api::ApiErrorKind as Kind;
    match err {
        CoreError::EditSession(error) => {
            use crate::EditSessionError;
            match error {
                EditSessionError::Dirty { .. } => (
                    Kind::InvalidArguments,
                    None,
                    Some("sync or discard local edits before closing"),
                ),
                EditSessionError::Busy { .. } => (
                    Kind::InvalidArguments,
                    None,
                    Some("wait for the write-back job to finish"),
                ),
                EditSessionError::Unknown { .. } => (Kind::InvalidArguments, None, None),
                EditSessionError::Conflict { path, .. } => (
                    Kind::EditSessionConflict,
                    Some(path.clone()),
                    Some("review the source changes, then discard or explicitly overwrite"),
                ),
                EditSessionError::SourceUnavailable { .. } => (
                    Kind::EditorPathUnsupported,
                    None,
                    Some("reopen the original connection or archive"),
                ),
                EditSessionError::SizeLimit { .. } => (
                    Kind::InvalidArguments,
                    None,
                    Some("choose a smaller file or increase tools.remote_edit_max_bytes"),
                ),
                EditSessionError::Storage { .. } => (
                    Kind::EditorLaunch,
                    None,
                    Some("check the private edit storage and try again"),
                ),
            }
        }
        _ => (
            Kind::EditorLaunch,
            None,
            Some("check the editor program path and try again"),
        ),
    }
}

fn classify(
    err: &CoreError,
) -> (
    quickthorn_api::ApiErrorKind,
    Option<String>,
    Option<&'static str>,
) {
    use crate::file_colors::FileColorError;
    use quickthorn_api::ApiErrorKind as Kind;
    match err {
        CoreError::FileColors(error) => match error {
            FileColorError::Invalid(issue) => (
                Kind::FileColorRuleInvalid { issue: Box::new(issue.as_ref().into()) },
                Some(issue.path.to_string_lossy().into_owned()),
                None,
            ),
            FileColorError::Conflict { path, expected, actual } => (
                Kind::FileColorRulesConflict {
                    expected: expected.as_str().into(),
                    actual: actual.as_str().into(),
                },
                Some(path.to_string_lossy().into_owned()),
                Some("Reload the rules and try again."),
            ),
            FileColorError::ReplaceRequired { path } => (
                Kind::FileColorRulesReplaceRequired,
                Some(path.to_string_lossy().into_owned()),
                Some("Choose Replace with my edits to overwrite the broken file."),
            ),
            FileColorError::Io { path, .. } => (
                Kind::FileColorRulesIo,
                Some(path.to_string_lossy().into_owned()),
                None,
            ),
        },
        CoreError::FileColorStoreMissing => (Kind::FileColorRulesIo, None, None),
        CoreError::Managed { .. } => (Kind::ManagedOperation, None, None),
        CoreError::NotFileRoute => (Kind::NotFileRoute, None, None),
        CoreError::UnavailableRoute { cause, target } => (
            Kind::UnavailableRoute { cause: *cause },
            Some(target.clone()),
            Some("reconnect the endpoint or choose a different destination"),
        ),
        CoreError::Vfs(VfsError::HostKeyUntrusted {
            host,
            port,
            algorithm,
            fingerprint,
        }) => (
            Kind::HostKeyUntrusted(Box::new(quickthorn_api::PresentedHostKey {
                host: host.clone(),
                port: *port,
                // Public key material, but still provider-supplied text shown in a
                // prompt: sanitize it like every other display string.
                algorithm: sanitize_display_text(algorithm),
                fingerprint: sanitize_display_text(fingerprint),
            })),
            Some(format!("{host}:{port}")),
            Some("prompt to accept the new host key, then reconnect with accept-new"),
        ),
        CoreError::Vfs(VfsError::HostKeyMismatch {
            host,
            port,
            algorithm,
            fingerprint,
        }) => (
            Kind::HostKeyMismatch(Box::new(quickthorn_api::PresentedHostKey {
                host: host.clone(),
                port: *port,
                algorithm: sanitize_display_text(algorithm),
                fingerprint: sanitize_display_text(fingerprint),
            })),
            Some(format!("{host}:{port}")),
            Some("verify the server identity; do not overwrite a changed host key"),
        ),
        CoreError::Vfs(inner) => (
            vfs_error_kind(inner),
            vfs_target(inner),
            Some(match inner {
                VfsError::ArchivePasswordRequired { .. } => "enter the archive password",
                VfsError::ArchivePasswordRejected { .. } => "check the password and try again",
                VfsError::ArchiveEncryptionUnsupported { .. } => "choose a supported encryption method and archive format",
                VfsError::ArchiveIndexLimit { .. } => "use an archive within the indexing limits",
                VfsError::ArchiveNeedsLocalFile { .. } => "copy the image to a local folder first",
                _ => "check the path and permissions, then retry",
            }),
        ),
        CoreError::Path(_) => (
            Kind::InvalidPath,
            None,
            Some("check the path syntax and retry"),
        ),
        CoreError::UnknownTab(id) => (
            Kind::UnknownTab,
            Some(id.to_string()),
            Some("re-query Query::Workspace for the current tab list"),
        ),
        CoreError::UnknownCommand(id) => (
            Kind::UnknownCommand,
            Some(id.clone()),
            Some("check the command id against Query::Commands"),
        ),
        CoreError::CommandNotWired(id) => (Kind::CommandNotWired, Some(id.clone()), None),
        CoreError::FileCommandInFolderTree => (
            Kind::InvalidArguments,
            None,
            Some("Open the folder in a pane"),
        ),
        CoreError::FolderTreeOverFindResults => (
            Kind::InvalidArguments,
            None,
            Some("Close Find results"),
        ),
        CoreError::InvalidArguments { id, .. } => (
            Kind::InvalidArguments,
            Some(id.clone()),
            Some("check the argument shape against the command's schema"),
        ),
        CoreError::DuplicateCommand(id) => (Kind::DuplicateCommand, Some(id.clone()), None),
        CoreError::InvalidChord { chord, .. } => (
            Kind::InvalidChord,
            Some(chord.clone()),
            Some("fix the chord syntax and retry"),
        ),
        CoreError::KeymapSyntax(_) => (
            Kind::KeymapSyntax,
            None,
            Some("fix the keymap TOML and reload"),
        ),
        CoreError::KeymapChord { chord, .. } => (
            Kind::KeymapChord,
            Some(chord.clone()),
            Some("fix the chord and reload the keymap"),
        ),
        CoreError::KeymapUnknownCommand { command, .. } => (
            Kind::KeymapUnknownCommand,
            Some(command.clone()),
            Some("register the command or fix the binding"),
        ),
        CoreError::LastTabInColumn { side } => (
            Kind::LastTabInColumn,
            Some((*side).to_owned()),
            Some("open another tab before closing this one"),
        ),
        CoreError::TabLocked { side } => (
            Kind::TabLocked,
            Some((*side).to_owned()),
            Some("unlock the tab (tab.lock_toggle) before closing it"),
        ),
        CoreError::TabIndexOutOfRange { index, .. } => (
            Kind::TabIndexOutOfRange,
            Some(index.to_string()),
            Some("re-query Query::Workspace for valid tab indices"),
        ),
        CoreError::CursorGenerationMismatch { expected, actual } => (
            Kind::CursorGenerationMismatch {
                expected: *expected,
                actual: *actual,
            },
            None,
            Some("re-query the active listing and retry with its generation"),
        ),
        CoreError::ContextScopeStale => (
            Kind::ContextScopeStale,
            None,
            Some("close the menu and choose the files again"),
        ),
        CoreError::TransferCaptureLimit { field, max } => (
            Kind::TransferCaptureLimit {
                field: field.clone(),
                max: *max,
            },
            None,
            Some("choose a smaller batch or use ordinary F5/F6"),
        ),
        CoreError::TransferCaptureBusy => (
            Kind::TransferCaptureBusy,
            None,
            Some("finish or cancel the open transfer request"),
        ),
        CoreError::TransferSourceInvalid { reason } => (
            Kind::TransferSourceInvalid {
                reason: sanitize_display_text(reason),
            },
            None,
            Some("choose absolute native file paths supported by this workspace"),
        ),
        CoreError::InvalidName { name } => (
            Kind::InvalidPath,
            Some(name.clone()),
            Some("use a single name with no path separator, `.` or `..`"),
        ),
        CoreError::InvalidFolderPath { path, problem } => {
            (Kind::InvalidPath, Some(path.clone()), Some(*problem))
        }
        CoreError::UnknownHotlistEntry(name) => (
            Kind::UnknownHotlistEntry,
            Some(name.clone()),
            Some("add the entry with hotlist.add first"),
        ),
        CoreError::HotlistSyntax { path, .. } => (
            Kind::HotlistSyntax,
            Some(path.clone()),
            Some("fix the hotlist TOML and restart Quickthorn"),
        ),
        CoreError::HotlistUnsupportedVersion { found, .. } => (
            Kind::HotlistUnsupportedVersion,
            Some(found.to_string()),
            Some("upgrade Quickthorn, or restore a supported hotlist file version"),
        ),
        CoreError::HotlistIo { path, .. } => (
            Kind::HotlistIo,
            Some(path.clone()),
            Some("check the hotlist file path and permissions, and ensure a store is attached"),
        ),
        CoreError::SavedSearch(inner) => saved_search_classification(inner),
        CoreError::FolderTargetStale => (
            Kind::FolderTargetStale,
            None,
            Some("open Favorites again for the current tab"),
        ),
        CoreError::ProjectPlaceLinkRefused { segment } => (
            Kind::ProjectPlaceLinkRefused { segment: segment.clone() },
            Some(segment.clone()),
            Some("choose a project folder without links below its root"),
        ),
        CoreError::ProjectPlaceStale => (
            Kind::ProjectPlaceStale,
            None,
            Some("open Favorites again for the current project"),
        ),
        CoreError::ProjectPlacesDisabled => (
            Kind::ProjectPlacesDisabled,
            None,
            Some("enable navigation.project_places"),
        ),
        CoreError::ProjectPlacesUnsupportedRoute => (
            Kind::ProjectPlacesUnsupportedRoute,
            None,
            Some("project places require a local filesystem route"),
        ),
        CoreError::AliasPath(error) => (
            Kind::AliasPath {
                error: error.clone(),
            },
            None,
            Some("review the alias destination or enter ./@name for a literal folder"),
        ),
        CoreError::PairResolutionChanged { resolutions } => (
            Kind::PairResolutionChanged {
                resolutions: resolutions.clone(),
            },
            None,
            Some("review the new destinations and activate again"),
        ),
        CoreError::PairSideInvalid {
            id,
            sides,
            dynamic_errors,
            ..
        } => (
            Kind::PairSideInvalid {
                sides: sides.clone(),
                dynamic_errors: dynamic_errors.clone().into_boxed_slice(),
            },
            Some(id.clone()),
            Some("repair the named side of the pair, then open it again"),
        ),
        CoreError::PairSideRequired { id, left, right } => (
            Kind::PairSideRequired(Box::new(quickthorn_api::PairSideDisplays {
                left: left.clone(),
                right: right.clone(),
            })),
            Some(id.clone()),
            Some("choose the left or right side"),
        ),
        CoreError::GroupExceedsTabLimit {
            group_id,
            eligible,
            limit,
        } => (
            Kind::GroupExceedsTabLimit {
                eligible: *eligible,
                limit: *limit,
            },
            Some(group_id.clone()),
            Some("confirm opening the first entries only"),
        ),
        CoreError::GroupEmpty { group_id } => (
            Kind::GroupEmpty,
            Some(group_id.clone()),
            Some("add folder favorites to this group first"),
        ),
        CoreError::GroupNothingOpened { group_id, detail } => (
            Kind::GroupNothingOpened(detail.clone()),
            Some(group_id.clone()),
            Some("repair or remove the listed entries, then open the group again"),
        ),
        CoreError::NothingToUndoOpen => (Kind::NothingToUndoOpen, None, None),
        CoreError::FavoritesInterchange { error } => (
            Kind::FavoritesInterchange { error: error.clone() },
            None,
            None,
        ),
        CoreError::DynamicTarget { error } => (
            Kind::DynamicTarget {
                error: error.clone(),
            },
            None,
            Some("correct the template and retry"),
        ),
        CoreError::Favorite(inner) => match inner {
            crate::FavoriteError::DynamicTarget { error } => (
                Kind::DynamicTarget {
                    error: error.clone(),
                },
                None,
                Some("correct the template and retry"),
            ),
            crate::FavoriteError::Busy => (Kind::FavoriteBusy, None, Some("retry in a moment")),
            crate::FavoriteError::Conflict => (
                Kind::FavoriteConflict,
                None,
                Some("reload Favorites before saving"),
            ),
            crate::FavoriteError::Limit { field, max } => (
                Kind::FavoriteLimit {
                    field: field.clone(),
                    max: *max,
                },
                Some(field.clone()),
                Some("reduce this field or collection before saving"),
            ),
            crate::FavoriteError::Validation { field, .. } => (
                Kind::FavoriteValidation {
                    field: field.clone(),
                },
                Some(field.clone()),
                Some("correct the highlighted field"),
            ),
            crate::FavoriteError::NotFound { id } => (
                Kind::FavoriteNotFound,
                Some(id.clone()),
                Some("reload Favorites and select an existing record"),
            ),
            crate::FavoriteError::Ambiguous { name } => (
                Kind::FavoriteAmbiguous,
                Some(name.clone()),
                Some("choose a stable favorite ID"),
            ),
            crate::FavoriteError::Syntax { path, .. } => (
                Kind::HotlistSyntax,
                Some(path.clone()),
                Some("repair the Favorites file and refresh"),
            ),
            crate::FavoriteError::UnsupportedVersion { found, .. } => (
                Kind::HotlistUnsupportedVersion,
                Some(found.to_string()),
                Some("upgrade Quickthorn or restore the rollback backup"),
            ),
            crate::FavoriteError::Io { path, .. } => (
                Kind::HotlistIo,
                Some(path.clone()),
                Some("check the Favorites path and permissions"),
            ),
        },
        CoreError::UnknownRecentSearch { index, .. } => (
            Kind::UnknownRecentSearch,
            Some(index.to_string()),
            Some("re-read Query::RecentSearches for the current history"),
        ),
        CoreError::UnknownLocation(id) => (
            Kind::UnknownLocation,
            Some(id.clone()),
            Some("re-run locations.list and pick a current id"),
        ),
        CoreError::AmbiguousMount { candidates, .. } => (
            Kind::AmbiguousMount {
                candidates: candidates.clone(),
            },
            None,
            Some("open one of the listed mounts by its location id"),
        ),
        CoreError::CredentialMissing(account) => (
            Kind::CredentialMissing,
            Some(account.clone()),
            Some("pass a password or store one in the OS keychain"),
        ),
        CoreError::CursorIndexOutOfRange { index, .. } => (
            Kind::CursorIndexOutOfRange,
            Some(index.to_string()),
            Some("choose an index within the current view"),
        ),
        CoreError::NothingChosen => (
            Kind::NothingChosen,
            None,
            Some("select an entry, or move the cursor onto one"),
        ),
        CoreError::Ops(_) => (Kind::Ops, None, None),
        CoreError::Transfer { kind, target, .. } => (kind.as_ref().clone(), target.clone(), None),
        // Its own kind, not the generic refusal it borrowed while none
        // existed (task 2.4). Never `ContextScopeStale`: that kind tells a
        // frontend to re-prepare a context-menu scope, which is not the
        // recovery for "there is no previous selection to restore".
        CoreError::RestoreUnavailable(_) => (
            Kind::RestoreUnavailable,
            None,
            Some("re-check availability before restoring, or re-select manually"),
        ),
        CoreError::UnknownJob(job) => (
            Kind::UnknownJob,
            Some(job.to_string()),
            Some("re-query Query::Jobs or Query::QueueWindow for the current job list"),
        ),
        CoreError::RevealUnavailable { location, .. } => (
            Kind::RevealUnavailable,
            Some(location.clone()),
            Some("reconnect or mount the location, then try again"),
        ),
        CoreError::NothingToReveal { .. } => (
            Kind::NothingToReveal,
            None,
            Some("reveal the other side of this job"),
        ),
        CoreError::WindowLenExceeded { requested, max } => (
            Kind::WindowLenExceeded {
                requested: *requested,
                max: *max,
            },
            None,
            Some("request at most the maximum length, paging with offset"),
        ),
        CoreError::UndoEmpty => (
            Kind::UndoEmpty,
            None,
            Some("complete a reversible file operation first"),
        ),
        CoreError::UndoBusy => (
            Kind::UndoBusy,
            None,
            Some("wait for active file operations to finish"),
        ),
        CoreError::UndoUnsupported(_) => (
            Kind::UndoUnsupported,
            None,
            Some("recover the item manually or complete another reversible operation"),
        ),
        CoreError::UndoStaleState { target, .. } => (
            Kind::UndoStaleState,
            target.clone(),
            Some("resolve the changed or occupied path, then retry if it is still safe"),
        ),
        CoreError::RedoEmpty
        | CoreError::RedoBusy
        | CoreError::RedoUnsupported(_)
        | CoreError::RedoStaleState { .. } => classify_redo(err),
        CoreError::NoEngine => (
            Kind::NoEngine,
            None,
            Some("this build has no operation engine attached to the workspace"),
        ),
        CoreError::NoWorkspace => (
            Kind::NoWorkspace,
            None,
            Some("open a workspace first, or use a query that doesn't need one"),
        ),
        CoreError::SuggestionsStoreInactive => (
            Kind::SuggestionsStoreInactive,
            None,
            Some("folder suggestions are not available"),
        ),
        CoreError::SuggestionsInvalidPath => (
            Kind::SuggestionsInvalidPath,
            None,
            Some("pass a local folder path"),
        ),
        CoreError::SuggestionsInvalidPattern { entry } => (
            Kind::SuggestionsInvalidPattern {
                entry: entry.clone(),
            },
            Some(entry.clone()),
            Some("fix the exclusion pattern"),
        ),
        CoreError::SuggestionsExclusionLimit { max } => (
            Kind::SuggestionsExclusionLimit { max: *max },
            None,
            Some("remove an exclusion before adding another"),
        ),
        CoreError::SuggestionsLockBusy => (
            Kind::SuggestionsLockBusy,
            None,
            Some("retry when the suggestions store lock is free"),
        ),
        CoreError::SuggestionsIo { path, .. } => (
            Kind::SuggestionsIo,
            Some(path.clone()),
            Some("check the suggestions file and retry"),
        ),
        CoreError::ListingTimeout => (
            Kind::ListingTimeout,
            None,
            Some("retry later, or open a different path"),
        ),
        CoreError::ConnectionsSyntax(_) => (
            Kind::ConnectionsSyntax,
            None,
            Some("fix the connections TOML and reload"),
        ),
        CoreError::ConnectionsNotFound(nickname) => (
            Kind::ConnectionsNotFound,
            Some(nickname.clone()),
            Some("save the connection first, or pick an existing nickname"),
        ),
        // Same kind as the nickname lookup miss: to a frontend both are "the
        // connections store has no such record".
        CoreError::ConnectionsIdNotFound(id) => (
            Kind::ConnectionsNotFound,
            Some(id.clone()),
            Some("list saved connections and use a current record id"),
        ),
        // A naming conflict, not a damaged file: the store's own validation
        // would refuse it too, so `ConnectionsSyntax` is the closest existing
        // kind (quickthorn-api stays frozen this phase).
        CoreError::ConnectionsNicknameTaken(nickname) => (
            Kind::ConnectionsSyntax,
            Some(nickname.clone()),
            Some("rename the other record first, or pick a different nickname"),
        ),
        CoreError::ConnectionsKind { kind } => (
            Kind::ConnectionsKind,
            Some(kind.clone()),
            Some("use kind `sftp` or `smb`"),
        ),
        CoreError::ConnectionsIo(_) => (
            Kind::ConnectionsIo,
            None,
            Some("check the connections file path and permissions"),
        ),
        // The three attempt outcomes get typed kinds, never the
        // `InvalidArguments` text they used to borrow: a caller must branch on
        // admission overflow vs. an oversize window vs. an unknown id without
        // parsing `reason` (frontend-api spec: "a typed bound error occurs
        // without unbounded result allocation").
        CoreError::ConnectionAttemptBusy { limit } => (
            Kind::Busy {
                limit: u32::try_from(*limit).unwrap_or(u32::MAX),
            },
            None,
            Some("wait for a pending connection attempt to finish, then retry"),
        ),
        CoreError::ConnectionAttemptEndpointBusy { endpoint } => (
            Kind::ConnectionAttemptEndpointBusy {
                endpoint: endpoint.clone(),
            },
            Some(endpoint.clone()),
            Some("wait for the in-flight attempt on this endpoint to finish, then retry"),
        ),
        CoreError::ConnectionAttemptNotFound { attempt } => (
            Kind::ConnectionAttemptNotFound { attempt: *attempt },
            Some(attempt.to_string()),
            Some("re-read Query::ConnectionAttempts for the current attempt ids"),
        ),
        CoreError::ConnectionAttemptSubscriberLimit { attempt, limit } => (
            Kind::ConnectionAttemptSubscriberLimit {
                attempt: *attempt,
                limit: u32::try_from(*limit).unwrap_or(u32::MAX),
            },
            Some(attempt.to_string()),
            Some("follow the attempt that already holds it instead of subscribing again"),
        ),
        CoreError::ConnectionAttemptWindowTooLarge { requested, max } => (
            Kind::WindowLenExceeded {
                requested: u32::try_from(*requested).unwrap_or(u32::MAX),
                max: u32::try_from(*max).unwrap_or(u32::MAX),
            },
            None,
            Some("request at most the maximum attempt window, paging with offset"),
        ),
        CoreError::ConnectionAttemptWorkerSpawn { .. } => (
            Kind::ConnectionAttemptWorkerSpawn,
            None,
            Some("retry the connection attempt"),
        ),
        CoreError::NoFindSession => (
            Kind::NoFindSession,
            None,
            Some("start a find with find.start first"),
        ),
        CoreError::StaleFindSession { expected, actual } => (
            Kind::StaleFindSession {
                expected: *expected,
                actual: *actual,
            },
            Some(expected.to_string()),
            Some("re-read the current find session and track its id instead"),
        ),
        CoreError::StaleFindView { expected, actual } => (
            Kind::StaleFindView {
                expected: *expected,
                actual: *actual,
            },
            Some(expected.to_string()),
            Some("re-read the live result view and page from its view_generation"),
        ),
        CoreError::FindHitOutOfRange { index, .. } => (
            Kind::FindHitOutOfRange,
            Some(index.to_string()),
            Some("choose an index within the current find results"),
        ),
        CoreError::FindIndexUnavailable { root, reason, .. } => (
            Kind::IndexUnavailable { root: root.clone(), reason: *reason },
            Some(root.path.clone()),
            Some("choose Auto or Search folders, or check system index availability"),
        ),
        CoreError::InvalidFindCriteria { field, problem, .. } => (
            Kind::InvalidFindCriteria {
                field: field.clone(),
                problem: problem.clone(),
            },
            Some(field.clone()),
            Some(match problem {
                quickthorn_api::FindCriteriaProblem::Contradicts { .. } => {
                    "send only one of the two arguments, or make them agree"
                }
                _ => "fix this criterion and retry find.start",
            }),
        ),
        // workspace-find-redesign 6.1: a name regex that does not compile is
        // a field error on `name` (it was a plain `InvalidArguments` before
        // the criteria model had field-addressed errors). `target` stays the
        // offending pattern part.
        CoreError::InvalidNameRegex { pattern, .. } => (
            Kind::InvalidFindCriteria {
                field: "name".to_owned(),
                problem: quickthorn_api::FindCriteriaProblem::InvalidRegex,
            },
            Some(pattern.clone()),
            Some("fix the name regex and retry find.start"),
        ),
        CoreError::NoDiffSession => (
            Kind::NoDiffSession,
            None,
            Some("open two files with compare.files first"),
        ),
        CoreError::NoViewerSession => (
            Kind::NoViewerSession,
            None,
            Some("open a file with view.open first"),
        ),
        CoreError::OnlineOnly => (
            Kind::OnlineOnly,
            None,
            Some("open the file with view.open to download and view it"),
        ),
        CoreError::QuickViewDisabled => (
            Kind::QuickViewDisabled,
            None,
            Some("enable quick-view with view.quick_toggle first"),
        ),
        CoreError::InvalidViewerSearchNeedle { .. } => (
            Kind::InvalidViewerSearchNeedle,
            None,
            Some("enter a non-empty, single-line literal"),
        ),
        CoreError::InvalidViewerRegex { .. } => (
            Kind::InvalidViewerRegex,
            None,
            Some("enter a valid, bounded regular expression"),
        ),
        CoreError::ViewerSearchWorkerStart { .. } => (
            Kind::ViewerSearchWorkerStart,
            None,
            Some("retry the viewer search"),
        ),
        CoreError::UnsupportedViewerSearchMode { mode } => (
            Kind::UnsupportedViewerSearchMode,
            Some((*mode).to_owned()),
            Some("switch the viewer to text mode"),
        ),
        CoreError::NoViewerSearchCriteria => (
            Kind::NoViewerSearchCriteria,
            None,
            Some("start a viewer search first"),
        ),
        CoreError::ViewerLineOutOfRange { requested, .. } => (
            Kind::ViewerLineOutOfRange,
            Some(requested.to_string()),
            Some("choose a one-based line within the file"),
        ),
        CoreError::EditorNotConfigured {
            has_settings_store, ..
        } => (
            Kind::EditorNotConfigured,
            None,
            Some(if *has_settings_store {
                "set tools.editor, VISUAL, or EDITOR to a non-empty executable path or name"
            } else {
                "set VISUAL or EDITOR to a non-empty executable path or name"
            }),
        ),
        CoreError::EditorPathUnsupported { path } => (
            Kind::EditorPathUnsupported,
            Some(path.clone()),
            Some("use a local path, or copy the file out first"),
        ),
        CoreError::EditorLaunch { .. } | CoreError::EditSession(_) => classify_edit_session_error(err),
        CoreError::TerminalNotConfigured { .. } => (
            Kind::TerminalNotConfigured,
            None,
            Some("choose an external terminal in Settings → Tools or set QUICKTHORN_TERMINAL"),
        ),
        CoreError::CmdlineConfirmation { pattern } => (
            Kind::CmdlineConfirmationRequired { pattern: (*pattern).to_owned() },
            None,
            Some("confirm this line to run it"),
        ),
        CoreError::CmdlineNoLocalFolder { path } => (
            Kind::CmdlineNoLocalFolder,
            Some(path.clone()),
            Some("use a local Location"),
        ),
        CoreError::CmdlineShellNotFound(_) => (
            Kind::CmdlineShellNotFound, None, Some("check [tools] shell or QUICKTHORN_SHELL"),
        ),
        CoreError::CmdlineShellFailed { .. } => (
            Kind::CmdlineShellStartFailed, None, Some("check [tools] shell or QUICKTHORN_SHELL"),
        ),
        CoreError::CmdlineTooManyRuns => (Kind::CmdlineTooManyRuns, None, Some("stop a run or wait for one to finish")),
        CoreError::CmdlineNotFound { target } => (Kind::CmdlineNotFound, Some(target.clone()), None),
        CoreError::CmdlineRunNotFound { run } => (Kind::CmdlineRunNotFound { run: *run }, None, None),
        CoreError::CmdlineInsert { cause, .. } => (Kind::CmdlineInsertUnavailable { cause: *cause }, None, None),
        CoreError::CmdlineHistoryIo { .. } => (Kind::SettingsIo, None, None),
        CoreError::TerminalPathUnsupported { path } => (
            Kind::TerminalPathUnsupported,
            Some(path.clone()),
            Some("use a local Location"),
        ),
        CoreError::TerminalLaunch { .. } => (
            Kind::TerminalLaunch,
            None,
            Some("check External terminal in Settings → Tools and try again"),
        ),
        CoreError::SystemOpenPathUnsupported { path } => (
            Kind::SystemOpenPathUnsupported,
            Some(path.clone()),
            Some("use a local path, or copy the file out first"),
        ),
        CoreError::SpaceUsageUnsupported => (
            Kind::SpaceUsageUnsupported,
            None,
            Some("switch to a local folder to calculate space usage"),
        ),
        CoreError::SystemOpenLaunch { reason } => (
            Kind::SystemOpenLaunch,
            None,
            Some(system_open_launch_action(reason)),
        ),
        CoreError::ExecutableUnsupported { path, .. } => (
            Kind::ExecutableUnsupported,
            Some(path.clone()),
            Some("use View or Copy, or open the file with its association"),
        ),
        CoreError::ExecutableLaunch { .. } => (
            Kind::ExecutableLaunch,
            None,
            Some("check the file's execute permission and try again"),
        ),
        CoreError::MultiRenameCollision => (
            Kind::MultiRenameCollision,
            None,
            Some("fix colliding or invalid destination names and retry"),
        ),
        CoreError::MultiRenamePresetInvalid { path, .. } => (
            Kind::MultiRenamePresetInvalid,
            Some(path.clone()),
            Some("correct the preset rules or fix the preset file"),
        ),
        CoreError::MultiRenamePresetMissing(name) => (
            Kind::MultiRenamePresetMissing,
            Some(name.clone()),
            Some("choose an existing preset"),
        ),
        CoreError::MultiRenamePresetIo { path, .. } => (
            Kind::MultiRenamePresetIo,
            Some(path.clone()),
            Some("check the preset file or try again"),
        ),
        CoreError::MultiRenameEditUnavailable(_) => (Kind::MultiRenameEditUnavailable, None, None),
        CoreError::MultiRenameEditIo(_) => (
            Kind::MultiRenameEditIo,
            None,
            Some("save the names in the editor and try reloading"),
        ),
        CoreError::MultiRenameNameCountMismatch { .. } => (
            Kind::MultiRenameNameCountMismatch,
            None,
            Some("use one line per source in preview order"),
        ),
        CoreError::MultiRenameMetadataPending => (
            Kind::MultiRenameMetadataPending,
            None,
            Some("wait for the preview to finish"),
        ),
        CoreError::MultiRenameMetadataIo(_) => (Kind::MultiRenameMetadataIo, None, None),
        CoreError::MultiRenameNoUndo => (
            Kind::MultiRenameNoUndo,
            None,
            Some("apply a multi-rename first, then undo"),
        ),
        CoreError::MultiRenameApplyIncomplete => (
            Kind::MultiRenameApplyIncomplete,
            None,
            Some("wait for the multi-rename job to finish, then undo"),
        ),
        CoreError::SettingsSyntax(_) => (
            Kind::SettingsSyntax,
            None,
            Some("fix the settings TOML and reload"),
        ),
        CoreError::SettingsUnsupportedVersion { supported, .. } => (
            Kind::SettingsUnsupportedVersion,
            Some(supported.to_string()),
            Some("fix or remove the `version` field in settings.toml"),
        ),
        CoreError::SettingsUnknownTheme(theme) => (
            Kind::SettingsUnknownTheme,
            Some(theme.clone()),
            Some("use one of: system, dark, light, night-quickthorn"),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.context_menu" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.context_menu to quickthorn or system."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.mouse_back_button" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.mouse_back_button to previous or parent."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.row_hover_color" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.row_hover_color to subtle, teal, green, purple, or rose."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.background" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.background to standard or modern."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.accent" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.accent to brass, teal, green, violet, pink, graphite, or a color like #2a9d8f."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.system_dark_theme" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.system_dark_theme to dark or night-quickthorn."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.date_format" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.date_format to standard, or to a pattern like DD.MM.YYYY, MM/DD/YYYY or YYYY-MM-DD. Use YY for a two-digit year."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.time_format" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.time_format to 24h or 12h."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.thumbnail_size" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.thumbnail_size to small, medium, or large."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.thumbnail_cache_max_mb" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.thumbnail_cache_max_mb to a whole number of MiB from 8 to 1024."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.default_column_set" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set ui.default_column_set to default, media, permissions, or git."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "ui.pinned_commands" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Use at most 32 valid command IDs (e.g. vcs.git.commit or user:<id>)."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "archive.remember_passwords" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set archive.remember_passwords to while_open or until_exit."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "performance.write_mode" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set performance.write_mode to safe or fast."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } if key == "clipboard.clear_after" => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("Set clipboard.clear_after to off, 30s, 1m or 5m."),
        ),
        CoreError::SettingsInvalidChoice { key, .. } => (
            Kind::SettingsInvalidChoice,
            Some(key.clone()),
            Some("check the field's accepted values and retry"),
        ),
        CoreError::SettingsIo(_) => (
            Kind::SettingsIo,
            None,
            Some("check the settings file path and permissions"),
        ),
        CoreError::SessionSyntax(_) => (
            Kind::SessionSyntax,
            None,
            Some("fix the session TOML and reload"),
        ),
        CoreError::SessionUnsupportedVersion { supported, .. } => (
            Kind::SessionUnsupportedVersion,
            Some(supported.to_string()),
            Some("fix or remove the `version` field in session.toml"),
        ),
        CoreError::SessionUnknownActiveSide(side) => (
            Kind::SessionUnknownActiveSide,
            Some(side.clone()),
            Some("use one of: left, right"),
        ),
        CoreError::SessionIo(_) => (
            Kind::SessionIo,
            None,
            Some("check the session file path and permissions, or attach a session store"),
        ),
        CoreError::KeymapIo(_) => (
            Kind::KeymapIo,
            None,
            Some("check the keymap.toml path and permissions"),
        ),
        CoreError::ConfirmationRequired {
            target,
            subject: ConfirmationSubject::MissingFolder,
        } => (
            Kind::ConfirmationRequired,
            Some(target.clone()),
            Some(
                "re-issue hotlist.create_missing_folder with the same arguments and {\"confirmed\": true}",
            ),
        ),
        CoreError::ConfirmationRequired {
            target,
            subject: ConfirmationSubject::TrashPurge,
        } => (
            Kind::ConfirmationRequired,
            Some(target.clone()),
            Some("re-issue trash.purge with {\"confirmed\": true}, or pass --confirm on the CLI"),
        ),
        CoreError::ConfirmationRequired {
            target,
            subject: ConfirmationSubject::TrashEmpty { .. },
        } => (
            Kind::ConfirmationRequired,
            Some(target.clone()),
            Some("re-issue trash.empty with {\"confirmed\": true}, or pass --confirm on the CLI"),
        ),
        CoreError::ConfirmationRequired {
            target,
            subject:
                ConfirmationSubject::Trash
                | ConfirmationSubject::TrashPermanentFallback(_)
                | ConfirmationSubject::TrashLarge(_),
        } => (
            Kind::ConfirmationRequired,
            Some(target.clone()),
            Some("re-issue file.trash with {\"confirmed\": true}"),
        ),
        CoreError::ConfirmationRequired { target, .. } => (
            Kind::ConfirmationRequired,
            Some(target.clone()),
            Some(
                "re-issue file.delete_permanent with {\"confirmed\": true}, or pass \
                 --yes on the CLI",
            ),
        ),
        CoreError::AlreadyInTrash => (
            Kind::AlreadyInTrash,
            None,
            Some("use Shift+Delete to delete permanently from Trash"),
        ),
        CoreError::StaleInventory => (
            Kind::StaleInventory,
            None,
            Some("re-query TrashWindow and retry with the current generation and selection_revision"),
        ),
        CoreError::InventoryTruncated { .. } => (
            Kind::InventoryTruncated,
            None,
            Some("delete items individually or empty the OS trash directly"),
        ),
        CoreError::DestinationNotLocal { target } => (
            Kind::DestinationNotLocal,
            Some(target.clone()),
            Some("open a local folder in the opposite pane or pass a local destination folder"),
        ),
        CoreError::TrashUnsupported { reason } => (
            Kind::Unsupported {
                reason: sanitize_display_text(reason),
            },
            None,
            Some("open the OS trash in your system file manager"),
        ),
    }
}

pub(crate) fn vfs_error_kind(error: &VfsError) -> quickthorn_api::ApiErrorKind {
    use quickthorn_api::{
        ApiErrorKind as Kind, ArchivePasswordMethod as Method, ArchivePasswordScope as Scope,
    };
    use quickthorn_vfs::{ArchiveEncryptionMethod, ArchivePasswordScope};

    match error {
        VfsError::ArchivePasswordRequired {
            archive,
            scope,
            method,
        } => Kind::ArchivePasswordRequired {
            archive: archive.to_string().into(),
            scope: match scope {
                ArchivePasswordScope::Headers => Scope::Headers,
                ArchivePasswordScope::Members => Scope::Members,
            },
            method: match method {
                ArchiveEncryptionMethod::ZipCrypto => Method::ZipCrypto,
                ArchiveEncryptionMethod::ZipAes => Method::ZipAes,
                ArchiveEncryptionMethod::SevenZAes => Method::SevenZAes,
            },
        },
        VfsError::ArchivePasswordRejected { archive, .. } => Kind::ArchivePasswordRejected {
            archive: archive.to_string().into(),
        },
        VfsError::ArchiveEncryptionUnsupported { method } => Kind::ArchiveEncryptionUnsupported {
            method: (*method).into(),
        },
        VfsError::ArchiveIndexLimit { limit, .. } => Kind::ArchiveIndexLimit {
            limit: (*limit).into(),
        },
        VfsError::ArchiveNeedsLocalFile { size, cap } => Kind::ArchiveNeedsLocalFile {
            size: *size,
            cap: *cap,
        },
        _ => Kind::Vfs,
    }
}

/// Best-effort target extraction from a [`VfsError`] — the failing path when
/// the variant carries one, else `None`.
pub(crate) fn vfs_target(err: &VfsError) -> Option<String> {
    match err {
        VfsError::NotFound { path }
        | VfsError::AccessDenied { path }
        | VfsError::NoMount { path }
        | VfsError::AlreadyExists { path }
        | VfsError::DirectoryNotEmpty { path }
        | VfsError::NotADirectory { path }
        | VfsError::IsADirectory { path }
        | VfsError::LinkRefused { path }
        | VfsError::PrivilegeRequired { path }
        | VfsError::StaleLink { path }
        | VfsError::PathTraversal { path }
        | VfsError::NotRegularFile { path }
        | VfsError::SourceChanged { path }
        | VfsError::VerifyMismatch { path }
        | VfsError::VerifyUnreadable { path, .. }
        | VfsError::Unavailable { path, .. } => Some(path.clone()),
        VfsError::ArchivePasswordRequired { archive, .. }
        | VfsError::ArchivePasswordRejected { archive, .. } => Some(archive.to_string()),
        VfsError::Unsupported { op } => Some((*op).to_owned()),
        // The destination is the useful half: a caller told "cannot rename
        // across a boundary" wants to know where it was trying to land.
        VfsError::CrossDevice { to, .. } => Some(to.clone()),
        VfsError::HostKeyUntrusted { host, port, .. }
        | VfsError::Tls { host, port }
        | VfsError::AuthenticationFailed { host, port }
        | VfsError::HostKeyMismatch { host, port, .. } => Some(format!("{host}:{port}")),
        VfsError::FastCopyFallback { .. }
        | VfsError::InvalidInput { .. }
        | VfsError::Other { .. }
        | VfsError::ArchiveEncryptionUnsupported { .. }
        | VfsError::ArchiveIndexLimit { .. }
        | VfsError::ArchiveNeedsLocalFile { .. }
        | VfsError::Io { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 7.5 scenario: a command failing with a typed core error surfaces
    /// an `ApiError` carrying the failing target and an actionable reason.
    #[test]
    fn cursor_index_out_of_range_converts_to_an_actionable_api_error() {
        let err = CoreError::CursorIndexOutOfRange {
            index: 99,
            total: 3,
        };
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::CursorIndexOutOfRange
        );
        assert_eq!(api_err.target.as_deref(), Some("99"));
        assert!(
            api_err.reason.contains("99") && api_err.reason.contains('3'),
            "reason must name both the offending index and the view size, got: {}",
            api_err.reason
        );
        assert!(
            api_err.action.is_some(),
            "an out-of-range cursor index has an actionable next step"
        );
    }

    #[test]
    fn unknown_tab_converts_to_an_api_error_naming_the_tab() {
        let api_err: quickthorn_api::ApiError = CoreError::UnknownTab(7).into();
        assert_eq!(api_err.kind, quickthorn_api::ApiErrorKind::UnknownTab);
        assert_eq!(api_err.target.as_deref(), Some("7"));
    }

    // ---------------------------------------------------- confirm-trash-delete 1.3 ---

    /// `ConfirmationSubject::PermanentDelete` — `file.delete_permanent`'s own
    /// refusal — must keep the wording this variant already shipped, word
    /// for word, so no existing frontend copy silently changes.
    #[test]
    fn confirmation_required_permanent_delete_keeps_existing_wording() {
        let err = CoreError::ConfirmationRequired {
            target: "/left/beta.txt".to_owned(),
            subject: ConfirmationSubject::PermanentDelete,
        };
        assert_eq!(
            err.to_string(),
            "permanent delete of `/left/beta.txt` requires confirmation",
            "the PermanentDelete wording must be byte-identical to the \
             pre-existing message"
        );
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::ConfirmationRequired
        );
        assert_eq!(api_err.target.as_deref(), Some("/left/beta.txt"));
        assert_eq!(
            api_err.reason,
            "permanent delete of `/left/beta.txt` requires confirmation"
        );
    }

    /// `ConfirmationSubject::Trash` — `file.trash`'s ordinary setting-gated
    /// refusal, every chosen target able to reach the OS trash — must say
    /// so, and must never contain "permanent": trash is recoverable, and a
    /// frontend that rendered this reason verbatim under a "Delete to
    /// Trash?" prompt would otherwise claim permanence for a recoverable
    /// delete (F-group-3 review finding).
    #[test]
    fn confirmation_required_trash_never_claims_permanence() {
        let err = CoreError::ConfirmationRequired {
            target: "/left/beta.txt".to_owned(),
            subject: ConfirmationSubject::Trash,
        };
        let message = err.to_string();
        assert!(
            message.contains("/left/beta.txt"),
            "reason must name the target, got: {message}"
        );
        assert!(
            !message.to_lowercase().contains("permanent"),
            "trash wording must not claim permanence, got: {message}"
        );
        assert_ne!(
            message, "permanent delete of `/left/beta.txt` requires confirmation",
            "the Trash wording must differ from PermanentDelete's"
        );
        let api_err: quickthorn_api::ApiError = err.into();
        // F131: the hint told people to delete permanently instead.
        assert_eq!(
            api_err.action.as_deref(),
            Some("re-issue file.trash with {\"confirmed\": true}")
        );
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::ConfirmationRequired
        );
        assert_eq!(api_err.target.as_deref(), Some("/left/beta.txt"));
        assert_eq!(api_err.reason, message);
    }

    /// `ConfirmationSubject::TrashPermanentFallback` — `file.trash` found
    /// targets whose provider cannot resolve an OS path (ADR-0029's
    /// permanent-delete fallback) — must name those targets and say plainly
    /// they cannot go to the OS trash and would be permanently deleted,
    /// distinct from the other two wordings, and held exactly as it was
    /// (`quickthorn-tui::mode::confirm_trash_prompt` test-locks this marker
    /// phrase).
    #[test]
    fn confirmation_required_with_permanent_subset_names_it_and_warns_of_permanent_delete() {
        let err = CoreError::ConfirmationRequired {
            target: "/left/beta.txt, /left/archive.zip/inner.txt".to_owned(),
            subject: ConfirmationSubject::TrashPermanentFallback(
                "/left/archive.zip/inner.txt".to_owned(),
            ),
        };
        let message = err.to_string();
        assert!(
            message.contains("/left/archive.zip/inner.txt"),
            "reason must name the permanent-subset target, got: {message}"
        );
        assert!(
            message.to_lowercase().contains("os trash")
                && message.to_lowercase().contains("permanently deleted"),
            "reason must state the subset cannot go to the OS trash and would \
             be permanently deleted, got: {message}"
        );
        assert_ne!(
            message,
            "permanent delete of `/left/beta.txt, /left/archive.zip/inner.txt` requires confirmation",
            "the Some-subset wording must differ from the None-subset wording"
        );

        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::ConfirmationRequired
        );
        assert_eq!(
            api_err.target.as_deref(),
            Some("/left/beta.txt, /left/archive.zip/inner.txt"),
            "the wire target stays the full chosen set, not just the subset"
        );
        assert_eq!(api_err.reason, message);
    }

    /// Task 1.3's error-mapping decision: an out-of-set enumerated settings
    /// value (`SettingsError::InvalidChoice`, added by task 1.1) gets its
    /// OWN `ApiErrorKind::SettingsInvalidChoice` rather than being bucketed
    /// under `SettingsSyntax` (the task-1.1 placeholder) or collapsed onto
    /// `SettingsUnknownTheme`. `target` and `reason` must both name the
    /// offending key, per the settings-store spec's "an out-of-set value
    /// earns a typed refusal ... naming the offending key" scenario.
    #[test]
    fn settings_invalid_choice_converts_to_its_own_api_error_kind_naming_the_key() {
        let err = CoreError::from(crate::SettingsError::InvalidChoice {
            key: "panel.sort_key".into(),
            value: "owner".into(),
            expected: "name | ext | size | mtime".into(),
        });
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::SettingsInvalidChoice
        );
        assert_ne!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::SettingsSyntax,
            "an out-of-set value is not a syntax error"
        );
        assert_eq!(api_err.target.as_deref(), Some("panel.sort_key"));
        assert!(
            api_err.reason.contains("panel.sort_key") && api_err.reason.contains("owner"),
            "reason must name both the offending key and value, got: {}",
            api_err.reason
        );
        assert!(api_err.action.is_some());
    }

    /// phase-7-ux-polish review follow-up: the rendered message must state
    /// the parse failure once — the variant's own prefix plus the inner
    /// [`crate::SettingsError::Syntax`] display used to repeat the
    /// "could not be parsed" phrasing.
    #[test]
    fn settings_syntax_renders_the_parse_failure_once() {
        let err = CoreError::from(crate::SettingsError::Syntax {
            path: "/tmp/x/settings.toml".to_owned(),
            reason: "expected an equals sign at line 3".to_owned(),
        });
        let rendered = err.to_string();
        assert_eq!(
            rendered,
            "settings TOML could not be parsed: `/tmp/x/settings.toml`: expected an equals sign at line 3"
        );
        assert_eq!(
            rendered.matches("could not be parsed").count(),
            1,
            "the parse phrasing must appear exactly once, got: {rendered}"
        );
    }

    /// Task 1.6: first-seen SSH host key must surface as a dedicated wire
    /// kind carrying host+port — not the generic `ApiErrorKind::Vfs` bucket.
    /// Task 5.2: it must also carry the presented key's algorithm and complete
    /// fingerprint, the only real trust evidence a TOFU prompt can show.
    #[test]
    fn host_key_untrusted_vfs_error_classifies_to_host_key_untrusted_kind() {
        let host = "sftp.example".to_owned();
        let port = 2222_u16;
        let err = CoreError::Vfs(VfsError::HostKeyUntrusted {
            host: host.clone(),
            port,
            algorithm: "ssh-ed25519".to_owned(),
            fingerprint: "SHA256:fixture".to_owned(),
        });
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::HostKeyUntrusted(Box::new(
                quickthorn_api::PresentedHostKey {
                    host: host.clone(),
                    port,
                    algorithm: "ssh-ed25519".to_owned(),
                    fingerprint: "SHA256:fixture".to_owned(),
                }
            ))
        );
        assert_ne!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::Vfs,
            "untrusted host key must not collapse into generic Vfs"
        );
    }

    /// Task 1.6: changed SSH host key is a distinct refusal kind from
    /// first-seen untrusted (and from generic Vfs).
    /// Task 5.2: the refusal carries the received key's algorithm/fingerprint;
    /// no accept path is implied by the payload.
    #[test]
    fn host_key_mismatch_vfs_error_classifies_to_host_key_mismatch_kind() {
        let host = "nas.local".to_owned();
        let port = 22_u16;
        let err = CoreError::Vfs(VfsError::HostKeyMismatch {
            host: host.clone(),
            port,
            algorithm: "rsa-sha2-512".to_owned(),
            fingerprint: "SHA256:changed".to_owned(),
        });
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::HostKeyMismatch(Box::new(
                quickthorn_api::PresentedHostKey {
                    host: host.clone(),
                    port,
                    algorithm: "rsa-sha2-512".to_owned(),
                    fingerprint: "SHA256:changed".to_owned(),
                }
            ))
        );
        assert_ne!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::Vfs,
            "host key mismatch must not collapse into generic Vfs"
        );
        assert_ne!(
            api_err.kind,
            quickthorn_api::ApiErrorKind::HostKeyUntrusted(Box::new(
                quickthorn_api::PresentedHostKey {
                    host: host.clone(),
                    port,
                    algorithm: "rsa-sha2-512".to_owned(),
                    fingerprint: "SHA256:changed".to_owned(),
                }
            )),
            "mismatch and untrusted must be distinct kinds"
        );
    }

    /// Task 1.6 guard: host-key special-cases must not swallow every Vfs
    /// failure — a plain NotFound still maps to generic `Vfs`.
    #[test]
    fn other_vfs_errors_still_classify_as_generic_vfs() {
        let path = "/missing".to_owned();
        let err = CoreError::Vfs(VfsError::NotFound { path: path.clone() });
        let api_err: quickthorn_api::ApiError = err.into();
        assert_eq!(api_err.kind, quickthorn_api::ApiErrorKind::Vfs);
        assert_eq!(api_err.target.as_deref(), Some(path.as_str()));
    }

    /// Every `CoreError` variant must classify to a DISTINCT `ApiErrorKind`
    /// — the mutation-testing-relevant guard for "map them faithfully, do
    /// not collapse everything into one stringly variant": a `classify` body
    /// that returned the same `Kind` for every arm would still pass a
    /// single-variant test, but not this one.
    #[test]
    fn every_core_error_variant_classifies_to_a_distinct_api_error_kind() {
        let samples = vec![
            CoreError::Vfs(VfsError::NotFound {
                path: "/x".to_owned(),
            }),
            CoreError::Path(
                quickthorn_vfs::VPath::parse("").expect_err("empty path must fail to parse"),
            ),
            CoreError::UnknownTab(1),
            CoreError::UnknownCommand("x".into()),
            CoreError::CommandNotWired("x".into()),
            CoreError::InvalidArguments {
                id: "x".into(),
                message: "bad".into(),
            },
            CoreError::DuplicateCommand("x".into()),
            CoreError::InvalidChord {
                chord: "x".into(),
                reason: "bad".into(),
            },
            CoreError::KeymapSyntax("bad".into()),
            CoreError::KeymapChord {
                binding: 1,
                chord: "x".into(),
                reason: "bad".into(),
            },
            CoreError::KeymapUnknownCommand {
                binding: 1,
                chord: "x".into(),
                command: "y".into(),
            },
            CoreError::LastTabInColumn { side: "left" },
            CoreError::TabLocked { side: "left" },
            CoreError::TabIndexOutOfRange {
                side: "left",
                index: 1,
                count: 1,
            },
            CoreError::UnknownHotlistEntry("x".into()),
            CoreError::HotlistSyntax {
                path: "/tmp/hotlist.toml".into(),
                reason: "bad".into(),
            },
            CoreError::HotlistUnsupportedVersion {
                found: 99,
                supported: 1,
            },
            CoreError::HotlistIo {
                path: "/tmp/hotlist.toml".into(),
                reason: "denied".into(),
            },
            CoreError::UnknownLocation("x".into()),
            CoreError::UnknownRecentSearch { index: 3, len: 1 },
            CoreError::CursorIndexOutOfRange { index: 1, total: 1 },
            CoreError::CursorGenerationMismatch {
                expected: 1,
                actual: 2,
            },
            CoreError::NoWorkspace,
            CoreError::SuggestionsStoreInactive,
            CoreError::ListingTimeout,
            CoreError::SettingsSyntax("bad".into()),
            CoreError::SettingsUnsupportedVersion {
                found: 99,
                supported: 1,
            },
            CoreError::SettingsUnknownTheme("neon".into()),
            CoreError::SettingsInvalidChoice {
                key: "panel.sort_key".into(),
                value: "owner".into(),
                expected: "name | ext | size | mtime".into(),
            },
            CoreError::SettingsIo("denied".into()),
            CoreError::SessionSyntax("bad".into()),
            CoreError::SessionUnsupportedVersion {
                found: 99,
                supported: 1,
            },
            CoreError::SessionUnknownActiveSide("middle".into()),
            CoreError::SessionIo("no session store configured".into()),
            CoreError::KeymapIo("denied".into()),
            // The attempt refusals are their own kinds, never one shared
            // "attempts failed" bucket: an admission overflow, a full
            // subscriber list, an unknown id and a refused worker are four
            // different conditions with four different recoveries.
            CoreError::ConnectionAttemptBusy { limit: 32 },
            CoreError::ConnectionAttemptSubscriberLimit {
                attempt: 7,
                limit: 32,
            },
            CoreError::ConnectionAttemptNotFound { attempt: 7 },
            CoreError::ConnectionAttemptWorkerSpawn {
                reason: "resource temporarily unavailable".into(),
            },
            CoreError::FolderTargetStale,
            CoreError::PairSideInvalid {
                id: "pair".into(),
                dynamic_errors: Vec::new(),
                sides: vec![quickthorn_api::PairSide::Left],
                reason: "missing".into(),
            },
            CoreError::PairSideRequired {
                id: "pair".into(),
                left: "/a".into(),
                right: "/b".into(),
            },
            CoreError::GroupExceedsTabLimit {
                group_id: "g".into(),
                eligible: 20,
                limit: 16,
            },
            CoreError::GroupEmpty {
                group_id: "g".into(),
            },
            CoreError::GroupNothingOpened {
                group_id: "g".into(),
                detail: Box::new(quickthorn_api::GroupNothingOpened {
                    eligible: 1,
                    entries: Vec::new(),
                    not_attempted: 0,
                    skipped_pairs: 0,
                }),
            },
            CoreError::NothingToUndoOpen,
        ];

        let kinds: Vec<quickthorn_api::ApiErrorKind> = samples
            .into_iter()
            .map(|err| quickthorn_api::ApiError::from(err).kind)
            .collect();
        let distinct: std::collections::HashSet<_> = kinds.iter().collect();
        assert_eq!(
            distinct.len(),
            kinds.len(),
            "every CoreError variant sampled here must map to a distinct ApiErrorKind, got: {kinds:?}"
        );
    }
}

#[cfg(test)]
mod sanitize_tests {
    use super::sanitize_display_text;

    /// A secret that appears ONLY in error text must not reach the wire. The
    /// positive control (`the value is present before sanitizing`) is what
    /// makes the negative assertion meaningful.
    const SECRET: &str = "sup3r-secret-xyzzy";

    #[test]
    fn url_userinfo_never_survives_sanitizing() {
        let raw = format!(
            "gvfs mount failed for smb://alice:{SECRET}@nas.local/Public: permission denied"
        );
        assert!(
            raw.contains(SECRET),
            "fixture sanity: the raw text really carries the secret"
        );
        let sanitized = sanitize_display_text(&raw);
        assert!(
            !sanitized.contains(SECRET),
            "URL user-info must be redacted, got: {sanitized}"
        );
        assert!(
            sanitized.contains("REDACTED@nas.local/Public"),
            "the host and path must survive redaction, got: {sanitized}"
        );
    }

    #[test]
    fn credential_assignments_are_redacted_in_every_spelling() {
        for raw in [
            format!("mount failed: password={SECRET}"),
            format!("mount failed: --password {SECRET}"),
            format!("mount failed: password = {SECRET}"),
            format!("store rejected passwd: '{SECRET}'"),
            format!("token={SECRET}; retry"),
            format!("credential = {SECRET}"),
        ] {
            assert!(raw.contains(SECRET), "fixture sanity: {raw}");
            let sanitized = sanitize_display_text(&raw);
            assert!(
                !sanitized.contains(SECRET),
                "a credential assignment must be redacted, got: {sanitized}"
            );
            assert!(
                sanitized.contains("REDACTED"),
                "the redaction must be visible rather than silent, got: {sanitized}"
            );
        }
    }

    #[test]
    fn ordinary_diagnostic_text_crosses_unchanged() {
        // The sanitizer must not mangle the paths, hosts and op names every
        // other error already carries.
        for raw in [
            "no such file: /home/alice/Documents/report.pdf",
            "permission denied for nas.local:/media",
            "the connection attempt was cancelled before it finished",
            "connection `nas` supplies record id `c0123` on create",
        ] {
            assert_eq!(
                sanitize_display_text(raw),
                raw,
                "ordinary text must survive sanitizing"
            );
        }
    }

    #[test]
    fn control_characters_are_neutralized() {
        let raw = "listing failed\r\ninjected: \u{1b}[31mred\u{1b}[0m\tend";
        let sanitized = sanitize_display_text(raw);
        assert!(
            !sanitized.chars().any(|character| character.is_control()),
            "a control character must never reach display text, got: {sanitized:?}"
        );
        assert!(
            sanitized.contains("listing failed") && sanitized.contains("injected"),
            "the text itself must survive, got: {sanitized}"
        );
    }

    /// The conversion every core failure crosses applies the sanitizer, so a
    /// `VfsError` whose message echoed a credential cannot leak it through
    /// `ApiError::reason`.
    #[test]
    fn api_error_reason_is_sanitized() {
        let err = crate::CoreError::Vfs(quickthorn_vfs::VfsError::Other {
            message: format!("connect failed: sftp://alice:{SECRET}@nas.local/"),
        });
        let api: quickthorn_api::ApiError = err.into();
        assert!(
            !api.reason.contains(SECRET),
            "the wire reason must be sanitized, got: {}",
            api.reason
        );
        let encoded = serde_json::to_string(&api).expect("ApiError serializes");
        assert!(
            !encoded.contains(SECRET),
            "the serialized failure must not carry the secret: {encoded}"
        );
    }
}
