//! Bounded report, plan review, and restore screens for Managed Folders.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use quickthorn_api::{
    ManagedFolderGroup as Group, ManagedFolderReport, ManagedIntakeAction, ManagedIntakeChoice,
    ManagedIntakeReport, ManagedMutation, ManagedPin, ManagedPlanWindow, ManagedQuarantineWindow,
    ManagedReportWindow, ManagedScanReport, ManagedScanRequest, ManagedSize, ManagedVerdict, Query,
    QueryResult,
};
use ratatui::{layout::Rect, style::Style, widgets::Paragraph, Frame};
use serde_json::{json, Value};

use crate::{presentation, theme::TuiTheme};

const PAGE_SIZE: usize = 25;
pub(crate) const GROUPS: [(Group, &str); 5] = [
    (Group::Reclaimable, "Reclaimable"),
    (Group::Active, "Active"),
    (Group::Blocked, "Blocked"),
    (Group::Worktrees, "Worktrees"),
    (Group::Caches, "Caches"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Page {
    #[default]
    Report,
    Plan,
    Quarantine,
    Scan,
}

enum Window {
    Report(ManagedReportWindow),
    Plan(ManagedPlanWindow),
    Quarantine(ManagedQuarantineWindow),
    Scan(ManagedScanReport),
}

pub(super) enum Action {
    Stay,
    Close,
    Operations,
    Execute(&'static str, Value),
    Intake(Vec<ManagedIntakeChoice>),
}

pub(super) struct ManagedFolders {
    page: Page,
    window: Option<Window>,
    group: usize,
    offset: usize,
    selected: usize,
    details_offset: usize,
    refresh: bool,
    loading: bool,
    reviewing: Option<String>,
    rendered_review: Option<String>,
    waiting_for_operation: bool,
    error: Option<String>,
    notice: Option<String>,
    outcome_details: Vec<String>,
    scan_root: String,
    scan_actions: Vec<ManagedIntakeAction>,
}

impl ManagedFolders {
    pub(super) fn with_scan_root(scan_root: String) -> Self {
        Self {
            page: Page::Report,
            window: None,
            group: 0,
            offset: 0,
            selected: 0,
            details_offset: 0,
            refresh: false,
            loading: true,
            reviewing: None,
            rendered_review: None,
            waiting_for_operation: true,
            error: None,
            notice: None,
            outcome_details: Vec::new(),
            scan_root,
            scan_actions: Vec::new(),
        }
    }

    pub(super) fn query(&mut self) -> Option<Query> {
        if !self.loading {
            return None;
        }
        let refresh = std::mem::take(&mut self.refresh);
        let offset = self.offset;
        let limit = PAGE_SIZE;
        Some(match self.page {
            Page::Report => Query::ManagedReportWindow {
                group: Some(GROUPS[self.group].0),
                view: None,
                offset,
                limit,
                refresh,
            },
            Page::Plan => Query::ManagedPlanWindow { offset, limit },
            Page::Quarantine => Query::ManagedQuarantineWindow {
                offset,
                limit,
                refresh,
            },
            Page::Scan => Query::ManagedScan {
                request: ManagedScanRequest {
                    roots: if self.scan_root.trim().is_empty() {
                        Vec::new()
                    } else {
                        vec![self.scan_root.clone()]
                    },
                    include_scratch: false,
                    max_depth: None,
                    max_entries: None,
                    target_root: None,
                },
            },
        })
    }

    pub(super) fn accept(&mut self, reply: QueryResult) {
        self.window = match reply {
            QueryResult::ManagedReportWindow(window) if !window.pending => {
                Some(Window::Report(window))
            }
            QueryResult::ManagedQuarantineWindow(window) if !window.pending => {
                Some(Window::Quarantine(window))
            }
            QueryResult::ManagedScan(report) => {
                self.scan_actions = report
                    .candidates
                    .iter()
                    .map(|c| c.recommended_action)
                    .collect();
                Some(Window::Scan(report))
            }
            QueryResult::ManagedPlanWindow(window @ ManagedPlanWindow::Ready { .. }) => {
                if let ManagedPlanWindow::Ready { plan_id, .. } = &window {
                    if self.reviewing.as_ref().is_some_and(|id| id != plan_id) {
                        self.fail("The plan changed. Go back and review a new plan.".into());
                        return;
                    }
                    self.reviewing = Some(plan_id.clone());
                }
                Some(Window::Plan(window))
            }
            QueryResult::ManagedPlanWindow(ManagedPlanWindow::Failed { error }) => {
                self.fail(super::format_actionable_api_error(&error));
                return;
            }
            QueryResult::ManagedPlanWindow(ManagedPlanWindow::Idle) => {
                self.fail("This plan is unavailable. Go back and review a new plan.".into());
                return;
            }
            QueryResult::ManagedReportWindow(_)
            | QueryResult::ManagedPlanWindow(ManagedPlanWindow::Pending)
            | QueryResult::ManagedQuarantineWindow(_) => return,
            _ => {
                self.fail("Quickthorn did not return this Managed Folders page.".into());
                return;
            }
        };
        if self.offset > 0 && self.offset >= self.total() {
            self.load(
                self.total().saturating_sub(1) / PAGE_SIZE * PAGE_SIZE,
                0,
                false,
            );
            return;
        }
        self.selected = self.selected.min(self.len().saturating_sub(1));
        self.loading = false;
    }

    pub(super) fn fail(&mut self, error: String) {
        self.loading = false;
        self.error = Some(error);
        self.invalidate_review();
    }

    pub(super) fn invalidate_review(&mut self) {
        self.rendered_review = None;
    }

    pub(super) fn operation_error(&mut self, error: String) {
        self.waiting_for_operation = false;
        self.fail(error);
    }

    pub(super) fn waiting_for_operation(&self) -> bool {
        self.waiting_for_operation
    }

    pub(super) fn mutation(&mut self, mutation: ManagedMutation) {
        self.waiting_for_operation = matches!(mutation, ManagedMutation::Pending);
        match mutation {
            ManagedMutation::Idle | ManagedMutation::Pending => {}
            ManagedMutation::Applied {
                quarantined_count,
                quarantined_bytes,
                skipped_count,
                skips,
                not_attempted,
                stop_reason,
                ..
            } => {
                self.select_page(Page::Report);
                self.notice = Some(format!(
                    "Set aside {quarantined_count} · {} · Skipped {skipped_count} · Not attempted {not_attempted}",
                    super::format_bytes(quarantined_bytes),
                ));
                self.outcome_details
                    .extend(skips.into_iter().map(|skip| match skip.outcome {
                        quickthorn_api::ManagedApplyOutcome::Skipped { reasons } => {
                            format!("{} · {}", native_path(&skip.path), reasons.join(" · "))
                        }
                        quickthorn_api::ManagedApplyOutcome::Failed { failure } => {
                            format!("{} · {}", native_path(&skip.path), failure.reason)
                        }
                        quickthorn_api::ManagedApplyOutcome::Quarantined { .. } => {
                            native_path(&skip.path)
                        }
                    }));
                self.error = stop_reason;
            }
            ManagedMutation::Restored { report, .. } => {
                self.notice = Some(format!(
                    "Restored {}",
                    native_path(&report.restored.to_string_lossy())
                ));
                self.load(self.offset, self.selected, false);
                self.error = report.warning;
            }
            ManagedMutation::Failed { error } => {
                self.fail(super::format_actionable_api_error(&error));
            }
        }
    }

    pub(super) fn executed(&mut self, id: &str) {
        self.error = None;
        self.notice = None;
        self.outcome_details.clear();
        match id {
            "managed.plan" => self.select_page(Page::Plan),
            "managed.apply" | "managed.restore" => self.waiting_for_operation = true,
            "managed.pin" | "managed.unpin" => {
                self.load(self.offset, self.selected, false);
                self.notice = Some(
                    if id == "managed.pin" {
                        "Folder pinned"
                    } else {
                        "Folder released"
                    }
                    .into(),
                );
            }
            _ => {}
        }
    }

    pub(super) fn intake_completed(&mut self, report: ManagedIntakeReport) {
        let moved = report
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    quickthorn_api::ManagedIntakeItemStatus::Moved
                        | quickthorn_api::ManagedIntakeItemStatus::MovedAndLinked
                )
            })
            .count();
        let watched = report
            .items
            .iter()
            .filter(|item| item.status == quickthorn_api::ManagedIntakeItemStatus::WatchedInPlace)
            .count();
        let failed: Vec<_> = report
            .items
            .iter()
            .filter(|item| item.status == quickthorn_api::ManagedIntakeItemStatus::Failed)
            .collect();
        if !failed.is_empty() {
            self.notice = None;
            self.error = Some(format!(
                "Scan & Move: {} failed · moved {moved} ({}) · watched {watched}",
                failed.len(),
                super::format_bytes(report.moved_bytes),
            ));
            self.outcome_details = failed
                .into_iter()
                .map(|item| {
                    format!(
                        "Failed {}: {}",
                        native_path(&item.path),
                        item.reason.as_deref().unwrap_or("Could not move folder"),
                    )
                })
                .collect();
            return;
        }
        self.select_page(Page::Report);
        self.notice = Some(format!(
            "Scan & Move: moved {moved} ({}) · watched {watched}",
            super::format_bytes(report.moved_bytes),
        ));
    }

    pub(super) fn handle_key(&mut self, event: KeyEvent) -> Action {
        use KeyCode::*;
        if event.modifiers == KeyModifiers::CONTROL {
            match event.code {
                Up => self.details_offset = self.details_offset.saturating_sub(1),
                Down => self.details_offset = self.details_offset.saturating_add(1),
                _ => {}
            }
            return Action::Stay;
        }
        if !event.modifiers.is_empty() {
            return Action::Stay;
        }
        if event.code == Esc {
            if self.page == Page::Report || self.waiting_for_operation {
                return Action::Close;
            }
            self.select_page(Page::Report);
            return Action::Stay;
        }
        if event.code == Char('o') {
            return Action::Operations;
        }
        if self.waiting_for_operation {
            return Action::Stay;
        }
        match event.code {
            Left | Right if self.page == Page::Report => {
                self.group = (self.group
                    + if event.code == Left {
                        GROUPS.len() - 1
                    } else {
                        1
                    })
                    % GROUPS.len();
                self.select_page(Page::Report);
            }
            Up | Down | PageUp | PageDown | Home | End if !self.loading => {
                self.move_selection(event.code)
            }
            Char('f') if self.page != Page::Plan => self.load(self.offset, self.selected, true),
            Char('r') if self.page == Page::Report => self.select_page(Page::Quarantine),
            Char('s') if self.page == Page::Report => self.select_page(Page::Scan),
            Char('p') if self.page == Page::Report => {
                return Action::Execute("managed.plan", json!({}))
            }
            Char(' ') | Enter if self.page == Page::Scan => {
                if let Some(action) = self.scan_actions.get_mut(self.selected) {
                    *action = match *action {
                        ManagedIntakeAction::Move => ManagedIntakeAction::MoveAndLink,
                        ManagedIntakeAction::MoveAndLink => ManagedIntakeAction::WatchInPlace,
                        ManagedIntakeAction::WatchInPlace => ManagedIntakeAction::Skip,
                        ManagedIntakeAction::Skip => ManagedIntakeAction::Move,
                    };
                    self.error = None;
                    self.notice = None;
                    self.outcome_details.clear();
                }
            }
            Char('y') if self.page == Page::Scan => {
                if let Some(Window::Scan(report)) = &self.window {
                    let choices: Vec<_> = report
                        .candidates
                        .iter()
                        .zip(&self.scan_actions)
                        .filter(|(_, action)| **action != ManagedIntakeAction::Skip)
                        .map(|(cand, action)| ManagedIntakeChoice {
                            path: cand.path.clone(),
                            kind: cand.kind.clone(),
                            tool: cand.tool.clone(),
                            target_root: cand.target_root.clone(),
                            action: *action,
                        })
                        .collect();
                    if !choices.is_empty() {
                        self.error = None;
                        self.notice = None;
                        self.outcome_details.clear();
                        return Action::Intake(choices);
                    }
                    self.notice = Some(
                        "Choose Move, Move + link, or Watch on at least one folder first.".into(),
                    );
                }
            }
            Char('y') if self.page == Page::Plan && self.error.is_none() => {
                if let Some(Window::Plan(ManagedPlanWindow::Ready {
                    plan_id,
                    quarantine_count,
                    ..
                })) = &self.window
                {
                    if *quarantine_count > 0 && self.rendered_review.as_ref() == Some(plan_id) {
                        return Action::Execute("managed.apply", json!({"planId": plan_id}));
                    }
                }
            }
            Enter | Char('k') if self.page == Page::Report => {
                if let Some(Window::Report(page)) = &self.window {
                    if let Some(row) = page.rows.get(self.selected) {
                        let id = match event.code {
                            Enter => "managed.open",
                            _ if row.folder.pins.contains(&ManagedPin::User) => "managed.unpin",
                            _ => "managed.pin",
                        };
                        return Action::Execute(id, json!({"path": row.folder.path}));
                    }
                }
            }
            Enter if self.page == Page::Quarantine => {
                if let Some(Window::Quarantine(page)) = &self.window {
                    if let Some(row) = page.rows.get(self.selected) {
                        return Action::Execute("managed.restore", json!({"receipt": row.receipt}));
                    }
                }
            }
            _ => {}
        }
        Action::Stay
    }

    fn select_page(&mut self, page: Page) {
        self.page = page;
        self.reviewing = None;
        self.load(0, 0, false);
    }

    fn load(&mut self, offset: usize, selected: usize, refresh: bool) {
        self.window = None;
        self.offset = offset;
        self.selected = selected;
        self.details_offset = 0;
        self.loading = true;
        self.refresh = refresh;
        self.error = None;
        self.invalidate_review();
    }

    fn move_selection(&mut self, key: KeyCode) {
        let total = self.total();
        if total == 0 {
            return;
        }
        let current = self.offset + self.selected;
        let next = match key {
            KeyCode::Up => current.saturating_sub(1),
            KeyCode::Down => current + 1,
            KeyCode::PageUp => current.saturating_sub(PAGE_SIZE),
            KeyCode::PageDown => current + PAGE_SIZE,
            KeyCode::Home => 0,
            KeyCode::End => total - 1,
            _ => current,
        }
        .min(total - 1);
        if next < self.offset || next >= self.offset + self.len() {
            self.load(next / PAGE_SIZE * PAGE_SIZE, next % PAGE_SIZE, false);
        } else {
            self.selected = next - self.offset;
            self.details_offset = 0;
        }
    }

    fn len(&self) -> usize {
        match &self.window {
            Some(Window::Report(page)) => page.rows.len(),
            Some(Window::Plan(ManagedPlanWindow::Ready { rows, .. })) => rows.len(),
            Some(Window::Quarantine(page)) => page.rows.len(),
            Some(Window::Scan(report)) => report.candidates.len(),
            _ => 0,
        }
    }

    fn total(&self) -> usize {
        match &self.window {
            Some(Window::Report(page)) => page.total,
            Some(Window::Plan(ManagedPlanWindow::Ready { total, .. })) => *total,
            Some(Window::Quarantine(page)) => page.total,
            Some(Window::Scan(report)) => report.candidates.len(),
            _ => 0,
        }
    }

    fn summary(&self) -> String {
        match &self.window {
            Some(Window::Plan(ManagedPlanWindow::Ready { quarantine_count, keep_count, report_only_count, bytes, .. })) => format!(
                "{quarantine_count} to set aside ({}) · {keep_count} to keep · {report_only_count} report only",
                super::format_bytes(*bytes),
            ),
            Some(Window::Scan(report)) => format!(
                "Folder: {} · {} candidates ({}) · Space/Enter cycles · y confirms",
                if self.scan_root.is_empty() {
                    "(none)".to_string()
                } else {
                    native_path(&self.scan_root)
                },
                report.candidates.len(),
                if report.total_complete { super::format_bytes(report.total_bytes) }
                else { format!("total pending, {} measured", super::format_bytes(report.total_bytes)) },
            ),
            _ if self.page == Page::Scan && !self.scan_root.is_empty() => {
                format!("Folder: {}", native_path(&self.scan_root))
            }
            _ if self.page == Page::Report => GROUPS.iter().enumerate().map(|(index, (group, label))| {
                let count = match &self.window {
                    Some(Window::Report(page)) => format!(" {}", page.counts.get(group).copied().unwrap_or_default()),
                    _ => String::new(),
                };
                if index == self.group { format!("[{label}{count}]") } else { format!("{label}{count}") }
            }).collect::<Vec<_>>().join("  "),
            _ => String::new(),
        }
    }

    fn row(&self, index: usize) -> Option<String> {
        match &self.window {
            Some(Window::Report(page)) => page
                .rows
                .get(index)
                .map(|row| native_path(&row.folder.path)),
            Some(Window::Plan(ManagedPlanWindow::Ready { rows, .. })) => {
                rows.get(index).map(|row| {
                    let verdict = match row.verdict {
                        ManagedVerdict::Keep => "Keep",
                        ManagedVerdict::Quarantine => "Set aside",
                        ManagedVerdict::ReportOnly => "Report only",
                    };
                    format!("{verdict} · {}", native_path(&row.path))
                })
            }
            Some(Window::Quarantine(page)) => page
                .rows
                .get(index)
                .map(|row| native_path(&row.original.to_string_lossy())),
            Some(Window::Scan(report)) => report.candidates.get(index).map(|cand| {
                let action = match self
                    .scan_actions
                    .get(index)
                    .copied()
                    .unwrap_or(cand.recommended_action)
                {
                    ManagedIntakeAction::Move => "Move",
                    ManagedIntakeAction::MoveAndLink => "Move + link",
                    ManagedIntakeAction::WatchInPlace => "Watch",
                    ManagedIntakeAction::Skip => "Skip",
                };
                let size = cand
                    .bytes
                    .map(super::format_bytes)
                    .unwrap_or_else(|| "pending".into());
                format!(
                    "[{action}] {size} · {} · {}",
                    cand.kind,
                    native_path(&cand.path)
                )
            }),
            _ => None,
        }
    }

    fn details(&self) -> Vec<String> {
        let mut lines: Vec<_> = self.error.iter().cloned().collect();
        lines.extend(self.outcome_details.iter().cloned());
        match &self.window {
            Some(Window::Report(page)) => {
                if let Some(row) = page.rows.get(self.selected) {
                    lines.extend(folder_details(&row.folder));
                }
                lines.extend(page.issues.iter().cloned());
            }
            Some(Window::Plan(ManagedPlanWindow::Ready { rows, expires, .. })) => {
                lines.push(format!(
                    "Expires {}",
                    crate::presentation::stored_time(expires)
                ));
                if let Some(row) = rows.get(self.selected) {
                    lines.extend(row.reasons.iter().map(|reason| native_path(reason)));
                    lines.extend(row.bytes_reason.iter().cloned());
                }
            }
            Some(Window::Quarantine(page)) => {
                if let Some(row) = page.rows.get(self.selected) {
                    lines.push(format!(
                        "{} · Set aside {}",
                        super::format_bytes(row.bytes),
                        crate::presentation::stored_time(&row.quarantined_at)
                    ));
                }
                lines.extend(page.issues.iter().cloned());
            }
            Some(Window::Scan(report)) => {
                if let Some(cand) = report.candidates.get(self.selected) {
                    lines.push(cand.reason.clone());
                }
                if let Some(reason) = &report.incomplete_reason {
                    lines.push(reason.clone());
                }
            }
            _ => {}
        }
        lines
    }

    pub(super) fn draw(&mut self, frame: &mut Frame, area: Rect, theme: &TuiTheme) {
        let title = match self.page {
            Page::Report => "Managed Folders",
            Page::Plan => "Managed Folders · Review Plan",
            Page::Quarantine => "Managed Folders · Set aside",
            Page::Scan => "Managed Folders · Scan & Move",
        };
        paint(frame, area, 0, title, theme.primary);
        let summary = presentation::wrap(&self.summary(), usize::from(area.width));
        let status_row = u16::try_from(summary.len())
            .unwrap_or(u16::MAX)
            .saturating_add(1);
        let list_start = status_row.saturating_add(1);
        let body_rows = usize::from(area.height.saturating_sub(list_start.saturating_add(2)));
        let detail_rows = (body_rows / 2).min(7);
        let list_rows = body_rows - detail_rows;
        self.invalidate_review();
        if let Some(Window::Plan(ManagedPlanWindow::Ready { plan_id, .. })) = &self.window {
            if detail_rows < 2
                || usize::from(area.width) < presentation::width("y Confirm Set Aside")
            {
                paint(frame, area, 1, "Resize to review the plan", theme.warning);
                paint(
                    frame,
                    area,
                    area.height.saturating_sub(1),
                    "Esc Back",
                    theme.primary,
                );
                return;
            }
            self.rendered_review = Some(plan_id.clone());
        }
        for (text, y) in summary.iter().zip(1..area.height.saturating_sub(2)) {
            paint(frame, area, y, text, theme.primary);
        }
        let status = if self.waiting_for_operation {
            "Working on managed folders…".into()
        } else if self.loading {
            "Loading…".into()
        } else if let Some(error) = &self.error {
            error.clone()
        } else if let Some(notice) = &self.notice {
            notice.clone()
        } else if self.total() == 0 {
            "No folders here".into()
        } else {
            format!(
                "{}–{} of {}",
                self.offset + 1,
                self.offset + self.len(),
                self.total()
            )
        };
        paint(
            frame,
            area,
            status_row,
            &status,
            if self.error.is_some() {
                theme.failure
            } else {
                theme.muted
            },
        );
        let start = self.selected.saturating_sub(list_rows.saturating_sub(1));
        for (index, y) in (start..self.len()).zip(list_start..).take(list_rows) {
            if let Some(text) = self.row(index) {
                let selected = index == self.selected;
                paint(
                    frame,
                    area,
                    y,
                    &format!("{} {text}", if selected { ">" } else { " " }),
                    if selected {
                        theme.selection
                    } else {
                        theme.primary
                    },
                );
            }
        }
        let details: Vec<_> = self
            .details()
            .iter()
            .flat_map(|line| presentation::wrap(line, usize::from(area.width)))
            .collect();
        self.details_offset = self
            .details_offset
            .min(details.len().saturating_sub(detail_rows));
        for (line, y) in details
            .iter()
            .skip(self.details_offset)
            .zip((list_start + list_rows as u16)..)
            .take(detail_rows)
        {
            paint(frame, area, y, line, theme.muted);
        }
        let (actions, shortcuts) = match self.page {
            Page::Report => (
                "←/→ Groups  Enter Open  k Keep/Release  p Review Plan  s Scan & Move",
                "r Set aside  o Operations  f Refresh  PgUp/PgDn Pages  Ctrl+↑/↓ Details  Esc",
            ),
            Page::Plan
                if matches!(&self.window, Some(Window::Plan(ManagedPlanWindow::Ready { quarantine_count, .. })) if *quarantine_count > 0)
                    && self.error.is_none()
                    && !self.waiting_for_operation =>
            {
                (
                    "y Confirm Set Aside  PgUp/PgDn Pages",
                    "o Operations  Ctrl+↑/↓ Details  Esc Back",
                )
            }
            Page::Plan => (
                "PgUp/PgDn Pages",
                "o Operations  Ctrl+↑/↓ Details  Esc Back",
            ),
            Page::Quarantine => (
                "Enter Restore  PgUp/PgDn Pages",
                "o Operations  f Refresh  Ctrl+↑/↓ Details  Esc Back",
            ),
            Page::Scan => (
                "Space/Enter Cycle action  y Confirm Move/Link",
                "o Operations  f Rescan  Ctrl+↑/↓ Details  Esc Back",
            ),
        };
        paint(
            frame,
            area,
            area.height.saturating_sub(2),
            actions,
            theme.primary,
        );
        paint(
            frame,
            area,
            area.height.saturating_sub(1),
            shortcuts,
            theme.primary,
        );
    }
}

pub(crate) fn folder_details(folder: &ManagedFolderReport) -> Vec<String> {
    let size = match folder.size {
        ManagedSize::Known { bytes } => super::format_bytes(bytes),
        ManagedSize::Pending => "Size pending".into(),
    };
    let mut meta = vec![size];
    if let Some(kind) = &folder.kind {
        meta.push(
            match kind.as_str() {
                "tmp" => "Temporary",
                "scratch" => "Scratch",
                "cache" => "Cache",
                "evidence" => "Evidence",
                "worktree" => "Worktree",
                other => other,
            }
            .into(),
        );
    }
    if let Some(age) = folder.age_seconds {
        meta.push(format!("Age {}d {}h", age / 86_400, age / 3_600 % 24));
    }
    if let Some(until) = &folder.retain_until {
        meta.push(format!("Keep until {until}"));
    }
    if let Some(producer) = &folder.producer {
        meta.push(format!("Produced by {producer}"));
    }
    if !folder.pins.is_empty() {
        meta.push("Pinned".into());
    }
    let mut lines = vec![meta.join(" · ")];
    lines.extend(
        folder
            .reason
            .iter()
            .chain(&folder.reasons)
            .map(|reason| native_path(reason)),
    );
    lines
}

pub(crate) fn native_path(path: &str) -> String {
    path.strip_prefix(r"\\?\UNC\")
        .map(|path| format!(r"\\{path}"))
        .unwrap_or_else(|| path.trim_start_matches(r"\\?\").into())
}

pub(super) fn paint(frame: &mut Frame, area: Rect, y: u16, text: &str, style: Style) {
    if area.width > 0 && y < area.height {
        frame.render_widget(
            Paragraph::new(presentation::clip(text, usize::from(area.width), "")).style(style),
            Rect::new(area.x, area.y + y, area.width, 1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use quickthorn_api::{
        ManagedIntakeItemOutcome, ManagedIntakeItemStatus, ManagedScanCandidate, ManagedScanReport,
    };

    fn sample_scan_report() -> ManagedScanReport {
        ManagedScanReport {
            version: 1,
            roots: vec!["/projects".into()],
            candidates: vec![ManagedScanCandidate {
                path: "/projects/app/target".into(),
                kind: "cache".into(),
                tool: Some("cargo".into()),
                bytes: Some(1024),
                target_root: Some("main".into()),
                recommended_action: ManagedIntakeAction::MoveAndLink,
                reason: "Move and link".into(),
                same_volume: true,
                cross_volume_warning: false,
            }],
            total_bytes: 1024,
            pending_count: 0,
            total_complete: true,
            visited_entries: 4,
            incomplete: false,
            incomplete_reason: None,
            skipped_managed_roots: 0,
            skipped_protected: 0,
            warnings: vec![],
        }
    }

    #[test]
    fn scan_intake_failure_stays_on_scan_and_surfaces_reason() {
        let mut view = ManagedFolders::with_scan_root("/projects".into());
        view.waiting_for_operation = false;
        view.select_page(Page::Scan);
        view.accept(QueryResult::ManagedScan(sample_scan_report()));
        assert!(view.summary().contains("/projects"));

        view.intake_completed(ManagedIntakeReport {
            plan_id: "blake3:fail".into(),
            dry_run: false,
            job: None,
            items: vec![ManagedIntakeItemOutcome {
                path: "/projects/app/target".into(),
                action: ManagedIntakeAction::MoveAndLink,
                status: ManagedIntakeItemStatus::Failed,
                destination: None,
                link: None,
                observed_root_id: None,
                reason: Some("Different drive".into()),
                bytes: 0,
            }],
            moved_bytes: 0,
        });

        assert_eq!(view.page, Page::Scan);
        assert!(view
            .error
            .as_deref()
            .is_some_and(|e| e.contains("1 failed")));
        assert!(view
            .outcome_details
            .iter()
            .any(|line| line.contains("Different drive")));
    }

    #[test]
    fn scan_empty_selection_sets_notice() {
        let mut view = ManagedFolders::with_scan_root("/projects".into());
        view.waiting_for_operation = false;
        view.select_page(Page::Scan);
        view.accept(QueryResult::ManagedScan(sample_scan_report()));
        view.scan_actions[0] = ManagedIntakeAction::Skip;

        let action = view.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(matches!(action, Action::Stay));
        assert!(view
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("at least one folder")));
    }
}
