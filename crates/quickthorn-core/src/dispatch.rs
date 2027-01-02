//! Dispatch: map quickthorn-api's wire-level `Command`/`Query`/`Event` onto a live
//! [`Workspace`] (Task 5.2, re-founded on `Workspace` by group 7).
//!
//! # From session-level to workspace-level (group 7)
//! Through group 6, this module dispatched against a bare [`ListingSession`]
//! (one directory, addressed by path) — a deliberately different, narrower
//! shape than [`workspace::commands::build_registry`]'s `Registry<Workspace>`
//! dispatch, because `Workspace` didn't exist yet. Group 7 closes that gap:
//! `Query::ListWindow` is now addressed by opaque [`TabId`] instead of path
//! (removing the "two tabs on the same directory can't be told apart"
//! ambiguity the old module doc named), `Command::Navigate` is implemented
//! instead of returning `Unsupported`, and `Command::Execute` runs a
//! registered command through a caller-supplied `Registry<Workspace>`. Every
//! function in this module now takes a `&Workspace`/`&mut Workspace` (plus a
//! `&Registry<Workspace>` where a command needs to be looked up), not a bare
//! `ListingSession`.
//!
//! # Addressing: reads are per-tab, writes act on the active tab
//! [`Query::ListWindow`] names any open tab by its [`TabId`] — a frontend
//! renders every open tab at once, so reads need arbitrary addressing.
//! `Command::Navigate`/`SetSort`/`SetFilter`/`Execute` carry no tab/pane
//! field at all (their wire shapes are pinned by the frontend-api spec) and
//! act on the workspace's currently active pane's active tab instead — the
//! same "current context" a keybinding acts on. A frontend that wants to act
//! on a different tab switches to it first (e.g. `Execute` with
//! `"tab.next"`/`"panel.switch"`), then dispatches.
//!
//! Sort/filter wire types (`quickthorn_api::SortKey`/`SortDirection`) are
//! deliberately distinct from the engine's own (`crate::SortKey`/
//! `SortDirection`, in [`crate::listing`]) — see their doc comments in
//! quickthorn-api for why — so every `SetSort` dispatch (and `Query::Workspace`'s
//! per-tab sort snapshot) maps one onto the other via
//! [`to_core_sort_key`]/[`to_core_sort_direction`] and their inverses.
//!
//! # Workspace-optional queries (group-8 follow-up)
//! [`handle_query`] takes `workspace: Option<&mut Workspace>`, not a bare
//! `&Workspace` — `Query::Commands` and `Query::ResolveChord` depend on
//! neither a live workspace nor any open directory (registry metadata and
//! keymap resolution are both workspace-independent data), so a consumer
//! that only wants those two (a command palette warming up before any
//! workspace exists, or `quickthorn-cli commands list`/`keymap resolve`) can call
//! `handle_query` with `None` rather than being forced to fabricate a real,
//! directory-watching `Workspace` it would never otherwise need — see
//! [`handle_query_core`]'s `Query::ProjectPlaces`/`ListWindow`/`Workspace`/`Hotlist`/
//! `Locations`/`TabHistory`/`Jobs`/`Job`/`JobErrors` arms, which reject `None` with
//! [`CoreError::NoWorkspace`]. The three job queries are on that list because
//! the queue they read hangs off the workspace ([`Workspace::engine`]): with
//! no workspace there is no engine to ask, and answering an empty queue would
//! be indistinguishable from a real one holding nothing. [`handle_command`]
//! has no such split: every `Command` variant genuinely acts on a live
//! workspace, so it keeps its plain `&mut Workspace` parameter.
//!
//! `Query::Session` needs `&mut` so it can apply pending cursor/selection
//! basename rebinds once listings have settled (same work
//! [`Workspace::session_snapshot`] / flush perform). Other query arms only
//! reborrow shared (`&Workspace`) access.
//!
//! `handle_query` also takes `keymap: &Keymap` (a third, always-required
//! context parameter alongside `registry`) purely for `Query::ResolveChord`
//! — every other arm ignores it. Passed in by the caller, the same way
//! `registry` is, rather than rebuilt internally
//! (`quickthorn_core::default_keymap()`) on every call: a caller may be running a
//! custom or variant-layered keymap ([`Keymap::layered`]), and rebuilding
//! the shipped default internally would silently ignore that.

use quickthorn_api::{
    ApiError, Category as ApiCategory, ChordResolution as ApiChordResolution, Command, CommandInfo,
    ConnectionInfo, ConnectionKind as ApiConnectionKind, CurrentItem as ApiCurrentItem,
    DiscoveredKind as ApiDiscoveredKind,
    DiscoveredLocationCandidate as ApiDiscoveredLocationCandidate, DiscoveredLocations,
    DiscoveryError as ApiDiscoveryError, ElapsedTime as ApiElapsedTime, Event,
    FileOutcomeResult as ApiFileOutcomeResult, FileOutcomeRow as ApiFileOutcomeRow,
    FileOutcomeWindow as ApiFileOutcomeWindow, FileOutcomes as ApiFileOutcomes, JobConflict,
    JobError, JobErrorWindow, JobInfo, JobProgress, JobSubmission, LocationInfo,
    LocationKind as ApiLocationKind, Observation as ApiObservation, PaneSide, PaneSnapshot,
    Phase as ApiPhase, Query, QueryResult, QueueStateCounts as ApiQueueStateCounts,
    QueueSummary as ApiQueueSummary, QueueView as ApiQueueView, QueueWindow as ApiQueueWindow,
    RouteSummary as ApiRouteSummary, SmbMountAssistance, SortDirection as ApiSortDirection,
    SortKey as ApiSortKey, SourceSummary as ApiSourceSummary, TabHistory, TabSnapshot,
    Timing as ApiTiming, VPathRepr, WorkTotal as ApiWorkTotal, WorkUnit as ApiWorkUnit,
    WorkspaceSnapshot, MAX_ROW_WINDOW_LEN,
};
use quickthorn_vfs::{FileType, VPath};

use crate::command::{phase2a_catalog, Category as CoreCategory, Registry};
use crate::connections::ConnectionKind as CoreConnectionKind;
use crate::error::{CoreError, Result};
#[cfg(test)]
use crate::keymap::default_keymap_from_attached_stores;
use crate::keymap::{parse_chord_sequence, Chord, Keymap, KeymapSources, Resolution};
use crate::listing::{SortDirection as CoreSortDirection, SortKey as CoreSortKey};
use crate::locations::{matching_smb_network_location, sftp_location_id};
use crate::workspace::{
    ConnectionAttemptAction, ConnectionAttemptError, ConnectionAttemptFailure,
    ConnectionAttemptKind, ConnectionAttemptOpen, ConnectionAttemptStage, ConnectionEndpoint,
    PaneColumn, PendingConnectionAttempt, Tab, TaggedEvent, TerminalConnectionAttempt, Workspace,
    WorkspaceEvent,
};

/// Attempt window a caller gets when it omits `len` — re-exported from the
/// registry so the wire default and core's own default can never drift.
const MAX_ATTEMPT_WINDOW_DEFAULT: u32 = crate::workspace::DEFAULT_ATTEMPT_WINDOW as u32;

/// Map quickthorn-api's wire [`ApiSortKey`] onto the engine's [`CoreSortKey`].
///
/// `pub(crate)`: `workspace::commands`' `view.sort` handler reuses this
/// exact mapping rather than defining a second one — see that module's
/// docs.
pub(crate) fn to_core_sort_key(key: ApiSortKey) -> CoreSortKey {
    match key {
        ApiSortKey::Name => CoreSortKey::Name,
        ApiSortKey::Ext => CoreSortKey::Ext,
        ApiSortKey::Size => CoreSortKey::Size,
        ApiSortKey::Mtime => CoreSortKey::Mtime,
    }
}

/// Map quickthorn-api's wire [`ApiSortDirection`] onto the engine's
/// [`CoreSortDirection`]. `pub(crate)` — see [`to_core_sort_key`].
pub(crate) fn to_core_sort_direction(direction: ApiSortDirection) -> CoreSortDirection {
    match direction {
        ApiSortDirection::Asc => CoreSortDirection::Asc,
        ApiSortDirection::Desc => CoreSortDirection::Desc,
    }
}

/// The inverse of [`to_core_sort_key`] — used by [`tab_snapshot`] to render
/// a tab's live engine-level sort state back onto the wire for
/// `Query::Workspace`. `pub(crate)`: `session_persist`'s `capture_tab` reuses
/// this exact mapping to fill `TabSession::sort_key` rather than defining a
/// second one.
pub(crate) fn to_api_sort_key(key: CoreSortKey) -> ApiSortKey {
    match key {
        CoreSortKey::Name => ApiSortKey::Name,
        CoreSortKey::Ext => ApiSortKey::Ext,
        CoreSortKey::Size => ApiSortKey::Size,
        CoreSortKey::Mtime => ApiSortKey::Mtime,
    }
}

/// The inverse of [`to_core_sort_direction`] — see [`to_api_sort_key`].
/// `pub(crate)` for the same reason as [`to_api_sort_key`].
pub(crate) fn to_api_sort_direction(direction: CoreSortDirection) -> ApiSortDirection {
    match direction {
        CoreSortDirection::Asc => ApiSortDirection::Asc,
        CoreSortDirection::Desc => ApiSortDirection::Desc,
    }
}

/// Map the engine's [`CoreCategory`] onto quickthorn-api's wire [`ApiCategory`] —
/// used by [`commands_snapshot`] for `Query::Commands`.
fn to_api_category(category: CoreCategory) -> ApiCategory {
    match category {
        CoreCategory::Panel => ApiCategory::Panel,
        CoreCategory::Navigation => ApiCategory::Navigation,
        CoreCategory::Tabs => ApiCategory::Tabs,
        CoreCategory::History => ApiCategory::History,
        CoreCategory::Hotlist => ApiCategory::Hotlist,
        CoreCategory::Cursor => ApiCategory::Cursor,
        CoreCategory::Selection => ApiCategory::Selection,
        CoreCategory::Palette => ApiCategory::Palette,
        CoreCategory::File => ApiCategory::File,
        CoreCategory::Ui => ApiCategory::Ui,
    }
}

/// Drive `workspace` with an incoming [`Command`] — the wire-facing
/// boundary function: on failure, this returns [`ApiError`], not
/// [`CoreError`], so a consumer NEVER receives an opaque, unserializable
/// error (`docs/ARCHITECTURE.md` §8.5; Task 7.5). The rich [`CoreError`]
/// still exists and is still what every function this calls returns
/// internally — [`handle_command_core`] is that internal entry point, kept
/// separate so a native (non-wire) embedder within this crate could match
/// on `CoreError` directly if it ever needed to — but THIS function, the
/// one a transport actually calls, is where that conversion happens, via
/// `.map_err(ApiError::from)`.
///
/// - `Navigate` resolves `path` and navigates the workspace's active pane's
///   active tab — [`Workspace::navigate`] — instead of returning
///   `Unsupported` (Task 7.3).
/// - `SetSort`/`SetFilter` map the wire enums onto the engine's own (via
///   [`to_core_sort_key`]/[`to_core_sort_direction`]) and forward straight
///   onto the active tab, mirroring [`Workspace::set_sort`]/
///   [`Workspace::quick_filter`].
/// - `Execute` deserializes `args` against `id`'s registered argument type
///   and runs the attached handler via `registry.dispatch` — the wire entry
///   point onto [`Registry::dispatch`] (Task 7.3). An unregistered id, an
///   id with no handler attached, or arguments that don't fit all surface as
///   the same typed [`CoreError`] `Registry::dispatch` already returns,
///   converted to [`ApiError`] like every other failure here.
/// - The five job commands act on the workspace's attached queue
///   ([`Workspace::engine`]), which is where [`CoreError::NoEngine`] is now
///   raised: when there is no engine, not merely because the command names a
///   job (Task 9.12).
///
/// # Why a command can answer
/// `Option<QueryResult>` rather than `()`: `SubmitJob` answers
/// [`QueryResult::JobQueued`], naming the job it queued. That is unusual and
/// deliberate — quickthorn-api's own doc comment on the variant makes the argument
/// ("a caller that could not learn the id would have to guess which of the
/// queue's jobs was its own"), and the shape was pinned into the v3 schema
/// snapshot before this signature caught up with it. `file.rename` answers the
/// same variant for the same reason: its inline editor submits through this
/// gateway and cannot follow a rename it cannot name (see the `file.rename`
/// arm below). `file.archive_test` answers it too, so a frontend can open the
/// report for the exact job it submitted. Every other command answers `None`,
/// which is the honest shape for "this changed something and has nothing to
/// report"; a `CommandOutcome` enum of its own would strand `JobQueued` as dead
/// wire and cost a second snapshot bump for no new information.
///
/// `hotlist.quick_menu` requires the caller's current effective keymap and is
/// available through [`handle_command_with_keymap`]. This legacy entry point
/// refuses it without reading settings or composing another map.
pub fn handle_command(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    cmd: Command,
) -> std::result::Result<Option<QueryResult>, ApiError> {
    handle_command_api(workspace, registry, None, cmd)
}

/// Normalize diagnostic shortcut text without resolving a binding or capturing
/// navigation context. Hosts performing external writes before ordinary command
/// dispatch must check this before preparing that work.
pub fn normalize_binding_chord(chord: Option<&str>) -> Result<Option<String>> {
    chord
        .map(|chord| {
            crate::keymap::parse_chord_sequence(chord)
                .map(|sequence| crate::keymap::display_sequence(&sequence))
        })
        .transpose()
}

fn handle_command_api(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    keymap: Option<&Keymap>,
    cmd: Command,
) -> std::result::Result<Option<QueryResult>, ApiError> {
    if workspace.focused_folder_tree().is_some()
        && match &cmd {
            Command::Execute { id, .. } => {
                (id.starts_with("file.") && id != "file.clipboard_offer_lost")
                    || matches!(id.as_str(), "view.open" | "compare.files" | "sync.apply")
            }
            Command::PrepareFileTool { .. } | Command::ImportFiles { .. } => true,
            _ => false,
        }
    {
        return Err(CoreError::FileCommandInFolderTree.into());
    }
    let binding_chord = if let Command::Execute { binding_chord, .. } = &cmd {
        normalize_binding_chord(binding_chord.as_deref()).map_err(ApiError::from)?
    } else {
        None
    };
    if let Command::Execute { id, args, .. } = &cmd {
        if let Some(prepared) = workspace
            .prepare_favorite_relocation_command(registry, id, args)
            .map_err(ApiError::from)?
        {
            return workspace
                .finish_favorite_relocation(prepared.perform())
                .map(|result| Some(QueryResult::FavoriteRelocation(Box::new(result))))
                .map_err(ApiError::from);
        }
    }
    if !workspace.has_prepared_picks() {
        if let Some(prepared) = workspace
            .prepare_pick_command(&cmd)
            .map_err(ApiError::from)?
        {
            let outcome = prepared.perform();
            return workspace
                .finish_pick(Some(outcome), |ws| {
                    handle_command_core(ws, registry, keymap, cmd)
                })
                .map_err(ApiError::from)?
                .map_err(ApiError::from);
        }
    }
    let favorite = matches!(&cmd, Command::Execute { id, .. } if id == "hotlist.go");
    handle_command_core(workspace, registry, keymap, cmd).map_err(|error| {
        let needs_keymap =
            matches!(&error, CoreError::CommandNotWired(id) if id == "hotlist.quick_menu");
        let mut error = ApiError::from(error);
        if needs_keymap {
            error.action = Some(
                "Use handle_command_with_keymap with the caller's current effective keymap".into(),
            );
        }
        if favorite {
            if let Some(chord) = binding_chord {
                error.reason = format!("Shortcut `{chord}`: {}", error.reason);
                if error.kind == quickthorn_api::ApiErrorKind::FavoriteNotFound {
                    error.action =
                        Some("Open Favorites to choose or repair the shortcut target".into());
                }
            }
        }
        error
    })
}

/// Dispatch with the caller's current effective keymap. Required by commands
/// returning binding-aware observations; the legacy gateway refuses those.
pub fn handle_command_with_keymap(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    keymap: &Keymap,
    cmd: Command,
) -> std::result::Result<Option<QueryResult>, ApiError> {
    handle_command_api(workspace, registry, Some(keymap), cmd)
}

/// `file.rename` and `file.archive_test` answer the id of the job they queue
/// (see [`handle_command`]).
fn execute_file_job_returning_id(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    id: String,
    args: serde_json::Value,
) -> Result<Option<QueryResult>> {
    registry.validate_args(&id, &args)?;
    match id.as_str() {
        "file.archive_test" => workspace
            .test_archives()
            .map(|job| Some(QueryResult::JobQueued(job))),
        "file.rename" => rename_returning_id(workspace, id, args),
        _ => Err(CoreError::UnknownCommand(id)),
    }
}

fn rename_returning_id(
    workspace: &mut Workspace,
    id: String,
    args: serde_json::Value,
) -> Result<Option<QueryResult>> {
    let parsed: crate::command::RenameArgs =
        serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
            id,
            message: error.to_string(),
        })?;
    workspace
        .rename_captured_job(&parsed)
        .map(|job| job.map(QueryResult::JobQueued))
}

/// The [`CoreError`]-returning implementation [`handle_command`] wraps —
/// see that function's doc comment for why the split exists.
fn handle_command_core(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    keymap: Option<&Keymap>,
    cmd: Command,
) -> Result<Option<QueryResult>> {
    if !matches!(&cmd, Command::SetFileColorRules { .. }) {
        workspace.poll_cmdline_refresh();
    }
    match cmd {
        Command::SetFileColorRules {
            expected_revision,
            rules,
            dry_run,
            replace_unloadable,
        } => workspace
            .set_file_color_rules(&expected_revision, &rules, dry_run, replace_unloadable)
            .map(|result| Some(QueryResult::FileColorRulesSaved(result))),
        Command::EditManagedSettings { edit, dry_run } => workspace
            .edit_managed_settings(edit, dry_run)
            .map(|change| Some(QueryResult::ManagedSettingsChange(change))),
        Command::SetManagedSchedule { enabled } => workspace
            .set_managed_schedule(enabled)
            .map(|state| Some(QueryResult::ManagedSchedule(state))),
        Command::CmdlineSubmit {
            pane,
            line,
            confirmed,
        } => workspace
            .submit_cmdline(pane, line, confirmed)
            .map(|outcome| Some(QueryResult::CmdlineSubmitted(outcome))),
        Command::CmdlineRunInTerminal {
            pane,
            line,
            confirmed,
        } => workspace
            .terminal_cmdline(pane, line, confirmed)
            .map(|outcome| Some(QueryResult::CmdlineTerminal(outcome))),
        Command::CmdlineStop { run } => workspace.stop_cmdline(run).map(|()| None),
        Command::CmdlineHistoryForget { line } => workspace.forget_cmdline(&line).map(|()| None),
        Command::CmdlineHistoryClear => workspace.clear_cmdline().map(|()| None),
        Command::PrepareFileTool { source, purpose } => {
            workspace.prepare_file_tool(source, purpose).map(Some)
        }
        Command::PrepareFolderProperties { folder } => {
            workspace.prepare_folder_properties(&folder).map(Some)
        }
        Command::CloseFileTool { request_id } => {
            workspace.close_file_tool(request_id)?;
            Ok(None)
        }
        Command::LaunchApplication {
            request_id,
            application,
        } => {
            workspace.launch_file_application(request_id, application)?;
            Ok(None)
        }
        Command::NavigateRoute { pane, route } => {
            workspace.navigate_route(pane, route)?;
            Ok(None)
        }
        Command::SetCatalogueCursor { pane, cursor } => {
            workspace.set_catalogue_cursor(pane, cursor)?;
            Ok(None)
        }
        Command::Navigate { path } => {
            let target = VPath::parse(path.as_str())?;
            workspace.navigate(workspace.active_side(), target)?;
            Ok(None)
        }
        Command::SetSort { key, direction } => {
            workspace.set_sort(to_core_sort_key(key), to_core_sort_direction(direction))?;
            Ok(None)
        }
        Command::SetFilter { pattern } => {
            workspace.quick_filter(&pattern)?;
            Ok(None)
        }
        // Task 3.3: reaches the active pane's active tab's session via
        // `Workspace::cancel_active_enumeration`, the same "current
        // context" choke point `SetFilter`/`SetSort` use for their own
        // tab-scoped mutation. A no-op (never an error) once that session
        // has already finished — see
        // `crate::session::ListingSession::cancel_enumeration`'s
        // terminal-phase guard.
        Command::CancelListing => {
            workspace.cancel_active_enumeration()?;
            Ok(None)
        }
        Command::Execute { id, args, .. } => {
            if id == "queue.retry_failed" {
                registry.validate_args(&id, &args)?;
                let args: crate::command::JobIdArgs =
                    serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
                        id,
                        message: error.to_string(),
                    })?;
                return workspace
                    .retry_failed(args.job, false)
                    .map(QueryResult::RetryFailed)
                    .map(Some);
            }
            if id == "queue.reveal" {
                registry.validate_args(&id, &args)?;
                let args: crate::command::RevealJobArgs =
                    serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
                        id,
                        message: error.to_string(),
                    })?;
                return workspace
                    .reveal_job_path(args.job, args.which, args.pane)
                    .map(Some);
            }
            if matches!(id.as_str(), "cmdline.run" | "cmdline.run_in_terminal") {
                registry.validate_args(&id, &args)?;
                let args: crate::cmdline::SubmitArgs =
                    serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
                        id: id.clone(),
                        message: error.to_string(),
                    })?;
                let outcome = if id == "cmdline.run" {
                    QueryResult::CmdlineSubmitted(workspace.submit_cmdline(
                        args.pane,
                        args.line,
                        args.confirm,
                    )?)
                } else {
                    QueryResult::CmdlineTerminal(workspace.terminal_cmdline(
                        args.pane,
                        args.line,
                        args.confirm,
                    )?)
                };
                return Ok(Some(outcome));
            }
            if let Some((_, source)) = crate::cmdline::INSERTS
                .iter()
                .find(|(insert, _)| *insert == id)
            {
                registry.validate_args(&id, &args)?;
                let text = workspace.cmdline_insert_text(workspace.active_side(), *source)?;
                return Ok(Some(QueryResult::CmdlineInsertText(text)));
            }
            if let Some(write) =
                workspace.prepare_favorites_interchange_command(registry, &id, &args)?
            {
                return workspace
                    .finish_favorites_interchange_write(write.perform())
                    .map(Some);
            }
            if id == "hotlist.import.preview" || id == "hotlist.import.cancel" {
                registry.validate_args(&id, &args)?;
                let invalid = |_error: serde_json::Error| CoreError::InvalidArguments {
                    id: id.clone(),
                    message: "Invalid favorites import/export arguments".into(),
                };
                return if id == "hotlist.import.preview" {
                    let args: quickthorn_api::FavoritesImportPreviewArgs =
                        serde_json::from_value(args).map_err(invalid)?;
                    if let Some(error) =
                        crate::workspace::favorites_interchange_commands::source_unavailable(
                            args.source,
                        )
                    {
                        return Err(error.into());
                    }
                    Ok(Some(QueryResult::FavoritesImportStarted(
                        workspace.begin_favorites_import_preview(args)?,
                    )))
                } else {
                    let args: quickthorn_api::FavoritesImportCancelArgs =
                        serde_json::from_value(args).map_err(invalid)?;
                    Ok(Some(QueryResult::FavoritesImportCancelled(
                        workspace.cancel_favorites_import_preview(&args.preview)?,
                    )))
                };
            }
            if id == "hotlist.create_missing_folder" {
                registry.validate_args(&id, &args)?;
                let args =
                    serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
                        id,
                        message: error.to_string(),
                    })?;
                return workspace
                    .create_missing_folder(args)
                    .map(|r| Some(QueryResult::MissingFolderCreation(Box::new(r))));
            }
            if id == "hotlist.quick_menu" {
                registry.validate_args(&id, &args)?;
                let keymap = keymap.ok_or_else(|| CoreError::CommandNotWired(id.clone()))?;
                let context = workspace.capture_folder_context(None);
                return workspace
                    .folder_quick_menu(context, keymap)
                    .map(|menu| Some(QueryResult::FolderQuickMenu(menu)));
            }
            // Explicit place-command arms, so they can never fall through to
            // the stored favorite-mutation answer below.
            if id == "hotlist.open_group" {
                registry.validate_args(&id, &args)?;
                let args: quickthorn_api::HotlistOpenGroupArgs = serde_json::from_value(args)
                    .map_err(|error| CoreError::InvalidArguments {
                        id,
                        message: error.to_string(),
                    })?;
                return workspace
                    .open_group_tabs(args)
                    .map(|result| Some(QueryResult::GroupOpen(result)));
            }
            if id == "hotlist.undo_open" {
                registry.validate_args(&id, &args)?;
                return workspace
                    .undo_place_open()
                    .map(|result| Some(QueryResult::UndoOpen(result)));
            }
            if id == "hotlist.go" {
                registry.validate_args(&id, &args)?;
                let args: quickthorn_api::HotlistGoCommandArgs = serde_json::from_value(args)
                    .map_err(|error| CoreError::InvalidArguments {
                        id,
                        message: error.to_string(),
                    })?;
                let args = args.into_fields();
                if args.side.is_some() {
                    // Pick-only (favorite-places Decision 9): a destination, no open.
                    return workspace
                        .resolve_favorite_side(args)
                        .map(|result| Some(QueryResult::FolderDestination(result)));
                }
                if workspace.favorite_go_is_pair(&args)? {
                    return workspace
                        .open_pair_favorite(args)
                        .map(|result| Some(QueryResult::PairOpen(result)));
                }
                return workspace
                    .begin_favorite_open(args)
                    .map(|result| Some(QueryResult::FolderOpen(result)));
            }
            if id == "hotlist.project_show_file" {
                registry.validate_args(&id, &args)?;
                let parsed =
                    serde_json::from_value(args).map_err(|error| CoreError::InvalidArguments {
                        id: id.clone(),
                        message: error.to_string(),
                    })?;
                return workspace
                    .project_places_show_file(parsed)
                    .map(|result| Some(QueryResult::FolderOpen(result)));
            }
            if matches!(
                id.as_str(),
                "folders.resolve" | "folders.open" | "folders.complete" | "folders.cancel"
            ) {
                registry.validate_args(&id, &args)?;
                let parse_error = |error: serde_json::Error| CoreError::InvalidArguments {
                    id: id.clone(),
                    message: error.to_string(),
                };
                return match id.as_str() {
                    "folders.resolve" => workspace
                        .resolve_folder_destination(
                            serde_json::from_value(args).map_err(parse_error)?,
                        )
                        .map(|result| Some(QueryResult::FolderDestination(result))),
                    "folders.open" => workspace
                        .begin_folder_open(serde_json::from_value(args).map_err(parse_error)?)
                        .map(|result| Some(QueryResult::FolderOpen(result))),
                    "folders.complete" => workspace
                        .begin_folder_completion(serde_json::from_value(args).map_err(parse_error)?)
                        .map(|result| Some(QueryResult::FolderCompletion(result))),
                    _ => {
                        let args: quickthorn_api::FolderCancelArgs =
                            serde_json::from_value(args).map_err(parse_error)?;
                        workspace.cancel_folder_work(&args.intent)?;
                        Ok(None)
                    }
                };
            }
            if matches!(
                id.as_str(),
                "file.clipboard_copy" | "file.clipboard_cut" | "file.copy_path" | "file.copy_names"
            ) {
                registry.validate_args(&id, &args)?;
                let offer = crate::workspace::clipboard_offer_for(id.as_str());
                // The optional row address a context menu opened over a
                // non-cursor row carries — validated above against the very
                // schema this deserializes into.
                let parsed: crate::command::ClipboardCaptureArgs = serde_json::from_value(args)
                    .map_err(|error| CoreError::InvalidArguments {
                        id: id.clone(),
                        message: error.to_string(),
                    })?;
                return workspace
                    .capture_clipboard_files(
                        matches!(id.as_str(), "file.clipboard_copy" | "file.clipboard_cut"),
                        offer,
                        parsed.fallback_index,
                    )
                    .map(|files| Some(QueryResult::FileExport(files)));
            }
            if id.as_str() == "select.context_prepare" {
                registry.validate_args(&id, &args)?;
                let parsed: crate::command::SelectContextPrepareArgs = serde_json::from_value(args)
                    .map_err(|error| CoreError::InvalidArguments {
                        id: id.clone(),
                        message: error.to_string(),
                    })?;
                return workspace
                    .prepare_context_target(parsed)
                    .map(|scope| Some(QueryResult::ContextScope(scope)));
            }
            // `file.rename` answers the id of the job it queued, for the same
            // reason `Command::SubmitJob` does: the inline rename editor
            // submits through this gateway and can only follow its rename to a
            // terminal outcome if core names the job. `None` is the one
            // submission that queues nothing — an unchanged name, which the
            // spec closes without a job.
            if id == "folders.recent_clear" {
                registry.validate_args(&id, &args)?;
                return Ok(Some(QueryResult::RecentFoldersCleared(
                    workspace.clear_recent_folders(),
                )));
            }
            if id == "git.stage" || id == "git.unstage" || id == "git.open_worktree" {
                return execute_git_stage_or_worktree(workspace, registry, id, args);
            }
            if id == "user_command.run" {
                registry.validate_args(&id, &args)?;
                let parsed: crate::command::UserCommandRunArgs = serde_json::from_value(args)
                    .map_err(|error| CoreError::InvalidArguments {
                        id: id.clone(),
                        message: error.to_string(),
                    })?;
                let outcome =
                    workspace.run_user_command(quickthorn_api::UserCommandRunRequest {
                        id: parsed.id,
                        scope: parsed.scope,
                        dry_run: parsed.dry_run,
                        confirmed: parsed.confirmed,
                    })?;
                return Ok(Some(QueryResult::UserCommandOutcome(Box::new(outcome))));
            }
            if id == "folders.forget_suggestion" || id == "folders.clear_suggestions" {
                registry.validate_args(&id, &args)?;
                let parse_error = |error: serde_json::Error| CoreError::InvalidArguments {
                    id: id.clone(),
                    message: error.to_string(),
                };
                return if id == "folders.forget_suggestion" {
                    let parsed: quickthorn_api::ForgetSuggestionArgs =
                        serde_json::from_value(args).map_err(parse_error)?;
                    workspace
                        .execute_forget_suggestion(parsed)
                        .map(|outcome| Some(QueryResult::ForgetSuggestion(outcome)))
                } else {
                    let _: quickthorn_api::ClearSuggestionsArgs =
                        serde_json::from_value(args).map_err(parse_error)?;
                    workspace
                        .execute_clear_suggestions()
                        .map(|outcome| Some(QueryResult::ClearSuggestions(outcome)))
                };
            }
            if matches!(id.as_str(), "file.rename" | "file.archive_test") {
                return execute_file_job_returning_id(workspace, registry, id, args);
            }
            if matches!(
                id.as_str(),
                "trash.restore" | "trash.restore_to" | "trash.purge" | "trash.empty"
            ) {
                registry.validate_args(&id, &args)?;
                let parse_error = |error: serde_json::Error| CoreError::InvalidArguments {
                    id: id.clone(),
                    message: error.to_string(),
                };
                let job = match id.as_str() {
                    "trash.restore" => workspace
                        .trash_restore_job(serde_json::from_value(args).map_err(parse_error)?)?,
                    "trash.restore_to" => workspace
                        .trash_restore_to_job(serde_json::from_value(args).map_err(parse_error)?)?,
                    "trash.purge" => workspace
                        .trash_purge_job(serde_json::from_value(args).map_err(parse_error)?)?,
                    _ => workspace
                        .trash_empty_job(serde_json::from_value(args).map_err(parse_error)?)?,
                };
                return Ok(Some(QueryResult::JobQueued(job)));
            }
            if id.as_str() == "file.delete_permanent" {
                if let Some(capture) = workspace.active_trash_capture() {
                    registry.validate_args(&id, &args)?;
                    let parsed: crate::command::DeletePermanentArgs = serde_json::from_value(args)
                        .map_err(|error| CoreError::InvalidArguments {
                            id: id.clone(),
                            message: error.to_string(),
                        })?;
                    let job = workspace.trash_purge_job(quickthorn_api::TrashPurgeArgs {
                        capture,
                        confirmed: parsed.confirmed,
                    })?;
                    return Ok(Some(QueryResult::JobQueued(job)));
                }
            }
            if id.as_str() == "file.move" {
                if let Some(capture) = workspace.active_trash_capture() {
                    registry.validate_args(&id, &args)?;
                    let parsed: Option<crate::command::TransferArgs> = serde_json::from_value(args)
                        .map_err(|error| CoreError::InvalidArguments {
                            id: id.clone(),
                            message: error.to_string(),
                        })?;
                    let destination = match parsed.and_then(|a| a.destination) {
                        Some(dest) => {
                            let path = workspace.transfer_destination(
                                "file.move",
                                Some(crate::command::TransferArgs {
                                    destination: Some(dest),
                                }),
                            )?;
                            Some(VPathRepr::from(path.display()))
                        }
                        None => None,
                    };
                    let job =
                        workspace.trash_restore_to_job(quickthorn_api::TrashRestoreToArgs {
                            capture,
                            destination,
                            conflict_policy: None,
                        })?;
                    return Ok(Some(QueryResult::JobQueued(job)));
                }
            }
            registry.dispatch(workspace, &id, args)?;
            if id.starts_with("hotlist.")
                && !matches!(id.as_str(), "hotlist.go" | "hotlist.manage_open")
            {
                return Ok(workspace
                    .take_favorite_mutation_result()
                    .map(QueryResult::FavoriteMutation));
            }
            Ok(None)
        }

        // The job surface is answered from the attached queue. `NoEngine` is
        // still the answer — but for the one workspace that genuinely has no
        // engine, not for every workspace (Task 9.12 closing FINDING-4).
        // Refused explicitly rather than accepted and dropped: a caller that
        // submitted a copy and got `Ok` back would have every reason to
        // believe files were moving.
        Command::ImportFiles {
            options,
            destination,
            sources,
            intent,
            conflict,
            error,
        } => {
            let request = workspace.import_files_request(destination, sources, intent)?;
            workspace.refuse_git_revision_job(&request)?;
            // The capture seam (`workspace::reconcile`): the marks and view
            // context this request was accepted with, recorded here where both
            // the sources and their destinations are still known.
            let capture = workspace.plan_operation_capture(&request);
            // The paste seam (`workspace::interchange`): whether this request
            // is the accepted paste of the owned Cut offer, decided while the
            // request is still ours and recorded below with the id the engine
            // answered — the same two-step, for the same reason.
            let pastes_cut_offer = workspace.request_pastes_cut_offer(&request);
            let spec = quickthorn_ops::JobSpec::new(request, conflict)
                .with_error_policy(error)
                .with_transfer_options(workspace.resolve_transfer_options(&options));
            let id = engine(workspace)?
                .clone()
                .submit_deferred(spec)
                .map_err(from_ops)?;
            workspace.record_operation_capture(id, capture);
            if pastes_cut_offer {
                workspace.record_cut_offer_paste(id);
            }
            Ok(Some(QueryResult::JobQueued(id)))
        }
        Command::SubmitJob {
            submission,
            conflict,
            error,
        } => {
            // The caller's conflict policy is carried through verbatim and is
            // never defaulted — `ConflictPolicy` deliberately has no
            // `Default`, because `ARCHITECTURE.md` §5.4's "a job never
            // silently overwrites" is exactly what a default erodes (8.8).
            let options = match &submission {
                JobSubmission::Copy { options, .. }
                | JobSubmission::Move { options, .. }
                | JobSubmission::CopyTo { options, .. }
                | JobSubmission::MoveTo { options, .. } => {
                    workspace.resolve_transfer_options(options)
                }
                JobSubmission::Unpack { fast_write, .. } => quickthorn_ops::TransferOptions {
                    fast_write: workspace.resolve_fast_write(*fast_write),
                    ..quickthorn_ops::TransferOptions::default()
                },
                _ => quickthorn_ops::TransferOptions::default(),
            };
            let mut submission = submission;
            let pack = if let JobSubmission::Pack {
                encryption,
                password,
                no_compression,
                ..
            } = &mut submission
            {
                Some((*encryption, password.take(), *no_compression))
            } else {
                None
            };
            let read_only = read_only_policy(&submission);
            let request = to_job_request(submission)?;
            workspace.refuse_git_revision_job(&request)?;
            // Same capture seam as `Command::ImportFiles` above.
            let capture = workspace.plan_operation_capture(&request);
            let mut spec = quickthorn_ops::JobSpec::new(request, conflict)
                .with_error_policy(error)
                .with_read_only_policy(read_only)
                .with_transfer_options(options);
            let engine = engine(workspace)?;
            let id = match pack {
                Some((encryption, password, no_compression)) => {
                    spec.pack_no_compression = no_compression;
                    crate::workspace::archive_commands::submit_pack(
                        engine, spec, encryption, password,
                    )
                }
                None => engine.submit(spec),
            }
            .map_err(from_ops)?;
            workspace.record_operation_capture(id, capture);
            Ok(Some(QueryResult::JobQueued(id)))
        }
        Command::SetJobSpeedLimit { job, limit } => {
            engine(workspace)?
                .set_job_speed_limit(job, limit)
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::MoveQueuedJob { job, target } => {
            engine(workspace)?
                .move_queued_job(job, target)
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::PauseAllJobs => {
            engine(workspace)?.pause_all();
            Ok(None)
        }
        Command::ResumeAllJobs => {
            engine(workspace)?.resume_all();
            Ok(None)
        }
        Command::PauseJob { job } => {
            engine(workspace)?.pause(job).map_err(from_ops)?;
            Ok(None)
        }
        Command::ConfirmTransfer {
            options,
            alias_expectation,
            capture,
            destination,
            interpretation,
        } => {
            let outcome = workspace
                .prepare_transfer_confirmation_with_options(
                    capture,
                    destination,
                    alias_expectation,
                    &options,
                )?
                .perform();
            workspace
                .finish_transfer_confirmation(outcome, interpretation)
                .map(|result| Some(QueryResult::TransferConfirmation(result)))
        }
        Command::ResolveArchivePassword {
            job,
            decision,
            expected_generation,
            password,
        } => {
            engine(workspace)?
                .resolve_archive_password_with_input(
                    job,
                    decision,
                    expected_generation,
                    password.map(crate::workspace::archive_commands::into_vfs_password),
                )
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::ResolveConflictNamed(resolution) => {
            engine(workspace)?
                .resolve_conflict_named_observed(
                    resolution.job,
                    &resolution.name,
                    resolution.expected_generation,
                )
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::ResolveFailure {
            job,
            decision,
            expected_generation,
        } => {
            engine(workspace)?
                .resolve_failure_observed(job, decision, expected_generation)
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::ResolveReadOnly {
            job,
            decision,
            apply_to_all,
            expected_generation,
        } => resolve_read_only(workspace, job, decision, apply_to_all, expected_generation),
        Command::ResumeJob { job } => {
            engine(workspace)?.resume(job).map_err(from_ops)?;
            Ok(None)
        }
        Command::ResumeRecovered { job } => {
            engine(workspace)?
                .resume_recovered_job(job)
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::CancelJob { job } => {
            engine(workspace)?.cancel(job).map_err(from_ops)?;
            Ok(None)
        }
        Command::ResolveConflict {
            job,
            decision,
            apply_to_all,
            expected_generation,
        } => {
            // `apply_to_all` arrives already defaulted to `false` by serde
            // when omitted, and is forwarded as it stands: an omitted flag
            // means *this one*, never *all of them* (8.8).
            engine(workspace)?
                .resolve_conflict_observed(job, decision, apply_to_all, expected_generation)
                .map_err(from_ops)?;
            Ok(None)
        }
        // Task 3.1: `Engine::acknowledge_issues` never fails once the job is
        // found — an unknown `job` is the only refusal, typed rather than
        // the untyped `Ops` string `Query::JobErrors` uses for the same
        // situation (kept there for compatibility; see `CoreError::Ops`'s
        // doc comment).
        Command::AcknowledgeIssues { job, version } => {
            engine(workspace)?
                .acknowledge_issues(job, version)
                .ok_or(CoreError::UnknownJob(job))?;
            Ok(None)
        }
        Command::ClearHistory => {
            engine(workspace)?.clear_history().map_err(from_ops)?;
            Ok(None)
        }
        Command::DismissHistoryJob { job } => {
            engine(workspace)?
                .dismiss_history_job(job)
                .map_err(from_ops)?;
            Ok(None)
        }
        Command::RetryElevated {
            job,
            items,
            generation,
            dry_run,
            expect_digest,
            offset,
            len,
        } => {
            let engine = engine(workspace)?;
            crate::elevation::check_window(len)?;
            if dry_run {
                Ok(Some(QueryResult::ElevationPlan(crate::elevation::plan(
                    engine, job, &items, generation, offset, len,
                )?)))
            } else {
                Ok(Some(QueryResult::ElevatedJob(
                    engine
                        .retry_elevated(job, &items, generation, expect_digest.as_deref())
                        .map_err(from_ops)?,
                )))
            }
        }
        Command::RetryFailed { job, dry_run } => Ok(Some(QueryResult::RetryFailed(
            workspace.retry_failed(job, dry_run)?,
        ))),
        Command::RevealJobPath { job, which, pane } => {
            workspace.reveal_job_path(job, which, pane).map(Some)
        }
        Command::StopRecoveryAttempt {
            path,
            attempt,
            window,
        } => {
            let path = VPath::parse(path.as_str())?;
            stop_recovery_attempt(workspace, &path, attempt, &window)
                .map(|result| Some(QueryResult::RecoveryStop(result)))
        }

        command @ Command::UpdateSettings { .. } => {
            let Some(prepared) = workspace.prepare_favorite_health_settings(&command)? else {
                return Ok(None);
            };
            workspace.finish_favorite_health_settings(prepared.perform())
        }

        Command::SetFolderTreeLayout { layout } => {
            workspace.set_folder_tree_setting(layout)?;
            Ok(None)
        }
        Command::AppFocused => {
            workspace.app_focused();
            Ok(None)
        }
        Command::SetGitEnabled { enabled } => {
            workspace.set_git_enabled(enabled)?;
            Ok(None)
        }
        Command::SetGitDimIgnored { enabled } => {
            workspace.set_git_dim_ignored(enabled)?;
            Ok(None)
        }
        Command::SetVcsBadgePosition { position } => {
            workspace.set_vcs_badge_position(position)?;
            Ok(None)
        }
        Command::OpenGitChanges { pane } => {
            workspace.open_git_changes(pane)?;
            Ok(None)
        }
        Command::RefreshGitChanges => {
            workspace.refresh_git_changes()?;
            Ok(None)
        }
        Command::JumpGitChange { generation, index } => {
            workspace.jump_git_change(generation, index)?;
            Ok(None)
        }
        Command::DiffGitChange {
            generation,
            index,
            kind,
        } => {
            workspace.diff_git_change(generation, index, kind)?;
            Ok(None)
        }
        Command::SetQuickViewGitDiff { kind } => {
            workspace.set_quick_view_git_diff(kind)?;
            Ok(None)
        }
        Command::OpenGitFileHistory { path } => {
            workspace.open_git_file_history(path)?;
            Ok(None)
        }
        Command::LoadMoreGitFileHistory => {
            workspace.load_more_git_file_history()?;
            Ok(None)
        }
        Command::ViewGitHistoryCommit { generation, index } => {
            workspace.view_git_history_commit(generation, index)?;
            Ok(None)
        }
        Command::DiffGitHistoryCommit { generation, index } => {
            workspace.diff_git_history_commit(generation, index)?;
            Ok(None)
        }
        Command::BlameGitFile { path, start, end } => {
            workspace.blame_git_file(path, start, end)?;
            Ok(None)
        }
        Command::CancelGitBlame => {
            workspace.cancel_git_blame();
            Ok(None)
        }
        Command::OpenGitRevision { rev, side } => {
            workspace.open_git_revision(&rev, side)?;
            Ok(None)
        }
        Command::StageGitFiles { paths, confirmed } => {
            let outcome = workspace.stage_git_files(paths, confirmed)?;
            Ok(Some(QueryResult::GitIndexOutcome(
                to_api_git_index_outcome(outcome),
            )))
        }
        Command::ConfirmGitStage { confirmed } => {
            let outcome = workspace.confirm_git_stage(confirmed)?;
            Ok(Some(QueryResult::GitIndexOutcome(
                to_api_git_index_outcome(outcome),
            )))
        }
        Command::UnstageGitFiles { paths } => {
            let outcome = workspace.unstage_git_files(paths)?;
            Ok(Some(QueryResult::GitIndexOutcome(
                to_api_git_index_outcome(outcome),
            )))
        }
        Command::OpenGitWorktree { path, side } => {
            let outcome = workspace.open_git_worktree(&path, side)?;
            Ok(Some(QueryResult::GitWorktreeOpened(
                to_api_git_worktree_opened(outcome),
            )))
        }
        Command::SetSvnEnabled { enabled } => {
            workspace.set_svn_enabled(enabled)?;
            Ok(None)
        }
        Command::OpenSvnChanges { pane } => {
            workspace.open_svn_changes(pane)?;
            Ok(None)
        }
        Command::RefreshSvnChanges => {
            workspace.refresh_svn_changes()?;
            Ok(None)
        }
        Command::CheckSvnServer => {
            workspace.check_svn_server()?;
            Ok(None)
        }
        Command::JumpSvnChange { generation, index } => {
            workspace.jump_svn_change(generation, index)?;
            Ok(None)
        }
        Command::SetVcsQuickActionsEnabled { enabled } => {
            workspace.set_vcs_quick_actions_enabled(enabled)?;
            Ok(None)
        }
        Command::RunVcsQuickAction(request) => {
            let plan = workspace.run_vcs_quick_action(*request)?;
            Ok(Some(QueryResult::VcsQuickActionOutcome(Box::new(plan))))
        }
        Command::SaveUserCommands { commands } => {
            let snapshot = workspace.save_user_commands(commands)?;
            Ok(Some(QueryResult::UserCommands(snapshot)))
        }
        Command::SetPinnedCommands { pinned_commands } => {
            let snapshot = workspace.set_pinned_commands(pinned_commands)?;
            Ok(Some(QueryResult::Settings(snapshot)))
        }
        Command::RunUserCommand(request) => {
            let outcome = workspace.run_user_command(*request)?;
            Ok(Some(QueryResult::UserCommandOutcome(Box::new(outcome))))
        }
        Command::SessionFlush => {
            workspace.flush_session().map_err(CoreError::from)?;
            Ok(None)
        }

        // ------------------------------------------------------- keymap ---
        Command::RebindKey {
            chord,
            command,
            args,
        } => {
            let favorites = workspace.favorite_binding_cache();
            let (displaced, displaced_bindings, overrides) = crate::rebind_key_detailed(
                KeymapSources {
                    settings: workspace.settings_store(),
                    user: workspace.user_keymap_store(),
                },
                workspace.keymap_variant(),
                registry,
                favorites.as_ref().copied(),
                &chord,
                &command,
                args.unwrap_or(serde_json::Value::Null),
            )?;
            workspace.update_folder_picker_bindings(&overrides);
            Ok(Some(QueryResult::KeymapRebound {
                displaced,
                displaced_bindings,
            }))
        }
        Command::UnbindKey { chord } => {
            let sequence = parse_chord_sequence(&chord)?;
            let store = user_keymap_store(workspace)?;
            let mut overrides = store.load(phase2a_catalog())?;
            overrides.mask(sequence);
            crate::keymap::picker::compose_picker(overrides.layer(), workspace.keymap_variant())?;
            store.save(&overrides)?;
            workspace.update_folder_picker_bindings(&overrides);
            Ok(None)
        }
        Command::ResetKeymap { chord } => {
            let store = user_keymap_store(workspace)?;
            match chord {
                Some(chord) => {
                    let sequence = parse_chord_sequence(&chord)?;
                    let mut overrides = store.load(phase2a_catalog())?;
                    overrides.clear(&sequence);
                    crate::keymap::picker::compose_picker(
                        overrides.layer(),
                        workspace.keymap_variant(),
                    )?;
                    store.save(&overrides)?;
                    workspace.update_folder_picker_bindings(&overrides);
                }
                // Deliberately skips `store.load` entirely: a fresh, empty
                // `UserOverrides::default()` is written unconditionally, so
                // "reset everything" stays usable even when the on-disk
                // file is malformed — the keymap-customization spec's
                // "recovery does not require editing the file by hand"
                // scenario, and the exact reason `UserKeymapStore::at`/
                // `open_default` never read the file at construction (see
                // that module's docs).
                None => {
                    let overrides = crate::keymap::UserOverrides::default();
                    store.save(&overrides)?;
                    workspace.update_folder_picker_bindings(&overrides);
                }
            }
            Ok(None)
        }
        Command::SetTrashCursor { pane, tab, key } => {
            workspace.set_trash_cursor(pane, tab, key)?;
            Ok(None)
        }
        Command::ToggleTrashSelect { pane, tab, key } => {
            workspace.toggle_trash_select(pane, tab, key)?;
            Ok(None)
        }
        Command::SelectAllTrash { pane, tab } => {
            workspace.select_all_trash(pane, tab)?;
            Ok(None)
        }
        Command::ClearTrashSelection { pane, tab } => {
            workspace.clear_trash_selection(pane, tab)?;
            Ok(None)
        }
        Command::SetTrashFilter { pane, tab, filter } => {
            workspace.set_trash_filter(pane, tab, filter)?;
            Ok(None)
        }
        Command::SetTrashSort { pane, tab, sort } => {
            workspace.set_trash_sort(pane, tab, sort)?;
            Ok(None)
        }
        Command::RefreshTrash { pane, tab } => {
            workspace.refresh_trash_tab(pane, tab)?;
            Ok(None)
        }
        Command::OpenOsTrash => {
            workspace.open_os_trash()?;
            Ok(None)
        }
    }
}

/// The settings store a settings command or query is answered from.
///
/// [`CoreError::SettingsIo`] when the workspace holds none — the same "no
/// store configured" refusal the connections store surfaces.
///
/// `pub(crate)`: [`crate::workspace::commands::Workspace::update_settings`]
/// and `cycle_theme` reuse this helper so the registry path refuses a
/// store-less workspace exactly the way the wire commands do — one error
/// message, one refusal, two doors (the same arrangement as [`from_ops`]).
pub(crate) fn settings_store(workspace: &Workspace) -> Result<&crate::SettingsStore> {
    workspace
        .settings_store()
        .ok_or_else(|| CoreError::SettingsIo("no settings store configured".into()))
}

/// The session store a session command or query is answered from.
///
/// [`CoreError::SessionIo`] when the workspace holds none — the same "no
/// store configured" refusal the settings store surfaces.
pub(crate) fn session_store(workspace: &Workspace) -> Result<&crate::SessionStore> {
    workspace
        .session_store()
        .ok_or_else(|| CoreError::SessionIo("no session store configured".into()))
}

/// The user keymap overrides store a `RebindKey`/`UnbindKey`/`ResetKeymap`
/// command is answered from.
///
/// [`CoreError::KeymapIo`] when the workspace holds none — the same "no
/// store configured" refusal [`settings_store`] surfaces: a rebind that
/// reported success while writing nowhere would be a false success, exactly
/// the failure class Runtime Integrity forbids.
fn user_keymap_store(workspace: &Workspace) -> Result<&crate::UserKeymapStore> {
    workspace
        .user_keymap_store()
        .ok_or_else(|| CoreError::KeymapIo("no user keymap store configured".into()))
}

/// `Command::ResolveReadOnly`: answer the read-only question `job` is parked
/// on. An unknown job is refused as [`CoreError::UnknownJob`]; the engine
/// refuses an answer for a job not parked on one, or for an older question.
fn resolve_read_only(
    workspace: &Workspace,
    job: quickthorn_api::JobId,
    decision: quickthorn_api::ReadOnlyDecision,
    apply_to_all: bool,
    expected_generation: Option<u64>,
) -> Result<Option<QueryResult>> {
    let engine = engine(workspace)?;
    engine.job(job).ok_or(CoreError::UnknownJob(job))?;
    engine
        .resolve_read_only(job, decision, apply_to_all, expected_generation)
        .map_err(from_ops)?;
    Ok(None)
}

/// The read-only policy `submission` states: only a delete has one.
fn read_only_policy(submission: &JobSubmission) -> quickthorn_api::ReadOnlyPolicy {
    match submission {
        JobSubmission::Delete { read_only, .. } => *read_only,
        _ => quickthorn_api::ReadOnlyPolicy::default(),
    }
}

/// The queue a job command or query is answered from.
///
/// [`CoreError::NoEngine`] when the workspace holds none — the refusal 8.7
/// bought, now narrowed to the case it was always about.
fn engine(workspace: &Workspace) -> Result<&std::sync::Arc<quickthorn_ops::Engine>> {
    workspace.engine().ok_or(CoreError::NoEngine)
}

/// An engine refusal, as this crate's error.
///
/// Typed branches, not one string conversion. A [`quickthorn_ops::OpsError::Vfs`] is a *filesystem* failure
/// that happened to be noticed by the queue, and it stays one: unwrapped into
/// [`CoreError::Vfs`], it reaches the wire as `ApiErrorKind::Vfs` carrying the
/// failing path in `target`, exactly like every other VFS failure — where
/// stringifying it would have delivered `kind: Ops, target: null` and left a
/// frontend parsing prose for the path. That is precisely the collapse this
/// crate's error policy forbids ("map them faithfully, do not collapse
/// everything into one stringly variant" — see [`crate::error`]'s `classify`).
///
/// Undo and redo submission errors keep their empty/busy/unsupported/stale
/// class ([`crate::undo_wire`]); the
/// remaining variants — [`quickthorn_ops::OpsError::InvalidRequest`] and
/// [`quickthorn_ops::OpsError::Journal`] — are about the queue rather than a path,
/// and become [`CoreError::Ops`] with the engine's own message.
/// `CoreError` cannot simply hold the `OpsError`: it is `Clone + PartialEq`
/// and `OpsError` is neither.
///
/// `pub(crate)`: [`crate::workspace::commands::Workspace::submit_job`] — the
/// keystroke path onto the same `Engine::submit` — routes through this rather
/// than defining a second mapping, the same way it reuses
/// [`to_core_sort_key`]. Two copies of this would be two answers to "what does
/// a failed copy look like on the wire", differing by which door it came in.
pub(crate) fn from_ops(err: quickthorn_ops::OpsError) -> CoreError {
    use quickthorn_api::ApiErrorKind as Kind;
    use quickthorn_ops::OpsError;

    let (kind, target) = match &err {
        OpsError::InvalidTransferPattern { field, index, .. } => (
            Kind::InvalidTransferPattern {
                field: (*field).to_owned(),
                index: *index,
            },
            None,
        ),
        OpsError::InvalidTransferSpeedLimit { limit } => (
            Kind::InvalidTransferSpeedLimit {
                limit: *limit,
                min: quickthorn_ops::MIN_TRANSFER_SPEED_LIMIT,
                max: quickthorn_ops::MAX_TRANSFER_SPEED_LIMIT,
            },
            None,
        ),
        OpsError::TerminalTransferSpeedLimit { job } => {
            (Kind::TerminalTransferSpeedLimit { job: *job }, None)
        }
        OpsError::NotTransferJob { job } => (Kind::NotTransferJob { job: *job }, None),
        OpsError::SpeedLimitJobNotFound { job } => return CoreError::UnknownJob(*job),
        OpsError::VerifyUnavailable { destination } => {
            (Kind::VerifyUnavailable, Some(destination.to_string()))
        }
        _ => {
            return match err {
                OpsError::Vfs(inner) => CoreError::Vfs(inner),
                OpsError::Undo(inner) => crate::undo_wire::from_undo_submit(inner),
                OpsError::Redo(inner) => crate::undo_wire::from_redo_submit(inner),
                other => CoreError::Ops(other.to_string()),
            }
        }
    };
    CoreError::Transfer {
        kind: Box::new(kind),
        target,
        reason: err.to_string(),
    }
}

/// Handle pure operation-engine commands (`PauseJob`, `ResumeJob`,
/// `ResumeRecovered`, `CancelJob`) directly against `engine` without locking
/// [`Workspace`]. Returns `None` for any command that touches workspace state.
pub fn try_engine_command(
    engine: &quickthorn_ops::Engine,
    command: &Command,
) -> Option<Result<Option<QueryResult>>> {
    match command {
        Command::PauseJob { job } => Some(engine.pause(*job).map(|()| None).map_err(from_ops)),
        Command::ResumeJob { job } => Some(engine.resume(*job).map(|()| None).map_err(from_ops)),
        Command::ResumeRecovered { job } => Some(
            engine
                .resume_recovered_job(*job)
                .map(|()| None)
                .map_err(from_ops),
        ),
        Command::CancelJob { job } => Some(engine.cancel(*job).map(|()| None).map_err(from_ops)),
        _ => None,
    }
}

/// Answer pure operation-engine queries directly against `engine` without
/// locking [`Workspace`]. Returns `None` for queries that read or reconcile
/// workspace state.
pub fn try_engine_query(
    engine: &quickthorn_ops::Engine,
    query: &Query,
) -> Option<Result<QueryResult>> {
    try_engine_query_with_create_edits(engine, query, true)
}

/// Like [`try_engine_query`], and also serves `Query::Jobs` and `Query::Job`
/// off the workspace lock whenever `has_pending_create_edits` is `false` (no
/// `file.create`-and-open launches are waiting for post-completion reconcile).
pub fn try_engine_query_with_create_edits(
    engine: &quickthorn_ops::Engine,
    query: &Query,
    has_pending_create_edits: bool,
) -> Option<Result<QueryResult>> {
    match query {
        Query::Jobs if !has_pending_create_edits => Some(Ok(QueryResult::Jobs(
            engine
                .jobs()
                .iter()
                .map(|summary| to_api_job_info(summary, engine))
                .collect(),
        ))),
        Query::Job { job } if !has_pending_create_edits => Some(Ok(QueryResult::Job(
            engine
                .job(*job)
                .as_ref()
                .map(|summary| to_api_job_info(summary, engine)),
        ))),
        Query::Undo => Some(Ok(QueryResult::Undo(crate::undo_wire::undo_info(engine)))),
        Query::QueueSummary => Some(Ok(QueryResult::QueueSummary(to_api_queue_summary(
            &engine.queue_summary(),
        )))),
        Query::QueueWindow {
            view,
            offset,
            len,
            filter,
        } => {
            if *len > MAX_ROW_WINDOW_LEN {
                return Some(Err(CoreError::WindowLenExceeded {
                    requested: *len,
                    max: MAX_ROW_WINDOW_LEN,
                }));
            }
            let window =
                engine.queue_window(to_ops_queue_view(*view), *offset, *len, filter.as_ref());
            Some(Ok(QueryResult::QueueWindow(to_api_queue_window(
                &window, engine,
            ))))
        }
        Query::TransferDetail { job } => {
            let observation = match engine.observation(*job) {
                Some(obs) => obs,
                None => return Some(Err(CoreError::UnknownJob(*job))),
            };
            Some(Ok(QueryResult::TransferDetail(to_api_observation(
                &observation,
                engine.archive_test_summary(*job),
            ))))
        }
        Query::FileOutcomeWindow { job, offset, len } => {
            if *len > MAX_ROW_WINDOW_LEN {
                return Some(Err(CoreError::WindowLenExceeded {
                    requested: *len,
                    max: MAX_ROW_WINDOW_LEN,
                }));
            }
            let window = match engine.file_outcomes(*job, *offset, *len) {
                Some(window) => window,
                None => return Some(Err(CoreError::UnknownJob(*job))),
            };
            Some(Ok(QueryResult::FileOutcomeWindow(
                to_api_file_outcome_window(&window),
            )))
        }
        Query::JobErrors { job, offset, len } => {
            let window = match engine.failures(*job, *offset, *len) {
                Some(window) => window,
                None => return Some(Err(CoreError::Ops(format!("no such job: {job}")))),
            };
            Some(Ok(QueryResult::JobErrors(to_api_job_error_window(
                &window, engine, *job, *offset,
            ))))
        }
        Query::ElevationAudit { job, offset, len } => Some(
            crate::elevation::audit(engine, *job, *offset, *len).map(QueryResult::ElevationAudit),
        ),
        _ => None,
    }
}

/// Answer `q` against `workspace`/`registry`/`keymap` — the wire-facing
/// boundary function; see [`handle_command`]'s doc comment for why this
/// returns [`ApiError`] rather than [`CoreError`] and why
/// [`handle_query_core`] exists alongside it.
///
/// - `ListWindow` looks `tab` up across both pane columns
///   ([`Workspace::find_tab`]) and answers via [`crate::workspace::Tab::query_window`],
///   which is also what decorates the window with that tab's selection and
///   cursor before it crosses the boundary. An unknown `tab` is
///   [`CoreError::UnknownTab`] — Phase 2's tab addressing replaces the
///   Phase-0-era path-mismatch check this same query used to need.
/// - `Workspace` and `Hotlist` are bounded by tab count and hotlist size
///   respectively (ADR-0002), built by [`workspace_snapshot`]/
///   [`Workspace::hotlist_window`]. `Commands` is bounded by registry size, built by
///   [`commands_snapshot`] (now with an optional fuzzy `query`).
/// - `ListWindow`/`Workspace`/`Hotlist`/`Locations`/`TabHistory` require `workspace` to be
///   `Some`; `Commands`/`ResolveChord` accept `None` — see the module docs'
///   "Workspace-optional queries" section.
pub fn handle_query(
    mut workspace: Option<&mut Workspace>,
    registry: &Registry<Workspace>,
    keymap: &Keymap,
    q: Query,
) -> std::result::Result<QueryResult, ApiError> {
    if let Some(workspace) = workspace
        .as_deref_mut()
        .filter(|_| !matches!(&q, Query::FileColorRules | Query::FileColorPreview { .. }))
    {
        workspace.poll_cmdline_refresh();
    }
    handle_query_core(workspace, registry, keymap, q).map_err(ApiError::from)
}

fn query_edit_sessions(workspace: Option<&mut Workspace>) -> Result<QueryResult> {
    let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
    workspace.poll_edit_sessions_now();
    Ok(QueryResult::EditSessions(
        workspace
            .edit_sessions()
            .into_iter()
            .map(to_api_edit_session)
            .collect(),
    ))
}

fn to_api_edit_session(record: crate::EditSessionRecord) -> quickthorn_api::EditSessionSnapshot {
    use crate::EditSessionState as CoreState;
    use quickthorn_api::EditSessionState as ApiState;

    quickthorn_api::EditSessionSnapshot {
        id: record.id,
        source_path: record.source_path.map(|path| path.display()),
        source_route: record.source_route,
        temp_path: record.temp_file.to_string_lossy().into_owned(),
        state: match record.state {
            CoreState::Clean => ApiState::Clean,
            CoreState::ModifiedPendingSync => ApiState::ModifiedPendingSync,
            CoreState::Syncing => ApiState::Syncing,
            CoreState::Conflict => ApiState::Conflict,
            CoreState::SyncFailed => ApiState::SyncFailed,
            CoreState::RecoveredDirty => ApiState::RecoveredDirty,
        },
        dirty: record.dirty,
        conflict: record.conflict,
        last_error: record.last_error,
        active_job_id: record.active_job_id,
    }
}

/// The [`CoreError`]-returning implementation [`handle_query`] wraps.
fn handle_query_core(
    workspace: Option<&mut Workspace>,
    registry: &Registry<Workspace>,
    keymap: &Keymap,
    q: Query,
) -> Result<QueryResult> {
    match q {
        Query::EditSessions => query_edit_sessions(workspace),
        Query::FileColorRules => Ok(QueryResult::FileColorRules(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .query_file_color_rules(),
        )),
        Query::FileColorPreview {
            rules,
            tab,
            offset,
            len,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .query_file_color_preview(&rules, tab, offset, len)
            .map(|preview| QueryResult::FileColorPreview(Box::new(preview))),
        Query::FolderTree { view, offset, len } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .folder_tree_window(view, offset, len)
            .map(QueryResult::FolderTree),
        Query::CmdlineDockState { pane, line } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .cmdline_dock_state(pane, line.as_deref())
            .map(QueryResult::CmdlineDockState),
        Query::CmdlineInsertText { pane, source } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .cmdline_insert_text(pane, source)
            .map(QueryResult::CmdlineInsertText),
        Query::CmdlineRuns => Ok(QueryResult::CmdlineRuns(
            workspace.ok_or(CoreError::NoWorkspace)?.cmdline_runs(),
        )),
        Query::CmdlineOutputWindow { run, offset, limit } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .cmdline_output(run, offset, limit)
            .map(QueryResult::CmdlineOutputWindow),
        Query::CmdlineHistory {
            pane,
            prefix,
            limit,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .cmdline_history(pane, prefix.as_deref(), limit)
            .map(QueryResult::CmdlineHistory),
        Query::CmdlineCompletion { pane, line, caret } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .cmdline_complete(pane, &line, caret)
            .map(QueryResult::CmdlineCompletion),
        Query::ProjectPlaces { pane } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::ProjectPlaces(
                workspace.project_places_snapshot(pane),
            ))
        }
        Query::GroupOpenStatus { intent, generation } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .group_open_status(&intent, generation)
            .map(|r| QueryResult::GroupOpenStatus(Box::new(r))),
        Query::ResolveFavoriteTarget { query } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .begin_dynamic_resolution(query)
            .map(QueryResult::FavoriteTargetResolution),
        Query::MissingFolderCreation { intent } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .missing_folder_creation_status(&intent)
            .map(|r| QueryResult::MissingFolderCreation(Box::new(r))),
        Query::FavoriteTargetResolution { intent, generation } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .dynamic_resolution_status(&intent, generation)
            .map(QueryResult::FavoriteTargetResolution),
        Query::BindingPreview {
            chord,
            command,
            args,
            host,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let favorites = workspace.favorite_binding_cache();
            crate::binding_preview(
                KeymapSources {
                    settings: workspace.settings_store(),
                    user: workspace.user_keymap_store(),
                },
                registry,
                favorites.as_ref().copied(),
                &chord,
                &command,
                args.unwrap_or(serde_json::Value::Null),
                host,
            )
            .map(QueryResult::BindingPreview)
        }
        Query::PrepareDroppedFavorite { source, intent } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let prepared = workspace.prepare_dropped_favorite(source, intent)?;
            workspace
                .finish_dropped_favorite(prepared.perform())
                .map(QueryResult::DroppedFavoriteDraft)
        }
        Query::CancelDroppedFavorite { intent } => {
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .cancel_dropped_favorite(&intent)?;
            Ok(QueryResult::DroppedFavoriteCancelled { intent })
        }
        Query::ReleaseDroppedFavorite { token } => {
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .release_dropped_favorite(token);
            Ok(QueryResult::DroppedFavoriteReleased { token })
        }
        Query::ParseTransferFilter { text, match_case } => {
            crate::transfer_filter::parse(&text, match_case).map(QueryResult::TransferFilter)
        }
        Query::PrepareTransfer {
            operation,
            same_folder,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .prepare_transfer_to(operation, same_folder)
            .map(QueryResult::TransferDraft),
        Query::PrepareRecordedTransfer {
            operation,
            source,
            destination,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .prepare_recorded_transfer(operation, source, destination)
            .map(QueryResult::TransferDraft),
        Query::ValidateTransfer {
            capture,
            destination,
            alias_expectation,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let prepared = workspace.prepare_transfer_preview(
                capture,
                destination,
                alias_expectation.as_ref(),
            )?;
            Ok(QueryResult::TransferValidation(
                workspace.finish_transfer_validation_checked(prepared.perform())?,
            ))
        }
        Query::ReleaseTransfer { capture } => {
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .release_transfer(capture);
            Ok(QueryResult::TransferReleased { capture })
        }
        Query::ChosenScope => workspace
            .ok_or(CoreError::NoWorkspace)?
            .capture_chosen_scope()
            .map(QueryResult::ChosenScope),
        Query::FolderFavoriteDraft { source } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .folder_favorite_draft(source)
            .map(QueryResult::FolderFavoriteDraft),
        Query::FolderOpen { intent } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .folder_open_result(&intent)
            .map(QueryResult::FolderOpen),
        Query::FolderCompletion { intent, generation } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .folder_completion_window(&intent, generation)
            .map(QueryResult::FolderCompletion),
        Query::FolderSearch { query } => {
            let mut window = workspace
                .ok_or(CoreError::NoWorkspace)?
                .folder_search(query)?;
            let bindings = crate::keymap::favorite_bindings(keymap);
            for row in &mut window.rows {
                row.bindings = row
                    .favorite_id
                    .as_ref()
                    .and_then(|id| bindings.get(id))
                    .cloned()
                    .unwrap_or_default();
            }
            for pair in &mut window.pairs {
                pair.bindings = bindings.get(&pair.id).cloned().unwrap_or_default();
            }
            Ok(QueryResult::FolderSearch(window))
        }
        Query::FolderSuggestions { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            if len > crate::suggestions::MAX_OBSERVATION_WINDOW {
                return Err(CoreError::WindowLenExceeded {
                    requested: len,
                    max: crate::suggestions::MAX_OBSERVATION_WINDOW,
                });
            }
            Ok(QueryResult::FolderSuggestions(
                workspace.folder_suggestions_window(offset, len),
            ))
        }
        Query::FolderQuickMenu { context } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .folder_quick_menu(context, keymap)
            .map(QueryResult::FolderQuickMenu),
        Query::ResolveTransferDestination { query } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .resolve_transfer_destination(query)
            .map(QueryResult::TransferDestination),
        Query::FolderContext { pane } => Ok(QueryResult::FolderContext(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .capture_folder_context(pane),
        )),
        Query::PlaceAvailability { group_id } => Ok(QueryResult::PlaceAvailability(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .place_availability(group_id.as_deref()),
        )),
        Query::FileTool {
            request_id,
            offset,
            len,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .file_tool_window(request_id, offset, len)
            .map(QueryResult::FileTool),
        Query::ExportFiles {
            source_id,
            pane,
            tab,
            generation,
            fallback_index,
            require_native,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::FileExport(workspace.export_files(
                source_id,
                pane,
                tab,
                generation,
                fallback_index,
                require_native,
            )?))
        }
        Query::PropertiesRoute {
            source,
            probe_support,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::PropertiesRoute(
                workspace.properties_route(source, probe_support)?,
            ))
        }
        Query::FolderPropertiesRoute {
            folder,
            probe_support,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::PropertiesRoute(
                workspace.folder_properties_route(&folder, probe_support)?,
            ))
        }
        Query::ShellMenuRoute {
            source,
            probe_support,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::ShellMenuRoute(
                workspace.shell_menu_route(source, probe_support)?,
            ))
        }
        Query::FolderShellMenuRoute {
            folder,
            probe_support,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::ShellMenuRoute(
                workspace.folder_shell_menu_route(&folder, probe_support)?,
            ))
        }
        Query::Thumbnail { key } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::Thumbnail(workspace.thumbnail(&key)))
        }
        Query::ListWindow { tab, offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            // `query_list_window` reconciles a watch `Rescan` and applies a
            // settled cursor landing (navigation's parent/enter placement, or
            // a session-restore rebind) before answering: this is the query
            // the panels poll, so it is the earliest moment either can become
            // visible — deferring to the next command would show no cursor
            // until the user touched a key. It is also where a tab's
            // find-results overlay is served (and a stale one cleared). An
            // unknown `tab` is [`CoreError::UnknownTab`].
            Ok(QueryResult::Window(
                workspace.query_list_window(tab, offset, len)?,
            ))
        }
        Query::PaneChrome { tab } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::PaneChrome(workspace.pane_chrome(tab)?))
        }
        Query::SelectionSummary { tab } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::SelectionSummary(
                workspace.selection_summary(tab)?,
            ))
        }
        Query::Workspace => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            workspace.reconcile_completed_operations();
            // A finished off-lock mount lands here too: the location becomes
            // known and the tab that asked for it navigates, if it still can.
            workspace.take_open_completions();
            Ok(QueryResult::Workspace(workspace_snapshot(workspace)))
        }
        Query::Jobs => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            workspace.reconcile_pending_create_edits();
            let engine = engine(workspace)?;
            Ok(QueryResult::Jobs(
                engine
                    .jobs()
                    .iter()
                    .map(|summary| to_api_job_info(summary, engine))
                    .collect(),
            ))
        }
        Query::Undo => {
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            Ok(QueryResult::Undo(crate::undo_wire::undo_info(engine)))
        }
        Query::Job { job } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            workspace.reconcile_pending_create_edits();
            let engine = engine(workspace)?;
            // `None` is a successful answer, not an error: the result variant
            // is an `Option` precisely so a frontend polling a job it has just
            // cancelled — or one from a queue a restart did not recover — can
            // learn that it is gone without treating the reply as a failure.
            Ok(QueryResult::Job(
                engine
                    .job(job)
                    .as_ref()
                    .map(|summary| to_api_job_info(summary, engine)),
            ))
        }
        Query::ElevationAudit { job, offset, len } => {
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            Ok(QueryResult::ElevationAudit(crate::elevation::audit(
                engine, job, offset, len,
            )?))
        }
        Query::JobErrors { job, offset, len } => {
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            // An unknown job is refused here rather than answered with an
            // empty window: `JobErrorWindow` has no way to say "no such job",
            // and an empty window is what a job that failed nothing answers.
            let window = engine
                .failures(job, offset, len)
                .ok_or_else(|| CoreError::Ops(format!("no such job: {job}")))?;
            Ok(QueryResult::JobErrors(to_api_job_error_window(
                &window, engine, job, offset,
            )))
        }
        // Task 3.1: bound rejected before the engine is ever asked — a
        // request over `MAX_ROW_WINDOW_LEN` answers
        // `ApiErrorKind::WindowLenExceeded` regardless of whether `view`
        // even has that many rows, matching `Query::FileOutcomeWindow`'s
        // identical check just below (frontend-api spec: "reject oversize
        // requests with typed errors ... without materializing the full
        // job"). `len: 0` reaches the engine unchanged and answers counts
        // and generation with no rows, straight from `Engine::queue_window`.
        Query::QueueWindow {
            view,
            offset,
            len,
            filter,
        } => {
            if len > MAX_ROW_WINDOW_LEN {
                return Err(CoreError::WindowLenExceeded {
                    requested: len,
                    max: MAX_ROW_WINDOW_LEN,
                });
            }
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            let window = engine.queue_window(to_ops_queue_view(view), offset, len, filter.as_ref());
            Ok(QueryResult::QueueWindow(to_api_queue_window(
                &window, engine,
            )))
        }
        Query::QueueSummary => {
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            Ok(QueryResult::QueueSummary(to_api_queue_summary(
                &engine.queue_summary(),
            )))
        }
        // Task 3.1: an unknown job is refused rather than answered as an
        // absent value — see `quickthorn_api::Observation`'s doc comment for why
        // this differs from `Query::Job`'s `Option` answer.
        Query::TransferDetail { job } => {
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            let observation = engine.observation(job).ok_or(CoreError::UnknownJob(job))?;
            Ok(QueryResult::TransferDetail(to_api_observation(
                &observation,
                engine.archive_test_summary(job),
            )))
        }
        Query::FileOutcomeWindow { job, offset, len } => {
            if len > MAX_ROW_WINDOW_LEN {
                return Err(CoreError::WindowLenExceeded {
                    requested: len,
                    max: MAX_ROW_WINDOW_LEN,
                });
            }
            let engine = engine(workspace.ok_or(CoreError::NoWorkspace)?)?;
            let window = engine
                .file_outcomes(job, offset, len)
                .ok_or(CoreError::UnknownJob(job))?;
            Ok(QueryResult::FileOutcomeWindow(to_api_file_outcome_window(
                &window,
            )))
        }
        // The inline rename editor's read-only identity evidence: a value,
        // never an error, for an unresolved row — see
        // `Workspace::rename_target_identity`. A superseded generation or a
        // foreign source is refused by the comparison itself rather than by a
        // typed error, because "this is not the object you captured" is a
        // normal answer on the refresh path.
        Query::RenameTargetValidate {
            tab,
            index,
            generation,
            source_id,
            entry_token,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::RenameTarget(
                workspace.rename_target_identity(
                    tab,
                    index,
                    generation,
                    source_id,
                    &entry_token,
                )?,
            ))
        }
        Query::FolderPickerBindings => Ok(QueryResult::FolderPickerBindings(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .folder_picker_bindings()
                .clone(),
        )),
        Query::Commands { query } => {
            let favorites = match &workspace {
                None => Err(crate::FavoriteError::Io {
                    path: "<hotlist cache>".into(),
                    reason: "no favorite cache supplied".into(),
                }),
                Some(workspace) => workspace.favorite_binding_cache(),
            };
            let mut commands = commands_snapshot(
                registry,
                keymap,
                favorites.as_ref().copied(),
                query.as_deref(),
            );
            if let Some(workspace) = workspace {
                let reason = workspace.suggestion_command_unavailable_reason();
                for command in &mut commands {
                    if command.id == "hotlist.relocate" {
                        command.unavailable_reason = workspace
                            .favorite_relocation_unavailable_reason()
                            .map(str::to_owned);
                    }
                    if matches!(
                        command.id.as_str(),
                        "hotlist.import.preview"
                            | "hotlist.import.apply"
                            | "hotlist.import.cancel"
                            | "hotlist.export"
                    ) {
                        command.unavailable_reason = workspace
                            .favorites_interchange_unavailable_reason(&command.id)
                            .map(str::to_owned);
                    }
                    if command.id == "hotlist.create_missing_folder" {
                        command.unavailable_reason = workspace
                            .missing_folder_creation_unavailable_reason()
                            .map(str::to_owned);
                    }
                    if command.id == "folders.forget_suggestion"
                        || command.id == "folders.clear_suggestions"
                    {
                        command.unavailable_reason = reason.map(str::to_owned);
                    }
                    if command.id == "hotlist.project_reload"
                        || command.id == "hotlist.project_show_file"
                        || command.id == "hotlist.project_add_favorite"
                    {
                        command.unavailable_reason = workspace
                            .project_command_unavailable_reason(&command.id)
                            .map(str::to_owned);
                    }
                }
            }
            Ok(QueryResult::Commands(commands))
        }
        Query::FavoritesImportPreview {
            preview,
            offset,
            len,
            status,
        } => Ok(QueryResult::FavoritesImportPreview(Box::new(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .favorites_import_preview_window(&preview, offset, Some(len), status)?,
        ))),
        Query::FavoritesImportConnectionMatches {
            preview,
            candidate,
            offset,
            len,
        } => Ok(QueryResult::FavoritesImportConnectionMatches(Box::new(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .favorites_import_connection_matches(&preview, &candidate, offset, Some(len))?,
        ))),
        Query::Hotlist {
            offset,
            len,
            expected_revision,
            filter,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let mut window = workspace.hotlist_window_filtered(
                offset,
                len,
                expected_revision.as_deref(),
                filter.as_deref(),
            )?;
            observe_favorite_bindings(&mut window, keymap);
            Ok(QueryResult::Hotlist(window))
        }
        Query::Favorite { id } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let mut window = workspace.favorite_window(&id)?;
            observe_favorite_bindings(&mut window, keymap);
            Ok(QueryResult::Hotlist(window))
        }
        Query::Locations => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            workspace.take_open_completions();
            Ok(QueryResult::Locations(locations_snapshot(workspace)))
        }
        Query::LinkOptions => {
            let ws = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::LinkOptions(crate::links::link_options(
                ws.vfs_provider().as_ref(),
                &ws.chosen_paths()?,
                &ws.other_pane_path()?,
            )?))
        }
        Query::LocationCapabilities { path } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let target = match path {
                Some(raw) => VPath::parse(raw.as_str())?,
                None => workspace.active_tab_path()?,
            };
            let caps = workspace.vfs_provider().capabilities_at(&target)?;
            Ok(QueryResult::LocationCapabilities(
                quickthorn_api::LocationCapabilities {
                    set_mtime: caps.set_mtime,
                    set_windows_attrs: caps.set_windows_attrs,
                    create_symlink: caps.create_symlink,
                    create_hardlink: caps.create_hardlink,
                    create_junction: caps.create_junction,
                    set_posix_mode: caps.set_posix_mode,
                },
            ))
        }
        Query::NetworkShares => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            // Apply whatever the off-lock browse workers have already
            // reported, so a read never shows a finished request as pending.
            workspace.take_share_browse_completions();
            workspace.take_open_completions();
            Ok(QueryResult::NetworkShares(workspace.network_shares()?))
        }
        Query::OpenOutcomes => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::OpenOutcomes(workspace.take_open_attempts()))
        }
        Query::DiscoveredLocations => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::DiscoveredLocations(
                discovered_locations_snapshot(workspace),
            ))
        }
        // Reads already-cached facts only: no probe, no drive refresh, no SMB
        // browse — so opening a switcher can never cost network or capacity
        // I/O. The bound is checked inside `Workspace::network_catalogue`,
        // before any source is materialised.
        Query::NetworkCatalogue { view, query } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::NetworkCatalogue(
                workspace.network_catalogue(view, &query)?,
            ))
        }
        // The authoritative discovery snapshot, and the runtime drain for
        // `locations.refresh_discovery`: naming a subscriber collects that
        // view's finished round exactly once, exactly as this function's
        // `Query::NetworkShares` arm drains finished share browses before
        // answering. Events stay invalidation-shaped; this read recovers the
        // current facts for a client that missed one.
        Query::DiscoveryStatus { subscriber } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let completion = subscriber
                .and_then(|id| workspace.take_discovery_completion(crate::SubscriberId(id)));
            Ok(QueryResult::DiscoveryStatus(discovery_status_snapshot(
                workspace, completion,
            )))
        }
        Query::SmbMountAssistance(request) => {
            let plan =
                quickthorn_platform::smb_mount::plan_smb_mount(&request.host, &request.share)
                    .map_err(|err| CoreError::InvalidArguments {
                        id: "Query::SmbMountAssistance".to_owned(),
                        message: err.to_string(),
                    })?;
            Ok(QueryResult::SmbMountAssistance(SmbMountAssistance {
                os: plan.os,
                url: plan.url,
                command: plan.command,
            }))
        }
        Query::TabHistory => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::TabHistory(tab_history_snapshot(workspace)))
        }
        Query::ResolveChord { sequence } => {
            Ok(QueryResult::ChordResolution(resolve_chord_sequence(
                keymap,
                &sequence,
                workspace.is_some_and(|ws| ws.focused_folder_tree().is_some()),
            )?))
        }
        Query::GitSettings => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(workspace.git_settings())
        }
        Query::ManagedReportWindow {
            group,
            view,
            offset,
            limit,
            refresh,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_report_window(group, view.as_ref(), offset, limit, refresh)
            .map(QueryResult::ManagedReportWindow),
        Query::ManagedPlanWindow { offset, limit } => Ok(QueryResult::ManagedPlanWindow(
            workspace
                .ok_or(CoreError::NoWorkspace)?
                .managed_plan_window(offset, limit),
        )),
        Query::ManagedMutation => Ok(QueryResult::ManagedMutation(
            workspace.ok_or(CoreError::NoWorkspace)?.managed_mutation(),
        )),
        Query::ManagedQuarantineWindow {
            offset,
            limit,
            refresh,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_quarantine_window(offset, limit, refresh)
            .map(QueryResult::ManagedQuarantineWindow),
        Query::ManagedSettings => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_settings()
            .map(QueryResult::ManagedSettings),
        Query::ManagedLastReport => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_last_report()
            .map(QueryResult::ManagedLastReport),
        Query::ManagedSettingsPreview {
            draft,
            offset,
            limit,
            refresh,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .preview_managed_location(draft, offset, limit, refresh)
            .map(QueryResult::ManagedReportWindow),
        Query::ManagedRetentionPreview {
            edit,
            offset,
            limit,
            refresh,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .preview_managed_retention(edit, offset, limit, refresh)
            .map(QueryResult::ManagedReportWindow),
        Query::DeveloperStorage { ref request }
            if !request.dry_run
                && !matches!(
                    request.action,
                    quickthorn_api::StorageAction::Status | quickthorn_api::StorageAction::Scan
                ) =>
        {
            Err(CoreError::Managed {
                reason: "Run storage changes on a worker outside the workspace lock.".into(),
                setting: None,
                fix: None,
            })
        }
        Query::DeveloperStorage { request } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_store_handle()?
            .protect(&request)
            .map(QueryResult::DeveloperStorage)
            .map_err(|reason| CoreError::Managed {
                reason,
                setting: None,
                fix: None,
            }),
        Query::ManagedScan { request } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_scan(&request)
            .map(QueryResult::ManagedScan),
        Query::ManagedIntake { items, dry_run } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_intake(items, dry_run)
            .map(QueryResult::ManagedIntake),
        Query::ManagedWiring { request } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_wiring(&request)
            .map(QueryResult::ManagedWiring),
        Query::ManagedShellHook {
            shell,
            action,
            profile,
            dry_run,
        } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .managed_shell_hook(shell, action, profile.as_deref(), dry_run)
            .map(QueryResult::ManagedShellHook),
        Query::GitChanges { offset, limit } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitChanges(
                workspace.git_changes_page(offset, limit),
            ))
        }
        Query::QuickViewGitDiff { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::QuickViewGitDiff(
                workspace.quick_view_git_diff(offset, len),
            ))
        }
        Query::GitFileHistory { offset, limit } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitFileHistory(
                workspace.git_file_history_page(offset, limit),
            ))
        }
        Query::GitBlame => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitBlame(workspace.git_blame_answer()))
        }
        Query::GitRevisions => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitRevisions(workspace.query_git_revisions()))
        }
        Query::GitStagePrompt => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitStagePrompt(
                workspace
                    .pending_git_stage_prompt()
                    .map(to_api_git_stage_prompt),
            ))
        }
        Query::GitWorktrees => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::GitWorktrees(to_api_git_worktrees(
                workspace.list_git_worktrees(),
            )))
        }
        Query::SvnSettings => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let (installed, enabled) = workspace.svn_settings();
            Ok(QueryResult::SvnSettings { installed, enabled })
        }
        Query::VcsQuickActionsSettings => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::VcsQuickActionsSettings(
                workspace.vcs_quick_actions_settings(),
            ))
        }
        Query::UserCommands => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::UserCommands(
                workspace.user_commands_snapshot(),
            ))
        }
        Query::SvnChanges { offset, limit } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::SvnChanges(
                workspace.svn_changes_page(offset, limit),
            ))
        }
        Query::Settings => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let settings = settings_store(workspace)?.load().map_err(CoreError::from)?;
            Ok(QueryResult::Settings(settings.snapshot()))
        }
        Query::AccentColors { background, accent } => Ok(QueryResult::AccentColors(
            crate::accent::resolve_accent_colors(&accent, background).map_err(CoreError::from)?,
        )),
        Query::EditorDiagnostics { command } => {
            let tools = workspace
                .and_then(|ws| ws.settings_store())
                .and_then(|store| store.load().ok())
                .map(|settings| settings.tools)
                .unwrap_or_default();
            let target = command.as_deref().unwrap_or(tools.editor.as_str());
            let validation = to_api_editor_validation(
                quickthorn_platform::editor::validate_editor_command(target),
            );
            let rule_validations = tools
                .editor_rules
                .iter()
                .map(|rule| {
                    to_api_editor_validation(quickthorn_platform::editor::validate_editor_command(
                        &rule.editor,
                    ))
                })
                .collect();
            let detected = quickthorn_platform::editor::detect_installed_editors()
                .into_iter()
                .map(|item| quickthorn_api::DetectedEditorSnapshot {
                    id: item.id,
                    name: item.name,
                    command: item.command,
                    program: item.program,
                    args: item.args,
                })
                .collect();
            Ok(QueryResult::EditorDiagnostics(
                quickthorn_api::EditorDiagnosticsSnapshot {
                    detected,
                    validation,
                    rule_validations,
                },
            ))
        }
        Query::Session => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            // Refuse without a store even though the answer is in-memory —
            // frontend-api spec: both Session query and flush fail when no
            // session store is configured.
            let _ = session_store(workspace)?;
            // Apply settled basename rebinds before snapshotting so wire
            // consumers see rebound cursor/selection without a side channel.
            Ok(QueryResult::Session(to_api_session_snapshot(
                &workspace.session_snapshot(),
            )))
        }
        Query::CursorPath => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::CursorPath(cursor_path_snapshot(workspace)))
        }
        Query::SyncWindow { offset, len, show } => workspace
            .ok_or(CoreError::NoWorkspace)?
            .sync_window(offset, len, show)
            .map(QueryResult::SyncWindow),
        Query::DiffWindow { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::DiffWindow(
                workspace.file_diff_window(offset, len)?,
            ))
        }
        Query::View { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::View(view_query_result(
                workspace,
                ViewQueryTarget::Viewer,
                offset,
                len,
            )?))
        }
        Query::QuickView { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            if !workspace.quick_view_enabled() {
                return Err(CoreError::QuickViewDisabled);
            }
            // A restored session may be enabled with no armed preview: the
            // restore-time re-arm runs before listings stream, so the
            // pending cursor rebind had nothing to bind against (review F2 —
            // dead on any real-sized directory). Heal here, at the consumer:
            // once the listing has landed, the rebind succeeds and the
            // session arms; until then the query still answers
            // NoViewerSession and the caller retries.
            if workspace.quick_view_session().is_none() {
                workspace.apply_pending_session_rebinds();
            }
            if let Some(error) = workspace.quick_view_refusal() {
                return Err(error.clone());
            }
            Ok(QueryResult::View(view_query_result(
                workspace,
                ViewQueryTarget::QuickView,
                offset,
                len,
            )?))
        }
        Query::QuickViewFolder => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            if workspace.quick_view_enabled() && workspace.quick_view_session().is_none() {
                // Same restore heal as `Query::QuickView`.
                workspace.apply_pending_session_rebinds();
            }
            Ok(QueryResult::QuickViewFolder(
                workspace.quick_view_folder_summary()?,
            ))
        }
        Query::ViewerDocumentPreview { target, kind } => {
            viewer_document_preview(workspace, target, kind)
        }
        Query::ViewerTableWindow {
            target,
            row_offset,
            row_len,
            column_offset,
            column_len,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let viewer = workspace.document_viewer_mut(target)?;
            Ok(QueryResult::ViewerTableWindow(viewer.query_table_window(
                row_offset,
                row_len,
                column_offset,
                column_len,
            )?))
        }
        Query::Find { offset, len } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let session = workspace.find_session().ok_or(CoreError::NoFindSession)?;
            let window = workspace
                .query_find_window(offset, len)
                .ok_or(CoreError::NoFindSession)?;
            Ok(QueryResult::Find(quickthorn_api::FindResult {
                window,
                find_cursor: workspace.find_cursor() as u64,
                scanned: session.scanned(),
                current_dir: session.current_dir(),
                outcome: session.outcome(),
                query: session.submitted_snapshot(),
                coverage: session.coverage(),
            }))
        }
        Query::FindStatus { session: expected } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let session = workspace.find_session().ok_or(CoreError::NoFindSession)?;
            if let Some(expected) = expected {
                let actual = session.source_id();
                if expected != actual {
                    return Err(CoreError::StaleFindSession { expected, actual });
                }
            }
            Ok(QueryResult::FindStatus(session.status()))
        }
        Query::FindSkipped {
            session: expected,
            offset,
            len,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let session = workspace.find_session().ok_or(CoreError::NoFindSession)?;
            if let Some(expected) = expected {
                let actual = session.source_id();
                if expected != actual {
                    return Err(CoreError::StaleFindSession { expected, actual });
                }
            }
            Ok(QueryResult::FindSkipped(session.skipped_page(offset, len)))
        }
        // workspace-find-redesign 7.4: the refined result view — the whole
        // collected set filtered and sorted in core, no provider access.
        Query::FindResults {
            session,
            view,
            offset,
            len,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::FindResults(
                workspace.find_results_page(session, view, offset, len)?,
            ))
        }
        // workspace-find-redesign 7.6: one hit's bounded text context — a
        // lazy read of that hit's file, never a walk.
        Query::FindPreview { session, hit } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::FindPreview(
                workspace.find_preview(session, hit)?,
            ))
        }
        // The versioned table `find.start` `extension_groups` names — no
        // workspace needed.
        Query::FindExtensionGroups => Ok(QueryResult::FindExtensionGroups(
            crate::find::extension_group_table()?.clone(),
        )),
        Query::ArchiveIndexStatus { archive } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::ArchiveIndexStatus(
                workspace.archive_index_status(archive)?,
            ))
        }
        Query::FindIndexStatus { roots, refresh } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::FindIndexStatus(
                workspace.find_index_status(roots, refresh)?,
            ))
        }
        // Saved searches read the attached store only — never the find
        // session (workspace-find-redesign 7.1).
        Query::SavedSearches => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::SavedSearches(workspace.saved_searches()?))
        }
        Query::SavedSearch { name } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::SavedSearch(
                workspace.load_saved_search(&name)?,
            ))
        }
        // The recent-searches history (7.2): reads only, like saved
        // searches — never the find session.
        Query::RecentSearches => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::RecentSearches(workspace.recent_searches()?))
        }
        Query::RecentSearch { index } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::RecentSearch(
                workspace.load_recent_search(index)?,
            ))
        }
        Query::MultiRenamePreview => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            workspace.poll_multi_rename();
            Ok(QueryResult::MultiRenamePreview(
                multi_rename_preview_result(workspace),
            ))
        }
        Query::MultiRenamePresets => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::MultiRenamePresets(
                workspace.multi_rename_presets()?,
            ))
        }
        Query::Connections => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::Connections(connections_snapshot(workspace)?))
        }
        // The read that makes `connections.create`'s store-assigned id
        // observable: `None` is a successful "no such record", because a
        // frontend polling a record it just forgot must not read the absence
        // as a transport failure (the same shape `Query::Job` documents).
        Query::ConnectionRecord { id } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            let record = connections_snapshot(workspace)?
                .into_iter()
                .find(|info| info.id == id);
            Ok(QueryResult::ConnectionRecord(record))
        }
        Query::ConnectionAttempts { query } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            // Apply whatever the off-lock attempt workers have already
            // reported, so a read never shows a finished attempt as pending —
            // the same reason `Query::NetworkShares` drains before answering.
            //
            // Publish only when this read actually applied a completion. The
            // event is invalidation-only and its documented recovery *is* a
            // read, so publishing on every read would make the loop
            // read → event → read spin forever with nothing changed (the
            // share-browse and discovery paths publish from the mutation that
            // applied, never from the read).
            if workspace.take_attempt_completions() > 0 {
                workspace.publish_attempts_changed();
            }
            Ok(QueryResult::ConnectionAttempts(connection_attempts_page(
                workspace, &query,
            )?))
        }
        Query::ConnectionAttempt {
            attempt,
            generation,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            if workspace.take_attempt_completions() > 0 {
                workspace.publish_attempts_changed();
            }
            Ok(QueryResult::ConnectionAttempt(connection_attempt_snapshot(
                workspace, attempt, generation,
            )))
        }
        Query::ConnectionAttemptSubscribe { attempt } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            // A subscriber that joins the shared transport still owns its own
            // intent/consent in core's registry; this wire form is the
            // anonymous one (`Workspace::connection_attempts().subscribe`).
            let subscribers = workspace
                .connection_attempts()
                .subscribe(attempt)
                .map_err(attempt_query_error)?;
            Ok(QueryResult::ConnectionAttemptSubscribers {
                subscribers: subscribers as u64,
            })
        }
        Query::RecoverySnapshot { window } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::RecoverySnapshot(recovery_snapshot(
                workspace, &window,
            )?))
        }
        Query::RestoreSnapshot => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::RestoreSnapshot(restore_snapshot(workspace)))
        }
        Query::TrashWindow {
            pane,
            tab,
            offset,
            len,
            sort,
            filter,
        } => {
            let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
            Ok(QueryResult::TrashWindow(workspace.query_trash_window(
                pane,
                tab,
                offset,
                Some(len),
                sort,
                filter.as_deref(),
            )?))
        }
    }
}

/// Which viewer session a [`Query::View`] / [`Query::QuickView`] addresses.
#[derive(Clone, Copy)]
enum ViewQueryTarget {
    Viewer,
    QuickView,
}

fn viewer_document_preview(
    workspace: Option<&mut Workspace>,
    target: quickthorn_api::ViewTarget,
    kind: quickthorn_api::ViewerDocumentKind,
) -> Result<QueryResult> {
    use quickthorn_api::{ViewerDocumentKind, ViewerDocumentPreview};
    let workspace = workspace.ok_or(CoreError::NoWorkspace)?;
    let viewer = workspace.document_viewer_mut(target)?;
    let preview = match kind {
        ViewerDocumentKind::Markdown => {
            ViewerDocumentPreview::Markdown(viewer.query_markdown_preview()?)
        }
        ViewerDocumentKind::Pdf => ViewerDocumentPreview::Pdf(viewer.query_pdf_preview()),
        ViewerDocumentKind::KeyValue => {
            ViewerDocumentPreview::KeyValue(viewer.query_key_value_preview()?)
        }
        ViewerDocumentKind::FormattedText => {
            ViewerDocumentPreview::FormattedText(viewer.query_formatted_text_preview()?)
        }
    };
    Ok(QueryResult::ViewerDocumentPreview(preview))
}

/// Build [`quickthorn_api::ViewResult`] from the workspace viewer or quick-view
/// session: metadata from the session, payload from the mode-appropriate
/// bounded window accessor. No session → [`CoreError::NoViewerSession`]
/// (including quick-view enabled on a directory cursor with no preview).
fn view_query_result(
    workspace: &mut Workspace,
    target: ViewQueryTarget,
    offset: u64,
    len: u32,
) -> Result<quickthorn_api::ViewResult> {
    let (path, mode, encoding, file_size, document_kind, rich_preview) = {
        let session = match target {
            ViewQueryTarget::Viewer => workspace.viewer_session(),
            ViewQueryTarget::QuickView => workspace.quick_view_session(),
        }
        .ok_or(CoreError::NoViewerSession)?;
        (
            VPathRepr::from(session.path().display()),
            to_api_resolved_viewer_mode(session.mode()),
            session.encoding().map(to_api_detected_encoding),
            session.file_size(),
            session.document_kind().map(str::to_owned),
            session.rich_preview(),
        )
    };

    let (payload, search, navigation) = match mode {
        quickthorn_api::ResolvedViewerMode::Text => {
            let snapshot = match target {
                ViewQueryTarget::Viewer => workspace.query_view_text_snapshot(offset, len)?,
                ViewQueryTarget::QuickView => {
                    workspace.query_quick_view_text_snapshot(offset, len)?
                }
            };
            (
                quickthorn_api::ViewPayload::Text(to_api_view_text_window(snapshot.window)),
                snapshot.search,
                snapshot.navigation,
            )
        }
        quickthorn_api::ResolvedViewerMode::Hex => {
            let window = match target {
                ViewQueryTarget::Viewer => workspace.query_view_hex_window(offset, len)?,
                ViewQueryTarget::QuickView => workspace.query_quick_view_hex_window(offset, len)?,
            };
            let (search, navigation) = view_state_snapshot(workspace, target)?;
            (
                quickthorn_api::ViewPayload::Hex(to_api_view_hex_window(window)),
                search,
                navigation,
            )
        }
        quickthorn_api::ResolvedViewerMode::Image => {
            let info = match target {
                ViewQueryTarget::Viewer => workspace.query_view_image_info()?,
                ViewQueryTarget::QuickView => workspace.query_quick_view_image_info()?,
            }
            .ok_or_else(|| CoreError::Ops("viewer image mode has no image metadata".into()))?;
            let (search, navigation) = view_state_snapshot(workspace, target)?;
            (
                quickthorn_api::ViewPayload::Image(to_api_view_image_info(info)),
                search,
                navigation,
            )
        }
    };

    #[cfg(test)]
    run_view_query_race_hook(workspace);

    Ok(quickthorn_api::ViewResult {
        path,
        mode,
        encoding,
        file_size,
        search: search.map(to_api_view_search_state),
        navigation: navigation.map(to_api_view_navigation_state),
        payload,
        document_kind,
        rich_preview,
    })
}

fn view_state_snapshot(
    workspace: &Workspace,
    target: ViewQueryTarget,
) -> Result<(
    Option<crate::viewer::SearchState>,
    Option<crate::viewer::NavigationState>,
)> {
    let session = match target {
        ViewQueryTarget::Viewer => workspace.viewer_session(),
        ViewQueryTarget::QuickView => workspace.quick_view_session(),
    }
    .ok_or(CoreError::NoViewerSession)?;
    Ok(session.state_snapshot())
}

#[cfg(test)]
type ViewQueryRaceHook = Box<dyn FnOnce(&mut Workspace)>;

#[cfg(test)]
thread_local! {
    static VIEW_QUERY_RACE_HOOK: std::cell::RefCell<Option<ViewQueryRaceHook>> =
        std::cell::RefCell::new(None);
}

#[cfg(test)]
fn set_view_query_race_hook(hook: impl FnOnce(&mut Workspace) + 'static) {
    VIEW_QUERY_RACE_HOOK.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(hook));
    });
}

#[cfg(test)]
fn run_view_query_race_hook(workspace: &mut Workspace) {
    let hook = VIEW_QUERY_RACE_HOOK.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook(workspace);
    }
}

fn to_api_view_search_state(state: crate::viewer::SearchState) -> quickthorn_api::ViewSearchState {
    quickthorn_api::ViewSearchState {
        generation: state.generation,
        criteria: quickthorn_api::ViewSearchCriteria {
            needle: state.criteria.needle,
            match_case: state.criteria.match_case,
            regex: state.criteria.regex,
        },
        direction: match state.direction {
            crate::viewer::SearchDirection::Forward => quickthorn_api::ViewSearchDirection::Forward,
            crate::viewer::SearchDirection::Backward => {
                quickthorn_api::ViewSearchDirection::Backward
            }
        },
        phase: match state.phase {
            crate::viewer::SearchPhase::Searching => quickthorn_api::ViewSearchPhase::Searching,
            crate::viewer::SearchPhase::Found => quickthorn_api::ViewSearchPhase::Found,
            crate::viewer::SearchPhase::NotFound => quickthorn_api::ViewSearchPhase::NotFound,
            crate::viewer::SearchPhase::Failed => quickthorn_api::ViewSearchPhase::Failed,
        },
        bytes_scanned: state.bytes_scanned,
        total_bytes: state.total_bytes,
        wrapped: state.wrapped,
        active_match: state
            .active_match
            .map(|found| quickthorn_api::ViewSearchMatch {
                byte_start: found.byte_start,
                byte_end: found.byte_end,
                line: found.line,
                byte_column: found.byte_column,
            }),
        failure: state.failure.map(quickthorn_api::ApiError::from),
    }
}

fn to_api_view_navigation_state(
    state: crate::viewer::NavigationState,
) -> quickthorn_api::ViewNavigationState {
    quickthorn_api::ViewNavigationState {
        revision: state.revision,
        target_line: state.target_line,
    }
}

fn to_api_resolved_viewer_mode(
    mode: crate::viewer::ResolvedMode,
) -> quickthorn_api::ResolvedViewerMode {
    match mode {
        crate::viewer::ResolvedMode::Text => quickthorn_api::ResolvedViewerMode::Text,
        crate::viewer::ResolvedMode::Hex => quickthorn_api::ResolvedViewerMode::Hex,
        crate::viewer::ResolvedMode::Image => quickthorn_api::ResolvedViewerMode::Image,
    }
}

fn to_api_detected_encoding(
    encoding: crate::viewer::DetectedEncoding,
) -> quickthorn_api::DetectedEncoding {
    match encoding {
        crate::viewer::DetectedEncoding::Utf8 => quickthorn_api::DetectedEncoding::Utf8,
        crate::viewer::DetectedEncoding::Utf8Lossy => quickthorn_api::DetectedEncoding::Utf8Lossy,
    }
}

fn to_api_view_text_window(window: crate::viewer::TextWindow) -> quickthorn_api::ViewTextWindow {
    quickthorn_api::ViewTextWindow {
        lines: window
            .lines
            .into_iter()
            .map(|line| quickthorn_api::ViewTextLine {
                line_index: line.line_index,
                byte_offset: line.byte_offset,
                text: line.text,
            })
            .collect(),
        spans: window
            .spans
            .into_iter()
            .map(|span| quickthorn_api::ViewSyntaxSpan {
                start: span.start,
                end: span.end,
                kind: to_api_view_syntax_kind(span.kind),
            })
            .collect(),
        match_spans: window
            .match_spans
            .into_iter()
            .map(|span| quickthorn_api::ViewMatchSpan {
                line_index: span.line_index,
                byte_start: span.byte_start,
                byte_end: span.byte_end,
                active: span.active,
            })
            .collect(),
        exhausted: window.exhausted,
        indexed_lines: window.indexed_lines,
    }
}

fn to_api_view_syntax_kind(kind: crate::viewer::SyntaxKind) -> quickthorn_api::ViewSyntaxKind {
    match kind {
        crate::viewer::SyntaxKind::Keyword => quickthorn_api::ViewSyntaxKind::Keyword,
        crate::viewer::SyntaxKind::Comment => quickthorn_api::ViewSyntaxKind::Comment,
        crate::viewer::SyntaxKind::String => quickthorn_api::ViewSyntaxKind::String,
        crate::viewer::SyntaxKind::Number => quickthorn_api::ViewSyntaxKind::Number,
        crate::viewer::SyntaxKind::Key => quickthorn_api::ViewSyntaxKind::Key,
        crate::viewer::SyntaxKind::Type => quickthorn_api::ViewSyntaxKind::Type,
        crate::viewer::SyntaxKind::Operator => quickthorn_api::ViewSyntaxKind::Operator,
    }
}

fn to_api_view_hex_window(window: crate::viewer::HexWindow) -> quickthorn_api::ViewHexWindow {
    quickthorn_api::ViewHexWindow {
        rows: window
            .rows
            .into_iter()
            .map(|row| quickthorn_api::ViewHexRow {
                offset: row.offset,
                hex: row.hex,
                ascii: row.ascii,
            })
            .collect(),
    }
}

fn to_api_view_image_info(info: crate::viewer::ImageInfo) -> quickthorn_api::ViewImageInfo {
    quickthorn_api::ViewImageInfo {
        format: to_api_view_image_format(info.format),
        width: info.width,
        height: info.height,
        preview: info.preview,
    }
}

fn to_api_view_image_format(format: crate::viewer::ImageFormat) -> quickthorn_api::ViewImageFormat {
    match format {
        crate::viewer::ImageFormat::Png => quickthorn_api::ViewImageFormat::Png,
        crate::viewer::ImageFormat::Jpeg => quickthorn_api::ViewImageFormat::Jpeg,
        crate::viewer::ImageFormat::Gif => quickthorn_api::ViewImageFormat::Gif,
        crate::viewer::ImageFormat::Webp => quickthorn_api::ViewImageFormat::Webp,
    }
}

/// Build [`quickthorn_api::MultiRenamePreviewResult`] from the workspace's last
/// preview rows and global undo / apply-job ownership.
fn multi_rename_preview_result(workspace: &Workspace) -> quickthorn_api::MultiRenamePreviewResult {
    let rows = workspace
        .multi_rename_preview()
        .unwrap_or(&[])
        .iter()
        .map(|row| quickthorn_api::MultiRenamePreviewRow {
            source: row.source.clone(),
            destination: row.destination.clone(),
            status: to_api_multi_rename_preview_status(row.status),
            note: row.note.clone(),
        })
        .collect();
    let (apply_job_id, undo_slot_armed, apply_job_completed) =
        workspace.multi_rename_undo_availability();
    quickthorn_api::MultiRenamePreviewResult {
        rows,
        apply_job_id,
        undo_slot_armed,
        apply_job_completed,
        metadata_pending: workspace.multi_rename_metadata_pending(),
        editor_ready: workspace.multi_rename_editor_ready(),
        editor_import_failed: workspace.multi_rename_editor_import_failed(),
        explicit_names: workspace.multi_rename_explicit_names(),
    }
}

fn to_api_multi_rename_preview_status(
    status: crate::PreviewStatus,
) -> quickthorn_api::MultiRenamePreviewStatus {
    match status {
        crate::PreviewStatus::Ok => quickthorn_api::MultiRenamePreviewStatus::Ok,
        crate::PreviewStatus::Unchanged => quickthorn_api::MultiRenamePreviewStatus::Unchanged,
        crate::PreviewStatus::Collision => quickthorn_api::MultiRenamePreviewStatus::Collision,
        crate::PreviewStatus::Invalid => quickthorn_api::MultiRenamePreviewStatus::Invalid,
    }
}

impl crate::Settings {
    /// Project these settings onto the frontend API representation.
    pub fn snapshot(&self) -> quickthorn_api::SettingsSnapshot {
        to_api_settings_snapshot(self)
    }
}

/// Map core's [`crate::Settings`] onto the wire's
/// [`quickthorn_api::SettingsSnapshot`] — the answer to `Query::Settings`.
///
/// `panel.sort_key`/`sort_direction` need no conversion: task 1.1's
/// `crate::PanelSettings` already stores `quickthorn_api::SortKey`/
/// `SortDirection` directly (see that struct's doc comment), the same wire
/// types the snapshot side carries.
fn to_api_settings_snapshot(settings: &crate::Settings) -> quickthorn_api::SettingsSnapshot {
    quickthorn_api::SettingsSnapshot {
        archive: settings.archive,
        performance: settings.performance,
        clipboard: settings.clipboard,
        updates: settings.updates,
        history: quickthorn_api::HistorySettingsSnapshot {
            keep_days: settings.history.keep_days,
            keep_jobs: settings.history.keep_jobs,
        },
        ops: quickthorn_api::OpsSettingsSnapshot {
            undo_max_steps: settings.ops.undo_max_steps,
            undo_backup_max_mb: settings.ops.undo_backup_max_mb,
        },
        transfer: Some(quickthorn_api::TransferSettingsSnapshot {
            verify: settings.transfer.verify,
            speed_limit: settings.transfer.speed_limit,
        }),
        favorites: quickthorn_api::FavoritesSettingsSnapshot {
            record_health: settings.favorites.record_health,
        },
        navigation: settings.navigation.snapshot(),
        ui: quickthorn_api::UiSettingsSnapshot {
            folder_tree: settings.ui.folder_tree,
            context_menu: settings.ui.context_menu,
            mouse_back_button: settings.ui.mouse_back_button,
            right_click_selects: settings.ui.right_click_selects,
            exact_sizes: settings.ui.exact_sizes,
            date_format: settings.ui.date_format.clone(),
            time_format: settings.ui.time_format,
            folder_brackets: settings.ui.folder_brackets,
            confirm_drop: settings.ui.confirm_drop,
            keep_marks: settings.ui.keep_marks,
            rename_selects_extension: settings.ui.rename_selects_extension,
            theme: to_api_theme(settings.ui.theme),
            first_run_seen: settings.ui.first_run_seen,
            pane_split_percent: settings.ui.pane_split_percent,
            fn_bar_hidden: settings.ui.fn_bar_hidden,
            command_dock: settings.ui.command_dock,
            density: to_api_density(settings.ui.density),
            icon_size: to_api_icon_size(settings.ui.icon_size),
            cursor_style: to_api_cursor_style(settings.ui.cursor_style),
            selection_style: to_api_selection_style(settings.ui.selection_style),
            selection_opacity: settings.ui.selection_opacity,
            row_hover: settings.ui.row_hover,
            row_hover_color: settings.ui.row_hover_color,
            background: settings.ui.background,
            accent: settings.ui.accent.clone(),
            system_dark_theme: settings.ui.system_dark_theme,
            // A stored accent has been validated, so this resolves.
            accent_colors: crate::accent::resolve_accent_colors(
                &settings.ui.accent,
                settings.ui.background,
            )
            .ok(),
            file_icon_set: settings.ui.file_icon_set,
            toolbar_icon_set: settings.ui.toolbar_icon_set,
            folder_color: settings.ui.folder_color.clone(),
            native_app_icons: settings.ui.native_app_icons,
            icon_pack: settings.ui.icon_pack.clone(),
            pinned_commands: settings.ui.pinned_commands.clone(),
            column_widths: settings.ui.column_widths,
            auto_view: settings.ui.auto_view,
            thumbnail_size: settings.ui.thumbnail_size,
            thumbnail_cache_max_mb: settings.ui.thumbnail_cache_max_mb,
            default_column_set: settings.ui.default_column_set,
        },
        keymap: quickthorn_api::KeymapSettingsSnapshot {
            preset: to_api_keymap_preset(settings.keymap.preset),
            quick_search: settings.keymap.quick_search,
        },
        tools: to_api_tools_settings_snapshot(&settings.tools),
        viewer: quickthorn_api::ViewerSettingsSnapshot {
            default_mode: to_api_viewer_default_mode(settings.viewer.default_mode),
            wrap_f3: settings.viewer.wrap_f3,
            wrap_quick_view: settings.viewer.wrap_quick_view,
            maximized_f3: settings.viewer.maximized_f3,
        },
        panel: quickthorn_api::PanelSettingsSnapshot {
            show_hidden: settings.panel.show_hidden,
            sort_key: settings.panel.sort_key,
            sort_direction: settings.panel.sort_direction,
        },
        safety: quickthorn_api::SafetySettingsSnapshot {
            confirm_permanent_delete: settings.safety.confirm_permanent_delete,
            confirm_trash: settings.safety.confirm_trash,
            offer_elevated_retry: settings.safety.offer_elevated_retry,
        },
        find: quickthorn_api::FindSettingsSnapshot {
            record_recent_searches: settings.find.record_recent_searches,
            use_system_index: match settings.find.use_system_index {
                crate::UseSystemIndex::Off => quickthorn_api::FindIndexSetting::Off,
                crate::UseSystemIndex::Auto => quickthorn_api::FindIndexSetting::Auto,
            },
        },
    }
}

fn to_api_tools_settings_snapshot(
    tools: &crate::ToolsSettings,
) -> quickthorn_api::ToolsSettingsSnapshot {
    quickthorn_api::ToolsSettingsSnapshot {
        editor: tools.editor.clone(),
        shell: tools.shell.clone(),
        terminal: tools.terminal.clone(),
        editor_rules: tools
            .editor_rules
            .iter()
            .map(|rule| quickthorn_api::EditorRuleSnapshot {
                extensions: rule.extensions.clone(),
                editor: rule.editor.clone(),
            })
            .collect(),
        editor_line_args: tools.editor_line_args.clone(),
        open_created_file_in_editor: tools.open_created_file_in_editor,
        remote_edit_sync_mode: match tools.remote_edit_sync_mode {
            crate::RemoteEditSyncMode::Prompt => quickthorn_api::RemoteEditSyncMode::Prompt,
            crate::RemoteEditSyncMode::Auto => quickthorn_api::RemoteEditSyncMode::Auto,
        },
        remote_edit_max_bytes: tools.remote_edit_max_bytes,
    }
}

/// Map core's [`crate::Session`] onto the wire's [`quickthorn_api::SessionSnapshot`].
fn to_api_session_snapshot(session: &crate::Session) -> quickthorn_api::SessionSnapshot {
    quickthorn_api::SessionSnapshot {
        active_side: session.active_side,
        quick_view_enabled: session.quick_view_enabled,
        left: to_api_session_pane(&session.left),
        right: to_api_session_pane(&session.right),
    }
}

fn to_api_session_pane(pane: &crate::PaneSession) -> quickthorn_api::SessionPaneSnapshot {
    quickthorn_api::SessionPaneSnapshot {
        active_tab: pane.active_tab as u64,
        tabs: pane.tabs.iter().map(to_api_session_tab).collect(),
    }
}

fn to_api_session_tab(tab: &crate::TabSession) -> quickthorn_api::SessionTabSnapshot {
    quickthorn_api::SessionTabSnapshot {
        route: tab.route.clone(),
        cursor_name: tab.cursor_name.clone(),
        selected_names: tab.selected_names.clone(),
        history_back: tab.history_back.clone(),
        history_forward: tab.history_forward.clone(),
    }
}

/// Map core's [`crate::ThemeChoice`] onto the wire's
/// [`quickthorn_api::ThemeChoice`] — see [`to_core_sort_key`] for why the wire
/// mirrors the engine's enum instead of sharing it.
fn to_api_theme(theme: crate::ThemeChoice) -> quickthorn_api::ThemeChoice {
    match theme {
        crate::ThemeChoice::System => quickthorn_api::ThemeChoice::System,
        crate::ThemeChoice::Dark => quickthorn_api::ThemeChoice::Dark,
        crate::ThemeChoice::Light => quickthorn_api::ThemeChoice::Light,
        crate::ThemeChoice::NightQuickthorn => quickthorn_api::ThemeChoice::NightQuickthorn,
    }
}

fn to_api_density(density: crate::settings::DensityChoice) -> quickthorn_api::DensityChoice {
    match density {
        crate::settings::DensityChoice::Compact => quickthorn_api::DensityChoice::Compact,
        crate::settings::DensityChoice::Default => quickthorn_api::DensityChoice::Default,
        crate::settings::DensityChoice::Comfortable => quickthorn_api::DensityChoice::Comfortable,
    }
}

fn to_api_icon_size(icon_size: crate::settings::IconSizeChoice) -> quickthorn_api::IconSizeChoice {
    match icon_size {
        crate::settings::IconSizeChoice::Small => quickthorn_api::IconSizeChoice::Small,
        crate::settings::IconSizeChoice::Medium => quickthorn_api::IconSizeChoice::Medium,
        crate::settings::IconSizeChoice::Large => quickthorn_api::IconSizeChoice::Large,
    }
}

fn to_api_cursor_style(
    cursor_style: crate::settings::CursorStyleChoice,
) -> quickthorn_api::CursorStyleChoice {
    match cursor_style {
        crate::settings::CursorStyleChoice::Outline => quickthorn_api::CursorStyleChoice::Outline,
        crate::settings::CursorStyleChoice::Thin => quickthorn_api::CursorStyleChoice::Thin,
        crate::settings::CursorStyleChoice::Bar => quickthorn_api::CursorStyleChoice::Bar,
        crate::settings::CursorStyleChoice::Underline => {
            quickthorn_api::CursorStyleChoice::Underline
        }
    }
}

fn to_api_selection_style(
    selection_style: crate::settings::SelectionStyleChoice,
) -> quickthorn_api::SelectionStyleChoice {
    match selection_style {
        crate::settings::SelectionStyleChoice::Fill => quickthorn_api::SelectionStyleChoice::Fill,
        crate::settings::SelectionStyleChoice::Square => {
            quickthorn_api::SelectionStyleChoice::Square
        }
        crate::settings::SelectionStyleChoice::Bar => quickthorn_api::SelectionStyleChoice::Bar,
        crate::settings::SelectionStyleChoice::Minimal => {
            quickthorn_api::SelectionStyleChoice::Minimal
        }
    }
}

/// Map core's [`crate::KeymapPreset`] onto the wire's
/// [`quickthorn_api::KeymapPreset`] — see [`to_api_theme`] for why the wire
/// mirrors the engine's enum instead of sharing it.
fn to_api_editor_validation(
    v: quickthorn_platform::editor::EditorValidation,
) -> quickthorn_api::EditorValidationSnapshot {
    quickthorn_api::EditorValidationSnapshot {
        source: match v.source {
            quickthorn_platform::editor::EditorResolutionSource::Configured => {
                quickthorn_api::EditorResolutionSource::Configured
            }
            quickthorn_platform::editor::EditorResolutionSource::Visual => {
                quickthorn_api::EditorResolutionSource::Visual
            }
            quickthorn_platform::editor::EditorResolutionSource::Editor => {
                quickthorn_api::EditorResolutionSource::Editor
            }
            quickthorn_platform::editor::EditorResolutionSource::PlatformDefault => {
                quickthorn_api::EditorResolutionSource::PlatformDefault
            }
            quickthorn_platform::editor::EditorResolutionSource::None => {
                quickthorn_api::EditorResolutionSource::None
            }
        },
        status: match v.status {
            quickthorn_platform::editor::EditorValidationStatus::Valid => {
                quickthorn_api::EditorValidationStatus::Valid
            }
            quickthorn_platform::editor::EditorValidationStatus::Missing => {
                quickthorn_api::EditorValidationStatus::Missing
            }
            quickthorn_platform::editor::EditorValidationStatus::Invalid => {
                quickthorn_api::EditorValidationStatus::Invalid
            }
            quickthorn_platform::editor::EditorValidationStatus::Unconfigured => {
                quickthorn_api::EditorValidationStatus::Unconfigured
            }
        },
        program: v.program,
        resolved_path: v.resolved_path,
        args: v.args,
        message: v.message,
    }
}

fn to_api_keymap_preset(preset: crate::KeymapPreset) -> quickthorn_api::KeymapPreset {
    match preset {
        crate::KeymapPreset::QuickthornDefault => quickthorn_api::KeymapPreset::QuickthornDefault,
        crate::KeymapPreset::VanillaTc => quickthorn_api::KeymapPreset::VanillaTc,
    }
}

/// Map core's [`crate::ViewerDefaultMode`] onto the wire's
/// [`quickthorn_api::ViewerDefaultMode`] — see [`to_api_theme`] for why the wire
/// mirrors the engine's enum instead of sharing it.
fn to_api_viewer_default_mode(mode: crate::ViewerDefaultMode) -> quickthorn_api::ViewerDefaultMode {
    match mode {
        crate::ViewerDefaultMode::Auto => quickthorn_api::ViewerDefaultMode::Auto,
        crate::ViewerDefaultMode::Text => quickthorn_api::ViewerDefaultMode::Text,
        crate::ViewerDefaultMode::Hex => quickthorn_api::ViewerDefaultMode::Hex,
    }
}

/// Resolve `sequence` (1 or more chord strings, fed in order) against
/// `keymap`, returning the [`ApiChordResolution`] the LAST chord's `feed`
/// call would have produced — see [`Query::ResolveChord`]'s doc comment for
/// why replaying the whole sequence through a fresh [`crate::keymap::Resolver`]
/// each call is equivalent to a real incremental session (the resolver's
/// only state is its pending-prefix accumulator, itself fully determined by
/// which chords were fed so far).
///
/// # Errors
/// [`CoreError::InvalidChord`] if `sequence` is empty, or if any chord
/// string fails to parse ([`Chord::from_str`]) — the first invalid chord's
/// error is returned; not necessarily every one is checked.
fn resolve_chord_sequence(
    keymap: &Keymap,
    sequence: &[String],
    tree_focused: bool,
) -> Result<ApiChordResolution> {
    if sequence.is_empty() {
        return Err(CoreError::InvalidChord {
            chord: String::new(),
            reason: "empty chord sequence".to_string(),
        });
    }
    let mut resolver = if tree_focused {
        keymap.tree_resolver()
    } else {
        keymap.resolver()
    };
    let mut last = Resolution::Unbound;
    for chord_text in sequence {
        let chord: Chord = chord_text.parse()?;
        last = resolver.feed(chord);
    }
    Ok(to_api_chord_resolution(last))
}

/// Map the engine's [`Resolution`] onto quickthorn-api's wire [`ApiChordResolution`]
/// — see [`resolve_chord_sequence`].
fn to_api_chord_resolution(resolution: Resolution) -> ApiChordResolution {
    match resolution {
        Resolution::Command { id, args } => ApiChordResolution::Command { id, args },
        Resolution::Pending => ApiChordResolution::Pending,
        Resolution::Unbound => ApiChordResolution::Unbound,
    }
}

/// Build one tab's [`TabSnapshot`] — path, live sort/filter state (mapped
/// onto the wire enums), and the active-view entry count (cheap: `total` is
/// computed by [`crate::session::ListingSession::query_window`] with `len =
/// 0`, which short-circuits before materializing any rows).
fn tab_snapshot(workspace: &Workspace, tab: &Tab, find_total: Option<u64>) -> TabSnapshot {
    let file = tab.file().ok();
    let sort = file.map(|file| file.session().display_order());
    let find_total = tab.find_view().and(find_total);
    let (git_quick_actions_available, svn_quick_actions_available) =
        workspace.tab_quick_actions_availability(tab);
    TabSnapshot {
        tab: tab.id(),
        route: tab.route(),
        path: file.map(|file| file.path().display().into()),
        sort_key: sort.map(|(key, _)| to_api_sort_key(key)),
        sort_direction: sort.map(|(_, direction)| to_api_sort_direction(direction)),
        filter: file.and_then(|file| file.session().filter()),
        total: file
            .map(|file| find_total.unwrap_or_else(|| file.session().query_window(0, 0).total)),
        listing_kind: file.map(|_| {
            if find_total.is_some() {
                quickthorn_api::ListingKind::FindResults
            } else {
                quickthorn_api::ListingKind::Directory
            }
        }),
        restore_previous_available: file.is_some()
            && workspace.can_restore_previous_selection(tab.id()),
        locked: tab.is_locked(),
        git_quick_actions_available,
        svn_quick_actions_available,
        view_mode: workspace.pane_layout(tab),
        column_set: workspace.tab_column_set(tab),
        grid_columns: tab.grid_columns(),
    }
}

/// Build one column's [`PaneSnapshot`].
fn pane_snapshot(
    workspace: &Workspace,
    column: &PaneColumn,
    find_total: Option<u64>,
) -> PaneSnapshot {
    PaneSnapshot {
        side: column.side(),
        tabs: column
            .tabs()
            .iter()
            .map(|tab| tab_snapshot(workspace, tab, find_total))
            .collect(),
        active_tab: column.active().id(),
    }
}

/// Build the whole [`WorkspaceSnapshot`] for `Query::Workspace` — bounded by
/// tab count (ADR-0002), never by directory size: exactly two
/// [`PaneSnapshot`]s, each with as many [`TabSnapshot`]s as that column has
/// open tabs.
fn workspace_snapshot(workspace: &Workspace) -> WorkspaceSnapshot {
    let find_total = workspace
        .find_session()
        .map(|session| session.query_window(0, 0).total);
    WorkspaceSnapshot {
        active_side: workspace.active_side(),
        quick_view_enabled: workspace.quick_view_enabled(),
        left: pane_snapshot(workspace, workspace.column(PaneSide::Left), find_total),
        right: pane_snapshot(workspace, workspace.column(PaneSide::Right), find_total),
        editor_notice: workspace.last_create_editor_notice().cloned(),
        compare_notice: workspace.last_compare_notice().map(str::to_owned),
    }
}

/// Build the [`CommandInfo`] list for `Query::Commands` — bounded by
/// registry size (ADR-0002), optionally narrowed by a fuzzy subsequence
/// `query` (the palette's search backend).
///
/// Always routes through [`Registry::fuzzy_match`], never branches to
/// [`Registry::enumerate`] for the "no query" case: an empty query matches
/// every candidate at rank `(0, 0, 0)` (see `crate::command::fuzzy`'s module
/// docs), which degenerates to exactly `enumerate`'s own id-ascending order
/// — one code path for both shapes, so a caller can never observe a
/// list-then-narrow inconsistency.
///
/// The caller supplies its effective map and an already-loaded favorite cache
/// or load error. Standalone clients can load once and borrow here without a
/// Workspace; this service never reads a store or opens a provider.
pub fn commands_snapshot<C>(
    registry: &Registry<C>,
    keymap: &Keymap,
    favorites: std::result::Result<&crate::FavoriteSnapshot, &crate::FavoriteError>,
    query: Option<&str>,
) -> Vec<CommandInfo> {
    registry
        .fuzzy_match(query.unwrap_or(""))
        .into_iter()
        .map(|meta| CommandInfo {
            id: meta.id.to_string(),
            title: meta.title.to_owned(),
            description: meta.description.map(str::to_owned),
            category: to_api_category(meta.category),
            bindings: bindings_for(keymap, meta.id.as_str()),
            binding_details: {
                let mut details: Vec<_> = keymap
                    .bindings()
                    .filter(|(_, binding)| binding.command == meta.id.as_str())
                    .map(|(sequence, binding)| {
                        crate::binding_detail(
                            registry,
                            favorites,
                            sequence,
                            binding,
                            keymap.binding_is_user(sequence),
                        )
                    })
                    .collect();
                details.sort_by(|a, b| a.chord.cmp(&b.chord));
                details
            },
            // `meta.args_schema` is already computed once at catalog
            // registration time (`CommandMeta::new`) — rendered to plain
            // JSON here, not carried as the typed `schemars::RootSchema`,
            // so `quickthorn-api` never needs a `schemars`-schema-of-a-schema
            // derive. Serialization of a `RootSchema` cannot fail in
            // practice (it is plain derived data, no floats/non-string
            // keys), but this crate denies `unwrap`/`expect` in production
            // regardless — `Value::Null` is the harmless degenerate
            // fallback, never reached in exercised code.
            args_schema: {
                let mut schema =
                    serde_json::to_value(&meta.args_schema).unwrap_or(serde_json::Value::Null);
                if matches!(meta.id.as_str(), "archive.unlock" | "file.pack") {
                    // The input schema is in quickthorn-api. Discovery carries only
                    // the fields a generic frontend can safely inspect.
                    if let Some(properties) = schema["properties"].as_object_mut() {
                        properties.remove("password");
                    }
                    if let Some(required) = schema["required"].as_array_mut() {
                        required.retain(|name| name != "password");
                    }
                }
                schema
            },
            binding_args_schema: meta
                .binding_args_schema
                .as_ref()
                .map(|schema| serde_json::to_value(schema).unwrap_or(serde_json::Value::Null)),
            unavailable_reason: if matches!(
                meta.id.as_str(),
                "hotlist.import.preview"
                    | "hotlist.import.apply"
                    | "hotlist.import.cancel"
                    | "hotlist.export"
            ) {
                Some("A live workspace is required".into())
            } else {
                meta.unavailable_reason.map(str::to_owned)
            },
            // Ask the registry's own argument check, never a second reading
            // of the schema: `null` is exactly what a generic palette sends.
            requires_arguments: matches!(
                registry.validate_args(meta.id.as_str(), &serde_json::Value::Null),
                Err(CoreError::InvalidArguments { .. })
            ),
            internal: meta.internal,
            favorites_import_sources: if meta.id.as_str() == "hotlist.import.preview" {
                crate::workspace::favorites_interchange_commands::sources()
            } else {
                Vec::new()
            },
        })
        .collect()
}

fn observe_favorite_bindings(window: &mut quickthorn_api::HotlistWindow, keymap: &Keymap) {
    let bindings = crate::keymap::favorite_bindings(keymap);
    for entry in &mut window.entries {
        entry.bindings = bindings.get(&entry.id).cloned().unwrap_or_default();
    }
}

/// Every chord `id` is currently bound at in `keymap` — the wire-facing
/// implementation of [`CommandInfo::bindings`]. Populated from the loaded
/// [`Keymap`] itself (`Keymap::bindings`), never from
/// [`crate::CommandMeta::default_binding`] — that field is a single
/// catalog-authored representative chord by construction, so deriving this
/// from it would reproduce exactly the single-binding gap this function
/// exists to close (a chord like `Ctrl+PgUp`, an alternate binding for
/// `nav.parent` alongside its catalog-listed `Backspace`, lives only in the
/// keymap, never in the catalog).
///
/// Sorted lexicographically (byte-wise `String` order) on each chord
/// SEQUENCE's canonical, comma-joined `Display` rendering — the same
/// rendering `quickthorn-cli`'s `commands list` used to compute client-side
/// before this existed on the wire. Deterministic despite
/// `Keymap::bindings`'s `HashMap`-backed, otherwise-unspecified iteration
/// order; a `HashMap` gives no ordering of its own to preserve. Empty (never
/// a one-element vector holding an empty string) when nothing in `keymap`
/// targets `id`.
fn bindings_for(keymap: &Keymap, id: &str) -> Vec<String> {
    let mut chords: Vec<String> = keymap
        .bindings()
        .filter(|(_, binding)| binding.command == id)
        .map(|(seq, _)| {
            seq.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect();
    chords.sort();
    chords
}

/// Build the [`LocationInfo`] list for `Query::Locations` — bounded by
/// location count (ADR-0002), answering only from the already-hydrated drive
/// cache. A caller that needs hydration or a fresh probe uses the registered
/// `locations.list` command first.
fn locations_snapshot(workspace: &Workspace) -> Vec<LocationInfo> {
    workspace
        .cached_locations_with_access()
        .into_iter()
        .map(|(loc, cached_access)| {
            let availability = crate::location_availability(loc.kind, cached_access);
            let root_vpath = VPath::from_os_path(&loc.root)
                .ok()
                .or_else(|| VPath::parse(&loc.root.to_string_lossy()).ok());
            let capabilities = if availability == quickthorn_api::LocationAvailability::Unavailable
                || (loc.kind == crate::LocationKind::Remote
                    && availability != quickthorn_api::LocationAvailability::Available)
            {
                None
            } else {
                root_vpath
                    .as_ref()
                    .and_then(|vp| workspace.cached_location_capabilities(vp))
            };
            LocationInfo {
                transport: match workspace.remote_route_identities.get(&loc.id) {
                    Some(quickthorn_api::RemoteRouteIdentity::Transfer {
                        transport, root, ..
                    }) => transport.fields(Some(root)),
                    _ => Default::default(),
                },
                id: loc.id,
                label: loc.label,
                kind: to_api_location_kind(loc.kind),
                availability,
                total_bytes: loc.total_bytes,
                available_bytes: loc.available_bytes,
                smb_identity: loc
                    .smb_identity
                    .map(|identity| quickthorn_api::SmbIdentity {
                        host: identity.host,
                        share: identity.share,
                    }),
                capabilities,
                root: match VPath::from_os_path(&loc.root) {
                    Ok(vp) => VPathRepr::from(vp.display()),
                    Err(_) => VPathRepr::from(loc.root.to_string_lossy().into_owned()),
                },
            }
        })
        .collect()
}

/// Map the latest workspace-owned discovery cache to transport-neutral DTOs.
/// This reads only [`Workspace::discovered_locations`] and never calls a probe.
fn discovered_locations_snapshot(workspace: &Workspace) -> DiscoveredLocations {
    let snapshot = workspace.discovered_locations();
    DiscoveredLocations {
        candidates: snapshot
            .candidates
            .iter()
            .map(to_api_discovered_candidate)
            .collect(),
        errors: snapshot.errors.iter().map(to_api_discovery_error).collect(),
    }
}

/// One core discovery candidate as its wire twin — shared by
/// [`Query::DiscoveredLocations`] and [`Query::DiscoveryStatus`], so the two
/// reads can never describe the same endpoint differently.
fn to_api_discovered_candidate(
    candidate: &crate::locations::DiscoveredLocationCandidate,
) -> ApiDiscoveredLocationCandidate {
    ApiDiscoveredLocationCandidate {
        instance_name: candidate.instance_name.clone(),
        service_type: candidate.service_type.clone(),
        host: candidate.host.clone(),
        port: candidate.port,
        kind: match candidate.kind {
            crate::DiscoveredKind::Smb => ApiDiscoveredKind::Smb,
            crate::DiscoveredKind::Sftp => ApiDiscoveredKind::Sftp,
            crate::DiscoveredKind::OsMount => ApiDiscoveredKind::OsMount,
            crate::DiscoveredKind::External => ApiDiscoveredKind::External,
        },
        location_id: candidate.location_id.clone(),
        hint: candidate.hint.clone(),
    }
}

/// Map one core discovery round status onto its wire twin.
fn to_api_discovery_status(
    status: &crate::DiscoveryRoundStatus,
) -> quickthorn_api::DiscoveryStatus {
    match status {
        crate::DiscoveryRoundStatus::Idle => quickthorn_api::DiscoveryStatus::Idle,
        crate::DiscoveryRoundStatus::Looking { since_ms } => {
            quickthorn_api::DiscoveryStatus::Looking {
                since_ms: *since_ms,
            }
        }
        crate::DiscoveryRoundStatus::Complete { at_ms, empty } => {
            quickthorn_api::DiscoveryStatus::Complete {
                at_ms: *at_ms,
                empty: *empty,
            }
        }
        crate::DiscoveryRoundStatus::Partial { at_ms, errors } => {
            quickthorn_api::DiscoveryStatus::Partial {
                at_ms: *at_ms,
                errors: errors.iter().map(to_api_discovery_error).collect(),
            }
        }
        crate::DiscoveryRoundStatus::Unavailable { at_ms, reason } => {
            quickthorn_api::DiscoveryStatus::Unavailable {
                at_ms: *at_ms,
                reason: reason.clone(),
            }
        }
    }
}

fn to_api_discovery_error(
    error: &quickthorn_platform::discovery::DiscoveryError,
) -> ApiDiscoveryError {
    match error {
        quickthorn_platform::discovery::DiscoveryError::BrowseFailed {
            service_type,
            reason,
        } => ApiDiscoveryError {
            service_type: service_type.clone(),
            reason: reason.clone(),
        },
    }
}

/// The bounded discovery snapshot answering [`Query::DiscoveryStatus`], with
/// the asking subscriber's already-collected `completion` attached.
fn discovery_status_snapshot(
    workspace: &Workspace,
    completion: Option<crate::DiscoveryCompletion>,
) -> quickthorn_api::DiscoveryStatusSnapshot {
    let observations = workspace.discovery_observations();
    quickthorn_api::DiscoveryStatusSnapshot {
        round: observations.round,
        status: to_api_discovery_status(&observations.status),
        observations: observations
            .retained
            .iter()
            .map(|seen| quickthorn_api::DiscoveryObservation {
                candidate: to_api_discovered_candidate(&seen.candidate),
                first_seen_round: seen.first_seen_round,
                last_seen_round: seen.last_seen_round,
                first_seen_ms: seen.first_seen_ms,
                last_seen_ms: seen.last_seen_ms,
            })
            .collect(),
        truncated: observations.truncated,
        completion: completion.map(|completion| quickthorn_api::DiscoveryCompletion {
            round: completion.round,
            status: to_api_discovery_status(&completion.status),
        }),
    }
}

fn to_api_location_kind(kind: crate::LocationKind) -> ApiLocationKind {
    match kind {
        crate::LocationKind::System => ApiLocationKind::System,
        crate::LocationKind::Local => ApiLocationKind::Local,
        crate::LocationKind::Network => ApiLocationKind::Network,
        crate::LocationKind::Remote => ApiLocationKind::Remote,
        crate::LocationKind::Managed => ApiLocationKind::Managed,
        crate::LocationKind::GitWorktree => ApiLocationKind::GitWorktree,
    }
}

fn execute_git_stage_or_worktree(
    workspace: &mut Workspace,
    registry: &Registry<Workspace>,
    id: String,
    args: serde_json::Value,
) -> Result<Option<QueryResult>> {
    registry.validate_args(&id, &args)?;
    let parse_error = |error: serde_json::Error| CoreError::InvalidArguments {
        id: id.clone(),
        message: error.to_string(),
    };
    match id.as_str() {
        "git.stage" => {
            let parsed: Option<quickthorn_api::GitStageArgs> =
                serde_json::from_value(args).map_err(parse_error)?;
            let parsed = parsed.unwrap_or_default();
            let outcome = workspace.stage_git_files(parsed.paths, parsed.confirmed)?;
            Ok(Some(QueryResult::GitIndexOutcome(
                to_api_git_index_outcome(outcome),
            )))
        }
        "git.unstage" => {
            let parsed: Option<quickthorn_api::GitUnstageArgs> =
                serde_json::from_value(args).map_err(parse_error)?;
            let parsed = parsed.unwrap_or_default();
            let outcome = workspace.unstage_git_files(parsed.paths)?;
            Ok(Some(QueryResult::GitIndexOutcome(
                to_api_git_index_outcome(outcome),
            )))
        }
        _ => {
            let parsed: Option<quickthorn_api::OpenGitWorktreeArgs> =
                serde_json::from_value(args).map_err(parse_error)?;
            match parsed {
                Some(args) => {
                    let outcome = workspace.open_git_worktree(&args.path, args.side)?;
                    Ok(Some(QueryResult::GitWorktreeOpened(
                        to_api_git_worktree_opened(outcome),
                    )))
                }
                None => Ok(None),
            }
        }
    }
}

fn to_api_git_stage_prompt(
    prompt: crate::GitStagePrompt,
) -> quickthorn_api::GitStageConfirmationPrompt {
    quickthorn_api::GitStageConfirmationPrompt {
        overwrite_files: prompt.overwrite_files,
        all_files: prompt.all_files,
        message: prompt.message,
        undo_notice: prompt.undo_notice,
    }
}

fn to_api_git_index_outcome(outcome: crate::GitStageOutcome) -> quickthorn_api::GitIndexOutcome {
    match outcome {
        crate::GitStageOutcome::ConfirmationRequired(prompt) => {
            quickthorn_api::GitIndexOutcome::ConfirmationRequired {
                prompt: to_api_git_stage_prompt(prompt),
            }
        }
        crate::GitStageOutcome::Applied {
            action,
            files,
            batches,
            used_unborn_rm,
            undoable,
            undo_notice,
            message,
        } => quickthorn_api::GitIndexOutcome::Applied {
            action: match action {
                crate::GitIndexActionKind::Stage => quickthorn_api::GitIndexAction::Stage,
                crate::GitIndexActionKind::Unstage => quickthorn_api::GitIndexAction::Unstage,
            },
            files,
            batches,
            used_unborn_rm,
            undoable,
            undo_notice,
            message,
        },
        crate::GitStageOutcome::Declined { message } => {
            quickthorn_api::GitIndexOutcome::Declined { message }
        }
    }
}

fn to_api_git_worktrees(result: crate::GitWorktreesResult) -> quickthorn_api::GitWorktreesAnswer {
    match result {
        crate::GitWorktreesResult::Disabled => quickthorn_api::GitWorktreesAnswer::Disabled,
        crate::GitWorktreesResult::Unavailable(msg) => {
            quickthorn_api::GitWorktreesAnswer::Unavailable(msg)
        }
        crate::GitWorktreesResult::Ready {
            repo_root,
            current_worktree,
            current_relative_folder,
            worktrees,
        } => quickthorn_api::GitWorktreesAnswer::Ready {
            repo_root,
            current_worktree,
            current_relative_folder,
            worktrees: worktrees
                .into_iter()
                .map(|wt| quickthorn_api::GitWorktreeInfo {
                    id: wt.id,
                    path: wt.path,
                    branch: wt.branch,
                    head: wt.head,
                    detached: wt.detached,
                    bare: wt.bare,
                    is_main: wt.is_main,
                    is_current: wt.is_current,
                    locked: wt.locked,
                    prunable: wt.prunable,
                    missing: wt.missing,
                    can_open: wt.can_open,
                })
                .collect(),
        },
    }
}

fn to_api_git_worktree_opened(
    result: crate::GitWorktreeOpenResult,
) -> quickthorn_api::GitWorktreeOpenOutcome {
    quickthorn_api::GitWorktreeOpenOutcome {
        side: result.side,
        worktree_root: result.worktree_root,
        opened_path: result.opened_path,
        relative_folder: result.relative_folder,
        fell_back_to_root: result.fell_back_to_root,
        message: result.message,
    }
}

/// Build the [`ConnectionInfo`] list for `Query::Connections` — saved entries
/// plus connected / credential-present flags. Secrets never leave the
/// credential store (`has` only). No store → empty list.
fn connections_snapshot(workspace: &Workspace) -> Result<Vec<ConnectionInfo>> {
    use std::collections::HashSet;

    let saved = workspace.list_saved_connections()?;
    let locations = workspace.list_locations(false);
    let remote_ids: HashSet<String> = locations
        .iter()
        .filter(|loc| loc.kind == crate::LocationKind::Remote)
        .map(|loc| loc.id.clone())
        .collect();

    let mut out = Vec::with_capacity(saved.len());
    for conn in saved {
        // The stable record id this row answers with — additive on the wire,
        // and the address every stable-ID command takes.
        let record_id = conn.id.clone();
        let info = match conn.kind {
            CoreConnectionKind::Sftp | CoreConnectionKind::Transfer(_) => {
                let root_for_id = conn.remote_root.as_deref().unwrap_or("/");
                let location_id = match conn.kind {
                    CoreConnectionKind::Transfer(p) => crate::locations::transfer_id(
                        p,
                        &conn.username,
                        &conn.host,
                        conn.port,
                        root_for_id,
                    ),
                    _ => sftp_location_id(&conn.username, &conn.host, conn.port, root_for_id),
                };
                let connected = remote_ids.contains(&location_id);

                // A key record's stored secret is its key file's passphrase.
                let account = match conn.auth.key_file() {
                    Some(key_file) => quickthorn_platform::credentials::sftp_key_account(
                        std::path::Path::new(key_file),
                    ),
                    None => conn
                        .kind
                        .account(&conn.username, &conn.host, conn.port, root_for_id),
                };
                let credential_present =
                    match workspace.credentials().has(conn.kind.service(), &account) {
                        Ok(present) => present,
                        Err(err) => {
                            return Err(CoreError::Vfs(quickthorn_vfs::VfsError::Other {
                                message: format!("credential store error: {err}"),
                            }));
                        }
                    };

                ConnectionInfo {
                    transport: conn.kind.fields(conn.remote_root.as_deref()),
                    id: record_id,
                    nickname: conn.nickname,
                    kind: to_api_connection_kind(conn.kind),
                    host: conn.host,
                    port: conn.port,
                    username: conn.username,
                    remote_root: conn.remote_root,
                    auto_reconnect: conn.auto_reconnect,
                    share: None,
                    location_id,
                    connected,
                    availability: crate::connection_availability(connected),
                    credential_present,
                    auth: conn.auth.method(),
                    key_file: conn.auth.key_file().map(str::to_owned),
                }
            }
            CoreConnectionKind::Smb => {
                let share = conn.share.clone();
                let matched =
                    matching_smb_network_location(&conn.host, share.as_deref(), &locations);
                let connected = matched.is_some();
                let location_id =
                    matched
                        .map(|location| location.id.clone())
                        .unwrap_or_else(|| match share.as_deref() {
                            Some(share) => format!("loc:smb:{}/{}", conn.host, share),
                            None => format!("loc:smb:{}", conn.host),
                        });
                ConnectionInfo {
                    transport: conn.kind.fields(conn.remote_root.as_deref()),
                    id: record_id,
                    nickname: conn.nickname,
                    kind: to_api_connection_kind(conn.kind),
                    host: conn.host,
                    port: 0,
                    username: String::new(),
                    remote_root: None,
                    auto_reconnect: conn.auto_reconnect,
                    share,
                    location_id,
                    connected,
                    availability: crate::connection_availability(connected),
                    credential_present: false,
                    auth: Default::default(),
                    key_file: None,
                }
            }
        };
        out.push(info);
    }
    Ok(out)
}

fn to_api_connection_kind(kind: CoreConnectionKind) -> ApiConnectionKind {
    match kind {
        CoreConnectionKind::Transfer(p) => p.kind(),
        CoreConnectionKind::Sftp => ApiConnectionKind::Sftp,
        CoreConnectionKind::Smb => ApiConnectionKind::Smb,
    }
}

/// Map the attempt registry's own refusal onto [`CoreError`].
///
/// A thin delegate to the registry module's mapping, so the error a query sees
/// is byte-identical to the one the same condition produces on a command path
/// — one classification, not two that can drift.
fn attempt_query_error(error: ConnectionAttemptError) -> CoreError {
    crate::workspace::attempt_core_error(error)
}

/// One bounded page of the attempt registry, or the re-anchoring generation
/// when the caller's `generation` is stale.
///
/// The window is validated **before** anything is read: a `len` above
/// [`MAX_ATTEMPT_WINDOW`] is refused with the typed bound, so an oversize
/// request can never allocate the result it asked for (frontend-api spec:
/// "129 requested terminal attempts → a typed bound error without unbounded
/// result allocation").
fn connection_attempts_page(
    workspace: &Workspace,
    query: &quickthorn_api::ConnectionAttemptWindow,
) -> Result<quickthorn_api::ConnectionAttemptsResult> {
    let len = query.len.unwrap_or(MAX_ATTEMPT_WINDOW_DEFAULT);
    let attempts = workspace.connection_attempts();
    let generation = attempts.generation();
    if let Some(expected) = query.generation {
        if expected != generation {
            return Ok(quickthorn_api::ConnectionAttemptsResult::ReAnchor { generation });
        }
    }
    attempts
        .check_window(len as usize)
        .map_err(attempt_query_error)?;
    let pending = attempts.pending();
    let retained = attempts.terminal();
    let terminal_total = retained.len();
    let offset = query.offset as usize;
    let terminal: Vec<_> = retained
        .into_iter()
        .skip(offset)
        .take(len as usize)
        .map(|attempt| terminal_attempt_snapshot(workspace, generation, attempt))
        .collect();
    Ok(quickthorn_api::ConnectionAttemptsResult::Window(
        quickthorn_api::ConnectionAttemptsWindow {
            generation,
            pending: pending
                .into_iter()
                .map(|attempt| pending_attempt_snapshot(generation, attempt))
                .collect(),
            terminal,
            offset: query.offset,
            len,
            terminal_total: terminal_total as u32,
            pending_total: attempts.pending_count() as u32,
            truncated: attempts.evicted_terminal_count() > 0,
        },
    ))
}

/// One bounded page over the workspace's Unavailable tabs — the answer to
/// [`Query::RecoverySnapshot`]. Validates the window **before** any
/// allocation, same discipline as [`connection_attempts_page`], reusing the
/// exact same [`quickthorn_api::ConnectionAttemptWindow`] shape and constants
/// rather than inventing a second window type (task 4.1's own instruction).
///
/// Never touches provider I/O beyond [`quickthorn_vfs::VfsProvider::recovery_attempt`]'s
/// pure state read (KF4: "provider I/O ran under the workspace lock from a
/// read query" — this reads only already-computed state).
fn recovery_snapshot(
    workspace: &Workspace,
    window: &quickthorn_api::ConnectionAttemptWindow,
) -> Result<quickthorn_api::RecoverySnapshotResult> {
    let len = window.len.unwrap_or(MAX_ATTEMPT_WINDOW_DEFAULT);
    // M1 fix (group-4 review): reject an oversized request BEFORE checking
    // the generation — a stale request naming an oversized `len` (e.g. 129)
    // must answer `WindowLenExceeded`, matching "reject oversized requests"
    // consistently regardless of the caller's generation.
    if len > quickthorn_api::CONNECTION_ATTEMPT_MAX_WINDOW {
        return Err(CoreError::WindowLenExceeded {
            requested: len,
            max: quickthorn_api::CONNECTION_ATTEMPT_MAX_WINDOW,
        });
    }
    let generation = workspace.recovery_generation();
    if let Some(expected) = window.generation {
        if expected != generation {
            return Ok(quickthorn_api::RecoverySnapshotResult::ReAnchor { generation });
        }
    }
    let all = recovery_tab_rows(workspace);
    let total = all.len() as u32;
    let offset = window.offset as usize;
    let tabs: Vec<_> = all.into_iter().skip(offset).take(len as usize).collect();
    Ok(quickthorn_api::RecoverySnapshotResult::Window(
        quickthorn_api::RecoverySnapshotWindow {
            generation,
            tabs,
            offset: window.offset,
            len,
            total,
        },
    ))
}

/// Every tab across both panes with a recovery fact worth reporting, stable
/// pane-then-index order: every Unavailable tab (always — `cause: Some`),
/// and every still-live `file` route with a genuinely live provider retry
/// (`cause: None`, included only when [`quickthorn_vfs::VfsProvider::recovery_attempt`]
/// answers `Some` — coordinator review, task 4.1 follow-up: a live retry
/// must be visible whether or not its tab has settled Unavailable yet).
///
/// `recovery_attempt` is a pure state read (KF4): this never dials the
/// network, never starts or extends a retry, regardless of which kind of
/// row it is answering for.
///
/// M3 (group-4 review), two documented, harmless quirks of reading live
/// rows fresh on every call rather than caching them behind the window
/// generation:
/// - The window `generation` only moves when a `Query::ListWindow` poll
///   notices a live retry's start/settle edge — a live retry's `stage` /
///   `next_retry_in` fields (read fresh here every call) can therefore
///   differ between two pages taken under the same reported generation.
///   Callers that page against a generation should treat it as "the set of
///   *rows* has not changed", not "every live-retry field is frozen".
/// - Two tabs open on the SAME mount each bump the shared generation once
///   for the very same underlying retry (`settle_retrying_live_tab` runs
///   per tab, not per mount), so one disconnect can be observed as more
///   than one generation bump. Harmless — a caller re-reads the same
///   current snapshot either way — just not a 1:1 count of distinct
///   retries.
fn recovery_tab_rows(workspace: &Workspace) -> Vec<quickthorn_api::RecoveryTabSnapshot> {
    let provider = workspace.vfs_provider();
    let mut rows = Vec::new();
    for side in [PaneSide::Left, PaneSide::Right] {
        for tab in workspace.column(side).tabs() {
            match tab.route() {
                quickthorn_api::PaneRoute::Unavailable {
                    path,
                    remote,
                    cause,
                    has_cached_context,
                } => {
                    let retry = VPath::parse(path.as_str())
                        .ok()
                        .and_then(|vpath| provider.recovery_attempt(&vpath))
                        .map(|recovery| to_api_provider_recovery_ref(&recovery));
                    rows.push(quickthorn_api::RecoveryTabSnapshot {
                        pane: side,
                        tab: tab.id(),
                        path,
                        remote,
                        cause: Some(cause),
                        has_cached_context,
                        generation: tab.route_generation(),
                        retry,
                    });
                }
                quickthorn_api::PaneRoute::File {
                    path,
                    remote: Some(remote),
                } => {
                    let Some(retry) = VPath::parse(path.as_str())
                        .ok()
                        .and_then(|vpath| provider.recovery_attempt(&vpath))
                    else {
                        // A live tab with nothing retrying contributes no
                        // fact to this snapshot — this is not a listing of
                        // every remote tab.
                        continue;
                    };
                    rows.push(quickthorn_api::RecoveryTabSnapshot {
                        pane: side,
                        tab: tab.id(),
                        path,
                        remote: Some(remote),
                        cause: None,
                        has_cached_context: false,
                        generation: tab.route_generation(),
                        retry: Some(to_api_provider_recovery_ref(&retry)),
                    });
                }
                quickthorn_api::PaneRoute::File { remote: None, .. }
                | quickthorn_api::PaneRoute::Network { .. }
                | quickthorn_api::PaneRoute::Server { .. }
                | quickthorn_api::PaneRoute::Trash { .. }
                | quickthorn_api::PaneRoute::GitRevision { .. } => {}
            }
        }
    }
    rows
}

/// The bounded, secret-free answer to [`Query::RestoreSnapshot`] — the wire
/// projection of [`Workspace::poll_auto_reconnect`] plus the retained
/// [`Workspace::restore_tab_failures`] (task 4.1).
fn restore_snapshot(workspace: &mut Workspace) -> quickthorn_api::RestoreSnapshotResult {
    let report = workspace.poll_auto_reconnect_for_wire();
    let pending = workspace.pending_auto_reconnect_count() as u32;
    quickthorn_api::RestoreSnapshotResult {
        generation: workspace.recovery_generation(),
        connected: report.connected_nicknames,
        reconnect_failures: report
            .failures
            .into_iter()
            .map(|(nickname, reason)| quickthorn_api::RestoreReconnectFailure { nickname, reason })
            .collect(),
        tab_failures: workspace
            .restore_tab_failures()
            .iter()
            .map(|failure| quickthorn_api::RestoreTabFailure {
                pane: failure.pane,
                tab_index: failure.tab_index as u64,
                saved_path: failure.saved_path.clone(),
                reason: failure.reason.clone(),
            })
            .collect(),
        pending,
    }
}

/// [`Command::StopRecoveryAttempt`]'s handler: snapshot the jobs and tabs
/// genuinely affected **before** acting (`Engine::jobs_waiting_on`'s own doc
/// comment: "the affected-job disclosure... must show before it acts"),
/// then stop the attempt and report its real settled outcome — never a bare
/// success (closes the filed "Stop reports true after success" finding).
///
/// The window is validated before either snapshot is taken, same
/// refuse-before-allocate discipline as every other bounded read here.
fn stop_recovery_attempt(
    workspace: &mut Workspace,
    path: &VPath,
    attempt: u64,
    window: &quickthorn_api::ConnectionAttemptWindow,
) -> Result<quickthorn_api::RecoveryStopResult> {
    let len = window.len.unwrap_or(MAX_ATTEMPT_WINDOW_DEFAULT);
    if len > quickthorn_api::CONNECTION_ATTEMPT_MAX_WINDOW {
        return Err(CoreError::WindowLenExceeded {
            requested: len,
            max: quickthorn_api::CONNECTION_ATTEMPT_MAX_WINDOW,
        });
    }
    let offset = window.offset as usize;

    // Snapshot scope BEFORE acting: once stopped, the provider's own
    // `recovery_attempt` read (and every job's `waiting` observation)
    // immediately stops naming this attempt, so reading afterward would
    // under-report exactly the callers this disclosure exists to name.
    let all_jobs: Vec<quickthorn_api::JobId> = workspace
        .engine()
        .map(|engine| engine.jobs_waiting_on(attempt))
        .unwrap_or_default();
    let all_tabs = affected_recovery_tabs(workspace, path);

    let outcome = to_api_recovery_stop_outcome(
        workspace
            .vfs_provider()
            .stop_recovery_attempt(path, attempt),
    );

    // F3 fix (group-4 review): bump and publish only on a REAL change —
    // `UnknownOrStale` / `AlreadyReconnected` / `AlreadyExhausted` /
    // `AlreadyStopped` leave the recovery/restore facts exactly as they
    // were, so a replayed or bogus Stop must not invalidate every recovery
    // reader (matches `bump_recovery_generation`'s own doc: "publish only
    // when something actually changed").
    if outcome == quickthorn_api::RecoveryStopOutcome::Stopped {
        workspace.bump_recovery_generation();
        workspace.publish_recovery_changed();
    }

    let jobs_total = all_jobs.len() as u32;
    let jobs: Vec<_> = all_jobs
        .into_iter()
        .skip(offset)
        .take(len as usize)
        .collect();
    let tabs_total = all_tabs.len() as u32;
    let tabs: Vec<_> = all_tabs
        .into_iter()
        .skip(offset)
        .take(len as usize)
        .collect();

    Ok(quickthorn_api::RecoveryStopResult {
        outcome,
        generation: workspace.recovery_generation(),
        affected_jobs: quickthorn_api::AffectedJobWindow {
            offset: window.offset,
            len,
            total: jobs_total,
            jobs,
        },
        affected_tabs: quickthorn_api::AffectedTabWindow {
            offset: window.offset,
            len,
            total: tabs_total,
            tabs,
        },
    })
}

/// Other tabs sharing `path`'s exact retained remote identity — Unavailable
/// or a still-live `file` route genuinely mid-retry alike — the tab half of
/// a Stop's shared-scope disclosure. `path` itself is included when it
/// names such a tab: from the caller's point of view it, too, is
/// "affected" by this Stop.
///
/// Identity equality (never a mount-table pointer comparison) is enough:
/// two tabs only ever carry the same [`quickthorn_api::RemoteRouteIdentity`] when
/// they name the same connected endpoint, and a tab with `remote: None`
/// (unresolved endpoint) never matches another — core never guesses a
/// shared identity for either.
fn affected_recovery_tabs(workspace: &Workspace, path: &VPath) -> Vec<quickthorn_api::TabId> {
    let target_path = path.display();
    let rows = recovery_tab_rows(workspace);
    let Some(target_remote) = rows
        .iter()
        .find(|row| row.path.as_str() == target_path)
        .and_then(|row| row.remote.clone())
    else {
        return Vec::new();
    };
    rows.into_iter()
        .filter(|row| row.remote.as_ref() == Some(&target_remote))
        .map(|row| row.tab)
        .collect()
}

fn to_api_recovery_stop_outcome(
    outcome: quickthorn_vfs::ProviderRecoveryOutcome,
) -> quickthorn_api::RecoveryStopOutcome {
    use quickthorn_api::RecoveryStopOutcome as Wire;
    use quickthorn_vfs::ProviderRecoveryOutcome as Core;
    match outcome {
        Core::Stopped => Wire::Stopped,
        Core::AlreadyReconnected => Wire::AlreadyReconnected,
        Core::AlreadyExhausted => Wire::AlreadyExhausted,
        Core::AlreadyStopped => Wire::AlreadyStopped,
        Core::UnknownOrStale => Wire::UnknownOrStale,
    }
}

/// One attempt as a caller observes it, addressed by its caller-named id.
///
/// A `generation` the registry has moved past still answers — with the current
/// snapshot and the current generation — because a stale read is a normal race
/// on a polling path, not a failure. An id that is neither pending nor
/// retained is the same: absence is data, so a frontend that polls a settled
/// attempt keeps working.
fn connection_attempt_snapshot(
    workspace: &Workspace,
    attempt: u64,
    generation: Option<u64>,
) -> Option<quickthorn_api::ConnectionAttemptSnapshot> {
    let attempts = workspace.connection_attempts();
    let registry_generation = attempts.generation();
    // A single-attempt read is not filtered by `generation`: stale *or*
    // future, the answer is the current snapshot plus the current
    // `registry_generation` the caller re-anchors on next — that field, not
    // this request, is the re-anchoring value (see `Query::ConnectionAttempt`).
    let _ = generation;
    attempts
        .pending_attempt(attempt)
        .map(|pending| pending_attempt_snapshot(registry_generation, pending))
        .or_else(|| {
            attempts
                .terminal_attempt(attempt)
                .map(|terminal| terminal_attempt_snapshot(workspace, registry_generation, terminal))
        })
}

fn pending_attempt_snapshot(
    registry_generation: u64,
    pending: PendingConnectionAttempt,
) -> quickthorn_api::ConnectionAttemptSnapshot {
    quickthorn_api::ConnectionAttemptSnapshot {
        attempt: pending.attempt,
        generation: pending.generation,
        registry_generation,
        stage: to_api_attempt_stage(pending.stage),
        endpoint: to_api_attempt_endpoint(&pending.endpoint),
        action: to_api_attempt_action(pending.action),
        pending: Some(quickthorn_api::PendingConnectionAttemptInfo {
            subscribers: pending.subscribers as u64,
        }),
        terminal: None,
    }
}

fn terminal_attempt_snapshot(
    workspace: &Workspace,
    registry_generation: u64,
    terminal: TerminalConnectionAttempt,
) -> quickthorn_api::ConnectionAttemptSnapshot {
    let attempt = terminal.attempt;
    // The nickname the save claimed, read before `save` is consumed so the
    // persisted record's stable id can be resolved for the answer.
    let save_nickname = terminal
        .save_intent
        .as_ref()
        .map(|intent| intent.nickname.clone());
    quickthorn_api::ConnectionAttemptSnapshot {
        attempt,
        generation: terminal.generation,
        registry_generation,
        stage: to_api_attempt_stage(terminal.stage),
        endpoint: to_api_attempt_endpoint(&terminal.endpoint),
        action: to_api_attempt_action(terminal.action),
        pending: None,
        terminal: Some(quickthorn_api::TerminalConnectionAttemptInfo {
            stage: to_api_attempt_stage(terminal.stage),
            connection: to_api_connection_outcome(terminal.connection),
            open: to_api_attempt_open(terminal.open),
            save: terminal
                .save
                .map(|outcome| to_api_save_outcome(workspace, save_nickname.as_deref(), outcome)),
            keychain: terminal.keychain.map(to_api_keychain_outcome),
            folder: terminal
                .folder
                .map(|folder| quickthorn_api::ConnectionAttemptFolderInfo {
                    location: safe_display_text(&folder.location),
                    root: safe_display_text(&folder.root),
                    unavailable: folder.access.err().map(|reason| safe_display_text(&reason)),
                }),
        }),
    }
}

fn to_api_attempt_stage(stage: ConnectionAttemptStage) -> quickthorn_api::ConnectionAttemptStage {
    use quickthorn_api::ConnectionAttemptStage as Wire;
    match stage {
        ConnectionAttemptStage::Validating => Wire::Validating,
        ConnectionAttemptStage::VerifyingHost => Wire::VerifyingHost,
        ConnectionAttemptStage::CredentialsRequired => Wire::CredentialsRequired,
        ConnectionAttemptStage::Authenticating => Wire::Authenticating,
        ConnectionAttemptStage::AwaitingOs => Wire::AwaitingOs,
        ConnectionAttemptStage::LocatingMount => Wire::LocatingMount,
        ConnectionAttemptStage::Opening => Wire::Opening,
        ConnectionAttemptStage::Finished => Wire::Finished,
    }
}

fn to_api_attempt_action(
    action: ConnectionAttemptAction,
) -> quickthorn_api::ConnectionAttemptAction {
    match action {
        ConnectionAttemptAction::ConnectAndOpen => {
            quickthorn_api::ConnectionAttemptAction::ConnectAndOpen
        }
        ConnectionAttemptAction::SaveOnly => quickthorn_api::ConnectionAttemptAction::SaveOnly,
    }
}

fn to_api_attempt_open(open: ConnectionAttemptOpen) -> quickthorn_api::ConnectionAttemptOpen {
    match open {
        ConnectionAttemptOpen::NotRequested => quickthorn_api::ConnectionAttemptOpen::NotRequested,
        ConnectionAttemptOpen::Navigated => quickthorn_api::ConnectionAttemptOpen::Navigated,
        ConnectionAttemptOpen::IntentStale => quickthorn_api::ConnectionAttemptOpen::IntentStale,
        ConnectionAttemptOpen::NotConnected => quickthorn_api::ConnectionAttemptOpen::NotConnected,
    }
}

/// The endpoint half of an attempt snapshot.
///
/// Secret-free by construction — [`ConnectionEndpoint`] has no credential field
/// at all — and every string is sanitized here for the same reason an error
/// message is: the values came off the wire from a caller, so a URL user-info
/// smuggled into a host or a start folder must not round-trip back out as
/// display text.
fn to_api_attempt_endpoint(
    endpoint: &ConnectionEndpoint,
) -> quickthorn_api::ConnectionEndpointInfo {
    quickthorn_api::ConnectionEndpointInfo {
        transport: endpoint
            .kind
            .connection_kind()
            .fields(Some(&endpoint.remote_root)),
        kind: match endpoint.kind {
            ConnectionAttemptKind::Transfer(p) => match p.kind() {
                ApiConnectionKind::Ftp => quickthorn_api::ConnectionAttemptKind::Ftp,
                ApiConnectionKind::Ftps => quickthorn_api::ConnectionAttemptKind::Ftps,
                _ => quickthorn_api::ConnectionAttemptKind::WebDav,
            },
            ConnectionAttemptKind::Sftp => quickthorn_api::ConnectionAttemptKind::Sftp,
            ConnectionAttemptKind::Smb => quickthorn_api::ConnectionAttemptKind::Smb,
        },
        host: safe_display_text(&endpoint.host),
        port: endpoint.port,
        username: safe_display_text(&endpoint.username),
        remote_root: non_empty_display(&endpoint.remote_root),
        share: non_empty_display(&endpoint.share),
    }
}

pub(crate) fn to_api_connection_outcome(
    connection: std::result::Result<String, ConnectionAttemptFailure>,
) -> quickthorn_api::ConnectionOutcome {
    match connection {
        Ok(location) => quickthorn_api::ConnectionOutcome::Connected {
            location: safe_display_text(&location),
        },
        Err(failure) => quickthorn_api::ConnectionOutcome::Failed {
            failure: to_api_attempt_failure_kind(&failure),
            host_key: to_api_attempt_host_key(&failure),
            reason: safe_display_text(&attempt_failure_reason(&failure)),
        },
    }
}

fn to_api_attempt_failure_kind(
    failure: &ConnectionAttemptFailure,
) -> quickthorn_api::ConnectionAttemptFailureKind {
    use quickthorn_api::ConnectionAttemptFailureKind as Wire;
    match failure {
        ConnectionAttemptFailure::CredentialsRequired { .. } => Wire::CredentialsRequired,
        ConnectionAttemptFailure::Provider(_) => Wire::Provider,
        ConnectionAttemptFailure::ProviderTyped(err) => match err {
            quickthorn_vfs::VfsError::HostKeyUntrusted { .. } => Wire::HostKeyUntrusted,
            quickthorn_vfs::VfsError::HostKeyMismatch { .. } => Wire::HostKeyMismatch,
            _ => Wire::Provider,
        },
        ConnectionAttemptFailure::OsMount(_) => Wire::OsMount,
        ConnectionAttemptFailure::OsMountMissing { .. } => Wire::OsMountMissing,
        ConnectionAttemptFailure::AmbiguousMount { .. } => Wire::AmbiguousMount,
        ConnectionAttemptFailure::NotConnected => Wire::NotConnected,
        ConnectionAttemptFailure::Deadline => Wire::Deadline,
        ConnectionAttemptFailure::Cancelled => Wire::Cancelled,
    }
}

/// The presented host key a trust refusal carries, sanitized like every other
/// display string. `None` for every failure that is not a host-key decision.
fn to_api_attempt_host_key(
    failure: &ConnectionAttemptFailure,
) -> Option<quickthorn_api::PresentedHostKey> {
    let ConnectionAttemptFailure::ProviderTyped(err) = failure else {
        return None;
    };
    let (host, port, algorithm, fingerprint) = match err {
        quickthorn_vfs::VfsError::HostKeyUntrusted {
            host,
            port,
            algorithm,
            fingerprint,
        }
        | quickthorn_vfs::VfsError::HostKeyMismatch {
            host,
            port,
            algorithm,
            fingerprint,
        } => (host, port, algorithm, fingerprint),
        _ => return None,
    };
    Some(quickthorn_api::PresentedHostKey {
        host: safe_display_text(host),
        port: *port,
        algorithm: safe_display_text(algorithm),
        fingerprint: safe_display_text(fingerprint),
    })
}

/// The human-readable half of a typed connect failure.
///
/// Rendered from the failure's own data, never from a stored message that could
/// contain a credential: a `CredentialsRequired` failure names the account, and
/// a provider failure carries only its own reason text (sanitized by the
/// caller). A provider's `VfsError` is rendered through `Debug` because
/// `VfsError` has no `Display` — its fields are hosts, paths and op names, and
/// the result still passes through [`safe_display_text`].
fn attempt_failure_reason(failure: &ConnectionAttemptFailure) -> String {
    match failure {
        ConnectionAttemptFailure::CredentialsRequired { account } => {
            format!("no credential for {account}")
        }
        ConnectionAttemptFailure::Provider(message) => message.clone(),
        ConnectionAttemptFailure::ProviderTyped(quickthorn_vfs::VfsError::HostKeyUntrusted {
            host,
            port,
            ..
        }) => format!("the SSH host key for {host}:{port} is not trusted yet"),
        ConnectionAttemptFailure::ProviderTyped(quickthorn_vfs::VfsError::HostKeyMismatch {
            host,
            port,
            ..
        }) => format!("the SSH host key for {host}:{port} changed relative to known_hosts"),
        // A plain provider message is shown as written, not as a debug dump
        // (`Other { message: ".." }`): a host that does not answer is now the
        // first thing a connect can report (review 2026-11-19, NW10).
        ConnectionAttemptFailure::ProviderTyped(quickthorn_vfs::VfsError::Other { message }) => {
            message.clone()
        }
        ConnectionAttemptFailure::ProviderTyped(err) => format!("{err:?}"),
        ConnectionAttemptFailure::OsMount(message) => message.clone(),
        ConnectionAttemptFailure::OsMountMissing { host, share, .. } => {
            format!("the OS mount of {host}/{share} finished without a matching location")
        }
        ConnectionAttemptFailure::AmbiguousMount { host, share, .. } => {
            format!("more than one mount matches {host}/{share}")
        }
        ConnectionAttemptFailure::NotConnected => {
            "the connection attempt never tried to connect".to_owned()
        }
        ConnectionAttemptFailure::Deadline => {
            "the connection attempt did not finish within its deadline".to_owned()
        }
        ConnectionAttemptFailure::Cancelled => {
            "the connection attempt was cancelled before it finished".to_owned()
        }
    }
}

/// The shortcut-persistence half of a settled attempt.
///
/// The store's success text is a fixed marker (`"saved"`), not the record, so
/// the persisted stable id is read back by the nickname the attempt asked to
/// save — the group-2 carry-over that an id minted by a save must be
/// observable. A store that cannot answer reports `Saved { id: None }` — an
/// explicit "saved, address unknown" — rather than a fabricated empty id that
/// would send a frontend to `Query::ConnectionRecord { id: "" }`.
fn to_api_save_outcome(
    workspace: &Workspace,
    nickname: Option<&str>,
    save: std::result::Result<String, String>,
) -> quickthorn_api::SaveOutcome {
    match save {
        Ok(_) => quickthorn_api::SaveOutcome::Saved {
            id: nickname.and_then(|nickname| workspace.saved_shortcut_id(nickname)),
        },
        Err(reason) => quickthorn_api::SaveOutcome::Failed {
            reason: safe_display_text(&reason),
        },
    }
}

fn to_api_keychain_outcome(
    keychain: std::result::Result<(), String>,
) -> quickthorn_api::KeychainOutcome {
    match keychain {
        Ok(()) => quickthorn_api::KeychainOutcome::Stored,
        Err(reason) => quickthorn_api::KeychainOutcome::Failed {
            reason: safe_display_text(&reason),
        },
    }
}

/// Sanitize one display string, dropping it when nothing usable remains.
fn non_empty_display(raw: &str) -> Option<String> {
    let sanitized = safe_display_text(raw);
    if sanitized.trim().is_empty() {
        None
    } else {
        Some(sanitized)
    }
}

/// The one sanitizer every attempt-originated display string goes through.
fn safe_display_text(raw: &str) -> String {
    crate::error::sanitize_display_text(raw)
}

/// Build the [`TabHistory`] answer for `Query::TabHistory` — the active
/// tab of the active pane's back/forward stacks as `VPathRepr` lists
/// (ADR-0002: paths only, never listings).
fn tab_history_snapshot(workspace: &Workspace) -> TabHistory {
    let history = workspace.column(workspace.active_side()).active().history();
    TabHistory {
        back: history.back().to_vec(),
        forward: history.forward().to_vec(),
    }
}

/// Build the [`QueryResult::CursorPath`] answer: the active pane's active
/// tab's cursor entry, joined into a full path exactly as
/// [`crate::workspace::Workspace::cursor_path`] computes it for
/// `file.copy_path`'s own dispatch — the query and the command agree on the
/// same path because they share this one computation, not two independent
/// ones. `None` (not an empty [`VPathRepr`]) when there is no cursor entry —
/// [`CoreError::NothingChosen`] from the shared helper collapses to absence
/// here rather than propagating as a query error, since "no entry" is a
/// legitimate answer for a read, unlike for the command that must decide
/// whether to act.
fn cursor_path_snapshot(workspace: &Workspace) -> Option<VPathRepr> {
    workspace
        .cursor_path()
        .ok()
        .map(|path| VPathRepr::from(path.display()))
}

/// Map a wire [`JobSubmission`] onto the engine's [`quickthorn_ops::JobRequest`].
///
/// The only real work is the path type: the wire carries [`VPathRepr`]
/// (an opaque string, because a socket cannot carry a `VPath`) and the engine
/// takes parsed [`VPath`]s. A path that does not parse fails here — with the
/// same typed [`CoreError::Path`] `Command::Navigate` raises — which is
/// before the job is queued, so a bad submission leaves nothing behind in the
/// queue to explain.
fn to_job_request(submission: JobSubmission) -> Result<quickthorn_ops::JobRequest> {
    use quickthorn_ops::JobRequest;

    let moving = matches!(&submission, JobSubmission::Move { .. });
    match submission {
        JobSubmission::Copy {
            sources,
            destination,
            ..
        }
        | JobSubmission::Move {
            sources,
            destination,
            ..
        } => to_transfer_request(&sources, &destination, moving),
        JobSubmission::Pack {
            sources,
            destination,
            ..
        } => Ok(JobRequest::Pack {
            sources: to_vpaths(&sources)?,
            destination: VPath::parse(destination.as_str())?,
        }),
        JobSubmission::Unpack {
            sources,
            destination,
            each_to_separate_subdir,
            preserve_paths,
            filter,
            ..
        } => to_unpack_request(
            &sources,
            &destination,
            each_to_separate_subdir,
            preserve_paths,
            filter,
        ),
        JobSubmission::TestArchive { sources } => Ok(JobRequest::TestArchive {
            sources: to_vpaths(&sources)?,
        }),
        // The read-only policy travels on the spec: see `read_only_policy`.
        JobSubmission::Delete {
            targets, recursive, ..
        } => Ok(JobRequest::Delete {
            targets: to_vpaths(&targets)?,
            recursive,
        }),
        JobSubmission::CopyTo { source, target, .. } => Ok(JobRequest::CopyTo {
            source: VPath::parse(source.as_str())?,
            target: VPath::parse(target.as_str())?,
        }),
        JobSubmission::MoveTo { source, target, .. } => Ok(JobRequest::MoveTo {
            source: VPath::parse(source.as_str())?,
            target: VPath::parse(target.as_str())?,
        }),
        JobSubmission::Trash { targets } => Ok(JobRequest::Trash {
            targets: to_vpaths(&targets)?,
        }),
        JobSubmission::Rename { from, to } => Ok(JobRequest::Rename {
            from: VPath::parse(from.as_str())?,
            to: VPath::parse(to.as_str())?,
        }),
        JobSubmission::Mkdir { path } => Ok(JobRequest::Mkdir {
            path: VPath::parse(path.as_str())?,
        }),
        JobSubmission::CreateLinks {
            targets,
            destination,
            args,
        } => crate::links::request(
            targets
                .iter()
                .map(|p| VPath::parse(p.as_str()))
                .collect::<std::result::Result<Vec<_>, _>>()?,
            VPath::parse(destination.as_str())?,
            &args,
        ),
        JobSubmission::CreateFile { path } => Ok(JobRequest::CreateFile {
            path: VPath::parse(path.as_str())?,
        }),
    }
}

fn to_transfer_request(
    sources: &[VPathRepr],
    destination: &VPathRepr,
    moving: bool,
) -> Result<quickthorn_ops::JobRequest> {
    let sources = to_vpaths(sources)?;
    let destination = VPath::parse(destination.as_str())?;
    if moving {
        Ok(quickthorn_ops::JobRequest::Move {
            sources,
            destination,
        })
    } else {
        Ok(quickthorn_ops::JobRequest::Copy {
            sources,
            destination,
        })
    }
}

fn to_unpack_request(
    sources: &[VPathRepr],
    destination: &VPathRepr,
    each_to_separate_subdir: bool,
    preserve_paths: bool,
    filter: Option<String>,
) -> Result<quickthorn_ops::JobRequest> {
    Ok(quickthorn_ops::JobRequest::Unpack {
        sources: to_vpaths(sources)?,
        destination: VPath::parse(destination.as_str())?,
        each_to_separate_subdir,
        preserve_paths,
        filter,
    })
}

pub(crate) fn to_api_filter_counts(
    counts: quickthorn_ops::FilterCounts,
) -> quickthorn_api::FilterCounts {
    quickthorn_api::FilterCounts {
        files_excluded: counts.files_excluded,
        folders_pruned: counts.folders_pruned,
        folders_not_created: counts.folders_not_created,
    }
}

/// Parse every path in a submission's list, failing on the first bad one.
fn to_vpaths(paths: &[VPathRepr]) -> Result<Vec<VPath>> {
    paths
        .iter()
        .map(|path| VPath::parse(path.as_str()).map_err(CoreError::from))
        .collect()
}

/// Map the engine's [`quickthorn_ops::JobSummary`] onto the wire's [`JobInfo`] —
/// the answer to `Query::Jobs`/`Query::Job`.
///
/// Field for field, with three type changes and nothing else: `verb` is a
/// `&'static str` in the engine (a label it owns) and an owned `String` on the
/// wire (which cannot borrow), `parked_on` becomes [`JobConflict`] — see
/// [`to_api_job_conflict`] — and `finish_time` becomes milliseconds since the
/// Unix epoch — see [`to_api_finish_time`].
fn to_api_job_info(
    summary: &quickthorn_ops::JobSummary,
    engine: &quickthorn_ops::Engine,
) -> JobInfo {
    let elevated = summary.parked_failure.as_ref().map(|f| {
        let index = match f.identity {
            quickthorn_ops::FailureIdentity::Item { index, .. } => index,
            quickthorn_ops::FailureIdentity::Scan { ordinal } => ordinal,
        };
        crate::elevation::failure(engine, summary.id, index as u32, true, f.evidence.as_ref())
    });
    let mut decisions = summary.decisions.clone();
    if let Some(quickthorn_api::ParkedDecisions::Failure(options)) = &mut decisions {
        options.retry_elevated = elevated.as_ref().map(|f| f.eligibility.clone());
    }
    JobInfo {
        elevation: if summary.verb == "retry-elevated" {
            crate::elevation::audit(engine, summary.id, 0, MAX_ROW_WINDOW_LEN).ok()
        } else {
            None
        },
        transfer: matches!(summary.verb, "copy" | "move").then(|| {
            quickthorn_api::TransferSummary {
                filter: summary.transfer_options.filter.as_ref().map(|filter| {
                    quickthorn_api::TransferFilter {
                        include: filter.include.clone(),
                        exclude_files: filter.exclude_files.clone(),
                        exclude_folders: filter.exclude_folders.clone(),
                        match_case: filter.match_case,
                    }
                }),
                filter_matched_nothing: summary.filter_matched_nothing,
                progress: quickthorn_api::TransferCounts {
                    filter_counts: summary.filter_counts.map(to_api_filter_counts),
                    source_folders_kept: summary.source_folders_kept,
                    verified_files: summary.verified_files,
                    verify_failed_files: summary.verify_failed_files,
                },
            }
        }),
        id: summary.id,
        verb: summary.verb.to_owned(),
        state: summary.state,
        progress: to_api_job_progress(summary.progress),
        generation: summary.generation,
        failure_count: summary.failure_count,
        skipped: summary.skipped,
        parked_on: summary.parked_on.as_ref().map(to_api_job_conflict),
        parked_failure: summary
            .parked_failure
            .as_ref()
            .map(|failure| quickthorn_api::JobFailure {
                elevation: elevated,
                kind: failure
                    .trash_failure
                    .map(to_api_trash_failure_kind)
                    .or_else(|| {
                        failure
                            .verification_error()
                            .as_ref()
                            .and_then(to_api_item_failure_kind)
                    }),
                source: failure.source.clone().map(VPathRepr::from),
                target: VPathRepr::from(failure.target.clone()),
                reason: failure.reason.clone(),
                origin: match failure.identity {
                    quickthorn_ops::FailureIdentity::Scan { .. } => {
                        quickthorn_api::FailureOrigin::Scan
                    }
                    quickthorn_ops::FailureIdentity::Item { .. } => {
                        quickthorn_api::FailureOrigin::Item
                    }
                },
            }),
        decisions,
        pending_failure_count: summary.pending_failure_count,
        awaiting_resume: summary.awaiting_resume,
        finish_time: to_api_finish_time(summary.finish_time),
        recreated_parents: summary.recreated_parents.clone(),
        kind: Some(summary.kind),
        source: summary.source.clone(),
        destination: summary.destination.clone(),
        retry_of: summary.retry_of,
        retried_as: summary.retried_as,
        retry: Some(summary.retry),
    }
}

/// Map an engine [`std::time::SystemTime`] finish moment onto the wire's
/// milliseconds-since-epoch — `None` stays `None` (not yet terminal, or a
/// recovered/legacy job with no real finish moment; see
/// `quickthorn_ops::JobRecord::finish_time`'s own docs), never a fabricated `0`.
///
/// `duration_since(UNIX_EPOCH)` only errs for a time before the epoch, which
/// a real wall clock never reports; `.ok()` folds that theoretical case into
/// `None` rather than panicking (this crate denies panics on a mapping path
/// like every other). `as_millis()` returns `u128`; a real timestamp never
/// approaches `u64::MAX` milliseconds (that's several hundred million
/// years), so the truncating `as u64` here is exact in practice, not a
/// silent wrap.
fn to_api_finish_time(finish_time: Option<std::time::SystemTime>) -> Option<u64> {
    finish_time
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

/// The same four counters, on the wire's own struct.
fn to_api_job_progress(progress: quickthorn_ops::Progress) -> JobProgress {
    JobProgress {
        items_done: progress.items_done,
        items_total: progress.items_total,
        bytes_done: progress.bytes_done,
        bytes_total: progress.bytes_total,
        bytes_skipped: progress.bytes_skipped,
    }
}

/// Map the engine's [`quickthorn_ops::ParkedConflict`] onto the wire's [`JobConflict`].
///
/// Keep the legacy directory/size fields while mapping the bounded captured
/// facts. This performs no provider work; symlink and directory sizes are not
/// regular-file payload sizes, and old records have no incoming/time facts.
fn to_api_job_conflict(parked: &quickthorn_ops::ParkedConflict) -> JobConflict {
    JobConflict {
        source: parked.source.as_deref().map(VPathRepr::from),
        target: VPathRepr::from(parked.target.as_str()),
        existing_is_dir: matches!(parked.collision.existing, FileType::Dir),
        existing_size: parked.collision.size,
        incoming: parked.collision.incoming.as_deref().cloned(),
        existing: parked.collision.observed.as_deref().cloned(),
    }
}

/// Map the engine's [`quickthorn_ops::FailureWindow`] onto the wire's
/// [`JobErrorWindow`] — the bounded answer to `Query::JobErrors`, with `total`
/// carried beside the window rather than derived from it (ADR-0002).
fn to_api_job_error_window(
    window: &quickthorn_ops::FailureWindow,
    engine: &quickthorn_ops::Engine,
    job: quickthorn_api::JobId,
    offset: u64,
) -> JobErrorWindow {
    JobErrorWindow {
        errors: window
            .failures
            .iter()
            .enumerate()
            .map(|(i, failure)| {
                let mut item = to_api_job_error(failure);
                if let Ok(index) = u32::try_from(offset.saturating_add(i as u64)) {
                    item.elevation = Some(crate::elevation::failure(
                        engine,
                        job,
                        index,
                        false,
                        failure.evidence.as_ref(),
                    ));
                }
                item
            })
            .collect(),
        total: window.total,
    }
}

/// One recorded failure, on the wire.
///
/// Every failure has display text. Verification failures also have a typed kind.
fn to_api_job_error(failure: &quickthorn_ops::ItemFailure) -> JobError {
    JobError {
        elevation: None,
        kind: failure
            .trash_failure
            .map(to_api_trash_failure_kind)
            .or_else(|| to_api_item_failure_kind(&failure.error)),
        path: VPathRepr::from(failure.path.as_str()),
        reason: failure.error.to_string(),
    }
}

fn to_api_trash_failure_kind(
    kind: quickthorn_ops::TrashItemFailureKind,
) -> quickthorn_api::ItemFailureKind {
    match kind {
        quickthorn_ops::TrashItemFailureKind::MissingOrSpent => {
            quickthorn_api::ItemFailureKind::MissingOrSpent
        }
        quickthorn_ops::TrashItemFailureKind::CrossVolume => {
            quickthorn_api::ItemFailureKind::CrossVolume
        }
        quickthorn_ops::TrashItemFailureKind::OriginalVolumeUnavailable => {
            quickthorn_api::ItemFailureKind::OriginalVolumeUnavailable
        }
        quickthorn_ops::TrashItemFailureKind::Refused => quickthorn_api::ItemFailureKind::Refused,
    }
}

fn to_api_item_failure_kind(
    error: &quickthorn_vfs::VfsError,
) -> Option<quickthorn_api::ItemFailureKind> {
    use quickthorn_api::ItemFailureKind;
    use quickthorn_vfs::VfsError;
    match error {
        VfsError::PrivilegeRequired { .. } => Some(ItemFailureKind::PrivilegeRequired),
        VfsError::StaleLink { .. } => Some(ItemFailureKind::StaleLink),
        VfsError::CrossDevice { .. } => Some(ItemFailureKind::CrossVolume),
        VfsError::NotRegularFile { .. } | VfsError::NotADirectory { .. } => {
            Some(ItemFailureKind::KindMismatch)
        }
        VfsError::Unsupported { op }
            if op.starts_with("create_link") || *op == "create_junction" =>
        {
            Some(ItemFailureKind::LinkUnsupported)
        }
        quickthorn_vfs::VfsError::VerifyMismatch { .. } => {
            Some(quickthorn_api::ItemFailureKind::VerifyMismatch)
        }
        quickthorn_vfs::VfsError::VerifyUnreadable { .. } => {
            Some(quickthorn_api::ItemFailureKind::VerifyUnreadable)
        }
        _ => None,
    }
}

// --------------------------------------------------------- observation ---
// Task 3.1 (`workspace-operations-redesign`): map `quickthorn_ops`'s queue/
// observation/file-outcome types onto their `quickthorn-api` wire mirrors. Every
// function here is a pure, faithful field-by-field projection — no new
// facts invented, none dropped — mirroring `to_api_job_info`/
// `to_api_job_error_window` just above.

fn to_ops_queue_view(view: ApiQueueView) -> quickthorn_ops::QueueView {
    match view {
        ApiQueueView::Active => quickthorn_ops::QueueView::Active,
        ApiQueueView::History => quickthorn_ops::QueueView::History,
    }
}

fn to_api_queue_window(
    window: &quickthorn_ops::QueueWindow,
    engine: &quickthorn_ops::Engine,
) -> ApiQueueWindow {
    ApiQueueWindow {
        jobs: window
            .jobs
            .iter()
            .map(|summary| to_api_job_info(summary, engine))
            .collect(),
        total: window.total,
        order_generation: window.order_generation,
        counts: window.counts,
    }
}

fn to_api_queue_state_counts(counts: &quickthorn_ops::QueueStateCounts) -> ApiQueueStateCounts {
    ApiQueueStateCounts {
        queued: counts.queued,
        running: counts.running,
        paused: counts.paused,
        awaiting_decision: counts.awaiting_decision,
        completed: counts.completed,
        completed_with_errors: counts.completed_with_errors,
        failed: counts.failed,
        cancelled: counts.cancelled,
    }
}

fn to_api_queue_summary(summary: &quickthorn_ops::QueueSummary) -> ApiQueueSummary {
    ApiQueueSummary {
        counts: to_api_queue_state_counts(&summary.counts),
        active_total: summary.active_total,
        history_total: summary.history_total,
        featured: summary.featured.clone(),
        unreviewed_issue_total: summary.unreviewed_issue_total,
        order_generation: summary.order_generation,
    }
}

fn to_api_source_summary(summary: &quickthorn_ops::SourceSummary) -> ApiSourceSummary {
    ApiSourceSummary {
        count: summary.count,
        representative: VPathRepr::from(summary.representative.as_str()),
    }
}

/// Map the engine's [`quickthorn_ops::RouteSummary`] onto the wire's
/// [`ApiRouteSummary`]. Paths become [`VPathRepr`] exactly like every other
/// typed path this module maps — see [`ApiRouteSummary`]'s own doc comment
/// for why this carries no credential regardless of provider.
fn to_api_route_summary(route: &quickthorn_ops::RouteSummary) -> ApiRouteSummary {
    match route {
        quickthorn_ops::RouteSummary::Transfer {
            sources,
            destination,
        } => ApiRouteSummary::Transfer {
            sources: to_api_source_summary(sources),
            destination: VPathRepr::from(destination.as_str()),
        },
        quickthorn_ops::RouteSummary::Rename { from, to } => ApiRouteSummary::Rename {
            from: VPathRepr::from(from.as_str()),
            to: VPathRepr::from(to.as_str()),
        },
        quickthorn_ops::RouteSummary::MultiRename {
            pairs,
            representative_to,
        } => ApiRouteSummary::MultiRename {
            pairs: to_api_source_summary(pairs),
            representative_to: VPathRepr::from(representative_to.as_str()),
        },
        quickthorn_ops::RouteSummary::Remove { targets } => ApiRouteSummary::Remove {
            targets: to_api_source_summary(targets),
        },
        quickthorn_ops::RouteSummary::Modify { targets } => ApiRouteSummary::Modify {
            targets: to_api_source_summary(targets),
        },
        quickthorn_ops::RouteSummary::Create { path } => ApiRouteSummary::Create {
            path: VPathRepr::from(path.as_str()),
        },
        quickthorn_ops::RouteSummary::Undo { source_job } => ApiRouteSummary::Undo {
            source_job: *source_job,
        },
        quickthorn_ops::RouteSummary::Redo { source_job } => ApiRouteSummary::Redo {
            source_job: *source_job,
        },
    }
}

fn to_api_phase(phase: quickthorn_ops::Phase) -> ApiPhase {
    match phase {
        quickthorn_ops::Phase::AwaitingApproval => ApiPhase::AwaitingApproval,
        quickthorn_ops::Phase::Preparing => ApiPhase::Preparing,
        quickthorn_ops::Phase::Transferring => ApiPhase::Transferring,
        quickthorn_ops::Phase::Finalizing => ApiPhase::Finalizing,
        quickthorn_ops::Phase::Settled => ApiPhase::Settled,
    }
}

fn to_api_work_unit(unit: quickthorn_ops::WorkUnit) -> ApiWorkUnit {
    match unit {
        quickthorn_ops::WorkUnit::Bytes => ApiWorkUnit::Bytes,
        quickthorn_ops::WorkUnit::Items => ApiWorkUnit::Items,
    }
}

fn to_api_work_total(total: quickthorn_ops::WorkTotal) -> ApiWorkTotal {
    match total {
        quickthorn_ops::WorkTotal::Known(n) => ApiWorkTotal::Known(n),
        quickthorn_ops::WorkTotal::Unknown => ApiWorkTotal::Unknown,
    }
}

fn to_api_current_item(item: &quickthorn_ops::CurrentItem) -> ApiCurrentItem {
    ApiCurrentItem {
        verification: item.verification.map(to_api_verification_progress),
        path: VPathRepr::from(item.path.as_str()),
        total: to_api_work_total(item.total),
        transferred: to_api_work_total(item.transferred),
    }
}

fn to_api_verification_progress(
    progress: quickthorn_ops::VerificationProgress,
) -> quickthorn_api::VerificationProgress {
    quickthorn_api::VerificationProgress {
        bytes_read: progress.bytes_read,
        total_bytes: progress.total_bytes,
    }
}

fn to_api_file_outcomes(outcomes: quickthorn_ops::FileOutcomes) -> ApiFileOutcomes {
    ApiFileOutcomes {
        succeeded: outcomes.succeeded,
        skipped: outcomes.skipped,
        failed: outcomes.failed,
        pending: outcomes.pending,
        split_known: outcomes.split_known,
    }
}

/// `std::time::Duration` does not cross the wire (see [`ApiElapsedTime`]'s
/// doc comment) — converted to whole milliseconds, saturating rather than
/// panicking on the (astronomically unreachable, but this crate denies
/// panics regardless) overflow of `u128` into `u64`.
fn duration_as_ms(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn to_api_elapsed_time(elapsed: quickthorn_ops::ElapsedTime) -> ApiElapsedTime {
    match elapsed {
        quickthorn_ops::ElapsedTime::Unavailable => ApiElapsedTime::Unavailable,
        quickthorn_ops::ElapsedTime::Known(duration) => {
            ApiElapsedTime::KnownMs(duration_as_ms(duration))
        }
    }
}

fn to_api_timing(timing: quickthorn_ops::Timing) -> ApiTiming {
    ApiTiming {
        elapsed: to_api_elapsed_time(timing.elapsed),
        rate_bytes_per_sec: timing.rate_bytes_per_sec,
        rate_files_per_sec: timing.rate_files_per_sec,
        eta_ms: timing.eta.map(duration_as_ms),
    }
}

/// Map the engine's [`quickthorn_ops::Observation`] onto the wire's
/// [`ApiObservation`] — the bounded answer to `Query::TransferDetail`.
fn to_api_observation(
    observation: &quickthorn_ops::Observation,
    archive_test: Option<quickthorn_ops::ArchiveTestSummary>,
) -> ApiObservation {
    ApiObservation {
        archive_test: archive_test.map(to_api_archive_test),
        transfer: observation
            .is_copy_or_move
            .then(|| quickthorn_api::TransferCounts {
                filter_counts: observation.filter_counts.map(to_api_filter_counts),
                source_folders_kept: observation.source_folders_kept,
                verified_files: observation.verified_files,
                verify_failed_files: observation.verify_failed_files,
            }),
        job_speed_limit: observation.job_speed_limit,
        global_speed_limit: observation.global_speed_limit,
        effective_speed_limit: observation.effective_speed_limit,
        waiting_for_speed_limit: observation
            .is_copy_or_move
            .then_some(observation.waiting_for_speed_limit),
        route: to_api_route_summary(&observation.route),
        phase: to_api_phase(observation.phase),
        unit: to_api_work_unit(observation.unit),
        total: to_api_work_total(observation.total),
        current_item: observation.current_item.as_ref().map(to_api_current_item),
        file_outcomes: to_api_file_outcomes(observation.file_outcomes),
        timing: to_api_timing(observation.timing),
        waiting: observation
            .waiting
            .as_ref()
            .map(to_api_provider_recovery_ref),
        generation: observation.generation,
    }
}

fn to_api_archive_test(
    summary: quickthorn_ops::ArchiveTestSummary,
) -> quickthorn_api::ArchiveTestSummary {
    use quickthorn_api::ArchiveTestFailureKind as Wire;
    use quickthorn_vfs::ArchiveVerifyFailure as Vfs;

    quickthorn_api::ArchiveTestSummary {
        checked: summary.checked,
        ok: summary.ok,
        overflow: summary.overflow,
        failures: summary
            .failures
            .into_iter()
            .map(|entry| quickthorn_api::ArchiveTestFailure {
                archive: entry.archive,
                member: entry.member,
                failure: match entry.failure {
                    Vfs::Corrupt(reason) => Wire::Corrupt(reason),
                    Vfs::Encrypted => Wire::Encrypted,
                    Vfs::Unsupported(reason) => Wire::Unsupported(reason),
                    Vfs::Unreadable(reason) => Wire::Unreadable(reason),
                },
            })
            .collect(),
    }
}

/// Map the VFS's [`quickthorn_vfs::ProviderRecoveryRef`] onto the wire's
/// [`quickthorn_api::ProviderRecoveryRef`] — task 3.5, `workspace-network-recovery`.
fn to_api_provider_recovery_ref(
    recovery: &quickthorn_vfs::ProviderRecoveryRef,
) -> quickthorn_api::ProviderRecoveryRef {
    quickthorn_api::ProviderRecoveryRef {
        attempt_id: recovery.attempt_id,
        generation: recovery.generation,
        stage: match recovery.stage {
            quickthorn_vfs::ProviderRecoveryStage::Reconnecting => {
                quickthorn_api::ProviderRecoveryStage::Reconnecting
            }
            quickthorn_vfs::ProviderRecoveryStage::Waiting => {
                quickthorn_api::ProviderRecoveryStage::Waiting
            }
        },
        next_retry_in_ms: recovery.next_retry_in.map(duration_as_ms),
    }
}

fn to_api_file_outcome_result(result: quickthorn_ops::FileOutcomeResult) -> ApiFileOutcomeResult {
    match result {
        quickthorn_ops::FileOutcomeResult::Succeeded => ApiFileOutcomeResult::Succeeded,
        quickthorn_ops::FileOutcomeResult::Verified => ApiFileOutcomeResult::Verified,
        quickthorn_ops::FileOutcomeResult::Skipped => ApiFileOutcomeResult::Skipped,
        quickthorn_ops::FileOutcomeResult::SkippedEncrypted => {
            ApiFileOutcomeResult::SkippedEncrypted
        }
        quickthorn_ops::FileOutcomeResult::Failed => ApiFileOutcomeResult::Failed,
        quickthorn_ops::FileOutcomeResult::VerifyFailed => ApiFileOutcomeResult::VerifyFailed,
    }
}

fn to_api_file_outcome_row(row: &quickthorn_ops::FileOutcomeRow) -> ApiFileOutcomeRow {
    match row {
        quickthorn_ops::FileOutcomeRow::Pending { path, total } => ApiFileOutcomeRow::Pending {
            path: VPathRepr::from(path.as_str()),
            total: to_api_work_total(*total),
        },
        quickthorn_ops::FileOutcomeRow::Settled {
            path,
            result,
            transferred,
            total,
        } => ApiFileOutcomeRow::Settled {
            path: VPathRepr::from(path.as_str()),
            result: to_api_file_outcome_result(*result),
            transferred: to_api_work_total(*transferred),
            total: to_api_work_total(*total),
        },
        quickthorn_ops::FileOutcomeRow::Verifying { path, readback } => {
            ApiFileOutcomeRow::Verifying {
                path: VPathRepr::from(path.as_str()),
                readback: to_api_verification_progress(*readback),
            }
        }
        quickthorn_ops::FileOutcomeRow::Expired => ApiFileOutcomeRow::Expired,
    }
}

/// Map the engine's [`quickthorn_ops::FileOutcomeWindow`] onto the wire's
/// [`ApiFileOutcomeWindow`] — the bounded answer to
/// `Query::FileOutcomeWindow`.
fn to_api_file_outcome_window(window: &quickthorn_ops::FileOutcomeWindow) -> ApiFileOutcomeWindow {
    ApiFileOutcomeWindow {
        rows: window.rows.iter().map(to_api_file_outcome_row).collect(),
        total: window.total,
        retained_from: window.retained_from,
        generation: window.generation,
    }
}

/// Map a workspace [`TaggedEvent`] one-to-one onto the wire-level [`Event`].
///
/// Listing events keep the same `pane`/`tab` the tab-level pump attached — this
/// includes a completed `select.toggle_size` directory-size computation,
/// which lands its result in queryable state
/// (`crate::session::DirectorySizeHandle::apply`) and then emits an
/// ordinary `ListingUpdated` on that tab's session, exactly like any other
/// listing change (no separate wire event for it — see `WorkspaceEvent`'s
/// doc comment). Returns `Option`, not `Event`, so a future `WorkspaceEvent`
/// variant with no wire representation stays a deliberate `None` here
/// rather than forcing one onto the wire.
pub fn to_api_event(tagged: TaggedEvent) -> Option<Event> {
    match tagged {
        TaggedEvent::EditSessionsChanged { generation } => {
            Some(Event::EditSessionsChanged { generation })
        }
        TaggedEvent::FileColorsChanged { revision } => Some(Event::FileColorsChanged { revision }),
        TaggedEvent::CmdlineRunUpdated { run, generation } => {
            Some(Event::CmdlineRunUpdated { run, generation })
        }
        TaggedEvent::Listing {
            side,
            tab,
            event: WorkspaceEvent::Listing(update),
        } => Some(Event::ListingUpdated {
            pane: side,
            tab,
            generation: update.generation,
            total: update.total,
        }),
        TaggedEvent::Job { job, generation } => Some(Event::JobUpdated { job, generation }),
        TaggedEvent::LocationsChanged { generation } => {
            Some(Event::LocationsChanged { generation })
        }
        TaggedEvent::ConnectionAttemptsChanged { generation } => {
            Some(Event::ConnectionAttemptsChanged { generation })
        }
        TaggedEvent::RecoveryChanged { generation } => Some(Event::RecoveryChanged { generation }),
        TaggedEvent::DiffChanged { session } => Some(Event::DiffChanged { session }),
        TaggedEvent::SyncChanged { session } => Some(Event::SyncChanged { session }),
        TaggedEvent::ProjectPlacesChanged { pane, revision } => Some(Event::ProjectPlacesChanged {
            pane,
            revision: revision.to_string(),
        }),
        TaggedEvent::SpaceUsageChanged { generation } => {
            Some(Event::SpaceUsageChanged { generation })
        }
        TaggedEvent::FolderTreeChanged { view, generation } => {
            Some(Event::FolderTreeChanged { view, generation })
        }
        TaggedEvent::GitMarkersChanged { tab, generation } => {
            Some(Event::GitMarkersChanged { tab, generation })
        }
        TaggedEvent::EnrichmentChanged { tab, generation } => {
            Some(Event::EnrichmentChanged { tab, generation })
        }
        TaggedEvent::TrashUpdated {
            side,
            tab,
            generation,
        } => Some(Event::TrashUpdated {
            pane: side,
            tab,
            generation,
        }),
        TaggedEvent::FindUpdated {
            session,
            generation,
        } => Some(Event::FindUpdated {
            session,
            generation,
        }),
    }
}

#[cfg(test)]
mod dispatch_tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use quickthorn_api::{
        ApiErrorKind, Command, PaneSide, Query, QueryResult, SortDirection as ApiSortDirection,
        SortKey as ApiSortKey, TabId,
    };
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{MountTable, VPath};

    use super::*;
    use crate::workspace::commands::build_registry;

    /// NW10 (review 2026-11-19): an unreachable host is reported in plain
    /// words, not as a debug dump of the error value.
    #[test]
    fn a_plain_provider_failure_reads_as_its_message() {
        let failure = ConnectionAttemptFailure::ProviderTyped(quickthorn_vfs::VfsError::Other {
            message: "SFTP TCP/SSH connect failed: No such host is known.".to_owned(),
        });
        assert_eq!(
            attempt_failure_reason(&failure),
            "SFTP TCP/SSH connect failed: No such host is known."
        );
    }
    use crate::workspace::Workspace;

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

    fn attach_temp_hotlist_store(ws: &mut Workspace) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temp hotlist dir");
        ws.attach_hotlist_store(crate::HotlistStore::at(dir.path().join("hotlist.toml")))
            .expect("attach empty hotlist store");
        dir
    }

    fn list_window(tab: TabId, offset: u64, len: u32) -> Query {
        Query::ListWindow { tab, offset, len }
    }

    /// The shipped default keymap, for every test that needs SOME keymap in
    /// scope to call `handle_query` — most of these tests aren't about
    /// keymap resolution at all, so the shipped default (rather than a
    /// hand-built one) keeps them from having to care.
    fn test_keymap() -> Keymap {
        crate::keymap::default_keymap().expect("shipped default keymap must load")
    }

    fn expect_window(result: QueryResult) -> quickthorn_api::WindowResult {
        match result {
            QueryResult::Window(window) => window,
            other => panic!("expected QueryResult::Window, got {other:?}"),
        }
    }

    #[test]
    fn set_sort_command_really_drives_the_active_tabs_query_order() {
        // Names are alphabetically the OPPOSITE of their size order, so
        // name-asc (the default) and size-desc produce genuinely different
        // row orders — this is what makes the test able to detect a no-op
        // dispatch instead of accidentally passing either way.
        let vfs = FakeVfs::builder()
            .dir("/docs")
            .file("/docs/aaa_smallest.txt", 5)
            .file("/docs/mmm_medium.txt", 50)
            .file("/docs/zzz_largest.txt", 500)
            .build();
        let mut ws = workspace(vfs, "/docs", "/docs");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        let default_window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        let default_names: Vec<&str> = default_window
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(
            default_names,
            vec![
                "..",
                "aaa_smallest.txt",
                "mmm_medium.txt",
                "zzz_largest.txt"
            ],
            "test fixture assumption broken: unexpected default order"
        );

        handle_command(
            &mut ws,
            &registry,
            Command::SetSort {
                key: ApiSortKey::Size,
                direction: ApiSortDirection::Desc,
            },
        )
        .expect("SetSort dispatch should succeed");

        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        let names: Vec<&str> = window.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "..",
                "zzz_largest.txt",
                "mmm_medium.txt",
                "aaa_smallest.txt"
            ],
            "SetSort must actually re-order the active tab's live view, not no-op"
        );
        assert_eq!(window.total, 3);
    }

    #[test]
    fn set_filter_command_narrows_window_and_total() {
        let vfs = FakeVfs::builder()
            .dir("/docs")
            .file("/docs/matching.txt", 1)
            .file("/docs/skip.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/docs", "/docs");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        handle_command(
            &mut ws,
            &registry,
            Command::SetFilter {
                pattern: "match".into(),
            },
        )
        .expect("SetFilter dispatch should succeed");

        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            window.total, 1,
            "filtered total must reflect the narrowed view"
        );
        assert_eq!(
            window.rows.into_iter().map(|r| r.name).collect::<Vec<_>>(),
            vec!["..", "matching.txt"]
        );

        // Empty pattern clears the filter (engine semantic, documented at
        // the dispatch layer too) — the full view comes back.
        handle_command(
            &mut ws,
            &registry,
            Command::SetFilter {
                pattern: String::new(),
            },
        )
        .expect("empty SetFilter should clear, not error");
        let cleared = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(cleared.total, 2);
    }

    /// Task 3.3 / frontend-api spec "Typed command cancels a tab's
    /// listing": `Command::CancelListing` must reach the active pane's
    /// active tab's session and actually stop its enumeration — not merely
    /// answer `Ok`. The spec scenario's named precondition is a `Stalled`
    /// tab specifically, so this drives an injected `TestClock` past the
    /// (local) stall threshold and asserts the pre-cancel phase really is
    /// `Stalled`, not merely "still in flight" — afterwards,
    /// `Cancelled`/complete/no error, and the old fail-closed
    /// `CommandNotWired` error must be gone.
    ///
    /// Both initial tabs are opened (and awaited to completion) on an
    /// UN-hung path first, and the hang fault is scheduled only afterwards,
    /// then entered by navigating the active tab into it. `FakeVfs` fires
    /// every scheduled fault from inside one lock shared across the whole
    /// instance (see `quickthorn_testkit::fake_vfs::faults::before_call`), so a
    /// hang in effect blocks *every* op on that instance, not just the
    /// path it targets — starting both tabs against an already-hung `list`
    /// would deadlock the inactive tab's own enumeration against the active
    /// one's hang before this test ever got to dispatch anything.
    #[test]
    fn cancel_listing_command_cancels_the_active_tabs_enumeration() {
        use crate::clock::test_support::LocalTestClock;
        use crate::listing_deadline::{
            EnumerationPhase as CoreEnumerationPhase, ListingDeadlinePolicy,
        };
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::VfsProvider;

        let vfs = Arc::new(FakeVfs::builder().dir("/").dir("/slow").build());
        let mut table = MountTable::new();
        table.mount(
            VPath::from_segments(Vec::new()),
            Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>,
        );
        let clock = LocalTestClock::new();
        let mut ws = Workspace::new_with_clock(table, vp("/"), vp("/"), Arc::new(clock.clone()))
            .expect("workspace must open");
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
        assert_eq!(ws.active_side(), PaneSide::Left);

        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let (rule, gate) = FaultRule::hang(OpKind::List);
        vfs.schedule(rule.on_path(&vp("/slow")));

        handle_command(
            &mut ws,
            &registry,
            Command::Navigate {
                path: "/slow".into(),
            },
        )
        .expect("navigating into the hung directory must return without waiting on list()");

        assert!(
            gate.wait_until_entered(Duration::from_secs(2)),
            "the active tab's enumeration must enter the hung list"
        );

        // Drive the injected clock past the stall threshold so the tab
        // genuinely reaches `Stalled` — the spec scenario's named
        // precondition — rather than merely being in-flight/`Streaming`.
        clock.advance(ListingDeadlinePolicy::default().stall_after);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let phase = ws
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_phase();
            if phase == CoreEnumerationPhase::Stalled || Instant::now() >= deadline {
                assert_eq!(
                    phase,
                    CoreEnumerationPhase::Stalled,
                    "the active tab's enumeration must reach Stalled before cancelling"
                );
                break;
            }
            std::thread::yield_now();
        }

        let tab_id = ws.column(PaneSide::Left).active().id();

        let before = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert!(!before.complete, "the hung listing must still be in flight");
        assert_eq!(
            before.enumeration_phase,
            quickthorn_api::EnumerationPhase::Stalled
        );

        let result = handle_command(&mut ws, &registry, Command::CancelListing);
        assert!(
            result.is_ok(),
            "CancelListing must no longer fail closed with CommandNotWired: {result:?}"
        );

        let after = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            after.enumeration_phase,
            quickthorn_api::EnumerationPhase::Cancelled
        );
        assert!(after.complete, "a cancelled listing is terminal");
        assert!(after.listing_error.is_none(), "a cancel is not a failure");

        gate.release();
    }

    /// Task 7.3 / frontend-api spec: `Command::Navigate` for a valid
    /// directory changes the addressed (active) tab's directory instead of
    /// returning `Unsupported`. Asserted on the tab's resulting path AND its
    /// window contents — a handler that returned `Ok(())` without actually
    /// navigating would still pass an assertion on the return value alone.
    #[test]
    fn navigate_command_actually_navigates_the_active_tab() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/sub")
            .file("/a/sub/only.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Navigate {
                path: "/a/sub".into(),
            },
        )
        .expect("Navigate dispatch should succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a/sub")
        );
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        let tab_id = ws.column(PaneSide::Left).active().id();
        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            window.rows.into_iter().map(|r| r.name).collect::<Vec<_>>(),
            vec!["..", "only.txt"],
            "Navigate must really move the tab, not merely report success"
        );
    }

    /// The mutation-testing guard the group brief calls out by name: mutate
    /// the handler to ignore `Navigate`'s `path` (revert to `Unsupported`)
    /// and this must fail.
    #[test]
    fn navigate_command_for_an_invalid_path_is_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");

        let err = handle_command(
            &mut ws,
            &registry,
            Command::Navigate {
                path: "/a/does-not-exist".into(),
            },
        )
        .expect_err("navigating to a nonexistent path must fail");
        assert_eq!(err.kind, ApiErrorKind::Vfs);
    }

    /// `Command::Execute` runs a registered command through the caller's
    /// `Registry<Workspace>`, and its effect is visible through a
    /// subsequent query — the frontend-api spec's "registry commands
    /// dispatch through Execute" scenario.
    #[test]
    fn execute_command_runs_a_registered_command_visible_through_a_later_query() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(vfs, "/a/b", "/a");
        let registry = build_registry().expect("registry must build");

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "nav.parent".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("Execute dispatch should succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a"),
            "Execute(nav.parent) must really move the active tab"
        );
    }

    /// The pointer-modifier selection commands must cross the wire-level
    /// `Command::Execute` boundary, mutate the active tab, and remain
    /// discoverable through `Query::Commands` with their typed arguments.
    #[test]
    fn modifier_selection_execute_updates_fresh_queries_and_is_discoverable() {
        let fixture_names = [
            "alpha.txt",
            "bravo.txt",
            "charlie.txt",
            "delta.txt",
            "echo.txt",
        ];
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/alpha.txt", 1)
            .file("/a/bravo.txt", 2)
            .file("/a/charlie.txt", 3)
            .file("/a/delta.txt", 4)
            .file("/a/echo.txt", 5)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        let initial = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, u32::MAX),
            )
            .expect("initial window query"),
        );
        let visible_names: Vec<&str> = initial
            .rows
            .iter()
            .filter(|row| !row.is_parent)
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(
            visible_names, fixture_names,
            "fixture order must be established by the fresh listing query"
        );
        let index_of = |name: &str| {
            initial
                .rows
                .iter()
                .position(|row| row.name == name)
                .unwrap_or_else(|| panic!("fixture row {name:?} must be visible"))
        };
        let toggle_target = fixture_names[fixture_names.len() - 1];
        let toggle_index = index_of(toggle_target);

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "select.toggle_at".into(),
                args: serde_json::json!({ "index": toggle_index }),
            },
        )
        .expect("select.toggle_at Execute dispatch");

        let toggled = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, u32::MAX),
            )
            .expect("fresh window after toggle"),
        );
        let toggled_names: Vec<&str> = toggled
            .rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(toggled_names, vec![toggle_target]);
        let toggled_cursor = toggled
            .cursor_index
            .and_then(|index| toggled.rows.get(index as usize))
            .map(|row| row.name.as_str());
        assert_eq!(toggled_cursor, Some(toggle_target));

        let range_anchor = fixture_names[1];
        let range_target = fixture_names[3];
        let anchor_index = index_of(range_anchor);
        let target_index = index_of(range_target);
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "cursor.to".into(),
                args: serde_json::json!({ "index": anchor_index }),
            },
        )
        .expect("seed range anchor through Execute");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "select.range_to".into(),
                args: serde_json::json!({ "index": target_index, "additive": false }),
            },
        )
        .expect("select.range_to Execute dispatch");

        let ranged = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, u32::MAX),
            )
            .expect("fresh window after range"),
        );
        let ranged_names: Vec<&str> = ranged
            .rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.name.as_str())
            .collect();
        let expected_range: Vec<&str> = initial.rows[anchor_index..=target_index]
            .iter()
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(ranged_names, expected_range);
        let ranged_cursor = ranged
            .cursor_index
            .and_then(|index| ranged.rows.get(index as usize))
            .map(|row| row.name.as_str());
        assert_eq!(ranged_cursor, Some(range_target));

        let commands = match handle_query(None, &registry, &keymap, Query::Commands { query: None })
            .expect("fresh registry query")
        {
            QueryResult::Commands(commands) => commands,
            other => panic!("expected QueryResult::Commands, got {other:?}"),
        };
        let toggle = commands
            .iter()
            .find(|command| command.id == "select.toggle_at")
            .expect("select.toggle_at must be discoverable");
        assert_eq!(toggle.args_schema["required"], serde_json::json!(["index"]));
        assert_eq!(
            toggle.args_schema["properties"]["index"]["type"],
            serde_json::json!("integer")
        );
        let range = commands
            .iter()
            .find(|command| command.id == "select.range_to")
            .expect("select.range_to must be discoverable");
        assert_eq!(range.args_schema["required"], serde_json::json!(["index"]));
        assert_eq!(
            range.args_schema["properties"]["index"]["type"],
            serde_json::json!("integer")
        );
        assert_eq!(
            range.args_schema["properties"]["additive"]["type"],
            serde_json::json!("boolean")
        );
    }

    /// Blocker (independent review): `handle_command` — the wire-facing
    /// entry point, not a hand-constructed `CoreError` — is what a real
    /// dispatch failure must surface as an actionable `ApiError`. Checks
    /// `kind`, `target`, AND `action` are all populated, per the
    /// frontend-api spec's "core error converts to a wire error" scenario.
    #[test]
    fn execute_command_with_unknown_id_yields_an_actionable_api_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");

        let err = handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "nope.nope".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect_err("an unregistered id must error");
        assert_eq!(err.kind, ApiErrorKind::UnknownCommand);
        assert_eq!(err.target.as_deref(), Some("nope.nope"));
        assert!(
            err.action.is_some(),
            "an unknown command id has an actionable next step (check Query::Commands)"
        );
        assert!(
            err.reason.contains("nope.nope"),
            "reason must name the offending id, got: {}",
            err.reason
        );
    }

    /// Task 7.1's core scenario: two tabs open on DIFFERENT directories,
    /// each queried by its own `TabId`, each answers with its own tab's
    /// contents — no path disambiguation, and (crucially, for a
    /// mutation-discriminating fixture) NEITHER tab's directory is a subset
    /// of the other's, so a handler that ignored `tab` and always served
    /// the active tab would return the wrong rows for the other one.
    #[test]
    fn list_window_addresses_the_named_tab_not_whichever_is_active() {
        let vfs = FakeVfs::builder()
            .dir("/left")
            .file("/left/only-in-left.txt", 1)
            .dir("/right")
            .file("/right/only-in-right.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/left", "/right");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        assert_eq!(ws.active_side(), PaneSide::Left);

        let left_tab = ws.column(PaneSide::Left).active().id();
        let right_tab = ws.column(PaneSide::Right).active().id();
        assert_ne!(left_tab, right_tab);

        let left_window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(left_tab, 0, 10),
            )
            .expect("left query must succeed"),
        );
        assert_eq!(
            left_window
                .rows
                .into_iter()
                .map(|r| r.name)
                .collect::<Vec<_>>(),
            vec!["..", "only-in-left.txt"]
        );

        let right_window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(right_tab, 0, 10),
            )
            .expect("right query must succeed — even though it is NOT the active side"),
        );
        assert_eq!(
            right_window
                .rows
                .into_iter()
                .map(|r| r.name)
                .collect::<Vec<_>>(),
            vec!["..", "only-in-right.txt"],
            "querying the right (inactive) tab must return ITS rows, not the active tab's"
        );
    }

    #[test]
    fn list_window_for_an_unknown_tab_is_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let bogus = TabId::new(999_999);
        let err = handle_query(Some(&mut ws), &registry, &keymap, list_window(bogus, 0, 10))
            .expect_err("an unknown TabId must be rejected, not silently answered");
        assert_eq!(err.kind, ApiErrorKind::UnknownTab);
        assert_eq!(err.target.as_deref(), Some("999999"));
    }

    /// `Query::ListWindow` decorates `selected`/`cursor_index` from the
    /// named tab — the frontend-api spec's "selection and cursor ride
    /// along" scenario, exercised through the dispatch surface (not
    /// directly against `Tab::query_window`) so a regression in the wiring
    /// between the two is caught here too.
    #[test]
    fn list_window_decorates_selection_and_cursor_from_the_tab() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .file("/a/ccc.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        let bbb_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(1)
            .expect("bbb.txt at index 1");
        {
            let tab = ws.column_mut(PaneSide::Left).active_mut();
            tab.file_mut()
                .expect("file fixture")
                .set_cursor(Some(bbb_id));
            tab.file_mut()
                .expect("file fixture")
                .selection_mut()
                .insert(bbb_id);
        }

        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(window.cursor_index, Some(2));
        assert!(window.rows[0].is_parent && !window.rows[0].selected);
        assert!(window.rows[1].name == "aaa.txt" && !window.rows[1].selected);
        assert!(
            window.rows[2].name == "bbb.txt" && window.rows[2].selected,
            "bbb.txt must report selected = true"
        );
        assert!(window.rows[3].name == "ccc.txt" && !window.rows[3].selected);
    }

    /// The wiring the navigation cursor landings depend on: `nav.parent`'s
    /// exited-directory landing (and `nav.enter`'s first-row one) is queued
    /// until the fresh listing settles, and it is the polled `ListWindow`
    /// query that must apply it — a landing that only the next *command*
    /// applied would show no cursor until the user touched a key.
    #[test]
    fn list_window_applies_a_settled_navigation_cursor_landing() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/alpha")
            .dir("/a/beta")
            .build();
        let mut ws = workspace(vfs, "/a/beta", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        ws.parent().expect("parent must succeed");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            window.cursor_index,
            Some(2),
            "the polled window must already carry the landing on `beta` (parent=0, alpha=1, beta=2)"
        );
    }

    /// The mutation-testing guard named in the group brief: the cursor's
    /// entry excluded by the active filter must report `cursor_index` as
    /// absent, not clamped to some other position.
    #[test]
    fn list_window_cursor_index_is_absent_once_filtered_out() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/drop.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        let drop_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("drop.txt at index 0 (name asc)");
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(drop_id));

        // Isolate window projection from user filter placement: SetFilter
        // now intentionally moves to a matching row (UX audit phase 4).
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session()
            .set_filter("keep");

        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            window.cursor_index, None,
            "a cursor whose entry is filtered out of the active view must report absent"
        );
    }

    /// first-class-file-preview 1.2: quick-view enablement is workspace
    /// state on the wire — the snapshot reports the flipped flag so no
    /// frontend needs a local one.
    #[test]
    fn workspace_snapshot_reports_quick_view_enablement() {
        let vfs = FakeVfs::builder()
            .dir("/left")
            .file_with_content("/left/note.txt", b"hi\n".as_slice())
            .dir("/right")
            .build();
        let mut ws = workspace(vfs, "/left", "/right");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let before = match handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("workspace query")
        {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected Workspace, got {other:?}"),
        };
        assert!(!before.quick_view_enabled);

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.quick_toggle".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("toggle quick view");

        let after = match handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("workspace query")
        {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected Workspace, got {other:?}"),
        };
        assert!(after.quick_view_enabled);
    }

    #[test]
    fn tab_activate_execute_switches_inactive_owner_without_disturbing_sibling_pane() {
        let vfs = FakeVfs::builder()
            .dir("/left")
            .file("/left/left.txt", 1)
            .dir("/right")
            .file("/right/right.txt", 2)
            .build();
        let mut ws = workspace(vfs, "/left", "/right");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        // Give the right pane a background tab, then return to the left so
        // direct activation has to locate an opaque id in the inactive pane.
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "panel.switch".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("switch to right pane");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "tab.new".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("open a second right tab");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "panel.switch".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("return to left pane");

        let before = match handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("fresh pre-command workspace query")
        {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        };
        let target = before
            .right
            .tabs
            .iter()
            .find(|tab| tab.tab != before.right.active_tab)
            .expect("right fixture must contain a background tab")
            .tab;
        let sibling_before = before.left.clone();
        assert_eq!(before.active_side, PaneSide::Left);

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "tab.activate".into(),
                args: serde_json::json!({ "tab": target.get() }),
            },
        )
        .expect("tab.activate Execute dispatch");

        let after = match handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("fresh post-command workspace query")
        {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        };
        assert_eq!(after.active_side, PaneSide::Right);
        assert_eq!(after.right.active_tab, target);
        assert_eq!(
            after.left, sibling_before,
            "activating a right tab must leave the entire sibling pane snapshot intact"
        );
    }

    #[test]
    fn query_workspace_reports_pane_and_tab_structure() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/one.txt", 1)
            .dir("/b")
            .build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a",
            "/b",
        );
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::SetFilter {
                pattern: "one".into(),
            },
        )
        .expect("SetFilter dispatch should succeed");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("query must succeed");
        let snapshot = match result {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        };
        assert_eq!(snapshot.active_side, PaneSide::Left);
        assert_eq!(snapshot.left.tabs.len(), 1);
        assert_eq!(
            snapshot.left.tabs[0]
                .path
                .as_ref()
                .expect("file snapshot")
                .as_str(),
            "/a"
        );
        assert_eq!(snapshot.left.tabs[0].filter.as_deref(), Some("one"));
        assert_eq!(snapshot.left.tabs[0].total, Some(1));
        assert_eq!(snapshot.left.active_tab, snapshot.left.tabs[0].tab);
        assert_eq!(snapshot.right.tabs.len(), 1);
        assert_eq!(
            snapshot.right.tabs[0]
                .path
                .as_ref()
                .expect("file snapshot")
                .as_str(),
            "/b"
        );
        assert_eq!(snapshot.right.tabs[0].filter, None);
    }

    /// Finding 7: `hotlist.add` is dispatchable from the wire via
    /// `Command::Execute`, and its result must be observable through a
    /// query — the same defect class `select.toggle_size` had. Round-trips
    /// through the real dispatch surface: `Execute("hotlist.add")` then
    /// `Query::Hotlist` must show the entry it just added.
    #[test]
    fn query_hotlist_reports_an_entry_added_through_execute() {
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "hotlist.add".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("Execute(hotlist.add) should succeed");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::hotlist())
            .expect("query must succeed");
        let entries = match result {
            QueryResult::Hotlist(entries) => entries.entries,
            other => panic!("expected QueryResult::Hotlist, got {other:?}"),
        };
        assert_eq!(
            entries.len(),
            1,
            "the entry added via Execute must be visible through Query::Hotlist"
        );
        assert_eq!(entries[0].name, "b");
        assert_eq!(entries[0].path.as_str(), "/a/b");
    }

    /// frontend-api "Locations are queryable": with an injected drive probe
    /// that yields at least one system/local root, `Query::Locations` returns
    /// that location's id, label, kind, root, and raw capacity — derived from
    /// the fixture, never from a hard-coded brief claim.
    #[test]
    fn query_locations_reports_injected_drive_roots() {
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use std::path::PathBuf;
        use std::sync::Mutex;

        struct FixedProbe {
            snapshot: Mutex<DriveSnapshot>,
        }
        impl DriveProbe for FixedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.snapshot.lock().expect("probe lock").clone()
            }
        }

        let fixture_entries = vec![
            DriveEntry {
                root: PathBuf::from("/"),
                label: "/".to_owned(),
                kind: VolumeKind::System,
                media: quickthorn_platform::drives::MediaKind::Unknown,
                access: DriveAccess::Unknown,
                total_bytes: Some(8 * 1024 * 1024),
                available_bytes: Some(2 * 1024 * 1024),
                smb_identity: None,
            },
            DriveEntry {
                root: PathBuf::from("/mnt/data"),
                label: "data".to_owned(),
                kind: VolumeKind::Local,
                media: quickthorn_platform::drives::MediaKind::Unknown,
                access: DriveAccess::Unknown,
                total_bytes: None,
                available_bytes: None,
                smb_identity: None,
            },
            DriveEntry {
                root: PathBuf::from("/mnt/nas"),
                label: "nas".to_owned(),
                kind: VolumeKind::Network,
                media: quickthorn_platform::drives::MediaKind::Unknown,
                access: DriveAccess::Unknown,
                total_bytes: None,
                available_bytes: None,
                smb_identity: None,
            },
        ];
        let probe = FixedProbe {
            snapshot: Mutex::new(DriveSnapshot {
                entries: fixture_entries.clone(),
                errors: Vec::new(),
            }),
        };
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/mnt")
            .dir("/mnt/data")
            .dir("/mnt/nas")
            .build();
        let mut ws = Workspace::new_with_drives(
            mounts(vfs),
            vp("/"),
            vp("/"),
            DriveCache::new(Box::new(probe)),
        )
        .expect("workspace must open");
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

        let expected = ws.list_locations(false);
        assert!(
            !expected.is_empty(),
            "fixture assumption: injected probe must yield at least one location"
        );

        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Locations)
            .expect("query must succeed");
        let infos = match result {
            QueryResult::Locations(infos) => infos,
            other => panic!("expected QueryResult::Locations, got {other:?}"),
        };

        assert_eq!(
            infos.len(),
            expected.len(),
            "wire list length must match Workspace::list_locations"
        );
        for (info, loc) in infos.iter().zip(expected.iter()) {
            assert_eq!(info.id, loc.id);
            assert_eq!(info.label, loc.label);
            assert_eq!(info.root.as_str(), loc.root.to_string_lossy().as_ref());
            assert_eq!(info.total_bytes, loc.total_bytes);
            assert_eq!(info.available_bytes, loc.available_bytes);
            let expected_kind = match loc.kind {
                crate::LocationKind::System => quickthorn_api::LocationKind::System,
                crate::LocationKind::Local => quickthorn_api::LocationKind::Local,
                crate::LocationKind::Network => quickthorn_api::LocationKind::Network,
                crate::LocationKind::Remote => quickthorn_api::LocationKind::Remote,
                crate::LocationKind::Managed => quickthorn_api::LocationKind::Managed,
                crate::LocationKind::GitWorktree => quickthorn_api::LocationKind::GitWorktree,
            };
            assert_eq!(info.kind, expected_kind);
            let cached_access = fixture_entries
                .iter()
                .find(|entry| entry.root == loc.root)
                .expect("location must come from fixture entry")
                .access;
            let expected_availability = crate::location_availability(loc.kind, cached_access);
            assert_eq!(info.availability, expected_availability);
        }
        assert!(
            infos.iter().any(|i| {
                i.kind == quickthorn_api::LocationKind::Network
                    && i.availability == quickthorn_api::LocationAvailability::Unknown
            }),
            "unprobed OS network location must remain Unknown, got {infos:?}"
        );
        assert!(infos
            .iter()
            .filter(|i| {
                matches!(
                    i.kind,
                    quickthorn_api::LocationKind::System | quickthorn_api::LocationKind::Local
                )
            })
            .all(|i| i.availability == quickthorn_api::LocationAvailability::Available));
        // Discriminating fixture: both System and Local must appear, so a
        // buggy mapper that collapsed every kind to System would fail.
        assert!(
            infos
                .iter()
                .any(|i| i.kind == quickthorn_api::LocationKind::System),
            "expected a System location from the fixture, got {infos:?}"
        );
        assert!(
            infos
                .iter()
                .any(|i| i.kind == quickthorn_api::LocationKind::Local),
            "expected a Local location from the fixture, got {infos:?}"
        );
    }

    #[test]
    fn query_locations_never_probes_cold_or_hydrated_drive_cache() {
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use std::path::PathBuf;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingProbe {
            calls: Arc<AtomicUsize>,
            snapshot: DriveSnapshot,
        }

        impl DriveProbe for CountingProbe {
            fn probe(&self) -> DriveSnapshot {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.snapshot.clone()
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let fixture_entry = DriveEntry {
            root: PathBuf::from("/mnt/cached"),
            label: "cached".to_owned(),
            kind: VolumeKind::Network,
            media: quickthorn_platform::drives::MediaKind::Unknown,
            access: DriveAccess::Reachable,
            total_bytes: None,
            available_bytes: None,
            smb_identity: None,
        };
        let probe = CountingProbe {
            calls: Arc::clone(&calls),
            snapshot: DriveSnapshot {
                entries: vec![fixture_entry.clone()],
                errors: Vec::new(),
            },
        };
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/mnt")
            .dir("/mnt/cached")
            .build();
        let mut ws = Workspace::new_with_drives(
            mounts(vfs),
            vp("/"),
            vp("/"),
            DriveCache::new(Box::new(probe)),
        )
        .expect("workspace must open");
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
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        for _ in 0..3 {
            let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Locations)
                .expect("cold locations query must succeed");
            assert_eq!(result, QueryResult::Locations(Vec::new()));
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "cold and repeated queries must never invoke the drive probe"
        );

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "locations.list".into(),
                args: serde_json::json!({"refresh": false}),
            },
        )
        .expect("registered locations.list must hydrate the drive cache");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        for _ in 0..3 {
            let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Locations)
                .expect("hydrated locations query must succeed");
            let infos = match result {
                QueryResult::Locations(infos) => infos,
                other => panic!("expected locations result, got {other:?}"),
            };
            assert_eq!(infos.len(), 1);
            assert_eq!(infos[0].label, fixture_entry.label);
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "queries after explicit hydration must only read the cached snapshot"
        );
    }

    /// frontend-api "Saved connections are readable": two saved connections,
    /// credential for only one, one connected via the SFTP fixture — query
    /// lists both with the right flags and never leaks the secret.
    #[test]
    fn query_connections_reports_status_credential_presence_and_hides_secrets() {
        use crate::connections::{ConnectionKind, ConnectionStore, SavedConnection};
        use crate::locations::sftp_location_id;
        use crate::workspace::AutoReconnectOptions;
        use quickthorn_platform::credentials::{
            sftp_account, CredentialStore, FakeCredentialStore, SFTP_SERVICE,
        };
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use quickthorn_vfs::sftp_fixture::{
            FixtureNode, FixtureServer, FIXTURE_PASS, FIXTURE_USER,
        };
        use std::path::PathBuf;
        use std::sync::{Arc, Mutex};

        struct FixedProbe {
            snapshot: Mutex<DriveSnapshot>,
        }
        impl DriveProbe for FixedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.snapshot.lock().expect("probe lock").clone()
            }
        }

        let secret = "unique-secret-must-not-leak-xyzzy";
        let server = FixtureServer::start(&[("conn-q.txt", FixtureNode::File(b"ok"))]);
        let host = server.addr().ip().to_string();
        let port = server.addr().port();

        let dir = tempfile::tempdir().expect("tempdir");
        let conn_store = ConnectionStore::at(dir.path().join("connections.toml"));
        conn_store
            .save(SavedConnection {
                id: String::new(),
                nickname: "live".to_owned(),
                kind: ConnectionKind::Sftp,
                host: host.clone(),
                port,
                username: FIXTURE_USER.to_owned(),
                remote_root: Some("/".to_owned()),
                share: None,
                auto_reconnect: false,
                auth: Default::default(),
            })
            .expect("save live");
        conn_store
            .save(SavedConnection {
                id: String::new(),
                nickname: "cold".to_owned(),
                kind: ConnectionKind::Sftp,
                host: "cold.example".to_owned(),
                port: 2222,
                username: "cold-user".to_owned(),
                remote_root: Some("/srv".to_owned()),
                share: None,
                auto_reconnect: true,
                auth: Default::default(),
            })
            .expect("save cold");

        let probe = FixedProbe {
            snapshot: Mutex::new(DriveSnapshot {
                entries: vec![DriveEntry {
                    root: PathBuf::from("/"),
                    label: "/".to_owned(),
                    kind: VolumeKind::System,
                    media: quickthorn_platform::drives::MediaKind::Unknown,
                    access: DriveAccess::Unknown,
                    total_bytes: None,
                    available_bytes: None,
                    smb_identity: None,
                }],
                errors: Vec::new(),
            }),
        };
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = Workspace::new_with_drives(
            mounts(vfs),
            vp("/"),
            vp("/"),
            DriveCache::new(Box::new(probe)),
        )
        .expect("workspace must open");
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
        ws.set_connection_store(conn_store);

        let creds = Arc::new(FakeCredentialStore::new());
        // Credential only for cold in the final query: seed live long enough
        // to connect via the keychain path, then delete so has() is false.
        let cold_account = sftp_account("cold-user", "cold.example", 2222);
        creds
            .set(SFTP_SERVICE, &cold_account, secret)
            .expect("seed cold secret");
        let live_account = sftp_account(FIXTURE_USER, &host, port);
        creds
            .set(SFTP_SERVICE, &live_account, FIXTURE_PASS)
            .expect("seed live fixture password");
        ws.set_credential_store(Arc::clone(&creds) as Arc<dyn CredentialStore>);

        let expected_live_id = sftp_location_id(FIXTURE_USER, &host, port, "/");

        ws.connect_saved(
            "live",
            &AutoReconnectOptions {
                insecure_accept_any_host_key: true,
                ..AutoReconnectOptions::default()
            },
        )
        .expect("connect live via fixture");
        assert!(
            ws.list_locations(false)
                .iter()
                .any(|l| l.id == expected_live_id),
            "fixture: connect_saved must register remote id {expected_live_id}"
        );

        creds
            .delete(SFTP_SERVICE, &live_account)
            .expect("drop live credential after connect");
        let expected_cold_cred = creds.has(SFTP_SERVICE, &cold_account).expect("cold has()");
        let expected_live_cred = creds.has(SFTP_SERVICE, &live_account).expect("live has()");
        assert!(expected_cold_cred, "fixture: cold secret remains");
        assert!(!expected_live_cred, "fixture: live credential deleted");

        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Connections)
            .expect("Query::Connections must succeed");
        let infos = match result {
            QueryResult::Connections(infos) => infos,
            other => panic!("expected QueryResult::Connections, got {other:?}"),
        };

        assert_eq!(
            infos.len(),
            2,
            "both saved connections must appear, got {infos:?}"
        );
        let live = infos
            .iter()
            .find(|c| c.nickname == "live")
            .expect("live nickname");
        let cold = infos
            .iter()
            .find(|c| c.nickname == "cold")
            .expect("cold nickname");

        assert_eq!(live.host, host);
        assert_eq!(live.port, port);
        assert_eq!(live.username, FIXTURE_USER);
        assert_eq!(live.remote_root.as_deref(), Some("/"));
        assert!(!live.auto_reconnect);
        assert_eq!(live.kind, quickthorn_api::ConnectionKind::Sftp);
        assert_eq!(live.location_id, expected_live_id);
        assert_eq!(
            live.availability,
            quickthorn_api::LocationAvailability::Available
        );
        assert!(
            live.connected,
            "live must be connected after connect_saved, got {live:?}"
        );
        assert_eq!(live.credential_present, expected_live_cred);

        assert_eq!(cold.host, "cold.example");
        assert_eq!(cold.port, 2222);
        assert_eq!(cold.username, "cold-user");
        assert_eq!(cold.remote_root.as_deref(), Some("/srv"));
        assert!(cold.auto_reconnect);
        assert_eq!(
            cold.location_id,
            sftp_location_id("cold-user", "cold.example", 2222, "/srv")
        );
        assert!(!cold.connected, "cold must not be connected, got {cold:?}");
        assert_eq!(
            cold.availability,
            quickthorn_api::LocationAvailability::Unknown
        );
        assert_ne!(
            cold.availability,
            quickthorn_api::LocationAvailability::Unavailable,
            "disconnected means Unknown, never Unavailable"
        );
        assert_eq!(cold.credential_present, expected_cold_cred);

        let mounted_infos = match handle_query(Some(&mut ws), &registry, &keymap, Query::Locations)
            .expect("Query::Locations must succeed")
        {
            QueryResult::Locations(infos) => infos,
            other => panic!("expected QueryResult::Locations, got {other:?}"),
        };
        let mounted = mounted_infos
            .iter()
            .find(|location| location.id == live.location_id)
            .expect("connected saved SFTP must share its mounted Location id");
        assert_eq!(
            mounted.availability,
            quickthorn_api::LocationAvailability::Available
        );

        // Discriminating: connected XOR credential_present across the two.
        assert_ne!(live.connected, cold.connected);
        assert_ne!(live.credential_present, cold.credential_present);
        assert!(live.connected && !live.credential_present);
        assert!(!cold.connected && cold.credential_present);

        let json = serde_json::to_string(&QueryResult::Connections(infos.clone()))
            .expect("serialize QueryResult::Connections");
        assert!(
            !json.contains(secret),
            "cold secret must not appear in wire JSON: {json}"
        );
        assert!(
            !json.contains(FIXTURE_PASS),
            "fixture password must not appear in wire JSON: {json}"
        );
        assert!(
            !json.contains("password") && !json.contains("secret"),
            "payload must not name password/secret fields: {json}"
        );
    }

    /// No connection store → empty success (same as `list_saved_connections`).
    #[test]
    fn query_connections_empty_without_store() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        assert!(ws.connection_store().is_none());
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Connections)
            .expect("empty connections query must succeed");
        match result {
            QueryResult::Connections(infos) => {
                assert!(infos.is_empty(), "expected empty list, got {infos:?}")
            }
            other => panic!("expected QueryResult::Connections, got {other:?}"),
        }
    }

    /// SMB connected identity is the matching Network Location, not a synthetic
    /// `loc:smb:…` Remote id. A loser Network row listed first must not win.
    #[test]
    fn query_connections_smb_matches_network_location() {
        use crate::connections::{ConnectionKind, ConnectionStore, SavedConnection};
        use crate::locations::Location;
        use quickthorn_platform::drives::{
            DriveAccess, DriveCache, DriveEntry, DriveProbe, DriveSnapshot, VolumeKind,
        };
        use std::path::PathBuf;
        use std::sync::Mutex;

        struct FixedProbe {
            snapshot: Mutex<DriveSnapshot>,
        }
        impl DriveProbe for FixedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.snapshot.lock().expect("probe lock").clone()
            }
        }

        fn drive(root: &str, label: &str, kind: VolumeKind) -> DriveEntry {
            DriveEntry {
                root: PathBuf::from(root),
                label: label.to_owned(),
                kind,
                media: quickthorn_platform::drives::MediaKind::Unknown,
                access: DriveAccess::Reachable,
                total_bytes: None,
                available_bytes: None,
                smb_identity: quickthorn_platform::drives::SmbIdentity::from_gvfs_root(
                    std::path::Path::new(root),
                )
                .or_else(|| {
                    root.strip_prefix("/mnt/").and_then(|source| {
                        quickthorn_platform::drives::SmbIdentity::from_unc(&format!("//{source}"))
                    })
                }),
            }
        }

        let host = "atheneum";
        let share = "multimedia";
        let connected_nick = "media";
        let cold_nick = "offline";
        let cold_host = host;
        let cold_share = "Nope";

        let loser_entry = drive("/mnt/atheneum/docs", "atheneum-docs", VolumeKind::Network);
        let winner_entry = drive(&format!("/mnt/{host}/{share}"), host, VolumeKind::Network);
        let loser = Location::from_drive_entry(&loser_entry);
        let winner = Location::from_drive_entry(&winner_entry);
        assert_ne!(
            loser.id, winner.id,
            "fixture: loser and winner Location ids must differ"
        );
        let synthetic_id = format!("loc:smb:{host}/{share}");
        assert_ne!(
            winner.id, synthetic_id,
            "fixture: Network Location id must not be the synthetic SMB Remote id"
        );
        assert!(
            loser.label.to_ascii_lowercase().contains(host)
                || loser
                    .root
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(host),
            "fixture: loser must contain host so a first-Network / host-only matcher would pick it"
        );
        assert!(
            !loser
                .root
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains(&share.to_ascii_lowercase())
                && !loser
                    .label
                    .to_ascii_lowercase()
                    .contains(&share.to_ascii_lowercase()),
            "fixture: loser must not contain the share"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let conn_store = ConnectionStore::at(dir.path().join("connections.toml"));
        conn_store
            .save(SavedConnection {
                id: String::new(),
                nickname: connected_nick.to_owned(),
                kind: ConnectionKind::Smb,
                host: host.to_owned(),
                port: 0,
                username: String::new(),
                remote_root: None,
                share: Some(share.to_owned()),
                auto_reconnect: false,
                auth: Default::default(),
            })
            .expect("save connected smb");
        conn_store
            .save(SavedConnection {
                id: String::new(),
                nickname: cold_nick.to_owned(),
                kind: ConnectionKind::Smb,
                host: cold_host.to_owned(),
                port: 0,
                username: String::new(),
                remote_root: None,
                share: Some(cold_share.to_owned()),
                auto_reconnect: false,
                auth: Default::default(),
            })
            .expect("save cold smb");

        let probe = FixedProbe {
            snapshot: Mutex::new(DriveSnapshot {
                entries: vec![
                    drive("/", "/", VolumeKind::System),
                    loser_entry,
                    winner_entry,
                ],
                errors: Vec::new(),
            }),
        };
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = Workspace::new_with_drives(
            mounts(vfs),
            vp("/"),
            vp("/"),
            DriveCache::new(Box::new(probe)),
        )
        .expect("workspace must open");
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
        ws.set_connection_store(conn_store);

        let listed: Vec<_> = ws.list_locations(false);
        let listed_winner = listed
            .iter()
            .find(|location| location.id == winner.id)
            .expect("fixture: matching Network Location must be listed");
        assert_eq!(listed_winner.kind, crate::LocationKind::Network);
        assert!(
            listed.iter().any(|location| location.id == loser.id),
            "fixture: loser Network Location must be listed"
        );
        assert!(
            !listed.iter().any(|location| location.id == synthetic_id),
            "fixture: synthetic loc:smb id must not appear as a listed Location"
        );

        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Connections)
            .expect("Query::Connections must succeed");
        let infos = match result {
            QueryResult::Connections(infos) => infos,
            other => panic!("expected QueryResult::Connections, got {other:?}"),
        };

        let media = infos
            .iter()
            .find(|c| c.nickname == connected_nick)
            .expect("connected smb nickname");
        let offline = infos
            .iter()
            .find(|c| c.nickname == cold_nick)
            .expect("cold smb nickname");

        assert_eq!(media.kind, quickthorn_api::ConnectionKind::Smb);
        assert_eq!(media.host, host);
        assert_eq!(media.share.as_deref(), Some(share));
        assert_eq!(
            media.location_id, winner.id,
            "SMB location_id must be the matching Network Location, got {media:?}"
        );
        assert_ne!(
            media.location_id, loser.id,
            "must not pick the first Network Location, got {media:?}"
        );
        assert_ne!(
            media.location_id, synthetic_id,
            "must not use a synthetic loc:smb Remote id, got {media:?}"
        );
        assert!(
            media.connected,
            "SMB must be connected when a matching Network Location is listed, got {media:?}"
        );
        assert_eq!(
            media.availability,
            quickthorn_api::LocationAvailability::Available
        );
        assert!(
            !media.credential_present,
            "SMB must not report a Quickthorn credential badge, got {media:?}"
        );

        assert_eq!(offline.kind, quickthorn_api::ConnectionKind::Smb);
        assert_eq!(offline.host, cold_host);
        assert_eq!(offline.share.as_deref(), Some(cold_share));
        assert!(
            !offline.connected,
            "SMB without a matching Network Location must stay disconnected, got {offline:?}"
        );
        assert_ne!(
            offline.location_id, winner.id,
            "cold SMB must not inherit the other connection's Network id, got {offline:?}"
        );
        assert!(
            !offline.credential_present,
            "SMB must not report a Quickthorn credential badge, got {offline:?}"
        );
        assert_eq!(
            offline.availability,
            quickthorn_api::LocationAvailability::Unknown
        );
        assert_ne!(media.connected, offline.connected);
    }

    /// frontend-api "Tab history stacks are queryable": after navigations
    /// that fill the back stack, `Query::TabHistory` returns those paths in
    /// order (oldest first). Paths come from the navigations this fixture
    /// performed (`/a` → `/b` → `/c`), not from reading `History` directly.
    #[test]
    fn query_tab_history_reports_back_stack_after_navigations() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").dir("/c").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(&mut ws, &registry, Command::Navigate { path: "/b".into() })
            .expect("Navigate to /b must succeed");
        handle_command(&mut ws, &registry, Command::Navigate { path: "/c".into() })
            .expect("Navigate to /c must succeed");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::TabHistory)
            .expect("query must succeed");
        let history = match result {
            QueryResult::TabHistory(history) => history,
            other => panic!("expected QueryResult::TabHistory, got {other:?}"),
        };
        let back: Vec<&str> = history
            .back
            .iter()
            .map(|p| p.file_path().expect("file history fixture"))
            .collect();
        let forward: Vec<&str> = history
            .forward
            .iter()
            .map(|p| p.file_path().expect("file history fixture"))
            .collect();
        assert_eq!(
            back,
            vec!["/a", "/b"],
            "navigating /a → /b → /c must leave /a then /b on the back stack"
        );
        assert!(
            forward.is_empty(),
            "ordinary navigations must leave the forward stack empty, got {forward:?}"
        );
    }

    /// Going back after a navigation must populate forward and shrink back —
    /// the history-overlay's other half of the stacks.
    #[test]
    fn query_tab_history_reports_forward_stack_after_history_back() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(&mut ws, &registry, Command::Navigate { path: "/b".into() })
            .expect("Navigate to /b must succeed");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "nav.history_back".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("Execute(nav.history_back) must succeed");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::TabHistory)
            .expect("query must succeed");
        let history = match result {
            QueryResult::TabHistory(history) => history,
            other => panic!("expected QueryResult::TabHistory, got {other:?}"),
        };
        let back: Vec<&str> = history
            .back
            .iter()
            .map(|p| p.file_path().expect("file history fixture"))
            .collect();
        let forward: Vec<&str> = history
            .forward
            .iter()
            .map(|p| p.file_path().expect("file history fixture"))
            .collect();
        assert!(
            back.is_empty(),
            "after history_back from /b to /a the back stack must be empty, got {back:?}"
        );
        assert_eq!(
            forward,
            vec!["/b"],
            "history_back must leave the abandoned path on the forward stack"
        );
    }

    /// command-registry spec, "The cursor entry's path is readable as text":
    /// with the cursor moved onto an entry, `Query::CursorPath` reports the
    /// joined directory + entry path. Two entries in the fixture (not one)
    /// so the test can tell "reports the right entry" apart from "reports
    /// whatever the tab happens to hold" — `cursor.down` lands on the FIRST
    /// (alphabetically), and the expected string is built from the fixture's
    /// own directory + name, never typed in literally.
    #[test]
    fn query_cursor_path_reports_the_entry_under_the_cursor() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/one.txt", 1)
            .file("/a/two.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "cursor.down".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("cursor.down onto the first file");

        let mut expected = vp("/a");
        expected.push(quickthorn_vfs::VfsName::from("one.txt"));

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::CursorPath)
            .expect("query must succeed");
        assert_eq!(
            result,
            QueryResult::CursorPath(Some(VPathRepr::from(expected.display()))),
            "CursorPath must report the entry the cursor actually landed on"
        );
    }

    /// command-registry spec, "The query reports absence rather than an
    /// empty string": a tab with entries but NO cursor movement yet (a fresh
    /// tab's cursor starts absent) must answer `None`, not an empty or
    /// placeholder path — the guard this test exists to prove is exactly the
    /// one a handler returning `Some(VPathRepr::from(""))` would slip past.
    #[test]
    fn query_cursor_path_reports_none_without_a_cursor_entry() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/one.txt", 1).build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::CursorPath)
            .expect("query must succeed even with no cursor entry");
        assert_eq!(
            result,
            QueryResult::CursorPath(None),
            "no cursor entry must answer None, not an empty/placeholder path"
        );
    }

    fn set_cursor_named(ws: &mut Workspace, name: &str) {
        let side = ws.active_side();
        let tab = ws.column(side).active();
        let total = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX)
            .total;
        let mut found = None;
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
                    found = Some(id);
                    break;
                }
            }
        }
        let id = found.unwrap_or_else(|| panic!("entry `{name}` not in listing"));
        ws.column_mut(side)
            .active_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(id));
    }

    fn expect_view(result: QueryResult) -> quickthorn_api::ViewResult {
        match result {
            QueryResult::View(view) => view,
            other => panic!("expected QueryResult::View, got {other:?}"),
        }
    }

    /// Minimal valid 2×3 PNG (IHDR + IEND) — same fixture shape as the viewer
    /// unit tests; dimensions are derived from these bytes, not hard-coded
    /// expectations in isolation from the fixture.
    fn minimal_png_2x3() -> Vec<u8> {
        fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(data);
            let mut crc_input = Vec::with_capacity(4 + data.len());
            crc_input.extend_from_slice(tag);
            crc_input.extend_from_slice(data);
            out.extend_from_slice(&crc32_png(&crc_input).to_be_bytes());
            out
        }

        let mut png = Vec::new();
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&2u32.to_be_bytes()); // width
        ihdr.extend_from_slice(&3u32.to_be_bytes()); // height
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        png.extend(chunk(b"IHDR", &ihdr));
        png.extend(chunk(b"IEND", &[]));
        png
    }

    fn crc32_png(data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = if crc & 1 != 0 { 0xEDB8_8320 } else { 0 };
                crc = (crc >> 1) ^ mask;
            }
        }
        !crc
    }

    /// frontend-api: text window round-trip over `Query::View`.
    #[test]
    fn query_view_returns_bounded_text_window_and_session_meta() {
        let line0 = "alpha-view-line";
        let line1 = "bravo-view-line";
        let body = format!("{line0}\n{line1}\n");
        let expected_size = body.len() as u64;
        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/notes.txt", body)
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.open".into(),
                args: serde_json::json!({ "path": "/notes.txt" }),
            },
        )
        .expect("view.open");

        let len = 1u32;
        let result = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::View { offset: 0, len },
        )
        .expect("Query::View must succeed with an open session");
        let view = expect_view(result);

        assert_eq!(view.path.as_str(), "/notes.txt");
        assert_eq!(view.mode, quickthorn_api::ResolvedViewerMode::Text);
        assert_eq!(view.encoding, Some(quickthorn_api::DetectedEncoding::Utf8));
        assert_eq!(view.file_size, expected_size);
        match view.payload {
            quickthorn_api::ViewPayload::Text(window) => {
                assert_eq!(
                    window.lines.len(),
                    len as usize,
                    "window must honour the requested len bound"
                );
                assert_eq!(window.lines[0].text, line0);
                assert_eq!(window.lines[0].line_index, 0);
            }
            other => panic!("expected Text payload, got {other:?}"),
        }
    }

    #[test]
    fn viewer_search_contract_view_query_uses_one_coherent_search_snapshot() {
        let body = "needle in the returned window\n";
        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/notes.txt", body)
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.open".into(),
                args: serde_json::json!({"path": "/notes.txt", "mode": "text"}),
            },
        )
        .expect("view.open");

        set_view_query_race_hook(|workspace| {
            workspace
                .start_view_search(
                    crate::SearchCriteria {
                        needle: "needle".into(),
                        match_case: false,
                        regex: false,
                    },
                    None,
                )
                .expect("search starts at the old race point");
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let settled = workspace
                    .viewer_session()
                    .and_then(|session| session.search_state())
                    .is_some_and(|state| state.phase == crate::SearchPhase::Found);
                if settled {
                    break;
                }
                assert!(Instant::now() < deadline, "search did not land in hook");
                std::thread::yield_now();
            }
        });

        let view = expect_view(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::View { offset: 0, len: 1 },
            )
            .expect("view query"),
        );
        assert_eq!(
            ws.viewer_session()
                .and_then(|session| session.search_state())
                .map(|state| state.phase),
            Some(crate::SearchPhase::Found),
            "the worker must have landed at the forced race point"
        );
        assert!(
            view.search.is_none(),
            "the answer must keep the pre-landing search snapshot"
        );
        assert!(
            view.navigation.is_none(),
            "navigation must come from the same pre-landing search snapshot"
        );
        let quickthorn_api::ViewPayload::Text(window) = view.payload else {
            panic!("expected text payload")
        };
        assert!(
            window.match_spans.is_empty(),
            "pre-landing spans and search state must describe the same snapshot"
        );
    }

    /// frontend-api: hex window round-trip — only the requested row window.
    #[test]
    fn query_view_returns_hex_rows_for_requested_window_only() {
        let bytes = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/bin.dat", bytes.as_slice())
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.open".into(),
                args: serde_json::json!({ "path": "/bin.dat" }),
            },
        )
        .expect("view.open");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.set_mode".into(),
                args: serde_json::json!({ "mode": "hex" }),
            },
        )
        .expect("view.set_mode hex");

        let len = 1u32;
        let view = expect_view(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::View { offset: 0, len },
            )
            .expect("Query::View hex"),
        );
        assert_eq!(view.mode, quickthorn_api::ResolvedViewerMode::Hex);
        assert_eq!(view.file_size, bytes.len() as u64);
        match view.payload {
            quickthorn_api::ViewPayload::Hex(window) => {
                assert_eq!(window.rows.len(), len as usize);
                assert_eq!(window.rows[0].offset, 0);
                assert!(
                    window.rows[0].ascii.contains('A'),
                    "first hex row must reflect fixture bytes, ascii={:?}",
                    window.rows[0].ascii
                );
            }
            other => panic!("expected Hex payload, got {other:?}"),
        }
    }

    /// frontend-api: image info round-trip; preview presence follows core's
    /// default `ViewerOpenOptions::preview_max` vs fixture size.
    #[test]
    fn query_view_returns_image_format_dimensions_and_preview_cap() {
        let png = minimal_png_2x3();
        let expected_width = u32::from_be_bytes(png[16..20].try_into().expect("IHDR width"));
        let expected_height = u32::from_be_bytes(png[20..24].try_into().expect("IHDR height"));
        let expected_size = png.len() as u64;
        let preview_max = crate::viewer::ViewerOpenOptions::default().preview_max;
        let expect_preview = expected_size <= preview_max;

        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/tiny.png", png)
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.open".into(),
                args: serde_json::json!({ "path": "/tiny.png", "mode": "image" }),
            },
        )
        .expect("view.open image");

        let view = expect_view(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::View { offset: 0, len: 1 },
            )
            .expect("Query::View image"),
        );
        assert_eq!(view.mode, quickthorn_api::ResolvedViewerMode::Image);
        assert_eq!(view.file_size, expected_size);
        match view.payload {
            quickthorn_api::ViewPayload::Image(info) => {
                assert_eq!(info.format, quickthorn_api::ViewImageFormat::Png);
                assert_eq!(info.width, expected_width);
                assert_eq!(info.height, expected_height);
                assert_eq!(
                    info.preview.is_some(),
                    expect_preview,
                    "preview presence must follow preview_max vs fixture size"
                );
            }
            other => panic!("expected Image payload, got {other:?}"),
        }
    }

    /// frontend-api: no open viewer session → typed NoViewerSession.
    #[test]
    fn query_view_without_session_is_typed_no_viewer_session() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::View { offset: 0, len: 10 },
        )
        .expect_err("Query::View with no session must fail");
        assert_eq!(err.kind, ApiErrorKind::NoViewerSession);
    }

    /// frontend-api: quick-view disabled → typed QuickViewDisabled (not Ok).
    #[test]
    fn query_quick_view_while_disabled_is_typed_quick_view_disabled() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/a.txt", "x\n")
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        assert!(!ws.quick_view_enabled());
        let err = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::QuickView { offset: 0, len: 10 },
        )
        .expect_err("Query::QuickView while disabled must fail");
        assert_eq!(err.kind, ApiErrorKind::QuickViewDisabled);
    }

    /// frontend-api: quick-view follows the cursor after sync.
    #[test]
    fn query_quick_view_reflects_cursor_file_after_sync() {
        let content_a = "qv-file-A\n";
        let content_b = "qv-file-B\n";
        let vfs = FakeVfs::builder()
            .dir("/")
            .file_with_content("/a.txt", content_a)
            .file_with_content("/b.txt", content_b)
            .build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        set_cursor_named(&mut ws, "a.txt");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "view.quick_toggle".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("view.quick_toggle on");

        let view_a = expect_view(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::QuickView { offset: 0, len: 5 },
            )
            .expect("QuickView for a.txt"),
        );
        assert_eq!(view_a.path.as_str(), "/a.txt");
        match view_a.payload {
            quickthorn_api::ViewPayload::Text(window) => {
                assert_eq!(window.lines[0].text, content_a.trim_end());
            }
            other => panic!("expected Text payload for a.txt, got {other:?}"),
        }

        set_cursor_named(&mut ws, "b.txt");
        ws.sync_quick_view();

        let view_b = expect_view(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::QuickView { offset: 0, len: 5 },
            )
            .expect("QuickView for b.txt"),
        );
        assert_eq!(view_b.path.as_str(), "/b.txt");
        match view_b.payload {
            quickthorn_api::ViewPayload::Text(window) => {
                assert_eq!(window.lines[0].text, content_b.trim_end());
            }
            other => panic!("expected Text payload for b.txt, got {other:?}"),
        }
    }

    #[test]
    fn query_quick_view_retries_the_encrypted_member_after_unlock() {
        let vfs = FakeVfs::builder()
            .dir("/source")
            .dir("/out")
            .file_with_content(
                "/source/locked.zip",
                include_bytes!("../../quickthorn-vfs/tests/fixtures/zip-aes256.zip").to_vec(),
            )
            .build();
        let mut ws = workspace(vfs, "/source", "/out");
        let archive = vp("/source/locked.zip");
        ws.open_archive(PaneSide::Left, archive.clone()).unwrap();
        wait_complete(ws.column(PaneSide::Left).active().file().unwrap().session());
        set_cursor_named(&mut ws, "member.txt");

        let registry = build_registry().unwrap();
        let keymap = test_keymap();
        let query = |ws: &mut Workspace| {
            handle_query(
                Some(ws),
                &registry,
                &keymap,
                Query::QuickView { offset: 0, len: 5 },
            )
        };
        let execute = |ws: &mut Workspace, id: &str, args| {
            handle_command(
                ws,
                &registry,
                Command::Execute {
                    id: id.into(),
                    args,
                    binding_chord: None,
                },
            )
        };
        execute(&mut ws, "view.quick_toggle", serde_json::Value::Null).unwrap();
        assert!(matches!(
            query(&mut ws).unwrap_err().kind,
            ApiErrorKind::ArchivePasswordRequired { archive, .. }
                if archive.as_str() == "/source/locked.zip"
        ));

        ws.set_active_side(PaneSide::Right);
        ws.sync_quick_view();
        assert_eq!(
            query(&mut ws).unwrap_err().kind,
            ApiErrorKind::NoViewerSession
        );
        ws.set_active_side(PaneSide::Left);
        ws.sync_quick_view();
        assert!(matches!(
            query(&mut ws).unwrap_err().kind,
            ApiErrorKind::ArchivePasswordRequired { .. }
        ));

        execute(
            &mut ws,
            "archive.unlock",
            serde_json::json!({
                "archive": archive.display(),
                "password": "helm-fixture",
            }),
        )
        .unwrap();
        let view = expect_view(query(&mut ws).unwrap());
        assert_eq!(view.path.as_str(), "/source/locked.zip/member.txt");
        let quickthorn_api::ViewPayload::Text(window) = view.payload else {
            panic!("expected text payload");
        };
        assert_eq!(window.lines[0].text, "Helm ZIP interoperability fixture.");
    }

    fn expect_find(result: QueryResult) -> quickthorn_api::FindResult {
        match result {
            QueryResult::Find(find) => find,
            other => panic!("expected QueryResult::Find, got {other:?}"),
        }
    }

    fn wait_find_session(session: &crate::FindSession) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "find never completed");
    }

    /// frontend-api: bounded find window after a completed walk — rows, hit
    /// count, phase/complete, and find_cursor from the fixture.
    #[test]
    fn query_find_returns_bounded_window_progress_and_find_cursor() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/search")
            .file("/search/alpha.txt", 1)
            .file("/search/bravo.txt", 1)
            .file("/search/other.md", 1)
            .file("/search/charlie.txt", 1)
            .build();
        let expected_hit_names: Vec<&str> = [
            "/search/alpha.txt",
            "/search/bravo.txt",
            "/search/charlie.txt",
        ]
        .into_iter()
        .collect();
        let expected_total = expected_hit_names.len() as u64;
        let len = 2u32;

        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.start".into(),
                args: serde_json::json!({ "name": "*.txt", "root": "/search" }),
            },
        )
        .expect("find.start");
        wait_find_session(ws.find_session().expect("find session"));

        let cursor_from_fixture = 1usize;
        ws.set_find_cursor(cursor_from_fixture);

        let find = expect_find(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::Find { offset: 0, len },
            )
            .expect("Query::Find must succeed with an active session"),
        );

        assert!(
            find.window.rows.len() <= len as usize,
            "window must honour the requested len bound"
        );
        assert_eq!(
            find.window.rows.len(),
            len as usize,
            "fixture has enough hits to fill the requested window"
        );
        assert_eq!(find.window.total, expected_total);
        assert!(find.window.complete);
        assert_eq!(
            find.window.enumeration_phase,
            quickthorn_api::EnumerationPhase::Complete
        );
        assert_eq!(find.find_cursor, cursor_from_fixture as u64);
        assert_eq!(
            find.scanned, 4,
            "scanned must report every entry the walk visited under /search"
        );
        assert_eq!(
            find.current_dir, None,
            "a settled walk is no longer in any directory"
        );

        let returned: Vec<&str> = find.window.rows.iter().map(|r| r.name.as_str()).collect();
        assert!(
            returned.iter().all(|n| expected_hit_names.contains(n)),
            "row names must be hit paths from the fixture; got {returned:?}"
        );
    }

    /// frontend-api: a fed tab's `PaneChrome` / `Workspace` snapshots report
    /// find-results mode with the query summary; the unfed pane reports a
    /// plain directory, and the fed tab's chrome path stays its real
    /// directory (the listing underneath the overlay).
    #[test]
    fn pane_chrome_and_workspace_report_find_results_mode_for_a_fed_tab() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/here")
            .file("/here/a.txt", 1)
            .file("/here/b.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/here", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.start".into(),
                args: serde_json::json!({ "name": "*.txt", "root": "/" }),
            },
        )
        .expect("find.start");
        wait_find_session(ws.find_session().expect("find session"));
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.feed_to_listbox".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("feed");

        let left_tab = ws.column(PaneSide::Left).active().id();
        let right_tab = ws.column(PaneSide::Right).active().id();

        let chrome = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::PaneChrome { tab: left_tab },
        )
        .expect("PaneChrome for the fed tab");
        let chrome = match chrome {
            QueryResult::PaneChrome(chrome) => chrome,
            other => panic!("expected QueryResult::PaneChrome, got {other:?}"),
        };
        assert_eq!(
            chrome.listing_kind,
            quickthorn_api::ListingKind::FindResults
        );
        assert_eq!(
            chrome.find_results,
            Some(quickthorn_api::FindResultsInfo {
                root: "/".into(),
                roots: vec!["/".into()],
                pattern: "*.txt".into(),
                total: 2,
                sorted: false,
            }),
            "the badge summary must name the query and the hit count"
        );
        assert_eq!(
            chrome.path.as_str(),
            "/here",
            "chrome path stays the tab's real directory in find-results mode"
        );
        assert!(
            chrome
                .breadcrumbs
                .iter()
                .any(|b| b.target.as_str() == "/here"),
            "breadcrumbs still target the real directory"
        );

        let right_chrome = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::PaneChrome { tab: right_tab },
        )
        .expect("PaneChrome for the unfed tab");
        let right_chrome = match right_chrome {
            QueryResult::PaneChrome(chrome) => chrome,
            other => panic!("expected QueryResult::PaneChrome, got {other:?}"),
        };
        assert_eq!(
            right_chrome.listing_kind,
            quickthorn_api::ListingKind::Directory
        );
        assert_eq!(right_chrome.find_results, None);

        let workspace_result = handle_query(Some(&mut ws), &registry, &keymap, Query::Workspace)
            .expect("Query::Workspace");
        let snapshot = match workspace_result {
            QueryResult::Workspace(snapshot) => snapshot,
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        };
        let left = snapshot
            .left
            .tabs
            .iter()
            .find(|t| t.tab == left_tab)
            .expect("left tab in snapshot");
        let right = snapshot
            .right
            .tabs
            .iter()
            .find(|t| t.tab == right_tab)
            .expect("right tab in snapshot");
        assert_eq!(
            left.listing_kind,
            Some(quickthorn_api::ListingKind::FindResults)
        );
        assert_eq!(
            left.total,
            Some(2),
            "a fed tab's snapshot total is the find hit count, matching its window"
        );
        assert_eq!(
            right.listing_kind,
            Some(quickthorn_api::ListingKind::Directory)
        );
    }

    /// F43: a search over several roots feeds a pane whose chrome names EVERY
    /// submitted root (`roots`, in submitted order), so the pane can show a
    /// hit under the second root relative to that root; `root` stays the
    /// first (the badge).
    #[test]
    fn pane_chrome_of_a_fed_multi_root_search_names_every_submitted_root() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/here")
            .dir("/one")
            .dir("/two")
            .file("/one/a.txt", 1)
            .file("/two/b.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/here", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let submitted = ["/one", "/two"];

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.start".into(),
                args: serde_json::json!({
                    "name": "*.txt",
                    "scope": "custom",
                    "roots": submitted.iter().map(|path| serde_json::json!({ "path": path })).collect::<Vec<_>>(),
                }),
            },
        )
        .expect("find.start over two roots");
        wait_find_session(ws.find_session().expect("find session"));
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.feed_to_listbox".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("feed");

        let left_tab = ws.column(PaneSide::Left).active().id();
        let chrome = match handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::PaneChrome { tab: left_tab },
        )
        .expect("PaneChrome for the fed tab")
        {
            QueryResult::PaneChrome(chrome) => chrome,
            other => panic!("expected QueryResult::PaneChrome, got {other:?}"),
        };
        let info = chrome.find_results.expect("fed tab reports find results");
        assert_eq!(
            info.roots,
            submitted
                .iter()
                .map(|path| (*path).to_owned())
                .collect::<Vec<_>>(),
            "every submitted root, in order"
        );
        assert_eq!(info.root, submitted[0], "the badge root stays the first");
        assert_eq!(info.total, 2, "one hit under each root");
    }

    /// frontend-api: mid-walk find query reports incomplete (no wall-clock sleep —
    /// FakeVfs hang gate parks the root list until release).
    #[test]
    fn query_find_mid_walk_reports_incomplete() {
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::VfsProvider;

        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/")
                .dir("/search")
                .file("/search/a.txt", 1)
                .file("/search/b.txt", 1)
                .build(),
        );
        let mut table = MountTable::new();
        table.mount(
            VPath::from_segments(Vec::new()),
            Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>,
        );
        let mut ws = Workspace::new(table, vp("/"), vp("/")).expect("workspace must open");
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
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let (rule, gate) = FaultRule::hang(OpKind::List);
        vfs.schedule(rule.on_path(&vp("/search")));

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.start".into(),
                args: serde_json::json!({ "name": "*.txt", "root": "/search" }),
            },
        )
        .expect("find.start");

        assert!(
            gate.wait_until_entered(Duration::from_secs(2)),
            "find worker must enter the hung list"
        );

        let find = expect_find(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::Find { offset: 0, len: 10 },
            )
            .expect("Query::Find mid-walk must answer"),
        );
        assert!(
            !find.window.complete,
            "hung walk must report incomplete; phase={:?}",
            find.window.enumeration_phase
        );
        assert_ne!(
            find.window.enumeration_phase,
            quickthorn_api::EnumerationPhase::Complete,
            "incomplete walk must not claim Complete"
        );
        assert_ne!(
            find.window.enumeration_phase,
            quickthorn_api::EnumerationPhase::Failed,
            "hung list is not a failure"
        );
        assert_eq!(
            find.current_dir.as_deref(),
            Some("/search"),
            "mid-walk the query must name the directory being listed"
        );

        gate.release();
        wait_find_session(ws.find_session().expect("find session"));
    }

    /// frontend-api: failed/missing find root → Failed phase (and listing_error),
    /// not a silent success.
    #[test]
    fn query_find_failed_root_reports_failed_phase() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "find.start".into(),
                args: serde_json::json!({ "name": "*.txt", "root": "/no-such-root" }),
            },
        )
        .expect("find.start must return Ok; list errors land as Failed");
        wait_find_session(ws.find_session().expect("find session"));

        let find = expect_find(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                Query::Find { offset: 0, len: 10 },
            )
            .expect("Query::Find after failed root must answer"),
        );
        assert_eq!(
            find.window.enumeration_phase,
            quickthorn_api::EnumerationPhase::Failed
        );
        assert!(find.window.complete, "Failed also sets complete");
        assert!(
            find.window.listing_error.is_some(),
            "Failed find must expose listing_error on the window"
        );
        assert_eq!(find.window.total, 0);
        assert!(find.window.rows.is_empty());
    }

    /// frontend-api: no active find session → typed NoFindSession.
    #[test]
    fn query_find_without_session_is_typed_no_find_session() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::Find { offset: 0, len: 10 },
        )
        .expect_err("Query::Find with no session must fail");
        assert_eq!(err.kind, ApiErrorKind::NoFindSession);
    }

    fn expect_multi_rename_preview(
        result: QueryResult,
    ) -> quickthorn_api::MultiRenamePreviewResult {
        match result {
            QueryResult::MultiRenamePreview(preview) => preview,
            other => panic!("expected QueryResult::MultiRenamePreview, got {other:?}"),
        }
    }

    fn multi_rename_panel(
        vfs: Arc<FakeVfs>,
    ) -> (Workspace, Registry<Workspace>, Keymap, tempfile::TempDir) {
        use quickthorn_vfs::VfsProvider;

        let provider = Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>;
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::clone(&provider));
        let mut ws = Workspace::new(table, vp("/left"), vp("/right")).expect("workspace");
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
        let journal_dir = tempfile::tempdir().expect("journal directory");
        let engine = quickthorn_ops::Engine::open_with_provider_identity(
            provider,
            quickthorn_ops::ProviderIdentity::new("fake:multi-rename-preview"),
            quickthorn_ops::Journal::open(journal_dir.path().join("queue.jsonl"))
                .expect("journal opens"),
            ws.job_event_sink(),
        )
        .expect("engine opens");
        ws.attach_engine(Arc::new(engine));
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        (ws, registry, keymap, journal_dir)
    }

    fn select_txt(ws: &mut Workspace, registry: &Registry<Workspace>) {
        handle_command(
            ws,
            registry,
            Command::Execute {
                binding_chord: None,
                id: "select.pattern".into(),
                args: serde_json::json!({ "pattern": "*.txt" }),
            },
        )
        .expect("select.pattern");
    }

    /// frontend-api: unarmed multi-rename query — empty rows, undo flags false.
    #[test]
    fn query_multi_rename_preview_unarmed_is_empty_not_an_error() {
        let vfs = FakeVfs::builder().dir("/left").dir("/right").build();
        let mut ws = workspace(vfs, "/left", "/right");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let preview = expect_multi_rename_preview(
            handle_query(Some(&mut ws), &registry, &keymap, Query::MultiRenamePreview)
                .expect("unarmed MultiRenamePreview must succeed with empty data"),
        );
        assert!(preview.rows.is_empty(), "no preview yet → empty rows");
        assert_eq!(preview.apply_job_id, None);
        assert!(!preview.undo_slot_armed);
        assert!(!preview.apply_job_completed);
    }

    /// frontend-api: after preview dispatch, wire rows match fixture
    /// sources/destinations/statuses.
    #[test]
    fn query_multi_rename_preview_returns_rows_after_preview_command() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/left")
                .dir("/right")
                .file_with_content("/left/alpha.txt", b"a".to_vec())
                .file_with_content("/left/beta.txt", b"b".to_vec())
                .file_with_content("/left/gamma.log", b"g".to_vec())
                .build(),
        );
        // Fixture-derived expectations: replace ".txt" → ".bak" on selected *.txt.
        let expected: Vec<(&str, &str, quickthorn_api::MultiRenamePreviewStatus)> = vec![
            (
                "alpha.txt",
                "alpha.bak",
                quickthorn_api::MultiRenamePreviewStatus::Ok,
            ),
            (
                "beta.txt",
                "beta.bak",
                quickthorn_api::MultiRenamePreviewStatus::Ok,
            ),
        ];

        let (mut ws, registry, keymap, _journal_dir) = multi_rename_panel(vfs);
        select_txt(&mut ws, &registry);
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "file.multi_rename.preview".into(),
                args: serde_json::json!({ "search": ".txt", "replace": ".bak" }),
            },
        )
        .expect("preview");

        let preview = expect_multi_rename_preview(
            handle_query(Some(&mut ws), &registry, &keymap, Query::MultiRenamePreview)
                .expect("MultiRenamePreview after preview command"),
        );

        assert_eq!(preview.rows.len(), expected.len());
        for (row, (src, dst, status)) in preview.rows.iter().zip(expected.iter()) {
            assert_eq!(row.source, *src);
            assert_eq!(row.destination, *dst);
            assert_eq!(row.status, *status);
        }
        assert_eq!(preview.apply_job_id, None);
        assert!(!preview.undo_slot_armed, "preview alone does not arm undo");
        assert!(!preview.apply_job_completed);
    }

    /// frontend-api: an active apply reports its id but global undo stays Busy.
    #[test]
    fn query_multi_rename_preview_armed_incomplete_while_apply_hangs() {
        use quickthorn_testkit::{FaultRule, OpKind};
        use quickthorn_vfs::VfsProvider;

        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/left")
                .dir("/right")
                .file_with_content("/left/alpha.txt", b"a".to_vec())
                .file_with_content("/left/beta.txt", b"b".to_vec())
                .build(),
        );
        let (rule, gate) = FaultRule::hang(OpKind::Rename);
        vfs.schedule(rule.on_path(&vp("/left/alpha.txt")));

        let provider = Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>;
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::clone(&provider));
        let mut ws = Workspace::new(table, vp("/left"), vp("/right")).expect("workspace");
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
        let journal_dir = tempfile::tempdir().expect("journal directory");
        let engine = quickthorn_ops::Engine::open_with_provider_identity(
            provider,
            quickthorn_ops::ProviderIdentity::new("fake:multi-rename-preview-hung"),
            quickthorn_ops::Journal::open(journal_dir.path().join("queue.jsonl"))
                .expect("journal opens"),
            ws.job_event_sink(),
        )
        .expect("engine opens");
        ws.attach_engine(Arc::new(engine));
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        select_txt(&mut ws, &registry);
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "file.multi_rename.apply".into(),
                args: serde_json::json!({ "search": ".txt", "replace": ".bak" }),
            },
        )
        .expect("apply must submit");

        assert!(
            gate.wait_until_entered(Duration::from_secs(5)),
            "apply rename must enter the hang"
        );

        let preview = expect_multi_rename_preview(
            handle_query(Some(&mut ws), &registry, &keymap, Query::MultiRenamePreview)
                .expect("MultiRenamePreview mid-apply must answer"),
        );
        assert!(
            !preview.undo_slot_armed,
            "active file work makes global undo Busy"
        );
        assert!(
            preview.apply_job_id.is_some(),
            "apply id must be observable"
        );
        assert!(
            !preview.apply_job_completed,
            "hung apply must report apply_job_completed=false"
        );
        assert!(
            !preview.rows.is_empty(),
            "apply stores preview rows; got {}",
            preview.rows.len()
        );

        gate.release();
        // Drain the job so the hang does not leak into other tests.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let jobs =
                match handle_query(Some(&mut ws), &registry, &keymap, Query::Jobs).expect("jobs") {
                    QueryResult::Jobs(j) => j,
                    other => panic!("expected Jobs, got {other:?}"),
                };
            if jobs.iter().all(|j| j.state.is_terminal()) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "apply never finished after release"
            );
            std::thread::yield_now();
        }
    }

    /// frontend-api: after apply settles Completed → armed and completed.
    #[test]
    fn query_multi_rename_preview_armed_complete_after_apply_settles() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/left")
                .dir("/right")
                .file_with_content("/left/alpha.txt", b"a".to_vec())
                .file_with_content("/left/beta.txt", b"b".to_vec())
                .build(),
        );
        let (mut ws, registry, keymap, _journal_dir) = multi_rename_panel(vfs);
        select_txt(&mut ws, &registry);
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "file.multi_rename.apply".into(),
                args: serde_json::json!({ "search": ".txt", "replace": ".bak" }),
            },
        )
        .expect("apply");

        let deadline = Instant::now() + Duration::from_secs(5);
        let preview = loop {
            let preview = expect_multi_rename_preview(
                handle_query(Some(&mut ws), &registry, &keymap, Query::MultiRenamePreview)
                    .expect("MultiRenamePreview after completed apply"),
            );
            if preview.undo_slot_armed {
                break preview;
            }
            assert!(
                Instant::now() < deadline,
                "completed apply never became the global Ready owner"
            );
            std::thread::yield_now();
        };
        assert!(
            preview.apply_job_id.is_some(),
            "apply id must survive completion"
        );
        assert!(preview.undo_slot_armed);
        assert!(
            preview.apply_job_completed,
            "Completed apply job must set apply_job_completed"
        );
        assert_eq!(
            preview.rows.len(),
            2,
            "fixture selected two .txt files; rows must survive apply"
        );
    }

    /// Task 8's "workspace-optional" follow-up: `Query::Commands` needs no
    /// live workspace at all — dispatched here with `workspace: None`, not
    /// `Some(&ws)`, since registry metadata has nothing to do with any open
    /// directory. If this ever required `Some`, a consumer that only wants
    /// the command catalog (a palette warming up before any workspace
    /// exists) would have no way to ask for it without fabricating one.
    #[test]
    fn query_commands_enumerates_the_registry_with_bindings_and_needs_no_workspace() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let result = handle_query(None, &registry, &keymap, Query::Commands { query: None })
            .expect("query must succeed with no workspace at all");
        let commands = match result {
            QueryResult::Commands(commands) => commands,
            other => panic!("expected QueryResult::Commands, got {other:?}"),
        };
        assert_eq!(
            commands.len(),
            registry.enumerate().len(),
            "Query::Commands must enumerate the whole registry"
        );
        let nav_parent = commands
            .iter()
            .find(|c| c.id == "nav.parent")
            .expect("nav.parent must be present");
        assert_eq!(
            nav_parent.bindings,
            vec!["Backspace".to_string(), "Ctrl+PgUp".to_string()],
            "nav.parent is bound at BOTH chords in the shipped keymap — reporting only \
             one (e.g. the catalog's single default_binding hint) would be exactly the \
             gap this field exists to close"
        );
        assert_eq!(nav_parent.category, quickthorn_api::Category::Navigation);

        // Finding 6: a generic palette needs to discover a command's
        // argument shape, not just its id/title — `hotlist.go` takes a
        // stable `id` or unambiguous legacy `name`, both discoverable in its schema.
        let hotlist_go = commands
            .iter()
            .find(|c| c.id == "hotlist.go")
            .expect("hotlist.go must be present");
        assert_eq!(
            hotlist_go.args_schema["anyOf"],
            serde_json::json!([
                {"$ref":"#/definitions/HotlistGoArgs"}, {"type":"null"}
            ])
        );
        for field in ["id", "name"] {
            assert_eq!(
                hotlist_go.args_schema.pointer(&format!(
                    "/definitions/HotlistGoArgs/properties/{field}/type"
                )),
                Some(&serde_json::json!(["string", "null"]))
            );
        }

        // A no-argument command's schema must be present too (not merely
        // absent/null-shaped by omission) — `nav.parent` takes `NoArgs`.
        assert!(
            !nav_parent.args_schema.is_null(),
            "even a no-argument command must carry a real (non-null) schema document"
        );
    }

    /// UX-16 (K4): the palette sends no arguments, so it must learn which
    /// commands cannot run that way from the registry's own argument check,
    /// and which null-accepting commands are plumbing from the catalog.
    #[test]
    fn query_commands_marks_commands_that_cannot_run_without_arguments() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let QueryResult::Commands(commands) =
            handle_query(None, &registry, &keymap, Query::Commands { query: None })
                .expect("commands query")
        else {
            panic!("expected QueryResult::Commands");
        };
        let info = |id: &str| {
            commands
                .iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("{id} must be registered"))
        };
        for id in [
            "connections.attempt.begin",
            "connections.attempt.retry_open",
            "select.context_validate",
            "select.context_release",
            "cursor.to",
            "tab.activate",
        ] {
            assert!(
                info(id).requires_arguments,
                "{id} needs arguments the palette cannot supply"
            );
        }
        for id in [
            "nav.parent",
            "file.multi_rename.apply",
            "hotlist.go",
            "ui.theme_cycle",
        ] {
            assert!(
                !info(id).requires_arguments,
                "{id} runs with null arguments"
            );
            assert!(!info(id).internal, "{id} is a user command");
        }
        // Plumbing that accepts null still must not reach the palette.
        for id in [
            "select.context_prepare",
            "file.clipboard_offer_lost",
            "connections.list",
            "connections.attempt.cancel",
        ] {
            assert!(info(id).internal, "{id} is frontend plumbing");
        }
    }

    /// The mutation-testing guard for the fifth boundary finding:
    /// `CommandInfo.bindings` must report EVERY chord a command is bound at,
    /// not a single representative one — a command palette rendering only
    /// one would show a shortcut as unbound when it actually works, and for
    /// `nav.parent` that missing chord is `Ctrl+PgUp`, the Total Commander
    /// muscle memory P3 exists to preserve. Also pins the empty-vs-`[""]`
    /// shape for a genuinely unbound command (`hotlist.add` — added from
    /// inside the `Ctrl+D` popup, never via its own chord, per
    /// `catalog.rs`), and that the set is sorted deterministically.
    #[test]
    fn query_commands_reports_every_bound_chord_not_just_one() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let commands = match handle_query(None, &registry, &keymap, Query::Commands { query: None })
            .expect("query must succeed")
        {
            QueryResult::Commands(commands) => commands,
            other => panic!("expected QueryResult::Commands, got {other:?}"),
        };

        let nav_parent = commands
            .iter()
            .find(|c| c.id == "nav.parent")
            .expect("nav.parent must be present");
        assert_eq!(
            nav_parent.bindings,
            vec!["Backspace".to_string(), "Ctrl+PgUp".to_string()],
            "both of nav.parent's real chords must be reported, sorted lexicographically"
        );

        let hotlist_add = commands
            .iter()
            .find(|c| c.id == "hotlist.add")
            .expect("hotlist.add must be present");
        assert_eq!(
            hotlist_add.bindings,
            Vec::<String>::new(),
            "an unbound command must report an EMPTY vector, not a vector holding one \
             empty string"
        );
    }

    /// The mutation-testing guard the group brief calls out by name:
    /// `Query::Commands`'s fuzzy `query` must actually narrow the result
    /// over the wire, not merely be accepted and ignored — asserted as an
    /// anti-no-op (strictly fewer results than the unfiltered enumeration),
    /// same shape as `quickthorn-cli`'s own `commands list --query` guard.
    #[test]
    fn query_commands_fuzzy_query_narrows_the_result_over_the_wire() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let full = match handle_query(None, &registry, &keymap, Query::Commands { query: None })
            .expect("query must succeed")
        {
            QueryResult::Commands(commands) => commands,
            other => panic!("expected QueryResult::Commands, got {other:?}"),
        };

        let narrowed = match handle_query(
            None,
            &registry,
            &keymap,
            Query::Commands {
                query: Some("swppn".to_string()),
            },
        )
        .expect("query must succeed")
        {
            QueryResult::Commands(commands) => commands,
            other => panic!("expected QueryResult::Commands, got {other:?}"),
        };

        assert!(
            narrowed.iter().any(|c| c.id == "panel.swap"),
            "panel.swap (title \"Swap Panes\") must match the fuzzy query `swppn`, got: {narrowed:?}"
        );
        assert!(
            narrowed.len() < full.len(),
            "a real fuzzy filter must narrow the result count ({} of {}), not return everything \
             regardless of `query`",
            narrowed.len(),
            full.len()
        );
    }

    /// The mutation-testing guard the group brief calls out by name:
    /// `Query::ResolveChord` must distinguish `Pending` from `Unbound` —
    /// collapsing them would break multi-key chords for any frontend using
    /// them. Uses a hand-built two-chord-sequence keymap (the shipped
    /// default has none) so `Pending` is genuinely reachable.
    #[test]
    fn resolve_chord_distinguishes_pending_from_unbound_and_resolves_the_full_sequence() {
        let registry = build_registry().expect("registry must build");
        let toml = r#"
            [[binding]]
            chord = "Ctrl+K, Ctrl+S"
            command = "nav.parent"
        "#;
        let keymap = crate::keymap::load_keymap(toml, &crate::command::phase2a_commands())
            .expect("hand-built keymap must load");

        let first_key = handle_query(
            None,
            &registry,
            &keymap,
            Query::ResolveChord {
                sequence: vec!["Ctrl+K".to_string()],
            },
        )
        .expect("query must succeed with no workspace at all");
        assert_eq!(
            first_key,
            QueryResult::ChordResolution(quickthorn_api::ChordResolution::Pending),
            "the first key of a two-key binding must report Pending, not Unbound"
        );

        let completed = handle_query(
            None,
            &registry,
            &keymap,
            Query::ResolveChord {
                sequence: vec!["Ctrl+K".to_string(), "Ctrl+S".to_string()],
            },
        )
        .expect("query must succeed");
        assert_eq!(
            completed,
            QueryResult::ChordResolution(quickthorn_api::ChordResolution::Command {
                id: "nav.parent".to_string(),
                args: serde_json::Value::Null,
            })
        );

        let wrong_second_key = handle_query(
            None,
            &registry,
            &keymap,
            Query::ResolveChord {
                sequence: vec!["Ctrl+K".to_string(), "F1".to_string()],
            },
        )
        .expect("query must succeed");
        assert_eq!(
            wrong_second_key,
            QueryResult::ChordResolution(quickthorn_api::ChordResolution::Unbound),
            "a wrong second key must report Unbound, distinctly from Pending"
        );
    }

    /// A syntactically invalid chord in the sequence is a typed error, not
    /// silently treated as Unbound.
    #[test]
    fn resolve_chord_with_an_unparseable_chord_is_a_typed_error() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(
            None,
            &registry,
            &keymap,
            Query::ResolveChord {
                sequence: vec!["Ctrl+Bogus".to_string()],
            },
        )
        .expect_err("an unparseable chord must be rejected");
        assert_eq!(err.kind, ApiErrorKind::InvalidChord);
    }

    /// Workspace-scoped queries must still be REFUSED with `None` — the
    /// other half of the workspace-optional split: `ListWindow`/`Workspace`/
    /// `Hotlist`/`Locations`/`TabHistory`/`CursorPath` are meaningless
    /// without one, so `handle_query` must not quietly answer with
    /// empty/default data.
    ///
    /// The three job queries joined that list in task 9.12: the queue they
    /// read hangs off the workspace, so with none there is no engine to ask —
    /// and an empty queue is exactly what a real, idle one answers, which is
    /// the "quietly answer with default data" failure this test exists to
    /// stop.
    #[test]
    fn workspace_scoped_queries_reject_a_missing_workspace() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(None, &registry, &keymap, Query::Workspace)
            .expect_err("Query::Workspace must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::hotlist())
            .expect_err("Query::Hotlist must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::Locations)
            .expect_err("Query::Locations must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::TabHistory)
            .expect_err("Query::TabHistory must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::CursorPath)
            .expect_err("Query::CursorPath must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::View { offset: 0, len: 10 })
            .expect_err("Query::View must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(
            None,
            &registry,
            &keymap,
            Query::QuickView { offset: 0, len: 10 },
        )
        .expect_err("Query::QuickView must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::Find { offset: 0, len: 10 })
            .expect_err("Query::Find must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::MultiRenamePreview)
            .expect_err("Query::MultiRenamePreview must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, Query::Connections)
            .expect_err("Query::Connections must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let err = handle_query(None, &registry, &keymap, list_window(TabId::new(0), 0, 10))
            .expect_err("Query::ListWindow must require a live workspace");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);

        let job = quickthorn_api::JobId::new(1);
        for query in [
            Query::Jobs,
            Query::Job { job },
            Query::JobErrors {
                job,
                offset: 0,
                len: 10,
            },
        ] {
            let err = handle_query(None, &registry, &keymap, query.clone())
                .expect_err("a job query must require a live workspace");
            assert_eq!(err.kind, ApiErrorKind::NoWorkspace, "for {query:?}");
        }
    }

    /// Wire `JobSubmission::Trash` becomes engine `JobRequest::Trash` with
    /// the same targets — the only mapping work is path parsing.
    #[test]
    fn trash_submission_maps_to_a_trash_request() {
        let request = to_job_request(JobSubmission::Trash {
            targets: vec![
                quickthorn_api::VPathRepr::from("/a.txt"),
                quickthorn_api::VPathRepr::from("/nested/b"),
            ],
        })
        .expect("valid paths must map");
        assert_eq!(request.verb(), "trash");
        match request {
            quickthorn_ops::JobRequest::Trash { targets } => {
                assert_eq!(
                    targets.iter().map(|p| p.display()).collect::<Vec<_>>(),
                    vec!["/a.txt".to_owned(), "/nested/b".to_owned()]
                );
            }
            other => panic!("expected Trash, got {other:?}"),
        }
    }

    /// Wire `JobSubmission::CreateFile` becomes engine `JobRequest::CreateFile`.
    #[test]
    fn create_file_submission_maps_to_a_create_file_request() {
        let request = to_job_request(JobSubmission::CreateFile {
            path: quickthorn_api::VPathRepr::from("/pane/new.txt"),
        })
        .expect("valid path must map");
        assert_eq!(request.verb(), "create-file");
        match request {
            quickthorn_ops::JobRequest::CreateFile { path } => {
                assert_eq!(path.display(), "/pane/new.txt");
            }
            other => panic!("expected CreateFile, got {other:?}"),
        }
    }

    /// Task 9.12: a VFS failure noticed by the queue reaches the wire as a VFS
    /// failure — `kind: Vfs` with the failing path in `target` — and not as a
    /// stringly `Ops` a frontend would have to read prose out of.
    ///
    /// Asserted on [`from_ops`] directly rather than through a dispatched
    /// `SubmitJob`, because no engine call reachable from the dispatch layer
    /// returns [`quickthorn_ops::OpsError::Vfs`] today: `Engine::submit` fails only
    /// through `plan::scan` (`InvalidRequest`) or the journal (`Journal`), and
    /// the one producer of the `Vfs` variant — `plan::expand_move`, the
    /// cross-device move fallback — runs on the worker thread mid-job, where
    /// its failure becomes an item failure rather than a refused command. So
    /// the conversion is pinned where it lives; a dispatch-level test would
    /// have had to fabricate the error anyway, one layer further from the
    /// thing being checked.
    #[test]
    fn an_engine_failure_that_is_really_a_vfs_failure_keeps_its_kind_and_target() {
        let vfs = from_ops(quickthorn_ops::OpsError::Vfs(
            quickthorn_vfs::VfsError::NotFound {
                path: "/src/gone.txt".to_owned(),
            },
        ));
        assert!(
            matches!(vfs, CoreError::Vfs(_)),
            "a VFS failure must not be flattened into Ops, got {vfs:?}"
        );
        let wire = ApiError::from(vfs);
        assert_eq!(wire.kind, ApiErrorKind::Vfs);
        assert_eq!(
            wire.target.as_deref(),
            Some("/src/gone.txt"),
            "the failing path must survive onto the wire, not be buried in prose"
        );

        // The other variants are about the queue, not about a path.
        let queue = from_ops(quickthorn_ops::OpsError::InvalidRequest {
            message: "a job needs at least one source".to_owned(),
        });
        let wire = ApiError::from(queue);
        assert_eq!(wire.kind, ApiErrorKind::Ops);
        assert!(wire.reason.contains("at least one source"));
    }

    #[test]
    fn undo_submission_variants_map_without_parsing_display_text() {
        let consuming = ApiError::from(from_ops(quickthorn_ops::UndoSubmitError::Consuming.into()));
        assert_eq!(consuming.kind, ApiErrorKind::UndoBusy);

        let no_journal = ApiError::from(from_ops(
            quickthorn_ops::UndoSubmitError::PersistenceUnavailable.into(),
        ));
        assert_eq!(no_journal.kind, ApiErrorKind::UndoUnsupported);
        let unsupported_plan = ApiError::from(from_ops(
            quickthorn_ops::UndoSubmitError::Plan(
                quickthorn_ops::ReversePlanError::UnsupportedEffect { effect_index: 2 },
            )
            .into(),
        ));
        assert_eq!(unsupported_plan.kind, ApiErrorKind::UndoUnsupported);

        let changed = ApiError::from(from_ops(
            quickthorn_ops::UndoSubmitError::Preflight {
                target: Some(vp("/changed.txt")),
                source: quickthorn_ops::ReversePreflightError::Refused {
                    item_index: 0,
                    reason: quickthorn_ops::ReverseRefusal::Stale,
                },
            }
            .into(),
        ));
        assert_eq!(changed.kind, ApiErrorKind::UndoStaleState);
        assert_eq!(changed.target.as_deref(), Some("/changed.txt"));

        let unsupported_guard = ApiError::from(from_ops(
            quickthorn_ops::UndoSubmitError::Preflight {
                target: Some(vp("/remote.txt")),
                source: quickthorn_ops::ReversePreflightError::Refused {
                    item_index: 0,
                    reason: quickthorn_ops::ReverseRefusal::Unsupported,
                },
            }
            .into(),
        ));
        assert_eq!(unsupported_guard.kind, ApiErrorKind::UndoUnsupported);
    }

    #[test]
    fn redo_submission_variants_map_to_redo_kinds_without_parsing_display_text() {
        let redo = |error: quickthorn_ops::RedoSubmitError| {
            ApiError::from(from_ops(quickthorn_ops::OpsError::Redo(error)))
        };
        let cases = [
            (
                quickthorn_ops::RedoSubmitError::Empty,
                ApiErrorKind::RedoEmpty,
            ),
            (
                quickthorn_ops::RedoSubmitError::Busy,
                ApiErrorKind::RedoBusy,
            ),
            (
                quickthorn_ops::RedoSubmitError::Consuming,
                ApiErrorKind::RedoBusy,
            ),
            (
                quickthorn_ops::RedoSubmitError::Unavailable {
                    reason: "Split cannot be redone".to_owned(),
                },
                ApiErrorKind::RedoUnsupported,
            ),
            (
                quickthorn_ops::RedoSubmitError::PersistenceUnavailable,
                ApiErrorKind::RedoUnsupported,
            ),
            (
                quickthorn_ops::RedoSubmitError::ProviderIdentityUnavailable,
                ApiErrorKind::RedoUnsupported,
            ),
            (
                quickthorn_ops::RedoSubmitError::Plan(
                    quickthorn_ops::ReversePlanError::UnsupportedEffect { effect_index: 1 },
                ),
                ApiErrorKind::RedoUnsupported,
            ),
        ];
        for (error, kind) in cases {
            let wire = redo(error);
            assert_eq!(wire.kind, kind, "{wire:?}");
            assert!(wire.reason.contains("redo"), "{wire:?}");
        }

        let changed = redo(quickthorn_ops::RedoSubmitError::Preflight {
            target: Some(vp("/changed.txt")),
            source: quickthorn_ops::ReversePreflightError::Refused {
                item_index: 0,
                reason: quickthorn_ops::ReverseRefusal::Stale,
            },
        });
        assert_eq!(changed.kind, ApiErrorKind::RedoStaleState);
        assert_eq!(changed.target.as_deref(), Some("/changed.txt"));
        let guarded = redo(quickthorn_ops::RedoSubmitError::Preflight {
            target: Some(vp("/remote.txt")),
            source: quickthorn_ops::ReversePreflightError::Refused {
                item_index: 0,
                reason: quickthorn_ops::ReverseRefusal::Unsupported,
            },
        });
        assert_eq!(guarded.kind, ApiErrorKind::RedoUnsupported);
    }

    #[test]
    fn to_api_event_tags_a_listing_update_with_its_pane_and_tab() {
        use crate::session::ListingUpdated;
        use crate::workspace::WorkspaceEvent;

        let tagged = TaggedEvent::Listing {
            side: PaneSide::Right,
            tab: TabId::new(9),
            event: WorkspaceEvent::Listing(ListingUpdated {
                generation: 4,
                total: 2,
            }),
        };
        let event = to_api_event(tagged).expect("a Listing event must map to Some(Event)");
        assert_eq!(
            event,
            Event::ListingUpdated {
                pane: PaneSide::Right,
                tab: TabId::new(9),
                generation: 4,
                total: 2,
            }
        );
    }

    #[test]
    fn to_api_event_maps_a_global_locations_change_without_pane_or_tab() {
        let tagged = TaggedEvent::LocationsChanged { generation: 11 };
        assert_eq!(tagged.side(), None);
        assert_eq!(tagged.tab(), None);
        assert_eq!(
            to_api_event(tagged),
            Some(Event::LocationsChanged { generation: 11 })
        );
    }

    #[test]
    fn a_consumer_that_discards_a_locations_event_recovers_the_current_snapshot_by_querying() {
        let vfs = FakeVfs::builder().dir("/").build();
        let mut ws = workspace(vfs, "/", "/");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let service = quickthorn_platform::discovery::DiscoveredService {
            instance_name: "late-dev-box".into(),
            service_type: quickthorn_platform::discovery::SERVICE_TYPE_SFTP_SSH.into(),
            host: "late-dev-box.local.".into(),
            port: 2222,
            txt: std::collections::HashMap::new(),
        };
        ws.set_discovery_probe(Arc::new(
            quickthorn_platform::discovery::FakeDiscovery::with_services(vec![service]),
        ));

        let refreshed = ws.discover_services(1);
        assert_eq!(refreshed.candidates.len(), 1, "the cached snapshot changed");

        let discarded_events = ws.subscribe();
        ws.global_event_sender()
            .send(TaggedEvent::LocationsChanged { generation: 1 })
            .expect("publish the invalidation that this consumer will miss");
        drop(discarded_events);

        let queried = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::DiscoveredLocations,
        )
        .expect("the recovery query must succeed");
        let QueryResult::DiscoveredLocations(snapshot) = queried else {
            panic!("expected DiscoveredLocations, got {queried:?}");
        };
        assert_eq!(snapshot.candidates.len(), 1);
        assert_eq!(snapshot.candidates[0].instance_name, "late-dev-box");
        assert_eq!(snapshot.candidates[0].host, "late-dev-box.local.");
        assert_eq!(snapshot.candidates[0].port, 2222);
        assert!(snapshot.errors.is_empty());
    }

    /// Task 7.8 / ADR-0004: a consumer that MISSES an event still recovers
    /// current state by re-querying the affected tab — no state is
    /// reachable only through the event stream.
    ///
    /// Independent-review fix-round finding (still honored, see below): an
    /// earlier version of this test never touched any event stream at all,
    /// making it indistinguishable from (and a near-duplicate of)
    /// `set_filter_command_narrows_window_and_total` — it would pass
    /// identically even if the event bus were entirely broken, since
    /// nothing here checked that an event existed to be missed. That finding
    /// was fixed by reading and discarding a REAL event off `ws.events()`
    /// (the workspace bus) before asserting recovery — which held until a
    /// LATER fix-round finding: `ws.events()` is fed by a separate pump
    /// thread relaying the session's own event across a genuine, real-time
    /// thread hop, and this test bounded that read with a 5s
    /// `recv_timeout` — a single, unretried wait whose pass/fail was a race
    /// against real OS thread scheduling, not a property of the code. Under
    /// a heavily parallel combined `cargo test -p quickthorn-api -p quickthorn-core
    /// -p quickthorn-cli`, it measurably flaked (~1 run in 3) — exactly what
    /// `AGENTS.md` calls a bug in the test, not something to raise the
    /// timeout on or quarantine (P4).
    ///
    /// Both findings are honored at once by splitting the ONE fact the
    /// original combined test proved into two, at the layer where each is
    /// actually decidable:
    /// - "SetFilter really emits an event, not nothing" is now
    ///   [`crate::session::tests::set_filter_synchronously_queues_a_listing_updated_before_returning`],
    ///   proved WITHOUT any wait at all — one thread hop earlier (the
    ///   session's own channel, not the bus), where the send is provably
    ///   synchronous with the call that triggers it, not merely usually-fast.
    /// - "A missed event costs nothing" is THIS test: it dispatches
    ///   `SetFilter` and deliberately never reads `ws.events()` at all — no
    ///   receiving, so nothing to time out waiting for — then asserts the
    ///   re-query reflects the change, on data (row NAMES) `Event::ListingUpdated`
    ///   structurally cannot carry (generation/total only per its own doc
    ///   comment), so this could not be satisfied by anything leaking from
    ///   an event even if one were read.
    ///
    /// This is not a reversion to the original, un-discriminating test: that
    /// one asserted recovery with NOTHING anywhere establishing an event
    /// existed to miss. Here, the sibling session-level test carries that
    /// burden, deterministically. The bus/pump forwarding path itself (that
    /// a `TaggedEvent` reaches `ws.events()` tagged with the right pane/tab)
    /// is separately, already covered by
    /// `workspace::events::tests::two_pumps_deliver_independently_tagged_events`
    /// — this test does not need to re-cross that thread boundary to prove
    /// what it's actually about.
    #[test]
    fn a_consumer_that_misses_an_event_recovers_current_state_by_requerying() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/skip.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let tab_id = ws.column(PaneSide::Left).active().id();

        // Deliberately never touch `ws.events()` anywhere in this test —
        // see the doc comment above for why, and where the "an event
        // really was emitted" half of this property is proved instead.
        handle_command(
            &mut ws,
            &registry,
            Command::SetFilter {
                pattern: "keep".into(),
            },
        )
        .expect("SetFilter dispatch should succeed");

        // Recovery: re-querying the SAME tab must reflect the change
        // anyway — including row NAMES, which `Event::ListingUpdated`
        // cannot carry at all (generation/total only), so this could not
        // have been satisfied by anything leaking from a missed event.
        let window = expect_window(
            handle_query(
                Some(&mut ws),
                &registry,
                &keymap,
                list_window(tab_id, 0, 10),
            )
            .expect("query must succeed"),
        );
        assert_eq!(
            window.total, 1,
            "state must be recoverable by re-querying even though no event was ever read"
        );
        assert_eq!(
            window.rows.into_iter().map(|r| r.name).collect::<Vec<_>>(),
            vec!["..", "keep.txt"],
            "row names specifically — data a dropped event never carried in the first place"
        );
    }

    // --------------------------------------------------------- settings ---

    /// `Command::UpdateSettings` naming only `theme`/`first_run_seen`,
    /// leaving every task-1.3 field `None` — the shape every pre-1.3
    /// settings test uses.
    fn update_settings_command(theme: Option<&str>, first_run_seen: Option<bool>) -> Command {
        Command::UpdateSettings {
            quick_search: None,
            theme: theme.map(str::to_owned),
            first_run_seen,
            pane_split_percent: None,
            column_widths: None,
            fn_bar_hidden: None,
            dock: Box::default(),
            preset: None,
            editor: None,
            editor_rules: None,
            open_created_file_in_editor: None,
            default_mode: None,
            wrap_f3: None,
            wrap_quick_view: None,
            maximized_f3: None,
            show_hidden: None,
            sort_key: None,
            sort_direction: None,
            confirm_permanent_delete: None,
            confirm_trash: None,
            offer_elevated_retry: None,
            density: None,
            icon_size: None,
            cursor_style: None,
            selection_style: None,
            selection_opacity: None,
            record_recent_searches: None,
            use_system_index: None,
            record_health: None,
            record_recent_folders: None,
            folder_suggestions: None,
            suggest_network_folders: None,
            suggest_removable_folders: None,
            suggestion_exclusions: None,
            project_places: None,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
        }
    }

    fn temp_settings_store(body: &str) -> (tempfile::TempDir, crate::SettingsStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, body).expect("write settings fixture");
        (dir, crate::SettingsStore::at(path))
    }

    /// Builds a full [`quickthorn_api::SettingsSnapshot`] with every non-`ui`
    /// section at its schema default — matching what a `settings.toml`
    /// fixture carrying only `[ui]` loads as (task 1.1's defaults). Existing
    /// callers that only vary `theme`/`first_run_seen` keep working
    /// unchanged; [`full_settings_snapshot`] is for tests that vary the new
    /// sections too.
    fn settings_snapshot(
        theme: quickthorn_api::ThemeChoice,
        first_run_seen: bool,
    ) -> quickthorn_api::SettingsSnapshot {
        full_settings_snapshot(
            theme,
            first_run_seen,
            quickthorn_api::KeymapPreset::QuickthornDefault,
            "",
            quickthorn_api::ViewerDefaultMode::Auto,
            false,
            quickthorn_api::SortKey::Name,
            quickthorn_api::SortDirection::Asc,
            true,
            true,
        )
    }

    /// Every settings field, explicit — the fixture task 1.3's new-section
    /// tests build their expected snapshot from, never from a value quoted
    /// in a brief.
    #[allow(clippy::too_many_arguments)]
    fn full_settings_snapshot(
        theme: quickthorn_api::ThemeChoice,
        first_run_seen: bool,
        preset: quickthorn_api::KeymapPreset,
        editor: &str,
        default_mode: quickthorn_api::ViewerDefaultMode,
        show_hidden: bool,
        sort_key: quickthorn_api::SortKey,
        sort_direction: quickthorn_api::SortDirection,
        confirm_permanent_delete: bool,
        confirm_trash: bool,
    ) -> quickthorn_api::SettingsSnapshot {
        quickthorn_api::SettingsSnapshot {
            archive: Default::default(),
            performance: Default::default(),
            clipboard: Default::default(),
            updates: Default::default(),
            history: Default::default(),
            ops: Default::default(),
            transfer: Some(quickthorn_api::TransferSettingsSnapshot::default()),
            favorites: quickthorn_api::FavoritesSettingsSnapshot::default(),
            ui: quickthorn_api::UiSettingsSnapshot {
                folder_tree: quickthorn_api::FolderTreeLayout::Off,
                context_menu: quickthorn_api::ContextMenuMode::Quickthorn,
                mouse_back_button: quickthorn_api::MouseBackButton::Previous,
                right_click_selects: false,
                exact_sizes: false,
                date_format: "standard".into(),
                time_format: Default::default(),
                folder_brackets: false,
                confirm_drop: false,
                keep_marks: false,
                rename_selects_extension: false,
                theme,
                first_run_seen,
                pane_split_percent: crate::settings::PANE_SPLIT_DEFAULT_PERCENT,
                fn_bar_hidden: false,
                command_dock: true,
                density: quickthorn_api::DensityChoice::Default,
                column_widths: None,
                icon_size: quickthorn_api::IconSizeChoice::Medium,
                cursor_style: quickthorn_api::CursorStyleChoice::Outline,
                selection_style: quickthorn_api::SelectionStyleChoice::Fill,
                selection_opacity: 100,
                row_hover: true,
                row_hover_color: quickthorn_api::RowHoverColorChoice::Subtle,
                background: Default::default(),
                accent: "brass".to_owned(),
                system_dark_theme: Default::default(),
                accent_colors: crate::accent::resolve_accent_colors("brass", Default::default())
                    .ok(),
                // The fixtures write a settings file, and a file without the
                // key loads as Outline on every platform.
                file_icon_set: quickthorn_api::IconSet::Outline,
                toolbar_icon_set: Default::default(),
                folder_color: String::new(),
                native_app_icons: true,
                icon_pack: Default::default(),
                pinned_commands: Vec::new(),
                auto_view: false,
                thumbnail_size: quickthorn_api::ThumbnailSize::Medium,
                thumbnail_cache_max_mb: crate::settings::THUMBNAIL_CACHE_DEFAULT_MB,
                default_column_set: quickthorn_api::ColumnSetId::Default,
            },
            keymap: quickthorn_api::KeymapSettingsSnapshot {
                quick_search: Default::default(),
                preset,
            },
            tools: quickthorn_api::ToolsSettingsSnapshot {
                editor: editor.to_owned(),
                shell: None,
                terminal: None,
                editor_rules: Vec::new(),
                editor_line_args: None,
                open_created_file_in_editor: false,
                remote_edit_sync_mode: quickthorn_api::RemoteEditSyncMode::Prompt,
                remote_edit_max_bytes: quickthorn_api::DEFAULT_REMOTE_EDIT_MAX_BYTES,
            },
            viewer: quickthorn_api::ViewerSettingsSnapshot {
                default_mode,
                wrap_f3: false,
                wrap_quick_view: false,
                maximized_f3: false,
            },
            panel: quickthorn_api::PanelSettingsSnapshot {
                show_hidden,
                sort_key,
                sort_direction,
            },
            safety: quickthorn_api::SafetySettingsSnapshot {
                confirm_permanent_delete,
                confirm_trash,
                offer_elevated_retry: true,
            },
            find: quickthorn_api::FindSettingsSnapshot::default(),
            navigation: quickthorn_api::NavigationSettingsSnapshot::default(),
        }
    }

    /// `Query::Settings` answers with the store's CURRENT contents. The
    /// fixture's values differ from every default (`dark`, not `system`;
    /// `true`, not `false`), so a handler that returned defaults instead of
    /// reading the store would fail here.
    #[test]
    fn settings_query_returns_the_stores_current_values() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) =
            temp_settings_store("version = 1\n[ui]\ntheme = \"dark\"\nfirst_run_seen = true\n");
        ws.set_settings_store(store);

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        assert_eq!(
            result,
            QueryResult::Settings(settings_snapshot(quickthorn_api::ThemeChoice::Dark, true)),
            "the query must reflect the stored file, not defaults"
        );
    }

    /// frontend-api spec scenario: a partial update writes only the named
    /// field; a field absent from the command is left untouched. The fixture
    /// starts at NON-default values on both fields so an implementation that
    /// wrote defaults for absent fields would be caught. Both directions are
    /// exercised (flag-only update, then theme-only update).
    #[test]
    fn update_settings_touches_only_the_named_fields() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) =
            temp_settings_store("version = 1\n[ui]\ntheme = \"dark\"\nfirst_run_seen = false\n");
        let path = store.path().to_owned();
        ws.set_settings_store(store);

        // Name only `first_run_seen`: theme must stay `dark`.
        handle_command(
            &mut ws,
            &registry,
            update_settings_command(None, Some(true)),
        )
        .expect("partial update must succeed");
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        assert_eq!(
            result,
            QueryResult::Settings(settings_snapshot(quickthorn_api::ThemeChoice::Dark, true)),
            "an update naming only first_run_seen must leave the theme alone"
        );

        // Name only `theme`: first_run_seen must stay `true`.
        handle_command(
            &mut ws,
            &registry,
            update_settings_command(Some("night-quickthorn"), None),
        )
        .expect("theme-only update must succeed");
        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        assert_eq!(
            result,
            QueryResult::Settings(settings_snapshot(
                quickthorn_api::ThemeChoice::NightQuickthorn,
                true
            )),
            "an update naming only the theme must leave first_run_seen alone"
        );

        let on_disk = std::fs::read_to_string(&path).expect("read settings file");
        assert!(
            on_disk.contains("theme = \"night-quickthorn\"")
                && on_disk.contains("first_run_seen = true"),
            "the file on disk must show the same state the query reports, got:\n{on_disk}"
        );
    }

    /// frontend-api spec scenario: a theme outside
    /// `system | dark | light | night-quickthorn` is refused with a typed error and
    /// the stored settings are unchanged — including the VALID field sent in
    /// the same command (the update is all-or-nothing).
    #[test]
    fn update_settings_with_an_invalid_theme_is_rejected_leaving_the_store_untouched() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) =
            temp_settings_store("version = 1\n[ui]\ntheme = \"dark\"\nfirst_run_seen = true\n");
        ws.set_settings_store(store);

        let err = handle_command(
            &mut ws,
            &registry,
            update_settings_command(Some("neon"), Some(false)),
        )
        .expect_err("an unknown theme must be refused");
        assert_eq!(err.kind, ApiErrorKind::SettingsUnknownTheme);
        assert_eq!(err.target.as_deref(), Some("neon"));
        assert!(
            err.action.is_some(),
            "an invalid theme has an actionable next step (the valid values)"
        );

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        assert_eq!(
            result,
            QueryResult::Settings(settings_snapshot(quickthorn_api::ThemeChoice::Dark, true)),
            "a refused update must leave the stored settings — all of them — unchanged"
        );
    }

    /// UX-23: dragged column widths persist through `UpdateSettings`, come
    /// back on `Query::Settings`, and an out-of-range width refuses the whole
    /// update (no sibling field written) with a target naming its column.
    #[test]
    fn update_settings_column_widths_round_trip_and_invalid_value_is_atomic() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) = temp_settings_store("version = 1\n[ui]\ntheme = \"dark\"\n");
        ws.set_settings_store(store);
        let settings = |ws: &mut Workspace| {
            let result = handle_query(Some(ws), &registry, &keymap, Query::Settings)
                .expect("Settings query must succeed");
            let QueryResult::Settings(snapshot) = result else {
                panic!("expected settings snapshot");
            };
            snapshot
        };
        assert_eq!(settings(&mut ws).ui.column_widths, None);

        let min = crate::settings::COLUMN_WIDTH_MIN_PX;
        let widths = quickthorn_api::ColumnWidths {
            ext: min + 50,
            size: min + 60,
            modified: min + 120,
        };
        let command: Command = serde_json::from_value(serde_json::json!({
            "UpdateSettings": { "column_widths": widths }
        }))
        .expect("column widths cross the JSON transport");
        handle_command(&mut ws, &registry, command).expect("valid widths must update");
        assert_eq!(settings(&mut ws).ui.column_widths, Some(widths));

        let store_path = ws
            .settings_store()
            .expect("settings store must remain attached")
            .path()
            .to_owned();
        let before = std::fs::read_to_string(&store_path).expect("settings file");
        let too_narrow = min - 1;
        let command: Command = serde_json::from_value(serde_json::json!({
            "UpdateSettings": {
                "theme": "light",
                "column_widths": { "ext": widths.ext, "size": too_narrow, "modified": widths.modified }
            }
        }))
        .expect("an in-u16 narrow width crosses the transport");
        let err = handle_command(&mut ws, &registry, command)
            .expect_err("an out-of-range width must refuse the whole update");
        assert_eq!(err.kind, ApiErrorKind::SettingsInvalidChoice);
        assert_eq!(err.target.as_deref(), Some("ui.column_widths.size"));
        let after = settings(&mut ws);
        assert_eq!(after.ui.column_widths, Some(widths));
        assert_eq!(after.ui.theme, quickthorn_api::ThemeChoice::Dark);
        assert_eq!(
            std::fs::read_to_string(&store_path).expect("settings file"),
            before,
            "a refused update writes nothing"
        );
    }

    #[test]
    fn update_settings_pane_split_round_trips_and_invalid_value_is_atomic() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let starting_percent = crate::settings::PANE_SPLIT_MIN_PERCENT;
        let fixture_percent = starting_percent + 13;
        let (_dir, store) = temp_settings_store(&format!(
            "version = 1\n[ui]\ntheme = \"dark\"\nfirst_run_seen = true\npane_split_percent = {starting_percent}\n"
        ));
        ws.set_settings_store(store);

        handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: Some(i64::from(fixture_percent)),
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: None,
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect("valid pane split must update");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        let QueryResult::Settings(snapshot) = result else {
            panic!("expected settings snapshot");
        };
        assert_eq!(snapshot.ui.pane_split_percent, fixture_percent);
        let store_path = ws
            .settings_store()
            .expect("settings store must remain attached")
            .path()
            .to_owned();
        let stored_before_refusal =
            std::fs::read_to_string(&store_path).expect("settings file before refusal");

        for invalid_percent in [-1_i64, 256] {
            let command: Command = serde_json::from_value(serde_json::json!({
                "UpdateSettings": {
                    "theme": "light",
                    "pane_split_percent": invalid_percent
                }
            }))
            .expect("out-of-range integers must cross the JSON transport");
            let err = handle_command(&mut ws, &registry, command)
                .expect_err("out-of-range pane split must refuse the whole update");
            assert_eq!(err.kind, ApiErrorKind::SettingsInvalidChoice);
            assert_eq!(err.target.as_deref(), Some("ui.pane_split_percent"));

            let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
                .expect("Settings query must succeed after refusal");
            let QueryResult::Settings(snapshot) = result else {
                panic!("expected settings snapshot");
            };
            assert_eq!(snapshot.ui.pane_split_percent, fixture_percent);
            assert_eq!(snapshot.ui.theme, quickthorn_api::ThemeChoice::Dark);
            let stored_after_refusal =
                std::fs::read_to_string(&store_path).expect("settings file after refusal");
            assert_eq!(
                stored_after_refusal, stored_before_refusal,
                "mixed update with invalid split {invalid_percent} must write no sibling field"
            );
        }
    }

    /// Task 1.3: every field task 1.1 added to the settings schema must
    /// genuinely reach the store through `Command::UpdateSettings` and come
    /// back through `Query::Settings` — not parse and get dropped. Every
    /// value differs from its schema default AND from the fixture's
    /// starting value, so a no-op dispatch (or one that silently keeps the
    /// old value) fails this test rather than passing by coincidence.
    #[test]
    fn update_settings_writes_every_new_field_end_to_end() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) = temp_settings_store(
            "version = 1\n\
             [ui]\ntheme = \"dark\"\nfirst_run_seen = true\n\
             [keymap]\npreset = \"quickthorn-default\"\n\
             [tools]\neditor = \"\"\n\
             [viewer]\ndefault_mode = \"auto\"\n\
             [panel]\nshow_hidden = false\nsort_key = \"name\"\nsort_direction = \"asc\"\n\
             [safety]\nconfirm_permanent_delete = true\nconfirm_trash = true\n",
        );
        let path = store.path().to_owned();
        ws.set_settings_store(store);

        handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: Some("vanilla-tc".into()),
                editor: Some("nvim".into()),
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: Some("hex".into()),
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: None,
                show_hidden: Some(true),
                sort_key: Some("size".into()),
                sort_direction: Some("desc".into()),
                confirm_permanent_delete: Some(false),
                confirm_trash: Some(false),
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect("update naming every new field must succeed");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        assert_eq!(
            result,
            QueryResult::Settings(full_settings_snapshot(
                // ui untouched: proves the new fields didn't clobber siblings.
                quickthorn_api::ThemeChoice::Dark,
                true,
                quickthorn_api::KeymapPreset::VanillaTc,
                "nvim",
                quickthorn_api::ViewerDefaultMode::Hex,
                true,
                quickthorn_api::SortKey::Size,
                quickthorn_api::SortDirection::Desc,
                false,
                false,
            )),
            "every new field must reach the store and read back through Query::Settings"
        );

        // The domain side effect, not just an Ok return: the file on disk
        // carries the new values.
        let on_disk = std::fs::read_to_string(&path).expect("read settings file");
        for needle in [
            "preset = \"vanilla-tc\"",
            "editor = \"nvim\"",
            "default_mode = \"hex\"",
            "show_hidden = true",
            "sort_key = \"size\"",
            "sort_direction = \"desc\"",
            "confirm_permanent_delete = false",
            "confirm_trash = false",
        ] {
            assert!(
                on_disk.contains(needle),
                "expected `{needle}` in saved settings file, got:\n{on_disk}"
            );
        }
    }

    #[test]
    fn viewer_wrap_settings_update_preserves_sibling_and_failed_save_is_atomic() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) = temp_settings_store(
            "version = 1\n[viewer]\ndefault_mode = \"auto\"\nwrap_f3 = true\nwrap_quick_view = false\n",
        );
        let path = store.path().to_owned();
        ws.set_settings_store(store);

        let initial = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("read initial settings");
        let QueryResult::Settings(initial) = initial else {
            panic!("expected Settings snapshot");
        };
        assert!(initial.viewer.wrap_f3);
        assert!(!initial.viewer.wrap_quick_view);

        handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: Some(true),
                maximized_f3: None,
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect("update quick-view wrap only");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("read updated settings");
        let QueryResult::Settings(snapshot) = result else {
            panic!("expected Settings snapshot");
        };
        assert!(snapshot.viewer.wrap_f3, "omitted F3 sibling must stay true");
        assert!(snapshot.viewer.wrap_quick_view);

        let before_failed_save = std::fs::read_to_string(&path).expect("read stored settings");
        std::fs::create_dir(path.with_file_name("settings.toml.tmp"))
            .expect("block atomic temp-file write");
        let err = handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: Some(false),
                wrap_quick_view: Some(false),
                maximized_f3: None,
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect_err("blocked temp path must refuse save");
        assert_eq!(err.kind, ApiErrorKind::SettingsIo);
        assert_eq!(
            std::fs::read_to_string(&path).expect("read original after refusal"),
            before_failed_save,
            "failed save must change neither wrap field"
        );
    }

    /// v2-b task 1.1: `viewer.maximized_f3` defaults false when absent,
    /// round-trips independently of its `wrap_f3`/`wrap_quick_view` siblings
    /// through `Query::Settings`, and a rejected write (blocked atomic temp
    /// path, same fixture as the wrap-settings sibling test above) leaves
    /// the prior stored value unchanged.
    #[test]
    fn maximized_f3_updates_independently_and_a_rejected_write_leaves_it_unchanged() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) =
            temp_settings_store("version = 1\n[viewer]\ndefault_mode = \"auto\"\nwrap_f3 = true\n");
        let path = store.path().to_owned();
        ws.set_settings_store(store);

        let initial = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("read initial settings");
        let QueryResult::Settings(initial) = initial else {
            panic!("expected Settings snapshot");
        };
        assert!(
            !initial.viewer.maximized_f3,
            "absent maximized_f3 must default false"
        );

        handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: Some(true),
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect("update maximized_f3 only");

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("read updated settings");
        let QueryResult::Settings(snapshot) = result else {
            panic!("expected Settings snapshot");
        };
        assert!(snapshot.viewer.maximized_f3);
        assert!(
            snapshot.viewer.wrap_f3,
            "unnamed sibling field must keep its stored value"
        );

        let before_failed_save = std::fs::read_to_string(&path).expect("read stored settings");
        std::fs::create_dir(path.with_file_name("settings.toml.tmp"))
            .expect("block atomic temp-file write");
        let err = handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: None,
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: Some(false),
                show_hidden: None,
                sort_key: None,
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect_err("blocked temp path must refuse save");
        assert_eq!(err.kind, ApiErrorKind::SettingsIo);
        assert_eq!(
            std::fs::read_to_string(&path).expect("read original after refusal"),
            before_failed_save,
            "a rejected write must leave the prior stored maximized_f3 value unchanged"
        );
        std::fs::remove_dir(path.with_file_name("settings.toml.tmp"))
            .expect("clean up blocking directory");
        let after_refusal = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("read settings after refused write");
        let QueryResult::Settings(after_refusal) = after_refusal else {
            panic!("expected Settings snapshot");
        };
        assert!(
            after_refusal.viewer.maximized_f3,
            "the prior value (true) must still be reported after the refusal"
        );
    }

    /// The all-or-nothing guard (settings-store spec: "no field of that
    /// update is written") holds across a MIXED command — one valid field
    /// (`editor`) and one invalid field (`sort_key`) in the same
    /// `UpdateSettings`. A validate-as-you-go implementation that saved
    /// after each field would leave `editor` changed even though the whole
    /// command was refused; this asserts it does not.
    #[test]
    fn update_settings_all_or_nothing_holds_across_a_mixed_valid_and_invalid_new_field() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) = temp_settings_store(
            "version = 1\n[tools]\neditor = \"vim\"\n[panel]\nsort_key = \"name\"\n",
        );
        ws.set_settings_store(store);

        let err = handle_command(
            &mut ws,
            &registry,
            Command::UpdateSettings {
                quick_search: None,
                theme: None,
                first_run_seen: None,
                pane_split_percent: None,
                column_widths: None,
                fn_bar_hidden: None,
                dock: Box::default(),
                preset: None,
                editor: Some("nvim".into()),
                editor_rules: None,
                open_created_file_in_editor: None,
                default_mode: None,
                wrap_f3: None,
                wrap_quick_view: None,
                maximized_f3: None,
                show_hidden: None,
                sort_key: Some("not-a-real-key".into()),
                sort_direction: None,
                confirm_permanent_delete: None,
                confirm_trash: None,
                offer_elevated_retry: None,
                density: None,
                icon_size: None,
                cursor_style: None,
                selection_style: None,
                selection_opacity: None,
                record_recent_searches: None,
                use_system_index: None,
                record_health: None,
                record_recent_folders: None,
                folder_suggestions: None,
                suggest_network_folders: None,
                suggest_removable_folders: None,
                suggestion_exclusions: None,
                project_places: None,
                history_keep_days: None,
                history_keep_jobs: None,
                dry_run: None,
                pinned_commands: None,
            },
        )
        .expect_err("an out-of-set sort_key must refuse the whole update");
        assert_eq!(err.kind, ApiErrorKind::SettingsInvalidChoice);
        assert_eq!(err.target.as_deref(), Some("panel.sort_key"));

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect("Settings query must succeed");
        let QueryResult::Settings(snapshot) = result else {
            panic!("expected a settings snapshot");
        };
        assert_eq!(
            snapshot.tools.editor, "vim",
            "the VALID sibling field (editor) must be left untouched by a refused update"
        );
        assert_eq!(snapshot.panel.sort_key, quickthorn_api::SortKey::Name);
    }

    /// Every new enumerated field (`preset`, `default_mode`, `sort_key`,
    /// `sort_direction`) refuses an out-of-set value with
    /// `ApiErrorKind::SettingsInvalidChoice`, naming the dotted key — the
    /// same wire-level classification `theme` gets via its own dedicated
    /// `SettingsUnknownTheme`.
    #[test]
    fn update_settings_rejects_out_of_set_values_for_every_new_enumerated_field() {
        for (command, expected_key) in [
            (
                Command::UpdateSettings {
                    quick_search: None,
                    theme: None,
                    first_run_seen: None,
                    pane_split_percent: None,
                    column_widths: None,
                    fn_bar_hidden: None,
                    dock: Box::default(),
                    preset: Some("emacs".into()),
                    editor: None,
                    editor_rules: None,
                    open_created_file_in_editor: None,
                    default_mode: None,
                    wrap_f3: None,
                    wrap_quick_view: None,
                    maximized_f3: None,
                    show_hidden: None,
                    sort_key: None,
                    sort_direction: None,
                    confirm_permanent_delete: None,
                    confirm_trash: None,
                    offer_elevated_retry: None,
                    density: None,
                    icon_size: None,
                    cursor_style: None,
                    selection_style: None,
                    selection_opacity: None,
                    record_recent_searches: None,
                    use_system_index: None,
                    record_health: None,
                    record_recent_folders: None,
                    folder_suggestions: None,
                    suggest_network_folders: None,
                    suggest_removable_folders: None,
                    suggestion_exclusions: None,
                    project_places: None,
                    history_keep_days: None,
                    history_keep_jobs: None,
                    dry_run: None,
                    pinned_commands: None,
                },
                "keymap.preset",
            ),
            (
                Command::UpdateSettings {
                    quick_search: None,
                    theme: None,
                    first_run_seen: None,
                    pane_split_percent: None,
                    column_widths: None,
                    fn_bar_hidden: None,
                    dock: Box::default(),
                    preset: None,
                    editor: None,
                    editor_rules: None,
                    open_created_file_in_editor: None,
                    default_mode: Some("image".into()),
                    wrap_f3: None,
                    wrap_quick_view: None,
                    maximized_f3: None,
                    show_hidden: None,
                    sort_key: None,
                    sort_direction: None,
                    confirm_permanent_delete: None,
                    confirm_trash: None,
                    offer_elevated_retry: None,
                    density: None,
                    icon_size: None,
                    cursor_style: None,
                    selection_style: None,
                    selection_opacity: None,
                    record_recent_searches: None,
                    use_system_index: None,
                    record_health: None,
                    record_recent_folders: None,
                    folder_suggestions: None,
                    suggest_network_folders: None,
                    suggest_removable_folders: None,
                    suggestion_exclusions: None,
                    project_places: None,
                    history_keep_days: None,
                    history_keep_jobs: None,
                    dry_run: None,
                    pinned_commands: None,
                },
                "viewer.default_mode",
            ),
            (
                Command::UpdateSettings {
                    quick_search: None,
                    theme: None,
                    first_run_seen: None,
                    pane_split_percent: None,
                    column_widths: None,
                    fn_bar_hidden: None,
                    dock: Box::default(),
                    preset: None,
                    editor: None,
                    editor_rules: None,
                    open_created_file_in_editor: None,
                    default_mode: None,
                    wrap_f3: None,
                    wrap_quick_view: None,
                    maximized_f3: None,
                    show_hidden: None,
                    sort_key: Some("owner".into()),
                    sort_direction: None,
                    confirm_permanent_delete: None,
                    confirm_trash: None,
                    offer_elevated_retry: None,
                    density: None,
                    icon_size: None,
                    cursor_style: None,
                    selection_style: None,
                    selection_opacity: None,
                    record_recent_searches: None,
                    use_system_index: None,
                    record_health: None,
                    record_recent_folders: None,
                    folder_suggestions: None,
                    suggest_network_folders: None,
                    suggest_removable_folders: None,
                    suggestion_exclusions: None,
                    project_places: None,
                    history_keep_days: None,
                    history_keep_jobs: None,
                    dry_run: None,
                    pinned_commands: None,
                },
                "panel.sort_key",
            ),
            (
                Command::UpdateSettings {
                    quick_search: None,
                    theme: None,
                    first_run_seen: None,
                    pane_split_percent: None,
                    column_widths: None,
                    fn_bar_hidden: None,
                    dock: Box::default(),
                    preset: None,
                    editor: None,
                    editor_rules: None,
                    open_created_file_in_editor: None,
                    default_mode: None,
                    wrap_f3: None,
                    wrap_quick_view: None,
                    maximized_f3: None,
                    show_hidden: None,
                    sort_key: None,
                    sort_direction: Some("sideways".into()),
                    confirm_permanent_delete: None,
                    confirm_trash: None,
                    offer_elevated_retry: None,
                    density: None,
                    icon_size: None,
                    cursor_style: None,
                    selection_style: None,
                    selection_opacity: None,
                    record_recent_searches: None,
                    use_system_index: None,
                    record_health: None,
                    record_recent_folders: None,
                    folder_suggestions: None,
                    suggest_network_folders: None,
                    suggest_removable_folders: None,
                    suggestion_exclusions: None,
                    project_places: None,
                    history_keep_days: None,
                    history_keep_jobs: None,
                    dry_run: None,
                    pinned_commands: None,
                },
                "panel.sort_direction",
            ),
        ] {
            let vfs = FakeVfs::builder().dir("/a").build();
            let mut ws = workspace(vfs, "/a", "/a");
            let registry = build_registry().expect("registry must build");
            let keymap = test_keymap();
            let (_dir, store) = temp_settings_store("version = 1\n");
            ws.set_settings_store(store);

            let err = handle_command(&mut ws, &registry, command)
                .expect_err("an out-of-set enumerated value must be refused");
            assert_eq!(err.kind, ApiErrorKind::SettingsInvalidChoice);
            assert_eq!(err.target.as_deref(), Some(expected_key));

            let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
                .expect("Settings query must succeed");
            assert_eq!(
                result,
                QueryResult::Settings(settings_snapshot(
                    quickthorn_api::ThemeChoice::System,
                    false
                )),
                "a refused update must leave every default-loaded field unchanged"
            );
        }
    }

    /// With no settings store configured on the workspace, both the query
    /// and the command refuse with a typed error — the same "no store
    /// configured" refusal the connections store surfaces.
    #[test]
    fn settings_without_a_configured_store_is_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
            .expect_err("Settings query with no store must error");
        assert_eq!(err.kind, ApiErrorKind::SettingsIo);

        let err = handle_command(
            &mut ws,
            &registry,
            update_settings_command(None, Some(true)),
        )
        .expect_err("UpdateSettings with no store must error");
        assert_eq!(err.kind, ApiErrorKind::SettingsIo);
    }

    /// phase-7 task 4.1: dispatching the registered `ui.theme_cycle` command
    /// advances the persisted theme one step (system → dark → light →
    /// night-quickthorn → system) through the same update path
    /// `Command::UpdateSettings` uses. Each transition starts from its own
    /// fixture value and asserts the exact next value, so a cycle that
    /// skipped or reordered a step lands on a value the assertion rejects.
    /// `first_run_seen` is set in every fixture so a cycle that clobbered
    /// sibling fields fails too.
    #[test]
    fn theme_cycle_execute_walks_each_step_of_the_cycle() {
        for (current, expected_next) in [
            ("system", quickthorn_api::ThemeChoice::Dark),
            ("dark", quickthorn_api::ThemeChoice::Light),
            ("light", quickthorn_api::ThemeChoice::NightQuickthorn),
            ("night-quickthorn", quickthorn_api::ThemeChoice::System),
        ] {
            let vfs = FakeVfs::builder().dir("/a").build();
            let mut ws = workspace(vfs, "/a", "/a");
            let registry = build_registry().expect("registry must build");
            let keymap = test_keymap();
            let (_dir, store) = temp_settings_store(&format!(
                "version = 1\n[ui]\ntheme = \"{current}\"\nfirst_run_seen = true\n"
            ));
            ws.set_settings_store(store);

            handle_command(
                &mut ws,
                &registry,
                Command::Execute {
                    binding_chord: None,
                    id: "ui.theme_cycle".into(),
                    args: serde_json::Value::Null,
                },
            )
            .unwrap_or_else(|err| panic!("theme cycle from `{current}` must succeed: {err:?}"));

            // `Query::Settings` reads the store file back, so this asserts
            // the persisted value, not in-memory state.
            let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Settings)
                .expect("Settings query must succeed");
            assert_eq!(
                result,
                QueryResult::Settings(settings_snapshot(expected_next, true)),
                "cycling from `{current}` must advance exactly one step and leave first_run_seen alone"
            );
        }
    }

    /// With no settings store configured, `ui.theme_cycle` fails closed with
    /// the same typed `SettingsIo` refusal `Command::UpdateSettings` surfaces.
    #[test]
    fn theme_cycle_without_a_configured_store_is_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");

        let err = handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "ui.theme_cycle".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect_err("theme cycle with no store must error");
        assert_eq!(err.kind, ApiErrorKind::SettingsIo);
    }

    /// Unbound by default, `ui.theme_cycle` still shows up in
    /// `Query::Commands` — with an empty bindings list.
    #[test]
    fn theme_cycle_is_listed_in_commands_query_with_no_bindings() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let result = handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::Commands { query: None },
        )
        .expect("Commands query must succeed");
        let QueryResult::Commands(infos) = result else {
            panic!("expected QueryResult::Commands, got {result:?}");
        };
        let info = infos
            .iter()
            .find(|c| c.id == "ui.theme_cycle")
            .expect("ui.theme_cycle must be listed in Query::Commands");
        assert!(
            info.bindings.is_empty(),
            "ui.theme_cycle ships without a default binding, got {:?}",
            info.bindings
        );
    }

    fn temp_session_store() -> (tempfile::TempDir, crate::SessionStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("session.toml");
        (dir, crate::SessionStore::at(path))
    }

    /// frontend-api spec: `Query::Session` reports live pane/tab structure
    /// (two left tabs, active side right) — values come from the fixture.
    #[test]
    fn session_query_returns_live_structure() {
        let vfs = FakeVfs::builder().dir("/a").dir("/b").dir("/c").build();
        let mut ws = workspace(vfs, "/a", "/c");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (_dir, store) = temp_session_store();
        ws.set_session_store(store);

        // Second left tab at /b — fixture for "two left tabs".
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "tab.new".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("tab.new");
        handle_command(&mut ws, &registry, Command::Navigate { path: "/b".into() })
            .expect("navigate new tab to /b");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "panel.switch".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("panel.switch to right");

        let left_tab_count = ws.column(PaneSide::Left).tabs().len();
        assert_eq!(left_tab_count, 2, "fixture must have two left tabs");
        assert_eq!(ws.active_side(), PaneSide::Right);

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Session)
            .expect("Session query must succeed with a store");
        let QueryResult::Session(snapshot) = result else {
            panic!("expected QueryResult::Session, got {result:?}");
        };
        assert_eq!(snapshot.active_side, PaneSide::Right);
        assert_eq!(snapshot.left.tabs.len(), left_tab_count);
        assert_eq!(snapshot.right.tabs.len(), 1);
        let left_paths: Vec<&str> = snapshot
            .left
            .tabs
            .iter()
            .map(|t| t.route.file_path().expect("file fixture"))
            .collect();
        assert_eq!(left_paths, vec!["/a", "/b"]);
        assert_eq!(
            snapshot.right.tabs[0]
                .route
                .file_path()
                .expect("file fixture"),
            "/c"
        );
    }

    /// After `open_from_session`, listings often settle *after* the one-shot
    /// rebind at open. `Query::Session` must apply pending basename rebinds
    /// itself — wire consumers must not need a CLI-only side channel.
    #[test]
    fn session_query_applies_settled_basename_rebinds() {
        let dir = "/proj";
        let cursor_name = "target.rs";
        let selected_a = "a.txt";
        let selected_b = "b.txt";
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir(dir)
            .file(&format!("{dir}/{selected_a}"), 1)
            .file(&format!("{dir}/{selected_b}"), 2)
            .file(&format!("{dir}/{cursor_name}"), 3)
            .file(&format!("{dir}/other.md"), 4)
            .build();
        let fixture = crate::Session {
            active_side: PaneSide::Left,
            quick_view_enabled: false,
            left: crate::PaneSession {
                active_tab: 0,
                tabs: vec![crate::TabSession {
                    route: quickthorn_api::PaneRoute::file(dir.to_owned()),
                    cursor_name: Some(cursor_name.to_owned()),
                    selected_names: vec![selected_a.to_owned(), selected_b.to_owned()],
                    ..crate::TabSession::default()
                }],
            },
            right: crate::PaneSession {
                active_tab: 0,
                tabs: vec![crate::TabSession {
                    route: quickthorn_api::PaneRoute::file(dir.to_owned()),
                    ..crate::TabSession::default()
                }],
            },
        };
        let (dir_guard, store) = temp_session_store();
        store.save(&fixture).expect("seed session.toml");
        let store_path = store.path().to_owned();
        drop(store);

        let mut ws = Workspace::open_from_session(
            mounts(vfs),
            crate::SessionStore::at(&store_path),
            vp(dir),
        )
        .expect("restore");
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
        // Deliberately do NOT call apply_pending_session_rebinds — the query
        // path must apply settled rebinds on its own.
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let result = handle_query(Some(&mut ws), &registry, &keymap, Query::Session)
            .expect("Session query must succeed");
        let QueryResult::Session(snapshot) = result else {
            panic!("expected QueryResult::Session, got {result:?}");
        };
        let tab = &snapshot.left.tabs[0];
        assert_eq!(
            tab.cursor_name.as_deref(),
            Some(cursor_name),
            "Query::Session must report rebound cursor after listing settles"
        );
        assert_eq!(
            tab.selected_names,
            vec![selected_a.to_owned(), selected_b.to_owned()],
            "Query::Session must report rebound selection after listing settles"
        );
        drop(dir_guard);
    }

    /// frontend-api spec: `SessionFlush` without an attached store is a typed
    /// refusal, never a false success.
    #[test]
    fn session_flush_without_store_is_refused() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");

        assert!(ws.session_store().is_none());
        let err = handle_command(&mut ws, &registry, Command::SessionFlush)
            .expect_err("SessionFlush with no store must error");
        assert_eq!(err.kind, ApiErrorKind::SessionIo);
        assert!(
            err.reason.contains("no session store"),
            "refusal must name the missing store, got: {}",
            err.reason
        );
    }

    /// Both Session query and flush refuse when no store is configured.
    #[test]
    fn session_query_without_store_is_refused() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();

        let err = handle_query(Some(&mut ws), &registry, &keymap, Query::Session)
            .expect_err("Session query with no store must error");
        assert_eq!(err.kind, ApiErrorKind::SessionIo);
    }

    #[test]
    fn session_query_without_workspace_is_refused() {
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let err = handle_query(None, &registry, &keymap, Query::Session)
            .expect_err("Session query with no workspace must error");
        assert_eq!(err.kind, ApiErrorKind::NoWorkspace);
    }

    /// Flush writes the live session; a subsequent open_from_session sees
    /// paths, active side, cursor, selection, and history.
    #[test]
    fn session_flush_then_reopen_round_trips_structure() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/b")
            .file("/b/target.rs", 1)
            .file("/b/pick.txt", 2)
            .dir("/safe")
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let keymap = test_keymap();
        let (dir, store) = temp_session_store();
        let store_path = store.path().to_owned();
        ws.set_session_store(store);

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "tab.new".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("tab.new");
        handle_command(&mut ws, &registry, Command::Navigate { path: "/b".into() })
            .expect("navigate");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "select.pattern".into(),
                args: serde_json::json!({ "pattern": "*.txt" }),
            },
        )
        .expect("select.pattern");
        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "cursor.to".into(),
                args: serde_json::json!({ "index": 1 }),
            },
        )
        .expect("cursor.to");

        handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "panel.switch".into(),
                args: serde_json::Value::Null,
            },
        )
        .expect("panel.switch");

        let before = match handle_query(Some(&mut ws), &registry, &keymap, Query::Session)
            .expect("query before flush")
        {
            QueryResult::Session(s) => s,
            other => panic!("expected Session, got {other:?}"),
        };
        let before_b = before
            .left
            .tabs
            .iter()
            .find(|t| t.route.file_path().expect("file fixture") == "/b")
            .expect("/b tab before flush");
        assert!(
            before_b.cursor_name.is_some(),
            "fixture must set cursor before flush"
        );
        assert!(
            !before_b.selected_names.is_empty(),
            "fixture must set selection before flush"
        );
        assert!(
            !before_b.history_back.is_empty(),
            "navigate to /b must leave history_back"
        );

        handle_command(&mut ws, &registry, Command::SessionFlush).expect("flush");
        drop(ws);

        // Rebuild the same FakeVfs tree for reopen (FakeVfs is not Clone).
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/b")
            .file("/b/target.rs", 1)
            .file("/b/pick.txt", 2)
            .dir("/safe")
            .build();
        let mut reopened = Workspace::open_from_session(
            mounts(vfs),
            crate::SessionStore::at(&store_path),
            vp("/safe"),
        )
        .expect("reopen");
        wait_complete(
            reopened
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            reopened
                .column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        let after = match handle_query(Some(&mut reopened), &registry, &keymap, Query::Session)
            .expect("query after reopen")
        {
            QueryResult::Session(s) => s,
            other => panic!("expected Session, got {other:?}"),
        };
        assert_eq!(after.active_side, before.active_side);
        assert_eq!(after.left.tabs.len(), before.left.tabs.len());
        assert_eq!(
            after
                .left
                .tabs
                .iter()
                .map(|t| t.route.file_path().expect("file fixture"))
                .collect::<Vec<_>>(),
            before
                .left
                .tabs
                .iter()
                .map(|t| t.route.file_path().expect("file fixture"))
                .collect::<Vec<_>>()
        );
        let after_b = after
            .left
            .tabs
            .iter()
            .find(|t| t.route.file_path().expect("file fixture") == "/b")
            .expect("/b tab after reopen");
        assert_eq!(after_b.cursor_name, before_b.cursor_name);
        assert_eq!(after_b.selected_names, before_b.selected_names);
        assert_eq!(after_b.history_back, before_b.history_back);
        assert_eq!(after_b.history_forward, before_b.history_forward);
        // Keep the tempdir alive until after reopen.
        drop(dir);
    }

    // --------------------------------------------------------- keymap ---

    /// A workspace-scoped pair of EMPTY stores under one temp dir.
    ///
    /// The settings store is injected too, and that is not decoration: the
    /// group-3 review found these tests reading the developer's real
    /// `$XDG_DATA_HOME/quickthorn/settings.toml`, so an ambient `vanilla-tc`
    /// selection silently changed which command a shipped chord resolved
    /// to (reproduced here at 6 failures in 200 runs of
    /// `reset_one_chord_restores_its_shipped_binding`). Production no
    /// longer falls back to the ambient file
    /// (`default_keymap_from_attached_stores`); injecting an empty store as
    /// well pins the preset layer explicitly, so neither half can regress
    /// silently.
    fn temp_keymap_stores() -> (
        tempfile::TempDir,
        crate::UserKeymapStore,
        crate::SettingsStore,
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let user = crate::UserKeymapStore::at(dir.path().join("keymap.toml"));
        let settings = crate::SettingsStore::at(dir.path().join("settings.toml"));
        (dir, user, settings)
    }

    /// Attach both stores to `ws`, returning the temp dir to keep alive.
    fn attach_keymap_stores(ws: &mut Workspace) -> tempfile::TempDir {
        let (dir, user, settings) = temp_keymap_stores();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);
        dir
    }

    /// The sources a test composes with to check what a dispatch arm did —
    /// the SAME stores the workspace holds, never `None` (which would send
    /// the composition off to the platform data dir).
    fn sources_of(ws: &Workspace) -> KeymapSources<'_> {
        KeymapSources {
            settings: ws.settings_store(),
            user: ws.user_keymap_store(),
        }
    }

    /// Compose the way the `RebindKey` arm does, from `ws`'s own stores.
    fn composed_for(ws: &Workspace) -> Keymap {
        default_keymap_from_attached_stores(sources_of(ws))
            .expect("compose must succeed")
            .keymap
    }

    /// Resolve a whole chord sequence against `keymap`.
    fn resolve_sequence(keymap: &Keymap, chord_text: &str) -> Resolution {
        let seq = parse_chord_sequence(chord_text).expect("chord text must parse");
        let mut resolver = keymap.resolver();
        let mut resolution = Resolution::Unbound;
        for chord in &seq {
            resolution = resolver.feed(*chord);
        }
        resolution
    }

    /// Every command id whose argument type genuinely deserializes from
    /// JSON `null`, sorted — the suite's pool of "bindable to a bare
    /// chord" commands, and the ground truth `RebindKey`'s refusal is
    /// measured against.
    ///
    /// Derived twice over, never listed: `serde` itself is asked whether
    /// each candidate type accepts `null` (the `assert!`s below are the
    /// measurement, not decoration), and which catalog commands carry those
    /// types is read off the catalog's own generated schemas — so no
    /// command id is ever matched on.
    ///
    /// Deliberately NOT "every command the shipped map binds without
    /// `args`": that set is wrong. `PgUp`/`PgDn` are shipped bound to
    /// `cursor.page_up`/`cursor.page_down` with no `args`, and `PageArgs`
    /// does not deserialize from `null` (only from `{}`) — so those shipped
    /// bindings already fail at keypress with `InvalidArguments`. A
    /// pre-existing defect in the shipped map, outside this change; the
    /// point here is that the shipped map cannot be used as evidence of
    /// what dispatches cleanly.
    fn commands_dispatchable_from_a_bare_chord(registry: &Registry<Workspace>) -> Vec<String> {
        let null = serde_json::Value::Null;
        assert!(
            serde_json::from_value::<crate::NoArgs>(null.clone()).is_ok(),
            "fixture ground truth: NoArgs must accept null"
        );
        assert!(
            serde_json::from_value::<crate::FileEditArgs>(null.clone()).is_ok(),
            "fixture ground truth: FileEditArgs documents that it accepts null"
        );
        assert!(
            serde_json::from_value::<crate::ViewOpenArgs>(null.clone()).is_ok(),
            "fixture ground truth: ViewOpenArgs documents that it accepts null"
        );
        assert!(
            serde_json::from_value::<crate::MultiRenameArgs>(null).is_ok(),
            "fixture ground truth: MultiRenameArgs documents that it accepts null"
        );

        let null_accepting_schemas = [
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<crate::NoArgs>(),
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<crate::FileEditArgs>(),
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<crate::ViewOpenArgs>(),
            schemars::gen::SchemaGenerator::default()
                .into_root_schema_for::<crate::MultiRenameArgs>(),
        ];

        let mut ids: Vec<String> = registry
            .enumerate()
            .iter()
            .filter(|meta| null_accepting_schemas.contains(&meta.args_schema))
            .map(|meta| meta.id.to_string())
            .collect();
        ids.sort();
        ids.dedup();
        assert!(
            ids.len() > 2,
            "fixture sanity: the catalog must hold several bare-chord-dispatchable commands"
        );
        ids
    }

    /// One single-chord binding from the REAL shipped default map, plus a
    /// DIFFERENT registered command id to rebind it to — the discriminating
    /// fixture the group brief calls for by name: rebind a chord the
    /// SHIPPED map binds (never touched by the user), so a test that only
    /// ever rebinds an already-user-bound chord could not catch a
    /// displacement computation that reads the user layer alone. Both
    /// values are read from the real map/catalog, never quoted from a
    /// brief.
    ///
    /// The chord is the FIRST in chord-text order, not the first the
    /// bindings `HashMap` happens to yield: an arbitrary pick made these
    /// tests depend on iteration order, which is how the ambient-config
    /// flake stayed hidden.
    fn shipped_binding_and_a_different_command(
        registry: &Registry<Workspace>,
    ) -> (String, String, String) {
        let default = crate::keymap::default_keymap().expect("shipped default must load");
        let mut singles: Vec<(String, String)> = default
            .bindings()
            .filter(|(seq, _)| seq.len() == 1)
            .map(|(seq, binding)| (seq[0].to_string(), binding.command.clone()))
            .collect();
        singles.sort();
        let (chord_text, original) = singles
            .into_iter()
            // A chord that is a proper prefix of a longer shipped binding
            // would displace that longer binding too, which is a different
            // scenario (covered by its own test) — keep this fixture to the
            // exact-replacement case it is named for.
            .find(|(chord_text, _)| {
                let seq = parse_chord_sequence(chord_text).expect("chord parses");
                !default
                    .bindings()
                    .any(|(other, _)| other.len() > seq.len() && other.starts_with(&seq))
            })
            .expect("shipped default has at least one single-chord binding");
        let replacement = some_other_command(registry, &[original.as_str()]);
        (chord_text, original, replacement)
    }

    /// A chord string the shipped default map does NOT bind — verified
    /// against the real map in the fixture itself (Task 3.3's "rebinding an
    /// unused chord displaces nothing" scenario), not merely assumed.
    fn an_unused_chord() -> String {
        let default = crate::keymap::default_keymap().expect("shipped default must load");
        let candidate = "Ctrl+Alt+Shift+F12";
        let seq = crate::keymap::parse_chord_sequence(candidate).expect("candidate chord parses");
        let mut resolver = default.resolver();
        let mut resolution = Resolution::Unbound;
        for chord in &seq {
            resolution = resolver.feed(*chord);
        }
        assert_eq!(
            resolution,
            Resolution::Unbound,
            "fixture sanity: the candidate chord must be genuinely unused in the shipped default"
        );
        candidate.to_string()
    }

    /// A registered command id that `RebindKey` will accept: it must take
    /// no arguments, since the arm writes `args: Value::Null`. Drawn from
    /// [`commands_the_shipped_map_binds_without_args`] and cross-checked
    /// against the registry, so the fixture can never quietly pick one of
    /// the 31 catalog commands that require arguments.
    fn some_other_command(registry: &Registry<Workspace>, excluded: &[&str]) -> String {
        commands_dispatchable_from_a_bare_chord(registry)
            .into_iter()
            .find(|id| !excluded.contains(&id.as_str()))
            .expect("the catalog holds enough distinct bare-chord-dispatchable commands")
    }

    /// Runtime integrity: with no user keymap store attached, all three
    /// keymap commands refuse with a typed error rather than silently
    /// succeeding while writing nowhere — the same "no store configured"
    /// refusal `settings_store`/`session_store` already surface.
    #[test]
    fn keymap_commands_without_a_configured_store_are_a_typed_error() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");

        let err = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: "Ctrl+Z".into(),
                command: "nav.parent".into(),
            },
        )
        .expect_err("RebindKey with no store must error");
        assert_eq!(err.kind, ApiErrorKind::KeymapIo);

        let err = handle_command(
            &mut ws,
            &registry,
            Command::UnbindKey {
                chord: "Ctrl+Z".into(),
            },
        )
        .expect_err("UnbindKey with no store must error");
        assert_eq!(err.kind, ApiErrorKind::KeymapIo);

        let err = handle_command(&mut ws, &registry, Command::ResetKeymap { chord: None })
            .expect_err("ResetKeymap with no store must error");
        assert_eq!(err.kind, ApiErrorKind::KeymapIo);
    }

    /// keymap-customization spec scenario: rebinding a chord with no
    /// existing binding succeeds and reports an EMPTY displaced set.
    #[test]
    fn rebinding_an_unused_chord_displaces_nothing() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let chord = an_unused_chord();
        let command = some_other_command(&registry, &[]);

        let result = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: chord.clone(),
                command: command.clone(),
            },
        )
        .expect("rebinding an unused chord must succeed");
        assert_eq!(
            result,
            Some(QueryResult::KeymapRebound {
                displaced: vec![],
                displaced_bindings: vec![]
            }),
            "an unused chord must displace nothing"
        );

        // Genuinely wrote through: reload via the store the workspace holds
        // and prove the chord now resolves to the new command.
        let composed = composed_for(&ws);
        let seq = parse_chord_sequence(&chord).expect("chord parses");
        let mut resolver = composed.resolver();
        let mut resolution = Resolution::Unbound;
        for c in &seq {
            resolution = resolver.feed(*c);
        }
        assert_eq!(
            resolution,
            Resolution::Command {
                id: command,
                args: serde_json::Value::Null,
            },
            "the rebind must genuinely reach disk, not merely report success"
        );
    }

    /// The discriminating test the group brief calls for BY NAME: rebinding
    /// a chord the SHIPPED map binds (never touched by the user) must
    /// report the SHIPPED command as displaced — computed against the
    /// COMPOSED map, not the (empty) user override layer alone. A buggy
    /// implementation that computed displacement from the user layer only
    /// would report an empty set here and still pass every other test in
    /// this file.
    #[test]
    fn rebinding_a_chord_the_shipped_default_binds_reports_the_shipped_command_as_displaced() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let (chord, original_command, replacement) =
            shipped_binding_and_a_different_command(&registry);

        let result = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord,
                command: replacement,
            },
        )
        .expect("rebinding a shipped chord must succeed");
        assert_eq!(
            result.map(|result| match result {
                QueryResult::KeymapRebound { displaced, .. } => displaced,
                other => panic!("expected rebound: {other:?}"),
            }),
            Some(vec![original_command]),
            "the SHIPPED command must be reported as displaced, even though the user never \
             touched this chord before — the user override layer alone has nothing to say here"
        );
    }

    /// "Composed, not the user layer alone" cuts both ways: a SECOND rebind
    /// of a chord the user already rebound once must report the user's OWN
    /// prior override as displaced — that prior override is only visible
    /// through the composed map (the shipped default never bound this
    /// chord at all, per `an_unused_chord`'s fixture sanity check), so this
    /// also rules out an implementation that hardcodes "read the shipped
    /// layer".
    #[test]
    fn rebinding_a_chord_the_user_already_overrode_reports_the_prior_override_as_displaced() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let chord = an_unused_chord();
        let first_command = some_other_command(&registry, &[]);
        let second_command = some_other_command(&registry, &[first_command.as_str()]);
        assert_ne!(first_command, second_command, "fixture sanity");

        let first = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: chord.clone(),
                command: first_command.clone(),
            },
        )
        .expect("first rebind must succeed");
        assert_eq!(
            first,
            Some(QueryResult::KeymapRebound {
                displaced: vec![],
                displaced_bindings: vec![]
            })
        );

        let second = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord,
                command: second_command,
            },
        )
        .expect("second rebind must succeed");
        assert_eq!(
            second.map(|result| match result {
                QueryResult::KeymapRebound { displaced, .. } => displaced,
                other => panic!("expected rebound: {other:?}"),
            }),
            Some(vec![first_command]),
            "the user's own prior override must be reported as displaced"
        );
    }

    /// keymap-customization spec scenario: an unparseable chord earns a
    /// typed refusal and writes NO override — proven here by asserting the
    /// override file was never even created, not merely that dispatch
    /// returned `Err`.
    #[test]
    fn rebind_with_an_unparseable_chord_is_refused_and_writes_no_override() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        let err = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: "NotAChord".into(),
                command: "nav.parent".into(),
            },
        )
        .expect_err("an unparseable chord must be refused");
        assert_eq!(err.kind, ApiErrorKind::InvalidChord);
        assert_eq!(err.target.as_deref(), Some("NotAChord"));
        assert!(
            !path.exists(),
            "a refused rebind must write no override file at all, got one at {}",
            path.display()
        );
    }

    /// keymap-customization spec scenario: an unregistered command id earns
    /// a typed refusal and writes NO override.
    #[test]
    fn rebind_with_an_unregistered_command_id_is_refused_and_writes_no_override() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        let chord = an_unused_chord();
        let err = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord,
                command: "nope.nope".into(),
            },
        )
        .expect_err("an unregistered command id must be refused");
        assert_eq!(err.kind, ApiErrorKind::UnknownCommand);
        assert_eq!(err.target.as_deref(), Some("nope.nope"));
        assert!(
            !path.exists(),
            "a refused rebind must write no override file at all, got one at {}",
            path.display()
        );
    }

    /// keymap-customization spec scenario: unbinding a shipped chord masks
    /// it — the chord resolves to no command, and no error.
    #[test]
    fn unbind_masks_a_shipped_binding_so_it_resolves_to_no_command() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let (chord, _original_command, _replacement) =
            shipped_binding_and_a_different_command(&registry);

        handle_command(
            &mut ws,
            &registry,
            Command::UnbindKey {
                chord: chord.clone(),
            },
        )
        .expect("unbind must succeed");

        let composed = composed_for(&ws);
        let seq = parse_chord_sequence(&chord).expect("chord parses");
        let mut resolver = composed.resolver();
        let mut resolution = Resolution::Unbound;
        for c in &seq {
            resolution = resolver.feed(*c);
        }
        assert_eq!(
            resolution,
            Resolution::Unbound,
            "an unbound chord must resolve to no command, without error, even though the \
             shipped default binds it"
        );
    }

    /// keymap-customization spec scenario: "a mask survives a restart" —
    /// simulated here by reloading through a FRESH `UserKeymapStore` handle
    /// at the same path (standing in for a new process), rather than
    /// reusing the workspace's own in-memory store handle.
    #[test]
    fn an_unbind_mask_survives_a_reload_through_a_fresh_store_handle() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        let (chord, _original_command, _replacement) =
            shipped_binding_and_a_different_command(&registry);
        handle_command(
            &mut ws,
            &registry,
            Command::UnbindKey {
                chord: chord.clone(),
            },
        )
        .expect("unbind must succeed");

        // A brand new store handle at the same path — no state shared with
        // `ws`'s own store beyond the file on disk.
        let reloaded_store = crate::UserKeymapStore::at(path);
        let composed = default_keymap_from_attached_stores(KeymapSources {
            settings: ws.settings_store(),
            user: Some(&reloaded_store),
        })
        .expect("compose must succeed")
        .keymap;
        let seq = parse_chord_sequence(&chord).expect("chord parses");
        let mut resolver = composed.resolver();
        let mut resolution = Resolution::Unbound;
        for c in &seq {
            resolution = resolver.feed(*c);
        }
        assert_eq!(
            resolution,
            Resolution::Unbound,
            "the mask must survive being reloaded through a fresh store handle"
        );
    }

    /// keymap-customization spec scenario: resetting one rebound chord
    /// restores its shipped binding.
    #[test]
    fn reset_one_chord_restores_its_shipped_binding() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let (chord, original_command, replacement) =
            shipped_binding_and_a_different_command(&registry);

        handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: chord.clone(),
                command: replacement.clone(),
            },
        )
        .expect("rebind must succeed");

        // Sanity: the rebind really did change resolution before reset.
        let composed_before = composed_for(&ws);
        let seq = parse_chord_sequence(&chord).expect("chord parses");
        let resolve = |keymap: &Keymap| -> Resolution {
            let mut resolver = keymap.resolver();
            let mut resolution = Resolution::Unbound;
            for c in &seq {
                resolution = resolver.feed(*c);
            }
            resolution
        };
        assert_eq!(
            resolve(&composed_before),
            Resolution::Command {
                id: replacement,
                args: serde_json::Value::Null,
            },
            "fixture sanity: the rebind must have taken effect before reset"
        );

        handle_command(
            &mut ws,
            &registry,
            Command::ResetKeymap {
                chord: Some(chord.clone()),
            },
        )
        .expect("reset of one chord must succeed");

        let composed_after = composed_for(&ws);
        // Compared against the REAL shipped default's own resolution for
        // this chord — not a hand-typed `Resolution::Command`, since the
        // shipped binding may itself carry fixed `args` (e.g. an
        // `Alt+F…`-style sort chord), which a hardcoded `args: Value::Null`
        // would get wrong for exactly those bindings.
        let shipped = crate::keymap::default_keymap().expect("shipped default must load");
        assert_eq!(
            resolve(&composed_after),
            resolve(&shipped),
            "resetting one chord must restore the SHIPPED binding, exactly (including args)"
        );
        match resolve(&composed_after) {
            Resolution::Command { id, .. } => assert_eq!(
                id, original_command,
                "the restored command id must be the one this fixture read from the shipped \
                 default"
            ),
            other => panic!("expected Resolution::Command, got {other:?}"),
        }
    }

    /// keymap-customization spec scenario: resetting with no chord named
    /// clears every override, matching the no-override-file state exactly
    /// (bindings count AND resolution for the touched chord).
    #[test]
    fn reset_all_clears_every_override_matching_the_no_override_file_state() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let (chord, original_command, replacement) =
            shipped_binding_and_a_different_command(&registry);
        let unused_chord = an_unused_chord();
        let some_command = some_other_command(&registry, &[]);

        handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: chord.clone(),
                command: replacement,
            },
        )
        .expect("rebind must succeed");
        handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: unused_chord.clone(),
                command: some_command,
            },
        )
        .expect("second rebind must succeed");
        handle_command(
            &mut ws,
            &registry,
            Command::UnbindKey {
                chord: unused_chord,
            },
        )
        .expect("unbind must succeed");

        handle_command(&mut ws, &registry, Command::ResetKeymap { chord: None })
            .expect("reset-all must succeed");

        // "Matches the no-override-file state": bindings count equal to the
        // bare shipped default, AND the touched chord resolves exactly as
        // it does with no override file present.
        let default = crate::keymap::default_keymap().expect("shipped default must load");
        let composed_after = composed_for(&ws);
        assert_eq!(
            composed_after.bindings().count(),
            default.bindings().count(),
            "reset-all must leave exactly the shipped default's bindings, no more, no fewer"
        );
        let seq = parse_chord_sequence(&chord).expect("chord parses");
        let mut resolver = composed_after.resolver();
        let mut resolution = Resolution::Unbound;
        for c in &seq {
            resolution = resolver.feed(*c);
        }
        // Compared against the shipped default's OWN resolution, not a
        // hand-typed `args: Value::Null` — see
        // `reset_one_chord_restores_its_shipped_binding`'s comment on why a
        // hardcoded `Null` is wrong for a shipped binding that itself
        // carries fixed args.
        let mut shipped_resolver = default.resolver();
        let mut shipped_resolution = Resolution::Unbound;
        for c in &seq {
            shipped_resolution = shipped_resolver.feed(*c);
        }
        assert_eq!(
            resolution, shipped_resolution,
            "reset-all must restore the shipped binding for the previously-rebound chord, \
             exactly (including args)"
        );
        match resolution {
            Resolution::Command { id, .. } => assert_eq!(id, original_command),
            other => panic!("expected Resolution::Command, got {other:?}"),
        }
    }

    // ---------- group-3 REJECT 1: displacement across a chord SEQUENCE ---

    /// Bind `chord` to `command` through the real dispatch arm, asserting
    /// success and handing back the reported displaced set.
    fn rebind(
        ws: &mut Workspace,
        registry: &Registry<Workspace>,
        chord: &str,
        command: &str,
    ) -> Vec<String> {
        match handle_command(
            ws,
            registry,
            Command::RebindKey {
                args: None,
                chord: chord.to_string(),
                command: command.to_string(),
            },
        )
        .unwrap_or_else(|e| panic!("rebinding `{chord}` to `{command}` must succeed, got {e:?}"))
        {
            Some(QueryResult::KeymapRebound { displaced, .. }) => displaced,
            other => panic!("expected KeymapRebound, got {other:?}"),
        }
    }

    /// REJECT 1, the UNDER-report: with `P, X` and `P, Y` bound, rebinding
    /// the bare prefix `P` makes BOTH longer bindings permanently
    /// unreachable — `Resolver::feed` checks exact bindings before
    /// prefixes, so `P` now resolves and the sequence can never continue.
    /// Both command ids must be reported.
    ///
    /// This is also the only case that can put more than one id in
    /// `displaced` — which is why the wire type is `Vec<String>`. The
    /// previous implementation (feed the sequence into a `Resolver`, read
    /// the last `Resolution`) reported `[]` here.
    #[test]
    fn rebinding_a_prefix_of_longer_sequences_reports_every_command_they_stop_reaching() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let prefix = an_unused_chord();
        let (suffix_a, _, _) = shipped_binding_and_a_different_command(&registry);
        let suffix_b = {
            let default = crate::keymap::default_keymap().expect("shipped default must load");
            let mut others: Vec<String> = default
                .bindings()
                .filter(|(seq, _)| seq.len() == 1)
                .map(|(seq, _)| seq[0].to_string())
                .filter(|text| *text != suffix_a)
                .collect();
            others.sort();
            others.into_iter().next().expect("a second shipped chord")
        };
        let first = some_other_command(&registry, &[]);
        let second = some_other_command(&registry, &[first.as_str()]);
        let usurper = some_other_command(&registry, &[first.as_str(), second.as_str()]);

        assert_eq!(
            rebind(&mut ws, &registry, &format!("{prefix}, {suffix_a}"), &first),
            Vec::<String>::new(),
            "fixture sanity: an unused two-chord sequence displaces nothing"
        );
        assert_eq!(
            rebind(
                &mut ws,
                &registry,
                &format!("{prefix}, {suffix_b}"),
                &second
            ),
            Vec::<String>::new(),
            "fixture sanity: a second unused two-chord sequence displaces nothing"
        );

        let displaced = rebind(&mut ws, &registry, &prefix, &usurper);

        let mut expected = vec![first.clone(), second.clone()];
        expected.sort();
        assert_eq!(
            displaced, expected,
            "binding the bare prefix makes BOTH longer sequences unreachable; every command id \
             they stop reaching must be reported"
        );

        // The mechanism, asserted rather than assumed: the prefix now
        // resolves outright, so neither longer sequence can ever complete.
        let composed = composed_for(&ws);
        assert_eq!(
            resolve_sequence(&composed, &prefix),
            Resolution::Command {
                id: usurper,
                args: serde_json::Value::Null,
            },
            "the prefix must resolve outright after the rebind — that is WHY the longer \
             sequences are unreachable"
        );
    }

    /// REJECT 1, the FALSE report: a multi-chord sequence whose parts are
    /// individually meaningful displaces NOTHING when neither the whole
    /// sequence nor any extension of it was bound. The previous
    /// implementation fed each chord into one resolver and reported the
    /// LAST hit — so `P, C` claimed to have displaced whatever `C` alone
    /// resolves to, while `C` went on resolving to it. Fabricating a
    /// displacement is worse than omitting one: a UI would tell the user it
    /// had just taken a command away.
    #[test]
    fn rebinding_a_multi_chord_sequence_that_shadows_nothing_reports_an_empty_set() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let prefix = an_unused_chord();
        let (bound_chord, bound_command, _) = shipped_binding_and_a_different_command(&registry);
        let command = some_other_command(&registry, &[bound_command.as_str()]);

        // Fixture sanity: the SUFFIX really does resolve on its own, or
        // this test could not tell a correct empty answer from the bug.
        let before = composed_for(&ws);
        assert_eq!(
            resolve_sequence(&before, &bound_chord),
            Resolution::Command {
                id: bound_command.clone(),
                args: serde_json::Value::Null,
            },
            "fixture sanity: the suffix chord must be bound on its own"
        );

        let displaced = rebind(
            &mut ws,
            &registry,
            &format!("{prefix}, {bound_chord}"),
            &command,
        );
        assert_eq!(
            displaced,
            Vec::<String>::new(),
            "nothing was displaced: no binding at that sequence, and none below it"
        );

        let after = composed_for(&ws);
        assert_eq!(
            resolve_sequence(&after, &bound_chord),
            Resolution::Command {
                id: bound_command,
                args: serde_json::Value::Null,
            },
            "the suffix chord must still resolve to exactly what it did before — the command \
             the buggy implementation claimed to have displaced"
        );
    }

    /// A binding that was ALREADY unreachable must not be reported again.
    /// Once `P` is bound, `P, X` can never fire — so a SECOND rebind of `P`
    /// takes nothing further away from `P, X`, and naming its command would
    /// be the same fabrication REJECT 1 is about, just one step later. Only
    /// the binding this rebind actually replaced is reported.
    #[test]
    fn rebinding_a_prefix_again_does_not_re_report_what_it_already_shadowed() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let prefix = an_unused_chord();
        let (suffix, _, _) = shipped_binding_and_a_different_command(&registry);
        let shadowed = some_other_command(&registry, &[]);
        let first_owner = some_other_command(&registry, &[shadowed.as_str()]);
        let second_owner =
            some_other_command(&registry, &[shadowed.as_str(), first_owner.as_str()]);

        rebind(
            &mut ws,
            &registry,
            &format!("{prefix}, {suffix}"),
            &shadowed,
        );
        assert_eq!(
            rebind(&mut ws, &registry, &prefix, &first_owner),
            vec![shadowed.clone()],
            "the first rebind of the prefix is what takes the longer sequence away"
        );

        assert_eq!(
            rebind(&mut ws, &registry, &prefix, &second_owner),
            vec![first_owner],
            "the second rebind replaces only the prefix's own binding; `{shadowed}` was already \
             unreachable and must not be reported a second time"
        );
    }

    /// Rebinding a chord to the command it ALREADY reaches displaces
    /// nothing: the user lost no way of running anything.
    #[test]
    fn rebinding_a_chord_to_the_command_it_already_reaches_displaces_nothing() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let (chord, shipped_command, _) = shipped_binding_and_a_different_command(&registry);
        assert!(
            commands_dispatchable_from_a_bare_chord(&registry).contains(&shipped_command),
            "fixture sanity: the shipped command must itself be rebindable from a bare chord"
        );

        assert_eq!(
            rebind(&mut ws, &registry, &chord, &shipped_command),
            Vec::<String>::new(),
            "re-binding a chord to what it already reaches takes nothing away"
        );
    }

    /// REJECT 1's third case, surfaced by the review's `Tab, Ctrl+U`
    /// example: the NEW binding is dead on arrival. `Resolver::feed` checks
    /// exact bindings before prefixes, so once `P` is bound on its own,
    /// `P, X` can never fire — writing it and reporting plain success is
    /// the same false-success class as REJECT 2.
    ///
    /// Refused, not merely reported: the alternative shapes (write it
    /// anyway and warn, or silently unbind the shorter chord to make room)
    /// both leave the user's file in a state they did not ask for, and
    /// `KeymapRebound` has no field to carry a warning. A refusal naming
    /// the offending prefix is actionable — unbind or rebind `P` first.
    #[test]
    fn rebinding_a_sequence_whose_prefix_is_already_bound_is_refused_and_writes_no_override() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        let (bound_chord, bound_command, _) = shipped_binding_and_a_different_command(&registry);
        let unused = an_unused_chord();
        let command = some_other_command(&registry, &[bound_command.as_str()]);
        let sequence = format!("{bound_chord}, {unused}");

        let err = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord: sequence.clone(),
                command,
            },
        )
        .expect_err("a sequence that can never fire must be refused");
        assert_eq!(err.kind, ApiErrorKind::InvalidChord);
        assert_eq!(err.target.as_deref(), Some(sequence.as_str()));
        assert!(
            err.reason.contains(&bound_chord),
            "the refusal must name the prefix that shadows the sequence, got: {}",
            err.reason
        );
        assert!(
            !path.exists(),
            "a refused rebind must write no override file at all, got one at {}",
            path.display()
        );
    }

    // ------- group-3 REJECT 2: bindings that fail at keypress time -------

    /// A registered command that genuinely cannot be dispatched with
    /// `args: Value::Null`, chosen from the catalog's own schemas: a
    /// non-empty `required` list means a field must be present, which JSON
    /// `null` can never satisfy. Deliberately NOT chosen by command id, and
    /// deliberately not chosen with the same predicate production uses.
    fn a_command_that_requires_arguments(registry: &Registry<Workspace>) -> String {
        let mut ids: Vec<String> = registry
            .enumerate()
            .iter()
            .filter(|meta| {
                serde_json::to_value(&meta.args_schema)
                    .expect("args schema serializes")
                    .get("required")
                    .and_then(|required| required.as_array())
                    .is_some_and(|required| !required.is_empty())
            })
            .map(|meta| meta.id.to_string())
            .collect();
        ids.sort();
        let id = ids
            .into_iter()
            .next()
            .expect("the catalog must contain at least one command with a required argument field");
        assert!(
            !commands_dispatchable_from_a_bare_chord(registry).contains(&id),
            "fixture sanity: `{id}` requires arguments, so it cannot also be in the pool of \
             commands a bare chord can dispatch"
        );
        id
    }

    /// REJECT 2: `RebindKey` validated only that the id was registered and
    /// then wrote `args: Value::Null`. 31 of the 66 catalog commands take a
    /// non-`NoArgs` argument type, so the binding loaded cleanly and then
    /// failed at KEYPRESS time with `InvalidArguments` — a success whose
    /// effect is inert by construction. It must be refused at rebind time,
    /// naming the command, and must write nothing.
    #[test]
    fn rebinding_to_a_command_that_requires_arguments_is_refused_and_writes_no_override() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        let command = a_command_that_requires_arguments(&registry);
        let chord = an_unused_chord();

        let err = handle_command(
            &mut ws,
            &registry,
            Command::RebindKey {
                args: None,
                chord,
                command: command.clone(),
            },
        )
        .expect_err("binding a chord to a command that needs arguments must be refused");
        assert_eq!(err.kind, ApiErrorKind::InvalidArguments);
        assert_eq!(err.target.as_deref(), Some(command.as_str()));
        assert!(
            !path.exists(),
            "a refused rebind must write no override file at all, got one at {}",
            path.display()
        );
    }

    /// REJECT 2's other edge, and the reason the refusal cannot be "does
    /// the args schema equal `NoArgs`'s": several args-TAKING commands
    /// deserialize from JSON `null` on purpose, precisely so a bare chord
    /// can dispatch them without a dialog (`file.edit`'s, `view.open`'s and
    /// `file.multi_rename.*`'s argument types all say so in their own doc
    /// comments, and the shipped map binds `F3`/`F4`/`Ctrl+M` exactly that
    /// way). Refusing those would take away rebinding for chords Quickthorn
    /// itself ships.
    #[test]
    fn commands_whose_arguments_accept_null_stay_rebindable() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let _dir = attach_keymap_stores(&mut ws);

        let no_args_schema =
            schemars::gen::SchemaGenerator::default().into_root_schema_for::<crate::NoArgs>();
        let pool = commands_dispatchable_from_a_bare_chord(&registry);
        assert!(
            pool.iter().any(|id| {
                registry
                    .enumerate()
                    .iter()
                    .find(|meta| meta.id.as_str() == id)
                    .is_some_and(|meta| meta.args_schema != no_args_schema)
            }),
            "fixture sanity: the pool must include a command with a non-`NoArgs` schema — \
             otherwise this test could not catch a refusal that simply compares schemas against \
             `NoArgs`"
        );

        let chord = an_unused_chord();
        for command in &pool {
            handle_command(
                &mut ws,
                &registry,
                Command::RebindKey {
                    args: None,
                    chord: chord.clone(),
                    command: command.clone(),
                },
            )
            .unwrap_or_else(|e| {
                panic!(
                    "`{command}`'s argument type deserializes from `null`, so a bare chord can \
                     dispatch it and the rebind must be accepted, got {e:?}"
                )
            });
        }
    }

    /// keymap-customization spec: "recovery does not require editing the
    /// file by hand" — reset-all must work even when `keymap.toml` is
    /// currently malformed, because it never reads the file it is about to
    /// overwrite (see the dispatch arm's doc comment). This is what a hand
    /// implementation using `overrides.clear` for EVERY entry (which would
    /// require a successful `load` first) would get wrong.
    #[test]
    fn reset_all_recovers_a_malformed_override_file_without_reading_it_first() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let registry = build_registry().expect("registry must build");
        let (_dir, user, settings) = temp_keymap_stores();
        let path = user.path().to_path_buf();
        std::fs::write(&path, "this is not [ valid toml").expect("write malformed fixture");
        ws.set_user_keymap_store(user);
        ws.set_settings_store(settings);

        handle_command(&mut ws, &registry, Command::ResetKeymap { chord: None })
            .expect("reset-all must succeed even against a malformed file");

        // The file must now be a valid, empty override document.
        let reloaded = ws
            .user_keymap_store()
            .expect("store attached")
            .load(phase2a_catalog())
            .expect("the file reset-all wrote must itself load cleanly");
        assert_eq!(reloaded.bindings().count(), 0);
        assert_eq!(reloaded.masked().count(), 0);
    }

    #[test]
    fn engine_direct_dispatch_handles_engine_only_queries_and_commands() {
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let journal_dir = tempfile::tempdir().expect("journal directory");
        let engine = quickthorn_ops::Engine::open_with_provider_identity(
            ws.vfs_provider(),
            quickthorn_ops::ProviderIdentity::new("fake:direct-dispatch"),
            quickthorn_ops::Journal::open(journal_dir.path().join("queue.jsonl"))
                .expect("journal opens"),
            ws.job_event_sink(),
        )
        .expect("engine opens");
        ws.attach_engine(Arc::new(engine));
        let engine = ws.engine().expect("workspace has engine");

        assert!(matches!(
            try_engine_query(engine, &Query::Undo),
            Some(Ok(QueryResult::Undo(_)))
        ));
        assert!(matches!(
            try_engine_query(engine, &Query::QueueSummary),
            Some(Ok(QueryResult::QueueSummary(_)))
        ));
        assert!(matches!(
            try_engine_query(
                engine,
                &Query::QueueWindow {
                    view: quickthorn_api::QueueView::Active,
                    offset: 0,
                    len: 20,
                    filter: None,
                }
            ),
            Some(Ok(QueryResult::QueueWindow(_)))
        ));
        assert!(
            try_engine_query(engine, &Query::Workspace).is_none(),
            "workspace queries must fall through to workspace lock"
        );
        assert!(
            try_engine_command(
                engine,
                &Command::PauseJob {
                    job: quickthorn_api::JobId::new(999_999),
                }
            )
            .is_some(),
            "engine control commands must route directly to the engine"
        );
        assert!(
            try_engine_command(engine, &Command::AppFocused).is_none(),
            "workspace commands must fall through to workspace lock"
        );
    }

    /// A read-only question answered through core: an answer for a job that
    /// is not parked on one, or for an unknown job, is refused with a typed
    /// error; so is one for an older question; the current answer resumes it.
    #[test]
    fn read_only_delete_answer_resolves_a_parked_job_and_refuses_the_rest() {
        let (mut ws, registry, _journal) = read_only_delete_workspace();
        let mkdir = ws
            .engine()
            .expect("engine")
            .submit(quickthorn_ops::JobSpec::new(
                quickthorn_ops::JobRequest::Mkdir { path: vp("/a/new") },
                quickthorn_api::ConflictPolicy::Fail,
            ))
            .expect("job submits");
        let answer = |job, expected_generation| Command::ResolveReadOnly {
            job,
            decision: quickthorn_api::ReadOnlyDecision::Delete,
            apply_to_all: false,
            expected_generation,
        };

        let err = handle_command(&mut ws, &registry, answer(mkdir, None))
            .expect_err("a job with no read-only question cannot take an answer");
        assert_eq!(err.kind, ApiErrorKind::Ops);
        assert!(err.reason.contains("read-only"), "{}", err.reason);
        let unknown = quickthorn_api::JobId::new(mkdir.get() + 100);
        let err = handle_command(&mut ws, &registry, answer(unknown, None))
            .expect_err("an unknown job cannot take an answer");
        assert_eq!(err.kind, ApiErrorKind::UnknownJob);

        let job = submit_read_only_delete(&mut ws, &registry, quickthorn_api::ReadOnlyPolicy::Ask);
        let engine = ws.engine().expect("engine").clone();
        assert_eq!(
            engine.wait(job),
            Some(quickthorn_api::JobState::AwaitingDecision)
        );
        let generation = engine.job(job).expect("job").generation;
        let err = handle_command(&mut ws, &registry, answer(job, Some(generation + 1)))
            .expect_err("an answer to another question is refused");
        assert_eq!(err.kind, ApiErrorKind::Ops);
        assert!(locked_exists(&ws));

        handle_command(&mut ws, &registry, answer(job, Some(generation))).expect("answer");
        assert_eq!(engine.wait(job), Some(quickthorn_api::JobState::Completed));
        assert!(!locked_exists(&ws));
    }

    /// `JobSubmission::Delete` carries its read-only policy to the engine:
    /// `Delete` removes the read-only file, `Skip` skips it, `Fail` fails it.
    #[test]
    fn read_only_delete_submission_carries_its_policy_to_the_engine() {
        use quickthorn_api::{JobState, ReadOnlyPolicy};
        // (policy, end state, removed, skipped, failed)
        for (policy, end, removed, skipped, failed) in [
            (ReadOnlyPolicy::Delete, JobState::Completed, true, 0, 0),
            (
                ReadOnlyPolicy::Skip,
                JobState::CompletedWithErrors,
                false,
                1,
                0,
            ),
            (
                ReadOnlyPolicy::Fail,
                JobState::CompletedWithErrors,
                false,
                0,
                1,
            ),
        ] {
            let (mut ws, registry, _journal) = read_only_delete_workspace();
            let job = submit_read_only_delete(&mut ws, &registry, policy);
            let engine = ws.engine().expect("engine").clone();
            assert_eq!(engine.wait(job), Some(end), "{policy:?}");
            let summary = engine.job(job).expect("job");
            assert_eq!(
                (summary.skipped, summary.failure_count),
                (skipped, failed),
                "{policy:?}"
            );
            assert_eq!(!locked_exists(&ws), removed, "{policy:?}");
        }
    }

    fn locked_exists(ws: &Workspace) -> bool {
        ws.vfs_provider().metadata(&vp("/a/locked.txt")).is_ok()
    }

    /// `/a/locked.txt`, read-only, on a FakeVfs that refuses read-only
    /// deletes the way Windows does, under a journaled engine.
    fn read_only_delete_workspace() -> (Workspace, Registry<Workspace>, tempfile::TempDir) {
        use quickthorn_vfs::VfsProvider as _;
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file_with_content("/a/locked.txt", b"locked".to_vec())
            .build()
            .refusing_read_only_deletes();
        vfs.set_attributes(
            &vp("/a/locked.txt"),
            &quickthorn_vfs::SetAttributesRequest {
                read_only: Some(true),
                ..Default::default()
            },
        )
        .expect("set read-only");
        let mut ws = workspace(vfs, "/a", "/a");
        let journal_dir = tempfile::tempdir().expect("journal directory");
        let engine = quickthorn_ops::Engine::open_with_provider_identity(
            ws.vfs_provider(),
            quickthorn_ops::ProviderIdentity::new("fake:read-only-delete"),
            quickthorn_ops::Journal::open(journal_dir.path().join("queue.jsonl"))
                .expect("journal opens"),
            ws.job_event_sink(),
        )
        .expect("engine opens");
        ws.attach_engine(Arc::new(engine));
        (
            ws,
            build_registry().expect("registry must build"),
            journal_dir,
        )
    }

    fn submit_read_only_delete(
        ws: &mut Workspace,
        registry: &Registry<Workspace>,
        read_only: quickthorn_api::ReadOnlyPolicy,
    ) -> quickthorn_api::JobId {
        let submit = Command::SubmitJob {
            submission: JobSubmission::Delete {
                targets: vec![quickthorn_api::VPathRepr::from("/a/locked.txt")],
                recursive: false,
                read_only,
            },
            conflict: quickthorn_api::ConflictPolicy::Fail,
            error: quickthorn_api::ErrorPolicy::default(),
        };
        match handle_command(ws, registry, submit).expect("delete submits") {
            Some(QueryResult::JobQueued(job)) => job,
            other => panic!("expected a queued job, got {other:?}"),
        }
    }
}
