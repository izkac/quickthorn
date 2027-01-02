## ADDED Requirements

### Requirement: The TUI answers read-only questions
A job parked on a read-only question SHALL surface in the TUI like a parked collision: a
banner and a bounded decision dialog that names the item, says it is read-only, and offers
delete, delete all read-only, skip, skip all read-only and cancel through the ordinary answer
and cancel commands. The dialog SHALL keep its addressed job across resize and queue changes,
and Escape SHALL dismiss it without answering.

#### Scenario: A read-only question can be answered from the TUI
- **WHEN** a delete job parks on a read-only file
- **THEN** the TUI offers the five answers and choosing delete all read-only dispatches that answer for the addressed job

#### Scenario: Escape leaves the job parked
- **WHEN** the dialog is dismissed with Escape
- **THEN** the job stays parked and no answer is dispatched
