use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{CmdlineRunState, PaneSide, Query, QueryResult};
use quickthorn_platform::shell::{FakeShellRun, FakeShellRunner, OutputChunk, OutputStream};
use quickthorn_platform::terminal::FakeTerminal;
use ratatui::{backend::TestBackend, Terminal};

use super::{App, FeedOutcome, UiMode};

fn key(app: &mut App, code: KeyCode) -> FeedOutcome {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn focus(app: &mut App) {
    let outcome = app.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    assert!(
        matches!(outcome, FeedOutcome::Executed { ref id } if id == "cmdline.focus"),
        "focus did not open the dock: {outcome:?}"
    );
}

fn type_line(app: &mut App, line: &str) {
    for ch in line.chars() {
        key(app, KeyCode::Char(ch));
    }
}

fn screen(app: &mut App) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("terminal");
    let frame = terminal.draw(|frame| app.draw(frame)).expect("draw");
    (0..24)
        .map(|y| {
            (0..100)
                .map(|x| frame.buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn command_dock_keys_keep_independent_drafts_and_return_to_the_invoking_pane() {
    let dir = tempfile::tempdir().expect("folder");
    let mut app = crate::test_support::open_isolated_app(dir.path());
    key(&mut app, KeyCode::Tab);
    assert_eq!(
        app.workspace_snapshot().unwrap().active_side,
        PaneSide::Right
    );
    focus(&mut app);
    type_line(&mut app, "right-draft q");
    assert!(!app.should_quit);
    assert!(screen(&mut app).contains("right-draft"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), &UiMode::Normal);
    assert_eq!(
        app.workspace_snapshot().unwrap().active_side,
        PaneSide::Right
    );
    key(&mut app, KeyCode::Tab);
    focus(&mut app);
    assert!(!screen(&mut app).contains("right-draft"));
    type_line(&mut app, "left-draft");
    key(&mut app, KeyCode::Esc);
    assert!(screen(&mut app).contains("left-draft"));
    app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
    focus(&mut app);
    assert!(!screen(&mut app).contains("left-draft"));
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Tab);
    focus(&mut app);
    assert!(screen(&mut app).contains("right-draft"));
}

#[test]
fn command_dock_confirmation_is_disarmed_even_when_an_edit_is_reversed() {
    let dir = tempfile::tempdir().expect("folder");
    let mut app = crate::test_support::open_isolated_app(dir.path());
    let runner = Arc::new(FakeShellRunner::new([FakeShellRun::Pending {
        chunks: vec![],
    }]));
    app.shell()
        .with_workspace_mut(|ws, _| ws.set_shell_runner(runner.clone()));
    focus(&mut app);
    type_line(&mut app, "git reset --hard");
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        FeedOutcome::NeedsConfirmation { .. }
    ));
    assert!(screen(&mut app).contains("Runs outside Quickthorn Undo"));
    key(&mut app, KeyCode::Char('x'));
    key(&mut app, KeyCode::Backspace);
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        FeedOutcome::NeedsConfirmation { .. }
    ));
    assert!(runner.requests().is_empty());
    assert!(matches!(
        key(&mut app, KeyCode::Enter),
        FeedOutcome::Executed { .. }
    ));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(request) = runner.requests().first() {
            assert_eq!(request.line, "git reset --hard");
            break;
        }
        assert!(Instant::now() < deadline, "confirmed command did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    key(&mut app, KeyCode::Esc);
    focus(&mut app);
    assert!(screen(&mut app).contains("F3  Output"));
    key(&mut app, KeyCode::F(3));
    assert_eq!(app.mode(), &UiMode::CommandOutput);
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        FeedOutcome::Executed { ref id } if id == "cmdline.stop"
    ));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !app.shell().with_workspace(|ws, registry, keymap| {
        let result = quickthorn_core::handle_query(Some(ws), registry, keymap, Query::CmdlineRuns);
        matches!(result, Ok(QueryResult::CmdlineRuns(runs)) if runs.runs[0].state == CmdlineRunState::Stopped)
    }) {
        assert!(Instant::now() < deadline, "core did not stop the captured run");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        screen(&mut app).contains("Running"),
        "draw must use cached output until a run event"
    );
    key(&mut app, KeyCode::Esc);
    app.report_attached_status(Ok(("Attached command exited 3".into(), true)));
    let rendered = screen(&mut app);
    assert!(rendered.contains("Last capture: Stopped"), "{rendered}");
    assert!(rendered.contains("Attached command exited 3"), "{rendered}");
    focus(&mut app);
    assert!(screen(&mut app).contains("F3  Output (Stopped)"));
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app).contains("Command Output  |  Stopped"));
}

#[test]
fn command_dock_output_refreshes_on_run_events_and_escape_returns_to_the_pane() {
    let dir = tempfile::tempdir().expect("folder");
    let mut app = crate::test_support::open_isolated_app(dir.path());
    let runner = Arc::new(FakeShellRunner::new([FakeShellRun::Output {
        chunks: vec![OutputChunk {
            stream: OutputStream::Stdout,
            bytes: format!("mock output{}last-visible\n", "x".repeat(125)).into_bytes(),
        }],
        exit_code: 4,
    }]));
    app.shell()
        .with_workspace_mut(|ws, _| ws.set_shell_runner(runner.clone()));
    let events = app.shell().subscribe();
    key(&mut app, KeyCode::Tab);
    let before = app.workspace_snapshot().unwrap();
    focus(&mut app);
    type_line(&mut app, "fixture-command");
    key(&mut app, KeyCode::Enter);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        app.handle_events(
            events
                .drain()
                .into_iter()
                .filter_map(quickthorn_core::to_api_event),
        );
        let rendered = screen(&mut app);
        if rendered.contains("Exited 4") {
            assert!(rendered.contains("mock output"));
            break;
        }
        assert!(Instant::now() < deadline, "{rendered}");
        std::thread::sleep(Duration::from_millis(10));
    }
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), &UiMode::Normal);
    let after = app.workspace_snapshot().unwrap();
    assert_eq!(after.active_side, before.active_side);
    assert_eq!(after.right.active_tab, before.right.active_tab);
    assert!(!screen(&mut app).contains("mock output"));
    assert_eq!(runner.requests().len(), 1);
    focus(&mut app);
    key(&mut app, KeyCode::F(3));
    assert!(screen(&mut app).contains("mock output"));
    assert!(!screen(&mut app).contains("last-visible"));
    key(&mut app, KeyCode::Right);
    assert!(screen(&mut app).contains("last-visible"));
}

#[test]
fn command_dock_shift_enter_hands_the_exact_line_to_the_pane_terminal() {
    let dir = tempfile::tempdir().expect("folder");
    let right = dir.path().join("attached-fixture");
    let left = dir.path().join("initial-left");
    std::fs::create_dir(&right).unwrap();
    std::fs::create_dir(&left).unwrap();
    let mut app = crate::test_support::open_isolated_app(&left);
    let terminal = Arc::new(FakeTerminal::new());
    app.shell()
        .with_workspace_mut(|ws, _| ws.set_terminal_launcher(terminal.clone()));

    key(&mut app, KeyCode::Tab);
    focus(&mut app);
    type_line(&mut app, "cd ../attached-fixture");
    let outcome = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(outcome, FeedOutcome::Executed { .. }),
        "{outcome:?}"
    );
    focus(&mut app);
    type_line(&mut app, "echo interactive ");
    app.handle_key(KeyEvent::new(
        KeyCode::Char('>'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    ));
    type_line(&mut app, " result.txt");
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)),
        FeedOutcome::Executed { ref id } if id == "cmdline.run_in_terminal"
    ));
    assert_eq!(app.mode(), &UiMode::Normal);
    let launches = terminal.launched_commands();
    assert_eq!(launches.len(), 1);
    assert!(launches[0].1.ends_with("attached-fixture"));
    assert_eq!(launches[0].2.line, "echo interactive > result.txt");
    assert_eq!(
        app.workspace_snapshot().unwrap().active_side,
        PaneSide::Right
    );
}

#[test]
fn command_dock_tab_cycles_original_argument_matches_and_preserves_suffix() {
    let dir = tempfile::tempdir().expect("folder");
    std::fs::write(dir.path().join("alpha.txt"), "").unwrap();
    std::fs::write(dir.path().join("alpine.txt"), "").unwrap();
    let mut app = crate::test_support::open_isolated_app(dir.path());
    focus(&mut app);
    type_line(&mut app, "echo al tail");
    for _ in 0..5 {
        key(&mut app, KeyCode::Left);
    }
    key(&mut app, KeyCode::Tab);
    assert!(screen(&mut app).lines().any(|line| {
        line.contains("echo ") && line.contains("alpha.txt") && line.contains(" tail")
    }));
    key(&mut app, KeyCode::Tab);
    assert!(screen(&mut app).lines().any(|line| {
        line.contains("echo ") && line.contains("alpine.txt") && line.contains(" tail")
    }));
    key(&mut app, KeyCode::Tab);
    assert!(screen(&mut app).lines().any(|line| {
        line.contains("echo ") && line.contains("alpha.txt") && line.contains(" tail")
    }));
}

#[test]
fn command_dock_history_picker_enter_selects_and_second_enter_runs() {
    let dir = tempfile::tempdir().expect("folder");
    let mut app = crate::test_support::open_isolated_app(dir.path());
    let runner = Arc::new(FakeShellRunner::new([FakeShellRun::Output {
        chunks: Vec::new(),
        exit_code: 0,
    }]));
    app.shell()
        .with_workspace_mut(|ws, _| ws.set_shell_runner(runner.clone()));
    focus(&mut app);
    type_line(&mut app, "echo recent");
    let first_run = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(first_run, FeedOutcome::Executed { .. }),
        "{first_run:?}"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !app.shell().with_workspace(|ws, registry, keymap| {
        let result = quickthorn_core::handle_query(
            Some(ws),
            registry,
            keymap,
            Query::CmdlineHistory {
                pane: PaneSide::Left,
                prefix: None,
                limit: 50,
            },
        );
        matches!(result, Ok(QueryResult::CmdlineHistory(history)) if !history.entries.is_empty())
    }) {
        assert!(Instant::now() < deadline, "history entry was not written");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The history is written before the command starts.
    while runner.requests().is_empty() {
        assert!(Instant::now() < deadline, "the command did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    key(&mut app, KeyCode::Esc);
    let history = KeyEvent::new(KeyCode::F(8), KeyModifiers::ALT);
    app.handle_key(history);
    assert!(screen(&mut app).contains("Enter  Recall"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode(), &UiMode::CommandDock);
    assert!(screen(&mut app).contains("echo recent"));
    assert_eq!(runner.requests().len(), 1);
    let recalled_run = key(&mut app, KeyCode::Enter);
    assert!(
        matches!(recalled_run, FeedOutcome::Executed { .. }),
        "{recalled_run:?}"
    );
}

#[test]
fn command_line_typing_mode_starts_the_command_line_from_the_file_list() {
    let dir = tempfile::tempdir().expect("folder");
    let mut app = crate::test_support::open_isolated_app_with_settings(
        dir.path(),
        "version=1\n[keymap]\nquick_search='command_line'\n",
    );
    type_line(&mut app, "echo typed");
    assert_eq!(app.mode(), &UiMode::CommandDock);
    assert!(screen(&mut app).contains("echo typed"));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), &UiMode::Normal);
}
