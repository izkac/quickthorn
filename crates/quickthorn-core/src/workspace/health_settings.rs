use super::Workspace;
use crate::{CoreError, Result, Settings};
use quickthorn_api::{ArchivePasswordRetention, Command, HistorySettingsUpdate, QueryResult};
use quickthorn_ops::{Engine, RetentionError, RetentionPolicy};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

impl crate::SettingsStore {
    /// Validate a settings command and return the before and after values.
    /// This does not save settings or run the command's store side effects.
    pub fn preview_update(&self, command: Command) -> Result<(Settings, Settings)> {
        let before = self.load()?;
        let mut after = before.clone();
        match command {
            Command::UpdateSettings { .. } => merge(&mut after, command)?,
            Command::SetFolderTreeLayout { layout } => after.ui.folder_tree = layout,
            Command::SetGitEnabled { enabled } => {
                Workspace::validate_git_enabled(enabled)?;
                after.vcs.git = enabled;
            }
            Command::SetGitDimIgnored { enabled } => {
                Workspace::validate_git_dim_ignored(after.vcs.git)?;
                after.vcs.git_dim_ignored = enabled;
            }
            Command::SetVcsBadgePosition { position } => {
                after.vcs.badge_position = position;
            }
            Command::SetSvnEnabled { enabled } => {
                Workspace::validate_svn_enabled(enabled)?;
                after.vcs.svn = enabled;
            }
            Command::SetVcsQuickActionsEnabled { enabled } => {
                after.vcs.quick_actions = enabled;
            }
            Command::SetPinnedCommands { pinned_commands } => {
                after.ui.pinned_commands =
                    crate::settings::validate_pinned_commands(&pinned_commands)?;
            }
            _ => {
                return Err(CoreError::InvalidArguments {
                    id: "settings.set".to_owned(),
                    message: "expected a settings update command".to_owned(),
                });
            }
        }
        Ok((before, after))
    }
}

pub(super) fn merge(settings: &mut Settings, command: Command) -> Result<()> {
    merge_fields(settings, command)?;
    // The chosen file set may reference a pack already in the store.
    crate::settings::validate_icon_options(
        settings.ui.file_icon_set,
        settings.ui.toolbar_icon_set,
        &settings.ui.folder_color,
        &settings.ui.icon_pack,
    )?;
    Ok(())
}

fn merge_fields(settings: &mut Settings, command: Command) -> Result<()> {
    let Command::UpdateSettings {
        record_health,
        theme,
        first_run_seen,
        pane_split_percent,
        column_widths,
        fn_bar_hidden,
        dock,
        preset,
        quick_search,
        editor,
        editor_rules,
        open_created_file_in_editor,
        default_mode,
        wrap_f3,
        wrap_quick_view,
        maximized_f3,
        show_hidden,
        sort_key,
        sort_direction,
        confirm_permanent_delete,
        density,
        icon_size,
        cursor_style,
        selection_style,
        selection_opacity,
        confirm_trash,
        offer_elevated_retry,
        record_recent_searches,
        use_system_index,
        record_recent_folders,
        folder_suggestions,
        suggest_network_folders,
        suggest_removable_folders,
        suggestion_exclusions,
        project_places,
        history_keep_days,
        history_keep_jobs,
        dry_run: _,
        pinned_commands,
    } = command
    else {
        return Ok(());
    };
    let pane_split_percent = pane_split_percent
        .map(crate::settings::validate_pane_split_percent)
        .transpose()
        .map_err(CoreError::from)?;
    if let Some(theme) = theme {
        settings.ui.theme = crate::ThemeChoice::parse(&theme).map_err(CoreError::from)?;
    }
    if let Some(first_run_seen) = first_run_seen {
        settings.ui.first_run_seen = first_run_seen;
    }
    if let Some(pane_split_percent) = pane_split_percent {
        settings.ui.pane_split_percent = pane_split_percent;
    }
    if let Some(widths) = column_widths {
        settings.ui.column_widths = Some(
            crate::settings::validate_column_widths(
                i64::from(widths.ext),
                i64::from(widths.size),
                i64::from(widths.modified),
            )
            .map_err(CoreError::from)?,
        );
    }
    if let Some(fn_bar_hidden) = fn_bar_hidden {
        settings.ui.fn_bar_hidden = fn_bar_hidden;
    }
    if let Some(transfer) = dock.transfer {
        if let Some(speed_limit) = transfer.speed_limit {
            crate::settings::validate_transfer_speed_limit(speed_limit)?;
            settings.transfer.speed_limit = speed_limit;
        }
        if let Some(verify) = transfer.verify {
            settings.transfer.verify = verify;
        }
    }
    apply_ops(&mut settings.ops, dock.ops);
    if let Some(mode) = dock.context_menu {
        settings.ui.context_menu = crate::settings::parse_context_menu_mode(&mode)?;
    }
    if let Some(enabled) = dock.right_click_selects {
        settings.ui.right_click_selects = enabled;
    }
    if let Some(enabled) = dock.exact_sizes {
        settings.ui.exact_sizes = enabled;
    }
    if let Some(enabled) = dock.folder_brackets {
        settings.ui.folder_brackets = enabled;
    }
    if let Some(enabled) = dock.confirm_drop {
        settings.ui.confirm_drop = enabled;
    }
    if let Some(enabled) = dock.keep_marks {
        settings.ui.keep_marks = enabled;
    }
    if let Some(enabled) = dock.rename_selects_extension {
        settings.ui.rename_selects_extension = enabled;
    }
    if let Some(choice) = dock.mouse_back_button {
        settings.ui.mouse_back_button = crate::settings::parse_mouse_back_button(&choice)?;
    }
    if let Some(files) = dock.file_icon_set {
        settings.ui.file_icon_set = crate::settings::parse_icon_set("ui.file_icon_set", &files)?;
    }
    if let Some(toolbar) = dock.toolbar_icon_set {
        settings.ui.toolbar_icon_set =
            crate::settings::parse_icon_set("ui.toolbar_icon_set", &toolbar)?;
    }
    if let Some(color) = dock.folder_color {
        settings.ui.folder_color = color;
    }
    if let Some(native) = dock.native_app_icons {
        settings.ui.native_app_icons = native;
    }
    if let Some(pack) = dock.icon_pack {
        settings.ui.icon_pack = pack;
    }
    if let Some(row_hover) = dock.row_hover {
        settings.ui.row_hover = row_hover;
    }
    if let Some(row_hover_color) = dock.row_hover_color {
        settings.ui.row_hover_color = crate::settings::parse_row_hover_color(&row_hover_color)?;
    }
    if let Some(background) = dock.background {
        settings.ui.background = crate::settings::parse_background(&background)?;
    }
    if let Some(accent) = dock.accent {
        settings.ui.accent = crate::settings::parse_accent(&accent)?;
    }
    if let Some(format) = dock.date_format {
        settings.ui.date_format = crate::settings::parse_date_format(&format)?;
    }
    if let Some(format) = dock.time_format {
        settings.ui.time_format = crate::settings::parse_time_format(&format)?;
    }
    if let Some(theme) = dock.system_dark_theme {
        settings.ui.system_dark_theme = crate::settings::parse_system_dark_theme(&theme)?;
    }
    if let Some(enabled) = dock.auto_view {
        settings.ui.auto_view = enabled;
    }
    if let Some(size) = dock.thumbnail_size {
        settings.ui.thumbnail_size = crate::settings::parse_thumbnail_size(&size)?;
    }
    if let Some(mb) = dock.thumbnail_cache_max_mb {
        settings.ui.thumbnail_cache_max_mb = crate::settings::validate_thumbnail_cache_mb(mb)?;
    }
    if let Some(set) = dock.default_column_set {
        settings.ui.default_column_set = crate::settings::parse_column_set(&set)?;
    }
    if let Some(pinned_commands) = pinned_commands {
        settings.ui.pinned_commands = crate::settings::validate_pinned_commands(&pinned_commands)?;
    }
    if let Some(quick_actions) = dock.vcs_quick_actions {
        settings.vcs.quick_actions = quick_actions;
    }
    if let Some(retention) = dock.remember_passwords {
        settings.archive.remember_passwords =
            crate::settings::parse_archive_password_retention(&retention)?;
    }
    if let Some(performance) = dock.performance {
        if let Some(write_mode) = performance.write_mode {
            settings.performance.write_mode =
                crate::settings::parse_performance_write_mode(&write_mode)?;
        }
        if let Some(ntfs_mft_scan) = performance.ntfs_mft_scan {
            settings.performance.ntfs_mft_scan = ntfs_mft_scan;
        }
    }
    if let Some(clipboard) = dock.clipboard {
        if let Some(clear_after) = clipboard.clear_after {
            settings.clipboard.clear_after =
                crate::settings::parse_clipboard_clear_after(&clear_after)?;
        }
        if let Some(skip_history) = clipboard.skip_history {
            settings.clipboard.skip_history = skip_history;
        }
    }
    if let Some(check) = dock.updates.and_then(|updates| updates.check) {
        settings.updates.check = check;
    }
    if let Some(visible) = dock.cmdline.command_dock {
        settings.ui.command_dock = visible;
    }
    if let Some(shell) = dock.cmdline.shell {
        settings.tools.shell = crate::settings::normalize_program_setting(Some(shell));
    }
    if let Some(terminal) = dock.cmdline.terminal {
        settings.tools.terminal = crate::settings::normalize_program_setting(Some(terminal));
    }
    if let Some(preset) = preset {
        settings.keymap.preset = crate::KeymapPreset::parse(&preset).map_err(CoreError::from)?;
    }
    if let Some(mode) = quick_search {
        settings.keymap.quick_search = mode;
    }
    if let Some(editor) = editor {
        crate::settings::validate_editor_setting(&editor).map_err(CoreError::from)?;
        settings.tools.editor = editor;
    }
    if let Some(rules) = editor_rules {
        settings.tools.editor_rules =
            crate::settings::validate_editor_rules(&rules).map_err(CoreError::from)?;
    }
    apply_tool_extras(
        &mut settings.tools,
        dock.editor_line_args,
        open_created_file_in_editor,
        dock.remote_edit_sync_mode.as_deref(),
        dock.remote_edit_max_bytes,
    )?;
    if let Some(default_mode) = default_mode {
        settings.viewer.default_mode =
            crate::ViewerDefaultMode::parse(&default_mode).map_err(CoreError::from)?;
    }
    if let Some(wrap_f3) = wrap_f3 {
        settings.viewer.wrap_f3 = wrap_f3;
    }
    if let Some(wrap_quick_view) = wrap_quick_view {
        settings.viewer.wrap_quick_view = wrap_quick_view;
    }
    if let Some(maximized_f3) = maximized_f3 {
        settings.viewer.maximized_f3 = maximized_f3;
    }
    if let Some(show_hidden) = show_hidden {
        settings.panel.show_hidden = show_hidden;
    }
    if let Some(sort_key) = sort_key {
        settings.panel.sort_key =
            crate::settings::parse_sort_key(&sort_key).map_err(CoreError::from)?;
    }
    if let Some(sort_direction) = sort_direction {
        settings.panel.sort_direction =
            crate::settings::parse_sort_direction(&sort_direction).map_err(CoreError::from)?;
    }
    if let Some(confirm_permanent_delete) = confirm_permanent_delete {
        settings.safety.confirm_permanent_delete = confirm_permanent_delete;
    }
    if let Some(density) = density {
        settings.ui.density =
            crate::settings::DensityChoice::parse(&density).map_err(CoreError::from)?;
    }
    if let Some(icon_size) = icon_size {
        settings.ui.icon_size =
            crate::settings::IconSizeChoice::parse(&icon_size).map_err(CoreError::from)?;
    }
    if let Some(cursor_style) = cursor_style {
        settings.ui.cursor_style =
            crate::settings::CursorStyleChoice::parse(&cursor_style).map_err(CoreError::from)?;
    }
    if let Some(selection_style) = selection_style {
        settings.ui.selection_style =
            crate::settings::SelectionStyleChoice::parse(&selection_style)
                .map_err(CoreError::from)?;
    }
    if let Some(selection_opacity) = selection_opacity {
        settings.ui.selection_opacity =
            crate::settings::validate_selection_opacity(selection_opacity)
                .map_err(CoreError::from)?;
    }
    if let Some(offer) = offer_elevated_retry {
        settings.safety.offer_elevated_retry = offer;
    }
    if let Some(confirm_trash) = confirm_trash {
        settings.safety.confirm_trash = confirm_trash;
    }
    if let Some(record_recent_searches) = record_recent_searches {
        settings.find.record_recent_searches = record_recent_searches;
    }
    if let Some(use_system_index) = use_system_index {
        settings.find.use_system_index =
            crate::UseSystemIndex::parse(&use_system_index).map_err(CoreError::from)?;
    }
    if let Some(enabled) = record_recent_folders {
        settings.navigation.record_recent_folders = enabled;
    }
    if let Some(enabled) = folder_suggestions {
        settings.navigation.folder_suggestions = Some(enabled);
    }
    if let Some(enabled) = suggest_network_folders {
        settings.navigation.suggest_network_folders = enabled;
    }
    if let Some(enabled) = suggest_removable_folders {
        settings.navigation.suggest_removable_folders = enabled;
    }
    if let Some(patterns) = suggestion_exclusions {
        crate::settings::validate_suggestion_exclusions(&patterns).map_err(CoreError::from)?;
        settings.navigation.suggestion_exclusions = patterns.into_vec();
    }
    if let Some(enabled) = project_places {
        settings.navigation.project_places = enabled;
    }
    if let Some(enabled) = record_health {
        settings.favorites.record_health = enabled;
    }
    if let Some(days) = history_keep_days {
        settings.history.keep_days = days;
    }
    if let Some(jobs) = history_keep_jobs {
        settings.history.keep_jobs = jobs;
    }
    validate_limits(settings)?;
    Ok(())
}

/// The History and undo limits are each checked as one pair of values.
fn validate_limits(settings: &Settings) -> Result<()> {
    settings.history.retention_policy()?;
    settings.ops.undo_limits()?;
    Ok(())
}

fn apply_tool_extras(
    tools: &mut crate::ToolsSettings,
    editor_line_args: Option<Option<Vec<String>>>,
    open_created: Option<bool>,
    remote_edit_sync_mode: Option<&str>,
    remote_edit_max_bytes: Option<i64>,
) -> Result<()> {
    if let Some(args) = editor_line_args {
        crate::settings::validate_editor_line_args(args.as_deref())?;
        tools.editor_line_args = args;
    }
    if let Some(open_created) = open_created {
        tools.open_created_file_in_editor = open_created;
    }
    if let Some(mode) = remote_edit_sync_mode {
        tools.remote_edit_sync_mode = crate::RemoteEditSyncMode::parse(mode)?;
    }
    if let Some(bytes) = remote_edit_max_bytes {
        tools.remote_edit_max_bytes = crate::settings::validate_remote_edit_max_bytes(bytes)?;
    }
    Ok(())
}

fn apply_ops(ops: &mut crate::OpsSettings, update: Option<quickthorn_api::OpsSettingsUpdate>) {
    let Some(update) = update else {
        return;
    };
    if let Some(steps) = update.undo_max_steps {
        ops.undo_max_steps = steps;
    }
    if let Some(megabytes) = update.undo_backup_max_mb {
        ops.undo_backup_max_mb = megabytes;
    }
}

#[derive(Clone)]
pub(super) struct PublishedSettings {
    pub sequence: u64,
    pub settings: Arc<Settings>,
    archive_tightening: u64,
}
#[derive(Default)]
pub(super) struct SettingsPublications {
    state: std::sync::Mutex<PublicationState>,
    consumed: std::sync::atomic::AtomicU64,
}

#[derive(Default)]
struct PublicationState {
    current: Option<PublishedSettings>,
    engine: std::sync::Weak<quickthorn_ops::Engine>,
}

impl SettingsPublications {
    pub(super) fn publish(&self, settings: Settings) -> u64 {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let sequence = state
            .current
            .as_ref()
            .map_or(1, |published| published.sequence.wrapping_add(1));
        // A later save may be published before the workspace handles this one.
        // Keep the tightening so its password eviction still runs.
        let archive_tightening = state.current.as_ref().map_or(0, |previous| {
            if previous.settings.archive.remember_passwords == ArchivePasswordRetention::UntilExit
                && settings.archive.remember_passwords == ArchivePasswordRetention::WhileOpen
            {
                sequence
            } else {
                previous.archive_tightening
            }
        });
        if let Some(engine) = state.engine.upgrade() {
            // The store validated this value with the same rule as the engine.
            engine.set_elevation_enabled(settings.safety.offer_elevated_retry);
            let _ = engine.set_global_speed_limit(settings.transfer.speed_limit);
        }
        state.current = Some(PublishedSettings {
            sequence,
            settings: Arc::new(settings),
            archive_tightening,
        });
        sequence
    }

    pub(super) fn attach_engine(&self, engine: &Arc<quickthorn_ops::Engine>) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(published) = &state.current {
            engine.set_elevation_enabled(published.settings.safety.offer_elevated_retry);
            let _ = engine.set_global_speed_limit(published.settings.transfer.speed_limit);
        }
        state.engine = Arc::downgrade(engine);
    }

    pub(super) fn latest(&self) -> Option<PublishedSettings> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .current
            .clone()
    }
}

/// Prepared under Workspace; every settings read/write and state wait runs in perform.
pub struct PreparedFavoriteHealthSettings {
    command: Command,
    store: crate::SettingsStore,
    engine: Option<Arc<Engine>>,
    searches: Option<crate::SavedSearchStore>,
    suggestions: Arc<super::suggestions::SuggestionsState>,
    writer: Option<crate::favorite_health_recorder::FavoriteHealthFlushHandle>,
    gate: Arc<std::sync::Mutex<()>>,
    publications: Arc<SettingsPublications>,
    permission: Arc<AtomicBool>,
    request: Option<(Arc<std::sync::atomic::AtomicU64>, u64)>,
}
pub struct FavoriteHealthSettingsOutcome {
    result: Result<Option<QueryResult>>,
    publication: u64,
    completion: Option<
        std::result::Result<
            crate::favorite_health_recorder::Completion,
            crate::favorite_state_store::FavoriteStateDiagnostic,
        >,
    >,
}
impl PreparedFavoriteHealthSettings {
    pub fn perform(self) -> FavoriteHealthSettingsOutcome {
        let mut outcome = FavoriteHealthSettingsOutcome {
            result: Ok(None),
            publication: 0,
            completion: None,
        };
        outcome.result = (|| {
            let guard = self
                .gate
                .lock()
                .map_err(|_| CoreError::SettingsIo("settings writer is unavailable".into()))?;
            let current = || {
                self.request
                    .as_ref()
                    .is_none_or(|(latest, selected)| latest.load(Ordering::Acquire) == *selected)
            };
            if !current() {
                return Err(CoreError::SettingsIo(
                    "favorite health request was superseded".into(),
                ));
            }
            let mut settings = self.store.load().map_err(CoreError::from)?;
            let previous = settings.clone();
            merge(&mut settings, self.command.clone())?;
            let Command::UpdateSettings {
                record_health,
                record_recent_searches,
                history_keep_days,
                history_keep_jobs,
                dry_run,
                dock,
                ..
            } = self.command
            else {
                return Ok(None);
            };
            let ops_update = dock.ops.is_some();
            let history_policy = (history_keep_days.is_some() || history_keep_jobs.is_some())
                .then(|| settings.history.retention_policy())
                .transpose()?;
            if dry_run == Some(true) {
                let policy = history_policy.ok_or_else(|| CoreError::InvalidArguments {
                    id: "settings.set".to_owned(),
                    message: "a History dry run requires a History retention setting".to_owned(),
                })?;
                let outcome = update_history(self.engine.as_deref(), policy, true)?;
                return Ok(Some(QueryResult::HistorySettingsUpdated(outcome)));
            }
            if record_recent_searches == Some(false) {
                if let Some(store) = self.searches {
                    store.clear_recent()?;
                }
            }
            let changed =
                Workspace::suggestion_controls_changed(&previous.navigation, &settings.navigation);
            let enabling = !previous
                .navigation
                .suggestions_effective(crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS)
                && settings
                    .navigation
                    .suggestions_effective(crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS);
            let before_save = if enabling {
                Some(
                    super::suggestions::apply_settings(
                        &self.suggestions,
                        &previous.navigation,
                        &settings.navigation,
                    )
                    .map_err(crate::error::suggestion_failure)?,
                )
            } else {
                None
            };
            let transition = record_health.is_some_and(|enabled| {
                !enabled
                    || enabled != previous.favorites.record_health
                    || !self.permission.load(Ordering::Acquire)
            });
            let enable = transition && settings.favorites.record_health;
            // The off setting is the durable retry marker across process exit.
            if enable {
                settings.favorites.record_health = false;
            }
            if let Err(error) = self.store.save(&settings) {
                if enabling {
                    let _ = super::suggestions::apply_settings(
                        &self.suggestions,
                        &settings.navigation,
                        &previous.navigation,
                    );
                }
                return Err(error.into());
            }
            outcome.publication = self.publications.publish(settings.clone());
            let history = apply_to_engine(
                self.engine.as_deref(),
                history_policy,
                ops_update.then_some(settings.ops),
            );
            let report = if let Some(report) = before_save {
                Some(report)
            } else if changed {
                Some(
                    super::suggestions::apply_settings(
                        &self.suggestions,
                        &previous.navigation,
                        &settings.navigation,
                    )
                    .map_err(crate::error::suggestion_failure)?,
                )
            } else {
                None
            };
            drop(guard);
            if transition {
                self.permission.store(false, Ordering::Release);
                let result = self
                    .writer
                    .as_ref()
                    .ok_or(crate::favorite_state_store::FavoriteStateDiagnostic::Busy)
                    .and_then(|writer| {
                        writer.set_recording(enable, enable, Duration::from_secs(5))
                    });
                let failure = result.as_ref().err().cloned();
                outcome.completion = Some(result);
                if let Some(error) = failure {
                    return Err(CoreError::SettingsIo(format!(
                        "favorite health transition pending: {error}"
                    )));
                }
                if enable {
                    let _guard = self.gate.lock().map_err(|_| {
                        CoreError::SettingsIo("settings writer is unavailable".into())
                    })?;
                    if !current() {
                        return Err(CoreError::SettingsIo(
                            "favorite health enable was superseded; recording remains off".into(),
                        ));
                    }
                    settings = self.store.load().map_err(CoreError::from)?;
                    settings.favorites.record_health = true;
                    self.store.save(&settings).map_err(CoreError::from)?;
                    outcome.publication = self.publications.publish(settings.clone());
                    self.permission.store(true, Ordering::Release);
                }
            }
            let recent_folders = super::recent_store::apply_settings(
                &self.suggestions,
                &previous.navigation,
                &settings.navigation,
            );
            let history = history?;
            Ok(match (report, recent_folders) {
                (Some(report), recent_folders) => Some(QueryResult::SuggestionSettingsUpdated {
                    disabled: report.disabled,
                    purge: report.purge,
                    fresh: report.fresh,
                    history,
                    recent_folders,
                }),
                (None, Some(recent_folders)) => Some(QueryResult::SuggestionSettingsUpdated {
                    disabled: None,
                    purge: None,
                    fresh: false,
                    history,
                    recent_folders: Some(recent_folders),
                }),
                (None, None) => history.map(QueryResult::HistorySettingsUpdated),
            })
        })();
        outcome
    }
}
/// Apply a saved History retention change and undo limits to the running
/// engine.
fn apply_to_engine(
    engine: Option<&Engine>,
    history: Option<RetentionPolicy>,
    ops: Option<crate::OpsSettings>,
) -> Result<Option<HistorySettingsUpdate>> {
    let history = history
        .map(|policy| update_history(engine, policy, false))
        .transpose()?;
    if let Some(ops) = ops {
        apply_undo_limits(engine, ops)?;
    }
    Ok(history)
}

/// Give a running engine the saved undo limits; lowering one drops the
/// oldest undo steps at once. Without an engine the host applies them when
/// it opens its queue.
fn apply_undo_limits(engine: Option<&Engine>, ops: crate::OpsSettings) -> Result<()> {
    let Some(engine) = engine else {
        return Ok(());
    };
    engine.set_undo_limits(ops.undo_limits()?).map_err(|error| {
        CoreError::Ops(format!(
            "Undo settings were saved, but older undo steps could not be dropped: {error}"
        ))
    })
}

fn update_history(
    engine: Option<&Engine>,
    policy: RetentionPolicy,
    dry_run: bool,
) -> Result<HistorySettingsUpdate> {
    if dry_run && engine.is_none() {
        return Err(CoreError::NoEngine);
    }
    let outcome = match engine
        .map(|engine| engine.set_history_retention(policy, dry_run))
        .transpose()
    {
        Ok(outcome) => outcome,
        Err(RetentionError::Busy) if !dry_run => None,
        Err(error) if dry_run => {
            return Err(CoreError::Ops(format!(
                "could not preview History retention: {error}"
            )));
        }
        Err(error) => {
            return Err(CoreError::Ops(format!(
                "History settings were saved, but retention could not be applied: {error}"
            )));
        }
    };
    Ok(HistorySettingsUpdate {
        apply_on_next_open: outcome.is_none(),
        removed: outcome.map(|outcome| outcome.removed),
    })
}

impl Workspace {
    pub fn prepare_favorite_health_settings(
        &mut self,
        command: &Command,
    ) -> Result<Option<PreparedFavoriteHealthSettings>> {
        let Command::UpdateSettings {
            record_health,
            dry_run,
            ..
        } = command
        else {
            return Ok(None);
        };
        let record_health = record_health.filter(|_| *dry_run != Some(true));
        // Validate supplied values before changing even the local permission.
        merge_fields(&mut Settings::default(), command.clone())?;
        let store = crate::dispatch::settings_store(self)?.clone();
        let permission = if *dry_run == Some(true) {
            Arc::new(AtomicBool::new(true))
        } else if record_health == Some(false) {
            self.favorite_health.suppress_health()
        } else {
            self.favorite_health
                .permission
                .get_or_insert_with(|| Arc::new(AtomicBool::new(true)))
                .clone()
        };
        let request = record_health.map(|_| {
            let latest = self.favorite_health.settings_request.clone();
            let selected = latest.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            (latest, selected)
        });
        Ok(Some(PreparedFavoriteHealthSettings {
            command: command.clone(),
            store,
            engine: self.engine().cloned(),
            searches: self.saved_search_store.clone(),
            suggestions: self.suggestions.clone(),
            writer: self.favorite_health_flush_handle(),
            gate: self.favorite_health.settings_gate.clone(),
            publications: self.favorite_health.settings_publications.clone(),
            permission,
            request,
        }))
    }
    pub(super) fn apply_published_settings(&mut self) {
        let Some(published) = self.favorite_health.settings_publications.latest() else {
            return;
        };
        let consumed = self
            .favorite_health
            .settings_publications
            .consumed
            .load(Ordering::Acquire);
        if published.sequence > consumed {
            self.apply_archive_password_retention(
                published.settings.archive.remember_passwords,
                published.archive_tightening > consumed,
            );
            quickthorn_platform::ntfs_mft::set_settings_opt_in(
                published.settings.performance.ntfs_mft_scan,
            );
            self.cmdline
                .configure_shell(published.settings.tools.shell.as_deref());
            self.set_record_recent_folders(published.settings.navigation.record_recent_folders);
            self.project_places
                .set_enabled(published.settings.navigation.project_places);
            self.vcs_ancestry_cache
                .set_enabled(published.settings.vcs.quick_actions);
            self.configure_enrichment(&published.settings.ui);
            self.favorite_health
                .settings_publications
                .consumed
                .store(published.sequence, Ordering::Release);
        }
    }
    pub fn finish_favorite_health_settings(
        &mut self,
        outcome: FavoriteHealthSettingsOutcome,
    ) -> Result<Option<QueryResult>> {
        self.apply_published_settings();
        let latest = self
            .favorite_health
            .settings_publications
            .latest()
            .map_or(0, |p| p.sequence);
        if let Some(completion) = outcome.completion {
            match completion {
                Ok(completion) => self
                    .favorite_health
                    .apply_settings_completion(Ok(completion), &self.hotlist),
                Err(error) if outcome.publication != 0 && outcome.publication == latest => {
                    self.favorite_health
                        .apply_settings_completion(Err(error), &self.hotlist);
                }
                Err(_) => {}
            }
        }
        // Cache loading uses the current Runtime permission, never an old outcome's token.
        self.poll_favorite_health_cache();
        outcome.result
    }
}
