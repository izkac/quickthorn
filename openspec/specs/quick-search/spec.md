# quick-search Specification

## Purpose
Let users reach a filename by typing without filtering the directory or changing marked files, using shared core behavior across frontends.

## Requirements

### Requirement: Filename quick search is core-owned and tab-scoped
Core SHALL maintain a bounded filename-search prefix per file tab and expose typed commands for text input, backspace, clearing and forward/backward match cycling. Matching SHALL be case-insensitive over the active visible content view, exclude the parent row, wrap in view order and leave filtering and marks unchanged. A pause of one second SHALL start a new prefix. Entering the prefix's only letter again, in any case and before or after the pause, SHALL go to the next match after the cursor; before the pause, a visible name that starts with the repeated letter SHALL be reached first. Navigation SHALL reset it. No match SHALL preserve the current cursor and report a no-match state. Invalid or oversized input SHALL fail without altering cursor or marks.

#### Scenario: Typing reaches a visible file
- **WHEN** text is entered while the file list owns focus
- **THEN** the cursor reaches the first matching visible name without filtering or changing marks

#### Scenario: The same letter visits every match
- **WHEN** the list holds `b1`, `b2` and `c1` and the user presses B three times
- **THEN** the cursor goes to `b1`, `b2` and `b1` again

#### Scenario: A name that repeats the letter
- **WHEN** the list holds `b1`, `bbq` and `bc` and the user quickly presses B three times
- **THEN** the cursor goes to `b1`, `bbq` and `bc`

#### Scenario: Search is per tab and respects the view
- **WHEN** a tab has a filter/sort and the user cycles a prefix
- **THEN** only matching visible content entries participate in current view order and another tab's prefix is unchanged

#### Scenario: No match or navigation
- **WHEN** a prefix has no match or the tab navigates away
- **THEN** no match leaves its cursor unchanged, and navigation clears the search state

#### Scenario: Unicode and editing
- **WHEN** a user enters Unicode text, deletes its last character, or clears the prefix
- **THEN** text is handled as valid characters without splitting UTF-8 and marks remain unchanged

### Requirement: Type-to-jump input respects focus and shortcuts
Desktop and TUI SHALL support plain typing by default, configurable Ctrl+Alt typing, and Off. Editable controls, IME composition, modal controls and explicit bound shortcuts SHALL retain ownership of their input. Search state SHALL be visible without replacing the directory list. Preview-content search SHALL have a distinct name and shall not be confused with filename quick search.

#### Scenario: Text input owns typing
- **WHEN** focus is in a filter, editor or dialog, or composition is active
- **THEN** typing does not move a file-list cursor

#### Scenario: Alternative mode and Off
- **WHEN** the mode is Ctrl+Alt typing or Off
- **THEN** plain letters do not trigger filename search, while Ctrl+Alt text triggers it only in that configured mode
