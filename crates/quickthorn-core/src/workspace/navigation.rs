//! `impl Workspace`: navigation (Tasks 5.3 + 5.4), per-tab directory history
//! (Task 5.5), and the two plain-method commands (quick filter, sort) that
//! forward straight onto a tab's `ListingSession` (Task 5.10 — see
//! [`super::commands`]'s module docs for why `set_sort` has no registry
//! command id to attach to).

use quickthorn_api::{
    FavoriteViewPreset, SortDirection as ApiSortDirection, SortKey as ApiSortKey,
};
use quickthorn_vfs::{
    is_archive_extension, sniff_archive, MountedProvider, ProviderKind, VPath, VfsName, VfsProvider,
};

use crate::command::PaneSide;
use crate::dispatch::{to_core_sort_direction, to_core_sort_key};
use crate::error::{CoreError, Result};
use crate::listing::{SortDirection, SortKey};

use super::history::HistoryMode;
use super::tab::{PendingCursor, Tab};
use super::{side_label, Workspace};

/// Directory `nav.parent` opens from `path`, or `None` when that command
/// would not move.
///
/// The mount table answers, not a string compare on the path. The candidate
/// is `path` with one namespace segment dropped. It is a destination only
/// when [`MountedProvider::resolve`] finds a provider location a tab can
/// list. The namespace root has nothing to drop. A drive root (`/C` with
/// nothing mounted at `/`) or a connection root is the same silent no-op.
pub(crate) fn parent_target_of(mounts: &MountedProvider, path: &VPath) -> Option<VPath> {
    let segments = path.segments();
    if segments.is_empty() {
        return None;
    }
    let current_kind = mounts.provider_kind_at(path).ok();
    let target = VPath::from_segments(segments[..segments.len() - 1].to_vec());
    mounts.resolve(&target).ok()?;
    // A connection (`/remote/sftp/...`) or a Git revision (`/git-revision/<id>`)
    // sits at a made-up path. On Unix the local `/` covers that path too, so a
    // step up from its root would open a local folder that does not exist.
    if matches!(
        current_kind,
        Some(
            ProviderKind::Sftp
                | ProviderKind::Ftp
                | ProviderKind::WebDav
                | ProviderKind::GitRevision
        )
    ) && mounts.provider_kind_at(&target).ok() != current_kind
    {
        return None;
    }
    Some(target)
}

/// The directory `tab`'s cursor would navigate into, or `None` if there is
/// no cursor, its entry no longer resolves, or it isn't a directory.
///
/// Directory navigation only — archives are handled separately by
/// [`cursor_archive_path`] so plain non-allowlisted files stay a silent
/// no-op (same shape as parent-at-root).
///
/// Resolves through [`Tab::cursor_row_within_epoch`], not `session().entry()`
/// — a cursor id held across a watch `Rescan` names whatever entry now
/// occupies that slot, so reading it raw walks the user into a directory
/// they did not pick (ADR-0011 / finding F60). The guard lives on `Tab`
/// rather than on a `Workspace::active_*` helper precisely so it also covers
/// [`Workspace::open_in_other_pane`], which reads the **inactive** pane's
/// cursor.
fn cursor_target(tab: &Tab) -> Option<VPath> {
    let row = tab.file().ok()?.cursor_row_within_epoch()?;
    if !row.is_dir {
        return None;
    }
    let mut child = tab.file().ok()?.path().clone();
    child.push(VfsName::from(row.name.as_str()));
    Some(child)
}

/// Absolute `VPath` of an allowlisted archive under the cursor, or `None`
/// when there is no cursor / the row is a directory / the name is not on
/// the archive extension allowlist.
///
/// Epoch-guarded for the same reason as [`cursor_target`]: mounting an
/// archive the user never picked is the archive-shaped form of the same
/// aliasing bug.
fn cursor_archive_path(tab: &Tab) -> Option<VPath> {
    let row = tab.file().ok()?.cursor_row_within_epoch()?;
    if row.is_dir || !is_archive_extension(&row.name) {
        return None;
    }
    let mut child = tab.file().ok()?.path().clone();
    child.push(VfsName::from(row.name.as_str()));
    Some(child)
}

/// True when `path` resolves as an exact mount point (provider-relative `/`).
fn is_exact_mount_point(mounts: &MountedProvider, path: &VPath) -> bool {
    match mounts.resolve(path) {
        Ok((_, relative)) => relative.segments().is_empty(),
        Err(_) => false,
    }
}

/// Derive SMB identity only from an exact OS mount, using its longest root.
pub(super) fn smb_identity_at(
    target: &VPath,
    locations: &[crate::Location],
) -> Option<quickthorn_api::RemoteRouteIdentity> {
    locations
        .iter()
        .filter_map(|location| {
            let smb = location.smb_identity.as_ref()?;
            let root = VPath::from_os_path(&location.root).ok()?;
            if !target.segments().starts_with(root.segments()) {
                return None;
            }
            let relative_path = target.segments()[root.segments().len()..]
                .iter()
                .map(VfsName::display)
                .collect::<Vec<_>>()
                .join("/");
            Some((
                root.segments().len(),
                quickthorn_api::RemoteRouteIdentity::Smb {
                    host: smb.host.clone(),
                    share: smb.share.clone(),
                    relative_path,
                },
            ))
        })
        .max_by_key(|(length, _)| *length)
        .map(|(_, identity)| identity)
}

impl Workspace {
    /// Open an explicitly addressed archive in a pane, using the same
    /// provider and mount lifecycle as entering it from the cursor.
    pub fn open_archive(&mut self, side: PaneSide, path: VPath) -> Result<()> {
        self.mount_and_navigate_archive(side, self.column(side).active_index(), path)
    }

    /// Ensure any allowlisted archive containers along the ancestor chain of
    /// `path` are mounted on `self.mounts` (outermost to innermost).
    ///
    /// Returns the list of mount points newly added by this call so a caller
    /// can roll them back if a subsequent navigation/operation fails. Already
    /// mounted archives and ordinary directories are untouched.
    pub(super) fn ensure_archive_chain_mounted(&mut self, path: &VPath) -> Result<Vec<VPath>> {
        self.mount_archive_prefixes(path, false)
    }

    fn mount_archive_prefixes(&mut self, path: &VPath, include_target: bool) -> Result<Vec<VPath>> {
        if self
            .mounts
            .metadata(path)
            .is_ok_and(|metadata| !include_target || metadata.is_dir())
        {
            return Ok(Vec::new());
        }
        let segments = path.segments();
        let last = if include_target {
            segments.len()
        } else {
            segments.len().saturating_sub(1)
        };
        let mut newly_mounted = Vec::new();
        for prefix_len in 1..=last {
            let last_name = segments[prefix_len - 1].display();
            if !is_archive_extension(&last_name) {
                continue;
            }
            let prefix = VPath::from_segments(segments[..prefix_len].to_vec());
            if is_exact_mount_point(&self.mounts, &prefix) {
                continue;
            }
            let (parent, relative) = match self.mounts.resolve(&prefix) {
                Ok(resolved) => resolved,
                Err(err) => {
                    self.rollback_archive_mounts(&newly_mounted);
                    return Err(err.into());
                }
            };
            let meta = match parent.metadata(&relative) {
                Ok(meta) => meta,
                Err(err) => {
                    self.rollback_archive_mounts(&newly_mounted);
                    return Err(err.into());
                }
            };
            if meta.is_dir() {
                continue;
            }
            let kind = match sniff_archive(parent.as_ref(), &relative) {
                Ok(kind) => kind,
                Err(err) => {
                    self.rollback_archive_mounts(&newly_mounted);
                    return Err(err.into());
                }
            };
            let provider = match self.archive_provider(parent, relative, kind, &prefix) {
                Ok(provider) => provider,
                Err(err) => {
                    self.rollback_archive_mounts(&newly_mounted);
                    return Err(err);
                }
            };
            self.mounts
                .mount_temporary_archive(prefix.clone(), provider);
            newly_mounted.push(prefix);
        }
        Ok(newly_mounted)
    }

    /// Ensure archive chains for every path in `paths` are mounted on demand.
    pub(super) fn ensure_archive_chains_mounted(&mut self, paths: &[VPath]) -> Result<Vec<VPath>> {
        let mut mounted = Vec::new();
        for path in paths {
            match self.ensure_archive_chain_mounted(path) {
                Ok(added) => mounted.extend(added),
                Err(err) => {
                    self.rollback_archive_mounts(&mounted);
                    return Err(err);
                }
            }
        }
        Ok(mounted)
    }

    /// Unmount archive mounts previously added by [`Self::ensure_archive_chain_mounted`],
    /// innermost first.
    pub(super) fn rollback_archive_mounts(&mut self, mounts: &[VPath]) {
        for mount in mounts.iter().rev() {
            self.mounts.unmount_temporary_archive(mount);
        }
    }

    /// Sniff `archive_abs`, mount the matching archive provider at that
    /// path on the shared table, then navigate `(side, index)` into it.
    ///
    /// On sniff failure nothing is mounted. If navigate fails after a
    /// successful mount, the mount is removed so a bad enter does not leave
    /// a dangling prefix (parent-unmount unused cleanup is task 3.2).
    fn mount_and_navigate_archive(
        &mut self,
        side: PaneSide,
        index: usize,
        archive_abs: VPath,
    ) -> Result<()> {
        let already_mounted = self.is_archive_mounted(&archive_abs);
        let (parent, relative) = self.archive_file(&archive_abs)?;
        let kind = sniff_archive(parent.as_ref(), &relative)?;
        let provider = self.archive_provider(parent, relative, kind, &archive_abs)?;
        if already_mounted {
            return self.navigate_tab(side, index, archive_abs, HistoryMode::Push);
        }
        self.mounts
            .mount_temporary_archive(archive_abs.clone(), provider);
        match self.navigate_tab(side, index, archive_abs.clone(), HistoryMode::Push) {
            Ok(()) => Ok(()),
            Err(err) => {
                self.unmount_temporary_archive(&archive_abs);
                Err(err)
            }
        }
    }

    /// Capture endpoint intent from registered connection facts.
    pub(super) fn remote_identity_at(
        &self,
        target: &VPath,
    ) -> Option<quickthorn_api::RemoteRouteIdentity> {
        let mut locations: Vec<_> = self.remote_locations.values().collect();
        locations.sort_by_key(|location| std::cmp::Reverse(location.root.components().count()));
        for location in locations {
            let Ok(root) = VPath::from_os_path(&location.root) else {
                continue;
            };
            if !target.segments().starts_with(root.segments()) {
                continue;
            }
            let relative_path = target.segments()[root.segments().len()..]
                .iter()
                .map(VfsName::display)
                .collect::<Vec<_>>()
                .join("/");
            if let Some(mut identity) = self.remote_route_identities.get(&location.id).cloned() {
                match &mut identity {
                    quickthorn_api::RemoteRouteIdentity::Smb {
                        relative_path: relative,
                        ..
                    }
                    | quickthorn_api::RemoteRouteIdentity::Transfer {
                        relative_path: relative,
                        ..
                    }
                    | quickthorn_api::RemoteRouteIdentity::Sftp {
                        relative_path: relative,
                        ..
                    } => *relative = relative_path,
                }
                return Some(identity);
            }
        }
        smb_identity_at(target, &self.cached_drive_locations())
    }

    /// Navigate the tab at `(side, index)` to `target`, recording `mode`'s
    /// history bookkeeping.
    ///
    /// # Ordering (Task 5.3)
    /// `target` is resolved and a brand new session is opened FIRST; the tab
    /// is only touched once that has succeeded. Local targets also complete
    /// their metadata/directory check before this point, so a missing or
    /// non-directory Local target returns with path, session, cursor,
    /// selection, and history untouched. Network targets intentionally skip
    /// that synchronous check: navigation replaces the tab immediately and
    /// a provider list error makes the new session `Failed` in the
    /// background. See [`Tab::apply_navigation`]'s doc comment for the state
    /// reset after a successful replacement.
    pub(super) fn navigate_tab(
        &mut self,
        side: PaneSide,
        index: usize,
        target: VPath,
        mode: HistoryMode,
    ) -> Result<()> {
        let remote = self.remote_identity_at(&target);
        self.navigate_file_tab(side, index, target, mode, remote)
    }

    fn navigate_file_tab(
        &mut self,
        side: PaneSide,
        index: usize,
        target: VPath,
        mode: HistoryMode,
        remote: Option<quickthorn_api::RemoteRouteIdentity>,
    ) -> Result<()> {
        self.record_successful_folder_visits();
        self.poll_favorite_health();
        let tab = self
            .column(side)
            .tab(index)
            .ok_or_else(|| CoreError::TabIndexOutOfRange {
                side: side_label(side),
                index,
                count: self.column(side).tabs().len(),
            })?;
        let new_session = self.prepare_folder_navigation(tab, &target, mode)?;
        self.install_folder_session((side, index), target, new_session, mode, remote, None)
    }

    /// Resolve and open before publishing to a tab. Local metadata is checked
    /// here, while network listing failures belong to the new session.
    pub(super) fn prepare_folder_navigation(
        &self,
        tab: &Tab,
        target: &VPath,
        mode: HistoryMode,
    ) -> Result<crate::ListingSession> {
        let locations: Vec<_> = self
            .cached_locations_with_access()
            .into_iter()
            .map(|(location, _)| location)
            .collect();
        let previous = if matches!(mode, HistoryMode::Refresh) {
            Some(tab.file()?.session())
        } else {
            None
        };
        let known_dir_size = self.known_dir_size_for(target);
        let new_session = super::open_session_with_refresh_cache(
            &self.mounts,
            target,
            &self.clock,
            &locations,
            previous,
            known_dir_size,
        )?;
        // Apply configured panel defaults as for a new tab. On refresh, the
        // session already carries the active sort.
        if let Some(settings) = self.settings_store().and_then(|store| store.load().ok()) {
            if previous.is_none() {
                super::apply_configured_panel_defaults(&new_session, &settings);
            } else if settings.panel.show_hidden {
                new_session.set_show_hidden(true);
            }
        }

        Ok(new_session)
    }

    /// Publish a session whose provider work already ran outside the workspace.
    /// The preset, when present, has already been applied to the session.
    pub(super) fn install_folder_session(
        &mut self,
        (side, index): (PaneSide, usize),
        target: VPath,
        new_session: crate::ListingSession,
        mode: HistoryMode,
        remote: Option<quickthorn_api::RemoteRouteIdentity>,
        preset: Option<&FavoriteViewPreset>,
    ) -> Result<()> {
        self.record_successful_folder_visits();
        self.poll_favorite_health();
        let tab = self
            .column(side)
            .tab(index)
            .ok_or(CoreError::FolderTargetStale)?;
        let redirects = self.redirects_navigation(side, index, mode);
        // A normal refresh already carries the visible sort. A remote
        // arrival replacing a placeholder also uses Refresh to keep history.
        let uses_tab_sort = !redirects
            && (!matches!(mode, HistoryMode::Refresh) || tab.is_unavailable())
            && preset.and_then(|preset| preset.sort.as_ref()).is_none();
        if let Some((key, direction)) = tab
            .preferred_sort
            .filter(|&sort| uses_tab_sort && new_session.sort() != sort)
        {
            new_session.set_sort(key, direction);
        }
        let preserved_rev = self
            .git_revisions
            .tab_revision_for(&target)
            .map(|fallback| {
                tab.git_revision()
                    .filter(|existing| existing.mount_point == fallback.mount_point)
                    .cloned()
                    .unwrap_or(fallback)
            });
        if redirects {
            // UX-31: a locked tab keeps its folder; the destination opens in
            // a new tab beside it, already at the target.
            let id = self.next_tab_id();
            if self.has_usage_scan() {
                new_session.set_known_dir_size(self.known_dir_size_for(&target));
                self.register_tab_usage(id, &target, &new_session);
            }
            self.bus.spawn_pump(side, id, new_session.events());
            let has_parent = parent_target_of(&self.mounts, &target).is_some();
            let mut tab = Tab::new(id, target, new_session);
            tab.set_has_parent(has_parent);
            tab.set_remote_identity(remote);
            tab.set_git_revision(preserved_rev);
            let at = self.open_beside_locked(side, index, tab);
            self.last_compare_notice = None;
            self.sync_folder_tree_follow();
            self.sync_quick_view();
            let history = matches!(mode, HistoryMode::Back | HistoryMode::Forward);
            let origin = self.consume_visit_origin(history);
            self.note_folder_navigation_with_origin(side, at, origin);
            return Ok(());
        }
        let tab_id = tab.id();
        if !matches!(mode, HistoryMode::Refresh) {
            self.git_changes.markers.forget_tab(tab_id);
        }
        self.before_favorite_health_route_change(tab_id);
        self.unregister_tab_usage(tab_id);
        if self.has_usage_scan() {
            new_session.set_known_dir_size(self.known_dir_size_for(&target));
            self.register_tab_usage(tab_id, &target, &new_session);
        }

        self.bus.spawn_pump(side, tab_id, new_session.events());
        // `tab_id` was already validated above, and nothing between then and
        // here could have removed the tab (no other borrow of `self` was
        // live), so this lookup cannot fail.
        let has_parent = parent_target_of(&self.mounts, &target).is_some();
        let auto = self.enrichment.auto_view;
        let clock = self.find_time.clone();
        if let Some(tab) = self.column_mut(side).tab_mut(index) {
            tab.apply_navigation(target, new_session, mode);
            if preset.is_some_and(|p| p.sort.is_some()) {
                tab.exit_sections_for_sort();
            } else if matches!(
                tab.view.mode,
                quickthorn_api::PaneViewMode::Timeline | quickthorn_api::PaneViewMode::Grouped
            ) {
                tab.sync_sections(auto, &clock);
            }
            tab.set_remote_identity(remote);
            tab.set_git_revision(preserved_rev);
            tab.set_has_parent(has_parent);
        }
        self.last_compare_notice = None;
        // Drop (and so cancel — see `SizeJobHandle`) any `select.toggle_size`
        // job outstanding for this tab: its `EntryId` and target path belong
        // to the enumeration this navigation just superseded, so a computed
        // size may no longer even name a directory, let alone the same one.
        // Every navigation (enter/parent/root/refresh/swap/history/
        // open-in-other-pane) funnels through this one function, so this is
        // the single place that needs to know about size jobs at all.
        self.size_jobs.remove(&tab_id);
        // Same choke point: queued header reads and thumbnail decodes for the
        // old folder stop here, before the new folder's first window query.
        self.enrichment.forget_tab(tab_id);
        // Same reasoning, same choke point, for the one previous-copy
        // selection this tab remembers (`workspace::reconcile`): its
        // `EntryId`s and captured rows belong to the enumeration this
        // navigation just superseded, and `nav.refresh` funnels through here
        // too — a generic refresh is exactly one of the two things
        // `selection-model`'s restore requirement names as invalidating.
        self.previous_selections.remove(&tab_id);
        // Same again for the live-retry edge tracking behind
        // `settle_retrying_live_tab` (task 4.1 follow-up): a navigation may
        // leave the mount entirely, so any attempt id remembered for this
        // tab belongs to the enumeration this navigation just superseded.
        self.live_retry_notice.remove(&tab_id);
        // Same again for a cursor landing this tab was still owed: its captured
        // ids and its former ordered position both belong to the enumeration
        // this navigation just superseded.
        self.cancel_pending_cursor_continuity(tab_id);
        self.prune_unused_git_revisions();
        self.prune_unused_archive_mounts();
        // Navigation clears the tab cursor; refresh (or clear) the quick-view
        // overlay so a prior file preview cannot outlive the cwd change.
        self.sync_folder_tree_follow();
        self.sync_quick_view();
        self.mark_session_dirty();
        if !matches!(mode, HistoryMode::Refresh) {
            let history = matches!(mode, HistoryMode::Back | HistoryMode::Forward);
            let origin = self.consume_visit_origin(history);
            self.note_folder_navigation_with_origin(side, index, origin);
        } else {
            self.arm_project_watches();
        }
        Ok(())
    }

    /// Navigate using typed route intent. Catalogue navigation performs no filesystem I/O.
    pub fn navigate_route(
        &mut self,
        side: PaneSide,
        route: quickthorn_api::PaneRoute,
    ) -> Result<()> {
        let index = self.column(side).active_index();
        self.navigate_route_tab(side, index, route, HistoryMode::Push)
    }

    pub(super) fn navigate_route_tab(
        &mut self,
        side: PaneSide,
        index: usize,
        route: quickthorn_api::PaneRoute,
        mode: HistoryMode,
    ) -> Result<()> {
        self.poll_favorite_health();
        match route {
            quickthorn_api::PaneRoute::File { path, remote } => {
                let target = match &remote {
                    Some(identity) => super::session_persist::resolve_remote_route(
                        identity,
                        path.as_str(),
                        &self.mounts,
                        &self.remote_locations,
                        &self.cached_drive_locations(),
                    )
                    .ok_or_else(|| CoreError::InvalidArguments {
                        id: "route".into(),
                        message: "remote endpoint is not mounted".into(),
                    })?,
                    None => VPath::parse(path.as_str())?,
                };
                let remote = remote.or_else(|| self.remote_identity_at(&target));
                let mounted = if matches!(mode, HistoryMode::Back | HistoryMode::Forward) {
                    self.mount_archive_prefixes(&target, true)?
                } else {
                    Vec::new()
                };
                let result = self.navigate_file_tab(side, index, target, mode, remote);
                if result.is_err() {
                    self.rollback_archive_mounts(&mounted);
                }
                result
            }
            quickthorn_api::PaneRoute::Unavailable {
                path,
                remote,
                cause,
                ..
            } => {
                // No provider I/O (design decision 1): the wire path is
                // parsed but never opened, resolved or checked against a
                // mount — an Unavailable route is never a local path
                // substitution.
                let target = VPath::parse(path.as_str())?;
                let count = self.column(side).tabs().len();
                let tab_ref =
                    self.column(side)
                        .tab(index)
                        .ok_or(CoreError::TabIndexOutOfRange {
                            side: side_label(side),
                            index,
                            count,
                        })?;
                let id = tab_ref.id();
                let identity_matches = match (&remote, tab_ref.route()) {
                    (
                        Some(identity),
                        quickthorn_api::PaneRoute::File {
                            path: live_path,
                            remote: Some(live_identity),
                        },
                    ) => live_identity == *identity && live_path.as_str() == target.display(),
                    _ => false,
                };
                let (cursor_name, selected_names) = if identity_matches {
                    if let Ok(file) = tab_ref.file() {
                        let selected_ids: Vec<_> = file.selection().iter().copied().collect();
                        (
                            file.cursor_row_within_epoch().map(|row| row.name),
                            file.rows_within_epoch(&selected_ids)
                                .unwrap_or_default()
                                .into_iter()
                                .map(|row| row.name)
                                .collect(),
                        )
                    } else {
                        (None, Vec::new())
                    }
                } else {
                    (None, Vec::new())
                };
                self.before_favorite_health_route_change(id);
                self.unregister_tab_usage(id);
                let tab =
                    self.column_mut(side)
                        .tab_mut(index)
                        .ok_or(CoreError::TabIndexOutOfRange {
                            side: side_label(side),
                            index,
                            count,
                        })?;
                tab.apply_unavailable(target, remote, cause, mode, cursor_name, selected_names);
                self.git_changes.markers.forget_tab(id);
                self.sync_folder_tree_follow();
                self.size_jobs.remove(&id);
                self.previous_selections.remove(&id);
                self.cancel_pending_cursor_continuity(id);
                self.last_compare_notice = None;
                self.prune_unused_git_revisions();
                self.sync_quick_view();
                self.mark_session_dirty();
                Ok(())
            }
            quickthorn_api::PaneRoute::Trash { filter, cursor } => {
                let res = self.open_trash_tab(side, index, filter, cursor, mode);
                self.last_compare_notice = None;
                self.prune_unused_git_revisions();
                res
            }
            quickthorn_api::PaneRoute::GitRevision {
                repo_root,
                commit_oid,
                requested_ref,
                relative_path,
                ..
            } => self.navigate_git_revision_route(
                side,
                index,
                &repo_root,
                &commit_oid,
                &requested_ref,
                &relative_path,
                mode,
            ),
            route if self.redirects_navigation(side, index, mode) => {
                // UX-31: a locked tab's catalogue navigation opens beside it.
                let id = self.next_tab_id();
                let tab = Tab::catalogue(id, route)?;
                self.open_beside_locked(side, index, tab);
                self.last_compare_notice = None;
                self.sync_folder_tree_follow();
                self.sync_quick_view();
                Ok(())
            }
            route => {
                let count = self.column(side).tabs().len();
                let id = self.column(side).tab(index).map(Tab::id).ok_or(
                    CoreError::TabIndexOutOfRange {
                        side: side_label(side),
                        index,
                        count,
                    },
                )?;
                self.before_favorite_health_route_change(id);
                self.unregister_tab_usage(id);
                let tab =
                    self.column_mut(side)
                        .tab_mut(index)
                        .ok_or(CoreError::TabIndexOutOfRange {
                            side: side_label(side),
                            index,
                            count,
                        })?;
                let id = tab.id();
                tab.apply_catalogue(route, mode)?;
                self.git_changes.markers.forget_tab(id);
                self.sync_folder_tree_follow();
                self.size_jobs.remove(&id);
                self.previous_selections.remove(&id);
                self.cancel_pending_cursor_continuity(id);
                self.last_compare_notice = None;
                self.prune_unused_git_revisions();
                self.sync_quick_view();
                self.mark_session_dirty();
                Ok(())
            }
        }
    }

    /// Retain a catalogue row cursor independently from file selection state.
    pub fn set_catalogue_cursor(&mut self, side: PaneSide, cursor: Option<String>) -> Result<()> {
        self.column_mut(side)
            .active_mut()
            .set_catalogue_cursor(cursor)?;
        self.mark_session_dirty();
        Ok(())
    }

    /// Show the Network view in the invoking pane's active tab, like any
    /// other location (UX-17, NW12): no extra tab, and history Back returns
    /// to where the tab was. Already on the Network view: nothing changes.
    pub fn browse_network(&mut self, side: PaneSide) -> Result<()> {
        if matches!(
            self.column(side).active().route(),
            quickthorn_api::PaneRoute::Network { .. }
        ) {
            return Ok(());
        }
        let index = self.column(side).active_index();
        let route = quickthorn_api::PaneRoute::Network {
            view: quickthorn_api::NetworkRouteView::SavedConnected,
            filter: String::new(),
            cursor: None,
        };
        self.navigate_route_tab(side, index, route, HistoryMode::Push)
    }

    /// Navigate the active tab of `side` to `target` (a plain, registry-free
    /// entry point — e.g. for a future `Command::Navigate`, and for tests).
    pub fn navigate(&mut self, side: PaneSide, target: VPath) -> Result<()> {
        let index = self.column(side).active_index();
        self.navigate_tab(side, index, target, HistoryMode::Push)
    }

    /// `nav.enter`: navigate the active side's active tab into the
    /// directory under its cursor, or mount+enter an allowlisted archive.
    /// A no-op when there's no cursor, or the cursor is on a plain
    /// non-allowlisted file.
    ///
    /// **A cursor id superseded by a `Rescan` is also a silent no-op**, not a
    /// typed refusal — deliberately, and unlike the file commands, which
    /// raise `NothingChosen` for the same condition. Both resolvers return
    /// `None` (see [`cursor_target`]), which lands on the SAME
    /// no-cursor/wrong-kind path Enter has always taken silently; raising
    /// here instead would make Enter the one navigation command that errors
    /// on a cursor state every other one ignores. The cost is that Enter can
    /// appear to do nothing for one keystroke after a rescan, which is also
    /// what it does today when the cursor is on a plain file. Any cursor
    /// movement reconciles the tab and Enter works again.
    pub fn enter(&mut self) -> Result<()> {
        let side = self.active_side;
        let index = self.column(side).active_index();
        // Find-results mode: Enter acts on the hit under the find cursor. A
        // directory hit navigates into it; a file hit lands exactly like
        // `find.jump` (parent directory, cursor on the leaf). Both paths go
        // through `navigate_tab`, whose `apply_navigation` clears the
        // overlay — the pane is back in directory mode afterwards.
        let find_hit = self
            .active_fed_view()
            .map(|view| (view.cursor_hit_id(), view.cursor_hit()));
        if let Some((hit_id, hit)) = find_hit {
            match hit {
                // Fed pane with no hits (or a cursor past them): Enter is a
                // no-op, same as Enter with no cursor in directory mode.
                None => return Ok(()),
                Some(hit) if hit.is_dir => {
                    self.arm_adjacent_visit();
                    let result = self.navigate_tab(side, index, hit.path, HistoryMode::Push);
                    self.disarm_visit_origin();
                    result?;
                    // The active tab: a locked tab's navigation opened a new one.
                    self.queue_first_row_landing(side, self.column(side).active_index());
                    return Ok(());
                }
                Some(_) => return self.jump_to_find_hit(hit_id as u64),
            }
        }
        if let Some(target) = cursor_target(self.column(side).active()) {
            self.arm_adjacent_visit();
            let result = self.navigate_tab(side, index, target, HistoryMode::Push);
            self.disarm_visit_origin();
            result?;
            self.queue_first_row_landing(side, self.column(side).active_index());
            return Ok(());
        }
        if let Some(archive) = cursor_archive_path(self.column(side).active()) {
            self.mount_and_navigate_archive(side, index, archive)?;
            self.queue_first_row_landing(side, self.column(side).active_index());
        }
        Ok(())
    }

    /// Queue the `nav.enter` cursor landing on the tab just navigated: the
    /// first row of the freshly opened directory, applied once its listing
    /// settles (Total Commander starts an entered directory at the top). A
    /// no-op landing on an empty directory, and skipped entirely if the user
    /// moves the cursor before the listing completes.
    fn queue_first_row_landing(&mut self, side: PaneSide, index: usize) {
        if let Some(tab) = self.column_mut(side).tab_mut(index) {
            if let Ok(file) = tab.file_mut() {
                file.set_pending_cursor(PendingCursor::FirstRow);
            }
        }
    }

    /// Where [`Self::parent`] would navigate from `path`, or `None` when it
    /// would not move. The parent entry exists exactly when this is `Some`.
    pub fn parent_target(&self, path: &VPath) -> Option<VPath> {
        parent_target_of(&self.mounts, path)
    }

    /// `nav.parent`: navigate the active side's active tab to its parent
    /// directory. A no-op at the mount root (workspace-session spec:
    /// "parent at the mount root leaves the tab at root and raises no
    /// error").
    ///
    /// The normal navigation path releases temporary archives once no tab,
    /// viewer or job uses them. Explicit archive registrations stay mounted.
    /// Other exact mounts are removed on parent-out when no tab uses them.
    ///
    /// The destination is [`Self::parent_target`], so the command and the
    /// parent entry cannot disagree.
    pub fn parent(&mut self) -> Result<()> {
        let side = self.active_side;
        let index = self.column(side).active_index();
        let current = self.column(side).active().file()?.path().clone();
        let Some(target) = self.parent_target(&current) else {
            return Ok(());
        };
        let leaving_non_archive_mount =
            !self.is_archive_mounted(&current) && is_exact_mount_point(&self.mounts, &current);
        self.arm_adjacent_visit();
        let result = self.navigate_tab(side, index, target, HistoryMode::Push);
        self.disarm_visit_origin();
        result?;
        // Total Commander's return landing: the cursor goes back onto the
        // directory just exited. Queued by name — the fresh parent listing
        // is still enumerating, so the rebind resolves when it settles (and
        // yields an absent cursor if a filter hides the name). The active
        // tab: a locked tab's navigation opened a new one beside it.
        if let Some(leaf) = current.segments().last() {
            let name = leaf.display();
            let index = self.column(side).active_index();
            if let Some(tab) = self.column_mut(side).tab_mut(index) {
                tab.file_mut()?
                    .set_pending_cursor(PendingCursor::Name(name));
            }
        }
        if leaving_non_archive_mount
            && !current.segments().is_empty()
            && !self.any_tab_under_prefix(&current)
        {
            self.mounts.unmount(&current);
            if let Some(tree) = self.folder_tree.as_mut() {
                tree.remove_mount(&current);
            }
        }
        Ok(())
    }

    /// True when any tab's path is `prefix` or a longer path under it.
    pub(super) fn any_tab_under_prefix(&self, prefix: &VPath) -> bool {
        let prefix_segs = prefix.segments();
        for side in [PaneSide::Left, PaneSide::Right] {
            for tab in self.column(side).tabs() {
                let Ok(file) = tab.file() else {
                    continue;
                };
                let segs = file.path().segments();
                if prefix_segs.len() <= segs.len() && prefix_segs == &segs[..prefix_segs.len()] {
                    return true;
                }
            }
        }
        false
    }

    /// `nav.root`: navigate the active side's active tab to the topmost
    /// folder [`Self::parent`] can reach. That is the drive or share root on
    /// Windows, where no mount covers `/`. A no-op if already there.
    pub fn root(&mut self) -> Result<()> {
        let side = self.active_side;
        let index = self.column(side).active_index();
        let parent = self.parent_target(self.column(side).active().file()?.path());
        let Some(target) = std::iter::successors(parent, |path| self.parent_target(path)).last()
        else {
            return Ok(());
        };
        self.navigate_tab(side, index, target, HistoryMode::Push)
    }

    /// `nav.refresh`: re-open the active side's active tab at its current
    /// path, keeping sort and history. The fresh session gets a new
    /// `EntryId` space, so the cursor and selection reset.
    pub fn refresh(&mut self) -> Result<()> {
        let side = self.active_side;
        if self.column(side).active().is_trash() {
            let id = self.column(side).active().id();
            return self.refresh_trash_tab(side, id);
        }
        let index = self.column(side).active_index();
        let file = self.column(side).active().file()?;
        let (tab, target) = (file.id(), file.path().clone());
        let place = file.place();
        self.navigate_tab(side, index, target.clone(), HistoryMode::Refresh)?;
        // Total Commander's Ctrl+R keeps the cursor and the marks. The ids
        // belong to the replaced listing, so both are found again by name.
        if let Some(tab) = self.column_mut(side).tab_mut(index) {
            tab.file_mut()?.restore_place(place);
        }
        self.refresh_tab_vcs_ancestry(side, tab, &target);
        self.git_changes.markers.rescan_tabs([tab]);
        Ok(())
    }

    /// `panel.swap`: swap the two columns' active tabs' paths — left
    /// navigates to what right was showing and vice versa.
    pub fn swap_panes(&mut self) -> Result<()> {
        let left_path = self.left.active().file()?.path().clone();
        let right_path = self.right.active().file()?.path().clone();
        let left_rev = self.left.active().git_revision().cloned();
        let right_rev = self.right.active().git_revision().cloned();
        let left_index = self.left.active_index();
        let right_index = self.right.active_index();

        // Keep any Git revision mount held by left alive until right has also
        // attached to it, then prune once after both legs finish.
        self.git_revisions.set_prune_deferred(true);
        let outcome = (|| {
            self.navigate_tab(PaneSide::Left, left_index, right_path, HistoryMode::Push)?;
            if let Some(rev) = right_rev {
                if let Some(tab) = self.left.tab_mut(self.left.active_index()) {
                    tab.set_git_revision(Some(rev));
                }
            }
            self.navigate_tab(PaneSide::Right, right_index, left_path, HistoryMode::Push)?;
            if let Some(rev) = left_rev {
                if let Some(tab) = self.right.tab_mut(self.right.active_index()) {
                    tab.set_git_revision(Some(rev));
                }
            }
            Ok(())
        })();
        self.git_revisions.set_prune_deferred(false);
        self.prune_unused_git_revisions();
        outcome
    }

    /// `nav.open_in_other_pane`: open the directory (or allowlisted archive)
    /// under the SOURCE pane's cursor into `target_side` — the source is
    /// structurally `target_side.other()` (see [`PaneSide::other`]'s doc
    /// comment), not whatever the workspace's active side happens to be, so
    /// the command behaves the same regardless of which side is active. On an
    /// ordinary file it shows the source pane's own folder there, like Total
    /// Commander. A no-op without a cursor row and on the parent entry.
    pub fn open_in_other_pane(&mut self, target_side: PaneSide) -> Result<()> {
        let source_side = target_side.other();
        let source = self.column(source_side).active();
        let source_rev = source.git_revision().cloned();
        let index = self.column(target_side).active_index();
        if let Some(target) = cursor_target(source) {
            self.navigate_tab(target_side, index, target, HistoryMode::Push)?;
            if let Some(rev) = source_rev {
                let active_target = self.column(target_side).active_index();
                if let Some(tab) = self.column_mut(target_side).tab_mut(active_target) {
                    if tab
                        .git_revision()
                        .is_some_and(|r| r.mount_point == rev.mount_point)
                    {
                        tab.set_git_revision(Some(rev));
                    }
                }
            }
            self.queue_first_row_landing(target_side, index);
            return Ok(());
        }
        if let Some(archive) = cursor_archive_path(source) {
            self.mount_and_navigate_archive(target_side, index, archive)?;
            self.queue_first_row_landing(target_side, index);
            return Ok(());
        }
        if source
            .file()
            .is_ok_and(|file| file.cursor_row_within_epoch().is_some())
        {
            let route = source.route();
            self.navigate_route(target_side, route)?;
            self.queue_first_row_landing(target_side, self.column(target_side).active_index());
        }
        Ok(())
    }

    /// `nav.open_in_new_tab` (`Ctrl+Up`): open the directory or archive under
    /// the active pane's cursor in a new active tab of the same pane. In find
    /// results a file hit opens its folder. A no-op under the same conditions
    /// as [`Self::enter`]. Within a second of typing a filename, `Ctrl+Up`
    /// keeps its older meaning and goes to the previous match.
    ///
    /// # Errors
    /// Whatever opening the target refuses with; no tab is left behind.
    pub fn open_in_new_tab(&mut self) -> Result<()> {
        let side = self.active_side;
        let searching = self
            .active_tab()
            .file()
            .is_ok_and(|file| file.quick_search.in_use(self.clock.now()));
        if searching {
            return self.quick_search(quickthorn_api::QuickSearchArgs {
                action: quickthorn_api::QuickSearchAction::Previous,
                text: None,
                pane: None,
                tab: None,
                source_id: None,
            });
        }
        let hit = self.active_fed_view().map(|view| view.cursor_hit());
        let source = self.column(side).active();
        let (folder, archive) = match hit {
            Some(None) => return Ok(()),
            Some(Some(hit)) if hit.is_dir => (Some(hit.path), None),
            Some(Some(hit)) => (self.parent_target(&hit.path), None),
            None => (cursor_target(source), cursor_archive_path(source)),
        };
        if folder.is_none() && archive.is_none() {
            return Ok(());
        }
        self.new_tab(side)?;
        let index = self.column(side).active_index();
        let opened = match (folder, archive) {
            (Some(folder), _) => self.navigate_tab(side, index, folder, HistoryMode::Push),
            (None, Some(archive)) => self.mount_and_navigate_archive(side, index, archive),
            (None, None) => Ok(()),
        };
        if let Err(error) = opened {
            self.discard_failed_tab(side, index)?;
            return Err(error);
        }
        self.queue_first_row_landing(side, index);
        Ok(())
    }

    /// `nav.match_other_pane` (`Ctrl+Equal`): open the active pane's current
    /// typed route in the inactive pane's active tab without switching pane
    /// focus. When the active pane is showing a non-directory overlay (such as
    /// find results), [`Tab::route`] returns the active tab's underlying folder
    /// route.
    pub fn match_other_pane(&mut self) -> Result<()> {
        let route = self.active_tab().route();
        let is_file = matches!(
            route,
            quickthorn_api::PaneRoute::File { .. } | quickthorn_api::PaneRoute::GitRevision { .. }
        );
        let target_side = self.active_side.other();
        self.navigate_route(target_side, route)?;
        if is_file {
            let target_index = self.column(target_side).active_index();
            self.queue_first_row_landing(target_side, target_index);
        }
        Ok(())
    }

    /// `nav.history_back`: navigate the active tab to the previous entry on
    /// its back stack. A no-op if the back stack is empty.
    pub fn history_back(&mut self) -> Result<()> {
        self.history_back_on(self.active_side)
    }

    pub(super) fn history_back_on(&mut self, side: PaneSide) -> Result<()> {
        let index = self.column(side).active_index();
        let Some(target) = self.column(side).active().peek_history_back().cloned() else {
            return Ok(());
        };
        self.navigate_route_tab(side, index, target, HistoryMode::Back)
    }

    /// `nav.history_forward`: the mirror of [`Self::history_back`].
    pub fn history_forward(&mut self) -> Result<()> {
        let side = self.active_side;
        let index = self.column(side).active_index();
        let Some(target) = self.column(side).active().peek_history_forward().cloned() else {
            return Ok(());
        };
        self.navigate_route_tab(side, index, target, HistoryMode::Forward)
    }

    /// `nav.quick_filter`: set the active tab's filter pattern. Does not
    /// replace the session — [`crate::ListingSession::set_filter`] mutates
    /// the live view in place, same as any other `ListingSession` setter.
    ///
    /// A no-op in find-results mode: the pane shows find hits, not the
    /// listing, and the underlying session's filter must survive untouched
    /// for when the overlay exits.
    pub fn quick_filter(&mut self, pattern: &str) -> Result<()> {
        if let Some(session) = self.column(self.active_side).active().trash_session() {
            session.set_filter(pattern.to_owned());
            return Ok(());
        }
        if self
            .column_mut(self.active_side)
            .active_mut()
            .set_catalogue_filter(pattern)
        {
            self.mark_session_dirty();
            return Ok(());
        }
        if self.active_tab_in_find_mode() {
            return Ok(());
        }
        self.clear_keyboard_range_session();
        self.column(self.active_side)
            .active()
            .file()?
            .session()
            .set_filter(pattern);
        // A filter change is the user changing what they are looking at —
        // see `Tab::context_revision`.
        let side = self.active_side;
        self.column_mut(side)
            .active_mut()
            .file_mut()?
            .touch_context();
        let file = self.column_mut(side).active_mut().file_mut()?;
        if file.cursor_view_index().is_none() || (!pattern.is_empty() && file.on_parent()) {
            let (id, epoch) = file.session().resolve_id_at(0);
            file.adopt_epoch_of(epoch);
            if let Some(id) = id {
                file.set_cursor(Some(id));
            }
        }
        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(())
    }

    /// Set the active tab's sort key/direction directly (engine types, no
    /// toggle policy). The mechanical primitive [`Self::apply_sort`] builds
    /// on for `view.sort`. In find-results mode it sorts the fed results
    /// instead and leaves the folder underneath alone (UX-10).
    pub fn set_sort(&mut self, key: SortKey, direction: SortDirection) -> Result<()> {
        if self.active_tab_in_find_mode() {
            // UX-10: fed results sort in their own order; the folder's sort
            // underneath stays as it was.
            self.sort_fed_view(key, direction);
            return Ok(());
        }
        let sectioned = matches!(
            self.pane_layout(self.active_tab()),
            quickthorn_api::PaneViewMode::Timeline | quickthorn_api::PaneViewMode::Grouped
        );
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        let file = tab.file_mut()?;
        file.session().set_sort(key, direction);
        // A re-sort moves every row the user was looking at — see
        // `Tab::context_revision`.
        file.touch_context();
        tab.preferred_sort = Some((key, direction));
        if sectioned {
            tab.exit_sections_for_sort();
            self.enrichment.notify(self.active_tab().id());
        }
        Ok(())
    }

    /// `Command::CancelListing`: stop the active tab's in-flight
    /// enumeration by calling through to
    /// [`crate::session::ListingSession::cancel_enumeration`].
    ///
    /// Unlike [`Self::quick_filter`]/[`Self::set_sort`], this is NOT a
    /// no-op in find-results mode: find hits are a view drawn OVER the
    /// tab's own listing, and that listing's enumeration keeps running
    /// underneath the overlay regardless of which mode is currently
    /// displayed, so a cancel must still be able to reach it.
    ///
    /// A no-op — never an error — once the enumeration has already finished
    /// (complete, failed, or already cancelled); see
    /// [`crate::session::ListingSession::cancel_enumeration`]'s own
    /// terminal-phase guard.
    pub fn cancel_active_enumeration(&mut self) -> Result<()> {
        self.column(self.active_side)
            .active()
            .file()?
            .session()
            .cancel_enumeration();
        Ok(())
    }

    /// `view.sort`: apply `key`/`direction` (quickthorn-api's wire types, mapped
    /// onto the engine's own via [`to_core_sort_key`]/
    /// [`to_core_sort_direction`] — the same mapping
    /// [`crate::dispatch::handle_command`] uses) to the active tab.
    ///
    /// `direction` absent is Total Commander's "click the same column
    /// header again to reverse it": if `key` already matches the active
    /// tab's current sort key, its current direction flips; otherwise the
    /// new key starts ascending. An explicit `direction` is always
    /// absolute — never toggled — which is also what makes a chord like
    /// `Ctrl+F6 -> {key: size, direction: desc}` deterministic no matter
    /// what the tab was previously sorted by.
    pub fn apply_sort(
        &mut self,
        key: ApiSortKey,
        direction: Option<ApiSortDirection>,
    ) -> Result<()> {
        let core_key = to_core_sort_key(key);
        let core_direction = match direction {
            Some(direction) => to_core_sort_direction(direction),
            None => {
                let current = if self.active_tab_in_find_mode() {
                    self.active_fed_sort()
                } else {
                    Some(
                        self.column(self.active_side)
                            .active()
                            .file()?
                            .session()
                            .display_order(),
                    )
                };
                if let Some((_, current_direction)) =
                    current.filter(|(current_key, _)| *current_key == core_key)
                {
                    match current_direction {
                        SortDirection::Asc => SortDirection::Desc,
                        SortDirection::Desc => SortDirection::Asc,
                    }
                } else {
                    SortDirection::Asc
                }
            }
        };
        self.clear_keyboard_range_session();
        self.set_sort(core_key, core_direction)?;
        Ok(())
    }

    /// `panel.toggle_hidden`: flip the active tab's hidden-entry visibility
    /// predicate (`ListingSession::set_show_hidden`, Task 5.1) — a view
    /// change, so `generation` bumps and a `ListingUpdated` is emitted, the
    /// same as `quick_filter`/`set_sort` above.
    ///
    /// Cursor (spec: "preserve the cursor's entry when that entry is still
    /// visible" — Trap C in this unit's brief): the stable-`EntryId` cursor
    /// needs no action to survive on its own — [`super::tab::Tab::
    /// cursor_view_index`]/[`crate::ListingSession::position_of`] simply
    /// recompute against whatever view exists after the toggle, same as
    /// after any re-sort. What the spec leaves open is the entry the toggle
    /// itself just hid: rather than leave the cursor pointing at an id no
    /// longer in the view (legal for a filter narrowing —
    /// `Tab::set_cursor`'s "reported absent" contract — but not the choice
    /// made here), this clears it outright, deterministically, the same
    /// "no stale survivor" discipline a `Rescan` already applies via
    /// [`super::tab::Tab::sync_enumeration_epoch`]. A toggle is a
    /// deliberate, user-initiated view-shape change, not incidental
    /// narrowing mid-typing, so a harder reset reads as the more honest
    /// default.
    ///
    /// **Selection is deliberately NOT cleared the same way**, so the two
    /// halves of one operation follow two different precedents on purpose:
    /// entries hidden by a toggle stay selected, exactly as entries narrowed
    /// away by a filter do (`super::selection`), because a selection is a
    /// set the user built up deliberately and a toggle is a temporary change
    /// of what is on screen — losing it silently would be unrecoverable,
    /// while a cleared cursor costs one keystroke. The cursor is the
    /// singular "where am I" pointer, which has no meaning aimed at
    /// something the pane does not list. Do not "fix" one to match the
    /// other.
    ///
    /// Clearing the cursor goes through the same two side effects
    /// [`Workspace::land_cursor_at`](super::cursor) applies after every
    /// landing — [`Self::sync_quick_view`] (a quick-view overlay must not
    /// keep previewing an entry the pane stopped listing) and
    /// [`Self::mark_session_dirty`] (the cursor is persisted, so a cleared
    /// one has to reach the store). A direct `Tab::set_cursor` bypasses that
    /// choke point; `super::find` carries the same note at its own.
    pub fn toggle_hidden(&mut self) -> Result<()> {
        self.clear_keyboard_range_session();
        let cursor_cleared = {
            let tab = self.active_tab_mut();
            let next = !tab.file()?.session().show_hidden();
            tab.file()?.session().set_show_hidden(next);
            match tab.file()?.cursor() {
                Some(id) if tab.file()?.session().position_of(id).is_none() => {
                    tab.file_mut()?.set_cursor(None);
                    true
                }
                _ => false,
            }
        };
        if cursor_cleared {
            self.sync_quick_view();
            self.mark_session_dirty();
        }
        self.sync_folder_tree_follow();
        Ok(())
    }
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

    fn mounts(vfs: FakeVfs) -> quickthorn_vfs::MountTable {
        let mut table = quickthorn_vfs::MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
        table
    }

    fn wait_complete(session: &crate::session::ListingSession) {
        // Only a ceiling: unlocking an encrypted 7z takes seconds in a debug
        // build, and longer on a busy computer.
        let deadline = Instant::now() + Duration::from_secs(30);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "enumeration never completed");
    }

    fn wait_tab_complete(ws: &Workspace, side: PaneSide) {
        wait_complete(
            ws.column(side)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
    }

    fn workspace(vfs: FakeVfs, left: &str, right: &str) -> Workspace {
        let ws = Workspace::new(mounts(vfs), vp(left), vp(right)).expect("workspace must open");
        wait_tab_complete(&ws, PaneSide::Left);
        wait_tab_complete(&ws, PaneSide::Right);
        ws
    }

    fn cached_refresh_fixture() -> (Workspace, Arc<FakeVfs>) {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .dir("/a/old-folder")
                .file("/a/file.txt", 1)
                .dir("/b")
                .build(),
        );
        let mut mounts = quickthorn_vfs::MountTable::new();
        mounts.mount(vp("/"), vfs.clone());
        let ws = Workspace::new(mounts, vp("/a"), vp("/b")).expect("workspace");
        wait_tab_complete(&ws, PaneSide::Left);
        wait_tab_complete(&ws, PaneSide::Right);
        (ws, vfs)
    }

    #[test]
    fn refresh_failure_retains_cached_rows_and_reports_the_error() {
        use quickthorn_testkit::{FaultRule, OpKind};
        let (mut ws, vfs) = cached_refresh_fixture();
        vfs.schedule(
            FaultRule::fail(
                OpKind::List,
                quickthorn_vfs::VfsError::Other {
                    message: "refresh failed".into(),
                },
            )
            .on_path(&vp("/a")),
        );
        ws.refresh().expect("asynchronous refresh");
        wait_tab_complete(&ws, PaneSide::Left);
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session();
        assert_eq!(
            session.enumeration_phase(),
            crate::listing_deadline::EnumerationPhase::Failed
        );
        assert!(session.first_error().is_some());
        assert_eq!(session.query_window(0, 10).rows[0].name, "old-folder");
    }

    #[test]
    fn refresh_cancel_and_retry_keep_cache_and_use_new_source_authority() {
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::VfsProvider;
        let (mut ws, vfs) = cached_refresh_fixture();
        let (rule, gate) = FaultRule::hang(OpKind::List);
        vfs.schedule(rule.on_path(&vp("/a")));
        ws.refresh().expect("refresh");
        assert!(gate.wait_until_entered(Duration::from_secs(5)));
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session();
        let cancelled_source = session.source_id();
        session.cancel_enumeration();
        let cancelled = session.query_window(0, 10);
        assert_eq!(
            session.enumeration_phase(),
            crate::listing_deadline::EnumerationPhase::Cancelled
        );
        assert_eq!(cancelled.rows[0].name, "old-folder");
        vfs.mkdir(&vp("/a/new-folder")).expect("new folder");
        ws.refresh()
            .expect("retry while the old provider is still blocked");
        assert!(gate.wait_until_waiting(2, Duration::from_secs(5)));
        let retry = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session()
            .query_window(0, 10);
        assert_ne!(retry.source_id, cancelled_source);
        assert_eq!(retry.rows[0].name, "old-folder");
        gate.release();
        wait_tab_complete(&ws, PaneSide::Left);
        let done = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session()
            .query_window(0, 10);
        assert_ne!(done.source_id, cancelled_source);
        assert_eq!(
            done.rows.iter().filter(|r| r.name == "new-folder").count(),
            1
        );
        assert_eq!(done.rows.len(), 3);
    }

    #[test]
    fn refresh_does_not_inherit_rows_from_a_remounted_provider() {
        use quickthorn_testkit::{FaultRule, OpKind};
        let (mut ws, _old) = cached_refresh_fixture();
        ws.set_sort(SortKey::Mtime, SortDirection::Desc)
            .expect("date sort");
        let new = Arc::new(FakeVfs::builder().dir("/a").dir("/a/new-provider").build());
        let (rule, gate) = FaultRule::hang(OpKind::List);
        new.schedule(rule.on_path(&vp("/a")));
        ws.mounts.mount(vp("/"), new);
        ws.refresh().expect("remounted refresh");
        assert!(gate.wait_until_entered(Duration::from_secs(5)));
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session();
        let pending = session.query_window(0, 10);
        let pending_sort = session.sort();
        gate.release();
        assert_eq!(pending_sort, (SortKey::Mtime, SortDirection::Desc));
        assert!(
            pending.rows.is_empty(),
            "a new provider cannot inherit old rows"
        );
        wait_tab_complete(&ws, PaneSide::Left);
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .session()
                .query_window(0, 10)
                .rows[0]
                .name,
            "new-provider"
        );
    }

    #[test]
    fn refresh_keeps_cached_folders_visible_until_replacement_is_complete() {
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::VfsProvider;
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .dir("/a/old-folder")
                .file("/a/file.txt", 1)
                .dir("/b")
                .build(),
        );
        let mut table = quickthorn_vfs::MountTable::new();
        table.mount(vp("/"), vfs.clone());
        let mut ws = Workspace::new(table, vp("/a"), vp("/b")).expect("workspace");
        wait_tab_complete(&ws, PaneSide::Left);
        wait_tab_complete(&ws, PaneSide::Right);
        ws.set_sort(SortKey::Mtime, SortDirection::Desc)
            .expect("date sort");
        let old_source = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session()
            .source_id();
        let (rule, gate) = FaultRule::hang(OpKind::List);
        vfs.schedule(rule.on_path(&vp("/a")));
        ws.refresh().expect("refresh");
        assert!(gate.wait_until_entered(Duration::from_secs(5)));
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session();
        let pending = session.query_window(0, 10);
        let pending_sort = session.sort();
        vfs.delete(&vp("/a/old-folder"), quickthorn_vfs::DeleteMode::Single)
            .expect("remove old folder");
        vfs.mkdir(&vp("/a/new-folder")).expect("create new folder");
        gate.release();
        assert_eq!(pending_sort, (SortKey::Mtime, SortDirection::Desc));
        assert!(
            pending.rows.iter().any(|row| row.name == "old-folder"),
            "L1: refresh must keep the known folder while the fresh read is blocked: {:?}",
            pending.rows
        );
        assert!(!pending.complete);
        assert_ne!(
            pending.source_id, old_source,
            "refresh still invalidates old rendered actions"
        );
        wait_tab_complete(&ws, PaneSide::Left);
        let done = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session()
            .query_window(0, 10);
        assert_eq!(
            done.rows
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            vec!["new-folder", "file.txt"]
        );
    }

    /// workspace-session spec scenario: a tab at `/a` navigating to `/a/sub`
    /// reports `/a/sub` and its window reflects that directory.
    #[test]
    fn navigate_replaces_the_session_and_reports_the_new_path() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/only.txt", 1)
            .dir("/b")
            .build();
        let mut ws = workspace(vfs, "/a", "/b");

        ws.navigate(PaneSide::Left, vp("/a/sub"))
            .expect("navigate must succeed");
        wait_tab_complete(&ws, PaneSide::Left);

        let tab = ws.column(PaneSide::Left).active();
        assert_eq!(tab.file().expect("file fixture").path(), &vp("/a/sub"));
        let names: Vec<String> = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["only.txt".to_owned()]);
    }

    /// Regression: a configured `[panel]` sort reached only tab creation —
    /// navigating swapped in a fresh session at the engine's Name/Asc
    /// default, so entering a folder silently dropped `sort_key = "size"`.
    #[test]
    fn navigation_uses_configured_sort_until_user_chooses_a_sort() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/a-small.txt", 1)
            .file("/a/sub/b-large.txt", 300)
            .file("/a/sub/c-mid.txt", 50)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::SettingsStore::at(dir.path().join("settings.toml"));
        let settings = crate::Settings {
            panel: crate::PanelSettings {
                sort_key: ApiSortKey::Size,
                sort_direction: ApiSortDirection::Desc,
                ..Default::default()
            },
            ..Default::default()
        };
        store.save(&settings).expect("seed settings");
        ws.set_settings_store(store);

        ws.navigate(PaneSide::Left, vp("/a/sub"))
            .expect("navigate must succeed");
        wait_tab_complete(&ws, PaneSide::Left);

        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session();
        assert_eq!(session.sort(), (SortKey::Size, SortDirection::Desc));
        let names: Vec<String> = session
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["b-large.txt", "c-mid.txt", "a-small.txt"]);

        ws.set_sort(SortKey::Size, SortDirection::Asc)
            .expect("change live sort");
        ws.refresh().expect("refresh with live sort");
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session();
        assert_eq!(session.sort(), (SortKey::Size, SortDirection::Asc));

        ws.parent().expect("navigate to the parent");
        let session = ws.active_tab().file().expect("file fixture").session();
        assert_eq!(session.sort(), (SortKey::Size, SortDirection::Asc));
    }

    /// Task 4.3: the headline claim of this whole change — network shares
    /// get seconds where local paths get milliseconds — proven end-to-end
    /// through the real navigation path (`nav.enter` / `Workspace::navigate`
    /// funnels through `navigate_tab`, the "every navigation" funnel named
    /// in this module's doc comment). A clock driven past the local stall
    /// threshold but short of the network one must stall a plain
    /// local-path tab while leaving a tab navigated onto a cached `Network`
    /// Location path un-stalled. This is a single assertion, not two
    /// separate claims: if the workspace failed to thread its cached
    /// `Location` registry into classification (e.g. passed `&[]`), the
    /// network-path tab would wrongly apply the local threshold and stall
    /// right alongside the local one.
    #[test]
    fn navigating_onto_a_cached_network_location_path_applies_the_network_stall_threshold() {
        use crate::clock::test_support::LocalTestClock;
        use crate::clock::Clock;
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::MountTable;
        use std::path::PathBuf;

        // The injected clock never advances during a `wait_for` spin — only
        // real wall time does — so the negative assertion below (the
        // Network-Location tab must NOT reach `Stalled`) always burns the
        // full timeout with no chance of a false pass from waiting longer:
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

        // Three INDEPENDENT `FakeVfs` instances, each mounted directly at
        // its own path, not shared: `FakeVfs::check` holds its
        // fault-schedule mutex across `HangGate::await_release` (see
        // `FaultRule::hang`'s doc comment), so a permanently-hung call on a
        // shared instance would block every other call into it too.
        let init_vfs = FakeVfs::builder()
            .dir("/init-left")
            .dir("/init-right")
            .build();

        let net_vfs = FakeVfs::builder().build();
        let (net_rule, net_gate) = FaultRule::hang(OpKind::List);
        net_vfs.schedule(net_rule.on_path(&VPath::root()));

        let local_vfs = FakeVfs::builder().build();
        let (local_rule, local_gate) = FaultRule::hang(OpKind::List);
        local_vfs.schedule(local_rule.on_path(&VPath::root()));

        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(init_vfs));
        table.mount(vp("/mnt/nas"), Arc::new(net_vfs));
        table.mount(vp("/local"), Arc::new(local_vfs));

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
            vp("/init-left"),
            vp("/init-right"),
            Arc::new(clock.clone()) as Arc<dyn Clock>,
            drives,
        )
        .expect("workspace must open");
        wait_tab_complete(&ws, PaneSide::Left);
        wait_tab_complete(&ws, PaneSide::Right);

        // Warm the drive cache so `cached_drive_locations` sees the Network
        // entry (classification only ever reads this cache, never probes).
        ws.list_locations(false);

        ws.navigate(PaneSide::Left, vp("/mnt/nas"))
            .expect("navigate to the Network Location path must succeed");
        ws.navigate(PaneSide::Right, vp("/local"))
            .expect("navigate to the plain local path must succeed");

        assert!(
            net_gate.wait_until_entered(ENTER_TIMEOUT),
            "the Network Location path session must enter list()"
        );
        assert!(
            local_gate.wait_until_entered(ENTER_TIMEOUT),
            "the plain local-path session must enter list()"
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
            "sanity: the plain local-path tab must stall at the local threshold"
        );
        assert!(
            !wait_for(
                || ws
                    .column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .enumeration_phase()
                    == crate::EnumerationPhase::Stalled,
                POLL_TIMEOUT,
            ),
            "the Network Location path tab must not stall at the local threshold"
        );

        net_gate.release();
        local_gate.release();
    }

    /// Local navigation keeps its fail-before-replace contract for both a
    /// missing target and a file target. Every piece of tab state survives:
    /// path, listing, cursor, selection, and both history stacks.
    #[test]
    fn failed_local_navigation_leaves_all_tab_state_unchanged() {
        let vfs = FakeVfs::builder()
            .dir("/prior")
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/selected.txt", 2)
            .file("/not-a-directory", 3)
            .build();
        let mut ws = workspace(vfs, "/prior", "/a");
        ws.navigate(PaneSide::Left, vp("/a"))
            .expect("seed one back-history entry");
        wait_tab_complete(&ws, PaneSide::Left);

        let keep_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .view_ids()
            .into_iter()
            .find(|id| {
                ws.column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(*id)
                    .is_some_and(|row| row.name == "keep.txt")
            })
            .expect("keep.txt id");
        let selected_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .view_ids()
            .into_iter()
            .find(|id| {
                ws.column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(*id)
                    .is_some_and(|row| row.name == "selected.txt")
            })
            .expect("selected.txt id");
        {
            let tab = ws.column_mut(PaneSide::Left).active_mut();
            tab.file_mut()
                .expect("file fixture")
                .set_cursor(Some(keep_id));
            tab.file_mut()
                .expect("file fixture")
                .selection_mut()
                .insert(selected_id);
        }

        let before = {
            let tab = ws.column(PaneSide::Left).active();
            (
                tab.file().expect("file fixture").path().clone(),
                tab.file().expect("file fixture").query_window(0, 10),
                tab.file().expect("file fixture").cursor(),
                tab.file().expect("file fixture").selection().clone(),
                tab.history().clone(),
            )
        };

        for (target, expected) in [
            (
                "/does-not-exist",
                quickthorn_vfs::VfsError::NotFound {
                    path: "/does-not-exist".to_owned(),
                },
            ),
            (
                "/not-a-directory",
                quickthorn_vfs::VfsError::NotADirectory {
                    path: "/not-a-directory".to_owned(),
                },
            ),
        ] {
            let err = ws
                .navigate(PaneSide::Left, vp(target))
                .expect_err("invalid local target must fail before replacing the tab");
            assert_eq!(err, CoreError::Vfs(expected));

            let tab = ws.column(PaneSide::Left).active();
            assert_eq!(
                tab.file().expect("file fixture").path(),
                &before.0,
                "path changed after {target}"
            );
            assert_eq!(
                tab.file().expect("file fixture").query_window(0, 10),
                before.1,
                "listing changed after {target}"
            );
            assert_eq!(
                tab.file().expect("file fixture").cursor(),
                before.2,
                "cursor changed after {target}"
            );
            assert_eq!(
                tab.file().expect("file fixture").selection(),
                &before.3,
                "selection changed after {target}"
            );
            assert_eq!(tab.history(), &before.4, "history changed after {target}");
        }
    }

    /// workspace-session spec scenario: parent on `/a/b` navigates to `/a`.
    #[test]
    fn parent_navigates_up_one_level() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(vfs, "/a/b", "/a");
        ws.parent().expect("parent must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
    }

    /// Total Commander's return landing: going back to the parent puts the
    /// cursor on the directory just exited — queued by name until the fresh
    /// parent listing settles.
    #[test]
    fn parent_lands_the_cursor_on_the_exited_directory() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/alpha")
            .dir("/a/beta")
            .file("/a/zebra.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a/beta", "/a");

        ws.parent().expect("parent must succeed");
        {
            let tab = ws.column(PaneSide::Left).active();
            assert_eq!(tab.file().expect("file fixture").path(), &vp("/a"));
            assert_eq!(
                tab.file().expect("file fixture").cursor_view_index(),
                Some(0),
                "the parent is available while the named return landing is pending"
            );
            wait_complete(tab.file().expect("file fixture").session());
        }
        ws.apply_pending_session_rebinds();

        // Parent entry at 0, then dirs-first name-asc: alpha=1, beta=2, zebra.txt=3.
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor_view_index(),
            Some(2),
            "the cursor must land on `beta`, the directory just exited"
        );
    }

    /// Entering a directory starts at the top: the cursor lands on the first
    /// row of the fresh listing once it settles.
    #[test]
    fn enter_lands_the_cursor_on_the_first_row() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/x.txt", 1)
            .file("/a/sub/y.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let sub_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("sub at index 0");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(sub_id));

        ws.enter().expect("enter must succeed");
        {
            let tab = ws.column(PaneSide::Left).active();
            assert_eq!(tab.file().expect("file fixture").path(), &vp("/a/sub"));
            wait_complete(tab.file().expect("file fixture").session());
        }
        ws.apply_pending_session_rebinds();

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor_view_index(),
            Some(0),
            "entering a directory must land the cursor on its first row"
        );
    }

    /// A cursor the user placed while the fresh listing was still streaming
    /// must not be yanked back to the top when the queued landing applies.
    #[test]
    fn enter_landing_does_not_override_a_cursor_the_user_already_placed() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/x.txt", 1)
            .file("/a/sub/y.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let sub_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("sub at index 0");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(sub_id));

        ws.enter().expect("enter must succeed");
        {
            let tab = ws.column(PaneSide::Left).active();
            wait_complete(tab.file().expect("file fixture").session());
        }
        // The user moves before the landing applies.
        ws.cursor_down().expect("cursor.down");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor_view_index(),
            Some(1),
            "down from the initial parent cursor reaches the first content row"
        );

        ws.apply_pending_session_rebinds();

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor_view_index(),
            Some(1),
            "the queued first-row landing must not move a live cursor"
        );
        // Discriminating: with the cursor on row 1 the landing must still
        // not move it — Some(0) above could pass vacuously otherwise.
        ws.cursor_down().expect("cursor.down to row 1");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_pending_cursor(PendingCursor::FirstRow);
        ws.apply_pending_session_rebinds();
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor_view_index(),
            Some(2),
            "a live cursor on row 1 must survive the queued landing"
        );
    }

    /// workspace-session spec scenario: parent at the mount root leaves the
    /// tab at root and raises no error.
    #[test]
    fn parent_at_root_is_a_no_op() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let before_generation = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation();

        ws.parent().expect("parent at root must not error");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/")
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .generation(),
            before_generation,
            "a no-op parent must not even replace the session"
        );
    }

    #[test]
    fn root_navigates_to_the_mount_root() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/b")
            .dir("/a/b/c")
            .build();
        let mut ws = workspace(vfs, "/a/b/c", "/a");
        ws.root().expect("root must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/")
        );
    }

    /// Windows mounts one provider per drive and nothing at `/`, so going to
    /// `/` failed with "no mount covers path" on every drive.
    #[test]
    fn root_stops_at_the_drive_when_nothing_is_mounted_at_slash() {
        let mut table = quickthorn_vfs::MountTable::new();
        table.mount(
            vp("/S"),
            Arc::new(FakeVfs::builder().dir("/a").dir("/a/b").build()),
        );
        let mut ws = Workspace::new(table, vp("/S/a/b"), vp("/S/a")).expect("workspace");
        for _ in 0..2 {
            ws.root()
                .expect("root must succeed, and be a no-op once there");
            let tab = ws.column(PaneSide::Left).active();
            assert_eq!(tab.file().expect("file fixture").path(), &vp("/S"));
        }
    }

    /// workspace-session spec scenario: swap with left at `/a` and right at
    /// `/b` results in left `/b`, right `/a`.
    #[test]
    fn swap_panes_exchanges_the_two_active_paths() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").build();
        let mut ws = workspace(vfs, "/a", "/b");
        ws.swap_panes().expect("swap must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/b")
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
    }

    #[test]
    fn enter_navigates_into_the_directory_under_the_cursor() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/sub").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let sub_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("sub at index 0");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(sub_id));

        ws.enter().expect("enter must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a/sub")
        );
    }

    #[test]
    fn enter_with_no_cursor_is_a_no_op() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/sub").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.enter().expect("enter with no cursor must not error");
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
    fn enter_on_a_file_is_a_no_op() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/f.txt", 1).build();
        let mut ws = workspace(vfs, "/a", "/a");
        let file_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("f.txt");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(file_id));

        ws.enter().expect("enter on a file must not error");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
    }

    /// Stored zip with one top-level member — fixture bytes drive expected names.
    fn fixture_zip_with_member(member_name: &str, member_bytes: &[u8]) -> Vec<u8> {
        use std::io::{Cursor, Write};
        use zip::write::SimpleFileOptions;
        use zip::{CompressionMethod, ZipWriter};

        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file(member_name, opts).expect("start member");
            zip.write_all(member_bytes).expect("write member");
            zip.finish().expect("finish zip");
        }
        cursor.into_inner()
    }

    /// Minimal 7z with one top-level member — fixture bytes drive expected names.
    fn fixture_sevenz_with_member(member_name: &str, member_bytes: &[u8]) -> Vec<u8> {
        use sevenz_rust::{SevenZArchiveEntry, SevenZWriter};
        use std::io::Cursor;

        let mut sz = SevenZWriter::new(Cursor::new(Vec::new())).expect("sevenz writer");
        sz.set_encrypt_header(false);
        let mut entry = SevenZArchiveEntry::new();
        entry.name = member_name.to_owned();
        entry.has_stream = true;
        sz.push_archive_entry(entry, Some(Cursor::new(member_bytes)))
            .expect("push member");
        let cursor = sz.finish().expect("finish 7z");
        let bytes = cursor.into_inner();
        assert_eq!(
            &bytes[..6],
            &[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C],
            "fixture must start with 7z magic"
        );
        bytes
    }

    fn cursor_to_row_named(ws: &mut Workspace, side: PaneSide, name: &str) {
        let tab = ws.column(side).active();
        let total = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX)
            .total;
        for i in 0..total {
            if let Some(id) = tab.file().expect("file fixture").session().id_at(i) {
                if tab
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|r| r.name)
                    .as_deref()
                    == Some(name)
                {
                    ws.column_mut(side)
                        .active_mut()
                        .file_mut()
                        .expect("file fixture")
                        .set_cursor(Some(id));
                    return;
                }
            }
        }
        panic!("no entry named {name:?} in the active view");
    }

    /// True when `path` is an exact mount point (resolve relative is `/`).
    fn is_exact_mount(ws: &Workspace, path: &VPath) -> bool {
        is_exact_mount_point(&ws.mounted_provider(), path)
    }

    /// workspace-session: enter on a valid `.zip` mounts and navigates to it.
    #[test]
    fn enter_archive_zip_navigates_to_root_and_lists_members() {
        let member_name = "readme.txt";
        let member_bytes = b"hello-from-zip";
        let zip_bytes = fixture_zip_with_member(member_name, member_bytes);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/backup.zip", zip_bytes)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "backup.zip");

        ws.enter().expect("enter on valid zip must succeed");
        wait_tab_complete(&ws, PaneSide::Left);

        let tab = ws.column(PaneSide::Left).active();
        assert_eq!(
            tab.file().expect("file fixture").path(),
            &vp("/data/backup.zip")
        );
        let names: Vec<String> = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(
            names,
            vec![member_name.to_owned()],
            "listing must show the fixture's top-level member"
        );
        assert!(
            is_exact_mount(&ws, &vp("/data/backup.zip")),
            "archive must be mounted at its absolute VPath"
        );
    }

    /// workspace-session: enter on a valid `.7z` mounts and navigates to it.
    #[test]
    fn enter_archive_sevenz_navigates_to_root_and_lists_members() {
        let member_name = "readme.txt";
        let member_bytes = b"hello-from-7z";
        let sevenz_bytes = fixture_sevenz_with_member(member_name, member_bytes);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/bundle.7z", sevenz_bytes)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "bundle.7z");

        ws.enter().expect("enter on valid 7z must succeed");
        wait_tab_complete(&ws, PaneSide::Left);

        let tab = ws.column(PaneSide::Left).active();
        assert_eq!(
            tab.file().expect("file fixture").path(),
            &vp("/data/bundle.7z")
        );
        let names: Vec<String> = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(
            names,
            vec![member_name.to_owned()],
            "listing must show the fixture's top-level member"
        );
        assert!(
            is_exact_mount(&ws, &vp("/data/bundle.7z")),
            "archive must be mounted at its absolute VPath"
        );
    }

    #[test]
    fn archive_api_mounted_index_reports_live_tar_progress_and_iso_udf() {
        use quickthorn_api::{ArchiveIndexStatus as Status, Query, QueryResult};
        use quickthorn_testkit::{FaultRule, OpKind};

        let tar =
            include_bytes!("../../../quickthorn-vfs/tests/fixtures/compressed-tar/nested.tar.zst");
        let iso = include_bytes!("../../../quickthorn-vfs/fuzz/corpus/iso_list/udf_bridge");
        let vfs = FakeVfs::builder()
            .file_with_content("/sample.tar.zst", tar.as_slice())
            .file_with_content("/sample.iso", iso.as_slice())
            .file_with_content("/broken.tar.zst", tar[..4].to_vec())
            .build();
        let vfs = Arc::new(vfs);
        let mut mounted = quickthorn_vfs::MountTable::new();
        mounted.mount(vp("/"), vfs.clone());
        let mut ws = Workspace::new(mounted, vp("/"), vp("/")).unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        wait_tab_complete(&ws, PaneSide::Right);
        let registry = crate::build_registry().unwrap();
        let keymap = crate::keymap::default_keymap().unwrap();
        let query = |ws: &mut Workspace, archive: &str| {
            let result = crate::handle_query(
                Some(ws),
                &registry,
                &keymap,
                Query::ArchiveIndexStatus {
                    archive: archive.into(),
                },
            )
            .unwrap();
            let QueryResult::ArchiveIndexStatus(status) = result else {
                panic!("expected archive index status, got {result:?}");
            };
            status
        };
        assert_eq!(query(&mut ws, "/sample.tar.zst"), Status::NotIndexed);

        // Hold the worker first at the source open and then at its final
        // backing-file identity check. Both observations are still Building.
        let (open_rule, open_gate) = FaultRule::hang(OpKind::Read);
        let (finish_rule, finish_gate) = FaultRule::hang(OpKind::Metadata);
        let path = vp("/sample.tar.zst");
        vfs.schedule(open_rule.on_path(&path).after_calls(1));
        vfs.schedule(finish_rule.on_path(&path).after_calls(1));
        let (starting, progressed) = std::thread::scope(|scope| {
            let (done, watchdog) = std::sync::mpsc::channel();
            let open = open_gate.clone();
            let finish = finish_gate.clone();
            scope.spawn(move || {
                // Release even if navigation regresses to waiting on the index.
                let _ = watchdog.recv_timeout(Duration::from_secs(5));
                open.release();
                finish.release();
            });
            ws.open_archive(PaneSide::Left, path).unwrap();
            assert!(
                open_gate.wait_until_entered(Duration::from_secs(5)),
                "the indexing source never opened"
            );
            let starting = query(&mut ws, "/sample.tar.zst");
            open_gate.release();
            assert!(
                finish_gate.wait_until_entered(Duration::from_secs(5)),
                "the index never reached its final identity check"
            );
            let progressed = query(&mut ws, "/sample.tar.zst");
            done.send(()).unwrap();
            (starting, progressed)
        });
        assert_eq!(
            starting,
            Status::Building {
                compressed_read: 0,
                compressed_total: tar.len() as u64,
                members: 0,
            }
        );
        assert!(
            matches!(progressed, Status::Building { compressed_read, compressed_total, members: 1 }
            if compressed_read > 0 && compressed_read <= compressed_total && compressed_total == tar.len() as u64)
        );

        wait_tab_complete(&ws, PaneSide::Left);
        assert!(matches!(
            query(&mut ws, "/sample.tar.zst"),
            Status::Ready {
                members: 1,
                udf_present: false
            }
        ));
        assert_eq!(query(&mut ws, "/sample.tar.zst/child"), Status::NotIndexed);

        ws.open_archive(PaneSide::Right, vp("/sample.iso")).unwrap();
        assert_eq!(
            query(&mut ws, "/sample.iso"),
            Status::Ready {
                members: 0,
                udf_present: true
            }
        );

        ws.open_archive(PaneSide::Left, vp("/broken.tar.zst"))
            .unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        assert!(matches!(
            query(&mut ws, "/broken.tar.zst"),
            Status::Failed { .. }
        ));
    }

    #[test]
    fn archive_api_pack_uses_encryption_through_both_dispatch_paths() {
        use quickthorn_api::{Command, QueryResult};

        let vfs = FakeVfs::builder()
            .dir("/in")
            .dir("/out")
            .file_with_content("/in/member.txt", b"pack round trip".as_slice())
            .build();
        let mut ws = workspace(vfs, "/in", "/out");
        cursor_to_row_named(&mut ws, PaneSide::Left, "member.txt");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            ws.vfs_provider(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        let registry = crate::build_registry().unwrap();
        let events = ws.subscribe();
        let keymap = crate::keymap::default_keymap().unwrap();
        let commands = crate::handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            quickthorn_api::Query::Commands { query: None },
        )
        .unwrap();
        let QueryResult::Commands(commands) = commands else {
            panic!("expected command discovery")
        };
        let forget = commands
            .iter()
            .find(|command| command.id == "archive.forget_passwords")
            .unwrap();
        assert!(forget.bindings.is_empty() && !forget.requires_arguments && !forget.internal);
        for id in ["archive.unlock", "file.pack"] {
            let command = commands.iter().find(|command| command.id == id).unwrap();
            assert!(!serde_json::to_string(command)
                .unwrap()
                .contains("\"password\""));
        }
        let password = "pack-test-secret";
        let encryption = serde_json::json!({"method": "aes256", "encrypt_names": false});
        let execute = |id: &str, args| Command::Execute {
            id: id.into(),
            args,
            binding_chord: None,
        };
        let submit: Command = serde_json::from_value(serde_json::json!({
            "SubmitJob": { "submission": { "Pack": { "sources": ["/in/member.txt"],
                "destination": "/out/direct.zip", "encryption": encryption, "password": password }},
                "conflict": "Fail", "error": "Ask" }
        }))
        .unwrap();
        let Some(QueryResult::JobQueued(direct)) =
            crate::handle_command(&mut ws, &registry, submit).unwrap()
        else {
            panic!("expected the submitted pack job");
        };
        crate::handle_command(
            &mut ws,
            &registry,
            execute(
                "file.pack",
                serde_json::json!({
                    "name": "chosen.zip", "encryption": encryption, "password": password
                }),
            ),
        )
        .unwrap();
        let chosen = engine
            .jobs()
            .into_iter()
            .find(|job| job.id != direct)
            .unwrap()
            .id;
        for (job, path) in [(direct, "/out/direct.zip"), (chosen, "/out/chosen.zip")] {
            assert_eq!(engine.wait(job), Some(quickthorn_ops::JobState::Completed));
            ws.open_archive(PaneSide::Right, vp(path)).unwrap();
            let member = vp(&format!("{path}/member.txt"));
            assert!(matches!(
                ws.mounts.read(&member),
                Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
            ));
            crate::handle_command(
                &mut ws,
                &registry,
                execute(
                    "archive.unlock",
                    serde_json::json!({
                        "archive": path, "password": password
                    }),
                ),
            )
            .unwrap();
            assert_eq!(
                ws.mounts.read(&member).unwrap().read_to_end().unwrap(),
                b"pack round trip"
            );
            let reply = crate::handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                quickthorn_api::Query::Job { job },
            )
            .unwrap();
            let wire = serde_json::to_string(&reply).unwrap();
            assert!(!wire.contains("\"password\"") && !wire.contains(password));
        }
        let event = loop {
            let event = crate::to_api_event(events.recv_timeout(Duration::from_secs(5)).unwrap());
            if let Some(quickthorn_api::Event::JobUpdated { .. }) = &event {
                break event;
            }
        };
        let wire = serde_json::to_string(&event).unwrap();
        assert!(!wire.contains("\"password\"") && !wire.contains(password));
    }

    #[test]
    fn archive_password_header_enter_refuses_without_mount_then_retries() {
        let archive = vp("/data/locked.7z");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content(
                "/data/locked.7z",
                include_bytes!("../../../quickthorn-vfs/tests/fixtures/7z-encrypted-headers.7z")
                    .as_slice(),
            )
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "locked.7z");
        assert!(matches!(
            ws.enter(),
            Err(CoreError::Vfs(quickthorn_vfs::VfsError::ArchivePasswordRequired {
                archive: path, scope: quickthorn_vfs::ArchivePasswordScope::Headers, ..
            })) if path == archive
        ));
        assert!(!is_exact_mount(&ws, &archive));
        let registry = crate::build_registry().unwrap();
        let unlock = |ws: &mut Workspace, password: &str| {
            registry.dispatch(
                ws,
                "archive.unlock",
                serde_json::json!({"archive": "/data/locked.7z", "password": password}),
            )
        };
        assert!(matches!(
            unlock(&mut ws, "wrong"),
            Err(CoreError::Vfs(
                quickthorn_vfs::VfsError::ArchivePasswordRejected { .. }
            ))
        ));
        assert!(!is_exact_mount(&ws, &archive));
        unlock(&mut ws, "helm-fixtur\u{e9}").unwrap();
        ws.enter().unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        assert!(is_exact_mount(&ws, &archive));
        assert!(ws
            .active_tab()
            .file()
            .unwrap()
            .session()
            .query_window(0, 10)
            .rows
            .iter()
            .any(|row| row.name == "a-secret.txt"));
        ws.parent().unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        cursor_to_row_named(&mut ws, PaneSide::Left, "locked.7z");
        assert!(matches!(
            ws.enter(),
            Err(CoreError::Vfs(
                quickthorn_vfs::VfsError::ArchivePasswordRequired { .. }
            ))
        ));
        assert!(!is_exact_mount(&ws, &archive));
    }

    #[test]
    fn archive_password_unlock_serves_nested_view_copy_and_forget() {
        let zip = include_bytes!("../../../quickthorn-vfs/tests/fixtures/zip-aes256.zip");
        let outer = fixture_zip_with_member("locked.zip", zip);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .dir("/out")
            .file_with_content("/data/outer.zip", outer)
            .build();
        let mut ws = workspace(vfs, "/data", "/out");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            ws.vfs_provider(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        let registry = crate::build_registry().unwrap();
        let unlock = |ws: &mut Workspace, password: &str| {
            registry.dispatch(
                ws,
                "archive.unlock",
                serde_json::json!({
                    "archive": "/data/outer.zip/locked.zip",
                    "password": password
                }),
            )
        };
        let outer_path = vp("/data/outer.zip");
        let locked = vp("/data/outer.zip/locked.zip");
        let member = vp("/data/outer.zip/locked.zip/member.txt");

        assert!(matches!(
            unlock(&mut ws, "wrong"),
            Err(CoreError::Vfs(
                quickthorn_vfs::VfsError::ArchivePasswordRejected { .. }
            ))
        ));
        assert!(!is_exact_mount(&ws, &outer_path));
        ws.open_archive(PaneSide::Left, outer_path).unwrap();
        ws.open_archive(PaneSide::Left, locked).unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        assert!(matches!(
            ws.mounts.read(&member),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
        cursor_to_row_named(&mut ws, PaneSide::Left, "member.txt");
        registry
            .dispatch(&mut ws, "file.copy", serde_json::Value::Null)
            .unwrap();
        let job = engine.jobs().into_iter().next().unwrap();
        assert_eq!(
            engine.wait(job.id),
            Some(quickthorn_ops::JobState::AwaitingDecision)
        );
        let parked = engine.job(job.id).unwrap();
        assert!(
            matches!(parked.decisions, Some(quickthorn_api::ParkedDecisions::ArchivePassword(ref question))
            if question.archive.as_str() == "/data/outer.zip/locked.zip")
        );
        assert!(ws.mounts.metadata(&vp("/out/member.txt")).is_err());
        unlock(&mut ws, "helm-fixture").unwrap();
        // A typo on a second unlock must preserve the password used by the parked copy.
        assert!(matches!(
            unlock(&mut ws, "wrong"),
            Err(CoreError::Vfs(
                quickthorn_vfs::VfsError::ArchivePasswordRejected { .. }
            ))
        ));
        registry
            .dispatch(&mut ws, "view.open", serde_json::Value::Null)
            .unwrap();
        assert_eq!(ws.viewer_session().unwrap().path(), &member);
        let keymap = crate::keymap::default_keymap().unwrap();
        let reply = crate::handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            quickthorn_api::Query::Job { job: job.id },
        )
        .unwrap();
        let wire = serde_json::to_value(reply).unwrap();
        assert_eq!(
            wire["Job"]["decisions"]["ArchivePassword"],
            serde_json::json!({
                "archive": "/data/outer.zip/locked.zip",
                "method": "ZipAes",
                "purpose": "Read",
                "attempt": 1
            })
        );
        let output = wire.to_string();
        assert!(!output.contains("\"password\""));
        assert!(!output.contains("helm-fixture"));
        crate::handle_command(
            &mut ws,
            &registry,
            quickthorn_api::Command::ResolveArchivePassword {
                job: job.id,
                decision: quickthorn_api::ArchivePasswordDecision::Retry,
                expected_generation: Some(parked.generation),
                password: None,
            },
        )
        .unwrap();
        assert_eq!(
            engine.wait(job.id),
            Some(quickthorn_ops::JobState::Completed)
        );
        let mut destination = ws.mounts.read(&vp("/out/member.txt")).unwrap();
        let mut actual = [0; 128];
        let size = destination.read(&mut actual).unwrap();
        assert_eq!(&actual[..size], b"Helm ZIP interoperability fixture.\n");
        assert_eq!(destination.read(&mut actual).unwrap(), 0);

        registry
            .dispatch(&mut ws, "archive.forget_passwords", serde_json::Value::Null)
            .unwrap();
        assert!(matches!(
            ws.mounts.read(&member),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { archive, .. })
                if archive == vp("/data/outer.zip/locked.zip")
        ));
    }

    #[test]
    fn archive_password_settings_forget_unheld_credentials_on_update() {
        let zip = include_bytes!("../../../quickthorn-vfs/tests/fixtures/zip-aes256.zip");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/locked.zip", zip.as_slice())
            .file_with_content("/data/held.zip", zip.as_slice())
            .build();
        let dir = tempfile::tempdir().unwrap();
        let store = crate::SettingsStore::at(dir.path().join("settings.toml"));
        std::fs::write(
            store.path(),
            "version = 1\n[archive]\nremember_passwords = \"until_exit\"\n",
        )
        .unwrap();
        let mut ws = Workspace::new_with_settings(
            mounts(vfs),
            vp("/data"),
            vp("/data"),
            Some(store.clone()),
        )
        .unwrap();
        let archive = vp("/data/locked.zip");
        let member = vp("/data/locked.zip/member.txt");
        let registry = crate::build_registry().unwrap();
        for path in ["/data/locked.zip", "/data/held.zip"] {
            registry
                .dispatch(
                    &mut ws,
                    "archive.unlock",
                    serde_json::json!({"archive": path, "password": "helm-fixture"}),
                )
                .unwrap();
        }
        ws.open_archive(PaneSide::Left, archive.clone()).unwrap();
        ws.open_archive(PaneSide::Right, archive.clone()).unwrap();
        ws.parent().unwrap();
        assert!(
            ws.mounts.read(&member).is_ok(),
            "right pane still holds the mount"
        );
        ws.navigate(PaneSide::Right, vp("/data")).unwrap();
        assert!(!is_exact_mount(&ws, &archive));
        ws.history_back_on(PaneSide::Right).unwrap();
        assert!(is_exact_mount(&ws, &archive));
        assert!(ws.mounts.read(&member).is_ok());
        ws.navigate(PaneSide::Right, vp("/data")).unwrap();
        ws.open_archive(PaneSide::Left, archive.clone()).unwrap();
        assert!(ws.mounts.read(&member).is_ok());
        ws.parent().unwrap();
        ws.open_archive(PaneSide::Right, vp("/data/held.zip"))
            .unwrap();
        update_archive_password_settings(&mut ws, &registry, "while_open");
        ws.open_archive(PaneSide::Left, archive).unwrap();
        assert!(matches!(
            ws.mounts.read(&member),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
        let held = vp("/data/held.zip/member.txt");
        assert!(
            ws.mounts.read(&held).is_ok(),
            "an open archive keeps its password"
        );
        ws.navigate(PaneSide::Right, vp("/data")).unwrap();
        ws.open_archive(PaneSide::Right, vp("/data/held.zip"))
            .unwrap();
        assert!(matches!(
            ws.mounts.read(&held),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
        assert!(!std::fs::read_to_string(store.path())
            .unwrap()
            .contains("helm-fixture"));
    }

    fn update_archive_password_settings(
        ws: &mut Workspace,
        registry: &crate::command::Registry<Workspace>,
        value: &str,
    ) {
        let command = serde_json::from_value(
            serde_json::json!({"UpdateSettings": {"remember_passwords": value}}),
        )
        .unwrap();
        crate::handle_command(ws, registry, command).unwrap();
    }

    #[test]
    fn archive_mount_ownership_releases_job_mount_and_while_open_password() {
        use quickthorn_api::{
            ArchivePasswordDecision, ArchivePasswordMethod, Command, ParkedDecisions,
        };
        use quickthorn_vfs::{ArchiveEncryptionMethod, ArchivePasswordScope, VfsError};

        let zip = include_bytes!("../../../quickthorn-vfs/tests/fixtures/zip-aes256.zip");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .dir("/out")
            .file_with_content("/data/locked.zip", zip.as_slice())
            .build();
        let mut ws = workspace(vfs, "/data", "/out");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            ws.vfs_provider(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        let registry = crate::build_registry().unwrap();
        let archive = vp("/data/locked.zip");
        let member = vp("/data/locked.zip/member.txt");
        assert!(!is_exact_mount(&ws, &archive));

        let job = engine
            .submit_deferred(quickthorn_ops::JobSpec::new(
                quickthorn_ops::JobRequest::Copy {
                    sources: vec![member.clone()],
                    destination: vp("/out"),
                },
                quickthorn_api::ConflictPolicy::Fail,
            ))
            .unwrap();
        assert_eq!(
            engine.wait(job),
            Some(quickthorn_ops::JobState::AwaitingDecision)
        );
        let parked = engine.job(job).unwrap();
        assert!(matches!(
            parked.decisions,
            Some(ParkedDecisions::ArchivePassword(ref question))
                if question.archive.as_str() == "/data/locked.zip"
                    && question.method == ArchivePasswordMethod::ZipAes
        ));
        assert!(ws.is_archive_mounted(&archive));
        registry
            .dispatch(
                &mut ws,
                "archive.unlock",
                serde_json::json!({"archive": "/data/locked.zip", "password": "helm-fixture"}),
            )
            .unwrap();
        crate::handle_command(
            &mut ws,
            &registry,
            Command::ResolveArchivePassword {
                job,
                decision: ArchivePasswordDecision::Retry,
                expected_generation: Some(parked.generation),
                password: None,
            },
        )
        .unwrap();
        assert_eq!(engine.wait(job), Some(quickthorn_ops::JobState::Completed));
        ws.reconcile_completed_operations();

        let copied = ws
            .mounts
            .read(&vp("/out/member.txt"))
            .unwrap()
            .read_to_end()
            .unwrap();
        assert_eq!(copied, b"Helm ZIP interoperability fixture.\n");

        let left_mounted = ws.is_archive_mounted(&archive);
        ws.open_archive(PaneSide::Left, archive.clone()).unwrap();
        let password_required = matches!(
            ws.mounts.read(&member),
            Err(VfsError::ArchivePasswordRequired {
                archive: requested,
                method: ArchiveEncryptionMethod::ZipAes,
                scope: ArchivePasswordScope::Members,
            }) if requested == archive
        );
        assert_eq!(
            (left_mounted, password_required),
            (false, true),
            "the unused job mount should close and reopening should require a password"
        );
    }

    #[test]
    fn archive_mount_ownership_keeps_explicit_nested_archive_after_parent_out() {
        let inner = fixture_zip_with_member("readme.txt", b"registered archive");
        let outer = fixture_zip_with_member("inner.zip", &inner);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/outer.zip", outer)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        let outer = vp("/data/outer.zip");
        let inner = vp("/data/outer.zip/inner.zip");
        let registry = crate::build_registry().unwrap();
        ws.open_archive(PaneSide::Left, outer.clone()).unwrap();

        let (parent, relative) = ws.mounts.resolve(&inner).unwrap();
        let registered: Arc<dyn VfsProvider + Send + Sync> =
            Arc::new(quickthorn_vfs::ZipArchiveProvider::new(parent, relative));
        ws.mounted_provider()
            .mount(inner.clone(), registered.clone());
        ws.navigate(PaneSide::Left, inner.clone()).unwrap();
        assert_eq!(
            ws.column(PaneSide::Left).active().file().unwrap().path(),
            &inner
        );
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .unwrap();
        assert_eq!(
            ws.column(PaneSide::Left).active().file().unwrap().path(),
            &outer
        );

        let (provider, relative) = ws.mounts.resolve(&inner).unwrap();
        assert_eq!(provider.kind(), quickthorn_vfs::ProviderKind::Archive);
        assert_eq!(
            relative,
            VPath::root(),
            "the explicit inner mount must survive"
        );
        assert!(Arc::ptr_eq(&provider, &registered));
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .unwrap();
        assert!(!is_exact_mount(&ws, &outer));
        assert!(ws.is_archive_mounted(&inner));
        let bytes = ws
            .mounts
            .read(&vp("/data/outer.zip/inner.zip/readme.txt"))
            .unwrap()
            .read_to_end()
            .unwrap();
        assert_eq!(bytes, b"registered archive");
    }

    #[test]
    fn archive_password_settings_keep_job_hold_after_last_tab_leaves() {
        let zip = include_bytes!("../../../quickthorn-vfs/tests/fixtures/zip-aes256.zip");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .dir("/out")
            .file_with_content("/data/locked.zip", zip.as_slice())
            .file_with_content("/out/member.txt", b"existing")
            .build();
        let mut ws = workspace(vfs, "/data", "/out");
        let dir = tempfile::tempdir().unwrap();
        ws.set_settings_store(crate::SettingsStore::at(dir.path().join("settings.toml")));
        let engine = Arc::new(quickthorn_ops::Engine::new(
            ws.vfs_provider(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        let registry = crate::build_registry().unwrap();
        update_archive_password_settings(&mut ws, &registry, "until_exit");
        assert_eq!(
            ws.archive_password_retention,
            super::super::ArchivePasswordRetention::UntilExit
        );
        let path = vp("/data/locked.zip");
        let member = vp("/data/locked.zip/member.txt");
        registry
            .dispatch(
                &mut ws,
                "archive.unlock",
                serde_json::json!({
                    "archive": "/data/locked.zip", "password": "helm-fixture"
                }),
            )
            .unwrap();
        ws.open_archive(PaneSide::Left, path.clone()).unwrap();
        wait_tab_complete(&ws, PaneSide::Left);
        cursor_to_row_named(&mut ws, PaneSide::Left, "member.txt");
        registry
            .dispatch(&mut ws, "file.copy", serde_json::Value::Null)
            .unwrap();
        let job = engine.jobs().into_iter().next().unwrap();
        assert_eq!(
            engine.wait(job.id),
            Some(quickthorn_ops::JobState::AwaitingDecision)
        );
        ws.parent().unwrap();
        update_archive_password_settings(&mut ws, &registry, "while_open");
        assert!(is_exact_mount(&ws, &path));
        assert!(ws.mounts.read(&member).is_ok());

        engine.cancel(job.id).unwrap();
        assert_eq!(
            engine.wait_terminal(job.id),
            Some(quickthorn_ops::JobState::Cancelled)
        );
        ws.reconcile_completed_operations();
        assert!(!is_exact_mount(&ws, &path));
        ws.open_archive(PaneSide::Left, path).unwrap();
        assert!(matches!(
            ws.mounts.read(&member),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
    }

    #[test]
    fn archive_password_settings_apply_tightening_even_if_another_save_finishes_first() {
        let zip = include_bytes!("../../../quickthorn-vfs/tests/fixtures/zip-aes256.zip");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/locked.zip", zip.as_slice())
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        let dir = tempfile::tempdir().unwrap();
        ws.set_settings_store(crate::SettingsStore::at(dir.path().join("settings.toml")));
        let registry = crate::build_registry().unwrap();
        update_archive_password_settings(&mut ws, &registry, "until_exit");
        registry
            .dispatch(
                &mut ws,
                "archive.unlock",
                serde_json::json!({"archive": "/data/locked.zip", "password": "helm-fixture"}),
            )
            .unwrap();
        let command = serde_json::from_value(
            serde_json::json!({"UpdateSettings": {"remember_passwords": "while_open"}}),
        )
        .unwrap();
        let saved = ws
            .prepare_favorite_health_settings(&command)
            .unwrap()
            .unwrap()
            .perform();
        update_archive_password_settings(&mut ws, &registry, "until_exit");
        ws.finish_favorite_health_settings(saved).unwrap();
        ws.open_archive(PaneSide::Left, vp("/data/locked.zip"))
            .unwrap();
        assert!(matches!(
            ws.mounts.read(&vp("/data/locked.zip/member.txt")),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
        assert_eq!(
            ws.archive_password_retention,
            super::super::ArchivePasswordRetention::UntilExit
        );
    }

    #[test]
    fn archive_password_mixed_sevenz_only_requires_password_for_encrypted_members() {
        let bytes = include_bytes!("../../../quickthorn-vfs/tests/fixtures/7z-mixed.7z");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/mixed.7z", bytes.as_slice())
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        let registry = crate::build_registry().unwrap();
        let unlock = |ws: &mut Workspace, password: &str| {
            registry.dispatch(
                ws,
                "archive.unlock",
                serde_json::json!({
                    "archive": "/data/mixed.7z", "password": password
                }),
            )
        };

        // Clear headers offer no verifier for the member's password.
        unlock(&mut ws, "wrong").unwrap();
        ws.open_archive(PaneSide::Left, vp("/data/mixed.7z"))
            .unwrap();
        assert!(ws.mounts.read(&vp("/data/mixed.7z/plain.txt")).is_ok());
        let encrypted = vp("/data/mixed.7z/a-secret.txt");
        assert!(matches!(
            ws.mounts.read(&encrypted),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRejected { .. })
        ));
        assert!(matches!(
            ws.mounts.read(&encrypted),
            Err(quickthorn_vfs::VfsError::ArchivePasswordRequired { .. })
        ));
        unlock(&mut ws, "helm-fixtur\u{e9}").unwrap();
        assert!(ws.mounts.read(&encrypted).is_ok());
    }

    /// workspace-session: bad magic → typed error, path unchanged, no mount.
    #[test]
    fn enter_archive_zip_with_bad_magic_fails_cleanly() {
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/fake.zip", b"not-a-zip-at-all")
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "fake.zip");

        let err = ws
            .enter()
            .expect_err("enter on bad-magic zip must return a typed error");
        assert!(
            matches!(err, CoreError::Vfs(_)),
            "sniff failure must surface as CoreError::Vfs, got {err:?}"
        );

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data"),
            "tab path must be unchanged after sniff failure"
        );
        assert!(
            !is_exact_mount(&ws, &vp("/data/fake.zip")),
            "failed enter must not leave an archive mount registered"
        );
    }

    /// workspace-session: parent from archive root unmounts when unused.
    #[test]
    fn parent_from_archive_root_unmounts_when_unused() {
        let zip_bytes = fixture_zip_with_member("readme.txt", b"hello");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/backup.zip", zip_bytes)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "backup.zip");
        ws.enter().expect("enter zip");
        wait_tab_complete(&ws, PaneSide::Left);
        assert!(is_exact_mount(&ws, &vp("/data/backup.zip")));

        ws.parent().expect("parent out of archive root");
        wait_tab_complete(&ws, PaneSide::Left);

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data")
        );
        assert!(
            !is_exact_mount(&ws, &vp("/data/backup.zip")),
            "unused archive mount must be removed after parent-out"
        );
    }

    /// workspace-session: parent-out keeps the mount while another tab still uses it.
    #[test]
    fn parent_from_archive_root_keeps_mount_when_another_tab_uses_it() {
        let zip_bytes = fixture_zip_with_member("readme.txt", b"hello");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/backup.zip", zip_bytes)
            .dir("/other")
            .build();
        let mut ws = workspace(vfs, "/data", "/other");
        cursor_to_row_named(&mut ws, PaneSide::Left, "backup.zip");
        ws.enter().expect("enter zip on left");
        wait_tab_complete(&ws, PaneSide::Left);
        ws.navigate(PaneSide::Right, vp("/data/backup.zip"))
            .expect("right also into archive");
        wait_tab_complete(&ws, PaneSide::Right);

        ws.parent().expect("left parents out");
        wait_tab_complete(&ws, PaneSide::Left);

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data")
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data/backup.zip")
        );
        assert!(
            is_exact_mount(&ws, &vp("/data/backup.zip")),
            "mount must remain while right pane cwd is still under it"
        );
    }

    /// workspace-session: nested leave unmounts inner only; outer stays.
    #[test]
    fn nested_archive_leave_keeps_outer_mount() {
        let inner_bytes = fixture_zip_with_member("deep.txt", b"nested-payload");
        let outer_bytes = fixture_zip_with_member("inner.zip", &inner_bytes);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/outer.zip", outer_bytes)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "outer.zip");
        ws.enter().expect("enter outer");
        wait_tab_complete(&ws, PaneSide::Left);
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data/outer.zip")
        );
        assert!(is_exact_mount(&ws, &vp("/data/outer.zip")));

        cursor_to_row_named(&mut ws, PaneSide::Left, "inner.zip");
        ws.enter().expect("enter inner");
        wait_tab_complete(&ws, PaneSide::Left);
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data/outer.zip/inner.zip")
        );
        assert!(is_exact_mount(&ws, &vp("/data/outer.zip/inner.zip")));
        let names: Vec<String> = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["deep.txt".to_owned()]);

        ws.parent().expect("leave inner archive root");
        wait_tab_complete(&ws, PaneSide::Left);

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data/outer.zip")
        );
        assert!(
            !is_exact_mount(&ws, &vp("/data/outer.zip/inner.zip")),
            "inner mount must unmount when unused"
        );
        assert!(
            is_exact_mount(&ws, &vp("/data/outer.zip")),
            "outer mount must remain after nested leave"
        );
    }

    /// Nested enter then leave both levels: both mounts gone at the end.
    #[test]
    fn nested_archive_parent_out_of_outer_unmounts_outer() {
        let inner_bytes = fixture_zip_with_member("deep.txt", b"nested-payload");
        let outer_bytes = fixture_zip_with_member("inner.zip", &inner_bytes);
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/outer.zip", outer_bytes)
            .build();
        let mut ws = workspace(vfs, "/data", "/data");
        cursor_to_row_named(&mut ws, PaneSide::Left, "outer.zip");
        ws.enter().expect("enter outer");
        wait_tab_complete(&ws, PaneSide::Left);
        cursor_to_row_named(&mut ws, PaneSide::Left, "inner.zip");
        ws.enter().expect("enter inner");
        wait_tab_complete(&ws, PaneSide::Left);

        ws.parent().expect("leave inner");
        wait_tab_complete(&ws, PaneSide::Left);
        ws.parent().expect("leave outer");
        wait_tab_complete(&ws, PaneSide::Left);

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data")
        );
        assert!(!is_exact_mount(&ws, &vp("/data/outer.zip/inner.zip")));
        assert!(!is_exact_mount(&ws, &vp("/data/outer.zip")));
    }

    /// What the next `ListWindow` sees: queued landings applied.
    fn settled_names(ws: &mut Workspace, side: PaneSide) -> (Option<String>, Vec<String>) {
        wait_tab_complete(ws, side);
        let file = ws.column_mut(side).active_mut().file_mut().expect("file");
        file.try_rebind_pending();
        let ids: Vec<_> = file.selection().iter().copied().collect();
        let mut marks: Vec<_> = file
            .rows_within_epoch(&ids)
            .expect("live marks")
            .into_iter()
            .map(|row| row.name)
            .collect();
        marks.sort();
        (file.cursor_row_within_epoch().map(|row| row.name), marks)
    }

    fn side_path(ws: &Workspace, side: PaneSide) -> VPath {
        let file = ws.column(side).active().file().expect("file");
        file.path().clone()
    }

    /// Total Commander's Ctrl+R keeps the cursor and the marks; a file that
    /// is gone loses its mark. Twice in a row, before the list is read, too.
    #[test]
    fn refresh_keeps_the_cursor_and_the_marks() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/one.txt", 1)
                .file("/a/three.txt", 1)
                .file("/a/two.txt", 1)
                .dir("/b")
                .build(),
        );
        let mut mounts = quickthorn_vfs::MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&vfs) as _);
        let mut ws = Workspace::new(mounts, vp("/a"), vp("/b")).expect("workspace must open");
        wait_tab_complete(&ws, PaneSide::Left);
        ws.select_all().expect("mark all");
        cursor_to_row_named(&mut ws, PaneSide::Left, "two.txt");
        vfs.delete(&vp("/a/one.txt"), quickthorn_vfs::DeleteMode::Single)
            .expect("remove");

        ws.refresh().expect("refresh");
        ws.refresh().expect("refresh again");

        assert_eq!(
            settled_names(&mut ws, PaneSide::Left),
            (
                Some("two.txt".to_owned()),
                vec!["three.txt".to_owned(), "two.txt".to_owned()]
            )
        );
    }

    /// Total Commander: Ctrl+Left/Right on a file shows the current folder.
    #[test]
    fn open_in_other_pane_on_a_file_shows_the_source_folder() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/note.txt", 1)
            .dir("/b")
            .build();
        let mut ws = workspace(vfs, "/a", "/b");
        cursor_to_row_named(&mut ws, PaneSide::Left, "note.txt");

        ws.open_in_other_pane(PaneSide::Right).expect("open");

        assert_eq!(side_path(&ws, PaneSide::Right), vp("/a"));
        assert_eq!(side_path(&ws, PaneSide::Left), vp("/a"));
        assert_eq!(ws.active_side(), PaneSide::Left);
    }

    #[test]
    fn open_in_new_tab_opens_folders_and_archives_and_ignores_files() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/note.txt", 1)
            .file_with_content("/a/pack.zip", fixture_zip_with_member("in.txt", b"x"))
            .file_with_content("/a/torn.zip", b"not a zip".to_vec())
            .dir("/b")
            .build();
        let mut ws = workspace(vfs, "/a", "/b");

        for (row, opened) in [("sub", "/a/sub"), ("pack.zip", "/a/pack.zip")] {
            cursor_to_row_named(&mut ws, PaneSide::Left, row);
            ws.open_in_new_tab().expect("open in new tab");
            assert_eq!(ws.column(PaneSide::Left).tabs().len(), 2, "{row}");
            assert_eq!(side_path(&ws, PaneSide::Left), vp(opened));
            ws.close_active_tab().expect("close");
            assert_eq!(side_path(&ws, PaneSide::Left), vp("/a"), "{row}");
        }

        cursor_to_row_named(&mut ws, PaneSide::Left, "note.txt");
        ws.open_in_new_tab().expect("a file is a no-op");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);

        cursor_to_row_named(&mut ws, PaneSide::Left, "torn.zip");
        ws.open_in_new_tab().expect_err("a broken archive refuses");
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            1,
            "a failed open leaves no tab behind"
        );
    }

    /// Right after typing a name Ctrl+Up still goes to the previous match.
    #[test]
    fn open_in_new_tab_yields_to_a_filename_search_in_use() {
        let clock = crate::clock::test_support::LocalTestClock::new();
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/apple")
            .dir("/a/apricot")
            .dir("/b")
            .build();
        let mut ws = workspace(vfs, "/a", "/b");
        ws.clock = Arc::new(clock.clone());
        ws.quick_search(quickthorn_api::QuickSearchArgs {
            action: quickthorn_api::QuickSearchAction::Text,
            text: Some("ap".into()),
            pane: None,
            tab: None,
            source_id: None,
        })
        .expect("type");

        ws.open_in_new_tab().expect("previous match");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
        let (cursor, _) = settled_names(&mut ws, PaneSide::Left);
        assert_eq!(cursor.as_deref(), Some("apricot"));

        clock.advance(std::time::Duration::from_secs(1));
        ws.open_in_new_tab().expect("open");
        assert_eq!(side_path(&ws, PaneSide::Left), vp("/a/apricot"));
    }

    /// workspace-session: open-in-other-pane mounts when source cursor is on archive.
    #[test]
    fn open_in_other_pane_enters_archive_under_source_cursor() {
        let member_name = "inside.txt";
        let zip_bytes = fixture_zip_with_member(member_name, b"payload");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/backup.zip", zip_bytes)
            .dir("/other")
            .build();
        let mut ws = workspace(vfs, "/data", "/other");
        cursor_to_row_named(&mut ws, PaneSide::Left, "backup.zip");

        ws.open_in_other_pane(PaneSide::Right)
            .expect("open-in-other-pane on zip must succeed");
        wait_tab_complete(&ws, PaneSide::Right);

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data"),
            "source pane must stay put"
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/data/backup.zip")
        );
        let names: Vec<String> = ws
            .column(PaneSide::Right)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec![member_name.to_owned()]);
    }

    #[test]
    fn open_in_other_pane_uses_the_source_side_cursor_and_targets_the_named_pane() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/sub").dir("/b").build();
        let mut ws = workspace(vfs, "/a", "/b");
        let sub_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("sub at index 0");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(sub_id));

        // target_side = Right => source = Right.other() = Left.
        ws.open_in_other_pane(PaneSide::Right)
            .expect("must succeed");
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a/sub"),
            "the right pane must open the LEFT pane's cursor target"
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a"),
            "the source pane itself must be untouched"
        );
    }

    #[test]
    fn history_back_returns_to_the_previous_directory_with_forward_populated() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.navigate(PaneSide::Left, vp("/b"))
            .expect("navigate to /b");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/b")
        );

        ws.history_back().expect("history back must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
        assert_eq!(
            ws.column(PaneSide::Left).active().history().forward(),
            &[quickthorn_api::PaneRoute::file("/b")]
        );
    }

    #[test]
    fn navigating_after_going_back_clears_the_forward_stack() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").dir("/c").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.navigate(PaneSide::Left, vp("/b"))
            .expect("navigate to /b");
        ws.history_back().expect("back to /a");
        assert!(!ws
            .column(PaneSide::Left)
            .active()
            .history()
            .forward()
            .is_empty());

        ws.navigate(PaneSide::Left, vp("/c"))
            .expect("navigate to /c");
        assert!(
            ws.column(PaneSide::Left)
                .active()
                .history()
                .forward()
                .is_empty(),
            "a fresh navigation after going back must clear the forward stack"
        );
    }

    #[test]
    fn history_back_and_forward_are_no_ops_on_empty_stacks() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.history_back()
            .expect("back on empty stack must not error");
        ws.history_forward()
            .expect("forward on empty stack must not error");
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
    fn quick_filter_narrows_the_active_tabs_window_without_replacing_the_session() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/skip.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let generation_before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation();

        ws.quick_filter("keep").expect("quick filter must succeed");

        let tab = ws.column(PaneSide::Left).active();
        assert!(
            tab.file().expect("file fixture").session().generation() > generation_before,
            "set_filter must still bump generation"
        );
        let window = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10);
        assert_eq!(window.total, 1);
        assert_eq!(window.rows[0].name, "keep.txt");
    }

    #[test]
    fn set_sort_re_orders_the_active_tabs_window() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 5)
            .file("/a/zzz.txt", 500)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.set_sort(SortKey::Size, SortDirection::Desc)
            .expect("sort file fixture");

        let names: Vec<String> = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["zzz.txt".to_owned(), "aaa.txt".to_owned()]);
    }

    /// `view.sort`'s handler-facing entry point: an explicit direction is
    /// absolute and must really reorder the window — asserting the row
    /// order itself, not merely that the call returned `Ok`.
    #[test]
    fn apply_sort_with_explicit_direction_reorders_the_window() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 5)
            .file("/a/zzz.txt", 500)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.apply_sort(
            quickthorn_api::SortKey::Size,
            Some(quickthorn_api::SortDirection::Desc),
        )
        .expect("apply_sort must succeed");

        let names: Vec<String> = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names, vec!["zzz.txt".to_owned(), "aaa.txt".to_owned()]);
    }

    #[test]
    fn apply_sort_without_direction_defaults_ascending_on_a_new_key() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("apply_sort must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (SortKey::Size, SortDirection::Asc)
        );
    }

    /// TC's "click the same column header again to reverse" behavior.
    #[test]
    fn apply_sort_without_direction_toggles_on_a_repeated_key() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("first sort");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort()
                .1,
            SortDirection::Asc
        );

        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("second sort");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort()
                .1,
            SortDirection::Desc,
            "repeating the same key with no explicit direction must toggle"
        );

        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("third sort");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort()
                .1,
            SortDirection::Asc,
            "toggling twice must return to ascending"
        );
    }

    #[test]
    fn apply_sort_without_direction_on_a_different_key_resets_to_ascending() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("first sort");
        ws.apply_sort(quickthorn_api::SortKey::Size, None)
            .expect("toggled to desc");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (SortKey::Size, SortDirection::Desc)
        );

        ws.apply_sort(quickthorn_api::SortKey::Mtime, None)
            .expect("switch to a new key");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (SortKey::Mtime, SortDirection::Asc),
            "a genuinely new key must not inherit the old key's toggled direction"
        );
    }

    // -- Task 5.3: panel.toggle_hidden ------------------------------------

    /// listing-engine spec: `Workspace::toggle_hidden` must genuinely flip
    /// what the active tab's session lists (observable through the ordinary
    /// window query), and bump generation the same way `set_filter`/
    /// `set_sort` do — this is what proves it is not a stub-with-success.
    #[test]
    fn toggle_hidden_reveals_hidden_entries_and_bumps_generation() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/visible.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let generation_before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation();
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            1,
            "hidden entry must be excluded before the toggle"
        );

        ws.toggle_hidden().expect("toggle_hidden must succeed");

        let tab = ws.column(PaneSide::Left).active();
        assert!(
            tab.file().expect("file fixture").session().generation() > generation_before,
            "toggle_hidden must bump generation like set_filter/set_sort"
        );
        let window = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10);
        assert_eq!(window.total, 2);
        let mut names: Vec<String> = window.rows.into_iter().map(|r| r.name).collect();
        names.sort();
        assert_eq!(names, vec![".secret".to_owned(), "visible.txt".to_owned()]);
    }

    /// Trap C, first half (spec-pinned: "preserve the cursor's entry when
    /// that entry is still visible"): a toggle that does not remove the
    /// cursor's own entry from the view must leave the cursor exactly where
    /// it was.
    #[test]
    fn toggle_hidden_preserves_the_cursor_when_its_entry_stays_visible() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let keep_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .matching_view_ids("keep.txt")
            .into_iter()
            .next()
            .expect("keep.txt must resolve to an id");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(keep_id));

        ws.toggle_hidden().expect("toggle_hidden must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            Some(keep_id),
            "the cursor's entry stayed visible, so it must be preserved"
        );
    }

    /// Trap C, second half — this unit's own call, since the spec only pins
    /// the "stays visible" half: a toggle that removes the cursor's OWN
    /// entry from the view clears the cursor deterministically rather than
    /// leaving it pointing at an entry no longer in the view. This mirrors
    /// the "no stale survivor" discipline `Tab::sync_enumeration_epoch`
    /// already applies on a `Rescan`, chosen over silently letting
    /// `cursor_view_index`/the wire `cursor_index` report absent (the
    /// existing re-filter precedent) because a toggle is a deliberate,
    /// user-initiated view-shape change, not incidental narrowing.
    #[test]
    fn toggle_hidden_clears_the_cursor_when_its_entry_leaves_the_view() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.toggle_hidden().expect("show hidden entries first");
        let secret_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .matching_view_ids(".secret")
            .into_iter()
            .next()
            .expect(".secret must resolve to an id while shown");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(secret_id));
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            Some(secret_id)
        );

        ws.toggle_hidden().expect("hide hidden entries again");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            None,
            "the cursor's own entry left the view, so it must be cleared, not left dangling"
        );
    }

    /// Independent-review fix-round finding (Important): clearing the cursor
    /// with a bare `tab.file_mut().expect("file fixture").set_cursor(None)` skipped the two side effects every
    /// other cursor change performs via
    /// [`Workspace::land_cursor_at`](super::cursor) — `sync_quick_view` and
    /// `mark_session_dirty` (`find.rs` states the rule at its own direct
    /// `set_cursor`). Consequence, reproduced here: quick view keeps
    /// previewing a file that just disappeared from the pane.
    ///
    /// The `path()` assertion before the toggle is what stops this from
    /// being vacuous — it proves the overlay really was open on the hidden
    /// entry, so `is_none()` afterwards can only mean the sync ran.
    #[test]
    fn toggle_hidden_that_clears_the_cursor_drops_the_stale_quick_view_preview() {
        const HIDDEN: &str = "/a/.secret";
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .hidden_file(HIDDEN, 8)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.toggle_hidden().expect("show hidden entries first");
        let secret_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .matching_view_ids(".secret")
            .into_iter()
            .next()
            .expect(".secret must resolve to an id while shown");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(secret_id));
        ws.toggle_quick_view().expect("enable quick view");
        assert_eq!(
            ws.quick_view_session()
                .expect("quick view must be previewing the hidden cursor entry")
                .path(),
            &vp(HIDDEN),
            "without a live preview on the entry the toggle is about to hide, \
             this test would prove nothing"
        );

        ws.toggle_hidden().expect("hide hidden entries again");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            None,
            "precondition: this toggle must be the cursor-clearing case"
        );
        assert!(
            ws.quick_view_session().is_none(),
            "the previewed entry left the view with the cursor, so quick view \
             must not keep previewing a file the pane no longer lists: still \
             on {:?}",
            ws.quick_view_session().map(|s| s.path().display())
        );
        let err = ws
            .query_quick_view_text_window(0, 5)
            .expect_err("a dropped preview must refuse window queries");
        assert!(
            matches!(err, CoreError::NoViewerSession),
            "expected NoViewerSession, got {err:?}"
        );
    }

    /// The contrast half: syncing quick view on a toggle must not be read as
    /// "tear the overlay down on every toggle". When the cursor's entry
    /// survives, the preview must survive with it, still pointed at the same
    /// file.
    #[test]
    fn toggle_hidden_keeps_the_quick_view_preview_when_the_cursor_survives() {
        const KEEP: &str = "/a/keep.txt";
        let content = "keep-me\n";
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file_with_content(KEEP, content)
            .hidden_file("/a/.secret", 8)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let keep_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .matching_view_ids("keep.txt")
            .into_iter()
            .next()
            .expect("keep.txt must resolve to an id");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(keep_id));
        ws.toggle_quick_view().expect("enable quick view");

        ws.toggle_hidden().expect("reveal hidden entries");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            Some(keep_id),
            "precondition: this toggle must be the cursor-surviving case"
        );
        assert_eq!(
            ws.quick_view_session()
                .expect("the surviving cursor must keep its preview")
                .path(),
            &vp(KEEP)
        );
        let window = ws
            .query_quick_view_text_window(0, 5)
            .expect("the surviving preview must still answer window queries");
        assert_eq!(window.lines[0].text, content.trim_end());
    }

    /// The second missing side effect: the cursor is persisted
    /// (`capture_tab`'s `cursor_name`), so clearing it without
    /// `mark_session_dirty` leaves the saved session naming an entry the
    /// pane no longer lists — and `Drop`'s flush is conditional on the dirty
    /// flag, so nothing later rescues it.
    ///
    /// The store is written once with the cursor ON the hidden entry, so a
    /// missing `mark_session_dirty` is observable as that stale name
    /// surviving the reload rather than as an absent file.
    #[test]
    fn toggle_hidden_that_clears_the_cursor_marks_the_session_dirty() {
        use crate::session_store::SessionStore;

        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .hidden_file("/a/.secret", 8)
            .build();
        let dir = tempfile::tempdir().expect("tempdir");
        let store_path = dir.path().join("session.toml");

        {
            let mut ws = workspace(vfs, "/a", "/a");
            ws.set_session_store(SessionStore::at(&store_path));
            ws.toggle_hidden().expect("show hidden entries first");
            let secret_id = ws
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .matching_view_ids(".secret")
                .into_iter()
                .next()
                .expect(".secret must resolve to an id while shown");
            ws.column_mut(PaneSide::Left)
                .active_mut()
                .file_mut()
                .expect("file fixture")
                .set_cursor(Some(secret_id));
            ws.flush_session().expect("seed the store with that cursor");
            assert_eq!(
                SessionStore::at(&store_path)
                    .load()
                    .expect("seed reload")
                    .left
                    .tabs[0]
                    .cursor_name
                    .as_deref(),
                Some(".secret"),
                "precondition: the saved session must name the hidden entry"
            );

            ws.toggle_hidden().expect("hide hidden entries again");
            // Drop flushes only when the session is dirty — which is exactly
            // the side effect under test.
        }

        assert_eq!(
            SessionStore::at(&store_path)
                .load()
                .expect("reload after drop")
                .left
                .tabs[0]
                .cursor_name,
            None,
            "clearing the cursor must mark the session dirty, or the saved \
             session keeps naming an entry the pane no longer lists"
        );
    }

    #[test]
    fn match_other_pane_navigates_inactive_pane_without_switching_focus() {
        let vfs = FakeVfs::builder()
            .dir("/work/src")
            .file("/work/src/main.rs", 10)
            .dir("/tmp")
            .build();
        let mut ws = workspace(vfs, "/work/src", "/tmp");
        assert_eq!(ws.active_side(), PaneSide::Left);

        ws.match_other_pane().expect("nav.match_other_pane");
        wait_tab_complete(&ws, PaneSide::Right);

        assert_eq!(
            ws.active_side(),
            PaneSide::Left,
            "focus must stay on left pane"
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("right file")
                .path(),
            &vp("/work/src")
        );
    }

    #[test]
    fn match_other_pane_preserves_archive_route_and_find_overlay_underlying_folder() {
        // Archive route
        let zip_bytes = fixture_zip_with_member("inside.txt", b"payload");
        let vfs = FakeVfs::builder()
            .dir("/data")
            .file_with_content("/data/backup.zip", zip_bytes)
            .dir("/other")
            .build();
        let mut ws = workspace(vfs, "/data", "/other");
        cursor_to_row_named(&mut ws, PaneSide::Left, "backup.zip");
        ws.enter().expect("enter zip in left pane");
        wait_tab_complete(&ws, PaneSide::Left);
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("left")
                .path(),
            &vp("/data/backup.zip")
        );

        ws.match_other_pane()
            .expect("match archive route to right pane");
        wait_tab_complete(&ws, PaneSide::Right);
        assert_eq!(ws.active_side(), PaneSide::Left);
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("right")
                .path(),
            &vp("/data/backup.zip")
        );

        // Find overlay on active pane: inactive pane receives underlying folder route.
        let find_vfs = FakeVfs::builder()
            .dir("/proj/src")
            .file("/proj/src/lib.rs", 5)
            .dir("/elsewhere")
            .build();
        let mut fws = workspace(find_vfs, "/proj/src", "/elsewhere");
        let registry = crate::workspace::commands::build_registry().expect("registry");
        registry
            .dispatch(
                &mut fws,
                "find.start",
                serde_json::json!({ "name": "*.rs" }),
            )
            .expect("start find");
        let deadline = Instant::now() + Duration::from_secs(5);
        while fws.find_session().is_some_and(|s| !s.is_complete()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        registry
            .dispatch(&mut fws, "find.feed_to_listbox", serde_json::Value::Null)
            .expect("feed find results to active pane");
        assert!(fws.active_tab_in_find_mode());

        fws.match_other_pane()
            .expect("match underlying folder from find overlay");
        wait_tab_complete(&fws, PaneSide::Right);
        assert_eq!(fws.active_side(), PaneSide::Left);
        assert_eq!(
            fws.column(PaneSide::Right)
                .active()
                .file()
                .expect("right")
                .path(),
            &vp("/proj/src")
        );
    }
}
