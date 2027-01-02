//! The Phase-2A command metadata catalog (Tasks 3.5 + 3.6): every
//! navigation, pane, tab, history, hotlist, and selection command this
//! phase names, registered as **metadata only**.
//!
//! # Why no handlers here
//! Every command below dispatches to workspace state (`Workspace`, `Tab`,
//! selection sets) that doesn't exist until group 5 — or, for the
//! selection commands, group 6. This module is the deliberate,
//! `forge defer add --task 3.5` deferral recorded for this session: ids,
//! titles, categories, argument schemas, and default bindings are real and
//! final — renaming one later breaks group 9's snapshot — but
//! [`phase2a_commands`] returns bare [`CommandMeta`] values. Nothing in
//! this crate builds a [`crate::Registry`] from them outside `#[cfg(test)]`
//! (see `registry.rs`'s module docs), so there is no production path from
//! any id below to a running handler: not until group 5's workspace
//! handlers, group 7's `Command::Execute`, and group 8's `quickthorn-cli
//! commands` subcommand all exist.
//!
//! # Bindings
//! Default bindings follow `docs/ARCHITECTURE.md` §7: the Total Commander
//! table (§7.1) and the two documented deviations (§7.2) — `ui.quick_filter_open`
//! (`Ctrl+F`, was FTP connect) and `palette.open` (`Ctrl+P`, was copy path).
//! Chord *parsing* is group 4's job; see [`super::meta::CommandMeta`]'s
//! `default_binding` field doc.
//!
//! # Group 4 P3 audit fixes
//! A coordinator audit against §7.1 found this catalog missing two rows and
//! under-binding three chords that are alternates for existing commands.
//! Fixed here (metadata only — group 4's keymap is the chord authority):
//! - `panel.drive_menu` — the `Alt+F1`/`Alt+F2` row had no command at all.
//! - `nav.history_list` — `Alt+Down` (the directory history *list*) is
//!   distinct from `nav.history_back`/`nav.history_forward` (`Alt+Left`/
//!   `Alt+Right`), which were already correct.
//! - `nav.open_in_other_pane` now takes [`super::args::PaneArgs`] instead of
//!   [`super::args::NoArgs`]: §7.1's `Ctrl+Left`/`Ctrl+Right` row is one
//!   command targeting a pane, not a no-args command bound only at
//!   `Ctrl+Right`. `panel.drive_menu` takes the same argument for
//!   `Alt+F1`/`Alt+F2`. `default_binding` stays a single representative
//!   chord for each (`Alt+F1`, `Ctrl+Right`) — group 4's keymap binds both
//!   chords, with the pane argument that disambiguates them.
//! - `Ctrl+PgUp` is the alternate for `nav.parent` (`Backspace`). `Ctrl+PgDn`
//!   is the representative chord for navigation-only `nav.enter`; pane Enter
//!   is `file.activate`.
//!
//! `hotlist.add` has no default binding: TC's `Ctrl+D` opens the hotlist
//! popup as a whole (`hotlist.go` below); adding an entry happens from
//! inside that popup rather than via its own top-level chord.

use super::args::{
    ChangeAttributesArgs, ClipboardCaptureArgs, ClipboardOfferLostArgs, ColumnSetArgs,
    CombineFilesArgs, ConnectionsConnectArgs, ConnectionsCreateArgs, ConnectionsDeleteArgs,
    ConnectionsForgetArgs, ConnectionsRenameArgs, ConnectionsSaveArgs, ConnectionsUpdateArgs,
    CursorToArgs, DeletePermanentArgs, DiscoverySubscriberArgs, FileActivateArgs, FileCreateArgs,
    FileEditArgs, FileOpenSystemArgs, FindCloseResultsArgs, FindJumpArgs, FindRefineArgs,
    FindSavedDeleteArgs, FindSavedRenameArgs, FindSavedSaveArgs, FindSetCursorArgs, FindStartArgs,
    FoldArgs, GridColumnsArgs, GroupedArgs, JobIdArgs, LocationsBrowseSharesArgs,
    LocationsConnectArgs, LocationsDisconnectArgs, LocationsDiscoverArgs, LocationsListArgs,
    LocationsOpenArgs, LocationsOpenSmbAssistArgs, MultiRenameArgs, NameArgs, NoArgs, PageArgs,
    PaneArgs, PatternArgs, RenameArgs, RevealJobArgs, SelectContextPrepareArgs,
    SelectContextValidateArgs, SelectRangeMoveArgs, SelectRangePageArgs, SelectRangeToArgs,
    SelectToggleAtArgs, SortArgs, SplitFileArgs, TabActivateArgs, TabCloseArgs, TabLockArgs,
    TrashArgs, UserCommandBindingArgs, UserCommandRunArgs, VcsQuickActionArgs, ViewGotoArgs,
    ViewGotoLineArgs, ViewOpenArgs, ViewSearchArgs, ViewSearchNavigateArgs, ViewSetModeArgs,
    ViewTargetArgs,
};
use super::args::{EditSessionCloseArgs, EditSessionDiscardArgs, EditSessionSyncArgs};
use super::meta::{Category, CommandId, CommandMeta};
use crate::workspace::{
    ConnectionAttemptBeginArgs, ConnectionAttemptCancelArgs, ConnectionAttemptKeychainArgs,
    ConnectionAttemptOpenArgs, ConnectionAttemptRetryArgs,
};

/// Every command this phase registers. Order here is presentation-only —
/// [`crate::Registry::enumerate`] sorts by id regardless.
///
/// An owned copy of [`phase2a_catalog`]; prefer that where a slice will do.
pub fn phase2a_commands() -> Vec<CommandMeta> {
    phase2a_catalog().to_vec()
}

/// The [`phase2a_commands`] catalog, built once per process.
///
/// Building it generates every command's argument JSON schema (tens of
/// milliseconds unoptimized), and keymap loads, rebinds, binding previews and
/// registry construction all need it. The catalog is fixed at compile time,
/// so one shared copy is exact.
pub fn phase2a_catalog() -> &'static [CommandMeta] {
    static CATALOG: std::sync::LazyLock<Vec<CommandMeta>> =
        std::sync::LazyLock::new(build_phase2a_commands);
    &CATALOG
}

fn archive_commands() -> [CommandMeta; 3] {
    [
        CommandMeta::new::<quickthorn_api::PackArgs>(
            CommandId::new("file.pack"),
            "Pack to Other Pane",
            Category::File,
            Some("Alt+F5"),
        ),
        CommandMeta::new::<quickthorn_api::UnpackArgs>(
            CommandId::new("file.unpack"),
            "Unpack Archives",
            Category::File,
            Some("Alt+F9"),
        ),
        CommandMeta::new::<quickthorn_api::ArchiveTestArgs>(
            CommandId::new("file.archive_test"),
            "Test Archive Integrity",
            Category::File,
            Some("Alt+Shift+F9"),
        ),
    ]
}

fn edit_session_commands() -> Vec<CommandMeta> {
    vec![
        CommandMeta::new::<EditSessionSyncArgs>(
            CommandId::new("edit_session.sync"),
            "Sync edit session",
            Category::File,
            None,
        ),
        CommandMeta::new::<EditSessionDiscardArgs>(
            CommandId::new("edit_session.discard"),
            "Discard edit session changes",
            Category::File,
            None,
        ),
        CommandMeta::new::<EditSessionCloseArgs>(
            CommandId::new("edit_session.close"),
            "Close edit session",
            Category::File,
            None,
        ),
    ]
}

fn finish_catalog(mut commands: Vec<CommandMeta>) -> Vec<CommandMeta> {
    commands.extend(super::tree::metadata());
    commands.extend(edit_session_commands());
    commands
}

fn build_phase2a_commands() -> Vec<CommandMeta> {
    let [pack, unpack, archive_test] = archive_commands();
    use crate::workspace::archive_commands::{FORGET, UNLOCK};

    let commands = vec![
        CommandMeta::new::<quickthorn_api::ArchiveUnlockArgs>(
            CommandId::new(UNLOCK),
            "Unlock Archive",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new(FORGET),
            "Forget Archive Passwords",
            Category::File,
            None,
        ),
        // --- Panel ---------------------------------------------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("panel.switch"),
            "Switch Active Pane",
            Category::Panel,
            Some("Tab"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("panel.swap"),
            "Swap Panes",
            Category::Panel,
            Some("Ctrl+U"),
        ),
        CommandMeta::new::<Option<super::CompareDirsArgs>>(
            CommandId::new("panel.compare_dirs"),
            "Compare Directories",
            Category::Panel,
            Some("Shift+F2"),
        ),
        // `Alt+F1`/`Alt+F2` (§7.1): the drive/mount menu for the left/right
        // pane — one command, disambiguated by `PaneArgs`. The only
        // user-facing consumer of the drive enumeration groups 1 and 2
        // built; without this command that capability reaches no user.
        CommandMeta::new::<PaneArgs>(
            CommandId::new("panel.drive_menu"),
            "Drive / Mount Menu",
            Category::Panel,
            Some("Alt+F1"),
        ),
        // Task 4.2 (phase-7-i-config-surface): flips the active pane's
        // hidden-entry visibility predicate (5.1). Metadata only, per this
        // module's usual deferral shape — `default_binding` names the
        // chord `docs/ARCHITECTURE.md`'s config-surface addendum assigns
        // it, but wiring `Ctrl+H` into the shipped `default.toml` is task
        // 4.3's own reviewed diff, not this one's.
        CommandMeta::new::<NoArgs>(
            CommandId::new("panel.toggle_hidden"),
            "Toggle Hidden Files",
            Category::Panel,
            Some("Ctrl+H"),
        ),
        // --- Navigation ------------------------------------------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.enter"),
            "Enter Directory or Archive",
            Category::Navigation,
            Some("Ctrl+PgDn"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.parent"),
            "Go to Parent Directory",
            Category::Navigation,
            Some("Backspace"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.root"),
            "Go to Root Directory",
            Category::Navigation,
            Some("Ctrl+\\"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.refresh"),
            "Refresh Pane",
            Category::Navigation,
            Some("Ctrl+R"),
        ),
        // `Ctrl+Left`/`Ctrl+Right` (§7.1): open the dir under cursor in the
        // left/right pane — one command, disambiguated by `PaneArgs`
        // (mirrors `panel.drive_menu` above).
        CommandMeta::new::<PaneArgs>(
            CommandId::new("nav.open_in_other_pane"),
            "Open Under Cursor in Other Pane",
            Category::Navigation,
            Some("Ctrl+Right"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.open_in_new_tab"),
            "Open Under Cursor in New Tab",
            Category::Navigation,
            Some("Ctrl+Up"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.match_other_pane"),
            "Match Other Pane to Active Folder",
            Category::Navigation,
            Some("Ctrl+Equal"),
        ),
        CommandMeta::new::<PatternArgs>(
            CommandId::new("nav.quick_filter"),
            "Apply Quick Filter",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.quick_filter_open"),
            "Open Quick Filter",
            Category::Ui,
            Some("Ctrl+F"),
        ),
        // UX-09: a §7.2 deviation (TC's Ctrl+L calculates occupied space;
        // Quickthorn sizes folders with Space). UI entry point: the
        // desktop turns the active pane's breadcrumb bar into an editable
        // path; Enter opens it through `folders.open`.
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.path_edit_open"),
            "Edit Path",
            Category::Ui,
            Some("Ctrl+L"),
        ),
        // `Ctrl+F3`-`Ctrl+F6` (audit fix, group 5 follow-up): TC's genuine
        // per-column sort chords — not in `docs/ARCHITECTURE.md` §7.1's
        // curated subset, same status as the `Alt+Left`/`Alt+Right` history
        // chords already here, so this is an addition, not a §7.2
        // deviation. One command, disambiguated by `SortArgs.key`, mirrors
        // `panel.drive_menu`/`nav.open_in_other_pane` above.
        // `default_binding` names `Ctrl+F3` as the single representative
        // chord; the keymap binds all four with their own `key` argument.
        CommandMeta::new::<SortArgs>(
            CommandId::new("view.sort"),
            "Sort By",
            Category::Navigation,
            Some("Ctrl+F3"),
        ),
        // Total Commander's Thumbnails view chord.
        CommandMeta::new::<NoArgs>(
            CommandId::new("view.thumbnails_toggle"),
            "Toggle Thumbnails View",
            Category::Panel,
            Some("Ctrl+Shift+F1"),
        ),
        CommandMeta::new::<NoArgs>(CommandId::new("view.details"), "Details View", Category::Panel, Some("Ctrl+F2")),
        CommandMeta::new::<NoArgs>(CommandId::new("view.compact"), "Compact View", Category::Panel, Some("Ctrl+F1")),
        CommandMeta::new::<NoArgs>(CommandId::new("view.tiles"), "Tiles View", Category::Panel, None),
        CommandMeta::new::<NoArgs>(CommandId::new("view.thumbnails"), "Thumbnails View", Category::Panel, None),
        CommandMeta::new::<NoArgs>(CommandId::new("view.timeline"), "Timeline View", Category::Panel, None),
        CommandMeta::new::<NoArgs>(CommandId::new("view.space_usage"), "Space Usage View", Category::Panel, None),
        CommandMeta::new::<Option<GroupedArgs>>(CommandId::new("view.grouped"), "Grouped View", Category::Panel, None),
        CommandMeta::new::<FoldArgs>(CommandId::new("view.fold"), "Fold Folder Sections", Category::Panel, None),
        CommandMeta::new::<Option<ColumnSetArgs>>(
            CommandId::new("view.column_set"),
            "Choose Column Set",
            Category::Panel,
            None,
        ),
        // Sent by a frontend when its thumbnail grid is laid out or resized.
        CommandMeta::new::<GridColumnsArgs>(
            CommandId::new("view.grid_columns"),
            "Set Thumbnail Grid Columns",
            Category::Panel,
            None,
        ),
        // --- Cursor (group 5 follow-up) -----------------------------------
        // Without these the cursor exists as state but nothing can move
        // it — `nav.enter` (enters the directory UNDER the cursor) and
        // `select.toggle` (toggle-then-advance) both presuppose it can be
        // positioned. Movement operates on the active view (post sort and
        // filter); see `workspace::cursor`'s module docs for the exact
        // boundary/absent-cursor rules.
        CommandMeta::new::<Option<super::CursorRowsArgs>>(
            CommandId::new("cursor.up"),
            "Cursor Up",
            Category::Cursor,
            Some("Up"),
        ),
        CommandMeta::new::<Option<super::CursorRowsArgs>>(
            CommandId::new("cursor.down"),
            "Cursor Down",
            Category::Cursor,
            Some("Down"),
        ),
        // Thumbnails view only; Details ignores them, as Total Commander's
        // full view does.
        CommandMeta::new::<NoArgs>(
            CommandId::new("cursor.left"),
            "Cursor Left (Thumbnails)",
            Category::Cursor,
            Some("Left"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cursor.right"),
            "Cursor Right (Thumbnails)",
            Category::Cursor,
            Some("Right"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cursor.first"),
            "Cursor to First Entry",
            Category::Cursor,
            Some("Home"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cursor.last"),
            "Cursor to Last Entry",
            Category::Cursor,
            Some("End"),
        ),
        // `PgUp`/`PgDn` UNMODIFIED — `Ctrl+PgUp`/`Ctrl+PgDn` are already
        // nav.parent/nav.enter (§7.1) and must not change. `PageArgs.rows`
        // is the frontend's own viewport height; core has no notion of one.
        CommandMeta::new::<PageArgs>(
            CommandId::new("cursor.page_up"),
            "Cursor Page Up",
            Category::Cursor,
            Some("PgUp"),
        ),
        CommandMeta::new::<PageArgs>(
            CommandId::new("cursor.page_down"),
            "Cursor Page Down",
            Category::Cursor,
            Some("PgDn"),
        ),
        // No default binding: this is what a mouse click on a rendered row
        // becomes (a view index, not an `EntryId` — see `CursorToArgs`),
        // not something a keyboard chord drives.
        CommandMeta::new::<CursorToArgs>(
            CommandId::new("cursor.to"),
            "Move Cursor to Row",
            Category::Cursor,
            None,
        ),
        CommandMeta::new::<super::QuickSearchArgs>(
            CommandId::new("cursor.quick_search"),
            "Find Filename by Typing",
            Category::Cursor,
            None,
        ),
        // --- Tabs --------------------------------------------------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("tab.new"),
            "New Tab",
            Category::Tabs,
            Some("Ctrl+T"),
        ),
        CommandMeta::new::<TabActivateArgs>(
            CommandId::new("tab.activate"),
            "Activate Tab",
            Category::Tabs,
            None,
        ),
        CommandMeta::new::<TabCloseArgs>(
            CommandId::new("tab.close"),
            "Close Tab",
            Category::Tabs,
            Some("Ctrl+W"),
        ),
        // No TC counterpart (TC closes tabs one at a time) — an addition,
        // not a deviation, same status as the `Ctrl+Tab` pair below.
        CommandMeta::new::<NoArgs>(
            CommandId::new("tab.close_others"),
            "Close Other Tabs",
            Category::Tabs,
            Some("Ctrl+Shift+W"),
        ),
        // UX-31: browser/TC-style tab recovery and locking. Ctrl+Shift+T is
        // the near-universal "reopen closed tab" chord; TC has none.
        CommandMeta::new::<NoArgs>(
            CommandId::new("tab.reopen_closed"),
            "Reopen Closed Tab",
            Category::Tabs,
            Some("Ctrl+Shift+T"),
        ),
        CommandMeta::new::<TabLockArgs>(
            CommandId::new("tab.lock_toggle"),
            "Lock/Unlock Tab",
            Category::Tabs,
            None,
        ),
        // `Ctrl+Tab`/`Ctrl+Shift+Tab` (audit fix, group 5 follow-up): TC's
        // genuine tab-switching chords. Same "addition, not a deviation"
        // status as the sort chords above — without these, `tab.new` can
        // create tabs that nothing can ever switch back to.
        CommandMeta::new::<NoArgs>(
            CommandId::new("tab.next"),
            "Next Tab",
            Category::Tabs,
            Some("Ctrl+Tab"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("tab.prev"),
            "Previous Tab",
            Category::Tabs,
            Some("Ctrl+Shift+Tab"),
        ),
        // --- History -------------------------------------------------
        // `Alt+Down` (§7.1): the directory history *list* for the active
        // pane — distinct from back/forward below, which step through it.
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.history_list"),
            "Directory History: Show List",
            Category::History,
            Some("Alt+Down"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.history_back"),
            "Directory History: Back",
            Category::History,
            Some("Alt+Left"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("nav.history_forward"),
            "Directory History: Forward",
            Category::History,
            Some("Alt+Right"),
        ),
        // --- Hotlist -----------------------------------------------------
        CommandMeta::new::<quickthorn_api::HotlistAddArgs>(
            CommandId::new("hotlist.add"),
            "Add Favorite — folder or dynamic template",
            Category::Hotlist,
            None,
        ).with_description("Add the current folder or an explicit dynamic template to favorites: a date folder or environment variable. Native variable input converts to the canonical template by default; choose literal to keep it. With the both_panes capture it adds both panes' folders as one favorite pair (bookmarks, hotlist)."),
        CommandMeta::new::<quickthorn_api::HotlistGoCommandArgs>(
            CommandId::new("hotlist.go"),
            "Go to Favorite",
            Category::Hotlist,
            Some("Ctrl+D"),
        ).with_description("Open the Favorites picker: bookmarks, hotlist and favorite groups. Press the shortcut again for recent folders, then open tabs. Typing also finds other folders. Open a dynamic template, date folder or environment variable favorite. Enter a path or choose where to open it. A favorite pair opens its two folders in both panes.")
            .with_binding_args::<quickthorn_api::FavoriteBindingArgs>(),
        CommandMeta::new::<NoArgs>(CommandId::new("hotlist.quick_menu"), "Favorites Quick Menu", Category::Hotlist, None)
            .with_description("Open the bookmarks menu: favorites, hotlist and project places."),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.edit"), "Edit Favorite — template, date folder or environment variable", Category::Hotlist, None)
            .with_description("Edit a folder or dynamic template favorite. Native environment variable input converts by default; choose literal to keep it. Unchanged saved templates keep their canonical text."),
        CommandMeta::new::<quickthorn_api::HotlistRelocateArgs>(CommandId::new("hotlist.relocate"), "Relocate Moved Favorite Folder", Category::Hotlist, None)
            .with_description("Confirm a moved or renamed folder in Favorites: update its saved location with Undo, or open the verified folder once."),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.remove"), "Remove Favorite", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.reorder"), "Move Favorite", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.group_save"), "Save Favorite Group", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.group_remove"), "Remove Favorite Group", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.group_reorder"), "Move Favorite Group", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoriteMutationArgs>(CommandId::new("hotlist.undo"), "Undo Favorite Change", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FavoritesImportPreviewArgs>(CommandId::new("hotlist.import.preview"), "Import Favorites: Preview", Category::Hotlist, None)
            .with_description("Import favorites, bookmarks or a hotlist from Total Commander, Double Commander, GTK, Quickthorn or Windows Quick Access; review every candidate before adding it."),
        CommandMeta::new::<quickthorn_api::FavoritesImportApplyArgs>(CommandId::new("hotlist.import.apply"), "Import Favorites: Apply Selection", Category::Hotlist, None)
            .with_description("Append selected favorites, bookmarks and hotlist folders from the ready import preview in one undoable transaction."),
        CommandMeta::new::<quickthorn_api::FavoritesImportCancelArgs>(CommandId::new("hotlist.import.cancel"), "Import Favorites: Cancel Preview", Category::Hotlist, None)
            .with_description("Discard the current favorites, bookmarks or hotlist import preview without changing saved favorites."),
        CommandMeta::new::<quickthorn_api::FavoritesExportArgs>(CommandId::new("hotlist.export"), "Export Favorites", Category::Hotlist, None)
            .with_description("Export favorites, bookmarks or a hotlist to a portable Quickthorn file or GTK bookmarks, without credentials or machine-local identities."),
        // favorite-places (frozen in task 1.3; behavior in 3.2 and 3.5). No
        // default chord: Ctrl+Z stays file Undo and Ctrl+D the picker.
        CommandMeta::new::<quickthorn_api::HotlistOpenGroupArgs>(CommandId::new("hotlist.open_group"), "Open Favorite Group as Tabs", Category::Hotlist, None)
            .with_description("Open every folder in a favorites group (bookmarks, hotlist) as tabs in this pane, at most 16."),
        CommandMeta::new::<quickthorn_api::HotlistFoldGroupsArgs>(CommandId::new("hotlist.fold_groups"), "Fold Favorite Groups", Category::Hotlist, None)
            .with_description("Fold or unfold groups in the Favorites picker (bookmarks, hotlist); it is remembered on this machine and never changes your favorites."),
        CommandMeta::new::<NoArgs>(CommandId::new("hotlist.undo_open"), "Undo Open", Category::Hotlist, None)
            .with_description("Close the tabs the last favorite pair or group opened in both panes and return to the previous tabs."),
        CommandMeta::new::<NoArgs>(CommandId::new("hotlist.refresh"), "Refresh Favorites", Category::Hotlist, None),
        CommandMeta::new::<NoArgs>(CommandId::new("hotlist.project_reload"), "Reload Project Places", Category::Hotlist, None)
            .with_description("Reload project places for both panes, bypassing the cache (favorites, bookmarks, hotlist).")
            .with_unavailable_reason("Project places runtime is not wired"),
        CommandMeta::new::<quickthorn_api::ProjectPlacesShowFileArgs>(CommandId::new("hotlist.project_show_file"), "Show Project Places File", Category::Hotlist, None)
            .with_description("Show the captured pane's project places file, including invalid files (favorites, bookmarks, hotlist).")
            .with_unavailable_reason("Project places runtime is not wired"),
        CommandMeta::new::<quickthorn_api::ProjectPlaceAddFavoriteArgs>(CommandId::new("hotlist.project_add_favorite"), "Add Project Place to Favorites", Category::Hotlist, None)
            .with_description("Save a stable project places identity to personal favorites (bookmarks, hotlist).")
            .with_unavailable_reason("Project places runtime is not wired"),
        CommandMeta::new::<quickthorn_api::HotlistCreateMissingFolderArgs>(CommandId::new("hotlist.create_missing_folder"), "Create Missing Dynamic Favorite Folder", Category::Hotlist, None)
            .with_description("Create a missing dynamic template date folder after explicit confirmation. Remote targets, missing base folders, newest-child results and more than eight missing segments cannot be created.")
            .with_unavailable_reason("No retained creatable missing dynamic folder"),
        CommandMeta::new::<NoArgs>(CommandId::new("hotlist.manage_open"), "Manage Favorites", Category::Hotlist, None),
        CommandMeta::new::<NoArgs>(CommandId::new("folders.recent_clear"), "Clear Recent Folders", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::ForgetSuggestionArgs>(
            CommandId::new("folders.forget_suggestion"),
            "Forget Suggested Folder",
            Category::Hotlist,
            None,
        )
        .with_description("Forget a suggested folder kept from frequent recent history.")
        .with_unavailable_reason(crate::suggestions::STORE_INACTIVE_REASON),
        CommandMeta::new::<quickthorn_api::ClearSuggestionsArgs>(
            CommandId::new("folders.clear_suggestions"),
            "Clear Folder Suggestions",
            Category::Hotlist,
            None,
        )
        .with_description(
            "Clear suggested folders from frequent recent history, the forget-all for suggestions.",
        )
        .with_unavailable_reason(crate::suggestions::STORE_INACTIVE_REASON),
        CommandMeta::new::<quickthorn_api::FolderResolveArgs>(CommandId::new("folders.resolve"), "Pick Folder Destination", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FolderOpenArgs>(CommandId::new("folders.open"), "Open Folder Destination", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FolderCompletionArgs>(CommandId::new("folders.complete"), "Complete Local Folder Path", Category::Hotlist, None),
        CommandMeta::new::<quickthorn_api::FolderCancelArgs>(CommandId::new("folders.cancel"), "Cancel Folder Intent", Category::Hotlist, None),
        // --- Palette -------------------------------------------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("palette.open"),
            "Command Palette",
            Category::Palette,
            Some("Ctrl+P"),
        ),
        // --- Selection (group 6 implements behavior; same deferral
        // rationale as navigation above) -------------------------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.toggle"),
            "Toggle Selection and Advance",
            Category::Selection,
            Some("Insert"),
        ),
        // Pointer modifier command: a rendered row supplies its current view
        // index, so no keyboard chord is assigned.
        CommandMeta::new::<SelectToggleAtArgs>(
            CommandId::new("select.toggle_at"),
            "Toggle Selection at Row",
            Category::Selection,
            None,
        ),
        CommandMeta::new::<SelectRangeToArgs>(
            CommandId::new("select.range_to"),
            "Select Range to Row",
            Category::Selection,
            None,
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_up"),
            "Select Range Up",
            Category::Selection,
            Some("Shift+Up"),
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_down"),
            "Select Range Down",
            Category::Selection,
            Some("Shift+Down"),
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_left"),
            "Select Range Left (Thumbnails)",
            Category::Selection,
            Some("Shift+Left"),
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_right"),
            "Select Range Right (Thumbnails)",
            Category::Selection,
            Some("Shift+Right"),
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_first"),
            "Select Range to First Entry",
            Category::Selection,
            Some("Shift+Home"),
        ),
        CommandMeta::new::<SelectRangeMoveArgs>(
            CommandId::new("select.range_last"),
            "Select Range to Last Entry",
            Category::Selection,
            Some("Shift+End"),
        ),
        CommandMeta::new::<SelectRangePageArgs>(
            CommandId::new("select.range_page_up"),
            "Select Range Page Up",
            Category::Selection,
            Some("Shift+PgUp"),
        ),
        CommandMeta::new::<SelectRangePageArgs>(
            CommandId::new("select.range_page_down"),
            "Select Range Page Down",
            Category::Selection,
            Some("Shift+PgDn"),
        ),
        CommandMeta::new::<SelectContextPrepareArgs>(
            CommandId::new("select.context_prepare"),
            "Prepare Context Selection",
            Category::Selection,
            None,
        )
        .internal(),
        CommandMeta::new::<SelectContextValidateArgs>(
            CommandId::new("select.context_validate"),
            "Validate Context Selection",
            Category::Selection,
            None,
        )
        .internal(),
        // Release ends the menu scope and its row target. Marks and cursor
        // stay in place.
        CommandMeta::new::<SelectContextValidateArgs>(
            CommandId::new("select.context_release"),
            "Release Context Selection",
            Category::Selection,
            None,
        )
        .internal(),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.toggle_size"),
            "Toggle Selection and Compute Size",
            Category::Selection,
            Some("Space"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.calculate_all_dir_sizes"),
            "Calculate All Directory Sizes",
            Category::Selection,
            Some("Alt+Shift+Enter"),
        ),
        // Palette/CLI-only command to stop any active space-usage scan and
        // forget its retained results (no default chord).
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.clear_dir_sizes"),
            "Clear Directory Sizes",
            Category::Selection,
            None,
        ),
        CommandMeta::new::<PatternArgs>(
            CommandId::new("select.pattern"),
            "Select by Pattern",
            Category::Selection,
            Some("Num +"),
        ),
        CommandMeta::new::<PatternArgs>(
            CommandId::new("select.pattern_deselect"),
            "Deselect by Pattern",
            Category::Selection,
            Some("Num -"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.invert"),
            "Invert Selection",
            Category::Selection,
            Some("Num *"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.all"),
            "Select All",
            Category::Selection,
            Some("Ctrl+A"),
        ),
        // `pane-mouse-actions` task 1.2: what a plain click on pane background
        // becomes — every mark in the active tab clears and the cursor stays.
        // Pointer-driven, so no default chord (same shape as `select.toggle_at`).
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.clear"),
            "Clear Selection",
            Category::Selection,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.same_extension"),
            "Select Same Extension",
            Category::Selection,
            Some("Alt+Num +"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.deselect_same_extension"),
            "Deselect Same Extension",
            Category::Selection,
            Some("Alt+Num -"),
        ),
        // `pane-operation-reconciliation` task 1.4: replaces the active
        // tab's marks with the surviving, verified sources of the one
        // previous completed-copy selection it remembers
        // (`Workspace::restore_previous_selection`). Bound to `Num /` in the
        // default keymap (`tc-daily-ergonomics`).
        CommandMeta::new::<NoArgs>(
            CommandId::new("select.restore_previous"),
            "Restore Previous Selection",
            Category::Selection,
            Some("Num /"),
        ),
        // ------------------------------------------------------ file ops ---
        //
        // `file.trash` is the recoverable delete (catalog hint: F8). Default
        // keymap binds F8 and Delete to it; permanent delete stays on
        // Shift+Delete only, and keeps saying "permanent" in id and title.
        // Optional `{"destination": …}`: a captured drop target. Null (F5/F6)
        // keeps the other pane's folder.
        CommandMeta::new::<Option<crate::command::TransferArgs>>(
            CommandId::new("file.copy"),
            "Copy to Other Pane",
            Category::File,
            Some("F5"),
        ),
        // UI entry point: the frontend opens the Copy dialog with the chosen
        // item's own path in it, ready for a new name.
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.copy_same_folder"),
            "Copy in Same Folder",
            Category::File,
            Some("Shift+F5"),
        ),
        CommandMeta::new::<Option<crate::command::TransferArgs>>(
            CommandId::new("file.move"),
            "Move to Other Pane",
            Category::File,
            Some("F6"),
        ),
        CommandMeta::new::<ClipboardCaptureArgs>(
            CommandId::new("file.clipboard_copy"),
            "Copy Files to Clipboard",
            Category::File,
            Some("Ctrl+C"),
        ),
        CommandMeta::new::<ClipboardCaptureArgs>(
            CommandId::new("file.clipboard_cut"),
            "Cut Files to Clipboard",
            Category::File,
            Some("Ctrl+X"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.clipboard_paste"),
            "Paste Files",
            Category::File,
            Some("Ctrl+V"),
        ),
        // `pane-operation-reconciliation` task 2.4: the frontend that owns
        // the OS clipboard reports that Quickthorn's Cut offer never reached it (a
        // failed clipboard write) or no longer owns it (a foreign owner found
        // at reconciliation), which ends the pending-cut state
        // (`Workspace::forget_clipboard_offer`). Not a user-facing action —
        // no default chord, and nothing to bind one to.
        //
        // `Category::Panel`, not `Category::File`, and deliberately: that
        // category is "file operations that go through the operation queue",
        // and this one queues nothing, exports nothing and touches no file.
        // What it changes is pane row state — the pending-cut decoration
        // `Row::pending_cut` carries. The catalog already separates id family
        // from category where the two disagree (`shell.open_terminal` is
        // `Category::Panel`; `queue.resume_recovered` is `Category::File`),
        // and the id stays in the `file.clipboard_*` family because that is
        // the offer it is about.
        CommandMeta::new::<Option<ClipboardOfferLostArgs>>(
            CommandId::new("file.clipboard_offer_lost"),
            "Clipboard Cut Offer Lost",
            Category::Panel,
            None,
        )
        .internal(),
        // Not in the `file.` family: it acts on no file and stays available
        // while a folder tree has the keyboard.
        CommandMeta::new::<NoArgs>(
            CommandId::new("clipboard.clear"),
            "Clear Clipboard",
            Category::Ui,
            None,
        )
        .with_description("Privacy: empty the system clipboard, whichever app filled it, and drop a pending Cut. Files are not touched. Clipboard history and clipboard managers keep their own copies."),
        CommandMeta::new::<ClipboardCaptureArgs>(
            CommandId::new("file.copy_path"),
            "Copy Path to Clipboard",
            Category::File,
            None,
        ),
        CommandMeta::new::<ClipboardCaptureArgs>(
            CommandId::new("file.copy_names"),
            "Copy Names to Clipboard",
            Category::File,
            None,
        ),
        // desktop-file-tools task 5.1: UI entry points (ADR-0051 shape).
        // Core does the bounded work behind `Command::PrepareFileTool`; these
        // ids exist so the palette can find them, a keymap can bind them, and
        // the desktop context menu can label them from the live registry.
        // system-file-properties task 5.1: this command usually opens the
        // operating system's own Properties dialog, and falls back to Quickthorn's
        // bounded one when an entry has no OS path or the route is
        // unavailable. Both routes are named — in the DESCRIPTION, which is
        // what this field was added for. The title stays "Properties": it is
        // the Total Commander name docs/tc-migration.md teaches, and a title
        // naming one of two routes would read as a promise on the machines
        // this change is most careful about — a seat with no `FileManager1`,
        // or a user who mostly browses archives and remote mounts, would see
        // "System Dialog" forever on a command that never opens one.
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.properties"),
            "Properties",
            Category::File,
            Some("Alt+Enter"),
        )
        .with_description(
            "Opens the operating system's Properties dialog for the chosen files; \
             falls back to Quickthorn's own bounded dialog, stating why, when an entry \
             has no OS path or the system dialog is unavailable.",
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.open_with"),
            "Open With",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.system_menu"),
            "System Context Menu",
            Category::File,
            Some("Ctrl+Shift+F10"),
        )
        .with_description(
            "Opens the operating system's native context menu (such as Windows Explorer \
             shell extensions) for the chosen items.",
        ),
        CommandMeta::new::<RenameArgs>(
            CommandId::new("file.rename"),
            "Rename in Place",
            Category::File,
            Some("Shift+F6"),
        ),
        CommandMeta::new::<NameArgs>(
            CommandId::new("file.mkdir"),
            "New Directory",
            Category::File,
            Some("F7"),
        ),
        pack,
        unpack,
        archive_test,
        CommandMeta::new::<ChangeAttributesArgs>(
            CommandId::new("file.change_attributes"),
            "Change Attributes",
            Category::File,
            None,
        ),
        CommandMeta::new::<SplitFileArgs>(
            CommandId::new("file.split"),
            "Split File",
            Category::File,
            None,
        ),
        CommandMeta::new::<CombineFilesArgs>(
            CommandId::new("file.combine"),
            "Combine Files",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::CreateLinkArgs>(CommandId::new("file.create_link"),"Create link",Category::File,Some("Ctrl+Shift+F5")),
        CommandMeta::new::<FileCreateArgs>(
            CommandId::new("file.create"),
            "New File",
            Category::File,
            Some("Shift+F4"),
        ),
        CommandMeta::new::<FileEditArgs>(
            CommandId::new("file.edit"),
            "Edit File",
            Category::File,
            Some("F4"),
        ),
        CommandMeta::new::<FileOpenSystemArgs>(
            CommandId::new("file.open_system"),
            "Open With System Viewer",
            Category::File,
            None,
        ),
        CommandMeta::new::<FileActivateArgs>(
            CommandId::new("file.activate"),
            "Open, Enter or Launch",
            Category::File,
            Some("Enter"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.focus"),
            "Focus Command Dock",
            Category::Ui,
            Some("Ctrl+`"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.recall_previous"),
            "Recall Previous Command",
            Category::Ui,
            Some("Ctrl+E"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.history_open"),
            "Open Command History",
            Category::Ui,
            Some("Alt+F8"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.insert_name"),
            "Insert Cursor Name in Command Dock",
            Category::Ui,
            Some("Ctrl+Enter"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.insert_path"),
            "Insert Cursor Path in Command Dock",
            Category::Ui,
            Some("Ctrl+Shift+Enter"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.insert_dir"),
            "Insert Folder Path in Command Dock",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<crate::cmdline::SubmitArgs>(
            CommandId::new("cmdline.run"),
            "Run Command",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<crate::cmdline::SubmitArgs>(
            CommandId::new("cmdline.run_in_terminal"),
            "Run Command in External Terminal",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<crate::cmdline::StopArgs>(
            CommandId::new("cmdline.stop"),
            "Stop Command",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<crate::cmdline::ForgetArgs>(
            CommandId::new("cmdline.history_forget"),
            "Forget Command",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("cmdline.history_clear"),
            "Clear Command History",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("shell.open_terminal"),
            "Open Terminal Here",
            Category::Panel,
            Some("F9"),
        ),
        // vcs-quick-actions: external VCS GUI client launchers (TortoiseGit / TortoiseSVN).
        // All 16 commands ship with no default chords (P3) and accept optional captured scope.
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.commit"),
            "Git: Commit…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to commit the chosen items."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.pull"),
            "Git: Pull…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to pull into this repository."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.push"),
            "Git: Push…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to push this repository."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.log"),
            "Git: Show Log…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to view commit history."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.diff"),
            "Git: Diff…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to diff the selected file."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.revert"),
            "Git: Revert…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to review and revert changes."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.fetch"),
            "Git: Fetch…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to fetch remote updates."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.git.add"),
            "Git: Add…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external Git GUI client to add untracked items."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.commit"),
            "SVN: Commit…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to commit the chosen items."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.update"),
            "SVN: Update…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to update the working copy."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.log"),
            "SVN: Show Log…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to view revision history."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.diff"),
            "SVN: Diff…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to diff the selected file."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.revert"),
            "SVN: Revert…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to review and revert changes."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.lock"),
            "SVN: Lock…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to lock the chosen items."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.unlock"),
            "SVN: Unlock…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to unlock the chosen items."),
        CommandMeta::new::<VcsQuickActionArgs>(
            CommandId::new("vcs.svn.add"),
            "SVN: Add…",
            Category::File,
            None,
        )
        .with_description("Opens the installed external SVN GUI client to add unversioned items."),
        CommandMeta::new::<UserCommandRunArgs>(
            CommandId::new("user_command.run"),
            "Run User Command",
            Category::File,
            None,
        )
        .with_description("Runs a saved external command from your user-owned commands.toml with safe argument substitution.")
        .with_binding_args::<UserCommandBindingArgs>(),
        // confirm-trash-delete task 1.2: `TrashArgs`, not `NoArgs` — a
        // `confirmed` flag defaulting to unconfirmed, gated by `[safety]
        // confirm_trash` (workspace::commands' handler), and independently
        // refused whenever any chosen target cannot resolve an OS path
        // (ADR-0029's permanent-delete fallback), regardless of that
        // setting. It deserializes from `null` exactly like `NoArgs` did, so
        // the shipped F8/Delete chords above still dispatch unchanged; see
        // `TrashArgs`'s doc comment for why that matters here specifically
        // (`Registry::validate_args` would refuse to let this id be rebound
        // otherwise).
        CommandMeta::new::<TrashArgs>(
            CommandId::new("file.trash"),
            "Delete to Trash",
            Category::File,
            Some("F8"),
        ),
        // Task 7.1 (phase-7-i-config-surface): `DeletePermanentArgs`, not
        // `NoArgs` — a `confirmed` flag defaulting to unconfirmed, gated by
        // `[safety] confirm_permanent_delete` (workspace::commands' handler).
        // It deserializes from `null` exactly like `NoArgs` did, so the
        // shipped `Shift+Delete` chord above still dispatches unchanged; see
        // `DeletePermanentArgs`'s doc comment for why that matters here
        // specifically (`Registry::validate_args` would refuse to let this
        // id be rebound otherwise).
        CommandMeta::new::<DeletePermanentArgs>(
            CommandId::new("file.delete_permanent"),
            "Delete Permanently",
            Category::File,
            Some("Shift+Delete"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.undo"),
            "Undo File Operation",
            Category::File,
            Some("Ctrl+Z"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.redo"),
            "Redo File Operation",
            Category::File,
            Some("Ctrl+Y"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("managed.storage"), "Developer Storage", Category::Ui, None,
        ).with_description("Protect free space and review developer files where they are."),
        CommandMeta::new::<NoArgs>(
            CommandId::new("managed.view"), "Managed Folders", Category::Ui, None,
        ).with_description("Report managed folders, review cleanup and return folders from quarantine."),
        CommandMeta::new::<NoArgs>(
            CommandId::new("managed.tools"), "Managed Folder Tools", Category::Ui, None,
        ).with_description("Open the tools used to set up managed session folders."),
        CommandMeta::new::<quickthorn_api::ManagedPathArgs>(
            CommandId::new("managed.open"), "Open Managed Folder", Category::Navigation, None,
        ).internal(),
        CommandMeta::new::<quickthorn_api::ManagedPathArgs>(
            CommandId::new("managed.pin"), "Keep Managed Folder", Category::File, None,
        ).internal(),
        CommandMeta::new::<quickthorn_api::ManagedPathArgs>(
            CommandId::new("managed.unpin"), "Remove Managed Folder Pin", Category::File, None,
        ).internal(),
        CommandMeta::new::<quickthorn_api::ManagedPlanQuery>(
            CommandId::new("managed.plan"), "Review Managed Cleanup", Category::File, None,
        ).internal(),
        CommandMeta::new::<quickthorn_api::ManagedConfirmArgs>(
            CommandId::new("managed.apply"), "Apply Reviewed Cleanup", Category::File, None,
        ).internal(),
        CommandMeta::new::<quickthorn_api::ManagedRestoreCommand>(
            CommandId::new("managed.restore"), "Return Folder from Quarantine", Category::File, None,
        ).internal(),
        CommandMeta::new::<MultiRenameArgs>(
            CommandId::new("file.multi_rename.preview"),
            "Multi-Rename Preview",
            Category::File,
            Some("Ctrl+M"),
        ),
        CommandMeta::new::<MultiRenameArgs>(
            CommandId::new("file.multi_rename.apply"),
            "Multi-Rename Apply",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::MultiRenamePreset>(
            CommandId::new("file.multi_rename.preset_save"),
            "Save Multi-Rename Preset",
            Category::File,
            None,
        ),
        CommandMeta::new::<NameArgs>(
            CommandId::new("file.multi_rename.preset_load"),
            "Load Multi-Rename Preset",
            Category::File,
            None,
        ),
        CommandMeta::new::<NameArgs>(
            CommandId::new("file.multi_rename.preset_delete"),
            "Delete Multi-Rename Preset",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.multi_rename.edit_names_begin"),
            "Edit Multi-Rename Names",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.multi_rename.edit_names_import"),
            "Reload Multi-Rename Names",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.multi_rename.cancel"),
            "Cancel Multi-Rename Preview",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("file.multi_rename.undo"),
            "Multi-Rename Undo",
            Category::File,
            None,
        ),
        // Frontend-owned job panel entry point. Core resolves the command;
        // the caller opens its local presentation after successful dispatch.
        CommandMeta::new::<NoArgs>(
            CommandId::new("queue.panel_open"),
            "Open Job Panel",
            Category::Ui,
            None,
        ),
        // Queue control reachable through the registry (job panel / palette).
        // Unbound by default: the job panel supplies the job-specific
        // control. `Category::File` keeps it behind the same "goes through
        // the operation queue" gate the desktop shell uses for write refuse.
        CommandMeta::new::<JobIdArgs>(
            CommandId::new("queue.resume_recovered"),
            "Resume Recovered Job",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("queue.clear_history"),
            "Clear Operations History",
            Category::File,
            None,
        )
        .with_description("Remove all finished operations from History without affecting active work or Undo."),
        CommandMeta::new::<JobIdArgs>(
            CommandId::new("queue.retry_failed"),
            "Retry Failed Items",
            Category::File,
            None,
        )
        .with_description("Submit a new operation for the recorded failures of a finished job."),
        CommandMeta::new::<RevealJobArgs>(
            CommandId::new("queue.reveal"),
            "Show Operation Source or Destination",
            Category::Navigation,
            None,
        )
        .with_description("Open the folder of a finished operation's first item with the cursor on it."),
        // --- Locations (Phase 5 Tier 1) ---------------------------------
        // Product path for Alt+F1/F2 drive selection: list mounts, then open
        // one into a pane. Frontends render the menu; `panel.drive_menu` is
        // the keymap chord id (UI entry-point no-op) that opens that menu.
        CommandMeta::new::<LocationsListArgs>(
            CommandId::new("locations.list"),
            "List Locations",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsOpenArgs>(
            CommandId::new("locations.open"),
            "Open Location",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsOpenSmbAssistArgs>(
            CommandId::new("locations.open_smb_assist"),
            "Open SMB Share with OS",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsConnectArgs>(
            CommandId::new("locations.connect"),
            "Connect SFTP Location",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<PaneArgs>(
            CommandId::new("locations.browse_network"),
            "Browse Network",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsBrowseSharesArgs>(
            CommandId::new("locations.browse_shares"),
            "Browse SMB Shares",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsDisconnectArgs>(
            CommandId::new("locations.disconnect"),
            "Disconnect Remote Location",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<LocationsDiscoverArgs>(
            CommandId::new("locations.discover"),
            "Discover LAN Services",
            Category::Navigation,
            None,
        ),
        // Explicit Refresh / Stop search for one view of the Nearby
        // catalogue. Refreshes coalesce into the one in-flight round; a stop
        // detaches only the naming view's interest.
        CommandMeta::new::<DiscoverySubscriberArgs>(
            CommandId::new("locations.refresh_discovery"),
            "Refresh Nearby Discovery",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<DiscoverySubscriberArgs>(
            CommandId::new("locations.stop_discovery"),
            "Stop Nearby Discovery Search",
            Category::Navigation,
            None,
        ),
        // --- Saved connections (Phase 5 connection manager) -------------
        CommandMeta::new::<NoArgs>(
            CommandId::new("connections.list"),
            "List Saved Connections",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionsSaveArgs>(
            CommandId::new("connections.save"),
            "Save Connection",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<ConnectionsDeleteArgs>(
            CommandId::new("connections.delete"),
            "Delete Saved Connection",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<ConnectionsConnectArgs>(
            CommandId::new("connections.connect"),
            "Connect Saved Location",
            Category::Navigation,
            None,
        ),
        // --- Stable-ID record mutations (workspace-network-connections 2.2):
        // the mutation identity is the opaque record id, not the nickname.
        CommandMeta::new::<ConnectionsCreateArgs>(
            CommandId::new("connections.create"),
            "Create Saved Connection",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<ConnectionsUpdateArgs>(
            CommandId::new("connections.update"),
            "Update Saved Connection",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<ConnectionsRenameArgs>(
            CommandId::new("connections.rename"),
            "Rename Saved Connection",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<ConnectionsForgetArgs>(
            CommandId::new("connections.forget"),
            "Forget Saved Connection",
            Category::Navigation,
            None,
        ),
        // --- Observable connection attempts (workspace-network-connections
        // 3.1/3.2): the caller names the attempt; core owns its typed stage,
        // generation, deadline and retained outcome.
        CommandMeta::new::<ConnectionAttemptBeginArgs>(
            CommandId::new("connections.attempt.begin"),
            "Begin Connection Attempt",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptCancelArgs>(
            CommandId::new("connections.attempt.cancel"),
            "Cancel Connection Attempt",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptOpenArgs>(
            CommandId::new("connections.attempt.open"),
            "Open Connected Attempt",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptRetryArgs>(
            CommandId::new("connections.attempt.retry_save"),
            "Retry Shortcut Save",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptKeychainArgs>(
            CommandId::new("connections.attempt.retry_keychain"),
            "Retry Password Storage",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptRetryArgs>(
            CommandId::new("connections.attempt.retry_listing"),
            "Retry Folder Listing",
            Category::Navigation,
            None,
        )
        .internal(),
        CommandMeta::new::<ConnectionAttemptRetryArgs>(
            CommandId::new("connections.attempt.retry_open"),
            "Retry Open Connected Location",
            Category::Navigation,
            None,
        )
        .internal(),
        // --- Find files (Phase 6) ---------------------------------------
        CommandMeta::new::<FindStartArgs>(
            CommandId::new("find.start"),
            "Find Files",
            Category::Navigation,
            Some("Alt+F7"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("find.cancel"),
            "Cancel Find Files",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("find.stop"),
            "Stop Find Files",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<FindJumpArgs>(
            CommandId::new("find.jump"),
            "Jump to Find Hit",
            Category::Navigation,
            None,
        ),
        // workspace-find-redesign 7.4: the Find dialog's result refinement
        // and cursor, by stable hit id. No default bindings.
        CommandMeta::new::<FindRefineArgs>(
            CommandId::new("find.refine"),
            "Refine Find Results",
            Category::Navigation,
            None,
        )
        .with_description(
            "Filters and sorts every collected find hit (name/path text; discovery,              name, size or modified order) without searching again. Applies to the              Find dialog's results; Show in pane still shows every collected hit.",
        ),
        CommandMeta::new::<FindSetCursorArgs>(
            CommandId::new("find.set_cursor"),
            "Set Find Result Cursor",
            Category::Navigation,
            None,
        )
        .with_description(
            "Moves the find result cursor to one hit, named by its id within its              search; a replaced search or unknown hit is refused.",
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("find.feed_to_listbox"),
            "Feed Find Hits to Listbox",
            Category::Navigation,
            None,
        ),
        // workspace-find-redesign 2.1: the non-navigating exit from a fed
        // pane. No default binding — the spec adds no global chord; Commands
        // (desktop, TUI) and the pane's Close results button reach it.
        CommandMeta::new::<FindCloseResultsArgs>(
            CommandId::new("find.close_results"),
            "Close Find Results",
            Category::Navigation,
            None,
        )
        .with_description(
            "Returns a tab showing find results to its own folder listing, keeping \
             its cursor, selection, filter, sort and history; the search stays \
             available. Available when the tab shows find results; otherwise \
             does nothing. Omitting the tab addresses the active tab.",
        ),
        // workspace-find-redesign 7.1: named criteria in the saved-search
        // store. No bindings — the Find dialog's Saved page (and scripts)
        // invoke them with arguments; none of them touches the running
        // search.
        CommandMeta::new::<FindSavedSaveArgs>(
            CommandId::new("find.saved.save"),
            "Save Find Criteria",
            Category::Navigation,
            None,
        )
        .with_description(
            "Stores find criteria under a name without running them; the current              search and its results stay as they are.",
        ),
        CommandMeta::new::<FindSavedRenameArgs>(
            CommandId::new("find.saved.rename"),
            "Rename Saved Search",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<FindSavedDeleteArgs>(
            CommandId::new("find.saved.delete"),
            "Delete Saved Search",
            Category::Navigation,
            None,
        )
        .with_description(
            "Removes a saved search; a search that is running keeps running.",
        ),
        // workspace-find-redesign 7.2: empty the recent-searches history.
        // Recording itself is the `[find] record_recent_searches` setting.
        CommandMeta::new::<NoArgs>(
            CommandId::new("find.recent.clear"),
            "Clear Recent Searches",
            Category::Navigation,
            None,
        )
        .with_description(
            "Forgets the recently submitted find criteria; recording stays as set and the              current search and its results stay as they are.",
        ),
        CommandMeta::new::<Option<quickthorn_api::CompareFilesArgs>>(
            CommandId::new("compare.files"),
            "Compare Files by Content",
            Category::File,
            None,
        ),
        // git-quick-view-diff: read-only Git views of the cursor file. No
        // default chords; the palette and frontend screens reach them.
        CommandMeta::new::<NoArgs>(
            CommandId::new("git.file_history"),
            "Git: File History",
            Category::File,
            None,
        )
        .with_description(
            "Lists the commits that changed the file under the cursor, following renames.",
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("git.quick_view_diff"),
            "Git: Quick View Diff",
            Category::File,
            None,
        )
        .with_description(
            "Switches Quick View between the file and its staged or unstaged Git diff.",
        ),
        CommandMeta::new::<Option<quickthorn_api::OpenGitRevisionArgs>>(
            CommandId::new("git.open_revision"),
            "Git: Open Revision…",
            Category::File,
            None,
        )
        .with_description(
            "Opens a Git commit, branch, or tag as a read-only folder in the opposite pane.",
        ),
        CommandMeta::new::<Option<quickthorn_api::GitStageArgs>>(
            CommandId::new("git.stage"),
            "Git: Stage Files",
            Category::File,
            None,
        )
        .with_description(
            "Stages marked whole files via Git and rescans status (not part of Quickthorn's file undo).",
        ),
        CommandMeta::new::<Option<quickthorn_api::GitUnstageArgs>>(
            CommandId::new("git.unstage"),
            "Git: Unstage Files",
            Category::File,
            None,
        )
        .with_description(
            "Unstages marked whole files via Git and rescans status (not part of Quickthorn's file undo).",
        ),
        CommandMeta::new::<Option<quickthorn_api::OpenGitWorktreeArgs>>(
            CommandId::new("git.open_worktree"),
            "Git: Open Sibling Worktree…",
            Category::File,
            None,
        )
        .with_description(
            "Opens another worktree of the current Git repository in the opposite pane at the same relative folder.",
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("compare.cancel"),
            "Cancel File Comparison",
            Category::File,
            None,
        ),
        CommandMeta::new::<Option<quickthorn_api::SyncStartArgs>>(
            CommandId::new("sync.start"), "Compare Directory Trees", Category::File, None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("sync.cancel"), "Cancel Directory Comparison", Category::File, None,
        ),
        CommandMeta::new::<quickthorn_api::SyncSetActionArgs>(
            CommandId::new("sync.set_action"), "Change Synchronization Action", Category::File, None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("sync.preview"), "Preview Synchronization Plan", Category::File, None,
        ),
        CommandMeta::new::<quickthorn_api::SyncApplyArgs>(
            CommandId::new("sync.apply"), "Apply Reviewed Synchronization Plan", Category::File, None,
        ),
        // --- Internal viewer (Phase 6) ---------------------------------
        CommandMeta::new::<ViewOpenArgs>(
            CommandId::new("view.open"),
            "View File",
            Category::File,
            Some("F3"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("view.close"),
            "Close Viewer",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewSetModeArgs>(
            CommandId::new("view.set_mode"),
            "Viewer Mode",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewGotoArgs>(
            CommandId::new("view.goto"),
            "Viewer Goto Offset",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewSearchArgs>(
            CommandId::new("view.search"),
            "Search Viewer",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewSearchNavigateArgs>(
            CommandId::new("view.search_next"),
            "Next Viewer Match",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewSearchNavigateArgs>(
            CommandId::new("view.search_previous"),
            "Previous Viewer Match",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewTargetArgs>(
            CommandId::new("view.search_clear"),
            "Clear Viewer Search",
            Category::File,
            None,
        ),
        CommandMeta::new::<ViewGotoLineArgs>(
            CommandId::new("view.goto_line"),
            "Viewer Goto Line",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::ViewPdfPageArgs>(
            CommandId::new("view.pdf_page"),
            "Navigate PDF Page",
            Category::File,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("view.quick_search_open"),
            "Search in Preview",
            Category::File,
            Some("Ctrl+Shift+F"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("view.quick_toggle"),
            "Toggle Quick View",
            Category::File,
            None,
        ),
        // --- UI settings (Phase 7) ---------------------------------------
        // No default binding: whether the cycle gets a chord is deferred to
        // the config-UI change, when a picker exists to advertise it.
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.theme_cycle"),
            "Cycle Theme",
            Category::Ui,
            None,
        ),
        // Palette route to the "Row hover highlight" toggle (`settings-ux.md` rule 9).
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.row_hover_toggle"),
            "Toggle Row Hover Highlight",
            Category::Ui,
            None,
        ),
        // Palette route to the "Verify copies" setting (settings-ux rule 9);
        // no default chord.
        CommandMeta::new::<NoArgs>(
            CommandId::new("transfer.verify_toggle"),
            "Toggle Verify Copies",
            Category::Ui,
            None,
        ),
        // Phase 7-ii task 3.3: the Config UI overlay's entry point
        // (ADR-0051 shape — a successful no-op; the shell opens the
        // overlay after a successful execute, same as `palette.open` /
        // `nav.history_list` / `panel.drive_menu`). No default binding —
        // Total Commander has no settings chord to be compatible with, and
        // inventing one (e.g. `Ctrl+,`) would be a modern-convention chord
        // with no TC precedent; palette-reachable is enough for this
        // slice, a menu affordance is a later slice's job.
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.settings_open"),
            "Open Settings",
            Category::Ui,
            None,
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.help_open"),
            "Keyboard Help",
            Category::Ui,
            Some("F1"),
        ),
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.check_updates"),
            "Check for Updates",
            Category::Ui,
            None,
        )
        .with_description("Ask GitHub whether a newer version of Quickthorn has been released. Nothing is downloaded or installed."),
        CommandMeta::new::<NoArgs>(
            CommandId::new("ui.pane_details_open"),
            "Inspect Pane Details",
            Category::Ui,
            None,
        ),
        // Phase 7-iii task 6.3: connection manager overlay entry point
        // (ADR-0051 shape — successful no-op; shell opens the overlay after
        // execute). No default binding — V2 D12 / palette-reachable only.
        CommandMeta::new::<NoArgs>(
            CommandId::new("connections.manager_open"),
            "Open Connection Manager",
            Category::Ui,
            None,
        ),
        // --- Trash browser (trash-browse-and-restore) --------------------
        // Discoverable in the command palette with no default global chords;
        // Trash-route chord meanings (F8/Delete, Shift+Delete, F6) come from
        // core route dispatch so the default keymap stays unchanged.
        CommandMeta::new::<Option<quickthorn_api::TrashOpenArgs>>(
            CommandId::new("trash.open"),
            "Open Trash",
            Category::Navigation,
            None,
        ),
        CommandMeta::new::<quickthorn_api::TrashRestoreArgs>(
            CommandId::new("trash.restore"),
            "Restore from Trash",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::TrashRestoreToArgs>(
            CommandId::new("trash.restore_to"),
            "Restore from Trash to Other Pane",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::TrashPurgeArgs>(
            CommandId::new("trash.purge"),
            "Delete Permanently from Trash",
            Category::File,
            None,
        ),
        CommandMeta::new::<quickthorn_api::TrashEmptyArgs>(
            CommandId::new("trash.empty"),
            "Empty Trash Permanently",
            Category::File,
            None,
        ),
    ];
    finish_catalog(commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;

    /// Test-suite speed: every keymap load, rebind, preview and registry build
    /// reads the catalog, and regenerating its schemas each time cost tens of
    /// milliseconds per call. It is built once and shared.
    #[test]
    fn catalog_is_built_once_and_owned_copies_match_it() {
        let first = phase2a_catalog();
        assert!(std::ptr::eq(first, phase2a_catalog()));
        let owned = phase2a_commands();
        assert_eq!(owned.len(), first.len());
        assert!(owned
            .iter()
            .zip(first)
            .all(|(a, b)| a.id == b.id && a.args_schema == b.args_schema));
    }

    /// Load the full catalog into a real [`Registry`] — the same
    /// integration path group 4's keymap loader will use to validate
    /// bindings, exercised here with a unit dispatch context since nothing
    /// in this group ever dispatches through it.
    fn build_registry() -> Registry<()> {
        let mut registry = Registry::<()>::new();
        for meta in phase2a_commands() {
            registry
                .register_meta(meta)
                .expect("catalog ids must be unique");
        }
        registry
    }

    #[test]
    fn catalog_registers_without_duplicate_ids() {
        let registry = build_registry();
        assert_eq!(registry.enumerate().len(), phase2a_commands().len());
    }

    #[test]
    fn select_range_to_is_discoverable_with_typed_args_and_no_default_chord() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "select.range_to")
            .expect("select.range_to must be catalogued");
        assert_eq!(meta.title, "Select Range to Row");
        assert_eq!(meta.category, Category::Selection);
        assert_eq!(meta.default_binding, None);
        let schema = serde_json::to_value(&meta.args_schema).expect("schema serializes");
        assert_eq!(schema["required"], serde_json::json!(["index"]));
        assert_eq!(schema["properties"]["index"]["type"], "integer");
        assert_eq!(schema["properties"]["additive"]["type"], "boolean");
    }

    #[test]
    fn select_context_commands_are_discoverable_without_a_default_chord() {
        let registry = build_registry();
        for (id, title) in [
            ("select.context_prepare", "Prepare Context Selection"),
            ("select.context_validate", "Validate Context Selection"),
            ("select.context_release", "Release Context Selection"),
        ] {
            let meta = registry
                .enumerate()
                .into_iter()
                .find(|meta| meta.id.as_str() == id)
                .unwrap_or_else(|| panic!("{id} must be catalogued"));
            assert_eq!(meta.title, title);
            assert_eq!(meta.category, Category::Selection);
            assert_eq!(meta.default_binding, None);
        }
    }

    #[test]
    fn select_toggle_at_is_discoverable_with_index_args_and_no_default_chord() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "select.toggle_at")
            .expect("select.toggle_at must be catalogued");
        assert_eq!(meta.title, "Toggle Selection at Row");
        assert_eq!(meta.category, Category::Selection);
        assert_eq!(meta.default_binding, None);
        let schema = serde_json::to_value(&meta.args_schema).expect("schema serializes");
        assert_eq!(schema["required"], serde_json::json!(["index"]));
        assert_eq!(schema["properties"]["index"]["type"], "integer");
    }

    /// command-registry spec, "Phase-2A command coverage" scenario: exact
    /// ids named there, plus every selection command this phase registers.
    #[test]
    fn coverage_scenario_ids_are_all_present() {
        let registry = build_registry();
        let ids: std::collections::HashSet<&str> =
            registry.enumerate().iter().map(|m| m.id.as_str()).collect();

        for expected in [
            "panel.switch",
            "nav.enter",
            "nav.parent",
            "nav.root",
            "nav.refresh",
            "tab.new",
            "tab.close",
            "nav.history_back",
            "nav.history_list",
            "panel.swap",
            "panel.drive_menu",
            "panel.toggle_hidden",
            "nav.open_in_other_pane",
            "nav.quick_filter",
            "ui.quick_filter_open",
            "ui.path_edit_open",
            "select.toggle",
            "select.toggle_size",
            "select.pattern",
            "select.pattern_deselect",
            "select.invert",
            "select.all",
            "select.restore_previous",
            "select.context_prepare",
            "select.context_validate",
            "select.context_release",
            "locations.list",
            "locations.open",
            "locations.connect",
            "locations.browse_shares",
            "locations.disconnect",
            "locations.discover",
            "connections.list",
            "connections.save",
            "connections.delete",
            "connections.connect",
            "find.start",
            "find.cancel",
            "find.jump",
            "find.feed_to_listbox",
            "file.edit",
            "file.activate",
            "shell.open_terminal",
            "view.open",
            "view.close",
            "view.set_mode",
            "view.goto",
            "view.quick_toggle",
        ] {
            assert!(
                ids.contains(expected),
                "missing required command id `{expected}`"
            );
        }
    }

    /// The inverse of what this test used to assert.
    ///
    /// It read `no_file_operation_command_is_registered`, and it was right to:
    /// a registered id that dispatches to nothing is worse than an absent one,
    /// because a palette offers it and a keymap binds it. The engine now
    /// exists, so the rule flips — the named set must be there, and nothing
    /// may be registered that no engine backs.
    #[test]
    fn every_file_operation_command_is_registered() {
        let registry = build_registry();
        let ids: Vec<&str> = registry.enumerate().iter().map(|m| m.id.as_str()).collect();

        for expected in [
            "file.copy",
            "file.move",
            "file.rename",
            "file.mkdir",
            "file.pack",
            "file.change_attributes",
            "file.split",
            "file.combine",
            "file.create",
            "file.delete_permanent",
            "file.trash",
            "file.undo",
            "file.redo",
            "file.activate",
            "file.multi_rename.preview",
            "file.multi_rename.apply",
            "file.multi_rename.undo",
        ] {
            assert!(
                ids.contains(&expected),
                "missing required command id `{expected}`"
            );
        }
    }

    #[test]
    fn global_file_undo_is_discoverable_with_ctrl_z_and_no_args() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "file.undo")
            .expect("file.undo must be registered");

        assert_eq!(meta.title, "Undo File Operation");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, Some("Ctrl+Z"));
        assert_eq!(
            meta.args_schema,
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>()
        );
    }

    #[test]
    fn global_file_redo_is_discoverable_with_ctrl_y_and_no_args() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "file.redo")
            .expect("file.redo must be registered");

        assert_eq!(meta.title, "Redo File Operation");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, Some("Ctrl+Y"));
        assert_eq!(
            meta.args_schema,
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>()
        );
    }

    /// command-registry: `file.create` is discoverable with NameArgs (non-empty
    /// name) — catalog registration only; the workspace handler is task 2.3.
    #[test]
    fn file_create_is_enumerable_with_name_args_schema() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.create")
            .expect("file.create must be in the catalog");
        assert_eq!(meta.title, "New File");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, Some("Shift+F4"));
        let create_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<FileCreateArgs>();
        assert_eq!(
            meta.args_schema, create_args_schema,
            "file.create must use FileCreateArgs schema"
        );
        let rendered = serde_json::to_string(&meta.args_schema).expect("schema serializes");
        assert!(
            rendered.contains("\"name\"") && rendered.contains("\"open_in_editor\""),
            "file.create's schema must mention `name` and optional `open_in_editor`, got {rendered}"
        );
    }

    /// command-registry / open-terminal: `shell.open_terminal` is discoverable
    /// with NoArgs and F9 default binding.
    #[test]
    fn shell_open_terminal_is_enumerable_with_no_args_and_f9_default() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "shell.open_terminal")
            .expect("shell.open_terminal must be in the catalog");
        assert_eq!(meta.title, "Open Terminal Here");
        assert_eq!(meta.category, Category::Panel);
        assert_eq!(meta.default_binding, Some("F9"));
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);

        let ranked = registry.fuzzy_match("Terminal");
        assert!(
            ranked
                .iter()
                .any(|m| m.id.as_str() == "shell.open_terminal"),
            "fuzzy must find shell.open_terminal for a subsequence of its title"
        );
    }

    /// command-registry / external-editor: `file.edit` is discoverable with
    /// optional path args and F4 default binding.
    #[test]
    fn file_edit_is_enumerable_with_optional_path_and_f4_default() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.edit")
            .expect("file.edit must be in the catalog");
        assert_eq!(meta.title, "Edit File");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, Some("F4"));
        let edit_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<FileEditArgs>();
        assert_eq!(meta.args_schema, edit_schema);

        let ranked = registry.fuzzy_match("Edit");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "file.edit"),
            "fuzzy must find file.edit for a subsequence of its title"
        );
    }

    /// command-registry / system-open: `file.open_system` is discoverable
    /// with optional path args, `Category::File`, and NO default binding
    /// (palette + document-card button only).
    #[test]
    fn file_open_system_is_enumerable_with_optional_path_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.open_system")
            .expect("file.open_system must be in the catalog");
        assert_eq!(meta.title, "Open With System Viewer");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, None);
        let open_system_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<FileOpenSystemArgs>();
        assert_eq!(meta.args_schema, open_system_schema);

        let ranked = registry.fuzzy_match("Open With System");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "file.open_system"),
            "fuzzy must find file.open_system for a subsequence of its title"
        );
    }

    /// archive-pack / command-registry: `file.pack` exposes its name and optional encryption inputs.
    #[test]
    fn file_pack_is_enumerable_with_pack_args_schema() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.pack")
            .expect("file.pack must be in the catalog");
        assert_eq!(meta.title, "Pack to Other Pane");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, Some("Alt+F5"));
        let pack_args_schema = schemars::gen::SchemaGenerator::default()
            .into_root_schema_for::<quickthorn_api::PackArgs>();
        assert_eq!(
            meta.args_schema, pack_args_schema,
            "file.pack must expose its typed packing arguments"
        );
    }

    /// confirm-trash-delete task 1.2: `file.trash` now carries a `confirmed`
    /// flag ([`TrashArgs`]), not [`NoArgs`] — mirroring
    /// `delete_permanent_uses_the_delete_permanent_args_schema_not_no_args`
    /// below for the same reason: the shipped F8/Delete chords dispatch with
    /// no args at all, so `null` must still parse (proven directly against
    /// the deserializer in `command::args`'s tests, and against a live
    /// dispatch in `quickthorn-core/tests/file_commands.rs`).
    #[test]
    fn file_trash_uses_trash_args_schema_not_no_args() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.trash")
            .expect("file.trash must be in the catalog");
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        let trash_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<TrashArgs>();
        assert_ne!(
            meta.args_schema, no_args_schema,
            "file.trash must take a confirmation argument, not NoArgs"
        );
        assert_eq!(meta.args_schema, trash_schema);
        assert_eq!(meta.default_binding, Some("F8"));
    }

    /// command-registry: trash is discoverable; its identity must not claim
    /// permanence. `Query::Commands` enumerates the registry verbatim.
    #[test]
    fn file_trash_is_registered_and_does_not_claim_permanence() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.trash")
            .expect("file.trash must be in the catalog");
        let title = meta.title.to_ascii_lowercase();
        assert!(
            !title.contains("permanent"),
            "file.trash title must not claim permanence, got {:?}",
            meta.title
        );
        assert!(
            title.contains("trash"),
            "file.trash title should name trash so the palette is honest, got {:?}",
            meta.title
        );
    }

    /// Permanent delete stays explicitly permanent in id and title — the
    /// companion of `file.trash`, so neither can be mistaken for the other.
    #[test]
    fn permanent_delete_still_names_permanence() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.delete_permanent")
            .expect("file.delete_permanent must stay registered");
        let id = meta.id.as_str().to_ascii_lowercase();
        let title = meta.title.to_ascii_lowercase();
        assert!(
            id.contains("permanent") && title.contains("permanent"),
            "`{}` must keep saying it is permanent (title {:?})",
            meta.id.as_str(),
            meta.title
        );
    }

    /// Task 7.1: `file.delete_permanent` now carries a `confirmed` flag
    /// ([`DeletePermanentArgs`]), not [`NoArgs`] — but its schema must still
    /// let a bare `null` through (asserted directly against the deserializer
    /// in `command::args`'s tests, and against a live dispatch in
    /// `quickthorn-core/tests/file_commands.rs`), or the shipped `Shift+Delete`
    /// chord breaks at keypress.
    #[test]
    fn delete_permanent_uses_the_delete_permanent_args_schema_not_no_args() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.delete_permanent")
            .expect("file.delete_permanent must stay registered");
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        let delete_permanent_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<DeletePermanentArgs>();
        assert_ne!(
            meta.args_schema, no_args_schema,
            "file.delete_permanent must take a confirmation argument, not NoArgs"
        );
        assert_eq!(meta.args_schema, delete_permanent_schema);
        assert_eq!(meta.default_binding, Some("Shift+Delete"));
    }

    #[test]
    fn pattern_taking_commands_do_not_use_the_no_args_schema() {
        let registry = build_registry();
        let enumerated = registry.enumerate();
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();

        for id in [
            "nav.quick_filter",
            "select.pattern",
            "select.pattern_deselect",
        ] {
            let meta = enumerated
                .iter()
                .find(|m| m.id.as_str() == id)
                .unwrap_or_else(|| panic!("`{id}` missing from the catalog"));
            assert_ne!(
                meta.args_schema, no_args_schema,
                "`{id}` must take a pattern argument, not NoArgs"
            );
        }
    }

    #[test]
    fn hotlist_go_schema_names_its_target_field() {
        let registry = build_registry();
        let enumerated = registry.enumerate();
        let meta = enumerated
            .iter()
            .find(|m| m.id.as_str() == "hotlist.go")
            .expect("hotlist.go missing from the catalog");
        let rendered = serde_json::to_string(&meta.args_schema).expect("schema serializes");
        assert!(
            rendered.contains("\"name\""),
            "hotlist.go's schema must mention its `name` field, got {rendered}"
        );
    }

    #[test]
    fn hotlist_add_has_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "hotlist.add")
            .expect("hotlist.add missing from the catalog");
        assert_eq!(meta.default_binding, None);
    }

    #[test]
    fn user_command_run_is_registered_with_validated_binding_args() {
        let registry = crate::build_registry().expect("workspace registry");
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "user_command.run")
            .expect("user_command.run missing from the catalog");
        assert_eq!(meta.default_binding, None);
        assert!(
            meta.binding_args_schema.is_some(),
            "user_command.run must expose binding_args_schema"
        );
        registry
            .validate_binding_args(
                "user_command.run",
                &serde_json::json!({ "id": "git-status" }),
            )
            .expect("valid user command binding id must pass");
        registry
            .validate_binding_args("user_command.run", &serde_json::json!({ "id": "Bad ID!" }))
            .expect_err("invalid user command binding id must fail");
    }

    /// Group 4 P3 audit fix: `panel.drive_menu` and `nav.open_in_other_pane`
    /// must take a pane argument (`PaneArgs`), not `NoArgs` — otherwise
    /// `Alt+F1`/`Alt+F2` and `Ctrl+Left`/`Ctrl+Right` have no way to
    /// disambiguate which pane they target.
    #[test]
    fn pane_targeted_commands_use_the_pane_args_schema() {
        let registry = build_registry();
        let enumerated = registry.enumerate();
        let pane_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<PaneArgs>();
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();

        for id in ["panel.drive_menu", "nav.open_in_other_pane"] {
            let meta = enumerated
                .iter()
                .find(|m| m.id.as_str() == id)
                .unwrap_or_else(|| panic!("`{id}` missing from the catalog"));
            assert_ne!(
                meta.args_schema, no_args_schema,
                "`{id}` must take a pane argument, not NoArgs"
            );
            assert_eq!(
                meta.args_schema, pane_args_schema,
                "`{id}` must use the shared PaneArgs schema"
            );
        }
    }

    /// Group 4 P3 audit fix: `nav.history_list` (`Alt+Down`) is a distinct
    /// command from `nav.history_back`/`nav.history_forward` — the §7.1 row
    /// the catalog was missing.
    #[test]
    fn history_list_is_distinct_from_back_and_forward() {
        let registry = build_registry();
        let enumerated = registry.enumerate();
        let meta = enumerated
            .iter()
            .find(|m| m.id.as_str() == "nav.history_list")
            .expect("nav.history_list missing from the catalog");
        assert_eq!(meta.category, Category::History);
        assert_eq!(meta.default_binding, Some("Alt+Down"));
    }

    /// command-registry spec (phase-3b): recovered-resume is enumerable with
    /// title, category, and a job-id argument schema.
    #[test]
    fn recovered_resume_is_enumerable_with_job_id_schema() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "queue.resume_recovered")
            .expect("queue.resume_recovered missing from the catalog");
        assert!(!meta.title.is_empty(), "title must be discoverable");
        assert_eq!(meta.category, Category::File);
        let job_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<JobIdArgs>();
        assert_eq!(
            meta.args_schema, job_args_schema,
            "queue.resume_recovered must require exactly one opaque job id"
        );
    }

    /// command-registry spec (phase-3b): no default chord — the job panel
    /// invokes by id.
    #[test]
    fn recovered_resume_has_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "queue.resume_recovered")
            .expect("queue.resume_recovered missing from the catalog");
        assert_eq!(meta.default_binding, None);
    }

    #[test]
    fn queue_panel_open_is_enumerable_with_no_args_and_ui_category() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "queue.panel_open")
            .expect("queue.panel_open must be registered");
        assert_eq!(meta.title, "Open Job Panel");
        assert_eq!(meta.category, Category::Ui);
        assert_eq!(meta.default_binding, None);
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);
    }

    /// Phase 5: `locations.list` / `locations.open` / `locations.connect` /
    /// `locations.disconnect` / `locations.discover` are discoverable with
    /// their argument schemas.
    #[test]
    fn locations_commands_are_enumerable_with_expected_schemas() {
        let registry = build_registry();
        let enumerated = registry.enumerate();

        let list = enumerated
            .iter()
            .find(|m| m.id.as_str() == "locations.list")
            .expect("locations.list missing");
        assert_eq!(list.category, Category::Navigation);
        assert_eq!(
            list.args_schema,
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<LocationsListArgs>()
        );

        let open = enumerated
            .iter()
            .find(|m| m.id.as_str() == "locations.open")
            .expect("locations.open missing");
        assert_eq!(open.category, Category::Navigation);
        let open_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<LocationsOpenArgs>();
        assert_eq!(open.args_schema, open_schema);
        let rendered = serde_json::to_string(&open.args_schema).expect("schema serializes");
        assert!(
            rendered.contains("\"id\"") && rendered.contains("\"pane\""),
            "locations.open schema must name id and pane, got {rendered}"
        );

        let connect = enumerated
            .iter()
            .find(|m| m.id.as_str() == "locations.connect")
            .expect("locations.connect missing");
        assert_eq!(connect.category, Category::Navigation);
        let connect_schema = schemars::gen::SchemaGenerator::default()
            .into_root_schema_for::<LocationsConnectArgs>();
        assert_eq!(connect.args_schema, connect_schema);
        let connect_rendered =
            serde_json::to_string(&connect.args_schema).expect("schema serializes");
        assert!(
            connect_rendered.contains("\"host\"") && connect_rendered.contains("\"password\""),
            "locations.connect schema must name host and password, got {connect_rendered}"
        );

        let disconnect = enumerated
            .iter()
            .find(|m| m.id.as_str() == "locations.disconnect")
            .expect("locations.disconnect missing");
        assert_eq!(disconnect.category, Category::Navigation);
        assert_eq!(
            disconnect.args_schema,
            schemars::gen::SchemaGenerator::default()
                .into_root_schema_for::<LocationsDisconnectArgs>()
        );

        let discover = enumerated
            .iter()
            .find(|m| m.id.as_str() == "locations.discover")
            .expect("locations.discover missing");
        assert_eq!(discover.category, Category::Navigation);
        assert_eq!(
            discover.args_schema,
            schemars::gen::SchemaGenerator::default()
                .into_root_schema_for::<LocationsDiscoverArgs>()
        );
        let discover_rendered =
            serde_json::to_string(&discover.args_schema).expect("schema serializes");
        assert!(
            discover_rendered.contains("\"timeout_ms\""),
            "locations.discover schema must name timeout_ms, got {discover_rendered}"
        );
    }

    /// Phase 5 connection manager: `connections.*` enumerable + fuzzy titles.
    #[test]
    fn connections_commands_are_enumerable_with_expected_schemas() {
        let registry = build_registry();
        let enumerated = registry.enumerate();

        for id in [
            "connections.list",
            "connections.save",
            "connections.delete",
            "connections.connect",
        ] {
            assert!(
                enumerated.iter().any(|m| m.id.as_str() == id),
                "missing `{id}`"
            );
        }

        let connect = enumerated
            .iter()
            .find(|m| m.id.as_str() == "connections.connect")
            .expect("connections.connect");
        assert_eq!(connect.category, Category::Navigation);
        assert!(
            connect.title.to_ascii_lowercase().contains("saved"),
            "connect title should reference saved location, got {:?}",
            connect.title
        );
        let connect_schema_json =
            serde_json::to_string(&connect.args_schema).expect("schema serializes");
        assert!(
            !connect_schema_json.contains("\"password\""),
            "connections.connect must not take a password, got {connect_schema_json}"
        );

        let ranked = registry.fuzzy_match("Connect Saved");
        assert!(
            ranked
                .iter()
                .any(|m| m.id.as_str() == "connections.connect"),
            "fuzzy must find connections.connect for 'Connect Saved'"
        );

        let save = enumerated
            .iter()
            .find(|m| m.id.as_str() == "connections.save")
            .expect("connections.save");
        let save_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<ConnectionsSaveArgs>();
        assert_eq!(save.args_schema, save_schema);
        let save_rendered = serde_json::to_string(&save.args_schema).expect("schema serializes");
        assert!(
            save_rendered.contains("\"nickname\"")
                && save_rendered.contains("\"host\"")
                && save_rendered.contains("\"share\"")
                && !save_rendered.contains("\"password\":"),
            "connections.save must name nickname/host/share and omit password, got {save_rendered}"
        );
    }

    /// workspace-network-connections 2.2: the stable-ID mutations are
    /// catalogued like every other command, take the record id as their
    /// address, and never carry a password.
    #[test]
    fn stable_id_connection_mutations_are_enumerable_with_expected_schemas() {
        let registry = build_registry();
        let enumerated = registry.enumerate();

        for (id, title) in [
            ("connections.create", "Create Saved Connection"),
            ("connections.update", "Update Saved Connection"),
            ("connections.rename", "Rename Saved Connection"),
            ("connections.forget", "Forget Saved Connection"),
        ] {
            let meta = enumerated
                .iter()
                .find(|meta| meta.id.as_str() == id)
                .unwrap_or_else(|| panic!("missing `{id}`"));
            assert_eq!(meta.title, title);
            assert_eq!(meta.category, Category::Navigation);
            assert_eq!(meta.default_binding, None);
            let rendered = serde_json::to_string(&meta.args_schema).expect("schema serializes");
            assert!(
                !rendered.contains("\"password\":"),
                "{id} must not take a password, got {rendered}"
            );
        }

        let update = enumerated
            .iter()
            .find(|meta| meta.id.as_str() == "connections.update")
            .expect("connections.update");
        let update_schema = schemars::gen::SchemaGenerator::default()
            .into_root_schema_for::<ConnectionsUpdateArgs>();
        assert_eq!(update.args_schema, update_schema);
        let update_rendered =
            serde_json::to_string(&update.args_schema).expect("schema serializes");
        assert!(
            update_rendered.contains("\"id\"") && update_rendered.contains("\"nickname\""),
            "connections.update must address a record id and accept a nickname, got {update_rendered}"
        );
        // The published schema must describe the tri-state the deserializer
        // really accepts: for `remote_root`/`share` that is a nullable string
        // (absent = keep, `null` = clear, string = set), never the
        // auto-derived `ConnectionFieldUpdate` enum's
        // `"keep"`/`"clear"`/`{"set":…}` spelling — a schema-following client
        // sending `"keep"` would store the literal string.
        let rendered_schema = serde_json::to_value(&update.args_schema).expect("schema serializes");
        for field in ["remote_root", "share"] {
            let property = rendered_schema
                .pointer(&format!("/properties/{field}"))
                .unwrap_or_else(|| panic!("`{field}` must be a published property"));
            assert_eq!(
                property.get("type"),
                Some(&serde_json::json!(["string", "null"])),
                "`{field}` must publish the nullable string the wire accepts, got {property}"
            );
            assert!(
                property.get("allOf").is_none() && property.get("oneOf").is_none(),
                "`{field}` must not publish the `ConnectionFieldUpdate` enum schema, got {property}"
            );
        }

        let rename = enumerated
            .iter()
            .find(|meta| meta.id.as_str() == "connections.rename")
            .expect("connections.rename");
        let rename_rendered =
            serde_json::to_string(&rename.args_schema).expect("schema serializes");
        assert!(
            rename_rendered.contains("\"name\""),
            "connections.rename's label argument must be named `name`, got {rename_rendered}"
        );
    }

    /// Phase 6 find-files: `find.*` enumerable + fuzzy “Find files” title.
    #[test]
    fn find_commands_are_enumerable_with_find_files_title() {
        let registry = build_registry();
        let enumerated = registry.enumerate();

        for id in [
            "find.start",
            "find.cancel",
            "find.stop",
            "find.jump",
            "find.feed_to_listbox",
        ] {
            assert!(
                enumerated.iter().any(|m| m.id.as_str() == id),
                "missing `{id}`"
            );
        }

        let stop = enumerated
            .iter()
            .find(|m| m.id.as_str() == "find.stop")
            .expect("find.stop");
        assert_eq!(stop.default_binding, None, "find.stop has no keybinding");

        let start = enumerated
            .iter()
            .find(|m| m.id.as_str() == "find.start")
            .expect("find.start");
        assert_eq!(start.category, Category::Navigation);
        assert_eq!(start.default_binding, Some("Alt+F7"));
        assert!(
            start.title.to_ascii_lowercase().contains("find files"),
            "find.start title must reference find files, got {:?}",
            start.title
        );
        let start_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<FindStartArgs>();
        assert_eq!(start.args_schema, start_schema);

        let ranked = registry.fuzzy_match("Find Files");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "find.start"),
            "fuzzy must find find.start for a subsequence of its title"
        );
    }

    /// workspace-find-redesign 2.1: `find.close_results` is a catalogued
    /// command (Commands/Help/palette discoverable) with an optional opaque
    /// tab ID in `tab` — the argument name every tab-addressed command uses —
    /// no global chord, and a description saying what it does and when it
    /// has any effect. Unknown keys are refused, so the schema says so too.
    #[test]
    fn find_close_results_is_catalogued_with_an_optional_tab_and_no_chord() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "find.close_results")
            .expect("find.close_results must be catalogued");
        assert_eq!(meta.title, "Close Find Results");
        assert_eq!(meta.category, Category::Navigation);
        assert_eq!(meta.default_binding, None, "no new global key binding");
        let description = meta.description.expect("a description");
        assert!(
            description.contains("find results") && description.contains("active tab"),
            "description must say what it closes and what omission means, got {description:?}"
        );
        let schema = serde_json::to_value(&meta.args_schema).expect("schema serializes");
        assert_eq!(
            schema["properties"]["tab"]["type"],
            serde_json::json!(["integer", "null"])
        );
        assert!(
            schema.get("required").is_none(),
            "tab is optional, got {schema}"
        );
        assert_eq!(schema["additionalProperties"], serde_json::json!(false));
        assert!(
            registry
                .fuzzy_match("Close Find Results")
                .iter()
                .any(|m| m.id.as_str() == "find.close_results"),
            "the palette must find it by its title"
        );
    }

    /// Phase 6 viewer: `view.*` enumerable + F3 default on `view.open`.
    #[test]
    fn view_commands_are_enumerable_with_f3_default() {
        let registry = build_registry();
        let enumerated = registry.enumerate();

        for id in [
            "view.open",
            "view.close",
            "view.set_mode",
            "view.goto",
            "view.quick_toggle",
        ] {
            assert!(
                enumerated.iter().any(|m| m.id.as_str() == id),
                "missing `{id}`"
            );
        }

        let open = enumerated
            .iter()
            .find(|m| m.id.as_str() == "view.open")
            .expect("view.open");
        assert_eq!(open.category, Category::File);
        assert_eq!(open.default_binding, Some("F3"));
        assert!(
            open.title.to_ascii_lowercase().contains("view"),
            "view.open title must reference view, got {:?}",
            open.title
        );
        let open_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<ViewOpenArgs>();
        assert_eq!(open.args_schema, open_schema);

        let ranked = registry.fuzzy_match("View File");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "view.open"),
            "fuzzy must find view.open for a subsequence of its title"
        );
    }

    /// Phase 6c: `view.quick_toggle` catalog entry + fuzzy (command-registry
    /// delta). Dispatch behavior is asserted in `workspace::quick_view`.
    #[test]
    fn view_quick_toggle_is_enumerable_and_fuzzy_findable() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "view.quick_toggle")
            .expect("view.quick_toggle must be registered");
        assert_eq!(meta.category, Category::File);
        assert_eq!(
            meta.default_binding, None,
            "Ctrl+Q binding is keymap task 2.1, not catalog default_binding"
        );
        assert!(
            meta.title.to_ascii_lowercase().contains("quick"),
            "title must mention quick view, got {:?}",
            meta.title
        );
        let null_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, null_schema);

        let ranked = registry.fuzzy_match(meta.title);
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "view.quick_toggle"),
            "fuzzy must find view.quick_toggle for its title {:?}",
            meta.title
        );
    }

    /// Copy Path remains enumerable and unbound by default. The API returns
    /// a coherent chosen-set export, and desktop writes native clipboard text.
    /// The vanilla-tc preset retains its Ctrl+P binding.
    ///
    /// `pane-operation-reconciliation` task 2.4: the four capture commands
    /// now register [`ClipboardCaptureArgs`] — the optional row address a
    /// context menu opened over a non-cursor row carries, the same
    /// `fallback_index` `Query::ExportFiles` has. Still dispatchable and
    /// bindable with no arguments at all, which is what a bare chord sends,
    /// so the change is additive on the wire — proven end to end by
    /// `quickthorn-core/tests/pending_cut.rs`'s
    /// `the_clipboard_row_address_is_optional_and_never_beats_a_chosen_set`,
    /// which dispatches these ids with `null`, `{}` and an address.
    #[test]
    fn file_copy_path_is_enumerable_with_an_optional_row_address_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.copy_path")
            .expect("file.copy_path must be in the catalog");
        assert_eq!(meta.title, "Copy Path to Clipboard");
        assert_eq!(meta.category, Category::File);
        assert_eq!(meta.default_binding, None);
        let capture_schema = schemars::gen::SchemaGenerator::default()
            .into_root_schema_for::<ClipboardCaptureArgs>();
        assert_eq!(meta.args_schema, capture_schema);
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_ne!(
            meta.args_schema, no_args_schema,
            "the row address must really be on the registered schema, not just \
             accepted by the handler"
        );

        let ranked = registry.fuzzy_match("Copy Path");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "file.copy_path"),
            "fuzzy must find file.copy_path for a subsequence of its title"
        );
    }

    /// desktop-file-tools task 5.1: Properties and Open With are UI
    /// entry-point commands (ADR-0051 shape — the shell opens a dialog after
    /// a successful no-op execute, same precedent as `palette.open` /
    /// `ui.settings_open`). The registry is what makes them discoverable in
    /// the palette, bindable in a keymap, and label-able in the desktop
    /// context menu. `NoArgs` and `File` category; Properties has Total
    /// Commander's Alt+Enter, Open With has no default binding.
    /// Dispatch behavior (succeeds, mutates nothing) lives in
    /// `workspace::commands`'s tests.
    #[test]
    fn file_properties_and_open_with_are_enumerable_ui_entry_points() {
        let registry = build_registry();
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();

        for (id, title, binding) in [
            ("file.properties", "Properties", Some("Alt+Enter")),
            ("file.open_with", "Open With", None),
        ] {
            let meta = registry
                .enumerate()
                .into_iter()
                .find(|m| m.id.as_str() == id)
                .unwrap_or_else(|| panic!("{id} must be in the catalog"));
            assert_eq!(meta.title, title);
            assert_eq!(meta.category, Category::File);
            assert_eq!(meta.default_binding, binding);
            assert_eq!(meta.args_schema, no_args_schema);

            let ranked = registry.fuzzy_match(meta.title);
            assert!(
                ranked.iter().any(|m| m.id.as_str() == id),
                "fuzzy must find {id} for its title {:?}",
                meta.title
            );
        }
    }

    /// system-file-properties task 5.1 (command-registry spec, "The
    /// Properties command describes what it actually opens"): after this
    /// change `file.properties` usually opens the *operating system's* dialog,
    /// and only falls back to Quickthorn's own. Enumerated metadata that said
    /// nothing about either dialog would describe the behaviour this change
    /// replaced — so the DESCRIPTION names both routes, while the title keeps
    /// the plain Total Commander name (see the catalog entry's comment: a
    /// title naming the system dialog promises a route some machines never
    /// take).
    #[test]
    fn the_properties_command_names_the_system_dialog_and_its_fallback() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "file.properties")
            .expect("file.properties must be in the catalog");

        assert_eq!(
            meta.title, "Properties",
            "the title names the command, not one of the two routes it may take"
        );
        let description = meta
            .description
            .expect("file.properties must carry a description");
        let lowered = description.to_lowercase();
        for phrase in ["operating system", "falls back"] {
            assert!(
                lowered.contains(phrase),
                "the description must name the system dialog and its fallback, \
                 missing {phrase:?}: {description:?}"
            );
        }
        // Every other command keeps its `None`: this field is additive, not a
        // new obligation on the whole catalog.
        assert_eq!(
            registry
                .enumerate()
                .into_iter()
                .find(|m| m.id.as_str() == "file.open_with")
                .and_then(|m| m.description),
            None
        );
    }

    #[test]
    fn quick_filter_entry_and_functional_command_have_distinct_contracts() {
        let registry = build_registry();
        let commands = registry.enumerate();
        let entry = commands
            .iter()
            .find(|m| m.id.as_str() == "ui.quick_filter_open")
            .expect("UI entry must be registered");
        let functional = commands
            .iter()
            .find(|m| m.id.as_str() == "nav.quick_filter")
            .expect("functional filter must remain registered");

        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        let pattern_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<PatternArgs>();
        assert_eq!(entry.category, Category::Ui);
        assert_eq!(entry.args_schema, no_args_schema);
        assert_eq!(entry.default_binding, Some("Ctrl+F"));
        assert_eq!(functional.args_schema, pattern_schema);
        assert_eq!(functional.default_binding, None);
    }

    /// Phase 7 task 4.1: `ui.theme_cycle` catalog entry — NoArgs, `Ui`
    /// category, and deliberately NO default binding (whether it gets one is
    /// deferred to the config-UI change). Dispatch behavior is asserted in
    /// `crate::dispatch`'s settings tests.
    #[test]
    fn ui_theme_cycle_is_enumerable_with_no_args_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "ui.theme_cycle")
            .expect("ui.theme_cycle must be registered");
        assert_eq!(meta.title, "Cycle Theme");
        assert_eq!(meta.category, Category::Ui);
        assert_eq!(meta.default_binding, None);
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);
    }

    /// Phase 7-ii task 3.3 (`phase-7-ii-config-ui`): `ui.settings_open` is
    /// the registered command id the Config UI overlay routes through
    /// (ADR-0051 shape — a successful no-op the shell opens its overlay
    /// after, same precedent as `palette.open`/`nav.history_list`/
    /// `panel.drive_menu`). `NoArgs`, `Ui` category, and no catalog
    /// default binding: Total Commander has no settings chord to be
    /// compatible with. The shipped keymap data binds `Ctrl+Comma` to it
    /// (UX-29, `keymap/default.toml`), which is where bindings belong. Dispatch behavior (succeeds,
    /// mutates nothing) is asserted in `workspace::commands`'s tests.
    #[test]
    fn ui_settings_open_is_enumerable_with_no_args_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "ui.settings_open")
            .expect("ui.settings_open must be registered");
        assert_eq!(meta.title, "Open Settings");
        assert_eq!(meta.category, Category::Ui);
        assert_eq!(meta.default_binding, None);
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);

        let ranked = registry.fuzzy_match("Open Settings");
        assert!(
            ranked.iter().any(|m| m.id.as_str() == "ui.settings_open"),
            "fuzzy must find ui.settings_open for a subsequence of its title"
        );
    }

    /// Phase 7-iii task 6.3: `connections.manager_open` is the registered
    /// command id the connection manager overlay routes through (ADR-0051
    /// shape — successful no-op; shell opens overlay after execute).
    /// `NoArgs`, `Ui` category, deliberately NO default binding (V2 D12).
    #[test]
    fn connections_manager_open_is_enumerable_with_no_args_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "connections.manager_open")
            .expect("connections.manager_open must be registered");
        assert_eq!(meta.title, "Open Connection Manager");
        assert_eq!(meta.category, Category::Ui);
        assert_eq!(meta.default_binding, None);
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);

        let ranked = registry.fuzzy_match("Connection Manager");
        assert!(
            ranked
                .iter()
                .any(|m| m.id.as_str() == "connections.manager_open"),
            "fuzzy must find connections.manager_open for a subsequence of its title"
        );
    }

    /// Task 4.2 (phase-7-i-config-surface): `panel.toggle_hidden` is
    /// registered — `NoArgs`, `Panel` category, `Ctrl+H` default binding
    /// (command-registry spec: "It SHALL carry the default binding
    /// `Ctrl+H`"). This is CATALOG METADATA ONLY: the chord isn't wired
    /// into the shipped `default.toml`/keymap snapshot here — that stays
    /// task 4.3's separate, reviewed diff (see `keymap::loader::load`'s doc
    /// comment: a binding's `default.toml` presence and a command's
    /// `default_binding` metadata are validated independently, so this is
    /// safe to register without touching `default.toml`).
    #[test]
    fn panel_toggle_hidden_is_registered_with_no_args_and_ctrl_h_default() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|m| m.id.as_str() == "panel.toggle_hidden")
            .expect("panel.toggle_hidden must be registered");
        assert_eq!(meta.title, "Toggle Hidden Files");
        assert_eq!(meta.category, Category::Panel);
        assert_eq!(meta.default_binding, Some("Ctrl+H"));
        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<NoArgs>();
        assert_eq!(meta.args_schema, no_args_schema);

        let ranked = registry.fuzzy_match("Hidden");
        assert!(
            ranked
                .iter()
                .any(|m| m.id.as_str() == "panel.toggle_hidden"),
            "fuzzy must find panel.toggle_hidden for a subsequence of its title"
        );
    }

    #[test]
    fn tab_activate_is_discoverable_with_required_id_and_no_default_binding() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "tab.activate")
            .expect("tab.activate must be registered");
        assert_eq!(meta.title, "Activate Tab");
        assert_eq!(meta.category, Category::Tabs);
        assert_eq!(meta.default_binding, None);
        let args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<TabActivateArgs>();
        assert_eq!(meta.args_schema, args_schema);
    }

    #[test]
    fn open_smb_assist_args_include_optional_pane() {
        let registry = build_registry();
        let meta = registry
            .enumerate()
            .into_iter()
            .find(|meta| meta.id.as_str() == "locations.open_smb_assist")
            .expect("locations.open_smb_assist must be catalogued");

        let schema = serde_json::to_value(&meta.args_schema).expect("schema serializes");
        let properties = schema["properties"]
            .as_object()
            .expect("command args schema has object properties");
        let mut property_names: Vec<_> = properties.keys().map(String::as_str).collect();
        property_names.sort_unstable();
        assert_eq!(property_names, ["host", "pane", "share"]);
        assert_eq!(schema["required"], serde_json::json!(["host", "share"]));

        assert!(
            serde_json::from_value::<LocationsOpenSmbAssistArgs>(serde_json::json!({
                "host": "nas.local",
                "share": "Team Files",
                "url": "smb://attacker.invalid/other"
            }))
            .is_err(),
            "an arbitrary URL must not fit the registered host/share/pane arguments"
        );

        let parsed = serde_json::from_value::<LocationsOpenSmbAssistArgs>(serde_json::json!({
            "host": "nas.local",
            "share": "Team Files",
            "pane": "left"
        }))
        .expect("host+share+pane=left must deserialize");
        assert_eq!(parsed.host, "nas.local");
        assert_eq!(parsed.share, "Team Files");
        assert_eq!(parsed.pane, Some(crate::PaneSide::Left));

        let without_pane =
            serde_json::from_value::<LocationsOpenSmbAssistArgs>(serde_json::json!({
                "host": "nas.local",
                "share": "Team Files"
            }))
            .expect("host+share without pane must still deserialize");
        assert_eq!(without_pane.pane, None);
    }

    #[test]
    fn vcs_quick_action_commands_are_registered_without_default_chords() {
        let registry = build_registry();
        let expected = [
            ("vcs.git.commit", "Git: Commit…"),
            ("vcs.git.pull", "Git: Pull…"),
            ("vcs.git.push", "Git: Push…"),
            ("vcs.git.log", "Git: Show Log…"),
            ("vcs.git.diff", "Git: Diff…"),
            ("vcs.git.revert", "Git: Revert…"),
            ("vcs.git.fetch", "Git: Fetch…"),
            ("vcs.git.add", "Git: Add…"),
            ("vcs.svn.commit", "SVN: Commit…"),
            ("vcs.svn.update", "SVN: Update…"),
            ("vcs.svn.log", "SVN: Show Log…"),
            ("vcs.svn.diff", "SVN: Diff…"),
            ("vcs.svn.revert", "SVN: Revert…"),
            ("vcs.svn.lock", "SVN: Lock…"),
            ("vcs.svn.unlock", "SVN: Unlock…"),
            ("vcs.svn.add", "SVN: Add…"),
        ];
        for (id, title) in expected {
            let meta = registry
                .enumerate()
                .into_iter()
                .find(|m| m.id.as_str() == id)
                .unwrap_or_else(|| panic!("missing required VCS quick-action command `{id}`"));
            assert_eq!(meta.title, title);
            assert_eq!(
                meta.default_binding, None,
                "`{id}` must ship without a default chord (P3)"
            );
            assert!(
                meta.description.is_some(),
                "`{id}` must carry a plain-language description"
            );
        }

        let ranked_git = registry.fuzzy_match("Git Commit");
        assert!(ranked_git.iter().any(|m| m.id.as_str() == "vcs.git.commit"));
        let ranked_svn = registry.fuzzy_match("SVN Update");
        assert!(ranked_svn.iter().any(|m| m.id.as_str() == "vcs.svn.update"));

        // VcsQuickActionArgs accepts null (unbound keymap/palette dispatch) and rejects unknown fields.
        assert_eq!(
            serde_json::from_value::<VcsQuickActionArgs>(serde_json::Value::Null)
                .expect("null args deserialize to default"),
            VcsQuickActionArgs::default()
        );
        assert!(
            serde_json::from_value::<VcsQuickActionArgs>(serde_json::json!({ "unknown": true }))
                .is_err(),
            "unknown arguments must be refused"
        );
    }
}
