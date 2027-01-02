//! Quickthorn core (session, listing engine, commands).

mod accent;
mod alias_paths;
mod atomic_file;
mod availability;
mod clock;
mod command;
mod connections;
mod diff;
mod dispatch;
mod dynamic_resolution;
mod dynamic_targets;
mod error;
mod explicit_paths;
mod favorite_capture;
pub mod favorite_fold_store;
mod favorite_health;
pub mod favorite_health_recorder;
pub mod favorite_identity;
pub mod favorite_state_store;
mod favorite_store;
mod favorites;
pub use favorite_health::{
    favorite_connection_failure_cause, favorite_core_failure_cause, favorite_vfs_failure_cause,
};

#[cfg(test)]
mod favorite_health_tests;
pub mod favorites_interchange;
#[cfg(test)]
mod file_color_dispatch_tests;
#[cfg(test)]
mod file_color_window_tests;
pub mod file_colors;
#[cfg(test)]
mod file_colors_store_tests;
mod find;
pub mod folder_tree;
mod hotlist_store;
mod keymap;
pub mod links;
mod listing;
mod listing_deadline;
mod local_calendar;
mod locations;
pub mod managed;
mod multi_rename;
mod multi_rename_presets;
mod name_filter;
pub mod previous_name;
pub mod project_discovery;
pub mod project_places;
mod provider_identity;
pub mod recent_folders;
mod saved_search_store;
mod selection;
mod session;
mod session_store;
mod settings;
mod store_lock;
pub mod suggestions;
mod transfer_filter;
mod trash_session;
mod undo_wire;
pub mod updates;
pub(crate) mod usage;
pub mod user_commands;
mod view_shape;
mod viewer;
mod workspace;
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub use workspace::with_reversed_folder_order_for_test;

#[cfg(test)]
mod generation_coherence_tests;

pub use alias_paths::{
    alias_key, alias_token_reason, parse_alias_path, AliasIndex, ParsedAliasPath,
};
pub use availability::{connection_availability, location_availability};
pub use clock::{Clock, SystemClock, SystemWallClock, WallClock};
pub use command::{
    phase2a_catalog, phase2a_commands, CaseArg, Category, CommandId, CommandMeta,
    ConnectionsConnectArgs, ConnectionsDeleteArgs, ConnectionsSaveArgs, CursorToArgs,
    FileCreateArgs, FileEditArgs, FindCriteria, FindJumpArgs, FindStartArgs, FindTargetArg,
    HotlistTargetArgs, JobIdArgs, LocationsBrowseSharesArgs, LocationsConnectArgs,
    LocationsDisconnectArgs, LocationsDiscoverArgs, LocationsListArgs, LocationsOpenArgs,
    LocationsOpenSmbAssistArgs, MultiRenameArgs, NameArgs, NoArgs, PageArgs, PaneArgs, PaneSide,
    PatternArgs, Registry, SortArgs, ViewGotoArgs, ViewGotoLineArgs, ViewModeArg, ViewOpenArgs,
    ViewSearchArgs, ViewSearchNavigateArgs, ViewSetModeArgs, ViewTarget, ViewTargetArgs,
};
pub use connections::{
    default_path as connections_default_path, ConnectionKind, ConnectionStore, SavedAuth,
    SavedConnection,
};
pub use dispatch::{
    commands_snapshot, handle_command, handle_command_with_keymap, handle_query,
    normalize_binding_chord, to_api_event, try_engine_command, try_engine_query,
    try_engine_query_with_create_edits,
};
pub(crate) use dynamic_resolution::resolve_dynamic_pick;
pub use dynamic_resolution::{DynamicResolutionRequest, NoIoResolution};
pub use dynamic_targets::{
    parse_dynamic_template, prepare_dynamic_template_input, EnvLookup, ParsedTemplate,
    PreparedTemplateInput, SystemEnvLookup, TemplatePart, TemplatePartKind, TemplateScope,
    TemplateSegment, TemplateToken, MAX_TEMPLATE_BYTES, MAX_TEMPLATE_ENV_NAME_BYTES,
    MAX_TEMPLATE_PATTERN_BYTES, MAX_TEMPLATE_TOKENS,
};
pub use error::{ConfirmationSubject, CoreError, Result};
pub use favorite_store::FavoriteStore;
pub use favorites::{
    favorite_local_path, favorite_local_target, favorite_target_display, FavoriteError,
    FavoriteSnapshot, MAX_FAVORITES, MAX_FAVORITES_FILE_BYTES, MAX_FAVORITE_ALIAS_BYTES,
    MAX_FAVORITE_FILTER_BYTES, MAX_FAVORITE_GROUPS, MAX_FAVORITE_NAME_BYTES,
    MAX_FAVORITE_TARGET_BYTES,
};
pub use find::{
    day_start, extension_group_table, resolve_modified, FindFilters, FindHit, FindOptions,
    FindQuery, FindSession, FindSummary, FindTarget, OsLocalZone, ResolvedModified, ZoneRules,
    EXTENSION_GROUPS_SCHEMA_VERSION, LOCAL_TIMEZONE,
};
pub use hotlist_store::{
    default_path as hotlist_default_path, HotlistError, HotlistStore,
    SCHEMA_VERSION as HOTLIST_SCHEMA_VERSION,
};
pub use keymap::{
    binding_detail, binding_preview, binding_target, compose as compose_keymap, default_keymap,
    default_keymap_from_attached_stores_with_variant, default_keymap_with_terminal,
    default_keymap_with_terminal_and_user_overrides, default_keymap_with_user_overrides,
    load_keymap, rebind_key, rebind_key_detailed, terminal_keymap, user_keymap_default_path,
    Binding, Chord, ComposedKeymap, Key, Keymap, KeymapConfigError, KeymapSources, KeymapVariant,
    Modifiers, Resolution, Resolver, UserKeymapStore, UserOverrides,
};
pub use listing::{list_window, EntryFlags, EntryId, ListingTable, RowRef, SortDirection, SortKey};
pub use local_calendar::{LocalCalendar, LocalDate, LocalDateError, SystemLocalCalendar};
pub use quickthorn_platform::known_folders::{
    KnownFolder as NativeKnownFolder, KnownFolderError, KnownFolders, OsKnownFolders,
};
pub use selection::{summarize_selection_entries, SelectionEntryInput};
pub use trash_session::TrashSession;
pub use workspace::{cmdline, ArchivePasswordRetention};
pub use workspace::{
    select_favorites_import_candidates, validate_favorites_import_bindings, DroppedFavoriteOutcome,
    FavoriteRelocationCompletion, FavoriteRelocationPreparation, FavoritesImportSelection,
    FavoritesImportWorkers, FavoritesImportWrite, FavoritesImportWriteOutcome,
    FavoritesInterchangeWrite, FavoritesInterchangeWriteOutcome, PickControl, PickOutcome,
    PreparedDroppedFavorite, PreparedPick,
};
pub use workspace::{EditSessionError, EditSessionRecord, EditSessionState};
pub use workspace::{
    FavoriteActivation, FavoriteActivationOutcome, FavoriteHealthSettingsOutcome, FavoriteWrite,
    FavoriteWriteFailure, FavoriteWriteOutcome, MissingFolderPreparation,
    MissingFolderPreparationOutcome, PreparedFavoriteHealthSettings,
};
pub use workspace::{
    GitIndexActionKind, GitStageOutcome, GitStagePrompt, GitWorktreeItem, GitWorktreeOpenResult,
    GitWorktreesResult, GIT_INDEX_UNDO_NOTICE,
};
pub use workspace::{PreparedTransferValidation, TransferValidationOutcome};
// F77 diagnosis (group 1): dev/test-only size accessors — no cost, no
// symbol, in a default production build (see `ListingTable::diag_sizes`'s
// doc comment).
pub use accent::resolve_accent_colors;
#[cfg(feature = "soak-diag")]
pub use listing::ListingTableDiagSizes;
pub use listing_deadline::{EnumerationPhase, ListingBudgets, ListingDeadlinePolicy};
pub use locations::{
    candidate_from_service, candidates_from_services, location_id, locations_from_snapshot,
    sftp_location_id, sftp_mount_root, DiscoveredKind, DiscoveredLocationCandidate, Location,
    LocationKind,
};
pub use multi_rename::{
    preview as multi_rename_preview, CaseTransform, MultiRenameRules, PreviewRow, PreviewStatus,
};
pub use multi_rename_presets::MultiRenamePresetStore;
pub use provider_identity::{provider_identity, ProviderIdentity};
pub use saved_search_store::{
    default_path as saved_searches_default_path, SavedSearch, SavedSearchError, SavedSearchStore,
    RECENT_SCHEMA_VERSION as RECENT_SEARCHES_SCHEMA_VERSION,
    SCHEMA_VERSION as SAVED_SEARCHES_SCHEMA_VERSION,
};
pub use session::{DirectorySizeHandle, ListingSession, ListingUpdated};
pub use view_shape::ViewShape;
// F77 diagnosis (group 1): dev/test-only session-level size accessor — see
// `ListingSession::diag_sizes`'s doc comment.
#[cfg(feature = "soak-diag")]
pub use session::DiagSizes;
pub use session_store::{
    default_path as session_default_path, PaneSession, Session, SessionError, SessionStore,
    TabSession, DEFAULT_TAB_PATH, SCHEMA_VERSION as SESSION_SCHEMA_VERSION,
};
pub use settings::{
    default_path as settings_default_path, parse_accent, parse_background, parse_column_set,
    parse_context_menu_mode, parse_date_format, parse_folder_tree_layout, parse_mouse_back_button,
    parse_row_hover_color, parse_system_dark_theme, parse_thumbnail_size, parse_time_format,
    resolve_folder_suggestions, validate_thumbnail_cache_mb, validate_transfer_speed_limit,
    CursorStyleChoice, EditorRule, FavoritesSettings, FindSettings, HistorySettings, KeymapPreset,
    KeymapSettings, NavigationSettings, OpsSettings, PanelSettings, RemoteEditSyncMode,
    SafetySettings, SelectionStyleChoice, Settings, SettingsError, SettingsStore, ThemeChoice,
    ToolsSettings, TransferSettings, UiSettings, UseSystemIndex, ViewerDefaultMode, ViewerSettings,
    ACCENT_PRESETS, DEFAULT_REMOTE_EDIT_MAX_BYTES, SCHEMA_VERSION, SELECTION_OPACITY_DEFAULT,
    SELECTION_OPACITY_MAX, SELECTION_OPACITY_MIN, UNDO_BACKUP_MAX_MB_LIMIT, UNDO_MAX_STEPS_LIMIT,
};
pub use viewer::{
    run_pdf_worker_if_requested, PdfCancellation, PdfPreviewPort, ProcessPdfPreviewPort,
};
pub use viewer::{
    DetectedEncoding, DocumentPreview, HexRow, HexWindow, ImageFormat, ImageInfo,
    MarkdownAlignment, MarkdownKind, MarkdownNode, MarkdownPreview, MatchSpan, NavigationState,
    PreviewFallback, ResolvedMode, SearchCriteria, SearchDirection, SearchMatch, SearchPhase,
    SearchState, SyntaxKind, SyntaxSpan, TableWindow, TextLine, TextWindow, ViewerMode,
    ViewerOpenOptions, ViewerSession,
};
pub use workspace::{
    commands::build_registry, merge_pending_executable_launch, normalize_discovered_result,
    project_folder_open_args, AutoReconnectOptions, AutoReconnectReport, ConnectionAttemptAction,
    ConnectionAttemptBeginArgs, ConnectionAttemptCancelArgs, ConnectionAttemptError,
    ConnectionAttemptFailure, ConnectionAttemptFolder, ConnectionAttemptKeychainArgs,
    ConnectionAttemptKind, ConnectionAttemptOpen, ConnectionAttemptOpenArgs,
    ConnectionAttemptRetryArgs, ConnectionAttemptSaveIntent, ConnectionAttemptStage,
    ConnectionAttempts, ConnectionEndpoint, ContinuousDiscoveryOptions, CursorReconciliation,
    DiscoverServicesResult, DiscoveryCompletion, DiscoveryObservations, DiscoveryRoundStatus,
    EventBus, EventSubscription, FolderTreeLayout, History, Hotlist, HotlistEntry, OpenIntent,
    OpenOutcome, OperationReconciliation, PaneColumn, PendingConnectionAttempt,
    PendingExecutableLaunch, PlaceOpenReceipt, ProjectPlaceActivation, ProjectPlaceProbe,
    ReconciliationOutcome, RetainedObservation, RevealOutcome, SessionTabRestoreFailure,
    SubscriberId, Tab, TabId, TaggedEvent, TerminalConnectionAttempt, Workspace, WorkspaceEvent,
    WorkspaceRestoreReport, DEFAULT_ATTEMPT_WINDOW, MAX_ATTEMPT_SETTLE, MAX_ATTEMPT_SUBSCRIBERS,
    MAX_ATTEMPT_WINDOW, MAX_CAPTURED_OPERATIONS, MAX_CAPTURED_SOURCES, MAX_DISCOVERED_LOCATIONS,
    MAX_DISCOVERY_ERRORS, MAX_DISCOVERY_SUBSCRIBERS, MAX_OPEN_SETTLE, MAX_PENDING_ATTEMPTS,
    MAX_REPORTED_OPENS, MAX_RETAINED_ATTEMPTS, MAX_SHARE_BROWSE_SETTLE, ROUTED_ATTEMPT_BASE,
};

#[cfg(test)]
mod listing_tests {
    use quickthorn_api::{Row, WindowResult};
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{VPath, VfsProvider};

    use crate::{list_window, CoreError, ListingTable};

    fn sample_vfs() -> FakeVfs {
        FakeVfs::builder()
            .dir("/")
            .dir("/zebra")
            .dir("/alpha")
            .file("/beta.txt", 10)
            .file("/aardvark.txt", 3)
            .build()
    }

    #[test]
    fn query_window_returns_bounded_subset() {
        let vfs = sample_vfs();
        let path = VPath::parse("/").expect("root");
        let table = ListingTable::enumerate(&vfs, &path).expect("enumerate");

        let full = table.query_window(0, 100);
        assert_eq!(full.total, 4);
        assert_eq!(full.rows.len(), 4);

        let window = table.query_window(1, 2);
        assert_eq!(window.total, 4);
        assert!(window.rows.len() <= 2);
        assert_eq!(window.rows.len(), 2);
        // Window must be a contiguous subset of the full stable listing.
        assert_eq!(&window.rows[..], &full.rows[1..3]);
    }

    #[test]
    fn stable_order_dirs_first_then_name() {
        let vfs = sample_vfs();
        let path = VPath::parse("/").expect("root");
        let table = ListingTable::enumerate(&vfs, &path).expect("enumerate");
        let WindowResult {
            rows,
            total,
            complete,
            ..
        } = table.query_window(0, 100);
        assert_eq!(total, 4);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "zebra", "aardvark.txt", "beta.txt"]);
        assert!(rows[0].is_dir && rows[1].is_dir);
        assert!(!rows[2].is_dir && !rows[3].is_dir);
        assert!(
            complete,
            "a bare ListingTable (no session) has nothing left to stream, so its window is \
             always complete"
        );
    }

    #[test]
    fn list_window_convenience_matches_query_window() {
        let vfs = sample_vfs();
        let path = VPath::parse("/").expect("root");
        let via_table = ListingTable::enumerate(&vfs, &path)
            .expect("enumerate")
            .query_window(0, 2);
        let via_fn = list_window(&vfs as &dyn VfsProvider, &path, 0, 2).expect("list_window");
        assert_eq!(via_fn, via_table);
    }

    #[test]
    fn query_window_past_end_returns_empty() {
        let vfs = sample_vfs();
        let path = VPath::parse("/").expect("root");
        let table = ListingTable::enumerate(&vfs, &path).expect("enumerate");
        let window = table.query_window(100, 10);
        assert_eq!(window.total, 4);
        assert!(window.rows.is_empty());
    }

    #[test]
    fn fault_propagates_as_typed_core_error() {
        use quickthorn_testkit::Fault;
        use quickthorn_vfs::VfsError;

        let mut vfs = FakeVfs::builder().dir("/").dir("/locked").build();
        let path = VPath::parse("/locked").expect("path");
        vfs.inject(
            &path,
            Fault::Error(VfsError::Other {
                message: "injected denial".into(),
            }),
        );

        let err = list_window(&vfs as &dyn VfsProvider, &path, 0, 10)
            .expect_err("must return typed error, not panic");
        match err {
            CoreError::Vfs(VfsError::Other { message }) => {
                assert_eq!(message, "injected denial");
            }
            other => panic!("expected CoreError::Vfs(Other), got {other:?}"),
        }
    }

    /// Property: for any offset/len, window ⊆ listing, `rows.len() ≤ len`, order preserved.
    mod properties {
        use super::*;
        use proptest::prelude::*;

        fn arb_listing() -> impl Strategy<Value = Vec<Row>> {
            prop::collection::vec(
                (any::<bool>(), "[a-z]{1,8}").prop_map(|(is_dir, name)| Row {
                    name,
                    size: if is_dir { 0 } else { 1 },
                    is_dir,
                    is_symlink: false,
                    is_hidden: false,
                    mtime: None,
                    selected: false,
                    pending_cut: false,
                    dir_size_computed: false,
                    dir_size_pending: false,
                    is_parent: false,
                    match_line: None,
                    match_column: None,
                    entry_token: None,
                    file_color: None,
                    content_identity: None,
                    entry_kind: None,
                }),
                0..40,
            )
            .prop_map(|mut rows| {
                rows.sort_by(|a, b| match (a.is_dir, b.is_dir) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    _ => a.name.cmp(&b.name),
                });
                rows.dedup_by(|a, b| a.name == b.name);
                rows
            })
        }

        proptest! {
            #[test]
            fn window_is_contiguous_subset_and_bounded(
                rows in arb_listing(),
                offset in 0u64..80,
                len in 0u32..40,
            ) {
                let table = ListingTable::from_rows(rows.clone());
                let window = table.query_window(offset, len);
                prop_assert_eq!(window.total, rows.len() as u64);
                prop_assert!(window.rows.len() <= len as usize);

                let start = offset as usize;
                if start >= rows.len() {
                    prop_assert!(window.rows.is_empty());
                } else {
                    let end = (start + len as usize).min(rows.len());
                    prop_assert_eq!(&window.rows[..], &rows[start..end]);
                }
            }
        }
    }
}

mod elevation;
