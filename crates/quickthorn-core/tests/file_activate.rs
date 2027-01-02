//! Shared `file.activate` contract: one validated target, independent of marks.
#![allow(clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use quickthorn_api::{ApiErrorKind, PaneSide, WindowResult};
use quickthorn_core::{build_registry, handle_command, ListingSession, Registry, Workspace};
use quickthorn_platform::launcher::{
    ActivationClass, ExecutableLauncher, FakeLauncher, LaunchError, LaunchPlan,
};
use quickthorn_platform::opener::{FakeOpener, SystemOpener};
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{LocalProvider, MountTable, VPath, VfsName, VfsProvider};
use serde_json::{json, Value};

fn vp(s: &str) -> VPath {
    VPath::parse(s).expect("valid test path")
}

fn wait_listing(session: &ListingSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.is_complete() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(session.is_complete(), "listing never completed");
}

fn wait_find(session: &quickthorn_core::FindSession) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.is_complete() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(session.is_complete(), "find never completed");
}

fn mounts_fake(vfs: FakeVfs) -> MountTable {
    let mut table = MountTable::new();
    table.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
    table
}

fn fake_workspace(vfs: FakeVfs, left: &str, right: &str) -> Workspace {
    let ws = Workspace::new(mounts_fake(vfs), vp(left), vp(right)).expect("workspace");
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );
    wait_listing(
        ws.column(PaneSide::Right)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );
    ws
}

struct LocalPane {
    #[cfg_attr(not(unix), allow(dead_code))]
    dir: tempfile::TempDir,
    provider: Arc<LocalProvider>,
    ws: Workspace,
}

fn local_workspace(files: &[(&str, &[u8])]) -> LocalPane {
    local_workspace_with_dirs(files, &[])
}

fn local_workspace_with_dirs(files: &[(&str, &[u8])], dirs: &[&str]) -> LocalPane {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let left_os = dir.path().join("left");
    let right_os = dir.path().join("right");
    std::fs::create_dir(&left_os).expect("left");
    std::fs::create_dir(&right_os).expect("right");
    for name in dirs {
        std::fs::create_dir_all(left_os.join(name)).expect("seed dir");
    }
    for (name, bytes) in files {
        let path = left_os.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("nested dir");
        }
        std::fs::write(&path, bytes).expect("seed file");
    }
    let provider = Arc::new(LocalProvider::new(dir.path().to_path_buf()));
    let provider_dyn = Arc::clone(&provider) as Arc<dyn VfsProvider + Send + Sync>;
    let mut table = MountTable::new();
    table.mount(VPath::from_segments(Vec::new()), provider_dyn);
    let ws = Workspace::new(table, vp("/left"), vp("/right")).expect("workspace");
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );
    wait_listing(
        ws.column(PaneSide::Right)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );
    LocalPane { dir, provider, ws }
}

fn os_path(pane: &LocalPane, vpath: &str) -> PathBuf {
    pane.provider.to_os_path(&vp(vpath)).expect("local OS path")
}

fn window(ws: &Workspace) -> WindowResult {
    ws.column(PaneSide::Left)
        .active()
        .file()
        .expect("file fixture")
        .query_window(0, u32::MAX)
}

fn index_of(ws: &Workspace, name: &str) -> u64 {
    window(ws)
        .rows
        .iter()
        .position(|row| row.name == name)
        .unwrap_or_else(|| panic!("fixture row {name:?} must be visible")) as u64
}

fn selected_names(ws: &Workspace) -> BTreeSet<String> {
    window(ws)
        .rows
        .iter()
        .filter(|row| row.selected)
        .map(|row| row.name.clone())
        .collect()
}

fn cursor_name(ws: &Workspace) -> Option<String> {
    let rendered = window(ws);
    rendered
        .cursor_index
        .and_then(|index| rendered.rows.get(index as usize))
        .map(|row| row.name.clone())
}

fn exec(ws: &mut Workspace, registry: &Registry<Workspace>, id: &str, args: Value) {
    handle_command(
        ws,
        registry,
        quickthorn_api::Command::Execute {
            binding_chord: None,
            id: id.to_owned(),
            args,
        },
    )
    .unwrap_or_else(|error| panic!("{id} Execute must succeed, got {error:?}"));
    complete_pending_launch(ws);
}

fn exec_err(
    ws: &mut Workspace,
    registry: &Registry<Workspace>,
    id: &str,
    args: Value,
) -> quickthorn_api::ApiError {
    match handle_command(
        ws,
        registry,
        quickthorn_api::Command::Execute {
            binding_chord: None,
            id: id.to_owned(),
            args,
        },
    ) {
        Err(error) => error,
        Ok(_) => match ws.apply_pending_executable_launch() {
            Err(error) => error.into(),
            Ok(()) => panic!("{id} must refuse"),
        },
    }
}

fn complete_pending_launch(ws: &mut Workspace) {
    ws.apply_pending_executable_launch()
        .unwrap_or_else(|error| panic!("pending executable launch must succeed, got {error:?}"));
}

fn toggle_named(ws: &mut Workspace, registry: &Registry<Workspace>, name: &str) {
    exec(
        ws,
        registry,
        "select.toggle_at",
        json!({ "index": index_of(ws, name) }),
    );
}

fn cursor_to_named(ws: &mut Workspace, registry: &Registry<Workspace>, name: &str) {
    exec(
        ws,
        registry,
        "cursor.to",
        json!({ "index": index_of(ws, name) }),
    );
}

fn fixture_zip_with_member(member_name: &str, member_bytes: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(member_name, opts).expect("start member");
        zip.write_all(member_bytes).expect("write member");
        zip.finish().expect("finish zip");
    }
    cursor.into_inner()
}

/// Ordinary local file: association-open of that path only.
#[test]
fn activate_opens_the_ordinary_file_not_its_marked_peers() {
    let mut pane = local_workspace(&[
        ("alpha.txt", b"alpha-bytes"),
        ("echo.pdf", b"%PDF-echo"),
        ("charlie.log", b"charlie-bytes"),
    ]);
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    pane.ws
        .set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");

    toggle_named(&mut pane.ws, &registry, "alpha.txt");
    toggle_named(&mut pane.ws, &registry, "charlie.log");
    cursor_to_named(&mut pane.ws, &registry, "echo.pdf");
    let marked = selected_names(&pane.ws);
    assert_eq!(
        marked,
        ["alpha.txt", "charlie.log"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    assert_ne!(
        cursor_name(&pane.ws).as_deref(),
        Some("alpha.txt"),
        "fixture: cursor must sit on echo, not a marked peer"
    );

    exec(&mut pane.ws, &registry, "file.activate", json!({}));

    let expected = os_path(&pane, "/left/echo.pdf");
    assert_eq!(
        opener.opened(),
        vec![expected],
        "only the activated ordinary file is handed to the association opener"
    );
    assert!(
        launcher.launched().is_empty(),
        "ordinary files must not go through the executable launcher"
    );
    assert_eq!(
        selected_names(&pane.ws),
        marked,
        "unrelated marks must survive an association open"
    );
    assert_eq!(
        pane.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left")
    );
}

/// Direct executable: one launch, containing directory as cwd.
#[test]
fn activate_launches_the_direct_executable_once_with_containing_cwd() {
    let mut pane = local_workspace(&[
        ("notes.txt", b"not-runnable"),
        ("run-me", b"#!/bin/sh\nexit 0\n"),
    ]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = pane.dir.path().join("left/run-me");
        let mut perms = std::fs::metadata(&bin).expect("stat").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin, perms).expect("chmod");
    }
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    let expected = os_path(&pane, "/left/run-me");
    let expected_cwd = expected.parent().expect("parent").to_path_buf();
    launcher.treat_as_runnable(expected.clone());
    pane.ws
        .set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut pane.ws, &registry, "run-me");

    exec(&mut pane.ws, &registry, "file.activate", json!({}));

    let launched = launcher.launched();
    assert_eq!(launched.len(), 1, "exactly one launch of the executable");
    assert_eq!(launched[0].program, expected);
    assert_eq!(
        launched[0].argv,
        vec![expected.as_os_str().to_os_string()],
        "argv is the program path only, not a shell string"
    );
    assert_eq!(launched[0].cwd, expected_cwd);
    assert!(
        opener.opened().is_empty(),
        "a direct executable must not be association-opened, opened={:?}",
        opener.opened()
    );
    assert_eq!(
        pane.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left")
    );
}

/// Folder: enter once using existing nav semantics.
#[test]
fn activate_enters_a_directory_once() {
    let vfs = FakeVfs::builder()
        .dir("/left")
        .dir("/left/docs")
        .file("/left/docs/readme.txt", 4)
        .file("/left/notes.txt", 2)
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/left", "/right");
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    ws.set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    ws.set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut ws, &registry, "docs");

    exec(&mut ws, &registry, "file.activate", json!({}));
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );

    assert_eq!(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left/docs")
    );
    assert_eq!(
        window(&ws)
            .rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        vec!["..", "readme.txt"],
        "entered directory listing comes from the docs fixture, not notes.txt"
    );
    assert!(opener.opened().is_empty());
    assert!(launcher.launched().is_empty());
}

/// Supported archive: existing mount/browse once.
#[test]
fn activate_mounts_and_enters_a_supported_archive_once() {
    let member_name = "inside.txt";
    let zip_bytes = fixture_zip_with_member(member_name, b"from-zip");
    let vfs = FakeVfs::builder()
        .dir("/left")
        .file_with_content("/left/backup.zip", zip_bytes)
        .file("/left/notes.txt", 2)
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/left", "/right");
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    ws.set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    ws.set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut ws, &registry, "backup.zip");

    exec(&mut ws, &registry, "file.activate", json!({}));
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );

    assert_eq!(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left/backup.zip")
    );
    assert_eq!(
        window(&ws)
            .rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        vec!["..", member_name],
        "archive browse must list the zip member, not notes.txt"
    );
    assert!(opener.opened().is_empty());
    assert!(launcher.launched().is_empty());
}

/// Flagged/synthetic parent: parent navigation, not enter-into-`..`.
#[test]
fn activate_on_synthetic_parent_navigates_up() {
    let vfs = FakeVfs::builder()
        .dir("/left")
        .dir("/left/nested")
        .dir("/left/nested/docs")
        .file("/left/nested/notes.txt", 2)
        .dir_named("/left/nested", VfsName::from(".."))
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/left/nested", "/right");
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    ws.set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    ws.set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut ws, &registry, "..");

    exec(&mut ws, &registry, "file.activate", json!({}));
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );

    assert_eq!(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left"),
        "parent activation must call parent navigation, not enter a `..` child"
    );
    let names: BTreeSet<_> = window(&ws)
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect();
    assert!(
        names.iter().any(|name| name == "nested"),
        "parent listing must show the directory just exited, got {names:?}"
    );
    assert!(
        !names.iter().any(|name| name == "notes.txt"),
        "must not have entered the nested directory's `..` child, got {names:?}"
    );
    assert!(opener.opened().is_empty());
    assert!(launcher.launched().is_empty());
}

/// Double-clicking `..` in a folder whose listing changed after it was drawn
/// still goes up: the desktop sometimes ignored the double-click because the
/// rendered generation was one behind.
#[test]
fn parent_row_activation_survives_a_listing_change_since_render() {
    let vfs = FakeVfs::builder()
        .dir("/a")
        .dir("/a/b")
        .file("/a/b/one.txt", 1)
        .file("/a/b/two.txt", 2)
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/a/b", "/right");
    let registry = build_registry().expect("registry");
    let rendered = window(&ws);
    exec(
        &mut ws,
        &registry,
        "view.sort",
        json!({ "key": "Size", "direction": "Desc" }),
    );
    assert_ne!(
        window(&ws).generation,
        rendered.generation,
        "sort must move the generation"
    );
    exec(
        &mut ws,
        &registry,
        "file.activate",
        json!({
            "index": 0,
            "generation": rendered.generation,
            "source_id": rendered.source_id,
            "pane": "left",
        }),
    );
    let file = ws.column(PaneSide::Left).active().file().expect("file");
    wait_listing(file.session());
    assert_eq!(file.path(), &vp("/a"));
}

/// Double-clicking a folder whose row moved after it was drawn enters that
/// folder: with its entry token, core follows the object, not the stale index.
#[test]
fn row_activation_follows_the_clicked_folder_after_the_listing_changed() {
    let vfs = FakeVfs::builder()
        .dir("/left")
        .dir("/left/alpha")
        .dir("/left/beta")
        .file("/left/beta/inside.txt", 1)
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/left", "/right");
    let registry = build_registry().expect("registry");
    let rendered = window(&ws);
    let index = index_of(&ws, "beta");
    let token = rendered.rows[index as usize]
        .entry_token
        .clone()
        .expect("listing rows carry entry tokens");
    exec(
        &mut ws,
        &registry,
        "view.sort",
        json!({ "key": "Name", "direction": "Desc" }),
    );
    assert_ne!(
        index_of(&ws, "beta"),
        index,
        "the sort must move the clicked row"
    );
    let stale = json!({
        "index": index,
        "generation": rendered.generation,
        "source_id": rendered.source_id,
        "pane": "left",
    });
    let err = exec_err(&mut ws, &registry, "file.activate", stale.clone());
    assert!(
        matches!(err.kind, ApiErrorKind::CursorGenerationMismatch { .. }),
        "without a token a stale index stays refused, got {err:?}"
    );
    let mut followed = stale;
    followed["entry_token"] = json!(token);
    exec(&mut ws, &registry, "file.activate", followed);
    let file = ws.column(PaneSide::Left).active().file().expect("file");
    wait_listing(file.session());
    assert_eq!(file.path(), &vp("/left/beta"));
}

/// A token that no longer names any row is refused, never activating
/// whatever now sits at the clicked index.
#[test]
fn row_activation_refuses_a_token_no_row_carries() {
    let vfs = FakeVfs::builder()
        .dir("/left")
        .dir("/left/alpha")
        .dir("/left/beta")
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/left", "/right");
    let registry = build_registry().expect("registry");
    let rendered = window(&ws);
    exec(
        &mut ws,
        &registry,
        "view.sort",
        json!({ "key": "Name", "direction": "Desc" }),
    );
    let alpha = index_of(&ws, "alpha");
    let err = exec_err(
        &mut ws,
        &registry,
        "file.activate",
        json!({
            "index": alpha,
            "generation": rendered.generation,
            "source_id": rendered.source_id,
            "pane": "left",
            "entry_token": "no-such-object",
        }),
    );
    assert!(
        matches!(err.kind, ApiErrorKind::CursorGenerationMismatch { .. }),
        "got {err:?}"
    );
    let file = ws.column(PaneSide::Left).active().file().expect("file");
    assert_eq!(file.path(), &vp("/left"));
}

/// Double-clicking the `..` row again and again climbs one folder each time.
#[test]
fn repeated_mouse_activation_of_parent_row_keeps_climbing() {
    let vfs = FakeVfs::builder()
        .dir("/a")
        .dir("/a/b")
        .dir("/a/b/c")
        .dir("/a/b/c/d")
        .dir("/a/b/c/d/e")
        .dir("/a/b/c/d/e/f")
        .file("/a/b/c/d/e/f/leaf.txt", 1)
        .dir("/right")
        .build();
    let mut ws = fake_workspace(vfs, "/a/b/c/d/e/f", "/right");
    let registry = build_registry().expect("registry");
    for expected in ["/a/b/c/d/e", "/a/b/c/d", "/a/b/c", "/a/b", "/a"] {
        let rendered = window(&ws);
        exec(&mut ws, &registry, "cursor.to", json!({ "index": 0 }));
        exec(
            &mut ws,
            &registry,
            "file.activate",
            json!({
                "index": 0,
                "generation": rendered.generation,
                "source_id": rendered.source_id,
                "pane": "left",
            }),
        );
        let file = ws.column(PaneSide::Left).active().file().expect("file");
        wait_listing(file.session());
        assert_eq!(file.path(), &vp(expected));
    }
}

/// Find-result file hit: reveal parent and land cursor (`jump_find` contract).
#[test]
fn activate_on_find_file_hit_reveals_parent_and_lands_cursor() {
    let vfs = FakeVfs::builder()
        .dir("/")
        .dir("/work")
        .dir("/nest")
        .file("/nest/target.txt", 1)
        .file("/work/decoy.txt", 1)
        .build();
    let mut ws = fake_workspace(vfs, "/work", "/");
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    ws.set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    ws.set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    exec(
        &mut ws,
        &registry,
        "find.start",
        json!({ "name": "target.txt", "root": "/" }),
    );
    wait_find(ws.find_session().expect("session"));
    exec(&mut ws, &registry, "find.feed_to_listbox", json!(null));

    exec(&mut ws, &registry, "file.activate", json!({}));
    wait_listing(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session(),
    );

    assert_eq!(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/nest")
    );
    assert_eq!(cursor_name(&ws).as_deref(), Some("target.txt"));
    assert!(opener.opened().is_empty());
    assert!(launcher.launched().is_empty());
}

/// Unrelated marked peers stay marked and are not opened or launched.
#[test]
fn activate_does_not_open_or_launch_unrelated_marked_peers() {
    let mut pane = local_workspace(&[
        ("alpha.txt", b"alpha-bytes"),
        ("echo.pdf", b"%PDF-echo"),
        ("charlie.log", b"charlie-bytes"),
    ]);
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    pane.ws
        .set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    toggle_named(&mut pane.ws, &registry, "alpha.txt");
    toggle_named(&mut pane.ws, &registry, "charlie.log");
    cursor_to_named(&mut pane.ws, &registry, "echo.pdf");
    let marked = selected_names(&pane.ws);

    exec(&mut pane.ws, &registry, "file.activate", json!({}));

    let expected = os_path(&pane, "/left/echo.pdf");
    assert_eq!(opener.opened(), vec![expected.clone()]);
    assert!(!opener
        .opened()
        .iter()
        .any(|p| { p.ends_with("alpha.txt") || p.ends_with("charlie.log") }));
    assert!(launcher.launched().is_empty());
    assert_eq!(selected_names(&pane.ws), marked);
    let _ = expected;
}

/// Spaces and shell metacharacters stay filename characters, not interpolated.
#[test]
fn activate_passes_metacharacter_path_as_one_exact_argument() {
    let name = "run me;$x & `uname`";
    let mut pane = local_workspace(&[("notes.txt", b"loser"), (name, b"#!/bin/sh\nexit 0\n")]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = pane.dir.path().join("left").join(name);
        let mut perms = std::fs::metadata(&bin).expect("stat").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin, perms).expect("chmod");
    }
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    let expected = os_path(&pane, &format!("/left/{name}"));
    launcher.treat_as_runnable(expected.clone());
    pane.ws
        .set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut pane.ws, &registry, name);

    exec(&mut pane.ws, &registry, "file.activate", json!({}));

    let launched = launcher.launched();
    assert_eq!(launched.len(), 1);
    assert_eq!(launched[0].program, expected);
    assert_eq!(launched[0].argv, vec![expected.as_os_str().to_os_string()]);
    assert_eq!(
        launched[0].argv.len(),
        1,
        "spaces and metacharacters stay inside one argv slot, got {:?}",
        launched[0].argv
    );
    assert!(opener.opened().is_empty());
}

/// `.app` directories are OS items, never entered like a folder.
#[test]
fn activate_app_bundle_directory_does_not_enter() {
    let mut pane = local_workspace_with_dirs(&[("loser.txt", b"not-the-bundle")], &["Foo.app"]);
    let opener = Arc::new(FakeOpener::new());
    let launcher = Arc::new(FakeLauncher::new());
    let bundle = os_path(&pane, "/left/Foo.app");
    let loser = os_path(&pane, "/left/loser.txt");
    assert!(bundle.is_dir(), "fixture: Foo.app must be a directory");
    assert!(
        loser.is_file(),
        "fixture: loser.txt must be a distinct file"
    );
    assert_ne!(bundle, loser);
    launcher.treat_as_unsupported(
        bundle.clone(),
        "macOS application bundles can only be launched on macOS",
    );
    pane.ws
        .set_system_opener(Arc::clone(&opener) as Arc<dyn SystemOpener>);
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    let rendered = window(&pane.ws);
    let foo_is_dir = rendered
        .rows
        .iter()
        .find(|row| row.name == "Foo.app")
        .unwrap_or_else(|| panic!("fixture row Foo.app must be visible"))
        .is_dir;
    assert!(foo_is_dir, "fixture: Foo.app must list as a directory");
    cursor_to_named(&mut pane.ws, &registry, "Foo.app");

    let err = exec_err(&mut pane.ws, &registry, "file.activate", json!({}));
    assert_eq!(err.kind, ApiErrorKind::ExecutableUnsupported);
    assert_eq!(
        pane.ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path(),
        &vp("/left"),
        "activating Foo.app must not browse into the bundle, loser was {}",
        loser.display()
    );
    assert!(
        opener.opened().is_empty(),
        "an .app directory must not association-open, opened={:?}",
        opener.opened()
    );
    assert!(!opener.opened().contains(&loser));
    assert!(launcher.launched().is_empty());
}

struct LockAwareLauncher {
    inner: FakeLauncher,
    lock_held: Arc<AtomicBool>,
}

impl LockAwareLauncher {
    fn launched(&self) -> Vec<quickthorn_platform::launcher::LaunchRecord> {
        self.inner.launched()
    }
}

impl ExecutableLauncher for LockAwareLauncher {
    fn classify(&self, path: &Path) -> Result<ActivationClass, LaunchError> {
        self.inner.classify(path)
    }

    fn launch(&self, plan: &LaunchPlan) -> Result<(), LaunchError> {
        assert!(
            !self.lock_held.load(Ordering::SeqCst),
            "executable launch ran while the workspace mutex was held"
        );
        self.inner.launch(plan)
    }
}

/// Spawn happens after the workspace mutex is dropped.
#[test]
fn activate_executable_launch_runs_after_workspace_mutex_is_dropped() {
    let mut pane = local_workspace(&[("run-me", b"#!/bin/sh\nexit 0\n"), ("notes.txt", b"n")]);
    let expected = os_path(&pane, "/left/run-me");
    let lock_held = Arc::new(AtomicBool::new(false));
    let launcher = Arc::new(LockAwareLauncher {
        inner: FakeLauncher::new(),
        lock_held: Arc::clone(&lock_held),
    });
    launcher.inner.treat_as_runnable(expected.clone());
    pane.ws
        .set_executable_launcher(Arc::clone(&launcher) as Arc<dyn ExecutableLauncher>);
    let registry = build_registry().expect("registry");
    cursor_to_named(&mut pane.ws, &registry, "run-me");

    let mutex = Mutex::new(pane.ws);
    lock_held.store(true, Ordering::SeqCst);
    let pending = {
        let mut guard = mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        handle_command(
            &mut guard,
            &registry,
            quickthorn_api::Command::Execute {
                binding_chord: None,
                id: "file.activate".to_owned(),
                args: json!({}),
            },
        )
        .expect("activate under the mutex must only classify");
        guard.take_pending_executable_launch()
    };
    lock_held.store(false, Ordering::SeqCst);
    let pending = pending.expect("activate must store a follow-up launch");
    pending.run().expect("follow-up launch");
    let launched = launcher.launched();
    assert_eq!(
        launched.len(),
        1,
        "exactly one launch after the mutex dropped"
    );
    assert_eq!(launched[0].program, expected);
}
