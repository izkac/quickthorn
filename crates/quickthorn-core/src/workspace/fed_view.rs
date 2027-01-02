//! Fed find results as a working file list (UX-10).
//!
//! `find.feed_to_listbox` puts a tab into find-results mode (see
//! [`super::find`]). This module is what makes that view actionable rather
//! than read-only: the tab keeps its OWN row order over the session's hits
//! (`view.sort`), its own marks (`select.*`), and a cursor — all in
//! [`FindViewState`]. File operations then take the marked hits (or the hit
//! under the cursor) as full paths from many folders, which the copy, move,
//! delete and pack engines already accept (see `Workspace::chosen_paths`).
//!
//! Marks are hit ids — a hit's discovery number in the session's
//! append-only hit list — so no re-sort can move a mark onto another hit.
//! The directory listing under the overlay, and its own marks, are never
//! touched: Close results returns to them exactly as they were.
//!
//! A sort orders the hits collected so far. Hits a still-running search
//! finds afterwards are appended after them in discovery order until the
//! next sort — re-sorting on every landed batch would move rows under the
//! user's cursor while they work.

use std::collections::BTreeSet;

use quickthorn_api::WindowResult;

use crate::find::{FindHit, FindSession};
use crate::listing::{natural_cmp, SortDirection, SortKey};
use crate::name_filter::NameMatcher;

use super::tab::FindViewState;
use super::{TabId, Workspace};

/// A fed tab's view state paired with the live find session it shows.
pub(super) struct FedView<'a> {
    pub(super) state: &'a FindViewState,
    pub(super) session: &'a FindSession,
}

impl FedView<'_> {
    /// The cursor's view row.
    pub(super) fn cursor(&self) -> usize {
        self.state.cursor
    }

    /// Rows in the view (every collected hit).
    pub(super) fn total(&self) -> u64 {
        self.session.hit_count()
    }

    /// The hit id shown at view row `row`.
    pub(super) fn hit_id(&self, row: usize) -> usize {
        self.state.hit_id(row)
    }

    /// The hit shown at view row `row`.
    pub(super) fn hit_at_row(&self, row: usize) -> Option<FindHit> {
        self.session.hit_at(self.hit_id(row))
    }

    /// The hit id under the cursor.
    pub(super) fn cursor_hit_id(&self) -> usize {
        self.hit_id(self.state.cursor)
    }

    /// The hit under the cursor (`None` on an empty view).
    pub(super) fn cursor_hit(&self) -> Option<FindHit> {
        self.hit_at_row(self.state.cursor)
    }

    /// The fed window's generation: the session's (new hits) plus this
    /// tab's re-sorts. Both only grow, so the sum moves on whenever either
    /// does, and a rendered row index pinned to it names one hit.
    pub(super) fn generation(&self) -> u64 {
        self.session
            .generation()
            .wrapping_add(self.state.order_generation)
    }

    /// One window of the view: rows in this tab's order, marks decorated,
    /// the cursor clamped to the last row (`None` with no hits).
    pub(super) fn window(
        &self,
        offset: u64,
        len: u32,
        colors: Option<crate::file_colors::FileColorEvaluator<'_>>,
    ) -> WindowResult {
        let mut window =
            self.session
                .query_window_by(offset, len, |row| self.state.hit_id(row), colors);
        let start = offset.min(window.total) as usize;
        for (index, row) in window.rows.iter_mut().enumerate() {
            row.selected = self.state.selected.contains(&self.hit_id(start + index));
        }
        window.generation = self.generation();
        window.cursor_index = if window.total == 0 {
            None
        } else {
            Some(self.state.cursor.min(window.total as usize - 1) as u64)
        };
        window
    }

    /// The hits a file operation acts on: every marked hit (in view order),
    /// else the hit under the cursor. Empty when neither exists.
    pub(super) fn chosen_hits(&self) -> Vec<FindHit> {
        if self.state.selected.is_empty() {
            return self.cursor_hit().into_iter().collect();
        }
        self.session.with_hits(|hits| {
            let mut chosen: Vec<(usize, &FindHit)> = self
                .state
                .selected
                .iter()
                .filter_map(|&id| hits.get(id).map(|hit| (self.state.row_of(id), hit)))
                .collect();
            chosen.sort_unstable_by_key(|(row, _)| *row);
            chosen.into_iter().map(|(_, hit)| hit.clone()).collect()
        })
    }
}

/// Fed sort order: directories first, then `key` under `direction`, with
/// `Ext`/`Size`/`Mtime` ties broken by natural name ascending — the
/// directory listing's rule — and any remaining tie by discovery order.
fn fed_order(hits: &[FindHit], key: SortKey, direction: SortDirection) -> Vec<usize> {
    let names: Vec<String> = hits
        .iter()
        .map(|hit| hit.display_name.to_lowercase())
        .collect();
    let ext = |id: usize| -> &str {
        let name = names[id].as_str();
        match name.rfind('.') {
            Some(dot) if dot > 0 => &name[dot + 1..],
            _ => "",
        }
    };
    let mut order: Vec<usize> = (0..hits.len()).collect();
    order.sort_by(|&a, &b| {
        let (ha, hb) = (&hits[a], &hits[b]);
        hb.is_dir
            .cmp(&ha.is_dir)
            .then_with(|| {
                let primary = match key {
                    SortKey::Name => natural_cmp(&names[a], &names[b]),
                    SortKey::Ext => ext(a).cmp(ext(b)),
                    SortKey::Size => ha.size.cmp(&hb.size),
                    SortKey::Mtime => ha.mtime.cmp(&hb.mtime),
                };
                let primary = match direction {
                    SortDirection::Asc => primary,
                    SortDirection::Desc => primary.reverse(),
                };
                if key == SortKey::Name {
                    primary
                } else {
                    primary.then_with(|| natural_cmp(&names[a], &names[b]))
                }
            })
            .then(a.cmp(&b))
    });
    order
}

/// Where a fed keyboard range ends.
pub(super) enum FedRangeTarget {
    Relative(i64),
    First,
    Last,
}

impl Workspace {
    /// The active tab's fed view with its live session, when it has both.
    pub(super) fn active_fed_view(&self) -> Option<FedView<'_>> {
        let state = self
            .column(self.active_side())
            .active()
            .file()
            .ok()?
            .find_view()?;
        let session = self.find_session.as_ref()?;
        Some(FedView { state, session })
    }

    /// `tab`'s fed view with its live session, when it has both.
    pub(super) fn fed_view_of(&self, tab: TabId) -> Option<FedView<'_>> {
        let state = self.find_tab(tab)?.file().ok()?.find_view()?;
        let session = self.find_session.as_ref()?;
        Some(FedView { state, session })
    }

    /// Change the active fed tab's state. A no-op without a live session
    /// (a stale overlay the next `ListWindow` clears).
    fn update_fed_view(&mut self, change: impl FnOnce(&mut FindViewState, &FindSession)) {
        let Some(session) = self.find_session.as_ref() else {
            return;
        };
        // Field-level borrows: the session is read while the tab is written.
        let column = match self.active_side() {
            super::PaneSide::Left => &mut self.left,
            super::PaneSide::Right => &mut self.right,
        };
        let Ok(file) = column.active_mut().file_mut() else {
            return;
        };
        if let Some(state) = file.find_view_mut() {
            change(state, session);
        }
    }

    /// The active fed tab's sort, `None` in discovery order (or when the tab
    /// is not fed).
    pub(super) fn active_fed_sort(&self) -> Option<(SortKey, SortDirection)> {
        self.active_fed_view().and_then(|view| view.state.sort)
    }

    /// `view.sort` on a fed tab: order every hit collected so far and keep
    /// the cursor on the hit it was on.
    pub(super) fn sort_fed_view(&mut self, key: SortKey, direction: SortDirection) {
        self.update_fed_view(|state, session| {
            let cursor_hit = state.hit_id(state.cursor);
            let order = session.with_hits(|hits| fed_order(hits, key, direction));
            state.order = Some(order);
            state.sort = Some((key, direction));
            state.order_generation += 1;
            state.cursor = state.row_of(cursor_hit);
        });
        self.sync_quick_view();
    }

    /// `select.toggle` / `select.toggle_size` on a fed tab: flip the mark on
    /// the hit under the cursor; `advance` then moves the cursor down one
    /// row (Insert does, Space does not).
    pub(super) fn toggle_fed_mark(&mut self, advance: bool) -> crate::Result<()> {
        self.update_fed_view(|state, session| {
            if (state.cursor as u64) >= session.hit_count() {
                return;
            }
            let hit = state.hit_id(state.cursor);
            let mut selected = state.selected.clone();
            if !selected.remove(&hit) {
                selected.insert(hit);
            }
            state.set_selected(selected);
        });
        if advance {
            self.cursor_down()?;
        }
        Ok(())
    }

    /// `select.toggle_at` on a fed tab: flip the mark on view row `row` and
    /// put the cursor there.
    pub(super) fn toggle_fed_mark_at(&mut self, row: u64) -> crate::Result<()> {
        let total = self.active_fed_view().map_or(0, |view| view.total());
        if row >= total {
            return Err(crate::CoreError::CursorIndexOutOfRange { index: row, total });
        }
        self.update_fed_view(|state, _| {
            let hit = state.hit_id(row as usize);
            let mut selected = state.selected.clone();
            if !selected.remove(&hit) {
                selected.insert(hit);
            }
            state.set_selected(selected);
        });
        self.land_find_cursor(row as usize);
        Ok(())
    }

    /// `select.range_to` on a fed tab: mark every row between the cursor and
    /// `row` inclusive (`additive` keeps the other marks; otherwise they are
    /// replaced) and put the cursor on `row`.
    pub(super) fn select_fed_range_to(
        &mut self,
        row: u64,
        additive: bool,
        deselect: bool,
    ) -> crate::Result<()> {
        let total = self.active_fed_view().map_or(0, |view| view.total());
        if row >= total {
            return Err(crate::CoreError::CursorIndexOutOfRange { index: row, total });
        }
        self.mark_fed_rows(row as usize, additive, deselect);
        self.land_find_cursor(row as usize);
        Ok(())
    }

    /// `select.range_*` keys on a fed tab: mark from the cursor to the
    /// target row inclusive, keeping the other marks (Total Commander's
    /// Shift+arrow marks as it moves), and move the cursor there.
    pub(super) fn select_fed_keyboard_range(
        &mut self,
        target: FedRangeTarget,
    ) -> crate::Result<()> {
        let Some((cursor, total)) = self
            .active_fed_view()
            .map(|view| (view.cursor() as u64, view.total()))
        else {
            return Ok(());
        };
        if total == 0 {
            return Ok(());
        }
        let row = match target {
            FedRangeTarget::Relative(delta) if delta >= 0 => {
                cursor.saturating_add(delta as u64).min(total - 1)
            }
            FedRangeTarget::Relative(delta) => cursor.saturating_sub(delta.unsigned_abs()),
            FedRangeTarget::First => 0,
            FedRangeTarget::Last => total - 1,
        };
        self.mark_fed_rows(row as usize, true, false);
        self.land_find_cursor(row as usize);
        Ok(())
    }

    /// Mark (or unmark) the rows between the cursor and `row` inclusive.
    fn mark_fed_rows(&mut self, row: usize, additive: bool, deselect: bool) {
        self.update_fed_view(|state, _| {
            let (low, high) = if row < state.cursor {
                (row, state.cursor)
            } else {
                (state.cursor, row)
            };
            let mut selected = if additive {
                state.selected.clone()
            } else {
                BTreeSet::new()
            };
            for hit in (low..=high).map(|row| state.hit_id(row)) {
                if deselect {
                    selected.remove(&hit);
                } else {
                    selected.insert(hit);
                }
            }
            state.set_selected(selected);
        });
    }

    /// `select.pattern` / `select.pattern_deselect` on a fed tab: mark (or
    /// unmark) every hit whose name matches `pattern`, read the way the
    /// directory commands read it (`*`/`?` wildcards, else a substring;
    /// case-insensitive).
    pub(super) fn mark_fed_by_pattern(&mut self, pattern: &str, select: bool) {
        let casefolded = pattern.to_lowercase();
        let is_glob = pattern.contains('*') || pattern.contains('?');
        self.update_fed_view(|state, session| {
            let mut matcher = NameMatcher::from_casefolded(&casefolded, is_glob);
            let matching: Vec<usize> = session.with_hits(|hits| {
                hits.iter()
                    .enumerate()
                    .filter(|(_, hit)| matcher.matches(&hit.display_name.to_lowercase()))
                    .map(|(id, _)| id)
                    .collect()
            });
            let mut selected = state.selected.clone();
            for id in matching {
                if select {
                    selected.insert(id);
                } else {
                    selected.remove(&id);
                }
            }
            state.set_selected(selected);
        });
    }

    /// `select.same_extension` / `select.deselect_same_extension` on a fed
    /// find-results tab: refuses when cursor is absent or on a directory hit,
    /// otherwise adds/removes every regular file hit sharing the cursor's
    /// extension.
    pub(super) fn mark_fed_same_extension(&mut self, select: bool) -> crate::Result<()> {
        let tab = self.active_tab().id();
        let (target_ext, target_is_dir, target_path) = {
            let view = self
                .fed_view_of(tab)
                .ok_or(crate::CoreError::NothingChosen)?;
            if view.total() == 0 {
                return Err(crate::CoreError::NothingChosen);
            }
            let hit_id = view.state.hit_id(view.cursor());
            view.session
                .with_hits(|hits| {
                    let hit = hits.get(hit_id)?;
                    let insensitive = self.vfs_provider().case_insensitive_names(&hit.path);
                    let name = if insensitive {
                        hit.display_name.to_lowercase()
                    } else {
                        hit.display_name.clone()
                    };
                    let ext = crate::listing::extension_of(name.as_bytes()).to_vec();
                    Some((ext, hit.is_dir, hit.path.clone()))
                })
                .ok_or(crate::CoreError::NothingChosen)?
        };
        if target_is_dir {
            return Err(quickthorn_vfs::VfsError::IsADirectory {
                path: target_path.display(),
            }
            .into());
        }
        let case_insensitive = self.vfs_provider().case_insensitive_names(&target_path);
        self.update_fed_view(|state, session| {
            let matching: Vec<usize> = session.with_hits(|hits| {
                hits.iter()
                    .enumerate()
                    .filter(|(_, hit)| {
                        if hit.is_dir {
                            return false;
                        }
                        let candidate = if case_insensitive {
                            hit.display_name.to_lowercase()
                        } else {
                            hit.display_name.clone()
                        };
                        crate::listing::extension_of(candidate.as_bytes()) == target_ext.as_slice()
                    })
                    .map(|(id, _)| id)
                    .collect()
            });
            let mut selected = state.selected.clone();
            for id in matching {
                if select {
                    selected.insert(id);
                } else {
                    selected.remove(&id);
                }
            }
            state.set_selected(selected);
        });
        Ok(())
    }

    /// `select.all` (`true`) / `select.invert` (`false`) on a fed tab.
    pub(super) fn mark_all_fed(&mut self, all: bool) {
        self.update_fed_view(|state, session| {
            let total = session.hit_count() as usize;
            let selected = if all {
                (0..total).collect()
            } else {
                (0..total)
                    .filter(|id| !state.selected.contains(id))
                    .collect()
            };
            state.set_selected(selected);
        });
    }

    /// `select.clear` on a fed tab.
    pub(super) fn clear_fed_marks(&mut self) {
        self.update_fed_view(|state, _| state.set_selected(BTreeSet::new()));
    }

    /// `Query::SelectionSummary` for a fed tab: its marked hits' count and
    /// file bytes. A folder hit's size is unknown (never walked here).
    pub(super) fn fed_selection_summary(
        &self,
        tab: TabId,
    ) -> Option<quickthorn_api::SelectionSummary> {
        let view = self.fed_view_of(tab)?;
        let (known_bytes, unknown_size_count) = view.session.with_hits(|hits| {
            view.state
                .selected
                .iter()
                .filter_map(|&id| hits.get(id))
                .fold((0_u64, 0_u64), |(bytes, unknown), hit| {
                    if hit.is_dir {
                        (bytes, unknown + 1)
                    } else {
                        (bytes.saturating_add(hit.size), unknown)
                    }
                })
        });
        Some(quickthorn_api::SelectionSummary {
            selected_count: view.state.selected.len() as u64,
            hidden_selected_count: 0,
            known_bytes,
            unknown_size_count,
            revision: view.state.selection_revision,
        })
    }
}
