//! The in-memory filesystem model behind [`FakeVfs`](super::FakeVfs).
//!
//! This module owns the *semantics*: what `mkdir`, `delete`, `rename`, `read`
//! and `write` mean, and which typed [`VfsError`] each failure produces. The
//! provider surface in [`super`] is a thin shell over it, the fixture loader
//! in [`super::fixture`] only builds trees, and the fault machinery in
//! [`super::faults`] only decides *when* an operation is allowed to reach
//! here. Every rule below is the contract documented on
//! [`quickthorn_vfs::VfsProvider`]; if the two ever disagree, the trait wins.
//!
//! # Staging is the whole atomic-publish mechanism
//!
//! In-flight writes live in [`Tree::staged`], a map keyed by an opaque
//! [`StageId`] that **no lookup path consults** — not [`Tree::metadata`], not
//! [`Tree::children`], not [`Tree::open_read`]. A staged write is therefore
//! not "hidden from `list`"; it is unreachable by any operation at all, which
//! is the only version of the promise that survives someone calling
//! `metadata` instead of `list`.
//!
//! That also means a leaked staging slot is invisible to every *operation*,
//! so [`Tree::staged_writes`] exposes it out of band for
//! [`FakeVfs::inspect`](super::FakeVfs::inspect). On a real filesystem the
//! same leftover would be a directory entry a listing could show; here it
//! cannot be, which is a property of this model and not a proof about disks.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use quickthorn_vfs::{
    DeleteMode, DirEntry, EntryAttributes, FileType, GuardedBackupRestoreOutcome,
    GuardedDeleteOutcome, GuardedRelocationOutcome, Metadata, MutationProof, ReadHandle,
    RenameOptions, Result as VfsResult, SetAttributesRequest, StagingTag, TargetKind,
    UndoBackupTag, VPath, VfsError, VfsName,
};

use super::handles::FakeReadSource;

/// Key identifying a node: its path segments. The root is the empty vector.
///
/// Segment-wise rather than string-wise on purpose: `/a` is a prefix of
/// `/a/b` but not of `/ab`, and only a segment comparison gets that right for
/// every name — including the non-UTF-8 ones this harness must round-trip.
pub(crate) type Key = Vec<VfsName>;

/// Opaque handle to one in-flight (staged, unpublished) write.
///
/// Allocated from a monotonic counter, which is what makes iterating
/// [`Tree::staged`] yield handles in the order they were opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct StageId(u64);

/// One in-flight write: where it would land, and what it has accepted.
///
/// The destination is recorded at [`Tree::begin_write`] so that a leaked slot
/// can *name itself* during inspection. A bare byte count answers "how much
/// leaked" but not "leaked where", and the second question is the one a
/// crash-safety assertion is actually asking.
#[derive(Debug)]
pub(crate) struct Staged {
    pub(crate) dest: Key,
    pub(crate) bytes: Vec<u8>,
    /// The [`StagingTag`] this write was opened under, if any.
    ///
    /// The fake has no filenames to fold a tag into, so it simply remembers
    /// it — but it must remember it, or `discard_incomplete` could not be
    /// modelled here and the engine's recovery path would be testable only
    /// against a real disk. `quickthorn-testkit` exists so that core logic is not.
    pub(crate) tag: Option<StagingTag>,
    /// [`WriteOptions::no_replace`](quickthorn_vfs::WriteOptions::no_replace):
    /// publication refuses an occupied destination instead of replacing it.
    pub(crate) no_replace: bool,
}

/// The bytes of a file node.
#[derive(Debug, Clone)]
pub(crate) enum FileBody {
    /// A fixture that declared a *size* but no content (`file("/a.txt", 12)`).
    ///
    /// Reads yield that many zero bytes, generated on the fly: a fixture may
    /// declare a gigabyte without the harness allocating one, and the answer
    /// is still deterministic and identical on every platform. Writing to
    /// such a node replaces it with [`Self::Bytes`].
    Declared(u64),
    /// Explicit content — from `file_with_content` or from a completed write.
    Bytes(Vec<u8>),
}

impl FileBody {
    fn size(&self) -> u64 {
        match self {
            Self::Declared(size) => *size,
            Self::Bytes(bytes) => bytes.len() as u64,
        }
    }
}

/// What a node is.
#[derive(Debug, Clone)]
pub(crate) enum NodeKind {
    Dir,
    File(std::sync::Arc<FileBody>),
    /// Metadata-only link: the target hint never names or resolves a path.
    Symlink(Option<TargetKind>),
}

/// Out-of-band snapshot of stored attribute metadata on a [`FakeVfs`](super::FakeVfs) node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeAttributes {
    pub mtime: Option<i64>,
    pub atime: Option<i64>,
    pub read_only: bool,
    pub hidden: bool,
    pub archive: bool,
    pub posix_mode: Option<u32>,
}

/// One node in the fake tree.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) is_hidden: bool,
    pub(crate) entry_attributes: EntryAttributes,
    pub(crate) online_only: bool,
    pub(crate) mtime: Option<i64>,
    pub(crate) atime: Option<i64>,
    pub(crate) archive: bool,
    pub(crate) posix_mode: Option<u32>,
    revision: u64,
    identity: u64,
    link_guard: Option<quickthorn_vfs::LinkGuard>,
}

impl Node {
    pub(crate) fn dir(is_hidden: bool) -> Self {
        Self {
            kind: NodeKind::Dir,
            is_hidden,
            entry_attributes: EntryAttributes::default(),
            online_only: false,
            mtime: None,
            atime: None,
            archive: false,
            posix_mode: None,
            revision: 0,
            identity: 0,
            link_guard: None,
        }
    }

    pub(crate) fn file(body: FileBody, is_hidden: bool) -> Self {
        Self {
            kind: NodeKind::File(std::sync::Arc::new(body)),
            is_hidden,
            entry_attributes: EntryAttributes::default(),
            online_only: false,
            mtime: None,
            atime: None,
            archive: false,
            posix_mode: None,
            revision: 0,
            identity: 0,
            link_guard: None,
        }
    }

    pub(crate) fn symlink(target: Option<TargetKind>, is_hidden: bool) -> Self {
        Self {
            kind: NodeKind::Symlink(target),
            is_hidden,
            entry_attributes: EntryAttributes::default(),
            online_only: false,
            mtime: None,
            atime: None,
            archive: false,
            posix_mode: None,
            revision: 0,
            identity: 0,
            link_guard: None,
        }
    }

    pub(crate) fn attributes(&self) -> NodeAttributes {
        NodeAttributes {
            mtime: self.mtime,
            atime: self.atime,
            read_only: self.entry_attributes.readonly.unwrap_or(false),
            hidden: self.is_hidden,
            archive: self.archive,
            posix_mode: self.posix_mode,
        }
    }

    pub(crate) fn is_dir(&self) -> bool {
        matches!(self.kind, NodeKind::Dir)
    }

    fn size(&self) -> u64 {
        match &self.kind {
            NodeKind::Dir | NodeKind::Symlink(_) => 0,
            NodeKind::File(body) => body.size(),
        }
    }

    pub(crate) fn metadata(&self) -> Metadata {
        let file_type = match self.kind {
            NodeKind::Dir => FileType::Dir,
            NodeKind::File(_) => FileType::File,
            NodeKind::Symlink(target) => FileType::Symlink { target },
        };
        self.metadata_with_type(file_type)
    }

    fn metadata_no_follow(&self) -> Metadata {
        let file_type = match self.kind {
            NodeKind::Dir => FileType::Dir,
            NodeKind::File(_) => FileType::File,
            NodeKind::Symlink(_) => FileType::Symlink { target: None },
        };
        self.metadata_with_type(file_type)
    }

    fn metadata_with_type(&self, file_type: FileType) -> Metadata {
        Metadata {
            attributes: self.entry_attributes,
            object_identity: Some(quickthorn_vfs::ObjectIdentity([self.identity, 0, 0, 0])),
            file_type,
            is_hidden: self.is_hidden,
            size: self.size(),
            mtime: self.mtime,
            extras: None,
        }
    }
}

/// Render a [`Key`] the way [`VPath::display`] would, for error messages.
fn display_key(key: &[VfsName]) -> String {
    VPath::from_segments(key.to_vec()).display()
}

/// The whole in-memory medium: published nodes plus unpublished staging.
#[derive(Debug)]
pub(crate) struct Tree {
    nodes: BTreeMap<Key, Node>,
    /// Content accepted by write handles that have not published yet.
    ///
    /// Deliberately a separate map from `nodes`: see the module docs. Ordered
    /// rather than hashed, so inspecting it yields open order on every run —
    /// a crash test whose expected leftovers permute between runs gets re-run
    /// until green and then ignored.
    staged: BTreeMap<StageId, Staged>,
    next_stage: u64,
    pub(crate) staged_readback_bytes: u64,
    /// Private journal-owned backups, unreachable from the public node map.
    undo_backups: BTreeMap<(Key, UndoBackupTag), Vec<(Key, Node)>>,
    /// Monotonic mutation revision. Never derived from wall time or metadata.
    next_revision: u64,
}

impl Tree {
    pub(crate) fn paths(&self) -> impl Iterator<Item = &Key> {
        self.nodes.keys()
    }

    /// Build a tree from an already-assembled node map, ensuring a root.
    pub(crate) fn new(mut nodes: BTreeMap<Key, Node>) -> Self {
        nodes.entry(Key::new()).or_insert_with(|| Node::dir(false));
        let mut next_revision = 1;
        for node in nodes.values_mut() {
            node.revision = next_revision;
            node.identity = next_revision;
            next_revision += 1;
        }
        Self {
            nodes,
            staged: BTreeMap::new(),
            next_stage: 0,
            staged_readback_bytes: 0,
            undo_backups: BTreeMap::new(),
            next_revision,
        }
    }

    /// Number of writes accepted but not yet published or discarded.
    ///
    /// Medium inspection for the abandonment tests: it proves a staging slot
    /// was *released*, not merely unreachable.
    pub(crate) fn staged_write_count(&self) -> usize {
        self.staged.len()
    }

    /// Every in-flight write, in the order its handle was opened.
    pub(crate) fn staged_writes(&self) -> impl Iterator<Item = &Staged> {
        self.staged.values()
    }

    /// Direct children of `key`, in the harness's stable display order:
    /// directories first, then files, lexicographic within each group.
    pub(crate) fn children(&self, path: &VPath) -> VfsResult<Vec<DirEntry>> {
        let parent = path.segments();
        let node = self.require(parent, path)?;
        if !node.is_dir() {
            return Err(VfsError::NotADirectory {
                path: path.display(),
            });
        }

        let parent_len = parent.len();
        let mut entries: Vec<DirEntry> = self
            .nodes
            .iter()
            .filter(|(child, _)| child.len() == parent_len + 1 && child[..parent_len] == *parent)
            .map(|(child, node)| DirEntry {
                name: child[parent_len].clone(),
                metadata: node.metadata(),
            })
            .collect();

        entries.sort_by(|a, b| match (a.metadata.is_dir(), b.metadata.is_dir()) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        });
        Ok(entries)
    }

    pub(super) fn elevation_identity(
        &self,
        path: &VPath,
    ) -> VfsResult<quickthorn_platform::elevation::Fingerprint> {
        let node = self.require(path.segments(), path)?;
        Ok(quickthorn_platform::elevation::Fingerprint {
            volume: 1,
            id: [node.identity, if node.is_dir() { 0 } else { node.revision }],
            directory: node.is_dir(),
            size: node.size(),
            modified: node.mtime.unwrap_or_default(),
            // Only count live names. A temporary copy of a shared body
            // can also hold a reference without being another hard link.
            links: match &node.kind {
                NodeKind::File(body) if std::sync::Arc::strong_count(body) > 1 => {
                    self.nodes
                        .values()
                        .filter(|entry| entry.identity == node.identity)
                        .count() as u64
                }
                _ => 1,
            },
        })
    }

    pub(super) fn elevated_copy(&mut self, src: &VPath, dst: &VPath) -> VfsResult<()> {
        let NodeKind::File(body) = &self.require(src.segments(), src)?.kind else {
            return Err(VfsError::IsADirectory {
                path: src.display(),
            });
        };
        let key = dst.segments().to_vec();
        self.require_parent_dir(&key)?;
        let mut node = Node::file(body.as_ref().clone(), default_hidden(&key));
        node.revision = self.fresh_revision();
        node.identity = node.revision;
        self.nodes.insert(key.clone(), node);
        self.bump_parent_revision(&key);
        Ok(())
    }

    pub(crate) fn metadata(&self, path: &VPath) -> VfsResult<Metadata> {
        Ok(self.require(path.segments(), path)?.metadata())
    }

    pub(crate) fn is_online_only(&self, path: &VPath) -> bool {
        self.require(path.segments(), path)
            .is_ok_and(|node| node.online_only)
    }

    pub(crate) fn node_attributes(&self, path: &VPath) -> VfsResult<NodeAttributes> {
        Ok(self.require(path.segments(), path)?.attributes())
    }

    pub(crate) fn set_attributes(
        &mut self,
        path: &VPath,
        req: &SetAttributesRequest,
    ) -> VfsResult<()> {
        let key = path.segments();
        if !self.nodes.contains_key(key) {
            return Err(VfsError::NotFound {
                path: path.display(),
            });
        }
        let next_rev = if req.is_empty() {
            None
        } else {
            Some(self.fresh_revision())
        };
        let node = self.nodes.get_mut(key).ok_or_else(|| VfsError::NotFound {
            path: path.display(),
        })?;
        if let Some(mtime) = req.mtime {
            node.mtime = Some(mtime);
        }
        if let Some(atime) = req.atime {
            node.atime = Some(atime);
        }
        if let Some(read_only) = req.read_only {
            node.entry_attributes.readonly = Some(read_only);
        }
        if let Some(hidden) = req.hidden {
            node.is_hidden = hidden;
        }
        if let Some(archive) = req.archive {
            node.archive = archive;
        }
        if let Some(mode) = req.posix_mode {
            node.posix_mode = Some(mode);
        }
        if let Some(rev) = next_rev {
            node.revision = rev;
        }
        Ok(())
    }

    pub(crate) fn metadata_no_follow(&self, path: &VPath) -> VfsResult<Metadata> {
        Ok(self.require(path.segments(), path)?.metadata_no_follow())
    }

    pub(crate) fn read_bounded_no_follow(&self, path: &VPath, limit: usize) -> VfsResult<Vec<u8>> {
        let max = limit.checked_add(1).ok_or_else(|| VfsError::InvalidInput {
            message: "bounded read limit plus one overflows usize".into(),
        })?;
        let node = self.require(path.segments(), path)?;
        match &node.kind {
            NodeKind::Dir => Err(VfsError::IsADirectory {
                path: path.display(),
            }),
            NodeKind::Symlink(_) => Err(VfsError::LinkRefused {
                path: path.display(),
            }),
            NodeKind::File(body) => match body.as_ref() {
                FileBody::Declared(size) => {
                    let take = usize::try_from(*size).unwrap_or(usize::MAX).min(max);
                    Ok(vec![0; take])
                }
                FileBody::Bytes(bytes) => Ok(bytes[..bytes.len().min(max)].to_vec()),
            },
        }
    }

    /// Open `path` for reading, snapshotting its content as of now.
    pub(crate) fn open_read(&self, path: &VPath) -> VfsResult<ReadHandle> {
        let node = self.require(path.segments(), path)?;
        match &node.kind {
            NodeKind::Dir => Err(VfsError::IsADirectory {
                path: path.display(),
            }),
            NodeKind::File(body) => Ok(ReadHandle::new(Box::new(FakeReadSource::new(
                body,
                self.proof_for_node(path.segments(), node),
            )))),
            NodeKind::Symlink(_) => Err(VfsError::LinkRefused {
                path: path.display(),
            }),
        }
    }

    /// Create exactly one directory. See [`quickthorn_vfs::VfsProvider::mkdir`].
    pub(crate) fn create_link(
        &mut self,
        link: &VPath,
        kind: quickthorn_vfs::LinkKind,
        target: &quickthorn_vfs::LinkTarget,
    ) -> VfsResult<quickthorn_vfs::LinkCreated> {
        use quickthorn_vfs::LinkKind;
        let key = link.segments().to_vec();
        if self.nodes.contains_key(&key) {
            return Err(VfsError::AlreadyExists {
                path: link.display(),
            });
        }
        self.require_parent_dir(&key)?;
        let source = self.require(target.path.segments(), &target.path)?;
        let mut node = match kind {
            LinkKind::Hardlink if matches!(source.kind, NodeKind::File(_)) => source.clone(),
            LinkKind::Hardlink => {
                return Err(VfsError::NotRegularFile {
                    path: target.path.display(),
                })
            }
            LinkKind::Junction if !source.is_dir() => {
                return Err(VfsError::NotADirectory {
                    path: target.path.display(),
                })
            }
            _ => Node::symlink(
                Some(if source.is_dir() {
                    TargetKind::Dir
                } else {
                    TargetKind::File
                }),
                false,
            ),
        };
        if kind != LinkKind::Hardlink {
            node.identity = self.fresh_revision();
            node.revision = node.identity;
        }
        let guard = quickthorn_vfs::LinkGuard {
            kind,
            identity: [node.identity, 0, 0, 0],
            stored_target: (kind != LinkKind::Hardlink).then(|| {
                target
                    .relative
                    .clone()
                    .unwrap_or_else(|| target.path.display())
            }),
        };
        node.link_guard = Some(guard.clone());
        self.nodes.insert(key.clone(), node);
        self.bump_parent_revision(&key);
        Ok(quickthorn_vfs::LinkCreated {
            stored_target: guard.stored_target.clone(),
            guard: Some(guard),
        })
    }

    pub(crate) fn remove_link_guarded(
        &mut self,
        link: &VPath,
        guard: &quickthorn_vfs::LinkGuard,
    ) -> VfsResult<()> {
        let key = link.segments();
        if self.nodes.get(key).and_then(|n| n.link_guard.as_ref()) != Some(guard)
            || (guard.kind == quickthorn_vfs::LinkKind::Hardlink
                && self
                    .nodes
                    .values()
                    .filter(|n| n.identity == guard.identity[0])
                    .take(2)
                    .count()
                    < 2)
        {
            return Err(VfsError::StaleLink {
                path: link.display(),
            });
        }
        self.nodes.remove(key);
        self.bump_parent_revision(key);
        Ok(())
    }

    pub(crate) fn mkdir(&mut self, path: &VPath) -> VfsResult<()> {
        let key = path.segments().to_vec();
        if self.nodes.contains_key(&key) {
            // Covers the root, which always exists.
            return Err(VfsError::AlreadyExists {
                path: path.display(),
            });
        }
        self.require_parent_dir(&key)?;
        let mut node = Node::dir(false);
        let identity = self.fresh_revision();
        node.revision = identity;
        node.identity = identity;
        self.nodes.insert(key.clone(), node);
        self.bump_parent_revision(&key);
        Ok(())
    }

    /// Whether the entry at `path` carries the read-only flag.
    pub(crate) fn is_read_only(&self, path: &VPath) -> bool {
        self.nodes
            .get(path.segments())
            .is_some_and(|node| node.entry_attributes.readonly == Some(true))
    }

    /// Delete `path`. See [`quickthorn_vfs::VfsProvider::delete`].
    pub(crate) fn delete(&mut self, path: &VPath, mode: DeleteMode) -> VfsResult<()> {
        let key = path.segments().to_vec();
        if key.is_empty() {
            return Err(VfsError::InvalidInput {
                message: "cannot delete the provider root".to_owned(),
            });
        }
        let node_is_dir = self.require(&key, path)?.is_dir();

        if mode == DeleteMode::EmptyDirectory && !node_is_dir {
            return Err(VfsError::NotADirectory {
                path: path.display(),
            });
        }
        if node_is_dir && self.contains_owned_undo_backup(&key) {
            let action = match mode {
                DeleteMode::Single | DeleteMode::EmptyDirectory => "delete",
                DeleteMode::Recursive => "recursively delete",
            };
            return Err(VfsError::InvalidInput {
                message: format!(
                    "cannot {action} {} while it contains a private undo backup",
                    path.display()
                ),
            });
        }
        if node_is_dir && mode != DeleteMode::Recursive && self.has_children(&key) {
            return Err(VfsError::DirectoryNotEmpty {
                path: path.display(),
            });
        }

        self.remove_subtree(&key);
        self.bump_parent_revision(&key);
        Ok(())
    }

    /// Move `from` to `to`. See [`quickthorn_vfs::VfsProvider::rename`] for the
    /// full contract, including why an existing destination is refused by
    /// default rather than silently replaced.
    pub(crate) fn rename(
        &mut self,
        from: &VPath,
        to: &VPath,
        opts: RenameOptions,
    ) -> VfsResult<()> {
        let from_key = from.segments().to_vec();
        let to_key = to.segments().to_vec();

        if from_key == to_key {
            // POSIX: renaming a path onto itself changes nothing and succeeds.
            // Checked before existence so the no-op stays a no-op, but after
            // nothing else — a missing path is still NotFound below.
            self.require(&from_key, from)?;
            return Ok(());
        }
        if from_key.is_empty() {
            return Err(VfsError::InvalidInput {
                message: "cannot rename the provider root".to_owned(),
            });
        }
        if to_key.len() > from_key.len() && to_key[..from_key.len()] == from_key[..] {
            return Err(VfsError::InvalidInput {
                message: format!(
                    "cannot move {} into its own descendant {}",
                    from.display(),
                    to.display()
                ),
            });
        }

        let source_is_dir = self.require(&from_key, from)?.is_dir();
        self.require_parent_dir(&to_key)?;

        if let Some(existing) = self.nodes.get(&to_key) {
            let replaceable = opts.overwrite && !existing.is_dir() && !source_is_dir;
            if !replaceable {
                return Err(VfsError::AlreadyExists { path: to.display() });
            }
            // A replaceable destination is a single file node by definition.
            self.nodes.remove(&to_key);
        }

        let mut moved: Vec<(Key, Node)> = self
            .nodes
            .iter()
            .filter(|(key, _)| key.len() >= from_key.len() && key[..from_key.len()] == from_key[..])
            .map(|(key, node)| {
                let mut rekeyed = to_key.clone();
                rekeyed.extend_from_slice(&key[from_key.len()..]);
                (rekeyed, node.clone())
            })
            .collect();
        self.remove_subtree(&from_key);
        if let Some((_, root)) = moved.iter_mut().find(|(key, _)| *key == to_key) {
            root.revision = self.fresh_revision();
        }
        self.nodes.extend(moved);
        self.bump_parent_revision(&from_key);
        let from_parent = from_key.split_last().map(|(_, parent)| parent);
        let to_parent = to_key.split_last().map(|(_, parent)| parent);
        if from_parent != to_parent {
            self.bump_parent_revision(&to_key);
        }
        Ok(())
    }

    /// Open `path` for writing, allocating a staging slot.
    ///
    /// Nothing about `path` changes here — that is the point.
    pub(crate) fn begin_write(
        &mut self,
        path: &VPath,
        tag: Option<StagingTag>,
        no_replace: bool,
    ) -> VfsResult<StageId> {
        let key = path.segments().to_vec();
        if let Some(existing) = self.nodes.get(&key) {
            if existing.is_dir() {
                return Err(VfsError::IsADirectory {
                    path: path.display(),
                });
            }
        }
        self.require_parent_dir(&key)?;

        let id = StageId(self.next_stage);
        self.next_stage += 1;
        self.staged.insert(
            id,
            Staged {
                dest: key,
                bytes: Vec::new(),
                tag,
                no_replace,
            },
        );
        Ok(id)
    }

    /// Release every staging slot for `dest` opened under `tag`.
    ///
    /// The in-memory counterpart of removing an orphaned staging file. Matches
    /// on destination **and** tag together: a slot for the same destination
    /// under a different tag belongs to somebody else's in-flight write, and
    /// the trait obliges us to leave it alone.
    pub(crate) fn discard_tagged(&mut self, dest: &VPath, tag: &StagingTag) {
        let key = dest.segments();
        self.staged
            .retain(|_, staged| !(staged.dest == key && staged.tag.as_ref() == Some(tag)));
    }

    /// Append accepted bytes to a staging slot.
    pub(crate) fn stage_bytes(&mut self, id: StageId, buf: &[u8]) -> VfsResult<usize> {
        let staged = self.staged.get_mut(&id).ok_or_else(|| VfsError::Other {
            message: "write handle used after it completed".to_owned(),
        })?;
        staged.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    pub(crate) fn corrupt_staged_bytes(
        &mut self,
        id: StageId,
        offsets: Vec<usize>,
    ) -> VfsResult<()> {
        let staged = self.staged.get_mut(&id).ok_or_else(|| VfsError::Other {
            message: "staged write no longer exists".into(),
        })?;
        for offset in offsets {
            let byte = staged
                .bytes
                .get_mut(offset)
                .ok_or_else(|| VfsError::InvalidInput {
                    message: format!("staged corruption offset {offset} is outside the file"),
                })?;
            *byte ^= 1;
        }
        Ok(())
    }

    pub(crate) fn staged_bytes_remaining(&self, id: StageId, offset: usize) -> Option<u64> {
        self.staged
            .get(&id)
            .map(|stage| stage.bytes.len().saturating_sub(offset) as u64)
    }

    pub(crate) fn read_staged(
        &mut self,
        id: StageId,
        offset: usize,
        buf: &mut [u8],
    ) -> VfsResult<usize> {
        let staged = self.staged.get(&id).ok_or_else(|| VfsError::Other {
            message: "staged write no longer exists".into(),
        })?;
        let remaining = &staged.bytes[offset..];
        let count = buf.len().min(remaining.len());
        buf[..count].copy_from_slice(&remaining[..count]);
        self.staged_readback_bytes = self.staged_readback_bytes.saturating_add(count as u64);
        Ok(count)
    }

    /// Publish a staging slot at `path`, atomically.
    ///
    /// The slot is consumed whatever the outcome: a publish that fails
    /// validation leaves neither a destination nor a staged remnant, which is
    /// what "a failed write leaves the medium as it was" means here.
    pub(crate) fn publish(&mut self, id: StageId, path: &VPath) -> VfsResult<MutationProof> {
        let staged = self.staged.remove(&id).ok_or_else(|| VfsError::Other {
            message: "write handle completed twice".to_owned(),
        })?;

        let key = path.segments().to_vec();
        // Re-validate: the medium may have changed while bytes were flowing.
        // Under no-replace any occupant — file or directory — is reported as
        // occupied; the slot is already gone, so nothing staged survives.
        if staged.no_replace && self.nodes.contains_key(&key) {
            return Err(VfsError::AlreadyExists {
                path: path.display(),
            });
        }
        if let Some(existing) = self.nodes.get(&key) {
            if existing.is_dir() {
                return Err(VfsError::IsADirectory {
                    path: path.display(),
                });
            }
        }
        self.require_parent_dir(&key)?;

        let existing_identity = self.nodes.get(&key).map(|node| node.identity);
        let existed = existing_identity.is_some();
        let is_hidden = self
            .nodes
            .get(&key)
            .map_or_else(|| default_hidden(&key), |node| node.is_hidden);
        let mut node = Node::file(FileBody::Bytes(staged.bytes), is_hidden);
        node.revision = self.fresh_revision();
        node.identity = existing_identity.unwrap_or(node.revision);
        // Existing file writes preserve identity in this medium. Keep every
        // live hard-link name on the same body, without scanning ordinary writes.
        if let Some(old) = self.nodes.get(&key) {
            if let NodeKind::File(body) = &old.kind {
                node.link_guard = old.link_guard.clone();
                if std::sync::Arc::strong_count(body) > 1 {
                    for alias in self
                        .nodes
                        .values_mut()
                        .filter(|n| n.identity == node.identity)
                    {
                        alias.kind = node.kind.clone();
                        alias.revision = node.revision;
                    }
                }
            }
        }
        let proof = proof_for_revision(node.revision, false);
        self.nodes.insert(key.clone(), node);
        if !existed {
            self.bump_parent_revision(&key);
        }
        Ok(proof)
    }

    pub(crate) fn capture_mutation_proof(&self, path: &VPath) -> VfsResult<MutationProof> {
        let key = path.segments();
        let node = self.require(key, path)?;
        Ok(self.proof_for_node(key, node))
    }

    pub(crate) fn capture_relocation_identity(&self, path: &VPath) -> VfsResult<String> {
        let node = self.require(path.segments(), path)?;
        Ok(format!("fake-entry:{}", node.identity))
    }

    pub(crate) fn relocate_if_identity_matches(
        &mut self,
        from: &VPath,
        to: &VPath,
        identity: &str,
    ) -> VfsResult<GuardedRelocationOutcome> {
        let node = self.require(from.segments(), from)?;
        if format!("fake-entry:{}", node.identity) != identity {
            return Ok(GuardedRelocationOutcome::Stale);
        }
        self.rename(from, to, RenameOptions::default())?;
        Ok(GuardedRelocationOutcome::Relocated)
    }

    pub(crate) fn mutation_proof_matches(
        &self,
        path: &VPath,
        proof: &MutationProof,
    ) -> VfsResult<bool> {
        let Ok(current) = self.capture_mutation_proof(path) else {
            return Ok(false);
        };
        Ok(proof.scheme() == 1 && *proof == current)
    }

    pub(crate) fn delete_if_proof_matches(
        &mut self,
        path: &VPath,
        mode: DeleteMode,
        proof: &MutationProof,
        tag: &UndoBackupTag,
    ) -> VfsResult<GuardedDeleteOutcome> {
        if mode == DeleteMode::Recursive {
            return Err(VfsError::Unsupported {
                op: "delete_if_proof_matches_recursive",
            });
        }
        let key = path.segments().to_vec();
        let node = self.require(&key, path)?;
        if mode == DeleteMode::EmptyDirectory && !node.is_dir() {
            return Err(VfsError::NotADirectory {
                path: path.display(),
            });
        }
        if node.is_dir()
            && self
                .nodes
                .keys()
                .any(|candidate| candidate.len() > key.len() && candidate[..key.len()] == key[..])
        {
            return Err(VfsError::DirectoryNotEmpty {
                path: path.display(),
            });
        }

        self.stash_undo_backup(path, tag)?;
        let backup_key = (key.clone(), tag.clone());
        let current = self
            .undo_backups
            .get(&backup_key)
            .and_then(|saved| proof_for_saved_subtree(saved, &key));
        if current.is_none_or(|current| proof.scheme() != 1 || current != *proof) {
            self.restore_undo_backup(path, tag)?;
            return Ok(GuardedDeleteOutcome::Stale);
        }
        self.discard_undo_backup(path, tag);
        Ok(GuardedDeleteOutcome::Deleted)
    }

    pub(crate) fn stash_undo_backup(&mut self, dest: &VPath, tag: &UndoBackupTag) -> VfsResult<()> {
        let key = dest.segments().to_vec();
        if key.is_empty() {
            return Err(VfsError::InvalidInput {
                message: "cannot stash the provider root as an undo backup".to_owned(),
            });
        }
        let dest_is_dir = self.require(&key, dest)?.is_dir();
        if dest_is_dir && self.contains_owned_undo_backup(&key) {
            return Err(VfsError::InvalidInput {
                message: format!(
                    "cannot stash {} while it contains a private undo backup",
                    dest.display()
                ),
            });
        }
        let backup_key = (key.clone(), tag.clone());
        if self.undo_backups.contains_key(&backup_key) {
            return Err(VfsError::AlreadyExists {
                path: dest.display(),
            });
        }
        let saved = self
            .nodes
            .iter()
            .filter(|(node_key, _)| node_key.len() >= key.len() && node_key[..key.len()] == key[..])
            .map(|(node_key, node)| (node_key.clone(), node.clone()))
            .collect();
        self.remove_subtree(&key);
        self.undo_backups.insert(backup_key, saved);
        self.bump_parent_revision(&key);
        Ok(())
    }

    pub(crate) fn restore_undo_backup(
        &mut self,
        dest: &VPath,
        tag: &UndoBackupTag,
    ) -> VfsResult<()> {
        let key = dest.segments().to_vec();
        if self.nodes.contains_key(&key) {
            return Err(VfsError::AlreadyExists {
                path: dest.display(),
            });
        }
        self.require_parent_dir(&key)?;
        let backup_key = (key.clone(), tag.clone());
        let mut saved =
            self.undo_backups
                .remove(&backup_key)
                .ok_or_else(|| VfsError::NotFound {
                    path: dest.display(),
                })?;
        if let Some((_, root)) = saved.iter_mut().find(|(saved_key, _)| *saved_key == key) {
            root.revision = self.fresh_revision();
        }
        self.nodes.extend(saved);
        self.bump_parent_revision(&key);
        Ok(())
    }

    pub(crate) fn discard_undo_backup(&mut self, dest: &VPath, tag: &UndoBackupTag) {
        self.undo_backups
            .remove(&(dest.segments().to_vec(), tag.clone()));
    }

    pub(crate) fn undo_backup_exists(&self, dest: &VPath, tag: &UndoBackupTag) -> bool {
        self.undo_backups
            .contains_key(&(dest.segments().to_vec(), tag.clone()))
    }

    pub(crate) fn restore_backup_if_proof_matches(
        &mut self,
        dest: &VPath,
        backup: &UndoBackupTag,
        proof: &MutationProof,
        rollback_tag: &UndoBackupTag,
        after_stash: &mut dyn FnMut() -> VfsResult<()>,
        after_publish: &mut dyn FnMut() -> VfsResult<()>,
    ) -> VfsResult<GuardedBackupRestoreOutcome> {
        if !self.mutation_proof_matches(dest, proof)? {
            return Ok(GuardedBackupRestoreOutcome::Stale);
        }
        let key = dest.segments().to_vec();
        let backup_key = (key.clone(), backup.clone());
        if !self.undo_backups.contains_key(&backup_key) {
            return Ok(GuardedBackupRestoreOutcome::BackupMissing);
        }
        let rollback_key = (key.clone(), rollback_tag.clone());
        if self.undo_backups.contains_key(&rollback_key) {
            return Err(VfsError::AlreadyExists {
                path: dest.display(),
            });
        }
        let current: Vec<_> = self
            .nodes
            .iter()
            .filter(|(node_key, _)| node_key.len() >= key.len() && node_key[..key.len()] == key[..])
            .map(|(node_key, node)| (node_key.clone(), node.clone()))
            .collect();
        self.remove_subtree(&key);
        self.undo_backups.insert(rollback_key.clone(), current);
        if let Err(error) = after_stash() {
            if let Some(current) = self.undo_backups.remove(&rollback_key) {
                self.nodes.extend(current);
                self.bump_parent_revision(&key);
            }
            return Err(error);
        }
        let Some(mut prior) = self.undo_backups.remove(&backup_key) else {
            if let Some(current) = self.undo_backups.remove(&rollback_key) {
                self.nodes.extend(current);
            }
            return Ok(GuardedBackupRestoreOutcome::BackupMissing);
        };
        if let Some((_, root)) = prior.iter_mut().find(|(saved_key, _)| *saved_key == key) {
            root.revision = self.fresh_revision();
        }
        self.nodes.extend(prior);
        after_publish()?;
        self.undo_backups.remove(&rollback_key);
        self.bump_parent_revision(&key);
        Ok(GuardedBackupRestoreOutcome::Restored)
    }

    /// Drop a staging slot without publishing anything.
    pub(crate) fn discard(&mut self, id: StageId) {
        self.staged.remove(&id);
    }

    /// Whether the slot was opened with no-replace. `false` for a slot that
    /// is already gone.
    pub(crate) fn stage_is_no_replace(&self, id: StageId) -> bool {
        self.staged.get(&id).is_some_and(|staged| staged.no_replace)
    }

    /// Another writer puts a file at `path` (a scheduled
    /// [`FaultRule::occupy`](super::FaultRule::occupy)), replacing a file
    /// already there. Refused like a publish would be when the parent is not
    /// a directory or a directory sits at `path`.
    pub(crate) fn occupy(&mut self, path: &VPath, content: Vec<u8>) -> VfsResult<()> {
        let key = path.segments().to_vec();
        if self.nodes.get(&key).is_some_and(Node::is_dir) {
            return Err(VfsError::IsADirectory {
                path: path.display(),
            });
        }
        self.require_parent_dir(&key)?;
        let existed = self.nodes.contains_key(&key);
        let mut node = Node::file(FileBody::Bytes(content), default_hidden(&key));
        node.revision = self.fresh_revision();
        node.identity = node.revision;
        self.nodes.insert(key.clone(), node);
        if !existed {
            self.bump_parent_revision(&key);
        }
        Ok(())
    }

    fn require(&self, key: &[VfsName], path: &VPath) -> VfsResult<&Node> {
        self.nodes.get(key).ok_or_else(|| VfsError::NotFound {
            path: path.display(),
        })
    }

    fn require_parent_dir(&self, key: &[VfsName]) -> VfsResult<()> {
        let Some((_, parent)) = key.split_last() else {
            return Ok(()); // the root has no parent to validate
        };
        match self.nodes.get(parent) {
            None => Err(VfsError::NotFound {
                path: display_key(parent),
            }),
            Some(node) if !node.is_dir() => Err(VfsError::NotADirectory {
                path: display_key(parent),
            }),
            Some(_) => Ok(()),
        }
    }

    fn has_children(&self, key: &[VfsName]) -> bool {
        self.nodes
            .keys()
            .any(|other| other.len() > key.len() && other[..key.len()] == *key)
    }

    fn contains_owned_undo_backup(&self, key: &[VfsName]) -> bool {
        self.undo_backups
            .keys()
            .any(|(dest, _)| dest.len() > key.len() && dest[..key.len()] == *key)
    }

    fn remove_subtree(&mut self, key: &[VfsName]) {
        self.nodes
            .retain(|other, _| !(other.len() >= key.len() && other[..key.len()] == *key));
    }

    fn fresh_revision(&mut self) -> u64 {
        let revision = self.next_revision;
        self.next_revision += 1;
        revision
    }

    fn bump_parent_revision(&mut self, key: &[VfsName]) {
        let Some((_, parent)) = key.split_last() else {
            return;
        };
        let revision = self.fresh_revision();
        if let Some(node) = self.nodes.get_mut(parent) {
            node.revision = revision;
        }
    }

    fn proof_for_node(&self, key: &[VfsName], node: &Node) -> MutationProof {
        if !node.is_dir() {
            return proof_for_revision(node.revision, false);
        }
        directory_proof(
            node.identity,
            self.nodes
                .iter()
                .filter(|(candidate, _)| {
                    candidate.len() == key.len() + 1 && candidate[..key.len()] == *key
                })
                .map(|(candidate, child)| (&candidate[key.len()], child.is_dir())),
        )
    }
}

fn proof_for_revision(revision: u64, is_dir: bool) -> MutationProof {
    let mut token = [0; MutationProof::TOKEN_LEN];
    token[..8].copy_from_slice(&revision.to_le_bytes());
    token[8] = u8::from(is_dir);
    MutationProof::new(1, token)
}

fn proof_for_saved_subtree(saved: &[(Key, Node)], root: &[VfsName]) -> Option<MutationProof> {
    let root_node = saved
        .iter()
        .find(|(candidate, _)| candidate.as_slice() == root)
        .map(|(_, node)| node)?;
    if !root_node.is_dir() {
        return Some(proof_for_revision(root_node.revision, false));
    }
    Some(directory_proof(
        root_node.identity,
        saved
            .iter()
            .filter(|(candidate, _)| {
                candidate.len() == root.len() + 1 && candidate[..root.len()] == *root
            })
            .map(|(candidate, child)| (&candidate[root.len()], child.is_dir())),
    ))
}

fn directory_proof<'a>(
    identity: u64,
    children: impl Iterator<Item = (&'a VfsName, bool)>,
) -> MutationProof {
    let mut child_set = DefaultHasher::new();
    for (name, is_dir) in children {
        name.hash(&mut child_set);
        is_dir.hash(&mut child_set);
    }
    let mut token = [0; MutationProof::TOKEN_LEN];
    token[..8].copy_from_slice(&identity.to_le_bytes());
    token[8..].copy_from_slice(&child_set.finish().to_le_bytes());
    MutationProof::new(1, token)
}

/// Whether a freshly created file at `key` counts as hidden.
///
/// The fake follows the Unix convention its fixtures are written in — a
/// leading dot — so that a file written as `.config` lists the same way a
/// fixture-declared `.config` does. Real per-platform hidden semantics live
/// in the providers, not here.
fn default_hidden(key: &[VfsName]) -> bool {
    key.last()
        .is_some_and(|name| name.display().starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Tree {
        Tree::new(BTreeMap::new())
    }

    fn vp(path: &str) -> VPath {
        VPath::parse(path).expect("valid test path")
    }

    /// Prefix matching is segment-wise: `/a` must not be treated as a parent
    /// of `/ab`. A string-prefix implementation passes every test that uses
    /// unrelated names and then deletes the wrong subtree in the field.
    #[test]
    fn subtree_removal_does_not_match_a_name_sharing_a_prefix() {
        let mut tree = tree();
        tree.mkdir(&vp("/a")).expect("mkdir /a");
        tree.mkdir(&vp("/ab")).expect("mkdir /ab");

        tree.delete(&vp("/a"), DeleteMode::Recursive)
            .expect("recursive delete");

        assert!(tree.metadata(&vp("/a")).is_err());
        assert!(
            tree.metadata(&vp("/ab")).is_ok(),
            "/ab shares a string prefix with /a but is not inside it"
        );
    }

    #[test]
    fn a_directory_is_not_populated_by_a_sibling_with_a_shared_prefix() {
        let mut tree = tree();
        tree.mkdir(&vp("/a")).expect("mkdir /a");
        tree.mkdir(&vp("/ab")).expect("mkdir /ab");

        tree.delete(&vp("/a"), DeleteMode::Single)
            .expect("/a is empty, so a non-recursive delete must succeed");
    }

    #[test]
    fn a_file_written_with_a_leading_dot_is_hidden_like_a_fixture_one() {
        let mut tree = tree();
        let dest = vp("/.config");
        let stage = tree.begin_write(&dest, None, false).expect("begin");
        tree.stage_bytes(stage, b"x").expect("stage");
        tree.publish(stage, &dest).expect("publish");

        assert!(tree.metadata(&dest).expect("metadata").is_hidden);
    }

    /// Overwriting must not silently un-hide (or hide) the destination: the
    /// existing node's flag wins over the name-derived default.
    #[test]
    fn overwriting_preserves_the_destinations_hidden_flag() {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            vec![VfsName::from("plain.txt")],
            Node::file(FileBody::Declared(3), true),
        );
        let mut tree = Tree::new(nodes);

        let dest = vp("/plain.txt");
        let stage = tree.begin_write(&dest, None, false).expect("begin");
        tree.publish(stage, &dest).expect("publish");

        assert!(
            tree.metadata(&dest).expect("metadata").is_hidden,
            "an overwrite must not reset flags the fixture set"
        );
    }
}
