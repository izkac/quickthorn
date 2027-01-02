//! Drive / mount enumeration behind a portable trait.
//!
//! `quickthorn-platform` is the only crate allowed `#[cfg(target_os)]` branching
//! for this behavior. Callers (`quickthorn-vfs`'s `MountTable::platform_local` in
//! a later change, and eventually a `quickthorn-cli drives` subcommand) go
//! through [`DriveCache`] and never branch on OS themselves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::PlatformError;

#[path = "drive_media.rs"]
mod drive_media;
pub use drive_media::{
    bus_type_from_storage_descriptor, classify_linux_media, classify_linux_storage,
    classify_macos_media, classify_macos_storage, classify_windows_media, classify_windows_storage,
    linux_drive_from_fixture, read_linux_block_media, read_linux_rotational_flag,
    seek_penalty_from_descriptor, windows_drive_from_fixture, windows_drive_root_from_path,
    windows_volume_device_path, LinuxBlockMedia, LinuxDriveFixture, LinuxMediaInput,
    MacosMediaInput, MediaKind, StorageTier, WindowsDriveFixture, WindowsMediaInput,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_BUS_TYPE_NVME, STORAGE_PROPERTY_DEVICE_SEEK_PENALTY,
    WINDOWS_DRIVE_CDROM, WINDOWS_DRIVE_FIXED, WINDOWS_DRIVE_NO_ROOT_DIR, WINDOWS_DRIVE_REMOTE,
    WINDOWS_DRIVE_REMOVABLE, WINDOWS_DRIVE_UNKNOWN,
};

/// Coarse classification of an enumerated volume.
///
/// Distinguishes the OS system volume, ordinary local mounts/drives, and
/// network mounts (NFS/CIFS/SMB, mapped/UNC, …). Native probes classify from
/// the OS mount table (Linux `/proc/mounts`, macOS `mount`(8)) or Windows
/// drive types / UNC roots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VolumeKind {
    /// The volume holding the running operating system: Unix's root mount
    /// (`/`), or the Windows system drive (`%SystemDrive%`).
    System,
    /// An ordinary local mount or drive (non-system, non-network).
    Local,
    /// A network filesystem mount (e.g. NFS/CIFS, mapped or UNC roots).
    Network,
}

/// Cached result of inspecting an enumerated drive root for access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DriveAccess {
    /// Metadata and directory inspection both succeeded.
    Reachable,
    /// Inspection deterministically proved that the root cannot be accessed.
    Unavailable,
    /// No conclusive cached inspection result exists.
    Unknown,
}

/// Non-secret identity of one mounted SMB share. Host comparison uses DNS case
/// and trailing-dot normalization; share spelling remains available for display.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SmbIdentity {
    pub host: String,
    pub share: String,
}

impl SmbIdentity {
    pub fn new(host: &str, share: &str) -> Option<Self> {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty()
            || share.is_empty()
            || host
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '@'))
            || share
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        {
            return None;
        }
        Some(Self {
            host,
            share: share.to_owned(),
        })
    }

    pub fn matches_host(&self, host: &str) -> bool {
        self.host
            .trim_end_matches('.')
            .eq_ignore_ascii_case(host.trim_end_matches('.'))
    }

    pub fn matches_endpoint(&self, host: &str, share: &str) -> bool {
        self.matches_host(host) && self.share.eq_ignore_ascii_case(share)
    }

    /// Parse an OS UNC source. Credentials in the authority are discarded.
    /// Literal percent signs in UNC names are not URL escapes.
    pub fn from_unc(source: &str) -> Option<Self> {
        let source = source
            .strip_prefix("//")
            .or_else(|| source.strip_prefix(r"\\"))?;
        let mut parts = source.split(['/', '\\']);
        let authority = parts.next()?;
        let host = authority.rsplit('@').next()?;
        Self::new(host, parts.next()?)
    }

    /// Parse the final GVfs mount-name component, not a display label.
    pub fn from_gvfs_root(root: &Path) -> Option<Self> {
        let fields = root.file_name()?.to_str()?.strip_prefix("smb-share:")?;
        let mut host = None;
        let mut share = None;
        for field in fields.split(',') {
            let (key, value) = field.split_once('=')?;
            match key {
                "server" if host.is_none() => host = Some(decode_smb_component(value)?),
                "share" if share.is_none() => share = Some(decode_smb_component(value)?),
                "server" | "share" => return None,
                _ => {}
            }
        }
        Self::new(&host?, &share?)
    }
}

/// Decode URL/GVfs component bytes once, preserving UTF-8 and literal spaces.
fn decode_smb_component(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut input = value.as_bytes().iter().copied();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// One enumerated drive or mount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveEntry {
    /// Filesystem root of the mount (e.g. `/`, `C:\`).
    pub root: PathBuf,
    /// Human-facing label (e.g. `/`, `C:`).
    pub label: String,
    /// Coarse classification of the volume.
    pub kind: VolumeKind,
    /// Cached removable-media class. Reading it performs no device I/O.
    pub media: MediaKind,
    /// Cached access inspection result; reading it performs no filesystem I/O.
    pub access: DriveAccess,
    /// Total filesystem capacity in bytes, when the native query succeeded.
    pub total_bytes: Option<u64>,
    /// Bytes available to the current caller, when the native query succeeded.
    pub available_bytes: Option<u64>,
    /// Authoritative SMB endpoint from the OS mount source, never the label.
    pub smb_identity: Option<SmbIdentity>,
}

/// Result of one enumeration pass.
///
/// A candidate that could not be queried is reported in `errors` as a typed
/// [`PlatformError`] — it never discards the entries that did enumerate
/// successfully ("Enumeration failures degrade rather than panic").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriveSnapshot {
    /// Drives/mounts that enumerated successfully.
    pub entries: Vec<DriveEntry>,
    /// Typed failures for candidates that could not be queried.
    pub errors: Vec<PlatformError>,
}

/// Injectable seam for probing the OS for drives/mounts.
///
/// Production code uses [`DriveCache::native`]'s OS-specific implementation.
/// Tests substitute a counting/failing fake so cache and partial-degradation
/// behavior can be asserted deterministically on every OS, rather than by
/// asserting wall-clock time or depending on real unreadable mounts.
pub trait DriveProbe: Send + Sync {
    /// Query the OS once for the current drive/mount set.
    fn probe(&self) -> DriveSnapshot;

    /// Query `(total_bytes, available_bytes)` for one already-enumerated local
    /// volume root, without re-enumerating mounts or touching network shares.
    ///
    /// Returns `None` when capacity cannot be queried, leaving cached bytes
    /// untouched.
    fn probe_local_capacity(&self, _root: &Path) -> Option<(u64, u64)> {
        None
    }

    /// Classify the storage speed tier for a volume root or path.
    ///
    /// Default returns [`StorageTier::Unknown`] so test probes do not have to
    /// implement hardware inspection unless they exercise storage tiers.
    fn probe_storage_tier(&self, _root: &Path) -> StorageTier {
        StorageTier::Unknown
    }
}

/// Caches a [`DriveProbe`]'s enumeration, probing at most once until an
/// explicit [`DriveCache::refresh`].
///
/// This replaces the previous behavior where the Windows local-mount path
/// probed `A:` through `Z:` with a `Path::exists()` check on every call.
#[derive(Clone)]
pub struct DriveCache {
    inner: Arc<DriveCacheInner>,
}

struct DriveCacheInner {
    probe: Box<dyn DriveProbe>,
    probe_lock: Mutex<()>,
    cached: Mutex<Option<DriveSnapshot>>,
    storage_tiers: Mutex<HashMap<PathBuf, StorageTier>>,
    shares: Mutex<Shares>,
}

/// Network shares opened without a drive letter. Their space is asked on a
/// thread of its own: a server that does not answer must not hold up a pane.
#[derive(Default)]
struct Shares {
    space: HashMap<(String, String), Option<(u64, u64)>>,
    asking: bool,
    changed: bool,
}

impl DriveCache {
    /// Wrap `probe` in a cache. Nothing is probed until the first
    /// [`Self::read`].
    pub fn new(probe: Box<dyn DriveProbe>) -> Self {
        Self {
            inner: Arc::new(DriveCacheInner {
                probe,
                probe_lock: Mutex::new(()),
                cached: Mutex::new(None),
                storage_tiers: Mutex::new(HashMap::new()),
                shares: Mutex::default(),
            }),
        }
    }

    fn shares(&self) -> std::sync::MutexGuard<'_, Shares> {
        self.inner
            .shares
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The last known `(total_bytes, available_bytes)` of a share. Never waits
    /// for the server: the first call only starts asking.
    pub fn share_capacity(&self, share: &SmbIdentity) -> Option<(u64, u64)> {
        let key = (share.host.clone(), share.share.clone());
        if let Some(known) = self.shares().space.get(&key) {
            return *known;
        }
        self.shares().space.insert(key, None);
        self.refresh_share_capacity();
        None
    }

    /// Ask every share seen by [`Self::share_capacity`] again, in the
    /// background. Returns `true` when an answer since the last call differed.
    pub fn refresh_share_capacity(&self) -> bool {
        let mut shares = self.shares();
        let changed = std::mem::take(&mut shares.changed);
        if shares.asking || shares.space.is_empty() {
            return changed;
        }
        shares.asking = true;
        let keys: Vec<_> = shares.space.keys().cloned().collect();
        drop(shares);
        let cache = self.clone();
        std::thread::spawn(move || {
            for key in keys {
                let root = PathBuf::from(format!(r"\\{}\{}", key.0, key.1));
                let space = cache.inner.probe.probe_local_capacity(&root);
                let mut shares = cache.shares();
                // A share closed in the meantime stays forgotten.
                if let Some(known) = shares.space.get_mut(&key) {
                    if *known != space {
                        *known = space;
                        shares.changed = true;
                    }
                }
            }
            cache.shares().asking = false;
        });
        changed
    }

    /// Stop asking about a share that was closed.
    pub fn forget_share(&self, share: &SmbIdentity) {
        self.shares()
            .space
            .remove(&(share.host.clone(), share.share.clone()));
    }

    /// A cache wired to the OS-native [`DriveProbe`] for this target.
    pub fn native() -> Self {
        #[cfg(unix)]
        {
            Self::new(Box::new(UnixDriveProbe))
        }
        #[cfg(windows)]
        {
            Self::new(Box::new(WindowsDriveProbe))
        }
    }
}

/// Query free bytes available to the caller on the local volume containing `path`.
#[must_use]
pub fn local_available_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        UnixDriveProbe
            .probe_local_capacity(path)
            .map(|(_, available)| available)
    }
    #[cfg(windows)]
    {
        WindowsDriveProbe
            .probe_local_capacity(path)
            .map(|(_, available)| available)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        None
    }
}

impl DriveCache {
    /// Return the cached snapshot, probing on first access. Repeated calls
    /// reuse the cache until [`Self::refresh`] is called.
    pub fn read(&self) -> DriveSnapshot {
        self.read_after_initial_cache_miss(|| {})
    }

    fn read_after_initial_cache_miss<F>(&self, on_initial_miss: F) -> DriveSnapshot
    where
        F: FnOnce(),
    {
        if let Some(snapshot) = self.read_cached() {
            return snapshot;
        }
        on_initial_miss();

        let _probe_guard = self
            .inner
            .probe_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(snapshot) = self.read_cached() {
            return snapshot;
        }

        let snapshot = self.inner.probe.probe();
        let mut cached = self
            .inner
            .cached
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *cached = Some(snapshot.clone());
        snapshot
    }

    /// Return the cached snapshot without probing when the cache is empty.
    pub fn read_cached(&self) -> Option<DriveSnapshot> {
        self.inner
            .cached
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Force a fresh probe, replacing the cached snapshot, and return it.
    pub fn refresh(&self) -> DriveSnapshot {
        let _probe_guard = self
            .inner
            .probe_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let snapshot = self.inner.probe.probe();
        let mut cached = self
            .inner
            .cached
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *cached = Some(snapshot.clone());
        let mut tiers = self
            .inner
            .storage_tiers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        tiers.clear();
        snapshot
    }

    /// Return the cached [`StorageTier`] for the volume containing `path`,
    /// probing the OS at most once per volume root until [`Self::refresh`].
    pub fn storage_tier(&self, path: &Path) -> StorageTier {
        let key = self.storage_tier_key(path);
        if let Some(tier) = self
            .inner
            .storage_tiers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
            .copied()
        {
            return tier;
        }
        let probed = self.inner.probe.probe_storage_tier(&key);
        let mut tiers = self
            .inner
            .storage_tiers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *tiers.entry(key).or_insert(probed)
    }

    fn storage_tier_key(&self, path: &Path) -> PathBuf {
        if let Some(root) = windows_drive_root_from_path(path) {
            return PathBuf::from(root);
        }
        if let Some(snapshot) = self.read_cached() {
            if let Some(entry) = snapshot
                .entries
                .iter()
                .filter(|entry| path.starts_with(&entry.root))
                .max_by_key(|entry| entry.root.as_os_str().len())
            {
                return entry.root.clone();
            }
        }
        path.to_path_buf()
    }

    /// Refresh `(total_bytes, available_bytes)` for already-cached non-network
    /// volumes without re-enumerating mounts or probing network shares.
    ///
    /// Returns `true` when at least one volume's byte counts changed, and
    /// `false` when the cache is cold or nothing changed.
    pub fn refresh_local_capacity(&self) -> bool {
        let _probe_guard = self
            .inner
            .probe_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(mut snapshot) = self.read_cached() else {
            return false;
        };
        let mut changed = false;
        for entry in &mut snapshot.entries {
            if entry.kind == VolumeKind::Network {
                continue;
            }
            if let Some((total, available)) = self.inner.probe.probe_local_capacity(&entry.root) {
                let next_total = Some(total);
                let next_available = Some(available);
                if entry.total_bytes != next_total || entry.available_bytes != next_available {
                    entry.total_bytes = next_total;
                    entry.available_bytes = next_available;
                    changed = true;
                }
            }
        }
        if changed {
            let mut cached = self
                .inner
                .cached
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *cached = Some(snapshot);
        }
        changed
    }
}

/// Inspect one drive/mount candidate via a real fallible query
/// (`std::fs::metadata` then `std::fs::read_dir`), turning the result into a
/// typed outcome instead of a boolean presence check:
///
/// - Queryable and listable (`metadata` + `read_dir` Ok): retained Reachable.
/// - Genuinely absent (`Err` with [`std::io::ErrorKind::NotFound`]) — e.g.
///   an unassigned Windows drive letter: no entry and no error.
/// - A deterministic access failure retains network entries as Unavailable
///   with [`PlatformError::DriveUnavailable`].
/// - A transient or otherwise inconclusive network failure retains the entry
///   as Unknown with [`PlatformError::DriveInspectionInconclusive`].
///
/// Both native probes below route their per-candidate check through this
/// one function so "not found", "found but broken", and "found but not
/// listable" can never be conflated — and Ok entries always satisfy the
/// platform-drives listability contract.
#[derive(Debug)]
struct CandidateInspection {
    entry: Option<DriveEntry>,
    error: Option<PlatformError>,
}

fn is_deterministic_access_failure(kind: std::io::ErrorKind) -> bool {
    matches!(
        kind,
        std::io::ErrorKind::PermissionDenied
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::HostUnreachable
            | std::io::ErrorKind::NetworkUnreachable
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::NotConnected
            | std::io::ErrorKind::NetworkDown
            | std::io::ErrorKind::StaleNetworkFileHandle
    )
}

fn inspect_candidate_with<F>(mut entry: DriveEntry, inspect: F) -> CandidateInspection
where
    F: FnOnce(&std::path::Path) -> std::io::Result<()>,
{
    match inspect(&entry.root) {
        Ok(()) => {
            entry.access = DriveAccess::Reachable;
            CandidateInspection {
                entry: Some(entry),
                error: None,
            }
        }
        Err(err)
            if err.kind() == std::io::ErrorKind::NotFound && entry.kind != VolumeKind::Network =>
        {
            CandidateInspection {
                entry: None,
                error: None,
            }
        }
        Err(err) => {
            let root = entry.root.display().to_string();
            let reason = err.to_string();
            if entry.kind == VolumeKind::Network {
                let (access, error) = if err.kind() == std::io::ErrorKind::NotFound
                    || is_deterministic_access_failure(err.kind())
                {
                    (
                        DriveAccess::Unavailable,
                        PlatformError::DriveUnavailable { root, reason },
                    )
                } else {
                    (
                        DriveAccess::Unknown,
                        PlatformError::DriveInspectionInconclusive { root, reason },
                    )
                };
                entry.access = access;
                entry.total_bytes = None;
                entry.available_bytes = None;
                CandidateInspection {
                    entry: Some(entry),
                    error: Some(error),
                }
            } else {
                CandidateInspection {
                    entry: None,
                    error: Some(PlatformError::DriveUnavailable { root, reason }),
                }
            }
        }
    }
}

fn inspect_candidate(root: PathBuf, label: String, kind: VolumeKind) -> CandidateInspection {
    let entry = DriveEntry {
        root,
        label,
        kind,
        media: MediaKind::Unknown,
        access: DriveAccess::Unknown,
        total_bytes: None,
        available_bytes: None,
        smb_identity: None,
    };
    inspect_drive_entry(entry)
}

fn inspect_drive_entry(entry: DriveEntry) -> CandidateInspection {
    inspect_candidate_with(entry, |root| {
        std::fs::metadata(root)?;
        std::fs::read_dir(root)?;
        Ok(())
    })
}

fn push_inspection(snapshot: &mut DriveSnapshot, inspection: CandidateInspection) {
    if let Some(entry) = inspection.entry {
        snapshot.entries.push(entry);
    }
    if let Some(error) = inspection.error {
        snapshot.errors.push(error);
    }
}

/// Convert filesystem blocks to bytes without wrapping native values.
#[cfg(any(unix, test))]
fn capacity_bytes(blocks: u128, fragment_size: u128) -> u64 {
    let bytes = blocks.saturating_mul(fragment_size);
    u64::try_from(bytes).unwrap_or(u64::MAX)
}

/// Decorate one already-listable entry while keeping capacity failures local.
fn decorate_capacity<F>(entry: &mut DriveEntry, errors: &mut Vec<PlatformError>, query: F)
where
    F: FnOnce(&std::path::Path) -> std::result::Result<(u64, u64), String>,
{
    match query(&entry.root) {
        Ok((total_bytes, available_bytes)) => {
            entry.total_bytes = Some(total_bytes);
            entry.available_bytes = Some(available_bytes);
        }
        Err(reason) => {
            entry.total_bytes = None;
            entry.available_bytes = None;
            errors.push(PlatformError::DriveSpaceUnavailable {
                root: entry.root.display().to_string(),
                reason,
            });
        }
    }
}

fn push_inspection_with_capacity<F>(
    snapshot: &mut DriveSnapshot,
    mut inspection: CandidateInspection,
    query: F,
) where
    F: FnOnce(&std::path::Path) -> std::result::Result<(u64, u64), String>,
{
    if let Some(entry) = inspection.entry.as_mut() {
        if entry.access == DriveAccess::Reachable {
            decorate_capacity(entry, &mut snapshot.errors, query);
        }
    }
    push_inspection(snapshot, inspection);
}

#[cfg(unix)]
fn unix_capacity(root: &std::path::Path) -> std::result::Result<(u64, u64), String> {
    use std::os::unix::ffi::OsStrExt;

    let root =
        std::ffi::CString::new(root.as_os_str().as_bytes()).map_err(|err| err.to_string())?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `root` is NUL-terminated and `stats` points to writable storage.
    // A zero return value means `statvfs` initialized the full output struct.
    let result = unsafe { libc::statvfs(root.as_ptr(), stats.as_mut_ptr()) };
    if result != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // SAFETY: `statvfs` returned success, so the output struct is initialized.
    let stats = unsafe { stats.assume_init() };
    let fragment_size = u128::from(stats.f_frsize);
    Ok((
        capacity_bytes(u128::from(stats.f_blocks), fragment_size),
        capacity_bytes(u128::from(stats.f_bavail), fragment_size),
    ))
}

/// Filesystem types omitted from ordinary locations.
///
/// Matches the common kernel virtual FS set (proc, sysfs, tmpfs, …) and FUSE
/// mounts that serve one application. Real disk and network mounts (ext4,
/// xfs, nfs, cifs, …) are kept.
#[cfg(any(target_os = "linux", test))]
fn is_linux_ordinary_drive_excluded_fs(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "proc"
            | "sysfs"
            | "tmpfs"
            | "devtmpfs"
            | "devpts"
            | "cgroup"
            | "cgroup2"
            | "securityfs"
            | "debugfs"
            | "tracefs"
            | "pstore"
            | "bpf"
            | "configfs"
            | "fusectl"
            | "mqueue"
            | "hugetlbfs"
            | "autofs"
            | "binfmt_misc"
            | "efivarfs"
            | "rpc_pipefs"
            | "nfsd"
            | "ramfs"
            | "none"
            | "fuse.portal"
            | "fuse.squashfuse"
            | "fuse.dwarfs"
    ) || fs_type
        .strip_prefix("fuse.")
        .and_then(|bundle| bundle.strip_suffix(".AppImage"))
        .is_some_and(|bundle| !bundle.is_empty())
}

/// Network filesystem types exposed by the Linux VFS (NFS / CIFS / SMB*).
#[cfg(any(target_os = "linux", test))]
fn is_linux_network_fs(fs_type: &str) -> bool {
    matches!(fs_type, "nfs" | "nfs4" | "cifs") || fs_type.starts_with("smb")
}

/// GVfs FUSE daemon (Cinnamon/Nemo `gio mount`). The share itself is a child
/// directory, not this mount point.
#[cfg(any(target_os = "linux", test))]
fn is_linux_gvfs_fuse(fs_type: &str) -> bool {
    matches!(fs_type, "fuse.gvfsd-fuse" | "fuse.gvfs-fuse-daemon")
}

/// GVfs SMB share directories under a `fuse.gvfsd-fuse` root.
///
/// Cinnamon mounts `smb://host/share` here as `smb-share:server=…,share=…`.
/// Those must be Network Locations so Open can skip a remount.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn gvfs_smb_share_label(name: &str) -> Option<String> {
    let fields = name.strip_prefix("smb-share:")?;
    let mut server = None;
    let mut share = None;
    for field in fields.split(',') {
        let Some((key, value)) = field.split_once('=') else {
            continue;
        };
        match key {
            "server" if !value.is_empty() => server = Some(value),
            "share" if !value.is_empty() => share = Some(value),
            _ => {}
        }
    }
    let server = server?;
    let share = share?;
    let server = server.strip_suffix('.').unwrap_or(server);
    Some(format!("{share} on {server}"))
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn gvfs_smb_share_entries(gvfs_root: &Path) -> Vec<DriveEntry> {
    let Ok(read) = std::fs::read_dir(gvfs_root) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child in read.flatten() {
        let name = child.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("smb-share:") {
            continue;
        }
        let root = child.path();
        if !root.is_dir() {
            continue;
        }
        entries.push(DriveEntry {
            root: root.clone(),
            label: gvfs_smb_share_label(name).unwrap_or_else(|| name.to_owned()),
            kind: VolumeKind::Network,
            media: MediaKind::Unknown,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
            smb_identity: SmbIdentity::from_gvfs_root(&root),
        });
    }
    entries
}

/// Mount points from `/proc/mounts` that are GVfs FUSE roots.
#[cfg(any(target_os = "linux", test))]
fn linux_gvfs_fuse_roots_from_proc_mounts(contents: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(_device) = fields.next() else {
            continue;
        };
        let Some(mount_raw) = fields.next() else {
            continue;
        };
        let Some(fs_type) = fields.next() else {
            continue;
        };
        if !is_linux_gvfs_fuse(fs_type) {
            continue;
        }
        let mount_point = unescape_proc_mounts_field(mount_raw);
        if !mount_point.is_empty() {
            roots.push(PathBuf::from(mount_point));
        }
    }
    roots
}

/// Whether `folder` is on a share that GVfs mounted. Reads only the mount table,
/// so a share that stopped answering cannot block the caller.
#[cfg(target_os = "linux")]
pub(crate) fn is_on_gvfs_share(folder: &Path) -> bool {
    std::fs::read_to_string("/proc/mounts").is_ok_and(|mounts| is_on_gvfs_share_in(&mounts, folder))
}

/// The GVfs folder itself only lists the shares, one folder for each.
#[cfg(any(target_os = "linux", test))]
fn is_on_gvfs_share_in(mounts: &str, folder: &Path) -> bool {
    linux_gvfs_fuse_roots_from_proc_mounts(mounts)
        .iter()
        .any(|root| folder != root && folder.starts_with(root))
}

/// Unescape `/proc/mounts` octal sequences (`\040` → space, `\011` → tab, …).
#[cfg(any(target_os = "linux", test))]
fn unescape_proc_mounts_field(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && (b'0'..=b'3').contains(&bytes[i + 1])
            && (b'0'..=b'7').contains(&bytes[i + 2])
            && (b'0'..=b'7').contains(&bytes[i + 3])
        {
            out.push(
                (bytes[i + 1] - b'0') * 64 + (bytes[i + 2] - b'0') * 8 + (bytes[i + 3] - b'0'),
            );
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Classify a Linux mount after pseudo-FS filtering.
///
/// `/` is always [`VolumeKind::System`] when present; network FS types are
/// [`VolumeKind::Network`]; everything else is [`VolumeKind::Local`].
#[cfg(any(target_os = "linux", test))]
fn classify_linux_mount(mount_point: &str, fs_type: &str) -> VolumeKind {
    if mount_point == "/" {
        VolumeKind::System
    } else if is_linux_network_fs(fs_type) {
        VolumeKind::Network
    } else {
        VolumeKind::Local
    }
}

/// Pure `/proc/mounts` parser: fixture-testable, no live `/proc` I/O.
///
/// Skips malformed lines and pseudo/ephemeral filesystems. Surviving mounts
/// become [`DriveEntry`] values (root = mount point, label = display path,
/// kind from [`classify_linux_mount`]). Duplicate mount points keep the first.
/// Sysfs facts are blank here; the Linux probe passes [`read_linux_block_media`].
#[cfg(test)]
fn linux_drives_from_proc_mounts(contents: &str) -> Vec<DriveEntry> {
    linux_drives_from_proc_mounts_with(contents, |_| LinuxBlockMedia {
        device_removable: None,
        parent_removable: None,
        on_usb: false,
    })
}

#[cfg(any(target_os = "linux", test))]
fn linux_drives_from_proc_mounts_with(
    contents: &str,
    mut block_media: impl FnMut(&str) -> LinuxBlockMedia,
) -> Vec<DriveEntry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Fields: device mount_point fs_type options dump pass (spaces in
        // paths are octal-escaped, so split_whitespace is correct).
        let mut fields = line.split_whitespace();
        let Some(device) = fields.next() else {
            continue;
        };
        let Some(mount_raw) = fields.next() else {
            continue;
        };
        let Some(fs_type) = fields.next() else {
            continue;
        };
        if is_linux_ordinary_drive_excluded_fs(fs_type) || is_linux_gvfs_fuse(fs_type) {
            continue;
        }

        let mount_point = unescape_proc_mounts_field(mount_raw);
        if mount_point.is_empty() || !seen.insert(mount_point.clone()) {
            continue;
        }

        let kind = classify_linux_mount(&mount_point, fs_type);
        let facts = block_media(device);
        let media = drive_media::media_for_volume(
            kind,
            classify_linux_media(LinuxMediaInput {
                mount_point: &mount_point,
                fs_type,
                device_removable: facts.device_removable,
                parent_removable: facts.parent_removable,
                on_usb: facts.on_usb,
            }),
        );
        let label = mount_point.clone();
        entries.push(DriveEntry {
            smb_identity: if fs_type == "cifs" || fs_type.starts_with("smb") {
                SmbIdentity::from_unc(&unescape_proc_mounts_field(device))
            } else {
                None
            },
            root: PathBuf::from(mount_point),
            label,
            kind,
            media,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
        });
    }

    entries
}

/// Pseudo / ephemeral filesystem types omitted from ordinary macOS locations.
#[cfg(any(target_os = "macos", test))]
fn is_macos_pseudo_fs(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "devfs" | "autofs" | "nullfs" | "fdesc" | "procfs" | "synthfs"
    )
}

/// Best-effort network filesystem types on macOS (NFS / SMB / AFP / WebDAV / …).
#[cfg(any(target_os = "macos", test))]
fn is_macos_network_fs(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "nfs" | "nfs4" | "smbfs" | "afpfs" | "webdav" | "cifs"
    ) || fs_type.starts_with("smb")
}

/// Classify a macOS mount after pseudo-FS filtering.
///
/// `/` is [`VolumeKind::System`]; known network fstypes are
/// [`VolumeKind::Network`]; everything else is [`VolumeKind::Local`].
#[cfg(any(target_os = "macos", test))]
fn classify_macos_mount(mount_point: &str, fs_type: &str) -> VolumeKind {
    if mount_point == "/" {
        VolumeKind::System
    } else if is_macos_network_fs(fs_type) {
        VolumeKind::Network
    } else {
        VolumeKind::Local
    }
}

/// Parse one `mount`(8) line: `device on mount_point (fstype, opts…)`.
#[cfg(any(target_os = "macos", test))]
fn parse_macos_mount_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let on_idx = line.find(" on ")?;
    let rest = &line[on_idx + 4..];
    let paren_idx = rest.rfind(" (")?;
    let mount_point = rest[..paren_idx].trim();
    if mount_point.is_empty() {
        return None;
    }
    let inside = rest[paren_idx + 2..].strip_suffix(')')?;
    let fs_type = inside.split(',').next()?.trim();
    if fs_type.is_empty() {
        return None;
    }
    Some((mount_point.to_string(), fs_type.to_string()))
}

/// Pure macOS `mount`(8) parser: fixture-testable, no live process I/O.
///
/// Skips malformed lines and pseudo/ephemeral filesystems. Surviving mounts
/// become [`DriveEntry`] values. Duplicate mount points keep the first.
#[cfg(any(target_os = "macos", test))]
fn macos_drives_from_mount_output(contents: &str) -> Vec<DriveEntry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for line in contents.lines() {
        let Some((mount_point, fs_type)) = parse_macos_mount_line(line) else {
            continue;
        };
        if is_macos_pseudo_fs(&fs_type) {
            continue;
        }
        if !seen.insert(mount_point.clone()) {
            continue;
        }
        let kind = classify_macos_mount(&mount_point, &fs_type);
        let media = drive_media::media_for_volume(
            kind,
            classify_macos_media(MacosMediaInput {
                mount_point: &mount_point,
                boot_volume: mount_point == "/",
                network: kind == VolumeKind::Network,
            }),
        );
        let label = mount_point.clone();
        entries.push(DriveEntry {
            root: PathBuf::from(mount_point),
            label,
            kind,
            media,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
            smb_identity: if fs_type == "cifs" || fs_type.starts_with("smb") {
                line.trim().split_once(" on ").and_then(|(source, _)| {
                    let source = source.strip_prefix("//")?;
                    let (authority, path) = source.split_once('/')?;
                    let host = authority.rsplit('@').next()?;
                    let share = decode_smb_component(path.split('/').next()?)?;
                    SmbIdentity::new(host, &share)
                })
            } else {
                None
            },
        });
    }

    entries
}

/// Probe `/` only — used on other Unix and as a degrade path when the
/// platform mount table cannot be read.
#[cfg(unix)]
fn probe_unix_root_only() -> DriveSnapshot {
    let mut snapshot = DriveSnapshot::default();
    push_inspection_with_capacity(&mut snapshot, unix_boot_root_inspection(), unix_capacity);
    snapshot
}

/// `/` synthesized when the mount table is missing. It is the boot volume.
#[cfg(unix)]
fn unix_boot_root_inspection() -> CandidateInspection {
    let mut inspection = inspect_candidate(PathBuf::from("/"), "/".to_string(), VolumeKind::System);
    if let Some(entry) = inspection.entry.as_mut() {
        entry.media = MediaKind::Fixed;
    }
    inspection
}

/// Ensure `/` is present in a Unix multi-mount snapshot when the path exists.
#[cfg(unix)]
fn ensure_unix_system_root(snapshot: &mut DriveSnapshot) {
    if snapshot.entries.iter().any(|e| e.root.as_os_str() == "/")
        || snapshot.errors.iter().any(|e| match e {
            PlatformError::DriveUnavailable { root, .. } => root == "/",
            _ => false,
        })
    {
        return;
    }
    let old_len = snapshot.entries.len();
    push_inspection_with_capacity(snapshot, unix_boot_root_inspection(), unix_capacity);
    if snapshot.entries.len() > old_len {
        if let Some(entry) = snapshot.entries.pop() {
            snapshot.entries.insert(0, entry);
        }
    }
}

/// Inspect parsed mount entries and build a snapshot.
#[cfg(unix)]
fn snapshot_from_parsed_mounts(parsed: Vec<DriveEntry>) -> DriveSnapshot {
    let mut snapshot = DriveSnapshot::default();
    for entry in parsed {
        let inspection = inspect_drive_entry(entry);
        push_inspection_with_capacity(&mut snapshot, inspection, unix_capacity);
    }
    ensure_unix_system_root(&mut snapshot);
    snapshot
}

/// Default [`DriveProbe`] on Unix.
///
/// On Linux, enumerates mounts from `/proc/mounts` (pseudo FS filtered;
/// nfs/cifs/smb* → [`VolumeKind::Network`]; `/` → [`VolumeKind::System`]).
/// On macOS, enumerates via `mount`(8) output with best-effort network
/// fstype classification. Each candidate still goes through
/// [`inspect_candidate`]. If the mount table cannot be read, degrades to
/// root-only. Other Unix stays root-only.
#[cfg(unix)]
#[derive(Debug, Default, Clone, Copy)]
struct UnixDriveProbe;

#[cfg(unix)]
impl DriveProbe for UnixDriveProbe {
    fn probe(&self) -> DriveSnapshot {
        #[cfg(target_os = "linux")]
        {
            match std::fs::read_to_string("/proc/mounts") {
                Ok(contents) => {
                    let mut entries = linux_drives_from_proc_mounts_with(&contents, |device| {
                        read_linux_block_media(std::path::Path::new("/sys/class/block"), device)
                    });
                    for gvfs_root in linux_gvfs_fuse_roots_from_proc_mounts(&contents) {
                        entries.extend(gvfs_smb_share_entries(&gvfs_root));
                    }
                    snapshot_from_parsed_mounts(entries)
                }
                Err(_) => probe_unix_root_only(),
            }
        }
        #[cfg(target_os = "macos")]
        {
            match std::process::Command::new("mount").output() {
                Ok(output) if output.status.success() => {
                    let contents = String::from_utf8_lossy(&output.stdout);
                    snapshot_from_parsed_mounts(macos_drives_from_mount_output(&contents))
                }
                _ => probe_unix_root_only(),
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            probe_unix_root_only()
        }
    }

    fn probe_local_capacity(&self, root: &Path) -> Option<(u64, u64)> {
        unix_capacity(root).ok()
    }

    fn probe_storage_tier(&self, root: &Path) -> StorageTier {
        #[cfg(target_os = "linux")]
        {
            let Ok(contents) = std::fs::read_to_string("/proc/mounts") else {
                return StorageTier::Unknown;
            };
            linux_storage_tier_from_proc_mounts(
                &contents,
                root,
                std::path::Path::new("/sys/class/block"),
            )
        }
        #[cfg(target_os = "macos")]
        {
            let Ok(output) = std::process::Command::new("mount").output() else {
                return StorageTier::Unknown;
            };
            if !output.status.success() {
                return StorageTier::Unknown;
            }
            let contents = String::from_utf8_lossy(&output.stdout);
            macos_storage_tier_from_mount_output(&contents, root, cfg!(target_arch = "aarch64"))
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = root;
            StorageTier::Unknown
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn linux_storage_tier_from_proc_mounts(
    contents: &str,
    path: &Path,
    sysfs_block_root: &Path,
) -> StorageTier {
    let mut best: Option<(String, String, String)> = None;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let (Some(device), Some(mount_raw), Some(fs_type)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if is_linux_ordinary_drive_excluded_fs(fs_type) {
            continue;
        }
        let mount_point = unescape_proc_mounts_field(mount_raw);
        let mount_path = Path::new(&mount_point);
        if !path.starts_with(mount_path) {
            continue;
        }
        let better = best
            .as_ref()
            .is_none_or(|(_, existing, _)| mount_point.len() >= existing.len());
        if better {
            best = Some((device.to_owned(), mount_point, fs_type.to_owned()));
        }
    }
    let Some((device, mount_point, fs_type)) = best else {
        return StorageTier::Unknown;
    };
    let media = read_linux_block_media(sysfs_block_root, &device);
    let rotational = read_linux_rotational_flag(sysfs_block_root, &device);
    classify_linux_storage(&mount_point, &fs_type, &device, media, rotational)
}

#[cfg(any(target_os = "macos", test))]
fn macos_storage_tier_from_mount_output(
    contents: &str,
    path: &Path,
    apple_silicon: bool,
) -> StorageTier {
    let mut best: Option<(String, String)> = None;
    for line in contents.lines() {
        let Some((mount_point, fs_type)) = parse_macos_mount_line(line) else {
            continue;
        };
        if is_macos_pseudo_fs(&fs_type) {
            continue;
        }
        let mount_path = Path::new(&mount_point);
        if !path.starts_with(mount_path) {
            continue;
        }
        let better = best
            .as_ref()
            .is_none_or(|(existing, _)| mount_point.len() >= existing.len());
        if better {
            best = Some((mount_point, fs_type));
        }
    }
    let Some((mount_point, fs_type)) = best else {
        return StorageTier::Unknown;
    };
    let kind = classify_macos_mount(&mount_point, &fs_type);
    classify_macos_storage(
        &mount_point,
        mount_point == "/",
        kind == VolumeKind::Network,
        apple_silicon,
    )
}

/// Raw outputs from `GetDiskFreeSpaceExW`, kept separate so their mapping is
/// fixture-testable on non-Windows hosts.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy)]
struct WindowsSpaceValues {
    available_to_caller: u64,
    total: u64,
    total_free: u64,
}

#[cfg(any(windows, test))]
fn windows_capacity_from_values(values: WindowsSpaceValues) -> (u64, u64) {
    (values.total, values.available_to_caller)
}

/// One Windows volume candidate for the pure classifier / fixture builder.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
struct WindowsProbeRow<'a> {
    root: &'a str,
    label: &'a str,
    drive_type: u32,
}

/// True when `root` looks like a UNC path (`\\server\share` or `//server/share`).
fn is_windows_unc_root(root: &str) -> bool {
    let bytes = root.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    let unc = (bytes[0] == b'\\' && bytes[1] == b'\\') || (bytes[0] == b'/' && bytes[1] == b'/');
    if !unc {
        return false;
    }
    // Require at least \\server\share (server + separator + share).
    let rest = &root[2..];
    let Some(sep) = rest.find(['\\', '/']) else {
        return false;
    };
    sep > 0 && sep + 1 < rest.len()
}

/// Classify a Windows volume candidate.
///
/// Returns `None` for unassigned letters (`DRIVE_NO_ROOT_DIR`). UNC roots and
/// `DRIVE_REMOTE` map to [`VolumeKind::Network`]; `%SystemDrive%` to
/// [`VolumeKind::System`]; everything else present to [`VolumeKind::Local`].
fn classify_windows_volume(
    root: &str,
    system_drive: Option<&str>,
    drive_type: u32,
) -> Option<VolumeKind> {
    if is_windows_unc_root(root) {
        return Some(VolumeKind::Network);
    }
    if drive_type == WINDOWS_DRIVE_NO_ROOT_DIR {
        return None;
    }
    let label = root.trim_end_matches(['\\', '/']);
    if system_drive.is_some_and(|sys| sys.eq_ignore_ascii_case(label)) {
        return Some(VolumeKind::System);
    }
    if drive_type == WINDOWS_DRIVE_REMOTE {
        Some(VolumeKind::Network)
    } else {
        Some(VolumeKind::Local)
    }
}

/// Pure Windows classifier over probe rows: fixture-testable, no Win32 I/O.
#[cfg(test)]
fn windows_drives_from_probe_rows(
    rows: &[WindowsProbeRow<'_>],
    system_drive: Option<&str>,
) -> Vec<DriveEntry> {
    let mut entries = Vec::new();
    for row in rows {
        let Some(kind) = classify_windows_volume(row.root, system_drive, row.drive_type) else {
            continue;
        };
        let media = drive_media::media_for_volume(
            kind,
            classify_windows_media(WindowsMediaInput {
                drive_type: row.drive_type,
                bus_type: None,
            }),
        );
        entries.push(DriveEntry {
            root: PathBuf::from(row.root),
            label: row.label.to_string(),
            kind,
            media,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
            smb_identity: SmbIdentity::from_unc(row.root),
        });
    }
    entries
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(lp_root_path_name: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        lp_directory_name: *const u16,
        lp_free_bytes_available_to_caller: *mut u64,
        lp_total_number_of_bytes: *mut u64,
        lp_total_number_of_free_bytes: *mut u64,
    ) -> i32;
    fn CreateFileW(
        lp_file_name: *const u16,
        dw_desired_access: u32,
        dw_share_mode: u32,
        lp_security_attributes: *mut std::ffi::c_void,
        dw_creation_disposition: u32,
        dw_flags_and_attributes: u32,
        h_template_file: *mut std::ffi::c_void,
    ) -> *mut std::ffi::c_void;
    fn DeviceIoControl(
        h_device: *mut std::ffi::c_void,
        dw_io_control_code: u32,
        lp_in_buffer: *const std::ffi::c_void,
        n_in_buffer_size: u32,
        lp_out_buffer: *mut std::ffi::c_void,
        n_out_buffer_size: u32,
        lp_bytes_returned: *mut u32,
        lp_overlapped: *mut std::ffi::c_void,
    ) -> i32;
    fn CloseHandle(h_object: *mut std::ffi::c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "mpr")]
extern "system" {
    fn WNetGetConnectionW(local_name: *const u16, remote_name: *mut u16, length: *mut u32) -> u32;
}

/// Query the OS mapping once during drive enumeration. A failed or oversized
/// mapping leaves identity unknown; the drive remains browsable by its root.
#[cfg(windows)]
fn windows_smb_identity(root: &str) -> Option<SmbIdentity> {
    if let Some(identity) = SmbIdentity::from_unc(root) {
        return Some(identity);
    }
    let local: Vec<u16> = root
        .trim_end_matches(['\\', '/'])
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut remote = vec![0u16; 32_768];
    let mut length = remote.len() as u32;
    // SAFETY: local is NUL-terminated, remote has length writable u16 slots,
    // and the API receives that capacity through a valid in/out pointer.
    let result = unsafe { WNetGetConnectionW(local.as_ptr(), remote.as_mut_ptr(), &mut length) };
    if result != 0 {
        return None;
    }
    let end = remote.iter().position(|unit| *unit == 0)?;
    SmbIdentity::from_unc(&String::from_utf16(&remote[..end]).ok()?)
}

#[cfg(windows)]
pub(crate) fn windows_drive_type(root: &str) -> u32 {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = std::ffi::OsStr::new(root)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is a NUL-terminated root path; GetDriveTypeW only reads it.
    unsafe { GetDriveTypeW(wide.as_ptr()) }
}

#[cfg(windows)]
fn windows_capacity(root: &std::path::Path) -> std::result::Result<(u64, u64), String> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = root
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut values = WindowsSpaceValues {
        available_to_caller: 0,
        total: 0,
        total_free: 0,
    };
    // SAFETY: `wide` is a NUL-terminated path and all three outputs point to
    // valid writable `u64` storage for the duration of the call.
    let result = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut values.available_to_caller,
            &mut values.total,
            &mut values.total_free,
        )
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(windows_capacity_from_values(values))
}

#[cfg(windows)]
const FILE_SHARE_READ_WRITE: u32 = 0x1 | 0x2;
#[cfg(windows)]
const OPEN_EXISTING: u32 = 3;

#[cfg(windows)]
struct CloseOnDrop(*mut std::ffi::c_void);

#[cfg(windows)]
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        let invalid = usize::MAX as *mut std::ffi::c_void;
        if !self.0.is_null() && self.0 != invalid {
            // SAFETY: the pointer is a live kernel handle this guard owns.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Bus type and seek-penalty flag for a fixed drive, or `(None, None)` when
/// the storage query cannot run.
///
/// Opens `\\.\X:` with zero access rights, queries `StorageDeviceProperty` and
/// `StorageDeviceSeekPenaltyProperty`, and closes the handle on every path.
#[cfg(windows)]
fn windows_storage_properties(root: &str) -> (Option<u32>, Option<bool>) {
    let Some(path) = windows_volume_device_path(root) else {
        return (None, None);
    };
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated. Zero access and shared read/write match
    // a query-only open; the returned handle is owned by `CloseOnDrop`.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    let invalid = usize::MAX as *mut std::ffi::c_void;
    if handle.is_null() || handle == invalid {
        return (None, None);
    }
    let _close = CloseOnDrop(handle);
    // `STORAGE_PROPERTY_QUERY` (ntddstor.h): PropertyId, QueryType =
    // PropertyStandardQuery (0), AdditionalParameters[1]. Its size is 12 bytes
    // with padding; an 8-byte input fails with ERROR_BAD_LENGTH, so the struct
    // is passed whole.
    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 4],
    }
    // A descriptor larger than this is not a real device; refuse rather
    // than allocate whatever a driver claims.
    const MAX_DESCRIPTOR_BYTES: usize = 64 * 1024;
    let query_into = |property_id: u32, output: &mut [u8]| -> Option<usize> {
        let query = StoragePropertyQuery {
            property_id,
            query_type: 0,
            additional_parameters: [0; 4],
        };
        let mut returned = 0u32;
        // SAFETY: `handle` is open, `query` is a live `STORAGE_PROPERTY_QUERY`
        // whose full size is passed, and `output` is writable for the length
        // passed. Overlapped is null, so the call returns only after the
        // driver finishes or fails; it leaves no pending write into `output`.
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                std::ptr::from_ref(&query).cast(),
                std::mem::size_of::<StoragePropertyQuery>() as u32,
                output.as_mut_ptr().cast(),
                u32::try_from(output.len()).ok()?,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return None;
        }
        let len = usize::try_from(returned).ok()?;
        (len <= output.len()).then_some(len)
    };
    let bus_type = (|| {
        // First read the `STORAGE_DESCRIPTOR_HEADER` (Version, Size) to learn the
        // descriptor's full size, then query again with a buffer that holds it.
        let mut header = [0u8; 8];
        let header_len = query_into(0, &mut header)?;
        if header_len < header.len() {
            return None;
        }
        let size = usize::try_from(u32::from_le_bytes([
            header[4], header[5], header[6], header[7],
        ]))
        .ok()?
        .clamp(header.len(), MAX_DESCRIPTOR_BYTES);
        let mut output = vec![0u8; size];
        let len = query_into(0, &mut output)?;
        bus_type_from_storage_descriptor(&output[..len])
    })();
    let seek_penalty = (|| {
        let mut output = [0u8; 16];
        let len = query_into(STORAGE_PROPERTY_DEVICE_SEEK_PENALTY, &mut output)?;
        seek_penalty_from_descriptor(&output[..len])
    })();
    (bus_type, seek_penalty)
}

/// Bus type for a fixed drive, or `None` when the storage query cannot run.
#[cfg(windows)]
fn windows_storage_bus_type(root: &str) -> Option<u32> {
    windows_storage_properties(root).0
}

/// Default [`DriveProbe`] on Windows: probes drive roots `A:` through `Z:`
/// once per [`DriveCache::read`] / [`DriveCache::refresh`] call (never per
/// read the cache serves). `%SystemDrive%` is [`VolumeKind::System`];
/// `GetDriveTypeW` `DRIVE_REMOTE` (mapped network) letters are
/// [`VolumeKind::Network`]; other present letters are [`VolumeKind::Local`].
/// UNC-shaped roots classify as Network via [`classify_windows_volume`].
///
/// Each letter is routed through [`inspect_candidate`]'s `fs::metadata`
/// check rather than a bare `Path::exists()`: an unassigned letter
/// (`NotFound`) is skipped as before, but a letter that's assigned yet
/// unqueryable (permission denied, a disconnected mapped network drive, …)
/// now reports [`PlatformError::DriveUnavailable`] instead of being
/// indistinguishable from "unassigned".
#[cfg(windows)]
#[derive(Debug, Default, Clone, Copy)]
struct WindowsDriveProbe;

#[cfg(windows)]
impl DriveProbe for WindowsDriveProbe {
    fn probe(&self) -> DriveSnapshot {
        let system_drive = std::env::var("SystemDrive").ok();
        let mut snapshot = DriveSnapshot::default();
        for letter in b'A'..=b'Z' {
            let letter = letter as char;
            let drive_root = format!("{letter}:\\");
            let label = format!("{letter}:");
            let drive_type = windows_drive_type(&drive_root);
            let Some(kind) =
                classify_windows_volume(&drive_root, system_drive.as_deref(), drive_type)
            else {
                continue;
            };
            let bus_type = if drive_type == WINDOWS_DRIVE_FIXED {
                windows_storage_bus_type(&drive_root)
            } else {
                None
            };
            let media = drive_media::media_for_volume(
                kind,
                classify_windows_media(WindowsMediaInput {
                    drive_type,
                    bus_type,
                }),
            );
            let mut inspection = inspect_candidate(PathBuf::from(&drive_root), label, kind);
            if let Some(entry) = inspection.entry.as_mut() {
                entry.media = media;
                if kind == VolumeKind::Network {
                    entry.smb_identity = windows_smb_identity(&drive_root);
                }
            }
            push_inspection_with_capacity(&mut snapshot, inspection, windows_capacity);
        }
        snapshot
    }

    fn probe_local_capacity(&self, root: &Path) -> Option<(u64, u64)> {
        windows_capacity(root).ok()
    }

    fn probe_storage_tier(&self, root: &Path) -> StorageTier {
        if let Some(raw) = root.to_str() {
            if is_windows_unc_root(raw) || raw.starts_with(r"\\?\UNC\") {
                return StorageTier::Network;
            }
        }
        let Some(drive_root) = windows_drive_root_from_path(root) else {
            return StorageTier::Unknown;
        };
        let drive_type = windows_drive_type(&drive_root);
        let (bus_type, seeks_penalty) = if drive_type == WINDOWS_DRIVE_FIXED {
            windows_storage_properties(&drive_root)
        } else {
            (None, None)
        };
        classify_windows_storage(drive_type, bus_type, seeks_penalty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};

    fn sample_entry(root: &str, kind: VolumeKind) -> DriveEntry {
        DriveEntry {
            root: PathBuf::from(root),
            label: root.to_string(),
            kind,
            media: MediaKind::Unknown,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
            smb_identity: None,
        }
    }

    #[test]
    fn deterministic_network_access_failure_retains_entry_error_and_sibling() {
        let healthy = sample_entry("/mnt/healthy", VolumeKind::Network);
        let unavailable = sample_entry("/mnt/offline", VolumeKind::Network);
        let expected_error = PlatformError::DriveUnavailable {
            root: unavailable.root.display().to_string(),
            reason: "fixture access denied".to_owned(),
        };

        let healthy_inspection = inspect_candidate_with(healthy.clone(), |_| Ok(()));
        let failed_inspection = inspect_candidate_with(unavailable.clone(), |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "fixture access denied",
            ))
        });
        let mut snapshot = DriveSnapshot::default();
        push_inspection(&mut snapshot, healthy_inspection);
        push_inspection(&mut snapshot, failed_inspection);

        assert_eq!(snapshot.entries.len(), 2, "failed network row was dropped");
        let retained = snapshot
            .entries
            .iter()
            .find(|entry| entry.root == unavailable.root)
            .expect("unavailable network row must remain in the snapshot");
        assert_eq!(retained.access, DriveAccess::Unavailable);
        assert_eq!(retained.total_bytes, None);
        assert_eq!(retained.available_bytes, None);
        assert_eq!(snapshot.errors, vec![expected_error]);

        let sibling = snapshot
            .entries
            .iter()
            .find(|entry| entry.root == healthy.root)
            .expect("healthy sibling must remain in the snapshot");
        assert_eq!(sibling.access, DriveAccess::Reachable);
    }

    #[test]
    fn inconclusive_network_access_failure_retains_unknown_entry() {
        let candidate = sample_entry("/mnt/transient", VolumeKind::Network);
        let inspection = inspect_candidate_with(candidate.clone(), |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "fixture interrupted",
            ))
        });
        let mut snapshot = DriveSnapshot::default();
        push_inspection(&mut snapshot, inspection);

        let retained = snapshot
            .entries
            .first()
            .expect("inconclusive network row must remain visible");
        assert_eq!(retained.root, candidate.root);
        assert_eq!(retained.access, DriveAccess::Unknown);
        assert_eq!(retained.total_bytes, None);
        assert_eq!(retained.available_bytes, None);
        assert!(matches!(
            snapshot.errors.as_slice(),
            [PlatformError::DriveInspectionInconclusive { root, reason }]
                if root == &candidate.root.display().to_string()
                    && reason == "fixture interrupted"
        ));
    }

    #[test]
    fn network_not_found_is_unavailable_while_local_not_found_disappears() {
        let network = sample_entry("/mnt/disconnected", VolumeKind::Network);
        let local = sample_entry("Q:\\", VolumeKind::Local);
        let not_found = |_: &Path| {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "fixture root missing",
            ))
        };

        let network_inspection = inspect_candidate_with(network.clone(), not_found);
        let local_inspection = inspect_candidate_with(local, not_found);
        let mut snapshot = DriveSnapshot::default();
        push_inspection(&mut snapshot, network_inspection);
        push_inspection(&mut snapshot, local_inspection);

        assert_eq!(snapshot.entries.len(), 1);
        let retained = &snapshot.entries[0];
        assert_eq!(retained.root, network.root);
        assert_eq!(retained.access, DriveAccess::Unavailable);
        assert_eq!(retained.total_bytes, None);
        assert_eq!(retained.available_bytes, None);
        assert!(matches!(
            snapshot.errors.as_slice(),
            [PlatformError::DriveUnavailable { root, reason }]
                if root == &network.root.display().to_string()
                    && reason == "fixture root missing"
        ));
    }

    /// Counting fake: the injectable seam the design calls for. Records how
    /// many times `probe` actually ran, via a shared counter the test keeps
    /// a handle to after the fake is moved into the cache.
    struct CountingProbe {
        calls: Arc<AtomicUsize>,
        snapshot: DriveSnapshot,
    }

    impl DriveProbe for CountingProbe {
        fn probe(&self) -> DriveSnapshot {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.snapshot.clone()
        }
    }

    #[test]
    fn cache_only_read_stays_immediate_while_shared_handle_probes() {
        struct GatedProbe {
            entered: mpsc::Sender<()>,
            release: Mutex<mpsc::Receiver<()>>,
            snapshot: DriveSnapshot,
        }

        impl DriveProbe for GatedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.entered.send(()).expect("test should await probe");
                self.release
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .recv()
                    .expect("test should release probe");
                self.snapshot.clone()
            }
        }

        let fixture_snapshot = DriveSnapshot {
            entries: vec![sample_entry("/mnt/data", VolumeKind::Local)],
            errors: Vec::new(),
        };
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let cache = DriveCache::new(Box::new(GatedProbe {
            entered: entered_tx,
            release: Mutex::new(release_rx),
            snapshot: fixture_snapshot.clone(),
        }));
        let probing_cache = cache.clone();
        let probe_thread = std::thread::spawn(move || probing_cache.read());

        entered_rx.recv().expect("probe should reach its gate");
        let snapshot_lock = cache.inner.cached.try_lock();
        assert!(
            snapshot_lock.is_ok(),
            "a blocked probe must not hold the snapshot lock"
        );
        drop(snapshot_lock);
        assert_eq!(cache.read_cached(), None);

        release_tx.send(()).expect("probe should still be waiting");
        let probed = probe_thread.join().expect("probe thread should finish");
        assert_eq!(probed, fixture_snapshot);
        assert_eq!(cache.read_cached(), Some(fixture_snapshot));
    }

    #[test]
    fn concurrent_first_reads_publish_fixture_from_exactly_one_probe() {
        struct GatedCountingProbe {
            calls: Arc<AtomicUsize>,
            first_entered: mpsc::Sender<()>,
            release_first: Mutex<mpsc::Receiver<()>>,
            snapshot: DriveSnapshot,
        }

        impl DriveProbe for GatedCountingProbe {
            fn probe(&self) -> DriveSnapshot {
                let call_index = self.calls.fetch_add(1, Ordering::SeqCst);
                if call_index == 0 {
                    self.first_entered
                        .send(())
                        .expect("test should await the first probe");
                    self.release_first
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .recv()
                        .expect("test should release the first probe");
                }
                self.snapshot.clone()
            }
        }

        let fixture_snapshot = DriveSnapshot {
            entries: vec![DriveEntry {
                root: PathBuf::from("/mnt/archive"),
                label: "archive".to_string(),
                kind: VolumeKind::Network,
                media: MediaKind::Unknown,
                access: DriveAccess::Reachable,
                total_bytes: Some(32 * 1024),
                available_bytes: Some(11 * 1024),
                smb_identity: None,
            }],
            errors: vec![PlatformError::DriveSpaceUnavailable {
                root: "/mnt/offline".to_string(),
                reason: "fixture unavailable".to_string(),
            }],
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let (first_entered_tx, first_entered_rx) = mpsc::channel();
        let (release_first_tx, release_first_rx) = mpsc::channel();
        let cache = DriveCache::new(Box::new(GatedCountingProbe {
            calls: Arc::clone(&calls),
            first_entered: first_entered_tx,
            release_first: Mutex::new(release_first_rx),
            snapshot: fixture_snapshot.clone(),
        }));

        let first_cache = cache.clone();
        let first_reader = std::thread::spawn(move || first_cache.read());
        first_entered_rx
            .recv()
            .expect("first reader should park inside the probe");

        let (second_missed_tx, second_missed_rx) = mpsc::channel();
        let second_cache = cache.clone();
        let second_reader = std::thread::spawn(move || {
            second_cache.read_after_initial_cache_miss(|| {
                second_missed_tx
                    .send(())
                    .expect("test should await the second cache miss");
            })
        });
        second_missed_rx
            .recv()
            .expect("second reader should miss the cache before the first probe is released");

        release_first_tx
            .send(())
            .expect("first probe should still be waiting");
        let first_snapshot = first_reader.join().expect("first reader should finish");
        let second_snapshot = second_reader.join().expect("second reader should finish");

        assert_eq!(first_snapshot, fixture_snapshot);
        assert_eq!(second_snapshot, fixture_snapshot);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "concurrent first reads must share exactly one native probe"
        );
    }

    /// Task 1.1: volume kind distinguishes system, local, and network.
    /// `Local` replaces the former catch-all; `Network` is a distinct variant
    /// (OS probes classify network mounts in tasks 1.2–1.4).
    #[test]
    fn volume_kind_distinguishes_system_local_and_network() {
        assert_ne!(VolumeKind::System, VolumeKind::Local);
        assert_ne!(VolumeKind::System, VolumeKind::Network);
        assert_ne!(VolumeKind::Local, VolumeKind::Network);

        let local = sample_entry("/mnt/data", VolumeKind::Local);
        assert_eq!(local.kind, VolumeKind::Local);

        let network = sample_entry("/mnt/nas", VolumeKind::Network);
        assert_eq!(network.kind, VolumeKind::Network);
        assert_ne!(local.kind, network.kind);
    }

    #[test]
    fn drive_entry_carries_paired_optional_capacity() {
        let known = DriveEntry {
            root: PathBuf::from("/mnt/data"),
            label: "data".to_string(),
            kind: VolumeKind::Local,
            media: MediaKind::Unknown,
            access: DriveAccess::Reachable,
            total_bytes: Some(8 * 1024),
            available_bytes: Some(3 * 1024),
            smb_identity: None,
        };
        assert_eq!(known.total_bytes, Some(8 * 1024));
        assert_eq!(known.available_bytes, Some(3 * 1024));

        let unknown = DriveEntry {
            root: PathBuf::from("/mnt/unknown"),
            label: "unknown".to_string(),
            kind: VolumeKind::Network,
            media: MediaKind::Unknown,
            access: DriveAccess::Unknown,
            total_bytes: None,
            available_bytes: None,
            smb_identity: None,
        };
        assert_eq!(unknown.total_bytes, None);
        assert_eq!(unknown.available_bytes, None);
    }

    #[test]
    fn capacity_bytes_saturates_when_block_product_exceeds_u64() {
        let blocks = u128::from(u64::MAX) + 1;
        let fragment_size = 2_u128;
        assert_eq!(
            capacity_bytes(blocks, fragment_size),
            u64::MAX,
            "an oversized native value must saturate instead of wrapping"
        );

        let small_blocks = 7_u128;
        let small_fragment_size = 4096_u128;
        let expected =
            u64::try_from(small_blocks * small_fragment_size).expect("fixture product fits u64");
        assert_eq!(capacity_bytes(small_blocks, small_fragment_size), expected);
    }

    #[cfg(unix)]
    #[test]
    fn unix_native_capacity_query_reports_root() {
        let (total, available) = unix_capacity(Path::new("/"))
            .expect("statvfs should report capacity for the system root");
        assert!(total > 0, "the system root should have non-zero capacity");
        assert!(
            available <= total,
            "caller-available bytes should not exceed total bytes"
        );
    }

    #[test]
    fn capacity_failure_keeps_entry_and_successful_sibling() {
        let mut entries = [
            sample_entry("/mnt/good", VolumeKind::Local),
            sample_entry("/mnt/stale", VolumeKind::Network),
        ];
        let fixture_total = 24_u64 * 1024;
        let fixture_available = 9_u64 * 1024;
        let mut errors = Vec::new();

        decorate_capacity(&mut entries[0], &mut errors, |_| {
            Ok((fixture_total, fixture_available))
        });
        decorate_capacity(&mut entries[1], &mut errors, |_| {
            Err("stale file handle".to_string())
        });

        assert_eq!(entries.len(), 2, "capacity failure must not remove a drive");
        assert_eq!(entries[0].total_bytes, Some(fixture_total));
        assert_eq!(entries[0].available_bytes, Some(fixture_available));
        assert_eq!(entries[1].total_bytes, None);
        assert_eq!(entries[1].available_bytes, None);
        assert_eq!(
            errors,
            vec![PlatformError::DriveSpaceUnavailable {
                root: "/mnt/stale".to_string(),
                reason: "stale file handle".to_string(),
            }]
        );
    }

    #[cfg(windows)]
    #[test]
    fn drive_media_windows_bus_query_reads_the_system_drive_bus() {
        // Group-2 review: an 8-byte query failed every call and this test
        // still passed. The system drive is a real fixed disk, so the query
        // must answer with a bus type (any STORAGE_BUS_TYPE value).
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        let root = format!("{system}\\");
        let first = windows_storage_bus_type(&root);
        assert!(
            first.is_some(),
            "IOCTL_STORAGE_QUERY_PROPERTY must report a bus for {root}"
        );
        assert_eq!(first, windows_storage_bus_type(&root));
        assert!(first.is_some_and(|bus| bus < 0x80));
    }

    #[test]
    fn windows_capacity_fixture_uses_caller_available_bytes() {
        let values = WindowsSpaceValues {
            available_to_caller: 5 * 1024,
            total: 20 * 1024,
            total_free: 8 * 1024,
        };
        let mut entry = sample_entry(r"C:\", VolumeKind::System);
        let mut errors = Vec::new();

        decorate_capacity(&mut entry, &mut errors, |_| {
            Ok(windows_capacity_from_values(values))
        });

        assert_eq!(entry.total_bytes, Some(values.total));
        assert_eq!(
            entry.available_bytes,
            Some(values.available_to_caller),
            "capacity must expose free bytes available to this caller"
        );
        assert_ne!(entry.available_bytes, Some(values.total_free));
        assert!(errors.is_empty());
    }

    /// Task 1.5: repeated reads must not re-probe, and an explicit refresh
    /// must probe again exactly once. This is what would have caught the
    /// real Windows defect (`A:`..`Z:` `Path::exists()` on every call) —
    /// asserting the probe *count*, never wall-clock, per this project's
    /// regression-guard policy. Snapshot includes a Network entry so the
    /// post-1.1 kind set also survives the cache round-trip.
    #[test]
    fn cache_probes_once_across_repeated_reads_then_again_after_refresh() {
        let calls = Arc::new(AtomicUsize::new(0));
        let probe = CountingProbe {
            calls: Arc::clone(&calls),
            snapshot: DriveSnapshot {
                entries: vec![
                    sample_entry("/", VolumeKind::System),
                    sample_entry("/mnt/nas", VolumeKind::Network),
                ],
                errors: Vec::new(),
            },
        };
        let cache = DriveCache::new(Box::new(probe));

        for _ in 0..5 {
            let snapshot = cache.read();
            assert_eq!(snapshot.entries.len(), 2);
            assert_eq!(snapshot.entries[1].kind, VolumeKind::Network);
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "repeated reads without refresh must probe exactly once"
        );

        let refreshed = cache.refresh();
        assert_eq!(refreshed.entries.len(), 2);
        assert_eq!(refreshed.entries[1].kind, VolumeKind::Network);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "an explicit refresh must probe again"
        );

        for _ in 0..5 {
            cache.read();
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "reads after refresh must reuse the new cache, not re-probe"
        );
    }

    /// Task 1.5: refresh must observe a changed drive set, not just re-run
    /// the probe and discard the result.
    #[test]
    fn refresh_observes_a_changed_drive_set() {
        struct SwappingProbe {
            calls: AtomicUsize,
        }

        impl DriveProbe for SwappingProbe {
            fn probe(&self) -> DriveSnapshot {
                let n = self.calls.fetch_add(1, Ordering::SeqCst);
                let entries = if n == 0 {
                    vec![sample_entry("/", VolumeKind::System)]
                } else {
                    vec![
                        sample_entry("/", VolumeKind::System),
                        sample_entry("/mnt/usb", VolumeKind::Local),
                        sample_entry("/mnt/nas", VolumeKind::Network),
                    ]
                };
                DriveSnapshot {
                    entries,
                    errors: Vec::new(),
                }
            }
        }

        let cache = DriveCache::new(Box::new(SwappingProbe {
            calls: AtomicUsize::new(0),
        }));

        let before = cache.read();
        assert_eq!(before.entries.len(), 1);

        let after = cache.refresh();
        assert_eq!(after.entries.len(), 3);
        assert!(after
            .entries
            .iter()
            .any(|e| e.root == Path::new("/mnt/usb")));
        assert!(after
            .entries
            .iter()
            .any(|e| e.root == Path::new("/mnt/nas") && e.kind == VolumeKind::Network));

        // Reading again must keep serving the refreshed set, not the stale one.
        let still_after = cache.read();
        assert_eq!(still_after.entries.len(), 3);
    }

    /// Task 1.5: one candidate failing to enumerate must not discard the
    /// entries that did enumerate successfully (including Network), and the
    /// failure must be a typed error, not a panic. The seam makes this
    /// deterministic on every OS instead of depending on a real unreadable
    /// mount. Refresh must also preserve the partial snapshot, not drop errors.
    #[test]
    fn one_failed_candidate_does_not_discard_successful_entries() {
        struct FixedProbe(DriveSnapshot);

        impl DriveProbe for FixedProbe {
            fn probe(&self) -> DriveSnapshot {
                self.0.clone()
            }
        }

        let snapshot = DriveSnapshot {
            entries: vec![
                sample_entry("/", VolumeKind::System),
                sample_entry("/mnt/good", VolumeKind::Local),
                sample_entry("/mnt/nas", VolumeKind::Network),
            ],
            errors: vec![PlatformError::DriveUnavailable {
                root: "/mnt/broken".to_string(),
                reason: "permission denied".to_string(),
            }],
        };

        let cache = DriveCache::new(Box::new(FixedProbe(snapshot)));
        let result = cache.read();

        assert_eq!(
            result.entries.len(),
            3,
            "successful entries (incl. Network) must survive a sibling failure"
        );
        assert!(result
            .entries
            .iter()
            .any(|e| e.root == Path::new("/mnt/nas") && e.kind == VolumeKind::Network));
        assert_eq!(result.errors.len(), 1);
        match &result.errors[0] {
            PlatformError::DriveUnavailable { root, reason } => {
                assert_eq!(root, "/mnt/broken");
                assert_eq!(reason, "permission denied");
            }
            other => panic!("expected DriveUnavailable, got {other:?}"),
        }

        let refreshed = cache.refresh();
        assert_eq!(refreshed.entries.len(), 3);
        assert_eq!(refreshed.errors.len(), 1);
    }

    /// `inspect_candidate` is the unit both native probes route through.
    /// A genuinely absent candidate (`NotFound`) must be silent absence —
    /// `None` — never an error and never a fabricated entry.
    #[test]
    fn inspect_candidate_treats_not_found_as_silent_absence() {
        let missing = PathBuf::from("/definitely/does/not/exist/quickthorn-platform-test-fixture");
        let outcome = inspect_candidate(missing, "missing".to_string(), VolumeKind::Local);
        assert!(
            outcome.entry.is_none() && outcome.error.is_none(),
            "a genuinely absent candidate must not be reported at all, success or error"
        );
    }

    /// `inspect_candidate` must report a real, queryable path as a real
    /// entry — the counterpart to the not-found and unreadable cases below,
    /// so all three outcomes are exercised directly against the unit.
    #[test]
    fn inspect_candidate_reports_success_for_a_real_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outcome = inspect_candidate(
            dir.path().to_path_buf(),
            "sample".to_string(),
            VolumeKind::Local,
        );
        match (outcome.entry, outcome.error) {
            (Some(entry), None) => {
                assert_eq!(entry.root, dir.path());
                assert_eq!(entry.kind, VolumeKind::Local);
                assert_eq!(entry.access, DriveAccess::Reachable);
            }
            other => panic!("expected a reachable entry for a real path, got {other:?}"),
        }
    }

    /// The point of the fix: `inspect_candidate` — and therefore both real
    /// probes — must distinguish "absent" from "present but unqueryable"
    /// against a real, uncooperative filesystem path, not a hand-built
    /// snapshot. A child of a `0o000` directory fails `fs::metadata` with
    /// `PermissionDenied`, not `NotFound`, so this proves the production
    /// code path can actually populate `DriveSnapshot.errors`.
    ///
    /// Root (and some sandboxes) bypass directory permission checks, so
    /// `fs::metadata` would succeed anyway — assert-or-skip rather than
    /// failing (or silently passing) under a bypassed environment, but only
    /// OUTSIDE CI: this test is the guard for `inspect_candidate`'s failure
    /// path, so a CI runner that cannot exercise it is a build failure, not
    /// a silent skip (same `CI`-env guard as `skip_unless_ci` in
    /// `quickthorn-vfs`'s `local.rs`, adopted there after an earlier silent-skip
    /// defect).
    #[cfg(unix)]
    #[test]
    fn inspect_candidate_reports_unreadable_path_as_typed_error_not_absence() {
        use std::fs::Permissions;
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let child = dir.path().join("child");
        std::fs::write(&child, b"x").expect("write child");

        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o000))
            .expect("lock down parent directory");

        let outcome = inspect_candidate(child.clone(), "child".to_string(), VolumeKind::Local);

        // Restore permissions unconditionally so the tempdir can be cleaned
        // up regardless of the outcome below.
        std::fs::set_permissions(dir.path(), Permissions::from_mode(0o700))
            .expect("restore permissions for cleanup");

        match (outcome.entry, outcome.error) {
            (None, Some(err)) => match err {
                PlatformError::DriveUnavailable { root, reason } => {
                    assert_eq!(root, child.display().to_string());
                    assert!(
                        !reason.is_empty(),
                        "reason should carry the real io::Error message"
                    );
                }
                other => panic!("expected DriveUnavailable, got {other:?}"),
            },
            (Some(_), None) => {
                // metadata() succeeded through a 0o000 directory — this
                // environment bypasses directory permission checks (e.g.
                // running as root). Can't exercise the failure path here;
                // skip rather than fail or fabricate a result — but only
                // outside CI.
                assert!(
                    std::env::var_os("CI").is_none(),
                    "inspect_candidate_reports_unreadable_path_as_typed_error_not_absence \
                     could not run its real assertion in CI: fs::metadata succeeded through \
                     a 0o000 directory (permission bypass, e.g. root). This test is the \
                     guard for that coverage, so a CI environment that cannot satisfy its \
                     prerequisites is a build failure, not a silent skip — fix the runner \
                     (or the test's prerequisites) rather than ignoring this."
                );
                eprintln!(
                    "skipping: fs::metadata succeeded through a 0o000 directory \
                     (permission bypass, e.g. root) — cannot exercise this path here"
                );
            }
            (None, None) => panic!(
                "a permission-denied candidate must not be treated as merely absent (NotFound)"
            ),
            other => panic!("unexpected inspection outcome: {other:?}"),
        }
    }

    /// Spec: enumerated Ok roots must be listable. A path that
    /// `metadata` can see but `read_dir` cannot must be
    /// `DriveUnavailable`, not an Ok entry — otherwise `quickthorn-cli drives`
    /// prints roots the caller cannot list (e.g. root-only vfat EFI).
    ///
    /// Fixture: a regular file — `metadata` succeeds, `read_dir` fails with
    /// NotADirectory. Deterministic on every Unix/Windows host without
    /// depending on directory permission bits (which root/sandboxes bypass).
    #[test]
    fn inspect_candidate_rejects_non_listable_root_as_typed_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("not-a-dir");
        std::fs::write(&file, b"x").expect("write file");
        assert!(
            std::fs::metadata(&file).is_ok(),
            "precondition: file must be metadata-queryable"
        );
        assert!(
            std::fs::read_dir(&file).is_err(),
            "precondition: file must not be listable via read_dir"
        );

        let outcome = inspect_candidate(file.clone(), "file".to_string(), VolumeKind::Local);

        match (outcome.entry, outcome.error) {
            (None, Some(err)) => match err {
                PlatformError::DriveUnavailable { root, reason } => {
                    assert_eq!(root, file.display().to_string());
                    assert!(
                        !reason.is_empty(),
                        "reason should carry the real io::Error message"
                    );
                }
                other => panic!("expected DriveUnavailable, got {other:?}"),
            },
            (Some(_), None) => {
                panic!("a metadata-ok but non-listable path must not become an Ok DriveEntry")
            }
            (None, None) => {
                panic!("a non-listable but existing root must not be treated as merely absent")
            }
            other => panic!("unexpected inspection outcome: {other:?}"),
        }
    }

    /// Spec scenario: fixture with ext4 + nfs + proc/sysfs → keep real mounts,
    /// classify nfs as Network, omit pseudo FS.
    #[test]
    fn linux_proc_mounts_fixture_keeps_ext4_and_nfs_omits_pseudo() {
        let fixture = "\
proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0
sysfs /sys sysfs rw,nosuid,nodev,noexec,relatime 0 0
/dev/sda1 / ext4 rw,relatime 0 0
nas.example:/export /mnt/nas nfs rw,relatime 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        let roots: Vec<_> = entries.iter().map(|e| e.root.as_path()).collect();
        assert!(
            roots.contains(&Path::new("/")),
            "ext4 root must be present: {entries:?}"
        );
        assert!(
            roots.contains(&Path::new("/mnt/nas")),
            "nfs mount must be present: {entries:?}"
        );
        assert!(
            !roots
                .iter()
                .any(|r| r.starts_with("/proc") || r.starts_with("/sys")),
            "proc/sysfs must be omitted: {entries:?}"
        );

        let root = entries
            .iter()
            .find(|e| e.root == Path::new("/"))
            .expect("/");
        assert_eq!(root.kind, VolumeKind::System);

        let nas = entries
            .iter()
            .find(|e| e.root == Path::new("/mnt/nas"))
            .expect("/mnt/nas");
        assert_eq!(nas.kind, VolumeKind::Network);
    }

    /// `/` is always System when present, even if the fstype would otherwise
    /// look local.
    #[test]
    fn linux_proc_mounts_classifies_root_as_system() {
        let fixture = "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n";
        let entries = linux_drives_from_proc_mounts(fixture);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, VolumeKind::System);
        assert_eq!(entries[0].root, Path::new("/"));
    }

    #[test]
    fn drive_media_linux_proc_path_keeps_unreadable_and_marks_media_path() {
        let fixture = "\
/dev/sda1 /home ext4 rw 0 0
/dev/sdb1 /run/media/user/STICK vfat rw 0 0
server:/export /mnt/nas nfs rw 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        assert_eq!(entries.len(), 3);
        let home = entries
            .iter()
            .find(|entry| entry.root == Path::new("/home"))
            .expect("home mount");
        assert_eq!(home.kind, VolumeKind::Local);
        assert_eq!(home.media, MediaKind::Unknown);
        let stick = entries
            .iter()
            .find(|entry| entry.root == Path::new("/run/media/user/STICK"))
            .expect("stick mount");
        assert_eq!(stick.media, MediaKind::Removable);
        let nas = entries
            .iter()
            .find(|entry| entry.root == Path::new("/mnt/nas"))
            .expect("nfs mount");
        assert_eq!(nas.kind, VolumeKind::Network);
        assert_eq!(nas.media, MediaKind::Unknown);
        assert_ne!(home.media, stick.media);
    }

    /// nfs / cifs / smb* → Network; ordinary local FS → Local.
    #[test]
    fn linux_proc_mounts_classifies_network_fs_types() {
        let fixture = "\
/dev/sdb1 /mnt/data xfs rw,relatime 0 0
server:/share /mnt/nfs4 nfs4 rw,relatime 0 0
//server/share /mnt/cifs cifs rw,relatime 0 0
//server/smb /mnt/smb3 smb3 rw,relatime 0 0
//old/share /mnt/smbfs smbfs rw,relatime 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        let kind_of = |root: &str| {
            entries
                .iter()
                .find(|e| e.root == Path::new(root))
                .unwrap_or_else(|| panic!("missing {root} in {entries:?}"))
                .kind
        };
        assert_eq!(kind_of("/mnt/data"), VolumeKind::Local);
        assert_eq!(kind_of("/mnt/nfs4"), VolumeKind::Network);
        assert_eq!(kind_of("/mnt/cifs"), VolumeKind::Network);
        assert_eq!(kind_of("/mnt/smb3"), VolumeKind::Network);
        assert_eq!(kind_of("/mnt/smbfs"), VolumeKind::Network);
    }

    /// tmpfs and sibling pseudo/ephemeral types must not appear as locations.
    #[test]
    fn linux_proc_mounts_filters_tmpfs_and_common_pseudo_fs() {
        let fixture = "\
tmpfs /run tmpfs rw,nosuid,nodev 0 0
devtmpfs /dev devtmpfs rw,nosuid 0 0
devpts /dev/pts devpts rw 0 0
cgroup2 /sys/fs/cgroup cgroup2 rw 0 0
/dev/sda1 / ext4 rw 0 0
/dev/sdb1 /home ext4 rw 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        let roots: Vec<_> = entries
            .iter()
            .map(|e| e.root.display().to_string())
            .collect();
        assert_eq!(roots, vec!["/".to_string(), "/home".to_string()]);
        assert_eq!(entries[0].kind, VolumeKind::System);
        assert_eq!(entries[1].kind, VolumeKind::Local);
    }

    #[test]
    fn linux_proc_mounts_omits_application_fuse_mounts() {
        let fixture = "\
/dev/sda1 / ext4 rw,relatime 0 0
portal /run/user/1000/doc fuse.portal rw,nosuid,nodev 0 0
quickthorn.AppImage /tmp/.mount_quickthorn fuse.squashfuse ro,nosuid,nodev 0 0
archive.AppImage /tmp/.mount_archive fuse.dwarfs ro,nosuid,nodev 0 0
tool.AppImage /tmp/.mount_tool fuse.tool.AppImage ro,nosuid,nodev 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        let roots: Vec<_> = entries.iter().map(|entry| entry.root.as_path()).collect();

        assert_eq!(roots, vec![Path::new("/")]);
        assert_eq!(entries[0].kind, VolumeKind::System);
    }

    /// Individual malformed lines are skipped; good lines still produce entries.
    #[test]
    fn linux_proc_mounts_degrades_on_bad_lines() {
        let fixture = "\
not-enough-fields
/dev/sda1 / ext4 rw,relatime 0 0
\t
only-two /fields
nas:/export /mnt/nas nfs rw 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].root, Path::new("/"));
        assert_eq!(entries[0].kind, VolumeKind::System);
        assert_eq!(entries[1].root, Path::new("/mnt/nas"));
        assert_eq!(entries[1].kind, VolumeKind::Network);
    }

    /// GVfs FUSE is not a Network Location; Open matches the SMB share child.
    #[test]
    fn linux_proc_mounts_omits_gvfs_fuse_root() {
        let fixture = "\
/dev/sda1 / ext4 rw,relatime 0 0
gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw,nosuid,nodev,relatime 0 0
";
        let entries = linux_drives_from_proc_mounts(fixture);
        let roots: Vec<_> = entries.iter().map(|e| e.root.as_path()).collect();
        assert!(
            roots.contains(&Path::new("/")),
            "system root must remain: {entries:?}"
        );
        assert!(
            !roots.iter().any(|r| r.as_os_str() == "/run/user/1000/gvfs"),
            "GVfs FUSE root must not be a Location: {entries:?}"
        );
        let gvfs_roots = linux_gvfs_fuse_roots_from_proc_mounts(fixture);
        assert_eq!(gvfs_roots, vec![PathBuf::from("/run/user/1000/gvfs")]);
    }

    #[test]
    fn only_folders_on_a_gvfs_share_have_no_trash() {
        let fixture = "\
/dev/sda1 / ext4 rw,relatime 0 0
nas:/export /mnt/nas nfs rw 0 0
gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw,nosuid,nodev,relatime 0 0
";
        let on_share = |folder: &str| is_on_gvfs_share_in(fixture, Path::new(folder));
        assert!(on_share(
            "/run/user/1000/gvfs/smb-share:server=nas.local,share=media"
        ));
        assert!(on_share("/run/user/1000/gvfs/sftp:host=nas.local/home/me"));
        assert!(!on_share("/run/user/1000/gvfs"));
        assert!(!on_share("/run/user/1000/gvfs-other/a"));
        assert!(!on_share("/home/me"));
        // A share the system mounted itself can hold a trash folder.
        assert!(!on_share("/mnt/nas/media"));
    }

    #[test]
    fn linux_gvfs_fuse_root_stays_separate_from_drive_exclusion() {
        let fs_type = "fuse.gvfsd-fuse";
        let gvfs_root = PathBuf::from("/run/user/1000/gvfs");
        let fixture = format!(
            "/dev/sda1 / ext4 rw,relatime 0 0\n\
             gvfsd-fuse {} {fs_type} rw,nosuid,nodev,relatime 0 0\n",
            gvfs_root.display(),
        );

        assert!(is_linux_gvfs_fuse(fs_type));
        assert!(!is_linux_ordinary_drive_excluded_fs(fs_type));
        assert_eq!(
            linux_gvfs_fuse_roots_from_proc_mounts(&fixture),
            vec![gvfs_root]
        );
        let drive_roots: Vec<_> = linux_drives_from_proc_mounts(&fixture)
            .into_iter()
            .map(|entry| entry.root)
            .collect();
        assert_eq!(drive_roots, vec![PathBuf::from("/")]);
    }

    /// Already-mounted `gio mount` shares live as `smb-share:` children.
    // Windows cannot create file names containing `:`.
    #[cfg(unix)]
    #[test]
    fn gvfs_smb_share_children_are_network_locations() {
        let dir = tempfile::tempdir().expect("gvfs root");
        let server = "atheneum.local.";
        let share_name = "storage";
        let mount_name = format!("smb-share:server={server},share={share_name}");
        let share = dir.path().join(&mount_name);
        let raw_fallback_name = "smb-share:server=legacy-host";
        let raw_fallback = dir.path().join(raw_fallback_name);
        std::fs::create_dir(&share).expect("smb-share dir");
        std::fs::create_dir(&raw_fallback).expect("unparseable smb-share dir");
        std::fs::create_dir(dir.path().join("dav:host=example.com")).expect("dav decoy");
        std::fs::write(
            dir.path().join("smb-share:server=file,share=not-a-dir"),
            b"x",
        )
        .expect("file decoy");

        let entries = gvfs_smb_share_entries(dir.path());
        assert_eq!(
            entries.len(),
            2,
            "only directory smb-share children, got {entries:?}"
        );
        let parsed = entries
            .iter()
            .find(|entry| entry.root == share)
            .expect("parsed share must remain enumerable");
        assert_eq!(parsed.kind, VolumeKind::Network);
        assert_eq!(
            parsed.label,
            format!("{share_name} on {}", server.trim_end_matches('.'))
        );

        let fallback = entries
            .iter()
            .find(|entry| entry.root == raw_fallback)
            .expect("unparseable share must remain enumerable");
        assert_eq!(fallback.label, raw_fallback_name);
        assert_eq!(fallback.kind, VolumeKind::Network);
    }

    /// `/proc/mounts` escapes spaces as `\040`; the parser must unescape.
    #[test]
    fn linux_proc_mounts_unescapes_octal_in_mount_point() {
        let fixture = "/dev/sdb1 /mnt/My\\040Disk ext4 rw,relatime 0 0\n";
        let entries = linux_drives_from_proc_mounts(fixture);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].root, Path::new("/mnt/My Disk"));
        assert_eq!(entries[0].label, "/mnt/My Disk");
        assert_eq!(entries[0].kind, VolumeKind::Local);
    }

    /// Spec / task 1.3: macOS mount(8) fixture keeps APFS + smbfs, omits autofs/devfs,
    /// classifies smbfs as Network and `/` as System.
    #[test]
    fn macos_mount_fixture_keeps_apfs_and_smbfs_omits_pseudo() {
        let fixture = "\
/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)
devfs on /dev (devfs, local, nobrowse)
map auto_home on /System/Volumes/Data/home (autofs, automounted, nobrowse)
/dev/disk3s5 on /Volumes/Data (apfs, local, journaled)
//nas.example/media on /Volumes/media (smbfs, nodev, nosuid, mounted by user)
";
        let entries = macos_drives_from_mount_output(fixture);
        let roots: Vec<_> = entries.iter().map(|e| e.root.as_path()).collect();
        assert!(
            roots.contains(&Path::new("/")),
            "root must be present: {entries:?}"
        );
        assert!(
            roots.contains(&Path::new("/Volumes/Data")),
            "local volume must be present: {entries:?}"
        );
        assert!(
            roots.contains(&Path::new("/Volumes/media")),
            "smbfs volume must be present: {entries:?}"
        );
        assert!(
            !roots.iter().any(|r| *r == Path::new("/dev")),
            "devfs must be omitted: {entries:?}"
        );
        assert!(
            !roots
                .iter()
                .any(|r| r.as_os_str() == "/System/Volumes/Data/home"),
            "autofs must be omitted: {entries:?}"
        );

        assert_eq!(
            entries
                .iter()
                .find(|e| e.root == Path::new("/"))
                .expect("/")
                .kind,
            VolumeKind::System
        );
        assert_eq!(
            entries
                .iter()
                .find(|e| e.root == Path::new("/Volumes/Data"))
                .expect("/Volumes/Data")
                .kind,
            VolumeKind::Local
        );
        assert_eq!(
            entries
                .iter()
                .find(|e| e.root == Path::new("/Volumes/media"))
                .expect("/Volumes/media")
                .kind,
            VolumeKind::Network
        );
    }

    /// Best-effort network fstypes on macOS: nfs / afpfs / webdav / cifs / smb*.
    #[test]
    fn macos_mount_classifies_network_fs_types() {
        let fixture = "\
server:/export on /Volumes/nfs (nfs, nodev, nosuid)
afp_server:/Share on /Volumes/afp (afpfs, nodev, nosuid)
https://cloud.example/dav on /Volumes/dav (webdav, nodev, nosuid)
//srv/share on /Volumes/cifs (cifs, nodev, nosuid)
//srv/old on /Volumes/smb (smbfs, nodev, nosuid)
/dev/disk2s1 on /Volumes/USB (apfs, local)
";
        let entries = macos_drives_from_mount_output(fixture);
        let kind_of = |root: &str| {
            entries
                .iter()
                .find(|e| e.root == Path::new(root))
                .unwrap_or_else(|| panic!("missing {root} in {entries:?}"))
                .kind
        };
        assert_eq!(kind_of("/Volumes/nfs"), VolumeKind::Network);
        assert_eq!(kind_of("/Volumes/afp"), VolumeKind::Network);
        assert_eq!(kind_of("/Volumes/dav"), VolumeKind::Network);
        assert_eq!(kind_of("/Volumes/cifs"), VolumeKind::Network);
        assert_eq!(kind_of("/Volumes/smb"), VolumeKind::Network);
        assert_eq!(kind_of("/Volumes/USB"), VolumeKind::Local);
    }

    /// Malformed mount(8) lines are skipped; good lines still produce entries.
    #[test]
    fn macos_mount_degrades_on_bad_lines() {
        let fixture = "\
not a mount line
/dev/disk1s1 on / (apfs, local)
\t
broken on
//nas/share on /Volumes/share (smbfs, nodev)
";
        let entries = macos_drives_from_mount_output(fixture);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].root, Path::new("/"));
        assert_eq!(entries[0].kind, VolumeKind::System);
        assert_eq!(entries[1].root, Path::new("/Volumes/share"));
        assert_eq!(entries[1].kind, VolumeKind::Network);
    }

    #[test]
    fn drive_media_macos_mount_table_classifies_volumes() {
        let fixture = "\
/dev/disk1s1 on / (apfs, local)
/dev/disk2s1 on /Volumes/Stick (apfs, local)
//nas/share on /Volumes/share (smbfs, nodev)
";
        let entries = macos_drives_from_mount_output(fixture);
        let media_of = |root: &str| {
            entries
                .iter()
                .find(|entry| entry.root == Path::new(root))
                .unwrap_or_else(|| panic!("missing {root}"))
                .media
        };
        assert_eq!(media_of("/"), MediaKind::Fixed);
        assert_eq!(media_of("/Volumes/Stick"), MediaKind::Removable);
        assert_eq!(media_of("/Volumes/share"), MediaKind::Unknown);
        assert_ne!(media_of("/"), media_of("/Volumes/Stick"));
    }

    /// Spec scenario / task 1.4: mapped (DRIVE_REMOTE) and UNC roots are Network.
    #[test]
    fn windows_probe_rows_classify_mapped_and_unc_as_network() {
        let system = Some("C:");
        let rows = [
            WindowsProbeRow {
                root: r"C:\",
                label: "C:",
                drive_type: WINDOWS_DRIVE_FIXED,
            },
            WindowsProbeRow {
                root: r"D:\",
                label: "D:",
                drive_type: WINDOWS_DRIVE_FIXED,
            },
            WindowsProbeRow {
                root: r"Z:\",
                label: "Z:",
                drive_type: WINDOWS_DRIVE_REMOTE,
            },
            WindowsProbeRow {
                root: r"\\nas\media",
                label: r"\\nas\media",
                drive_type: WINDOWS_DRIVE_REMOTE,
            },
            WindowsProbeRow {
                root: r"A:\",
                label: "A:",
                drive_type: WINDOWS_DRIVE_NO_ROOT_DIR,
            },
        ];
        let entries = windows_drives_from_probe_rows(&rows, system);
        let kind_of = |root: &str| {
            entries
                .iter()
                .find(|e| e.root == Path::new(root))
                .unwrap_or_else(|| panic!("missing {root} in {entries:?}"))
                .kind
        };
        assert_eq!(kind_of(r"C:\"), VolumeKind::System);
        assert_eq!(kind_of(r"D:\"), VolumeKind::Local);
        assert_eq!(kind_of(r"Z:\"), VolumeKind::Network);
        assert_eq!(kind_of(r"\\nas\media"), VolumeKind::Network);
        assert!(
            !entries.iter().any(|e| e.root == Path::new(r"A:\")),
            "unassigned letter must be omitted: {entries:?}"
        );
    }

    /// UNC-shaped roots are Network even when drive_type is not REMOTE.
    #[test]
    fn windows_unc_root_classifies_as_network_regardless_of_drive_type() {
        assert_eq!(
            classify_windows_volume(r"\\server\share", Some("C:"), WINDOWS_DRIVE_FIXED),
            Some(VolumeKind::Network)
        );
        assert_eq!(
            classify_windows_volume(r"//server/share", Some("C:"), WINDOWS_DRIVE_UNKNOWN),
            Some(VolumeKind::Network)
        );
        assert!(is_windows_unc_root(r"\\server\share"));
        assert!(is_windows_unc_root(r"//server/share"));
        assert!(!is_windows_unc_root(r"C:\"));
        assert!(!is_windows_unc_root(r"\server\share"));
    }
}

#[cfg(test)]
mod smb_identity_regressions {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn native_unix_snapshot_preserves_smb_identity_through_inspection() {
        let dir = tempfile::tempdir().expect("mount fixture");
        let cifs_root = dir.path().join("cifs");
        let mac_root = dir.path().join("mac");
        let gvfs_root = dir
            .path()
            .join("smb-share:server=gvfs.local.,share=GVfs%20Files");
        let missing_root = dir.path().join("missing");
        for root in [&cifs_root, &mac_root, &gvfs_root] {
            std::fs::create_dir(root).expect("accessible mount root");
        }
        let mut parsed = linux_drives_from_proc_mounts(&format!(
            "//cifs.local/CIFS {} cifs rw 0 0\n//offline.local/Unavailable {} cifs rw 0 0",
            cifs_root.display(),
            missing_root.display(),
        ));
        parsed.extend(macos_drives_from_mount_output(&format!(
            "//user:secret@mac.local/Mac%20Files on {} (smbfs, nodev)",
            mac_root.display(),
        )));
        parsed.extend(gvfs_smb_share_entries(dir.path()));
        let snapshot = snapshot_from_parsed_mounts(parsed);
        for (root, host, share, access) in [
            (&cifs_root, "cifs.local", "CIFS", DriveAccess::Reachable),
            (&mac_root, "mac.local", "Mac Files", DriveAccess::Reachable),
            (
                &gvfs_root,
                "gvfs.local",
                "GVfs Files",
                DriveAccess::Reachable,
            ),
            (
                &missing_root,
                "offline.local",
                "Unavailable",
                DriveAccess::Unavailable,
            ),
        ] {
            let entry = snapshot
                .entries
                .iter()
                .find(|entry| &entry.root == root)
                .expect("native snapshot retains mount");
            assert_eq!(
                entry.smb_identity,
                SmbIdentity::new(host, share),
                "identity lost inspecting {}",
                root.display()
            );
            assert_eq!(entry.access, access);
            if access == DriveAccess::Unavailable {
                assert!(entry.total_bytes.is_none() && entry.available_bytes.is_none());
                assert!(snapshot.errors.iter().any(|error| matches!(error, PlatformError::DriveUnavailable { root, .. } if root == &missing_root.display().to_string())));
            } else {
                assert!(entry.total_bytes.is_some() && entry.available_bytes.is_some());
            }
        }
        assert!(!format!("{snapshot:?}").contains("secret"));
    }

    #[test]
    fn linux_smb_source_preserves_escaped_spaces_and_unicode() {
        let share = "Team Files Čaj";
        let source = "//user:secret@NAS.local./Team\\040Files\\040Čaj /mnt/team cifs rw 0 0";
        let entries = linux_drives_from_proc_mounts(source);
        let identity = entries[0].smb_identity.as_ref().expect("CIFS endpoint");
        assert_eq!(
            identity,
            &SmbIdentity::new("nas.local", share).expect("fixture identity")
        );
        assert_eq!(entries[0].root, Path::new("/mnt/team"));
        assert!(!format!("{entries:?}").contains("secret"));
    }

    #[test]
    fn linux_smb_source_decodes_octal_utf8_bytes_without_overflow() {
        let entries = linux_drives_from_proc_mounts(r"//nas/\347\214\253 /mnt/cat cifs rw 0 0");
        assert_eq!(
            entries[0]
                .smb_identity
                .as_ref()
                .map(|identity| identity.share.as_str()),
            Some("猫")
        );
    }

    #[test]
    fn macos_and_gvfs_identity_decode_components_without_credentials() {
        let expected = SmbIdentity::new("nas.local", "Team Files Čaj").expect("fixture identity");
        let entries = macos_drives_from_mount_output(
            "//user:secret@NAS.local./Team%20Files%20%C4%8Caj on /Volumes/team (smbfs, nodev)",
        );
        assert_eq!(entries[0].smb_identity.as_ref(), Some(&expected));
        assert!(!format!("{entries:?}").contains("secret"));
        let root = Path::new(
            "/run/user/1000/gvfs/smb-share:server=NAS.local.,share=Team%20Files%20%C4%8Caj",
        );
        assert_eq!(SmbIdentity::from_gvfs_root(root).as_ref(), Some(&expected));
        for invalid in [
            "smb-share:server=nas,share=",
            "smb-share:server=nas,share=bad%XX",
            "smb-share:server=nas,share=Public,share=Private",
            "smb-share:server=nas,share=bad%2Fpath",
        ] {
            assert_eq!(SmbIdentity::from_gvfs_root(Path::new(invalid)), None);
        }
        let literal = SmbIdentity::from_unc(r"\\nas\100% ready").expect("literal UNC percent");
        assert_eq!(literal.share, "100% ready");
        let entries = linux_drives_from_proc_mounts("server:/export /mnt/nfs nfs rw 0 0");
        assert!(entries[0].smb_identity.is_none());
    }

    #[test]
    fn windows_unc_probe_preserves_exact_smb_identity() {
        let root = r"\\NAS.local.\Team Files\";
        let rows = [WindowsProbeRow {
            root,
            label: "spoof on other-host",
            drive_type: WINDOWS_DRIVE_REMOTE,
        }];
        let entries = windows_drives_from_probe_rows(&rows, None);
        let identity = entries[0]
            .smb_identity
            .as_ref()
            .expect("UNC endpoint metadata");
        assert_eq!(
            identity,
            &SmbIdentity::new("nas.local", "Team Files").expect("fixture identity")
        );
    }

    #[test]
    fn the_space_of_a_share_arrives_without_waiting_for_the_server() {
        struct SlowServer(Mutex<std::sync::mpsc::Receiver<u64>>);
        impl DriveProbe for SlowServer {
            fn probe(&self) -> DriveSnapshot {
                DriveSnapshot::default()
            }
            fn probe_local_capacity(&self, root: &Path) -> Option<(u64, u64)> {
                assert_eq!(root, Path::new(r"\\nas.example\Media"));
                Some((100, self.0.lock().ok()?.recv().ok()?))
            }
        }
        let (answer, server) = std::sync::mpsc::channel();
        let cache = DriveCache::new(Box::new(SlowServer(Mutex::new(server))));
        let share = SmbIdentity::new("nas.example", "Media").expect("identity");
        let arrives = |free: u64| {
            answer.send(free).expect("server");
            while !cache.refresh_share_capacity() {
                std::thread::yield_now();
            }
            assert_eq!(cache.share_capacity(&share), Some((100, free)));
        };
        // The server has not answered yet, and nothing waits for it.
        assert_eq!(cache.share_capacity(&share), None);
        assert!(!cache.refresh_share_capacity());
        arrives(40);
        arrives(30);
        cache.forget_share(&share);
        assert!(cache.shares().space.is_empty());
        drop(answer);
    }

    #[test]
    fn refresh_local_capacity_updates_local_volumes_and_skips_network_shares() {
        struct LocalOnlyProbe {
            available: std::sync::atomic::AtomicU64,
            probed_roots: Mutex<Vec<PathBuf>>,
        }

        impl DriveProbe for LocalOnlyProbe {
            fn probe(&self) -> DriveSnapshot {
                DriveSnapshot {
                    entries: vec![
                        DriveEntry {
                            root: PathBuf::from("C:\\"),
                            label: "C:".to_owned(),
                            kind: VolumeKind::System,
                            media: MediaKind::Fixed,
                            access: DriveAccess::Reachable,
                            total_bytes: Some(100_000),
                            available_bytes: Some(50_000),
                            smb_identity: None,
                        },
                        DriveEntry {
                            root: PathBuf::from("Z:\\"),
                            label: "Z:".to_owned(),
                            kind: VolumeKind::Network,
                            media: MediaKind::Unknown,
                            access: DriveAccess::Reachable,
                            total_bytes: Some(200_000),
                            available_bytes: Some(100_000),
                            smb_identity: None,
                        },
                    ],
                    errors: Vec::new(),
                }
            }

            fn probe_local_capacity(&self, root: &Path) -> Option<(u64, u64)> {
                self.probed_roots
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(root.to_path_buf());
                Some((
                    100_000,
                    self.available.load(std::sync::atomic::Ordering::SeqCst),
                ))
            }
        }

        let probe = Arc::new(LocalOnlyProbe {
            available: std::sync::atomic::AtomicU64::new(50_000),
            probed_roots: Mutex::new(Vec::new()),
        });
        struct ArcProbe(Arc<LocalOnlyProbe>);
        impl DriveProbe for ArcProbe {
            fn probe(&self) -> DriveSnapshot {
                self.0.probe()
            }
            fn probe_local_capacity(&self, root: &Path) -> Option<(u64, u64)> {
                self.0.probe_local_capacity(root)
            }
        }

        let cache = DriveCache::new(Box::new(ArcProbe(Arc::clone(&probe))));
        assert!(
            !cache.refresh_local_capacity(),
            "cold cache must not run a full probe"
        );
        let _ = cache.read();

        // Same bytes -> returns false.
        assert!(!cache.refresh_local_capacity());
        // Bytes drop -> returns true and updates only the local volume.
        probe
            .available
            .store(42_000, std::sync::atomic::Ordering::SeqCst);
        assert!(cache.refresh_local_capacity());
        let snap = cache.read_cached().expect("cached snapshot");
        assert_eq!(snap.entries[0].available_bytes, Some(42_000));
        assert_eq!(snap.entries[1].available_bytes, Some(100_000));
        let roots = probe
            .probed_roots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        assert!(
            roots.iter().all(|r| r == Path::new("C:\\")),
            "network share must never be probed by refresh_local_capacity: {roots:?}"
        );
    }

    #[test]
    fn storage_tier_classifies_windows_linux_macos_and_bottleneck_slower() {
        assert_eq!(
            classify_windows_storage(
                WINDOWS_DRIVE_FIXED,
                Some(STORAGE_BUS_TYPE_NVME),
                Some(false)
            ),
            StorageTier::Nvme
        );
        assert_eq!(
            classify_windows_storage(WINDOWS_DRIVE_FIXED, Some(11), Some(false)),
            StorageTier::Ssd
        );
        assert_eq!(
            classify_windows_storage(WINDOWS_DRIVE_FIXED, Some(11), Some(true)),
            StorageTier::Hdd
        );
        assert_eq!(
            classify_windows_storage(WINDOWS_DRIVE_FIXED, Some(7), Some(false)),
            StorageTier::Removable
        );
        assert_eq!(
            classify_windows_storage(WINDOWS_DRIVE_REMOTE, None, None),
            StorageTier::Network
        );
        assert_eq!(
            classify_windows_storage(WINDOWS_DRIVE_REMOVABLE, None, None),
            StorageTier::Removable
        );

        let fixed_media = LinuxBlockMedia {
            device_removable: Some(false),
            parent_removable: Some(false),
            on_usb: false,
        };
        assert_eq!(
            classify_linux_storage("/", "ext4", "/dev/nvme0n1p2", fixed_media, Some(false)),
            StorageTier::Nvme
        );
        assert_eq!(
            classify_linux_storage("/data", "ext4", "/dev/sda1", fixed_media, Some(false)),
            StorageTier::Ssd
        );
        assert_eq!(
            classify_linux_storage("/archive", "ext4", "/dev/sdb1", fixed_media, Some(true)),
            StorageTier::Hdd
        );
        assert_eq!(
            classify_linux_storage("/mnt/nas", "cifs", "//nas/share", fixed_media, None),
            StorageTier::Network
        );
        assert_eq!(
            classify_macos_storage("/", true, false, true),
            StorageTier::Nvme
        );
        assert_eq!(
            classify_macos_storage("/", true, false, false),
            StorageTier::Ssd
        );
        assert_eq!(
            classify_macos_storage("/Volumes/USB", false, false, true),
            StorageTier::Removable
        );
        assert_eq!(
            classify_macos_storage("/Volumes/Share", false, true, true),
            StorageTier::Network
        );

        assert_eq!(
            macos_storage_tier_from_mount_output(
                "/dev/disk3s1s1 on / (apfs, sealed, local, read-only)\n//nas/share on /Volumes/Share (smbfs, nodev)\n",
                Path::new("/Volumes/Share/docs"),
                true,
            ),
            StorageTier::Network
        );
        assert_eq!(
            macos_storage_tier_from_mount_output(
                "/dev/disk3s1s1 on / (apfs, sealed, local, read-only)\n",
                Path::new("/Users/me"),
                true,
            ),
            StorageTier::Nvme
        );
        let temp_sysfs = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(temp_sysfs.path().join("nvme0n1/queue")).expect("mkdir");
        std::fs::write(temp_sysfs.path().join("nvme0n1/queue/rotational"), "0\n").expect("write");
        assert_eq!(
            linux_storage_tier_from_proc_mounts(
                "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n//nas/share /mnt/nas cifs rw 0 0\n",
                Path::new("/home/me"),
                temp_sysfs.path(),
            ),
            StorageTier::Nvme
        );
        assert_eq!(
            linux_storage_tier_from_proc_mounts(
                "/dev/nvme0n1p2 / ext4 rw,relatime 0 0\n//nas/share /mnt/nas cifs rw 0 0\n",
                Path::new("/mnt/nas/file.txt"),
                temp_sysfs.path(),
            ),
            StorageTier::Network
        );

        assert_eq!(
            StorageTier::Nvme.slower(StorageTier::Removable),
            StorageTier::Removable
        );
        assert_eq!(
            StorageTier::Unknown.slower(StorageTier::Nvme),
            StorageTier::Nvme
        );
        assert_eq!(
            StorageTier::Hdd.slower(StorageTier::Unknown),
            StorageTier::Hdd
        );
        assert_eq!(
            StorageTier::Ssd.slower(StorageTier::Network),
            StorageTier::Network
        );
    }

    #[test]
    fn seek_penalty_descriptor_and_windows_drive_root_parse_cleanly() {
        let mut hdd = [0u8; 12];
        hdd[4..8].copy_from_slice(&12u32.to_le_bytes());
        hdd[8] = 1;
        assert_eq!(seek_penalty_from_descriptor(&hdd), Some(true));
        hdd[8] = 0;
        assert_eq!(seek_penalty_from_descriptor(&hdd), Some(false));
        assert_eq!(seek_penalty_from_descriptor(&hdd[..8]), None);

        assert_eq!(
            windows_drive_root_from_path(Path::new(r"s:\Projects\quickthorn")).as_deref(),
            Some(r"S:\")
        );
        assert_eq!(
            windows_drive_root_from_path(Path::new(r"\\?\c:\Users")).as_deref(),
            Some(r"C:\")
        );
        assert_eq!(
            windows_drive_root_from_path(Path::new(r"\\server\share\dir")),
            None
        );
    }

    #[test]
    fn drive_cache_caches_storage_tier_per_volume_and_clears_on_refresh() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct TierProbe {
            calls: Arc<AtomicUsize>,
        }
        impl DriveProbe for TierProbe {
            fn probe(&self) -> DriveSnapshot {
                DriveSnapshot::default()
            }
            fn probe_storage_tier(&self, root: &Path) -> StorageTier {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if root == Path::new(r"S:\") {
                    StorageTier::Nvme
                } else {
                    StorageTier::Hdd
                }
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let cache = DriveCache::new(Box::new(TierProbe {
            calls: Arc::clone(&calls),
        }));
        assert_eq!(
            cache.storage_tier(Path::new(r"s:\Projects\quickthorn")),
            StorageTier::Nvme
        );
        assert_eq!(
            cache.storage_tier(Path::new(r"S:\Other\File.txt")),
            StorageTier::Nvme
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let _ = cache.refresh();
        assert_eq!(
            cache.storage_tier(Path::new(r"S:\Other\File.txt")),
            StorageTier::Nvme
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[cfg(windows)]
    #[test]
    fn windows_native_storage_tier_classifies_system_drive() {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        let root = format!("{system}\\");
        let tier = DriveCache::native().storage_tier(Path::new(&root));
        assert_ne!(
            tier,
            StorageTier::Network,
            "system drive {root} must not classify as network"
        );
    }
}
