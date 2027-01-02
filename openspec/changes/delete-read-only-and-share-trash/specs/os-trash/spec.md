## ADDED Requirements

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
