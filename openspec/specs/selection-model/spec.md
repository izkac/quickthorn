# selection-model Specification

## Purpose
TBD - created by archiving change phase-2a-core-ui-state. Update Purpose after archive.

## Requirements

### Requirement: Selection is a set of stable entry ids
Each tab SHALL own a selection as a set of `EntryId`s. Because `EntryId`s are stable across sort and filter changes, selection MUST survive re-sorting and filtering without membership changing.

#### Scenario: Selection survives a re-sort
- **WHEN** three entries are selected and the sort key changes
- **THEN** the same three entries remain selected

#### Scenario: Selection survives filtering
- **WHEN** entries are selected and a filter is applied that hides some of them
- **THEN** the hidden entries remain in the selection set and reappear as selected when the filter is cleared

#### Scenario: A new file does not inherit a removed file's mark
- **WHEN** a marked file is removed and a file with a different name is then created in the same folder
- **THEN** the new file is not selected

### Requirement: Insert toggles selection and advances the cursor
The selection command bound to `Insert` SHALL toggle the selection state of the entry under the cursor and then move the cursor to the next entry in the active view. At the last entry the cursor MUST stay in place after toggling.

#### Scenario: Insert toggles then advances
- **WHEN** `Insert` executes with the cursor on an unselected entry
- **THEN** that entry becomes selected and the cursor moves to the following view row

#### Scenario: Insert at the end does not overrun
- **WHEN** `Insert` executes with the cursor on the final view row
- **THEN** that entry toggles and the cursor remains on the final row

### Requirement: Space toggles selection and computes directory size
The selection command bound to `Space` SHALL toggle the entry under the cursor, and when that entry is a directory SHALL additionally compute its recursive size. The computation MUST run as a cancellable background job that reports completion through the event bus, and MUST NOT block command dispatch.

#### Scenario: Space on a file toggles only
- **WHEN** `Space` executes with the cursor on a file
- **THEN** the file's selection toggles and no size computation starts

#### Scenario: Directory size arrives asynchronously
- **WHEN** `Space` executes on a directory
- **THEN** the command returns immediately and the computed size is reported later through an event

#### Scenario: Size computation is cancellable
- **WHEN** a directory size computation is in progress and the tab navigates away
- **THEN** the computation is cancelled and does not report against the new listing

### Requirement: Pattern select, deselect, and invert
The selection model SHALL provide pattern-based commands: select entries matching a glob pattern, deselect entries matching a glob pattern, and invert the selection. Pattern commands MUST apply only to entries in the active view, so a filtered-out entry is unaffected.

#### Scenario: Pattern select adds matches
- **WHEN** the select-by-pattern command runs with `*.txt`
- **THEN** every `.txt` entry in the active view becomes selected and other entries are unchanged

#### Scenario: Invert flips the active view
- **WHEN** the invert command runs with two of five visible entries selected
- **THEN** the other three visible entries are selected and the original two are not

#### Scenario: Pattern commands respect the filter
- **WHEN** a filter hides a matching entry and the select-by-pattern command runs
- **THEN** the hidden entry does not become selected

### Requirement: Select all
The selection model SHALL provide a command that selects every entry in the active view.

#### Scenario: Select all covers the view
- **WHEN** the select-all command runs while a filter is active
- **THEN** exactly the entries in the filtered view are selected

### Requirement: Directory size cache on listing rows
Quickthorn SHALL store a successfully computed recursive directory byte total on that entry's listing row (`size`) for the current enumeration, so subsequent `query_window` results show the size without recomputing. The total comes from `select.toggle_size` or from a `done` space-usage scan total. The row SHALL mark that value as computed (`dir_size_computed`), so frontends can show it in the Size column and the selection summary counts it as known bytes. An uncomputed directory stays unmarked and counts as unknown size. A `select.toggle_size` value MUST be discarded when the listing's entry ids are reassigned (navigation or Rescan), consistent with selection reset rules. When the listed folder is inside a retained space-usage scan, its directory rows SHALL instead be refilled from that scan's `done` totals as they land. A total that is not `done` MUST NOT be marked computed.

#### Scenario: Size is queryable after Space on a directory
- **WHEN** `select.toggle_size` runs on a directory and the background walk
  completes
- **THEN** a later `query_window` for that listing reports the computed
  recursive size on that entry's row with `dir_size_computed = true`

#### Scenario: A running size walk is visible on the row
- **WHEN** `select.toggle_size` runs on a directory with no computed total and the walk has not ended
- **THEN** `query_window` reports that row with `dir_size_pending = true` and `dir_size_computed = false`, and the desktop and TUI show a busy mark in place of the size
- **AND** once the walk completes or is cancelled, the row reports `dir_size_pending = false`

#### Scenario: A metadata-only watch event keeps the cached size
- **WHEN** a computed size is present and a watch `Modified` for that
  directory re-stats it with the same object identity, flags and mtime
- **THEN** the row keeps its computed size with `dir_size_computed = true`

#### Scenario: Navigation drops the cached size
- **WHEN** a `select.toggle_size` size is present, no space-usage scan covers the folder, and the tab navigates to another directory
- **THEN** the previous listing's size cache is not applied to the new
  enumeration

#### Scenario: A retained scan refills sizes after navigation
- **WHEN** a space-usage scan of the folder completed, and the tab navigates away and back
- **THEN** the folder's directory rows report their scanned totals with `dir_size_computed = true`, without another walk

### Requirement: A resolved entry id is recorded against the enumeration it came from

A component that resolves an `EntryId` and stores it as a tab's cursor or selection SHALL record, with it, the enumeration that id was resolved from — obtaining the id and the enumeration's epoch from a single, indivisible read of the listing.

This is the write-side counterpart of the read rule above, and it exists because the two failure directions are not symmetric. Storing a **current** id against a **superseded** epoch makes every epoch-checked reader treat it as absent, so the user is told nothing is chosen for a cursor or selection they can see. Storing a **superseded** id against a **current** epoch is worse: it leaves nothing for any reader to refuse, so the alias is blessed and acted upon.

Reading the epoch and resolving the id as two separate reads of the listing does not satisfy this: a `Rescan` may commit between them, which is reachable in ordinary use wherever a resolution runs against a listing that is still streaming.

This requirement governs **every** path that resolves an id and stores it — whether the id is found by basename (restoring a persisted session, and the find commands that land a cursor or feed hits into the selection) or taken from the active view (the pattern, invert and select-all commands, and every cursor movement). A command that stores an id it did not resolve from the listing — toggling the selection of the entry the cursor already names, for instance — performs no such read and is outside this requirement.

#### Scenario: A rescan landing while a jump waits for its listing leaves a usable cursor
- **WHEN** `find.jump` navigates to a hit's parent and a `Rescan` re-enumerates that directory while the jump is still waiting for the listing to yield the hit's name
- **THEN** the cursor the jump lands is resolvable by a file command afterwards, rather than being refused as belonging to a superseded enumeration

#### Scenario: A restored session's cursor and selection are usable
- **WHEN** a tab restored from a persisted session rebinds its cursor and selected basenames after its listing settles
- **THEN** a file command dispatched afterwards resolves them, whatever re-enumerations occurred while that listing was settling

#### Scenario: A selection made from the view survives a rescan racing the command that made it
- **WHEN** a select-all, invert or pattern-select command resolves the active view's ids and a `Rescan` commits between that command reading the tab's enumeration and resolving those ids
- **THEN** a file command dispatched afterwards acts on that selection, rather than refusing it as belonging to a superseded enumeration

#### Scenario: A cursor landed from the view survives the same race
- **WHEN** a cursor movement resolves the id at a view position and a `Rescan` commits between that command reading the tab's enumeration and resolving that id
- **THEN** a file command dispatched afterwards resolves the cursor entry, rather than refusing it

### Requirement: Pointer modifier selection resolves atomically in the active view
The selection model SHALL provide index-addressed commands for toggling one entry and selecting an inclusive cursor-to-target range. Each command MUST resolve entry ids and the listing epoch in one indivisible listing read, adopt that epoch before storing cursor or selection, and reject an out-of-range index without mutation.

A toggle-at-index SHALL preserve every other selection member and move the cursor to the target. A non-additive range SHALL replace selection membership among entries in the active view with the inclusive range while preserving selected entries hidden by a filter; an additive range SHALL add the range. When no cursor is resolvable, the range anchor SHALL be the target itself.

#### Scenario: Ctrl-click semantics toggle one row
- **WHEN** toggle-at-index targets an unselected visible row while other entries are selected
- **THEN** the target becomes selected, the other selections remain, and the cursor moves to the target

#### Scenario: Shift-click semantics replace the visible range
- **WHEN** non-additive range-to-index runs with the cursor on visible row 2 and target row 5
- **THEN** visible rows 2 through 5 are selected, visible rows outside the range are deselected, filtered-out selections remain, and the cursor moves to row 5

#### Scenario: Ctrl+Shift adds a range
- **WHEN** additive range-to-index targets a range disjoint from an existing selection
- **THEN** the inclusive range is added without clearing existing membership

#### Scenario: Range resolution survives a racing rescan
- **WHEN** a rescan commits while a modifier-selection command resolves its target
- **THEN** every stored cursor and selection id belongs to the epoch the tab records, so a subsequent file command can resolve it safely

#### Scenario: Invalid target is non-destructive
- **WHEN** either command names an index outside the active view
- **THEN** it returns a typed error and leaves cursor and selection unchanged

### Requirement: Whole-selection summaries are independent of rendered windows

Core SHALL return exact selected and hidden-selected counts, known selected bytes and an unknown-size item count for the active tab. Summaries SHALL include valid marks outside the rendered window and filtered-out marks. Unknown directory sizes MUST NOT be represented as zero-byte totals. Repeated unchanged summary queries SHALL use maintained aggregates or revision-keyed cached results without walking the selected set again. Synthetic parent entries SHALL be excluded.

#### Scenario: Large selection survives window changes
- **WHEN** 10,000 files are selected and the frontend scrolls, resizes and re-queries different bounded windows
- **THEN** the selected count remains 10,000 and known bytes match all selected files without transferring their full listing or IDs

#### Scenario: Filtered and unknown entries stay truthful
- **WHEN** a filter hides marked entries and some selected directories lack cached sizes
- **THEN** hidden marks remain counted, hidden count is explicit and the summary identifies unknown sizes

#### Scenario: Repeated reads do bounded work
- **WHEN** the same selection summary is queried repeatedly without a relevant revision change
- **THEN** instrumented work counts show no repeated full-selection traversal

### Requirement: Keyboard ranges use a core-owned persistent anchor

Core SHALL support inclusive anchored Shift+Up/Down/PageUp/PageDown/Home/End ranges in current visible order. Reversal SHALL contract the range around its original anchor. Following Total Commander, the shipped Shift chords and their Ctrl+Shift alternates SHALL be additive: the range is added to the selection captured before the gesture, so marks made with Insert/Space survive a Shift range (UX-13). Non-additive ranges (a user keymap binding `additive = false`, the Explorer convention) SHALL replace visible marks while preserving hidden marks. Plain cursor movement, pointer selection, or sort/filter/session changes SHALL end the range session; a watch `Rescan` SHALL NOT, since it keeps the anchor's id. Page steps SHALL use current viewport capacity, clamp at boundaries and omit synthetic parent rows from marks. Source/epoch resolution SHALL be atomic and stale intent SHALL mutate nothing.

#### Scenario: Extend and reverse offscreen
- **WHEN** Shift+Down is followed by Shift+PageDown and then Shift+PageUp
- **THEN** the range remains anchored to the original current item and contracts using the current page step, including offscreen entries

#### Scenario: Additive range preserves earlier marks
- **WHEN** Shift or Ctrl+Shift navigation starts with independent marks
- **THEN** the inclusive range is added to the pre-gesture marks and reversing does not erase those marks

#### Scenario: Empty or changed view refuses stale indices
- **WHEN** the view is empty or a sort or filter change invalidates a pending range intent
- **THEN** no unrelated entry is selected and the next valid gesture establishes a fresh anchor

#### Scenario: A rescan does not end the range
- **WHEN** Shift+Down has marked two entries, a watch `Rescan` lands, and Shift+Down is pressed again
- **THEN** three entries are marked, including the two marked before the rescan

### Requirement: Escape in an active pane clears transient state, then the selection

In a desktop pane list, `Escape` SHALL act on the first of these that applies and do nothing else: (1) close the Quick Filter bar when it is open and empty; (2) clear an active Type-to-Jump prefix; (3) clear a non-empty committed quick filter (closing its bar); (4) clear the selection through core's `select.clear` when it is non-empty. Step 4 SHALL NOT apply while `ui.keep_marks` is on. With none of these, `Escape` SHALL do nothing. An empty Quick Filter bar SHALL also close when the pane's folder changes. Modal chrome keeps its own `Escape` (cancel); the pane rule applies only while the pane list owns the keyboard. `select.clear` stays reachable from `quickthorn-cli` and the palette.

#### Scenario: Escape closes an empty filter bar before touching marks
- **WHEN** the Quick Filter bar is open and empty, entries are marked, and Escape is pressed in the list
- **THEN** the bar closes and the marks are unchanged

#### Scenario: Escape clears the selection
- **WHEN** no filter bar is open, no Type-to-Jump prefix is active, entries are marked and Escape is pressed
- **THEN** `select.clear` runs once and no entry stays marked

#### Scenario: Escape keeps marks when asked to
- **WHEN** `ui.keep_marks` is on, no filter or Type-to-Jump prefix is active, entries are marked and Escape is pressed
- **THEN** the marks are unchanged

#### Scenario: Folder change closes an empty filter bar
- **WHEN** the Quick Filter bar is open and empty and the pane navigates to another folder
- **THEN** the bar is closed in the new folder

### Requirement: Context selection matches the pointed target

Opening an item context menu SHALL resolve the target under a coherent source identity/generation snapshot in core and SHALL NOT change any mark, including hidden marks. A pointer invocation SHALL place the cursor on the pointed row. When the pointed row is marked, the menu's actions SHALL act on every mark. When the pointed row is unmarked, the menu's actions SHALL act on that row alone while the marks stay as they were. A keyboard invocation SHALL act on the marks when any exist, otherwise on the cursor row. The action scope SHALL be captured and displayed before execution, and a dialog opened from the menu SHALL keep the target it captured after the menu closes. The single-row target SHALL end when the menu closes, by an action or a dismissal; afterwards commands act on the marks again. A stale target or changed selection/context while the menu is open SHALL close or refuse the action without submitting work. Synthetic parent rows SHALL expose only applicable navigation/folder actions, SHALL never become marked and SHALL leave the marks unchanged.

#### Scenario: Marked target retains the batch
- **WHEN** alpha and charlie are marked and charlie is right-clicked
- **THEN** the menu identifies two selected items and Copy acts on exactly alpha and charlie

#### Scenario: Unmarked target becomes the sole target
- **WHEN** alpha and a filtered-out charlie are marked and unmarked echo is right-clicked and Copy is chosen
- **THEN** the menu identifies echo, Copy affects echo alone, and alpha and charlie stay marked while echo is not marked

#### Scenario: Dismissing the menu leaves the selection as it was
- **WHEN** alpha and charlie are marked, unmarked echo is right-clicked and the menu is dismissed with Esc
- **THEN** alpha and charlie are still marked, echo is not, the cursor is on echo, and a following Copy acts on alpha and charlie

#### Scenario: Dialog keeps the pointed row
- **WHEN** alpha is marked, unmarked echo is right-clicked, a dialog-backed action is chosen and the dialog is confirmed after the menu closed
- **THEN** the action affects echo alone and alpha stays marked

#### Scenario: Keyboard menu acts on the marks
- **WHEN** alpha and charlie are marked, the cursor is on unmarked echo and the keyboard context menu opens
- **THEN** the menu identifies two selected items and Copy acts on alpha and charlie

#### Scenario: Parent row leaves marks alone
- **WHEN** alpha is marked and the synthetic parent row is right-clicked
- **THEN** alpha stays marked and only navigation/folder actions are offered

#### Scenario: Stale menu cannot operate on replacement
- **WHEN** the listing session, target or selection changes before the menu action is chosen
- **THEN** the old action closes or refuses without affecting the replacement or newer selected set

### Requirement: Operation completion reconciles only its unchanged source selection

Accepted operations SHALL capture source membership and selection/context revisions in core. Marks SHALL remain while work is queued or running. At terminal Copy reconciliation, successfully copied source marks SHALL clear only while the originating selection/context is unchanged; failed, skipped and unprocessed sources SHALL remain marked where identity is valid. Move/Delete SHALL remove completed absent sources without erasing unrelated/newer marks. Reconciliation MUST NOT reuse EntryIds across epochs or infer object continuity solely from a basename. After normal epoch clearing, any operation-specific restoration SHALL resolve fresh verified identities; uncertain sources SHALL remain unmarked with their retryable outcome visible.

#### Scenario: Successful copy clears its marks
- **WHEN** a two-item copy completes with no intervening selection/context change
- **THEN** both copied source marks clear only after success

#### Scenario: Partial copy retains retryable sources
- **WHEN** one selected item succeeds and another fails or is skipped
- **THEN** only the successful source is cleared and verified remaining sources stay marked

#### Scenario: Newer input wins
- **WHEN** the user changes marks while a job runs or another job already reconciles a newer revision
- **THEN** completion does not overwrite that newer selection

#### Scenario: Replaced source is not restored
- **WHEN** a rescan assigns new IDs and an old failed source is replaced by a different object with the same name
- **THEN** the replacement is not automatically selected and the retryable outcome remains available

### Requirement: Previous copy selection can be explicitly restored

Core SHALL retain at most one previous completed-copy selection per tab and expose a Restore previous selection command. It SHALL replace marks only on explicit invocation and only with surviving verified sources from the still-valid source context. Navigation or generic refresh SHALL invalidate the snapshot; unavailable or ambiguous snapshots SHALL refuse with a reason. This command SHALL NOT mutate files or change global Undo history.

#### Scenario: Restore after successful copy
- **WHEN** copy clears unchanged source marks and Restore previous selection is invoked in the same valid view
- **THEN** the surviving copied source set is selected again without any file job

#### Scenario: Restore cannot select replacements
- **WHEN** navigation, generic rescan or source replacement invalidates the saved set
- **THEN** restore is unavailable or refuses rather than applying old EntryIds

#### Scenario: Source replacement before completion reconciliation
- **WHEN** Copy completes and a captured source is replaced within the same epoch before completion reconciliation, even with identical displayed metadata
- **THEN** Restore admits only surviving sources whose submission-time row identity still matches, never the replacement

#### Scenario: Latest Copy has no surviving restore sources
- **WHEN** a later Copy's proven sources no longer have valid original identities at completion reconciliation
- **THEN** its empty restore snapshot replaces any older Copy snapshot, so Restore cannot resurrect an unrelated earlier set

### Requirement: Selection resets on navigation and survives a rescan

Selection and cursor MUST be cleared when a tab navigates to a different
path, because `EntryId`s are only stable within one directory's listing
session. A watch `Rescan` does not reassign the ids of surviving entries (see
`listing-engine`), so it MUST NOT clear the selection or the cursor: marks on
entries that still exist stay marked, the cursor stays on its entry, and only
marks on entries the rescan found gone drop out, exactly as they do for an
in-place `Deleted` patch.

The enumeration-epoch guard stays as a defence for any future path that does
reassign ids. A reader that resolves cursor or selection while the tab's
enumeration epoch differs from its listing session's MUST treat them as absent
rather than resolving ids that belong to the superseded enumeration. `EntryId`
carries no generation tag, so a superseded id does not fail on its own — it
silently names whatever entry now occupies that numeric slot, which is why the
epoch, and not the id, is what a reader must check (ADR-0011). The bounded
list-window query SHALL reconcile the queried tab against its session's
enumeration epoch exactly as the command path does before answering.

#### Scenario: Navigation clears selection

- **WHEN** a tab with a non-empty selection navigates to another directory
- **THEN** the selection is empty

#### Scenario: Rescan keeps the selection of surviving entries

- **WHEN** three entries are selected, the cursor is on a fourth, and a watch
  `Rescan` re-enumerates the tab's directory in which one of the selected
  entries is gone
- **THEN** the two surviving selected entries are still selected, the cursor
  is still on the fourth entry, and the gone entry is not selected

#### Scenario: A relative move after a rescan starts from the cursor

- **WHEN** the cursor is on view row 40, a watch `Rescan` re-enumerates the
  tab's directory without removing that entry, and `cursor.down` runs before
  any other command
- **THEN** the cursor lands on the row after the one it was on, not on the
  first row or the parent entry

### Requirement: Clean full-selection operations reconcile consistently at any selection size
A clean successfully completed copy of a captured whole selection SHALL clear its proven source marks independent of the bounded per-item reconciliation window. This SHALL require proof that the job captured that exact selection revision and listing context. Newer user selection/context changes SHALL win. Partial, skipped, failed or cancelled work SHALL clear only individually proven captured sources and SHALL NOT infer complete success from a count alone.

#### Scenario: Large clean copy clears its captured marks
- **WHEN** a copy of the complete selected source set succeeds beyond the per-item capture bound
- **THEN** its unchanged originating selection clears just as a small clean selection does

#### Scenario: Newer selection and incomplete outcomes remain protected
- **WHEN** the user changes selection while work runs or the job skips/fails/cancels
- **THEN** no aggregate clearing removes unproven or newer marks

### Requirement: Same-extension selection adds or removes matching files
Quickthorn SHALL expose `select.same_extension` and `select.deselect_same_extension`. Using the active view's cursor entry, if the cursor is a regular file, `select.same_extension` SHALL add every regular file in the current view sharing the cursor's extension to the selection, and `select.deselect_same_extension` SHALL remove them. Matching SHALL use the same extension derivation as the listing `Ext` column and SHALL never select `..` or directories. Invoking either command when the cursor is `..` or a directory SHALL refuse with a typed error without mutating selection.

#### Scenario: Select same extension adds matching files to existing marks
- **WHEN** `notes.md` is already selected, the cursor is on `a.rs`, and `select.same_extension` runs in a view containing `a.rs`, `b.rs`, `dir.rs/` (directory), and `notes.md`
- **THEN** `a.rs`, `b.rs`, and `notes.md` are selected while `dir.rs/` remains unselected

#### Scenario: Deselect same extension removes only matching files
- **WHEN** `a.rs`, `b.rs`, and `notes.md` are selected, the cursor is on `a.rs`, and `select.deselect_same_extension` runs
- **THEN** `notes.md` remains selected and `a.rs` and `b.rs` are deselected

#### Scenario: Cursor on directory or parent row is refused
- **WHEN** the cursor is on `..` or a directory and `select.same_extension` runs
- **THEN** the command fails with a typed error and existing selection marks are unchanged
