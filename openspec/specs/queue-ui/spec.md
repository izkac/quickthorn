# queue-ui Specification

## Purpose
Define how the desktop shows active and completed file operations, explains progress and errors, and lets users control the queue without losing their place in the file panes.

## Requirements

### Requirement: The job panel keeps every job controllable and inspectable
Activating Queue SHALL open an expandable, resizable non-modal drawer at the top of Active, separate from newest-finished-first History. Active SHALL include all unfinished states independently of retained history pages. Rows SHALL expose operation, state, truthful destination summary, progress and Details, with the opaque ID available for inspection. Only state-valid controls SHALL appear: pause, ordinary resume, recovered resume, conflict review and cancel. Controls SHALL occupy fixed Details / Pause-Resume-Review / Cancel slots.

Jobs ending `CompletedWithErrors` MUST remain distinct from success and SHALL provide access to bounded `JobErrors`. Terminal failures/errors SHALL remain discoverable through an unreviewed-issue link without increasing the unfinished count. Parked/recovered jobs MUST remain reachable until acted on or terminal. Opening the drawer SHALL NOT focus or scroll to old history; finishing the final job SHALL NOT switch tabs automatically.

#### Scenario: Running work can be paused
- **WHEN** the panel shows a running job and the user activates Pause
- **THEN** the frontend dispatches the pause command for that job and the next job query reflects the resulting state

#### Scenario: A recovered job uses the recovered transition
- **WHEN** the panel shows an abandoned recovered job and the user activates Resume
- **THEN** the frontend dispatches `ResumeRecovered` rather than ordinary resume

#### Scenario: Completion with errors is not reported as success
- **WHEN** a job reaches `CompletedWithErrors`
- **THEN** History identifies that outcome, bounded failures remain accessible, and an attention link remains until that issue version is reviewed

#### Scenario: Current work is not buried by history
- **WHEN** 100 completed jobs precede a running and a queued job
- **THEN** opening Queue displays the unfinished jobs before any history without requiring a scroll through completed jobs

#### Scenario: Missing Pause does not move Cancel
- **WHEN** adjacent running and queued rows are displayed
- **THEN** their Details and Cancel controls align in the same columns and the queued row has an empty middle action slot

### Requirement: The desktop uses a hybrid conflict card
When a job submitted under `ConflictPolicy::Ask` reaches `AwaitingDecision`, the desktop SHALL automatically open one focused conflict card showing the colliding source and destination names. The card SHALL offer Skip, Overwrite, Rename, and Fail decisions and an apply-to-all choice.

The card MAY be dismissed without deciding. Dismissal MUST NOT send a resolution or change the parked job, and the job panel SHALL remain the source of truth from which the conflict can be reopened. If multiple jobs are parked, the desktop SHALL show one card at a time and MUST indicate the remaining parked jobs in the panel.

#### Scenario: A newly parked conflict opens
- **WHEN** a queried job first enters `AwaitingDecision`
- **THEN** a focused conflict card opens with the collision and every supported decision

#### Scenario: Dismissal leaves the job parked
- **WHEN** the user dismisses a conflict card without selecting a decision
- **THEN** no `ResolveConflict` command is sent, the job remains `AwaitingDecision`, and the panel can reopen the card

#### Scenario: Apply-to-all crosses the boundary as data
- **WHEN** the user chooses Skip and enables apply-to-all
- **THEN** the frontend dispatches `ResolveConflict` naming the job, Skip, and apply-to-all

### Requirement: Name-requiring file commands prompt before dispatch
The desktop SHALL request a name before dispatching make-directory or rename. It MUST dispatch no file command and create no job when the prompt is cancelled or escaped. A confirmed non-empty name SHALL be passed as structured command arguments. Copy and move invoked without an explicit destination SHALL use the transfer request confirmation; direct transfers with an explicit destination SHALL retain their existing submission behavior. Permanent delete SHALL dispatch without a name prompt.

#### Scenario: Make directory receives its confirmed name
- **WHEN** the user invokes make-directory, enters a non-empty name, and confirms
- **THEN** the desktop dispatches the registered make-directory command with that name

#### Scenario: Rename cancellation has no side effect
- **WHEN** the user invokes rename and presses Escape
- **THEN** the prompt closes, no rename command is dispatched, and no job is created

#### Scenario: Copy does not ask for a name
- **WHEN** the user invokes copy with a valid source selection and destination pane without supplying an explicit destination
- **THEN** the transfer request opens with an editable destination rather than a separate name prompt, and no copy job is submitted until confirmation

### Requirement: The desktop resolves a durable queue directory
The desktop shell SHALL open its queue under Quickthorn's platform data directory with a `queue` child by default. When `QUICKTHORN_QUEUE_DIR` is set, its value SHALL replace the complete default queue directory. The resolved path SHALL be passed to the operation engine; queue-location policy MUST NOT move into the operation engine.

If the queue directory cannot be resolved, created, read, or written, the shell SHALL still open for navigation, MUST surface an actionable error identifying the queue location or resolution failure, and MUST NOT claim that write commands are available.

#### Scenario: Platform default is used
- **WHEN** the desktop starts without `QUICKTHORN_QUEUE_DIR`
- **THEN** it opens the journal in the `queue` child of Quickthorn's platform data directory

#### Scenario: Environment override wins
- **WHEN** `QUICKTHORN_QUEUE_DIR` names a writable directory at startup
- **THEN** the desktop opens that directory and does not also open the platform default

#### Scenario: An unusable queue directory does not crash the window
- **WHEN** the resolved queue directory cannot be opened
- **THEN** the navigation shell opens, an actionable queue error is visible, and no file job is accepted

### Requirement: Startup recovery shows and waits
On startup the desktop SHALL reconstruct jobs from the resolved journal and display abandoned and parked jobs in the job panel. It MUST NOT automatically resume any recovered job or resolve any recovered conflict. Filesystem work SHALL restart only after an explicit user command.

#### Scenario: An abandoned job is visible but idle
- **WHEN** the desktop opens a journal containing a job interrupted while running
- **THEN** the panel shows the recovered job and no operation item starts before explicit resume

#### Scenario: A recovered conflict remains parked
- **WHEN** the desktop opens a journal containing an awaiting-decision job
- **THEN** the job remains parked on the recorded conflict and can be resolved through the conflict card

### Requirement: Job events invalidate frontend job queries
The desktop frontend SHALL treat `JobUpdated` as invalidation. It SHALL refresh authoritative queue summary/visible windows and the affected job; when Details or Issues are open it SHALL also refresh the visible detail/file/error queries. It MUST NOT derive progress, conflict content or terminal outcome solely from events or invalidate file listings solely due to a job event. Requests SHALL be coalesced; hidden detail views SHALL not keep detail subscriptions alive, and stale responses for a closed/replaced dialog SHALL be discarded.

#### Scenario: Progress refreshes after invalidation
- **WHEN** `JobUpdated` identifies a changed job
- **THEN** visible job state is re-queried and rendered from the query result

#### Scenario: A missed event is recoverable
- **WHEN** the frontend misses job events and later re-queries
- **THEN** strip, drawer and any visible details recover current authoritative state

#### Scenario: Job invalidation does not refresh listings
- **WHEN** `JobUpdated` arrives without `ListingUpdated`
- **THEN** job queries are invalidated and list-window queries are not invalidated by that event

#### Scenario: Closing Details releases its work
- **WHEN** Details closes before a file-window request returns
- **THEN** extra detail observation stops and that late response cannot reopen or overwrite another dialog

### Requirement: Desktop file operations use Ask
Desktop-submitted copy, move, rename, make-directory, permanent-delete, and trash jobs that collide or need conflict policy SHALL use `ConflictPolicy::Ask` where the operation engine applies conflict policy. Trash items that cannot be accepted by the OS trash fail as item errors rather than conflict parks.

**Exception — create-file:** desktop-submitted create-file jobs SHALL use `ConflictPolicy::Fail`. An existing name MUST fail the item without opening the conflict card.

#### Scenario: A copy still parks under Ask
- **WHEN** the desktop submits a copy that hits an unpredicted collision
- **THEN** the job reaches `AwaitingDecision` and the hybrid conflict card can open

#### Scenario: Trash refusal is an item failure
- **WHEN** the desktop submits trash for a path the platform refuses
- **THEN** the job records a failure for that path and does not open a conflict card for it

#### Scenario: Create-file collision fails without Ask
- **WHEN** the desktop submits create-file for a name that already exists
- **THEN** the job records a failure for that path and does not open the conflict card

### Requirement: Desktop exposes undo in the global activity row
The desktop SHALL place one quiet counter-clockwise-arrow undo button at the
right edge of the global queue activity strip, above the function-key bar and
outside both panes. It SHALL use Quickthorn's vendored regular Phosphor icon and
existing design tokens, and SHALL dispatch `file.undo` through the shared
command route.

#### Scenario: Icon is visibly global
- **WHEN** the two-pane shell renders with or without the function-key bar
- **THEN** the undo button remains beside queue progress and is not contained by either pane

#### Scenario: Pointer activation uses the registered command
- **WHEN** a ready undo button is activated
- **THEN** the desktop dispatches `file.undo` and the resulting reverse job appears in the queue surface

### Requirement: Undo button states are honest and accessible
The button SHALL derive readiness, operation label, and disabled reason from
`Query::Undo`. It SHALL remain keyboard-focusable with `aria-disabled` when
unavailable so its hover/focus tooltip and accessible label can explain the
reason. A ready label SHALL include `Undo <operation> (Ctrl+Z)`. Activation
while unavailable MUST submit no command.

#### Scenario: No action explains disabled state
- **WHEN** the undo query reports Empty
- **THEN** the focusable button is aria-disabled, explains that there is nothing to undo, and dispatches nothing

#### Scenario: Ready copy names shortcut
- **WHEN** the undo query reports a ready copy
- **THEN** the button's accessible label and tooltip contain `Undo Copy (Ctrl+Z)`

#### Scenario: Busy queue blocks activation
- **WHEN** the undo query reports Busy
- **THEN** the button explains that file work must finish and activation submits no undo command

### Requirement: Reference activity strip preserves truthful job controls
The activity strip SHALL present one detailed operation row for one unfinished job, two individually actionable rows for two unfinished jobs, and a named featured operation plus state counts and Queue access for three or more. Each percentage MUST belong to its labelled operation and the compact track SHALL be labelled Overall. No blended queue percentage or unaddressed global Pause/Cancel SHALL be shown. Idle, indeterminate, errors, conflicts and recovered jobs SHALL remain visible and actionable. The existing global Undo contract SHALL remain intact.

#### Scenario: Single job can be paused
- **WHEN** one running job is shown and Pause is activated
- **THEN** the existing pause route targets that job and refreshed core state is displayed

#### Scenario: Two jobs have separate controls
- **WHEN** two jobs are unfinished
- **THEN** each has its own summary, progress and state-valid addressed controls without opening the drawer

#### Scenario: Larger queue names its featured operation
- **WHEN** three or more jobs are unfinished
- **THEN** the band shows state counts and one featured operation chosen by attention, running, paused/recovered, then queued priority, with that operation's own progress and addressed controls

#### Scenario: Idle state retains global access
- **WHEN** no unfinished jobs remain
- **THEN** the compact idle strip retains Queue/History access, an unreviewed-issue indicator when needed, and focusable availability-honest Undo
- **AND** full-height controls have vertical breathing room, History opens the History tab, and the unreviewed issue names the operation and provides a Review action for that job
- **AND** disabled Undo retains its explanation, enabled Undo is visually distinct, and these states remain readable in light and dark themes

#### Scenario: Recovery is not cosmetic success
- **WHEN** a recovered or errored job exists
- **THEN** its real state and valid recovery/error actions remain reachable, with no auto-resume or false completion

### Requirement: Queue ordering and interaction preserve operation identity
Active SHALL order awaiting-decision, recovered-awaiting-resume, running, paused and queued groups, using stable submission order unless the user explicitly reorders waiting work. History SHALL use stable terminal order. Byte updates MUST NOT reorder rows. Regrouping SHALL preserve keyboard focus and scroll anchors by job ID, and a pointer gesture spanning a moved row MUST NOT activate a different job. A pending/refused command SHALL be reported beside the addressed operation.

#### Scenario: Completing a neighbor cannot retarget cancellation
- **WHEN** a row completes or changes group between pointer-down and pointer-up on another job's Cancel
- **THEN** no command is sent to a replacement job and focus remains associated with the original job or a safe surviving control

#### Scenario: Move a waiter without changing the running job
- **WHEN** a user drags a waiting job to another waiting position or presses Alt+Up or Alt+Down on its handle
- **THEN** the engine and Active window use the new order and a stale move cannot retarget another operation

### Requirement: Every unfinished operation has truthful progress
Each unfinished row SHALL have a labelled progress track: known byte or item progress, an empty Not started track for fresh queued work, or indeterminate when the total is unknown. Recovered work SHALL retain known progress. Paused/blocked work SHALL suppress live speed/ETA. Completion SHALL follow authoritative terminal state, not merely 100% transferred bytes. File outcome counts SHALL distinguish copied, skipped and failed from plan items processed.

#### Scenario: Unknown is not zero
- **WHEN** a preparing job has no known denominator
- **THEN** it shows an indeterminate track and no fabricated zero or complete percentage

#### Scenario: Bytes finish before finalization
- **WHEN** transfer bytes reach the total but publication or cleanup is still running
- **THEN** the operation displays its finalization phase and is not announced Completed

### Requirement: Transfer details expose overall and current-file work
Activating the operation title/current-file summary or Details SHALL open a job-addressed dialog immediately. The dialog SHALL show source/destination and location identity, overall progress and file outcomes, optional measured speed/approximate ETA/elapsed time, and separately labelled current-file progress. For small files without a meaningful partial-byte sample, the dialog SHALL show a current name when available and labelled file outcomes in the overall summary instead of a duplicate track. Meaningful partial-byte samples SHALL retain the byte track. Files/Issues tabs SHALL use bounded windows with loaded/total/retained information and explicit unavailable or expired states. Paths SHALL remain readable/copyable without exposing credentials. Other operation types SHALL use their truthful phase and units.

#### Scenario: File and overall percentages differ
- **WHEN** a job is 64% complete overall and its current file is 55% transferred
- **THEN** the dialog displays two separately labelled tracks and their respective byte counts

#### Scenario: Dismissal keeps work running
- **WHEN** Hide or Escape dismisses a running job's Details
- **THEN** no cancel/pause command is sent, the job continues, and focus returns to the invoking control or Queue if it vanished

#### Scenario: Completion preserves inspection
- **WHEN** the inspected job completes
- **THEN** the dialog stays open and displays its final outcome without losing its identity

#### Scenario: Expired file outcomes do not look pending
- **WHEN** a requested outcome lies outside retained observation history
- **THEN** the dialog reports expired detail, retains authoritative total counts and does not label the missing row Waiting or Copied

#### Scenario: Finished jobs hide live-only controls and explain unretained file lists
- **WHEN** the user opens Details for a completed, cancelled, or failed job
- **THEN** live-only fields (Transfer speed, Remaining, empty Current file bar, and the running-operation footer note) are omitted, persisted file rows are shown with verb-matched labels (such as Deleted or Moved to Trash), and when no file rows were saved (e.g., an older pre-format-13 job) the Files tab shows a plain explanation rather than a blank table

### Requirement: Operation surfaces remain accessible in the supported workspace
Queue SHALL expose expanded state and keyboard access without stealing focus on ordinary progress. Details SHALL use the existing modal/focus-return pattern and coordinate with the existing conflict card. Drawer resizing SHALL support pointer and keyboard input. At 1280×800 and 1024×768, enlarged text and long paths SHALL not overlap actions or cause document-level horizontal scrolling. State SHALL use text/icons as well as color; progress SHALL have accessible labels/values, announcements SHALL be limited to meaningful state changes, and reduced motion SHALL be respected across all supported themes.

#### Scenario: Narrow two-operation view remains actionable
- **WHEN** two jobs are shown at 1024×768 with long names
- **THEN** tracks can wrap under labels while Details and valid controls remain reachable and correctly addressed

#### Scenario: Conflict review has one active modal
- **WHEN** Review is activated from the drawer or Details
- **THEN** the existing addressed conflict flow opens without competing focus traps and dismissing it does not resolve the conflict

### Requirement: Operation recovery uses the shared queue and real job state
Operation bands, Active/History and details SHALL consume the core recovery observation. Waiting SHALL be shown only for live suspended execution; failed or attention states SHALL remain truthful. Details SHALL link to the affected location and provider attempt with the action appropriate to that provider. Stop retrying SHALL disclose its shared-job scope; ordinary Cancel SHALL remain job-scoped. No network-specific queue or frontend retry timer SHALL be introduced.

#### Scenario: Inspect an interrupted SFTP copy
- **WHEN** the user opens details for a job waiting on a provider retry
- **THEN** the existing details view shows retained progress, the actual retry stage and a location link consistent with N13

#### Scenario: Inspect an unavailable SMB location
- **WHEN** a job failed after its mount disappeared
- **THEN** the queue shows its actual outcome and location/remount action consistent with N14 semantics without a resume guarantee

#### Scenario: Stop differs from cancel
- **WHEN** a shared retry affects several jobs
- **THEN** the UI names that scope before Stop retrying while Cancel continues to target the selected job

### Requirement: A collision presents both sides before the user decides
A surface presenting a collision SHALL show identifying information for the
existing destination and for the incoming source — at minimum size and, where
the provider reports it, modification time — so that overwrite, skip and rename
are an informed choice. Information the engine cannot report SHALL be shown as
unavailable rather than blank or zero. The conflict card SHALL name the colliding
item once (with the folders involved) rather than repeating full paths, and SHALL
visibly mark which side is newer and which is larger when both values are known
and differ.

Choosing between two files without knowing which is newer or larger is guessing.
This is the one clear advantage the modern file managers hold over the orthodox
ones, and the data is largely already recorded on the parked job.

#### Scenario: Both sides are shown
- **WHEN** a job parks on a collision and the user is presented with it
- **THEN** the existing destination's size and the incoming source's size are
  both shown

#### Scenario: The newer and the larger side are marked
- **WHEN** both sides report a modification time and a size and they differ
- **THEN** the newer side and the larger side each carry a visible mark

#### Scenario: An unreportable field is explicit
- **WHEN** the provider cannot report a modification time for one side
- **THEN** that field reads as unavailable and no placeholder value is displayed

### Requirement: A collision can be resolved with a typed name
A surface presenting a collision SHALL allow the user to supply a replacement
name and dispatch it as the resolution. The surface SHALL NOT offer to apply a
typed name to all remaining collisions.

Typing the name at the moment of collision is what Nautilus and Dolphin do, and
it is the natural second home for the rename the transfer request dialog offers
up front.

#### Scenario: A typed name resolves the collision
- **WHEN** the user types a replacement name and confirms it
- **THEN** the resolution is dispatched carrying that name and the job resumes

#### Scenario: Apply-to-all is not offered with a typed name
- **WHEN** the user is supplying a replacement name
- **THEN** no apply-to-all affordance is presented for it

### Requirement: A job parked on a failure is presented and answerable
The queue surfaces SHALL present a job parked on an item failure with the same
prominence as one parked on a collision — counted in the attention summary,
linked from the drawer, and answerable from the details dialog — and SHALL offer
only the decisions the engine reports as available for that item. When the engine
reports retry with administrator rights as available, the surfaces SHALL offer it
as **Retry with administrator rights** (local key **E**); when the engine reports
it unavailable for an access-denied failure, the surfaces SHALL show the typed
reason in plain words instead of a control.

A failure that parks but does not surface is a job that appears stalled for no
visible reason. Offering a retry the engine will refuse is the failure mode
`OPERATIONS.md` already forbids.

#### Scenario: A parked failure raises attention
- **WHEN** a job parks on an item failure
- **THEN** it is counted in the attention summary and reachable from the drawer

#### Scenario: Only available decisions are offered
- **WHEN** a job is parked on a failure whose item cannot be safely retried
- **THEN** no retry control is presented for it

#### Scenario: Answering resumes the job
- **WHEN** the user answers a parked failure from the queue surfaces
- **THEN** the decision is dispatched for that job and the job leaves the
  awaiting-decision state

#### Scenario: Elevated retry is offered only when available
- **WHEN** a job is parked on an access-denied failure that the engine reports eligible
- **THEN** the failure card offers **Retry with administrator rights**, and choosing it shows Quickthorn's confirmation of the exact action before any OS prompt

### Requirement: Parked work never blocks the workspace
Presenting a collision or a failure SHALL NOT stop other jobs from running or
prevent the user from returning to the panes: one Esc dismisses the presentation,
leaves the job parked and resolvable, and gives the panes the keyboard back. While
the question is on screen, workspace keyboard chords are held back so they cannot
act behind it (see "Conflict review owns its local keyboard flow").

This is already the engine's model and the reason Quickthorn's conflict handling is
better than a modal that freezes the window. Adding failure decisions must not
quietly introduce a blocking prompt.

#### Scenario: The workspace stays usable
- **WHEN** a job is parked and its presentation is on screen
- **THEN** other jobs continue to run, and after Esc the panes are navigable again while the job stays parked

#### Scenario: Dismissal does not decide
- **WHEN** the presentation is dismissed without a decision
- **THEN** the job remains parked and can be answered later from the queue

### Requirement: Transfer presentation explains small-file and skipped work
Transfer views SHALL display engine-owned job byte/file rates and approximate ETA when available. A small file with no meaningful partial-byte sample SHALL use file-count progress rather than an empty current-file byte track; meaningful partial samples SHALL retain the existing byte track. Overall processing SHALL include known skipped work without calling it transferred data. A captured direct-child transfer SHALL show its source parent.

#### Scenario: Small-file copy details
- **WHEN** a many-small-file job has qualifying job-wide samples
- **THEN** Details shows file-count progress, measured files/second and bytes/second, and available approximate ETA

#### Scenario: Skipped-only history
- **WHEN** a job finishes with skipped files and no failures
- **THEN** its terminal presentation is neutral and explicitly lists skipped counts rather than showing an error with zero failures

### Requirement: History opens with a normal bounded page
Opening History SHALL request its configured bounded first page rather than retaining a one-row summary preview. Further pages SHALL preserve existing offset and total semantics.

#### Scenario: Several recent jobs are available
- **WHEN** History opens with several terminal jobs
- **THEN** its normal first page shows them without requiring a one-row Load More sequence

### Requirement: Conflict review owns its local keyboard flow without shrinking panes
A newly presented conflict SHALL focus its available Skip action unless another modal owns focus. Its overlay SHALL be centred over the panes with bounded height and scrollable content, without consuming pane layout height and without covering the activity progress bar, the footer or the History and Undo controls. While the question is on screen it SHALL own the keyboard: workspace chords (Tab, F5, F6, F8, Shift+Delete and every other pane command) SHALL NOT reach the panes, and a key pressed while focus is outside the card SHALL return focus to the card and be handled there. Tab and Shift+Tab SHALL cycle within its available controls; Escape SHALL dismiss without deciding. Labelled single-letter answers SHALL act only while focus is inside the card and outside text editing. Skip all SHALL explicitly send Skip with apply-to-all. Unsupported answers SHALL remain unavailable. Closing SHALL restore a connected previous control only if the card still owned focus, and otherwise focus returns to the active pane. Pointer interaction outside the card and other jobs SHALL remain available.

#### Scenario: The safe default has focus
- **WHEN** a collision opens while a pane owns focus
- **THEN** Skip receives focus and Enter skips only the displayed question

#### Scenario: The opening transfer dialog yields to its conflict
- **WHEN** a conflict arrives before its opening transfer dialog closes
- **THEN** the card focuses Skip after that dialog releases focus and does not steal focus from a different modal

#### Scenario: Keyboard and editing ownership
- **WHEN** Tab, Shift+Tab or an answer letter is pressed in the card
- **THEN** focus stays in its controls and the letter answers the displayed job without feeding pane commands; replacement-name typing remains text

#### Scenario: Workspace chords do not act behind the question
- **WHEN** Tab, F8 or Shift+Delete is pressed while a conflict question is on screen
- **THEN** no pane command runs and no second dialog opens; S, O, U, Enter and Esc still answer or dismiss the displayed question

#### Scenario: Dismiss and continue file work
- **WHEN** the user dismisses the card or clicks a pane
- **THEN** no implicit answer is sent, the parked job remains reviewable, and after dismissal or an answer the keyboard returns to the active pane

#### Scenario: Operations closes from its controls
- **WHEN** Escape is pressed inside Operations without another dialog owning it
- **THEN** the drawer closes without dispatching a pane command

### Requirement: Unavailable Undo shortcuts do not submit work
Desktop shell activation of global Undo SHALL consult core status for every configured binding and menu route. If unavailable, it SHALL show the same short explanation as the disabled global button and submit no Undo command. This SHALL NOT intercept native text-editor Undo. Ready activation SHALL still dispatch the shared command, whose guards remain authoritative.

#### Scenario: Windows trash has an honest recovery path
- **WHEN** the last action was native Windows trash without an exact restore receipt and the user activates Undo
- **THEN** the disabled control explains recovery through the Recycle Bin and no reverse job is submitted

### Requirement: Windows paths use conventional display names

Desktop labels and embedded issue messages SHALL display extended drive and UNC paths using ordinary Windows spelling. The operation SHALL retain its original path identity.

#### Scenario: Inspect a Windows operation issue

- **WHEN** the issue contains an extended drive or UNC path
- **THEN** the user reads a drive-letter path or a double-backslash server and share path

### Requirement: Transfer views show filter, verify and limit outcomes
Transfer Details and history SHALL show:
- a job's filter (its parsed lists) and its counts of excluded files, pruned folders and folders not created;
- its verified and verify-failed file counts;
- its effective speed limit, and whether it is currently waiting on that limit.

Filter counts SHALL NOT be presented as skipped conflict work or as errors. Verify failures SHALL appear in the Issues tab as ordinary item failures naming the file and the kind (`verify_mismatch` or `verify_unreadable`). The current-file track SHALL label read-back as verifying rather than copying. A job that verified every file SHALL say so in its terminal presentation. These views SHALL read the job's bounded observation fields and SHALL NOT compute counts themselves.

#### Scenario: Filtered job in history
- **WHEN** a copy that excluded 12 files and pruned 2 folders completes without failures
- **THEN** its history entry is neutral, not an error, and lists 12 files excluded and 2 folders pruned by the filter

#### Scenario: Verify failure is presented as an issue
- **WHEN** a verified job records one `verify_mismatch`
- **THEN** Details' Issues tab lists that file with a mismatch reason, and the overall counts show the other files as verified

#### Scenario: Read-back is labelled
- **WHEN** the current item is being read back for verification
- **THEN** the current-file track is labelled as verifying, and its bytes are the read-back progress

### Requirement: A job's speed limit is adjustable from its Details
Transfer Details SHALL offer a keyboard-operable speed-limit control for queued, running, paused and parked copy or move jobs. The control SHALL show the current per-job limit and the global limit, and SHALL dispatch the shared speed-limit command. The new value SHALL be shown only after the engine confirms it. A refusal SHALL keep the previous value and show the typed reason. The desktop and TUI SHALL both provide it.

#### Scenario: Lifting a limit from Details
- **WHEN** the user sets a running job's limit to off in Details
- **THEN** the shared command is dispatched, Details shows "No limit" after confirmation, and the measured rate rises as fresh samples arrive

#### Scenario: Refused change keeps the old value
- **WHEN** the user enters a limit below the minimum
- **THEN** Details shows the typed range error with a fix and the job keeps its previous limit

### Requirement: Operations History supports clearing all or dismissing one finished job

When viewing Operations History with at least one finished job, the drawer SHALL expose a `Clear history` action in its header (also reachable from the command palette as `queue.clear_history`) and a per-row remove action (plus the `Delete` key on a focused history row). When unreviewed error jobs exist, `Clear history` SHALL ask for a single inline confirmation naming the unreviewed count before dispatching, and pressing `Escape` SHALL cancel that confirmation before closing the drawer. When no unreviewed error jobs exist, `Clear history` SHALL dispatch immediately.

#### Scenario: Clear history confirms when unreviewed errors exist

- **WHEN** the user activates `Clear history` while one or more terminal jobs have unreviewed issues
- **THEN** an inline confirmation asks to confirm clearing the unreviewed items, `Escape` cancels the confirmation without closing the drawer, and confirming dispatches `ClearHistory` and updates the drawer and attention badge

### Requirement: History can be filtered from a strip above the list
The desktop History tab SHALL show a filter strip with status segments All, Problems, Completed and Cancelled, each showing its count from core, with the Problems count drawn in the danger role when non-zero; an operation-type menu (All types, Copy, Move, Delete & Trash, Rename, New folder, Attributes, Archive, Other); a path field focused by `/` that filters as the user types; and the loaded and total count of matching jobs. Filtering SHALL be performed by core through the History window query, never by hiding loaded rows. Filters SHALL persist while the app runs and reset on restart. `Escape` in the path field SHALL clear its text before it closes the drawer. When a filter matches nothing, the list SHALL say so in words that name the filter (for example "No problems in History") and offer to clear the filters.

#### Scenario: Problems filter narrows the list
- **WHEN** History holds 214 jobs, two of them with failures, and the user chooses Problems
- **THEN** the list shows exactly those two, the strip reads "2 of 2", and choosing All restores the full list at its previous scroll position

#### Scenario: Empty filter result explains itself
- **WHEN** the path filter `lisbon` matches no job
- **THEN** the list says no History entries match "lisbon" and offers Clear filters

### Requirement: History rows are grouped under day headings
History rows SHALL be grouped under sticky headings by the local calendar day of their finish time: "Today", "Yesterday", the weekday name for the rest of the last seven days, then the day and month, with the year added for other years, followed by the full date. Rows without a finish time SHALL appear last under "Time unknown". Grouping SHALL follow the loaded window order and SHALL continue across loaded pages without repeating a heading.

#### Scenario: Headings across days
- **WHEN** History holds jobs finished today, yesterday and five days ago
- **THEN** the list shows Today, Yesterday and that weekday as headings, newest first

#### Scenario: Legacy rows without a time
- **WHEN** a recovered job has no finish time
- **THEN** it appears under "Time unknown" after every dated heading

### Requirement: History rows show what happened and offer direct actions
Each desktop History row SHALL show an operation icon, a sentence title (for example "Copied 214 files"), the source and destination route, a status (failure and success counts for jobs with failures, "Completed", "Completed · N skipped" or "Cancelled at N%"), and the finish time. A row whose retry is available SHALL always show a primary **Retry N** button and, beneath the route, the first two failed items with their reasons and "+N more". Every row SHALL offer **Show source**, **Show destination** (when the operation has a destination), **Details** and **Remove from history**; these SHALL be visible on hover and on the keyboard cursor row and reachable by Tab. A row whose retry is unavailable for a reason other than having no failures SHALL show Retry disabled with the reason as its accessible description. A retry job's row SHALL say "Retry of …" naming the original operation; when the original was removed from History it SHALL say so instead of linking. Starting a retry SHALL not switch tabs; the new job appears in Active and the band.

#### Scenario: Retry from the row
- **WHEN** the user activates Retry 3 on a copy with three failed files
- **THEN** a linked copy job of those three files is submitted, the Active count increases, and the History row shows it was retried

#### Scenario: Show destination opens the other pane
- **WHEN** the left pane is active and the user activates Show destination on a copy of `C:\Pictures\Lisbon` to `E:\Backup\Pictures`
- **THEN** the right pane shows `E:\Backup\Pictures` with the cursor on `Lisbon`

#### Scenario: Old job without failure details
- **WHEN** a job recovered from an older journal had failures
- **THEN** its Retry is disabled and its accessible description says failure details weren't recorded for this job

### Requirement: History rows are fully keyboard operable
With focus on a History row, `Enter` SHALL open Details, `R` SHALL retry failed items when available, `S` SHALL show the source, `D` SHALL show the destination, `Delete` SHALL remove the row from History, `/` SHALL focus the path filter, and Up/Down SHALL move the cursor between rows, skipping headings. A hint line SHALL list these keys while the History tab has focus. These keys SHALL act only while the drawer has focus and SHALL NOT reach the panes.

#### Scenario: Keys act on the cursor row
- **WHEN** the cursor is on a failed delete row and the user presses `R`
- **THEN** that job's failed items are retried and no pane receives the key

### Requirement: History retention is editable in Settings
Settings → General SHALL show a History group with "Keep history for" (days, with "Forever" for 0) and "Keep at most" (entries), using the settings store's ranges and messages. Lowering either value SHALL first state how many entries will be removed and require confirmation before saving.

#### Scenario: Lowering asks first
- **WHEN** the user lowers "Keep at most" from 1,000 to 100 while History holds 214 entries
- **THEN** Settings states 114 entries will be removed and saves only after the user confirms

### Requirement: Finished jobs offer elevated retry and show elevated outcomes
A finished job's Details → Issues view SHALL offer **Retry with administrator rights** for the selected eligible failures (or all eligible failures in the job) when the engine reports any as eligible, and SHALL show each failure's linked elevated job and outcome when one exists. An elevated job SHALL appear in the queue and history as linked to its origin, SHALL show "Waiting for administrator approval" while consent is pending, and SHALL show its consent outcome and bounded per-item outcomes when it ends. These presentations SHALL use the existing bounded windows of at most 128 rows.

#### Scenario: Retry eligible failures of a finished copy
- **WHEN** a copy ended `CompletedWithErrors` with two eligible access-denied failures and the user chooses Retry with administrator rights in Details
- **THEN** the confirmation lists those two actions, and after approval the queue shows a linked elevated job with the outcome of each

#### Scenario: Waiting for approval is visible
- **WHEN** an elevated job is waiting for the OS prompt
- **THEN** the queue shows it as waiting for administrator approval and its cancel control remains available

### Requirement: Compact operation monitoring
Active SHALL size to its job count until manually resized. Details SHALL prioritize byte progress, time and file outcomes, and expose optional speed history, transfer limits, files and issues. Neither selected paths nor plan steps may be labelled as recursive files.

#### Scenario: Inspect a folder copy
- **WHEN** a copy has known byte and recursive file progress
- **THEN** the user can read both measures, inspect recent rates and open either route in a pane without stopping the operation

#### Scenario: Cancel or hide
- **WHEN** the user requests cancellation from the band, drawer or Details
- **THEN** confirmation targets only that job and dismissing the prompt or hiding Details does not cancel it

#### Scenario: Pause a batch
- **WHEN** the user pauses all work and later resumes all
- **THEN** current workers pause at safe boundaries, live waiters are held and neither recovered work nor an unresolved decision is resumed

### Requirement: A job parked on a read-only item is presented and answerable
The desktop queue surfaces SHALL present a job parked on a read-only question with the same
prominence as a collision: counted in the attention summary, reachable from the drawer and
the details dialog, and shown automatically like the collision card. The question SHALL name
the item, say that it is read-only, and offer **Delete**, **Delete all read-only**,
**Skip**, **Skip all read-only** and **Cancel**, each reachable from the keyboard; Cancel
cancels the job. Only decisions the engine reports as available SHALL be offered. It SHALL
follow "Parked work never blocks the workspace": Esc dismisses without deciding.

#### Scenario: The question appears
- **WHEN** a delete job parks on a read-only file
- **THEN** the desktop shows the read-only question naming that file, with the five answers

#### Scenario: Delete all read-only answers for the rest of the job
- **WHEN** the user chooses **Delete all read-only**
- **THEN** the answer is dispatched for that job as delete for all later read-only items and the job leaves the awaiting-decision state

#### Scenario: Cancel stops the job
- **WHEN** the user chooses **Cancel**
- **THEN** the job is cancelled and the items already removed stay removed

#### Scenario: Dismissal does not decide
- **WHEN** the question is dismissed with Esc
- **THEN** the job stays parked and can be answered later from the queue
