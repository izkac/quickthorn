# Using and testing the core

A practical guide to the Phase-1 core: `quickthorn-vfs` (providers and paths),
`quickthorn-core` (the listing engine), `quickthorn-api` (the frontend boundary), and
`quickthorn-testkit` (the harness). For *why* it is shaped this way, read
[ARCHITECTURE.md](ARCHITECTURE.md) §5; this file is about how to drive it.

Every code block below is compile-checked and was executed against the real
crates before being pasted here.

## The shape of it

```
quickthorn-cli  ─┐
frontends ─┼──►  quickthorn-api  ──►  quickthorn-core  ──►  quickthorn-vfs  ──►  disk / archive / remote
           │    (wire types)   (listing engine)  (providers)
```

Three rules the layering exists to enforce:

- **Frontends never touch `quickthorn-vfs`.** They send `quickthorn-api` commands and
  queries; `quickthorn-core` owns everything below. Two functions in `quickthorn-cli`
  are the standing exception, and they are named rather than tolerated —
  see [Where the rule bends, and how far](#where-the-rule-bends-and-how-far).
- **Queries never block on I/O.** Enumeration runs on worker threads; a query
  answers from whatever has landed.
- **Frontends read a bounded window**, never a whole directory. A 100k-entry
  directory and a 10-entry one cost the frontend the same.

### Where the rule bends, and how far

The first rule used to be stated as an absolute while `quickthorn-cli` broke it in
five places, which is the worst of both: a reader could not tell a considered
exception from an oversight. Phase 3A-ii built the operation engine, and
`mkdir`, `delete` and `rename` moved onto it — submitted as jobs through
`quickthorn-api`, exactly like `copy` and `move` — without changing what any
invocation that worked before now does. (They gained the optional `--queue` and
`--wait` every job command has; nothing they already did was respelled.) That
invisibility was the test of whether the exception had been scoped honestly in
the first place.

`write` and `read` stayed on the provider, and that is a decision rather than
the remainder of the work. The engine's vocabulary is copy, move, delete,
rename and mkdir; *take bytes from stdin and put them in a file* is none of
those. Those two subcommands exist to drive the **provider's** streaming write
contract from a shell — staging, atomic publish, abandonment partway, which is
what `--fail-after-bytes` is for — and a `JobRequest::WriteBytes` invented to
make a doc sentence true would have put a test affordance into the operation
vocabulary permanently, where every future provider would have to implement it.

So the rule is: **every filesystem effect goes through `quickthorn-api` to the
engine, and the only code below that line is the two subcommands that exist to
test the line itself.** It is not an honour system.
`apps/quickthorn-cli/tests/layering.rs` walks `src/`, strips comments, and asserts an
**exact set** — which functions call a provider, which merely resolve one and
hand it to `quickthorn_ops::Engine` / `Workspace` / `ListingSession`, and every
receiver in the crate that is read from or written to at all. Exact in both
directions, deliberately: a function reaching for a provider that is not on the
list fails on the left, and a listed one that has stopped reaching fails on the
right, so the list cannot decay into a licence nobody is using. Adding a third
exception therefore means editing a test whose failure message asks you to argue
for it in review first. That is the intended cost.

---

## Part 1 — Using the core

### Listing a real directory

```rust
let absolute = std::fs::canonicalize(".")?;
let vpath = VPath::from_os_path(&absolute)?;

// Resolve which provider owns that path, and the path relative to its mount.
let mounts = MountTable::platform_local();
let (provider, relative) = mounts.resolve(&vpath)?;

// Enumeration starts on a worker thread; `open` returns immediately.
let session = ListingSession::open(provider, relative)?;

// Queries never block on I/O — they answer from whatever has landed so
// far. Querying right here is valid and returns a partial listing; wait
// for `is_complete()` when you need the final total (see below).
while !session.is_complete() {
    std::thread::yield_now();
}

let window = session.query_window(0, 50);
println!("{} of {} rows", window.rows.len(), window.total);
for row in &window.rows {
    println!("{}{}", row.name, if row.is_dir { "/" } else { "" });
}
```

`canonicalize` rather than `std::path::absolute` is deliberate: it collapses
`..` (which `VPath::from_os_path` rejects) and resolves symlinks, including the
macOS `/var` → `/private/var` case that would otherwise make every watch event
degrade to a full rescan.

**Partial results are the normal case.** `open` returns before enumeration
finishes, and each landed batch bumps the generation. Spinning until
`is_complete()` as above is fine for a CLI; a UI should instead render what it
has and re-query when a `ListingUpdated` arrives. If you do wait, bound it —
a real disk can be slow, and a CLI must not hang forever:

```rust
let deadline = std::time::Instant::now() + Duration::from_secs(30);
while !session.is_complete() {
    if std::time::Instant::now() >= deadline {
        break;
    }
    std::thread::sleep(Duration::from_millis(1));
}
```

### Sorting and filtering

Directly on the session:

```rust
use quickthorn_core::{SortDirection as CoreDir, SortKey as CoreKey};

session.set_sort(CoreKey::Size, CoreDir::Desc);
session.set_filter("report");
let hits = session.query_window(0, 50);
println!("{} matches", hits.total);

session.clear_filter();
```

Semantics worth knowing before you rely on them:

- **Dirs first, always** — the sort key orders *within* the directory/file
  partition, never across it.
- **Natural, case-insensitive names** — `file2` before `file10`.
- **Ties are a deterministic total order**, not "previous order preserved":
  equal keys fall back to natural name *ascending* (regardless of the
  requested direction), then to `EntryId`. Switching to a descending key
  therefore does not preserve the tie order the previous view happened to show.
- **Filter is a case-insensitive substring** — unless the pattern contains `*`
  or `?`, in which case it is a **whole-name glob** (`*.txt` matches `a.txt`,
  not `a.txt.bak`). Appending characters narrows incrementally; backspacing
  recomputes.
- **An empty pattern clears the filter.**

### Going through the API boundary

This is what a frontend does — the same operations as wire-level commands:

```rust
handle_command(
    session,
    Command::SetSort {
        key: SortKey::Size,
        direction: SortDirection::Desc,
    },
)?;
handle_command(
    session,
    Command::SetFilter {
        pattern: "report".to_owned(),
    },
)?;

let window = handle_query(
    session,
    Query::ListWindow {
        path: session.path().display().into(),
        offset: 0,
        len: 50,
    },
)?;
println!("generation {}", window.generation);
```

`Query::ListWindow`'s `path` must match the session's own path or you get
`CoreError::PathMismatch` — a session holds exactly one directory, so a
mismatch is a caller bug rather than a silent query against the wrong place.
The comparison is on the *rendered* path, because the wire type is a `String`
and non-UTF-8 names render lossily; see `handle_query`'s doc comment.

`quickthorn-api`'s types are snapshot-guarded (`insta`). Changing them requires
updating `crates/quickthorn-api/src/snapshots/` in the same change — that is the
P2 regression contract, not an inconvenience.

### Captured Copy and Move requests

`Query::PrepareTransfer { operation }` returns `TransferDraft { capture,
operation, count, total_bytes, destination }`. The default destination is the
inactive pane's directory. `total_bytes: None` means Unknown: directories and
symlinks are not recursively sized, and an overflowing sum is not a known total.
The workspace retains native names and `ChosenScope`; display names never
reconstruct the chosen set. A directory capture shares its parent path and
retains only native leaves, listed facts and slot stamps. Directory scope fences
pane/tab, source identity, enumeration epoch and selection revision (or the
cursor token). A later listing generation is allowed while all chosen slot
stamps survive. Find scope captures one stable hit. Mount routing changes also
invalidate the request.

`Query::ValidateTransfer { capture, destination }` returns `TransferValidation`
with echoed capture/input, optional `interpretation`, `resolved_destination`
and typed `refusal`. It creates no job and performs no writes. One source uses
`Directory` for an existing directory or a trailing separator; otherwise it
uses `ExactPath`. Multiple sources always use `Directory`. The receiving
directory or exact target's parent must exist; no implicit mkdir occurs.
Validation checks provider capabilities, self/descendant relationships and
available storage identity. It grants neither overwrite authority nor effective
ACL permission. Directory symlink destinations refuse, and cross-provider
directory transfers with insufficient identity evidence return
`IdentityUnavailable` rather than assuming separate storage.

Transfer text accepts absolute logical paths and, on Windows, drive-rooted
native paths. `/` is a separator; Windows also accepts `\`. Dot components are
normalized and `..` cannot leave the root. Relative paths, `~`, URI and native
UNC syntax are not accepted; environment variables are not expanded. Input is
bounded to 1,024 UTF-8 bytes and excludes control characters. The selected
provider owns native filename restrictions. An inactive directory that cannot
round-trip as editable text refuses preparation; raw source names remain intact.

Send `Command::ConfirmTransfer { capture, destination, interpretation }` using
the displayed interpretation. `TransferConfirmation { validation, job }` has
`job: None` on refusal. Confirmation consumes a matching current successful
preview with scoped shared-folder proof. Recorded paths, exact targets, nested
routing and unproven cross-provider storage retain fresh checks, as do callers
without a matching preview. Confirmation rechecks captured scope and routing under
the workspace lock, then creates one deferred job with
both `ConflictPolicy::Ask` and `ErrorPolicy::Ask`. A changed interpretation
returns `InterpretationChanged`; the caller displays it and needs a separate
explicit confirmation. Accepted confirmation consumes the capture, so repeated
activation cannot submit twice. `Query::ReleaseTransfer { capture }` abandons
it without submitting. Exact targets use `JobSubmission::CopyTo { source,
target }` / `MoveTo { source, target }`; legacy Copy/Move remain directory-based.

The preview worker prepares journal encoding from shared native child names,
without expanding the complete set into full paths. Finishing a successful
preview retains bounded reconciliation facts and expands only that bounded set.
Confirmation durably writes the already encoded request before returning the
job id; full-path expansion, scanning and plan journaling happen in the Preparing worker. The job
record shares its immutable request with that worker instead of cloning the
full source set under the queue lock. Preview observations grant no mutation
authority: storage changes still reach live planning, collision and error checks.

The compact intent stores one source parent and exact native child names in
journal format 7. Its durable version declaration precedes the first such
request, so older engines refuse the upgraded queue safely. Existing journals
and ordinary Copy/Move records remain readable. Replay and worker planning
validate the leaves; provider-specific syntax stays with the owning provider.

Lock-owning adapters use `prepare_transfer_validation` under the workspace lock,
`PreparedTransferValidation::perform` outside it, then
`finish_transfer_validation` or `finish_transfer_confirmation` under it. Desktop
and TUI schedule admitted provider work away from their UI loop. One permit per
workspace bounds outstanding probes, including a blocked syscall after dialog
cancellation; another probe returns `Busy`. Input revisions reject obsolete
results, and callers also discard replies for an older capture/input. There is
one retained capture, replaced by Prepare and removed by Release, acceptance or
workspace drop; a running probe may retain its old owned input until it returns.
The successful preview is retained only with that capture and input revision;
there is no persisted capture or timeout cache.

### Watching for changes

```rust
let session = ListingSession::open_with_watch(provider, relative, Arc::new(SystemClock))?;
let events = session.events();

// One event per landed enumeration batch, then one per debounced change.
for update in events.iter().take(2) {
    let quickthorn_api::Event::ListingUpdated { generation, total } = to_api_event(update) else {
        continue;
    };
    println!("generation={generation} total={total}");
}
```

Three things that surprise people:

1. **Enumeration batches emit events too.** Partial results *are* listing
   updates. The first event you receive is almost never the change you were
   waiting for — on an empty directory it is the completed (empty)
   enumeration, reporting `total=0`.
2. **Changes are debounced ~50 ms** and coalesced, so a burst of writes
   produces one patch and one event.
3. **Ambiguous or overflowing backend events become `Rescan`**, which
   re-enumerates and **reassigns every `EntryId`**. Stable ids survive in-place
   patching, not a rescan — re-resolve anything you were holding.

Dropping the session cancels the workers and releases the OS watcher.

---

## Part 2 — Driving it from the CLI

`quickthorn-cli` is the headless product loop: every core capability is reachable
without a UI, which is what makes the engine testable at all in Phase 1.

```bash
cargo run -p quickthorn-cli -- ls /some/dir --offset 0 --len 50
cargo run -p quickthorn-cli -- sort /some/dir --key size --desc
cargo run -p quickthorn-cli -- filter /some/dir 'rep'
cargo run -p quickthorn-cli -- filter /some/dir '*.txt'
cargo run -p quickthorn-cli -- watch /some/dir --take 2
cargo run -p quickthorn-cli -- bench --check
```

- `ls`/`sort`/`filter` take `--offset`/`--len` (default `0`/`50`) and print one
  name per line, dirs first.
- `sort --key` accepts `name|ext|size|mtime`; add `--desc` to reverse.
- `watch` prints `ListingUpdated generation=<g> total=<t>` per event and exits
  after `--take N`. Remember that enumeration events count toward `N`.
- `bench` runs the §3 budget suite against a generated stress tree. `--check`
  exits non-zero naming every violated budget; `--entries N` shrinks the tree
  for fast iteration (CI always runs the default 100 000).

There is also a fixture mode behind the default-on `dev-fixtures` feature:
`ls --provider fake --fixture <toml>` lists a `FakeVfs` built from TOML.

---

## Part 3 — Testing against the core

### Which command to run

Run the **narrowest** command for what you changed; the full workspace suite
belongs at verify time, not after every edit.

| Change | Command |
|---|---|
| Engine logic | `cargo test -p quickthorn-core` |
| Provider / paths | `cargo test -p quickthorn-vfs` |
| CLI | `cargo test -p quickthorn-cli` |
| Wire types | `cargo test -p quickthorn-api` (then `cargo insta review`) |
| Anything, before finishing | `cargo test --workspace` |

Gates that CI enforces and you can reproduce locally are listed in
[monorepo.md §2](monorepo.md#2-installing-and-running).

### `FakeVfs` — the default harness

Test core logic against `FakeVfs`, not a real disk. Real-disk tests exist to
validate *providers*, not the engine above them.

```rust
// Identity-only route-policy tests can opt into Local/Network/Archive using
// `.with_kind(ProviderKind::Local)`. The default is Virtual; the fixture
// remains in memory and never gains native OS path capabilities.
let vfs = FakeVfs::builder()
    .dir("/")
    .dir("/src")
    .file("/report.pdf", 5_000)
    .file("/notes.txt", 120)
    .hidden_file("/.secret", 1)
    .build();

let session = ListingSession::open(Arc::new(vfs), VPath::parse("/")?)?;
while !session.is_complete() {
    std::thread::yield_now();
}
assert_eq!(session.len(), 4);
```

`FakeVfs::from_toml` loads a committed fixture instead. The `*_named` builder
methods take a `VfsName`, which is how you get **non-UTF-8 names on any host
OS** — including Windows and macOS, where you cannot create such a file:

```rust
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

let raw = OsString::from_vec(vec![b'b', 0xFF, b'd']);
let vfs = FakeVfs::builder()
    .dir("/")
    .file_named("/", quickthorn_vfs::VfsName::from(raw), 10)
    .build();
```

Project places tests can declare metadata-only links with
`symlink("/project/.quickthorn", Some(TargetKind::Dir))` or the lossless-name
`symlink_named(parent, name, target_kind)` counterpart. `None` means a broken
or unknown target. TOML fixtures use `kind = "symlink"` with optional
`target_kind = "dir"` or `"file"` and `hidden`. These nodes have no target path
or content: ordinary metadata and listing expose the declared hint, strict
`metadata_no_follow` reports `Symlink { target: None }`, and reads refuse the link.

`read_bounded_no_follow(path, limit)` returns at most `limit + 1` configured
bytes, including for files that declare a huge size without storing content.
Both strict operations support the existing fault rules, stepped clock and
hang gates. `call_count(OpKind::MetadataNoFollow)` and
`call_count(OpKind::ReadBoundedNoFollow)` count attempts independently of ordinary
`Metadata`, `Read` and `List`, including failures and calls still held in a hang
gate. Snapshot these totals before a cached query to prove it performed no I/O.

`FakeVfs` deletes read-only entries by default. `.refusing_read_only_deletes()`
(on the built `FakeVfs`) makes `delete` of an entry carrying the read-only flag
fail with `AccessDenied`, as Windows does, until `set_attributes` clears the
flag. Fault rules still apply first, so `.after_calls(1)` on `OpKind::Delete`
fails the retry after the flag is cleared.

### Deterministic watch tests

Pair a scripted watch stream with a stepped clock and debounce becomes exact
rather than timing-dependent:

```rust
let vfs = FakeVfs::builder().dir("/").file("/a.txt", 1).build();
let root = VPath::parse("/")?;
let script = vfs.watch_script(&root);
let clock = Arc::new(TestClock::new(Duration::ZERO));

let session = ListingSession::open_with_watch(Arc::new(vfs), root, clock.clone())?;

script.emit(WatchEvent {
    kind: WatchEventKind::Created,
    path: VPath::parse("/b.txt")?,
});
// Nothing is applied until the debounce window elapses on the injected clock.
clock.advance(Duration::from_millis(60));

let _ = session.generation();
script.close();
```

`WatchScript` also has `emit_error` (a mid-stream provider failure) and
`close` (stream termination). Bursts are just several `emit` calls before one
`advance`.

> **Caveat.** `quickthorn-core`'s own tests cannot use `quickthorn_testkit::TestClock`:
> quickthorn-testkit depends on quickthorn-core, so as a dev-dependency it is a *second*
> instance of the crate and its `Clock` impl is a different trait. `quickthorn-core`
> defines a local `LocalTestClock` for this reason — see the comment on it in
> `session.rs`. Tests **outside** quickthorn-core use `TestClock` normally.

### Operation observation (queue, transfer detail, file windows)

The engine owns transfer observation. Frontends (and tests) read it through
additive `quickthorn-api` queries — `QueueSummary`, `QueueWindow`, `TransferDetail`,
`FileOutcomeWindow` — and `Command::AcknowledgeIssues`. Existing `Jobs` /
`Job` / `JobErrors` and pause / resume / cancel / conflict / recovery / Undo
shapes stay compatible.

Product bounds, not preferences:

- `QueueWindow` and `FileOutcomeWindow` take an explicit `len`, capped at 128
  (`MAX_ROW_WINDOW_LEN` / `MAX_FILE_OUTCOME_WINDOW`). Oversize requests return
  typed `WindowLenExceeded` before the engine is asked. `len: 0` is a
  count-only read (totals and generation, no rows).
- Completed file-outcome rows sit in an engine-owned ring: 1,024 per job,
  8,192 engine-wide; oldest evicted first. The current item is stored
  separately and is never evicted while it runs. An evicted or never-recorded
  position is `Expired` / unavailable — not Waiting or Success, and not the
  same as `UnknownJob`.
- Rate and approximate ETA come from at most 32 byte/time samples over the
  last five seconds of **active** transfer. Tests drive this with the stepped
  clock: assert sample/work counts, not wall-clock. Rate needs two samples
  spanning 250ms; pause/conflict intervals do not count; resume, item/provider
  change, and recovery reset the window. Rate/ETA expire after five seconds
  without a fresh sample, and are absent while queued, paused, blocked, or
  finalizing.
- Elapsed time is monotonic time since execution started **in this process**,
  including user pauses. Recovered pre-process elapsed is unavailable.
- File-outcome row bytes are engine-owned. Do not infer a row's transferred /
  total bytes from the current item.
- Acknowledgement is session-scoped and versioned. It does not clear failures,
  remove history, or resolve a conflict. After restart, recovered terminal
  issues may show as unreviewed again.

Use `FakeVfs` for copy accounting and the injected clock for timing
freshness. Progress events still follow existing item/byte thresholds — no
timer per job and no event per file-list row. A second process reading the
journal reports volatile samples unavailable; there is no daemon.

#### Parked questions and safe answers

`Query::Job` reports collision-only `JobInfo.parked_on`, non-collision
`parked_failure: Option<JobFailure>`, `decisions: Option<ParkedDecisions>` and
`pending_failure_count`. `JobFailure` carries source, target, reason and
`FailureOrigin::{Scan, Item}`. Unanswered attempts are pending, not finalized
failures. `ParkedDecisions::{Collision, Failure}` carries per-choice
`DecisionAvailability::Available` or `Unavailable { reason }`; `None` means no
question. Frontends must use those choices, rather than infer safety from an
error string. Collision facts describe the recorded incoming/existing objects;
missing kind/size/mtime facts stay unavailable after recovery, without metadata
reads to invent historical values.

`ResolveConflictNamed(NamedConflictResolution { job, name,
expected_generation })` supplies one raw basename. It has no apply-to-all or
policy conversion. Names are not trimmed; empty names, `.` / `..`, slash,
backslash, NUL and provider-invalid native geometry refuse. The engine durably
retargets the item (and planned descendants where applicable) before execution
and repeats ordinary write-time collision checks. An occupied supplied name
parks again without overwriting. Ordinary `ResolveConflict` and its
`apply_to_all` remain separate; derived Rename and supplied-name availability
are distinct. For example, derived Rename cannot retarget a directory's planned
descendants, and overwrite cannot replace an existing directory.

`ResolveFailure { job, decision, expected_generation }` accepts `Retry`, `Skip`,
`SkipAll` or `Abort` only for the current failure. Skip finalizes it as failed;
SkipAll also makes later failures in this job continue without parking. Abort
ends Cancelled while retaining completed effects and truthful counts. Retry
requires positive evidence for the exact attempt and plan range: `RetryProof`
is `BeforeMutation`, `SourceUnopened`, `AtomicStagingAbandoned` or
`ExactOverwriteRestored`, rather than `Unknown`. Effects and unavailable-reason
lists must be empty and source/target/range must match. Copy/CreateFile and pack
have their own shape checks; MoveEntry, directory creation and Trash require
BeforeMutation. Initial Scan failures and Remove, including source cleanup after
a landed Move copy, have no safe Retry. Missing older proof defaults to Unknown.
Public decision annotations are recomputed, never trusted as replay permission.

The journal syncs `PendingFailure` and `FailureResolved` before exposing the
corresponding state/count change. Complete scan coverage is recorded after all
planned Items: a synced `ScanCoverage` record commits that plan even if the
following `Planned` record is torn, preserving accepted scan answers instead of
rescanning skipped sources. Answers consume exact failure identities so replay
does not count them twice. An accepted Retry recovered as Queued work still
requires `ResumeRecovered`; querying or answering another job does not start it.
Format 6 carries the new decisions/exact requests and optional lossless native
path overlays; malformed, foreign or pre-format-6 overlays refuse recovery.

All three answer commands can carry the displayed `expected_generation`.
Stale, wrong-kind or unavailable answers refuse without silently obtaining a
new observation. Omission answers the current question. Generation belongs to
one engine lifetime; it is not a cross-process restart comparison token. Cards
can be dismissed without answering because the durable job owns the question.
CLI answers are `quickthorn-cli queue resolve-named` and `queue resolve-failure`;
their flags and live stdin examples are in
[running-quickthorn.md](running-quickthorn.md#the-operation-queue).

The copy/move acceptance report
records the 2026-10-16 gate: nine CLI tests and Windows WebView2 native acceptance
with 610 checks and 61 captures. Positive native Retry used the generic copy
path with a real source-read sharing failure; it does not prove default native
fast-copy Retry safety or Linux GUI/macOS acceptance.

### Fault injection

Faults are **scheduled**, not flagged: a rule says which operation on which
path fails, *when* it starts failing, and what failing means.

```text
FaultRule = effect  ×  target(op kind, scope)  ×  trigger

effect  : fail(op, err) | short_write(cap) | delay(op, duration) | abandon()
scope   : .on_path(p) | .on_nth_path(n) | (default) any path
trigger : .after_calls(n) | .after_bytes(n) | (default) from the first call
```

Each line below is its own illustration — see the note after the block before
scheduling several at once.

```rust
let vfs = FakeVfs::builder().dir("/").build();

// EACCES on the third mkdir, whichever paths they are.
vfs.schedule(FaultRule::fail(OpKind::Mkdir, denied()).after_calls(2));

// ENOSPC at byte 1 GB of one file: the write accepts exactly that many
// bytes, then the next chunk returns the error.
vfs.schedule(FaultRule::fail(OpKind::WriteChunk, no_space()).on_path(&dest).after_bytes(1 << 30));

// A torn write: accept at most 3 bytes per offer, with NO error. A caller
// that ignores the accepted count silently loses the remainder.
vfs.schedule(FaultRule::short_write(3).on_path(&dest));

// The second write of the fourth file.
vfs.schedule(FaultRule::fail(OpKind::WriteChunk, denied()).on_nth_path(4).after_calls(1));

// Latency, charged to `vfs.clock()` — nothing sleeps.
vfs.schedule(FaultRule::delay(OpKind::Read, Duration::from_secs(2)).on_path(&src));
```

`OpKind::Write` is *opening* a handle; `OpKind::WriteChunk` is one chunk
offered to an open one. Scoping is by (path, op kind), so failing `write` on
a path leaves `read`, `list` and `metadata` on it working — which is what
makes "fail the copy's write while its read proceeds" testable.

**`on_nth_path(n)` counts per rule, not per `FakeVfs`.** The ordinal is over
the distinct paths *that rule* has seen for its own operation kind, from the
moment it was scheduled. So scheduling the `on_nth_path(4)` example alongside
the `short_write` one above and then writing `dest` first makes `dest` the
first path, and the rule lands on the third file the reader meant, not the
fourth. Give a sequence rule its own fixture, or count the writes the whole
scenario performs.

**Assert that the fault actually fired.** A schedule that never matched — a
misspelt path, the wrong op kind — otherwise looks exactly like a passing
test:

```rust
assert!(vfs.unfired_faults().is_empty(), "{:?}", vfs.unfired_faults());
assert_eq!(vfs.fault_reports()[0].fired, 2); // as often as your scenario should fire it
```

`Fault::Error` is retained as sugar: `vfs.inject(&path, Fault::Error(err))` is
`FaultRule::fail(OpKind::List, err).on_path(&path)`.

Per-entry errors during enumeration are *recorded*, not fatal — check
`session.error_count()` / `session.first_error()`. A directory with one
unreadable entry still lists the rest.

### Crash simulation — abandon and inspect

`FaultRule::abandon()` simulates a process that died mid-write. It is
addressed exactly like a failure — `.after_bytes(n)` for "died at byte n",
`.after_calls(n)` for "died on the n+1th chunk" — and differs in what it does
to the staged content:

| | the chunk that fires | afterwards |
|---|---|---|
| `fail(WriteChunk, err)` | returns `err` | what landed stays **staged and inspectable** until the caller drops or finishes the handle |
| `abandon()` | returns a "simulated crash" error | the staging slot is **already gone**, discarded at the failing chunk |

**Neither can publish.** A failed chunk poisons the handle: `finish()` refuses
and abandons, so the destination keeps its previous content in full. That is
`WriteHandle`'s rule, not `FakeVfs`'s — a caller that "handles" a mid-file
`ENOSPC` by finishing anyway would otherwise replace a good file with a prefix
of a new one.

What still differs is what the caller can *see*, and it is the reason
`abandon()` is an effect of its own: a survivor gets the provider's typed
error and can inspect exactly what landed before deciding; a caller that was
killed gets neither. A test asserting only "the destination is absent" would
pass for both.

```rust
let dest = VPath::parse("/big.bin")?;
vfs.schedule(FaultRule::abandon().on_path(&dest).after_bytes(4));

let mut handle = vfs.write(&dest, WriteOptions::default())?;
assert_eq!(handle.write(b"0123456789")?, 4); // stops exactly on the budget
assert!(handle.write(b"456789").is_err());   // the process died here
assert!(handle.finish().is_err());           // ...and cannot publish
```

Then inspect what survived. `vfs.inspect(&dir)` returns a `MediumSnapshot`
covering **both** halves of the medium — the published entries `list` would
show, and any write still in flight towards that directory, in the order the
handles were opened:

```rust
let snapshot = vfs.inspect(&VPath::parse("/")?)?;
assert_eq!(snapshot.names(), Vec::<String>::new());
assert_eq!(snapshot.staged, Vec::new()); // no leftover staging slot
```

Either half alone is a half-truth: a clean listing says nothing about a
staging slot that leaked, and empty staging says nothing about a destination
that got published when it should not have. `inspect` deliberately does not
consult the fault schedule, so a rule that fails `list` cannot also blind the
assertion checking what that failure left behind. `vfs.in_flight_writes()`
remains the cheap global count.

**Two limits, stated plainly.**

1. This is **abandon-and-inspect**: nothing here restarts anything, and only
   a handle dies, never the process. `ARCHITECTURE.md` §8.1's
   crash-and-restart simulation now exists alongside it, in
   `quickthorn-ops/tests/crash.rs` — the engine runs in a **child process** and the
   parent sends `SIGKILL` at each journal checkpoint in turn.

   The split is not incidental. A panic *unwinds*, which runs
   `WriteHandle::Drop`, which abandons the staging artefact cleanly — so a
   crash simulated in-process exercises the one path that already works. Only
   an un-catchable signal leaves the orphan that recovery exists for, and only
   a separate process can be sent one. What is still out of reach on both
   sides is resuming *within* a single file (a checkpoint is an item boundary,
   because that is where atomic publish lands — ADR-0012, ADR-0013) and true
   power loss, which no test can produce.
2. In `FakeVfs` a leaked staging slot is unreachable by every operation *by
   construction*, because staged bytes never enter the node map. "No
   enumerable temporary" is therefore true here for a reason that says nothing
   about a real filesystem, where the same leftover would be an ordinary
   directory entry. The assertion that earns that claim is `LocalProvider`'s,
   against a real temporary directory; `inspect` exists so the in-memory half
   is at least checked rather than assumed.

### The write-side conformance suite

Every provider's write side is verified by **one** suite, parameterised over a
provider factory — `quickthorn_testkit::conformance`. Per-provider test sets are how
you end up with an engine that passes every in-memory test and corrupts real
files: the semantic that differs is exactly the one nobody wrote the same
assertion for twice.

```rust
use quickthorn_testkit::conformance::{self, Expectations, ProviderInstance, ProviderUnderTest};

let under_test = ProviderUnderTest::new("FakeVfs", Expectations::default(), || {
    ProviderInstance::new(Box::new(FakeVfs::empty()))
});
conformance::run(&under_test).assert_conformant();
```

Four things about it are load-bearing:

- **A factory, not an instance.** Every case builds a fresh provider, so no
  case can pass on an earlier one's leftovers. A real-filesystem provider hands
  its `TempDir` to `ProviderInstance::owning`, whose `Drop` removes the root —
  "fresh per case" and "writes only inside a directory it owns" become the same
  mechanism instead of two conventions that drift apart.
- **Expected differences, never omitted cases.** Where a platform forces a
  provider's hand — case sensitivity, rename-over-existing, reserved names,
  path length — the registration *declares* it through `Expectations` and the
  case asserts **that** outcome. A field never makes a case disappear; it
  selects which assertion the case makes.
- **No silent skips.** A case with nothing to assert reports a skip carrying
  its reason, and `assert_conformant` refuses a report containing *any* skip.
  A caller that expects skips names them with `assert_conformant_with_skips`.
- **Failures are collected, not fatal.** Every one names the provider, the
  case, and the `vfs-write` requirement it discharges.

Capability flags are checked in both directions: a flag reported `true` must
have its operation succeed on a valid input, and a flag reported `false` must
have it return `Unsupported` naming *that* operation, **having changed
nothing**. The second half is checked by fingerprinting the medium before and
after — a recursive walk recording each entry's kind, size, hidden flag and a
content digest — so it proves as much as that walk can see, and no more:

- a provider that cannot `list` yields a constant fingerprint, and the check
  asserts nothing at all;
- a provider that can list but cannot `read` has every digest degrade to
  `<unreadable: …>`, so a corruption that keeps a file's length is invisible
  (a length *change* is still caught, by the size on the entry line).

Neither hole is closable from inside the suite, which is why they are written
down rather than implied.

The suite is only worth anything if it discriminates, so that is a committed
test rather than a claim: `crates/quickthorn-testkit/tests/conformance.rs` registers
thin wrappers that each delegate to `FakeVfs` and break exactly one covered
semantic (mkdir onto an existing path, a clobbering rename, a write that
publishes early, a publish that replaces a directory, a non-recursive delete
that recurses, a write that drops bytes, one that keeps the length and loses
the content, a refusal with the wrong typed error, a refusal naming the wrong
operation, and refusals that corrupted or truncated a file on the way out),
and asserts the suite fails **those cases, for those reasons, and no others**
while `FakeVfs` still passes everything in the same run.

### Hostile filenames on a real filesystem

```rust
let dir = tempfile::tempdir()?;
let applied = quickthorn_testkit::materialize(dir.path())?;
println!("{} fixtures apply on this OS", applied.len());

let provider = LocalProvider::new(dir.path().to_path_buf());
let entries: Vec<_> = provider
    .list(&VPath::parse("/")?, Default::default())
    .expect("list")
    .collect();
assert_eq!(entries.len(), applied.len());
```

`materialize` creates only the fixtures that are legal on the host and returns
what it created, so the exact-set assertion above holds on all three OSes.
`apply_to_fake` does the same against a `FakeVfs` builder, where every fixture
applies regardless of host. Coverage includes Unicode normalization pairs,
emoji, embedded newlines, trailing dots and spaces, reserved Windows device
names, case-collision pairs, and raw non-UTF-8 bytes.

### Stress fixtures and benchmarks

```rust
let dir = tempfile::tempdir()?;
quickthorn_testkit::materialize_stress_tree(dir.path(), 100_000)?;

// Pin the stat pool for reproducible measurement.
let provider = LocalProvider::new(dir.path().to_path_buf()).with_stat_workers(4);
```

Creating 100 000 files takes real wall-clock time — build the tree once,
outside anything you are timing.

### Network catalogue, routes and discovery

A pane tab owns a typed `PaneRoute` (`file`, `network`, or `server`) instead of
always a directory path. `Workspace::network_catalogue(view, &CatalogueQuery)`
projects saved records, mounted instances and discovery observations into a
bounded `CatalogueResult` (default 64 rows / max 256 / `len: 0` for count-only);
it does no network or capacity I/O — proven with a panicking `DiscoveryProbe` and
`SmbNetwork` fake that would fail the test if either were called. File-only
commands and queries (copy/move/delete, the viewer, `ListWindow`, …) are refused
on `network`/`server` routes with a typed `CoreError`/`ApiErrorKind::NotFileRoute`
rather than acting on stale hidden file state.

Share browsing (`locations.browse_shares`) and the assisted SMB open
(`locations.open_smb_assist`) run on a worker outside the workspace lock and
capture `{pane, tab id, route generation}` before navigating, so a late
completion for a tab the user has since left or closed cannot clobber the new
route; two mount instances of the same share come back as
`CoreError::AmbiguousMount { candidates }` instead of picking one.

Test seams (all fakes, no real network): `FakeDiscovery::scripted(vec![snapshot])`
for discovery rounds (empty/partial/unavailable), `FakeSmbNetwork::push_browse(Ok(..)
| Err(..))` for one queued SMB browse result, and the existing
`--smb-fixture`/`--discovery-fixture` CLI JSON files for product-loop tests. See
`crates/quickthorn-core/tests/network_catalogue.rs`, `discovery_observations.rs`,
`share_browse_generations.rs` and `open_intent_guards.rs` for worked examples.

Session v2 stores the typed route and history; the loader keeps the exact legacy
v1 bytes in `session.toml.v1.bak` on first conversion and refuses to overwrite the
store on a malformed or unknown version. See
[running-quickthorn.md](running-quickthorn.md) "The workspace session" for the CLI-driven
walkthrough and downgrade steps.

### Saved connection records and the attempt coordinator

Saved SFTP/SMB records live in a versioned `connections.toml` (`version = 1`) with
one opaque, stable `id` per record. `connections.create` / `.update` / `.rename` /
`.forget` address that id; the older nickname commands remain compatibility
adapters resolved by unique name. A legacy file without `version` or per-record
`id` is migrated in place on first read, preserving every other field and
publishing the original bytes as `connections.toml.v1.bak`; the replacement is
atomic, malformed/unknown schemas and duplicate ids fail typed without a rewrite,
and a newer schema is never silently downgraded. The example schema sits beside
the loader at
[`crates/quickthorn-core/examples/connections.example.toml`](../crates/quickthorn-core/examples/connections.example.toml).
Credentials stay in the OS keychain, keyed by the existing protocol/account
identity — never in the store.

`Workspace` also owns one bounded attempt coordinator
(`crates/quickthorn-core/src/workspace/connection_attempts.rs`): typed stages
(validating, verifying host, credentials required, authenticating, awaiting OS,
locating mount, opening, finished), a caller-named attempt id, generation,
deadline and subscribers. Admission caps at 32 pending attempts and retention at
128 terminal outcomes; each attempt accepts 32 subscribers, and terminal windows
default to 64 with a hard cap of 128. Slow provider/OS work runs outside the
workspace lock, so a held remote leaves local listing and navigation responsive.
Cancel stops cancellable workers; **Stop waiting** abandons a subscriber's
navigation for an OS window Quickthorn cannot close, and a late mount reconciles into
the catalogue without navigating a moved or closed tab. Results report connection,
folder open, shortcut save and keychain write separately, and the `retry_*`
commands re-run only the failed step (`retry_save` does no network work).
Credential storage requires explicit, unchecked-by-default consent and successful
authentication.

`retry_listing` admits only a failed folder half over its original successful
connection. It returns admission, then exposes the same attempt ID and original
generation as exclusive Pending `opening`; the old connection/open/save/keychain
halves and live credential remain privately owned. One existing bounded worker
probes metadata and listing through the captured provider and relative path.
Completion validates the current Location, route identity and provider Arc before
changing only folder access. It starts no new connection attempt or explicit
re-authentication and performs no remount, navigation or persistence. Existing
provider reconnect/backoff remains unchanged.
Cancellation/deadline restores the separate halves with a folder refusal; late
work only releases its resources. A cancelled worker stays charged against the
shared 32-worker admission budget until its report is consumed and it is reaped.
Pending retry owners cannot be evicted by terminal retention. Their credential
pin remains in place through completion-batch reconciliation, including when an
earlier connection completion prunes other retained credentials.

In CLI scripts ordinary `exec` settles this work before the next directive;
`exec-nowait` returns admission so `query connection-attempt` can observe Pending.
Neither command acceptance nor a settled usable connection implies folder success:
read the terminal folder outcome. Explicit `retry_open` remains separate, including
after a recovered folder belongs to a retained Unavailable tab.

Legacy `connections.connect` / `locations.connect` route through the same
coordinator rather than a second lifecycle. Regression coverage lives in
`crates/quickthorn-core/tests/connection_attempt_wire.rs`,
`network_connections_regressions.rs` and `legacy_connection_routing.rs`, with the
product loop in `apps/quickthorn-cli/tests/workspace_network_connections.rs`
(`--opener` / `--credential` fixtures).

Hosts can attach an ephemeral known-hosts default through
`Workspace::set_folder_connection_options` and inspect it through
`connection_known_hosts_path`. SFTP admission captures an explicit internal
legacy path first, then that host default, then the provider default. Addressed
Begin never accepts a machine path from wire arguments or inherits folder
accept-new/insecure consent. Pending attempts share only the same effective
trust-file context. CLI attaches its existing SFTP options; TUI attaches its
resolved `QUICKTHORN_SFTP_KNOWN_HOSTS` path before any Begin.

Startup restore uses that same coordinator: local and catalogue tabs become
usable without waiting for remotes, and a known remote that cannot open stays
`PaneRoute::Unavailable` rather than a same-path local folder. Empty cache is
valid; never invent rows. `StopRecoveryAttempt` is addressed by attempt ID (not
a second UI timer) and discloses affected jobs; ordinary job Cancel stays
job-scoped. SFTP may resume a byte-exact copy through the existing retry; SMB
remount is explicit and never claims offset resume. Native N13 / Waiting-band /
denied-folder states are CLI/core-proven, not Playwright-proven — see
recovery evidence.

### Writing regression guards that don't flake

The hard-won lesson of Phase 1: **count work, don't time it.**

Anything asserted in `cargo test` should assert an algorithmic quantity —
filter evaluations, landed batches, comparison counts — not elapsed
milliseconds. Counter assertions are exact and cannot flake on a loaded CI
runner; timing assertions can, and a flaky gate gets ignored, which is worse
than no gate. Wall-clock belongs in `quickthorn-cli bench --check` and
[benchmarks.md](benchmarks.md), not in unit tests.

Two live examples: `filtered_enumeration_scaling` counts per-entry filter
evaluations to prove filtering during enumeration is not quadratic, and the
batch-count guard asserts an absolute cap on `ListingUpdated` emissions to
prove batching happens at all.

And make failures loud. A test that can silently skip — because a privilege is
missing, or a platform check bailed early — must fail in CI rather than pass
vacuously; `quickthorn-vfs`'s `skip_unless_ci` helper is the pattern.

---

## Related reading

| Topic | Where |
|---|---|
| Why the layering is this way | [ARCHITECTURE.md](ARCHITECTURE.md) §5 |
| Performance budgets and how to measure honestly | [benchmarks.md](benchmarks.md) |
| Mutation-testing baseline and survivor triage | [mutation-testing.md](mutation-testing.md) |
| Everyday commands, CI gates, coverage floors | [monorepo.md](monorepo.md) §2 |
| Testing philosophy and the regression contract | [ARCHITECTURE.md](ARCHITECTURE.md) §8 |
| Workspace session/route CLI grammar, fixture flags, migration/downgrade | [running-quickthorn.md](running-quickthorn.md) "The workspace session" |
