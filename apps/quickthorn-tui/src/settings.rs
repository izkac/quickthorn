//! Terminal Settings screen. The shared settings store owns the values.

use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{
    ArchivePasswordRetention, BackgroundChoice, CmdlineSettingsUpdate, Command, DensityChoice,
    FindIndexSetting, IconSizeChoice, KeymapPreset, PerformanceSettingsUpdate, SettingsSnapshot,
    SortDirection, SortKey, SystemDarkTheme, ThemeChoice, TimeFormat, ViewerDefaultMode, WriteMode,
};
use quickthorn_core::{parse_accent, ACCENT_PRESETS};
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::managed_settings::{self, ManagedSettings};
use crate::presentation;
use crate::theme::TuiTheme;

const SAMPLE_CURSOR: &str = "> Sample report.txt";
const SAMPLE_SELECTED: &str = "* Sample notes.txt";
const SAMPLE_PLAIN: &str = "  Sample plans";
pub(crate) const ARCHIVE_PASSWORD_RETENTION_NOTE: &str =
    "Passwords are kept only in memory and are never saved to disk.";
pub(crate) const PERFORMANCE_WRITE_MODE_NOTE: &str =
    "Safe stages new files atomically with Undo. Fast writes brand-new unverified files directly for maximum speed (overwrites stay atomic, Undo unavailable).";
// Why a choice changes nothing here. Each fits one row of a 60-column screen.
const NO_TRUECOLOR_NOTE: &str = "No 24-bit color here, so only the desktop app shows this.";
const NO_COLOR_NOTE: &str = "No color here, so only the desktop app shows this.";
const SYSTEM_THEME_NOTE: &str = "System keeps your terminal's own colors.";
const COLOR_CODE_ERROR: &str = "Enter a color like #2A9D8F.";
pub(crate) const PERFORMANCE_NTFS_MFT_NOTE: &str =
    "Read the Windows NTFS MFT directly for space usage when elevated. Falls back cleanly to the normal parallel scanner otherwise.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Appearance,
    Keymap,
    Tools,
    General,
    Performance,
    Archives,
    Managed,
}

const SECTIONS: [Section; 7] = [
    Section::Appearance,
    Section::Keymap,
    Section::Tools,
    Section::General,
    Section::Performance,
    Section::Archives,
    Section::Managed,
];

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Keymap => "Keymap",
            Self::Tools => "Tools",
            Self::General => "General",
            Self::Performance => "Performance",
            Self::Archives => "Archives",
            Self::Managed => "Managed Folders",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    Search,
    Field(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Normal,
    Muted,
    Warning,
    Selected,
    Error,
    SampleCursor,
    SampleSelected,
    SamplePlain,
}

struct Row {
    text: String,
    role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RebindRequest {
    Rebind { chord: String, command: String },
    Missing { id: String },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SettingsAction {
    Stay,
    Close,
    Save,
    Retry,
    OpenFileColors,
    AskClearSuggestions,
    ClearSuggestions,
    Managed(managed_settings::Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldId {
    Theme,
    Style,
    Accent,
    SystemDarkTheme,
    DateFormat,
    TimeFormat,
    FileColors,
    Preset,
    QuickSearch,
    Editor,
    OpenCreatedFileInEditor,
    Terminal,
    Capture,
    Command,
    Display,
    Suggestions,
    SuggestNetwork,
    SuggestRemovable,
    Exclusions,
    Exclusion(usize),
    ClearSuggestions,
    ElevatedRetry,
    IndexDefault,
    ArchivePasswords,
    PerformanceWriteMode,
    PerformanceNtfsMftScan,
    VcsQuickActions,
    VerifyCopies,
    GlobalTransferLimit,
}

#[derive(Debug, Clone, Default)]
struct Edits {
    theme: Option<ThemeChoice>,
    background: Option<BackgroundChoice>,
    accent: Option<String>,
    system_dark_theme: Option<SystemDarkTheme>,
    date_format: Option<String>,
    time_format: Option<TimeFormat>,
    offer_elevated_retry: Option<bool>,
    index_default: Option<FindIndexSetting>,
    archive_passwords: Option<ArchivePasswordRetention>,
    performance_write_mode: Option<WriteMode>,
    performance_ntfs_mft_scan: Option<bool>,
    transfer: quickthorn_api::TransferSettingsUpdate,
    preset: Option<KeymapPreset>,
    quick_search: Option<quickthorn_api::QuickSearchMode>,
    editor: Option<String>,
    open_created_file_in_editor: Option<bool>,
    terminal: Option<String>,
    vcs_quick_actions: Option<bool>,
    folder_suggestions: Option<bool>,
    suggest_network_folders: Option<bool>,
    suggest_removable_folders: Option<bool>,
    suggestion_exclusions: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Capture {
    Idle,
    Armed,
    Held,
}

#[derive(Debug, Clone)]
pub(crate) struct SettingsScreen {
    section: Section,
    query: String,
    focus: Focus,
    loaded: Option<SettingsSnapshot>,
    load_error: Option<String>,
    settings_path: String,
    keymap_note: Option<String>,
    edits: Edits,
    capture: Capture,
    captured: Option<String>,
    command_target: String,
    save_error: Option<String>,
    saved: bool,
    io_failed: bool,
    exclusion_draft: Option<String>,
    transfer_limit_draft: Option<String>,
    accent_draft: Option<String>,
    /// (24-bit color, colorless) on this terminal.
    capabilities: (bool, bool),
    clear_count: Option<u64>,
    suggestion_status: Option<String>,
    suggestions_diagnostic: Option<String>,
    index_availability: Option<String>,
    vcs_quick_actions: bool,
    managed: ManagedSettings,
}

impl SettingsScreen {
    pub(crate) fn from_loaded(
        loaded: Result<SettingsSnapshot, String>,
        settings_path: String,
        keymap_note: Option<String>,
    ) -> Self {
        let (loaded, load_error) = match loaded {
            Ok(snapshot) => (Some(snapshot), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            section: Section::Appearance,
            query: String::new(),
            focus: Focus::Search,
            loaded,
            load_error,
            settings_path,
            keymap_note,
            edits: Edits::default(),
            capture: Capture::Idle,
            captured: None,
            command_target: String::new(),
            save_error: None,
            saved: false,
            io_failed: false,
            exclusion_draft: None,
            transfer_limit_draft: None,
            accent_draft: None,
            capabilities: (false, false),
            clear_count: None,
            suggestion_status: None,
            suggestions_diagnostic: None,
            index_availability: None,
            vcs_quick_actions: true,
            managed: ManagedSettings::default(),
        }
    }

    pub(crate) fn set_index_availability(&mut self, availability: Option<String>) {
        self.index_availability = availability;
    }

    pub(crate) fn set_vcs_quick_actions(&mut self, enabled: bool) {
        self.vcs_quick_actions = enabled;
    }

    pub(crate) fn set_terminal_capabilities(&mut self, capabilities: (bool, bool)) {
        self.capabilities = capabilities;
    }

    pub(crate) fn handle_key(&mut self, event: KeyEvent) -> SettingsAction {
        if self.managed.editing() {
            return self
                .managed
                .handle_key(event)
                .map_or(SettingsAction::Stay, SettingsAction::Managed);
        }
        if self.clear_count.is_some() {
            return match event.code {
                KeyCode::Char('y') => SettingsAction::ClearSuggestions,
                KeyCode::Char('n') | KeyCode::Esc => {
                    self.clear_count = None;
                    SettingsAction::Stay
                }
                _ => SettingsAction::Stay,
            };
        }
        if let Some(draft) = &mut self.transfer_limit_draft {
            match event.code {
                KeyCode::Esc => {
                    self.transfer_limit_draft = None;
                    self.edits.transfer.speed_limit = None;
                    self.save_error = None;
                }
                KeyCode::Enter => match crate::transfer::parse_limit(draft) {
                    Ok(limit) => {
                        self.edits.transfer.speed_limit = Some(limit);
                        return SettingsAction::Save;
                    }
                    Err(error) => self.fail_validation(error),
                },
                _ => {
                    if crate::transfer::edit_option_text(draft, event) {
                        self.save_error = (!draft.is_empty())
                            .then(|| crate::transfer::parse_limit(draft).err())
                            .flatten();
                    }
                }
            }
            return SettingsAction::Stay;
        }
        if let Some(draft) = &mut self.accent_draft {
            match event.code {
                KeyCode::Esc => {
                    self.accent_draft = None;
                    self.edits.accent = None;
                    self.save_error = None;
                    self.io_failed = false;
                }
                KeyCode::Enter => {
                    let code = draft.trim();
                    let code = format!("#{}", code.strip_prefix('#').unwrap_or(code));
                    match parse_accent(&code) {
                        Ok(accent) => {
                            self.edits.accent = Some(accent);
                            return SettingsAction::Save;
                        }
                        Err(_) => self.fail_validation(COLOR_CODE_ERROR.to_string()),
                    }
                }
                _ => {
                    if crate::transfer::edit_option_text(draft, event) {
                        self.save_error = None;
                    }
                }
            }
            return SettingsAction::Stay;
        }
        if self.exclusion_draft.is_some() {
            match event.code {
                KeyCode::Esc => {
                    self.exclusion_draft = None;
                    self.edits.suggestion_exclusions = None;
                }
                KeyCode::Backspace => {
                    self.exclusion_draft.as_mut().map(|draft| draft.pop());
                }
                KeyCode::Enter => {
                    let draft = self.exclusion_draft.as_deref().unwrap_or_default().trim();
                    if !draft.is_empty() {
                        let mut patterns = self
                            .loaded
                            .as_ref()
                            .map(|snapshot| snapshot.navigation.suggestion_exclusions.clone())
                            .unwrap_or_default();
                        patterns.push(draft.to_string());
                        self.edits.suggestion_exclusions = Some(patterns);
                        return SettingsAction::Save;
                    }
                }
                KeyCode::Char(ch)
                    if event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT =>
                {
                    if let Some(draft) = self.exclusion_draft.as_mut() {
                        if draft.len() + ch.len_utf8() <= 4096 {
                            draft.push(ch);
                        }
                    }
                }
                _ => {}
            }
            return SettingsAction::Stay;
        }
        if event.code == KeyCode::Esc && matches!(self.capture, Capture::Armed | Capture::Held) {
            self.capture = Capture::Idle;
            self.captured = None;
            return SettingsAction::Stay;
        }
        if self.capture == Capture::Armed {
            return self.take_capture(event);
        }
        if event.code == KeyCode::Esc {
            return SettingsAction::Close;
        }
        if event.modifiers.contains(KeyModifiers::CONTROL) && event.code == KeyCode::Char('s') {
            return SettingsAction::Save;
        }
        if event.modifiers.contains(KeyModifiers::CONTROL) && event.code == KeyCode::Char('r') {
            if self.section == Section::Managed {
                return SettingsAction::Managed(managed_settings::Action::Reload);
            }
            return SettingsAction::Retry;
        }
        if let Focus::Field(index) = self.focus {
            let ordinary = self.filtered_fields().len();
            if index >= ordinary
                && index - ordinary < self.managed_entries().len()
                && event.modifiers.is_empty()
            {
                let managed_index = index - ordinary;
                match event.code {
                    KeyCode::Enter | KeyCode::Char('0') => {
                        if self.section != Section::Managed {
                            self.section = Section::Managed;
                            self.focus = Focus::Field(managed_index);
                            return SettingsAction::Stay;
                        }
                        return self
                            .managed
                            .activate(managed_index, &self.query, event.code != KeyCode::Enter)
                            .map_or(SettingsAction::Stay, SettingsAction::Managed);
                    }
                    KeyCode::Char('i') => {
                        self.managed.toggle_details();
                        return SettingsAction::Stay;
                    }
                    _ => {}
                }
            }
        }
        match event.code {
            KeyCode::Left => self.cycle_section(-1),
            KeyCode::Right => self.cycle_section(1),
            KeyCode::Up => self.move_focus(-1),
            KeyCode::Down => self.move_focus(1),
            KeyCode::Enter => return self.activate_field(),
            KeyCode::Char('c')
                if event.modifiers.is_empty() && self.focused_id() == Some(FieldId::Accent) =>
            {
                self.accent_draft = Some(String::new());
                self.saved = false;
                self.save_error = None;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::Style) => {
                self.edits.background = Some(BackgroundChoice::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::Accent) => {
                self.edits.accent = Some(ACCENT_PRESETS[0].to_string());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::SystemDarkTheme) => {
                self.edits.system_dark_theme = Some(SystemDarkTheme::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::DateFormat) => {
                self.edits.date_format = Some(DATE_FORMATS[0].into());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::TimeFormat) => {
                self.edits.time_format = Some(TimeFormat::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::VerifyCopies) => {
                self.edits.transfer.verify = Some(false);
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::GlobalTransferLimit) => {
                self.edits.transfer.speed_limit = Some(None);
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::ArchivePasswords) => {
                self.edits.archive_passwords = Some(ArchivePasswordRetention::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::PerformanceWriteMode) => {
                self.edits.performance_write_mode = Some(WriteMode::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::PerformanceNtfsMftScan) => {
                self.edits.performance_ntfs_mft_scan = Some(false);
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::VcsQuickActions) => {
                self.edits.vcs_quick_actions = Some(true);
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::ElevatedRetry) => {
                self.edits.offer_elevated_retry = Some(true);
                return SettingsAction::Save;
            }
            KeyCode::Char('0') if self.focused_id() == Some(FieldId::IndexDefault) => {
                self.edits.index_default = Some(FindIndexSetting::default());
                return SettingsAction::Save;
            }
            KeyCode::Char('x') if matches!(self.focused_id(), Some(FieldId::Exclusion(_))) => {
                if let Some(FieldId::Exclusion(index)) = self.focused_id() {
                    if self.suggestions_on() {
                        let Some(snapshot) = self.loaded.as_ref() else {
                            return SettingsAction::Stay;
                        };
                        let mut patterns = snapshot.navigation.suggestion_exclusions.clone();
                        patterns.remove(index);
                        self.edits.suggestion_exclusions = Some(patterns);
                        return SettingsAction::Save;
                    }
                }
            }
            KeyCode::Backspace => self.backspace(),
            KeyCode::Char(ch)
                if event.modifiers == KeyModifiers::SHIFT
                    && self.focused_id() == Some(FieldId::Terminal) =>
            {
                self.edit_program(|draft| draft.push(ch));
            }
            KeyCode::Char(ch) if event.modifiers.is_empty() => self.type_char(ch),
            _ => {}
        }
        SettingsAction::Stay
    }

    fn cycle_section(&mut self, delta: isize) {
        let index = SECTIONS
            .iter()
            .position(|section| *section == self.section)
            .unwrap_or(0);
        let len = SECTIONS.len() as isize;
        let next = (index as isize + delta).rem_euclid(len) as usize;
        self.section = SECTIONS[next];
        self.clamp_focus();
    }

    fn move_focus(&mut self, delta: isize) {
        let count = self.field_count() as isize;
        let current = match self.focus {
            Focus::Search => -1,
            Focus::Field(index) => index as isize,
        };
        let next = (current + delta).clamp(-1, count - 1);
        self.focus = if next < 0 {
            Focus::Search
        } else {
            Focus::Field(next as usize)
        };
    }

    fn clamp_focus(&mut self) {
        let count = self.field_count();
        if let Focus::Field(index) = self.focus {
            if count == 0 {
                self.focus = Focus::Search;
            } else if index >= count {
                self.focus = Focus::Field(count - 1);
            }
        }
    }

    fn managed_entries(&self) -> Vec<managed_settings::Entry<'_>> {
        if self.section == Section::Managed || !self.query.trim().is_empty() {
            self.managed.entries(&self.query)
        } else {
            Vec::new()
        }
    }

    fn field_count(&self) -> usize {
        self.filtered_fields().len() + self.managed_entries().len()
    }

    pub(crate) fn install_managed(
        &mut self,
        result: Result<quickthorn_api::ManagedSettingsSnapshot, String>,
    ) {
        self.managed.install(result);
        self.clamp_focus();
    }

    pub(crate) fn open_storage(&mut self) -> Option<managed_settings::Action> {
        self.section = Section::Managed;
        self.query.clear();
        self.focus = Focus::Field(0);
        self.managed.activate(0, "", false)
    }

    pub(crate) fn open_managed_tools(&mut self) {
        self.section = Section::Managed;
        self.query.clear();
        self.focus = self
            .managed
            .first_tool()
            .map_or(Focus::Search, Focus::Field);
    }

    pub(crate) fn managed_mut(&mut self) -> &mut ManagedSettings {
        &mut self.managed
    }

    pub(crate) fn managed_saved(&mut self, edit: &quickthorn_api::ManagedConfigEdit) {
        self.managed.saved(edit);
        if matches!(
            edit,
            quickthorn_api::ManagedConfigEdit::AddLocation { .. }
                | quickthorn_api::ManagedConfigEdit::RemoveRoot { .. }
        ) {
            self.query.clear();
            self.focus = Focus::Search;
        }
    }

    fn filtered_fields(&self) -> Vec<Field> {
        let Some(snapshot) = &self.loaded else {
            return Vec::new();
        };
        self.fields(snapshot)
            .into_iter()
            .filter(|field| matches_query(field, &self.query))
            .collect()
    }

    fn fields(&self, snapshot: &SettingsSnapshot) -> Vec<Field> {
        match self.section {
            Section::Appearance => appearance_fields(snapshot, &self.edits),
            Section::Keymap => keymap_fields(
                snapshot,
                self.edits.preset,
                self.capture,
                self.captured.as_deref(),
                &self.command_target,
                self.edits.quick_search,
            ),
            Section::Tools => tools_fields(
                snapshot,
                self.edits.editor.as_deref(),
                self.edits.open_created_file_in_editor,
                self.edits.terminal.as_deref(),
                self.edits
                    .vcs_quick_actions
                    .unwrap_or(self.vcs_quick_actions),
            ),
            Section::General => {
                let mut fields = general_fields(snapshot);
                let value = match self
                    .edits
                    .index_default
                    .unwrap_or(snapshot.find.use_system_index)
                {
                    FindIndexSetting::Off => "Search folders",
                    FindIndexSetting::Auto => "Use index when possible",
                };
                let availability = self
                    .index_availability
                    .as_deref()
                    .unwrap_or("Index availability could not be checked");
                fields.push(Field {
                    id: FieldId::IndexDefault,
                    label: "Fast name search with the system index",
                    value: format!("[{value}] · {availability}"),
                    note: "Name searches on this computer's drives use the system index when it covers them, and results may miss files changed since the index last updated.",
                });
                fields
            }
            Section::Performance => {
                let write_mode = self
                    .edits
                    .performance_write_mode
                    .unwrap_or(snapshot.performance.write_mode);
                let write_mode_label = match write_mode {
                    WriteMode::Safe => "Safe (default)",
                    WriteMode::Fast => "Fast (direct new files)",
                };
                let ntfs_mft = self
                    .edits
                    .performance_ntfs_mft_scan
                    .unwrap_or(snapshot.performance.ntfs_mft_scan);
                vec![
                    Field {
                        id: FieldId::PerformanceWriteMode,
                        label: "Write mode for new files",
                        value: format!("[{write_mode_label}]"),
                        note: PERFORMANCE_WRITE_MODE_NOTE,
                    },
                    Field {
                        id: FieldId::PerformanceNtfsMftScan,
                        label: "Fast Windows NTFS volume scan (administrator)",
                        value: if ntfs_mft {
                            "[On]".to_owned()
                        } else {
                            "[Off]".to_owned()
                        },
                        note: PERFORMANCE_NTFS_MFT_NOTE,
                    },
                ]
            }
            Section::Archives => {
                let setting = self
                    .edits
                    .archive_passwords
                    .unwrap_or(snapshot.archive.remember_passwords);
                let value = match setting {
                    ArchivePasswordRetention::WhileOpen => "While the archive is open",
                    ArchivePasswordRetention::UntilExit => "Until Quickthorn closes",
                };
                vec![Field {
                    id: FieldId::ArchivePasswords,
                    label: "Remember archive passwords",
                    value: format!("[{value}]"),
                    note: ARCHIVE_PASSWORD_RETENTION_NOTE,
                }]
            }
            Section::Managed => Vec::new(),
        }
    }

    fn focused_id(&self) -> Option<FieldId> {
        let Focus::Field(index) = self.focus else {
            return None;
        };
        self.filtered_fields().get(index).map(|field| field.id)
    }

    fn take_capture(&mut self, event: KeyEvent) -> SettingsAction {
        if event.code == KeyCode::Esc {
            self.capture = Capture::Idle;
            self.captured = None;
            return SettingsAction::Stay;
        }
        if let Some(chord) = crate::chord::chord_from_key(event) {
            self.captured = Some(chord.to_string());
            self.capture = Capture::Held;
        }
        SettingsAction::Stay
    }

    fn activate_field(&mut self) -> SettingsAction {
        match self.focused_id() {
            Some(FieldId::Theme) => self.cycle_theme(),
            Some(FieldId::Style) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self.edits.background.unwrap_or(snapshot.ui.background);
                self.edits.background = Some(match current {
                    BackgroundChoice::Standard => BackgroundChoice::Modern,
                    BackgroundChoice::Modern => BackgroundChoice::Standard,
                });
                return SettingsAction::Save;
            }
            Some(FieldId::Accent) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self.edits.accent.as_ref().unwrap_or(&snapshot.ui.accent);
                // A custom color goes back to the first name, Brass.
                let next = ACCENT_PRESETS
                    .iter()
                    .position(|name| name == current)
                    .map_or(0, |index| (index + 1) % ACCENT_PRESETS.len());
                self.edits.accent = Some(ACCENT_PRESETS[next].to_string());
                return SettingsAction::Save;
            }
            Some(FieldId::SystemDarkTheme) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self
                    .edits
                    .system_dark_theme
                    .unwrap_or(snapshot.ui.system_dark_theme);
                self.edits.system_dark_theme = Some(match current {
                    SystemDarkTheme::Dark => SystemDarkTheme::NightQuickthorn,
                    SystemDarkTheme::NightQuickthorn => SystemDarkTheme::Dark,
                });
                return SettingsAction::Save;
            }
            Some(FieldId::DateFormat) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let ui = &snapshot.ui;
                let current = self.edits.date_format.as_ref().unwrap_or(&ui.date_format);
                // A custom pattern goes back to the first choice.
                let next = DATE_FORMATS
                    .iter()
                    .position(|format| format == current)
                    .map_or(0, |index| (index + 1) % DATE_FORMATS.len());
                self.edits.date_format = Some(DATE_FORMATS[next].into());
                return SettingsAction::Save;
            }
            Some(FieldId::TimeFormat) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self.edits.time_format.unwrap_or(snapshot.ui.time_format);
                self.edits.time_format = Some(match current {
                    TimeFormat::Hours24 => TimeFormat::Hours12,
                    TimeFormat::Hours12 => TimeFormat::Hours24,
                });
                return SettingsAction::Save;
            }
            Some(FieldId::FileColors) => return SettingsAction::OpenFileColors,
            Some(FieldId::Preset) => self.cycle_preset(),
            Some(FieldId::QuickSearch) => self.cycle_quick_search(),
            Some(FieldId::ElevatedRetry) => {
                self.edits.offer_elevated_retry =
                    self.loaded.as_ref().map(|s| !s.safety.offer_elevated_retry);
                return SettingsAction::Save;
            }
            Some(FieldId::VerifyCopies) => {
                let verify = self
                    .loaded
                    .as_ref()
                    .and_then(|snapshot| snapshot.transfer.as_ref())
                    .is_some_and(|transfer| transfer.verify);
                self.edits.transfer.verify = Some(!verify);
                return SettingsAction::Save;
            }
            Some(FieldId::GlobalTransferLimit) => {
                self.transfer_limit_draft = Some(String::new());
                self.save_error = None;
            }
            Some(FieldId::ArchivePasswords) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self
                    .edits
                    .archive_passwords
                    .unwrap_or(snapshot.archive.remember_passwords);
                self.edits.archive_passwords = Some(match current {
                    ArchivePasswordRetention::WhileOpen => ArchivePasswordRetention::UntilExit,
                    ArchivePasswordRetention::UntilExit => ArchivePasswordRetention::WhileOpen,
                });
                return SettingsAction::Save;
            }
            Some(FieldId::PerformanceWriteMode) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self
                    .edits
                    .performance_write_mode
                    .unwrap_or(snapshot.performance.write_mode);
                self.edits.performance_write_mode = Some(match current {
                    WriteMode::Safe => WriteMode::Fast,
                    WriteMode::Fast => WriteMode::Safe,
                });
                return SettingsAction::Save;
            }
            Some(FieldId::PerformanceNtfsMftScan) => {
                let Some(snapshot) = &self.loaded else {
                    return SettingsAction::Stay;
                };
                let current = self
                    .edits
                    .performance_ntfs_mft_scan
                    .unwrap_or(snapshot.performance.ntfs_mft_scan);
                self.edits.performance_ntfs_mft_scan = Some(!current);
                return SettingsAction::Save;
            }
            Some(FieldId::VcsQuickActions) => {
                let current = self
                    .edits
                    .vcs_quick_actions
                    .unwrap_or(self.vcs_quick_actions);
                self.edits.vcs_quick_actions = Some(!current);
                return SettingsAction::Save;
            }
            Some(FieldId::IndexDefault) => {
                if let Some(snapshot) = &self.loaded {
                    let current = self
                        .edits
                        .index_default
                        .unwrap_or(snapshot.find.use_system_index);
                    self.edits.index_default = Some(match current {
                        FindIndexSetting::Off => FindIndexSetting::Auto,
                        FindIndexSetting::Auto => FindIndexSetting::Off,
                    });
                    return SettingsAction::Save;
                }
            }
            Some(FieldId::OpenCreatedFileInEditor) => {
                let current = self
                    .edits
                    .open_created_file_in_editor
                    .or_else(|| {
                        self.loaded
                            .as_ref()
                            .map(|snapshot| snapshot.tools.open_created_file_in_editor)
                    })
                    .unwrap_or(false);
                self.edits.open_created_file_in_editor = Some(!current);
                self.saved = false;
                self.save_error = None;
                return SettingsAction::Save;
            }
            Some(FieldId::Capture) => {
                self.capture = Capture::Armed;
                self.saved = false;
            }
            Some(FieldId::Suggestions) => {
                if let Some(snapshot) = &self.loaded {
                    if snapshot.navigation.record_recent_folders {
                        self.edits.folder_suggestions =
                            Some(!snapshot.navigation.folder_suggestions);
                        return SettingsAction::Save;
                    }
                }
            }
            Some(FieldId::SuggestNetwork) if self.suggestions_on() => {
                self.edits.suggest_network_folders = self
                    .loaded
                    .as_ref()
                    .map(|snapshot| !snapshot.navigation.suggest_network_folders);
                return SettingsAction::Save;
            }
            Some(FieldId::SuggestRemovable) if self.suggestions_on() => {
                self.edits.suggest_removable_folders = self
                    .loaded
                    .as_ref()
                    .map(|snapshot| !snapshot.navigation.suggest_removable_folders);
                return SettingsAction::Save;
            }
            Some(FieldId::Exclusions) if self.suggestions_on() => {
                self.exclusion_draft = Some(String::new());
                self.save_error = None;
            }
            Some(FieldId::ClearSuggestions) if self.suggestions_on() => {
                return SettingsAction::AskClearSuggestions
            }
            _ => {}
        }
        SettingsAction::Stay
    }

    fn suggestions_on(&self) -> bool {
        self.loaded.as_ref().is_some_and(|snapshot| {
            snapshot.navigation.record_recent_folders && snapshot.navigation.folder_suggestions
        })
    }

    pub(crate) fn ask_clear_suggestions(&mut self, count: u64) {
        self.clear_count = Some(count);
        self.suggestion_status = None;
        self.save_error = None;
    }

    pub(crate) fn suggestion_status(&mut self, message: Option<String>) {
        self.suggestion_status = message;
        self.clear_count = None;
    }

    pub(crate) fn suggestions_diagnostic(&mut self, diagnostic: Option<String>) {
        self.suggestions_diagnostic = diagnostic;
    }

    fn cycle_theme(&mut self) {
        let current = self
            .edits
            .theme
            .or_else(|| self.loaded.as_ref().map(|snapshot| snapshot.ui.theme));
        let Some(current) = current else {
            return;
        };
        self.edits.theme = Some(match current {
            ThemeChoice::System => ThemeChoice::Dark,
            ThemeChoice::Dark => ThemeChoice::Light,
            ThemeChoice::Light => ThemeChoice::NightQuickthorn,
            ThemeChoice::NightQuickthorn => ThemeChoice::System,
        });
        self.saved = false;
        self.save_error = None;
    }

    fn cycle_preset(&mut self) {
        let current = self
            .edits
            .preset
            .or_else(|| self.loaded.as_ref().map(|snapshot| snapshot.keymap.preset));
        let Some(current) = current else {
            return;
        };
        self.edits.preset = Some(match current {
            KeymapPreset::QuickthornDefault => KeymapPreset::VanillaTc,
            KeymapPreset::VanillaTc => KeymapPreset::QuickthornDefault,
        });
        self.saved = false;
        self.save_error = None;
    }

    fn cycle_quick_search(&mut self) {
        use quickthorn_api::QuickSearchMode;
        let current = self
            .edits
            .quick_search
            .or_else(|| {
                self.loaded
                    .as_ref()
                    .map(|settings| settings.keymap.quick_search)
            })
            .unwrap_or_default();
        self.edits.quick_search = Some(match current {
            QuickSearchMode::Typing => QuickSearchMode::CtrlAlt,
            QuickSearchMode::CtrlAlt => QuickSearchMode::Off,
            QuickSearchMode::Off => QuickSearchMode::CommandLine,
            QuickSearchMode::CommandLine => QuickSearchMode::Typing,
        });
        self.saved = false;
        self.save_error = None;
    }

    fn backspace(&mut self) {
        if self.focus == Focus::Search {
            self.query.pop();
            return;
        }
        if self.focused_id() == Some(FieldId::Command) {
            self.command_target.pop();
            return;
        }
        self.edit_program(|draft| {
            draft.pop();
        });
    }

    fn type_char(&mut self, ch: char) {
        if self.focus == Focus::Search {
            self.query.push(ch);
            return;
        }
        if self.focused_id() == Some(FieldId::Command) {
            self.command_target.push(ch);
            return;
        }
        self.edit_program(|draft| draft.push(ch));
    }

    fn edit_program(&mut self, change: impl FnOnce(&mut String)) {
        let Some(snapshot) = &self.loaded else {
            return;
        };
        let draft = match self.focused_id() {
            Some(FieldId::Editor) => self
                .edits
                .editor
                .get_or_insert_with(|| snapshot.tools.editor.clone()),
            Some(FieldId::Terminal) => self
                .edits
                .terminal
                .get_or_insert_with(|| snapshot.tools.terminal.clone().unwrap_or_default()),
            _ => return,
        };
        change(draft);
        self.saved = false;
    }
}

struct Field {
    id: FieldId,
    label: &'static str,
    value: String,
    note: &'static str,
}

fn matches_query(field: &Field, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let haystack = format!("{} {} {}", field.label, field.value, field.note).to_lowercase();
    let query = query.to_lowercase();
    haystack.contains(&query)
        || (field.id == FieldId::ElevatedRetry
            && [
                "safety.offer_elevated_retry",
                "admin",
                "elevate",
                "sudo",
                "uac",
            ]
            .iter()
            .any(|term| term.contains(&query)))
        || (is_transfer_field(field.id)
            && [
                "copy and move",
                "check",
                "bandwidth",
                "throttle",
                match field.id {
                    FieldId::VerifyCopies => "transfer.verify",
                    _ => "transfer.speed_limit",
                },
            ]
            .iter()
            .any(|term| term.contains(&query)))
        || (field.id == FieldId::Theme
            && [
                "ui.theme",
                "daylight",
                "dark",
                "night quickthorn",
                "porcelain",
                "carbon",
                "harbor",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::Style
            && [
                "ui.background",
                "background",
                "style",
                "standard",
                "modern",
                "porcelain",
                "carbon",
                "harbor",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::Accent
            && ["ui.accent", "color", "colour", "custom", "theme color"]
                .iter()
                .chain(ACCENT_PRESETS.iter())
                .any(|word| word.contains(&query)))
        || (field.id == FieldId::SystemDarkTheme
            && [
                "ui.system_dark_theme",
                "device",
                "dark mode",
                "night",
                "carbon",
                "harbor",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::DateFormat
            && ["ui.date_format", "day", "month", "year", "iso"]
                .iter()
                .any(|word| word.contains(&query)))
        || (field.id == FieldId::TimeFormat
            && ["ui.time_format", "clock", "24-hour", "12-hour", "am/pm"]
                .iter()
                .any(|word| word.contains(&query)))
        || (field.id == FieldId::FileColors
            && [
                "file colors",
                "file-colors",
                "highlight",
                "colour rules",
                "color rules",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::ArchivePasswords
            && ["archive.remember_passwords", "zip", "7z"]
                .iter()
                .any(|word| word.contains(&query)))
        || (field.id == FieldId::PerformanceWriteMode
            && [
                "performance.write_mode",
                "fast",
                "safe",
                "speed",
                "turbo",
                "staging",
                "direct",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::PerformanceNtfsMftScan
            && ["performance.ntfs_mft_scan", "ntfs", "mft", "usn", "speed"]
                .iter()
                .any(|word| word.contains(&query)))
        || (field.id == FieldId::VcsQuickActions
            && [
                "vcs.quick_actions",
                "vcs",
                "git",
                "svn",
                "tortoise",
                "tortoisegit",
                "tortoisesvn",
                "commit",
                "pull",
                "push",
                "update",
                "log",
                "history",
                "diff",
                "quick vcs",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (field.id == FieldId::IndexDefault
            && [
                "everything",
                "spotlight",
                "locate",
                "index",
                "find.use_system_index",
            ]
            .iter()
            .any(|word| word.contains(&query)))
        || (is_suggestion_field(field.id)
            && ["suggestions", "frequent", "history", "exclude"]
                .iter()
                .any(|word| word.contains(&query)))
}

fn is_look_field(id: FieldId) -> bool {
    matches!(
        id,
        FieldId::Style | FieldId::Accent | FieldId::SystemDarkTheme
    )
}

fn is_transfer_field(id: FieldId) -> bool {
    matches!(id, FieldId::VerifyCopies | FieldId::GlobalTransferLimit)
}

fn is_suggestion_field(id: FieldId) -> bool {
    matches!(
        id,
        FieldId::Suggestions
            | FieldId::SuggestNetwork
            | FieldId::SuggestRemovable
            | FieldId::Exclusions
            | FieldId::Exclusion(_)
            | FieldId::ClearSuggestions
    )
}

/// Fields whose note sits on its own lines, followed by the field's keys.
fn keys_hint(id: FieldId) -> Option<&'static str> {
    match id {
        FieldId::Accent => Some("Enter Next color · c Type a code · 0 Reset to default"),
        FieldId::Style
        | FieldId::SystemDarkTheme
        | FieldId::IndexDefault
        | FieldId::ArchivePasswords
        | FieldId::PerformanceWriteMode
        | FieldId::PerformanceNtfsMftScan
        | FieldId::VcsQuickActions
        | FieldId::VerifyCopies
        | FieldId::GlobalTransferLimit => Some("0 Reset to default"),
        _ => None,
    }
}

fn accent_label(accent: &str, background: BackgroundChoice) -> String {
    match accent {
        "brass" if background == BackgroundChoice::Modern => "Theme color".into(),
        "brass" => "Brass".into(),
        "teal" => "Teal".into(),
        "green" => "Green".into(),
        "violet" => "Violet".into(),
        "pink" => "Pink".into(),
        "graphite" => "Graphite".into(),
        custom => format!("Custom {custom}"),
    }
}

/// The choices Enter steps through. Settings files and the command line take any
/// order and separator.
const DATE_FORMATS: [&str; 5] = [
    "standard",
    "DD.MM.YYYY",
    "DD/MM/YYYY",
    "MM/DD/YYYY",
    "YYYY-MM-DD",
];

fn date_format_label(format: &str) -> String {
    let example = crate::presentation::date_in(format, 2026, 9, 6);
    match format {
        "standard" => format!("Standard ({example})"),
        pattern => format!("{pattern} ({example})"),
    }
}

fn appearance_fields(snapshot: &SettingsSnapshot, edits: &Edits) -> Vec<Field> {
    let ui = &snapshot.ui;
    let theme = edits.theme.unwrap_or(ui.theme);
    let background = edits.background.unwrap_or(ui.background);
    let system_dark = match edits.system_dark_theme.unwrap_or(ui.system_dark_theme) {
        SystemDarkTheme::Dark => ThemeChoice::Dark,
        SystemDarkTheme::NightQuickthorn => ThemeChoice::NightQuickthorn,
    };
    vec![
        Field {
            id: FieldId::Theme,
            label: "Theme",
            value: format!("{} [{}]", theme_label(theme, background), theme_id(theme)),
            note: "",
        },
        Field {
            id: FieldId::Style,
            label: "Style",
            value: match background {
                BackgroundChoice::Standard => "Standard",
                BackgroundChoice::Modern => "Modern",
            }
            .into(),
            note: "Standard or Modern: Porcelain, Carbon and Harbor.",
        },
        Field {
            id: FieldId::Accent,
            label: "Accent color",
            value: accent_label(edits.accent.as_ref().unwrap_or(&ui.accent), background),
            note: "Marks the active pane and the current file.",
        },
        Field {
            id: FieldId::SystemDarkTheme,
            label: "System dark theme",
            value: theme_label(system_dark, background).into(),
            note: "Used by the desktop app when Theme is System and the device is dark.",
        },
        Field {
            id: FieldId::DateFormat,
            label: "Date format",
            value: date_format_label(edits.date_format.as_ref().unwrap_or(&ui.date_format)),
            note: "Used for every date in lists and dialogs.",
        },
        Field {
            id: FieldId::TimeFormat,
            label: "Time format",
            value: match edits.time_format.unwrap_or(ui.time_format) {
                TimeFormat::Hours24 => "24-hour (14:05)",
                TimeFormat::Hours12 => "12-hour (02:05 PM)",
            }
            .into(),
            note: "Used for every time in lists and dialogs.",
        },
        Field {
            id: FieldId::Display,
            label: "Density",
            value: density_id(ui.density).to_string(),
            note: "desktop-only",
        },
        Field {
            id: FieldId::Display,
            label: "Icon size",
            value: icon_id(ui.icon_size).to_string(),
            note: "desktop-only",
        },
        Field {
            id: FieldId::Display,
            label: "Pane split",
            value: ui.pane_split_percent.to_string(),
            note: "desktop-only",
        },
        Field {
            id: FieldId::Display,
            label: "Function bar",
            value: if ui.fn_bar_hidden {
                "hidden".to_string()
            } else {
                "shown".to_string()
            },
            note: "desktop-only",
        },
        Field {
            id: FieldId::FileColors,
            label: "File colours",
            value: "Enter to edit rules".into(),
            note: "Colour file names and extensions using rules in the order you set.",
        },
    ]
}

fn keymap_fields(
    snapshot: &SettingsSnapshot,
    preset: Option<KeymapPreset>,
    capture: Capture,
    captured: Option<&str>,
    command_target: &str,
    quick_search: Option<quickthorn_api::QuickSearchMode>,
) -> Vec<Field> {
    let preset = preset.unwrap_or(snapshot.keymap.preset);
    let capture_value = match capture {
        Capture::Armed => "press a key".to_string(),
        Capture::Held => captured.unwrap_or("").to_string(),
        Capture::Idle => captured.unwrap_or("idle").to_string(),
    };
    vec![
        Field {
            id: FieldId::Preset,
            label: "Preset",
            value: preset_value(preset),
            note: "",
        },
        Field {
            id: FieldId::Capture,
            label: "Capture binding",
            value: capture_value,
            note: "",
        },
        Field {
            id: FieldId::Command,
            label: "Command",
            value: if command_target.is_empty() {
                "(none)".to_string()
            } else {
                command_target.to_string()
            },
            note: "",
        },
        Field {
            id: FieldId::QuickSearch,
            label: "Find filenames by typing",
            value: match quick_search.unwrap_or(snapshot.keymap.quick_search) {
                quickthorn_api::QuickSearchMode::Typing => "Plain typing",
                quickthorn_api::QuickSearchMode::CtrlAlt => "Ctrl+Alt typing",
                quickthorn_api::QuickSearchMode::Off => "Off",
                quickthorn_api::QuickSearchMode::CommandLine => "Types into the command line",
            }
            .into(),
            note: "Moves cursor; keeps marks and filter",
        },
    ]
}

fn tools_fields(
    snapshot: &SettingsSnapshot,
    editor: Option<&str>,
    open_created_file_in_editor: Option<bool>,
    terminal: Option<&str>,
    vcs_quick_actions: bool,
) -> Vec<Field> {
    let editor = match editor {
        Some(value) => value.to_string(),
        None if snapshot.tools.editor.is_empty() => "(automatic)".to_string(),
        None => snapshot.tools.editor.clone(),
    };
    let open_created =
        open_created_file_in_editor.unwrap_or(snapshot.tools.open_created_file_in_editor);
    vec![
        Field {
            id: FieldId::Editor,
            label: "Editor",
            value: editor,
            note: "",
        },
        Field {
            id: FieldId::OpenCreatedFileInEditor,
            label: "Open created file in editor",
            value: on_off(open_created),
            note: "Shift+F4 default",
        },
        Field {
            id: FieldId::Terminal,
            label: "External terminal",
            value: terminal
                .or(snapshot.tools.terminal.as_deref())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("(automatic)")
                .to_owned(),
            note: "Path or name. Clear for automatic.",
        },
        Field {
            id: FieldId::Display,
            label: "Viewer mode",
            value: format!("[{}]", viewer_id(snapshot.viewer.default_mode)),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "F3 wrap",
            value: on_off(snapshot.viewer.wrap_f3),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Quick View wrap",
            value: on_off(snapshot.viewer.wrap_quick_view),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Maximized F3",
            value: on_off(snapshot.viewer.maximized_f3),
            note: "desktop-only",
        },
        Field {
            id: FieldId::VcsQuickActions,
            label: "Quick VCS actions",
            value: on_off(vcs_quick_actions),
            note: "Show Git and SVN quick actions using TortoiseGit or TortoiseSVN. Applies immediately.",
        },
    ]
}

fn general_fields(snapshot: &SettingsSnapshot) -> Vec<Field> {
    let navigation = &snapshot.navigation;
    let enabled = navigation.record_recent_folders && navigation.folder_suggestions;
    let note = if enabled {
        ""
    } else {
        "(needs suggestions on)"
    };
    let mut fields = vec![
        Field {
            id: FieldId::VerifyCopies,
            label: crate::transfer::VERIFY_LABEL,
            value: on_off(
                snapshot
                    .transfer
                    .as_ref()
                    .is_some_and(|transfer| transfer.verify),
            ),
            note: crate::transfer::VERIFY_HELP,
        },
        Field {
            id: FieldId::GlobalTransferLimit,
            label: crate::transfer::GLOBAL_LIMIT_LABEL,
            value: crate::transfer::limit_text(
                snapshot
                    .transfer
                    .as_ref()
                    .and_then(|transfer| transfer.speed_limit),
            ),
            note: crate::transfer::GLOBAL_LIMIT_HELP,
        },
        Field {
            id: FieldId::Display,
            label: "Show hidden",
            value: on_off(snapshot.panel.show_hidden),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Sort key",
            value: format!("[{}]", sort_key_id(snapshot.panel.sort_key)),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Sort direction",
            value: format!("[{}]", sort_direction_id(snapshot.panel.sort_direction)),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Confirm permanent delete",
            value: on_off(snapshot.safety.confirm_permanent_delete),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Confirm trash",
            value: on_off(snapshot.safety.confirm_trash),
            note: "",
        },
        Field {
            id: FieldId::ElevatedRetry,
            label: "Offer to retry with administrator rights",
            value: on_off(snapshot.safety.offer_elevated_retry),
            note: "When Quickthorn is not allowed to change a file, offer to try again with administrator approval. Quickthorn always shows what will change and the system always asks first. 0 resets to default.",
        },
        Field {
            id: FieldId::Display,
            label: "Record recent searches",
            value: on_off(snapshot.find.record_recent_searches),
            note: "",
        },
        Field {
            id: FieldId::Display,
            label: "Record recent folders",
            value: on_off(snapshot.navigation.record_recent_folders),
            note: "",
        },
        Field {
            id: FieldId::Suggestions,
            label: "Suggest frequently used folders",
            value: on_off(enabled),
            note: if navigation.record_recent_folders {
                ""
            } else {
                "(needs recent folders on)"
            },
        },
        Field {
            id: FieldId::SuggestNetwork,
            label: "  Include network folders",
            value: on_off(enabled && navigation.suggest_network_folders),
            note,
        },
        Field {
            id: FieldId::SuggestRemovable,
            label: "  Include removable drives",
            value: on_off(enabled && navigation.suggest_removable_folders),
            note,
        },
        Field {
            id: FieldId::Exclusions,
            label: "  Excluded folders",
            value: format!("({} of 64)", navigation.suggestion_exclusions.len()),
            note,
        },
    ];
    for (index, pattern) in navigation.suggestion_exclusions.iter().enumerate() {
        fields.push(Field {
            id: FieldId::Exclusion(index),
            label: "    ",
            value: pattern.clone(),
            note: if enabled { "x Remove" } else { note },
        });
    }
    fields.push(Field {
        id: FieldId::ClearSuggestions,
        label: "  Clear suggestions…",
        value: String::new(),
        note,
    });
    fields
}

fn on_off(value: bool) -> String {
    if value {
        "on".to_string()
    } else {
        "off".to_string()
    }
}

fn theme_label(theme: ThemeChoice, background: BackgroundChoice) -> &'static str {
    match (background, theme) {
        (_, ThemeChoice::System) => "System",
        (BackgroundChoice::Standard, ThemeChoice::Dark) => "Dark",
        (BackgroundChoice::Standard, ThemeChoice::Light) => "Daylight",
        (BackgroundChoice::Standard, ThemeChoice::NightQuickthorn) => "Night Quickthorn",
        (BackgroundChoice::Modern, ThemeChoice::Dark) => "Carbon",
        (BackgroundChoice::Modern, ThemeChoice::Light) => "Porcelain",
        (BackgroundChoice::Modern, ThemeChoice::NightQuickthorn) => "Harbor",
    }
}

fn theme_id(theme: ThemeChoice) -> &'static str {
    match theme {
        ThemeChoice::System => "system",
        ThemeChoice::Dark => "dark",
        ThemeChoice::Light => "light",
        ThemeChoice::NightQuickthorn => "night-quickthorn",
    }
}

fn density_id(density: DensityChoice) -> &'static str {
    match density {
        DensityChoice::Compact => "compact",
        DensityChoice::Default => "default",
        DensityChoice::Comfortable => "comfortable",
    }
}

fn icon_id(icon: IconSizeChoice) -> &'static str {
    match icon {
        IconSizeChoice::Small => "small",
        IconSizeChoice::Medium => "medium",
        IconSizeChoice::Large => "large",
    }
}

fn preset_id(preset: KeymapPreset) -> &'static str {
    match preset {
        KeymapPreset::QuickthornDefault => "quickthorn-default",
        KeymapPreset::VanillaTc => "vanilla-tc",
    }
}

fn temp_sibling(path: &str) -> String {
    let path = Path::new(path);
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name).display().to_string()
}

fn preset_value(preset: KeymapPreset) -> String {
    match preset {
        KeymapPreset::QuickthornDefault => "Quickthorn default [quickthorn-default]".to_string(),
        KeymapPreset::VanillaTc => "Total Commander [vanilla-tc]".to_string(),
    }
}

fn viewer_id(mode: ViewerDefaultMode) -> &'static str {
    match mode {
        ViewerDefaultMode::Auto => "auto",
        ViewerDefaultMode::Text => "text",
        ViewerDefaultMode::Hex => "hex",
    }
}

fn sort_key_id(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "name",
        SortKey::Ext => "ext",
        SortKey::Size => "size",
        SortKey::Mtime => "mtime",
    }
}

fn sort_direction_id(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Asc => "asc",
        SortDirection::Desc => "desc",
    }
}

fn field_line(field: &Field, selected: bool) -> String {
    let marker = if selected { '>' } else { ' ' };
    let note = if field.note.is_empty() || keys_hint(field.id).is_some() {
        String::new()
    } else {
        format!("  {}", field.note)
    };
    let gap = if field.id == FieldId::Exclusions {
        " "
    } else {
        "  "
    };
    format!("{marker} {}{gap}{}{note}", field.label, field.value)
}

impl SettingsScreen {
    fn title(&self, width: u16) -> String {
        if self.section == Section::Managed {
            return "Settings [Managed Folders]".into();
        }
        let names = SECTIONS
            .iter()
            .map(|section| {
                let name = section.label();
                if *section == self.section {
                    format!("[{name}]")
                } else {
                    name.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let full = format!("Settings {names}");
        if presentation::width(&full) <= usize::from(width) {
            full
        } else {
            format!("Settings [{}]", self.section.label())
        }
    }

    /// Why the stored choice changes nothing on this terminal, if it does not.
    /// A default choice needs no such note until its row is `focused`.
    fn no_effect_note(&self, id: FieldId, focused: bool) -> Option<&'static str> {
        let ui = &self.loaded.as_ref()?.ui;
        let (truecolor, monochrome) = self.capabilities;
        let (is_default, needs_truecolor) = match id {
            FieldId::Style => {
                let modern =
                    self.edits.background.unwrap_or(ui.background) == BackgroundChoice::Modern;
                (!modern, modern)
            }
            FieldId::Accent => {
                let accent = self.edits.accent.as_ref().unwrap_or(&ui.accent);
                (accent == ACCENT_PRESETS[0], accent.starts_with('#'))
            }
            _ => return None,
        };
        if is_default && !focused {
            return None;
        }
        if self.edits.theme.unwrap_or(ui.theme) == ThemeChoice::System {
            Some(SYSTEM_THEME_NOTE)
        } else if monochrome {
            Some(NO_COLOR_NOTE)
        } else {
            (needs_truecolor && !truecolor).then_some(NO_TRUECOLOR_NOTE)
        }
    }

    /// Body rows, and how many leading rows are notices (outcomes, prompts,
    /// errors). Notices stay pinned while the fields below them scroll.
    fn body(&self, width: u16) -> (Vec<Row>, usize) {
        let mut rows = Vec::new();
        if let Some(message) = &self.suggestion_status {
            rows.push(Row {
                text: message.clone(),
                role: Role::Normal,
            });
        }
        if let Some(count) = self.clear_count {
            rows.push(Row {
                text: format!("Clear {count} learned folders? y clears · n cancels"),
                role: Role::Warning,
            });
        }
        if let Some(draft) = &self.transfer_limit_draft {
            rows.push(Row {
                text: format!("New speed limit: {draft}_  Enter Save · Esc Cancel"),
                role: Role::Warning,
            });
        }
        if let Some(draft) = &self.accent_draft {
            rows.push(Row {
                text: format!("Color code: {draft}_  Enter Save · Esc Cancel"),
                role: Role::Warning,
            });
        }
        if let Some(draft) = &self.exclusion_draft {
            rows.push(Row {
                text: format!("Excluded folder pattern: {draft}_  Enter Add · Esc Cancel"),
                role: Role::Warning,
            });
        }
        if let Some(error) = &self.save_error {
            rows.push(Row {
                text: error.clone(),
                role: Role::Error,
            });
        }
        if self.io_failed {
            rows.push(Row {
                text: temp_sibling(&self.settings_path),
                role: Role::Error,
            });
        }
        if self.saved {
            rows.push(Row {
                text: "Saved".to_string(),
                role: Role::Normal,
            });
        }
        if let Some(error) = &self.load_error {
            rows.push(Row {
                text: error.clone(),
                role: Role::Error,
            });
            rows.push(Row {
                text: self.settings_path.clone(),
                role: Role::Error,
            });
        }
        if self.section == Section::Keymap {
            if let Some(note) = &self.keymap_note {
                for line in note.lines() {
                    rows.push(Row {
                        text: line.to_string(),
                        role: Role::Error,
                    });
                }
            }
        }
        if self.section == Section::Managed {
            let (notice, error) = self.managed.messages();
            for (text, role) in [(notice, Role::Normal), (error, Role::Error)] {
                if let Some(text) = text {
                    rows.extend(
                        presentation::wrap(text, usize::from(width))
                            .into_iter()
                            .map(|text| Row { text, role }),
                    );
                }
            }
            if self.managed.editing() {
                let notices = rows.len();
                rows.extend(
                    self.managed
                        .editor_lines()
                        .iter()
                        .flat_map(|text| presentation::wrap(text, usize::from(width)))
                        .map(|text| Row {
                            text,
                            role: Role::Normal,
                        }),
                );
                return (rows, notices);
            }
            if self.query.is_empty() {
                rows.push(Row {
                    text: "Review what is in managed locations and choose folders to set aside."
                        .into(),
                    role: Role::Muted,
                });
            }
        }
        if self.section == Section::General {
            if let Some(diagnostic) = &self.suggestions_diagnostic {
                rows.push(Row {
                    text: diagnostic.clone(),
                    role: Role::Warning,
                });
            }
        }
        let notices = rows.len();
        let fields = self.filtered_fields();
        let managed_entries = self.managed_entries();
        if fields.is_empty() && managed_entries.is_empty() && !self.query.is_empty() {
            rows.push(Row {
                text: "No matching settings".to_string(),
                role: Role::Normal,
            });
        }
        let mut transfer_heading = false;
        for (index, field) in fields.iter().enumerate() {
            let transfer_field = is_transfer_field(field.id);
            if transfer_field && !transfer_heading {
                rows.push(Row {
                    text: "Copy and move".into(),
                    role: Role::Normal,
                });
                transfer_heading = true;
            }
            let selected = self.focus == Focus::Field(index);
            rows.push(Row {
                text: field_line(field, selected),
                role: if selected {
                    Role::Selected
                } else if field.note.starts_with("(needs") {
                    Role::Muted
                } else {
                    Role::Normal
                },
            });
            if let Some(hint) = keys_hint(field.id) {
                // The three look fields explain themselves only while
                // focused, so the sample below stays on a short screen. Why
                // a choice has no effect always shows.
                let explain = selected || !is_look_field(field.id);
                let why = self.no_effect_note(field.id, selected);
                rows.extend(
                    explain
                        .then_some(field.note)
                        .into_iter()
                        .chain(why)
                        .flat_map(|note| presentation::wrap(note, usize::from(width)))
                        .map(|text| Row {
                            text,
                            role: Role::Muted,
                        }),
                );
                if explain {
                    rows.push(Row {
                        text: hint.into(),
                        role: Role::Muted,
                    });
                }
            }
        }
        if let Some(snapshot) = self.managed.snapshot() {
            for (index, entry) in managed_entries.iter().enumerate() {
                let selected = self.focus == Focus::Field(fields.len() + index);
                let name = entry.label(snapshot);
                let group = if self.section == Section::Managed {
                    ""
                } else {
                    "Managed Folders · "
                };
                rows.push(Row {
                    text: format!("{} {group}{name}", if selected { ">" } else { " " }),
                    role: if selected {
                        Role::Selected
                    } else {
                        Role::Normal
                    },
                });
                if selected {
                    rows.extend(
                        entry
                            .notes(self.managed.show_details())
                            .iter()
                            .flat_map(|text| presentation::wrap(text, usize::from(width)))
                            .map(|text| Row {
                                text,
                                role: Role::Muted,
                            }),
                    );
                }
            }
        }
        if self.section == Section::Appearance {
            rows.push(Row {
                text: SAMPLE_CURSOR.to_string(),
                role: Role::SampleCursor,
            });
            rows.push(Row {
                text: SAMPLE_SELECTED.to_string(),
                role: Role::SampleSelected,
            });
            rows.push(Row {
                text: SAMPLE_PLAIN.to_string(),
                role: Role::SamplePlain,
            });
        }
        (rows, notices)
    }

    pub(crate) fn open_from_help(&mut self, command_id: Option<String>) {
        self.section = Section::Keymap;
        self.command_target = command_id.unwrap_or_default();
        self.focus = Focus::Search;
        self.capture = Capture::Idle;
        self.captured = None;
        self.saved = false;
        self.save_error = None;
    }

    pub(crate) fn accept_rebind(&mut self) {
        self.capture = Capture::Idle;
        self.captured = None;
        self.save_error = None;
        self.io_failed = false;
        self.saved = true;
    }

    pub(crate) fn rebind_request(&self) -> Option<RebindRequest> {
        if self.capture != Capture::Held {
            return None;
        }
        let chord = self.captured.clone().filter(|chord| !chord.is_empty())?;
        let id = self.command_target.trim().to_string();
        if id.is_empty() {
            return Some(RebindRequest::Missing { id });
        }
        Some(RebindRequest::Rebind { chord, command: id })
    }

    pub(crate) fn rejection(&self) -> Option<String> {
        let editor = self.edits.editor.as_deref()?;
        if editor
            .chars()
            .any(|ch| matches!(ch, ';' | '|' | '&' | '<' | '>' | '`' | '$' | '\n' | '\r'))
        {
            Some("Editor must be one program path or name, not a shell command".to_string())
        } else {
            None
        }
    }

    pub(crate) fn patch(&self) -> Option<Command> {
        if !self.has_edits() {
            return None;
        }
        Some(Command::UpdateSettings {
            quick_search: self.edits.quick_search,
            theme: self.edits.theme.map(|theme| theme_id(theme).to_string()),
            first_run_seen: None,
            pane_split_percent: None,
            column_widths: None,
            fn_bar_hidden: None,
            dock: Box::new(quickthorn_api::SettingsUpdateExtras {
                remember_passwords: self
                    .edits
                    .archive_passwords
                    .map(|value| value.as_str().into()),
                performance: (self.edits.performance_write_mode.is_some()
                    || self.edits.performance_ntfs_mft_scan.is_some())
                .then(|| PerformanceSettingsUpdate {
                    write_mode: self
                        .edits
                        .performance_write_mode
                        .map(|value| value.as_str().into()),
                    ntfs_mft_scan: self.edits.performance_ntfs_mft_scan,
                }),
                transfer: (self.edits.transfer.verify.is_some()
                    || self.edits.transfer.speed_limit.is_some())
                .then(|| self.edits.transfer.clone()),
                cmdline: CmdlineSettingsUpdate {
                    terminal: self.edits.terminal.clone(),
                    ..Default::default()
                },
                vcs_quick_actions: self.edits.vcs_quick_actions,
                background: self.edits.background.map(|value| value.as_str().into()),
                accent: self.edits.accent.clone(),
                system_dark_theme: self
                    .edits
                    .system_dark_theme
                    .map(|value| value.as_str().into()),
                date_format: self.edits.date_format.clone(),
                time_format: self.edits.time_format.map(|value| value.as_str().into()),
                ..Default::default()
            }),
            preset: self
                .edits
                .preset
                .map(|preset| preset_id(preset).to_string()),
            editor: self.edits.editor.clone(),
            editor_rules: None,
            open_created_file_in_editor: self.edits.open_created_file_in_editor,
            default_mode: None,
            wrap_f3: None,
            wrap_quick_view: None,
            maximized_f3: None,
            show_hidden: None,
            sort_key: None,
            sort_direction: None,
            confirm_permanent_delete: None,
            confirm_trash: None,
            offer_elevated_retry: self.edits.offer_elevated_retry,
            density: None,
            icon_size: None,
            cursor_style: None,
            selection_style: None,
            selection_opacity: None,
            record_recent_searches: None,
            use_system_index: self.edits.index_default.map(|setting| {
                Box::new(match setting {
                    FindIndexSetting::Off => "off".to_owned(),
                    FindIndexSetting::Auto => "auto".to_owned(),
                })
            }),
            record_health: None,
            record_recent_folders: None,
            folder_suggestions: self.edits.folder_suggestions,
            suggest_network_folders: self.edits.suggest_network_folders,
            suggest_removable_folders: self.edits.suggest_removable_folders,
            suggestion_exclusions: self
                .edits
                .suggestion_exclusions
                .clone()
                .map(Vec::into_boxed_slice),
            project_places: None,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
        })
    }

    pub(crate) fn should_reload(&self) -> bool {
        self.load_error.is_some() && !self.has_edits()
    }

    pub(crate) fn fail_validation(&mut self, message: String) {
        self.save_error = Some(message);
        self.saved = false;
        self.io_failed = false;
    }

    pub(crate) fn fail_io(&mut self, message: String) {
        self.save_error = Some(message);
        self.saved = false;
        self.io_failed = true;
    }

    pub(crate) fn confirm(&mut self, snapshot: SettingsSnapshot) {
        if !self.edits_match(&snapshot) {
            self.fail_io("Not saved: read-back does not match the edit".to_string());
            return;
        }
        self.loaded = Some(snapshot);
        self.edits = Edits::default();
        self.transfer_limit_draft = None;
        self.accent_draft = None;
        self.exclusion_draft = None;
        self.clamp_focus();
        self.save_error = None;
        self.io_failed = false;
        self.saved = true;
        self.load_error = None;
    }

    pub(crate) fn apply_reload(&mut self, loaded: Result<SettingsSnapshot, String>) {
        match loaded {
            Ok(snapshot) => {
                self.loaded = Some(snapshot);
                self.load_error = None;
                self.save_error = None;
                self.io_failed = false;
                self.saved = false;
            }
            Err(error) => {
                self.loaded = None;
                self.load_error = Some(error);
            }
        }
    }

    fn has_edits(&self) -> bool {
        self.edits.transfer.verify.is_some()
            || self.edits.transfer.speed_limit.is_some()
            || self.edits.theme.is_some()
            || self.edits.background.is_some()
            || self.edits.accent.is_some()
            || self.edits.system_dark_theme.is_some()
            || self.edits.date_format.is_some()
            || self.edits.time_format.is_some()
            || self.edits.offer_elevated_retry.is_some()
            || self.edits.index_default.is_some()
            || self.edits.archive_passwords.is_some()
            || self.edits.performance_write_mode.is_some()
            || self.edits.performance_ntfs_mft_scan.is_some()
            || self.edits.preset.is_some()
            || self.edits.quick_search.is_some()
            || self.edits.editor.is_some()
            || self.edits.open_created_file_in_editor.is_some()
            || self.edits.terminal.is_some()
            || self.edits.vcs_quick_actions.is_some()
            || self.edits.folder_suggestions.is_some()
            || self.edits.suggest_network_folders.is_some()
            || self.edits.suggest_removable_folders.is_some()
            || self.edits.suggestion_exclusions.is_some()
    }

    fn edits_match(&self, snapshot: &SettingsSnapshot) -> bool {
        let transfer = snapshot.transfer.as_ref();
        if self
            .edits
            .transfer
            .verify
            .is_some_and(|value| value != transfer.is_some_and(|t| t.verify))
            || self
                .edits
                .transfer
                .speed_limit
                .is_some_and(|value| value != transfer.and_then(|t| t.speed_limit))
        {
            return false;
        }
        if self
            .edits
            .index_default
            .is_some_and(|value| value != snapshot.find.use_system_index)
            || self
                .edits
                .offer_elevated_retry
                .is_some_and(|value| value != snapshot.safety.offer_elevated_retry)
            || self
                .edits
                .archive_passwords
                .is_some_and(|value| value != snapshot.archive.remember_passwords)
            || self
                .edits
                .performance_write_mode
                .is_some_and(|value| value != snapshot.performance.write_mode)
            || self
                .edits
                .performance_ntfs_mft_scan
                .is_some_and(|value| value != snapshot.performance.ntfs_mft_scan)
            || self
                .edits
                .vcs_quick_actions
                .is_some_and(|value| value != self.vcs_quick_actions)
        {
            return false;
        }
        if self
            .edits
            .folder_suggestions
            .is_some_and(|value| value != snapshot.navigation.folder_suggestions)
            || self
                .edits
                .suggest_network_folders
                .is_some_and(|value| value != snapshot.navigation.suggest_network_folders)
            || self
                .edits
                .suggest_removable_folders
                .is_some_and(|value| value != snapshot.navigation.suggest_removable_folders)
            || self
                .edits
                .suggestion_exclusions
                .as_ref()
                .is_some_and(|value| value != &snapshot.navigation.suggestion_exclusions)
        {
            return false;
        }
        if self
            .edits
            .theme
            .is_some_and(|theme| snapshot.ui.theme != theme)
            || self
                .edits
                .background
                .is_some_and(|value| snapshot.ui.background != value)
            || self
                .edits
                .accent
                .as_ref()
                .is_some_and(|value| &snapshot.ui.accent != value)
            || self
                .edits
                .system_dark_theme
                .is_some_and(|value| snapshot.ui.system_dark_theme != value)
            || self
                .edits
                .date_format
                .as_ref()
                .is_some_and(|value| &snapshot.ui.date_format != value)
            || self
                .edits
                .time_format
                .is_some_and(|value| snapshot.ui.time_format != value)
        {
            return false;
        }
        if self
            .edits
            .preset
            .is_some_and(|preset| snapshot.keymap.preset != preset)
        {
            return false;
        }
        if self
            .edits
            .editor
            .as_ref()
            .is_some_and(|editor| &snapshot.tools.editor != editor)
        {
            return false;
        }
        if self
            .edits
            .open_created_file_in_editor
            .is_some_and(|value| snapshot.tools.open_created_file_in_editor != value)
        {
            return false;
        }
        if self.edits.terminal.as_deref().is_some_and(|terminal| {
            let expected = (!terminal.trim().is_empty()).then_some(terminal);
            snapshot.tools.terminal.as_deref() != expected
        }) {
            return false;
        }
        true
    }
}

pub(crate) fn draw_settings(
    frame: &mut Frame,
    area: Rect,
    theme: &TuiTheme,
    screen: &SettingsScreen,
    vcs_shortcuts: [Option<&str>; 3],
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    paint(frame, area, 0, &screen.title(area.width), theme.primary);
    if area.height == 1 {
        return;
    }
    paint(
        frame,
        area,
        1,
        &format!("Search: {}", screen.query),
        theme.primary,
    );
    if area.height < 3 {
        return;
    }
    let action_y = area.height - 1;
    let body_rows = usize::from(area.height.saturating_sub(3));
    let (body, notices) = screen.body(area.width);
    let pinned = notices.min(body_rows);
    let field_rows = body_rows - pinned;
    let selected = body
        .iter()
        .skip(notices)
        .position(|row| row.role == Role::Selected)
        .unwrap_or(0);
    let managed_selected = matches!(screen.focus, Focus::Field(index)
        if index >= screen.filtered_fields().len() && !screen.managed_entries().is_empty());
    let start = notices
        + if managed_selected {
            selected
        } else {
            (selected + 1).saturating_sub(field_rows)
        };
    let shown = body
        .iter()
        .take(pinned)
        .chain(body.iter().skip(start).take(field_rows));
    let mut next_y = 2;
    for row in shown {
        paint(frame, area, next_y, &row.text, role_style(row.role, theme));
        next_y += 1;
    }
    if area.width > 4 && screen.section != Section::Managed {
        let shortcut_area = Rect::new(area.x + 2, area.y, area.width - 4, area.height);
        for (y, shortcut) in (next_y..action_y)
            .rev()
            .zip(vcs_shortcuts.into_iter().flatten())
        {
            paint(frame, shortcut_area, y, shortcut, theme.surface);
        }
    }
    paint(
        frame,
        area,
        action_y,
        if screen.section == Section::Managed {
            screen.managed.footer()
        } else {
            "Close Save Retry"
        },
        theme.primary,
    );
}

fn role_style(role: Role, theme: &TuiTheme) -> ratatui::style::Style {
    match role {
        Role::Normal => theme.primary,
        Role::Muted => theme.muted,
        Role::Warning => theme.warning,
        Role::Selected | Role::SampleCursor => theme.cursor,
        Role::SampleSelected => theme.selection,
        Role::SamplePlain => theme.primary,
        Role::Error => theme.failure,
    }
}

fn paint(frame: &mut Frame, area: Rect, row: u16, text: &str, style: ratatui::style::Style) {
    let y = area.y.saturating_add(row);
    if y >= area.bottom() {
        return;
    }
    let text = presentation::clip(text, usize::from(area.width), "");
    frame.render_widget(
        Paragraph::new(text).style(style),
        Rect::new(area.x, y, area.width, 1),
    );
}
