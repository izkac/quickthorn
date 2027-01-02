//! `impl Workspace`: tab lifecycle (Task 5.6) — new tab, close tab, and
//! switch within a column or activate an opaque tab id across columns.

use crate::command::PaneSide;
use crate::error::Result;

use super::history::HistoryMode;
use super::tab::{Tab, TabId};
use super::Workspace;

/// How many closed tabs `tab.reopen_closed` remembers (UX-31).
pub(crate) const MAX_CLOSED_TABS: usize = 10;

/// What reopening a closed tab needs: where it was and what it pointed at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClosedTab {
    pub(crate) side: PaneSide,
    pub(crate) route: quickthorn_api::PaneRoute,
    pub(crate) cursor_name: Option<String>,
}

impl ClosedTab {
    fn of(side: PaneSide, tab: &Tab) -> Self {
        Self {
            side,
            route: tab.route(),
            cursor_name: tab
                .file()
                .ok()
                .and_then(|file| file.cursor_row_within_epoch())
                .map(|row| row.name),
        }
    }
}

impl Workspace {
    /// Remember a tab that is about to close (bounded, newest last).
    fn remember_closed_tab(&mut self, closed: ClosedTab) {
        if self.closed_tabs.len() == MAX_CLOSED_TABS {
            self.closed_tabs.pop_front();
        }
        self.closed_tabs.push_back(closed);
    }

    /// `tab.reopen_closed` (`Ctrl+Shift+T`, UX-31): reopen the most recently
    /// closed tab in its own column, at its route, with the cursor queued
    /// back onto the row it was on. A no-op when nothing has been closed.
    ///
    /// # Errors
    /// Whatever navigating to the remembered route refuses with (e.g. the
    /// folder no longer exists); the temporary tab is removed again and the
    /// record is dropped, so a dead entry cannot block the ones behind it.
    pub fn reopen_closed_tab(&mut self) -> Result<()> {
        let Some(closed) = self.closed_tabs.pop_back() else {
            return Ok(());
        };
        let side = closed.side;
        self.new_tab(side)?;
        let index = self.column(side).active_index();
        if let Err(error) = self.navigate_route_tab(side, index, closed.route, HistoryMode::Push) {
            self.discard_failed_tab(side, index)?;
            return Err(error);
        }
        if let Some(name) = closed.cursor_name {
            if let Some(file) = self
                .column_mut(side)
                .tab_mut(index)
                .and_then(|tab| tab.file_mut().ok())
            {
                file.set_pending_cursor(super::tab::PendingCursor::Name(name));
            }
        }
        self.set_active_side(side);
        Ok(())
    }

    /// Remove the tab just opened at `index` because its folder could not be
    /// opened. Not a user close, so nothing is remembered for reopening.
    pub(super) fn discard_failed_tab(&mut self, side: PaneSide, index: usize) -> Result<()> {
        let id = self.column(side).active().id();
        self.column_mut(side).close_tab(index)?;
        self.last_compare_notice = None;
        self.prune_unused_git_revisions();
        self.prune_unused_archive_mounts();
        self.forget_tab_state(id);
        self.sync_folder_tree_follow();
        Ok(())
    }

    /// `tab.lock_toggle` (UX-31): lock or unlock the named tab, or the active
    /// pane's active tab when none is named.
    ///
    /// # Errors
    /// [`crate::CoreError::UnknownTab`] if no open tab carries `id`.
    pub fn toggle_tab_lock(&mut self, id: Option<TabId>) -> Result<()> {
        let id = id.unwrap_or_else(|| self.column(self.active_side()).active().id());
        for side in [PaneSide::Left, PaneSide::Right] {
            let index = self
                .column(side)
                .tabs()
                .iter()
                .position(|tab| tab.id() == id);
            if let Some(tab) = index.and_then(|index| self.column_mut(side).tab_mut(index)) {
                let locked = !tab.is_locked();
                tab.set_locked(locked);
                self.mark_session_dirty();
                return Ok(());
            }
        }
        Err(crate::error::CoreError::UnknownTab(id.get()))
    }

    /// UX-31: whether navigating the tab at `index` must open the destination
    /// in a new tab beside it instead — a locked tab, on a real navigation
    /// (not a refresh, and not an Unavailable route's recovery, which re-opens
    /// the same destination).
    pub(super) fn redirects_navigation(
        &self,
        side: PaneSide,
        index: usize,
        mode: HistoryMode,
    ) -> bool {
        !matches!(mode, HistoryMode::Refresh)
            && self
                .column(side)
                .tab(index)
                .is_some_and(|tab| tab.is_locked() && !tab.is_unavailable())
    }

    /// Insert a navigation's destination tab beside the locked tab at
    /// `index` and make it active; returns its index.
    pub(super) fn open_beside_locked(&mut self, side: PaneSide, index: usize, tab: Tab) -> usize {
        let at = self.column_mut(side).insert_tab_after(index, tab);
        self.mark_session_dirty();
        self.note_project_places(side);
        at
    }

    /// A fresh tab id for a tab built outside [`Self::new_tab`].
    pub(super) fn next_tab_id(&mut self) -> TabId {
        self.alloc_tab_id()
    }

    /// `tab.new`: open a new tab in `side`'s column at its active tab's
    /// current path, and make the new tab active (workspace-session spec:
    /// "opening a new tab duplicates the active tab's path" and "becomes
    /// active").
    ///
    /// A genuinely independent session — not a shared handle — so the new
    /// tab enumerates on its own and gets its own fresh `EntryId` space,
    /// cursor, and selection (both start empty, same as any freshly opened
    /// tab).
    pub fn new_tab(&mut self, side: PaneSide) -> Result<()> {
        let route = self.column(side).active().route();
        if matches!(route, quickthorn_api::PaneRoute::Trash { .. }) {
            let id = self.alloc_tab_id();
            let (mut tab, liveness, route_gen) = Tab::new_trash_placeholder(id);
            let trash = self.trash();
            let drives = self
                .drives
                .read_cached()
                .map(|snapshot| snapshot.entries)
                .unwrap_or_default();
            let event_tx = self.global_event_sender();
            let session = crate::trash_session::TrashSession::open(
                crate::trash_session::TrashEnumContext {
                    side,
                    tab: id,
                    route_liveness: liveness,
                    expected_route_gen: route_gen,
                    trash,
                    drives,
                    event_tx,
                },
                String::new(),
                None,
            );
            tab.install_trash_session(session);
            self.column_mut(side).push_tab(tab);
            self.sync_folder_tree_follow();
            self.mark_session_dirty();
            self.note_project_places(side);
            return Ok(());
        }
        if !matches!(
            route,
            quickthorn_api::PaneRoute::File { .. } | quickthorn_api::PaneRoute::GitRevision { .. }
        ) {
            let id = self.alloc_tab_id();
            let tab = Tab::catalogue(id, route)?;
            self.column_mut(side).push_tab(tab);
            self.sync_folder_tree_follow();
            self.mark_session_dirty();
            self.note_project_places(side);
            return Ok(());
        }
        let git_rev = self.column(side).active().git_revision().cloned();
        let path = self.column(side).active().file()?.path().clone();
        let locations = self.cached_drive_locations();
        let known_dir_size = self.known_dir_size_for(&path);
        let session = super::open_session_with_refresh_cache(
            &self.mounts,
            &path,
            &self.clock,
            &locations,
            None,
            known_dir_size,
        )?;
        // workspace-session spec, Task 5.4 (show_hidden) + Task 6.3 (sort
        // key/direction): a tab being CREATED (this is `tab.new`'s entry
        // point) adopts the configured `[panel]` defaults — unlike a tab
        // being RESTORED (`Workspace::open_from_session`'s
        // `open_restored_tab` closure in `session_persist.rs`, which never
        // touches this and so always starts a fresh session at the table's
        // own defaults), so restoring a session never silently rewrites the
        // view the user left. No settings store attached is a silent no-op
        // — the session already starts at those same defaults, so there is
        // nothing to apply.
        //
        // `.ok()` deliberately collapses a corrupt/unreadable settings file
        // into "use the default", with no error recorded here. That is not a
        // swallowed failure: `Query::Settings` loads the SAME store and
        // propagates the load error as a typed one, so a user whose settings
        // file is corrupt is told so by the surface that exists to read
        // settings. Opening a tab is not that surface, and it has no error
        // channel of its own to add one to — `tab.new` returning an error
        // because a preference could not be read would make a corrupt
        // preferences file stop the user working, which is precisely what
        // the soft-fail pattern exists to avoid.
        let configured_settings = self.settings_store().and_then(|store| store.load().ok());
        if let Some(settings) = &configured_settings {
            super::apply_configured_panel_defaults(&session, settings);
        }
        let id = self.alloc_tab_id();
        if self.has_usage_scan() {
            self.register_tab_usage(id, &path, &session);
        }
        self.bus.spawn_pump(side, id, session.events());
        let has_parent = super::navigation::parent_target_of(&self.mounts, &path).is_some();
        let mut tab = Tab::new(id, path, session);
        tab.set_has_parent(has_parent);
        tab.set_git_revision(git_rev);
        if let quickthorn_api::PaneRoute::File { remote, .. } = route {
            tab.set_remote_identity(remote);
        }
        self.column_mut(side).push_tab(tab);
        self.sync_folder_tree_follow();
        self.mark_session_dirty();
        self.note_project_places(side);
        Ok(())
    }

    /// `tab.close`: close the tab at `index` in `side`'s column.
    ///
    /// # Errors
    /// [`crate::CoreError::LastTabInColumn`] if `index` names the column's
    /// only tab — refused outright, the tab remains exactly as it was. See
    /// [`super::pane::PaneColumn::close_tab`] for the full contract
    /// (including index-range checking and active-index adjustment).
    pub fn close_tab(&mut self, side: PaneSide, index: usize) -> Result<()> {
        self.record_successful_folder_visits();
        self.poll_favorite_health();
        // Read the id BEFORE the close, and forget the tab's per-tab state
        // only AFTER it succeeded — a refused close must leave everything
        // exactly as it was.
        let closing = self.column(side).tabs().get(index).map(|tab| tab.id());
        let record = self
            .column(side)
            .tabs()
            .get(index)
            .map(|tab| ClosedTab::of(side, tab));
        let closable = self.column(side).tabs().len() > 1
            && !self
                .column(side)
                .tabs()
                .get(index)
                .is_some_and(Tab::is_locked);
        if let Some(tab) = closing.filter(|_| closable) {
            self.before_favorite_health_route_change(tab);
        }
        self.column_mut(side).close_tab(index)?;
        if let Some(record) = record {
            self.remember_closed_tab(record);
        }
        if let Some(id) = closing {
            self.forget_tab_state(id);
        }
        self.last_compare_notice = None;
        self.prune_unused_git_revisions();
        self.sync_folder_tree_follow();
        self.mark_session_dirty();
        self.note_project_places(side);
        Ok(())
    }

    /// Drop whatever workspace-level state was keyed to a tab that no longer
    /// exists.
    ///
    /// [`super::TabId`]s are never reused, so anything left keyed to a closed
    /// tab is unreachable forever — it would just sit in its map for the
    /// workspace's lifetime. Today that is the previous-copy selection
    /// snapshot (`workspace::reconcile`), whose own doc comment promises "at
    /// most one entry per tab"; this is what makes that true.
    ///
    /// The pending cursor landing (`workspace::reconcile`) goes with it for
    /// exactly the same reason.
    ///
    /// Outstanding operation captures are deliberately NOT dropped here: they
    /// are already bounded (`MAX_CAPTURED_OPERATIONS`), and one whose tab is
    /// gone reports [`super::ReconciliationOutcome::TabGone`] on the next
    /// reconciliation and is dropped there — which is a report a caller can
    /// see, rather than a silent disappearance.
    fn forget_tab_state(&mut self, id: super::TabId) {
        self.git_changes.markers.forget_tab(id);
        self.enrichment.forget_tab(id);
        self.vcs_ancestry_cache.forget_tab(id);
        self.unregister_tab_usage(id);
        self.previous_selections.remove(&id);
        self.pending_cursor_continuity.remove(&id);
        self.last_reconciliations.remove(&id);
        self.live_retry_notice.remove(&id);
        self.hide_folder_tree_view(crate::folder_tree::TreeViewId::Tab(id));
    }

    /// `tab.close` as the registry handler actually invokes it: the active
    /// side's active tab.
    pub fn close_active_tab(&mut self) -> Result<()> {
        let side = self.active_side();
        let index = self.column(side).active_index();
        self.close_tab(side, index)
    }

    /// `tab.activate`: activate the tab carrying `id` and make its owning
    /// pane active. The id is located across both columns before anything is
    /// mutated, so an unknown id leaves the workspace unchanged.
    pub fn activate_tab_by_id(&mut self, id: TabId) -> Result<()> {
        let target = [PaneSide::Left, PaneSide::Right]
            .into_iter()
            .find_map(|side| {
                self.column(side)
                    .tabs()
                    .iter()
                    .position(|tab| tab.id() == id)
                    .map(|index| (side, index))
            })
            .ok_or(crate::error::CoreError::UnknownTab(id.get()))?;

        let (side, index) = target;
        if self.column(side).active_index() != index {
            self.column_mut(side).set_active(index)?;
            self.mark_session_dirty();
            self.note_project_places(side);
        }
        if self.active_side() == side {
            self.sync_folder_tree_follow();
        } else {
            self.set_active_side(side);
        }
        Ok(())
    }

    /// `tab.close` with an explicit target: the tab carrying `id`, in
    /// whichever column holds it. This is the tabstrip ✕ path — a frontend
    /// names the tab it rendered without having to activate it (or even its
    /// pane) first.
    ///
    /// # Errors
    /// [`crate::CoreError::UnknownTab`] if no open tab carries `id`;
    /// [`crate::CoreError::LastTabInColumn`] if it is its column's only tab.
    pub fn close_tab_by_id(&mut self, id: TabId) -> Result<()> {
        for side in [PaneSide::Left, PaneSide::Right] {
            let index = self
                .column(side)
                .tabs()
                .iter()
                .position(|tab| tab.id() == id);
            if let Some(index) = index {
                return self.close_tab(side, index);
            }
        }
        Err(crate::error::CoreError::UnknownTab(id.get()))
    }

    /// `tab.close_others`: close every tab in the active side's column
    /// except the active one. Infallible at the column level (the active tab
    /// is kept, so the never-empty invariant holds), and a no-op on a
    /// single-tab column.
    pub fn close_other_tabs(&mut self) -> Result<()> {
        let side = self.active_side();
        // Same bookkeeping as [`Self::close_tab`], which this deliberately
        // does not route through (the column closes them as a batch).
        let records: Vec<_> = {
            let column = self.column(side);
            let kept = column.active().id();
            column
                .tabs()
                .iter()
                .filter(|tab| tab.id() != kept && !tab.is_locked())
                .map(|tab| ClosedTab::of(side, tab))
                .collect()
        };
        let closed = self.column_mut(side).close_others();
        self.prune_unused_archive_mounts();
        for record in records {
            self.remember_closed_tab(record);
        }
        for tab in closed {
            self.forget_tab_state(tab.id());
        }
        self.last_compare_notice = None;
        self.prune_unused_git_revisions();
        self.mark_session_dirty();
        Ok(())
    }

    /// Switch `side`'s active tab to `index`.
    pub fn set_active_tab(&mut self, side: PaneSide, index: usize) -> Result<()> {
        self.column_mut(side).set_active(index)?;
        self.sync_folder_tree_follow();
        self.mark_session_dirty();
        self.note_project_places(side);
        Ok(())
    }

    /// `tab.next`: activate the tab after the current one in `side`'s
    /// column, wrapping from the last tab back to the first — Total
    /// Commander's `Ctrl+Tab` behavior. A no-op (stays on the same, only
    /// tab) when the column has just one tab.
    pub fn next_tab(&mut self, side: PaneSide) -> Result<()> {
        let next = {
            let column = self.column_mut(side);
            let len = column.tabs().len();
            (column.active_index() + 1) % len
        };
        self.set_active_tab(side, next)
    }

    /// `tab.prev`: the mirror of [`Self::next_tab`] — wraps from the first
    /// tab back to the last (`Ctrl+Shift+Tab`).
    pub fn prev_tab(&mut self, side: PaneSide) -> Result<()> {
        let prev = {
            let column = self.column_mut(side);
            let len = column.tabs().len();
            (column.active_index() + len - 1) % len
        };
        self.set_active_tab(side, prev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::{SortDirection, SortKey};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{MountTable, VPath};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid test path")
    }

    fn mounts(vfs: FakeVfs) -> MountTable {
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
        table
    }

    fn wait_complete(session: &crate::session::ListingSession) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "enumeration never completed");
    }

    fn workspace(vfs: FakeVfs, left: &str, right: &str) -> Workspace {
        let ws = Workspace::new(mounts(vfs), vp(left), vp(right)).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws
    }

    /// workspace-session spec scenario: a new tab in a column whose active
    /// tab is `/a` is at `/a` and becomes active.
    #[test]
    fn new_tab_duplicates_the_active_tabs_path_and_becomes_active() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.new_tab(PaneSide::Left).expect("new tab must succeed");

        let column = ws.column(PaneSide::Left);
        assert_eq!(column.tabs().len(), 2);
        assert_eq!(column.active_index(), 1);
        assert_eq!(
            column.active().file().expect("file fixture").path(),
            &vp("/a")
        );
    }

    /// Task 4.2: `tab.new` must thread the workspace's cached `Location`
    /// registry into classification, not silently open every new tab under
    /// the local budget. Proven end-to-end through the real `tab.new`
    /// command (4.1 already covers the classifier directly): a clock past
    /// the local stall threshold but short of the network one must stall
    /// the plain local-path tab while leaving `new_tab`'s duplicate on the
    /// cached-Network-Location path un-stalled. If the plumbing dropped the
    /// locations (e.g. passed `&[]` instead of
    /// `self.cached_drive_locations()`), the new tab would wrongly apply
    /// the local threshold and both sides would stall together.
    #[test]
    fn new_tab_on_a_cached_network_location_path_applies_the_network_stall_threshold() {
        use crate::clock::test_support::LocalTestClock;
        use crate::clock::Clock;
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use quickthorn_testkit::{FaultRule, OpKind};
        use std::path::PathBuf;

        // The injected clock never advances during a `wait_for` spin — only
        // real wall time does — so the negative assertion below (the
        // Network session must NOT reach `Stalled`) always burns the full
        // timeout with no chance of a false pass from waiting longer:
        // 500 ms proves exactly what 5 s would. Every OTHER wait here
        // (gate entry, the positive local-stall check) resolves within a
        // few milliseconds — `session.rs`'s `IDLE_POLL_TICK` is 5 ms — so
        // 500 ms stays generous headroom for those, not a tight budget.
        const POLL_TIMEOUT: Duration = Duration::from_millis(500);
        // Only a bound on a worker thread starting; generous for loaded hosts.
        const ENTER_TIMEOUT: Duration = Duration::from_secs(5);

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
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        struct FixedProbe(DriveSnapshot);
        impl DriveProbe for FixedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.0.clone()
            }
        }

        // Two INDEPENDENT `FakeVfs` instances, each mounted directly at its
        // target path, not one shared instance: `FakeVfs::check` holds its
        // fault-schedule mutex across `HangGate::await_release` (see
        // `FaultRule::hang`'s doc comment), so a permanently-hung call on a
        // shared instance would block every other call into it too —
        // including the metadata pre-check `new_tab`'s own open needs.
        let vfs_net = FakeVfs::builder().build();
        // The left pane's initial open at `/mnt/nas` (call 1) passes through
        // untouched — it's `new_tab`'s duplicate (call 2) that must hang, so
        // the session under test never reaches Complete before the clock is
        // driven past the local threshold.
        let (net_rule, net_gate) = FaultRule::hang(OpKind::List);
        vfs_net.schedule(net_rule.on_path(&VPath::root()).after_calls(1));

        let vfs_local = FakeVfs::builder().build();
        // The right pane's plain local-path session hangs from its one and
        // only open — the sanity comparison that proves the polling
        // mechanism itself works within this test's real-time budget.
        let (local_rule, local_gate) = FaultRule::hang(OpKind::List);
        vfs_local.schedule(local_rule.on_path(&VPath::root()));

        let mut table = MountTable::new();
        table.mount(vp("/mnt/nas"), Arc::new(vfs_net));
        table.mount(vp("/local"), Arc::new(vfs_local));

        let drives = DriveCache::new(Box::new(FixedProbe(DriveSnapshot {
            entries: vec![DriveEntry {
                root: PathBuf::from("/mnt/nas"),
                label: "nas".to_owned(),
                kind: VolumeKind::Network,
                media: quickthorn_platform::drives::MediaKind::Unknown,
                access: DriveAccess::Reachable,
                total_bytes: None,
                available_bytes: None,
                smb_identity: None,
            }],
            errors: Vec::new(),
        })));

        let clock = LocalTestClock::new();
        let mut ws = Workspace::new_with_clock_and_drives(
            table,
            vp("/mnt/nas"),
            vp("/local"),
            Arc::new(clock.clone()) as Arc<dyn Clock>,
            drives,
        )
        .expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        // Warm the drive cache so `cached_drive_locations` sees the Network
        // entry (classification only ever reads this cache, never probes).
        ws.list_locations(false);

        ws.new_tab(PaneSide::Left).expect("new tab must succeed");

        assert!(
            net_gate.wait_until_entered(ENTER_TIMEOUT),
            "new_tab's duplicate session on the Network Location path must enter list()"
        );
        assert!(
            local_gate.wait_until_entered(ENTER_TIMEOUT),
            "the right pane's plain local-path session must enter list()"
        );

        let budgets = crate::ListingBudgets::default();
        // Past the local stall threshold, short of the network one.
        clock.advance(budgets.local.stall_after + Duration::from_millis(1));

        assert!(
            wait_for(
                || ws
                    .column(PaneSide::Right)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .enumeration_phase()
                    == crate::EnumerationPhase::Stalled,
                POLL_TIMEOUT,
            ),
            "sanity: the plain local-path session must stall at the local threshold"
        );
        assert!(
            !wait_for(
                || ws
                    .column(PaneSide::Left)
                    .tab(1)
                    .expect("tab 1")
                    .file().expect("file fixture").session()
                    .enumeration_phase()
                    == crate::EnumerationPhase::Stalled,
                POLL_TIMEOUT,
            ),
            "new_tab's session on a cached Network Location path must not stall at the local threshold"
        );

        net_gate.release();
        local_gate.release();
    }

    #[test]
    fn new_tab_opens_an_independent_session_not_a_shared_one() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("new tab must succeed");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        let old_tab_id = ws.column(PaneSide::Left).tab(0).expect("tab 0").id();
        let new_tab_id = ws.column(PaneSide::Left).tab(1).expect("tab 1").id();
        assert_ne!(
            old_tab_id, new_tab_id,
            "the new tab must have its own identity"
        );

        // Filtering the new (active) tab must not affect the old one — proof
        // the sessions are independent, not shared handles.
        ws.quick_filter("nothing-matches").expect("quick filter");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            0
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .tab(0)
                .expect("tab 0")
                .file()
                .expect("file fixture")
                .session()
                .filter(),
            None,
            "the original tab's filter must be untouched"
        );
    }

    /// workspace-session spec, Task 5.4: a NEW tab honours the configured
    /// `[panel] show_hidden` default — the seam this task closes is
    /// `Workspace::new_tab`, which is what `tab.new` dispatches to. The
    /// tab that already existed before the settings store was attached
    /// must stay untouched, proving this is applied at creation time, not
    /// retroactively to every tab a workspace happens to hold.
    #[test]
    fn new_tab_honours_the_configured_show_hidden_default() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/visible.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            1,
            "the pre-existing tab must default to hidden-excluded"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::SettingsStore::at(dir.path().join("settings.toml"));
        let settings = crate::Settings {
            panel: crate::PanelSettings {
                show_hidden: true,
                ..Default::default()
            },
            ..Default::default()
        };
        store.save(&settings).expect("seed settings");
        ws.set_settings_store(store);

        ws.new_tab(PaneSide::Left).expect("new tab must succeed");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        assert!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .show_hidden(),
            "a newly created tab must adopt the configured show_hidden default"
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            2
        );

        assert!(
            !ws.column(PaneSide::Left)
                .tab(0)
                .expect("tab 0")
                .file()
                .expect("file fixture")
                .session()
                .show_hidden(),
            "the pre-existing tab must not be retroactively rewritten"
        );
    }

    /// workspace-session spec, Task 6.3: a NEW tab honours the configured
    /// `[panel] sort_key`/`sort_direction` default — mirrors the
    /// `show_hidden` guard above. Fixture: three files whose Name/Asc order
    /// (`a-small.txt`, `b-large.txt`, `c-mid.txt`) differs from their
    /// Size/Desc order (`b-large.txt`, `c-mid.txt`, `a-small.txt`), so
    /// asserting the actual listing order — not just the `sort()` accessor
    /// — proves the configured key/direction actually won, and the
    /// pre-existing tab (built before the store was attached) must stay at
    /// the table's own Name/Asc default, proving this applies at creation
    /// time, not retroactively.
    #[test]
    fn new_tab_honours_the_configured_sort_default_and_direction() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/a-small.txt", 1)
            .file("/a/b-large.txt", 300)
            .file("/a/c-mid.txt", 50)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        let pre_existing_names = |ws: &Workspace| -> Vec<String> {
            ws.column(PaneSide::Left)
                .tab(0)
                .expect("tab 0")
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .rows
                .into_iter()
                .map(|row| row.name)
                .collect()
        };
        assert_eq!(
            pre_existing_names(&ws),
            vec!["a-small.txt", "b-large.txt", "c-mid.txt"],
            "the pre-existing tab must default to Name/Asc"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::SettingsStore::at(dir.path().join("settings.toml"));
        let settings = crate::Settings {
            panel: crate::PanelSettings {
                sort_key: quickthorn_api::SortKey::Size,
                sort_direction: quickthorn_api::SortDirection::Desc,
                ..Default::default()
            },
            ..Default::default()
        };
        store.save(&settings).expect("seed settings");
        ws.set_settings_store(store);

        ws.new_tab(PaneSide::Left).expect("new tab must succeed");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (SortKey::Size, SortDirection::Desc),
            "a newly created tab must adopt the configured sort default"
        );
        let new_tab_names: Vec<String> = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|row| row.name)
            .collect();
        assert_eq!(
            new_tab_names,
            vec!["b-large.txt", "c-mid.txt", "a-small.txt"],
            "the new tab's listing must actually reflect Size/Desc order"
        );

        assert_eq!(
            pre_existing_names(&ws),
            vec!["a-small.txt", "b-large.txt", "c-mid.txt"],
            "the pre-existing tab must not be retroactively re-sorted"
        );
    }

    /// The regression guard: closing the only tab in a column, through the
    /// workspace's own `close_active_tab` entry point, must be refused and
    /// the tab must remain.
    #[test]
    fn closing_the_last_tab_in_a_column_is_refused_and_the_tab_remains() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        let err = ws
            .close_active_tab()
            .expect_err("must refuse to empty the column");
        assert!(matches!(
            err,
            crate::error::CoreError::LastTabInColumn { side: "left" }
        ));
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
    }

    #[test]
    fn closing_a_non_active_tab_leaves_the_active_tab_in_place() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("new tab"); // tabs: [0]=/a, [1]=/a active
        ws.set_active_tab(PaneSide::Left, 1).expect("set active");

        ws.close_tab(PaneSide::Left, 0).expect("close tab 0");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
    }

    /// The tabstrip-✕ path: closing a tab by its opaque id, without
    /// activating it — or its pane — first.
    #[test]
    fn close_tab_by_id_closes_the_named_tab_in_whichever_column_holds_it() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Right).expect("new right tab");
        let right_background = ws.column(PaneSide::Right).tab(0).expect("tab 0").id();
        let left_only = ws.column(PaneSide::Left).active().id();

        // The workspace's active side is left; the named tab sits in the
        // right column and is not even active there.
        ws.close_tab_by_id(right_background)
            .expect("closing a background right tab by id must succeed");
        assert_eq!(ws.column(PaneSide::Right).tabs().len(), 1);
        assert_eq!(ws.active_side(), PaneSide::Left);

        let err = ws
            .close_tab_by_id(left_only)
            .expect_err("the left column's only tab must be refused");
        assert!(matches!(
            err,
            crate::error::CoreError::LastTabInColumn { side: "left" }
        ));

        let err = ws
            .close_tab_by_id(TabId::new(999))
            .expect_err("an id no tab carries must be refused");
        assert!(matches!(err, crate::error::CoreError::UnknownTab(999)));
    }

    #[test]
    fn close_other_tabs_keeps_only_the_active_tab_of_the_active_side() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("left tab 1");
        ws.new_tab(PaneSide::Left).expect("left tab 2"); // active: 2
        ws.new_tab(PaneSide::Right).expect("right tab 1");
        let kept = ws.column(PaneSide::Left).active().id();

        ws.close_other_tabs().expect("close others must succeed");

        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
        assert_eq!(ws.column(PaneSide::Left).active().id(), kept);
        assert_eq!(
            ws.column(PaneSide::Right).tabs().len(),
            2,
            "the inactive side's column must be untouched"
        );
    }

    fn active_path(ws: &Workspace, side: PaneSide) -> VPath {
        ws.column(side)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone()
    }

    /// UX-31: a locked tab refuses to close (typed), survives Close Other
    /// Tabs, and closes again once unlocked.
    #[test]
    fn locked_tab_refuses_close_and_survives_close_others() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let locked = ws.column(PaneSide::Left).active().id();
        ws.toggle_tab_lock(None).expect("lock the active tab");
        assert!(ws.column(PaneSide::Left).active().is_locked());
        ws.new_tab(PaneSide::Left).expect("tab 1");
        ws.new_tab(PaneSide::Left).expect("tab 2"); // active
        let kept = ws.column(PaneSide::Left).active().id();

        let err = ws
            .close_tab_by_id(locked)
            .expect_err("a locked tab refuses to close");
        assert!(matches!(
            err,
            crate::error::CoreError::TabLocked { side: "left" }
        ));
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 3);

        ws.close_other_tabs().expect("close others");
        let ids: Vec<_> = ws
            .column(PaneSide::Left)
            .tabs()
            .iter()
            .map(Tab::id)
            .collect();
        assert_eq!(
            ids,
            vec![locked, kept],
            "the locked tab survives Close Other Tabs"
        );
        assert_eq!(ws.column(PaneSide::Left).active().id(), kept);

        ws.toggle_tab_lock(Some(locked)).expect("unlock");
        ws.close_tab_by_id(locked).expect("an unlocked tab closes");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
    }

    /// UX-31: navigating a locked tab keeps it where it is and opens the
    /// destination in a new, active tab right beside it; a refresh does not.
    #[test]
    fn navigating_a_locked_tab_opens_the_destination_beside_it() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/x.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("second tab");
        ws.set_active_tab(PaneSide::Left, 0)
            .expect("back to the first");
        let locked = ws.column(PaneSide::Left).active().id();
        ws.toggle_tab_lock(Some(locked)).expect("lock");

        ws.navigate(PaneSide::Left, vp("/a/sub")).expect("navigate");
        let column = ws.column(PaneSide::Left);
        assert_eq!(column.tabs().len(), 3);
        assert_eq!(column.tabs()[0].id(), locked);
        assert_eq!(
            column.tabs()[0].file().expect("file").path(),
            &vp("/a"),
            "the locked tab keeps its folder"
        );
        assert_eq!(
            column.active_index(),
            1,
            "the destination opens right beside it"
        );
        assert!(!column.active().is_locked());
        assert_eq!(active_path(&ws, PaneSide::Left), vp("/a/sub"));

        // Refresh re-reads the locked tab in place.
        ws.set_active_tab(PaneSide::Left, 0)
            .expect("locked tab again");
        ws.refresh().expect("refresh");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 3);
        assert_eq!(active_path(&ws, PaneSide::Left), vp("/a"));

        // Parent from a locked tab: the landing belongs to the new tab.
        ws.navigate(PaneSide::Left, vp("/a/sub"))
            .expect("into sub (new tab)");
        let sub_tab = ws.column(PaneSide::Left).active_index();
        ws.toggle_tab_lock(None).expect("lock the sub tab");
        ws.parent().expect("parent");
        assert_eq!(ws.column(PaneSide::Left).active_index(), sub_tab + 1);
        assert_eq!(active_path(&ws, PaneSide::Left), vp("/a"));
        assert_eq!(
            ws.column(PaneSide::Left)
                .tab(sub_tab)
                .expect("locked sub tab")
                .file()
                .expect("file")
                .path(),
            &vp("/a/sub")
        );
    }

    /// UX-31: `tab.reopen_closed` reopens the most recently closed tab in
    /// its column at its folder, newest first, and is a no-op when empty.
    #[test]
    fn reopen_closed_tab_restores_newest_first_and_is_bounded() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/one")
            .dir("/a/two")
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.reopen_closed_tab()
            .expect("nothing closed yet is a no-op");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);

        for folder in ["/a/one", "/a/two"] {
            ws.new_tab(PaneSide::Left).expect("tab");
            ws.navigate(PaneSide::Left, vp(folder)).expect("navigate");
            ws.close_active_tab().expect("close");
        }
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);

        ws.reopen_closed_tab().expect("reopen newest");
        assert_eq!(active_path(&ws, PaneSide::Left), vp("/a/two"));
        ws.reopen_closed_tab().expect("reopen next");
        assert_eq!(active_path(&ws, PaneSide::Left), vp("/a/one"));
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 3);

        // Bounded: only the newest MAX_CLOSED_TABS survive.
        for _ in 0..MAX_CLOSED_TABS + 3 {
            ws.new_tab(PaneSide::Left).expect("tab");
            ws.close_active_tab().expect("close");
        }
        assert_eq!(ws.closed_tabs.len(), MAX_CLOSED_TABS);
    }

    /// UX-31: the reopened tab's cursor goes back onto the row it was on.
    #[test]
    fn reopen_closed_tab_restores_the_cursor_row() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/alpha.txt", 1)
            .file("/a/beta.txt", 1)
            .file("/a/gamma.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("tab");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .session(),
        );
        ws.cursor_to(1).expect("cursor on beta");
        ws.close_active_tab().expect("close");

        ws.reopen_closed_tab().expect("reopen");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .session(),
        );
        ws.apply_pending_session_rebinds();
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .cursor_view_index(),
            Some(1),
            "the cursor returns to beta.txt"
        );
    }

    #[test]
    fn set_active_tab_switches_and_out_of_range_is_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("new tab");
        ws.set_active_tab(PaneSide::Left, 0)
            .expect("switch to tab 0");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 0);

        let err = ws
            .set_active_tab(PaneSide::Left, 99)
            .expect_err("index 99 must be rejected");
        assert!(matches!(
            err,
            crate::error::CoreError::TabIndexOutOfRange {
                side: "left",
                index: 99,
                ..
            }
        ));
    }

    #[test]
    fn next_tab_advances_and_wraps_from_the_last_tab_to_the_first() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("tab 1"); // active: 1
        ws.new_tab(PaneSide::Left).expect("tab 2"); // active: 2
        ws.set_active_tab(PaneSide::Left, 0).expect("back to tab 0");

        ws.next_tab(PaneSide::Left).expect("next tab");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 1);
        ws.next_tab(PaneSide::Left).expect("next tab");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 2);
        ws.next_tab(PaneSide::Left).expect("next tab wraps");
        assert_eq!(
            ws.column(PaneSide::Left).active_index(),
            0,
            "next past the last tab must wrap to the first"
        );
    }

    #[test]
    fn prev_tab_retreats_and_wraps_from_the_first_tab_to_the_last() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("tab 1");
        ws.new_tab(PaneSide::Left).expect("tab 2");
        ws.set_active_tab(PaneSide::Left, 0).expect("back to tab 0");

        ws.prev_tab(PaneSide::Left).expect("prev tab wraps");
        assert_eq!(
            ws.column(PaneSide::Left).active_index(),
            2,
            "prev before the first tab must wrap to the last"
        );
        ws.prev_tab(PaneSide::Left).expect("prev tab");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 1);
    }

    #[test]
    fn next_and_prev_tab_on_a_single_tab_column_are_no_ops() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.next_tab(PaneSide::Left).expect("next on a single tab");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 0);
        ws.prev_tab(PaneSide::Left).expect("prev on a single tab");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 0);
    }

    /// Changing the left column's active tab via `next_tab` must not
    /// disturb the right column at all.
    #[test]
    fn next_tab_on_one_column_leaves_the_other_column_untouched() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Right).expect("right tab 1");
        ws.set_active_tab(PaneSide::Right, 0)
            .expect("back to right tab 0");

        ws.next_tab(PaneSide::Left).expect("next on the left");

        assert_eq!(ws.column(PaneSide::Right).active_index(), 0);
    }

    #[test]
    fn tab_activate_by_id_handles_same_and_inactive_panes_idempotently_and_atomically() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/first.txt", 1)
            .file("/a/second.txt", 2)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        // Give the original left tab state that differs from a fresh tab.
        ws.cursor_to(1).expect("place left cursor");
        ws.toggle_selection().expect("select left cursor");
        ws.new_tab(PaneSide::Left).expect("new left tab");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws.cursor_to(0).expect("place other left cursor");

        // Give both right tabs distinguishable cursor/selection state too.
        ws.new_tab(PaneSide::Right).expect("new right tab");
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws.set_active_side(PaneSide::Right);
        ws.cursor_to(1).expect("place right foreground cursor");
        ws.toggle_selection()
            .expect("select right foreground cursor");
        ws.set_active_tab(PaneSide::Right, 0)
            .expect("right background");
        ws.cursor_to(0).expect("place right background cursor");
        ws.set_active_side(PaneSide::Left);

        let tab_state = |ws: &Workspace| {
            [PaneSide::Left, PaneSide::Right].map(|side| {
                ws.column(side)
                    .tabs()
                    .iter()
                    .map(|tab| {
                        (
                            tab.id(),
                            tab.file().expect("file fixture").path().clone(),
                            tab.file().expect("file fixture").cursor(),
                            tab.file().expect("file fixture").selection().clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
        };

        // Same-pane background activation changes only that column's index.
        let left_target = ws.column(PaneSide::Left).tab(0).expect("left tab 0").id();
        let right_index_before = ws.column(PaneSide::Right).active_index();
        let state_before = tab_state(&ws);
        ws.activate_tab_by_id(left_target)
            .expect("same-pane activation must succeed");
        assert_eq!(ws.active_side(), PaneSide::Left);
        assert_eq!(ws.column(PaneSide::Left).active().id(), left_target);
        assert_eq!(
            ws.column(PaneSide::Right).active_index(),
            right_index_before
        );
        assert_eq!(tab_state(&ws), state_before);

        // An inactive-pane target activates both the named tab and its owner.
        let right_target = ws.column(PaneSide::Right).tab(1).expect("right tab 1").id();
        let left_index_before = ws.column(PaneSide::Left).active_index();
        let state_before = tab_state(&ws);
        ws.activate_tab_by_id(right_target)
            .expect("inactive-pane activation must succeed");
        assert_eq!(ws.active_side(), PaneSide::Right);
        assert_eq!(ws.column(PaneSide::Right).active().id(), right_target);
        assert_eq!(ws.column(PaneSide::Left).active_index(), left_index_before);
        assert_eq!(tab_state(&ws), state_before);

        // Activating the already-active id is a true observable no-op.
        let active_indices_before = [
            ws.column(PaneSide::Left).active_index(),
            ws.column(PaneSide::Right).active_index(),
        ];
        let state_before = tab_state(&ws);
        ws.activate_tab_by_id(right_target)
            .expect("idempotent activation must succeed");
        assert_eq!(ws.active_side(), PaneSide::Right);
        assert_eq!(
            [
                ws.column(PaneSide::Left).active_index(),
                ws.column(PaneSide::Right).active_index(),
            ],
            active_indices_before
        );
        assert_eq!(tab_state(&ws), state_before);

        // Derive an unused id from the fixture; rejection must mutate nothing.
        let unknown_raw = [PaneSide::Left, PaneSide::Right]
            .into_iter()
            .flat_map(|side| ws.column(side).tabs().iter().map(|tab| tab.id().get()))
            .max()
            .expect("workspace has tabs")
            + 1;
        let active_side_before = ws.active_side();
        let active_indices_before = [
            ws.column(PaneSide::Left).active_index(),
            ws.column(PaneSide::Right).active_index(),
        ];
        let state_before = tab_state(&ws);
        let err = ws
            .activate_tab_by_id(TabId::new(unknown_raw))
            .expect_err("unknown id must fail");
        assert!(matches!(err, crate::CoreError::UnknownTab(id) if id == unknown_raw));
        assert_eq!(ws.active_side(), active_side_before);
        assert_eq!(
            [
                ws.column(PaneSide::Left).active_index(),
                ws.column(PaneSide::Right).active_index(),
            ],
            active_indices_before
        );
        assert_eq!(tab_state(&ws), state_before);
    }
}
