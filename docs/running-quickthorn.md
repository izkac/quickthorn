# Running Quickthorn

> **End users:** start with [user-guide.md](user-guide.md) and the Total Commander
> cheat sheet [tc-migration.md](tc-migration.md). This file is the agent/developer
> how-to for building and driving Quickthorn (CLI, queues, fixtures).

> **Status as of Phase 3½ (2026-07-31).** There is a window now, and it is a **file
> manager**: it browses real directories, attaches an operation queue (default under the
> platform data dir, or `QUICKTHORN_QUEUE_DIR`), and dispatches `file.*` / job commands through
> the same engine `quickthorn-cli` uses — global activity row, undo control, job panel, and
> conflict card included.
> `F8` / `Delete` trash via the OS recycle bin (asks for confirmation by
> default, same as `Shift+Delete`); `Shift+Delete` deletes permanently.
> `F4` opens the external editor (`file.edit`; attached `tools.editor`, `VISUAL`,
> `EDITOR`, then the supported platform default).
> `Shift+F4` creates an empty file (`file.create`) with an optional **Open in editor**
> toggle (`tools.open_created_file_in_editor`, off by default; launches the F4 editor
> only after a local file is created).
> Desktop rows support plain, modifier, and double-click navigation/selection;
> native tab label activation is separate from close, and the accessible pane
> splitter resizes within 25–75% and persists its completed value.
> **Alt+F5** packs the selection (or cursor entry) into a new ZIP, 7z or TAR
> archive in the other pane (`file.pack`). **Alt+F9** unpacks and **Alt+Shift+F9**
> tests the chosen archives (`file.unpack`, `file.archive_test`). Open supported
> archives like directories. See the [format table](user-guide.md#archives).
> **`quickthorn-tui`** ships the redesigned terminal, archived 2026-10-11 (ADR-0121): dual
> panes, jobs, dialogs, Find, the viewer, quick view, locations, connections, Settings,
> Help, and Commands. Commands is the palette (`Ctrl+P`, title `Commands`, query line
> `Search:`). Find keeps Escape as cancel. Details and evidence are in
> [§7](#7-the-terminal-shell-quickthorn-tui).
>
> **`quickthorn-cli` remains the complete headless client** for scripting and the product loop
> without a display. The desktop is no longer navigator-only.
>
> That order — core and CLI first, pixels after — is by design, not by accident; see
> [Why 2B was split from 2A](#why-2b-was-split-from-2a).

---

## Quick start — see the current product

### Desktop window

From the repo root:

```bash
# once, and whenever the frontend changes
cd apps/quickthorn-desktop/frontend && npm ci && npm run build
cd ../../..

# open a directory (omit the path to use the working directory)
cargo run --release -p quickthorn-desktop -- /some/directory
```

You should get dual-pane browse of real dirs, mouse and modifier selection, clickable tab
labels with separate close controls, and a visible keyboard- and pointer-operable splitter,
plus F5–F8 / Delete (trash) / Shift+Delete (permanent) / Shift+F4 (new empty file),
**Ctrl+Z** global undo, the adaptive activity band (idle / one / two / many), Queue/History
drawer, Details dialog, and conflict UI. The undo arrow is at
the activity band's right edge, above the function-key bar and outside both panes. Queue and
hotlist storage default to the platform
data dir; override them with `QUICKTHORN_QUEUE_DIR` and `QUICKTHORN_HOTLIST_FILE` (saved find
searches: `QUICKTHORN_SAVED_SEARCHES_FILE`; see
`apps/quickthorn-desktop/.env.example`).

If the window says the frontend was not built, re-run the `npm` steps above. More detail:
[§6 The desktop shell](#6-the-desktop-shell).

### Headless (no GUI)

```bash
cargo run --release -p quickthorn-cli -- ls .
cargo run --release -p quickthorn-cli -- keymap resolve F4         # → file.edit
cargo run --release -p quickthorn-cli -- keymap resolve Shift+F4   # → file.create
cargo run --release -p quickthorn-cli -- new-file /tmp/demo/a.txt --wait
cargo run --release -p quickthorn-cli -- keymap resolve F8   # → file.trash
cargo run --release -p quickthorn-cli -- trash /path/to/file --wait
cargo run --release -p quickthorn-cli -- keymap resolve 'Ctrl+Z' # → file.undo
```

Full CLI reference follows in the sections below.

---

## 1. Build

```bash
cargo build --release -p quickthorn-cli
```

On Linux, `quickthorn-platform` uses GLib/GIO for OS SMB share controls, including headless
CLI/core builds. Install `pkg-config` and the GLib/GIO development package first
(Debian/Ubuntu: `sudo apt install pkg-config libglib2.0-dev`; Fedora:
`sudo dnf install pkgconf-pkg-config glib2-devel`). GTK/WebKit dependencies remain
specific to desktop. At runtime, share enumeration needs GVfs SMB support and a
suitable session; missing support produces an explicit unsupported result.

The binary lands at `./target/release/quickthorn-cli`. A debug build works too (`cargo build -p
quickthorn-cli`) but is much slower on large directories — use release for anything real.

Some commands need the `dev-fixtures` feature (the in-memory fake filesystem and the benchmark
stress-tree generator):

```bash
cargo build --release -p quickthorn-cli --features dev-fixtures
```

---

## 2. One-shot commands

These open a directory, do one thing, print, and exit.

Content paths beginning with `@` now address a saved favorite alias, such as
`quickthorn-cli ls '@proj/src'`. This changes the meaning of leading `@` for `ls`,
`sort`, `filter`, `watch`, `find --root`, `view`, `edit`, `terminal`, `copy`,
`move`, `multi-rename`, and `workspace --root`. Quote PowerShell arguments
(`'@logs'`); use `./@name` (or `.\@name` on Windows) for a literal relative
filename. There is no `@argfile` response-file expansion. Patterns, names,
store, settings, session, connections, queue, fixture and known-hosts options
remain literal.

Alias arguments use one lazy read-only favorites snapshot per invocation:
explicit `--hotlist-store` where available, then `QUICKTHORN_HOTLIST_FILE`, then
`data_dir()/hotlist.toml`. Plain content paths do not load that snapshot.
Current v2/v3 stores are read without a mutation lock, migration or writes;
v1/versionless stores require opening Quickthorn or `quickthorn-cli workspace` first to
migrate. One-shots accept local aliases; remote aliases refuse locally and
direct you to `quickthorn-cli workspace`. Workspace still attaches its normal
writable favorites store independently, including when its root is plain.

**Breaking path syntax:** a relative file or folder formerly passed as `@name`
must now be passed as `./@name`. Only the first character triggers alias lookup;
ordinary absolute paths and `folder/@name` keep their meaning. Lookup is an
exact Unicode lowercase alias match, never a label or prefix match. `@proj/src`
joins literal children below the alias base; `..` cannot escape that base.
No alias text is stored as a target, session path or saved-search root.

For example, from a fixture directory with `hotlist.toml`, a local `proj` alias
whose folder contains `src/notes.txt` and an existing `out` folder, plus a
literal `./@types` directory, these PowerShell commands use the real targets:

```powershell
$env:QUICKTHORN_HOTLIST_FILE = (Resolve-Path ./hotlist.toml).Path
New-Item -ItemType Directory -Force ./queue, ./workspace-queue | Out-Null
quickthorn-cli ls '@proj/src'
quickthorn-cli view '@proj/src/notes.txt'
quickthorn-cli find --root '@proj/src' --name notes.txt
quickthorn-cli copy '@proj/src/notes.txt' '@proj/out/' --queue ./queue --wait
quickthorn-cli ls './@types'
'wait', 'query path left', 'query window left' | quickthorn-cli workspace --root '@proj/src' --queue ./workspace-queue --session-store ./session.toml --settings-store ./settings.toml --connections-store ./connections.toml
```

The copy writes `out/notes.txt` with the source bytes. Workspace uses
`QUICKTHORN_HOTLIST_FILE` too when `--hotlist-store` is omitted; the explicit flag
takes precedence. Its text-entry directives such as `folders.resolve` and
`folders.open` accept aliases, while `navigate <JSON VPathRepr>` remains a
typed concrete path. Pick-only resolution of a remote alias never connects;
explicit folder Open uses normal connection admission. Workspace Find and
transfers require an already mounted/connected saved connection. See
[alias paths](user-guide.md#alias-paths) for previews, stale confirmation,
completion and contexts that keep `@` literal.

Aliases preserve typed native local components through resolution and picker
completion. Existing one-shot copy/view String-wire limits still apply to
unrepresentable native names exactly as with concrete arguments; alias support
does not add a separate native copy/view capability.

| Command | What it does |
| --- | --- |
| `quickthorn-cli ls [PATH]` | List a bounded window of rows. Defaults to `.`. With `vcs.git = true` in Quickthorn's settings, a local Git worktree adds a status header and tab-separated marker column after a bounded wait. |
| `quickthorn-cli sort [PATH] --key <name\|ext\|size\|mtime> [--desc]` | Re-sort and print |
| `quickthorn-cli filter <PATH> <PATTERN>` | Filter and print |
| `quickthorn-cli watch [PATH] [--take N]` | Print live `ListingUpdated` events as the directory changes |
| `quickthorn-cli drives` | Enumerate mount roots with available/total capacity (`--kind`, `--require-network`, optional `--drives-fixture`) |
| `quickthorn-cli discover` | Browse LAN DNS-SD for SMB/SFTP (`--discovery-fixture`, optional `--drives-fixture`, `--timeout-ms`) |
| `quickthorn-cli smb-assist <HOST> <SHARE> [--open]` | Print the validated OS-owned SMB plan; `--open` runs Open (OS mount argv, then a matching network Location or a typed failure) |
| `quickthorn-cli connections` | Saved remotes: `list` / `save` / `delete` / `connect` (`--store`, passwords stay in keychain) |
| `quickthorn-cli updates check [--json]` | Ask GitHub for the latest release and compare it with this one. Contacts GitHub whatever `updates.check` says, and remembers nothing. Exits 0 with or without news, 1 when there is no answer |
| `quickthorn-cli hotlist import --from SOURCE [FILE]` | Preview (`--dry-run`) or apply favorite imports; explicit selection, encoding/variables and digest/revision binding; see [Favorites import and export](#favorites-import-and-export) |
| `quickthorn-cli hotlist export --format quickthorn\|gtk FILE` | Atomically export portable favorites or GTK bookmarks; existing destination requires `--overwrite`; prints written/dropped counts |
| `quickthorn-cli project-places list <path> [--json]` | Fresh local project discovery for the named folder, ignoring the session cache and disable setting; see [Project places](#project-places) |
| `quickthorn-cli project-places check <file> [--json]` | Check a named places file's schema and limits without discovery; invalid files exit non-zero |
| `quickthorn-cli settings [set <FIELD> <VALUE>]` | Show settings (bare) or set one field against `settings.toml` (`--store`, default `data_dir()/settings.toml`); no desktop shell required (P2) — see § Settings fields for every field and value |
| `quickthorn-cli find [--root PATH] [--name PATTERN] [--content NEEDLE]` | Recursive name (+ optional UTF-8 content) find; prints a bounded hit window |
| `quickthorn-cli view <PATH> [--mode text\|hex\|image\|auto] [--offset N] [--len N]` | Internal viewer window (alias `viewer`); text lines, hex rows, or image meta. **Does not** honour `[viewer] default_mode` — see the note below the table |
| `quickthorn-cli edit <PATH>` | Open a local file in the external editor (`VISUAL`, `EDITOR`, then the supported platform default; does not wait for exit). **Does not** honour `[tools] editor` — see the note below the table |
| `quickthorn-cli multi-rename <PATH>…` | Apply multi-rename rules to paths sharing a parent (`file.multi_rename.apply`; see § Multi-rename) |
| `quickthorn-cli undo --queue DIR` | Query and execute the durable queue's latest safe global undo, wait for its reverse job, and exit non-zero on empty, busy, unsupported, stale, or failed reversal |
| `quickthorn-cli undo --list [--json] --queue DIR` | List the undo and redo steps, newest first, with each step's job number and whether it is ready or why not; changes nothing |
| `quickthorn-cli redo --queue DIR` | Apply the most recently undone step again, wait for its job, and exit non-zero on empty, busy, unsupported, stale, or failed redo |
| `quickthorn-cli keymap resolve '<CHORD>' [--settings-store PATH] [--keymap-store PATH]` | Print the command a key chord is bound to, against the full composed map (shipped default → selected preset → `keymap.toml` overrides) |
| `quickthorn-cli keymap list [--query <q>] [--terminal] [--settings-store PATH] [--keymap-store PATH] [--hotlist-store PATH]` | List every registered command with its live chords, arguments and resolved favorite targets |
| `quickthorn-cli keymap set <CHORD> <COMMAND> [--args JSON] [--terminal] [--settings-store PATH] [--keymap-store PATH] [--hotlist-store PATH]` | Validate and persist a binding; report displaced commands with their arguments and targets |
| `quickthorn-cli keymap preview <CHORD> <COMMAND> [--args JSON] [--settings-store PATH] [--keymap-store PATH] [--hotlist-store PATH]` | Read-only conflict audit in desktop then terminal compositions, printed as `binding-preview: <json>` |
| `quickthorn-cli keymap unset <CHORD> [--keymap-store PATH]` | Mask `CHORD` in `keymap.toml` so it resolves to no command regardless of the shipped default or preset beneath it (distinct from `reset`, which restores that lower layer) |
| `quickthorn-cli keymap reset [--chord <CHORD>] [--keymap-store PATH]` | Reset one override (named by `--chord`) or every override in `keymap.toml`; recovery path that does not require hand-editing the file |
| `quickthorn-cli keymap preset <quickthorn-default\|vanilla-tc> [--settings-store PATH]` | Select a keymap preset — a thin alias for `settings set keymap.preset <PRESET>` |
| `quickthorn-cli commands list [--query <q>] [--terminal] [--settings-store PATH] [--keymap-store PATH] [--hotlist-store PATH]` | Same live listing and optional source paths as `keymap list`; omitted paths retain platform defaults |
| `quickthorn-cli bench [--check]` | Run the performance budget suite |
| `quickthorn-cli bench --newest-file [--entries N] [--iterations N]` | Measure the favorite-places `newest-file` landing pass (min / median / p95) against its 30 ms target; a measurement, not a gate, and not part of `--check` |
| `quickthorn-cli bench --space-usage` | Measure retained space-usage scan time and peak directory records on a wide (10 000 subfolders) and a deep (80-level branch) local temp tree, verifying totals and the 1 000 000-record cap; measurement only, not part of `--check` |

Windowing options on `ls`/`sort`/`filter`: `--offset` (default `0`) and `--len` (default `50`).
These commands never print the parent entry, and their offsets count content.
**Nothing ever returns a whole directory** — that is an architectural rule (ADR-0002), not a
convenience default.

**`edit` and `view` (and every other one-shot command in this table — `ls`, `sort`, `filter`,
`find`, `multi-rename`, …) attach no settings store at all.** They all open their workspace
through `open_workspace_pair`, which passes `None` for settings. That means `quickthorn-cli edit`
ignores `[tools] editor` and `quickthorn-cli view` ignores `[viewer] default_mode` — both still work.
One-shot edit starts at `VISUAL`, then `EDITOR`, and still falls back to the supported host default;
viewer mode auto-detection is unaffected. They simply never consult those two settings fields. Only
the `quickthorn-cli workspace` exec session (§3) attaches a real settings store, so `[tools] editor` and
`[viewer] default_mode` take effect there, and there alone, for `quickthorn-cli`.
`keymap resolve`/`keymap list`/`keymap set`/`keymap preview`/`keymap preset` and `commands list` are the exception in this table: they
take an explicit `--settings-store`/`--keymap-store` pair for exactly this reason.

### Writing

| Command | What it does |
| --- | --- |
| `quickthorn-cli write <PATH> [--fail-after-bytes N]` | Write stdin to `PATH`, replacing it atomically |
| `quickthorn-cli read <PATH>` | Print `PATH`'s bytes to stdout |
| `quickthorn-cli mkdir <PATH>` | Create **one** directory; the parent must exist |
| `quickthorn-cli new-file <PATH>` | Create **one** empty file; the parent must exist; refuses if occupied |
| `quickthorn-cli delete <PATH> [--recursive] --yes [--delete-read-only]` | Delete a file, symlink, or directory permanently. Refused without `--yes`; on Windows, read-only items are kept unless `--delete-read-only` is given (see notes below) |
| `quickthorn-cli trash <PATH>` | Move a path to the OS trash / recycle bin (recoverable) |
| `quickthorn-cli rename <FROM> <TO> [--overwrite]` | Move an entry within one provider |

```bash
printf 'hello quickthorn' | quickthorn-cli write /tmp/demo/a.txt
quickthorn-cli read /tmp/demo/a.txt            # hello quickthorn
quickthorn-cli new-file /tmp/demo/empty.txt    # zero-byte create; fails if present
quickthorn-cli rename /tmp/demo/a.txt /tmp/demo/b.txt
quickthorn-cli trash /tmp/demo/b.txt           # recoverable via the OS trash
quickthorn-cli delete /tmp/demo --recursive --yes
```

**`delete` requires `--yes`.** Permanent delete asks for explicit confirmation by default
(`[safety] confirm_permanent_delete`, on by default — Phase 7, ADR-0058); omitting `--yes` refuses
with a typed error and deletes nothing, *even with `--recursive`*:

```bash
$ quickthorn-cli delete /tmp/demo --recursive
permanent delete of `/tmp/demo` requires confirmation — pass --yes to proceed
$ echo $?
1
```

This CLI gate does not itself read `[safety] confirm_permanent_delete` — it always asks unless
`--yes` is given, because this one-shot path has no way to point at a settings store at all (no
`--settings-store` flag on `delete`). The setting *is* read on the path that does attach a store: a
`quickthorn-cli workspace` session's `exec file.delete_permanent` (§3), and both the desktop and
`quickthorn-tui`. In the **desktop** that is now a real conversation rather than a dead key: since slice
7-ii, `Shift+Delete` raises a prompt naming exactly what would be deleted, and accepting re-issues
the same command with `confirmed: true` (the shell renders the prompt; core still owns the policy —
the frontend never reads the setting to decide whether to ask). The desktop also has a `[safety]`
toggle now, in the Config UI's General section.

In **`quickthorn-tui`** the same conversation exists since F39 closed (2026-08-11): `Shift+Delete`
at the shipped default opens a bounded confirmation dialog with captured target ownership and
scrollable full core text. Fixed `y`/`n` actions confirm or cancel; initial Enter leaves the action
unconfirmed, and `Esc` cancels with nothing deleted. `y` re-issues `file.delete_permanent` with
`confirmed: true` and the capture.
Resize retains the target and local refusal; stale ownership queues nothing. As on
the desktop, core owns the policy; the TUI never reads the setting to decide whether to ask.
Setting `quickthorn-cli settings set safety.confirm_permanent_delete false` still turns the refusal
off everywhere at once, for users who prefer not to be asked.

**On Windows, read-only files and folders are kept unless you say otherwise.** Windows refuses
to delete an item with the read-only attribute. A one-shot `delete` then leaves it in place,
reports that it is read-only, and exits non-zero. Add `--delete-read-only` to clear the attribute
and remove such items too:

```powershell
quickthorn-cli delete C:\Temp\demo --recursive --yes --delete-read-only
```

Linux and macOS delete a read-only file from a writable folder without refusing, so none of this
applies there: no item is kept and no question is asked.

On Windows, a permanent delete started from `file.delete_permanent` (or the no-trash part of `file.trash`,
below) asks instead. The job waits on a read-only question that names the item and says whether it
is a file or a folder; `queue show` prints it as a `read_only path=… kind=file|folder
decisions=delete,skip` line. Answer it with `queue resolve-read-only <JOB> --decision delete|skip`:
without `--all` the answer is for that item only and the job asks again at the next one, with
`--all` it covers every later read-only item in the job. A job that skipped anything ends
`CompletedWithErrors`. `queue cancel` stops the job instead. Answering a job that has no read-only
question is refused, and so is a `--generation` that no longer matches.

**`trash` asks too, by default, but answers to its own setting.** Since
`confirm-trash-delete`, `file.trash` carries the same `confirmed` flag as
`file.delete_permanent` and is gated by its own `[safety] confirm_trash`
(also on by default) — turning `confirm_permanent_delete` off does not
silence trash prompts, and vice versa. On the desktop, `F8` / `Delete` raise
the same confirm-delete prompt component `Shift+Delete` uses, worded for
trash ("Delete to Trash?", never claiming permanence) and naming the target;
accepting re-issues `file.trash` with `confirmed: true`. `quickthorn-tui` has the
same bounded confirmation dialog for `F8`/`Delete`, retaining the captured target and local
refusal across resize. Independently of the setting,
a target whose provider cannot resolve an OS path (an archive member, most
remote paths) always asks before trashing, because ADR-0029 sends exactly
those targets through a permanent `VfsProvider::delete` instead of the OS
trash — the refusal's reason names them and says so, and turning
`confirm_trash` off does not silence that one. On Windows the same applies to
network shares, which have no Recycle Bin: a UNC path (`\\server\share\…`) or a folder on a
mapped network drive is refused with the reason that it would be permanently deleted, and a
confirmed `file.trash` deletes it permanently. Local drives keep the Recycle Bin. `Shift+Delete` (permanent
delete) is unaffected by any of this. **`quickthorn-cli trash <PATH>` itself does
not change**: like `copy`/`move`, it submits straight to the queue, does not check for a
network share, and never
asks — the confirmation conversation above belongs to `file.trash` dispatch
(`workspace exec`, the desktop, `quickthorn-tui`), not to this one-shot scripted
path.

#### Browsing, restoring, and purging Trash (`trash-bin`)

`quickthorn-cli trash-bin` drives the OS trash inventory and queued restore/purge/empty
jobs directly (P2 parity with desktop and `quickthorn-tui`). Items are addressed by
their opaque platform-minted key (`v1:...`) printed by `list`, never by display
name.

```bash
# List Trash items (bounded window; --sort name|original-location|deleted-at|size, --direction asc|desc, --filter, --offset, --limit, --json)
quickthorn-cli trash-bin list --sort deleted-at --direction desc --limit 20 --json

# Restore one or more keys to their original paths (never overwrites; --on-conflict skip|rename|fail)
quickthorn-cli trash-bin restore <KEY>... --on-conflict rename --wait --json

# Restore into an explicit local folder
quickthorn-cli trash-bin restore <KEY>... --to /path/to/dir --on-conflict skip --wait --json

# Permanently delete specific Trash keys (requires --confirm; no setting disables it)
quickthorn-cli trash-bin purge <KEY>... --confirm --wait --json

# Preview or permanently empty Trash (--dry-run previews; --confirm deletes; refused when truncated >100,000 items)
quickthorn-cli trash-bin empty --dry-run --json
quickthorn-cli trash-bin empty --confirm --wait --json
```

In a `quickthorn-cli workspace` session (and desktop/`quickthorn-tui`), Trash browsing uses
five registered commands:

| Command | Purpose |
| ------- | ------- |
| `trash.open` | Open (or refresh) the session-scoped Trash route in the active or named pane (`{"pane":"left"\|"right"}`). |
| `trash.restore` | Queue a no-overwrite restore to each chosen item's original path (`{"capture": ...}`). |
| `trash.restore_to` | Queue a no-overwrite restore into the opposite pane's local folder or an explicit local destination (`{"capture": ..., "destination"?: ...}`). |
| `trash.purge` | Queue permanent deletion of chosen Trash items; always refuses without `"confirmed": true`. |
| `trash.empty` | Queue permanent deletion of all Trash items (including any hidden by a filter); always refuses without `"confirmed": true` or when truncated. |

Keybindings on a Trash route are dispatched by core rather than rewritten ad-hoc
by frontends:

| Chord / command | On a File route | On a Trash route |
| --------------- | --------------- | ---------------- |
| `F8` / `Delete` (`file.trash`) | Sends chosen files to OS trash (honors `safety.confirm_trash`). | Dispatches to `trash.purge` (same as `Shift+Delete` / `Shift+F8`); always asks for confirmation. |
| `Shift+Delete` / `Shift+F8` (`file.delete_permanent`) | Permanently deletes chosen files (honors `safety.confirm_permanent_delete`). | Dispatches to `trash.purge` with a frozen capture; always asks for confirmation. |
| `F6` (`file.move`) | Moves chosen files to the other pane. | Dispatches to `trash.restore_to` into the other pane's local folder (no overwrite). |
| Other file-only commands (`F5`, `F7`, `file.rename`, …) | Normal file action. | Refused with `NotFileRoute`. |

**Five of these seven now go through the operation queue.** `mkdir`, `new-file`, `delete`,
`trash` and `rename` are submitted as jobs — same conflict policy, same journal, same recovery
as anything else — and their surface did not change, which was the test of whether the temporary
layering exception they used to sit behind had been scoped correctly.

`write` and `read` still reach the provider directly, and that is deliberate rather than
unfinished. The queue's vocabulary is copy, move, delete, trash, rename, mkdir and create-file;
"take bytes from stdin and put them in a file" is none of those. These two exist to exercise the
*provider's* streaming write contract from a shell — which is what `--fail-after-bytes` is for —
and adding a byte-writing job kind to satisfy a comment would put a test affordance into the
operation vocabulary permanently.

Semantics worth knowing before you rely on them:

- **`write` is create-or-replace, published atomically.** The destination is never visible
  half-written: content is staged beside it and renamed into place. A write that is abandoned,
  or whose `finish` is refused, leaves the destination exactly as it was — a failed overwrite
  cannot truncate your file.
- **A failed chunk is terminal.** Once a write errors partway it can no longer publish, even if
  the caller asks it to. Publishing a prefix over a good file is the data loss the whole write
  path exists to prevent.
- **`mkdir` is not `mkdir -p`.** A missing parent is an error, so "I expected that directory to
  be there" stays distinguishable from "make it so".
- **`new-file` creates a zero-byte file** and refuses an occupied path (`ConflictPolicy::Fail`).
  It is not `touch`: timestamps are not updated and existing content is never replaced.
- **`delete` without `--recursive` refuses a populated directory** rather than emptying it, and
  says so.
- **`rename` refuses an existing destination** unless `--overwrite`, and never replaces a
  directory even then. POSIX `rename(2)` would silently clobber; Quickthorn does not, because a
  refusal can be escalated once the user decides and a silent replacement cannot be undone.
- **Failures exit non-zero and name the path, the reason, and the remedy** where there is one
  (`--recursive`, `--overwrite`).

`--fail-after-bytes N` abandons a write after exactly `N` bytes have landed. It exists so the
atomic-publish guarantee is checkable from a shell — nothing a script can do makes a real disk
fail mid-write — and is gated behind the `dev-fixtures` feature so it cannot reach a shipped
binary. It simulates a process that gave up partway, **not** an I/O error from the medium;
`FakeVfs`'s fault scheduler covers that case in-process, where it can be deterministic.

### The operation queue

| Command | What it does |
| --- | --- |
| `quickthorn-cli copy [--queue DIR] [--wait] [--on-conflict P] <SRC>... <DEST-DIR>` | Copy paths into a directory, as a job |
| `quickthorn-cli move [--queue DIR] [--wait] [--on-conflict P] <SRC>... <DEST-DIR>` | Move paths into a directory, as a job |
| `quickthorn-cli pack <SOURCE>... --dest ARCHIVE [--encrypt aes256 --password-stdin] [--encrypt-names] [--no-compression] [--on-conflict P] [--queue DIR] [--json]` | Create an archive from files or directories and wait for the outcome |
| `quickthorn-cli unpack <ARCHIVE>... --dest DIR [--each-subdir] [--flat] [--filter GLOB] [--on-conflict P] [--queue DIR] [--password-stdin] [--json]` | Extract archives and wait for the outcome |
| `quickthorn-cli archive-test <ARCHIVE>... [--queue DIR] [--password-stdin] [--json]` | Verify archive integrity without extracting files |
| `quickthorn-cli queue list --queue DIR` | One line per job, with state and progress |
| `quickthorn-cli queue history --queue DIR [--status GROUP] [--type KIND]... [--path TEXT] [--offset N] [--limit N] [--json]` | A page of finished jobs, newest first, with retry availability |
| `quickthorn-cli queue retry-elevated <JOB> [--item N] [--dry-run] [--expect-digest D] [--json] --queue DIR` | Review or retry eligible failures. Repeat `--item` for several zero-based rows. |
| `quickthorn-cli queue resolve-failure <JOB> --decision retry-elevated [--generation N] [--dry-run] [--expect-digest D] [--json] --queue DIR` | Review or retry the current parked step. |
| `quickthorn-cli queue retry <JOB> --queue DIR [--dry-run] [--json]` | Retry a finished job's recorded failed items and wait for the new job |
| `quickthorn-cli queue reveal <JOB> --source\|--destination [--pane left\|right] --queue DIR [--json]` | Print the folder and item that reveal would open for a finished job's first source or its destination counterpart |
| `quickthorn-cli queue show <JOB> --queue DIR` | One job: state/progress, a folded `detail` line (`Query::TransferDetail`), parked collision, failure or read-only question with available decisions, and a bounded failure window. Same subcommand as before — there is no `queue files` (or similar) |
| `quickthorn-cli queue pause \| resume \| cancel <JOB> --queue DIR` | Control one job |
| `quickthorn-cli queue resolve <JOB> --decision D [--all] --queue DIR` | Settle a parked collision |
| `quickthorn-cli queue resolve-named <JOB> --name NAME [--generation N] --queue DIR` | Answer one collision with the exact supplied basename; no `--all` |
| `quickthorn-cli queue resolve-failure <JOB> --decision retry\|skip\|skip-all\|abort [--generation N] --queue DIR` | Answer the current parked failure; `skip-all` affects this job only |
| `quickthorn-cli queue resolve-read-only <JOB> --decision delete\|skip [--all] [--generation N] [--json] --queue DIR` | Answer the read-only question a permanent delete is parked on; `--all` covers every later read-only item in this job |
| `quickthorn-cli queue recover [--resume] --queue DIR` | Report what a killed run left; `--resume` restarts it |
| `quickthorn-cli jobs speed-limit <JOB> <RATE\|off> --queue DIR [--json]` | Change the limit saved on an unfinished transfer before resuming the named queue |
| `quickthorn-cli jobs errors <JOB> --queue DIR [--json]` | Read a page of recorded failures, including verification failure kinds |
| `quickthorn-cli undo --queue DIR` | Query the queue-global undo list, submit one reverse job for its newest step when ready, wait, and report its domain result |

`unpack` preserves member paths by default and fails on conflicts unless you
choose another policy with `--on-conflict`. Use `--queue DIR` with an existing
queue directory if you want to undo the extraction later with `undo --queue DIR`.
`archive-test --json` prints the bounded integrity report with member counts and
typed failures. A failed integrity report exits with status 1. Typed archive
refusals use the exit codes below. Testing preserves undo history.

`pack` creates a new archive at the exact `--dest` path. The destination extension
selects the format from the [Pack column](user-guide.md#archives).
`--no-compression` stores the files as they are. It works for `.zip` and `.tar`;
other formats always compress and are refused before anything is written.

#### Archive passwords on the command line

Use `--encrypt aes256 --password-stdin` to create a WinZip AES-256 ZIP.
`--encrypt-names` requests encrypted file names. Quickthorn currently refuses ZIP
name encryption, encrypted 7z creation and TAR encryption before writing.
For `unpack` and `archive-test`, `--password-stdin` supplies a single password
for the invocation.

`--password-stdin` reads one UTF-8 line of 1 to 1024 bytes. Quickthorn strips LF or
CRLF and preserves other characters. Supply the password through stdin from
the person using Quickthorn. The archive commands accept no password value from
arguments or the environment. With `--json`, typed refusals print an API error
object to stderr. Its `kind` holds the typed name and associated fields.

In a scratch directory with a `report.txt` file and an empty `out` directory,
run these PowerShell examples with the synthetic password shown.

```powershell
'fixture-only' | quickthorn-cli pack report.txt --dest protected.zip --encrypt aes256 --password-stdin --json
quickthorn-cli archive-test protected.zip --json
'fixture-only' | quickthorn-cli archive-test protected.zip --password-stdin --json
'fixture-only' | quickthorn-cli unpack protected.zip --dest out --password-stdin --json
quickthorn-cli pack report.txt --dest reports.tar.zst --json
```

The second command exits 4 and reports `archive_password_required`. The next
two succeed with the password, and `out/report.txt` contains the original bytes.

| Exit | Result or JSON kind |
| --- | --- |
| 0 | Success |
| 1 | Other operation or input failure, including a failed integrity check |
| 2 | Invalid command-line usage |
| 4 | `archive_password_required` |
| 5 | `archive_password_rejected` |
| 6 | `archive_index_limit` |
| 7 | `archive_needs_local_file` |
| 8 | `archive_encryption_unsupported` |

Inside a workspace script, send `exec archive.unlock` with an absolute Quickthorn
VPath and the password on stdin. Replace the path below with the path to your
fixture. Retry the original operation after unlocking, then clear remembered
passwords when finished.

```text
exec archive.unlock {"archive":"/C/demo/protected.zip","password":"fixture-only"}
exec archive.forget_passwords
```

To inspect the TAR member index, run this directive before and after entering
`reports.tar.zst` in the workspace. It accepts a bare or JSON-quoted Quickthorn VPath
and prints an `archive-index:` JSON record. Before mounting, the status is
`NotIndexed`. Once the index is available, `Ready` includes the member count.
An ISO's `Ready` status also indicates whether it contains UDF.

```text
query archive-index "/C/demo/reports.tar.zst"
```

#### Copy and move options

For `copy` and `move`, pass `--filter '*.txt | *.bak node_modules/'` to select
text files, skip backups and prune `node_modules`. Quote patterns with spaces
inside the filter. Alternatively, pass semicolon-separated basename patterns to
`--include`, `--exclude-files` and `--exclude-folders`. Add `--match-case` to
make the typed lists case-sensitive. Moves leave excluded entries at the source.

Both commands use the saved `transfer.verify` unless you pass `--verify` or
`--no-verify`. Verification compares the bytes Quickthorn read with the bytes it
reads back before publishing. The disk may serve that read from memory.
A move done by renaming has no copied bytes to verify. Use `--settings-store PATH`
to select a settings file.

`--speed-limit 20M` caps one job. Rates are bytes per second and the suffixes
`K`, `M` and `G` use powers of 1024. The range is 64 KiB/s to 100 GiB/s.
`off` clears the per-job limit. A saved `transfer.speed_limit` caps all
transfers in the session, and the lower of the two limits applies.

```sh
quickthorn-cli copy ./project ./dest --filter '*.txt | node_modules/' --verify --json
quickthorn-cli move ./inbox ./archive --include '*.log;*.txt' --speed-limit 20M --json
quickthorn-cli jobs speed-limit 1 off --queue ./queue --json
quickthorn-cli settings set transfer.speed_limit 20M --dry-run --json
```

With `--wait --json`, the transfer summary includes the filter and counts, the
number of files that passed or failed verification, and the job, global and
effective limits in bytes per second. A JSON limit of `null` means off.
Use `jobs speed-limit --queue DIR` once the previous queue process has exited.
Set `QUICKTHORN_SETTINGS_FILE` to use an alternate settings file for both
`jobs speed-limit` and queue commands that start or continue work. To change
a live workspace's limits, send `SetJobSpeedLimit` or `UpdateSettings` to that
workspace through its `command-nowait` input.

`queue history` accepts `problems`, `completed`, and `cancelled` for `--status`.
Repeat `--type` to match any of `copy`, `move`, `delete-and-trash`, `rename`,
`new-folder`, `attributes`, `archive`, and `other`. `--path` matches a
case-insensitive substring in the displayed source, destination, or recorded failed
item paths. The offset defaults to 0 and the limit defaults to 50. Limits above
128 return an error. Use `--limit 0` for counts alone.

The text header reports `total`, `problems`, `completed`, and `cancelled`. `total`
counts jobs matching all filters before paging. The three status counts apply the
kind and path filters. Each row gives the local finish time (`YYYY-MM-DD HH:MM`),
operation kind, route, state, and any retry information the queue reports. `+N more`
counts additional source paths. An older job with no recorded finish time shows
`Time unavailable`.
For a multi-rename, the `retry: N of M` count is an upper bound until a dry run or
retry checks where each file is now; pairs whose file is gone are left out then.
`--json` prints the `QueueWindow` reply with `jobs`, `total`, `order_generation`,
and `counts`.

`queue retry` submits a new job for the original job's recorded failed items.
History links the two jobs. The command keeps its worker alive until the new job
finishes or needs a decision. `--dry-run` lists the paths and adds no job.
`--json` prints the `RetryOutcome` reply. A refusal exits with status 1 and
prints its reason on stderr as text or as the JSON `Refused` outcome. If an
accepted retry ends with errors or needs a decision, the command still prints
the submission on stdout and reports the job error on stderr with status 1.

For an administrator retry, first run
`quickthorn-cli queue retry-elevated 7 --item 0 --queue DIR --dry-run --json`.
Check the action, paths, replacement choice, ineligible rows, total and
prompt count. Use `--offset N --limit 128` to see additional rows. The
dry run creates no job and opens no OS prompt. After the user confirms,
repeat the same selection with `--expect-digest D` in place of `--dry-run`,
substituting the returned digest for D. A changed review stops before consent.
The digest covers the entire selection of eligible actions across pages.
For a parked item use `queue resolve-failure 7 --decision retry-elevated`
with the same review flags and the current generation.

Apply waits for the linked job. JSON includes its job and origin IDs, digest,
consent and per-item outcomes. Exit status is zero only when all actions
finish with `Done`. Refusal, cancellation and incomplete work return nonzero.
Read the results before retrying anything marked `Unknown`. See
[administrator rights](user-guide.md#when-quickthorn-is-not-allowed-to-change-a-file)
for installation requirements and Undo limits.

`queue reveal` prints `folder:` (the folder reveal would open) and `item:` (the
name the cursor would land on) for the job's first source or for that source's
counterpart where the job wrote it. When the item, or a folder on the way to it,
no longer exists, `folder:` is the nearest folder that does and `missing:` names
the first path that is gone. `--json` prints the `Revealed` reply's `folder`,
`item`, and `missing` fields. A one-shot command has no panes to change, so
`--pane` only selects the pane the reveal is resolved against. A job not in
History, a side the job does not have (a delete has no destination), or an
unreachable folder exits with status 1 and one sentence on stderr. In a
`workspace` session, `exec queue.reveal {"job":N,"which":"destination"}` (with
an optional `"pane":"left"` or `"right"`) opens the folder in the pane, puts the
cursor on the item, and prints the same fields as a `revealed:` record.

`resolve-named`, `resolve-failure` and `resolve-read-only` keep their process alive until the
addressed job settles or parks again, then report its actual state. They do not resume
other recovered work. Names retain their whitespace and are validated by the
selected provider. Failure choices and reasons come from `queue show` or the
shared `Job` query; Retry can be unavailable after an ambiguous partial effect.
Omitting `--generation` answers the current unanswered question. A supplied
generation fences an observation in the same engine lifetime: a value printed
by an earlier process is not a restart CAS token. Live workspace scripts can
send the generation from their own `query-api` response. An already accepted
Retry recovered as queued work still requires explicit `ResumeRecovered`
(or `queue recover --resume`); querying or answering another job does not start it.

For example, after inspecting a parked job (replace `7` with its actual id):

```bash
quickthorn-cli queue show 7 --queue /tmp/demo-queue
quickthorn-cli queue resolve-named 7 --name 'report-v2.txt' --queue /tmp/demo-queue
# For a parked failure instead, choose one available answer:
quickthorn-cli queue resolve-failure 7 --decision retry --queue /tmp/demo-queue
```

A typed name is one basename, not a path, and is never an unattended policy.
If that name is occupied, the job parks again without replacing either
occupant. Ordinary `resolve --decision rename` still derives a name;
`resolve --decision skip --all` still applies only to later collisions in that
job. Failure `skip` records a failed item, `skip-all` continues past remaining
failures in that job (not all remaining files), and `abort` retains completed
effects and their counts. A Move whose copy landed but source removal failed
has no safe item Retry. A stale displayed answer is refused; inspect the new
question before answering again.

`--on-conflict overwrite-older` and `queue resolve --decision overwrite-older
[--all]` use the same core policy. For regular-file copy/move collisions with
known provider timestamps, only strictly older destinations are replaced.
Equal/newer destinations are skipped; unavailable timestamps or unsupported
types never authorize replacement. Each collision is checked again by the
worker, including after apply-to-all or queue recovery. `queue show` reports
whether this answer is available for the current question. New decision values
require the updated CLI/TUI/desktop when reopening that queue; existing values
retain their meaning.

To inspect and answer in one engine lifetime, keep `quickthorn-cli workspace --root
/tmp/src --queue /tmp/demo-queue` running and use its stdin directives. With
real source `/tmp/src/a.txt` and existing destination directory `/tmp/dst`, this
submits a job that asks about both collisions and failures:

```text
command-nowait {"SubmitJob":{"submission":{"Copy":{"sources":["/tmp/src/a.txt"],"destination":"/tmp/dst"}},"conflict":"Ask","error":"Ask"}}
```

If the returned `JobQueued` id is `1`, query it with the following. Substitute
the returned id otherwise:

```text
query-api {"Job":{"job":1}}
```

When it is AwaitingDecision, inspect `parked_on` / `parked_failure` and
`decisions`. If that response's generation is `4`, these are alternative
answers for an available supplied-name collision or available failure Retry;
use the actual displayed generation and matching question kind:

```text
command-nowait {"ResolveConflictNamed":{"job":1,"name":"report-v2.txt","expected_generation":4}}
command-nowait {"ResolveFailure":{"job":1,"decision":"Retry","expected_generation":4}}
```

`command-nowait` dispatches without waiting for background jobs; `query-api`
observes their real state. Use `command` when the script should settle the
operation before its next directive. The one-shot `copy` / `move` commands
have no Ask error-policy flag; typed `SubmitJob.error` is the live workspace
surface for that policy. Continue and Stop retain their existing API meaning.

`mkdir`, `new-file`, `delete`, `trash` and `rename` take `--queue`/`--wait` too. Every invocation
that worked before still works and still behaves identically: without `--queue`, the job runs on
a queue that lives only for that command, and is always waited for.

```bash
mkdir -p /tmp/demo-queue
quickthorn-cli copy --queue /tmp/demo-queue --wait /tmp/src /tmp/dst   # exits 0 only if it completed
quickthorn-cli queue list --queue /tmp/demo-queue
```

- **`--on-conflict` is `ask|overwrite|skip|rename|fail`, and defaults to `fail`.** A
  non-interactive caller that defaulted to *ask* would park forever; one that defaulted to *skip*
  would silently do less than it was told; one that defaulted to *overwrite* would destroy data
  nobody mentioned. `rename` writes beside the occupant as `a (2).txt`, deterministically.
- **`--wait` is the foreground mode.** It blocks until the job stops moving on its own — a
  terminal state, or `paused`, or parked awaiting a decision — and exits non-zero unless the job
  finished with no recorded failure. Skipped items exit zero (you asked for them) but the count is
  reported on stderr, so nothing goes unmentioned.
- **Without `--wait`, the command prints the job's id and returns.** The job is journaled, but a
  one-shot process ends before it can finish: use `--wait` to run it now, or `queue recover
  --resume` to run what an earlier invocation left. **Ending the process does not cancel the
  job** — a shutdown is an interruption, not a decision, so whatever the worker had not finished
  comes back `queued` and the id you were given stays redeemable. (It used to be spelled as a
  cancel, which is terminal: the job was journalled `Cancelled` from under the caller, `recover`
  would never mention it again, and the work could never be done. FINDING-8.)
- **There is no default queue location.** `--queue` is required for every `queue` subcommand,
  because the first frontend that needs a user-level default is the desktop shell in Phase 3B, and
  choosing one now would add a platform data-directory dependency before its consumer exists.
- **`queue pause` and `queue resume` reach a job this process is running; `queue cancel` does
  not have to.** The queue is not a daemon: a job runs in the invocation that submitted it, so a
  second `quickthorn-cli` process sees only what the journal recorded, and a reopened queue starts
  nothing until `queue recover --resume`. The split follows what is durable. `Cancelled` is
  terminal and journalled, so `queue cancel` means the same thing in the next process as in this
  one. `Paused` is not, and by design: recovery puts every unfinished job back as `queued`,
  because "paused" describes a worker holding station and after a restart there is no worker. So
  **`queue pause` refuses a queued job** rather than setting a flag nothing will read and printing
  a state it is about to discard — it names `queue cancel` instead. `queue resume` and
  `queue resolve` are already refused by the engine unless the job is paused or parked
  respectively. Phase 3B's queue UI holds one long-lived session and does not meet this at all.
- **`queue recover` does not restart anything.** Opening the queue is itself the rollback —
  staging artefacts a killed process left are discarded before any worker starts — and what
  `recover` prints is the jobs that came back unfinished. `--resume` is what restarts them,
  and it **waits** for what it restarted, exactly as `--wait` waits for a job it submitted:
  the queue is not a daemon, so the process that asked for the resume is the only one that can
  run it. Exit status is that of the first resumed job that did not end cleanly, and every
  resumed job is waited for before that status is reported. (It used to return immediately,
  which meant the process ended while the copy was still going and the shutdown journalled the
  recovered job as `cancelled` — a resume that made the work permanently unfinishable and
  reported success.)
- **Submitting a new job into a queue that holds recovered work runs that work too.** Jobs run
  oldest first, so `quickthorn-cli copy --queue Q …` against a queue with an unfinished job starts
  that job before its own. "A reopened queue starts nothing" means *nothing on its own* — it is
  about `queue list`/`show`/`pause` reading a still queue, not a promise that recovered work
  stays parked once something else asks the queue to run.
- **`queue show` folds `Query::TransferDetail` into one `detail` line.** Fields (from
  `quickthorn-cli queue show --help` and the `detail_line` formatter): `phase`, `current_item`
  (or `(none)` with `n/a` totals), `current_item_total`, `current_item_transferred`,
  `files_succeeded`, `files_skipped`, `files_failed`, `files_pending`, `files_split_known`,
  `elapsed_ms`, `rate_bytes_per_sec`, `eta_ms`. Unknown totals print `unknown`; missing
  timing/rate/ETA print `unavailable`, never `0`. `current_item` is only a file mid-transfer:
  the engine clears it the instant an item stops, including a parked collision (that path is
  `conflict target=…` on a later line). File-outcome *rows* are not on this line — they stay
  on workspace `query-api {"FileOutcomeWindow":…}` (see [§3](#3-the-workspace-session--the-actual-file-manager)).
- **A second process cannot see another process's volatile samples.** Live pause/resume/detail
  work runs against the in-process engine. A later `quickthorn-cli` reading the same journal still
  shows durable state, but `elapsed_ms=unavailable`, no rate/ETA, and
  `files_split_known=false`. There is no daemon and no new one-shot subcommand to invent one.
- **Queue and file-outcome windows are capped at 128 rows** (`quickthorn_api::MAX_ROW_WINDOW_LEN`).
  `len: 0` is a valid count-only read. A larger `len` is refused with typed
  `WindowLenExceeded` (the stderr names the requested length and the cap). The engine retains
  at most 1,024 file-outcome rows per job and 8,192 engine-wide; oldest evicted; the current
  item is never evicted while it runs. Elapsed time is time since execution started **in this
  process**, including pauses. Rate/ETA use at most 32 samples over five seconds of active
  transfer, expire after five seconds without a fresh sample, and are absent while queued,
  paused, blocked, or finalizing. `Jobs` / `Job` / `JobErrors` / pause / resume / cancel /
  conflict / recovery / Undo shapes are unchanged; the new queries are additive.

`QUICKTHORN_ABORT_AFTER_BYTES=N` makes the foreground wait kill its own process — `abort()`, so no
destructor runs — once the job it is waiting on reports at least `N` bytes done. It is the
queue's counterpart to `--fail-after-bytes`, gated behind `dev-fixtures` the same way, and it
exists because the crash guarantee cannot otherwise be checked from a shell: `timeout -s KILL 2
quickthorn-cli copy …` is a race against an unknown disk, and on a fast one the kill never lands and
every assertion about orphans is trivially true of a completed copy. Progress is announced in
whole megabytes, so `N` lands at the same point of the same item on every machine. See
`apps/quickthorn-cli/tests/crash_recovery.rs`.

The managed apply subprocess fixture uses `QUICKTHORN_ABORT_MANAGED_APPLY_AT` in
builds with `dev-fixtures`. Use `intent-synced`, `before-rename` or
`after-rename` in an isolated test configuration to stop at the corresponding
move boundary. `apps/quickthorn-cli/tests/managed_apply.rs` checks the resulting
folder and receipt in a fresh CLI process.

### Global undo

`file.undo` works on a durable, workspace-global undo list, newest first by
submission order; pane focus, cursor, tab, and frontend do not select the
action. Each invocation pops the newest step and submits one reverse job, so
repeated invocations walk back through older steps. The list is bounded by
`ops.undo_max_steps` (default 20) and `ops.undo_backup_max_mb` (default 512);
the oldest steps are dropped first. `file.redo` (`Ctrl+Y`, `Ctrl+Shift+Z`)
applies the most recently undone step again when it was a move, rename,
multi-rename or mkdir; any new file job clears the redo list. While any file job
is queued, running, parked, paused, or recovered, undo and redo report Busy
instead of racing that work.

Supported effects are copy, move, rename, multi-rename, create-file, mkdir,
pack, unpack, and trash when the backend returns an exact restorable receipt. An
overwrite can restore the exact previous entry from its journal-owned sibling
backup. A partial or cancelled original job is ready only when every successful
mutation has a complete safe inverse; skipped, refused, and never-started items
add no reverse work.

The command fails closed. It returns a typed, actionable error for an empty
undo list, active work, a barrier on top of the list, an unsupported provider/trash inverse, a changed
created output, an occupied move/restore source, a stale receipt, or reverse-job
failure. Permanent delete and trash that fell back to provider delete are
explicit unavailable barriers; `file.undo` never skips them to alter an older
action. A stale/collision refusal leaves current filesystem bytes and paths
untouched and has no force-overwrite mode.

The headless product path needs a durable queue because an ephemeral one ends
with its command:

```bash
mkdir -p /tmp/quickthorn-undo-queue /tmp/quickthorn-undo-demo/src /tmp/quickthorn-undo-demo/dst
printf 'original\n' > /tmp/quickthorn-undo-demo/src/example.txt
quickthorn-cli copy --queue /tmp/quickthorn-undo-queue --wait \
  /tmp/quickthorn-undo-demo/src/example.txt /tmp/quickthorn-undo-demo/dst
quickthorn-cli undo --queue /tmp/quickthorn-undo-queue
# /tmp/quickthorn-undo-demo/dst/example.txt is gone; the source is unchanged.
quickthorn-cli undo --list --queue /tmp/quickthorn-undo-queue
# Lists the undo and redo steps, newest first, each with its job number and
# "ready" or the reason it cannot run. Add --json for the same list as JSON.
```

`quickthorn-cli redo --queue DIR` applies the most recently undone step again and
waits, like `undo`; it exits non-zero with `RedoEmpty`, `RedoBusy`,
`RedoUnsupported` or `RedoStaleState` and the reason when it refuses.

Desktop and TUI reach the same registered commands through **Ctrl+Z** and
**Ctrl+Y** / **Ctrl+Shift+Z**. Desktop also puts a quiet counter-clockwise Undo
arrow and a clockwise Redo arrow at the right edge of the global activity row,
above the function-key bar and outside both panes, and the same pair in the
operations drawer footer. Each control's accessible label and hover/focus
explanation name the ready action or the Empty, Busy, or Unavailable reason,
then the step count and the next steps (up to 5, then "and N more"), each
blocked step with its reason. The undo limits are under Settings → General →
History. The TUI reports the same query/error-derived state through its queue
and message surfaces. Neither frontend owns an undo history.

### Examples

```bash
# List the current directory, directories first, natural order
./target/release/quickthorn-cli ls

# Biggest files first, top 20
./target/release/quickthorn-cli sort ~/Downloads --key size --desc --len 20

# Case-insensitive substring, or a glob if the pattern has * or ?
./target/release/quickthorn-cli filter ~/Documents '*.pdf'

# Watch a directory; try touching a file in it from another terminal.
# Enumeration itself emits events, so the first one or two are the initial
# listing landing — a filesystem change shows up as a later generation with
# a changed `total`.
./target/release/quickthorn-cli watch /tmp --take 3
#   ListingUpdated generation=1 total=4
#   ListingUpdated generation=2 total=4     <- enumeration settling
#   ListingUpdated generation=3 total=5     <- a file appeared

# What does Total Commander's "parent directory" key do here?
./target/release/quickthorn-cli keymap resolve 'Ctrl+PgUp'
#   nav.parent

# Fuzzy-search the command registry the way a palette will
./target/release/quickthorn-cli commands list --query 'swppn'
#   panel.swap Ctrl+U
```

### Settings fields (Phase 7 slice 7-i — core/CLI)

`quickthorn-cli settings set <FIELD> <VALUE>` against `settings.toml` (`--store`, default
`data_dir()/settings.toml`). Every field is optional and defaults as shown; a missing file or a
missing field is not an error (ADR-0047). The enumerated fields are validated by core and refuse
with a typed error naming the field on an out-of-set value. `tools.editor` accepts one
executable path/name and is not shell-parsed,
`ui.pane_split_percent` is a bounded integer, and the explicitly boolean fields use
`true`/`false`.

| Field | Values | Default | Consumer |
| --- | --- | --- | --- |
| `ui.theme` | `system` \| `dark` \| `light` \| `night-quickthorn` | `system` | Standard uses Daylight, Dark and Night Quickthorn. Modern maps the same slots to Porcelain, Carbon and Harbor. System follows the device on desktop |
| `ui.background` | `standard` \| `modern` | `standard` | Style. Legacy `soft` reads as `modern` and is normalized on the next save. The terminal needs 24-bit color and an explicit theme |
| `ui.accent` | `brass` \| `teal` \| `green` \| `violet` \| `pink` \| `graphite` \| `#rrggbb` | `brass` | The default is Brass in Standard and Theme color in Modern. Marks the active pane, current file, keyboard focus and search matches on the desktop, and the active pane, current file and headings in the terminal (a custom color needs 24-bit color there). Core makes a color lighter or darker when needed to keep it readable |
| `ui.system_dark_theme` | `dark` \| `night-quickthorn` | `dark` | Theme the desktop app uses when `ui.theme` is `system` and the device is dark |
| `ui.date_format` | `standard`, or `DD`, `MM` and `YYYY` (or `YY`) as day-month-year, month-day-year or year-month-day with one separator (`.`, `/`, `-`) | `standard` | How every date is shown in the desktop app and the terminal. `standard` is `06 Sep 2026` in the desktop app and `2026-09-06` in the terminal. `quickthorn-cli` output keeps its fixed formats |
| `ui.time_format` | `24h` \| `12h` | `24h` | Clock for every time shown in the desktop app and the terminal |
| `ui.density` | `compact` \| `default` \| `comfortable` | `default` | Desktop row height — 22/27/33px (workspace-pane-redesign denser defaults; the three IDs are unchanged from ADR-0072), independent of icon size |
| `ui.folder_tree` | `off` \| `shared` \| `per_pane` | `off` | Shows one folder tree for both panes or a tree beside each pane. Quickthorn reads the ancestors needed to reveal the current folder and loads the other branches on demand. |
| `ui.mouse_back_button` | `previous` \| `parent` | `previous` | Where the back button on the side of the mouse goes in the desktop panes: the folder shown before (`nav.history_back`) or one folder up (`nav.parent`). The forward button always runs `nav.history_forward` |
| `ui.right_click_selects` | `true` \| `false` | `false` | Desktop panes: right-click marks a file, a right-button drag marks a range, and holding the button for half a second opens the Explorer menu (Quickthorn's on macOS and Linux). Overrides `ui.context_menu` for the plain right button |
| `ui.keep_marks` | `true` \| `false` | `false` | Desktop panes: Escape and a click on empty space keep the marks |
| `ui.confirm_drop` | `true` \| `false` | `false` | Desktop: ask before files dropped on a pane are copied or moved |
| `ui.rename_selects_extension` | `true` \| `false` | `false` | Desktop: renaming in the list starts with the extension selected too |
| `ui.exact_sizes` | `true` \| `false` | `false` | Desktop: the Size column shows full byte counts |
| `ui.folder_brackets` | `true` \| `false` | `false` | Desktop: folder names are shown as `[name]` |
| `clipboard.clear_after` | `off` \| `30s` \| `1m` \| `5m` | `off` | Clears a copy made in the desktop app after this time or when the app closes, unless something replaced it |
| `clipboard.skip_history` | `true` \| `false` | `false` | Marks desktop copies as private, for Windows clipboard history and the clipboard managers that follow such marks |
| `updates.check` | `true` \| `false` | `true` | The desktop app asks GitHub at most once a day for the latest release and shows a note when it is newer. `false` never asks by itself; `ui.check_updates` and `quickthorn-cli updates check` still do |
| `ui.icon_size` | `small` \| `medium` \| `large` | `medium` | Desktop row icons (12/14/20px), clamped independently of density |
| `ui.first_run_seen` | `true` \| `false` | `false` | First-run keymap intro |
| `ui.pane_split_percent` | integer, inclusive `25`–`75` | `50` | Desktop pane geometry; persisted when a splitter interaction completes (drag, keyboard, or a double-click reset to 50) |
| `ui.column_widths` | `<ext>,<size>,<modified>` CSS px, each inclusive `24`–`640` (`[ui.column_widths]` table in the file) | absent (`auto`: the desktop's width-adaptive defaults) | Desktop listing Ext/Size/Modified widths for both panes; persisted when a header column-edge drag completes |
| `keymap.preset` | `quickthorn-default` \| `vanilla-tc` | `quickthorn-default` | Keymap composition's preset layer |
| `keymap.quick_search` | `typing` \| `ctrl_alt` \| `off` \| `command_line` | `typing` | Filename type-to-jump in desktop and TUI file lists. `command_line` sends plain typing to the command line instead |
| `tools.editor` | executable path/name; empty means automatic resolution | empty string (`""`) | `resolve_editor_command()`: attached setting, `VISUAL`, `EDITOR`, then Windows `notepad.exe`, macOS `open -e`, or Linux `xdg-open` — **not** consulted by `quickthorn-cli edit` (see the note in §2) |
| `tools.editor_line_args` | nonempty JSON array of argument strings, or `null` to clear | unset | Opens a Find hit at its match in an attached workspace. Each item expands into one argument. See [External editor](#external-editor-phase-6-slice-6d--clicore) |
| `viewer.default_mode` | `auto` \| `text` \| `hex` | `auto` | `view.open`'s mode, only when the command's own call omits one (an explicit mode always wins) — **not** consulted by `quickthorn-cli view` (see the note in §2) |
| `viewer.wrap_f3` | `true` \| `false` | `false` | Default line wrapping for the F3 viewer |
| `viewer.wrap_quick_view` | `true` \| `false` | `false` | Default line wrapping for quick view |
| `viewer.maximized_f3` | `true` \| `false` | `false` | Whether the desktop F3 viewer dialog opens maximized (edge to edge) instead of at its large default size |
| `panel.show_hidden` | `true` \| `false` | `false` | Initial hidden-entry visibility for a newly **created** tab (`Ctrl+H` / `panel.toggle_hidden` toggles it live; a restored tab keeps its saved visibility instead) |
| `panel.sort_key` | `name` \| `ext` \| `size` \| `mtime` | `name` | Initial sort key for a newly created tab and for each folder a tab navigates into |
| `panel.sort_direction` | `asc` \| `desc` | `asc` | Initial sort direction for a newly created tab and for each folder a tab navigates into |
| `safety.confirm_permanent_delete` | `true` \| `false` | `true` | Whether `file.delete_permanent` (`Shift+Delete`) requires confirmation before it proceeds (§2's "`delete` requires `--yes`" note; §4's `file.delete_permanent` row) |
| `safety.offer_elevated_retry` | `true` \| `false` | `true` | Offer to retry eligible local failures with administrator approval. Turning it off also blocks the queue command. |
| `safety.confirm_trash` | `true` \| `false` | `true` | Whether `file.trash` (`F8` / `Delete`) requires confirmation before it proceeds, governed independently of `confirm_permanent_delete` (§2's "`trash` asks too" note; §4's `file.trash` row). |
| `find.record_recent_searches` | `true` \| `false` | `false` | Record each successful `find.start` in the recent-searches history (≤ 10, newest first — "Recent searches" under Find files). Off by default because criteria can hold private content text; setting it to `false` clears the history first (pass `settings --saved-searches-store PATH` when the saved searches are not at the default path) |
| `find.use_system_index` | `off` \| `auto` | `auto` | Default search method for Find when a search does not pass `--index`. `auto` answers name searches from the OS file index (Everything 1.4 on Windows, Spotlight on macOS, plocate/mlocate on Linux) for covered local folders and searches folders otherwise; every hit is checked on disk. `require` is a per-search choice only (`find --index require`) and is refused here |
| `history.keep_days` | integer from 0 to 3650 | `90` | Remove finished jobs older than this many days from History. Use `0` for no age limit |
| `history.keep_jobs` | integer from 10 to 100,000 | `1000` | Keep the newest finished jobs in History up to this limit, plus jobs still needed for pending backup cleanup |
| `ops.undo_max_steps` | integer from 1 to 1,000 | `20` | How many file operations Undo keeps. Lowering it drops the oldest undo steps: at once when changed in the app, at the next queue open when saved with `quickthorn-cli` |
| `ops.undo_backup_max_mb` | integer from 1 to 1,048,576 (MiB) | `512` | How much space Undo may keep for files an operation replaced. Oldest undo steps are dropped to stay under it; one operation that alone exceeds it still completes but cannot be undone |
| `navigation.record_recent_folders` | `true` \| `false` | `true` | Record at most 200 successful explicit folder visits and keep eligible local folders across restarts in `recent-folders.toml` beside `folder-suggestions.toml` (same eligibility as suggestions: fixed local volumes; network/removable only with their include settings; exclusions honored). Disabling clears recents and deletes that file, its backup and temporary siblings; favorites and per-tab navigation history are unchanged. Also turns folder suggestions off and deletes their file |
| `navigation.project_places` | `true` \| `false` | `true` | Discover `.quickthorn/places.toml` in local folders. Changes apply immediately and persist; off clears the cache, stops automatic discovery and hides Project results. Explicit `project-places list` / `check` remain available |
| `navigation.folder_suggestions` | `true` \| `false`, or omit the key | compiled default `false` (measurement gate failed; opt-in) | Learn folders into `folder-suggestions.toml`. Omitted means the compiled default; an explicit `false` stays false if the default ever changes. Effective only when `record_recent_folders` is also true; turning either off deletes the suggestions file, its backup and temporary siblings |
| `navigation.suggest_network_folders` | `true` \| `false` | `false` | Offer suggestions for folders on network volumes. Read from memory on each visit |
| `navigation.suggest_removable_folders` | `true` \| `false` | `false` | Offer suggestions for folders on removable volumes. Read from memory on each visit |
| `navigation.suggestion_exclusions` | JSON array of patterns, at most 64, each at most 512 UTF-8 bytes | `[]` | Skip and purge matching learned folders and their descendants. `quickthorn-cli settings set` takes the list as a JSON array, for example `["/secret/**","**/tmp"]`; see [pattern syntax](user-guide.md#suggested-folders) |
| `vcs.git` | `true` \| `false` | `false` | Allow Quickthorn to run Git for [Git Changes](#git-changes). `true` is refused with `Git is unavailable` when no `git` executable is on `PATH`; `false` always succeeds and discards in-flight scans |
| `vcs.git_dim_ignored` | `true` \| `false` | `false` | Use a muted text colour for files Git ignores. Turn on `vcs.git` before changing this setting |
| `vcs.svn` | `true` \| `false` | `false` | Allow Quickthorn to run SVN for [SVN Changes](#svn-changes). Enabling requires `svn` on `PATH`. Disabling cancels in-flight scans and server checks and discards their results |

A History retention dry run prints how many finished jobs the proposed policy
would remove from the platform queue. Set `QUICKTHORN_QUEUE_DIR` when previewing a
custom queue. With `--json`, read the `removed` field. A CLI save takes
effect on the next queue open.

```bash
quickthorn-cli settings --store /tmp/demo-settings.toml set ui.pane_split_percent 63
quickthorn-cli settings --store /tmp/demo-settings.toml set panel.show_hidden true
quickthorn-cli settings --store /tmp/demo-settings.toml set panel.sort_key size
quickthorn-cli settings --store /tmp/demo-settings.toml set tools.editor /usr/bin/vim
quickthorn-cli settings --store /tmp/demo-settings.toml
#   settings: ui.theme=system ui.first_run_seen=false ui.pane_split_percent=63 keymap.preset=quickthorn-default
#   tools.editor="/usr/bin/vim" viewer.default_mode=auto viewer.wrap_f3=false
#   viewer.wrap_quick_view=false viewer.maximized_f3=false panel.show_hidden=true
#   panel.sort_key=size panel.sort_direction=asc safety.confirm_permanent_delete=true
#   find.record_recent_searches=false
```

`quickthorn-cli settings accents` prints the accent colors Quickthorn would draw in each theme
(`accent`, `accent_hover`, `accent_ink`, `accent_edge`, `cursor_outline`, `cursor_bg`) and says
when a color was made lighter or darker, or is close to the selection or warning colors. It saves
nothing. Without options it answers for the stored choices; `--background` and `--accent` try
others, and `--json` gives machine-readable output:

```bash
quickthorn-cli settings --store /tmp/demo-settings.toml accents --background modern --accent '#2a9d8f' --json
```

`quickthorn-cli settings set ui.column_widths 70,90,150` writes the three widths; `settings` shows
`ui.column_widths=auto` until they are set.

The desktop reads `ui.pane_split_percent` through the typed settings query before rendering the
pane grid. It writes one final value after a pointer drag completes or after each completed
keyboard resize; a rejected write leaves the current geometry usable and reports the settings
error instead of presenting the value as saved.

`panel.show_hidden`/`sort_key`/`sort_direction` apply **when a tab is created** — the two panes a
`quickthorn-cli workspace` session opens at startup, and any `tab.new` afterward — and again each time a
tab navigates (navigation opens a new listing), but not retroactively to a tab already open, and not to a tab restored from a session file (which keeps the view it was saved
with). See ADR-0059.

Filename quick search is owned by core: `cursor.quick_search` accepts
`action` (`text`, `backspace`, `clear`, `next`, `previous`), optional `text`, and
optional `pane`/`tab`/`source_id` fences. It moves the cursor in the visible
sorted view without changing marks or filtering. Prefixes are at most 256 UTF-8
bytes and expire after one second. Desktop/TUI plain typing is the default;
`quickthorn-cli settings set keymap.quick_search ctrl_alt` selects Ctrl+Alt typing,
`off` disables the input route, and `command_line` types into the command line. Backspace/Escape edit an active prefix;
unbound Ctrl+Up/Down cycles matches. Explicit bindings and editable/modal/IME
input retain ownership. Quick View's Ctrl+Shift+F searches preview contents.

Session dirty input records bounded capture intent. Names resolve on the save
worker or explicit session query/flush. At most 1,000 selected basenames per tab
are persisted; an oversized live selection saves no marks, preserving the live
selection and avoiding an arbitrary partial restore.

### Keymap customization (Phase 7 slice 7-i — core/CLI)

User keybinding overrides persist in their own file, `keymap.toml` (default
`data_dir()/keymap.toml`, override with `--keymap-store`). Resolution composes four layers, each
later one winning ties: the shipped default map, the selected `[keymap] preset`, the frontend's
terminal-variant layer (`quickthorn-cli`/`quickthorn-desktop` have none; `quickthorn-tui` does), and finally the
user's own overrides — so a user binding always wins. See ADR-0057.

Both list commands emit one row per command, with three tab-separated columns:
`id chord chord...` (or `id (unbound)`), `args=<JSON object>`, and
`targets=<JSON object>`. Each JSON object is keyed by the complete canonical chord,
including commas and spaces in sequences. Values therefore stay correlated even
when one command has several favorite bindings. Targets are null for ordinary
bindings, or carry the favorite ID/label, missing, needs-repair, unavailable or
unsupported state. JSON escaping keeps quotes and whitespace inside labels safe.

`keymap set <chord> hotlist.go --args '{"id":"fav:..."}'` captures only a stable favorite ID for
`hotlist.go`; names, paths, pane captures and open modes are refused in a binding.
The initial stroke needs Ctrl, Alt, Meta or F1-F12. An absent `--args` or JSON null
retains the legacy argument-free policy, even when favorites cannot load.
Standalone set, preview and both lists load the selected favorites store once,
without creating a Workspace or probing providers. The default is the existing
platform hotlist path; `--hotlist-store` selects another file. An absent file is
empty; a load error remains unavailable and prevents favorite binding writes.
Preview does not write and has no host-specific warnings. Actual set revalidates.
A successful set retains its `bound:` line and additionally emits
`displaced-bindings: <json>` whenever complete displaced details are nonempty,
including replacement of favorite A by B on the same command.

The folder picker's `folders.copy_here` and `folders.move_here` actions, the favorite-places `folders.pair_current_tabs`, `folders.pair_swapped`, `folders.add_both_panes` and `folders.undo_open`, and dynamic `folders.show_target`, use the
same override file, with F5/F6 (F3/F4/F7/F8 for places, F9 for Show target) defaults confined to the picker. Rebind them with
`keymap set <chord> folders.copy_here` (or `folders.move_here`); global commands
can keep the same chord. These actions appear in the picker's menu and Keyboard
Help, rather than the global command palette. `Query::FolderPickerBindings`
reports their live cached hints without reading favorites or settings files.
`keymap unset` still unbinds a **chord** in both scopes: removing a rebound
picker override can restore its unmasked F5/F6 default. Explicit picker bindings
can override a shared mask inside the picker while that mask remains global.

```bash
D=$(mktemp -d)

# Rebind, resolve, see it persist
quickthorn-cli keymap set 'Ctrl+Z' nav.parent --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   bound: Ctrl+Z -> nav.parent
quickthorn-cli keymap resolve 'Ctrl+Z' --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   nav.parent

# Unbind masks the chord — resolves to nothing, not an error, and survives a restart
quickthorn-cli keymap unset 'Ctrl+Z' --keymap-store "$D/keymap.toml"
#   unbound: Ctrl+Z
quickthorn-cli keymap resolve 'Ctrl+Z' --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   no binding

# Reset drops the override entirely — the chord falls back through preset/default
quickthorn-cli keymap reset --chord 'Ctrl+Z' --keymap-store "$D/keymap.toml"
quickthorn-cli keymap resolve 'Ctrl+Z' --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   file.undo

# Select a preset — vanilla-tc restores TC's Ctrl+F meaning
quickthorn-cli keymap preset vanilla-tc --settings-store "$D/settings.toml"
#   set: keymap.preset=vanilla-tc
quickthorn-cli keymap resolve 'Ctrl+F' --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   connections.connect

# The listing doubles as the generated keymap reference (reset restored the shipped Ctrl+Z)
quickthorn-cli keymap list --query undo --settings-store "$D/settings.toml" --keymap-store "$D/keymap.toml"
#   file.undo Ctrl+Z

rm -rf "$D"
```

Rebinding onto an already-occupied chord **succeeds** and reports what it displaced, rather than
being refused — deliberately moving a binding is the ordinary case. `keymap set`/`unset`/`reset`
refuse (with an actionable, typed message) an unparseable chord, an unregistered command id, or a
command that needs arguments a bare chord cannot supply.

Product loop through the real binary:
`openspec/changes/phase-7-i-config-surface/scripts/e2e-config-surface.sh` (`forge e2e run`).

Status: **shipped** (user keymap overlay + presets + rebind/unbind/reset commands + new settings
consumers + permanent-delete confirmation + `quickthorn-cli` parity + fixture e2e), at core/CLI.

#### Favorite shortcuts

To bind **Alt+Shift+H → Quickthorn**, copy Quickthorn's actual `id` from your selected
`hotlist.toml`; replace `FAVORITE_ID_FROM_HOTLIST` below. IDs are stable opaque
strings, not necessarily UUIDs. These examples use Bash quoting; JSON forwarding
through other shells, including Windows PowerShell 5, needs that shell's native
argument handling.

```bash
quickthorn-cli keymap preview 'Alt+Shift+H' hotlist.go --args '{"id":"FAVORITE_ID_FROM_HOTLIST"}'
quickthorn-cli keymap set 'Alt+Shift+H' hotlist.go --args '{"id":"FAVORITE_ID_FROM_HOTLIST"}'
quickthorn-cli keymap list --query hotlist
quickthorn-cli keymap list --terminal --query hotlist
# Remove only this override; restore the preset/default/terminal layer beneath it.
quickthorn-cli keymap reset --chord 'Alt+Shift+H'
```

Keymap set, preview and list accept `--hotlist-store PATH` to select the favorite
store, and `--keymap-store PATH` for the override file. Without those flags they
use the shared platform profile. A workspace uses that profile's keymap; there
is no `workspace --keymap-store` flag. `commands list` and `keymap list` retain
the command/chords first column and the tab-separated `args=` / `targets=` JSON
maps described above; parse each whole canonical chord as a map key.

The corresponding entry in the existing `keymap.toml` format is:

```toml
[[binding]]
chord = "Alt+Shift+H"
command = "hotlist.go"
args = { id = "FAVORITE_ID_FROM_HOTLIST" }
```

Do not put chords in `hotlist.toml`: schema v4 adds dynamic targets, while chords
remain in the keymap. See [`hotlist.toml.example`](../crates/quickthorn-core/hotlist.toml.example).
Ordinary `exec hotlist.go` still supports its existing name/context/open-mode
arguments, but a persisted binding accepts exactly `{ "id": "…" }`.

Preview prints `binding-preview: <json>` for desktop and terminal compositions,
including displaced arguments/targets, shorter bound prefixes and overlaps
with another favorite's picker slot. Read it before set; standalone set is an
explicit write and does not ask an interactive confirmation question. Desktop
capture shows the same audit and requires **Confirm shortcut**, independently
of the favorite's unsaved draft. Command-level Settings capture remains
argument-free; create favorite bindings in Manage favorites or the CLI.

The desktop host advisory is conditional and deliberately narrow: Windows
Meta+L, Meta+D, Alt+Tab and Ctrl+Alt+Delete; macOS Meta+Space and Meta+Tab. Linux
has no universal rows because desktop/window-manager settings vary. Standalone
CLI preview supplies no host and emits no host warning. The
host audit
records the actual table, sources and runtime limits; it is not proof that a
terminal or OS will deliver a chord. Current TUI startup leaves Meta reporting
off, so Help marks Meta favorite chords undeliverable. It does not equate Alt
with Meta or enable a new terminal protocol.

Deleting a favorite does not alter keymap overrides. Its chord stays bound and
returns a typed missing-favorite failure, with no lower-layer fallthrough or
implicit picker. Undo reconnects it by restoring the same ID. An unreadable
store is unavailable, not missing. Use Open Favorites to repair/reassign the
target, or `keymap reset --chord 'EXACT_CHORD'` to remove just its override.
**Remove shortcut** uses reset; `keymap unset` / **Unbind** instead installs a
mask. An older build cannot reliably validate the new favorite-capture policy,
Meta bindings or F2 menu behavior: use the matching new core/CLI for reset and
recovery before downgrading.

The terminal quick menu and workspace favorite chords use the same keymap and
saved targets as desktop and CLI. Native Linux PTY coverage proves digit,
resize/Enter and Alt+Shift+H navigation with the shared persisted keymap and
nonempty-recents CLI parity; see the TUI receipt.
Terminal repair feedback is typed and actionable; edit the saved target on
desktop. The legacy full picker can still wait synchronously for up to 10
seconds; the new menu/chord proof does not establish whole-TUI nonblocking behavior.

The desktop **Config UI is now shipped too** (slice 7-ii) and projects this same core state rather
than owning any of it: `Ctrl+,` (keymap spelling `Ctrl+Comma`, bound to `ui.settings_open`) or
`Ctrl+P` → *Open Settings*
opens a five-section overlay with sidebar search — **Appearance** (Style, three
theme tiles plus System, Accent color, a live sample, applies live and
persists; **Done** closes),
**Keymap** (the command list with every live chord, filter, chord capture, rebind/unbind/
reset-one/reset-all/preset, with what a rebind displaced reported inline), **Tools** (`[tools]
editor`, `[viewer] default_mode`), **Version control** (`[vcs] git`, one card per installed tool) and **General** (`[panel] show_hidden`/`sort_key`/
`sort_direction`, `[safety] confirm_permanent_delete`, plus any config-load failure reasons).
Every control re-reads the store after its write, so a value the store refused is never shown as
saved. It is operable from the keyboard alone. Its own product loop is
`openspec/changes/phase-7-ii-config-ui/scripts/e2e-config-ui.sh` (`CONFIG_UI_OK`), and the three
paths that used to be broken in the window — theme, rebind, `Shift+Delete` — are additionally
covered by Playwright against the real webview.

---

### Managed folders

To reproduce the desktop comparison in a running `quickthorn-cli workspace`,
request a bounded report window. Repeat the query while `pending` is true.

```text
query-api {"ManagedReportWindow":{"group":"reclaimable","offset":0,"limit":25,"view":{"sort":"size","descending":true,"filter":""}}}
```

The optional `view` sorts by `name`, `size` or `age` and filters paths
case-insensitively before paging. Unknown values sort last. With a view,
`summary.matching` covers all matches and `summary.reclaimable` covers all
reclaimable folders. Each gives measured `bytes`, the `unknown` count,
the largest measured size (`largest`) and the sum of the three largest
measurements (`largestThree`). Omit `view` for the original inventory order.
The cleanup plan is independent of these options.

Quickthorn starts with no managed locations. In the desktop app or `quickthorn-tui`, open
**Tools → Managed Folders** (or press `Ctrl+P`, run **Open Settings**, and go
to **Managed Folders**). Choose **Add a managed location**, enter the full path
of an existing folder, and review it. On desktop, **Preview** uses all types
(`mode = allocate`, `kinds = ["all"]`, `layout = by-kind`) and their default
keep times. Saving fills unset session paths and enables the managed environment
in Quickthorn terminals and commands without adding profiles or shell hooks. **Pin to Favorites** is optional.
Select **Customize folder types, keep times and tools** to narrow the types,
watch one type or configure tools. **Keep for** applies to matching folder notes in that location.
Review the folders and keep dates in **Preview**, then save. After saving a
location, Settings offers a one-click **Scan & Move existing folders** button.

Active managed locations and their **Quarantine** folders appear under the
**Managed** group in the Locations menu (`Alt+F1` / `Alt+F2` on desktop,
Locations picker in `quickthorn-tui`, `Query::Locations` with `LocationKind::Managed`
in core) without scanning managed trees on menu open. Opening a missing
Quarantine folder creates `.quickthorn-quarantine` only when the parent managed root
is a real directory, refusing links and non-folders.

Search Settings for `keep`, `auto`, or `hook` to find retention, per-kind
auto-prune switches (`kind.<id>.auto_quarantine`, `kind.<id>.auto_purge`, and
per-root overrides), automatic Quickthorn terminal environment (`sessions.auto_env`),
and the **Tool wiring** card (status of the user environment, shell hooks and
the Claude Code hook, with **Repair wiring**, **Remove all wiring** and
**Check again**). Preview any keep-time change before
saving it. Settings displays the file supplying the value and offers **Reset to
default** for a location’s override. Use **Stop managing** to remove a location
from the report while leaving its folders and files in place. The **Managed
Folder Tools** palette command opens the tool switches directly.

Run **Managed Folders** from the **Tools** menu or `Ctrl+P` to view
Reclaimable, Active, Blocked, Worktrees, Caches, or the **Scan & Move** tab.
The Tools menu entry shows a cached `{N} to review` badge when reclaimable
folders are known, without blocking menu open on a disk scan. Select a folder
and press `Enter` to open it in the active pane. Use **Keep folder** to pin it
and **Release folder** to remove your pin. In `quickthorn-tui`, use the left and
right arrows to change groups, `k` to keep or release the selected folder, and
`s` to scan the active pane folder for existing caches and reports (`Space` /
`Enter` cycles `Move`, `Move + link`, `Watch`, `Skip`; `y` runs the reviewed
intake).

Before setting folders aside, navigate out of a folder you opened so the file
pane no longer holds it open. Choose **Review Plan**, check the totals and
reasons, then choose **Confirm Set Aside**. Use **Quarantine** to restore an
earlier folder. Open **Operations** to see the completed job, and use **Undo**
or `Ctrl+Z` to reverse the latest undoable operation. In `quickthorn-tui`, press `p`
to review, `y` to confirm, and `r` to reach the list of set-aside folders. Press
`Enter` on a receipt to restore it. Press `o` for Jobs history and `u` for the
latest available Undo.

From the CLI, add one unified allocate location with auto-configured tools,
create a scratch folder, and inspect the report. Replace `S:\managed` with your
own folder on this machine.

```powershell
quickthorn-cli managed config add-location main --path 'S:\managed' --mode allocate --kinds all --auto-configure-tools --dry-run --json
quickthorn-cli managed config add-location main --path 'S:\managed' --mode allocate --kinds all --auto-configure-tools
quickthorn-cli managed new scratch --why 'Parser repro'
quickthorn-cli managed report --root main --json
```

Unified roots organize allocations into per-kind subfolders (`tmp/`, `scratch/`,
`cache/`, `evidence/`, `worktree/`) inside the root (`layout = by-kind`), while
single-kind legacy roots remain flat (`layout = flat`). Use `observe` to report
on an existing location, or `allocate` to allow `managed new`. Pass `--root ID`
to `new` when more than one location can create folders. The report lists
direct child folders (or direct children inside each kind subfolder for
`by-kind` roots). A pending size means the bounded scan could not finish. An
unclassified folder has no lease or keep date.

Use `managed adopt PATH --kind scratch` to write a folder note deliberately.
If an existing note is invalid or unreadable, use `managed adopt PATH --kind scratch
--replace --dry-run --json` to preview a fresh note. The preview shows
`replacesInvalidLease: true`. Drop `--dry-run` to save it. A fresh note starts
a new keep period and discards fields from the old note. A note that is a link
must be moved aside before adoption.
`managed pin PATH` keeps a folder protected and `managed unpin PATH` releases
the user pin. A `.keep` file and a producer pin are shown separately in the
report.

#### Review and apply cleanup

Use `managed plan` to preview cleanup. It shows which folders Quickthorn could set
aside, which it would keep, and which it can only report on. Each folder comes
with reasons. Pass `--root ID` to check one managed location, or omit it to
check all active locations. `--out FILE` saves a plan outside the managed
folders. The plan expires after an hour. `--json` prints the plan as JSON.
The preview leaves your managed folders untouched.

Run these commands from outside the managed location. Review the saved plan
before applying it.

```powershell
quickthorn-cli managed plan --root scratch --out .\cleanup-plan.json --json
quickthorn-cli managed apply .\cleanup-plan.json --json
```

Apply checks the saved plan and rechecks every folder before moving it. Save
a new plan if it expires, the file changes, or the managed settings change.
Apply skips folders that are busy, pinned, linked, or no longer safe to move
and reports the reason. On Linux and macOS, open-file detection is best effort
and uses signals such as a process working in the folder or recent changes.

Folders that pass go into `.quickthorn-quarantine` inside the same managed location.
The apply report gives each move's job ID, destination, and receipt path. The
move frees zero bytes. To undo the latest eligible completed queue operation,
pass the reported queue directory to `quickthorn-cli undo --queue QUEUE_PATH`.

#### Restore or purge

To restore a specific folder, pass its receipt to
`quickthorn-cli managed restore RECEIPT_PATH --json`. Quickthorn moves the folder back to
its original path. If that path is occupied, Quickthorn names it and leaves the
folder in quarantine.

Before purging from a managed location, set how many days its folders should
stay in quarantine. The default `unset` disables purge for that location.
`0` lets newly quarantined folders qualify immediately.

```powershell
quickthorn-cli managed config set root.scratch.quarantine_days 7 --dry-run --json
quickthorn-cli managed config set root.scratch.quarantine_days 7
quickthorn-cli managed purge --root scratch --json
```

Purge previews eligible folders by default. After reviewing the preview, add
`--yes` for permanent deletion or `--trash` to send eligible folders to the
system trash. The flags are mutually exclusive. `eligibleBytes` counts the
logical sizes of regular files in eligible folders. `freedBytes` counts the
logical sizes of the files permanently removed. Changes in free disk space
can differ for sparse files and hard links. Sending files to trash reports
zero bytes freed. Space can be reclaimed when the trash is emptied.

#### Recover an interrupted apply

`quickthorn-cli managed report --json` shows pending moves and any verified current
locations. Use `quickthorn-cli managed recover --root scratch --json` to reconcile
them, even after the plan expires. Quickthorn reports where each recovered folder
ended up and leaves unresolved records available for inspection. Apply,
restore, and confirmed purge also reconcile interrupted applies at startup.
A purge run leaves any folder it just recovered in quarantine for you to
review before a later purge.

All commands accept `--config-dir PATH` and `--json`. Settings changes, folder
creation, adoption and pins accept `--dry-run`. The two settings files are
[managed.toml](../crates/quickthorn-core/managed.toml.example) and
[managed.local.toml](../crates/quickthorn-core/managed.local.toml.example). Other tools
can write a [.quickthorn-lease.json file](schemas/quickthorn-lease-v1.schema.json) directly.
When it has no path, Quickthorn reports the note as unbound. When a recorded path
points elsewhere, Quickthorn reports a path mismatch.

#### Supervised runs and project rules

Wrap a single command in its own managed session with `managed exec` — Quickthorn
allocates a session folder, passes the managed environment without a shell,
cleans up only leftover children in that job object or process group when the
command exits, records `ended` and `exitCode` in `.quickthorn-lease.json`, and exits
with the command's exit code (leaving the session open with a warning if a child
escaped supervision):

```powershell
quickthorn-cli managed exec --kind tmp --repo . --producer cli --why 'Integration run' -- cargo test
```

Repositories inside configured managed roots can also commit a protection-only
`.quickthorn/managed.toml` to label folders with a `kind`, recommend `profiles`,
lengthen retention (up to `policy.max_retain_days`), or add `never_touch`
paths. Any unknown key, shorter retention, link, or path outside the project
rejects the whole file with diagnostics so user policy stays unchanged. See
[managed session setup](managed-session-setup.md) for the schema and agent hook
examples.

#### Scan and move existing folders

Use `managed scan` to find existing build caches, test output, and optional
scratch folders under one or more local directories. Scanning is bounded,
skips managed roots, `.git`, links, and `never_touch` names, and never moves
files.

```powershell
quickthorn-cli managed scan 'S:\Projects' --out .\intake-plan.json --json
quickthorn-cli managed intake .\intake-plan.json --dry-run --json
quickthorn-cli managed intake .\intake-plan.json --queue .\queue --json
# Undo the latest intake move:
quickthorn-cli undo --queue .\queue
```

Pass `--include-scratch` to also look for standalone scratch or temp folders.
For each candidate, Quickthorn recommends `move`, `move_and_link` (an NTFS directory
junction on Windows without admin rights, or a symlink on Unix, keeping the
original project path working), or `watch_in_place` (when the folder is on a
different volume from your managed location). Cross-volume moves are not forced
silently because they cannot be undone atomically. You can edit the saved JSON
plan before running `managed intake`; intake checks the plan digest, executes
confirmed relocations through `quickthorn-ops` with a `.quickthorn-lease.json` note, and
records them on the global Undo journal.

#### Start a tool session and shell hooks

When you add a unified root with `--auto-configure-tools` (or enable
**Auto-configure tools** in the wizard), Quickthorn maps any unset `sessions.root`,
`sessions.caches`, and `sessions.scratch` to that root, turns on
`sessions.auto_env`, and enables all bundled tool profiles (`cargo`, `sccache`,
`go`, `gradle`, `npm`, `pnpm`, `pip`, `uv`, `playwright`, plus advisory
detection for `jest` and `vitest`). With `sessions.auto_env = true`, terminals
launched from Quickthorn (`F9`) and Command Dock child processes automatically receive
the managed environment; Command Dock closes its session note on exit.

`--auto-configure-tools` then runs tool wiring (`--no-wiring` skips it): the
stable cache variables go to the user environment (`HKCU\Environment` on
Windows, `~/.config/environment.d/50-quickthorn-managed.conf` on Linux), each
installed shell gets the hook, and Claude Code gets a `SessionStart` hook. Check
and fix it at any time:

```powershell
quickthorn-cli managed wiring status --json
quickthorn-cli managed wiring repair --dry-run --json   # state now (previous) and after (state)
quickthorn-cli managed wiring repair --system-temp on   # opt-in TEMP/TMP
quickthorn-cli managed wiring remove                    # gives back previous values
```

Tests and scripts set `QUICKTHORN_WIRING_SANDBOX=<dir>` so wiring reads and writes
files under that folder (`user-env.json`, `home/...`) instead of the real user
environment, profiles and Claude settings. `managed env` run inside a Quickthorn
session (with `QUICKTHORN_SESSION_ID` and `QUICKTHORN_SESSION_DIR` set) returns that
session instead of creating a new folder.

To install one shell hook on its own (`powershell` is Windows PowerShell 5.1,
`pwsh` is PowerShell 7):

```powershell
quickthorn-cli managed shell-hook print --shell pwsh --json
quickthorn-cli managed shell-hook install --shell pwsh --dry-run --json
quickthorn-cli managed shell-hook install --shell pwsh --json
# Remove it later and restore the original profile file byte-for-byte:
quickthorn-cli managed shell-hook remove --shell pwsh --json
```

You can also wire sessions manually or per-profile:

```powershell
quickthorn-cli managed config set sessions.root main
quickthorn-cli managed config set sessions.caches main
quickthorn-cli managed profiles list --repo . --json
quickthorn-cli managed profiles enable cargo --dry-run --json
quickthorn-cli managed profiles enable cargo
quickthorn-cli managed env --repo . --shell json --dry-run
```

Drop `--dry-run` to create the session folder and write its lease.
`managed env` supplies temporary-folder variables and the variables for your
enabled profiles. Cargo gets a separate target path for each worktree. Pass
`--producer NAME` to identify the tool in reports, or `--pid PID` to identify
the calling process explicitly. `managed close SESSION_ID_OR_PATH` records the
end time, which you can see in `managed report --json`.

Use `managed profiles disable ID` to stop applying a profile to new sessions.
With `--repo`, profile listings show detection and advisory folder labels.
See the [shell and hook examples](managed-session-setup.md) for applying
the returned environment and defining a custom profile.

## 3. The workspace session — the actual file manager

`quickthorn-cli workspace --root <DIR>` opens **one real two-pane workspace** (both panes start at
`--root`) and reads newline-delimited directives from **stdin**. This exists because a workspace
is *stateful* — panes, tabs, cursor, selection and history persist across directives — which a
one-shot command cannot express.

`compare-dirs` replaces the selections in both panes with files unique to their
loaded, filtered listing or newer than a same-name file in the opposite pane.
Use `query selection left` and `query selection right` to read the marks.
`compare-dirs {"timestamp_tolerance_secs":2}` treats times within two seconds
as equal, which can help with FAT or NAS timestamps. The default is zero
seconds. `exec panel.compare_dirs` accepts the same optional argument object.

For recursive comparisons, `quickthorn-cli sync compare LEFT RIGHT --show different
--offset 100 --len 50 --json` returns up to 50 differences starting at the
101st match. Choose `all` (default), `different` or `issues`. The output includes
the filtered `total_rows` and whole-comparison `counts`. Each `SyncWindow`
returns at most 256 rows. Display filters and offsets leave the full plan
and its approval digest unchanged. Review that plan before applying.

There is no default 125,000-entry cutoff. Set `--entry-limit N` to stop
after a positive number of observed entries per side, including entries
hidden by a wildcard. An incomplete scan cannot authorize changes.

File handoffs use `query export left` (selection, otherwise cursor) and `query destination right`.
`query destination <pane>` alone captures the pane's current folder (`source_id`/`row` both `null`).
Add a row's exact name — `query destination right child` — to capture that row's identity too: the
directive looks it up by name in `pane`'s current window and fills in `source_id` and `row`
(`index`, `generation`, `entry_token`). A named row that is a real child directory becomes the
destination's *child directory* once resolved (by `file.copy`/`file.move {"destination":...}` or
`ImportFiles`); an ordinary file row or no row name both mean the pane folder itself. This is the
only way a script captures a destination row's identity — there is no other directive that answers
it in one call; reproducing it by hand means combining `query-api {"Workspace":null}` and
`query-api {"ListWindow":...}` yourself, the way `apps/quickthorn-cli/tests/drop_destination_args.rs`'s
`right_row()` helper does.
Pass the returned destination unchanged to `command {"ImportFiles":{"destination":...,"sources":["/absolute/file.txt"],"intent":"Copy","conflict":"Fail","error":"Stop"}}`.
`Move` starts only when submitted; both intents use the normal queue, conflict decisions, progress and supported undo. Sources are native absolute paths, never URLs or shell text. On Windows use JSON-escaped absolute drive paths.

Exports and imports accept at most 16,384 entries and an 8 MiB encoded UTF-8 payload; split larger batches. Names that cannot cross the text API exactly are refused. Native exports require an OS path for every entry; the text export above may return `os_path: null` for remote providers.
File imports scan storage on the queue's bounded workers, so a stalled source does not hold the workspace lock. Accepted requests survive restart even if planning was unfinished. Deferred imports introduced journal format 3; decision/exact-path records use format 6 (see [the core guide](core-guide.md#parked-questions-and-safe-answers)). Shared-parent transfer intents use format 7, preserving exact native child names without repeating every full source path. A durable version transition precedes new record shapes. Older Quickthorn binaries refuse upgraded queues instead of interpreting pending plans as completed empty jobs.
For rendered-row handoffs, use `query-api` with `ExportFiles` and the pane/tab plus `source_id` and `generation` from `ListWindow`, optional `fallback_index`, and explicit `require_native`. The source identity distinguishes replaced listings/searches even when their generation numbers match; legacy windows with no identity cannot authorize exports. Find-result exports use the hit's full path. Imports refuse a changed destination tab/path and do not target search-result overlays.

For held Trash/permanent-delete confirmations, `query-api "ChosenScope"` returns a bounded `ChosenScope` result. Send that scope unchanged as `capture` on the ordinary `exec file.trash` or `exec file.delete_permanent`, first unconfirmed to obtain core's exact target/reason, then with `confirmed:true`. Directory scopes bind pane/tab/source, listing generation/epoch and selection revision, with one cursor object token only when no marks are chosen. A fed-Find scope binds its search source and stable hit, never the underlying directory marks. Changed ownership returns a typed stale/generation refusal and queues nothing. Cancel and reopen to refresh; do not recreate old marks. Core still lists at most five confirmation paths and otherwise summarizes count/common folder. This captures request creation, not later physical filesystem path changes. Existing null/empty/confirmed-only callers that omit `capture` retain current-selection semantics; supplied null/malformed captures are refused. The terminal retains stale prompts locally and offers fixed y/n actions with scrollable full core text.

For rename over fed Find results, send that query's Find scope as `find_capture` with the new `name` to ordinary `exec file.rename`. It pins the original hit even if the Find cursor moves within that same live session, and renames it in its own parent. Closing results, cancelling/replacing the search or changing its owner refuses with no job. Directory captures are invalid for this field; ordinary captured Directory rename keeps its existing row/generation/source/token fields and resolves the native source under the same lock. Omitted `find_capture` retains historical name-only behavior: Find supplies the current full-path source but the destination remains the active tab directory. The TUI name dialog supplies captured ownership and retains stale drafts locally.

`query properties-route left` answers which Properties dialog the pane's chosen set would open, and why, without opening anything: `{"route":"System","reason":null,"paths":[…]}` when every entry has an OS path, the set fits the 32-item bound and the platform route answers, otherwise `{"route":"Fallback","reason":"System dialog unavailable for these files: …","paths":[]}`. The path list is all or nothing — a mixed set is never split, and no entry is dropped to make the system route apply. Asking has no side effect: it opens no window, reads no file contents and changes nothing on disk, so the same question answers the same way twice. The equivalent typed call is `query-api {"PropertiesRoute":{"source":SOURCE,"probe_support":true}}`. `probe_support` decides whether the answer includes a **native availability probe** (bounded at 5 s on Linux — two session-bus questions at 2 s each plus grace); `quickthorn-cli` sets it because a scripted session holds no UI lock, and the desktop leaves it `false` because that query is answered under its one workspace lock. It defaults to `false` for any client that omits it. Product-loop coverage lives in `openspec/changes/**/system-file-properties/scripts/e2e-system-file-properties.mjs`; the system-route case needs a session bus with an `org.freedesktop.FileManager1` implementation, while every fallback case is deterministic.

The desktop shell asks the same query, then hands the reported paths to its `show_system_properties` command, which calls the platform port on a blocking worker — off the workspace lock, so a file manager that takes seconds to answer cannot stall navigation. That handoff is fire-and-forget: success means the platform accepted the request, never that a window is on screen, and Quickthorn neither owns, tracks nor closes it. It does carry an activation token minted from Quickthorn's own window (an X11 startup-notification id stamped with the X server's clock, or a Wayland `xdg-activation-v1` token), which is what lets the desktop bring the dialog to the front instead of opening it behind Quickthorn; whether it finally focuses it, and where it puts it, stay the desktop's call. A token that cannot be minted is simply absent and the handoff still happens. A rejected handoff carries the platform's own reason into Quickthorn's bounded dialog, which is also how the desktop learns the route is missing at all.

Properties and Open With use `command {"PrepareFileTool":{"source":SOURCE,"purpose":"Properties"}}` (replace `SOURCE` with the captured `source_id`, `pane`, `tab`, `generation`, and `fallback_index`; use `null` for the current cursor). `purpose` can also be `"OpenWith"`. The returned `FileToolStarted` contains `request_id` and the captured item count. `wait-file-tool ID` waits up to 30 seconds and prints the first result page; `query-api {"FileTool":{"request_id":ID,"offset":256,"len":256}}` reads subsequent pages without waiting. Both commands use the shared core API. Replace `ID` with the returned number.

Metadata runs only on request, outside workspace/listing locks. Pages contain at most 256 rows; all retained results together stay within 8 MiB, including escaped names and error text. Each file has separate errors. `null` fields mean unavailable or not applicable; directory size is never calculated. Timestamps are Unix seconds (`created` is creation time, not Unix ctime). Unix permission bits and read-only attributes do not claim effective ACL access. Providers without native paths still report their available type, size and modified time.

For Open With, read the bounded installed application choices, then submit `command {"LaunchApplication":{"request_id":ID,"application":{"Executable":{"path":"/usr/bin/editor"}}}}`, or use `{"Installed":{"id":"ID_FROM_CHOICES"}}` as the application. Suggestions use filenames only. The executable is one path/name, never a shell command line; Windows requires an application `.exe` and refuses known shell/script launchers, while macOS also accepts an `.app` path. Launch arguments preserve exact native paths, and child standard streams are detached from the CLI protocol. `wait-file-tool ID` reports the launch handoff outcome; it does not wait for the application's lifetime.

`command {"CloseFileTool":{"request_id":ID}}` invalidates a request without waiting for native work. Selection changes and navigation never change its captured files. Only one native file-tool worker runs per workspace; cancellation does not release its slot until the actual call returns, and repeated launch of a completed request is refused. Open With requires native paths for the entire captured set and never downloads remote files. These additive API variants extend the schema snapshot; typed clients must regenerate their bindings, with no stored-settings or session-format change.

### Directive grammar

| Directive | Meaning |
| --- | --- |
| `exec <command-id>` | Run a registry command with no arguments |
| `exec <command-id> <json>` | Run a command with a JSON argument object |
| `command <JSON Command>` | Dispatch a typed shared API command, print its result, and settle queued work |
| `command-nowait <JSON Command>` | The same typed dispatch and errors, without settling background work; poll with `query-api` |
| `command-refused <JSON Command>` | Require typed dispatch to refuse; print `command-refused: <ApiError JSON>` and continue in the same workspace. Unexpected success fails the script. Normal `command` errors still abort. |
| `query-api <JSON Query>` | Issue an addressed shared API query and print `result: <json>` |
| `wait-file-tool <id>` | Poll a file-tool request for up to 30 seconds; print its first bounded page, and fail on a failed request or timeout |
| `query export <pane>` | Print `export: <json>` containing the coherent chosen set, exact names/VPaths and available native paths |
| `query destination <pane>[ <row-name>]` | Print `destination: <json>` with pane, tab and path for a later explicit import; naming a row also captures its `source_id`/`row` identity |
| `exec-nowait <command-id> [<json>]` | Run without waiting for listing completion (diagnostic scripts) |
| `exec-refused <command-id> [<json>]` | Run a command the script expects core to refuse: prints `refused: {"id":…,"error":…}` (the error names the typed kind) and continues, so a later query can prove the refusal changed nothing; an accepted command fails the script |
| `navigate <JSON-encoded VPathRepr string>` | Dispatch typed `Command::Navigate`; pass a parsed breadcrumb `target` back with JSON string encoding |
| `wait` | Wait for all open-tab listings to complete |
| `wait-usage` | Wait for space-usage scans in both panes to settle within one timeout |
| `wait-tree` | Wait for queued and running folder-tree loads to settle across the workspace |
| `query tree <shared\|left\|right\|tab:ID> [--offset N] [--len N]` | Print one `tree: <json>` window of visible nodes. The offset defaults to 0 and the length to 256, the maximum. Use `--len 0` for counts and view state only. See [Folder tree](#folder-tree). |
| `query window <pane>` | Print legacy `name\tsize` rows plus one `window: <json>` summary with exact `total`, `offset`, `row_count`, and `complete` fields from the same fresh result (and an optional `usage` object when a space-usage scan covers the folder). On a directory with a parent, the first line is the parent entry `..\t0\tparent` (third field `parent`). `total` counts content only; `row_count` counts the printed rows including that line. Window indices (`cursor.to`, `select.toggle_at`, …) are view indices where 0 is the parent entry |
| `query pane-chrome <left|right>` | Print one `pane-chrome: <json>` object with side/path/provider/sort/filter, typed breadcrumbs and `saved_folder` (saved, unavailable or null; no rows or total) |
| `query favorites-quick-menu <left|right>` | Capture the named pane/tab once and print its bounded cached `folder-quick-menu: <json>` without changing the active pane |
| `query project-places <left\|right>` | Read the named pane's cached project status, root, file, revision, entries and bounded diagnostics; performs no discovery or storage reads |
| `query folder-context [left\|right]` | Print `folder-context: <json>` with `source` and `other` pane/tab/route captures; the named pane is `source`, or the active pane when omitted |
| `query selection-summary <pane>` | Print one `selection-summary: <json>` object of bounded whole-selection counts (`selected_count`, `hidden_selected_count`, `known_bytes`, `unknown_size_count`, `revision`) — never names or ids |
| `query selection <pane>` | Print `selection: <name> <name> …` sorted, or `selection: (none)` |
| `query pending-cut <pane>` | Print the owned Cut offer's pending source names, or `pending-cut: (none)`; independent of marks |
| `query restore-previous <pane>` | Print whether `exec select.restore_previous` can restore the previous completed-Copy selection |
| `query reconciliation <pane>` | Print the last operation's bounded outcome, counts and cursor rule; poll `query window <pane>` first to reconcile newly completed work |
| `query cursor <pane>` | Print `cursor: <name>`, or `cursor: (none)` |
| `query path <pane>` | Print `path: <vpath>` for the pane's active tab |
| `query locations` | Print one `location: <json>` `LocationInfo` DTO per Location |
| `query network-catalogue <saved\|nearby> [--filter S] [--offset N] [--len N] [--generation G]` | Print `network-catalogue: <json>` — a bounded `CatalogueResult` window (default 64 rows, max 256, `--len 0` for count-only) or a `ReAnchor` on a stale `--generation` |
| `query discovery-status [--subscriber N]` | Print `discovery-status: <json>` — the authoritative `DiscoveryStatusSnapshot` (round, state, observation timestamps, `truncated`); naming `--subscriber` also drains that view's finished discovery round once |
| `query connections` | Print one non-secret `connection: <json>` `ConnectionInfo` DTO per saved connection |
| `query connection-record <id>` | Print the `connection: <json>` `ConnectionInfo` the stable record `id` addresses, or `connection: (none)` when nothing carries it — absence is data on this read, not a refusal |
| `query connection-attempt <attempt> [--generation G]` | Print `connection-attempt: <json>` — one attempt's typed stage while pending, or its separate connect/open/save/keychain/folder outcomes once settled — or `connection-attempt: (none)` for an id that is neither pending nor retained |
| `query connection-attempts [--offset N] [--len N] [--generation G]` | Print `connection-attempts: <json>` — a bounded `ConnectionAttemptsResult` window (default 64 terminal outcomes, max 128, `--len 0` count-only) or a `ReAnchor` on a stale `--generation` |
| `query connection-attempt-subscribe <attempt>` | Print `connection-attempt-subscribers: <json>` (`attempt`, `subscribers`) after joining one more anonymous observer; the 33rd subscriber is refused |
| `query hotlist [JSON offset/len/filter/expected_revision fields]` | Print one `hotlist: <json>` bounded `HotlistWindow`: stable ID/typed target/display path entries (a pair has `kind` and a `pair` with both sides and their `view` presets), revision, groups, total, offset and write availability. Default 50, maximum 200; `len:0` reads metadata only |
| `query place-availability [GROUP_ID]` | Print `place-availability: <json>`: for Add both panes, Open group as tabs (when `GROUP_ID` names a group) and Undo open, `{"state":"available"}` or `{"state":"unavailable","reasons":[...]}` (`pane_not_durable`, `group_empty`, `unknown_group`, `no_receipt`). Cache-only; see *Favorite places* below |
| `query folders [JSON text/source/offset/len/expected_revision fields]` | Print one `folders: <json>` cached `FolderSearchWindow` over favorites, project places, suggestions, session recents and tabs; sources `all`, `favorites`, `project`, `suggested`, `recent`, `open_tabs`. Default 50, maximum 200; query limit 1,024 UTF-8 bytes |
| `query-api <JSON Query>` | Print one typed `result: <json>` for the public API, including `Favorite`, `FolderContext`, `FolderOpen`, `FolderCompletion` and `FolderFavoriteDraft` |
| `query saved-searches` | Print one `saved-searches: <json>` `SavedSearchInfo` (`name`, `scope`) per saved find search, in saved order (nothing when there are none); a malformed / newer / unreadable file fails typed (`SavedSearchSyntax` / `SavedSearchUnsupportedVersion` / `SavedSearchIo`) |
| `query recent-searches` | Print one `recent-searches: <json>` `RecentSearchList` — `recording` (the `find.record_recent_searches` setting), `entries` (at most 10 complete `find.start` argument objects, newest first) and `record_error` (why the last recording failed, while recording); a malformed / newer / unreadable history file fails typed (`SavedSearchSyntax` / `SavedSearchUnsupportedVersion` / `SavedSearchIo`) |
| `query recent-search <index>` | Load one recent entry (`0` = newest) as a draft: print one `recent-search: <json>` `RecentSearchDraft` — `index`, `criteria` and one `available`/`unavailable` state per custom root. Starts nothing, reorders nothing; an index past the end fails `UnknownRecentSearch` |
| `query saved-search <JSON name>` | Load one saved search (name as a JSON string, e.g. `"My search"`; trimmed, case-insensitive): print one `saved-search: <json>` `SavedSearchDraft` — `name`, `criteria` (a complete `find.start` argument object) and one `available`/`unavailable` state per custom root. Starts nothing and leaves the active search and its results alone; an unknown name fails `UnknownSavedSearch` |
| `query find` | Print the active find-session hit window (full VPath per line); errors if no session |
| `query find-skipped [--session N] [--offset N] [--len N]` | Print one `find-skipped: <json>` `FindSkippedPage` — the active find session's skipped entries in walk order, each with its typed `reason` (and provider `failure`), plus `total` / `retained` / `more_not_retained`; ≤ 200 per page, ≤ 10 000 retained |
| `query find-preview --session S --hit H` | Print one `find-preview: <json>` `FindPreview` — hit `H` of session `S`: its path, `changed` (size/mtime differ from the search), and `content`: `text` (at most 7 lines around the first content match within the first 256 KiB, with `match_line`, byte spans, `scanned_bytes`, `scan_complete`), `unsupported` (folder / binary / image / document) or `unreadable` (typed failure). Reads only that file; a replaced session is `StaleFindSession`, an unknown id `FindHitOutOfRange` |
| `query find-results [--session N] [--view G] [--offset N] [--len N]` | Print one `find-results: <json>` `FindResultsPage` — a page (default 50, at most 500 rows) of the find session's refined view: every collected hit filtered and sorted in core by `exec find.refine`, each with its stable `hit` id (its discovery number), plus `filtered` / `collected` counts, `view_generation`, the result `cursor` (`hit` + `position`) and `complete`. Nothing is walked or read again. `--view` pins a view generation: answered from that snapshot until a refine or a live read moves the view on, then refused with `StaleFindView`; `--session` refuses a replaced search with `StaleFindSession` |
| `query find-status [--session N]` | Print one `find-status: <json>` `FindStatus` — session id, hit/scanned counts, `progress.elapsed_ms` (fixed at settlement), optional `progress.content` (`processed`, `discovered`, `discovery_complete`), phase, typed `outcome` (`running`/`stopped`/`exhausted`/`failed`), failure and the submitted criteria; never hit rows. `--session` names the session you are tracking: a replaced one fails with `StaleFindSession`; no session fails like `query find` |
| `query view` | Print the active viewer window (text / hex / image meta); uses `view.goto` offset (default 0), length 50; text windows end with a `indexed_lines=… exhausted=… first_byte=…` meta line; errors if no session |
| `query quick-view` | Print the quick-view preview window (same shapes as `query view`); errors if quick view is off or has no file preview |
| `query tab-history` | Print the active tab's back/forward stacks (`back: <path>` / `forward: <path>` per entry, or empty) |
| `query session` | Print the workspace session snapshot (active side, a `session: quick_view=` enablement line, per-pane tabs/paths/cursor/selection/history) |
| `flush-session` | Write the `--session-store` file immediately (`Command::SessionFlush`) |

For F2 quick access, send these lines to `quickthorn-cli workspace --root DIR` on
stdin (they are directives, not one-shot subcommands):

```text
query favorites-quick-menu left
query pane-chrome left
```

The first prints `folder-quick-menu: <json>` from the captured pane/tab's cached
model: up to 12 deduped favorites in saved group order, a separate Project section of up to 12 rows when available, a complete
assigned digit-to-ID slot map and omitted counts. It does
not activate that pane, list a provider or connect to a remote. More opens the
full picker with Favorites and an empty query in the frontends. The second exposes
`saved_folder` for the current typed folder (saved, unavailable or null).
`hotlist.quick_menu` has no default binding; Ctrl+D remains the full picker.
The Project section's More action opens the full picker filtered to Project.

`query folders` with `"outline":true` returns the list both pickers draw: every
group heading with its count and position, the folders and pairs of this page, and
which row to highlight first. `offset` and `len` then count headings too.
`hotlist.fold_groups` folds groups by ID, or all of them:

```text
query folders {"source":"favorites","text":"","outline":true,"len":50}
exec hotlist.fold_groups {"folded":true,"group_ids":["GROUP_ID"]}
exec hotlist.fold_groups {"folded":false,"all":true}
```

The first prints `folders: <json>`. Without `outline`, and with `"source":"all"`,
the query answers as it did before; `all` is for scripts and the pickers do not
show it. Folded groups are kept [next to the favorites file](favorites-store.md#folded-groups).

Queue observation uses that same `query-api` / `command` grammar — no new stdin
verb and no new `quickthorn-cli` subcommand. Against a live in-process job:

```text
query-api {"QueueSummary"}
query-api {"QueueWindow":{"view":"Active","offset":0,"len":10}}
query-api {"QueueWindow":{"view":"History","offset":0,"len":10}}
query-api {"TransferDetail":{"job":1}}
query-api {"FileOutcomeWindow":{"job":1,"offset":0,"len":10}}
command {"AcknowledgeIssues":{"job":1,"version":0}}
```

`QueueWindow` / `FileOutcomeWindow` `len` is required and capped at 128;
`len: 0` is a count-only read; `len: 200` is refused with `WindowLenExceeded`.
`AcknowledgeIssues` is session-scoped and versioned: it records the issue
version actually displayed, does not clear failures or history, and does not
resolve a conflict. Existing `Jobs` / `Job` / `JobErrors` queries and
pause / resume / cancel / conflict / recovery / Undo commands remain.

A History window takes an optional `filter`. Core filters before paging, so
`total` is the number of matching jobs and `offset` indexes that filtered list:

```text
query-api {"QueueWindow":{"view":"History","offset":0,"len":10,"filter":{"status":"Problems","kinds":["copy","move"],"path":"lisbon"}}}
```

Every field of `filter` is optional, and an empty `kinds` list matches every
kind. `status` is `Problems`, `Completed` or `Cancelled`; `kinds` uses the
`queue history --type` names (`copy`, `delete-and-trash`, …); `path` is the
case-insensitive substring described for `queue history` above. Without a
filter the reply is the same as before. The Active view ignores the filter. A
History reply also carries `counts` (`problems`, `completed`, `cancelled`):
matching jobs per status group under the current `kinds` and `path`, so a
frontend can label its status buttons from one reply. Each `JobInfo` row may
add `kind`, `source` (`path` and `count`), `destination`, `retry_of`,
`retried_as` and `retry` (`Available` with `covered` and `total`, or
`Unavailable` with a `reason`). Older consumers can ignore all of them.

To act on a History row, send `command {"RetryFailed":{"job":7,"dry_run":false}}`
(reply `RetryFailed`: `Submitted`, `DryRun` or `Refused`) or
`command {"RevealJobPath":{"job":7,"which":"source"}}` (reply `Revealed` with
`folder`, `item` and `missing`). These are the same operations as
`queue.retry_failed` and `queue.reveal` below and the CLI's `queue retry` and
`queue reveal`.

Transfer destination preflight uses the existing headless `query-api` grammar:

```text
query-api {"PrepareTransfer":{"operation":"Copy"}}
query-api {"ValidateTransfer":{"capture":1,"destination":"/out/new-name"}}
query-api {"ReleaseTransfer":{"capture":1}}
```

Use the returned capture number, rather than the example `1`; `Move` is also
supported. Preparation captures the active chosen set and the inactive pane's
directory. Its bounded summary includes the operation, item count and
`total_bytes` (`null` means Unknown, including directories and symlinks).
These queries submit no job and perform no writes. Confirm through
`command-nowait {"ConfirmTransfer":{"capture":1,"destination":"/out/new-name","interpretation":"ExactPath"}}`
only after reviewing the returned validation, substituting the actual capture,
destination and interpretation. A refusal returns no job.

A matching successful validation with scoped shared-folder proof is retained for confirmation, fenced by the
capture, destination, alias and current choice/routing. Ordinary listing
refreshes do not invalidate surviving chosen identities. Request encoding is
prepared off-lock without changing the queue; confirmation durably records the
accepted intent before returning its job id. Storage scanning and plan
journaling then run in the job's Preparing phase.
Recorded sources and other paths without that proof retain fresh confirmation checks.

### Folder tree

Use `shared` for the shared tree, `left` or `right` for a per-pane tree, and
`tab:ID` for an in-pane tree, using the tab ID from `query-api "Workspace"`.
`wait-tree` waits for queued and running tree reads. Query the tree afterward to
see each node's state. The JSON window includes `total`, `generation`,
`cursor_index` and `pending_loads` along with the rows. A metadata-only query
(`--len 0`) gives you the cursor index to use as an offset in a follow-up read.
The typed `FolderTree` query returns the same window. On `FolderTreeChanged`,
read a fresh window for the event's view.

Start in a scratch directory with one visible subfolder named `child`. This
example saves the shared layout in a scratch settings file.

```bash
quickthorn-cli workspace --root . --settings-store tree-settings.toml --no-auto-reconnect
```

Send these directives to the same session and close stdin when done.

```text
command {"SetFolderTreeLayout":{"layout":"shared"}}
wait-tree
exec tree.expand {"view":"shared"}
wait-tree
query tree shared --offset 0 --len 1
query tree shared --len 0
exec tree.cursor {"view":"shared","move":"down"}
exec tree.open {"view":"shared","target":"other"}
query path right
```

The first query returns the root row. The second returns no rows and has
`pending_loads: 0`. After the cursor moves down from the followed folder,
`query path right` prints the path to `child`. Node actions can also take a
`path` from a tree row or its opaque ID in the `node` argument. When you
omit both, they use the addressed view's cursor.

See the [user guide](user-guide.md#folder-tree) for keyboard controls, refresh
behavior and platform limits.

### Durable folder suggestions

Suggestions are opt-in: the measurement gate failed, so their compiled default
is `false`. The selected half-life is **H = 7 days**; there is no default-on
follow-up. They also require `navigation.record_recent_folders = true`. See the
[privacy guide](user-guide.md#suggested-folders) and
gate evidence.

Grammar (square brackets mean optional arguments):

```text
quickthorn-cli suggestions list [--store PATH] [--settings-store PATH] [--offset N] [--len N] [--today YYYY-MM-DD]
quickthorn-cli suggestions forget <PATH> [--exclude] [--store PATH] [--settings-store PATH]
quickthorn-cli suggestions clear [--store PATH] [--settings-store PATH]
quickthorn-cli suggestions evaluate [--scenarios builtin|DIR] [--trace FILE] [--half-life D] [--json]
quickthorn-cli settings [--store PATH] [--suggestions-store PATH] set <FIELD> <VALUE>
quickthorn-cli workspace <ROOT> [--settings-store PATH] [--suggestions-store PATH] [--today YYYY-MM-DD]
```

`--today` is available only in `dev-fixtures` builds. Examples:

```sh
quickthorn-cli settings --store settings.toml --suggestions-store folder-suggestions.toml set navigation.folder_suggestions true
quickthorn-cli suggestions list --store folder-suggestions.toml --settings-store settings.toml --offset 0 --len 50
quickthorn-cli suggestions forget /absolute/folder --exclude --store folder-suggestions.toml --settings-store settings.toml
quickthorn-cli suggestions clear --store folder-suggestions.toml --settings-store settings.toml
quickthorn-cli suggestions evaluate --scenarios builtin --half-life 7 --json
```

`list` prints one JSON line per ranked suggestion (`type: "suggestion"`, `path`,
typed `target`, decimal `visits`, `last_visit`, and decimal `score`), followed by
exactly one `type: "status"` line with `enabled`, `record_count`, `epoch`, `more`,
and the typed `status` diagnostic. `enabled` reflects the effective setting;
the diagnostic separately reports an inactive newer or unbackable store.
Pages default to 50 records and reject lengths above 200 with `WindowLenExceeded`.
Forget and Clear print their shared typed command outcome. Failures exit 1 with
the typed reason, including `SuggestionsLockBusy`, `SuggestionsInvalidPath`, and
`SuggestionsExclusionLimit`. Paths are absolute local OS paths; Forget also
accepts folders that no longer exist. `--exclude` saves a Never suggest pattern.

`list`, `forget` and `clear` accept `--settings-store`; omission uses the same platform
`settings.toml` as `settings --store` does when its flag is omitted. Suggestion
paths resolve in this order: an explicit `--store` / `--suggestions-store`,
`QUICKTHORN_FOLDER_SUGGESTIONS_FILE` (a complete file path), then
`data_dir()/folder-suggestions.toml`. **`settings set` applies deletion and purge
to that default path even without `--suggestions-store`.** Disabling either
suggestions or recent folders deletes learned data, its corrupt backup, and its
temporary siblings; re-enabling starts empty. Accepted exclusions are purged
retroactively. Saved exclusions are reapplied on every attachment, hiding matches
and retrying a failed purge on the next write, including after a process restart.
Settings output includes `SuggestionSettingsUpdated`, with a
pending purge or remaining deletion paths when the side effect cannot finish.

`evaluate` reads a directory of scenario JSONL files (`--scenarios DIR`), the
seeded built-in corpus (`--scenarios builtin`, requires `dev-fixtures`), or a
private local trace (`--trace FILE`). With only `--trace`, it evaluates only the
trace; with neither input flag it uses the built-in corpus. To inspect a trace:

```sh
quickthorn-cli suggestions evaluate --trace /private/suggestions-trace.jsonl --half-life 7 --json
```

`--half-life D` takes a positive whole number of days and defaults to the
registered value, 7. `--json` emits aggregate JSON; without it the report is
human-readable. Neither report includes folder paths. Verdicts, including
`fail` and an insufficient trace, exit zero; invalid input and I/O failures exit
non-zero. A trace needs 14 distinct days and 300 qualifying jump tasks for a
conclusive trace verdict. A passing trace cannot overturn this change's scripted
failure. `evaluate` accepts no store flags and does not modify learned folders.

`workspace --suggestions-store PATH` attaches the same core store, settings-backed
probe, privacy roots, and opt-in `QUICKTHORN_SUGGESTIONS_TRACE` path as other frontends.
If the initial load fails because of a busy lock or I/O error, the workspace
prints the typed reason and store path and continues browsing. Suggestions stay
inactive (`NotAttached`) for that process, without recording or writing; the next
start retries attachment. Desktop and TUI use the same core startup helper.
The drive snapshot is hydrated at open; visits and queries use cached data.
`query folder-suggestions [offset] [len]` prints a `folder-suggestions: <json>`
observation. EOF and `quit` explicitly flush pending visits. Dev-fixture builds
also accept `workspace --today YYYY-MM-DD` and `suggestions list --today YYYY-MM-DD`
to control UTC dates; production builds without `dev-fixtures` reject that flag.

Suggestion store flags are complete file paths: `suggestions list|forget|clear`
use `--store`; `settings` and `workspace` use `--suggestions-store`. Relative paths
resolve from the process working directory. Choose the same store when changing
settings as when browsing, so deletion and exclusion purges affect that store.

#### Suggestion environment variables

These variables are read by the CLI, desktop and TUI. The
[desktop example](../apps/quickthorn-desktop/.env.example) and
[terminal example](../apps/quickthorn-tui/.env.example) document the same contract.

| Variable | Default | Meaning |
| --- | --- | --- |
| `QUICKTHORN_FOLDER_SUGGESTIONS_FILE` | `<data-dir>/folder-suggestions.toml` | Non-empty value replaces the complete file path; explicit CLI store flags take precedence. Relative paths use the process working directory. A missing file starts empty. Disabling suggestions deletes this exact file, its `.corrupt.toml` backup and temporary siblings, never directories |
| `QUICKTHORN_SUGGESTIONS_TRACE` | unset (off) | Opt-in local JSONL trace path, read once at startup. Records eligible visits only while suggestions are enabled; stops at 200,000 lines or 64 MiB. **Contains folder paths: never commit or share.** Unset to stop tracing; delete the separate trace file yourself when finished |

### Favorites import and export

The one-shot grammar is below (uppercase words are metavariables, not a script).
`tc` aliases `total-commander`; `dc` aliases `double-commander`. `FILE` is required
for file sources and omitted for Explorer. Explorer enumerates Quick Access only
on an explicit request, on Windows, and starts with nothing selected. See
[all source and privacy limits](user-guide.md#favorites-import-and-export).

```text
quickthorn-cli hotlist import --from total-commander|tc|double-commander|dc|explorer|gtk|quickthorn [FILE]
  [--encoding auto|utf-8|utf-16le|windows-1252|codepage:N]
  [--set-var NAME=VALUE]… [--select IDS | --select-all] [--exclude IDS]
  [--dry-run] [--expect-digest DIGEST] [--expect-revision REVISION]
  [--store PATH] [--connections-store PATH]
quickthorn-cli hotlist export --format quickthorn|gtk FILE [--overwrite]
  [--store PATH] [--connections-store PATH]
```

`--store` defaults to `QUICKTHORN_HOTLIST_FILE`, then `data_dir()/hotlist.toml`;
`--connections-store` defaults to the connections store. Always pass both for
isolated runs. Import emits one `import-summary:` JSON record and one
`import-candidate:` record per candidate; successful apply adds `import-applied:`
with created IDs, revision and a process-local Undo token. Export emits `export:`
with `written` and `dropped` counts. Typed failures exit nonzero and print
`interchange-error:` JSON, including `digest_conflict`, `revision_conflict`,
`nothing_selected`, `encoding`, `destination_exists` and `forbidden_destination`.
No raw rejected input or credentials are included in those error records.

`IDS` is a comma-separated list of candidate IDs from that preview. Omitting
selection uses preview defaults; an explicit empty `--select` value selects none.
`--select-all` selects only selectable rows, and `--exclude` removes IDs last.
Selection never makes an unsupported or already-saved row eligible. Candidate
source order wins over the order of supplied IDs. Dry run makes no store,
backup or lock writes. Without `--dry-run`, preview and apply happen in the same
process. Supply both expected values to bind apply to the earlier dry run;
source-byte or favorites-revision changes refuse instead of applying stale data.
The preview also binds the connection revision and options. Foreign files are
limited to 8 MiB, portable Quickthorn files to 16 MiB and a source to 10,000 candidates;
lines/attribute values allow 64 KiB and XML/menu nesting 32 levels. At most 32
explicit variable overrides are accepted, with 4 KiB per value. Bounds refuse
with typed limit errors rather than truncating the source.

This PowerShell example runs from the repository root with the prebuilt native
`target/debug/quickthorn-cli.exe` on PATH. It generates a small TC fixture, not an
application capture, under a fresh private temporary directory. All stores and
exports stay there. It retains the files for inspection. `QUICKTHORN_F9_DYNAMIC` is
arbitrary example environment data, not a Quickthorn setting.

<!-- favorites-interchange-example -->
```powershell
$demo = Join-Path $env:TEMP ('quickthorn-import-guide-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$demo/fixed/left", "$demo/fixed/right", "$demo/fixed/folder", "$demo/dynamic/logs", "$demo/stores" | Out-Null
$env:QUICKTHORN_F9_DYNAMIC = "$demo/dynamic"
$tcFile = "$demo/wincmd.ini"
@'
[DirMenu]
menu1=-Work
menu2=-Daily
menu3=&3 Logs
cmd3=cd %QUICKTHORN_F9_DYNAMIC%/logs
menu4=--
menu5=Pair
cmd5=cd %COMMANDER_PATH%/left
path5=%COMMANDER_PATH%/right
menu6=Fixed
cmd6=cd %COMMANDER_PATH%/folder
menu7=Leave out
cmd7=cd %COMMANDER_PATH%/omit
menu8=Command
cmd8=cm_SearchFor
menu9=--
'@ | Set-Content -Encoding UTF8 -LiteralPath $tcFile
$stores = @('--store', "$demo/stores/hotlist.toml", '--connections-store', "$demo/stores/connections.toml")
$preview = quickthorn-cli hotlist import --from tc $tcFile --dry-run --set-var "COMMANDER_PATH=$demo/fixed" @stores
$preview
$summary = ($preview | Where-Object { $_.StartsWith('import-summary: ') }).Substring(16) | ConvertFrom-Json
$rows = $preview | Where-Object { $_.StartsWith('import-candidate: ') } | ForEach-Object { $_.Substring(18) | ConvertFrom-Json }
$excluded = ($rows | Where-Object label -eq 'Leave out').id
quickthorn-cli hotlist import --from tc $tcFile --select-all --exclude $excluded --set-var "COMMANDER_PATH=$demo/fixed" --expect-digest $summary.digest --expect-revision $summary.store_revision @stores
quickthorn-cli hotlist export --format quickthorn "$demo/favorites.toml" @stores
quickthorn-cli hotlist export --format gtk "$demo/bookmarks" @stores
```
<!-- /favorites-interchange-example -->

The preview has four New rows and one Skipped command. Apply saves exactly
`Daily › 3 Logs`, `Pair` and `Fixed`, in group Work; Leave out is absent. The
first keeps `{env:QUICKTHORN_F9_DYNAMIC}/logs` dynamic with quick-key slot 3. The pair's
two sides and Fixed are literal paths from the explicit override, still fixed
after restart with `COMMANDER_PATH` unset. Portable output contains all three
records without their machine IDs. GTK writes only Fixed, reporting one dropped
group, quick key, pair and Dynamic target. It does not resolve Dynamic targets
or flatten pairs. Existing exports refuse without `--overwrite`; store files
and their backups refuse even with it. Actual stdout, exits, durable bytes and
same-session Undo/conflict examples are recorded in the
executable documentation evidence.

For a persistent `quickthorn-cli workspace`, use `--hotlist-store PATH`, plus isolated
session/settings/connections/suggestions/searches stores and queue as usual.
These directive shapes use metavariables `P` (returned preview ID), `R` (returned
store revision), `C` (candidate ID) and `T` (Undo token); they are protocol grammar:

| Directive | Result / use |
| --- | --- |
| `exec hotlist.import.preview {"source":"total_commander","path":FILE,"options":{"encoding":"auto","variables":{}}}` | `favorites-import-started:`; source names here use `total_commander` / `double_commander` (not the one-shot hyphen spelling), or `explorer`, `gtk`, `quickthorn` |
| `query-api {"FavoritesImportPreview":{"preview":P,"offset":0,"len":50,"status":null}}` | `result: {"FavoritesImportPreview":…}`; poll until ready or failed, then page by offset; default 50, maximum 200, optional status filter |
| `query-api {"FavoritesImportConnectionMatches":{"preview":P,"candidate":C,"offset":0,"len":50}}` | Bounded `result:` IDs for ambiguous saved-connection matching; the candidate page carries only the count |
| `exec hotlist.import.apply {"preview":P,"expected_revision":R,"select":[C],"exclude":[]}` | `favorites-import-applied:`; omit `select` for defaults or use `select_all:true`; retain its `undo_token` and revision |
| `exec hotlist.import.cancel {"preview":P}` | `favorites-import-cancelled:`; discards retained preview work without applying |
| `exec hotlist.export {"format":"quickthorn","path":FILE,"overwrite":false}` | `favorites-exported:`; GTK uses `"format":"gtk"` |
| `exec hotlist.undo {"expected_revision":R,"mutation":{"kind":"undo","token":T}}` | `favorite-mutation:` restores the entire import in the same process; an external favorites edit causes a revision conflict |

Desktop **Undo import** uses the same receipt. One-shot process exit loses it;
starting another CLI or the TUI cannot recover that receipt. For an already-open
TUI, import externally against that same path with one-shot `--store`, then
**Ctrl+R** in **Manage Favorites**. Import/export wizard commands have no default
shortcut. This change's native evidence covers Windows 10 desktop/TUI and native
Windows CLI examples; it makes no Linux/macOS Quickthorn, Windows 11 or release-speed
claim.

Keep the import receipt's original revision for Undo. An external edit conflicts
with it without changing the intervening data; a later mutation in the same
workspace replaces the retained receipt, so the older token is unavailable.

### Dynamic favorite CLI loop

See [Dynamic favorites](user-guide.md#dynamic-favorites) for the token table,
platform lookup rules, bounds and rollback. `workspace input-add` and
`input-edit` prepare **entered** Dynamic text in core and print a
`favorite-input:` record with canonical targets and undefined-variable warnings
before the save. `input-edit` accepts an Edit mutation and preserves unchanged
canonical targets. `native_variables` defaults to `convert`; choose `literal`
to keep native spellings (template brace escapes still apply). Raw
`exec`/`command`/`query-api` use their typed API semantics; loaded canonical
templates are never reconverted. Explicit remote input strips one leading `/`;
canonical Add/Edit/store targets reject it.

This native Windows PowerShell loop uses a fresh temporary tree and isolated
stores. Build the fixture-enabled CLI first with
`cargo build -p quickthorn-cli --features dev-fixtures --jobs 2`, from the repository
root. The fixed **local** date is independent of `--today`, which controls UTC
days for suggestions. The witness file proves arrival in the resolved folder.

```powershell
$demoRoot = Join-Path $env:TEMP ('quickthorn-dynamic-guide-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$demoRoot/root/Reports/2040/02", "$demoRoot/stores" | Out-Null
Set-Content -Encoding UTF8 -LiteralPath "$demoRoot/root/Reports/2040/02/witness.txt" -Value 'resolved folder'
$env:QUICKTHORN_GUIDE_ROOT = "$demoRoot/root"
@'
input-add {"record":{"id":"guide-daily","name":"Daily reports","target":{"kind":"template","template":"%QUICKTHORN_GUIDE_ROOT%/Reports/{yyyy}/{mm}"}}}
exec hotlist.go {"id":"guide-daily","intent":"guide-open","generation":1}
query path left
query window left
query hotlist
quit
'@ | .\target\debug\quickthorn-cli.exe workspace --root "$demoRoot/root" `
  --fixed-local-date 2040-02-29 --no-auto-reconnect `
  --session-store "$demoRoot/stores/session.toml" `
  --settings-store "$demoRoot/stores/settings.toml" `
  --hotlist-store "$demoRoot/stores/hotlist.toml" `
  --connections-store "$demoRoot/stores/connections.toml" `
  --suggestions-store "$demoRoot/stores/suggestions.toml" `
  --saved-searches-store "$demoRoot/stores/searches.json"
```

Check that the canonical template is
`{env:QUICKTHORN_GUIDE_ROOT}/Reports/{yyyy}/{mm}`, the opened left path ends in
`Reports/2040/02`, and the listing contains `witness.txt`. The favorite must still
hold the template, and the file declares v4. The tree remains available for
inspection. `QUICKTHORN_GUIDE_ROOT` is arbitrary example variable data, not a Quickthorn
configuration option. On POSIX, use `$QUICKTHORN_GUIDE_ROOT`/`${QUICKTHORN_GUIDE_ROOT}` as
native input or the portable `{env:QUICKTHORN_GUIDE_ROOT}` directly, with appropriate
shell quoting.

For explicit preview, first obtain the **actual** capture with
`query folder-context left`, then supply that object as `context` in
`query dynamic-resolve <JSON DynamicResolveArgs>`. A saved source is
`{"kind":"favorite","id":"guide-daily"}`; a draft source carries its explicit
`template`/`remote_template` target. Choose a caller-owned `intent` and increasing
`generation`. Poll a pending result with
`query dynamic-status <JSON {intent,generation}>`. `{repo}`/`{newest:…}` require
`allow_filesystem:true`; without it they return typed needs-resolution and do no
provider work. Preview/pick does not navigate, create folders or connect remotely.
Send a displayed concrete `destination.target` as `expected` with `hotlist.go`
(or both saved sides in `expected_pair`). A changed target refuses navigation
and returns the new resolution for review and a deliberate retry.

Missing-folder creation first needs the retained missing result from activation.
`hotlist.create_missing_folder` takes that activation's `intent`, favorite `id`,
original `capture`, concrete `expected` and matching mode/side arguments; it
refuses an unconfirmed request without jobs. Explicit `confirmed:true` submits
sequential ordinary Mkdir jobs. `query creation-status <JSON {intent}>` reports
actual created segments/job IDs and final activation, and
`exec folders.cancel {"intent":"…"}` cancels the owned work. Queue/Undo retain
ordinary provider limits: Windows LocalProvider can create successfully while
reporting typed **UndoUnavailable**. No implicit rollback is promised.
`exec`/`command` settle background work; `exec-nowait`/`command-nowait` return
pending status. Group preparation uses its returned intent/generation with
`query group-status`; cancel addresses that same intent.

The existing executable regression loop covers preview expectations, changed
targets, missing creation/refusal, alias destinations, remote no-connect picks
and older-reader refusal:

```powershell
cargo test -p quickthorn-cli --features dev-fixtures --test integration dynamic_product_loop:: --jobs 2 -- --test-threads=2
```

Historical Linux evidence does not verify the final Windows source on Linux;
macOS has no execution evidence for this change. The platform table in the user
guide describes implementation rules, not a claim of native acceptance there.

### Project places

Shared places live in the nearest local `.quickthorn/places.toml`; see the
[authoring and safety rules](user-guide.md#project-places). These illustrative
commands check a file and discover the project from a folder in a checkout;
they are examples of input, not a captured transcript:

```bash
quickthorn-cli project-places check .quickthorn/places.toml
quickthorn-cli project-places check .quickthorn/places.toml --json
quickthorn-cli project-places list .
quickthorn-cli project-places list . --json
```

`list` performs fresh discovery using the same local-only, nearest-file rules
as the workspace, bypassing its session cache and `navigation.project_places`.
It reports status, project root, file, revision, entries and diagnostics;
entries include opaque identity, label, optional group, relative target and
absolute logical destination. With `--json`, output is one JSON record per
line. Exit is zero for `none`, `active`, `invalid` and `not_applicable`:
an invalid project is an observation, so inspect status and diagnostics.
An unresolved path or a nonfolder fails with a typed non-zero error. `check`
validates only the named file's schema and limits, without discovering a root
or checking that target folders exist; invalid input exits non-zero. Neither
command writes the project file, and both work with automatic discovery off.

Inside `quickthorn-cli workspace --root DIR`, these stdin directives inspect the
left pane and capture it without changing which pane is active:

```text
query project-places left
query folder-context left
```

The project observation is cached. Its status is `disabled`, `not_applicable`,
`pending`, `none`, `active`, `invalid` or `unavailable`; root and file are null
until known, and invalid files return no entries. A folder change, tab switch
or restore starts automatic discovery. Opening/searching the picker and these
queries perform no storage reads. `exec hotlist.project_reload` explicitly
refreshes both panes after edits.

The shared commands take these arguments. **The placeholders below are
schematic JSON values, not runnable directives.** Replace `OPEN_CONTEXT` with
the complete object from `query folder-context left`, `CAPTURED_PANE` with
that object's `source`, and `PROJECT_ID` with the entry's actual `id` from the
same pane's current project query. Never hard-code an opaque identity.

| Action | Workspace directive |
| --- | --- |
| Reload both panes | `exec hotlist.project_reload` (no arguments) |
| Show the shared file, even if invalid | `exec hotlist.project_show_file {"context":CAPTURED_PANE}` |
| Save an independent personal favorite | `exec hotlist.project_add_favorite {"context":CAPTURED_PANE,"id":PROJECT_ID}` |

To open a pure project result, `exec folders.open` takes its opaque ID in
`destination.project`, `OPEN_CONTEXT` in both `destination.context` and
`context`, a caller-generated `intent` string, and `mode` of `current`,
`new_tab`, `other` or `other_new_tab`. Do not also supply `favorite_id`,
`target` or `path`. A merged saved-favorite/project row keeps its favorite ID
and ordinary favorite activation instead. A stale capture or project identity,
missing target, or link below the root refuses without moving the panes.

Root and destination `VPathRepr` strings are display data and can be lossy for
native names. Do not reconstruct IDs or execution roots from them. Execution
uses the captured native cache and lossless typed target. Reload and query
again after project changes; the project revision is also an opaque string.
Show file navigates the captured pane to `.quickthorn` and focuses `places.toml` for
the existing F4 editor. Add to favorites saves the absolute logical target
with the project label initially, or reveals an existing same-target favorite
unchanged. No project command writes the shared file.

The three commands are in the Hotlist category with no default bindings.
Search *project places*, *favorites*, *bookmarks* or *hotlist* in Commands or
Keyboard Help; reuse the existing picker/palette entry points. Disabling
`navigation.project_places` clears the session cache and hides Project
results immediately. The setting persists through the normal typed settings
path and defaults to `true` when absent:

```bash
quickthorn-cli settings set navigation.project_places false
```

### Favorite places: pairs, presets, group tabs and Undo open

A favorite is a folder or a **pair** (a left folder plus a right folder, each
with an optional arrival view preset). Every place action runs through `exec`
on the shared dispatch, so the CLI drives exactly what the desktop and terminal
do. There is no default chord for any of them: Ctrl+Z stays file Undo and Ctrl+D
the favorites picker. Command search finds them by *favorites, bookmarks,
hotlist, pair, both panes* and *tabs*.

| Action | Command and arguments | Answer |
| ------ | --------------------- | ------ |
| Add both panes as a pair | `exec hotlist.add {"both_panes": <query folder-context>, "expected_revision": R}` | `favorite-mutation:` |
| Add a pair from explicit targets | `exec hotlist.add {"record": {"id":"","name":N,"kind":"pair","left":T,"right":T}, "expected_revision": R}` | `favorite-mutation:` |
| Edit a pair; set or clear a side's preset | `exec hotlist.edit {"expected_revision":R,"mutation":{"kind":"edit","record":…}}`; the preset is `view` inside that side's target, and omitting `view` clears it | `favorite-mutation:` |
| Open a pair | `exec hotlist.go {"id":ID}`; add `"pair_mode":"current_tabs"` and/or `"swap":true` | `pair-open:` |
| Pick one side only | `exec hotlist.go {"id":ID,"side":"left"\|"right"}` (opens nothing) | `folder-destination:` |
| Open a group as tabs | `exec hotlist.open_group {"group_id":G}`; `"accept_truncation":true` when it holds more than 16 folders | `group-open:` |
| Undo open | `exec hotlist.undo_open` | `undo-open:` |
| Can it run now? | `query place-availability [GROUP_ID]` | `place-availability:` |

`expected_revision` is the `revision` of `query hotlist {"len":0}`; a pair or a
preset is refused without it, and a stale one is `FavoriteConflict`. The
`both_panes` capture is the exact `folder-context` record (both panes' active
tab and route generation), so a pane that moved on since is `FolderTargetStale`
and nothing is saved. The left pane's folder becomes the pair's `left`
whichever pane invoked the command. A pane showing a catalogue (or a remote
folder with no single saved connection) has no durable folder target:
`query place-availability` lists it, and the Add is refused naming `left` or
`right`.

Both queries print whole records, never a bare path, but their pair shapes
differ:

- `query hotlist` entries (`HotlistEntry`, one per saved record in saved order)
  carry `"kind":"pair"` and a nested `pair` object holding both sides
  (`pair.left` and `pair.right`, each with `side`, `path`, `target`, `view`,
  `availability`). The entry's own `target` and `path` repeat the left side only
  so older readers still parse; treat a record with `kind` as a pair, never as
  its left folder.
- `query folders` keeps pairs out of `rows`. It returns a separate `pairs`
  collection (`FolderSearchPairRow`, with `pairs_total`) whose rows have direct
  `left` and `right` fields (same side shape), plus `id`, `name`, `alias`,
  `group` and `bindings`; `rows` lists single folders only.

Real output for a pair added with both panes (`query folders
{"source":"favorites"}` shows `"rows":[]` and the pair under `pairs`; an
ellipsis marks shortened output):

```text
query folders {"source":"favorites"}
folders: {"mode":"browse","generation":0,"path_input":false,"bindings":{"open":"Enter","new_tab":"Ctrl+Enter","other":"Alt+Enter","quick_key_modifier":"Alt","copy_here":"F5","move_here":"F6","pair_current_tabs":"F3","pair_swapped":"F4","add_both_panes":"F7","undo_open":"F8"},"revision":"folders:42a72acd472ceef5","store_revision":"1:82fd5e14cbc688ef","offset":0,"total":0,"rows":[],"diagnostic":null,"more":false,"text":"","source":"favorites","quick_keys":[],"pairs":[{"id":"c20101b7495bb09f6","name":"app + archive","alias":null,"group":null,"quick_key":null,"bindings":[],"left":{"side":"left","path":"/S/demo/projects/app","target":{"kind":"local","segments":[…]},"view":null,"availability":{"kind":"ready"}},"right":{"side":"right","path":"/S/demo/archive","target":{"kind":"local","segments":[…]},"view":null,"availability":{"kind":"ready"}}}],"pairs_total":1,"groups":[]}
```

The same pair under `query hotlist` is the `kind`/`pair` entry shown in the
transcript below. The label Add both panes gives a pair is `left + right`
folder names, shortened with an ellipsis (at most 256 bytes) when both are
long; the targets are never altered.

The answers list one outcome per pair side or group entry. `opened` and
`reused` name the tab; **`pending_connection` means a remote side was accepted
into the shared connection path and is not open yet**, never success; `failed`
and `stale` may name the tab that remains; `skipped` carries the repair.
`not_attempted` counts eligible group entries past the 16-tab limit.
`undo_available` says whether `exec hotlist.undo_open` has a receipt. `exec`
does not yet wait for pending remote sides to settle: poll
`query-api {"FolderOpen":{"intent":I}}` with the `pending_connection` outcome's
`intent` until its `status` leaves `pending` (`opened` or `failed`), and read
`query-api {"ConnectionAttempts":{"query":{}}}` for the attempt count (one per
saved connection per activation). A failed side keeps its tab in recovery at the
saved folder (`query-api {"RecoverySnapshot":{"window":{}}}`); signing in again
with `exec connections.attempt.begin {…,"pane":"right"}` reopens that folder in
the same tab.

In the terminal (`quickthorn-tui`) the same commands sit behind the Favorites picker
(Ctrl+D) and manager (command search: *Manage Favorites*). The picker keys below are the defaults of its
shared scoped bindings (rebind them like Copy here; the footer hint and the key
follow the effective binding), and each is a plain key, so none depends on a
modifier combination a terminal may not send:

| Where | Key | Action |
| ----- | --- | ------ |
| Picker, pair row | Enter / F3 / F4 (PgUp/PgDn page a detail taller than the screen) | Open in new tabs / in the current tabs / swapped (each side's target in full, wrapped, with its preset) |
| Picker | F2, or the picker's own shortcut again | Next view: Favorites, Recent, Open tabs, then Project and Suggested when there is something to show |
| Picker, in a group | Left / Right or Enter / Ctrl+Up, Ctrl+Down | Fold the group / unfold the folded heading / previous or next group. On a pair with a dynamic side, Left and Right choose the side |
| Picker, in a group | Ctrl+G, then y or n | Open group as tabs; a group over 16 folders asks first and `y` opens the first 16 |
| Picker | F7 / F8 | Add both panes as a pair / Undo open |
| Manager | F2 F3 F4 F5 F6 F7 (PgUp/PgDn page a long detail) | Side of a pair / Sort / Hidden files / Newest file / View filter (type, Enter keeps) / Swap sides; Ctrl+S saves the draft, F8 adds both panes |

A pair, group or Undo open result is named side by side (which pane, opened,
reused, waiting for the connection, failed or skipped). A clean result closes
the picker and leaves a status line with where Undo open lives (Ctrl+D, F8,
or *Undo Open* in command search); anything else keeps the picker, its query
and its selection open with one line per side or entry.

The transcript below is a real run of `quickthorn-cli workspace --root DIR
--hotlist-store FILE` on Windows (`/S/demo/...` is `S:\demo\...`; on Unix the
paths read like `/home/me/demo/...`). Add `--session-store`,
`--connections-store` and `--settings-store` to keep a scratch run out of your
profile. Folders: `projects/app`, `projects/docs`, `archive`, `inbox`,
`reading/{a,b,c}` and `big/n00` to `big/n16`. IDs are generated per store. An
ellipsis marks output shortened here.

```text
navigate "/S/demo/projects/app"
exec panel.switch
navigate "/S/demo/archive"
query folder-context
folder-context: {"source":{"pane":"right","tab":1,"route_generation":1},"other":{"pane":"left","tab":0,"route_generation":1}}

# Add both panes (revision read with: query hotlist {"len":0})
exec hotlist.add {"both_panes":{"source":{"pane":"right","tab":1,"route_generation":1},"other":{"pane":"left","tab":0,"route_generation":1}},"expected_revision":"0:d1fba762150c532c"}
favorite-mutation: {"revision":"1:5c5637460c94ba60","record_id":"ca6f4e373e1dff319","changed":true,"undo_token":"c814cf277110b2f74"}

# Add an explicit pair
exec hotlist.add {"record":{"id":"","name":"Docs and inbox","kind":"pair","left":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"projects"},{"kind":"text","value":"docs"}]},"right":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"inbox"}]}},"expected_revision":"1:5c5637460c94ba60"}
favorite-mutation: {"revision":"2:e86710571c6b8f7c","record_id":"c81c0c1eb55c29004","changed":true,"undo_token":"cb08442482b324180"}

# Set a preset on the left side (newest file under the cursor, sorted newest first)
exec hotlist.edit {"expected_revision":"2:e86710571c6b8f7c","mutation":{"kind":"edit","record":{"id":"ca6f4e373e1dff319","name":"app + archive","kind":"pair","left":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"projects"},{"kind":"text","value":"app"}],"view":{"sort":{"key":"mtime","direction":"desc"},"landing":"newest-file"}},"right":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"archive"}]}}}}
favorite-mutation: {"revision":"3:4961bf9ac9b487b9","record_id":"ca6f4e373e1dff319","changed":true,"undo_token":"ce882f6bb870cbf6b"}
query hotlist {"len":1}
hotlist: {"revision":"3:4961bf9ac9b487b9","offset":0,"total":2,"entries":[{"id":"ca6f4e373e1dff319","name":"app + archive","path":"/S/demo/projects/app","target":{"kind":"local","segments":[…]},"group_id":null,"alias":null,"quick_key":null,"bindings":[],"destination":null,"kind":"pair","pair":{"left":{"side":"left","path":"/S/demo/projects/app","target":{…},"view":{"sort":{"key":"mtime","direction":"desc"},"landing":"newest-file"},"availability":{"kind":"ready"}},"right":{"side":"right","path":"/S/demo/archive","target":{…},"view":null,"availability":{"kind":"ready"}}}}],"groups":[],"diagnostic":null,"mutations_available":true}

# Move both panes off the pair's folders first (a pane already showing a side's
# folder reuses that tab and reports `reused`), leaving the left pane active
navigate "/S/demo/inbox"
exec panel.switch
navigate "/S/demo/inbox"

# Open the pair in new tabs (each pane gains a tab at its side's folder)
exec hotlist.go {"id":"ca6f4e373e1dff319"}
pair-open: {"id":"ca6f4e373e1dff319","mode":"new_tabs","swapped":false,"left":{"pane":"left","outcome":{"kind":"opened","tab":2}},"right":{"pane":"right","outcome":{"kind":"opened","tab":3}},"undo_available":true}

# Open the other pair in the current tabs, swapped (its left folder goes to the right pane)
exec hotlist.go {"id":"c81c0c1eb55c29004","pair_mode":"current_tabs","swap":true}
pair-open: {"id":"c81c0c1eb55c29004","mode":"current_tabs","swapped":true,"left":{"pane":"right","outcome":{"kind":"opened","tab":3}},"right":{"pane":"left","outcome":{"kind":"opened","tab":2}},"undo_available":true}

# Pick one side without opening anything
exec hotlist.go {"id":"ca6f4e373e1dff319","side":"right"}
folder-destination: {"target":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"archive"}]},"path":"/S/demo/archive","source":"favorites"}

# Clear the preset: the same edit without `view`
exec hotlist.edit {"expected_revision":"3:4961bf9ac9b487b9","mutation":{"kind":"edit","record":{"id":"ca6f4e373e1dff319","name":"app + archive","kind":"pair","left":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"projects"},{"kind":"text","value":"app"}]},"right":{"kind":"local","segments":[{"kind":"text","value":"S"},{"kind":"text","value":"demo"},{"kind":"text","value":"archive"}]}}}}
favorite-mutation: {"revision":"4:e86710571c6b8f7c","record_id":"ca6f4e373e1dff319","changed":true,"undo_token":"c1cfa4f5de1ea62be"}

# A group (saved with hotlist.group_save, its folders added with group_id), opened in the left pane
exec hotlist.group_save {"expected_revision":"4:e86710571c6b8f7c","mutation":{"kind":"save_group","group":{"id":"","name":"Reading"}}}
favorite-mutation: {"revision":"5:12ab09acf5231754","record_id":null,"changed":true,"undo_token":"c4198db4881a66bb3"}
exec hotlist.open_group {"group_id":"c6f2d7229d8c746c1"}
group-open: {"group_id":"c6f2d7229d8c746c1","pane":"left","eligible":3,"entries":[{"id":"c6a143d1cc3019eaf","outcome":{"kind":"opened","tab":4}},{"id":"c256f1e7edc33cdfe","outcome":{"kind":"opened","tab":5}},{"id":"c76c1c033821b2196","outcome":{"kind":"opened","tab":6}}],"not_attempted":0,"skipped_pair_ids":[],"skipped_pairs":0,"undo_available":true}

# A group of 17 folders needs accept_truncation
query place-availability c1a49a98d3cc12b1c
place-availability: {"add_both_panes":{"state":"available"},"open_group":{"state":"available"},"undo_open":{"state":"available"}}
exec-refused hotlist.open_group {"group_id":"c1a49a98d3cc12b1c"}
refused: {"error":"GroupExceedsTabLimit { eligible: 17, limit: 16 } `c1a49a98d3cc12b1c`: Group `c1a49a98d3cc12b1c` has 17 folders to open; at most 16 open at once (hint: confirm opening the first entries only)","id":"hotlist.open_group"}
exec hotlist.open_group {"group_id":"c1a49a98d3cc12b1c","accept_truncation":true}
group-open: {"group_id":"c1a49a98d3cc12b1c","pane":"left","eligible":17,"entries":[{"id":"c3c7eeaf921c5c45b","outcome":{"kind":"opened","tab":7}},{"id":"c21f00cc49b721e0d","outcome":{"kind":"opened","tab":8}},…,{"id":"cf4de87c26ccc37af","outcome":{"kind":"opened","tab":22}}],"not_attempted":1,"skipped_pair_ids":[],"skipped_pairs":0,"undo_available":true}

# Undo open closes the 16 tabs the last activation created; the receipt is consumed
exec hotlist.undo_open
undo-open: {"tabs":[{"pane":"left","tab":7,"outcome":"closed"},{"pane":"left","tab":8,"outcome":"closed"},…,{"pane":"left","tab":22,"outcome":"closed"}],"reactivated":[4,3],"focus":"left"}
query place-availability
place-availability: {"add_both_panes":{"state":"available"},"undo_open":{"state":"unavailable","reasons":[{"kind":"no_receipt"}]}}
```

Availability reasons are typed: `pane_not_durable` (with the `pane`),
`group_empty` and `unknown_group` (with the `group_id`), and `no_receipt`. Add
both panes with the right pane on a catalogue (a fresh run, after
`exec locations.browse_network {"pane":"right"}`):

```text
query place-availability
place-availability: {"add_both_panes":{"state":"unavailable","reasons":[{"kind":"pane_not_durable","pane":"right"}]},"undo_open":{"state":"unavailable","reasons":[{"kind":"no_receipt"}]}}
exec-refused hotlist.add {"both_panes":{"source":{"pane":"left","tab":0,"route_generation":0},"other":{"pane":"right","tab":2,"route_generation":0}},"expected_revision":"0:d1fba762150c532c"}
refused: {"error":"FavoriteValidation { field: \"right\" } `right`: right: This pane has no durable folder target; open a folder (a remote one needs a saved connection) first (hint: correct the highlighted field)","id":"hotlist.add"}
query place-availability nope
place-availability: {"add_both_panes":{"state":"unavailable","reasons":[{"kind":"pane_not_durable","pane":"right"}]},"open_group":{"state":"unavailable","reasons":[{"kind":"unknown_group","group_id":"nope"}]},"undo_open":{"state":"unavailable","reasons":[{"kind":"no_receipt"}]}}
```

**Store version.** `--hotlist-store` stays a version 2 file until a pair or a
view preset is saved; that write makes it version 3 and, over an existing version
2 file, first copies its bytes to `hotlist.toml.v2.bak` (an existing backup is kept and the write goes
ahead; a failed backup writes nothing). Removing the last pair and the last
preset makes the next write version 2 again. An older Quickthorn refuses version 3:
remove every pair and preset first, or restore the backup and lose later edits.
Preset bounds (filter 1-256 bytes, `landing` exactly `newest-file`), the pair
shape and both downgrade paths are in
[Favorites storage](favorites-store.md#pairs-and-view-presets-version-3).

[`favorite_places_cli.rs`](../apps/quickthorn-cli/tests/favorite_places_cli.rs) asserts
the store file, the tab strips and the parsed records for every action above.
[`favorite_places.rs`](../apps/quickthorn-cli/tests/favorite_places.rs) is the local
product loop across fresh processes (store `version` header and v2 backup, the
preset's sort, filter, rows and newest-file cursor, current-tab history, swap,
group tabs, the 16-tab limit and Undo open), and
[`favorite_places_remote.rs`](../apps/quickthorn-cli/tests/favorite_places_remote.rs)
drives the remote sides against the loopback SFTP fixture (a side failing after
acceptance and its retry, a forgotten connection, one attempt per connection).

### Favorites as transfer destinations

Desktop and TUI offer favorites when an edited destination contains nonempty
plain text. The unchanged prefill and explicit paths have no suggestions. No
row is highlighted initially. Down then Enter, or a desktop pointer choice,
fills the exact directory text without submitting; a separate confirmation is
required. Literal Enter leaves input unchanged and uses the absolute-only
parser: bare `archive` and `report-v2.docx` are refused. Escape closes suggestions
first. Unavailable remotes carry a reason and never auto-connect.

An explicit `@alias` offers alias-name completion instead and shows the label,
resolved path and transfer interpretation. A bare alias always means Directory;
an alias sub-path follows ordinary Directory/Exact path rules. This field does
not complete child folders. Remote aliases require an already connected saved
connection. A changed alias refuses confirmation with no job, then requires
another deliberate confirmation of the new preview.

The Favorites picker also offers Copy selection here / Move selection here,
using the invoking pane even when inactive. Shared core metadata supplies the
actions and live scoped bindings (F5/F6 by default); visible menu actions remain
usable after rebinding. Cancel returns to the picker query and selected result;
confirm closes both dialogs and focuses the invoking pane. Outside the picker,
the ordinary global Copy/Move bindings apply. Keyboard Help already shows these
picker-scoped bindings. TUI consumes the same core store and ranking.

The following is the headless protocol used by
[`favorite_destinations.rs`](../apps/quickthorn-cli/tests/favorite_destinations.rs).
Run a live `quickthorn-cli workspace --root <source-directory> --queue <private-queue>
--hotlist-store <private-hotlist.toml>`. Use an existing saved favorite and files
matching `chosen-*`. Enter each directive separately and substitute values from
the preceding responses: the favorite ID, the left active tab, its window's
`source_id` and `generation`, and the resolved `editable_text`. The numeric IDs
and `/out/` below are illustrative, not fixed runtime values.

```text
query hotlist {"offset":0,"len":50}
query-api {"FolderSearch":{"query":{"mode":"destination","source":"favorites","generation":7,"text":"Archive","len":20}}}
query-api {"ResolveTransferDestination":{"query":{"input":{"kind":"favorite","id":"saved-id"},"context":null,"generation":7}}}
exec select.pattern {"pattern":"chosen-*"}
query-api "Workspace"
query-api {"ListWindow":{"tab":1,"offset":0,"len":50}}
exec panel.switch
query-api {"PrepareRecordedTransfer":{"operation":"Copy","source":{"kind":"pane","source":{"source_id":1,"pane":"left","tab":1,"generation":1,"fallback_index":null}},"destination":"/out/"}}
query-api {"ValidateTransfer":{"capture":1,"destination":"/out/"}}
query-api "Jobs"
```

Resolution returns `TransferDestination.destination`: require
`availability.kind` = `available` before using `editable_text`. Preparation
returns `TransferDraft` with a `capture`, count, byte summary and `origin` naming
the left pane. The switch demonstrates that the recorded source can be inactive.
Validate the actual capture and require `TransferValidation.refusal` = `null`
and `interpretation` = `Directory`. A fresh private queue still answers
`{"Jobs":[]}`: neither search, resolution, preparation nor validation submits.

After review, confirm once, then poll the returned job ID:

```text
command-nowait {"ConfirmTransfer":{"capture":1,"destination":"/out/","interpretation":"Directory"}}
query-api {"Job":{"job":1}}
query-api "Jobs"
```

`TransferConfirmation.job` identifies the accepted job; it is `null` on refusal.
Require a clean `Completed` state, exactly one new job, and exact destination
bytes with original sources still present for Copy. `CompletedWithErrors` is
not clean success. Use `Move` in preparation to request Move and verify source
removal after success. Once recorded, changing pane focus, marks or navigation
does not substitute a different set. To abandon instead, issue
`query-api {"ReleaseTransfer":{"capture":1}}` with the actual capture; no job
is created. See the [user guide](user-guide.md#favorites--folders-desktop) for
the desktop Favorites drop menu and explicit folder-save offer, and the
native evidence
for platform verification limits.

Destination text accepts absolute logical paths and, on Windows, drive-rooted
native paths. Dot and parent components are normalized; input is limited to
1,024 bytes without control characters. With one item, an existing directory or
a trailing separator means a directory; other paths name the exact target.
Multiple items always require an existing directory. Missing directories are
never created by validation. Refusals are typed; unsupported directory symlink
aliases are refused. Validation provides no overwrite authority or guarantee of
effective ACL access; the worker checks actual writes.

Directory preflight across different provider handles requires native canonical
path evidence or matching provider-owned storage namespace evidence. When a
non-native provider cannot supply that proof, the query refuses with
`IdentityUnavailable`; separate handles or different identity keys do not prove
that their trees are disjoint. Same-provider virtual transfers and cross-provider
file transfers remain available. This limitation belongs to preflight; existing
direct transfer routes keep their current behavior.

Each workspace retains one capture and admits one provider probe at a time.
Reopening replaces the capture; `ReleaseTransfer` drops an abandoned capture.
Selection, source ownership or mount routing changes make it stale. A `Busy`
answer means retry after the outstanding probe completes. Answers echo the
capture and destination: discard obsolete answers. Lock-owning Rust callers use
`prepare_transfer_validation`, run `perform` outside their lock, then call
`finish_transfer_validation` under the lock. The desktop IPC runs provider work
on its blocking pool after admission.

Remote recovery uses the same `query-api` / `command` grammar — no new stdin
verb:

```text
query-api {"RecoverySnapshot":{"window":{}}}
query-api {"RestoreSnapshot"}
command {"StopRecoveryAttempt":{"path":"/remote/sftp/host/22/user/docs","attempt":1,"window":{}}}
```

`RecoverySnapshot` and `StopRecoveryAttempt` windows default to 64 affected
references and cap at 128; an oversize window is a typed bounds error.
`RestoreSnapshot` is an unwindowed secret-free startup report (connected /
reconnect_failures / tab_failures / pending). **Stop retrying**
(`StopRecoveryAttempt`) is addressed by attempt ID and discloses affected
jobs; ordinary job Cancel stays job-scoped. A missing credential is an
invitation (Sign in), not an error. Native N13 / live Waiting band /
denied-folder pane are not claimed as Playwright-proven; CLI coverage is
`apps/quickthorn-cli/tests/workspace_network_recovery.rs` and the evidence README
`nativeLimits`.

The network catalogue and route-navigation surface uses the same `query <name>` /
`command <JSON Command>` grammar — no new stdin verb:

```text
query network-catalogue saved --offset 0 --len 64
query discovery-status
command {"NavigateRoute":{"pane":"left","route":{"kind":"server","host":"nas.example"}}}
exec locations.browse_shares {"host":"nas.example","request_id":1}
query network-shares
command {"SetCatalogueCursor":{"pane":"left","cursor":"ep:smb:nas.example/Storage"}}
exec locations.refresh_discovery {"subscriber":1}
exec locations.stop_discovery {"subscriber":1}
```

`exec locations.browse_network {"pane":"left"}` shows the Network view in that
pane's active tab, like any other location (history Back returns). `exec locations.open_smb_assist {"host":"nas.example","share":"Storage","pane":"left"}`
resolves one mount, asks the OS when there is none, and refuses with the typed
`AmbiguousMount { candidates }` error (each candidate's location id, root and label)
when a share has more than one mount instance instead of guessing; `query-api
{"OpenOutcomes":{"pane":"left"}}` drains that pane's finished off-lock opens once.
File-only directives (`query path`, `query window`, `file.*` commands, …) against a
Network or Server route are refused with a typed not-file-route error rather than an
empty or invented listing (verified: `query path left` on a Network route prints
`this query requires a file route`).

`workspace` takes two fixture flags for this surface, both inert when omitted so a
production run is unaffected: `--smb-fixture <FILE>` (JSON `{"host": ["Share", …]}`,
the same map `locations.browse_shares` reads instead of the OS SMB service) and
`--discovery-fixture <FILE>` (the same `FakeDiscovery` JSON `quickthorn-cli discover
--discovery-fixture` takes, injected as the workspace discovery probe).

Two more fixture seams exist for the connection-attempt surface, also inert when
omitted: `--opener <DIR>` injects the scripted system opener — its `invoked` file
records the exact mount argv each OS mount attempt was handed, and an invoke parks
until `<DIR>/release` exists, so a script can cancel an intent while the mount is
genuinely in flight — and `--credential <DIR>` injects the file-backed credential
fixture at `<DIR>/credentials.json` (names every stored account, never a secret;
implies `--fake-credentials`). Pointing `--credential` at a directory whose
`credentials.json` path is itself a directory models a refused OS keychain
portably, which is how the "connected but not remembered" attempt outcome is
driven without a real keychain.

`<pane>` is `left` or `right`. For the five structured prefixes, parse the
entire text after the fixed prefix as JSON; do not split it on whitespace.
Free-form strings (including breadcrumb labels/targets) therefore use normal
JSON escaping. Connection records expose only `credential_present`, never
credential data.

Without `--session-store`, both panes start at `--root`, and the tabs saved by
the desktop app or the terminal app are neither opened nor changed;
`flush-session` is then refused, because there is no file to write.
`--session-store <PATH>` names a session TOML file to use. On open, a missing
file keeps both panes on `--root`; an existing file restores panes/tabs/active
side/history **instead of** `--root`, and stderr names each pane that opened
outside it, so check the paths before a scripted move or delete. A **local**
invalid path still falls back to `--root`. A **known remote** tab that cannot
open stays on that destination as Unavailable — it does not become a local
folder at the same path, and an empty last-loaded cache is valid (never invent
rows). Corrupt or unsupported-version files soft-fail to defaults and print a
reason on stderr — the workspace still boots. With `--session-store`, orderly
end-of-session (and `flush-session`) write the live snapshot; exit is non-zero if that flush fails.

Startup no longer waits for remotes before local work is usable. Local and
catalogue tabs restore first. Opted-in saved reconnects run through the attempt
coordinator; a live remote listing is published only after that provider is
ready. There is no startup credential prompt. Slice 7 originally reconnected
saved SFTP before applying the snapshot (ADR-0091); `workspace-network-recovery`
narrows that to reconnect-before-live-remote-listing. The formal ADR-0091
amendment lands at archive. A saved path below the reserved `/remote/sftp`
namespace may resolve only through a covering registered remote Location —
never through a same-shaped local directory.

The session data contract now uses `route` (`file`, `network`, or `server`)
and typed history in `Query::Session` and `Query::TabHistory`; consumers must
match the route kind instead of reading a tab-level `path`. File paths live in
`route.path`; `TabSnapshot.path`/`total` are `Option` and come back `null` on a
Network or Server tab (there is no fake file listing to report).
The store reads legacy v1 and typed v2 and writes v2 on every successful flush.
On the first conversion, it preserves the exact legacy bytes (including comments)
in the sibling `session.toml.v1.bak` before atomically replacing `session.toml`.
Interrupted temporary writes leave the original readable. Retry reuses an identical
backup; a different existing backup blocks conversion until you preserve or relocate
it. Later v2 saves retain that backup. Missing stores start directly at v2.
Malformed, unknown-version, or unreadable current files block saves without replacement.

To downgrade, close Quickthorn, preserve any newer session separately, and restore
`session.toml.v1.bak` as `session.toml` before starting the older binary.
This loses route edits made after migration. Without a legacy backup, preserve the
v2 file separately and start the older binary with a fresh session.
Catalogue and typed-remote runtime restoration remain pending and explicitly reject
unsupported restoration; typed routes already round-trip through the actual store.
Session route identity contains no passwords, tokens, or credential payloads.

Optional `--hotlist-store <PATH>` injects the durable hotlist TOML path
(otherwise `QUICKTHORN_HOTLIST_FILE`, then `data_dir()/hotlist.toml`). A missing file starts empty. `hotlist.add`
writes immediately; malformed, unsupported, unreadable, or unwritable stores
make the workspace command exit non-zero with an actionable error. The hotlist
is independent of session restore, so the same favorites are available across
different pane sessions.

Favorites schema v2 is an ordered collection of stable records and one-level
groups. Labels may repeat; aliases and quick-key slots are unique. Local targets
retain exact components, including native non-Unicode names; remote targets
reference a saved connection ID and provider-relative folder:

```toml
version = 2
revision = 0

[[favorite]]
id = "favorite-projects"
name = "Projects"
[favorite.target]
kind = "local"
segments = [{kind="text", value="home"}, {kind="text", value="me"}, {kind="text", value="Projects"}]
```

See the checked [hotlist.toml.example](../crates/quickthorn-core/hotlist.toml.example)
for a complete editable example. Versionless/v1 stores migrate under a writer
lock, preserving name/path/order and creating an exclusive `.v1.bak`. See
[Favorites storage](favorites-store.md) for validation limits, atomic transactions,
revision conflicts, native path encoding and rollback. No invalid entry is truncated.

Optional `--saved-searches-store <PATH>` injects the saved find searches JSON
path (default: `data_dir()/saved-searches.json`). Nothing is read at open; a
missing file is an empty store. See "Saved searches" under Find files.

Optional `--drives-fixture <FILE>` injects a JSON array of
`{root,label,kind,total_bytes?,available_bytes?,smb_identity?}` drive entries (`kind` is `system` |
`local` | `network`) so `locations.list` / `locations.open` can be driven in CI
without a real NAS. Capacity fields are unsigned byte counts and must be supplied as
a pair. Omit both to keep that entry's space unknown. For SMB fixtures, supply
`"smb_identity": {"host": "nas.local", "share": "Public"}` from the mount endpoint.
Labels and local root names never establish an SMB match; omitted identity still
permits opening the Location by id. Omitting the fixture flag uses native OS mount
enumeration.

Optional `--sftp-host` / `--sftp-port` / `--sftp-user` / `--sftp-password` /
`--sftp-remote-root` / `--sftp-accept-new-host-key` / `--sftp-store-password`
(or `QUICKTHORN_SFTP_*` env; see `apps/quickthorn-cli/.env.example`) fill omitted fields on
`exec locations.connect` / `exec connections.connect`. When `--sftp-password` is
omitted, connect looks up `quickthorn.sftp` / `user@host:port` in the OS keychain.

SFTP sign-in method: `--sftp-auth password|key|agent` (`QUICKTHORN_SFTP_AUTH`,
default `password`). `key` needs `--sftp-key-file <PATH>`
(`QUICKTHORN_SFTP_KEY_FILE`); `--sftp-password` is then the key's passphrase, looked
up under `quickthorn.sftp` / `key:<path>` when omitted, and asked for only when the
key is encrypted. `agent` uses the running SSH agent: `SSH_AUTH_SOCK` (a Unix
socket, or a named pipe on Windows); on Windows without it, the OpenSSH agent
pipe, then Pageant. A saved connection remembers its method:
`quickthorn-cli connections save … --auth key --key-file <PATH>` (or `--auth agent`).
A passphrase is never written to `connections.toml`.

Workspace connection-manager flags (ADR-0040):

- `--connections-store <PATH>` — TOML store path (default:
  `data_dir()/connections.toml`)
- `--no-auto-reconnect` — skip best-effort auto-connect of
  `auto_reconnect = true` entries on open (reconnects otherwise run through the
  attempt coordinator after local/catalogue tabs are usable; they do not block
  restore)
- `--fake-credentials` (or `QUICKTHORN_FAKE_CREDENTIALS`) — in-memory credential store
  for CI; seed from `--sftp-*` when host/user/port/password are set

### Locations (Phase 5 Tier 1 + Tier 3 assisted NAS)

OS drives and network mounts are **Locations**. Product path:

1. `query locations` — list ids/labels/kinds/roots (do **not** rely on `exec locations.list`
   alone; that command refreshes the cache but discards the result vector).
2. `exec locations.open {"id":"loc:…","pane":"left"}` — navigate that pane to the Location root.
3. `query path left` — assert the pane path; `query window left` — assert listing contents.

Desktop Alt+F1/F2 runs `panel.drive_menu` (UI entry-point no-op) and opens the
locations overlay from `Query::Locations`. Mounted and saved rows render first, then
the overlay reads the bounded `Query::DiscoveredLocations` cache. While it stays open,
`LocationsChanged` invalidations make it re-query that cache, so late arrivals and
removals appear without reopening. Opening the overlay does not start network I/O.
SMB server candidates open a share browser even when shares are mounted; connected
share shortcuts route through `locations.open`. SFTP candidates prefill the unsaved
Connect to server form, and manual SMB share entry uses that same form. Headless
`exec panel.drive_menu` succeeds with no UI; product path for navigation remains
`query locations` + `locations.open`.

Location availability is cached reachability, separate from what the control can do.
`Available` means cached inspection succeeded, `Unavailable` means deterministic
network access failure, and `Unknown` means no conclusive cached fact; it does not
mean offline. The query path performs no new filesystem probe.

Operator verify without a workspace session:

```bash
quickthorn-cli drives --kind network
quickthorn-cli drives --kind network --require-network   # non-zero if none
```

Each row is a mount root, a tab, and its caller-available space plus total space in
binary units. If either value is unavailable, the row says `space unknown` instead
of showing a guessed zero:

```text
/fixture-system	12.0 GiB free of 256 GiB
/fixture-network	space unknown
```

Optional `--drives-fixture <FILE>` on `drives` uses the same JSON as workspace and
keeps CI fixture-backed. Old fixtures without capacity fields remain valid.

### Assisted NAS mount (Phase 5 Tier 3 — ADR-0038)

MVP browses a NAS by **mounting with the OS**, then opening the Network Location
in Quickthorn. There is no in-app SMB client in the default build (spike:
`spikes/smb-viability/`; decision: ADR-0038).

For an explicit, non-secret handoff, print the shared platform plan without opening
anything, or add `--open` to run the same Open sequence as the dialog (OS mount argv,
refresh Locations, success only when a matching network Location is listed):

```bash
quickthorn-cli smb-assist nas.example "Team Files"
quickthorn-cli smb-assist nas.example "Team Files" --open
```

The desktop **Connect to server** form uses **Connect and open** for SMB and SFTP.
Saving is explicit and starts unchecked; Connect at startup requires saving.
**Save only** persists non-secret fields, keeps the dialog open with **Saved. Not connected.**,
and moves neither pane. New saved names are editable; editing a saved SMB record restores
its exact read-only Name and startup flag. Port and Starting folder are under Advanced
for SFTP; password/keychain and unknown/changed host-key handling remain unchanged.

SMB **Connection details** exposes the same plan; copying never executes it. On Linux desktop,
GIO uses GTK `MountOperation` for the OS credential dialog. CLI `--open` instead runs
planner `gio mount` argv with inherited stdio so a TTY can prompt. Success requires an
exact host/share match from authoritative mount metadata, then opens that Location.
Labels and local folder names cannot prove a match; unknown identities remain openable
by Location id. Display addresses keep spaces readable while OS URLs stay escaped.
Startup uses a silent short spawn (no GTK dialog). SMB credentials remain OS-owned.

The shared `locations.browse_shares` command explicitly browses one server;
`locations.disconnect` disconnects one eligible selected mount and retains saved records.
Read the current cached state with `query network-shares`; the query performs no browse:

```text
query network-shares
exec locations.browse_shares {"host":"nas.local","request_id":1}
query network-shares
exec locations.disconnect {"id":"<mounted Location id from query>"}
query locations
```

Deleting a shortcut does not disconnect. Busy, permission, timeout, authentication,
cancellation, and unsupported errors are reported without claiming success or forcing.
Linux browse uses GIO/GVfs SMB; disconnect accepts exact GVfs shares, not kernel or
privileged mounts. Windows uses NetShareEnum and disconnects exact mapped drives via
WNet; device-less UNC disconnect is unsupported. macOS supports normal selected SMB
unmount, but share enumeration is unsupported because native text output cannot prove
exact names. Known mounted/saved shares and manual entry remain available.

**Linux (CIFS/SMB example):**

```bash
sudo mkdir -p /mnt/nas
sudo mount -t cifs //nas.example/media /mnt/nas \
  -o username=YOU,uid=$(id -u),gid=$(id -g)
quickthorn-cli drives --kind network --require-network
# then in workspace: query locations → locations.open on the network id
```

NFS is the same Locations path once mounted (`mount -t nfs …`).

**macOS:** connect via Finder → Go → Connect to Server (`smb://nas/share`), or
`mount_smbfs`. The volume under `/Volumes/…` should appear as `kind=network`.

**Windows:** Map Network Drive or open a UNC path the OS already attaches;
Quickthorn classifies mapped/UNC roots as Network (see known canonicalize note for
mapped drives under `drives` / workspace docs).

Contrast with **SFTP** (Tier 2): in-app `locations.connect` — Quickthorn owns the
session. For SMB/NFS, the OS owns the mount; Quickthorn opens it and can request normal
disconnect for supported SMB mounts.

Status: **shipped** (Tier 1 Locations + ADR-0038 assisted-mount decision + CLI
verify + docs). In-app SmbProvider deferred.

### LAN discovery (Phase 5 — mDNS/DNS-SD)

Quickthorn browses the LAN for `_smb._tcp` and `_sftp-ssh._tcp` advertisements and
lists **connect/mount candidates** — not auto-registered Locations (ADR-0039 /
ADR-0086). Extra DNS-SD types and WS-Discovery are not implemented yet.

**Fixture / CI (no multicast):**

```bash
quickthorn-cli discover --discovery-fixture path/to/discovery.json --timeout-ms 1
```

Fixture JSON shape (`FakeDiscovery`):

```json
{
  "services": [
    {
      "instance_name": "office-nas",
      "service_type": "_smb._tcp.local.",
      "host": "nas.lan.local.",
      "port": 445
    },
    {
      "instance_name": "dev-box",
      "service_type": "_sftp-ssh._tcp.local.",
      "host": "dev.lan.local.",
      "port": 22
    }
  ]
}
```

**CLI one-shot:** omit `--discovery-fixture` to use native `MdnsDiscoveryProbe`
(`mdns-sd` via `quickthorn-platform`). The default browse timeout is 2000 ms
(`--timeout-ms`). `quickthorn-cli discover` performs one bounded browse, prints the
snapshot, and exits; it does not start continuous discovery.

**Desktop continuous discovery:** after probe injection, the desktop starts one
worker for the workspace lifetime. Production defaults bound each browse to 2 seconds,
wait 30 seconds between completed browses, retain at most 128 candidates and 128 typed
partial errors, and debounce only `LocationsChanged` events for 250 ms. The cache is
replaced immediately when a normalized snapshot changes. Equal snapshots do not
increment the generation or emit an event. Queries only clone the cache and never
browse the network.

**What the desktop does with results:**

- **SFTP discoveries** — open the existing form with nickname, host, and port
  prefilled. Username/password stay empty and nothing is saved automatically.
- **SMB discoveries** — open the server share browser independently of mounted shares.
  Connected share rows open their exact Location; other rows offer Connect and Actions.
  `--drives-fixture` can supply authoritative `smb_identity` metadata for advisory
  server correlation; it must never infer identity from labels or mount-folder names.

Discover alone does **not** register Locations — `query locations` before and
after discover must be unchanged. Product loop:
`openspec/changes/archive/2026-08-01-phase-5-mdns-discovery/scripts/e2e-mdns-discovery.sh`.

Discovery remains advisory in both paths: it never mounts, authenticates, saves, or
reconnects a Location. A desktop worker startup failure remains available in shell
diagnostics. Per-browse failures remain typed in the cached snapshot; the Discovered
section reports them without hiding successful candidates. Cached results may remain
stale until the next browse, and shutdown may wait for one bounded browse already in
flight.

Status: **shipped** (bounded composite platform probe, scripted `FakeDiscovery`,
one-shot CLI, workspace-owned desktop lifecycle, extra service types, WS-Discovery,
and assisted SMB handoff). Slice 7 automatic session reconnect also ships under
ADR-0091 (`workspace-network-recovery` later amends restore to local-first /
Unavailable remotes); it remains separate from LAN discovery.

Deterministic desktop product loop (real binary, no multicast or NAS):

```bash
bash openspec/changes/archive/2026-08-30-networking-visible-discovery/scripts/e2e-networking-visible-discovery.sh
```

This earlier Slice 1 script asserts discovery command → bounded cache → query,
partial errors beside SMB/SFTP successes, correlated SMB navigation, cached
Available/Unavailable siblings, and a saved SFTP `PaneChrome` label before
printing `NETWORKING_VISIBLE_DISCOVERY_OK`.

### Saved connections (Phase 5 — connection manager CLI/core)

Nicknamed SFTP, SMB, FTP, FTPS and WebDAV remotes persist as a small TOML file under the platform data
dir — **not** passwords (SFTP secrets stay in the OS keychain; SMB has no password
field; ADR-0037 / ADR-0040).
Command ids `connections.list` / `connections.save` / `connections.delete` /
`connections.connect` are palette-ready. **Desktop chrome
(`workspace-network-connections`):** `connections.manager_open` (no default
chord) opens a list/detail saved manager with an id-addressed Forget, explicit
**Save changes** / **Cancel**, dirty-edit protection and exact-mount Disconnect
that refuses while a job uses the mount and links to that queue item. Add and
Edit open the same address-first editor as **Connect to server**, with
per-protocol drafts, a structural host-key trust step and an
unchecked-by-default **Remember password**. **TUI chrome (V2-c):** press `Ctrl+P`,
type **Open Connection Manager**, and press Enter. The palette queries the live
command registry, so a keymap override of `palette.open` replaces the shipped
`Ctrl+P` binding.

The TUI manager shows connected and credential status for each saved entry. Its list
keys are Up/Down to select, `n` new, `e` edit, `c` connect, `x` disconnect, `o` open,
`d` delete, `r` refresh, and Esc close. In the new/edit form, Tab and Shift+Tab move
between fields, typing and Backspace edit the focused value, Space toggles auto-reconnect,
Enter saves, and Esc cancels. The manager needs a terminal of at least 30 columns by 6
rows; below that it keeps the mode open and asks for a resize.

Connecting with a stored credential does not ask for a password. A first-time connect
asks for the password and offers **Remember password** unchecked: the secret is used for
this attempt and reaches the OS keychain only after successful authentication and only
when that choice was on; declining storage still connects. Neither path ever writes a
password to `connections.toml`. A first-seen host key shows its host and port (the
desktop editor also shows the real key algorithm and its complete SHA256 fingerprint);
`y` accepts that specific key and retries. A changed key is a mismatch with no accept
action. After a successful connect Quickthorn closes the manager and opens the remote root in
the active pane. Disconnect keeps the saved entry; a confirmed Forget removes it while
keeping files, mounts and system credentials. Passwords stay in the OS keychain, while
nicknames, endpoints, roots, and auto-reconnect settings stay in the TOML store
described below.

**Store path:** default `data_dir()/connections.toml`. Override with
`--store` on `quickthorn-cli connections …`, or `--connections-store` on
`quickthorn-cli workspace`. Missing file → empty list (not an error). Schema and
comments: [`crates/quickthorn-core/examples/connections.example.toml`](../crates/quickthorn-core/examples/connections.example.toml).

Every store this build writes carries a schema `version` and a stable, opaque
`id` per record:

```toml
version = 1

[[connection]]
id = "c1f0a5d3e9b74286"
nickname = "nas-media"
kind = "sftp"
host = "nas.local"
port = 22
username = "user"
remote_root = "/media"
auto_reconnect = true

[[connection]]
id = "c7b3e21d48a95f60"
nickname = "media"
kind = "smb"
host = "atheneum"
share = "multimedia"
auto_reconnect = true
```

A file **without** `version` (and without per-record `id`) is a legacy store and
stays readable: the first read migrates it in place, allocating an `id` per
record and preserving every other field, and publishes the exact original bytes
as `connections.toml.v1.bak` beside it. The replacement is atomic — a failed
migration leaves the legacy file byte-identical and installs no partial store —
and a pre-existing backup with different bytes is refused rather than
overwritten. A malformed document, an unknown `kind`, a duplicate `id` or a
`version` this build does not know each fail with a typed error and are never
rewritten.

**Downgrade limit:** an older Quickthorn build cannot read the migrated file (it
rejects the unknown `id` field). Going back means restoring
`connections.toml.v1.bak` over `connections.toml`, which loses every edit made
after the upgrade — including the record ids, renames and records saved since.
Quickthorn never silently drops newer data for an older build; the migrated file stays
in place and the older build reports an error.

`kind` is `sftp` or `smb`. There is **no** password field — SFTP secrets stay in the
keychain (`--sftp-store-password` after a successful connect, or resolve on
connect when the password is omitted). SMB rows store host and share only.

**CLI:**

```bash
# Upsert by nickname (unique; no password args)
quickthorn-cli connections save \
  --nickname nas-media --host nas.local --user user \
  --port 22 --remote-root /media --auto-reconnect \
  --store /path/to/connections.toml   # optional; default = data_dir()

quickthorn-cli connections save \
  --nickname media --kind smb --host atheneum --share multimedia \
  --auto-reconnect --store /path/to/connections.toml

quickthorn-cli connections list [--store PATH]
quickthorn-cli connections connect nas-media [--store PATH]   # SFTP password from keychain
quickthorn-cli connections connect media [--store PATH]       # SMB: OS mount argv, no password
quickthorn-cli connections delete nas-media [--store PATH]
```

Fixture / CI connect without Secret Service: pass `--password` on
`connections connect` (seeds an in-memory fake store), or use workspace
`--fake-credentials` with `--sftp-password`. Host-key flags match SFTP
(`--insecure-accept-any-host-key` fixture-only; `--accept-new-host-key` /
`--known-hosts` for TOFU).

**Stable-ID commands and observable attempts** (`workspace-network-connections`;
`quickthorn-cli workspace` stdin grammar, plus the palette registry):

```bash
exec connections.create {"nickname":"nas-media","kind":"sftp","host":"nas.local","port":22,"username":"user"}
query connections                                    # every row carries its stable `id`
exec connections.rename {"id":"c1f0a5d3e9b74286","name":"nas-main"}
exec connections.update {"id":"c1f0a5d3e9b74286","remote_root":null}   # null clears, omitted keeps
exec connections.forget {"id":"c1f0a5d3e9b74286"}    # keeps files, mounts and credentials

exec connections.attempt.begin {"attempt":1,"kind":"sftp","host":"nas.local","port":22,"username":"user","password":"…"}
query connection-attempt 1                           # typed stage, then separate outcomes
query connection-attempts --len 10                   # bounded page; --len 0 counts only
query connection-attempt-subscribe 1                 # follow work this caller did not start
exec connections.attempt.cancel {"attempt":1}        # cancels; does not claim an OS mount stopped
exec connections.attempt.open {"attempt":1}         # explicit Open in the active pane after a settled connect
```

`connections.attempt.retry_save` / `.retry_keychain` / `.retry_listing` /
`.retry_open` retry only the failed half — Retry save does no network work at
all. `Event::ConnectionAttemptsChanged { generation }` invalidates these reads;
the query is authoritative, so a missed event is recovered by re-reading (never
by replaying the event). The nickname commands above are compatibility adapters
resolved to the same stable record and the same core attempt lifecycle.

Retry listing returns **admission**, not folder success. The same addressed
attempt becomes Pending `opening` while core checks its captured mounted folder;
the original connection, navigation, shortcut and keychain outcomes remain owned.
The terminal folder result reports success or the current denial without a new
connection attempt, explicit re-authentication, remount or navigation. Existing
provider reconnect/backoff remains unchanged. Ordinary `exec` settles this worker
before the next script line; `exec-nowait` permits pending observation through the
existing query.
After recovery, opening an Unavailable tab is still a separate explicit
`connections.attempt.retry_open` action. Cancelled workers remain counted until
their completion is consumed and reaped, so admission can report Busy while
cleanup is outstanding.

**Attempt bounds and stages.** One coordinator owns every connect/open/save
attempt. Admission is bounded to **32 pending attempts**, each attempt accepts at
most **32 subscribers**, and at most **128 terminal outcomes** are retained —
pending work is never evicted, and a distinct attempt past the pending cap
returns a typed `Busy` instead of spawning unbounded work. Terminal windows
default to 64 and cap at 128; an oversize window is a typed bounds error, not a
silent truncation. Stages are typed — validating, verifying host, credentials
required, authenticating, awaiting OS, locating mount, opening, finished — and
never parsed from an error string or invented as a percentage. A script that must
not wait on listing completion after dispatching an attempt can use `exec-nowait`
(grammar table above); the attempt itself is observed through the queries rather
than by blocking.

**Cancel vs Stop waiting.** `connections.attempt.cancel` stops cancellable
workers and reaches a typed terminal cancellation. An external OS sign-in window
cannot be cancelled, so **Stop waiting** abandons that subscriber's navigation
intent and states that the system window may remain open; a late mount still
reconciles into the catalogue but never navigates a moved, closed or repurposed
tab. `connections.attempt.open` remains the explicit way to open a successful
connection once the original intent is no longer valid. Existing platform wait
bounds stay in force (five-minute interactive and roughly two-second silent SMB
handoff, 15-second share browse, and the provider's SFTP connect timeout).

**Separate outcomes and credential consent.** A settled attempt reports
connection, folder open, shortcut save and keychain write separately, so a usable
mount with a failed save offers **Retry save** / **Continue without saving**
(Retry save does no network work), and a denied start folder offers **Choose
folder** / **Retry listing** without re-authenticating. **Save only** never
connects. SFTP password storage requires explicit, unchecked-by-default
**Remember password** consent and successful authentication; a rejected password
and a failed keychain write are distinct outcomes, and a failed sign-in never
stores its password.

**Wire compatibility:** `ConnectionInfo.id` is **additive** — a client that
ignores unknown fields keeps deserializing the same rows, and the
nickname-addressed commands stay valid, so no wire version bump is needed. The
new `Query` / `QueryResult` / `Event` **variants** are not additive in that
sense: these are externally-tagged serde enums, which error on an unknown
variant unless the consumer has a catch-all, so a strict out-of-tree consumer
must learn them (`Event::ConnectionAttemptsChanged` included). Every consumer in
this repo added arms for them in the same change (core dispatch, CLI, desktop,
TUI), so there is no in-tree break and no version narrative is required for
Quickthorn.

**Workspace open:** attaches the store (flag or default data_dir path). Local
and catalogue tabs become usable without waiting for remotes. Entries with
`auto_reconnect = true` schedule silent reconnects through the attempt
coordinator; a live remote listing is published only after that provider is
ready. A missing credential is an invitation to **Sign in** in Saved
connections / Settings → General, not an `auto-reconnect failed nickname=…`
log line. Opt out with `--no-auto-reconnect`. SFTP reconnects in-app through
one provider-owned retry; **Stop retrying** is addressed by that attempt ID
and discloses affected jobs (ordinary job Cancel stays job-scoped). Flagged
SMB rows ask the OS to remount via the planner argv (not the URL handler) and
never claim Quickthorn mounted the share or offset-resumed a copy. A known remote
that cannot open stays Unavailable on that destination. Deliberate Disconnect
stays until explicit Connect. In-session:

```bash
exec connections.connect {"nickname":"nas-media"}
query locations   # SFTP → kind=remote; SMB → kind=network
```

Product loop:
`openspec/changes/phase-5-connection-manager/scripts/e2e-connection-manager.sh`
(`forge e2e run`).

Status: **shipped** (TOML store + commands + CLI + best-effort auto-connect +
fixture e2e). Slice 7 shipped reconnect-before-session-restore under ADR-0091;
`workspace-network-recovery` amends that to local-first restore with Unavailable
remote tabs ([ADR-0115](adr/0115-reconnect-before-live-remote-listing.md)). The
`workspace-network-connections` slice is **archived 2026-09-14** (ADR-0113,
ADR-0114); native capture is recorded under
`design/workspace-refresh/evidence/workspace-network-connections/`.
`workspace-network-recovery` is **archived 2026-09-19** (ADR-0115) with native evidence under
`design/workspace-refresh/evidence/workspace-network-recovery/` (Linux
WebKitGTK, 4 passed 2026-09-19, 18 captures, no golden accepted; N13/Waiting
band/denied-folder are `nativeLimits`, covered by CLI/core). **Desktop connection manager:** see the
chrome note at the top of this section. **TUI connection manager (V2-c):** shipped
through the same commands, with its release-binary PTY loop documented in §7.

**Support limits.** This surface is proven on Linux through core/CLI fixtures and
the desktop native harness; Windows and macOS compile and are unit-tested, but
**no Windows or macOS runtime is claimed** by this slice. Disconnect is
capability-driven and supports the mounts each platform actually exposes — Linux
GVfs SMB shares (not kernel/privileged mounts), Windows exact mapped drives (not
device-less UNC connections), and macOS SMB mounts that can be found and
unmounted; an unsupported mount states the platform reason and never offers a
force unmount. No environment variable was introduced by this change: the store
path stays on `--store` / `--connections-store` (plus the default data dir), and
the fixtures on `--opener` / `--credential`, so the `.env.example` files are
unchanged.

### Find files (Phase 6 slice 6a — CLI/core)

Find root text accepts alias paths such as `@proj/src`. Desktop and TUI preview
the resolved folder before Start; CLI one-shot roots use the read-only local
alias policy above. Workspace Find can use a saved remote alias only while its
connection is mounted, and never connects it. Alias failures preserve the prior
session and results. A changed preview is refused until another deliberate Start.
Saved-search criteria remain concrete: saving a draft with an alias asks you to
replace it with the resolved folder and leaves saved bytes/results unchanged.
Ordinary unstarted saves remain supported. Opted-in recent history uses accepted
canonical roots; unrepresentable native roots report the existing recording
diagnostic rather than recording a lossy spelling.

Recursive **name** (+ optional **UTF-8 content**) search under any VFS root,
streaming hits into a workspace `FindSession` that exposes the same bounded
`query_window` → `WindowResult` shape as a listing (ADR-0041). Walk uses
`VfsProvider::list` (skips symlink directories); content scan is chunked
`ReadHandle::read` with overlap — no global index, no full-file load.
Directories are listed and files scanned on up to 8 threads (started only
as work queues up), yet hits land in the same breadth-first order a
single-threaded walk produces.

Default keymap: **`Alt+F7` → `find.start`**. Command ids
`find.start` / `find.cancel` / `find.jump` / `find.feed_to_listbox` are
palette-ready, as is `find.close_results`. **Desktop:** `Alt+F7` opens the tabbed
Search / Advanced / Saved dialog. Escape, Close, the header **×** and a repeated
`Alt+F7` **hide** it and never cancel the search (an intentional change from TC's
behaviour and from earlier Quickthorn; recorded in `docs/tc-migration.md`): the status bar
shows Reopen and, while running, Stop, and **Discard search…** is the explicit end.
The TUI keeps Esc = cancel (see § 7, the terminal shell).

**Name pattern:** same quick-filter semantics as panel filter — case-insensitive
substring, or `*`/`?` glob when wildcards are present. Empty `--name` with
`--content` scans all regular files for the substring. Binary files — a NUL
byte in the first 8 KiB, git's rule — are never content hits and are not
read further.

**CLI one-shot** (opens a workspace, runs `find.start`, waits for completion,
prints a hit window; `--offset` / `--len` as on `ls`). After the hit rows come
`total:` and `scanned:`, then `outcome: <running|stopped|exhausted|failed|unknown>`,
`query: <json>` (the submitted criteria core captured, or `query: (none)`) and
`roots: <json>` (one status per submitted root — see "Roots and coverage" below)
`coverage: <json>` (the whole `FindCoverage`: exclusion and per-reason skip
counters, `content_reads`, `complete` — see "Negative content and truthful
content coverage" below) and `skipped: <json>` (the first page of skipped
entries with their reasons — see "Skip details and truthful coverage"):

```bash
quickthorn-cli find --root /path/to/tree --name target.txt
quickthorn-cli find --root /path/to/tree --name '' --content FIND_NEEDLE
quickthorn-cli find --root . --content FIND_NEEDLE --skip-ignored --settings-file ./settings.toml --json
quickthorn-cli keymap resolve 'Alt+F7'   # → find.start
```

`--settings-file PATH` picks the settings file for the one-shot search. Set
`[vcs] git = true` in that file to use `--skip-ignored`, and make sure Git is
installed. The flag is opt-in. Find prunes ignored folders before listing them,
keeps tracked files, and counts skipped entries in `coverage.skipped_git_ignored`.
It searches roots outside local Git worktrees normally and reports why Git ignore
rules did not apply for those roots in `coverage.roots[].git_ignore`.

Content hits with a match position show a tab followed by `line:column` in text
output. With `--json`, read `window.rows[].match_line` and `match_column`. Both
positions are one-based and identify the first match in the file.

**Typed criteria (workspace-find-redesign 6.1).** `find.start` takes one typed
criteria model; the original arguments keep their meaning and the new ones are
optional. One-shot flags and their `find.start` fields:

| Flag | `find.start` field | Values |
| --- | --- | --- |
| `--root PATH` (repeatable, ≤ 16) | `roots` when repeated | the first also opens the workspace |
| `--name-mode MODE` | `name_mode` | `text` (default: substring, or `*`/`?` wildcard), `wildcard`, `exact`, `regex` |
| `--name-target T` | `name_target` | `name` (default), `relative-path` |
| `--name-match-case` / `--content-match-case` | `name_match_case` / `content_match_case` | independent case rules (`--match-case` sets both) |
| `--content-mode MODE` | `content_mode` | `contains` (default), `not-contains`, `regex` |
| `--content-whole-word` | `content_whole_word` | same as `--whole-words` |
| `--extension-group ID` (repeatable, ≤ 32) | `extension_groups` | a group id of the extension-group table (below); any of them |
| `--modified-within AGE` / `--modified-older-than AGE` | `modified` `within` / `older_than` | AGE = `<n>h\|d\|w\|mo\|y`, n = 1 … 100000 |
| `--modified-from DAY` `--modified-to DAY` [`--timezone ZONE`] | `modified` `range` | inclusive local `YYYY-MM-DD` days; ZONE = `local` (default) or this machine's zone id |
| `--hidden include\|exclude` | `hidden` | `include` is today's behavior |
| `--exclude-file PAT` / `--exclude-folder PAT` (repeatable, ≤ 64 each) | `exclude_files` / `exclude_folders` | one basename wildcard each, ≤ 255 bytes, no `/`, `\` or `;` |
| `--exclude-common-project` | adds `.git`, `node_modules`, `target` to `exclude_folders` | opt-in preset (`quickthorn_api::FIND_COMMON_PROJECT_EXCLUDED_FOLDERS`); the submitted query lists them |
| `--skip-ignored` | `skip_git_ignored` | opt in to Git ignore rules for local Git worktrees |

Workspace-only: `scope` (`current_pane` default, `both_panes`,
`selected_folders`, `custom` with `roots: [{"path": …, "remote"?: …}]`). Scope
resolves to folders when `find.start` is submitted; `query find-status` reports
them as `query.roots` (path + remote identity), which resubmitted with
`scope: custom` reopen the same places. Legacy mapping: `root` = `custom` with
that root, `match_case` = both case flags, `regex` = `name_mode: regex`,
`whole_words` = `content_whole_word`, `modified_within_days: n` =
`modified: {kind: within, amount: n, unit: days}`. A legacy flag set together
with a new one that disagrees fails naming the field (`InvalidFindCriteria
{field: "name_mode", problem: Contradicts {with: "regex"}}`); so do limits and
malformed values, and a name regex that does not compile (`field: "name"`).
Unknown `find.start` keys are refused.

Every criterion is applied; a criterion is refused only for its value
(malformed, over a limit, contradicting another argument), never ignored.

**Negative content and truthful content coverage (6.6).** `content_mode:
not_contains` (`--content-mode not-contains`) negates the literal content text
(same case / whole-word rules as `contains`; a regex is never negated). A file
is a hit only after a **complete read of valid UTF-8 text without a match**.
Every content mode skips — never a hit, not even a negative one — and counts
by reason in `coverage`: `skipped_unreadable` (open or read failed, e.g.
permission denied), `skipped_invalid_encoding` (not valid UTF-8 and no match
found; the whole file is validated as it streams, no lossy decoding),
`skipped_binary` (a NUL in the first 8 KiB) and `skipped_over_limit` (longer
than the 1 GiB content scan limit, `quickthorn_api::FIND_CONTENT_SCAN_LIMIT_BYTES`,
without a match in that first 1 GiB; under `not_contains` a file listed larger
than the limit is not opened at all). `skipped_online_only` counts files that
a cloud service keeps online only; they are not opened, because that would
download them (ADR-0219). A `contains` match counts wherever it is
found in the first 1 GiB, whatever the encoding. A cancel stops a long read at
the next chunk (64 KiB). Name/metadata-only searches read no file content, so
binary or unreadable files are ordinary hits there. The one-shot `find` output
ends with a `coverage: <json>` line (the whole `FindCoverage`).

**Skip details and truthful coverage (6.7).** `coverage.complete` says whether
everything the criteria allow was searched: `outcome: exhausted`, every root
`complete` (or `duplicate`) and no `skipped_*` counter above 0. A multi-root
search where a root `failed` or is `partial` still ends `exhausted` (the
outcome contract is unchanged, single-root searches included) — `complete:
false` is what says it is incomplete. `coverage.skipped_listing_failures`
counts folders that could not be listed (or only in part);
`coverage.content_reads` counts files opened for content (`0` for a
name/metadata-only search). Intentional exclusions (`excluded_folders`,
`excluded_files`, hidden) are counted apart and never make coverage incomplete.
`Query::FindSkipped {session?, offset?, len}` / workspace `query find-skipped
[--session N] [--offset N] [--len N]` pages the skipped entries in walk order,
each `{path, reason, failure?}` with `reason` one of `unknown_metadata`,
`unreadable`, `invalid_encoding`, `binary`, `over_limit`, `online_only`, `listing_failed`,
`root_failed` (`failure` = the provider error, for `unreadable`,
`listing_failed` and `root_failed`). At most 200 entries a
page (`quickthorn_api::FIND_SKIPPED_PAGE_MAX`; a larger `--len` is clamped) and
10 000 retained per search (`FIND_SKIPPED_RETAINED_MAX`); past that `total`
and the counters go on and `more_not_retained` is `true`. A replaced
`--session` fails `StaleFindSession`. The one-shot `find` prints the first page
as its last line, `skipped: <json>`.

**Matching modes (6.4).** Every `;` part of `name` is read per `name_mode`:
`text` (substring, or a whole-name wildcard when it has `*`/`?`), `wildcard`
(always whole-name: `*` any run, `?` exactly one character), `exact` (the whole
name, `*`/`?` literal) or `regex` (Rust `regex` syntax, anywhere unless
anchored). `name_target: relative_path` matches the path below the root each
hit was found under — names joined by `/` on every platform (`src/main.rs`),
where `*`/`?` also match `/`. `name_match_case` and `content_match_case` are
independent (`--match-case` still sets both). Unicode: case-insensitive
`text`/`wildcard`/`exact` compare lowercase mappings (`ẞ` = `ß`, never `ss`; no
Turkic rule — `İ` lowercases to two characters, so one `?` does not cover it);
`regex` uses Unicode simple case folding. `content_mode: regex` matches line by
line (never across `\n`; `^`/`$` per line; a trailing `\r` is ignored), lines
over 1 MiB in 1 MiB pieces (a match across a piece edge is missed), with
Unicode simple case folding — literal `contains` still folds ASCII only.
Content whole word means ASCII word boundaries around the match. A content
regex that does not compile fails `InvalidFindCriteria {field: "content",
problem: InvalidRegex}`.

**Types, dates and sizes (6.5).** `extension_groups` names groups of a
versioned table shipped in core (`crates/quickthorn-core/src/find/extension_groups.toml`,
schema version 1): `images`, `documents`, `spreadsheets`, `presentations`,
`archives`, `audio`, `video`, `code`. A file belongs to a group when its name
ends in `.` + one of the group's extensions (any case, with a name before the
dot — `photo.JPG` yes, `.png` no); folders never do. List the table with
workspace `query-api "FindExtensionGroups"`. An unknown id fails naming
`extension_groups[i]`. Ages (`--modified-within` / `--modified-older-than`)
resolve once at submission: `h`/`d`/`w` are fixed lengths (a day = 86 400 s),
`mo`/`y` step the calendar date back (31 Mar − 1 mo = 28/29 Feb); `within`
keeps entries at or after the cut-off, `older_than` those before it. Date
ranges use this machine's local time zone (through the OS; other zones are
refused on `modified.timezone`): a day runs from its local midnight to the
next one, so DST days are 23 or 25 hours, and `--modified-to` includes that
whole day. The submitted query records the zone's id (`query.modified.timezone`,
never `local`). Size bounds are inclusive at both ends. Under a date criterion
an entry whose provider reports no modified time is skipped and counted in
`coverage.skipped_unknown_metadata` — never a hit.

**Roots and coverage (6.2).** `both_panes` searches the active pane's folder,
then the other pane's; `selected_folders` the folders selected in the active
pane (by name; files in the selection are ignored, and none selected fails
`InvalidFindCriteria {field: "scope", problem: Missing}`); `roots` up to 16.
The folders are fixed at submission — a later selection change does not reach
a running search. A custom root must be absolute without `.`/`..` segments
(refused on `roots[i].path`). Every entry is visited once: a repeated root is
not searched again, and a root inside another root is searched as its own root,
never also from the enclosing one (identity = provider-qualified path, name by
name, ignoring case where the provider does — the local provider on Windows —
and exactly elsewhere; symlink/junction aliases of one folder are not detected
and are searched as separate roots). Hits
come in root order, then walk order. `query find-status` / `Query::Find` carry
`coverage.roots`, one `{state, failure?, duplicate_of?}` per `query.roots`
entry: `pending`, `searching`, `complete`, `partial` (something under it could
not be listed), `failed` (the root itself; `failure` says why — the other roots
still run, and only all roots failing fails the search), `duplicate`, `stopped`.

**Exclusions and hidden (6.3).** Each `exclude_files` / `exclude_folders`
pattern is one wildcard over the whole basename (`*`, `?`, else literal — no
substring), with `name_match_case`'s case rule. Folder patterns apply to
folders (and links to folders), which are pruned before they are listed; file
patterns to everything else. `hidden: exclude` leaves out what listings mark
hidden (Windows hidden attribute; leading dot on Unix/SFTP), hidden folders
unlisted. Roots are always searched. Nothing is excluded by default.
`coverage.excluded_folders` / `coverage.excluded_files` count what was left
out on purpose, apart from failed or partial roots.

**Find platform limits.** `hidden` is a plain yes/no per provider (there is no
"unavailable" answer): a provider that cannot tell reports not hidden, so `hidden:
exclude` keeps its entries. Date ranges use the local time zone only. Root
de-duplication ignores case on Windows local drives and is exact elsewhere; symlink and
junction aliases are not detected. Content scan stops at 1 GiB and treats a NUL in the
first 8 KiB as binary. The desktop Playwright find specs (`apps/quickthorn-desktop/frontend/e2e/find-*.spec.ts`)
run natively on Linux only; Windows evidence comes from CDP drives of the running app
(`design/workspace-refresh/evidence/workspace-find-redesign/native-acceptance/`), and macOS is
not covered.

```bash
quickthorn-cli find --root . --name '^main' --name-mode regex --name-match-case \
  --content fn --content-whole-word --modified-within 30d
exec find.start {"name":"*.rs","scope":"custom","roots":[{"path":"/home/me/src"}],"content":"todo","content_whole_word":true}
quickthorn-cli find --root ~/src --root ~/src/app --name '*.js' --exclude-common-project --hidden exclude
quickthorn-cli find --root ~/a --root ~/b --name src/main.rs --name-mode exact --name-target relative-path
quickthorn-cli find --root ~/Pictures --extension-group images --modified-from 2026-01-14 --modified-to 2026-01-16
quickthorn-cli find --root ~/logs --content '^ERROR .*timeout' --content-mode regex --modified-older-than 6mo
exec find.start {"name":"*.js","scope":"both_panes","exclude_folders":["node_modules"],"hidden":"exclude"}
```

**Workspace session** (`find.start` returns while the walk may still run;
`quickthorn-cli workspace` waits for completion before the next directive so
`query find` / jump see settled hits):

```bash
exec find.start {"name":"target.txt"}
# optional: {"name":"*.txt","content":"needle","root":"/vpath"}
query find
exec find.jump {"index":0}          # navigate active pane to hit parent + cursor
exec find.feed_to_listbox           # select hits whose parent = active pane path
query find-status                   # counts/outcome/criteria, no rows
query find-skipped --len 50         # skipped entries + typed reasons, paged
exec find.refine {"filter":"todo","sort":"size","descending":true}   # dialog view only
query find-results --len 50         # refined page: hit ids, filtered/collected, cursor
exec find.set_cursor {"session":S,"hit":H}   # result cursor by hit id
query find-preview --session S --hit H       # one hit's text context (F3 preview)
exec find.jump {"session":S,"hit":H}         # jump by hit id; a replaced S is refused
exec find.close_results             # or {"tab":N}: back to the folder; search stays
exec find.cancel
```

**Refining results.** `find.refine` filters and sorts every collected hit in
core (never one page of them) and walks nothing again; `query find-results`
pages that view (default 50, at most 500 rows) with `filtered` (what the filter
keeps) and `collected` (everything found) counts. A filter matching only hits
found late still lands them on the first page. Sorts are `discovery`, `name`
(natural, case-insensitive), `size` and `modified`, ascending or descending;
equal keys always stay in discovery order, in both directions. Name a hit by
its `hit` id (its discovery number, stable under every filter and sort) with
the `session` it came from: `find.set_cursor` keeps the result cursor on that
hit through re-sorts, `find.jump` opens its folder with the pane cursor on
it, and a session replaced by a newer `find.start` is refused with
`StaleFindSession`. Product loop: `apps/quickthorn-cli/tests/find_results.rs`.

**Previewing a hit.** `query find-preview --session S --hit H` prints one
`find-preview: <json>` `FindPreview`: the hit's full path, then — read now,
at most the first 256 KiB of the file — the lines around the first line the
search's own content criterion matches (3 on each side, match spans as byte
offsets, `match_line` zero-based), or the file's first 7 lines for a name-only
search or when no match lies within the bytes read. `changed: true` means the
file's size or modified time differ from what the search saw: the lines are the
file as it is now. A folder, binary file, image or document answers
`{"kind":"unsupported","reason":…}`; a file that cannot be read answers
`{"kind":"unreadable","failure":…}`. Nothing is walked again. Both flags are
required. Product loop: `apps/quickthorn-cli/tests/find_preview.rs`.

**Legacy index compatibility.** `find.jump {"index":N}` and `query find` keep
their old meaning while a refinement is active: `N` is the Nth hit in
discovery order of the unfiltered session (the same number as its hit id),
not the Nth row of the refined view. The jump moves the result cursor to that
hit. Clients that page `query find-results` should jump with
`{"session":S,"hit":H}` instead.

**Fed panes are not refined.** `find.feed_to_listbox` feeds every collected hit
in discovery order, whatever filter or sort the refined view has, and a later
`find.refine` does not reorder the fed pane. The fed pane is a working file
list (UX-10): `view.sort` orders its hits (hits found after a sort are
appended until the next one), the `select.*` commands mark hits, and file
operations (`file.copy`, `file.move`, `file.delete`, `file.pack`,
`file.multi_rename.*`) take every marked hit, else the hit under the pane
cursor, from whatever folders they are in; multi-rename renames each hit in
its own folder. The quick filter is accepted and does nothing, and the
folder listing underneath keeps its own sort and selection for
`find.close_results`.

**Saved searches** (`--saved-searches-store <PATH>`, default
`data_dir()/saved-searches.json`) store named criteria without running them;
none of these directives touches the active search or its results:

```bash
exec find.saved.save {"name":"Rust TODOs","criteria":{"name":"*.rs","content":"TODO","roots":[{"path":"/vpath/src"}]}}
exec find.saved.save {"name":"rust todos","criteria":{"name":"*.rs"},"overwrite":true}   # replace in place
query saved-searches                # saved-searches: {"name":"rust todos","scope":"current_pane","criteria":{…}}
query saved-search "Rust TODOs"     # saved-search: {"name":…,"criteria":{…},"roots":[…]}
exec find.saved.rename {"name":"rust todos","new_name":"Rust sources"}
exec find.saved.delete {"name":"Rust sources"}
```

`criteria` is exactly what `exec find.start` takes and is validated the same
way (plus: `name` / `content` at most 4096 bytes, regexes must compile); a
loaded `criteria` can be passed to `exec find.start` unchanged. Pane scopes are
stored as scopes (`current_pane` = the current folder when the draft is
submitted); custom roots keep their path and remote identity, never a
credential — a remote root whose location is not connected loads as
`unavailable`. Names are trimmed, 1–120 UTF-8 bytes, no control characters,
unique ignoring case; at most 100 entries. Saving an existing name fails
`SavedSearchNameTaken` unless `"overwrite":true`. Writes are atomic (temporary
sibling + rename): a failed write fails `SavedSearchIo` and keeps the previous
file; a file from a newer Quickthorn fails `SavedSearchUnsupportedVersion` and is never
overwritten. Schema: `quickthorn_core`'s `saved_search_store` module doc; example:
[saved-searches.json.example](../crates/quickthorn-core/saved-searches.json.example).

**Recent searches** are off by default — criteria can hold private content
text. Turn recording on with the settings command, in a workspace or outside
one (`--settings-store` / `settings --store` pick the settings file):

```bash
command {"UpdateSettings":{"record_recent_searches":true}}   # in `quickthorn-cli workspace`
quickthorn-cli settings set find.record_recent_searches true      # or from the shell
exec find.start {"roots":[{"path":"/vpath/logs"}],"name":"*.log"}
query recent-searches               # recent-searches: {"recording":true,"entries":[{…}],"record_error":null}
query recent-search 0               # recent-search: {"index":0,"criteria":{…},"roots":["available"]}
exec find.recent.clear              # forget the history; recording stays on
quickthorn-cli settings --saved-searches-store PATH set find.record_recent_searches false   # clears it too
```

Every successful `exec find.start` is recorded as its complete criteria, newest
first, at most 10 (the 11th drops the oldest); submitting the same criteria
again moves that entry to the front. A refused or invalid start is not
recorded. `current_pane` / `both_panes` / `selected_folders` are recorded as the
scope, so a loaded recent entry searches the folders the panes show when it is
submitted again; custom roots stay explicit, with the saved connection's
identity for a remote folder (never a password) — once that connection is gone
the root loads `unavailable` and `find.start` refuses it. To keep one, save its
draft: `exec find.saved.save {"name":…,"criteria":<recent criteria>}` (same name
rules; `SavedSearchNameTaken` without `"overwrite":true`). The history is
`saved-searches.recent.json` beside the saved-searches file (versioned, atomic
writes, a newer file is never overwritten); a failed recording never fails the
search and shows up as `record_error`. Turning recording off clears the history
first (`settings set … false` prints `note: recent searches cleared`). Example:
[saved-searches.recent.json.example](../crates/quickthorn-core/saved-searches.recent.json.example).

The product loop for a round trip (a saved search loaded while another search is
active changes nothing until an explicit start; a refused write leaves the file
and the active search alone) lives in `apps/quickthorn-cli/tests/saved_searches.rs`.
`exec-refused <id> <json>` is the script directive that makes the second half
observable: it expects core to refuse the command, prints
`refused: {"id":…,"error":…}` (the error names the typed kind, e.g.
`SavedSearchIo`) and carries on, so a later `query find-status` shows the search
was untouched.

**Desktop:** the Find dialog's **Saved searches** page drives the same commands
and queries. The desktop attaches the store at startup from
`QUICKTHORN_SAVED_SEARCHES_FILE` (a full file path; default
`data_dir()/saved-searches.json`; see `apps/quickthorn-desktop/.env.example`). The page
lists each saved search with a compact summary and **Load** (fills the Search and
Advanced pages — a remote folder keeps its saved identity and reads
*unavailable* when its connection is gone; nothing starts and the results on
screen stay), **Rename**, **Delete** (confirmed; a running search keeps
running); **Save current criteria** stores the draft under a name (a taken name
is refused until **Overwrite** is pressed; "Saved" appears only after core
confirmed the write, a failed write keeps the name and the draft and says why);
**Reset criteria** puts the draft back to the defaults without touching results.
**Recent searches** appear only while recording is on (off by default; the page
says so and offers **Remember recent searches**, which sets
`[find] record_recent_searches`); they list the last ten, **Load** like a saved
search, **Clear history**, and **Turn off** (which also forgets the history).

MVP `feed_to_listbox` selects **same-directory** hits only; other hits remain
listed for `find.jump`. Product loop:
`openspec/changes/phase-6-find-files/scripts/e2e-find-files.sh`
(`forge e2e run`).

Status: **shipped** (FindSession + commands + Alt+F7 + `quickthorn-cli find` +
fixture e2e). **Desktop:** the Alt+F7 dialog (Search / Advanced / Saved, refinable
results, preview, hide-not-cancel) and pane-local Close results are documented in
`docs/user-guide.md` § Find, view, and rename; the terminal has its own Find workspace
(see "The terminal shell (`quickthorn-tui`)").

### Internal viewer (Phase 6 slice 6b — CLI/core)

Streaming **text / hex / image-meta** viewer over any readable VFS path
(`ViewerSession`, ADR-0042). Reads use bounded `ReadHandle::read` chunks with
a sparse byte-offset index; window queries re-open and skip — never
`read_to_end` on the product path. Default mode is **`auto`** (image magic →
image; high NUL density → hex; else text). Encoding is BOM-aware UTF-8 or
lossy UTF-8 (reported). Image mode reports format + dimensions (PNG/JPEG
minimum); small files may include preview bytes, larger files stay
metadata-only. Best-effort syntax spans on common text extensions are
window-local only.

Default keymap: **`F3` → `view.open`** (distinct from `Ctrl+F3` →
`view.sort`). Command ids `view.open` / `view.close` / `view.set_mode` /
`view.goto` / `view.search` / `view.search_next` / `view.search_previous` /
`view.search_clear` / `view.goto_line` are palette-ready. `view.open` with omitted path opens the
active-pane cursor file; omitted mode → auto. **Desktop viewer chrome
(Phase 7-iii):** `F3` opens a modal viewer (text/hex/image, windowed reads,
mode switch + goto); **Ctrl+F** opens text search and **Ctrl+G** opens
one-based goto-line. Search is literal and single-line. Default matching folds
ASCII letter case only and otherwise compares UTF-8 bytes exactly; **Match
case** makes the whole comparison exact. **Enter** moves next,
**Shift+Enter** previous, and **Wrap** permits one reported boundary crossing.
The background worker uses bounded reads and exposes searching byte progress,
found/not-found, the active match, wrap, and typed failure without blocking
the workspace command path. Hex/image search, multiline needles, and regex
are out of scope. `Ctrl+Q` toggles quick-view in the inactive pane.

**Redesigned F3 dialog (viewer-dialog-redesign):** the desktop viewer opens
large by default (at least 90% of the shell window in both dimensions) and
can be maximized to fill the window edge to edge three ways — the header's
maximize button, **Alt+Enter**, or double-clicking the header itself. The
maximized/restored state persists across opens through the settings store
(`viewer.maximized_f3`, "Settings fields" table in §2), the same
read-at-open/write-on-toggle round trip `viewer.wrap_f3` already uses. The toolbar also carries dedicated
**Search** and **Go to line** buttons that open the same search/goto bars as
the `Ctrl+F`/`Ctrl+G` shortcuts, and a status bar shows the file's full path,
resolved mode, and stats (encoding/size/position) at a glance. **TUI viewer
chrome (V2-c):** `F3` now opens the same bounded text/hex/image-metadata session.
Up/Down and PgUp/PgDn scroll, Left/Right clips horizontally, Home resets, `t`/`h`/`i`/`a`
switch mode, `g` accepts an unsigned offset, and Esc or F3 closes the session.
The terminal viewer also presents literal text search (`/`, `n`/`N`, `c` clear) and one-based goto-line (`l`).

**Document card (quick-view-focus-and-rich-preview):** the shared preview
surface behind both the F3 viewer and quick view detects a curated set of
document kinds by extension (PDF today; Word/Excel/PowerPoint/OpenDocument/
EPUB labels are reserved) and, whenever the session's mode was auto-resolved,
shows an info card — type label, file name, size — instead of a hex dump. The
card's **"Open in system viewer"** button dispatches `file.open_system` for
the viewed path. Explicitly switching to hex mode (`t`/`h`/`i`/`a` in the TUI,
`view.set_mode`) still shows the real hex rows for the same file.

**Developer syntax & bounded formatted previews (`viewer-dev-syntax-and-preview`):**
`ViewerSession` detects file syntax by exact basename (`Dockerfile`, `Makefile`,
`GNUmakefile`, `Justfile`, `CMakeLists.txt`, `Cargo.lock`, `.gitignore`,
`.dockerignore`, `.editorconfig`, `.npmrc`, `CODEOWNERS`), compound patterns
(`.env`, `.env.*`, `*.env`, and `env*`/`*.env*` variants with `.example`/`.sample`/
`.template`/`.local`/`.development`/`.dev`/`.production`/`.prod`/`.staging`/`.test`/
`.dist`/`.default` such as `deploy.env.example`, `Dockerfile.*`, `*.dockerfile`,
`*.mk`, `tsconfig*.json`), ~50+ developer extensions (including
`.log` and `.diff`/`.patch`), and leading `#!` shebangs without extra VFS reads.
Window-local highlighting emits 7 `ViewSyntaxKind` variants (`keyword`, `comment`,
`string`, `number`, `key`, `type`, `operator`) strictly over the visible window.
In `auto` mode, `ViewResult.rich_preview` advertises `key-value` for `.env*`/INI/
properties (bounded to 1 MiB / 4,096 items, values shown unmasked) and
`formatted-text` for JSON, comment-preserving JSONC (`.jsonc`, `.json5`,
`tsconfig*.json`), and DTD-safe `.xml` (bounded to 1 MiB / 8,192 lines / depth 64;
`.jsonl`, `.ndjson`, `.svg`, and `.plist` stay raw highlighted text); oversized or
malformed inputs fall back cleanly to syntax-highlighted raw `Text` with a typed
`PreviewFallback` reason.

**CLI one-shot** (opens a workspace, runs `view.open`, prints a bounded
window; `--offset` / `--len` as on `ls`):

```bash
quickthorn-cli view /path/to/notes.txt --mode text --len 20
quickthorn-cli view /path/to/.env --mode key-value         # → KeyValuePreview JSON or preview_fallback
quickthorn-cli view /path/to/pkg.json --mode formatted-text # → FormattedTextPreview JSON or preview_fallback
quickthorn-cli view /path/to/bin.dat --mode hex --offset 0 --len 4
quickthorn-cli view /path/to/pic.png --mode image          # → format=png width=… height=…
quickthorn-cli viewer /path/to/notes.txt --mode auto       # alias
quickthorn-cli keymap resolve 'F3'                         # → view.open
```

**Workspace session** (`query view` uses the offset last set by
`view.goto`, default 0; window length 50):

```bash
exec view.open {"path":"/abs/or/vpath/notes.txt","mode":"text"}
# optional: {"mode":"hex"} / {"mode":"image"} / {} for cursor + auto
query view
exec view.goto {"offset":10}
query view
exec view.search {"needle":"error","match_case":false}
query view                         # phase/progress + one active match
exec view.search_next {"wrap":true}
exec view.search_previous {"wrap":true}
exec view.goto_line {"line":120}  # one-based; out-of-range is refused
query view
exec view.search_clear
exec view.set_mode {"mode":"hex"}
query view
exec view.close
```

Product loop: `openspec/changes/archive/2026-08-02-phase-6-viewer/scripts/e2e-viewer.sh`
(`forge e2e run`). Large-file memory bound is proven in core FakeVfs tests;
the base CLI e2e asserts a bounded first window on a moderately large real
file. Search, progress, wrap, goto, and stale-state rejection are driven by
`openspec/changes/viewer-search-and-navigation/scripts/e2e-viewer-search.sh`.

Status: **shipped** (ViewerSession + commands + F3 + `quickthorn-cli view` +
fixture e2e). Desktop and TUI viewer chrome both use the shared bounded session.

### Quick view (Phase 6 slice 6c — CLI/core)

Total Commander–style **quick view**: when enabled, the inactive pane is an
overlay preview of the file under the active cursor. Both pane **listings
stay intact** underneath — toggle off restores normal inactive-pane
presentation without remounting or destroying listing sessions. Preview
uses a dedicated `ViewerSession` independent of F3 (`view.open` /
`view.close`).

Default keymap: **`Ctrl+Q` → `view.quick_toggle`**. While enabled, cursor
moves on the active pane **live-sync** the preview to the new path
(directories keep quick view on, clear the file preview and show a folder
summary — recursive file/folder counts and total size from a bounded,
cancellable background walk; `query quick-view` prints it as
`folder <path> files=N folders=M bytes=B state=…`, and `wait` lets the walk
settle). Command id
`view.quick_toggle` is palette-ready. **Desktop quick-view (Phase 7-iii):**
`Ctrl+Q` swaps the inactive pane to the preview. **Ctrl+Shift+F** resolves
through core's validated `view.quick_search_open` entry and focuses search
only for a live text preview; **Ctrl+G** opens one-based goto-line. **Ctrl+F**
continues to focus the active pane filter, even from the Quick View search
input. A cursor retarget keeps the draft needle and Match case choice, clears
old results/marks immediately, cancels stale work, and does not auto-search
the replacement file. F3 and Quick View read and save separate Wrap defaults
(`viewer.wrap_f3` / `viewer.wrap_quick_view`). **TUI quick view (V2-c):** at 80 columns
or wider it replaces the inactive pane; below 80 it replaces the full visible list until
toggled off. Up/Down keep selecting files through core while the preview follows;
PgUp/PgDn, Left/Right, and Home move only the preview. The close hint is one word, `Ctrl+Q Close`.

**Focused quick view (quick-view-focus-and-rich-preview):** clicking anywhere
in the desktop quick-view pane, or pressing the `panel.switch` key (**Tab**) in
the file list, focuses the preview and marks the pane
selected with the existing active-pane styling (`quick-view--focused`).
While focused, the arrows, PageUp/PageDown, Home/End, and Space scroll
the preview itself instead of moving the active pane's cursor — the core
active pane never changes, and this is DOM focus only, so workspace chords
(Ctrl+P, Ctrl+Q, …) stay live throughout. **N** / **P** run
`cursor.page_down` / `cursor.page_up` with `{"rows":1}` and keep the focus in
the preview while the next file loads. **Esc** or **Tab** returns the
keyboard to the active pane's rows without switching panes; clicking a file
listing does the same and also runs that click's normal pointer plan (which
may move the cursor or switch panes). Toggling quick view off while the
preview is focused also returns the keyboard to the active pane. None of this
touches the wheel-scroll-without-stealing-focus behavior above. The command
itself (`exec panel.switch`, or the command palette) still switches panes.

**Workspace session:**

```bash
quickthorn-cli keymap resolve 'Ctrl+Q'   # → view.quick_toggle

exec cursor.to {"index":0}
exec view.quick_toggle
query quick-view
exec view.search {"target":"quick-view","needle":"warning"}
exec view.search_next {"target":"quick-view","wrap":true}
exec view.goto_line {"target":"quick-view","line":40}
query quick-view
exec cursor.down
query quick-view                   # new file; old search state is absent
exec view.quick_toggle             # off — listings still queryable
query window left
query window right
```

Product loop (until archive):
`openspec/changes/archive/2026-08-02-phase-6-quick-view/scripts/e2e-quick-view.sh`
(`forge e2e run`). The viewer-search extension loop above covers targeted
Quick View search, wrap, goto, and retarget cancellation too. Focused quick
view (click-to-focus, keyboard scroll, Esc/Tab/listing-click exit) and the
document card are proven by
`openspec/changes/archive/2026-08-25-quick-view-focus-and-rich-preview/scripts/e2e-quick-view.sh`
against the packaged desktop webview (`e2e/quick-view-focus.spec.ts`).

Status: **shipped** (quick-view overlay + Ctrl+Q + `query quick-view` +
fixture e2e) in core, CLI proof, desktop, and TUI. Desktop click-to-focus +
keyboard scroll + document card: **shipped**
(quick-view-focus-and-rich-preview).

### External editor (Phase 6 slice 6d — CLI/core)

Total Commander–style **F4 edit**: open the file under the cursor (or an
explicit path) in the user's configured **external** editor. There is no
internal editor in MVP — Quickthorn resolves an editor command, spawns it against
a local OS path, then returns (does not wait for the editor to exit).

Editor resolution: the attached **`tools.editor`** setting, then **`VISUAL`**,
then **`EDITOR`** (first non-empty wins), then Windows **`notepad.exe`**,
macOS **`open -e`**, or Linux **`xdg-open`**. `tools.editor`, `VISUAL`, and
`EDITOR` each name one executable path/name; Quickthorn does not shell-parse
multiword values. The macOS `-e` argument is fixed platform data added by
Quickthorn. Unsupported targets with no non-empty override retain the typed
`EditorNotConfigured` error. Paths must map through `VfsProvider::to_os_path`
(LocalProvider). Remotes, archives, and other non-OS providers are refused
with an action hint to use a local path or copy the file out first;
directories are refused (`IsADirectory`).

Default keymap: **`F4` → `file.edit`**. **`Shift+F4` (`file.create`)** creates an
empty file and optionally launches the F4 editor once a local create publishes
cleanly (`open_in_editor` argument or `tools.open_created_file_in_editor`, default
`false`). Command id `file.edit` is palette-ready; desktop/TUI chrome that forwards
F4 remains the same core path as `quickthorn-cli`.

**CLI one-shot** (opens a workspace on the parent, runs `file.edit`; exits
zero once the editor process is started):

```bash
export VISUAL=code        # preferred; else EDITOR
# or: export EDITOR=nvim
quickthorn-cli edit /path/to/notes.txt
quickthorn-cli keymap resolve 'F4'              # → file.edit
quickthorn-cli keymap resolve 'Shift+F4'        # → file.create (optional --open-editor)
```

This one-shot command has no settings store, so it starts at `VISUAL` rather
than `tools.editor`. With neither environment override it still uses the host
default listed above.

**Workspace session:**

```bash
exec file.edit {"path":"/abs/or/vpath/notes.txt"}
# or {} / omit path → active-pane cursor file
```

To open a Find hit at its matching line, set `[tools] editor_line_args` in the
workspace settings file (`quickthorn-cli workspace --settings-store PATH`). For VS Code
with `tools.editor` set to `code`, preview the configuration with

```bash
quickthorn-cli settings --store PATH set tools.editor_line_args '["--goto","{path}:{line}:{column}"]' --json --dry-run
```

Remove `--dry-run` to save. Each template is one process argument. `{path}` is
the native file path, `{line}` and `{column}` are one-based, and a missing column
uses `1`. Quickthorn appends the file path if no template includes `{path}`. Set the
value to `null` to clear the configuration and open files in the usual way.

In a workspace, `exec view.open` and `exec file.edit` use the selected match in
a pane populated by `find.feed_to_listbox`. They also accept a `find_session`
and `find_hit` pair to address a specific hit. `query view` shows the viewer's
window at the match and reports the target in `viewer_navigation`.

Product loop (until archive):
`openspec/changes/archive/2026-08-02-phase-6-external-editor/scripts/e2e-external-editor.sh`
(`forge e2e run`).

Status: **shipped** (EditorLauncher + `file.edit` + F4 + `quickthorn-cli edit` +
fixture e2e). Attached workspaces honour `tools.editor`; one-shot edit retains
the documented exception above. No internal editor.

### Directory sizes + open terminal (Phase 6 slice 6f — CLI/core)

**Space / `select.toggle_size`:** toggles selection like Insert, and when the
cursor is on a **directory**, starts an asynchronous size walk. Until it ends,
the row has `dir_size_pending = true`: the desktop shows a spinner in the Size
column and the TUI shows `sizing…`. The size lands
in the listing cache and shows up on the next `query window` (or UI refresh).
Navigating away cancels an in-flight walk so a slow tree cannot hostage the pane.

**F9 / `shell.open_terminal`:** opens a **platform terminal** whose working
directory is the active pane path. Quickthorn uses **Settings → Tools → External terminal**
(`tools.terminal`), then **`QUICKTHORN_TERMINAL`**, then the platform default
(`cmd.exe` on Windows, `x-terminal-emulator` on Linux). Paths must map
through `to_os_path` — remotes/archives are refused with an action hint.
CI/product-loop sets `QUICKTHORN_TERMINAL` to a stub that records cwd.

```bash
export QUICKTHORN_TERMINAL=/path/to/stub-or-terminal
quickthorn-cli terminal /some/local/dir
quickthorn-cli keymap resolve 'F9'              # → shell.open_terminal
# workspace:
#   exec select.toggle_size
#   query window left
#   exec shell.open_terminal
```

Product loop:
`openspec/changes/archive/2026-08-02-phase-6-dir-sizes-terminal/scripts/e2e-dir-sizes-terminal.sh`
(`forge e2e run`).

Status: **shipped** (TerminalLauncher + F9 + Space dir-size + CLI e2e).

### Multi-rename (Phase 6 slice 6e — CLI/core)

Total Commander–style **batch rename** on the **chosen paths** (selection, or
the cursor entry when nothing is selected): literal search/replace on each
basename, optional `[C]` counter in the replace template, optional case
transform, and a live preview before apply. Apply validates the preview
(no collision or invalid rows), submits **one** `MultiRename` op-queue job,
and adds one step to the workspace's **global undo list** once the apply job
finishes. A newer file action goes above it, so undo that first; the step is
dropped only when the list's size limits are reached.

Default keymap: **`Ctrl+M` → `file.multi_rename.preview`**. Command ids
`file.multi_rename.preview` / `file.multi_rename.apply` /
`file.undo` are the primary paths. `file.multi_rename.undo` remains a
compatibility alias and refuses rather than undoing a newer unrelated action.

**Rules JSON** (preview and apply share the same shape):

```json
{
  "search": ".txt",
  "replace": "-[C].txt",
  "counter_start": 1,
  "counter_step": 1,
  "counter_width": 1,
  "case": "none"
}
```

`case` is `none` | `upper` | `lower` | `title`. Preview stores rows on the
workspace (observable after apply via the one-shot CLI stdout); it does not
write. Apply refuses with a typed error if any row is Collision or Invalid.

**CLI one-shot** (opens a mini workspace on the shared parent, selects each
named path, applies rules, waits for the job, prints each destination
basename):

```bash
quickthorn-cli multi-rename \
  --search=.txt \
  --replace=-[C].txt \
  --counter-start=1 \
  --counter-step=1 \
  --counter-width=1 \
  --case=none \
  /path/to/dir/alpha.txt /path/to/dir/beta.txt
quickthorn-cli keymap resolve 'Ctrl+M'   # → file.multi_rename.preview
```

Paths must exist and share one parent directory. Flags default to empty
search/replace and counter start/step/width `1`; `--case` defaults to `none`.

**Workspace session:**

```bash
exec select.pattern {"pattern":"*.txt"}
exec file.multi_rename.preview {"search":".txt","replace":"-[C].txt","counter_start":1,"counter_width":1}
exec file.multi_rename.apply {"search":".txt","replace":"-[C].txt","counter_start":1,"counter_width":1}
exec file.undo
```

Product loop:
`openspec/changes/archive/2026-08-02-phase-6-multi-rename/scripts/e2e-multi-rename.sh`
(`forge e2e run`).

Status: **shipped** (preview module + MultiRename job + commands + Ctrl+M +
`quickthorn-cli multi-rename` + global undo + fixture e2e). The desktop dialog
compares its apply job with the current global source job: it offers Undo only
while they match and explains when a newer action replaced it. `quickthorn-tui`
has its own multi-rename screen on the same commands.

### FTP, FTPS and WebDAV

```text
quickthorn-cli connections save --nickname Site --kind ftps --host files.example.org --user alice --tls-mode explicit
quickthorn-cli connections save --nickname Cloud --kind webdav --host cloud.example.org --user alice --base-path /dav/alice --bearer
quickthorn-cli connections connect Cloud
```

Use `--tls-mode implicit` for implicit FTPS. Plain FTP requires `--kind ftp`
and plain WebDAV requires `--unencrypted`. Both expose data and credentials.
In a workspace, `exec locations.connect {"kind":"webdav","host":"cloud.example.org","username":"alice","base_path":"/dav/alice","pane":"left"}`
uses stored credentials. The same transport fields work with
`connections.attempt.begin`. Supply a token in the password field with
`bearer=true`. The services are `quickthorn.ftp` and `quickthorn.webdav`. Each account
includes the transport, username, host, port and folder. Plain and encrypted
profiles cannot reuse each other's stored secret. Avoid passwords on the
command line or in recorded scripts.

### SFTP remotes (Phase 5 Tier 2 browse + transfer + reconnect + credentials)

In-app SFTP connections are **Locations** with `kind=remote` (mount roots under
`/remote/sftp/{host}/{port}/{user}…`). Product path against a fixture (no internet):

Pane chrome is core-owned: a saved connection uses its nickname; a direct connection
uses `user@host` and includes a non-default port. Network/SFTP chips use remote accents.
Live reconnect/status text remains later work.

1. Start the embedded server: `quickthorn-cli sftp-fixture` prints
   `SFTP_FIXTURE host=… port=… user=… password=… marker=remote-marker.txt
   root=… key_file=… agent=…` and blocks until killed. `key_file` is a private
   key the fixture accepts (`--sftp-auth key --sftp-key-file …`); `agent` is a
   test SSH agent holding it (set it as `SSH_AUTH_SOCK` with
   `--sftp-auth agent`).
2. Export `QUICKTHORN_SFTP_HOST` / `QUICKTHORN_SFTP_PORT` / `QUICKTHORN_SFTP_USER` /
   `QUICKTHORN_SFTP_PASSWORD` / `QUICKTHORN_SFTP_REMOTE_ROOT` (or pass `--sftp-*` flags) —
   see `apps/quickthorn-cli/.env.example`. For the fixture only, also set
   `QUICKTHORN_SFTP_INSECURE_ACCEPT_ANY_HOST_KEY=true` (ephemeral host keys).
   Production connect verifies an OpenSSH-format known_hosts file; use
   `--sftp-accept-new-host-key` / `accept_new_host_key` to record an unknown
   key (changed keys still refuse with a typed mismatch). Passwords may be
   stored with `--sftp-store-password` after a successful connect; omit the
   password later to resolve from the OS keychain (Quickthorn never writes secrets
   to its own config files).
3. In one `workspace` session:
   - `exec locations.connect` (JSON optional when env/flags fill host/user/password)
   - `query locations` — expect `kind=remote`
   - `exec locations.open {"id":"loc:sftp:…","pane":"left"}`
   - `query window left` — remote marker file names appear in the listing

**Local↔SFTP copy:** keep one pane on the local `--root` and open the remote
Location on the other (`locations.open` with `"pane":"right"`). Select (or
cursor) a file on the active pane, then `exec file.copy` — same as any dual-pane
F5; the session settles the op-queue job before the next directive. Switch +
`nav.refresh` + `query window` to assert the other side. Product loop:
`openspec/changes/phase-5-sftp-transfer/scripts/e2e-sftp-transfer.sh`.

**Reconnect / mid-transfer resume:** a disconnect mid-`file.copy` survives via
reconnect-with-backoff and offset resume (dest bytes must match source). On
Unix, `quickthorn-cli sftp-fixture` accepts **SIGUSR1** to force-disconnect accepted
clients without stopping the accept loop (`SFTP_FIXTURE_DISCONNECT` on stdout) —
used by the reconnect product loop:
`openspec/changes/phase-5-remote-reconnect/scripts/e2e-sftp-reconnect.sh`.

Watch remains a follow-up; keychain + host-key TOFU/accept-new are shipped.

Status: **shipped** (provider + connect/open + write/transfer + reconnect/resume via op queue + fixture e2e).

### Listing budgets / slow mounts (Phase 5 Tier 1)

Hung or dead OS network mounts must not freeze navigation. Core applies listing
deadline policy on every `ListingSession` (defaults: slow ≈ 50 ms, first batch ≈
200 ms, hard abort longer), measured on an injected clock:

- `ListingSession::open` returns promptly — `provider.list` runs on a worker.
- `Query::ListWindow` / `WindowResult` expose `enumeration_phase` (`Streaming` |
  `Slow` | `Complete` | `Failed`) and optional `listing_error` (e.g.
  `ListingTimeout`) so a remote frontend can show a spinner or error without
  blocking on I/O. Prefer `enumeration_phase` over `complete` alone: a timeout
  also sets `complete = true`.
- `query_window` stays non-blocking while list hangs.
- Product loop: `quickthorn-cli workspace --hang-list <name>` (FakeVfs hang fixture)
  then `query listing-status <pane>` — greppable `enumeration_phase` /
  `listing_error` without a real NAS.

Status: **shipped** (session deadlines + API observability + hung-list e2e).

### Try it

```bash
mkdir -p /tmp/quickthorn-demo/sub && cd /tmp/quickthorn-demo
printf 'aaa' > alpha.txt; printf 'b' > beta.txt; printf 'cc' > gamma.log; printf 'x' > sub/inner.txt
cd -

printf 'exec cursor.first\nexec nav.enter\nquery window left\n' \
  | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-demo
#   inner.txt
```

A longer session showing the property the whole design turns on — **selection survives a
re-sort**, because selection is keyed on stable entry ids rather than screen position:

```bash
printf 'exec select.pattern {"pattern":"*.txt"}\nquery selection left\nexec view.sort {"key":"Size","direction":"Desc"}\nquery window left\nquery selection left\n' \
  | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-demo
#   selection: alpha.txt beta.txt
#   sub
#   alpha.txt
#   gamma.log
#   beta.txt
#   selection: alpha.txt beta.txt      <- same files, view reordered
```

Errors are actionable and exit non-zero — an unknown command names the id, and a
command that exists but has no implementation **fails closed** rather than pretending
to succeed:

```bash
printf 'exec no.such.command\n' | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-demo; echo "exit=$?"
```

`palette.open`, `nav.history_list`, and `panel.drive_menu` are **UI entry-point
no-ops**: they succeed with no path/hotlist/history/locations mutation so a
frontend can open chrome. Headless `quickthorn-cli` prints success and moves on; the
desktop opens the matching overlay (locations for Alt+F1/F2).

### Desktop file context menu

The packaged desktop exposes the command-registry file menu from a row
right-click or **Shift+F10** on a focused list. Right-click moves the cursor
to the pointed row and leaves all marks alone. On a marked row, the menu
targets all marked items. On an unmarked row, it targets that row alone.
**Shift+F10** targets the marks when there are any, or the cursor row
otherwise. Right-clicking `..` offers navigation and leaves the marks alone.

The one-row target ends when you dismiss the menu or finish its action.
A dialog opened from the menu keeps the row it was opened for. Subsequent
file commands use the marks again, or the cursor row if none are marked.
The popup is portaled outside the virtual scroller, clamped to the viewport,
and its labels and shortcut hints refresh after an in-app keymap edit.

Pane **background** (blank space below the rows, or an empty folder) has its own
scope. A plain left-click activates that pane and runs `select.clear`; the
cursor stays. A right-click activates the pane and opens a separate folder
menu: core captures the current folder with
`select.context_prepare {"folder":true}` (no cursor move, no mark change), and
every action runs `select.context_validate` first, so a pane that moved to
another folder, tab or listing refuses instead of acting there. Paste imports
into the captured folder; New Folder / New File validate again when the name is
submitted; Refresh and Sort By run on that tab; Properties targets the folder
itself through `Query::FolderPropertiesRoute` (Quickthorn's own dialog:
`Command::PrepareFolderProperties`), never the marked files. The same loop runs
headlessly:

```bash
printf 'exec select.all\nexec select.context_prepare {"folder":true}\n' \
  | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-demo
# context-scope: {...,"folder":{"pane":"left","tab":1,"source_id":…,"path":"/tmp/quickthorn-demo"}}
# then: query-api {"FolderPropertiesRoute":{"folder":<that folder>}}
```

The dedicated packaged-WebKit check is:

```bash
cd apps/quickthorn-desktop/frontend
QUICKTHORN_DESKTOP_BIN=../../../target/release/quickthorn-desktop \
  npm run test:e2e -- e2e/command-context-menu.spec.ts
```

Build that exact binary first with
`cargo build -p quickthorn-desktop --release --features e2e-testing` from the repo
root. The test uses an isolated fixture and production DOM events; it does not
call the bridge or core directly.

### Desktop Keyboard Help and V2-b workflows

**F1 opens Keyboard Help** after `ui.help_open` resolves and executes through
the normal command gateway. The dialog makes a fresh query of the active command
registry and keymap on each open, then searches titles, stable ids, categories,
and chords locally. It shows all alternate bindings and unbound commands. Change
a chord in Settings, close that dialog, and reopen Help to see the new mapping.

Project actions use those same live registry rows: **Reload Project Places**,
**Show Project Places File** and **Add Project Place to Favorites**. Their
descriptions make them searchable by project, places, favorites, bookmarks and
hotlist; none has a default binding. See [Project places](#project-places) for
the captured-pane arguments and the distinction between shared files and
personal favorites.

Commands appear under eight fixed presentation groups (All commands, Files,
Navigation, Panes, Selection, Tabs & history, Locations, Interface) derived from
the registered category; `connections.*` is presented under Locations without
changing its core category, and an unrecognised category still gets its own
labelled group. The stable ID and the raw category moved into a per-row Details
disclosure, whose **Customize this shortcut…** hands that exact command ID to
Settings → Keymap through the one shared overlay owner; **Back to Keyboard Help**
waits for any in-flight write, closes Settings and re-queries the registry.
Verify a round trip against the stores the window actually writes:

```bash
quickthorn-cli keymap list \
  --settings-store "$QUICKTHORN_SETTINGS_FILE" \
  --keymap-store "$QUICKTHORN_KEYMAP_FILE" \
  --query panel.swap
```

For the terminal layer stack, add `--terminal` to `keymap list`, `keymap
resolve` or `keymap set`. For example, `quickthorn-cli keymap resolve F12 --terminal --settings-store
PATH --keymap-store PATH` resolves the shipped terminal inspection intent
`ui.pane_details_open`. User bindings and masks still win, and `keymap reset`
restores the lower terminal binding. Without `--terminal`, CLI composition
retains the desktop/default map and leaves F12 unbound. `keymap set --terminal`
reports terminal bindings it displaces and refuses sequences shadowed by a
terminal prefix. Set/unset/reset continue to edit only the named shared override
document.

The final packaged-WebKit acceptance uses an isolated, runtime-random fixture.
Its pointer-driven and keyboard-only paths each complete navigate → filter →
select → copy → rename → view → find and check the resulting bytes, listings,
viewer text, and find result. Run both against the exact release binary:

```bash
cargo build -p quickthorn-desktop --release --features e2e-testing
cd apps/quickthorn-desktop/frontend
QUICKTHORN_DESKTOP_BIN=../../../target/release/quickthorn-desktop \
  npm run test:e2e -- e2e/v2-b-workflows.spec.ts e2e/live-keymap-help.spec.ts
```

### Entering an archive

`nav.enter` / `Ctrl+PgDn` opens a [supported archive](user-guide.md#archives)
under the cursor. Core checks its format signature, mounts it at that path and
enters the archive root. Members list and copy like directory entries. ZIP,
plain TAR and gzip-compressed TAR support rewriting the archive when an edit
commits. The other formats mount read-only. `nav.parent` returns to the parent
directory and unmounts the archive when no other tab uses it. A format mismatch
returns a typed error and leaves no mount behind.

**Rar / R5 (`unrar` feature).** RARLab's UnRAR library is freeware (not FOSS). Quickthorn keeps it
behind a default-off Cargo feature so default and CI builds never link it:

```bash
# Library / tests only
cargo build -p quickthorn-vfs --features unrar
cargo test  -p quickthorn-vfs --features unrar

# Product path (enter `.rar` via workspace / quickthorn-cli)
cargo build -p quickthorn-cli --features unrar
```

Without the feature, `.rar` is not allowlisted: Enter does not mount, and sniff returns a
typed refusal. With it enabled, rar mounts are read-only (list/read; mutations
`Unsupported`), same shape as 7z.

### Packing with Alt+F5

`file.pack` / `Alt+F5` builds a **new** archive from the chosen paths (selection, or the
cursor entry when nothing is selected) into the **other** pane's directory. The destination
filename comes from a `{"name":"…"}` argument. Its extension selects the format
from the [Pack column](user-guide.md#archives). Unsupported extensions fail before any
write. Sources stay where they were. An existing destination honours the job conflict
policy (keystrokes use `ask`).

```bash
mkdir -p /tmp/quickthorn-pack-demo/inbox /tmp/quickthorn-pack-demo/outbox
printf 'aaa' > /tmp/quickthorn-pack-demo/inbox/alpha.txt
printf 'b'   > /tmp/quickthorn-pack-demo/inbox/beta.txt
printf 'cc'  > /tmp/quickthorn-pack-demo/inbox/gamma.log

# left -> outbox, right -> inbox (active); select the .txt files; Alt+F5 → bundle.zip in outbox.
printf 'exec cursor.to {"index":1}\nexec nav.enter\nexec panel.switch\nexec cursor.to {"index":0}\nexec nav.enter\nexec select.pattern {"pattern":"*.txt"}\nexec file.pack {"name":"bundle.zip"}\n' \
  | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-pack-demo
# outbox now holds bundle.zip with members alpha.txt and beta.txt
```

### Pressing F5 from a shell

The session attaches an operation queue of its own, so the six `file.*` commands
(§4) dispatch here like any other. Desktop and TUI intercept the resolved F5/F6
copy/move invocation to prepare an editable transfer request; the CLI's direct
`exec file.copy` / `exec file.move` calls still submit using the chosen set and
other pane. One-shot `quickthorn-cli copy` (§2) receives explicit source/destination
arguments instead.

To drive the confirmed request protocol in a live workspace, use
`query-api {"PrepareTransfer":{"operation":"Copy"}}`, then
`query-api {"ValidateTransfer":{"capture":1,"destination":"/tmp/out/copy.txt"}}`,
substituting the returned capture and your destination. Confirm with
`command-nowait {"ConfirmTransfer":{"capture":1,"destination":"/tmp/out/copy.txt","interpretation":"ExactPath"}}`
only if that is the displayed interpretation. `TransferConfirmation.job` is
`null` on a typed refusal. `query-api {"ReleaseTransfer":{"capture":1}}` abandons
the request with no job. The capture/validation/confirmation fields and path
grammar are documented in [core-guide.md](core-guide.md#captured-copy-and-move-requests).

**Transfer wire compatibility (API v2).** `Copy`, `Move`, `CopyTo`, `MoveTo`,
`ConfirmTransfer` and `ImportFiles` accept optional transfer options. Omission
preserves legacy request decoding. The saved verification setting supplies
the default when no choice is sent. Settings, job summaries and transfer
details also gained optional fields. Strict out-of-tree clients must update
their decoders to handle the new command, query, result, refusal and file
verification variants. The interim `TransferOptionsUnavailable` kind was
removed before release. Transfer destination previews add optional `verify`
and `destination_remote` fields. The first reports staged read-back
availability with a typed reason when unavailable. The second identifies
destinations where verification reads the staged copy back over the
connection. Decoders can still read older previews that omit both fields.

```bash
mkdir -p /tmp/quickthorn-fileops-demo/inbox /tmp/quickthorn-fileops-demo/outbox
printf 'aaa' > /tmp/quickthorn-fileops-demo/inbox/alpha.txt
printf 'b'   > /tmp/quickthorn-fileops-demo/inbox/beta.txt
printf 'cc'  > /tmp/quickthorn-fileops-demo/inbox/gamma.log

# left -> outbox, right -> inbox (active), select the .txt files, then F5.
printf 'exec cursor.to {"index":1}\nexec nav.enter\nexec panel.switch\nexec cursor.to {"index":0}\nexec nav.enter\nexec select.pattern {"pattern":"*.txt"}\nexec file.copy\nexec panel.switch\nexec nav.refresh\nquery window left\n' \
  | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-fileops-demo
#   alpha.txt
#   beta.txt        <- the two selected files, now in the OTHER pane's directory
```

The session waits for each queued operation to finish before the next directive runs, so the
`query` above needs no `sleep`. Two refusals are worth knowing about, and both exit non-zero:

```bash
# Nothing selected and no cursor: refused, never read as "everything in this directory".
printf 'exec file.copy\n' | ./target/release/quickthorn-cli workspace --root /tmp/quickthorn-fileops-demo; echo "exit=$?"
#   NothingChosen: nothing is selected and no entry is under the cursor (hint: select an entry, or move the cursor onto one)
#   exit=1

# Running the copy above a second time: the destination names are taken, and a keystroke's
# operation submits under `ask` (§4), which a script has nobody to answer.
#   job 1 (copy) ended AwaitingDecision
#     a keystroke's file operation asks about a collision, and a script has nobody to ask —
#     copy into an empty destination, or use `quickthorn-cli copy --on-conflict`
#   exit=1
```

---

## 4. Every command available today

`quickthorn-cli commands list` prints the live registry; the bindings come from the shipped
Total Commander keymap and are snapshot-guarded in CI (ADR-0009).

| Command | Binding(s) | Notes |
| --- | --- | --- |
| `panel.switch` | `Tab` | Switch active pane |
| `panel.swap` | `Ctrl+U` | Swap the two panes |
| `panel.toggle_hidden` | `Ctrl+H` | Toggle hidden-entry visibility on the active pane; composes with (not replaces) quick-filter — Phase 7, TC-authentic addition to the snapshot-guarded default map |
| `panel.drive_menu` | `Alt+F1` `Alt+F2` | UI entry-point no-op; desktop opens locations overlay (`Query::Locations`); pick → `locations.open` with bound pane |
| `ui.help_open` | `F1` | UI entry-point no-op; frontends open Keyboard Help after successful execution |
| `locations.list` | — | Refresh/list OS Locations (optional `{"refresh":true}`); CLI surfaces results via `query locations` |
| `locations.open` | — | `{"id":"loc:…","pane":"left"\|"right"}` — navigate pane to that Location root |
| `nav.enter` | `Ctrl+PgDn` | Enter the directory under the cursor or mount and enter a [supported archive](user-guide.md#archives) after checking its format signature. A regular file is a no-op |
| `nav.parent` | `Backspace` `Ctrl+PgUp` | Parent directory; leaving an unused archive mount root unmounts it |
| `nav.root` | `Ctrl+\` `Ctrl+<` | Topmost reachable folder: the drive or share root on Windows, `/` elsewhere |
| `nav.refresh` | `Ctrl+R` | Re-read the directory; known rows stay visible until the replacement read completes, then the cursor and marks return by name |
| `nav.open_in_other_pane` | `Ctrl+Left` `Ctrl+Right` | Takes `{"pane":"left"\|"right"}`, the pane to show it in. On a file it shows the source pane's folder; on `..` it is a no-op |
| `nav.open_in_new_tab` | `Ctrl+Up` | Open the folder or archive under the cursor in a new active tab; a file or `..` is a no-op, and a refused open leaves no tab. Within a second of filename-search input it goes to the previous match |
| `ui.quick_filter_open` | `Ctrl+F` | Desktop focuses the active pane's live filter input without changing its committed filter |
| `ui.path_edit_open` | `Ctrl+L` | Desktop turns the active pane's breadcrumb bar into an editable path (native form on Windows); Enter opens it through `folders.open`, Esc cancels. No-op headlessly |
| `nav.quick_filter` | — | Headless/programmatic filter command; takes `{"pattern":"…"}` |
| `nav.history_back` / `_forward` | `Alt+Left` / `Alt+Right` | Per-tab history |
| `nav.history_list` | `Alt+Down` | UI entry-point no-op; desktop opens the tab-history overlay (`Query::TabHistory` / `query tab-history`) |
| `view.sort` | `Ctrl+F3`–`Ctrl+F6` | `{"key":"Name\|Ext\|Size\|Mtime","direction":"Asc\|Desc"}` |
| `cursor.up` / `.down` | `Up` / `Down` | One row, in view order |
| `cursor.first` / `.last` | `Home` / `End` | |
| `cursor.page_up` / `.page_down` | `PgUp` / `PgDn` | Takes `{"rows":N}`; the frontends inject their visible row count when the binding carries none (a bare dispatch defaults to 1 row) |
| `cursor.to` | — | `{"index":N}`; rejects out-of-range rather than clamping |
| `tab.new` / `tab.close` | `Ctrl+T` / `Ctrl+W` | Closing the last tab in a column is refused. `tab.close` takes optional `{"tab":N}` — that tab id, in either column, active or not (what the desktop tabstrip ✕ sends); omitted = active pane's active tab |
| `tab.close_others` | `Ctrl+Shift+W` | Close every tab in the active column except the active one and any locked tab (no TC counterpart — an addition, not a deviation) |
| `tab.reopen_closed` | `Ctrl+Shift+T` | Reopen the most recently closed tab (up to ten remembered) in its column, cursor back on its row |
| `tab.lock_toggle` | — (tab right-click menu) | Lock/unlock a tab (`{"tab": id}`, or the active tab): a locked tab cannot close, and navigating it opens the destination in a new tab beside it. Not persisted across restarts |
| `tab.next` / `tab.prev` | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Wraps |
| `select.toggle` | `Insert` | Toggle, then advance |
| `select.toggle_size` | `Space` | Toggle; on a directory also computes its size (async; cached on the listing; cancel on navigate) |
| `select.pattern` / `_deselect` | `Num +` / `Num -` | `{"pattern":"*.txt"}` |
| `select.invert` | `Num *` | |
| `select.all` | `Ctrl+A` `Ctrl+Num +` | |
| `select.clear` | `Ctrl+Num -` (and pointer; desktop `Esc`) | Clear every mark in the active tab, filtered-out ones too; the cursor stays. What a plain click on pane background runs, and what desktop `Esc` in a pane list runs once no empty filter bar, Type-to-Jump prefix or quick filter is left to clear |
| `select.range_up` / `.range_down` | `Shift+Up` / `Shift+Down` | Inclusive keyboard range from the core-owned anchor, added to the pre-gesture marks so Insert/Space marks survive (TC; the shipped Shift and `Ctrl+Shift` chords both send `{"additive":true}`; a bare dispatch or `{"additive":false}` replaces visible marks) |
| `select.range_first` / `.range_last` | `Shift+Home` / `Shift+End` | Range to the first/last visible row; additive like Shift+Up/Down |
| `select.range_page_up` / `.range_page_down` | `Shift+PgUp` / `Shift+PgDn` | Range by the frontend-injected viewport height; additive like Shift+Up/Down |
| `select.range_to` | — (pointer) | `{"index":N,"additive":false}`; Shift-click replace / Ctrl+Shift-click add |
| `select.context_prepare` | — (pointer/menu) | Capture the marked batch, or the pointed row alone when unmarked; prints `context-scope: <json>` from `quickthorn-cli workspace exec`. Pair with `select.context_validate`. `{"folder":true}` captures the current folder instead (no index, marks untouched; the scope carries `folder`), which stays valid until the tab, path or listing changes |
| `select.context_release` | — (menu closed) | `{"token":N}`; end the matching menu scope after dismissal or action. Marks and cursor stay in place. A stale or unknown token changes nothing |
| `shell.open_terminal` | `F9` | Open a platform terminal with cwd = active pane path (local OS only); override with `QUICKTHORN_TERMINAL` || `file.copy_same_folder` | `Shift+F5` | UI entry-point: the frontends open the Copy dialog from `{"PrepareTransfer":{"operation":"Copy","same_folder":true}}`, whose draft names the one chosen item's own path, or the pane's folder for several |
| `file.copy` / `file.move` | `F5` / `F6` | Submit the chosen paths to the other pane, as a job. Optional `{"destination":{"pane":…,"tab":N,"path":"…","source_id":N?,"row":{"index":N,"generation":N,"entry_token":"…"?}?}}` is a captured drop target (the same shape as `ImportFiles.destination`): a real child directory row targets that child; no row, or a file or symlink row, targets that pane's folder; the `..` row, a changed tab/folder/listing, a replaced row or the active pane itself refuses with no job |
| `file.pack` | `Alt+F5` | `{"name":"…"}` selects the [format](user-guide.md#archives) by extension. Packs chosen paths into a new archive in the other pane. For AES-256 ZIP, supply `encryption` with method `aes256` and `encrypt_names: false`, plus the write-only `password` through stdin. |
| `archive.unlock` | Unbound | `{"archive":"…","password":"…"}` on workspace stdin. Verify and remember a password for the absolute archive VPath. Retry the original command afterward. |
| `archive.forget_passwords` | Unbound | Clear remembered archive passwords in the current workspace. |
| `file.unpack` | `Alt+F9` | `{"dest":"…"?,"each_to_separate_subdir":bool?,"preserve_paths":bool?,"filter":"…"?,"conflict_policy":…?}`; extract the chosen archives as one job, into the other pane's directory unless `dest` is given. Member paths stay inside the destination; a non-archive source refuses the whole batch before any write. Undoable |
| `file.archive_test` | `Alt+Shift+F9` | Verify the chosen archives without extracting; answers `JobQueued`. The bounded report (members checked, typed failures) is on the job's transfer detail. Preserves undo and redo. ISO and RAR report unsupported |
| `file.rename` | `Shift+F6`, `F2` (desktop; the terminal variant keeps `F2` for Jobs) | `{"name":"…","index":N?,"generation":N?,"source_id":N?,"pane":…?,"tab":N?,"entry_token":"…"?,"find_capture":…?}`; Directory row identity selects the captured native row under one validation lock. Optional `find_capture` addresses a captured fed Find hit in its own parent even after cursor movement. Omitted identity keeps historical cursor-source/active-tab-destination behavior. Desktop uses inline Directory identity; TUI dialogs supply the displayed source capture. `file.multi_rename.*` keeps its preview dialog |
| `file.copy_path` | unbound by default; `Ctrl+P` under the `vanilla-tc` preset (see § Keymap customization) | Resolve the cursor entry's path (`Query::CursorPath` reads the same resolution); refuses if nothing is under the cursor. Palette-reachable; rebindable like any other command. Phase 7 — registers the command `ARCHITECTURE.md` §7.2 promises exists, but does not close it: the handler resolves and discards the path, no frontend consumes `Query::CursorPath` to write it anywhere, and no chord is bound by default because binding one would be a keystroke to nothing |
| `file.mkdir` | `F7` | `{"name":"…"}` — a name or a relative path (`a/b/c` or `a\b\c`) creating every missing folder in one job; absolute, `.`/`..` and empty segments refuse with `InvalidPath` |
| `file.create` | `Shift+F4` | `{"name":"…","open_in_editor":bool?}`; empty file in the active pane, optionally launching the F4 editor after clean local publish (defaults to `tools.open_created_file_in_editor`, `false`) |
| `file.edit` | `F4` | `{"path":"…"}?`; open a local OS path using attached `tools.editor`, `VISUAL`, `EDITOR`, then Windows `notepad.exe`, macOS `open -e`, or Linux `xdg-open` (cursor file if path omitted); remotes/archives refused |
| `file.multi_rename.preview` | `Ctrl+M` | `{"search":"…","replace":"…","counter_start":N,"counter_step":N,"counter_width":N,"case":"none\|upper\|lower\|title"}` — live preview on chosen paths; no writes |
| `file.multi_rename.apply` | — | Same rules as preview; one MultiRename job; adds one step to the workspace-global undo list |
| `file.redo` | `Ctrl+Y`, `Ctrl+Shift+Z` | Apply the most recently undone file operation again, as one ordinary queue job with the same safety checks as undo. Any new file operation clears what can be redone. Refuses with typed `RedoEmpty`, `RedoBusy`, `RedoUnsupported` or `RedoStaleState` |
| `file.undo` | `Ctrl+Z` | Undo the latest completed safe file job globally, independent of pane focus. Supports copy, move, rename/multi-rename, create, mkdir, pack, unpack, and exactly restorable trash; runs one ordinary reverse job. Refuses empty/spent, busy, unsupported, stale/changed, and colliding state without force-overwrite |
| `file.multi_rename.undo` | — | Compatibility alias: delegates to global undo only while the newest undo step is that multi-rename job; refuses when there is no such step, a newer step is on top, or work is busy, and never undoes an unrelated action |
| `file.trash` | `F8` / `Delete` | Move chosen paths to the OS trash (recoverable); refuses an unconfirmed call with a typed error naming the target(s) while `[safety] confirm_trash` is on (the default, governed independently of `confirm_permanent_delete`) — see the settings row above and §2's "`trash` asks too" note. A target that cannot resolve an OS path (archive members, most remotes) always asks and, once confirmed, is permanently deleted via the provider instead (ADR-0029) |
| `file.delete_permanent` | `Shift+Delete` | Recursive and unrecoverable, which is why the id says so; refuses an unconfirmed call with a typed error naming the target(s) while `[safety] confirm_permanent_delete` is on (the default) — see the settings row above and ADR-0058 |
| `file.open_system` | — (document card button) | `{"path":"…"?}` — hand a local file to the OS default handler, detached (cursor file if `path` omitted); refuses without spawning for a non-OS-mapped path (remote/archive) or a missing target |
| `file.activate` | `Enter` | Optional `{"index","generation","source_id","pane","tab","entry_token"}` like `select.context_prepare`; with `entry_token` a row that moved since render is followed, and the parent row checks only `source_id`. Current row if omitted. Directories / synthetic parents / allowlisted archives navigate once; a platform-runnable launches; an ordinary local file reuses `file.open_system`. Unrelated marks are not opened. Stale click, missing path, missing handler, permission/spawn failure, unsupported runnable, or a non-OS-mapped remote/archive member: typed refusal, no spawn. See the runnable matrix below. |
| `hotlist.add` / `hotlist.go` | — / `Ctrl+D` | Add a captured folder, a typed record, or (`both_panes` with `expected_revision`) both panes' folders as a pair, returning persisted ID/revision/changed/Undo. Go by stable ID (a pair takes `pair_mode`/`swap`; `side` only picks a destination), or legacy name only when unique; captured pane/tab/route guards apply. Desktop opens Favorites & folders |
| `hotlist.fold_groups` | — | Fold or unfold groups in the pickers: `{"folded":bool,"group_ids":["…"]}` or `{"folded":bool,"all":true}`, never both. Remembered on this machine; favorites and their revision do not change. An unknown group is refused |
| `hotlist.edit` / `.remove` / `.reorder` / `.group_save` / `.group_remove` / `.group_reorder` / `.undo` | — | Typed `mutation` plus required `expected_revision`. Metadata only; stale revisions and alias/slot conflicts refuse without changing disk folders |
| `hotlist.open_group` / `hotlist.undo_open` | — / — | Open a favorites group as at most 16 tabs in the invoking pane (`{"group_id","context"?,"accept_truncation"?}`) / close what the last pair or group activation opened. No default chord (Ctrl+Z stays file Undo); see *Favorite places* in §3 |
| `hotlist.refresh` / `.manage_open` | — | Explicit store reload / desktop manager entrance; normal cached queries perform no store reads |
| `hotlist.relocate` | — | Confirm a moved or renamed folder in Favorites with `{"id","token","choice","expected_revision"}`; `choice` is `update_and_open` or `open_once`. Only available with an unexpired offer in this workspace; no default binding |
| `hotlist.import.preview` / `.apply` / `.cancel` / `hotlist.export` | — | Shared favorites interchange: source preview, revision-bound atomic apply, cancel and portable/GTK export. Desktop manager provides the wizard; TUI directs to CLI. See [grammar, result records and Undo](#favorites-import-and-export) |
| `hotlist.project_reload` | — | Reload project places for both panes, bypassing the session cache; no arguments |
| `hotlist.project_show_file` | — | Captured-pane `context`; navigate to the project's `.quickthorn` and focus `places.toml`, including an invalid file |
| `hotlist.project_add_favorite` | — | Captured-pane `context` plus opaque project `id`; save an independent personal favorite or reveal the existing same-target favorite unchanged |
| `folders.resolve` / `.open` / `.complete` / `.cancel` / `.recent_clear` | — | Pick-only resolution, captured activation, asynchronous local completion, exact intent cancellation and session recent clearing; see below |
| `palette.open` | `Ctrl+P` | UI entry-point no-op; desktop opens the command palette (`Query::Commands`, fuzzy filter, execute on confirm) |
| `queue.panel_open` | — (terminal variant: `F2`) | UI entry-point no-op in core; `quickthorn-tui` executes it and opens the full-screen bounded job panel |
| `queue.retry_failed` | — | `{"job":N}`; submit a new linked job with the finished job's recorded failed items. The reply is the same `RetryFailed` outcome as `Command::RetryFailed`. A refusal (not finished, not in History, nothing to retry, details unavailable, unsupported operation) is a successful reply with `Refused` and submits nothing. Use `Command::RetryFailed` for a dry run |
| `queue.reveal` | — | `{"job":N,"which":"source"\|"destination","pane":"left"\|"right"?}`; open the folder of a finished job's first source, or of its counterpart where the job wrote it, with the cursor on the item. Source uses the active pane and destination the other pane unless `pane` is given. The selection is unchanged. A missing item opens the nearest existing folder; an unavailable location is refused and no pane changes |
| `find.start` | `Alt+F7` | `{"name":"…","content":"…"?,"root":"…"?}` plus the typed criteria fields (`scope`, `roots`, `name_mode`, `name_target`, `name_match_case`, `content_mode`, `content_match_case`, `content_whole_word`, `extension_groups`, `modified`, `hidden`, `exclude_files`, `exclude_folders` — see "Typed criteria") — recursive find; results via `query find`; a refused criterion fails `InvalidFindCriteria` naming the field |
| `find.cancel` | — | Cancel the active find session |
| `find.jump` | — | `{"session":S,"hit":H}` (stable hit id from `query find-results`; a replaced session is `StaleFindSession`, an unknown id `FindHitOutOfRange`) or legacy `{"index":N}` (discovery order of the unfiltered session — the same number as the hit id — whatever `find.refine` shows); omitted → the active fed tab's hit, else the result cursor. Opens the hit's parent in the active pane and places the cursor; moves the result cursor to the hit |
| `find.refine` | — | `{"session":S?,"filter":"…"?,"sort":"discovery\|name\|size\|modified"?,"descending":false?}` — replace the Find dialog's result view: case-insensitive text matched against each hit's name and full path (`;` alternatives, `*`/`?` wildcards), sort with ties by hit id. Filters/sorts every collected hit, never one window, without another walk; omitted fields reset. Show in pane (`find.feed_to_listbox`) still feeds every collected hit |
| `find.set_cursor` | — | `{"session":S,"hit":H}` — move the result cursor to a hit by id (it stays on that hit through sorts, filters and incoming hits) |
| `find.feed_to_listbox` | — | Select same-directory hits in the active pane (MVP) |
| `find.saved.save` | — | `{"name":"…","criteria":{…find.start args…},"overwrite":false?}` — store criteria under a name without running them (see "Saved searches"); `SavedSearchNameTaken` / `SavedSearchNameInvalid` / `SavedSearchLimitReached` / `InvalidFindCriteria` refuse before anything is written |
| `find.saved.rename` | — | `{"name":"…","new_name":"…"}` — rename a saved search (`SavedSearchNameTaken` when another entry has the new name) |
| `find.saved.delete` | — | `{"name":"…"}` — delete a saved search; a running search keeps running |
| `find.recent.clear` | — | Empty the recent-searches history (see "Recent searches"); recording stays as set and the running search is untouched |
| `find.close_results` | — | `{"tab":N}?` — return that tab (either column, active or not; omitted = the active tab) from find results to its own folder listing, keeping cursor/selection/filter/sort/history and the search. Does nothing on a tab not showing find results; an unknown tab id is refused (`UnknownTab`). Commands palette only — no default chord |
| `view.open` | `F3` | `{"path":"…"?,"mode":"text\|hex\|image\|auto"?}` — open viewer (cursor file if path omitted); results via `query view` |
| `view.close` | — | Drop the active viewer session |
| `view.set_mode` | — | `{"mode":"text\|hex\|image\|auto"}` — switch mode on the open session |
| `view.goto` | — | `{"offset":N}` — scripting window offset (text line or hex row index) |
| `view.search` | — | `{"target":"view\|quick-view"?,"needle":"…","match_case":false?,"anchor_line":N?}` — start bounded background literal text search; omitted target is F3 |
| `view.search_next` / `.search_previous` | — | `{"target":"view\|quick-view"?,"wrap":false?}` — move relative to the active match and report a requested boundary wrap |
| `view.search_clear` | — | `{"target":"view\|quick-view"?}` — clear that viewer target's criteria/result; omitted target is F3 |
| `view.goto_line` | — | `{"target":"view\|quick-view"?,"line":N}` — publish a navigation target after proving the one-based text line exists |
| `view.quick_search_open` | `Ctrl+Shift+F` | Validated desktop entry: succeeds only while Quick View has a searchable text session; Ctrl+F remains `ui.quick_filter_open` |
| `view.quick_toggle` | `Ctrl+Q` | Toggle quick-view overlay (inactive-pane preview of active cursor); results via `query quick-view` |
| `connections.list` / `.save` / `.delete` / `.connect` | — | Saved SFTP remotes (ADR-0040); see § Saved connections |
| `connections.create` / `.update` / `.rename` / `.forget` | — | Stable-ID saved records (design decision 1); the nickname commands above stay adapters |
| `connections.attempt.begin` / `.cancel` / `.open` / `.retry_save` / `.retry_keychain` / `.retry_listing` / `.retry_open` | — | One bounded attempt coordinator (design decision 2); observe via `query connection-attempts` |

`palette.open`, `nav.history_list`, and `panel.drive_menu` are successful UI
entry-point no-ops so the desktop can open overlays (and `quickthorn-cli` can prove
dispatch without a window). Alt+F1/F2 opens the locations overlay; confirm
navigates via **`locations.open`** (list via `Query::Locations` / `query locations`).
Unknown or registered-but-unattached ids still **fail closed**.

**`file.activate` runnable matrix** (classification happens on activation, never
while listing). Exact paths only — no shell-string interpolation. Success means
the OS accepted the spawn, not that a window appeared.

| OS | What launches | Evidence on this change |
| --- | --- | --- |
| Linux | Regular file with execute permission and a supported shebang or native binary. cwd = containing directory. argv = that path only. | Native Linux: `quickthorn-cli` `file_activate_product` (PATH-hijacked `xdg-open` + on-disk marker script) and desktop Playwright XTEST double-click/Enter on `DISPLAY=:0` (`pane-item-activation.spec.ts`). Windows/macOS native input was not run here. |
| macOS | `.app` bundles via `open`; POSIX executables as on Linux. | Compile + unit-tested command construction. Not natively run here. |
| Windows | `.exe`, `.com`, `.bat`, `.cmd`, `.msi` as the process image (CreateProcess / `Command::new(path)`), not `cmd /C start`. | Compile + unit-tested command construction. Not natively run here. |

POSIX refuses Windows scripts (`.bat` / `.cmd` / `.ps1` / `.vbs` / `.wsf`), a
macOS `.app` on a non-macOS host, an empty shebang, and Windows interpreters in a
shebang. Remote VFS paths and archive members have no OS mapping and refuse
without spawning. `file.open_system` still means association-open only.

**The `file.*` commands are registered, bound and wired** (trash in Phase 3C; create in Phase 3D;
pack in Phase 4), and they do not all read the same thing. `file.copy` and `file.move` act on
the *chosen paths* — everything selected, or the entry under the cursor when nothing is — and
take the **other** pane's directory as the destination. `file.pack` uses the same chosen-path
rule and other-pane destination. Its `{"name":"…"}` argument selects the archive
format by extension. `file.trash` and `file.delete_permanent`
take the same chosen paths and have no destination at all. `file.multi_rename.preview` and
`file.multi_rename.apply` also act on the chosen paths (rules in the JSON argument).
`file.rename`, `file.mkdir` and
`file.create` take a `{"name":"…"}` argument and act in the **active** pane: `rename` moves the
entry under the cursor to that name beside itself, ignoring the selection entirely, and
`mkdir` / `create` read neither cursor nor selection. So `Shift+F6` renames in place; it does
not rename into the other pane, which would be a move. `Shift+F4` creates an empty file and
optionally launches the F4 editor after a clean local create (controlled by `open_in_editor` or
`tools.open_created_file_in_editor`, off by default).

`file.rename` additionally accepts the captured row identity that the desktop's **inline editor**
sends: `index`, `generation` and `source_id` select the captured row rather than the live cursor, and
a capture whose listing moved on is refused with a typed error instead of renaming whatever now sits
there. `pane` and `tab` are scope checks only — supplying them alone does **not** select a row.
Omitting all three selecting fields and `find_capture` keeps the historical cursor-entry meaning above.
The TUI's name dialog supplies captured Directory or Find ownership. **Single rename is inline in the desktop** (the row's filename cell);
**batch rename keeps its preview dialog** — `file.multi_rename.preview` / `.apply` are unchanged,
and marks never turn a single rename into a batch.

The inline editor also sends `entry_token`: core's **opaque object-identity token** for the row
(`Row::entry_token` in a listing window, echoed back by `Query::RenameTargetValidate`). It is what
separates "the same row" from "a different object now sitting at the same index with the same name"
— a freed listing slot is recycled by the next insert, so a position and a basename are not
identity. Core checks the token under the same lock hold that resolves the row, so a slot recycled
between the editor's own refresh check and the dispatch refuses with `ContextScopeStale` instead of
renaming the replacement. A frontend never parses the token; CLI callers may omit it for historical
index/generation/source behavior, while the TUI Directory dialog supplies it. Core copies the native
basename in that same lock hold, so a lossy display alias cannot redirect captured rename.

The new basename is validated the same way for every entry point, and two of those rules are
cross-platform decisions rather than platform facts:

- **`\` is always refused**, including on Linux and macOS where it is a legal filename character.
  It is a path separator on Windows, and one product needs one name grammar — a name that works on
  one build and is refused by another is a portability trap. `report\final.txt` therefore refuses
  with `InvalidPath` on every platform even though Linux could store it.
- **Whitespace-only names are refused; surrounding whitespace is not.** `" x "` is a legal
  (intentionally padded) filename and renames fine; `"   "` names nothing a person can find again.
  The asymmetry is deliberate.

Also refused on every platform: empty, `.`, `..`, any `/`, and interior NUL.

A copy, move, trash or delete dispatched with nothing chosen is refused rather than treated as
"everything in this directory" — a `copy` that read an empty selection as "the whole directory"
is a mistake nobody recovers from. Most keystroke file ops submit under the `ask` conflict
policy, because a keystroke has no place to carry one and the frontend that pressed the key is
exactly the caller that can answer a parked job. **Exception:** `file.create` submits under
`fail`, so an existing name never opens the conflict card. A non-interactive caller sends
`SubmitJob` and states its own policy.

`F8` and `Delete` bind to `file.trash` (Phase 3C): recoverable delete through the OS trash /
recycle bin, refused unless confirmed while `[safety] confirm_trash` is on (the default, since
`confirm-trash-delete`; see §2's "`trash` asks too" note). `Shift+Delete` stays on
`file.delete_permanent` — permanent and recursive, and, since
Phase 7 (ADR-0058), refused unless confirmed while `[safety] confirm_permanent_delete` is on (the
default; see §2's "`delete` requires `--yes`" note) — and says "permanent" in both its id and its
title so neither the palette nor a keymap can offer it as the recoverable one. Trash that the OS
trash port itself refuses (a real OS-backed path the platform declines) fails the item closed, with
no fall-through to permanent delete (ADR-0025); a target the OS trash cannot even address at all —
`to_os_path` reporting `Unsupported`, e.g. an archive member — is the one case that does fall
through to a permanent `VfsProvider::delete`, and that fall-through always asks first regardless of
`confirm_trash` (ADR-0029).

**The desktop shell and `quickthorn-cli workspace` both dispatch them.** The shell resolves the
chords and forwards file/job commands through the attached engine (§6). A scripted `workspace`
session attaches a queue of its own the same way — see §3's "Pressing F5 from a shell". That is
the path that turns *what the pane was showing* into *these files*, and P2 is why it exists: the
`copy`/`move`/`trash`/`queue` subcommands in §2 reach the same engine, but they carry their sources and
destination as arguments, so they never touch the selection, the cursor or the pane geometry.

---

## 5. Performance

```bash
cargo run --release -p quickthorn-cli --features dev-fixtures -- bench --check
```

Generates a 100 000-entry tree and measures enumerate, re-sort, and filter-keystroke against the
budgets in [ARCHITECTURE.md](ARCHITECTURE.md) §3. `--check` exits non-zero if a budget is
breached, scaled by `QUICKTHORN_BENCH_MULTIPLIER` (CI uses `3`, because shared runners are noisy).

```bash
quickthorn-cli bench --folder-tree
```

Measures a wide tree expansion, a deep reveal and a 256-row window. It also
compares pane listing with the tree off and shared. Debug builds can exercise
the benchmark. Use a release build for timings; results are in
[benchmarks.md](benchmarks.md#folder-tree).

⚠️ **Measure on a quiet machine.** Background load easily doubles these numbers — see
[benchmarks.md](benchmarks.md) for the methodology, and note that the strict budgets currently
want re-verifying on an idle host.

---

## 6. The desktop shell

There is a window now. It is a **file manager** with a durable operation queue.
For the shortest path to open it, see [Quick start](#quick-start--see-the-current-product).

```bash
# once, and whenever the frontend changes
cd apps/quickthorn-desktop/frontend && npm ci && npm run build

# then, from the repo root
cargo run --release -p quickthorn-desktop -- /some/directory   # defaults to the working directory
```

The CLI workspace command gateway accepts the unit commands `"PauseAllJobs"` and `"ResumeAllJobs"`, and a move such as `{"MoveQueuedJob":{"job":7,"target":4}}`. Both IDs must still be waiting in the same live workspace. Query the Active queue window to see admission order. These commands do not change another process’s queue or approve recovery.

Queue directory: platform data dir `…/queue` by default, or set `QUICKTHORN_QUEUE_DIR` to a full
override (see `apps/quickthorn-desktop/.env.example`). Opening the shell attaches one engine,
recovers the journal, and **does not** auto-resume abandoned work — show-and-wait until you
Resume / Resolve in the Queue drawer (or `quickthorn-cli queue recover --resume`).

**Session restore:** on open the shell attaches `data_dir()/session.toml` (or
`QUICKTHORN_SESSION_FILE` for a full path override — same shape as `QUICKTHORN_SETTINGS_FILE`).
A missing file opens both panes on the launch root; an existing file restores the
last panes/tabs. A **local** tab whose saved directory is unreachable opens on the
launch root instead, and comes up with **no cursor and nothing selected** — the saved
cursor and selection are names scoped to the directory it could not open, so they are
dropped rather than matched against whatever shares those names on the launch root
(ADR-0054). A **known remote** tab that cannot open stays Unavailable on that
destination; it does not become a local folder at the same path. Local and catalogue
tabs become usable without waiting for remotes. Opted-in reconnects run through the
attempt coordinator; a live remote listing is published only after that provider is
ready. `/remote/sftp` is reserved for registered remote providers during restore, so
a missing remote cannot open local data at the same path. The shell stays bootable;
startup issues appear as one dismissible count summary, with per-record reasons in
Saved connections and Settings → General. ADR-0091's reconnect-before-snapshot
ordering is amended in product by [ADR-0115](adr/0115-reconnect-before-live-remote-listing.md). Corrupt/unsupported
session files soft-fail to defaults and stay bootable. Shutdown flushes the attached store (errors are logged). Headless product
loop: `openspec/changes/archive/2026-08-04-phase-2b-ii-session-restore/scripts/e2e-session-restore.sh`
(`SESSION_RESTORE_OK`).

**Window placement:** the desktop reopens on the monitor, position and size it was
closed at, maximized if it was. The placement is a small file beside the session file
(`session.window.json`, so `QUICKTHORN_SESSION_FILE` moves both), written half a second after the
window stops moving and again on close. If the monitor is gone the window opens centered on
the primary one, and a window that no longer fits is shrunk and moved on screen. Delete the file
to go back to the default size. On Wayland apps cannot choose their position, so only
the size and the maximized state come back. Automated runs (`QUICKTHORN_UI_AUTORUN`) ignore it.

**Favorites (directory hotlist):** the desktop loads `data_dir()/hotlist.toml`, or the full
path in `QUICKTHORN_HOTLIST_FILE`. `Ctrl+D` opens the picker; **Add current folder** saves
immediately, and saved entries remain available after restarting the app. A
bad hotlist file does not block browsing; its exact load error appears with
the other configuration diagnostics.

The picker renders one bounded outline from Rust, with Favorites, Recent, Open
tabs, Project and Suggested views, explicit native/relative/remote paths, current/new/other/other-new
tab actions, Copy path and stable quick keys. The manager protects dirty drafts
and uses expected store revisions. The desktop checks external store metadata
once per second outside its workspace mutex and emits `quickthorn://favorites` as a
query invalidation; picker search itself never rereads storage or probes a provider.
CLI hosts use explicit `hotlist.refresh` for external edits. API crate 0.2.0
introduces these breaking paged Hotlist/record shapes; all bundled consumers
and the committed public schema change together, without transport negotiation.

Headless example, piped to `quickthorn-cli workspace --root <root>`:

```text
query-api {"FolderContext":{"pane":"left"}}
exec hotlist.add
query hotlist {"offset":0,"len":50}
query folders {"text":"src","source":"favorites","offset":0,"len":50}
exec folders.resolve {"favorite_id":"<id from hotlist>"}
exec folders.recent_clear
```

`folders.resolve` also accepts explicit `path` with captured `context`, or a
typed `target`, and returns `FolderDestination` without changing panes, tabs,
selection, history, recents or connections. `folders.open` takes unique `intent`,
captured `context`, `destination`, and `mode` (`current`, `new_tab`, `other`,
`other_new_tab`, `switch_tab`). Poll `FolderOpen` by intent until terminal;
remote acceptance is distinct from the pane's eventual listing outcome.
`exec` settles pending folder opens; `exec-nowait` returns their initial receipt
so cancellation and stale-response loops can be driven explicitly.
`folders.complete` takes intent/generation/text/context/len, runs local I/O
outside the workspace lock (4,096 scanned entries / 200 rows / eight pending
workers maximum), and exposes incomplete coverage. `folders.cancel` addresses
that exact intent. Cancelled workers retain their permit until their I/O exits.
`Favorite` reads one saved ID even beyond the current manager page; raw Hotlist
filtering preserves separate legacy same-target aliases that FolderSearch merges.

### Favorite relocation CLI loop

Use one interactive `quickthorn-cli workspace --root <origin>` process for both the
missing-favorite activation and its confirmation. Add explicit `--hotlist-store`,
`--settings-store` and `--session-store` paths for an isolated experiment. Saving
or successfully opening a literal local favorite captures identity on a supported
volume; allow the background state write to complete before renaming its folder
externally. Keep the workspace open. Then send these directives, substituting
values from its actual responses rather than replaying tokens from a transcript:

```text
query hotlist
exec hotlist.go {"id":"<saved favorite ID>","intent":"rename-check","mode":"new_tab"}
```

The `folder-open:` response can be `status:"failed"` while carrying
`relocation.status:"offered"`, the candidate, token and expiry. This is an offer,
not navigation. Normal `exec hotlist.go` settles its initial Pending result
before printing. With `exec-nowait`, poll `FolderOpen` using that activation's
intent until the offer arrives. Query Hotlist again for its current `revision`, then confirm in
that same process with the returned token and ID:

```text
query hotlist
exec hotlist.relocate {"id":"<same ID>","token":"<returned token>","choice":"update_and_open","expected_revision":"<current revision>"}
```

`favorite-relocation: status:"updated"` carries a committed `mutation` (new
revision and ordinary Undo token) separately from its nested `open`. If that open
is pending, poll its returned intent until terminal, then inspect its actual tab:

```text
query-api {"FolderOpen":{"intent":"<nested open intent>"}}
query-api {"ListWindow":{"tab":<returned tab>,"offset":0,"len":50}}
query hotlist
exec hotlist.undo {"expected_revision":"<mutation revision>","mutation":{"kind":"undo","token":"<mutation Undo token>"}}
```

Wait for a complete listing and check its rows; Saved alone does not prove that
opening succeeded. Undo restores the saved target without moving the real folder.
For **Open once**, obtain a fresh offer and use `"choice":"open_once"`; metadata
bytes/revision and favorite health/identity stay unchanged by that confirmation.
Offer and Undo tokens belong to this process and must be echoed unchanged; they
are not reusable shell arguments for a new workspace. A fresh workspace can
independently query the persisted target and cached observation after a write.

The executed Windows/Linux CLI transcripts
prove candidate listing contents, captured new-tab/other-pane modes, persisted
target, Undo and fresh-process state. Their tokens and temporary paths are
redacted, so they are evidence rather than scripts to paste. Negative outcomes
include Trash, not found (possibly limited coverage), ambiguous, unavailable or
different volume, timed out and busy. None authorizes automatic repair. See the
[user flow and platform limits](user-guide.md#favorite-health-and-moved-folders)
and [sidecar contract](favorite-state.md). Hotlist health/identity observations
are cached past results; querying them does not probe current availability.

### What works

- Two panes, each with its own tab strip over real directories. Each native tab-label control
  activates its opaque tab directly; its separately named ✕ closes without first activating it
  (`Ctrl+Shift+W` closes the others in the active pane). Right-clicking a tab offers Lock/Unlock,
  Duplicate, Close, Close Other Tabs and Reopen Closed Tab (`Ctrl+Shift+T`)
- A virtualized file list: a 100k-entry directory costs the frontend the same as a 10-entry one
- Each pane has live Name/Ext/Size/Modified sort buttons, typed provider/breadcrumb
  chrome, an honest Location strip, and a live quick-filter input. `Ctrl+F`
  focuses that input; `Escape` commits an empty filter, refreshes, and returns
  focus to the pane's row scroller. Lifecycle and match counts come from the
  exact displayed bounded `WindowResult`; pane chrome carries no total
- Directories first, in their own colour; cursor and selection rendered from core
- The §7.1 navigation and selection keys — every chord is resolved by `quickthorn-core`, not by the
  frontend. **Parent directory:** `Backspace` or `Ctrl+PgUp` (there is no clickable `..` row yet)
- The list scrolls to keep the cursor visible when you move with the keys
- The mouse works like TC: click places the cursor (clicking the inactive pane switches to it
  first), Ctrl-click toggles a row, Shift-click selects the inclusive cursor-to-row range,
  Ctrl+Shift-click adds that range, and double-click enters a directory. Entering a directory
  lands the cursor on its first row; going back to the parent lands it on the directory you came
  from. The frontend forwards indices and modifier intent; core remains the owner of cursor and
  selection state
- A visible, accessible pane separator supports pointer dragging and focused
  Left/Right/Home/End/Enter resizing, clamps the split to 25–75%, and persists a final value on
  completion. It restores the typed setting before the pane grid renders; a write failure stays
  visible in the status area without collapsing or disabling the live panes
- Live refresh: change a directory underneath and the panel updates without being asked
- **File operations and the queue UI:** `F5`/`F6` open Copy/Move requests; confirmation submits
  through the attached engine. `Shift+F6`/`F7`/`Shift+F4`/`F8`/`Delete`/`Shift+Delete` also use
  that engine; `F8`/`Delete` trash, `Shift+Delete` deletes permanently,
  `Shift+F4` creates an empty file (`file.create`, Fail on collide). One global activity band sits
  outside both panes above the function-key bar: idle, one detailed row, two compact rows, or a
  featured row plus state counts. Idle labels the disclosure **History**; with unfinished work it
  is **Queue N**. Queue opens the Active-first drawer (the drawer replaces the band while open);
  History is a separate newest-finished-first tab. **Details** is a separate dialog — Close or
  Escape leaves work running. A focusable `Ctrl+Z` undo arrow stays on the right. Its
  query-derived label/tooltip names the pending action or why undo is unavailable. Pause /
  resume / recovered resume / cancel / Review and the focused conflict card keep their existing
  addressed commands. File-outcome row bytes are engine-owned; the frontend does not infer a
  row's bytes from the current item. User-facing limits and acknowledgement semantics:
  [user-guide.md](user-guide.md) File operations.
- **File drag and drop:** drag a rendered file or directory row to the opposite pane's current
  directory. Normal and Ctrl-modified drops copy; Shift-modified drops move, and Ctrl wins when
  both are held. An existing selection wins over the dragged row. When the selection is empty,
  the dragged row is used. F5/F6 open an editable transfer request dialog and start only after
  confirmation. Drag and drop submit directly without opening that dialog. A drop on a real child
  directory row targets that child; background or an ordinary file row targets the pane's current
  directory. The `..` parent row refuses, and a target that changed before the drop refuses
  instead of falling back to the pane. Native sources are captured once when the drag begins;
  changing the destination tab or directory before drop refuses the import. OS-accessible files
  can be dragged into another application; cancellation never deletes the source. External
  file drops queue a copy into the hovered pane, including when Shift is held. Remote and archive
  sources retain internal drag behavior without an implicit download. Same-pane drops do no work
- **The desktop file clipboard:** `Ctrl+C` / `Ctrl+X` / `Ctrl+V` copy, cut and paste files
  through the OS clipboard using the selection, or the cursor row when nothing is selected.
  Paste queues the transfer into the directory that was active when it was invoked; text inputs
  keep their ordinary text shortcuts. A Cut removes nothing until its pasted move runs, and
  repeating Paste returns the already-consumed job instead of starting a second move. Native
  handoffs need OS-accessible paths, so archive members and unsupported remote files must be
  copied locally first
- **Properties, Open With, Copy Path and Copy Names:** `file.properties`, `file.open_with`,
  `file.copy_path` and `file.copy_names` are in the right-click menu and the command palette;
  only `file.properties` has a default chord (`Alt+Enter`). `file.properties` asks the operating system for its own Properties
  window for the chosen files, and falls back to Quickthorn's bounded dialog — with the reason printed
  in it — when an entry has no OS path, the set exceeds the platform's 32-item bound, or the
  route is not reachable. The decision is all or nothing: one archive member or remote entry
  sends the whole set to Quickthorn's dialog, and nothing is dropped or split off to make the system
  window apply. Quickthorn never owns, positions or closes the system window. Properties' fallback and
  Open With capture their files when the dialog opens —
  later selection changes and navigation do not move them — read metadata only on request, and
  mark fields the system could not answer `Unavailable` rather than `0` or the Unix epoch. The
  Open With dialog offers both the discovered installed applications and a typed executable
  path, matching `ApplicationChoice`'s `Installed` and `Executable` variants; the typed value
  crosses as one structured argument and is never shell-parsed. Copy
  Path writes each file's OS-accessible location (or its Quickthorn path when the provider has none)
  and Copy Names the exact filenames, one per line; both are plain text, so neither needs a
  native file handoff
- File-type icons use the system theme, resolved from visible names only for ordinary
  types, deferred and bounded, with immediate generic and bundled fallback artwork.
  Windows native RGBA pixels composite legacy monochrome `hbmMask` transparency when
  `hbmColor` carries no alpha channel and are encoded as PNG before webview delivery;
  dimensions and byte lengths are validated first. Unregistered Windows extensions
  whose shell lookup returns only `SIID_DOCNOASSOC` report absence so Quickthorn shows its
  bundled category artwork (including executable, binary/data, config, and shortcut
  marks) instead of a blank white sheet. Appearance differs by platform and installed
  theme. Listing reads no file contents, loads no thumbnails, and performs no per-file
  association lookup. For visible local rows matching the self-iconized allowlist
  (`.exe`/`.lnk`/`.ico`/`.cur`/`.ani`/`.scr` on Windows, `.app`/`.icns` on macOS,
  `.desktop` on Linux), a separate bounded worker and 4 MiB `(path, size, mtime, size_px)`
  cache upgrade rows asynchronously via `resolve_embedded_file_icons` after validating
  `(tab, generation)` on the backend (skipping remote mounts, archives, UNC/`DRIVE_REMOTE`,
  and Windows offline/cloud-recall placeholders). Linux uses GIO name-only type guessing
  and a worker-side Freedesktop theme index (GTK's theme API requires the UI thread). The
  per-type platform cache retains at most 2 MiB; desktop per-type requests contain at
  most 32 types (embedded requests at most 16, scheduled in batches of 8).
  Frontend shared results, each pane cache and visible artwork each have a 2 MiB
  string-data budget (with separate 2 MiB caches for embedded icons), counting two bytes
  per character and entry overhead.
  Resident types are reused across panes; eviction allows a new request instead
  of permanently disabling icons. In-flight requests remain coalesced. Standard folders use the loaded directory
  kind and one shared folder-type key; extensionless names retain their exact
  names for type inference. Symlinks keep the bundled link symbol, without
  resolving targets or requesting path-specific folder artwork.
  `ui.icon_size` is `small` (12px), `medium` (14px, default), or `large` (20px), independent
  of `ui.density` and clamped inside the row. Set it in Appearance or with
  `quickthorn-cli settings set ui.icon_size large`; schema version 1 remains compatible
- **A confirmation prompt for `F8`/`Delete` and `Shift+Delete`**, naming the target in full and
  worded for trash vs. permanent delete; dismissing either deletes nothing
- **The Config UI** (§2): theme, keymap editing, tools/viewer and panel/safety settings — all
  keyboard-operable, all writing to the same `settings.toml`/`keymap.toml` the CLI uses
- Your tabs' sort order and hidden-file visibility survive a restart, along with the panes,
  cursor, selection and history

### What does not

- An in-Quickthorn trash pane — recoverability is the OS trash / recycle bin. Command
  palette (`Ctrl+P`), hotlist picker (`Ctrl+D`), and per-pane history UI
  (`Alt+Down`) are wired on desktop; see the command table above.
- Verified native interchange on Windows and macOS. Their clipboard, drag and
  system-Properties adapters compile and are covered by unit tests, but every
  native round trip proved so far — GTK clipboard, real XTest drag gestures
  against an external GTK peer, a real GIO application launch, and the
  `org.freedesktop.FileManager1` Properties handoff against a running desktop —
  was proved on Linux. A Quickthorn Cut marker also does not promise that Finder or
  Explorer will paste it as a move. On macOS the Properties route drives Finder
  through `osascript`, so the first `support()` call may raise the system's
  Automation prompt; an unanswered prompt reports unavailable and Quickthorn falls
  back to its own dialog.
- A guarantee that Properties describes a row you can see. After a `Ctrl+F`
  filter the cursor can still resolve to an entry the filtered view is hiding,
  so Properties — like `F3`, rename and delete, which share the same
  selection-or-cursor capture — can act on a file that is not on screen. Known
  debt (finding F89), deliberately not fixed inside one command.

### Building without Node

`cargo build` works without a JavaScript toolchain: a build script writes a placeholder page when
`frontend/dist` is missing, so someone working on `quickthorn-vfs` never has to install npm. The
placeholder is an **error page** naming what to run — if the window shows it, the frontend was not
built.

### Measuring it

```bash
# Phase 2B-i scroll / R2 / event-path acceptance
QUICKTHORN_UI_AUTORUN=1 cargo run --release -p quickthorn-desktop -- /some/large/directory

# Phase 3B queue product loop (copy settle + conflict resolve + restart handoff)
QUICKTHORN_QUEUE_DIR=$PWD/target/e2e-3b/queue QUICKTHORN_UI_AUTORUN=queue \
  ./target/release/quickthorn-desktop target/e2e-3b/src
# Second open against the same queue dir — abandoned / parked work idle:
QUICKTHORN_QUEUE_DIR=$PWD/target/e2e-3b/queue QUICKTHORN_UI_AUTORUN=queue-restart \
  ./target/release/quickthorn-desktop target/e2e-3b/src

# Phase 2B-ii overlays smoke (palette.open → hotlist.add → Query::Hotlist)
QUICKTHORN_UI_AUTORUN=overlays ./target/release/quickthorn-desktop /some/directory

# Phase 7-iii surface product loops (success tokens from fresh core re-queries).
# Isolate QUICKTHORN_SESSION_FILE (and friends) so a developer session.toml cannot
# restore panes away from the fixture root — same pattern as Playwright e2e.
STORE=$(mktemp -d)
export QUICKTHORN_SESSION_FILE=$STORE/session.toml QUICKTHORN_SETTINGS_FILE=$STORE/settings.toml \
       QUICKTHORN_HOTLIST_FILE=$STORE/hotlist.toml QUICKTHORN_QUEUE_DIR=$STORE/queue \
       QUICKTHORN_CONNECTIONS_FILE=$STORE/connections.toml QUICKTHORN_SAVED_SEARCHES_FILE=$STORE/saved-searches.json
QUICKTHORN_UI_AUTORUN=viewer ./target/release/quickthorn-desktop /some/directory
QUICKTHORN_UI_AUTORUN=quick-view ./target/release/quickthorn-desktop /some/directory
QUICKTHORN_UI_AUTORUN=find ./target/release/quickthorn-desktop /tmp/quickthorn-find-fixture
QUICKTHORN_UI_AUTORUN=multi-rename ./target/release/quickthorn-desktop /tmp/quickthorn-rename-fixture
QUICKTHORN_UI_AUTORUN=connections ./target/release/quickthorn-desktop /some/directory

# Relative perf gate — compare acceptance + viewer-scroll p95 vs committed baseline
# (tolerance max(+25%, +2 ms); one automatic re-run). Does not set QUICKTHORN_UI_TRUST_TIMING.
# Isolates session/settings stores itself.
node apps/quickthorn-desktop/frontend/scripts/check-perf-baseline.mjs --report-from-autorun
```

`QUICKTHORN_UI_AUTORUN=1` opens the window, times 60 windowed queries with the main thread idle, scrolls
600 frames at a fixed rate, prints one machine-readable `QUICKTHORN_UI_RESULT` line, and exits non-zero
if anything structural failed. Frame times are **only** enforced where `QUICKTHORN_UI_TRUST_TIMING=1`
says the host has trustworthy graphics — see [MVP-PLAN.md](MVP-PLAN.md) risk R9, which remains
open. Relative regressions against `apps/quickthorn-desktop/perf-baseline.json` are a separate CI gate
(software-rasteriser baseline; not R9 evidence).

`QUICKTHORN_UI_AUTORUN=queue` / `queue-restart` drive the attached engine through the same command path
as the bridge and print `QUEUE_UI_OK` / `SHOW_AND_WAIT_OK` when the domain side effects hold.

`QUICKTHORN_UI_AUTORUN=overlays` opens the command palette via `palette.open`, executes `hotlist.add`
as a palette pick, and prints `OVERLAYS_UI_OK` only when a fresh `Query::Hotlist` shows growth
(dialog-open alone is not enough).

`QUICKTHORN_UI_AUTORUN=viewer` / `find` / `multi-rename` / `connections` / `quick-view` drive each
7-iii surface through the real command path and print `VIEWER_UI_OK` / `FIND_UI_OK` /
`MULTI_RENAME_UI_OK` / `CONNECTIONS_UI_OK` / `QUICK_VIEW_UI_OK` only when a fresh core query
confirms the side effect (viewer includes a scroll-segment frame percentile report).

### Playwright smoke (real webview)

Thin presentation e2e against the **real** Tauri / WebKitGTK webview (not a mocked
browser page). Complementary to `QUICKTHORN_UI_AUTORUN` — Linux CI runs both. Full
prerequisites and failure modes: [`apps/quickthorn-desktop/frontend/e2e/README.md`](../apps/quickthorn-desktop/frontend/e2e/README.md).

```bash
# once: frontend deps + Playwright Chromium (runner host only)
cd apps/quickthorn-desktop/frontend
npm ci
npx playwright install chromium
npm run build

# from repo root — default-off bridge feature
cargo build -p quickthorn-desktop --features e2e-testing --release

# smoke (needs a display, or wrap with xvfb-run on headless hosts)
cd apps/quickthorn-desktop/frontend
npm run test:e2e
# headless / CI-shaped:
# xvfb-run -a npm run test:e2e
```

Optional: `QUICKTHORN_DESKTOP_BIN=/path/to/quickthorn-desktop` to point at a prebuilt e2e-featured
binary. Product-loop wrapper:
`openspec/changes/archive/2026-08-04-phase-2b-ii-playwright/scripts/e2e-playwright-smoke.sh`.

Measured so far (release build, VMware guest, software renderer): windowed query roundtrip **p50
1 ms / p95 1–2 ms** against R2's 5 ms budget. Frame times from this host are not evidence.

### Why 2B was split from 2A

Phase 2A built the entire UI *state* layer in `quickthorn-core` — panes, tabs, cursor, selection,
navigation, history, commands, keymaps — before any pixels existed. Founding principle **P2**: if
a behaviour can be described without pixels it belongs in core, and `quickthorn-cli` must be able to
drive it.

That paid off twice. In 2A, `quickthorn-cli` exposed five API gaps no unit test could see. In 2B-i the
shell found more — recorded in the change's `findings.md` — including that a directory's `size` is
undecidable on the wire, and that core's event stream cannot be subscribed to without owning the
`Workspace` exclusively. Finding those against a renderer cost days; finding them after a shipped
contract would have cost a rework.

The TUI (`apps/quickthorn-tui`) ships the redesigned terminal described in
[§7](#7-the-terminal-shell-quickthorn-tui).

---

## 7. The terminal shell (`quickthorn-tui`)

Dual-pane ratatui over the headless core, in-process — no IPC. Same queue policy as desktop.
The redesigned terminal is archived as `workspace-tui-redesign` (2026-10-11, ADR-0121). Evidence:
`design/workspace-refresh/TUI.md`,
`design/workspace-refresh/evidence/workspace-tui-redesign/e2e-record-8.3.json`,
`design/workspace-refresh/evidence/workspace-tui-redesign/visual-8.2.json`,
`design/workspace-refresh/evidence/workspace-tui-redesign/visual-8.4.json`,
and `design/workspace-refresh/evidence/workspace-tui-redesign/visual-comparison-8.4.md`.

```bash
cargo run --release -p quickthorn-tui -- /some/directory   # defaults to the working directory
```

**Queue directory:** platform data dir `…/queue` by default, or set `QUICKTHORN_QUEUE_DIR` (see
`apps/quickthorn-desktop/.env.example` — same env var and semantics as desktop).

**Directory hotlist:** `data_dir()/hotlist.toml` by default, or set
`QUICKTHORN_HOTLIST_FILE` to a full file path. `Ctrl+D` opens the Favorites picker.
The manager is a separate screen.

The terminal picker draws the same groups, views and order as the desktop, and
the same [Project places](#project-places) view,
root name, relative targets, groups and Project markers as the desktop. Pending
or invalid discovery uses a quiet status line with diagnostics and Show file
for invalid data; the TUI never discovers or reads project files itself.

Alias entry follows [the shared path rules](user-guide.md#alias-paths).
The picker defaults are Enter/current, Ctrl+Enter/new tab, Alt+Enter/other pane
and Ctrl+Alt+Enter/new tab in the other pane when reported as distinct terminal
key events. Tab accepts the typed completion; Ctrl+I retains completion.
These are scoped dialog actions, not new global bindings. Terminals may encode
physical Tab/Ctrl+I or modified Enter chords identically; the ASCII PTY evidence
does not prove every keyboard layout, dead key or IME.

**Saved find searches:** `data_dir()/saved-searches.json` by default, or set
`QUICKTHORN_SAVED_SEARCHES_FILE` to a full file path. The TUI attaches the store for
the shared `find.saved.*` commands and saved-search queries. Find includes a Saved
searches page. The recent-searches history is `saved-searches.recent.json` beside that
file, recorded only when `[find] record_recent_searches = true` in `settings.toml`.

### What works

- Two panes over real directories with bounded rows, cursor, and selection. At 80 columns and
  wider both panes render; below 80 only the active pane renders; below 24×6 a safe resize message
  replaces the shell. Directory names show one trailing `/`. The size column can still say `<DIR>`.
- `Alt+F1` and `Alt+F2` open locations for the left and right panes.
- Four semantic terminal themes: System, Dark, Daylight (`light`), and Night Quickthorn (`night-quickthorn`). Settings is `Ctrl+,` (`ui.settings_open`) where the terminal reports that chord; otherwise open it from Commands. Appearance also has Style (Standard or Modern),
  Accent color and System dark theme. Modern and a custom accent need 24-bit color.
  System keeps the terminal's own colors. Theme colors supplement
  textual state markers; they are never the only state signal. On a truecolor terminal, Night
  Quickthorn's RGB roles derive from the refreshed desktop `tokens.css` values (ADR-0099) by a checked
  mapping, so the terminal identity cannot drift from the desktop one; other terminals fall back
  to named ANSI colors.
- `Ctrl+F` opens a live filter for the exact active tab. Typing immediately applies the core
  filter and updates its bounded rows/count; Enter keeps it, while Esc clears it.
- Terminal keymap variant layered on the TC map (`quickthorn-core` `terminal.toml` — F2 resolves to
  the `queue.panel_open` entry point; F3–F8, Tab, Enter, and Backspace stay unchanged;
  `Num +`/`Num −` are also bound to `+`/`-`; `Ctrl+Z` reaches the same global `file.undo` command)
- `Tab` switches panes; `F5`/`F6` open editable Copy/Move requests, initially targeting the
  inactive directory. The input receives focus; Enter confirms once and Esc abandons with
  no job. Directory/Exact path, count, known bytes or Unknown, refusals and changed-meaning
  confirmation follow [the user guide](user-guide.md#file-operations). Left/Right, Home/End,
  Backspace/Delete and Ctrl+U edit the path. `F7`/`F8` use the attached engine for mkdir/trash
- `F7` and `Shift+F6` open a bounded **name dialog** with captured folder/rename ownership,
  scrollable target and local errors, and fixed name input/actions. Enter submits the retained
  draft; Esc cancels. Resize preserves the draft and target; stale ownership refuses locally
  without retargeting the operation. Below 24×6, resize guidance and Esc remain available.
- Parked conflicts show a bounded, scrollable decision dialog (`o`/`s`/`r`/`f` or `1`–`4` to resolve, Esc to
  dismiss without resolving)
- The conflict dialog captures one exact job's source, destination, existing kind/size and
  observed generation. Incoming/existing kind, size and modification time are captured facts;
  missing facts are labelled unavailable. PgUp/PgDn inspect
  the full text; Tab/Shift+Tab move between fixed actions, initial Enter keeps work parked,
  and `a` toggles apply-to-all for later conflicts in this job only. Resize retains the
  captured facts and choice. Background changes produce a local refusal instead of carrying
  an old choice to a new collision; `v Review` explicitly reads the same job's current conflict
  and resets action/apply-to-all focus. Missing or finished jobs refuse review. Escape
  dismisses the dialog and leaves the job alone.
- Available `n Name` opens a replacement-basename form; Enter sends its raw text once and
  Esc leaves the question unanswered. Naming clears apply-to-all and offers no all-item
  answer. Derived Rename remains separate and appears only when available. A failure's
  Actions review offers available `r` Retry, `s` Skip, `a` Skip remaining failures in this
  job and `x` Abort. Unavailable reasons remain readable, including unsafe Retry after
  Move source cleanup. Skip records failure; Abort retains completed work. Review captures
  the displayed generation; a repaint cannot authorize a newer question.
- The activity band uses fixed `QueueSummary` counts and only the displayed featured jobs'
  `Job` / `TransferDetail` observations. One job has its own row; two get separate rows at
  28+ terminal rows, otherwise the priority job and remaining unfinished count appear.
  Larger queues show the priority job and authoritative unfinished/attention counts.
  Terminal failures remain visible without counting as unfinished work. Percentages belong
  to one labelled job; unknown totals, known zero bytes, finalizing, paused and recovered
  work stay distinct. Missing engines show writes-unavailable with the actual attach reason.
  The global `Undo` query remains authoritative and its Ready hint uses the live binding
  (`Ctrl+Z` by default); Empty, Busy, Unavailable and stale refusals retain their real reasons.
  Browse, quick view, job events, conflict checks and Jobs never read the full `Jobs` vector.
- `F2` opens the full-screen Jobs panel after core resolves and executes `queue.panel_open`.
  Arrow/Page/Home/End keys navigate by stable job id; `p` pauses, resumes, or resumes recovered
  work as valid; `c` asks before cancellation; Actions retains `o/s/r/f` and `1`–`4` for
  parked conflicts after explicit review.
  It opens to Active; `Tab` switches to separate newest-finished-first History and back,
  remembering each view's selected job ID and page. Each page uses that view's own total and
  ordering generation, with a visible-body limit of 128 rows. A finished or off-page selection
  stays addressed and inspectable; the panel never scans all pages to find it.
  `Enter` captures Actions for that job independently of the list's current selection.
  List, Details and Issues cannot authorize conflict choices; use `Enter` to inspect Actions
  or `v` to review the same job's current park. Actions choices use the captured generation;
  an event refresh or List repaint cannot authorize a new collision. `v` explicitly reviews
  that same job's current parked facts;
  Actions shows the complete captured source/destination with control characters escaped
  (including `\n` and `\r`), and uses PgUp/PgDn/Home/End for inspection.
  Refused or completed controls retain the exact addressed engine outcome, and cancellation
  always uses the ID captured when its confirmation opened.
  `d` captures Details for one job: `t` opens Overview, `l` opens Files and `e` opens Issues.
  Wide terminals show the list beside Details; medium terminals stack them, and narrow/short
  terminals dedicate the body to Details. Overview separately labels overall/current-file
  work and shows the original source/destination route, measured elapsed/rate/ETA and file
  counts. Missing measurements stay unknown/unavailable, including legacy finish times.
  PgUp/PgDn/Home/End inspect full wrapped paths in Overview; Files uses bounded pages and
  Left/Right to inspect complete row paths. Pending, Settled and Expired stay distinct.
  Only visible inspection requests transfer/file data for its captured ID; closed and
  minimum-size Details stop those reads. Completion keeps that same inspection open.
  Issues is available for recorded failures while work continues or after termination.
  A successful terminal paint acknowledges exactly its displayed issue version and
  explicitly refreshes attention counts; failed output acknowledges nothing. Recorded
  failures and History remain intact, and later unseen failures remain unreviewed.
  Files/Issues windows and page steps use the final visible body height, capped at 128 rows.
  Waiting Details names the shared provider attempt, its generation/stage and optional
  observed delay. This is read-only recovery information; no terminal timer retries a job.
  Lower job-observation generations and different captured IDs are refused; provider-local
  attempt numbers/generations are disclosed without imposing a global ordering. Completed/Failed/Cancelled remain
  terminal even if a provider still reports retry activity. Ordinary Cancel stays captured
  and job-scoped, leaving sibling work and the shared provider retry independent.
  Item-failure Retry is answered through Actions as described above; provider connection
  controls stay in Locations.
  History groups rows under day headings (Today, Yesterday, weekday, then date; rows with no
  finish time last under Time unknown). `f` cycles the status filter (All, Problems,
  Completed, Cancelled), `t` cycles the operation type, and `/` edits the path filter:
  `Enter` applies it and `Escape` clears it. Core filters through the History
  `QueueWindow`, and the Jobs title line shows the filter and the per-status counts. On the
  selected History row, `R` (Shift+r) retries the recorded failed items as a new job in
  Active, `S` shows the source in the active pane and `D` the destination in the other pane;
  a successful reveal closes Jobs so the pane is in view. Refusals and missing items are
  reported in the status line. The hint line lists these keys while History is shown.
  Minimum Jobs geometry is 24x10; smaller geometry retains Escape/quit without content reads.
- `F3` opens the cursor file in a full-screen bounded viewer. Up/Down and PgUp/PgDn scroll;
  Left/Right clip; Home resets; `t`, `h`, `i`, and `a` select text, hex, image metadata, or
  auto mode; `/` searches, `n`/`N` move, `c` clears, `l` goes to a one-based line, and `g`
  goes to an unsigned offset; Esc or F3 closes.
- `Ctrl+Q` toggles cursor-following quick view. At 80 columns or wider it replaces the inactive
  pane. Below 80 it replaces the full list. Up/Down still select files; PgUp/PgDn,
  Left/Right, and Home move only the preview. The close hint is one word, `Ctrl+Q Close`.
  Toggle-off restores the pane state underneath.
- `Alt+F7` opens the full-screen search workspace with editable Name, Content, and Root fields;
  Root starts at the active pane. Tab/Shift+Tab move between fields and Results, and Enter starts
  or restarts the bounded core search. In Results, Up/Down, PgUp/PgDn, Home, and End move the hit
  highlight (core's result cursor, held by hit id); Enter jumps to that hit through core and `f`
  feeds the hits into the active list. `s` cycles the sort (found order, name, size, modified)
  and `S` reverses it; the highlight stays on its hit. Tab from Results reaches the Filter field
  (bottom of the results box): typing refines the list live over every collected hit, and Enter
  returns to Results. Rows, counts ("N of M hits" while filtered), sorting and filtering all come
  from core (`find.refine`, `Query::FindResults`). `Alt+F7` hides a live search without cancelling
  it and resumes it later; Esc cancels the core session and returns to the panes.
- `Ctrl+P` opens Commands, the palette. The title is `Commands` and the query line is `Search:`.
  Type to filter the live command catalog; Up/Down, PgUp/PgDn, Home, and End move the selection;
  Enter runs it through the same route as its key binding; Esc closes. Choose **Open Connection Manager**
  for saved connections. Settings (`ui.settings_open`, `Ctrl+,` where the terminal reports it) also opens from here.
- `F1` opens Help. Unassigned sits directly after Panel.
- In the connection manager, Up/Down selects a row; `n`/`e` opens the secret-free form;
  `c` connects, `x` disconnects, `o` opens an already connected root, `d` asks before delete,
  and `r` refreshes. Forms use Tab/Shift+Tab, Space for auto-reconnect, Enter to save, and Esc
  to cancel. Connection screens need at least 30×6.
- `q` or `Ctrl+C` quits

The release-shaped PTY acceptance loop is dependency-free beyond Python 3 and the repo toolchain:

```bash
cargo build --release -p quickthorn-tui
bash openspec/changes/v2-c-tui-shell-foundation/scripts/e2e-tui-shell.sh
```

It drives real terminal bytes through Ctrl+F, resize, navigation, F5, Esc, F2, and a parked
Overwrite decision. It checks the filtered active pane, responsive shape, Jobs presentation,
exact copied bytes, and the durable terminal job record before printing `TUI_SHELL_OK`.

The viewer loop uses the same dependency-free PTY approach:

```bash
bash openspec/changes/archive/2026-08-13-v2-c-tui-viewer-quick-view/scripts/e2e-tui-viewer.sh
```

It drives F3 open, bounded page movement, hex mode, F3 close, Ctrl+Q cursor-follow, narrow and
wide resize, toggle-off, and clean exit against the release binary. It checks distinct text
and binary payloads plus restored panes before printing `TUI_VIEWER_OK`.

The search loop uses the same streaming-safe PTY screen model and isolated local stores:

```bash
bash openspec/changes/v2-c-tui-search/scripts/e2e-tui-search.sh
```

It drives the real release binary through form editing, bounded fixture hits, paging,
hide/resume, jump, rerun/feed, narrow/wide resize, Esc cleanup, and clean exit. It prints
`TUI_SEARCH_OK` only after the fixture-specific pane and selection effects pass.

The saved-connections loop starts an embedded SFTP server and gives the TUI isolated
connection, known-hosts, credential, settings, keymap, queue, and home paths:

```bash
cargo build --release -p quickthorn-tui
bash openspec/changes/v2-c-tui-connection-manager/scripts/e2e-tui-connections.sh
```

It drives the release binary through Ctrl+P, create, password entry, typed first-seen-key
acceptance, automatic remote-pane open, viewer proof, disconnect, changed-key refusal, and
delete. It also checks that the TOML store contains no password and prints
`TUI_CONNECTIONS_OK` only after every checkpoint passes.

### What does not

- Pane history UI (`Alt+Down`) remains outside the terminal. F4 / `file.edit` is already shipped
  at CLI/core; see § External editor.

Browse-only when the queue journal cannot open: navigation stays up, status reports writes
unavailable (same policy as desktop).

---

## 8. Troubleshooting

**`--provider fake` says the feature is missing** — rebuild with `--features dev-fixtures`.

**`bench` fails instantly** — same cause; the stress-tree generator is behind `dev-fixtures`.

**`watch` seems to miss my change** — enumeration emits events too, so a small `--take` can
exit before your change arrives. Give it `--take 3` or more; the filesystem change is the event
whose `total` differs. Without `--take` it runs until killed.

**`filter` demands a path** — unlike `ls`/`sort`/`watch` it has no default, because clap cannot
place an optional positional before a required one. Pass `.` explicitly.

**The Quickthorn window opens but is completely blank (Linux)** — WebKitGTK can come up with the
process alive, no error, and the window never mapped. The shell sets
`WEBKIT_DISABLE_DMABUF_RENDERER=1` at startup to avoid this and prints a line saying so. If you
have set that variable yourself, the shell leaves your value alone — try `=1`. This is a toolkit
fragility, not a Quickthorn bug, and it is the reason risk R9 is still open.

**The window says "The Quickthorn frontend was not built"** — that page is written by `build.rs` so
that `cargo build` works without Node. Run `npm ci && npm run build` in
`apps/quickthorn-desktop/frontend` and rebuild.

**A `workspace` directive exits non-zero** — that is usually correct. Unknown ids, unwired
commands, malformed JSON arguments and out-of-range cursor indices all fail loudly by design.
The stderr message names what failed, on which target, and what to do about it. A `file.*`
directive adds two of its own: nothing selected and no cursor (`NothingChosen`), and a job that
ended `AwaitingDecision` because the destination name was taken — see
[Pressing F5 from a shell](#pressing-f5-from-a-shell).

## Git Changes

Turn on **Git integration** in desktop Settings → **Version control** (or
search Settings for *git*). In TUI Settings, press `Ctrl+G` to toggle it. The
switch appears when Git is on `PATH`; otherwise its card reads **Not installed**
and says to install Git and restart Quickthorn. It starts off. While on, the card names
where the view opens.

### Git markers in panes

With Git integration enabled, local worktree panes show markers beside file
and folder names. The first letter is the staged status and the second is the
unstaged status. For example, ` M` is unstaged and `MM` has both kinds of
changes. `N` means untracked, `I` means ignored, `!` marks a conflict, and
`+N` counts changed descendants of a versioned folder. See the [full legend](user-guide.md#version-control).

The pane lists files while Git scans in the background. The header shows the
branch or detached commit, ahead and behind counts when known, and the scan
state. Refresh the pane to rescan. A stale header means the previous scan's
markers are still visible after a refresh failed.

Run `quickthorn-cli ls PATH` for the raw Git status codes in a bounded listing. It waits
briefly for Git and can return a pending header. Enable **Dim ignored files**
under **Settings → Version control** to mute ignored entries.

### For agents: enable and read Git Changes

Every surface writes the same `[vcs] git` key through the same guarded command
(`SetGitEnabled`), so pick whichever fits:

| Goal | Command |
| --- | --- |
| Check the current value | `quickthorn-cli settings` → `vcs.git=true\|false` |
| Enable or disable | `quickthorn-cli settings set vcs.git true` (refused with `Git is unavailable` when Git is missing) |
| Dim ignored entries | `quickthorn-cli settings set vcs.git_dim_ignored true` after enabling Git |
| Check Git availability and preferences | workspace directive `query-api "GitSettings"` → `{"installed":…,"enabled":…,"dim_ignored":…}` |
| Wait for pane markers | After a `ListWindow` query, use `wait-git-markers TAB GENERATION` in the workspace script. It waits up to 30 seconds for a newer `GitMarkersChanged` event on that tab and prints an `event: ` record. Use generation 0 for the first wait, then query the window again |
| Drive the desktop switch over CDP | `[data-setting-id="vcs.git"]` card (`[data-testid="vcs-git-card"]`); the switch is `[data-testid="vcs-git"]`, the missing-Git chip `[data-testid="vcs-git-missing"]`, a failed write `[data-testid="vcs-git-error"]`. The sidebar item is `[data-testid="settings-section-tab-vcs"]` |

Do not hand-edit `settings.toml` while Quickthorn runs; the command path holds the
settings gate and discards in-flight scans when Git is turned off.

From a local worktree, choose **Tools → Version control → Git Changes** in the desktop toolbar or press
`Ctrl+G` in the terminal workspace. The view covers the entire worktree, including
changes outside the open folder. The first marker is the index status and the
second is the working-tree status. Refresh after changing the index externally.
Select a path to jump to it in the pane that opened the view.

In the desktop view, `↑`/`↓`, `Home` and `End` move the highlight, `Enter` opens
the file, `PageUp`/`PageDown` change page, `Ctrl+R` refreshes and `Esc` closes.
Each row shows the file name with its folder beside it; hover a status letter to
read it in words. For CDP drivers: the dialog is `[data-testid="git-changes"]`,
rows are `git-change-row-<n>` (page-relative, `aria-disabled="true"` while they
cannot be opened), and the controls are `git-changes-previous`, `-next`,
`-refresh`, `-close` and `-range`. The Tools menu is `toolbar-tools-menu`; its entry is
`toolbar-tools-menu-vcs-git-changes`, present only while Git integration is on.

The workspace CLI accepts the same operations through its JSON directives.

```text
command {"SetGitEnabled":{"enabled":true}}
command {"OpenGitChanges":{"pane":"left"}}
query-api {"GitChanges":{"offset":0,"limit":25}}
command "RefreshGitChanges"
```

A ready page reports its generation. Jump with
`command {"JumpGitChange":{"generation":1,"index":0}}`, using the actual
generation and absolute row index from your page.

### Git diffs, file history and blame

With Git integration on, **F3** on a Git Changes row (desktop or terminal) opens
its unstaged diff in the comparison view and **Shift+F3** its staged diff. Quick
View offers **Staged**/**Unstaged** buttons on a changed file (terminal: the
`git.quick_view_diff` command cycles file → staged → unstaged). **Git: File
History** (`git.file_history`) opens the history of the cursor file: `Enter`
views the file at a commit, `F3` compares it with its parent, and blame runs on
request for 40 lines at a time (terminal keys `B` blame, `N`/`P` next/previous
lines, `C` close, arrows scroll). See the [user guide](user-guide.md#git-diffs-file-history-and-blame).

Quickthorn reads blobs with `git cat-file` into size-capped temporary files (32 MiB
per side) and never writes to the worktree or index. With Git integration off,
every command below is refused and runs no Git, except the two that only stop
or reset something (`SetQuickViewGitDiff` with `"kind":null` and
`CancelGitBlame`), which succeed without running Git.

| Goal | Workspace directive |
| --- | --- |
| Diff a Git Changes row | `command {"DiffGitChange":{"generation":G,"index":I,"kind":"staged"}}` (or `"unstaged"`), then `query-api {"DiffWindow":{"offset":0,"len":50}}`; the answer's `labels` name both sides |
| Quick View diff of the cursor file | `exec view.quick_toggle null`, `command {"SetQuickViewGitDiff":{"kind":"unstaged"}}`, then `query-api {"QuickViewGitDiff":{"offset":0,"len":50}}` → `{kind, available, window}`; `{"kind":null}` returns to the file |
| Open a file's history | `command {"OpenGitFileHistory":{"path":"/abs/file"}}` (omit `path` for the cursor file), then `query-api {"GitFileHistory":{"offset":0,"limit":50}}`; `command "LoadMoreGitFileHistory"` while `has_more` |
| View or diff a listed commit | `command {"ViewGitHistoryCommit":{"generation":G,"index":I}}` (then `View` queries) or `{"DiffGitHistoryCommit":…}` (then `DiffWindow`) |
| Blame lines | `command {"BlameGitFile":{"path":"/abs/file","start":1,"end":40}}` (at most 500 lines), `query-api "GitBlame"`, `command "CancelGitBlame"` |
| CDP selectors | Quick View `quick-view-git`, `quick-view-git-file`/`-staged`/`-unstaged`, `quick-view-git-diff`; history dialog `git-history`, rows `git-history-row-<n>`, `git-history-previous`/`-next`/`-range`, `git-blame-start`, `git-blame-run`, `git-blame-cancel`, `git-blame-lines`; comparison side captions `comparison-roots` |

The product loop is `cargo test -p quickthorn-cli --test integration git_file_diff::`.

### Browsing a Git revision read-only

Any branch, tag, or commit in a local Git worktree can be opened as a read-only
pane (`PaneRoute::GitRevision`, `ProviderKind::GitRevision`). Opening a ref
resolves it to a fixed commit SHA immediately so advancing a branch never shifts
the open pane or a restored session tab. Writes into a revision pane are refused
upfront as read-only; reads stream raw blobs via a long-lived `git cat-file
--batch` worker with `GIT_NO_LAZY_FETCH=1` (missing partial-clone objects fail
without network fetches). Submodules appear as non-enterable entries with their
pinned commit, and LFS pointers appear as labelled pointer text.

Comparing two revisions from the same repository with `compare-dirs`
(`Shift+F2`) compares blob object IDs directly without reading file contents,
marking differing files in both panes. Comparing a revision against a disk
folder marks only unique names and sets `WorkspaceSnapshot.compare_notice`
pointing to Directory Sync.

| Goal | Workspace directive |
| --- | --- |
| List branches, tags, and recent commits | `query git-revisions` (or `query-api "GitRevisions"`) |
| Open a revision (opposite pane by default) | `git-open-revision v1` or `exec git.open_revision {"rev":"v1","side":"left"}` or `command {"OpenGitRevision":{"rev":"v1","side":null}}` |
| Inspect revision header / read-only flag | `query pane-chrome left` (`provider_kind: "GitRevision"`, `git_revision: {requested_ref, commit_oid, short_oid, relative_path, read_only: true}`) |
| Compare two revisions by blob ID | Open one revision per pane, then `compare-dirs` (`Shift+F2`) |
| Copy a file out of a revision | Navigate the other pane to a writable folder, select the file in the revision pane, then `exec file.copy` |
| CDP selectors | Revision picker dialog `git-revision`, input `git-revision-input`, list `git-revision-list`, rows `git-revision-row-<n>`, open button `git-revision-open`, read-only badge `pane-<side>-git-revision-ro`, entry badges `row-entry-kind-submodule` / `row-entry-kind-lfs` |

The product loop is `cargo test -p quickthorn-cli --test integration git_revision_browse::`.

### Staging, unstaging, and sibling worktrees

With Git integration on (`vcs.git = true`), Quickthorn supports whole-file staging (`git.stage`),
whole-file unstaging (`git.unstage`), and opening sibling Git worktrees (`git.open_worktree`)
through the Git executable via argv with `--literal-pathspecs` (never a shell, and never
discarding working-tree files, committing, staging hunks, or touching the network).

- **Staging & confirmation.** Targeting selected files in an ordinary pane (or marked/cursor
  rows in **Git Changes**) stages them with `git add -- <paths>`. If any target has both
  staged and unstaged edits, Quickthorn returns a `GitStageConfirmationPrompt` naming those files,
  explaining that staging replaces the staged version, and stating that Git index changes are
  not part of Quickthorn's file undo. Declining (`git-stage-confirm false`) runs no Git command and
  leaves the index unchanged. Passing `{"confirmed": true}` skips the prompt for scripting
  only and should never be attached to interactive key bindings.
- **Unstaging & errors.** Unstaging runs `git restore --staged -- <paths>` (or
  `git rm --cached -f -- <paths>` on an unborn `HEAD`, touching only the index). Both stage
  and unstage rescan status after mutating the index and always note that index changes are
  not part of Quickthorn's file undo. Verbatim Git errors (such as a held `index.lock` or merge
  conflict) are returned with the affected files — Quickthorn never retries or deletes lock files.
- **Sibling worktrees.** `query git-worktrees` parses `git worktree list --porcelain -z`
  (main, linked, detached with short HEAD, bare, locked, prunable, missing). Opening a
  worktree defaults to the opposite pane at the active pane's relative folder, falling back
  visibly to the worktree root when that folder is absent, and never changes any branch.
  Missing and bare worktrees are refused. Active repository worktrees also appear in the
  **Locations** picker under **Git worktrees** (`LocationKind::GitWorktree`; read-only cache
  lookups compare normalized paths without extra disk canonicalization, so non-canonical
  path spellings on Windows miss the cache until refreshed).

| Goal | Workspace directive |
| --- | --- |
| Stage selected pane files or explicit paths | `git-stage` or `git-stage {"paths":["a.txt"]}` or `command {"StageGitFiles":{"paths":["a.txt"],"confirmed":false}}` |
| Inspect a pending overwrite prompt | `query git-stage-prompt` (or `query-api "GitStagePrompt"`) |
| Confirm or decline a pending stage prompt | `git-stage-confirm true` / `git-stage-confirm false` (or `command {"ConfirmGitStage":{"confirmed":true}}`) |
| Unstage selected pane files or explicit paths | `git-unstage` or `git-unstage {"paths":["a.txt"]}` or `command {"UnstageGitFiles":{"paths":["a.txt"]}}` |
| List sibling worktrees | `query git-worktrees` (or `query-api "GitWorktrees"`) |
| Open a sibling worktree (opposite pane by default) | `git-open-worktree /path/to/wt` or `exec git.open_worktree {"path":"/path/to/wt","side":"right"}` or `command {"OpenGitWorktree":{"path":"/path/to/wt","side":null}}` |
| List worktrees in the location picker | `exec locations.list {"refresh":true}` then `query locations` (`kind: "GitWorktree"`) |
| CDP selectors | Overwrite prompt `git-stage-confirm`, worktree picker `git-worktree`, filter `git-worktree-input`, list `git-worktree-list`, rows `git-worktree-row-<n>` |

None of `git.stage`, `git.unstage`, or `git.open_worktree` carry default global keymap
bindings yet; users may bind them in `keymap.toml`. The product loop is
`cargo test -p quickthorn-cli --test integration git_stage_and_worktrees::`.

## SVN Changes

Turn on **SVN integration** in desktop Settings → **Version control**, or press
`Alt+G` in TUI Settings. The switch starts off and is independent of Git. If Quickthorn
cannot find `svn` on `PATH`, the card shows **Not installed** and explains how
to install the command-line tools.

With SVN integration enabled, choose **Tools → Version control → SVN Changes**
from the desktop toolbar or press `Alt+G` in the terminal workspace. The view
covers the entire working copy, even when you open it from a nested folder.
It shows the working-copy root, repository URL, and revision range.

| Marker | Meaning |
| --- | --- |
| Content | File or directory status. `M` modified, `A` added, `D` scheduled for deletion, `R` replaced, `C` conflicted, `!` missing or incomplete, `?` unversioned, `~` obstructed, `I` ignored. A blank means no change. |
| Properties | SVN property status. `M` here with no content marker means only the properties changed. |
| `X` | External boundary. A change inside an external shows that external's working-copy root. |
| `K` | The working copy has a local lock token. |
| `tree conflict` | A conflict involving a file or directory addition, deletion, or move. |
| `switched` | The path uses a different repository URL from the one inherited from its parent. |
| `*` | The path is out of date at the time of the server check. |
| **Lock owner** | The lock owner SVN reported at the time of the server check. |

Opening the view and choosing **Refresh** (`R` in the TUI) scan the working
copy offline. Choose **Check server** (`C` in the TUI) to fetch current lock
owners and out-of-date status. Paths with no local change also appear if they
are out of date or locked on the server. Their Content and Properties columns
are blank, with a `*` marker for out-of-date paths and a **Lock owner** label
for locked paths. If a later check fails, the view keeps the last successful
result and its time until you refresh locally or check successfully again. Quickthorn reports
authentication failures without prompting and never stores SVN credentials.
Activate an existing file to reveal it in the pane that opened the view
(`Enter` in either view). On desktop, `↑`/`↓`, `Home` and `End` move the
highlight, `PageUp`/`PageDown` change page, `Ctrl+R` refreshes and `Esc` closes.
Hover a status marker to read its meaning.

**Partial coverage** means SVN Changes could report only part of the scan or
check. **Unavailable** can mean that the selected folder is outside an SVN
working copy, or that Quickthorn cannot find `svn` on PATH. On Windows, select
**command line client tools** in TortoiseSVN setup to install it.

Local SVN panes show each entry's content and property status, with a folder summary for changed descendants. Enable SVN integration to read the same row-aligned data in the optional `svn` field of `ListWindow`. `quickthorn-cli ls PATH` displays the badges for an SVN working copy. When working copies are nested, panes select the nearest enabled repository. Git takes precedence at the same root.

### For agents: enable and read SVN Changes

The CLI, desktop and TUI write `[vcs] svn` through the guarded
`SetSvnEnabled` command.

| Goal | Command or control |
| --- | --- |
| Check the current value | `quickthorn-cli settings` → `vcs.svn=true\|false` |
| Enable or disable | `quickthorn-cli settings set vcs.svn true` or `quickthorn-cli settings set vcs.svn false`. Enabling is refused with `SVN is unavailable` when `svn` is missing |
| Check installed and enabled together | Workspace directive `query-api "SvnSettings"` → `{"installed":…,"enabled":…}` |
| Include server-only paths | Run `command "CheckSvnServer"` after the local scan. Ready pages include paths with no local change and set `out_of_date` or `server_lock_owner` on those rows. Use the generation from the checked page for jumps |
| Drive the desktop switch over CDP | The card is `[data-setting-id="vcs.svn"]`. Its test IDs are `vcs-svn-card`, `vcs-svn` (switch), `vcs-svn-missing`, and `vcs-svn-error`. The sidebar item is `settings-section-tab-vcs` |
| Drive the desktop view over CDP | Open `toolbar-tools-menu` and choose `toolbar-tools-menu-vcs-svn-changes`. The dialog is `svn-changes` and each row is `svn-change-row-<n>`, with a page-relative index and `aria-disabled="true"` while it cannot be opened. The controls are `svn-changes-previous`, `svn-changes-next`, `svn-changes-refresh`, `svn-changes-check`, `svn-changes-close` and `svn-changes-range` |

Use the command path while Quickthorn is running so turning SVN off cancels in-flight
work. The workspace CLI accepts the same operations through its JSON directives.

```text
command {"SetSvnEnabled":{"enabled":true}}
command {"OpenSvnChanges":{"pane":"left"}}
query-api {"SvnChanges":{"offset":0,"limit":25}}
```

Repeat the page query until it returns a ready page. Run
`command "RefreshSvnChanges"` to rescan. Once the local scan has finished,
run `command "CheckSvnServer"` and repeat the page query to read the result.

To jump, pass the ready page's generation and the absolute row index
(the page offset plus the zero-based position within that page). If the
generation is `1` and the target is the first row, run the following directive.

```text
command {"JumpSvnChange":{"generation":1,"index":0}}
```

## Create and check filesystem links

```text
quickthorn-cli link [--queue DIR] [--wait] [--kind symlink|hardlink|junction]
              [--relative] [--name NAME] [--on-conflict ask|skip|rename|fail]
              [--check] [--json] TARGET... DEST-DIR
```

The default is an absolute symbolic link with conflict policy `fail`.
Use `--name` for one target only. The destination must already exist.
With `--check --json`, read `symlink`, `hardlink`, `junction` and
`checked_items` without creating links. Checks cover at most 1,024 targets.
A creation response includes `job_id`, `state`, `items` (path, kind and
stored_target, which is null for hard links) and `failures`. Use `--wait` to see the
terminal result. A waited job exits nonzero unless it completed.

```sh
quickthorn-cli link --check --json ./shared/data ./out
quickthorn-cli link --queue ./queue --wait --relative --json ./shared/data ./out
quickthorn-cli undo --queue ./queue
```

Workspace command `file.create_link` accepts `kind`, `target_form`
(`absolute` or `relative` for symbolic links), `name` and `on_conflict`.
SFTP symbolic links use target-first order on OpenSSH and link-name-first
order on other servers. Hard links require the negotiated
`hardlink@openssh.com` extension. SFTP link creation has no Undo.
