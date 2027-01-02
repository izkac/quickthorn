use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use quickthorn_api::{
    ApiError, ApiErrorKind, CmdlineCompletionCandidate, CmdlineDockState, CmdlineInsertSource,
    CmdlineLineMode, CmdlineOutputStream, CmdlineOutputWindow, CmdlineRunId, CmdlineRunState,
    CmdlineRunSummary, CmdlineShellState, CmdlineSubmitOutcome, Command, PaneSide, Query,
    QueryResult, TabId,
};
use ratatui::{layout::Rect, style::Style, text::Line, widgets::Paragraph, Frame};

use super::{
    api_internal, format_actionable_api_error, is_text_input, pane_snapshot, App, FeedOutcome,
    UiMode,
};
use crate::{presentation, theme::TuiTheme};

#[derive(Default)]
pub(super) struct CommandDock {
    drafts: HashMap<TabId, Draft>,
    target: Option<(PaneSide, TabId)>,
    confirmation: Option<Confirmation>,
    history: Option<History>,
    completion: Option<Completion>,
    output: Option<Output>,
    pub(super) attached_status: Option<(String, bool)>,
}

#[derive(Clone, Default)]
struct Draft {
    text: String,
    caret: usize,
}

impl Draft {
    fn replace(&mut self, text: String) {
        self.caret = text.len();
        self.text = text;
    }

    fn insert(&mut self, text: &str) {
        self.text.insert_str(self.caret, text);
        self.caret += text.len();
    }

    fn edit(&mut self, key: KeyEvent) -> bool {
        let previous = self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(position, _)| position);
        let next = self.caret
            + self.text[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match (key.code, key.modifiers) {
            (KeyCode::Left, KeyModifiers::NONE) => self.caret = previous,
            (KeyCode::Right, KeyModifiers::NONE) => self.caret = next,
            (KeyCode::Home, KeyModifiers::NONE) => self.caret = 0,
            (KeyCode::End, KeyModifiers::NONE) => self.caret = self.text.len(),
            (KeyCode::Backspace, KeyModifiers::NONE) if previous < self.caret => {
                self.text.drain(previous..self.caret);
                self.caret = previous;
                return true;
            }
            (KeyCode::Delete, KeyModifiers::NONE) if next > self.caret => {
                self.text.drain(self.caret..next);
                return true;
            }
            (KeyCode::Char(ch), modifiers) if !ch.is_control() && is_text_input(modifiers, ch) => {
                self.text.insert(self.caret, ch);
                self.caret += ch.len_utf8();
                return true;
            }
            _ => {}
        }
        false
    }
}

struct Confirmation {
    interactive: bool,
    folder: String,
    pattern: String,
}

struct Completion {
    range: Range<usize>,
    candidates: Vec<CmdlineCompletionCandidate>,
    next: usize,
}

struct History {
    choosing: bool,
    original: Draft,
    lines: Vec<String>,
    index: usize,
}

struct Output {
    run: CmdlineRunId,
    summary: Option<CmdlineRunSummary>,
    window: Option<CmdlineOutputWindow>,
    offset: Option<u64>,
    rows: u32,
    left: usize,
    error: Option<String>,
}

const OUTPUT_CHROME_ROWS: u16 = 5;

impl Output {
    fn new(run: CmdlineRunId) -> Self {
        Self {
            run,
            summary: None,
            window: None,
            offset: None,
            rows: 0,
            left: 0,
            error: None,
        }
    }

    fn max_pan(&self) -> usize {
        self.window
            .iter()
            .flat_map(|window| &window.lines)
            .map(|line| presentation::width(&presentation::escape(&line.text)))
            .max()
            .unwrap_or(0)
            .saturating_sub(1)
    }

    fn generation(&self) -> u64 {
        match (&self.summary, &self.window) {
            (Some(summary), Some(window)) => summary.generation.min(window.generation),
            _ => 0,
        }
    }
}

impl App {
    /// Show the outcome reported by the terminal attached to this TUI.
    pub fn report_attached_status(&mut self, result: Result<(String, bool), String>) {
        match result {
            Ok(status) => self.command_dock.attached_status = Some(status),
            Err(error) => self.last_error = Some(error),
        }
    }

    fn dock_query(&self, query: Query) -> Result<QueryResult, ApiError> {
        self.shell
            .with_workspace(|ws, reg, km| quickthorn_core::handle_query(Some(ws), reg, km, query))
    }

    fn dock_state(&self, pane: PaneSide, tab: TabId) -> Result<CmdlineDockState, ApiError> {
        let result = self.dock_query(Query::CmdlineDockState {
            pane,
            line: self
                .command_dock
                .drafts
                .get(&tab)
                .map(|draft| draft.text.clone()),
        })?;
        match result {
            QueryResult::CmdlineDockState(state) if state.tab == tab => Ok(state),
            _ => Err(api_internal("The dock's active tab changed.".into())),
        }
    }

    fn focus_command_dock(&mut self) -> Result<(PaneSide, TabId), ApiError> {
        let snapshot = self.workspace_snapshot()?;
        let side = snapshot.active_side;
        let tab = pane_snapshot(&snapshot, side).active_tab;
        self.dock_state(side, tab)?;
        self.command_dock.drafts.retain(|id, _| {
            snapshot
                .left
                .tabs
                .iter()
                .chain(&snapshot.right.tabs)
                .any(|tab| tab.tab == *id)
        });
        if self.command_dock.target != Some((side, tab)) {
            self.dock_edited();
        }
        self.command_dock.target = Some((side, tab));
        self.mode = UiMode::CommandDock;
        Ok((side, tab))
    }

    pub(super) fn dock_command(&mut self, id: &str) -> Option<FeedOutcome> {
        let insert = match id {
            "cmdline.insert_name" => Some(CmdlineInsertSource::Name),
            "cmdline.insert_path" => Some(CmdlineInsertSource::Path),
            "cmdline.insert_dir" => Some(CmdlineInsertSource::Directory),
            "cmdline.focus"
            | "cmdline.recall_previous"
            | "cmdline.history_open"
            | "cmdline.run"
            | "cmdline.run_in_terminal" => None,
            _ => return None,
        };
        let (pane, tab) = match self.focus_command_dock() {
            Ok(target) => target,
            Err(error) => return Some(self.dock_failed(&error)),
        };
        if let Some(source) = insert {
            match self.dock_query(Query::CmdlineInsertText { pane, source }) {
                Ok(QueryResult::CmdlineInsertText(text)) => {
                    self.command_dock
                        .drafts
                        .entry(tab)
                        .or_default()
                        .insert(&text);
                    self.dock_edited();
                }
                Ok(_) => return Some(FeedOutcome::Ignored),
                Err(error) => return Some(self.dock_failed(&error)),
            }
        }
        match id {
            "cmdline.run" => return Some(self.submit_dock(false)),
            "cmdline.run_in_terminal" => return Some(self.submit_dock(true)),
            "cmdline.history_open" => {
                if let Err(error) = self.load_dock_history(pane, tab, true) {
                    return Some(self.dock_failed(&error));
                }
            }
            "cmdline.recall_previous" => {
                if let Err(error) = self.walk_dock_history(pane, tab, true) {
                    return Some(self.dock_failed(&error));
                }
            }
            _ => {}
        }
        Some(self.record_outcome(FeedOutcome::Executed { id: id.into() }))
    }

    /// Total Commander typing: focus the command line with `character` typed.
    pub(super) fn type_into_command_dock(&mut self, character: char) -> FeedOutcome {
        let (_, tab) = match self.focus_command_dock() {
            Ok(target) => target,
            Err(error) => return self.dock_failed(&error),
        };
        self.command_dock
            .drafts
            .entry(tab)
            .or_default()
            .insert(&character.to_string());
        self.dock_edited();
        self.record_outcome(FeedOutcome::Executed {
            id: "cmdline.focus".into(),
        })
    }

    fn dock_failed(&mut self, error: &ApiError) -> FeedOutcome {
        self.record_outcome(FeedOutcome::Failed {
            message: format_actionable_api_error(error),
        })
    }

    fn dock_edited(&mut self) {
        self.command_dock.confirmation = None;
        self.command_dock.history = None;
        self.command_dock.completion = None;
        self.last_error = None;
    }

    fn return_from_command_dock(&mut self) {
        self.command_dock.target = None;
        self.dock_edited();
        self.mode = UiMode::Normal;
    }

    pub(super) fn handle_dock_key(&mut self, key: KeyEvent) -> FeedOutcome {
        let Some((pane, tab)) = self.command_dock.target else {
            return FeedOutcome::Ignored;
        };
        if key.kind != KeyEventKind::Press {
            return FeedOutcome::Ignored;
        }
        if self
            .command_dock
            .history
            .as_ref()
            .is_some_and(|history| history.choosing)
        {
            return self.handle_dock_history_key(tab, key);
        }
        let result = match (key.code, key.modifiers) {
            (KeyCode::Esc, KeyModifiers::NONE) | (KeyCode::Char('o'), KeyModifiers::CONTROL) => {
                self.return_from_command_dock();
                return FeedOutcome::Ignored;
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                let interactive = self
                    .command_dock
                    .confirmation
                    .as_ref()
                    .is_some_and(|confirm| confirm.interactive);
                return self.submit_dock(interactive);
            }
            (KeyCode::Enter, KeyModifiers::SHIFT) => return self.submit_dock(true),
            (KeyCode::Up, KeyModifiers::NONE) | (KeyCode::Char('e'), KeyModifiers::CONTROL) => {
                self.walk_dock_history(pane, tab, true)
            }
            (KeyCode::Down, KeyModifiers::NONE) | (KeyCode::Char('x'), KeyModifiers::CONTROL) => {
                self.walk_dock_history(pane, tab, false)
            }
            (KeyCode::F(3), KeyModifiers::NONE) if self.dock_draft_is_empty(tab) => {
                return match self.dock_state(pane, tab) {
                    Ok(state) => {
                        if let Some(summary) = state.current_run {
                            self.show_dock_output(summary.run);
                        }
                        FeedOutcome::Ignored
                    }
                    Err(error) => self.dock_failed(&error),
                };
            }
            (KeyCode::Tab, KeyModifiers::NONE) => self.complete_dock(pane, tab),
            (KeyCode::Enter, KeyModifiers::CONTROL) => {
                return self
                    .dock_command("cmdline.insert_name")
                    .unwrap_or(FeedOutcome::Ignored)
            }
            (KeyCode::Enter, modifiers)
                if modifiers == KeyModifiers::CONTROL | KeyModifiers::SHIFT =>
            {
                return self
                    .dock_command("cmdline.insert_path")
                    .unwrap_or(FeedOutcome::Ignored)
            }
            _ => {
                if let Some(id) = self.dock_editor_binding(key) {
                    return self.dock_command(&id).unwrap_or(FeedOutcome::Ignored);
                }
                let draft = self.command_dock.drafts.entry(tab).or_default();
                let caret = draft.caret;
                if draft.edit(key) {
                    self.dock_edited();
                } else if draft.caret != caret {
                    self.command_dock.completion = None;
                }
                Ok(())
            }
        };
        match result {
            Ok(()) => FeedOutcome::Ignored,
            Err(error) => self.dock_failed(&error),
        }
    }

    fn dock_editor_binding(&self, key: KeyEvent) -> Option<String> {
        if matches!(key.code, KeyCode::Char(ch) if is_text_input(key.modifiers, ch)) {
            return None;
        }
        let chord = crate::chord::chord_from_key(key)?;
        self.shell
            .with_workspace(|_, _, keymap| match keymap.resolver().feed(chord) {
                quickthorn_core::Resolution::Command { id, .. }
                    if matches!(
                        id.as_str(),
                        "cmdline.history_open"
                            | "cmdline.insert_dir"
                            | "cmdline.insert_name"
                            | "cmdline.insert_path"
                            | "cmdline.recall_previous"
                    ) =>
                {
                    Some(id)
                }
                _ => None,
            })
    }

    fn dock_draft_is_empty(&self, tab: TabId) -> bool {
        self.command_dock
            .drafts
            .get(&tab)
            .is_none_or(|draft| draft.text.is_empty())
    }

    fn load_dock_history(
        &mut self,
        pane: PaneSide,
        tab: TabId,
        choosing: bool,
    ) -> Result<(), ApiError> {
        let QueryResult::CmdlineHistory(history) = self.dock_query(Query::CmdlineHistory {
            pane,
            prefix: None,
            limit: if choosing {
                quickthorn_api::MAX_CMDLINE_HISTORY_ENTRIES
            } else {
                50
            },
        })?
        else {
            return Ok(());
        };
        self.dock_edited();
        self.command_dock.history = Some(History {
            choosing,
            original: self.command_dock.drafts.entry(tab).or_default().clone(),
            index: usize::from(choosing && !history.entries.is_empty()),
            lines: history
                .entries
                .into_iter()
                .map(|entry| entry.line)
                .collect(),
        });
        Ok(())
    }

    fn handle_dock_history_key(&mut self, tab: TabId, key: KeyEvent) -> FeedOutcome {
        let Some(history) = self.command_dock.history.as_mut() else {
            return FeedOutcome::Ignored;
        };
        match (key.code, key.modifiers) {
            (KeyCode::Esc, KeyModifiers::NONE) => self.dock_edited(),
            (KeyCode::Char('o'), KeyModifiers::CONTROL) => self.return_from_command_dock(),
            (KeyCode::Up, KeyModifiers::NONE) if history.index > 1 => history.index -= 1,
            (KeyCode::Down, KeyModifiers::NONE) if history.index < history.lines.len() => {
                history.index += 1
            }
            (KeyCode::Enter, KeyModifiers::NONE) => {
                if let Some(line) = history
                    .index
                    .checked_sub(1)
                    .and_then(|row| history.lines.get(row))
                {
                    self.command_dock
                        .drafts
                        .entry(tab)
                        .or_default()
                        .replace(line.clone());
                }
                self.dock_edited();
            }
            _ => {}
        }
        FeedOutcome::Ignored
    }

    pub(super) fn draw_dock_history(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: &TuiTheme,
    ) -> bool {
        let Some(history) = self
            .command_dock
            .history
            .as_ref()
            .filter(|history| history.choosing)
        else {
            return false;
        };
        if self.mode != UiMode::CommandDock {
            return false;
        }
        let rows = usize::from(area.height.saturating_sub(2));
        let selected = history.index.saturating_sub(1);
        let start = selected.saturating_sub(rows.saturating_sub(1));
        let mut lines = vec![Line::styled("Command History", theme.active_border)];
        if history.lines.is_empty() && rows > 0 {
            lines.push(Line::styled("No recent commands", theme.muted));
        }
        lines.extend(history.lines.iter().enumerate().skip(start).take(rows).map(
            |(index, line)| {
                let (marker, style) = if index == selected {
                    ("> ", theme.cursor)
                } else {
                    ("  ", theme.primary)
                };
                Line::styled(format!("{marker}{}", presentation::escape(line)), style)
            },
        ));
        if area.height > 0 {
            frame.render_widget(
                Paragraph::new(lines),
                Rect::new(area.x, area.y, area.width, area.height - 1),
            );
            frame.render_widget(
                Paragraph::new("Esc  Cancel   Enter  Recall   Up/Down  Select").style(theme.muted),
                Rect::new(area.x, area.bottom() - 1, area.width, 1),
            );
        }
        true
    }

    fn walk_dock_history(
        &mut self,
        pane: PaneSide,
        tab: TabId,
        older: bool,
    ) -> Result<(), ApiError> {
        self.command_dock.completion = None;
        if self.command_dock.history.is_none() {
            if !older {
                return Ok(());
            }
            self.load_dock_history(pane, tab, false)?;
        }
        let Some(history) = self.command_dock.history.as_mut() else {
            return Ok(());
        };
        history.index = if older {
            (history.index + 1).min(history.lines.len())
        } else {
            history.index.saturating_sub(1)
        };
        let draft = self.command_dock.drafts.entry(tab).or_default();
        if history.index == 0 {
            *draft = history.original.clone();
        } else {
            draft.replace(history.lines[history.index - 1].clone());
        }
        self.command_dock.confirmation = None;
        self.last_error = None;
        Ok(())
    }

    fn complete_dock(&mut self, pane: PaneSide, tab: TabId) -> Result<(), ApiError> {
        if self.command_dock.completion.is_none() {
            let Some(draft) = self.command_dock.drafts.get(&tab) else {
                return Ok(());
            };
            let QueryResult::CmdlineCompletion(completion) =
                self.dock_query(Query::CmdlineCompletion {
                    pane,
                    line: draft.text.clone(),
                    caret: draft.caret as u32,
                })?
            else {
                return Ok(());
            };
            let range = completion.replace_start as usize..completion.replace_end as usize;
            if completion.candidates.is_empty() || draft.text.get(range.clone()).is_none() {
                return Ok(());
            }
            self.dock_edited();
            self.command_dock.completion = Some(Completion {
                range,
                candidates: completion.candidates,
                next: 0,
            });
        }
        if let Some(cycle) = &mut self.command_dock.completion {
            let draft = self.command_dock.drafts.entry(tab).or_default();
            let text = &cycle.candidates[cycle.next].text;
            draft.text.replace_range(cycle.range.clone(), text);
            draft.caret = cycle.range.start + text.len();
            cycle.range.end = draft.caret;
            cycle.next = (cycle.next + 1) % cycle.candidates.len();
        }
        Ok(())
    }

    fn show_dock_output(&mut self, run: CmdlineRunId) {
        if self
            .command_dock
            .output
            .as_ref()
            .is_none_or(|output| output.run != run)
        {
            self.command_dock.output = Some(Output::new(run));
        }
        self.mode = UiMode::CommandOutput;
        self.refresh_dock_output();
    }

    fn submit_dock(&mut self, interactive: bool) -> FeedOutcome {
        let Some((pane, tab)) = self.command_dock.target else {
            return FeedOutcome::Ignored;
        };
        let state = match self.dock_state(pane, tab) {
            Ok(state) => state,
            Err(error) => return self.dock_failed(&error),
        };
        let line = self
            .command_dock
            .drafts
            .get(&tab)
            .map_or_else(String::new, |d| d.text.clone());
        self.command_dock.completion = None;
        let confirmed = self
            .command_dock
            .confirmation
            .take()
            .is_some_and(|confirm| {
                confirm.interactive == interactive && confirm.folder == state.folder_display
            });
        let (id, command) = if interactive {
            (
                "cmdline.run_in_terminal",
                Command::CmdlineRunInTerminal {
                    pane,
                    line,
                    confirmed,
                },
            )
        } else {
            (
                "cmdline.run",
                Command::CmdlineSubmit {
                    pane,
                    line,
                    confirmed,
                },
            )
        };
        match self.shell.dispatch_command(command) {
            Ok(Some(QueryResult::CmdlineSubmitted(CmdlineSubmitOutcome::Empty))) => {
                return FeedOutcome::Ignored;
            }
            Ok(Some(QueryResult::CmdlineSubmitted(CmdlineSubmitOutcome::RunStarted { run }))) => {
                self.command_dock.drafts.remove(&tab);
                self.dock_edited();
                self.show_dock_output(run);
            }
            Ok(Some(QueryResult::CmdlineSubmitted(CmdlineSubmitOutcome::PaletteHandoff {
                query,
            }))) => {
                if let Err(error) = self.open_palette() {
                    return self.dock_failed(&error);
                }
                self.command_dock.drafts.remove(&tab);
                self.dock_edited();
                self.command_dock.target = None;
                return self.refresh_palette_filter(query);
            }
            Ok(Some(QueryResult::CmdlineSubmitted(CmdlineSubmitOutcome::Navigated { .. })))
            | Ok(Some(QueryResult::CmdlineTerminal(
                quickthorn_api::CmdlineTerminalOutcome::CommandPassed,
            ))) => {
                self.command_dock.drafts.remove(&tab);
                self.return_from_command_dock();
                if interactive {
                    let _ = self.dispatch_execute("nav.refresh", serde_json::Value::Null);
                }
            }
            Err(ApiError {
                kind: ApiErrorKind::CmdlineConfirmationRequired { pattern },
                ..
            }) => {
                self.command_dock.confirmation = Some(Confirmation {
                    interactive,
                    folder: state.folder_display,
                    pattern,
                });
                self.last_error = None;
                return FeedOutcome::NeedsConfirmation { id: id.into() };
            }
            Err(error) => return self.dock_failed(&error),
            _ => return FeedOutcome::Ignored,
        }
        self.record_outcome(FeedOutcome::Executed { id: id.into() })
    }

    pub(super) fn dock_output_event(&self, run: CmdlineRunId, generation: u64) -> bool {
        self.mode == UiMode::CommandOutput
            && self
                .command_dock
                .output
                .as_ref()
                .is_some_and(|output| output.run == run && generation > output.generation())
    }

    pub(super) fn refresh_dock_output(&mut self) {
        let Some(output) = self.command_dock.output.as_ref() else {
            return;
        };
        let run = output.run;
        let rows = u32::from(self.palette_size.get().1.saturating_sub(OUTPUT_CHROME_ROWS))
            .min(quickthorn_api::MAX_CMDLINE_OUTPUT_LINES);
        let result = (|| {
            let QueryResult::CmdlineRuns(runs) = self.dock_query(Query::CmdlineRuns)? else {
                return Err(api_internal("Expected Command Dock runs".into()));
            };
            let summary = runs.runs.into_iter().find(|summary| summary.run == run);
            let meta = self.dock_output_window(run, 0, 0)?;
            let tail = meta.first_retained_offset + u64::from(meta.total.saturating_sub(rows));
            let offset = output
                .offset
                .unwrap_or(tail)
                .clamp(meta.first_retained_offset, tail);
            let window = self.dock_output_window(run, offset, rows)?;
            Ok::<_, ApiError>((summary, window))
        })();
        if let Some(output) = &mut self.command_dock.output {
            output.rows = rows;
            match result {
                Ok((summary, window)) => {
                    output.offset = output.offset.map(|_| window.offset);
                    output.summary = summary;
                    output.window = Some(window);
                    output.error = None;
                }
                Err(error) => output.error = Some(format_actionable_api_error(&error)),
            }
        }
    }

    fn dock_output_window(
        &self,
        run: CmdlineRunId,
        offset: u64,
        limit: u32,
    ) -> Result<CmdlineOutputWindow, ApiError> {
        match self.dock_query(Query::CmdlineOutputWindow { run, offset, limit })? {
            QueryResult::CmdlineOutputWindow(window) => Ok(window),
            _ => Err(api_internal("Expected a Command Dock output window".into())),
        }
    }

    pub(super) fn handle_dock_output_key(&mut self, key: KeyEvent) -> FeedOutcome {
        let stop = matches!(
            (key.code, key.modifiers),
            (KeyCode::F(8), KeyModifiers::NONE) | (KeyCode::Char('c'), KeyModifiers::CONTROL)
        );
        if key.kind != KeyEventKind::Press || (!stop && !key.modifiers.is_empty()) {
            return FeedOutcome::Ignored;
        }
        let Some(output) = &mut self.command_dock.output else {
            return FeedOutcome::Ignored;
        };
        let run = output.run;
        if key.code == KeyCode::Esc {
            self.return_from_command_dock();
            return FeedOutcome::Ignored;
        }
        if stop
            && output
                .summary
                .as_ref()
                .is_some_and(|summary| summary.state == CmdlineRunState::Running)
        {
            match self.shell.dispatch_command(Command::CmdlineStop { run }) {
                Ok(_) => {
                    return FeedOutcome::Executed {
                        id: "cmdline.stop".into(),
                    }
                }
                Err(error) => {
                    if let Some(output) = &mut self.command_dock.output {
                        output.error = Some(format_actionable_api_error(&error));
                    }
                    return self.dock_failed(&error);
                }
            }
        }
        let step = (usize::from(self.palette_size.get().0) / 2).max(1);
        match key.code {
            KeyCode::Left => {
                output.left = output.left.saturating_sub(step);
                return FeedOutcome::Ignored;
            }
            KeyCode::Right => {
                output.left = output.left.saturating_add(step).min(output.max_pan());
                return FeedOutcome::Ignored;
            }
            _ => {}
        }
        let Some(window) = &output.window else {
            return FeedOutcome::Ignored;
        };
        let offset = window.offset;
        output.left = 0;
        let page = u64::from(output.rows.max(1));
        let next = match key.code {
            KeyCode::Up => Some(offset.saturating_sub(1)),
            KeyCode::Down => Some(offset.saturating_add(1)),
            KeyCode::PageUp => Some(offset.saturating_sub(page)),
            KeyCode::PageDown => Some(offset.saturating_add(page)),
            KeyCode::Home => Some(window.first_retained_offset),
            KeyCode::End => None,
            _ => return FeedOutcome::Ignored,
        };
        let tail =
            window.first_retained_offset + u64::from(window.total.saturating_sub(output.rows));
        output.offset = next.filter(|offset| *offset < tail);
        self.refresh_dock_output();
        FeedOutcome::Ignored
    }

    pub(super) fn dock_footer(&self, theme: &TuiTheme) -> (String, Style) {
        if let Some(error) = &self.last_error {
            return (
                format!("Esc  Pane   |   {}", presentation::escape(error)),
                theme.failure,
            );
        }
        if self.command_dock.confirmation.is_some() {
            return (
                "Enter  Confirm   Esc  Pane   Runs outside Quickthorn Undo".into(),
                theme.warning,
            );
        }
        let mut actions = "Esc  Pane".to_string();
        if let Some((pane, tab)) = self.command_dock.target {
            if self.dock_draft_is_empty(tab) {
                if let Some(run) = self
                    .dock_state(pane, tab)
                    .ok()
                    .and_then(|state| state.current_run)
                {
                    actions.push_str(&format!("   F3  Output ({})", run_label(&run.state)));
                }
            }
        }
        actions.push_str("   Enter  Run   Shift+Enter  Attach   Tab  Complete   Up/Down  Recall");
        (actions, theme.muted)
    }

    pub(super) fn draw_command_dock(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: &TuiTheme,
        pane: PaneSide,
        tab: TabId,
    ) {
        let focused = self.mode == UiMode::CommandDock;
        let (prompt, chip) = match self.dock_state(pane, tab) {
            Ok(state) => {
                let mut chip = mode_chip(&state);
                if !focused {
                    if let Some(run) = &state.current_run {
                        let label = run_label(&run.state);
                        if run.state == CmdlineRunState::Running {
                            chip.push_str(&format!(" | {label}"));
                        } else {
                            chip.push_str(&format!(" | Last capture: {label}"));
                        }
                    }
                }
                (native_folder(&state.folder_display, state.is_local), chip)
            }
            Err(_) => (String::new(), "No folder".to_string()),
        };
        let (chip, chip_style) = if let Some(confirm) = &self.command_dock.confirmation {
            (format!("Confirm {}", confirm.pattern), theme.warning)
        } else {
            (
                chip,
                if focused {
                    theme.active_border
                } else {
                    theme.muted
                },
            )
        };
        let width = usize::from(area.width);
        let chip_width =
            presentation::width(&chip).min(if focused { width / 3 } else { width / 2 });
        let prompt = clip_folder(&prompt, (width - chip_width) / 3);
        let prompt_width = presentation::width(&prompt);
        let editor_x = area.x.saturating_add((prompt_width + 2).min(width) as u16);
        let chip_x = area.right().saturating_sub(chip_width as u16);
        let editor_width = chip_x.saturating_sub(editor_x.saturating_add(1));
        let prompt_style = if focused {
            theme.active_border
        } else {
            theme.muted
        };
        frame.render_widget(
            Paragraph::new(format!("{prompt}> ")).style(prompt_style),
            Rect::new(area.x, area.y, (prompt_width + 2).min(width) as u16, 1),
        );
        frame.render_widget(
            Paragraph::new(presentation::escape(&chip)).style(chip_style),
            Rect::new(chip_x, area.y, chip_width as u16, 1),
        );
        if editor_width == 0 {
            return;
        }
        let draft = self.command_dock.drafts.get(&tab);
        let text = draft.map_or("", |draft| draft.text.as_str());
        let caret = draft.map_or(0, |draft| {
            presentation::width(&presentation::escape(&draft.text[..draft.caret]))
        });
        let pan = if focused {
            caret.saturating_sub(usize::from(editor_width) - 1)
        } else {
            0
        };
        frame.render_widget(
            Paragraph::new(presentation::pan(text, pan)).style(theme.primary),
            Rect::new(editor_x, area.y, editor_width, 1),
        );
        if focused {
            frame.set_cursor_position((editor_x + (caret - pan) as u16, area.y));
        }
    }

    pub(super) fn draw_dock_output(&mut self, frame: &mut Frame, area: Rect, theme: &TuiTheme) {
        let rows = u32::from(area.height.saturating_sub(OUTPUT_CHROME_ROWS))
            .min(quickthorn_api::MAX_CMDLINE_OUTPUT_LINES);
        if self
            .command_dock
            .output
            .as_ref()
            .is_some_and(|output| output.rows != rows)
        {
            self.refresh_dock_output();
        }
        let Some(output) = &self.command_dock.output else {
            return;
        };
        let running = output
            .summary
            .as_ref()
            .is_some_and(|summary| summary.state == CmdlineRunState::Running);
        let header = output.summary.as_ref().map_or_else(
            || "Command Output".to_string(),
            |summary| format!("Command Output  |  {}", run_label(&summary.state)),
        );
        let detail = output
            .summary
            .as_ref()
            .map_or("", |summary| summary.line.as_str());
        let failure = output
            .summary
            .as_ref()
            .and_then(|summary| match &summary.state {
                CmdlineRunState::FailedToStart { error } => {
                    Some(format_actionable_api_error(error))
                }
                _ => None,
            });
        let notice = output
            .error
            .as_deref()
            .or(failure.as_deref())
            .unwrap_or_else(|| {
                if output
                    .window
                    .as_ref()
                    .is_some_and(|window| window.dropped_earlier)
                {
                    "Earlier output was discarded"
                } else {
                    ""
                }
            });
        let failed = output.summary.as_ref().is_some_and(|summary| {
            !matches!(
                summary.state,
                CmdlineRunState::Running
                    | CmdlineRunState::Exited { code: 0 }
                    | CmdlineRunState::Stopped
            )
        });
        let state_style = if failed { theme.failure } else { theme.state };
        let cwd = output.summary.as_ref().map_or_else(String::new, |summary| {
            clip_folder(
                &native_folder(summary.cwd.as_ref(), true),
                usize::from(area.width).saturating_sub(5),
            )
        });
        let mut lines = vec![
            Line::styled(header, state_style),
            Line::styled(presentation::escape(detail), theme.muted),
            Line::styled(format!("cwd  {cwd}"), theme.muted),
        ];
        if failure.is_some() {
            lines.extend(
                presentation::wrap(notice, usize::from(area.width))
                    .into_iter()
                    .map(|line| Line::styled(line, theme.failure)),
            );
        } else {
            lines.push(Line::styled(presentation::escape(notice), theme.warning));
        }
        if let Some(window) = &output.window {
            lines.extend(window.lines.iter().map(|line| {
                let style = if line.stream == CmdlineOutputStream::Stderr {
                    theme.failure
                } else {
                    theme.primary
                };
                let text = if output.left == 0 {
                    presentation::escape(&line.text)
                } else {
                    presentation::pan(&line.text, output.left)
                };
                Line::styled(text, style)
            }));
        }
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1)),
        );
        let actions = if running {
            "Esc  Pane   Ctrl+C/F8  Stop   Up/Down  Scroll   Left/Right  Pan"
        } else {
            "Esc  Pane   Up/Down  Scroll   Left/Right  Pan"
        };
        if area.height > 0 {
            frame.render_widget(
                Paragraph::new(actions).style(theme.muted),
                Rect::new(area.x, area.bottom() - 1, area.width, 1),
            );
        }
    }
}

fn mode_chip(state: &CmdlineDockState) -> String {
    match state.mode {
        Some(CmdlineLineMode::Navigate) => "Navigate".into(),
        Some(CmdlineLineMode::Palette) => "Commands".into(),
        _ if !state.is_local => "No shell here".into(),
        _ => match &state.shell {
            CmdlineShellState::Resolved { program, .. } => Path::new(program)
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or(program)
                .to_string(),
            CmdlineShellState::Unavailable { .. } => "Shell unavailable".into(),
        },
    }
}

fn run_label(state: &CmdlineRunState) -> String {
    match state {
        CmdlineRunState::Running => "Running".to_string(),
        CmdlineRunState::Exited { code } => format!("Exited {code}"),
        CmdlineRunState::Stopped => "Stopped".to_string(),
        CmdlineRunState::FailedToStart { .. } => "Failed to start".to_string(),
    }
}

fn native_folder(path: &str, local: bool) -> String {
    if cfg!(windows) && local {
        if let Some(unc) = path.strip_prefix("/:unc/") {
            return format!(r"\\{}", unc.replace('/', "\\"));
        }
        if let Some(path) = path.strip_prefix('/') {
            let (drive, rest) = path.split_once('/').unwrap_or((path, ""));
            if drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic() {
                return format!(r"{drive}:\{}", rest.replace('/', "\\"));
            }
        }
    }
    path.to_owned()
}

fn clip_folder(path: &str, cells: usize) -> String {
    let suffix = path.rfind(['/', '\\']).map_or("", |index| &path[index..]);
    let suffix = if presentation::width(&presentation::escape(suffix)) + 6 <= cells {
        suffix.to_owned()
    } else {
        presentation::pan(
            path,
            presentation::width(&presentation::escape(path)).saturating_sub(cells / 2),
        )
    };
    presentation::clip(path, cells, &suffix)
}
