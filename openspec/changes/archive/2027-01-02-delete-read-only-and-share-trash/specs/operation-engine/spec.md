## MODIFIED Requirements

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

## ADDED Requirements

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
