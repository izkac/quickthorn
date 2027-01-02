# keymap Specification

## Purpose
Defines Quickthorn's keyboard bindings and how core resolves chords to registered commands. It covers the shared default map, frontend variant layers, and validation of binding data.

## Requirements

### Requirement: Keymaps are data mapping chords to command ids
Keymaps SHALL be loaded from TOML data binding a chord to a command id with optional arguments. Keymap data MUST NOT contain behavior — only bindings — so that rebinding never requires a code change. Malformed keymap data MUST fail loading with a typed, actionable error rather than being silently ignored.

#### Scenario: Binding resolves to its command
- **WHEN** a keymap binds a chord to a registered command id and that chord is resolved
- **THEN** the resolution yields that command id

#### Scenario: Binding to an unknown command fails loudly
- **WHEN** a keymap binds a chord to a command id that is not registered
- **THEN** loading fails with an error naming the offending binding

#### Scenario: Malformed keymap is rejected
- **WHEN** a keymap file contains an unparseable chord
- **THEN** loading fails with an error identifying the chord and its location

### Requirement: Chord resolution happens in core
Key chord resolution SHALL be performed by `quickthorn-core`, including modifier and named-key parsing and multi-key prefix chords. Frontends forward key events and MUST NOT map keys to behavior themselves.

Until now this was verified only against `quickthorn-cli`, which resolves one chord per invocation and never feels latency. A graphical shell resolves a chord per keystroke, in a render loop, and is therefore the first frontend with a real incentive to cheat — handling arrow keys locally "just for responsiveness" is exactly how a second frontend becomes a rewrite instead of a data file. **If per-keystroke resolution proves too slow, the remedy is a core-side query returning the binding table, never a keymap in the frontend.**

#### Scenario: Modified chord resolves
- **WHEN** the chord `Ctrl+PgUp` is resolved against the default map
- **THEN** the parent-directory command id is returned

#### Scenario: Prefix chord awaits its second key
- **WHEN** the first key of a two-key prefix chord is resolved
- **THEN** the resolver reports a pending prefix state rather than a command

#### Scenario: Completed prefix chord resolves
- **WHEN** the second key of a pending prefix chord arrives
- **THEN** the bound command id is returned and the pending state clears

#### Scenario: Unbound chord resolves to nothing
- **WHEN** a chord with no binding is resolved
- **THEN** no command is returned and no error is raised

#### Scenario: A graphical frontend maps no keys itself
- **WHEN** the desktop shell's rendering layer is inspected
- **THEN** it forwards chords to core for resolution and contains no mapping from keys to commands

### Requirement: Variant layers overlay a base map
The keymap system SHALL support layering a variant map over a base map, where the variant adds or overrides bindings without redefining the base. This exists so the terminal-safe alternates `quickthorn-tui` needs at Phase 3½ are a data file rather than a code change.

#### Scenario: Variant adds an alternate chord
- **WHEN** a variant layer binds an additional chord to a command already bound in the base map
- **THEN** both chords resolve to that command

#### Scenario: Variant overrides a base binding
- **WHEN** a variant layer binds a chord that the base map binds to a different command
- **THEN** the variant's binding wins

### Requirement: Total Commander default map ships as the default
The shipped default keymap SHALL implement the Total Commander bindings for the navigation and selection commands, together with the documented deviations for quick filter and the command palette.

It SHALL additionally bind the file operations the engine backs, at the chords `ARCHITECTURE.md` §7.1 names: `F5` copy, `F6` move, `Shift+F6` rename in place, `F7` new directory, `Shift+F4` create new file, and `Shift+Delete` permanent delete.

It SHALL also bind `F2` to `file.rename` as a secondary rename alias (Explorer, Directory Opus and Double Commander habit; a documented deviation from TC, whose `F2` re-reads the panel — the `vanilla-tc` preset restores that as `nav.refresh`). `Shift+F6` stays the primary rename chord.

Shift+`Up`/`Down`/`Home`/`End`/`PgUp`/`PgDn` SHALL bind the keyboard range commands with `additive = true`, so a Shift range keeps marks made with `Insert`/`Space` (Total Commander behaviour); `Ctrl+Shift` variants stay additive too. A user keymap may rebind them with `additive = false` for the replacing (Explorer-style) range.

The permanent-delete chord SHALL be spelled `Shift+Delete`. §7.1 writes it informally as `Shift+Del`, and the chord grammar names that key `Delete`; the short form is rejected as an unrecognised key name and the binding would fail to load rather than fail loudly.

#### Scenario: TC navigation bindings resolve
- **WHEN** `Tab`, `Enter`, `Backspace`, `Ctrl+PgUp`, `Ctrl+PgDn`, `Ctrl+R`, `Ctrl+U`, `Ctrl+T`, and `Ctrl+W` are resolved against the default map
- **THEN** each yields its corresponding Total Commander command

#### Scenario: TC selection bindings resolve
- **WHEN** `Insert`, `Space`, `Ctrl+A`, and the numeric pad select, deselect, and invert chords are resolved
- **THEN** each yields its corresponding selection command

#### Scenario: TC file operation bindings resolve
- **WHEN** `F5`, `F6`, `Shift+F6`, `F7`, `Shift+F4`, and `Shift+Delete` are resolved against the default map
- **THEN** each yields its corresponding file operation command

#### Scenario: F2 is a rename alias
- **WHEN** `F2` and `Shift+F6` are resolved against the default map
- **THEN** both yield `file.rename`

#### Scenario: Shift ranges keep existing marks
- **WHEN** `Shift+Down` is resolved against the default map
- **THEN** it yields `select.range_down` with `{"additive": true}`

#### Scenario: The default map loads without an unrecognised chord
- **WHEN** the shipped default keymap is loaded
- **THEN** every chord in it parses, and no binding is silently dropped

### Requirement: Enter activates the current pane item

The default pane Enter binding SHALL dispatch `file.activate` for the current row. Explicit navigation-only bindings, including Ctrl+PageDown, SHALL retain `nav.enter` semantics. Text inputs, dialogs, viewers and rename editors that own Enter SHALL consume it without also activating a pane item. User keymap overrides SHALL remain authoritative.

#### Scenario: Enter and double-click agree
- **WHEN** the same ordinary file is current and Enter is pressed in pane context
- **THEN** the same single-target activation used by double-click runs once

#### Scenario: Editor owns Enter
- **WHEN** Enter is pressed while a filename editor owns input
- **THEN** only the edit action runs and no file activation occurs

### Requirement: Default bindings are snapshot-guarded
The default keymap SHALL be covered by a committed snapshot of command ids and their default bindings. Changing or removing a default binding MUST fail CI until the snapshot is deliberately updated in the same change, making the Total Commander compatibility contract mechanically enforced rather than prose.

#### Scenario: Silent binding change fails CI
- **WHEN** a default binding is changed without updating the committed snapshot
- **THEN** the snapshot test fails

#### Scenario: Deliberate change passes with an updated snapshot
- **WHEN** a default binding is changed and the snapshot is updated in the same change
- **THEN** the snapshot test passes

### Requirement: Delete-to-trash chords bind recoverable delete
The default keymap SHALL bind `F8` and `Delete` to `file.trash`. Those chords MUST NOT bind to `file.delete_permanent`. Permanent deletion SHALL remain on `Shift+Delete` only.

#### Scenario: F8 and Delete resolve to trash
- **WHEN** `F8` and `Delete` are resolved against the default map
- **THEN** both name `file.trash`

#### Scenario: Permanent delete is not on F8 or Delete
- **WHEN** the default map is enumerated
- **THEN** neither `F8` nor `Delete` names `file.delete_permanent`

### Requirement: Shift+F4 binds create file
The default keymap SHALL bind `Shift+F4` to `file.create`. That chord MUST NOT bind to a permanent-delete command; optional post-create editor launch SHALL be controlled by `file.create` arguments and settings rather than rebinding `Shift+F4`.

#### Scenario: Shift+F4 resolves to create
- **WHEN** `Shift+F4` is resolved against the default map
- **THEN** it yields `file.create`

### Requirement: A terminal keymap variant ships as data
`quickthorn-core` SHALL ship a terminal keymap variant that layers over the default
Total Commander map, adding or overriding chords that terminals commonly cannot
deliver and terminal-specific UI entry points without redefining the whole
base map. It SHALL bind F2 to `queue.panel_open` and F12 to
`ui.pane_details_open`. F3–F8, Tab, Enter and Backspace MUST retain their default
commands; the base default map MUST remain unchanged by either terminal entry.
User bindings and explicit masks SHALL take priority, including pane inspection.

#### Scenario: Layered map keeps F8 on trash
- **WHEN** the default map is layered with the terminal variant and `F8` is resolved
- **THEN** the result is `file.trash` (or the recoverable-delete command id if renamed)

#### Scenario: Variant adds an alternate without removing the base chord
- **WHEN** the terminal variant adds an alternate chord for a command already bound in the base
- **THEN** both the base chord and the alternate resolve to that command

#### Scenario: F2 opens the TUI job panel entry point
- **WHEN** F2 is resolved against the default map layered with the terminal variant
- **THEN** the result is `queue.panel_open` with no arguments

#### Scenario: Base map is unchanged by the terminal entry point
- **WHEN** F2 is resolved against the base default map without the terminal variant
- **THEN** it does not resolve to `queue.panel_open`; it stays the base map's `file.rename` alias

#### Scenario: User override can replace the terminal binding
- **WHEN** a user keymap layer rebinds or masks F2 after the terminal variant
- **THEN** the composed map follows the user layer and the TUI does not intercept F2 locally

#### Scenario: Inspection is terminal-only
- **WHEN** F12 is resolved with the terminal variant and no user overrides
- **THEN** it resolves to `ui.pane_details_open`, while the base map leaves F12 unbound

#### Scenario: Rebinding or masking inspection is authoritative
- **WHEN** a user layer rebinds or explicitly masks F12
- **THEN** the terminal follows that resolution without a local unbound fallback

#### Scenario: Existing terminal compatibility remains
- **WHEN** F2, F3–F8, Tab, Enter and Backspace are resolved in the terminal map
- **THEN** F2 opens Jobs and the other keys retain the shipped default behavior

### Requirement: Alt+F5 binds pack
The default keymap SHALL bind `Alt+F5` to `file.pack`. That chord MUST NOT bind to `file.copy`.

#### Scenario: Alt+F5 resolves to pack
- **WHEN** `Alt+F5` is resolved against the default map
- **THEN** it yields `file.pack`

#### Scenario: F5 remains copy
- **WHEN** `F5` is resolved against the default map
- **THEN** it yields `file.copy`

### Requirement: Alt+F7 binds find files
The default keymap SHALL bind `Alt+F7` to `find.start`. That chord MUST NOT
remain unbound for find once this capability ships, and MUST NOT bind to an
unrelated file-operation command.

#### Scenario: Alt+F7 resolves to find.start
- **WHEN** `Alt+F7` is resolved against the default keymap
- **THEN** the resolution yields `find.start`

### Requirement: F3 opens the internal viewer
The default keymap SHALL bind the chord `F3` to the `view.open` command id so
Total Commander muscle memory opens the internal viewer.

#### Scenario: F3 resolves to view.open
- **WHEN** the chord `F3` is resolved against the default keymap
- **THEN** the resolution yields command id `view.open`

### Requirement: Ctrl+Q toggles quick view
The default keymap SHALL bind the chord `Ctrl+Q` to the `view.quick_toggle`
command id so Total Commander muscle memory toggles the inactive-pane quick
view.

#### Scenario: Ctrl+Q resolves to view.quick_toggle
- **WHEN** the chord `Ctrl+Q` is resolved against the default keymap
- **THEN** the resolution yields command id `view.quick_toggle`

### Requirement: F4 opens the external editor
The default keymap SHALL bind the chord `F4` to the `file.edit` command id so
Total Commander muscle memory opens the configured external editor. `Shift+F4`
MUST remain bound to `file.create` (create-only; no editor launch).

#### Scenario: F4 resolves to file.edit
- **WHEN** the chord `F4` is resolved against the default keymap
- **THEN** the resolution yields command id `file.edit`

#### Scenario: Shift+F4 stays create-only
- **WHEN** the chord `Shift+F4` is resolved against the default keymap
- **THEN** the resolution yields command id `file.create`

### Requirement: Ctrl+M opens multi-rename preview
The default keymap SHALL bind the chord `Ctrl+M` to the
`file.multi_rename.preview` command id so the Total Commander multi-rename
tool entry point is headless-resolvable.

#### Scenario: Ctrl+M resolves to file.multi_rename.preview
- **WHEN** the chord `Ctrl+M` is resolved against the default keymap
- **THEN** the resolution yields command id `file.multi_rename.preview`

### Requirement: F9 opens a terminal in the pane directory
The default keymap SHALL bind the chord `F9` to the `shell.open_terminal`
command id. The chord `Space` SHALL remain bound to `select.toggle_size`.

#### Scenario: F9 resolves to shell.open_terminal
- **WHEN** the chord `F9` is resolved against the default keymap
- **THEN** the resolution yields command id `shell.open_terminal`

#### Scenario: Space remains select.toggle_size
- **WHEN** the chord `Space` is resolved against the default keymap
- **THEN** the resolution yields command id `select.toggle_size`

### Requirement: Ctrl+H toggles hidden entries

The default keymap SHALL bind the chord `Ctrl+H` to the `panel.toggle_hidden`
command id. This is a Total Commander-authentic addition to the shipped map,
not a deviation, so it needs no entry in the deliberate-deviations table — but
it does change the snapshot-guarded default map, so the binding snapshot and
the `docs/ARCHITECTURE.md` §7.1 table SHALL be updated deliberately alongside
it.

#### Scenario: Ctrl+H resolves to panel.toggle_hidden

- **WHEN** the chord `Ctrl+H` is resolved against the default keymap
- **THEN** the resolution yields command id `panel.toggle_hidden`

#### Scenario: The default map still resolves its existing chords

- **WHEN** the chords the compatibility contract names are resolved against
  the default keymap
- **THEN** each still yields the command id it yielded before this change

### Requirement: Ctrl+F opens quick-filter editing
The shipped desktop/default keymap SHALL bind Ctrl+F to `ui.quick_filter_open`. `nav.quick_filter` SHALL have no shipped default chord and SHALL remain dispatchable with explicit pattern arguments.

#### Scenario: Ctrl+F resolves without applying an empty filter
- **WHEN** core resolves Ctrl+F in the default keymap
- **THEN** it resolves to `ui.quick_filter_open` with no arguments rather than `nav.quick_filter`

### Requirement: Ctrl+L opens inline path editing
The shipped desktop/default keymap SHALL bind Ctrl+L to the no-argument UI entry command `ui.path_edit_open` (a documented deviation: TC's Ctrl+L calculates occupied space). The `vanilla-tc` preset keeps it, since Quickthorn has no separate occupied-space command.

#### Scenario: Ctrl+L resolves to the path editor
- **WHEN** core resolves Ctrl+L in the default keymap
- **THEN** it resolves to `ui.path_edit_open` with no arguments

### Requirement: F1 opens live-keymap Help through core resolution
The shipped default keymap SHALL bind `F1` to `ui.help_open` and `Ctrl+Comma` (the comma key; a literal `,` is the chord-sequence separator) to `ui.settings_open`, and the bindings SHALL be snapshot-guarded with the rest of the default map. Help MUST open only when the active keymap resolves the entered chord to that command; the desktop MUST NOT intercept F1 independently of core resolution.

#### Scenario: Default F1 resolves to Help
- **WHEN** the default keymap resolves the F1 chord
- **THEN** it returns `ui.help_open`

#### Scenario: Rebinding changes F1 behavior
- **WHEN** the active keymap moves `ui.help_open` away from F1 or binds F1 to another command
- **THEN** the desktop follows the new core resolution and does not hardcode Help on F1

### Requirement: Ctrl+Shift+F opens quick-view search without displacing Ctrl+F

The shipped default keymap SHALL bind Ctrl+Shift+F to
`view.quick_search_open`. Ctrl+F SHALL remain bound to
`ui.quick_filter_open`, including while quick view is enabled, so the active
pane retains its filter shortcut. The new binding SHALL be snapshot-guarded
and resolvable through core like every other shipped chord.

#### Scenario: Quick-view search chord resolves through core
- **WHEN** Ctrl+Shift+F is resolved against the shipped default keymap
- **THEN** it yields `view.quick_search_open` with no fixed search criteria

#### Scenario: Existing Ctrl+F remains the pane filter
- **WHEN** Ctrl+F is resolved against the same map
- **THEN** it still yields `ui.quick_filter_open` and is not rebound to viewer search

### Requirement: Ctrl+Z binds global file undo
The shipped default keymap SHALL bind `Ctrl+Z` to `file.undo`, and the binding
SHALL be snapshot-guarded. Frontends MUST forward the chord to core and MUST
NOT implement undo locally. User and variant layers MAY rebind or mask it
through the existing keymap rules.

#### Scenario: Ctrl+Z resolves through core
- **WHEN** `Ctrl+Z` is resolved against the shipped default keymap
- **THEN** the result is `file.undo`

#### Scenario: User override still wins
- **WHEN** a user keymap layer rebinds or masks `Ctrl+Z`
- **THEN** the composed map follows that user layer instead of forcing global undo

### Requirement: Default Shift navigation extends file selection

The default keymap SHALL bind Shift+Up/Down/PageUp/PageDown/Home/End and their Ctrl+Shift additive variants to core range commands in pane context. Text inputs and viewers that own those keys SHALL retain their own input behavior. Existing Insert, Space, pattern, Ctrl+A and user override semantics SHALL remain available.

#### Scenario: Default map drives ranges
- **WHEN** the default map resolves Shift+PageDown in a focused pane
- **THEN** core receives anchored page-range intent with the current viewport capacity

#### Scenario: Text input owns the key
- **WHEN** Shift+Home is pressed in an editing input
- **THEN** text is selected in that input and no file-selection command is dispatched

### Requirement: Filename quick search and preview-content search are distinct
Filename quick search SHALL use the configured typing mode only while a file list owns keyboard input. Explicit shortcuts SHALL retain their commands. The existing preview-content search SHALL be clearly named as searching within the preview, with compatible routing for existing bindings.

#### Scenario: A preview shortcut keeps its meaning
- **WHEN** the existing preview-content search shortcut executes
- **THEN** it opens search within the preview and is labeled accordingly rather than implying filename search

### Requirement: Shift+F2 binds in-pane directory comparison
The default keymap SHALL bind `Shift+F2` to `panel.compare_dirs`, matching Total Commander's Compare Directories chord, covered by the default keymap snapshot.

#### Scenario: Shift+F2 resolves to panel.compare_dirs
- **WHEN** `Shift+F2` is resolved against the default keymap
- **THEN** it yields `panel.compare_dirs`

### Requirement: Daily TC ergonomics chords ship in the default keymap
The default keymap SHALL bind `Ctrl+Equal` to `nav.match_other_pane`, `Alt+Num +` to `select.same_extension`, `Alt+Num -` to `select.deselect_same_extension`, and `Num /` to `select.restore_previous`. All four chords SHALL be covered by the default keymap snapshot.

#### Scenario: Ergonomics chords resolve to registered commands
- **WHEN** `Ctrl+Equal`, `Alt+Num +`, `Alt+Num -`, and `Num /` are resolved against the default keymap
- **THEN** each resolves to its corresponding registered command id without unrecognized chord errors

### Requirement: Remaining Total Commander file and view chords ship in the default keymap
The default keymap SHALL bind `Alt+Enter` to `file.properties`, `Shift+F5` to `file.copy_same_folder`, `Ctrl+Up` to `nav.open_in_new_tab`, `Ctrl+Num +` to `select.all`, `Ctrl+Num -` to `select.clear`, `Ctrl+F1` to `view.compact` and `Ctrl+F2` to `view.details`. The terminal variant SHALL bind `Alt+Enter` to `ui.pane_details_open`, because a terminal has no system Properties window.

#### Scenario: The chords resolve
- **WHEN** these chords are resolved against the default keymap
- **THEN** each yields the command named above, and the terminal variant yields `ui.pane_details_open` for `Alt+Enter`

### Requirement: Alt+Shift+Enter calculates all subfolder sizes
The default keymap SHALL bind `Alt+Shift+Enter` to `select.calculate_all_dir_sizes`, the Total Commander chord for sizing every subfolder of the current panel. `select.clear_dir_sizes` SHALL ship without a default chord. The binding SHALL be covered by the default keymap snapshot.

#### Scenario: Alt+Shift+Enter resolves to the space-usage scan
- **WHEN** `Alt+Shift+Enter` is resolved against the default keymap
- **THEN** it yields `select.calculate_all_dir_sizes`

#### Scenario: Clearing has no default chord
- **WHEN** the default keymap is searched for a binding of `select.clear_dir_sizes`
- **THEN** none is found, and the command is still listed in the command registry

### Requirement: Command dock chords ship in the default keymap
The default keymap SHALL bind `Ctrl+`` ` to `cmdline.focus`, `Ctrl+E` to
`cmdline.recall_previous`, `Ctrl+Enter` to `cmdline.insert_name`,
`Ctrl+Shift+Enter` to `cmdline.insert_path`, and `Alt+F8` to
`cmdline.history_open`. `Ctrl+X` SHALL remain file Cut in the pane. The dock's
in-line editing keys (Up, Down, Tab, Enter, Shift+Enter, Esc, and Ctrl+E /
Ctrl+X history walking while the dock has focus) are editable-target keys and
SHALL NOT reach pane bindings. The default-bindings snapshot SHALL be updated in
the same change.

#### Scenario: Ctrl+Enter resolves to insert name
- **WHEN** core resolves `Ctrl+Enter` with the default keymap in pane scope
- **THEN** it resolves to `cmdline.insert_name`

#### Scenario: Ctrl+X still cuts files
- **WHEN** core resolves `Ctrl+X` with the default keymap in pane scope
- **THEN** it resolves to the existing file cut command

### Requirement: The terminal variant reaches the dock
The terminal keymap variant SHALL bind `Ctrl+O` to `cmdline.focus` in pane
scope, because many terminals cannot deliver `Ctrl+`` `. Insert commands whose
chords a terminal cannot distinguish SHALL stay reachable from the Commands
palette. Picker-scoped `Ctrl+O` bindings SHALL keep their meaning inside
pickers.

#### Scenario: Ctrl+O focuses the dock in the TUI
- **WHEN** core resolves `Ctrl+O` with the terminal variant in pane scope
- **THEN** it resolves to `cmdline.focus`

### Requirement: vanilla-tc maps Ctrl+P to insert the pane folder
The `vanilla-tc` preset SHALL bind `Ctrl+P` to `cmdline.insert_dir`, restoring
TC's "copy path to command line". `file.copy_path` SHALL remain available from
the palette and context menu.

#### Scenario: vanilla-tc Ctrl+P inserts the folder
- **WHEN** core resolves `Ctrl+P` with the `vanilla-tc` preset in pane scope
- **THEN** it resolves to `cmdline.insert_dir`

### Requirement: Folder tree chords ship in the default keymap
The default keymap SHALL bind, in pane scope, `Ctrl+F8` to `tree.pane_toggle`, `Ctrl+Shift+F8` to `tree.panel_cycle` and `Alt+F10` to `tree.focus`, matching Total Commander's tree chords. All three SHALL be covered by the default keymap snapshot.

#### Scenario: Tree chords resolve in pane scope
- **WHEN** `Ctrl+F8`, `Ctrl+Shift+F8` and `Alt+F10` are resolved against the default keymap in pane scope
- **THEN** they yield `tree.pane_toggle`, `tree.panel_cycle` and `tree.focus`

### Requirement: Tree focus has its own data-driven key scope
While a folder tree has keyboard focus, core SHALL resolve chords in a tree scope before pane scope. The default tree scope SHALL bind `Up`, `Down`, `Home`, `End`, `PgUp` and `PgDn` to `tree.cursor` with the matching move; `Right` to `tree.expand`; `Left` to `tree.collapse`; `Enter` to `tree.open {"target":"default"}`; `Shift+Enter` to `tree.open {"target":"other"}`; `Ctrl+R` to `tree.reload`; and `Esc` and `Tab` to `tree.unfocus`. Chords not bound in tree scope SHALL fall through to pane scope except file-operation commands, which SHALL be refused in tree focus with a typed reason that says to open the folder in a pane. Tree-scope bindings SHALL be keymap data, overridable by user keymaps, and covered by the default keymap snapshot.

#### Scenario: Enter in tree focus opens, not activates
- **WHEN** a tree has focus and `Enter` is resolved
- **THEN** it yields `tree.open` with `{"target":"default"}`, not `file.activate`

#### Scenario: F5 in tree focus is refused
- **WHEN** a tree has focus and `F5` is dispatched
- **THEN** no job is queued and the typed refusal says to open the folder in a pane

#### Scenario: Pane chords still work from the tree
- **WHEN** a tree has focus and `Ctrl+Shift+F8` is pressed
- **THEN** it resolves through pane scope to `tree.panel_cycle`

### Requirement: Ctrl+Y and Ctrl+Shift+Z bind global file redo
The default keymap SHALL bind `Ctrl+Y` and `Ctrl+Shift+Z` to `file.redo`, covered by the default keymap snapshot.

#### Scenario: Redo chords resolve in default keymap
- **WHEN** `Ctrl+Y` and `Ctrl+Shift+Z` are resolved against the default keymap
- **THEN** both resolve to `file.redo`

### Requirement: Alt+F9 binds unpack and Alt+Shift+F9 binds test archive
The default keymap SHALL bind `Alt+F9` to `file.unpack` and `Alt+Shift+F9` to `file.archive_test`, matching Total Commander archive chords, and both bindings SHALL be snapshot-guarded.

#### Scenario: Archive chords resolve in default keymap
- **WHEN** `Alt+F9` and `Alt+Shift+F9` are resolved against the default keymap
- **THEN** they yield `file.unpack` and `file.archive_test` respectively

### Requirement: Ctrl+Shift+F5 binds create link
The default keymap SHALL bind `Ctrl+Shift+F5` to `file.create_link`, matching Total Commander's link-creation chord. The binding SHALL be covered by the default keymap snapshot. The terminal variant SHALL NOT add `Ctrl+X` prefix sequences for link creation, because they would shadow the existing `Ctrl+X` bindings.

#### Scenario: Ctrl+Shift+F5 resolves to create link
- **WHEN** `Ctrl+Shift+F5` is resolved against the default keymap
- **THEN** it yields `file.create_link`

#### Scenario: Ctrl+X keeps its existing meaning in the terminal variant
- **WHEN** `Ctrl+X` is resolved against the terminal keymap variant
- **THEN** it resolves as before this change and is not a prefix for a link command

### Requirement: Keymap bindings support validated user_command.run IDs
User keybindings in `keymap.toml` SHALL support binding chords to `user_command.run` with `{ id = "<command-id>" }`, validating the command ID format through `binding_args_schema` at load time without colliding with existing default or Command Dock chords.

#### Scenario: Keymap binds a chord to a user command by ID
- **WHEN** `keymap.toml` binds `Ctrl+Alt+G` to `user_command.run` with `args = { id = "open-git-gui" }`
- **THEN** keymap resolution returns `user_command.run` with that validated `id`

### Requirement: Thumbnail view and grid movement chords
The default keymap SHALL bind `Ctrl+Shift+F1` to `view.thumbnails_toggle` (Total Commander's Thumbnails view chord), `Left`/`Right` to `cursor.left`/`cursor.right`, and `Shift+Left`/`Shift+Right` to `select.range_left`/`select.range_right`, covered by the default keymap snapshot.

#### Scenario: Ctrl+Shift+F1 resolves to view.thumbnails_toggle
- **WHEN** `Ctrl+Shift+F1` is resolved against the default keymap
- **THEN** it yields `view.thumbnails_toggle`
