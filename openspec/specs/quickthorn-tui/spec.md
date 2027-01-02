## Purpose

`quickthorn-tui` is the second shipping frontend: a ratatui terminal UI that drives the
same in-process core (`Workspace`, command registry, operation engine) as the
desktop shell, proving the headless architecture on a surface with no GUI
toolkit. These requirements cover how it opens a workspace, renders core-owned
windows, dispatches keys through the layered keymap, and surfaces the interactive
prompts (names, conflicts, permanent-delete confirmation) that core refuses to
bypass.

## Requirements

### Requirement: quickthorn-tui opens a dual-pane workspace in-process
`quickthorn-tui` SHALL open an in-process `Workspace` rooted at a caller-supplied directory (defaulting to the working directory), attach one operation engine using the same queue-directory policy as the desktop shell (`QUICKTHORN_QUEUE_DIR` or platform default), and own both panes without requiring a GUI toolkit. It SHALL render both panes at terminal widths of 80 columns or greater, render only the active pane below 80 columns, and preserve both panes' core state in either layout. When the terminal cannot form a useful content region, it SHALL render an actionable size message instead of issuing a zero-length window query or drawing overlapping controls.

#### Scenario: Binary starts against a fixture directory
- **WHEN** `quickthorn-tui` is started at 80 columns or wider with a path to an existing directory
- **THEN** both panes show that directory's listing window and navigation commands are available

#### Scenario: Narrow terminal shows the complete active pane
- **WHEN** the terminal width falls below 80 columns
- **THEN** only the active pane is rendered, Tab switches the rendered pane, and neither pane loses its core-owned path, cursor, selection, or filter

#### Scenario: Minimum-size terminal fails safely
- **WHEN** the terminal is too small to form a non-zero listing viewport after required shell rows are reserved
- **THEN** the TUI shows a size message and sends no zero-length list-window query

#### Scenario: Queue attach failure does not crash browse
- **WHEN** the queue directory cannot be prepared or attached
- **THEN** the TUI still shows listings and reports that writes are unavailable rather than exiting

### Requirement: The TUI renders windows from core, not a local listing cache
Pane rows SHALL come from core window queries (bounded offset/len). Cursor and selection marks SHALL reflect core state. The TUI MUST NOT hold an authoritative full-directory row list in the frontend.

#### Scenario: Cursor move updates the highlight from core
- **WHEN** the user moves the cursor with a bound navigation key
- **THEN** the highlighted row matches core's cursor after the command

### Requirement: Terminal keys dispatch through the layered keymap
Input SHALL be resolved through the default keymap layered with the terminal variant. Executed commands SHALL go through the workspace command registry / engine path used by other frontends.

#### Scenario: F5 submits a copy job when the engine is attached
- **WHEN** F5 is pressed with a selection and a writable engine
- **THEN** a copy job is submitted and becomes observable in job state

### Requirement: Name prompt and conflict banner
Commands that require a name SHALL open a bounded input dialog before dispatch. Jobs awaiting conflict decisions SHALL surface a banner and an inspectable decision dialog that dispatch ordinary resolve commands without leaving the TUI. Dialogs SHALL show the addressed target, keep input/errors separate from actions, preserve drafts across resize and return focus on dismissal. Small terminals SHALL use a scrollable body with visible actions or an actionable minimum-size state; safety text MUST NOT be silently truncated.

#### Scenario: F7 prompts then mkdir
- **WHEN** F7 is pressed and the user enters a non-empty name
- **THEN** `file.mkdir` is dispatched with that name

#### Scenario: Parked conflict can be resolved from the banner
- **WHEN** a job is `AwaitingDecision`
- **THEN** the TUI offers resolve actions that call the ordinary conflict-resolution command path

#### Scenario: Resize preserves prompt ownership
- **WHEN** a user resizes while editing a name or inspecting a conflict
- **THEN** the draft and addressed target remain unchanged, background keys do not execute, and Escape dismisses without resolving the job

#### Scenario: Conflict facts and choices retain one addressed observation
- **WHEN** a conflict dialog opens and another job arrives, queue order changes or the captured job advances or terminates
- **THEN** source/target/existing-kind/size and job ID stay captured, missing facts are labelled unavailable, the old decision cannot resolve a different conflict, and refusal retains local inspection/apply-to-all state until explicit dismissal and review

#### Scenario: Explicit review refreshes only the captured job
- **WHEN** v Review is used after the captured job advances to a new parked conflict
- **THEN** a bounded query for that same ID refreshes facts/generation and resets action/apply-to-all focus; terminal or missing jobs refuse without reopening work or retargeting another job

#### Scenario: Conflict controls remain reachable in a short terminal
- **WHEN** the dialog resizes through wide, narrow and 24x6 geometry
- **THEN** its full escaped body remains scrollable, fixed overwrite/skip/rename/fail actions and apply-to-all stay reachable, Tab/Shift+Tab changes action focus, and initial Enter leaves the job parked

#### Scenario: Destructive decision remains readable
- **WHEN** a confirmation includes long targets or a permanent-delete subset
- **THEN** its full reason is inspectable, actions remain reachable, the existing y/n behavior is retained, and Enter on initial focus cannot authorize destruction

#### Scenario: Confirmation retains its captured action after refusal
- **WHEN** cursor, marks, tab, listing source or a watch replacement changes after a destructive confirmation opens
- **THEN** y/Y resubmits the original command and bounded capture, typed refusal retains its exact core target/reason and local error, no destructive job is queued, and n/N/Escape dismisses without restoring old marks or dispatching background actions

#### Scenario: Cancel confirmation pins the original job
- **WHEN** queue reorder, completion, selection change or resize occurs while cancel confirmation is open
- **THEN** y/Y addresses the job ID captured on opening, current/terminal outcome remains authoritative, Enter cannot cancel and n/N/Escape leaves the job unchanged

#### Scenario: Name dialog captures the displayed Find source
- **WHEN** rename opens over fed Find results with unrelated underlying directory marks
- **THEN** its target and capture identify the visible full-path hit; later cursor movement retains that original addressed hit, submission renames within its parent and underlying marks/bytes survive

#### Scenario: Find rename refusal preserves the edit
- **WHEN** the search session is cancelled/replaced, results close or the captured route changes while a name dialog is open
- **THEN** Enter queues no job and retains the exact original arguments, target, draft and typed local error through resize; Escape dismisses to current browse focus

### Requirement: Permanent delete asks for confirmation in-app
An unconfirmed `file.delete_permanent` refused by core with `ConfirmationRequired` SHALL park behind a y/n prompt naming the target. `y` SHALL re-issue the same command id with `{"confirmed": true}`; `n`/`Esc` SHALL cancel with nothing deleted. No chord SHALL ever carry `{"confirmed": true}`.

#### Scenario: Shift+Delete prompts, y deletes
- **WHEN** Shift+Delete is pressed at the shipped default (`confirm_permanent_delete = true`) and the user answers `y`
- **THEN** the cursor target is permanently deleted via a confirmed re-dispatch of `file.delete_permanent`

#### Scenario: Shift+Delete prompts, n cancels
- **WHEN** Shift+Delete is pressed and the user answers `n` or `Esc`
- **THEN** the prompt closes and the target file still exists

### Requirement: The TUI edits the active pane quick filter live
The TUI SHALL open quick-filter editing only when the composed keymap resolves input to `ui.quick_filter_open`. Each accepted edit SHALL dispatch `Command::SetFilter` for the active tab and render a bounded core-owned window from the resulting filtered view. Enter SHALL close editing while keeping the last successful filter; Esc SHALL clear the filter through core and return focus to the rows. The frontend MUST NOT hold an authoritative filtered row list.

#### Scenario: Typing narrows the core-owned view
- **WHEN** the user presses Ctrl+F in the shipped terminal map and types a pattern matching a subset of names
- **THEN** the active tab's filter changes through core and the next bounded window contains only matching rows

#### Scenario: Enter keeps the filter
- **WHEN** a live filter has applied successfully and the user presses Enter
- **THEN** row focus returns and the active tab retains that filter

#### Scenario: Escape clears the filter
- **WHEN** quick-filter editing is open and the user presses Esc
- **THEN** core clears the active tab filter, row focus returns, and the unfiltered bounded view is rendered

#### Scenario: Rejected edit does not claim success
- **WHEN** core rejects a filter update
- **THEN** the prior core filter remains authoritative, the editor stays usable, and the typed error is visible

### Requirement: The TUI projects persisted themes into terminal roles
The TUI SHALL read the existing persisted `ui.theme` setting and map it to semantic terminal roles used by every shell component. System mode SHALL preserve terminal-controlled foreground and background colors. Explicit dark, light, and Night Quickthorn modes SHALL use terminal-safe role mappings. Cursor, selection, warning, failure, success, and progress states MUST remain distinguishable without color alone. A theme load failure SHALL fall back to system roles without preventing browse.

#### Scenario: System theme preserves terminal colors
- **WHEN** `ui.theme` is `system`
- **THEN** the shell uses terminal-default foreground and background roles rather than forcing Quickthorn surface colors

#### Scenario: Explicit theme changes semantic roles
- **WHEN** settings select dark, light, or Night Quickthorn
- **THEN** the shell renders panes, filters, status, progress, and jobs from that theme's semantic terminal role map

#### Scenario: Monochrome output retains state meaning
- **WHEN** color output is unavailable or ignored
- **THEN** cursor, selection, warning, failure, success, and active progress remain distinct through markers, labels, borders, or modifiers

#### Scenario: Theme failure does not stop browse
- **WHEN** the settings/theme value cannot be loaded
- **THEN** the TUI falls back to system roles, keeps browse available, and reports an actionable error

### Requirement: The TUI exposes aggregate queue progress
The TUI SHALL render an always-visible activity strip derived from authoritative bounded queue queries, not event payload detail. One unfinished job SHALL have its own label, state and progress. Two SHALL have separate rows when terminal height permits; otherwise the priority job and remaining count SHALL be shown. Many SHALL show the priority job and an authoritative unfinished count with access to the full Jobs panel. Awaiting-decision and failed outcomes SHALL remain visible ahead of ordinary progress. Any aggregate progress SHALL include active jobs only, never terminal jobs. Unknown totals SHALL render as indeterminate, and a missing engine SHALL render writes-unavailable with its reason. Global Undo SHALL retain its authoritative availability and refusal behavior.

#### Scenario: Active progress excludes completed jobs
- **WHEN** the queue contains one completed job and one running job
- **THEN** the strip derives progress only from the running job

#### Scenario: Parked work has priority
- **WHEN** one job awaits a conflict decision while another job runs
- **THEN** the strip identifies the waiting decision before ordinary aggregate progress

#### Scenario: Unknown total is honest
- **WHEN** active summaries have no meaningful aggregate denominator
- **THEN** the strip renders indeterminate progress rather than zero percent or complete

#### Scenario: Unavailable writes remain explicit
- **WHEN** no operation engine is attached
- **THEN** the strip says writes are unavailable and includes the queue attach reason when present

#### Scenario: Two operations fit available height
- **WHEN** two unfinished jobs exist at 120×36
- **THEN** each has a labelled activity row, while at 80×24 a compact priority row and remaining count preserve the file viewport

### Requirement: The TUI job panel keeps every job controllable and inspectable
The TUI SHALL open a full-screen job panel only after core key resolution returns `queue.panel_open`. The panel SHALL list bounded job summaries and expose only controls valid for each state: pause, ordinary resume, recovered resume, cancel, and conflict decisions. `ResumeRecovered` MUST be used only when the job reports `awaiting_resume`. Completed-with-errors and failed jobs SHALL expose bounded `Query::JobErrors` details for the selected job. All actions SHALL use existing frontend API commands and SHALL re-query the resulting job state.

#### Scenario: Running job pauses through the shared command path
- **WHEN** the user selects Pause for a running job
- **THEN** the TUI dispatches `PauseJob` for its opaque id and a later job query reports the resulting state

#### Scenario: Paused job resumes ordinarily
- **WHEN** the user selects Resume for a paused non-recovered job
- **THEN** the TUI dispatches `ResumeJob` rather than `ResumeRecovered`

#### Scenario: Recovered job uses recovered resume
- **WHEN** a queued job reports `awaiting_resume` and the user selects Resume
- **THEN** the TUI dispatches `ResumeRecovered` for that job

#### Scenario: Non-terminal job can be cancelled
- **WHEN** the selected job is cancellable and the user confirms Cancel
- **THEN** the TUI dispatches `CancelJob` and later renders the queried cancelled state

#### Scenario: Parked conflict remains resolvable
- **WHEN** the selected job is `AwaitingDecision`
- **THEN** the panel offers Skip, Overwrite, Rename, and Fail through the ordinary conflict-resolution command path

#### Scenario: Failure details are bounded and lazy
- **WHEN** the user opens error details for a failed or completed-with-errors job
- **THEN** the TUI requests an explicit bounded `JobErrors` window only for that selected job

### Requirement: Job events invalidate TUI job queries
The TUI SHALL treat `JobUpdated` as invalidation of authoritative `Query::QueueSummary`, the visible bounded `Query::QueueWindow` and affected displayed or independently captured `Query::Job` observations. It SHALL refresh `Query::JobErrors` only while those errors are visible. It MUST NOT derive progress, conflict content, errors, or terminal state solely from an event, and MUST NOT refresh file listings solely because a job event arrived. Hidden and minimum-size surfaces SHALL issue no queue content queries, and frontend job caches SHALL retain only bounded visible/featured/captured identities.

#### Scenario: Job update refreshes queried state
- **WHEN** `JobUpdated` identifies a job whose progress or state changed
- **THEN** the TUI re-queries queue/job state and renders the query result

#### Scenario: Missed event is recoverable
- **WHEN** one or more job events are missed and the TUI later queries jobs
- **THEN** the current strip and panel state are reconstructed without lost required state

#### Scenario: Job event does not invalidate listings
- **WHEN** `JobUpdated` arrives without a listing event
- **THEN** job queries refresh and no list-window query is triggered solely by that event

#### Scenario: Offscreen events do not build a full queue cache
- **WHEN** a batch identifies many jobs outside the current bounded page, featured rows and captured controls
- **THEN** the visible summary is invalidated without fetching each offscreen job, scanning all pages or retaining an ever-growing per-job generation map

### Requirement: The real TUI binary proves the shell workflow
The change SHALL include an executable pseudo-terminal product loop through the release-shaped `quickthorn-tui` binary. The loop SHALL drive browse, live filter, queued copy, F2 job-panel access, and at least one job control or conflict decision through production input and dispatch paths. It SHALL assert filtered render state, queried job transitions, and final filesystem bytes so a no-op handler cannot pass.

#### Scenario: Product loop proves domain effects
- **WHEN** the V2-c shell acceptance loop runs against isolated fixture, queue, and settings paths
- **THEN** the real binary filters visible rows, performs and controls or resolves queued work, and leaves the expected destination bytes with a matching terminal job state

### Requirement: The TUI presents the core viewer as a bounded full-screen surface
The TUI SHALL enter a full-screen viewer only after the composed keymap resolves input to `view.open` and that command succeeds. It SHALL render text and hex from viewport-bounded `Query::View` windows and SHALL render image format, dimensions, file size, and bounded-preview availability from the image payload. It MUST NOT read a whole file, own an authoritative viewer session, or require a terminal image protocol.

#### Scenario: F3 opens the cursor file through core
- **WHEN** F3 resolves to `view.open` for a readable cursor file and dispatch succeeds
- **THEN** the TUI opens the full-screen viewer and renders a bounded fresh `Query::View` result for that file

#### Scenario: Text and hex reads match the viewport
- **WHEN** a text or hex file is larger than the visible viewer area
- **THEN** the TUI requests only the current non-zero viewport window and renders no unbounded frontend copy

#### Scenario: Image mode remains terminal-portable
- **WHEN** the viewer query returns an image payload
- **THEN** the TUI shows format, dimensions, file size, and preview availability without requiring Kitty, Sixel, iTerm, or another image protocol

#### Scenario: Failed open leaves browse intact
- **WHEN** `view.open` refuses the cursor target
- **THEN** the TUI remains in browse mode with pane state unchanged and shows the typed reason

### Requirement: Full-view controls use the shared viewer command path
While the full-screen viewer owns input, the TUI SHALL provide row and viewport scrolling, horizontal clipping, reset-to-start, mode switching, numeric goto, and close. Mode, goto, and close actions MUST dispatch the existing `view.set_mode`, `view.goto`, and `view.close` commands. F3 and Esc SHALL close only after `view.close` succeeds; unrelated browse commands MUST NOT run while viewer input is active.

#### Scenario: Viewer navigation requests a fresh bounded window
- **WHEN** the user presses Up, Down, PgUp, PgDn, or Home in full view
- **THEN** the TUI updates the saturating viewer offset and requests a fresh viewport-bounded window without moving a pane cursor

#### Scenario: Horizontal movement is presentation-only
- **WHEN** the user presses Left or Right in full view
- **THEN** visible text or hex content is clipped at the new horizontal offset and no workspace navigation command is dispatched

#### Scenario: Mode keys dispatch shared commands
- **WHEN** the user presses `t`, `h`, `i`, or `a` in full view
- **THEN** the TUI dispatches `view.set_mode` for text, hex, image, or auto, resets presentation offsets after success, and renders a fresh result

#### Scenario: Goto accepts only an unsigned offset
- **WHEN** the user submits a valid unsigned value from the `g` prompt
- **THEN** the TUI dispatches `view.goto`, renders that fresh offset after success, and refuses empty, malformed, or overflowing input without changing the current view

#### Scenario: Close clears the core session before restoring browse
- **WHEN** the user presses Esc or F3 and `view.close` succeeds
- **THEN** the full-screen viewer closes, the core viewer query reports no session, and the prior pane state is rendered

#### Scenario: Viewer mode owns unrelated input
- **WHEN** a browse, file-operation, quick-filter, job-panel, or quick-view chord is entered while full view is active
- **THEN** it does not mutate pane or queue state unless it is one of the viewer controls defined by this requirement

### Requirement: Viewer failures preserve an honest last-good window
The TUI SHALL retain at most the last successful bounded viewer result when a later query, mode change, goto, or close fails. It SHALL show the fresh typed error, mark retained content as stale, and MUST NOT claim that a failed path, mode, or offset became current.

#### Scenario: Failed refresh does not blank useful content
- **WHEN** a fresh viewer query fails after a bounded result was rendered
- **THEN** the prior bounded result remains visible with a stale/error marker and the failed transition is not presented as current

#### Scenario: Failed close keeps viewer ownership
- **WHEN** `view.close` fails
- **THEN** the TUI keeps full-view input ownership and reports the error because the core session may still be active

### Requirement: Quick view follows the active cursor in wide and narrow layouts
The TUI SHALL present quick view only after the composed keymap resolves Ctrl+Q to `view.quick_toggle` and the command succeeds. At widths of 80 columns or greater, the preview SHALL replace the inactive pane. Below 80 columns, it SHALL replace the complete visible list with a full-width preview until toggled off. Ordinary cursor navigation SHALL continue through core and SHALL refresh a bounded `Query::QuickView` for the selected file.

#### Scenario: Wide quick view replaces only the inactive pane
- **WHEN** quick view is enabled at 80 columns or wider
- **THEN** the active pane remains a navigable file list and the inactive pane renders the bounded preview

#### Scenario: Narrow quick view replaces the visible list
- **WHEN** quick view is enabled below 80 columns
- **THEN** the full content region renders the bounded preview until Ctrl+Q toggles it off

#### Scenario: Up and Down select files while preview follows
- **WHEN** the user moves the active cursor while quick view is enabled
- **THEN** the cursor changes through the ordinary core command and the preview refreshes to the new readable file

#### Scenario: Directory selection clears stale preview
- **WHEN** the active cursor moves from a file to a directory or unreadable item
- **THEN** quick view remains enabled and shows an honest no-preview or typed-error state rather than the prior file

### Requirement: Quick-view paging does not move the active cursor
While quick view is enabled, PgUp/PgDn SHALL move the preview by one preview viewport, Left/Right SHALL change the preview's horizontal presentation offset, and Home SHALL reset preview offsets. These controls MUST NOT move the active file cursor. Other ordinary browse/navigation commands SHALL retain their core-resolved meaning.

#### Scenario: Page keys scroll only preview content
- **WHEN** the user presses PgUp or PgDn while quick view is enabled
- **THEN** the requested quick-view offset changes by one non-zero preview viewport and the active cursor id remains unchanged

#### Scenario: Horizontal keys clip preview only
- **WHEN** the user presses Left or Right while quick view is enabled
- **THEN** preview text or hex is clipped at the new horizontal offset and neither pane path nor cursor changes

### Requirement: Quick view restores pane state and remains independent from F3
Disabling quick view SHALL restore both pane listings with their core-owned paths, tabs, cursors, selections, filters, and listing sessions unchanged. Resize between wide and narrow layouts SHALL change presentation only. The F3 viewer session and quick-view session SHALL remain independent, and closing F3 SHALL reveal the still-correct quick-view presentation when quick view remains enabled.

#### Scenario: Toggle off restores exact panes
- **WHEN** Ctrl+Q disables quick view after navigation, paging, and resize
- **THEN** both pane listings reappear with the same current core state they held underneath the preview

#### Scenario: Resize changes only presentation
- **WHEN** an enabled quick view crosses the 80-column boundary in either direction
- **THEN** it moves between inactive-pane and full-width presentation without replacing either pane's core state

#### Scenario: F3 lifecycle does not disable quick view
- **WHEN** F3 opens and closes a full viewer while quick view is enabled
- **THEN** the independent quick-view session remains enabled and resumes against the current active cursor

#### Scenario: Minimum geometry issues no zero-length query
- **WHEN** the terminal cannot form a useful viewer or preview viewport
- **THEN** the TUI shows the minimum-size message and sends neither a zero-length view query nor a zero-length listing query

### Requirement: The real TUI binary proves viewer and quick-view workflows
The change SHALL include an executable pseudo-terminal product loop through the release-shaped `quickthorn-tui` binary. The loop SHALL drive F3 open, bounded scroll, mode change, close, Ctrl+Q enable, cursor-follow, narrow replacement, resize restoration, toggle off, and clean exit through production input and dispatch paths. It SHALL assert fixture-specific rendered content and session cleanup so static labels and no-op handlers cannot pass.

#### Scenario: Product loop proves full-view domain effects
- **WHEN** the viewer acceptance loop opens a distinct text fixture, scrolls, changes to hex, and closes
- **THEN** rendered payloads change through fresh bounded queries and the core viewer session is absent after close

#### Scenario: Product loop proves responsive quick view
- **WHEN** the acceptance loop enables quick view, moves between distinct fixtures, narrows and widens the terminal, and disables quick view
- **THEN** the rendered preview follows the core cursor, occupies the required region at each width, restores the pane listings, and the process exits successfully

### Requirement: The TUI opens a complete search workspace through the shared find path
The TUI SHALL enter a full-screen search workspace only after the composed keymap resolves Alt+F7 to `find.start` and the required core command or live-session resume succeeds. It SHALL provide editable Name, Content, and Root fields, prefill Root from the active pane, and keep all drafts presentational until an explicit start. A rejected start MUST leave the search form and pane state intact with the typed reason.

#### Scenario: Alt+F7 opens search from the active pane
- **WHEN** Alt+F7 resolves to `find.start` in browse mode and dispatch succeeds
- **THEN** the TUI opens the search workspace with Name, Content, and the active-pane Root available for editing

#### Scenario: Enter starts the exact drafted search
- **WHEN** the user submits the search form
- **THEN** the TUI dispatches `find.start` with the drafted Name and any non-empty Content and Root, then requests the first bounded result window after success

#### Scenario: Failed start keeps the form usable
- **WHEN** core rejects `find.start`
- **THEN** the TUI keeps search input ownership, preserves the drafts and panes, and shows the typed reason

### Requirement: Search results remain bounded and core authoritative
The TUI SHALL obtain lifecycle, submitted criteria, outcome and coverage from `Query::FindStatus` and render hits only from non-zero viewport-bounded `Query::FindResults` windows for the addressed session and view. It MUST NOT keep an authoritative complete hit list or derive completion from local rows. While visible and incomplete it SHALL refresh the current window without applying stale session/view generations; while hidden it SHALL stop frontend polling without cancelling the core worker.

#### Scenario: Visible search reads one viewport
- **WHEN** search results can form a non-zero viewport
- **THEN** every `Query::FindResults` length matches the bounded result viewport and the rendered rows do not exceed it

#### Scenario: Incomplete search refreshes current core state
- **WHEN** the visible core find session is still streaming or slow
- **THEN** the TUI refreshes its addressed status and current bounded window and only the newest matching session/view generation updates the display

#### Scenario: Minimum geometry issues no query
- **WHEN** the terminal cannot form a useful search result viewport
- **THEN** the TUI shows an actionable size message and issues neither a zero-length find-results query nor a zero-length pane-listing query

### Requirement: Search progress and failures are honest
The search workspace SHALL distinguish Starting, Searching, Slow, Complete, Stopped, partial coverage, Failed, empty, typed-query-error, and stale-last-good states using shared status, outcome and coverage. A failed enumeration MUST NOT be presented as a successful zero-hit result. After a fresh query failure, the TUI MAY retain only the last successful bounded window and MUST label it stale with the fresh error. Skipped/unknown content MUST NOT be presented as a negative content match.

#### Scenario: Streaming and completion show hit counts
- **WHEN** addressed find status and its bounded results report an incomplete or complete phase
- **THEN** the TUI shows the matching progress label and core-reported collected and filtered totals, without inferring completion from visible rows

#### Scenario: Failed walk is not empty success
- **WHEN** core status reports a failed outcome with a listing error
- **THEN** the TUI renders Failed and the actionable error rather than Complete or zero-hit success

#### Scenario: Failed refresh preserves labeled useful results
- **WHEN** a query fails after a bounded result window was shown
- **THEN** that last-good window remains visible with stale/error labeling and is not claimed as fresh

#### Scenario: Stop retains honest partial results
- **WHEN** the user stops an incomplete search
- **THEN** `find.stop` keeps the session and collected hits queryable, and shared stopped/coverage state remains distinct from complete coverage and Escape cancellation

### Requirement: Search result navigation and actions preserve ownership
While results own focus, Up/Down, PgUp/PgDn, Home, and End SHALL move the highlighted hit with saturating bounds and bounded paging without moving a pane cursor. Absolute positions SHALL be presentation only; action identity SHALL be the captured session and stable hit. Enter SHALL dispatch `find.jump` for that identity, and `f` SHALL dispatch `find.feed_to_listbox` for the collected session rather than a local filtered window. The TUI SHALL return to browse only after the chosen action succeeds. Fed results SHALL remain a flat full-path overlay over a living directory; selection, sort and quick-filter actions over that overlay SHALL not contaminate the underlying directory. Close results SHALL address the exact tab and preserve its directory state without cancelling the shared search.

#### Scenario: Page navigation moves only the result highlight
- **WHEN** the user pages through a result set larger than the visible viewport
- **THEN** the highlighted stable hit and bounded result window change while both pane cursors and paths remain unchanged

#### Scenario: Enter jumps through core
- **WHEN** the user presses Enter on a valid highlighted result
- **THEN** the TUI dispatches `find.jump` with its captured session and hit and returns to panes showing the core-landed parent and exact hit cursor only after success

#### Scenario: Feed shows hits in the pane through core
- **WHEN** the user presses `f` with an active find session
- **THEN** the TUI dispatches `find.feed_to_listbox` and returns to panes where the fed pane lists the collected find hits in core find-results mode only after success

#### Scenario: Failed result action retains search
- **WHEN** jump or feed is rejected
- **THEN** the search workspace, highlighted hit, and last-good result remain visible with the typed error

#### Scenario: Closing the addressed overlay restores the directory
- **WHEN** Close results is chosen for a fed tab while another tab remains fed
- **THEN** `find.close_results` restores only that exact tab's living directory path, surviving cursor/selection, sort, filter and history, leaves the other overlay and shared search intact, and never substitutes a replacement tab for a missing ID

### Requirement: Alt+F7 hides and resumes while Escape cancels
While search is visible, Alt+F7 SHALL hide its presentation without dispatching `find.cancel`, allowing the core worker to continue. A later Alt+F7 SHALL resolve through the composed keymap and resume a live session through addressed status and bounded results without restarting it. Escape SHALL dispatch `find.cancel`; the TUI SHALL close and clear hidden state only after success.

#### Scenario: Repeated Alt+F7 hides live search
- **WHEN** the user presses Alt+F7 while search is visible
- **THEN** the pane workspace reappears, frontend find polling stops, and the core find session remains queryable

#### Scenario: Alt+F7 resumes without restart
- **WHEN** a hidden live find session exists and Alt+F7 resolves to `find.start`
- **THEN** the TUI reopens from its `Query::FindStatus` and bounded `Query::FindResults` without redispatching `find.start` or losing accumulated hits

#### Scenario: Escape destroys the session after success
- **WHEN** the user presses Escape and `find.cancel` succeeds
- **THEN** the TUI returns to browse, clears search presentation state, and a fresh `Query::FindStatus` reports `NoFindSession`

#### Scenario: Failed cancel keeps search ownership
- **WHEN** `find.cancel` fails
- **THEN** the TUI keeps the search workspace active and shows the typed reason because the core session may still exist

### Requirement: Search presentation adapts without losing state
The TUI SHALL render the same search form, actions, result meaning, and lifecycle at wide and narrow terminal widths using all four semantic terminal themes. Resize SHALL change presentation only. Focus, stable highlighted hit, selection, progress, warning, failure, stale, stopped, partial and completion states MUST remain distinguishable without color alone.

#### Scenario: Narrow search keeps all controls
- **WHEN** the terminal width falls below 80 columns while search is visible
- **THEN** Name, Content, Root, criteria, results, actions, progress, and errors remain reachable with clipped paths and compact labels

#### Scenario: Resize preserves drafts and result position
- **WHEN** a visible search crosses the 80-column boundary in either direction
- **THEN** form drafts, focus, selected stable session/hit, bounded result offset, and both panes' core state remain unchanged

#### Scenario: Every theme preserves semantic meaning
- **WHEN** System, Dark, Light, or Night Quickthorn is active
- **THEN** the search workspace uses semantic roles plus text or markers for every focus, progress, completion, stopped, partial, stale, and failure state

### Requirement: The real TUI binary proves the search workflow
The change SHALL include an executable pseudo-terminal product loop through the release-shaped `quickthorn-tui` binary. The loop SHALL drive form entry, start, bounded results, paging, Alt+F7 hide/resume, jump, feed-to-listbox, addressed close-results, Escape cancellation, responsive resize, and clean exit through production input and dispatch paths. It SHALL assert fixture-specific hits, exact hit cursor/path effects, preservation/restoration of the living underlying directory, session cleanup, and changed render states so static labels and no-op handlers cannot pass.

#### Scenario: Product loop proves search and resume
- **WHEN** the acceptance loop searches a distinct nested fixture corpus, pages results, hides, and resumes
- **THEN** fixture-specific bounded hits and accumulated session state remain visible without restarting the search

#### Scenario: Product loop proves jump feed and cleanup
- **WHEN** the acceptance loop jumps to one hit, reruns search, feeds compatible hits, closes the addressed overlay, and cancels
- **THEN** the exact hit parent/cursor lands, overlay selection/sort/filter commands leave underlying directory state intact, close restores that state without a new history entry, a fresh find-status query reports no session after cancellation, and the process exits successfully

### Requirement: The TUI presents the shared command catalog through Ctrl+P
The TUI SHALL open a full-screen command palette only after the composed keymap
resolves input to `palette.open` and that UI-entry command succeeds. It SHALL
read commands through the bounded frontend command query, filter and page the
queried catalog, show current bindings, and dispatch the selected command
through the ordinary command path. Commands whose required arguments have no
TUI prompt MUST fail visibly rather than receive invented values or report
success.

#### Scenario: Palette opens the connection manager
- **WHEN** the user presses Ctrl+P, filters to Open Connection Manager, and confirms it
- **THEN** `palette.open` and `connections.manager_open` run through the shared command path and the full-screen connection manager opens

#### Scenario: Unsupported arguments fail honestly
- **WHEN** a palette selection requires arguments for which the TUI has no interaction
- **THEN** the command is rejected with its typed reason and no domain state is reported changed

#### Scenario: Palette remains bounded across resize
- **WHEN** the palette contains more commands than the visible terminal rows or the terminal is resized
- **THEN** it queries and renders a non-zero bounded window, or shows an actionable minimum-size message without issuing a zero-length query

### Requirement: The TUI attaches and diagnoses the saved-connections store
`quickthorn-tui` SHALL resolve and attach the same default or injected
`ConnectionStore` policy used by the other frontends when opening its workspace.
A store-resolution or load failure MUST NOT prevent browsing and MUST remain
visible to the connection manager instead of becoming a silent empty list.

#### Scenario: Missing store starts empty
- **WHEN** the TUI opens with a valid connections path whose file does not exist
- **THEN** browsing remains available and the manager shows an empty fresh connection list

#### Scenario: Malformed store does not masquerade as empty
- **WHEN** the configured connections file contains malformed TOML
- **THEN** browsing remains available and the manager reports the typed load failure rather than a fresh empty list

### Requirement: The TUI manages saved connections through core commands
The full-screen connection manager SHALL show nickname, kind, endpoint, remote root, auto-reconnect, connected state, and credential-on-file state from fresh shared connection observations. It SHALL support create, edit, save-only, rename, refresh, confirmed forget, disconnect, and open through existing stable-record connection and location commands. Every successful mutation MUST be followed by a fresh query, and row selection SHALL reconcile by `ConnectionInfo.id`, never a duplicate or changed nickname.

#### Scenario: Save and edit refresh the queried row
- **WHEN** the user creates or edits a valid connection form and saves it
- **THEN** `connections.create` or addressed `connections.update` is dispatched and a fresh connection query shows the persisted non-secret fields under the same stable record identity

#### Scenario: Delete requires confirmation
- **WHEN** the user requests forgetting a saved connection
- **THEN** no deletion occurs until the user confirms, after which `connections.forget` addresses its captured record ID and a fresh query no longer contains that record

#### Scenario: Connected entry disconnects through its location id
- **WHEN** the user disconnects a connected saved entry
- **THEN** `locations.disconnect` runs with the queried location ID and a fresh query shows the entry disconnected, while affected panes expose typed unavailable routes rather than actionable stale file rows

### Requirement: Connect uses the keychain and opens the remote pane
Connect SHALL use the shared addressed connection-attempt path with captured pane, tab and route generation. For an entry with a credential on file it SHALL not collect or send a password. For an entry without one, it SHALL collect only a transient SFTP password and request keychain storage only with explicit consent and successful authentication. SMB authentication SHALL remain OS-owned. Connection, folder listing/open, record save and requested keychain write SHALL remain separate truthful outcomes; a failed Open MUST leave the manager visible with the connected state and error. Late completion MUST NOT retarget a changed or closed tab. Trust checks, changed-key refusal and secret-free diagnostics/stores/evidence SHALL be preserved; secret drafts SHALL clear on dismissal.

#### Scenario: Stored credential connects and opens
- **WHEN** the user connects an entry whose query reports a credential on file
- **THEN** its shared attempt carries no password, refreshed connection truth becomes connected, and successful Open addresses the captured pane/tab/route intent without stealing a changed tab

#### Scenario: First-time password is stored outside the connections file
- **WHEN** the user connects an entry without a credential, submits a valid password and explicitly consents to remembering it
- **THEN** successful authentication permits the shared credential-store write, the refreshed record reports the actual keychain outcome, successful Open reaches the captured remote intent, and structured connection files contain no secret

#### Scenario: Open failure preserves connected truth
- **WHEN** connect succeeds but opening the resulting location fails
- **THEN** the manager remains open showing refreshed connected truth and the typed open error, with an addressed retry that does not repeat successful connection or silently store credentials

### Requirement: Host-key prompts preserve the trust boundary
The TUI SHALL derive first-seen and mismatch behavior only from structured
host-key error kinds. A first-seen key SHALL show host and port and allow
accept-and-retry with the exact pending connection and
`accept_new_host_key: true`. A mismatch SHALL show a refusal with no accept
action. The visible password draft SHALL clear after submit, and all pending
secret state MUST clear after success, mismatch, failure, abort, or manager
close.

#### Scenario: First-seen key accepts and retries
- **WHEN** a connect attempt returns `HostKeyUntrusted` and the user accepts
- **THEN** the TUI retries the same connection with accept-new enabled and clears the pending secret after the attempt completes

#### Scenario: Changed key cannot be accepted
- **WHEN** a connect attempt returns `HostKeyMismatch`
- **THEN** the TUI explains the refusal, offers no accept action, and clears pending secret state

#### Scenario: Abort clears a first-time secret
- **WHEN** the user aborts a password or first-seen host-key prompt
- **THEN** the manager returns to its list without dispatching a trusted retry and retains no pending password

### Requirement: Connection failures preserve an honest last-good result
The TUI SHALL retain at most the last successful bounded connection result when
a later query or action fails, mark retained data stale, and show the new typed
error. Nested password, host-key, and delete prompts SHALL own input until they
are resolved or cancelled.

#### Scenario: Refresh failure keeps marked context
- **WHEN** the manager has rendered a successful query and a later refresh fails
- **THEN** the prior bounded rows remain visible as stale beside the current error and are not presented as fresh state

#### Scenario: Nested prompt blocks manager shortcuts
- **WHEN** a password, host-key, or delete prompt is active
- **THEN** unrelated manager and pane commands do not execute until that prompt is resolved or cancelled

### Requirement: The real TUI binary proves the connection workflow
The change SHALL include an executable pseudo-terminal product loop through the
release-shaped `quickthorn-tui` binary and an isolated SFTP fixture. The loop SHALL
drive Ctrl+P, manager open, save, first-time password, TOFU accept, connect and
remote open, disconnect, delete, and mismatch refusal through production input
and dispatch paths. It MUST assert remote listing content, queried connection
transitions, secret-free persisted TOML, and the absence of an accept route for
the mismatch so a no-op UI or handler cannot pass.

#### Scenario: PTY loop proves domain effects and trust refusal
- **WHEN** the connection-manager product loop runs with isolated stores, known-hosts, credentials, queue, settings, and SFTP data
- **THEN** the real binary opens the remote fixture, observes the required lifecycle states, leaves only non-secret connection data, refuses the changed key, and exits successfully

### Requirement: The TUI exposes the shared locations picker

The TUI SHALL open a bounded locations picker after the layered keymap resolves `panel.drive_menu`, using the command's pane argument as the target. Rows MUST come from `Query::Locations`, show location kind, root, and honest capacity text, and support arrow-key selection, Enter to dispatch `locations.open`, and Escape to return without navigation. Known capacity SHALL state available and total space; absent capacity SHALL be shown as unknown. The TUI MUST NOT enumerate drives or calculate capacity itself.

#### Scenario: Alt+F1 opens queried left-pane locations
- **WHEN** Alt+F1 resolves to `panel.drive_menu` with `pane=left`
- **THEN** the TUI shows bounded `Query::Locations` rows targeted at the left pane

#### Scenario: Capacity text comes from wire bytes
- **WHEN** a queried location has known total and available bytes
- **THEN** the row shows both values in human-readable capacity text

#### Scenario: Enter opens selected location
- **WHEN** the user selects a location and presses Enter
- **THEN** `locations.open` runs with that location id and the stored target pane, then normal browse resumes

#### Scenario: Escape cancels picker
- **WHEN** the locations picker owns input and the user presses Escape
- **THEN** normal browse resumes without a location-open command

### Requirement: The TUI attaches and diagnoses the hotlist store
`quickthorn-tui` SHALL resolve `QUICKTHORN_HOTLIST_FILE` or the core default hotlist path and attach the loaded store to its in-process workspace. A missing file SHALL attach as an empty store. A resolution or load failure MUST NOT prevent browsing and MUST remain available as a typed startup diagnostic. A TUI hotlist picker is outside this requirement.

#### Scenario: Seeded store reaches the in-process workspace
- **WHEN** the TUI opens with an isolated hotlist file containing a valid entry
- **THEN** a normal in-process `Query::Hotlist` returns that entry

#### Scenario: Malformed store preserves browse
- **WHEN** the TUI opens with malformed hotlist TOML
- **THEN** panes remain usable, no broken store is attached, and the startup diagnostic names the hotlist failure

### Requirement: Night Quickthorn identity colors on truecolor terminals
The TUI theme layer SHALL render identity RGB values derived from the finalized workspace-refresh night-quickthorn desktop roles when the persisted theme is night-quickthorn and COLORTERM advertises truecolor or 24bit. Otherwise it SHALL use a portable semantic named-terminal-color mapping and MUST NOT emit unsupported RGB sequences. The named fallback SHALL preserve independent cursor/selection meaning with a distinct selection fill and readable essential metadata without redundant DIM; it is not required to remain byte-identical to the pre-redesign styles. Theme resolution SHALL continue per frame from the shared settings store. Desktop layout, icon bitmaps and density geometry MUST NOT migrate into terminal rendering.

#### Scenario: Truecolor terminal shows the identity
- **WHEN** COLORTERM=truecolor and theme is night-quickthorn
- **THEN** TUI semantic colors match the finalized refreshed Night RGB roles through a checked mapping

#### Scenario: Named-color fallback preserved
- **WHEN** COLORTERM is unset and theme is night-quickthorn
- **THEN** TUI styles use named terminal colors without RGB sequences, retain distinct cursor and selection meaning, and keep essential metadata readable without redundant DIM

### Requirement: Trash asks for confirmation in-app

An unconfirmed `file.trash` refused by core with `ConfirmationRequired` SHALL
park behind the same y/n prompt shape as permanent delete, naming the target
and showing the refusal's core-produced reason (which distinguishes trash
from the permanent fallback). `y` SHALL re-issue `file.trash` with
`{"confirmed": true}`; `n`/`Esc` SHALL cancel with nothing trashed. No chord
SHALL ever carry `{"confirmed": true}` for `file.trash` either.

#### Scenario: F8 prompts, y trashes

- **WHEN** F8 is pressed at the shipped default (`confirm_trash = true`) and
  the user answers `y`
- **THEN** the cursor target leaves its location via a confirmed re-dispatch
  of `file.trash`

#### Scenario: F8 prompts, n cancels

- **WHEN** F8 is pressed and the user answers `n` or `Esc`
- **THEN** the prompt closes and the target file still exists

### Requirement: Terminal workspace has an adaptive content hierarchy
The TUI SHALL render pane identity/tabs, location/path, adaptive aligned columns, a bounded file viewport and one summary footer. The filename SHALL retain its extension; metadata SHALL align independently of filename length. At 80×24 with a closed filter and one activity row, both panes SHALL expose at least 15 file rows. Width decisions SHALL use each pane's actual rectangle; Modified, Ext and Size SHALL collapse in that order. Below 80 columns only the active pane SHALL render, with the other pane identifiable as the destination. Compact browse SHALL remain usable at 24×6; smaller unusable geometry SHALL issue no content-window queries.

#### Scenario: Long filename does not displace metadata
- **WHEN** a row contains a long, wide-character or combining-character filename
- **THEN** clipping respects terminal cell width, metadata stays in its column, and the full authoritative name remains inspectable without emitting control sequences

#### Scenario: Resize preserves both panes
- **WHEN** the terminal moves between 120×36, 80×24 and 60×20
- **THEN** the correct pane layout renders without overlap and paths, tabs, cursors, selection and filters remain unchanged

#### Scenario: Chrome uses bounded shared state
- **WHEN** tabs overflow or a footer needs selected totals or capacity
- **THEN** the active tab remains reachable, each capacity is shown once or as unavailable, and the TUI does not fetch the entire listing to compute chrome

#### Scenario: Full name and paths remain inspectable
- **WHEN** the named pane-details command opens after a bounded pane window was rendered
- **THEN** full escaped paths and the current cursor name remain inspectable with scrolling, without another listing/content-window read

#### Scenario: Cursor ownership changes before repaint
- **WHEN** the cursor, active tab or source changes, including feeding Find results
- **THEN** details uses core's current CursorPath and does not present the prior cached row as current

### Requirement: Terminal cursor and selection remain independent
Every listing SHALL reserve independent cursor and selection markers. The active cursor SHALL use a marker in the chosen accent, brass by default, in the explicit refresh palettes, and selected rows SHALL use a distinct selection fill with readable text. An inactive cursor SHALL remain identifiable without appearing active. All combinations SHALL retain meaning in System, named ANSI and colorless rendering. Explicit RGB Daylight and Night roles SHALL derive from finalized desktop semantic colors through tested mappings; existing theme IDs and System terminal-owned colors SHALL be preserved.

#### Scenario: Cursor lands on a selected file
- **WHEN** the core cursor moves onto a selected row and later the other pane becomes active
- **THEN** both markers remain visible, selection remains selected, and only the cursor's active treatment changes

#### Scenario: Plain terminal has no special glyph support
- **WHEN** truecolor or box-drawing support is unavailable
- **THEN** the TUI remains operable with named colors and ASCII markers without requiring a special font, mouse or graphics protocol

### Requirement: Terminal task surfaces share layout and focus rules
Find, viewer/quick view, Locations/network/connections, Jobs, Settings, Help and Commands SHALL use consistent title, content, local status and action regions. Input ownership, drafts and addressed IDs SHALL survive resize and background updates. Hints SHALL come from live terminal bindings for registered commands and the actual mode bindings for local actions. Existing query bounds, find hide/cancel semantics, quick-view restoration, trust refusal and destructive confirmation contracts SHALL remain intact.

#### Scenario: Typing cannot trigger a global action
- **WHEN** a text or secret field owns input
- **THEN** printable characters including q edit that field, pane/file commands do not run, and secrets do not appear in logs or saved design evidence

#### Scenario: Search or viewer restores browse
- **WHEN** the user completes or dismisses find, F3 or quick view through its existing command path
- **THEN** core session effects match that path and the exact underlying pane state and appropriate focus return

#### Scenario: Remote recovery is authoritative
- **WHEN** a network route is unavailable or a connection attempt changes state
- **THEN** the terminal renders the shared route/attempt observation, offers only state-valid addressed controls, retains trust checks, and does not start a separate retry scheduler or use stale rows for file actions

### Requirement: Terminal Jobs separates active work and history with bounded details
Jobs SHALL open to Active, offer separate History, keep selection by stable job ID and expose state-valid controls. The selected job's transfer detail SHALL use the shared bounded observations for overall/current-file progress, paths, measured rate/time and file outcomes. Missing metrics SHALL be labelled unknown. Details SHALL use a split view when wide and a stacked or dedicated view when narrow. Pause, ordinary/recovered resume, cancel, conflict and error paging contracts SHALL remain unchanged.

#### Scenario: Queue reorder cannot retarget a control
- **WHEN** an update reorders or completes the selected job while a confirmation is open
- **THEN** the action remains addressed to that job ID and a stale or invalid action is refused honestly

#### Scenario: Active and History retain independent bounded selection
- **WHEN** Jobs opens, changes between Active and History, reorders or shrinks its current page
- **THEN** it opens to Active, remembers each view's stable selected ID/page, uses the view's authoritative total/order generation and a geometry-bounded window capped at 128, and preserves off-page or newly terminal inspection without an all-page scan

#### Scenario: Background refresh cannot authorize an unseen conflict
- **WHEN** Jobs painted one parked collision and another consumer advances that same job to a distinct collision before the old choice is used
- **THEN** the old displayed/captured generation refuses without changing the second target bytes; v Review queries only that same job and explicitly paints its new facts before a fresh choice is authorized

#### Scenario: Partial job surfaces do not authorize collision decisions
- **WHEN** an ordinary List repaint or navigation displays a fresh collision, or Details or Issues opens from that List
- **THEN** eligible conflict keys refuse without resolving the collision until Enter opens Actions or v Review explicitly presents the same job's captured generation, source, target, existing kind and size; primary Pause/Resume, captured cancellation and ineligible conflict-key no-ops retain their existing behavior

#### Scenario: Actions preserves line breaks as path identity
- **WHEN** a parked conflict's source or target contains LF or CRLF, including text resembling a fact label
- **THEN** Actions escapes each complete path before adding structural lines, and its full escaped source, target, generation, existing kind and size remain inspectable through narrow scrolling, resize and explicit same-job v Review without changing its captured address or fixed valid controls

#### Scenario: Inspection owns an address independently of the list
- **WHEN** the list's selected row or Active/History view changes while Actions or a cancellation confirmation retains a captured job
- **THEN** inspection/control keeps that exact ID, unknown-job and query-refusal outcomes remain distinct, and successful stale Pause/Cancel is followed by an authoritative exact-ID query rather than a fabricated Paused/Cancelled outcome

#### Scenario: Details fetch only visible work
- **WHEN** the user opens one job's details and pages outcomes
- **THEN** only bounded windows for that job are requested, terminal failures stay terminal, and no frontend estimates are substituted for missing measurements

#### Scenario: Details adapt without losing their captured address
- **WHEN** d Details opens, switches Overview/Files/Issues or resizes between split, stacked and dedicated layouts
- **THEN** the captured job remains inspectable with full escaped route/row paths, independently labelled overall/current-file work, explicit unknown measurements and body-derived windows capped at 128; closing or minimum geometry stops detail reads

#### Scenario: Painted issues acknowledge only their displayed version
- **WHEN** the shipping terminal draw succeeds after rendering one job's Issues version and another failure has since arrived
- **THEN** acknowledgement names exactly that rendered job ID/version, an explicit summary refresh retains attention for unseen issues, failures/history remain intact, and hidden/minimum/query-error/failed-output frames acknowledge nothing

#### Scenario: Provider waiting is observation rather than retry authority
- **WHEN** the selected transfer is actually suspended on a shared provider recovery attempt
- **THEN** Details displays that attempt's ID, generation, stage and optional observed delay with retained progress and honest unknown measurements; ordinary confirmed Cancel remains job-scoped and no frontend timer resubmits, resumes or retries work

#### Scenario: Old recovery replies cannot replace newer terminal or captured facts
- **WHEN** a lower-job-generation waiting/file reply or another job's reply arrives after newer inspection or terminal observations
- **THEN** its captured ID/generation is checked before applying it, newer facts stay in force, terminal failure/completion/cancellation is not revived, and recorded failure inspection does not offer an unsupported failure Retry

#### Scenario: Provider-local references are not globally ordered
- **WHEN** a fresh synchronous observation switches from destination to source recovery with the same provider-scoped attempt number and lower local generation, including within the same job generation/item
- **THEN** the fresh shared observation is displayed without comparing incomparable owners, while job-generation/address/terminal guards remain in force and no provider control is authorized by those read-only facts

### Requirement: Terminal Settings and Help use shared typed state
The TUI SHALL provide Appearance, Keymap, Tools and General settings with search, keyboard navigation, a bounded terminal appearance sample and truthful load/save errors. Existing typed loaders and persistence contracts SHALL be reused without overwriting unrelated frontend preferences. Desktop-only appearance values SHALL be labelled as such and SHALL NOT change terminal row geometry. Keyboard Help SHALL search the live terminal command/binding catalog, support category/unassigned views and details, and return from the corresponding Keymap entry with search/position preserved. Commands SHALL retain execution through the ordinary shared path.

#### Scenario: Theme edit persists without changing desktop density
- **WHEN** the user selects Daylight in terminal Appearance and saving succeeds
- **THEN** the terminal uses the light theme, reopening reads that same persisted ID, and unrelated density/icon values are preserved

#### Scenario: Settings save fails
- **WHEN** an edit cannot be persisted
- **THEN** the relevant section shows the error and retry path, does not claim a saved value, and keeps the last valid state available

#### Scenario: Help reflects a rebound command
- **WHEN** a user changes a supported terminal binding in Keymap and returns to Help
- **THEN** Help and the appropriate shortcut hints reflect the saved binding and preserve the previous help search and position

### Requirement: Terminal network address inspection reflects consumer capability
Network and Server actions SHALL preserve the captured endpoint, pane, tab and route observation. Full canonical addresses and untrusted name/reason/mount fields SHALL remain inspectable through escaped, cell-aware facts at supported minimum geometry, with reachable fixed actions. Where this TUI has no wired text clipboard writer, Copy address SHALL be explicitly disabled with the actionable reason `TUI clipboard writer unavailable`, rather than infer an OS/protocol limitation, launch another application or report false success.

#### Scenario: Disabled Copy address retains the exact target
- **WHEN** the user activates Copy address in this TUI without a wired clipboard writer
- **THEN** the action reports its consumer-specific refusal, retains the exact address and stable captured target for inspection, and changes no jobs, navigation or clipboard

#### Scenario: Minimum facts paging loses no address cells
- **WHEN** a Network action's facts wrap across a 24×6 terminal with long addresses, wide/combining text and control characters
- **THEN** paging uses the actual visible facts height, every full field remains inspectable, controls are escaped before structural wrapping, and action choices remain reachable

### Requirement: Terminal viewer exposes shared search and navigation
The full viewer SHALL expose the existing shared text-search and line/offset navigation capabilities with mode-appropriate labels, validation and no-match/error states. Quick view SHALL retain its separate navigation and ownership contracts. All content reads SHALL remain bounded by the actual viewport.

#### Scenario: Search and goto use real content
- **WHEN** the user searches a viewed text file or enters a valid target line
- **THEN** the shared viewer session moves to the actual match or line and the terminal renders the bounded resulting window

#### Scenario: Invalid navigation preserves content
- **WHEN** a requested target is invalid or a search finds no match
- **THEN** the viewer shows the specific result without losing its last valid content or issuing an unbounded read

### Requirement: Terminal Find exposes complete shared criteria and refinement
The terminal SHALL expose the finalized typed search criteria through keyboard-reachable basic/advanced presentation: resolved scope and provider-qualified roots; name mode/target/case; independent content mode/case/whole-word; entry kind, extension groups, size and modified-date/age bounds; hidden-entry handling, depth and file/folder exclusions. Submission SHALL use the ordinary shared start path and preserve drafts on typed validation failure. Saved and recent criteria SHALL load as drafts without starting a search; save/rename/delete and recent clear/recording controls SHALL use shared persistence/settings and display real errors. Result refinement SHALL use core filtering/sort without another walk, and preview/skipped reasons SHALL be addressed and bounded. A late preview SHALL not replace a newly highlighted hit. Partial, skipped/unknown and failed coverage SHALL remain distinct from complete matches.

#### Scenario: Advanced criteria reach the shared search
- **WHEN** terminal acceptance submits distinct name/content cases, kind/size/depth/exclusion criteria against a nested fixture
- **THEN** shared submitted criteria and exact hit paths match those choices, without a private frontend search or implicit scope change

#### Scenario: Loading saved criteria starts nothing
- **WHEN** the user loads a saved or recent search while another session is active
- **THEN** the complete draft changes while the running session and results remain unchanged until explicit Start, and write/load errors retain useful drafts and prior data

#### Scenario: Refinement and preview keep stable identity
- **WHEN** a result outside the first window is refined, sorted, selected and inspected while new hits arrive
- **THEN** core returns its stable session/hit identity without a second walk, only bounded addressed preview/skipped windows are read, and stale responses cannot replace the newly selected context

### Requirement: Terminal redesign has visual and real-binary acceptance
The redesign SHALL include deterministic cell/style checks and real-binary PTY acceptance using existing harnesses. Captures SHALL record terminal dimensions, color capability, theme, fixture and binary provenance. Acceptance SHALL cover T01–T08 from the design, wide/narrow/minimum geometry, state combinations and errors. Tests SHALL assert domain effects and bounded work; browser mockups SHALL NOT count as terminal runtime evidence.

#### Scenario: File workflow proves the side effect
- **WHEN** acceptance drives copy, conflict resolution and Jobs controls through the release TUI
- **THEN** it verifies exact destination bytes and durable job outcomes in isolated stores, alongside the rendered state

#### Scenario: Visual matrix catches lost selection
- **WHEN** cell/style tests render selected and cursor-selected rows on both active sides in RGB, System, ANSI and colorless interpretations
- **THEN** each state remains distinguishable and layout is verified at 120×36, 80×24, 60×20, 24×6 and unusably small dimensions

### Requirement: Terminal favorites use the completed shared navigation contract
The TUI SHALL expose a search-first Favorites picker through the live hotlist binding and command discovery after workspace-favorites-navigation completes. It SHALL consume core's bounded favorite/folder/completion observations and explicit captured pane/tab intents, opening on a Favorites view that lists only saved favorites, with Recent, Open tabs and, when available, Project and Suggested as further views and no All view, exact target inspection, stable selected IDs and visible current/new/other/existing-tab actions. Other-pane actions SHALL preserve source focus/selection. The terminal SHALL use shared record identity, ranking, session recents and quick-key assignments and SHALL NOT maintain its own favorite store or ranking implementation. Terminal-safe action bindings SHALL remain discoverable when a terminal cannot distinguish proposed desktop modifiers.

#### Scenario: Terminal opens the other pane without losing source selection
- **WHEN** the user finds a favorite in the terminal picker and selects Open in other pane
- **THEN** the exact captured destination listing changes while the source folder, focus and selected entries are preserved

#### Scenario: Resize keeps an identifiable selection
- **WHEN** the terminal resizes while searching duplicate-label favorites
- **THEN** query and selected stable ID persist, the distinguishing full target remains inspectable and bounded query sizes follow the new viewport

### Requirement: Terminal favorite management and recovery remain core-owned
The TUI SHALL provide separate save/edit/group/reorder/remove/Undo presentation through shared revision-aware commands, with explicit Save/Cancel and dirty-draft protection. Empty/no-match, limit, missing store, load/save/revision failure, unresolved connection and missing folder states SHALL retain data/drafts and cause-appropriate recovery. Shared sign-in/trust/reconnect SHALL retain the deep-folder and pane intent; disconnected SHALL not imply missing. Existing real-binary PTY acceptance SHALL assert saved IDs/targets after restart, duplicate-label safety, source-state preservation and remote destination contents; browser mockups SHALL not count as terminal evidence.

#### Scenario: Terminal save conflicts with another window
- **WHEN** another process changes a favorite while its terminal editor draft is open
- **THEN** saving the stale draft reports a revision conflict without losing the draft or overwriting the newer store

#### Scenario: Terminal restart uses the same favorite identity
- **WHEN** a favorite is added through the terminal and the binary restarts against the isolated store
- **THEN** the same saved ID/target is returned and activating it reaches the fixture's exact folder contents

### Requirement: The terminal favorites picker offers confirmed transfers to a destination
The terminal Favorites & folders picker SHALL offer Copy selection here and Move selection here for folder results. Their hints SHALL come from the shared scoped binding metadata and SHALL be terminal-safe. The actions SHALL act on the invoking pane's chosen set, recorded through the shared capture when chosen. They SHALL open a terminal transfer confirmation that shows the operation, the source pane, the recorded item count and the destination. No job SHALL exist before the user confirms.

Enter SHALL confirm, and Escape SHALL return to the picker with its query and selection kept. Unavailable destinations and empty chosen sets SHALL show their reason instead of opening the confirmation.

Where the terminal transfer confirmation has an editable destination, plain text SHALL suggest favorites under the same rules as the desktop field:
- favorites only, with direct matches;
- no initial highlight;
- a choice fills the destination and never confirms; and
- Enter confirms the literal text.

The terminal SHALL NOT keep its own favorite store, ranking or destination resolution.

#### Scenario: Terminal copy to a favorite is confirmed
- **WHEN** the release TUI binary opens the favorites picker, highlights favorite Archive, triggers Copy selection here and confirms
- **THEN** the recorded files' bytes land in Archive's folder and exactly one job completed

#### Scenario: Escape from the confirmation creates nothing
- **WHEN** the terminal transfer confirmation opened from the picker is dismissed with Escape
- **THEN** the picker is shown again with its query and selection, and no job exists

### Requirement: The TUI presents the shared Favorites quick menu
The TUI SHALL open a compact quick menu when the quick-menu command executes, whether from the command palette or a user binding (it has no default chord). The menu SHALL be anchored to the active pane's header and built only from core's quick-menu view: the same sections, cap, More count, slot map and dedupe. It SHALL use order 9's menu and focus conventions. Up/Down, Home/End and Enter SHALL navigate and activate. Digits 1–9 SHALL open slotted favorites. Other printable characters SHALL only move focus. Escape SHALL close without running a workspace command. More SHALL open order 9's Favorites picker for the same captured pane. The TUI SHALL NOT keep its own favorites list, ordering or cap. Resizing SHALL preserve the focused item identity or close the menu cleanly if it cannot fit.

#### Scenario: Palette opens the quick menu and a digit navigates
- **WHEN** the user runs the quick-menu command from Ctrl+P and presses 2, which is assigned to favorite `Logs`
- **THEN** the active pane navigates to `Logs` and the real PTY listing shows its contents

#### Scenario: Terminal and desktop show the same model
- **WHEN** the same store and session recents are queried by the TUI menu and by quickthorn-cli
- **THEN** both present identical section order, rows, counts and slot digits

### Requirement: The TUI shows saved-folder state and favorite chords
The TUI pane header SHALL show the core saved-folder state as a star marker and the favorite label, following order 9's glyph fallback and truncation rules, and SHALL hide the label before hiding path information when narrow. Showing this state SHALL NOT change any binding or entrance behavior. Terminal Keyboard Help SHALL list favorite chords with their labels or missing/unavailable states from the shared command listing. A favorite chord pressed in the TUI SHALL navigate through the shared command, not open the picker. Favorite chords that the terminal composition displaces or that the terminal cannot deliver SHALL be identified in terminal help, not silently omitted.

#### Scenario: Saved folder is marked in the header
- **WHEN** the left pane shows a folder saved as `Quickthorn` in an 80-column terminal
- **THEN** the left header shows the star marker with a truncated `Quickthorn` label, and navigating to an unsaved folder removes it

#### Scenario: Favorite chord works in the terminal
- **WHEN** `Alt+Shift+H` is bound to favorite `Quickthorn` in the shared overrides file and pressed in the TUI
- **THEN** the active pane opens `Quickthorn` without showing the picker, and terminal help lists `Alt+Shift+H → Quickthorn`

### Requirement: The terminal Favorites picker presents places through shared contracts
The TUI Favorites picker and manager SHALL use core's observations and commands to present the following, and SHALL NOT keep their own store, ranking or activation logic:
- pair rows with both sides, their targets and preset summaries
- the pair Open, Open in current tabs and Open swapped actions
- Open group as tabs with its eligible count and the truncation confirmation
- Add both panes as pair
- Undo open feedback
- manager fields for kind, sides and presets

Actions SHALL have visible hints that work in every terminal, so no action depends on modifier combinations a terminal cannot distinguish. Detail views SHALL show each target in full. The existing picker's query, selected ID and editor draft SHALL survive a resize.

#### Scenario: Terminal pair opening preserves source tabs
- **WHEN** a pair is opened from the terminal picker while the active tabs have marked files
- **THEN** each pane shows its side's target in a new or reused tab, and the prior tabs keep their folders and marks

#### Scenario: Narrow terminal keeps both sides inspectable
- **WHEN** the terminal is resized to a narrow width while a pair row is selected
- **THEN** the selection stays on that pair, and a detail view shows both complete targets and their preset summaries

### Requirement: The real TUI binary proves place workflows
The PTY acceptance loop SHALL cover these place workflows against an isolated store:
- adding a pair from both panes
- setting a preset
- restarting the binary
- opening the pair
- opening a group as tabs
- Undo open

The loop SHALL assert the exact target listings, the tab strips, the newest-file cursor and the persisted records.

#### Scenario: Restarted TUI opens a preset pair
- **WHEN** the TUI saves a pair with a newest-file preset, restarts against the same store, and opens the pair
- **THEN** both panes list their targets, and the preset side's cursor is on its newest file

### Requirement: Terminal path entry accepts alias paths
The terminal Favorites & folders picker and the search form's root field SHALL submit their entry text to core and render core's alias classification. Rendering SHALL cover the Open path result with the favorite label and resolved destination, bounded alias completions, Tab acceptance, and typed errors with suggestions and the `./@name` hint. The TUI SHALL NOT keep its own alias parser, index or store. Every 8b destination mode SHALL be available for an alias Open path result. A stale resolution at Enter SHALL show the new destination and wait for another deliberate activation. These text fields SHALL accept `@` and other printable characters that the terminal reports with Ctrl+Alt modifiers because they were produced through AltGr, and such characters SHALL NOT resolve as chords.

#### Scenario: AltGr @ reaches the picker
- **WHEN** the terminal delivers `@` with Ctrl+Alt modifiers while the picker's field has focus
- **THEN** `@` is inserted and alias completion starts, instead of the key being ignored or run as a chord

#### Scenario: Alias sub-path opens through the packaged binary
- **WHEN** the pseudo-terminal acceptance loop types `@proj/src` and presses Enter
- **THEN** the captured pane lists the exact fixture `src` folder, and `./@types` still opens the literal relative folder

### Requirement: The TUI pane renders the parent entry as navigation
The terminal pane SHALL render the parent entry that core emits as the first
row of a non-root directory, with an up-arrow marker, `..` as its name, empty
Ext, Size and Modified cells and no mark. It SHALL identify the entry by the
wire flag, never by its name. The cursor SHALL be able to rest on it, and
activating it SHALL perform the same operation as `nav.parent`. It SHALL NOT be
markable, SHALL NOT count in the pane's item or selected-size totals, and SHALL
NOT be a target of any file operation.

#### Scenario: Enter on the parent entry goes up one level
- **WHEN** the cursor is on the parent entry in the terminal pane and the user presses Enter
- **THEN** the pane navigates to the parent directory, identically to invoking `nav.parent`

#### Scenario: Marking skips it
- **WHEN** the user marks all entries in a non-root directory
- **THEN** every content entry is marked, the parent entry is not, and the totals count content entries only

### Requirement: The TUI presents Suggested destinations and suggestion controls
`quickthorn-tui` SHALL resolve `QUICKTHORN_FOLDER_SUGGESTIONS_FILE` or the core default suggestions path, and SHALL attach the store to its in-process workspace. A missing, corrupt, newer-version or undeletable store SHALL NOT prevent browsing, and SHALL remain available as a typed startup diagnostic.

The terminal Favorites picker SHALL offer the core Suggested view in the same place and with the same bounds as the desktop, SHALL label matching suggestions under Not in favorites while text is typed, and SHALL NOT list them in the Favorites view while the search is empty. Forget suggestion, Never suggest this folder and Add to favorites SHALL be available through the picker's row-action surface with visible hints, and SHALL reserve no global chord. The terminal Settings view SHALL expose the suggestion switch, the include switches, the exclusion list and Clear suggestions with confirmation, all through shared typed paths. The real TUI binary SHALL prove these workflows with persisted-file assertions.

#### Scenario: Suggested survives a TUI restart
- **WHEN** the TUI visits folders with an isolated suggestions file, exits, restarts and opens the picker
- **THEN** the Suggested view lists those folders in core rank order, and the Favorites view lists only favorites

#### Scenario: Corrupt store preserves browse
- **WHEN** the TUI opens with a malformed suggestions file
- **THEN** panes remain usable, the backup file exists, and the startup diagnostic names the recovery

#### Scenario: Forget from the terminal picker
- **WHEN** Forget suggestion is chosen on a Suggested row in the PTY acceptance loop
- **THEN** the row disappears and a fresh load of the suggestions file lacks that folder

### Requirement: Terminal favorites present dynamic targets through shared contracts
The terminal Favorites & folders picker and manager SHALL show dynamic favorites with their canonical template and a dynamic marker. The selected row SHALL show the no-I/O resolved path. File-system favorites SHALL resolve only through an explicit show-target action or activation, and a pending resolution SHALL be cancellable. Enter SHALL send the displayed expected destination, and a resolution-changed result SHALL be reported without navigating. Typed errors SHALL be shown in text. Creatable missing folders SHALL be confirmed through the TUI's name prompt and confirmation path. That path SHALL dispatch the confirmed create-missing-folder command, and cancellation SHALL create nothing. The manager SHALL support the Dynamic target type with native-variable conversion and typed validation errors. The TUI SHALL NOT parse templates or resolve targets itself.

#### Scenario: Terminal shows the resolved date folder
- **WHEN** a date-template favorite is selected in the terminal picker
- **THEN** its resolved path is visible before Enter and Enter opens that folder

#### Scenario: Terminal create requires the prompt
- **WHEN** a creatable missing templated folder is reported and the user answers no at the confirmation prompt
- **THEN** no folder is created and the pane is unchanged

### Requirement: Terminal picker shows project places
The terminal Favorites picker SHALL render the invoking pane's project results as a Project view headed with the project root folder name, with a Project marker, label, relative target and group on each row, from the same bounded core queries used by the desktop. Project places SHALL NOT be listed in the Favorites view while the search is empty. Pending, invalid and disabled statuses SHALL render as one status line; invalid SHALL expose its diagnostics and the show-file action. Activation SHALL use the picker's existing destination modes and shared commands, and Add to favorites SHALL dispatch the shared command. The TUI SHALL NOT perform its own discovery or read project files.

#### Scenario: Terminal project navigation
- **WHEN** a PTY session inside a fixture project opens the picker, filters Project and activates a place
- **THEN** the pane lists the target folder and the rendered picker showed the project name, relative target and Project marker

#### Scenario: Invalid project in the terminal
- **WHEN** the invoking pane's project file is invalid
- **THEN** the picker shows one status line with a diagnostics view and all other sources remain usable

### Requirement: Terminal favorites show health and confirm relocation through core
The terminal Favorites picker and manager SHALL render the shared recorded health and identity status in compact text that does not rely on color alone. When an explicit open returns a relocation offer, the TUI SHALL show the full candidate path with Update and open, Open once and Cancel, and SHALL confirm through `hotlist.relocate`. Every other resolution outcome SHALL be shown with its own message and no update action. The TUI SHALL NOT probe folders, capture identities or maintain its own health records.

#### Scenario: Terminal relocation uses the shared command
- **WHEN** a missing favorite with a renamed folder is opened in the TUI and Update and open is chosen
- **THEN** the shared command updates the favorite, the addressed pane lists the new folder, and a fresh CLI query shows the same target

#### Scenario: Terminal health is text
- **WHEN** a favorite's latest recorded outcome is a failure
- **THEN** its row shows the cause and day in text rather than only a color change

### Requirement: The TUI renders the command dock from core state
The TUI SHALL render a one-line dock above its footer, with the pane folder
prompt, per-tab draft and mode chip, driven by the same `cmdline.*` commands and
queries as the desktop. Ctrl+O (terminal variant) SHALL focus it. Enter SHALL
submit, with the same two-step destructive confirmation as the desktop. Esc
SHALL return to the pane keeping the draft. Captured output SHALL open a bounded
full-screen output view that renders core output windows and closes with Esc.
From an empty dock, F3 SHALL reopen the latest retained run for that tab.
The output view SHALL support reading beyond the right edge and stopping a live
captured command with F8 or Ctrl+C. Tab SHALL cycle completions, and the
history chooser SHALL recall an entry for editing before submission.
Shift+Enter, where the terminal distinguishes it, or the Commands palette entry
SHALL suspend the TUI, run the line interactively on the real terminal in the
pane folder, and restore the TUI afterwards.

#### Scenario: Browse and enter a command in a six-row terminal
- **WHEN** the terminal is 24 columns wide and six rows tall
- **THEN** browsing preserves the pane body height, Ctrl+O reveals the command field, and Esc restores the browsing layout

#### Scenario: Revisit a running command
- **WHEN** the user leaves captured output with Esc, returns to that tab's empty dock and presses F3
- **THEN** the same run's output is visible and the user can stop the run from the keyboard

#### Scenario: TUI runs a line and shows output
- **WHEN** the real TUI binary focuses the dock with Ctrl+O, types a line that prints `hello`, and presses Enter
- **THEN** the output view shows `hello` with the exit status, and Esc returns to the pane with the dock still showing the prompt

### Requirement: The TUI search workspace exposes the search method and index source
The TUI search workspace SHALL offer a Search method field cycling Folders, Index when possible and Index only (`index` `off`, `auto`, `require`). The field SHALL be prefilled from `find.use_system_index` and SHALL show the backend availability from `Query::FindIndexStatus`. The status line SHALL name, from shared status only, whether results came from the index (backend and freshness), any fallback reason, the stale-entry count and partial coverage. A key action SHALL re-run the submitted criteria with `index: off`. An `IndexUnavailable` start rejection SHALL leave the form, prior results and pane state intact, with the typed reason shown.

#### Scenario: Index source in the status line
- **WHEN** a TUI search is answered from a fake index with `AsOf` freshness
- **THEN** the status line names the backend and the index age, and does not show the complete-folder-search label

#### Scenario: Require rejection keeps the workspace
- **WHEN** the user submits with Index only and core returns `IndexUnavailable`
- **THEN** the TUI shows the reason, and the form and last results stay unchanged

### Requirement: The TUI renders the folder tree within its adaptive layout
The TUI SHALL render the tree from bounded `FolderTree` windows sized to the visible rows and re-query on `FolderTreeChanged`. A tree panel SHALL be drawn only while every visible pane keeps at least 40 columns for its file list; otherwise no panel tree is drawn and the footer SHALL name `Ctrl+F8` (in-pane tree) and the Commands palette. `tree.focus` at such widths SHALL show the tree in place of the active pane's file list until focus returns. In-pane tree mode SHALL work at every usable size. Node states SHALL be distinguishable with ASCII markers and named colors alone. All tree commands SHALL be reachable from the Commands palette.

#### Scenario: Narrow terminal falls back to the in-pane tree
- **WHEN** `ui.folder_tree` is `per_pane` and the terminal is 80×24
- **THEN** no tree column is drawn, both panes keep their file rows, and `Alt+F10` shows the tree in the active pane

#### Scenario: Wide terminal shows a tree column
- **WHEN** `ui.folder_tree` is `shared` and the terminal is 160×40
- **THEN** a tree column is drawn beside the panes and resizing to 80×24 removes it without changing paths, tabs, cursors or selections

#### Scenario: Plain terminal states stay readable
- **WHEN** the terminal has no color or box-drawing support
- **THEN** expanded, collapsed, loading, failed and unavailable nodes are distinguishable by ASCII markers

### Requirement: Terminal rows render file colour slots
The TUI SHALL colour a row's name and extension text from its core-reported `file_color` slot, using the same precedence as the desktop: selection text, then Git ignored dimming when enabled, then the slot, then the kind default. On truecolor terminals with an explicit theme, slots SHALL map to RGB values derived from that theme's desktop slot roles through a checked mapping. Otherwise, including the system theme, slots SHALL map to named terminal colours (`red`→red, `orange`→light red, `yellow`→yellow, `green`→green, `teal`→cyan, `blue`→blue, `purple`→magenta, `pink`→light magenta, `muted`→dark gray) and MUST NOT emit RGB sequences. When colour output is unavailable, rows SHALL render without slot colours, and cursor and selection SHALL keep their existing non-colour markers. The TUI SHALL honour `file_colors_recheck_at` with at most one pending re-query per pane, and SHALL NOT evaluate rules itself.

#### Scenario: Named fallback without truecolor
- **WHEN** COLORTERM is unset and a row reports slot `teal`
- **THEN** its name renders in the named cyan colour with no RGB sequence

#### Scenario: Selection outranks the slot
- **WHEN** a coloured row is selected
- **THEN** it renders in the selection style and its slot colour returns when deselected

### Requirement: Terminal Settings edits file colour rules through core
TUI Settings SHALL provide a File colours screen that lists rules in order with name, slot and condition summary. It SHALL support enable/disable, reorder, delete, add and edit through a keyboard form whose fields match the desktop, and it SHALL show core validation messages with their fix. A preview SHALL colour the active pane's visible rows from the draft, and saving SHALL be explicit with truthful saved, failed and conflict states and a reload action. A load failure SHALL be shown without blocking browse and without overwriting the file unless the user explicitly replaces it.

#### Scenario: Terminal edit persists for every surface
- **WHEN** the user adds a rule in terminal Settings and saving succeeds
- **THEN** `quickthorn-cli colors list` reports the same rule at the same position, and the terminal panes re-query their windows

#### Scenario: Validation shown in the terminal form
- **WHEN** the user enters an unknown slot or an empty size range
- **THEN** the form shows the core message and fix, and nothing is written

### Requirement: TUI History can be filtered, grouped by day and acted on
The TUI Jobs History view SHALL group rows under day headings with the same rules as the desktop, show each row's operation, route summary, status and time, and filter through the core History window query: `f` cycles the status group (All, Problems, Completed, Cancelled), `t` cycles the operation type, and `/` edits the path text with `Enter` applying and `Escape` clearing it. The current filter and the per-status counts SHALL be shown in the Jobs title line. On the selected History row, `R` (Shift+r) SHALL retry failed items when available, `S` SHALL reveal the source and `D` SHALL reveal the destination, each reporting a refusal or missing item in the status line. Existing Active-view and conflict keys SHALL keep their meaning, and the hint line SHALL list the History keys while History is shown.

#### Scenario: Filter to problems in the TUI
- **WHEN** History holds jobs with and without failures and the user presses `f` once
- **THEN** only jobs with failures are listed and the title shows the Problems filter with its count

#### Scenario: Retry from the TUI
- **WHEN** the selected History row has three recorded failed files and the user presses `R`
- **THEN** a linked retry job is submitted and appears in Active

#### Scenario: Reveal a missing source
- **WHEN** the user presses `S` on a row whose source file no longer exists
- **THEN** the active pane opens the nearest existing folder and the status line says the file is missing

### Requirement: Terminal viewer styles core syntax spans and renders formatted developer previews

The TUI F3 viewer and Quick View SHALL style visible text lines using core-reported
syntax spans (`keyword`, `comment`, `string`, `number`, `key`, `type`, and
`operator`) mapped to terminal-safe theme roles while preserving search-match
highlight precedence and cell-accurate horizontal clipping.

In `Auto` preview mode, the TUI SHALL render core's structured key-value preview
and bounded formatted JSON/JSONC and XML previews in terminal-portable lines,
falling back to syntax-highlighted raw `Text` with the fallback reason when core
reports `raw-text`, and allowing mode switching to raw `Text` or `Hex` through
the shared viewer commands.

#### Scenario: TUI text view applies syntax spans without overriding search matches
- **WHEN** the TUI views a `.env` or `.rs` file with active search matches
- **THEN** non-matched tokens use their mapped syntax roles, active and inactive
  search matches retain match styling precedence, and horizontal scrolling clips
  cleanly by terminal cell width

#### Scenario: TUI renders structured key-value and formatted JSON previews
- **WHEN** the TUI opens `.env` or a minified `.json` file in `Auto` mode
- **THEN** the TUI renders the structured key-value entries or pretty-printed
  JSON lines, and pressing `t` switches to raw `Text` via `view.set_mode`

### Requirement: The terminal picker lists favorites under foldable groups
The terminal Favorites picker SHALL render core's outline: one row per result, group headings with their counts in place, pairs in their saved place, and matches that are not favorites under a Not in favorites heading while text is typed. It SHALL NOT keep its own grouping, ordering or fold state. F2 and the picker's own shortcut SHALL switch to the next view in the same order as the desktop.

With an empty search, Left SHALL fold the selected entry's group and Right or Enter SHALL unfold a folded one, except that Left and Right SHALL keep choosing a side while a pair with a dynamic side is selected. Up and Down SHALL skip unfolded headings and stop on folded ones. The new-tab action on a folded heading SHALL open the group as tabs, keeping the existing confirmation above the tab limit, and the same action SHALL be reachable from a selected member. Every one of these actions SHALL have a visible hint and work without modifier combinations that some terminals cannot report. Group jumps with Ctrl+Up and Ctrl+Down MAY be offered in addition.

#### Scenario: Terminal and desktop agree
- **WHEN** a group is folded in the desktop picker and the terminal is then started against the same favorites file
- **THEN** its Favorites picker shows the same headings, counts, order and folded group

#### Scenario: Recents by pressing the shortcut twice
- **WHEN** the release TUI binary receives Ctrl+D twice over a real PTY
- **THEN** the picker shows the Recent view, and the first press had listed only favorites

#### Scenario: Narrow terminal keeps its place
- **WHEN** an 80-column terminal with a grouped list is resized while a favorite is selected
- **THEN** the same favorite stays selected and its full target can still be inspected

### Requirement: The terminal follows Style and Accent
With 24-bit color, the terminal SHALL draw Porcelain, Carbon and Harbor when Style is Modern, derived from the desktop palettes through tested mappings. The active pane border and cursor marker SHALL use the accent resolved by core. Warnings, failures and selection MUST NOT follow the accent. Without 24-bit color, a named accent SHALL map to the nearest named terminal color, and a custom accent or Modern SHALL leave the theme's colors unchanged. System SHALL keep the terminal's own colors. With the default choices, output SHALL be unchanged. Terminal Settings SHALL let the user choose Style, a named or custom accent, and the device-dark theme, and SHALL state where a choice has no effect in the terminal.

#### Scenario: Modern with 24-bit color
- **WHEN** COLORTERM advertises 24-bit color, the theme is `night-quickthorn` and Style is Modern
- **THEN** the listing uses Harbor slate, folders use light blue, selection uses teal and the active pane border uses the resolved accent

#### Scenario: Limited color
- **WHEN** 24-bit color is not advertised and the accent is Teal with a Modern background
- **THEN** the active border uses a named color, no RGB sequence is sent, and the surfaces stay as they were

#### Scenario: Warning under another accent
- **WHEN** the accent is Teal
- **THEN** warnings keep their warning color

#### Scenario: Editing from the terminal
- **WHEN** a user chooses Modern and enters a custom accent in terminal Settings
- **THEN** both are saved to the shared settings and the desktop shows them the next time it reads settings

### Requirement: The TUI answers read-only questions
A job parked on a read-only question SHALL surface in the TUI like a parked collision: a
banner and a bounded decision dialog that names the item, says it is read-only, and offers
delete, delete all read-only, skip, skip all read-only and cancel through the ordinary answer
and cancel commands. The dialog SHALL keep its addressed job across resize and queue changes,
and Escape SHALL dismiss it without answering.

#### Scenario: A read-only question can be answered from the TUI
- **WHEN** a delete job parks on a read-only file
- **THEN** the TUI offers the five answers and choosing delete all read-only dispatches that answer for the addressed job

#### Scenario: Escape leaves the job parked
- **WHEN** the dialog is dismissed with Escape
- **THEN** the job stays parked and no answer is dispatched
