# operation-engine Specification

## Purpose
Define how Quickthorn queues and executes file operations, reports progress, and resumes jobs after errors, user decisions or an interruption.

## Requirements

### Requirement: File operations are jobs, never blocking calls
Copy, move, delete, rename, mkdir, trash, create-file, create-link, and pack SHALL be submitted to a queue and executed on worker threads, returning a job identifier immediately. No caller SHALL block for the duration of a filesystem operation.

`ARCHITECTURE.md` §3 makes this a budget, not a preference: "the UI must never block on I/O". A blocking copy call is a frozen pane the first time a network mount is slow, and no amount of care at the call site fixes it afterwards.

#### Scenario: Submission returns before the work completes
- **WHEN** a copy of a large tree is submitted
- **THEN** submission returns a job identifier promptly, and the job is observable as running while bytes are still moving

#### Scenario: Queries are answerable while a job runs
- **WHEN** a job is running
- **THEN** job state and listing queries both answer without waiting for the job to finish

#### Scenario: Pack submission returns a job id promptly
- **WHEN** a pack of a large tree is submitted
- **THEN** submission returns a job identifier promptly while the archive is still being built

#### Scenario: Create-link submission returns a job id promptly
- **WHEN** a create-link job for links on a slow SFTP mount is submitted
- **THEN** submission returns a job identifier promptly and the job is observable as running while links are still being created

### Requirement: A job's lifecycle is explicit and observable
A job SHALL occupy exactly one of a closed set of states — queued, running, paused, awaiting a conflict decision, and the terminal states completed, completed-with-errors, failed and cancelled — and every transition SHALL be observable through the event stream and recoverable by query.

The terminal states MUST distinguish a clean completion from one with recorded item failures. A caller that cannot tell them apart will report success on a copy that skipped files.

#### Scenario: A clean run and a run with failures end differently
- **WHEN** one job copies three files successfully and another copies three of which one is refused by permissions
- **THEN** the first ends `Completed` and the second ends `CompletedWithErrors`, and the two are distinguishable without inspecting the error list

#### Scenario: Every transition is visible
- **WHEN** a job is submitted, starts, is paused, is resumed, and completes
- **THEN** each transition emits an event, and querying the job at any point reports the state it is actually in

### Requirement: A job is one user action over many items
A single submission SHALL produce one job containing one item per filesystem entry it affects, however many entries that is. Progress, cancellation, pause and conflict policy SHALL apply to the job as a whole.

Selecting three hundred files and pressing copy is one thing a user did, and one thing they will want to cancel.

#### Scenario: A multi-file copy is one job
- **WHEN** a copy of three hundred selected entries is submitted
- **THEN** exactly one job exists, reporting three hundred items

#### Scenario: Cancelling the job cancels the remainder
- **WHEN** a job with many items is cancelled partway
- **THEN** no further item is started, and the job reaches the cancelled state

### Requirement: Cancellation leaves no orphan
A cancelled job SHALL leave no partially written file at any destination and no temporary artefact behind. Items already completed SHALL remain, because they are complete.

#### Scenario: Cancelling mid-file leaves nothing at the destination
- **WHEN** a job is cancelled while an item is partway through writing
- **THEN** no entry exists at that item's destination, and no staging artefact remains in its parent directory

#### Scenario: Completed items survive cancellation
- **WHEN** a job that has completed four of ten items is cancelled
- **THEN** those four destinations exist with correct content and the remaining six do not

### Requirement: Pause and resume are honoured within a bounded delay
A paused job SHALL stop starting new work and SHALL stop transferring bytes within one chunk of the pause request. A resumed job SHALL continue from where it stopped, without redoing completed items.

Latency is bounded by the chunk boundary deliberately: interrupting a write mid-syscall is how orphans are made.

#### Scenario: Pause stops progress
- **WHEN** a running job is paused
- **THEN** its progress stops advancing and it reports the paused state

#### Scenario: Resume continues rather than restarting
- **WHEN** a job paused after four of ten items is resumed
- **THEN** it proceeds from the fifth item and does not rewrite the first four

### Requirement: Every operation goes through the VFS
The engine SHALL perform permanent filesystem create/read/write/delete/rename work through `VfsProvider`, and SHALL NOT call platform filesystem APIs for those operations or branch on which provider it holds.

**Exception — trash:** moving a path into the OS trash, restoring an item out of it, and permanently purging an item from it SHALL go through the `quickthorn-platform` trash port, not through `VfsProvider`. The engine MAY resolve VPaths to OS paths for those calls. It MUST NOT call `VfsProvider::delete` on the trash, restore or purge path.

**Exception — elevated retry:** the actions of an `ElevatedRetry` job SHALL be performed only by the one-shot helper reached through the `quickthorn-platform` elevation port, never by the engine process and never through `VfsProvider`. The engine MAY resolve local VPaths to OS paths and take identity fingerprints through the local provider to build the request, and MUST NOT perform any of the requested mutations itself.

#### Scenario: The engine runs against an in-memory provider
- **WHEN** the engine executes non-trash, non-elevated jobs against `FakeVfs`
- **THEN** every such operation succeeds through the trait with no real filesystem involved

#### Scenario: No provider-specific branching for VFS work
- **WHEN** the engine source is inspected for permanent file operations
- **THEN** it contains no branch on concrete provider type and no direct `std::fs` call on those operation paths

#### Scenario: Trash does not use VFS delete
- **WHEN** a trash job item executes
- **THEN** the platform trash port is invoked and `VfsProvider::delete` is not

#### Scenario: Restore and purge use the trash port
- **WHEN** trash-restore and trash-purge job items execute against FakeTrash and FakeVfs
- **THEN** FakeTrash records the restore and purge calls, and FakeVfs records no delete or rename for them

#### Scenario: Elevated actions use only the elevation port
- **WHEN** an `ElevatedRetry` job runs against a fake elevation port
- **THEN** the port receives the manifest and no `VfsProvider` write, rename or delete call is made by the engine for its actions

### Requirement: Progress is reported per job and in aggregate
A job SHALL report items completed against items total and bytes transferred against bytes total, and the queue SHALL report an aggregate across running jobs.

Progress SHALL be emitted deterministically — on item completion and on crossing byte thresholds — not on a timer. Emission that depends on how fast the machine is produces tests that assert nothing.

A job SHALL NOT emit more than one progress notification per 50 ms of the engine's clock; notifications arriving faster are coalesced into the next one, and a coalesced notification is never lost — the last state is always emitted. Changes of job state and terminal outcomes SHALL be emitted immediately, never coalesced away. Because the limit is measured on the engine's clock, a stepped test clock keeps emission reproducible.

#### Scenario: Item and byte progress both advance
- **WHEN** a job copying several files of known size runs to completion
- **THEN** its reported item count and byte count reach exactly the totals from its plan

#### Scenario: Emission is reproducible
- **WHEN** the same job runs twice against the same in-memory fixture with a parallel width of one and the same stepped engine clock
- **THEN** the same sequence of progress emissions is produced both times

#### Scenario: Emission rate is bounded without losing the final state
- **WHEN** a job completes hundreds of items within one 50 ms interval of the engine clock
- **THEN** at most one progress notification covers that interval, the terminal outcome is emitted immediately, and the last emitted progress equals the job's final counts

### Requirement: Per-item failures are recorded and do not end the job by default
An item that fails SHALL be recorded with its path and the reason, and the job SHALL continue with remaining items unless the caller submitted it with a stop-on-error policy.

The engine SHALL NOT classify some errors as inherently fatal. Which failures are worth abandoning a job for is the caller's policy, not the engine's judgement.

#### Scenario: One refused item does not stop the rest
- **WHEN** a job of ten items meets a permission error on the third
- **THEN** the remaining seven are attempted and the job ends `CompletedWithErrors` with the third recorded

#### Scenario: Stop-on-error stops
- **WHEN** a job submitted with a stop-on-error policy meets a failure
- **THEN** no further item is started and the job ends `Failed`

### Requirement: Job payloads are bounded
Job queries SHALL return bounded payloads. A job's item list SHALL NOT be returned whole; recorded failures SHALL be readable through an offset-and-length window.

ADR-0002 applies to jobs exactly as it applies to listings: a job over a hundred thousand entries must not be able to answer a query with a hundred thousand entries.

#### Scenario: Querying a huge job returns a summary
- **WHEN** a job with a hundred thousand items is queried
- **THEN** the response is a bounded summary whose size does not grow with the item count

#### Scenario: Failures are read through a window
- **WHEN** a job with many recorded failures is queried for failures at an offset with a length
- **THEN** at most that many failures are returned, and the total count is reported separately

### Requirement: Move renames where it can and copies where it cannot
A move SHALL first attempt `rename`, and SHALL fall back to copy-then-delete when the provider reports the destination is not reachable by rename. A move that falls back SHALL delete the source only after the copy is published.

Rename is the correct implementation of move, not an optimisation of it — it preserves inode identity, hardlinks and timestamps that a copy destroys. Predicting whether rename will work by comparing device identifiers is a separate, deferred concern.

#### Scenario: A same-provider move renames
- **WHEN** an entry is moved within one provider where rename succeeds
- **THEN** the destination holds the entry, the source is gone, and no bytes were copied

#### Scenario: A cross-boundary move falls back safely
- **WHEN** a move must fall back to copy-then-delete and the copy fails partway
- **THEN** the source remains intact and unmodified

### Requirement: Directories are created before their contents and removed after
A recursive copy SHALL create each destination directory before writing entries into it. A recursive delete SHALL remove entries before the directory containing them.

#### Scenario: A nested tree copies in a valid order
- **WHEN** a tree several levels deep is copied
- **THEN** every destination directory exists before any entry is written into it, and the copied tree matches the source in structure and content

#### Scenario: A nested tree deletes in a valid order
- **WHEN** a populated tree is deleted
- **THEN** the tree is gone and no step attempted to remove a directory that still held entries

### Requirement: Nested mkdir creates only the typed missing folders
The operation engine SHALL accept a `MkdirAll { path, levels }` request: its plan SHALL hold, top-down, a tolerant ensure-directory item for each ancestor among the last `levels` segments of `path` and then a strict create-directory item for `path`. Ancestors above those levels SHALL NOT be planned, so a missing current folder still fails as a plain mkdir does. An ancestor that already exists SHALL be kept and SHALL NOT be recorded as created, so Undo removes only the folders the job created.

#### Scenario: Plan for a three-level path
- **WHEN** `MkdirAll { path: /dst/a/b/c, levels: 3 }` is planned
- **THEN** the items are ensure `/dst/a`, ensure `/dst/a/b`, create `/dst/a/b/c`, and `/dst` is not an item

### Requirement: Create-file publishes an empty file through VFS
The operation engine SHALL accept a create-file job naming one target path. Execution MUST publish an empty regular file through `VfsProvider::write` (or an equivalent VFS create that yields a zero-byte file) and MUST NOT call platform filesystem APIs outside the provider. If the path already exists, the item MUST fail without replacing the occupant when the job uses `ConflictPolicy::Fail`.

#### Scenario: Empty file appears after a clean create
- **WHEN** a create-file job targets a missing path under Fail policy
- **THEN** the job completes and the path exists as a zero-byte file

#### Scenario: Existing path fails without replacement
- **WHEN** a create-file job targets a path that already exists under Fail policy
- **THEN** the item fails, the existing content is unchanged, and no staging artefact remains

### Requirement: Pack job is a first-class engine request
The operation engine SHALL implement a pack job request whose destination is a single archive file path and whose sources are one or more paths. Execution MUST go through the VFS (no direct OS archive tools as the primary path). The job MUST participate in the same lifecycle, progress, conflict, error-policy, journal, and cancellation contracts as other file-operation jobs.

#### Scenario: Pack is observable like copy
- **WHEN** a pack job is submitted and runs to completion
- **THEN** job state transitions are queryable/observable and a clean run ends in a completed terminal state

#### Scenario: Pack uses VFS only
- **WHEN** a pack job executes
- **THEN** source reads and destination publish go through `VfsProvider` APIs (or archive helpers built on them), not a shell-out to system `zip`/`tar` binaries

### Requirement: Cross-mount copy includes SFTP mounts
A copy job whose source and destination resolve to different mounts MUST succeed
when one mount is local and the other is an `SftpProvider`, provided both
providers advertise the required read/write capabilities. The job MUST go through
the ordinary Engine path (plan → execute via VFS), not a side-channel SFTP client.

#### Scenario: Local to SFTP copy settles
- **WHEN** a copy job is submitted from a LocalProvider path to an SFTP mount path
- **THEN** the job reaches a successful terminal state and the destination bytes
  match the source

#### Scenario: SFTP to local copy settles
- **WHEN** a copy job is submitted from an SFTP mount path to a LocalProvider path
- **THEN** the job reaches a successful terminal state and the destination bytes
  match the source

### Requirement: MultiRename is a first-class engine request
The operation engine SHALL accept `JobRequest::MultiRename` carrying an ordered
list of `(from, to)` path pairs as **one** job. Planning SHALL expand pairs into
`MoveEntry` items (via VFS rename semantics). When applying a pair would
overwrite a still-present participant source, the plan SHALL insert unique
temporary destinations then final destinations within the same job. Conflict
policy MUST fail closed on unexpected collisions (no silent overwrite).

#### Scenario: MultiRename plans one item per pair
- **WHEN** a MultiRename request with two non-conflicting pairs is scanned
- **THEN** the plan contains MoveEntry items covering both renames in one job

#### Scenario: Participant occupancy uses temps in the same job
- **WHEN** pairs include a swap or chain where a destination is another source
- **THEN** the plan still completes as one job using temporary intermediate
  names and leaves entries at the final destinations

### Requirement: Copy items negotiate the provider fast path
For each copy item the engine SHALL consult the resolved provider's capabilities
and use the fast-copy operation when source and destination resolve to the same
provider advertising it, otherwise the generic streaming loop. Two exceptions
SHALL always use the generic streaming loop: an item of a job submitted with
verification, and an item that starts while a per-job or global speed limit
applies to it. A fast-path failure (unsupported, cross-device, runtime error)
SHALL fall back to the generic loop for that item exactly once, silently —
recorded at debug detail, never as an item error or a job failure. Pause and
cancel SHALL be honoured within the same bounded delay on the fast path
(control checked at least once per segment), and per-job progress SHALL keep
reporting on the fast path with segment granularity.

#### Scenario: Same-provider large file takes the fast path
- **WHEN** a copy job runs between two paths on one local provider advertising fast copy
- **THEN** items copy via the fast path and job progress advances per segment

#### Scenario: Fallback is silent and singular
- **WHEN** an item's fast copy fails with the typed fallback signal
- **THEN** the item completes via the generic loop, the job records no error for it, and the fast path is not retried for that item

#### Scenario: Cancel interrupts a fast copy within the bounded delay
- **WHEN** cancel is requested while a large item is mid-fast-copy
- **THEN** the item stops within the segment-bounded delay and cancellation semantics (no orphan beyond the staged artefact cleanup) hold as on the generic path

#### Scenario: Fault-injected providers keep generic coverage
- **WHEN** an operation runs against a test provider without fast copy (FakeVfs)
- **THEN** the generic loop executes with fault schedules honored exactly as before this change

#### Scenario: Verified and limited items stream
- **WHEN** a copy between two paths on one local provider advertising fast copy is submitted with verification, or starts under a speed limit
- **THEN** its items use the generic streaming loop and report that mechanism

### Requirement: Fast-path copy ceremony must not break the large-file gate
When a copy item successfully uses provider fast copy, the operation engine SHALL NOT
impose additional per-item or per-segment userspace ceremony that
causes full-profile `soak copy-tree` large-file throughput to fall below the
0.95 native ratio on the calibration host. Pause, cancel, progress reporting,
and silent single fallback on typed fast-copy failure SHALL remain as already
required.

#### Scenario: Successful fast path stays within the soak large-file budget
- **WHEN** full-profile soak copy-tree measures the gated large-file ratio on
  the calibration host after this change and items took the fast path
- **THEN** the ratio is at least 0.95 at multiplier 1.0

#### Scenario: Fallback and cancel contracts unchanged
- **WHEN** fast copy returns the typed fallback signal, or cancel arrives
  mid-segment
- **THEN** singular silent fallback and segment-bounded cancel semantics still
  hold

### Requirement: Runner outcomes produce semantic undo receipts
For each completed mutating plan item, the engine SHALL durably record the
actual semantic effect and any proof, identity, backup tag, or trash receipt
needed to reverse it. The receipt MUST be derived from execution outcome, not
from the planned request, and MUST NOT include an item that did not mutate the
filesystem.

#### Scenario: Skipped copy has no receipt effect
- **WHEN** conflict policy skips an existing copy destination
- **THEN** the completed item records no created or replaced undo effect

#### Scenario: Overwrite records its backup before publication
- **WHEN** an overwrite moves the old destination to a provider-side backup
- **THEN** that exact backup tag is durable before the new destination is published

### Requirement: The engine plans and executes reverse jobs
The engine SHALL turn a ready undo receipt into one reverse job whose items
are ordered to unwind the recorded effects safely. It SHALL preflight guards
before mutation where possible and SHALL use provider calls that still refuse
stale proofs and collisions at the write boundary.

#### Scenario: Created tree reverses leaf-first
- **WHEN** a receipt contains created directories and their copied children
- **THEN** the reverse plan checks/removes children before attempting to remove their directories

#### Scenario: Undo uses ordinary job observation
- **WHEN** a reverse job runs
- **THEN** it appears in job queries and emits the same progress, terminal state, and bounded failures as other jobs

### Requirement: Explicit file imports defer storage planning
The operation engine SHALL accept explicit-source copy/move imports without synchronously inspecting or enumerating source or destination storage. Planning SHALL run within the engine's bounded worker capacity without holding workspace, listing or queue-state locks. Preparation failures SHALL appear in the normal job outcome, and cancellation SHALL prevent later mutation after a blocked preparation resumes. The accepted request and preparation state SHALL remain distinguishable from a completed empty plan during journal recovery.

#### Scenario: Pending metadata leaves the application usable
- **WHEN** an imported source's metadata probe is blocked
- **THEN** submission has returned a job identity and queue queries and navigation can proceed before the probe is released

#### Scenario: Restart before preparation completes
- **WHEN** Quickthorn restarts with a durable imported request whose preparation did not complete
- **THEN** recovery does not report an empty successful job or run mutations without the existing explicit recovery action

#### Scenario: Cancellation during preparation
- **WHEN** a user cancels an import while its source scan is pending
- **THEN** the worker performs no file mutation after the scan returns

### Requirement: Transfer observation is engine-owned and truthful
The engine SHALL expose bounded operation route/phase/unit metadata, explicit known or unknown totals, optional current-file identity/path/bytes, and separate succeeded/skipped/failed/pending file counts. Metadata SHALL describe the accepted operation independently of current frontend pane paths. Preparation, transferring and finalization SHALL remain distinguishable from terminal completion; existing job states, controls, conflict policy, recovery and cancellation semantics SHALL remain intact.

#### Scenario: Navigation cannot change a transfer destination
- **WHEN** the user navigates elsewhere while an accepted copy runs
- **THEN** queried source/destination still describe the accepted copy

#### Scenario: Zero-byte files are known work
- **WHEN** a job copies known empty files
- **THEN** byte totals can be known zero, file outcomes advance truthfully, and completion is not inferred from an unknown denominator

#### Scenario: Rename has no invented throughput
- **WHEN** a move completes through a same-filesystem rename
- **THEN** observation reports its actual phase/item outcome without fabricated copied bytes or transfer speed

### Requirement: Transfer timing uses bounded monotonic samples
The engine SHALL derive rate and approximate remaining time from bounded recent job-wide byte/file/time samples using an injectable monotonic clock. Sample storage SHALL be capped at 32 samples over five seconds, with at least two samples spanning 250ms required for a rate. Pauses/conflicts SHALL not count as transfer intervals; resume, a changed provider route and recovery SHALL reset rate sampling, while ordinary file boundaries on the same route SHALL retain job-wide samples. Rate/ETA SHALL be absent after five seconds without fresh transfer work, or when queued, paused, blocked, finalizing or lacking a known byte total for ETA. Elapsed time SHALL measure time since execution started in the current process including pauses, freeze when the job reaches a terminal state, and persist on terminal/retired records (with unknown pre-recovery or legacy duration explicit).

#### Scenario: Opening Details does not restart elapsed time
- **WHEN** a running job is inspected by a newly opened view
- **THEN** elapsed time comes from execution start and not from view creation

#### Scenario: Resume does not reuse a stale estimate
- **WHEN** a long pause ends
- **THEN** rate/ETA remain unavailable until fresh qualifying samples exist and paused duration cannot reduce the reported transfer rate

#### Scenario: A stalled provider expires estimates without extra work events
- **WHEN** the stepped clock advances beyond sample freshness with no transferred bytes
- **THEN** a query reports rate/ETA unavailable without emitting timer-driven progress events

### Requirement: File observation windows have bounded retention
The engine SHALL expose file outcomes through windows capped at 128 rows, with total counts, retained ranges, generation and explicit expired/unavailable results. Completed observation retention SHALL be capped at 1,024 entries per job and 8,192 engine-wide; eviction SHALL remove oldest observations and never the separately stored current item. Pending rows SHALL reuse existing plan state without duplicating a whole plan. Existing durable failure and recovery data SHALL remain intact; unavailable post-restart observations MUST NOT be reconstructed as fabricated success or pending states.

#### Scenario: Large jobs keep observation bounded
- **WHEN** a 100,000-item job completes and consumers query 128 file rows
- **THEN** response and added observation storage stay within their caps and evicted detail is explicitly identified

#### Scenario: Recovery preserves execution truth without invented details
- **WHEN** an old journal is opened without transfer samples or retained outcome observations
- **THEN** supported recovered facts remain inspectable, unsupported detail/timing is unavailable, and no work resumes automatically

### Requirement: Operation observation preserves deterministic work accounting
Current-file counters SHALL update through existing generic and native segment/chunk accounting, including copy-then-delete moves. Progress invalidation SHALL continue to follow item completion and byte thresholds rather than per-job timers or detail-table rows. Observation work SHALL remain bounded per update and SHALL not hold workspace/listing locks across provider I/O.

#### Scenario: Observation does not amplify transfer events
- **WHEN** the same stepped fixture runs with and without an open detail consumer
- **THEN** equivalent byte/item boundaries produce the same progress emission sequence and no per-file-list notification fan-out

### Requirement: Queue inspection separates ordering from byte progress
The engine SHALL provide independently paged unfinished and terminal views, fixed-size state counts/featured IDs, stable submission/terminal order and an ordering generation that changes on membership/order changes rather than byte progress. Terminal issue acknowledgement SHALL be durable, monotonic, versioned and separate from execution state; later failures SHALL remain unreviewed and existing error records SHALL not be deleted by acknowledgement.

#### Scenario: An older active job survives a history limit
- **WHEN** terminal history grows beyond one page
- **THEN** every unfinished job remains reachable through Active independently of history pagination

#### Scenario: Acknowledging earlier issues cannot hide new failures
- **WHEN** an acknowledgement names a previously observed issue version and another failure has since arrived
- **THEN** the newer issue remains unreviewed and neither recorded failure nor execution state is cleared

#### Scenario: Terminal issue acknowledgement survives restart
- **WHEN** a user acknowledges a finished job's errors and the queue is reopened
- **THEN** the job's recorded failures stay inspectable, and the job no longer contributes to the unreviewed issue count

### Requirement: Terminal history can be dismissed or cleared without touching active work or Undo
The engine SHALL support dismissing a single finalized job and clearing all finalized jobs from Operations History. Both operations SHALL persist their dismissal durably before removing the jobs from memory, SHALL refuse or skip any job still active or finalizing its Undo receipt, and SHALL preserve the global Undo slot and pending overwrite backups.

#### Scenario: Clearing history preserves active work and Undo
- **WHEN** the user clears Operations History while a job is paused or parked and the global Undo slot is ready
- **THEN** finished jobs are removed from history and stay absent across reopen, while active/parked work and the Undo slot remain intact

#### Scenario: History cleanup arrives during Undo finalization
- **WHEN** a job has a terminal outcome and the engine is still finalizing its Undo receipt
- **THEN** History cleanup leaves the job eligible to finish finalization and the resulting Undo remains usable after the settled job is dismissed

### Requirement: Provider recovery observation preserves operation safety
Operations SHALL expose bounded references to a provider-owned recovery attempt when their execution is actually waiting on it. Observations SHALL retain confirmed bytes, totals only when known, and typed current outcome; they SHALL NOT change existing journals, destination validation, cleanup, Undo or byte-exact SFTP resume guarantees. A terminated operation MUST NOT be labelled Waiting or automatically restarted because its location reconnects. Metrics SHALL use authoritative progress samples and disclose unavailable speed or estimates rather than inventing values.

#### Scenario: SFTP execution waits for retry
- **WHEN** an active copy is suspended on the provider-owned SFTP retry
- **THEN** its observation links the same attempt ID and retains confirmed progress with a waiting state; successful recovery finishes with byte-exact output

#### Scenario: Terminal job stays terminal
- **WHEN** a job has failed and its location reconnects
- **THEN** the job remains failed or needs attention until an explicit supported action, with no duplicate write

#### Scenario: Waiting does not imply progress
- **WHEN** a retry waits without confirming new bytes
- **THEN** the operation shows no advancing bytes or fabricated current throughput and follows the operations contract for elapsed time and ETA

### Requirement: Small independent items run in parallel within a job
A job SHALL execute consecutive independent small items concurrently, up to the parallel width its provider reports for the item's source and destination. Independent small items are file copies of known size no larger than 16 MiB whose destination directory already exists or was created by an earlier completed item, and file deletes. Every other item — directory creation or removal, rename or move, pack, and a copy whose destination was known to be occupied when the job was planned (and so may need an overwrite backup) — SHALL run alone, after every earlier item has completed and before any later item starts. With a width of one, execution SHALL be exactly sequential.

When an item parks for a conflict decision, fails under a stop-on-error policy, or the job is paused or cancelled, the job SHALL start no further item; items already running complete or observe the interruption within the bounded delay the pause requirement sets. Undo receipt effects SHALL be ordered by item index regardless of completion order.

#### Scenario: A parallel copy produces the serial result
- **WHEN** a job copies a directory of many small files with a parallel width above one
- **THEN** the destination tree, the job's item and byte totals, its per-item outcomes and its undo receipt are the same as with a width of one

#### Scenario: A directory is created before anything runs inside it
- **WHEN** a parallel copy includes a subdirectory and the files inside it
- **THEN** no file inside the subdirectory starts before the subdirectory's creation item has completed

#### Scenario: A directory is removed only after its contents
- **WHEN** a parallel delete removes a directory and its files
- **THEN** the directory's removal starts only after every file inside it has been removed

#### Scenario: Pause stops dispatching mid-batch
- **WHEN** a job is paused while several items are running
- **THEN** no further item starts, the running items complete or are interrupted, and resuming continues with the lowest-indexed item not completed

#### Scenario: A stop-on-error failure starts nothing new
- **WHEN** an item fails under a stop-on-error policy while other items of its batch are running
- **THEN** no further item starts and the job ends failed once the running items have settled

#### Scenario: Undo of a parallel copy reverses leaf-first
- **WHEN** a parallel copy that created a tree is undone
- **THEN** the reversal removes every file before the directory that contains it

#### Scenario: A publish-time overwrite inside a batch replaces only its own item
- **WHEN** a parallel copy under the Overwrite policy reaches an item whose destination became occupied after planning while other items of its batch are running
- **THEN** that item's backup is taken and its new content published, every other item completes normally, and the undo receipt restores the occupant for that item only

### Requirement: A destination occupied at publication follows the conflict policy
When an item's destination was free when the job was planned but is occupied when the item publishes, the engine SHALL apply the job's conflict policy at that moment — failing, skipping, parking for a decision, or replacing — exactly as it would have for a collision found at planning time, and SHALL NOT replace the occupant unless the policy says so. No item that publishes a file SHALL replace an entry it did not find when it looked: this covers an alternative name chosen by the Rename policy, a planned collision whose occupant has since gone, a new empty file, a packed archive, and a split or combined file. Where the provider reports that it cannot refuse replacement, the engine SHALL NOT look first and then publish with replacement; the item fails, unless the policy settles an entry already there.

#### Scenario: A file created during the job is not overwritten under Fail
- **WHEN** a copy under the Fail policy reaches an item whose destination another process created after planning
- **THEN** the item fails naming the collision and the other process's file is unchanged

#### Scenario: A Rename alternative taken during the copy is not overwritten
- **WHEN** a copy under the Rename policy chose an alternative name for a collision known at planning, and another process creates a file at that name before the copy publishes
- **THEN** both existing files are unchanged and the item is copied to the next free alternative name, or fails naming the collision when the new names keep being taken

#### Scenario: A medium that cannot refuse replacement publishes nothing
- **WHEN** the provider reports that it cannot refuse replacement and the destination is free
- **THEN** the item fails with that report and nothing is published at the destination

#### Scenario: A publish-time collision under Ask parks the job
- **WHEN** a copy under the Ask policy reaches an item whose destination became occupied after planning
- **THEN** the job parks on that item with the conflict details, and resolving it with Overwrite publishes the new content in place of the occupant

### Requirement: Observed conflict decisions are checked at the mutation boundary
The operation engine SHALL optionally accept the generation the caller displayed when resolving a parked conflict. State and generation validation SHALL happen under the same jobs lock as installing `once`/`for_the_rest` and clearing the park. Stale refusal SHALL leave the currently parked target and operation policy intact. The existing unobserved resolver SHALL retain legacy semantics. This does not change journal ordering, replay, physical filesystem identity or generation durability.

#### Scenario: Successful separate read cannot authorize a later collision
- **WHEN** a late ordinary resolution advances the job after the first caller's successful precheck
- **THEN** the first caller's guarded resolve refuses at the jobs lock, leaves the new job park intact and does not overwrite its bytes

#### Scenario: Omitted observation preserves compatibility
- **WHEN** an existing caller resolves without an observed generation
- **THEN** the current parked item is resolved with the existing one-shot/apply-to-all policy

### Requirement: Resolved skipped work is distinct from transferred bytes
The engine SHALL expose skipped byte work separately from actual transferred bytes and SHALL use resolved work for overall completion where known. Unknown legacy skipped work SHALL remain unavailable. Rates SHALL measure actual transfer work across files and SHALL NOT include skipped bytes or rename estimates.

#### Scenario: Small files produce a job-wide rate
- **WHEN** many files individually finish within 250ms but job samples span at least 250ms
- **THEN** measured bytes/second and files/second become available without resetting at each file

#### Scenario: Skip All advances resolved work
- **WHEN** every known-size file is skipped
- **THEN** resolved byte work reaches the known total, transferred bytes remain zero and skipped file counts are truthful

### Requirement: Bulk skips preserve write-time conflict semantics
Skip All SHALL process bounded groups of independently confirmed non-mutating skips. A disappeared or uncertain target SHALL follow ordinary execution, and pause/cancel SHALL prevent further dispatch. Source summaries for a captured set of direct children SHALL identify their common parent.

#### Scenario: A removed collision is copied normally
- **WHEN** a target disappears before its Skip All item executes
- **THEN** the item follows the existing copy path rather than silently skipping absent output

#### Scenario: A skip batch can be stopped
- **WHEN** cancellation or pause arrives during a large Skip All job
- **THEN** no new batch is dispatched after the stop is observed and completed skips remain recoverable

### Requirement: Runtime arrival evidence is independent of undo
An explicit rename SHALL retain its pre-mutation object identity and a successful explicit mkdir SHALL retain its observed result identity, when available. Each job SHALL retain at most 16 runtime arrival observations. These observations SHALL NOT become undo effects, mutation authority, durable receipts or journal records. Ordinary copy and bulk move SHALL NOT add identity probes per item.

#### Scenario: A renamed destination is replaced
- **WHEN** a different object replaces a completed rename destination
- **THEN** the original runtime identity cannot be replaced by the new object's identity to justify a cursor landing

### Requirement: Create-file optionally launches the external editor after clean publish
`file.create` SHALL accept an optional boolean `open_in_editor`. When omitted, Quickthorn SHALL use `tools.open_created_file_in_editor` (default `false`). When effective `open_in_editor` is `true`, Quickthorn SHALL launch the resolved F4 external editor on the created path only after the create job publishes cleanly. If creation fails or is cancelled, no editor SHALL be launched. If creation succeeds on a non-local provider where external editing is unsupported, creation SHALL remain successful and Quickthorn SHALL surface the typed non-local editor notice.

#### Scenario: Create-and-open launches the configured editor
- **WHEN** `file.create` runs on a local directory with `name = "draft.txt"` and `open_in_editor = true`
- **THEN** `draft.txt` is published as an empty file and the platform editor port is invoked with `draft.txt`'s OS path

#### Scenario: Failed create does not launch the editor
- **WHEN** `file.create` runs with `open_in_editor = true` against an already existing filename
- **THEN** the create job fails with a conflict error and the platform editor port is not invoked

### Requirement: ChangeAttributes, SplitFile, and CombineFiles are first-class engine jobs
The operation engine SHALL execute `JobRequest::ChangeAttributes`, `JobRequest::SplitFile`, and `JobRequest::CombineFiles` with standard lifecycle, progress, pause/resume/cancel, and `ConflictPolicy` semantics. `ChangeAttributes` SHALL record a concise unavailable-undo barrier upon completion; `SplitFile` and `CombineFiles` SHALL produce undo receipts for newly created outputs on providers with strong undo proofs.

#### Scenario: SplitFile completion is undoable on a proof-capable local provider
- **WHEN** `SplitFile` creates three part files on a local NTFS/Linux directory and `file.undo` runs
- **THEN** the created part files are removed while the original source file remains untouched

### Requirement: Copy and move requests carry transfer options
`JobRequest::Copy`, `Move`, `CopyTo` and `MoveTo` SHALL carry `TransferOptions { filter, verify, speed_limit }`. Their defaults (no filter, no verification, no per-job limit) SHALL reproduce the behaviour before this change exactly. The options SHALL be fixed at acceptance, except for the per-job speed limit, which the speed-limit command may change. The options SHALL be visible in job queries as bounded data: pattern lists within their caps, the verify flag, and the limit in bytes per second.

#### Scenario: Default options change nothing
- **WHEN** the existing copy, move, conflict and recovery suites run with default transfer options
- **THEN** their plans, outcomes, progress emissions and undo receipts are identical to before this change

#### Scenario: Options are queryable
- **WHEN** a filtered, verified, limited copy is queried while running
- **THEN** the job query returns its filter lists, `verify = true` and its current limit

### Requirement: Restore and purge from trash are queued jobs
The engine SHALL accept a trash-restore job request and a trash-purge job request. Each SHALL name a bounded list of trash item references, each made of a key and an identity proof. A restore request SHALL carry a destination: the original path, or a captured local folder. The engine SHALL plan one item per reference and SHALL execute every item through the `quickthorn-platform` trash port.

These jobs SHALL use the ordinary progress, pause/cancel between items, failure window, checkpoint, journal, crash recovery and listing invalidation. For a restore collision, the item SHALL park through the existing conflict contract and offer Skip, Rename and Fail, never Overwrite. A recovered job SHALL re-verify each remaining item's identity before it acts.

#### Scenario: Restore job reports per-item outcomes
- **WHEN** a restore job over three FakeTrash items runs, and one of the items was removed from the fake beforehand
- **THEN** two items are restored, one is recorded as `MissingOrSpent`, and the job completes with errors

#### Scenario: Collision parks without overwrite choice
- **WHEN** a restore item's destination is occupied
- **THEN** the job parks and its available decisions exclude Overwrite

#### Scenario: Interrupted purge resumes without repeating
- **WHEN** the process stops after some purge items checkpoint and the queue reopens and is resumed
- **THEN** completed items are not attempted again, and the remaining items re-verify identity before deletion

### Requirement: Failed items of a finished job can be retried as a linked job
The engine SHALL offer to retry a terminal job's recorded failed items when the job is a copy, move, delete, move to Trash, attribute change, rename or folder creation and it has at least one recorded failed item. A retry SHALL submit a new job of the same operation, with the same conflict and error policies, containing only the recorded failed items, planned afresh against the current file system, so conflicts and refusals are decided again. The new job SHALL record which job it retries, and the original job SHALL record the newest job that retried it. Retry SHALL be refused, without submitting anything, when the job is not terminal, is no longer in History, has no recorded failed items, has failure details unavailable, or is an undo, archive pack or extract, split or combine job; the refusal SHALL carry a typed reason. When more failures happened than were recorded, a retry SHALL cover the recorded items and report how many it covers out of the total. A dry run SHALL report the items a retry would submit without submitting it. Submitting a retry SHALL acknowledge the original job's failures, so it no longer needs attention, while a dry run SHALL NOT. Retrying the same job again SHALL submit another new job.

#### Scenario: Retry copies only the failed files
- **WHEN** a 214-file copy finished with three failed files and the user retries it after the files became readable
- **THEN** a new copy job with exactly those three items runs to completion, it records that it retries the original job, and the original job records the new job

#### Scenario: A submitted retry settles the original's attention
- **WHEN** a job that finished with failed items and needs attention is retried
- **THEN** the original no longer needs attention, also after the queue is reopened, and it can still be retried again

#### Scenario: Retry of a running job is refused
- **WHEN** a retry is requested for a job that is still running
- **THEN** it is refused with a not-finished reason and no job is submitted

#### Scenario: Retry of an unsupported operation is refused
- **WHEN** a retry is requested for a finished archive pack job with failures
- **THEN** it is refused with an unsupported-operation reason and no job is submitted

#### Scenario: Capped failures are retried with an honest count
- **WHEN** a delete with 5,000 failures (1,000 recorded) is retried
- **THEN** the new job holds 1,000 items and the result reports 1,000 of 5,000

#### Scenario: Dry run submits nothing
- **WHEN** a retry is requested as a dry run
- **THEN** the items it would submit are reported and no job is added to the queue

### Requirement: History inspection filters by status, type and path
The terminal (History) view SHALL accept an optional filter of a status group, a set of operation types and a path text, and SHALL page, order and total only the jobs that match. Status groups SHALL be: Problems (failed, or finished with at least one failed item), Completed (finished with no failed item, skipped items allowed) and Cancelled. Operation types SHALL be: copy, move, delete and Trash, rename, new folder, attributes, archive, and other. The path text SHALL match case-insensitively as a substring of the job's first source path, its destination, or any recorded failed item's paths. Every History reply SHALL carry the number of matching jobs in each status group for the current type and path filter. Filtering SHALL NOT change ordering among matching jobs, SHALL NOT affect the unfinished (Active) view, and SHALL stay within the existing window size limit.

#### Scenario: Problems shows only jobs with failures
- **WHEN** History holds five completed jobs and two jobs with failed items, and the Problems filter is applied
- **THEN** the window holds exactly the two jobs with failures, newest finished first, with total 2

#### Scenario: Path filter matches a failed file
- **WHEN** a copy of `C:\Pictures` to `E:\Backup` failed on `IMG_4410.HEIC` and the path filter is `img_4410`
- **THEN** that job matches

#### Scenario: Status counts follow the other filters
- **WHEN** the type filter is copy and History holds three copy jobs (one with failures) and four move jobs
- **THEN** the reply counts 1 Problems, 2 Completed and 0 Cancelled

### Requirement: History retention follows the user's settings while running
The engine SHALL apply a changed history retention policy immediately, with the same protection compaction gives active work, recovered work, the undo slot and pending backups, and SHALL report how many finished jobs it removed. A dry run SHALL report how many finished jobs the policy would remove without removing them.

#### Scenario: Dry run reports without removing
- **WHEN** a policy that would remove 140 finished jobs is checked as a dry run
- **THEN** the reply says 140 and History still holds all of them

### Requirement: Engine persists multi-step undo/redo stacks and sweeps evicted backups
The operation engine journal SHALL durably persist bounded undo and redo stacks, migrate existing single-slot v1 undo records seamlessly on open, and reclaim unreferenced evicted backup files on eviction and startup without affecting active or recovered jobs.

#### Scenario: Existing single-slot journal upgrades cleanly
- **WHEN** an engine opens a pre-existing v1 journal holding one ready undo slot
- **THEN** that slot loads as a 1-entry undo stack ready for `file.undo`

### Requirement: Unpack and TestArchive are first-class engine requests
The operation engine SHALL support `JobRequest::Unpack` and `JobRequest::TestArchive` with ordinary job lifecycle events, pause/resume/cancel handling, byte progress, per-item error recording, and bounded observation windows. Completed `Unpack` jobs on providers with strong undo proofs SHALL push one semantic undo entry onto the undo stack (clearing the redo stack like any other reversible job) that removes the created extracted files/folders; `TestArchive` is read-only and SHALL NOT push, replace, or clear any undo or redo entry.

#### Scenario: Unpack job supports cancellation and undo
- **WHEN** an `Unpack` job completes cleanly on a local NTFS/Linux directory and `file.undo` runs
- **THEN** the extracted entries are removed without disturbing unrelated pre-existing files

#### Scenario: TestArchive does not disturb undo or redo
- **WHEN** a reversible copy is on top of the undo stack, an earlier job is on the redo stack, and `TestArchive` runs afterward
- **THEN** after `TestArchive` completes the copy is still the next `file.undo` and the redo entry is still available

### Requirement: Jobs park on archive password questions without journaling secrets
The operation engine SHALL support a parked `ArchivePassword` question (archive path, encryption method, attempt number, purpose `Read` or `Create`) for any job item whose archive provider returns `ArchivePasswordRequired` or `ArchivePasswordRejected`. The question SHALL follow the existing parked-question contract: it is resolved by a command, survives the frontend that parked it, and is visible in queue inspection. Its answers SHALL be `Retry`, `SkipEncrypted` (read purpose only), and `Cancel`. A job that holds a password for its lifetime SHALL keep that password from being evicted by the session store's unmount rule until the job ends. A pending encrypted Pack job resumed after restart SHALL park with purpose `Create` instead of packing without encryption. Journal records for these questions and answers MUST NOT contain password material.

#### Scenario: Parked password question survives the frontend
- **WHEN** the frontend that submitted an Unpack job of an encrypted archive exits while the job is parked on `ArchivePassword`, and a new frontend starts against the same queue
- **THEN** the job is still parked and resolvable with `archive.unlock` followed by `Retry`

#### Scenario: Resumed encrypted pack never packs in clear
- **WHEN** a process exits with an encrypted Pack job pending and a new process resumes the queue
- **THEN** the job parks with purpose `Create` and no destination archive is published until a password is supplied

#### Scenario: Wrong password re-parks with a higher attempt
- **WHEN** a parked job is answered `Retry` after `archive.unlock` stored a ZipCrypto password that later fails the CRC check
- **THEN** the job parks again with the attempt number increased and no item destination for that member is published

### Requirement: Access-denied item failures carry elevation evidence
When an item fails, the engine SHALL record, in addition to its path and reason, the typed error kind, whether the provider is the local provider, the operation and stage that failed, the retry proof of that attempt, and the source, destination and conflict decision needed to reconstruct the exact action. This evidence SHALL be recorded only from the actual attempt, never inferred from error text, and SHALL be the only input to elevation eligibility.

#### Scenario: Evidence comes from the attempt
- **WHEN** a Move's copy lands and its source removal fails with access denied
- **THEN** the recorded failure identifies the source-removal stage, the access-denied kind and the landed copy, and its eligible action is exactly the source removal

#### Scenario: Error text alone is not evidence
- **WHEN** a provider reports a generic error whose message contains "denied"
- **THEN** the failure is not recorded as the access-denied kind

### Requirement: Elevated retries run as linked jobs
The engine SHALL execute an elevated retry as a separate `JobRequest::ElevatedRetry` job linked to its origin job, with ordinary lifecycle, progress, cancellation and bounded failure queries. While consent is pending the job SHALL be `Running` with an awaiting-approval phase. For a parked origin answered with `RetryElevated`, the origin SHALL stay parked until the linked job ends: a `Done` outcome completes the item and the origin continues; any other outcome re-parks the origin on the same item with a new generation and the outcome attached. For a finished origin, the origin's state and counts SHALL NOT change. A paused elevated job SHALL stop between actions or at the next chunk boundary through a control message to the helper.

#### Scenario: Parked origin continues after an approved retry
- **WHEN** a job parked on an access-denied failure is answered with `RetryElevated` and the fake elevation port approves and completes the action
- **THEN** the linked job ends `Completed`, the origin item is complete and the origin job continues with its next item

#### Scenario: Declined consent re-parks the origin
- **WHEN** a parked origin is answered with `RetryElevated` and consent is declined
- **THEN** the origin is parked on the same item with a new generation, the outcome `ConsentDeclined`, and skip, skip-all and abort still available

#### Scenario: A finished origin is unchanged
- **WHEN** eligible failures of a `CompletedWithErrors` job are retried with administrator rights and succeed
- **THEN** the origin job is still `CompletedWithErrors` and its failure window reports the linked job with `Done` for those items

### Requirement: CreateLinks is a first-class engine job
The operation engine SHALL execute `JobRequest::CreateLinks { kind, target_form, items }`, where each item names one target path and one link path, with the standard lifecycle, progress, pause, resume, cancel, journal and failure-decision semantics. The plan SHALL hold one item per link. Each item SHALL be checked against the kind rules and the same-provider rule before mutation. It SHALL be created through `VfsProvider::create_link` only, and SHALL NOT fall back to copying when a hard link crosses volumes. A refused item SHALL be recorded as a typed per-item failure and SHALL NOT end the job by default. For each created link, the runner SHALL record the actual effect from the execution outcome: a `LinkCreated` undo effect when the provider returned a guard, or an unavailable-undo barrier with a short plain reason when it did not.

#### Scenario: One job for a multi-item link request
- **WHEN** a create-link request for 300 selected files is submitted
- **THEN** exactly one job exists, reporting 300 items, and cancelling it partway starts no further item

#### Scenario: Cross-volume hard link does not copy
- **WHEN** a hard-link item's target and link folder are on different volumes
- **THEN** the item fails with the typed cross-device reason and no bytes are copied

#### Scenario: SFTP link records an undo barrier
- **WHEN** a create-link job completes on an SFTP mount
- **THEN** the links exist and the undo slot reports that Undo is unavailable for links on a remote connection

### Requirement: Explicit live waiting order
The engine SHALL apply a move only between two live waiting job IDs and use the same order for Active and worker admission. Bulk pause SHALL hold waiting jobs and request safe pauses from workers. Resume all SHALL only resume paused live jobs.

#### Scenario: Worker takes a free slot after an explicit move
- **WHEN** a later waiting job is moved ahead of an earlier one
- **THEN** the later job gets the next available slot and no recovery approval is implied

### Requirement: Job-scoped identity and per-parent capability checks
The operation engine MUST validate mounted provider undo identity at job start and only re-validate when provider routing changes or at batch/serial boundaries outside the jobs lock, rather than probing every mounted drive twice per item. It MUST reuse resolved per-parent provider capabilities within a job while preserving fail-closed refusal if a mount changes mid-job.

#### Scenario: Multi-file copy probes provider identity O(1) times per routing revision
- **WHEN** a durable job copies N independent files inside one destination folder without mount table changes
- **THEN** `stable_undo_identity` is invoked a bounded constant number of times (independent of N) and never while holding the queue-wide jobs lock
- **AND** changing the mount table mid-job invalidates the cached identity and refuses undo binding fail-closed

### Requirement: Proof-producing local small-file fast copy with timestamp preservation
When a local copy requests a strong mutation proof and falls within the small-file threshold, `LocalProvider::fast_copy` MUST copy using a single source open, reusable buffer, in-memory BLAKE3 proof calculation, staged publication, and preserved source last-write timestamp without falling back to generic streaming.

#### Scenario: Durable small-file copy produces a valid undo proof and preserves mtime
- **WHEN** a durable job copies a regular local file within the small-file limit
- **THEN** `fast_copy` succeeds with `Some(MutationProof)` matching the destination content
- **AND** the published file preserves the source's last-write time and remains undoable

### Requirement: Local copies carry the modified time, Windows flags and Unix permissions
A copy between local folders MUST carry the source's last-write time and, on Windows, its read-only, hidden and system flags and its named streams (the mark of a downloaded file is one), whichever way the bytes travel: one file or a parallel batch, small or large, plain, verified, throttled or part of a move to another drive. On Linux and macOS a copied file MUST carry the source's read, write and execute permissions, without setuid, setgid or sticky, and MUST NOT be open to more people than its source while its bytes arrive. A folder the copy creates MUST carry its source's permissions the same way, except that its owner always keeps full access to it, also when the job resumes after a restart; a folder that was already there MUST keep its own. Flags and permissions are best effort where the destination drive refuses them. After its copy succeeds, a move to another drive MUST remove a read-only source rather than leave it in both places; if that removal still fails, the source keeps its read-only flag. A plain permanent delete of a read-only file or folder follows the job's read-only policy (see "Read-only targets of a permanent delete follow the job's read-only policy"). Copies to, from and between SFTP servers MUST carry the last-write time and the Unix permissions of files and created folders the same way, as far as the server reports and accepts them.

#### Scenario: A private file stays private between servers
- **WHEN** a folder with a private file and a program is copied from one SFTP server to another
- **THEN** the copied folder, file and program have the permissions of their sources, and the files their last-write times

#### Scenario: A verified copy matches a plain one
- **WHEN** a job with verification copies plain, read-only and hidden files of any size between two local folders
- **THEN** each copy has its source's last-write time and flags
- **AND** undo removes every copy, read-only ones included

#### Scenario: A downloaded file stays marked
- **WHEN** a file with a `Zone.Identifier` stream is copied, or moved to another drive, on Windows, plain, fast or verified
- **THEN** the copy has the same stream
- **AND** undoing the move gives the source its stream back

#### Scenario: A private file and a program keep their permissions
- **WHEN** a file only its owner can read and an executable file are copied, or moved to another drive, on Linux
- **THEN** the first is still readable only by its owner and the second is still executable

#### Scenario: A private folder stays private
- **WHEN** a folder only its owner can open is copied, or moved to another drive, on Linux
- **THEN** only its owner can open the new folder
- **AND** a folder that already existed at the destination keeps its own permissions

#### Scenario: A read-only file moves to another drive
- **WHEN** a read-only file is moved to another local drive
- **THEN** the job completes with the file only at the destination, still read-only

#### Scenario: A download keeps the server's date
- **WHEN** a file is copied from a server that reports its modified time to a local folder
- **THEN** the local copy has that modified time

### Requirement: An internal error settles its job
A panic while a job runs MUST NOT leave the job running. The job MUST be reported as failed with a reason, and the next queued job MUST start. No final record is written, so the job is offered for resuming after a restart.

#### Scenario: The queue goes on after a panic
- **WHEN** a storage provider panics while a job calls it and another job is waiting
- **THEN** the first job is reported as failed and the second one runs

### Requirement: Progress counts each byte once
The bytes a job reports as done MUST NOT count an attempt that is repeated from the start: a copy made again after its publication was refused, or an item that stopped for a question or a pause.

#### Scenario: A copy made twice
- **WHEN** a file appears at the destination during a copy and the copy is made again to replace it
- **THEN** the bytes done equal the size of the file, not twice that

### Requirement: Cancellable delete scan and linear watch/trash scaling
Recursive delete planning MUST observe its stop/cancel predicate during traversal. Watch-patch batches over large listings MUST resolve names in O(k + n) rather than O(k * n). Linux Trash receipt discovery MUST index before/after inventories once per group rather than scanning per item.

#### Scenario: Cancelling a recursive delete scan stops promptly
- **WHEN** the cancel predicate becomes true during `scan_delete`
- **THEN** traversal stops without walking the remaining subdirectories

### Requirement: Cross-mount local native fast copy
When `MountedProvider::fast_copy` routes source and destination to two distinct `LocalProvider` mounts, it MUST execute a native local fast copy bridging those mounts while enforcing source and destination root confinement and honoring `FastCopyOptions` (including `require_proof` for small files). Cross-mount copies involving any non-local provider MUST continue to fail closed with `Unsupported`.

#### Scenario: Cross-drive local copy uses native fast copy
- **WHEN** a copy runs from one `LocalProvider` mount to another `LocalProvider` mount through `MountedProvider::fast_copy`
- **THEN** the copy succeeds via the native fast-copy path (staging under the destination mount and publishing atomically)
- **AND** cross-mount copies where either endpoint is non-local still return `Unsupported`

### Requirement: Parallel disjoint moves and non-nested directory batches
When the provider supports `parallel_items() > 1`, the operation engine MUST batch consecutive unguarded, collision-free, pairwise-disjoint same-volume `MoveEntry` items (outside `MultiRename`), consecutive non-nested collision-free `EnsureDir` items, and consecutive non-nested `RemoveDir` items into homogeneous parallel batches while preserving parent-before-child creation, child-before-parent removal, cross-device move expansion fallback, and width-one undo-receipt equivalence.

#### Scenario: Multi-file same-volume move runs in a parallel batch
- **WHEN** a job moves N disjoint files within the same volume on a provider with `parallel_items() > 1`
- **THEN** the moves execute concurrently in a `StartedBatch` rather than one serial item at a time
- **AND** if any move returns `CrossDevice` (`Expanded`), the batch halts and that item expands serially without shifting sibling indices

### Requirement: Storage-tier-aware concurrency and parallel tree scans
`LocalProvider::parallel_items()` MUST scale concurrency from the underlying volume's `StorageTier` (throttling `Hdd`/`Removable` and `Network` while allowing higher concurrency on `Ssd`/`Nvme`), `space-usage` MUST scale its worker count from the provider's concurrency budget, and `plan::scan` MUST enumerate multi-directory copy and delete subtrees in parallel when `provider.parallel_items() > 1` while preserving deterministic output and `stop()` cancellation.

#### Scenario: Parallel tree scan matches width-one plan deterministically
- **WHEN** `plan::scan` scans a multi-subdirectory tree on a provider with `parallel_items() > 1`
- **THEN** the resulting plan matches the width-one scan's items and preserves pre-order directory creation and post-order directory removal

### Requirement: Read-only targets of a permanent delete follow the job's read-only policy
A permanent delete job SHALL carry a read-only policy, one of ask, delete, skip and fail,
chosen at submission; a job submitted without one SHALL use fail, and a journal written
before this requirement SHALL read as fail. When removing a file or folder is refused and the
item's current metadata reports the read-only flag, the engine SHALL act on the policy:

- **fail**: record the item as failed with a reason that says it is read-only.
- **skip**: record the item as skipped and continue.
- **delete**: clear the read-only flag and remove the item; if the removal still fails, put
  the flag back and record the failure.
- **ask**: park the job on a read-only question naming the item, and wait for an answer.

The read-only question SHALL follow the parked-question contract: it is answered by a
command, survives the frontend that parked it, and is visible in queue inspection. Its
answers SHALL be delete and skip, each either for this item only or for every later
read-only item of the same job; cancelling the job SHALL use the ordinary job cancellation,
and items already removed stay removed. An answer for all later items SHALL be journaled so a
job resumed after a restart keeps it.

A refused removal of an item that is not read-only SHALL keep the ordinary failure handling,
including the elevation evidence of access-denied failures. The removal of a moved source
already copied keeps its own rule and is not asked about.

#### Scenario: A read-only file fails by default
- **WHEN** a delete job submitted without a read-only policy reaches a read-only file
- **THEN** the file stays in place and the item is recorded as failed with a reason saying it is read-only

#### Scenario: Asking parks the job
- **WHEN** a delete job with policy ask reaches a read-only file
- **THEN** the job awaits a decision and the parked question names that file
- **AND WHEN** the question is answered delete for this item only
- **THEN** the file is removed and the job parks again at the next read-only item

#### Scenario: Delete for all later items
- **WHEN** a parked read-only question is answered delete for all later items
- **THEN** the job removes every later read-only file and folder of that job without parking

#### Scenario: Skip for all later items
- **WHEN** a parked read-only question is answered skip for all later items
- **THEN** every later read-only item is recorded as skipped and stays in place, and its parent folder fails as not empty

#### Scenario: A read-only folder is asked about too
- **WHEN** a delete job with policy ask removes a folder whose own read-only flag refuses its removal
- **THEN** the job parks on a read-only question naming that folder

#### Scenario: The flag comes back when the delete still fails
- **WHEN** a read-only file is answered delete but removing it still fails after the flag was cleared
- **THEN** the file keeps its read-only flag and the item is recorded as failed

#### Scenario: A standing answer survives a restart
- **WHEN** a job answered delete for all later items is interrupted and resumed in a new process
- **THEN** it removes its remaining read-only items without parking

#### Scenario: Other access-denied failures are unchanged
- **WHEN** a delete job with policy ask is refused removing an item that is not read-only
- **THEN** the item is handled as an ordinary failure with its elevation evidence and no read-only question is raised
