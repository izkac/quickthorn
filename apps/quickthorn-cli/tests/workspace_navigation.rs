//! Integration tests for `quickthorn-cli workspace` (Tasks 8.1/8.2): a real
//! `Workspace` driven by newline-delimited `exec`/`query` directives read
//! from stdin, asserted on domain side effects (window contents, tab
//! independence, history) — never on a string merely having been printed.
//!
//! Same rationale as `tests/ls_local.rs`/`tests/watch.rs` for the plain
//! `std::process::Command` (no `assert_cmd` dependency in this workspace)
//! and the crate-wide `expect`/`unwrap` allow (this file compiles as its own
//! integration-test binary, never linked into the shipped `quickthorn-cli` binary).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, UNIX_EPOCH};

fn quickthorn_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
}

/// A fixture matching the change's own e2e fixture (`target/e2e-2a`): three
/// files of DISTINCT sizes at the root, plus a `sub` subdirectory with one
/// file whose name is disjoint from every root-level name — so a test that
/// asserts "tab A's window is exactly these names" can never accidentally
/// pass against tab B's contents by coincidence.
fn sample_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("alpha.txt"), vec![0u8; 900]).expect("write alpha.txt");
    fs::write(dir.path().join("beta.txt"), vec![0u8; 10]).expect("write beta.txt");
    fs::write(dir.path().join("gamma.log"), vec![0u8; 400]).expect("write gamma.log");
    fs::create_dir(dir.path().join("sub")).expect("create sub");
    fs::write(dir.path().join("sub").join("inner.txt"), vec![0u8; 5]).expect("write inner.txt");
    dir
}

/// Run `quickthorn-cli workspace --root <root>` with `script` on stdin, returning
/// the completed process output.
fn run_workspace_script(root: &Path, script: &str) -> Output {
    // Unique non-existent store path per spawn so a later process on the same
    // --root does not restore tabs from an earlier flush, and so we take the
    // missing-file → --root open path (not open_from_session on an empty file).
    let session_dir = tempfile::tempdir().expect("session store dir");
    let session_path = session_dir.path().join("session.toml");
    let mut child = quickthorn_cli()
        .arg("workspace")
        .arg("--root")
        .arg(root)
        .arg("--session-store")
        .arg(&session_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("quickthorn-cli workspace must spawn");
    child
        .stdin
        .take()
        .expect("stdin must be piped")
        .write_all(script.as_bytes())
        .expect("write script to stdin");
    child
        .wait_with_output()
        .expect("quickthorn-cli workspace must run to completion")
}

/// Run `script` (expected to end in exactly one `query window` directive)
/// and return its printed entry names, in order — a clean, unambiguous
/// domain assertion target since nothing else in `script` prints a window.
/// (`query window` prints `name\tsize`; this strips the size column.)
fn window_lines(root: &Path, script: &str) -> Vec<String> {
    let output = run_workspace_script(root, script);
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.contains('\t'))
        .map(|line| {
            line.split_once('\t')
                .map(|(name, _)| name.to_owned())
                .unwrap_or_else(|| line.to_owned())
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ParsedSessionTab {
    path: String,
    cursor: Option<String>,
    selected: Vec<String>,
    history_back: Vec<String>,
    history_forward: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ParsedSessionPane {
    active_tab: usize,
    tabs: Vec<ParsedSessionTab>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct ParsedSession {
    active_side: String,
    left: ParsedSessionPane,
    right: ParsedSessionPane,
}

/// Parse the domain fields printed by `query session`, grouping consecutive
/// snapshots by their `active_side` header rather than asserting output text.
fn parsed_sessions(stdout: &str) -> Vec<ParsedSession> {
    let mut sessions = Vec::<ParsedSession>::new();
    for line in stdout.lines() {
        let body = line
            .strip_prefix("session: ")
            .unwrap_or_else(|| panic!("unexpected session output line: {line:?}"));
        if let Some(side) = body.strip_prefix("active_side=") {
            sessions.push(ParsedSession {
                active_side: side.to_owned(),
                ..ParsedSession::default()
            });
            continue;
        }
        // Workspace-level session facts (not pane lines) — currently the
        // quick-view enablement flag. Ignored by this navigation parser.
        if body.starts_with("quick_view=") {
            continue;
        }
        let current = sessions
            .last_mut()
            .expect("pane data must follow an active-side header");
        let (side, rest) = body
            .split_once(' ')
            .unwrap_or_else(|| panic!("malformed pane line: {line:?}"));
        let pane = match side {
            "left" => &mut current.left,
            "right" => &mut current.right,
            other => panic!("unexpected pane {other:?}"),
        };
        if let Some(index) = rest.strip_prefix("active_tab=") {
            pane.active_tab = index.parse().expect("active tab must be an index");
            continue;
        }

        let rest = rest
            .strip_prefix("tab[")
            .unwrap_or_else(|| panic!("malformed tab line: {line:?}"));
        let (index, field) = rest
            .split_once("] ")
            .unwrap_or_else(|| panic!("malformed tab index: {line:?}"));
        let index: usize = index.parse().expect("tab index must be numeric");
        if let Some(fields) = field.strip_prefix("path=") {
            let (path, fields) = fields
                .split_once(" cursor=")
                .expect("tab line must contain cursor");
            let (cursor, selected) = fields
                .split_once(" selected=")
                .expect("tab line must contain selection");
            assert_eq!(index, pane.tabs.len(), "tab lines must be ordered");
            pane.tabs.push(ParsedSessionTab {
                path: path.to_owned(),
                cursor: (cursor != "(none)").then(|| cursor.to_owned()),
                selected: if selected == "(none)" {
                    Vec::new()
                } else {
                    selected.split(',').map(str::to_owned).collect()
                },
                ..ParsedSessionTab::default()
            });
            continue;
        }
        let tab = pane
            .tabs
            .get_mut(index)
            .unwrap_or_else(|| panic!("history precedes tab state at index {index}"));
        let (history, value) = field
            .split_once('=')
            .unwrap_or_else(|| panic!("malformed history line: {line:?}"));
        if value != "(none)" {
            match history {
                "history_back" => tab.history_back.push(value.to_owned()),
                "history_forward" => tab.history_forward.push(value.to_owned()),
                other => panic!("unexpected tab field {other:?}"),
            }
        }
    }
    sessions
}

/// quickthorn-cli-ls-workspace-session spec, "Navigate and list through the CLI"
/// scenario: navigating a pane into a subdirectory and listing its window
/// prints exactly that subdirectory's entries.
#[test]
fn navigate_into_subdirectory_lists_exactly_its_entries() {
    let dir = sample_dir();
    let names = window_lines(
        dir.path(),
        "exec cursor.to {\"index\":1}\nexec nav.enter\nquery window left\n",
    );
    assert_eq!(
        names,
        vec!["..".to_owned(), "inner.txt".to_owned()],
        "index 1 is the only directory (`sub`; the parent entry is index 0, \
         then dirs sort first); nav.enter must descend into it, and the window \
         must be the parent entry plus exactly its one file, not the root's contents"
    );
}

#[test]
fn refresh_preserves_date_sort_key_and_direction() {
    let dir = sample_dir();
    // Both date orders differ from the name order.
    for (name, seconds) in [("alpha.txt", 20), ("beta.txt", 30), ("gamma.log", 10)] {
        fs::File::options()
            .write(true)
            .open(dir.path().join(name))
            .expect("open fixture file")
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds))
            .expect("set fixture modification time");
    }
    let names = window_lines(
        dir.path(),
        "exec view.sort {\"key\":\"Mtime\",\"direction\":\"Desc\"}\n\
         query window left\n\
         exec nav.refresh\n\
         query window left\n\
         exec view.sort {\"key\":\"Mtime\"}\n\
         exec nav.refresh\n\
         query window left\n",
    );
    let descending = ["..", "sub", "beta.txt", "alpha.txt", "gamma.log"];
    assert_eq!(names.len(), 15);
    assert_eq!(&names[..5], &descending);
    assert_eq!(
        &names[5..10],
        &descending,
        "refresh reset descending date sort"
    );
    assert_eq!(
        &names[10..],
        &["..", "sub", "gamma.log", "alpha.txt", "beta.txt"]
    );
}

#[test]
fn folder_navigation_preserves_date_sort_key_and_direction() {
    let dir = sample_dir();
    let child = dir.path().join("sub");
    fs::write(child.join("newer.txt"), b"newer").expect("write newer child file");
    for (folder, name, seconds) in [
        (dir.path(), "alpha.txt", 20),
        (dir.path(), "beta.txt", 30),
        (dir.path(), "gamma.log", 10),
        (&child, "inner.txt", 10),
        (&child, "newer.txt", 20),
    ] {
        fs::File::options()
            .write(true)
            .open(folder.join(name))
            .expect("open fixture file")
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000 + seconds))
            .expect("set fixture modification time");
    }

    let names = window_lines(
        dir.path(),
        "exec view.sort {\"key\":\"Mtime\",\"direction\":\"Desc\"}\n\
         exec cursor.to {\"index\":1}\n\
         exec nav.enter\n\
         query window left\n\
         exec nav.parent\n\
         query window left\n\
         exec nav.history_back\n\
         query window left\n\
         exec nav.history_forward\n\
         query window left\n",
    );
    let in_child = ["..", "newer.txt", "inner.txt"];
    let in_parent = ["..", "sub", "beta.txt", "alpha.txt", "gamma.log"];
    assert_eq!(
        names,
        [in_child.as_slice(), &in_parent, &in_child, &in_parent].concat()
    );
}

/// The mutation-testing guard the group brief calls out by name: two tabs on
/// DIFFERENT directories with DISJOINT contents must list independently.
/// Asserted as exact `Vec<String>` equality on two SEPARATE process runs
/// (not a single combined-output regex) so each window's contents are
/// unambiguous, plus an explicit disjointness check.
#[test]
fn two_tabs_on_different_paths_list_independently() {
    let dir = sample_dir();
    let prefix = "exec tab.new\nexec cursor.to {\"index\":1}\nexec nav.enter\n";

    let tab2_window = window_lines(dir.path(), &format!("{prefix}query window left\n"));
    assert_eq!(
        tab2_window,
        vec!["..".to_owned(), "inner.txt".to_owned()],
        "the new (now active) tab must show `sub`'s own entry"
    );

    let tab1_window = window_lines(
        dir.path(),
        &format!("{prefix}exec tab.prev\nquery window left\n"),
    );
    assert_eq!(
        tab1_window,
        vec![
            "..".to_owned(),
            "sub".to_owned(),
            "alpha.txt".to_owned(),
            "beta.txt".to_owned(),
            "gamma.log".to_owned(),
        ],
        "tab.prev must switch back to the ORIGINAL tab, still at the root, \
         with the parent entry and all four of its own entries — not tab 2's directory"
    );
    assert!(
        tab1_window
            .iter()
            .filter(|name| name.as_str() != "..")
            .all(|name| {
                !tab2_window
                    .iter()
                    .filter(|other| other.as_str() != "..")
                    .any(|other| other == name)
            }),
        "the two tabs' windows must share no entries: tab1={tab1_window:?}, tab2={tab2_window:?}"
    );
}

/// `nav.root` failed with "no mount covers path: /" on Windows, where only
/// drives are mounted. It must land on the folder's own drive (`/` on Unix).
#[test]
fn root_goes_to_the_top_of_the_current_drive() {
    let dir = sample_dir();
    let output = run_workspace_script(
        dir.path(),
        "query path left\nexec nav.root\nquery path left\n",
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let paths: Vec<_> = stdout
        .lines()
        .filter_map(|line| line.strip_prefix("path: "))
        .collect();
    let [before, after] = paths[..] else {
        panic!("expected two paths in {stdout}");
    };
    let expected = if cfg!(windows) { &before[..2] } else { "/" };
    assert_eq!(after, expected);
}

/// quickthorn-cli-ls-workspace-session spec, "History is drivable" scenario:
/// navigating forward then back reports the previously visited directory —
/// asserted on the exact set of names, which for this fixture uniquely
/// identifies "back at the root" vs. "still in `sub`".
#[test]
fn history_back_returns_to_the_previous_directorys_exact_contents() {
    let dir = sample_dir();
    let names = window_lines(
        dir.path(),
        "exec cursor.to {\"index\":1}\nexec nav.enter\nexec nav.history_back\nquery window left\n",
    );
    assert_eq!(
        names,
        vec![
            "..".to_owned(),
            "sub".to_owned(),
            "alpha.txt".to_owned(),
            "beta.txt".to_owned(),
            "gamma.log".to_owned(),
        ],
        "nav.history_back must return to the root directory's exact contents"
    );
}

/// `query tab-history` answers through `Query::TabHistory`: after entering
/// a subdirectory, the back stack holds the root path this fixture opened
/// at (captured via `query path` before the enter, so the expected value
/// comes from the same session's own path — not a hard-coded OS string).
#[test]
fn tab_history_query_reports_back_stack_after_enter() {
    let dir = sample_dir();
    let root_path_out = run_workspace_script(dir.path(), "query path left\n");
    assert!(
        root_path_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&root_path_out.stderr)
    );
    let root_line = String::from_utf8_lossy(&root_path_out.stdout);
    let root_path = root_line
        .trim()
        .strip_prefix("path: ")
        .unwrap_or_else(|| panic!("expected `path: …` line, got: {root_line:?}"));

    let output = run_workspace_script(
        dir.path(),
        "exec cursor.to {\"index\":1}\nexec nav.enter\nquery tab-history\n",
    );
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    let expected_back = format!("back: {root_path}");
    assert_eq!(
        lines,
        vec![expected_back.as_str(), "forward: (none)"],
        "after entering `sub`, back must hold the root path and forward must be empty"
    );
}

/// `cursor.to` at a valid index really moves the cursor (the positive
/// counterpart to the out-of-range rejection test in
/// `tests/workspace_dispatch_errors.rs`) — asserted via `query cursor`.
#[test]
fn cursor_to_a_valid_index_moves_the_cursor_to_that_entry() {
    let dir = sample_dir();
    let output = run_workspace_script(
        dir.path(),
        "exec cursor.to {\"index\":2}\nquery cursor left\n",
    );
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    // View order is the parent entry, then dirs-first, then name-ascending:
    // index 2 = alpha.txt.
    assert_eq!(stdout.trim_end(), "cursor: alpha.txt");
}

/// Phase 4: a fresh child-directory tab is usable without an Arrow key.
#[test]
fn cursor_query_before_any_movement_reports_the_parent() {
    let dir = sample_dir();
    let output = run_workspace_script(dir.path(), "query cursor left\n");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.trim_end(), "cursor: ..");
}

/// The shipping CLI accepts the opaque startup id allocated to the right
/// pane, then a fresh `query session` proves both owner activation and exact
/// preservation of every tab field. Workspace construction allocates from
/// zero, left then right (`Workspace::new_with_clock_drives_and_settings`),
/// so the right startup tab's opaque id is 1 for each fresh CLI process.
#[test]
fn tab_activate_by_opaque_startup_id_preserves_sibling_and_tab_state() {
    let dir = sample_dir();
    let startup_right_tab_id = 1_u64;
    let script = format!(
        concat!(
            "exec cursor.to {{\"index\":2}}\n",
            "exec select.toggle_at {{\"index\":2}}\n",
            "exec tab.new\n",
            "exec panel.switch\n",
            "exec cursor.to {{\"index\":1}}\n",
            "exec nav.enter\n",
            "exec tab.new\n",
            "exec panel.switch\n",
            "query session\n",
            "exec tab.activate {{\"tab\":{}}}\n",
            "query session\n",
        ),
        startup_right_tab_id
    );
    let output = run_workspace_script(dir.path(), &script);
    assert!(
        output.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("session output must be UTF-8");
    let snapshots = parsed_sessions(&stdout);
    assert_eq!(snapshots.len(), 2, "expected pre/post session queries");
    let before = &snapshots[0];
    let after = &snapshots[1];

    assert_eq!(before.active_side, "left");
    assert!(
        before.left.tabs.len() > 1 && before.right.tabs.len() > 1,
        "fixture must create multiple tabs in both panes"
    );
    let background_target_index = 0;
    assert_ne!(
        before.right.active_tab, background_target_index,
        "startup right tab must be in the background before activation"
    );
    assert!(
        before.left.tabs.iter().any(|tab| !tab.selected.is_empty()),
        "sibling fixture must carry selection state"
    );
    assert!(
        before
            .right
            .tabs
            .iter()
            .any(|tab| !tab.history_back.is_empty()),
        "target pane fixture must carry navigation history"
    );

    assert_eq!(after.active_side, "right");
    assert_eq!(after.right.active_tab, background_target_index);
    assert_eq!(
        after.left, before.left,
        "activation must preserve sibling tab order, paths, active index, cursor, selection, and history"
    );
    assert_eq!(
        after.right.tabs, before.right.tabs,
        "activation must preserve every target-pane tab's path, cursor, selection, and history"
    );
}

/// P2 quick-filter entry: the actual CLI dispatches the UI entry without
/// changing the committed filter, while the explicit headless command still
/// changes the listed rows.
#[test]
fn quick_filter_ui_entry_is_a_no_op_but_functional_command_changes_rows() {
    let dir = sample_dir();
    let rows = window_lines(
        dir.path(),
        "exec nav.quick_filter {\"pattern\":\"beta\"}\n\
         query window left\n\
         exec ui.quick_filter_open\n\
         query window left\n\
         exec nav.quick_filter {\"pattern\":\"alpha\"}\n\
         query window left\n",
    );

    assert_eq!(
        rows,
        ["..", "beta.txt", "..", "beta.txt", "..", "alpha.txt",]
    );
}

#[test]
fn filename_quick_search_changes_the_persisted_cursor_without_filtering_rows() {
    let dir = sample_dir();
    let output = run_workspace_script(dir.path(), "wait\nexec select.pattern {\"pattern\":\"alpha\"}\nexec cursor.quick_search {\"action\":\"text\",\"text\":\"B\"}\nquery session\nquery window left\nexec cursor.quick_search {\"action\":\"text\",\"text\":\"z\"}\nquery session\n");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8");
    let session_lines = stdout
        .lines()
        .filter(|line| line.starts_with("session: "))
        .collect::<Vec<_>>()
        .join("\n");
    let sessions = parsed_sessions(&session_lines);
    assert_eq!(sessions.len(), 2);
    for session in sessions {
        assert_eq!(session.left.tabs[0].cursor.as_deref(), Some("beta.txt"));
        assert_eq!(session.left.tabs[0].selected, ["alpha.txt"]);
    }
    let names = stdout
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(name, _)| name))
        .collect::<Vec<_>>();
    assert_eq!(names, ["..", "sub", "alpha.txt", "beta.txt", "gamma.log"]);
}

#[test]
fn filename_quick_search_settings_round_trip_through_the_real_cli() {
    let fixture = tempfile::tempdir().expect("isolated settings");
    let store = quickthorn_core::SettingsStore::at(fixture.path().join("settings.toml"));
    for (value, expected) in [
        ("typing", quickthorn_api::QuickSearchMode::Typing),
        ("ctrl_alt", quickthorn_api::QuickSearchMode::CtrlAlt),
        ("off", quickthorn_api::QuickSearchMode::Off),
        ("command_line", quickthorn_api::QuickSearchMode::CommandLine),
    ] {
        let result = quickthorn_cli()
            .args(["settings", "--store"])
            .arg(store.path())
            .args(["set", "keymap.quick_search", value])
            .output()
            .expect("set mode");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            store.load().expect("stored settings").keymap.quick_search,
            expected
        );
        let shown = quickthorn_cli()
            .args(["settings", "--store"])
            .arg(store.path())
            .output()
            .expect("show settings");
        assert!(
            shown.status.success(),
            "{}",
            String::from_utf8_lossy(&shown.stderr)
        );
        assert!(String::from_utf8_lossy(&shown.stdout)
            .contains(&format!("keymap.quick_search={value}")));
    }
    let before = fs::read(store.path()).expect("saved bytes");
    let invalid = quickthorn_cli()
        .args(["settings", "--store"])
        .arg(store.path())
        .args(["set", "keymap.quick_search", "invalid"])
        .output()
        .expect("refuse invalid mode");
    assert!(!invalid.status.success());
    assert_eq!(fs::read(store.path()).expect("unchanged bytes"), before);
}
