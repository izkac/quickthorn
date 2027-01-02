//! [`Tab`]: one pane column's open directory (Task 5.2) — a
//! [`ListingSession`], a cursor, a selection set, and directory history, all
//! owned together so switching tabs restores exactly what that tab was
//! doing (workspace-session spec).

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

use quickthorn_api::{Row, WindowResult};
use quickthorn_vfs::VPath;

use crate::listing::{EntryId, SortDirection, SortKey};
use crate::session::{DirectoryCompareView, ListingSession};
use crate::view_shape::ViewShape;

/// Where the cursor rests in the view.
///
/// The parent entry has no [`EntryId`]. A magic id or a name match would
/// alias a real row, so the tab stores the two cases as different variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabCursor {
    Parent,
    Entry(EntryId),
}

fn parent_row() -> Row {
    Row {
        name: "..".to_owned(),
        size: 0,
        is_dir: true,
        is_symlink: false,
        is_hidden: false,
        mtime: None,
        selected: false,
        pending_cut: false,
        dir_size_computed: false,
        dir_size_pending: false,
        is_parent: true,
        match_line: None,
        match_column: None,
        entry_token: None,
        file_color: None,
        content_identity: None,
        entry_kind: None,
    }
}

use super::history::{History, HistoryMode};

// `find_id_by_basename` used to live here: a per-row locked scan that
// resolved a basename without reporting which enumeration the id belonged
// to. Restore-rebind and both find paths now go through
// `ListingSession::resolve_basenames`, which returns the ids and their epoch
// from one lock hold, so a caller can file them under the right enumeration
// (ADR-0011).

/// Stable identity for one [`Tab`] within its pane column, independent of
/// its position in the column's tab strip.
///
/// Task 5.8 (workspace event bus): a tab's position can change out from
/// under it (closing an earlier tab shifts every later index down), so
/// republished events tag their origin with this instead of a `Vec` index —
/// otherwise a stale pump thread for a just-replaced session could end up
/// labeling its trailing events with whatever tab now occupies its OLD
/// index, misattributing them. Assigned once by
/// [`super::Workspace`]'s monotonic counter and never reused.
///
/// Group 7: this type now lives in `quickthorn-api` (`quickthorn_api::TabId`) and is
/// re-exported here — it crosses the wire as `Query::ListWindow`'s
/// addressing key, so it belongs with the rest of the public identity types
/// rather than as a second, parallel definition with a boundary conversion.
pub use quickthorn_api::TabId;

/// One open directory within a pane column: its live [`ListingSession`], a
/// cursor (at most one entry, by stable [`EntryId`] — Task 5.7), a
/// selection set (storage only; toggle/pattern/invert semantics are group
/// 6's), and per-tab back/forward [`History`] (Task 5.5).
pub struct FileTab {
    id: TabId,
    /// The full logical path this tab is showing — NOT necessarily
    /// identical to `session.path()`, which may be a provider-relative path
    /// once a session is opened through a non-root mount (see
    /// `super::open_session`'s doc comment). This field is the one source
    /// of truth for "where is this tab", used for parent/root computation,
    /// hotlist entries, and history.
    path: VPath,
    session: ListingSession,
    /// True when [`super::navigation::parent_target_of`] says this directory
    /// has a parent. The workspace stamps it whenever the path is installed.
    /// The parent row is derived from this flag, never stored in the table.
    has_parent: bool,
    cursor: Option<TabCursor>,
    /// Basename of the entry [`Self::cursor`] names, captured when the
    /// cursor is placed. A watch `Rescan` reassigns every `EntryId`, so the
    /// id alone cannot survive it — the name is what the tab rebinds onto
    /// when it reconciles (Total Commander's reread keeps the cursor on the
    /// same file). Kept in lockstep with `cursor` by [`Self::record_cursor`]
    /// and cleared wherever `cursor` is.
    cursor_basename: Option<String>,
    /// An early automatic fallback may yield to the queued arrival preset;
    /// explicit user placement clears this through `write_cursor`.
    provisional_cursor: bool,
    selection: HashSet<EntryId>,
    /// Bumped on every selection mutation so summary queries can key a cache.
    selection_revision: u64,
    /// Bumped when the USER changes what this tab is looking at: moving the
    /// cursor, re-sorting, filtering, or navigating.
    ///
    /// Deliberately not [`ListingSession::generation`], which also bumps on
    /// every landed watch batch — background churn is not the user changing
    /// their mind, and an operation reconciling its own move's removals would
    /// otherwise always look superseded. Deliberately not
    /// [`Self::selection_revision`] either, which only covers marks. This is
    /// the "has the user's context moved on" signal
    /// `pane-operation-reconciliation` compares against; nothing before it
    /// had one.
    context_revision: u64,
    summary_cache: Option<CachedSelectionSummary>,
    /// How many times this tab walked selected entries to build a summary.
    summary_scan_count: u64,
    /// View rows the `newest-file` landing compared (one pass per landing).
    newest_file_visits: u64,
    /// favorite-places: a shared recovery retry still arriving in this
    /// session, with the arrival preset it carries. `Some` from the retry
    /// until the arrival succeeds or is abandoned:
    ///
    /// | transition | rule |
    /// | --- | --- |
    /// | shared retry installs this session | `Some(recovery tab's preset)` |
    /// | activation with preset B reaches the tab | B reapplied, arrival keeps B |
    /// | activation without a preset reaches it | view and arrival unchanged |
    /// | listing Failed (window-poll conversion) | recovery tab keeps the preset |
    /// | provider lost, phase not Complete | recovery tab keeps the preset |
    /// | provider lost after Complete, before a window poll saw success | recovery tab keeps the preset |
    /// | window poll sees Complete, no provider loss | arrival succeeded: `None` |
    /// | listing Cancelled | abandoned: a later recovery has no preset |
    /// | navigation (incl. Back, a place activation navigating it) | replaced: `None` |
    /// | tab closed | dropped with the tab |
    ///
    /// Never persisted.
    recovery_arrival: Option<RecoveryArrival>,
    /// Cached [`ListingSession::enumeration_epoch`] as of the last time this
    /// tab reconciled against it — see [`Self::sync_enumeration_epoch`].
    enumeration_epoch: u64,
    /// Cursor landing queued until the listing is complete (session restore,
    /// or navigation's own placement). Cleared after a successful
    /// [`Self::try_rebind_pending`].
    pending_cursor: Option<PendingCursor>,
    /// Selection basenames to rebind once the listing is complete. `None`
    /// means no pending restore; `Some` (even empty) means restore ran and
    /// should replace the selection when the listing settles.
    pending_selected_names: Option<Vec<String>>,
    /// Find-results view overlay (`find.feed_to_listbox`): when set, the tab
    /// renders the workspace find session's hits instead of its directory
    /// listing, which stays alive underneath. Runtime-only — session
    /// persistence captures the underlying directory, never this overlay.
    find_view: Option<FindViewState>,
    /// Core-owned keyboard Shift-range session: original anchor, additive
    /// flag, and the selection captured when the gesture started.
    keyboard_range: Option<KeyboardRangeSession>,
    /// Last context-menu scope, validated by `select.context_validate`.
    context_scope: Option<CapturedContextScope>,
    pub(super) quick_search: super::quick_search::QuickSearchState,
}

/// A tab owns exactly one live route. Catalogue and Unavailable routes have
/// no listing session.
pub struct Tab {
    id: TabId,
    history: History,
    state: TabState,
    route_generation: u64,
    /// Weak captures can recheck route ownership off Workspace; closing the tab
    /// drops the last strong handle without a separate cancellation callback.
    route_liveness: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// UX-31: a locked tab cannot be closed, and navigating it opens the
    /// destination in a new tab beside it instead (Total Commander's locked
    /// tab). Session-scoped: not persisted.
    locked: bool,
    /// The sort chosen for this tab, independent of a favorite's arrival view.
    pub(super) preferred_sort: Option<(SortKey, SortDirection)>,
    /// Details/Thumbnails, column set and grid width. Session-scoped, like
    /// `locked`: not persisted.
    pub(super) view: TabView,
}

/// A tab's presentation choices (`view.thumbnails_toggle`, `view.column_set`,
/// `view.grid_columns`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TabView {
    pub mode: quickthorn_api::PaneViewMode,
    pub manual_route: Option<u64>,
    /// `None` follows `ui.default_column_set`.
    pub column_set: Option<quickthorn_api::ColumnSetId>,
    pub grid_columns: u32,
    pub group_by: quickthorn_api::GroupBy,
}

impl Default for TabView {
    fn default() -> Self {
        Self {
            mode: quickthorn_api::PaneViewMode::Details,
            manual_route: None,
            column_set: None,
            grid_columns: 4,
            group_by: Default::default(),
        }
    }
}

/// Pinned Git revision metadata owned by a `TabState::File` browsing a commit tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TabRevision {
    pub mount_point: VPath,
    pub repo_root: String,
    pub commit_oid: String,
    pub short_oid: String,
    pub requested_ref: String,
}

enum TabState {
    File {
        file: Box<FileTab>,
        remote: Option<quickthorn_api::RemoteRouteIdentity>,
        revision: Option<TabRevision>,
    },
    Catalogue(quickthorn_api::PaneRoute),
    Unavailable(Box<UnavailableTab>),
    Trash(Option<Box<crate::trash_session::TrashSession>>),
}

/// Core-only state for a [`quickthorn_api::PaneRoute::Unavailable`] tab (Task 2.1,
/// `workspace-network-recovery`): a known remote destination that cannot
/// currently be listed. Never a [`ListingSession`], never [`EntryId`]s — see
/// design decision 1, "Unavailable is a route state, never a local path
/// substitution".
pub(super) struct UnavailableTab {
    /// The destination VPath, e.g. under the core-owned `/remote/sftp`
    /// namespace.
    path: VPath,
    /// The authoritative endpoint identity, when known. `None` only for
    /// "known remote, unresolved endpoint" (task 2.2/2.3): core never
    /// guesses one.
    remote: Option<quickthorn_api::RemoteRouteIdentity>,
    cause: quickthorn_api::UnavailableCause,
    /// Intended cursor basename — retained destination/basename intent
    /// (persisted state SHALL contain this, never stale rows or `EntryId`s).
    cursor_name: Option<String>,
    /// Intended selection basenames.
    selected_names: Vec<String>,
    /// Bounded last-loaded context: plain presentation rows, never a live
    /// listing. `None` when there is nothing meaningful to show — a cold
    /// restart/no-cache state (task 2.x) OR a live route whose listing
    /// failed before ever landing a row (task 3.1's deferral 1: a missing/
    /// denied folder fails on the FIRST enumeration attempt, by
    /// construction before any batch can land — see
    /// `session::enumerate_worker`'s doc comment). `Some` (always non-
    /// empty) is a genuine cached interruption — a route that WAS live,
    /// HAD rows, and then lost its provider (task 3.1's deferral 2).
    /// Capped at [`quickthorn_api::MAX_ROW_WINDOW_LEN`]. Runtime-only: never
    /// persisted (session schema carries destination/basename intent
    /// only).
    cached: Option<Vec<Row>>,
    /// favorite-places: the arrival preset of a remote place whose first
    /// attempt failed in this tab, applied by the shared retry that first
    /// installs a session here. Any navigation replaces this state and drops
    /// it; never persisted, so restore never reapplies it.
    arrival_preset: Option<quickthorn_api::FavoriteViewPreset>,
}

impl UnavailableTab {
    fn route(&self) -> quickthorn_api::PaneRoute {
        quickthorn_api::PaneRoute::Unavailable {
            path: self.path.display().into(),
            remote: self.remote.clone(),
            cause: self.cause,
            has_cached_context: self.cached.is_some(),
        }
    }
    pub(super) fn cursor_name(&self) -> Option<&str> {
        self.cursor_name.as_deref()
    }
    pub(super) fn selected_names(&self) -> &[String] {
        &self.selected_names
    }
    /// The retained endpoint identity, when known (task 2.4: what a
    /// reconnect's freshly connected identity is compared against before any
    /// rebind — never a near-match endpoint).
    pub(super) fn remote(&self) -> Option<&quickthorn_api::RemoteRouteIdentity> {
        self.remote.as_ref()
    }
    /// The arrival preset a failed remote place left here, if any.
    pub(super) fn arrival_preset(&self) -> Option<&quickthorn_api::FavoriteViewPreset> {
        self.arrival_preset.as_ref()
    }
}

impl Tab {
    pub(super) fn new(id: TabId, path: VPath, session: ListingSession) -> Self {
        Self {
            id,
            history: History::new(),
            state: TabState::File {
                file: Box::new(FileTab::new(id, path, session)),
                remote: None,
                revision: None,
            },
            route_generation: 0,
            route_liveness: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            locked: false,
            preferred_sort: None,
            view: TabView::default(),
        }
    }

    pub(super) fn catalogue(id: TabId, route: quickthorn_api::PaneRoute) -> crate::Result<Self> {
        if let quickthorn_api::PaneRoute::Unavailable {
            path,
            remote,
            cause,
            ..
        } = route
        {
            let path = VPath::parse(path.as_str())?;
            return Ok(Self::unavailable(id, path, remote, cause, None, Vec::new()));
        }
        if matches!(
            route,
            quickthorn_api::PaneRoute::File { .. }
                | quickthorn_api::PaneRoute::Trash { .. }
                | quickthorn_api::PaneRoute::GitRevision { .. }
        ) {
            return Err(crate::CoreError::InvalidArguments {
                id: "route".into(),
                message: "route requires its dedicated session state".into(),
            });
        }
        Ok(Self {
            id,
            history: History::new(),
            state: TabState::Catalogue(route),
            route_generation: 0,
            route_liveness: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            locked: false,
            preferred_sort: None,
            view: TabView::default(),
        })
    }

    /// Build a fresh [`TabState::Unavailable`] tab: a known remote
    /// destination that cannot currently be listed, retaining its endpoint
    /// identity, relative path, cause and destination/basename intent.
    /// Never touches a provider.
    pub(super) fn unavailable(
        id: TabId,
        path: VPath,
        remote: Option<quickthorn_api::RemoteRouteIdentity>,
        cause: quickthorn_api::UnavailableCause,
        cursor_name: Option<String>,
        selected_names: Vec<String>,
    ) -> Self {
        Self {
            id,
            history: History::new(),
            state: TabState::Unavailable(Box::new(UnavailableTab {
                path,
                remote,
                cause,
                cursor_name,
                selected_names,
                cached: None,
                arrival_preset: None,
            })),
            route_generation: 0,
            route_liveness: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            locked: false,
            preferred_sort: None,
            view: TabView::default(),
        }
    }

    pub fn id(&self) -> TabId {
        self.id
    }

    /// Whether the tab is locked (UX-31).
    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub(super) fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// Create a fresh Trash tab placeholder whose liveness/generation are
    /// returned so the caller can spawn enumeration before installing the session.
    pub(super) fn new_trash_placeholder(
        id: TabId,
    ) -> (Self, std::sync::Weak<std::sync::atomic::AtomicU64>, u64) {
        let liveness = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let weak = std::sync::Arc::downgrade(&liveness);
        let tab = Self {
            id,
            history: History::new(),
            state: TabState::Trash(None),
            route_generation: 0,
            route_liveness: liveness,
            locked: false,
            preferred_sort: None,
            view: TabView::default(),
        };
        (tab, weak, 0)
    }

    pub fn is_trash(&self) -> bool {
        matches!(self.state, TabState::Trash(_))
    }

    pub(crate) fn trash_session(&self) -> Option<&crate::trash_session::TrashSession> {
        match &self.state {
            TabState::Trash(Some(session)) => Some(session),
            _ => None,
        }
    }

    pub(super) fn prepare_trash_transition(
        &mut self,
        mode: HistoryMode,
    ) -> (std::sync::Weak<std::sync::atomic::AtomicU64>, u64) {
        self.history.record(self.route(), mode);
        self.state = TabState::Trash(None);
        self.advance_route_generation();
        (self.route_liveness(), self.route_generation)
    }

    pub(super) fn install_trash_session(&mut self, session: crate::trash_session::TrashSession) {
        self.state = TabState::Trash(Some(Box::new(session)));
    }

    /// True while the tab shows an Unavailable route: recovery re-opens the
    /// same destination, which a lock must not redirect.
    pub(super) fn is_unavailable(&self) -> bool {
        matches!(self.state, TabState::Unavailable(_))
    }

    pub fn file(&self) -> crate::Result<&FileTab> {
        match &self.state {
            TabState::File { file, .. } => Ok(file),
            TabState::Catalogue(_) | TabState::Trash(_) => Err(crate::CoreError::NotFileRoute),
            TabState::Unavailable(u) => Err(crate::CoreError::UnavailableRoute {
                cause: u.cause,
                target: u.path.display(),
            }),
        }
    }

    pub fn file_mut(&mut self) -> crate::Result<&mut FileTab> {
        match &mut self.state {
            TabState::File { file, .. } => Ok(file),
            TabState::Catalogue(_) | TabState::Trash(_) => Err(crate::CoreError::NotFileRoute),
            TabState::Unavailable(u) => Err(crate::CoreError::UnavailableRoute {
                cause: u.cause,
                target: u.path.display(),
            }),
        }
    }

    /// This tab's live remote destination, when it is a `File` tab with a
    /// known remote identity — `None` for a local tab, a Catalogue tab, or
    /// one already `Unavailable`. The read-only precondition check task
    /// 3.4's `settle_lost_provider_tab` (`session_persist.rs`) uses before
    /// asking the provider whether this mount's retry has been lost, so a
    /// local tab's poll never reaches the provider at all.
    pub(super) fn live_remote_path(&self) -> Option<&VPath> {
        match &self.state {
            TabState::File {
                file,
                remote: Some(_),
                ..
            } => Some(file.path()),
            TabState::File { remote: None, .. }
            | TabState::Catalogue(_)
            | TabState::Unavailable(_)
            | TabState::Trash(_) => None,
        }
    }

    /// This tab's [`UnavailableTab`] state, when it is one — the read-only
    /// counterpart to [`Self::file`] for the choke points that need the
    /// retained destination/basename intent instead of a refusal
    /// (`capture_tab`'s session snapshot).
    pub(super) fn unavailable_state(&self) -> Option<&UnavailableTab> {
        match &self.state {
            TabState::Unavailable(u) => Some(u),
            TabState::File { .. } | TabState::Catalogue(_) | TabState::Trash(_) => None,
        }
    }

    pub fn route(&self) -> quickthorn_api::PaneRoute {
        match &self.state {
            TabState::File {
                file,
                remote,
                revision,
            } => {
                if let Some(rev) = revision {
                    let relative_path = super::git_revision::relative_path_from_mount(
                        &rev.mount_point,
                        file.path(),
                    );
                    quickthorn_api::PaneRoute::GitRevision {
                        path: file.path().display().into(),
                        repo_root: rev.repo_root.clone(),
                        commit_oid: rev.commit_oid.clone(),
                        short_oid: rev.short_oid.clone(),
                        requested_ref: rev.requested_ref.clone(),
                        relative_path,
                    }
                } else {
                    quickthorn_api::PaneRoute::File {
                        path: file.path().display().into(),
                        remote: remote.clone(),
                    }
                }
            }
            TabState::Catalogue(route) => route.clone(),
            TabState::Unavailable(u) => u.route(),
            TabState::Trash(session) => {
                let (filter, cursor) = session
                    .as_ref()
                    .map_or_else(|| (String::new(), None), |s| s.route_state());
                quickthorn_api::PaneRoute::Trash { filter, cursor }
            }
        }
    }

    pub fn history(&self) -> &History {
        &self.history
    }
    pub fn route_generation(&self) -> u64 {
        self.route_generation
    }

    pub(super) fn route_liveness(&self) -> std::sync::Weak<std::sync::atomic::AtomicU64> {
        std::sync::Arc::downgrade(&self.route_liveness)
    }

    fn advance_route_generation(&mut self) {
        self.route_generation = self.route_generation.wrapping_add(1);
        self.route_liveness
            .store(self.route_generation, std::sync::atomic::Ordering::Release);
    }
    pub(super) fn seed_history(
        &mut self,
        back: Vec<quickthorn_api::PaneRoute>,
        forward: Vec<quickthorn_api::PaneRoute>,
    ) {
        self.history = History::from_stacks(back, forward);
    }
    pub(super) fn peek_history_back(&self) -> Option<&quickthorn_api::PaneRoute> {
        self.history.peek_back()
    }
    pub(super) fn peek_history_forward(&self) -> Option<&quickthorn_api::PaneRoute> {
        self.history.peek_forward()
    }
    pub(super) fn set_remote_identity(
        &mut self,
        identity: Option<quickthorn_api::RemoteRouteIdentity>,
    ) {
        if let TabState::File { remote, .. } = &mut self.state {
            *remote = identity;
        }
    }

    pub(super) fn git_revision(&self) -> Option<&TabRevision> {
        match &self.state {
            TabState::File { revision, .. } => revision.as_ref(),
            _ => None,
        }
    }

    pub(super) fn set_git_revision(&mut self, rev: Option<TabRevision>) {
        if let TabState::File { revision, .. } = &mut self.state {
            *revision = rev;
        }
    }

    /// Record whether this file tab's directory has a parent entry.
    pub(super) fn set_has_parent(&mut self, has_parent: bool) {
        if let Ok(file) = self.file_mut() {
            file.set_has_parent(has_parent);
        }
    }
    pub(super) fn apply_navigation(
        &mut self,
        path: VPath,
        session: ListingSession,
        mode: HistoryMode,
    ) {
        self.history.record(self.route(), mode);
        match &mut self.state {
            TabState::File {
                file,
                remote,
                revision,
            } => {
                let keep_revision = revision
                    .as_ref()
                    .is_some_and(|rev| path.segments().starts_with(rev.mount_point.segments()));
                file.apply_navigation(path, session);
                *remote = None;
                if !keep_revision {
                    *revision = None;
                }
            }
            TabState::Catalogue(_) | TabState::Unavailable(_) | TabState::Trash(_) => {
                self.state = TabState::File {
                    file: Box::new(FileTab::new(self.id, path, session)),
                    remote: None,
                    revision: None,
                }
            }
        }
        self.advance_route_generation();
    }
    /// Navigate this tab to an Unavailable remote route (`Command::NavigateRoute`
    /// with `PaneRoute::Unavailable`) — no provider I/O, exactly like
    /// [`Self::apply_catalogue`]. A fresh navigation carries no retained
    /// cursor/selection intent, matching a freshly opened file tab having no
    /// cursor either; retained intent is what session restore seeds
    /// (task 2.2/2.3).
    pub(super) fn apply_unavailable(
        &mut self,
        path: VPath,
        remote: Option<quickthorn_api::RemoteRouteIdentity>,
        cause: quickthorn_api::UnavailableCause,
        mode: HistoryMode,
        cursor_name: Option<String>,
        selected_names: Vec<String>,
    ) {
        self.history.record(self.route(), mode);
        self.state = TabState::Unavailable(Box::new(UnavailableTab {
            path,
            remote,
            cause,
            cursor_name,
            selected_names,
            cached: None,
            arrival_preset: None,
        }));
        self.advance_route_generation();
    }
    /// Refine (or update) an already-Unavailable tab's cause in place —
    /// task 2.4's "denied/missing folder is distinct from transport
    /// failure" reclassification, and task 2.5's deliberate-disconnect
    /// marker on a tab that was already Unavailable on the disconnected
    /// mount. Unlike [`Self::apply_unavailable`] this is never a fresh
    /// navigation: path, remote identity and retained cursor/selection
    /// intent are all left exactly as they were, and no history entry is
    /// recorded — only the reason changes, not the destination.
    ///
    /// A no-op on a tab that is not currently `Unavailable`.
    ///
    /// Mutates tab state directly, same as every other tab-state change in
    /// this module — it does **not** mark the session dirty itself. Every
    /// call site must call `Workspace::mark_session_dirty` right after, or a
    /// later flush (or a drop with nothing else dirty) can persist the
    /// cause this just replaced (group-2 review fix 1).
    pub(super) fn reclassify_unavailable(&mut self, cause: quickthorn_api::UnavailableCause) {
        if let TabState::Unavailable(u) = &mut self.state {
            u.cause = cause;
        }
    }
    /// Keep a failed remote place's arrival preset on this Unavailable tab
    /// (see [`UnavailableTab::arrival_preset`]). A no-op on any other route.
    pub(super) fn keep_arrival_preset(
        &mut self,
        preset: Option<quickthorn_api::FavoriteViewPreset>,
    ) {
        if let TabState::Unavailable(u) = &mut self.state {
            u.arrival_preset = preset;
        }
    }
    /// A LIVE remote tab's listing settled [`crate::EnumerationPhase::Failed`]
    /// (remote-recovery spec deferral: `open_session`/`open_sftp_session`
    /// never preflight a network target, so a missing/denied folder on a
    /// reachable endpoint only ever surfaces here, once the background
    /// listing itself fails — never as a synchronous navigate-time `Err`).
    /// Become Unavailable with `cause`, retaining THIS SAME destination and
    /// a basename cursor/selection intent captured the same way session
    /// capture does (`cursor_row_within_epoch` / `rows_within_epoch`), so a
    /// later reconnect can rebind them exactly like a restored tab's.
    ///
    /// `cached`: up to [`quickthorn_api::MAX_ROW_WINDOW_LEN`] rows the caller
    /// already read from the failed listing before calling this — always
    /// `Some` (even an empty `Vec`) here, never `None`: this method only
    /// ever runs on a tab that WAS live, which is exactly the "stale
    /// context" case [`UnavailableTab::cached`]'s doc comment
    /// distinguishes from a cold restart's `None` (remote-recovery spec,
    /// "Connection drops after listing").
    ///
    /// A no-op (returns `false`, changes nothing) unless this tab is
    /// currently `File` with a known remote identity — never converts a
    /// local or catalogue tab, and never touches an already-Unavailable one
    /// (nothing here refines an existing cause; see
    /// [`Self::reclassify_unavailable`] for that).
    pub(super) fn fail_live_remote_to_unavailable(
        &mut self,
        cause: quickthorn_api::UnavailableCause,
        cached: Vec<Row>,
    ) -> bool {
        let TabState::File { file, remote, .. } = &self.state else {
            return false;
        };
        let Some(remote) = remote.clone() else {
            return false;
        };
        let path = file.path().clone();
        let cursor_name = file.cursor_row_within_epoch().map(|row| row.name);
        let selection: Vec<_> = file.selection().iter().copied().collect();
        let selected_names = file
            .rows_within_epoch(&selection)
            .unwrap_or_default()
            .into_iter()
            .map(|row| row.name)
            .collect();
        self.state = TabState::Unavailable(Box::new(UnavailableTab {
            path,
            remote: Some(remote),
            cause,
            cursor_name,
            selected_names,
            // Empty is "nothing to show" — the same signal as a cold
            // restart's `None`, not a cached interruption (a listing that
            // fails before ever landing a row, task 3.1's deferral 1, is
            // exactly this case; see `UnavailableTab::cached`'s doc
            // comment).
            cached: (!cached.is_empty()).then_some(cached),
            // A retry still arriving keeps its preset, unless cancelled.
            arrival_preset: file
                .recovery_arrival
                .as_ref()
                .filter(|_| {
                    file.session().enumeration_phase() != crate::EnumerationPhase::Cancelled
                })
                .and_then(|arrival| arrival.preset.clone()),
        }));
        self.advance_route_generation();
        true
    }
    pub(super) fn apply_catalogue(
        &mut self,
        route: quickthorn_api::PaneRoute,
        mode: HistoryMode,
    ) -> crate::Result<()> {
        if matches!(
            route,
            quickthorn_api::PaneRoute::File { .. }
                | quickthorn_api::PaneRoute::Trash { .. }
                | quickthorn_api::PaneRoute::GitRevision { .. }
        ) {
            return Err(crate::CoreError::NotFileRoute);
        }
        self.history.record(self.route(), mode);
        self.state = TabState::Catalogue(route);
        self.advance_route_generation();
        Ok(())
    }
    pub(super) fn set_catalogue_filter(&mut self, pattern: &str) -> bool {
        match &mut self.state {
            TabState::Catalogue(
                quickthorn_api::PaneRoute::Network { filter, .. }
                | quickthorn_api::PaneRoute::Server { filter, .. },
            ) => {
                *filter = pattern.into();
                true
            }
            _ => false,
        }
    }
    pub(super) fn set_catalogue_cursor(&mut self, cursor: Option<String>) -> crate::Result<()> {
        match &mut self.state {
            TabState::Catalogue(
                quickthorn_api::PaneRoute::Network {
                    cursor: current, ..
                }
                | quickthorn_api::PaneRoute::Server {
                    cursor: current, ..
                },
            ) => {
                *current = cursor;
                Ok(())
            }
            _ => Err(crate::CoreError::InvalidArguments {
                id: "catalogue.cursor".into(),
                message: "this action requires a catalogue route".into(),
            }),
        }
    }
    pub(crate) fn try_rebind_pending(&mut self) {
        if let Ok(file) = self.file_mut() {
            file.try_rebind_pending();
        }
    }
    pub(crate) fn find_view(&self) -> Option<&FindViewState> {
        self.file().ok().and_then(FileTab::find_view)
    }
    pub(super) fn sync_enumeration_epoch(&mut self) -> bool {
        self.file_mut().is_ok_and(FileTab::sync_enumeration_epoch)
    }
}

/// State for a tab's find-results overlay (UX-10): the tab's own row order
/// over the find session's hits, its cursor, and its marks. Find windows
/// carry no [`EntryId`]s, so the listing cursor/selection machinery is
/// bypassed while this is active; marks are hit ids (a hit's discovery
/// number), which no sort can move onto another hit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FindViewState {
    /// Row position of the cursor in this tab's view of the hits.
    pub cursor: usize,
    /// Hit ids in row order for the hits that existed at the last sort;
    /// `None` = discovery order. Rows past its end are hits found since,
    /// appended in discovery order (row == hit id there, because `order`
    /// is a permutation of `0..order.len()`).
    pub order: Option<Vec<usize>>,
    /// The sort `order` was built with; `None` = discovery order.
    pub sort: Option<(crate::listing::SortKey, crate::listing::SortDirection)>,
    /// Bumped on every re-sort, so the fed window's generation moves on
    /// when the rows reorder without a new hit.
    pub order_generation: u64,
    /// Marked hits, by hit id.
    pub selected: std::collections::BTreeSet<usize>,
    /// Bumped on every change to `selected` (chosen-scope captures).
    pub selection_revision: u64,
}

impl FindViewState {
    /// The hit id shown at view row `row`.
    pub(crate) fn hit_id(&self, row: usize) -> usize {
        self.order
            .as_ref()
            .and_then(|order| order.get(row).copied())
            .unwrap_or(row)
    }

    /// The view row showing hit `hit` (the inverse of [`Self::hit_id`]).
    pub(crate) fn row_of(&self, hit: usize) -> usize {
        match &self.order {
            Some(order) if hit < order.len() => {
                order.iter().position(|&id| id == hit).unwrap_or(hit)
            }
            _ => hit,
        }
    }

    /// Replace the marks, bumping the revision only when they changed.
    pub(crate) fn set_selected(&mut self, selected: std::collections::BTreeSet<usize>) {
        if selected != self.selected {
            self.selected = selected;
            self.selection_revision += 1;
        }
    }
}

/// Where a keyboard range is anchored.
///
/// The parent slot has no [`EntryId`]. A content id stored in its place would
/// make the next Shift key rebuild the span from whichever row that id names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyboardRangeAnchor {
    Parent,
    Entry(EntryId),
}

/// Persistent keyboard range gesture: the original anchor identity plus the
/// selection captured before the first Shift/Ctrl+Shift step of this session.
#[derive(Debug, Clone)]
pub(super) struct KeyboardRangeSession {
    pub(super) anchor: KeyboardRangeAnchor,
    pub(super) epoch: u64,
    pub(super) additive: bool,
    pub(super) baseline: std::sync::Arc<HashSet<EntryId>>,
}

struct CachedSelectionSummary {
    revision: u64,
    listing_generation: u64,
    summary: quickthorn_api::SelectionSummary,
}

#[derive(Debug, Clone)]
pub(super) struct CapturedContextScope {
    pub(super) token: u64,
    pub(super) generation: u64,
    pub(super) source_id: u64,
    pub(super) selection_revision: u64,
    pub(super) epoch: u64,
    /// A background menu's captured folder. Such a scope is validated by
    /// listing identity and path only — marks are not its target.
    pub(super) folder: Option<VPath>,
    /// The unmarked content row pointed at when this menu was opened.
    pub(super) target: Option<EntryId>,
}

/// A shared recovery retry still arriving (see `FileTab::recovery_arrival`).
#[derive(Debug, Clone)]
pub(super) struct RecoveryArrival {
    preset: Option<quickthorn_api::FavoriteViewPreset>,
}

/// A cursor landing a tab owes itself once its listing settles.
///
/// `Name` is the session-restore / `nav.parent` form: rebind to the entry
/// with this basename (the exited directory, for `nav.parent` — Total
/// Commander's "returning to the parent highlights the child you came from").
/// `FirstRow` is `nav.enter`'s: a position, not a name, so it resolves
/// against view row 0 — entering a directory always starts at the top.
/// `NewestFile` is a favorite preset's arrival landing (favorite-places
/// Decision 6): the newest visible file once the listing has completed, else
/// `FirstRow`; a failed or cancelled listing drops it.
#[derive(Clone)]
pub(super) enum PendingCursor {
    Name(String),
    FirstRow,
    NewestFile,
}

impl FileTab {
    /// Build a freshly opened tab with a first-row arrival and no selection.
    pub(super) fn new(id: TabId, path: VPath, session: ListingSession) -> Self {
        let enumeration_epoch = session.enumeration_epoch();
        Self {
            id,
            path,
            session,
            has_parent: false,
            cursor: None,
            cursor_basename: None,
            provisional_cursor: false,
            selection: HashSet::new(),
            selection_revision: 0,
            context_revision: 0,
            summary_cache: None,
            summary_scan_count: 0,
            newest_file_visits: 0,
            recovery_arrival: None,
            enumeration_epoch,
            pending_cursor: Some(PendingCursor::FirstRow),
            pending_selected_names: None,
            find_view: None,
            keyboard_range: None,
            context_scope: None,
            quick_search: super::quick_search::QuickSearchState::default(),
        }
    }

    /// Queue cursor/selection basename rebind for after listing settles.
    ///
    /// The single caller (`session_persist`'s restored-tab closure) records a
    /// rebind **only for a tab that opened the directory the names were saved
    /// for**; a tab that fell back to the safe local root — because its saved
    /// path failed to open, or never parsed — calls this not at all, so its
    /// saved cursor and selection are discarded rather than resolved against
    /// a listing they do not name (finding F66, ADR-0054). A `Tab` cannot make
    /// that judgement itself: it does not know which path it was *supposed* to
    /// open. Do not "helpfully" make this method unconditional.
    pub(super) fn set_pending_rebind(
        &mut self,
        cursor_name: Option<String>,
        selected_names: Vec<String>,
    ) {
        self.pending_cursor =
            Some(cursor_name.map_or(PendingCursor::FirstRow, PendingCursor::Name));
        self.pending_selected_names = Some(
            if selected_names.len() <= super::session_persist::MAX_PERSISTED_SELECTED_NAMES {
                selected_names
            } else {
                Vec::new()
            },
        );
    }

    /// The cursor row and the marks by name, for [`Self::restore_place`].
    /// A place still waiting for its listing is handed on, so refreshing
    /// twice in a row loses nothing.
    pub(super) fn place(&self) -> (Option<PendingCursor>, Vec<String>) {
        let cursor = match (&self.pending_cursor, self.cursor_row_within_epoch()) {
            (Some(pending @ PendingCursor::Name(_)), _) => Some(pending.clone()),
            (_, row) => row.map(|row| PendingCursor::Name(row.name)),
        };
        let marks = self.pending_selected_names.clone().unwrap_or_else(|| {
            let ids: Vec<_> = self.selection.iter().copied().collect();
            self.rows_within_epoch(&ids)
                .unwrap_or_default()
                .into_iter()
                .map(|row| row.name)
                .collect()
        });
        (cursor, marks)
    }

    /// Put a refreshed listing's cursor and marks back once it settles. Names
    /// that are gone are dropped. Unlike [`Self::set_pending_rebind`] there
    /// is no limit on the marks: nothing is written to disk.
    pub(super) fn restore_place(&mut self, (cursor, marks): (Option<PendingCursor>, Vec<String>)) {
        if cursor.is_some() {
            self.pending_cursor = cursor;
        }
        if !marks.is_empty() {
            self.pending_selected_names = Some(marks);
        }
    }

    /// Queue a navigation cursor landing for after the listing settles —
    /// `nav.parent`'s exited-directory landing and `nav.enter`'s first-row
    /// landing. Unlike [`Self::set_pending_rebind`] this never touches the
    /// selection rebind: navigation already cleared the selection outright.
    pub(super) fn set_pending_cursor(&mut self, pending: PendingCursor) {
        self.pending_cursor = Some(pending);
    }

    /// A shared recovery retry installed this session carrying `preset`
    /// (see the `recovery_arrival` field's table).
    pub(super) fn begin_recovery_arrival(
        &mut self,
        preset: Option<quickthorn_api::FavoriteViewPreset>,
    ) {
        self.recovery_arrival = Some(RecoveryArrival { preset });
    }

    /// An activation reapplied `preset` to this session: a retry still
    /// arriving carries it from now on.
    pub(super) fn retarget_recovery_arrival(
        &mut self,
        preset: &quickthorn_api::FavoriteViewPreset,
    ) {
        if let Some(arrival) = &mut self.recovery_arrival {
            arrival.preset = Some(preset.clone());
        }
    }

    /// The retry's listing completed with no provider loss: it arrived.
    pub(super) fn end_recovery_arrival(&mut self) {
        self.recovery_arrival = None;
    }

    /// A cancelled favorite arrival (favorite-places): end this listing's
    /// enumeration (no later rows land) and drop its queued landing.
    pub(super) fn cancel_arrival(&mut self) {
        self.session.cancel_enumeration();
        self.pending_cursor = None;
    }

    /// One counted pass over the view for the newest file, with the epoch its
    /// id belongs to; `None` when no entry is eligible.
    fn newest_file(&mut self) -> Option<(Option<EntryId>, u64)> {
        let (id, epoch, visited) = self.session.resolve_newest_file();
        self.newest_file_visits = self.newest_file_visits.saturating_add(visited);
        id.map(|id| (Some(id), epoch))
    }

    /// A favorite activation that reached this tab already at its target
    /// runs its `newest-file` landing on the current listing: at once when the
    /// listing has completed (no eligible file leaves the cursor where it is),
    /// otherwise as a pending landing. Never touches the selection.
    pub(super) fn land_newest_file(&mut self) {
        if self.session.enumeration_phase() != crate::EnumerationPhase::Complete {
            self.pending_cursor = Some(PendingCursor::NewestFile);
            return;
        }
        if let Some((id, epoch)) = self.newest_file() {
            self.adopt_epoch_of(epoch);
            self.record_cursor(id.map(TabCursor::Entry));
        }
    }

    /// View rows this tab's `newest-file` landings compared, in total.
    pub fn newest_file_landing_visits(&self) -> u64 {
        self.newest_file_visits
    }

    /// If the listing is complete and a cursor/selection landing is pending,
    /// resolve it against the settled view. Missing cursor names yield an
    /// absent cursor / dropped selection entries. First matching name wins
    /// on duplicates.
    ///
    /// Resolves against whatever listing this tab holds, which is why nothing
    /// is pending on a tab that fell back to the safe local root — see
    /// [`Self::set_pending_rebind`].
    ///
    /// `pub(crate)` so `dispatch`'s `ListWindow` handler can apply a settled
    /// landing on the query the panels actually poll — a cursor that only
    /// appeared after the next command would read as "navigation forgot
    /// where I was".
    pub(crate) fn try_rebind_pending(&mut self) {
        if self.pending_cursor.is_none() && self.pending_selected_names.is_none() {
            return;
        }
        if !self.session.is_complete() {
            // The parent is usable before any content arrives. Named restore
            // and newest-file intent still wait for a complete view, avoiding
            // a full basename scan after every growing batch.
            if self.cursor.is_none()
                && (self.has_parent || matches!(self.pending_cursor, Some(PendingCursor::FirstRow)))
            {
                let landed = self.land_first_available();
                if landed && matches!(self.pending_cursor, Some(PendingCursor::FirstRow)) {
                    self.pending_cursor = None;
                }
            }
            return;
        }
        let cursor = self.pending_cursor.take();
        let selected_names = self.pending_selected_names.take();

        // A position landing: resolve view row 0 under one lock hold,
        // pairing id and epoch exactly as `land_cursor_at` does. Skipped when
        // the user has already placed the cursor themselves while the listing
        // streamed — a queued landing must never yank a live cursor back to
        // the top.
        if let Some(position @ (PendingCursor::FirstRow | PendingCursor::NewestFile)) = &cursor {
            // `is_complete` also holds for a failed or cancelled listing,
            // which drops a newest-file landing instead of resolving it.
            let newest = matches!(position, PendingCursor::NewestFile);
            let settled =
                !newest || self.session.enumeration_phase() == crate::EnumerationPhase::Complete;
            if settled && (self.cursor.is_none() || (newest && self.provisional_cursor)) {
                let landing = if newest { self.newest_file() } else { None };
                if let Some((id, epoch)) = landing {
                    self.adopt_epoch_of(epoch);
                    self.record_cursor(id.map(TabCursor::Entry));
                } else {
                    // This default cursor can be replaced by an arrival preset
                    // queued after installation, even when the listing is ready.
                    self.land_first_available();
                }
            }
            if let Some(selected) = selected_names {
                let (ids, epoch) = self.session.resolve_basenames(&selected);
                self.adopt_epoch_of(epoch);
                self.touch_selection();
                self.selection = ids.into_iter().flatten().collect();
            }
            return;
        }

        let cursor_name = match cursor {
            Some(PendingCursor::Name(name)) => Some(name),
            None => None,
            // handled above
            Some(PendingCursor::FirstRow | PendingCursor::NewestFile) => None,
        };
        // One resolution for both, so cursor and selection cannot be filed
        // under different enumerations, and so the epoch recorded is the one
        // the ids actually came from (see [`Self::adopt_epoch_of`]). The
        // cursor name goes first and the result is aligned with the input, so
        // a cursor name that is missing from the view yields `None` in its
        // own slot rather than shifting the selection.
        let mut names: Vec<String> = Vec::new();
        names.extend(cursor_name.clone());
        if let Some(selected) = selected_names.clone() {
            names.extend(selected);
        }
        let (ids, epoch) = self.session.resolve_basenames(&names);
        self.adopt_epoch_of(epoch);

        let mut ids = ids.into_iter();
        if cursor_name.is_some() {
            self.record_cursor(ids.next().flatten().map(TabCursor::Entry));
            if self.cursor.is_none() {
                self.land_first_available();
            }
        }
        if selected_names.is_some() {
            self.touch_selection();
            self.selection = ids.flatten().collect();
        }
    }

    fn land_first_available(&mut self) -> bool {
        if self.has_parent {
            // The pinned `..` parent row is independent of content order: avoid
            // calling `resolve_id_at(0)`, which flushes and sorts staged entries
            // mid-enumeration on the very first progress poll.
            let epoch = self.session.enumeration_epoch();
            self.adopt_epoch_of(epoch);
            self.record_cursor(Some(TabCursor::Parent));
            self.provisional_cursor = true;
            return true;
        }
        let (id, epoch) = self.session.resolve_id_at(0);
        let Some(id) = id else {
            return false;
        };
        self.adopt_epoch_of(epoch);
        self.record_cursor(Some(TabCursor::Entry(id)));
        self.provisional_cursor = true;
        true
    }

    /// Record that this tab's ids now belong to `epoch`, clearing whatever
    /// belonged to the previous one.
    ///
    /// The write-side counterpart of [`Self::rows_within_epoch`]. Filing
    /// current ids under a stale epoch makes every epoch-checked reader refuse
    /// a cursor or selection the user can see (finding F65); filing stale ids
    /// under a current epoch would be worse, blessing an alias (finding F60).
    ///
    /// **Every write site that resolves an id from this tab's listing comes
    /// through here**, each pairing the ids with the epoch they belong to from
    /// a SINGLE lock hold. Enumerated rather than asserted as an absolute,
    /// because that is the form this area's docs have survived review in:
    ///
    /// - by basename — the restored-session rebind ([`Self::try_rebind_pending`])
    ///   and `find.jump` ([`Self::set_cursor_to_basename`]), both through
    ///   [`ListingSession::resolve_basenames`];
    /// - from the active view — `select.pattern`, `select.pattern_deselect`,
    ///   `select.invert` and `select.all` (`workspace::selection`), through
    ///   [`ListingSession::resolve_matching_view_ids`]/
    ///   [`ListingSession::resolve_view_ids`];
    /// - by view position — `land_cursor_at` (`workspace::cursor`), the choke
    ///   point every relative move, absolute jump and `select.toggle` advance
    ///   shares, through [`ListingSession::resolve_id_at`].
    ///
    /// A command that stores an id it did NOT resolve from the listing performs
    /// no such read and is deliberately outside this: `select.toggle` files the
    /// id the tab already holds as its cursor (no table lock, so there is no
    /// second acquisition to make atomic), and `select.toggle_size` toggles that
    /// same already-held id while resolving its WALK TARGET through the read
    /// side ([`Self::cursor_row_within_epoch`]) instead.
    ///
    /// Clearing on a mismatch is the same reset [`Self::sync_enumeration_epoch`]
    /// performs, minus the `select.toggle_size` cancellation, which only
    /// `Workspace::active_tab_mut` can reach — that cancellation is an
    /// efficiency measure, not a correctness one (the size job's own write
    /// site compares epochs under the table lock; see
    /// `workspace::selection`'s module docs). Note that advancing the epoch
    /// here rather than through `active_tab_mut` means a `Rescan` landing
    /// inside a resolver's window leaves that tab's outstanding size job
    /// uncancelled: the next `sync_enumeration_epoch` sees matching epochs and
    /// drops nothing. The walk then runs to completion for nothing and its
    /// result is discarded at the write site, which is the same
    /// efficiency-not-correctness trade, now reachable from any arrow key on
    /// the raced path rather than only from the basename ones.
    ///
    /// **This clear is a backstop, not the common-path enforcement.** Every
    /// caller listed above reaches here through `Workspace::active_tab_mut`,
    /// whose `sync_enumeration_epoch` has already cleared and adopted, so on
    /// the ordinary path the epochs match and this is a no-op. It is
    /// nonetheless mutation-covered: deleting `self.selection.clear()` turns
    /// `select_by_pattern_survives_a_rescan_committing_inside_its_resolution`
    /// red, with the superseded `f2.txt` merged into the post-rescan
    /// selection. (Before the view paths were converted, this line was
    /// reachable by no test at all and this paragraph said so — the window
    /// below is what made it testable.) What this covers is the narrower
    /// window `sync` cannot: a
    /// `Rescan` committing BETWEEN that reconciliation and the resolver's lock,
    /// which is the race
    /// `find_jump_leaves_the_cursor_usable_when_a_rescan_lands_during_its_wait`
    /// demonstrates for the basename path and
    /// `select_by_pattern_survives_a_rescan_committing_inside_its_resolution`
    /// for the view path. Merging across that window would file ids from two
    /// enumerations under one current epoch — an alias no reader could then
    /// refuse.
    pub(super) fn adopt_epoch_of(&mut self, epoch: u64) {
        if epoch != self.enumeration_epoch {
            self.cursor = None;
            self.cursor_basename = None;
            self.touch_selection();
            self.selection.clear();
            self.keyboard_range = None;
            self.enumeration_epoch = epoch;
        }
    }

    /// Put the cursor on the entry named `name`, recording the enumeration
    /// the resolved id came from. `false` when the name is not in the view.
    ///
    /// `find.jump`'s landing step: it resolves a name it got from a find hit
    /// against a listing that may still be streaming, so a `Rescan` can land
    /// between the resolution and the write unless both come from one lock
    /// hold — see [`Self::adopt_epoch_of`].
    pub(super) fn set_cursor_to_basename(&mut self, name: &str) -> bool {
        let (ids, epoch) = self.session.resolve_basenames(std::slice::from_ref(&name));
        self.set_resolved_cursor(ids.first().copied().flatten(), epoch, name)
    }

    pub(super) fn set_cursor_to_native_name(&mut self, name: &std::ffi::OsStr) -> bool {
        let (id, epoch) = self.session.resolve_native_name(name);
        self.set_resolved_cursor(id, epoch, &name.to_string_lossy())
    }

    fn set_resolved_cursor(&mut self, id: Option<EntryId>, epoch: u64, display: &str) -> bool {
        self.adopt_epoch_of(epoch);
        match id {
            Some(id) => {
                self.pending_cursor = None;
                self.write_cursor_with_name(Some(TabCursor::Entry(id)), Some(display.to_owned()));
                self.touch_context();
                true
            }
            None => false,
        }
    }

    /// This tab's stable identity (Task 5.8).
    pub fn id(&self) -> TabId {
        self.id
    }

    /// The full logical directory this tab is currently showing.
    pub fn path(&self) -> &VPath {
        &self.path
    }

    /// The tab's live listing session.
    pub fn session(&self) -> &ListingSession {
        &self.session
    }

    /// This tab's find-results overlay state, if it is in find-results mode
    /// (`find.feed_to_listbox`). The workspace find session the overlay views
    /// lives on [`super::Workspace`]; a `Some` here with no live session is a
    /// stale overlay the next `ListWindow` query clears.
    pub(crate) fn find_view(&self) -> Option<&FindViewState> {
        self.find_view.as_ref()
    }

    /// This tab's find-results overlay, mutably (sort and marks).
    pub(super) fn find_view_mut(&mut self) -> Option<&mut FindViewState> {
        self.find_view.as_mut()
    }

    /// Put this tab into find-results mode: discovery order, no marks, the
    /// cursor on the first row.
    pub(super) fn enter_find_view(&mut self) {
        self.find_view = Some(FindViewState::default());
    }

    /// Leave find-results mode, returning to the underlying directory
    /// listing (which stayed alive underneath).
    pub(super) fn exit_find_view(&mut self) {
        self.find_view = None;
    }

    /// Move the find-results cursor to view row `index`. Callers clamp
    /// against the hit count; rows grow only by append between sorts, so a
    /// stored cursor never goes stale.
    pub(super) fn set_find_view_cursor(&mut self, index: usize) {
        if let Some(view) = self.find_view.as_mut() {
            view.cursor = index;
        }
    }

    /// Whether this directory's view leads with the parent entry.
    pub(crate) fn has_parent(&self) -> bool {
        self.has_parent
    }

    pub(super) fn set_has_parent(&mut self, has_parent: bool) {
        self.has_parent = has_parent;
        self.try_rebind_pending();
    }

    /// True when the cursor rests on the parent entry.
    pub(crate) fn on_parent(&self) -> bool {
        matches!(self.cursor, Some(TabCursor::Parent))
    }

    /// The cursor's stable [`EntryId`], if it rests on a content entry.
    ///
    /// `None` both when the cursor is absent and when it rests on the parent
    /// entry, which has no id.
    pub fn cursor(&self) -> Option<EntryId> {
        match self.cursor {
            Some(TabCursor::Entry(id)) => Some(id),
            Some(TabCursor::Parent) | None => None,
        }
    }

    /// Cursor plus the enumeration it was filed under. Range resolution
    /// passes this pair into the listing's one-lock context resolver so an id
    /// numerically reused by a racing rescan cannot become an anchor.
    ///
    /// The parent entry contributes no id.
    pub(super) fn cursor_with_epoch(&self) -> (Option<EntryId>, u64) {
        (self.cursor(), self.enumeration_epoch)
    }

    /// Set (or clear, with `None`) the cursor on a content entry. No
    /// validation against the current view — an id naming an entry that's
    /// since been filtered out or removed is a legal, "reported absent"
    /// cursor (Task 5.7), not a rejected one.
    ///
    /// This never places the cursor on the parent entry. That state is
    /// [`Self::set_parent_cursor`].
    pub fn set_cursor(&mut self, id: Option<EntryId>) {
        self.pending_cursor = None;
        self.record_cursor(id.map(TabCursor::Entry));
    }

    /// Rest the cursor on the parent entry.
    pub(super) fn set_parent_cursor(&mut self) {
        self.pending_cursor = None;
        self.record_cursor(Some(TabCursor::Parent));
    }

    /// Write both halves of the cursor — the id and the basename a future
    /// rescan can rebind onto — so they can never drift apart. Every write
    /// of [`Self::cursor`] goes through here (or through
    /// [`Self::set_cursor_to_basename`], which already knows the name).
    fn record_cursor(&mut self, cursor: Option<TabCursor>) {
        self.write_cursor(cursor);
        self.touch_context();
    }

    /// The cursor a terminal operation reconciled onto this tab
    /// (`workspace::reconcile`'s cursor continuity), written **without**
    /// bumping [`Self::context_revision`].
    ///
    /// The context revision answers exactly one question: "has the USER moved
    /// on since this operation was submitted". Reconciliation is not the user,
    /// and a bump here would make every other capture still waiting on this
    /// tab — a second job finishing a moment later, or this tab's own pending
    /// continuity — report itself superseded by a cursor move that was really
    /// its own sibling's.
    pub(super) fn set_reconciled_cursor(&mut self, id: Option<EntryId>) {
        self.write_cursor(id.map(TabCursor::Entry));
    }

    /// The id/basename pair itself, shared by both writers above.
    ///
    /// A parent cursor has no basename: a rescan keeps it by the variant,
    /// not by rebinding a name.
    fn write_cursor(&mut self, cursor: Option<TabCursor>) {
        let name = match cursor {
            Some(TabCursor::Entry(id)) => self.session.entry(id).map(|row| row.name),
            Some(TabCursor::Parent) | None => None,
        };
        self.write_cursor_with_name(cursor, name);
    }

    fn write_cursor_with_name(&mut self, cursor: Option<TabCursor>, name: Option<String>) {
        self.provisional_cursor = false;
        self.cursor = cursor;
        self.cursor_basename = name;
        if self
            .context_scope()
            .and_then(|scope| scope.target)
            .is_some_and(|target| Some(target) != self.cursor())
        {
            self.clear_context_scope();
        }
    }

    /// What an operation submitted from this tab must record about its
    /// cursor, or `None` when there is no cursor in the active view to
    /// reconcile against later — see
    /// [`ListingSession::cursor_capture_within_epoch`].
    ///
    /// `captured` is the operation's own captured source set, and is what
    /// [`crate::session::CursorCapture::ordered_before`] is drawn from.
    pub(super) fn cursor_capture(
        &self,
        captured: &HashSet<EntryId>,
    ) -> Option<(EntryId, crate::session::CursorCapture)> {
        let TabCursor::Entry(cursor) = self.cursor? else {
            return None;
        };
        let capture =
            self.session
                .cursor_capture_within_epoch(self.enumeration_epoch, cursor, captured)?;
        Some((cursor, capture))
    }

    /// The cursor's position in the CURRENT active view (post sort and
    /// filter), or `None` when there is no cursor, its entry isn't in the
    /// active view right now — or the tab has not yet reconciled against a
    /// rescan. That last case is the selection-model spec's "a superseded id
    /// is not resolvable between the rescan and the next cursor command":
    /// `EntryId`s are bare slot indices, so resolving one across an
    /// unreconciled rescan would silently alias whatever entry now occupies
    /// the slot — rendering the highlight on a row the user never picked.
    /// Recomputed on demand — see [`ListingSession::position_of`] for why
    /// this is never cached.
    pub fn cursor_view_index(&self) -> Option<u64> {
        if self.enumeration_epoch != self.session.enumeration_epoch() {
            return None;
        }
        let shape = ViewShape {
            has_parent: self.has_parent,
        };
        match self.cursor {
            Some(TabCursor::Parent) if self.has_parent => Some(0),
            Some(TabCursor::Entry(id)) => {
                let content = self.session.position_of(id)?;
                Some(shape.to_view(content))
            }
            Some(TabCursor::Parent) | None => None,
        }
    }

    /// The tab's selection set (storage only — see module docs; toggle/
    /// pattern/invert/select-all semantics belong to group 6).
    pub fn selection(&self) -> &HashSet<EntryId> {
        &self.selection
    }

    /// Marks to use for a file action. A live row target uses the cursor fallback.
    ///
    /// A row target that the folder changed under is refused: its menu named one
    /// row, so acting on the marks would take files the user did not choose.
    pub(super) fn action_selection(&self) -> crate::Result<&HashSet<EntryId>> {
        static EMPTY: std::sync::LazyLock<HashSet<EntryId>> =
            std::sync::LazyLock::new(HashSet::new);
        if self.live_context_target().is_some() {
            return Ok(&EMPTY);
        }
        let outdated = self.context_scope().is_some_and(|scope| {
            scope.target.is_some() && scope.selection_revision == self.selection_revision
        });
        if outdated {
            return Err(crate::CoreError::ContextScopeStale);
        }
        Ok(self.selection())
    }

    pub(super) fn live_context_target(&self) -> Option<EntryId> {
        let scope = self.context_scope()?;
        let target = scope.target?;
        (self.cursor() == Some(target)
            && self.selection_revision == scope.selection_revision
            && self.enumeration_epoch == scope.epoch
            && self.session.enumeration_epoch() == scope.epoch
            && self.session.source_id() == scope.source_id
            && self.session.generation() == scope.generation)
            .then_some(target)
    }

    /// Bounded listing window for this tab (`quickthorn_api::Query::ListWindow`),
    /// decorated with ITS selection and cursor.
    ///
    /// The listing table itself stays selection-unaware (`listing-engine`
    /// spec's "table emits selection-neutral rows" requirement — every row
    /// it produces has `selected = false` and the result has no cursor);
    /// this is the one place that layers a tab's real selection set and
    /// cursor position on top of those neutral rows before they cross the
    /// frontend-api boundary. `cursor_index` is the cursor's position in the
    /// active view (`Self::cursor_view_index`) — NOT an offset within the
    /// returned window — so it is filled in directly, no `offset` math
    /// needed.
    ///
    /// Fetches rows and their ids together, under ONE table-lock
    /// acquisition ([`ListingSession::query_window_with_ids`]) — not one
    /// acquisition for the window plus one more per row to recover each
    /// row's id. See that method's doc comment for the concurrency hazard
    /// (a batch landing between separately-locked calls attaching
    /// `selected` to the wrong row) this avoids by construction.
    pub fn query_window(&self, offset: u64, len: u32) -> WindowResult {
        self.query_window_with_ids(offset, len, None).0
    }

    /// [`Self::query_window`] plus the id each returned row belongs to, from
    /// the same single lock hold.
    ///
    /// `ids[i]` names `rows[i]`. The parent slot has no [`EntryId`], so its
    /// entry is `None`. A zip of the two therefore cannot attach a content
    /// id to `..`.
    ///
    /// The workspace passes its Cut offer's captured epoch and slot stamps.
    /// The session validates them while reading the window under the table
    /// lock; resolving bare ids beforehand would let a replacement inherit
    /// pending state between validation and decoration.
    ///
    /// `pending_cut` empty means "no offer for this tab" — every caller but
    /// the panel poll passes exactly that.
    pub fn query_window_with_ids(
        &self,
        offset: u64,
        len: u32,
        pending_cut: Option<(u64, &std::collections::HashMap<EntryId, u64>)>,
    ) -> (WindowResult, Vec<Option<EntryId>>) {
        self.query_window_with_colors(offset, len, pending_cut, None)
    }

    pub(super) fn query_window_with_colors(
        &self,
        offset: u64,
        len: u32,
        pending_cut: Option<(u64, &std::collections::HashMap<EntryId, u64>)>,
        colors: Option<crate::file_colors::FileColorEvaluator<'_>>,
    ) -> (WindowResult, Vec<Option<EntryId>>) {
        let pending_cut = pending_cut.filter(|(epoch, _)| *epoch == self.enumeration_epoch);
        let shape = ViewShape {
            has_parent: self.has_parent,
        };
        let (content_offset, content_len, lead) = shape.content_window(offset, len);
        let (mut window, content_ids) =
            self.session
                .query_window_with_colors(content_offset, content_len, pending_cut, colors);
        // Same rule as [`Self::cursor_view_index`]: between a rescan and the
        // tab's next reconciliation, stale ids must not alias onto whatever
        // entries now occupy their slots — decorate nothing. Marks and the
        // Cut offer's rows are both id sets carried across that boundary, so
        // one check gates both: they go blank together or neither does.
        let fresh = self.enumeration_epoch == self.session.enumeration_epoch();
        for (row, id) in window.rows.iter_mut().zip(content_ids.iter()) {
            row.selected = fresh && self.selection.contains(id);
            row.pending_cut &= fresh;
        }
        let mut ids: Vec<Option<EntryId>> = content_ids.into_iter().map(Some).collect();
        if lead {
            window.rows.insert(0, parent_row());
            ids.insert(0, None);
        }
        // Describes the view, not this slice: a page that starts at the
        // first content row still reports the parent entry.
        window.has_parent_entry = self.has_parent;
        window.cursor_index = self.cursor_view_index();
        window.quick_search = self.quick_search.status();
        window.selection_context = fresh.then(|| {
            let range = self
                .keyboard_range
                .as_ref()
                .filter(|range| range.epoch == self.enumeration_epoch)
                .and_then(|range| {
                    let anchor_index = match range.anchor {
                        KeyboardRangeAnchor::Parent if self.has_parent => Some(0),
                        KeyboardRangeAnchor::Parent => None,
                        KeyboardRangeAnchor::Entry(id) => self
                            .session
                            .position_of(id)
                            .map(|index| shape.to_view(index)),
                    }?;
                    Some(quickthorn_api::SelectionRangeWindow {
                        anchor_index,
                        additive: range.additive,
                        baseline_selected: ids
                            .iter()
                            .map(|id| id.is_some_and(|id| range.baseline.contains(&id)))
                            .collect(),
                    })
                });
            quickthorn_api::SelectionWindowContext {
                revision: self.selection_revision,
                context_revision: self.context_revision,
                range,
            }
        });
        (window, ids)
    }

    /// Mutable access to the selection set, for group 6's selection
    /// commands to build on. Nothing in this crate calls this yet.
    pub fn selection_mut(&mut self) -> &mut HashSet<EntryId> {
        self.touch_selection();
        &mut self.selection
    }

    pub(super) fn replace_comparison_marks(
        left: &mut Self,
        right: &mut Self,
        views: [&DirectoryCompareView; 2],
        [left_marks, right_marks]: [HashSet<EntryId>; 2],
    ) -> bool {
        if left.enumeration_epoch != views[0].epoch || right.enumeration_epoch != views[1].epoch {
            return false;
        }
        let applied = left
            .session
            .apply_if_compare_views_current(&right.session, views, || {
                left.selection = left_marks;
                right.selection = right_marks;
            });
        if applied {
            for tab in [left, right] {
                tab.touch_selection();
                tab.pending_selected_names = None;
                tab.clear_keyboard_range();
            }
        }
        applied
    }

    pub(super) fn keyboard_range(&self) -> Option<&KeyboardRangeSession> {
        self.keyboard_range.as_ref()
    }

    pub(super) fn set_keyboard_range(&mut self, session: KeyboardRangeSession) {
        self.keyboard_range = Some(session);
    }

    pub(super) fn clear_keyboard_range(&mut self) {
        self.keyboard_range = None;
    }

    pub(super) fn selection_revision(&self) -> u64 {
        self.selection_revision
    }

    pub(super) fn context_scope(&self) -> Option<&CapturedContextScope> {
        self.context_scope.as_ref()
    }

    pub(super) fn capture_context_scope(
        &mut self,
        generation: u64,
        source_id: u64,
        epoch: u64,
        target: Option<EntryId>,
    ) -> &CapturedContextScope {
        let token = next_context_token();
        self.context_scope.insert(CapturedContextScope {
            token,
            generation,
            source_id,
            selection_revision: self.selection_revision,
            epoch,
            folder: None,
            target,
        })
    }

    pub(super) fn clear_context_scope(&mut self) {
        self.context_scope = None;
    }

    /// Capture `folder` (this tab's current path) for a background menu,
    /// replacing any row scope, and return the new token.
    pub(super) fn capture_folder_context_scope(&mut self, source_id: u64, folder: VPath) -> u64 {
        let token = next_context_token();
        self.context_scope = Some(CapturedContextScope {
            token,
            generation: self.session.generation(),
            source_id,
            selection_revision: self.selection_revision,
            epoch: self.session.enumeration_epoch(),
            folder: Some(folder),
            target: None,
        });
        token
    }

    fn touch_selection(&mut self) {
        self.selection_revision = self.selection_revision.wrapping_add(1);
        self.summary_cache = None;
    }

    /// This tab's user-context revision — see [`Self::context_revision`]'s
    /// field docs for what does and does not bump it.
    pub(super) fn context_revision(&self) -> u64 {
        self.context_revision
    }

    /// Record that the user moved this tab's cursor, sort, filter or
    /// location. Called from every cursor write here, from
    /// [`Self::apply_navigation`], and from `workspace::navigation`'s sort and
    /// quick-filter setters (which mutate the session, not the tab).
    pub(super) fn touch_context(&mut self) {
        self.context_revision = self.context_revision.wrapping_add(1);
    }

    /// The enumeration this tab's ids are filed under.
    pub(super) fn enumeration_epoch(&self) -> u64 {
        self.enumeration_epoch
    }

    /// Marked source identities read together under the listing lock.
    pub(super) fn marked_rows_within_epoch(&self) -> Option<Vec<(EntryId, Row, u64)>> {
        let ids: Vec<EntryId> = self.selection.iter().copied().collect();
        self.session
            .ids_and_rows_within_epoch(self.enumeration_epoch, &ids)
    }

    /// Clear only proven original marks, never a slot's replacement. Missing
    /// originals may lose their orphan marks but cannot enter a restore snapshot.
    pub(super) fn clear_matching_marks(
        &mut self,
        epoch: u64,
        sources: &[(EntryId, Row, u64)],
    ) -> Option<crate::session::ClearedSourceMarks> {
        let result =
            self.session
                .clear_matching_marks_within_epoch(epoch, sources, &mut self.selection)?;
        if result.0 > 0 {
            self.touch_selection();
        }
        Some(result)
    }

    pub(super) fn clear_selection_proof(
        &mut self,
        epoch: u64,
        proof: &crate::session::SelectionProof,
    ) -> Option<HashSet<EntryId>> {
        let cleared = self
            .session
            .clear_selection_proof(epoch, proof, &mut self.selection)?;
        if !cleared.is_empty() {
            self.touch_selection();
        }
        Some(cleared)
    }

    /// Walk selected entries into a bounded summary, or return the
    /// revision-keyed cache when the selection and listing generation are
    /// unchanged.
    pub fn selection_summary(&mut self) -> quickthorn_api::SelectionSummary {
        let listing_generation = self.session.generation();
        if let Some(cache) = &self.summary_cache {
            if cache.revision == self.selection_revision
                && cache.listing_generation == listing_generation
            {
                return cache.summary.clone();
            }
        }
        let entries = self.session.selection_entry_inputs(&self.selection);
        self.summary_scan_count = self.summary_scan_count.saturating_add(entries.len() as u64);
        let summary = crate::summarize_selection_entries(entries, self.selection_revision);
        self.summary_cache = Some(CachedSelectionSummary {
            revision: self.selection_revision,
            listing_generation,
            summary: summary.clone(),
        });
        summary
    }

    pub fn selection_summary_scan_count(&self) -> u64 {
        self.summary_scan_count
    }

    /// Replace this tab's session and path with an ALREADY-OPENED
    /// `new_session`/`new_path`, recording `mode`'s history bookkeeping.
    ///
    /// # Why the caller must open the session first (Task 5.3)
    /// This method never fails and never touches a provider — by the time
    /// it runs, opening the new session has already succeeded. That
    /// ordering (resolve + open first, mutate the tab only on success) is
    /// exactly what makes a failed navigation leave the tab on its original
    /// path with its prior contents: the old `session`/`path`/`history`
    /// are only ever overwritten here, in the success path, never
    /// speculatively before the new session is known-good. See
    /// `super::navigation`'s tests for the regression this protects.
    ///
    /// Dropping the old `session` (via the assignment below) sets its
    /// cancel flag and lets its worker(s) wind down — see
    /// [`ListingSession`]'s `Drop` impl; this method does not wait for that.
    ///
    /// # Cursor and selection reset (falls out of replacing the session)
    /// Navigation assigns [`EntryId`]s from scratch. Refresh may retain cached
    /// numeric ids, but still retires the previous source identity and uses
    /// this same context reset. An old cursor/selection id
    /// would — if kept — silently alias whatever entry happens to reuse
    /// that same numeric slot in the new directory, rather than reporting
    /// "gone" the way a genuinely stale id should. Clearing both here is
    /// therefore not an extra policy decision layered on top of navigation;
    /// it is what correctness requires the moment the id space itself is
    /// replaced.
    pub(super) fn apply_navigation(&mut self, new_path: VPath, new_session: ListingSession) {
        self.path = new_path;
        self.touch_context();
        self.enumeration_epoch = new_session.enumeration_epoch();
        self.session = new_session;
        // The caller stamps the real answer from the mount table. Until
        // then a stale flag would emit a parent row for a root.
        self.has_parent = false;
        self.cursor = None;
        self.cursor_basename = None;
        self.provisional_cursor = false;
        self.touch_selection();
        self.selection.clear();
        self.pending_cursor = Some(PendingCursor::FirstRow);
        self.pending_selected_names = None;
        self.keyboard_range = None;
        self.recovery_arrival = None;
        self.quick_search = super::quick_search::QuickSearchState::default();
        // Every navigation (enter/parent/root/refresh/swap/history/
        // breadcrumb) funnels through here, so this is the single place that
        // exits a find-results overlay: the pane goes back to showing a real
        // directory — the freshly navigated one.
        self.find_view = None;
    }

    /// If the session's [`ListingSession::enumeration_epoch`] has moved past
    /// what this tab last observed (a `Rescan` happened), clear cursor and
    /// selection and adopt the new epoch — a no-op otherwise.
    ///
    /// A `Rescan` re-enumerates the same session in place (see
    /// `session.rs`'s free function `rescan`), reassigning every
    /// [`EntryId`] without replacing the [`ListingSession`] itself, so
    /// nothing else about this tab changes to signal it — unlike navigation
    /// ([`Self::apply_navigation`]), where a fresh id space always comes
    /// with a fresh `session`. Without this reconciliation, a cursor or
    /// selection id from the superseded enumeration would silently alias
    /// whatever entry now occupies that same numeric slot in the rebuilt
    /// table, rather than reporting "gone" the way a genuinely stale id
    /// should. Called at the top of every [`super::Workspace`] method that
    /// reads or mutates this tab's cursor/selection (see `cursor.rs`'s
    /// `Workspace::active_tab_mut`).
    ///
    /// Returns whether a reset actually happened — `Workspace::active_tab_mut`
    /// uses that to ALSO cancel any outstanding `select.toggle_size` job for
    /// this tab, which has exactly the same staleness problem (see
    /// [`super::selection::SizeJobHandle`]'s doc comment).
    pub(super) fn sync_enumeration_epoch(&mut self) -> bool {
        let current = self.session.enumeration_epoch();
        if current != self.enumeration_epoch {
            // Rebind onto the same NAME under the fresh id space — Total
            // Commander's reread keeps the cursor on the file it was on. The
            // saved basename is the only thing that survives the rescan: ids
            // do not (the slot they named may hold a different entry now).
            // `set_cursor_to_basename` adopts the new epoch through
            // [`Self::adopt_epoch_of`] — clearing the stale cursor and
            // selection — before filing the restored id, so a name that has
            // vanished from the listing falls back to an absent cursor (the
            // documented absent-cursor rules take over from there). A tab
            // with no cursor to restore gets the old clear-in-place.
            let on_parent = self.on_parent();
            let saved = self.cursor_basename.take();
            match saved {
                Some(name) => {
                    self.set_cursor_to_basename(&name);
                }
                None if on_parent && self.has_parent => {
                    // The parent entry is not a stored row. A rescan
                    // reassigns content ids and leaves this cursor where it
                    // is: view index 0.
                    self.touch_selection();
                    self.selection.clear();
                    self.keyboard_range = None;
                    self.enumeration_epoch = current;
                    self.cursor = Some(TabCursor::Parent);
                }
                None => {
                    self.cursor = None;
                    self.touch_selection();
                    self.selection.clear();
                    self.keyboard_range = None;
                    self.enumeration_epoch = current;
                }
            }
            true
        } else {
            false
        }
    }

    /// File handoffs additionally check the rendered source and generation.
    pub(super) fn export_rows(
        &self,
        source_id: u64,
        generation: u64,
        ids: &[EntryId],
        fallback_index: Option<u64>,
    ) -> crate::Result<Vec<(quickthorn_vfs::VfsName, quickthorn_api::Row)>> {
        self.session.export_rows(
            self.enumeration_epoch,
            source_id,
            generation,
            ids,
            fallback_index,
        )
    }

    /// Resolve `ids` against this tab's session, but only while the ids
    /// still belong to the enumeration the session is showing — `None` the
    /// moment they do not.
    ///
    /// **This is the one place the ADR-0011 read-side rule lives. Every
    /// reader that turns this tab's `cursor()` or `selection()` into a
    /// TARGET — a path acted on, walked, or persisted — MUST come through
    /// here** (or through [`Self::export_rows`] / [`Self::cursor_row_within_epoch`], which is this
    /// with one id). Today that is: `Workspace::chosen_paths` and
    /// `cursor_path` (every file command and `Query::CursorPath`),
    /// `navigation`'s `cursor_target`/`cursor_archive_path`,
    /// `selection`'s `toggle_selection_and_size` (whose target is walked
    /// recursively), and `session_persist`'s `capture_tab`.
    ///
    /// Readers that turn an id into a *view position* or into tab
    /// bookkeeping are deliberately NOT covered and must not be assumed to
    /// be: `cursor`'s `view_index` (which decorates `WindowResult`) and
    /// `navigation`'s `panel.toggle_hidden` cursor drop both read the id
    /// without acting on a file. Those are display concerns that repaint
    /// from the rebuilt listing — the boundary `design.md`'s risk section
    /// draws. Stating it here because the absolute version of this sentence
    /// was wrong three times running.
    ///
    /// A watch `Rescan` rebuilds the listing table from scratch and
    /// reassigns every id, and an [`EntryId`] is a bare slot index with no
    /// generation tag — so an id held across a rescan does NOT fail when it
    /// is resolved, it silently names whatever entry now occupies that slot.
    /// Resolving one hands a caller something the user never picked: a file
    /// command targets the wrong file (`file.delete_permanent` is recursive
    /// and unrecoverable), and `nav.enter` walks into the wrong directory.
    /// That is finding F60.
    ///
    /// The comparison happens **under the table lock**, inside
    /// [`ListingSession::rows_within_epoch`] — not here, and not around this
    /// call. See that method for why comparing outside the lock leaves a
    /// real window rather than a theoretical one.
    ///
    /// Deliberately a read, not a mutation. The clear that removes these ids
    /// stays lazy in [`Self::sync_enumeration_epoch`], reached from
    /// `Workspace::active_tab_mut` on the next cursor/selection/navigation
    /// command — which is also what makes this refusal transient rather than
    /// a pane that stays dead. Living on `Tab` rather than on a
    /// `Workspace::active_*` helper is what lets it cover a read of the
    /// **inactive** pane's cursor, which `nav.open_in_other_pane` performs.
    pub(super) fn rows_within_epoch(&self, ids: &[EntryId]) -> Option<Vec<Row>> {
        self.session.rows_within_epoch(self.enumeration_epoch, ids)
    }

    /// The row under this tab's cursor — `None` when there is no cursor,
    /// when its entry is gone, or when the cursor id belongs to an
    /// enumeration a `Rescan` has superseded (see
    /// [`Self::rows_within_epoch`] for that last one, which is the whole
    /// point).
    pub(super) fn cursor_row_within_epoch(&self) -> Option<Row> {
        let TabCursor::Entry(id) = self.cursor? else {
            return None;
        };
        self.rows_within_epoch(&[id])?.into_iter().next()
    }
}

/// ponytail: one process-wide counter, so a context token names exactly one
/// tab's scope and `select.context_release` can find that tab after a tab or
/// pane switch. Per-workspace counter if several workspaces ever share a process
/// and need reproducible tokens.
static NEXT_CONTEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

fn next_context_token() -> u64 {
    NEXT_CONTEXT_TOKEN.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quickthorn_testkit::FakeVfs;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid test path")
    }

    fn open_at(vfs: FakeVfs, path: &str) -> ListingSession {
        let session = ListingSession::open(Arc::new(vfs), vp(path)).expect("open must succeed");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "enumeration never completed");
        session
    }

    fn tab_at(id: u64, vfs: FakeVfs, path: &str) -> Tab {
        let session = open_at(vfs, path);
        Tab::new(TabId::new(id), vp(path), session)
    }

    #[test]
    fn a_fresh_tab_has_no_cursor_no_selection_and_empty_history() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let tab = tab_at(1, vfs, "/a");
        assert_eq!(tab.file().expect("file fixture").cursor(), None);
        assert!(tab.file().expect("file fixture").selection().is_empty());
        assert!(tab.history().back().is_empty());
        assert!(tab.history().forward().is_empty());
        assert_eq!(tab.file().expect("file fixture").path(), &vp("/a"));
    }

    #[test]
    fn cursor_view_index_is_none_without_a_cursor() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/f.txt", 1).build();
        let tab = tab_at(1, vfs, "/a");
        assert_eq!(tab.file().expect("file fixture").cursor_view_index(), None);
    }

    #[test]
    fn cursor_view_index_tracks_the_entry_through_a_resort() {
        // Sizes are chosen so bbb.txt's view position genuinely MOVES
        // between the two sorts (name-asc index 1 -> size-desc index 2) —
        // a fixture where the position happened to stay the same either way
        // would pass even against a `Tab` that cached a stale view index at
        // `set_cursor` time instead of recomputing on demand, which is
        // exactly the bug this test exists to catch.
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/bbb.txt", 1)
            .file("/a/aaa.txt", 3)
            .file("/a/ccc.txt", 2)
            .build();
        let mut tab = tab_at(1, vfs, "/a");
        let bbb_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(1)
            .expect("bbb.txt at index 1 (name asc)");
        tab.file_mut()
            .expect("file fixture")
            .set_cursor(Some(bbb_id));
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            Some(1)
        );

        tab.file().expect("file fixture").session().set_sort(
            crate::listing::SortKey::Size,
            crate::listing::SortDirection::Desc,
        );
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            Some(2),
            "size-desc order is aaa.txt(3), ccc.txt(2), bbb.txt(1) — bbb.txt \
             is now third, not still second"
        );
    }

    #[test]
    fn cursor_view_index_is_absent_once_filtered_out() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/drop.txt", 1)
            .build();
        let mut tab = tab_at(1, vfs, "/a");
        // Name-asc default order: "drop.txt" < "keep.txt", so index 0.
        let drop_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("drop.txt at index 0");
        assert_eq!(
            tab.file()
                .expect("file fixture")
                .session()
                .entry(drop_id)
                .map(|r| r.name),
            Some("drop.txt".to_owned())
        );
        tab.file_mut()
            .expect("file fixture")
            .set_cursor(Some(drop_id));

        tab.file()
            .expect("file fixture")
            .session()
            .set_filter("keep");
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            None,
            "a cursor whose entry is filtered out must report absent"
        );
    }

    use crate::clock::test_support::LocalTestClock;

    fn wait_for(mut predicate: impl FnMut() -> bool, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if predicate() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::yield_now();
        }
    }

    /// The `Rescan` half of Task 6.3 — the highest-stakes correctness item
    /// in the group per the brief: a watch `Rescan` re-enumerates the SAME
    /// session in place (see `session.rs`'s free function `rescan`),
    /// reassigning every `EntryId` without replacing the session itself —
    /// unlike navigation, nothing about `Tab`'s own fields changes to
    /// signal it.
    ///
    /// The contract this pins: the SELECTION clears (spec: "Rescan clears
    /// selection" — re-selecting silently under churn would act on entries
    /// the user never picked), while the CURSOR rebinds onto its basename
    /// under the fresh id space — Total Commander's reread keeps the
    /// cursor on the file it was on rather than teleporting to row 0.
    #[test]
    fn sync_enumeration_epoch_rebinds_the_cursor_by_basename_after_a_rescan() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = FakeVfs::builder().dir("/a").file("/a/f.txt", 1).build();
        let path = vp("/a");
        let script = vfs.watch_script(&path);
        let clock = LocalTestClock::new();

        let session =
            ListingSession::open_with_watch(Arc::new(vfs), path.clone(), Arc::new(clock.clone()))
                .expect("open_with_watch must succeed");
        assert!(
            wait_for(|| session.is_complete(), Duration::from_secs(5)),
            "initial enumeration never completed"
        );

        let mut tab = Tab::new(TabId::new(1), path.clone(), session);
        let id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("f.txt at index 0");
        tab.file_mut().expect("file fixture").set_cursor(Some(id));
        tab.file_mut()
            .expect("file fixture")
            .selection_mut()
            .insert(id);
        assert_eq!(tab.file().expect("file fixture").cursor(), Some(id));
        assert!(!tab.file().expect("file fixture").selection().is_empty());

        script.emit(quickthorn_vfs::WatchEvent {
            path: path.clone(),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        // Give the watch worker a real-time head start to drain the
        // scripted event under the current clock value, then move
        // simulated time comfortably past the (session-private) 50ms
        // debounce window — mirrors `session.rs`'s own
        // `settle_then_advance_past_debounce`.
        std::thread::sleep(Duration::from_millis(100));
        clock.advance(Duration::from_millis(100));

        assert!(
            wait_for(
                || tab
                    .file()
                    .expect("file fixture")
                    .session()
                    .enumeration_epoch()
                    > 0,
                Duration::from_secs(5)
            ),
            "the rescan never landed"
        );

        // Before reconciliation, the tab still holds the stale ids — this
        // is not itself a bug (nothing has read them since), but it pins
        // that the epoch bump alone doesn't retroactively fix anything;
        // `sync_enumeration_epoch` is what has to run.
        assert_eq!(tab.file().expect("file fixture").cursor(), Some(id));

        assert!(
            tab.file_mut()
                .expect("file fixture")
                .sync_enumeration_epoch(),
            "sync_enumeration_epoch must report that it reset something"
        );

        let restored = tab.file().expect("file fixture").cursor();
        assert_ne!(
            restored, None,
            "the cursor must survive a rescan by rebinding onto its basename"
        );
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            Some(0),
            "f.txt is still the only entry — the cursor lands back on its row"
        );
        assert_eq!(
            restored
                .and_then(|id| tab.file().expect("file fixture").session().entry(id))
                .map(|row| row.name),
            Some("f.txt".to_owned()),
            "the restored cursor must name the same file, under the fresh id space"
        );
        let (_, adopted_epoch) = tab.file().expect("file fixture").cursor_with_epoch();
        assert_eq!(
            adopted_epoch,
            tab.file()
                .expect("file fixture")
                .session()
                .enumeration_epoch(),
            "the restored id must be filed under the CURRENT enumeration"
        );
        assert!(
            tab.file().expect("file fixture").selection().is_empty(),
            "selection must still be cleared once the tab reconciles after a rescan"
        );
    }

    /// The display half of the superseded-id rule (selection-model spec:
    /// "A superseded id is not resolvable between the rescan and the next
    /// cursor command"): until the tab reconciles, `query_window` must NOT
    /// decorate rows with the stale cursor or selection. `EntryId`s are bare
    /// slot indices, so an unresolved read would highlight/select whichever
    /// entry now occupies the slot — here `zzz.txt`, which the user never
    /// picked.
    #[test]
    fn stale_cursor_and_selection_do_not_alias_between_rescan_and_reconcile() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let path = vp("/a");
        let initial = FakeVfs::builder().dir("/a").file("/a/f_old.txt", 1).build();
        let current = FakeVfs::builder().dir("/a").file("/a/zzz.txt", 1).build();
        let (provider, script) = two_phase(initial, current, &path);
        let clock = LocalTestClock::new();

        let session =
            ListingSession::open_with_watch(provider, path.clone(), Arc::new(clock.clone()))
                .expect("open_with_watch must succeed");
        assert!(wait_for(|| session.is_complete(), Duration::from_secs(5)));

        let mut tab = Tab::new(TabId::new(1), path.clone(), session);
        let stale_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("f_old.txt at index 0");
        tab.file_mut()
            .expect("file fixture")
            .set_cursor(Some(stale_id));
        tab.file_mut()
            .expect("file fixture")
            .selection_mut()
            .insert(stale_id);

        script.emit(quickthorn_vfs::WatchEvent {
            path: path.clone(),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        std::thread::sleep(Duration::from_millis(100));
        clock.advance(Duration::from_millis(100));
        assert!(wait_for(
            || tab
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0,
            Duration::from_secs(5)
        ));

        // Slot 0 now names zzz.txt — exactly the entry the stale ids must
        // NOT be allowed to light up.
        let window = tab.file().expect("file fixture").query_window(0, 10);
        assert_eq!(window.rows.len(), 1);
        assert_eq!(window.rows[0].name, "zzz.txt");
        assert_eq!(
            window.cursor_index, None,
            "an unreconciled cursor must render absent, not aliased onto zzz.txt"
        );
        assert!(
            window.rows.iter().all(|row| !row.selected),
            "an unreconciled selection must not decorate any row"
        );

        // Reconciling without the entry present falls back to absent.
        assert!(tab
            .file_mut()
            .expect("file fixture")
            .sync_enumeration_epoch());
        assert_eq!(
            tab.file().expect("file fixture").cursor(),
            None,
            "a vanished basename leaves no cursor"
        );
    }

    /// The same superseded-id rule, for the owned Cut offer's rows.
    ///
    /// `pending_cut` is decorated from ids
    /// (`Workspace::pending_cut_entries`) resolved by a *separate* read, so a
    /// `Rescan` can land between that read and this one. An `EntryId` is a
    /// bare slot index, so a set carried across it names whatever now
    /// occupies those slots — here `zzz.txt`, which was never cut. The
    /// decoration is therefore layered inside this call, under the SAME
    /// freshness check `selected` uses: both go blank together or neither
    /// does. (ADR-0011; group-02 review finding 3.)
    #[test]
    fn a_stale_pending_cut_set_does_not_alias_between_rescan_and_reconcile() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let path = vp("/a");
        let initial = FakeVfs::builder().dir("/a").file("/a/f_old.txt", 1).build();
        let current = FakeVfs::builder().dir("/a").file("/a/zzz.txt", 1).build();
        let (provider, script) = two_phase(initial, current, &path);
        let clock = LocalTestClock::new();

        let session =
            ListingSession::open_with_watch(provider, path.clone(), Arc::new(clock.clone()))
                .expect("open_with_watch must succeed");
        assert!(wait_for(|| session.is_complete(), Duration::from_secs(5)));

        let mut tab = Tab::new(TabId::new(1), path.clone(), session);
        let staged_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("f_old.txt at index 0");
        let staged_name = tab
            .file()
            .expect("file fixture")
            .session()
            .entry(staged_id)
            .map(|row| row.name)
            .expect("the staged row must exist before the rescan");
        // Both decorations start from the same id, so the assertions below
        // compare two things that really did agree a moment ago.
        tab.file_mut()
            .expect("file fixture")
            .selection_mut()
            .insert(staged_id);
        let observed = tab.file().expect("file fixture").query_window(0, 10);
        let pending = tab
            .file()
            .expect("file fixture")
            .session()
            .capture_named_stamps(
                tab.file().expect("file fixture").enumeration_epoch(),
                observed.source_id,
                observed.generation,
                &[staged_name.as_str()],
            );

        let (before, _) = tab.file().expect("file fixture").query_window_with_ids(
            0,
            10,
            Some((
                tab.file().expect("file fixture").enumeration_epoch(),
                &pending,
            )),
        );
        assert_eq!(before.rows.len(), 1);
        assert_eq!(before.rows[0].name, staged_name);
        assert!(
            before.rows[0].pending_cut && before.rows[0].selected,
            "the fixture must start with the row both marked and pending"
        );

        script.emit(quickthorn_vfs::WatchEvent {
            path: path.clone(),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        std::thread::sleep(Duration::from_millis(100));
        clock.advance(Duration::from_millis(100));
        assert!(wait_for(
            || tab
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0,
            Duration::from_secs(5)
        ));

        let (window, _) = tab.file().expect("file fixture").query_window_with_ids(
            0,
            10,
            Some((
                tab.file().expect("file fixture").enumeration_epoch(),
                &pending,
            )),
        );
        assert_eq!(window.rows.len(), 1);
        assert_ne!(
            window.rows[0].name, staged_name,
            "slot 0 must now name a DIFFERENT file, or this proves nothing"
        );
        assert!(
            window.rows.iter().all(|row| !row.pending_cut),
            "an unreconciled Cut offer must not paint pending-cut onto whatever \
             now occupies its slots"
        );
        assert!(
            window.rows.iter().all(|row| !row.selected),
            "and the marks it was staged beside must blank on the same rows, \
             out of the same freshness check"
        );
    }

    /// Restore must land the cursor on the SAME FILE at its NEW position,
    /// not at its old index: entries inserted ahead of it by the rescan
    /// shift every later row down.
    #[test]
    fn sync_enumeration_epoch_restores_the_cursor_onto_its_new_position() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let path = vp("/a");
        let initial = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .file("/a/ccc.txt", 1)
            .build();
        let current = FakeVfs::builder()
            .dir("/a")
            .file("/a/000.txt", 1)
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .file("/a/ccc.txt", 1)
            .build();
        let (provider, script) = two_phase(initial, current, &path);
        let clock = LocalTestClock::new();

        let session =
            ListingSession::open_with_watch(provider, path.clone(), Arc::new(clock.clone()))
                .expect("open_with_watch must succeed");
        assert!(wait_for(|| session.is_complete(), Duration::from_secs(5)));

        let mut tab = Tab::new(TabId::new(1), path.clone(), session);
        let ccc_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(2)
            .expect("ccc.txt at index 2");
        tab.file_mut()
            .expect("file fixture")
            .set_cursor(Some(ccc_id));
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            Some(2)
        );

        script.emit(quickthorn_vfs::WatchEvent {
            path: path.clone(),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        std::thread::sleep(Duration::from_millis(100));
        clock.advance(Duration::from_millis(100));
        assert!(wait_for(
            || tab
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0,
            Duration::from_secs(5)
        ));

        assert!(tab
            .file_mut()
            .expect("file fixture")
            .sync_enumeration_epoch());
        assert_eq!(
            tab.file().expect("file fixture").cursor_view_index(),
            Some(3),
            "000.txt sorts first now, so ccc.txt moved to row 3 — the cursor follows the FILE"
        );
        assert_eq!(
            tab.file()
                .expect("file fixture")
                .cursor()
                .and_then(|id| tab.file().expect("file fixture").session().entry(id))
                .map(|row| row.name),
            Some("ccc.txt".to_owned())
        );
    }

    /// A two-phase provider for rescan tests: serves `initial`'s listing on
    /// the FIRST call and `current`'s on every call after (`FakeVfs` is
    /// immutable post-build, so "the directory changed" is modeled as a
    /// second, already-different `FakeVfs`). Mirrors session.rs's private
    /// helper of the same shape.
    fn two_phase(
        initial: FakeVfs,
        current: FakeVfs,
        watch_path: &VPath,
    ) -> (
        Arc<dyn quickthorn_vfs::VfsProvider + Send + Sync>,
        quickthorn_testkit::WatchScript,
    ) {
        struct TwoPhase {
            list_calls: std::sync::atomic::AtomicUsize,
            initial: FakeVfs,
            current: FakeVfs,
        }
        impl quickthorn_vfs::VfsProvider for TwoPhase {
            fn capabilities(&self) -> quickthorn_vfs::Capabilities {
                quickthorn_vfs::Capabilities {
                    metadata_no_follow: false,
                    read_bounded_no_follow: false,
                    ..self.initial.capabilities()
                }
            }
            fn list(
                &self,
                path: &VPath,
                opts: quickthorn_vfs::ListOptions,
            ) -> quickthorn_vfs::Result<quickthorn_vfs::ListingStream> {
                let call = self
                    .list_calls
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if call == 0 {
                    self.initial.list(path, opts)
                } else {
                    self.current.list(path, opts)
                }
            }
            fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::Metadata> {
                self.current.metadata(path)
            }
            fn watch(&self, path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::WatchStream> {
                self.initial.watch(path)
            }
        }
        let script = initial.watch_script(watch_path);
        let provider = Arc::new(TwoPhase {
            list_calls: std::sync::atomic::AtomicUsize::new(0),
            initial,
            current,
        });
        (provider, script)
    }

    /// The regression this guards: navigation must not silently keep stale
    /// selection/cursor ids around once the session (and its EntryId space)
    /// has been replaced.
    #[test]
    fn apply_navigation_clears_cursor_selection_and_records_history() {
        let vfs_a = FakeVfs::builder().dir("/a").file("/a/f.txt", 1).build();
        let mut tab = tab_at(1, vfs_a, "/a");
        let id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("f.txt");
        tab.file_mut().expect("file fixture").set_cursor(Some(id));
        tab.file_mut()
            .expect("file fixture")
            .selection_mut()
            .insert(id);
        assert!(!tab.file().expect("file fixture").selection().is_empty());

        let vfs_b = FakeVfs::builder().dir("/a").dir("/a/sub").build();
        let new_session = open_at(vfs_b, "/a/sub");
        tab.apply_navigation(vp("/a/sub"), new_session, HistoryMode::Push);

        assert_eq!(tab.file().expect("file fixture").path(), &vp("/a/sub"));
        assert_eq!(
            tab.file().expect("file fixture").cursor(),
            None,
            "cursor must reset across a navigation"
        );
        assert!(
            tab.file().expect("file fixture").selection().is_empty(),
            "selection must reset across a navigation (fresh EntryId space)"
        );
        assert_eq!(
            tab.history().back(),
            &[quickthorn_api::PaneRoute::file("/a")]
        );
    }

    /// remote-recovery spec deferral (task 3.1): the retained-fact half of
    /// the async-`Failed`-listing conversion. A guarding fixture: `rows`
    /// carries a real entry (`keep.txt`), which is exactly what makes this
    /// discriminating — a converter that always wrote `cached: None`
    /// regardless of its `cached` argument would still pass every OTHER
    /// assertion here but fail `has_cached_context`.
    #[test]
    fn fail_live_remote_to_unavailable_retains_destination_and_cached_rows() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/keep.txt", 1).build();
        let mut tab = tab_at(1, vfs, "/a");
        let remote = quickthorn_api::RemoteRouteIdentity::Sftp {
            host: "host.test".to_owned(),
            port: 22,
            username: "alice".to_owned(),
            root: "/".to_owned(),
            relative_path: "a".to_owned(),
        };
        tab.set_remote_identity(Some(remote.clone()));

        let rows = tab.file().expect("file fixture").query_window(0, 16).rows;
        assert!(
            !rows.is_empty(),
            "fixture: at least one row must have landed to retain"
        );

        let converted = tab.fail_live_remote_to_unavailable(
            quickthorn_api::UnavailableCause::TransportOther,
            rows.clone(),
        );
        assert!(
            converted,
            "a File tab with a known remote identity must convert"
        );
        assert!(
            tab.file().is_err(),
            "the tab must no longer serve a live listing"
        );

        let quickthorn_api::PaneRoute::Unavailable {
            path,
            remote: retained_remote,
            cause,
            has_cached_context,
        } = tab.route()
        else {
            panic!("expected Unavailable, got {:?}", tab.route());
        };
        assert_eq!(path.as_str(), "/a");
        assert_eq!(retained_remote, Some(remote));
        assert_eq!(cause, quickthorn_api::UnavailableCause::TransportOther);
        assert!(
            has_cached_context,
            "rows landed before the failure — this must read as cached \
             stale context, never a cold restart's None"
        );
    }

    /// Never guesses an identity for a tab with none (design decision 1,
    /// "never guess another share") — a no-op, not a fabricated Unavailable
    /// route.
    #[test]
    fn fail_live_remote_to_unavailable_is_a_noop_without_a_remote_identity() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut tab = tab_at(1, vfs, "/a");
        let converted = tab.fail_live_remote_to_unavailable(
            quickthorn_api::UnavailableCause::TransportOther,
            Vec::new(),
        );
        assert!(
            !converted,
            "a tab with no remote identity must never be guessed into Unavailable"
        );
        assert!(tab.file().is_ok(), "must remain a live local tab");
    }
}
