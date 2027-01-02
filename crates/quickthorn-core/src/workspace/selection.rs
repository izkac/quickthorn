//! `impl Workspace`: the six `select.*` commands (Task 6.4-6.6), wiring
//! [`crate::selection`]'s pure operations onto the active tab plus the one
//! thing that needs live state — `select.toggle_size`'s cancellable
//! background directory-size job.
//!
//! # Find-results mode
//! While the active tab is in find-results mode (`find.feed_to_listbox`'s
//! overlay) these commands mark the fed hits instead (UX-10, see
//! [`super::fed_view`]): find windows carry no [`crate::listing::EntryId`]s,
//! and silently ticking entries of the listing underneath — which the pane
//! is not showing — would contaminate exactly what the user returns to when
//! the overlay exits. `select.toggle_size` marks a fed folder without
//! sizing it, and the context-menu scope commands stay directory-only.
//!
//! # Scoped to the active view, always
//! `select_by_pattern`/`deselect_by_pattern`/`invert_selection`/`select_all`
//! all read [`crate::session::ListingSession::resolve_view_ids`]/
//! [`crate::session::ListingSession::resolve_matching_view_ids`] — the
//! post-sort, post-filter set — and hand that straight to
//! [`crate::selection`]'s pure functions, which never see anything outside it.
//! A filtered-out entry is therefore never selected, deselected, or inverted
//! (see the group brief's design notes and this module's own filter-scoping
//! tests).
//!
//! # Filed against the enumeration they came from (F65 / ADR-0011)
//! Those four resolvers return the ids **and the enumeration epoch those ids
//! belong to**, from one hold of the table lock, and each command files the
//! pair through [`super::Tab::adopt_epoch_of`] before touching the selection.
//! Reading the tab's cached epoch (which `super::cursor::Workspace::active_tab_mut`
//! does, unlocked) and resolving the ids under a *separate* lock let a `Rescan`
//! commit in between, filing CURRENT ids under a STALE epoch — which every
//! epoch-checked reader then refuses, telling the user nothing is chosen for a
//! selection they can see. `select.toggle` is outside this by construction: it
//! stores an id the tab already holds and consults no listing at all.
//!
//! # The directory-size job (Task 6.6/6.7, re-founded on queryable state by
//! the group-7 fix round)
//! [`Workspace::toggle_selection_and_size`] resolves the target directory's
//! provider, spawns a background thread running
//! [`crate::selection::compute_dir_size`], and returns immediately — the
//! thread lands its result directly in queryable state
//! (`crate::session::DirectorySizeHandle::apply`, writing `Row.size`) and
//! that write emits an ORDINARY tagged `ListingUpdated` on the SAME bus
//! every other workspace event flows through (no bespoke event — see
//! [`super::events::WorkspaceEvent`]'s doc comment for why a
//! `select.toggle_size` result must be reachable by query, not only by
//! event). The job's cancel flag is held by a [`SizeJobHandle`] stored in
//! [`Workspace::size_jobs`], keyed by [`TabId`]; [`super::navigation::navigate_tab`]
//! — the single choke point every navigation (enter/parent/root/refresh/
//! swap/history/open-in-other-pane) funnels through — drops that tab's
//! entry on every call, which is what cancels every job whose tab has
//! navigated away (dropping [`SizeJobHandle`] sets all of its cancel flags).
//! Starting a second job on the same tab — `Space` on another folder while
//! the first is still being walked — ADDS to the tab's handle and leaves the
//! first job running (UX-04 follow-up: replacing it used to cancel the first
//! folder's walk, which then stayed "unknown size" forever).
//!
//! # Rescan and the directory-size job (watch follow-up; id-aliasing hazard
//! closed by the group-7 fix round)
//! A watch `Rescan` reassigns every `EntryId` in a tab's session exactly
//! the way a navigation does, so an outstanding size job's captured id (and
//! even its target path, if the directory itself was renamed/removed and
//! recreated) is stale in the same way — worse, on the write-directly-into-
//! queryable-state path, a stale id can come back OCCUPIED by a completely
//! unrelated fresh entry (a `Rescan` replaces the whole table, restarting
//! slot numbering from scratch; see `crate::session::DirectorySizeHandle`'s
//! doc comment for the exact hazard and how it was demonstrated). This is
//! now closed AT THE WRITE SITE, not merely bounded by a staleness window:
//! [`crate::session::DirectorySizeHandle`] captures the session's
//! `enumeration_epoch` when minted and `apply` compares it — under the same
//! table lock as the write — against the current epoch, discarding the
//! result outright if a `Rescan` landed in between. That guard is
//! unconditional and needs no cooperation from `Workspace` at all, unlike
//! the SEPARATE (and still-needed) `SizeJobHandle` cancellation this
//! section used to be about: `super::cursor::Workspace::active_tab_mut`
//! still drops a tab's `SizeJobHandle` whenever it observes a moved
//! enumeration epoch, which is what stops a STILL-RUNNING walk promptly
//! rather than letting it finish and then discarding the result — an
//! efficiency concern (stop wasted work early), not a correctness one
//! (correctness holds either way now).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use quickthorn_vfs::VfsName;

use crate::error::{CoreError, Result};
use crate::selection as sel;
use crate::view_shape::ViewShape;

use super::fed_view::FedRangeTarget;
use super::Workspace;

enum KeyboardRangeTarget {
    Relative(i64),
    First,
    Last,
}

/// Handle to a tab's live, cancellable `select.toggle_size` jobs — one
/// cancel flag per folder being sized. Dropping it sets every flag, which
/// [`crate::selection::compute_dir_size`] polls between directory listings
/// and once per entry — see the module docs for who drops this and when.
pub(super) struct SizeJobHandle {
    cancels: Vec<Arc<AtomicBool>>,
}

impl SizeJobHandle {
    pub(super) fn new(cancel: Arc<AtomicBool>) -> Self {
        Self {
            cancels: vec![cancel],
        }
    }

    /// Add another job to this tab's set (UX-04 follow-up: a second folder
    /// sized in the same tab must not cancel the first). Flags whose job
    /// already finished — the walk thread dropped its clone — are pruned
    /// here, so the set holds only jobs still running.
    pub(super) fn push(&mut self, cancel: Arc<AtomicBool>) {
        self.cancels.retain(|flag| Arc::strong_count(flag) > 1);
        self.cancels.push(cancel);
    }
}

impl Drop for SizeJobHandle {
    fn drop(&mut self) {
        for cancel in &self.cancels {
            cancel.store(true, Ordering::SeqCst);
        }
    }
}

impl Workspace {
    /// `select.toggle` (`Insert`): toggle the cursor entry's selection, then
    /// advance the cursor to the next view row. [`Self::cursor_down`]
    /// already implements exactly the "stop at the last row, don't
    /// overrun" rule this command needs (see its module docs), so this
    /// reuses it rather than re-deriving the same movement. A no-op (no
    /// toggle, no movement) when there is no cursor.
    pub fn toggle_selection(&mut self) -> Result<()> {
        if let Some(session) = self.active_tab().trash_session() {
            session.toggle_cursor_and_advance();
            return Ok(());
        }
        if self.active_tab_in_find_mode() {
            return self.toggle_fed_mark(true);
        }
        let tab = self.active_tab_mut();
        let Some(id) = tab.file()?.cursor() else {
            return Ok(());
        };
        sel::toggle(tab.file_mut()?.selection_mut(), id);
        self.mark_session_dirty();
        self.cursor_down()
    }

    /// `select.toggle_at`: atomically resolve a rendered row's id, view bound,
    /// and enumeration epoch, then toggle only that id and land the cursor on
    /// it. Unlike [`Self::toggle_selection`], this does not advance.
    ///
    /// An out-of-range index is refused before any tab state is borrowed
    /// mutably, so cursor, selection, and cached epoch remain unchanged.
    pub fn toggle_selection_at(&mut self, index: u64) -> Result<()> {
        if self.active_tab_in_find_mode() {
            return self.toggle_fed_mark_at(index);
        }
        let shape = ViewShape {
            has_parent: self.active_tab().file()?.has_parent(),
        };
        // The parent slot has no id. Toggling it changes neither marks nor
        // the cursor.
        let Some(content) = shape.to_content(index) else {
            return Ok(());
        };
        self.clear_keyboard_range_session();
        let (id, content_total, epoch) = self
            .active_tab()
            .file()?
            .session()
            .resolve_id_at_with_total(content);
        let total = shape.view_len(content_total);
        if !shape.in_view(index, content_total) {
            return Err(CoreError::CursorIndexOutOfRange { index, total });
        }
        let Some(id) = id else {
            return Err(CoreError::CursorIndexOutOfRange { index, total });
        };

        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        tab.file_mut()?.adopt_epoch_of(epoch);
        sel::toggle(tab.file_mut()?.selection_mut(), id);
        tab.file_mut()?.set_cursor(Some(id));

        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.range_to`: select the inclusive visible range between the
    /// current visible cursor and `index`, or just the target when no cursor
    /// from the observed enumeration is visible. Additive mode preserves all
    /// members; replace mode removes only visible outsiders, retaining
    /// selections hidden by the active filter.
    pub fn select_range_to(&mut self, index: u64, additive: bool) -> Result<()> {
        self.mark_range_to(index, additive, false)
    }

    /// `select.range_to {"deselect":true}`: unmark the same inclusive range
    /// and leave every other mark alone.
    pub fn deselect_range_to(&mut self, index: u64) -> Result<()> {
        self.mark_range_to(index, true, true)
    }

    fn mark_range_to(&mut self, index: u64, additive: bool, deselect: bool) -> Result<()> {
        if self.active_tab_in_find_mode() {
            return self.select_fed_range_to(index, additive, deselect);
        }
        let shape = ViewShape {
            has_parent: self.active_tab().file()?.has_parent(),
        };
        let on_parent = self.active_tab().file()?.on_parent();
        let (cursor, cursor_epoch) = self.active_tab().file()?.cursor_with_epoch();
        let (view_ids, epoch) = self.active_tab().file()?.session().resolve_view_ids();
        let content_total = view_ids.len() as u64;
        let total = shape.view_len(content_total);
        if index >= total {
            return Err(CoreError::CursorIndexOutOfRange { index, total });
        }
        // The parent slot has no id. A span that includes it marks the
        // content rows inside the span and never the parent itself.
        let anchor_view = if on_parent && cursor_epoch == epoch {
            0
        } else if cursor_epoch == epoch {
            cursor
                .and_then(|id| view_ids.iter().position(|&visible| visible == id))
                .map(|content| shape.to_view(content as u64))
                .unwrap_or(index)
        } else {
            index
        };
        let start = anchor_view.min(index);
        let end = anchor_view.max(index);
        let range: std::collections::HashSet<_> = view_ids
            .iter()
            .enumerate()
            .filter(|(content, _)| {
                let view = shape.to_view(*content as u64);
                view >= start && view <= end
            })
            .map(|(_, id)| *id)
            .collect();

        self.clear_keyboard_range_session();
        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        tab.file_mut()?.adopt_epoch_of(epoch);
        if !additive {
            let visible: std::collections::HashSet<_> = view_ids.iter().copied().collect();
            tab.file_mut()?
                .selection_mut()
                .retain(|id| !visible.contains(id) || range.contains(id));
        }
        if deselect {
            tab.file_mut()?
                .selection_mut()
                .retain(|id| !range.contains(id));
        } else {
            tab.file_mut()?.selection_mut().extend(range);
        }
        if let Some(content) = shape.to_content(index) {
            if let Some(&target_id) = view_ids.get(content as usize) {
                tab.file_mut()?.set_cursor(Some(target_id));
            }
        } else {
            tab.file_mut()?.set_parent_cursor();
        }

        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(())
    }

    pub(super) fn clear_keyboard_range_session(&mut self) {
        let side = self.active_side();
        if let Ok(file) = self.column_mut(side).active_mut().file_mut() {
            file.clear_keyboard_range();
        }
    }

    /// `select.context_prepare`: place the cursor and capture the menu's scope
    /// while preserving the marks.
    pub fn prepare_context_target(
        &mut self,
        args: crate::command::SelectContextPrepareArgs,
    ) -> Result<quickthorn_api::ContextScope> {
        if self.active_tab_in_find_mode() {
            return Err(CoreError::NothingChosen);
        }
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
        if args.folder {
            return self.prepare_folder_context(args);
        }
        let on_parent_slot = {
            let file = self.active_tab().file()?;
            let shape = ViewShape {
                has_parent: file.has_parent(),
            };
            (file.on_parent() && args.index.is_none())
                || args
                    .index
                    .is_some_and(|index| shape.to_content(index).is_none())
        };
        if on_parent_slot {
            // Same generation and source checks as `resolve_context_row`,
            // before moving the cursor. The parent has no id, so
            // the content resolver cannot run them for this slot.
            let file = self.active_tab().file()?;
            if let Some(expected) = args.generation {
                let actual = file.session().generation();
                if expected != actual {
                    return Err(CoreError::CursorGenerationMismatch { expected, actual });
                }
            }
            if let Some(expected) = args.source_id {
                let actual = file.session().source_id();
                if expected == 0 || expected != actual {
                    return Err(CoreError::ContextScopeStale);
                }
            }
            if args.index.is_none() {
                let (_, cursor_epoch) = file.cursor_with_epoch();
                if cursor_epoch != file.session().enumeration_epoch() {
                    return Err(CoreError::NothingChosen);
                }
            }
            self.clear_keyboard_range_session();
            let side = self.active_side();
            let file = self.column_mut(side).active_mut().file_mut()?;
            file.set_parent_cursor();
            // A keyboard menu acts on the marks even with the cursor on `..`;
            // only a pointer on `..` (or no marks) gets the parent-only menu.
            let keyboard_marks = args.index.is_none() && !file.selection().is_empty();
            let mark_count = file.selection().len() as u64;
            let captured = file.capture_context_scope(
                file.session().generation(),
                file.session().source_id(),
                file.enumeration_epoch(),
                None,
            );
            let scope = quickthorn_api::ContextScope {
                count: if keyboard_marks { mark_count } else { 0 },
                name: "..".to_owned(),
                token: captured.token,
                revision: captured.selection_revision,
                parent_only: !keyboard_marks,
                folder: None,
            };
            self.sync_quick_view();
            self.mark_session_dirty();
            return Ok(scope);
        }
        let (cursor, cursor_epoch) = self.active_tab().file()?.cursor_with_epoch();
        let shape = ViewShape {
            has_parent: self.active_tab().file()?.has_parent(),
        };
        let index = match args.index {
            Some(index) => shape.to_content(index),
            None => None,
        };
        let row = self.active_tab().file()?.session().resolve_context_row(
            index,
            cursor,
            cursor_epoch,
            args.generation,
            args.source_id,
            crate::session::CapturedToken::Absent,
        )?;
        // Cursor and marks share an epoch. Adopting a different one here
        // would clear the marks, so let normal listing reconciliation run first.
        if row.epoch != cursor_epoch {
            return Err(CoreError::ContextScopeStale);
        }
        self.clear_keyboard_range_session();

        let side = self.active_side();
        let file = self.column_mut(side).active_mut().file_mut()?;
        file.set_cursor(Some(row.id));
        let marks = file.selection();
        let target = (args.index.is_some() && !marks.contains(&row.id)).then_some(row.id);
        let mark_count = marks.len() as u64;
        let captured = file.capture_context_scope(row.generation, row.source_id, row.epoch, target);
        let count = if captured.target.is_some() {
            1
        } else {
            mark_count.max(1)
        };
        let scope = quickthorn_api::ContextScope {
            count,
            name: row.name,
            token: captured.token,
            revision: captured.selection_revision,
            parent_only: false,
            folder: None,
        };
        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(scope)
    }

    /// `select.context_prepare {"folder":true}`: capture the active tab's
    /// current folder for a background menu. Cursor and marks are untouched —
    /// folder actions target the captured folder, never the marked rows.
    ///
    /// Only `source_id` is compared: a replaced listing (navigation, refresh)
    /// is another folder capture, while a landed batch or sort that bumps the
    /// generation is still the same folder.
    fn prepare_folder_context(
        &mut self,
        args: crate::command::SelectContextPrepareArgs,
    ) -> Result<quickthorn_api::ContextScope> {
        if args.index.is_some() {
            return Err(CoreError::InvalidArguments {
                id: "select.context_prepare".into(),
                message: "a folder context has no row index".into(),
            });
        }
        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        let source_id = tab.file()?.session().source_id();
        if args.source_id.is_some_and(|expected| expected != source_id) {
            return Err(CoreError::ContextScopeStale);
        }
        let path = tab.file()?.path().clone();
        let name = path.segments().last().map_or_else(
            || path.to_string(),
            |name| name.as_os_str().to_string_lossy().into_owned(),
        );
        let folder = quickthorn_api::FolderTarget {
            pane: side,
            tab: tab.id(),
            source_id,
            path: path.to_string().into(),
        };
        let revision = tab.file()?.selection_revision();
        let token = tab
            .file_mut()?
            .capture_folder_context_scope(source_id, path);
        Ok(quickthorn_api::ContextScope {
            count: 1,
            name,
            token,
            revision,
            parent_only: false,
            folder: Some(folder),
        })
    }

    /// `Query::RenameTargetValidate`: the read-only object-identity evidence
    /// for one listing row.
    ///
    /// Deliberately answers a **value** rather than `Result`: an unresolved
    /// index, a superseded generation and a mismatched token are all "this is
    /// not the object you captured", which is a normal answer on the refresh
    /// reconciliation path, not a failure. `Ok(Err(_))` would force every
    /// caller to flatten the same two cases.
    ///
    /// An unknown `tab` is a real error ([`CoreError::UnknownTab`]) because the
    /// caller named something that does not exist, not a state of the world.
    ///
    /// Mutates nothing: no cursor place, no selection write, no keyboard-range
    /// reset, no session-dirty mark.
    ///
    /// `entry_token` is the token the caller captured from its listing window;
    /// this asks whether that token still identifies the row at `index` under
    /// `generation`/`source_id`.
    pub fn rename_target_identity(
        &self,
        tab: quickthorn_api::TabId,
        index: u64,
        generation: u64,
        source_id: u64,
        entry_token: &str,
    ) -> Result<quickthorn_api::RenameTargetIdentity> {
        let tab = self.find_tab(tab).ok_or(CoreError::UnknownTab(tab.get()))?;
        // Find hits have no parent entry. A directory window's index is a
        // view index, and the parent slot is not a renameable row.
        let shape = ViewShape {
            has_parent: tab.find_view().is_none() && tab.file()?.has_parent(),
        };
        let view_index = index;
        let Some(index) = shape.to_content(view_index) else {
            let session = tab.file()?.session();
            return Ok(quickthorn_api::RenameTargetIdentity {
                same_object: false,
                generation: session.generation(),
                source_id: session.source_id(),
                name: String::new(),
                entry_token: String::new(),
                index: view_index,
            });
        };
        let mut identity =
            tab.file()?
                .session()
                .rename_target_identity(index, generation, source_id, entry_token);
        // The session answers in content indices; the caller addresses rows
        // by view index (parent entry included).
        identity.index = if identity.same_object {
            shape.to_view(identity.index)
        } else {
            view_index
        };
        Ok(identity)
    }

    /// `select.context_release`: end the menu scope that holds `token`, on
    /// whichever tab holds it — a pane or tab switch while a dialog held the
    /// scope must not leave its row target behind. The active tab, marks and
    /// cursor stay in place. An unknown token changes nothing.
    pub fn release_context_scope(&mut self, token: u64) -> Result<()> {
        for side in [
            quickthorn_api::PaneSide::Left,
            quickthorn_api::PaneSide::Right,
        ] {
            let column = self.column_mut(side);
            for index in 0..column.tabs().len() {
                let Some(Ok(file)) = column.tab_mut(index).map(|tab| tab.file_mut()) else {
                    continue;
                };
                if file
                    .context_scope()
                    .is_some_and(|scope| scope.token == token)
                {
                    file.clear_context_scope();
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// `select.context_validate`: refuse if the captured listing or selection
    /// has changed since prepare.
    pub fn validate_context_scope(&self, token: u64) -> Result<()> {
        let tab = self.active_tab();
        let captured = tab
            .file()?
            .context_scope()
            .ok_or(CoreError::ContextScopeStale)?;
        if captured.token != token {
            return Err(CoreError::ContextScopeStale);
        }
        let session = tab.file()?.session();
        if let Some(folder) = &captured.folder {
            // Still the same folder while the tab shows it from the same
            // listing. Marks, batches, sorts and rescans do not change it.
            if session.source_id() != captured.source_id || tab.file()?.path() != folder {
                return Err(CoreError::ContextScopeStale);
            }
            return Ok(());
        }
        if session.generation() != captured.generation
            || session.source_id() != captured.source_id
            || session.enumeration_epoch() != captured.epoch
            || tab.file()?.selection_revision() != captured.selection_revision
        {
            return Err(CoreError::ContextScopeStale);
        }
        Ok(())
    }

    /// `select.range_up`: inclusive keyboard range one row toward the start.
    pub fn select_range_up(&mut self, additive: bool) -> Result<()> {
        self.select_range_by(-self.vertical_step(), additive)
    }

    /// Inclusive keyboard range `delta` view rows away.
    pub(super) fn select_range_by(&mut self, delta: i64, additive: bool) -> Result<()> {
        self.apply_keyboard_range(KeyboardRangeTarget::Relative(delta), additive)
    }

    /// `select.range_down`: inclusive keyboard range one row toward the end.
    pub fn select_range_down(&mut self, additive: bool) -> Result<()> {
        self.select_range_by(self.vertical_step(), additive)
    }

    /// `select.range_page_up`: inclusive keyboard range `rows` toward the start.
    pub fn select_range_page_up(&mut self, rows: u32, additive: bool) -> Result<()> {
        self.apply_keyboard_range(KeyboardRangeTarget::Relative(-i64::from(rows)), additive)
    }

    /// `select.range_page_down`: inclusive keyboard range `rows` toward the end.
    pub fn select_range_page_down(&mut self, rows: u32, additive: bool) -> Result<()> {
        self.apply_keyboard_range(KeyboardRangeTarget::Relative(i64::from(rows)), additive)
    }

    /// `select.range_first`: inclusive keyboard range to the first view row.
    pub fn select_range_first(&mut self, additive: bool) -> Result<()> {
        self.apply_keyboard_range(KeyboardRangeTarget::First, additive)
    }

    /// `select.range_last`: inclusive keyboard range to the last view row.
    pub fn select_range_last(&mut self, additive: bool) -> Result<()> {
        self.apply_keyboard_range(KeyboardRangeTarget::Last, additive)
    }

    fn apply_keyboard_range(&mut self, target: KeyboardRangeTarget, additive: bool) -> Result<()> {
        if self.active_tab_in_find_mode() {
            return self.select_fed_keyboard_range(match target {
                KeyboardRangeTarget::Relative(delta) => FedRangeTarget::Relative(delta),
                KeyboardRangeTarget::First => FedRangeTarget::First,
                KeyboardRangeTarget::Last => FedRangeTarget::Last,
            });
        }
        let shape = ViewShape {
            has_parent: self.active_tab().file()?.has_parent(),
        };
        let on_parent = self.active_tab().file()?.on_parent();
        let existing = self.active_tab().file()?.keyboard_range().cloned();
        let (cursor, cursor_epoch) = self.active_tab().file()?.cursor_with_epoch();
        let view = self
            .active_tab()
            .file()?
            .session()
            .resolve_keyboard_range_view(cursor, cursor_epoch);
        let total = shape.view_len(view.view_ids.len() as u64);
        if total == 0 {
            return Ok(());
        }
        // An unresolved cursor is not the parent slot. The old content index 0
        // is the first content row.
        let first_content = shape.to_view(0).min(total - 1);
        // Content ids live one past the parent slot. The parent itself is
        // a cursor position and never a markable id.
        let current = if on_parent {
            Some(0)
        } else {
            view.cursor.map(|content| shape.to_view(content as u64))
        };
        let continuing = existing.filter(|session| {
            session.additive == additive
                && session.epoch == view.epoch
                && match session.anchor {
                    super::tab::KeyboardRangeAnchor::Parent => shape.has_parent,
                    super::tab::KeyboardRangeAnchor::Entry(id) => view.view_ids.contains(&id),
                }
        });
        let target_index = match target {
            KeyboardRangeTarget::Relative(delta) => match current {
                None => first_content,
                Some(current) => {
                    if delta >= 0 {
                        current.saturating_add(delta as u64).min(total - 1)
                    } else {
                        current.saturating_sub(delta.unsigned_abs())
                    }
                }
            },
            KeyboardRangeTarget::First => 0,
            KeyboardRangeTarget::Last => total - 1,
        };
        let anchor_view = match &continuing {
            Some(session) => match session.anchor {
                super::tab::KeyboardRangeAnchor::Parent => 0,
                super::tab::KeyboardRangeAnchor::Entry(id) => view
                    .view_ids
                    .iter()
                    .position(|&visible| visible == id)
                    .map(|content| shape.to_view(content as u64))
                    .unwrap_or(current.unwrap_or(first_content)),
            },
            None => current.unwrap_or(first_content),
        };
        let start = anchor_view.min(target_index);
        let end = anchor_view.max(target_index);
        let range: std::collections::HashSet<_> = view
            .view_ids
            .iter()
            .enumerate()
            .filter(|(content, _)| {
                let view_index = shape.to_view(*content as u64);
                view_index >= start && view_index <= end && view.markable[*content]
            })
            .map(|(_, id)| *id)
            .collect();
        // The parent slot is the anchor itself. Substituting any id from
        // `range` would pin the next key to an arbitrary content row.
        let anchor = if shape.has_parent && anchor_view == 0 {
            Some(super::tab::KeyboardRangeAnchor::Parent)
        } else {
            shape
                .to_content(anchor_view)
                .and_then(|content| view.view_ids.get(content as usize).copied())
                .map(super::tab::KeyboardRangeAnchor::Entry)
        };
        let visible: std::collections::HashSet<_> = view.view_ids.iter().copied().collect();

        let side = self.active_side();
        let tab = self.column_mut(side).active_mut();
        tab.file_mut()?.adopt_epoch_of(view.epoch);
        let baseline = match continuing {
            Some(session) => session.baseline,
            None => {
                let captured = Arc::new(if additive {
                    tab.file()?.selection().clone()
                } else {
                    std::collections::HashSet::new()
                });
                if let Some(anchor) = anchor {
                    tab.file_mut()?
                        .set_keyboard_range(super::tab::KeyboardRangeSession {
                            anchor,
                            epoch: view.epoch,
                            additive,
                            baseline: captured.clone(),
                        });
                }
                captured
            }
        };
        if additive {
            tab.file_mut()?
                .selection_mut()
                .retain(|id| baseline.contains(id) || range.contains(id));
        } else {
            tab.file_mut()?
                .selection_mut()
                .retain(|id| !visible.contains(id) || range.contains(id));
        }
        tab.file_mut()?.selection_mut().extend(range);
        if let Some(content) = shape.to_content(target_index) {
            if let Some(&target_id) = view.view_ids.get(content as usize) {
                tab.file_mut()?.set_cursor(Some(target_id));
            }
        } else {
            tab.file_mut()?.set_parent_cursor();
        }

        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.pattern` (`Num +`): select every entry in the active view
    /// matching `pattern` — reuses the exact glob/substring matcher
    /// `nav.quick_filter` uses, so a filtered-out entry is never touched
    /// and the two commands can never disagree about what a pattern means.
    pub fn select_by_pattern(&mut self, pattern: &str) -> Result<()> {
        if self.active_tab_in_find_mode() {
            self.mark_fed_by_pattern(pattern, true);
            return Ok(());
        }
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        let (ids, epoch) = tab.file()?.session().resolve_matching_view_ids(pattern);
        tab.file_mut()?.adopt_epoch_of(epoch);
        sel::select(tab.file_mut()?.selection_mut(), ids);
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.pattern_deselect` (`Num -`): the deselecting mirror of
    /// [`Self::select_by_pattern`].
    ///
    /// On the raced path — a `Rescan` committing between this tab's
    /// reconciliation and the resolver's lock — [`Tab::adopt_epoch_of`] clears
    /// the whole selection before the deselect runs, so the result is an empty
    /// selection rather than "everything except the pattern". That follows from
    /// the spec's drop-rather-than-merge rule (merging would file ids from two
    /// enumerations under one epoch), and the outcome is the same one the user
    /// would reach by pressing this key again.
    pub fn deselect_by_pattern(&mut self, pattern: &str) -> Result<()> {
        if self.active_tab_in_find_mode() {
            self.mark_fed_by_pattern(pattern, false);
            return Ok(());
        }
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        let (ids, epoch) = tab.file()?.session().resolve_matching_view_ids(pattern);
        tab.file_mut()?.adopt_epoch_of(epoch);
        sel::deselect(tab.file_mut()?.selection_mut(), ids);
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.same_extension` (`Alt+Num +`): add every regular file in the
    /// active view sharing the cursor entry's extension to the selection.
    /// Refuses with a typed error without mutating selection when the cursor is
    /// `..`, a directory, or absent.
    pub fn select_same_extension(&mut self) -> Result<()> {
        self.apply_same_extension(true)
    }

    /// `select.deselect_same_extension` (`Alt+Num -`): remove every regular
    /// file in the active view sharing the cursor entry's extension from the
    /// selection. Refuses with a typed error without mutating selection when
    /// the cursor is `..`, a directory, or absent.
    pub fn deselect_same_extension(&mut self) -> Result<()> {
        self.apply_same_extension(false)
    }

    fn apply_same_extension(&mut self, select: bool) -> Result<()> {
        if self.active_tab_in_find_mode() {
            return self.mark_fed_same_extension(select);
        }
        let (cursor, cursor_epoch, path) = {
            let file = self.active_tab().file()?;
            if file.on_parent() {
                return Err(CoreError::NothingChosen);
            }
            let (cursor, epoch) = file.cursor_with_epoch();
            let Some(cursor) = cursor else {
                return Err(CoreError::NothingChosen);
            };
            (cursor, epoch, file.path().clone())
        };
        let case_insensitive = self.vfs_provider().case_insensitive_names(&path);
        let (resolution, epoch) = self
            .active_tab()
            .file()?
            .session()
            .resolve_same_extension_view_ids(cursor, cursor_epoch, case_insensitive);
        let ids = match resolution {
            crate::listing::SameExtensionResolution::MissingCursor => {
                return Err(CoreError::NothingChosen);
            }
            crate::listing::SameExtensionResolution::CursorIsDir(name) => {
                let mut dir_path = path;
                dir_path.push(name);
                return Err(quickthorn_vfs::VfsError::IsADirectory {
                    path: dir_path.display(),
                }
                .into());
            }
            crate::listing::SameExtensionResolution::Matched(ids) => ids,
        };
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        tab.file_mut()?.adopt_epoch_of(epoch);
        if select {
            sel::select(tab.file_mut()?.selection_mut(), ids);
        } else {
            sel::deselect(tab.file_mut()?.selection_mut(), ids);
        }
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.invert` (`Num *`): flip every entry in the active view. An
    /// entry hidden by the active filter is neither read nor written, so a
    /// hidden-but-selected entry survives an invert untouched.
    ///
    /// On the raced path (see [`Self::deselect_by_pattern`]) the prior
    /// selection is dropped before the flip, so an invert degenerates to a
    /// select-all of the rebuilt view. Deliberate for the same reason: the
    /// selection being inverted belonged to an enumeration that no longer
    /// exists, and inverting against it would mix two id spaces.
    pub fn invert_selection(&mut self) -> Result<()> {
        if self.active_tab_in_find_mode() {
            self.mark_all_fed(false);
            return Ok(());
        }
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        let (ids, epoch) = tab.file()?.session().resolve_view_ids();
        tab.file_mut()?.adopt_epoch_of(epoch);
        sel::invert(tab.file_mut()?.selection_mut(), &ids);
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.all` (`Ctrl+A`): select every entry in the active view.
    /// Additive, like every other operation here — an entry hidden by the
    /// active filter, even one already selected from before the filter was
    /// applied, is left exactly as it was.
    pub fn select_all(&mut self) -> Result<()> {
        if let Some(session) = self.active_tab().trash_session() {
            session.select_all();
            return Ok(());
        }
        if self.active_tab_in_find_mode() {
            self.mark_all_fed(true);
            return Ok(());
        }
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        let (ids, epoch) = tab.file()?.session().resolve_view_ids();
        tab.file_mut()?.adopt_epoch_of(epoch);
        sel::select(tab.file_mut()?.selection_mut(), ids);
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.clear`: remove every mark from the active tab — including marks
    /// an active filter hides — and keep the cursor where it is. A pane
    /// background click issues this. Touches no id, so it needs no epoch
    /// adoption, and it leaves the previous completed-copy snapshot alone
    /// (`select.restore_previous` stays exactly as available as before).
    pub fn clear_selection(&mut self) -> Result<()> {
        if let Some(session) = self.active_tab().trash_session() {
            session.clear_selection();
            return Ok(());
        }
        if self.active_tab_in_find_mode() {
            self.clear_fed_marks();
            return Ok(());
        }
        self.clear_keyboard_range_session();
        let tab = self.active_tab_mut();
        if !tab.file()?.selection().is_empty() {
            tab.file_mut()?.selection_mut().clear();
        }
        self.mark_session_dirty();
        Ok(())
    }

    /// `select.toggle_size` (`Space`): toggle the cursor entry's selection,
    /// and if it names a directory, kick off a cancellable background
    /// recursive size computation. Returns as soon as the background thread
    /// is spawned — never waits on the walk. A no-op beyond the toggle when
    /// there is no cursor, the cursor no longer resolves, or the entry is a
    /// file.
    ///
    /// On completion, the computed size is written directly into the tab's
    /// queryable state — [`crate::session::DirectorySizeHandle::apply`]
    /// lands it in `Row.size` and emits an ordinary tagged `ListingUpdated`
    /// (no separate wire event; see [`WorkspaceEvent`]'s doc comment) —
    /// rather than reporting ONLY through an event: `Command::Execute` makes
    /// this command dispatchable from the wire, and a command whose entire
    /// result is unobservable to a query-only consumer is not a wired
    /// capability.
    pub fn toggle_selection_and_size(&mut self) -> Result<()> {
        if let Some(session) = self.active_tab().trash_session() {
            session.toggle_cursor_and_advance();
            return Ok(());
        }
        if self.active_tab_in_find_mode() {
            // Fed results mark without walking: a folder hit's size stays
            // unknown here (Close results and Space in its folder sizes it).
            return self.toggle_fed_mark(false);
        }
        // The parent entry has no id and is not a directory to walk.
        if self.active_tab().file()?.on_parent() {
            return Err(CoreError::NothingChosen);
        }
        self.clear_keyboard_range_session();
        let tab_id = self.active_tab().id();

        let (id, target) = {
            let tab = self.active_tab_mut();
            let Some(id) = tab.file()?.cursor() else {
                return Ok(());
            };
            sel::toggle(tab.file_mut()?.selection_mut(), id);

            // `cursor_row_within_epoch`, not `session().entry(id)`: this
            // resolution becomes a `VPath` that a background thread WALKS
            // RECURSIVELY, so a cursor id superseded between
            // `active_tab_mut`'s reconciliation and this read would size a
            // directory the user never pointed at — an alias, not a refusal,
            // and the one place in this module where that direction was
            // reachable (ADR-0011 / F60). A stale id now yields `None`, which
            // lands on the same "cursor is not a directory" path that already
            // starts no job. The toggle above stays: it files `id` under the
            // tab's cached epoch, so if that epoch is stale every reader
            // refuses it rather than resolving it.
            let target = match tab.file()?.cursor_row_within_epoch() {
                Some(row) if row.is_dir => {
                    let mut target = tab.file()?.path().clone();
                    target.push(VfsName::from(row.name.as_str()));
                    Some(target)
                }
                _ => None,
            };
            (id, target)
        };
        self.mark_session_dirty();

        let Some(target) = target else {
            return Ok(());
        };

        let (provider, relative) = self.mounts.resolve(&target)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_for_job = Arc::clone(&cancel);
        let size_handle = self.active_tab().file()?.session().directory_size_handle();
        size_handle.set_running(id, true);
        thread::spawn(move || {
            match sel::compute_dir_size(provider.as_ref(), &relative, &cancel_for_job) {
                Some(size) => size_handle.apply(id, size),
                None => size_handle.set_running(id, false),
            }
        });
        // Another folder's walk in this tab keeps running: jobs are added
        // to the tab's set, never replace it.
        match self.size_jobs.get_mut(&tab_id) {
            Some(jobs) => jobs.push(cancel),
            None => {
                self.size_jobs.insert(tab_id, SizeJobHandle::new(cancel));
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::PaneSide;
    use crate::session::ListingUpdated;
    use crate::workspace::TaggedEvent;
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{
        Capabilities, ListOptions, ListingStream, MountTable, VPath, VfsProvider, WatchStream,
    };
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::super::events::test_support::{poll_for_tagged_event, POLL_TICK};
    use super::super::events::WorkspaceEvent;

    use super::super::TabId;

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid test path")
    }

    fn mounts(vfs: FakeVfs) -> MountTable {
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
        table
    }

    fn wait_complete(session: &crate::session::ListingSession) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "enumeration never completed");
    }

    fn workspace(vfs: FakeVfs, left: &str, right: &str) -> Workspace {
        let ws = Workspace::new(mounts(vfs), vp(left), vp(right)).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws
    }

    fn cursor_to_name(ws: &mut Workspace, name: &str) {
        let tab = ws.column(PaneSide::Left).active();
        let total = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX)
            .total;
        for i in 0..total {
            if let Some(id) = tab.file().expect("file fixture").session().id_at(i) {
                if tab
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|r| r.name)
                    .as_deref()
                    == Some(name)
                {
                    ws.column_mut(PaneSide::Left)
                        .active_mut()
                        .file_mut()
                        .expect("file fixture")
                        .set_cursor(Some(id));
                    return;
                }
            }
        }
        panic!("no entry named {name:?} in the active view");
    }

    fn selected_names(ws: &Workspace) -> std::collections::BTreeSet<String> {
        let tab = ws.column(PaneSide::Left).active();
        tab.file()
            .expect("file fixture")
            .selection()
            .iter()
            .filter_map(|&id| {
                tab.file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|r| r.name)
            })
            .collect()
    }

    fn context_workspace() -> Workspace {
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/marked.txt", 1)
                .file("/a/hidden.log", 2)
                .file("/a/target.txt", 3)
                .build(),
            "/a",
            "/a",
        );
        for name in ["marked.txt", "hidden.log"] {
            let index = context_index(&ws, name);
            ws.toggle_selection_at(index).expect("mark fixture row");
        }
        ws
    }

    fn context_index(ws: &Workspace, name: &str) -> u64 {
        ws.active_tab()
            .file()
            .expect("file tab")
            .query_window(0, u32::MAX)
            .rows
            .iter()
            .position(|row| row.name == name)
            .expect("fixture row is visible") as u64
    }

    fn prepare_context(ws: &mut Workspace, index: Option<u64>) -> quickthorn_api::ContextScope {
        ws.prepare_context_target(crate::command::SelectContextPrepareArgs {
            index,
            ..Default::default()
        })
        .expect("prepare context")
    }

    #[test]
    fn context_prepare_on_marked_row_keeps_and_counts_all_marks() {
        let mut ws = context_workspace();
        let target = "marked.txt";
        let marks = selected_names(&ws);
        assert!(marks.contains(target));
        let index = context_index(&ws, target);

        let scope = prepare_context(&mut ws, Some(index));

        assert_eq!(scope.name, target);
        assert_eq!(scope.count, marks.len() as u64);
        assert_eq!(selected_names(&ws), marks);
        assert_eq!(
            ws.active_tab()
                .file()
                .unwrap()
                .context_scope()
                .unwrap()
                .target,
            None
        );
    }

    #[test]
    fn context_prepare_on_unmarked_row_keeps_hidden_marks_and_counts_one() {
        let mut ws = context_workspace();
        let target = "target.txt";
        let marks = selected_names(&ws);
        assert!(marks.contains("hidden.log") && !marks.contains(target));
        ws.quick_filter("*.txt").expect("hide the marked log");
        cursor_to_name(&mut ws, "marked.txt");
        let file = ws.active_tab().file().expect("file tab");
        let (rendered, ids) = file.query_window_with_ids(0, u32::MAX, None);
        assert!(!rendered.rows.iter().any(|row| row.name == "hidden.log"));
        let revision = file.selection_revision();
        let index = context_index(&ws, target);
        let target_id = ids[index as usize].expect("content row id");
        assert_ne!(rendered.cursor_index, Some(index));

        let scope = prepare_context(&mut ws, Some(index));

        assert_eq!(scope.name, target);
        assert_eq!(scope.count, [target].len() as u64);
        assert_eq!(scope.revision, revision);
        assert_eq!(selected_names(&ws), marks);
        let file = ws.active_tab().file().expect("file tab");
        assert_eq!(file.query_window(0, u32::MAX).cursor_index, Some(index));
        assert_eq!(file.context_scope().unwrap().target, Some(target_id));
    }

    #[test]
    fn context_file_actions_follow_the_live_target_then_the_marks() {
        let mut ws = context_workspace();
        let target = "target.txt";
        let marked = "marked.txt";
        let hidden = "hidden.log";
        let index = context_index(&ws, target);
        let marked_paths = [vp("/a/hidden.log"), vp("/a/marked.txt")];
        let check = |ws: &mut Workspace, paths: &[VPath], names: &[&str]| {
            assert_eq!(ws.chosen_paths().expect("chosen paths"), paths);
            let export = ws
                .capture_clipboard_files(
                    false,
                    crate::workspace::clipboard_offer_for("file.copy_path"),
                    None,
                )
                .expect("copy path export");
            let exported: Vec<_> = export
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect();
            assert_eq!(exported, names);
        };

        let scope = prepare_context(&mut ws, Some(index));
        check(&mut ws, &[vp("/a/target.txt")], &[target]);
        let export = ws
            .capture_clipboard_files(
                false,
                crate::workspace::clipboard_offer_for("file.copy_path"),
                Some(context_index(&ws, hidden)),
            )
            .expect("copy path export with a fallback row");
        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            [target]
        );
        ws.release_context_scope(scope.token).expect("release");
        check(&mut ws, &marked_paths, &[hidden, marked]);

        let scope = prepare_context(&mut ws, Some(index));
        cursor_to_name(&mut ws, hidden);
        assert!(matches!(
            ws.validate_context_scope(scope.token),
            Err(CoreError::ContextScopeStale)
        ));
        check(&mut ws, &marked_paths, &[hidden, marked]);

        let marked_index = context_index(&ws, marked);
        prepare_context(&mut ws, Some(marked_index));
        check(&mut ws, &marked_paths, &[hidden, marked]);

        cursor_to_name(&mut ws, target);
        prepare_context(&mut ws, None);
        check(&mut ws, &marked_paths, &[hidden, marked]);

        prepare_context(&mut ws, Some(index));
        ws.toggle_selection_at(marked_index)
            .expect("unmark fixture row");
        check(&mut ws, &[vp("/a/hidden.log")], &[hidden]);
    }

    #[test]
    fn context_capture_keeps_the_row_after_release_and_refuses_changed_marks() {
        let mut ws = context_workspace();
        let marks = selected_names(&ws);
        let mark_paths: Vec<_> = marks.iter().map(|name| vp(&format!("/a/{name}"))).collect();
        let marked_capture = ws.capture_chosen_scope().expect("capture marks");
        assert_eq!(
            ws.chosen_paths_captured(Some(&marked_capture))
                .expect("resolve marks"),
            mark_paths
        );

        let target = "target.txt";
        let index = context_index(&ws, target);
        let scope = prepare_context(&mut ws, Some(index));
        let row_capture = ws.capture_chosen_scope().expect("capture row target");
        assert!(matches!(
            &row_capture.source,
            quickthorn_api::ChosenSource::Directory {
                cursor_token: Some(_),
                ..
            }
        ));
        assert_eq!(
            ws.chosen_paths_captured(Some(&marked_capture))
                .expect("resolve captured marks during row scope"),
            mark_paths
        );

        ws.release_context_scope(scope.token)
            .expect("release row scope");
        assert_eq!(
            ws.chosen_paths_captured(Some(&row_capture))
                .expect("resolve captured row after release"),
            [vp(&format!("/a/{target}"))]
        );
        assert_eq!(selected_names(&ws), marks);

        let marked_index = context_index(&ws, "marked.txt");
        ws.toggle_selection_at(marked_index).expect("change marks");
        assert!(matches!(
            ws.chosen_paths_captured(Some(&row_capture)),
            Err(CoreError::ContextScopeStale)
        ));
    }

    /// A folder that changes under an open menu must not turn "this row" into
    /// "the marked files": a Delete or Move would then take the wrong ones.
    #[test]
    fn a_folder_change_under_a_row_menu_refuses_the_action_and_spares_the_marks() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/b")
            .file("/a/marked.txt", 1)
            .file("/a/hidden.log", 2)
            .file("/a/target.txt", 3)
            .file("/a/leaving.txt", 4)
            .build();
        let folder = vfs.watch_script(&vp("/a"));
        let mut ws = workspace(vfs, "/a", "/b");
        for name in ["marked.txt", "hidden.log"] {
            let index = context_index(&ws, name);
            ws.toggle_selection_at(index).expect("mark fixture row");
        }
        let index = context_index(&ws, "target.txt");
        let scope = prepare_context(&mut ws, Some(index));
        assert_eq!(ws.chosen_paths().expect("row"), [vp("/a/target.txt")]);
        let generation = |ws: &Workspace| ws.active_tab().file().unwrap().session().generation();
        let before = generation(&ws);

        folder.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a/leaving.txt"),
            kind: quickthorn_vfs::WatchEventKind::Deleted,
        });
        let deadline = Instant::now() + Duration::from_secs(30);
        while generation(&ws) == before {
            assert!(Instant::now() < deadline, "no folder change");
            std::thread::sleep(Duration::from_millis(2));
        }

        for refused in [
            ws.chosen_paths().map(|_| ()),
            ws.chosen_targets_captured(None).map(|_| ()),
            ws.capture_chosen_scope().map(|_| ()),
        ] {
            assert!(
                matches!(refused, Err(CoreError::ContextScopeStale)),
                "{refused:?}"
            );
        }

        ws.release_context_scope(scope.token).expect("release");
        assert_eq!(
            ws.chosen_paths().expect("marks"),
            [vp("/a/hidden.log"), vp("/a/marked.txt")]
        );
    }

    #[test]
    fn keyboard_context_prepare_counts_the_marks_with_cursor_on_unmarked_row() {
        let mut ws = context_workspace();
        let target = "target.txt";
        cursor_to_name(&mut ws, target);
        let marks = selected_names(&ws);
        assert!(!marks.contains(target));

        let scope = prepare_context(&mut ws, None);

        assert_eq!(scope.name, target);
        assert_eq!(scope.count, marks.len() as u64);
        assert_eq!(selected_names(&ws), marks);
        assert_eq!(
            ws.active_tab()
                .file()
                .unwrap()
                .context_scope()
                .unwrap()
                .target,
            None
        );
    }

    #[test]
    fn parent_context_prepare_keeps_the_marks() {
        let mut ws = context_workspace();
        let marks = selected_names(&ws);
        let parent = "..";
        let index = context_index(&ws, parent);

        let scope = prepare_context(&mut ws, Some(index));

        assert!(scope.parent_only);
        assert_eq!(scope.name, parent);
        assert_eq!(selected_names(&ws), marks);
        let file = ws.active_tab().file().expect("file tab");
        assert!(file.on_parent());
        assert_eq!(file.context_scope().unwrap().target, None);
    }

    #[test]
    fn keyboard_context_prepare_on_parent_with_marks_acts_on_the_marks() {
        let mut ws = context_workspace();
        let marks = selected_names(&ws);
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file tab")
            .set_parent_cursor();

        let scope = prepare_context(&mut ws, None);

        assert!(!scope.parent_only);
        assert_eq!(scope.count, marks.len() as u64);
        assert_eq!(selected_names(&ws), marks);
        assert_eq!(
            ws.chosen_paths().expect("chosen paths"),
            [vp("/a/hidden.log"), vp("/a/marked.txt")]
        );
    }

    #[test]
    fn context_release_after_a_pane_switch_ends_the_row_target_on_its_own_tab() {
        let mut ws = context_workspace();
        let index = context_index(&ws, "target.txt");
        let scope = prepare_context(&mut ws, Some(index));
        ws.set_active_side(PaneSide::Right);

        ws.release_context_scope(scope.token).expect("release");

        assert_eq!(ws.active_side(), PaneSide::Right);
        let left = ws.column(PaneSide::Left).active().file().expect("file tab");
        assert!(left.context_scope().is_none());
        assert!(left.live_context_target().is_none());
    }

    #[test]
    fn context_release_preserves_marks_and_cursor_and_only_ends_the_current_scope() {
        let mut ws = context_workspace();
        let index = context_index(&ws, "target.txt");
        let stale = prepare_context(&mut ws, Some(index));
        let current = prepare_context(&mut ws, Some(index));
        let marks = selected_names(&ws);
        let file = ws.active_tab().file().expect("file tab");
        let cursor = file.cursor_with_epoch();
        let revision = file.selection_revision();

        ws.release_context_scope(stale.token)
            .expect("stale release");
        assert!(ws.validate_context_scope(current.token).is_ok());
        assert_eq!(selected_names(&ws), marks);
        assert_eq!(
            ws.active_tab()
                .file()
                .expect("file tab")
                .cursor_with_epoch(),
            cursor
        );

        ws.release_context_scope(current.token).expect("release");
        assert!(matches!(
            ws.validate_context_scope(current.token),
            Err(CoreError::ContextScopeStale)
        ));
        assert_eq!(selected_names(&ws), marks);
        let file = ws.active_tab().file().expect("file tab");
        assert_eq!(file.cursor_with_epoch(), cursor);
        assert_eq!(file.selection_revision(), revision);
    }

    // --- select.toggle (Insert) ---------------------------------------

    #[test]
    fn toggle_selects_the_cursor_entry_and_advances_to_the_next_row() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "aaa.txt");

        ws.toggle_selection().expect("toggle must succeed");

        assert_eq!(selected_names(&ws), ["aaa.txt".to_owned()].into());
        let cursor_name = {
            let tab = ws.column(PaneSide::Left).active();
            tab.file()
                .expect("file fixture")
                .cursor()
                .and_then(|id| tab.file().expect("file fixture").session().entry(id))
                .map(|r| r.name)
        };
        assert_eq!(
            cursor_name.as_deref(),
            Some("bbb.txt"),
            "the cursor must advance to the following row"
        );
    }

    /// The mutation-testing guard named in the group brief: `Insert` at the
    /// FINAL view row must toggle and leave the cursor exactly where it was
    /// — not overrun past the end.
    #[test]
    fn toggle_at_the_final_row_does_not_overrun() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "bbb.txt");

        ws.toggle_selection().expect("toggle must succeed");

        assert_eq!(selected_names(&ws), ["bbb.txt".to_owned()].into());
        let cursor_name = {
            let tab = ws.column(PaneSide::Left).active();
            tab.file()
                .expect("file fixture")
                .cursor()
                .and_then(|id| tab.file().expect("file fixture").session().entry(id))
                .map(|r| r.name)
        };
        assert_eq!(
            cursor_name.as_deref(),
            Some("bbb.txt"),
            "the cursor must stay on the final row, not overrun"
        );
    }

    #[test]
    fn toggle_at_preserves_other_members_and_moves_cursor_to_target() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/alpha.txt", 1)
            .file("/a/bravo.txt", 1)
            .file("/a/charlie.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        for name in ["alpha.txt", "charlie.txt"] {
            cursor_to_name(&mut ws, name);
            ws.toggle_selection().expect("seed selection");
        }
        let file = ws.active_tab().file().expect("file fixture");
        let content = file
            .session()
            .query_window(0, u32::MAX)
            .rows
            .iter()
            .position(|row| row.name == "bravo.txt")
            .expect("bravo.txt is visible") as u64;
        let target = ViewShape {
            has_parent: file.has_parent(),
        }
        .to_view(content);

        ws.toggle_selection_at(target).expect("toggle at target");

        assert_eq!(
            selected_names(&ws),
            ["alpha.txt", "bravo.txt", "charlie.txt"]
                .map(str::to_owned)
                .into()
        );
        assert_eq!(
            ws.active_tab()
                .file()
                .expect("file fixture")
                .cursor()
                .and_then(|id| ws
                    .active_tab()
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(id))
                .map(|row| row.name),
            Some("bravo.txt".to_owned()),
            "toggle_at must land the cursor on the target, not advance it"
        );

        ws.toggle_selection_at(target).expect("toggle target off");
        assert_eq!(
            selected_names(&ws),
            ["alpha.txt", "charlie.txt"].map(str::to_owned).into(),
            "toggling the target off must preserve every other member"
        );
    }

    #[test]
    fn toggle_at_invalid_index_is_non_destructive() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/alpha.txt", 1)
            .file("/a/bravo.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "alpha.txt");
        ws.toggle_selection().expect("seed selection");
        let before_cursor = ws.active_tab().file().expect("file fixture").cursor();
        let before_selection = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .selection()
            .clone();
        let file = ws.active_tab().file().expect("file fixture");
        let total = ViewShape {
            has_parent: file.has_parent(),
        }
        .view_len(file.session().query_window(0, 0).total);

        let error = ws
            .toggle_selection_at(total)
            .expect_err("the first index after the fixture view must be refused");

        assert_eq!(
            error,
            crate::CoreError::CursorIndexOutOfRange {
                index: total,
                total,
            }
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").cursor(),
            before_cursor
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").selection(),
            &before_selection
        );
        assert!(
            ws.active_tab()
                .file()
                .expect("file fixture")
                .rows_within_epoch(&before_selection.iter().copied().collect::<Vec<_>>())
                .is_some(),
            "a rejected target must not change the tab's cached enumeration epoch"
        );
    }

    #[test]
    fn toggle_at_survives_a_rescan_committing_inside_target_resolution() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/")
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let vfs_for_hook = Arc::clone(&vfs);
        let mut ws = workspace_on_shared_vfs(vfs, "/a", "/", clock.clone());
        // View index 0 is the parent entry. The first content row is what
        // sorts to `newdir` once the rescan commits inside resolution.
        let target = ViewShape {
            has_parent: ws.active_tab().file().expect("file fixture").has_parent(),
        }
        .to_view(0);

        let fired = Arc::new(AtomicBool::new(false));
        let fired_in_hook = Arc::clone(&fired);
        crate::session::arm_view_resolve_interleave(move |session| {
            fired_in_hook.store(true, Ordering::SeqCst);
            vfs_for_hook.mkdir(&vp("/a/newdir")).expect("mkdir");
            script.emit(quickthorn_vfs::WatchEvent {
                path: vp("/a"),
                kind: quickthorn_vfs::WatchEventKind::Rescan,
            });
            settle_then_advance_past_debounce(&clock);
            assert!(
                wait_for(|| session.enumeration_epoch() > 0, Duration::from_secs(30)),
                "the rescan must commit before target resolution takes the table lock"
            );
        });

        ws.toggle_selection_at(target)
            .expect("toggle-at must resolve against the landed rescan");

        assert!(
            fired.load(Ordering::SeqCst),
            "the interleave hook never ran"
        );
        assert_eq!(
            ws.chosen_paths()
                .expect("the selected target must be actionable in its recorded epoch"),
            vec![vp("/a/newdir")],
            "row zero after the rescan is the newly sorted-first directory"
        );
        assert_eq!(
            ws.cursor_path()
                .expect("the cursor target must be actionable in its recorded epoch"),
            vp("/a/newdir")
        );
    }

    // --- select.range_to (pointer Shift/Ctrl+Shift) -------------------

    fn view_index_of(ws: &Workspace, name: &str) -> u64 {
        let file = ws.active_tab().file().expect("file fixture");
        let content =
            file.session()
                .query_window(0, u32::MAX)
                .rows
                .iter()
                .position(|row| row.name == name)
                .unwrap_or_else(|| panic!("no visible entry named {name:?}")) as u64;
        ViewShape {
            has_parent: file.has_parent(),
        }
        .to_view(content)
    }

    #[test]
    fn range_to_replaces_visible_members_with_the_inclusive_anchor_target_range() {
        let names = [
            "alpha.txt",
            "bravo.txt",
            "charlie.txt",
            "delta.txt",
            "echo.txt",
        ];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .file("/a/charlie.txt", 1)
                .file("/a/delta.txt", 1)
                .file("/a/echo.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        for name in [names[0], names[4]] {
            let index = view_index_of(&ws, name);
            ws.toggle_selection_at(index)
                .expect("seed visible selection");
        }
        cursor_to_name(&mut ws, names[1]);
        let target = view_index_of(&ws, names[3]);

        ws.select_range_to(target, false).expect("replace range");

        assert_eq!(
            selected_names(&ws),
            names[1..=3].iter().map(|name| (*name).to_owned()).collect(),
            "replace must select the inclusive range and remove visible outsiders"
        );
        assert_eq!(
            ws.cursor_path()
                .expect("range target cursor must be actionable"),
            vp(&format!("/a/{}", names[3]))
        );
    }

    #[test]
    fn range_to_adds_an_inclusive_range_without_clearing_existing_members() {
        let names = [
            "alpha.txt",
            "bravo.txt",
            "charlie.txt",
            "delta.txt",
            "echo.txt",
        ];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .file("/a/charlie.txt", 1)
                .file("/a/delta.txt", 1)
                .file("/a/echo.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        let disjoint = view_index_of(&ws, names[0]);
        ws.toggle_selection_at(disjoint)
            .expect("seed disjoint member");
        cursor_to_name(&mut ws, names[2]);
        let target = view_index_of(&ws, names[4]);

        ws.select_range_to(target, true).expect("add range");

        let expected: std::collections::BTreeSet<_> = names
            .iter()
            .enumerate()
            .filter(|(index, _)| *index == 0 || *index >= 2)
            .map(|(_, name)| (*name).to_owned())
            .collect();
        assert_eq!(selected_names(&ws), expected);
    }

    #[test]
    fn deselect_range_to_unmarks_the_range_and_keeps_the_other_marks() {
        let names = ["alpha.txt", "bravo.txt", "charlie.txt", "delta.txt"];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .file("/a/charlie.txt", 1)
                .file("/a/delta.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        for name in names {
            let index = view_index_of(&ws, name);
            ws.toggle_selection_at(index).expect("mark every row");
        }
        cursor_to_name(&mut ws, names[2]);
        let target = view_index_of(&ws, names[1]);

        ws.deselect_range_to(target).expect("unmark range");

        assert_eq!(
            selected_names(&ws),
            [names[0].to_owned(), names[3].to_owned()].into()
        );
        assert_eq!(
            ws.cursor_path().expect("cursor follows the drag"),
            vp(&format!("/a/{}", names[1]))
        );
    }

    #[test]
    fn range_to_uses_the_target_as_anchor_when_cursor_is_missing() {
        let names = ["alpha.txt", "bravo.txt", "charlie.txt"];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .file("/a/charlie.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        ws.active_tab_mut()
            .file_mut()
            .expect("file")
            .set_cursor(None);
        assert!(
            ws.active_tab()
                .file()
                .expect("file fixture")
                .cursor()
                .is_none(),
            "fixture starts without a cursor"
        );
        let target = view_index_of(&ws, names[1]);

        ws.select_range_to(target, false)
            .expect("single-target range");

        assert_eq!(selected_names(&ws), [names[1].to_owned()].into());
        assert_eq!(
            ws.cursor_path().expect("target cursor must be actionable"),
            vp(&format!("/a/{}", names[1]))
        );
    }

    #[test]
    fn range_to_preserves_hidden_selection_and_ignores_a_filtered_cursor_anchor() {
        let hidden = "hidden.log";
        let visible = [
            "visible-alpha.txt",
            "visible-bravo.txt",
            "visible-charlie.txt",
        ];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/hidden.log", 1)
                .file("/a/visible-alpha.txt", 1)
                .file("/a/visible-bravo.txt", 1)
                .file("/a/visible-charlie.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        ws.toggle_selection_at(view_index_of(&ws, hidden))
            .expect("seed hidden selection");
        let hidden_id = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("hidden cursor seeded");
        ws.quick_filter("visible")
            .expect("hide cursor and hidden selection");
        let visible_outsider = view_index_of(&ws, visible[0]);
        ws.toggle_selection_at(visible_outsider)
            .expect("seed visible outsider");
        // Restore the filtered-out cursor after toggle-at moved it.
        ws.active_tab_mut()
            .file_mut()
            .expect("file fixture")
            .set_cursor(Some(hidden_id));
        let target = view_index_of(&ws, visible[1]);

        ws.select_range_to(target, false)
            .expect("replace filtered range");

        assert_eq!(
            selected_names(&ws),
            [hidden.to_owned(), visible[1].to_owned()].into(),
            "the hidden selection survives, while a hidden cursor cannot anchor a visible range"
        );
    }

    #[test]
    fn range_to_invalid_index_is_non_destructive() {
        let names = ["alpha.txt", "bravo.txt"];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        let seed = view_index_of(&ws, names[0]);
        ws.toggle_selection_at(seed)
            .expect("seed selection and cursor");
        ws.toggle_quick_view().expect("enable quick view");
        let before_quick_view = ws
            .quick_view_session()
            .map(|session| session.path().clone());
        ws.session_dirty = false;
        let before_cursor = ws.active_tab().file().expect("file fixture").cursor();
        let before_selection = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .selection()
            .clone();
        let file = ws.active_tab().file().expect("file fixture");
        let total = ViewShape {
            has_parent: file.has_parent(),
        }
        .view_len(file.session().query_window(0, 0).total);

        let error = ws
            .select_range_to(total, false)
            .expect_err("first index outside fixture view must be refused");

        assert_eq!(
            error,
            crate::CoreError::CursorIndexOutOfRange {
                index: total,
                total
            }
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").cursor(),
            before_cursor
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").selection(),
            &before_selection
        );
        assert_eq!(
            ws.quick_view_session().map(|session| session.path()),
            before_quick_view.as_ref(),
            "refusal must not resync quick view"
        );
        assert!(
            !ws.session_dirty,
            "refusal must not dirty session persistence"
        );
        assert!(
            ws.active_tab()
                .file()
                .expect("file fixture")
                .rows_within_epoch(&before_selection.iter().copied().collect::<Vec<_>>())
                .is_some(),
            "refusal must not change the cached enumeration epoch"
        );
    }

    #[test]
    fn range_to_rejects_an_aliased_stale_cursor_when_rescan_commits_inside_resolution() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let old_names = ["f1.txt", "f2.txt", "f3.txt"];
        let added = "newdir";
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/")
                .dir("/a")
                .file("/a/f1.txt", 1)
                .file("/a/f2.txt", 1)
                .file("/a/f3.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let vfs_for_hook = Arc::clone(&vfs);
        let mut ws = workspace_on_shared_vfs(vfs, "/a", "/", clock.clone());
        cursor_to_name(&mut ws, old_names[2]);
        let stale_cursor = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("cursor seeded");
        let post_rescan_order = [added, old_names[0], old_names[1], old_names[2]];
        let content = post_rescan_order
            .iter()
            .position(|name| *name == added)
            .expect("added directory is in expected fixture order") as u64;
        let target = ViewShape {
            has_parent: ws.active_tab().file().expect("file fixture").has_parent(),
        }
        .to_view(content);

        let fired = Arc::new(AtomicBool::new(false));
        let fired_in_hook = Arc::clone(&fired);
        crate::session::arm_view_resolve_interleave(move |session| {
            fired_in_hook.store(true, Ordering::SeqCst);
            vfs_for_hook
                .mkdir(&vp(&format!("/a/{added}")))
                .expect("mkdir");
            script.emit(quickthorn_vfs::WatchEvent {
                path: vp("/a"),
                kind: quickthorn_vfs::WatchEventKind::Rescan,
            });
            settle_then_advance_past_debounce(&clock);
            assert!(
                wait_for(|| session.enumeration_epoch() > 0, Duration::from_secs(30)),
                "rescan must commit before range context takes the table lock"
            );
            assert_eq!(
                session.entry(stale_cursor).map(|row| row.name),
                Some(old_names[1].to_owned()),
                "fixture must discriminate: the stale cursor id aliases a different post-rescan row"
            );
        });

        ws.select_range_to(target, false)
            .expect("range must resolve against committed rescan");

        assert!(fired.load(Ordering::SeqCst), "interleave hook never ran");
        assert_eq!(
            ws.chosen_paths()
                .expect("selection must be actionable in recorded epoch"),
            vec![vp(&format!("/a/{added}"))],
            "stale aliased cursor must not expand the target-only range"
        );
        assert_eq!(
            ws.cursor_path()
                .expect("cursor must be actionable in recorded epoch"),
            vp(&format!("/a/{added}"))
        );
    }

    #[test]
    fn toggle_with_no_cursor_is_a_no_op() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/aaa.txt", 1).build();
        let mut ws = workspace(vfs, "/a", "/a");

        ws.toggle_selection().expect("no-op must not error");

        assert!(selected_names(&ws).is_empty());
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            None
        );
    }

    // --- selection survives re-sort and filtering (Task 6.2) ----------
    //
    // These exercise the FULL stack (real `Tab`/`ListingSession`), not just
    // that nothing in this crate happens to touch `Tab::selection` on
    // sort/filter (true today, but that's `listing.rs`'s contract, not
    // this module's) — `selected_names` resolves every id through
    // `session.entry`, which the doc comment on that method says works for
    // a filtered-out id precisely because a filter narrows the VIEW, never
    // the table.

    #[test]
    fn selection_survives_a_resort_with_the_same_entries_remaining_selected() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 5)
            .file("/a/bbb.txt", 50)
            .file("/a/ccc.txt", 500)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        for name in ["aaa.txt", "ccc.txt"] {
            cursor_to_name(&mut ws, name);
            ws.toggle_selection().expect("select");
        }
        assert_eq!(
            selected_names(&ws),
            ["aaa.txt".to_owned(), "ccc.txt".to_owned()].into()
        );

        ws.apply_sort(
            quickthorn_api::SortKey::Size,
            Some(quickthorn_api::SortDirection::Desc),
        )
        .expect("resort");

        assert_eq!(
            selected_names(&ws),
            ["aaa.txt".to_owned(), "ccc.txt".to_owned()].into(),
            "the same two entries must remain selected after a re-sort"
        );
    }

    #[test]
    fn selection_survives_filtering_and_reappears_once_the_filter_clears() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/hide.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "hide.txt");
        ws.toggle_selection().expect("select hide.txt");
        assert_eq!(selected_names(&ws), ["hide.txt".to_owned()].into());

        ws.quick_filter("keep").expect("filter hides hide.txt");
        // Genuinely hidden from the active view right now...
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            1
        );
        // ...yet still in the selection set.
        assert_eq!(
            selected_names(&ws),
            ["hide.txt".to_owned()].into(),
            "a filtered-out selected entry must remain in the selection set"
        );

        ws.quick_filter("").expect("clear the filter");
        assert_eq!(
            selected_names(&ws),
            ["hide.txt".to_owned()].into(),
            "the entry reappears as selected once the filter clears"
        );
    }

    // --- pattern select/deselect/invert/select-all --------------------

    /// Fixture where table (insertion) order and VIEW order genuinely
    /// differ, and the filtered set is a strict subset — the group brief's
    /// explicit warning about non-discriminating fixtures (`FakeVfs::list`
    /// pre-sorts, so a same-order fixture would let a "scanned the whole
    /// table" bug hide behind coincidence).
    fn scoping_fixture() -> FakeVfs {
        FakeVfs::builder()
            .dir("/a")
            .file("/a/zzz.txt", 1) // view order via name-asc: keep1, keep2, other, zzz
            .file("/a/keep1.txt", 1)
            .file("/a/keep2.txt", 1)
            .file("/a/other.log", 1)
            .build()
    }

    #[test]
    fn select_by_pattern_selects_only_matching_entries_in_the_active_view() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        ws.quick_filter("keep").expect("quick filter");

        ws.select_by_pattern("*.txt").expect("select by pattern");

        assert_eq!(
            selected_names(&ws),
            ["keep1.txt".to_owned(), "keep2.txt".to_owned()].into()
        );
    }

    #[test]
    fn select_by_pattern_does_not_select_a_filtered_out_matching_entry() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        ws.quick_filter("keep1").expect("quick filter");

        // `*.txt` matches keep2.txt too, but the active filter hides it.
        ws.select_by_pattern("*.txt").expect("select by pattern");

        assert_eq!(selected_names(&ws), ["keep1.txt".to_owned()].into());
    }

    #[test]
    fn deselect_by_pattern_removes_only_matching_entries() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        ws.select_all().expect("select all");
        assert_eq!(selected_names(&ws).len(), 4);

        ws.deselect_by_pattern("*.txt")
            .expect("deselect by pattern");

        assert_eq!(selected_names(&ws), ["other.log".to_owned()].into());
    }

    #[test]
    fn invert_flips_the_active_view_and_leaves_a_hidden_selected_entry_alone() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        // Select a hidden entry before filtering, the way an id already in
        // the selection set from before a filter was applied would be.
        cursor_to_name(&mut ws, "other.log");
        ws.toggle_selection().expect("pre-select other.log");
        assert_eq!(selected_names(&ws), ["other.log".to_owned()].into());

        ws.quick_filter("keep")
            .expect("quick filter hides other.log");
        cursor_to_name(&mut ws, "keep1.txt");
        ws.toggle_selection().expect("select keep1.txt in the view");
        // cursor advanced onto keep2.txt; select it too.
        ws.toggle_selection().expect("select keep2.txt in the view");
        assert_eq!(
            selected_names(&ws),
            [
                "keep1.txt".to_owned(),
                "keep2.txt".to_owned(),
                "other.log".to_owned()
            ]
            .into()
        );

        ws.invert_selection().expect("invert");

        assert_eq!(
            selected_names(&ws),
            ["other.log".to_owned()].into(),
            "both visible entries flip off; the hidden pre-selected entry is untouched"
        );
    }

    #[test]
    fn select_all_covers_exactly_the_filtered_view() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        ws.quick_filter("keep").expect("quick filter");

        ws.select_all().expect("select all");

        assert_eq!(
            selected_names(&ws),
            ["keep1.txt".to_owned(), "keep2.txt".to_owned()].into()
        );
    }

    #[test]
    fn select_all_does_not_disturb_a_hidden_pre_existing_selection() {
        let mut ws = workspace(scoping_fixture(), "/a", "/a");
        cursor_to_name(&mut ws, "other.log");
        ws.toggle_selection().expect("pre-select other.log");

        ws.quick_filter("keep")
            .expect("quick filter hides other.log");
        ws.select_all().expect("select all");

        assert_eq!(
            selected_names(&ws),
            [
                "keep1.txt".to_owned(),
                "keep2.txt".to_owned(),
                "other.log".to_owned()
            ]
            .into(),
            "select-all is additive: the hidden pre-existing selection survives"
        );
    }

    // --- select.toggle_size (Space) ------------------------------------

    #[test]
    fn toggle_size_on_a_file_toggles_only_and_starts_no_computation() {
        let vfs = FakeVfs::builder().dir("/a").file("/a/f.txt", 5).build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "f.txt");
        let tab_id = ws.column(PaneSide::Left).active().id();

        ws.toggle_selection_and_size().expect("toggle must succeed");

        assert_eq!(selected_names(&ws), ["f.txt".to_owned()].into());
        // `toggle_selection_and_size` returns BEFORE spawning any thread or
        // registering a `SizeJobHandle` when the cursor entry is a file —
        // checked directly rather than by racing a timing window against
        // events, which (now that a completed job reports through the SAME
        // `Listing` event ordinary enumeration/navigation also produces —
        // see `WorkspaceEvent`'s doc comment) no longer gives "no size
        // computation started" a signal distinct from expected setup noise.
        assert!(
            !ws.size_jobs.contains_key(&tab_id),
            "no size computation should start for a file toggle"
        );
    }

    /// A `VfsProvider` wrapping a real [`FakeVfs`] whose `list()` call for
    /// one specific path blocks on a channel until the test releases it —
    /// the same technique `session.rs`'s own tests use (`GatedProvider`) to
    /// hold a background worker paused mid-I/O so the test can drive the
    /// rest of the scenario deterministically instead of racing a
    /// background thread that, against a synchronous `FakeVfs`, would
    /// otherwise finish before the test's next line ever runs.
    struct GatedAt {
        inner: FakeVfs,
        gate_path: VPath,
        gate_rx: Mutex<Option<Receiver<()>>>,
    }

    impl VfsProvider for GatedAt {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                metadata_no_follow: false,
                read_bounded_no_follow: false,
                ..self.inner.capabilities()
            }
        }

        fn list(&self, path: &VPath, opts: ListOptions) -> quickthorn_vfs::Result<ListingStream> {
            if path == &self.gate_path {
                if let Some(rx) = self
                    .gate_rx
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    let _ = rx.recv(); // blocks until the test releases the gate
                }
            }
            self.inner.list(path, opts)
        }

        fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::Metadata> {
            self.inner.metadata(path)
        }

        fn watch(&self, path: &VPath) -> quickthorn_vfs::Result<WatchStream> {
            self.inner.watch(path)
        }
    }

    fn gated_workspace(
        left: &str,
        right: &str,
        gate_path: &str,
        vfs: FakeVfs,
    ) -> (Workspace, Sender<()>) {
        let (gate_tx, gate_rx) = mpsc::channel();
        let provider = GatedAt {
            inner: vfs,
            gate_path: vp(gate_path),
            gate_rx: Mutex::new(Some(gate_rx)),
        };
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(provider));
        let ws = Workspace::new(table, vp(left), vp(right)).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        (ws, gate_tx)
    }

    /// Poll (bounded) for a tagged `Listing` event matching `expected` whose
    /// `generation` is STRICTLY GREATER than `after` — not merely the first
    /// matching event, since setup/enumeration noise for the same tab can
    /// already be queued ahead of the one the size update actually caused.
    ///
    /// Built on `events::test_support::poll_for_tagged_event` — a bounded
    /// RETRY poll (many short ticks across `within`), not a single
    /// unretried `recv_timeout` — see that function's doc comment for why
    /// the difference matters (`AGENTS.md`; this exact single-attempt shape
    /// measured out at roughly 1 run in 3 under a heavily parallel combined
    /// `cargo test -p quickthorn-api -p quickthorn-core -p quickthorn-cli` elsewhere in this
    /// crate before it was generalized into a shared helper).
    fn wait_for_listing_event(
        events: &crate::workspace::EventSubscription,
        expected: (PaneSide, TabId),
        after: u64,
        within: Duration,
    ) -> Option<ListingUpdated> {
        let matches = |tagged: &TaggedEvent| match tagged {
            TaggedEvent::Listing {
                side,
                tab,
                event: WorkspaceEvent::Listing(update),
            } => (*side, *tab) == expected && update.generation > after,
            TaggedEvent::Job { .. }
            | TaggedEvent::LocationsChanged { .. }
            | TaggedEvent::ConnectionAttemptsChanged { .. }
            | TaggedEvent::RecoveryChanged { .. }
            | TaggedEvent::DiffChanged { .. }
            | TaggedEvent::SyncChanged { .. }
            | TaggedEvent::ProjectPlacesChanged { .. }
            | TaggedEvent::CmdlineRunUpdated { .. }
            | TaggedEvent::GitMarkersChanged { .. }
            | TaggedEvent::EnrichmentChanged { .. }
            | TaggedEvent::SpaceUsageChanged { .. }
            | TaggedEvent::EditSessionsChanged { .. }
            | TaggedEvent::FileColorsChanged { .. }
            | TaggedEvent::FolderTreeChanged { .. }
            | TaggedEvent::TrashUpdated { .. }
            | TaggedEvent::FindUpdated { .. } => false,
        };
        match poll_for_tagged_event(events, within, POLL_TICK, matches)? {
            TaggedEvent::Listing {
                event: WorkspaceEvent::Listing(update),
                ..
            } => Some(update),
            TaggedEvent::Job { .. }
            | TaggedEvent::LocationsChanged { .. }
            | TaggedEvent::ConnectionAttemptsChanged { .. }
            | TaggedEvent::RecoveryChanged { .. }
            | TaggedEvent::DiffChanged { .. }
            | TaggedEvent::SyncChanged { .. }
            | TaggedEvent::ProjectPlacesChanged { .. }
            | TaggedEvent::CmdlineRunUpdated { .. }
            | TaggedEvent::GitMarkersChanged { .. }
            | TaggedEvent::EnrichmentChanged { .. }
            | TaggedEvent::SpaceUsageChanged { .. }
            | TaggedEvent::EditSessionsChanged { .. }
            | TaggedEvent::FileColorsChanged { .. }
            | TaggedEvent::FolderTreeChanged { .. }
            | TaggedEvent::TrashUpdated { .. }
            | TaggedEvent::FindUpdated { .. } => None,
        }
    }

    /// A completed `select.toggle_size` job must leave its result somewhere
    /// a query-only consumer (one that dispatches `Command::Execute` over
    /// the wire and never touches the event stream at all) can still find
    /// it — the group-7 follow-up this test exists for: `Command::Execute`
    /// makes `select.toggle_size` dispatchable from the wire, so its result
    /// landing ONLY in an event would be an invocable command with an
    /// unobservable result.
    #[test]
    fn toggle_size_on_a_directory_lands_the_computed_size_in_queryable_state() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .file("/a/big/y.txt", 4)
            .build();
        let (mut ws, gate_tx) = gated_workspace("/a", "/a", "/a/big", vfs);
        cursor_to_name(&mut ws, "big");
        let big_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("cursor set on big");
        let tab_id = ws.column(PaneSide::Left).active().id();

        // Dispatch returns here, BEFORE the gate is ever released — the
        // background thread is still blocked inside `provider.list("/a/big")`
        // at this point, so reaching this line at all is the proof that
        // the command did not wait on the walk.
        ws.toggle_selection_and_size()
            .expect("dispatch must return without waiting on the walk");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .entry(big_id)
                .map(|r| (r.size, r.dir_size_computed, r.dir_size_pending)),
            Some((0, false, true)),
            "the size must not be applied before the walk completes, \
             and the row must say that it is being computed"
        );
        // Read after dispatch: marking the row as pending moved it already.
        let generation_before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .generation();

        // Subscribed before the gate is released: a fan-out has no backlog,
        // so a subscription only receives what arrives after it exists.
        let events = ws.subscribe();
        gate_tx.send(()).expect("release the gate");

        // The invalidation: an ORDINARY tagged `Listing` event, correctly
        // pane/tab-tagged and with a bumped generation — no new event
        // variant (see `WorkspaceEvent`'s doc comment).
        wait_for_listing_event(
            &events,
            (PaneSide::Left, tab_id),
            generation_before,
            Duration::from_secs(5),
        )
        .expect("a tagged Listing event with a bumped generation must arrive");

        // Recoverability (Task 7.8's discipline, applied here too): the
        // size is queryable through the tab's ordinary window/`entry`
        // lookup — nothing about it is reachable only through the event
        // that was just consumed above.
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .entry(big_id)
                .map(|r| r.size),
            Some(7),
            "the computed recursive size (3 + 4) must be queryable"
        );
        let window = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .query_window(0, 10);
        let big_row = window
            .rows
            .iter()
            .find(|r| r.name == "big")
            .expect("big must still be in the window");
        assert_eq!(big_row.size, 7);
        assert!(
            big_row.dir_size_computed,
            "UX-04: the wire row must mark the total as computed"
        );
        assert!(!big_row.dir_size_pending, "a landed total ends the wait");
    }

    /// A job cancelled while its listing stays open must not leave the folder
    /// marked as being sized forever.
    #[test]
    fn a_cancelled_toggle_size_stops_marking_the_folder_as_pending() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .build();
        let (mut ws, gate_tx) = gated_workspace("/a", "/a", "/a/big", vfs);
        cursor_to_name(&mut ws, "big");
        let tab_id = ws.column(PaneSide::Left).active().id();
        let big = |ws: &Workspace| {
            let file = ws.column(PaneSide::Left).active().file();
            let window = file.expect("file fixture").query_window(0, 10);
            let row = window.rows.into_iter().find(|row| row.name == "big");
            row.expect("big must be listed")
        };
        ws.toggle_selection_and_size().expect("size big");
        assert!(big(&ws).dir_size_pending);

        ws.size_jobs.remove(&tab_id);
        gate_tx.send(()).expect("release the gate");

        assert!(
            wait_for(|| !big(&ws).dir_size_pending, Duration::from_secs(5)),
            "the cancelled job must clear the mark"
        );
        assert!(!big(&ws).dir_size_computed);
    }

    /// The SAME recoverability guarantee, proved the way Task 7.8's
    /// dispatch-level test proves it: DROP the completion event entirely
    /// (never call `ws.events().recv()` for it) and confirm the size is
    /// still there on a fresh query — missing the event must cost nothing,
    /// because the size was never reachable only through it.
    #[test]
    fn toggle_size_result_survives_a_requery_after_its_event_is_dropped() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .file("/a/big/y.txt", 4)
            .build();
        let (mut ws, gate_tx) = gated_workspace("/a", "/a", "/a/big", vfs);
        cursor_to_name(&mut ws, "big");
        let big_id = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("cursor set on big");

        ws.toggle_selection_and_size()
            .expect("dispatch must return without waiting on the walk");
        gate_tx.send(()).expect("release the gate");

        // Deliberately never drain `ws.events()` — the completion event is
        // dropped, simulating a consumer that missed it entirely.
        assert!(
            wait_for(
                || ws
                    .column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(big_id)
                    .map(|r| r.size)
                    == Some(7),
                Duration::from_secs(5),
            ),
            "the computed size must become queryable even though its event was never consumed"
        );
    }

    /// UX-04 follow-up: `Space` on a second folder while the first folder's
    /// walk is still running must not cancel the first one. The first walk
    /// is held on the gate while the second job starts, then released; both
    /// totals must land. Before the fix the second job's handle replaced the
    /// first in `size_jobs`, which dropped (and so cancelled) it — the first
    /// folder stayed "unknown size" forever.
    #[test]
    fn a_second_toggle_size_in_the_same_tab_keeps_the_first_job_running() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .file("/a/big/y.txt", 4)
            .dir("/a/small")
            .file("/a/small/z.txt", 5)
            .build();
        let (mut ws, gate_tx) = gated_workspace("/a", "/a", "/a/big", vfs);
        let id_of = |ws: &Workspace| {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor()
                .expect("cursor set")
        };
        cursor_to_name(&mut ws, "big");
        let big_id = id_of(&ws);
        ws.toggle_selection_and_size().expect("size big");
        cursor_to_name(&mut ws, "small");
        let small_id = id_of(&ws);
        ws.toggle_selection_and_size().expect("size small");
        gate_tx.send(()).expect("release the gate");

        let sized = |ws: &Workspace, id| {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .entry(id)
                .filter(|row| row.dir_size_computed)
                .map(|row| row.size)
        };
        assert!(
            wait_for(
                || sized(&ws, big_id) == Some(7) && sized(&ws, small_id) == Some(5),
                Duration::from_secs(5),
            ),
            "both folders must get their computed size (big = {:?}, small = {:?})",
            sized(&ws, big_id),
            sized(&ws, small_id),
        );
        assert_eq!(selected_names(&ws).len(), 2, "both folders stay marked");
    }

    /// The mutation-testing guard the group brief calls out by name: a
    /// size computation in progress when its tab navigates away must be
    /// cancelled — split into two DETERMINISTIC halves rather than one
    /// sleep-based end-to-end test (fix-round finding: `AGENTS.md` requires
    /// guards to assert work, not wall-clock; a fixed `sleep` proving a
    /// negative is exactly the flake risk that rule exists to rule out).
    ///
    /// This half is synchronous and needs no gate, no background thread,
    /// and no sleep at all: [`Workspace::navigate`] (via `navigate_tab`)
    /// drops the tab's [`SizeJobHandle`] as part of the SAME call that
    /// replaces its session — by the time `navigate` returns, the flag is
    /// already flipped, checked here directly via `ws.size_jobs` (visible
    /// from this module tree). The OTHER half — that a background job
    /// which OBSERVES a flipped cancel flag actually stops and returns
    /// `None` rather than completing its walk — is
    /// `crate::selection::tests::compute_dir_size_cancelled_mid_walk_aborts_the_whole_total`,
    /// which calls `compute_dir_size` directly (no thread, no timing) and
    /// asserts its return value. Together the two cover exactly what the
    /// old single sleep-based test did, with neither half timing-dependent.
    #[test]
    fn navigating_away_drops_the_tabs_size_job_handle_synchronously() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .dir("/a/other")
            .build();
        let (mut ws, gate_tx) = gated_workspace("/a", "/a", "/a/big", vfs);
        cursor_to_name(&mut ws, "big");
        let tab_id = ws.column(PaneSide::Left).active().id();

        ws.toggle_selection_and_size()
            .expect("dispatch must return without waiting on the walk");
        assert!(
            ws.size_jobs.contains_key(&tab_id),
            "test fixture assumption: toggling a directory registers a size job"
        );

        // Navigate the tab away WHILE the background thread is still
        // blocked on the gate — no sleep needed, since this assertion is
        // about `navigate`'s own synchronous side effect, not about
        // anything the background thread does.
        ws.navigate(PaneSide::Left, vp("/a/other"))
            .expect("navigate away");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a/other")
        );
        assert!(
            !ws.size_jobs.contains_key(&tab_id),
            "navigating away must drop (and so cancel) the tab's outstanding size job"
        );

        // Release the gate purely so the now-cancelled background thread
        // can wind down cleanly instead of leaking a blocked thread for
        // the rest of the test process — its result is asserted by the
        // low-level `compute_dir_size` test referenced above, not here.
        gate_tx.send(()).expect("release the gate");
    }

    // --- watch follow-up: Rescan reaches a live Workspace tab -----------

    use crate::clock::test_support::LocalTestClock;

    fn workspace_with_clock(
        vfs: FakeVfs,
        left: &str,
        right: &str,
        clock: LocalTestClock,
    ) -> Workspace {
        let ws = Workspace::new_with_clock(mounts(vfs), vp(left), vp(right), Arc::new(clock))
            .expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws
    }

    /// Like [`workspace_with_clock`], but keeps the caller's `Arc<FakeVfs>`
    /// alive and usable — a test that mutates the fixture mid-command (F65's
    /// interleave tests) needs a handle to the very provider the workspace is
    /// mounted on, not a moved-in copy.
    fn workspace_on_shared_vfs(
        vfs: Arc<FakeVfs>,
        left: &str,
        right: &str,
        clock: LocalTestClock,
    ) -> Workspace {
        let mut table = MountTable::new();
        table.mount(
            VPath::from_segments(Vec::new()),
            vfs as Arc<dyn VfsProvider + Send + Sync>,
        );
        let ws = Workspace::new_with_clock(table, vp(left), vp(right), Arc::new(clock))
            .expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws
    }

    fn wait_for(mut predicate: impl FnMut() -> bool, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if predicate() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::yield_now();
        }
    }

    /// Give the watch worker a real-time head start to drain a just-emitted
    /// scripted event under the CURRENT (not-yet-advanced) clock value, then
    /// move simulated time comfortably past the (session-private) 50ms
    /// debounce window. Mirrors `session.rs`'s own
    /// `settle_then_advance_past_debounce`.
    fn settle_then_advance_past_debounce(clock: &LocalTestClock) {
        std::thread::sleep(Duration::from_millis(100));
        clock.advance(Duration::from_millis(100));
    }

    /// UX audit 2026-11-17 (T1/T2), through a REAL `Workspace` whose tab is
    /// watched: a `Rescan` keeps the tab's marks and cursor on the entries
    /// that still exist, keeps their ids, starts no new enumeration epoch,
    /// and a relative move afterwards starts from the cursor, not from the
    /// first row. Before, the rescan cleared every mark and a `cursor.down`
    /// read before reconciliation landed on the first row.
    ///
    /// Also confirms the bus tags the watch-driven update with this tab, as
    /// it tags an enumeration batch.
    #[test]
    fn rescan_against_a_live_workspace_tab_keeps_selection_and_cursor() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/f.txt", 1)
            .file("/a/g.txt", 1)
            .file("/a/h.txt", 1)
            .build();
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let mut ws = workspace_with_clock(vfs, "/a", "/a", clock.clone());
        let left_tab_id = ws.column(PaneSide::Left).active().id();
        cursor_to_name(&mut ws, "f.txt");
        ws.toggle_selection()
            .expect("select f.txt, cursor moves to g.txt");
        ws.toggle_selection()
            .expect("select g.txt, cursor moves to h.txt");
        ws.cursor_up().expect("cursor back on g.txt");
        let cursor_before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor();
        let selected_before = selected_names(&ws);
        assert_eq!(selected_before.len(), 2);
        let bus = ws.subscribe();

        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        settle_then_advance_past_debounce(&clock);
        poll_for_tagged_event(&bus, Duration::from_secs(5), POLL_TICK, |tagged| {
            matches!(
                tagged,
                TaggedEvent::Listing { side, tab, .. }
                    if *side == PaneSide::Left && *tab == left_tab_id
            )
        })
        .unwrap_or_else(|| {
            panic!("the rescan's update must arrive on the bus tagged with the left tab")
        });

        // A pattern that matches nothing is a neutral command: it runs the
        // tab's reconciliation without moving the cursor or adding marks.
        ws.select_by_pattern("no-such-pattern-zzz")
            .expect("neutral trigger");
        let tab = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture");
        assert_eq!(
            tab.session().enumeration_epoch(),
            0,
            "a rescan starts no new epoch"
        );
        assert_eq!(
            tab.cursor(),
            cursor_before,
            "the cursor keeps its entry and id"
        );
        assert_eq!(
            selected_names(&ws),
            selected_before,
            "marks survive the rescan"
        );

        ws.cursor_down().expect("cursor.down after the rescan");
        let landed = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture");
        assert_eq!(
            landed
                .cursor()
                .and_then(|id| landed.session().entry(id))
                .map(|row| row.name),
            Some("h.txt".to_owned()),
            "a relative move after a rescan starts from the cursor"
        );
    }

    /// F65 / ADR-0011, write side: `select.all` resolves the active view's
    /// ids, but used to read the tab's cached enumeration epoch
    /// (`active_tab_mut`, an unlocked atomic load) and take the table lock
    /// SEPARATELY to get those ids. A `Rescan` committing between the two
    /// files CURRENT ids under a STALE epoch, and every epoch-checked reader
    /// then refuses them — "nothing chosen" for a selection the user can see.
    ///
    /// The window is opened deterministically by
    /// `session::arm_view_resolve_interleave`, which runs its closure on this
    /// thread immediately before the resolver takes the table lock. The
    /// `Rescan` itself is real — emitted through the fixture's watch script and
    /// applied by the session's own watch worker — and the closure does not
    /// return until the session's epoch has actually moved, so the commit is
    /// provably inside the window rather than argued to be.
    ///
    /// The discriminating assertion is `chosen_paths`, not `selected_names`:
    /// the selection *displays* correctly either way (`selected_names`
    /// resolves against the live table, which is why the bug is maddening
    /// rather than visible), so only asking a file command to act on it tells
    /// the two states apart. `newdir` in the expected list is the second half
    /// of the proof: it exists only in the post-rescan enumeration, so its
    /// presence shows the ids really were resolved after the commit — the
    /// window was exercised, not skipped.
    #[test]
    fn select_all_survives_a_rescan_committing_inside_its_resolution() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/")
                .dir("/a")
                .file("/a/f1.txt", 1)
                .file("/a/f2.txt", 1)
                .file("/a/f3.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let vfs_for_hook = Arc::clone(&vfs);
        let mut ws = workspace_on_shared_vfs(vfs, "/a", "/", clock.clone());

        let fired = Arc::new(AtomicBool::new(false));
        let fired_in_hook = Arc::clone(&fired);
        crate::session::arm_view_resolve_interleave(move |session| {
            fired_in_hook.store(true, Ordering::SeqCst);
            // A directory sorts ahead of every file, so the post-rescan view
            // both differs in content and reassigns every id.
            vfs_for_hook.mkdir(&vp("/a/newdir")).expect("mkdir");
            script.emit(quickthorn_vfs::WatchEvent {
                path: vp("/a"),
                kind: quickthorn_vfs::WatchEventKind::Rescan,
            });
            settle_then_advance_past_debounce(&clock);
            assert!(
                wait_for(|| session.enumeration_epoch() > 0, Duration::from_secs(30)),
                "the rescan must commit before the resolution takes the table lock \
                 — without that this test proves nothing about the window"
            );
        });

        ws.select_all().expect("select all");

        assert!(
            fired.load(Ordering::SeqCst),
            "the interleave hook never ran"
        );
        assert!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0,
            "the rescan never landed"
        );
        assert_eq!(
            ws.chosen_paths()
                .expect("a selection the user can see must be actionable"),
            vec![
                vp("/a/f1.txt"),
                vp("/a/f2.txt"),
                vp("/a/f3.txt"),
                vp("/a/newdir"),
            ],
            "select.all must record its ids against the enumeration it resolved \
             them from — and that enumeration is the post-rescan one, which is \
             what `newdir` proves"
        );
    }

    /// F65 asked whether `select.toggle` is one of the sites that files a
    /// resolved id, and it is not — checked here mechanically rather than
    /// asserted from reading the body.
    ///
    /// The command stores the id the tab ALREADY holds as its cursor
    /// (`Tab::cursor`, filed under the tab's own epoch by whichever
    /// `land_cursor_at` put it there) and hands it to a pure `HashSet`
    /// operation. It touches `ListingSession` nowhere, so there is no second
    /// lock acquisition to make atomic and nothing for `adopt_epoch_of` to
    /// record; converting it would add an epoch adoption on a path that never
    /// consulted the table.
    ///
    /// Isolating the toggle from the advance it is defined to include is what
    /// the empty view buys: a filter that matches nothing leaves the cursor set
    /// (a filtered-out id is a legal "reported absent" cursor) while making
    /// `cursor_down` a no-op before it reaches `land_cursor_at`. Arming the
    /// interleave hook — which fires from every view-id resolver — and finding
    /// it unfired is therefore proof that the toggle path resolves nothing,
    /// and the guard is shown to work by the three tests above, where the same
    /// hook does fire.
    #[test]
    fn toggle_selection_resolves_nothing_from_the_view() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/f1.txt", 1)
            .file("/a/f2.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        cursor_to_name(&mut ws, "f1.txt");
        ws.quick_filter("no-such-entry-zzz")
            .expect("filter to an empty view");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            0,
            "fixture assumption: the advance must have no row to move to"
        );
        let cursor = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("a filtered-out cursor stays set");

        let fired = Arc::new(AtomicBool::new(false));
        let fired_in_hook = Arc::clone(&fired);
        crate::session::arm_view_resolve_interleave(move |_| {
            fired_in_hook.store(true, Ordering::SeqCst);
        });

        ws.toggle_selection().expect("toggle must succeed");

        assert!(
            !fired.load(Ordering::SeqCst),
            "select.toggle must resolve no id from the listing — it stores one \
             the tab already holds"
        );
        assert!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .selection()
                .contains(&cursor),
            "the cursor entry must still have been toggled into the selection"
        );
    }

    /// The pattern shape of the same F65 defect — `select.pattern` resolves
    /// through a different session method than `select.all`, so it gets its own
    /// exercise of the window rather than riding on the one above.
    ///
    /// It also covers the selection-model spec's "drop rather than merge"
    /// clause, the way `find.rs`'s `feed_to_listbox_after_a_rescan_…` does: a
    /// selection seeded BEFORE the rescan belongs to the superseded
    /// enumeration, and merging it would file two id spaces under one current
    /// epoch — an alias no reader could refuse. The fixture is discriminating
    /// because the added directory shifts every later slot down one, so the
    /// seeded id comes back naming a file the pattern does NOT match; a merge
    /// is therefore visible in `chosen_paths` instead of hidden by an overlap.
    #[test]
    fn select_by_pattern_survives_a_rescan_committing_inside_its_resolution() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/")
                .dir("/a")
                .file("/a/f1.txt", 1)
                .file("/a/f2.txt", 1)
                .file("/a/f3.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let vfs_for_hook = Arc::clone(&vfs);
        let mut ws = workspace_on_shared_vfs(vfs, "/a", "/", clock.clone());

        // A selection made BEFORE the rescan — the state the "drop rather than
        // merge" clause exists for.
        let seeded = {
            let tab = ws.column(PaneSide::Left).active();
            let total = tab
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, u32::MAX)
                .total;
            let id = (0..total)
                .filter_map(|i| tab.file().expect("file fixture").session().id_at(i))
                .find(|id| {
                    tab.file()
                        .expect("file fixture")
                        .session()
                        .entry(*id)
                        .map(|row| row.name)
                        .as_deref()
                        == Some("f3.txt")
                })
                .expect("f3.txt must be listed");
            ws.column_mut(PaneSide::Left)
                .active_mut()
                .file_mut()
                .expect("file fixture")
                .selection_mut()
                .insert(id);
            id
        };

        let fired = Arc::new(AtomicBool::new(false));
        let fired_in_hook = Arc::clone(&fired);
        crate::session::arm_view_resolve_interleave(move |session| {
            fired_in_hook.store(true, Ordering::SeqCst);
            vfs_for_hook.mkdir(&vp("/a/newdir")).expect("mkdir");
            script.emit(quickthorn_vfs::WatchEvent {
                path: vp("/a"),
                kind: quickthorn_vfs::WatchEventKind::Rescan,
            });
            settle_then_advance_past_debounce(&clock);
            assert!(
                wait_for(|| session.enumeration_epoch() > 0, Duration::from_secs(30)),
                "the rescan must commit before the resolution takes the table lock \
                 — without that this test proves nothing about the window"
            );
        });

        ws.select_by_pattern("f1*").expect("select by pattern");

        assert!(
            fired.load(Ordering::SeqCst),
            "the interleave hook never ran"
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .entry(seeded)
                .map(|row| row.name)
                .as_deref(),
            Some("f2.txt"),
            "fixture must discriminate: the pre-rescan selection's id must now \
             name a file the pattern does not match"
        );
        assert_eq!(
            ws.chosen_paths()
                .expect("a selection the user can see must be actionable"),
            vec![vp("/a/f1.txt")],
            "the pattern selection must be actionable, and the pre-rescan \
             selection must be dropped rather than merged"
        );
    }

    /// The size-job half of the same follow-up: once a `Rescan` is
    /// reconciled, an outstanding `select.toggle_size` job for that tab must
    /// be gone too — its captured `EntryId` belongs to the superseded
    /// enumeration. Checked directly against `Workspace::size_jobs` (this
    /// test lives in a descendant of the `workspace` module, so the private
    /// field is visible) rather than by racing the background thread's
    /// completion, which is the deterministic half of the story; the module
    /// docs are explicit that a job which finishes and sends BETWEEN the
    /// rescan landing and the next reconciling command is not caught by
    /// this — this test proves the bookkeeping, not that gap's absence.
    #[test]
    fn rescan_reconciliation_cancels_an_outstanding_size_job() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = FakeVfs::builder()
            .dir("/a")
            .dir("/a/big")
            .file("/a/big/x.txt", 3)
            .build();
        let script = vfs.watch_script(&vp("/a"));
        let clock = LocalTestClock::new();
        let mut ws = workspace_with_clock(vfs, "/a", "/a", clock.clone());

        let left_tab_id = ws.column(PaneSide::Left).active().id();
        cursor_to_name(&mut ws, "big");
        ws.toggle_selection_and_size().expect("start the size job");
        assert!(
            ws.size_jobs.contains_key(&left_tab_id),
            "the job must be tracked immediately after starting"
        );

        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        settle_then_advance_past_debounce(&clock);
        assert!(
            wait_for(
                || ws
                    .column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session()
                    .enumeration_epoch()
                    > 0,
                Duration::from_secs(5)
            ),
            "the rescan never landed"
        );

        ws.select_by_pattern("no-such-pattern-zzz")
            .expect("neutral trigger reconciles the tab");

        assert!(
            !ws.size_jobs.contains_key(&left_tab_id),
            "a reconciled rescan must cancel (drop) the tab's outstanding size job"
        );
    }

    #[test]
    fn same_extension_select_and_deselect_match_ext_column_and_exclude_dirs() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/a.rs", 10)
            .file("/a/b.rs", 20)
            .dir("/a/dir.rs")
            .file("/a/notes.md", 5)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.select_by_pattern("notes.md")
            .expect("pre-select notes.md");

        cursor_to_name(&mut ws, "a.rs");
        ws.select_same_extension().expect("select same extension");
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec!["a.rs", "b.rs", "notes.md"]);

        ws.deselect_same_extension()
            .expect("deselect same extension");
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec!["notes.md"]);
    }

    #[test]
    fn same_extension_handles_dotfiles_and_extensionless_files() {
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/.gitignore", 1)
            .file("/a/Makefile", 2)
            .file("/a/.config.toml", 3)
            .file("/a/Cargo.toml", 4)
            .dir("/a/plain_dir")
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.toggle_hidden().expect("show dotfiles");

        // Dotfile with no second dot has empty extension -> matches Makefile, not .config.toml or dir.
        cursor_to_name(&mut ws, ".gitignore");
        ws.select_same_extension().expect("select extensionless");
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec![".gitignore", "Makefile"]);

        // Dotfile with second dot has extension "toml" -> matches Cargo.toml.
        ws.clear_selection().expect("clear");
        cursor_to_name(&mut ws, ".config.toml");
        ws.select_same_extension().expect("select toml");
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec![".config.toml", "Cargo.toml"]);
    }

    #[test]
    fn same_extension_respects_provider_case_sensitivity() {
        struct CaseInsensitiveWrapper(FakeVfs);
        impl VfsProvider for CaseInsensitiveWrapper {
            fn kind(&self) -> quickthorn_vfs::ProviderKind {
                self.0.kind()
            }
            fn capabilities(&self) -> Capabilities {
                self.0.capabilities()
            }
            fn case_insensitive_names(&self, _path: &VPath) -> bool {
                true
            }
            fn list(
                &self,
                path: &VPath,
                options: ListOptions,
            ) -> quickthorn_vfs::Result<ListingStream> {
                self.0.list(path, options)
            }
            fn metadata(&self, path: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::Metadata> {
                self.0.metadata(path)
            }
            fn watch(&self, path: &VPath) -> quickthorn_vfs::Result<WatchStream> {
                self.0.watch(path)
            }
        }

        // Case-sensitive FakeVfs: .rs matches only .rs, not .RS.
        let cs_vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/lower.rs", 1)
            .file("/a/upper.RS", 2)
            .build();
        let mut cs_ws = workspace(cs_vfs, "/a", "/a");
        cursor_to_name(&mut cs_ws, "lower.rs");
        cs_ws.select_same_extension().expect("cs select");
        let selected: Vec<String> = selected_names(&cs_ws).into_iter().collect();
        assert_eq!(selected, vec!["lower.rs"]);

        // Case-insensitive provider: .rs matches both .rs and .RS.
        let ci_vfs = CaseInsensitiveWrapper(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/lower.rs", 1)
                .file("/a/upper.RS", 2)
                .build(),
        );
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(ci_vfs));
        let mut ci_ws = Workspace::new(table, vp("/a"), vp("/a")).expect("ci ws");
        wait_complete(
            ci_ws
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("f")
                .session(),
        );
        cursor_to_name(&mut ci_ws, "lower.rs");
        ci_ws.select_same_extension().expect("ci select");
        let selected: Vec<String> = selected_names(&ci_ws).into_iter().collect();
        assert_eq!(selected, vec!["lower.rs", "upper.RS"]);
    }

    #[test]
    fn same_extension_refuses_directory_and_parent_row_without_mutating_selection() {
        let vfs = FakeVfs::builder()
            .dir("/work")
            .dir("/work/sub")
            .dir("/work/sub/dir.rs")
            .file("/work/sub/keep.md", 1)
            .file("/work/sub/a.rs", 2)
            .build();
        let mut ws = workspace(vfs, "/work/sub", "/work");
        ws.select_by_pattern("keep.md").expect("pre-select keep.md");

        // Cursor on directory -> refused, marks untouched.
        cursor_to_name(&mut ws, "dir.rs");
        assert!(ws.select_same_extension().is_err());
        assert!(ws.deselect_same_extension().is_err());
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec!["keep.md"]);

        // Cursor on `..` -> refused, marks untouched.
        ws.column_mut(PaneSide::Left)
            .active_mut()
            .file_mut()
            .expect("file")
            .set_parent_cursor();
        assert!(ws.select_same_extension().is_err());
        assert!(ws.deselect_same_extension().is_err());
        let selected: Vec<String> = selected_names(&ws).into_iter().collect();
        assert_eq!(selected, vec!["keep.md"]);
    }
}
