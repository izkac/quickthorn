## ADDED Requirements

### Requirement: A job parked on a read-only item is presented and answerable
The desktop queue surfaces SHALL present a job parked on a read-only question with the same
prominence as a collision: counted in the attention summary, reachable from the drawer and
the details dialog, and shown automatically like the collision card. The question SHALL name
the item, say that it is read-only, and offer **Delete**, **Delete all read-only**,
**Skip**, **Skip all read-only** and **Cancel**, each reachable from the keyboard; Cancel
cancels the job. Only decisions the engine reports as available SHALL be offered. It SHALL
follow "Parked work never blocks the workspace": Esc dismisses without deciding.

#### Scenario: The question appears
- **WHEN** a delete job parks on a read-only file
- **THEN** the desktop shows the read-only question naming that file, with the five answers

#### Scenario: Delete all read-only answers for the rest of the job
- **WHEN** the user chooses **Delete all read-only**
- **THEN** the answer is dispatched for that job as delete for all later read-only items and the job leaves the awaiting-decision state

#### Scenario: Cancel stops the job
- **WHEN** the user chooses **Cancel**
- **THEN** the job is cancelled and the items already removed stay removed

#### Scenario: Dismissal does not decide
- **WHEN** the question is dismissed with Esc
- **THEN** the job stays parked and can be answered later from the queue
