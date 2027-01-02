## 1. API contract

- [ ] 1.1 Add `ReadOnlyPolicy { Ask, Delete, Skip, Fail }` (default Fail, omitted when default) to permanent-delete job submissions, the read-only question to `ParkedDecisions` (item path, file or folder, delete/skip availability), and `Command::ResolveReadOnly { job, decision: Delete|Skip, apply_to_all (default false), expected_generation }` in `quickthorn-api`; verify with serde round-trip tests including "omitted apply_to_all means this item" and "omitted policy means Fail".
- [ ] 1.2 Regenerate the API insta snapshots and the desktop's generated TypeScript bindings; verify `cargo test -p quickthorn-api` passes and the workspace compiles with every exhaustive `ParkedDecisions`/command match in core, CLI, TUI and desktop handling the new members (no wildcard arms added).

## 2. Engine

- [ ] 2.1 Carry the read-only policy on `Delete`/`DeleteChildren` jobs through the plan and the journal (additive, default Fail, journaled standing answer); verify with a journal test that an old record reads as Fail and a standing answer survives a resume.
- [ ] 2.2 In delete execution, on a refused removal of a non-guarded file or folder whose fresh metadata is read-only, apply the policy: Fail records a read-only reason, Skip records skipped, Delete clears the flag, removes, restores the flag if removal still fails; non-read-only refusals keep ordinary handling and elevation evidence; verify with FakeVfs tests per policy for a file and a folder, the restore-on-failure case and the unchanged access-denied case.
- [ ] 2.3 Park on Ask and resolve through the engine's read-only answer (this item / all later, generation-checked like collisions); verify with tests: ask parks naming the item, delete-this-item re-parks at the next one, delete-all and skip-all finish without parking, a mismatched generation is refused, and a parked job resumed after restart is still parked.

## 3. Platform and workspace

- [ ] 3.1 Implement Windows `Trash::has_no_trash` as a pure classification (UNC, verbatim UNC, `DRIVE_REMOTE` letter → true; local letters → false) over an injected drive-type lookup, wired to `GetDriveTypeW` under `cfg(windows)` in `quickthorn-platform`; verify with a table test that runs on every host.
- [ ] 3.2 Make `file.delete_permanent` and the no-trash part of a confirmed `file.trash` submit `ReadOnlyPolicy::Ask`, and dispatch `Command::ResolveReadOnly` in core; verify with core tests: a confirmed permanent delete over a read-only FakeVfs file parks on the read-only question, and `file.trash` over a folder and a file the fake trash reports as no-trash is refused with `TrashPermanentFallback` for both and then submits a delete job.

## 4. CLI

- [ ] 4.1 Add `quickthorn-cli delete --delete-read-only` (submits Delete, default stays Fail) and `quickthorn-cli queue resolve-read-only <JOB> --decision delete|skip [--all] [--generation N] [--json]` with a typed refusal when the job is not parked on a read-only question; show the read-only question in queue JSON/text inspection; verify with CLI integration tests on a real read-only temp file (flag removes it; a parked job answered `delete --all` finishes; wrong question kind refuses).
- [ ] 4.2 Update `docs/running-quickthorn.md` (delete and trash sections, queue command table) for the new flag, the resolve command, the read-only question and Windows network shares; verify by reading the rendered rows against the CLI `--help` output.

## 5. Desktop

- [ ] 5.1 Add the read-only question card to the queue surfaces (auto-shown like the collision card, counted in attention, reachable from drawer and details) with Delete, Delete all read-only, Skip, Skip all read-only and Cancel, keyboard reachable, Esc dismisses without deciding, only available decisions shown; verify with vitest DOM tests for rendering, each answer's dispatched command, Cancel → `CancelJob`, and Esc.

## 6. TUI

- [ ] 6.1 Surface the read-only question in the TUI banner and decision dialog with the five answers via the ordinary answer and cancel commands, captured job across resize/queue changes, Escape dismisses; verify with TUI tests for each answer's dispatched command, Escape, and resize retaining the addressed job.

## 7. Product loop

- [ ] 7.1 Write `openspec/changes/delete-read-only-and-share-trash/e2e/read-only-delete.ps1` (prints `READONLY-LOOP-OK` only after asserting the files are gone) and run the product loop through `quickthorn-cli` against real files on Windows: a folder with read-only files deleted via a workspace session parks, `queue resolve-read-only --decision delete --all` removes everything; `delete --yes` without the flag leaves the read-only file and reports it read-only; verify with a green `forge e2e run`.
