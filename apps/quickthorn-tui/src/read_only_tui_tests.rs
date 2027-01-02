//! The read-only delete question in the Jobs panel, driven over a real engine.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
use super::*;
use crossterm::event::{KeyCode, KeyEvent};
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{SetAttributesRequest, VPath, VfsProvider};
use std::sync::Arc;

const FIRST: &str = "/box/first";
const SECOND: &str = "/box/second";
const PLAIN: &str = "/box/plain";

fn fixture(
    read_only: &[&str],
) -> (
    crate::test_support::IsolatedApp,
    Arc<FakeVfs>,
    tempfile::TempDir,
) {
    let root = tempfile::tempdir().unwrap();
    let app = crate::test_support::open_isolated_app(root.path());
    let vfs = FakeVfs::builder()
        .dir("/box")
        .dir("/locked")
        .file_with_content(FIRST, b"1")
        .file_with_content(SECOND, b"2")
        .file_with_content(PLAIN, b"3")
        .build()
        .refusing_read_only_deletes();
    for path in read_only {
        let request = SetAttributesRequest {
            read_only: Some(true),
            ..Default::default()
        };
        vfs.set_attributes(&VPath::parse(path).unwrap(), &request)
            .unwrap();
    }
    let vfs = Arc::new(vfs);
    let engine = Arc::new(quickthorn_ops::Engine::new(vfs.clone(), |_| {}));
    app.shell
        .with_workspace_mut(|ws, _| ws.attach_engine(engine));
    (app, vfs, root)
}

fn exists(vfs: &FakeVfs, path: &str) -> bool {
    vfs.metadata(&VPath::parse(path).unwrap()).is_ok()
}

fn delete(app: &App, targets: &[&str]) -> JobId {
    let submission = quickthorn_api::JobSubmission::Delete {
        targets: targets.iter().map(|target| (*target).into()).collect(),
        recursive: true,
        read_only: quickthorn_api::ReadOnlyPolicy::Ask,
    };
    let command = Command::SubmitJob {
        submission,
        conflict: quickthorn_api::ConflictPolicy::Fail,
        error: quickthorn_api::ErrorPolicy::Ask,
    };
    match app.shell.dispatch_command(command).unwrap() {
        Some(QueryResult::JobQueued(id)) => id,
        other => panic!("{other:?}"),
    }
}

fn job(app: &App, id: JobId) -> JobInfo {
    app.query_job(id).unwrap().unwrap()
}

fn wait(app: &App, id: JobId, predicate: impl Fn(&JobInfo) -> bool) -> JobInfo {
    for _ in quickthorn_testkit::tries() {
        let job = job(app, id);
        if predicate(&job) {
            return job;
        }
        std::thread::yield_now();
    }
    panic!("job did not reach expected state: {:?}", job(app, id));
}

fn parked(app: &App, id: JobId) -> (JobInfo, String) {
    let job = wait(app, id, |job| job.state == JobState::AwaitingDecision);
    let path = asked(&job);
    (job, path)
}

fn asked(job: &JobInfo) -> String {
    match &job.decisions {
        Some(quickthorn_api::ParkedDecisions::ReadOnly(question)) => {
            question.path.as_str().to_owned()
        }
        other => panic!("not a read-only question: {other:?}"),
    }
}

fn paint_size(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| app.draw(frame)).unwrap();
    let buffer = terminal.backend().buffer();
    buffer.content.iter().map(|c| c.symbol()).collect()
}

fn paint(app: &mut App) -> String {
    paint_size(app, 100, 32)
}

fn key(app: &mut App, code: KeyCode) -> FeedOutcome {
    app.handle_key(KeyEvent::from(code))
}

fn review(app: &mut App, id: JobId) -> String {
    app.route_resolved_command("queue.panel_open".into(), serde_json::Value::Null);
    paint(app);
    if let UiMode::Jobs { selected, .. } = &mut app.mode {
        *selected = Some(id);
    }
    paint(app);
    key(app, KeyCode::Char('v'));
    paint(app)
}

fn other_of(path: &str) -> &'static str {
    if path == FIRST {
        SECOND
    } else {
        FIRST
    }
}

#[test]
fn view_names_the_item_and_delete_all_removes_every_read_only_item() {
    let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
    let id = delete(&app, &["/box"]);
    let (_, path) = parked(&app, id);
    assert!(paint(&mut app).contains("WAITING: read-only file"));
    let text = review(&mut app, id);
    for expected in [
        path.as_str(),
        "Read-only file",
        "d Delete",
        "e Delete all read-only",
        "s Skip",
        "a Skip all read-only",
        "c Cancel",
    ] {
        assert!(text.contains(expected), "missing {expected}: {text}");
    }
    key(&mut app, KeyCode::Char('e'));
    let done = wait(&app, id, |job| job.state.is_terminal());
    assert_eq!(done.state, JobState::Completed);
    for path in [FIRST, SECOND, PLAIN, "/box"] {
        assert!(!exists(&vfs, path), "{path} stays");
    }
}

#[test]
fn a_read_only_folder_is_called_a_folder() {
    let (mut app, vfs, _root) = fixture(&["/locked"]);
    let id = delete(&app, &["/locked"]);
    parked(&app, id);
    assert!(paint(&mut app).contains("WAITING: read-only folder"));
    assert!(review(&mut app, id).contains("Read-only folder"));
    key(&mut app, KeyCode::Char('d'));
    let done = wait(&app, id, |job| job.state.is_terminal());
    assert_eq!(done.state, JobState::Completed);
    assert!(!exists(&vfs, "/locked"));
}

#[test]
fn single_item_answers_apply_to_that_item_and_ask_again() {
    for (choice, kept) in [('d', false), ('s', true)] {
        let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
        let id = delete(&app, &["/box"]);
        let (first, path) = parked(&app, id);
        review(&mut app, id);
        key(&mut app, KeyCode::Char(choice));
        let next = wait(&app, id, |job| {
            job.state == JobState::AwaitingDecision && job.generation != first.generation
        });
        assert_eq!(asked(&next), other_of(&path));
        assert_eq!(exists(&vfs, &path), kept, "{choice}");
        assert!(exists(&vfs, other_of(&path)));
    }
}

#[test]
fn skip_all_keeps_every_read_only_item_without_asking_again() {
    let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
    let id = delete(&app, &[FIRST, SECOND, PLAIN]);
    parked(&app, id);
    review(&mut app, id);
    key(&mut app, KeyCode::Char('a'));
    let done = wait(&app, id, |job| job.state.is_terminal());
    assert_eq!(done.state, JobState::CompletedWithErrors);
    assert!(exists(&vfs, FIRST) && exists(&vfs, SECOND));
    assert!(!exists(&vfs, PLAIN));
}

#[test]
fn cancel_after_confirmation_keeps_what_is_left() {
    let (mut app, vfs, _root) = fixture(&[FIRST]);
    let id = delete(&app, &[PLAIN, FIRST]);
    parked(&app, id);
    assert!(!exists(&vfs, PLAIN), "deleted before the park");
    review(&mut app, id);
    key(&mut app, KeyCode::Char('c'));
    paint(&mut app);
    assert_eq!(job(&app, id).state, JobState::AwaitingDecision);
    key(&mut app, KeyCode::Char('y'));
    let done = wait(&app, id, |job| job.state.is_terminal());
    assert_eq!(done.state, JobState::Cancelled);
    assert!(exists(&vfs, FIRST));
    assert!(!exists(&vfs, PLAIN));
}

#[test]
fn escape_dismisses_without_answering() {
    let (mut app, vfs, _root) = fixture(&[FIRST]);
    let id = delete(&app, &[FIRST]);
    let (first, _) = parked(&app, id);
    review(&mut app, id);
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Esc);
    paint(&mut app);
    assert_eq!(app.mode(), &UiMode::Normal);
    let after = job(&app, id);
    assert_eq!(after.state, JobState::AwaitingDecision);
    assert_eq!(after.generation, first.generation);
    assert!(exists(&vfs, FIRST));
}

#[test]
fn the_answer_reaches_the_reviewed_job_after_resize_and_a_new_job() {
    let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
    let id = delete(&app, &[FIRST]);
    parked(&app, id);
    review(&mut app, id);
    let other = delete(&app, &[SECOND]);
    parked(&app, other);
    for (width, height) in [(40, 16), (140, 45)] {
        let text = paint_size(&mut app, width, height);
        assert!(text.contains("s Skip"), "{width}x{height}: {text}");
    }
    key(&mut app, KeyCode::Char('d'));
    wait(&app, id, |job| job.state.is_terminal());
    assert!(!exists(&vfs, FIRST));
    assert_eq!(job(&app, other).state, JobState::AwaitingDecision);
    assert!(exists(&vfs, SECOND));
}

fn assert_unanswered(app: &App, id: JobId, before: &JobInfo) {
    let after = job(app, id);
    assert_eq!(after.state, JobState::AwaitingDecision);
    assert_eq!(after.generation, before.generation);
}

#[test]
fn a_terminal_too_short_to_show_the_item_takes_no_answer() {
    let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
    let id = delete(&app, &["/box"]);
    let (first, path) = parked(&app, id);
    review(&mut app, id);
    let mut refused = false;
    for (width, height) in [(24, 6), (80, 8), (80, 10), (80, 11), (80, 12), (20, 30)] {
        let text = paint_size(&mut app, width, height);
        if text.contains(&path) {
            continue;
        }
        refused |= text.contains("Enlarge");
        for code in ['d', 'e', 's', 'a'] {
            key(&mut app, KeyCode::Char(code));
        }
        assert_unanswered(&app, id, &first);
        assert!(exists(&vfs, &path), "{width}x{height}");
    }
    assert!(refused, "no size showed the minimum-size state");
    assert!(paint(&mut app).contains(&path));
    key(&mut app, KeyCode::Char('e'));
    let done = wait(&app, id, |job| job.state.is_terminal());
    assert_eq!(done.state, JobState::Completed);
}

#[test]
fn modified_letters_do_not_answer() {
    use crossterm::event::KeyModifiers;
    let (mut app, vfs, _root) = fixture(&[FIRST]);
    let id = delete(&app, &[FIRST]);
    let (first, _) = parked(&app, id);
    review(&mut app, id);
    for modifiers in [KeyModifiers::CONTROL, KeyModifiers::ALT] {
        for code in ['d', 'e', 's', 'a'] {
            app.handle_key(KeyEvent::new(KeyCode::Char(code), modifiers));
            paint(&mut app);
            assert_unanswered(&app, id, &first);
        }
    }
    assert!(exists(&vfs, FIRST));
}

#[test]
fn a_question_that_changed_while_open_is_flagged_and_not_answered() {
    let (mut app, vfs, _root) = fixture(&[FIRST, SECOND]);
    let id = delete(&app, &["/box"]);
    let (first, path) = parked(&app, id);
    review(&mut app, id);
    app.shell
        .dispatch_command(Command::ResolveReadOnly {
            job: id,
            decision: quickthorn_api::ReadOnlyDecision::Delete,
            apply_to_all: false,
            expected_generation: Some(first.generation),
        })
        .unwrap();
    let second = wait(&app, id, |job| {
        job.state == JobState::AwaitingDecision && job.generation != first.generation
    });
    let text = paint(&mut app);
    assert!(text.contains("changed since review"), "{text}");
    assert_eq!(key(&mut app, KeyCode::Char('d')), FeedOutcome::Ignored);
    assert_unanswered(&app, id, &second);
    assert!(exists(&vfs, other_of(&path)));
    key(&mut app, KeyCode::Char('v'));
    paint(&mut app);
    key(&mut app, KeyCode::Char('d'));
    wait(&app, id, |job| job.state.is_terminal());
    assert!(!exists(&vfs, other_of(&path)));
}

#[test]
fn job_details_name_the_read_only_item_instead_of_no_conflict() {
    let (mut app, _vfs, _root) = fixture(&[FIRST]);
    let id = delete(&app, &[FIRST]);
    parked(&app, id);
    app.route_resolved_command("queue.panel_open".into(), serde_json::Value::Null);
    let list = paint(&mut app);
    let actions = review(&mut app, id);
    for text in [list, actions] {
        assert!(text.contains(&format!("read-only: {FIRST}")), "{text}");
        assert!(!text.contains("conflict: none"), "{text}");
    }
}
