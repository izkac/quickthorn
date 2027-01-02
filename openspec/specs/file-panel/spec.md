# file-panel Specification

## Purpose
Display a bounded window of files and folders in each pane, with recognizable icons, navigation, selection and layout controls that stay responsive as entries change.

## Requirements

### Requirement: The panel reads a bounded window, never a directory
The file panel SHALL request only the rows it can display plus a bounded overscan, via `Query::ListWindow`, and SHALL re-request as the viewport moves. The number of rows crossing the IPC boundary MUST be a function of viewport size, never of directory size.

Virtualizing only the DOM while transferring a whole directory would satisfy the eye and miss the point: ADR-0002 bounds the *transfer*, because a 100k-entry directory and a 10-entry one must cost the frontend the same.

#### Scenario: A large directory transfers no more than a small one
- **WHEN** the panel displays a directory of 100,000 entries and one of 10, at the same viewport size
- **THEN** the number of rows requested per query is the same in both cases

#### Scenario: Scrolling re-queries rather than growing the window
- **WHEN** the user scrolls through a large directory
- **THEN** each query requests a window of bounded size, and the rendered node count stays bounded

#### Scenario: Rapid paging prefetches in its direction of travel
- **WHEN** held PageUp or PageDown input advances by successive viewports
- **THEN** the panel requests direction-biased windows before the mounted rows are exhausted, each request remains at or below 200 rows, and no unfetched strip is exposed

### Requirement: Events invalidate; the panel re-queries
The panel SHALL treat `ListingUpdated` as an instruction to re-query, and MUST NOT accept row content over the event channel. A missed event MUST be recoverable by re-querying.

#### Scenario: A directory change refreshes the panel
- **WHEN** a watched directory changes while the panel is displaying it
- **THEN** the panel re-queries and renders the new content

#### Scenario: A missed event is recoverable
- **WHEN** the panel misses an event and subsequently re-queries
- **THEN** it renders current state, with nothing reachable only through the event stream

### Requirement: Two panes, tabs, and one active pane
The panel layer SHALL render two panes, each with its own tab set, and exactly one active pane at a time. Panes and tabs SHALL be addressed by the opaque identifiers the API uses, never by path.

#### Scenario: The active pane receives commands
- **WHEN** a navigation command is dispatched
- **THEN** it applies to the active pane's active tab, and the other pane is unaffected

#### Scenario: Switching panes changes the target
- **WHEN** the user switches the active pane and dispatches the same command again
- **THEN** it applies to the newly active pane

#### Scenario: Tabs are independent
- **WHEN** one tab navigates to a different directory
- **THEN** the other tabs' directories, cursors and selections are unchanged

### Requirement: The cursor and selection render what core holds
The panel SHALL render cursor position and per-entry selection from the state core reports, and SHALL NOT compute either locally.

#### Scenario: Selection rendered matches core
- **WHEN** entries are selected through the selection commands
- **THEN** the rows the panel marks as selected are exactly those core reports as selected

#### Scenario: The cursor survives a sort
- **WHEN** the sort order changes
- **THEN** the cursor still marks the same entry, as core reports it

### Requirement: The panel dispatches implemented file operations
The file panel SHALL dispatch copy, move, rename, make-directory, create-file, permanent-delete, and trash commands through the shell bridge to the attached operation engine.

The reachable desktop bindings SHALL be F5 for copy, F6 for move, Shift+F6 for rename, F7 for make-directory, Shift+F4 for create-file, F8 and Delete for trash, and Shift+Delete for permanent delete.

Create-file SHALL collect a name through the same name-prompt path as make-directory before dispatch.

#### Scenario: A write binding submits work
- **WHEN** a valid file-operation binding is pressed while the engine is attached
- **THEN** the registered command reaches the engine and submits a job whose state is visible through the queue UI

#### Scenario: Trash chords submit a trash job
- **WHEN** F8 or Delete is pressed with a valid selection while the engine is attached
- **THEN** `file.trash` submits a trash job rather than a permanent delete

#### Scenario: Permanent delete remains Shift+Delete
- **WHEN** Shift+Delete is pressed
- **THEN** `file.delete_permanent` is dispatched

#### Scenario: Shift+F4 prompts then creates
- **WHEN** Shift+F4 is pressed, a name is supplied, and the engine is attached
- **THEN** `file.create` submits a create-file job for that name under the active pane path

### Requirement: The shell consumes events by subscription, not by polling
The shell SHALL obtain its events through an owned subscription that it pumps on its own thread, and SHALL NOT poll the workspace on a timer to drain them.

The polling loop it previously ran existed only because the event channel could not be moved off the workspace's borrow, recorded as a finding at the time. The workspace now offers a movable subscription, and leaving the workaround in place would mean carrying the cost of a problem that no longer exists — while `ARCHITECTURE.md` avoids polling everywhere else.

#### Scenario: No timed drain remains
- **WHEN** the shell's event path is inspected
- **THEN** it waits on a subscription and contains no interval-driven drain of the workspace

#### Scenario: A change still reaches the panel
- **WHEN** a watched directory changes underneath a pane
- **THEN** the panel refreshes, as it did under the polling loop

#### Scenario: Events and commands do not block each other
- **WHEN** the shell is waiting for its next event
- **THEN** a command or query dispatched from the UI still runs without waiting for an event to arrive

### Requirement: The panel keeps the cursor in view
When the core-reported cursor index moves within the same listing, the file panel SHALL keep the viewport fixed while the cursor remains inside a symmetric one-row safe region. When the cursor crosses that region, the panel SHALL move by only the minimum distance needed to leave one full row visible beyond the cursor in its direction of travel, whenever the listing boundary and viewport height allow it. A one-row cursor move MUST NOT move the viewport by more than one row or in the opposite direction. Reversing direction while the cursor remains in the safe region MUST NOT move the viewport. The panel SHALL reduce the margin only where a listing boundary or short viewport makes one context row impossible. Initial or changed-listing projections SHALL use the same minimum-movement rule, and manual scrolling without a cursor change MUST NOT snap back to the cursor. Keyboard cursor following MUST be immediate rather than animated.

#### Scenario: Cursor moves freely inside the safe region
- **WHEN** the core cursor moves to another row with at least one full visible row above and below it
- **THEN** the panel leaves scrollTop unchanged

#### Scenario: Downward navigation follows by minimum movement
- **WHEN** a one-row downward cursor move crosses the bottom one-row safe edge and a later row exists
- **THEN** scrollTop increases by exactly one row and leaves one full row below the cursor

#### Scenario: Upward navigation follows by minimum movement
- **WHEN** a one-row upward cursor move crosses the top one-row safe edge and an earlier row exists
- **THEN** scrollTop decreases by exactly one row and leaves one full row above the cursor

#### Scenario: Direction reversal does not reanchor the viewport
- **WHEN** the cursor reverses direction by one row while remaining inside the safe region
- **THEN** scrollTop remains unchanged and the viewport does not jump opposite to the cursor

#### Scenario: Listing boundaries collapse the margin
- **WHEN** the cursor approaches the first or last entry and one context row does not exist beyond it
- **THEN** scrollTop stays within the listing's legal range and the cursor remains visible

#### Scenario: Short panes keep a valid cursor region
- **WHEN** the viewport cannot fit the cursor row plus two context rows
- **THEN** the panel reduces the top and bottom margins symmetrically so the cursor row remains visible

#### Scenario: Changed listing uses minimum movement
- **WHEN** an initial or changed-listing projection reports a cursor
- **THEN** the panel reveals that cursor with minimum movement rather than forcing it to a fixed anchor

#### Scenario: Manual scroll with unchanged cursor remains stable
- **WHEN** a bounded window refresh reports the same cursor in the same listing after manual scrolling
- **THEN** scrollTop remains at the manual position

#### Scenario: Keyboard following is immediate
- **WHEN** rapid or held Arrow input produces successive core cursor projections
- **THEN** each required viewport adjustment is applied directly without a queued scroll animation

#### Scenario: Page keys keep the cursor at the directional safe edge
- **WHEN** PageDown or PageUp is pressed repeatedly away from a listing boundary
- **THEN** the cursor remains at the bottom or top one-row safe edge respectively while the viewport advances, with one unambiguous cursor outline

### Requirement: Cursor-only updates do not remount the panel from a workspace refetch
Moving the cursor or toggling selection SHALL update the rendered window without requiring a full workspace resource remount. Path-changing and listing-mutating commands MAY still refresh the workspace snapshot.

#### Scenario: Arrow-key cursor move refreshes rows without remounting the shell layout
- **WHEN** the user presses Down and core advances the cursor
- **THEN** the panel shows the new cursor row and does not recreate the pane chrome solely to apply that update

### Requirement: The mouse places the cursor
A plain single click on a row SHALL dispatch `cursor.to` with that row's view index; when the click lands in the inactive pane, the shell SHALL switch the active pane first because the index-addressed command acts on core's active pane. A Ctrl-click SHALL dispatch core's toggle-at-index selection command. A Shift-click SHALL dispatch core's inclusive range-to-index command, with Ctrl+Shift requesting additive range behavior. A double-click SHALL dispatch shared `file.activate` with the clicked row’s source identity, generation, view index and, when the row has one, its entry token so core validates the target and places its cursor coherently. With an entry token, a listing that changed since the row was drawn SHALL still activate that object wherever it now sits, and SHALL refuse when no row carries the token. The synthetic parent row SHALL be checked by source identity only: it stays pinned at index 0, so a listing that changed since it was drawn (the generation moved on) SHALL NOT refuse a double-click on it. It SHALL activate that one item exactly once, independent of marked batch sources. Rapid clicks on the parent row without moving the mouse SHALL go up once for every two clicks, although the browser reports a double-click only for the second click; on other rows, clicks after the second SHALL NOT activate again. Checkbox, menu and active editor events SHALL NOT also activate the row.

Pointer hover alone MUST remain visually passive: it SHALL NOT add a row highlight or change the core cursor, selection, or active pane. Keyboard navigation MUST continue to show one unambiguous core cursor while the pointer remains over any row.

The frontend MUST forward the index and modifier intent but MUST NOT hold a range anchor, entry identity, cursor, selection, or input-modality state locally. Row DOM nodes SHALL be position-keyed, so a re-fetched window updates row contents without re-creating the nodes.

#### Scenario: Hover then keyboard navigation keeps one cursor
- **WHEN** the pointer remains over a non-cursor row and the user navigates with Arrow Up or Arrow Down
- **THEN** only the core-reported cursor row is visually marked as the cursor and the hovered row receives no separate highlight

#### Scenario: Click places the cursor
- **WHEN** the user clicks a row in the active pane without a selection modifier
- **THEN** the cursor lands on that row and existing selection membership is unchanged

#### Scenario: Double-click on a row in a changing folder
- **WHEN** the user double-clicks a folder row after the listing changed and moved that row since it was drawn
- **THEN** core enters the double-clicked folder, not whatever now sits at the drawn index

#### Scenario: Double-click on the parent row in a changing folder
- **WHEN** the user double-clicks the parent row after the folder's listing changed since the row was drawn
- **THEN** the pane goes up one folder instead of refusing a stale generation

#### Scenario: Rapid clicks on the parent row
- **WHEN** the user clicks the parent row six times quickly without moving the mouse
- **THEN** the pane goes up three folders

#### Scenario: Click in the inactive pane switches first
- **WHEN** the user clicks a row in the inactive pane
- **THEN** that pane becomes active before the corresponding cursor or selection command runs

#### Scenario: Ctrl-click toggles through core
- **WHEN** the user Ctrl-clicks a visible row
- **THEN** core reports the row's toggled selection state and the cursor on that row

#### Scenario: Shift-click selects through core
- **WHEN** the user Shift-clicks a visible row with a resolvable cursor anchor
- **THEN** core reports the inclusive range selected and the cursor on the clicked row

#### Scenario: Double-click enters the directory
- **WHEN** the user double-clicks a directory row
- **THEN** the pane navigates into it and the cursor lands on its first row

#### Scenario: Double-click opens an ordinary file once
- **WHEN** an ordinary local file is double-clicked while other files are marked
- **THEN** only the clicked file is handed to its associated application once and unrelated marks remain

#### Scenario: Double-click launches a runnable file once
- **WHEN** a runnable file is double-clicked
- **THEN** shared activation launches that target once using platform rules

### Requirement: The panel distinguishes empty, loading, and failed

The file panel SHALL render three visibly distinct states for a directory
with no rows: still-loading (`WindowResult.complete = false`), empty
(`complete = true` with zero rows), and failed (the window query errored).
The empty state SHALL use the shared empty-state pattern (icon, one-line
title, one-line hint) rather than a bare zero-row listing.

The panel's own long-standing comment flags that a partial listing is
indistinguishable from an empty directory; the wire already carries
`complete`, so rendering it is a presentation fix, not a protocol change.

#### Scenario: Empty directory says so

- **WHEN** a tab's enumeration is complete and contains zero entries
- **THEN** the panel shows the empty-directory state instead of a blank
  listing

#### Scenario: Loading remains distinguishable from empty

- **WHEN** a tab's enumeration is still streaming and no rows have landed
- **THEN** the panel shows the still-reading indicator, not the empty state

#### Scenario: Failure stays loud

- **WHEN** the window query fails
- **THEN** the panel shows the error message, not the empty state

### Requirement: Tab labels activate opaque tabs
Each rendered tab label SHALL be an actionable native control that dispatches direct activation with the tab's opaque id. Its close action SHALL remain separately named and MUST NOT activate the tab before closing it.

#### Scenario: Click activates a background tab
- **WHEN** the user clicks a background tab label
- **THEN** core reports that tab and its owning pane active

#### Scenario: Close does not activate first
- **WHEN** the user clicks the close control on a background tab
- **THEN** that tab closes without first changing the active tab or active pane

### Requirement: File panes match the approved workspace references
Both panes SHALL match the measured tabs, path/filter, headers, rows and footer of the Daylight/Night images using shared tokens and bounded core snapshots. Name text SHALL lead metadata; file-type color SHALL concentrate in existing themed icons. Active/inactive, selected/unselected, cursor/selected-cursor, hover and keyboard-focus states SHALL remain distinguishable, with blue selection and brass active cursor.

#### Scenario: Cursor is independent of selected files
- **WHEN** two rows are selected and the cursor moves to another row
- **THEN** only selected rows keep selection fill while the cursor row has its distinct outline; selection is unchanged.

#### Scenario: Inactive pane keeps state
- **WHEN** focus switches to the opposite pane
- **THEN** the former pane retains readable selection and cursor state with distinct inactive styling.

#### Scenario: Presentation changes stay bounded
- **WHEN** themes, density or icon size change on a large directory
- **THEN** no full-directory frontend state, new enumeration, per-file metadata probe or row animation is introduced.

### Requirement: Panel chrome renders core-owned sort and path state
Each file panel SHALL preserve its existing virtualized list/listbox semantics and render a native sort-button group labelled for that pane with Name, Ext, Size, and Modified buttons. Every button SHALL expose `aria-pressed`, an accessible label naming key and current direction, and a visible direction indicator; `aria-sort` MUST NOT be used. Breadcrumbs SHALL be labelled pane-specific `nav` landmarks built from `PaneChromeSnapshot`, with the current crumb carrying `aria-current="location"`. Pane chrome SHALL expose a compact pane-labelled clockwise refresh action, directly or through its pane menu, that names the existing `Ctrl+R` shortcut. Activating either pane's button SHALL address that pane's exact active tab through the workspace-wide `CoreCommandGateway`, dispatch registered `nav.refresh`, and publish only that pane's fresh bounded chrome and listing projection; it MUST NOT depend on which pane was focused before activation. In its footer below the listing, each pane SHALL render one compact fixed-height capacity readout from the same live `PaneChromeSnapshot`, outside the virtualized listing rows. The desktop SHALL start one drive-cache hydration after mounting without holding its workspace lock during native probing, show a pending state until that request settles, and then trigger the existing chrome-only refresh for both panes. Header actions dispatch registered `view.sort {key}` and breadcrumb actions dispatch typed navigation through the gateway. Extension sort SHALL be visibly represented on its own Ext button.

#### Scenario: Header toggles core sort with valid semantics
- **WHEN** a user activates a visible sort button
- **THEN** core toggles its sort through the gateway, row order refreshes, exactly one active button is pressed, and its name and visible indicator expose current direction without `aria-sort`

#### Scenario: Breadcrumb is typed and current location is identified
- **WHEN** a user inspects and activates a parent breadcrumb
- **THEN** the pane-labelled navigation has one current-location crumb and dispatches that parent's typed target

#### Scenario: Network location identity lives on the first crumb
- **WHEN** a pane is showing a named non-local location
- **THEN** the first breadcrumb carries that location's provider glyph and nickname as one trail, with no separate provider chip beside the path

#### Scenario: Either pane can refresh its own view
- **WHEN** the user activates the refresh button in the inactive pane
- **THEN** the desktop activates that pane's exact current tab, dispatches `nav.refresh`, and publishes its fresh bounded view without refreshing the other pane or adding a history entry

#### Scenario: Known capacity is glanceable and accessible
- **WHEN** a pane snapshot contains a nonzero total and available byte pair
- **THEN** its footer shows a bounded used-space meter and binary-formatted available/total copy once, the accessible meter label names used, free, and total values, and the value is not exposed as a live announcement

#### Scenario: Active and inactive panes preserve visual hierarchy
- **WHEN** both panes show known capacity and keyboard focus changes panes
- **THEN** both capacity meters retain the approved blue role while the active pane is distinguished by its separate brass focus indicator, with no animation or added interaction

#### Scenario: Narrow panes retain the most useful value
- **WHEN** a pane crosses the existing narrow container threshold
- **THEN** its footer keeps available-space copy, hides optional total copy before clipping, and retains the meter where it fits without changing footer height

#### Scenario: Startup capacity hydrates without blocking the workspace
- **WHEN** the desktop opens with a cold drive cache and the native probe remains blocked
- **THEN** both panes and unrelated workspace queries remain usable, and absent-capacity footers show muted `Checking space…` in their fixed-height rows

#### Scenario: Startup hydration refreshes both panes automatically
- **WHEN** the startup drive probe publishes capacity for the mounted location
- **THEN** both panes reread cache-only chrome and show known capacity without the user opening the Locations menu

#### Scenario: Unknown capacity after hydration preserves pane alignment
- **WHEN** startup hydration has settled and one pane still has no capacity object
- **THEN** that pane shows muted `Space unavailable` with no fabricated meter in the same fixed-height footer, leaving both panes' quick filters and listing headers vertically aligned

#### Scenario: Invalid and zero arithmetic remains truthful
- **WHEN** total bytes are zero or available bytes exceed total bytes
- **THEN** the footer formats the raw known values, clamps computed used bytes at zero, and renders no misleading determinate fill

### Requirement: Quick filter reflects committed core state and exact window count
Each panel SHALL provide a pane-specifically labelled native search input whose draft is only an edit buffer. Live input commits through typed `SetFilter` via an atomic addressed gateway unit; successful chrome refresh supplies committed filter, while `N matches` comes solely from the exact `WindowResult` supplying displayed rows/lifecycle. Each pane SHALL have one polite match/status live region that suppresses unchanged duplicate announcements. Escape clears through core and returns focus to that pane's row scroller. No denominator, chrome total, or extra scan is allowed.

#### Scenario: Live filter updates bounded rows and count
- **WHEN** the newest filter commits
- **THEN** the panel displays its committed pattern, bounded rows, and total from one fresh `WindowResult`

#### Scenario: Duplicate status does not chatter
- **WHEN** refetch yields the same match/status message as already announced
- **THEN** the pane's sole polite live region does not announce it again

#### Scenario: Escape clears and returns row focus
- **WHEN** the labelled search input has focus and Escape is pressed
- **THEN** core commits empty filter, chrome/window refresh, and focus returns to that pane's row scroller

### Requirement: Listing lifecycle stays visible and truthful
Panel presentation SHALL derive Streaming, Slow, Stalled, Cancelled, Failed,
rows, and total from one existing bounded `WindowResult`; failure/listing error
SHALL win over stale rows and use an alert, Slow SHALL differ from ordinary
Streaming, and Complete SHALL select ready or empty. Nonfailure match/status
uses the pane's one polite region.

Stalled and Cancelled MUST NOT be presented as failures: neither carries a
listing error, and presenting either through the error alert would report a
wait or a user action as a fault.

#### Scenario: Failure wins over landed rows
- **WHEN** `WindowResult` reports Failed or listing error after rows land
- **THEN** the panel presents an alert rather than implying completion

#### Scenario: Slow and streaming remain distinct
- **WHEN** enumeration is Slow or incomplete Streaming
- **THEN** the panel presents the corresponding status without claiming completion

#### Scenario: Stalled is not an error
- **WHEN** `WindowResult` reports the stalled phase
- **THEN** the panel presents the stalled status and working indicator, and does not render the error alert

#### Scenario: Cancelled is not an error
- **WHEN** `WindowResult` reports the cancelled phase
- **THEN** the panel presents a cancelled status with retry, and does not render the error alert

#### Scenario: Slow empty directory reads as empty
- **WHEN** enumeration completes with zero rows after having passed the stall threshold
- **THEN** the panel presents its empty-directory state rather than any error or wait state

### Requirement: Rows drag the chosen set to the opposite pane
The desktop file panel SHALL expose each rendered file or directory row as an in-app drag source and the opposite pane as a valid drop target. A valid internal drop SHALL target a hovered real child directory, or the destination pane's current active directory over background or an ordinary file. A synthetic parent row SHALL refuse the drop. The captured destination SHALL be validated against its listing/session and current target identity before submission; stale or replaced targets SHALL refuse rather than redirect to the pane root. Internal same-pane drops SHALL NOT submit work. External OS file imports and native exports SHALL follow the `file-interchange` capability.

The internal drag SHALL use the existing chosen-set rule: a non-empty core selection takes precedence; otherwise the dragged row is used after its current view index is resolved by core. Default and Ctrl-modified internal drops SHALL copy, Shift-modified drops SHALL move, and Ctrl SHALL win when both modifiers are held.

#### Scenario: Unselected state copies the dragged row
- **WHEN** the selection is empty and a rendered row is dragged to the opposite pane without Shift
- **THEN** the row is resolved through core and `file.copy` targets the highlighted child directory or pane directory according to the drop position

#### Scenario: Existing selection remains the chosen set
- **WHEN** one or more entries are selected and any rendered row is dragged to the opposite pane
- **THEN** the existing selected set is submitted through the same selection-or-cursor rule used by F5/F6

#### Scenario: Shift changes the operation to move
- **WHEN** a valid cross-pane drop ends with Shift held and Ctrl not held
- **THEN** `file.move` is submitted instead of `file.copy`

#### Scenario: Invalid sources and targets do no work
- **WHEN** an internal drag is malformed or dropped in its source pane, or an external drag fails file-interchange validation
- **THEN** no file-operation job is submitted

#### Scenario: Hovered child is the actual destination
- **WHEN** new.txt is dropped over the opposite pane’s child directory
- **THEN** the queued result is destination/child/new.txt rather than destination/new.txt

#### Scenario: Replaced destination does no work
- **WHEN** the highlighted child directory is replaced or its pane navigates before drop acceptance
- **THEN** the drop refuses and no fallback transfer to the pane root is submitted

### Requirement: Drag feedback is truthful and temporary
During an accepted in-app drag, the destination pane SHALL visibly identify the exact child directory or pane directory being targeted and the current Copy or Move effect using existing theme tokens without moving the pane or row layout. The feedback SHALL clear after drop, cancellation, drag end, refusal, or failure. The desktop SHALL keep F5/F6 as the keyboard-equivalent copy/move path.

#### Scenario: Modifier feedback matches the committed command
- **WHEN** the pointer enters or changes modifiers over a valid destination pane
- **THEN** the pane highlights the actual child directory or pane directory and displays the same Copy or Move effect that a drop would submit

#### Scenario: Feedback clears on every terminal path
- **WHEN** a drag ends by success, cancellation, refusal, or error
- **THEN** neither pane remains marked as a drag destination

### Requirement: Remote provider identity is unmistakable in pane chrome
Core SHALL label an SFTP pane with the longest matching mounted remote Location label.
A saved connection mount SHALL use its nickname; a direct SFTP mount SHALL use a
core-owned `user@host` identity with a non-default port when needed. The desktop SHALL
show that identity on the first breadcrumb (provider glyph plus nickname) for Network
and Sftp kinds using existing theme tokens, with no standalone provider chip beside
the path, while retaining quiet treatment for local/system locations. The frontend
MUST NOT compose or parse server identity.

#### Scenario: Saved SFTP pane names connection
- **WHEN** a pane browses beneath an SFTP mount created from saved connection `work-box`
- **THEN** its provider kind is Sftp and its visible provider label is `work-box`

#### Scenario: Direct SFTP pane names server
- **WHEN** a pane browses beneath a direct SFTP mount for `alice@nas.local` on the default port
- **THEN** its provider label is `alice@nas.local` rather than the constant `SFTP`

#### Scenario: Remote families are accented
- **WHEN** pane chrome reports Network or Sftp provider kind
- **THEN** its first breadcrumb uses a remote-family accent that remains readable in shipped light and dark themes

#### Scenario: Local first crumb stays quiet
- **WHEN** pane chrome reports System or Local provider kind
- **THEN** its first breadcrumb retains the existing muted hierarchy

### Requirement: Listing-event storms do not disturb unchanged panes

A refresh of the workspace snapshot SHALL NOT force a bounded-window refetch
in a pane whose tab revision and listing total are unchanged **by value** —
snapshot object identity alone is not a reason to re-query. The
whole-workspace snapshot refresh the shell performs on listing-invalidation
events SHALL be single-flight with at most one queued trailing rerun, so a
stream of invalidation events (a large directory enumerating in batches)
collapses to a bounded number of workspace queries rather than one per event.

While one tab streams a large enumeration, a visible pane showing a different
tab SHALL keep rendering its cursor and selection without interruption: its
window queries are not forced by the stream, and (with the reconciling
list-window query in `selection-model`) a rescan-moved epoch no longer
answers blank frames between reconciliations.

#### Scenario: An unchanged pane fetches nothing during a storm

- **WHEN** listing-invalidation events for one tab arrive in a burst and the
  other pane's tab revision and total do not change value
- **THEN** the other pane issues no forced bounded-window refetch for those
  events

#### Scenario: Workspace refreshes coalesce under a burst

- **WHEN** many listing-invalidation events arrive while one workspace
  snapshot query is already in flight
- **THEN** at most one further snapshot query is queued and runs after it,
  rather than one query per event

#### Scenario: The visible cursor does not blink during background streaming

- **WHEN** a background tab streams a 100k-entry enumeration to completion
- **THEN** the visible pane's cursor and selection highlight render
  continuously — no frame shows them absent because of the stream

### Requirement: A quiet in-panel indicator shows that a listing is progressing
The panel SHALL present a small indeterminate indicator centred in the affected
pane's file-list viewport from the initial Loading or Streaming phase through
Slow and Stalled. It SHALL remain visible until enumeration reaches Complete,
Failed, or Cancelled, so a pane never looks blank while its directory is being
read.

The indicator SHALL be visually bounded and unobtrusive rather than stretching
across or displacing the pane. Rows that land before completion SHALL remain
visible beneath the centred overlay. Motion SHALL be limited to the indicator
and SHALL become static under `prefers-reduced-motion`.

#### Scenario: Indicator appears while a listing is unfinished
- **WHEN** enumeration is Loading, Streaming, Slow, or Stalled
- **THEN** the panel renders the indeterminate working indicator

#### Scenario: Indicator remains until a terminal outcome
- **WHEN** rows land while enumeration is still unfinished
- **THEN** the panel retains the rows and continues presenting the centred indicator until Complete, Failed, or Cancelled

#### Scenario: Terminal listing shows no indicator
- **WHEN** enumeration is Complete, Failed, or Cancelled
- **THEN** the panel does not render the working indicator

#### Scenario: Reduced motion suppresses animation
- **WHEN** the working indicator is rendered and reduced motion is preferred
- **THEN** the indicator presents without animation while remaining visible

### Requirement: A stalled listing can be cancelled from the pane
The panel SHALL present a Cancel control whenever enumeration is Stalled or an initial directory read is active. It SHALL NOT present it in other states. Activating it SHALL dispatch the typed cancel-listing command for that pane's active tab.

The Cancel control SHALL sit with the centred loading presentation rather than occupying the full pane width or displacing the file list.

Cancel SHALL be reachable as a pane control only; this requirement adds no command registry entry and no key binding.

#### Scenario: Cancel is available throughout initial reading
- **WHEN** an initial directory enumeration is Loading, Streaming, Slow or Stalled
- **THEN** the pane presents Cancel alongside its reading state

#### Scenario: Cancel appears only when stalled
- **WHEN** enumeration is Streaming or Slow and no initial directory read is active
- **THEN** no Cancel control is presented

#### Scenario: Cancel dispatches the typed command
- **WHEN** initial reading or a stalled enumeration has its Cancel control activated
- **THEN** the panel dispatches the cancel-listing command addressed to that pane's active tab

### Requirement: Failed and cancelled listings offer retry
The panel SHALL present a Retry control in both the Failed and Cancelled states.
Activating it SHALL re-open the pane's active tab through the existing refresh
path, so a user who hit a provider error or cancelled a slow share can try again
without leaving the pane.

The Failed state SHALL present its typed listing error alongside Retry rather
than the error text alone.

#### Scenario: Retry offered after a provider failure
- **WHEN** the panel is in the Failed state
- **THEN** it presents the listing error together with a Retry control

#### Scenario: Retry offered after a cancel
- **WHEN** the panel is in the Cancelled state
- **THEN** it presents a Retry control

#### Scenario: Retry re-opens the tab
- **WHEN** the Retry control is activated
- **THEN** the panel issues the existing pane refresh, replacing the failed or cancelled listing with a fresh enumeration

### Requirement: A cancelled listing offers a safe way back
The Cancelled state SHALL remain in the current pane, retain any rows that had
already landed, and present a quiet centred "Loading stopped" state with Retry
and Back actions. Back SHALL use the existing addressed `nav.history_back`
command so it returns to the previous directory when one exists. If the tab has
no back-history entry, Back SHALL safely leave the cancelled pane in place.

The panel SHALL NOT navigate automatically when Cancel is activated: an
automatic jump would discard the user's context and hide which load was
stopped.

#### Scenario: Cancel retains context and offers recovery
- **WHEN** a user cancels a stalled listing after some rows have landed
- **THEN** those rows remain visible and the centred stopped state offers Retry and Back

#### Scenario: Back returns to the previous directory
- **WHEN** a cancelled tab has a back-history entry and the user activates Back
- **THEN** the pane navigates to that previous directory through `nav.history_back`

#### Scenario: Back with no history is safe
- **WHEN** a cancelled tab has no back-history entry and the user activates Back
- **THEN** the pane remains on the cancelled directory without reporting an error

### Requirement: Deferred bounded file-type icons
For the System set, the following native resolution requirements apply. For other sets Quickthorn SHALL use scalable file and folder artwork in all layouts without requesting ordinary system type icons. Actual previews and link indicators keep precedence. The native application override SHALL be optional and restricted to eligible local entries. A folder color overrides the standard folder art.

With System selected, file rows SHALL show Quickthorn's Outline artwork immediately and replace it with the system
icon theme's artwork for the file's type. They SHALL keep the Outline artwork
whenever the theme has no icon for that type (including when the platform
returns only a generic unassociated-file sheet) or themed resolution is
unavailable.

Panes SHALL request icons at the physical pixel size a row displays, from the
icon size setting and the current display scale, and SHALL request again when
either changes. An image drawn for another size MUST NOT be shown in its place.

For ordinary file types, resolution SHALL use only names and kinds already
present in bounded listing windows, coalesce duplicate types, bound cache and
scheduled work, and ignore stale deliveries after navigation or disposal.

For visible rows in a local directory listing whose entry matches the platform's
self-iconized allowlist (such as `.exe`, `.lnk`, `.ico`, `.cur`, `.ani`, and
`.scr` on Windows; `.app` and `.icns` on macOS; `.desktop` on Linux), the panel
MAY upgrade the row asynchronously from its per-type icon to its embedded
per-file icon. Per-file icon requests SHALL be restricted to the currently
visible bounded window, batched in small bounded chunks, validated on the
backend against the owning tab and listing generation (never trusting raw
arbitrary filesystem paths from the webview), cancelled and ignored when stale
after scrolling, navigation, or disposal, and governed by explicit retained-byte
and entry caps. Neither per-type nor per-file icons SHALL add blocking listing
dependencies, whole-directory frontend state, per-entry probing for
non-allowlisted types, or row-height changes.

Falling back to bundled or per-type artwork SHALL be ordinary operation and
MUST NOT be presented to the user as an error.

#### Scenario: Icons are slow or unavailable
- **WHEN** the icon catalog or per-file embedded icon resolution is delayed or
  fails to load
- **THEN** navigation, filtering and scrolling continue with generic or
  per-type icons and no unbounded retries

#### Scenario: Many files share one type
- **WHEN** a large directory contains repeated ordinary file extensions
- **THEN** per-type resolution work is limited by the visible window's distinct
  types and the bounded cache, not directory size, and no per-file extraction
  is scheduled for those entries

#### Scenario: Listing refresh preserves resident artwork
- **WHEN** a refreshed listing generation still contains already-resolved types
  or unchanged local allowlisted entries
- **THEN** their resident artwork remains published without an intermediate
  fallback that removes and recreates the visible images
- **AND** only keys requested by the new bounded window remain in its artwork
  map

#### Scenario: Themed icons replace the bundled glyphs where available
- **WHEN** a pane lists files whose types the system icon theme can answer
- **THEN** those rows show the theme's icons, visibly distinguishing types from
  one another, while rows the theme cannot answer (including unregistered
  Windows extensions) keep Quickthorn's bundled artwork in the same row geometry

#### Scenario: Visible local executables upgrade to their embedded icons
- **WHEN** a pane displays a local directory containing visible allowlisted
  executables or shortcuts
- **THEN** each row renders immediately with its generic or per-type icon and
  upgrades asynchronously to its own embedded icon without changing row height
  or delaying directory reveal

#### Scenario: Non-local panes do not trigger per-file icon extraction
- **WHEN** a pane displays a remote location, archive, or virtual listing
  containing `.exe` or `.lnk` entries
- **THEN** those rows use only per-type or bundled artwork and never issue
  per-file embedded icon requests

#### Scenario: Navigation cancels stale per-file icon delivery
- **WHEN** a user navigates to another directory or scrolls away while a
  per-file embedded icon batch is in flight
- **THEN** the stale delivery is ignored and cannot paint icons onto the
  replacement rows

#### Scenario: A row is never left without an icon
- **WHEN** themed or embedded resolution is unavailable, still pending, or
  returns no icon
- **THEN** the row shows per-type, bundled, or generic artwork instead, with no
  empty icon cell and no error surfaced

#### Scenario: Standard directories and extensionless files reach the icon service
- **WHEN** visible rows include ordinary directories, README, Makefile or dotfiles
- **THEN** directories share one standard folder-type request carrying the already
  loaded directory kind, and extensionless names remain distinct inputs to
  filename-only type inference
- **AND** no folder path variants or extra file probes are requested

#### Scenario: Symlinks retain their link symbol
- **WHEN** a visible row is a symbolic link, including a link to a directory
- **THEN** it keeps Quickthorn's bundled link glyph without resolving target artwork

#### Scenario: Unregistered developer and binary extensions show bundled category artwork
- **WHEN** a pane displays unregistered extensions such as `.json`, `.toml`,
  `.yaml`, `.bin`, `.pak`, `.dat`, or `.exe` without a themed/embedded icon
- **THEN** Quickthorn displays recognizable bundled category artwork rather than an
  unthemed blank white page

#### Scenario: Large fallback artwork
- **WHEN** an image preview is unavailable in a tile
- **THEN** the selected pack supplies scalable artwork without enlarging a small system bitmap

#### Scenario: Display scale or icon size changes
- **WHEN** the display scale or the icon size setting changes while a request for the old size is still pending
- **THEN** the pane requests the visible types at the new size and ignores the late answer

### Requirement: Extension column reuses loaded names and existing sort
Panes SHALL show Name, Ext, Size, and Modified columns with aligned headers and cells. For files the extension SHALL be the suffix after the last non-leading dot, and Name SHALL display the filename without that suffix while the Ext column shows it beside it (Total Commander; UX-23, 2026-11-21 — this supersedes the approved images' full-filename Name cell); directories and dotfiles without another dot SHALL retain their full name and an empty extension. Full filenames SHALL remain accessible and authoritative for paths, filters, selection, and activation. Ext sorting SHALL use existing core `SortKey::Ext`, with no extra I/O, listing fields, or full-list frontend processing. The active column's sort caret SHALL sit directly after its label (`Name ↑`). A Modified cell too narrow for the full date SHALL show a compact form — `06 Sep 13:22` for the current year, `06 Sep 2025` otherwise — rather than cutting the time. When `ui.date_format` is not `standard`, the compact form SHALL be the full date in that format without the time. The Ext, Size and Modified columns SHALL be resizable by dragging their left header edge (Name takes the remainder); one set of widths SHALL apply to both panes and SHALL persist through core's typed `ui.column_widths` setting when a drag completes. A press on a column edge MUST NOT sort.

#### Scenario: Compound and hidden names
- **WHEN** the pane contains `archive.tar.gz`, `.bashrc`, `.config.json`, and a directory named `folder.d`
- **THEN** the cells follow the last non-leading dot rule for files while retaining complete directory names and exact accessible filenames

#### Scenario: Extension sort is addressed
- **WHEN** an Ext header is activated
- **THEN** the existing addressed sort gateway sorts that pane through core, preserving current stale-window guards

### Requirement: Icon size is configurable independently of row density
The pane SHALL size row icons from a configured icon-size choice that is independent of `ui.density`. Changing icon size MUST NOT change row height, disturb the fixed-height virtualized grid, or break header/cell alignment; the icon SHALL be clamped within the row box. The choice SHALL apply live, without restarting the application or re-reading the directory.

#### Scenario: Compact rows with large icons
- **WHEN** density is `compact` and the icon size is set to its largest choice
- **THEN** row height stays at the compact grid value, every column stays aligned, and the icons render at the larger size clamped within the row

#### Scenario: Changing icon size does not re-list
- **WHEN** the icon size is changed while a large directory is displayed
- **THEN** the visible rows re-render at the new size without a new directory enumeration and without losing cursor or selection

### Requirement: Selection indicators are actionable accessible controls

Each selectable row SHALL expose a named checkbox with core-reported checked state. Pointer activation SHALL toggle exactly that row through core, activate its pane and place its cursor, without invoking a second row action. Modifiers SHALL NOT turn a checkbox click into a range command; checkbox double-click SHALL NOT activate the file. Plain row clicks SHALL retain their cursor-only behavior. Keyboard access SHALL expose checkbox state and the existing core marking commands without a second local selection model.

#### Scenario: Checkbox has a distinct purpose
- **WHEN** the user clicks beta’s checkbox while alpha is marked
- **THEN** beta toggles and alpha remains marked; clicking beta’s filename instead only places the cursor

#### Scenario: Inactive checkbox acts in its own pane
- **WHEN** a checkbox in the inactive pane is clicked
- **THEN** that pane is activated and exactly its intended row toggles

#### Scenario: Checkbox cannot launch a file
- **WHEN** the user double-clicks a runnable file’s checkbox
- **THEN** no file activation or process launch occurs

### Requirement: The footer reports complete selection scope

The footer SHALL render the core whole-selection summary and distinguish hidden selected items and unknown sizes. It MUST NOT derive total selection size or count from mounted rows. An action menu or transfer prompt SHALL identify the selected target name/count consistently with the submitted source scope.

#### Scenario: Totals agree with file outcomes
- **WHEN** 10,000 selected files are copied after scrolling to the end
- **THEN** the displayed count remains 10,000 and agrees with actual affected sources

### Requirement: Ordinary file rows do not behave as text editors

Ordinary filename and metadata cells SHALL use an arrow cursor and suppress browser text selection in the shipped webview, including required WebKit-specific styling. Hover SHALL remain passive. Filename editors, path inputs and text viewers SHALL retain their appropriate text cursor and selection.

#### Scenario: Native list marking selects files only
- **WHEN** the user performs native Shift-click and Ctrl+A over ordinary rows
- **THEN** file marks change without browser text highlights, and the native pointer is an arrow

#### Scenario: Editors remain editable
- **WHEN** the user selects text in a path input or inline rename input
- **THEN** native text selection and the editing cursor remain available

### Requirement: Pane completion feedback distinguishes marks from file outcomes

The pane SHALL render core-reconciled marks and cursor, reveal a newly reconciled current item under the existing visibility policy and expose a named Restore previous selection action when available. Retryable or identity-uncertain outcomes SHALL remain discoverable through the existing job surface; the UI MUST NOT imply that an accepted job is already complete or that selection restore is file Undo.

#### Scenario: Copy completion offers selection restore
- **WHEN** a completed copy clears the unchanged source marks
- **THEN** the pane reports the new selection and makes Restore previous selection available without submitting another job

#### Scenario: Failed identity reconciliation stays honest
- **WHEN** a source cannot be safely reselected after refresh
- **THEN** the UI does not mark a guessed replacement and retains access to the job’s failed/skipped source outcome

### Requirement: Pane background clicks have explicit scope

A plain left-click on pane background SHALL activate the pane, clear marks through core (unless `ui.keep_marks` is on) and retain a valid current row. While a pane shows find results the clear removes the fed hits' marks only; the folder's own marks underneath stay for Close results. Empty panes SHALL remain keyboard-focusable. Background right-click SHALL activate the pane and open a captured current-folder menu without changing marks. The menu SHALL offer Paste, New folder, New file, Refresh, Sort and folder Properties through existing commands, disabling unavailable actions with a reason. Folder actions SHALL NOT accidentally use marked files, and stale folder contexts SHALL refuse rather than redirect.

#### Scenario: Blank left-click clears only marks
- **WHEN** the user left-clicks blank space in a pane containing marked files
- **THEN** that pane becomes active, marks clear and its existing valid cursor remains

#### Scenario: Background menu targets the folder
- **WHEN** files are marked and background Properties is chosen
- **THEN** the captured current folder is the Properties target while marks remain

#### Scenario: Empty pane supports creation
- **WHEN** an empty pane’s background menu opens
- **THEN** available creation/Paste/Refresh actions remain reachable and keyboard focus is valid

### Requirement: The right mouse button can mark files
With `ui.right_click_selects` on, a right-button click on a row SHALL toggle that row's mark on release. Dragging with the right button SHALL give every row passed the first row's new state and keep other marks. Holding the button on a row for 500 ms without dragging SHALL mark nothing and open the native Windows Explorer menu, or Quickthorn's menu where no native menu exists; releasing the held button SHALL NOT choose an item in the native menu. Shift+Right-click SHALL open Quickthorn's menu, and Shift+F10 and the Menu key SHALL open the Explorer menu. The parent row SHALL never be marked. With the setting off, right-click SHALL follow `ui.context_menu`.

#### Scenario: Click marks a file
- **WHEN** the setting is on and the user right-clicks an unmarked file
- **THEN** the file is marked, the cursor is on it and no menu opens

#### Scenario: Drag unmarks a range
- **WHEN** the user presses the right button on a marked row and drags over the next two marked rows
- **THEN** all three rows are unmarked and marks elsewhere stay

#### Scenario: Hold opens the menu
- **WHEN** the user holds the right button on a file for half a second
- **THEN** the menu for that file opens and marks are unchanged

### Requirement: Dropping files can ask first
With `ui.confirm_drop` on, a drop on a pane SHALL show whether files will be copied or moved and where, and SHALL start nothing until the user accepts. Cancel SHALL change no files. A drop from another app SHALL be acknowledged to that app before the question.

#### Scenario: Cancelled drop
- **WHEN** files are dropped on the other pane and the user chooses Cancel
- **THEN** no copy or move starts

### Requirement: Rows can show exact sizes and bracketed folders
With `ui.exact_sizes` on, the Size column SHALL show whole byte counts with digit grouping; a folder whose size was not computed SHALL still show “—”. With `ui.folder_brackets` on, folder names SHALL be drawn in square brackets without changing the name that commands, rename or assistive technology receive. With `ui.rename_selects_extension` on, an inline rename SHALL open with the whole name selected.

#### Scenario: Exact size
- **WHEN** `ui.exact_sizes` is on and a file has 1234567 bytes
- **THEN** its Size cell shows all seven digits

### Requirement: Mouse side buttons navigate the pane under the pointer

The desktop SHALL run a back or forward command when a mouse side button is released. The command SHALL act on the pane the button was pressed over, including the folder tree beside it, after activating that pane. Over shared chrome or Quick View it SHALL act on the active pane. Forward SHALL run `nav.history_forward`. Back SHALL run `nav.history_back`, or `nav.parent` when `ui.mouse_back_button` is `parent` and the pane does not show Trash, the Network list or a server's shares. The buttons SHALL NOT navigate while a dialog or menu was open at the press, or during another mouse press or drag. The webview's own page history SHALL NOT react to them.

#### Scenario: Back in the inactive pane
- **WHEN** the back button is clicked over the inactive pane
- **THEN** that pane becomes active and shows its previous folder, and the other pane keeps its folder

#### Scenario: Back goes to the parent folder
- **WHEN** `ui.mouse_back_button` is `parent` and the back button is clicked over a file list
- **THEN** the pane goes up one folder

#### Scenario: A menu is open
- **WHEN** a side button is clicked while a context menu is open
- **THEN** neither pane navigates

### Requirement: Viewport resizing preserves a previously visible current row

When resize would hide a previously visible current row, the panel SHALL reveal it with minimum movement under the existing safe-region policy and recompute viewport capacity before the next page command. A cursor intentionally offscreen through manual scrolling SHALL NOT cause a resize to snap back to it. Ordinary manual wheel scrolling SHALL retain its position with an unchanged cursor, and scrolling an inactive pane SHALL NOT change the active keyboard pane. Window requests SHALL remain bounded.

#### Scenario: Shrinking a large pane retains its current row
- **WHEN** item 10,000 is visible at 1280×800 and the window shrinks to 1024×640
- **THEN** item 10,000 remains visible and the next PageUp uses the new capacity

#### Scenario: Manual scrolling stays independent
- **WHEN** the user scrolls the inactive pane away from its current row and resizes
- **THEN** its manual position is clamped as necessary without snapping to the offscreen cursor or stealing keyboard focus

#### Scenario: Small and empty pages remain valid
- **WHEN** PageUp/PageDown run after a resize in a short or empty directory
- **THEN** movement clamps without an invalid cursor or oversized listing request

### Requirement: The pane renders the parent entry and activates it as navigation
The panel SHALL render the parent entry as the first row of a non-root
directory, drawn with the reference's up-arrow glyph in the icon column and
`..` as its name, with the Ext, Size and Modified columns empty so it does not
read like a directory whose size has not been computed. It SHALL carry no
selection checkbox. Activating it — by Enter, by double-click, or by whatever
route activates any other row — SHALL navigate to the parent directory, the
same operation `nav.parent` performs, dispatched through the one command
gateway. The cursor SHALL be able to rest on it, so keyboard navigation reaches
it exactly as it reaches content rows. The panel SHALL identify it by the wire
flag, never by its name.

#### Scenario: Clicking or pressing Enter goes up one level
- **WHEN** the cursor is on the parent entry and the user presses Enter, or double-clicks the row
- **THEN** the pane navigates to the parent directory through the existing gateway, identically to invoking `nav.parent`

#### Scenario: Keyboard reaches it like any other row
- **WHEN** the cursor is on the first content row and the user presses Up
- **THEN** the cursor moves onto the parent entry rather than stopping at the top of the content

#### Scenario: Entering a folder starts on the parent entry
- **WHEN** the user enters a non-root directory
- **THEN** once its listing settles the cursor rests on the parent entry, as in Total Commander; in a root directory it rests on the first content row

#### Scenario: It is drawn as navigation, not as a directory
- **WHEN** a non-root directory is rendered
- **THEN** the first row shows the up-arrow glyph and `..` with empty Ext, Size and Modified cells and no selection checkbox

### Requirement: The parent entry is never a target
The panel SHALL exclude the parent entry from every operation that acts on
entries. It SHALL NOT be selectable individually, SHALL NOT be included by
select-all or by a range selection that spans it, SHALL NOT be a drag source,
and SHALL NOT be a target of any file operation. The pane footer's item count
and selected-size totals SHALL exclude it. Find results SHALL NOT contain it:
`find-files` embeds the same window shape, and a hit is a path the walk found.

#### Scenario: Select-all leaves it out
- **WHEN** the user invokes select-all in a non-root directory
- **THEN** every content entry is selected and the parent entry is not, and the footer's count reflects the content entries only

#### Scenario: A range selection spanning it skips it
- **WHEN** the user extends a selection from the parent entry's position across content rows
- **THEN** the resulting selection contains content entries only

#### Scenario: A file operation cannot address it
- **WHEN** a file operation is invoked with the cursor on the parent entry and nothing selected
- **THEN** the operation does not run against the parent directory and the user is told there is nothing to act on

#### Scenario: Find results carry no parent entry
- **WHEN** a find session returns hits
- **THEN** no returned row reports the parent-entry flag

### Requirement: Initial folder reads reveal one complete sorted listing
While core reports an active initial directory read, the desktop SHALL hold content rows and their virtual scroll extent back and show “Reading folder…” with a live entry count. It SHALL keep its viewport mounted, navigation usable, and expose cancellation. Successful completion SHALL reveal the bounded directories-first sorted window without an intermediate file-only list. Cached completed refreshes and Find results SHALL retain their existing visible rows/streaming behavior. Failed or cancelled reads SHALL expose retained partial rows with explicit terminal state rather than empty-success copy.

#### Scenario: Files arrive before folders
- **WHEN** the first read yields many files before any directory
- **THEN** only the reading state and growing count appear until completion, when directories precede files

#### Scenario: A filtered initial read keeps truthful progress
- **WHEN** the active filter or hidden-entry policy excludes entries during an initial read
- **THEN** the reading count still reflects entries read rather than matching rows

#### Scenario: Navigation or cancellation interrupts reading
- **WHEN** the user leaves or cancels an initial read
- **THEN** navigation remains usable and cancellation exposes retained rows with cancelled state without later revealing a stale source

#### Scenario: Refresh and Find preserve established presentation
- **WHEN** a complete cached folder is refreshed or Find results stream
- **THEN** existing rows remain visible rather than switching to an initial-folder placeholder

#### Scenario: Reading fails after partial results
- **WHEN** an initial read fails after entries land
- **THEN** the failure stays visible and retained rows can be inspected without an empty-success message

### Requirement: Empty folders retain their navigation row
An empty non-root directory SHALL retain its core parent row and render the empty-folder hint beneath it. A root without a parent SHALL remain a truthful empty state. The row SHALL use ordinary navigation and SHALL NOT become selectable.

#### Scenario: An empty child remains navigable
- **WHEN** an empty non-root folder completes reading
- **THEN** the parent row remains visible and usable above the empty hint

### Requirement: Quick-filter results are reachable directly from the input
Enter, Down or Up in the quick-filter input SHALL commit the latest draft and focus that pane's results without activating the current file. Plain Down and Up SHALL also perform one normal list step from the resulting cursor on the first press. Escape from the results SHALL clear the active filter. Filter commit/refusal SHALL remain tab-bound and stale completion SHALL NOT steal another pane's focus.

#### Scenario: First arrow moves within filtered results
- **WHEN** the quick-filter input has focus and the user presses Down or Up
- **THEN** the cursor moves to the next or previous row if available, the filter remains applied, and focus moves to the list

#### Scenario: Enter reaches the only result
- **WHEN** a filter has one matching file and Enter is pressed in its input
- **THEN** focus moves to the list on that file, the filter remains applied, and no file opens

#### Scenario: Results Escape clears the filter
- **WHEN** Escape is pressed in a list with an active quick filter
- **THEN** the filter clears and focus remains on the list without a chord error

### Requirement: Pending pointer and selection feedback stays bounded and reversible
The desktop SHALL give immediate cursor/mark feedback for click, toggle and keyboard range input using only the rendered window and bounded pending intent. Preview state SHALL NOT authorize operations. Core results SHALL reconcile it in order; refusal, stale sources, view changes and disposal SHALL discard it without leaving false marks or cursor outlines.

#### Scenario: Input waits for core
- **WHEN** a click or selection command is pending
- **THEN** the affected rendered rows show its predicted feedback without copying the full selection

#### Scenario: Pending input is refused or superseded
- **WHEN** core refuses input or its listing source changes before acknowledgement
- **THEN** the corresponding preview is removed and authoritative rows determine the display

### Requirement: Rename captures the core cursor after queued input
Opening an inline rename from the cursor SHALL capture its target through the shared command gateway after earlier cursor input. The capture SHALL use bounded core observations, preserve source/generation/cursor identity, and abort if the originating pane/tab or observed view changes. A cached rendered cursor or display preview SHALL NOT choose the rename target. Explicit context-menu targets SHALL retain their captured scope.

#### Scenario: Click immediately followed by Rename
- **WHEN** a row click is pending and Rename is pressed before the rendered core cursor updates
- **THEN** the editor opens on the clicked row confirmed by core rather than the previously rendered cursor row

#### Scenario: A fresh capture becomes stale
- **WHEN** the cursor, source, generation or originating pane/tab changes during capture
- **THEN** the editor does not silently adopt a replacement target

#### Scenario: A sibling arrival keeps an open rename attached
- **WHEN** an inline rename is open and an unrelated sibling arrives or leaves, shifting rows and bumping the listing generation (for example right after Shift+F4 created a file), or the pane's rendered window has not yet caught up with the captured index
- **THEN** core's `Query::RenameTargetValidate` follows the captured object token to the row's current index and generation, the editor stays live on that unchanged row, and a submit with the pre-arrival identity plus token renames that same object
- **AND** only a token no current row carries (a removed or replaced object) parks the draft as missing or changed

### Requirement: Published breadcrumbs and rows belong to the same listing source
The desktop SHALL publish a new listing source only with matching bounded pane chrome. A window-only streaming or scroll refresh SHALL NOT reuse chrome from a previous source. Identical-source updates SHALL retain the bounded window-only hot path. Initial reads SHALL retain the complete sorted reveal and truthful count contract.

#### Scenario: Navigation overtakes a window refresh
- **WHEN** a window refresh observes a new listing source before navigation chrome arrives
- **THEN** no frame pairs that source's rows with the previous folder's breadcrumb

#### Scenario: Same-source streaming stays bounded
- **WHEN** additional batches arrive within the displayed source
- **THEN** the panel refreshes only its bounded window without rereading chrome for every batch

### Requirement: A tab can show the folder tree in place of its file list
`tree.pane_toggle` SHALL switch the active tab to an in-pane tree rooted where its breadcrumb trail starts and revealing the tab's folder, and switch it back. The tab's folder route, history, cursor, selection and listing session SHALL be kept unchanged while the tree is shown, and leaving tree mode SHALL show the same listing without reading it again. The panel SHALL show a clear in-pane tree indicator and the target of `Enter` (the other pane). `tree.pane_toggle` SHALL be refused with a typed reason while the tab shows Find results or Branch View. In-pane tree mode SHALL NOT be saved in the session; a restored tab shows its file list. While the active pane's active tab shows an in-pane tree, that tree SHALL hold keyboard focus, so keys never act on the hidden file list: activating the pane or tab focuses it, `tree.focus` focuses it, and `tree.unfocus` from it (`Esc`, `Tab`) SHALL make the other pane active instead of handing keys to the hidden list.

#### Scenario: Toggle keeps the tab's state
- **WHEN** the left tab is in `/proj` with two selected files, `Ctrl+F8` is pressed twice
- **THEN** the tab shows its file list for `/proj` again with the same cursor and two selected files, and no new list call is made for `/proj`

#### Scenario: Keys never reach a hidden file list
- **WHEN** the left tab shows an in-pane tree with two selected files behind it, `Tab` is pressed, then the left pane is made active again and `F5` is pressed
- **THEN** `Tab` makes the right pane active, re-activating the left pane focuses its in-pane tree, and `F5` is refused with the tree-focus reason without queuing a job

#### Scenario: Enter opens in the other pane
- **WHEN** the left tab shows an in-pane tree and `Enter` is pressed on `/proj/docs`
- **THEN** the right pane opens `/proj/docs` and the left tab stays in tree mode

#### Scenario: Find results are not discarded
- **WHEN** the active tab shows Find results and `Ctrl+F8` is pressed
- **THEN** the command is refused with a typed reason and the Find results remain

### Requirement: Rows render the core-reported file colour with defined precedence
The desktop pane SHALL render a row's `file_color` slot by exposing the slot as a row attribute styled through the theme's `--file-color-<slot>` role. The colour SHALL apply to the name and extension text only. It MUST NOT be computed in the frontend, written as an inline or literal colour, applied to icons, Git markers, the pending-cut badge, the Size or Modified cells, the selection fill or the cursor indicator, or animated. Text colour precedence SHALL be, highest first: selection text (including soft selection), Git ignored dimming when enabled, the file colour slot, then the entry-kind default. Hidden and pending-cut opacity SHALL compose with whichever colour wins. The parent entry SHALL never show a file colour.

#### Scenario: Selected coloured row shows selection text
- **WHEN** a row with slot `red` is selected
- **THEN** its name renders in the selection text role, and after it is deselected it renders in the `red` slot role

#### Scenario: Cursor and colour coexist
- **WHEN** the cursor rests on a row with slot `green`
- **THEN** the cursor outline or bar renders unchanged and the name keeps the `green` slot role

#### Scenario: Git ignored dimming outranks a rule colour
- **WHEN** Git ignored dimming is enabled and an ignored file also matches a rule
- **THEN** the row renders in the ignored dimming treatment and its Git marker is unchanged

#### Scenario: No frontend evaluation
- **WHEN** panel source is inspected
- **THEN** no rule matching, glob, size or age logic exists in the frontend, and colours come only from `Row.file_color`

### Requirement: Panes refresh age-based colours once at the reported time
When a window carries `file_colors_recheck_at`, the pane SHALL keep at most one pending re-query for that time, armed no sooner than 60 seconds from now. It SHALL replace that re-query on every new window and clear it on navigation, tab close or unmount. The re-query SHALL use the ordinary window query, and unchanged rows SHALL NOT remount. On `FileColorsChanged` the pane SHALL re-query its window. Without a recheck time, the pane SHALL arm nothing.

#### Scenario: One deadline, not a tick
- **WHEN** a pane shows rows whose colour changes in 5 minutes and the user does nothing
- **THEN** exactly one window re-query is issued at that time, and no periodic refresh runs before or after it

#### Scenario: Navigation clears the deadline
- **WHEN** the user navigates away before the recheck time
- **THEN** the pending re-query is cancelled and the new folder's window decides whether to arm a new one

### Requirement: File panel renders Thumbnail grid and column-set cells
The desktop and terminal file panels SHALL render the cells core attaches to a window: a `Thumbnails` grid on desktop when `WindowResult.thumbnails` is present (ready thumbnails as images, everything else as the file-type icon), and the column set's extra column (`Dimensions` or `Attributes`) when `WindowResult.columns` is present, re-reading the window on `Event::EnrichmentChanged`. The desktop grid SHALL reuse the panel's bounded row window and zero-row-motion rule (ADR-0050), report its grid width per pane with `view.grid_columns`, and preview Up/Down and held-key paging by whole grid rows. The Git status column and branch indicator stay those of `vcs-git-status-badges`.

#### Scenario: Toggling between Details and Thumbnails preserves cursor and selection
- **WHEN** two files are selected and cursor is on `photo.jpg`, and the user toggles `Ctrl+Shift+F1` twice
- **THEN** both selections and the cursor on `photo.jpg` remain intact in both modes
