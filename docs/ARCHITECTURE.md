# Quickthorn — Founding Architecture

**Status:** Founding document, v1.0 (2026-07-23)
**Scope:** This document defines the vision, non-negotiable principles, technology choices, and system architecture of Quickthorn. It is the reference against which design decisions are judged. Changes to the *Founding Principles* section require deliberate, documented justification.

**Agent companions** (prefer these for day-to-day orientation; this file remains authoritative for P1–P4, budgets, keymap, and reliability): [architecture-map.md](architecture-map.md) · [monorepo.md](monorepo.md) · [tech-stack.md](tech-stack.md) · [AGENT-INDEX.md](AGENT-INDEX.md) · [../AGENTS.md](../AGENTS.md).

---

## 1. Vision

Quickthorn is a modern, cross-platform, dual-pane file manager in the spirit of Total Commander — but focused, cleaner, and better looking. It is not a feature-parity clone. Total Commander's value is its keyboard-driven working model and its "everything is a directory" abstraction; Quickthorn keeps that soul and sheds the accumulated sprawl.

Target platforms: Linux, Windows, macOS — all first-class from day 1.

**What Quickthorn is:**

- Keyboard-first. The mouse always works, but every workflow is complete without it.
- Dual-pane, tabbed, with a background operation queue.
- One consistent abstraction: local disks, archives, and (later) remote systems are all browsable directories.
- Fast. Perceived speed is a feature, measured and enforced (see §3).

**What Quickthorn is not:**

- A file manager with a plugin marketplace bolted on before the core is excellent.
- An Electron-style everything-app.
- A reimplementation of every Total Commander menu item.

---

## 2. Founding Principles

These four principles are load-bearing. Every design and code review should ask whether the change honors them.

### P1 — Performance is a foundation, not an optimization pass

Speed, optimized code, and a foundation that supports future optimization and extension are founding stones and get special care **from day 1**.

Consequences:

- **Performance budgets are part of the spec** (§3) and enforced by benchmarks in CI. A regression against a budget is treated like a failing test.
- **Architecture is chosen for its performance ceiling**, not just its convenience. Data-heavy paths (directory listing, sorting, filtering, searching) live in Rust; the UI layer only ever handles the visible slice of data.
- **No accidental O(n) over the full listing in the frontend.** The frontend never holds the full contents of a large directory; it requests pages/windows from the core.
- **Extensibility is designed through narrow, stable interfaces** (VFS provider trait, operation engine, frontend API) so that adding capability never means threading changes through the whole stack.
- Benchmark harness exists before the first feature is "done". The canonical stress test: a directory with **100,000+ entries** must enumerate, sort, filter, and scroll within budget.

### P2 — Headless backend, swappable frontend

The backend (**quickthorn-core**) can do *everything* and can be run and tested headless, **from day 1**. The frontend is a replaceable client.

Consequences:

- **All product logic lives in `quickthorn-core`**: navigation, selection semantics, VFS, file operations, search, configuration, keybinding resolution, history, session state. If a behavior can be described without pixels, it belongs in core.
- The frontend is a **thin view layer**: it renders state, forwards input, and owns nothing but presentation concerns (layout, theming, animation).
- Core is exposed through a **versioned frontend API** (§6) — a well-defined boundary of commands, queries, and event streams. Any client that speaks this API is a valid frontend.
- **`quickthorn-cli` exists from day 1** as living proof of headlessness: a scriptable client used for integration tests, benchmarks, and debugging. If a feature can't be driven from `quickthorn-cli`, it isn't finished.
- **Two shipping frontends are planned from the start**: `quickthorn-desktop` (Tauri) and `quickthorn-tui` (ratatui, for bash/ssh sessions and servers). The TUI consumes core **in-process** — same Rust binary, no IPC — which is why the frontend API is Rust-native types first and serialization second. A second real frontend keeps P2 honest in a way a CLI alone cannot.
- Tests target core directly. UI tests only cover presentation.

### P3 — Total Commander keybindings by default

For the most important commands, Quickthorn uses Total Commander's bindings so a TC user can switch with their muscle memory intact. We deviate **only** when a TC binding genuinely doesn't make sense today and a clearly better alternative exists — and every deviation is recorded in the deviation table (§7.2).

Consequences:

- The default keymap (§7) is a compatibility contract, not a suggestion.
- Keybindings resolve to **named commands** in core (`file.copy`, `panel.switch`, …). Keymaps are data, fully rebindable, with the TC-compatible map as the shipped default.
- Deviations require a written rationale in this document (or its successor keymap spec).

### P4 — Nothing ever regresses: excellent coverage and a dedicated core test harness

Quickthorn is a tool people trust with their files. Excellent test coverage and a purpose-built testing harness for the Rust core are founding stones: once a behavior works, it stays working, and reliability is engineered — not hoped for.

Consequences:

- **A dedicated harness crate, `quickthorn-testkit`** (§8.1), exists from day 1 and is treated as a product in its own right: deterministic in-memory filesystems, fault injection, scenario fixtures, and crash-safety simulation for the operation engine.
- **Every bug fix ships with a regression test that failed first.** The test references the issue; the fix without the test does not merge. The regression suite only ever grows.
- **Coverage is measured and gated** on the core crates (§8.4) — with the explicit understanding that coverage is a floor, not the goal; property tests, fault injection, and mutation testing are what make the tests *mean* something.
- **Core has a no-panic policy** (§8.5): a panic in `quickthorn-core`, `quickthorn-vfs`, or `quickthorn-ops` is by definition a bug. All fallible paths return typed errors; `unwrap`/`expect` are lint-denied outside tests.
- **Correctness under failure is tested, not assumed**: I/O errors, disk-full, permission denials, and process death mid-operation are first-class test scenarios, because that is exactly when a file manager must not lose data.

---

## 3. Performance Budgets

Budgets are measured on mid-range hardware, release builds, warm OS cache unless stated. The reference machine, the measured numbers, and the measurement rules are recorded in [benchmarks.md](benchmarks.md) — read it before claiming a budget is met or missed. Enforced in CI by `quickthorn-cli bench --check` (budget × `QUICKTHORN_BENCH_MULTIPLIER`); the Criterion benches are the calibration instrument and run in CI as a smoke gate only, so they enforce nothing on their own.

| Metric | Budget |
|---|---|
| Cold start to interactive UI | < 500 ms |
| Warm start to interactive UI | < 200 ms |
| Enumerate directory, 100k entries (warm) | < 150 ms |
| Re-sort 100k entries (any column) | < 50 ms |
| Type-to-filter keystroke response, 100k entries | < 30 ms |
| Frontend page fetch (one IPC roundtrip, ≤ 200 rows) | < 5 ms |
| Scrolling the file panel | 60 fps, no dropped frames on page-scroll |
| Navigation (Enter into an average directory) | < 50 ms perceived |
| Idle memory (two panes, average dirs) | < 150 MB total incl. webview |
| Copy throughput (local disk, large files) | ≥ 95% of `cp` / Explorer baseline — **measured green** on the calibration host via `soak copy-tree --profile smoke --check` after `f75-local-copy-fast-path` (LocalProvider `copy_file_range` / reflink fast path; 0.95 floor unmoved, ADR-0064) |

Rules of engagement:

The named small-file case (`quickthorn-cli bench --small-files --entries 10000
--iterations 3 --check`) has a strict floor of **705 files/s**, using 5KB files,
the durable production engine and complete output verification. The shared-runner
multiplier applies as for the listing gates. This is a Windows VM calibration;
the full 135,311-file audit comparison must additionally match a contemporaneous
single-threaded robocopy run. About 1,350 files/s remains the improvement target.
See [small-file measurements](benchmarks.md#small-file-transfer).

- Budgets may be tightened at any time; loosening one requires the same rigor as changing a founding principle.
- Every new subsystem ships with its benchmark. No benchmark, no merge.
- Perceived latency beats raw throughput where they conflict: the UI must never block on I/O. All filesystem work is async or on worker threads; the panel shows partial results immediately when enumeration is slow (network mounts, cold spinning disks).

---

## 4. Technology Stack

| Layer | Choice | Rationale |
|---|---|---|
| Core / backend | **Rust** (workspace of crates) | Performance ceiling, memory safety, first-class async, superb ecosystem for fs/archives/watching. Serves P1 and P2 directly. |
| Desktop shell | **Tauri 2** | ~10 MB binaries, low RAM vs Electron, Rust-native backend boundary, good OS integration surface (menus, tray, DnD). |
| Frontend | **SolidJS + TypeScript** | Fine-grained reactivity with minimal overhead — the best fit for a high-frequency virtualized list. (Svelte is the accepted fallback; the choice is intentionally low-stakes because of P2.) |
| Terminal frontend | **ratatui** | Second frontend (`quickthorn-tui`) for bash/ssh and headless servers — pure Rust, consumes core in-process, pairs naturally with the remote/NAS story (run Quickthorn *on* the NAS). |
| Styling | CSS with design tokens | Theming (light/dark/custom) as data; no heavyweight UI framework. |
| Testing | `cargo test`, Criterion, `quickthorn-cli`-driven integration tests, Playwright for the webview | Core logic tested headless per P2. |
| Archives | `zip`, `sevenz-rust`, `unrar` bindings, `tar`/`flate2` | Behind the VFS trait; implementation swappable per format. |
| FS watching | `notify` crate | Debounced, per-pane subscriptions. |
| Remote (later) | `russh`/`russh-sftp` | A VFS provider like any other. |

**Deliberately rejected:** Electron (permanent weight tax for no gain), Qt (fighting the toolkit for modern aesthetics), Flutter/Compose (desktop idioms second-class), egui/Iced (innovation budget would be spent on widget infrastructure instead of the product).

**Known risk to design against:** Tauri IPC. The bridge is fast enough only if we never serialize large listings across it. Mitigation is architectural (§6): core owns the data, the frontend requests windows.

---

## 5. System Architecture

```
┌─────────────────────────────────────────────────────────┐
│  Frontends (swappable clients)                          │
│  ┌──────────────────┐ ┌───────────┐ ┌────────────────┐  │
│  │ quickthorn-desktop      │ │ quickthorn-cli  │ │ quickthorn-tui       │  │
│  │ (Tauri + SolidJS) │ │ headless  │ │ (terminal/ssh) │  │
│  └────────┬─────────┘ └─────┬─────┘ └───────┬────────┘  │
└───────────┼─────────────────┼───────────────┼───────────┘
            │    Frontend API (versioned: commands,        │
            │    queries, event streams)  — §6             │
┌───────────┴─────────────────┴───────────────┴───────────┐
│  quickthorn-core (the product)                                │
│  ┌───────────────┐ ┌──────────────┐ ┌────────────────┐  │
│  │ Session/State │ │ Command      │ │ Keymap         │  │
│  │ panes, tabs,  │ │ registry     │ │ resolution     │  │
│  │ selection,    │ │ (named cmds) │ │ (TC default)   │  │
│  │ history       │ └──────────────┘ └────────────────┘  │
│  ┌───────────────┐ ┌──────────────┐ ┌────────────────┐  │
│  │ Listing engine│ │ Operation    │ │ Search         │  │
│  │ enumerate,    │ │ engine       │ │ engine         │  │
│  │ sort, filter, │ │ queue, pause │ │                │  │
│  │ page/window   │ │ resume,      │ │                │  │
│  └───────────────┘ │ conflicts    │ └────────────────┘  │
│  ┌─────────────────┴──────────────┴─────────────────┐   │
│  │ VFS layer — one trait, many providers            │   │
│  │  local │ zip/7z/tar/rar │ (later: sftp, trash, …)│   │
│  └──────────────────────────────────────────────────┘   │
└──────────────────────────┬──────────────────────────────┘
                           │
              ┌────────────┴────────────┐
              │ quickthorn-platform            │
              │ per-OS integration:      │
              │ drives/mounts, trash,    │
              │ elevation, xattrs,       │
              │ long paths, associations │
              └─────────────────────────┘
```

### 5.1 Repository and crate layout

**Quickthorn is a monorepo**: one repository, one Cargo workspace, containing core crates, all frontends (including the TypeScript app inside `apps/quickthorn-desktop`), benchmarks, fixtures, and docs. Rationale: the frontend API (§6) evolves atomically — a core change and every consumer's adaptation land in one reviewable commit, so the API snapshot guard and the P4 regression contract can actually be enforced; one CI pipeline runs the whole budget/coverage gauntlet; `quickthorn-testkit` and fixtures are shared without publishing ceremony. The versioned API boundary is what preserves the *option* to split a frontend out later — but until a concrete need exists (e.g. a community frontend with its own release cadence), splitting only adds drift risk.

```
quickthorn/
├── docs/
├── crates/
│   ├── quickthorn-core       # session, commands, listing engine, keymaps, config
│   ├── quickthorn-vfs        # VfsProvider trait + local + archive providers
│   ├── quickthorn-ops        # operation engine (queue, progress, conflicts)
│   ├── quickthorn-platform   # OS-specific integration behind portable traits
│   ├── quickthorn-api        # frontend API types: commands, queries, events (serde)
│   └── quickthorn-testkit    # test harness: fake VFS, fault injection, fixtures (§8.1)
├── apps/
│   ├── quickthorn-desktop    # Tauri shell + SolidJS frontend (first frontend)
│   ├── quickthorn-tui        # ratatui terminal frontend for bash/ssh (second frontend)
│   └── quickthorn-cli        # headless client: scripting, integration tests, benches
└── benches/            # cross-crate benchmark harness + fixture generators
```

Dependency rule: `quickthorn-api` depends on nothing internal; everything else may depend on it. `quickthorn-core` never depends on Tauri or any UI concern. Frontends depend only on `quickthorn-api` (over IPC) — never on core internals.

### 5.2 The VFS layer

The central abstraction. One trait, roughly:

```rust
trait VfsProvider {
    fn list(&self, path: &VPath, opts: ListOptions) -> Result<ListingStream>;
    fn metadata(&self, path: &VPath) -> Result<Metadata>;
    fn read(&self, path: &VPath) -> Result<ReadHandle>;
    fn write(&self, path: &VPath, opts: WriteOptions) -> Result<WriteHandle>;
    fn mkdir(&self, path: &VPath) -> Result<()>;
    fn delete(&self, path: &VPath, mode: DeleteMode) -> Result<()>;
    fn rename(&self, from: &VPath, to: &VPath, opts: RenameOptions) -> Result<()>;
    fn watch(&self, path: &VPath) -> Result<WatchStream>;      // optional capability
    fn capabilities(&self) -> Capabilities;                     // what this provider supports
}
```

Design commitments:

- **`VPath` is a virtual path** that can cross provider boundaries: `/home/irena/backup.zip/photos/` resolves to the zip provider mounted at that node. Entering an archive is ordinary navigation.
- **Listings are streams**, not vectors — partial results render immediately on slow providers.
- **Capabilities, not lowest common denominator.** Providers declare what they support (watch, write, permissions, symlinks); core and UI adapt rather than assume. A capability flag is an **obligation**: reported `true` means the operation honours the trait's documented contract, reported `false` means it returns `Unsupported` having changed nothing.
- **Reads and writes are streaming handles**, sync and object-safe (ADR-0005). A write handle accepts bytes incrementally, reports how many it accepted, and publishes only on an explicit completion step — dropping it abandons the write. **Atomic publish is a provider obligation**: a destination is never observable at its final name until its content is complete (§8.5), and the *mechanism* belongs to the provider, since only it knows where a same-filesystem temporary lives.
- **`rename` over an existing destination is refused by default** (`VfsError::AlreadyExists`), not silently replaced. Platforms split here — POSIX clobbers, Windows refuses — so Quickthorn specifies the safe side and lets a caller opt into replacement via `RenameOptions::overwrite`, which is race-free in a way check-then-act is not.
- Providers are the extension point for the future (SFTP, cloud, trash-as-directory). The trait is designed once, carefully, and versioned conservatively — this is P1's "extendibility as a founding stone" made concrete.

### 5.3 The listing engine

Owns the data-heavy path, in core, per P1:

- Enumerates via VFS into a compact in-memory table (columnar where it pays: names, sizes, mtimes, flags).
- Sorting and filtering happen here, incrementally where possible. Type-to-filter operates on the indexed table, never in the frontend.
- The frontend holds only a **window**: `Query::ListWindow { tab, offset, len }` returns the visible rows plus overscan, addressed by opaque `TabId` (two tabs can sit on the same directory, which a path could not disambiguate). Selection, cursor, and sort state live in core so any frontend sees the same truth — and ride along *in* the window result, so a repaint never costs a second round trip.
- FS watch events patch the table in place; the frontend receives a minimal invalidation event, not a re-listing.

### 5.4 The operation engine

File operations are jobs in a persistent queue, never blocking calls:

- Copy/move/delete/pack/unpack run as cancellable, pausable jobs with per-job and aggregate progress.
- **Conflict policy is resolved up front where possible** (pre-scan) and interactively otherwise, with "apply to all" semantics; a job never silently overwrites.
- Jobs survive frontend restarts (queue state is persisted); a crash mid-copy resumes or rolls back cleanly.
- Operations go through VFS, so copying *out of* an archive *into* an SFTP mount (someday) is the same code path as disk-to-disk. Fast paths (e.g. same-filesystem rename, reflink/CoW copy on Btrfs/APFS/ReFS, kernel copy_file_range) are provider-negotiated optimizations under the same interface.
- One durable, workspace-global undo list belongs to the operation engine, never to a pane or frontend. Each completed mutating job adds a step in submission sequence, and the oldest drop out beyond the step and backup-space limits; active, parked, paused, or recovered work makes it Busy.
- Undo receipts record only completed semantic effects for copy, move, rename, multi-rename, create-file, mkdir, pack, and exactly restorable trash. Permanent delete and every incomplete inverse are explicit unavailable barriers; undo never skips them to reach an older action.
- `file.undo` preflights strong result proofs and collision guards, durably spends a Ready slot, and submits one ordinary reverse job. Changed output, occupied restore paths, stale receipts, and unsupported providers refuse without force-overwrite or damage to current data.

### 5.5 quickthorn-platform

All OS-specific behavior lives behind portable traits here: drive/mount enumeration, trash (freedesktop spec / Recycle Bin / macOS Trash), elevation (UAC / polkit), Windows long paths and NTFS attributes, macOS quarantine flags, file associations and "open with", shell drag-and-drop bridging. Nothing outside this crate is allowed a `#[cfg(target_os)]`.

---

## 6. Frontend API (the P2 boundary)

The contract between core and any frontend, defined as types in `quickthorn-api`:

- **Commands** — imperative, fire-and-forget-or-await: `execute(command_id, args)`. Everything a user can do is a named command in the registry (`panel.switch`, `file.copy`, `tab.new`, `nav.parent`, …). Keybindings, menus, and the command palette are all just different ways to invoke the same registry.
- **Queries** — synchronous-feeling reads: `query_window`, `query_job_status`, `query_session`, and one bounded global `UndoInfo` (`Empty`, `Busy`, `Ready`, or `Unavailable`). Small, bounded payloads only.
- **Events** — subscriptions: listing invalidations, job progress, pane state changes, toasts/errors. `JobUpdated` invalidates both job and undo queries; consumers re-query and never derive undo state from the event payload.
- **Folder tree** — `Query::FolderTree` returns up to 256 rows for a shared, side, or tab view, with the full visible row count. `FolderTreeChanged` carries only the view and generation on the workspace subscription. Consumers re-query the window. These variants and the typed `tree.*` arguments extend API v2 in the schema snapshot.

Rules:

- The API is **versioned**; `quickthorn-cli` and the desktop frontend are both ordinary consumers.
- Payloads are bounded by design — no API call can return an unbounded listing (P1 meets P2: this is what keeps Tauri IPC off the hot path).
- Transport is pluggable: in-process for Tauri and `quickthorn-cli`, remote over SSH stdio later (§6.1). The API types don't know the transport.
- **Definition of done for any feature:** it can be exercised end-to-end through `quickthorn-cli` against a headless core, with tests.

### 6.1 Deployment topologies — remote core (ADR-0004)

The same API contract supports three topologies. Only the first exists in MVP; the
second is a committed future direction; the third is MVP Phase 5.

1. **In-process** (MVP): desktop, TUI, and CLI link core directly — the API is Rust
   types first, serialization second.
2. **Remote core** (post-MVP, ADR-0004): core runs on a headless box as
   `quickthorn serve --stdio`, launched via `ssh host quickthorn serve`; the local frontend is a
   thin renderer over the same commands/queries/events. SSH provides auth, encryption,
   and connection lifecycle — Quickthorn opens no ports and implements no TLS. All listing,
   sorting, and file operations run server-side; a server-to-server copy never
   transits the network, and the op queue survives the client disconnecting.
3. **Remote VFS provider** (MVP Phase 5): core runs locally; SFTP/SMB providers mount
   remote filesystems into local panes.

**Remote core and remote providers are complementary, not competing.** A fully remote
core makes *both* panes remote and cannot show a local pane; mixed local↔remote panes
are the provider model. No single mechanism should be stretched to do both jobs.

**Caveats that the remote-core build must answer** (recorded now so no MVP decision
forecloses them — full rationale in ADR-0004):

- **Latency vs input handling.** Keymap resolution in-core means 2×RTT per keystroke
  over a WAN. Keymap *data* ships to the client so key→command resolution and
  incremental-search input are client-local against the current window — a
  presentation concern; product rules stay in core, but the line is drawn consciously.
- **Events can drop.** SSH sessions disconnect where in-process streams cannot.
  Events must stay invalidation-shaped and resumable; no event may become
  load-bearing state transfer. Reconnect/resync becomes part of the API contract.
- **Version skew.** A newer GUI will meet an older remote core; the §8.3 schema
  snapshots and API versioning shift from discipline to hard requirement.
- **The payoff is GUI-specific.** The TUI already delivers the headless-box story
  over plain ssh, in-process on the server. Remote core waits until the desktop app
  is solid.

**The standing MVP-era obligation** is one review question on every `quickthorn-api`
addition: *"could this call cross a socket?"* No handles, no shared memory, no
same-process callbacks.

---

## 7. Keybindings

### 7.1 Default keymap — Total Commander compatible (P3)

The bindings a TC user's hands already know, adopted as-is. This table is the **compatibility
contract**, not the complete shipped map: the default keymap also carries TC-authentic bindings
outside this curated set (cursor movement on the arrows, `Home`/`End`, unmodified `PgUp`/`PgDn`;
sort on `Ctrl+F3`–`Ctrl+F6`; tab switching on `Ctrl+Tab`/`Ctrl+Shift+Tab`; history back and
forward on `Alt+Left`/`Alt+Right`). Those are additions, not deviations, so they need no §7.2 row.

Since Phase 2A the shipped map is **snapshot-guarded in CI** alongside every command's argument
schema: changing or removing a default binding fails the build until the snapshot is updated
deliberately, which is exactly the moment a genuine deviation must gain a §7.2 row. P3 is
therefore mechanically enforced rather than aspirational.

| Key | Command |
|---|---|
| `Tab` | Switch active pane. While desktop Quick View covers the other pane, move into the preview and back, as TC does |
| `F1` | Keyboard Help |
| `F3` | View file (internal viewer) |
| `Ctrl+F` | Active pane filter; inside the modal F3 text viewer, open viewer search |
| `Ctrl+Shift+F` | Open Quick View text search after core validates the live target |
| `Ctrl+G` | Go to a one-based line in the active text viewer surface |
| `Ctrl+Q` | Toggle Quick View in the inactive pane |
| `F4` | Edit file |
| `Shift+F4` | Create new file and edit |
| `F5` | Copy selection to other pane |
| `F6` | Move/rename selection to other pane |
| `Shift+F6` | Rename in place (`F2` is a Quickthorn alias, see §7.2) |
| `F7` | New directory |
| `F8` / `Del` | Delete (to trash; `Shift` = permanent) |
| `Ctrl+F8` | Toggle the active tab's in-pane folder tree. Enter opens in the other pane. |
| `Ctrl+Shift+F8` | Cycle the saved folder tree panel layout (off → shared → per pane → off). |
| `Alt+F10` | Focus the active pane's tree. Show a temporary tree if no tree is shown for that pane. |
| `Enter` | Open / enter directory or archive |
| `Backspace` | Parent directory |
| `Ctrl+\` / `Ctrl+<` | Root directory (`Ctrl+<` for layouts where `\` needs AltGr) |
| `Ctrl+PgUp` | Parent directory |
| `Ctrl+PgDn` | Enter directory/archive under cursor |
| `Alt+F1` / `Alt+F2` | Drive/mount menu, left / right pane |
| `Ctrl+H` | Toggle hidden/system files |
| `Ctrl+R` | Refresh pane |
| `Ctrl+U` | Swap panes |
| `Ctrl+T` / `Ctrl+W` | New tab / close tab |
| `Ctrl+D` | Directory hotlist (favorites) |
| `Alt+Down` | Directory history for active pane |
| `Insert` | Toggle selection, advance cursor |
| `Space` | Toggle selection; on a directory, also calculate its size |
| `Num +` / `Num -` / `Num *` | Select by pattern / deselect by pattern / invert selection |
| `Ctrl+A` | Select all |
| `Alt+F7` | Find files |
| `Ctrl+M` | Multi-rename tool |
| `Ctrl+Z` | Undo the latest safely reversible file job globally |
| `Alt+Enter` | Properties |
| `Ctrl+Left/Right` | Open dir under cursor in other pane |
| `Ctrl+Up` | Open dir under cursor in new tab |
| `Shift+F5` | Copy under a new name in the same folder |
| `Ctrl+F1` / `Ctrl+F2` | Compact (brief) / details (full) view |
| `` Ctrl+` `` | Focus the Command Dock (`cmdline.focus`). The terminal pane also binds `Ctrl+O`. |
| `Ctrl+E` | Focus the dock and recall the previous command (`cmdline.recall_previous`). |
| `Ctrl+Enter` / `Ctrl+Shift+Enter` | Insert the cursor name / full local path in the dock (`cmdline.insert_name` / `cmdline.insert_path`). |
| `Alt+F8` | Open dock command history (`cmdline.history_open`). |

In the desktop dock, `Enter` submits, `Shift+Enter` hands off to the terminal,
`Tab` completes, and `Esc` dismisses suggestions or output before returning to
the pane. `Up` / `Down` and `Ctrl+E` / `Ctrl+X` walk dock history. In the desktop
pane, `Ctrl+X` cuts files. Scoped picker actions keep their own bindings.

### 7.2 Deliberate deviations from TC

Per P3, deviations only where the TC binding no longer makes sense, each with rationale — and the TC behavior remains reachable:

| Key | TC meaning | Quickthorn meaning | Rationale |
|---|---|---|---|
| `Ctrl+Shift+F5` | Create shortcut | Create filesystem links | Uses the opposite pane for links usable by scripts and applications. Windows shell shortcuts are separate. |
| `Ctrl+F` | FTP connect | Filter/find in current panel | Three decades of convention now say Ctrl+F = find. FTP-era default serves almost nobody; connections move to the command palette and hotlist. |
| `Ctrl+P` | Copy path to command line | Command palette by default | The `vanilla-tc` overlay binds `cmdline.insert_dir` to insert the pane folder in the dock. The desktop palette and context menu also offer clipboard copy (`file.copy_path`). |
| `Ctrl+Z` | Edit file comment | Global file-operation undo | Quickthorn does not implement TC's `descript.ion` comment editor. The familiar OS undo chord instead invokes `file.undo`, one pane-independent step guarded against active work, changed outputs, collisions, and unsupported recovery. |
| `F2` | Re-read panel | Rename in place (alias of `Shift+F6`) | Windows Explorer, Directory Opus and Double Commander users reach for `F2` to rename; refresh stays on `Ctrl+R`. The `vanilla-tc` overlay maps `F2` back to `nav.refresh`. |
| `Ctrl+L` | Calculate occupied space | Edit the path bar inline (`ui.path_edit_open`) | Browser/Explorer convention for typing a path. Folder sizes stay on `Space`, so the TC behavior remains reachable; `vanilla-tc` keeps `Ctrl+L` because Quickthorn has no separate occupied-space command. |
| `Alt+F4` | Exit (Windows) | Left to the OS | The OS owns window-close conventions per platform. |
| `Esc` in Find (desktop) | Closes Find Files, ending the search | Hides the Find dialog; the search keeps running with Reopen/Stop in the status bar; **Discard search** ends it | A long search should survive a glance at the panes, and closing a dialog should not throw away results (workspace-find-redesign, 2026-09-30). Stop search and Discard search keep ending it explicitly; the TUI keeps Esc = cancel. |

Everything is rebindable: keymaps are data files mapping chords → command IDs, with the TC-compatible map as the shipped default. A "vanilla TC" overlay restores deviated bindings where Quickthorn has the corresponding command (`Ctrl+F`, `Ctrl+P` and `F2`). It cannot restore TC's `Ctrl+Z` file-comment editor because Quickthorn does not implement file comments.

**Terminal keymap variant.** Terminals cannot deliver every desktop chord (`Alt+F1` is often taken by the DE or terminal emulator, `Num +`/`Num −` may not exist, some emulators swallow `Ctrl+PgUp`). Because bindings are data resolved in core, `quickthorn-tui` ships a keymap *variant* — same command IDs, terminal-safe alternates layered over the TC map (e.g. `Alt+F1` → also `Ctrl+D d`, `Num +` → also `+`) — following Midnight Commander conventions where they already match TC muscle memory. The variant overrides the base map's `F2` rename alias with the data-driven `queue.panel_open` entry point; the TUI now projects it as the full-screen job panel. F3–F8, Tab, Enter, and Backspace, the heart of the contract, work in every terminal.

### 7.3 The command palette

Not a TC feature, but Quickthorn's answer to TC's discoverability problem: every registry command is searchable and executable from one fuzzy-matching palette, which also displays each command's current binding. The palette is how users discover the keymap instead of reading a manual.

---

## 8. Testing & Reliability (P4)

Testing is not a phase or a percentage — it is infrastructure. This section defines the harness, the test taxonomy, the gates, and the reliability policies that make "nothing ever regresses" enforceable.

### 8.1 `quickthorn-testkit` — the core test harness

A first-class crate, maintained with the same care as the product, providing:

- **`FakeVfs` — a deterministic in-memory filesystem** implementing the full `VfsProvider` trait. Tests construct arbitrary trees declaratively and run entirely in memory: fast, parallel-safe, byte-for-byte reproducible, cross-platform identical. Most core tests run against `FakeVfs`; real-disk tests exist to validate the providers themselves, not the logic above them.
- **Fault injection.** Any `FakeVfs` node or call can be scripted to fail: `EACCES` on the third write, `ENOSPC` at byte 1 GB, latency spikes, torn/partial writes, a watch stream that drops events. Every operation-engine behavior (retry, skip, rollback, conflict prompt) has tests that *prove* it under injected failure. The fault-injection layer also wraps real providers, so the same scenarios run against actual disks in the nightly suite.
- **Crash-safety simulation.** The operation engine's persistence is tested by killing the engine at every persisted checkpoint of a job (copy, move, pack) and restarting: the invariant checked is **no data loss, no half-written file presented as complete, queue resumes or rolls back cleanly**. Simulated power-cut at each write barrier, in the spirit of FoundationDB-style deterministic simulation.
- **Scenario fixtures.** A declarative format (Rust builder + data files) for filesystem trees, including the standard fixture library: the 100k-entry stress directory, deep nesting, symlink cycles, hostile filenames (unicode normalization pairs, emoji, newlines, trailing dots/spaces, reserved Windows names like `CON`), case-collision pairs for case-insensitive filesystems, sparse files, dangling links, and archive fixtures for every supported format including corrupted/truncated variants.
- **Deterministic time and concurrency.** Core async code runs under a controlled clock in tests (paused/steppable time), so debounce, progress throttling, and timeout logic are tested exactly — no `sleep`-and-hope tests, no flakes tolerated. A flaky test is treated as a bug in the code or the harness, never quarantined indefinitely.

### 8.2 Test taxonomy

| Layer | What | Tools |
|---|---|---|
| Unit | Pure core logic: selection semantics, `VPath` resolution, sort/filter, conflict policy, keymap resolution | `cargo test` + `quickthorn-testkit` |
| Property-based | Invariants that must hold for *all* inputs: path round-tripping (`parse(display(p)) == p`), sort stability and totality, filter ⊆ listing, selection ops compose, copy-then-verify equality | `proptest` |
| Snapshot | `quickthorn-api` payload shapes, listing-engine output for fixture trees, CLI output | `insta` |
| Fuzzing | Everything that parses untrusted bytes: archive headers, config/keymap files, path strings | `cargo-fuzz`, corpus in-repo, run continuously in CI |
| Integration | Full user workflows driven through **`quickthorn-cli` against a headless core** — the P2 boundary is the test boundary | temp dirs + fixtures, all 3 OSes |
| Real-filesystem matrix | Provider validation on actual FS semantics: case-insensitive (APFS/NTFS) vs sensitive (ext4), long paths on Windows, xattrs, permissions, symlinks | CI matrix + nightly |
| Benchmarks | Every budget in §3, plus per-subsystem microbenches | Criterion + `quickthorn-cli` |
| Soak / stress | Nightly: hours-long operation queues, watch storms (10k events/s), memory growth over 10k navigations (leak detection), copy of 1M-file trees | nightly CI job |
| UI | Rendering and input forwarding only — never product logic | Playwright vs Tauri webview |

### 8.3 The regression contract

- **Every bug fix lands with a test that reproduces the bug and failed before the fix.** The test names the issue. No exceptions — this is what makes "nothing ever regresses" literal rather than aspirational.
- **The `quickthorn-api` surface is snapshot-guarded.** Any change to API types diffs against the committed schema snapshot; breaking changes require a version bump and an explicit snapshot update in the same PR. Frontends can never be broken silently.
- **Benchmarks are regression tests** (§3): a budget violation fails CI exactly like a failing assertion.
- **Mutation testing** (`cargo-mutants`) runs on a schedule against the core crates. Surviving mutants are triaged: either a missing test gets written or the code is dead and gets deleted. This is how we test the tests.

### 8.4 Coverage policy

- Line coverage via `cargo llvm-cov`, measured every night and for every release tag.
- **Each core crate has a floor per operating system**, set just below the measured number; the values are the `floors` in `.github/workflows/deep-checks.yml`. A crate also holds code for the other systems that cannot run there, so one shared number would fit none of them. Gates ratchet: they may rise, never fall. They were set again once, on 2027-01-01, when the checks came back after five months switched off and the count changed to every crate's tests on each system.
- Coverage is a floor, not a target. A PR that games coverage with assertion-free tests fails review; mutation testing (§8.3) exists to catch exactly this.

### 8.5 Reliability policies

- **No panics in core.** `quickthorn-core`, `quickthorn-vfs`, `quickthorn-ops` deny `unwrap`/`expect`/`panic!` via Clippy lints (allowed in tests). All fallible paths return typed errors (`thiserror`); every error carries enough context to be actionable in the UI ("what failed, on which file, why, what now").
- **`unsafe` is exceptional and Miri-clean.** Each `unsafe` block requires a `SAFETY:` comment and is covered by tests that run under Miri in CI. If the count grows beyond a handful, that's an architecture smell to revisit.
- **Data-safety invariants** are stated and mechanically checked by the harness: a destination file is never visible at its final name until its content is complete and flushed (write-to-temp + rename); delete-to-trash is verified recoverable; a cancelled operation leaves no orphaned partial state; source is never modified by a copy.
- **Crash reporting with consent**: panics in the shell/frontend (where they can occur) produce local crash reports the user can inspect and choose to submit. Core telemetry does not exist; reliability data comes from tests, not surveillance.
- **Error-path parity.** Every user-facing operation defines its behavior on failure (retry / skip / abort semantics) in its spec, and the fault-injection suite covers each defined behavior. "Works on the happy path" is half a feature.

### 8.6 CI structure

- **Per-PR (fast, < 10 min):** unit + property (bounded cases) + snapshot + integration on Linux, lint/format, coverage gate, API snapshot diff, fast benchmark smoke.
- **Merge to main:** full 3-OS matrix (Linux, Windows, macOS), full benchmark suite with budget enforcement, real-filesystem matrix.
- **Nightly:** soak/stress, mutation testing, extended fuzzing, fault injection against real disks, leak detection.
- The CI matrix runs all three OSes from the first commit; a platform is either supported and tested or not claimed.

---

## 9. Roadmap Skeleton

Phases gate on the founding principles, not on dates:

1. **Foundation** — workspace scaffolding, `quickthorn-api`, VFS trait + local provider, listing engine, **`quickthorn-testkit` with `FakeVfs` and fault injection**, benchmark harness with budgets in CI, coverage gates, `quickthorn-cli` listing/navigating headless. *Exit: 100k-entry budgets green, headless navigation proven, harness + gates enforcing P1/P4 in CI.*
2. **The panel** — Tauri shell, virtualized dual panes over windowed queries, TC keymap layer, tabs, selection model. *Exit: scrolling/sort/filter budgets green in the real UI; a TC user can navigate blind.*
3. **Operations** — operation engine, copy/move/delete with queue UI, conflicts, trash via quickthorn-platform. *Exit: full F5/F6/F7/F8 workflows via both UI and `quickthorn-cli`.*
4. **Archives & search** — zip/7z/tar/rar providers (enter, unpack, pack), Alt+F7 search, F3 viewer. *Exit: archives indistinguishable from directories.*
5. **Polish & reach** — multi-rename, hotlist/history, themes, command palette maturity, installers/signing/notarization.
6. **Extension** — SFTP provider, sync tools, remote core serve mode (`quickthorn serve --stdio` over SSH, ADR-0004 — caveats there gate the build), and a considered public plugin story — designed *after* the core has proven the interfaces.

---

## 10. Decision Log

| # | Decision | Status |
|---|---|---|
| 1 | Rust core, Tauri 2 shell, SolidJS frontend | Adopted (founding) |
| 2 | Performance budgets enforced in CI from day 1 | Adopted (founding, P1) |
| 3 | Headless core + versioned frontend API + `quickthorn-cli` from day 1 | Adopted (founding, P2) |
| 4 | TC-compatible default keymap with documented deviations | Adopted (founding, P3) |
| 5 | Windowed listing queries; no unbounded payloads over IPC | Adopted (founding) |
| 6 | All OS-specific code confined to `quickthorn-platform` | Adopted (founding) |
| 7 | `quickthorn-testkit` harness: FakeVfs, fault injection, crash-safety simulation | Adopted (founding, P4) |
| 8 | Regression contract: every bug fix ships with a failed-first test; coverage gates ratchet up only | Adopted (founding, P4) |
| 9 | No-panic policy in core crates; typed errors everywhere; `unsafe` requires Miri-clean tests | Adopted (founding, P4) |
| 10 | Monorepo: one repository, one workspace, all frontends included; the versioned API preserves the option to split later | Adopted (founding) |
| 11 | `quickthorn-tui` (ratatui) is the committed second frontend, consuming core in-process; TUI skeleton lands during MVP as P2 proof, full TUI is the first post-MVP release | Adopted |
| 12 | Remote core over SSH stdio is a supported future topology, distinct from remote VFS providers; MVP keeps every API addition socket-clean ([ADR-0004](adr/0004-remote-core-topology-ssh-stdio.md)) | Adopted |
| 13 | Commands are string-identified in a core registry with typed argument schemas; the registry snapshot makes the P3 keymap contract a CI gate ([ADR-0009](adr/0009-string-command-ids-with-snapshotted-registry.md)) | Adopted |
| 14 | The frontend API is addressed by opaque tab ids and held to transport neutrality — plain data only, events invalidation-shaped ([ADR-0010](adr/0010-tab-addressed-transport-neutral-api.md)) | Adopted |
| 15 | `EntryId` stability is scoped to one enumeration; every holder reconciles by epoch ([ADR-0011](adr/0011-entryid-stability-scoped-to-one-enumeration.md)) | Adopted |
| 16 | Atomic publish is a provider obligation, never an engine recipe; a provider that cannot promise it declares so ([ADR-0012](adr/0012-atomic-publish-is-a-provider-obligation.md)) | Adopted |
| 17 | A failed write chunk is terminal for publication, enforced once in `WriteHandle` so every provider inherits it ([ADR-0013](adr/0013-a-failed-chunk-is-terminal-for-publication.md)) | Adopted |
| 18 | `LocalProvider` stages beside the destination and refuses to surface staging names through any operation ([ADR-0014](adr/0014-staging-is-hidden-behind-the-provider-surface.md)) | Adopted |
| 19 | One write-side conformance suite runs against every provider; platform differences are declared expectations, never omitted cases ([ADR-0015](adr/0015-one-conformance-suite-over-every-provider.md)) | Adopted |
| 20 | Faults are scheduled — effect × target × trigger — deterministic and composable across a sequence; crash simulation is abandon-and-inspect ([ADR-0016](adr/0016-faults-are-scheduled-and-deterministic.md)) | Adopted |
| 21 | The desktop shell renders and core decides; the IPC bridge forwards to core dispatch and implements nothing ([ADR-0017](adr/0017-the-shell-renders-core-decides.md)) | Adopted |
| 22 | Frontend wire types are generated from `quickthorn-api`'s schema snapshot on every build, never hand-written or committed ([ADR-0018](adr/0018-frontend-types-are-generated-from-the-api-snapshot.md)) | Adopted |
| 23 | A graphical frontend is gated by an automated run that drives the real window; frame budgets are measured everywhere and enforced only on hardware declared trustworthy ([ADR-0019](adr/0019-a-gui-is-gated-by-driving-it.md)) | Adopted |

Future significant decisions get an entry here or a linked ADR under `docs/adr/`.
