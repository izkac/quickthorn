//! Portable OS trash / recycle-bin port.
//!
//! `quickthorn-platform` is the only crate allowed `#[cfg(target_os)]` branching for
//! this behavior. Callers (the operation engine via `JobRequest::Trash` in a
//! later change) go through [`Trash`] and never branch on OS themselves.
//!
//! # Backends
//!
//! | Type | Role |
//! | ---- | ---- |
//! | [`OsTrash`] | Production — Linux freedesktop Trash, Windows Recycle Bin, macOS Trash (Linux and macOS via the [`trash`](https://docs.rs/trash) crate) |
//! | [`FakeTrash`] | Tests — removes the path, records moves, can refuse / restore; no real recycle bin |
//!
//! Inject either behind `dyn Trash` (or a generic bound). Prefer
//! `quickthorn_platform::trash::…` imports — same module-path style as
//! [`crate::drives`].
//!
//! # Fail-closed contract
//!
//! Every [`TrashError`] variant means the path was **not** permanently deleted
//! and should still be present at its original location (or was never there).
//! Implementations **must not** fall through to `fs::remove_*` when the OS
//! trash call fails.
//!
//! **Permanent delete is out of scope here.** Irreversible removal stays on
//! `VfsProvider::delete` (and the engine's permanent-delete job path). This
//! port only moves into the OS trash / recycle facility.
//!
//! # Configuration
//!
//! No Quickthorn environment variables configure trash. `OsTrash` delegates to the
//! OS / `trash` crate; `FakeTrash` is entirely in-process.

mod fake;
mod inventory;
mod linux;
mod macos;
mod move_ops;
#[cfg(any(windows, test))]
mod no_trash;
mod restore;
#[cfg(windows)]
#[path = "windows.rs"]
mod windows_recycle;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub use fake::{FakeSeedItem, FakeTrash};
pub use inventory::{
    TrashEnumerateOptions, TrashEnumerationOutcome, TrashIdentityProof, TrashInventory,
    TrashInventoryItem, TrashInventoryOutcome, TrashInventorySnapshot, TrashItemKey, TrashItemKind,
    TrashItemRef, TrashRestoreOutcome, TrashRestoreTarget, TrashSourceState, TrashSourceStatus,
    DEFAULT_TRASH_SOURCE_DEADLINE, TRASH_ITEM_KEY_VERSION_PREFIX,
};
pub use macos::{
    macos_inventory_outcome, unsupported_inventory_reason, MACOS_TRASH_UNSUPPORTED_REASON,
};
pub use move_ops::{TrashError, TrashMoveOutcome};
pub use restore::{OsStringWire, TrashPurgeError, TrashReceipt, TrashRestoreError};

/// Target passed to [`crate::opener::SystemOpener`] to open the OS trash in the
/// system file manager (for example "Open Trash in Finder" on macOS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsTrashOpenTarget {
    Path(PathBuf),
    Url(String),
}

/// Platform target for opening the OS trash in the system file manager, without
/// reading or enumerating the trash directory itself.
pub fn os_trash_open_target() -> Option<OsTrashOpenTarget> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|home| OsTrashOpenTarget::Path(PathBuf::from(home).join(".Trash")))
    }
    #[cfg(windows)]
    {
        Some(OsTrashOpenTarget::Url("shell:RecycleBinFolder".to_string()))
    }
    #[cfg(target_os = "linux")]
    {
        Some(OsTrashOpenTarget::Url("trash:///".to_string()))
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        None
    }
}

const MAX_UNAVAILABLE_REASON_BYTES: usize = 256;
#[cfg(any(windows, test))]
const WINDOWS_TRASH_UNDO_UNAVAILABLE: &str =
    "Undo is unavailable here; restore it from Trash in Quickthorn or from the Recycle Bin";
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(super) const LINUX_TRASH_UNDO_RECOVERY_HINT: &str =
    "restore this item from Trash in Quickthorn";

#[cfg_attr(windows, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeTrashUndoPolicy {
    ExactReceipt,
    ManualRecovery(&'static str),
}

#[cfg_attr(windows, allow(dead_code))]
fn native_trash_undo_policy(target_os: &str) -> NativeTrashUndoPolicy {
    match target_os {
        "linux" | "windows" => NativeTrashUndoPolicy::ExactReceipt,
        "macos" => NativeTrashUndoPolicy::ManualRecovery(
            "Undo is unavailable here; restore this item from Finder Trash",
        ),
        _ => NativeTrashUndoPolicy::ManualRecovery(
            "Undo is unavailable here; restore this item from the OS trash",
        ),
    }
}

/// Injectable seam for moving paths into the OS trash / recycle facility.
///
/// Production code uses [`OsTrash`]. Tests substitute [`FakeTrash`] so trash
/// behavior can be asserted without touching a real recycle bin.
pub trait Trash: Send + Sync {
    /// Move `path` into the operating system's trash or recycle facility.
    ///
    /// On success the path is no longer present at its original location.
    /// On error the path MUST remain; implementations MUST NOT permanently
    /// delete as a fallback.
    ///
    /// # Errors
    ///
    /// Typed [`TrashError`] variants for unsupported, refused, or IO failure.
    fn move_to_trash(&self, path: &Path) -> Result<TrashMoveOutcome, TrashError>;

    /// Whether items in `folder` can never go to a trash because the place it is
    /// on has none, such as a network share the desktop mounted. A caller can then
    /// offer a permanent delete before it starts. It must not touch `folder`
    /// itself: a share may be slow or gone.
    fn has_no_trash(&self, _folder: &Path) -> bool {
        false
    }

    /// [`Self::move_to_trash`] for several paths: one result per path, in
    /// order, under the same contract (an `Err` path MUST remain in place).
    ///
    /// Exists so a backend can amortise per-call cost across a group — one
    /// shell operation on Windows, one trash inventory per group on Linux. The
    /// default is one [`Self::move_to_trash`] per path.
    fn move_many_to_trash(&self, paths: &[PathBuf]) -> Vec<Result<TrashMoveOutcome, TrashError>> {
        paths.iter().map(|path| self.move_to_trash(path)).collect()
    }

    /// Restore the exact item named by `receipt` to its original path.
    ///
    /// The default fails closed for backends that have not added exact restore
    /// support. Implementations must not guess by filename or recency.
    fn restore(&self, _receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        Err(TrashRestoreError::UnsupportedReceipt {
            reason: "this trash backend does not support exact restore".to_string(),
        })
    }

    /// Check whether an exact receipt is current and its original path is
    /// vacant, without restoring or consuming the item.
    ///
    /// This is a preflight hint. [`Self::restore`] must repeat every guard at
    /// its no-overwrite mutation boundary.
    fn validate_restore(&self, _receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        Err(TrashRestoreError::UnsupportedReceipt {
            reason: "this trash backend cannot validate exact restore receipts".to_string(),
        })
    }

    /// Restore an item addressed by its inventory key and identity proof into
    /// `destination` without overwriting any existing entry.
    fn restore_item(
        &self,
        _item: &TrashItemRef,
        _destination: &TrashRestoreTarget,
    ) -> Result<TrashRestoreOutcome, TrashRestoreError> {
        Err(TrashRestoreError::Unsupported {
            reason: "this trash backend does not support restoring inventory items".to_string(),
        })
    }

    /// Check whether an inventory item is current and its resolved destination
    /// is vacant, without mutating anything.
    fn validate_restore_item(
        &self,
        _item: &TrashItemRef,
        _destination: &TrashRestoreTarget,
    ) -> Result<PathBuf, TrashRestoreError> {
        Err(TrashRestoreError::Unsupported {
            reason: "this trash backend does not support validating inventory items".to_string(),
        })
    }

    /// Permanently delete the single item named by `item`'s key and identity proof.
    fn purge_item(&self, _item: &TrashItemRef) -> Result<(), TrashPurgeError> {
        Err(TrashPurgeError::Unsupported {
            reason: "this trash backend does not support permanently purging trash items"
                .to_string(),
        })
    }

    /// Permanently delete several items named by their keys and identity proofs:
    /// one slot per item, in order (`Some(result)` for attempted items, `None`
    /// once `interrupted()` became true and remaining items were not attempted).
    /// Backends may parallelize removal and amortize shell notifications across
    /// the group while stopping promptly on interruption.
    fn purge_many_items(
        &self,
        items: &[TrashItemRef],
        interrupted: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Option<Result<(), TrashPurgeError>>> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            if interrupted() {
                out.resize_with(items.len(), || None);
                break;
            }
            out.push(Some(self.purge_item(item)));
        }
        out
    }

    /// Tell the desktop about changes it has not heard of yet. A backend may
    /// hold such messages back while many items change; call this at the end.
    fn announce_changes(&self) {}

    /// Optional inventory port view of this trash backend.
    fn inventory(&self) -> Option<&dyn TrashInventory> {
        None
    }
}

/// Production trash backend for the desktop OSes Quickthorn ships (Linux freedesktop
/// Trash, Windows Recycle Bin, macOS Trash).
///
/// Unsupported targets and OS-reported inability to trash fail closed as
/// [`TrashError::Unsupported`] / [`TrashError::Refused`] / [`TrashError::Io`]
/// — never permanent `fs::remove_*`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsTrash;

impl OsTrash {
    /// Construct the native OS trash backend for this target.
    pub fn new() -> Self {
        Self
    }
}

impl Trash for OsTrash {
    fn move_to_trash(&self, path: &Path) -> Result<TrashMoveOutcome, TrashError> {
        #[cfg(target_os = "linux")]
        {
            move_ops::linux_trash_many(&[path.to_path_buf()])
                .pop()
                .unwrap_or_else(|| {
                    Err(TrashError::Io {
                        path: path.display().to_string(),
                        reason: "native trash returned no outcome".to_string(),
                    })
                })
        }
        #[cfg(windows)]
        {
            windows_recycle::recycle(&[path.to_owned()])
                .pop()
                .unwrap_or_else(|| {
                    Err(TrashError::Io {
                        path: path.display().to_string(),
                        reason: "Windows returned no recycle outcome".into(),
                    })
                })
        }
        #[cfg(target_os = "macos")]
        {
            trash::delete(path)
                .map_err(|err| move_ops::map_trash_crate_error(path, err))
                .map(|()| TrashMoveOutcome::MovedWithoutReceipt {
                    reason: "native trash moved the item, but macOS does not expose exact programmatic restore; recover it from the OS Trash"
                        .to_string(),
                })
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        {
            Err(TrashError::Unsupported {
                path: path.display().to_string(),
                reason: "OS trash is not available on this target".to_string(),
            })
        }
    }

    #[cfg(target_os = "linux")]
    fn has_no_trash(&self, folder: &Path) -> bool {
        crate::drives::is_on_gvfs_share(folder)
    }

    #[cfg(windows)]
    fn has_no_trash(&self, folder: &Path) -> bool {
        no_trash::windows_folder_has_no_trash(folder, |letter| {
            crate::drives::windows_drive_type(&format!("{letter}:\\"))
        })
    }

    fn move_many_to_trash(&self, paths: &[PathBuf]) -> Vec<Result<TrashMoveOutcome, TrashError>> {
        #[cfg(target_os = "linux")]
        {
            move_ops::linux_trash_many(paths)
        }
        #[cfg(windows)]
        {
            windows_recycle::recycle(paths)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            paths.iter().map(|path| self.move_to_trash(path)).collect()
        }
    }

    #[cfg(windows)]
    fn announce_changes(&self) {
        windows_recycle::announce_changes();
    }

    fn restore(&self, receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        #[cfg(target_os = "linux")]
        {
            restore::restore_native_receipt_with_policy(
                receipt,
                native_trash_undo_policy(std::env::consts::OS),
            )
        }
        #[cfg(windows)]
        {
            restore::restore_windows_receipt(receipt)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = receipt;
            let reason = match native_trash_undo_policy(std::env::consts::OS) {
                NativeTrashUndoPolicy::ManualRecovery(reason) => reason,
                NativeTrashUndoPolicy::ExactReceipt => {
                    "this platform does not expose exact native trash restore"
                }
            };
            Err(TrashRestoreError::UnsupportedReceipt {
                reason: reason.to_string(),
            })
        }
    }

    fn validate_restore(&self, receipt: &TrashReceipt) -> Result<(), TrashRestoreError> {
        #[cfg(target_os = "linux")]
        {
            restore::validate_native_receipt_with_policy(
                receipt,
                native_trash_undo_policy(std::env::consts::OS),
            )
        }
        #[cfg(windows)]
        {
            restore::validate_windows_receipt(receipt)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = receipt;
            let reason = match native_trash_undo_policy(std::env::consts::OS) {
                NativeTrashUndoPolicy::ManualRecovery(reason) => reason,
                NativeTrashUndoPolicy::ExactReceipt => {
                    "this platform does not expose exact native trash restore"
                }
            };
            Err(TrashRestoreError::UnsupportedReceipt {
                reason: reason.to_string(),
            })
        }
    }

    fn restore_item(
        &self,
        item: &TrashItemRef,
        destination: &TrashRestoreTarget,
    ) -> Result<TrashRestoreOutcome, TrashRestoreError> {
        #[cfg(target_os = "linux")]
        {
            linux::native::restore_linux(item, destination)
        }
        #[cfg(windows)]
        {
            windows_recycle::restore_windows(item, destination)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (item, destination);
            Err(TrashRestoreError::Unsupported {
                reason: unsupported_inventory_reason(std::env::consts::OS).to_string(),
            })
        }
    }

    fn validate_restore_item(
        &self,
        item: &TrashItemRef,
        destination: &TrashRestoreTarget,
    ) -> Result<PathBuf, TrashRestoreError> {
        #[cfg(target_os = "linux")]
        {
            linux::native::validate_restore_linux(item, destination)
        }
        #[cfg(windows)]
        {
            windows_recycle::validate_restore_windows(item, destination)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (item, destination);
            Err(TrashRestoreError::Unsupported {
                reason: unsupported_inventory_reason(std::env::consts::OS).to_string(),
            })
        }
    }

    fn purge_item(&self, item: &TrashItemRef) -> Result<(), TrashPurgeError> {
        #[cfg(target_os = "linux")]
        {
            linux::native::purge_linux(item)
        }
        #[cfg(windows)]
        {
            windows_recycle::purge_windows(item)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = item;
            Err(TrashPurgeError::Unsupported {
                reason: unsupported_inventory_reason(std::env::consts::OS).to_string(),
            })
        }
    }

    fn purge_many_items(
        &self,
        items: &[TrashItemRef],
        interrupted: &(dyn Fn() -> bool + Sync),
    ) -> Vec<Option<Result<(), TrashPurgeError>>> {
        #[cfg(windows)]
        {
            windows_recycle::purge_many_windows(items, interrupted)
        }
        #[cfg(not(windows))]
        {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if interrupted() {
                    out.resize_with(items.len(), || None);
                    break;
                }
                out.push(Some(self.purge_item(item)));
            }
            out
        }
    }

    fn inventory(&self) -> Option<&dyn TrashInventory> {
        Some(self)
    }
}

impl TrashInventory for OsTrash {
    fn enumerate(
        &self,
        options: &TrashEnumerateOptions,
        cancel: &AtomicBool,
        on_batch: &mut dyn FnMut(Vec<TrashInventoryItem>),
    ) -> Result<TrashEnumerationOutcome, TrashError> {
        #[cfg(target_os = "linux")]
        {
            linux::native::enumerate_linux(options, cancel, on_batch)
        }
        #[cfg(windows)]
        {
            windows_recycle::enumerate_windows(options, cancel, on_batch)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (options, cancel, on_batch);
            Ok(TrashEnumerationOutcome::Unsupported {
                reason: unsupported_inventory_reason(std::env::consts::OS).to_string(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    use super::move_ops::{discover_native_receipt, hold_linux_entry};
    #[cfg(target_os = "linux")]
    use super::restore::{
        freedesktop_trash_paths, map_native_restore_error, restore_native_receipt_with_policy,
        restore_selected_native_item_with, select_native_restore_item, NativeTrashPlatform,
        NativeTrashReceipt,
    };
    #[cfg(windows)]
    use super::restore::{ReceiptBackend, TRASH_RECEIPT_VERSION};
    use super::*;
    #[cfg(target_os = "linux")]
    use std::ffi::OsString;
    use std::fs;
    use std::path::PathBuf;

    #[cfg(target_os = "linux")]
    fn native_item(
        id: impl Into<OsString>,
        name: impl Into<OsString>,
        original_parent: impl Into<PathBuf>,
        time_deleted: i64,
    ) -> trash::TrashItem {
        trash::TrashItem {
            id: id.into(),
            name: name.into(),
            original_parent: original_parent.into(),
            time_deleted,
        }
    }

    #[test]
    fn fake_trash_atomic_move_stages_entry_at_rename_time() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("raced.txt");
        let moved_aside = dir.path().join("first-entry.txt");
        fs::write(&path, b"first entry").expect("write first entry");
        let trash = FakeTrash::new();

        let outcome = trash
            .move_to_trash_with_hook(&path, || {
                fs::rename(&path, &moved_aside)?;
                fs::write(&path, b"replacement at rename time")
            })
            .expect("atomic fake trash move");
        let TrashMoveOutcome::Restorable(receipt) = outcome else {
            panic!("exact fake must return a receipt");
        };

        assert_eq!(
            fs::read(&moved_aside).expect("read original entry"),
            b"first entry"
        );
        assert!(!path.exists(), "entry at rename time must be staged");

        trash.restore(&receipt).expect("restore exact staged entry");
        assert_eq!(
            fs::read(&path).expect("read restored replacement"),
            b"replacement at rename time"
        );
    }

    #[cfg(unix)]
    #[test]
    fn fake_trash_preserves_exact_entry_kind_and_shape() {
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::fs::{symlink, PermissionsExt};

        let dir = tempfile::tempdir().expect("tempdir");
        let trash = FakeTrash::new();

        let tree = dir.path().join("tree");
        fs::create_dir(&tree).expect("create tree");
        fs::create_dir(tree.join("nested")).expect("create nested directory");
        fs::write(tree.join("nested/child.bin"), b"nested bytes").expect("write nested file");
        fs::set_permissions(&tree, fs::Permissions::from_mode(0o750)).expect("set tree mode");
        let tree_receipt = match trash.move_to_trash(&tree).expect("trash directory") {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("exact fake returned no directory receipt: {reason}")
            }
        };
        trash.restore(&tree_receipt).expect("restore directory");
        assert_eq!(
            fs::read(tree.join("nested/child.bin")).expect("read nested file"),
            b"nested bytes"
        );
        assert_eq!(
            fs::metadata(&tree)
                .expect("tree metadata")
                .permissions()
                .mode()
                & 0o777,
            0o750
        );

        let broken = dir.path().join("broken-link");
        let missing_target = dir.path().join("missing-target");
        symlink(&missing_target, &broken).expect("create broken symlink");
        let link_receipt = match trash.move_to_trash(&broken).expect("trash broken symlink") {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("exact fake returned no symlink receipt: {reason}")
            }
        };
        trash
            .restore(&link_receipt)
            .expect("restore broken symlink");
        assert_eq!(
            fs::read_link(&broken).expect("read restored link"),
            missing_target
        );

        if cfg!(target_os = "macos") {
            return; // it refuses to create a name that is not UTF-8
        }
        let non_utf8 = dir
            .path()
            .join(std::ffi::OsString::from_vec(b"entry-\xff".to_vec()));
        fs::write(&non_utf8, b"non-UTF-8 name").expect("write non-UTF-8 fixture");
        let name_receipt = match trash
            .move_to_trash(&non_utf8)
            .expect("trash non-UTF-8 path")
        {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("exact fake returned no non-UTF-8 receipt: {reason}")
            }
        };
        trash
            .restore(&name_receipt)
            .expect("restore non-UTF-8 path");
        assert_eq!(
            fs::read(&non_utf8).expect("read non-UTF-8 fixture"),
            b"non-UTF-8 name"
        );
    }

    #[test]
    fn fake_trash_drop_removes_only_its_owned_staged_storage() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("drop-cleanup.txt");
        fs::write(&path, b"discarded fake trash entry").expect("write fixture");
        let trash = FakeTrash::new();
        trash.move_to_trash(&path).expect("stage exact entry");
        let storage_dir = {
            let guard = trash
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.staged[0].storage_dir().expect("staged disk").clone()
        };
        assert!(
            storage_dir.is_dir(),
            "private storage must exist while staged"
        );

        drop(trash);

        assert!(
            fs::symlink_metadata(&storage_dir).is_err(),
            "drop must clean its exact staged entry and empty owned directory"
        );
    }

    #[test]
    fn fake_trash_settled_restore_does_not_delete_unknown_cleanup_blocker() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settled-cleanup.txt");
        fs::write(&path, b"restored bytes").expect("write fixture");
        let trash = FakeTrash::new();
        let receipt = match trash.move_to_trash(&path).expect("stage exact entry") {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("exact fake returned no receipt: {reason}")
            }
        };
        let storage_dir = {
            let guard = trash
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.staged[0].storage_dir().expect("staged disk").clone()
        };
        let cleanup_blocker = storage_dir.join("not-owned-by-fake-trash");
        fs::write(&cleanup_blocker, b"leave me alone").expect("write cleanup blocker");

        trash
            .restore(&receipt)
            .expect("restore settles before cleanup");
        assert_eq!(
            fs::read(&path).expect("read restored entry"),
            b"restored bytes"
        );
        assert_eq!(
            fs::read(&cleanup_blocker).expect("read cleanup blocker"),
            b"leave me alone"
        );
        assert!(matches!(
            trash.restore(&receipt),
            Err(TrashRestoreError::MissingOrSpent { .. })
        ));

        drop(trash);
        assert_eq!(
            fs::read(&cleanup_blocker).expect("drop must not delete unknown blocker"),
            b"leave me alone"
        );
        fs::remove_file(&cleanup_blocker).expect("remove blocker fixture");
        fs::remove_dir(&storage_dir).expect("remove leftover fixture directory");
    }

    #[cfg(unix)]
    #[test]
    fn fake_trash_restore_refuses_broken_symlink_and_keeps_exact_entry() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("collision.txt");
        fs::write(&path, b"trashed bytes").expect("write fixture");
        let trash = FakeTrash::new();
        let receipt = match trash.move_to_trash(&path).expect("stage exact entry") {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("exact fake returned no receipt: {reason}")
            }
        };
        let missing_target = dir.path().join("missing-target");
        symlink(&missing_target, &path).expect("create broken symlink occupant");

        let collision = trash
            .restore(&receipt)
            .expect_err("broken symlink must occupy the original path");

        assert!(matches!(collision, TrashRestoreError::Collision { .. }));
        assert_eq!(fs::read_link(&path).expect("read occupant"), missing_target);
        fs::remove_file(&path).expect("remove broken symlink occupant");
        trash.restore(&receipt).expect("retry exact restore");
        assert_eq!(
            fs::read(&path).expect("read restored entry"),
            b"trashed bytes"
        );
    }

    #[test]
    fn windows_trash_undo_policy_supports_exact_receipts() {
        assert_eq!(
            native_trash_undo_policy("windows"),
            NativeTrashUndoPolicy::ExactReceipt,
            "Windows trash should arm exact receipts when PostDeleteItem identifies the item"
        );
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.contains("Undo is unavailable"),
            "fallback reason must explain why Quickthorn cannot undo: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.contains("Recycle Bin"),
            "fallback reason must point to manual recovery: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.len() <= 90
                && WINDOWS_TRASH_UNDO_UNAVAILABLE.len() <= MAX_UNAVAILABLE_REASON_BYTES,
            "fallback reason must remain bounded: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn macos_trash_restore_policy_rejects_persisted_native_receipt() {
        let parent = PathBuf::from("/home/quickthorn/Documents");
        let item = native_item("older-build-id", "report.txt", &parent, 42);
        let receipt = TrashReceipt::native(
            parent.join("report.txt"),
            NativeTrashReceipt::from_item(NativeTrashPlatform::current(), &item),
        );
        let policy = native_trash_undo_policy("macos");

        let error = restore_native_receipt_with_policy(&receipt, policy)
            .expect_err("macOS policy must reject persisted native receipts");

        assert!(matches!(
            error,
            TrashRestoreError::UnsupportedReceipt { reason }
                if reason.contains("Finder Trash")
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_atomic_restore_collision_preserves_both_sides_and_retries() {
        let dir = tempfile::tempdir().expect("tempdir");
        let trash_root = dir.path().join("trash");
        let info_dir = trash_root.join("info");
        let files_dir = trash_root.join("files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info_path = info_dir.join("stored-name.trashinfo");
        let trash_data = files_dir.join("stored-name");
        fs::write(&info_path, b"[Trash Info]\n").expect("write trash metadata");
        fs::write(&trash_data, b"trashed bytes").expect("write trash data");

        let original_parent = dir.path().join("restore-here");
        let original_path = original_parent.join("report.txt");
        let item = native_item(&info_path, "report.txt", &original_parent, 42);

        let collision = restore_selected_native_item_with(
            &item,
            &original_path,
            || fs::write(&original_path, b"concurrent occupant"),
            |path| fs::remove_file(path),
        )
        .expect_err("the last-moment occupant must win without replacement");

        assert!(matches!(collision, TrashRestoreError::Collision { .. }));
        assert_eq!(
            fs::read(&original_path).expect("read occupant"),
            b"concurrent occupant"
        );
        assert_eq!(
            fs::read(&trash_data).expect("read preserved trash data"),
            b"trashed bytes"
        );
        assert!(info_path.is_file(), "exact metadata must remain for retry");

        fs::remove_file(&original_path).expect("free original path");
        restore_selected_native_item_with(
            &item,
            &original_path,
            || Ok(()),
            |path| fs::remove_file(path),
        )
        .expect("retry with a vacant destination must restore");

        assert_eq!(
            fs::read(&original_path).expect("read restored data"),
            b"trashed bytes"
        );
        assert!(
            !trash_data.exists(),
            "trash data must have moved exactly once"
        );
        assert!(
            !info_path.exists(),
            "exact metadata must be removed after restore"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_atomic_restore_rejects_malformed_id_without_lossy_conversion() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        let malformed = [
            PathBuf::from("relative/info/item.trashinfo"),
            PathBuf::from("/trash/not-info/item.trashinfo"),
            PathBuf::from("/trash/files/../info/item.trashinfo"),
            PathBuf::from("/trash/info/.trashinfo"),
        ];
        for id in malformed {
            let item = native_item(id, "report.txt", "/restore", 42);
            assert!(
                matches!(
                    freedesktop_trash_paths(&item),
                    Err(TrashRestoreError::UnsupportedReceipt { .. })
                ),
                "malformed ID must fail closed: {:?}",
                item.id
            );
        }

        let mut id = b"/trash/info/stored-".to_vec();
        id.push(0xff);
        id.extend_from_slice(b".trashinfo");
        let item = native_item(
            std::ffi::OsString::from_vec(id),
            "report.txt",
            "/restore",
            42,
        );
        let paths = freedesktop_trash_paths(&item).expect("non-UTF-8 ID must stay supported");

        assert_eq!(
            paths
                .data
                .file_name()
                .expect("derived data name")
                .as_bytes(),
            b"stored-\xff"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_atomic_restore_metadata_cleanup_failure_rolls_back_for_retry() {
        let dir = tempfile::tempdir().expect("tempdir");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info_path = info_dir.join("stored.trashinfo");
        let trash_data = files_dir.join("stored");
        fs::write(&info_path, b"exact metadata").expect("write metadata");
        fs::write(&trash_data, b"trashed bytes").expect("write data");

        let original_parent = dir.path().join("restore-here");
        let original_path = original_parent.join("report.txt");
        let item = native_item(&info_path, "report.txt", &original_parent, 42);

        let cleanup_error = restore_selected_native_item_with(
            &item,
            &original_path,
            || Ok(()),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected metadata cleanup refusal",
                ))
            },
        )
        .expect_err("safe rollback must report that restore needs a retry");

        assert!(matches!(cleanup_error, TrashRestoreError::Io { .. }));
        assert!(
            !original_path.exists(),
            "failed cleanup must roll data back"
        );
        assert_eq!(
            fs::read(&trash_data).expect("read rolled-back data"),
            b"trashed bytes"
        );
        assert_eq!(
            fs::read(&info_path).expect("read exact metadata"),
            b"exact metadata"
        );

        restore_selected_native_item_with(
            &item,
            &original_path,
            || Ok(()),
            |path| fs::remove_file(path),
        )
        .expect("retry must restore after cleanup works");
        assert_eq!(
            fs::read(&original_path).expect("read restored data"),
            b"trashed bytes"
        );
        assert!(!info_path.exists(), "only exact metadata must be removed");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_atomic_restore_settles_success_when_cleanup_cannot_roll_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info_path = info_dir.join("stored.trashinfo");
        let trash_data = files_dir.join("stored");
        fs::write(&info_path, b"exact metadata").expect("write metadata");
        fs::write(&trash_data, b"trashed bytes").expect("write data");

        let original_parent = dir.path().join("restore-here");
        let original_path = original_parent.join("report.txt");
        let item = native_item(&info_path, "report.txt", &original_parent, 42);

        restore_selected_native_item_with(
            &item,
            &original_path,
            || Ok(()),
            |_| {
                fs::write(&trash_data, b"unexpected replacement")?;
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "injected metadata cleanup refusal",
                ))
            },
        )
        .expect("settled publication must consume the receipt instead of inviting a retry");

        assert_eq!(
            fs::read(&original_path).expect("read settled restore"),
            b"trashed bytes"
        );
        assert_eq!(
            fs::read(&trash_data).expect("read rollback blocker"),
            b"unexpected replacement"
        );
        assert!(
            info_path.is_file(),
            "failed metadata cleanup is an OS-trash orphan, not a retryable Quickthorn restore"
        );
    }

    /// Successful trash must remove the path from its original location and
    /// record the move so later engine tests can assert what was trashed.
    #[test]
    fn fake_trash_success_removes_path_and_records_move() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("report.txt");
        fs::write(&path, b"fixture-bytes-for-trash").expect("write fixture");
        assert!(path.is_file(), "precondition: fixture must exist");

        let trash = FakeTrash::new();
        trash
            .move_to_trash(&path)
            .expect("supported path should trash");

        assert!(
            !path.exists(),
            "successful trash must remove the path from its original location"
        );
        let moved = trash.moved_paths();
        assert_eq!(
            moved,
            vec![path],
            "FakeTrash must record the successful move"
        );
    }

    /// Refused paths stay put, return a typed Refused error, and are not
    /// recorded among successful moves.
    #[test]
    fn fake_trash_refused_path_keeps_file_and_does_not_record_move() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("secret.key");
        let contents = b"do-not-delete-me";
        fs::write(&path, contents).expect("write fixture");

        let trash = FakeTrash::new();
        trash.refuse_path(&path);

        let err = trash
            .move_to_trash(&path)
            .expect_err("configured refuse must fail");
        match err {
            TrashError::Refused {
                path: err_path,
                reason,
            } => {
                assert_eq!(err_path, path.display().to_string());
                assert!(
                    reason.to_lowercase().contains("refuse"),
                    "reason should name the refusal, got: {reason}"
                );
            }
            other => panic!("expected TrashError::Refused, got {other:?}"),
        }

        assert!(
            path.is_file(),
            "refused trash must leave the path at its original location"
        );
        assert_eq!(
            fs::read(&path).expect("read after refuse"),
            contents,
            "refused trash must not alter file contents"
        );
        assert!(
            trash.moved_paths().is_empty(),
            "refused path must not be recorded as a successful move"
        );
    }

    /// After a successful trash, restore must put the path back with the
    /// same contents the fixture had.
    #[test]
    fn fake_trash_restore_after_trash_brings_path_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("notes.md");
        let contents = b"restore-me-please";
        fs::write(&path, contents).expect("write fixture");

        let trash = FakeTrash::new();
        trash
            .move_to_trash(&path)
            .expect("supported path should trash");
        assert!(
            !path.exists(),
            "precondition: path must be gone after trash"
        );

        trash.restore_path(&path).expect("restore after trash");

        assert!(
            path.is_file(),
            "restore must put the path back at the original location"
        );
        assert_eq!(
            fs::read(&path).expect("read restored"),
            contents,
            "restored contents must match the original fixture"
        );
        assert!(
            trash.moved_paths().is_empty(),
            "restore should clear the path from the successful-move record"
        );
    }

    /// Error displays must name the path and reason so a surfaced failure is
    /// actionable (fail-closed messaging for the engine / UI).
    #[test]
    fn trash_unsupported_display_names_path_and_reason() {
        let path = "/mnt/network/report.pdf";
        let reason = "volume does not support trash";
        let err = TrashError::Unsupported {
            path: path.to_string(),
            reason: reason.to_string(),
        };
        let msg = err.to_string();
        assert!(
            msg.contains(path),
            "Unsupported display should name the path, got: {msg}"
        );
        assert!(
            msg.contains(reason),
            "Unsupported display should carry the reason, got: {msg}"
        );
        assert!(
            msg.to_lowercase().contains("unsupported")
                || msg.to_lowercase().contains("cannot trash"),
            "Unsupported display should signal trash failure, got: {msg}"
        );
    }

    #[test]
    fn trash_refused_display_names_path_and_reason() {
        let path = "/home/user/secret.key";
        let reason = "permission denied";
        let err = TrashError::Refused {
            path: path.to_string(),
            reason: reason.to_string(),
        };
        let msg = err.to_string();
        assert!(
            msg.contains(path),
            "Refused display should name the path, got: {msg}"
        );
        assert!(
            msg.contains(reason),
            "Refused display should carry the reason, got: {msg}"
        );
        assert!(
            msg.to_lowercase().contains("refused") || msg.to_lowercase().contains("cannot trash"),
            "Refused display should signal trash failure, got: {msg}"
        );
    }

    #[test]
    fn trash_io_display_names_path_and_reason() {
        let path = "/tmp/busy.bin";
        let reason = "device busy";
        let err = TrashError::Io {
            path: path.to_string(),
            reason: reason.to_string(),
        };
        let msg = err.to_string();
        assert!(
            msg.contains(path),
            "Io display should name the path, got: {msg}"
        );
        assert!(
            msg.contains(reason),
            "Io display should carry the reason, got: {msg}"
        );
        assert!(
            msg.to_lowercase().contains("cannot trash"),
            "Io display should signal trash failure, got: {msg}"
        );
    }

    /// Compile-time + runtime proof that [`Trash`] is object-safe and
    /// `Send + Sync` like [`crate::drives::DriveProbe`], via a tiny refuse-all
    /// double (orthogonal to [`FakeTrash`] recoverability covered above).
    #[test]
    fn trash_trait_is_injectable_as_dyn_send_sync() {
        struct RefuseAll;

        impl Trash for RefuseAll {
            fn move_to_trash(&self, path: &Path) -> Result<TrashMoveOutcome, TrashError> {
                Err(TrashError::Refused {
                    path: path.display().to_string(),
                    reason: "test double refuses all paths".to_string(),
                })
            }
        }

        let trash: Box<dyn Trash> = Box::new(RefuseAll);
        // Prove Send + Sync by moving across a thread boundary.
        let handle = std::thread::spawn(move || {
            let target = PathBuf::from("/tmp/quickthorn-trash-trait-fixture.txt");
            trash.move_to_trash(&target)
        });
        let result = handle.join().expect("thread should not panic");
        let err = result.expect_err("RefuseAll must refuse");
        match err {
            TrashError::Refused { path, reason } => {
                assert_eq!(path, "/tmp/quickthorn-trash-trait-fixture.txt");
                assert!(
                    reason.contains("refuses"),
                    "reason should come from the double, got: {reason}"
                );
            }
            other => panic!("expected Refused from test double, got {other:?}"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn missing_verbatim_trash_target_reports_a_normal_drive_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().canonicalize().unwrap().join("missing.zip");
        let err = OsTrash.move_to_trash(&missing).unwrap_err();
        assert!(!err.to_string().contains(r"\\?\"), "{err}");
    }

    /// Missing path must yield a typed error (not success, not panic). The
    /// non-existent path stays non-existent — fail closed without fabricating
    /// a delete.
    #[test]
    fn os_trash_missing_path_returns_typed_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("never-created.txt");
        assert!(
            !missing.exists(),
            "precondition: fixture path must not exist"
        );

        let trash = OsTrash::new();
        let err = trash
            .move_to_trash(&missing)
            .expect_err("missing path must not succeed");

        match &err {
            TrashError::Unsupported { path, reason }
            | TrashError::Refused { path, reason }
            | TrashError::Io { path, reason } => {
                assert_eq!(path.as_str(), missing.display().to_string());
                assert!(
                    !reason.is_empty(),
                    "error reason must be actionable, got empty"
                );
            }
        }
        assert!(
            !missing.exists(),
            "missing path must still be absent after fail-closed trash"
        );
    }

    /// When the OS trash call fails for an existing path, that path must remain
    /// (never fall through to permanent delete).
    #[test]
    fn os_trash_failure_keeps_existing_path() {
        // Filesystem roots are rejected by the trash crate (`TargetedRoot`)
        // without removing them — a controlled existing path we can refuse.
        let root: &Path = if cfg!(windows) {
            Path::new(r"C:\")
        } else {
            Path::new("/")
        };
        assert!(
            root.exists(),
            "precondition: filesystem root must exist on this host"
        );

        let trash = OsTrash::new();
        let err = trash
            .move_to_trash(root)
            .expect_err("trashing filesystem root must fail closed");
        match &err {
            TrashError::Unsupported { path, reason }
            | TrashError::Refused { path, reason }
            | TrashError::Io { path, reason } => {
                assert_eq!(path.as_str(), root.display().to_string());
                assert!(
                    !reason.is_empty(),
                    "error reason must be actionable, got empty"
                );
            }
        }

        assert!(
            root.exists(),
            "refused trash must leave the path at its original location"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_discovers_one_new_exact_item_and_excludes_old_twin() {
        let dir = tempfile::tempdir().expect("tempdir");
        let parent = dir.path().join("original");
        fs::create_dir(&parent).expect("create original parent");
        let original = parent.join("report.txt");
        fs::write(&original, b"exact source").expect("write source");
        let held = hold_linux_entry(&original).expect("hold source");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let old_info = info_dir.join("old-id.trashinfo");
        let new_info = info_dir.join("new-id.trashinfo");
        let unrelated_info = info_dir.join("other-id.trashinfo");
        fs::write(&old_info, b"old metadata").expect("write old metadata");
        fs::write(&new_info, b"new metadata").expect("write new metadata");
        fs::write(&unrelated_info, b"other metadata").expect("write other metadata");
        fs::write(files_dir.join("old-id"), b"old twin").expect("write old twin");
        fs::rename(&original, files_dir.join("new-id")).expect("rename exact source");
        fs::write(files_dir.join("other-id"), b"unrelated").expect("write unrelated");
        let old_twin = native_item(&old_info, "report.txt", &parent, 10);
        let new_exact = native_item(&new_info, "report.txt", &parent, 20);
        let unrelated = native_item(&unrelated_info, "other.txt", &parent, 30);
        let before = vec![old_twin.clone()];
        let after = vec![old_twin, unrelated, new_exact.clone()];

        let receipt = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Ok(&before),
            Ok(&after),
        )
        .expect("one new exact item must yield a receipt");

        assert_eq!(receipt.id, new_exact.id);
        assert_eq!(receipt.name, new_exact.name);
        assert_eq!(receipt.original_parent, new_exact.original_parent);
        assert_eq!(receipt.time_deleted, new_exact.time_deleted);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_identity_rejects_same_path_different_inode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original_parent = dir.path().join("original");
        fs::create_dir(&original_parent).expect("create original parent");
        let original = original_parent.join("report.txt");
        fs::write(&original, b"entry Quickthorn asked to trash").expect("write source");
        let held = hold_linux_entry(&original).expect("hold exact source identity");

        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info = info_dir.join("new-id.trashinfo");
        fs::write(&info, b"[Trash Info]\n").expect("write metadata");
        fs::write(files_dir.join("new-id"), b"different concurrent inode")
            .expect("write different candidate");
        let candidate = native_item(&info, "report.txt", &original_parent, 42);
        let before: Vec<trash::TrashItem> = Vec::new();
        let after = vec![candidate];

        let reason = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Ok(&before),
            Ok(&after),
        )
        .expect_err("same path and new ID must not substitute for the held inode");

        assert!(
            reason.contains(LINUX_TRASH_UNDO_RECOVERY_HINT),
            "reason must explain the safe downgrade: {reason}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_identity_accepts_exact_renamed_directory_and_symlink() {
        use std::os::unix::ffi::OsStringExt;
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let empty: Vec<trash::TrashItem> = Vec::new();

        let original_parent = dir.path().join("original");
        fs::create_dir(&original_parent).expect("create original parent");
        let tree = original_parent.join("tree");
        fs::create_dir(&tree).expect("create tree");
        fs::write(tree.join("child"), b"nested bytes").expect("write nested file");
        let held_tree = hold_linux_entry(&tree).expect("hold directory identity");
        let tree_info = info_dir.join("tree-id.trashinfo");
        fs::write(&tree_info, b"tree metadata").expect("write tree metadata");
        fs::rename(&tree, files_dir.join("tree-id")).expect("rename exact directory");
        let tree_item = native_item(&tree_info, "tree", &original_parent, 42);
        let tree_after = vec![tree_item.clone()];
        let tree_receipt = discover_native_receipt(
            &tree,
            NativeTrashPlatform::current(),
            Ok(&held_tree),
            Ok(&empty),
            Ok(&tree_after),
        )
        .expect("renamed directory identity must match");
        assert_eq!(tree_receipt.id, tree_item.id);

        let link_name = std::ffi::OsString::from_vec(b"broken-\xff".to_vec());
        let link = original_parent.join(&link_name);
        symlink(original_parent.join("missing-target"), &link).expect("create broken symlink");
        let held_link = hold_linux_entry(&link).expect("hold symlink without following");
        let info_name = std::ffi::OsString::from_vec(b"link-\xfe.trashinfo".to_vec());
        let data_name = std::ffi::OsString::from_vec(b"link-\xfe".to_vec());
        let link_info = info_dir.join(info_name);
        fs::write(&link_info, b"link metadata").expect("write link metadata");
        fs::rename(&link, files_dir.join(data_name)).expect("rename exact symlink");
        let link_item = native_item(&link_info, link_name, &original_parent, 43);
        let link_after = vec![link_item.clone()];
        let link_receipt = discover_native_receipt(
            &link,
            NativeTrashPlatform::current(),
            Ok(&held_link),
            Ok(&empty),
            Ok(&link_after),
        )
        .expect("renamed non-UTF-8 broken symlink identity must match");
        assert_eq!(link_receipt.id, link_item.id);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_identity_rejects_removed_or_substituted_candidate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original_parent = dir.path().join("original");
        fs::create_dir(&original_parent).expect("create original parent");
        let original = original_parent.join("report.txt");
        fs::write(&original, b"exact source").expect("write source");
        let held = hold_linux_entry(&original).expect("hold exact source");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info = info_dir.join("candidate.trashinfo");
        let data = files_dir.join("candidate");
        fs::write(&info, b"metadata").expect("write metadata");
        fs::rename(&original, &data).expect("rename exact source");
        let candidate = native_item(&info, "report.txt", &original_parent, 42);
        let before: Vec<trash::TrashItem> = Vec::new();
        let after = vec![candidate];

        fs::remove_file(&data).expect("remove exact candidate");
        assert!(
            discover_native_receipt(
                &original,
                NativeTrashPlatform::current(),
                Ok(&held),
                Ok(&before),
                Ok(&after),
            )
            .is_err(),
            "vanished exact candidate must be non-restorable"
        );

        fs::write(&data, b"substituted inode").expect("write substitute");
        assert!(
            discover_native_receipt(
                &original,
                NativeTrashPlatform::current(),
                Ok(&held),
                Ok(&before),
                Ok(&after),
            )
            .is_err(),
            "substituted same-path candidate must be non-restorable"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_discovery_refuses_missing_twins_and_inventory_failures() {
        let dir = tempfile::tempdir().expect("tempdir");
        let parent = dir.path().join("original");
        fs::create_dir(&parent).expect("create original parent");
        let original = parent.join("report.txt");
        fs::write(&original, b"exact source").expect("write source");
        let held = hold_linux_entry(&original).expect("hold source");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let first_info = info_dir.join("first-new-id.trashinfo");
        let second_info = info_dir.join("second-new-id.trashinfo");
        fs::write(&first_info, b"first metadata").expect("write first metadata");
        fs::write(&second_info, b"second metadata").expect("write second metadata");
        let first_data = files_dir.join("first-new-id");
        fs::rename(&original, &first_data).expect("rename exact source");
        fs::hard_link(&first_data, files_dir.join("second-new-id"))
            .expect("create same-inode twin");
        let first = native_item(&first_info, "report.txt", &parent, 20);
        let second = native_item(&second_info, "report.txt", &parent, 21);
        let empty: Vec<trash::TrashItem> = Vec::new();
        let twins = vec![first, second];

        let missing = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Ok(&empty),
            Ok(&empty),
        )
        .expect_err("zero new exact items must not be guessed");
        assert!(
            missing.contains(LINUX_TRASH_UNDO_RECOVERY_HINT),
            "unexpected reason: {missing}"
        );

        let ambiguous = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Ok(&empty),
            Ok(&twins),
        )
        .expect_err("multiple new exact items must not be guessed");
        assert!(
            ambiguous.contains(LINUX_TRASH_UNDO_RECOVERY_HINT),
            "unexpected reason: {ambiguous}"
        );

        let before_failed = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Err("pre-list refused"),
            Ok(&twins),
        )
        .expect_err("failed pre-list must never use the post-list alone");
        assert!(
            before_failed.contains("pre-list refused"),
            "unexpected reason: {before_failed}"
        );

        let after_failed = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Ok(&held),
            Ok(&empty),
            Err("post-list refused"),
        )
        .expect_err("failed post-list must be non-restorable");
        assert!(
            after_failed.contains("post-list refused"),
            "unexpected reason: {after_failed}"
        );

        let identity_failed = discover_native_receipt(
            &original,
            NativeTrashPlatform::current(),
            Err("O_PATH open refused"),
            Ok(&empty),
            Ok(&twins),
        )
        .expect_err("failed identity capture must never use inventory alone");
        assert!(
            identity_failed.contains("O_PATH open refused"),
            "unexpected reason: {identity_failed}"
        );

        for reason in [
            missing,
            ambiguous,
            before_failed,
            after_failed,
            identity_failed,
        ] {
            assert!(
                reason.len() <= MAX_UNAVAILABLE_REASON_BYTES,
                "non-restorable reason must remain bounded: {reason}"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_json_round_trip_preserves_non_utf8_unix_identity() {
        use std::os::unix::ffi::OsStringExt;

        let id = OsString::from_vec(b"/trash/info/item-\xFF.trashinfo".to_vec());
        let name = OsString::from_vec(b"report-\xFE.bin".to_vec());
        let parent = PathBuf::from(OsString::from_vec(b"/home/quickthorn/parent-\xFD".to_vec()));
        let original = parent.join(&name);
        let receipt = TrashReceipt::native(
            original,
            NativeTrashReceipt::from_item(
                NativeTrashPlatform::current(),
                &native_item(id, name, parent, 1_725_000_123),
            ),
        );

        let json = serde_json::to_vec(&receipt).expect("serialize native receipt");
        let decoded: TrashReceipt =
            serde_json::from_slice(&json).expect("deserialize native receipt");

        assert_eq!(decoded, receipt);
    }

    #[cfg(windows)]
    #[test]
    fn windows_persisted_native_receipt_stays_unsupported() {
        let old_identity = serde_json::json!({
            "platform": "windows",
            "id": { "encoding": "windows-wide", "units": [58, 105, 100] },
            "name": { "encoding": "windows-wide", "units": [114, 101, 112, 111, 114, 116] },
            "original_parent": { "encoding": "windows-wide", "units": [67, 58, 92] },
            "time_deleted": 1_725_000_123_i64,
        });
        let wire = serde_json::json!({
            "version": TRASH_RECEIPT_VERSION,
            "original_path": {
                "encoding": "windows-wide",
                "units": [67, 58, 92, 114, 101, 112, 111, 114, 116],
            },
            "backend": "os-trash",
            "identity": serde_json::to_string(&old_identity).expect("serialize old identity"),
        });

        let receipt: TrashReceipt =
            serde_json::from_value(wire).expect("older native receipt must remain readable");
        assert!(matches!(
            receipt.backend,
            ReceiptBackend::Unsupported { ref backend, .. } if backend == "os-trash"
        ));

        let error = OsTrash::new()
            .restore(&receipt)
            .expect_err("deserialization must fail closed on legacy Windows receipts");
        assert!(matches!(
            error,
            TrashRestoreError::UnsupportedReceipt { .. }
        ));
    }

    #[test]
    fn non_receipt_trash_undo_reasons_name_trash_view_and_finder() {
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.contains("Trash in Quickthorn"),
            "Windows fallback reason must name Quickthorn's Trash view: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.contains("Recycle Bin"),
            "Windows fallback reason must name the Recycle Bin: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
        assert!(
            WINDOWS_TRASH_UNDO_UNAVAILABLE.len() <= 90,
            "Windows fallback reason must stay concise: {WINDOWS_TRASH_UNDO_UNAVAILABLE}"
        );
        match native_trash_undo_policy("macos") {
            NativeTrashUndoPolicy::ManualRecovery(reason) => {
                assert!(
                    reason.contains("Finder Trash"),
                    "macOS reason must name Finder Trash: {reason}"
                );
                assert!(
                    reason.len() <= 90,
                    "macOS reason must stay concise: {reason}"
                );
            }
            other => panic!("expected macOS manual recovery, got {other:?}"),
        }
        assert!(
            LINUX_TRASH_UNDO_RECOVERY_HINT.contains("Trash in Quickthorn"),
            "Linux recovery hint must name Trash in Quickthorn"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_os_trash_returns_exact_restorable_receipt_and_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dunce::simplified(&dir.path().canonicalize().expect("canonicalize"))
            .join("windows-restorable.txt");
        let payload = b"windows exact recycle bin undo fixture";
        fs::write(&path, payload).expect("write fixture");

        let trash = OsTrash::new();
        let outcome = trash
            .move_to_trash(&path)
            .expect("Windows Recycle Bin move should succeed");

        let receipt = match outcome {
            TrashMoveOutcome::Restorable(receipt) => receipt,
            TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                panic!("expected exact Windows trash receipt, got fallback: {reason}")
            }
        };
        assert!(!path.exists(), "successful trash must remove the source");
        assert_eq!(receipt.original_path(), path);

        // Receipt must survive JSON serialization across restarts.
        let serialized = serde_json::to_vec(&receipt).expect("serialize Windows receipt");
        let decoded: TrashReceipt =
            serde_json::from_slice(&serialized).expect("deserialize Windows receipt");
        assert_eq!(decoded, receipt);

        // Preflight validation must succeed without restoring.
        trash
            .validate_restore(&decoded)
            .expect("validate exact Windows receipt");
        assert!(!path.exists(), "validate_restore must not restore");

        // Occupied destination must refuse with Collision and keep the Recycle Bin item intact.
        fs::write(&path, b"occupant").expect("write occupant");
        let collision = trash
            .restore(&decoded)
            .expect_err("occupied destination must refuse");
        assert!(matches!(collision, TrashRestoreError::Collision { .. }));
        assert_eq!(fs::read(&path).expect("read occupant"), b"occupant");
        fs::remove_file(&path).expect("clear occupant");

        // Retrying restore puts the exact file back and spends the receipt.
        trash
            .restore(&decoded)
            .expect("restore exact Windows trash receipt");
        assert_eq!(fs::read(&path).expect("read restored file"), payload);

        let spent = trash
            .restore(&decoded)
            .expect_err("restored receipt must be spent");
        assert!(matches!(spent, TrashRestoreError::MissingOrSpent { .. }));
    }

    #[cfg(windows)]
    #[test]
    fn windows_os_trash_move_many_returns_exact_receipts_for_each_item() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canon = dir.path().canonicalize().expect("canonicalize");
        let root = dunce::simplified(&canon);
        let first = root.join("batch-a.txt");
        let second = root.join("batch-b.txt");
        fs::write(&first, b"first batch payload").expect("write first");
        fs::write(&second, b"second batch payload").expect("write second");

        let trash = OsTrash::new();
        let outcomes = trash.move_many_to_trash(&[first.clone(), second.clone()]);
        assert_eq!(outcomes.len(), 2);
        let receipts: Vec<TrashReceipt> = outcomes
            .into_iter()
            .map(|res| match res.expect("batch recycle item") {
                TrashMoveOutcome::Restorable(receipt) => receipt,
                TrashMoveOutcome::MovedWithoutReceipt { reason } => {
                    panic!("expected exact Windows batch receipt: {reason}")
                }
            })
            .collect();
        assert!(!first.exists() && !second.exists());

        trash
            .restore(&receipts[0])
            .expect("restore first batch item");
        trash
            .restore(&receipts[1])
            .expect("restore second batch item");
        assert_eq!(
            fs::read(&first).expect("first restored"),
            b"first batch payload"
        );
        assert_eq!(
            fs::read(&second).expect("second restored"),
            b"second batch payload"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_restore_inventory_requires_one_exact_matching_id() {
        let parent = PathBuf::from("/home/quickthorn/Documents");
        let expected = native_item("exact-id", "report.txt", &parent, 42);
        let receipt = NativeTrashReceipt::from_item(NativeTrashPlatform::current(), &expected);

        let selected = select_native_restore_item(&receipt, std::slice::from_ref(&expected))
            .expect("one exact current item must be selected");
        assert_eq!(selected.id, expected.id);

        let missing = select_native_restore_item(&receipt, &[])
            .expect_err("a missing exact ID must be stale");
        assert!(matches!(missing, TrashRestoreError::MissingOrSpent { .. }));

        let mismatched = native_item("exact-id", "renamed.txt", &parent, 42);
        let mismatch = select_native_restore_item(&receipt, &[mismatched])
            .expect_err("same ID with changed metadata must fail closed");
        assert!(matches!(
            mismatch,
            TrashRestoreError::UnsupportedReceipt { .. }
        ));

        let duplicates = vec![expected.clone(), expected];
        let duplicate = select_native_restore_item(&receipt, &duplicates)
            .expect_err("duplicate exact IDs must be ambiguous");
        assert!(matches!(duplicate, TrashRestoreError::Ambiguous { .. }));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_spent_identity_wins_over_restored_path_collision() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("restored.txt");
        let parent = path.parent().expect("fixture parent");
        let item = native_item("spent-id", "restored.txt", parent, 42);
        let receipt = NativeTrashReceipt::from_item(NativeTrashPlatform::current(), &item);
        fs::write(&path, b"already restored").expect("write restored fixture");

        let spent = select_native_restore_item(&receipt, &[])
            .expect_err("missing exact identity must report stale before path collision");
        assert!(matches!(spent, TrashRestoreError::MissingOrSpent { .. }));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_broken_symlink_destination_refuses_atomically() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");
        let info_dir = dir.path().join("trash/info");
        let files_dir = dir.path().join("trash/files");
        fs::create_dir_all(&info_dir).expect("create info directory");
        fs::create_dir_all(&files_dir).expect("create files directory");
        let info_path = info_dir.join("stored.trashinfo");
        let trash_data = files_dir.join("stored");
        fs::write(&info_path, b"[Trash Info]\n").expect("write metadata");
        fs::write(&trash_data, b"trashed bytes").expect("write data");

        let broken = dir.path().join("broken-link");
        symlink(dir.path().join("missing-target"), &broken).expect("create broken symlink");
        assert!(!broken.exists(), "fixture symlink target must be missing");
        let item = native_item(
            &info_path,
            "broken-link",
            broken.parent().expect("fixture parent"),
            42,
        );

        let error = restore_selected_native_item_with(
            &item,
            &broken,
            || Ok(()),
            |path| fs::remove_file(path),
        )
        .expect_err("a broken symlink node must collide");

        assert!(matches!(error, TrashRestoreError::Collision { .. }));
        assert!(
            fs::symlink_metadata(&broken).is_ok(),
            "collision must leave the broken symlink untouched"
        );
        assert_eq!(
            fs::read(&trash_data).expect("read trash data"),
            b"trashed bytes"
        );
        assert!(info_path.is_file(), "metadata must remain for retry");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn os_receipt_restore_error_mapping_is_typed() {
        let path = PathBuf::from("/home/quickthorn/Documents/report.txt");

        let collision = map_native_restore_error(
            &path,
            trash::Error::RestoreCollision {
                path: path.clone(),
                remaining_items: Vec::new(),
            },
        );
        assert!(matches!(collision, TrashRestoreError::Collision { .. }));

        let twins = map_native_restore_error(
            &path,
            trash::Error::RestoreTwins {
                path: path.clone(),
                items: Vec::new(),
            },
        );
        assert!(matches!(twins, TrashRestoreError::Ambiguous { .. }));

        let refused = map_native_restore_error(&path, trash::Error::TargetedRoot);
        assert!(matches!(refused, TrashRestoreError::Refused { .. }));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn os_receipt_macos_branch_is_explicitly_unsupported() {
        let receipt = TrashReceipt::fake(PathBuf::from("/tmp/item"), 1, 1, None);
        let error = OsTrash::new()
            .restore(&receipt)
            .expect_err("macOS has no list/restore API in trash::os_limited");
        assert!(matches!(
            error,
            TrashRestoreError::UnsupportedReceipt { .. }
        ));
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    #[test]
    fn os_receipt_other_platform_branch_is_explicitly_unsupported() {
        let receipt = TrashReceipt::fake(PathBuf::from("/tmp/item"), 1, 1, None);
        let error = OsTrash::new()
            .restore(&receipt)
            .expect_err("unsupported targets cannot restore native trash receipts");
        assert!(matches!(
            error,
            TrashRestoreError::UnsupportedReceipt { .. }
        ));
    }

    /// Grouped Recycle Bin move: every present path goes in one shell call and
    /// is reported moved; a path absent beforehand keeps its own typed error
    /// instead of being counted as moved because it is gone afterwards.
    #[cfg(windows)]
    #[test]
    fn os_trash_many_moves_present_paths_and_types_the_missing_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut paths: Vec<PathBuf> = (0..3)
            .map(|i| {
                let path = dir.path().join(format!("group-{i}.txt"));
                fs::write(&path, b"x").expect("write fixture");
                path
            })
            .collect();
        paths.insert(1, dir.path().join("never-existed.txt"));

        let trash = OsTrash::new();
        let results = trash.move_many_to_trash(&paths);

        assert_eq!(results.len(), paths.len());
        for (path, result) in paths.iter().zip(&results) {
            if path.ends_with("never-existed.txt") {
                assert!(result.is_err(), "a missing path is not a move: {result:?}");
            } else {
                let Ok(TrashMoveOutcome::Restorable(receipt)) = result else {
                    panic!("expected exact Windows receipt, got: {result:?}");
                };
                assert!(!path.exists(), "moved paths leave their original location");
                trash
                    .restore(receipt)
                    .expect("restoring grouped Windows receipt cleans up Recycle Bin");
                assert!(
                    path.exists(),
                    "restored grouped item returns to original path"
                );
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_os_trash_restores_exact_directory_tree_and_twins() {
        let dir = tempfile::tempdir().expect("tempdir");
        let canon = dir.path().canonicalize().expect("canonicalize");
        let root = dunce::simplified(&canon);
        let trash = OsTrash::new();

        // 1. Directory tree with nested file.
        let folder = root.join("folder-tree");
        fs::create_dir_all(folder.join("sub")).expect("create folder tree");
        fs::write(folder.join("sub/nested.txt"), b"nested folder payload").expect("write nested");
        let TrashMoveOutcome::Restorable(folder_receipt) = trash
            .move_to_trash(&folder)
            .expect("recycle directory tree")
        else {
            panic!("expected exact Windows directory receipt");
        };
        assert!(!folder.exists());
        trash
            .restore(&folder_receipt)
            .expect("restore directory tree");
        assert_eq!(
            fs::read(folder.join("sub/nested.txt")).expect("read restored nested file"),
            b"nested folder payload"
        );

        // 2. Same-path twins: two distinct deletions from the exact same path must
        // each restore their own exact payload without ambiguity.
        let twin = root.join("twin.txt");
        fs::write(&twin, b"first twin bytes").expect("write first twin");
        let TrashMoveOutcome::Restorable(first) =
            trash.move_to_trash(&twin).expect("recycle first twin")
        else {
            panic!("expected exact receipt for first twin");
        };
        fs::write(&twin, b"second twin bytes").expect("write second twin");
        let TrashMoveOutcome::Restorable(second) =
            trash.move_to_trash(&twin).expect("recycle second twin")
        else {
            panic!("expected exact receipt for second twin");
        };

        trash.restore(&first).expect("restore first twin");
        assert_eq!(
            fs::read(&twin).expect("read first twin"),
            b"first twin bytes"
        );
        fs::remove_file(&twin).expect("free path for second twin");
        trash.restore(&second).expect("restore second twin");
        assert_eq!(
            fs::read(&twin).expect("read second twin"),
            b"second twin bytes"
        );
    }

    /// Timing probe, not a gate: per-path vs grouped trash of the same number
    /// of small files. `cargo test -p quickthorn-platform --lib trash_group_timing
    /// -- --ignored --nocapture`. Leaves its files in the Recycle Bin.
    #[cfg(windows)]
    #[test]
    #[ignore = "timing probe; fills the Recycle Bin"]
    fn trash_group_timing_probe() {
        const N: usize = 200;
        let dir = tempfile::tempdir().expect("tempdir");
        let make = |tag: &str| -> Vec<PathBuf> {
            (0..N)
                .map(|i| {
                    let path = dir.path().join(format!("{tag}-{i}.txt"));
                    fs::write(&path, b"x").expect("write fixture");
                    path
                })
                .collect()
        };
        let trash = OsTrash::new();
        let single = make("single");
        let started = std::time::Instant::now();
        for path in &single {
            trash.move_to_trash(path).expect("per-path trash");
        }
        let per_path = started.elapsed();
        let grouped_paths = make("grouped");
        let started = std::time::Instant::now();
        assert!(trash
            .move_many_to_trash(&grouped_paths)
            .iter()
            .all(Result::is_ok));
        let grouped = started.elapsed();
        println!("{N} files: per-path {per_path:?}, grouped {grouped:?}");
    }

    /// Live smoke: trash a tempfile on this host. Success ⇒ original gone.
    /// Unsupported/refused ⇒ typed error and path remains (fail closed). Never
    /// silent skip.
    #[test]
    fn os_trash_smoke_tempfile_or_fail_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("smoke.txt");
        let contents = b"os-trash-smoke-fixture";
        fs::write(&path, contents).expect("write fixture");
        assert!(path.is_file(), "precondition: fixture must exist");

        let trash = OsTrash::new();
        match trash.move_to_trash(&path) {
            Ok(TrashMoveOutcome::Restorable(receipt)) => {
                assert!(
                    !path.exists(),
                    "successful OS trash must remove the path from its original location"
                );
                trash
                    .restore(&receipt)
                    .expect("an exact native receipt must safely restore its item");
                assert_eq!(
                    fs::read(&path).expect("read live-smoke restored file"),
                    contents
                );
                let spent = trash
                    .restore(&receipt)
                    .expect_err("restoring the same exact receipt twice must be stale");
                assert!(matches!(spent, TrashRestoreError::MissingOrSpent { .. }));
            }
            Ok(TrashMoveOutcome::MovedWithoutReceipt { reason }) => {
                assert!(
                    !path.exists(),
                    "successful OS trash must remove the path from its original location"
                );
                assert!(
                    !reason.is_empty() && reason.len() <= MAX_UNAVAILABLE_REASON_BYTES,
                    "non-restorable success must include a bounded actionable reason"
                );
            }
            Err(err) => {
                match &err {
                    TrashError::Unsupported { path: p, reason }
                    | TrashError::Refused { path: p, reason }
                    | TrashError::Io { path: p, reason } => {
                        assert_eq!(p.as_str(), path.display().to_string());
                        assert!(!reason.is_empty(), "fail-closed reason must be actionable");
                    }
                }
                assert!(
                    path.is_file(),
                    "fail-closed OS trash must leave the path at its original location"
                );
                assert_eq!(
                    fs::read(&path).expect("read after fail-closed"),
                    contents,
                    "fail-closed OS trash must not alter contents"
                );
            }
        }
    }
}
