//! `impl Workspace`: retained space-usage scan lifecycle, open-listing/watch
//! wiring, and `UsageWindow` decoration (`openspec/changes/space-usage`).

use std::sync::Arc;
use std::time::Duration;

use quickthorn_api::{PaneSide, Row, UsageWindow};
use quickthorn_vfs::{ProviderKind, VPath, VfsName};

use crate::error::{CoreError, Result};
use crate::listing::KnownDirSizeLookup;
use crate::listing_deadline::{classify_listing_budget, ListingBudgetClass};
use crate::session::ListingSession;
use crate::usage::{UsageScan, MAX_DIR_RECORDS};

use super::project_places_runtime::UsageWatchHook;
use super::tab::TabId;
use super::Workspace;

impl Workspace {
    /// `select.calculate_all_dir_sizes` (`Alt+Shift+Enter`): start a workspace
    /// space-usage scan rooted at the active tab's local folder, rescan in
    /// place if the active folder is already inside the retained tree, or
    /// replace this pane's scan if outside both trees.
    ///
    /// Returns immediately without waiting on any provider listing, and leaves
    /// selection marks, cursor, and sort order untouched.
    ///
    /// # Errors
    /// [`CoreError::SpaceUsageUnsupported`] when the active tab shows find
    /// results, is unavailable or a catalogue route, or is served by a
    /// non-local provider (SFTP, SMB, archive, virtual).
    pub fn calculate_all_dir_sizes(&mut self) -> Result<()> {
        self.calculate_all_dir_sizes_with_limit(MAX_DIR_RECORDS)
    }

    pub(crate) fn calculate_all_dir_sizes_with_limit(
        &mut self,
        max_dir_records: usize,
    ) -> Result<()> {
        if self.active_tab_in_find_mode() {
            return Err(CoreError::SpaceUsageUnsupported);
        }
        let folder = {
            let tab = self.active_tab();
            let file = tab.file().map_err(|_| CoreError::SpaceUsageUnsupported)?;
            if matches!(
                tab.route(),
                quickthorn_api::PaneRoute::File {
                    remote: Some(_),
                    ..
                }
            ) {
                return Err(CoreError::SpaceUsageUnsupported);
            }
            file.path().clone()
        };
        let (provider, relative) = self
            .mounts
            .resolve(&folder)
            .map_err(|_| CoreError::SpaceUsageUnsupported)?;
        if provider.kind() != ProviderKind::Local {
            return Err(CoreError::SpaceUsageUnsupported);
        }
        let locations = self.cached_drive_locations();
        if classify_listing_budget(provider.kind(), &folder, &locations)
            != ListingBudgetClass::Local
        {
            return Err(CoreError::SpaceUsageUnsupported);
        }

        // If a retained scan already covers this folder, rescan just this
        // subtree in place (unless the folder lost retained detail under the
        // record cap, in which case fall through to replace rooted here).
        if let Some((_, existing)) = self.scan_for(&folder) {
            if existing.rescan_subtree(&folder) {
                return Ok(());
            }
        }

        let side = self.active_side();
        let other = side.other();
        let visible = self.column(other).active();
        // Both views can initially share one root. When its owner moves on,
        // keep the scan under the pane still displaying it (also after swap).
        if self
            .usage_listings
            .get(&visible.id())
            .is_some_and(|r| r.0 == side)
            && self.pane_layout(visible) == quickthorn_api::PaneViewMode::SpaceUsage
        {
            self.detach_usage_scan(other);
            if let Some(shared) = self.usage.remove(&side) {
                self.usage.insert(other, shared);
                for (owner, _, _) in self.usage_listings.values_mut() {
                    *owner = other;
                }
            }
        } else {
            self.detach_usage_scan(side);
        }

        // Enable Unix cross-volume (`dev`) exclusion only for real OS-backed
        // local providers; Windows reports mount points/junctions as symlinks,
        // and in-memory `FakeVfs` uses per-node identities rather than `dev`.
        let check_cross_volume = cfg!(unix) && provider.to_os_path(&relative).is_ok();
        let scan = UsageScan::start_with_events(
            provider,
            folder,
            relative,
            check_cross_volume,
            max_dir_records,
            Arc::clone(&self.clock),
            Some(self.bus.global_sender()),
        );
        self.usage.insert(side, scan);
        self.refresh_usage_listings();
        Ok(())
    }

    // Only rewire tabs whose coverage changed. In particular, never clear or
    // reapply sizes on an unrelated tree while its workers are still running.
    fn refresh_usage_listings(&mut self) {
        let mut to_register: Vec<(TabId, VPath, crate::session::DirectorySizeHandle)> = Vec::new();
        for side in [PaneSide::Left, PaneSide::Right] {
            for tab in self.column(side).tabs() {
                if matches!(
                    tab.route(),
                    quickthorn_api::PaneRoute::File {
                        remote: Some(_),
                        ..
                    }
                ) {
                    continue;
                }
                let Ok(file) = tab.file() else {
                    continue;
                };
                let path = file.path();
                let owner = self.scan_for(path).map(|(owner, _)| owner);
                if self.usage_listings.get(&tab.id()).map(|r| r.0) == owner {
                    continue;
                }
                file.session()
                    .set_known_dir_size(self.known_dir_size_for(path));
                if owner.is_some() {
                    to_register.push((
                        tab.id(),
                        path.clone(),
                        file.session().directory_size_handle(),
                    ));
                }
            }
        }
        for (tab_id, tab_path, handle) in to_register {
            self.register_tab_usage_handle(tab_id, &tab_path, handle);
        }
        self.arm_project_watches();
    }

    /// Clear the tree being viewed, or this pane's retained tree if away.
    pub fn clear_dir_sizes(&mut self) -> Result<()> {
        let side = self
            .active_tab()
            .file()
            .ok()
            .and_then(|file| self.scan_for(file.path()))
            .map_or(self.active_side(), |(owner, _)| owner);
        if self.usage.contains_key(&side) {
            self.detach_usage_scan(side);
            self.refresh_usage_listings();
        }
        Ok(())
    }

    pub fn has_usage_scan(&self) -> bool {
        !self.usage.is_empty()
    }

    /// Record count and limit for the visible scan.
    pub fn usage_record_stats(&self) -> Option<(usize, usize)> {
        let (_, scan) = self.scan_for(self.active_tab().file().ok()?.path())?;
        Some((scan.record_count(), MAX_DIR_RECORDS))
    }

    /// Wait for both roots within one timeout, regardless of pane focus.
    pub fn wait_usage_settled(&self, timeout: Duration) -> bool {
        let start = std::time::Instant::now();
        self.usage
            .values()
            .all(|scan| scan.wait_until_settled(timeout.saturating_sub(start.elapsed())))
    }

    pub(super) fn cancel_usage_on_drop(&mut self) {
        self.usage_listings.clear();
        for (_, scan) in self.usage.drain() {
            scan.cancel();
        }
    }

    fn detach_usage_scan(&mut self, side: PaneSide) {
        let Some(scan) = self.usage.remove(&side) else {
            return;
        };
        for pane in [PaneSide::Left, PaneSide::Right] {
            for tab in self.column(pane).tabs() {
                if self
                    .usage_listings
                    .get(&tab.id())
                    .is_some_and(|r| r.0 == side)
                {
                    if let Ok(file) = tab.file() {
                        file.session().set_known_dir_size(None);
                    }
                }
            }
        }
        self.usage_listings.retain(|_, r| r.0 != side);
        scan.cancel_and_clear_all_listings();
    }

    // A parent may be scanned after a child, or a capped subtree rescanned
    // separately. Prefer the narrower root consistently for reads and writes.
    fn scan_for(&self, folder: &VPath) -> Option<(PaneSide, &Arc<UsageScan>)> {
        let (&side, scan) = self
            .usage
            .iter()
            .filter(|(_, scan)| scan.covers_logical(folder))
            .max_by_key(|(_, scan)| scan.root_depth())?;
        self.is_local_folder_for_usage(folder)
            .then_some((side, scan))
    }

    pub(super) fn usage_covers(&self, folder: &VPath) -> bool {
        self.scan_for(folder).is_some()
    }

    fn is_local_folder_for_usage(&self, folder: &VPath) -> bool {
        let Ok((provider, _)) = self.mounts.resolve(folder) else {
            return false;
        };
        if provider.kind() != ProviderKind::Local {
            return false;
        }
        let locations = self.cached_drive_locations();
        classify_listing_budget(provider.kind(), folder, &locations) == ListingBudgetClass::Local
    }

    /// Build an insert-time `known_dir_size` lookup for `folder` if and only if
    /// an active space-usage scan covers that local folder. Returns `None`
    /// immediately with zero work when idle.
    pub(super) fn known_dir_size_for(&self, folder: &VPath) -> Option<KnownDirSizeLookup> {
        let (_, scan) = self.scan_for(folder)?;
        self.bump_usage_lookup();
        let scan = Arc::clone(scan);
        let folder = folder.clone();
        #[cfg(test)]
        let counter = Arc::clone(&self.usage_lookup_count);
        Some(Arc::new(move |name: &VfsName| {
            #[cfg(test)]
            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            scan.known_child_size(&folder, name)
        }))
    }

    /// Optional pre-patch watch hook for `arm_project_watches`. Returns `None`
    /// immediately with zero allocation when idle.
    pub(super) fn usage_watch_hook(&self) -> Option<UsageWatchHook> {
        if !self.has_usage_scan() {
            return None;
        }
        let scans: Vec<_> = self.usage.values().cloned().collect();
        let mounts = self.mounts.clone();
        #[cfg(test)]
        let counter = Arc::clone(&self.usage_lookup_count);
        Some(Arc::new(
            move |folder: &VPath, events: &[quickthorn_vfs::WatchEvent]| {
                #[cfg(test)]
                counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if mounts
                    .resolve(folder)
                    .is_ok_and(|(provider, _)| provider.kind() == ProviderKind::Local)
                {
                    for scan in &scans {
                        if scan.covers_logical(folder) {
                            scan.on_watch_batch(folder, events);
                        }
                    }
                }
            },
        ))
    }

    /// Register `tab`'s open listing on the active scan if covered. No-op when
    /// idle.
    pub(super) fn register_tab_usage(
        &mut self,
        tab: TabId,
        folder: &VPath,
        session: &ListingSession,
    ) {
        self.register_tab_usage_handle(tab, folder, session.directory_size_handle());
    }

    fn register_tab_usage_handle(
        &mut self,
        tab: TabId,
        folder: &VPath,
        handle: crate::session::DirectorySizeHandle,
    ) {
        let Some((owner, scan)) = self.scan_for(folder) else {
            return;
        };
        let scan = Arc::clone(scan);
        self.unregister_tab_usage(tab);
        let token = scan.register_listing(folder.clone(), handle);
        self.usage_listings
            .insert(tab, (owner, folder.clone(), token));
    }

    /// Unregister `tab` from the active scan if it was registered. No-op when
    /// idle.
    pub(super) fn unregister_tab_usage(&mut self, tab: TabId) {
        let Some((owner, folder, token)) = self.usage_listings.remove(&tab) else {
            return;
        };
        if let Some(scan) = self.usage.get(&owner) {
            scan.unregister_listing(&folder, token);
        }
    }

    /// Build the [`UsageWindow`] decoration for `folder` and `rows` if covered.
    /// Caller checks `self.has_usage_scan()` first so idle queries do zero work.
    pub(super) fn usage_window_for(&self, folder: &VPath, rows: &[Row]) -> Option<UsageWindow> {
        let (_, scan) = self.scan_for(folder)?;
        self.bump_usage_lookup();
        scan.build_usage_window(folder, rows)
    }

    #[inline]
    fn bump_usage_lookup(&self) {
        #[cfg(test)]
        self.usage_lookup_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn usage_lookup_count(&self) -> usize {
        self.usage_lookup_count
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    pub(crate) fn mark_usage_stale_for_test(&self, logical_path: &VPath) {
        if let Some((_, scan)) = self.scan_for(logical_path) {
            scan.mark_stale_for_test(logical_path);
        }
    }
}

#[cfg(test)]
mod tests_3_1 {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use quickthorn_api::{ApiErrorKind, PaneRoute, PaneSide, Query, QueryResult, UnavailableCause};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{
        ListOptions, ListingStream, Metadata, MountTable, ProviderKind, VPath, VfsProvider,
        WriteOptions,
    };
    use serde_json::json;

    use crate::command::Category;
    use crate::error::CoreError;
    use crate::listing::{SortDirection, SortKey};
    use crate::workspace::commands::build_registry;
    use crate::workspace::Workspace;

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid vpath")
    }

    fn wait_listing_complete(ws: &mut Workspace, side: PaneSide) {
        let tab = ws.column(side).active().id();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(win) = ws.query_list_window(tab, 0, 200) {
                if win.complete {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("listing did not complete in time");
    }

    fn write_bytes(vfs: &FakeVfs, path: &VPath, len: usize) {
        let mut handle = vfs
            .write(path, WriteOptions::default())
            .expect("open write");
        handle.write_all(&vec![0u8; len]).expect("write bytes");
        handle.finish().expect("finish");
    }

    #[test]
    fn commands_are_registered_with_expected_metadata_and_palette_only_clear() {
        let registry = build_registry().expect("registry");
        let calc = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "select.calculate_all_dir_sizes")
            .expect("select.calculate_all_dir_sizes must be registered");
        assert_eq!(calc.category, Category::Selection);
        assert_eq!(calc.default_binding, Some("Alt+Shift+Enter"));

        let clear = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "select.clear_dir_sizes")
            .expect("select.clear_dir_sizes must be registered");
        assert_eq!(clear.category, Category::Selection);
        assert_eq!(clear.default_binding, None);
    }

    #[test]
    fn dual_pane_usage_rescan_and_clear_are_independent() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/a")
                .file("/r/a/f.bin", 1_000)
                .dir("/r/b")
                .file("/r/b/g.bin", 2_000)
                .dir("/other")
                .dir("/other/x")
                .file("/other/x/h.bin", 500)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&vfs) as _);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/other")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);
        wait_listing_complete(&mut ws, PaneSide::Right);

        let registry = build_registry().expect("registry");
        registry
            .dispatch(&mut ws, "select.calculate_all_dir_sizes", json!(null))
            .expect("start scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        let left_tab = ws.column(PaneSide::Left).active().id();
        let win = ws.query_list_window(left_tab, 0, 50).expect("window");
        let usage = win.usage.expect("usage decoration at /r");
        assert_eq!(usage.folder.bytes, 3_000);

        // Grow /r/a/f.bin by 100 bytes and rescan in place from /r/a.
        write_bytes(&vfs, &vp("/r/a/f.bin"), 1_100);
        ws.navigate(PaneSide::Left, vp("/r/a")).expect("nav /r/a");
        wait_listing_complete(&mut ws, PaneSide::Left);
        registry
            .dispatch(&mut ws, "select.calculate_all_dir_sizes", json!(null))
            .expect("rescan /r/a");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        ws.navigate(PaneSide::Left, vp("/r")).expect("nav /r");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let win_after_rescan = ws.query_list_window(left_tab, 0, 50).expect("window");
        let usage_after_rescan = win_after_rescan.usage.expect("usage at /r");
        assert_eq!(usage_after_rescan.folder.bytes, 3_100);

        // Scanning /other in the other pane must preserve /r.
        ws.set_active_side(PaneSide::Right);
        registry
            .dispatch(&mut ws, "select.calculate_all_dir_sizes", json!(null))
            .expect("start /other");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        let right_tab = ws.column(PaneSide::Right).active().id();
        let win_other = ws.query_list_window(right_tab, 0, 50).expect("window");
        assert_eq!(
            win_other.usage.as_ref().expect("usage /other").folder.bytes,
            500
        );
        let win_old = ws.query_list_window(left_tab, 0, 50).expect("window");
        assert_eq!(
            win_old.usage.expect("left scan retained").folder.bytes,
            3_100
        );
        assert!(win_old
            .rows
            .iter()
            .any(|r| r.name == "a" && r.dir_size_computed && r.size == 1_100));

        // Clearing forgets the scan and removes decoration.
        registry
            .dispatch(&mut ws, "select.clear_dir_sizes", json!(null))
            .expect("clear");
        let win_cleared = ws.query_list_window(right_tab, 0, 50).expect("window");
        assert!(win_cleared.usage.is_none());
        let row_x = win_cleared
            .rows
            .iter()
            .find(|r| r.name == "x")
            .expect("row x");
        assert!(!row_x.dir_size_computed);
        let left = ws.query_list_window(left_tab, 0, 50).unwrap();
        assert_eq!(left.usage.unwrap().folder.bytes, 3_100);
        assert!(left
            .rows
            .iter()
            .any(|r| r.name == "a" && r.dir_size_computed));

        ws.set_active_side(PaneSide::Left);
        ws.navigate(PaneSide::Left, vp("/other")).unwrap();
        ws.calculate_all_dir_sizes().unwrap();
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));
        ws.navigate(PaneSide::Left, vp("/r")).unwrap();
        assert!(ws
            .query_list_window(left_tab, 0, 50)
            .unwrap()
            .usage
            .is_none());
    }

    #[test]
    fn dual_pane_usage_shares_covered_folders_and_reattaches_after_clear() {
        let vfs = FakeVfs::builder()
            .dir("/r")
            .dir("/r/a")
            .dir("/r/a/b")
            .file("/r/a/b/data", 27)
            .build()
            .with_kind(ProviderKind::Local);
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::new(vfs));
        let mut ws = Workspace::new(mounts, vp("/r/a"), vp("/r")).unwrap();
        let left = ws.column(PaneSide::Left).active().id();
        for side in [PaneSide::Left, PaneSide::Right] {
            wait_listing_complete(&mut ws, side);
            ws.set_active_side(side);
            ws.set_pane_layout(quickthorn_api::PaneViewMode::SpaceUsage)
                .unwrap();
            assert!(ws.wait_usage_settled(Duration::from_secs(5)));
        }
        // A later scan of the parent must not also write the child's listing.
        assert_eq!(ws.usage_listings[&left].0, PaneSide::Left);
        ws.set_active_side(PaneSide::Left);
        ws.clear_dir_sizes().unwrap();
        assert_eq!(ws.usage_listings[&left].0, PaneSide::Right);
        let window = ws.query_list_window(left, 0, 20).unwrap();
        assert_eq!(window.usage.unwrap().folder.bytes, 27);
        assert!(window
            .rows
            .iter()
            .any(|r| r.name == "b" && r.dir_size_computed));
        ws.set_pane_layout(quickthorn_api::PaneViewMode::SpaceUsage)
            .unwrap();
        assert_eq!(ws.usage.len(), 1);
    }

    #[test]
    fn dual_pane_usage_keeps_the_shared_tree_when_its_owner_moves_away() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/first", 11)
            .dir("/b")
            .file("/b/second", 22)
            .build()
            .with_kind(ProviderKind::Local);
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::new(vfs));
        let mut ws = Workspace::new(mounts, vp("/a"), vp("/a")).unwrap();
        let usage = quickthorn_api::PaneViewMode::SpaceUsage;
        for side in [PaneSide::Left, PaneSide::Right] {
            ws.set_active_side(side);
            ws.set_pane_layout(usage).unwrap();
        }
        assert_eq!(ws.usage.len(), 1);
        ws.set_active_side(PaneSide::Left);
        ws.navigate(PaneSide::Left, vp("/b")).unwrap();
        ws.set_pane_layout(usage).unwrap();
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));
        for (side, bytes) in [(PaneSide::Left, 22), (PaneSide::Right, 11)] {
            let tab = ws.column(side).active().id();
            let window = ws.query_list_window(tab, 0, 20).unwrap();
            assert_eq!(window.view_mode, usage);
            assert_eq!(window.usage.unwrap().folder.bytes, bytes);
        }
    }

    #[test]
    fn selection_cursor_and_sort_are_unchanged_after_full_scan() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/alpha")
                .file("/r/alpha/a.bin", 5_000)
                .dir("/r/beta")
                .file("/r/beta/b.bin", 100)
                .file("/r/gamma.txt", 50)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), vfs);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        ws.set_sort(SortKey::Name, SortDirection::Asc)
            .expect("set sort");
        let tab = ws.column(PaneSide::Left).active().id();
        let before = ws.query_list_window(tab, 0, 20).expect("before");
        let idx_alpha = before.rows.iter().position(|r| r.name == "alpha").unwrap();
        let idx_beta = before.rows.iter().position(|r| r.name == "beta").unwrap();
        let idx_gamma = before
            .rows
            .iter()
            .position(|r| r.name == "gamma.txt")
            .unwrap();

        ws.cursor_to(idx_alpha as u64).expect("cursor alpha");
        ws.toggle_selection().expect("select alpha");
        ws.cursor_to(idx_beta as u64).expect("cursor beta");
        ws.toggle_selection().expect("select beta");
        ws.cursor_to(idx_gamma as u64).expect("cursor gamma");

        ws.calculate_all_dir_sizes().expect("scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        let after = ws.query_list_window(tab, 0, 20).expect("after");
        let selected_names: Vec<&str> = after
            .rows
            .iter()
            .filter(|r| r.selected)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(selected_names, vec!["alpha", "beta"]);
        let cursor_name = after.rows[after.cursor_index.unwrap() as usize]
            .name
            .as_str();
        assert_eq!(cursor_name, "gamma.txt");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .unwrap()
                .session()
                .sort(),
            (SortKey::Name, SortDirection::Asc)
        );
    }

    struct BlockingLocalVfs {
        inner: Arc<FakeVfs>,
        block_path: VPath,
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    impl VfsProvider for BlockingLocalVfs {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Local
        }
        fn capabilities(&self) -> quickthorn_vfs::Capabilities {
            self.inner.capabilities()
        }
        fn list(
            &self,
            path: &VPath,
            options: ListOptions,
        ) -> quickthorn_vfs::Result<ListingStream> {
            if *path == self.block_path {
                if let Some(tx) = self.entered_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
                if let Some(rx) = self.release_rx.lock().unwrap().take() {
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
            }
            self.inner.list(path, options)
        }
        fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<Metadata> {
            self.inner.metadata(path)
        }
    }

    #[test]
    fn command_returns_immediately_while_provider_blocks() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/fast")
                .file("/fast/other.bin", 321)
                .dir("/r")
                .dir("/r/slow")
                .file("/r/slow/f.bin", 123)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(BlockingLocalVfs {
            inner,
            block_path: vp("/r/slow"),
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
        });

        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), provider);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/fast")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        // Command must return immediately while /r/slow blocks on list().
        ws.calculate_all_dir_sizes().expect("start scan");
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker entered blocking /r/slow");

        // Window query must also return immediately without waiting for /r/slow.
        let tab = ws.column(PaneSide::Left).active().id();
        let win = ws.query_list_window(tab, 0, 20).expect("window");
        assert!(win.rows.iter().any(|r| r.name == "slow"));
        assert!(win.usage.is_some());

        // The second scan can finish and be cleared while the first is blocked.
        ws.set_active_side(PaneSide::Right);
        ws.calculate_all_dir_sizes().unwrap();
        assert!(ws.usage[&PaneSide::Right].wait_until_settled(Duration::from_secs(5)));
        let right = ws.column(PaneSide::Right).active().id();
        assert_eq!(
            ws.query_list_window(right, 0, 20)
                .unwrap()
                .usage
                .unwrap()
                .folder
                .bytes,
            321
        );
        assert!(!ws.wait_usage_settled(Duration::ZERO));
        ws.clear_dir_sizes().unwrap();
        let _ = release_tx.send(());
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));
        let left = ws.query_list_window(tab, 0, 20).unwrap();
        assert_eq!(left.usage.unwrap().folder.bytes, 123);
        assert!(left
            .rows
            .iter()
            .any(|r| r.name == "slow" && r.dir_size_computed));
    }

    #[test]
    fn refuses_non_local_providers_find_results_and_unavailable_tabs() {
        // 1. Virtual, SFTP, Archive providers are refused.
        for kind in [
            ProviderKind::Virtual,
            ProviderKind::Sftp,
            ProviderKind::Archive,
        ] {
            let vfs = Arc::new(FakeVfs::builder().dir("/r").build().with_kind(kind));
            let mut mounts = MountTable::new();
            mounts.mount(VPath::root(), vfs);
            let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
            let err = ws
                .calculate_all_dir_sizes()
                .expect_err("non-local provider must be refused");
            assert!(
                matches!(err, CoreError::SpaceUsageUnsupported),
                "got {err:?}"
            );
            assert_eq!(
                err.to_string(),
                "space usage is available on local disks only"
            );
            assert_eq!(
                quickthorn_api::ApiError::from(err).kind,
                ApiErrorKind::SpaceUsageUnsupported
            );
            assert!(!ws.has_usage_scan());
        }

        // 2. Catalogue and Unavailable routes are refused.
        let local = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .file("/r/a.txt", 10)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), local);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        ws.navigate_route(
            PaneSide::Left,
            PaneRoute::Unavailable {
                path: quickthorn_api::VPathRepr::from("/net/nas/share"),
                remote: Some(quickthorn_api::RemoteRouteIdentity::Smb {
                    host: "nas".into(),
                    share: "share".into(),
                    relative_path: String::new(),
                }),
                cause: UnavailableCause::DeliberateDisconnect,
                has_cached_context: false,
            },
        )
        .expect("unavailable route");
        assert!(matches!(
            ws.calculate_all_dir_sizes(),
            Err(CoreError::SpaceUsageUnsupported)
        ));
        assert!(!ws.has_usage_scan());

        ws.navigate_route(
            PaneSide::Left,
            PaneRoute::Network {
                view: quickthorn_api::NetworkRouteView::SavedConnected,
                cursor: None,
                filter: String::new(),
            },
        )
        .expect("catalogue route");
        assert!(matches!(
            ws.calculate_all_dir_sizes(),
            Err(CoreError::SpaceUsageUnsupported)
        ));
        assert!(!ws.has_usage_scan());

        // 3. Find-results overlay is refused.
        ws.navigate(PaneSide::Left, vp("/r")).expect("back to /r");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let registry = build_registry().expect("registry");
        let keymap = crate::default_keymap().expect("keymap");
        let _ = crate::handle_command(
            &mut ws,
            &registry,
            quickthorn_api::Command::Execute {
                id: "find.start".into(),
                args: json!({ "name": "*.txt" }),
                binding_chord: None,
            },
        )
        .expect("find.start");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(QueryResult::Find(res)) = crate::handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::Find { offset: 0, len: 10 },
            ) {
                if res.window.complete {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        registry
            .dispatch(&mut ws, "find.feed_to_listbox", json!(null))
            .expect("feed");
        assert!(matches!(
            ws.calculate_all_dir_sizes(),
            Err(CoreError::SpaceUsageUnsupported)
        ));
        assert!(!ws.has_usage_scan());
    }

    /// Regression for Group 3 review Finding 1: an in-place rescan of `/r/a`
    /// must immediately clear `dir_size_computed` not only for `a` in `/r`,
    /// but also for direct children shown in `/r/a` and any open descendant
    /// listing under `/r/a`, before the rescan finishes.
    #[test]
    fn rescan_clears_computed_flags_in_rescanned_folder_and_open_descendants_immediately() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/a")
                .dir("/r/a/x")
                .dir("/r/a/x/deep")
                .file("/r/a/x/deep/f.bin", 300)
                .dir("/r/a/y")
                .file("/r/a/y/g.bin", 700)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let gate_armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();

        struct ArmedGateVfs {
            inner: Arc<FakeVfs>,
            block_path: VPath,
            armed: Arc<std::sync::atomic::AtomicBool>,
            entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
            release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
        }
        impl VfsProvider for ArmedGateVfs {
            fn kind(&self) -> ProviderKind {
                ProviderKind::Local
            }
            fn capabilities(&self) -> quickthorn_vfs::Capabilities {
                self.inner.capabilities()
            }
            fn list(
                &self,
                path: &VPath,
                options: ListOptions,
            ) -> quickthorn_vfs::Result<ListingStream> {
                if *path == self.block_path && self.armed.load(std::sync::atomic::Ordering::SeqCst)
                {
                    if let Some(tx) = self.entered_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                    if let Some(rx) = self.release_rx.lock().unwrap().take() {
                        let _ = rx.recv_timeout(Duration::from_secs(5));
                    }
                }
                self.inner.list(path, options)
            }
            fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<Metadata> {
                self.inner.metadata(path)
            }
        }

        let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(ArmedGateVfs {
            inner,
            block_path: vp("/r/a"),
            armed: Arc::clone(&gate_armed),
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
        });
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), provider);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r/a")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);
        wait_listing_complete(&mut ws, PaneSide::Right);
        // Also open a second tab in the right pane on descendant `/r/a/x`.
        ws.new_tab(PaneSide::Right).expect("new tab");
        ws.navigate(PaneSide::Right, vp("/r/a/x"))
            .expect("nav /r/a/x");
        wait_listing_complete(&mut ws, PaneSide::Right);

        let left_tab = ws.column(PaneSide::Left).active().id();
        let right_a_tab = ws.column(PaneSide::Right).tabs()[0].id();
        let right_ax_tab = ws.column(PaneSide::Right).tabs()[1].id();

        // First scan completes cleanly and populates `dir_size_computed` on all three tabs.
        ws.calculate_all_dir_sizes().expect("initial scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));
        assert!(
            ws.query_list_window(left_tab, 0, 20)
                .unwrap()
                .rows
                .iter()
                .find(|r| r.name == "a")
                .unwrap()
                .dir_size_computed
        );
        assert!(
            ws.query_list_window(right_a_tab, 0, 20)
                .unwrap()
                .rows
                .iter()
                .find(|r| r.name == "x")
                .unwrap()
                .dir_size_computed
        );
        assert!(
            ws.query_list_window(right_ax_tab, 0, 20)
                .unwrap()
                .rows
                .iter()
                .find(|r| r.name == "deep")
                .unwrap()
                .dir_size_computed
        );

        // Arm the gate on `/r/a`, switch to `/r/a`, and start an in-place rescan.
        gate_armed.store(true, std::sync::atomic::Ordering::SeqCst);
        ws.activate_tab_by_id(right_a_tab).expect("activate /r/a");
        ws.calculate_all_dir_sizes().expect("rescan /r/a");
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker blocked on /r/a");

        // While `/r/a` is blocked mid-rescan, `dir_size_computed` must be false on
        // `/r`'s `a`, `/r/a`'s `x`/`y`, AND descendant `/r/a/x`'s `deep`.
        let w_left = ws.query_list_window(left_tab, 0, 20).unwrap();
        assert!(
            !w_left
                .rows
                .iter()
                .find(|r| r.name == "a")
                .unwrap()
                .dir_size_computed
        );
        let w_a = ws.query_list_window(right_a_tab, 0, 20).unwrap();
        for name in ["x", "y"] {
            assert!(
                !w_a.rows
                    .iter()
                    .find(|r| r.name == name)
                    .unwrap()
                    .dir_size_computed,
                "rescanned folder child `{name}` must clear dir_size_computed immediately"
            );
        }
        let w_ax = ws.query_list_window(right_ax_tab, 0, 20).unwrap();
        assert!(
            !w_ax
                .rows
                .iter()
                .find(|r| r.name == "deep")
                .unwrap()
                .dir_size_computed,
            "open descendant listing child `deep` must clear dir_size_computed immediately"
        );

        let _ = release_tx.send(());
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));
    }

    /// Regression for Group 3 review Finding 2: clearing an in-flight scan
    /// must cancel first and atomically drop buffered completions, clear
    /// `dir_size_computed`, and unregister open listings so no worker can
    /// turn `dir_size_computed` back on after `clear_dir_sizes` returns.
    #[test]
    fn clear_during_active_scan_never_lets_in_flight_completion_re_enable_computed_flag() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/fast")
                .file("/r/fast/f.bin", 500)
                .dir("/r/slow")
                .file("/r/slow/g.bin", 900)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(BlockingLocalVfs {
            inner,
            block_path: vp("/r/slow"),
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
        });
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), provider);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        ws.calculate_all_dir_sizes().expect("start scan");
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("worker blocked on /r/slow");
        // Give the other worker a moment to finish `/r/fast` and buffer its
        // completion in `pending_sizes` (within the 250 ms flush window).
        std::thread::sleep(Duration::from_millis(40));

        ws.clear_dir_sizes().expect("clear mid-scan");
        let _ = release_tx.send(());
        std::thread::sleep(Duration::from_millis(60));

        let tab = ws.column(PaneSide::Left).active().id();
        let win = ws.query_list_window(tab, 0, 20).expect("window");
        assert!(win.usage.is_none());
        for name in ["fast", "slow"] {
            let row = win.rows.iter().find(|r| r.name == name).unwrap();
            assert!(
                !row.dir_size_computed,
                "row `{name}` must stay dir_size_computed = false after clear"
            );
        }
    }
}

#[cfg(test)]
mod tests_3_2 {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use quickthorn_api::PaneSide;
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{
        ListOptions, ListingStream, Metadata, MountTable, ProviderKind, VPath, VfsProvider,
        WatchEvent, WatchEventKind, WriteOptions,
    };

    use crate::workspace::Workspace;

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid vpath")
    }

    fn wait_listing_complete(ws: &mut Workspace, side: PaneSide) {
        let tab = ws.column(side).active().id();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(win) = ws.query_list_window(tab, 0, 200) {
                if win.complete {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("listing did not complete in time");
    }

    struct CountingLocalVfs {
        inner: Arc<FakeVfs>,
        listed: Arc<Mutex<Vec<VPath>>>,
    }

    impl VfsProvider for CountingLocalVfs {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Local
        }
        fn capabilities(&self) -> quickthorn_vfs::Capabilities {
            self.inner.capabilities()
        }
        fn list(
            &self,
            path: &VPath,
            options: ListOptions,
        ) -> quickthorn_vfs::Result<ListingStream> {
            self.listed.lock().unwrap().push(path.clone());
            self.inner.list(path, options)
        }
        fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<Metadata> {
            self.inner.metadata(path)
        }
        fn watch(&self, path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::WatchStream> {
            self.inner.watch(path)
        }
    }

    #[test]
    fn drill_down_and_back_issues_zero_extra_provider_lists_and_seeds_done_totals() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/a")
                .dir("/r/a/x")
                .file("/r/a/x/f1.bin", 300)
                .dir("/r/a/y")
                .file("/r/a/y/f2.bin", 700)
                .dir("/r/b")
                .file("/r/b/f3.bin", 500)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let listed = Arc::new(Mutex::new(Vec::new()));
        let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(CountingLocalVfs {
            inner: Arc::clone(&inner),
            listed: Arc::clone(&listed),
        });
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), provider);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);
        // The right pane reads /r too; a late read would land in the cleared log.
        wait_listing_complete(&mut ws, PaneSide::Right);

        ws.calculate_all_dir_sizes().expect("start scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        // Reset provider list call log before drilling down and back.
        listed.lock().unwrap().clear();

        ws.navigate(PaneSide::Left, vp("/r/a")).expect("enter /r/a");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let tab = ws.column(PaneSide::Left).active().id();
        let win_a = ws.query_list_window(tab, 0, 50).expect("window /r/a");
        let row_x = win_a.rows.iter().find(|r| r.name == "x").expect("x");
        let row_y = win_a.rows.iter().find(|r| r.name == "y").expect("y");
        assert_eq!((row_x.size, row_x.dir_size_computed), (300, true));
        assert_eq!((row_y.size, row_y.dir_size_computed), (700, true));

        ws.navigate(PaneSide::Left, vp("/r")).expect("back to /r");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let win_r = ws.query_list_window(tab, 0, 50).expect("window /r");
        let row_a = win_r.rows.iter().find(|r| r.name == "a").expect("a");
        let row_b = win_r.rows.iter().find(|r| r.name == "b").expect("b");
        assert_eq!((row_a.size, row_a.dir_size_computed), (1_000, true));
        assert_eq!((row_b.size, row_b.dir_size_computed), (500, true));

        let calls = listed.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![vp("/r/a"), vp("/r")],
            "drill-down and back must not trigger any provider list beyond the pane's own listings"
        );
    }

    #[test]
    fn already_open_other_pane_tab_gets_sizes_and_watch_hook_when_scan_starts() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/a")
                .dir("/r/a/x")
                .file("/r/a/x/f1.bin", 400)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let watch_tx = inner.watch_script(&vp("/r/a"));
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&inner) as _);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r/a")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);
        wait_listing_complete(&mut ws, PaneSide::Right);

        ws.calculate_all_dir_sizes().expect("start scan from left");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        let right_tab = ws.column(PaneSide::Right).active().id();
        let win_right = ws.query_list_window(right_tab, 0, 20).expect("right");
        let row_x = win_right.rows.iter().find(|r| r.name == "x").expect("x");
        assert_eq!((row_x.size, row_x.dir_size_computed), (400, true));

        // Watch Created in right pane /r/a marks /r/a and /r stale.
        let mut handle = inner
            .write(&vp("/r/a/added.txt"), WriteOptions::default())
            .expect("write");
        handle.write_all(&[1u8; 50]).expect("bytes");
        handle.finish().expect("finish");
        watch_tx.emit(WatchEvent {
            path: vp("/r/a/added.txt"),
            kind: WatchEventKind::Created,
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let win = ws.query_list_window(right_tab, 0, 20).expect("right");
            if win
                .usage
                .as_ref()
                .is_some_and(|u| u.folder.state == quickthorn_api::UsageState::Stale)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let left_tab = ws.column(PaneSide::Left).active().id();
        let win_left = ws.query_list_window(left_tab, 0, 20).expect("left");
        assert_eq!(
            win_left.usage.as_ref().expect("usage").folder.state,
            quickthorn_api::UsageState::Stale
        );
    }

    struct GateLocalVfs {
        inner: Arc<FakeVfs>,
        block_path: VPath,
        entered_tx: Mutex<Option<std::sync::mpsc::Sender<()>>>,
        release_rx: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    impl VfsProvider for GateLocalVfs {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Local
        }
        fn capabilities(&self) -> quickthorn_vfs::Capabilities {
            self.inner.capabilities()
        }
        fn list(
            &self,
            path: &VPath,
            options: ListOptions,
        ) -> quickthorn_vfs::Result<ListingStream> {
            if *path == self.block_path {
                if let Some(tx) = self.entered_tx.lock().unwrap().take() {
                    let _ = tx.send(());
                }
                if let Some(rx) = self.release_rx.lock().unwrap().take() {
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
            }
            self.inner.list(path, options)
        }
        fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<Metadata> {
            self.inner.metadata(path)
        }
    }

    #[test]
    fn navigating_away_and_back_does_not_cancel_running_scan() {
        let inner = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/slow")
                .file("/r/slow/f.bin", 900)
                .dir("/unrelated")
                .build()
                .with_kind(ProviderKind::Local),
        );
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let provider: Arc<dyn VfsProvider + Send + Sync> = Arc::new(GateLocalVfs {
            inner,
            block_path: vp("/r/slow"),
            entered_tx: Mutex::new(Some(entered_tx)),
            release_rx: Mutex::new(Some(release_rx)),
        });
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), provider);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/unrelated")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        ws.calculate_all_dir_sizes().expect("start");
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("entered slow");

        ws.navigate(PaneSide::Left, vp("/unrelated"))
            .expect("nav away");
        wait_listing_complete(&mut ws, PaneSide::Left);

        let _ = release_tx.send(());
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        ws.navigate(PaneSide::Left, vp("/r")).expect("nav back");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let tab = ws.column(PaneSide::Left).active().id();
        let win = ws.query_list_window(tab, 0, 20).expect("window");
        let usage = win.usage.expect("usage retained");
        assert_eq!(usage.scan, quickthorn_api::UsageRunState::Finished);
        assert_eq!(usage.folder.bytes, 900);
    }
}

#[cfg(test)]
mod tests_3_3 {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use quickthorn_api::{PaneSide, Query, QueryResult, UsageState};
    use quickthorn_testkit::{FakeVfs, Fault, FaultRule};
    use quickthorn_vfs::{MountTable, ProviderKind, TargetKind, VPath, WatchEvent, WatchEventKind};
    use serde_json::json;

    use crate::workspace::commands::build_registry;
    use crate::workspace::Workspace;

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid vpath")
    }

    fn wait_listing_complete(ws: &mut Workspace, side: PaneSide) {
        let tab = ws.column(side).active().id();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(win) = ws.query_list_window(tab, 0, 200) {
                if win.complete {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("listing did not complete in time");
    }

    #[test]
    fn usage_window_alignment_40_gib_share_filtered_denominator_and_no_share_cases() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/sub")
                .file("/r/sub/inner.bin", 50 * GIB)
                .dir("/r/.hidden_dir")
                .file("/r/.hidden_dir/secret.bin", 10 * GIB)
                .file("/r/big.iso", 40 * GIB)
                .symlink("/r/link_dir", Some(TargetKind::Dir))
                .dir("/r/empty")
                .build()
                .with_kind(ProviderKind::Local),
        );
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&vfs) as _);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        ws.calculate_all_dir_sizes().expect("scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        let tab = ws.column(PaneSide::Left).active().id();
        let win = ws.query_list_window(tab, 0, 50).expect("window");
        let usage = win.usage.as_ref().expect("usage decoration");
        assert_eq!(usage.rows.len(), win.rows.len());
        assert_eq!(usage.folder.bytes, 100 * GIB);
        assert!(usage.detail_retained);
        assert!(!usage.folder.approximate);

        // Parent ".." row gets None.
        let parent_idx = win.rows.iter().position(|r| r.is_parent).expect("parent");
        assert_eq!(usage.rows[parent_idx], None);

        // 40 GiB file in 100 GiB folder (including hidden .hidden_dir!) -> 4 000 bps.
        let file_idx = win
            .rows
            .iter()
            .position(|r| r.name == "big.iso")
            .expect("big.iso");
        let file_entry = usage.rows[file_idx].expect("file entry");
        assert_eq!(file_entry.state, UsageState::Done);
        assert_eq!(file_entry.bytes, 40 * GIB);
        assert_eq!(file_entry.share_bps, Some(4_000));
        assert!(!file_entry.approximate);

        // 50 GiB subfolder -> 5 000 bps.
        let sub_idx = win.rows.iter().position(|r| r.name == "sub").expect("sub");
        let sub_entry = usage.rows[sub_idx].expect("sub entry");
        assert_eq!(sub_entry.state, UsageState::Done);
        assert_eq!(sub_entry.bytes, 50 * GIB);
        assert_eq!(sub_entry.share_bps, Some(5_000));

        // Symlink -> Excluded, no share.
        let link_idx = win
            .rows
            .iter()
            .position(|r| r.name == "link_dir")
            .expect("link");
        let link_entry = usage.rows[link_idx].expect("link entry");
        assert_eq!(link_entry.state, UsageState::Excluded);
        assert_eq!(link_entry.share_bps, None);

        // Quick filter hiding `sub` still computes big.iso against 100 GiB -> 4 000 bps.
        ws.quick_filter("big").expect("filter");
        let filtered = ws.query_list_window(tab, 0, 50).expect("filtered");
        let f_usage = filtered.usage.as_ref().expect("filtered usage");
        assert_eq!(f_usage.rows.len(), filtered.rows.len());
        let f_idx = filtered
            .rows
            .iter()
            .position(|r| r.name == "big.iso")
            .expect("big");
        assert_eq!(f_usage.rows[f_idx].unwrap().share_bps, Some(4_000));
        ws.quick_filter("").expect("clear filter");

        // Empty (0-byte) folder -> share_bps is None.
        ws.navigate(PaneSide::Left, vp("/r/empty")).expect("empty");
        wait_listing_complete(&mut ws, PaneSide::Left);
        let empty_win = ws.query_list_window(tab, 0, 20).expect("empty win");
        let empty_usage = empty_win.usage.as_ref().expect("empty usage");
        assert_eq!(empty_usage.folder.bytes, 0);
        assert_eq!(empty_usage.folder.share_bps, None);

        // Stale folder -> shares reported with approximate = true.
        ws.navigate(PaneSide::Left, vp("/r")).expect("back /r");
        wait_listing_complete(&mut ws, PaneSide::Left);
        ws.mark_usage_stale_for_test(&vp("/r"));
        let stale_win = ws.query_list_window(tab, 0, 50).expect("stale win");
        let stale_usage = stale_win.usage.as_ref().expect("stale usage");
        assert_eq!(stale_usage.folder.state, UsageState::Stale);
        assert!(stale_usage.folder.approximate);
        let s_idx = stale_win
            .rows
            .iter()
            .position(|r| r.name == "big.iso")
            .unwrap();
        let s_entry = stale_usage.rows[s_idx].unwrap();
        assert_eq!(s_entry.share_bps, Some(4_000));
        assert!(s_entry.approximate);

        // Incomplete folder (unreadable subtree) -> approximate shares against counted bytes,
        // while keeping `dir_size_computed == false` on incomplete directories.
        let vfs_inc = Arc::new(
            FakeVfs::builder()
                .dir("/inc")
                .dir("/inc/secret")
                .file("/inc/visible.bin", 1_000)
                .build()
                .with_kind(ProviderKind::Local),
        );
        vfs_inc.schedule(
            FaultRule::from(Fault::Error(quickthorn_vfs::VfsError::AccessDenied {
                path: "/inc/secret".into(),
            }))
            .on_path(&vp("/inc/secret")),
        );
        let mut mounts_inc = MountTable::new();
        mounts_inc.mount(VPath::root(), vfs_inc);
        let mut ws_inc = Workspace::new(mounts_inc, vp("/inc"), vp("/inc")).expect("ws inc");
        wait_listing_complete(&mut ws_inc, PaneSide::Left);
        ws_inc.calculate_all_dir_sizes().expect("scan inc");
        assert!(ws_inc.wait_usage_settled(Duration::from_secs(5)));
        let inc_tab = ws_inc.column(PaneSide::Left).active().id();
        let inc_win = ws_inc.query_list_window(inc_tab, 0, 20).expect("inc win");
        let inc_usage = inc_win.usage.as_ref().expect("inc usage");
        assert_eq!(inc_usage.folder.state, UsageState::Incomplete);
        assert!(inc_usage.folder.approximate);
        assert_eq!(inc_usage.folder.share_bps, Some(10_000));
        let vis_idx = inc_win
            .rows
            .iter()
            .position(|r| r.name == "visible.bin")
            .unwrap();
        let vis_entry = inc_usage.rows[vis_idx].unwrap();
        assert_eq!(vis_entry.share_bps, Some(10_000));
        assert!(vis_entry.approximate);
        let sec_idx = inc_win
            .rows
            .iter()
            .position(|r| r.name == "secret")
            .unwrap();
        assert!(!inc_win.rows[sec_idx].dir_size_computed);
        let sec_entry = inc_usage.rows[sec_idx].unwrap();
        assert_eq!(sec_entry.state, UsageState::Incomplete);
        assert_eq!(sec_entry.share_bps, Some(0));
        assert!(sec_entry.approximate);

        // Unretained detail: subfolder rows carry None and detail_retained is false.
        let vfs_cap = Arc::new(
            FakeVfs::builder()
                .dir("/cap")
                .dir("/cap/a")
                .dir("/cap/a/a1")
                .file("/cap/a/a1/f.bin", 250)
                .dir("/cap/a/a2")
                .file("/cap/a/a2/g.bin", 750)
                .dir("/cap/b")
                .build()
                .with_kind(ProviderKind::Local),
        );
        let mut mounts_cap = MountTable::new();
        mounts_cap.mount(VPath::root(), vfs_cap);
        let mut ws_cap = Workspace::new(mounts_cap, vp("/cap"), vp("/cap")).expect("ws cap");
        wait_listing_complete(&mut ws_cap, PaneSide::Left);
        ws_cap
            .calculate_all_dir_sizes_with_limit(3)
            .expect("scan cap");
        assert!(ws_cap.wait_usage_settled(Duration::from_secs(5)));
        ws_cap
            .navigate(PaneSide::Left, vp("/cap/a"))
            .expect("nav /cap/a");
        wait_listing_complete(&mut ws_cap, PaneSide::Left);
        let cap_tab = ws_cap.column(PaneSide::Left).active().id();
        let cap_win = ws_cap.query_list_window(cap_tab, 0, 20).expect("cap win");
        let cap_usage = cap_win.usage.as_ref().expect("cap usage");
        assert!(!cap_usage.detail_retained);
        assert_eq!(cap_usage.folder.bytes, 1_000);
        for (row, entry) in cap_win.rows.iter().zip(cap_usage.rows.iter()) {
            if row.is_dir && !row.is_parent {
                assert_eq!(*entry, None, "unretained subfolder row must carry None");
            }
        }

        // Find results window carries no usage decoration even with active scan.
        let registry = build_registry().expect("registry");
        let keymap = crate::default_keymap().expect("keymap");
        let _ = crate::handle_command(
            &mut ws,
            &registry,
            quickthorn_api::Command::Execute {
                id: "find.start".into(),
                args: json!({ "name": "*.iso" }),
                binding_chord: None,
            },
        )
        .expect("find.start");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(QueryResult::Find(res)) = crate::handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::Find { offset: 0, len: 10 },
            ) {
                if res.window.complete {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        registry
            .dispatch(&mut ws, "find.feed_to_listbox", json!(null))
            .expect("feed");
        let fed_win = ws.query_list_window(tab, 0, 20).expect("fed win");
        assert!(fed_win.usage.is_none());
    }

    #[test]
    fn idle_workspace_performs_zero_usage_lookups_across_nav_watch_and_window_queries() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/r")
                .dir("/r/a")
                .file("/r/a/f.bin", 100)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let watch_tx = vfs.watch_script(&vp("/r/a"));
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&vfs) as _);
        let mut ws = Workspace::new(mounts, vp("/r"), vp("/r")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);

        let tab = ws.column(PaneSide::Left).active().id();
        let w1 = ws.query_list_window(tab, 0, 20).expect("w1");
        assert!(w1.usage.is_none());

        ws.navigate(PaneSide::Left, vp("/r/a")).expect("nav");
        wait_listing_complete(&mut ws, PaneSide::Left);
        watch_tx.emit(WatchEvent {
            path: vp("/r/a/f.bin"),
            kind: WatchEventKind::Modified,
        });
        std::thread::sleep(Duration::from_millis(80));
        let w2 = ws.query_list_window(tab, 0, 20).expect("w2");
        assert!(w2.usage.is_none());

        assert_eq!(
            ws.usage_lookup_count(),
            0,
            "idle workspace must perform zero space-usage lookups"
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .unwrap()
                .session()
                .known_dir_size_lookup_count(),
            0,
            "idle listing session must perform zero known_dir_size lookups"
        );
    }

    /// Regression: `Stale` and `Incomplete` directories (e.g. an active user
    /// profile folder after a background write, or `Program Files` with an
    /// access-denied subfolder) must still sort by their scanned/counted bytes
    /// under `SortKey::Size` Desc and Asc — never pinned to the bottom — while
    /// keeping `dir_size_computed == false`.
    #[test]
    fn size_sort_ranks_stale_and_incomplete_directories_by_their_totals() {
        // 1. Stale directory (Users/Irena ~138 GB after watch event) ranks first in Size Desc.
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/users")
                .dir("/users/ignacy")
                .file("/users/ignacy/a.bin", 2_700)
                .dir("/users/Public")
                .file("/users/Public/b.bin", 6_300_000)
                .dir("/users/Irena")
                .file("/users/Irena/c.bin", 138_000_000)
                .build()
                .with_kind(ProviderKind::Local),
        );
        let watch_tx = vfs.watch_script(&vp("/users/Irena"));
        let mut mounts = MountTable::new();
        mounts.mount(VPath::root(), Arc::clone(&vfs) as _);
        let mut ws = Workspace::new(mounts, vp("/users"), vp("/users/Irena")).expect("ws");
        wait_listing_complete(&mut ws, PaneSide::Left);
        wait_listing_complete(&mut ws, PaneSide::Right);

        ws.calculate_all_dir_sizes().expect("scan");
        assert!(ws.wait_usage_settled(Duration::from_secs(5)));

        // Emit a file modification inside /users/Irena -> marks Irena Stale.
        watch_tx.emit(WatchEvent {
            path: vp("/users/Irena/c.bin"),
            kind: WatchEventKind::Modified,
        });
        let left_tab = ws.column(PaneSide::Left).active().id();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let w = ws.query_list_window(left_tab, 0, 20).expect("win");
            // The usage tree turns Stale a moment before the listing row does.
            let irena_stale = w.usage.as_ref().is_some_and(|u| {
                w.rows
                    .iter()
                    .position(|r| r.name == "Irena" && !r.dir_size_computed)
                    .and_then(|idx| u.rows.get(idx).and_then(|e| *e))
                    .is_some_and(|e| e.state == UsageState::Stale)
            });
            if irena_stale || std::time::Instant::now() >= deadline {
                assert!(irena_stale, "Irena must become Stale after watch event");
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        ws.set_sort(
            crate::listing::SortKey::Size,
            crate::listing::SortDirection::Desc,
        )
        .expect("sort desc");
        let desc = ws.query_list_window(left_tab, 0, 20).expect("desc");
        let desc_dirs: Vec<&str> = desc
            .rows
            .iter()
            .filter(|r| !r.is_parent)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(desc_dirs, vec!["Irena", "Public", "ignacy"]);
        let irena_row = desc.rows.iter().find(|r| r.name == "Irena").unwrap();
        assert!(
            !irena_row.dir_size_computed,
            "stale folder must keep dir_size_computed == false"
        );

        ws.set_sort(
            crate::listing::SortKey::Size,
            crate::listing::SortDirection::Asc,
        )
        .expect("sort asc");
        let asc = ws.query_list_window(left_tab, 0, 20).expect("asc");
        let asc_dirs: Vec<&str> = asc
            .rows
            .iter()
            .filter(|r| !r.is_parent)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(asc_dirs, vec!["ignacy", "Public", "Irena"]);

        // 2. Incomplete directory (Program Files >= 46 GB) ranks above smaller Done dir in Size Desc.
        let vfs_inc = Arc::new(
            FakeVfs::builder()
                .dir("/c")
                .dir("/c/Program Files")
                .file("/c/Program Files/app.bin", 46_000)
                .dir("/c/Program Files/WindowsApps")
                .dir("/c/Program Files (x86)")
                .file("/c/Program Files (x86)/old.bin", 30_000)
                .build()
                .with_kind(ProviderKind::Local),
        );
        vfs_inc.schedule(
            FaultRule::from(Fault::Error(quickthorn_vfs::VfsError::AccessDenied {
                path: "/c/Program Files/WindowsApps".into(),
            }))
            .on_path(&vp("/c/Program Files/WindowsApps")),
        );
        let mut mounts_inc = MountTable::new();
        mounts_inc.mount(VPath::root(), vfs_inc);
        let mut ws_inc = Workspace::new(mounts_inc, vp("/c"), vp("/c")).expect("ws inc");
        wait_listing_complete(&mut ws_inc, PaneSide::Left);
        ws_inc.calculate_all_dir_sizes().expect("scan inc");
        assert!(ws_inc.wait_usage_settled(Duration::from_secs(5)));

        ws_inc
            .set_sort(
                crate::listing::SortKey::Size,
                crate::listing::SortDirection::Desc,
            )
            .expect("sort inc desc");
        let inc_tab = ws_inc.column(PaneSide::Left).active().id();
        let inc_desc = ws_inc.query_list_window(inc_tab, 0, 20).expect("inc desc");
        let inc_dirs: Vec<&str> = inc_desc
            .rows
            .iter()
            .filter(|r| !r.is_parent)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(inc_dirs, vec!["Program Files", "Program Files (x86)"]);
        let pf_row = inc_desc
            .rows
            .iter()
            .find(|r| r.name == "Program Files")
            .unwrap();
        assert!(
            !pf_row.dir_size_computed,
            "incomplete folder must keep dir_size_computed == false"
        );
    }
}
