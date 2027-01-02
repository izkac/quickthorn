//! User settings store (versioned TOML under the platform data dir).
//!
//! A file the user can read and hand-edit is the point; the schema lives
//! here, next to the loader. A missing file is NOT an error — it yields
//! [`Settings::default`]. Malformed TOML, an unknown `version`, or a field
//! of the wrong type fails fast naming the offending key; fields that are
//! absent take their defaults, so a future v2 can add fields without a
//! migration. A file with no `version` key parses as the current schema
//! version — deliberate: missing fields take defaults, and `version` is
//! just another field.
//!
//! # Schema (v1)
//! ```toml
//! version = 1
//! [ui]
//! theme = "system"            # system | dark | light | night-quickthorn
//! first_run_seen = false
//! pane_split_percent = 50       # integer 25..=75
//! fn_bar_hidden = false         # hide the bottom function-key bar
//! density = "default"           # compact | default | comfortable
//! folder_tree = "off"           # off | shared | per_pane
//! context_menu = "quickthorn"         # quickthorn | system (Windows Explorer menu)
//! mouse_back_button = "previous" # previous | parent
//! right_click_selects = false   # right-click marks files, holding it opens the menu
//! exact_sizes = false          # show file sizes in bytes instead of KB/MB/GB
//! date_format = "standard"     # standard, or a pattern such as "DD.MM.YYYY"
//! time_format = "24h"          # 24h | 12h
//! folder_brackets = false      # show [folder] names in square brackets
//! confirm_drop = false         # ask before a drag and drop copies or moves
//! keep_marks = false           # Escape and clicks on empty space keep marks
//! rename_selects_extension = false# renaming starts with the extension selected too
//! icon_size = "medium"          # small | medium | large
//! auto_view = false            # match familiar folder names
//! thumbnail_size = "medium"     # small | medium | large (64/128/256 px)
//! thumbnail_cache_max_mb = 64   # in-memory thumbnail cache, integer 8..=1024
//! default_column_set = "default" # default | media | permissions | git
//! [ui.column_widths]            # optional; absent until a column is resized
//! ext = 64                      # CSS px, each 24..=640
//! size = 80
//! modified = 128
//! [keymap]
//! preset = "quickthorn-default"     # quickthorn-default | vanilla-tc
//! quick_search = "typing"     # typing | ctrl_alt | off | command_line
//! [tools]
//! editor = ""                 # empty means automatic editor resolution
//! [viewer]
//! default_mode = "auto"       # auto | text | hex
//! wrap_f3 = false
//! wrap_quick_view = false
//! maximized_f3 = false       # start the modal F3 viewer maximized
//! [panel]
//! show_hidden = false
//! sort_key = "name"           # name | ext | size | mtime
//! sort_direction = "asc"      # asc | desc
//! [safety]
//! confirm_permanent_delete = true
//! confirm_trash = true
//! offer_elevated_retry = true
//! [favorites]
//! record_health = true          # off clears health, retains identity
//! [find]
//! record_recent_searches = false  # opt-in recent find criteria history
//! use_system_index = "auto"       # off | auto
//! [archive]
//! remember_passwords = "while_open" # while_open | until_exit
//! [ops]
//! undo_max_steps = 20            # undo steps kept, 1..=1000
//! undo_backup_max_mb = 512       # MiB of replaced-file backups, 1..=1048576
//!
//! [clipboard]                    # what the desktop app copies
//! clear_after = "off"            # off | 30s | 1m | 5m
//! skip_history = false           # ask clipboard histories not to keep copies
//!
//! [updates]                      # desktop app
//! check = true                   # ask GitHub once a day for a newer version
//! ```
//!
//! Default path: [`default_path`] (`data_dir()/settings.toml` — the same
//! root `connections.toml` uses). Tests and callers may inject any path via
//! [`SettingsStore::at`]. Saves are atomic: temp file + rename, so a crash
//! mid-save leaves the old complete file or the new one, never a partial.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Schema version this build reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// Smallest persisted left-pane share that keeps both panes usable.
pub const PANE_SPLIT_MIN_PERCENT: u8 = 25;
/// Largest persisted left-pane share that keeps both panes usable.
pub const PANE_SPLIT_MAX_PERCENT: u8 = 75;
/// Equal-width pane split used when the setting is absent.
pub const PANE_SPLIT_DEFAULT_PERCENT: u8 =
    PANE_SPLIT_MIN_PERCENT + (PANE_SPLIT_MAX_PERCENT - PANE_SPLIT_MIN_PERCENT) / 2;

/// Narrowest listing column a user can drag to, in CSS pixels.
pub const COLUMN_WIDTH_MIN_PX: u16 = 24;
/// Widest listing column a user can drag to, in CSS pixels.
pub const COLUMN_WIDTH_MAX_PX: u16 = 640;

/// Smallest persisted selection fill opacity (percent) that keeps selection visible.
pub const SELECTION_OPACITY_MIN: u8 = 15;
/// Largest persisted selection fill opacity (percent — solid `--selection-bg`).
pub const SELECTION_OPACITY_MAX: u8 = 100;
/// Default selection fill opacity (percent) when absent from `settings.toml`.
pub const SELECTION_OPACITY_DEFAULT: u8 = 100;

/// Errors from the settings store — fallible paths never panic.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// The file isn't valid TOML for the settings schema, or a field has
    /// the wrong type — the parse detail names the offending key.
    #[error("settings file `{path}` could not be parsed: {reason}")]
    Syntax {
        /// The file that failed to parse.
        path: String,
        /// Human-readable parse detail (names the offending key/line).
        reason: String,
    },
    /// The file declares a schema version this build doesn't understand.
    #[error("settings file declares unsupported version {found} (this build supports version {supported})")]
    UnsupportedVersion {
        /// The version read from the file.
        found: u64,
        /// The version this build supports ([`SCHEMA_VERSION`]).
        supported: u32,
    },
    /// `ui.theme` names a value outside the schema's set.
    #[error(
        "invalid theme `{theme}` for key `ui.theme` (expected system | dark | light | night-quickthorn)"
    )]
    UnknownTheme {
        /// The unrecognized theme string from the file.
        theme: String,
    },
    /// An enumerated field outside `ui.theme` (`keymap.preset`,
    /// `viewer.default_mode`, `panel.sort_key`, `panel.sort_direction`, …)
    /// names a value outside its set. One general variant carrying the key
    /// rather than a variant per field — `UnknownTheme` predates this and
    /// stays as-is (`quickthorn-api` maps it to its own dedicated wire error
    /// kind).
    #[error("invalid value `{value}` for key `{key}` (expected {expected})")]
    InvalidChoice {
        /// The dotted TOML key that failed (e.g. `"panel.sort_key"`).
        key: String,
        /// The unrecognized value from the file.
        value: String,
        /// Human-readable description of the accepted set.
        expected: String,
    },
    /// An integer setting falls outside its inclusive range.
    #[error("invalid value `{value}` for key `{key}` (expected {min}..={max})")]
    InvalidRange {
        /// The dotted TOML key that failed.
        key: String,
        /// The refused integer.
        value: i64,
        /// Inclusive lower bound.
        min: i64,
        /// Inclusive upper bound.
        max: i64,
    },
    /// Reading or writing the settings file (or resolving its default path)
    /// failed for an I/O reason other than "file missing" on load.
    #[error("settings store I/O error at `{path}`: {reason}")]
    Io {
        /// The path that failed.
        path: String,
        /// Human-readable I/O detail.
        reason: String,
    },
}

/// Theme selection for the desktop shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    /// Follow the OS light/dark preference.
    System,
    /// Always dark.
    Dark,
    /// Always light.
    Light,
    /// Quickthorn's signature near-black theme.
    NightQuickthorn,
}

impl ThemeChoice {
    /// TOML form of this theme.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
            Self::NightQuickthorn => "night-quickthorn",
        }
    }

    /// Parse a theme string. Unknown values are rejected.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "system" => Ok(Self::System),
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            "night-quickthorn" => Ok(Self::NightQuickthorn),
            other => Err(SettingsError::UnknownTheme {
                theme: other.to_owned(),
            }),
        }
    }

    /// The next theme in `ui.theme_cycle`'s cycle: system → dark → light →
    /// night-quickthorn → system.
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::NightQuickthorn,
            Self::NightQuickthorn => Self::System,
        }
    }
}

/// Row-density selection for the desktop shell (ADR-0072): how tall the
/// listing's row grid is. The values are names, not pixels — each frontend
/// maps them to its own geometry (the desktop re-picks the `--row-height`
/// token; icon size is its own independent axis). The desktop's pixel
/// figures below are the 22/27/33px grid of the September 7 2026 pane
/// redesign, one step denser than the September 6 27/33/39px grid
/// (`design/workspace-refresh/VISUAL-CONTRACT.md` records both); the stored
/// names are unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DensityChoice {
    /// 22px rows — the most listing per screen.
    Compact,
    /// The shipped 27px row grid.
    #[default]
    Default,
    /// 33px rows — touchpads, presentations, tired eyes.
    Comfortable,
}

impl DensityChoice {
    /// TOML form of this density.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Default => "default",
            Self::Comfortable => "comfortable",
        }
    }

    /// Parse a density string. Unknown values are rejected naming
    /// `ui.density`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "compact" => Ok(Self::Compact),
            "default" => Ok(Self::Default),
            "comfortable" => Ok(Self::Comfortable),
            other => Err(SettingsError::InvalidChoice {
                key: "ui.density".to_owned(),
                value: other.to_owned(),
                expected: "compact | default | comfortable".to_owned(),
            }),
        }
    }
}

/// Icon size for the desktop shell: how large the leading icon in a listing
/// row is drawn, and with it the other glyphs that share the shell's icon
/// token — the pane's provider, drive and refresh marks and the Find
/// overlay's icons. Density already moved all of these together; separating
/// icon size from density gives the user the same reach over them without
/// also changing row height.
///
/// Deliberately independent of [`DensityChoice`]. Icon size used to be a
/// consequence of density — each density re-picked the desktop's `--row-icon`
/// token — which meant a user who wanted big icons had to take tall rows with
/// them. The two are now separate choices and neither constrains the other:
/// the icon is clamped inside whatever row box the density picked, so a large
/// icon in a compact row is drawn smaller rather than making the row taller.
///
/// Names, not pixels, for the same reason density uses names: each frontend
/// maps them to its own geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IconSizeChoice {
    /// The smallest legible mark — the most listing per screen.
    Small,
    /// The shipped size, matching what the default row density has always
    /// drawn, so an upgrade changes nothing for a user who never picks.
    #[default]
    Medium,
    /// A large icon, clamped by the row box on compact rows.
    Large,
}

impl IconSizeChoice {
    /// TOML form of this icon size.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    /// Parse an icon-size string. Unknown values are rejected naming
    /// `ui.icon_size`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "small" => Ok(Self::Small),
            "medium" => Ok(Self::Medium),
            "large" => Ok(Self::Large),
            other => Err(SettingsError::InvalidChoice {
                key: "ui.icon_size".to_owned(),
                value: other.to_owned(),
                expected: "small | medium | large".to_owned(),
            }),
        }
    }
}

/// Active row indicator (cursor) style for `[ui] cursor_style`.
///
/// Names, not pixels, for the same reason density and icon size use names:
/// each frontend maps them to its own presentation while keeping cursor and
/// selection visually distinct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorStyleChoice {
    /// The shipped 2px full-row outline.
    #[default]
    Outline,
    /// A lighter 1px full-row outline.
    Thin,
    /// A left-edge accent bar with a subtle row tint when unselected.
    Bar,
    /// A minimal bottom accent underline.
    Underline,
}

impl CursorStyleChoice {
    /// TOML form of this cursor style.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Thin => "thin",
            Self::Bar => "bar",
            Self::Underline => "underline",
        }
    }

    /// Parse a cursor-style string. Unknown values are rejected naming
    /// `ui.cursor_style`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "outline" => Ok(Self::Outline),
            "thin" => Ok(Self::Thin),
            "bar" => Ok(Self::Bar),
            "underline" => Ok(Self::Underline),
            other => Err(SettingsError::InvalidChoice {
                key: "ui.cursor_style".to_owned(),
                value: other.to_owned(),
                expected: "outline | thin | bar | underline".to_owned(),
            }),
        }
    }
}

/// Selected row visual style for `[ui] selection_style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionStyleChoice {
    /// Rounded block fill with joined corners across adjacent selected rows.
    #[default]
    Fill,
    /// Crisp square-cornered block fill with no rounding.
    Square,
    /// Soft tinted fill with a left-edge selection accent bar.
    Bar,
    /// Minimal highlighted text and checked box without a background fill.
    Minimal,
}

impl SelectionStyleChoice {
    /// TOML form of this selection style.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Square => "square",
            Self::Bar => "bar",
            Self::Minimal => "minimal",
        }
    }

    /// Parse a selection-style string. Unknown values are rejected naming
    /// `ui.selection_style`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "fill" => Ok(Self::Fill),
            "square" => Ok(Self::Square),
            "bar" => Ok(Self::Bar),
            "minimal" => Ok(Self::Minimal),
            other => Err(SettingsError::InvalidChoice {
                key: "ui.selection_style".to_owned(),
                value: other.to_owned(),
                expected: "fill | square | bar | minimal".to_owned(),
            }),
        }
    }
}

/// Parse the stored default right-click menu mode and name the available choices on error.
pub fn parse_context_menu_mode(
    raw: &str,
) -> Result<quickthorn_api::ContextMenuMode, SettingsError> {
    use quickthorn_api::ContextMenuMode;

    match raw {
        "quickthorn" => Ok(ContextMenuMode::Quickthorn),
        "system" => Ok(ContextMenuMode::System),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.context_menu".to_owned(),
            value: other.to_owned(),
            expected: "quickthorn | system".to_owned(),
        }),
    }
}

/// Parse where the mouse's back button goes and name the available choices on error.
pub fn parse_mouse_back_button(
    raw: &str,
) -> Result<quickthorn_api::MouseBackButton, SettingsError> {
    use quickthorn_api::MouseBackButton;

    match raw {
        "previous" => Ok(MouseBackButton::Previous),
        "parent" => Ok(MouseBackButton::Parent),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.mouse_back_button".to_owned(),
            value: other.to_owned(),
            expected: "previous | parent".to_owned(),
        }),
    }
}

/// Parse the stored row hover tint colour and name the available choices on error.
pub fn parse_row_hover_color(
    raw: &str,
) -> Result<quickthorn_api::RowHoverColorChoice, SettingsError> {
    use quickthorn_api::RowHoverColorChoice;

    match raw {
        "subtle" => Ok(RowHoverColorChoice::Subtle),
        "teal" => Ok(RowHoverColorChoice::Teal),
        "green" => Ok(RowHoverColorChoice::Green),
        "purple" => Ok(RowHoverColorChoice::Purple),
        "rose" => Ok(RowHoverColorChoice::Rose),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.row_hover_color".to_owned(),
            value: other.to_owned(),
            expected: "subtle | teal | green | purple | rose".to_owned(),
        }),
    }
}

/// The accent colors that have a name. Anything else is a `#rrggbb` color.
pub const ACCENT_PRESETS: [&str; 6] = ["brass", "teal", "green", "violet", "pink", "graphite"];

/// Parse the stored background choice and name the available ones on error.
pub fn parse_background(raw: &str) -> Result<quickthorn_api::BackgroundChoice, SettingsError> {
    use quickthorn_api::BackgroundChoice;

    match raw {
        "standard" => Ok(BackgroundChoice::Standard),
        "modern" | "soft" => Ok(BackgroundChoice::Modern),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.background".to_owned(),
            value: other.to_owned(),
            expected: "standard | modern".to_owned(),
        }),
    }
}

/// Parse an accent: a preset name, or `#rrggbb` which comes back lowercase.
pub fn parse_accent(raw: &str) -> Result<String, SettingsError> {
    if ACCENT_PRESETS.contains(&raw) {
        return Ok(raw.to_owned());
    }
    if raw
        .strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Ok(raw.to_ascii_lowercase());
    }
    Err(SettingsError::InvalidChoice {
        key: "ui.accent".to_owned(),
        value: raw.to_owned(),
        expected: format!("{} or a color like #2a9d8f", ACCENT_PRESETS.join(" | ")),
    })
}

/// The date format that keeps each frontend's own look.
pub const DATE_FORMAT_STANDARD: &str = "standard";

/// Parse a date format: `standard`, or day, month and year in a usual order
/// with one separator, which comes back in capitals (`DD.MM.YYYY`).
pub fn parse_date_format(raw: &str) -> Result<String, SettingsError> {
    if raw.eq_ignore_ascii_case(DATE_FORMAT_STANDARD) {
        return Ok(DATE_FORMAT_STANDARD.to_owned());
    }
    let pattern = raw.to_ascii_uppercase();
    let known = ['.', '/', '-'].into_iter().any(|separator| {
        matches!(
            pattern.split(separator).collect::<Vec<_>>()[..],
            ["DD", "MM", "YYYY" | "YY"] | ["MM", "DD", "YYYY" | "YY"] | ["YYYY" | "YY", "MM", "DD"]
        )
    });
    if known {
        return Ok(pattern);
    }
    Err(SettingsError::InvalidChoice {
        key: "ui.date_format".to_owned(),
        value: raw.to_owned(),
        expected: "standard or a pattern like DD.MM.YYYY, MM/DD/YYYY or YYYY-MM-DD".to_owned(),
    })
}

/// Parse the clock used for times of day.
pub fn parse_time_format(raw: &str) -> Result<quickthorn_api::TimeFormat, SettingsError> {
    use quickthorn_api::TimeFormat;

    match raw {
        "24h" => Ok(TimeFormat::Hours24),
        "12h" => Ok(TimeFormat::Hours12),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.time_format".to_owned(),
            value: other.to_owned(),
            expected: "24h | 12h".to_owned(),
        }),
    }
}

/// Parse the theme System uses on a dark device.
pub fn parse_system_dark_theme(
    raw: &str,
) -> Result<quickthorn_api::SystemDarkTheme, SettingsError> {
    use quickthorn_api::SystemDarkTheme;

    match raw {
        "dark" => Ok(SystemDarkTheme::Dark),
        "night-quickthorn" => Ok(SystemDarkTheme::NightQuickthorn),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.system_dark_theme".to_owned(),
            value: other.to_owned(),
            expected: "dark | night-quickthorn".to_owned(),
        }),
    }
}

/// A `[ui]` choice as written in the file; a value of the wrong type is
/// refused by the same parser, so the error names the key.
fn parse_ui_value<T>(
    value: Option<&toml::Value>,
    parse: impl Fn(&str) -> Result<T, SettingsError>,
) -> Result<Option<T>, SettingsError> {
    value
        .map(|value| match value.as_str() {
            Some(raw) => parse(raw),
            None => parse(&value.to_string()),
        })
        .transpose()
}

pub(crate) fn parse_icon_set(
    key: &str,
    value: &str,
) -> Result<quickthorn_api::IconSet, SettingsError> {
    use quickthorn_api::IconSet;
    match value {
        "outline" => Ok(IconSet::Outline),
        "linea" => Ok(IconSet::Linea),
        "offset" => Ok(IconSet::Offset),
        "prism" => Ok(IconSet::Prism),
        "solid" => Ok(IconSet::Solid),
        "system" => Ok(IconSet::System),
        "imported" if key == "ui.file_icon_set" => Ok(IconSet::Imported),
        _ => Err(SettingsError::InvalidChoice {
            key: key.into(),
            value: value.into(),
            expected: "outline | linea | offset | prism | solid | system (or imported for files with a pack)".into(),
        }),
    }
}

// Imported geometry uses absolute, space-separated commands in a 64-unit box.
// No XML, CSS, references, transforms or unbounded coordinate expressions.
fn valid_icon_path(path: &str) -> bool {
    if path.len() > 1024 || !path.starts_with("M ") {
        return false;
    }
    let mut tokens = path.split_ascii_whitespace();
    let mut drawn = false;
    while let Some(command) = tokens.next() {
        let count = match command {
            "M" | "L" => 2,
            "H" | "V" => 1,
            "Q" => 4,
            "C" => 6,
            "Z" => 0,
            _ => return false,
        };
        drawn |= !matches!(command, "M" | "Z");
        for _ in 0..count {
            let Some(number) = tokens.next() else {
                return false;
            };
            if !number.bytes().all(|b| b.is_ascii_digit())
                || !number.parse::<u8>().is_ok_and(|v| v <= 64)
            {
                return false;
            }
        }
    }
    drawn
}

pub(crate) fn validate_icon_options(
    files: quickthorn_api::IconSet,
    toolbar: quickthorn_api::IconSet,
    color: &str,
    pack: &std::collections::BTreeMap<String, String>,
) -> Result<(), SettingsError> {
    if toolbar == quickthorn_api::IconSet::Imported {
        return Err(SettingsError::InvalidChoice {
            key: "ui.toolbar_icon_set".into(),
            value: "imported".into(),
            expected: "outline | linea | offset | prism | solid | system".into(),
        });
    }
    if !(color.is_empty()
        || (color.len() == 7
            && color.starts_with('#')
            && color[1..].bytes().all(|b| b.is_ascii_hexdigit())))
    {
        return Err(SettingsError::InvalidChoice {
            key: "ui.folder_color".into(),
            value: color.into(),
            expected: "a color like #E9A735 or an empty string".into(),
        });
    }
    if files == quickthorn_api::IconSet::Imported && pack.is_empty() {
        return Err(SettingsError::InvalidChoice {
            key: "ui.file_icon_set".into(),
            value: "imported".into(),
            expected: "import a pack first, or choose outline".into(),
        });
    }
    for (role, path) in pack {
        if !matches!(
            role.as_str(),
            "folder"
                | "file"
                | "image"
                | "pdf"
                | "archive"
                | "code"
                | "audio"
                | "video"
                | "text"
                | "document"
                | "sheet"
                | "database"
                | "application"
                | "font"
                | "slides"
        ) || !valid_icon_path(path)
        {
            return Err(SettingsError::InvalidChoice {
                key: "ui.icon_pack".into(),
                value: "invalid role or path".into(),
                expected:
                    "file roles with space-separated SVG commands and coordinates from 0 to 64"
                        .into(),
            });
        }
    }
    Ok(())
}

/// Validate and deduplicate `[ui] pinned_commands`.
pub fn validate_pinned_commands(raw: &[String]) -> Result<Vec<String>, SettingsError> {
    if raw.len() > crate::user_commands::MAX_PINNED_COMMANDS {
        return Err(SettingsError::InvalidChoice {
            key: "ui.pinned_commands".to_owned(),
            value: format!("{} entries", raw.len()),
            expected: "at most 32 command IDs".to_owned(),
        });
    }
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let valid = crate::user_commands::validate_pinned_command_entry(item).map_err(|_| {
            SettingsError::InvalidChoice {
                key: "ui.pinned_commands".to_owned(),
                value: item.clone(),
                expected: "valid command IDs (e.g. `vcs.git.commit` or `user:<id>`)".to_owned(),
            }
        })?;
        if !out.contains(&valid) {
            out.push(valid);
        }
    }
    Ok(out)
}

/// Parse the stored folder tree layout and name the available choices on error.
pub fn parse_folder_tree_layout(
    raw: &str,
) -> Result<quickthorn_api::FolderTreeLayout, SettingsError> {
    use quickthorn_api::FolderTreeLayout;

    match raw {
        "off" => Ok(FolderTreeLayout::Off),
        "shared" => Ok(FolderTreeLayout::Shared),
        "per_pane" => Ok(FolderTreeLayout::PerPane),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.folder_tree".to_owned(),
            value: other.to_owned(),
            expected: "off | shared | per_pane".to_owned(),
        }),
    }
}

/// `[ui]` section: presentation and first-run state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiSettings {
    /// Persistent folder tree panels, off by default.
    pub folder_tree: quickthorn_api::FolderTreeLayout,
    /// Which menu opens on a plain right-click in the desktop panes.
    pub context_menu: quickthorn_api::ContextMenuMode,
    /// Where the mouse's back button goes in the desktop panes.
    pub mouse_back_button: quickthorn_api::MouseBackButton,
    /// Right-click marks files and holding the button opens the menu, as in
    /// Total Commander. Desktop panes only.
    pub right_click_selects: bool,
    /// Show file sizes in full bytes instead of rounded KB/MB/GB (desktop panes only).
    pub exact_sizes: bool,
    /// `standard`, or a pattern such as `DD.MM.YYYY`.
    pub date_format: String,
    /// The clock used for times of day; default `24h`.
    pub time_format: quickthorn_api::TimeFormat,
    /// Show folder names in square brackets (desktop panes only).
    pub folder_brackets: bool,
    /// Ask before dropped files are copied or moved (desktop panes only).
    pub confirm_drop: bool,
    /// Escape and a click on empty space keep the marked files (desktop panes only).
    pub keep_marks: bool,
    /// Renaming in the list starts with the extension selected too (desktop panes only).
    pub rename_selects_extension: bool,
    /// Theme selection; default `system`.
    pub theme: ThemeChoice,
    /// Set once the first-run keymap intro has been dismissed.
    pub first_run_seen: bool,
    /// Left pane's share of the dual-pane layout, bounded to keep both panes usable.
    pub pane_split_percent: u8,
    /// Hide the bottom function-key bar; default `false` (bar visible).
    pub fn_bar_hidden: bool,
    /// Whether the command dock is visible by default.
    pub command_dock: bool,
    /// Row-density selection; default `default` (the shipped 27px grid).
    pub density: DensityChoice,
    /// Row-icon size; default `medium`. Independent of [`Self::density`].
    pub icon_size: IconSizeChoice,
    /// Active row indicator (cursor) style; default `outline`.
    pub cursor_style: CursorStyleChoice,
    /// Selected row visual style; default `fill`.
    pub selection_style: SelectionStyleChoice,
    /// Selected row fill opacity in percent (`15..=100`); default `100`.
    pub selection_opacity: u8,
    /// Highlight the file row under the mouse pointer; default `true`.
    pub row_hover: bool,
    /// Tint colour for hovered file rows when `row_hover` is `true`; default `subtle`.
    pub row_hover_color: quickthorn_api::RowHoverColorChoice,
    /// Workspace style, Standard or Modern. Default `standard`.
    pub background: quickthorn_api::BackgroundChoice,
    /// A preset name or a lowercase `#rrggbb`; default `brass`.
    pub accent: String,
    /// The theme `system` uses on a dark device; default `dark`.
    pub system_dark_theme: quickthorn_api::SystemDarkTheme,
    pub file_icon_set: quickthorn_api::IconSet,
    pub toolbar_icon_set: quickthorn_api::IconSet,
    pub folder_color: String,
    pub native_app_icons: bool,
    pub icon_pack: std::collections::BTreeMap<String, String>,
    /// Ordered list of pinned command / user-command IDs on the desktop toolbar (`user:<id>` or catalog ID).
    pub pinned_commands: Vec<String>,
    /// Listing Ext/Size/Modified widths the user dragged (UX-23); `None`
    /// until the first resize, which leaves the frontend's own defaults.
    pub column_widths: Option<quickthorn_api::ColumnWidths>,
    /// Match familiar folder names to layouts.
    pub auto_view: bool,
    /// Thumbnail edge preset for Thumbnails view; default `medium`.
    pub thumbnail_size: quickthorn_api::ThumbnailSize,
    /// In-memory thumbnail cache cap in MiB; default `64`.
    pub thumbnail_cache_max_mb: u32,
    /// Column set a new tab starts with; default `default`.
    pub default_column_set: quickthorn_api::ColumnSetId,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            first_run_seen: false,
            pane_split_percent: PANE_SPLIT_DEFAULT_PERCENT,
            fn_bar_hidden: false,
            command_dock: true,
            density: DensityChoice::Default,
            folder_tree: quickthorn_api::FolderTreeLayout::Off,
            context_menu: quickthorn_api::ContextMenuMode::Quickthorn,
            mouse_back_button: quickthorn_api::MouseBackButton::Previous,
            right_click_selects: false,
            exact_sizes: false,
            date_format: DATE_FORMAT_STANDARD.to_owned(),
            time_format: Default::default(),
            folder_brackets: false,
            confirm_drop: false,
            keep_marks: false,
            rename_selects_extension: false,
            icon_size: IconSizeChoice::Medium,
            cursor_style: CursorStyleChoice::Outline,
            selection_style: SelectionStyleChoice::Fill,
            selection_opacity: SELECTION_OPACITY_DEFAULT,
            row_hover: true,
            row_hover_color: quickthorn_api::RowHoverColorChoice::Subtle,
            background: Default::default(),
            accent: ACCENT_PRESETS[0].to_owned(),
            system_dark_theme: Default::default(),
            file_icon_set: if quickthorn_platform::file_type_icons::SYSTEM_ICONS_BY_DEFAULT {
                quickthorn_api::IconSet::System
            } else {
                quickthorn_api::IconSet::Outline
            },
            toolbar_icon_set: Default::default(),
            folder_color: String::new(),
            native_app_icons: true,
            icon_pack: Default::default(),
            pinned_commands: Vec::new(),
            column_widths: None,
            auto_view: false,
            thumbnail_size: quickthorn_api::ThumbnailSize::Medium,
            thumbnail_cache_max_mb: THUMBNAIL_CACHE_DEFAULT_MB,
            default_column_set: quickthorn_api::ColumnSetId::Default,
        }
    }
}

/// Default and bounds for `ui.thumbnail_cache_max_mb`.
pub const THUMBNAIL_CACHE_DEFAULT_MB: u32 = 64;
const THUMBNAIL_CACHE_MIN_MB: u32 = 8;
const THUMBNAIL_CACHE_MAX_MB: u32 = 1024;

/// Parse `ui.thumbnail_size`, naming the choices on error.
pub fn parse_thumbnail_size(raw: &str) -> Result<quickthorn_api::ThumbnailSize, SettingsError> {
    use quickthorn_api::ThumbnailSize;
    match raw {
        "small" => Ok(ThumbnailSize::Small),
        "medium" => Ok(ThumbnailSize::Medium),
        "large" => Ok(ThumbnailSize::Large),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.thumbnail_size".to_owned(),
            value: other.to_owned(),
            expected: "small | medium | large".to_owned(),
        }),
    }
}

/// Parse a column set id (`ui.default_column_set`, `view.column_set`).
pub fn parse_column_set(raw: &str) -> Result<quickthorn_api::ColumnSetId, SettingsError> {
    use quickthorn_api::ColumnSetId;
    match raw {
        "default" => Ok(ColumnSetId::Default),
        "media" => Ok(ColumnSetId::Media),
        "permissions" => Ok(ColumnSetId::Permissions),
        "git" => Ok(ColumnSetId::Git),
        other => Err(SettingsError::InvalidChoice {
            key: "ui.default_column_set".to_owned(),
            value: other.to_owned(),
            expected: "default | media | permissions | git".to_owned(),
        }),
    }
}

/// Validate `ui.thumbnail_cache_max_mb` (`8..=1024`).
pub fn validate_thumbnail_cache_mb(value: i64) -> Result<u32, SettingsError> {
    let (min, max) = (
        i64::from(THUMBNAIL_CACHE_MIN_MB),
        i64::from(THUMBNAIL_CACHE_MAX_MB),
    );
    if !(min..=max).contains(&value) {
        return Err(SettingsError::InvalidRange {
            key: "ui.thumbnail_cache_max_mb".to_owned(),
            value,
            min,
            max,
        });
    }
    Ok(value as u32)
}

/// Keymap preset selection for `[keymap] preset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeymapPreset {
    /// Quickthorn's own default bindings.
    #[default]
    QuickthornDefault,
    /// Total-Commander-style bindings.
    VanillaTc,
}

impl KeymapPreset {
    /// TOML form of this preset.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::QuickthornDefault => "quickthorn-default",
            Self::VanillaTc => "vanilla-tc",
        }
    }

    /// Parse a preset string. Unknown values are rejected, naming
    /// `keymap.preset`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "quickthorn-default" => Ok(Self::QuickthornDefault),
            "vanilla-tc" => Ok(Self::VanillaTc),
            other => Err(SettingsError::InvalidChoice {
                key: "keymap.preset".to_owned(),
                value: other.to_owned(),
                expected: "quickthorn-default | vanilla-tc".to_owned(),
            }),
        }
    }
}

/// `[keymap]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeymapSettings {
    /// Which binding preset the keymap loader starts from; default
    /// `quickthorn-default`.
    pub preset: KeymapPreset,
    /// Filename type-to-jump gesture. Plain typing is the default.
    pub quick_search: quickthorn_api::QuickSearchMode,
}

/// Maximum number of per-extension F4 editor rules allowed in `[tools]`.
pub const MAX_EDITOR_RULES: usize = 64;
/// Maximum number of extensions allowed on a single F4 editor rule.
pub const MAX_EDITOR_RULE_EXTENSIONS: usize = 32;

/// One per-extension F4 editor rule under `[[tools.editor_rules]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorRule {
    /// Lowercase extensions without leading dots (e.g. `["rs", "toml"]`).
    pub extensions: Vec<String>,
    /// External editor executable path/name plus optional fixed arguments.
    pub editor: String,
}

/// Default maximum size of a file materialized for external editing.
pub use quickthorn_api::DEFAULT_REMOTE_EDIT_MAX_BYTES;

const REMOTE_EDIT_MAX_BYTES_KEY: &str = "tools.remote_edit_max_bytes";

/// Whether to ask before writing a remotely edited file back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteEditSyncMode {
    /// Ask for confirmation before writing back.
    #[default]
    Prompt,
    /// Write back automatically when the source has not changed.
    Auto,
}

impl RemoteEditSyncMode {
    /// TOML form of this mode.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Prompt => "prompt",
            Self::Auto => "auto",
        }
    }

    /// Parse a mode string, naming the setting when the value is invalid.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "prompt" => Ok(Self::Prompt),
            "auto" => Ok(Self::Auto),
            other => Err(SettingsError::InvalidChoice {
                key: "tools.remote_edit_sync_mode".to_owned(),
                value: other.to_owned(),
                expected: "prompt | auto".to_owned(),
            }),
        }
    }
}

/// `[tools]` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolsSettings {
    /// Shell executable path or name. Absent means automatic resolution.
    pub shell: Option<String>,
    /// External terminal executable path or name. Absent means automatic resolution.
    pub terminal: Option<String>,
    /// External editor executable path/name plus optional fixed arguments; empty
    /// means automatic resolution (`VISUAL`, `EDITOR`, then the supported
    /// platform default). Never shell-parsed.
    pub editor: String,
    /// Ordered per-extension overrides evaluated before `editor`.
    pub editor_rules: Vec<EditorRule>,
    /// Optional arguments for opening a file at a known line.
    pub editor_line_args: Option<Vec<String>>,
    /// Launch the resolved F4 external editor automatically after `file.create`
    /// publishes cleanly; default `false`.
    pub open_created_file_in_editor: bool,
    /// When to ask before writing a remote or archive edit back; default `prompt`.
    pub remote_edit_sync_mode: RemoteEditSyncMode,
    /// Largest file allowed for remote or archive editing, in bytes; default 64 MiB.
    pub remote_edit_max_bytes: u64,
}

impl Default for ToolsSettings {
    fn default() -> Self {
        Self {
            shell: None,
            terminal: None,
            editor: String::new(),
            editor_rules: Vec::new(),
            editor_line_args: None,
            open_created_file_in_editor: false,
            remote_edit_sync_mode: RemoteEditSyncMode::default(),
            remote_edit_max_bytes: DEFAULT_REMOTE_EDIT_MAX_BYTES,
        }
    }
}

/// Default file-viewer mode for `[viewer] default_mode`.
///
/// Deliberately narrower than [`crate::viewer::ViewerMode`]: that type also
/// has an `Image` variant, but image is a detection outcome per file, not
/// something a user sensibly defaults every file to — so it is not part of
/// this settable set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewerDefaultMode {
    /// Detect text vs. binary/image per file.
    #[default]
    Auto,
    /// Always open as text.
    Text,
    /// Always open as hex.
    Hex,
}

impl ViewerDefaultMode {
    /// TOML form of this mode.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Text => "text",
            Self::Hex => "hex",
        }
    }

    /// Parse a default-mode string. Unknown values (including `"image"`,
    /// deliberately excluded from this set) are rejected, naming
    /// `viewer.default_mode`.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "auto" => Ok(Self::Auto),
            "text" => Ok(Self::Text),
            "hex" => Ok(Self::Hex),
            other => Err(SettingsError::InvalidChoice {
                key: "viewer.default_mode".to_owned(),
                value: other.to_owned(),
                expected: "auto | text | hex".to_owned(),
            }),
        }
    }
}

/// `[viewer]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ViewerSettings {
    /// Mode a newly opened file starts in; default `auto`.
    pub default_mode: ViewerDefaultMode,
    /// Whether the modal F3 viewer wraps lines; default `false`.
    pub wrap_f3: bool,
    /// Whether quick view wraps lines; default `false`.
    pub wrap_quick_view: bool,
    /// Whether the modal F3 viewer opens maximized; default `false`.
    pub maximized_f3: bool,
}

/// TOML form of a panel sort key. `quickthorn_api::SortKey` has no serde-facing
/// string form of its own (its wire form is the plain-enum variant name,
/// `"Name"`/`"Ext"`/…) — the settings file uses lowercase keys, matching
/// every other enumerated field in this schema.
pub(crate) fn parse_sort_key(raw: &str) -> Result<quickthorn_api::SortKey, SettingsError> {
    match raw {
        "name" => Ok(quickthorn_api::SortKey::Name),
        "ext" => Ok(quickthorn_api::SortKey::Ext),
        "size" => Ok(quickthorn_api::SortKey::Size),
        "mtime" => Ok(quickthorn_api::SortKey::Mtime),
        other => Err(SettingsError::InvalidChoice {
            key: "panel.sort_key".to_owned(),
            value: other.to_owned(),
            expected: "name | ext | size | mtime".to_owned(),
        }),
    }
}

fn sort_key_as_str(key: quickthorn_api::SortKey) -> &'static str {
    match key {
        quickthorn_api::SortKey::Name => "name",
        quickthorn_api::SortKey::Ext => "ext",
        quickthorn_api::SortKey::Size => "size",
        quickthorn_api::SortKey::Mtime => "mtime",
    }
}

/// TOML form of a panel sort direction — see [`parse_sort_key`].
pub(crate) fn parse_sort_direction(
    raw: &str,
) -> Result<quickthorn_api::SortDirection, SettingsError> {
    match raw {
        "asc" => Ok(quickthorn_api::SortDirection::Asc),
        "desc" => Ok(quickthorn_api::SortDirection::Desc),
        other => Err(SettingsError::InvalidChoice {
            key: "panel.sort_direction".to_owned(),
            value: other.to_owned(),
            expected: "asc | desc".to_owned(),
        }),
    }
}

fn sort_direction_as_str(direction: quickthorn_api::SortDirection) -> &'static str {
    match direction {
        quickthorn_api::SortDirection::Asc => "asc",
        quickthorn_api::SortDirection::Desc => "desc",
    }
}

/// `[panel]` section.
///
/// `sort_key`/`sort_direction` reuse `quickthorn_api`'s wire-level `SortKey`/
/// `SortDirection` (not `crate::listing`'s engine-internal ones) —
/// `crate::command::args::SortArgs` already crosses the same command-layer
/// boundary with the `quickthorn_api` pair, and this schema's fields cross the
/// same wire boundary in task 1.3, so reusing it avoids introducing a third
/// parallel sort enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelSettings {
    /// Show dotfiles/hidden entries; default `false`.
    pub show_hidden: bool,
    /// Active sort key; default matches `crate::listing::ListingTable`'s
    /// own default (`Name`) so introducing this setting doesn't silently
    /// change current behavior for a file that predates it.
    pub sort_key: quickthorn_api::SortKey,
    /// Active sort direction; default matches `ListingTable`'s own default
    /// (`Asc`) — see [`Self::sort_key`].
    pub sort_direction: quickthorn_api::SortDirection,
}

impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            show_hidden: false,
            sort_key: quickthorn_api::SortKey::Name,
            sort_direction: quickthorn_api::SortDirection::Asc,
        }
    }
}

/// `[safety]` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetySettings {
    /// Ask for confirmation before a permanent (non-trash) delete; default
    /// `true` — safety prompts default on, not off.
    pub confirm_permanent_delete: bool,
    /// Ask for confirmation before `file.trash`; default `true` — same
    /// safety-defaults-on reasoning as [`Self::confirm_permanent_delete`],
    /// governed independently (os-trash spec: "Trash confirmation is
    /// governed separately").
    pub confirm_trash: bool,
    /// Allow a reviewed administrator retry after a refused local change.
    pub offer_elevated_retry: bool,
}

impl Default for SafetySettings {
    fn default() -> Self {
        Self {
            confirm_permanent_delete: true,
            confirm_trash: true,
            offer_elevated_retry: true,
        }
    }
}

/// Resolved `folder_suggestions`: an absent key uses `default_when_absent`.
///
/// Production passes [`crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS`]. A
/// stored `Some(false)` stays false when that default later becomes true.
pub fn resolve_folder_suggestions(stored: Option<bool>, default_when_absent: bool) -> bool {
    stored.unwrap_or(default_when_absent)
}

/// `[navigation]` section.
///
/// `folder_suggestions` is `None` until the user sets it, so a later change
/// of the compiled default still applies. The other suggestion fields are
/// stored as their resolved values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationSettings {
    pub record_recent_folders: bool,
    pub folder_suggestions: Option<bool>,
    pub suggest_network_folders: bool,
    pub suggest_removable_folders: bool,
    pub suggestion_exclusions: Vec<String>,
    /// Local `.quickthorn/places.toml` discovery. An absent stored key stays enabled.
    pub project_places: bool,
}

impl Default for NavigationSettings {
    fn default() -> Self {
        Self {
            record_recent_folders: true,
            folder_suggestions: None,
            suggest_network_folders: false,
            suggest_removable_folders: false,
            suggestion_exclusions: Vec::new(),
            project_places: true,
        }
    }
}

impl NavigationSettings {
    /// `record_recent_folders && folder_suggestions`, with `folder_suggestions`
    /// filled in by [`resolve_folder_suggestions`].
    pub fn suggestions_effective(&self, default_when_absent: bool) -> bool {
        self.record_recent_folders
            && resolve_folder_suggestions(self.folder_suggestions, default_when_absent)
    }

    /// Wire snapshot. `folder_suggestions` uses the compiled default.
    pub fn snapshot(&self) -> quickthorn_api::NavigationSettingsSnapshot {
        quickthorn_api::NavigationSettingsSnapshot {
            record_recent_folders: self.record_recent_folders,
            folder_suggestions: resolve_folder_suggestions(
                self.folder_suggestions,
                crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS,
            ),
            suggest_network_folders: self.suggest_network_folders,
            suggest_removable_folders: self.suggest_removable_folders,
            suggestion_exclusions: self.suggestion_exclusions.clone(),
            project_places: self.project_places,
        }
    }
}

/// Default method for Find name searches on local drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UseSystemIndex {
    /// Search folders by default.
    Off,
    /// Use the system index for eligible searches where it covers the root.
    #[default]
    Auto,
}

impl UseSystemIndex {
    /// TOML form of this choice.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
        }
    }

    /// Validate the stored default. Requiring an index is a per-search choice.
    pub fn parse(raw: &str) -> Result<Self, SettingsError> {
        match raw {
            "off" => Ok(Self::Off),
            "auto" => Ok(Self::Auto),
            other => Err(Self::invalid_choice(other.to_owned())),
        }
    }

    fn invalid_choice(value: String) -> SettingsError {
        SettingsError::InvalidChoice {
            key: "find.use_system_index".to_owned(),
            value,
            expected: "off | auto".to_owned(),
        }
    }
}

/// `[find]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FindSettings {
    /// Record each successfully submitted `find.start` in the
    /// recent-searches history beside the saved-search store; default
    /// `false` — criteria can hold private content text, so history is
    /// opt-in. Turning it off through `Command::UpdateSettings` clears the
    /// history.
    pub record_recent_searches: bool,
    /// Whether eligible name searches use the system index by default.
    pub use_system_index: UseSystemIndex,
}

pub(crate) fn parse_archive_password_retention(
    raw: &str,
) -> Result<quickthorn_api::ArchivePasswordRetention, SettingsError> {
    use quickthorn_api::ArchivePasswordRetention::{UntilExit, WhileOpen};
    [WhileOpen, UntilExit]
        .into_iter()
        .find(|choice| choice.as_str() == raw)
        .ok_or_else(|| SettingsError::InvalidChoice {
            key: "archive.remember_passwords".to_owned(),
            value: raw.to_owned(),
            expected: "while_open or until_exit".to_owned(),
        })
}

pub(crate) fn parse_performance_write_mode(
    raw: &str,
) -> Result<quickthorn_api::WriteMode, SettingsError> {
    use quickthorn_api::WriteMode::{Fast, Safe};
    [Safe, Fast]
        .into_iter()
        .find(|choice| choice.as_str() == raw)
        .ok_or_else(|| SettingsError::InvalidChoice {
            key: "performance.write_mode".to_owned(),
            value: raw.to_owned(),
            expected: "safe or fast".to_owned(),
        })
}

pub(crate) fn parse_clipboard_clear_after(
    raw: &str,
) -> Result<quickthorn_api::ClipboardClearAfter, SettingsError> {
    quickthorn_api::ClipboardClearAfter::ALL
        .into_iter()
        .find(|choice| choice.as_str() == raw)
        .ok_or_else(|| SettingsError::InvalidChoice {
            key: "clipboard.clear_after".to_owned(),
            value: raw.to_owned(),
            expected: "off, 30s, 1m or 5m".to_owned(),
        })
}

/// Typed user settings (schema v1). `version` is a schema constant
/// ([`SCHEMA_VERSION`]), not runtime state: saving always writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// How long archive passwords stay in session memory.
    pub archive: quickthorn_api::ArchiveSettings,
    /// `[performance]` speed-vs-reliability choices (ADR-0197).
    pub performance: quickthorn_api::PerformanceSettings,
    /// `[clipboard]` privacy choices for what the desktop app copies.
    pub clipboard: quickthorn_api::ClipboardSettings,
    /// `[updates]` news about new versions.
    pub updates: quickthorn_api::UpdatesSettings,
    /// Copy and move defaults.
    pub transfer: TransferSettings,
    /// Independently enabled version control integrations.
    pub vcs: VcsSettings,
    /// `[favorites]` section. Machine-local health recording defaults on.
    pub favorites: FavoritesSettings,
    /// `[navigation]` section. Activity is session-only and defaults on.
    pub navigation: NavigationSettings,
    /// `[ui]` section.
    pub ui: UiSettings,
    /// `[keymap]` section.
    pub keymap: KeymapSettings,
    /// `[tools]` section.
    pub tools: ToolsSettings,
    /// `[viewer]` section.
    pub viewer: ViewerSettings,
    /// `[panel]` section.
    pub panel: PanelSettings,
    /// `[safety]` section.
    pub safety: SafetySettings,
    /// `[find]` section.
    pub find: FindSettings,
    /// Limits for finished operations in History.
    pub history: HistorySettings,
    /// `[ops]` section: undo stack limits.
    pub ops: OpsSettings,
}

/// Most undo steps `ops.undo_max_steps` accepts. Every step stays in the
/// queue journal and in the stack summary frontends read, so the stack stays
/// a short list of recent work rather than a second History.
pub const UNDO_MAX_STEPS_LIMIT: u32 = 1_000;
/// Most MiB `ops.undo_backup_max_mb` accepts: 1 TiB. Any accepted value
/// times 1 MiB fits in the engine's `u64` byte budget.
pub const UNDO_BACKUP_MAX_MB_LIMIT: u32 = 1_048_576;
const MIB: u64 = 1024 * 1024;

/// Undo stack limits. Lowering either drops the oldest undo steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OpsSettings {
    /// Most undo steps kept, `1..=UNDO_MAX_STEPS_LIMIT`.
    pub undo_max_steps: u32,
    /// Most MiB of journal-owned overwrite backups undo keeps,
    /// `1..=UNDO_BACKUP_MAX_MB_LIMIT`.
    pub undo_backup_max_mb: u32,
}

impl Default for OpsSettings {
    fn default() -> Self {
        let defaults = quickthorn_api::OpsSettingsSnapshot::default();
        Self {
            undo_max_steps: defaults.undo_max_steps,
            undo_backup_max_mb: defaults.undo_backup_max_mb,
        }
    }
}

impl OpsSettings {
    /// Check both limits and convert them to the engine's limits.
    pub fn undo_limits(self) -> Result<quickthorn_ops::UndoLimits, SettingsError> {
        let steps = ops_limit(
            "ops.undo_max_steps",
            self.undo_max_steps.into(),
            UNDO_MAX_STEPS_LIMIT,
        )?;
        let megabytes = ops_limit(
            "ops.undo_backup_max_mb",
            self.undo_backup_max_mb.into(),
            UNDO_BACKUP_MAX_MB_LIMIT,
        )?;
        let steps = usize::try_from(steps)
            .ok()
            .and_then(std::num::NonZeroUsize::new)
            .unwrap_or(std::num::NonZeroUsize::MIN);
        Ok(quickthorn_ops::UndoLimits::new(
            steps,
            u64::from(megabytes) * MIB,
        ))
    }
}

/// Accept `value` for the `[ops]` key when it lies in `1..=max`.
fn ops_limit(key: &str, value: i64, max: u32) -> Result<u32, SettingsError> {
    u32::try_from(value)
        .ok()
        .filter(|value| (1..=max).contains(value))
        .ok_or_else(|| SettingsError::InvalidRange {
            key: key.to_owned(),
            value,
            min: 1,
            max: max.into(),
        })
}

/// History retention preferences. A zero day limit keeps jobs of any age.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct HistorySettings {
    pub keep_days: u32,
    pub keep_jobs: u32,
}

impl Default for HistorySettings {
    fn default() -> Self {
        let defaults = quickthorn_api::HistorySettingsSnapshot::default();
        Self {
            keep_days: defaults.keep_days,
            keep_jobs: defaults.keep_jobs,
        }
    }
}

impl HistorySettings {
    /// Check the settings and translate zero days to no age limit.
    pub fn retention_policy(self) -> Result<quickthorn_ops::RetentionPolicy, SettingsError> {
        quickthorn_ops::RetentionPolicy::new(
            self.keep_jobs,
            (self.keep_days != 0).then_some(self.keep_days),
        )
        .map_err(|error| match error {
            quickthorn_ops::RetentionPolicyError::KeepDays(days) => {
                history_days_error(i64::from(days))
            }
            quickthorn_ops::RetentionPolicyError::KeepJobs(jobs) => {
                history_jobs_error(i64::from(jobs))
            }
        })
    }
}

fn history_days_error(value: i64) -> SettingsError {
    SettingsError::InvalidRange {
        key: "history.keep_days".to_owned(),
        value,
        min: 0,
        max: 3_650,
    }
}

fn history_jobs_error(value: i64) -> SettingsError {
    SettingsError::InvalidRange {
        key: "history.keep_jobs".to_owned(),
        value,
        min: 10,
        max: 100_000,
    }
}

/// Defaults for new copies and moves, and the shared live byte limit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct TransferSettings {
    pub verify: bool,
    pub speed_limit: Option<u64>,
}

/// Validate a transfer setting using the same inclusive range as the engine.
pub fn validate_transfer_speed_limit(limit: Option<u64>) -> Result<(), SettingsError> {
    quickthorn_ops::validate_transfer_speed_limit(limit).map_err(|_| {
        invalid_transfer_speed_limit(limit.map_or_else(|| "off".into(), |rate| rate.to_string()))
    })
}

fn invalid_transfer_speed_limit(value: String) -> SettingsError {
    SettingsError::InvalidChoice {
        key: "transfer.speed_limit".into(),
        value,
        expected: "off or 64 KiB/s to 100 GiB/s in bytes per second".into(),
    }
}

/// Version control preferences. Missing entries use the provider's default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VcsSettings {
    pub git: bool,
    #[serde(default)]
    pub git_dim_ignored: bool,
    #[serde(default)]
    pub badge_position: quickthorn_api::VcsBadgePosition,
    pub svn: bool,
    #[serde(default = "vcs_quick_actions_default")]
    pub quick_actions: bool,
}

fn vcs_quick_actions_default() -> bool {
    true
}

impl Default for VcsSettings {
    fn default() -> Self {
        Self {
            git: false,
            git_dim_ignored: false,
            badge_position: quickthorn_api::VcsBadgePosition::default(),
            svn: false,
            quick_actions: true,
        }
    }
}

/// Favorite health preference; identity capture is independent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FavoritesSettings {
    #[serde(default = "record_health_default")]
    pub record_health: bool,
}
fn record_health_default() -> bool {
    true
}
impl Default for FavoritesSettings {
    fn default() -> Self {
        Self {
            record_health: true,
        }
    }
}

#[derive(Debug, Clone)]
struct CachedSettings {
    /// `None` when the file did not exist (`NotFound`), or `Some((mtime, len))`
    /// when loaded from disk.
    stamp: Option<(Option<std::time::SystemTime>, u64)>,
    settings: Settings,
}

/// Durable TOML store for [`Settings`].
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
    cache: std::sync::Arc<std::sync::Mutex<Option<CachedSettings>>>,
}

/// Default on-disk path: `<data_dir>/settings.toml`.
pub fn default_path() -> Result<PathBuf, SettingsError> {
    let dir = quickthorn_platform::paths::data_dir().map_err(|e| SettingsError::Io {
        path: "<platform data dir>".to_owned(),
        reason: e.to_string(),
    })?;
    Ok(dir.join("settings.toml"))
}

impl SettingsStore {
    /// Store backed by an injectable path (tests, custom locations).
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            cache: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Store at [`default_path`].
    pub fn open_default() -> Result<Self, SettingsError> {
        Ok(Self::at(default_path()?))
    }

    /// Path this store reads and writes.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load the saved policy for a host opening its queue journal.
    pub fn load_history_retention(&self) -> Result<quickthorn_ops::RetentionPolicy, SettingsError> {
        self.load()?.history.retention_policy()
    }

    /// Load the saved undo stack limits for a host opening its engine.
    pub fn load_undo_limits(&self) -> Result<quickthorn_ops::UndoLimits, SettingsError> {
        self.load()?.ops.undo_limits()
    }

    /// Load settings. A missing file yields [`Settings::default`]; a
    /// malformed or wrong-version file fails fast.
    pub fn load(&self) -> Result<Settings, SettingsError> {
        let current_stamp = match std::fs::metadata(&self.path) {
            Ok(meta) => Some((meta.modified().ok(), meta.len())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(SettingsError::Io {
                    path: self.path.display().to_string(),
                    reason: e.to_string(),
                });
            }
        };
        {
            let guard = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(cached) = guard.as_ref() {
                let stamp_usable = current_stamp
                    .as_ref()
                    .is_none_or(|(mtime, _)| mtime.is_some());
                if stamp_usable && cached.stamp == current_stamp {
                    return Ok(cached.settings.clone());
                }
            }
        }
        let parsed = if current_stamp.is_none() {
            Settings::default()
        } else {
            let raw = match std::fs::read_to_string(&self.path) {
                Ok(raw) => raw,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let defaults = Settings::default();
                    let mut guard = self
                        .cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *guard = Some(CachedSettings {
                        stamp: None,
                        settings: defaults.clone(),
                    });
                    return Ok(defaults);
                }
                Err(e) => {
                    return Err(SettingsError::Io {
                        path: self.path.display().to_string(),
                        reason: e.to_string(),
                    });
                }
            };
            parse_settings_toml(&self.path, &raw)?
        };
        let mut guard = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(CachedSettings {
            stamp: current_stamp,
            settings: parsed.clone(),
        });
        Ok(parsed)
    }

    /// Persist settings atomically: write a temp file next to the target,
    /// then rename it over. A crash mid-save leaves the old complete file
    /// or the new one, never a partial.
    pub fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        validate_icon_options(
            settings.ui.file_icon_set,
            settings.ui.toolbar_icon_set,
            &settings.ui.folder_color,
            &settings.ui.icon_pack,
        )?;
        parse_accent(&settings.ui.accent)?;
        parse_date_format(&settings.ui.date_format)?;
        settings.history.retention_policy()?;
        settings.ops.undo_limits()?;
        validate_transfer_speed_limit(settings.transfer.speed_limit)?;
        let tools = to_raw_tools_settings(&settings.tools)?;
        validate_suggestion_exclusions(&settings.navigation.suggestion_exclusions)?;
        validate_pane_split_percent(i64::from(settings.ui.pane_split_percent))?;
        validate_selection_opacity(i64::from(settings.ui.selection_opacity))?;
        if let Some(widths) = settings.ui.column_widths {
            validate_column_widths(
                i64::from(widths.ext),
                i64::from(widths.size),
                i64::from(widths.modified),
            )?;
        }

        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| SettingsError::Io {
                    path: parent.display().to_string(),
                    reason: e.to_string(),
                })?;
            }
        }

        let doc = RawSettingsDocOut {
            archive: settings.archive,
            performance: settings.performance,
            clipboard: settings.clipboard,
            updates: settings.updates,
            history: settings.history,
            ops: settings.ops,
            transfer: settings.transfer,
            vcs: &settings.vcs,
            favorites: settings.favorites.clone(),
            version: SCHEMA_VERSION,
            ui: RawUiSettingsOut {
                theme: settings.ui.theme.as_str(),
                first_run_seen: settings.ui.first_run_seen,
                pane_split_percent: settings.ui.pane_split_percent,
                fn_bar_hidden: settings.ui.fn_bar_hidden,
                command_dock: settings.ui.command_dock,
                density: settings.ui.density.as_str(),
                folder_tree: settings.ui.folder_tree.as_str(),
                context_menu: settings.ui.context_menu.as_str(),
                mouse_back_button: settings.ui.mouse_back_button.as_str(),
                right_click_selects: settings.ui.right_click_selects,
                exact_sizes: settings.ui.exact_sizes,
                date_format: &settings.ui.date_format,
                time_format: settings.ui.time_format.as_str(),
                folder_brackets: settings.ui.folder_brackets,
                confirm_drop: settings.ui.confirm_drop,
                keep_marks: settings.ui.keep_marks,
                rename_selects_extension: settings.ui.rename_selects_extension,
                icon_size: settings.ui.icon_size.as_str(),
                cursor_style: settings.ui.cursor_style.as_str(),
                selection_style: settings.ui.selection_style.as_str(),
                selection_opacity: settings.ui.selection_opacity,
                row_hover: settings.ui.row_hover,
                row_hover_color: settings.ui.row_hover_color.as_str(),
                background: settings.ui.background.as_str(),
                accent: &settings.ui.accent,
                system_dark_theme: settings.ui.system_dark_theme.as_str(),
                file_icon_set: settings.ui.file_icon_set.as_str(),
                toolbar_icon_set: settings.ui.toolbar_icon_set.as_str(),
                folder_color: &settings.ui.folder_color,
                native_app_icons: settings.ui.native_app_icons,
                icon_pack: &settings.ui.icon_pack,
                pinned_commands: &settings.ui.pinned_commands,
                auto_view: settings.ui.auto_view,
                thumbnail_size: settings.ui.thumbnail_size.as_str(),
                thumbnail_cache_max_mb: settings.ui.thumbnail_cache_max_mb,
                default_column_set: settings.ui.default_column_set.as_str(),
                column_widths: settings.ui.column_widths,
            },
            keymap: RawKeymapSettingsOut {
                preset: settings.keymap.preset.as_str(),
                quick_search: settings.keymap.quick_search,
            },
            tools,
            viewer: RawViewerSettingsOut {
                default_mode: settings.viewer.default_mode.as_str(),
                wrap_f3: settings.viewer.wrap_f3,
                wrap_quick_view: settings.viewer.wrap_quick_view,
                maximized_f3: settings.viewer.maximized_f3,
            },
            panel: RawPanelSettingsOut {
                show_hidden: settings.panel.show_hidden,
                sort_key: sort_key_as_str(settings.panel.sort_key),
                sort_direction: sort_direction_as_str(settings.panel.sort_direction),
            },
            safety: RawSafetySettingsOut {
                confirm_permanent_delete: settings.safety.confirm_permanent_delete,
                confirm_trash: settings.safety.confirm_trash,
                offer_elevated_retry: settings.safety.offer_elevated_retry,
            },
            find: RawFindSettingsOut {
                record_recent_searches: settings.find.record_recent_searches,
                use_system_index: settings.find.use_system_index.as_str(),
            },
            navigation: RawNavigationSettingsOut {
                record_recent_folders: settings.navigation.record_recent_folders,
                project_places: settings.navigation.project_places,
                folder_suggestions: settings.navigation.folder_suggestions,
                suggest_network_folders: settings.navigation.suggest_network_folders,
                suggest_removable_folders: settings.navigation.suggest_removable_folders,
                suggestion_exclusions: &settings.navigation.suggestion_exclusions,
            },
        };
        let body = toml::to_string_pretty(&doc).map_err(|e| SettingsError::Syntax {
            path: self.path.display().to_string(),
            reason: e.to_string(),
        })?;

        let tmp = self.temp_path();
        std::fs::write(&tmp, body).map_err(|e| SettingsError::Io {
            path: tmp.display().to_string(),
            reason: e.to_string(),
        })?;
        std::fs::rename(&tmp, &self.path).map_err(|e| SettingsError::Io {
            path: self.path.display().to_string(),
            reason: e.to_string(),
        })?;
        // Invalidate cached parse so the next load sees the freshly saved file
        // even on coarse-mtime filesystems.
        let mut guard = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = None;
        Ok(())
    }

    /// Parse `source` and save it only when it is valid. A refusal leaves the
    /// current file bytes untouched.
    pub fn save_source(&self, source: &str) -> Result<(), SettingsError> {
        let settings = parse_settings_toml(&self.path, source)?;
        self.save(&settings)
    }

    /// Temp sibling the atomic save writes before renaming over the target.
    fn temp_path(&self) -> PathBuf {
        let mut name = self
            .path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(".tmp");
        self.path.with_file_name(name)
    }
}

#[derive(Debug, Deserialize)]
struct RawSettingsDoc {
    #[serde(default)]
    archive: RawArchiveSettings,
    #[serde(default)]
    performance: RawPerformanceSettings,
    #[serde(default)]
    clipboard: RawClipboardSettings,
    #[serde(default)]
    updates: quickthorn_api::UpdatesSettings,
    #[serde(default)]
    transfer: RawTransferSettings,
    #[serde(default)]
    vcs: VcsSettings,
    #[serde(default)]
    favorites: FavoritesSettings,
    #[serde(default = "default_version")]
    version: u64,
    #[serde(default)]
    ui: RawUiSettings,
    #[serde(default)]
    keymap: RawKeymapSettings,
    #[serde(default)]
    tools: RawToolsSettings,
    #[serde(default)]
    viewer: RawViewerSettings,
    #[serde(default)]
    panel: RawPanelSettings,
    #[serde(default)]
    safety: RawSafetySettings,
    #[serde(default)]
    find: RawFindSettings,
    #[serde(default)]
    navigation: RawNavigationSettings,
    #[serde(default)]
    history: RawHistorySettings,
    #[serde(default)]
    ops: RawOpsSettings,
}

#[derive(Debug, Default, Deserialize)]
struct RawOpsSettings {
    undo_max_steps: Option<i64>,
    undo_backup_max_mb: Option<i64>,
}

impl TryFrom<RawOpsSettings> for OpsSettings {
    type Error = SettingsError;

    fn try_from(raw: RawOpsSettings) -> Result<Self, Self::Error> {
        let defaults = Self::default();
        Ok(Self {
            undo_max_steps: ops_limit(
                "ops.undo_max_steps",
                raw.undo_max_steps.unwrap_or(defaults.undo_max_steps.into()),
                UNDO_MAX_STEPS_LIMIT,
            )?,
            undo_backup_max_mb: ops_limit(
                "ops.undo_backup_max_mb",
                raw.undo_backup_max_mb
                    .unwrap_or(defaults.undo_backup_max_mb.into()),
                UNDO_BACKUP_MAX_MB_LIMIT,
            )?,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawHistorySettings {
    keep_days: Option<i64>,
    keep_jobs: Option<i64>,
}

impl TryFrom<RawHistorySettings> for HistorySettings {
    type Error = SettingsError;

    fn try_from(raw: RawHistorySettings) -> Result<Self, Self::Error> {
        let defaults = Self::default();
        let days = raw.keep_days.unwrap_or(i64::from(defaults.keep_days));
        let jobs = raw.keep_jobs.unwrap_or(i64::from(defaults.keep_jobs));
        let settings = Self {
            keep_days: u32::try_from(days).map_err(|_| history_days_error(days))?,
            keep_jobs: u32::try_from(jobs).map_err(|_| history_jobs_error(jobs))?,
        };
        settings.retention_policy()?;
        Ok(settings)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawTransferSettings {
    verify: bool,
    speed_limit: Option<i64>,
}

fn default_version() -> u64 {
    u64::from(SCHEMA_VERSION)
}

#[derive(Debug, Default, Deserialize)]
struct RawUiSettings {
    folder_tree: Option<toml::Value>,
    context_menu: Option<toml::Value>,
    mouse_back_button: Option<toml::Value>,
    right_click_selects: Option<bool>,
    exact_sizes: Option<bool>,
    #[serde(default)]
    date_format: Option<toml::Value>,
    #[serde(default)]
    time_format: Option<toml::Value>,
    folder_brackets: Option<bool>,
    confirm_drop: Option<bool>,
    keep_marks: Option<bool>,
    rename_selects_extension: Option<bool>,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    first_run_seen: Option<bool>,
    #[serde(default)]
    pane_split_percent: Option<i64>,
    #[serde(default)]
    fn_bar_hidden: Option<bool>,
    command_dock: Option<bool>,
    #[serde(default)]
    density: Option<String>,
    #[serde(default)]
    icon_size: Option<String>,
    #[serde(default)]
    cursor_style: Option<String>,
    #[serde(default)]
    selection_style: Option<String>,
    #[serde(default)]
    selection_opacity: Option<i64>,
    #[serde(default)]
    row_hover: Option<bool>,
    #[serde(default)]
    row_hover_color: Option<toml::Value>,
    #[serde(default)]
    background: Option<toml::Value>,
    #[serde(default)]
    accent: Option<toml::Value>,
    #[serde(default)]
    system_dark_theme: Option<toml::Value>,
    #[serde(default)]
    file_icon_set: Option<String>,
    #[serde(default)]
    toolbar_icon_set: Option<String>,
    #[serde(default)]
    folder_color: String,
    #[serde(default)]
    native_app_icons: Option<bool>,
    #[serde(default)]
    icon_pack: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pinned_commands: Option<Vec<String>>,
    #[serde(default)]
    column_widths: Option<RawColumnWidths>,
    #[serde(default)]
    auto_view: Option<bool>,
    #[serde(default)]
    thumbnail_size: Option<String>,
    #[serde(default)]
    thumbnail_cache_max_mb: Option<i64>,
    #[serde(default)]
    default_column_set: Option<String>,
}

/// `[ui.column_widths]` as read: signed so an out-of-range hand edit earns
/// a typed range refusal naming the column rather than a parse error.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColumnWidths {
    ext: i64,
    size: i64,
    modified: i64,
}

#[derive(Debug, Default, Deserialize)]
struct RawKeymapSettings {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    quick_search: Option<quickthorn_api::QuickSearchMode>,
}

#[derive(Debug, Default, Deserialize)]
struct RawEditorRule {
    #[serde(default)]
    extensions: Vec<String>,
    #[serde(default)]
    editor: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawToolsSettings {
    shell: Option<String>,
    terminal: Option<String>,
    #[serde(default)]
    editor: Option<String>,
    #[serde(default)]
    editor_rules: Vec<RawEditorRule>,
    editor_line_args: Option<Vec<String>>,
    #[serde(default)]
    open_created_file_in_editor: Option<bool>,
    remote_edit_sync_mode: Option<String>,
    remote_edit_max_bytes: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
struct RawViewerSettings {
    #[serde(default)]
    default_mode: Option<String>,
    #[serde(default)]
    wrap_f3: Option<bool>,
    #[serde(default)]
    wrap_quick_view: Option<bool>,
    #[serde(default)]
    maximized_f3: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPanelSettings {
    #[serde(default)]
    show_hidden: Option<bool>,
    #[serde(default)]
    sort_key: Option<String>,
    #[serde(default)]
    sort_direction: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RawSafetySettings {
    #[serde(default)]
    confirm_permanent_delete: Option<bool>,
    #[serde(default)]
    confirm_trash: Option<bool>,
    #[serde(default)]
    offer_elevated_retry: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawFindSettings {
    #[serde(default)]
    record_recent_searches: Option<bool>,
    use_system_index: Option<toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNavigationSettings {
    #[serde(default)]
    record_recent_folders: Option<bool>,
    #[serde(default)]
    folder_suggestions: Option<bool>,
    #[serde(default)]
    suggest_network_folders: Option<bool>,
    #[serde(default)]
    suggest_removable_folders: Option<bool>,
    #[serde(default)]
    suggestion_exclusions: Option<Vec<String>>,
    #[serde(default)]
    project_places: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawArchiveSettings {
    remember_passwords: Option<toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
struct RawPerformanceSettings {
    write_mode: Option<toml::Value>,
    ntfs_mft_scan: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct RawClipboardSettings {
    clear_after: Option<toml::Value>,
    #[serde(default)]
    skip_history: bool,
}

/// Serialization writes every field — the file is meant to be hand-edited,
/// so defaults are spelled out, never omitted.
#[derive(Debug, Serialize)]
struct RawSettingsDocOut<'a> {
    archive: quickthorn_api::ArchiveSettings,
    performance: quickthorn_api::PerformanceSettings,
    clipboard: quickthorn_api::ClipboardSettings,
    updates: quickthorn_api::UpdatesSettings,
    #[serde(skip_serializing_if = "transfer_settings_are_default")]
    transfer: TransferSettings,
    vcs: &'a VcsSettings,
    favorites: FavoritesSettings,
    version: u32,
    ui: RawUiSettingsOut<'a>,
    keymap: RawKeymapSettingsOut<'a>,
    tools: RawToolsSettingsOut<'a>,
    viewer: RawViewerSettingsOut<'a>,
    panel: RawPanelSettingsOut<'a>,
    safety: RawSafetySettingsOut,
    find: RawFindSettingsOut,
    navigation: RawNavigationSettingsOut<'a>,
    history: HistorySettings,
    ops: OpsSettings,
}

fn transfer_settings_are_default(settings: &TransferSettings) -> bool {
    *settings == TransferSettings::default()
}

#[derive(Debug, Serialize)]
struct RawNavigationSettingsOut<'a> {
    record_recent_folders: bool,
    project_places: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_suggestions: Option<bool>,
    suggest_network_folders: bool,
    suggest_removable_folders: bool,
    suggestion_exclusions: &'a [String],
}

#[derive(Debug, Serialize)]
struct RawUiSettingsOut<'a> {
    folder_tree: &'a str,
    context_menu: &'a str,
    mouse_back_button: &'a str,
    right_click_selects: bool,
    exact_sizes: bool,
    date_format: &'a str,
    time_format: &'a str,
    folder_brackets: bool,
    confirm_drop: bool,
    keep_marks: bool,
    rename_selects_extension: bool,
    theme: &'a str,
    first_run_seen: bool,
    pane_split_percent: u8,
    fn_bar_hidden: bool,
    command_dock: bool,
    density: &'a str,
    icon_size: &'a str,
    cursor_style: &'a str,
    selection_style: &'a str,
    selection_opacity: u8,
    row_hover: bool,
    row_hover_color: &'a str,
    background: &'a str,
    accent: &'a str,
    system_dark_theme: &'a str,
    file_icon_set: &'a str,
    toolbar_icon_set: &'a str,
    folder_color: &'a str,
    native_app_icons: bool,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    icon_pack: &'a std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pinned_commands: &'a Vec<String>,
    auto_view: bool,
    thumbnail_size: &'a str,
    thumbnail_cache_max_mb: u32,
    default_column_set: &'a str,
    /// Last: a nested `[ui.column_widths]` table must follow the scalars.
    #[serde(skip_serializing_if = "Option::is_none")]
    column_widths: Option<quickthorn_api::ColumnWidths>,
}

#[derive(Debug, Serialize)]
struct RawKeymapSettingsOut<'a> {
    preset: &'a str,
    quick_search: quickthorn_api::QuickSearchMode,
}

#[derive(Debug, Serialize)]
struct RawToolsSettingsOut<'a> {
    shell: &'a str,
    terminal: &'a str,
    editor: &'a str,
    open_created_file_in_editor: bool,
    remote_edit_sync_mode: &'static str,
    remote_edit_max_bytes: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    editor_line_args: Option<&'a [String]>,
    #[serde(skip_serializing_if = "slice_is_empty")]
    editor_rules: &'a [EditorRule],
}

fn to_raw_tools_settings(tools: &ToolsSettings) -> Result<RawToolsSettingsOut<'_>, SettingsError> {
    validate_editor_line_args(tools.editor_line_args.as_deref())?;
    let remote_edit_max_bytes =
        i64::try_from(tools.remote_edit_max_bytes).map_err(|_| SettingsError::InvalidChoice {
            key: REMOTE_EDIT_MAX_BYTES_KEY.to_owned(),
            value: tools.remote_edit_max_bytes.to_string(),
            expected: format!("1..={}", i64::MAX),
        })?;
    validate_remote_edit_max_bytes(remote_edit_max_bytes)?;
    Ok(RawToolsSettingsOut {
        editor: &tools.editor,
        shell: tools.shell.as_deref().unwrap_or_default(),
        terminal: tools.terminal.as_deref().unwrap_or_default(),
        editor_rules: &tools.editor_rules,
        editor_line_args: tools.editor_line_args.as_deref(),
        open_created_file_in_editor: tools.open_created_file_in_editor,
        remote_edit_sync_mode: tools.remote_edit_sync_mode.as_str(),
        remote_edit_max_bytes,
    })
}

fn slice_is_empty<T>(slice: &[T]) -> bool {
    slice.is_empty()
}

#[derive(Debug, Serialize)]
struct RawViewerSettingsOut<'a> {
    default_mode: &'a str,
    wrap_f3: bool,
    wrap_quick_view: bool,
    maximized_f3: bool,
}

#[derive(Debug, Serialize)]
struct RawPanelSettingsOut<'a> {
    show_hidden: bool,
    sort_key: &'a str,
    sort_direction: &'a str,
}

#[derive(Debug, Serialize)]
struct RawSafetySettingsOut {
    offer_elevated_retry: bool,
    confirm_permanent_delete: bool,
    confirm_trash: bool,
}

#[derive(Debug, Serialize)]
struct RawFindSettingsOut {
    record_recent_searches: bool,
    use_system_index: &'static str,
}

pub(crate) fn validate_pane_split_percent(value: i64) -> Result<u8, SettingsError> {
    let min = i64::from(PANE_SPLIT_MIN_PERCENT);
    let max = i64::from(PANE_SPLIT_MAX_PERCENT);
    let invalid = || SettingsError::InvalidRange {
        key: "ui.pane_split_percent".to_owned(),
        value,
        min,
        max,
    };
    if !(min..=max).contains(&value) {
        return Err(invalid());
    }
    u8::try_from(value).map_err(|_| invalid())
}

pub(crate) fn validate_selection_opacity(value: i64) -> Result<u8, SettingsError> {
    let min = i64::from(SELECTION_OPACITY_MIN);
    let max = i64::from(SELECTION_OPACITY_MAX);
    let invalid = || SettingsError::InvalidRange {
        key: "ui.selection_opacity".to_owned(),
        value,
        min,
        max,
    };
    if !(min..=max).contains(&value) {
        return Err(invalid());
    }
    u8::try_from(value).map_err(|_| invalid())
}

/// Validate a column-width triple (UX-23); each out-of-range width is refused
/// with a key naming its column, before anything is written.
pub(crate) fn validate_column_widths(
    ext: i64,
    size: i64,
    modified: i64,
) -> Result<quickthorn_api::ColumnWidths, SettingsError> {
    let width = |column: &str, value: i64| {
        let min = i64::from(COLUMN_WIDTH_MIN_PX);
        let max = i64::from(COLUMN_WIDTH_MAX_PX);
        let invalid = || SettingsError::InvalidRange {
            key: format!("ui.column_widths.{column}"),
            value,
            min,
            max,
        };
        if !(min..=max).contains(&value) {
            return Err(invalid());
        }
        u16::try_from(value).map_err(|_| invalid())
    };
    Ok(quickthorn_api::ColumnWidths {
        ext: width("ext", ext)?,
        size: width("size", size)?,
        modified: width("modified", modified)?,
    })
}

pub(crate) fn validate_remote_edit_max_bytes(value: i64) -> Result<u64, SettingsError> {
    u64::try_from(value)
        .ok()
        .filter(|&bytes| bytes > 0)
        .ok_or_else(|| SettingsError::InvalidRange {
            key: REMOTE_EDIT_MAX_BYTES_KEY.to_owned(),
            value,
            min: 1,
            max: i64::MAX,
        })
}

fn parse_tools_settings(raw: RawToolsSettings) -> Result<ToolsSettings, SettingsError> {
    let editor = raw.editor.unwrap_or_default();
    validate_editor_setting(&editor)?;
    let editor_rules = validate_editor_rules(
        &raw.editor_rules
            .into_iter()
            .map(|r| quickthorn_api::EditorRuleSnapshot {
                extensions: r.extensions,
                editor: r.editor,
            })
            .collect::<Vec<_>>(),
    )?;
    validate_editor_line_args(raw.editor_line_args.as_deref())?;
    Ok(ToolsSettings {
        shell: normalize_program_setting(raw.shell),
        terminal: normalize_program_setting(raw.terminal),
        editor,
        editor_rules,
        editor_line_args: raw.editor_line_args,
        open_created_file_in_editor: raw.open_created_file_in_editor.unwrap_or(false),
        remote_edit_sync_mode: raw
            .remote_edit_sync_mode
            .as_deref()
            .map(RemoteEditSyncMode::parse)
            .transpose()?
            .unwrap_or_default(),
        remote_edit_max_bytes: raw
            .remote_edit_max_bytes
            .map(validate_remote_edit_max_bytes)
            .transpose()?
            .unwrap_or(DEFAULT_REMOTE_EDIT_MAX_BYTES),
    })
}

fn parse_settings_toml(path: &Path, source: &str) -> Result<Settings, SettingsError> {
    let doc: RawSettingsDoc = toml::from_str(source).map_err(|e| {
        let reason = e.to_string();
        if reason.contains("suggestion_exclusions") {
            return SettingsError::InvalidChoice {
                key: "navigation.suggestion_exclusions".to_owned(),
                value: reason,
                expected: "an array of strings".to_owned(),
            };
        }
        SettingsError::Syntax {
            path: path.display().to_string(),
            reason,
        }
    })?;

    if doc.version != u64::from(SCHEMA_VERSION) {
        return Err(SettingsError::UnsupportedVersion {
            found: doc.version,
            supported: SCHEMA_VERSION,
        });
    }

    let theme = match doc.ui.theme {
        Some(raw) => ThemeChoice::parse(&raw)?,
        None => ThemeChoice::System,
    };

    let preset = match doc.keymap.preset {
        Some(raw) => KeymapPreset::parse(&raw)?,
        None => KeymapPreset::default(),
    };

    let default_mode = match doc.viewer.default_mode {
        Some(raw) => ViewerDefaultMode::parse(&raw)?,
        None => ViewerDefaultMode::default(),
    };

    let sort_key = match doc.panel.sort_key {
        Some(raw) => parse_sort_key(&raw)?,
        None => PanelSettings::default().sort_key,
    };

    let sort_direction = match doc.panel.sort_direction {
        Some(raw) => parse_sort_direction(&raw)?,
        None => PanelSettings::default().sort_direction,
    };

    let pane_split_percent = match doc.ui.pane_split_percent {
        Some(raw) => validate_pane_split_percent(raw)?,
        None => PANE_SPLIT_DEFAULT_PERCENT,
    };

    let folder_tree = doc
        .ui
        .folder_tree
        .as_ref()
        .map(|value| match value.as_str() {
            Some(raw) => parse_folder_tree_layout(raw),
            None => parse_folder_tree_layout(&value.to_string()),
        })
        .transpose()?
        .unwrap_or_default();

    let context_menu = doc
        .ui
        .context_menu
        .as_ref()
        .map(|value| match value.as_str() {
            Some(raw) => parse_context_menu_mode(raw),
            None => parse_context_menu_mode(&value.to_string()),
        })
        .transpose()?
        .unwrap_or_default();

    let mouse_back_button = doc
        .ui
        .mouse_back_button
        .as_ref()
        .map(|value| match value.as_str() {
            Some(raw) => parse_mouse_back_button(raw),
            None => parse_mouse_back_button(&value.to_string()),
        })
        .transpose()?
        .unwrap_or_default();

    let density = match doc.ui.density {
        Some(raw) => DensityChoice::parse(&raw)?,
        None => DensityChoice::default(),
    };

    let icon_size = match doc.ui.icon_size {
        Some(raw) => IconSizeChoice::parse(&raw)?,
        None => IconSizeChoice::default(),
    };

    let cursor_style = match doc.ui.cursor_style {
        Some(raw) => CursorStyleChoice::parse(&raw)?,
        None => CursorStyleChoice::default(),
    };

    let selection_style = match doc.ui.selection_style {
        Some(raw) => SelectionStyleChoice::parse(&raw)?,
        None => SelectionStyleChoice::default(),
    };

    let selection_opacity = match doc.ui.selection_opacity {
        Some(raw) => validate_selection_opacity(raw)?,
        None => SELECTION_OPACITY_DEFAULT,
    };

    let row_hover = doc.ui.row_hover.unwrap_or(true);
    let row_hover_color = doc
        .ui
        .row_hover_color
        .as_ref()
        .map(|value| match value.as_str() {
            Some(raw) => parse_row_hover_color(raw),
            None => parse_row_hover_color(&value.to_string()),
        })
        .transpose()?
        .unwrap_or_default();

    let background =
        parse_ui_value(doc.ui.background.as_ref(), parse_background)?.unwrap_or_default();
    let accent = parse_ui_value(doc.ui.accent.as_ref(), parse_accent)?
        .unwrap_or_else(|| ACCENT_PRESETS[0].to_owned());
    let date_format = parse_ui_value(doc.ui.date_format.as_ref(), parse_date_format)?
        .unwrap_or_else(|| DATE_FORMAT_STANDARD.to_owned());
    let time_format =
        parse_ui_value(doc.ui.time_format.as_ref(), parse_time_format)?.unwrap_or_default();
    let system_dark_theme =
        parse_ui_value(doc.ui.system_dark_theme.as_ref(), parse_system_dark_theme)?
            .unwrap_or_default();

    // Not the default for a new profile: a file without this key belongs to
    // someone who has only ever seen Outline, so an upgrade keeps it.
    let file_icon_set = parse_icon_set(
        "ui.file_icon_set",
        doc.ui.file_icon_set.as_deref().unwrap_or("outline"),
    )?;
    let toolbar_icon_set = parse_icon_set(
        "ui.toolbar_icon_set",
        doc.ui.toolbar_icon_set.as_deref().unwrap_or("outline"),
    )?;
    validate_icon_options(
        file_icon_set,
        toolbar_icon_set,
        &doc.ui.folder_color,
        &doc.ui.icon_pack,
    )?;

    let column_widths = match doc.ui.column_widths {
        Some(raw) => Some(validate_column_widths(raw.ext, raw.size, raw.modified)?),
        None => None,
    };
    let pinned_commands = match doc.ui.pinned_commands {
        Some(raw) => validate_pinned_commands(&raw)?,
        None => Vec::new(),
    };
    let thumbnail_size = doc
        .ui
        .thumbnail_size
        .as_deref()
        .map(parse_thumbnail_size)
        .transpose()?
        .unwrap_or_default();
    let thumbnail_cache_max_mb = doc
        .ui
        .thumbnail_cache_max_mb
        .map(validate_thumbnail_cache_mb)
        .transpose()?
        .unwrap_or(THUMBNAIL_CACHE_DEFAULT_MB);
    let default_column_set = doc
        .ui
        .default_column_set
        .as_deref()
        .map(parse_column_set)
        .transpose()?
        .unwrap_or_default();

    let speed_limit = doc
        .transfer
        .speed_limit
        .map(|limit| {
            u64::try_from(limit).map_err(|_| invalid_transfer_speed_limit(limit.to_string()))
        })
        .transpose()?;
    validate_transfer_speed_limit(speed_limit)?;
    let settings = Settings {
        archive: quickthorn_api::ArchiveSettings {
            remember_passwords: match doc.archive.remember_passwords {
                Some(toml::Value::String(raw)) => parse_archive_password_retention(&raw)?,
                Some(raw) => parse_archive_password_retention(&raw.to_string())?,
                None => quickthorn_api::ArchivePasswordRetention::default(),
            },
        },
        performance: quickthorn_api::PerformanceSettings {
            write_mode: match doc.performance.write_mode {
                Some(toml::Value::String(raw)) => parse_performance_write_mode(&raw)?,
                Some(raw) => parse_performance_write_mode(&raw.to_string())?,
                None => quickthorn_api::WriteMode::default(),
            },
            ntfs_mft_scan: doc.performance.ntfs_mft_scan.unwrap_or(false),
        },
        clipboard: quickthorn_api::ClipboardSettings {
            clear_after: match doc.clipboard.clear_after {
                Some(toml::Value::String(raw)) => parse_clipboard_clear_after(&raw)?,
                Some(raw) => parse_clipboard_clear_after(&raw.to_string())?,
                None => quickthorn_api::ClipboardClearAfter::default(),
            },
            skip_history: doc.clipboard.skip_history,
        },
        updates: doc.updates,
        history: doc.history.try_into()?,
        ops: doc.ops.try_into()?,
        transfer: TransferSettings {
            verify: doc.transfer.verify,
            speed_limit,
        },
        favorites: doc.favorites,
        ui: UiSettings {
            theme,
            first_run_seen: doc.ui.first_run_seen.unwrap_or(false),
            pane_split_percent,
            fn_bar_hidden: doc.ui.fn_bar_hidden.unwrap_or(false),
            command_dock: doc.ui.command_dock.unwrap_or(true),
            folder_tree,
            context_menu,
            mouse_back_button,
            right_click_selects: doc.ui.right_click_selects.unwrap_or(false),
            exact_sizes: doc.ui.exact_sizes.unwrap_or(false),
            date_format,
            time_format,
            folder_brackets: doc.ui.folder_brackets.unwrap_or(false),
            confirm_drop: doc.ui.confirm_drop.unwrap_or(false),
            keep_marks: doc.ui.keep_marks.unwrap_or(false),
            rename_selects_extension: doc.ui.rename_selects_extension.unwrap_or(false),
            density,
            icon_size,
            cursor_style,
            selection_style,
            selection_opacity,
            row_hover,
            row_hover_color,
            background,
            accent,
            system_dark_theme,
            file_icon_set,
            toolbar_icon_set,
            folder_color: doc.ui.folder_color,
            native_app_icons: doc.ui.native_app_icons.unwrap_or(true),
            icon_pack: doc.ui.icon_pack,
            pinned_commands,
            column_widths,
            auto_view: doc.ui.auto_view.unwrap_or(false),
            thumbnail_size,
            thumbnail_cache_max_mb,
            default_column_set,
        },
        keymap: KeymapSettings {
            preset,
            quick_search: doc.keymap.quick_search.unwrap_or_default(),
        },
        tools: parse_tools_settings(doc.tools)?,
        viewer: ViewerSettings {
            default_mode,
            wrap_f3: doc.viewer.wrap_f3.unwrap_or(false),
            wrap_quick_view: doc.viewer.wrap_quick_view.unwrap_or(false),
            maximized_f3: doc.viewer.maximized_f3.unwrap_or(false),
        },
        panel: PanelSettings {
            show_hidden: doc.panel.show_hidden.unwrap_or(false),
            sort_key,
            sort_direction,
        },
        safety: SafetySettings {
            confirm_permanent_delete: doc.safety.confirm_permanent_delete.unwrap_or(true),
            confirm_trash: doc.safety.confirm_trash.unwrap_or(true),
            offer_elevated_retry: doc.safety.offer_elevated_retry.unwrap_or(true),
        },
        find: FindSettings {
            record_recent_searches: doc.find.record_recent_searches.unwrap_or(false),
            use_system_index: match doc.find.use_system_index {
                Some(toml::Value::String(raw)) => UseSystemIndex::parse(&raw)?,
                Some(raw) => return Err(UseSystemIndex::invalid_choice(raw.to_string())),
                None => UseSystemIndex::default(),
            },
        },
        vcs: doc.vcs,
        navigation: NavigationSettings {
            record_recent_folders: doc.navigation.record_recent_folders.unwrap_or(true),
            folder_suggestions: doc.navigation.folder_suggestions,
            suggest_network_folders: doc.navigation.suggest_network_folders.unwrap_or(false),
            suggest_removable_folders: doc.navigation.suggest_removable_folders.unwrap_or(false),
            suggestion_exclusions: doc.navigation.suggestion_exclusions.unwrap_or_default(),
            project_places: doc.navigation.project_places.unwrap_or(true),
        },
    };
    validate_suggestion_exclusions(&settings.navigation.suggestion_exclusions)?;
    Ok(settings)
}

pub(crate) fn normalize_program_setting(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

/// Validate a `tools.editor` value: empty means automatic fallback; non-empty
/// must parse cleanly via `quickthorn_platform::editor::parse_editor_command` without
/// shell operators or unclosed quotes.
pub(crate) fn validate_editor_setting(editor: &str) -> Result<(), SettingsError> {
    if editor.trim().is_empty() {
        return Ok(());
    }
    quickthorn_platform::editor::parse_editor_command(editor)
        .map(|_| ())
        .map_err(|err| SettingsError::InvalidChoice {
            key: "tools.editor".to_owned(),
            value: editor.to_owned(),
            expected: err.to_string(),
        })
}

pub(crate) fn validate_editor_line_args(args: Option<&[String]>) -> Result<(), SettingsError> {
    if args.is_some_and(|args| {
        args.is_empty()
            || args
                .iter()
                .any(|arg| arg.is_empty() || arg.chars().any(char::is_control))
    }) {
        return Err(SettingsError::InvalidChoice {
            key: "tools.editor_line_args".into(),
            value: "empty argument list, empty argument or control character".into(),
            expected: "a nonempty array of nonempty arguments without control characters, or null to clear it".into(),
        });
    }
    for arg in args.into_iter().flatten() {
        quickthorn_platform::editor::validate_line_arg(arg)
            .map_err(invalid_editor_line_placeholder)?;
    }
    Ok(())
}

pub(crate) fn invalid_editor_line_placeholder(
    error: quickthorn_platform::editor::InvalidLinePlaceholder,
) -> SettingsError {
    SettingsError::InvalidChoice {
        key: "tools.editor_line_args".into(),
        value: error.token,
        expected: "only {path}, {line}, and {column} as placeholders".into(),
    }
}

/// Normalize and validate per-extension editor rules for `[[tools.editor_rules]]`.
pub(crate) fn validate_editor_rules(
    rules: &[quickthorn_api::EditorRuleSnapshot],
) -> Result<Vec<EditorRule>, SettingsError> {
    if rules.len() > MAX_EDITOR_RULES {
        return Err(SettingsError::InvalidChoice {
            key: "tools.editor_rules".to_owned(),
            value: format!("{} rules", rules.len()),
            expected: format!("at most {MAX_EDITOR_RULES} rules"),
        });
    }
    let mut normalized = Vec::with_capacity(rules.len());
    for (idx, rule) in rules.iter().enumerate() {
        if rule.extensions.is_empty() {
            return Err(SettingsError::InvalidChoice {
                key: format!("tools.editor_rules[{idx}].extensions"),
                value: String::new(),
                expected: "at least one file extension (e.g. rs, md, json)".to_owned(),
            });
        }
        if rule.extensions.len() > MAX_EDITOR_RULE_EXTENSIONS {
            return Err(SettingsError::InvalidChoice {
                key: format!("tools.editor_rules[{idx}].extensions"),
                value: format!("{} extensions", rule.extensions.len()),
                expected: format!("at most {MAX_EDITOR_RULE_EXTENSIONS} extensions per rule"),
            });
        }
        let mut exts = Vec::with_capacity(rule.extensions.len());
        for raw_ext in &rule.extensions {
            let clean = raw_ext
                .trim()
                .trim_start_matches("*.")
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if clean.is_empty()
                || clean.len() > 32
                || clean.chars().any(|ch| {
                    ch.is_whitespace()
                        || ch.is_control()
                        || matches!(ch, '/' | '\\' | '*' | '?' | ':' | ';' | ',' | '.')
                })
            {
                return Err(SettingsError::InvalidChoice {
                    key: format!("tools.editor_rules[{idx}].extensions"),
                    value: raw_ext.clone(),
                    expected: "a plain file extension like md or json".to_owned(),
                });
            }
            if !exts.contains(&clean) {
                exts.push(clean);
            }
        }
        let editor = rule.editor.trim().to_owned();
        if editor.is_empty() {
            return Err(SettingsError::InvalidChoice {
                key: format!("tools.editor_rules[{idx}].editor"),
                value: String::new(),
                expected: "a non-empty external editor command".to_owned(),
            });
        }
        quickthorn_platform::editor::parse_editor_command(&editor).map_err(|err| {
            SettingsError::InvalidChoice {
                key: format!("tools.editor_rules[{idx}].editor"),
                value: editor.clone(),
                expected: err.to_string(),
            }
        })?;
        normalized.push(EditorRule {
            extensions: exts,
            editor,
        });
    }
    Ok(normalized)
}

pub(crate) fn validate_suggestion_exclusions(patterns: &[String]) -> Result<(), SettingsError> {
    let refs: Vec<&str> = patterns.iter().map(String::as_str).collect();
    crate::suggestions::compile_exclusions(&refs, "/")
        .map(|_| ())
        .map_err(exclusions_error)
}

fn exclusions_error(err: crate::suggestions::SuggestionStoreError) -> SettingsError {
    let key = "navigation.suggestion_exclusions".to_owned();
    match err {
        crate::suggestions::SuggestionStoreError::InvalidPattern { entry } => {
            SettingsError::InvalidChoice {
                key,
                value: entry,
                expected: format!(
                    "at most {} bytes, absolute or starting with **",
                    crate::suggestions::MAX_PATTERN_BYTES
                ),
            }
        }
        crate::suggestions::SuggestionStoreError::ExclusionLimit { max } => {
            SettingsError::InvalidChoice {
                key,
                value: format!("more than {max} patterns"),
                expected: format!("at most {max} patterns"),
            }
        }
        other => SettingsError::InvalidChoice {
            key,
            value: other.to_string(),
            expected: "a list of exclusion patterns".to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_retention_defaults_match_engine_defaults() {
        assert_eq!(
            HistorySettings::default()
                .retention_policy()
                .expect("default policy"),
            quickthorn_ops::RetentionPolicy::DEFAULT
        );
    }

    #[test]
    fn ops_defaults_match_engine_undo_limits() {
        assert_eq!(
            OpsSettings::default()
                .undo_limits()
                .expect("default limits"),
            quickthorn_ops::UndoLimits::DEFAULT
        );
    }

    #[test]
    fn history_retention_zero_days_disables_age_limit() {
        let history = HistorySettings {
            keep_days: 0,
            keep_jobs: 10,
        };
        assert_eq!(
            history.retention_policy().expect("settings policy"),
            quickthorn_ops::RetentionPolicy::new(10, None).expect("engine policy")
        );
    }

    #[test]
    fn missing_file_loads_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = store.load().expect("missing file yields defaults");
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.ui.theme, ThemeChoice::System);
        assert!(!settings.ui.first_run_seen);
    }

    fn store_with(body: &str) -> (tempfile::TempDir, SettingsStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, body).expect("write fixture");
        (dir, SettingsStore::at(path))
    }

    #[test]
    fn remote_edit_settings_default_and_persist() {
        let (_dir, store) = store_with("version = 1\n[tools]\neditor = \"vim\"\n");
        let command = serde_json::from_value(serde_json::json!({
            "UpdateSettings": {
                "remote_edit_sync_mode": "auto",
                "remote_edit_max_bytes": i64::MAX
            }
        }))
        .expect("update command");
        let (before, after) = store.preview_update(command).expect("preview");
        assert_eq!(store.load().expect("unchanged after preview"), before);

        let defaults = tempfile::tempdir().expect("tempdir");
        let default_store = SettingsStore::at(defaults.path().join("settings.toml"));
        assert_eq!(
            before.tools,
            ToolsSettings {
                editor: "vim".into(),
                ..default_store.load().expect("missing file defaults").tools
            }
        );
        default_store.save(&before).expect("save default values");
        let written = std::fs::read_to_string(default_store.path()).expect("read defaults");
        assert!(written.contains("remote_edit_sync_mode = \"prompt\""));
        assert!(written.contains("remote_edit_max_bytes = 67108864"));

        store.save(&after).expect("save non-default values");
        let written = std::fs::read_to_string(store.path()).expect("read settings");
        assert!(written.contains("remote_edit_sync_mode = \"auto\""));
        assert!(written.contains("remote_edit_max_bytes = 9223372036854775807"));
        assert_eq!(store.load().expect("reload"), after);
    }

    #[test]
    fn remote_edit_settings_reject_invalid_toml() {
        let (_dir, store) =
            store_with("version = 1\n[tools]\nremote_edit_sync_mode = \"always\"\n");
        assert_eq!(
            store.load().expect_err("unknown mode"),
            SettingsError::InvalidChoice {
                key: "tools.remote_edit_sync_mode".into(),
                value: "always".into(),
                expected: "prompt | auto".into(),
            }
        );
        for value in [0, -1] {
            std::fs::write(
                store.path(),
                format!("version = 1\n[tools]\nremote_edit_max_bytes = {value}\n"),
            )
            .expect("write fixture");
            assert_eq!(
                store.load().expect_err("invalid byte cap"),
                SettingsError::InvalidRange {
                    key: "tools.remote_edit_max_bytes".into(),
                    value,
                    min: 1,
                    max: i64::MAX,
                }
            );
        }
    }

    #[test]
    fn remote_edit_settings_reject_invalid_preview() {
        let (_dir, store) = store_with("version = 1\n");
        let mode = serde_json::from_value(serde_json::json!({
            "UpdateSettings": { "remote_edit_sync_mode": "always" }
        }))
        .expect("update command");
        let error = store.preview_update(mode).expect_err("unknown mode");
        assert!(
            matches!(error, crate::CoreError::SettingsInvalidChoice { key, value, expected }
                if key == "tools.remote_edit_sync_mode" && value == "always" && expected == "prompt | auto")
        );
        for value in [0, -1] {
            let command = serde_json::from_value(serde_json::json!({
                "UpdateSettings": { "remote_edit_max_bytes": value }
            }))
            .expect("update command");
            let error = store.preview_update(command).expect_err("invalid byte cap");
            assert!(
                matches!(error, crate::CoreError::SettingsInvalidChoice { key, value: raw, expected }
                    if key == "tools.remote_edit_max_bytes" && raw == value.to_string()
                        && expected == format!("1..={}", i64::MAX))
            );
        }
        assert_eq!(
            std::fs::read_to_string(store.path()).expect("read original"),
            "version = 1\n"
        );
    }

    #[test]
    fn remote_edit_settings_reject_invalid_save_source() {
        let original = "version = 1\n";
        let (_dir, store) = store_with(original);
        assert_eq!(
            store
                .save_source("version = 1\n[tools]\nremote_edit_max_bytes = 0\n")
                .expect_err("invalid byte cap"),
            SettingsError::InvalidRange {
                key: "tools.remote_edit_max_bytes".into(),
                value: 0,
                min: 1,
                max: i64::MAX,
            }
        );
        assert_eq!(
            std::fs::read_to_string(store.path()).expect("read original"),
            original
        );
    }

    #[test]
    fn remote_edit_settings_update_persists_and_reports_values() {
        let (_dir, store) = store_with("version = 1\n");
        let mut mounts = quickthorn_vfs::MountTable::new();
        let root = quickthorn_vfs::VPath::from_segments(Vec::new());
        mounts.mount(
            root,
            std::sync::Arc::new(quickthorn_testkit::FakeVfs::builder().dir("/a").build()),
        );
        let pane = quickthorn_vfs::VPath::parse("/a").expect("pane path");
        let mut ws = crate::Workspace::new(mounts, pane.clone(), pane).expect("workspace");
        ws.set_settings_store(store.clone());
        let registry = crate::build_registry().expect("registry");
        let update = |value| {
            serde_json::from_value(serde_json::json!({ "UpdateSettings": value }))
                .expect("update command")
        };
        crate::handle_command(
            &mut ws,
            &registry,
            update(
                serde_json::json!({ "remote_edit_sync_mode": "auto", "remote_edit_max_bytes": 1 }),
            ),
        )
        .expect("save settings");
        let saved = store.load().expect("load saved update");
        let tools = serde_json::to_value(saved.snapshot().tools).expect("serialize tools snapshot");
        assert_eq!(tools["remote_edit_sync_mode"], "auto");
        assert_eq!(tools["remote_edit_max_bytes"], 1);
        let error = crate::handle_command(
            &mut ws,
            &registry,
            update(serde_json::json!({ "remote_edit_sync_mode": "prompt", "remote_edit_max_bytes": -1 })),
        )
        .expect_err("invalid cap");
        assert_eq!(
            error.kind,
            quickthorn_api::ApiErrorKind::SettingsInvalidChoice
        );
        assert_eq!(error.target.as_deref(), Some("tools.remote_edit_max_bytes"));
        assert_eq!(store.load().expect("invalid update left file alone"), saved);
    }

    #[test]
    fn malformed_toml_fails_naming_file_and_problem() {
        let (_dir, store) = store_with("this is not [ valid toml");
        let err = store.load().expect_err("malformed TOML must fail loud");
        match err {
            SettingsError::Syntax { path, reason } => {
                assert!(
                    path.ends_with("settings.toml"),
                    "error must name the file, got `{path}`"
                );
                assert!(
                    !reason.is_empty(),
                    "error must carry the parse problem, got `{reason}`"
                );
            }
            other => panic!("expected SettingsError::Syntax, got {other:?}"),
        }
    }

    #[test]
    fn unknown_version_fails_stating_supported_version() {
        let (_dir, store) = store_with("version = 99\n[ui]\ntheme = \"dark\"\n");
        let err = store.load().expect_err("unknown version must fail");
        match err {
            SettingsError::UnsupportedVersion { found, supported } => {
                assert_eq!(found, 99);
                assert_eq!(supported, SCHEMA_VERSION);
            }
            other => panic!("expected SettingsError::UnsupportedVersion, got {other:?}"),
        }
        assert!(
            err.to_string().contains(&SCHEMA_VERSION.to_string()),
            "message must state the supported version, got: {err}"
        );
    }

    #[test]
    fn wrong_field_type_fails_naming_the_key() {
        let (_dir, store) = store_with("version = 1\n[ui]\nfirst_run_seen = \"yes\"\n");
        let err = store.load().expect_err("wrong field type must fail");
        assert!(
            matches!(err, SettingsError::Syntax { .. }),
            "expected SettingsError::Syntax, got {err:?}"
        );
        assert!(
            err.to_string().contains("first_run_seen"),
            "error must name the offending key, got: {err}"
        );
    }

    #[test]
    fn unknown_theme_value_fails_naming_key_and_value() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"neon\"\n");
        let err = store.load().expect_err("unknown theme must fail");
        match &err {
            SettingsError::UnknownTheme { theme } => assert_eq!(theme, "neon"),
            other => panic!("expected SettingsError::UnknownTheme, got {other:?}"),
        }
        assert!(
            err.to_string().contains("ui.theme"),
            "error must name the offending key, got: {err}"
        );
    }

    #[test]
    fn missing_fields_take_defaults() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let settings = store.load().expect("missing fields are not an error");
        assert_eq!(settings.ui.theme, ThemeChoice::Dark);
        assert!(
            !settings.ui.first_run_seen,
            "absent first_run_seen takes its default"
        );
    }

    #[test]
    fn missing_ui_section_takes_all_defaults() {
        let (_dir, store) = store_with("version = 1\n");
        let settings = store.load().expect("absent [ui] section takes defaults");
        let mut expected = Settings::default();
        // The one exception: see `new_profiles_start_with_the_platforms_file_icons`.
        expected.ui.file_icon_set = quickthorn_api::IconSet::Outline;
        assert_eq!(settings, expected);
    }

    #[test]
    fn new_profiles_start_with_the_platforms_file_icons() {
        use quickthorn_api::IconSet;

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let fresh = store.load().expect("a missing file loads defaults");
        let expected = if cfg!(target_os = "windows") {
            IconSet::System
        } else {
            IconSet::Outline
        };
        assert_eq!(fresh.ui.file_icon_set, expected);
        assert_eq!(fresh.ui.toolbar_icon_set, IconSet::Outline);
        store.save(&fresh).expect("save");
        assert_eq!(store.load().expect("reload").ui.file_icon_set, expected);

        // An existing file keeps what its owner has been seeing.
        for (body, kept) in [
            ("version = 1\n[ui]\ntheme = \"dark\"\n", IconSet::Outline),
            (
                "version = 1\n[ui]\nfile_icon_set = \"outline\"\n",
                IconSet::Outline,
            ),
            (
                "version = 1\n[ui]\nfile_icon_set = \"prism\"\n",
                IconSet::Prism,
            ),
        ] {
            let (_dir, store) = store_with(body);
            assert_eq!(store.load().expect("load").ui.file_icon_set, kept, "{body}");
        }
    }

    #[test]
    fn fn_bar_hidden_defaults_absent_and_round_trips() {
        // A legacy v1 file without the key loads with the bar visible.
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let settings = store.load().expect("absent fn_bar_hidden is not an error");
        assert!(
            !settings.ui.fn_bar_hidden,
            "absent fn_bar_hidden takes its default (bar visible)"
        );

        // Setting it true and saving round-trips through reload.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let hidden = Settings {
            ui: UiSettings {
                fn_bar_hidden: true,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&hidden).expect("save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
        assert!(
            on_disk.contains("fn_bar_hidden = true"),
            "saved file must carry the flag, got:\n{on_disk}"
        );
        assert_eq!(store.load().expect("reload"), hidden);
    }

    #[test]
    fn density_defaults_absent_and_round_trips() {
        // A legacy v1 file without the key loads at the shipped 33px grid.
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let settings = store.load().expect("absent density is not an error");
        assert_eq!(settings.ui.density, DensityChoice::Default);

        // Setting compact and saving round-trips through reload.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let compact = Settings {
            ui: UiSettings {
                density: DensityChoice::Compact,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&compact).expect("save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
        assert!(
            on_disk.contains("density = \"compact\""),
            "saved file must carry the density, got:\n{on_disk}"
        );
        assert_eq!(store.load().expect("reload"), compact);
    }

    #[test]
    fn unknown_density_value_fails_naming_key_and_set() {
        let (_dir, store) = store_with("version = 1\n[ui]\ndensity = \"cozy\"\n");
        let err = store.load().expect_err("unknown density must fail");
        match &err {
            SettingsError::InvalidChoice {
                key,
                value,
                expected,
            } => {
                assert_eq!(key, "ui.density");
                assert_eq!(value, "cozy");
                assert_eq!(expected, "compact | default | comfortable");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
    }

    #[test]
    fn icon_size_defaults_absent_and_round_trips() {
        // A v1 file written before this key existed loads at the shipped size.
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let settings = store.load().expect("absent icon size is not an error");
        assert_eq!(settings.ui.icon_size, IconSizeChoice::default());
        assert_eq!(settings.ui.icon_size, IconSizeChoice::Medium);

        // A non-default value survives save and reload.
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let large = Settings {
            ui: UiSettings {
                icon_size: IconSizeChoice::Large,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&large).expect("save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
        assert!(
            on_disk.contains("icon_size = \"large\""),
            "saved file must carry the icon size, got:\n{on_disk}"
        );
        assert!(
            on_disk.contains("version = 1"),
            "the key is additive within schema version 1, got:\n{on_disk}"
        );
        assert_eq!(store.load().expect("reload"), large);
    }

    #[test]
    fn cursor_style_defaults_absent_and_round_trips() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let settings = store.load().expect("absent cursor style is not an error");
        assert_eq!(settings.ui.cursor_style, CursorStyleChoice::default());
        assert_eq!(settings.ui.cursor_style, CursorStyleChoice::Outline);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        for style in [
            CursorStyleChoice::Outline,
            CursorStyleChoice::Thin,
            CursorStyleChoice::Bar,
            CursorStyleChoice::Underline,
        ] {
            let expected = Settings {
                ui: UiSettings {
                    cursor_style: style,
                    ..UiSettings::default()
                },
                ..Settings::default()
            };
            store.save(&expected).expect("save");
            let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
            assert!(
                on_disk.contains(&format!("cursor_style = \"{}\"", style.as_str())),
                "saved file must carry cursor_style, got:\n{on_disk}"
            );
            assert_eq!(store.load().expect("reload"), expected);
        }
    }

    #[test]
    fn unknown_cursor_style_value_fails_naming_key_and_set_and_writes_nothing() {
        let (_dir, store) = store_with("version = 1\n[ui]\ncursor_style = \"glow\"\n");
        let before = std::fs::read_to_string(store.path()).expect("read fixture");

        let err = store
            .load()
            .expect_err("an out-of-set cursor style must fail");

        match &err {
            SettingsError::InvalidChoice {
                key,
                value,
                expected,
            } => {
                assert_eq!(key, "ui.cursor_style");
                assert_eq!(value, "glow");
                assert!(expected.contains("outline"));
                assert!(expected.contains("thin"));
                assert!(expected.contains("bar"));
                assert!(expected.contains("underline"));
            }
            other => panic!("expected InvalidChoice, got {other:?}"),
        }
        assert_eq!(
            std::fs::read_to_string(store.path()).expect("file unchanged"),
            before
        );
    }

    #[test]
    fn date_and_time_formats_default_validate_and_round_trip() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let mut settings = store.load().expect("absent keys");
        assert_eq!(settings.ui.date_format, "standard");
        assert_eq!(settings.ui.time_format.as_str(), "24h");

        for (raw, stored) in [
            ("Standard", "standard"),
            ("dd.mm.yyyy", "DD.MM.YYYY"),
            ("MM/DD/YY", "MM/DD/YY"),
            ("YYYY-MM-DD", "YYYY-MM-DD"),
            ("YY.MM.DD", "YY.MM.DD"),
        ] {
            settings.ui.date_format = parse_date_format(raw).expect(raw);
            settings.ui.time_format = quickthorn_api::TimeFormat::Hours12;
            store.save(&settings).expect("save");
            let loaded = store.load().expect("load").ui;
            assert_eq!(loaded.date_format, stored);
            assert_eq!(loaded.time_format.as_str(), "12h");
        }
        for raw in [
            "",
            "DD",
            "DD.MM/YYYY",
            "YYYY.DD.MM",
            "DD.DD.YYYY",
            "DD.MM.YYYY HH",
            "MM.YYYY",
            "iso",
        ] {
            assert!(parse_date_format(raw).is_err(), "{raw:?}");
        }
        for doc in ["date_format = \"soon\"", "time_format = 24"] {
            let (_dir, store) = store_with(&format!("version = 1\n[ui]\n{doc}\n"));
            let error = store.load().expect_err(doc).to_string();
            assert!(error.contains(doc.split(' ').next().unwrap()), "{error}");
        }
    }

    #[test]
    fn total_commander_switches_default_off_and_round_trip() {
        fn values(ui: &UiSettings) -> [bool; 6] {
            [
                ui.right_click_selects,
                ui.exact_sizes,
                ui.folder_brackets,
                ui.confirm_drop,
                ui.keep_marks,
                ui.rename_selects_extension,
            ]
        }
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        assert_eq!(values(&store.load().expect("absent keys").ui), [false; 6]);

        let switches: [fn(&mut UiSettings) -> &mut bool; 6] = [
            |ui| &mut ui.right_click_selects,
            |ui| &mut ui.exact_sizes,
            |ui| &mut ui.folder_brackets,
            |ui| &mut ui.confirm_drop,
            |ui| &mut ui.keep_marks,
            |ui| &mut ui.rename_selects_extension,
        ];
        for (index, switch) in switches.into_iter().enumerate() {
            let mut settings = Settings::default();
            *switch(&mut settings.ui) = true;
            store.save(&settings).expect("save switch");
            let mut expected = [false; 6];
            expected[index] = true;
            assert_eq!(values(&store.load().expect("reload").ui), expected);
        }
    }

    #[test]
    fn mouse_back_button_defaults_round_trips_and_validates() {
        use quickthorn_api::MouseBackButton;

        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let loaded = store.load().expect("absent mouse_back_button defaults");
        assert_eq!(loaded.ui.mouse_back_button, MouseBackButton::Previous);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        for choice in [MouseBackButton::Parent, MouseBackButton::Previous] {
            let expected = Settings {
                ui: UiSettings {
                    mouse_back_button: choice,
                    ..UiSettings::default()
                },
                ..Settings::default()
            };
            store.save(&expected).expect("save mouse_back_button");
            let on_disk = std::fs::read_to_string(store.path()).expect("read saved settings");
            assert!(on_disk.contains(&format!("mouse_back_button = \"{}\"", choice.as_str())));
            let reloaded = store.load().expect("reload mouse_back_button");
            assert_eq!(reloaded.ui.mouse_back_button, choice);
        }

        for bad in ["\"up\"", "3"] {
            let (_dir, store) =
                store_with(&format!("version = 1\n[ui]\nmouse_back_button = {bad}\n"));
            let err = store
                .load()
                .expect_err("unknown mouse_back_button must fail");
            assert!(err.to_string().contains("ui.mouse_back_button"));
            assert!(err.to_string().contains("previous | parent"));
        }
    }

    #[test]
    fn clipboard_privacy_defaults_off_round_trips_and_validates() {
        use quickthorn_api::{ClipboardClearAfter, ClipboardSettings};

        let (_dir, store) = store_with("version = 1\n");
        let loaded = store.load().expect("absent [clipboard] defaults");
        assert_eq!(loaded.clipboard, ClipboardSettings::default());
        assert_eq!(loaded.clipboard.clear_after.delay(), None);
        assert!(!loaded.clipboard.skip_history);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        for (clear_after, skip_history) in ClipboardClearAfter::ALL
            .into_iter()
            .zip([true, false, true, false])
        {
            let expected = ClipboardSettings {
                clear_after,
                skip_history,
            };
            store
                .save(&Settings {
                    clipboard: expected,
                    ..Settings::default()
                })
                .expect("save [clipboard]");
            let on_disk = std::fs::read_to_string(store.path()).expect("read saved settings");
            assert!(on_disk.contains(&format!("clear_after = \"{}\"", clear_after.as_str())));
            assert_eq!(
                store.load().expect("reload [clipboard]").clipboard,
                expected
            );
        }

        for bad in ["\"2h\"", "30"] {
            let (_dir, store) =
                store_with(&format!("version = 1\n[clipboard]\nclear_after = {bad}\n"));
            let err = store.load().expect_err("unknown clear_after must fail");
            assert!(err.to_string().contains("clipboard.clear_after"));
            assert!(err.to_string().contains("off, 30s, 1m or 5m"));
        }
    }

    #[test]
    fn update_checks_default_on_and_round_trip() {
        for source in ["version = 1\n", "version = 1\n[updates]\n"] {
            let (_dir, store) = store_with(source);
            assert!(store.load().expect("absent updates.check").updates.check);
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let off = quickthorn_api::UpdatesSettings { check: false };
        store
            .save(&Settings {
                updates: off,
                ..Settings::default()
            })
            .expect("save [updates]");
        assert_eq!(store.load().expect("reload [updates]").updates, off);
        let (_dir, store) = store_with("version = 1\n[updates]\ncheck = \"no\"\n");
        assert!(store.load().is_err(), "a typo must not switch checks on");
    }

    #[test]
    fn row_hover_and_color_default_round_trip_and_validate() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let loaded = store.load().expect("absent row_hover settings default");
        assert!(loaded.ui.row_hover);
        assert_eq!(
            loaded.ui.row_hover_color,
            quickthorn_api::RowHoverColorChoice::Subtle
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        for color in [
            quickthorn_api::RowHoverColorChoice::Subtle,
            quickthorn_api::RowHoverColorChoice::Teal,
            quickthorn_api::RowHoverColorChoice::Green,
            quickthorn_api::RowHoverColorChoice::Purple,
            quickthorn_api::RowHoverColorChoice::Rose,
        ] {
            let expected = Settings {
                ui: UiSettings {
                    row_hover: false,
                    row_hover_color: color,
                    ..UiSettings::default()
                },
                ..Settings::default()
            };
            store.save(&expected).expect("save row hover settings");
            let on_disk = std::fs::read_to_string(store.path()).expect("read saved settings");
            assert!(on_disk.contains("row_hover = false"));
            assert!(on_disk.contains(&format!("row_hover_color = \"{}\"", color.as_str())));
            let reloaded = store.load().expect("reload row hover settings");
            assert!(!reloaded.ui.row_hover);
            assert_eq!(reloaded.ui.row_hover_color, color);
        }

        let (_dir, bad_color) = store_with("version = 1\n[ui]\nrow_hover_color = \"gold\"\n");
        let err = bad_color
            .load()
            .expect_err("unknown row_hover_color must fail");
        assert!(err.to_string().contains("ui.row_hover_color"));
    }

    #[test]
    fn pinned_commands_default_round_trip_and_validate() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let loaded = store.load().expect("absent pinned_commands defaults empty");
        assert!(loaded.ui.pinned_commands.is_empty());

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let expected = Settings {
            ui: UiSettings {
                pinned_commands: vec!["user:git-status".to_owned(), "vcs.git.commit".to_owned()],
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&expected).expect("save pinned_commands");
        let reloaded = store.load().expect("reload pinned_commands");
        assert_eq!(reloaded.ui.pinned_commands, expected.ui.pinned_commands);

        let (_dir, bad_pin) = store_with("version = 1\n[ui]\npinned_commands = [\"bad id!\"]\n");
        let err = bad_pin
            .load()
            .expect_err("invalid pinned_commands entry must fail");
        assert!(err.to_string().contains("ui.pinned_commands"));
    }

    #[test]
    fn selection_style_and_opacity_default_round_trip_and_validate() {
        let (_dir, store) = store_with("version = 1\n[ui]\ntheme = \"dark\"\n");
        let loaded = store.load().expect("absent selection settings default");
        assert_eq!(loaded.ui.selection_style, SelectionStyleChoice::Fill);
        assert_eq!(loaded.ui.selection_opacity, SELECTION_OPACITY_DEFAULT);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        for style in [
            SelectionStyleChoice::Fill,
            SelectionStyleChoice::Square,
            SelectionStyleChoice::Bar,
            SelectionStyleChoice::Minimal,
        ] {
            let expected = Settings {
                ui: UiSettings {
                    selection_style: style,
                    selection_opacity: 40,
                    ..UiSettings::default()
                },
                ..Settings::default()
            };
            store.save(&expected).expect("save");
            let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
            assert!(on_disk.contains(&format!("selection_style = \"{}\"", style.as_str())));
            assert!(on_disk.contains("selection_opacity = 40"));
            assert_eq!(store.load().expect("reload"), expected);
        }

        let (_bad_style_dir, bad_style) =
            store_with("version = 1\n[ui]\nselection_style = \"neon\"\n");
        let err = bad_style.load().expect_err("invalid style must fail");
        assert!(err.to_string().contains("ui.selection_style"));

        for invalid in [0_i64, 14, 101] {
            let (_bad_op_dir, bad_op) = store_with(&format!(
                "version = 1\n[ui]\nselection_opacity = {invalid}\n"
            ));
            let err = bad_op.load().expect_err("out-of-range opacity must fail");
            assert!(err.to_string().contains("ui.selection_opacity"));
        }
    }

    #[test]
    fn icon_preferences_validate_disk_and_store_invariants() {
        for entry in [
            "file_icon_set = 'unknown'",
            "file_icon_set = 'imported'",
            "toolbar_icon_set = 'imported'",
            "folder_color = 'blue'",
            "icon_pack = { image = 'M 1 1 L 2' }",
            "icon_pack = { file = 'M 1 1 Z' }",
        ] {
            let (_dir, store) = store_with(&format!("version = 1\n[ui]\n{entry}\n"));
            assert!(store.load().is_err(), "{entry}");
        }
        let (_dir, store) = store_with("version = 1\n[ui]\n");
        let mut settings = store.load().unwrap();
        assert_eq!(settings.ui.file_icon_set, quickthorn_api::IconSet::Outline);
        assert_eq!(
            settings.ui.toolbar_icon_set,
            quickthorn_api::IconSet::Outline
        );
        settings
            .ui
            .icon_pack
            .insert("code".into(), "M 6 8 H 58 V 56 Z ".repeat(100));
        assert!(store.save(&settings).is_err());
    }

    #[test]
    fn enrichment_settings_default_safely_validate_and_persist() {
        let (_dir, store) = store_with("version = 1\n");
        let loaded = store.load().expect("load defaults");
        assert!(!loaded.ui.auto_view);
        assert_eq!(
            loaded.ui.thumbnail_size,
            quickthorn_api::ThumbnailSize::Medium
        );
        assert_eq!(loaded.ui.thumbnail_cache_max_mb, THUMBNAIL_CACHE_DEFAULT_MB);
        assert_eq!(
            loaded.ui.default_column_set,
            quickthorn_api::ColumnSetId::Default
        );
        assert!(!loaded.vcs.git, "Git status stays opt-in");

        let expected = Settings {
            ui: UiSettings {
                auto_view: true,
                thumbnail_size: quickthorn_api::ThumbnailSize::Large,
                thumbnail_cache_max_mb: 200,
                default_column_set: quickthorn_api::ColumnSetId::Media,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&expected).expect("save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read");
        assert!(on_disk.contains("thumbnail_size = \"large\""));
        assert!(on_disk.contains("default_column_set = \"media\""));
        let reloaded = store.load().expect("reload");
        assert_eq!(reloaded.ui, expected.ui);

        for (body, key) in [
            (
                "version = 1\n[ui]\nthumbnail_size = \"huge\"\n",
                "ui.thumbnail_size",
            ),
            (
                "version = 1\n[ui]\ndefault_column_set = \"exif\"\n",
                "ui.default_column_set",
            ),
        ] {
            let (_dir, store) = store_with(body);
            match store.load() {
                Err(SettingsError::InvalidChoice { key: found, .. }) => assert_eq!(found, key),
                other => panic!("{key}: expected InvalidChoice, got {other:?}"),
            }
        }
        for value in [7, 1025] {
            let (_dir, store) = store_with(&format!(
                "version = 1\n[ui]\nthumbnail_cache_max_mb = {value}\n"
            ));
            assert!(matches!(
                store.load(),
                Err(SettingsError::InvalidRange { key, .. }) if key == "ui.thumbnail_cache_max_mb"
            ));
        }
    }

    #[test]
    fn unknown_icon_size_value_fails_naming_key_and_set_and_writes_nothing() {
        let (_dir, store) = store_with("version = 1\n[ui]\nicon_size = \"huge\"\n");
        let before = std::fs::read_to_string(store.path()).expect("read fixture");

        let err = store.load().expect_err("an out-of-set icon size must fail");

        match &err {
            SettingsError::InvalidChoice {
                key,
                value,
                expected,
            } => {
                assert_eq!(key, "ui.icon_size");
                assert_eq!(value, "huge");
                assert_eq!(expected, "small | medium | large");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
        assert_eq!(
            std::fs::read_to_string(store.path()).expect("read after refusal"),
            before,
            "a refused value must leave the stored file untouched"
        );
    }

    #[test]
    fn icon_size_and_density_are_independent_in_every_combination() {
        let densities = [
            DensityChoice::Compact,
            DensityChoice::Default,
            DensityChoice::Comfortable,
        ];
        let sizes = [
            IconSizeChoice::Small,
            IconSizeChoice::Medium,
            IconSizeChoice::Large,
        ];
        for density in densities {
            for icon_size in sizes {
                let dir = tempfile::tempdir().expect("tempdir");
                let store = SettingsStore::at(dir.path().join("settings.toml"));
                let wanted = Settings {
                    ui: UiSettings {
                        density,
                        icon_size,
                        ..UiSettings::default()
                    },
                    ..Settings::default()
                };
                store.save(&wanted).expect("save");
                let reloaded = store.load().expect("reload");
                assert_eq!(
                    (reloaded.ui.density, reloaded.ui.icon_size),
                    (density, icon_size),
                    "neither value may be adjusted to accommodate the other"
                );
            }
        }
    }

    #[test]
    fn a_ui_key_this_build_does_not_know_is_ignored_rather_than_refused() {
        // The same additive rule that lets `ui.icon_size` arrive inside schema
        // version 1 also means an older build reading a newer file ignores it.
        let (_dir, store) = store_with(
            "version = 1\n[ui]\nicon_size = \"large\"\nsome_future_key = \"whatever\"\n",
        );
        let settings = store.load().expect("an unknown ui key is not an error");
        assert_eq!(settings.ui.icon_size, IconSizeChoice::Large);
    }

    #[test]
    fn round_trip_save_and_load_preserves_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            ui: UiSettings {
                theme: ThemeChoice::NightQuickthorn,
                first_run_seen: true,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save");
        assert_eq!(store.load().expect("load"), settings);
    }

    #[test]
    fn first_save_creates_file_with_version_and_all_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("settings.toml");
        let store = SettingsStore::at(&path);
        // Only first_run_seen changed; theme stays at its default — the spec's
        // "first run writes defaults on first save" scenario requires the
        // untouched field to still land in the file.
        store
            .save(&Settings {
                ui: UiSettings {
                    first_run_seen: true,
                    ..UiSettings::default()
                },
                ..Settings::default()
            })
            .expect("save");

        let on_disk = std::fs::read_to_string(&path).expect("read saved file");
        assert!(
            on_disk.contains("version = 1"),
            "saved file must carry the schema version, got:\n{on_disk}"
        );
        assert!(
            on_disk.contains("theme = \"system\""),
            "untouched fields must be written at their defaults, got:\n{on_disk}"
        );
        assert!(on_disk.contains("first_run_seen = true"), "got:\n{on_disk}");
    }

    #[test]
    fn save_is_atomic_no_temp_file_left_behind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        store.save(&Settings::default()).expect("save");

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name() != "settings.toml")
            .collect();
        assert!(
            leftovers.is_empty(),
            "a completed save must leave no temp files, got: {leftovers:?}"
        );
        // The landed file is a complete document, not a partial write.
        assert_eq!(
            store.load().expect("saved file parses fully"),
            Settings::default()
        );
    }

    #[test]
    fn stale_temp_file_from_interrupted_save_does_not_break_load_or_save() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.toml");
        let store = SettingsStore::at(&path);
        store
            .save(&Settings {
                ui: UiSettings {
                    theme: ThemeChoice::Dark,
                    first_run_seen: false,
                    ..UiSettings::default()
                },
                ..Settings::default()
            })
            .expect("initial save");
        // Simulate a crash mid-save: a truncated temp file left behind.
        std::fs::write(dir.path().join("settings.toml.tmp"), "version = [")
            .expect("write stale tmp");

        assert_eq!(
            store.load().expect("load ignores stale temp file").ui.theme,
            ThemeChoice::Dark,
            "the last complete file survives an interrupted save"
        );
        store
            .save(&Settings::default())
            .expect("save over stale tmp");
        assert_eq!(store.load().expect("load"), Settings::default());
    }

    /// `ui.theme_cycle`'s selection rule (phase-7 task 4.1): system → dark →
    /// light → night-quickthorn → system. Every transition is asserted on the exact
    /// value only the correct step produces, so a reordered or skipping cycle
    /// fails here.
    #[test]
    fn theme_choice_next_walks_the_full_cycle_and_wraps() {
        assert_eq!(ThemeChoice::System.next(), ThemeChoice::Dark);
        assert_eq!(ThemeChoice::Dark.next(), ThemeChoice::Light);
        assert_eq!(ThemeChoice::Light.next(), ThemeChoice::NightQuickthorn);
        assert_eq!(ThemeChoice::NightQuickthorn.next(), ThemeChoice::System);
    }

    #[test]
    fn default_path_ends_with_settings_toml() {
        let path = default_path().expect("data_dir resolves on CI/dev hosts");
        assert_eq!(
            path.file_name().and_then(|s| s.to_str()),
            Some("settings.toml")
        );
    }

    #[test]
    fn phase4_quick_search_settings_default_and_round_trip_all_modes() {
        use quickthorn_api::QuickSearchMode;
        let dir = tempfile::tempdir().expect("settings dir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        assert_eq!(
            store.load().expect("legacy default").keymap.quick_search,
            QuickSearchMode::Typing
        );
        for mode in [
            QuickSearchMode::Typing,
            QuickSearchMode::CtrlAlt,
            QuickSearchMode::Off,
            QuickSearchMode::CommandLine,
        ] {
            let mut settings = Settings::default();
            settings.keymap.quick_search = mode;
            store.save(&settings).expect("save mode");
            assert_eq!(store.load().expect("load mode").keymap.quick_search, mode);
        }
        std::fs::write(
            store.path(),
            "version = 1\n[keymap]\nquick_search = 'invalid'\n",
        )
        .expect("invalid fixture");
        assert!(store.load().is_err());
    }

    // ---------------------------------------------------------- phase-7 1.2 ---

    /// A file written before the new sections existed — only `version` and
    /// `[ui]` — must keep loading, keep its `[ui]` values, and every new
    /// field must land at its own default (computed here, not quoted from
    /// the brief).
    #[test]
    fn legacy_ui_only_v1_file_loads_with_new_sections_defaulted() {
        let (_dir, store) =
            store_with("version = 1\n[ui]\ntheme = \"dark\"\nfirst_run_seen = true\n");
        let settings = store
            .load()
            .expect("pre-existing v1 [ui]-only file must keep loading");

        assert_eq!(settings.ui.theme, ThemeChoice::Dark);
        assert!(settings.ui.first_run_seen);

        assert_eq!(settings.keymap, KeymapSettings::default());
        assert_eq!(settings.tools, ToolsSettings::default());
        assert_eq!(settings.viewer, ViewerSettings::default());
        assert_eq!(settings.panel, PanelSettings::default());
        assert_eq!(settings.safety, SafetySettings::default());
    }

    #[test]
    fn keymap_section_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            keymap: KeymapSettings {
                quick_search: Default::default(),
                preset: KeymapPreset::VanillaTc,
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert_eq!(loaded.keymap.preset, KeymapPreset::VanillaTc);
        assert_eq!(loaded, settings);
    }

    #[test]
    fn tools_section_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            tools: ToolsSettings {
                terminal: Some(r"C:\Program Files\Terminal\terminal.exe".to_owned()),
                editor: "nvim".to_owned(),
                ..Default::default()
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert_eq!(loaded.tools.editor, "nvim");
        assert_eq!(loaded, settings);
    }

    #[test]
    fn viewer_section_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            viewer: ViewerSettings {
                default_mode: ViewerDefaultMode::Hex,
                wrap_f3: false,
                wrap_quick_view: false,
                maximized_f3: false,
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert_eq!(loaded.viewer.default_mode, ViewerDefaultMode::Hex);
        assert_eq!(loaded, settings);
    }

    #[test]
    fn viewer_wrap_settings_absent_default_false_and_round_trip_independently() {
        let (_dir, store) = store_with("version = 1\n[viewer]\ndefault_mode = \"text\"\n");
        let absent = store.load().expect("older viewer settings load");
        assert!(!absent.viewer.wrap_f3);
        assert!(!absent.viewer.wrap_quick_view);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            viewer: ViewerSettings {
                default_mode: ViewerDefaultMode::Text,
                wrap_f3: true,
                wrap_quick_view: false,
                maximized_f3: false,
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save viewer wrap settings");
        let loaded = store.load().expect("fresh load");
        assert!(loaded.viewer.wrap_f3);
        assert!(!loaded.viewer.wrap_quick_view);
        assert_eq!(loaded, settings);

        let on_disk = std::fs::read_to_string(store.path()).expect("read settings file");
        assert!(on_disk.contains("wrap_f3 = true"));
        assert!(on_disk.contains("wrap_quick_view = false"));
    }

    // ---------------------------------------------------------- v2-b 1.1 (viewer maximized_f3) ---

    #[test]
    fn maximized_f3_absent_defaults_false_and_round_trips_independently() {
        let (_dir, store) = store_with("version = 1\n[viewer]\ndefault_mode = \"text\"\n");
        let absent = store.load().expect("older viewer settings load");
        assert!(!absent.viewer.maximized_f3);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            viewer: ViewerSettings {
                maximized_f3: true,
                ..ViewerSettings::default()
            },
            ..Settings::default()
        };
        store.save(&settings).expect("save maximized_f3");
        let loaded = store.load().expect("fresh load");
        assert!(loaded.viewer.maximized_f3);
        assert!(
            !loaded.viewer.wrap_f3,
            "sibling field must stay at its own default"
        );
        assert!(
            !loaded.viewer.wrap_quick_view,
            "sibling field must stay at its own default"
        );
        assert_eq!(loaded, settings);

        let on_disk = std::fs::read_to_string(store.path()).expect("read settings file");
        assert!(on_disk.contains("maximized_f3 = true"));
    }

    #[test]
    fn panel_section_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        // Every field differs from its default so the round trip can't pass
        // by accident (e.g. sort_key/sort_direction picked to differ from
        // PanelSettings::default(), not just present).
        let settings = Settings {
            panel: PanelSettings {
                show_hidden: true,
                sort_key: quickthorn_api::SortKey::Size,
                sort_direction: quickthorn_api::SortDirection::Desc,
            },
            ..Settings::default()
        };
        assert_ne!(settings.panel, PanelSettings::default());
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert!(loaded.panel.show_hidden);
        assert_eq!(loaded.panel.sort_key, quickthorn_api::SortKey::Size);
        assert_eq!(
            loaded.panel.sort_direction,
            quickthorn_api::SortDirection::Desc
        );
        assert_eq!(loaded, settings);
    }

    #[test]
    fn safety_section_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            safety: SafetySettings {
                confirm_permanent_delete: false,
                ..SafetySettings::default()
            },
            ..Settings::default()
        };
        assert_ne!(settings.safety, SafetySettings::default());
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert!(!loaded.safety.confirm_permanent_delete);
        assert_eq!(loaded, settings);
    }

    #[test]
    fn elevated_retry_defaults_on_and_round_trips_without_changing_trash() {
        let (_dir, store) = store_with("version = 1\n[safety]\nconfirm_trash = false\n");
        let mut settings = store.load().expect("legacy file");
        assert!(settings.safety.offer_elevated_retry);
        settings.safety.offer_elevated_retry = false;
        store.save(&settings).expect("disable offer");
        let saved = store.load().expect("read safety settings");
        assert!(!saved.safety.offer_elevated_retry);
        assert!(!saved.safety.confirm_trash);
    }

    // ---------------------------------------------------- confirm-trash-delete 1.1 ---

    /// A pre-existing `[safety]` block that predates `confirm_trash` (only
    /// `confirm_permanent_delete` present) must still load, and the new
    /// field must take its own default (`true`) — the os-trash spec's
    /// "settings-store" delta: "a pre-existing v1 file whose `[safety]`
    /// lacks `confirm_trash` loads it as `true`".
    #[test]
    fn confirm_trash_absent_defaults_true_and_round_trips_independently() {
        let (_dir, store) = store_with("version = 1\n[safety]\nconfirm_permanent_delete = false\n");
        let absent = store
            .load()
            .expect("legacy [safety] without confirm_trash loads");
        assert!(
            absent.safety.confirm_trash,
            "absent confirm_trash takes its own default (true), independent of \
             the sibling field's value"
        );
        assert!(
            !absent.safety.confirm_permanent_delete,
            "sibling field must still carry its explicit value"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let settings = Settings {
            safety: SafetySettings {
                confirm_trash: false,
                ..SafetySettings::default()
            },
            ..Settings::default()
        };
        assert_ne!(settings.safety, SafetySettings::default());
        store.save(&settings).expect("save");
        let loaded = store.load().expect("load");
        assert!(!loaded.safety.confirm_trash);
        assert!(
            loaded.safety.confirm_permanent_delete,
            "sibling field must stay at its own default"
        );
        assert_eq!(loaded, settings);

        let on_disk = std::fs::read_to_string(store.path()).expect("read settings file");
        assert!(on_disk.contains("confirm_trash = false"));
    }

    #[test]
    fn first_save_writes_every_new_section_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        store.save(&Settings::default()).expect("save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read saved file");
        for needle in [
            "[keymap]",
            "preset = \"quickthorn-default\"",
            "[tools]",
            "editor = \"\"",
            "[viewer]",
            "default_mode = \"auto\"",
            "[panel]",
            "show_hidden = false",
            "sort_key = \"name\"",
            "sort_direction = \"asc\"",
            "[safety]",
            "confirm_permanent_delete = true",
            "confirm_trash = true",
        ] {
            assert!(
                on_disk.contains(needle),
                "expected `{needle}` in saved file, got:\n{on_disk}"
            );
        }
    }

    #[test]
    fn unknown_keymap_preset_fails_naming_key_and_value() {
        let (_dir, store) = store_with("version = 1\n[keymap]\npreset = \"emacs\"\n");
        let err = store.load().expect_err("unknown keymap preset must fail");
        match &err {
            SettingsError::InvalidChoice { key, value, .. } => {
                assert_eq!(key, "keymap.preset");
                assert_eq!(value, "emacs");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
        assert!(
            err.to_string().contains("keymap.preset"),
            "error must name the offending key, got: {err}"
        );
    }

    #[test]
    fn unknown_viewer_default_mode_fails_naming_key_and_value() {
        let (_dir, store) = store_with("version = 1\n[viewer]\ndefault_mode = \"image\"\n");
        let err = store
            .load()
            .expect_err("out-of-set viewer default_mode must fail");
        match &err {
            SettingsError::InvalidChoice { key, value, .. } => {
                assert_eq!(key, "viewer.default_mode");
                assert_eq!(value, "image");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
        assert!(err.to_string().contains("viewer.default_mode"));
    }

    #[test]
    fn unknown_panel_sort_key_fails_naming_key_and_value() {
        let (_dir, store) = store_with("version = 1\n[panel]\nsort_key = \"owner\"\n");
        let err = store.load().expect_err("out-of-set sort_key must fail");
        match &err {
            SettingsError::InvalidChoice { key, value, .. } => {
                assert_eq!(key, "panel.sort_key");
                assert_eq!(value, "owner");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
        assert!(err.to_string().contains("panel.sort_key"));
    }

    #[test]
    fn unknown_panel_sort_direction_fails_naming_key_and_value() {
        let (_dir, store) = store_with("version = 1\n[panel]\nsort_direction = \"sideways\"\n");
        let err = store
            .load()
            .expect_err("out-of-set sort_direction must fail");
        match &err {
            SettingsError::InvalidChoice { key, value, .. } => {
                assert_eq!(key, "panel.sort_direction");
                assert_eq!(value, "sideways");
            }
            other => panic!("expected SettingsError::InvalidChoice, got {other:?}"),
        }
        assert!(err.to_string().contains("panel.sort_direction"));
    }

    /// The panel's own default ordering (`ListingTable::default`, in
    /// `crate::listing`) is `(SortKey::Name, SortDirection::Asc)` — the
    /// settings default must match so introducing the setting does not
    /// silently change current behavior for a file that predates it.
    #[test]
    fn panel_defaults_match_listing_table_default_sort() {
        let (default_key, default_direction) = crate::listing::ListingTable::empty().sort();
        let panel_key = match default_key {
            crate::listing::SortKey::Name => quickthorn_api::SortKey::Name,
            crate::listing::SortKey::Ext => quickthorn_api::SortKey::Ext,
            crate::listing::SortKey::Size => quickthorn_api::SortKey::Size,
            crate::listing::SortKey::Mtime => quickthorn_api::SortKey::Mtime,
        };
        let panel_direction = match default_direction {
            crate::listing::SortDirection::Asc => quickthorn_api::SortDirection::Asc,
            crate::listing::SortDirection::Desc => quickthorn_api::SortDirection::Desc,
        };
        assert_eq!(PanelSettings::default().sort_key, panel_key);
        assert_eq!(PanelSettings::default().sort_direction, panel_direction);
    }

    // ---------------------------------------------------------- v2-b 1.1 ---

    #[test]
    fn pane_split_defaults_and_round_trips_in_v1() {
        let default = Settings::default();
        assert_eq!(default.ui.pane_split_percent, PANE_SPLIT_DEFAULT_PERCENT);

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let fixture_percent =
            PANE_SPLIT_MIN_PERCENT + (PANE_SPLIT_MAX_PERCENT - PANE_SPLIT_MIN_PERCENT) / 3;
        let settings = Settings {
            ui: UiSettings {
                pane_split_percent: fixture_percent,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&settings).expect("valid split saves");

        let on_disk = std::fs::read_to_string(store.path()).expect("read saved settings");
        let parsed: toml::Value = toml::from_str(&on_disk).expect("saved settings are TOML");
        assert_eq!(
            parsed["version"].as_integer(),
            Some(i64::from(SCHEMA_VERSION))
        );
        assert_eq!(
            parsed["ui"]["pane_split_percent"].as_integer(),
            Some(i64::from(fixture_percent))
        );
        assert_eq!(
            store
                .load()
                .expect("load valid split")
                .ui
                .pane_split_percent,
            fixture_percent
        );
    }

    /// UX-23: column widths are absent by default, round-trip as a nested
    /// `[ui.column_widths]` table, and an out-of-range width is refused
    /// naming its column without writing anything.
    #[test]
    fn column_widths_default_absent_round_trip_and_validate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        assert_eq!(Settings::default().ui.column_widths, None);
        store.save(&Settings::default()).expect("defaults save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read");
        assert!(
            !on_disk.contains("column_widths"),
            "absent widths are not written"
        );

        let widths = quickthorn_api::ColumnWidths {
            ext: COLUMN_WIDTH_MIN_PX + 40,
            size: COLUMN_WIDTH_MIN_PX + 70,
            modified: COLUMN_WIDTH_MAX_PX - 400,
        };
        let settings = Settings {
            ui: UiSettings {
                column_widths: Some(widths),
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&settings).expect("valid widths save");
        let on_disk = std::fs::read_to_string(store.path()).expect("read");
        let parsed: toml::Value = toml::from_str(&on_disk).expect("TOML");
        assert_eq!(
            parsed["ui"]["column_widths"]["modified"].as_integer(),
            Some(i64::from(widths.modified))
        );
        assert_eq!(store.load().expect("load").ui.column_widths, Some(widths));

        let too_narrow = i64::from(COLUMN_WIDTH_MIN_PX) - 1;
        let too_wide = i64::from(COLUMN_WIDTH_MAX_PX) + 1;
        for (column, ext, modified) in [("ext", too_narrow, 128), ("modified", 64, too_wide)] {
            let source = format!(
                "version = {SCHEMA_VERSION}\n[ui.column_widths]\next = {ext}\nsize = 80\nmodified = {modified}\n"
            );
            let err = store
                .save_source(&source)
                .expect_err("out-of-range width refused");
            let expected = format!("ui.column_widths.{column}");
            assert!(
                matches!(&err, SettingsError::InvalidRange { key, .. } if *key == expected),
                "{err:?}"
            );
        }
        assert_eq!(
            store.load().expect("load after refusals").ui.column_widths,
            Some(widths),
            "a refused source writes nothing"
        );
    }

    #[test]
    fn pane_split_out_of_bounds_loads_are_typed_refusals() {
        let invalid_values = [-1_i64, i64::from(PANE_SPLIT_MAX_PERCENT) + 1];
        for invalid in invalid_values {
            let body =
                format!("version = {SCHEMA_VERSION}\n[ui]\npane_split_percent = {invalid}\n");
            let (_dir, store) = store_with(&body);
            let err = store.load().expect_err("out-of-bounds split must fail");
            assert!(
                matches!(
                    &err,
                    SettingsError::InvalidRange { key, value, min, max }
                        if key == "ui.pane_split_percent"
                            && *value == invalid
                            && *min == i64::from(PANE_SPLIT_MIN_PERCENT)
                            && *max == i64::from(PANE_SPLIT_MAX_PERCENT)
                ),
                "expected typed range error for fixture {invalid}, got {err:?}"
            );
            assert!(err.to_string().contains("ui.pane_split_percent"));
        }
    }

    #[test]
    fn invalid_pane_split_save_leaves_existing_file_unchanged() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let initial = Settings {
            ui: UiSettings {
                theme: ThemeChoice::Dark,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&initial).expect("write initial fixture");
        let before = std::fs::read(store.path()).expect("read initial fixture");

        for invalid in [
            PANE_SPLIT_MIN_PERCENT
                .checked_sub(1)
                .expect("minimum is positive"),
            PANE_SPLIT_MAX_PERCENT
                .checked_add(1)
                .expect("maximum fits u8"),
        ] {
            let candidate = Settings {
                ui: UiSettings {
                    pane_split_percent: invalid,
                    first_run_seen: !initial.ui.first_run_seen,
                    ..initial.ui.clone()
                },
                ..initial.clone()
            };
            let err = store
                .save(&candidate)
                .expect_err("invalid split must reject the whole save");
            assert!(err.to_string().contains("ui.pane_split_percent"));
            assert_eq!(
                std::fs::read(store.path()).expect("read after refusal"),
                before,
                "invalid split {invalid} must not write any candidate field"
            );
        }
    }

    #[test]
    fn legacy_ui_only_v1_defaults_the_pane_split() {
        let legacy_theme = ThemeChoice::Dark;
        let body = format!(
            "version = {SCHEMA_VERSION}\n[ui]\ntheme = \"{}\"\nfirst_run_seen = true\n",
            legacy_theme.as_str()
        );
        let (_dir, store) = store_with(&body);
        let loaded = store.load().expect("legacy v1 settings keep loading");
        assert_eq!(loaded.ui.theme, legacy_theme);
        assert_eq!(loaded.ui.pane_split_percent, PANE_SPLIT_DEFAULT_PERCENT);
    }

    #[test]
    fn older_v1_reader_ignores_the_new_pane_split_key() {
        #[derive(Deserialize)]
        struct LegacyDoc {
            version: u32,
            ui: LegacyUi,
        }
        #[derive(Deserialize)]
        struct LegacyUi {
            theme: String,
            first_run_seen: bool,
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        let fixture = Settings {
            ui: UiSettings {
                folder_tree: quickthorn_api::FolderTreeLayout::Off,
                context_menu: quickthorn_api::ContextMenuMode::System,
                mouse_back_button: quickthorn_api::MouseBackButton::Parent,
                right_click_selects: true,
                exact_sizes: true,
                date_format: "MM/DD/YY".to_owned(),
                time_format: quickthorn_api::TimeFormat::Hours12,
                folder_brackets: true,
                confirm_drop: true,
                keep_marks: true,
                rename_selects_extension: true,
                theme: ThemeChoice::Light,
                first_run_seen: true,
                pane_split_percent: PANE_SPLIT_MAX_PERCENT,
                fn_bar_hidden: false,
                command_dock: true,
                density: DensityChoice::Default,
                icon_size: IconSizeChoice::Medium,
                cursor_style: CursorStyleChoice::Outline,
                selection_style: SelectionStyleChoice::Fill,
                selection_opacity: SELECTION_OPACITY_DEFAULT,
                row_hover: true,
                row_hover_color: quickthorn_api::RowHoverColorChoice::Subtle,
                file_icon_set: Default::default(),
                toolbar_icon_set: Default::default(),
                folder_color: String::new(),
                native_app_icons: true,
                icon_pack: Default::default(),
                pinned_commands: Vec::new(),
                column_widths: None,
                ..UiSettings::default()
            },
            ..Settings::default()
        };
        store.save(&fixture).expect("new binary saves v1 settings");
        let on_disk = std::fs::read_to_string(store.path()).expect("read new v1 file");
        let legacy: LegacyDoc = toml::from_str(&on_disk)
            .expect("old serde reader without deny_unknown_fields ignores new key");
        assert_eq!(legacy.version, SCHEMA_VERSION);
        assert_eq!(legacy.ui.theme, fixture.ui.theme.as_str());
        assert_eq!(legacy.ui.first_run_seen, fixture.ui.first_run_seen);
    }

    #[test]
    fn git_preference_defaults_off_and_persists_both_states() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        std::fs::write(store.path(), "version = 1\n").expect("legacy settings");
        let mut settings = store.load().expect("load legacy settings");
        assert!(!settings.vcs.git);
        for enabled in [true, false, true] {
            settings.vcs.git = enabled;
            store.save(&settings).expect("save Git preference");
            assert_eq!(store.load().expect("read Git preference").vcs.git, enabled);
        }
    }

    #[test]
    fn committed_settings_example_matches_complete_defaults() {
        let example = include_str!("../settings.toml.example");
        let example_doc: toml::Value = toml::from_str(example).expect("example is valid TOML");

        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));
        std::fs::write(store.path(), example).expect("write example fixture");
        // The example lists Outline; only new Windows profiles start with System.
        let mut defaults = Settings::default();
        defaults.ui.file_icon_set = quickthorn_api::IconSet::Outline;
        assert_eq!(store.load().expect("load example"), defaults);

        store.save(&defaults).expect("serialize defaults");
        let generated = std::fs::read_to_string(store.path()).expect("read defaults");
        let generated_doc: toml::Value = toml::from_str(&generated).expect("defaults are TOML");
        assert_eq!(
            example_doc, generated_doc,
            "example must list every default field"
        );
    }

    #[test]
    fn open_created_file_in_editor_defaults_false_and_persists_across_reload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));

        assert!(!Settings::default().tools.open_created_file_in_editor);

        std::fs::write(store.path(), "version = 1\n[tools]\neditor = \"vim\"\n")
            .expect("write legacy tools section without open_created_file_in_editor");
        let loaded_missing = store.load().expect("missing field must default false");
        assert!(!loaded_missing.tools.open_created_file_in_editor);
        assert_eq!(loaded_missing.tools.editor, "vim");

        let mut updated = loaded_missing;
        updated.tools.open_created_file_in_editor = true;
        store.save(&updated).expect("save updated settings");
        let reloaded = store.load().expect("reload updated settings");
        assert!(reloaded.tools.open_created_file_in_editor);
        assert_eq!(reloaded.tools.editor, "vim");
    }

    #[test]
    fn vcs_quick_actions_defaults_true_and_is_independent_of_cli_switches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SettingsStore::at(dir.path().join("settings.toml"));

        assert!(Settings::default().vcs.quick_actions);
        assert!(!Settings::default().vcs.git);
        assert!(!Settings::default().vcs.svn);

        // Legacy settings with no [vcs] section or with only git/svn must default quick_actions = true.
        std::fs::write(
            store.path(),
            "version = 1\n[vcs]\ngit = false\nsvn = false\n",
        )
        .expect("write legacy vcs settings");
        let mut settings = store.load().expect("load legacy vcs settings");
        assert!(settings.vcs.quick_actions);
        assert!(!settings.vcs.git);
        assert!(!settings.vcs.svn);

        settings.vcs.quick_actions = false;
        store.save(&settings).expect("save quick_actions=false");
        let reloaded = store.load().expect("reload quick_actions=false");
        assert!(!reloaded.vcs.quick_actions);
        assert!(!reloaded.vcs.git);
        assert!(!reloaded.vcs.svn);

        let (before, after) = store
            .preview_update(quickthorn_api::Command::SetVcsQuickActionsEnabled { enabled: true })
            .expect("preview SetVcsQuickActionsEnabled");
        assert!(!before.vcs.quick_actions);
        assert!(after.vcs.quick_actions);

        let update_cmd: quickthorn_api::Command = serde_json::from_value(serde_json::json!({
            "UpdateSettings": {
                "vcs_quick_actions": true
            }
        }))
        .expect("deserialize UpdateSettings with vcs_quick_actions");
        let (_, after_dock) = store
            .preview_update(update_cmd)
            .expect("preview UpdateSettings with dock.vcs_quick_actions");
        assert!(after_dock.vcs.quick_actions);
    }
}
