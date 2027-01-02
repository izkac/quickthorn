//! Terminal Settings. Core owns the store; this screen only presents it.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{ChordResolution, ThemeChoice as ApiTheme};
use quickthorn_core::{Chord, KeymapPreset, Settings, SettingsStore, ThemeChoice};
use ratatui::backend::TestBackend;
use ratatui::style::Style;
use ratatui::Terminal;

use super::{App, FeedOutcome};
use crate::theme::TuiTheme;

const SECTIONS: [&str; 4] = ["Appearance", "Keymap", "Tools", "General"];
const SAMPLE_CURSOR: &str = "Sample report.txt";
const SAMPLE_SELECTED: &str = "Sample notes.txt";
const SAMPLE_PLAIN: &str = "Sample plans";

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn render(app: &mut App, width: u16, height: u16) -> ratatui::buffer::Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
    let frame = terminal.draw(|frame| app.draw(frame)).expect("draw");
    frame.buffer.clone()
}

fn screen_of(buffer: &ratatui::buffer::Buffer) -> String {
    let mut screen = String::new();
    for y in 0..buffer.area.height {
        if y > 0 {
            screen.push('\n');
        }
        for x in 0..buffer.area.width {
            screen.push_str(buffer[(x, y)].symbol());
        }
    }
    screen
}

fn render_screen(app: &mut App, width: u16, height: u16) -> String {
    screen_of(&render(app, width, height))
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("alpha.txt"), b"alpha").expect("alpha");
    std::fs::write(dir.path().join("beta.txt"), b"beta").expect("beta");
    dir
}

fn settings_path(app: &App) -> PathBuf {
    app.shell.with_workspace(|ws, _, _| {
        ws.settings_store()
            .expect("settings store")
            .path()
            .to_path_buf()
    })
}

fn load_settings(app: &App) -> Settings {
    app.shell
        .with_workspace(|ws, _, _| ws.settings_store().expect("settings store").load().unwrap())
}

fn theme_label(theme: ThemeChoice) -> &'static str {
    match theme {
        ThemeChoice::System => "System",
        ThemeChoice::Dark => "Dark",
        ThemeChoice::Light => "Daylight",
        ThemeChoice::NightQuickthorn => "Night Quickthorn",
    }
}

fn open_settings(app: &mut App) {
    assert_eq!(
        app.handle_chord(Chord::from_str("Ctrl+P").expect("Ctrl+P")),
        FeedOutcome::Executed {
            id: "palette.open".into()
        }
    );
    for ch in "settings".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    let commands = app
        .palette
        .as_ref()
        .expect("palette")
        .commands()
        .iter()
        .map(|command| command.id.clone())
        .collect::<Vec<_>>();
    let target = commands
        .iter()
        .position(|id| id == "ui.settings_open")
        .expect("catalog lists Open Settings");
    let selected = app
        .palette
        .as_ref()
        .and_then(|palette| palette.selected_id())
        .and_then(|id| commands.iter().position(|command| command == id))
        .unwrap_or(0);
    let motion = if target >= selected {
        (KeyCode::Down, target - selected)
    } else {
        (KeyCode::Up, selected - target)
    };
    for _ in 0..motion.1 {
        app.handle_key(key(motion.0));
    }
    assert_eq!(
        app.palette
            .as_ref()
            .and_then(|palette| palette.selected_id()),
        Some("ui.settings_open")
    );
    app.handle_key(key(KeyCode::Enter));
}

fn section_marker(name: &str) -> String {
    format!("[{name}]")
}

fn line_index(screen: &str, needle: &str) -> Option<usize> {
    screen.lines().position(|line| line.contains(needle))
}

fn cell_style(buffer: &ratatui::buffer::Buffer, needle: &str) -> Style {
    for y in 0..buffer.area.height {
        let mut line = String::new();
        for x in 0..buffer.area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        if let Some(start) = line.find(needle) {
            return buffer[(u16::try_from(start).unwrap_or(0), y)].style();
        }
    }
    panic!("style cell `{needle}` missing:\n{}", screen_of(buffer));
}

fn open_with_source(root: &Path, source: &str) -> crate::test_support::IsolatedApp {
    crate::test_support::open_isolated_app_with_settings(root, source)
}

#[test]
fn settings_7_1_open_reads_shared_state_and_keeps_desktop_values() {
    let root = fixture();
    let source = "\
version = 1
[ui]
theme = \"light\"
density = \"comfortable\"
icon_size = \"large\"
first_run_seen = true
pane_split_percent = 61
fn_bar_hidden = true
[tools]
editor = \"original-editor\"
[safety]
confirm_trash = false
";
    let mut app = open_with_source(root.path(), source);
    let before = load_settings(&app);
    let workspace_before = app.workspace_snapshot().expect("workspace");
    open_settings(&mut app);

    assert!(
        format!("{:?}", app.mode()).contains("Settings"),
        "ui.settings_open must open a terminal Settings screen, mode {:?}",
        app.mode()
    );
    app.reset_query_counts();
    let buffer = render(&mut app, 80, 24);
    let screen = screen_of(&buffer);
    assert!(
        !screen.contains("alpha.txt"),
        "the sample must not list the live directory:\n{screen}"
    );
    assert_eq!(
        app.query_counts().list_window,
        0,
        "opening Settings must not query a live listing"
    );
    assert_eq!(
        app.workspace_snapshot().expect("workspace"),
        workspace_before
    );
    assert_eq!(load_settings(&app).ui.density, before.ui.density);
    assert_eq!(load_settings(&app).ui.icon_size, before.ui.icon_size);
    assert_eq!(load_settings(&app).ui.theme, before.ui.theme);
    assert!(screen.contains(&section_marker("Appearance")), "{screen}");
    for section in SECTIONS {
        assert!(screen.contains(section), "{section} missing:\n{screen}");
    }
    let theme_id = before.ui.theme.as_str();
    assert_ne!(theme_id, "daylight");
    assert!(screen.contains(theme_label(before.ui.theme)), "{screen}");
    assert!(
        screen.contains(&format!("[{theme_id}]")),
        "persisted theme id [{theme_id}] missing:\n{screen}"
    );
    assert!(screen.contains(before.ui.density.as_str()), "{screen}");
    assert!(screen.contains(before.ui.icon_size.as_str()), "{screen}");
    assert!(
        screen.contains(&before.ui.pane_split_percent.to_string()),
        "{screen}"
    );
    assert!(screen.contains("desktop-only"), "{screen}");
    assert!(screen.contains(SAMPLE_CURSOR), "{screen}");
    assert!(screen.contains(SAMPLE_SELECTED), "{screen}");
    assert!(screen.contains(SAMPLE_PLAIN), "{screen}");
    let theme = TuiTheme::from_choice(ApiTheme::Light);
    assert_eq!(cell_style(&buffer, SAMPLE_CURSOR).bg, theme.cursor.bg);
    assert_eq!(
        cell_style(&buffer, SAMPLE_CURSOR).add_modifier,
        theme.cursor.add_modifier
    );
    assert_ne!(theme.cursor, theme.selection);
    assert_eq!(cell_style(&buffer, SAMPLE_SELECTED).bg, theme.selection.bg);
    assert_eq!(cell_style(&buffer, SAMPLE_PLAIN).bg, theme.primary.bg);
}

#[test]
fn settings_7_1_keys_move_sections_and_search_owns_typing() {
    let root = fixture();
    let mut app = open_with_source(
        root.path(),
        "version = 1\n[ui]\ntheme = \"dark\"\ndensity = \"compact\"\n",
    );
    let workspace_before = app.workspace_snapshot().expect("workspace");
    open_settings(&mut app);
    let mut screen = render_screen(&mut app, 80, 24);
    for (index, section) in SECTIONS.iter().enumerate() {
        assert!(
            screen.contains(&section_marker(section)),
            "section {section}:\n{screen}"
        );
        if index + 1 != SECTIONS.len() {
            app.handle_key(key(KeyCode::Right));
            screen = render_screen(&mut app, 80, 24);
        }
    }
    assert!(
        screen.contains("Show hidden") || screen.contains("Hidden"),
        "{screen}"
    );
    app.handle_key(key(KeyCode::Left));
    screen = render_screen(&mut app, 80, 24);
    assert!(screen.contains(&section_marker("Tools")), "{screen}");
    assert!(screen.contains("Editor"), "{screen}");

    app.handle_key(key(KeyCode::Left));
    app.handle_key(key(KeyCode::Left));
    for ch in "density".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    screen = render_screen(&mut app, 80, 24);
    let density = load_settings(&app).ui.density.as_str();
    assert!(screen.contains(density), "{screen}");
    assert!(
        !screen.lines().any(|line| line.contains("Theme")),
        "search must hide non-matching fields:\n{screen}"
    );
    for _ in 0.."density".len() {
        app.handle_key(key(KeyCode::Backspace));
    }
    for ch in "zzzz-nomatch".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    screen = render_screen(&mut app, 80, 24);
    assert!(screen.contains("No matching settings"), "{screen}");

    for _ in 0.."zzzz-nomatch".len() {
        app.handle_key(key(KeyCode::Backspace));
    }
    app.handle_key(key(KeyCode::Char('q')));
    assert!(!app.should_quit, "q in search must not quit");
    app.handle_key(key(KeyCode::F(5)));
    assert_eq!(
        app.workspace_snapshot().expect("workspace"),
        workspace_before,
        "F5 in search must not copy"
    );
    assert!(
        format!("{:?}", app.mode()).contains("Settings"),
        "{:?}",
        app.mode()
    );
}

#[test]
fn settings_vcs_shortcuts_yield_to_actions_and_fields_on_resize() {
    let root = fixture();
    let mut app = crate::test_support::open_isolated_app(root.path());
    open_settings(&mut app);
    app.git_setting = Some(true);
    app.svn_setting = Some(false);

    let wide = render_screen(&mut app, 80, 24);
    let git = line_index(&wide, "Ctrl+G Disable Git").expect("Git shortcut");
    let svn = line_index(&wide, "Alt+G Enable SVN integration").expect("SVN shortcut");
    let actions = line_index(&wide, "Close Save Retry").expect("settings actions");
    assert_eq!(actions, 23, "{wide}");
    assert!(git < actions && svn < actions, "{wide}");

    app.handle_resize(24, 6);
    let narrow = render_screen(&mut app, 24, 6);
    assert_eq!(line_index(&narrow, "Close Save Retry"), Some(5), "{narrow}");
    assert!(narrow.contains(&section_marker("Appearance")), "{narrow}");
    assert!(
        narrow.contains("Search:") && narrow.contains("Theme"),
        "{narrow}"
    );
    assert!(
        !narrow.contains("Ctrl+G") && !narrow.contains("Alt+G"),
        "{narrow}"
    );
}

#[test]
fn settings_7_1_sample_rows_ignore_desktop_density_and_stay_reachable() {
    let root = fixture();
    let mut comfortable = open_with_source(
        root.path(),
        "version = 1\n[ui]\ndensity = \"comfortable\"\nicon_size = \"large\"\n",
    );
    let mut compact = open_with_source(
        root.path(),
        "version = 1\n[ui]\ndensity = \"compact\"\nicon_size = \"small\"\n",
    );
    let _ = render(&mut comfortable, 80, 24);
    let _ = render(&mut compact, 80, 24);
    let comfortable_rows = comfortable.page_rows.get();
    let compact_rows = compact.page_rows.get();
    assert!(comfortable_rows > 0 && compact_rows > 0);
    assert_eq!(
        comfortable_rows, compact_rows,
        "desktop density must not change terminal listing rows"
    );
    assert_ne!(
        load_settings(&comfortable).ui.density,
        load_settings(&compact).ui.density
    );
    assert_ne!(
        load_settings(&comfortable).ui.icon_size,
        load_settings(&compact).ui.icon_size
    );

    open_settings(&mut comfortable);
    open_settings(&mut compact);
    let wide_comfortable = render_screen(&mut comfortable, 80, 24);
    let wide_compact = render_screen(&mut compact, 80, 24);
    let comfortable_sample = [SAMPLE_CURSOR, SAMPLE_SELECTED, SAMPLE_PLAIN]
        .map(|name| line_index(&wide_comfortable, name));
    let compact_sample =
        [SAMPLE_CURSOR, SAMPLE_SELECTED, SAMPLE_PLAIN].map(|name| line_index(&wide_compact, name));
    assert!(
        comfortable_sample.iter().all(Option::is_some),
        "{wide_comfortable}"
    );
    assert_eq!(comfortable_sample, compact_sample);

    let minimum_height: u16 = 6;
    comfortable.handle_resize(24, minimum_height);
    let narrow = render_screen(&mut comfortable, 24, minimum_height);
    let lines: Vec<&str> = narrow.lines().collect();
    assert_eq!(lines.len(), usize::from(minimum_height));
    assert!(
        lines
            .last()
            .is_some_and(|line| line.contains("Close") && line.contains("Save")),
        "actions must stay on the last row:\n{narrow}"
    );
    assert!(narrow.contains(&section_marker("Appearance")), "{narrow}");
}

#[test]
fn settings_7_1_missing_file_is_defaults_and_resize_keeps_section_and_query() {
    let root = fixture();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let path = settings_path(&app);
    assert!(
        !path.exists(),
        "a missing settings file is the default case"
    );
    let defaults = load_settings(&app);
    assert_eq!(defaults.ui.theme, ThemeChoice::System);
    open_settings(&mut app);
    let screen = render_screen(&mut app, 80, 24);
    assert!(screen.contains(theme_label(defaults.ui.theme)), "{screen}");
    assert!(
        screen.contains(&format!("[{}]", defaults.ui.theme.as_str())),
        "{screen}"
    );
    assert!(
        !screen.contains("could not be parsed"),
        "missing file is not a broken file:\n{screen}"
    );

    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    for ch in "edit".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_resize(40, 12);
    let resized = render_screen(&mut app, 40, 12);
    assert!(resized.contains(&section_marker("Tools")), "{resized}");
    assert!(resized.contains("edit"), "{resized}");
    app.handle_resize(24, 6);
    let minimum = render_screen(&mut app, 24, 6);
    assert!(minimum.contains(&section_marker("Tools")), "{minimum}");
    assert!(minimum.contains("edit"), "{minimum}");
    assert!(
        minimum
            .lines()
            .last()
            .is_some_and(|line| line.contains("Close")),
        "{minimum}"
    );
}

#[test]
fn settings_7_1_night_quickthorn_id_is_not_renamed() {
    let root = fixture();
    let mut app = open_with_source(
        root.path(),
        "version = 1\n[ui]\ntheme = \"night-quickthorn\"\n",
    );
    let stored = load_settings(&app);
    open_settings(&mut app);
    let screen = render_screen(&mut app, 80, 24);
    assert_eq!(stored.ui.theme.as_str(), "night-quickthorn");
    assert!(screen.contains(theme_label(stored.ui.theme)), "{screen}");
    assert!(screen.contains("[night-quickthorn]"), "{screen}");
    assert!(!screen.contains("[daylight]"), "{screen}");
}

fn api_theme(theme: ThemeChoice) -> ApiTheme {
    match theme {
        ThemeChoice::System => ApiTheme::System,
        ThemeChoice::Dark => ApiTheme::Dark,
        ThemeChoice::Light => ApiTheme::Light,
        ThemeChoice::NightQuickthorn => ApiTheme::NightQuickthorn,
    }
}

fn ctrl_f(app: &App) -> String {
    match app
        .resolve_sequence(&["Ctrl+F".into()])
        .expect("Ctrl+F resolves")
    {
        ChordResolution::Command { id, .. } => id,
        other => panic!("Ctrl+F resolved to {other:?}"),
    }
}

fn editor_line(screen: &str) -> String {
    screen
        .lines()
        .find(|line| line.contains("Editor  "))
        .unwrap_or_else(|| panic!("editor line missing:\n{screen}"))
        .to_string()
}

#[test]
fn settings_7_2_daylight_save_preserves_unrelated_values_and_rereads() {
    let root = fixture();
    let source = "\
version = 1
[ui]
theme = \"dark\"
density = \"comfortable\"
icon_size = \"large\"
first_run_seen = true
[tools]
editor = \"original-editor\"
[safety]
confirm_trash = false
";
    let mut app = open_with_source(root.path(), source);
    let seeded = load_settings(&app);
    let expected = seeded.ui.theme.next();
    assert_ne!(seeded.ui.theme, expected);
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    let drafted = render_screen(&mut app, 80, 24);
    assert!(
        drafted.contains(theme_label(expected)),
        "draft label:\n{drafted}"
    );
    assert!(
        drafted.contains(&format!("[{}]", expected.as_str())),
        "draft id:\n{drafted}"
    );

    let path = settings_path(&app);
    let store = SettingsStore::at(&path);
    let mut external = store.load().expect("external load");
    external.tools.editor = "external-editor".into();
    external.safety.confirm_trash = !seeded.safety.confirm_trash;
    external.ui.first_run_seen = !seeded.ui.first_run_seen;
    store.save(&external).expect("external save");

    app.handle_key(ctrl('s'));
    let saved = render_screen(&mut app, 80, 24);
    assert!(saved.contains("Saved"), "{saved}");
    assert!(!saved.contains("Not saved"), "{saved}");
    let stored = load_settings(&app);
    assert_eq!(stored.ui.theme, expected);
    assert_eq!(stored.tools.editor, external.tools.editor);
    assert_eq!(stored.safety.confirm_trash, external.safety.confirm_trash);
    assert_eq!(stored.ui.first_run_seen, external.ui.first_run_seen);
    assert_eq!(stored.keymap.preset, seeded.keymap.preset);
    assert_eq!(stored.ui.density, seeded.ui.density);
    assert_eq!(stored.ui.icon_size, seeded.ui.icon_size);

    let text = std::fs::read_to_string(&path).expect("persisted settings");
    let mut reopened = open_with_source(root.path(), &text);
    open_settings(&mut reopened);
    let again = render_screen(&mut reopened, 80, 24);
    let reread = load_settings(&reopened);
    assert_eq!(reread.ui.theme, expected);
    assert!(again.contains(theme_label(reread.ui.theme)), "{again}");
    assert!(
        again.contains(&format!("[{}]", reread.ui.theme.as_str())),
        "{again}"
    );
    assert_eq!(reread.ui.density, seeded.ui.density);
    assert_eq!(reread.ui.icon_size, seeded.ui.icon_size);
}

#[test]
fn settings_7_2_failed_save_keeps_last_theme_and_retry_writes_the_draft() {
    let root = fixture();
    let mut app = open_with_source(
        root.path(),
        "version = 1\n[ui]\ntheme = \"dark\"\ndensity = \"compact\"\nicon_size = \"small\"\n",
    );
    let seeded = load_settings(&app);
    let expected = seeded.ui.theme.next();
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    let path = settings_path(&app);
    let blocker = path.with_file_name("settings.toml.tmp");
    std::fs::create_dir(&blocker).expect("block atomic save");
    app.handle_key(ctrl('s'));
    let failed = render(&mut app, 80, 24);
    let failed_screen = screen_of(&failed);
    assert!(failed_screen.contains("Not saved"), "{failed_screen}");
    assert!(failed_screen.contains("Retry"), "{failed_screen}");
    assert!(!failed_screen.contains("Saved"), "{failed_screen}");
    assert!(
        failed_screen.contains(&blocker.display().to_string()),
        "{failed_screen}"
    );
    assert_eq!(load_settings(&app).ui.theme, seeded.ui.theme);
    assert!(
        failed_screen.contains(theme_label(expected)),
        "{failed_screen}"
    );
    let persisted = TuiTheme::from_choice(api_theme(seeded.ui.theme));
    let drafted = TuiTheme::from_choice(api_theme(expected));
    assert_ne!(persisted.primary.bg, drafted.primary.bg);
    assert_eq!(failed[(0, 0)].style().bg, persisted.primary.bg);

    std::fs::remove_dir(&blocker).expect("unblock save");
    app.handle_key(ctrl('r'));
    let retried = render_screen(&mut app, 80, 24);
    assert!(retried.contains("Saved"), "{retried}");
    assert!(!retried.contains("Not saved"), "{retried}");
    let stored = load_settings(&app);
    assert_eq!(stored.ui.theme, expected);
    assert_eq!(stored.ui.density, seeded.ui.density);
    assert_eq!(stored.ui.icon_size, seeded.ui.icon_size);
    let shown = render(&mut app, 80, 24);
    assert_eq!(
        shown[(0, 0)].style().bg,
        TuiTheme::from_choice(api_theme(stored.ui.theme)).primary.bg
    );
}

#[test]
fn settings_7_2_malformed_file_stays_put_until_retry_rereads() {
    let root = fixture();
    let source = "version = 1\n[ui]\ntheme = \"neon\"\n";
    let mut app = open_with_source(root.path(), source);
    let path = settings_path(&app);
    open_settings(&mut app);
    let screen = render_screen(&mut app, 80, 24);
    assert!(screen.contains(&path.display().to_string()), "{screen}");
    assert!(screen.contains("ui.theme"), "{screen}");
    assert!(screen.contains("neon"), "{screen}");
    assert!(!screen.contains("Saved"), "{screen}");
    assert_eq!(std::fs::read_to_string(&path).expect("file"), source);

    let repaired = "version = 1\n[ui]\ntheme = \"light\"\n";
    std::fs::write(&path, repaired).expect("repair");
    app.handle_key(ctrl('r'));
    let reread = render_screen(&mut app, 80, 24);
    let stored = load_settings(&app);
    assert_eq!(stored.ui.theme.as_str(), "light");
    assert!(reread.contains(theme_label(stored.ui.theme)), "{reread}");
    assert!(!reread.contains("neon"), "{reread}");
}

#[test]
fn settings_7_2_editor_owns_keys_and_rejects_a_shell_command() {
    let root = fixture();
    let mut app = open_with_source(root.path(), "version = 1\n[tools]\neditor = \"\"\n");
    let before = app.workspace_snapshot().expect("workspace");
    let before_settings = load_settings(&app);
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Char('q')));
    app.handle_key(key(KeyCode::F(5)));
    assert!(!app.should_quit);
    assert_eq!(app.workspace_snapshot().expect("workspace"), before);
    assert!(
        format!("{:?}", app.mode()).contains("Settings"),
        "{:?}",
        app.mode()
    );
    let screen = render_screen(&mut app, 80, 24);
    assert!(
        editor_line(&screen).contains('q'),
        "editor draft:\n{screen}"
    );

    for ch in "vim;rm".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(ctrl('s'));
    let rejected = render_screen(&mut app, 80, 24);
    assert!(rejected.contains("not a shell command"), "{rejected}");
    assert!(editor_line(&rejected).contains("vim;rm"), "{rejected}");
    assert_eq!(
        load_settings(&app).tools.editor,
        before_settings.tools.editor
    );
    assert!(!rejected.contains("Saved"), "{rejected}");
}

#[test]
fn settings_external_terminal_saves_path_and_restores_automatic() {
    let root = fixture();
    let mut app = open_with_source(root.path(), "version = 1\n");
    open_settings(&mut app);
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Down,
        KeyCode::Down,
        KeyCode::Down,
    ] {
        app.handle_key(key(code));
    }
    let automatic = render_screen(&mut app, 100, 24);
    assert!(
        automatic.contains("> External terminal  (automatic)"),
        "{automatic}"
    );

    let program = if cfg!(windows) {
        r"C:\Terminal Tools\terminal.exe"
    } else {
        "/opt/Terminal Tools/terminal"
    };
    for ch in program.chars() {
        let modifiers = if ch.is_ascii_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        app.handle_key(KeyEvent::new(KeyCode::Char(ch), modifiers));
    }
    assert_eq!(load_settings(&app).tools.terminal, None);

    let store = SettingsStore::at(settings_path(&app));
    let mut external = store.load().expect("external load");
    external.tools.editor = "external-editor".into();
    external.tools.shell = Some("external-shell".into());
    store.save(&external).expect("external save");

    app.handle_key(ctrl('s'));
    let stored = load_settings(&app);
    assert_eq!(stored.tools.terminal.as_deref(), Some(program));
    assert_eq!(stored.tools.editor, external.tools.editor);
    assert_eq!(stored.tools.shell, external.tools.shell);
    let saved = render_screen(&mut app, 100, 24);
    assert!(
        saved.contains(&format!("> External terminal  {program}")),
        "{saved}"
    );
    assert!(saved.contains("Saved"), "{saved}");

    for _ in program.chars() {
        app.handle_key(key(KeyCode::Backspace));
    }
    app.handle_key(ctrl('s'));
    assert_eq!(load_settings(&app).tools.terminal, None);
    let cleared = render_screen(&mut app, 100, 24);
    assert!(
        cleared.contains("> External terminal  (automatic)"),
        "{cleared}"
    );
    assert!(cleared.contains("Saved"), "{cleared}");
}

#[test]
fn settings_7_2_capture_does_not_run_the_chord_and_escape_cancels() {
    let root = fixture();
    let mut app = open_with_source(root.path(), "version = 1\n");
    let before = app.workspace_snapshot().expect("workspace");
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    let armed = render_screen(&mut app, 80, 24);
    assert!(armed.contains("press a key"), "{armed}");
    app.handle_key(key(KeyCode::Esc));
    let cancelled = render_screen(&mut app, 80, 24);
    assert!(!cancelled.contains("press a key"), "{cancelled}");
    assert!(format!("{:?}", app.mode()).contains("Settings"));

    app.handle_key(key(KeyCode::Enter));
    let event = key(KeyCode::F(5));
    let chord = crate::chord::chord_from_key(event)
        .expect("F5 transcribes")
        .to_string();
    app.handle_key(event);
    let captured = render_screen(&mut app, 80, 24);
    assert!(captured.contains(&chord), "{captured}");
    assert!(!captured.contains("press a key"), "{captured}");
    assert_eq!(app.workspace_snapshot().expect("workspace"), before);
    assert!(!app.should_quit);
    assert!(format!("{:?}", app.mode()).contains("Settings"));
}

#[test]
fn settings_7_2_preset_save_refreshes_the_live_map() {
    let root = fixture();
    let mut app = open_with_source(
        root.path(),
        "version = 1\n[keymap]\npreset = \"quickthorn-default\"\n",
    );
    let before = ctrl_f(&app);
    let current = load_settings(&app).keymap.preset.as_str();
    let other = [KeymapPreset::QuickthornDefault, KeymapPreset::VanillaTc]
        .into_iter()
        .find(|preset| preset.as_str() != current)
        .expect("two presets");
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    let drafted = render_screen(&mut app, 80, 24);
    assert!(drafted.contains(other.as_str()), "{drafted}");
    app.handle_key(ctrl('s'));
    assert_eq!(load_settings(&app).keymap.preset, other);
    let text = std::fs::read_to_string(settings_path(&app)).expect("saved");
    let fresh = open_with_source(root.path(), &text);
    assert_eq!(ctrl_f(&app), ctrl_f(&fresh));
    assert_ne!(before, ctrl_f(&app));
}

#[test]
fn settings_7_2_keymap_diagnostic_follows_the_current_file() {
    let root = fixture();
    let broken =
        crate::test_support::open_isolated_app_with_keymap(root.path(), "bad = [ malformed");
    let keymap_path = broken.shell.with_workspace(|ws, _, _| {
        ws.user_keymap_store()
            .expect("store")
            .path()
            .display()
            .to_string()
    });
    let startup = broken
        .shell
        .keymap_error()
        .expect("startup keymap error")
        .to_string();
    assert!(
        startup.contains(&keymap_path),
        "startup diagnostic names the file: {startup}"
    );
    broken
        .shell
        .dispatch_command(quickthorn_api::Command::ResetKeymap { chord: None })
        .expect("reset repairs the file");
    assert!(broken.shell.keymap_error().is_some());
    let mut repaired = broken;
    open_settings(&mut repaired);
    repaired.handle_key(key(KeyCode::Right));
    let screen = render_screen(&mut repaired, 80, 24);
    assert!(
        !screen.contains(&keymap_path),
        "a repaired keymap must not stay broken on screen:\n{screen}"
    );

    let unreadable = crate::test_support::open_isolated_app_with_unreadable_keymap(root.path());
    let path = unreadable
        .shell
        .with_workspace(|ws, _, _| ws.user_keymap_store().expect("store").path().to_path_buf());
    let mut unreadable = unreadable;
    open_settings(&mut unreadable);
    unreadable.handle_key(key(KeyCode::Right));
    let broken_screen = render_screen(&mut unreadable, 80, 24);
    assert!(
        broken_screen.contains(&path.display().to_string()),
        "{broken_screen}"
    );
}

#[test]
fn settings_7_2_resize_keeps_section_query_draft_and_error() {
    let root = fixture();
    let mut app = open_with_source(root.path(), "version = 1\n[ui]\ntheme = \"dark\"\n");
    open_settings(&mut app);
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Right));
    for ch in "ed".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    app.handle_key(key(KeyCode::Down));
    for ch in "draft-token".chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
    let path = settings_path(&app);
    let blocker = path.with_file_name("settings.toml.tmp");
    std::fs::create_dir(&blocker).expect("block save");
    app.handle_key(ctrl('s'));
    app.handle_resize(30, 10);
    let screen = render_screen(&mut app, 30, 10);
    assert!(screen.contains(&section_marker("Tools")), "{screen}");
    assert!(screen.contains("ed"), "{screen}");
    assert!(screen.contains("draft-token"), "{screen}");
    assert!(screen.contains("Not saved"), "{screen}");
    std::fs::remove_dir(&blocker).ok();
}

const NO_TRUECOLOR_NOTE: &str = "No 24-bit color here, so only the desktop app shows this.";
const NO_COLOR_NOTE: &str = "No color here, so only the desktop app shows this.";
const SYSTEM_NOTE: &str = "System keeps your terminal's own colors.";
const BAD_CODE: &str = "Enter a color like #2A9D8F.";

/// The screen as one line of words, so a wrapped note reads as written.
fn words(screen: &str) -> String {
    screen.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Open Settings on a terminal with the given (24-bit color, colorless).
fn open_appearance(
    root: &Path,
    source: &str,
    caps: (bool, bool),
) -> crate::test_support::IsolatedApp {
    let mut app = open_with_source(root, source);
    app.theme_capabilities = Some(caps);
    open_settings(&mut app);
    app
}

/// Move down from where the focus is until `label` has it.
fn focus_field(app: &mut App, label: &str) {
    let marker = format!("> {label} ");
    for _ in 0..20 {
        if render_screen(app, 80, 24)
            .lines()
            .any(|line| line.starts_with(&marker))
        {
            return;
        }
        app.handle_key(key(KeyCode::Down));
    }
    panic!("no field {label}:\n{}", render_screen(app, 80, 24));
}

fn field_of(screen: &str, label: &str) -> String {
    screen
        .lines()
        .find(|line| line.get(2..).is_some_and(|rest| rest.starts_with(label)))
        .map(|line| words(line.get(2..).unwrap_or_default()))
        .unwrap_or_else(|| panic!("no {label}:\n{screen}"))
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        app.handle_key(key(KeyCode::Char(ch)));
    }
}

#[test]
fn appearance_look_fields_save_reopen_and_reset() {
    let root = fixture();
    let mut app = open_appearance(
        root.path(),
        "version = 1\n[ui]\ntheme = \"dark\"\ndensity = \"compact\"\n",
        (true, false),
    );
    for label in ["Style", "Accent color", "System dark theme"] {
        focus_field(&mut app, label);
        app.handle_key(key(KeyCode::Enter));
        assert!(render_screen(&mut app, 80, 24).contains("Saved"), "{label}");
    }
    let stored = load_settings(&app).ui;
    assert_eq!(stored.background.as_str(), "modern");
    assert_eq!(stored.accent, quickthorn_core::ACCENT_PRESETS[1]);
    assert_eq!(stored.system_dark_theme.as_str(), "night-quickthorn");
    assert_eq!(stored.density.as_str(), "compact");

    let text = std::fs::read_to_string(settings_path(&app)).expect("persisted");
    let mut reopened = open_appearance(root.path(), &text, (true, false));
    let screen = render_screen(&mut reopened, 80, 24);
    assert_eq!(field_of(&screen, "Theme"), "Theme Carbon [dark]");
    assert_eq!(field_of(&screen, "Style"), "Style Modern");
    assert_eq!(field_of(&screen, "Accent color"), "Accent color Teal");
    assert_eq!(
        field_of(&screen, "System dark theme"),
        "System dark theme Harbor"
    );
    focus_field(&mut reopened, "System dark theme");
    let focused = render_screen(&mut reopened, 80, 24);
    assert!(
        words(&focused)
            .contains("Used by the desktop app when Theme is System and the device is dark."),
        "{focused}"
    );
    for _ in 0..3 {
        reopened.handle_key(key(KeyCode::Up));
    }

    for label in ["Style", "Accent color", "System dark theme"] {
        focus_field(&mut reopened, label);
        reopened.handle_key(key(KeyCode::Char('0')));
    }
    let reset = load_settings(&reopened).ui;
    assert_eq!(reset.background.as_str(), "standard");
    assert_eq!(reset.accent, "brass");
    assert_eq!(reset.system_dark_theme.as_str(), "dark");
    let reset_screen = render_screen(&mut reopened, 80, 24);
    assert_eq!(field_of(&reset_screen, "Theme"), "Theme Dark [dark]");
    assert_eq!(field_of(&reset_screen, "Style"), "Style Standard");
    assert_eq!(
        field_of(&reset_screen, "Accent color"),
        "Accent color Brass"
    );
    assert_eq!(
        field_of(&reset_screen, "System dark theme"),
        "System dark theme Dark"
    );
}

#[test]
fn appearance_modern_theme_names_and_default_accent_label() {
    let root = fixture();
    for (theme, expected_theme) in [
        ("light", "Theme Porcelain [light]"),
        ("dark", "Theme Carbon [dark]"),
        ("night-quickthorn", "Theme Harbor [night-quickthorn]"),
        ("system", "Theme System [system]"),
    ] {
        let source = format!("version = 1\n[ui]\ntheme = \"{theme}\"\nbackground = \"modern\"\n");
        let mut app = open_appearance(root.path(), &source, (true, false));
        let screen = render_screen(&mut app, 80, 24);
        assert_eq!(field_of(&screen, "Theme"), expected_theme);
        assert_eq!(field_of(&screen, "Style"), "Style Modern");
        assert_eq!(
            field_of(&screen, "Accent color"),
            "Accent color Theme color"
        );
        assert_eq!(
            field_of(&screen, "System dark theme"),
            "System dark theme Carbon"
        );
    }

    // Legacy `soft` opens as Modern in Settings.
    let mut legacy = open_appearance(
        root.path(),
        "version = 1\n[ui]\ntheme = \"light\"\nbackground = \"soft\"\n",
        (true, false),
    );
    let legacy_screen = render_screen(&mut legacy, 80, 24);
    assert_eq!(field_of(&legacy_screen, "Theme"), "Theme Porcelain [light]");
    assert_eq!(field_of(&legacy_screen, "Style"), "Style Modern");
    assert_eq!(
        field_of(&legacy_screen, "Accent color"),
        "Accent color Theme color"
    );
}

#[test]
fn appearance_accent_enter_moves_through_the_named_colors() {
    let root = fixture();
    let mut app = open_appearance(root.path(), "version = 1\n", (true, false));
    focus_field(&mut app, "Accent color");
    let presets = quickthorn_core::ACCENT_PRESETS;
    for expected in presets.iter().skip(1).chain(presets.iter().take(1)) {
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(load_settings(&app).ui.accent, *expected);
    }
}

#[test]
fn appearance_custom_accent_entry_refusal_and_cancel() {
    let root = fixture();
    let mut app = open_appearance(root.path(), "version = 1\n", (true, false));
    focus_field(&mut app, "Accent color");

    app.handle_key(key(KeyCode::Char('c')));
    type_text(&mut app, "#2A9D8F");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(load_settings(&app).ui.accent, "#2a9d8f");
    let screen = render_screen(&mut app, 80, 24);
    assert_eq!(
        field_of(&screen, "Accent color"),
        "Accent color Custom #2a9d8f"
    );
    assert!(!screen.contains("Color code:"), "{screen}");

    // Enter leaves a custom color for Brass.
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(load_settings(&app).ui.accent, "brass");

    app.handle_key(key(KeyCode::Char('c')));
    type_text(&mut app, "#12zz");
    app.handle_key(key(KeyCode::Enter));
    let refused = render_screen(&mut app, 80, 24);
    assert!(refused.contains(BAD_CODE), "{refused}");
    assert!(refused.contains("Color code: #12zz_"), "{refused}");
    assert_eq!(load_settings(&app).ui.accent, "brass");

    app.handle_key(key(KeyCode::Esc));
    let cancelled = render_screen(&mut app, 80, 24);
    assert!(!cancelled.contains(BAD_CODE), "{cancelled}");
    assert!(!cancelled.contains("Color code:"), "{cancelled}");
    assert!(cancelled.contains("Accent color"), "Settings stays open");
    assert_eq!(load_settings(&app).ui.accent, "brass");

    // Only a plain c opens the entry.
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
    assert!(!render_screen(&mut app, 80, 24).contains("Color code:"));

    // The `#` may be left out.
    app.handle_key(key(KeyCode::Char('c')));
    type_text(&mut app, "AA3355");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(load_settings(&app).ui.accent, "#aa3355");
    app.handle_key(key(KeyCode::Char('0')));
    assert_eq!(load_settings(&app).ui.accent, "brass");
}

#[test]
fn date_and_time_formats_save_change_dates_and_reset() {
    let root = fixture();
    let mut app = open_appearance(
        root.path(),
        "version = 1\n[ui]\ndate_format = \"YY/MM/DD\"\n",
        (true, false),
    );
    focus_field(&mut app, "Date format");
    let field = field_of(&render_screen(&mut app, 80, 24), "Date format");
    assert!(
        field.starts_with("Date format YY/MM/DD (26/09/06) "),
        "{field}"
    );
    assert_eq!(crate::presentation::modified(Some(0)), "70/01/01");
    // A custom pattern steps to Standard, then to the first named pattern.
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(load_settings(&app).ui.date_format, "DD.MM.YYYY");
    assert_eq!(crate::presentation::modified(Some(0)), "01.01.1970");

    focus_field(&mut app, "Time format");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(load_settings(&app).ui.time_format.as_str(), "12h");
    assert_eq!(crate::presentation::time_of_day(50_700, false), "02:05 PM");

    app.handle_key(key(KeyCode::Char('0')));
    app.handle_key(key(KeyCode::Up));
    app.handle_key(key(KeyCode::Char('0')));
    let reset = load_settings(&app).ui;
    assert_eq!(reset.date_format, "standard");
    assert_eq!(reset.time_format.as_str(), "24h");
    assert_eq!(crate::presentation::modified(Some(0)), "1970-01-01");
}

#[test]
fn appearance_look_fields_are_found_by_search() {
    let root = fixture();
    for (query, label) in [
        ("style", "Style"),
        ("modern", "Style"),
        ("ui.background", "Style"),
        ("porcelain", "Theme"),
        ("carbon", "Theme"),
        ("harbor", "Theme"),
        ("accent", "Accent color"),
        ("color", "Accent color"),
        ("theme color", "Accent color"),
        ("ui.system_dark_theme", "System dark theme"),
        ("ui.date_format", "Date format"),
        ("clock", "Time format"),
    ] {
        let mut app = open_appearance(root.path(), "version = 1\n", (true, false));
        type_text(&mut app, query);
        let screen = render_screen(&mut app, 80, 24);
        assert!(field_of(&screen, label).starts_with(label), "{query}");
    }
}

#[test]
fn appearance_notes_show_only_where_a_choice_has_no_effect() {
    let root = fixture();
    let notes = [NO_TRUECOLOR_NOTE, NO_COLOR_NOTE, SYSTEM_NOTE];
    // (theme, background, accent, (24-bit, colorless), note, how many fields)
    for (theme, background, accent, caps, note, count) in [
        ("dark", "modern", "#2a9d8f", (true, false), "", 0),
        ("dark", "standard", "brass", (false, false), "", 0),
        // A named accent still shows as a named color.
        ("dark", "standard", "teal", (false, false), "", 0),
        (
            "dark",
            "modern",
            "teal",
            (false, false),
            NO_TRUECOLOR_NOTE,
            1,
        ),
        (
            "light",
            "standard",
            "#2a9d8f",
            (false, false),
            NO_TRUECOLOR_NOTE,
            1,
        ),
        (
            "light",
            "modern",
            "#2a9d8f",
            (false, false),
            NO_TRUECOLOR_NOTE,
            2,
        ),
        ("dark", "modern", "teal", (true, true), NO_COLOR_NOTE, 2),
        // Nothing was chosen, so there is nothing to explain yet.
        ("system", "standard", "brass", (true, false), "", 0),
        ("dark", "standard", "brass", (true, true), "", 0),
        ("system", "standard", "teal", (true, false), SYSTEM_NOTE, 1),
        (
            "system",
            "modern",
            "#2a9d8f",
            (false, false),
            SYSTEM_NOTE,
            2,
        ),
    ] {
        let source = format!(
            "version = 1\n[ui]\ntheme = \"{theme}\"\nbackground = \"{background}\"\naccent = \"{accent}\"\n"
        );
        let mut app = open_appearance(root.path(), &source, caps);
        let narrow = render_screen(&mut app, 60, 24);
        for candidate in notes.iter().filter(|note| narrow.contains(&note[..10])) {
            assert!(narrow.contains(candidate), "one line each: {narrow}");
        }
        let screen = words(&render_screen(&mut app, 80, 24));
        for candidate in notes {
            assert_eq!(
                screen.matches(candidate).count(),
                if candidate == note { count } else { 0 },
                "{theme} {background} {accent} {caps:?} {candidate}: {screen}"
            );
        }
    }
}

#[test]
fn appearance_system_note_shows_before_a_default_choice_is_changed() {
    let root = fixture();
    let mut app = open_appearance(root.path(), "version = 1\n", (true, false));
    for label in ["Style", "Accent color"] {
        focus_field(&mut app, label);
        let screen = words(&render_screen(&mut app, 80, 24));
        assert_eq!(screen.matches(SYSTEM_NOTE).count(), 1, "{label}: {screen}");
    }
}
