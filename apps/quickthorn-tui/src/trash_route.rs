//! Bounded presentation and keyboard handling for the core-owned Trash route.

use super::*;
use quickthorn_api::{
    PaneRoute, TrashCapture, TrashItemKind, TrashPlatformSupport, TrashRow, TrashSort,
    TrashSortField, TrashSourceState, TrashSourceStatus, TrashWindow, DEFAULT_TRASH_WINDOW_LEN,
};

#[derive(Clone)]
pub(super) struct TrashPane {
    pane: PaneSide,
    tab: quickthorn_api::TabId,
    route_generation: u64,
    offset: u64,
    page_len: u32,
    pub(super) window: TrashWindow,
    filtering: bool,
    filter_draft: String,
}

fn slot(pane: PaneSide) -> usize {
    if pane == PaneSide::Left {
        0
    } else {
        1
    }
}

impl TrashPane {
    fn capture(&self) -> TrashCapture {
        TrashCapture {
            pane: self.pane,
            tab: self.tab,
            inventory_generation: self.window.generation,
            selection_revision: self.window.selection_revision,
        }
    }
}

fn format_source_state(state: TrashSourceState) -> &'static str {
    match state {
        TrashSourceState::Complete => "Complete",
        TrashSourceState::Partial => "Partial",
        TrashSourceState::TimedOut => "Timed out",
        TrashSourceState::Unreadable => "Unreadable",
        TrashSourceState::NotChecked => "Not checked",
    }
}

fn format_sources_line(sources: &[TrashSourceStatus]) -> String {
    if sources.is_empty() {
        return "Sources: none".into();
    }
    let parts: Vec<String> = sources
        .iter()
        .map(|src| {
            let mut notes = Vec::new();
            if src.orphan_info_count > 0 {
                notes.push(format!("orphans: {}", src.orphan_info_count));
            }
            if src.malformed_count > 0 {
                notes.push(format!("malformed: {}", src.malformed_count));
            }
            if let Some(detail) = &src.detail {
                if !detail.is_empty() {
                    notes.push(detail.clone());
                }
            }
            let base = format!("{}: {}", src.label, format_source_state(src.state));
            if notes.is_empty() {
                base
            } else {
                format!("{base} ({})", notes.join(", "))
            }
        })
        .collect();
    format!("Sources: {}", parts.join(" | "))
}

fn format_deleted_at(secs: Option<i64>) -> String {
    let Some(secs) = secs else {
        return "Unknown".into();
    };
    format!(
        "{} {}",
        presentation::modified(Some(secs)),
        presentation::time_of_day(secs, false)
    )
}

pub(super) fn format_deleted_at_compact(secs: Option<i64>) -> String {
    let Some(secs) = secs else {
        return "Unknown".into();
    };
    presentation::modified(Some(secs))
}

fn format_trash_size(size_bytes: Option<u64>) -> String {
    size_bytes.map_or_else(|| "Unknown".into(), format_bytes_compact)
}

fn next_sort_field(field: TrashSortField) -> TrashSortField {
    match field {
        TrashSortField::DeletedAt => TrashSortField::Name,
        TrashSortField::Name => TrashSortField::OriginalLocation,
        TrashSortField::OriginalLocation => TrashSortField::Size,
        TrashSortField::Size => TrashSortField::DeletedAt,
    }
}

fn sort_label(sort: TrashSort) -> String {
    let name = match sort.field {
        TrashSortField::Name => "Name",
        TrashSortField::OriginalLocation => "Location",
        TrashSortField::DeletedAt => "Deleted",
        TrashSortField::Size => "Size",
    };
    let dir = if sort.descending { "v" } else { "^" };
    format!("{name} {dir}")
}

fn open_os_trash_label(reason: &str) -> &'static str {
    if cfg!(target_os = "macos") || reason.contains("Finder") {
        "Open Trash in Finder"
    } else {
        "Open OS Trash"
    }
}

fn query_trash_window_raw(
    ws: &mut quickthorn_core::Workspace,
    reg: &quickthorn_core::Registry<quickthorn_core::Workspace>,
    km: &quickthorn_core::Keymap,
    pane: PaneSide,
    tab: quickthorn_api::TabId,
    offset: u64,
    len: u32,
) -> Result<TrashWindow, ApiError> {
    match handle_query(
        Some(ws),
        reg,
        km,
        Query::TrashWindow {
            pane,
            tab,
            offset,
            len,
            sort: None,
            filter: None,
        },
    )? {
        QueryResult::TrashWindow(window) => Ok(window),
        other => Err(api_internal(format!("expected TrashWindow, got {other:?}"))),
    }
}

pub(super) fn is_active_trash_route(ws: &quickthorn_core::Workspace) -> bool {
    matches!(
        ws.column(ws.active_side()).active().route(),
        PaneRoute::Trash { .. }
    )
}

pub(super) fn active_trash_capture_from_ws(
    ws: &mut quickthorn_core::Workspace,
    reg: &quickthorn_core::Registry<quickthorn_core::Workspace>,
) -> Option<TrashCapture> {
    let side = ws.active_side();
    let tab = ws.column(side).active();
    if !matches!(tab.route(), PaneRoute::Trash { .. }) {
        return None;
    }
    let tab_id = quickthorn_api::TabId::new(tab.id().get());
    let km = quickthorn_core::Keymap::default();
    let window = query_trash_window_raw(ws, reg, &km, side, tab_id, 0, 0).ok()?;
    Some(TrashCapture {
        pane: side,
        tab: tab_id,
        inventory_generation: window.generation,
        selection_revision: window.selection_revision,
    })
}

impl App {
    pub(super) fn fetch_trash_pane(
        &self,
        ws: &mut quickthorn_core::Workspace,
        reg: &quickthorn_core::Registry<quickthorn_core::Workspace>,
        km: &quickthorn_core::Keymap,
        tab: &TabSnapshot,
        height: u16,
    ) -> Result<(), ApiError> {
        if !matches!(tab.route, PaneRoute::Trash { .. }) {
            return Ok(());
        }
        let side = if ws.column(PaneSide::Left).active().id().get() == tab.tab.get() {
            PaneSide::Left
        } else {
            PaneSide::Right
        };
        let route_generation = ws.column(side).active().route_generation();
        let previous = self.trash_panes.borrow()[slot(side)]
            .clone()
            .filter(|state| state.tab == tab.tab && state.route_generation == route_generation);
        let mut offset = previous.as_ref().map_or(0, |state| state.offset);
        let filtering = previous.as_ref().is_some_and(|state| state.filtering);
        let filter_draft = previous
            .as_ref()
            .map_or_else(String::new, |state| state.filter_draft.clone());
        let reserved = u16::from(filtering)
            + previous
                .as_ref()
                .map_or(0, |state| if state.window.truncated { 2 } else { 0 });
        let len = u32::from(height.saturating_sub(reserved).max(1)).min(DEFAULT_TRASH_WINDOW_LEN);

        let mut window = query_trash_window_raw(ws, reg, km, side, tab.tab, offset, len)?;
        if window.rows.is_empty() && window.filtered_total > 0 && offset > 0 {
            offset = window.filtered_total.saturating_sub(u64::from(len));
            window = query_trash_window_raw(ws, reg, km, side, tab.tab, offset, len)?;
        }
        if window.cursor.is_none() && window.selected_count == 0 {
            if let Some(first) = window.rows.first() {
                handle_command(
                    ws,
                    reg,
                    Command::SetTrashCursor {
                        pane: side,
                        tab: tab.tab,
                        key: Some(first.key.clone()),
                    },
                )?;
                window = query_trash_window_raw(ws, reg, km, side, tab.tab, offset, len)?;
            }
        }
        let filter_draft = if filtering {
            filter_draft
        } else {
            window.filter.clone()
        };
        self.trash_panes.borrow_mut()[slot(side)] = Some(TrashPane {
            pane: side,
            tab: tab.tab,
            route_generation,
            offset,
            page_len: len,
            window,
            filtering,
            filter_draft,
        });
        Ok(())
    }

    fn current_trash_pane(&self) -> Option<TrashPane> {
        self.shell.with_workspace_mut(|ws, reg| {
            let pane = ws.active_side();
            let active = ws.column(pane).active();
            if !matches!(active.route(), PaneRoute::Trash { .. }) {
                return None;
            }
            let tab = quickthorn_api::TabId::new(active.id().get());
            let route_generation = active.route_generation();
            if let Some(existing) = self.trash_panes.borrow()[slot(pane)]
                .clone()
                .filter(|state| {
                    state.tab == tab
                        && state.route_generation == route_generation
                        && !state.window.loading
                })
            {
                return Some(existing);
            }
            let km = quickthorn_core::Keymap::default();
            let mut window =
                query_trash_window_raw(ws, reg, &km, pane, tab, 0, DEFAULT_TRASH_WINDOW_LEN)
                    .ok()?;
            if window.cursor.is_none() && window.selected_count == 0 {
                if let Some(first) = window.rows.first() {
                    let _ = handle_command(
                        ws,
                        reg,
                        Command::SetTrashCursor {
                            pane,
                            tab,
                            key: Some(first.key.clone()),
                        },
                    );
                    if let Ok(refreshed) =
                        query_trash_window_raw(ws, reg, &km, pane, tab, 0, DEFAULT_TRASH_WINDOW_LEN)
                    {
                        window = refreshed;
                    }
                }
            }
            let state = TrashPane {
                pane,
                tab,
                route_generation,
                offset: 0,
                page_len: DEFAULT_TRASH_WINDOW_LEN,
                filter_draft: window.filter.clone(),
                window,
                filtering: false,
            };
            self.trash_panes.borrow_mut()[slot(pane)] = Some(state.clone());
            Some(state)
        })
    }

    pub(super) fn open_trash_filter(&mut self) -> Option<FeedOutcome> {
        let state = self.current_trash_pane()?;
        if let Some(pane) = self.trash_panes.borrow_mut()[slot(state.pane)].as_mut() {
            pane.filtering = true;
            pane.filter_draft = pane.window.filter.clone();
        }
        Some(FeedOutcome::Ignored)
    }

    pub(super) fn draw_trash_pane(
        &self,
        frame: &mut Frame,
        side: PaneSide,
        pane: &PaneRender,
        layout: crate::layout::PaneLayout,
        theme: &TuiTheme,
    ) -> bool {
        if !matches!(pane.catalogue, Some(PaneRoute::Trash { .. })) {
            return false;
        }
        let panes = self.trash_panes.borrow();
        let Some(state) = panes[slot(side)]
            .as_ref()
            .filter(|state| state.tab == pane.tab)
        else {
            return false;
        };
        let window = &state.window;
        let side_label = match (side, pane.active) {
            (PaneSide::Left, true) => "[L active]",
            (PaneSide::Right, true) => "[R active]",
            (PaneSide::Left, false) => "[L]",
            (PaneSide::Right, false) => "[R]",
        };
        let filter_badge = if state.filtering {
            format!(" | /{}", presentation::escape(&state.filter_draft))
        } else if !window.filter.is_empty() {
            format!(" | filter: {}", presentation::escape(&window.filter))
        } else {
            String::new()
        };
        if layout.identity.height > 0 {
            frame.render_widget(
                Paragraph::new(format!("{side_label} Trash{filter_badge}")).style(if pane.active {
                    theme.active_border
                } else {
                    theme.muted
                }),
                layout.identity,
            );
        }

        let status_text = match &window.support {
            TrashPlatformSupport::Unsupported { .. } => "Trash browsing unavailable".into(),
            TrashPlatformSupport::Supported => {
                if window.loading {
                    "Loading Trash...".into()
                } else {
                    let mut text = format_sources_line(&window.sources);
                    if window.truncated {
                        text.push_str(&format!(
                            " | Truncated: {} of {} (Empty Trash disabled)",
                            window.total, window.total_seen
                        ));
                    }
                    text
                }
            }
        };
        if layout.path.height > 0 {
            let status_style = match &window.support {
                TrashPlatformSupport::Unsupported { .. } => theme.warning,
                TrashPlatformSupport::Supported if window.truncated => theme.warning,
                TrashPlatformSupport::Supported
                    if window
                        .sources
                        .iter()
                        .any(|s| s.state != TrashSourceState::Complete) =>
                {
                    theme.warning
                }
                _ => theme.primary,
            };
            frame.render_widget(
                Paragraph::new(presentation::escape(&status_text)).style(status_style),
                layout.path,
            );
        }

        let width = usize::from(layout.body.width);
        let col_header = format_trash_columns_header(width, window.sort);
        if layout.columns.height > 0 {
            frame.render_widget(
                Paragraph::new(col_header).style(theme.muted),
                layout.columns,
            );
        }

        if layout.body.height > 0 {
            match &window.support {
                TrashPlatformSupport::Unsupported {
                    reason,
                    can_open_os_trash,
                } => {
                    let mut lines: Vec<Line<'static>> =
                        presentation::wrap(&presentation::escape(reason), width.max(1))
                            .into_iter()
                            .map(|line| Line::styled(line, theme.warning))
                            .collect();
                    if *can_open_os_trash {
                        lines.push(Line::styled(
                            format!("[o] {}", open_os_trash_label(reason)),
                            theme.cursor,
                        ));
                    }
                    frame.render_widget(Paragraph::new(lines), layout.body);
                }
                TrashPlatformSupport::Supported => {
                    let mut items = Vec::new();
                    if state.filtering {
                        items.push(
                            ListItem::new(presentation::escape(&format!(
                                "Filter: /{}  (Enter keep | Esc clear)",
                                state.filter_draft
                            )))
                            .style(theme.cursor),
                        );
                    }
                    if window.truncated {
                        for segment in [
                            format!(
                                "Truncated: {}/{} newest shown.",
                                window.total, window.total_seen
                            ),
                            "Empty Trash is disabled.".into(),
                        ] {
                            items.push(
                                ListItem::new(presentation::clip(&segment, width.max(1), ""))
                                    .style(theme.warning),
                            );
                        }
                    }
                    for row in &window.rows {
                        let is_cursor = window.cursor.as_deref() == Some(row.key.as_str());
                        let line = format_trash_row(row, is_cursor, width);
                        let style = if is_cursor {
                            theme.cursor.add_modifier(ratatui::style::Modifier::BOLD)
                        } else if row.selected {
                            theme.selection
                        } else {
                            theme.primary
                        };
                        items.push(ListItem::new(Line::styled(line, style)));
                    }
                    if window.rows.is_empty() {
                        let empty_msg = if window.loading {
                            "Reading Trash..."
                        } else if !window.filter.is_empty() {
                            "No Trash items match filter; press Esc to clear."
                        } else {
                            "Trash is empty."
                        };
                        items.push(ListItem::new(empty_msg).style(theme.muted));
                    }
                    frame.render_widget(List::new(items), layout.body);
                }
            }
        }

        if layout.footer.height > 0 {
            let footer = match &window.support {
                TrashPlatformSupport::Unsupported {
                    reason,
                    can_open_os_trash,
                } => {
                    if *can_open_os_trash {
                        format!("[o] {} | Alt+Left Back", open_os_trash_label(reason))
                    } else {
                        "Alt+Left Back".into()
                    }
                }
                TrashPlatformSupport::Supported => {
                    let count = if window.filter.is_empty() {
                        format!("{}", window.total)
                    } else {
                        format!("{}/{}", window.filtered_total, window.total)
                    };
                    let full = if width < 70 {
                        format!("{count} | F6 To | F8 Purge")
                    } else {
                        let tail = if window.truncated {
                            format!("Empty off | {}", sort_label(window.sort))
                        } else {
                            format!("e Empty | {}", sort_label(window.sort))
                        };
                        format!(
                            "{count} ({} sel) | r Restore | F6 To | F8 Purge | {tail}",
                            window.selected_count
                        )
                    };
                    presentation::clip(&full, width.max(1), "")
                }
            };
            frame.render_widget(Paragraph::new(footer).style(theme.muted), layout.footer);
        }
        true
    }

    fn run_trash_command(
        &mut self,
        state: &TrashPane,
        command: Command,
        next_offset: Option<u64>,
        filtering: Option<(bool, String)>,
        action_id: &str,
    ) -> FeedOutcome {
        let result = self.shell.with_workspace_mut(|ws, reg| {
            handle_command(ws, reg, command)?;
            let offset = next_offset.unwrap_or(state.offset);
            let km = quickthorn_core::Keymap::default();
            let mut window = query_trash_window_raw(
                ws,
                reg,
                &km,
                state.pane,
                state.tab,
                offset,
                state.page_len,
            )?;
            let mut clamped_offset = offset;
            if window.rows.is_empty() && window.filtered_total > 0 && clamped_offset > 0 {
                clamped_offset = window
                    .filtered_total
                    .saturating_sub(u64::from(state.page_len));
                window = query_trash_window_raw(
                    ws,
                    reg,
                    &km,
                    state.pane,
                    state.tab,
                    clamped_offset,
                    state.page_len,
                )?;
            }
            let (is_filtering, draft) =
                filtering.unwrap_or_else(|| (state.filtering, window.filter.clone()));
            let route_generation = ws.column(state.pane).active().route_generation();
            self.trash_panes.borrow_mut()[slot(state.pane)] = Some(TrashPane {
                pane: state.pane,
                tab: state.tab,
                route_generation,
                offset: clamped_offset,
                page_len: state.page_len,
                window,
                filtering: is_filtering,
                filter_draft: draft,
            });
            Ok::<_, ApiError>(())
        });
        match result {
            Ok(()) => self.record_outcome(FeedOutcome::Executed {
                id: action_id.into(),
            }),
            Err(error) => self.record_outcome(FeedOutcome::Failed {
                message: format_typed_api_error(&error),
            }),
        }
    }

    fn move_trash_cursor(
        &mut self,
        state: &TrashPane,
        code: crossterm::event::KeyCode,
    ) -> FeedOutcome {
        use crossterm::event::KeyCode;

        let total = state.window.filtered_total;
        if total == 0 {
            return FeedOutcome::Ignored;
        }
        let current_global = state.window.cursor.as_deref().and_then(|key| {
            state
                .window
                .rows
                .iter()
                .position(|row| row.key == key)
                .map(|idx| state.offset + idx as u64)
        });
        let page = u64::from(state.page_len.max(1));
        let last = total - 1;
        let target_global = match code {
            KeyCode::Up => current_global.map_or(0, |idx| idx.saturating_sub(1)),
            KeyCode::Down => current_global.map_or(0, |idx| (idx + 1).min(last)),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::PageUp => current_global.map_or(0, |idx| idx.saturating_sub(page)),
            KeyCode::PageDown => current_global.map_or(0, |idx| idx.saturating_add(page).min(last)),
            _ => return FeedOutcome::Ignored,
        };
        let next_offset = if target_global < state.offset {
            target_global
        } else if target_global >= state.offset + page {
            target_global + 1 - page
        } else {
            state.offset
        };

        let target_key = self.shell.with_workspace_mut(|ws, reg| {
            let km = quickthorn_core::Keymap::default();
            query_trash_window_raw(ws, reg, &km, state.pane, state.tab, target_global, 1)
                .ok()
                .and_then(|win| win.rows.into_iter().next().map(|row| row.key))
        });
        let Some(key) = target_key else {
            return FeedOutcome::Ignored;
        };
        self.run_trash_command(
            state,
            Command::SetTrashCursor {
                pane: state.pane,
                tab: state.tab,
                key: Some(key),
            },
            Some(next_offset),
            None,
            "trash.cursor",
        )
    }

    pub(super) fn handle_trash_key(
        &mut self,
        event: crossterm::event::KeyEvent,
    ) -> Option<FeedOutcome> {
        use crossterm::event::{KeyCode, KeyModifiers};

        if event.kind != crossterm::event::KeyEventKind::Press {
            return None;
        }
        let state = self.current_trash_pane()?;

        if state.filtering {
            return match event.code {
                KeyCode::Esc => Some(self.run_trash_command(
                    &state,
                    Command::SetTrashFilter {
                        pane: state.pane,
                        tab: state.tab,
                        filter: String::new(),
                    },
                    Some(0),
                    Some((false, String::new())),
                    "trash.filter_clear",
                )),
                KeyCode::Enter => {
                    if let Some(pane) = self.trash_panes.borrow_mut()[slot(state.pane)].as_mut() {
                        pane.filtering = false;
                    }
                    Some(FeedOutcome::Ignored)
                }
                KeyCode::Backspace => {
                    let mut draft = state.filter_draft.clone();
                    draft.pop();
                    Some(self.run_trash_command(
                        &state,
                        Command::SetTrashFilter {
                            pane: state.pane,
                            tab: state.tab,
                            filter: draft.clone(),
                        },
                        Some(0),
                        Some((true, draft)),
                        "trash.filter",
                    ))
                }
                KeyCode::Char(c)
                    if !c.is_control()
                        && matches!(event.modifiers, KeyModifiers::NONE | KeyModifiers::SHIFT) =>
                {
                    let mut draft = state.filter_draft.clone();
                    draft.push(c);
                    Some(self.run_trash_command(
                        &state,
                        Command::SetTrashFilter {
                            pane: state.pane,
                            tab: state.tab,
                            filter: draft.clone(),
                        },
                        Some(0),
                        Some((true, draft)),
                        "trash.filter",
                    ))
                }
                _ => Some(FeedOutcome::Ignored),
            };
        }

        if let TrashPlatformSupport::Unsupported {
            can_open_os_trash, ..
        } = &state.window.support
        {
            if event.code == KeyCode::Char('o') && event.modifiers == KeyModifiers::NONE {
                if *can_open_os_trash {
                    let result = self.shell.with_workspace_mut(|ws, reg| {
                        handle_command(ws, reg, Command::OpenOsTrash)
                    });
                    return Some(match result {
                        Ok(_) => self.record_outcome(FeedOutcome::Executed {
                            id: "trash.open_os".into(),
                        }),
                        Err(error) => self.record_outcome(FeedOutcome::Failed {
                            message: format_typed_api_error(&error),
                        }),
                    });
                }
                return Some(FeedOutcome::Ignored);
            }
        }

        match (event.code, event.modifiers) {
            (
                KeyCode::Up
                | KeyCode::Down
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::PageUp
                | KeyCode::PageDown,
                KeyModifiers::NONE,
            ) => Some(self.move_trash_cursor(&state, event.code)),

            (KeyCode::Char(' '), KeyModifiers::NONE) => {
                let Some(key) = state.window.cursor.clone() else {
                    return Some(FeedOutcome::Ignored);
                };
                Some(self.run_trash_command(
                    &state,
                    Command::ToggleTrashSelect {
                        pane: state.pane,
                        tab: state.tab,
                        key,
                    },
                    None,
                    None,
                    "trash.toggle_select",
                ))
            }

            (KeyCode::Insert, KeyModifiers::NONE) => {
                let Some(key) = state.window.cursor.clone() else {
                    return Some(FeedOutcome::Ignored);
                };
                let outcome = self.run_trash_command(
                    &state,
                    Command::ToggleTrashSelect {
                        pane: state.pane,
                        tab: state.tab,
                        key,
                    },
                    None,
                    None,
                    "trash.toggle_select",
                );
                if let Some(updated) = self.current_trash_pane() {
                    let _ = self.move_trash_cursor(&updated, KeyCode::Down);
                }
                Some(outcome)
            }

            (KeyCode::Char('a'), KeyModifiers::CONTROL) => Some(self.run_trash_command(
                &state,
                Command::SelectAllTrash {
                    pane: state.pane,
                    tab: state.tab,
                },
                None,
                None,
                "trash.select_all",
            )),

            (KeyCode::Esc, KeyModifiers::NONE) => {
                if !state.window.filter.is_empty() {
                    Some(self.run_trash_command(
                        &state,
                        Command::SetTrashFilter {
                            pane: state.pane,
                            tab: state.tab,
                            filter: String::new(),
                        },
                        Some(0),
                        Some((false, String::new())),
                        "trash.filter_clear",
                    ))
                } else if state.window.selected_count > 0 {
                    Some(self.run_trash_command(
                        &state,
                        Command::ClearTrashSelection {
                            pane: state.pane,
                            tab: state.tab,
                        },
                        None,
                        None,
                        "trash.clear_selection",
                    ))
                } else {
                    None
                }
            }

            (KeyCode::Char('/'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                if let Some(pane) = self.trash_panes.borrow_mut()[slot(state.pane)].as_mut() {
                    pane.filtering = true;
                    pane.filter_draft = pane.window.filter.clone();
                }
                Some(FeedOutcome::Ignored)
            }

            (KeyCode::Char('s'), KeyModifiers::NONE) => {
                let next_sort = TrashSort {
                    field: next_sort_field(state.window.sort.field),
                    descending: state.window.sort.descending,
                };
                Some(self.run_trash_command(
                    &state,
                    Command::SetTrashSort {
                        pane: state.pane,
                        tab: state.tab,
                        sort: next_sort,
                    },
                    Some(0),
                    None,
                    "trash.sort",
                ))
            }

            (KeyCode::Char('S'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                let next_sort = TrashSort {
                    field: state.window.sort.field,
                    descending: !state.window.sort.descending,
                };
                Some(self.run_trash_command(
                    &state,
                    Command::SetTrashSort {
                        pane: state.pane,
                        tab: state.tab,
                        sort: next_sort,
                    },
                    Some(0),
                    None,
                    "trash.sort",
                ))
            }

            (KeyCode::Char('r'), KeyModifiers::CONTROL) | (KeyCode::F(2), KeyModifiers::NONE) => {
                Some(self.run_trash_command(
                    &state,
                    Command::RefreshTrash {
                        pane: state.pane,
                        tab: state.tab,
                    },
                    None,
                    None,
                    "trash.refresh",
                ))
            }

            (KeyCode::Char('r'), KeyModifiers::NONE) => Some(self.execute_or_confirm(
                "trash.restore",
                serde_json::json!({ "capture": state.capture() }),
            )),

            (KeyCode::F(6), KeyModifiers::NONE) => Some(self.execute_or_confirm(
                "trash.restore_to",
                serde_json::json!({ "capture": state.capture() }),
            )),

            (KeyCode::Delete | KeyCode::F(8), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                Some(self.execute_or_confirm(
                    "trash.purge",
                    serde_json::json!({ "capture": state.capture(), "confirmed": false }),
                ))
            }

            (KeyCode::Char('e' | 'E'), KeyModifiers::NONE | KeyModifiers::SHIFT) => {
                Some(self.execute_or_confirm(
                    "trash.empty",
                    serde_json::json!({ "capture": state.capture(), "confirmed": false }),
                ))
            }

            _ => None,
        }
    }
}

fn format_trash_columns_header(width: usize, sort: TrashSort) -> String {
    let arrow = |field| {
        if sort.field == field {
            if sort.descending {
                " v"
            } else {
                " ^"
            }
        } else {
            ""
        }
    };
    if width < 52 {
        let deleted_w = 10usize;
        let size_w = 5usize;
        let prefix_w = 3usize; // ">* "
        let gaps = 3usize;
        let rem = width.saturating_sub(prefix_w + deleted_w + size_w + gaps);
        let name_w = (rem / 2).max(4);
        let loc_w = rem.saturating_sub(name_w).max(4);
        let name = presentation::padded(
            &presentation::clip(&format!("Name{}", arrow(TrashSortField::Name)), name_w, ""),
            name_w,
            false,
        );
        let loc = presentation::padded(
            &presentation::clip(
                &format!("Origin{}", arrow(TrashSortField::OriginalLocation)),
                loc_w,
                "",
            ),
            loc_w,
            false,
        );
        let del = presentation::padded(
            &presentation::clip(
                &format!("Deleted{}", arrow(TrashSortField::DeletedAt)),
                deleted_w,
                "",
            ),
            deleted_w,
            false,
        );
        let sz = presentation::padded(
            &presentation::clip(&format!("Size{}", arrow(TrashSortField::Size)), size_w, ""),
            size_w,
            true,
        );
        return presentation::clip(&format!("   {name} {loc} {del} {sz}"), width.max(1), "");
    }
    let deleted_w = presentation::date_time_width();
    let size_w = 7usize;
    let prefix_w = 6usize; // "> [*] "
    let gaps = 3usize;
    let rem = width.saturating_sub(prefix_w + deleted_w + size_w + gaps);
    let name_w = (rem * 2 / 5).max(8);
    let loc_w = rem.saturating_sub(name_w).max(8);
    let name = presentation::padded(
        &presentation::clip(&format!("Name{}", arrow(TrashSortField::Name)), name_w, ""),
        name_w,
        false,
    );
    let loc_label = if loc_w >= 17 {
        "Original location"
    } else {
        "Origin"
    };
    let loc = presentation::padded(
        &presentation::clip(
            &format!("{loc_label}{}", arrow(TrashSortField::OriginalLocation)),
            loc_w,
            "",
        ),
        loc_w,
        false,
    );
    let del = presentation::padded(
        &format!("Deleted{}", arrow(TrashSortField::DeletedAt)),
        deleted_w,
        false,
    );
    let sz = presentation::padded(
        &format!("Size{}", arrow(TrashSortField::Size)),
        size_w,
        true,
    );
    format!("      {name} {loc} {del} {sz}")
}

fn format_trash_row(row: &TrashRow, is_cursor: bool, width: usize) -> String {
    let cursor = if is_cursor { ">" } else { " " };
    let display_name = if row.kind == TrashItemKind::Directory {
        format!("{}/", presentation::escape(&row.name))
    } else {
        presentation::escape(&row.name)
    };
    let loc_raw = row
        .original_location
        .as_deref()
        .map(presentation::escape)
        .unwrap_or_else(|| "Unknown".into());
    if width < 52 {
        let mark = if row.selected { "*" } else { " " };
        let deleted_w = 10usize;
        let size_w = 5usize;
        let prefix_w = 3usize;
        let gaps = 3usize;
        let rem = width.saturating_sub(prefix_w + deleted_w + size_w + gaps);
        let name_w = (rem / 2).max(4);
        let loc_w = rem.saturating_sub(name_w).max(4);
        let name = presentation::padded(
            &presentation::clip(&display_name, name_w, ""),
            name_w,
            false,
        );
        let loc = presentation::padded(&presentation::clip(&loc_raw, loc_w, ""), loc_w, false);
        let del = presentation::padded(
            &presentation::clip(
                &format_deleted_at_compact(row.deleted_at_secs),
                deleted_w,
                "",
            ),
            deleted_w,
            false,
        );
        let sz_text = row
            .size_bytes
            .map_or_else(|| "Unk".into(), format_bytes_compact);
        let sz = presentation::padded(&presentation::clip(&sz_text, size_w, ""), size_w, true);
        return presentation::clip(
            &format!("{cursor}{mark} {name} {loc} {del} {sz}"),
            width.max(1),
            "",
        );
    }
    let mark = if row.selected { "[*]" } else { "[ ]" };
    let deleted = format_deleted_at(row.deleted_at_secs);
    let deleted_w = presentation::date_time_width();
    let size_w = 7usize;
    let prefix_w = 6usize;
    let gaps = 3usize;
    let rem = width.saturating_sub(prefix_w + deleted_w + size_w + gaps);
    let name_w = (rem * 2 / 5).max(8);
    let loc_w = rem.saturating_sub(name_w).max(8);
    let name = presentation::padded(
        &presentation::clip(&display_name, name_w, ""),
        name_w,
        false,
    );
    let loc = presentation::padded(&presentation::clip(&loc_raw, loc_w, ""), loc_w, false);
    let del = presentation::padded(
        &presentation::clip(&deleted, deleted_w, ""),
        deleted_w,
        false,
    );
    let sz = presentation::padded(
        &presentation::clip(&format_trash_size(row.size_bytes), size_w, ""),
        size_w,
        true,
    );
    format!("{cursor} {mark} {name} {loc} {del} {sz}")
}
