# quick-view Specification

## Purpose
Preview the file under the active pane's cursor in the other pane and update that preview as the cursor moves.

## Requirements

### Requirement: Quick view toggles an inactive-pane preview overlay

The system SHALL support a quick-view mode that, when enabled, maintains a
dedicated `ViewerSession` (same streaming contract as the internal viewer)
for the file currently under the active-pane cursor. Enabling or disabling
MUST NOT destroy either pane's listing session. When disabled, the quick-view
session MUST be cleared so inactive-pane presentation returns to the normal
listing.

Quick-view enablement SHALL be core-owned `Workspace` state, flipped by
`view.quick_toggle` and reported in the workspace snapshot, so every frontend
derives quick-view rendering from core truth rather than a local flag.
Enablement SHALL persist in the session store (absent in older files means
disabled) and be restored on load.

#### Scenario: Toggle on opens preview for cursor file
- **WHEN** `view.quick_toggle` enables quick view while the active cursor is
  on a readable regular file
- **THEN** a quick-view session is active for that path and a quick-view
  window query returns content for that file

#### Scenario: Toggle off clears preview and keeps listings
- **WHEN** quick view is disabled after being enabled
- **THEN** quick-view queries report no preview session and both panes still
  answer listing window queries for their open directories

#### Scenario: Directory under cursor leaves mode on without preview file
- **WHEN** quick view is enabled and the active cursor is on a directory
- **THEN** quick view remains enabled and there is no successful file preview
  session for that cursor target

#### Scenario: Online-only file under cursor is not downloaded
- **WHEN** quick view is enabled and the cursor is on a file that a cloud
  service keeps online only
- **THEN** the file is not opened, `Query::QuickView` is refused with
  `OnlineOnly` and a reason that names F3, and no lines of the previous file
  stay on screen

#### Scenario: Folder under cursor is summarized
- **WHEN** quick view is enabled and the active cursor is on a subfolder row
  (not the `..` parent entry)
- **THEN** a background walk starts and `Query::QuickViewFolder` answers the
  folder's path, recursive file and subfolder counts and total bytes, with a
  state of `counting`, `complete`, `truncated` (stopped at a bounded entry
  cap; totals are a lower bound) or `failed` (the folder cannot be listed)
- **AND** the walk keeps running across listing arrivals for the same folder,
  is cancelled when the cursor moves elsewhere or quick view turns off, and
  the query is refused with `NoViewerSession` when the cursor is not on a
  folder

#### Scenario: Enablement is workspace state
- **WHEN** `view.quick_toggle` executes
- **THEN** the workspace snapshot reports the flipped quick-view enablement,
  without any frontend-local flag being consulted

#### Scenario: Enablement survives a restart
- **WHEN** quick view is enabled, the session is saved, and the session is
  restored
- **THEN** the restored workspace reports quick view enabled and the
  inactive pane renders the preview for the restored cursor target

#### Scenario: An older session file still loads
- **WHEN** a session file written before the quick-view field existed is
  loaded
- **THEN** the session loads with quick view disabled and no error

### Requirement: Quick view tracks the active cursor live

The system SHALL refresh the quick-view `ViewerSession` to the new path when,
while quick view is enabled, the active-pane cursor moves to another readable
file, so the inactive-pane preview stays live. A consumer following the
cursor through a movement burst SHALL be able to coalesce its window reloads,
and a window answer for a superseded cursor target MUST be identifiable as
such (the answer names its path), so a stale file's content is never
presented as the current preview.

#### Scenario: Cursor move updates preview
- **WHEN** quick view is on and the active cursor moves from file A to file B
- **THEN** a subsequent quick-view window query reflects file B's content

#### Scenario: Burst movement never presents a stale file
- **WHEN** quick view is on and the cursor moves rapidly A → B → C
- **THEN** the presented preview settles on file C, and no window of A or B
  is presented after C's window has been presented

### Requirement: F3 viewer and quick view are independent
The system SHALL keep the F3 internal viewer session (`view.open` /
`view.close`) and the quick-view session independently owned. Closing or
opening one MUST NOT implicitly clear or require the other.

#### Scenario: F3 open while quick view on
- **WHEN** quick view is enabled and `view.open` opens a path
- **THEN** both the F3 viewer session and the quick-view session may be
  active, and closing the F3 viewer leaves quick view enabled

### Requirement: quickthorn-cli proves quick view end-to-end
`quickthorn-cli` SHALL expose workspace `exec view.quick_toggle` and a quick-view
query path (e.g. `query quick-view`) that prints or returns a bounded preview
window. A fixture-backed e2e script MUST prove toggle on, live cursor sync,
and toggle off with listings still queryable.

#### Scenario: CLI toggle and preview
- **WHEN** a workspace script enables quick view on a text fixture under the
  cursor
- **THEN** the quick-view query output includes expected file content

#### Scenario: CLI live sync and restore
- **WHEN** the script moves the cursor to a second file then disables quick
  view
- **THEN** the preview reflected the second file while enabled, and after
  disable the inactive pane listing remains queryable

#### Scenario: CLI folder summary
- **WHEN** a workspace script enables quick view on a folder, runs `wait`, then
  `query quick-view`
- **THEN** the output carries one `folder <path> files=N folders=M bytes=B
  state=complete` record for that folder's tree

### Requirement: Quick View supports rich document previews with immediate cursor cancellation
`Ctrl+Q` Quick View SHALL support the same Markdown, CSV/TSV table, PDF page,
structured key-value (`.env`, `.env.*`, `.ini`, `.properties`, `.editorconfig`),
and bounded pretty-printed JSON/JSONC and XML previews as F3 `internal-viewer`,
and SHALL cancel in-flight document parsing, formatting, or PDF page rendering
immediately when the active pane cursor moves to another row.

#### Scenario: Rapid cursor movement cancels stale Quick View PDF render
- **WHEN** Quick View is open and the cursor moves rapidly past a large `.pdf` onto a `.txt` file
- **THEN** the stale PDF render cancels cleanly and Quick View displays the `.txt` file without lag or stale frame overwrites

#### Scenario: Switching PDFs starts a fresh scroll window
- **WHEN** the cursor moves to another PDF after scrolling in Quick View
- **THEN** Quick View starts at the new PDF's first page and discards late answers from the previous PDF

#### Scenario: Quick View renders a formatted `.env` and updates cleanly on cursor move
- **WHEN** Quick View is open in `Preview` (`Auto`) mode and the cursor lands on `.env` then moves to `package.json`
- **THEN** Quick View renders the structured key-value preview for `.env`, discards any stale preview work when the cursor moves, and renders the formatted JSON preview for `package.json`

### Requirement: Desktop Quick View can fill the shell

The desktop SHALL offer an expand control and keyboard shortcut for any Quick View content. Expansion SHALL keep the mounted reader, file mode and current PDF page, confine input to the reader, and return to the split with Escape. Returning SHALL put the keyboard back where it was before expanding: in the split preview, or in the file list.

#### Scenario: Expand a PDF and resume file browsing
- **WHEN** a reader expands Quick View on a later PDF page and presses Escape
- **THEN** the split returns with that PDF page visible and the preview still focused at that page
- **AND** if the reader expanded it from the file list, the list is ready for keyboard input instead

#### Scenario: Expand from the source listing
- **WHEN** Quick View is open, the user has unbound Alt+Enter (by default Properties) and presses Left Alt+Enter in the focused file list
- **THEN** the desktop expands the mounted reader
- **AND** Right Alt and AltGr do not trigger this listing shortcut

### Requirement: Desktop document controls share a toolbar

Desktop Quick View SHALL indicate the selected inspection mode, keep its size control available for every format, and group document-specific navigation with the mode controls. Markdown SHALL visually distinguish headings, code and quotations. Tables SHALL provide distinct headers and row tracking.

#### Scenario: Navigate a table
- **WHEN** the reader enters a row number and presses Enter or advances the column window
- **THEN** the table shows the requested data with its corresponding column headings

### Requirement: Quick View can preview a Git diff

When Git integration is enabled and the cursor is on a changed file in a local Git worktree, Quick View SHALL offer a diff mode showing the staged or unstaged diff, chosen by the user. Moving the cursor SHALL cancel outstanding diff work as for other previews. Files without changes SHALL show the normal preview.

#### Scenario: Toggle to diff mode

- **WHEN** Quick View is on a modified file and the user selects the unstaged diff mode
- **THEN** the inactive pane shows the diff windows for that file instead of its content

#### Scenario: Git disabled

- **WHEN** Git integration is disabled
- **THEN** the diff mode is unavailable and Quick View shows the normal preview
