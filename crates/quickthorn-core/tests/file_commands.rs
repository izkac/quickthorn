//! The six `file.*` commands, dispatched the way a keystroke dispatches them.
//!
//! `job_surface.rs` next door proves the *wire* job commands (`SubmitJob`,
//! `PauseJob`, …), which carry their own paths and never touch the registry,
//! the selection, or the pane geometry. This file proves the other path — the
//! one a keymap reaches: `Command::Execute { id: "file.copy", .. }` against a
//! workspace with an engine attached, where the handler has to turn *what the
//! user was looking at* into *these files* before anything is queued.
//!
//! Those two steps are the whole risk. A handler that copied the wrong entry,
//! or copied into the pane it was standing in, would submit a perfectly valid
//! job and report success — so nothing here asserts that a dispatch returned
//! `Ok`, or that "a job appeared". Every test names the entries it expects to
//! find (and not find) in each pane's directory afterwards, read back off the
//! provider the engine actually wrote to.
//!
//! An integration test rather than a `#[cfg(test)]` module, for the reason
//! `job_surface.rs` gives: from out here the handlers are reachable only
//! through what the crate exports, so "dispatched through the registry" is
//! enforced by the compiler rather than by the author remembering.
//!
//! **Assert work, not wall-clock** (`AGENTS.md`): every wait below is a
//! bounded poll on a condition the code under test is what makes true, and the
//! condition is "the job stopped moving on its own" — terminal, paused, or
//! parked on a collision — so a handler that queues a job which *cannot*
//! finish fails in milliseconds instead of hanging until a deadline.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use quickthorn_api::{
    ApiError, ApiErrorKind, Command, FileExport, JobInfo, JobState, PaneSide, Query, QueryResult,
    TabId, WindowResult,
};
use quickthorn_core::{
    build_registry, default_keymap, handle_command, handle_query, Category, Keymap, Registry,
    SettingsStore, Workspace,
};
use quickthorn_platform::trash::FakeTrash;
use quickthorn_testkit::{FakeVfs, FaultRule, OpKind};
use quickthorn_vfs::{
    ListOptions, LocalProvider, MountTable, VPath, VfsProvider, ZipArchiveProvider,
};
use serde_json::{json, Value};

// ------------------------------------------------------------- fixtures ---

/// Where the left pane stands. Four entries, two of them `.txt`, so a
/// selection and a cursor can be made to disagree — and one of them a
/// non-empty directory, so a chosen set can contain something that only a
/// recursive operation can act on.
const LEFT: &str = "/left";
/// Where the right pane stands — not empty, so "the copy landed in the other
/// pane" is distinguishable from "the other pane got replaced".
const RIGHT: &str = "/right";

/// The directory in the left pane, and the child that makes it non-empty.
///
/// `file.delete_permanent` submits `recursive: true`, and a non-empty directory
/// is the only thing that can tell that field's two values apart: with
/// `recursive: false` the delete fails on the directory and the job ends
/// `CompletedWithErrors`, so a chosen set of plain files proves nothing about
/// it. The child is deliberately NOT a `.txt`, so the `*.txt` selections
/// elsewhere in this file cannot reach it even if a future filter ever looked
/// below the view.
const NESTED: &str = "nested";
const NESTED_CHILD: &str = "/left/nested/inner.dat";

fn vp(path: &str) -> VPath {
    VPath::parse(path).expect("valid test path")
}

fn tree() -> Arc<FakeVfs> {
    Arc::new(
        FakeVfs::builder()
            .dir(LEFT)
            .dir(RIGHT)
            .dir("/left/nested")
            .file_with_content("/left/alpha.txt", b"alpha".to_vec())
            .file_with_content("/left/beta.txt", b"beta".to_vec())
            .file_with_content("/left/gamma.log", b"gamma".to_vec())
            .file_with_content(NESTED_CHILD, b"inner".to_vec())
            .file_with_content("/right/delta.dat", b"delta".to_vec())
            .build(),
    )
}

/// Every entry name directly under `dir`, as a set — the assertion shape that
/// makes "this landed AND nothing else did" one statement.
fn names(vfs: &FakeVfs, dir: &str) -> BTreeSet<String> {
    vfs.list(&vp(dir), ListOptions::default())
        .expect("list")
        .map(|entry| entry.expect("entry").name.display())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn read(vfs: &FakeVfs, path: &str) -> Vec<u8> {
    vfs.read(&vp(path))
        .expect("read must open")
        .read_to_end()
        .expect("read must drain")
}

/// Block until `predicate` holds, failing rather than hanging. The deadline
/// bounds a *failure*: a passing run leaves as soon as the condition is true.
fn until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !predicate() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A job that will not change again unless somebody does something.
///
/// Terminal is the ordinary case; `Paused` and `AwaitingDecision` are here
/// because the handlers submit under [`quickthorn_ops::ConflictPolicy::Ask`], so a
/// handler that aimed a copy at the directory it was copying *from* parks on
/// its own collision. Waiting only for terminal would turn that mistake into a
/// thirty-second hang and a timeout message that says nothing; treating it as
/// settled makes the very next assertion — *the state is `Completed`* — the one
/// that fails, and it names what actually went wrong.
fn settled(info: &JobInfo) -> bool {
    info.state.is_terminal()
        || info.state == JobState::Paused
        || info.state == JobState::AwaitingDecision
}

// ----------------------------------------------------------- the panel ---

/// Two panes over one tree, with an engine attached, driven only through
/// `handle_command`/`handle_query`.
struct Panel {
    ws: Workspace,
    registry: Registry<Workspace>,
    keymap: Keymap,
    vfs: Arc<FakeVfs>,
    /// Backing directory for a settings store attached via
    /// [`Self::set_confirm_permanent_delete`], if any. Held here (not
    /// dropped at the end of that method) because `SettingsStore::load`
    /// reads the file lazily, at dispatch time — dropping the `TempDir`
    /// early would delete it first and silently fall back to
    /// `Settings::default()`, defeating the very thing the setter sets up.
    _settings_dir: Option<tempfile::TempDir>,
}

impl Panel {
    /// Left pane on [`LEFT`], right pane on [`RIGHT`], both listed, engine
    /// running over the same tree the panes are reading.
    fn open() -> Self {
        Self::open_tree(tree())
    }

    fn open_tree(vfs: Arc<FakeVfs>) -> Self {
        let provider = Arc::clone(&vfs) as Arc<dyn VfsProvider + Send + Sync>;
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::clone(&provider));

        let mut ws = Workspace::new(table, vp(LEFT), vp(RIGHT)).expect("workspace must open");
        let engine = quickthorn_ops::Engine::new(provider, ws.job_event_sink());
        ws.attach_engine(Arc::new(engine));

        let mut panel = Self {
            ws,
            registry: build_registry().expect("registry must build"),
            keymap: default_keymap().expect("shipped default keymap must load"),
            vfs,
            _settings_dir: None,
        };
        panel.wait_listed();
        panel
    }

    /// Attach a settings store whose `[safety] confirm_permanent_delete` is
    /// set explicitly to `confirm`, replacing the "no store attached"
    /// default every other `Panel` test in this file relies on (which reads
    /// as the setting's own default, `true`).
    fn set_confirm_permanent_delete(&mut self, confirm: bool) {
        let dir = tempfile::tempdir().expect("settings tempdir");
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            format!("version = 1\n[safety]\nconfirm_permanent_delete = {confirm}\n"),
        )
        .expect("write settings fixture");
        self.ws.set_settings_store(SettingsStore::at(path));
        self._settings_dir = Some(dir);
    }

    /// confirm-trash-delete task 1.4: attach a settings store whose
    /// `[safety] confirm_trash` is set explicitly to `confirm`, the trash
    /// analog of [`Self::set_confirm_permanent_delete`].
    fn set_confirm_trash(&mut self, confirm: bool) {
        let dir = tempfile::tempdir().expect("settings tempdir");
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            format!("version = 1\n[safety]\nconfirm_trash = {confirm}\n"),
        )
        .expect("write settings fixture");
        self.ws.set_settings_store(SettingsStore::at(path));
        self._settings_dir = Some(dir);
    }

    fn ask(&mut self, query: Query) -> QueryResult {
        handle_query(Some(&mut self.ws), &self.registry, &self.keymap, query)
            .expect("query must answer")
    }

    /// Dispatch a registered command by id, exactly as a keymap-driven
    /// frontend does.
    fn exec(&mut self, id: &str, args: Value) -> Result<(), ApiError> {
        handle_command(
            &mut self.ws,
            &self.registry,
            Command::Execute {
                binding_chord: None,
                id: id.to_owned(),
                args,
            },
        )
        .map(|_| ())
    }

    /// [`Self::exec`], keeping the value the capture commands answer with.
    ///
    /// `Command::Execute` is the one dispatch path with a value channel
    /// (`crate::dispatch`'s clipboard-capture branch): `file.clipboard_copy` /
    /// `file.clipboard_cut` / `file.copy_path` / `file.copy_names` answer with
    /// the bounded [`FileExport`] they resolved. Every other id answers
    /// `None`, which is what the read-only arms below assert against.
    fn capture(&mut self, id: &str) -> Result<Option<FileExport>, ApiError> {
        handle_command(
            &mut self.ws,
            &self.registry,
            Command::Execute {
                binding_chord: None,
                id: id.to_owned(),
                args: Value::Null,
            },
        )
        .map(|answer| match answer {
            Some(QueryResult::FileExport(files)) => Some(files),
            Some(other) => panic!("`{id}` answered with {other:?}, not a FileExport"),
            None => None,
        })
    }

    /// The addressed export a UI handoff makes — `Query::ExportFiles` over the
    /// pane's CURRENT rendered window, the same shape
    /// `Command::PrepareFileTool` captures from.
    fn addressed_export(&mut self, pane: PaneSide) -> Result<FileExport, ApiError> {
        let tab = self.tab(pane);
        let window = self.window(pane);
        match handle_query(
            Some(&mut self.ws),
            &self.registry,
            &self.keymap,
            Query::ExportFiles {
                source_id: window.source_id,
                pane,
                tab,
                generation: window.generation,
                fallback_index: None,
                require_native: false,
            },
        )? {
            QueryResult::FileExport(files) => Ok(files),
            other => panic!("expected QueryResult::FileExport, got {other:?}"),
        }
    }

    fn tab(&mut self, pane: PaneSide) -> TabId {
        match self.ask(Query::Workspace) {
            QueryResult::Workspace(snapshot) => match pane {
                PaneSide::Left => snapshot.left.active_tab,
                PaneSide::Right => snapshot.right.active_tab,
            },
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        }
    }

    fn window(&mut self, pane: PaneSide) -> WindowResult {
        let tab = self.tab(pane);
        match self.ask(Query::ListWindow {
            tab,
            offset: 0,
            len: u32::MAX,
        }) {
            QueryResult::Window(window) => window,
            other => panic!("expected QueryResult::Window, got {other:?}"),
        }
    }

    fn wait_listed(&mut self) {
        until("both panes to finish enumerating", || {
            self.window(PaneSide::Left).complete && self.window(PaneSide::Right).complete
        });
    }

    /// Put the active pane's cursor on the entry called `name`, by the index
    /// the *view* reports — derived from the fixture rather than assumed, so a
    /// change to sort order cannot silently move which entry a test acts on.
    fn focus(&mut self, pane: PaneSide, name: &str) {
        let index = self
            .window(pane)
            .rows
            .iter()
            .position(|row| row.name == name)
            .unwrap_or_else(|| panic!("`{name}` must be visible in the {pane:?} pane"));
        self.exec("cursor.to", json!({ "index": index }))
            .expect("cursor.to must succeed for a visible row");
    }

    fn select(&mut self, pattern: &str) {
        self.exec("select.pattern", json!({ "pattern": pattern }))
            .expect("select.pattern must succeed");
    }

    fn jobs(&mut self) -> Vec<JobInfo> {
        match self.ask(Query::Jobs) {
            QueryResult::Jobs(jobs) => jobs,
            other => panic!("expected QueryResult::Jobs, got {other:?}"),
        }
    }

    /// Wait for every job the queue holds to stop moving, then answer with
    /// them. An empty queue answers immediately with an empty list, which is
    /// exactly what the "nothing was submitted" assertions want.
    fn settle(&mut self) -> Vec<JobInfo> {
        until("every queued job to stop moving on its own", || {
            self.jobs().iter().all(settled)
        });
        self.jobs()
    }

    /// The one job this dispatch was supposed to queue, settled, with its verb
    /// and its outcome checked before any caller looks at the filesystem.
    fn one_completed_job(&mut self, verb: &str) -> JobInfo {
        let jobs = self.settle();
        assert_eq!(
            jobs.len(),
            1,
            "the dispatch must queue exactly one job, got {jobs:?}"
        );
        let job = jobs.into_iter().next().expect("exactly one job");
        assert_eq!(job.verb, verb, "the queued job must be a {verb}");
        assert_eq!(
            job.state,
            JobState::Completed,
            "the {verb} job must finish cleanly; {:?} means it never did the \
             work — a copy aimed at its own source directory parks on the \
             collision, and a delete that refuses a directory ends with errors",
            job.state
        );
        job
    }
}

/// Every registered `file.*` command the generic argument probe can drive,
/// taken from the registry rather than written down here.
///
/// [`Category::File`] is the registry's own answer to "does this go through the
/// operation queue" — the same field the palette groups by, the API snapshot
/// pins, and `quickthorn-desktop`'s bridge refuses on. Queue-*control* ids that share
/// that category (today: `queue.resume_recovered`) are excluded by the `file.`
/// prefix: they name an existing job rather than submitting a new file
/// operation, and the loops below assert semantics that do not apply to them.
/// Deriving the set from the registry means a new file command registered
/// tomorrow is dispatched by the loops below without anyone remembering to come
/// back here.
///
/// Four ids are excluded because the *probe* cannot drive them, not because
/// they are exempt from being implemented: `file.edit` launches an external
/// editor (and would need one to exist), `file.open_system` launches the OS
/// default handler (same shape — a detached external process the harness has
/// no opener or local path for), `file.activate` is the same OS-handoff plus
/// navigation (FakeVfs has no `to_os_path`; coverage is `file_activate*` and
/// quickthorn-cli product loops), and `file.multi_rename.apply` needs rule args
/// that the generic `NoArgs`/`NameArgs` probe cannot supply (with `preview` /
/// `undo` sharing its prefix). Anything else that is registered is driven.
///
/// The non-vacuity guard lives here rather than in the callers, because every
/// test that loops over this set is vacuous without it: a `Category::File` that
/// matched nothing would make each of them pass by iterating zero times. One
/// caller used to carry the assert and the other did not, which is exactly the
/// asymmetry a shared helper removes.
fn probeable_file_command_ids() -> Vec<String> {
    let ids: Vec<String> = build_registry()
        .expect("registry must build")
        .enumerate()
        .iter()
        .filter(|meta| {
            meta.category == Category::File
                && meta.id.as_str().starts_with("file.")
                && meta.id.as_str() != "file.edit"
                && meta.id.as_str() != "file.open_system"
                && meta.id.as_str() != "file.activate"
                && !meta.id.as_str().starts_with("file.multi_rename.")
        })
        .map(|meta| meta.id.as_str().to_owned())
        .collect();
    assert!(
        !ids.is_empty(),
        "the registry must offer file operations at all — an empty set here \
         would make every assertion that loops over it vacuous"
    );
    ids
}

/// The `file.*` commands that are **read-only**: they resolve something for the
/// caller and correctly queue no job.
///
/// This is not an exemption from being implemented — it is a reassignment to a
/// *different*, equally strict guard. Ids listed here are removed from
/// [`file_operation_ids`]'s submit-exactly-one-job loop and handed to
/// [`no_read_only_file_command_lacks_an_implementation`], which requires each
/// of them to own a real decision (refuse with a typed error when its
/// precondition does not hold) and to have a named observable product. A stub
/// `|_, _| Ok(())` moved onto this list still fails, so nothing is bought by
/// adding an id here except the obligation to say what it produces.
///
/// Keep it short. Every entry costs a hand-written arm in that test, which is
/// the intended friction.
const READ_ONLY_FILE_COMMANDS: &[&str] = &[
    // Resolves the cursor entry's full path for the shell to place on the OS
    // clipboard. Writing to the clipboard is a platform action, not core's, so
    // there is genuinely no job — see `workspace::commands`' module docs.
    "file.copy_path",
    // Same shape, plural: resolves the chosen set's exact basenames as a
    // bounded `FileExport`. `require_native` is false, so it resolves over any
    // provider — which is why it belongs here rather than in
    // [`NATIVE_EXPORT_FILE_COMMANDS`].
    "file.copy_names",
    // UI entry points for the Properties / Open With dialogs and the system
    // context menu. They open no dialog themselves (that is the shell's) and do the bounded
    // metadata/application work nowhere (that is `Command::PrepareFileTool`) —
    // what they own is the command-registry spec's "UI entry commands SHALL
    // validate applicable core context before presenting a handoff": they
    // resolve the very chosen set the handoff will export, and refuse when
    // there is none. That decision is what keeps them off the "stub wearing a
    // registered id" list.
    "file.properties",
    "file.open_with",
    "file.system_menu",
    // The same for the Copy dialog, which starts from `Query::PrepareTransfer`.
    "file.copy_same_folder",
];

/// The `file.*` commands that are read-only in exactly the same sense as
/// [`READ_ONLY_FILE_COMMANDS`] — resolve, queue nothing, refuse when nothing is
/// chosen — but whose precondition additionally includes **a provider that has
/// native OS paths**, because what they hand the shell is a native file offer
/// (`require_native`).
///
/// They are a separate list rather than a wider assertion because the
/// difference is a *fixture* difference, not a contract difference: the FakeVfs
/// `Panel` cannot meet their precondition at all (`project_os_path` answers
/// `Unsupported`), so proving them there would prove only that they refuse.
/// [`no_native_export_file_command_lacks_an_implementation`] runs the identical
/// four clauses over [`LocalTrashPanel`], whose `LocalProvider` root is a real
/// absolute directory — the same reason the OS-trash settle path has its own
/// fixture in this file.
const NATIVE_EXPORT_FILE_COMMANDS: &[&str] = &["file.clipboard_copy", "file.clipboard_cut"];

/// The `file.*` commands core genuinely **cannot** perform, in any fixture,
/// because the capability lives in the desktop shell.
///
/// Today that is `file.clipboard_paste` alone. Its precondition is "the OS
/// clipboard holds a file offer", which core has no way to observe: the
/// desktop reads the native offer and drives `Command::ImportFiles` with
/// explicit sources. It fits neither of the lists above — it queues no job, and
/// it can never succeed — so pretending otherwise would make one of those tests
/// lie. Being here is not an exemption either:
/// [`a_desktop_adapter_file_command_is_refused_in_core_and_queues_nothing`]
/// requires it to refuse with a typed error and queue nothing *whether or not*
/// something is chosen, which is the whole of its core-side contract. The day
/// core learns to read a native clipboard offer, this list empties and the id
/// moves to one of the two above.
const DESKTOP_ADAPTER_FILE_COMMANDS: &[&str] = &["file.clipboard_paste"];

/// Every id moved out of the submit-a-job loop, across all three lists.
const NON_SUBMITTING_FILE_COMMANDS: &[&[&str]] = &[
    READ_ONLY_FILE_COMMANDS,
    NATIVE_EXPORT_FILE_COMMANDS,
    DESKTOP_ADAPTER_FILE_COMMANDS,
];

/// The job-submitting part of the `file.*` partition: everything probeable that
/// is not on one of the three non-submitting lists. Together with
/// [`read_only_file_command_ids`], [`native_export_file_command_ids`] and
/// [`desktop_adapter_file_command_ids`] this covers
/// [`probeable_file_command_ids`] exactly, by construction — there is no fourth
/// bucket a command can fall into and be tested by nothing.
fn file_operation_ids() -> Vec<String> {
    let ids: Vec<String> = probeable_file_command_ids()
        .into_iter()
        .filter(|id| {
            !NON_SUBMITTING_FILE_COMMANDS
                .iter()
                .any(|list| list.contains(&id.as_str()))
        })
        .collect();
    assert!(
        !ids.is_empty(),
        "every file command cannot be read-only — an empty set here would make \
         the submit-and-complete loops vacuous"
    );
    ids
}

/// One of the three non-submitting lists, checked against the registry rather
/// than trusted: an id listed there that is not actually a probeable `file.*`
/// command is a stale exemption, and a stale exemption is how a real command
/// quietly stops being tested. Also refuses an id that appears on two lists,
/// which would let a command satisfy the weaker of two contracts and be counted
/// as covered by both.
fn exempt_file_command_ids(list: &[&str]) -> Vec<String> {
    let probeable = probeable_file_command_ids();
    for id in list {
        assert!(
            probeable.iter().any(|probeable_id| probeable_id == id),
            "`{id}` is exempted from the submit-a-job loop but is not a \
             registered `file.*` command — a stale exemption silently widens \
             into whatever gets registered under that name next"
        );
        let listed = NON_SUBMITTING_FILE_COMMANDS
            .iter()
            .filter(|other| other.contains(id))
            .count();
        assert_eq!(
            listed, 1,
            "`{id}` appears on more than one non-submitting list — the buckets \
             must partition, or an id can be counted as covered by the weaker of \
             two contracts"
        );
    }
    list.iter().map(|id| (*id).to_owned()).collect()
}

/// The read-only part of the partition (see [`READ_ONLY_FILE_COMMANDS`]).
fn read_only_file_command_ids() -> Vec<String> {
    exempt_file_command_ids(READ_ONLY_FILE_COMMANDS)
}

/// The native-offer part of the partition (see [`NATIVE_EXPORT_FILE_COMMANDS`]).
fn native_export_file_command_ids() -> Vec<String> {
    exempt_file_command_ids(NATIVE_EXPORT_FILE_COMMANDS)
}

/// The desktop-adapter part of the partition (see
/// [`DESKTOP_ADAPTER_FILE_COMMANDS`]).
fn desktop_adapter_file_command_ids() -> Vec<String> {
    exempt_file_command_ids(DESKTOP_ADAPTER_FILE_COMMANDS)
}

/// Dispatch `id` with whichever argument shape it registered.
///
/// The two shapes in the catalog today are `NoArgs` (which accepts `null` and
/// nothing else) and `NameArgs` (which requires `{"name": …}`), and they are
/// mutually exclusive on the wire — so probing `null` first and falling back to
/// a name is unambiguous, and neither probe can queue anything it should not:
/// the registry deserializes before the handler runs, so a rejected probe never
/// reaches `submit_job`.
///
/// A future file command taking some third shape makes this fail loudly with a
/// message asking for the shape, rather than silently skipping the command.
fn dispatch_with_registered_args(panel: &mut Panel, id: &str, name: &str) -> Result<(), ApiError> {
    match panel.exec(id, Value::Null) {
        Err(err) if err.kind == ApiErrorKind::InvalidArguments => {
            panel.exec(id, json!({ "name": name }))
        }
        outcome => outcome,
    }
}

/// The sharpest trap in task 7.1: the shipped `Shift+Delete` keymap chord
/// dispatches with `args: null`. If `DeletePermanentArgs` did not
/// deserialize from `null`, this would fail as `InvalidArguments` before the
/// handler ever ran — reproducing, for `file.delete_permanent`, the
/// pre-existing defect this change already found and filed against
/// `PgUp`/`PgDn` (bound with no args to a command whose `PageArgs` rejects
/// `null`). `Registry::validate_args` is the same check
/// `Command::RebindKey` runs before persisting a binding, so this also
/// proves the id stays rebindable to a bare chord — not just dispatchable
/// once.
#[test]
fn file_delete_permanent_validates_a_bare_null_chord_dispatch() {
    let registry = build_registry().expect("registry must build");
    registry
        .validate_args("file.delete_permanent", &Value::Null)
        .expect(
            "file.delete_permanent must accept args: null — the exact JSON a bare \
             Shift+Delete chord dispatches with — or the shipped binding breaks at \
             keypress and Registry::validate_args would refuse to let it be rebound",
        );
}

// ------------------------------------------------- what a keystroke does ---

/// `F5` with a selection: every selected entry, into the directory the OTHER
/// pane is standing in.
///
/// The destination assertion is the whole test. A handler that submitted the
/// same sources into the *active* pane's directory would also queue a copy job
/// and also report success — and would land nothing in `/right`.
#[test]
fn copy_sends_the_selection_to_the_other_panes_directory() {
    let mut panel = Panel::open();
    panel.select("*.txt");

    panel
        .exec("file.copy", Value::Null)
        .expect("file.copy must dispatch");
    panel.one_completed_job("copy");

    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat", "alpha.txt", "beta.txt"]),
        "both selected entries must land beside what the other pane already held"
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "a copy leaves its sources where they were"
    );
    assert_eq!(read(&panel.vfs, "/right/alpha.txt"), b"alpha");
    assert_eq!(read(&panel.vfs, "/right/beta.txt"), b"beta");
}

/// Regression: F5 on a 135k-file selection turned the window white — the
/// handler walked the whole source tree before returning, holding the
/// workspace every query waits on. The walk now runs on the engine's worker,
/// so the command returns while the source cannot even be listed yet.
#[test]
fn copy_returns_before_the_source_tree_is_walked() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, NESTED);
    let (rule, gate) = FaultRule::hang(OpKind::List);
    panel.vfs.schedule(rule.on_path(&vp("/left/nested")));
    // Frees a synchronous walk after a while, so the old behaviour fails the
    // assertion below instead of hanging the suite.
    let watchdog = gate.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        watchdog.release();
    });

    let started = Instant::now();
    panel
        .exec("file.copy", Value::Null)
        .expect("file.copy must dispatch");
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "file.copy waited for the source walk ({:?})",
        started.elapsed()
    );
    assert!(
        gate.wait_until_entered(Duration::from_secs(10)),
        "the walk must still happen, on the worker"
    );
    gate.release();
    panel.one_completed_job("copy");
    assert!(names(&panel.vfs, RIGHT).contains(NESTED));
}

/// With nothing selected, `F5` acts on the entry under the cursor — that one,
/// and not the whole view.
#[test]
fn copy_with_nothing_selected_takes_the_cursor_entry_alone() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "gamma.log");

    panel
        .exec("file.copy", Value::Null)
        .expect("file.copy must dispatch");
    panel.one_completed_job("copy");

    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat", "gamma.log"]),
        "exactly the cursor entry crossed over — not the two `.txt` files beside it"
    );
}

/// "The other pane" is the one the user is *not* standing in, not "the right
/// one": the same command from the right pane copies leftwards.
///
/// [`copy_sends_the_selection_to_the_other_panes_directory`] passes just as
/// happily against a handler that hardcoded the right pane as the destination.
/// This is the test that does not.
#[test]
fn copy_from_the_right_pane_lands_in_the_left_one() {
    let mut panel = Panel::open();
    panel
        .exec("panel.switch", Value::Null)
        .expect("panel.switch must dispatch");
    panel.focus(PaneSide::Right, "delta.dat");

    panel
        .exec("file.copy", Value::Null)
        .expect("file.copy must dispatch");
    panel.one_completed_job("copy");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED, "delta.dat"]),
        "with the right pane active, the destination is the LEFT pane's directory"
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "and the source pane is untouched"
    );
}

/// `F6`: the entry leaves the active pane and appears in the other one. Asserted
/// on both halves, because a move that only copied would pass a
/// destination-only check.
#[test]
fn move_takes_the_entry_out_of_the_active_pane() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "beta.txt");

    panel
        .exec("file.move", Value::Null)
        .expect("file.move must dispatch");
    panel.one_completed_job("move");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "gamma.log", NESTED]),
        "the moved entry must be gone from the pane it came from"
    );
    assert_eq!(names(&panel.vfs, RIGHT), set(&["delta.dat", "beta.txt"]));
    assert_eq!(read(&panel.vfs, "/right/beta.txt"), b"beta");
}

/// `Shift+F6` renames the entry under the CURSOR, in place, even when other
/// entries are selected.
///
/// The selection and the cursor are deliberately made to disagree. `file.copy`
/// and `file.move` prefer the selection; `file.rename` does not, because it
/// renames exactly one thing and a selection of three has no single answer. A
/// handler that reached for `chosen_paths()` here would rename `alpha.txt` (the
/// first selected entry) and queue a perfectly ordinary rename job doing it.
#[test]
fn rename_uses_the_cursor_entry_not_the_selection() {
    let mut panel = Panel::open();
    panel.select("*.txt");
    panel.focus(PaneSide::Left, "gamma.log");

    panel
        .exec("file.rename", json!({ "name": "gamma.renamed" }))
        .expect("file.rename must dispatch");
    panel.one_completed_job("rename");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.renamed", NESTED]),
        "the CURSOR entry was renamed; the two selected `.txt` files kept their names"
    );
    assert_eq!(
        read(&panel.vfs, "/left/gamma.renamed"),
        b"gamma",
        "and it is the same file under a new name, not a new empty one"
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "a rename in place never touches the other pane"
    );
}

/// `F7` creates the directory beside the active pane's listing — named by the
/// argument, placed by the pane.
#[test]
fn mkdir_creates_the_directory_in_the_active_pane() {
    let mut panel = Panel::open();

    panel
        .exec("file.mkdir", json!({ "name": "made" }))
        .expect("file.mkdir must dispatch");
    panel.one_completed_job("mkdir");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED, "made"])
    );
    assert!(
        panel
            .vfs
            .metadata(&vp("/left/made"))
            .expect("the new entry must exist")
            .is_dir(),
        "and it must be a directory, not an empty file of that name"
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "the directory belongs to the active pane, not the other one"
    );
}

/// `Shift+F4` creates an empty file beside the active pane's listing — named
/// by the argument, placed by the pane (mkdir-shaped; file not directory).
#[test]
fn create_creates_an_empty_file_in_the_active_pane() {
    let mut panel = Panel::open();

    panel
        .exec("file.create", json!({ "name": "fresh.txt" }))
        .expect("file.create must dispatch");
    panel.one_completed_job("create-file");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED, "fresh.txt"])
    );
    let meta = panel
        .vfs
        .metadata(&vp("/left/fresh.txt"))
        .expect("the new entry must exist");
    assert!(
        !meta.is_dir(),
        "create must publish a file, not a directory of that name"
    );
    assert_eq!(
        read(&panel.vfs, "/left/fresh.txt"),
        Vec::<u8>::new(),
        "create must publish zero bytes"
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "the file belongs to the active pane, not the other one"
    );
}

/// `file.pack` with a selection: every selected entry into one archive named
/// by the argument, written into the OTHER pane's directory.
///
/// Destination pane + archive members are the whole test. A handler that
/// packed into the active pane, or that copied instead of packing, would
/// still queue a job and report success.
#[test]
fn pack_packs_the_selection_into_the_other_panes_directory() {
    let mut panel = Panel::open();
    panel.select("*.txt");

    panel
        .exec("file.pack", json!({ "name": "bundle.zip" }))
        .expect("file.pack must dispatch");
    panel.one_completed_job("pack");

    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat", "bundle.zip"]),
        "the archive must land beside what the other pane already held"
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "a pack leaves its sources where they were"
    );

    let zip = ZipArchiveProvider::new(
        Arc::clone(&panel.vfs) as Arc<dyn VfsProvider + Send + Sync>,
        vp("/right/bundle.zip"),
    );
    let mut members: Vec<String> = zip
        .list(&vp("/"), ListOptions::default())
        .expect("list archive root")
        .map(|entry| entry.expect("entry").name.display())
        .collect();
    members.sort();
    assert_eq!(members, vec!["alpha.txt".to_owned(), "beta.txt".to_owned()]);
    assert_eq!(
        zip.read(&vp("/alpha.txt"))
            .expect("open alpha")
            .read_to_end()
            .expect("drain alpha"),
        b"alpha"
    );
    assert_eq!(
        zip.read(&vp("/beta.txt"))
            .expect("open beta")
            .read_to_end()
            .expect("drain beta"),
        b"beta"
    );
}

/// With nothing selected, `file.pack` acts on the entry under the cursor —
/// that one, and not the whole view.
#[test]
fn pack_with_nothing_selected_takes_the_cursor_entry_alone() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "gamma.log");

    panel
        .exec("file.pack", json!({ "name": "one.zip" }))
        .expect("file.pack must dispatch");
    panel.one_completed_job("pack");

    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat", "one.zip"]),
        "exactly one archive named by the argument must appear in the other pane"
    );

    let zip = ZipArchiveProvider::new(
        Arc::clone(&panel.vfs) as Arc<dyn VfsProvider + Send + Sync>,
        vp("/right/one.zip"),
    );
    let members: Vec<String> = zip
        .list(&vp("/"), ListOptions::default())
        .expect("list archive root")
        .map(|entry| entry.expect("entry").name.display())
        .collect();
    assert_eq!(
        members,
        vec!["gamma.log".to_owned()],
        "exactly the cursor entry was packed — not the two `.txt` files beside it"
    );
}

const ARCHIVE_MEMBERS: &[(&str, &[u8])] = &[
    ("nested/selected.txt", b"archive contents"),
    ("other.bin", b"other"),
];

fn archive_panel() -> Panel {
    use std::io::{Cursor, Write};

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in ARCHIVE_MEMBERS {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("start archive member");
        zip.write_all(bytes).expect("write archive member");
    }
    Panel::open_tree(Arc::new(
        FakeVfs::builder()
            .dir(LEFT)
            .dir(RIGHT)
            .dir("/explicit")
            .dir("/explicit/bundle")
            .file_with_content(
                "/left/bundle.zip",
                zip.finish().expect("finish zip").into_inner(),
            )
            .file_with_content("/left/cursor.txt", b"not an archive".to_vec())
            .file_with_content("/explicit/bundle/selected.txt", b"existing".to_vec())
            .build(),
    ))
}

fn exec_archive_chord(panel: &mut Panel, chord: &str, expected_id: &str) {
    let QueryResult::ChordResolution(quickthorn_api::ChordResolution::Command { id, args }) = panel
        .ask(Query::ResolveChord {
            sequence: vec![chord.into()],
        })
    else {
        panic!("{chord} must resolve to a command");
    };
    assert_eq!(id, expected_id);
    panel.exec(&id, args).expect("run archive shortcut");
}

fn file_operation_probe_panel(id: &str) -> Panel {
    let (mut panel, chosen) = if matches!(id, "file.unpack" | "file.archive_test") {
        (archive_panel(), "bundle.zip")
    } else {
        (Panel::open(), "alpha.txt")
    };
    panel.focus(PaneSide::Left, chosen);
    panel
}

#[test]
fn archive_unpacks_selected_archive_to_inactive_pane_with_paths() {
    let mut panel = archive_panel();
    panel.select("*.zip");
    panel.focus(PaneSide::Left, "cursor.txt");
    exec_archive_chord(&mut panel, "Alt+F9", "file.unpack");
    panel.one_completed_job("unpack");
    for (name, bytes) in ARCHIVE_MEMBERS {
        assert_eq!(read(&panel.vfs, &format!("{RIGHT}/{name}")), *bytes);
    }
    assert_eq!(names(&panel.vfs, LEFT), set(&["bundle.zip", "cursor.txt"]));
}

#[test]
fn archive_unpack_passes_destination_filter_flattening_subdir_and_conflict_policy() {
    let mut panel = archive_panel();
    panel.focus(PaneSide::Left, "bundle.zip");
    panel
        .exec(
            "file.unpack",
            json!({
                "dest": "/explicit",
                "each_to_separate_subdir": true,
                "preserve_paths": false,
                "filter": "*.txt",
                "conflict_policy": "Overwrite",
            }),
        )
        .expect("run unpack with options");
    panel.one_completed_job("unpack");
    assert_eq!(
        names(&panel.vfs, "/explicit/bundle"),
        set(&["selected.txt"])
    );
    assert_eq!(
        read(&panel.vfs, "/explicit/bundle/selected.txt"),
        ARCHIVE_MEMBERS[0].1
    );
    assert!(names(&panel.vfs, RIGHT).is_empty());
}

#[test]
fn archive_unpack_refuses_mixed_selection_before_writing() {
    let mut panel = archive_panel();
    panel.select("*");
    let error = panel
        .exec("file.unpack", Value::Null)
        .expect_err("refuse non-archive");
    assert_eq!(error.kind, ApiErrorKind::Vfs, "{error:?}");
    assert!(names(&panel.vfs, RIGHT).is_empty());
}

#[test]
fn archive_test_reports_verified_cursor_archive_without_extracting() {
    let mut panel = archive_panel();
    panel.focus(PaneSide::Left, "bundle.zip");
    exec_archive_chord(&mut panel, "Alt+Shift+F9", "file.archive_test");
    let job = panel.one_completed_job("test-archive");
    let QueryResult::TransferDetail(detail) = panel.ask(Query::TransferDetail { job: job.id })
    else {
        panic!("job detail must answer");
    };
    assert_eq!(
        serde_json::to_value(detail).expect("serialize job detail")["archive_test"],
        json!({ "checked": ARCHIVE_MEMBERS.len(), "ok": ARCHIVE_MEMBERS.len(), "failures": [], "overflow": 0 })
    );
    assert_eq!(names(&panel.vfs, LEFT), set(&["bundle.zip", "cursor.txt"]));
    assert!(names(&panel.vfs, RIGHT).is_empty());
}

/// Missing name is refused before anything reaches the queue — same typed
/// refusal as every other NameArgs command, and the empty-queue half is what
/// proves validation ran before submit.
#[test]
fn pack_without_a_name_is_rejected_and_queues_nothing() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "alpha.txt");

    for bad in [Value::Null, json!({}), json!({ "name": 42 })] {
        let err = match panel.exec("file.pack", bad.clone()) {
            Err(err) => err,
            Ok(()) => panic!("file.pack must refuse {bad}, not accept it"),
        };
        assert_eq!(
            err.kind,
            ApiErrorKind::InvalidArguments,
            "file.pack with {bad} must be a typed argument refusal, got {err:?}"
        );
    }
    assert!(
        panel.jobs().is_empty(),
        "a refused pack must not have queued work: {:?}",
        panel.jobs()
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "and nothing landed in the other pane either"
    );
}

/// Desktop create-file submits under `ConflictPolicy::Fail`: an occupied name
/// ends the job with errors and leaves the occupant untouched — never parks
/// on `AwaitingDecision` the way Ask would.
#[test]
fn create_refuses_an_occupied_name_under_fail_without_replacing() {
    let mut panel = Panel::open();
    let before = read(&panel.vfs, "/left/alpha.txt");

    panel
        .exec("file.create", json!({ "name": "alpha.txt" }))
        .expect("file.create must dispatch even when the name is taken");
    let jobs = panel.settle();
    assert_eq!(
        jobs.len(),
        1,
        "create must submit exactly one job, got {jobs:?}"
    );
    let job = &jobs[0];
    assert_eq!(job.verb, "create-file");
    assert_eq!(
        job.state,
        JobState::CompletedWithErrors,
        "Fail policy must refuse the collision without opening Ask \
         (AwaitingDecision); got {:?}",
        job.state
    );
    assert_eq!(
        read(&panel.vfs, "/left/alpha.txt"),
        before,
        "Fail refusal must leave the occupant byte-identical"
    );
}

/// `Shift+Delete` removes exactly what was chosen, and only that — including a
/// non-empty directory, whole.
///
/// The directory is what makes this test able to fail on the handler's
/// `recursive: true`. With `recursive: false` the engine refuses the
/// directory, the job ends `CompletedWithErrors`, and `nested` is still
/// standing — so a chosen set of plain files would leave that field, which
/// `docs/running-quickthorn.md` advertises as "recursive and unrecoverable", asserted
/// by nothing at all.
#[test]
fn delete_permanent_removes_exactly_the_chosen_entries() {
    let mut panel = Panel::open();
    panel.select("*.txt");
    panel.select(NESTED);
    assert!(
        panel.vfs.metadata(&vp(NESTED_CHILD)).is_ok(),
        "test assumption: the chosen directory is not empty, which is the only \
         thing a non-recursive delete refuses"
    );

    // Task 7.2: with no settings store attached, `[safety]
    // confirm_permanent_delete` reads as its own default (`true`), so an
    // unconfirmed call is now refused (covered by
    // `unconfirmed_permanent_delete_is_refused_by_default_and_leaves_the_target_on_disk`
    // below). This test's subject is untouched — "the recursive delete
    // removes exactly the chosen entries" — so it supplies explicit
    // confirmation to reach the SAME queued job path it always exercised,
    // rather than weakening the assertion or disabling the setting.
    panel
        .exec("file.delete_permanent", json!({ "confirmed": true }))
        .expect("file.delete_permanent must dispatch");
    panel.one_completed_job("delete");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["gamma.log"]),
        "the chosen entries are gone — the two `.txt` files AND the directory — \
         and the unchosen one is not"
    );
    assert!(
        panel.vfs.metadata(&vp(NESTED_CHILD)).is_err(),
        "the directory went with everything inside it; a delete that took the \
         directory but left its contents is not what `recursive` means"
    );
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["delta.dat"]),
        "and nothing was deleted from the other pane"
    );
}

/// os-trash spec, "Permanent delete requires explicit confirmation while
/// configured" — "Unconfirmed permanent delete is refused by default"
/// scenario.
///
/// Dispatched with `Value::Null` — exactly the JSON the shipped
/// `Shift+Delete` keymap chord sends (it carries no fixed args): this proves
/// the null path reaches the confirmation guard rather than failing earlier
/// as `InvalidArguments`, which is the trap `DeletePermanentArgs`'s
/// hand-written `Deserialize` exists to avoid.
#[test]
fn unconfirmed_permanent_delete_is_refused_by_default_and_leaves_the_target_on_disk() {
    let mut panel = Panel::open();
    // No settings store attached: `[safety] confirm_permanent_delete` reads
    // as its own default, `true` — the "which it is by default" the spec
    // names.
    panel.focus(PaneSide::Left, "beta.txt");
    let expected_target = format!("{LEFT}/beta.txt");

    let err = panel.exec("file.delete_permanent", Value::Null).expect_err(
        "an unconfirmed permanent delete must be refused while \
             confirm_permanent_delete is on",
    );
    assert_eq!(
        err.kind,
        ApiErrorKind::ConfirmationRequired,
        "the refusal must be the typed ConfirmationRequired kind, not a generic one"
    );
    assert_eq!(
        err.target.as_deref(),
        Some(expected_target.as_str()),
        "the refusal must name exactly what would have been deleted"
    );
    assert!(
        panel.jobs().is_empty(),
        "an unconfirmed refusal must queue nothing: {:?}",
        panel.jobs()
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "the target must still exist on disk after the refusal"
    );
}

/// The same scenario's other half: explicit confirmation proceeds through
/// the SAME queued job path unconfirmed used to take, even while the
/// setting is on. `delete_permanent_removes_exactly_the_chosen_entries`
/// above already exercises this path in detail (recursive directory
/// removal); this test's job is only to prove the confirmed/unconfirmed
/// FORK itself — same target, same setting, differing only in `confirmed`.
#[test]
fn confirmed_permanent_delete_proceeds_while_the_setting_is_on() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "beta.txt");

    panel
        .exec("file.delete_permanent", json!({ "confirmed": true }))
        .expect("an explicitly confirmed permanent delete must proceed");
    panel.one_completed_job("delete");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "gamma.log", NESTED]),
        "beta.txt must be gone"
    );
}

/// os-trash spec, "Disabling the setting restores unprompted deletion"
/// scenario.
#[test]
fn confirm_permanent_delete_setting_off_lets_unconfirmed_delete_proceed() {
    let mut panel = Panel::open();
    panel.set_confirm_permanent_delete(false);
    panel.focus(PaneSide::Left, "beta.txt");

    panel.exec("file.delete_permanent", Value::Null).expect(
        "with the setting off, an unconfirmed permanent delete must proceed \
             exactly as it did before this change",
    );
    panel.one_completed_job("delete");

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "gamma.log", NESTED]),
        "beta.txt must be gone"
    );
}

/// confirm-trash-delete os-trash delta, scenario (1): "unconfirmed trash
/// refused by default, target still exists" — `[safety] confirm_trash`
/// reads as its own default (`true`) with no settings store attached, the
/// same "no store means the default" reasoning
/// `unconfirmed_permanent_delete_is_refused_by_default_and_leaves_the_target_on_disk`
/// above relies on for `confirm_permanent_delete`.
///
/// FakeVfs cannot resolve OS paths, so every target here also falls into the
/// permanent subset — that half is `confirm_trash_setting_off_still_refuses_a_target_that_cannot_reach_the_os_trash`
/// below, which turns the setting off specifically to isolate it. This test
/// isolates the ORDINARY setting-gated refusal instead: `permanent_subset`
/// must be `None`, proving the plain-setting branch fired, not the
/// always-on permanent-subset one.
#[test]
fn unconfirmed_trash_is_refused_by_default_and_leaves_the_target_on_disk() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "beta.txt");
    let expected_target = format!("{LEFT}/beta.txt");

    let err = panel
        .exec("file.trash", Value::Null)
        .expect_err("an unconfirmed trash must be refused while confirm_trash is on");
    assert_eq!(
        err.kind,
        ApiErrorKind::ConfirmationRequired,
        "the refusal must be the typed ConfirmationRequired kind, not a generic one"
    );
    assert_eq!(
        err.target.as_deref(),
        Some(expected_target.as_str()),
        "the refusal must name exactly what would have been trashed"
    );
    assert!(
        panel.jobs().is_empty(),
        "an unconfirmed refusal must queue nothing: {:?}",
        panel.jobs()
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "the target must still exist on disk after the refusal"
    );
}

/// confirm-trash-delete os-trash delta, scenario (4): "setting off +
/// Unsupported target → refused, reason names it as permanently deleted" —
/// independent of `confirm_trash`, which this test turns OFF specifically to
/// prove the permanent-subset refusal does not answer to it.
#[test]
fn confirm_trash_setting_off_still_refuses_a_target_that_cannot_reach_the_os_trash() {
    let mut panel = Panel::open();
    panel.set_confirm_trash(false);
    panel.focus(PaneSide::Left, "beta.txt");
    let expected_target = format!("{LEFT}/beta.txt");

    let err = panel.exec("file.trash", Value::Null).expect_err(
        "a target whose provider cannot resolve an OS path must be refused \
         even while confirm_trash is off",
    );
    assert_eq!(err.kind, ApiErrorKind::ConfirmationRequired);
    assert_eq!(
        err.target.as_deref(),
        Some(expected_target.as_str()),
        "the refusal must still name what would have been trashed"
    );
    assert!(
        err.reason.contains(&expected_target)
            && err.reason.to_lowercase().contains("os trash")
            && err.reason.to_lowercase().contains("permanently deleted"),
        "reason must name the target and state it cannot go to the OS trash \
         and would be permanently deleted, got: {}",
        err.reason
    );
    assert!(
        panel.jobs().is_empty(),
        "the permanent-subset refusal must queue nothing: {:?}",
        panel.jobs()
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "the target must still exist on disk after the refusal"
    );
}

/// confirm-trash-delete os-trash delta, scenario (5): "confirmed fallback
/// trash still deletes via the provider (execution unchanged, ADR-0029)" —
/// explicit confirmation over a FakeVfs target (always in the permanent
/// subset) proceeds through the SAME VFS-delete fallback trash always used,
/// unchanged by this change.
#[test]
fn confirmed_trash_over_a_permanent_only_target_still_deletes_via_the_provider_fallback() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "beta.txt");

    panel
        .exec("file.trash", json!({ "confirmed": true }))
        .expect("an explicitly confirmed trash must proceed regardless of confirm_trash");
    let job = panel.one_completed_job("trash");
    assert_eq!(
        job.verb, "trash",
        "confirmation must not change which job verb is submitted"
    );

    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "gamma.log", NESTED]),
        "beta.txt must be gone (moved to trash / deleted via the FakeVfs fallback)"
    );
}

/// Workspace over a real temp tree with FakeTrash injected — the settle path
/// FakeVfs cannot exercise.
struct LocalTrashPanel {
    ws: Workspace,
    registry: Registry<Workspace>,
    keymap: Keymap,
    provider: Arc<LocalProvider>,
    trash: Arc<FakeTrash>,
    /// Kept so the LocalProvider root stays alive for the test.
    _dir: tempfile::TempDir,
    /// Backing directory for a settings store attached via
    /// [`Self::set_safety`], if any — held for the same lazy-load reason
    /// `Panel::_settings_dir` is.
    _settings_dir: Option<tempfile::TempDir>,
}

impl LocalTrashPanel {
    fn open() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let left_os = dir.path().join("left");
        let right_os = dir.path().join("right");
        std::fs::create_dir(&left_os).expect("left pane dir");
        std::fs::create_dir(&right_os).expect("right pane dir");
        std::fs::write(left_os.join("alpha.txt"), b"alpha").expect("seed alpha");
        std::fs::write(left_os.join("beta.txt"), b"beta").expect("seed beta");
        std::fs::write(left_os.join("gamma.log"), b"gamma").expect("seed gamma");
        std::fs::write(right_os.join("delta.dat"), b"delta").expect("seed delta");

        let provider = Arc::new(LocalProvider::new(dir.path().to_path_buf()));
        let provider_dyn = Arc::clone(&provider) as Arc<dyn VfsProvider + Send + Sync>;
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::clone(&provider_dyn));

        let mut ws = Workspace::new(table, vp("/left"), vp("/right")).expect("workspace must open");
        let trash = Arc::new(FakeTrash::new());
        let engine = quickthorn_ops::Engine::new(provider_dyn, ws.job_event_sink())
            .with_trash(Arc::clone(&trash) as Arc<_>);
        ws.attach_engine(Arc::new(engine));

        let mut panel = Self {
            ws,
            registry: build_registry().expect("registry must build"),
            keymap: default_keymap().expect("shipped default keymap must load"),
            provider,
            trash,
            _dir: dir,
            _settings_dir: None,
        };
        panel.wait_listed();
        panel
    }

    /// confirm-trash-delete task 1.4: attach a settings store with explicit
    /// `[safety]` values for both fields — used by the "governed separately"
    /// scenario, which needs `confirm_permanent_delete` and `confirm_trash`
    /// to disagree at the same time.
    fn set_safety(&mut self, confirm_permanent_delete: bool, confirm_trash: bool) {
        let dir = tempfile::tempdir().expect("settings tempdir");
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            format!(
                "version = 1\n[safety]\nconfirm_permanent_delete = {confirm_permanent_delete}\n\
                 confirm_trash = {confirm_trash}\n"
            ),
        )
        .expect("write settings fixture");
        self.ws.set_settings_store(SettingsStore::at(path));
        self._settings_dir = Some(dir);
    }

    fn ask(&mut self, query: Query) -> QueryResult {
        handle_query(Some(&mut self.ws), &self.registry, &self.keymap, query)
            .expect("query must answer")
    }

    fn exec(&mut self, id: &str, args: Value) -> Result<(), ApiError> {
        handle_command(
            &mut self.ws,
            &self.registry,
            Command::Execute {
                binding_chord: None,
                id: id.to_owned(),
                args,
            },
        )
        .map(|_| ())
    }

    fn tab(&mut self, pane: PaneSide) -> TabId {
        match self.ask(Query::Workspace) {
            QueryResult::Workspace(snapshot) => match pane {
                PaneSide::Left => snapshot.left.active_tab,
                PaneSide::Right => snapshot.right.active_tab,
            },
            other => panic!("expected QueryResult::Workspace, got {other:?}"),
        }
    }

    fn window(&mut self, pane: PaneSide) -> WindowResult {
        let tab = self.tab(pane);
        match self.ask(Query::ListWindow {
            tab,
            offset: 0,
            len: u32::MAX,
        }) {
            QueryResult::Window(window) => window,
            other => panic!("expected QueryResult::Window, got {other:?}"),
        }
    }

    fn wait_listed(&mut self) {
        until("both local panes to finish enumerating", || {
            self.window(PaneSide::Left).complete && self.window(PaneSide::Right).complete
        });
    }

    fn select(&mut self, pattern: &str) {
        self.exec("select.pattern", json!({ "pattern": pattern }))
            .expect("select.pattern must succeed");
    }

    /// [`Panel::focus`] over the local tree: cursor onto `name` by the index
    /// the view reports, derived from the fixture rather than assumed.
    fn focus(&mut self, pane: PaneSide, name: &str) {
        let index = self
            .window(pane)
            .rows
            .iter()
            .position(|row| row.name == name)
            .unwrap_or_else(|| panic!("`{name}` must be visible in the {pane:?} pane"));
        self.exec("cursor.to", json!({ "index": index }))
            .expect("cursor.to must succeed for a visible row");
    }

    /// [`Panel::capture`] over the local tree.
    fn capture(&mut self, id: &str) -> Result<Option<FileExport>, ApiError> {
        handle_command(
            &mut self.ws,
            &self.registry,
            Command::Execute {
                binding_chord: None,
                id: id.to_owned(),
                args: Value::Null,
            },
        )
        .map(|answer| match answer {
            Some(QueryResult::FileExport(files)) => Some(files),
            Some(other) => panic!("`{id}` answered with {other:?}, not a FileExport"),
            None => None,
        })
    }

    fn jobs(&mut self) -> Vec<JobInfo> {
        match self.ask(Query::Jobs) {
            QueryResult::Jobs(jobs) => jobs,
            other => panic!("expected QueryResult::Jobs, got {other:?}"),
        }
    }

    fn settle(&mut self) -> Vec<JobInfo> {
        until("every queued job to stop moving on its own", || {
            self.jobs().iter().all(settled)
        });
        self.jobs()
    }

    fn one_completed_job(&mut self, verb: &str) -> JobInfo {
        let jobs = self.settle();
        assert_eq!(
            jobs.len(),
            1,
            "the dispatch must queue exactly one job, got {jobs:?}"
        );
        let job = jobs.into_iter().next().expect("exactly one job");
        assert_eq!(job.verb, verb, "the queued job must be a {verb}");
        assert_eq!(
            job.state,
            JobState::Completed,
            "the {verb} job must finish cleanly; got {:?}",
            job.state
        );
        job
    }

    fn names_in(&self, dir: &str) -> BTreeSet<String> {
        self.provider
            .list(&vp(dir), ListOptions::default())
            .expect("list")
            .map(|entry| entry.expect("entry").name.display())
            .collect()
    }

    fn os_path(&self, vpath: &str) -> std::path::PathBuf {
        self.provider
            .to_os_path(&vp(vpath))
            .expect("LocalProvider resolves OS paths")
    }
}

/// `F8` / `file.trash` removes exactly what was chosen — selection parity with
/// permanent delete — settling cleanly through LocalProvider + FakeTrash.
///
/// FakeVfs cannot resolve OS paths, so the FakeVfs panel above proves trash
/// falls back to VFS delete. This fixture is the OS-trash settle path: the
/// same `Engine::with_trash` inject seam ops tests use, attached to a
/// workspace so `chosen_paths()` still drives the targets.
///
/// os-trash delta scenario (2): "confirmed trash proceeds through the SAME
/// queued job path" — no settings store attached (`confirm_trash` reads its
/// own default, `true`), so this dispatch supplies explicit confirmation
/// rather than weakening the assertion; the job-submission/settle detail
/// this test exists for is otherwise untouched.
#[test]
fn trash_removes_exactly_the_chosen_entries_via_fake_trash() {
    let mut panel = LocalTrashPanel::open();

    // Discriminating fixture from LocalTrashPanel::open: two `.txt` files and
    // one unchosen sibling on the left; other pane holds `delta.dat`. Expected
    // survivors and FakeTrash paths are derived from that layout.
    let chosen = ["/left/alpha.txt", "/left/beta.txt"];
    let chosen_os: Vec<std::path::PathBuf> = chosen.iter().map(|p| panel.os_path(p)).collect();
    let expected_moved = chosen_os.len() as u64;

    panel.select("*.txt");
    panel
        .exec("file.trash", json!({ "confirmed": true }))
        .expect("file.trash must dispatch");
    panel.one_completed_job("trash");

    assert_eq!(
        panel.names_in("/left"),
        set(&["gamma.log"]),
        "only the unchosen left entry must remain after trash"
    );
    for path in &chosen_os {
        assert!(
            !path.exists(),
            "chosen original must be gone: {}",
            path.display()
        );
    }
    assert!(
        panel.os_path("/left/gamma.log").exists(),
        "unchosen left entry must still be on disk"
    );
    assert_eq!(
        panel.names_in("/right"),
        set(&["delta.dat"]),
        "nothing may be trashed from the other pane"
    );

    let mut moved = panel.trash.moved_paths();
    moved.sort();
    let mut expected_sorted = chosen_os.clone();
    expected_sorted.sort();
    assert_eq!(
        moved, expected_sorted,
        "FakeTrash must record exactly the chosen OS paths — proves \
         Engine::with_trash ran for the selection, not a no-op"
    );
    assert_eq!(
        moved.len() as u64,
        expected_moved,
        "moved count must match the fixture's chosen set"
    );
}

/// os-trash delta scenario (3): "setting off + all-OS-path targets → submits
/// without refusal" — `confirm_trash` explicitly off, dispatched with
/// `Value::Null` (unconfirmed), over targets `LocalProvider` can resolve.
#[test]
fn confirm_trash_setting_off_lets_unconfirmed_trash_proceed_for_os_path_targets() {
    let mut panel = LocalTrashPanel::open();
    panel.set_safety(true, false);

    let expected_os = panel.os_path("/left/beta.txt");

    panel.select("beta.txt");
    panel.exec("file.trash", Value::Null).expect(
        "with confirm_trash off, an unconfirmed trash over OS-path targets \
         must proceed exactly as it did before this change",
    );
    panel.one_completed_job("trash");

    assert!(
        !expected_os.exists(),
        "the chosen original must be gone: {}",
        expected_os.display()
    );
    assert_eq!(
        panel.trash.moved_paths(),
        vec![expected_os],
        "FakeTrash must record the target — proves the job actually ran, \
         not a no-op"
    );
}

/// A file on a network share could not be deleted with F8: the job failed with
/// "cannot trash ...: /run/user/1000/gvfs/.Trash-1000: No such file or directory",
/// after a prompt that promised the trash. Such a place has an OS path but no
/// trash, so the prompt must say "permanently", whatever the setting, and the
/// confirmed command must delete.
#[test]
fn trash_on_a_place_without_a_trash_asks_for_and_does_a_permanent_delete() {
    let mut panel = LocalTrashPanel::open();
    panel.set_safety(true, false);
    let share = panel.os_path("/left");
    panel.trash.set_no_trash_in(&share);
    panel.select("*.txt");

    let err = panel
        .exec("file.trash", Value::Null)
        .expect_err("a permanent delete must always ask first");
    assert_eq!(err.kind, ApiErrorKind::ConfirmationRequired);
    assert!(
        err.reason.contains("/left/beta.txt") && err.reason.contains("permanently deleted"),
        "got: {}",
        err.reason
    );
    assert!(panel.jobs().is_empty());
    assert!(share.join("beta.txt").exists());

    panel
        .exec("file.trash", json!({ "confirmed": true }))
        .expect("confirmed");
    panel.one_completed_job("delete");
    assert_eq!(panel.names_in("/left"), set(&["gamma.log"]));
    assert!(panel.trash.moved_paths().is_empty());
}

/// Search results can hold files from both kinds of place. Only those without a
/// trash are named as permanent, and the others still go to the trash.
#[test]
fn trash_over_mixed_places_deletes_only_what_has_no_trash() {
    let mut panel = LocalTrashPanel::open();
    let share = panel.os_path("/right");
    panel.trash.set_no_trash_in(&share);
    let local = panel.os_path("/left/alpha.txt");
    panel
        .exec(
            "find.start",
            json!({ "name": "*lta.dat;alpha*", "root": "/" }),
        )
        .expect("find");
    until("find", || {
        panel.ws.find_session().expect("find").is_complete()
    });
    panel
        .exec("find.feed_to_listbox", Value::Null)
        .expect("feed");
    panel.select("*");

    let err = panel
        .exec("file.trash", Value::Null)
        .expect_err("must ask first");
    assert!(
        err.reason.contains("/right/delta.dat") && !err.reason.contains("alpha.txt"),
        "got: {}",
        err.reason
    );
    panel
        .exec("file.trash", json!({ "confirmed": true }))
        .expect("confirmed");
    let mut verbs: Vec<_> = panel.settle().into_iter().map(|job| job.verb).collect();
    verbs.sort();
    assert_eq!(verbs, ["delete", "trash"]);
    assert_eq!(panel.trash.moved_paths(), vec![local]);
    assert!(!share.join("delta.dat").exists());
}

/// os-trash spec MODIFIED scenario: "Trash confirmation is governed
/// separately" — `file.trash` with `confirm_permanent_delete` ON but
/// `confirm_trash` OFF, over OS-path targets, proceeds unprompted. Replaces
/// the pre-confirm-trash-delete `file_trash_is_unaffected_by_the_confirm_permanent_delete_setting`
/// assumption (that trash was unconditionally unaffected by ANY safety
/// setting) with the real rule: trash answers to `confirm_trash` alone, and
/// this is the discriminating case — the two settings disagree — that
/// distinguishes "unaffected by confirm_permanent_delete specifically" from
/// "unaffected by any setting at all".
#[test]
fn trash_confirmation_is_governed_separately_from_permanent_delete_setting() {
    let mut panel = LocalTrashPanel::open();
    panel.set_safety(true, false);

    let expected_os = panel.os_path("/left/beta.txt");

    panel.select("beta.txt");
    panel.exec("file.trash", Value::Null).expect(
        "file.trash must proceed unprompted when confirm_trash is off, \
         regardless of confirm_permanent_delete's value",
    );
    panel.one_completed_job("trash");

    assert!(
        !expected_os.exists(),
        "the chosen original must be gone: {}",
        expected_os.display()
    );
}

// --------------------------------------------------- the spec scenarios ---

/// command-registry spec, "File operation commands are present and dispatch to
/// the engine" and "No file operation command lacks an implementation":
///
/// > **WHEN** every registered command whose id names a file operation is
/// > dispatched against a workspace with an engine
/// > **THEN** each produces a job, and none returns an unimplemented or no-op
/// > result
///
/// The set comes from [`file_operation_ids`] — the registry's own
/// [`Category::File`] — so this covers whatever is registered, not whatever was
/// remembered. "No-op" is read strictly: a job that queued and then did nothing
/// would still be a no-op, so each one is settled and its state checked, and
/// the tests above pin what each one did to the filesystem.
///
/// **Scope note (task 4.1 fix round).** "Each produces a job" is the right
/// reading for every file command that *acts*, and the wrong one for a file
/// command that only *resolves* — `file.copy_path` hands the caller a path to
/// put on the clipboard and correctly queues nothing. Rather than let this
/// assertion soften into "a job, or maybe not", the read-only ones are named in
/// [`READ_ONLY_FILE_COMMANDS`] and carried by
/// [`no_read_only_file_command_lacks_an_implementation`] below, which is no
/// weaker: it requires each of them to refuse when its precondition fails and
/// to have a named observable product. The partition is exhaustive by
/// construction, so a genuinely unimplemented `file.*` command registered
/// tomorrow lands in THIS loop and fails it on the missing job, exactly as
/// before.
#[test]
fn no_file_operation_command_lacks_an_implementation() {
    let ids = file_operation_ids();
    // The seven the scenario names, checked against the DERIVED set: this is a
    // non-vacuity guard on the `Category::File` filter, not the list the loop
    // iterates.
    for expected in [
        "file.copy",
        "file.move",
        "file.rename",
        "file.mkdir",
        "file.pack",
        "file.create",
        "file.delete_permanent",
        "file.trash",
        "file.undo",
        "file.redo",
    ] {
        assert!(
            ids.iter().any(|id| id == expected),
            "`{expected}` must be registered as a file operation, got {ids:?}"
        );
    }

    for id in &ids {
        // A fresh tree per command: each one really modifies the filesystem,
        // and the next command must not inherit the last one's leftovers.
        let mut panel = file_operation_probe_panel(id);
        // Pack destinations need a packable extension; other NameArgs commands
        // accept any name. Keep the id in the stem so collisions stay unique.
        let name = if id.as_str() == "file.pack" {
            format!("made-by-{}.zip", id.replace('.', "-"))
        } else {
            format!("made-by-{}", id.replace('.', "-"))
        };

        // Task 7.1/7.2, extended by confirm-trash-delete task 1.4:
        // `file.delete_permanent`'s AND `file.trash`'s null-probes still
        // deserialize (see `DeletePermanentArgs`/`TrashArgs`) but are now
        // legitimately refused with `ConfirmationRequired` (not
        // `InvalidArguments`) while their respective settings are on their
        // defaults — `dispatch_with_registered_args` would read that as a
        // genuine dispatch failure, since only `InvalidArguments` triggers
        // its NameArgs fallback. Supplying explicit confirmation directly is
        // the deliberate, minimal accommodation for the two commands in this
        // set whose contract changed; every other id still goes through the
        // shared probe unchanged.
        let outcome = if id == "file.delete_permanent" || id == "file.trash" {
            panel.exec(id, json!({ "confirmed": true }))
        } else if id == "file.change_attributes" {
            panel.exec(id, json!({ "mtime": 1_700_000_000 }))
        } else if id == "file.split" {
            panel.exec(id, json!({ "part_size_bytes": 65_536 }))
        } else if id == "file.combine" {
            panel.exec(
                id,
                json!({
                    "parts": ["/left/alpha.txt", "/left/beta.txt"],
                    "destination": "/right/combined.txt"
                }),
            )
        } else {
            dispatch_with_registered_args(&mut panel, id, &name)
        };
        if id == "file.undo" || id == "file.redo" {
            let error = outcome.expect_err("the non-durable fixture cannot submit undo or redo");
            let expected = if id == "file.undo" {
                ApiErrorKind::UndoUnsupported
            } else {
                ApiErrorKind::RedoUnsupported
            };
            assert_eq!(error.kind, expected);
            assert!(
                panel.settle().is_empty(),
                "a refused undo or redo must not queue work"
            );
            continue;
        }
        if let Err(err) = outcome {
            panic!(
                "`{id}` is registered as a file operation but did not dispatch: \
                 {:?} — {}. A registered id that dispatches to nothing is worse \
                 than an absent one, because a palette offers it and a keymap \
                 binds it.",
                err.kind, err.reason
            );
        }

        let jobs = panel.settle();
        assert_eq!(
            jobs.len(),
            1,
            "`{id}` must submit exactly one job to the engine, got {jobs:?}"
        );
        let job = &jobs[0];
        assert!(
            !job.verb.is_empty(),
            "`{id}`'s job must name the operation it performs"
        );
        // FakeVfs has no OS path: trash falls back to permanent VFS delete
        // (same path as trash-in-archive). That still proves the handler
        // submitted a real trash job (not a no-op / CommandNotWired). Clean
        // OS-trash settle against LocalProvider + FakeTrash is
        // `trash_removes_exactly_the_chosen_entries_via_fake_trash` above.
        if id == "file.trash" {
            assert_eq!(job.verb, "trash", "`file.trash` must submit a trash job");
            assert_eq!(
                job.state,
                JobState::Completed,
                "`file.trash` over FakeVfs must complete via delete fallback, \
                 got {:?}",
                job.state
            );
            continue;
        }
        assert_eq!(
            job.state,
            JobState::Completed,
            "`{id}` queued a job that never completed ({:?}) — queuing work that \
             cannot run is the no-op this scenario forbids",
            job.state
        );
    }
}

/// The other half of "no file operation command lacks an implementation", for
/// the file commands that legitimately queue nothing (see
/// [`READ_ONLY_FILE_COMMANDS`]).
///
/// Being on that list buys an id nothing. It still has to prove all four:
///
/// 1. it dispatches successfully once its precondition holds;
/// 2. it queues **no** job — the read-only claim asserted, not assumed;
/// 3. it **refuses with a typed error** when its precondition does not hold,
///    and queues nothing then either. This is the clause with the teeth: a stub
///    `|_, _| Ok(())` satisfies 1 and 2 effortlessly and cannot satisfy this
///    one, because a stub owns no decision to get wrong;
/// 4. it has a **named observable product** — a per-id arm below, so adding an
///    id to the exemption list forces its author to write down what the command
///    actually resolved and to assert it against the fixture. An id with no arm
///    panics rather than passing quietly.
#[test]
fn no_read_only_file_command_lacks_an_implementation() {
    let ids = read_only_file_command_ids();
    assert!(
        !ids.is_empty(),
        "with no read-only file commands this test is vacuous — delete it \
         rather than leaving it as decoration"
    );

    for id in &ids {
        let mut panel = Panel::open();

        // (3) The refusal, checked FIRST — before anything has put a cursor on
        // the pane, so the precondition genuinely does not hold.
        let err = panel
            .exec(id, Value::Null)
            .expect_err("a read-only file command must still own a real decision");
        assert_eq!(
            err.kind,
            ApiErrorKind::NothingChosen,
            "`{id}` with nothing under the cursor must refuse with a typed \
             error — a handler that answers Ok here is a stub wearing a \
             registered id, got {err:?}"
        );
        assert!(
            panel.jobs().is_empty(),
            "`{id}` refused but queued something anyway: {:?}",
            panel.jobs()
        );

        // (1) and (2): with the precondition met it succeeds, and queues
        // nothing — which is what earns it a place on the read-only list.
        let focused = "alpha.txt";
        panel.focus(PaneSide::Left, focused);
        let answer = panel
            .capture(id)
            .unwrap_or_else(|err| panic!("`{id}` must dispatch with a cursor entry: {err:?}"));
        let jobs = panel.settle();
        assert!(
            jobs.is_empty(),
            "`{id}` is declared read-only but submitted {jobs:?} — move it back \
             to the job-submitting set rather than exempting it"
        );

        // Expected values built from the fixture constants, never written out.
        let expected_path = format!("{LEFT}/{focused}");

        // (4) The observable product. One arm per id, on purpose.
        match id.as_str() {
            "file.copy_path" => {
                // Two readers of ONE computation, asserted to agree: the
                // export the dispatch answers with, and `Query::CursorPath`,
                // which resolves through the same `Workspace::cursor_path`.
                let files = answer.expect("`file.copy_path` must answer with its export");
                let paths: Vec<&str> = files.entries.iter().map(|e| e.path.as_str()).collect();
                assert_eq!(
                    paths,
                    vec![expected_path.as_str()],
                    "`file.copy_path` must resolve exactly the entry under the \
                     cursor for the caller to place on the clipboard"
                );
                match panel.ask(Query::CursorPath) {
                    QueryResult::CursorPath(Some(path)) => assert_eq!(
                        path.as_str(),
                        expected_path,
                        "the command and the query must name the same entry"
                    ),
                    other => panic!(
                        "`file.copy_path` succeeded but the query resolved no \
                         path: {other:?} — a read-only command whose product is \
                         absent did nothing"
                    ),
                }
            }
            "file.copy_names" => {
                // Names, not paths: the product is the basename text the shell
                // puts on the clipboard, in the directory the export names.
                let files = answer.expect("`file.copy_names` must answer with its export");
                let names: Vec<&str> = files.entries.iter().map(|e| e.name.as_str()).collect();
                assert_eq!(
                    names,
                    vec![focused],
                    "`file.copy_names` must resolve exactly the chosen set's \
                     basenames"
                );
                assert_eq!(
                    files.directory.as_str(),
                    LEFT,
                    "and must name the directory those basenames are relative to"
                );
            }
            "file.properties" | "file.open_with" | "file.system_menu" | "file.copy_same_folder" => {
                // These answer with no value — the shell opens the dialog
                // and then addresses `Command::PrepareFileTool` itself. What
                // they produce is a DECISION about core context: the chosen set
                // the handoff will export exists. Asserted as that same
                // handoff, so an entry command that said Ok over a set the
                // export cannot resolve would be caught here.
                assert!(
                    answer.is_none(),
                    "`{id}` is a UI entry point: the dialog's data comes from \
                     `Command::PrepareFileTool`, not from the entry command"
                );
                let files = panel
                    .addressed_export(PaneSide::Left)
                    .unwrap_or_else(|err| {
                        panic!(
                            "`{id}` accepted a chosen set the handoff cannot \
                             export: {err:?}"
                        )
                    });
                let paths: Vec<&str> = files.entries.iter().map(|e| e.path.as_str()).collect();
                assert_eq!(
                    paths,
                    vec![expected_path.as_str()],
                    "`{id}` must have validated exactly the chosen set the \
                     dialog is about"
                );
            }
            other => panic!(
                "`{other}` was added to READ_ONLY_FILE_COMMANDS with no arm here. \
                 State what it produces and assert it against the fixture — the \
                 exemption is not free, that is the point of it."
            ),
        }
    }
}

/// The native-offer half of the read-only contract (see
/// [`NATIVE_EXPORT_FILE_COMMANDS`]): identical four clauses to
/// [`no_read_only_file_command_lacks_an_implementation`], run over
/// [`LocalTrashPanel`] because these ids resolve with `require_native` and the
/// FakeVfs `Panel` has no OS paths to offer.
///
/// The native path is the clause with the teeth here. A capture that resolved
/// the right entries but no `os_path` would put a file offer on the OS
/// clipboard that no other application can accept — success in core, nothing
/// pasteable in the file manager next door — so the expected value is read back
/// from the fixture's own `LocalProvider`, not written out.
///
/// Copy and Cut resolve the SAME export by design: the difference between them
/// is the transfer intent the shell attaches to the offer and replays through
/// `Command::ImportFiles`, not anything core computes. Both are looped so that
/// an id which quietly stopped resolving would still be caught.
#[test]
fn no_native_export_file_command_lacks_an_implementation() {
    let ids = native_export_file_command_ids();
    assert!(
        !ids.is_empty(),
        "with no native-export file commands this test is vacuous — delete it \
         rather than leaving it as decoration"
    );

    for id in &ids {
        let mut panel = LocalTrashPanel::open();

        // (3) The refusal, first: nothing has put a cursor on the pane yet.
        let err = panel
            .exec(id, Value::Null)
            .expect_err("a native-export command must still own a real decision");
        assert_eq!(
            err.kind,
            ApiErrorKind::NothingChosen,
            "`{id}` with nothing under the cursor must refuse with a typed \
             error — a handler that answers Ok here is a stub wearing a \
             registered id, got {err:?}"
        );
        assert!(
            panel.jobs().is_empty(),
            "`{id}` refused but queued something anyway: {:?}",
            panel.jobs()
        );

        // (1) and (2): with the precondition met it succeeds and queues
        // nothing — the native offer is the shell's write, never core's job.
        let focused = "alpha.txt";
        panel.focus(PaneSide::Left, focused);
        let files = panel
            .capture(id)
            .unwrap_or_else(|err| panic!("`{id}` must dispatch with a cursor entry: {err:?}"))
            .unwrap_or_else(|| panic!("`{id}` must answer with the export it resolved"));
        let jobs = panel.settle();
        assert!(
            jobs.is_empty(),
            "`{id}` is declared read-only but submitted {jobs:?} — move it back \
             to the job-submitting set rather than exempting it"
        );

        // (4) The observable product: the exact chosen entry, WITH the native
        // path the OS clipboard offer is made of.
        let expected_path = format!("/left/{focused}");
        let expected_os_path = panel.os_path(&expected_path);
        let expected_os_path = expected_os_path
            .to_str()
            .expect("the tempdir path must be UTF-8");
        // Copy Path showed `\\?\C:\…`: outside tools get the plain form.
        let expected_os_path = expected_os_path
            .strip_prefix(r"\\?\")
            .unwrap_or(expected_os_path);
        let resolved: Vec<(&str, Option<&str>)> = files
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.os_path.as_deref()))
            .collect();
        assert_eq!(
            resolved,
            vec![(expected_path.as_str(), Some(expected_os_path))],
            "`{id}` must offer exactly the cursor entry, with the native path \
             another application can accept"
        );
    }
}

/// The third bucket (see [`DESKTOP_ADAPTER_FILE_COMMANDS`]): a `file.*` command
/// whose capability lives in the desktop shell, refused by core in every
/// fixture.
///
/// This is not an exemption from being tested — it is the assertion that core
/// really has no implementation and says so, rather than answering `Ok` and
/// leaving the caller to believe files moved. Both halves matter: the refusal
/// is typed, and it does not depend on whether anything is chosen (a chosen set
/// is not this command's precondition — a native clipboard offer is, and core
/// cannot see one). The moment core learns to read that offer, this test starts
/// failing on the success case and the id moves to a real bucket.
#[test]
fn a_desktop_adapter_file_command_is_refused_in_core_and_queues_nothing() {
    let ids = desktop_adapter_file_command_ids();
    assert!(
        !ids.is_empty(),
        "with no desktop-adapter file commands this test is vacuous — delete \
         it rather than leaving it as decoration"
    );

    for id in &ids {
        let mut panel = Panel::open();

        // Nothing chosen, and then a fully live chosen set: the refusal must
        // not be a disguised `NothingChosen` that would disappear the moment a
        // cursor exists.
        for stage in ["with nothing chosen", "with the cursor on an entry"] {
            if stage.starts_with("with the cursor") {
                panel.focus(PaneSide::Left, "alpha.txt");
            }
            let err = match panel.exec(id, Value::Null) {
                Err(err) => err,
                Ok(()) => panic!(
                    "`{id}` {stage} answered Ok — core has no clipboard adapter, \
                     so success here is a stub the shell would trust"
                ),
            };
            assert_eq!(
                err.kind,
                ApiErrorKind::InvalidArguments,
                "`{id}` {stage} must be refused with a typed error naming the \
                 missing adapter, got {err:?}"
            );
            assert!(
                !err.reason.is_empty(),
                "`{id}` {stage} refused without saying why — a caller cannot \
                 act on an empty reason"
            );
            assert!(
                panel.settle().is_empty(),
                "`{id}` {stage} refused but queued something anyway"
            );
        }
    }
}

/// command-registry spec, "File operation commands validate their arguments
/// like any other":
///
/// > **WHEN** a file operation command is dispatched with arguments that do not
/// > fit its registered schema
/// > **THEN** it is refused with a typed error and no job is submitted
///
/// Both halves, and the second is the one with teeth: a handler that read the
/// pane and submitted before validating would return a typed error too, having
/// already queued the work.
///
/// The three malformed values fit *neither* registered shape — `NoArgs` accepts
/// only `null`, `NameArgs` requires a string `name` — so the same three are
/// wrong for every command in the derived set.
///
/// Deliberately loops over [`probeable_file_command_ids`] rather than
/// [`file_operation_ids`]: argument validation happens in the registry, before
/// any handler runs, so it applies identically to the read-only file commands —
/// splitting the submit-a-job guard must not narrow this one.
#[test]
fn bad_arguments_are_refused_with_a_typed_error_and_submit_nothing() {
    for id in probeable_file_command_ids() {
        let mut panel = Panel::open();
        // A cursor, so that a refusal can only be about the arguments: without
        // one, `file.copy` would be refused for having nothing to act on and
        // this test would pass without validating anything.
        panel.focus(PaneSide::Left, "alpha.txt");

        for bad in [json!({ "name": 42 }), json!("nonsense"), json!([1, 2, 3])] {
            let err = match panel.exec(&id, bad.clone()) {
                Err(err) => err,
                Ok(()) => panic!("`{id}` must refuse {bad}, not accept it"),
            };
            assert_eq!(
                err.kind,
                ApiErrorKind::InvalidArguments,
                "`{id}` with {bad} must be a typed argument refusal, got {err:?}"
            );
            assert!(
                panel.jobs().is_empty(),
                "`{id}` refused {bad} but queued something anyway: {:?}",
                panel.jobs()
            );
        }
    }
}

/// A dispatch with nothing selected and no cursor is refused — never read as
/// "everything in this directory".
///
/// `chosen_paths`' own argument: "copy" with an empty selection meaning "copy
/// the whole directory" is a mistake nobody recovers from, and for
/// `delete_permanent` there is no recovery even in principle. Asserted on the
/// typed error AND the empty queue, since a handler that submitted three
/// unwanted items and then failed would also return an error.
#[test]
fn a_dispatch_with_nothing_chosen_is_refused_and_queues_nothing() {
    let mut panel = Panel::open();

    // `file.mkdir` / `file.create` are deliberately absent: their target comes
    // from the argument, not from the pane's selection, so they have nothing
    // to refuse. That exclusion is checked at the bottom rather than assumed.
    for (id, args) in [
        ("file.copy", Value::Null),
        ("file.move", Value::Null),
        ("file.delete_permanent", Value::Null),
        ("file.trash", Value::Null),
        ("file.rename", json!({ "name": "whatever" })),
        ("file.pack", json!({ "name": "bundle.zip" })),
    ] {
        let err = panel
            .exec(id, args)
            .expect_err("a command with nothing chosen must be refused");
        assert_eq!(
            err.kind,
            ApiErrorKind::NothingChosen,
            "`{id}` with nothing chosen must say so, got {err:?}"
        );
    }
    assert!(
        panel.jobs().is_empty(),
        "not one of those refusals may have queued work: {:?}",
        panel.jobs()
    );
    assert_eq!(
        names(&panel.vfs, LEFT),
        set(&["alpha.txt", "beta.txt", "gamma.log", NESTED]),
        "and nothing moved on the filesystem either"
    );

    // The exclusion, made real: `file.mkdir` / `file.create` on the very same
    // workspace — same empty selection, same absent cursor — succeed.
    panel
        .exec("file.mkdir", json!({ "name": "made" }))
        .expect("file.mkdir takes its target from its argument, not the selection");
    panel.one_completed_job("mkdir");
    assert!(names(&panel.vfs, LEFT).contains("made"));

    panel
        .exec("file.create", json!({ "name": "fresh.txt" }))
        .expect("file.create takes its target from its argument, not the selection");
    let jobs = panel.settle();
    assert!(
        jobs.iter()
            .any(|j| j.verb == "create-file" && j.state == JobState::Completed),
        "file.create must complete a create-file job, got {jobs:?}"
    );
    assert!(names(&panel.vfs, LEFT).contains("fresh.txt"));
}

// ------------------------------ F60: ids from a superseded enumeration ---
//
// ADR-0011: `EntryId`s are stable within ONE enumeration, and holders
// reconcile by epoch. A watch `Rescan` rebuilds the listing table from
// scratch, so every id is reassigned — and because an `EntryId` is a bare
// slot index with no generation tag, an id held across a rescan does not
// fail when it is read, it silently names whatever entry now occupies that
// slot. These tests dispatch a file command in exactly that window: after a
// `Rescan` has landed, before any cursor or selection command has run.
//
// Every one of them asserts on the FILESYSTEM and on the queue, not only on
// the returned error: a variant that refused *and* submitted would satisfy
// an error-shape assertion while still deleting the wrong file.

/// The order the provider enumerates `dir` in.
///
/// `ListingTable::enumerate` pushes entries into a fresh table in stream
/// order and hands out ids sequentially, so index `n` here is `EntryId(n)`
/// in whatever enumeration produced it. That is what lets these tests name
/// which file a stale id ALIASES after a rescan without needing ids on the
/// wire (`Row` deliberately carries none).
fn enumeration_order(vfs: &FakeVfs, dir: &str) -> Vec<String> {
    vfs.list(&vp(dir), ListOptions::default())
        .expect("list")
        .map(|entry| entry.expect("entry").name.display())
        .collect()
}

/// The entry name a slot held before the rescan, and the one that slot names
/// after it — the two halves of "this fixture discriminates".
///
/// Fails the test when they are the same: a fixture where the aliased entry
/// happens to still be the same file would pass against the aliasing bug and
/// prove nothing.
fn discriminating_alias(before: &[String], after: &[String], chosen: &str) -> String {
    let slot = before
        .iter()
        .position(|name| name == chosen)
        .unwrap_or_else(|| panic!("`{chosen}` must be in the enumeration order"));
    let aliased = after
        .get(slot)
        .unwrap_or_else(|| panic!("slot {slot} must still be occupied after the rescan"))
        .clone();
    assert_ne!(
        aliased, chosen,
        "fixture must discriminate: the id `{chosen}` held must name a \
         DIFFERENT entry after the rescan, or this test passes against the bug"
    );
    aliased
}

impl Panel {
    /// Re-enumerate the left pane's directory the way a watcher does when it
    /// gives up on incremental tracking (overflow, watch loss, a provider
    /// error, or a `NotFound` race on a stat — `session.rs` escalates all of
    /// them to `Rescan`), and wait for it to land.
    ///
    /// Waits on WORK, not wall-clock (`AGENTS.md`): the listing session's
    /// enumeration epoch moves only after the rescan has rebuilt its table.
    /// Deliberately do not poll `ListWindow` here: that query now reconciles
    /// the epoch by contract, while these F60 tests need to exercise the
    /// safety window before any reconciling access.
    fn rescan_left(&mut self, marker: &str) {
        let before_epoch = self
            .ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation();
        self.vfs
            .watch_script(&vp(LEFT))
            .emit(quickthorn_vfs::WatchEvent {
                path: vp(LEFT),
                kind: quickthorn_vfs::WatchEventKind::Rescan,
            });
        until("the rescan to re-enumerate the left pane", || {
            self.ws
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .generation()
                != before_epoch
        });
        assert!(
            names(&self.vfs, LEFT).contains(marker),
            "the provider fixture must contain the rescan marker"
        );
    }

    /// `Query::CursorPath` — the read-only half of the same resolution
    /// `file.copy_path` performs.
    fn cursor_path_query(&mut self) -> Option<String> {
        match self.ask(Query::CursorPath) {
            QueryResult::CursorPath(path) => path.map(|p| p.as_str().to_owned()),
            other => panic!("expected QueryResult::CursorPath, got {other:?}"),
        }
    }
}

/// command-registry, "A permanent delete after a rescan acts on the chosen
/// entry" (UX audit 2026-11-17 reconcile). A rescan used to reassign every
/// id, so the cursor's id could name a different file; deletes were refused
/// to avoid deleting it (F60). The rescan now keeps ids by name, so the
/// delete removes exactly the file the cursor is on and leaves the entry an
/// old-style reassignment would have aliased.
///
/// `confirmed: true` so the only thing deciding the target is resolution.
#[test]
fn a_permanent_delete_after_a_rescan_deletes_the_entry_the_cursor_is_on() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "gamma.log");
    let before = enumeration_order(&panel.vfs, LEFT);

    // Sorting first, so an id reassignment would shift every later slot.
    panel
        .vfs
        .mkdir(&vp("/left/aaa"))
        .expect("mkdir must succeed");
    panel.rescan_left("aaa");
    let after = enumeration_order(&panel.vfs, LEFT);
    let aliased = discriminating_alias(&before, &after, "gamma.log");

    panel
        .exec("file.delete_permanent", json!({ "confirmed": true }))
        .expect("the cursor entry survived the rescan and is chosen");
    panel.one_completed_job("delete");
    let remaining = names(&panel.vfs, LEFT);
    assert!(
        !remaining.contains("gamma.log"),
        "the cursor's file is deleted"
    );
    assert!(
        remaining.contains(&aliased),
        "`{aliased}`, which an id reassignment would have aliased, must remain"
    );
}

/// selection-model delta, "The bounded window query reconciles like a
/// command": once the product's panel poll has rebound the saved basename,
/// a later file command acts on that live entry rather than either refusing
/// forever or following the stale numeric slot.
#[test]
fn a_list_window_after_a_rescan_rebinds_before_a_file_command_resolves() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "gamma.log");
    let before = enumeration_order(&panel.vfs, LEFT);

    panel
        .vfs
        .mkdir(&vp("/left/aaa"))
        .expect("mkdir must succeed");
    panel.rescan_left("aaa");
    let after = enumeration_order(&panel.vfs, LEFT);
    let aliased = discriminating_alias(&before, &after, "gamma.log");

    let window = panel.window(PaneSide::Left);
    let rebound = window
        .cursor_index
        .expect("ListWindow must rebind the cursor") as usize;
    assert_eq!(
        window.rows.get(rebound).map(|row| row.name.as_str()),
        Some("gamma.log"),
        "the panel poll must rebind by saved basename, not retain the aliased slot"
    );
    assert!(
        window.rows.iter().all(|row| !row.selected),
        "the old enumeration's selection must stay cleared"
    );

    panel
        .exec("file.delete_permanent", json!({ "confirmed": true }))
        .expect("the rebound cursor is a live chosen entry");
    panel.one_completed_job("delete");
    let remaining = names(&panel.vfs, LEFT);
    assert!(
        !remaining.contains("gamma.log"),
        "the rebound entry is deleted"
    );
    assert!(
        remaining.contains(&aliased),
        "the entry that occupied the stale numeric slot must remain"
    );
}

/// command-registry, "A copy after a rescan copies the selection": marks made
/// before a rescan still name the same files afterwards.
#[test]
fn a_copy_after_a_rescan_copies_the_selection_made_before_it() {
    let mut panel = Panel::open();
    panel.select("*.txt");
    let before = enumeration_order(&panel.vfs, LEFT);

    panel
        .vfs
        .mkdir(&vp("/left/aaa"))
        .expect("mkdir must succeed");
    panel.rescan_left("aaa");
    let after = enumeration_order(&panel.vfs, LEFT);
    for chosen in ["alpha.txt", "beta.txt"] {
        discriminating_alias(&before, &after, chosen);
    }

    panel
        .exec("file.copy", Value::Null)
        .expect("the selection survived the rescan");
    panel.one_completed_job("copy");
    assert_eq!(
        names(&panel.vfs, RIGHT),
        set(&["alpha.txt", "beta.txt", "delta.dat"]),
        "exactly the marked files are copied"
    );
}

/// command-registry, "The cursor path query and copy_path agree after a
/// rescan": both name the entry the cursor is on.
#[test]
fn the_cursor_path_query_names_the_cursor_entry_after_a_rescan_and_agrees_with_copy_path() {
    let mut panel = Panel::open();
    panel.focus(PaneSide::Left, "gamma.log");

    panel
        .vfs
        .mkdir(&vp("/left/aaa"))
        .expect("mkdir must succeed");
    panel.rescan_left("aaa");

    assert_eq!(
        panel.cursor_path_query(),
        Some(format!("{LEFT}/gamma.log")),
        "the query names the cursor's own entry after the rescan"
    );
    panel
        .exec("file.copy_path", Value::Null)
        .expect("the command resolves the same entry");
}

/// UX-12: `F7` with a relative folder path (`/` or `\` separators) creates
/// every missing folder down to the last one, in one mkdir job.
#[test]
fn mkdir_creates_a_nested_folder_path_in_one_job() {
    let mut panel = Panel::open();

    panel
        .exec(
            "file.mkdir",
            json!({ "name": "new_dir_test/sub_nested\\leaf/" }),
        )
        .expect("a nested folder path dispatches");
    panel.one_completed_job("mkdir");

    assert!(names(&panel.vfs, LEFT).contains("new_dir_test"));
    for created in [
        "/left/new_dir_test",
        "/left/new_dir_test/sub_nested",
        "/left/new_dir_test/sub_nested/leaf",
    ] {
        assert!(
            panel.vfs.metadata(&vp(created)).expect("created").is_dir(),
            "{created} must be a directory"
        );
    }
}

/// UX-12: paths `file.mkdir` cannot honestly create are refused before any
/// job is queued, with the InvalidPath kind and a reason the dialog shows.
#[test]
fn mkdir_refuses_absolute_dot_and_empty_folder_paths_without_a_job() {
    let mut panel = Panel::open();
    let before = names(&panel.vfs, LEFT);

    for (name, reason) in [
        ("/abs", "absolute"),
        ("\\abs", "absolute"),
        ("C:\\temp\\x", "absolute"),
        ("a/../b", "`..`"),
        ("./a", "`.`"),
        ("a//b", "empty"),
        ("   ", "enter a folder name"),
    ] {
        let err = panel
            .exec("file.mkdir", json!({ "name": name }))
            .expect_err("an unusable folder path must refuse");
        assert_eq!(err.kind, ApiErrorKind::InvalidPath, "{name:?}: {err:?}");
        assert!(
            err.reason.contains(reason) || err.action.as_deref().unwrap_or("").contains(reason),
            "{name:?} must explain itself ({reason}), got {err:?}"
        );
    }
    assert!(panel.settle().is_empty(), "a refused mkdir queues no job");
    assert_eq!(names(&panel.vfs, LEFT), before, "nothing was created");
}
