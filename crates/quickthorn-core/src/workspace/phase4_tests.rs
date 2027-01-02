//! UX audit phase 4: usable cursor without an extra key and reachable filter results.
use super::*;
use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};
use std::time::{Duration, Instant};

fn path(value: &str) -> VPath {
    VPath::parse(value).expect("fixture path")
}

fn fixture() -> FakeVfs {
    FakeVfs::builder()
        .dir("/a")
        .file("/a/apple.txt", 1)
        .file("/a/beta.txt", 2)
        .dir("/b")
        .build()
}

fn workspace(vfs: FakeVfs) -> Workspace {
    let mut mounts = MountTable::new();
    mounts.mount(path("/"), Arc::new(vfs));
    Workspace::new(mounts, path("/a"), path("/b")).expect("workspace")
}

fn settle(ws: &mut Workspace) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ws
        .active_tab()
        .file()
        .expect("file tab")
        .session()
        .is_complete()
        && Instant::now() < deadline
    {
        std::thread::yield_now();
    }
    assert!(ws
        .active_tab()
        .file()
        .expect("file tab")
        .session()
        .is_complete());
    ws.apply_pending_session_rebinds();
}

#[test]
fn phase4_startup_and_switch_have_a_cursor_without_an_arrow_key() {
    let mut ws = workspace(fixture());
    settle(&mut ws);
    assert_eq!(
        ws.active_tab()
            .file()
            .expect("file")
            .query_window(0, 10)
            .cursor_index,
        Some(0)
    );
    ws.toggle_active_side();
    settle(&mut ws);
    let window = ws.active_tab().file().expect("file").query_window(0, 10);
    assert_eq!(window.cursor_index, Some(0));
    assert!(window.rows[0].is_parent);
}

#[test]
fn phase4_delayed_initial_read_has_a_parent_cursor() {
    let vfs = fixture();
    let (rule, gate) = FaultRule::hang(OpKind::List);
    vfs.schedule(rule.on_path(&path("/a")));
    let mut ws = workspace(vfs);
    assert!(gate.wait_until_entered(Duration::from_secs(5)));
    ws.apply_pending_session_rebinds();
    let window = ws.active_tab().file().expect("file").query_window(0, 10);
    gate.release();
    assert!(!window.complete);
    assert_eq!(window.cursor_index, Some(0));
}

#[test]
fn phase4_filter_lands_on_a_matching_file_without_changing_marks() {
    let mut ws = workspace(fixture());
    settle(&mut ws);
    ws.toggle_selection_at(1).expect("mark apple");
    ws.quick_filter("beta").expect("filter");
    let window = ws.active_tab().file().expect("file").query_window(0, 10);
    assert_eq!(window.cursor_index, Some(1));
    assert_eq!(window.rows[1].name, "beta.txt");
    assert_eq!(ws.active_tab().file().expect("file").selection().len(), 1);
}

#[test]
fn phase4_missing_restored_cursor_falls_back_to_an_available_row() {
    let mut ws = workspace(fixture());
    settle(&mut ws);
    ws.column_mut(PaneSide::Left)
        .active_mut()
        .file_mut()
        .expect("file")
        .set_pending_rebind(Some("missing.txt".into()), vec![]);
    ws.apply_pending_session_rebinds();
    assert_eq!(
        ws.active_tab()
            .file()
            .expect("file")
            .query_window(0, 10)
            .cursor_index,
        Some(0)
    );
}

#[test]
fn phase4_a_user_cursor_placement_cancels_a_pending_remembered_name() {
    let vfs = fixture();
    let (rule, gate) = FaultRule::hang(OpKind::List);
    vfs.schedule(rule.on_path(&path("/a")));
    let mut ws = workspace(vfs);
    assert!(gate.wait_until_entered(Duration::from_secs(5)));
    ws.column_mut(PaneSide::Left)
        .active_mut()
        .file_mut()
        .expect("file")
        .set_pending_rebind(Some("beta.txt".into()), vec![]);
    ws.cursor_first().expect("explicit user parent placement");
    gate.release();
    settle(&mut ws);
    assert_eq!(
        ws.active_tab()
            .file()
            .expect("file")
            .query_window(0, 10)
            .cursor_index,
        Some(0)
    );
}

fn search(ws: &mut Workspace, action: &str, text: Option<&str>) -> crate::Result<()> {
    let args = text.map_or_else(
        || serde_json::json!({"action":action}),
        |text| serde_json::json!({"action":action,"text":text}),
    );
    commands::build_registry()
        .expect("registry")
        .dispatch(ws, "cursor.quick_search", args)
}

fn cursor_name(ws: &Workspace) -> Option<String> {
    ws.active_tab()
        .file()
        .expect("file")
        .cursor_row_within_epoch()
        .map(|row| row.name)
}

#[test]
fn phase4_quick_search_moves_without_filtering_or_changing_marks() {
    let mut ws = workspace(fixture());
    settle(&mut ws);
    ws.toggle_selection_at(1).expect("mark apple");
    search(&mut ws, "text", Some("B")).expect("type prefix");
    assert_eq!(cursor_name(&ws).as_deref(), Some("beta.txt"));
    search(&mut ws, "text", Some("z")).expect("no match");
    assert_eq!(cursor_name(&ws).as_deref(), Some("beta.txt"));
    let window = ws.active_tab().file().expect("file").query_window(0, 10);
    assert_eq!(window.total, 2);
    assert_eq!(ws.active_tab().file().expect("file").selection().len(), 1);
    search(&mut ws, "backspace", None).expect("edit prefix");
    search(&mut ws, "clear", None).expect("clear prefix");
    search(&mut ws, "text", Some("a")).expect("new prefix");
    assert_eq!(cursor_name(&ws).as_deref(), Some("apple.txt"));
}

#[test]
fn phase4_quick_search_cycles_visible_unicode_names_and_rejects_invalid_input() {
    let vfs = FakeVfs::builder()
        .dir("/a")
        .dir("/b")
        .file("/a/Čaj.txt", 1)
        .file("/a/Čebelar.txt", 1)
        .file("/a/other", 1)
        .build();
    let mut ws = workspace(vfs);
    settle(&mut ws);
    search(&mut ws, "text", Some("č")).expect("Unicode prefix");
    assert_eq!(cursor_name(&ws).as_deref(), Some("Čaj.txt"));
    search(&mut ws, "next", None).expect("next match");
    assert_eq!(cursor_name(&ws).as_deref(), Some("Čebelar.txt"));
    search(&mut ws, "next", None).expect("wrap");
    assert_eq!(cursor_name(&ws).as_deref(), Some("Čaj.txt"));
    search(&mut ws, "previous", None).expect("reverse wrap");
    assert_eq!(cursor_name(&ws).as_deref(), Some("Čebelar.txt"));
    let before = cursor_name(&ws);
    assert!(search(&mut ws, "text", Some("\n")).is_err());
    assert!(search(&mut ws, "text", Some(&"x".repeat(257))).is_err());
    assert_eq!(cursor_name(&ws), before);
}

/// Types one letter after each pause and returns the file the cursor is on.
fn type_letters(
    ws: &mut Workspace,
    clock: &crate::clock::test_support::LocalTestClock,
    keys: &[(&str, u64)],
) -> Vec<String> {
    keys.iter()
        .map(|(letter, pause_ms)| {
            clock.advance(Duration::from_millis(*pause_ms));
            search(ws, "text", Some(letter)).expect("type letter");
            cursor_name(ws).expect("cursor")
        })
        .collect()
}

#[test]
fn phase4_quick_search_same_letter_goes_to_the_next_match() {
    let clock = crate::clock::test_support::LocalTestClock::new();
    let mut ws = workspace(
        FakeVfs::builder()
            .dir("/a")
            .file("/a/b1", 1)
            .file("/a/b2", 1)
            .file("/a/b3", 1)
            .file("/a/c1", 1)
            .dir("/b")
            .build(),
    );
    settle(&mut ws);
    ws.clock = Arc::new(clock.clone());
    // Quick and slow presses, either case, and around the end.
    assert_eq!(
        type_letters(
            &mut ws,
            &clock,
            &[
                ("b", 0),
                ("b", 100),
                ("B", 100),
                ("b", 100),
                ("b", 5000),
                ("b", 5000)
            ],
        ),
        ["b1", "b2", "b3", "b1", "b2", "b3"]
    );
    // Another letter still extends the prefix, or starts over after a pause.
    assert_eq!(
        type_letters(
            &mut ws,
            &clock,
            &[("2", 100), ("c", 5000), ("c", 100), ("b", 5000)]
        ),
        ["b2", "c1", "c1", "b1"]
    );
    // Escape forgets the letter, so the next press starts at the first match.
    search(&mut ws, "next", None).expect("next");
    search(&mut ws, "clear", None).expect("clear");
    assert_eq!(type_letters(&mut ws, &clock, &[("b", 100)]), ["b1"]);
}

#[test]
fn phase4_quick_search_same_letter_keeps_names_that_repeat_it_reachable() {
    let clock = crate::clock::test_support::LocalTestClock::new();
    let mut ws = workspace(
        FakeVfs::builder()
            .dir("/a")
            .file("/a/b1", 1)
            .file("/a/bbq", 1)
            .file("/a/bc", 1)
            .file("/a/bd", 1)
            .dir("/b")
            .build(),
    );
    settle(&mut ws);
    ws.clock = Arc::new(clock.clone());
    // "bb" finds bbq; from there on the letter visits every match in turn.
    assert_eq!(
        type_letters(
            &mut ws,
            &clock,
            &[
                ("b", 0),
                ("b", 100),
                ("b", 100),
                ("b", 100),
                ("b", 100),
                ("b", 100)
            ],
        ),
        ["b1", "bbq", "bc", "bd", "b1", "bbq"]
    );
}

#[test]
fn phase4_quick_search_timeout_filter_scope_and_navigation_are_core_owned() {
    let clock = crate::clock::test_support::LocalTestClock::new();
    let mut ws = workspace(fixture());
    settle(&mut ws);
    ws.clock = Arc::new(clock.clone());
    search(&mut ws, "text", Some("a")).expect("prefix a");
    clock.advance(Duration::from_millis(999));
    search(&mut ws, "text", Some("p")).expect("extend prefix");
    assert_eq!(
        ws.active_tab()
            .file()
            .expect("file")
            .query_window(0, 0)
            .quick_search
            .expect("feedback")
            .prefix,
        "ap"
    );
    clock.advance(Duration::from_secs(1));
    search(&mut ws, "text", Some("b")).expect("new prefix after pause");
    assert_eq!(cursor_name(&ws).as_deref(), Some("beta.txt"));
    ws.toggle_active_side();
    settle(&mut ws);
    assert!(ws
        .active_tab()
        .file()
        .expect("file")
        .query_window(0, 0)
        .quick_search
        .is_none());
    ws.toggle_active_side();
    ws.quick_filter("apple").expect("filter");
    let before = cursor_name(&ws);
    search(&mut ws, "next", None).expect("no visible b match");
    assert_eq!(cursor_name(&ws), before);
    assert!(
        !ws.active_tab()
            .file()
            .expect("file")
            .query_window(0, 0)
            .quick_search
            .expect("feedback")
            .matched
    );
    let args = serde_json::json!({"action":"clear","tab":ws.active_tab().id().get(),"source_id":0});
    assert!(matches!(
        commands::build_registry().expect("registry").dispatch(
            &mut ws,
            "cursor.quick_search",
            args
        ),
        Err(CoreError::ContextScopeStale)
    ));
    ws.navigate(PaneSide::Left, path("/b")).expect("navigate");
    settle(&mut ws);
    assert!(ws
        .active_tab()
        .file()
        .expect("file")
        .query_window(0, 0)
        .quick_search
        .is_none());
}

#[test]
fn phase4_selection_window_exposes_only_its_rows_and_shares_a_range_baseline() {
    let mut ws = workspace(fixture());
    settle(&mut ws);
    ws.select_all().expect("baseline marks");
    ws.select_range_down(true).expect("first additive step");
    let baseline = Arc::clone(
        &ws.active_tab()
            .file()
            .expect("file")
            .keyboard_range()
            .expect("range")
            .baseline,
    );
    let first = ws.active_tab().file().expect("file").query_window(0, 2);
    let context = first.selection_context.expect("selection facts");
    let range = context.range.expect("range facts");
    assert_eq!(range.anchor_index, 0);
    assert_eq!(range.baseline_selected, [false, true]);
    assert_eq!(range.baseline_selected.len(), first.rows.len());
    ws.select_range_down(true).expect("continuing step");
    let file = ws.active_tab().file().expect("file");
    assert!(
        Arc::ptr_eq(
            &baseline,
            &file.keyboard_range().expect("same gesture").baseline
        ),
        "continuing keys must not copy the full original mark set"
    );
    let next = file.query_window(2, 1).selection_context.expect("facts");
    assert!(next.revision > context.revision);
    assert_eq!(next.range.expect("range").baseline_selected, [true]);
}
