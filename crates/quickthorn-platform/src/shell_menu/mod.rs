//! Native OS shell context menu integration (Windows Explorer `IContextMenu`).
//!
//! All Win32/COM interaction runs inside an isolated, warm worker process
//! (`--quickthorn-shell-menu-worker`) on a dedicated STA thread so third-party shell
//! extension DLLs (TortoiseGit, TortoiseSVN, 7-Zip, etc.) can never crash or
//! hang Quickthorn's main process.
//!
//! Non-Windows platforms report [`Support::Unavailable`] cleanly without
//! exposing Windows concepts upstream.

pub mod host;
#[cfg(windows)]
mod windows;

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use crate::file_properties::Support;
pub use host::{ShellMenuCancel, ShellMenuHost};

/// Hidden worker argument passed when spawning `quickthorn-desktop` / `quickthorn-cli` as
/// an isolated native shell-menu worker process.
pub const WORKER_ARG: &str = "--quickthorn-shell-menu-worker";

/// Upper bound on items passed to one native shell context menu request.
pub const MAX_ITEMS: usize = 1_000;

/// What the native shell context menu should open for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShellMenuTarget {
    /// One or more files/folders (same parent or across folders such as Find results).
    Items { paths: Vec<PathBuf> },
    /// Background of a directory (empty pane area / folder menu).
    FolderBackground { path: PathBuf },
}

/// Validated, bounded request ready for the platform shell menu host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellMenuRequest {
    target: ShellMenuTarget,
}

impl ShellMenuRequest {
    /// Check item count before materializing path lists.
    pub fn check_count(count: usize) -> Result<(), ShellMenuError> {
        if count == 0 {
            return Err(ShellMenuError::Refused(
                "no items are chosen for the system menu".to_owned(),
            ));
        }
        if count > MAX_ITEMS {
            return Err(ShellMenuError::Refused(format!(
                "system menu supports at most {MAX_ITEMS} items at once ({count} selected)"
            )));
        }
        Ok(())
    }

    /// Build a validated item-selection request.
    ///
    /// Refuses empty sets, oversized sets, relative paths, paths with NUL
    /// bytes, paths without a parent folder, and paths whose DOS normalization
    /// would change the target (`.` / `..` or trailing dots/spaces). Accepts
    /// both single-folder selections and multi-folder selections (e.g. Find
    /// results).
    pub fn items(paths: Vec<PathBuf>) -> Result<Self, ShellMenuError> {
        Self::check_count(paths.len())?;
        let mut normalized = Vec::with_capacity(paths.len());
        for path in paths {
            let clean = validate_and_normalize_path(&path)?;
            if clean.parent().is_none() {
                return Err(ShellMenuError::Refused(format!(
                    "{} has no parent folder for an item shell menu",
                    path.display()
                )));
            }
            normalized.push(clean);
        }
        Ok(Self {
            target: ShellMenuTarget::Items { paths: normalized },
        })
    }

    /// Build a validated folder-background request.
    pub fn folder_background(path: PathBuf) -> Result<Self, ShellMenuError> {
        let clean = validate_and_normalize_path(&path)?;
        Ok(Self {
            target: ShellMenuTarget::FolderBackground { path: clean },
        })
    }

    /// Borrow the validated target.
    pub fn target(&self) -> &ShellMenuTarget {
        &self.target
    }

    /// Borrow all validated paths (either the selected items or the single folder).
    pub fn paths(&self) -> &[PathBuf] {
        match &self.target {
            ShellMenuTarget::Items { paths } => paths,
            ShellMenuTarget::FolderBackground { path } => std::slice::from_ref(path),
        }
    }
}

/// Screen-pixel anchor where the native popup opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellMenuAnchor {
    /// Physical screen X coordinate.
    pub x: i32,
    /// Physical screen Y coordinate.
    pub y: i32,
    /// Optional `[left, top, right, bottom]` physical screen rect to avoid
    /// covering (used when opening from keyboard so the cursor row stays visible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_rect: Option<[i32; 4]>,
}

/// One Quickthorn action prepended above the Windows Explorer items in native-first
/// (Total Commander-style) mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickthornMenuEntry {
    /// Command identifier returned in [`ShellMenuOutcome::QuickthornAction`] if selected.
    pub id: String,
    /// Display text inserted into the native Win32 menu (may include `\t` accelerator hint).
    pub label: String,
}

/// Presentation flags for a native popup request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellMenuOptions {
    /// Request extended verbs (`CMF_EXTENDEDVERBS`, e.g. when Shift is held).
    pub extended_verbs: bool,
    /// Request best-effort dark popup styling when Quickthorn is in dark theme.
    pub dark_mode: bool,
    /// Opened from keyboard (preselect first item for arrow/accelerator nav).
    pub keyboard: bool,
    /// Opened while the right button is still down. Only the left button then
    /// picks an item, so letting go of the right button cannot run a command.
    #[serde(default)]
    pub right_button_held: bool,
    /// Optional Quickthorn commands inserted at the top of the native menu above a
    /// separator (used when Windows Explorer is the default right-click menu).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quickthorn_items: Vec<QuickthornMenuEntry>,
}

/// One top-level item observed in a native shell context menu (used by `quickthorn-cli`
/// inspection and integration tests).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellMenuItemInfo {
    pub id: u32,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    pub is_submenu: bool,
}

/// Standard Explorer verbs routed back to Quickthorn so clipboard, undo, trash,
/// confirmation, and rename stay consistent (and Shift+Right-click can never
/// turn Explorer Delete into a permanent delete).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickthornDelegatedVerb {
    Cut,
    Copy,
    Paste,
    Delete,
    Rename,
}

impl QuickthornDelegatedVerb {
    /// Map a canonical (language-independent) Win32 shell verb to Quickthorn's own
    /// command family. Returns `None` for third-party or non-standard verbs.
    pub fn from_canonical_verb(verb: &str) -> Option<Self> {
        match verb.trim().to_ascii_lowercase().as_str() {
            "cut" => Some(Self::Cut),
            "copy" => Some(Self::Copy),
            "paste" => Some(Self::Paste),
            "delete" => Some(Self::Delete),
            "rename" => Some(Self::Rename),
            _ => None,
        }
    }
}

/// Result of showing a native shell context menu or invoking a verb.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShellMenuOutcome {
    /// The user dismissed the popup without choosing a command.
    Cancelled,
    /// A native shell command was invoked by the worker.
    Invoked {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        verb: Option<String>,
    },
    /// The user picked a standard file verb that Quickthorn should execute itself.
    DelegateToQuickthorn { verb: QuickthornDelegatedVerb },
    /// The user picked one of the Quickthorn entries merged at the top of the native menu.
    QuickthornAction { id: String },
}

/// Failure modes for native shell context menus.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ShellMenuError {
    /// Request failed Quickthorn's own validation before any native call ran.
    #[error("{0}")]
    Refused(String),
    /// Native shell menu is unavailable on this OS or could not be opened.
    #[error("{0}")]
    Unavailable(String),
    /// The caller cancelled while the menu was still being built.
    #[error("system menu request cancelled")]
    Cancelled,
    /// Menu construction exceeded its deadline before the popup became ready.
    #[error("{0}")]
    TimedOut(String),
    /// The isolated worker exited unexpectedly. When `after_invoke` is true,
    /// the selected command had already begun executing and MUST NOT be retried.
    #[error("{detail}")]
    WorkerCrashed { after_invoke: bool, detail: String },
}

/// Wire request sent from [`ShellMenuHost`] to the isolated worker process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum WorkerRequest {
    ShowPopup {
        target: ShellMenuTarget,
        anchor: ShellMenuAnchor,
        options: ShellMenuOptions,
    },
    ListItems {
        target: ShellMenuTarget,
        extended_verbs: bool,
    },
    InvokeVerb {
        target: ShellMenuTarget,
        verb: String,
        extended_verbs: bool,
    },
    WarmUp,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WorkerErrorKind {
    Refused,
    Unavailable,
}

/// Wire event emitted from the isolated worker process to [`ShellMenuHost`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(crate) enum WorkerEvent {
    Ready,
    Invoking,
    PopupDone {
        outcome: ShellMenuOutcome,
    },
    Items {
        items: Vec<ShellMenuItemInfo>,
    },
    Warmed,
    Error {
        kind: WorkerErrorKind,
        message: String,
    },
}

/// Portable service boundary for native shell context menus.
pub trait ShellMenuService: Send + Sync {
    /// Report whether this OS provides a native shell context menu route.
    fn support(&self) -> Support;

    /// List top-level shell context menu items for `request`.
    fn list_items(
        &self,
        request: &ShellMenuRequest,
        extended_verbs: bool,
    ) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError>;

    /// Invoke one canonical verb on `request`.
    fn invoke_verb(
        &self,
        request: &ShellMenuRequest,
        verb: &str,
        extended_verbs: bool,
    ) -> Result<ShellMenuOutcome, ShellMenuError>;
}

/// Production OS implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsShellMenu;

impl ShellMenuService for OsShellMenu {
    fn support(&self) -> Support {
        #[cfg(windows)]
        {
            Support::Available
        }
        #[cfg(not(windows))]
        {
            Support::Unavailable(
                "Windows Explorer context menu is only available on Windows".to_owned(),
            )
        }
    }

    fn list_items(
        &self,
        request: &ShellMenuRequest,
        extended_verbs: bool,
    ) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError> {
        #[cfg(windows)]
        {
            ShellMenuHost::new().list_items(request, extended_verbs)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, extended_verbs);
            Err(ShellMenuError::Unavailable(
                "Windows Explorer context menu is only available on Windows".to_owned(),
            ))
        }
    }

    fn invoke_verb(
        &self,
        request: &ShellMenuRequest,
        verb: &str,
        extended_verbs: bool,
    ) -> Result<ShellMenuOutcome, ShellMenuError> {
        #[cfg(windows)]
        {
            if let Some(delegated) = QuickthornDelegatedVerb::from_canonical_verb(verb) {
                return Ok(ShellMenuOutcome::DelegateToQuickthorn { verb: delegated });
            }
            ShellMenuHost::new().invoke_verb(request, verb, extended_verbs)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, verb, extended_verbs);
            Err(ShellMenuError::Unavailable(
                "Windows Explorer context menu is only available on Windows".to_owned(),
            ))
        }
    }
}

/// Always-unavailable stub for tests and non-Windows environments.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedShellMenu;

impl ShellMenuService for UnsupportedShellMenu {
    fn support(&self) -> Support {
        Support::Unavailable("native shell menu is unavailable on this system".to_owned())
    }

    fn list_items(
        &self,
        _request: &ShellMenuRequest,
        _extended_verbs: bool,
    ) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError> {
        Err(ShellMenuError::Unavailable(
            "native shell menu is unavailable on this system".to_owned(),
        ))
    }

    fn invoke_verb(
        &self,
        _request: &ShellMenuRequest,
        _verb: &str,
        _extended_verbs: bool,
    ) -> Result<ShellMenuOutcome, ShellMenuError> {
        Err(ShellMenuError::Unavailable(
            "native shell menu is unavailable on this system".to_owned(),
        ))
    }
}

/// Injectable test double for core and CLI tests.
#[derive(Debug)]
pub struct FakeShellMenu {
    support: Support,
    items: Vec<ShellMenuItemInfo>,
    invoked: Mutex<Vec<(ShellMenuTarget, String)>>,
}

impl FakeShellMenu {
    pub fn available() -> Self {
        Self {
            support: Support::Available,
            items: Vec::new(),
            invoked: Mutex::new(Vec::new()),
        }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            support: Support::Unavailable(reason.into()),
            items: Vec::new(),
            invoked: Mutex::new(Vec::new()),
        }
    }

    pub fn with_items(mut self, items: Vec<ShellMenuItemInfo>) -> Self {
        self.items = items;
        self
    }

    pub fn invoked(&self) -> Vec<(ShellMenuTarget, String)> {
        self.invoked
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl ShellMenuService for FakeShellMenu {
    fn support(&self) -> Support {
        self.support.clone()
    }

    fn list_items(
        &self,
        _request: &ShellMenuRequest,
        _extended_verbs: bool,
    ) -> Result<Vec<ShellMenuItemInfo>, ShellMenuError> {
        if let Support::Unavailable(reason) = &self.support {
            return Err(ShellMenuError::Unavailable(reason.clone()));
        }
        Ok(self.items.clone())
    }

    fn invoke_verb(
        &self,
        request: &ShellMenuRequest,
        verb: &str,
        _extended_verbs: bool,
    ) -> Result<ShellMenuOutcome, ShellMenuError> {
        if let Support::Unavailable(reason) = &self.support {
            return Err(ShellMenuError::Unavailable(reason.clone()));
        }
        if let Some(delegated) = QuickthornDelegatedVerb::from_canonical_verb(verb) {
            return Ok(ShellMenuOutcome::DelegateToQuickthorn { verb: delegated });
        }
        if let Ok(mut guard) = self.invoked.lock() {
            guard.push((request.target().clone(), verb.to_owned()));
        }
        Ok(ShellMenuOutcome::Invoked {
            verb: Some(verb.to_owned()),
        })
    }
}

/// Entry point checked at the top of `main()` in `quickthorn-desktop` and `quickthorn-cli`.
///
/// When invoked with [`WORKER_ARG`] as the first argument, runs the isolated
/// native shell-menu worker loop and returns `Some(exit_code)`. Otherwise
/// returns `None` immediately so normal startup continues.
pub fn run_worker_if_requested() -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    #[cfg(windows)]
    {
        Some(windows::run_worker())
    }
    #[cfg(not(windows))]
    {
        Some(2)
    }
}

/// Grant foreground-window permission to the worker process before it calls
/// `TrackPopupMenuEx`. No-op on non-Windows.
pub(crate) fn allow_worker_foreground(pid: u32) {
    #[cfg(windows)]
    windows::allow_set_foreground_window(pid);
    #[cfg(not(windows))]
    let _ = pid;
}

/// Validate a path for safe handoff to the Windows Shell parser.
///
/// Strips `\\?\` / `\\?\UNC\` verbatim prefixes only when doing so cannot
/// change which filesystem object the path identifies. Rejects relative paths,
/// embedded NULs, and path components ending in a literal dot or space (which
/// Win32 DOS parsing silently strips).
pub fn validate_and_normalize_path(path: &Path) -> Result<PathBuf, ShellMenuError> {
    let text = path.to_str().ok_or_else(|| {
        ShellMenuError::Refused(format!(
            "{} is not valid UTF-8 for the system menu",
            path.display()
        ))
    })?;
    if text.is_empty() {
        return Err(ShellMenuError::Refused(
            "empty path cannot be passed to the system menu".to_owned(),
        ));
    }
    if text.contains('\0') {
        return Err(ShellMenuError::Refused(format!(
            "{} contains a NUL character",
            path.display()
        )));
    }
    if !path.is_absolute() {
        return Err(ShellMenuError::Refused(format!(
            "{} is not an absolute OS path",
            path.display()
        )));
    }

    // Reject relative traversal segments (`.` / `..`) and components ending in
    // a trailing dot or space: DOS path parsers (including SHParseDisplayName)
    // normalize `..` and strip trailing dots/spaces, which would bypass the
    // single-parent check or silently target a different file. Check raw
    // separator-delimited segments directly because `Path::components()` elides
    // interior `.` components.
    if text
        .split(['\\', '/'])
        .any(|segment| segment == "." || segment == "..")
    {
        return Err(ShellMenuError::Refused(format!(
            "{} contains a relative '.' or '..' segment and cannot be passed to Windows Explorer",
            path.display()
        )));
    }
    for component in path.components() {
        match component {
            Component::CurDir | Component::ParentDir => {
                return Err(ShellMenuError::Refused(format!(
                    "{} contains a relative '.' or '..' segment and cannot be passed to Windows Explorer",
                    path.display()
                )));
            }
            Component::Normal(segment) => {
                let s = segment.to_string_lossy();
                if s.ends_with('.') || s.ends_with(' ') {
                    return Err(ShellMenuError::Refused(format!(
                        "{} ends with a dot or space and cannot be safely handed to Windows Explorer",
                        path.display()
                    )));
                }
            }
            _ => {}
        }
    }

    #[cfg(windows)]
    {
        Ok(normalize_windows_verbatim(path))
    }
    #[cfg(not(windows))]
    {
        Ok(path.to_path_buf())
    }
}

#[cfg(windows)]
fn normalize_windows_verbatim(path: &Path) -> PathBuf {
    if let Some(share) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\UNC\")) {
        let check = PathBuf::from(format!(r"\\?\C:\{share}"));
        if dunce::simplified(&check) != check {
            return PathBuf::from(format!(r"\\{share}"));
        }
    }
    dunce::simplified(path).to_path_buf()
}

#[cfg(windows)]
pub(crate) fn same_parent_dir(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(path: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!(r"C:\{}", path.trim_start_matches(['/', '\\'])))
        } else {
            PathBuf::from(format!("/{}", path.trim_start_matches(['/', '\\'])))
        }
    }

    #[test]
    fn refuses_empty_and_oversized_item_sets() {
        assert!(matches!(
            ShellMenuRequest::items(vec![]),
            Err(ShellMenuError::Refused(_))
        ));
        assert!(matches!(ShellMenuRequest::check_count(MAX_ITEMS), Ok(())));
        assert!(matches!(
            ShellMenuRequest::check_count(MAX_ITEMS + 1),
            Err(ShellMenuError::Refused(_))
        ));
    }

    #[test]
    fn accepts_multi_folder_item_sets_for_find_results() {
        let a = abs("work/alpha/one.txt");
        let b = abs("work/beta/two.txt");
        let req = ShellMenuRequest::items(vec![a.clone(), b.clone()])
            .expect("multi-folder items must be accepted");
        assert_eq!(req.paths(), &[a, b]);
    }

    #[test]
    fn accepts_multiple_items_in_same_parent_directory() {
        let a = abs("work/alpha/one.txt");
        let b = abs("work/alpha/two.txt");
        let req = ShellMenuRequest::items(vec![a.clone(), b.clone()])
            .expect("same-folder items must be accepted");
        assert_eq!(req.paths(), &[a, b]);
    }

    #[test]
    fn refuses_trailing_dot_or_space_segments() {
        let trailing_dot = abs("work/file.");
        let trailing_space = abs("work/file ");
        assert!(matches!(
            ShellMenuRequest::items(vec![trailing_dot]),
            Err(ShellMenuError::Refused(_))
        ));
        assert!(matches!(
            ShellMenuRequest::items(vec![trailing_space]),
            Err(ShellMenuError::Refused(_))
        ));
    }

    #[test]
    fn refuses_relative_and_nul_paths() {
        assert!(matches!(
            ShellMenuRequest::items(vec![PathBuf::from("relative.txt")]),
            Err(ShellMenuError::Refused(_))
        ));
        let traversal = abs("work/public/../secret/file.txt");
        assert!(matches!(
            ShellMenuRequest::items(vec![traversal]),
            Err(ShellMenuError::Refused(_))
        ));
        let curdir = abs("work/./file.txt");
        assert!(matches!(
            ShellMenuRequest::items(vec![curdir]),
            Err(ShellMenuError::Refused(_))
        ));
        let mut with_nul = abs("work/good.txt").to_string_lossy().into_owned();
        with_nul.push('\0');
        assert!(matches!(
            ShellMenuRequest::items(vec![PathBuf::from(with_nul)]),
            Err(ShellMenuError::Refused(_))
        ));
    }

    #[test]
    fn standard_verbs_delegate_back_to_quickthorn_case_insensitively() {
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("CUT"),
            Some(QuickthornDelegatedVerb::Cut)
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("copy"),
            Some(QuickthornDelegatedVerb::Copy)
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("Paste"),
            Some(QuickthornDelegatedVerb::Paste)
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("delete"),
            Some(QuickthornDelegatedVerb::Delete)
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("Rename"),
            Some(QuickthornDelegatedVerb::Rename)
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("properties"),
            None
        );
        assert_eq!(
            QuickthornDelegatedVerb::from_canonical_verb("TortoiseGit"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn normalizes_verbatim_drive_and_unc_paths() {
        let drive =
            validate_and_normalize_path(Path::new(r"\\?\C:\Projects\quickthorn\Cargo.toml"))
                .expect("verbatim drive path");
        assert_eq!(drive, PathBuf::from(r"C:\Projects\quickthorn\Cargo.toml"));

        let unc = validate_and_normalize_path(Path::new(r"\\?\UNC\server\share\dir\file.txt"))
            .expect("verbatim UNC path");
        assert_eq!(unc, PathBuf::from(r"\\server\share\dir\file.txt"));
    }
}
