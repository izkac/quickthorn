//! Shared `file.activate`: one validated target, then navigate / launch / open.

use std::sync::Arc;

use quickthorn_platform::launcher::{
    ActivationClass, ExecutableLauncher, LaunchError, LaunchPlan, OsExecutableLauncher,
};
use quickthorn_vfs::{is_archive_extension, VPath, VfsError};

use crate::command::FileActivateArgs;
use crate::error::{CoreError, Result};
use crate::view_shape::ViewShape;

use super::Workspace;

/// Follow-up executable spawn stored by [`Workspace::activate`]. Callers
/// take this under the workspace lock and [`Self::run`] it after the lock
/// is dropped.
pub struct PendingExecutableLaunch {
    plan: LaunchPlan,
    launcher: Arc<dyn ExecutableLauncher>,
}

impl PendingExecutableLaunch {
    /// Start the process described by the stored plan. Does not borrow the
    /// workspace.
    ///
    /// # Errors
    ///
    /// Typed [`CoreError`] when the platform launcher refuses or cannot spawn.
    pub fn run(self) -> Result<()> {
        self.launcher.launch(&self.plan).map_err(map_launch_error)
    }
}

/// Fold a follow-up launch into a command result. Spawn errors replace `Ok`
/// when a plan was stored; a prior `Err` is kept and the plan is dropped.
pub fn merge_pending_executable_launch<T, E>(
    result: std::result::Result<T, E>,
    pending: Option<PendingExecutableLaunch>,
) -> std::result::Result<T, E>
where
    E: From<CoreError>,
{
    match (result, pending) {
        (Ok(value), Some(pending)) => pending.run().map(|()| value).map_err(E::from),
        (result, _) => result,
    }
}

impl Workspace {
    /// Replace the executable launcher (tests inject
    /// [`quickthorn_platform::launcher::FakeLauncher`]).
    pub fn set_executable_launcher(&mut self, launcher: Arc<dyn ExecutableLauncher>) {
        self.executable_launcher = launcher;
    }

    /// Borrow the workspace executable launcher.
    pub fn executable_launcher(&self) -> &dyn ExecutableLauncher {
        self.executable_launcher.as_ref()
    }

    /// Take a follow-up executable launch stored by [`Self::activate`].
    pub fn take_pending_executable_launch(&mut self) -> Option<PendingExecutableLaunch> {
        self.pending_executable_launch.take()
    }

    /// Take and run a pending executable launch. For callers that do not
    /// hold a shared workspace mutex (CLI, unit tests).
    ///
    /// # Errors
    ///
    /// Typed [`CoreError`] from the platform launcher.
    pub fn apply_pending_executable_launch(&mut self) -> Result<()> {
        match self.take_pending_executable_launch() {
            Some(pending) => pending.run(),
            None => Ok(()),
        }
    }

    /// `file.activate`: activate the current row, or an explicitly validated
    /// rendered target. Independent of marked batch sources.
    pub fn activate(&mut self, args: FileActivateArgs) -> Result<()> {
        self.place_activation_cursor(args)?;
        if self.active_tab_in_find_mode() {
            return self.enter();
        }
        if self.active_tab().file()?.on_parent() {
            return self.parent();
        }
        let row = self
            .column(self.active_side())
            .active()
            .file()?
            .cursor_row_within_epoch()
            .ok_or(CoreError::NothingChosen)?;
        if is_app_bundle_directory(&row) {
            let path = self.cursor_path()?;
            return self.activate_os_item(path);
        }
        if row.is_dir || is_archive_extension(&row.name) {
            return self.enter();
        }
        let path = self.cursor_path()?;
        self.activate_os_item(path)
    }

    /// Validate optional pane/tab/source/generation, then place the cursor
    /// on that row without changing marks.
    fn place_activation_cursor(&mut self, args: FileActivateArgs) -> Result<()> {
        if let Some(pane) = args.pane {
            if pane != self.active_side() {
                return Err(CoreError::ContextScopeStale);
            }
        }
        if let Some(tab) = args.tab {
            if quickthorn_api::TabId::new(tab) != self.active_tab().id() {
                return Err(CoreError::ContextScopeStale);
            }
        }
        if self.active_tab_in_find_mode() {
            return self.place_find_activation_cursor(args);
        }
        let file = self.active_tab().file()?;
        let shape = ViewShape {
            has_parent: file.has_parent(),
        };
        let on_parent = file.on_parent();
        let index = match args.index {
            Some(index) if shape.to_content(index).is_none() => {
                self.land_activation_on_parent(args)?;
                return Ok(());
            }
            Some(index) => shape.to_content(index),
            None if on_parent => return Ok(()),
            None => None,
        };
        let (cursor, cursor_epoch) = self.active_tab().file()?.cursor_with_epoch();
        let row = self.active_tab().file()?.session().resolve_context_row(
            index,
            cursor,
            cursor_epoch,
            args.generation,
            args.source_id,
            match args.entry_token.as_deref() {
                Some(token) if !token.is_empty() => crate::session::CapturedToken::Follow(token),
                _ => crate::session::CapturedToken::Absent,
            },
        )?;
        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        tab.file_mut()?.adopt_epoch_of(row.epoch);
        tab.file_mut()?.set_cursor(Some(row.id));
        self.sync_quick_view();
        Ok(())
    }

    /// Place the cursor on the parent entry after the source check a content
    /// row would get. The parent has no id to resolve, and it stays pinned at
    /// index 0 whatever lands, sorts or rescans, so the generation is not
    /// checked: in a folder that keeps changing, a double-click on `..` would
    /// otherwise be refused whenever the listing moved between render and click.
    fn land_activation_on_parent(&mut self, args: FileActivateArgs) -> Result<()> {
        let file = self.active_tab().file()?;
        if let Some(expected) = args.source_id {
            let actual = file.session().source_id();
            if expected == 0 || expected != actual {
                return Err(CoreError::ContextScopeStale);
            }
        }
        let epoch = file.session().enumeration_epoch();
        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        tab.file_mut()?.adopt_epoch_of(epoch);
        tab.file_mut()?.set_parent_cursor();
        self.sync_quick_view();
        Ok(())
    }

    fn place_find_activation_cursor(&mut self, args: FileActivateArgs) -> Result<()> {
        let (cursor, generation, source_id, total) = {
            let view = self.active_fed_view().ok_or(CoreError::NothingChosen)?;
            (
                view.cursor(),
                view.generation(),
                view.session.source_id(),
                view.total(),
            )
        };
        if let Some(expected) = args.generation {
            if expected != generation {
                return Err(CoreError::CursorGenerationMismatch {
                    expected,
                    actual: generation,
                });
            }
        }
        if let Some(expected) = args.source_id {
            if expected == 0 || expected != source_id {
                return Err(CoreError::ContextScopeStale);
            }
        }
        let target = match args.index {
            Some(index) => {
                if index >= total {
                    return Err(CoreError::CursorIndexOutOfRange { index, total });
                }
                index as usize
            }
            None => cursor,
        };
        self.land_find_cursor(target);
        Ok(())
    }

    /// Classify and either association-open or store a follow-up launch.
    fn activate_os_item(&mut self, path: VPath) -> Result<()> {
        let provider = self.vfs_provider();
        provider.metadata(&path)?;
        let os_path = match provider.to_os_path(&path) {
            Ok(p) => p,
            Err(VfsError::Unsupported { .. }) => {
                return Err(CoreError::SystemOpenPathUnsupported {
                    path: path.display(),
                });
            }
            Err(err) => return Err(err.into()),
        };
        let launcher = Arc::clone(&self.executable_launcher);
        let class = launcher.classify(&os_path).map_err(map_launch_error)?;
        match class {
            ActivationClass::NotRunnable => self.open_system(Some(path)),
            ActivationClass::Launch(plan) => {
                self.pending_executable_launch = Some(PendingExecutableLaunch { plan, launcher });
                Ok(())
            }
            ActivationClass::Unsupported { reason } => Err(CoreError::ExecutableUnsupported {
                path: path.display(),
                reason,
            }),
        }
    }
}

fn is_app_bundle_directory(row: &quickthorn_api::Row) -> bool {
    row.is_dir && row.name.to_ascii_lowercase().ends_with(".app")
}

fn map_launch_error(err: LaunchError) -> CoreError {
    match err {
        LaunchError::Unsupported { path, reason } => {
            CoreError::ExecutableUnsupported { path, reason }
        }
        other => CoreError::ExecutableLaunch {
            reason: other.to_string(),
        },
    }
}

/// Default production launcher for new workspaces.
pub(super) fn default_executable_launcher() -> Arc<dyn ExecutableLauncher> {
    Arc::new(OsExecutableLauncher::new())
}
