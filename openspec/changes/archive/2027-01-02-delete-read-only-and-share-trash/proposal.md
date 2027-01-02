## Why

Deleting files that carry the read-only flag fails with "Access denied" and nothing asks the
user; a tester hit this on an SMB share where every file is read-only. Separately, on Windows
F8 on a network share offers "Move to Trash" for files and folders, although Windows has no
Recycle Bin for network paths, so the trash job then fails item by item.

## What Changes

- A permanent delete that reaches a read-only file or folder asks "*path* is read-only. Delete
  it anyway?" with Delete, Delete all read-only, Skip, Skip all read-only and Cancel, instead
  of failing. Delete clears the flag and deletes; if the delete still fails the flag is put
  back. The all-answers bind the rest of that job and survive a resumed job.
- A submit-time read-only policy (ask, delete, skip, fail) on permanent-delete jobs. It
  defaults to fail, so existing callers and journals behave as today; the desktop and TUI
  submit ask.
- A new parked question kind with its own answer command, reported in parked-job queries.
- `quickthorn-cli delete --delete-read-only` and `quickthorn-cli queue resolve-read-only <JOB>
  --decision delete|skip [--all]`.
- On Windows, UNC paths and mapped network drive letters report "no trash", decided from the
  path alone. `file.trash` there shows the existing permanent-delete warning for files and
  folders alike and submits a delete job.
- Desktop and TUI present the read-only question like the collision question.
- The operation-engine rule "A plain permanent delete of a read-only file stays refused" is
  replaced by the ask/policy rule.

## Capabilities

### New Capabilities

(none)

### Modified Capabilities

- `operation-engine`: read-only targets of a permanent delete follow a read-only policy and
  can park on a read-only question; replaces the "stays refused" sentence.
- `frontend-api`: the read-only policy, the parked read-only question, its decisions in
  parked-job queries, its answer command, and headless answering.
- `os-trash`: on Windows, network shares count as places without trash.
- `queue-ui`: the desktop presents and answers the read-only question.
- `quickthorn-tui`: the TUI presents and answers the read-only question.

## Impact

- Crates: `quickthorn-api` (types, command, snapshots, generated TS bindings),
  `quickthorn-ops` (delete execution, parking, journal), `quickthorn-core` (dispatch of
  delete/trash commands), `quickthorn-platform` (Windows `has_no_trash`).
- Apps: `quickthorn-desktop` (queue card), `quickthorn-tui` (queue dialog), `quickthorn-cli`
  (flag, resolve command, JSON).
- Docs: `docs/running-quickthorn.md` CLI rows and delete/trash sections.
- Journals: the new policy and standing answer are additive fields; older journals read as
  policy fail.

## Decision record

[ADR-0233](../../../../docs/adr/0233-ask-before-deleting-read-only-items.md) records why a permanent delete asks before removing read-only items, and why Windows network shares have no trash.
