# 0233. Ask before deleting read-only items; network shares have no trash

- **Status**: Accepted
- **Date**: 2027-01-02
- **Area**: Operations / Windows
- **Related**: OpenSpec change `2027-01-02-delete-read-only-and-share-trash`

## Context

Windows refuses to delete a file or folder that carries the read-only attribute. Quickthorn reported each one as "Access denied" and left it, so deleting a folder from a network share full of read-only files half-failed with no way forward. Total Commander asks instead, with an option that covers every later read-only item.

On the same share, a delete asked "Delete to Trash?" although Windows has no Recycle Bin for network paths, so the trash step could not do what the prompt promised.

## Decision

1. A permanent delete job carries a `ReadOnlyPolicy` chosen when it is submitted: `Ask`, `Delete`, `Skip` or `Fail`. The default is `Fail`, which keeps the old result but says the item is read-only.
2. With `Ask`, a refused read-only item parks the job on its own question kind (`ParkedDecisions::ReadOnly`), next to collisions and failures. It is answered with `Command::ResolveReadOnly`: Delete or Skip, for this item or for every later read-only item in the job. Cancel is the ordinary `CancelJob`. Delete clears the attribute and removes the item. An answer for every later item is saved in the job journal.
3. The desktop, the TUI and a `workspace` session submit `Ask`. The one-shot `quickthorn-cli delete` keeps `Fail` unless `--delete-read-only` is given.
4. On Windows, a UNC path or a drive letter that Windows reports as a network drive has no trash. This is decided from the path and the drive type alone, without contacting the server. `file.trash` then asks to delete permanently, as it already does for other places without a trash.

## Alternatives considered

- **Always clear the attribute and delete.** Removes protection the user or another program set on purpose, with no prompt.
- **A user setting for read-only deletion.** One more switch; the job-level "Delete all read-only" answer covers the real need.
- **Treating read-only as an ordinary failure with Retry.** Retry would be refused again; the answer the user needs is "delete it anyway".
- **Asking the Windows shell whether a Recycle Bin exists for the path.** Slow on an unreachable share and done under the dispatch lock; the path already tells.

## Consequences

### Positive

- Deleting read-only items on network shares works from every frontend, with one question per job at most when the user answers for all.
- The trash prompt on a network share is honest about a permanent delete.

### Negative

- Journal format 20 is written for jobs with a non-`Fail` policy; older Quickthorn binaries refuse such queues.
- A job that skipped read-only items ends `CompletedWithErrors` without a recorded failure.
