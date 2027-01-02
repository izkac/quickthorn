# frontend-api Specification

## Purpose
Define the typed command, query, event and error contracts between Quickthorn core
and its frontends, including bounded data windows, serialization and deliberate
compatibility updates.

## Requirements

### Requirement: Bounded list window query
The frontend API SHALL expose `Query::ListWindow { tab, offset, len }` — addressed by opaque `TabId`, not by path — returning `WindowResult { rows, total, generation, cursor_index, complete }` where `rows.len()` MUST NOT exceed the requested `len`. `Row` SHALL carry `name`, `size`, `is_dir`, `mtime`, `is_symlink`, `is_hidden`, `selected`, `dir_size_computed`, and `dir_size_pending`. `dir_size_computed` SHALL be `true` only for a directory row whose `size` is a recursive total computed by `select.toggle_size` or a `done` total of a retained space-usage scan, and `false` for files, the parent entry, and directories whose `size` is the provider's raw metadata (ADR-0149); it defaults to `false` when absent. `dir_size_pending` SHALL be `true` only for a directory row that `select.toggle_size` is computing and that has no computed total yet; it defaults to `false` when absent. `cursor_index` SHALL be the cursor's position in the current view after sort and filter, and MUST be absent when the cursor's entry is not in the active view. `complete` SHALL report whether the owning tab's enumeration has finished landing every entry, so a consumer with no in-process handle to poll (a remote frontend has no local `ListingSession`) can still tell whether the window may still grow or reorder. When a retained space-usage scan covers the tab's folder, `WindowResult` SHALL also carry an optional `usage` decoration. It holds the scan's run state, its finish time, whether the folder's detail was retained, the folder total and its state, and the finished/total count of direct subfolders. It also holds one entry per returned row, in the same order as `rows`, with that row's usage state, bytes and optional share in basis points. The decoration SHALL be absent when no scan covers the folder, and when the window shows find results. An older consumer that ignores the field keeps its current behaviour. Carrying selection, cursor, and completion in the window result is required so a frontend can repaint (and know whether to expect more) from a single round trip.

#### Scenario: Window respects len
- **WHEN** a consumer requests `ListWindow` with `len = N`
- **THEN** the returned `WindowResult.rows` contains at most `N` entries

#### Scenario: Generation returned
- **WHEN** a consumer requests `ListWindow`
- **THEN** the result carries the listing's current generation counter

#### Scenario: Window addressed by tab
- **WHEN** two tabs are open on different directories and each is queried by its `TabId`
- **THEN** each result reflects its own tab's directory, with no path disambiguation required

#### Scenario: Selection and cursor ride along
- **WHEN** entries are selected and the cursor is set, then a window covering them is requested
- **THEN** those rows report `selected = true` and `cursor_index` gives the cursor's view position

#### Scenario: Cursor absent when filtered out
- **WHEN** the cursor's entry is excluded by the active filter and a window is requested
- **THEN** `cursor_index` is absent

#### Scenario: Computed directory size is distinguishable from raw metadata
- **WHEN** a window covers a directory before and after `select.toggle_size` computed its recursive size
- **THEN** the row reports `dir_size_computed = false` before, and `dir_size_computed = true` with the computed total in `size` after

#### Scenario: Completion flag reflects streaming state
- **WHEN** a tab's enumeration is still landing batches and `ListWindow` is requested
- **THEN** `complete` is `false`; once the stream ends, a later `ListWindow` for the same tab reports `complete = true`

#### Scenario: Usage decoration rides along with covered windows
- **WHEN** a retained space-usage scan covers a tab's folder and a window is requested
- **THEN** the result carries `usage` with exactly one entry per returned row, in row order

#### Scenario: No decoration without a scan
- **WHEN** no space-usage scan covers a tab's folder and a window is requested
- **THEN** the result carries no `usage` field

### Requirement: Command Query Event contract seeded
The API SHALL define serde-serializable `Command`, `Query`, and `Event` types. `Command` SHALL include `Execute { id, args }` for registry-dispatched commands alongside the typed `SetSort { key, direction }` and `SetFilter { pattern }`. `Query` SHALL include `ListWindow`, `Workspace` (pane and tab structure with each tab's path, sort, filter, and counts), `Commands { query }` (registry enumeration, optionally narrowed by a fuzzy subsequence query over ids/titles, where each entry's `bindings` is EVERY chord that command is currently bound at in the active keymap — not a single representative chord — so a consumer never has to hold its own keymap to render bindings correctly), and `ResolveChord { sequence }` (resolves a chord sequence against the active keymap). `Event` SHALL include `ListingUpdated { generation, total }`, and every event SHALL carry the pane and tab it originated from. `Command::Navigate` SHALL be implemented rather than returning an unsupported error.

`ListWindow`, `Workspace`, and `Hotlist` are workspace-scoped and MUST be rejected with a typed `NoWorkspace` error when dispatched without a live workspace. `Commands` and `ResolveChord` are workspace-independent (registry metadata and keymap resolution depend on neither a workspace nor any open directory) and MUST be answerable with no workspace at all — a consumer that only needs the command catalog or chord resolution (e.g. a command palette warming up before any workspace exists) MUST NOT be forced to open one first.

#### Scenario: Types serialize
- **WHEN** seeded Command, Query, and Event values are serialized
- **THEN** serialization succeeds without error

#### Scenario: Sort and filter reachable through API
- **WHEN** a consumer dispatches `SetSort` or `SetFilter` followed by `ListWindow`
- **THEN** the returned window reflects the requested ordering or filtering

#### Scenario: Navigate is implemented
- **WHEN** a consumer dispatches `Command::Navigate` for a valid directory
- **THEN** the addressed tab changes directory instead of returning an unsupported error

#### Scenario: Registry commands dispatch through Execute
- **WHEN** a consumer dispatches `Execute` with a registered command id
- **THEN** the command runs and the effect is visible through a subsequent query

#### Scenario: Commands query narrows by fuzzy subsequence
- **WHEN** a consumer dispatches `Commands` with a fuzzy `query` matching a subset of registered commands
- **THEN** the result contains strictly fewer entries than an unqueried `Commands` request, and includes every command the query matches

#### Scenario: Commands reports every bound chord, not one
- **WHEN** a consumer dispatches `Commands` and a returned command is bound at more than one chord in the active keymap
- **THEN** `bindings` lists every one of those chords, sorted deterministically; a command bound at no chord reports an empty list, never a list containing an empty string

#### Scenario: Commands and ResolveChord need no workspace
- **WHEN** a consumer dispatches `Commands` or `ResolveChord` with no live workspace
- **THEN** the query succeeds and answers normally, never requiring a workspace to have been opened first

#### Scenario: Workspace-scoped queries require a workspace
- **WHEN** a consumer dispatches `ListWindow`, `Workspace`, or `Hotlist` with no live workspace
- **THEN** the query fails with a `NoWorkspace` error rather than answering with default or empty data

#### Scenario: Events identify their origin
- **WHEN** a listing update occurs in a known tab
- **THEN** the emitted event identifies that pane and tab

### Requirement: Schema snapshot guard
The public API surface MUST be guarded by a committed JSON Schema snapshot test. Any shape change SHALL fail CI until the snapshot is explicitly updated in the same change.

#### Scenario: Schema drift fails tests
- **WHEN** a public API field is renamed without updating the snapshot
- **THEN** the schema snapshot test fails

### Requirement: v1 snapshot bump is explicit
The `quickthorn-api` schema snapshot SHALL be updated in this same change to the v1 shapes (per the regression contract); the snapshot test MUST pass against the committed snapshot.

#### Scenario: Snapshot matches v1
- **WHEN** the schema snapshot test runs after this change
- **THEN** it passes, and any later unreviewed shape change fails it

### Requirement: Errors are representable on the wire
`quickthorn-api` SHALL define a serde- and schema-derived `ApiError` conveying what failed, which path or target it concerned, why it failed, and what the user can do next. Core error types MUST be convertible into it, so no failure reaches a frontend as an opaque string. Hotlist store syntax, unsupported-version, and I/O/no-store failures SHALL have distinct error kinds so a shell can explain whether the file must be fixed, upgraded, or made writable.

#### Scenario: Core error converts to a wire error
- **WHEN** a command fails with a typed core error
- **THEN** the consumer receives an `ApiError` carrying the failing target and an actionable reason

#### Scenario: Error survives serialization
- **WHEN** an `ApiError` is serialized and deserialized
- **THEN** the round-tripped value is equal to the original

#### Scenario: Hotlist store failures stay distinct
- **WHEN** hotlist loading or saving fails because of syntax, unsupported version, or I/O/no attached store
- **THEN** the consumer receives the matching dedicated error kind with an actionable recovery hint

### Requirement: Chord resolution reachable over the wire
The API SHALL expose `Query::ResolveChord { sequence }`, resolving a chord sequence (one or more chord strings, fed in order) against the active keymap and answering with a `ChordResolution` modeling the same three outcomes the core resolver distinguishes: `Command { id, args }`, `Pending` (a proper prefix of a longer binding — more input could still complete it), and `Unbound` (no binding, complete or pending, matches). `Pending` MUST NOT be collapsed into `Unbound`: a frontend driving multi-key prefix chords needs to tell "no such binding" apart from "a real binding could still complete with one more key," and collapsing the two would make multi-key chords unusable over the wire even though the keymap layer itself supports them. Before this requirement, the keymap capability's "a frontend forwards keys; it MUST NOT map them to behavior itself" rule had no query to satisfy it with over a real transport.

#### Scenario: A chord resolves to its command
- **WHEN** a consumer dispatches `ResolveChord` with a sequence that completes a binding
- **THEN** the result is `ChordResolution::Command` naming that binding's command id

#### Scenario: A prefix chord reports pending, not unbound
- **WHEN** a consumer dispatches `ResolveChord` with a sequence that is a proper prefix of a longer binding
- **THEN** the result is `ChordResolution::Pending`, distinctly from `ChordResolution::Unbound`

#### Scenario: An unbound chord reports unbound without failing
- **WHEN** a consumer dispatches `ResolveChord` with a sequence matching no binding, complete or pending
- **THEN** the result is `ChordResolution::Unbound` and the dispatch itself succeeds

### Requirement: v2 snapshot bump is explicit
The `quickthorn-api` schema snapshot SHALL be updated in this same change to the v2 shapes (tab addressing, `Execute`, `ApiError`, new queries, tagged events, `Row.selected`, `WindowResult.cursor_index`, `WindowResult.complete`, `Commands.query`, `CommandInfo.bindings`, `ResolveChord`/`ChordResolution`, `ApiErrorKind::NoWorkspace`) per the regression contract; the snapshot test MUST pass against the committed snapshot.

#### Scenario: Snapshot matches v2
- **WHEN** the schema snapshot test runs after this change
- **THEN** it passes, and any later unreviewed shape change fails it

### Requirement: API additions stay transport-neutral
Every API addition MUST be expressible over a socket: no handles, raw pointers, shared memory, or same-process callbacks may appear in `Command`, `Query`, `Event`, or their payloads, and events MUST remain invalidation-shaped so a consumer can recover by re-querying after a missed event. This keeps the post-MVP remote-core topology open.

This now has a second, in-process consumer that could tempt a shortcut. A desktop shell shares an address space with core, so passing a handle or a callback across the boundary would work — and would silently foreclose the remote-core topology while every test still passed. **An addition made for the desktop shell is held to exactly the same rule as one made for a socket**, and the shell's proximity to core is never a reason to relax it.

#### Scenario: Payloads are plain data
- **WHEN** the public API surface is inspected
- **THEN** every command, query, event, and payload type is plain serializable data with no process-local references

#### Scenario: A dropped event is recoverable
- **WHEN** a consumer misses an event and then re-queries the affected tab
- **THEN** the query returns current state, so no state is reachable only through the event stream

#### Scenario: An in-process frontend gets no shortcut
- **WHEN** an API addition is made to serve the desktop shell
- **THEN** it carries plain data only, with no same-process handle or callback, and the snapshot guard records it like any other addition

### Requirement: The wire carries a job surface
`Command` SHALL carry job submission and control — submit an operation, pause, resume, resume a recovered job, cancel, and resolve a conflict. `Command::ResumeRecovered` SHALL carry an opaque job identifier and MUST be the shared route used by frontends and `quickthorn-cli queue recover --resume`; neither consumer may require a direct engine call. `Query` SHALL carry job inspection — the queue's jobs, one job's state, and a bounded window over one job's recorded failures. `Event` SHALL carry a job variant.

Every addition SHALL be plain serialisable data, and job identifiers SHALL be opaque, exactly as tab identifiers are (ADR-0010): a caller names a job, never holds one.

#### Scenario: A job is drivable entirely over the wire
- **WHEN** a job is submitted, paused, resumed and cancelled using only commands, with its state read only through queries
- **THEN** every step succeeds and no additional interface is required

#### Scenario: A recovered job resumes entirely over the wire
- **WHEN** a reconstructed abandoned job is resumed by a desktop or CLI consumer
- **THEN** the consumer dispatches `Command::ResumeRecovered` and requires no bridge special case or direct engine handle

#### Scenario: Job identity is opaque
- **WHEN** a job identifier is inspected on the wire
- **THEN** it is an opaque value carrying no path, pointer, or process-local meaning

### Requirement: Job events are invalidation-shaped
A job event SHALL carry only the job's identity and enough monotonic state for a consumer to know its own view is stale. It SHALL NOT carry progress detail, item lists, or error text that a consumer could not recover by re-querying.

This is the same rule the listing events already follow, and for the same reason: a consumer that misses events must be able to catch up. A progress event carrying the only copy of a number makes the event stream load-bearing, and ADR-0004 requires that it never is.

#### Scenario: A missed job event is recoverable
- **WHEN** a consumer discards every job event and then queries the job
- **THEN** the query returns the job's current state, including progress and terminal outcome

#### Scenario: The payload carries no item content
- **WHEN** a job event is serialised
- **THEN** it contains no item list, no path list, and no error message

### Requirement: Conflict resolution crosses the boundary as data
A job awaiting a decision SHALL expose that decision's subject through a query, and SHALL be resolved by a command. No part of the conflict protocol SHALL require a callback, a channel, or any process-local reference.

This is the hardest case the transport-neutrality rule has faced: a prompt is naturally a call-and-wait, and the natural implementation is a closure the engine invokes. That design would work perfectly in-process and would foreclose the remote-core topology with every test still green.

#### Scenario: The conflict is readable and resolvable as plain data
- **WHEN** a job parks on a conflict and is then resolved
- **THEN** both the conflict as read and the resolution as sent are plain serialisable values

#### Scenario: No blocking call appears in the surface
- **WHEN** the public API surface is inspected
- **THEN** no command or query returns a value whose meaning depends on the caller being in the same process

### Requirement: v3 snapshot bump is explicit
The `quickthorn-api` schema snapshot SHALL be updated in this same change to the v3 shapes — job identity, job submission and control commands, conflict resolution, job and job-error queries, and the job event — per the regression contract; the snapshot test MUST pass against the committed snapshot.

#### Scenario: Snapshot matches v3
- **WHEN** the schema snapshot test runs after this change
- **THEN** it passes, and any later unreviewed shape change fails it

#### Scenario: The generated frontend types follow
- **WHEN** the desktop frontend's types are regenerated from the snapshot
- **THEN** they include the job surface, and the frontend build fails if the snapshot and the frontend disagree

### Requirement: The recovered-resume API addition is snapshot-guarded
The `quickthorn-api` JSON Schema snapshot SHALL include `Command::ResumeRecovered`, and generated desktop frontend types SHALL be refreshed from that snapshot in the same change. Any unreviewed difference between the Rust API, committed schema, and generated frontend types MUST fail their existing gates.

#### Scenario: Recovered resume appears in every contract
- **WHEN** the API snapshot and generated desktop command type are inspected
- **THEN** both contain `ResumeRecovered` with the same opaque job-id payload

#### Scenario: Schema drift fails
- **WHEN** the `ResumeRecovered` payload shape changes without updating the committed snapshot
- **THEN** the schema snapshot test fails

### Requirement: The wire carries a trash job submission
The frontend API SHALL include a trash job submission shape naming one or more target paths. Submitting it MUST enqueue a trash job through the ordinary command path and MUST be snapshot-guarded with the rest of the public schema.

#### Scenario: Trash submission is in the schema snapshot
- **WHEN** the public API schema snapshot is generated
- **THEN** it includes the trash submission variant

#### Scenario: SubmitJob with trash answers a job id
- **WHEN** `Command::SubmitJob` carries a trash submission against an attached engine
- **THEN** the result names the queued job id

### Requirement: The wire carries a create-file job submission
The frontend API SHALL include a create-file job submission shape naming one target path. Submitting it MUST enqueue a create-file job through the ordinary command path and MUST be snapshot-guarded with the rest of the public schema.

#### Scenario: Create-file submission is in the schema snapshot
- **WHEN** the public API schema snapshot is generated
- **THEN** it includes the create-file submission variant

#### Scenario: SubmitJob with create-file answers a job id
- **WHEN** `Command::SubmitJob` carries a create-file submission against an attached engine
- **THEN** the result names the queued job id

### Requirement: Enumeration phase is observable over the API
The frontend API SHALL expose whether a tab's enumeration is streaming, slow
(waiting for first results past the indicator threshold), stalled (waiting past
the stall threshold), complete, cancelled, or failed, so a remote frontend can
show a working indicator, offer cancellation, or show an error without
in-process access to `ListingSession` internals. This MAY be fields on
`WindowResult` / workspace queries and/or dedicated events, but MUST be
queryable without blocking on provider I/O.

Stalled MUST be distinguishable from failed on the wire: a stalled enumeration
carries no listing error and is not complete, so a consumer cannot present it as
an error or as a finished listing. Cancelled MUST likewise be distinguishable
from failed, and carries no listing error.

#### Scenario: Slow phase visible to a query
- **WHEN** a tab's enumeration has entered the slow phase and a window/workspace query is issued
- **THEN** the response indicates the slow enumeration state

#### Scenario: Stalled phase visible to a query
- **WHEN** a tab's enumeration has entered the stalled phase and a window query is issued
- **THEN** the response indicates the stalled state, reports no listing error, and does not report completion

#### Scenario: Cancelled phase visible to a query
- **WHEN** a tab's enumeration has been cancelled and a window query is issued
- **THEN** the response indicates the cancelled state and reports no listing error

#### Scenario: Provider failure is visible
- **WHEN** enumeration fails because the provider reported an error
- **THEN** a subsequent query reports failed with the typed listing error rather than appearing indefinitely incomplete

#### Scenario: Every phase round-trips on the wire
- **WHEN** the public API schema snapshot is generated and each enumeration phase is serialized and deserialized
- **THEN** every phase, including stalled and cancelled, round-trips unchanged and appears in the snapshot

### Requirement: Typed settings query and update command

The frontend API SHALL expose `Query::Settings` returning the current
settings snapshot (`ui.theme`, `ui.first_run_seen`, `ui.pane_split_percent`) and a typed
`Command::UpdateSettings` whose fields are all optional — a field present in
the command is written, a field absent is left untouched. The transport
SHALL remain neutral (no Tauri- or CLI-specific shapes), and both variants
SHALL be covered by the API snapshot gate like every other variant.

One update command with optional fields, rather than a command per setting,
keeps the surface additive: a future setting is a new optional field, not a
new snapshot-guarded variant.

#### Scenario: Partial update touches only named fields

- **WHEN** settings are `theme = "system"`, `first_run_seen = false` and
  `UpdateSettings` arrives with only `first_run_seen = true`
- **THEN** a subsequent `Query::Settings` returns `theme = "system"`,
  `first_run_seen = true`

#### Scenario: Pane split crosses the transport as typed data

- **WHEN** `UpdateSettings` carries `pane_split_percent = 63` and a consumer re-queries Settings
- **THEN** the snapshot reports `63` as plain serializable data

#### Scenario: Invalid pane split is rejected

- **WHEN** `UpdateSettings` carries a pane split outside 25–75
- **THEN** the command fails with a typed error naming `ui.pane_split_percent` and writes no field

#### Scenario: Column widths cross the transport as typed data

- **WHEN** `UpdateSettings` carries `column_widths = { ext, size, modified }` (CSS pixels) and a consumer re-queries Settings
- **THEN** the snapshot's `ui.column_widths` reports those three integers; a snapshot with no stored widths omits the key, and a width outside 24–640 fails with a typed error naming `ui.column_widths.<column>` and writes no field

#### Scenario: Invalid theme value rejected

- **WHEN** `UpdateSettings` arrives with a theme outside
  `system | dark | light | night-quickthorn`
- **THEN** the command fails with a typed error and the stored settings are
  unchanged

#### Scenario: Snapshots guard the new variants

- **WHEN** the API snapshot suite runs
- **THEN** `Query::Settings` and `Command::UpdateSettings` appear in it,
  so a silent shape change fails CI

### Requirement: Tab history stacks are queryable

The API SHALL expose a workspace-scoped query that returns the active tab's
(or a named tab's) directory history as bounded back and forward path lists
(`VPathRepr`). The query MUST fail with a typed `NoWorkspace` error when no
workspace is open. Results MUST NOT include full directory listings — only
history stack paths.

#### Scenario: Active tab history is returned

- **WHEN** a consumer queries tab history with a live workspace after
  navigations that filled the back stack
- **THEN** the result includes those back-stack paths in order

#### Scenario: No workspace rejects history query

- **WHEN** a consumer queries tab history without a workspace
- **THEN** the API returns a typed `NoWorkspace` error

### Requirement: Typed session query and flush command

The API SHALL expose `Query::Session` returning the current workspace
session snapshot (v1 session-store fields: active side, per-pane tabs with
paths, cursor name, selected names, and history stacks). The API SHALL
expose `Command::SessionFlush` that writes the attached session store
immediately. Both MUST fail with a typed error when no workspace is open
or when no session store is configured. Results MUST NOT include full
directory listings. Additions MUST be snapshot-guarded and transport-neutral.

#### Scenario: Session query returns live structure

- **WHEN** a consumer queries session with a live workspace that has two
  left tabs and active side right
- **THEN** the result reports those tabs and active side

#### Scenario: Flush without a store is refused

- **WHEN** `SessionFlush` runs on a workspace with no session store attached
- **THEN** the API returns a typed refusal (not false success)

#### Scenario: Snapshot guard covers the addition

- **WHEN** the schema snapshot tests run after this change
- **THEN** `Query::Session` and `Command::SessionFlush` appear in the
  guarded snapshot

### Requirement: Locations are queryable

The API SHALL expose a workspace-scoped `Query::Locations` that returns the current Locations registry as a bounded list of wire `LocationInfo` values (id, label, kind, root path, optional total bytes, and optional available bytes). Capacity values MUST remain raw integers, MUST be present together or absent together, and MUST NOT be replaced with formatted text or percentages at the API boundary. The query MUST fail with a typed `NoWorkspace` error when no workspace is open. Results MUST NOT include full directory listings. Additions MUST be snapshot-guarded and transport-neutral.

#### Scenario: Live workspace returns locations

- **WHEN** a consumer queries Locations with a live workspace that has at least one system or local location with known capacity
- **THEN** the result includes that location's id, label, kind, root, total bytes, and available bytes

#### Scenario: Unknown capacity stays absent

- **WHEN** a Location has no capacity data
- **THEN** its wire value has neither total bytes nor available bytes

#### Scenario: No workspace rejects locations query

- **WHEN** a consumer queries Locations without a workspace
- **THEN** the API returns a typed `NoWorkspace` error

#### Scenario: Snapshot guard covers the addition

- **WHEN** the schema snapshot tests run after this change
- **THEN** `LocationInfo` contains optional `total_bytes` and `available_bytes`

### Requirement: Viewer state is readable over the wire API
The API SHALL expose the active viewer session through a query returning session
metadata (path, resolved mode, encoding, file size) and a mode-tagged window payload:
text lines for a requested window, hex rows for a requested window, or image info. The
query SHALL never require the file to be loaded whole; window requests are bounded by
offset and length. Querying with no open viewer session SHALL return the existing typed
no-viewer-session error.

#### Scenario: Text window round-trip
- **WHEN** `view.open` has opened a text file and the frontend queries the viewer with a window offset and length
- **THEN** the result carries the resolved mode, encoding, file size, and exactly the requested bounded window of text lines with their byte offsets

#### Scenario: Hex window round-trip
- **WHEN** the viewer session is in hex mode and a row window is queried
- **THEN** the result carries hex rows (offset, hex, ascii) for the requested window only

#### Scenario: Image info round-trip
- **WHEN** the viewer session resolved to image mode and the viewer is queried
- **THEN** the result carries format and dimensions, and a preview payload only when the file is within the preview size cap

#### Scenario: No session is a typed error
- **WHEN** the viewer query is issued with no open viewer session
- **THEN** the API returns the typed no-viewer-session error, not a generic failure

### Requirement: Quick-view state is readable over the wire API
The API SHALL expose the quick-view session through a query mirroring the viewer query
(session metadata plus mode-tagged window), addressing the quick-view session that core
keeps synced to the active cursor. Querying while quick-view is disabled SHALL return a
typed error or an explicit disabled indication, never a silent empty success.

#### Scenario: Quick-view follows the cursor
- **WHEN** quick-view is enabled and the cursor lands on a different file and the quick-view query is issued
- **THEN** the result reflects the new cursor file's content window

### Requirement: Find results are readable over the wire API
The API SHALL expose the active find session through a windowed query returning the existing listing window contract (rows whose name carries the full path of each hit) plus progress metadata: completeness, enumeration phase, total hits so far, and the find cursor. Window requests SHALL remain bounded by offset and length. The observation SHALL additionally distinguish a stopped partial search from successful exhaustion and failure, and include the bounded submitted-query metadata needed to label and reopen results independently of an unsent frontend draft. Existing completeness/enumeration semantics SHALL remain compatible; missing legacy outcome metadata SHALL be treated as unknown rather than proof of successful exhaustion. A bounded count/metadata-only query SHALL support background status without fetching hidden result rows.

#### Scenario: Bounded find window with progress
- **WHEN** `find.start` is running and the frontend queries a find window
- **THEN** the result contains at most the requested number of rows and reports the enumeration phase and hit count at that moment

#### Scenario: Completed find reports completeness
- **WHEN** the walk has finished and a find window is queried
- **THEN** the result marks the session complete so a poller can stop

#### Scenario: Stop remains distinguishable after requery
- **WHEN** a running search is stopped and a new frontend controller queries it
- **THEN** the observation identifies stopped partial results and the submitted criteria rather than claiming successful exhaustion

#### Scenario: Background status does not fetch rows
- **WHEN** a hidden desktop dialog needs current status for its background-search control
- **THEN** its bounded observation fetches counts/status only and does not allocate a full result window

### Requirement: Multi-rename preview is readable over the wire API
The API SHALL expose the last computed multi-rename preview as rows (source,
destination, status: ok/unchanged/collision/invalid) together with undo availability
(whether an undo slot is armed and whether the apply job has completed).

#### Scenario: Preview rows after a preview dispatch
- **WHEN** `file.multi_rename.preview` has been executed and the preview query is issued
- **THEN** the rows returned match core's computed preview including per-row status

#### Scenario: Undo availability is honest
- **WHEN** an apply was submitted but its job has not completed
- **THEN** the preview query reports undo as not yet available

### Requirement: Saved connections are readable over the wire API
The API SHALL expose saved connections (nickname, kind, host, port, username, remote
root, auto-reconnect) together with, per connection, whether it is currently connected
and whether a credential is on file in the keychain. Secrets SHALL never appear in the
payload.

#### Scenario: Saved connections listed with status
- **WHEN** connections exist in the store and one of them is currently connected
- **THEN** the query returns all saved connections, marks the connected one, and reports keychain credential presence per connection without any secret material

### Requirement: Host-key failures are typed
The API SHALL distinguish host-key trust failures structurally: an untrusted (first-seen)
host key SHALL surface as a dedicated error kind carrying host and port, and a host-key
mismatch against known hosts SHALL surface as a distinct dedicated error kind. Neither
SHALL collapse into the generic VFS error kind.

#### Scenario: First-seen host key is a TOFU decision point
- **WHEN** a connect dispatch fails because the host key is unknown and accept-new was not set
- **THEN** the error kind identifies it as an untrusted host key with the host and port, allowing a frontend to prompt and re-dispatch with acceptance

#### Scenario: Changed host key is a refusal
- **WHEN** a connect dispatch fails because the host key differs from known hosts
- **THEN** the error kind identifies the mismatch distinctly so no frontend can render it as an acceptable prompt

### Requirement: Pane chrome crosses the wire as bounded typed data
The API SHALL expose `Query::PaneChrome { tab }` and matching `QueryResult::PaneChrome(PaneChromeSnapshot)` with typed breadcrumbs, API provider identity, sort/direction, optional committed filter, and optional atomic capacity for the mounted location serving the pane path, but no listing total or rows. When capacity is present it SHALL contain both raw total bytes and raw available bytes; partial capacity SHALL NOT be representable. Core SHALL obtain the pair from the same longest cached typed-Location match used to refine provider identity and SHALL NOT refresh locations or probe storage while answering PaneChrome. Unknown tabs and absent workspaces SHALL return typed errors. Exhaustive consumers in quickthorn-cli, quickthorn-tui, the desktop bridge, and generated TypeScript SHALL be updated.

#### Scenario: Valid pane chrome includes mounted capacity
- **WHEN** a transport queries a valid tab nested beneath two matching cached typed locations with known capacity
- **THEN** serialization and dispatch return the longest matching location's complete raw capacity pair in the bounded snapshot without frontend fields, a listing total, rows, or a location refresh

#### Scenario: Capacity is unavailable
- **WHEN** the longest matching location has unknown capacity or no typed location matches the pane path
- **THEN** PaneChrome omits the capacity object while preserving the pane's usable provider, path, sort, and filter state

#### Scenario: Unknown tab fails closed
- **WHEN** pane chrome names an unknown opaque tab
- **THEN** the API returns the typed unknown-tab error and no other tab's state

### Requirement: Provider identity has a stable wire mirror
`quickthorn_api::ProviderKind` SHALL be the deliberately exhaustive, schema-versioned transport enum `Unknown`, `System`, `Local`, `Network`, `Sftp`, `Archive`, and `Virtual`, with existing serde spellings snapshot-guarded. Core SHALL explicitly convert every `quickthorn_vfs::ProviderKind` and own stable fallback labels; System/Network SHALL arise only by longest typed Location refinement after VFS Local. API Unknown means an existing unclassified provider, not acceptance of arbitrary future JSON variants.

#### Scenario: Every provider conversion and spelling is stable
- **WHEN** tests cover all VFS/API variants, Local refinements, and fallback labels
- **THEN** Fake maps to Virtual, unknown maps to Unknown, and schema snapshots preserve every wire spelling

### Requirement: Availability and connection identity are wire-visible
`LocationInfo` and `ConnectionInfo` SHALL carry typed availability, and `ConnectionInfo` SHALL retain `connected` and carry computed `location_id`, without probe metadata.

#### Scenario: Shared identity and separate axes survive serialization
- **WHEN** matching Location and connection records cross the API
- **THEN** equal `location_id`, typed availability, and deterministic `connected` state survive the snapshot-guarded round-trip

### Requirement: The function-key-bar visibility flag crosses the settings boundary
The settings snapshot and update command SHALL carry the `fn_bar_hidden`
boolean across the wire: `UiSettingsSnapshot` SHALL expose it and the
`UpdateSettings` field bag SHALL accept it, in Rust and generated TypeScript. The field SHALL be snapshot-guarded like the
other settings fields, and its addition SHALL be a transport-neutral, additive
extension that requires no new query or command shape. Because a boolean has no
invalid values, the update path SHALL accept it without a refusal case.

#### Scenario: Snapshot exposes the flag
- **WHEN** the frontend queries settings
- **THEN** `UiSettingsSnapshot` includes `fn_bar_hidden` with its current boolean value

#### Scenario: Update command carries the flag
- **WHEN** the frontend sends `UpdateSettings` with `fn_bar_hidden` set
- **THEN** the command applies the new value and the next settings query reflects it

#### Scenario: Snapshot guard covers the addition
- **WHEN** the API schema snapshot is regenerated
- **THEN** it includes the `fn_bar_hidden` field and the snapshot guard passes with the updated fixture

### Requirement: Index cursor placement can refuse a changed listing
`cursor.to` SHALL accept an optional expected listing generation alongside its view index. When the generation is present and differs from the active tab's current listing generation, core MUST return a typed error carrying the expected and actual generations and MUST leave cursor state unchanged. The check MUST occur before the index is resolved so an in-range index cannot silently name a reordered row. When generation is absent, existing index-only callers SHALL retain their current behavior.

The field and error SHALL remain plain serializable data, and the committed public schema snapshot SHALL record both additions.

#### Scenario: Same index names a different generation
- **WHEN** a caller sends an in-range `cursor.to` index with a generation older than the active listing
- **THEN** core returns the typed generation-mismatch error and does not move the cursor

#### Scenario: Matching generation places the cursor
- **WHEN** a caller sends an in-range index with the active listing generation
- **THEN** core places the cursor on that row

#### Scenario: Index-only callers remain compatible
- **WHEN** an existing caller sends `cursor.to` with only its index
- **THEN** the command retains its existing valid-index and out-of-range behavior

#### Scenario: Schema records the precondition and error
- **WHEN** the public API schema snapshot is generated
- **THEN** it contains the optional generation field and typed mismatch error and matches the committed snapshot

### Requirement: Viewer search and navigation cross the wire as bounded typed data

The API SHALL expose registered viewer-search command arguments with a typed
target (`view` or `quick-view`) and SHALL add optional search/navigation state
to the existing bounded `ViewResult`. Search state SHALL carry criteria,
direction, phase, byte progress, wrap status, at most one active match, and an
optional typed failure. Navigation state SHALL carry a monotonic revision and
zero-based target line. Text windows SHALL carry match spans only for their
returned lines. The public schema snapshot SHALL guard every additive shape.

#### Scenario: Searching state serializes without rows or full-file data
- **WHEN** a viewer search is still scanning and a bounded view query is issued
- **THEN** the result reports typed searching progress beside the requested window and carries no unbounded match collection

#### Scenario: Found state names one match and window spans
- **WHEN** search has landed a match and the caller queries a text window covering its line
- **THEN** the result names the active match and includes bounded match spans for occurrences in that returned window

#### Scenario: Stale generations are absent from a replacement session
- **WHEN** a viewer session or search generation is replaced before an older worker settles
- **THEN** subsequent wire results expose only the replacement session's state

#### Scenario: Schema snapshot covers the additions
- **WHEN** the public API schema snapshot is generated
- **THEN** it includes viewer targets, search commands, search phases, match/navigation DTOs, errors, and both Wrap settings

### Requirement: Global undo status is bounded and frontend-neutral
The API SHALL expose one `UndoInfo` value containing state (`Empty`, `Busy`,
`Ready`, or `Unavailable`), source job id when present, operation label when
present, and a short disabled reason when not ready. The query MUST NOT expose
pane ownership or an unbounded receipt/effect list.

#### Scenario: Ready status names the action
- **WHEN** a reversible copy owns the idle global slot
- **THEN** the undo query reports Ready, the copy label, and its source job id

#### Scenario: Active queue reports busy
- **WHEN** a mutating job is active while a receipt exists
- **THEN** the undo query reports Busy with an actionable wait reason and does not expose it as invokable

### Requirement: Undo refusals are typed
The API SHALL distinguish an empty/spent slot, busy queue, unsupported inverse,
and stale/colliding filesystem state. Each error SHALL carry an actionable
reason without requiring a frontend to parse display text.

#### Scenario: Changed output returns stale state
- **WHEN** undo detects that a produced output no longer matches its proof
- **THEN** command execution fails with the typed stale-state kind and identifies the affected path

### Requirement: Job invalidation refreshes undo status
Frontends SHALL treat `JobUpdated` as invalidation for both job queries and the
global undo query. Undo status MUST be re-queried rather than derived from
event payloads.

#### Scenario: Completion arms the icon from a query
- **WHEN** `JobUpdated` follows completion of a reversible job
- **THEN** the frontend re-queries undo status and renders readiness from that result

### Requirement: Cached discovery candidates are readable over the wire API
The API SHALL expose workspace-scoped `Query::DiscoveredLocations` and a matching
result containing at most 128 candidates plus bounded typed browse errors. Each
candidate SHALL carry instance name, service identifier, host, port, one of the
additive SMB/SFTP/OS-mount/external advisory kinds, optional correlated Location
id, and a core-owned next-step hint. A matching device-info record MAY improve the
candidate's human label but MUST NOT appear as a standalone candidate. The query
MUST read only the latest workspace cache, MUST NOT perform discovery, MUST contain
no credentials, and MUST fail with typed `NoWorkspace` when no workspace is open.
The complete additive shape SHALL be schema-snapshot guarded and transport-neutral.

#### Scenario: Cached candidates survive serialization
- **WHEN** a workspace cache contains SFTP, correlated SMB, OS-mount, and external-client candidates
- **THEN** the query round-trip preserves their typed kinds, host/port values, optional Location id, core hint, and no secret material

#### Scenario: Device info enriches a matching host only
- **WHEN** a service and a device-info record share one normalized host and the device-info TXT map contains a non-empty model or vendor value
- **THEN** the service candidate uses the improved human label and no device-info candidate is returned

#### Scenario: Unmatched device info is not a candidate
- **WHEN** a device-info record has no supported service on the same normalized host
- **THEN** it produces no cached candidate

#### Scenario: Partial errors cross beside successes
- **WHEN** a discovery run records successful candidates and a per-service or per-protocol browse error
- **THEN** the query returns both in one bounded result rather than converting the partial error into a failed query

#### Scenario: No workspace rejects discovery query
- **WHEN** a consumer queries discovered locations without a workspace
- **THEN** the API returns typed `NoWorkspace`

#### Scenario: Schema guards discovery shapes
- **WHEN** API schema snapshot tests run
- **THEN** the discovery query, result, all candidate kinds, candidate fields, and typed error fields match the committed snapshot

### Requirement: Location-change events are invalidation-shaped

The frontend API SHALL expose `Event::LocationsChanged { generation }` for a
changed workspace discovery snapshot. The event MUST be transport-neutral,
MUST NOT invent a pane or tab, and MUST carry no candidates, errors,
credentials, paths, or mount actions. A consumer that misses the event MUST be
able to recover the current bounded state through
`Query::DiscoveredLocations`. The JSON Schema snapshot and generated desktop
types SHALL guard the additive event shape.

#### Scenario: Changed discovery emits a query address, not data
- **WHEN** continuous discovery replaces the cached candidate snapshot
- **THEN** the emitted event carries only the newest monotonic generation and the query returns the current candidates and errors

#### Scenario: Missed locations event is recoverable
- **WHEN** a consumer discards every `LocationsChanged` event and later queries discovered locations
- **THEN** the query returns the newest complete bounded snapshot

#### Scenario: Location event has no pane or candidate payload
- **WHEN** a locations-change event is serialized
- **THEN** it contains no pane, tab, candidate, error, credential, path, or mount-action field

#### Scenario: Generated contracts stay aligned
- **WHEN** API schema and frontend generation checks run
- **THEN** Rust schema, committed snapshot, and TypeScript event union contain the same `LocationsChanged` payload

### Requirement: SMB assistance is transport-neutral and bounded

The frontend API SHALL expose `Query::SmbMountAssistance { host, share }` with
a matching result containing only OS, canonical URL, and command text, plus the
registered `locations.open_smb_assist` command accepting host, share, and an
optional pane. Both surfaces SHALL validate through the same planner, SHALL use
typed errors, SHALL contain no credentials, and SHALL be guarded by the API
schema snapshot and generated desktop types.

#### Scenario: Assistance plan survives serialization
- **WHEN** a valid assistance query crosses the wire
- **THEN** OS, URL, and command round-trip exactly with no secret-bearing field

#### Scenario: Registered command cannot open an arbitrary URL
- **WHEN** a caller dispatches `locations.open_smb_assist`
- **THEN** core accepts only host/share/optional-pane arguments, derives the URL itself, and opens that validated URL or a matching network Location

#### Scenario: Schema and desktop types stay aligned
- **WHEN** API schema and generated frontend checks run
- **THEN** the query, result, assistance shape, and registered command arguments match the committed contracts

### Requirement: Saved connection wire form includes SMB

`ConnectionKind` SHALL include `smb`. `ConnectionInfo` and `connections.save`
SHALL carry an optional `share`. SMB rows SHALL set `credential_present` false
and MUST NOT include a password field. The schema snapshot and generated
desktop types SHALL stay aligned.

#### Scenario: SMB connection info round-trips
- **WHEN** a saved SMB connection is queried
- **THEN** kind is `smb`, share is present, and no secret-bearing field exists

### Requirement: Typed command cancels a tab's listing
The frontend API SHALL expose a typed `Command::CancelListing` that cancels the
active pane's active tab's in-flight enumeration. It SHALL be a mutation variant
rather than a registry `Execute` id, so cancelling requires no command registry
entry and no key binding.

It SHALL carry no tab field, matching every sibling mutation variant
(`Navigate`, `SetSort`, `SetFilter`), which all act on the active tab. Callers
that target a specific tab SHALL use the existing addressing mechanism — activate
the tab, then dispatch the mutation — under which an unknown tab already fails
with the typed unknown-tab error at the activation step. Adding a tab field here
would fork the addressing model for one command.

Cancelling a tab whose enumeration has already finished SHALL succeed as a
no-op.

#### Scenario: Cancel stops a stalled tab's enumeration
- **WHEN** `Command::CancelListing` is dispatched while the active tab's enumeration is stalled
- **THEN** that tab's enumeration stops and a subsequent window query reports the cancelled phase

#### Scenario: Cancel is in the schema snapshot
- **WHEN** the public API schema snapshot is generated
- **THEN** it includes the cancel-listing command variant

#### Scenario: Cancel fails closed until a handler is attached
- **WHEN** `Command::CancelListing` is dispatched before its real handler exists
- **THEN** dispatch returns the existing typed not-wired error rather than reporting success

### Requirement: Breadcrumbs are rooted at the covering Location
`PaneChromeSnapshot.breadcrumbs` SHALL use the longest-prefix cached `Location`
covering the tab's logical path as the effective winner. When that winner is a Network
or Remote `Location`, the trail SHALL begin with its label rather than the filesystem
root. When the winner is a System or Local `Location`, the trail SHALL begin at the
filesystem root even if a shallower Network or Remote `Location` also covers the path.

This exists because an OS-mounted network share sits deep under machine-generated
plumbing: a GVfs SMB share lives at `/run/user/<uid>/gvfs/<mount-name>`, so a
root-anchored trail spends four crumbs on `run`, `user`, the numeric uid, and
`gvfs` before reaching anything the user recognises, and then truncates. None of
those segments is a place the user chose or would navigate to deliberately.

Each crumb's navigation target SHALL remain the full cumulative logical path, so
rooting changes only what is displayed, never where a crumb goes. When no Location
covers the path, breadcrumbs SHALL begin at the filesystem root exactly as before.
Location matching SHALL read only the already-cached registry and MUST NOT probe
the filesystem. System and Local winners SHALL retain the filesystem-rooted trail.

#### Scenario: A share's trail starts at the share
- **WHEN** a tab's path lies under a cached network Location whose root is the mount point
- **THEN** the first crumb is that Location's label and no crumb names a path segment above the Location root

#### Scenario: Crumb targets are unchanged by rooting
- **WHEN** a Location-rooted breadcrumb trail is produced
- **THEN** each crumb's target is the same full cumulative logical path it would have carried in a root-anchored trail

#### Scenario: A local path keeps the filesystem root
- **WHEN** a tab's path is covered by no Location or only by a System or Local Location
- **THEN** the trail begins at the filesystem root, unchanged from previous behaviour

#### Scenario: A deeper local Location wins over an outer network Location
- **WHEN** a path is covered by an outer Network or Remote Location and a deeper System or Local Location
- **THEN** the deeper Location is the effective winner and the trail begins at the filesystem root

#### Scenario: Deepest Location wins
- **WHEN** a path is covered by two cached Network or Remote Locations, one nested inside the other
- **THEN** the trail is rooted at the deeper one

### Requirement: File handoffs identify the listing session
Bounded listing windows SHALL carry an opaque `source_id` identifying their originating listing or find session. It SHALL be allocated once per session, remain stable through that session's generation changes, and differ when a replacement session is created. Exporting rendered file sources SHALL validate source identity and generation together under the same coherent source snapshot. Legacy/bare-table zero identity MUST NOT authorize exports. The additive field SHALL be reflected in shared schema snapshots and all consuming frontends without adding per-entry data or work.

#### Scenario: Returning to the same directory cannot reuse an old source
- **WHEN** a tab navigates away and back and receives a new session with the same directory and generation as an old rendered window
- **THEN** an export using the old source identity is refused and exports no files

#### Scenario: Replacement search cannot alias old hits
- **WHEN** a new find session replaces a previous session with the same numeric generation
- **THEN** old rendered source identity cannot export a hit from the replacement session

### Requirement: Typed operation observation is bounded and frontend-neutral
The API SHALL add typed queue summary/window, transfer detail and file-window queries plus an addressed terminal-issue acknowledgement command. Responses SHALL carry authoritative job/order generations, totals/retained ranges and explicit unknown/unavailable/expired/not-found states. Row windows SHALL require an explicit length capped at 128, reject oversize requests with typed errors and support zero-length count-only reads. Payloads SHALL not contain whole plans, recursive file trees or credentials. Existing Jobs, Job, JobErrors and execution-control shapes SHALL remain compatible; shared schema snapshots, generated bindings and exhaustive desktop/CLI/TUI consumers SHALL be updated together.

#### Scenario: Oversized detail query fails clearly
- **WHEN** a caller requests more than 128 outcome rows
- **THEN** the API returns a typed bound error without materializing the full job

#### Scenario: Every frontend receives the same facts
- **WHEN** desktop and the live CLI session query the same job generation
- **THEN** route, current-file counters, phase and file outcomes agree without frontend-derived product state

#### Scenario: Page generation prevents mixing reordered history
- **WHEN** a job changes terminal/active membership between page reads
- **THEN** the response exposes the changed order generation so clients can re-anchor instead of combining incompatible windows

#### Scenario: Count-only reads stay empty
- **WHEN** a caller requests a window of length zero
- **THEN** the result contains counts and generation with no row payload

#### Scenario: Missing history remains distinguishable
- **WHEN** the job exists but its file observation has expired or was never recorded
- **THEN** the result distinguishes unavailable/expired detail from an unknown job and does not imply an empty successful operation

### Requirement: New observation contracts retain invalidation semantics
JobUpdated SHALL remain identity/generation invalidation rather than transporting detail histories. Authoritative queries SHALL recover current state after missed events. Acknowledgement SHALL name the observed issue version and SHALL not erase newer issues, failures or history. New API variants and states SHALL be serialization- and snapshot-guarded; any compatibility break discovered during implementation SHALL require an explicit version narrative rather than a silent shape replacement.

#### Scenario: A missed detail event is recoverable
- **WHEN** a caller misses a current-file change and later reads transfer details
- **THEN** the returned snapshot identifies the current item and counters without event replay

#### Scenario: Snapshots cover unknown and expired values
- **WHEN** API schema and round-trip tests run
- **THEN** known, unknown, expired, unavailable and absent-job observations plus acknowledgement/version fields are covered

### Requirement: Selection summaries and action intents cross as bounded data

The API SHALL expose a transport-neutral per-tab selection summary containing selected count, hidden-selected count, known bytes, unknown-size count and a coherent selection revision without returning a full selected-entry list. Pointer/context and keyboard-range intents SHALL validate originating tab/source identity and applicable generation before resolving indices. Unknown or stale references SHALL return typed refusals. Shared schema snapshots and CLI, desktop and TUI consumers SHALL agree on the added contract; existing PaneChrome exclusion of listing totals SHALL remain intact.

#### Scenario: Bounded summary at large scale
- **WHEN** a client requests the summary for 10,000 marks
- **THEN** the response contains bounded aggregate fields, not 10,000 names or IDs

#### Scenario: Old source cannot select a new row
- **WHEN** an index intent references a replaced listing with the same directory and numeric generation
- **THEN** the command refuses and leaves selection unchanged

### Requirement: Folder contexts and captured transfer destinations cross as validated data

The API SHALL expose these contracts. Shared schema snapshots and the CLI, desktop and TUI consumers SHALL agree on the added contract, and omitting every new optional field SHALL keep existing callers' behavior.

- **Clearing marks:** a `select.clear` command that clears every mark in the addressed tab, including filter-hidden marks, without moving the cursor.
- **Folder context:** `select.context_prepare` SHALL accept a folder request that returns a typed folder scope identifying pane, tab, listing source identity and directory path, without moving the cursor or changing marks. `select.context_validate` SHALL refuse that scope once its tab, directory or listing source changes. A mark change or a new listing generation from sorting or streaming SHALL NOT make it stale.
- **Row context:** `select.context_prepare` for a row SHALL NOT change marks. With a row index (pointer) on an unmarked row, the returned scope SHALL count one item and name that row, and while the scope is current the chosen set of every file command and capture SHALL be that row alone. Without an index (keyboard), or on a marked row, the scope SHALL count the marks (or the cursor row when nothing is marked).
- **Context release:** `select.context_release` with a prepare token SHALL end that scope and its row target without changing marks or the cursor. A stale or unknown token SHALL change nothing.
- **Folder Properties:** a query and a command SHALL route Properties for a captured folder scope to the folder itself, never to the chosen set.
- **Transfer destinations:** `file.copy` and `file.move` SHALL accept an optional captured destination (pane, tab, directory path, optional listing source identity and optional row identity: index, generation and entry token). `FileDestination` SHALL carry the same optional source and row identity. Core SHALL resolve the destination before any job is queued:
  - a real child directory row targets that directory
  - an ordinary file row or no row targets the directory itself
  - a synthetic parent row, a same-pane internal transfer, or any stale tab, directory, source, generation or entry token SHALL be refused with a typed refusal, and no job SHALL be queued

#### Scenario: Omitted destination keeps the other-pane target
- **WHEN** `file.copy` or `file.move` is executed with no arguments
- **THEN** the job targets the opposite pane's current directory exactly as before

#### Scenario: Stale captured destination queues nothing
- **WHEN** a destination captured for a child directory row is submitted after that row was replaced or its pane navigated
- **THEN** the command returns a typed stale refusal and no job is queued, including none to the pane directory

#### Scenario: Folder scope ignores mark changes but not navigation
- **WHEN** marks change after a folder scope was prepared, and later the tab navigates to another directory
- **THEN** validation succeeds after the mark change and refuses after the navigation

#### Scenario: Clearing marks keeps the cursor
- **WHEN** `select.clear` runs in a tab with visible and filter-hidden marks
- **THEN** no marks remain and the cursor identity is unchanged

#### Scenario: Row scope targets the unmarked row until released
- **WHEN** two rows are marked, `select.context_prepare` runs with the index of a third, unmarked row, and `file.copy_path` runs before and after `select.context_release`
- **THEN** the marks are unchanged throughout, the scope counts one item, the first export holds only the third row and the second holds the two marked rows

### Requirement: Network catalogue and pane routes cross the API as bounded typed data
The API SHALL expose catalogue windows, observation generations, typed route/history queries and route actions with explicit capabilities. Catalogue queries SHALL support 64 default/256 maximum rows and count-only reads and reject oversized windows. File-only queries SHALL reject non-file routes with typed errors; events SHALL remain invalidation-shaped. Existing File commands/queries SHALL retain their meanings; schema snapshots, generated bindings and all exhaustive desktop/CLI/TUI consumers SHALL update together with an explicit compatibility narrative for route union changes.

#### Scenario: Same route facts
- **WHEN** CLI and desktop query the same catalogue generation
- **THEN** identities, capabilities, order and completeness agree

#### Scenario: Catalogue queried as files
- **WHEN** a legacy file-window caller targets Network
- **THEN** it receives a typed not-file-route result, never the previous File listing

#### Scenario: Missed invalidation
- **WHEN** a client misses a discovery update and re-queries
- **THEN** the authoritative snapshot recovers current facts without replay

### Requirement: Connection records and attempts are bounded and transport-neutral
The API SHALL add stable saved IDs and explicit create/update/forget commands, begin/observe/subscribe/cancel attempt controls, and separate connect/open/save/keychain outcomes. Pending and terminal queries SHALL expose bounds, generation and typed states, never secret values. Existing nickname-based commands SHALL remain compatible adapters. Auth submission SHALL use explicit secret-bearing command fields only; observation payloads SHALL remain redacted. Desktop, CLI and TUI exhaustive consumers and snapshots SHALL update together.

#### Scenario: Attempt result
- **WHEN** a connection succeeds but saving fails
- **THEN** all frontends can distinguish usable mount from unsaved record

#### Scenario: Oversized terminal window
- **WHEN** a caller requests 129 terminal attempts
- **THEN** a typed bound error occurs without unbounded result allocation

#### Scenario: Legacy client
- **WHEN** a CLI script connects by unique nickname
- **THEN** it resolves the current stable record and uses the same core lifecycle

### Requirement: Recovery state and controls cross the shared API
The shared API SHALL expose typed Unavailable route state, provider-owned retry observations, restore outcomes and addressed recovery controls. Observation windows SHALL default to 64 and cap at 128 references, support count-only requests and reject oversized requests without unbounded allocation. Existing catalogue and listing window limits SHALL still apply to those payloads. Snapshots and events SHALL carry stable IDs and generations, omit secrets and cached file contents, and allow resynchronization after missed events. Core, CLI, desktop and TUI SHALL agree on the amended restore behavior; legacy file-only commands SHALL refuse Unavailable routes.

#### Scenario: Reconnect observer resynchronizes
- **WHEN** a client misses a retry event
- **THEN** a bounded snapshot provides its current generation and outcome without launching another retry

#### Scenario: Oversized recovery observation
- **WHEN** a client asks for more than 128 affected references
- **THEN** the API rejects the request with a typed bound error and count-only access remains available

#### Scenario: Unavailable route rejects stale file actions
- **WHEN** a client dispatches copy against an unavailable remote tab
- **THEN** core returns a typed unavailable error without resolving the stale IDs against a local listing

### Requirement: Close find results is exposed through the shared command catalog
The existing Exec/registry path SHALL expose `find.close_results` with a typed optional `tab` argument (opaque tab ID), a user-facing title, description and availability. API/catalog snapshots and generated consumers SHALL be updated deliberately. CLI and TUI SHALL be able to invoke the same command; desktop-only dismissal changes SHALL NOT change TUI Escape semantics.

#### Scenario: CLI proves pane-local close
- **WHEN** a CLI workspace starts a search, feeds a tab, invokes `find.close_results` and queries the listing and search
- **THEN** the tab is a real-directory listing again, its state is preserved, and find results remain queryable

#### Scenario: Terminal command catalog exposes close
- **WHEN** a fed terminal tab opens Commands
- **THEN** Close find results is available through the shared catalog and dispatches the same operation without needing a new global key binding

### Requirement: Expanded criteria and result views are shared bounded contracts
The API SHALL expose typed expanded criteria, preset/history operations, stable hit/session identity, result refinement/sort, filtered/collected counts and paged skip reasons. Root arrays SHALL be bounded to 16, saved searches to 100 and recent criteria to 10; result and preview payloads SHALL retain explicit bounds. CLI, desktop and TUI consumers and schemas/catalog snapshots SHALL be updated together. Legacy argument/index behavior and persisted schema versions SHALL have documented compatibility semantics. No opaque environment variable SHALL contain saved criteria.

#### Scenario: CLI and desktop use the same search contract
- **WHEN** equivalent multi-root excluded-content criteria and result refinement are submitted through CLI and desktop
- **THEN** both consume the same core behavior and bounded hit identities, and neither implements separate filesystem filtering

#### Scenario: Stale reordered hit action is rejected
- **WHEN** an action references an expired search identity after replacement
- **THEN** it returns an explicit stale-session error rather than acting on the same row number in the new search

### Requirement: Favorites and folder navigation expose bounded typed observations
The API SHALL expose paged ordered favorites, combined folder search and asynchronous local completion observations through core dispatch. Results SHALL include opaque record/result/tab identities as applicable, typed targets, source and display metadata, store revision/query generation, total/more or incomplete coverage, and no more than the allowed requested window. Favorite management results SHALL distinguish persisted success, existing-target no-op, revision conflict, invalid identity/alias/slot, limit, load/save failure and unresolved connection. All these observations SHALL require a live workspace and return typed `NoWorkspace` otherwise.

#### Scenario: Frontends cannot accidentally search only one page
- **WHEN** a folder query matches entries beyond the first stored-favorite window
- **THEN** its result reflects matches from the complete core collection and remains within the requested page size

#### Scenario: Stale page belongs to an explicit revision
- **WHEN** favorites change between page requests or a completion query is replaced
- **THEN** the response identifies the applicable revision/generation or rejects the stale cursor rather than merging unrelated result sets

#### Scenario: Workspace is required
- **WHEN** favorite search, management observation or completion is queried without a workspace
- **THEN** dispatch returns typed `NoWorkspace`

### Requirement: Activation and mutation arguments carry identity and captured intent
Favorite and folder actions SHALL carry stable IDs or validated explicit paths, destination mode, captured pane/tab IDs and relevant route generations. Editor mutations SHALL include expected store revision. Favorite IDs SHALL take the place of names as mutation identity; legacy name-only navigation SHALL succeed only for an unambiguous label, and conflicting ID/name arguments SHALL fail. Results SHALL distinguish connection acceptance, listing completion, persistence outcome, cancellation and stale target instead of returning a single misleading success bit. Public values SHALL contain no secret credentials.

#### Scenario: Ambiguous legacy input is actionable
- **WHEN** a name-only command matches multiple favorites
- **THEN** the API reports ambiguity with stable identities for disambiguation and no navigation occurs

#### Scenario: Late connection is not a successful listing
- **WHEN** a connection is accepted but its target folder later fails to list
- **THEN** observations expose the loading/failure transition and cause without asserting that the destination was successfully listed

### Requirement: Favorite wire changes update every consumer deliberately
The v2 paged `Query::Hotlist` shape and stable-ID command schema SHALL be introduced with an explicit compatibility/version narrative and updated schema snapshots, generated desktop types, CLI grammar/output and exhaustive TUI consumers. Consumers SHALL not fabricate legacy mount paths for durable remote targets. Existing CLI name navigation SHALL retain unambiguous behavior and report new ambiguity/repair errors explicitly. The new desktop SHALL use bounded observations, not a hidden complete-list compatibility endpoint.

#### Scenario: Restarted CLI and desktop share migrated records
- **WHEN** CLI creates or edits a v2 favorite and a fresh desktop reads the store
- **THEN** both observe the same identity/target/order through their updated wire contracts

#### Scenario: TUI consumes an unresolved remote record
- **WHEN** the updated TUI reads a migrated favorite needing repair
- **THEN** its API/store consumer preserves the record and typed reason without panicking or inventing a navigable path

### Requirement: Conflict resolution can fence the displayed live observation
`Command::ResolveConflict` SHALL accept optional nullable `expected_generation` from the displayed `JobInfo`. When supplied as a number, the engine SHALL check that generation and AwaitingDecision under the SAME jobs lock that installs the one-shot or apply-to-all decision. A changed observation SHALL refuse before changing parked facts, state or policy. Omitted/null values retain legacy current-park resolution. This additive field SHALL be reflected in the public schema and desktop generated types; it is a live same-process observation fence, not a durable/restart CAS token or issue identity.

#### Scenario: Another consumer advances the job after a successful precheck
- **WHEN** a client has checked the displayed generation, another consumer resolves it and the worker reaches another conflict before resolution takes the jobs lock
- **THEN** the old numeric generation refuses, the new conflict stays parked and exact destination bytes survive

#### Scenario: Fresh observed choice uses the ordinary engine
- **WHEN** a current numeric generation accompanies Rename with apply-to-all
- **THEN** the engine completes real renamed destination files with exact source bytes while retaining existing destinations and source files

#### Scenario: Legacy and current-process limits stay explicit
- **WHEN** an old client omits expected_generation or sends null
- **THEN** ordinary current-conflict semantics and apply_to_all defaults remain, and no restart/durable-CAS protection is claimed

### Requirement: Destructive chosen scopes cross as bounded plain data
The API SHALL expose read-only `Query::ChosenScope`, returning a plain `ChosenScope` with pane, tab and source ownership without changing marks or cursor. Directory ownership SHALL include listing source, generation, enumeration epoch and selection revision, plus an object token only when the cursor is chosen. Fed-Find ownership SHALL include the search source and immutable discovery hit under the fed cursor; it MUST NOT capture hidden directory marks instead. Captures SHALL contain no selected path, ID or token arrays and require no persisted intent store. Shared schema and registered argument snapshots and generated desktop types SHALL agree on this additive contract.

#### Scenario: Large selections have bounded capture payloads
- **WHEN** a client captures many selected files
- **THEN** only bounded ownership crosses the wire, and confirmation text retains core's existing small-path-list or count/common-folder summary

#### Scenario: CLI drives the same contract
- **WHEN** a CLI workspace reads `query-api "ChosenScope"` and supplies that capture to ordinary `exec file.trash` or `exec file.delete_permanent`
- **THEN** changed ownership produces a typed refusal with no destructive job or changed surviving bytes, while a valid capture executes through the ordinary engine

#### Scenario: Additive compatibility is explicit
- **WHEN** a caller omits capture and sends null, an empty object or confirmed-only arguments
- **THEN** historical current-selection semantics remain; a supplied malformed or stale capture never falls back to them

### Requirement: Find rename reuses bounded public ownership
Clients SHALL capture fed Find rename through existing `Query::ChosenScope` and send its Find scope as `find_capture` on ordinary `file.rename`. No new query, native name/path array or intent store SHALL be required. Registry schema SHALL describe the optional field; the public API schema remains compatible. Rename SHALL address the captured hit even when the cursor moves within the same session, while destructive chosen-set capture retains its separate cursor-ownership rule.

#### Scenario: Headless captured rename proves exact bytes
- **WHEN** the real CLI workspace captures a hit, moves its Find cursor and renames with `find_capture`
- **THEN** the originally captured hit moves within its own parent, exact destination bytes match and underlying selection survives; a replaced session refuses without a job

### Requirement: A caller can validate a proposed destination before submitting
The API SHALL expose a query that answers whether a proposed destination can
receive a described transfer, and when it cannot, SHALL answer with a typed
reason rather than a free-text message. The query SHALL NOT create a job, write
anything, or change queue state.

The transfer request dialog has to refuse an unusable destination before a job
exists. Without a query it would either guess in the frontend — duplicating rules
the engine owns — or find out by submitting, which is exactly the failed job the
dialog exists to prevent.

#### Scenario: A usable destination validates
- **WHEN** a caller validates a writable destination directory for a described
  transfer
- **THEN** the query reports it as usable and no job has been created

#### Scenario: An unusable destination answers with a typed reason
- **WHEN** a caller validates a destination that cannot receive the transfer
- **THEN** the query reports it unusable with a typed reason the caller can
  present

#### Scenario: Validation has no side effects
- **WHEN** a destination is validated repeatedly
- **THEN** the queue, the filesystem and job state are unchanged

### Requirement: A caller can resolve a collision with a supplied name and a failure with a failure decision
The API SHALL carry a caller-supplied destination name on a conflict resolution,
and SHALL expose a resolution for a job parked on an item failure carrying one of
retry, retry with administrator rights, skip, skip-all or abort. Both SHALL address
the job by identifier and SHALL be plain serialisable data, consistent with the
existing rule that a parked job is resolved by a command and never by a callback.
The failure decisions reported for a parked item SHALL carry the availability of
retry with administrator rights as an additive field that is absent from older
observations.

The supplied-name resolution SHALL NOT be able to carry apply-to-all, and the
type SHALL make that unrepresentable rather than validating it at runtime.

#### Scenario: A supplied name reaches the engine
- **WHEN** a frontend resolves a collision with a name the user typed
- **THEN** the command carries the job identifier and that name as data

#### Scenario: A failure decision reaches the engine
- **WHEN** a frontend resolves a job parked on a failure
- **THEN** the command carries the job identifier and one of retry, retry with
  administrator rights, skip, skip-all or abort

#### Scenario: The impossible combination does not typecheck
- **WHEN** a caller attempts to construct a supplied-name resolution marked
  apply-to-all
- **THEN** no such value can be constructed

#### Scenario: Older observations omit the elevated decision
- **WHEN** a parked-failure observation serialized before this change is read
- **THEN** it deserializes with the elevated decision absent, which callers treat as unavailable

### Requirement: Parked-job queries report which decisions are available
A query about a parked job SHALL report which decisions are actually available
for the item it is parked on, and SHALL distinguish a decision that is
unavailable from one that is merely not yet chosen.

Retry is not safe for every failure of every operation kind. A frontend that
cannot tell which decisions apply will either offer a control that does nothing
or hide one that would have worked.

#### Scenario: An item that cannot be retried says so
- **WHEN** a job is parked on a failure whose item cannot be safely retried
- **THEN** the query reports retry as unavailable for that item

#### Scenario: A collision reports its own available decisions
- **WHEN** a job is parked on a collision
- **THEN** the query reports the resolutions available for it, including whether
  a supplied name is accepted

### Requirement: Exhaustive consumers are updated with the contract
Every consumer matching the conflict and error decision types exhaustively SHALL be updated in the same change as those types.
The serialization snapshot and the generated bindings SHALL be regenerated so
that the wire contract and its consumers cannot disagree.

The desktop, CLI and TUI all match these enums. A change that adds a member
without updating them does not compile, and that is the intended safety property
rather than an obstacle to work around.

#### Scenario: The snapshot reflects the new members
- **WHEN** the serialization snapshot test runs after the decision types gain
  their new members
- **THEN** the snapshot includes them and the generated bindings match

#### Scenario: Every exhaustive consumer handles the new members
- **WHEN** the workspace is built after the decision types change
- **THEN** the desktop, CLI and TUI all compile, each handling the new members
  explicitly

### Requirement: A headless caller can answer a parked job
The command surface SHALL let a non-interactive caller answer a parked job
without a graphical frontend, for collisions, failures and read-only questions.

A parked job that only the desktop can answer would make the CLI unable to
complete a transfer the engine is capable of finishing, and the engine is
deliberately frontend-agnostic.

#### Scenario: The CLI resolves a parked collision
- **WHEN** a job parked on a collision is answered through the command-line
  interface
- **THEN** the job resumes according to that decision

#### Scenario: The CLI resolves a parked failure
- **WHEN** a job parked on an item failure is answered through the command-line
  interface
- **THEN** the job resumes according to that decision

#### Scenario: The CLI resolves a parked read-only question
- **WHEN** a job parked on a read-only question is answered through the command-line
  interface
- **THEN** the job resumes according to that decision

### Requirement: Destination search and resolution are typed, side-effect-free observations
The API SHALL expose destination-mode folder search and destination resolution through core dispatch.

The results SHALL use plain serializable shapes carrying:
- stable favorite or result identity;
- the typed destination;
- the display form;
- the editable destination text;
- the typed availability;
- the query generation; and
- total or more information.

Errors SHALL be typed: invalid limit, oversized query, unknown ID, stale result and the store-load errors. Both observations SHALL require a live workspace and SHALL return typed `NoWorkspace` otherwise. Neither SHALL create a job, write to any store or change workspace state.

#### Scenario: Availability is data, not text
- **WHEN** a caller resolves a disconnected remote favorite as a destination
- **THEN** the result carries a typed not-connected availability with the saved connection's identity, rather than only a message string

#### Scenario: Repeated observation has no side effects
- **WHEN** destination search and resolution run repeatedly
- **THEN** the queue, the favorite store, recent folders, connections and every pane are unchanged

#### Scenario: Workspace is required
- **WHEN** destination search or resolution is queried without a workspace
- **THEN** dispatch returns typed `NoWorkspace`

### Requirement: Bounded favorite pages carry cached destination observations
Each emitted `HotlistEntry` SHALL carry an optional typed transfer destination computed by core from current in-memory favorite and mount/connection state. Core SHALL compute this data only for the emitted page, without provider, metadata, listing, store or network I/O. Existing Hotlist query shapes, bounds, saved order, groups and store-revision semantics SHALL remain unchanged; the persisted favorite record and store schema SHALL remain unchanged.

The desktop drop menu SHALL make its 50-row page usable from that single Hotlist response without per-entry bridge queries. A legacy row without destination data SHALL decode as absent and SHALL be refused with an actionable matching-core message. Actual drop SHALL still resolve the current stable favorite ID and validate the confirmed transfer afresh.

#### Scenario: One bounded page supplies current destination availability
- **WHEN** the drop menu requests 50 favorites from a collection of 1,000, including after a cached remote mount changes
- **THEN** one response contains the requested saved-order entries and their current typed destinations, no per-entry bridge calls or provider work occur, and no workspace or store state changes

### Requirement: A confirmed request submits its recorded source set
The API SHALL let a confirmed transfer request carry its recorded source set together with the confirmed destination. The source set is either a pane chosen set recorded through the existing bounded capture, or explicitly dropped items. Core SHALL submit exactly those sources through the existing operation engine. Existing conflict, error, progress and undo semantics SHALL apply, and no new operation kind or queue path SHALL be introduced.

A source set above the existing handoff bounds SHALL be refused with a typed limit error before any job exists. The bounds are 16,384 entries and 8 MiB of encoded paths. Recording a source set SHALL perform no metadata I/O.

#### Scenario: Exactly the recorded sources are transferred
- **WHEN** a request recorded three files from the left pane and is confirmed with a favorite's destination
- **THEN** one job copies exactly those three files into that destination, regardless of the left pane's selection at confirmation time

#### Scenario: Oversized source set is refused before a job exists
- **WHEN** a dropped source set exceeds the handoff entry or byte bound
- **THEN** a typed limit error is returned and no job is created

### Requirement: A dropped folder can be added as a favorite
The favorite Add action SHALL accept exactly one explicitly dropped folder location, either a Quickthorn row or an external OS path. It SHALL confirm that the location is a folder before saving:
- For a Quickthorn row, the check SHALL use the row's listed kind, with no I/O.
- For an external path, the check SHALL use one metadata read performed off the workspace critical path.

After the check, the ordinary favorite Add semantics SHALL apply:
- an already-saved target reveals its existing record;
- an unsaved remote first completes the shared save-connection flow;
- an unsupported route is refused with a typed reason.

More than one location, a file, or a location that no longer exists SHALL be refused with a typed reason. Such a refusal SHALL NOT change the store.

#### Scenario: A dropped external folder is saved
- **WHEN** one external folder path is added through this action
- **THEN** after one metadata read confirms it is a folder, a favorite is persisted and a fresh store load returns it

#### Scenario: A dropped file is refused
- **WHEN** the dropped location is a file or more than one location is supplied
- **THEN** a typed refusal is returned and the store revision is unchanged

### Requirement: Favorites-as-destinations contracts are headless and snapshot-guarded
A headless caller SHALL be able to drive each of these through the shared command surface:
- destination search;
- destination resolution;
- source-set recording;
- confirmed submission; and
- dropped-folder Add.

Preparing a request SHALL be observably free of jobs. The serialization snapshot and generated desktop bindings SHALL be regenerated in the same change. Every exhaustive consumer in the desktop, CLI and TUI SHALL handle the new shapes explicitly.

#### Scenario: Preparing creates nothing and confirming creates one job
- **WHEN** the CLI resolves a favorite as a destination, records a pane's chosen set, inspects the queue, and then submits the confirmed request
- **THEN** the queue was empty after preparation, and after submission exactly one job lands the recorded files' bytes in the favorite's folder

#### Scenario: The snapshot reflects the new shapes
- **WHEN** the API snapshot test runs after these shapes are added
- **THEN** the snapshot includes them and the generated desktop bindings match

### Requirement: The quick-menu view is a typed bounded observation
The API SHALL expose the quick-menu view for an explicitly captured pane/tab. Its result SHALL contain the store revision, ordered typed sections (Ungrouped favorites, named group, Recent, Suggested), rows with stable result identity, favorite ID where applicable, label, display path, source, optional slot digit and the live chords bound to that favorite, the complete slot map, favorites total/shown/omitted counts, and a store state of loaded, empty or unavailable with its diagnostic. The result SHALL never exceed 12 favorite rows, 5 recent rows and 5 suggested rows. The observation SHALL require a live workspace and return typed `NoWorkspace` otherwise. A stale or closed captured tab SHALL return the typed stale-target result used by folder activation.

#### Scenario: Unavailable store still returns recents
- **WHEN** the favorites store failed to load and session recents exist
- **THEN** the quick-menu result reports the unavailable state with its diagnostic, contains no favorite rows, and still returns the Recent section

#### Scenario: Workspace is required
- **WHEN** the quick-menu view is queried without a workspace
- **THEN** dispatch returns typed `NoWorkspace`

### Requirement: Pane chrome observations carry the saved-folder state
Pane chrome observations SHALL include an optional saved-folder field for the active tab: none, saved (first matching favorite ID, label, optional group name, count of further matches), or unavailable. The field SHALL be additive and absent-means-none for older readers. Changes to favorites or navigation SHALL be observable through the existing pane invalidation events without per-query store reads.

#### Scenario: CLI observes the saved state
- **WHEN** quickthorn-cli navigates the left pane to a saved folder and queries its pane chrome
- **THEN** the record carries the favorite's ID and label, and navigating elsewhere yields none

### Requirement: Rebinding and command listings carry binding arguments
`RebindKey` SHALL accept an optional `args` value; an omitted value SHALL keep the existing argument-free behavior and wire compatibility. `Query::Commands` SHALL keep its chord list unchanged and SHALL add, per chord, the binding's arguments and, for favorite bindings, a resolved target of label and ID, missing, needs-repair or unavailable. `KeymapRebound` SHALL additively report displaced commands with their arguments and resolved targets. A read-only binding preview query SHALL return the conflict audit for a chord and proposed binding without writing anything. Schema snapshots, generated desktop types and the API version narrative SHALL be updated together.

`Execute` SHALL additionally accept an optional `binding_chord` for the actual resolved key sequence, defaulting to none for old requests. Core SHALL normalize this diagnostic origin with its chord grammar and preserve the underlying typed error kind and favorite ID while naming the triggering chord. Origin SHALL NOT cause command/target re-resolution or a second active-pane capture and SHALL NOT authorize binding writes. Ordinary API or palette execution SHALL NOT invent a chord origin. Runtime bound-chord fields SHALL live on observed `HotlistEntry`, `FolderSearchRow` and quick-menu rows, leaving persisted `FavoriteRecord` and store schema unchanged.

#### Scenario: Old rebind requests still work
- **WHEN** a client sends `RebindKey` with only `chord` and `command`
- **THEN** it deserializes and behaves exactly as before this change

#### Scenario: Listing distinguishes the picker chord from favorite chords
- **WHEN** `Ctrl+D` opens the picker and `Alt+Shift+1` is bound to favorite `Quickthorn`
- **THEN** the `hotlist.go` entry lists both chords, with no arguments for `Ctrl+D` and `Quickthorn`'s ID and label for `Alt+Shift+1`

#### Scenario: Preview never writes
- **WHEN** a binding preview is requested for an occupied chord
- **THEN** the displaced bindings are returned and the user overrides file and composed keymap are unchanged

### Requirement: Place records cross the API as bounded typed data
Favorite observations and folder-search results SHALL carry each record's kind. A single-folder record SHALL carry its one typed target. A pair SHALL carry its left and right typed targets. Each target SHALL carry its optional view preset as typed fields: sort key and direction, filter, hidden-entry visibility and cursor landing.

Group observations SHALL expose the number of entries eligible to open as tabs. Mutation arguments that create or edit pairs or presets SHALL carry the expected store revision. They SHALL be validated by the same bounds as the store.

Public values SHALL contain no credentials. Consumers SHALL NOT fabricate mount paths for remote sides.

#### Scenario: CLI and desktop read the same pair
- **WHEN** the CLI adds a pair with a preset on its right side and a fresh desktop queries favorites
- **THEN** both observe the same record ID, kind, sides, targets and preset through their wire contracts

#### Scenario: Oversized preset is refused at the boundary
- **WHEN** a mutation carries a preset filter above 256 UTF-8 bytes
- **THEN** the API returns the store's typed field error, and no mutation is applied

### Requirement: Place activation outcomes and Undo receipts are typed and bounded
Pair activation results SHALL report each side as opened, reused, pending connection, failed with a typed cause, or stale, together with the affected tab IDs. Group activation results SHALL report each of at most 16 attempted entries by record ID with the same outcome kinds or a typed skip reason. Entries not attempted SHALL be summarized by count.

Results SHALL state whether an Undo-open receipt is available. Undo-open results SHALL report each affected tab as closed, returned through history, left because it changed, or already gone.

The following SHALL be distinct typed errors:
- a pair side failing validation
- a missing side argument in pick-only resolution
- a group exceeding the tab limit, carrying the eligible count and the limit
- an empty group
- nothing to undo
- a stale capture

Connection acceptance SHALL remain distinct from listing success.

#### Scenario: Truncated group reports counts
- **WHEN** a group with 20 eligible entries is opened with truncation accepted
- **THEN** the result lists 16 per-entry outcomes and reports 4 entries not attempted, without enumerating the remaining records

#### Scenario: Pending remote side is not success
- **WHEN** a pair's remote side has been accepted but its listing has not completed
- **THEN** that side is reported as pending connection, not as opened

### Requirement: Place wire changes update every consumer deliberately
Adding record kinds, presets, activation outcomes and Undo open SHALL follow the repository's API compatibility and versioning narrative. Schema snapshots, generated desktop types, CLI grammar and output, and exhaustive TUI consumers SHALL be updated in the same change. A consumer built only for single-folder favorites SHALL NOT be left to misread a pair as a folder.

#### Scenario: Exhaustive consumers handle pairs
- **WHEN** the updated TUI and CLI read a collection containing a pair
- **THEN** each presents or prints the pair's two sides without panicking and without treating either side as the record's only target

### Requirement: Alias path outcomes are typed observations
The API SHALL expose alias-path classification and resolution inside 8b's folder query and pick-only results. A result SHALL carry the stored alias spelling, the favorite ID, the display form of the rest, the typed destination, the display form of the destination, directory intent and the store revision. The API SHALL expose bounded alias completion windows with a more flag, and these typed errors: unknown alias (entered name, at most 5 suggestions with IDs, literal-name hint); alias unavailable (cause); invalid alias path (reason: empty, too long, forbidden character, escapes target, or unsupported separator); target needs repair (favorite ID and cause); not a folder destination (favorite ID); stale resolution (expected and current revision). Frontends SHALL submit entry text and render core's classification. They SHALL NOT decide for themselves whether text is an alias path. Public values SHALL contain no credentials. These observations SHALL require a live workspace, except the read-only resolution used by `quickthorn-cli` one-shot commands. Without a workspace they SHALL return typed `NoWorkspace`.

#### Scenario: Frontends agree because core classifies
- **WHEN** the desktop and the TUI submit the same entry text `@proj/src` against the same store revision
- **THEN** both receive an identical typed classification, destination and display form from core

#### Scenario: Unknown alias carries actionable data
- **WHEN** `@lo` is resolved and aliases `logs` and `local` exist
- **THEN** the typed error names `lo`, lists both favorites with IDs and includes the `./@lo` literal hint

`ResolvedAliasPath.existing_tabs` SHALL carry cached typed `FolderExistingTab` matches bounded by workspace tab count. Matching SHALL use the same typed folder identity and route eligibility as ordinary folder search, without provider I/O, search candidate construction or alias index rebuilds. Pure workspace-free alias resolution SHALL leave it empty. Native child completion results and stale current resolutions SHALL carry matches for their own exact typed target, never inherited parent or previously displayed target matches. Missing fields SHALL decode as empty; empty fields SHALL be omitted on serialization under the existing API v2 compatibility policy.

#### Scenario: Alias tab observations survive the wire without changing legacy omission
- **WHEN** a resolved alias carries matching pane, tab ID and route generation, or a legacy result omits the field
- **THEN** the typed observations roundtrip exactly, and the omitted field decodes empty and stays omitted on serialization

### Requirement: Alias wire changes update every consumer deliberately
The alias additions to 8b's folder query, pick-only, completion and error shapes SHALL be introduced with a compatibility and version narrative in the repository's API versioning mechanism. The same change SHALL update the committed schema snapshot, generated desktop types, CLI output and exhaustive TUI matches. Existing 8b result and error variants SHALL keep their meaning. A consumer that predates alias results SHALL NOT be sent `@alias` text in place of a typed destination.

`Query::ValidateTransfer` SHALL accept an optional alias expectation carrying a selected picker's displayed exact typed identity, including native completion names. Core SHALL validate that expectation against retained completion provenance and the current alias snapshot; it SHALL NOT select a native path by matching raw display text to a cache entry. Omitting this field SHALL preserve the existing request wire and ordinary validation behavior.

#### Scenario: Snapshot changes only deliberately
- **WHEN** the alias result, completion and error shapes are added
- **THEN** the schema snapshot test fails until the snapshot is updated in the same change, and the generated TypeScript matches it

### Requirement: The wire marks the parent entry
`Row` SHALL carry a boolean flag identifying the parent entry, so no consumer
distinguishes it by matching the literal name `".."`. The flag SHALL default to
false for every enumerated entry, keeping the addition backward-compatible for
readers that ignore it. The window SHALL remain a homogeneous array of `Row` —
the parent entry SHALL NOT be a separate variant or a sibling field — so
virtualization, cursor arithmetic and drag sources keep operating on one row
type. The addition SHALL be recorded by the schema snapshot guard like every
other wire change.

#### Scenario: The flag is present and false for enumerated entries
- **WHEN** a bounded window is read over a directory
- **THEN** every content row reports the flag as false, and only the parent entry reports it true

#### Scenario: A consumer never needs the name to identify it
- **WHEN** a consumer must exclude the parent entry from an operation
- **THEN** the flag is sufficient to identify it, and the entry's rendered name is presentation rather than protocol

#### Scenario: The addition is snapshot-guarded
- **WHEN** the schema snapshot is regenerated
- **THEN** the new field appears in the recorded snapshot and the guard fails on an unrecorded change

### Requirement: The window reports whether it leads with the parent entry
`WindowResult` SHALL carry a boolean `has_parent_entry`, defaulting to false,
that is true exactly when view index 0 of the window's view is the pinned
parent entry. Because `total` counts content entries only, the view length a
consumer sizes for SHALL be `total` plus one when `has_parent_entry` is true.
Every other index the window contract carries — the requested offset,
`cursor_index`, range endpoints and reveal targets — SHALL be a view index that
counts the parent entry. Find-results windows SHALL always report false.

#### Scenario: A non-root window reports the extra row
- **WHEN** a window is read over a non-root directory containing nine entries
- **THEN** `has_parent_entry` is true, `total` is nine, and a window starting at offset zero returns the parent entry followed by the content rows

#### Scenario: Root and find windows report none
- **WHEN** a window is read over a provider root, or over a find session's results
- **THEN** `has_parent_entry` is false and no row reports the parent-entry flag

### Requirement: Folder suggestion observations are paged and typed
The API SHALL expose a paged folder-suggestions observation through core dispatch. The observation SHALL use a default window of 50 and a maximum of 200. Each record SHALL carry its stable result identity, typed local destination, display path, visit value, last-visit date and score for the current day. The observation SHALL also carry the total, a more flag, the store epoch, and a status that distinguishes effectively enabled, disabled by setting, inactive because a newer version wrote the store, inactive because a corrupt file could not be backed up, and recovered from corruption (with the backup path). Folder-query results SHALL expose the Suggested source and badge through the shared result metadata. The observation and the suggestion commands SHALL require a live workspace and SHALL return typed `NoWorkspace` otherwise. An oversized window SHALL return a typed invalid-limit error without allocating it.

#### Scenario: Status is explicit rather than an empty list
- **WHEN** the suggestions store is inactive because a newer version wrote it
- **THEN** the observation reports that status and reason, not an enabled empty list

#### Scenario: Workspace is required
- **WHEN** the suggestions observation or a suggestion command is dispatched without a workspace
- **THEN** dispatch returns typed `NoWorkspace`

#### Scenario: Window is bounded
- **WHEN** a caller requests 1,000 records
- **THEN** the API returns a typed invalid-limit error, and a request for 200 returns at most 200 records with total and more

### Requirement: Suggestion mutations report typed outcomes
Forget SHALL take a validated local folder path and an exclude flag. It SHALL report forgotten, not present, or forgotten with an exclusion added. Clear all SHALL report the removed count. A settings update that turns suggestions off SHALL report whether files were deleted, or name any file that remains. An update that adds exclusions SHALL report a completed or pending purge. Invalid path, invalid pattern, exclusion limit, lock busy, store inactive and I/O failure SHALL be distinct typed errors, and SHALL leave the live and durable state unchanged. Public values SHALL contain no data beyond the fields defined for the suggestions store.

#### Scenario: Forget of an unknown folder is not an error
- **WHEN** Forget names a valid local folder that has no record
- **THEN** the outcome is not present and no epoch change occurs

#### Scenario: Busy store is reported, not faked
- **WHEN** Clear all cannot acquire the store lock within its bounded wait
- **THEN** it returns a typed busy error, and live suggestions and the file keep their records

### Requirement: Suggestion wire changes update every consumer deliberately
The new observation, commands, settings fields, Suggested source value and media classification SHALL be introduced under the API compatibility narrative in effect at implementation time, with updated schema snapshots, generated desktop types, CLI output, and exhaustive TUI matches in the same change. Consumers that do not render suggestions SHALL treat the Suggested source as an ordinary non-favorite folder result, not as an error.

#### Scenario: Snapshot and generated types agree
- **WHEN** the API schema snapshot tests and desktop type generation run after the change
- **THEN** both include the suggestion query, commands, outcome and status types and the Suggested source value, with no unreviewed snapshot differences

#### Scenario: Unaware consumer stays safe
- **WHEN** a folder result carries the Suggested source to a consumer that has no Suggested styling
- **THEN** it renders and activates the result as a folder destination without panicking

### Requirement: Dynamic target resolution is a bounded typed query
The API SHALL expose a resolve query for a saved favorite ID or an unsaved draft target, with the captured folder context and an explicit flag allowing file-system resolution. The result SHALL carry:
- the canonical template;
- the resolution class (no-I/O or file-system);
- either the resolved typed destination with its display form, or a typed error;
- resolution facts: the local date used, the variable and known-folder names used, the chosen newest child and skipped-entry count, and the repository root;
- the store revision and a request generation.

Typed errors SHALL cover invalid template, undefined variable, empty variable, unavailable known folder, invalid resolved path, no match, too many entries, no repository, unsupported location, no current folder, local-only token, needs resolution, cancelled, and missing folder with its creation plan. Draft results SHALL also report the canonical form after native-input conversion and any variables that are undefined on this machine. A superseded request SHALL be reported as cancelled and SHALL never be merged into a newer result. The query SHALL require a live workspace and SHALL return typed `NoWorkspace` otherwise. Folder search and favorites paging observations SHALL carry dynamic records as their template and class without any resolved path.

#### Scenario: Draft preview reports canonical form
- **WHEN** a frontend resolves the draft `%APPDATA%\Quickthorn\{yyyy}` on Windows with default conversion
- **THEN** the result carries `{env:APPDATA}\Quickthorn\{yyyy}`, the no-I/O class and the resolved path, and the store is unchanged

#### Scenario: File-system class without permission is not resolved
- **WHEN** a `{repo}` favorite is resolved without the file-system flag
- **THEN** the result is needs-resolution with the template and no provider call occurs

#### Scenario: Stale resolve reply is discarded
- **WHEN** a second resolve request supersedes a pending one
- **THEN** the first reports cancelled with its generation and cannot replace the second's result

### Requirement: Dynamic activation and folder creation cross the wire as typed outcomes
Favorite activation arguments SHALL accept an optional expected resolved destination. Activation outcomes SHALL distinguish opened (with template and resolved destination), resolution changed (with the new resolution), each typed resolution error, and missing folder (with nearest existing ancestor, ordered missing segments and creatability). The create-missing-folder command SHALL carry the favorite ID, the expected resolved destination, the captured target and a confirmation flag. Its outcomes SHALL distinguish confirmation required, each created segment with its operation identity, a chain failure with the segments that exist, a stale capture, and opened. The wire changes SHALL follow the repository's API versioning narrative and SHALL update schema snapshots, generated desktop types, CLI grammar and output, and exhaustive TUI consumers together. Public values SHALL contain no environment values beyond the resolved path.

#### Scenario: Snapshot guards the new shapes
- **WHEN** the API schema snapshot test runs after the change
- **THEN** it includes the resolve query, the dynamic target variants, the expected-destination argument and the create-missing-folder outcomes under the bumped API version

#### Scenario: Missing folder carries a creation plan
- **WHEN** activation of a date template finds two missing trailing segments
- **THEN** the outcome lists the nearest existing ancestor, the two segments in order and creatable true, and nothing was created

#### Scenario: Filesystem alias references preserve the existing query protocol
- **WHEN** filesystem alias preview and commit carry DynamicResolutionRef with an intent and generation
- **THEN** the existing explicit favorite query remains the resolution producer, the alias and destination/completion carriers default the optional reference absent, and the bounded retained owner supplies the original capture and permission
- **AND** old literal/no-I/O payloads retain their meaning and missing or unrelated references never authorize provider work

#### Scenario: Group preparation has public cancellation and progress ownership
- **WHEN** a dynamic group activation is prepared with a caller-supplied intent and generation
- **THEN** GroupOpenStatus observes that exact pending or retained terminal invocation without filesystem work, and folders.cancel addresses it while off-lock preparation is running
- **AND** a cancelled completion cannot install group effects or release physical admission before it returns, and a dynamic group without a public invocation identity is refused before work

### Requirement: Project places are exposed through bounded typed observations
The API SHALL add a project places query addressed by pane that returns the pane's project status (disabled, not applicable, pending, none, active, invalid or unavailable), project root and file path when known, a project revision, at most 100 entries with stable identities, labels, groups, relative targets and absolute logical destinations, and at most 16 diagnostics. Folder query results SHALL carry the Project source, project provenance and the invoking pane's project status. A workspace event SHALL signal that a pane's project status or revision changed so frontends re-query instead of receiving entry payloads in the event. The API SHALL add typed errors for link-refused, stale project result, project places disabled and project places unsupported on the route; a missing target SHALL use the existing missing-folder error. These observations SHALL require a live workspace and return typed `NoWorkspace` otherwise. Public values SHALL NOT contain raw file content beyond bounded diagnostic excerpts.

#### Scenario: Invalid project is observable
- **WHEN** a pane's nearest project file is malformed
- **THEN** the project query returns status invalid with the root, file path and bounded diagnostics and zero entries

#### Scenario: Workspace is required
- **WHEN** the project places query is sent without a workspace
- **THEN** dispatch returns typed `NoWorkspace`

#### Scenario: Status change is an invalidation
- **WHEN** discovery for the left pane completes
- **THEN** a project status event names the left pane and carries no place entries

### Requirement: Project place wire additions are additive and snapshot-guarded
The new query, event, result source, provenance fields and error kinds SHALL be additive to the favorites and folder-navigation contracts of `workspace-favorites-navigation`, documented under the repository's API version narrative, and reflected together in schema snapshots, generated desktop types, CLI output and exhaustive TUI matches. Consumers that do not render project results SHALL ignore the Project source without failing.

#### Scenario: Snapshots record the addition
- **WHEN** the API schema snapshot tests run after the change
- **THEN** the snapshots include the project query, event, source value and error kinds and no existing favorite or folder shape changes

### Requirement: Favorite observations expose recorded health and identity status
Paged favorite and folder-search observations SHALL include, for each favorite result, recorded health and an identity status. Health is the last success day, the last failure day and cause, and which outcome is latest; each is absent when nothing is recorded. Identity status is one of: recorded, unsupported with a typed reason, not yet recorded, or not applicable for remote and other non-local targets. Observations SHALL NOT expose raw volume or object keys, and SHALL NOT expose candidate paths outside an activation outcome. These fields SHALL be computed from loaded state without I/O and SHALL be identical across CLI, desktop and TUI.

#### Scenario: Remote favorite reports identity not applicable
- **WHEN** a saved-connection favorite is observed
- **THEN** its identity status is not applicable and its health reflects only recorded outcomes

#### Scenario: Unsupported volume reason is observable
- **WHEN** a favorite on an exFAT volume has been opened successfully
- **THEN** its observation reports identity unsupported with the file-system reason

### Requirement: Relocation outcomes and confirmation are typed wire contracts
Activation results SHALL add typed variants for each outcome: relocation offered (favorite ID, candidate display path, opaque token, expiry), in trash, not found with a limited-coverage flag, ambiguous, volume unavailable, volume mismatch, and lookup timed out. The relocation confirm action SHALL carry the favorite ID, the token, the choice (update-and-open or open-once) and the expected favorites revision. Its results SHALL distinguish a persisted update with an Undo token, an open-once navigation, a stale offer, a revision conflict and a verification failure, and SHALL report connection and listing outcomes as 8b's activation results do. Tokens SHALL be opaque, and frontends SHALL NOT parse them. The additions SHALL be documented as additive to 8b's contract and SHALL update schema snapshots, generated desktop types, CLI output and exhaustive TUI matches together.

#### Scenario: CLI drives relocation end to end
- **WHEN** the CLI opens a renamed favorite, receives an offer and confirms Update and open with the returned token
- **THEN** a subsequent favorites query shows the new target and a listing query shows the new folder's contents

#### Scenario: Stale token is typed
- **WHEN** a confirm action carries a token from an expired offer
- **THEN** the result is the stale-offer variant and neither the store nor any pane changes

### Requirement: Favorites import and export use typed, bounded API contracts
The API SHALL accept an import preview request with a source kind (Total Commander, Double Commander, Explorer Quick Access, GTK bookmarks or Quickthorn favorites file), a file path where the source needs one, an encoding choice and at most 32 variable overrides. The request SHALL be accepted without blocking the workspace. It SHALL return a preview identity that reads as pending, ready or failed. Preview observations SHALL be paged windows of candidates, 50 by default and 200 at most, with an optional status filter. Each observation SHALL report counts by status, the source digest, the store revision, the options used and whether the store limits are exceeded. A workspace SHALL hold at most one pending import preview. Starting a new preview or cancelling SHALL discard the previous one, and a discarded identity SHALL return a typed stale-preview error. Apply SHALL name the preview identity and expected store revision, plus explicit candidate selections or exclusions. It SHALL return the created favorite and group IDs, the new revision and Undo availability. Otherwise it SHALL return a distinct typed error for stale preview, revision conflict, limit exceeded, nothing selected, no store or store load failure. Export SHALL accept a format (Quickthorn favorites file or GTK bookmarks), a destination path and an overwrite confirmation. It SHALL return counts written and dropped, or a typed destination-exists, forbidden-destination or I/O error. No import or export value SHALL contain credentials. All of these calls SHALL require a live workspace and SHALL otherwise return typed `NoWorkspace`. Wire changes SHALL update the schema snapshots, generated desktop types, CLI output and exhaustive TUI consumers together.

Ambiguous candidates SHALL expose their matching-connection count in candidate observations. The complete matching connection IDs SHALL be available through a separate preview-bound `FavoritesImportConnectionMatches` query, paged 50 by default and 200 at most. Candidate pages SHALL NOT duplicate complete ambiguity ID sets into every row. The matching query SHALL read only the cached ready preview, preserve deterministic ID order, reject discarded identities with the typed stale-preview result, and use the same live-workspace and invalid-limit rules. Source-wide reports SHALL contain at most 10,000 items; repeated numeric removal observations SHALL be aggregated while preserving their full totals in `note_counts`. If other source reports still exceed the response bound, preview SHALL fail with a typed limit error and no partial ready observation.

#### Scenario: Dense ambiguity details remain paged
- **WHEN** many source candidates match the same large saved-connection set
- **THEN** ordinary candidate pages carry counts, and paging the matching-ID query retrieves every ID without repeating the complete set in each candidate row

#### Scenario: Large preview is paged
- **WHEN** a preview has 2,000 candidates and a frontend requests offset 1,900 with length 200
- **THEN** it receives the last 100 candidates together with total counts, and requesting length 500 returns a typed invalid-limit error

#### Scenario: Replaced preview cannot be applied
- **WHEN** a second preview starts before the first is applied and apply names the first preview
- **THEN** apply returns a typed stale-preview error and the store is unchanged

#### Scenario: Explorer preview reports pending, then ready
- **WHEN** an Explorer Quick Access preview is requested on Windows
- **THEN** the request returns immediately with a pending preview identity, and a later observation reports ready candidates or a typed failure

### Requirement: Transfer facts separate skipped work and measured file rates
Progress SHALL add an optional skipped-byte-work fact and timing SHALL add an optional measured files-per-second fact. Missing legacy fields SHALL deserialize as unavailable. Existing transferred counters and job states SHALL retain their meanings. Schema snapshots, generated bindings and CLI/desktop/TUI consumers SHALL change together; rates SHALL remain engine-owned.

#### Scenario: Old transfer facts remain readable
- **WHEN** a legacy observation or progress record lacks the additive fields
- **THEN** readers retain existing facts and report the new facts unavailable rather than guessing zero

### Requirement: Listing windows identify initial directory-read progress
`WindowResult` SHALL expose optional `initial_read_count`, a nonnegative landed-entry count independent of filters and hidden-entry visibility, while an uncached initial directory enumeration is active. It SHALL be absent for terminal reads, refreshes backed by a successfully completed snapshot, bare table windows and Find results. Missing fields from older producers SHALL decode compatibly. Partial rows SHALL remain queryable and bounded through the headless API.

#### Scenario: Initial and cached windows are distinguishable
- **WHEN** clients query a streaming first read and a streaming refresh of a complete snapshot
- **THEN** only the first read carries an initial-read count, including zero before any entries land

#### Scenario: Legacy windows remain readable
- **WHEN** a window lacks the new field
- **THEN** it decodes successfully and consumers can retain their existing presentation behavior

#### Scenario: Terminal reads clear initial progress
- **WHEN** a read completes, fails or is cancelled
- **THEN** it carries no active initial-read count and preserves its existing lifecycle/error facts

### Requirement: Quick-search and selection-feedback observations remain bounded
The public API SHALL expose shared filename-search commands and bounded per-tab search/selection-anchor facts needed by desktop and TUI. New observation fields SHALL be additive and compatible with older payloads. Search, cursor and mark effects SHALL be reachable through the headless CLI; no observation SHALL contain a full listing or full selected-name set merely for frontend prediction.

#### Scenario: Shared commands produce observable domain effects
- **WHEN** a headless client submits filename-search text or cycles a match
- **THEN** a bounded window reports the resulting cursor and search state, with marks/filter unchanged

#### Scenario: Legacy payloads and bounds
- **WHEN** a client reads an older payload or a large selected directory
- **THEN** missing new fields decode compatibly and window payloads remain bounded

### Requirement: Conditional conflict answers and pane source identities cross the shared boundary
The shared frontend API SHALL expose OverwriteOlder as a conflict policy and decision, optional availability for that answer, and an optional source identity on bounded pane chrome that matches the corresponding listing/find window. Missing optional values from older observations SHALL remain readable and SHALL NOT authorize the new answer. Existing enum values and journal decisions SHALL retain their meaning. All shipped frontends SHALL consume the updated contract together; older clients are not promised support for the new enum value.

#### Scenario: Legacy observation remains readable
- **WHEN** an observation omits conditional availability or chrome source identity
- **THEN** it still deserializes and the frontend does not invent support for OverwriteOlder

#### Scenario: Current pane identity is coherent
- **WHEN** current core returns pane chrome for a directory or fed find session
- **THEN** its source identity matches that session's bounded listing window

### Requirement: API exposes bounded diff and directory-sync queries and commands
`quickthorn-api` SHALL expose additive commands (`panel.compare_dirs`, `compare.files`, `sync.start`, `sync.cancel`, `sync.set_action`, `sync.preview`, `sync.apply`), bounded queries (`Query::DiffWindow`, `Query::SyncWindow`), and progress/completion events, guarded by the API schema snapshot.

#### Scenario: API snapshot covers compare, diff, and sync contracts
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the bounded diff and sync query/command types match the committed snapshot

### Requirement: API exposes viewer regex search and bounded rich-preview snapshots
`quickthorn-api` SHALL expose additive `regex` search parameters on viewer search
commands, additive syntax span kinds (`key`, `type`, and `operator` alongside
`keyword`, `comment`, `string`, and `number`), and bounded response types for
Markdown blocks, CSV/TSV table windows, PDF page previews/navigation, structured
key-value previews, and formatted syntax-highlighted text previews (with typed
fallback reasons), all guarded by the API schema snapshot and regenerated
desktop bindings.

#### Scenario: API snapshot covers viewer regex and rich-preview contracts
- **WHEN** API schema snapshot tests run
- **THEN** the additive viewer search, syntax span kinds, and rich-preview shapes
  match the committed snapshot

### Requirement: API carries create-and-open flag and setting
`quickthorn-api` SHALL expose optional `open_in_editor` on `file.create` arguments and `open_created_file_in_editor` on `ToolsSettingsSnapshot` and `Command::UpdateSettings`, maintaining backward compatibility for callers omitting these fields.

#### Scenario: Schema snapshot reflects additive ergonomics fields
- **WHEN** `quickthorn-api` contract snapshot tests run
- **THEN** the updated `ToolsSettingsSnapshot` and `UpdateSettings` shapes match the committed snapshot

### Requirement: API carries archive-search criteria and archive coverage counters
`quickthorn-api` SHALL expose additive `search_archives` and `max_archive_depth` fields on `FindCriteriaSnapshot` / `find.start` arguments, plus archive inspection and skipped-archive counters on `FindProgress` / `FindCoverage`, guarded by the API schema snapshot.

#### Scenario: API snapshot covers archive-search Find fields
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the updated Find criteria and coverage shapes match the committed snapshot

### Requirement: Space-usage events are invalidation-shaped
The frontend API SHALL expose `Event::SpaceUsageChanged { generation }` when the retained space-usage scan's state changes. The event MUST be global: it MUST NOT invent a pane or tab, and MUST carry no paths, sizes or progress figures. A consumer that misses it MUST be able to recover the current state by querying the windows it shows. Events SHALL be coalesced to at most four per second, plus one when the scan finishes, is cancelled, or is cleared. The JSON Schema snapshot and generated desktop types SHALL guard the additive event shape.

#### Scenario: Progress emits a query address, not data
- **WHEN** a running scan finishes another directory
- **THEN** the next emitted event carries only a newer monotonic generation, and a window query returns the updated usage decoration

#### Scenario: A missed event is recoverable
- **WHEN** a consumer discards every `SpaceUsageChanged` event and queries a covered window after the scan finished
- **THEN** the window reports the final usage state

### Requirement: API exposes ChangeAttributes, SplitFile, and CombineFiles commands
`quickthorn-api` SHALL expose additive `ChangeAttributesArgs`, `SplitFileArgs`, `CombineFilesArgs`, and provider attribute-capability flags in `LocationCapabilities`, guarded by the API schema snapshot.

#### Scenario: API snapshot covers attributes and split/combine commands
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive command and capability shapes match the committed snapshot

### Requirement: API exposes multi-rename presets and external-editor override commands
`quickthorn-api` SHALL expose `Query::MultiRenamePresets`, `MultiRenamePresetSnapshot`, preset save/load/delete commands, `file.multi_rename.edit_names_begin` / `edit_names_import`, and optional `explicit_names` override support on preview/apply, guarded by the API schema snapshot.

#### Scenario: API snapshot reflects multi-rename presets and override fields
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive multi-rename preset and override shapes match the committed snapshot

### Requirement: The wire carries the command dock surface
`quickthorn-api` SHALL carry, transport-neutrally, the dock's commands:
submit a line for a pane (with an optional destructive confirmation), submit a
line to the external terminal, stop a run, forget a history entry, and clear
history. It SHALL also carry these queries: dock state for a pane (prompt folder
display, local-or-not, resolved shell and grammar, current run summary), insert
text (name, path, or folder) for a pane, the bounded list of recent runs, a
bounded output window for a run (offset and limit, lines with stream marker,
dropped-earlier flag), history for a pane (prefix and limit), and completion for
a line and caret. Submitting a line SHALL return a typed outcome: run started
(run id), navigated (new pane path), palette handoff (query text), or empty.
Refusals SHALL be typed wire errors: confirmation required (matched pattern),
no local folder, shell not found, too many runs, and not found.

#### Scenario: Submit returns a run id over the wire
- **WHEN** a client sends the submit command for a local pane with `git status`
- **THEN** the response is the run-started outcome carrying a run id that the runs query lists

#### Scenario: Confirmation refusal is data
- **WHEN** a client submits `rm -rf build` without confirmation
- **THEN** the response is a typed confirmation-required error carrying the matched pattern, not free text only

### Requirement: Run events are invalidation-shaped
The API SHALL emit a run-updated event carrying only the run id and a monotonic
generation whenever a run's state or output changes. Output-change events SHALL
be coalesced to at most one per run per 100 ms. A state change (started,
exited, stopped, failed) SHALL always be emitted, never coalesced away. Consumers
re-query the runs list or output window to catch up.

#### Scenario: Exit is always notified
- **WHEN** a run prints a line and exits within the same 100 ms interval
- **THEN** a run-updated event is emitted after the exit, and a runs query issued after it reports the exit code

### Requirement: The command dock API addition is snapshot-guarded
The `quickthorn-api` JSON Schema snapshot SHALL include the dock commands, queries,
outcomes, errors and event. The generated desktop frontend types SHALL be
refreshed from that snapshot in the same change. Any unreviewed difference
between the Rust API, the committed schema and the generated frontend types MUST
fail their existing gates.

#### Scenario: Dock shapes appear in every contract
- **WHEN** the API snapshot and generated desktop types are inspected
- **THEN** both contain the dock submit command, run-updated event and output window query with the same shapes

### Requirement: Index-assisted find crosses the API as bounded typed data
`quickthorn-api` SHALL add the following, each additive and defaulted so that older payloads read as `off`/walk: an optional `index` field (`FindIndexMode`: `off`, `auto`, `require`) on find criteria and drafts; a per-root `FindSource` (`walk`, or `index` with backend id, freshness, at most 16 omission notes, stale-entry count and limit flag) and a typed fallback reason on `FindQueryInfo` roots and `FindStatus`; a complete-from-index outcome distinct from a complete folder search; `Query::FindIndexStatus { roots, refresh }` returning the probe and per-root coverage for at most 16 roots; and a typed `IndexUnavailable { root, reason }` error. The schema snapshot SHALL be updated deliberately in the same change, and CLI, desktop and TUI consumers SHALL be updated together.

#### Scenario: Snapshot covers the index shapes
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the new criterion, source, outcome, query and error shapes match the committed snapshot

#### Scenario: Older criteria payload defaults to off
- **WHEN** a criteria payload without `index` is deserialized
- **THEN** the field resolves from the setting at submission and the recorded query reports the resolved mode

### Requirement: Folder tree windows cross the API as bounded typed data
`quickthorn-api` SHALL expose `Query::FolderTree { view, offset, len }`, where `view` is `Shared`, `Side(left|right)` or `Tab(tab_id)`, returning a window of at most 256 visible rows. Each row SHALL carry an opaque node id, name, path, depth, kind (`folder`, `archive`, `link`), hidden flag, state (`not_loaded`, `loading` with phase, `expanded`, `collapsed`, `no_subfolders`, `truncated` with omitted count, `failed` with a typed error, `unavailable` with a typed reason), whether it is the followed folder, and whether it holds the tree cursor. The result SHALL also carry the total visible rows, generation, root label and route, followed pane or tab, cursor index, focused flag, pending load count, and a typed `no_folder_tree` state when the followed route is not a folder route. Tree commands SHALL accept a view and a node id or `path`. `Event::FolderTreeChanged { view, generation }` SHALL be invalidation-shaped. All additions SHALL be additive and guarded by the schema snapshot.

#### Scenario: Tree window respects its bound
- **WHEN** a consumer requests `FolderTree` with `len = 1000`
- **THEN** the result holds at most 256 rows and reports the full visible total

#### Scenario: Tree event carries no rows
- **WHEN** a node finishes loading
- **THEN** the bus emits `FolderTreeChanged` with the view and new generation and no row data, and the consumer re-queries its window

#### Scenario: Snapshot covers the tree contract
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the `FolderTree` query, result, row, view, node state and event shapes match the committed snapshot

### Requirement: Transfer options and speed-limit control cross the wire as bounded typed data
The frontend API SHALL add these items additively:
- `TransferOptions` (`filter` with `include` / `exclude_files` / `exclude_folders` / `match_case`, `verify`, `speed_limit`) on Copy, Move and their exact-target and captured-destination submissions;
- a `ParseTransferFilter` query that returns the typed filter or a typed error for the dialog's live interpretation;
- a `SetJobSpeedLimit { job, limit }` command with typed refusals (out of range, terminal job, not a transfer);
- job observation fields for filter counts, verified and verify-failed counts, effective per-job and global limits, and a waiting-on-limit flag;
- per-file `verifying` phase and `verified` / `verify_failed` outcomes;
- item failure kinds `verify_mismatch`, `verify_unreadable` and refusal `verify_unavailable`;
- `transfer.verify` and `transfer.speed_limit` as optional fields of the settings query and `UpdateSettings`.

Pattern lists SHALL stay within the filter caps. No field SHALL grow with job size. Omitted options SHALL mean today's behaviour. The schema snapshot SHALL be updated deliberately, with the API version narrative noting the additions. Desktop TypeScript types SHALL be regenerated from it.

#### Scenario: Omitted options keep old submissions valid
- **WHEN** a client sends a Copy submission without `TransferOptions`
- **THEN** it is accepted and runs unfiltered, unverified and unlimited

#### Scenario: Speed-limit command is typed end to end
- **WHEN** `SetJobSpeedLimit` names a completed job
- **THEN** the reply is a typed terminal-job refusal, not a string error

#### Scenario: Snapshot guard covers the additions
- **WHEN** the API snapshot tests run
- **THEN** the new types, fields, query, command and error kinds appear in the reviewed snapshot

### Requirement: Window rows carry a semantic file colour
`Row` SHALL carry an optional `file_color { slot, rule_id }`. `slot` SHALL be one of the `FileColorSlot` values `red`, `orange`, `yellow`, `green`, `teal`, `blue`, `purple`, `pink`, `muted`, and the wire MUST NOT carry raw colour values. `WindowResult` SHALL carry an optional `file_colors_recheck_at` in Unix seconds. Both fields SHALL be omitted when absent, so an older consumer that ignores them keeps its current behaviour. Find-results windows SHALL carry the same decoration for their rows. The parent entry SHALL never carry a file colour.

#### Scenario: Matching row reports its slot and rule
- **WHEN** a rule `archives` with slot `orange` matches `a.zip` and a window covering it is requested
- **THEN** that row carries `file_color = { slot: "orange", rule_id: "archives" }` and other rows omit the field

#### Scenario: Snapshots guard the additions
- **WHEN** the API snapshot suite runs
- **THEN** `FileColorSlot`, `Row.file_color` and `WindowResult.file_colors_recheck_at` appear in it

### Requirement: Colour rules are queried, previewed and replaced through typed contracts
The API SHALL expose `Query::FileColorRules`, which returns the ordered rules, the store revision, the load status (`missing`, `loaded`, or `load_failed` with path and message), and the limits. It SHALL expose `Query::FileColorPreview { rules, tab, offset, len }`, which evaluates a draft rule set against a tab's current window with `len` at most 200, without enumeration or I/O, and returns per-row slot and rule id plus validation issues. It SHALL expose `Command::SetFileColorRules { expected_revision, rules, dry_run, replace_unloadable }`, which validates with the loader's rules and replaces the ordered list atomically. Validation failures SHALL be typed and carry the rule index, id, field, message and fix. A stale revision SHALL produce a typed conflict. A successful non-dry-run write SHALL emit `Event::FileColorsChanged { revision }`, which is invalidation-only: consumers re-query their windows and the rules. All variants SHALL be transport-neutral and covered by the snapshot gate.

#### Scenario: Dry run validates without writing
- **WHEN** `SetFileColorRules` arrives with `dry_run = true` and a valid rule list
- **THEN** the result reports the would-be revision and the stored rules, the file and revision are unchanged, and no event is emitted

#### Scenario: Typed validation error
- **WHEN** `SetFileColorRules` carries a rule with `min_size = "2 GiB"` and `max_size = "1 GiB"`
- **THEN** the command fails with a typed error naming that rule's index and id, both fields, and a fix, and nothing is written

#### Scenario: Preview is bounded and side-effect free
- **WHEN** `FileColorPreview` is requested with `len = 500`
- **THEN** at most 200 rows are returned, no provider call is made, and stored rules are unchanged

#### Scenario: Change event invalidates windows
- **WHEN** rules are saved successfully
- **THEN** `FileColorsChanged` is emitted with the new revision and carries no rows or rules

### Requirement: Trash routes and inventory windows cross the API as bounded typed data
`quickthorn-api` SHALL add `PaneRoute::Trash` and a trash inventory window query. The query SHALL accept pane, tab, offset, length, sort and filter. It SHALL default to 64 rows, allow at most 256, answer length 0 with a count only, and reject oversized requests with a typed error. A window SHALL carry the following:
- the inventory generation and the total count;
- the `truncated` flag and the total number seen;
- the per-source statuses;
- the platform support state and its reason;
- the rows. Each row has a key, display name, original location or null, deletion time as UTC seconds or null, size in bytes or null, kind, and source.

Native name arrays and payload paths SHALL NOT cross the API. File-window queries against a Trash route SHALL return the typed not-file-route result. Events SHALL remain invalidation-shaped.

#### Scenario: Schema snapshot covers Trash
- **WHEN** the `quickthorn-api` schema snapshot tests run
- **THEN** the updated `PaneRoute`, trash window query and row shapes match the committed snapshot

#### Scenario: File window on Trash is refused
- **WHEN** a legacy file-window caller targets a tab showing Trash
- **THEN** it receives the typed not-file-route result

### Requirement: Trash actions and refusals are typed wire contracts
The `trash.open`, `trash.restore`, `trash.restore_to`, `trash.purge` and `trash.empty` commands SHALL take a bounded capture of pane, tab, inventory generation and selection revision, rather than arrays of item keys. `trash.restore_to` SHALL additionally carry a captured destination folder. `trash.purge` and `trash.empty` SHALL carry the `confirmed` flag.

Refusals SHALL be typed, as these variants:
- `AlreadyInTrash`
- `ConfirmationRequired` (with permanent wording)
- `StaleInventory`
- `InventoryTruncated`
- `DestinationNotLocal`
- `Unsupported` (with the platform reason)

Per-item job failures SHALL be typed, as these variants:
- `MissingOrSpent`
- `CrossVolume`
- `OriginalVolumeUnavailable`
- `Refused`

Restore-collision parking SHALL report available decisions without Overwrite. The route-union change SHALL update the schema snapshot, the generated desktop bindings, and every exhaustive desktop, CLI and TUI consumer in the same change, together with a compatibility narrative.

#### Scenario: Stale capture queues nothing
- **WHEN** `trash.restore` carries a capture whose inventory generation was replaced by a refresh
- **THEN** a typed `StaleInventory` refusal is returned and no job is queued

#### Scenario: CLI and desktop use the same contract
- **WHEN** a CLI workspace runs `exec trash.purge` with the capture from a trash window and without confirmation
- **THEN** it receives the same typed confirmation-required refusal that the desktop receives

### Requirement: The queue window query filters History and reports status counts
The queue window query SHALL accept an optional History filter of a status group (`Problems`, `Completed`, `Cancelled`), a set of operation types and a path text, with the semantics of the engine's History inspection. A History reply SHALL carry the matching total and the number of matching jobs per status group for the current type and path filter. The filter SHALL be ignored for the Active view. An absent filter SHALL behave exactly as before this change, and a consumer that ignores the counts SHALL keep its current behaviour. The window size limit SHALL be unchanged.

#### Scenario: Filtered History window
- **WHEN** a consumer requests a History window with the `Problems` filter and `len = 10`
- **THEN** the reply holds at most 10 jobs, every one with failures, a total of the matching jobs and the per-status counts

#### Scenario: No filter keeps the old reply
- **WHEN** a consumer requests a History window without a filter
- **THEN** the jobs, order and total equal the reply before this change

### Requirement: Job rows carry operation type, paths and retry state
Each job row on the wire SHALL carry, in addition to its existing fields, its operation type group, a display source path (the first source) with the source count, a display destination when the operation has one, the job it retries if any, the newest job that retried it if any, and its retry availability: available with the number of items a retry would cover and the total failures, or unavailable with a typed reason. All additions SHALL be optional for older consumers. Rows read back from older journals SHALL report retry as unavailable with a failure-details-unavailable reason when they had failures.

#### Scenario: A failed copy row offers retry
- **WHEN** a copy finished with three recorded failed files
- **THEN** its row reports type copy, its first source and destination, and retry available for 3 of 3

#### Scenario: A retry links both ways
- **WHEN** job 411 is retried as job 412
- **THEN** job 412's row names 411 as the job it retries and job 411's row names 412 as its newest retry

### Requirement: Retry and reveal are plain-data commands
The API SHALL expose a `RetryFailed { job, dry_run }` command returning the new job id and the covered and total item counts, or the dry-run item list, or a typed refusal (not finished, not in History, nothing to retry, details unavailable, unsupported operation). The command registry SHALL expose `queue.retry_failed { job }` and `queue.reveal { job, which: source | destination, pane? }`. For `source`, reveal SHALL open the parent folder of the job's first source with the cursor on that item. For `destination`, reveal SHALL open the folder the operation wrote into with the cursor on the first source's counterpart there (for a rename, the new name in its folder). By default `source` uses the active pane and `destination` the other pane. Reveal SHALL leave the selection unchanged. When the item no longer exists, reveal SHALL open the nearest existing ancestor folder and report that the item is missing. When the location is unavailable, reveal SHALL fail with a typed error naming it and change no pane. Both commands SHALL appear in the Commands palette and be drivable from `quickthorn-cli`.

#### Scenario: Reveal the source of a copy
- **WHEN** `queue.reveal` is invoked for a finished copy of `C:\Pictures\Lisbon\IMG_1.jpg` with `which = source` while the left pane is active
- **THEN** the left pane shows `C:\Pictures\Lisbon` with the cursor on `IMG_1.jpg` and the selection unchanged

#### Scenario: Reveal a destination that was deleted
- **WHEN** `queue.reveal` is invoked with `which = destination` and the destination folder no longer exists but its parent does
- **THEN** the other pane opens the parent and the reply reports the destination is missing

#### Scenario: Reveal the destination of a copy
- **WHEN** `queue.reveal` is invoked with `which = destination` for a copy of `C:\Pictures\Lisbon` into `E:\Backup\Pictures` while the left pane is active
- **THEN** the right pane shows `E:\Backup\Pictures` with the cursor on `Lisbon`

#### Scenario: Retry refusal is typed
- **WHEN** `RetryFailed` is invoked for a job with no recorded failed items
- **THEN** it returns the nothing-to-retry refusal and no job is submitted

### Requirement: API exposes redo command and bounded undo/redo stack summaries
`quickthorn-api` SHALL expose `file.redo`, redo availability/reason fields, bounded undo/redo stack summary lists on `UndoStatusSnapshot`, and additive `OpsSettingsSnapshot` fields (`undo_max_steps`, `undo_backup_max_mb`), guarded by the API schema snapshot.

#### Scenario: API snapshot covers multi-step undo and redo contracts
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** `UndoStatusSnapshot` and `OpsSettingsSnapshot` match the committed snapshot

### Requirement: API exposes unpack and archive-test commands and bounded reports
`quickthorn-api` SHALL expose `file.unpack` arguments (`dest`, `each_to_separate_subdir`, `preserve_paths`, `filter`, `conflict_policy`), `file.archive_test`, and a bounded verification result payload on completed `TestArchive` jobs, guarded by the API schema snapshot.

`Command::SubmitJob` SHALL accept `JobSubmission::Unpack` and `JobSubmission::TestArchive` with explicit source paths. Unpack submissions SHALL also carry the destination and extraction options, with `preserve_paths` defaulting to `true` when omitted. Both unpack entry points SHALL validate the full batch before queueing work.

#### Scenario: API snapshot includes unpack and archive-test contracts
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive unpack and archive-test shapes match the committed snapshot

### Requirement: API exposes archive password, index, and format contracts
`quickthorn-api` SHALL expose, additively and guarded by the API schema snapshot:
- `ApiErrorKind` variants `ArchivePasswordRequired { archive, scope, method }`, `ArchivePasswordRejected { archive }`, `ArchiveEncryptionUnsupported { method }`, `ArchiveIndexLimit { limit }`, and `ArchiveNeedsLocalFile { size, cap }`;
- registered commands `archive.unlock` (arguments `archive`, write-only `password`) and `archive.forget_passwords` (no arguments, palette-visible, no default key binding);
- a `Query::ArchiveIndexStatus { archive }` result of `Building { compressed_read, compressed_total, members }`, `Ready { members, udf_present }`, `Failed { kind }`, or `NotIndexed`;
- `file.pack` and `JobSubmission::Pack` arguments accepting optional `encryption { method: "aes256", encrypt_names }` and a write-only `password`;
- a parked-question variant `ArchivePassword { archive, method, attempt, purpose }` with answers `Retry`, `SkipEncrypted`, and `Cancel`, submitted through `Command::ResolveArchivePassword` with the job id and optional observed generation. A read retry follows `archive.unlock`. A creation retry accepts a write-only replacement password.

Write-only password fields SHALL deserialize but MUST NOT appear in any serialized response, event, or snapshot output. Generated desktop types SHALL stay aligned with the schema.

#### Scenario: Snapshot includes archive contracts and no password output
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive archive shapes match the committed snapshot and no response or event schema contains a password field

#### Scenario: Index status reports progress
- **WHEN** `ArchiveIndexStatus` is queried for a `.tar.zst` whose index build is in progress on a fixture with a paced parent
- **THEN** the result is `Building` with `compressed_read` not greater than `compressed_total`, and after the build it is `Ready` with the member count

### Requirement: API exposes create link, link options and link capabilities
`quickthorn-api` SHALL expose additive `CreateLinkArgs` (`kind`, optional `target_form`, optional `name`, optional conflict policy), the `LinkOptions` query and its per-kind result, the `create_symlink`/`create_hardlink`/`create_junction` flags in `LocationCapabilities`, the typed link refusal reasons, and a link-removal undo descriptor. The API schema snapshot SHALL guard these. Every exhaustive consumer (desktop generated types, TUI, CLI) SHALL be updated in the same change.

#### Scenario: API snapshot covers link creation
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive create-link arguments, link-options query, capability flags and refusal reasons match the committed snapshot

#### Scenario: Older clients ignore the additions
- **WHEN** a client built before this change decodes a capabilities payload that includes the link flags
- **THEN** decoding succeeds and its existing fields keep their values

### Requirement: API exposes active edit sessions and sync/discard/close commands
`quickthorn-api` SHALL expose `Query::EditSessions`, `EditSessionSnapshot` (session id, source route/path, temp path, state, dirty/conflict flags, last error), `edit_session.sync` / `edit_session.discard` / `edit_session.close` commands, and additive `ToolsSettingsSnapshot` fields, guarded by the API schema snapshot.

#### Scenario: API snapshot covers edit-session contracts
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** `Query::EditSessions`, `EditSessionSnapshot`, and `ToolsSettingsSnapshot` match the committed snapshot

### Requirement: Elevated retry is plain data with typed results
The API SHALL expose a command that requests an elevated retry for one job — its current parked failure or a bounded selection of recorded failures by index — with a dry-run flag and an optional expected digest. A dry run SHALL return a plan: the manifest digest, the action count, a window of at most 128 actions, the ineligible items with typed reasons, and the number of consent prompts needed. An apply SHALL return the elevated job id. Job and failure queries SHALL expose each failure's elevation eligibility, the linked elevated job, the consent outcome and item outcomes as typed enums. All new types SHALL be additive, carry no secrets, and be covered by the API snapshot.

#### Scenario: Dry run returns a bounded plan
- **WHEN** a caller requests a dry run over 500 eligible failures
- **THEN** the result reports 500 actions, at most 128 of them in the window, the digest and one prompt, and no job is created

#### Scenario: A window larger than the bound is refused
- **WHEN** a caller asks for a plan window longer than 128 actions
- **THEN** the request is refused with the existing window-length error and allocates nothing for it

#### Scenario: Outcomes are typed
- **WHEN** an elevated job ends after consent was declined
- **THEN** the job query reports the consent outcome `ConsentDeclined` and each item outcome `NotAttempted` as enum values, not free text

### Requirement: Live queue commands
The workspace SHALL accept MoveQueuedJob with job and target IDs, PauseAllJobs and ResumeAllJobs. RevealJobPath SHALL also support active copy and move routes.

#### Scenario: Target no longer eligible
- **WHEN** a move names a job that has started or finished
- **THEN** the command returns a refusal without ordering a different pair

### Requirement: API represents FTP/FTPS and WebDAV protocol options
`quickthorn-api` SHALL add `Ftp`, `Ftps`, and `WebDav` variants to remote protocol enums and non-secret protocol options (`tls_mode`, `base_path`, `unencrypted`) on connection/location snapshots, guarded by the API schema snapshot.

#### Scenario: API snapshot covers FTP/FTPS and WebDAV connection shapes
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive protocol enums and `ConnectionInfo` shapes match the committed snapshot

### Requirement: API exposes user commands, run outcomes, and pinned toolbar settings
`quickthorn-api` SHALL expose `Query::UserCommands`, `UserCommandDefinition`, `UserCommandSnapshot`, `UserCommandsSnapshot`, `UserCommandRunPlan`, `UserCommandRunOutcome`, `Command::SaveUserCommands`, `Command::SetPinnedCommands`, and additive `UiSettingsSnapshot.pinned_commands`, guarded by the API schema snapshot.

#### Scenario: API snapshot covers user-command and pinned-command contracts
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** the additive user-command and pinned-command shapes match the committed snapshot

### Requirement: API exposes pane view modes, column sets and thumbnails
`quickthorn-api` SHALL expose additive `PaneViewMode`, `ColumnSetId`, `ThumbnailSize`, `WindowResult.columns` (`ColumnWindow`), `WindowResult.thumbnails` (`ThumbnailWindow`), `Query::Thumbnail { key }` answering `ThumbnailImage` (PNG as base64), `Event::EnrichmentChanged { tab, generation }`, `TabSnapshot` view fields (`view_mode`, `column_set`, `grid_columns`) and `UiSettingsSnapshot` fields (`thumbnail_size`, `thumbnail_cache_max_mb`, `default_column_set`), guarded by the API schema snapshot.

#### Scenario: API snapshot covers thumbnails and column sets
- **WHEN** `quickthorn-api` schema snapshot tests run
- **THEN** all additive view-mode, column-set and thumbnail shapes match the committed snapshot

### Requirement: Folder outlines are an additive bounded observation
Folder search arguments SHALL accept an optional outline request that defaults to off and is omitted when off. The folder search reply SHALL carry the outline only when it was requested. Outline positions, sections and first-highlight position SHALL be typed, and the reply SHALL stay within the existing result bound. The outline revision SHALL change when favorites, folded groups or any other input to the result changes, and a page request naming an outdated revision SHALL be refused with the existing typed conflict. The Recent and Suggested section kinds SHALL be removed from the quick-menu reply. API documentation, schema snapshots, generated desktop types, CLI and terminal consumers SHALL be updated together.

#### Scenario: Folding outdates a page
- **WHEN** a frontend holds a page of the outline, a group is folded, and the frontend requests the next page with the old revision
- **THEN** the request is refused as a conflict rather than returning positions from a different outline

#### Scenario: Old request keeps its meaning
- **WHEN** a request written before outlines existed is decoded
- **THEN** it is accepted, no outline is returned and its results are unchanged

### Requirement: Core resolves accent colors for every frontend
Core SHALL resolve an accent for a given background into concrete RGB colors for each explicit theme. Text roles SHALL meet 4.5:1 and edge and outline roles 3:1 against that theme's base, raised and sunken surfaces, except that Brass SHALL keep the approved `tokens.css` values. Core SHALL keep the requested hue, report whether the color was made lighter or darker, and report whether it is close to the selection color or to the warning and error colors. The settings snapshot SHALL carry the resolved colors for the stored accent and background. A read-only query SHALL resolve any accent without saving it. The surface colors core uses SHALL be verified against `tokens.css`. `quickthorn-cli settings accents` SHALL print the resolved colors, with `--json`.

#### Scenario: Unreadable custom color
- **WHEN** `#ffff00` is resolved for Daylight
- **THEN** each role meets its contrast floor and the result says the color was made darker

#### Scenario: Preview does not save
- **WHEN** a custom accent is resolved through the query or `settings accents`
- **THEN** the settings file and the stored accent are unchanged

#### Scenario: Color close to selection
- **WHEN** a blue near the selection color is resolved
- **THEN** it is allowed and reported as close to the selection color

#### Scenario: Older snapshot
- **WHEN** a client reads a settings snapshot written before these fields existed
- **THEN** it decodes with the Standard background and Brass accent

### Requirement: Read-only deletion crosses the boundary as data
The API SHALL carry a read-only policy (ask, delete, skip, fail) on permanent-delete job
submissions, defaulting to fail when omitted. A parked-job query SHALL report a job parked on
a read-only question as its own question kind, naming the item and whether it is a file or a
folder, with the availability of delete and skip. The API SHALL expose a command answering
that question with the job identifier, a decision of delete or skip, an apply-to-all flag
that defaults to this item only, and an optional observed generation with the same meaning
as for collisions. The workspace commands that submit a permanent delete
(`file.delete_permanent` and the no-trash part of a confirmed `file.trash`) SHALL submit the
ask policy.

#### Scenario: The answer reaches the engine
- **WHEN** a frontend answers a job parked on a read-only question
- **THEN** the command carries the job identifier, delete or skip, and whether it applies to all later read-only items

#### Scenario: An omitted apply-to-all means this item only
- **WHEN** an answer without the apply-to-all field is deserialized
- **THEN** it applies to the parked item only

#### Scenario: The query names the read-only question
- **WHEN** a job is parked on a read-only question
- **THEN** its query reports the read-only question kind, the item's path and kind, and the available decisions

#### Scenario: Interactive deletes ask
- **WHEN** `file.delete_permanent` is confirmed over a read-only file
- **THEN** the submitted job parks on a read-only question instead of failing

### Requirement: The CLI deletes and answers read-only items
`quickthorn-cli delete` SHALL keep the fail policy unless `--delete-read-only` is given, which
SHALL submit the delete policy. `quickthorn-cli queue resolve-read-only <JOB> --decision
delete|skip [--all] [--generation N]` SHALL answer a job parked on a read-only question, and
SHALL refuse with a typed error when the job is not parked on one.

#### Scenario: The CLI removes read-only files when told to
- **WHEN** `quickthorn-cli delete --yes --delete-read-only` names a read-only file
- **THEN** the file is removed

#### Scenario: The CLI answers a parked read-only question
- **WHEN** a job parked on a read-only question is answered with `queue resolve-read-only --decision delete --all`
- **THEN** the job resumes and removes its read-only items
