# os-trash Specification

## Purpose
Move selected paths into the OS trash / recycle facility through a
`quickthorn-platform` port and a thin queued engine job (`file.trash`, F8/Delete,
`quickthorn-cli trash`). Permanent delete stays on `VfsProvider::delete` /
Shift+Delete; trash refusal never falls through to permanent removal.

## Requirements

### Requirement: The platform can move paths into the OS trash
`quickthorn-platform` SHALL expose a portable trash port that moves a filesystem path into the operating system's trash or recycle facility. Implementations SHALL exist for the supported desktop OSes Quickthorn ships, and tests SHALL be able to inject a fake that records moves without touching a real recycle bin.

The port MUST NOT permanently delete the path. Callers that need permanent removal use `VfsProvider::delete`.

#### Scenario: A successful trash removes the path from its original location
- **WHEN** trash is asked to move an existing file path it supports
- **THEN** the path is no longer present at the original location and the call succeeds

#### Scenario: A fake trash is recoverable in tests
- **WHEN** a test injects FakeTrash, trashes a path, then asks the fake to restore it
- **THEN** the path is present again at the original location

#### Scenario: Unsupported or refused trash fails without deleting
- **WHEN** the platform cannot trash a path (unsupported volume, missing API, permission)
- **THEN** the call returns a typed error and the path remains at its original location

### Requirement: Trash is a thin queued job
The operation engine SHALL accept a trash job request naming one or more targets. It SHALL plan one item per target and attempt to resolve each to an OS path for the platform trash port.

When `to_os_path` succeeds, trash execution MUST invoke the platform trash port and MUST NOT call `VfsProvider::delete`. If the platform then refuses, the item fails and the path MUST remain — no fall-through to permanent delete (ADR-0025).

When `to_os_path` returns `VfsError::Unsupported`, trash execution MAY call `VfsProvider::delete` to remove the entry (ADR-0029) — required for archive members and other non-OS paths so F8 is not a dead chord. That path is not OS-recoverable trash.

Trash jobs SHALL appear in the ordinary job queries and MAY be paused or cancelled between items. Item failures SHALL be recorded.

#### Scenario: A trash job settles after moving every target
- **WHEN** a trash job over two supported files runs to completion against FakeTrash
- **THEN** both paths are gone from their originals, the job completes cleanly, and FakeTrash recorded both moves

#### Scenario: A refused target does not permanently delete
- **WHEN** a trash job includes a path whose OS path resolved and the platform then refuses
- **THEN** that item is recorded as a failure, the path still exists, and no `VfsProvider::delete` ran for it

#### Scenario: Unsupported OS path deletes via the provider
- **WHEN** a trash job targets a path whose provider reports `to_os_path` as Unsupported (for example a mounted archive member)
- **THEN** the item completes by removing the entry through `VfsProvider::delete` without requiring FakeTrash or OS trash

#### Scenario: Trash is observable on the job surface
- **WHEN** a trash job is submitted
- **THEN** `Query::Jobs` lists it with a trash verb and progress in items

### Requirement: Recoverable delete is a registered command and default binding
The command registry SHALL contain `file.trash` for moving the current selection to the OS trash. The default keymap SHALL bind `F8` and `Delete` to that command. `file.delete_permanent` SHALL remain bound only to `Shift+Delete`.

#### Scenario: F8 and Delete dispatch trash
- **WHEN** `F8` or `Delete` is resolved against the default map
- **THEN** both resolve to `file.trash`

#### Scenario: Permanent delete stays Shift+Delete-only
- **WHEN** the default map is enumerated for `file.delete_permanent`
- **THEN** its only binding is `Shift+Delete`

#### Scenario: The palette offers trash distinctly from permanent delete
- **WHEN** the registry is enumerated
- **THEN** it includes `file.trash` with a title that does not claim the deletion is permanent, and `file.delete_permanent` still names permanence

### Requirement: The CLI can trash through the same job path
`quickthorn-cli` SHALL provide a `trash` subcommand that submits a trash job against a queue directory and waits for settlement when requested, using the same engine path as desktop `file.trash`.

#### Scenario: CLI trash removes a fixture file via FakeTrash or platform
- **WHEN** `quickthorn-cli trash` is run against a writable fixture with an attached engine
- **THEN** the named path leaves its original location through the trash job, not through permanent delete

### Requirement: Permanent delete requires explicit confirmation while configured

`file.delete_permanent` SHALL accept a confirmation argument defaulting to
unconfirmed. While the confirm-permanent-delete setting is on — which it is by
default — an unconfirmed call SHALL be refused with a typed
`ConfirmationRequired` error naming what would have been deleted, and nothing
SHALL be deleted. A call carrying explicit confirmation SHALL proceed. With
the setting off, an unconfirmed call SHALL proceed as it did before this
change.

A confirmation that follows such a refusal and carries no capture of its own
SHALL apply only to what that refusal named: when the listing, the marks or
the cursor's row changed in between, it SHALL be refused and nothing SHALL be
deleted. This holds for `file.delete_permanent` and `file.trash` alike, and
for either one confirming the other's refusal. A mark on a file that no longer
exists SHALL neither count as chosen nor block the call.

The policy lives in core rather than in each frontend so that one guarantee
has one implementation and stays drivable headless; a confirmation that exists
only in a GUI dialog is not a guarantee the CLI or the TUI can honour.

#### Scenario: Unconfirmed permanent delete is refused by default

- **WHEN** `file.delete_permanent` is dispatched without confirmation and the
  setting is at its default
- **THEN** a typed confirmation-required error naming the target is returned
  and the target still exists

#### Scenario: Confirmed permanent delete proceeds

- **WHEN** `file.delete_permanent` is dispatched carrying explicit
  confirmation
- **THEN** the target is permanently deleted through the same queued job path
  as before

#### Scenario: The marked file vanishes before the confirmation arrives

- **WHEN** a permanent delete of the only marked file is refused for
  confirmation, that file is then removed outside Quickthorn, and the delete is
  confirmed
- **THEN** the confirmation is refused, and the file under the cursor still
  exists

#### Scenario: Disabling the setting restores unprompted deletion

- **WHEN** the confirm-permanent-delete setting is off and
  `file.delete_permanent` is dispatched without confirmation
- **THEN** the target is permanently deleted without a refusal

#### Scenario: Trash confirmation is governed separately

- **WHEN** `file.trash` is dispatched with the confirm-permanent-delete
  setting on but the confirm-trash setting off, over targets that all resolve
  an OS path
- **THEN** it proceeds without requiring confirmation — trash answers to its
  own setting, not this one

#### Scenario: The CLI can confirm

- **WHEN** `quickthorn-cli` is asked to permanently delete a fixture path with its
  confirmation flag
- **THEN** the path is deleted; without the flag it reports the typed
  confirmation-required refusal and deletes nothing

### Requirement: Trash requires confirmation while configured, and always over the permanent fallback

`file.trash` SHALL accept a confirmation argument defaulting to unconfirmed.
While the confirm-trash setting is on — which it is by default — an
unconfirmed call SHALL be refused with the typed `ConfirmationRequired` error
naming what would be trashed, and nothing SHALL be submitted. A call carrying
explicit confirmation SHALL proceed. With the setting off, an unconfirmed call
whose every chosen target can resolve an OS path SHALL proceed as before.

Independently of the setting, when any chosen target's provider reports
`to_os_path` as `Unsupported` — the targets ADR-0029 sends to permanent
`VfsProvider::delete` — an unconfirmed call SHALL be refused, and the
refusal's reason SHALL state that those targets cannot go to the OS trash and
would be permanently deleted, naming them. Turning the confirm-trash setting
off SHALL NOT disable this refusal.

The same refusal SHALL cover targets that resolve an OS path in a place the
platform trash port reports as having no trash, such as a network share the
Linux desktop mounted (GVfs). Once confirmed, `file.trash` SHALL submit a
permanent delete job for those targets and a trash job for the others. A trash
job itself SHALL still never delete a target whose OS path resolved.

The policy lives in core, like the permanent-delete confirmation: one
guarantee, one implementation, honoured by every frontend.

#### Scenario: Unconfirmed trash is refused by default

- **WHEN** `file.trash` is dispatched without confirmation and the
  confirm-trash setting is at its default
- **THEN** a typed confirmation-required error naming the target is returned
  and the target still exists

#### Scenario: Confirmed trash proceeds

- **WHEN** `file.trash` is dispatched carrying explicit confirmation
- **THEN** the target is trashed through the same queued job path as before

#### Scenario: A network share without a trash

- **WHEN** `file.trash` is dispatched without confirmation over a file on a
  GVfs share, with the confirm-trash setting off
- **THEN** it is refused, and the reason says the file would be permanently
  deleted
- **AND WHEN** the call is repeated with confirmation
- **THEN** a delete job removes the file

#### Scenario: Targets with and without a trash together

- **WHEN** a confirmed `file.trash` names a local file and a file on a GVfs share
- **THEN** the local file goes to the OS trash and only the file on the share is
  permanently deleted

#### Scenario: Disabling the setting restores unprompted trash for OS paths

- **WHEN** the confirm-trash setting is off and `file.trash` is dispatched
  without confirmation over targets that all resolve an OS path
- **THEN** the trash job is submitted without a refusal

#### Scenario: The permanent fallback confirms even with the setting off

- **WHEN** the confirm-trash setting is off and `file.trash` is dispatched
  without confirmation over a target whose provider reports `to_os_path` as
  `Unsupported`
- **THEN** a typed confirmation-required error is returned whose reason names
  that target as one that would be permanently deleted, and the target still
  exists

#### Scenario: A confirmed fallback trash still deletes via the provider

- **WHEN** `file.trash` is dispatched carrying explicit confirmation over such
  a target
- **THEN** the item completes through `VfsProvider::delete` exactly as the
  trash job specifies (ADR-0029)

### Requirement: Trash reports exact restore capability
The portable trash port SHALL return either a versioned exact restore receipt
or a successful-but-not-restorable reason for each moved item. A receipt SHALL
identify the platform trash item and original path without relying on filename
recency. OS-specific receipt representation MUST remain inside
`quickthorn-platform`.

#### Scenario: Restorable trash returns identity
- **WHEN** the platform can enumerate and restore the exact item it moved
- **THEN** trash success includes a receipt that resolves back to that item after restart

#### Scenario: Platform limitation does not fake identity
- **WHEN** the platform moves an item to trash but cannot identify it for programmatic restore
- **THEN** trash succeeds with a non-restorable reason and no guessed receipt

### Requirement: Restore refuses collisions and twins
The trash port SHALL restore only the item named by its receipt or by its inventory key with an identity proof. It SHALL refuse when any of the following holds:
- the destination path is occupied;
- the receipt or item is missing, stale or already spent;
- a lookup by path only matches several trash items that cannot be distinguished.

An item addressed by its exact platform identity SHALL be restorable even when other trash items share its original path. Receipts and inventory items SHALL use one identity-checked restore implementation. Refusal MUST leave the occupying path untouched. On Windows, the restore SHALL veto any overwrite or merge in the shell progress sink and recheck the destination immediately before moving.

#### Scenario: Occupied original path blocks restore
- **WHEN** a new file exists at a receipt's original path
- **THEN** restore returns a typed collision and neither the new file nor the trash item is removed

#### Scenario: Exact identity restores one of several twins
- **WHEN** three trash items share an original path and one is restored by its inventory key while the path is free
- **THEN** that exact item is restored and the other two remain in the trash

#### Scenario: Changed item behind a key refuses
- **WHEN** an inventory key's item was restored by another application and a different item now carries the same name
- **THEN** restore returns `MissingOrSpent` and changes nothing

### Requirement: Captured destructive commands resolve atomically
`file.trash` and `file.delete_permanent` SHALL accept an optional plain `capture` scope while preserving existing confirmation settings, permanent-fallback classification and operation engine. Core SHALL validate pane/tab/source and selection ownership, and check directory generation, source and epoch and resolve the entire chosen set under ONE listing-table lock. It MUST NOT drop missing selected rows, consult a fresh cursor fallback, restore old marks or resolve a recycled slot after capture changes. Typed refusal SHALL enqueue no destructive job. Captured fed-Find commands SHALL address exactly the stable full-path hit from the same session and cursor and refuse changed or missing hit/session/overlay ownership without falling through to directory marks.

This pins operation request creation to observed listing ownership. It does not pin physical filesystem objects against later external path replacement after enqueueing. Strict refusal on any directory listing generation change is permitted; explicit cancellation and reopening captures fresh state.

Captured directory resolution SHALL copy native basenames under that same table lock and construct native targets internally; lossy display text MUST NOT select a distinct replacement-character alias. Native name arrays SHALL NOT cross the API boundary.

#### Scenario: A late watch replacement cannot retarget confirmation
- **WHEN** a real incremental watch deletes a chosen entry and recycles its slot immediately before confirmed row resolution, leaving the enumeration epoch unchanged
- **THEN** the captured command checks the changed generation inside the same table lock and refuses without enqueueing or deleting the replacement

#### Scenario: A deletion cannot reduce or redirect the chosen set
- **WHEN** a captured selected row disappears without replacement
- **THEN** confirmation refuses the whole operation instead of deleting only remaining marks or a fresh cursor fallback

#### Scenario: Fed Find acts on its visible full-path hit
- **WHEN** a fed pane has unrelated underlying directory marks and a captured hit is confirmed
- **THEN** Trash/delete acts on that exact hit and preserves unrelated directory marks; changed hit/session/overlay ownership refuses with all surviving files intact

#### Scenario: Legacy confirmation remains compatible
- **WHEN** null, empty or confirmed-only arguments omit capture
- **THEN** historical current-selection targeting and the existing confirmation/permanent-subset policy remain unchanged

#### Scenario: Native display aliases cannot retarget captured operations
- **WHEN** the chosen native name and a distinct valid-UTF name share the same lossy display
- **THEN** captured Trash/delete removes only the exact native chosen path and preserves the alias and unrelated bytes

### Requirement: Windows can ask for consent to recycle protected items

Quickthorn SHALL allow the Windows shell to request elevation for a Recycle Bin operation that requires it. Each selected item SHALL have its own outcome. Declining consent SHALL leave the affected item in place without an automatic retry or a suggestion to delete it permanently.

#### Scenario: Approve the shell prompt

- **WHEN** a user approves elevation to recycle a protected file on a supported volume
- **THEN** Windows moves the file into the Recycle Bin and Quickthorn reports success for that file

#### Scenario: Decline the shell prompt

- **WHEN** a user declines elevation
- **THEN** the affected item remains in place and the job records a refusal

### Requirement: The platform can enumerate the user's trash
`quickthorn-platform` SHALL expose a trash inventory port next to the `Trash` port. The inventory port SHALL return the current user's trash items, each with these fields:
- an opaque, versioned item key;
- the native name;
- the original path (or unknown);
- the deletion time (or unknown);
- the size in bytes (or unknown, without a recursive walk);
- the kind;
- its source.

The port SHALL also return a status for each source: complete, partial, timed out, unreadable or not checked. It SHALL support cancellation between batches. OS-specific identity MUST stay inside `quickthorn-platform`.

- **Windows:** the current user's Recycle Bin folder on every local NTFS or ReFS volume, read directly from disk, newest deletion first. Original location, deletion date and size come from each item's `$I` record. The port SHALL list through the shell instead when items may exist where a direct read cannot see them: a known folder redirected to a share, a Recycle Bin on another file system, or a bin folder that cannot be read. Both ways SHALL report the same items with the same keys and fields. A record that cannot be read SHALL be counted as malformed.
- **Linux:** the freedesktop Trash specification. The sources are the home trash, plus `$topdir/.Trash/$uid` (only when that `.Trash` is a sticky, non-symlink directory) and `$topdir/.Trash-$uid` on each local or removable mount in the cached drive list. Each source has its own deadline. Network mounts SHALL be reported as not checked.
- **macOS:** the port SHALL report the inventory as unsupported, with a reason, and SHALL NOT read `~/.Trash`.

The fake SHALL serve a seeded inventory.

#### Scenario: Freedesktop item carries origin and date
- **WHEN** the Linux adapter reads a home trash whose `.trashinfo` records a percent-encoded `Path=` and a `DeletionDate=`
- **THEN** the item reports the decoded native original path and the converted deletion time

#### Scenario: Topdir trash resolves relative paths
- **WHEN** a `$topdir/.Trash-$uid` record holds a relative `Path=`
- **THEN** the original path is resolved under that topdir

#### Scenario: Insecure shared trash is ignored
- **WHEN** `$topdir/.Trash` exists without the sticky bit, or is a symlink
- **THEN** that directory is not read and the source is reported as unreadable

#### Scenario: macOS inventory is unsupported
- **WHEN** the inventory port is called on macOS
- **THEN** it returns an unsupported result with a reason and reads no trash directory

### Requirement: Trash items can be restored to a chosen local folder
The trash port SHALL restore an item, named by its inventory key and identity proof, into a supplied local destination folder without replacing anything. On Windows the restore SHALL go through the shell, with the consent behaviour of ADR-0160. On Linux it SHALL be a no-replace rename of the payload, followed by removal of its `.trashinfo` record and any `directorysizes` line for it. When that rename would cross file systems, the port SHALL return a typed `CrossVolume` error and leave the item in the trash.

#### Scenario: Restore to another folder on the same volume
- **WHEN** a FakeTrash item is restored into an empty destination folder
- **THEN** the item is present there with its original name and is gone from the inventory

#### Scenario: Linux cross-device restore refuses
- **WHEN** the rename reports a cross-device error
- **THEN** the port returns `CrossVolume`, and the payload and its `.trashinfo` are unchanged

### Requirement: Trash items can be permanently purged by identity
The trash port SHALL permanently delete only the item named by its inventory key and identity proof. When the item is missing, or its proof differs, the port SHALL refuse with `MissingOrSpent`. On Linux it SHALL remove the payload before the `.trashinfo` record. On Windows it SHALL delete through the shell without recycling. A failed purge MUST leave the item listed.

#### Scenario: Purge removes exactly one twin
- **WHEN** one of two items with the same original path is purged
- **THEN** only that item is gone and the other twin is still listed

### Requirement: On Windows, network shares have no trash
On Windows the platform trash port SHALL report a folder as having no trash when its path is a
UNC path (`\\server\share\…`, including the verbatim `\\?\UNC\…` form) or lies on a drive
letter Windows reports as a network drive. It SHALL decide from the path and the drive type
alone, without contacting the server. Local drive letters SHALL keep reporting a trash.

`file.trash` then treats such targets as it already treats places without trash: an
unconfirmed call is refused with the reason that they would be permanently deleted, for files
and folders alike, and a confirmed call submits a permanent delete job for them.

#### Scenario: A file on a network share
- **WHEN** `file.trash` is dispatched without confirmation over a file under `\\server\share`
  on Windows
- **THEN** it is refused and the reason says the file would be permanently deleted

#### Scenario: A folder on a network share
- **WHEN** `file.trash` is dispatched without confirmation over a folder under `\\server\share`
  on Windows
- **THEN** it is refused with the same permanent-delete reason as a file there

#### Scenario: A mapped network drive
- **WHEN** a folder lies on a drive letter Windows reports as a network drive
- **THEN** the trash port reports it as having no trash

#### Scenario: A local drive keeps its Recycle Bin
- **WHEN** a folder lies on a local fixed or removable drive letter
- **THEN** the trash port reports it as having a trash
