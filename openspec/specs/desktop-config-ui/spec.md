# desktop-config-ui Specification

## Purpose
Desktop Config UI: a modal five-section overlay (Appearance, Keymap, Tools, Version control, General)
with sidebar search, visual theme tiles, independent density/icon-size controls, a
bounded live sample, and existing keymap/tools/general editing contracts. Product
logic stays in core settings and keymap commands.

## Requirements

### Requirement: A Config UI overlay presents settings in named sections

The desktop shell SHALL provide a modal Config UI overlay presenting the user-configurable
surface in named sections — appearance, file colours, keymap, tools, version control, general behavior, and Total Commander compatibility. It SHALL follow the
shell's established overlay contract: a native modal dialog, dismissable by the same path every
other overlay uses, and it SHALL suppress workspace chords while open so a keystroke aimed at the
dialog cannot also drive the panes.

#### Scenario: The overlay opens and closes

- **WHEN** the Config UI is opened and then dismissed
- **THEN** it is modal while open, and after dismissal the workspace regains keyboard focus with
  no pending chord state left behind

#### Scenario: Sections are reachable

- **WHEN** the Config UI is open
- **THEN** each section can be selected, and selecting one shows that section's controls without
  closing the overlay

#### Scenario: Workspace chords do not leak while it is open

- **WHEN** a chord bound to a workspace command is pressed while the Config UI is open
- **THEN** that command does not execute

#### Scenario: File colours is a named section

- **WHEN** the Config UI is open
- **THEN** a File colours section is listed and selecting it shows the rule list without closing the overlay

### Requirement: The Total Commander section gathers compatibility switches
Settings SHALL provide a Total Commander section with one switch per behavior that differs from Total Commander's defaults: `ui.right_click_selects`, `keymap.preset` (`vanilla-tc`), `keymap.quick_search` (`command_line`), `ui.keep_marks`, `ui.confirm_drop`, `ui.rename_selects_extension`, `tools.open_created_file_in_editor`, `ui.exact_sizes` and `ui.folder_brackets`. On SHALL mean Total Commander's default. A saved switch SHALL apply to both panes at once. **Turn all on** and **Reset to default** SHALL each save in one write, and a reset SHALL leave a setting alone when its switch is already off. A refused write SHALL leave the stored value shown, with the reason.

#### Scenario: Everything at once
- **WHEN** the user chooses Turn all on
- **THEN** one update stores every Total Commander value and every switch shows on

#### Scenario: Reset keeps another typing choice
- **WHEN** `keymap.quick_search` is `off` and the user chooses Reset to default
- **THEN** `keymap.quick_search` stays `off`

### Requirement: The theme is selectable from the desktop window

The Config UI SHALL let a user select among the shipped themes and apply the choice immediately,
without a restart. The selection SHALL persist through the settings store, so it survives a
restart, and SHALL be the same stored value any other surface reads.

This closes a gap in which the theme-cycle command shipped registered but with no binding and no
picker, leaving no desktop input able to change the theme at all.

#### Scenario: Selecting a theme applies it immediately

- **WHEN** a theme is selected in the Config UI
- **THEN** the shell renders in that theme without a restart

#### Scenario: The selection survives a restart

- **WHEN** a theme is selected and the shell is restarted
- **THEN** it starts in the selected theme

#### Scenario: The picker reflects the stored value

- **WHEN** the Config UI is opened after the theme was changed by any other means
- **THEN** the picker shows the stored theme rather than a stale default

### Requirement: The keymap editor lists every command with its live bindings

The Config UI SHALL list every registered command with its title and **all** the chords it is
currently bound at, filtered by a text query. The listing SHALL come from the keymap actually in
effect — including the user's overrides and the selected preset — so it can never disagree with
what the keys do.

#### Scenario: The list reflects an override, not the shipped default

- **WHEN** a chord has been rebound and the keymap editor is opened
- **THEN** the listing shows the rebound chord against its command

#### Scenario: A command bound at several chords shows all of them

- **WHEN** a command that is bound at more than one chord is listed
- **THEN** every one of its chords is shown, not a single representative

#### Scenario: The filter narrows the list

- **WHEN** a text query is entered
- **THEN** the list narrows to matching commands

### Requirement: A chord is rebound by pressing it, and the result reports what it displaced

The keymap editor SHALL let a user bind a command by pressing the desired chord. Capture SHALL
transcribe the raw key event without resolving or executing it, so an armed field cannot trigger
the command the chord is currently bound to.

On success the editor SHALL report the commands that chord no longer reaches. Reporting nothing
when a binding was displaced hides the one fact the user needs after moving a binding.

#### Scenario: Pressing a chord binds it

- **WHEN** the user arms a command's binding field and presses an unused chord
- **THEN** that command becomes bound at that chord, and the listing reflects it

#### Scenario: An armed field does not execute the chord it captures

- **WHEN** the user arms a binding field and presses a chord that is currently bound to some other
  command
- **THEN** that other command does not execute

#### Scenario: Displacing an existing binding is reported

- **WHEN** the user binds a command to a chord that another command currently reaches
- **THEN** the rebind succeeds and the editor names the command that chord no longer reaches

#### Scenario: A refusal is shown, not swallowed

- **WHEN** a rebind is refused — because the command requires arguments a bare chord cannot supply,
  or because a bound shorter prefix would prevent the chord from ever firing
- **THEN** the editor shows the refusal's reason and the binding is unchanged

### Requirement: Bindings can be unbound, reset, and switched by preset

The keymap editor SHALL let a user unbind a chord, reset a single command's binding to the shipped
default, reset every override at once, and switch between the shipped keymap presets. Each SHALL
take effect on the live keymap and persist.

#### Scenario: Resetting one command restores its shipped binding

- **WHEN** a rebound command is reset
- **THEN** it is bound at the chord the shipped map binds it to

#### Scenario: Resetting everything clears all overrides

- **WHEN** reset-all is confirmed
- **THEN** every command is bound as it is with no overrides present

#### Scenario: Switching preset changes what a deviated chord does

- **WHEN** the preset is switched
- **THEN** the chords that preset redefines resolve to their new commands, and the listing shows it

### Requirement: Settings are editable and reflect what was stored

The Config UI SHALL let a user edit the editor, viewer, panel and safety
settings, writing each through the same typed update path any other surface
uses. After a write the UI SHALL show the value the store actually holds, so a
value the store refused can never be displayed as saved. The editor control
MUST explain that an empty value resolves `VISUAL`, then `EDITOR`, then the
supported-platform default.

#### Scenario: A setting round-trips

- **WHEN** a setting is changed in the Config UI and the overlay is reopened
- **THEN** the new value is shown, and it is the value on disk

#### Scenario: A refused value is not shown as saved

- **WHEN** a value the settings store refuses is submitted
- **THEN** the refusal is surfaced and the displayed value remains the stored one

#### Scenario: Empty editor explains automatic fallback

- **WHEN** the stored editor value is empty and the Tools section is shown
- **THEN** the control explains the environment and platform fallback rather
  than presenting the editor as unconfigured

### Requirement: Permanent delete is confirmable from the desktop

When a permanent delete is refused for want of confirmation, the shell SHALL present a prompt
naming what would be deleted, and on acceptance SHALL re-issue the same delete as confirmed. The
shell renders the prompt; it does not decide the policy, which stays in core.

Without this the shipped default leaves the permanent-delete chord unusable in the desktop window,
with no in-app way to proceed.

#### Scenario: An unconfirmed permanent delete prompts

- **WHEN** the permanent-delete chord is pressed with the confirmation setting at its default
- **THEN** a prompt appears naming the target, and nothing is deleted yet

#### Scenario: Accepting the prompt deletes

- **WHEN** the prompt is accepted
- **THEN** the same target is permanently deleted through the ordinary queued path

#### Scenario: Dismissing the prompt deletes nothing

- **WHEN** the prompt is dismissed
- **THEN** the target still exists

#### Scenario: Disabling confirmation restores the direct path

- **WHEN** the confirmation setting is off and the permanent-delete chord is pressed
- **THEN** the delete proceeds without a prompt

### Requirement: Config UI edits both viewer Wrap defaults honestly

The desktop Config UI's Tools section SHALL expose separate keyboard-operable
controls for F3 Wrap and Quick View Wrap, initialized from
`Query::Settings`. Each change SHALL write through the typed settings command
and re-read stored state before presenting success. A refused write SHALL keep
the prior displayed value and show the core-produced reason.

#### Scenario: Keyboard user saves distinct Wrap defaults
- **WHEN** a keyboard user enables F3 Wrap and leaves Quick View Wrap disabled
- **THEN** both controls remain reachable and the stored settings report true and false respectively

#### Scenario: Refused Wrap write is not presented as saved
- **WHEN** the settings store refuses a Wrap update
- **THEN** the control returns to the prior stored state and the Config UI shows the typed failure reason

### Requirement: Density is selectable from the desktop window

The Config UI's appearance section SHALL let a user select among the three
row densities and apply the choice immediately, without a restart. The
selection SHALL persist through the settings store, so it survives a restart,
and SHALL be the same stored value any other surface reads.

#### Scenario: Selecting a density applies it immediately

- **WHEN** a density is selected in the Config UI
- **THEN** the listing re-renders at that density without a restart

#### Scenario: The selection survives a restart

- **WHEN** a density is selected and the shell is restarted
- **THEN** it starts at the selected density

#### Scenario: The picker reflects the stored value

- **WHEN** the Config UI is opened after the density was changed by any other
  means
- **THEN** the picker shows the stored density rather than a stale default

### Requirement: Trash is confirmable from the desktop

When `file.trash` is refused for want of confirmation, the shell SHALL present
a prompt through the same confirm-delete gate the permanent delete uses —
naming what would be trashed and showing the refusal's core-produced reason
whole — and on acceptance SHALL re-issue `file.trash` as confirmed. The prompt
wording for `file.trash` SHALL say the deletion goes to the trash and SHALL
NOT claim permanence; when core's reason states that some targets would be
permanently deleted (the ADR-0029 fallback), that reason SHALL be visible in
the prompt. The gate's single-prompt and staleness rules apply to trash
exactly as they do to permanent delete.

The desktop Config UI's safety surface SHALL expose a keyboard-operable
toggle for the confirm-trash setting beside the existing
confirm-permanent-delete one, writing through the typed settings command.

#### Scenario: An unconfirmed trash prompts

- **WHEN** the trash chord (F8 or Delete) is pressed with the confirm-trash
  setting at its default
- **THEN** a prompt appears naming the target with trash wording, and nothing
  is trashed yet

#### Scenario: Accepting the prompt trashes

- **WHEN** the trash prompt is accepted
- **THEN** the same target leaves its location through the ordinary queued
  trash job

#### Scenario: Dismissing the prompt trashes nothing

- **WHEN** the trash prompt is dismissed
- **THEN** the target still exists

#### Scenario: The fallback reason is shown

- **WHEN** core's refusal reason names targets that cannot go to the OS trash
  and would be permanently deleted
- **THEN** the prompt displays that reason text whole

#### Scenario: Disabling confirmation restores the direct path

- **WHEN** the confirm-trash setting is off and the trash chord is pressed
  over targets that all resolve an OS path
- **THEN** the trash proceeds without a prompt

#### Scenario: The Config UI toggles confirm-trash

- **WHEN** a keyboard user flips the confirm-trash toggle in the Config UI
- **THEN** the stored `[safety] confirm_trash` value changes accordingly and
  reopening shows the stored value

### Requirement: Delete confirmation action navigation

Trash and permanent-delete confirmations SHALL support Left/Right navigation
through their enabled action buttons in display order, wrapping at either end.
From initial dialog or target-list focus, navigation SHALL start relative to
the default Delete action. Moving focus SHALL perform no file operation and
SHALL NOT reach workspace shortcuts. Enter on a focused button SHALL activate
that action exactly once. Tab, Escape cancellation and vertical target-list
scrolling SHALL retain their native behavior.

Initial focus SHALL be on the default Delete button, which shows the focus
ring; the dialog itself SHALL NOT draw a focus ring around its whole surface.
On a trash confirmation, Delete permanently SHALL stand apart from Cancel and
Delete (first in display order, separated by space), never directly beside
Delete. A permanent-delete confirmation SHALL style its Delete action as danger;
a trash confirmation SHALL keep a calm subtitle and SHALL NOT show core's
internal "requires confirmation" sentence.

#### Scenario: F8 reaches Cancel and permanent delete by arrow

- **WHEN** a trash confirmation opens and the user presses Left twice
- **THEN** focus moves first to Cancel and then to Delete permanently, with no
  job submitted or target changed
- **AND** Enter on Cancel dismisses the prompt without deleting anything

#### Scenario: Arrow-selected destructive action matches Enter

- **WHEN** the user chooses an action with Left/Right and presses Enter
- **THEN** only that action runs, with the same target and staleness protection
  as clicking its button

#### Scenario: Permanent-delete prompt has only its own actions

- **WHEN** a permanent-delete confirmation opens and the user uses Left/Right
- **THEN** focus cycles only between Cancel and Delete

### Requirement: Icon size is editable from the Config UI
The Config UI's appearance section SHALL present an icon-size control alongside
the existing density control, showing the stored value, writing the chosen value
through the same settings path as every other field, and reporting a refused
value rather than appearing to succeed. The control SHALL carry an accessible
label naming what it changes, SHALL be reachable and operable by keyboard, and
its effect SHALL be visible in the panes without restarting the application.

#### Scenario: The control reflects what is stored
- **WHEN** the Config UI is opened with a non-default icon size stored
- **THEN** the icon-size control shows that stored value rather than the shipped
  default

#### Scenario: Choosing a size applies live and persists
- **WHEN** a user chooses a different icon size
- **THEN** the panes render at the new size immediately, and the value survives
  reopening the application

#### Scenario: Density and icon size are separately settable
- **WHEN** a user changes density and icon size in either order
- **THEN** both controls retain their own chosen values and neither resets or
  overrides the other

#### Scenario: A refused value is shown as refused
- **WHEN** a settings write for the icon size is refused
- **THEN** the Config UI surfaces the failure and continues to show the stored
  value, rather than displaying the rejected choice as if it had been saved

### Requirement: Settings composition matches the approved Appearance reference
The Config UI SHALL reproduce appearance-settings.png under the visual contract: modal dialog, left section navigation/search, content area, visual theme tiles, compact independent choices, sample listing and Done footer. It SHALL retain Appearance, Keymap, Tools, Version control and General, focus trapping, Escape dismissal, workspace-chord suppression and focus return. Small windows SHALL scroll content without hiding focused controls or the close action.

#### Scenario: Canonical Appearance view
- **WHEN** Settings opens in Daylight at the canonical measured viewport
- **THEN** its named regions match the reference within visual-contract tolerances and recorded corrections.

#### Scenario: Keyboard closure restores the workspace
- **WHEN** a keyboard user closes the redesigned dialog
- **THEN** focus returns to the invoking workspace target and no dialog chord changes pane state.

### Requirement: Visual appearance choices retain every supported setting
Appearance SHALL show four theme tiles in one group: Daylight for `light`, Dark, Night Quickthorn and System, wrapping on narrow windows. The System tile SHALL draw the light theme beside the chosen device-dark theme. Tiles SHALL reflect the chosen background and accent. The sample SHALL come first, followed by Theme, Background, Accent color, Density and Icon size. Active row, selected rows, hover, icon sets, folder color and folder tree SHALL be in a labeled group, Rows, icons and more, that is closed at first and keeps every existing control. Values SHALL persist through typed settings updates and the UI SHALL show only confirmed stored state as saved.

#### Scenario: Dark remains discoverable and selected
- **WHEN** stored theme is dark when Settings opens
- **THEN** its tile is visible and accurately selected without converting it to another theme.

#### Scenario: Appearance update is refused
- **WHEN** the settings store refuses a theme, background, accent, density or icon-size write
- **THEN** the prior committed value remains selected and the typed failure is visible; the footer does not claim success.

#### Scenario: Rapid appearance choices settle honestly
- **WHEN** several choices complete out of order
- **THEN** the controls and sample reflect the final committed settings, not a stale completion.

#### Scenario: Search reaches a setting in the closed group
- **WHEN** a user activates a search result for a setting inside Rows, icons and more
- **THEN** the group opens and that control receives visible focus

### Requirement: Appearance includes a bounded live file sample
Appearance SHALL render a small labeled synthetic sample listing using the same theme, row-height and clamped icon-size roles as real rows. It SHALL demonstrate directories, file types, selection and independent cursor. It MUST NOT mount a live workspace, enumerate a directory, move a real cursor or save a second preview preference. Copy SHALL state that changes apply immediately.

#### Scenario: Density and icon size are independent in the sample
- **WHEN** a user picks compact density and large icons
- **THEN** the sample and actual panes use the same compact geometry and clamp while preserving their independent cursor/selection state.

#### Scenario: Preview has no file-side effect
- **WHEN** the user changes appearance repeatedly
- **THEN** the sample updates without directory enumeration or file operations.

### Requirement: Settings search navigates to existing controls
The sidebar search SHALL match existing setting labels and descriptive keywords case-insensitively across every section, including File colours. Results SHALL name their setting and section, support keyboard navigation, and select/mount/focus the destination control on activation. File colours SHALL be findable by its label, the plain synonyms "colour", "color", "highlight" and "colour by file type", and its store id `file-colors`. Search MUST NOT read or index stored private values, execute a workspace command, arm key capture or replace the Keymap command filter. Empty queries SHALL restore normal section navigation; no matches SHALL show a clear no-results message.

#### Scenario: Search reaches a setting by keyboard
- **WHEN** a user searches for icon size and activates its result
- **THEN** Appearance opens and the icon-size choice group receives visible focus without changing its value.

#### Scenario: Search reaches file colours by a synonym
- **WHEN** a user searches for "highlight" and activates the File colours result
- **THEN** the File colours section opens with focus on its rule list

#### Scenario: No result has a recovery path
- **WHEN** a search has no matching label or keyword
- **THEN** the UI shows no results and clearing the query restores the normal section view.

#### Scenario: Escape is handled locally first
- **WHEN** Escape is pressed with a nonempty settings query
- **THEN** the query clears without a workspace action; subsequent normal dismissal uses the modal lifecycle.

### Requirement: Other settings sections preserve editing contracts under the new design
Keymap, Tools and General SHALL use the shared visual form/nav language without losing any existing controls, validation, conflicts, resets or confirmation behavior. Immediate-apply footer wording SHALL be limited to fields with that behavior; explicit save flows SHALL remain explicit.

#### Scenario: Tool and safety values survive restyling
- **WHEN** editor/viewer or general/safety values are edited and reopened
- **THEN** the displayed values match the typed settings store and failures remain actionable.

#### Scenario: Keymap capture still captures rather than executes
- **WHEN** a chord is entered into an armed rebind field
- **THEN** the existing rebind/conflict contract applies and no underlying workspace command runs.

### Requirement: Menu theme choices share truthful settings state
The toolbar theme picker SHALL use the same typed settings reads and writes as
Appearance, preserving IDs `light`, `night-quickthorn`, `system`, `dark` and the stored
default. On every open it SHALL read the current value; loading SHALL show no
guessed selection, and read failure SHALL expose Retry. Open Settings, Keyboard
Help and More appearance settings SHALL remain available during theme loading
or failure. System SHALL follow device appearance while remaining the saved choice.

#### Scenario: A change from another surface is reflected
- **WHEN** Appearance or CLI changes the theme and the menu is opened
- **THEN** its selected choice matches the actual stored value

#### Scenario: Initial read has no guessed default
- **WHEN** the theme read is pending or fails
- **THEN** the menu shows Loading theme or a read error with Retry and no asserted selected value

#### Scenario: System changes with the device
- **WHEN** System is saved and device appearance changes
- **THEN** the rendered theme follows the device and System remains selected

### Requirement: Theme save states retain the acknowledged choice
Theme writes SHALL be serialized through the shared settings path. During a
write the menu SHALL disable further theme commits, retain the acknowledged
selection and applied theme, and identify the attempted choice as Pending with
Saving status. Success SHALL apply and select the acknowledged result without
restart and persist across restart. Failure SHALL keep the previous value and
show an inline error plus Retry for the attempted theme. Dismissing the popover
SHALL NOT cancel a dispatched write or lose a late failure; the existing global
settings-error surface SHALL own failures after dismissal. Stale reads SHALL
NOT overwrite newer acknowledged state.

#### Scenario: Successful theme change survives restart
- **WHEN** a theme write succeeds and Quickthorn restarts
- **THEN** both the workspace and reopened menu reflect that persisted theme

#### Scenario: Pending theme does not masquerade as saved
- **WHEN** Daylight is saved and a Night Quickthorn write is still pending
- **THEN** Daylight stays applied and checked while Night Quickthorn is marked Pending

#### Scenario: Refused theme can be retried
- **WHEN** the settings store rejects Night Quickthorn and the user chooses Retry
- **THEN** the previous theme remains applied until the repeated Night Quickthorn write succeeds

#### Scenario: Late failure remains visible
- **WHEN** the popover closes before a pending write fails
- **THEN** the shell reports that failure through existing settings-error handling without reopening the popover

### Requirement: Help customization opens the exact Keymap context
Customize shortcuts in Help SHALL close Help and open Settings in Keymap through
the existing shared overlay owner. Customize this shortcut in command details
SHALL additionally pass its stable command ID, select and scroll to that exact
command after the live registry loads, and keep existing keymap editing controls.
A missing target SHALL show Command no longer available and disable target
editing rather than silently selecting another command. Help-originated visits
SHALL expose Back to Keyboard Help. Other Settings visits SHALL NOT show this
contextual return action.

#### Scenario: Exact-command handoff
- **WHEN** Customize this shortcut is activated for panel.swap
- **THEN** Settings opens Keymap with panel.swap selected and its current bindings and actions visible

#### Scenario: Missing target is reported
- **WHEN** the requested command ID is absent after Keymap loads
- **THEN** its actions are disabled, the missing-command state is shown and Back to Keyboard Help remains available

#### Scenario: Ordinary Settings has no stale return link
- **WHEN** Settings opens independently of a Help handoff
- **THEN** it contains no Back to Keyboard Help action from a previous visit

### Requirement: Returning from Keymap preserves Help intent and fresh bindings
The shell SHALL retain Help query, category and Without shortcuts during a
contextual Keymap visit. Back to Keyboard Help SHALL follow existing settings
write/dismiss rules, wait for pending writes rather than discard them, close
Settings and request a fresh complete Help registry. Focus SHALL return to the
originating disclosure if visible, otherwise search. Existing capture, refusal,
displacement reporting, unbind/reset/preset and persistence behavior SHALL remain
unchanged. Done from Settings SHALL end the contextual visit and restore the
workspace origin. A later independent Help opening SHALL start with empty query,
All commands and Without shortcuts off.

#### Scenario: Rebind and return refreshes the reference
- **WHEN** a user changes a binding in the contextual Keymap visit and chooses Back
- **THEN** Help retains its filters and shows the acknowledged current binding from a fresh query

#### Scenario: Back waits for a pending write
- **WHEN** Back is activated while Keymap persistence is in progress
- **THEN** the write is not discarded and any failure remains visible under the existing settings lifecycle

#### Scenario: Done ends the contextual visit
- **WHEN** the user chooses Done in Settings and later opens Help independently
- **THEN** the workspace regained origin focus and the new Help visit uses its initial filters

### Requirement: The keymap editor shows and removes argument-bearing bindings
The Settings Keymap section SHALL list every chord of a command, including argument-bearing chords, with each argument-bearing chord's resolved target (favorite label, missing, needs repair or unavailable). A favorite chord SHALL offer Remove shortcut, which resets that chord, and Change, which re-captures a chord for the same favorite ID after the core binding preview. Capturing a new chord from the command-level control SHALL continue to create argument-free bindings only; new favorite shortcuts SHALL be created from the favorites manager or quickthorn-cli. Keymap search SHALL match favorite labels of bound chords.

#### Scenario: Favorite chord is listed with its target
- **WHEN** the Keymap section is opened with `Alt+Shift+H` bound to favorite `Quickthorn`
- **THEN** the Go to Favorite command shows `Ctrl+D` and `Alt+Shift+H → Quickthorn`, each with its own controls

#### Scenario: Removing a missing favorite's chord
- **WHEN** a chord points to a missing favorite and the user chooses Remove shortcut
- **THEN** the chord is reset, the row no longer lists it and the chord resolves to its lower-layer binding or to nothing

### Requirement: Folder suggestion settings are editable and truthful
The Config UI SHALL present, next to 8b's recent-folders setting:

- a "Suggest frequently used folders" switch, whose description states that local folder visits are learned on this device only and that turning it off deletes what was learned;
- nested "Include network folders" and "Include removable drives" switches;
- an "Excluded folders" pattern editor with add and remove, inline validation, and a visible count against the 64-pattern limit;
- a "Clear suggestions…" button.

When recent folders are off, the nested controls SHALL be disabled and shown as effectively off. Clear suggestions SHALL ask for confirmation that states the current number of records. Clear and turning suggestions off SHALL report their actual outcome, including any file that could not be deleted. Every control SHALL write through the shared typed settings or command path and SHALL display the stored value afterwards. Settings search SHALL find these controls under suggestions, frequent, history and exclude. The Config diagnostics SHALL list the folder-suggestions store alongside the other stores when it was recovered from corruption, is inactive, or has a pending deletion.

#### Scenario: Turning off reports deletion
- **WHEN** the user turns off Suggest frequently used folders while records exist
- **THEN** the switch shows off as stored, a confirmation states that learned folders were deleted, and the picker no longer shows Suggested

#### Scenario: Clear asks with a count
- **WHEN** the user activates Clear suggestions with 137 records stored
- **THEN** a confirmation states 137 folders; Cancel changes nothing, and Confirm reports 137 cleared

#### Scenario: Invalid exclusion stays in the editor
- **WHEN** the user adds a relative pattern such as `docs/private`
- **THEN** the field shows the typed validation error, the draft text is kept, and the stored list is unchanged

#### Scenario: Diagnostics name a recovered store
- **WHEN** the workspace opened after backing up a corrupt suggestions file
- **THEN** the Config diagnostics list the folder-suggestions store with the reason and backup path

### Requirement: Config UI controls project places
The Config UI SHALL expose a keyboard-operable toggle for `navigation.project_places` in the section that holds navigation settings, initialized from the typed settings query and written through the shared typed update path. The change SHALL take effect without restart. Its description SHALL state that project places are read from `.quickthorn/places.toml` in local folders and only navigate. Sidebar search SHALL match it by project, places, `.quickthorn` and favorites. A failed write SHALL keep the prior acknowledged value and show the error.

#### Scenario: Toggle disables the Project section immediately
- **WHEN** the user turns project places off in the Config UI and opens the Favorites picker inside a project
- **THEN** no Project section appears and the setting reads back as disabled after restart

#### Scenario: Setting is findable
- **WHEN** the user types `.quickthorn` in the Config UI sidebar search
- **THEN** the project places toggle is listed with its section

### Requirement: File colour rules are editable, reorderable and previewed in Settings
The File colours section SHALL list rules in evaluation order with a colour swatch, the rule name, a plain-words summary of its conditions and an on/off switch. It SHALL let the user add, edit, duplicate, delete and reorder rules with the keyboard alone (move up/down controls with accessible names). The edit form SHALL use plain labels (for example "Names or patterns", "Modified within", "Larger than"), offer only valid palette slots by name with a swatch, and state when an attribute is unknown on this platform. It SHALL show core validation as the user types: the message names the problem and a fix, and the form cannot save what core would reject. A live preview SHALL colour the active pane's currently visible rows through `FileColorPreview`, falling back to the synthetic Appearance sample when no pane window is available. Saving SHALL be explicit, SHALL show saved only after the store confirms, and SHALL keep the user's edits with the typed reason on failure or conflict, offering Reload from file. With no rules, the section SHALL explain the feature in one sentence and offer Add suggested rules from the example set. It SHALL offer Reset to default (no rules) after confirmation. When the stored file failed to load, the section SHALL show the error and refuse to overwrite the file unless the user chooses Replace with my edits.

#### Scenario: Reorder changes the winning rule in the preview
- **WHEN** the user moves a "Large files" rule above an "Archives" rule with the keyboard while a large zip is visible in the active pane
- **THEN** the preview colours that zip with the Large files slot before anything is saved

#### Scenario: Invalid input explains the fix
- **WHEN** the user types `10s` into "Modified within"
- **THEN** the field shows that the minimum is 1 minute with an example, and Save is unavailable until it is fixed

#### Scenario: Save failure keeps edits
- **WHEN** saving fails because the file changed on disk
- **THEN** the section keeps the unsaved edits, states the conflict, and offers Reload from file without claiming success

#### Scenario: Empty state offers suggested rules
- **WHEN** no rules exist and the user chooses Add suggested rules
- **THEN** the example rules appear as unsaved edits with a live preview, and nothing is written until Save

### Requirement: Recent folders setting states that recents are kept on this device
The Config UI's recent-folders switch SHALL state in its description that recently visited local folders are kept on this device across restarts, that network and removable folders follow the existing include switches and exclusions, and that turning it off or using Clear recent folders deletes what was kept. Turning it off and Clear recent folders SHALL report their actual outcome, including any file that could not be deleted. Settings search SHALL find the switch under recent, history and folders. The Config diagnostics SHALL list the recent-folders store alongside the other stores when it was recovered from corruption, is a newer version left untouched, or has a pending deletion.

#### Scenario: Description explains persistence
- **WHEN** the user opens the navigation settings
- **THEN** the recent-folders switch's description states that recent local folders are kept on this device and that turning it off deletes them

#### Scenario: Turning off reports deletion
- **WHEN** the user turns the recent-folders switch off while recents are stored
- **THEN** the switch shows off as stored and a confirmation states that kept recent folders were deleted, or names the file that could not be deleted

#### Scenario: Recovered store appears in diagnostics
- **WHEN** the recent-folders file was moved aside as damaged at startup
- **THEN** Config diagnostics list the recent-folders store as recovered

### Requirement: Preview and apply desktop icons
The Appearance section SHALL offer keyboard-accessible file and toolbar selectors, a folder color, native application icons and JSON pack import. A sample SHALL show the draft without changing visible pane icons. Apply SHALL persist changes together and update the window after confirmation. Cancel SHALL discard the draft. Reset SHALL restore the defaults without deleting imported artwork.

#### Scenario: Applying fails
- **WHEN** a settings write fails
- **THEN** the previous live icons remain and the draft and error are visible for retry

#### Scenario: Unsupported pack
- **WHEN** a file exceeds 32 KiB or contains invalid geometry
- **THEN** import shows a correction and leaves the previous pack in place

### Requirement: Accent color choice with a custom color
Appearance SHALL offer the six named accents and a custom color as one keyboard-operable group, with each name available to assistive technology and the chosen name shown as text. Custom SHALL offer a color picker and a code field. Changing the picker SHALL preview the resolved color without saving; closing it or entering a valid code SHALL save. The control SHALL say when a color was made lighter or darker, or is close to the selection or warning colors. An invalid code SHALL be explained with an example, keep the user's text and leave the saved accent unchanged.

#### Scenario: Previewing a custom color
- **WHEN** a user moves through colors in the picker
- **THEN** the sample shows each resolved color, workspace panes do not change, and nothing is written until the choice is made

#### Scenario: Adjusted color
- **WHEN** a user enters `#ffff00` in Daylight
- **THEN** the accent is saved, a visible darker version is used, and the control says the color was darkened

#### Scenario: Invalid code
- **WHEN** a user enters `#12`
- **THEN** an example of a valid code is shown and the previous accent stays in use

### Requirement: Date and time formats are chosen in Appearance
Appearance SHALL offer **Date format** with Standard, European, British, US, ISO and Custom, each named format with an example, and **Time format** with a 24-hour and a 12-hour choice. Custom SHALL show Order, Separator and Year controls that start from the format in use, and a live example. Every choice SHALL save at once and apply to open panes without a restart. A refused write SHALL return the controls to the stored value and show the reason.

#### Scenario: Custom starts from the current format
- **WHEN** the date format is US and the user chooses Custom
- **THEN** the controls show month-day-year, slash and four digits, and nothing is written until one of them changes

#### Scenario: A refused save
- **WHEN** saving a date format fails
- **THEN** the control shows the stored format again with the reason

### Requirement: Style and device-dark choices
Appearance SHALL offer Style as Standard or Modern above the theme choices with one sentence explaining the effect. When System is the stored theme, it SHALL also offer which theme to use when the device is dark: Dark or Night Quickthorn for Standard, Carbon or Harbor for Modern. The light theme SHALL be Daylight for Standard and Porcelain for Modern. The toolbar SHALL use the same names. Both SHALL apply immediately, work with the keyboard, offer a reset to default and be found by Settings search under plain words including brightness, glare, contrast and night.

#### Scenario: Choosing Modern
- **WHEN** a user chooses Modern
- **THEN** the window, the sample and the theme tiles change together and the choice survives a restart

#### Scenario: Device choice is shown only when it matters
- **WHEN** the stored theme is an explicit theme
- **THEN** the device-dark choice is not shown and its stored value is kept
