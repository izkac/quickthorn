# transfer-request Specification

## Purpose
Let users review and edit a proposed copy or move destination before a job exists, with shared validation and explicit confirmation across frontends.

## Requirements

### Requirement: A copy or move invoked from the function keys is confirmed before it starts
Invoking copy or move from the function-key surface SHALL open a transfer
request dialog and SHALL NOT create a job until the user confirms it. Abandoning
the dialog SHALL leave no job, no partially written destination and no queue
entry.

Quickthorn is an orthodox dual-pane manager, and every manager in that lineage
confirms a transfer before it starts. The confirmation step is also the only
place a destination can be corrected or a single item renamed while the
transfer is still hypothetical.

#### Scenario: Confirming creates exactly one job
- **WHEN** the user invokes copy with a selection and confirms the dialog
- **THEN** exactly one job is submitted, carrying the destination the dialog
  showed at the moment of confirmation

#### Scenario: Abandoning creates nothing
- **WHEN** the user invokes copy and dismisses the dialog without confirming
- **THEN** no job exists, the queue is unchanged, and nothing has been written

#### Scenario: The dialog does not block the rest of the application
- **WHEN** the transfer request dialog is open while another job is running
- **THEN** that job continues to run and report progress

### Requirement: The destination is editable and pre-filled from the inactive pane
The dialog SHALL pre-fill the destination with the inactive pane's current
directory and SHALL allow the user to edit it as a full path before confirming.

Pre-filling preserves the dual-pane model's central affordance; editing is what
makes the pre-filled value a proposal rather than a constraint.

#### Scenario: The inactive pane supplies the default
- **WHEN** the transfer request dialog opens
- **THEN** the destination field contains the inactive pane's directory

#### Scenario: An edited destination is the one used
- **WHEN** the user replaces the destination with a different directory and
  confirms
- **THEN** the submitted job targets the edited destination, not the inactive
  pane's

### Requirement: Copy in the same folder starts from the source itself
`file.copy_same_folder` SHALL open the copy request with the one chosen item's own path, or the pane's folder when several items are chosen. The desktop SHALL select the name without its extension. The unchanged path SHALL be refused as the source itself, and any other rule of the request SHALL apply as usual.

#### Scenario: Copy a file under a new name beside it
- **WHEN** the user presses Shift+F5 on `/src/a`, changes the destination to `/src/b` and confirms
- **THEN** one copy job writes `/src/b` and `/src/a` stays

### Requirement: A single item is renamed by editing the destination path
With exactly one item selected, a destination naming an existing directory, or ending in a path separator, SHALL be a destination directory.
Any other path SHALL be interpreted as a new name for that item. When more than
one item is selected, the destination SHALL always be interpreted as a directory
and each item SHALL keep its own name.

The dialog SHALL show which interpretation it will apply before the user
confirms.

A single field that means "directory" sometimes and "new name" other times is
the orthodox convention and the reason rename-on-copy needs no separate command.
It is also genuinely ambiguous for a single file whose target directory does not
exist yet, which is why the interpretation is required to be visible rather than
discovered after the fact.

#### Scenario: One item to a new name
- **WHEN** one file is selected and the destination is edited to a path whose
  last segment is not an existing directory and does not end in a separator
- **THEN** the item is transferred under that last segment as its new name

#### Scenario: One item into a directory
- **WHEN** one file is selected and the destination names an existing directory
- **THEN** the item is transferred into that directory under its original name

#### Scenario: Many items always target a directory
- **WHEN** several items are selected and the destination does not name an
  existing directory
- **THEN** the destination is treated as a directory to be used for all of them
  and no item is renamed

#### Scenario: The interpretation is visible before confirming
- **WHEN** the destination field is edited so that the interpretation changes
- **THEN** the dialog states the interpretation it will apply, before
  confirmation

### Requirement: The dialog states what is about to happen
The dialog SHALL identify the operation, how many items it covers, and their
total size when known. Where a total is not known it SHALL say so rather than
display a zero or an estimate presented as fact. When a filter is active, the
dialog SHALL state that the item count and total size cover the selection
before filtering and that the transferred totals are known only after the scan.
When verification or a speed limit is selected, the dialog SHALL say so in its
summary.

A confirmation step that does not say what is being confirmed is a keystroke,
not a safeguard.

#### Scenario: The summary describes the selection
- **WHEN** the dialog opens for a multi-item copy
- **THEN** it states that the operation is a copy, how many items it covers, and
  their total size

#### Scenario: An unknown total is stated as unknown
- **WHEN** the selection's total size cannot be determined
- **THEN** the dialog reports the size as unknown and does not display a
  fabricated number

#### Scenario: A filtered summary does not claim filtered totals
- **WHEN** a filter is entered for a copy of two folders
- **THEN** the summary states that the shown totals are before filtering and
  that filtered totals will be known after the scan, and does not display a
  filtered size

#### Scenario: Verify and limit appear in the summary
- **WHEN** Verify is enabled and a speed limit is set
- **THEN** the summary states that the copy will be verified and limited to the
  chosen rate

### Requirement: The dialog is fully operable from the keyboard
The dialog SHALL be confirmable and dismissable from the keyboard alone, SHALL
place initial focus in the destination field, and SHALL return focus to the
invoking surface when dismissed.

The function-key bar is a keyboard surface; a dialog reachable by F5 but
requiring a pointer to leave would break the workflow it is part of.

#### Scenario: Confirm and dismiss without a pointer
- **WHEN** the user invokes copy and uses only the keyboard
- **THEN** the destination can be edited, the transfer confirmed, and the dialog
  dismissed without a pointer

#### Scenario: Focus returns after dismissal
- **WHEN** the dialog is dismissed
- **THEN** focus returns to the surface that invoked it

### Requirement: An invalid destination is refused before a job exists
The dialog SHALL refuse to confirm a destination that cannot receive the
transfer, and SHALL state why. Refusal SHALL leave the dialog open with the
destination still editable.

Catching an unusable destination here turns a failed job into a corrected
keystroke.

#### Scenario: A refused destination keeps the dialog open
- **WHEN** the user confirms a destination that cannot receive the transfer
- **THEN** no job is created, the dialog stays open with the reason shown, and
  the destination remains editable

#### Scenario: A destination that must not be its own source
- **WHEN** the destination resolves to a location that would make the transfer
  meaningless or destructive, such as a directory being copied into itself
- **THEN** the dialog refuses it and states why

### Requirement: Routes other than the function keys keep their existing behaviour
Transfers invoked by dropping onto a pane, or onto a folder row that is visible
in a pane, SHALL continue to submit without opening the transfer request dialog.

The dialog exists to supply or review a destination that the invocation did not
make visible in a pane. A drop onto a pane or one of its visible folder rows
already names a visible target, and interrupting it would make direct
manipulation slower than the keyboard. Drops onto favorites SHALL open the
transfer request as specified by the favorite-drop requirement.

#### Scenario: A drop does not open the dialog
- **WHEN** the user drops a selection onto a pane or onto a folder row that is
  visible in a pane
- **THEN** the transfer is submitted directly and no transfer request dialog
  appears

### Requirement: The destination field suggests favorites without changing what Enter confirms
The transfer request's destination field SHALL offer matching favorites when its text is non-empty plain text. Plain text means text that the shared path parser does not recognize as an explicit local path or a supported remote address. The unedited prefill and any explicit path text SHALL NOT produce favorite suggestions. Suggestions SHALL come from the destination mode of the shared folder search, and replies for superseded text SHALL be ignored.

No suggestion SHALL be highlighted when the list appears. The user SHALL move into the list with Down, or choose a suggestion with the pointer. Choosing an available suggestion SHALL replace the field text with that suggestion's editable destination text, which ends in a path separator, and SHALL return focus to the field. Choosing SHALL NOT confirm the request, create a job or start a connection. Enter with no highlighted suggestion SHALL confirm the literal field text exactly as it would without suggestions. Escape SHALL close an open suggestion list before it dismisses the dialog. A suggestion that cannot serve as a destination SHALL be shown with its reason and SHALL NOT be choosable. After a choice, later edits SHALL be interpreted as ordinary field text.

#### Scenario: Enter confirms the literal text, not a suggestion
- **WHEN** the user types `archive`, a favorite named Archive is suggested, and the user presses Enter without moving into the suggestions
- **THEN** the request is confirmed for the literal text `archive` under the dialog's normal interpretation, and no favorite's path is substituted

#### Scenario: Choosing a suggestion only fills the destination
- **WHEN** the user moves to the suggestion for favorite Archive and presses Enter
- **THEN** the field contains Archive's exact path ending in a separator, the dialog states that the items go into that directory, no job exists, and a further Enter is required to confirm

#### Scenario: Rename-on-copy text is not hijacked
- **WHEN** one file is selected, the user types `report-v2.docx`, and no favorite matches that text directly
- **THEN** no suggestion list appears, the literal text `report-v2.docx` is preserved, and Enter follows the dialog's normal destination validation without substituting a favorite's path

#### Scenario: Path text shows no favorite suggestions
- **WHEN** the field holds the prefilled inactive-pane directory or any explicit path the user typed
- **THEN** no favorite suggestions are shown

#### Scenario: A disconnected remote favorite cannot fill the field
- **WHEN** a matching favorite's saved connection is not connected
- **THEN** its suggestion states that it is not connected, choosing it leaves the field unchanged, and no connection attempt starts

### Requirement: A transfer request can open for a chosen destination with a recorded source set
A transfer request opened from a destination route SHALL be prefilled with that destination's editable text. The destination routes are a picker Copy or Move selection here action, and a drop onto a favorite. Opening the request SHALL NOT create a job.

The request's source set SHALL be recorded when the route is invoked and SHALL NOT change afterwards:
- For a pane, the source set is that pane's chosen set: the selection, otherwise the cursor row. It is recorded through the existing bounded, stale-checked capture.
- For a drop, the source set is the dropped items.

The dialog SHALL name the source's origin: the left pane, the right pane, or dropped items. It SHALL show this alongside its operation, count and size summary.

Confirming SHALL submit exactly the recorded set to the confirmed destination. Abandoning SHALL leave no job and write nothing. The destination SHALL remain editable, with the same suggestions and validation as a request opened by F5 or F6.

A request SHALL NOT open when:
- the chosen set is empty;
- the chosen set consists only of the synthetic parent entry;
- the pane shows no file rows; or
- the capture is refused as stale.

In each of these cases the reason SHALL be reported. A source that disappears after recording SHALL be reported through the job's normal per-item outcome, never skipped silently.

#### Scenario: Confirming submits the set that was recorded
- **WHEN** the right pane has two selected files, the user chooses Copy selection here on favorite Archive, and the right pane's listing changes before confirmation
- **THEN** confirming submits exactly the two recorded files into Archive, and the dialog named the right pane as their source

#### Scenario: Abandoning a prefilled request creates nothing
- **WHEN** the user dismisses a request opened from a favorite
- **THEN** no job exists, the queue is unchanged and nothing has been written

#### Scenario: Nothing to transfer opens no request
- **WHEN** nothing is selected and the invoking pane's cursor is on the synthetic parent entry
- **THEN** no request opens and the reason states that there is nothing to copy or move

#### Scenario: A stale capture is refused
- **WHEN** the invoking pane's listing is replaced while its chosen set is being recorded
- **THEN** no request opens and the refusal reports the changed source, without substituting another set

### Requirement: Drops onto a favorite open the transfer request
A drop onto an available favorite SHALL open a transfer request instead of submitting a job. The drop's items SHALL be the recorded source set, and the favorite SHALL be the prefilled destination. The operation SHALL be Copy unless the drag started in Quickthorn and ended with Shift held and Ctrl not held, which SHALL request Move. Drops that come from outside Quickthorn SHALL always request Copy.

Drops onto a pane, or onto a folder row that is visible in a pane, SHALL keep submitting directly under their existing rules. Among direct-manipulation routes, only a drop onto a favorite opens the dialog: its destination is not visible in any pane at the moment of the drop.

#### Scenario: A drop onto a favorite waits for confirmation
- **WHEN** files are dropped on favorite Archive in the Favorites drop menu
- **THEN** a transfer request opens prefilled with Archive, and no job exists until the user confirms it

#### Scenario: Shift-drop from Quickthorn requests a move
- **WHEN** a drag that started in a Quickthorn pane ends on an available favorite with Shift held and Ctrl not held
- **THEN** the request that opens is a Move

#### Scenario: External drops request a copy
- **WHEN** files dragged from another application are dropped on a favorite with Shift held
- **THEN** the request that opens is a Copy

#### Scenario: Pane drops keep their direct behavior
- **WHEN** files are dropped on the opposite pane or on one of its visible folder rows
- **THEN** the transfer is submitted directly and no transfer request dialog appears

### Requirement: One destination activation opens at most one request
Repeated activation of the same destination route while a request is opening or open SHALL NOT open a second request or create a job. Repeated activation means a second click, Enter or key press. The only way a destination route can submit is to confirm its request.

#### Scenario: Double activation opens one dialog
- **WHEN** Copy selection here is activated twice in quick succession
- **THEN** exactly one transfer request dialog exists and no job has been created

### Requirement: The destination field accepts alias paths
The transfer destination field SHALL classify its text through the shared explicit-path parser and SHALL accept alias paths. Before confirmation it SHALL show the resolved destination next to the interpretation it will apply. A bare alias, with or without a trailing separator, SHALL always be a destination directory and SHALL NOT be read as a new name for a single item, even when that folder no longer exists. For `@alias/rest` the ordinary interpretation rule SHALL apply to the resolved path. While the text is `@` followed by an incomplete alias, the field SHALL offer bounded alias-name completion in place of favorite text suggestions. It SHALL NOT offer child-folder completion. A remote alias SHALL be usable only when its saved connection is connected, under the same availability rule as favorite destination suggestions. Otherwise it SHALL be refused with the typed reason, and no connection SHALL start.

#### Scenario: Bare alias never renames
- **WHEN** one file is selected and the destination is `@archive`
- **THEN** the dialog states that the file is copied into the archive favorite's folder under its own name

#### Scenario: Sub-path can still rename
- **WHEN** one file is selected, the destination is `@archive/2026/report-v2.docx`, and `2026` exists in the archive folder
- **THEN** the dialog shows the resolved path and states that the file is copied into `2026` as `report-v2.docx`

#### Scenario: Disconnected remote alias is refused without connecting
- **WHEN** the destination is `@server/in` and that saved connection is disconnected
- **THEN** confirmation is refused with the typed not-connected reason, the field stays editable, and no connection attempt starts

### Requirement: A confirmed alias destination is the one displayed
Confirming a transfer whose destination text is an alias path SHALL submit exactly one job carrying the resolved typed destination that the dialog displayed. If the alias resolves differently at confirmation, or no longer resolves, confirmation SHALL be refused with a typed stale-resolution or alias error. The dialog SHALL then show the new resolution with the field editable, and no job SHALL exist until the user confirms again. An unknown, unavailable or invalid alias SHALL be refused before any job exists, and the field SHALL stay editable.

#### Scenario: Re-pointed alias blocks confirmation
- **WHEN** the dialog shows `@archive` as `/data/archive`, the favorite is changed to `/data/archive-2026`, and the user confirms
- **THEN** no job is submitted, the dialog shows `/data/archive-2026`, and a second confirmation submits one job to that folder

#### Scenario: Unknown alias creates nothing
- **WHEN** the destination is `@nosuch` and the user confirms
- **THEN** the unknown-alias error is shown, no job or queue entry exists, and nothing is written

### Requirement: Opening a transfer request leaves unchanged panes alone
Opening the Copy or Move request SHALL capture intent without triggering a generic workspace or pane refresh. A direct addressed transfer that submits a job SHALL retain its normal refresh behavior. Accepted jobs SHALL continue to update their panes through normal job events and watches.

#### Scenario: F5 opens a request without changing the workspace
- **WHEN** F5 or F6 opens an editable request for the current choice
- **THEN** no post-command workspace refresh competes with destination validation and the panes keep their current state

#### Scenario: An accepted job changes storage
- **WHEN** confirmation accepts a job that later publishes file changes
- **THEN** the normal job events and watches still refresh the affected panes

### Requirement: The dialog offers filter, verify and speed-limit options
The transfer request dialog SHALL offer, without leaving the keyboard flow:
- a filter field that accepts the shared filter text and shows its parsed interpretation (included file patterns, excluded file patterns, excluded folders) as the user types;
- a Verify checkbox whose initial state is the `transfer.verify` setting;
- a speed-limit field that is off by default.

Parse errors SHALL be shown inline with the offending item and SHALL block confirmation, leaving the dialog open and editable. When the destination does not support verification, the Verify checkbox SHALL be unavailable with the typed reason. A Verify checkbox the user has not changed SHALL submit no choice, so the `transfer.verify` setting at confirmation applies, except where the checkbox is unavailable: there it SHALL submit Verify off, so the copy proceeds unverified as the dialog showed. A Verify choice the user made SHALL be submitted as made, so a Verify the user turned on is refused with `verify_unavailable` if the destination cannot verify. When the destination is remote, the dialog SHALL state that verification reads the copy back over the connection. Option changes SHALL perform no I/O beyond the destination validation the dialog already does. The options confirmed SHALL be exactly the ones submitted with the job. Abandoning the dialog SHALL discard them and create nothing.

#### Scenario: Filter interpretation is visible before confirming
- **WHEN** the user types `*.rs | target\` into the filter field
- **THEN** the dialog shows that `*.rs` files are included and the `target` folder is excluded, before confirmation

#### Scenario: Invalid filter blocks confirmation
- **WHEN** the filter field holds `*.rs | a | b` and the user presses Enter
- **THEN** no job exists, the dialog stays open, and the error names the extra separator

#### Scenario: Confirmed options reach the job
- **WHEN** the user enables Verify, sets a 10 MB/s limit and confirms
- **THEN** exactly one job is submitted with `verify = true` and a speed limit of 10,485,760 bytes per second

#### Scenario: An untouched Verify follows the saved setting
- **WHEN** the dialog opens with `transfer.verify` off, the setting is changed to on before confirmation, and the user confirms without touching Verify
- **THEN** the job is verified

#### Scenario: An unavailable Verify copies unverified
- **WHEN** `transfer.verify` is on, the destination cannot verify, and the user confirms without touching Verify
- **THEN** exactly one unverified job is submitted

#### Scenario: Options are keyboard-operable in both frontends
- **WHEN** the desktop or TUI dialog is used with the keyboard alone
- **THEN** the filter, Verify and speed-limit controls can be reached, changed and confirmed without a pointer
