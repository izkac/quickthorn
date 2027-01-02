//! In-memory [`FakeVfs`] for deterministic VFS tests.
//!
//! `quickthorn-testkit` is a product in its own right (`ARCHITECTURE.md` §8.1):
//! every core test's notion of "what a filesystem does" comes from here, so
//! this provider is held to the same standard as a shipping one.
//!
//! # Where things live
//!
//! | Module | Owns |
//! | --- | --- |
//! | [`model`] | the filesystem model: nodes, staging, and the write-side semantics |
//! | [`handles`] | the streaming read/write handles over that model |
//! | [`fixture`] | declarative construction: the builder and the TOML loader |
//! | [`faults`] | the fault schedule — what fails, when, and how |
//! | [`watch`] | scripted watch feeds |
//!
//! This module is the provider surface only: it checks the fault schedule,
//! takes the lock, and delegates. Whole-call faults attach here; byte-level
//! ones attach in [`handles`], because a byte budget is spent by chunk writes
//! that outlive the `write` call.
//!
//! # Crash simulation
//!
//! [`FaultRule::abandon`] kills an in-flight write at a chosen byte or call,
//! and [`FakeVfs::inspect`] then reports what survived. That pairing is
//! **abandon-and-inspect** and nothing more: `ARCHITECTURE.md` §8.1's
//! checkpoint-level crash-and-restart needs a persisted operation queue to
//! have checkpoints in, and that arrives with Phase 3A-ii. See
//! [`StagedWrite`] for why the in-memory half of "no enumerable temporary"
//! is weaker than the real-filesystem one.
//!
//! Behaviour is identical on every platform, including for names a real
//! filesystem would fold, reject, or normalise: the fake stores exactly the
//! [`VfsName`] bytes it was given.

#[cfg(test)]
mod crash_tests;
mod elevation;
#[cfg(test)]
mod fault_tests;
pub use elevation::{ElevationScript, FakeElevationPort};
mod faults;
mod fixture;
mod handles;
mod model;
mod util;
mod watch;
#[cfg(test)]
mod write_tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use quickthorn_vfs::{
    Capabilities, DeleteMode, DirEntry, GuardedBackupRestoreOutcome, GuardedDeleteOutcome,
    GuardedRelocationOutcome, ListOptions, ListingStream, Metadata, MutationProof, ReadHandle,
    RenameOptions, Result as VfsResult, SetAttributesRequest, StagingTag, UndoBackupTag, VPath,
    VfsError, VfsProvider, WatchStream, WriteHandle, WriteOptions,
};

pub use faults::{Fault, FaultReport, FaultRule, HangGate, OpKind};
pub use fixture::{FakeVfsBuilder, FakeVfsError};
pub use model::NodeAttributes;
pub use watch::WatchScript;

use crate::clock::TestClock;
use faults::{CallOutcome, FaultSchedule};
use handles::StagedWriteSink;
use model::{Key, Node, Tree};
use util::lock_or_recover;

/// One write that has been opened and neither published nor abandoned.
///
/// This is the fake's counterpart to the temporary a real provider stages
/// into. The two are **not** equivalent, and the difference is the whole
/// reason this type exists rather than a `list` assertion: on a real
/// filesystem the leftover is a directory entry a caller could enumerate,
/// whereas here it is unreachable by any operation by construction (see
/// `fake_vfs/model.rs`). Proving "no enumerable temporary survives" is therefore
/// `LocalProvider`'s job, not this one's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedWrite {
    /// Where the handle would have published, had it completed.
    pub dest: VPath,
    /// How many bytes it has accepted so far.
    pub bytes: u64,
}

/// What one directory of the medium holds — published **and** staged.
///
/// Returned by [`FakeVfs::inspect`]. Both halves are present because either
/// alone is a half-truth: a clean listing says nothing about a staging slot
/// that leaked, and an empty staging area says nothing about a destination
/// that got published when it should not have been.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediumSnapshot {
    /// Published entries, exactly as [`VfsProvider::list`] yields them.
    pub published: Vec<DirEntry>,
    /// In-flight writes destined for this directory, in the order their
    /// handles were opened.
    pub staged: Vec<StagedWrite>,
}

impl MediumSnapshot {
    /// Published entry names, in listing order.
    pub fn names(&self) -> Vec<String> {
        self.published
            .iter()
            .map(|entry| entry.name.display())
            .collect()
    }
}

/// Deterministic in-memory [`VfsProvider`] for tests.
#[derive(Debug)]
pub struct FakeVfs {
    /// Logical provider identity for route-policy tests. Still an in-memory VFS.
    provider_kind: quickthorn_vfs::ProviderKind,
    native_root: Option<std::path::PathBuf>,
    /// The medium. Shared with every live write handle, which is why it is an
    /// `Arc<Mutex<_>>` rather than plain ownership: `VfsProvider::write` takes
    /// `&self`, and the handle it returns outlives the call.
    tree: Arc<Mutex<Tree>>,
    /// The scheduled faults. Shared with every live write handle, because a
    /// byte budget is spent by chunk writes that outlive the `write` call.
    faults: Arc<Mutex<FaultSchedule>>,
    /// The only clock this harness has: injected latency is charged to it,
    /// and nothing here ever consults wall time.
    clock: TestClock,
    /// Scripted watch feeds, keyed by watched path segments.
    scripts: Mutex<HashMap<Key, WatchScript>>,
    /// What [`VfsProvider::parallel_items`] reports. One unless a test opts
    /// in, so every deterministic test keeps its serial schedule.
    parallel_items: usize,
    staged_readback: bool,
    read_only: bool,
    set_mtime: bool,
    set_windows_attrs: bool,
    set_posix_mode: bool,
    create_symlink: bool,
    create_hardlink: bool,
    create_junction: bool,
    link_guards: bool,
    read_only_refuses_delete: bool,
    volumes: BTreeMap<Vec<quickthorn_vfs::VfsName>, u64>,
}

impl Default for FakeVfs {
    fn default() -> Self {
        Self::empty()
    }
}

impl FakeVfs {
    /// Model a connection that can publish links but cannot prove node identity.
    pub fn without_link_guards(mut self) -> Self {
        self.link_guards = false;
        self
    }

    /// Refuse to delete an entry carrying the read-only flag with
    /// [`VfsError::AccessDenied`], as Windows does, until `set_attributes`
    /// clears it. Off by default.
    pub fn refusing_read_only_deletes(mut self) -> Self {
        self.read_only_refuses_delete = true;
        self
    }

    pub fn with_link_kinds(mut self, symlink: bool, hardlink: bool, junction: bool) -> Self {
        self.create_symlink = symlink;
        self.create_hardlink = hardlink;
        self.create_junction = junction;
        self
    }
    pub fn with_volume(mut self, path: &VPath, volume: u64) -> Self {
        self.volumes.insert(path.segments().to_vec(), volume);
        self
    }
    fn volume(&self, path: &VPath) -> u64 {
        let parts = path.segments();
        (0..=parts.len())
            .rev()
            .find_map(|i| self.volumes.get(&parts[..i]).copied())
            .unwrap_or_default()
    }

    pub(crate) fn snapshot_paths(&self) -> Vec<VPath> {
        lock_or_recover(&self.tree)
            .paths()
            .map(|segments| VPath::from_segments(segments.clone()))
            .collect()
    }

    pub fn empty() -> Self {
        FakeVfsBuilder::new().build()
    }

    pub fn builder() -> FakeVfsBuilder {
        FakeVfsBuilder::new()
    }

    /// Mount this fixture at the namespace root for dispatch-level tests and benches.
    pub fn into_workspace(
        self,
        left: VPath,
        right: VPath,
    ) -> Result<quickthorn_core::Workspace, quickthorn_core::CoreError> {
        let mut mounts = quickthorn_vfs::MountTable::new();
        mounts.mount(VPath::root(), Arc::new(self));
        quickthorn_core::Workspace::new(mounts, left, right)
    }

    pub(crate) fn from_nodes(nodes: BTreeMap<Key, Node>) -> Self {
        let clock = TestClock::new(Duration::ZERO);
        Self {
            provider_kind: quickthorn_vfs::ProviderKind::Virtual,
            native_root: None,
            tree: Arc::new(Mutex::new(Tree::new(nodes))),
            faults: Arc::new(Mutex::new(FaultSchedule::new(clock.clone()))),
            clock,
            scripts: Mutex::new(HashMap::new()),
            parallel_items: 1,
            staged_readback: true,
            read_only: false,
            set_mtime: true,
            set_windows_attrs: true,
            set_posix_mode: true,
            create_symlink: true,
            create_hardlink: true,
            create_junction: true,
            volumes: BTreeMap::new(),
            link_guards: true,
            read_only_refuses_delete: false,
        }
    }

    pub(crate) fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    fn require_writable(&self, op: &'static str) -> VfsResult<()> {
        if self.read_only {
            return Err(VfsError::Unsupported { op });
        }
        Ok(())
    }

    /// Report `width` from [`VfsProvider::parallel_items`] — for tests that
    /// opt into parallel item execution. Every write-side obligation already
    /// holds under concurrent writes (the medium is behind one lock).
    pub fn with_parallel_items(mut self, width: usize) -> Self {
        self.parallel_items = width;
        self
    }

    /// Opt in or out of [`Capabilities::set_mtime`] (default `true`).
    pub fn with_set_mtime(mut self, enabled: bool) -> Self {
        self.set_mtime = enabled;
        self
    }

    /// Opt in or out of [`Capabilities::set_windows_attrs`] (default `true`).
    pub fn with_set_windows_attrs(mut self, enabled: bool) -> Self {
        self.set_windows_attrs = enabled;
        self
    }

    /// Opt in or out of [`Capabilities::set_posix_mode`] (default `true`).
    pub fn with_set_posix_mode(mut self, enabled: bool) -> Self {
        self.set_posix_mode = enabled;
        self
    }

    /// Out-of-band inspection of stored attribute metadata on `path`
    /// (does not consult the fault schedule).
    pub fn attributes_of(&self, path: &VPath) -> VfsResult<NodeAttributes> {
        lock_or_recover(&self.tree).node_attributes(path)
    }

    /// Exercise Local/Network/Archive route policy without touching an OS path.
    /// Defaults to Virtual; changing identity never adds native capabilities.
    pub fn with_kind(mut self, kind: quickthorn_vfs::ProviderKind) -> Self {
        self.provider_kind = kind;
        self
    }

    /// Give this in-memory fixture a Local provider identity and a lexical OS path.
    /// No files are read or written at this path.
    pub fn with_native_root(mut self, root: std::path::PathBuf) -> Self {
        self.provider_kind = quickthorn_vfs::ProviderKind::Local;
        self.native_root = Some(root);
        self
    }

    /// Load a tree from the TOML fixture schema documented in
    /// `fake_vfs/fixture.rs` (a private module, so the schema is described
    /// there rather than linkable from here) and in `docs/core-guide.md`.
    pub fn from_toml(toml_src: &str) -> Result<Self, FakeVfsError> {
        fixture::from_toml(toml_src)
    }

    /// Inject a fault so every `list` of `path` returns a typed error (no
    /// panic).
    ///
    /// Sugar for [`Self::schedule`]; see [`Fault`].
    pub fn inject(&mut self, path: &VPath, fault: Fault) {
        self.schedule(FaultRule::from(fault).on_path(path));
    }

    /// Enable or disable checked publication on this fake instance.
    pub fn with_staged_readback(mut self, enabled: bool) -> Self {
        self.staged_readback = enabled;
        self
    }

    /// Bytes returned to staged checks. Ordinary file reads are tracked
    /// separately by [`Self::call_count`] with [`OpKind::Read`].
    pub fn staged_readback_bytes(&self) -> u64 {
        lock_or_recover(&self.tree).staged_readback_bytes
    }

    /// Add a rule to the fault schedule. See [`FaultRule`] for the shape.
    pub fn schedule(&self, rule: FaultRule) {
        lock_or_recover(&self.faults).push(rule);
    }

    /// Remove scheduled faults without changing the fixture or its call counts.
    pub fn clear_faults(&self) {
        lock_or_recover(&self.faults).clear_rules();
    }

    /// Every scheduled fault, in the order it was scheduled, with what it saw
    /// and how often its effect was applied.
    pub fn fault_reports(&self) -> Vec<FaultReport> {
        lock_or_recover(&self.faults).reports()
    }

    /// Attempts of `op` since construction, including refused, failed and
    /// currently hung calls. Totals do not depend on scheduled fault rules.
    /// Write chunks and no-replace publications have their own operation kinds.
    pub fn call_count(&self, op: OpKind) -> u64 {
        lock_or_recover(&self.faults).call_count(op)
    }

    /// Scheduled faults whose effect was never applied.
    ///
    /// A schedule that silently never matched — misspelt path, wrong
    /// operation kind — looks exactly like a passing test, so a test that
    /// schedules a fault should assert this is empty.
    pub fn unfired_faults(&self) -> Vec<FaultReport> {
        self.fault_reports()
            .into_iter()
            .filter(|report| report.fired == 0)
            .collect()
    }

    /// The injected clock this fake charges [`FaultRule::delay`] to.
    ///
    /// Simulated time moves only when something steps this clock; nothing in
    /// the harness reads or waits on wall time.
    pub fn clock(&self) -> TestClock {
        self.clock.clone()
    }

    /// Consult the schedule before performing a whole-call operation.
    fn check(&self, op: OpKind, path: &VPath) -> VfsResult<()> {
        consult(&self.faults, &self.tree, op, path).map(drop)
    }

    /// How many writes have been accepted but neither published nor
    /// discarded.
    ///
    /// Medium inspection for abandonment tests: "nothing is enumerable" is
    /// necessary but not sufficient — a staging slot that leaks is invisible
    /// to `list` and still a leak. Zero after every handle is done is the
    /// stronger assertion, and it is the one that fails if publication ever
    /// starts happening somewhere other than `finish`.
    pub fn in_flight_writes(&self) -> usize {
        lock_or_recover(&self.tree).staged_write_count()
    }

    /// Everything `dir` holds: its published entries, and any write still in
    /// flight towards it.
    ///
    /// This is the inspection half of abandon-and-inspect — after a simulated
    /// crash a test asserts *what* survived, not merely how much. It is
    /// deliberately **out of band**: it does not consult the fault schedule,
    /// so a rule that fails `list` cannot also blind the assertion checking
    /// what that failure left behind.
    ///
    /// # Errors
    ///
    /// The same as [`VfsProvider::list`] for `dir`: [`VfsError::NotFound`] if
    /// it does not exist, [`VfsError::NotADirectory`] if it is not a
    /// directory.
    ///
    /// [`VfsError::NotFound`]: quickthorn_vfs::VfsError::NotFound
    /// [`VfsError::NotADirectory`]: quickthorn_vfs::VfsError::NotADirectory
    pub fn inspect(&self, dir: &VPath) -> VfsResult<MediumSnapshot> {
        let tree = lock_or_recover(&self.tree);
        let published = tree.children(dir)?;
        let parent = dir.segments();
        let staged = tree
            .staged_writes()
            .filter(|staged| {
                staged.dest.len() == parent.len() + 1 && staged.dest[..parent.len()] == *parent
            })
            .map(|staged| StagedWrite {
                dest: VPath::from_segments(staged.dest.clone()),
                bytes: staged.bytes.len() as u64,
            })
            .collect();
        Ok(MediumSnapshot { published, staged })
    }

    /// Get (creating if needed) the [`WatchScript`] for `path`.
    ///
    /// Call this before or after [`VfsProvider::watch`] on the same path —
    /// every `watch()` call for that path shares this script (see
    /// [`WatchScript`] for the exact sharing semantics).
    pub fn watch_script(&self, path: &VPath) -> WatchScript {
        self.script_for(path)
    }

    fn script_for(&self, path: &VPath) -> WatchScript {
        let mut scripts = lock_or_recover(&self.scripts);
        scripts
            .entry(path.segments().to_vec())
            .or_insert_with(WatchScript::new)
            .clone()
    }
}

/// Consult the schedule before a whole-call operation on `path`, then create
/// whatever [`FaultRule::occupy`] rules asked for before the call proceeds.
///
/// Shared by the provider and its write handles (which consult
/// [`OpKind::NoReplacePublish`]). The schedule lock is released before the
/// tree lock is taken, so a handle holding neither can call it.
pub(crate) fn consult(
    faults: &Mutex<FaultSchedule>,
    tree: &Mutex<Tree>,
    op: OpKind,
    path: &VPath,
) -> VfsResult<Vec<usize>> {
    let (outcome, hang, occupants) = {
        let mut schedule = lock_or_recover(faults);
        let (outcome, hang) = schedule.before_call(op, path);
        (outcome, hang, schedule.take_occupants())
    };
    // Outside the schedule lock, so a hung call blocks only itself.
    if let Some(gate) = hang {
        gate.await_release();
    }
    if !occupants.is_empty() {
        let mut tree = lock_or_recover(tree);
        for (occupant, content) in occupants {
            // A refused occupant (no parent, a directory in the way) is a
            // mistake in the test: going on would test something else (F4).
            if let Err(error) = tree.occupy(&occupant, content) {
                return Err(VfsError::Other {
                    message: format!("FaultRule::occupy could not create its file: {error}"),
                });
            }
        }
    }
    match outcome {
        CallOutcome::Proceed(corruptions) => Ok(corruptions),
        CallOutcome::Fail(err) => Err(err),
    }
}

struct SyncBinding<'a> {
    fixture: &'a FakeVfs,
    directory: VPath,
    identity: quickthorn_vfs::ObjectIdentity,
    root_identity: quickthorn_vfs::ObjectIdentity,
}

fn sync_identity(tree: &Tree, path: &VPath) -> VfsResult<quickthorn_vfs::ObjectIdentity> {
    tree.metadata_no_follow(path)?
        .object_identity
        .ok_or_else(|| changed_sync_path(path))
}

fn changed_sync_path(path: &VPath) -> VfsError {
    VfsError::InvalidInput {
        message: format!("{} changed after review", path.display()),
    }
}

impl SyncBinding<'_> {
    fn check_directory(&self, tree: &Tree) -> VfsResult<()> {
        if sync_identity(tree, &self.directory)? != self.identity {
            return Err(changed_sync_path(&self.directory));
        }
        Ok(())
    }
}

impl quickthorn_vfs::SyncDirectory for SyncBinding<'_> {
    fn provider(&self) -> &dyn VfsProvider {
        self.fixture
    }
    fn directory(&self) -> &VPath {
        &self.directory
    }
    fn identity(&self) -> VfsResult<quickthorn_vfs::ObjectIdentity> {
        Ok(self.identity)
    }
    fn root_identity(&self) -> quickthorn_vfs::ObjectIdentity {
        self.root_identity
    }

    fn check_leaf(&self, path: &VPath) -> VfsResult<()> {
        let tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        if tree.metadata_no_follow(path)?.is_symlink() {
            return Err(changed_sync_path(path));
        }
        Ok(())
    }

    fn stage_file(&self, path: &VPath, opts: WriteOptions) -> VfsResult<WriteHandle> {
        self.fixture.check(OpKind::Write, path)?;
        let mut tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        let stage = tree.begin_write(path, opts.staging_tag, opts.no_replace)?;
        let sink = StagedWriteSink::new(
            Arc::clone(&self.fixture.tree),
            Arc::clone(&self.fixture.faults),
            path.clone(),
            stage,
            self.fixture.staged_readback,
        )
        .with_sync_parent(self.directory.clone(), self.identity);
        Ok(WriteHandle::new(Box::new(sink)))
    }

    fn read_file(&self, path: &VPath) -> VfsResult<(ReadHandle, quickthorn_vfs::ObjectIdentity)> {
        self.fixture.check(OpKind::Read, path)?;
        let tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        if tree.metadata_no_follow(path)?.file_type != quickthorn_vfs::FileType::File {
            return Err(changed_sync_path(path));
        }
        Ok((tree.open_read(path)?, sync_identity(&tree, path)?))
    }

    fn stash_file(
        &self,
        path: &VPath,
        proof: &MutationProof,
        tag: &UndoBackupTag,
    ) -> VfsResult<()> {
        self.fixture.check(OpKind::StashUndoBackup, path)?;
        let mut tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        if tree.metadata_no_follow(path)?.file_type != quickthorn_vfs::FileType::File
            || !tree.mutation_proof_matches(path, proof)?
        {
            return Err(changed_sync_path(path));
        }
        tree.stash_undo_backup(path, tag)
    }

    fn remove_empty(
        &self,
        path: &VPath,
        identity: quickthorn_vfs::ObjectIdentity,
        _tag: &UndoBackupTag,
    ) -> VfsResult<()> {
        self.fixture.check(OpKind::Delete, path)?;
        let mut tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        if sync_identity(&tree, path)? != identity || !tree.metadata_no_follow(path)?.is_dir() {
            return Err(changed_sync_path(path));
        }
        tree.delete(path, DeleteMode::Single)
    }

    fn create_directory(
        &self,
        path: &VPath,
        _tag: &UndoBackupTag,
    ) -> VfsResult<quickthorn_vfs::ObjectIdentity> {
        self.fixture.check(OpKind::Mkdir, path)?;
        let mut tree = lock_or_recover(&self.fixture.tree);
        self.check_directory(&tree)?;
        tree.mkdir(path)?;
        sync_identity(&tree, path)
    }
}

impl VfsProvider for FakeVfs {
    fn different_link_volumes(&self, link: &VPath, target: &VPath) -> bool {
        self.volume(link) != self.volume(target)
    }

    fn create_link(
        &self,
        link: &VPath,
        kind: quickthorn_vfs::LinkKind,
        target: &quickthorn_vfs::LinkTarget,
    ) -> VfsResult<quickthorn_vfs::LinkCreated> {
        if !self.capabilities().supports_link(kind) {
            return Err(VfsError::Unsupported { op: "create_link" });
        }
        self.check(OpKind::CreateLink, link)?;
        if kind == quickthorn_vfs::LinkKind::Hardlink
            && self.volume(link) != self.volume(&target.path)
        {
            return Err(VfsError::CrossDevice {
                from: target.path.display(),
                to: link.display(),
            });
        }
        let mut created = lock_or_recover(&self.tree).create_link(link, kind, target)?;
        if !self.link_guards {
            created.guard = None;
        }
        Ok(created)
    }
    fn remove_link_guarded(
        &self,
        link: &VPath,
        guard: &quickthorn_vfs::LinkGuard,
    ) -> VfsResult<()> {
        self.check(OpKind::RemoveLink, link)?;
        lock_or_recover(&self.tree).remove_link_guarded(link, guard)
    }

    fn bind_sync_directory(
        &self,
        root: &VPath,
        directory: &VPath,
    ) -> VfsResult<Box<dyn quickthorn_vfs::SyncDirectory + '_>> {
        let tree = lock_or_recover(&self.tree);
        Ok(Box::new(SyncBinding {
            fixture: self,
            directory: directory.clone(),
            identity: sync_identity(&tree, directory)?,
            root_identity: sync_identity(&tree, root)?,
        }))
    }

    fn check_sync_boundary(&self, _root: &VPath, _path: &VPath) -> VfsResult<()> {
        // This provider has one in-memory tree and no native mount points.
        Ok(())
    }

    fn project_os_path(&self, path: &VPath) -> VfsResult<std::path::PathBuf> {
        self.to_os_path(path)
    }

    fn to_os_path(&self, path: &VPath) -> VfsResult<std::path::PathBuf> {
        let Some(mut native) = self.native_root.clone() else {
            return Err(quickthorn_vfs::VfsError::Unsupported { op: "to_os_path" });
        };
        for segment in path.segments() {
            let name = segment.as_os_str();
            let mut components = std::path::Path::new(name).components();
            if components.next() != Some(std::path::Component::Normal(name))
                || components.next().is_some()
                || name.as_encoded_bytes().contains(&0)
            {
                return Err(quickthorn_vfs::VfsError::InvalidInput {
                    message: "invalid native fixture path component".into(),
                });
            }
            native.push(name);
        }
        Ok(native)
    }

    fn kind(&self) -> quickthorn_vfs::ProviderKind {
        self.provider_kind
    }

    fn parallel_items(&self) -> usize {
        self.parallel_items
    }

    /// The writable fixture advertises
    /// `atomic_publish`, which the fake honours by staging content outside
    /// the node map entirely (see `fake_vfs/model.rs`).
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            list: true,
            metadata: true,
            metadata_no_follow: true,
            read: true,
            read_bounded_no_follow: true,
            write: !self.read_only,
            mkdir: !self.read_only,
            delete: !self.read_only,
            rename: !self.read_only,
            watch: true,
            atomic_publish: !self.read_only,
            staged_readback: !self.read_only && self.staged_readback,
            // FakeVfs stays on the generic streaming path so fault schedules
            // keep their meaning (f75 task 1.2).
            fast_copy: false,
            strong_mutation_proof: true,
            undo_backup: !self.read_only,
            set_mtime: !self.read_only && self.set_mtime,
            set_windows_attrs: !self.read_only && self.set_windows_attrs,
            set_posix_mode: !self.read_only && self.set_posix_mode,
            create_symlink: !self.read_only && self.create_symlink,
            create_hardlink: !self.read_only && self.create_hardlink,
            create_junction: !self.read_only && self.create_junction,
        }
    }

    fn list(&self, path: &VPath, _opts: ListOptions) -> VfsResult<ListingStream> {
        self.check(OpKind::List, path)?;
        let entries = lock_or_recover(&self.tree).children(path)?;
        Ok(ListingStream::from_entries(entries))
    }

    fn is_online_only(&self, path: &VPath) -> bool {
        lock_or_recover(&self.tree).is_online_only(path)
    }

    fn metadata(&self, path: &VPath) -> VfsResult<Metadata> {
        self.check(OpKind::Metadata, path)?;
        lock_or_recover(&self.tree).metadata(path)
    }

    fn metadata_no_follow(&self, path: &VPath) -> VfsResult<Metadata> {
        self.check(OpKind::MetadataNoFollow, path)?;
        lock_or_recover(&self.tree).metadata_no_follow(path)
    }

    fn read_bounded_no_follow(&self, path: &VPath, limit: usize) -> VfsResult<Vec<u8>> {
        self.check(OpKind::ReadBoundedNoFollow, path)?;
        lock_or_recover(&self.tree).read_bounded_no_follow(path, limit)
    }

    fn read(&self, path: &VPath) -> VfsResult<ReadHandle> {
        self.check(OpKind::Read, path)?;
        lock_or_recover(&self.tree).open_read(path)
    }

    fn write(&self, path: &VPath, opts: WriteOptions) -> VfsResult<WriteHandle> {
        self.require_writable("write")?;
        self.check(OpKind::Write, path)?;
        let stage =
            lock_or_recover(&self.tree).begin_write(path, opts.staging_tag, opts.no_replace)?;
        Ok(WriteHandle::new(Box::new(StagedWriteSink::new(
            Arc::clone(&self.tree),
            Arc::clone(&self.faults),
            path.clone(),
            stage,
            self.staged_readback,
        ))))
    }

    /// Releases every staging slot for `path` opened under `tag`.
    ///
    /// The fake stages in a side map rather than in the tree, so an orphaned
    /// slot is already unreachable by every other operation — which makes this
    /// the only way to observe one being cleaned up, and therefore the only
    /// way an engine's recovery path can be tested here rather than only
    /// against a real disk.
    ///
    /// Not routed through [`Self::check`]: recovery runs *after* whatever went
    /// wrong, and a scheduled fault that made it fail would leave the orphan
    /// it is trying to remove. Cleanup is not a step a test should be able to
    /// sabotage by accident.
    fn discard_incomplete(&self, path: &VPath, tag: &StagingTag) -> VfsResult<()> {
        lock_or_recover(&self.tree).discard_tagged(path, tag);
        Ok(())
    }

    fn capture_mutation_proof(&self, path: &VPath) -> VfsResult<MutationProof> {
        lock_or_recover(&self.tree).capture_mutation_proof(path)
    }

    fn capture_relocation_identity(&self, path: &VPath) -> VfsResult<String> {
        lock_or_recover(&self.tree).capture_relocation_identity(path)
    }

    fn relocate_if_identity_matches(
        &self,
        from: &VPath,
        to: &VPath,
        identity: &str,
        guard_tag: &UndoBackupTag,
    ) -> VfsResult<GuardedRelocationOutcome> {
        self.require_writable("relocate_if_identity_matches")?;
        let _ = guard_tag;
        let mut tree = lock_or_recover(&self.tree);
        tree.relocate_if_identity_matches(from, to, identity)
    }

    fn supports_guarded_relocation(&self, _from: &VPath, _to: &VPath) -> bool {
        !self.read_only
    }

    fn mutation_proof_matches(&self, path: &VPath, proof: &MutationProof) -> VfsResult<bool> {
        lock_or_recover(&self.tree).mutation_proof_matches(path, proof)
    }

    fn delete_if_proof_matches(
        &self,
        path: &VPath,
        mode: DeleteMode,
        proof: &MutationProof,
        tag: &UndoBackupTag,
    ) -> VfsResult<GuardedDeleteOutcome> {
        self.require_writable("delete_if_proof_matches")?;
        self.check(OpKind::Delete, path)?;
        lock_or_recover(&self.tree).delete_if_proof_matches(path, mode, proof, tag)
    }

    fn stash_undo_backup(&self, dest: &VPath, tag: &UndoBackupTag) -> VfsResult<()> {
        self.require_writable("stash_undo_backup")?;
        self.check(OpKind::StashUndoBackup, dest)?;
        lock_or_recover(&self.tree).stash_undo_backup(dest, tag)
    }

    fn restore_undo_backup(&self, dest: &VPath, tag: &UndoBackupTag) -> VfsResult<()> {
        self.require_writable("restore_undo_backup")?;
        lock_or_recover(&self.tree).restore_undo_backup(dest, tag)
    }

    fn discard_undo_backup(&self, dest: &VPath, tag: &UndoBackupTag) -> VfsResult<()> {
        self.check(OpKind::DiscardUndoBackup, dest)?;
        lock_or_recover(&self.tree).discard_undo_backup(dest, tag);
        Ok(())
    }

    fn undo_backup_exists(&self, dest: &VPath, tag: &UndoBackupTag) -> VfsResult<bool> {
        Ok(lock_or_recover(&self.tree).undo_backup_exists(dest, tag))
    }

    fn restore_backup_if_proof_matches(
        &self,
        dest: &VPath,
        backup: &UndoBackupTag,
        proof: &MutationProof,
        rollback_tag: &UndoBackupTag,
    ) -> VfsResult<GuardedBackupRestoreOutcome> {
        self.require_writable("restore_backup_if_proof_matches")?;
        let mut after_stash = || self.check(OpKind::RestoreBackupAfterStash, dest);
        let mut after_publish = || self.check(OpKind::RestoreBackupAfterPublish, dest);
        lock_or_recover(&self.tree).restore_backup_if_proof_matches(
            dest,
            backup,
            proof,
            rollback_tag,
            &mut after_stash,
            &mut after_publish,
        )
    }

    fn mkdir(&self, path: &VPath) -> VfsResult<()> {
        self.require_writable("mkdir")?;
        self.check(OpKind::Mkdir, path)?;
        lock_or_recover(&self.tree).mkdir(path)
    }

    fn delete(&self, path: &VPath, mode: DeleteMode) -> VfsResult<()> {
        self.require_writable("delete")?;
        self.check(OpKind::Delete, path)?;
        let mut tree = lock_or_recover(&self.tree);
        if self.read_only_refuses_delete && tree.is_read_only(path) {
            return Err(VfsError::AccessDenied {
                path: path.display(),
            });
        }
        tree.delete(path, mode)
    }

    fn rename(&self, from: &VPath, to: &VPath, opts: RenameOptions) -> VfsResult<()> {
        self.require_writable("rename")?;
        self.check(OpKind::Rename, from)?;
        lock_or_recover(&self.tree).rename(from, to, opts)
    }

    fn rename_with_undo_facts(
        &self,
        from: &VPath,
        to: &VPath,
        opts: RenameOptions,
    ) -> VfsResult<quickthorn_vfs::RenamePublication> {
        self.require_writable("rename")?;
        self.check(OpKind::Rename, from)?;
        let mut tree = lock_or_recover(&self.tree);
        let identity = tree.capture_relocation_identity(from)?;
        tree.rename(from, to, opts)?;
        let proof = tree.capture_mutation_proof(to)?;
        Ok(quickthorn_vfs::RenamePublication {
            identity: Some(identity),
            proof: Some(proof),
        })
    }

    fn watch(&self, path: &VPath) -> VfsResult<WatchStream> {
        Ok(self.script_for(path).subscribe())
    }

    fn set_attributes(&self, path: &VPath, req: &SetAttributesRequest) -> VfsResult<()> {
        req.validate_against(self.capabilities())?;
        self.check(OpKind::SetAttributes, path)?;
        lock_or_recover(&self.tree).set_attributes(path, req)
    }
}

#[cfg(test)]
mod read_side_tests {
    use super::*;
    use quickthorn_vfs::{DirEntry, VfsError, VfsName};

    #[test]
    fn builder_list_returns_children() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .dir("/docs")
            .file("/docs/readme.txt", 12)
            .file("/docs/notes.md", 40)
            .build();

        let path = VPath::parse("/docs").expect("path");
        let stream = vfs
            .list(&path, ListOptions::default())
            .expect("list must succeed");
        let mut names: Vec<String> = stream.map(|r| r.expect("entry").name.display()).collect();
        names.sort();
        assert_eq!(names, vec!["notes.md".to_owned(), "readme.txt".to_owned()]);
    }

    #[test]
    fn toml_fixture_list_returns_children() {
        let toml_src = r#"
[entry."/"]
kind = "dir"

[entry."/docs"]
kind = "dir"

[entry."/docs/readme.txt"]
kind = "file"
size = 12

[entry."/docs/notes.md"]
kind = "file"
size = 40
"#;
        let vfs = FakeVfs::from_toml(toml_src).expect("fixture");
        let path = VPath::parse("/docs").expect("path");
        let stream = vfs
            .list(&path, ListOptions::default())
            .expect("list must succeed");
        let mut names: Vec<String> = stream.map(|r| r.expect("entry").name.display()).collect();
        names.sort();
        assert_eq!(names, vec!["notes.md".to_owned(), "readme.txt".to_owned()]);
    }

    #[test]
    fn fixture_attributes_from_builder_preserve_explicit_and_unset_flags() {
        let flags = quickthorn_vfs::EntryAttributes {
            readonly: Some(true),
            system: Some(false),
            executable: Some(true),
        };
        let path = VPath::parse("/declared").expect("fixture path");
        let vfs = FakeVfs::builder()
            .file("/declared", 1)
            .file("/undeclared", 1)
            .entry_attributes(&path, flags)
            .expect("declared entry")
            .build();

        assert_fixture_attributes(
            &vfs,
            [("declared", flags), ("undeclared", Default::default())],
        );
    }

    #[test]
    fn fixture_attributes_from_toml_preserve_explicit_and_unset_flags() {
        let readonly = true;
        let system = false;
        let executable = true;
        let vfs = FakeVfs::from_toml(&format!(
            r#"
[entry."/readonly"]
kind = "file"
size = 1
readonly = {readonly}

[entry."/dir"]
kind = "dir"
system = {system}
executable = {executable}

[entry."/unset"]
kind = "file"
size = 1
"#
        ))
        .expect("fixture");
        assert_fixture_attributes(
            &vfs,
            [
                (
                    "readonly",
                    quickthorn_vfs::EntryAttributes {
                        readonly: Some(readonly),
                        ..Default::default()
                    },
                ),
                (
                    "dir",
                    quickthorn_vfs::EntryAttributes {
                        readonly: None,
                        system: Some(system),
                        executable: Some(executable),
                    },
                ),
                ("unset", Default::default()),
            ],
        );
    }

    #[test]
    fn readonly_fixture_flags_follow_set_attributes() {
        let vfs = FakeVfs::from_toml(
            r#"
[entry."/readonly"]
kind = "file"
size = 1
readonly = true

[entry."/unknown"]
kind = "file"
size = 1
"#,
        )
        .expect("fixture");
        assert_fixture_attributes(
            &vfs,
            [
                (
                    "readonly",
                    quickthorn_vfs::EntryAttributes {
                        readonly: Some(true),
                        ..Default::default()
                    },
                ),
                ("unknown", Default::default()),
            ],
        );

        for (name, read_only) in [("readonly", false), ("unknown", true)] {
            let path = VPath::parse(&format!("/{name}")).expect("fixture path");
            vfs.set_attributes(
                &path,
                &SetAttributesRequest {
                    read_only: Some(read_only),
                    ..Default::default()
                },
            )
            .expect("set read-only");
        }
        let expected = [("readonly", false), ("unknown", true)].map(|(name, read_only)| {
            (
                name,
                quickthorn_vfs::EntryAttributes {
                    readonly: Some(read_only),
                    ..Default::default()
                },
            )
        });
        assert_fixture_attributes(&vfs, expected);
    }

    /// Opt-in Windows semantics: an entry with the read-only flag refuses
    /// `delete` until the flag is cleared. Off by default.
    #[test]
    fn read_only_entries_refuse_delete_only_when_opted_in() {
        let read_only = |vfs: &FakeVfs, path: &VPath, flag| {
            vfs.set_attributes(
                path,
                &SetAttributesRequest {
                    read_only: Some(flag),
                    ..Default::default()
                },
            )
            .expect("set read-only");
        };
        let file = VPath::parse("/notes/plan.txt").expect("file");
        let folder = VPath::parse("/archive").expect("folder");
        let fixture = || {
            FakeVfs::builder()
                .dir("/notes")
                .file("/notes/plan.txt", 3)
                .dir("/archive")
                .build()
        };

        let default = fixture();
        read_only(&default, &file, true);
        default
            .delete(&file, DeleteMode::Single)
            .expect("default keeps deleting");

        let strict = fixture().refusing_read_only_deletes();
        for (path, mode) in [
            (&file, DeleteMode::Single),
            (&folder, DeleteMode::EmptyDirectory),
        ] {
            read_only(&strict, path, true);
            assert_eq!(
                strict.delete(path, mode),
                Err(VfsError::AccessDenied {
                    path: path.display()
                })
            );
            assert!(strict.metadata(path).is_ok(), "{} stays", path.display());
            read_only(&strict, path, false);
            strict.delete(path, mode).expect("deletes once cleared");
            assert!(strict.metadata(path).is_err(), "{} is gone", path.display());
        }
    }

    fn assert_fixture_attributes<const N: usize>(
        vfs: &FakeVfs,
        expected: [(&str, quickthorn_vfs::EntryAttributes); N],
    ) {
        let root = VPath::root();
        let listed = vfs
            .list(&root, ListOptions::default())
            .expect("listing")
            .map(|entry| {
                let entry = entry.expect("listed entry");
                (entry.name.display(), entry.metadata.attributes)
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(listed.len(), expected.len());
        for (name, flags) in expected {
            let path = VPath::parse(&format!("/{name}")).expect("fixture path");
            assert_eq!(listed[name], flags, "{name}");
            assert_eq!(
                vfs.metadata(&path).expect("metadata").attributes,
                flags,
                "{name}"
            );
            assert_eq!(
                vfs.metadata_no_follow(&path)
                    .expect("metadata without following")
                    .attributes,
                flags,
                "{name}"
            );
        }
    }

    #[test]
    fn metadata_reports_kind_and_size() {
        let vfs = FakeVfs::builder().dir("/").file("/a.txt", 7).build();

        let meta = vfs
            .metadata(&VPath::parse("/a.txt").expect("path"))
            .expect("metadata");
        assert!(!meta.is_dir());
        assert_eq!(meta.size, 7);
    }

    #[test]
    fn listing_a_file_is_not_a_directory_not_a_generic_error() {
        let vfs = FakeVfs::builder().dir("/").file("/a.txt", 7).build();
        let path = VPath::parse("/a.txt").expect("path");

        match vfs.list(&path, ListOptions::default()) {
            Err(VfsError::NotADirectory { path: reported }) => assert_eq!(reported, "/a.txt"),
            other => panic!("expected NotADirectory, got {other:?}"),
        }
    }

    #[test]
    fn hidden_fixture_entry_propagates_through_list() {
        let vfs = FakeVfs::builder()
            .dir("/")
            .hidden_file("/.secret", 3)
            .file("/visible.txt", 5)
            .build();

        let path = VPath::parse("/").expect("path");
        let stream = vfs
            .list(&path, ListOptions::default())
            .expect("list must succeed");
        let entries: Vec<DirEntry> = stream.map(|r| r.expect("entry")).collect();

        let hidden = entries
            .iter()
            .find(|e| e.name.display() == ".secret")
            .expect("hidden entry present");
        assert!(hidden.metadata.is_hidden);

        let visible = entries
            .iter()
            .find(|e| e.name.display() == "visible.txt")
            .expect("visible entry present");
        assert!(!visible.metadata.is_hidden);
    }

    #[test]
    fn hidden_toml_fixture_entry_propagates_through_list() {
        let toml_src = r#"
[entry."/"]
kind = "dir"

[entry."/.secret"]
kind = "file"
size = 3
hidden = true
"#;
        let vfs = FakeVfs::from_toml(toml_src).expect("fixture");
        let path = VPath::parse("/").expect("path");
        let stream = vfs
            .list(&path, ListOptions::default())
            .expect("list must succeed");
        let mut entries: Vec<DirEntry> = stream.map(|r| r.expect("entry")).collect();
        assert_eq!(entries.len(), 1);
        let entry = entries.remove(0);
        assert_eq!(entry.name.display(), ".secret");
        assert!(entry.metadata.is_hidden);
    }

    #[test]
    fn inject_list_error_returns_typed_error_not_panic() {
        let mut vfs = FakeVfs::builder().dir("/").dir("/locked").build();
        let path = VPath::parse("/locked").expect("path");
        vfs.inject(
            &path,
            Fault::Error(VfsError::Other {
                message: "injected denial".into(),
            }),
        );

        let err = vfs
            .list(&path, ListOptions::default())
            .expect_err("list must return typed error");
        match err {
            VfsError::Other { message } => assert_eq!(message, "injected denial"),
            other => panic!("expected Other, got {other:?}"),
        }
    }

    /// Shared assertion for the non-UTF-8 builder round-trip tests below:
    /// `expected` must appear in `/`'s listing with byte-exact `as_os_str()`.
    fn assert_name_round_trips_through_list(vfs: &FakeVfs, expected: &VfsName) {
        let path = VPath::parse("/").expect("root path");
        let stream = vfs
            .list(&path, ListOptions::default())
            .expect("list must succeed");
        let entries: Vec<DirEntry> = stream.map(|r| r.expect("entry")).collect();
        let found = entries
            .iter()
            .find(|e| &e.name == expected)
            .expect("non-utf8 entry present in listing");
        assert_eq!(found.name.as_os_str(), expected.as_os_str());
    }

    #[test]
    #[cfg(unix)]
    fn unix_non_utf8_builder_file_name_round_trips_through_list() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let invalid_bytes = [0x66, 0x6f, 0xff, 0x6f]; // "fo\xffo"
        let name = VfsName::from(OsStr::from_bytes(&invalid_bytes));

        let vfs = FakeVfs::builder()
            .dir("/")
            .file_named("/", name.clone(), 5)
            .build();

        assert_name_round_trips_through_list(&vfs, &name);
    }

    #[test]
    #[cfg(unix)]
    fn unix_non_utf8_builder_dir_name_round_trips_through_nested_list() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let invalid_bytes = [0x62, 0xff, 0x72]; // "b\xffr"
        let dir_name = VfsName::from(OsStr::from_bytes(&invalid_bytes));

        let vfs = FakeVfs::builder()
            .dir("/")
            .dir_named("/", dir_name.clone())
            .build();

        assert_name_round_trips_through_list(&vfs, &dir_name);

        // The non-UTF-8 directory itself must be listable (exercises lookup
        // by a VPath built from segments, not `VPath::parse`).
        let nested_path = VPath::from_segments(vec![dir_name]);
        let stream = vfs
            .list(&nested_path, ListOptions::default())
            .expect("list inside non-utf8 dir must succeed");
        assert_eq!(stream.count(), 0);
    }

    #[test]
    #[cfg(windows)]
    fn windows_non_utf8_builder_file_name_round_trips_through_list() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        // An unpaired surrogate is invalid UTF-16 (so lossy display mangles
        // it) but is perfectly valid as a Windows OsString component.
        let wide: Vec<u16> = vec![0x0066, 0x006f, 0xD800, 0x006f]; // "fo<surrogate>o"
        let os_string = OsString::from_wide(&wide);
        let name = VfsName::from(os_string);

        let vfs = FakeVfs::builder()
            .dir("/")
            .file_named("/", name.clone(), 5)
            .build();

        assert_name_round_trips_through_list(&vfs, &name);
    }

    #[test]
    #[cfg(windows)]
    fn windows_non_utf8_builder_dir_name_round_trips_through_nested_list() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;

        let wide: Vec<u16> = vec![0x0062, 0xD800, 0x0072]; // "b<surrogate>r"
        let os_string = OsString::from_wide(&wide);
        let dir_name = VfsName::from(os_string);

        let vfs = FakeVfs::builder()
            .dir("/")
            .dir_named("/", dir_name.clone())
            .build();

        assert_name_round_trips_through_list(&vfs, &dir_name);

        let nested_path = VPath::from_segments(vec![dir_name]);
        let stream = vfs
            .list(&nested_path, ListOptions::default())
            .expect("list inside non-utf8 dir must succeed");
        assert_eq!(stream.count(), 0);
    }
}

#[cfg(test)]
mod staged_readback_tests;
