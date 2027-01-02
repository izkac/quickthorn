//! TUI History: filters, day headings and row actions (quickthorn-tui spec "TUI
//! History can be filtered, grouped by day and acted on"), driven through the
//! real key handler and renderer against an engine on a temporary folder.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{ConflictPolicy, ErrorPolicy, JobSubmission, VPathRepr};
use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, Instant};

const DAY_MS: i64 = 86_400_000;

fn press(app: &mut App, code: KeyCode) -> FeedOutcome {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn press_shift(app: &mut App, c: char) -> FeedOutcome {
    app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::SHIFT))
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn logical(path: &Path) -> VPathRepr {
    let canonical = std::fs::canonicalize(path).expect("canonical path");
    VPathRepr::from(
        quickthorn_vfs::VPath::from_os_path(&canonical)
            .expect("vpath")
            .to_string(),
    )
}

/// The host's own spelling of `path`, as a user would type it.
fn native(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).expect("canonical path");
    quickthorn_platform::native_names::display_path_text(&canonical.to_string_lossy()).into_owned()
}

fn submit(app: &App, submission: JobSubmission, conflict: ConflictPolicy) -> JobId {
    match app
        .shell
        .dispatch_command(Command::SubmitJob {
            submission,
            conflict,
            error: ErrorPolicy::Continue,
        })
        .expect("SubmitJob")
    {
        Some(QueryResult::JobQueued(id)) => id,
        other => panic!("expected JobQueued, got {other:?}"),
    }
}

fn copy(app: &App, sources: &[&Path], destination: &Path, conflict: ConflictPolicy) -> JobId {
    submit(
        app,
        JobSubmission::Copy {
            sources: sources.iter().map(|source| logical(source)).collect(),
            destination: logical(destination),
            options: Default::default(),
        },
        conflict,
    )
}

fn mkdir(app: &App, parent: &Path, name: &str) -> JobId {
    let path = format!("{}/{name}", logical(parent).as_str());
    submit(
        app,
        JobSubmission::Mkdir {
            path: VPathRepr::from(path),
        },
        ConflictPolicy::Fail,
    )
}

fn job(app: &App, id: JobId) -> JobInfo {
    match app
        .shell
        .with_workspace(|ws, reg, km| handle_query(Some(ws), reg, km, Query::Job { job: id }))
        .expect("Job query")
    {
        QueryResult::Job(Some(info)) => info,
        other => panic!("expected Job(Some) for {id}, got {other:?}"),
    }
}

fn wait_until(app: &App, id: JobId, done: impl Fn(&JobInfo) -> bool) -> JobInfo {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let info = job(app, id);
        if done(&info) {
            return info;
        }
        assert!(
            Instant::now() < deadline,
            "job {id} did not settle: {info:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn finished(app: &App, id: JobId) -> JobInfo {
    wait_until(app, id, |info| info.state.is_terminal())
}

fn lines(app: &mut App, width: u16, height: u16) -> Vec<String> {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    let frame = terminal.draw(|frame| app.draw(frame)).unwrap();
    (0..frame.area.height)
        .map(|y| {
            (0..frame.area.width)
                .map(|x| frame.buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect()
}

fn screen(app: &mut App) -> String {
    lines(app, 140, 36).join("\n")
}

fn open_history(app: &mut App) {
    assert_eq!(
        app.handle_chord(Chord::from_str("F2").expect("F2")),
        FeedOutcome::Executed {
            id: "queue.panel_open".to_string()
        }
    );
    press(app, KeyCode::Tab);
    assert_eq!(app.queue_view, QueueView::History);
    screen(app);
}

fn listed(app: &App) -> Vec<JobId> {
    app.queue_jobs.iter().map(|job| job.id).collect()
}

fn selected(app: &App) -> Option<JobId> {
    match app.mode() {
        UiMode::Jobs { selected, .. } => *selected,
        _ => None,
    }
}

/// The screen line holding job `id`'s row.
fn row_line(rows: &[String], id: JobId) -> usize {
    let marker = format!("#{id} ");
    rows.iter()
        .position(|line| line.contains(&marker))
        .unwrap_or_else(|| panic!("row #{id} on screen:\n{}", rows.join("\n")))
}

fn line_with(rows: &[String], text: &str) -> usize {
    rows.iter()
        .position(|line| line.contains(text))
        .unwrap_or_else(|| panic!("{text:?} on screen:\n{}", rows.join("\n")))
}

/// Pins History's clock so `at_ms` falls at 01:00 local time.
fn pin_clock_one_am(app: &mut App, now_ms: i64, at_ms: i64) {
    let since_midnight = at_ms.rem_euclid(DAY_MS);
    let offset = i32::try_from((3_600_000 - since_midnight) / 1_000).unwrap();
    app.history_clock = Some((now_ms, offset));
}

#[test]
fn history_view_f_filters_to_problems_and_the_title_shows_its_count() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"new a").unwrap();
    std::fs::write(src.join("b.txt"), b"new b").unwrap();
    std::fs::write(dst.join("a.txt"), b"old a").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let failed = copy(&app, &[&src.join("a.txt")], &dst, ConflictPolicy::Fail);
    assert!(finished(&app, failed).failure_count > 0);
    let clean = copy(&app, &[&src.join("b.txt")], &dst, ConflictPolicy::Fail);
    assert_eq!(finished(&app, clean).failure_count, 0);

    open_history(&mut app);
    assert_eq!(listed(&app), vec![clean, failed]);

    press(&mut app, KeyCode::Char('f'));
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![failed], "only jobs with failures");
    assert!(
        text.contains("All 2 · [Problems 1] · Completed 1 · Cancelled 0"),
        "{text}"
    );

    press(&mut app, KeyCode::Char('f'));
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![clean]);
    assert!(text.contains("[Completed 1]"), "{text}");

    press(&mut app, KeyCode::Char('f'));
    let text = screen(&mut app);
    assert!(listed(&app).is_empty());
    assert!(text.contains("[Cancelled 0]"), "{text}");
    assert!(
        text.contains("No cancelled operations in History"),
        "{text}"
    );

    press(&mut app, KeyCode::Char('f'));
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![clean, failed]);
    assert!(text.contains("[All 2]"), "{text}");
}

#[test]
fn history_view_t_and_path_filters_query_core_and_reset_to_the_top() {
    let root = tempfile::tempdir().unwrap();
    let lisbon = root.path().join("lisbon");
    let dst = root.path().join("dst");
    std::fs::create_dir_all(&lisbon).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(lisbon.join("a.txt"), b"a").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let copied = copy(&app, &[&lisbon.join("a.txt")], &dst, ConflictPolicy::Fail);
    finished(&app, copied);
    let made = mkdir(&app, root.path(), "porto");
    finished(&app, made);

    open_history(&mut app);
    assert_eq!(listed(&app), vec![made, copied]);
    press(&mut app, KeyCode::Down);
    assert_eq!(selected(&app), Some(copied));

    press(&mut app, KeyCode::Char('t'));
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![copied], "Copy only");
    assert!(text.contains(" · Copy "), "{text}");
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('t'));
    }
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![made], "New folder only");
    assert!(text.contains(" · New folder "), "{text}");
    assert_eq!(
        selected(&app),
        Some(made),
        "a filter change selects the first row"
    );
    assert_eq!(app.queue_page_offset, 0);
    press(&mut app, KeyCode::Char('t'));
    let text = screen(&mut app);
    assert!(text.contains("Create links"), "{text}");
    assert!(listed(&app).is_empty(), "neither job created links");
    for _ in 0..4 {
        press(&mut app, KeyCode::Char('t'));
    }
    screen(&mut app);
    assert_eq!(listed(&app), vec![made, copied], "back to All types");

    // `/` edits the path; keys go to the edit line only until Enter.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "lisbon");
    assert_eq!(press(&mut app, KeyCode::Char('q')), FeedOutcome::Ignored);
    assert!(!app.should_quit, "q is text while editing");
    press(&mut app, KeyCode::Tab);
    assert_eq!(
        app.queue_view,
        QueueView::History,
        "Tab is not a view switch"
    );
    press(&mut app, KeyCode::Backspace);
    let text = screen(&mut app);
    assert!(text.contains("lisbon_"), "edit line: {text}");
    assert_eq!(listed(&app), vec![made, copied], "Enter applies");
    press(&mut app, KeyCode::Enter);
    let text = screen(&mut app);
    assert_eq!(listed(&app), vec![copied]);
    assert_eq!(selected(&app), Some(copied));
    assert!(text.contains("path \"lisbon\""), "{text}");

    // Escape clears the path filter and closes the edit line.
    press(&mut app, KeyCode::Char('/'));
    press(&mut app, KeyCode::Esc);
    let text = screen(&mut app);
    assert!(
        matches!(app.mode(), UiMode::Jobs { .. }),
        "Esc only closed the edit"
    );
    assert_eq!(listed(&app), vec![made, copied]);
    assert!(!text.contains("path \""), "{text}");

    // The host's native spelling matches the logical paths core holds.
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, &native(&lisbon));
    press(&mut app, KeyCode::Enter);
    screen(&mut app);
    assert_eq!(listed(&app), vec![copied], "native path text");
}

#[test]
fn history_view_day_headings_render_and_the_selection_skips_them() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("old.txt"), b"o").unwrap();
    std::fs::write(src.join("new.txt"), b"n").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let older = copy(&app, &[&src.join("old.txt")], &dst, ConflictPolicy::Fail);
    let older_at = finished(&app, older).finish_time.expect("finish time");
    // Let the second job settle in a later second, so a local midnight fits between.
    std::thread::sleep(Duration::from_millis(1_100));
    let newer = copy(&app, &[&src.join("new.txt")], &dst, ConflictPolicy::Fail);
    let newer_at = finished(&app, newer).finish_time.expect("finish time");
    let newer_at = i64::try_from(newer_at).unwrap();
    let older_at = i64::try_from(older_at).unwrap();
    // Local midnight at the start of the newer job's second.
    let midnight = newer_at - newer_at.rem_euclid(1_000);
    assert!(older_at < midnight);
    let offset = i32::try_from(-(midnight.rem_euclid(DAY_MS)) / 1_000).unwrap();
    app.history_clock = Some((newer_at, offset));

    open_history(&mut app);
    let rows = lines(&mut app, 140, 36);
    let today = line_with(&rows, "Today · ");
    let yesterday = line_with(&rows, "Yesterday · ");
    let (newer_row, older_row) = (row_line(&rows, newer), row_line(&rows, older));
    assert!(
        today < newer_row && newer_row < yesterday && yesterday < older_row,
        "{}",
        rows.join("\n")
    );
    assert!(
        rows[older_row].contains(" → "),
        "route: {}",
        rows[older_row]
    );
    assert!(
        rows[older_row].contains("dst"),
        "destination: {}",
        rows[older_row]
    );
    let local = older_at + i64::from(offset) * 1_000;
    let clock = format!(
        "{:02}:{:02}",
        local.rem_euclid(DAY_MS) / 3_600_000,
        local.rem_euclid(3_600_000) / 60_000
    );
    assert!(
        rows[older_row].contains(&clock),
        "time {clock}: {}",
        rows[older_row]
    );

    assert_eq!(selected(&app), Some(newer));
    press(&mut app, KeyCode::Down);
    assert_eq!(selected(&app), Some(older), "Down skips the heading");
    press(&mut app, KeyCode::Up);
    assert_eq!(selected(&app), Some(newer), "Up skips the heading");
    press(&mut app, KeyCode::End);
    assert_eq!(selected(&app), Some(older));
    press(&mut app, KeyCode::Home);
    assert_eq!(selected(&app), Some(newer));
    let rows = lines(&mut app, 140, 36);
    assert!(
        rows[row_line(&rows, newer)].starts_with("│>"),
        "{}",
        rows.join("\n")
    );
}

#[test]
fn history_view_paging_does_not_repeat_a_day_heading() {
    let root = tempfile::tempdir().unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let ids: Vec<JobId> = ["one", "two", "three"]
        .into_iter()
        .map(|name| {
            let id = mkdir(&app, root.path(), name);
            finished(&app, id);
            id
        })
        .collect();
    let first_at = i64::try_from(job(&app, ids[0]).finish_time.unwrap()).unwrap();
    let last_at = i64::try_from(job(&app, ids[2]).finish_time.unwrap()).unwrap();
    pin_clock_one_am(&mut app, last_at, first_at);

    open_history(&mut app);
    // A height whose History page holds two jobs.
    let height = (8..40)
        .find(|&height| {
            lines(&mut app, 100, height);
            app.page_rows.get() == 2
        })
        .expect("a two-row History page");
    let rows = lines(&mut app, 100, height).join("\n");
    assert!(rows.contains("Today · "), "first page heading: {rows}");

    press(&mut app, KeyCode::End);
    lines(&mut app, 100, height);
    assert_eq!(app.queue_page_offset, 1, "second page");
    press(&mut app, KeyCode::Up);
    let rows = lines(&mut app, 100, height).join("\n");
    assert_eq!(selected(&app), Some(ids[1]));
    assert!(rows.contains(&format!("#{} ", ids[1])), "{rows}");
    assert!(!rows.contains("Today · "), "page inside the day: {rows}");
    // The job above the page is read once per page, not on every paint.
    app.reset_query_counts();
    lines(&mut app, 100, height);
    assert_eq!(app.query_counts().history_previous, 0);
}

#[test]
fn history_view_active_ignores_the_filter_and_the_hint_lists_history_keys() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"new").unwrap();
    std::fs::write(dst.join("a.txt"), b"old").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let done = mkdir(&app, root.path(), "made");
    finished(&app, done);
    let parked = copy(&app, &[&src.join("a.txt")], &dst, ConflictPolicy::Ask);
    wait_until(&app, parked, |info| {
        info.state == JobState::AwaitingDecision
    });

    open_history(&mut app);
    let text = screen(&mut app);
    assert!(
        text.contains("f Status  t Type  / Path"),
        "History hint: {text}"
    );
    press(&mut app, KeyCode::Char('f'));
    let text = screen(&mut app);
    assert!(listed(&app).is_empty());
    assert!(text.contains("No problems in History"), "{text}");

    press(&mut app, KeyCode::Tab);
    let text = screen(&mut app);
    assert_eq!(
        listed(&app),
        vec![parked],
        "Active ignores the History filter"
    );
    assert!(!text.contains("f Status"), "Active hint: {text}");
    assert!(!text.contains("[Problems"), "Active title: {text}");
    press(&mut app, KeyCode::Char('t'));
    press(&mut app, KeyCode::Tab);
    let text = screen(&mut app);
    assert!(text.contains("[Problems 0]"), "{text}");
    assert!(
        !text.contains(" · Copy "),
        "t in Active is not a History filter: {text}"
    );

    app.shell
        .dispatch_command(Command::CancelJob { job: parked })
        .expect("cleanup");
    finished(&app, parked);
}

fn pane_path(app: &App, side: PaneSide) -> String {
    let snapshot = app.workspace_snapshot().expect("workspace");
    let pane = pane_snapshot(&snapshot, side);
    find_tab(&pane.tabs, pane.active_tab)
        .and_then(|tab| tab.path.clone())
        .expect("pane path")
        .as_str()
        .to_string()
}

fn cursor_path(app: &App) -> Option<String> {
    match app
        .shell
        .with_workspace(|ws, reg, km| handle_query(Some(ws), reg, km, Query::CursorPath))
        .expect("cursor path")
    {
        QueryResult::CursorPath(path) => path.map(|path| path.as_str().to_string()),
        other => panic!("expected CursorPath, got {other:?}"),
    }
}

fn active_side(app: &App) -> PaneSide {
    app.workspace_snapshot().expect("workspace").active_side
}

/// The screen rows outside bordered panels: hint, activity band and status line.
fn status_line(app: &mut App) -> String {
    lines(app, 140, 36)
        .into_iter()
        .filter(|line| !line.starts_with('│') && !line.starts_with('┌'))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn history_action_r_retries_three_failed_files_as_a_linked_job() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    let names = ["a.txt", "b.txt", "c.txt"];
    for name in names {
        std::fs::write(src.join(name), format!("new {name}")).unwrap();
        std::fs::write(dst.join(name), format!("old {name}")).unwrap();
    }
    let mut app = crate::test_support::open_isolated_app(root.path());
    let sources: Vec<_> = names.iter().map(|name| src.join(name)).collect();
    let sources: Vec<&Path> = sources.iter().map(|path| path.as_path()).collect();
    let original = copy(&app, &sources, &dst, ConflictPolicy::Fail);
    assert_eq!(finished(&app, original).failure_count, 3);
    // The collisions are gone now, so the retry can finish the copy.
    for name in names {
        std::fs::remove_file(dst.join(name)).unwrap();
    }

    open_history(&mut app);
    let text = screen(&mut app);
    assert!(text.contains("/ Path  R Retry  S"), "hint: {text}");
    assert_eq!(selected(&app), Some(original));
    assert_eq!(
        press_shift(&mut app, 'R'),
        FeedOutcome::Executed {
            id: "queue.retry_failed".into()
        }
    );
    let retry = job(&app, original).retried_as.expect("linked retry job");
    assert_eq!(job(&app, retry).retry_of, Some(original));
    assert_eq!(app.queue_view, QueueView::History, "no tab switch");
    let status = status_line(&mut app);
    assert!(
        status.contains(&format!("Retrying 3 failed items as job {retry}")),
        "{status}"
    );
    finished(&app, retry);
    for name in names {
        assert_eq!(
            std::fs::read_to_string(dst.join(name)).unwrap(),
            format!("new {name}")
        );
    }
}

#[test]
fn history_action_r_reports_a_refusal_in_the_status_line() {
    let root = tempfile::tempdir().unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let made = mkdir(&app, root.path(), "made");
    finished(&app, made);

    open_history(&mut app);
    let outcome = press_shift(&mut app, 'R');
    assert_eq!(
        outcome,
        FeedOutcome::Failed {
            message: "Couldn't retry: nothing failed, so there is nothing to retry".into()
        }
    );
    assert!(job(&app, made).retried_as.is_none());
    let status = status_line(&mut app);
    assert!(
        status.contains("Couldn't retry: nothing failed"),
        "{status}"
    );
}

#[test]
fn history_action_s_on_a_missing_source_opens_the_nearest_folder() {
    let root = tempfile::tempdir().unwrap();
    let lisbon = root.path().join("lisbon");
    let dst = root.path().join("dst");
    std::fs::create_dir_all(&lisbon).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(lisbon.join("a.txt"), b"a").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let copied = copy(&app, &[&lisbon.join("a.txt")], &dst, ConflictPolicy::Fail);
    finished(&app, copied);
    let folder = logical(&lisbon).as_str().to_string();
    let item = format!("{folder}/a.txt");
    std::fs::remove_file(lisbon.join("a.txt")).unwrap();
    let side = active_side(&app);

    open_history(&mut app);
    assert_eq!(
        press_shift(&mut app, 'S'),
        FeedOutcome::Executed {
            id: "queue.reveal".into()
        }
    );
    assert!(matches!(app.mode(), UiMode::Normal), "the pane is shown");
    assert_eq!(pane_path(&app, side), folder);
    let message = format!("{item} is missing; opened {folder}");
    // Managed temporary paths can appear twice and exceed the usual fixture width.
    let width = u16::try_from(ratatui::text::Line::raw(message.as_str()).width())
        .expect("status fits the terminal width range")
        .max(140);
    let status = lines(&mut app, width, 36).pop().expect("status row");
    assert!(status.contains(&message), "{status}");
}

#[test]
fn history_action_d_shows_the_destination_with_the_cursor_on_the_item() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"a").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let copied = copy(&app, &[&src.join("a.txt")], &dst, ConflictPolicy::Fail);
    finished(&app, copied);
    let side = active_side(&app);
    let other = if side == PaneSide::Left {
        PaneSide::Right
    } else {
        PaneSide::Left
    };

    open_history(&mut app);
    assert_eq!(
        press_shift(&mut app, 'D'),
        FeedOutcome::Executed {
            id: "queue.reveal".into()
        }
    );
    assert!(matches!(app.mode(), UiMode::Normal));
    assert_eq!(pane_path(&app, other), logical(&dst).as_str());
    let status = status_line(&mut app);
    assert!(!status.contains("missing"), "{status}");
    press(&mut app, KeyCode::Tab);
    assert_eq!(active_side(&app), other);
    assert_eq!(
        cursor_path(&app),
        Some(format!("{}/a.txt", logical(&dst).as_str()))
    );
}

#[test]
fn history_action_d_on_a_job_without_a_destination_says_so() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("gone.txt"), b"x").unwrap();
    let mut app = crate::test_support::open_isolated_app(root.path());
    let deleted = submit(
        &app,
        JobSubmission::Delete {
            targets: vec![logical(&root.path().join("gone.txt"))],
            recursive: false,
            read_only: quickthorn_api::ReadOnlyPolicy::Fail,
        },
        ConflictPolicy::Fail,
    );
    finished(&app, deleted);

    open_history(&mut app);
    assert_eq!(
        press_shift(&mut app, 'D'),
        FeedOutcome::Failed {
            message: "This job has no destination to show".into()
        }
    );
    assert!(
        matches!(app.mode(), UiMode::Jobs { .. }),
        "stays in History"
    );
    let status = status_line(&mut app);
    assert!(
        status.contains("This job has no destination to show"),
        "{status}"
    );
}

#[test]
fn history_action_keys_leave_active_confirm_cancel_and_conflict_keys_unchanged() {
    let root = tempfile::tempdir().unwrap();
    let (src, dst) = (root.path().join("src"), root.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    for name in ["a.txt", "b.txt"] {
        std::fs::write(src.join(name), b"new").unwrap();
        std::fs::write(dst.join(name), b"old").unwrap();
    }
    let mut app = crate::test_support::open_isolated_app(root.path());
    let parked = copy(&app, &[&src.join("a.txt")], &dst, ConflictPolicy::Ask);
    wait_until(&app, parked, |info| {
        info.state == JobState::AwaitingDecision
    });
    let other = copy(&app, &[&src.join("b.txt")], &dst, ConflictPolicy::Ask);
    wait_until(&app, other, |info| info.state == JobState::AwaitingDecision);
    let side = active_side(&app);
    let pane_before = pane_path(&app, side);

    assert_eq!(
        app.handle_chord(Chord::from_str("F2").expect("F2")),
        FeedOutcome::Executed {
            id: "queue.panel_open".to_string()
        }
    );
    screen(&mut app);
    while selected(&app) != Some(parked) {
        press(&mut app, KeyCode::Down);
    }

    // Active list: History keys do nothing; `f` keeps its conflict meaning.
    for c in ['R', 'S', 'D'] {
        assert_eq!(press_shift(&mut app, c), FeedOutcome::Ignored, "{c}");
    }
    for c in ['t', '/'] {
        assert_eq!(
            press(&mut app, KeyCode::Char(c)),
            FeedOutcome::Ignored,
            "{c}"
        );
    }
    assert!(app.history_path_draft.is_none());
    assert_eq!(
        press(&mut app, KeyCode::Char('f')),
        FeedOutcome::Failed {
            message: "Open Actions with Enter or v Review before choosing a conflict action".into()
        }
    );
    assert_eq!(app.history_filter, Default::default());
    assert_eq!(job(&app, parked).state, JobState::AwaitingDecision);
    assert_eq!(pane_path(&app, side), pane_before, "no reveal");

    // ConfirmCancel: only y / n / Esc answer it.
    press(&mut app, KeyCode::Char('c'));
    let confirm = UiMode::Jobs {
        selected: Some(parked),
        scroll: 0,
        view: JobPanelView::ConfirmCancel,
    };
    assert_eq!(app.mode(), &confirm);
    for c in ['R', 'S', 'D'] {
        press_shift(&mut app, c);
    }
    for c in ['f', 't', '/'] {
        press(&mut app, KeyCode::Char(c));
    }
    assert_eq!(app.mode(), &confirm);
    assert_eq!(job(&app, parked).state, JobState::AwaitingDecision);
    press(&mut app, KeyCode::Char('n'));
    assert!(matches!(
        app.mode(),
        UiMode::Jobs {
            view: JobPanelView::List,
            ..
        }
    ));

    // The conflict prompt: History keys are not choices; `f` still fails the item.
    screen(&mut app);
    press(&mut app, KeyCode::Enter);
    screen(&mut app);
    press(&mut app, KeyCode::Enter);
    screen(&mut app);
    assert_eq!(app.mode(), &UiMode::Conflict { job: parked });
    for c in ['R', 'S', 'D'] {
        assert_eq!(press_shift(&mut app, c), FeedOutcome::Ignored, "{c}");
    }
    for c in ['t', '/'] {
        assert_eq!(
            press(&mut app, KeyCode::Char(c)),
            FeedOutcome::Ignored,
            "{c}"
        );
    }
    assert_eq!(app.mode(), &UiMode::Conflict { job: parked });
    assert_eq!(job(&app, parked).state, JobState::AwaitingDecision);
    press(&mut app, KeyCode::Char('f'));
    let failed = finished(&app, parked);
    assert!(failed.failure_count > 0, "f chose Fail: {failed:?}");
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"old");

    app.shell
        .dispatch_command(Command::CancelJob { job: other })
        .expect("cleanup");
    finished(&app, other);
}
