## Context

See proposal.md for the motivation. Relevant current state:

- `quickthorn-ops::runner::remove_entry` deletes one plan item. For a guarded move source it
  already clears a read-only flag, retries, and restores the flag on failure; every other
  refused delete returns the error.
- Delete jobs use `ErrorPolicy::Continue` (failures recorded, job continues).
- Parked questions already exist for collisions (`ConflictPolicy::Ask`,
  `Command::ResolveConflict { apply_to_all, expected_generation }`, journaled standing
  answers), failures (`ErrorPolicy::Ask`, `Command::ResolveFailure`) and archive passwords.
  `ParkedDecisions` tells frontends which question is open.
- `file.trash` dispatch (`workspace/commands.rs::delete_to_trash`) already refuses with
  `TrashPermanentFallback` and routes to a `Delete` job for folders where
  `Trash::has_no_trash` is true. Only Linux implements it (GVfs); Windows returns false.
- An in-app SMB share is a `LocalProvider` rooted at its UNC path, so read-only attributes
  come from the Windows directory record and `to_os_path` returns the UNC path.

## Goals / Non-Goals

**Goals:** read-only items of a permanent delete can be asked about, deleted or skipped, with
per-job standing answers; Windows network shares are recognized as having no trash; every
frontend can answer.

**Non-Goals:** a user setting; asking on trash jobs; asking about ACL-denied items; changing
move-source behaviour; querying the shell for Recycle Bin availability.

## Decisions

1. **A question kind of its own, not a failure decision.** The read-only question parks
   under its own `ReadOnlyPolicy`, independent of `ErrorPolicy`, exactly like collisions
   under `ConflictPolicy`. Alternative: add `DeleteReadOnly` to `FailureDecision`; rejected
   because delete jobs run with `ErrorPolicy::Continue`, so the failure card would never
   appear, and switching them to Ask would make every unrelated failure park too.
2. **Policy values ask/delete/skip/fail, serde default fail.** Fail keeps today's outcome for
   old journals, old clients and the one-shot CLI. Apply-to-all rewrites the job's policy to
   delete or skip and is journaled the same way a standing conflict answer is.
3. **Detection at the refusal, from fresh metadata.** Only when a remove returns
   `AccessDenied` (or the platform's equivalent) does the engine stat the item and check the
   read-only flag; no extra provider call on the success path (P1). Folders are included
   because `RemoveDirectoryW` refuses a read-only folder.
4. **Clear, delete, restore.** The delete answer reuses the existing clear/retry/restore code
   path of `remove_entry`, generalised from guarded move sources to any item the policy
   allows.
5. **Cancel is `CancelJob`.** No separate abort decision; the answer set stays delete/skip
   plus apply-to-all.
6. **Windows no-trash from the path alone.** UNC (`\\server\share`, `\\?\UNC\`) → no trash;
   drive letter → `GetDriveTypeW`, `DRIVE_REMOTE` → no trash. `SHQueryRecycleBinW` was
   considered (it answers correctly, including redirected folders) but it can block on an
   unreachable server while command dispatch holds the workspace. The classification is a
   pure function over the path and an injected drive-type lookup, so its table test runs on
   every host; the `cfg(windows)` trait method only wires the real lookup.
7. **Interactive submissions ask.** `file.delete_permanent` and the no-trash part of
   `file.trash` submit `ReadOnlyPolicy::Ask`; `quickthorn-cli delete` submits fail unless
   `--delete-read-only`.

## Risks / Trade-offs

- [A Documents folder redirected to a server is recyclable but is classified as no trash] →
  the user sees a permanent-delete warning and is still asked; recoverability is lost only if
  they confirm.
- [A read-only item that also fails for another reason] → delete answer restores the flag and
  records the real failure; no loop.
- [Skipping a read-only child makes its parent fail as not empty] → expected, matches
  Total Commander; spec scenario records it.
- [Exhaustive matches on `ParkedDecisions` across desktop/TUI/CLI] → compile errors are the
  intended guard (frontend-api "Exhaustive consumers" requirement); snapshots and generated
  bindings regenerate in the API task.

## Migration Plan

Additive fields with defaults; no journal migration. Rollback: an older build reading a new
journal ignores unknown fields only if the journal format tolerates them — the new fields use
`#[serde(default, skip_serializing_if)]` so a job with the default policy serializes exactly
as before.

## Known limitation (DEFERRED)

A stale read-only question can survive a step that stops for another reason. In a parallel delete
batch, one slice may ask about a read-only item (which halts the batch) while another slice running
at the same time has already returned an ordinary failure under `ErrorPolicy::Ask`. The batch then
parks on the failure, and `goes_on` (`crates/quickthorn-ops/src/engine_read_only.rs`) skips `park`
because the step returned `keep_going == false`, so `State::asked` is not cleared. If the read-only
item's flag is cleared before the failure is answered, the job later parks once on a question about
an item that was already deleted; any answer lets it continue. Fix: clear `asked` when `goes_on`
gets `keep_going == false`. Left open because the path depends on timing between slices and no
deterministic failing test was found.
