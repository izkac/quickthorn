#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{MountTable, VPath, VfsProvider};
use std::sync::Arc;

fn fixture() -> (
    crate::test_support::IsolatedApp,
    Arc<FakeVfs>,
    Arc<quickthorn_ops::Engine>,
    tempfile::TempDir,
) {
    fixture_kind(false, false)
}
fn fixture_kind(
    directory: bool,
    many: bool,
) -> (
    crate::test_support::IsolatedApp,
    Arc<FakeVfs>,
    Arc<quickthorn_ops::Engine>,
    tempfile::TempDir,
) {
    let tmp = tempfile::tempdir().unwrap();
    let app = crate::test_support::open_isolated_app(tmp.path());
    let builder = FakeVfs::builder().dir("/src").dir("/out").dir("/else");
    let builder = if directory {
        builder
            .dir("/src/chosen")
            .file_with_content("/src/chosen/child", b"nested payload")
    } else {
        builder.file_with_content("/src/chosen", b"payload bytes")
    };
    let builder = if many {
        builder.file_with_content("/src/second", b"second payload")
    } else {
        builder
    };
    let vfs = Arc::new(builder.build());
    let mut mounts = MountTable::new();
    mounts.mount(VPath::root(), vfs.clone());
    let mut ws = quickthorn_core::Workspace::new(
        mounts,
        VPath::parse("/src").unwrap(),
        VPath::parse("/out").unwrap(),
    )
    .unwrap();
    while !ws
        .column(PaneSide::Left)
        .active()
        .file()
        .unwrap()
        .session()
        .is_complete()
    {
        std::thread::yield_now();
    }
    ws.select_all().unwrap();
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            vfs.clone(),
            quickthorn_ops::ProviderIdentity::new("fake:tui-transfer"),
            quickthorn_ops::Journal::open(tmp.path().join("fake-queue.jsonl")).unwrap(),
            ws.job_event_sink(),
        )
        .unwrap(),
    );
    ws.attach_engine(engine.clone());
    app.shell.with_workspace_mut(|current, _| *current = ws);
    (app, vfs, engine, tmp)
}
#[test]
fn shift_f5_starts_with_the_source_itself() {
    for (many, destination) in [(false, "/src/chosen"), (true, "/src")] {
        let (mut app, _vfs, _engine, _tmp) = fixture_kind(false, many);
        app.handle_key(KeyEvent::new(KeyCode::F(5), KeyModifiers::SHIFT));
        let dialog = app.transfer_dialog.as_ref().expect("copy dialog");
        assert_eq!(dialog.draft.destination, destination);
        assert_eq!(
            dialog.draft.operation,
            quickthorn_api::TransferOperation::Copy
        );
    }
}
fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}
fn jobs(app: &App) -> usize {
    app.shell.with_workspace(|ws, reg, km| {
        match handle_query(Some(ws), reg, km, Query::Jobs).unwrap() {
            QueryResult::Jobs(jobs) => jobs.len(),
            other => panic!("unexpected {other:?}"),
        }
    })
}

#[test]
fn transfer_request_5_1_router_abandon_creates_nothing() {
    let (mut app, vfs, _engine, _tmp) = fixture();
    assert_eq!(jobs(&app), 0);
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    assert_eq!(jobs(&app), 0, "implicit copy must wait for the dialog");
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(jobs(&app), 0);
    assert!(vfs.read(&VPath::parse("/out/chosen").unwrap()).is_err());
}

#[test]
fn transfer_request_5_1_confirm_actual_move_once() {
    let (mut app, vfs, engine, _tmp) = fixture();
    app.route_resolved_command("file.move".into(), serde_json::Value::Null);
    assert_eq!(jobs(&app), 0, "move must remain hypothetical");
    for _ in quickthorn_testkit::tries() {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 32)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        app.handle_key(press(KeyCode::Enter));
        if jobs(&app) != 0 {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(jobs(&app), 1);
    for _ in quickthorn_testkit::tries() {
        if engine.jobs().iter().all(|j| j.state.is_terminal()) {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(
        vfs.read(&VPath::parse("/out/chosen").unwrap())
            .unwrap()
            .read_to_end()
            .unwrap(),
        b"payload bytes"
    );
    assert!(vfs.read(&VPath::parse("/src/chosen").unwrap()).is_err());
}

fn render(app: &mut App) -> String {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 32)).unwrap();
    let frame = terminal.draw(|frame| app.draw(frame)).unwrap();
    frame
        .buffer
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>()
}
fn wait_probe(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        app.poll_transfer();
        if app.transfer_worker.is_none() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("probe did not settle");
}
fn render_transfer(app: &mut App) -> String {
    let text = render(app);
    text[text.find('┌').unwrap()..text.rfind('┘').unwrap() + '┘'.len_utf8()].to_owned()
}

#[test]
fn transfer_request_5_3_known_unknown_summary_and_refused_editable_path() {
    let (mut app, vfs, _engine, _tmp) = fixture_kind(false, true);
    let sources = ["/src/chosen", "/src/second"];
    let bytes: usize = sources
        .iter()
        .map(|p| {
            vfs.read(&VPath::parse(p).unwrap())
                .unwrap()
                .read_to_end()
                .unwrap()
                .len()
        })
        .sum();
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    wait_probe(&mut app);
    let text = render_transfer(&mut app);
    assert!(text.contains(&format!("{} items", sources.len())), "{text}");
    assert!(text.contains(&format!("{bytes} bytes")), "{text}");
}
#[test]
fn transfer_request_5_3_refusal_stays_editable_without_job() {
    let (mut app, _vfs, _engine, _tmp) = fixture_kind(false, true);
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    for c in "/missing/".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    wait_probe(&mut app);
    let text = render_transfer(&mut app);
    assert!(text.contains("folder does not exist"), "{text}");
    app.handle_key(press(KeyCode::Enter));
    assert_eq!(jobs(&app), 0);
    for _ in "/missing/".chars() {
        app.handle_key(press(KeyCode::Backspace));
    }
    wait_probe(&mut app);
    assert!(!render_transfer(&mut app).contains("folder does not exist"));
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(jobs(&app), 0);
}
#[test]
fn transfer_request_5_3_directory_total_is_unknown() {
    let (mut directory_app, _vfs, _engine, _tmp) = fixture_kind(true, false);
    directory_app.route_resolved_command("file.move".into(), serde_json::Value::Null);
    wait_probe(&mut directory_app);
    let text = render_transfer(&mut directory_app);
    assert!(
        text.contains("Unknown"),
        "directory metadata is not recursive size: {text}"
    );
}

#[test]
fn transfer_request_5_2_displays_ambiguous_exact_path_and_renames_one_job() {
    let (mut app, vfs, engine, _tmp) = fixture();
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    for c in "/new name".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    for _ in quickthorn_testkit::tries() {
        app.poll_transfer();
        if app.transfer_worker.is_none() {
            break;
        }
        std::thread::yield_now();
    }
    let text = render(&mut app);
    assert!(
        text.contains("Exact path"),
        "must disclose the ambiguous new name: {text}"
    );
    assert_eq!(jobs(&app), 0);
    app.handle_key(press(KeyCode::Enter));
    for _ in quickthorn_testkit::tries() {
        render(&mut app);
        if engine.jobs().iter().any(|j| j.state.is_terminal()) {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(jobs(&app), 1);
    assert_eq!(
        vfs.read(&VPath::parse("/out/new name").unwrap())
            .unwrap()
            .read_to_end()
            .unwrap(),
        b"payload bytes"
    );
    assert_eq!(
        vfs.read(&VPath::parse("/src/chosen").unwrap())
            .unwrap()
            .read_to_end()
            .unwrap(),
        b"payload bytes"
    );
}

#[test]
fn transfer_request_5_4_full_path_keyboard_edit_repeat_and_focus_return() {
    let (mut app, vfs, _engine, _tmp) = fixture();
    let before = app.workspace_snapshot().unwrap().active_side;
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    for c in "/out/new namé".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    app.handle_key(press(KeyCode::Home));
    app.handle_key(press(KeyCode::Right));
    app.handle_key(press(KeyCode::End));
    app.handle_key(press(KeyCode::Left));
    app.handle_key(press(KeyCode::Delete));
    app.handle_key(press(KeyCode::Char('e')));
    wait_probe(&mut app);
    let text = render_transfer(&mut app);
    assert!(
        text.contains("/out/new name"),
        "full-path editing uses the active field: {text}"
    );
    let mut repeat = press(KeyCode::Enter);
    repeat.kind = crossterm::event::KeyEventKind::Repeat;
    app.handle_key(repeat);
    app.poll_transfer();
    assert_eq!(jobs(&app), 0);
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(*app.mode(), UiMode::Normal);
    assert_eq!(app.workspace_snapshot().unwrap().active_side, before);
    assert!(vfs.read(&VPath::parse("/out/new name").unwrap()).is_err());
}

fn blocked_probe_case(confirming: bool) {
    use quickthorn_testkit::{FaultRule, OpKind};
    use std::{sync::mpsc, time::Duration};
    let (mut app, vfs, engine, _tmp) = fixture();
    if confirming {
        app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
        // ADR-0141 reuses a proven directory preview. Exact targets still
        // require a fresh check, so exercise that off-lock confirmation path.
        for c in "/new leaf".chars() {
            app.handle_key(press(KeyCode::Char(c)));
        }
        wait_probe(&mut app);
    }
    let (rule, gate) = FaultRule::hang(OpKind::Metadata);
    vfs.schedule(rule.on_path(&VPath::parse("/out").unwrap()));
    let (returned_tx, returned_rx) = mpsc::sync_channel(1);
    let observer_gate = gate.clone();
    let observer = std::thread::spawn(move || {
        let entered = observer_gate.wait_until_entered(Duration::from_secs(5));
        let returned_before_release = returned_rx.recv_timeout(Duration::from_secs(10)).is_ok();
        observer_gate.release();
        (entered, returned_before_release)
    });
    if confirming {
        app.handle_key(press(KeyCode::Enter));
    } else {
        app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    }
    assert!(gate.wait_until_entered(Duration::from_secs(5)));
    // Input, workspace reads, real queue work and rendering remain usable while held.
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(jobs(&app), 0);
    app.route_resolved_command("file.move".into(), serde_json::Value::Null);
    app.handle_key(press(KeyCode::Char('/')));
    assert_eq!(jobs(&app), 0);
    let sibling = engine
        .submit(quickthorn_ops::JobSpec::new(
            quickthorn_ops::JobRequest::Copy {
                sources: vec![VPath::parse("/src/chosen").unwrap()],
                destination: VPath::parse("/else").unwrap(),
            },
            quickthorn_api::ConflictPolicy::Ask,
        ))
        .unwrap();
    for _ in quickthorn_testkit::tries() {
        if engine.job(sibling).unwrap().state.is_terminal() {
            break;
        }
        std::thread::yield_now();
    }
    assert_eq!(
        vfs.read(&VPath::parse("/else/chosen").unwrap())
            .unwrap()
            .read_to_end()
            .unwrap(),
        b"payload bytes"
    );
    assert!(render_transfer(&mut app).contains("Move"));
    // This token cannot exist while a synchronous provider call owns the pump.
    let _ = returned_tx.send(());
    let (entered, returned_before_release) = observer.join().unwrap();
    assert!(entered);
    assert!(
        returned_before_release,
        "provider work blocked the key/router pump"
    );
    wait_probe(&mut app);
    assert_eq!(
        jobs(&app),
        1,
        "only the unrelated real copy exists; the abandoned old probe created none"
    );
    assert!(
        render_transfer(&mut app).contains("Directory"),
        "old probe completion must validate the current owner/input"
    );
    assert!(vfs.read(&VPath::parse("/out/chosen").unwrap()).is_err());
    app.handle_key(press(KeyCode::Esc));
    for _ in quickthorn_testkit::tries() {
        if engine.jobs().iter().all(|j| j.state.is_terminal()) {
            break;
        }
        std::thread::yield_now();
    }
}

#[test]
fn transfer_request_5_4_validate_probe_keeps_pump_queue_and_current_owner_live() {
    blocked_probe_case(false);
}
#[test]
fn transfer_request_5_4_fresh_confirm_keeps_pump_queue_and_current_owner_live() {
    blocked_probe_case(true);
}

#[test]
fn transfer_request_5_4_cursor_and_actions_remain_visible_for_long_path() {
    let (mut app, _vfs, _engine, _tmp) = fixture();
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    for c in format!("/{}", "x".repeat(300)).chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    wait_probe(&mut app);
    let text = render_transfer(&mut app);
    assert!(
        text.contains('▏'),
        "the active destination has a visible insertion point: {text}"
    );
    assert!(
        text.contains("Esc Cancel"),
        "long input must not displace dismissal controls: {text}"
    );
    assert_eq!(jobs(&app), 0);
}

#[test]
fn transfer_request_5_4_busy_fresh_confirmation_retries_current_input_after_permit_returns() {
    let (mut app, _vfs, _engine, _tmp) = fixture();
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    wait_probe(&mut app);
    let capture = app.transfer_dialog.as_ref().unwrap().draft.capture;
    let external = app
        .shell
        .with_workspace_mut(|ws, _| ws.prepare_transfer_validation(capture, "/out".into()));
    assert!(external.requires_provider_work());
    app.handle_key(press(KeyCode::Enter));
    app.poll_transfer();
    assert!(render_transfer(&mut app).contains("previous destination check"));
    assert_eq!(jobs(&app), 0);
    drop(external);
    wait_probe(&mut app);
    let text = render_transfer(&mut app);
    assert!(
        !text.contains("previous destination check"),
        "returned admission must revalidate current input: {text}"
    );
    assert!(text.contains("Directory"));
    assert_eq!(jobs(&app), 0);
}

fn changed_interpretation_case(was_directory: bool) {
    let (mut app, vfs, engine, _tmp) = fixture();
    let source = VPath::parse("/src/chosen").unwrap();
    let destination = VPath::parse("/out/new leaf").unwrap();
    let payload = vfs.read(&source).unwrap().read_to_end().unwrap();
    if was_directory {
        vfs.mkdir(&destination).unwrap();
    }
    app.route_resolved_command("file.copy".into(), serde_json::Value::Null);
    for c in "/new leaf".chars() {
        app.handle_key(press(KeyCode::Char(c)));
    }
    wait_probe(&mut app);
    let capture = app.transfer_dialog.as_ref().unwrap().draft.capture;
    let before = if was_directory {
        "Directory:"
    } else {
        "Exact path:"
    };
    assert!(render_transfer(&mut app).contains(before));
    if was_directory {
        vfs.delete(&destination, quickthorn_vfs::DeleteMode::Single)
            .unwrap();
    } else {
        vfs.mkdir(&destination).unwrap();
    }
    app.handle_key(press(KeyCode::Enter));
    wait_probe(&mut app);
    if was_directory {
        // ADR-0141 preserves the already displayed Directory interpretation.
        // Acceptance closes the dialog; Preparing refuses the missing folder
        // rather than silently reinterpreting it as an exact output filename.
        assert!(app.transfer_dialog.is_none());
        assert_eq!(jobs(&app), 1);
        assert_eq!(
            engine.wait(engine.jobs()[0].id),
            Some(quickthorn_api::JobState::Failed)
        );
        assert!(vfs.read(&destination).is_err());
        assert_eq!(vfs.read(&source).unwrap().read_to_end().unwrap(), payload);
        return;
    }
    let text = render_transfer(&mut app);
    assert!(text.contains("meaning changed"), "{text}");
    assert!(
        text.contains(if was_directory {
            "Exact path:"
        } else {
            "Directory:"
        }),
        "{text}"
    );
    assert!(text.contains("/out/new leaf"), "{text}");
    assert_eq!(app.transfer_dialog.as_ref().unwrap().draft.capture, capture);
    assert_eq!(
        jobs(&app),
        0,
        "first changed-meaning confirmation is no job"
    );
    let target = if was_directory {
        destination.clone()
    } else {
        VPath::parse("/out/new leaf/chosen").unwrap()
    };
    assert!(
        vfs.read(&target).is_err(),
        "no transfer output after refusal"
    );
    app.poll_transfer();
    assert_eq!(jobs(&app), 0, "acknowledgement never auto-submits");
    app.handle_key(press(KeyCode::Enter));
    wait_probe(&mut app);
    assert_eq!(
        jobs(&app),
        1,
        "I1: second same-path Enter must create one job"
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !engine.jobs().iter().all(|j| j.state.is_terminal()) {
        assert!(std::time::Instant::now() < deadline, "copy did not settle");
        std::thread::yield_now();
    }
    assert_eq!(engine.jobs()[0].state, quickthorn_api::JobState::Completed);
    assert_eq!(vfs.read(&target).unwrap().read_to_end().unwrap(), payload);
    assert_eq!(vfs.read(&source).unwrap().read_to_end().unwrap(), payload);
    assert_eq!(*app.mode(), UiMode::Normal);
}

#[test]
fn transfer_request_5_4_i1_exact_path_to_directory_second_confirmation() {
    changed_interpretation_case(false);
}

#[test]
fn transfer_request_5_4_i1_removed_directory_is_not_reinterpreted_after_acceptance() {
    changed_interpretation_case(true);
}
