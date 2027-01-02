# settings-store Specification

## Purpose
Define how Quickthorn reads, validates and saves typed user preferences, including defaults for settings absent from an older file.

## Requirements

### Requirement: Settings persist in a versioned, human-readable store

Quickthorn SHALL persist user settings in a typed TOML file named `settings.toml`
at the platform data directory (the same root `connections.toml` uses). The
file SHALL carry a top-level integer `version` (currently `1`) and the
following sections. The schema SHALL live next to the loader in `quickthorn-core`.

- `[ui]` — `theme` (`"system" | "dark" | "light" | "night-quickthorn"`) and
  `first_run_seen` (boolean), and `pane_split_percent` (integer 25–75, default `50`),
  and an optional `[ui.column_widths]` table — `ext`, `size`, `modified` (integers 24–640,
  CSS pixels), absent until the desktop's first column resize and not written while absent.
- `[keymap]` — `preset` (`"quickthorn-default" | "vanilla-tc"`).
- `[tools]` — `editor` (string; empty means automatic resolution through
  `VISUAL`, `EDITOR`, then the supported-platform default).
- `[viewer]` — `default_mode` (`"auto" | "text" | "hex"`). The set is
  deliberately narrower than the viewer's own mode enum: image is a detection
  outcome, not a preference a user can sensibly default every file to.
- `[panel]` — `show_hidden` (boolean), `sort_key`, and `sort_direction`.
- `[safety]` — `confirm_permanent_delete` (boolean, default `true`) and
  `confirm_trash` (boolean, default `true`).

The version SHALL remain `1`: every field above is optional and defaulted, so
these are additions rather than a migration.

A file the user can read and hand-edit is the point; opaque formats are a
config-UI prerequisite failure.

#### Scenario: First run writes defaults on first save

- **WHEN** no `settings.toml` exists and a setting is updated
- **THEN** the file is created with `version = 1` and all fields present,
  the untouched fields at their defaults

#### Scenario: Round trip preserves values

- **WHEN** `ui.theme` is set to `night-quickthorn` and `ui.first_run_seen` to
  `true`, saved, and loaded again
- **THEN** both values come back exactly

#### Scenario: Column widths round trip and validate

- **WHEN** `[ui.column_widths]` is saved as `ext = 64, size = 94, modified = 240` and loaded again
- **THEN** it returns exactly; a width below `24` or above `640` is refused naming
  `ui.column_widths.<column>` without writing, and a file without the table loads with no widths

#### Scenario: Pane split round trips and validates

- **WHEN** `ui.pane_split_percent` is saved as `63` and loaded again
- **THEN** it returns as `63`; values below `25` or above `75` are rejected without writing

#### Scenario: New sections round trip

- **WHEN** a value is set in each of `[keymap]`, `[tools]`, `[viewer]`,
  `[panel]`, and `[safety]` (both safety booleans), saved, and loaded again
- **THEN** every value comes back exactly

#### Scenario: A pre-existing v1 file keeps loading

- **WHEN** a `settings.toml` written before this change — `version = 1` with
  only a `[ui]` section, or with a `[safety]` section lacking
  `confirm_trash` — is loaded
- **THEN** loading succeeds, the present values are preserved, and every new
  field takes its default (`confirm_trash` loads as `true`)

#### Scenario: An out-of-set value earns a typed refusal

- **WHEN** a field whose values are an enumerated set is given a value outside
  that set
- **THEN** loading or updating fails with an error naming the offending key,
  and no field of that update is written

#### Scenario: Empty editor remains a valid stored default

- **WHEN** `tools.editor` is absent or stored as an empty string
- **THEN** settings loading succeeds without rewriting the value and
  `file.edit` performs automatic editor resolution

### Requirement: Load failures are loud and actionable; absence is not a failure

The loader SHALL treat a missing file as defaults. It SHALL fail fast with an
error naming the offending key or version when the file is malformed TOML,
has an unknown `version`, or has a field of the wrong type. Fields that are
absent SHALL take their defaults, so a newer schema version can add fields
without a migration.

#### Scenario: Missing file yields defaults

- **WHEN** `settings.toml` does not exist
- **THEN** loading succeeds with `ui.theme = "system"` and
  `ui.first_run_seen = false`

#### Scenario: Malformed file fails fast

- **WHEN** `settings.toml` contains invalid TOML
- **THEN** loading fails with an error that names the file and the parse
  problem, and no settings are silently reset

#### Scenario: Unknown version fails fast

- **WHEN** `settings.toml` declares `version = 99`
- **THEN** loading fails with an error stating the supported version

#### Scenario: Missing fields take defaults

- **WHEN** `settings.toml` declares `version = 1` and a `[ui]` section with
  only `theme = "dark"`
- **THEN** loading succeeds with `ui.first_run_seen = false`

### Requirement: Saves are atomic

Saving settings SHALL write to a temporary file and rename it over the
target, so a crash mid-save cannot leave a truncated `settings.toml`.

#### Scenario: Crash-safe save

- **WHEN** a save is interrupted
- **THEN** the previous complete file or the new complete file is on disk,
  never a partial one

### Requirement: Settings are drivable headless

Every settings read and write SHALL be possible through `quickthorn-cli` without a
running desktop shell (P2). The CLI SHALL expose showing current settings and
setting individual fields, including every field added to the schema.

#### Scenario: Set and read back via CLI

- **WHEN** `quickthorn-cli` sets `ui.theme` to `night-quickthorn` and then shows settings
- **THEN** the shown value is `night-quickthorn` and the file on disk contains it

#### Scenario: Every new field is settable and shown

- **WHEN** `quickthorn-cli` sets each newly added field and then shows settings
- **THEN** each value is reported back and present in the file on disk

#### Scenario: An unknown field name is refused

- **WHEN** `quickthorn-cli` is asked to set a field name the schema does not define
- **THEN** it fails with an error naming the unknown field and writes nothing

### Requirement: The v1 UI settings carry an optional function-key-bar visibility flag
The versioned settings store SHALL carry an optional `ui.fn_bar_hidden` boolean
that defaults to `false` when absent. It SHALL be added additively within schema
version 1 with no migration: settings files written before this key load with it
defaulted, and readers unaware of the key SHALL ignore it without error. Saved
settings SHALL serialize the flag alongside the other `ui` fields.

#### Scenario: Legacy file loads with the flag defaulted
- **WHEN** a v1 settings file without `ui.fn_bar_hidden` is loaded
- **THEN** the store reports `fn_bar_hidden = false` and does not fail

#### Scenario: Older reader ignores the new key
- **WHEN** a settings file containing `ui.fn_bar_hidden` is read by a build that predates the key
- **THEN** the unknown key is ignored and the rest of the settings load normally

#### Scenario: The flag round-trips through save
- **WHEN** `ui.fn_bar_hidden` is set to `true` and settings are saved and reloaded
- **THEN** the reloaded store reports `fn_bar_hidden = true`

### Requirement: F3 and quick-view Wrap choices persist independently

The v1 typed settings store SHALL carry optional boolean fields
`viewer.wrap_f3` and `viewer.wrap_quick_view`, both defaulting to false when
absent. Load/save, typed settings query/update, and `quickthorn-cli settings` SHALL
round-trip each field independently. A rejected write MUST leave the prior
stored values unchanged.

#### Scenario: Older settings keep unwrapped defaults
- **WHEN** a valid v1 settings file omits both Wrap fields
- **THEN** it loads with F3 wrapping false and quick-view wrapping false

#### Scenario: Wrap choices round-trip independently
- **WHEN** F3 wrapping is saved true and quick-view wrapping false
- **THEN** a fresh load and typed settings query report those exact distinct values

#### Scenario: Headless update changes one Wrap setting only
- **WHEN** the CLI updates `viewer.wrap_quick_view` without naming `viewer.wrap_f3`
- **THEN** only the quick-view value changes and the F3 value remains stored

### Requirement: The v1 UI settings carry an optional row-density choice

The versioned settings store SHALL carry an optional `ui.density` value of
`"compact"`, `"default"`, or `"comfortable"` that defaults to `"default"` when
absent. It SHALL be added additively within schema version 1 with no
migration: settings files written before this key load with it defaulted, and
readers unaware of the key SHALL ignore it without error. A value outside the
set SHALL be refused with a typed error and nothing SHALL be written. Saved
settings SHALL serialize the choice alongside the other `ui` fields, and the
setting SHALL be drivable headless like every other settings field.

#### Scenario: Legacy file loads with density defaulted

- **WHEN** a v1 settings file without `ui.density` is loaded
- **THEN** the store reports `density = "default"` and does not fail

#### Scenario: Out-of-set value refused

- **WHEN** an update names `ui.density = "cozy"`
- **THEN** the update is refused with a typed error and the stored file is
  unchanged

#### Scenario: The choice round-trips through save

- **WHEN** `ui.density` is set to `"compact"` and settings are saved and
  reloaded
- **THEN** the reloaded store reports `density = "compact"`

### Requirement: The F3 viewer's maximized preference persists

The v1 typed settings store SHALL carry an optional boolean field
`viewer.maximized_f3`, defaulting to false when absent. Load/save, typed
settings query/update, and `quickthorn-cli settings` SHALL round-trip the field
independently of every other setting, and a rejected write MUST leave the
prior stored value unchanged.

#### Scenario: Older settings default to not maximized

- **WHEN** a valid v1 settings file omits `viewer.maximized_f3`
- **THEN** it loads with the F3 maximized preference false

#### Scenario: Maximized preference round-trips independently

- **WHEN** `viewer.maximized_f3` is saved true without naming any other
  setting
- **THEN** a fresh load and typed settings query report it true and every
  other setting keeps its stored value

### Requirement: The v1 UI settings carry an optional icon-size choice

The versioned settings store SHALL carry an optional `ui.icon_size` value from a
documented bounded set, defaulting to a shipped value when absent. It SHALL be
added additively within schema version 1 with no migration: settings files
written before this key load with it defaulted, and readers unaware of the key
SHALL ignore it without error. A value outside the set SHALL be refused with a
typed error and nothing SHALL be written. The choice SHALL be independent of
`ui.density` — neither value SHALL constrain or override the other. Saved
settings SHALL serialize the choice alongside the other `ui` fields, and the
setting SHALL be drivable headless like every other settings field.

#### Scenario: Legacy file loads with icon size defaulted

- **WHEN** a v1 settings file without `ui.icon_size` is loaded
- **THEN** the store reports the shipped default and does not fail

#### Scenario: Out-of-set value refused

- **WHEN** an update names an `ui.icon_size` value outside the documented set
- **THEN** the update is refused with a typed error and the stored file is
  unchanged

#### Scenario: The choice round-trips through save

- **WHEN** `ui.icon_size` is set to a valid non-default value and settings are
  saved and reloaded
- **THEN** the reloaded store reports that value

#### Scenario: Icon size and density are independent

- **WHEN** `ui.density` and `ui.icon_size` are set to any combination of their
  valid values
- **THEN** both are stored and reported exactly as set, with neither adjusted to
  accommodate the other

### Requirement: Navigation settings carry folder-suggestion controls
The v1 settings store SHALL carry four optional fields in the `[navigation]` section that holds `navigation.record_recent_folders`:

- `navigation.folder_suggestions` (boolean), defaulting to the compiled gate-bound default;
- `navigation.suggest_network_folders` (boolean), defaulting to false;
- `navigation.suggest_removable_folders` (boolean), defaulting to false;
- `navigation.suggestion_exclusions` (array of strings), defaulting to empty, with at most 64 patterns of at most 512 UTF-8 bytes each.

The fields SHALL be added additively within version 1 without migration. Older files SHALL load with the defaults, and readers unaware of the fields SHALL ignore them. Typed settings query and update, the checked example file and `quickthorn-cli settings` SHALL round-trip each field independently. The CLI SHALL accept the exclusion list as a JSON array of strings. A wrong type, an invalid pattern or an over-bound list SHALL be refused with a typed error naming the key or the entry, and nothing SHALL be written. A saved change that alters the effective suggestion state SHALL trigger the folder-suggestions side effects: deletion when effectively disabled, and purging when exclusions are added.

#### Scenario: Legacy file loads with suggestion defaults
- **WHEN** a v1 settings file without the new fields is loaded
- **THEN** the exclusion list is empty, both include settings are false, and `folder_suggestions` equals the compiled default

#### Scenario: Fields round trip independently
- **WHEN** `navigation.suggest_network_folders` is set true and a two-pattern exclusion list is saved without naming any other field
- **THEN** a fresh load reports exactly those values, and every other setting keeps its stored value

#### Scenario: Bad list is refused without writing
- **WHEN** an update supplies `navigation.suggestion_exclusions` as a string, or as a list containing a 600-byte pattern
- **THEN** it fails with a typed error naming the key or the entry, and the stored file is unchanged

#### Scenario: Explicit false survives a default change
- **WHEN** a user has stored `navigation.folder_suggestions = false` and a build with a default of true loads the file
- **THEN** the setting reads false and no suggestions file is created

### Requirement: Project places setting persists
The typed settings store SHALL carry an optional boolean `navigation.project_places` in the `navigation` section, defaulting to `true` when absent. It SHALL be added additively with no migration: files written before the key load with it defaulted, and readers unaware of the key SHALL ignore it without error. Load/save, typed settings query/update and `quickthorn-cli settings` SHALL round-trip the field, and the checked settings example SHALL document it. A rejected write MUST leave the prior stored value unchanged.

#### Scenario: Legacy file loads with project places enabled
- **WHEN** a settings file without `navigation.project_places` is loaded
- **THEN** the store reports `project_places = true` and does not fail

#### Scenario: Disabled value round-trips
- **WHEN** `navigation.project_places` is set to `false` through `quickthorn-cli settings`, saved and reloaded
- **THEN** the reloaded store reports `project_places = false`

### Requirement: The v1 settings carry an optional favorite health recording switch
The versioned settings store SHALL carry an optional `favorites.record_health` boolean that defaults to `true` when absent. It SHALL be added additively within schema version 1 with no migration. Load/save, typed settings query/update, and `quickthorn-cli settings` SHALL round-trip it. Setting it to `false` SHALL clear the recorded health from the favorite state sidecar, keep recorded identities, and stop health recording until it is set to `true` again. Recording then starts from empty health.

#### Scenario: Legacy file defaults to recording
- **WHEN** a v1 settings file without `favorites.record_health` is loaded
- **THEN** the store reports `record_health = true` and does not fail

#### Scenario: Disabling clears health but keeps identity
- **WHEN** the CLI sets `favorites.record_health` to `false`
- **THEN** a fresh sidecar load has no health for any favorite, recorded identities remain, and later opens record no health

#### Scenario: The switch round-trips through save
- **WHEN** `favorites.record_health` is saved as `false` and settings are reloaded
- **THEN** the typed settings query reports `false`

### Requirement: Type-to-jump mode is a typed persistent setting
Settings SHALL expose filename quick-search modes for plain typing, Ctrl+Alt typing and Off, with plain typing as the default for absent values. Malformed values SHALL produce the existing actionable settings error. Changing the mode SHALL take effect in existing frontend sessions and round-trip through checked-in example settings and the public settings API.

#### Scenario: Existing settings adopt the chosen default
- **WHEN** a valid existing settings file omits the type-to-jump mode
- **THEN** plain typing is effective without requiring a migration

#### Scenario: Mode changes and invalid values
- **WHEN** a valid mode is saved or an invalid mode is supplied
- **THEN** the valid mode persists and takes effect, while the invalid value is refused without replacing settings

### Requirement: Open created file in editor is a typed Tools setting
`settings.toml` SHALL support optional boolean `tools.open_created_file_in_editor` defaulting to `false`. Missing fields in existing config files SHALL deserialize as `false` without breaking schema compatibility.

#### Scenario: Setting persists and defaults to false
- **WHEN** `tools.open_created_file_in_editor` is omitted from `settings.toml`
- **THEN** core loads it as `false`, and updating it to `true` via `UpdateSettings` persists across reload

### Requirement: The shell for the command dock is a typed Tools setting
The settings store SHALL carry an optional `[tools] shell` string. Empty or
absent means automatic resolution (`QUICKTHORN_SHELL`, then the platform default). The
value SHALL round-trip through the typed settings query and update command and
through `quickthorn-cli settings`. Older settings files without the key SHALL load
unchanged.

#### Scenario: Shell setting round-trips
- **WHEN** `[tools] shell` is set to `cmd.exe` through the settings update command and the store is reloaded
- **THEN** the setting reads `cmd.exe`

### Requirement: Command dock visibility is a typed UI setting
The settings store SHALL carry an optional `[ui] command_dock` boolean, default
`true` when absent. `false` hides the dock row while `cmdline.*` UI entry
commands still reveal and focus it until focus leaves. A live run or a result
waiting to be inspected may expose compact run controls while the editor is
hidden. After the last such result is inspected and closed the idle dock
SHALL relinquish the row. The value SHALL
round-trip through the typed settings boundary.

#### Scenario: Hidden dock still focuses on demand
- **WHEN** `[ui] command_dock` is `false` and `cmdline.focus` runs
- **THEN** the dock is shown and focused, and it hides again once focus returns to a pane

### Requirement: External terminal preference persists independently of the dock shell
The settings store SHALL persist `tools.terminal` as one executable path or name, including embedded spaces. Missing or empty values SHALL select automatic resolution. Updating the terminal SHALL preserve the configured editor and dock shell.

#### Scenario: Set and clear the terminal
- **WHEN** a terminal path is saved, reloaded and then cleared through the settings command
- **THEN** the reloaded settings first report the full path and subsequently report automatic selection

### Requirement: Find carries a system-index setting
The v1 settings store SHALL carry an optional `find.use_system_index` field in the `[find]` section. It accepts `off` or `auto` and defaults to `auto` when absent. It SHALL be added additively within version 1 without migration, and readers unaware of it SHALL ignore it. Load/save, typed settings query/update, the checked settings example and `quickthorn-cli settings` SHALL round-trip it. `quickthorn-cli settings` SHALL support `--json` and `--dry-run` for it. Any other value, including `require`, SHALL be refused with a typed error naming the key, and nothing SHALL be written. Desktop and TUI Settings SHALL label it "Fast name search with the system index". Its one-sentence explanation SHALL say that name searches on this computer's drives use the system index when it covers them, and that results may miss files changed since the index last updated. Settings SHALL show the current backend availability beside it, offer Reset to default (Auto), and be findable by "Everything", "Spotlight", "locate" and "index".

#### Scenario: Legacy file keeps its explicit off setting
- **WHEN** a v1 settings file explicitly specifies `off`
- **THEN** Find searches folders unless overridden

#### Scenario: Missing choice uses Auto
- **WHEN** a v1 settings file without `find.use_system_index` is loaded
- **THEN** the store reports `auto` and Find checks eligible roots unless a search asks otherwise

#### Scenario: Dry run then write
- **WHEN** `quickthorn-cli settings set find.use_system_index off --dry-run --json` runs and is then repeated without `--dry-run`
- **THEN** the dry run reports the change without writing, and the real run persists `off`, which a fresh load reports

#### Scenario: Require is not a stored default
- **WHEN** an update sets `find.use_system_index` to `require`
- **THEN** it fails with a typed error naming the key and the stored file is unchanged

### Requirement: Folder tree layout is a typed UI setting
The settings store SHALL carry an optional `[ui] folder_tree` value of `off`, `shared` or `per_pane`, defaulting to `off` when absent. Any other value SHALL fail loading with an error that names the field and lists the allowed values. `tree.panel_cycle` SHALL write the next value through the typed settings command, so desktop, TUI and `quickthorn-cli settings set ui.folder_tree <value>` share one store and one validation. The CLI SHALL report the value with `--json` and SHALL preview a change with `--dry-run` without writing. Frontends SHALL label the setting "Folder tree" with the choices "Off", "One tree for both panes" and "A tree beside each pane", and explain it as "Shows the folders of the current drive or connection beside the panes. Folders are read only when you open them."

#### Scenario: Cycle persists the layout
- **WHEN** `ui.folder_tree` is absent and `tree.panel_cycle` runs twice, then settings are reloaded
- **THEN** the reloaded value is `per_pane`

#### Scenario: Invalid value fails loudly
- **WHEN** `settings.toml` contains `[ui] folder_tree = "left"`
- **THEN** loading fails with an error naming `ui.folder_tree` and the allowed values `off`, `shared` and `per_pane`

#### Scenario: Dry run writes nothing
- **WHEN** `quickthorn-cli settings set ui.folder_tree shared --dry-run --json` runs
- **THEN** the JSON shows the current and proposed values and the settings file is unchanged

### Requirement: Transfer settings carry a verify default and a global speed limit
The settings store SHALL carry an optional `[transfer]` table with `verify` (boolean, default `false`) and `speed_limit` (bytes per second, absent means no limit). Missing fields SHALL load as defaults, and files without the table SHALL load unchanged. `speed_limit` SHALL be validated by the same range rule as the engine (64 KiB/s to 100 GiB/s), and an out-of-range value SHALL be a load error naming the field and the allowed range. A saved change to `speed_limit` SHALL be applied to the engine's global limit, and therefore to running transfers, within one chunk. A change to `verify` SHALL affect only transfers built afterwards.

The UI SHALL present them in a "Copy and move" group of Settings → General (desktop and TUI), in plain words: "Verify copies" ("Read each copied file back and compare it before it replaces anything. Copies take about twice as long.") and "Speed limit for all transfers" ("Caps the combined speed of all copies and moves. Applies at once to running transfers."). Both SHALL be searchable by label, by the synonyms "check", "bandwidth" and "throttle", and by id. Each SHALL have Reset to default. Both SHALL be settable through `quickthorn-cli settings set` with `--json` output and `--dry-run`, and SHALL be listed in `docs/agent-settings-guide.md`.

#### Scenario: Absent table loads defaults
- **WHEN** a settings file without a `[transfer]` table is loaded
- **THEN** `transfer.verify` is false, `transfer.speed_limit` is off, and the file is not rewritten

#### Scenario: CLI dry run shows the change without writing
- **WHEN** `quickthorn-cli settings set transfer.speed_limit 20M --dry-run --json` runs
- **THEN** the JSON shows the current and proposed value of 20,971,520 bytes per second in plain words, and the settings file is unchanged

#### Scenario: Out-of-range limit names the fix
- **WHEN** `quickthorn-cli settings set transfer.speed_limit 1K` runs
- **THEN** it fails with an error stating the 64 KB/s minimum or "off", and writes nothing

#### Scenario: A saved global limit reaches running jobs
- **WHEN** a copy is running and `transfer.speed_limit` is saved as 1 MiB/s
- **THEN** the job's observation reports the 1 MiB/s global limit, and its subsequent chunks wait on that bucket

### Requirement: History retention is two typed settings
The settings store SHALL carry an optional `[history]` section with `keep_days` (whole days, 0 to 3650, default 90, where 0 means no age limit) and `keep_jobs` (10 to 100,000, default 1,000). A missing section or field SHALL read as its default. An out-of-range value SHALL be refused with a message naming the allowed range and the setting left unchanged. Saving a lower value SHALL apply the new retention to History at once; a dry run SHALL report how many finished jobs would be removed without saving. Both settings SHALL be readable and writable headless from `quickthorn-cli` with `--json` output, and documented in the agent settings guide.

#### Scenario: Defaults when absent
- **WHEN** a settings file has no `[history]` section
- **THEN** History keeps up to 1,000 finished jobs for 90 days

#### Scenario: Out of range is refused with the range
- **WHEN** `history.keep_jobs` is set to 5
- **THEN** the change is refused, the message names 10 to 100,000, and the stored value is unchanged

#### Scenario: Dry run before lowering
- **WHEN** `history.keep_days` is set to 7 as a dry run while 30 finished jobs are older than 7 days
- **THEN** the reply says 30 entries would be removed and nothing is saved or removed

### Requirement: Undo stack step and backup byte caps live in Ops settings
`settings.toml` SHALL support optional `ops.undo_max_steps` (bounded positive integer, default `20`, minimum `1`) and `ops.undo_backup_max_mb` (positive integer, default `512`). Out-of-range values MUST fail validation loudly.

#### Scenario: Undo stack settings default and persist
- **WHEN** `ops.undo_max_steps` and `ops.undo_backup_max_mb` are omitted from `settings.toml`
- **THEN** core loads `20` and `512`, and updates via `UpdateSettings` persist across reload

### Requirement: Archive password memory is a typed setting
The typed settings store SHALL carry an optional `archive.remember_passwords` value in a new `archive` section, with values `while_open` and `until_exit`, defaulting to `while_open` when absent. It SHALL be added additively within schema version 1 with no migration. Load/save, typed settings query/update, and `quickthorn-cli settings` (with `--json` output and a dry run that shows the change before writing) SHALL round-trip it, and the checked settings example SHALL document it. An invalid value SHALL be refused with an actionable error naming the allowed values, leaving the stored value unchanged. Changing the value from `until_exit` to `while_open` SHALL immediately forget passwords of archives that have no mount and no job holding them. The setting stores a preference only; it MUST NOT cause any password to be written to disk.

#### Scenario: Legacy file defaults to while-open
- **WHEN** a v1 settings file without an `archive` section is loaded
- **THEN** the store reports `remember_passwords = while_open` and does not fail

#### Scenario: Value round-trips and invalid value is refused
- **WHEN** `quickthorn-cli settings set archive.remember_passwords until_exit` is saved and reloaded, and then `archive.remember_passwords forever` is attempted
- **THEN** the reloaded value is `until_exit`, the second write is refused with a message listing `while_open` and `until_exit`, and the stored value stays `until_exit`

#### Scenario: Dry run writes nothing
- **WHEN** `quickthorn-cli settings set archive.remember_passwords until_exit --dry-run --json` runs
- **THEN** the JSON shows the old and new values and the settings file is unchanged

### Requirement: Remote edit sync mode and size cap live in Tools settings
`settings.toml` SHALL support optional `tools.remote_edit_sync_mode` (`"prompt"` default or `"auto"`) and `tools.remote_edit_max_bytes` (positive integer byte cap, default 64 MiB). Invalid values SHALL fail fast on load/update with typed validation errors.

#### Scenario: Remote edit settings default and persist
- **WHEN** `tools.remote_edit_sync_mode` and `tools.remote_edit_max_bytes` are omitted from `settings.toml`
- **THEN** core loads `"prompt"` and 67108864 bytes, and updates via `UpdateSettings` persist across reload

### Requirement: The v1 settings carry an optional elevated-retry offer switch
The versioned settings store SHALL carry an optional `safety.offer_elevated_retry` boolean that defaults to `true` when absent. It SHALL be added additively within schema version 1 with no migration. Load/save, typed settings query/update and `quickthorn-cli settings` SHALL round-trip it, and the checked settings example SHALL document it. When it is `false`, every failure SHALL report elevation `Ineligible` with reason `DisabledBySetting` and elevated-retry commands SHALL be refused with that reason. A rejected write MUST leave the prior stored value unchanged.

#### Scenario: Legacy file defaults to offering
- **WHEN** a v1 settings file without `safety.offer_elevated_retry` is loaded
- **THEN** the store reports `offer_elevated_retry = true` and does not fail

#### Scenario: Disabling hides the offer and refuses the command
- **WHEN** `safety.offer_elevated_retry` is set to `false` through `quickthorn-cli settings` and an access-denied failure is queried and retried with administrator rights
- **THEN** the failure reports `DisabledBySetting` and the retry command is refused without starting a helper

### Requirement: External VCS quick-actions setting (`vcs.quick_actions`)
The versioned settings store SHALL carry an optional boolean `vcs.quick_actions` under `[vcs]` that defaults to `true` when absent. It SHALL be added additively within schema version 1 with no migration: older settings files load with `vcs.quick_actions = true`, and readers unaware of the key ignore it without error. `vcs.quick_actions` SHALL be independent of `vcs.git` and `vcs.svn` (turning `vcs.quick_actions` off disables external VCS GUI quick-action detection and launches without affecting CLI status views, and keeping `vcs.git`/`vcs.svn` off does not prevent Tortoise quick actions when `vcs.quick_actions` is `true`).

The desktop and terminal Settings UI SHALL present it in **Settings → Version control** with plain-language wording (**Quick VCS actions** — "Show Commit, Update/Pull, Push, and Show Log actions for installed external Git and SVN tools such as TortoiseGit and TortoiseSVN. Applies immediately."), a **Reset to default** action, and Settings search keywords (`vcs.quick_actions`, `tortoise`, `commit`, `pull`, `push`, `update`, `history`, `log`). `quickthorn-cli settings get/set vcs.quick_actions` SHALL support `--json` and `--dry-run`, and `docs/agent-settings-guide.md` and `crates/quickthorn-core/settings.toml.example` SHALL document it.

#### Scenario: Absent `vcs.quick_actions` defaults to true and round-trips
- **WHEN** Quickthorn loads a v1 `settings.toml` that omits `vcs.quick_actions`
- **THEN** `vcs.quick_actions` loads as `true`, and saving `vcs.quick_actions = false` persists and reloads as `false` without altering `vcs.git` or `vcs.svn`

#### Scenario: CLI dry-run previews toggling `vcs.quick_actions` without writing
- **WHEN** `quickthorn-cli settings set vcs.quick_actions false --dry-run --json` runs
- **THEN** it prints `{"field":"vcs.quick_actions","before":true,"value":false,"dry_run":true}` and leaves `settings.toml` untouched

### Requirement: Pinned toolbar commands persist in settings
`settings.toml` SHALL support optional `ui.pinned_commands: Vec<String>` (default empty, additive in schema v1, capped and validated against command ID rules), failing fast on invalid entries and reachable from Desktop Settings, Settings search, and `quickthorn-cli settings --dry-run --json`.

#### Scenario: Pinned commands default to empty and persist when updated
- **WHEN** `ui.pinned_commands` is omitted from `settings.toml`
- **THEN** core loads an empty list, and updating it via `SetPinnedCommands` or `UpdateSettings` persists across reload

### Requirement: Thumbnail and column-set preferences live in UI settings
`settings.toml` SHALL support optional `ui.thumbnail_size` (`small` | `medium` | `large`, default `medium`), `ui.thumbnail_cache_max_mb` (whole MiB, 8 to 1024, default `64`) and `ui.default_column_set` (`default` | `media` | `permissions` | `git`, default `default`). Invalid values SHALL be refused with a fix hint, and each setting SHALL be reachable with `quickthorn-cli settings set … --json --dry-run`.

#### Scenario: Enrichment settings default safely and persist
- **WHEN** the settings are omitted from `settings.toml`
- **THEN** `ui.thumbnail_size` is `medium`, `ui.thumbnail_cache_max_mb` is `64`, `ui.default_column_set` is `default`, and updates via `UpdateSettings` persist across reload

### Requirement: Mouse back button preference
`settings.toml` SHALL support optional `ui.mouse_back_button` (`previous` | `parent`, default `previous`). An invalid value SHALL be refused with a fix hint. The setting SHALL be reachable from desktop Settings, Settings search and `quickthorn-cli settings set … --json --dry-run`.

#### Scenario: The choice defaults safely and persists
- **WHEN** the setting is omitted from `settings.toml`
- **THEN** it is `previous`, and an update via `UpdateSettings` persists across reload

### Requirement: Total Commander compatibility preferences
`settings.toml` SHALL support the optional booleans `ui.right_click_selects`, `ui.keep_marks`, `ui.confirm_drop`, `ui.rename_selects_extension`, `ui.exact_sizes` and `ui.folder_brackets`, each `false` by default, and the value `command_line` for `keymap.quick_search`. With `command_line`, unbound printable keys typed in a desktop or terminal file list SHALL go to that pane's command line. All SHALL be reachable from `quickthorn-cli settings set … --json --dry-run`, desktop Settings and Settings search.

#### Scenario: The switches default off and persist
- **WHEN** a switch is omitted from `settings.toml`
- **THEN** it is off, and an update via `UpdateSettings` persists across reload without changing the others

#### Scenario: Typing starts the command line
- **WHEN** `keymap.quick_search` is `command_line` and the user types `echo` in a file list
- **THEN** the command line has focus and holds `echo`, and the cursor row did not move

### Requirement: Clipboard privacy preferences
`settings.toml` SHALL support optional `clipboard.clear_after` (`off` | `30s` | `1m` | `5m`, default `off`) and `clipboard.skip_history` (boolean, default `false`). An invalid `clear_after` SHALL be refused with a fix hint. Both SHALL be reachable from desktop Settings, Settings search and `quickthorn-cli settings set … --json --dry-run`.

#### Scenario: The choices default off and persist
- **WHEN** the `[clipboard]` section is omitted from `settings.toml`
- **THEN** both are off, and updating one via `UpdateSettings` persists across reload and keeps the other

### Requirement: Update check preference
`settings.toml` SHALL support optional `updates.check` (boolean, default `true`). It SHALL be reachable from desktop Settings, Settings search and `quickthorn-cli settings set … --json --dry-run`.

#### Scenario: The choice defaults on and persists
- **WHEN** the `[updates]` section is omitted from `settings.toml`
- **THEN** it is on, and switching it off via `UpdateSettings` persists across reload

### Requirement: Desktop icon preferences
The settings store SHALL default `ui.toolbar_icon_set` to `outline`. With no settings file, `ui.file_icon_set` SHALL be `system` on Windows and `outline` on other platforms. A settings file without the key SHALL load as `outline` on every platform, so an upgrade never changes the icons a user already sees. Both SHALL accept `linea`, `offset`, `prism`, `solid` and `system`. Only files SHALL accept `imported` and only with a nonempty `ui.icon_pack`. The store SHALL accept an empty `ui.folder_color` by default or a six-digit RGB hex color prefixed with #. The `ui.native_app_icons` flag SHALL default to true. The CLI SHALL support reading, dry runs and writes for each setting.

#### Scenario: Saving a pack and choosing it later
- **WHEN** a valid pack is stored and a separate settings update requests the imported file set
- **THEN** validation uses the stored pack and leaves the toolbar and unrelated fields unchanged

#### Scenario: Invalid artwork
- **WHEN** a pack has an unknown role or a path longer than 1024 characters, outside the 0 to 64 canvas or containing unsupported syntax
- **THEN** validation rejects the update without modifying the store

#### Scenario: First start on Windows
- **WHEN** Quickthorn starts on Windows without a settings file
- **THEN** files use `system`, the toolbar uses `outline`, and saving writes both choices

#### Scenario: Upgrading an existing profile
- **WHEN** an existing settings file has no `ui.file_icon_set`, or has `outline`
- **THEN** files keep `outline` on every platform

### Requirement: Date and time format preferences
The settings store SHALL support two optional fields in `[ui]`. `date_format` SHALL be `standard` (default) or a pattern of `DD`, `MM` and `YYYY` or `YY`, ordered day-month-year, month-day-year or year-month-day and joined by one separator out of `.`, `/` and `-`; letters SHALL be accepted in any case and stored in capitals. `time_format` SHALL be `24h` (default) or `12h`. An invalid value SHALL be refused with the key and a fix hint, and nothing of that update SHALL be written. `quickthorn-cli settings` SHALL read, preview with `--dry-run` and write each field, with `--json` output.

Every date and time the desktop app and the terminal show SHALL follow these fields through one formatter per frontend. `standard` SHALL be `06 Sep 2026` in the desktop app and `2026-09-06` in the terminal. Day headings that use weekday or month names, operating-system date pickers, date patterns for file names and `quickthorn-cli` output SHALL keep their own formats.

#### Scenario: Defaults for an existing profile
- **WHEN** a settings file without these fields is loaded
- **THEN** they are `standard` and `24h`

#### Scenario: A pattern is normalized
- **WHEN** `ui.date_format` is set to `dd.mm.yyyy`
- **THEN** `DD.MM.YYYY` is stored and 6 September 2026 shows as `06.09.2026`

#### Scenario: An impossible pattern
- **WHEN** `ui.date_format` is set to `DD.MM/YYYY` or `YYYY.DD.MM`
- **THEN** the update is refused naming `ui.date_format` and valid examples, and the stored value is unchanged

### Requirement: Background, accent and device-dark preferences
The settings store SHALL support three optional fields in `[ui]`: `background` (`standard` | `modern`, default `standard`), `accent` (`brass` | `teal` | `green` | `violet` | `pink` | `graphite`, or a six-digit RGB color prefixed with #, default `brass`) and `system_dark_theme` (`dark` | `night-quickthorn`, default `dark`). Custom colors SHALL be stored in lowercase. An invalid value SHALL be refused with the key and a fix hint, and no field of that update SHALL be written. The file version SHALL remain `1`. `quickthorn-cli settings` SHALL read, preview with `--dry-run` and write each field, with `--json` output.

#### Scenario: Defaults for an existing profile
- **WHEN** a settings file without these fields is loaded
- **THEN** they are `standard`, `brass` and `dark`, and the file is not rewritten

#### Scenario: Choices persist
- **WHEN** Modern, `#2A9D8F` and `night-quickthorn` are saved and the store is reopened
- **THEN** they return as `modern`, `#2a9d8f` and `night-quickthorn`, and unrelated fields are unchanged

#### Scenario: Invalid accent
- **WHEN** `ui.accent` is set to `turquoise` or `#12345`
- **THEN** the update is refused naming `ui.accent`, the presets and the color format, and the stored value is unchanged

#### Scenario: An older Soft profile
- **WHEN** a settings file contains `background = "soft"`
- **THEN** the store SHALL expose Modern without writing on read and emit `modern` on the next save
