//! Core-owned, bounded filename prefix search. It never edits marks or filters.
use std::time::{Duration, Instant};

use quickthorn_api::{QuickSearchAction, QuickSearchArgs, QuickSearchStatus};

use super::{FileTab, Workspace};
use crate::{CoreError, Result};

const MAX_PREFIX_BYTES: usize = 256;
const PREFIX_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct QuickSearchState {
    status: Option<QuickSearchStatus>,
    last_input: Option<Instant>,
    /// The same letter is being pressed to visit its matches one by one.
    repeating: bool,
}

impl QuickSearchState {
    pub(super) fn status(&self) -> Option<QuickSearchStatus> {
        self.status.clone()
    }

    /// Whether the last search key was pressed less than the pause that ends
    /// a prefix ago.
    pub(super) fn in_use(&self, now: Instant) -> bool {
        self.last_input
            .is_some_and(|last| now.saturating_duration_since(last) < PREFIX_TIMEOUT)
    }
}

/// Whether `text` is one letter and `prefix` is only that letter, in any case.
fn repeats_letter(prefix: &str, text: &str) -> bool {
    let mut letters = text.chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .chars()
            .all(|typed| typed.to_lowercase().eq(letter.to_lowercase()))
}

impl FileTab {
    pub(super) fn search_filename(&mut self, args: QuickSearchArgs, now: Instant) -> Result<()> {
        let invalid = || CoreError::InvalidArguments {
            id: "cursor.quick_search".into(),
            message: "Enter printable filename text, up to 256 UTF-8 bytes.".into(),
        };
        let mut prefix = self
            .quick_search
            .status
            .as_ref()
            .map(|s| s.prefix.clone())
            .unwrap_or_default();
        let mut cycle = 0;
        let mut repeating = false;
        if args.action != QuickSearchAction::Text && args.text.is_some() {
            return Err(invalid());
        }
        match args.action {
            QuickSearchAction::Text => {
                let text = args.text.ok_or_else(invalid)?;
                if text.is_empty()
                    || text.chars().any(char::is_control)
                    || text.len() > MAX_PREFIX_BYTES
                {
                    return Err(invalid());
                }
                let same_letter = repeats_letter(&prefix, &text);
                let paused = self
                    .quick_search
                    .last_input
                    .is_none_or(|last| now.saturating_duration_since(last) >= PREFIX_TIMEOUT);
                if paused {
                    prefix.clear();
                }
                if prefix.len() + text.len() > MAX_PREFIX_BYTES {
                    return Err(invalid());
                }
                prefix.push_str(&text);
                // Like Total Commander, the same letter again goes to the next
                // match, unless a name really starts with the letter repeated.
                if same_letter
                    && (paused
                        || self.quick_search.repeating
                        || self.session().find_prefix(&prefix, None, 0).0.is_none())
                {
                    prefix = text;
                    cycle = 1;
                    repeating = !paused;
                }
            }
            QuickSearchAction::Backspace => {
                prefix.pop();
            }
            QuickSearchAction::Clear => prefix.clear(),
            QuickSearchAction::Next => cycle = 1,
            QuickSearchAction::Previous => cycle = -1,
        }
        if prefix.is_empty() {
            self.quick_search = QuickSearchState::default();
            return Ok(());
        }
        let (found, epoch) = self.session().find_prefix(&prefix, self.cursor(), cycle);
        self.adopt_epoch_of(epoch);
        if let Some(id) = found {
            self.set_cursor(Some(id));
        }
        self.quick_search = QuickSearchState {
            status: Some(QuickSearchStatus {
                prefix,
                matched: found.is_some(),
            }),
            last_input: Some(now),
            repeating,
        };
        Ok(())
    }
}

impl Workspace {
    pub(super) fn quick_search(&mut self, args: QuickSearchArgs) -> Result<()> {
        let file = self.active_tab().file()?;
        if args.pane.is_some_and(|pane| pane != self.active_side())
            || args.tab.is_some_and(|tab| tab != file.id())
            || args
                .source_id
                .is_some_and(|source| source != file.session().source_id())
        {
            return Err(CoreError::ContextScopeStale);
        }
        let now = self.clock.now();
        let tab = self.active_tab_mut().file_mut()?;
        if tab.find_view().is_some() {
            return Err(CoreError::InvalidArguments {
                id: "cursor.quick_search".into(),
                message: "Filename search requires a directory list.".into(),
            });
        }
        tab.search_filename(args, now)?;
        self.sync_quick_view();
        self.mark_session_dirty();
        Ok(())
    }
}
