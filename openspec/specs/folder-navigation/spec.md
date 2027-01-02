# folder-navigation Specification

## Purpose
Provide bounded folder discovery, session recents, captured pane navigation and durable remote destinations through a shared headless API.

## Requirements

### Requirement: Folder search covers the complete bounded collection
Core SHALL search favorites, bounded session recents and open-tab metadata with All/Favorites/Recent/Open tabs filters, stable result IDs and bounded pages. Default page size SHALL be 50, maximum 200, and query text at most 1,024 UTF-8 bytes. Matching SHALL cover the full accepted collection before paging. All with empty text SHALL preserve saved order followed by up to five deduplicated recents; open tabs SHALL appear through their filter or nonempty All search. Queries SHALL return total/more and revision/query identity without listing directories, probing metadata or starting network requests.

#### Scenario: Match beyond the first page
- **WHEN** a query matches only favorite 999 in a collection of 1,000 favorites
- **THEN** the bounded first result page includes that favorite and no provider calls occur

#### Scenario: Saved order does not learn from visits
- **WHEN** recent usage changes and All is queried with empty text
- **THEN** favorites retain their saved order and recents remain a separate bounded section

#### Scenario: Window is bounded and complete about coverage
- **WHEN** more than 200 matches exist and a caller requests an excessive page size
- **THEN** the query returns a typed invalid-limit error without allocating an excessive window; a valid maximum-size request returns a bounded window and reports remaining matches

### Requirement: Ranking and source identity are predictable
Search SHALL match every query word against label, alias, group or path text without changing the underlying path. Match classes SHALL order results as: exact alias/name; prefix or segment start; substring; subsequence where each word's first matched character starts a field or follows `/`, `\`, space, `-` or `_`; any other subsequence. A query word matches by subsequence when its characters appear in order, with gaps, within one field. Subsequence matches SHALL be included even when direct matches exist and SHALL always rank after every direct match. Destination-mode search SHALL keep direct matching only. Ties SHALL use favorite status, saved order or recent visit sequence, then stable ID. Combined folder results SHALL deduplicate by typed logical target and expose source/existing-tab information. Open tabs results SHALL retain distinct tab IDs and explicit switch-tab semantics. Filesystem canonicalization and globally lowercasing target identities SHALL NOT be used for deduplication.

#### Scenario: Duplicate labels show their distinct parents
- **WHEN** favorites share label `src` with parents `client-a` and `client-b` and the query is `client-b src`
- **THEN** the matching destination retains the `client-b` target and stable ID without changing either favorite

#### Scenario: Existing tab is an explicit action
- **WHEN** a favorite's target already appears in another tab
- **THEN** its ordinary action still opens in the requested target, while an Open tabs result switches to its named existing tab

#### Scenario: Case-sensitive targets remain distinct
- **WHEN** two logical paths differ only by case on a case-sensitive provider
- **THEN** display-text matching can find both but deduplication does not merge their identities

#### Scenario: Loose matches appear below direct matches
- **WHEN** a favorite is named `hlm-reports`, a recent folder is `Projects/halma`, and the query is `hlm`
- **THEN** `hlm-reports` is returned first as a prefix match and `Projects/halma` is also returned, after it, as a subsequence match

#### Scenario: Word-start loose matches rank first among loose matches
- **WHEN** recents `Projects/halma` and `docs/schalmei` exist, `docs/schalmei` was visited more recently, and the query is `hlm`
- **THEN** both are subsequence matches and `Projects/halma` ranks first because its match starts at a word start

#### Scenario: Destination mode stays direct
- **WHEN** a destination-mode query `prjhlm` matches `Projects/halma` only by subsequence
- **THEN** that folder is not returned as a destination

### Requirement: Recent folders persist across restarts
Core SHALL record at most 200 unique successful folder visits, ordered by recent visit sequence. Each successful navigation generation SHALL count once, including empty folders; failure, cancellation, highlights, enumeration batches and passive tab switches SHALL NOT count. `navigation.record_recent_folders` SHALL be a typed setting defaulting true, documented in a checked example, and SHALL be the only switch for recording and keeping recents.

While the setting is on, core SHALL keep recents across restarts in a recent-folders store that is separate from the session, favorites and folder-suggestions stores and owned by core; frontends SHALL reach it only through typed commands and queries. The store SHALL hold, per record, only a local folder path in lossless form and its order; it SHALL NOT hold timestamps, visit counts, file names or remote routes, and SHALL hold at most 200 records, keeping the newest. A visit SHALL be saved only when the folder-suggestions eligibility rules admit it (a completed listing of a local folder on a cached fixed volume that is not temp, trash, Quickthorn's data folder or an unknown volume; network and removable volumes only when their existing include settings are on; not matched by a user exclusion pattern), decided from cached data. Recents of the running session that are not eligible (including remote and archive folders) SHALL stay in memory only.

At workspace start core SHALL restore the stored recents in their saved order, newest first, before visits of the new session. Saving SHALL be debounced and SHALL NOT perform I/O on the navigation or query path. Each save SHALL run under a cross-process lock, reload the store, merge this process's unsaved visits as newer than every stored record, keep the newest 200, write atomically and refresh the in-memory list from the merged result, so that several Quickthorn processes keep one shared list. A save SHALL re-read the setting inside the lock and write nothing when it is off.

Disabling the setting and Clear recent SHALL clear in-memory recents, discard unsaved visits, and delete the store and its temporary and recovery siblings, reporting a typed outcome that names any file that could not be deleted. A process whose last-read store was deleted or replaced SHALL discard its unsaved visits and its restored records at its next save, so that cleared folders do not return. Clear recent SHALL preserve favorite records, folder suggestions and per-tab Back/Forward history. Forgetting or never-suggesting a folder, which already removes it from in-memory recents, SHALL also remove it from the recent-folders store at the next save, and a process that later saves SHALL NOT restore it.

A store that cannot be read as a valid current-version document SHALL be moved aside and treated as empty; a store with a newer version SHALL be neither loaded nor overwritten. Both SHALL be reported once as a store diagnostic and SHALL NOT block browsing or search.

#### Scenario: Streaming navigation records one visit
- **WHEN** a successful listing arrives in many batches
- **THEN** the destination appears once in recents, and cancelled or failed navigation does not add a visit

#### Scenario: Recents survive a restart
- **WHEN** the user visits local folders `A`, `B` and `C` in that order, the process exits after the debounced save, and a new process opens the workspace
- **THEN** a Recent folder query with empty text returns `C`, `B`, `A` in that order without listing any directory

#### Scenario: Ineligible visits stay in memory
- **WHEN** the user visits a temp folder, an SFTP folder and a local project folder, and the process restarts
- **THEN** before the restart all three are recents; after it only the local project folder is restored

#### Scenario: Two processes share one list
- **WHEN** a desktop process visits `A` and a TUI process visits `B` afterwards, and both save
- **THEN** the store holds `B` then `A`, and each process lists both after its next save

#### Scenario: Clear is not undone by another process
- **WHEN** the desktop clears recents while a TUI process still holds restored records and an unsaved visit, and the TUI later saves
- **THEN** the store contains none of the cleared folders and the TUI no longer lists them

#### Scenario: Disable and restart do not retain activity
- **WHEN** `navigation.record_recent_folders` is set false while recents are stored, and the workspace later restarts
- **THEN** recents are empty, the store file is deleted and the outcome reports it, saved favorites remain, and no recent record is restored at the next start

#### Scenario: A forgotten folder stays forgotten after restart
- **WHEN** the user forgets a suggested folder that is also a stored recent, and the process restarts after the next save
- **THEN** the folder is in neither the recents nor the suggestions

#### Scenario: Damaged store does not block browsing
- **WHEN** the recent-folders file is not valid TOML at workspace start
- **THEN** it is moved aside, recents start empty, one store diagnostic is reported, and navigation and folder search work

### Requirement: Explicit paths and completion use captured folder context
Core SHALL distinguish explicit platform paths and supported remote addresses from ordinary search text. Relative paths SHALL resolve against the captured invoking folder route; missing folder context, invalid paths, unsupported schemes and password-bearing addresses SHALL return typed validation errors without navigation. Local folder completion SHALL run asynchronously for only the explicitly typed parent, with bounded windows, bounded concurrent requests, cancellation/query generations and explicit incomplete coverage. Completion SHALL NOT hold the workspace critical lock or materialize a complete directory in the frontend. Remote typing SHALL use cached known targets only and SHALL NOT start connection attempts. Input SHALL never be executed as shell commands.

#### Scenario: Relative path uses the captured pane
- **WHEN** `../design` is entered from a captured `/Projects/quickthorn/docs` folder while another pane becomes active
- **THEN** the explicit target remains `/Projects/quickthorn/design`, or stale capture is reported; it is not resolved against the new active pane or process directory

#### Scenario: Old completion cannot overwrite new input
- **WHEN** completion for an earlier query finishes after the user changes the parent path
- **THEN** the old response is ignored and only current-query results can be activated

#### Scenario: Huge parent does not freeze file work
- **WHEN** local completion traverses a large parent while a file operation is active
- **THEN** completion returns bounded windows with coverage state, can be cancelled, and does not block workspace operations behind provider I/O

### Requirement: Folder results can be picked without navigating
Core SHALL offer a pick-only resolution of any folder search result, favorite ID or explicit path that returns the same typed destination activation would use, plus its display form and source, without changing any pane, tab, cursor, selection, history, recent-folder record or connection state. Pick-only resolution SHALL NOT start connection attempts, listings or metadata probes; a remote destination SHALL be returned as its durable saved-connection reference. Invalid, unsupported or stale inputs SHALL return the same typed errors as activation.

#### Scenario: Picking a favorite leaves the workspace unchanged
- **WHEN** a caller resolves a favorite in pick-only mode while both panes have selections
- **THEN** it receives the favorite's typed destination and every pane, tab, selection, history and recent record is unchanged

#### Scenario: Picking a remote favorite does not connect
- **WHEN** a remote favorite is resolved in pick-only mode while its server is disconnected
- **THEN** the durable saved-connection reference is returned and no connection attempt, listing or sign-in prompt starts

### Requirement: Folder activation preserves explicit pane and tab intent
Shared activation SHALL support captured current tab, new tab in invoking pane, captured other tab, new tab in other pane, and exact existing-tab switching. It SHALL carry pane/tab IDs and relevant route generations through asynchronous work. Other-pane modes SHALL retain invoking-pane focus and selection; ordinary modes SHALL focus their destination. Opening an already-current folder SHALL preserve cursor, selection and history. Local validation failure SHALL retain prior tabs/state and SHALL NOT create a failed empty tab. Remote activation SHALL retain existing prompt/loading/failure semantics without synchronous network preflight.

#### Scenario: Other-pane navigation protects the source
- **WHEN** the source has selected files and a favorite is opened in the other pane
- **THEN** the other addressed tab changes folder while the source path, selection and focus remain intact

#### Scenario: New-tab failure leaves no extra tab
- **WHEN** a nonexistent local folder is requested in a new tab
- **THEN** activation fails with the cause and all prior tabs and selections are unchanged

#### Scenario: Same-folder activation does no work
- **WHEN** the requested folder equals the addressed tab's current logical folder
- **THEN** no listing replacement or duplicate history entry occurs and cursor/selection remain unchanged

#### Scenario: Target changed during remote connection
- **WHEN** a pending activation's tab is closed, moved or navigated elsewhere before connection completes
- **THEN** late completion cannot navigate another tab or overwrite the user's newer route and returns a stale/cancelled intent result

#### Scenario: Repeated activation creates one destination
- **WHEN** Enter or click repeats while a new-tab connection attempt is pending
- **THEN** one intent owns the attempt and at most one destination tab is created

### Requirement: Remote favorites retain durable deep-folder identity
A remote favorite SHALL reference a stable saved-connection ID and provider-relative folder, with no credentials or transient mount-ID dependency. Activation SHALL reuse shared connection/trust/sign-in/cancel/recovery workflows and resolve the folder only for explicit user intent. Renaming a connection SHALL preserve favorites; forgetting it SHALL leave repairable references. Disconnection SHALL NOT be labeled a missing folder without actual access failure. Saving an unsaved remote SHALL first use shared Save connection, then persist the favorite; partial persistence outcomes SHALL be reported separately and retries SHALL not duplicate the connection.

#### Scenario: Reconnect changes the mount point
- **WHEN** a saved remote reconnects under a different runtime mount identity
- **THEN** activating its favorite reaches the same connection-relative subfolder and exact fixture contents

#### Scenario: Removed connection is repairable
- **WHEN** a favorite's saved connection has been forgotten
- **THEN** it remains in the collection with Choose connection/Edit/Remove recovery and no guessed substitute connection

#### Scenario: Connection saved but favorite write fails
- **WHEN** shared Save connection succeeds but favorite persistence fails
- **THEN** the result identifies the saved connection and unsaved favorite, retains the draft and allows retry against the same connection ID

### Requirement: Folder search has a destination mode
Core SHALL provide a destination mode of the shared folder search for destination fields.

Destination mode SHALL:
- search favorites only, across all groups, matching labels, aliases, group names and path segments under the shared ranking rules;
- use only exact, prefix, segment and substring matches, with no fuzzy subsequence fallback;
- return a window of at most 20 results per request, from query text of at most 1,024 UTF-8 bytes;
- cover the complete favorite collection before paging.

When the text is an explicit path or a supported remote address, destination mode SHALL return an empty result that reports path input.

Each result SHALL carry:
- the favorite's stable ID;
- its label, distinguishing path and group; and
- its destination availability.

Destination mode SHALL NOT list directories, probe metadata or start network requests. A caller SHALL be able to identify results that belong to a superseded query generation.

#### Scenario: Match beyond the first window
- **WHEN** a destination-mode query matches only favorite 999 in a collection of 1,000 favorites
- **THEN** that favorite is in the first window and no provider calls occur

#### Scenario: Scattered letters do not suggest a destination
- **WHEN** the text matches favorites only as a scattered subsequence of letters
- **THEN** destination mode returns no results

#### Scenario: Path text is not searched
- **WHEN** the text is `/srv/data`, `~/notes` or a supported remote address
- **THEN** destination mode returns no results and reports path input

#### Scenario: Oversized window is refused
- **WHEN** a caller requests more than 20 destination-mode results
- **THEN** the query returns a typed invalid-limit error without allocating the requested window

### Requirement: Folder results resolve to transfer destinations without side effects
Core SHALL extend pick-only resolution with a destination form. Resolving a favorite ID, a folder search result or an explicit path SHALL return:
- the typed destination;
- its display form;
- the exact editable destination text, ending in the platform path separator; and
- one availability: available, not connected (with the saved connection's ID and label), needs repair (with its reason), not representable as editable text, or unsupported target.

The destination text depends on the target:
- A local target's text SHALL be its exact lossless path.
- A remote favorite whose saved connection is mounted in this workspace SHALL resolve, from in-memory state only, to that connection's current mounted folder in the form a pane's path bar would accept.
- A remote favorite whose saved connection is not mounted SHALL resolve as not connected, with no destination text.

Resolution SHALL NOT:
- change any pane, tab, cursor, selection, history, recent-folder record or connection;
- start a connection, listing or metadata probe; or
- check whether the destination exists.

Checking that the destination exists belongs to the transfer request's validation.

#### Scenario: A local favorite resolves to exact editable text
- **WHEN** a local favorite for `/home/u/Archive` is resolved as a destination while both panes have selections
- **THEN** the destination text is `/home/u/Archive/`, the availability is available, and every pane, tab, selection, history and recent record is unchanged

#### Scenario: A connected remote favorite uses the current mount
- **WHEN** a remote favorite is resolved while its saved connection is mounted, including after a reconnect that changed the runtime mount identity
- **THEN** the destination text names the favorite's folder under the current mount, and no connection or listing work occurs

#### Scenario: A disconnected remote favorite is not a destination yet
- **WHEN** a remote favorite is resolved while its saved connection is not mounted
- **THEN** the result is not connected, names the saved connection, carries no destination text, and no connection attempt or sign-in prompt starts

#### Scenario: A favorite needing repair is reported
- **WHEN** a favorite whose saved connection was forgotten, or an unresolved legacy target, is resolved as a destination
- **THEN** the result reports needs repair with its reason and carries no destination text

#### Scenario: A path that cannot be edited as text is reported
- **WHEN** a local favorite's path cannot be represented losslessly as editable text
- **THEN** the result reports not representable and carries no destination text

### Requirement: Quick-key digits map to fixed favorites independent of the cap
The quick-menu view SHALL include the complete assigned quick-key slot map (at most 9 entries of slot digit to stable favorite ID), including slotted favorites outside the 12 displayed rows. Activating a slot digit SHALL resolve the same favorite ID as 8b's picker-scoped quick key, regardless of filters, the cap or position. The view SHALL NOT assign letter mnemonics or derive accelerators from labels.

#### Scenario: Slotted favorite beyond the cap
- **WHEN** favorite 30 in saved order holds slot 3 and the quick-menu view is requested
- **THEN** the slot map lists digit 3 for that favorite's ID, and activating digit 3 opens that favorite although it is not among the displayed rows

#### Scenario: Reordering does not move a digit
- **WHEN** favorites are reordered after slot 2 was assigned
- **THEN** digit 2 still identifies the same favorite ID

### Requirement: Core reports whether a pane's current folder is saved
Core SHALL determine, for each pane's active tab, whether its current folder's typed target equals the target of one or more favorites. The determination SHALL use an in-memory index maintained per store revision, SHALL perform no I/O, and SHALL NOT canonicalize paths or compare display text. It SHALL report the first matching favorite in saved order (ID, label, optional group name) and the count of any further matching favorites. Remote folders SHALL match only by durable saved-connection identity and provider-relative path. Virtual routes, find-result listings and routes without a durable folder identity SHALL report no match. A store load failure SHALL report an unavailable state, never "not saved".

#### Scenario: Saved folder is recognized without I/O
- **WHEN** the left pane navigates to a folder that is the target of favorite `Quickthorn`
- **THEN** the left pane's observation reports `Quickthorn` with its ID and zero further matches, and no provider call is made for the determination

#### Scenario: Case-distinct targets on a case-sensitive provider
- **WHEN** a favorite targets `/data/Logs` and the pane shows `/data/logs` on a case-sensitive provider
- **THEN** no match is reported

#### Scenario: Store change updates the indicator
- **WHEN** another process removes the favorite for the current folder and the store refresh is observed
- **THEN** the pane observation reports no match at the new revision without the store being reread for each pane query

#### Scenario: Failed store is not "not saved"
- **WHEN** the favorites store failed to load
- **THEN** the pane observation reports the unavailable state rather than an unsaved folder

### Requirement: Pair activation restores both panes with explicit sides
Pair activation SHALL use the captured invoking pane and tab, the opposite pane's active tab, and the route generations recorded at invocation. By default the left target SHALL go to the left pane and the right target to the right pane, whichever pane invoked the pair. A swap argument SHALL exchange the sides for that one activation and SHALL NOT change the stored record.

The default mode SHALL be new tabs. In that mode, each side SHALL reuse the first tab in its pane whose logical target equals that side's typed target. A reused tab SHALL be activated without being navigated, and its cursor and selection SHALL be kept. When no such tab exists, a new tab SHALL be created after validation and appended to that pane's tab strip.

A current-tabs mode SHALL instead navigate each pane's captured active tab through the shared current-tab activation.

After the activation, the invoking pane SHALL have focus. Tabs that the activation did not reuse or navigate SHALL keep their folder, cursor and selection.

#### Scenario: Default opening keeps existing work
- **WHEN** a pair is activated while both panes have selected files in their active tabs
- **THEN** each pane gains or reuses a tab at its side's target, and the previously active tabs keep their folders and selections

#### Scenario: Repeated activation does not multiply tabs
- **WHEN** the same pair is activated twice in new-tabs mode
- **THEN** the second activation reuses the tabs from the first, and no pane gains another tab

#### Scenario: Swap applies to one activation
- **WHEN** a pair is activated with swap from the right pane
- **THEN** the right target opens in the left pane and the left target in the right pane, and the stored pair still lists its original sides

#### Scenario: Current-tabs mode navigates both active tabs
- **WHEN** a pair is activated in current-tabs mode
- **THEN** each captured active tab navigates to its side's target with a history entry, and no tab is created

### Requirement: Pair failures are reported per side and never half-validated
Before either pane changes, every synchronously knowable check for both sides SHALL complete. These checks are local folder validation, target resolution, saved-connection existence, unresolved targets and stale captured tabs. Any failure SHALL leave every pane, tab, cursor, selection and history unchanged and SHALL return a typed error that names each failing side. It SHALL start no connection attempt.

A remote side SHALL be accepted into the shared connection, loading and recovery state without a synchronous network preflight. A later connection or listing failure SHALL affect only that side's tab. That tab SHALL retain the deep folder, the side's preset intent and the recovery actions, while the other side stays as opened.

The activation result SHALL report each side as opened, reused, pending connection, failed with a typed cause, or stale.

#### Scenario: Missing local side blocks both panes
- **WHEN** a pair's left folder no longer exists and its right folder is valid
- **THEN** activation fails and names the left side, neither pane changes, and no tab is created

#### Scenario: Remote side fails after acceptance
- **WHEN** a pair has a valid local left target and a remote right target whose connection fails after acceptance
- **THEN** the left side is opened, the right tab shows the shared recovery state for the saved deep folder, and retrying reaches that folder without reopening the left side

#### Scenario: Forgotten connection is a synchronous failure
- **WHEN** a pair's right side references a saved connection that has been forgotten
- **THEN** activation fails with a repair cause for the right side, and neither pane changes

### Requirement: A group opens as tabs in the invoking pane
Open group as tabs SHALL act on one group in the captured invoking pane. Eligible entries SHALL be the group's single-folder favorites, in saved order. Pairs SHALL be reported as skipped because they target both panes.

One activation SHALL open at most 16 tabs. When more than 16 entries are eligible, activation without explicit truncation acceptance SHALL fail with a typed limit error, report the eligible count and the limit, and change nothing. With acceptance, the first 16 eligible entries SHALL open, and the rest SHALL be reported as a count.

An existing tab in the invoking pane at an entry's exact typed target SHALL be reused rather than duplicated. Local entries SHALL be validated one at a time, before their tabs are created. A failing entry SHALL be skipped with its typed cause, and no empty tab SHALL be created for it. Entries with unresolved targets or forgotten connections SHALL be skipped with their repair cause.

New tabs SHALL be appended in saved order. After the activation, the tab for the first opened or reused entry SHALL be active, and the invoking pane SHALL have focus. When no entry opens or is reused, the activation SHALL fail with typed per-entry causes and change nothing. An empty group SHALL return a typed error.

Remote entries that share a saved connection SHALL use at most one connection attempt per activation.

#### Scenario: Group opens in saved order
- **WHEN** a group of three local folder favorites is opened as tabs from the left pane
- **THEN** three tabs are appended to the left pane in saved order, the first of them is active, and the right pane is unchanged

#### Scenario: Already open folder is reused
- **WHEN** the invoking pane already has a tab at the second entry's target
- **THEN** only the other two entries create tabs, and the result reports the second entry as reused

#### Scenario: Oversized group requires acceptance
- **WHEN** a group with 20 eligible entries is opened without truncation acceptance, and then again with it
- **THEN** the first request fails with the eligible count 20 and limit 16 and no tab is created, and the second opens the first 16 and reports 4 not opened

#### Scenario: Missing entry does not block the others
- **WHEN** one local entry of a group no longer exists
- **THEN** the other entries open, the missing entry is reported with its cause, and no empty tab is created for it

#### Scenario: Shared server connects once
- **WHEN** three remote entries of one disconnected saved connection are opened as tabs
- **THEN** at most one connection attempt starts for that connection, and each tab reaches its own deep folder or shared recovery state

### Requirement: Undo open reverts only untouched effects of the last place activation
The workspace SHALL keep an in-memory receipt for its most recent pair or group activation. A later such activation SHALL replace it, and the receipt SHALL end with the workspace. The receipt SHALL NOT be persisted.

Undo open SHALL revert each effect independently:
- A tab created by the activation SHALL be closed if its route has not changed since the activation and it is not the last tab in its pane.
- A tab navigated in place SHALL go back through its own history if its route generation has not changed since the activation.
- Each pane's previously active tab SHALL be reactivated if it still exists.
- Focus SHALL return to the invoking pane.

A tab changed by the user after the activation SHALL be left as it is, and the result SHALL report it. Undo open SHALL cancel any pending connection attempt owned by a tab it closes. It SHALL NOT change favorite records, files, marks in tabs it does not close, or file-operation Undo. A second Undo open, or one after the receipt is replaced, SHALL return a typed nothing-to-undo result.

#### Scenario: Undo removes a pair's new tabs
- **WHEN** a pair opened two new tabs and Undo open runs before either tab changes
- **THEN** both tabs close, and each pane's previously active tab is active again with its original folder and selection

#### Scenario: Changed tab is kept
- **WHEN** the user navigates one of the pair's new tabs into a subfolder and then runs Undo open
- **THEN** the unchanged tab closes, the navigated tab remains, and the result reports that tab as changed since the activation

#### Scenario: File undo is unaffected
- **WHEN** a file operation finished before a group was opened as tabs, and Undo open then runs
- **THEN** the group's tabs close, and the file operation's Undo remains available and unchanged

### Requirement: Pick-only resolution of a pair names one side
The shared pick-only resolution SHALL accept a pair only together with an explicit side, and SHALL return that side's typed destination without its view preset. A pair without a side SHALL return a typed side-required error that includes both sides' display forms. A group SHALL NOT resolve to a destination. Pick-only resolution SHALL keep its existing guarantee of no pane, tab, cursor, selection, history, recent-folder or connection change.

#### Scenario: Picking the right side of a pair
- **WHEN** a destination form resolves a pair with side right while its server is disconnected
- **THEN** it receives the right side's durable typed destination, and no connection, listing or workspace change occurs

#### Scenario: Unnamed side is refused
- **WHEN** a pair is resolved in pick-only mode without a side
- **THEN** a typed side-required error lists both sides' display forms

### Requirement: Folder search presents pairs and presets truthfully
Folder search SHALL match a pair by its label, alias, group and the path segments of both targets. Every query word SHALL match somewhere in the pair. Pair results SHALL be identified by record ID and SHALL NOT be merged with folder or recent results for either side. Results SHALL expose both targets with their side and each target's preset summary. Group results or group sections SHALL expose the eligible entry count for Open group as tabs. These additions SHALL keep search free of directory listing, metadata and network I/O.

#### Scenario: Search across both sides
- **WHEN** a pair has left target `~/camera/import` and right target `~/photos/2026`, and the query is `import photos`
- **THEN** the pair matches once with both targets and sides, and no provider call occurs

#### Scenario: Pair does not hide a folder favorite
- **WHEN** a single-folder favorite and a pair side share the same target
- **THEN** both appear as distinct results with their own record IDs

### Requirement: Alias paths are an explicit path form
The shared explicit-path parser SHALL classify entry text whose first character is `@` as an alias path of the form `@<alias>` or `@<alias><separator><rest>`. The alias SHALL end at the first separator or at the end of the text. `/` SHALL be a separator on every platform, and `\` SHALL also be one on Windows. The alias SHALL be compared using the favorites store's Unicode lowercase comparison key. It SHALL match only a favorite's alias, never a label, group name, path segment, recent folder or open tab. The rest SHALL be joined below the favorite's folder as literal segments, with no case change and no glob, environment-variable, template or `~` expansion. Empty and `.` segments SHALL be dropped. A `..` segment SHALL be accepted only while the joined path stays at or below the favorite's folder. A trailing separator SHALL be kept as explicit directory intent. Alias paths SHALL NOT depend on the captured invoking folder. Text whose first character is not `@` SHALL be classified and resolved exactly as it was before this change.

#### Scenario: Alias with a sub-path resolves below the favorite
- **WHEN** a favorite with alias `logs` targets the local folder `/var/log/app` and `@Logs/2026/` is entered
- **THEN** the classification is an alias path for that favorite ID, with stored alias `logs`, destination `/var/log/app/2026` and explicit directory intent

#### Scenario: Parent traversal cannot leave the favorite
- **WHEN** `@logs/../../etc` is entered
- **THEN** resolution returns a typed invalid-alias-path error whose reason says the path escapes the target, and no destination is produced

#### Scenario: Ordinary text is never reinterpreted
- **WHEN** the recorded corpus of ordinary search text and explicit paths is classified, including `logs`, `work @logs`, `./@eaDir`, `/data/@eaDir`, `~/x` and a Windows drive path
- **THEN** every classification and resolution is identical to the golden results recorded before this change

#### Scenario: Alias path needs no filesystem base
- **WHEN** the picker was opened on a route without a filesystem base and `@logs/x` is entered
- **THEN** the alias path resolves, while `./x` is still rejected with 8b's missing-folder-context error

### Requirement: Alias resolution is pick-only and never connects or executes
Resolving an alias path SHALL use pick-only resolution. It SHALL return the same typed destination that activation would use, together with its display form, favorite ID, stored alias spelling, directory intent and the store revision it was resolved at. It SHALL NOT change any pane, tab, cursor, selection, history, recent-folder record or connection. It SHALL NOT list directories, probe metadata, read the store file or start network requests. A remote favorite SHALL resolve to its saved-connection reference with the rest appended to its provider-relative path, and SHALL NOT start a connection attempt or a sign-in prompt. A favorite whose target needs repair SHALL produce a typed needs-repair error naming its ID and cause. A favorite that does not denote exactly one folder SHALL produce a typed not-a-folder-destination error. A favorite whose target is resolved at open by another change SHALL be resolved by that target kind's own pick-only rules before the rest is appended. Navigating to an alias path SHALL be explicit-path navigation, not an activation of the favorite. An alias path SHALL never run a command, a shell or a program.

#### Scenario: Remote alias does not connect
- **WHEN** `@server/logs` is resolved while the favorite's saved connection is disconnected
- **THEN** the result is the durable saved-connection reference with `logs` appended, and no connection attempt, listing or sign-in prompt starts

#### Scenario: Resolution and completion do no I/O
- **WHEN** 1,000 aliased favorites are cached and alias paths are repeatedly resolved and completed
- **THEN** the counters record zero provider calls, zero store-file reads and zero network requests, and no pane state changes

#### Scenario: Repair-needed favorite is not guessed
- **WHEN** the alias belongs to a favorite whose saved connection was forgotten
- **THEN** resolution returns a typed needs-repair error with that favorite's ID, and no substitute connection or path is chosen

### Requirement: Unknown and unavailable aliases fail with typed errors
An alias that matches no favorite SHALL produce a typed unknown-alias error. The error SHALL carry the entered name, at most 5 suggestions and a hint to enter `./@<name>` for a literal relative name. Suggestions SHALL list aliases that share the normalized prefix, in saved order, then favorites whose label equals the name, each with its ID. Resolution SHALL NOT fall back to a relative path, a label match, a unique prefix or a folder search. When favorites are unavailable (no store attached, a store load failure, or no valid revision yet), resolution SHALL return a typed alias-unavailable error that carries the cause and is distinct from unknown-alias. An empty alias, an alias longer than 64 UTF-8 bytes, a character the alias token rule forbids, or a `\` on a platform where it is not a separator SHALL produce a typed invalid-alias-path error that names the reason. Every failure SHALL leave the entered text unchanged and SHALL NOT navigate.

#### Scenario: Prefix is not a match
- **WHEN** aliases `logs` and `local` exist and `@lo` is submitted
- **THEN** a typed unknown-alias error lists `logs` and `local` as suggestions, and no navigation occurs

#### Scenario: Labels are not aliases
- **WHEN** two favorites are labelled `src`, neither has alias `src`, and `@src` is submitted
- **THEN** a typed unknown-alias error lists both favorites with their IDs as suggestions, and neither is chosen

#### Scenario: Store failure is not an unknown alias
- **WHEN** the favorites store failed to load and `@logs` is submitted
- **THEN** a typed alias-unavailable error carries the load diagnostic instead of reporting that `logs` does not exist

#### Scenario: Literal folder name hint
- **WHEN** `@eaDir` is submitted and no alias `eaDir` exists
- **THEN** the unknown-alias error includes the `./@eaDir` hint, and no directory is listed to check whether that folder exists

### Requirement: Alias completion is bounded and cache-only
While the entry text is `@` followed by a partial alias with no separator, core SHALL offer alias completions from the in-memory favorites cache. The exact normalized match SHALL come first, followed by prefix matches in saved favorite order. Each completion SHALL carry the stored alias spelling, the favorite label and ID, and the display destination. Windows SHALL default to 20 completions and hold at most 50, and SHALL report whether more exist. A request for more than 50 SHALL return a typed invalid-limit error. Completion SHALL NOT read the store file, list directories, probe metadata or use the network. After a separator, a surface that offers 8b's local folder completion SHALL complete the resolved local parent through that bounded asynchronous completion, and the offered text SHALL keep the `@alias/` prefix. A remote alias target SHALL receive no live child completion. Superseded completion replies SHALL be ignored through 8b's query generations.

#### Scenario: Completion window is bounded and deterministic
- **WHEN** 300 aliases share the prefix `p` and `@p` is completed with the default window
- **THEN** 20 suggestions arrive in exact-then-saved order, more is reported, and zero I/O occurs

#### Scenario: Child completion keeps the alias form
- **WHEN** `@proj/sr` is typed in the picker for a local favorite whose folder contains `src`
- **THEN** the offered completion text is `@proj/src/`, and its resolved destination is that child folder

### Requirement: The resolved destination is shown before commit and rechecked at commit
Every surface that accepts alias paths SHALL display the resolved destination before the user commits. The display SHALL include the display path, the favorite label and, for a remote target, the saved connection's name. A commit SHALL use the displayed resolution. If the store revision changed and the alias now resolves to a different destination, or no longer resolves, the commit SHALL be refused with a typed stale-resolution result. The new resolution or error SHALL then be displayed, and nothing SHALL be navigated, submitted or started until the user commits again. A revision change that leaves the resolution identical SHALL NOT block the commit.

#### Scenario: Alias re-pointed before Enter
- **WHEN** `@logs` is displayed as `/var/log/app`, another process changes that favorite's target to `/srv/log`, and the user presses Enter
- **THEN** no navigation occurs, and the picker shows `/srv/log` as the new resolution, which needs a second deliberate Enter

#### Scenario: Unrelated store edit does not block
- **WHEN** another favorite is renamed between display and commit of `@logs/2026`
- **THEN** the commit proceeds to the displayed destination

#### Scenario: Native child and stale alias observations match their exact current tabs
- **WHEN** a native child completion is published and its alias parent is later repointed before commit, with display-identical native and text tabs open
- **THEN** the child's observation identifies only its exact typed child tab; the stale current outcome identifies only the repointed exact typed child tab with its live route generation, and a second deliberate SwitchTab activates that tab without touching the source listing

### Requirement: Only folder-entry surfaces treat `@` specially
Alias paths SHALL be accepted by: the Favorites & folders picker's path entry, whether opened from Ctrl+D, the toolbar, a pane's path-bar star or Go to folder; the transfer destination field; the `find.start` root text; the terminal picker; `quickthorn-cli` file and folder path arguments; and the text-path arguments of shared workspace commands. `@` SHALL NOT be special in listing names or row activation; rename, new-folder, new-file and multi-rename names; quick filter, find name and content patterns, viewer search, or palette, help and settings search; the favorite editor's label, alias and target fields; connection, config, store and fixture path fields; environment variables; typed wire paths, routes, stored targets, session or queue data; or dropped and pasted file lists. A resolved alias path SHALL be passed on as a typed destination, and the `@alias` text SHALL NOT be persisted as a destination anywhere.

#### Scenario: A folder named @types opens from the listing
- **WHEN** a listing row named `@types` is activated
- **THEN** the pane enters that folder, and no alias resolution occurs

#### Scenario: Names keep a leading @
- **WHEN** a file is renamed to `@draft.txt`, or a folder is created as `@eaDir`
- **THEN** the name is exactly the typed text, with no alias lookup

#### Scenario: Favorite targets do not chain aliases
- **WHEN** a favorite's target field is set to `@logs/x` in the manager or through the edit command
- **THEN** the edit is refused with a typed error explaining that aliases are not stored as targets, and the favorite is unchanged

### Requirement: Suggested is a bounded folder-query source
When folder suggestions are effectively enabled and active, the combined folder query SHALL include a Suggested source drawn from the in-memory suggestion records. Its display label SHALL be the folder's last path segment, and its searchable text SHALL be the folder's displayable path segments.

With empty text, the All view SHALL show, in this order:

1. favorites in saved order;
2. up to 5 Suggested destinations in suggestion rank order, excluding the targets of favorites and the captured invoking folder;
3. up to 5 session recents not already shown.

A Suggested filter SHALL page through every suggestion with the same default and maximum windows as other filters. Deduplication SHALL use typed target identity, and SHALL add a Suggested badge to a merged result instead of creating a second row. When suggestions are disabled, inactive or empty, no Suggested section, filter results or badges SHALL appear, and the query SHALL behave exactly as without this capability. Callers such as a quick menu SHALL be able to request a smaller Suggested window from the same query. Suggested results SHALL never reorder, hide, duplicate or relabel favorites. Queries SHALL NOT list directories, probe metadata or existence, or start network requests for suggestions.

#### Scenario: Empty All view shows the Suggested section between favorites and recents
- **WHEN** three favorites, eight suggestion records and four session recents exist, and All is queried with empty text
- **THEN** the result lists the favorites in saved order, then the five highest-ranked non-favorite suggestions other than the invoking folder, then the session recents not already shown, with no provider calls

#### Scenario: Favorite target is not suggested twice
- **WHEN** the top-ranked suggestion's folder is also a saved favorite
- **THEN** it appears only as the favorite, at its saved position, and the Suggested section is filled from the next-ranked folders

#### Scenario: Disabled suggestions leave 8b behavior unchanged
- **WHEN** suggestions are effectively disabled and the same queries run
- **THEN** results, ordering and paging equal those produced without any suggestion records

#### Scenario: Small window for a quick menu
- **WHEN** a caller requests the Suggested filter with a window of 3
- **THEN** it receives the three highest-ranked eligible suggestions, the total count and a more flag

### Requirement: Non-favorite search ties use suggestion rank
For nonempty search text, match class SHALL remain the first ranking key and favorite status the second. Favorites SHALL keep saved order among themselves. Among non-favorite results in the same match class, results with a suggestion record SHALL rank by suggestion rank before results without one. Remaining ties SHALL use recent visit sequence, then stable result ID. When suggestions are effectively disabled or inactive, ranking SHALL be exactly the recency-based ranking without suggestions.

#### Scenario: Frequently used folder wins a name tie
- **WHEN** the query is `src`, two non-favorite folders named `src` match equally, and the one visited more over recent weeks was not the most recently visited
- **THEN** the more frequently used `src` ranks first, while any favorite named `src` still ranks above both

#### Scenario: Match quality still dominates
- **WHEN** a weakly matching folder has a high suggestion score and a strongly matching folder has none
- **THEN** the strongly matching folder ranks first

### Requirement: Suggested results behave like other folder results
Activating a Suggested result SHALL use the shared activation modes and captured targets, and SHALL record a visit only through the ordinary successful-visit accounting. Pick-only resolution of a Suggested result SHALL return its typed local destination without recording a visit. Forgetting a folder SHALL also remove it from the current workspace's session recents, so it disappears from every learned source at once. Saved favorites and open tabs SHALL be unchanged. When activating a Suggested-only result fails because the folder no longer exists, the failure SHALL offer Forget and SHALL NOT forget automatically.

#### Scenario: Forget removes the folder from all learned sources
- **WHEN** a folder that is both suggested and a session recent is forgotten
- **THEN** it is absent from Suggested, from Recent and from the suggestions file, while favorites and open tabs are unchanged

#### Scenario: Picking a suggestion does not teach
- **WHEN** a Suggested result is resolved in pick-only mode
- **THEN** its typed destination is returned, and its visit value, last visit and session recents are unchanged

#### Scenario: Missing folder offers Forget
- **WHEN** a Suggested-only folder was deleted outside Quickthorn and the user activates it
- **THEN** the pane stays where it was, the cause is shown with a Forget action, and the record remains until the user chooses Forget or it decays

### Requirement: Folder search includes the invoking folder's project places
The core folder query SHALL include, as source Project, the places of the active project discovered for the captured invoking folder, read only from the discovery cache. Each project result SHALL carry a stable result identity derived from its project root and target, its label, optional group, project-relative target, absolute logical destination, and the project root's folder name. Search SHALL match label, group, target segments and the project root's folder name under the same word rules as favorites. With empty text, All SHALL list favorites in saved order, then project places in file order, then up to five recents not already represented. A Project filter SHALL return only project results. The query SHALL report the invoking pane's project status alongside results. Completion of discovery after a query SHALL be an invalidation that frontends apply without moving an established selection. Each pane SHALL use its own invoking folder's project.

#### Scenario: Project entry found by search
- **WHEN** the invoking folder is under `/work/quickthorn` whose project file has a place labeled `Release build` targeting `target/release`, and the query is `release`
- **THEN** a Project result for `/work/quickthorn/target/release` is returned with the project name `quickthorn` and no provider call occurs

#### Scenario: Empty All view keeps favorites first
- **WHEN** the picker opens with empty text inside a project that has three places
- **THEN** saved favorites appear first in saved order, followed by the three project places in file order, followed by at most five unrepresented recents

#### Scenario: Picker opened before discovery finishes
- **WHEN** the query runs while the invoking pane's project status is pending and discovery then completes
- **THEN** the first response reports pending with no project results, a later response adds them, and the user's selected result identity is unchanged

#### Scenario: Two panes, two projects
- **WHEN** the left pane is inside project `alpha` and the right pane inside project `beta`
- **THEN** a query captured for the right pane returns only `beta` places

### Requirement: Project results rank and deduplicate predictably
Ranking SHALL order by match class first, then by source in the order Favorite, Project, Recent, Open tab, then by saved order, file order or recent visit sequence, then by stable identity. A project result whose typed logical target equals a favorite's target SHALL merge into one result with the favorite's identity, label, quick key and activation, plus a Project source badge. A project result whose target equals a recent SHALL merge into the project result with a Recent badge. Open tabs records SHALL remain distinct. Deduplication SHALL NOT canonicalize or lowercase targets.

#### Scenario: Favorite and project place share a target
- **WHEN** `/work/quickthorn/docs` is a saved favorite labeled `Quickthorn docs` and also a project place labeled `Docs`
- **THEN** one result appears, identified and activated as the favorite, badged as Favorite and Project

#### Scenario: Exact project label outranks a weak favorite match
- **WHEN** the query `logs` exactly matches a project label and only fuzzily matches a favorite
- **THEN** the project result ranks above the favorite

#### Scenario: Case-different targets stay distinct
- **WHEN** a project place and a favorite differ only by case on a case-sensitive local file system
- **THEN** both results remain separate

### Requirement: Project places activate through shared navigation after the link check
Activating a project result SHALL use the shared folder activation and every destination mode (current tab, new tab, other pane, new tab in other pane) with captured pane/tab identities. Before any navigation, core SHALL re-resolve the result against the current cached project of the captured folder and run the project link check; a result whose project root or target is no longer offered SHALL return a typed stale error, and a refused or missing target SHALL return its typed error, each without changing panes, tabs, selections, history or recents. Pick-only resolution of a project result SHALL return its logical destination with project provenance (project root and relative target) and SHALL make no provider calls; core SHALL expose the project link check as a separate verification that destination consumers can run before acting on a picked project destination.

#### Scenario: Open in other pane preserves the source
- **WHEN** a project place is opened into the other pane while the source pane has a selection
- **THEN** the other pane lists the target and the source folder, selection and focus are unchanged

#### Scenario: Entry removed after the query
- **WHEN** the project file is edited to remove a place and reloaded before that place's result is activated
- **THEN** activation returns the typed stale error and no pane changes

#### Scenario: Pick-only does not probe
- **WHEN** a caller resolves a project result in pick-only mode
- **THEN** it receives the logical destination with project provenance, no provider call occurs and no pane state changes

### Requirement: Favorite activations record their outcome
Shared activation SHALL record an outcome only when the activation's source is a saved favorite. Such sources are activation by favorite ID, an unambiguous legacy name, a favorite search result, or an assigned favorite quick key. A success SHALL be recorded when the activated navigation generation is successfully listed, which is the same point at which a recent visit is recorded. A failure SHALL be recorded, with its typed cause, when activation or listing fails because the target or its connection is actually inaccessible. This includes a missing path that leads to a relocation offer. Cancelled sign-ins or prompts, superseded, stale-target and same-folder no-op activations, pick-only resolution and Open once navigations SHALL record nothing. A repeated success SHALL write at most once per favorite per local day, unless a failure was recorded in between. While `favorites.record_health` is false, no health SHALL be recorded. Recording SHALL NOT delay navigation or hold the workspace critical lock, and a recording failure SHALL NOT change the activation result.

#### Scenario: Successful open is recorded once per day
- **WHEN** a local favorite is opened successfully five times on the same day
- **THEN** its state shows that day as the last success and the sidecar was written at most once for those opens

#### Scenario: Cancelled connection records nothing
- **WHEN** a remote favorite's sign-in prompt is cancelled
- **THEN** its recorded health is unchanged

#### Scenario: Failure records its cause
- **WHEN** a local favorite fails to open because access is denied
- **THEN** its state records today as the last failure with the access-denied cause, and the prior last-success day is preserved

#### Scenario: Pick-only resolution is not an open
- **WHEN** a favorite is resolved in pick-only mode for a destination field
- **THEN** no outcome and no identity are recorded

### Requirement: Local favorites capture identity on save and successful open
After a local folder favorite is durably saved, including an edit that changes its target, and after each successful open of one, core SHALL capture its folder identity off the workspace critical lock, with at most one capture per save or activation. The sidecar SHALL be written only when the captured identity or unsupported reason differs from what is recorded for the current target. A capture failure SHALL leave the favorite, the navigation result and any existing identity unchanged. Identity capture SHALL continue while health recording is disabled.

#### Scenario: Upgrade backfills identity on first successful open
- **WHEN** a favorite saved before this change is opened successfully for the first time
- **THEN** its identity, or its unsupported reason, is recorded for the current target

#### Scenario: Unchanged identity causes no write
- **WHEN** a favorite with an up-to-date recorded identity is opened successfully on a day it was already recorded as successful
- **THEN** no sidecar write occurs

### Requirement: A missing local favorite offers a confirmed relocation
When an explicit activation of a local favorite fails because its path or an ancestor is missing, and a valid identity is recorded for the current target, core SHALL run one bounded identity resolution. It SHALL return one of these typed outcomes: relocation offered, in trash, not found (optionally with limited coverage), ambiguous, volume unavailable, volume mismatch, or timed out. A relocation offer SHALL carry the favorite ID, the candidate display path, an opaque token bound to the favorite ID, target digest, store revision, candidate identity and the captured destination intent, and a statement that nothing changed. The whole offer SHALL expire when a newer activation starts, when the favorite is removed or its target changes, when candidate verification fails, or after 5 minutes. A metadata-only favorites revision change SHALL block Update through the ordinary revision conflict while leaving verified Open once available until normal expiry. No outcome SHALL navigate, create a tab or change the favorite before confirmation. Without a recorded identity, the existing missing-folder repair SHALL apply unchanged. Local failure SHALL keep the picker and its query available.

#### Scenario: Renamed folder is offered, not applied
- **WHEN** a favorite's folder was renamed on the same volume and the user explicitly opens the favorite
- **THEN** activation returns a relocation offer naming the new path, and the favorite's stored target and every pane are unchanged

#### Scenario: Declining keeps the favorite as it was
- **WHEN** the user cancels a relocation offer
- **THEN** the favorite keeps its original target, no tab changes, and the ordinary missing-folder repair actions remain available

#### Scenario: Favorite without identity uses ordinary repair
- **WHEN** a favorite on an unsupported volume is missing and is opened
- **THEN** no resolution runs and the result is the existing missing-folder repair state

### Requirement: Relocation confirmation re-verifies before changing anything
Confirming an offer SHALL take the token, a choice of Update and open or Open once, and the expected favorites revision. Core SHALL re-verify the candidate's identity by path before acting. Update and open SHALL change the target through the revision-checked favorite edit, which provides the usual Undo. It SHALL then open the new path in the destination mode captured by the original activation. Open once SHALL open the verified candidate in that mode and leave the favorite unchanged. An expired token, a changed candidate or a failed verification SHALL return a typed stale-offer result with no write and no navigation. An edit revision conflict SHALL return the conflict, perform no navigation, and keep Open once available until the offer expires.

#### Scenario: Candidate moves again before confirmation
- **WHEN** the offered folder is renamed again before the user confirms Update and open
- **THEN** confirmation returns a stale offer, the favorite is unchanged and no pane navigates

#### Scenario: Update is undoable
- **WHEN** the user confirms Update and open and then invokes Undo against the resulting revision
- **THEN** the favorite's original target is restored and the folder on disk is untouched

#### Scenario: Open once leaves the store unchanged
- **WHEN** the user confirms Open once
- **THEN** the captured target tab shows the candidate folder and the favorites store revision is unchanged

#### Scenario: Metadata conflict retains only Open once
- **WHEN** an offer's favorite target is unchanged but another metadata edit changes the favorites revision before Update and open
- **THEN** confirmation returns the revision conflict without updating or navigating, and the same verified candidate remains available for Open once until normal expiry
- **AND** changing or removing that favorite's target invalidates both choices

### Requirement: Browsing favorites performs no identity or health I/O
Opening the picker, searching, filtering, paging, quick menus and pick-only resolution SHALL present recorded health and identity status from already-loaded state. They SHALL perform no file-system, identity, platform or network calls to obtain it. Resolution SHALL start only from an explicit activation of a missing local favorite.

#### Scenario: Search shows health without probing
- **WHEN** 1,000 favorites with recorded health are searched and paged
- **THEN** results include their recorded health and counting doubles observe zero provider, identity and sidecar reads during the queries

### Requirement: Inactive pane can match the active pane's current route
Quickthorn SHALL expose `nav.match_other_pane` to open the active pane's current typed route in the inactive pane's active tab without switching pane focus. When the active pane is showing a non-directory overlay (such as find results), the inactive pane SHALL navigate to the active tab's underlying folder route.

#### Scenario: Inactive pane navigates to active pane directory
- **WHEN** the active left pane is at `/work/src` and the inactive right pane is at `/tmp`, and `nav.match_other_pane` is dispatched
- **THEN** the inactive right pane opens `/work/src` and focus stays on the left pane

### Requirement: The entry under the cursor opens in the other pane or a new tab
`nav.open_in_other_pane` SHALL open the folder or archive under the source pane's cursor in the named pane. On an ordinary file it SHALL open the source pane's own folder there. `nav.open_in_new_tab` SHALL open the folder or archive under the active pane's cursor in a new active tab of that pane, and SHALL do nothing on an ordinary file. Both SHALL do nothing on the parent entry. A refused open SHALL leave no new tab. Within one second of filename-search input, `nav.open_in_new_tab` SHALL move to the previous match instead.

#### Scenario: A file shows the current folder
- **WHEN** the left cursor is on a file in `/work` and `nav.open_in_other_pane` runs for the right pane
- **THEN** the right pane shows `/work` and focus stays on the left pane

#### Scenario: A folder opens in a new tab
- **WHEN** the cursor is on folder `/work/src` and `nav.open_in_new_tab` runs
- **THEN** a new active tab shows `/work/src` and the first tab still shows `/work`

#### Scenario: A broken archive
- **WHEN** the cursor is on an unreadable archive and `nav.open_in_new_tab` runs
- **THEN** the command refuses and the pane keeps its tabs

### Requirement: Refresh keeps the place in the list
`nav.refresh` SHALL return the cursor and the marks to the same names once the new listing has settled, without a limit on the number of marks. Names that are gone SHALL lose their mark.

#### Scenario: A marked file was deleted elsewhere
- **WHEN** three files are marked, one is deleted by another program and the pane is refreshed
- **THEN** the other two are still marked and the cursor is on the row it was on

### Requirement: Saved connections are a folder-query source
Folder search with non-empty text in the All source SHALL also match saved SFTP and SMB connections by nickname, host and share, using the cached saved-connection list only. Matching SHALL NOT start connection attempts, list directories or probe metadata. Each matching connection SHALL appear once as a row whose typed target is the connection's saved root, whose name is the connection's nickname, and which carries an additive connection observation with its kind and cached connected state. A connection row SHALL rank by the shared match classes and, within a class, after favorite, project, recent and open-tab rows, and SHALL deduplicate with any favorite or recent row that has the same typed target. Connection rows SHALL NOT appear for empty text, in the Favorites, Recent, Open tabs, Suggested or Project filters, in destination mode, or in the quick menu. Activating a connection row SHALL use the shared folder activation for that target, which may connect. Desktop and TUI pickers SHALL label connection rows as connections; quickthorn-cli SHALL include the observation in its JSON output.

#### Scenario: Find a server by nickname without connecting
- **WHEN** a saved SFTP connection is nicknamed `nas-backup`, it is not connected, and the query is `nas`
- **THEN** the results include one connection row for `nas-backup` with its kind and connected state, and no connection attempt or provider call occurs

#### Scenario: Activation connects only on open
- **WHEN** the user activates the `nas-backup` connection row
- **THEN** the shared folder activation opens the connection's root in the requested pane, connecting at that moment

#### Scenario: Favorite and connection with the same target show once
- **WHEN** a favorite targets the root of saved connection `nas-backup` and the query is `nas`
- **THEN** one row is returned with the favorite's identity and the connection observation

#### Scenario: Empty and filtered queries omit connections
- **WHEN** All is queried with empty text, or the Recent filter is queried with `nas`
- **THEN** no connection rows are returned

### Requirement: Folder search can return one grouped outline
When a folder search asks for an outline, core SHALL return one ordered sequence of positions, each a section heading, a folder result or a pair result, together with the complete list of sections. Each section SHALL report its kind, group ID and name where it has one, its position, its entry count, its Open group as tabs eligible count and whether it is folded. The requested offset and length SHALL count outline positions, the length SHALL keep the existing maximum of 200, and the folder and pair results in the reply SHALL be exactly those the returned positions refer to. Sections SHALL number at most 258.

With source Favorites and empty text, the outline SHALL contain ungrouped favorites and pairs first, without a heading, then one section per group in saved group order. Entries SHALL keep saved order, with pairs in their saved place among folders. A folded group SHALL contribute its heading only. A group with no entries SHALL be omitted. Recent, suggested, project and open-tab folders that are not favorites SHALL NOT appear.

With any other source, the outline SHALL be that source's existing results in their existing order as one section without a heading.

A search that does not ask for an outline SHALL return exactly what it returned before. Outline queries SHALL NOT list directories, probe metadata or start network requests.

#### Scenario: Favorites only, grouped, in saved order
- **WHEN** two ungrouped favorites, a group `Work` holding a folder, a pair and a folder in that order, and five recent folders exist, and the Favorites outline is requested with empty text
- **THEN** the positions are the two ungrouped favorites, the `Work` heading, then its folder, pair and folder, and no recent folder is returned

#### Scenario: Folded group shows its heading only
- **WHEN** group `Work` with nine entries is folded and the Favorites outline is requested with empty text
- **THEN** its heading is returned as folded with a count of nine, and none of its entries take a position

#### Scenario: A page inside a large collection knows where every group is
- **WHEN** 1,000 favorites in 40 groups exist and a caller requests 100 positions from offset 600
- **THEN** the reply holds those 100 positions and only their results, all section offsets and the outline total, and no provider call occurs

#### Scenario: Existing callers are unaffected
- **WHEN** a folder search is made without asking for an outline
- **THEN** its reply is byte-for-byte what the same search returned before outlines existed

### Requirement: Outline search lists favorites first and other folders separately
With source Favorites and nonempty text, the outline SHALL contain a section of every matching favorite folder and pair, ranked together by match class and then saved order. Folded groups SHALL NOT hide matches. When folders that are not favorites also match, a second section SHALL follow holding all of them in the order the All source gives them, including project places, suggested and recent folders, open tabs and saved connections. A folder that is a favorite SHALL appear only in the first section. A section without matches SHALL be omitted. Resolving a result from either section with the query and revision that produced it SHALL succeed.

The outline SHALL name the position to highlight first. It SHALL be the first selectable position, except when no favorite matches directly and a result in the second section does; then it SHALL be the first such direct match.

#### Scenario: Unsaved folder is found below the favorites
- **WHEN** favorite `test-data` and recent folder `test` exist and the text is `test`
- **THEN** `test-data` is in the first section, `test` is in the second, and the first highlight is `test-data`

#### Scenario: Loose favorite does not take Enter from an exact match
- **WHEN** the only matching favorite matches `docs` as scattered letters and a recent folder is named `docs`
- **THEN** the favorite is still listed first, and the first highlight is the recent folder `docs`

#### Scenario: Match inside a folded group
- **WHEN** group `Servers` is folded and the text matches one of its favorites
- **THEN** that favorite is returned in the first section with its group name

#### Scenario: Unsaved result can be opened
- **WHEN** a recent folder from the second section is resolved with the query and revision that returned it
- **THEN** it resolves to that folder although the query's source is Favorites

### Requirement: The quick-menu view lists favorites and project places only
Core SHALL answer a quick-menu view of the shared folder query for a captured pane/tab without directory listing, metadata probing, network requests or store rereads. The view SHALL contain, in this order: favorites in saved order presented as one Ungrouped section followed by one section per group in saved group order, limited to the first 12 favorite rows of that flattened order; the separately labeled Project section when the captured pane has one; and a final More entry. The view SHALL NOT contain recent or suggested folders. A destination SHALL appear at most once, in the first section that lists it, using the same typed-target identity rules as the picker. Grouping SHALL precede dedupe and the cap; the first record encountered in that grouped sequence supplies its ID and metadata. Existing Browse global-first duplicate winners and F1 raw saved-record pages SHALL remain unchanged. Group sections SHALL carry the group name and SHALL be omitted when none of their favorites fall inside the cap. The view SHALL report the store revision and unique-destination favorite total/shown/omitted counts for its actual deduped projection, and SHALL carry stable favorite IDs or typed targets usable by activation and pick-only resolution with the original captured context. Store revision SHALL be observational, not an activation precondition; favorite activation SHALL resolve the current cached ID rather than impersonate a Browse search result. Usage SHALL NOT reorder favorites in this view.

#### Scenario: Cap keeps saved order and reports the rest
- **WHEN** 40 favorites exist in three groups and the quick-menu view is requested
- **THEN** exactly the first 12 favorites of the Ungrouped-then-groups saved order are returned under their section names, and the view reports 28 omitted favorites

#### Scenario: Recent and suggested folders stay out of the menu
- **WHEN** three favorites, six recent folders and four learned suggestions exist and the quick-menu view is requested
- **THEN** the view contains the three favorites and no recent or suggested folder

#### Scenario: Warm view does no I/O
- **WHEN** the quick-menu view is requested for 1,000 favorites, including disconnected remote favorites
- **THEN** no provider listing, metadata or connection call occurs and the reply contains no more than 12 favorite rows and 12 project rows
