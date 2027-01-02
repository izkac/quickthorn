use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{
    Command, Query, QueryResult, SvnChangeRow, SvnChangesPage, SvnServerCheckState,
};
use ratatui::{
    layout::Rect,
    widgets::{Block, Borders, Paragraph},
    Frame,
};

use super::{format_api_error, handle_query, App, FeedOutcome, TuiTheme};

#[derive(Default)]
pub(super) struct SvnView {
    selected: usize,
    painted_jump: Option<(u64, usize)>,
    error: Option<String>,
}

pub(super) fn is_svn_shortcut(event: KeyEvent) -> bool {
    event.code == KeyCode::Char('g') && event.modifiers == KeyModifiers::ALT
}

pub(super) fn is_vcs_quick_actions_shortcut(event: KeyEvent) -> bool {
    event.code == KeyCode::Char('v') && event.modifiers == KeyModifiers::ALT
}

impl App {
    fn svn_settings(&self) -> Option<(bool, bool)> {
        self.shell.with_workspace(|ws, registry, keymap| {
            match handle_query(Some(ws), registry, keymap, Query::SvnSettings).ok()? {
                QueryResult::SvnSettings { installed, enabled } => Some((installed, enabled)),
                _ => None,
            }
        })
    }

    fn svn_command(&self, command: Command) -> Result<(), String> {
        self.shell
            .dispatch_command(command)
            .map(|_| ())
            .map_err(|error| format_api_error(&error))
    }

    pub(super) fn installed_svn_setting(&self) -> Option<bool> {
        let (installed, enabled) = self.svn_settings()?;
        installed.then_some(enabled)
    }

    pub(super) fn toggle_svn_setting(&mut self) {
        let Some(enabled) = self.svn_setting else {
            return;
        };
        match self.svn_command(Command::SetSvnEnabled { enabled: !enabled }) {
            Ok(()) => self.svn_setting = self.installed_svn_setting(),
            Err(error) => {
                if let Some(screen) = self.settings.as_mut() {
                    screen.fail_validation(error);
                }
            }
        }
    }

    pub(super) fn svn_setting_shortcut(&self) -> Option<&'static str> {
        self.svn_setting.map(|enabled| {
            if enabled {
                "Alt+G Disable SVN · Alt+G opens changes in workspace"
            } else {
                "Alt+G Enable SVN integration"
            }
        })
    }

    pub(super) fn vcs_quick_actions_enabled(&self) -> bool {
        self.shell
            .with_workspace(|ws, registry, keymap| {
                match handle_query(Some(ws), registry, keymap, Query::VcsQuickActionsSettings)
                    .ok()?
                {
                    QueryResult::VcsQuickActionsSettings(settings) => Some(settings.enabled),
                    _ => None,
                }
            })
            .unwrap_or(true)
    }

    pub(super) fn toggle_vcs_quick_actions_setting(&mut self) {
        let next = !self.vcs_quick_actions_setting;
        match self.svn_command(Command::SetVcsQuickActionsEnabled { enabled: next }) {
            Ok(()) => {
                self.vcs_quick_actions_setting = next;
                if let Some(screen) = self.settings.as_mut() {
                    screen.set_vcs_quick_actions(next);
                }
            }
            Err(error) => {
                if let Some(screen) = self.settings.as_mut() {
                    screen.fail_validation(error);
                }
            }
        }
    }

    pub(super) fn vcs_quick_actions_shortcut(&self) -> Option<&'static str> {
        Some(if self.vcs_quick_actions_setting {
            "Alt+V Disable Quick VCS actions"
        } else {
            "Alt+V Enable Quick VCS actions"
        })
    }

    pub(super) fn open_svn_view(&mut self) -> bool {
        if !self.svn_settings().is_some_and(|(_, enabled)| enabled) {
            return false;
        }
        match self.svn_command(Command::OpenSvnChanges {
            pane: self.active_side.get(),
        }) {
            Ok(()) => self.svn_view = Some(SvnView::default()),
            Err(error) => self.last_error = Some(error),
        }
        true
    }

    fn svn_page(&self, offset: usize, limit: usize) -> SvnChangesPage {
        self.shell.with_workspace(|ws, registry, keymap| {
            match handle_query(
                Some(ws),
                registry,
                keymap,
                Query::SvnChanges { offset, limit },
            ) {
                Ok(QueryResult::SvnChanges(page)) => page,
                Ok(_) => SvnChangesPage::Unavailable("Missing SVN changes response".into()),
                Err(error) => SvnChangesPage::Unavailable(format_api_error(&error)),
            }
        })
    }

    pub(super) fn handle_svn_key(&mut self, event: KeyEvent) -> FeedOutcome {
        let Some(mut view) = self.svn_view.take() else {
            return FeedOutcome::Ignored;
        };
        match event.code {
            KeyCode::Esc => return FeedOutcome::Ignored,
            KeyCode::Char('r' | 'c') if event.modifiers.is_empty() => {
                view.painted_jump = None;
                let command = if event.code == KeyCode::Char('r') {
                    Command::RefreshSvnChanges
                } else {
                    Command::CheckSvnServer
                };
                view.error = self.svn_command(command).err();
            }
            KeyCode::Enter => {
                if let Some((generation, index)) = view.painted_jump.take() {
                    match self.svn_command(Command::JumpSvnChange { generation, index }) {
                        Ok(()) => return FeedOutcome::Ignored,
                        Err(error) => view.error = Some(error),
                    }
                }
            }
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                if let SvnChangesPage::Ready { total, .. } = self.svn_page(0, 0) {
                    let page_size = self.svn_page_size();
                    let next = match event.code {
                        KeyCode::Up => view.selected.saturating_sub(1),
                        KeyCode::Down => view.selected.saturating_add(1),
                        KeyCode::PageUp => view.selected.saturating_sub(page_size),
                        KeyCode::PageDown => view.selected.saturating_add(page_size),
                        _ => view.selected,
                    }
                    .min(total.saturating_sub(1));
                    if next != view.selected {
                        view.selected = next;
                        view.painted_jump = None;
                    }
                }
            }
            _ => {}
        }
        self.svn_view = Some(view);
        FeedOutcome::Ignored
    }

    fn svn_page_size(&self) -> usize {
        // Borders, the status lines above the rows, and the shortcut footer.
        usize::from(self.palette_size.get().1.saturating_sub(10)).clamp(1, 250)
    }

    pub(super) fn draw_svn_view(&mut self, frame: &mut Frame, area: Rect, theme: &TuiTheme) {
        let page_size = self.svn_page_size();
        let Some(view) = self.svn_view.as_ref() else {
            return;
        };
        let mut selected = view.selected;
        let mut offset = selected / page_size * page_size;
        let mut page = self.svn_page(offset, page_size);
        if let SvnChangesPage::Ready {
            total,
            refreshing: false,
            ..
        } = &page
        {
            selected = selected.min(total.saturating_sub(1));
            let last_offset = selected / page_size * page_size;
            if last_offset != offset {
                offset = last_offset;
                page = self.svn_page(offset, page_size);
            }
        }

        let block = Block::default()
            .borders(Borders::ALL)
            .title("SVN Changes")
            .style(theme.surface);
        let mut body = block.inner(area);
        frame.render_widget(block, area);
        let footer = Rect::new(
            body.x,
            body.bottom().saturating_sub(1),
            body.width,
            body.height.min(1),
        );
        body.height = body.height.saturating_sub(1);
        let Some(view) = self.svn_view.as_mut() else {
            return;
        };
        view.selected = selected;
        view.painted_jump = None;
        let lines = match page {
            SvnChangesPage::Pending => vec!["Scanning working copy...".into()],
            SvnChangesPage::Disabled => vec!["SVN integration is disabled.".into()],
            SvnChangesPage::Closed => vec!["No working copy selected.".into()],
            SvnChangesPage::Unavailable(error) => vec![format!("SVN status unavailable. {error}")],
            SvnChangesPage::Ready {
                working_copy_root,
                repository_url,
                revision_range: [low, high],
                generation,
                total,
                rows,
                refreshing,
                error,
                partial,
                server_check,
                previous_server_check_at,
            } => {
                let mut lines = vec![
                    format!("Working copy: {}", working_copy_root.escape_debug()),
                    format!("Repository: {}", repository_url.escape_debug()),
                    format!("Revisions {low}–{high} · {total} changes"),
                    server_status(&server_check),
                ];
                if let Some(checked_at) = previous_server_check_at {
                    lines.push(format!(
                        "Last successful server check: {}",
                        check_time(checked_at)
                    ));
                }
                if partial {
                    lines.push("Partial coverage. Some paths could not be checked.".into());
                }
                let local_refresh = refreshing && server_check != SvnServerCheckState::Running;
                if local_refresh {
                    lines.push("Refreshing. Showing the previous scan.".into());
                }
                if let Some(error) = &error {
                    lines.push(format!(
                        "Refresh failed. Showing the previous scan. {error}"
                    ));
                }
                if total == 0 {
                    lines.push(if local_refresh || error.is_some() {
                        "The previous scan found no changes.".into()
                    } else {
                        "Working copy is clean.".into()
                    });
                }
                for (index, row) in rows.iter().enumerate() {
                    let is_selected = offset + index == selected;
                    // A clipped or inactive row must never supply an Enter target.
                    if is_selected
                        && generation != 0
                        && !refreshing
                        && error.is_none()
                        && row.can_jump
                        && body.width > 6
                        && lines.len() < usize::from(body.height)
                    {
                        view.painted_jump = Some((generation, selected));
                    }
                    lines.push(format_row(row, is_selected));
                }
                lines
            }
        };
        frame.render_widget(Paragraph::new(lines.join("\n")).style(theme.surface), body);
        let hints = view.error.as_deref().unwrap_or(
            "Content / Properties · PgUp/PgDn Page · Enter Jump · R Refresh · C Check server · Esc Close",
        );
        frame.render_widget(Paragraph::new(hints).style(theme.surface), footer);
    }
}

fn marker(state: &str) -> &str {
    match state {
        "none" | "normal" => " ",
        "modified" => "M",
        "added" => "A",
        "deleted" => "D",
        "replaced" => "R",
        "conflicted" => "C",
        "missing" | "incomplete" => "!",
        "unversioned" => "?",
        "obstructed" => "~",
        "external" => "X",
        "ignored" => "I",
        other => other,
    }
}

fn format_row(row: &SvnChangeRow, selected: bool) -> String {
    let cursor = if selected { ">" } else { " " };
    let content = marker(&row.content);
    let mut line = format!(
        "{cursor} {content} {} {}",
        marker(&row.properties),
        row.path.escape_debug()
    );
    if row.external && row.content != "external" {
        line.push_str(" · X");
    }
    if row.tree_conflicted {
        line.push_str(" · tree conflict");
    }
    if row.switched {
        line.push_str(" · switched");
    }
    if row.local_lock {
        line.push_str(" · K");
    }
    if row.out_of_date == Some(true) {
        line.push_str(" · *");
    }
    if let Some(owner) = &row.server_lock_owner {
        line.push_str(&format!(" · Lock owner: {}", owner.escape_debug()));
    }
    if let Some(root) = &row.external_root {
        line.push_str(&format!(" · External root: {}", root.escape_debug()));
    }
    line
}

fn check_time(checked_at: u64) -> String {
    let time = crate::presentation::time_of_day((checked_at % 86_400) as i64, true);
    format!("{time} UTC")
}

fn server_status(state: &SvnServerCheckState) -> String {
    match state {
        SvnServerCheckState::NotRun => "Server: not checked".into(),
        SvnServerCheckState::Running => "Checking server...".into(),
        SvnServerCheckState::Done { checked_at } => {
            format!("Server checked at {}", check_time(*checked_at))
        }
        SvnServerCheckState::AuthenticationFailed(error) => {
            format!("Server authentication failed. {error}")
        }
        SvnServerCheckState::MissingExecutable(error) | SvnServerCheckState::Failed(error) => {
            format!("Server check failed. {error}")
        }
    }
}
