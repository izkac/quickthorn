//! Desktop Tauri bridge for the isolated native OS shell context menu.
//!
//! Core decides eligibility and exact paths (`Query::ShellMenuRoute` /
//! `Query::FolderShellMenuRoute`), and this module runs the isolated warm
//! worker (`quickthorn_platform::shell_menu::ShellMenuHost`) off the UI thread and
//! off the workspace lock.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use quickthorn_platform::shell_menu::{
    OsShellMenu, QuickthornDelegatedVerb, QuickthornMenuEntry, ShellMenuAnchor, ShellMenuCancel,
    ShellMenuError, ShellMenuHost, ShellMenuOptions, ShellMenuOutcome, ShellMenuRequest,
    ShellMenuService, Support,
};
use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, State, WebviewWindow};

/// Shared desktop state owning the warm shell-menu worker host and the active
/// build-phase cancellation token.
#[derive(Default)]
pub struct ShellMenuState {
    host: Arc<ShellMenuHost>,
    active_cancel: Mutex<Option<ShellMenuCancel>>,
}

impl ShellMenuState {
    fn begin_request(&self) -> ShellMenuCancel {
        let cancel = ShellMenuCancel::new();
        let mut guard = self
            .active_cancel
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(previous) = guard.replace(cancel.clone()) {
            previous.cancel();
        }
        cancel
    }

    fn cancel_active(&self) {
        let guard = self
            .active_cancel
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(active) = guard.as_ref() {
            active.cancel();
        }
    }
}

/// Target shape passed from the frontend after core approved the route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopShellMenuTargetKind {
    Items,
    FolderBackground,
}

/// Request from the desktop frontend to open the native OS shell context menu.
#[derive(Debug, Clone, Deserialize)]
pub struct DesktopShellMenuRequest {
    pub target_kind: DesktopShellMenuTargetKind,
    pub paths: Vec<String>,
    /// Webview CSS-pixel X coordinate relative to the webview's inner origin.
    pub client_x: f64,
    /// Webview CSS-pixel Y coordinate relative to the webview's inner origin.
    pub client_y: f64,
    /// Optional `[left, top, right, bottom]` CSS-pixel rect to avoid covering
    /// when opened from keyboard.
    #[serde(default)]
    pub exclude_rect: Option<[f64; 4]>,
    #[serde(default)]
    pub extended_verbs: bool,
    #[serde(default)]
    pub dark_mode: bool,
    #[serde(default)]
    pub keyboard: bool,
    /// Opened by holding the right button, which is still down.
    #[serde(default)]
    pub right_button_held: bool,
    /// Optional Quickthorn commands inserted at the top of the native popup (Explorer-default mode).
    #[serde(default)]
    pub quickthorn_items: Vec<QuickthornMenuEntry>,
}

/// Outcome returned to the frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DesktopShellMenuOutcome {
    Cancelled,
    Invoked {
        #[serde(skip_serializing_if = "Option::is_none")]
        verb: Option<String>,
    },
    DelegateToQuickthorn {
        verb: QuickthornDelegatedVerb,
    },
    QuickthornAction {
        id: String,
    },
}

impl From<ShellMenuOutcome> for DesktopShellMenuOutcome {
    fn from(value: ShellMenuOutcome) -> Self {
        match value {
            ShellMenuOutcome::Cancelled => Self::Cancelled,
            ShellMenuOutcome::Invoked { verb } => Self::Invoked { verb },
            ShellMenuOutcome::DelegateToQuickthorn { verb } => Self::DelegateToQuickthorn { verb },
            ShellMenuOutcome::QuickthornAction { id } => Self::QuickthornAction { id },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellMenuCommandErrorKind {
    Refused,
    Unavailable,
    Cancelled,
    TimedOut,
    WorkerCrashed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShellMenuCommandError {
    pub kind: ShellMenuCommandErrorKind,
    pub after_invoke: bool,
    pub message: String,
}

impl From<ShellMenuError> for ShellMenuCommandError {
    fn from(value: ShellMenuError) -> Self {
        match value {
            ShellMenuError::Refused(message) => Self {
                kind: ShellMenuCommandErrorKind::Refused,
                after_invoke: false,
                message,
            },
            ShellMenuError::Unavailable(message) => Self {
                kind: ShellMenuCommandErrorKind::Unavailable,
                after_invoke: false,
                message,
            },
            ShellMenuError::Cancelled => Self {
                kind: ShellMenuCommandErrorKind::Cancelled,
                after_invoke: false,
                message: "Windows Explorer menu cancelled.".to_owned(),
            },
            ShellMenuError::TimedOut(message) => Self {
                kind: ShellMenuCommandErrorKind::TimedOut,
                after_invoke: false,
                message,
            },
            ShellMenuError::WorkerCrashed {
                after_invoke,
                detail,
            } => Self {
                kind: ShellMenuCommandErrorKind::WorkerCrashed,
                after_invoke,
                message: detail,
            },
        }
    }
}

/// Convert webview CSS client coordinates into physical screen pixels using
/// the window's inner origin (already in physical pixels) and scale factor.
pub(crate) fn client_to_screen_anchor(
    origin_x: i32,
    origin_y: i32,
    scale: f64,
    client_x: f64,
    client_y: f64,
    exclude_rect: Option<[f64; 4]>,
) -> ShellMenuAnchor {
    let factor = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let to_x = |cx: f64| origin_x.saturating_add((cx * factor).round() as i32);
    let to_y = |cy: f64| origin_y.saturating_add((cy * factor).round() as i32);
    ShellMenuAnchor {
        x: to_x(client_x),
        y: to_y(client_y),
        exclude_rect: exclude_rect.map(|[l, t, r, b]| [to_x(l), to_y(t), to_x(r), to_y(b)]),
    }
}

/// Report whether the native OS shell context menu is supported on this OS
/// (true on Windows; false on macOS/Linux so the desktop omits the menu entry).
#[tauri::command]
pub async fn shell_menu_available() -> bool {
    matches!(OsShellMenu.support(), Support::Available)
}

/// Pre-warm the isolated shell-menu worker in the background when Windows
/// Explorer is configured as the default right-click menu.
#[tauri::command]
pub fn warm_system_shell_menu(state: State<'_, ShellMenuState>) {
    if !matches!(OsShellMenu.support(), Support::Available) {
        return;
    }
    let host = Arc::clone(&state.host);
    drop(tauri::async_runtime::spawn_blocking(move || host.prewarm()));
}

/// Cancel an in-flight native shell menu build (called when the user presses
/// Escape while the "Opening Explorer menu…" notice is shown).
#[tauri::command]
pub fn cancel_system_shell_menu(state: State<'_, ShellMenuState>) {
    state.cancel_active();
}

/// Open the native OS shell context menu at the requested webview coordinates.
/// Answers when the menu closes; `on_shown` fires when it is about to appear.
#[tauri::command]
pub async fn show_system_shell_menu(
    window: WebviewWindow,
    state: State<'_, ShellMenuState>,
    request: DesktopShellMenuRequest,
    on_shown: Channel<()>,
) -> Result<DesktopShellMenuOutcome, ShellMenuCommandError> {
    let validated = match request.target_kind {
        DesktopShellMenuTargetKind::Items => {
            ShellMenuRequest::items(request.paths.into_iter().map(PathBuf::from).collect())
        }
        DesktopShellMenuTargetKind::FolderBackground => {
            if request.paths.len() != 1 {
                Err(ShellMenuError::Refused(
                    "folder background menu requires exactly one folder path".to_owned(),
                ))
            } else {
                ShellMenuRequest::folder_background(PathBuf::from(&request.paths[0]))
            }
        }
    }
    .map_err(ShellMenuCommandError::from)?;

    let inner_pos = window
        .inner_position()
        .map_err(|err| ShellMenuCommandError {
            kind: ShellMenuCommandErrorKind::Unavailable,
            after_invoke: false,
            message: format!("could not read window position: {err}"),
        })?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let anchor = client_to_screen_anchor(
        inner_pos.x,
        inner_pos.y,
        scale,
        request.client_x,
        request.client_y,
        request.exclude_rect,
    );
    let options = ShellMenuOptions {
        extended_verbs: request.extended_verbs,
        dark_mode: request.dark_mode,
        keyboard: request.keyboard,
        right_button_held: request.right_button_held,
        quickthorn_items: request.quickthorn_items,
    };

    let host = Arc::clone(&state.host);
    let cancel = state.begin_request();
    let result = tauri::async_runtime::spawn_blocking(move || {
        host.show_popup(&validated, anchor, options, &cancel, || {
            let _ = on_shown.send(());
        })
    })
    .await
    .map_err(|err| ShellMenuCommandError {
        kind: ShellMenuCommandErrorKind::WorkerCrashed,
        after_invoke: false,
        message: format!("shell menu task ended unexpectedly: {err}"),
    })
    .and_then(|res| {
        res.map(DesktopShellMenuOutcome::from)
            .map_err(ShellMenuCommandError::from)
    });

    // Return keyboard focus to Quickthorn when the popup closed without handing off
    // to an external app (Cancel, delegated/merged Quickthorn command, or pre-invoke error).
    // Never steal focus when a shell extension launched its own window.
    let should_restore_focus = match &result {
        Ok(
            DesktopShellMenuOutcome::Cancelled
            | DesktopShellMenuOutcome::DelegateToQuickthorn { .. }
            | DesktopShellMenuOutcome::QuickthornAction { .. },
        ) => true,
        Ok(DesktopShellMenuOutcome::Invoked { .. }) => false,
        Err(err) => !err.after_invoke,
    };
    if should_restore_focus {
        let _ = window.set_focus();
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_to_screen_anchor_handles_high_dpi_and_negative_monitors() {
        let anchor = client_to_screen_anchor(
            -1920,
            100,
            1.5,
            200.0,
            40.0,
            Some([100.0, 20.0, 400.0, 40.0]),
        );
        assert_eq!(anchor.x, -1620);
        assert_eq!(anchor.y, 160);
        assert_eq!(anchor.exclude_rect, Some([-1770, 130, -1320, 160]));
    }
}
