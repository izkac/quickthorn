## ADDED Requirements

### Requirement: Read-only deletion crosses the boundary as data
The API SHALL carry a read-only policy (ask, delete, skip, fail) on permanent-delete job
submissions, defaulting to fail when omitted. A parked-job query SHALL report a job parked on
a read-only question as its own question kind, naming the item and whether it is a file or a
folder, with the availability of delete and skip. The API SHALL expose a command answering
that question with the job identifier, a decision of delete or skip, an apply-to-all flag
that defaults to this item only, and an optional observed generation with the same meaning
as for collisions. The workspace commands that submit a permanent delete
(`file.delete_permanent` and the no-trash part of a confirmed `file.trash`) SHALL submit the
ask policy.

#### Scenario: The answer reaches the engine
- **WHEN** a frontend answers a job parked on a read-only question
- **THEN** the command carries the job identifier, delete or skip, and whether it applies to all later read-only items

#### Scenario: An omitted apply-to-all means this item only
- **WHEN** an answer without the apply-to-all field is deserialized
- **THEN** it applies to the parked item only

#### Scenario: The query names the read-only question
- **WHEN** a job is parked on a read-only question
- **THEN** its query reports the read-only question kind, the item's path and kind, and the available decisions

#### Scenario: Interactive deletes ask
- **WHEN** `file.delete_permanent` is confirmed over a read-only file
- **THEN** the submitted job parks on a read-only question instead of failing

### Requirement: The CLI deletes and answers read-only items
`quickthorn-cli delete` SHALL keep the fail policy unless `--delete-read-only` is given, which
SHALL submit the delete policy. `quickthorn-cli queue resolve-read-only <JOB> --decision
delete|skip [--all] [--generation N]` SHALL answer a job parked on a read-only question, and
SHALL refuse with a typed error when the job is not parked on one.

#### Scenario: The CLI removes read-only files when told to
- **WHEN** `quickthorn-cli delete --yes --delete-read-only` names a read-only file
- **THEN** the file is removed

#### Scenario: The CLI answers a parked read-only question
- **WHEN** a job parked on a read-only question is answered with `queue resolve-read-only --decision delete --all`
- **THEN** the job resumes and removes its read-only items

## MODIFIED Requirements

### Requirement: A headless caller can answer a parked job
The command surface SHALL let a non-interactive caller answer a parked job
without a graphical frontend, for collisions, failures and read-only questions.

A parked job that only the desktop can answer would make the CLI unable to
complete a transfer the engine is capable of finishing, and the engine is
deliberately frontend-agnostic.

#### Scenario: The CLI resolves a parked collision
- **WHEN** a job parked on a collision is answered through the command-line
  interface
- **THEN** the job resumes according to that decision

#### Scenario: The CLI resolves a parked failure
- **WHEN** a job parked on an item failure is answered through the command-line
  interface
- **THEN** the job resumes according to that decision

#### Scenario: The CLI resolves a parked read-only question
- **WHEN** a job parked on a read-only question is answered through the command-line
  interface
- **THEN** the job resumes according to that decision
