# Settings UX rules

Developer Storage leads with the folder to monitor and a free-space goal per
drive. Keep automatic permanent removal off by default. Show affected paths,
the check interval and the irreversible effects before confirmation. Present
missing scheduling, pending measurements and remaining shortfalls separately.
Show detected tool names and monitoring checkboxes during setup. On later visits,
show selected names and one Edit tools action. Keep redirects and irreversible
cleanup separate from monitoring. Use one inline review with Back and an explicit
confirmation. Show earlier settings only when there are effects to inspect.
Use the space readings independently of the progress of a folder inventory.

Updated: **2026-12-03**. Applies to every setting Quickthorn adds or changes, in the desktop
Settings overlay, the TUI Settings screen and `quickthorn-cli`. New settings are not finished
until they meet these rules; reviewers check them like tests.

The goal: a person who has never read the docs can find a setting, understand what it
does, change it safely and undo it. An LLM agent can do the same for them through
`quickthorn-cli`, without editing files by hand (see [agent-settings-guide.md](agent-settings-guide.md)).

## Rules

1. **Plain words in the UI.** Labels say what the user gets, not how Quickthorn stores it.
   Technical ids (`ui.density`, `kind = "tmp"`) appear only in the CLI, files and an
   optional "Setting id" detail. Use the vocabulary table below.
2. **Every setting explains itself.** One short sentence under the control says what
   changes and when it takes effect ("Applies to new tabs"). Settings that delete,
   move or hide data say so in that sentence.
3. **Show the effect before it matters.** Where a setting changes what the user sees or
   what Quickthorn will do, show a live sample or a preview (Appearance already shows a sample
   listing; cleanup settings show which folders would be affected).
4. **Safe defaults, explicit opt-in for risk.** Anything that deletes, moves, sends data
   off the machine or runs unattended is off by default and turned on with a clear
   consequence sentence. No setting weakens a safety check.
5. **Guided setup for multi-part settings.** When a feature needs several values to be
   useful (a folder plus its type plus how long to keep things), offer a short step-by-
   step flow with sensible suggestions, and an empty state that explains the feature in
   one sentence and offers that flow. Never require editing a file.
6. **Validate as the user types, and say how to fix it.** Errors name the problem and a
   fix ("This folder is inside *Scratch*. Choose a folder outside it."). The UI cannot
   save what the core loader would reject; it uses the same validation.
7. **Truthful saving.** The UI shows *saved* only after the store confirms it, keeps the
   user's input on failure and says why (existing settings-store contract).
8. **Undoable.** Each change can be reverted: a per-setting *Reset to default*, and undo
   for changes that act on files. Where a value came from another file (a project file,
   a machine file), the UI says which one.
9. **Findable.** Every setting is reachable from Settings search by its label, its plain
   synonyms and its id, and from the command palette when it is a toggle.
10. **Keyboard first, accessible.** Every control works with the keyboard alone, has an
    accessible name, and keeps focus predictable (TC users rarely reach for the mouse).
11. **Same truth everywhere.** Desktop, TUI and CLI read and write the same core store
    with the same validation and the same names. A setting that exists only in one
    frontend is a bug unless it is presentation-only (pane geometry, column widths).
12. **Scriptable and agent-ready.** Every user-facing setting can be read and changed
    through `quickthorn-cli` with `--json` output, a dry run that shows the change before
    writing, and plain-language descriptions an agent can read back to the user.

## Layout in the desktop app

One setting is an `appearance-choice settings-row`: the text in
`appearance-choice__copy`, then one `settings-row__control` with *Reset to default*
(`shell-overlay__btn settings-reset-btn`) first and the control last, so controls line up
on the right edge. On or off is a `settings-switch`. Each section starts with its title
and one sentence; a divider separates its groups. `npm run check:settings-layout`
measures every section in a browser; set `SETTINGS_SHOTS=<folder>` to also save pictures.

## Vocabulary

| In files and CLI | In the UI |
| ---------------- | --------- |
| root | Managed location |
| kind | Type (Temporary, Scratch, Worktree, Evidence, Cache) |
| retention, `retainUntil` | Keep for / Keep until |
| lease, `.quickthorn-lease.json` | Folder note |
| pin | Keep forever (pinned) |
| quarantine | Set aside (can be restored) |
| purge | Delete permanently |
| profile | Tool (Cargo, Jest, uv, …) |
| observe / allocate | Watch existing folders / Create folders here |
| `archive.remember_passwords` | Remember archive passwords |
| `while_open` / `until_exit` | While the archive is open / Until Quickthorn closes |
| `ui.context_menu` | Right-click menu |
| `quickthorn` / `system` | Quickthorn / Windows Explorer |
| `ui.mouse_back_button` | Mouse back button |
| `previous` / `parent` | Previous folder / Parent folder |
| `ui.right_click_selects` | Mark files with the right mouse button |
| `ui.keep_marks` | Keep files marked on Esc and empty clicks |
| `ui.confirm_drop` | Ask before drag and drop copies or moves files |
| `ui.rename_selects_extension` | Select the extension too when renaming |
| `ui.exact_sizes` | Show file sizes in bytes |
| `ui.folder_brackets` | Show folder names in brackets |
| `keymap.quick_search = command_line` | Type into the command line |
| `clipboard.clear_after` | Clear copies after (`Off` / `30 sec` / `1 min` / `5 min`) |
| `clipboard.skip_history` | Keep copies out of clipboard history |
| `updates.check` | Tell me about new versions |
| `ui.row_hover` | Row hover highlight |
| `ui.background` | Style (`Standard` / `Modern`), shown above the theme tiles |
| `ui.accent` | Accent color (`Brass` in Standard or `Theme color` in Modern / `Teal` / `Green` / `Violet` / `Pink` / `Graphite` / `Custom color`) |
| `ui.system_dark_theme` | When your device is dark (desktop) / System dark theme (terminal) offers `Dark` / `Night Quickthorn` or `Carbon` / `Harbor` |
| `ui.date_format` | Date format (`Standard` / `European` / `British` / `US` / `ISO` / `Custom` with Order, Separator and Year) |
| `ui.time_format` | Time format (`24-hour` / `12-hour`) |
| `ui.row_hover_color` | Row hover color (`Subtle` / `Teal` / `Green` / `Purple` / `Rose`) |
| `vcs.quick_actions` | Quick VCS actions |
| `ui.pinned_commands` | User commands (`Pin to toolbar` in Tools; max 32 command or `user:<id>` entries) |
| `ui.auto_view` | Choose folder views automatically (Off by default, On matches folder names without starting a disk scan) |
| `ui.thumbnail_size` | Thumbnail size (`Small` / `Medium` / `Large`) |
| `ui.default_column_set` | Default columns (`Standard` / `Media` / `Permissions` / `Git`) |
| `ui.thumbnail_cache_max_mb` | Thumbnail memory limit (MB, 8 to 1024) |

Describe **While the archive is open** as the default. Quickthorn keeps the password
in memory while an open archive or a job still needs it. Choosing this option
drops unused archive passwords immediately in the current workspace.
**Until Quickthorn closes** also keeps passwords in memory for reopening archives in
the same session. Quickthorn saves only the selected preference.

## Quick check of existing settings (2026-12-03)

Checked against the rules by reading the Settings overlay code, specs and docs, not by a
hands-on pass. A hands-on audit is a separate follow-up.

| Area | Meets | Gaps |
| ---- | ----- | ---- |
| Administrator retry | The Safety switch explains the two approvals. Search by label, id, admin, elevate, UAC or sudo. Reset restores the default offer. | The offer depends on the installation and the failed step. |
| Overlay structure | Sections, search, keyboard navigation, truthful save states (rules 7, 9, 10) | No `Ctrl+,` to open Settings (UX-29) |
| Appearance | Live sample listing (rule 3); **Row hover highlight** (`ui.row_hover`) and **Row hover color** (`ui.row_hover_color`) have plain labels, help, **Reset to default**, live hover preview row, search entries, palette toggle (`ui.row_hover_toggle`), and CLI `--dry-run`/`--json`. **Style**, **Accent color** and the device-dark choice have plain labels, help, **Reset to default**, search by words such as brightness, glare and night, and CLI `--dry-run`/`--json` (`settings accents` shows the resolved colors). The terminal says beside a choice when it has no effect there. | `Night Quickthorn` and `Dark` look nearly identical with no explanation (UX-29, rule 2) |
| Folder tree (2026-12-05) | Plain labels and help, live layout preview, keyboard choices, desktop **Reset to default** (Off), Settings search and **Cycle Folder Tree Layout** in Commands. CLI supports JSON reads and dry runs. | The terminal uses Commands to cycle the layout. Its Settings screen has no direct layout chooser. |
| Copy and move (2026-12-05) | **Verify copies** and **Speed limit for all transfers** in General, each with a one-line explanation. Search finds them by label, id and the synonyms check, bandwidth and throttle. Each has **Reset to default**. The range error states the limits and `off`. The palette offers **Toggle Verify Copies**. CLI `settings set transfer.*` supports `--json` and `--dry-run` | Match case for transfer filters is CLI-only (`--match-case`); the dialogs have no control for it |
| Archives (2026-12-11) | Desktop exposes **Remember archive passwords** with memory-only help, **Reset to default**, and search by label, id, password, archive, zip and 7z. CLI supports JSON reads, validation and dry runs. | Terminal interaction tests cover changing retention. The native Windows desktop check exercised the password dialog. The Archives settings screen has component coverage. |
| Total Commander (2027-01-02) | One switch per difference, where on is Total Commander's default. **Turn all on** and **Reset to default** save in one write. Search finds each by label, id and “total commander”. CLI supports JSON reads, validation and dry runs. | Three switches (shortcuts, typing, new file in editor) write settings that also have a control in Keymap or Tools. The terminal offers the shortcuts and typing choices in its own Settings; the rest concern the mouse or the desktop list. |
| Date and time formats (2027-01-02) | Every choice shows an example and the sample listing follows it. **Reset to default** on each. Search finds them by label, id, clock, month or ISO. CLI supports JSON reads, validation and dry runs. | The terminal steps through the named formats; a custom order or separator is set in the desktop app or `quickthorn-cli`. |
| General | Validation messages name the problem (rule 6) | Mixed topics in one section; review grouping in the hands-on audit |
| CLI | `quickthorn-cli settings set` validates every field (rule 11); `settings show/set --json` and `set --dry-run` (rule 12) | — |

Managed-folders settings must meet every rule from their first change.
