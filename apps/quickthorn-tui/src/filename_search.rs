use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use quickthorn_api::{QuickSearchAction, QuickSearchArgs, QuickSearchMode, QuickSearchStatus};

impl App {
    fn filename_search_context(&self) -> Option<(PaneSide, quickthorn_api::TabId, WindowResult)> {
        self.shell
            .with_workspace(|ws, _, _| {
                let side = ws.active_side();
                let tab = ws.column(side).active();
                Ok::<_, ApiError>(
                    tab.file()
                        .ok()
                        .map(|file| (side, tab.id(), file.query_window(0, 0))),
                )
            })
            .ok()
            .flatten()
    }

    pub(super) fn filename_search_status(&self) -> Option<QuickSearchStatus> {
        self.filename_search_context()?.2.quick_search
    }

    pub(super) fn filename_search_input(&self, event: KeyEvent) -> Option<QuickSearchArgs> {
        let mode = self.filename_search_mode.get();
        if mode == QuickSearchMode::Off
            || event.kind == KeyEventKind::Release
            || event.modifiers.contains(KeyModifiers::SUPER)
        {
            return None;
        }
        let (pane, tab, window) = self.filename_search_context()?;
        let active = window.quick_search.is_some();
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let alt = event.modifiers.contains(KeyModifiers::ALT);
        let mut text = None;
        let action = match event.code {
            KeyCode::Backspace if active && !ctrl && !alt => QuickSearchAction::Backspace,
            KeyCode::Esc if active && !ctrl && !alt => QuickSearchAction::Clear,
            KeyCode::Down if active && ctrl && !alt => QuickSearchAction::Next,
            KeyCode::Up if active && ctrl && !alt => QuickSearchAction::Previous,
            KeyCode::Char(character)
                if !character.is_control()
                    && match mode {
                        QuickSearchMode::Typing => !ctrl && !alt,
                        QuickSearchMode::CtrlAlt => ctrl && alt,
                        QuickSearchMode::Off | QuickSearchMode::CommandLine => false,
                    } =>
            {
                text = Some(character.to_string());
                QuickSearchAction::Text
            }
            _ => return None,
        };
        Some(QuickSearchArgs {
            action,
            text,
            pane: Some(pane),
            tab: Some(tab),
            source_id: Some(window.source_id),
        })
    }

    pub(super) fn execute_filename_search(&mut self, args: Option<QuickSearchArgs>) -> FeedOutcome {
        let Some(args) = args else {
            return FeedOutcome::Ignored;
        };
        let result = serde_json::to_value(args)
            .map_err(|error| api_internal(error.to_string()))
            .and_then(|args| self.dispatch_execute("cursor.quick_search", args));
        let outcome = match result {
            Ok(()) => FeedOutcome::Executed {
                id: "cursor.quick_search".into(),
            },
            Err(error) => FeedOutcome::Failed {
                message: format_api_error(&error),
            },
        };
        self.record_outcome(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("owned files");
        std::fs::write(dir.path().join("alpha.txt"), b"a").expect("alpha");
        std::fs::write(dir.path().join("beta.txt"), b"b").expect("beta");
        dir
    }

    fn window(app: &App) -> WindowResult {
        app.shell.with_workspace(|ws, _, _| {
            ws.column(ws.active_side())
                .active()
                .file()
                .expect("file")
                .query_window(0, 10)
        })
    }

    fn ready(app: &App) {
        let until = Instant::now() + Duration::from_secs(5);
        while !window(app).complete {
            assert!(Instant::now() < until, "fixture must finish listing");
            std::thread::yield_now();
        }
    }

    fn current_name(app: &App) -> Option<String> {
        let window = window(app);
        window
            .cursor_index
            .and_then(|index| window.rows.get(index as usize))
            .map(|row| row.name.clone())
    }

    #[test]
    fn filename_search_typing_editing_and_marks_reach_the_real_core() {
        let dir = fixture();
        let mut app = crate::test_support::open_isolated_app(dir.path());
        ready(&app);
        app.dispatch_execute("select.pattern", serde_json::json!({"pattern":"alpha"}))
            .expect("mark alpha");
        assert!(
            matches!(app.handle_key(KeyEvent::new(KeyCode::Char('b'),KeyModifiers::NONE)), FeedOutcome::Executed { id } if id == "cursor.quick_search")
        );
        assert_eq!(current_name(&app).as_deref(), Some("beta.txt"));
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(current_name(&app).as_deref(), Some("beta.txt"));
        assert!(!window(&app).quick_search.expect("prefix").matched);
        let listing = window(&app);
        assert_eq!(listing.total, 2);
        assert_eq!(
            listing
                .rows
                .iter()
                .filter(|row| row.selected)
                .map(|row| row.name.as_str())
                .collect::<Vec<_>>(),
            ["alpha.txt"]
        );
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(window(&app).quick_search.expect("edited").prefix, "b");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(window(&app).quick_search.is_none());
    }

    #[test]
    fn filename_search_alternative_mode_and_off_use_saved_settings() {
        let dir = fixture();
        for (mode, searches) in [("ctrl_alt", true), ("off", false)] {
            let mut app = crate::test_support::open_isolated_app_with_settings(
                dir.path(),
                &format!("version=1\n[keymap]\nquick_search='{mode}'\n"),
            );
            ready(&app);
            app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
            assert!(window(&app).quick_search.is_none());
            app.handle_key(KeyEvent::new(
                KeyCode::Char('b'),
                KeyModifiers::CONTROL | KeyModifiers::ALT,
            ));
            assert_eq!(window(&app).quick_search.is_some(), searches);
            assert!(!app.should_quit);
        }
    }

    #[test]
    fn filename_search_respects_a_bound_letter_and_modal_input() {
        let dir = fixture();
        let mut app = crate::test_support::open_isolated_app(dir.path());
        ready(&app);
        app.shell
            .dispatch_command(Command::RebindKey {
                chord: "B".into(),
                command: "cursor.first".into(),
                args: Some(serde_json::Value::Null),
            })
            .expect("owned override");
        assert!(
            matches!(app.handle_key(KeyEvent::new(KeyCode::Char('b'),KeyModifiers::NONE)),FeedOutcome::Executed { id } if id == "cursor.first")
        );
        assert!(window(&app).quick_search.is_none());
        app.mode = UiMode::Palette;
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        assert!(window(&app).quick_search.is_none());
    }

    #[test]
    fn ctrl_alt_typing_in_default_mode_opens_incremental_quick_filter() {
        let dir = fixture();
        let mut app = crate::test_support::open_isolated_app(dir.path());
        ready(&app);
        let outcome = app.handle_key(KeyEvent::new(
            KeyCode::Char('b'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ));
        assert!(matches!(outcome, FeedOutcome::Executed { id } if id == "ui.quick_filter_open"));
        assert!(matches!(
            &app.mode,
            UiMode::QuickFilter { draft, .. } if draft == "b"
        ));
        assert_eq!(window(&app).total, 1);
        assert!(window(&app).quick_search.is_none());
    }
}
