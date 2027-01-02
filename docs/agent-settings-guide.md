# Changing Quickthorn settings for a person: guide for LLM agents

Audience: an LLM agent (Claude, Codex, Cursor, Gemini or any other) asked by a person to
set up or change Quickthorn for them. Developers adding settings keep this guide current; see
[settings-ux.md](settings-ux.md) rule 12.

## Ground rules

1. **Use `quickthorn-cli`, not a text editor.** It validates every value with the same code
   the desktop uses. Edit a file by hand only when no command exists, and then run the
   matching check command afterwards.
2. **Preview, then confirm, then write.** Use `--dry-run` or a `preview` command where
   one exists, show the person what will change in plain words, and write only after
   they agree. One small change at a time is easier to undo than a batch.
3. **Ask before anything risky.** Get an explicit yes before you: turn off a delete or
   trash confirmation, enable anything that moves or deletes files on its own, schedule
   unattended work, or change where Quickthorn stores data. Never weaken a safety setting
   just to make a task easier.
4. **Never handle secrets.** Leave password and key entry to the person.
   They enter archive passwords in Quickthorn's masked prompt or supply them directly
   to `--password-stdin`. Keep them out of command arguments, chat, logs and Quickthorn
   files. Connection credentials belong in the OS keychain. Quickthorn keeps archive
   passwords in memory for the session.
5. **Explain in the person's words.** Say "Rows get taller" rather than
   `ui.density=comfortable`. Use the vocabulary in [settings-ux.md](settings-ux.md).
6. **Verify after writing.** Read the setting back (`quickthorn-cli settings`, `keymap
   resolve`, `--json` output) and tell the person what is now in effect and when it
   applies (some settings apply only to new tabs or after a restart).
7. **Leave a way back.** Tell the person how to undo the change: the reverse command,
   `keymap reset`, or Settings → the section → *Reset to default*.

## Where Quickthorn keeps its files

Quickthorn's data directory:

| OS | Path |
| -- | ---- |
| Windows | `%LOCALAPPDATA%\quickthorn` |
| macOS | `~/Library/Application Support/quickthorn` |
| Linux | `$XDG_DATA_HOME/quickthorn`, or `~/.local/share/quickthorn` |

| File | Holds | Change it with |
| ---- | ----- | -------------- |
| `settings.toml` | Theme, density, icon size, folder tree, sorting, viewer, confirmations, navigation, privacy | `quickthorn-cli settings set <FIELD> <VALUE>` |
| `keymap.toml` | Key binding overrides on top of the preset | `quickthorn-cli keymap set/unset/reset/preset` |
| `hotlist.toml` | Favorites, pairs, groups | Desktop Favorites, `quickthorn-cli hotlist import/export` |
| `file-colors.toml` | Rules that colour file names in listings | `quickthorn-cli colors list/add/edit/move/enable/disable/remove/reset` |
| `connections.toml` | Saved remote connections (no passwords) | `quickthorn-cli connections save/delete` |
| `<project>/.quickthorn/places.toml` | Project places, committed with the project | Edit, then `quickthorn-cli project-places check <file>` |
| `session.toml` | Open panes and tabs | Do not edit; Quickthorn writes it |

Store commands accept a path override such as `--store PATH` or
`--file-colors-store PATH` so you can try a change on a copy first.

## Common requests

| The person says | Do |
| --------------- | -- |
| "Make it dark / light" | `quickthorn-cli settings set ui.theme night-quickthorn` (or `light`, `dark`, `system`) |
| "Change style" / "Too bright" / "Too dark" | **Settings → Appearance → Style**. Preview `quickthorn-cli settings set ui.background modern --dry-run --json`. After approval omit `--dry-run` and verify with `quickthorn-cli settings get ui.background --json`. Reset with `standard`. Older `soft` profiles open as Modern. Modern maps `light` to Porcelain, `dark` to Carbon and `night-quickthorn` to Harbor. The terminal needs 24-bit color and an explicit theme. CLI changes apply on reopening. |
| "Change the accent color" / "I don't like the brass or gold lines" | **Settings → Appearance → Accent color** (`ui.accent`: `brass` (default), `teal`, `green`, `violet`, `pink`, `graphite` or a code like `#2a9d8f`). First see what the color becomes in each theme: `quickthorn-cli settings accents --accent '#2a9d8f' --json` (saves nothing). Preview with `quickthorn-cli settings set ui.accent '#2a9d8f' --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get ui.accent --json`. Selection, buttons and warnings keep their colors. With `ui.theme system`, the terminal keeps its own colors; without 24-bit color, it shows a named accent as the nearest basic color and ignores a custom one. A CLI write applies the next time the app starts. Reset with `brass`, shown as Theme color in Modern. |
| "Use Night Quickthorn or Harbor when my computer is in dark mode" | **Settings → Appearance → When your device is dark**, shown when the theme is System (`ui.system_dark_theme`: `dark` (default), `night-quickthorn`; used by the desktop app). Preview with `quickthorn-cli settings set ui.system_dark_theme night-quickthorn --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get ui.system_dark_theme --json`. It has an effect only while `ui.theme` is `system`. Reset with `dark`. |
| "Show dates as 31.12.2026" / "Use US dates" / "Use a 12-hour clock" | **Settings → Appearance → Date format** and **Time format**. `ui.date_format`: `standard` (default), or a pattern such as `DD.MM.YYYY`, `DD/MM/YYYY`, `MM/DD/YYYY`, `YYYY-MM-DD`, with `YY` for a two-digit year. `ui.time_format`: `24h` (default) or `12h`. Preview with `quickthorn-cli settings set ui.date_format DD.MM.YYYY --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get ui.date_format --json`. A CLI write applies to the desktop app the next time it starts. Reset with `standard` and `24h`. File names made by Multi-Rename have their own date format. |
| "Change the file or toolbar icons" | **Settings → Appearance → Rows, icons and more → Icon sets**. Preview `quickthorn-cli settings set ui.file_icon_set linea --dry-run --json` or `quickthorn-cli settings set ui.toolbar_icon_set offset --dry-run --json`. Files default to `system` in a new Windows profile and to `outline` elsewhere; the toolbar defaults to `outline`. Both accept `outline`, `linea`, `offset`, `prism`, `solid`, and `system`. Files also accept `imported` after saving a pack. Omit `--dry-run` to apply and verify with `quickthorn-cli settings get ui.file_icon_set --json` or the toolbar key. |
| "Tint folders or keep app icons" | Preview `quickthorn-cli settings set ui.folder_color '#38BDF8' --dry-run --json` and `quickthorn-cli settings set ui.native_app_icons false --dry-run --json`. Reset with an empty color string and `true` respectively. |
| "Import custom file icons" | Preview `quickthorn-cli settings set ui.icon_pack '{"folder":"M 6 14 H 26 L 34 22 H 58 V 52 H 6 Z"}' --dry-run --json`. Pass the JSON object as one argument. See the [example pack](examples/line-icons.json) for all roles. Save the pack, then set `ui.file_icon_set` to `imported`. To remove it, switch files to `outline` and set `ui.icon_pack` to `{}`. |
| "Rows are too small" | `quickthorn-cli settings set ui.density comfortable`, and maybe `ui.icon_size large` |
| "Turn off mouse hover highlight on file rows" / "Change row hover color" | **Settings → Appearance → Rows, icons and more → Row hover highlight** (`ui.row_hover`) and **Row hover color** (`ui.row_hover_color`). Preview with `quickthorn-cli settings set ui.row_hover false --dry-run --json` or `quickthorn-cli settings set ui.row_hover_color teal --dry-run --json` (`subtle`, `teal`, `green`, `purple`, `rose`). Drop `--dry-run` after approval and verify with `quickthorn-cli settings get ui.row_hover --json` / `ui.row_hover_color`. Reset with `ui.row_hover true` and `ui.row_hover_color subtle`, or **Reset to default** in Appearance. In the app, **Toggle Row Hover Highlight** (`ui.row_hover_toggle`) in Commands also flips visibility. |
| "Choose a layout when I open a folder" | **Settings → General → Choose folder views automatically** (`ui.auto_view`, default `false`). Preview with `quickthorn-cli settings set ui.auto_view true --dry-run --json`, apply with `quickthorn-cli settings set ui.auto_view true --json`, verify with `quickthorn-cli settings show --json`. Set `false` to turn it off. Folder names choose the layout. No automatic space scans. |
| "Show pictures as thumbnails" / "Bigger thumbnails" | Thumbnails view is per pane: `Ctrl+Shift+F1` (palette **Toggle Thumbnails View**). Its size is a setting: **Settings → General → Thumbnail size**. Preview with `quickthorn-cli settings set ui.thumbnail_size large --dry-run --json`, apply with `quickthorn-cli settings set ui.thumbnail_size large --json`, verify with `quickthorn-cli settings get ui.thumbnail_size --json`. Choices `small` (64 px), `medium` (128 px, default), `large` (256 px). Local folders only; other locations show file-type icons. |
| "Show image dimensions" / "Show file attributes as a column" | One pane: palette **Choose Column Set** steps Standard → Media → Permissions → Git. New panes: **Settings → General → Default columns**; preview with `quickthorn-cli settings set ui.default_column_set media --dry-run --json`, apply without `--dry-run`. Choices `default`, `media` (Dimensions, filled lazily for visible local images), `permissions` (Attributes from listing flags, no extra reads), `git` (adds nothing yet: the Git status column shows in every set once `vcs.git` is on). |
| "Thumbnails use too much memory" | **Settings → General → Thumbnail memory limit** (`ui.thumbnail_cache_max_mb`, 8 to 1024 MB, default 64). Preview with `quickthorn-cli settings set ui.thumbnail_cache_max_mb 32 --dry-run --json`. Thumbnails are kept in memory only, never on disk. |
| "Show a folder tree beside my panes" | Preview with `quickthorn-cli settings set ui.folder_tree shared --dry-run --json`, then apply with `quickthorn-cli settings set ui.folder_tree shared --json` when approved. Use `per_pane` for one tree beside each pane or `off` to hide the panels. In desktop, use **Settings → Appearance → Rows, icons and more → Folder tree**. **Reset to default** selects **Off**. **Cycle Folder Tree Layout** in Commands also saves the choice. See [Folder tree](user-guide.md#folder-tree). |
| "Use the Windows Explorer right-click menu by default" / "Show TortoiseGit on normal right-click" | **Settings → General → Right-click menu → Windows Explorer menu**. Preview with `quickthorn-cli settings set ui.context_menu system --dry-run --json`. After approval, apply with `quickthorn-cli settings set ui.context_menu system --json` and verify with `quickthorn-cli settings get ui.context_menu --json`. Plain right-click opens Windows Explorer's menu with quick Quickthorn actions at the top (and falls back to Quickthorn's menu for virtual/archive/remote items); `Shift+Right-click` opens Quickthorn's menu. Reset to **Quickthorn menu** with `quickthorn-cli settings set ui.context_menu quickthorn --json`. Ignored on macOS and Linux. |
| "Make the mouse back button go up a folder" / "Mouse side buttons" | **Settings → General → Mouse back button** (`ui.mouse_back_button`, desktop app only). `previous` (default) goes to the folder shown before; `parent` goes up one folder. The forward button always goes forward again. Preview with `quickthorn-cli settings set ui.mouse_back_button parent --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get ui.mouse_back_button --json`. A CLI write applies the next time the app starts. Reset with `quickthorn-cli settings set ui.mouse_back_button previous --json`. |
| "Make it work like Total Commander" / "Right-click should select files" / "Hold right button for the Explorer menu" | **Settings → Total Commander**. Each switch is one setting and **Turn all on** sets them together: `ui.right_click_selects`, `ui.keep_marks`, `ui.confirm_drop`, `ui.rename_selects_extension`, `ui.exact_sizes`, `ui.folder_brackets`, `tools.open_created_file_in_editor` (all `true`/`false`, default `false`), `keymap.preset` (`vanilla-tc`) and `keymap.quick_search` (`command_line`: letters go to the command line). Ask which ones the user wants. Preview each with `quickthorn-cli settings set ui.right_click_selects true --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get ui.right_click_selects --json`. The `ui.*` switches apply to the desktop app only, and a CLI write applies the next time it starts. Reset with `false`, `quickthorn-default` and `typing`. |
| "Clear the clipboard automatically" / "Don't leave copied paths on the clipboard" | **Settings → General → Clipboard → Clear copies after** (`clipboard.clear_after`: `off` (default), `30s`, `1m`, `5m`; desktop app only). It clears only what was copied in Quickthorn and not replaced since, also when the app closes; an unpasted Cut ends, no files are touched. Preview with `quickthorn-cli settings set clipboard.clear_after 30s --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli settings get clipboard.clear_after --json`. Reset with `off`. To empty the clipboard now, the user runs **Clear Clipboard** from Tools or Commands; `quickthorn-cli` cannot reach the system clipboard. |
| "Keep my copies out of Win+V" / "clipboard history" | **Settings → General → Clipboard → Keep copies out of clipboard history** (`clipboard.skip_history`, default `false`; desktop app only). Windows clipboard history and cloud sync obey; other clipboard managers may not, and nothing already saved is removed. Preview with `quickthorn-cli settings set clipboard.skip_history true --dry-run --json`, then apply without `--dry-run`. Reset with `false`. |
| "Stop checking for updates" / "Don't contact GitHub" / "Tell me when there is a new version" | **Settings → General → Updates → Tell me about new versions** (`updates.check`, default `true`; desktop app only). When on, the app asks GitHub at most once a day and shows a note; it never downloads or installs. When off, it never asks by itself. Preview with `quickthorn-cli settings set updates.check false --dry-run --json`, then apply without `--dry-run`. Reset with `true`. To check now, run `quickthorn-cli updates check --json`; this contacts GitHub whatever the setting says. |
| "Show hidden files" | `quickthorn-cli settings set panel.show_hidden true` (new tabs; `Ctrl+H` toggles the current one) |
| "Make archives orange" | Run `quickthorn-cli colors add --name Archives --color orange --extensions zip,7z --dry-run --json`. After approval, drop `--dry-run` and verify with `quickthorn-cli colors preview <DIR> --json`. Undo with `quickthorn-cli colors remove archives`. |
| "Remember archive passwords until I quit" | **Settings → Archives → Remember archive passwords → Until Quickthorn closes**. Preview with `quickthorn-cli settings set archive.remember_passwords until_exit --dry-run --json`. After approval, apply with `quickthorn-cli settings set archive.remember_passwords until_exit --json` and verify with `quickthorn-cli settings get archive.remember_passwords --json`. To restore **While the archive is open**, run `quickthorn-cli settings set archive.remember_passwords while_open --json`. A CLI write sets the preference for the next launch. Switching back in a running workspace immediately clears passwords unused by mounts or jobs. |
| "Sort by newest first" | `settings set panel.sort_key mtime` and `settings set panel.sort_direction desc` |
| "Open files in VS Code" | `quickthorn-cli settings set tools.editor code` (one executable, no shell syntax) |
| "Open Find hits at their match in VS Code" | `quickthorn-cli settings set tools.editor_line_args '["--goto","{path}:{line}:{column}"]' --json --dry-run` |
| "Make Ctrl+F do what it does in Total Commander" | `quickthorn-cli keymap preset vanilla-tc` |
| "Bind a key to a command" | `keymap preview <CHORD> <COMMAND>` to see what it displaces, confirm, then `keymap set` |
| "Undo my key changes" | `quickthorn-cli keymap reset` (all) or `keymap reset --chord <CHORD>` |
| "Stop asking before deleting" | Explain the risk first. Only on an explicit yes: `settings set safety.confirm_permanent_delete false` |
| "Check my copies" | Preview with `quickthorn-cli settings set transfer.verify true --dry-run --json`. New copy and move requests start with verification enabled. Quickthorn reads the copied data back before publishing it, which takes about twice as long. Reset with `transfer.verify false`. In the app, the palette command **Toggle Verify Copies** (`transfer.verify_toggle`) flips it. |
| "Make bulk copies and archive extraction as fast as possible" | Explain the tradeoff first (Fast mode skips hidden temporary staging and per-file Undo for brand-new unverified files; overwrites and `--verify` still stay atomic). Only on an explicit yes: preview with `quickthorn-cli settings set performance.write_mode fast --dry-run --json`, then apply without `--dry-run`. For one command only without changing settings, pass `--fast` to `quickthorn-cli copy` or `quickthorn-cli unpack`. Reset with `quickthorn-cli settings set performance.write_mode safe --json` or **Settings → Performance → Write mode for new files → Reset to default**. |
| "Use fast NTFS volume scanning for space usage on Windows" | Preview with `quickthorn-cli settings set performance.ntfs_mft_scan true --dry-run --json`, then apply without `--dry-run`. Uses the NTFS Master File Table directly when Quickthorn runs as administrator on NTFS drives, and falls back cleanly to the normal parallel scanner otherwise. Reset with `quickthorn-cli settings set performance.ntfs_mft_scan false --json`. |
| "Limit transfer bandwidth" | Preview with `quickthorn-cli settings set transfer.speed_limit 20M --dry-run --json`. The limit caps the combined speed of all copies and moves, including running transfers. Use `off` or 64 KiB/s through 100 GiB/s. Numbers are bytes per second. `K`, `M`, and `G` use powers of 1024. Reset with `transfer.speed_limit off`. |
| "Let me undo more steps" / "Undo uses too much space" | Preview with `quickthorn-cli settings set ops.undo_max_steps 50 --dry-run --json` (or `ops.undo_backup_max_mb`). See [Undo history size](#undo-history-size). |
| "Keep fewer operations in History" | Read `history.keep_days` and `history.keep_jobs` with `quickthorn-cli settings get <field> --json`. Preview a lower limit before saving. See [Operations History retention](#operations-history-retention). |
| "Don't remember my searches" | `quickthorn-cli settings set find.record_recent_searches false` (clears the history) |
| "Don't remember the folders I visit" / "Forget my recent folders" | Recent local folders are kept across restarts in `recent-folders.toml` (on by default). Preview with `quickthorn-cli settings set navigation.record_recent_folders false --dry-run --json`; saving it clears the list, deletes the file and reports any file it could not delete. When folder suggestions are on, saving `false` also turns them off and deletes `folder-suggestions.toml`: say so before saving. To only empty the list, run the **Clear Recent Folders** command (`folders.recent_clear`). Turn remembering back on with `navigation.record_recent_folders true`. In the app: **Settings → General → Navigation** |
| "Show my Git changes" | `quickthorn-cli settings set vcs.git true`, then the person opens **Git Changes** from the toolbar **Tools** menu (Version control). Refused with `Git is unavailable` when Git is not installed: say so and suggest installing Git and restarting Quickthorn. Undo with `vcs.git false` |
| "Dim ignored Git files" | `quickthorn-cli settings set vcs.git_dim_ignored true`. If Quickthorn says `Needs Git integration`, enable `vcs.git` first. The desktop control is **Settings → Version control → Dim ignored files**. Undo with `quickthorn-cli settings set vcs.git_dim_ignored false` |
| "Move Git/SVN badges left or right" | Preview with `quickthorn-cli settings set vcs.badge_position left --dry-run --json` (or `right` for the default column after Modified). Applies immediately in file panes. The desktop control is **Settings → Version control → Status badge position**. Reset with `quickthorn-cli settings set vcs.badge_position right` |
| "Show my SVN changes" | `quickthorn-cli settings set vcs.svn true`, then have the person open **Tools → Version control → SVN Changes**. If the command reports `SVN is unavailable`, install the SVN command-line client and restart Quickthorn. Turn it off with `quickthorn-cli settings set vcs.svn false` |
| "Turn quick Git/SVN menu actions on or off" / "Disable TortoiseGit quick actions" | **Settings → Version control → Quick VCS actions** (`vcs.quick_actions`, on by default; independent of `vcs.git`/`vcs.svn` CLI scans). Preview with `quickthorn-cli settings set vcs.quick_actions false --dry-run --json`, then apply with `quickthorn-cli settings set vcs.quick_actions false --json` and verify with `quickthorn-cli settings get vcs.quick_actions --json`. Re-enable with `quickthorn-cli settings set vcs.quick_actions true --json` (or **Reset to default**). Test launch resolution headlessly with `quickthorn-cli vcs run <git\|svn> <action> [paths...] --dry-run --json`. |
| "Pin custom tools or Git/SVN presets to the toolbar" / "Run commands from commands.toml" | **Settings → Tools → User commands** (`commands.toml` in your user config dir + `ui.pinned_commands` in `settings.toml`, max 32 entries, prefix user commands with `user:<id>`). Preview pinning with `quickthorn-cli settings set ui.pinned_commands '["user:git-status"]' --dry-run --json`, then apply without `--dry-run` and verify with `quickthorn-cli settings get ui.pinned_commands --json`. Inspect or dry-run saved commands with `quickthorn-cli user-commands list --json`, `validate --json`, and `run <id> --dry-run --json`. To clear toolbar pins only without deleting `commands.toml`, set `ui.pinned_commands '[]'`. **Reset to default** in Tools empties all saved commands in `commands.toml` and removes `user:` toolbar pins: say so before clicking or ask if the person only wants to unpin toolbar buttons. |

The editor line setting passes each array item as one argument. Use `{path}`
for the file, `{line}` for the one-based line and `{column}` for the one-based
column, which defaults to 1. Quickthorn appends the file path if no template includes
`{path}`. Use a nonempty JSON array of nonempty strings with no control characters.
The three placeholders above are the supported names. Drop `--dry-run` to save.
Set the value to `null` to restore ordinary file opening. In TOML, omit the key
to leave the setting unset.

The full list of fields, values and defaults is in [running-quickthorn.md](running-quickthorn.md)
§ Settings fields.

## Remote and archive edits

`tools.remote_edit_sync_mode` defaults to `prompt`: Quickthorn asks before writing an
edited copy back. `auto` saves back automatically only if the source has not
changed. A conflict still requires confirmation. `tools.remote_edit_max_bytes`
limits the size of one file opened for editing this way. It accepts a positive
integer in bytes and defaults to `67108864` (64 MiB).

## Performance

`performance.write_mode` controls how Quickthorn writes brand-new files during copy and archive extraction:

- `safe` (default): writes to a hidden temporary file, renames atomically, and captures per-file Undo proofs.
- `fast` (opt-in): writes brand-new unverified files directly for maximum speed on many small files. Overwriting existing files and `--verify` transfers always stay staged and atomic, conflict checks stay atomic, and cancelled writes clean up partial files, but Undo is unavailable for files created in Fast mode and an abrupt process crash can leave a partial new file.

Preview with `quickthorn-cli settings set performance.write_mode fast --dry-run --json` and verify after saving with `quickthorn-cli settings get performance.write_mode --json`. For a single CLI transfer without changing saved settings, pass `--fast` (or `--no-fast` to force Safe mode) to `quickthorn-cli copy` or `quickthorn-cli unpack`. In desktop and terminal Settings, open **Settings → Performance**.

`performance.ntfs_mft_scan` accepts `false` (default) or `true`. When enabled on Windows NTFS drives running with administrator privileges (or when `QUICKTHORN_NTFS_MFT_SCAN=1` is set), Quickthorn can scan the volume MFT directly; unprivileged runs, non-NTFS drives, and macOS/Linux fall back transparently to the normal parallel scanner.

## Operations History retention

`history.keep_days` accepts whole days from 0 to 3650 and defaults to 90.
Use 0 for no age limit. `history.keep_jobs` accepts 10 to 100,000 finished
jobs and defaults to 1,000. Both limits apply when Quickthorn opens the queue.

Preview with `quickthorn-cli settings set history.keep_jobs 100 --dry-run --json`.
The `removed` count shows how many finished jobs would leave History.
The preview reads the platform queue by default. Set `QUICKTHORN_QUEUE_DIR` to
the directory passed to `--queue` when previewing a custom queue.

Drop `--dry-run` to save. A successful CLI save reports
`"apply_on_next_open": true`. The next queue open applies the policy and
keeps jobs needed for pending backup cleanup.

In desktop, use **Settings → General → History**: **Keep history for** (days,
or **Forever** for 0) and **Keep at most** (entries). A lower value is
previewed first; when it would remove entries, Quickthorn asks before saving.
**Reset to default** restores 90 days or 1,000 entries.

## Undo history size

`ops.undo_max_steps` is how many file operations Undo keeps: 1 to 1000, default 20.
`ops.undo_backup_max_mb` is how much space, in MiB, Undo may keep for files that an
operation replaced: 1 to 1048576, default 512. Tell the person that lowering either
value permanently drops the oldest undo steps; raising them keeps more history and
uses more disk.

Preview with `quickthorn-cli settings set ops.undo_max_steps 50 --dry-run --json`, which
prints the before and after values and writes nothing. Drop `--dry-run` to save. A
change made inside the desktop or terminal app applies at once. A change saved with
`quickthorn-cli` applies the next time a queue opens, so an app that is already running
picks it up after a restart. Read the values back with
`quickthorn-cli settings get ops.undo_max_steps --json`. Restore the defaults with
`ops.undo_max_steps 20` and `ops.undo_backup_max_mb 512`. A value outside the range
is refused with `SettingsInvalidChoice`, and the reason names the accepted range.

## Reading and previewing settings

- `quickthorn-cli settings show --json` prints the settings snapshot (plus `vcs`).
- `quickthorn-cli settings get ui.folder_tree --json` reads one setting as `{"field", "value"}`.
- Preview a change first: `quickthorn-cli settings set <field> <value> --dry-run --json`
  prints `{"field", "before", "value", "dry_run": true}` and writes nothing.
- A real `settings set <field> <value> --json` prints `{"field", "value", "dry_run": false}`,
  plus `"recent_searches_cleared": true` when turning off `find.record_recent_searches`
  and `"suggestions"` when the change removed folder-suggestion files.
- A refused value exits with code 1 and prints the typed API error on stderr; its
  `action` holds the fix to show the person.
- `safety.offer_elevated_retry` defaults to `true`. Turning it off hides the offer
  and blocks elevated retry. If someone asks to “retry with admin rights”, run
  `queue retry-elevated JOB --queue DIR --dry-run --json`, show the exact paths
  and actions, and ask first. After approval, pass the reviewed digest with
  `--expect-digest`. If the plan changed, show a fresh preview and ask again.
- `safety.confirm_trash` takes `true` or `false`, like `safety.confirm_permanent_delete`:
  explain the risk before turning it off. Permanent deletion from Trash (`trash.purge`
  and `trash.empty`) always requires confirmation and is not controlled by any setting.
- `find.use_system_index` takes `auto` (default) or `off`. `auto` uses the
  system index for supported name searches in covered local folders and searches
  other folders directly. Results can lag behind the disk. Quickthorn checks every
  hit and reports the source. Run `quickthorn-cli find index-status --root . --json`
  to check availability and coverage for the current folder. Run
  `quickthorn-cli settings set find.use_system_index off --dry-run --json`
  to preview the setting without writing it. For one search that must use the
  index, pass `--index require` to `quickthorn-cli find`.

## File colour requests

Use these examples in a scratch folder containing `sample.zip` and `sample.txt`.
Start without a `file-colors.toml` there and run the commands in order.

```bash
quickthorn-cli colors list --file-colors-store ./file-colors.toml --json
quickthorn-cli colors add --id archives --name Archives --color orange --kind file --extensions zip,7z --file-colors-store ./file-colors.toml --dry-run --json
```

The dry run checks the rule and shows the current and proposed rules. After the
person approves, save by running the same command without `--dry-run`.

```bash
quickthorn-cli colors add --id archives --name Archives --color orange --kind file --extensions zip,7z --file-colors-store ./file-colors.toml --json
```

| The person says | Do |
| --- | --- |
| "Can you make archives blue?" | `quickthorn-cli colors edit archives --color blue --file-colors-store ./file-colors.toml --dry-run --json` |
| "Can you turn off that rule?" | `quickthorn-cli colors disable archives --file-colors-store ./file-colors.toml --dry-run --json` |
| "Check this rules file." | `quickthorn-cli colors check ./file-colors.toml --file-colors-store ./file-colors.toml --json` |
| "Which rule colours the files in this folder?" | `quickthorn-cli colors preview . --len 20 --file-colors-store ./file-colors.toml --json` |
| "Include the colours in a JSON listing." | `quickthorn-cli ls . --len 20 --file-colors-store ./file-colors.toml --json` |

The preview reports matches in `window.rows`. A JSON listing reports them in
`rows`. A matching row gives the winning slot and rule ID in `file_color`.
For a real edit, use the person's store after confirmation and read the rules
back after saving. See [File colours](user-guide.md#file-colours) for matching
rules and platform limits.

## Developer Storage

Start with `quickthorn-cli managed protect status --json`. Ask for an approved local
folder and a free-space goal. Do not install hooks or change temporary paths.
Preview the complete scope, then apply the same options only after approval.

```powershell
quickthorn-cli managed protect configure --watch S:\Projects --keep-free 15G --dry-run --json
quickthorn-cli managed protect configure --watch S:\Projects --keep-free 15G --plan TOKEN --yes --json
quickthorn-cli managed protect scan --offset 0 --limit 20 --json
quickthorn-cli managed protect clean --dry-run --json
quickthorn-cli managed protect check --dry-run --json
quickthorn-cli managed protect disable --dry-run --json
```

By default configure schedules monitoring only. Use `--manual` for on-demand
checks or `--automatic` for approved permanent cleanup under pressure.
The latter applies across **all** listed scopes. Review the complete preview
again when adding paths. A missing task requires `repair --dry-run` then
`repair --plan TOKEN --yes`. Use the returned `plan` token for any automatic
enable or subsequent settings change. Disable with `disable --yes` before downgrading. This retains
the audit history, running job commitments and legacy tool configuration.

Manual removal uses `clean --plan TOKEN --yes` with the same page options
within ten minutes. Obtain explicit consent first. `cancel --yes` revokes
pending batches. Already removed files cannot be restored. An interrupted
operation requires a fresh review.

For a participating job use `quickthorn-cli managed protect run --volume S:\Projects
--growth 6G -- cargo build`. Repeat both options for multiple drives. Quickthorn
passes the command's output and exit status through. Use `--wait 300` before the command to wait up to five minutes for
space. If another check is active, Quickthorn still measures capacity and can start a
job that fits. A waiting job retries admission and any skipped recovery check.
The full growth estimate stays reserved until the job exits, including bytes
already written. Ctrl+C cancels a waiting request before launch. Review
uncertain owners before using `release --job ID --dry-run`.
Confirm with `--yes` only after independently checking that all children exited.

Use `quickthorn-cli managed protect tools --json` to see installation evidence,
selection and existing paths. A new installation gets monitoring in approved
folders only. Set `--exclude jest,vitest` to replace the exclusions or
`--exclude none` to clear them. Use `--protect-folder PATH` for exceptions.
Always inspect the full proposed list. `--forget PATH` drops a watched folder.
An automatic setup needs `--cleanup-tool cargo` for verified Cargo sessions.
Monitoring and organization confer no automatic deletion rights.

To organize future commands, add `--home PATH --route cargo,jest,npm` to the
configuration preview. Use an existing local directory, review the exact
cache changes, then repeat with the returned plan and `--yes`. Restore an
unchanged owned setting with `--restore npm`. Already running tools can
retain old environment values until restarted. No global temp changes are needed.

```powershell
quickthorn-cli managed protect run --volume S:\Dev --growth 2G --tool cargo --repo S:\Projects\app --dry-run
quickthorn-cli managed protect run --volume S:\Dev --growth 2G --tool cargo --repo S:\Projects\app -- cargo build
quickthorn-cli managed protect run --volume S:\Dev --growth 1G --tool jest --repo S:\Projects\app -- npm test
```

Estimate actual growth and include the output volume. A test launch gets a
private temp folder each time. Cargo reuses the worktree's folder.
Use **View activity** to inspect literal path overrides. Change them in the
calling tool or project only after review.

The version 2 [machine-local policy example](examples/protection.local.json.example)
is disabled. Configure creates the machine-specific revision, canonical paths,
folder and volume identities and byte reserves. Never copy identities across
machines. A replacement folder needs fresh approval.

## Managed folders

Read the current settings with `quickthorn-cli managed config show --json` and the
setting descriptions with `quickthorn-cli managed describe --json`. Quickthorn keeps
portable settings in `managed.toml` and paths for this machine in
`managed.local.toml`. A location without a path is inactive on this machine.

Preview settings changes, allocation, adoption and pins with `--dry-run --json`,
then confirm and apply them. Run `managed config validate --json` and
`managed report --json` to verify the result. Pass `--config-dir PATH` to use
an isolated configuration.

Use `managed config add-location ID --path PATH --mode allocate --kinds all
--auto-configure-tools --dry-run --json` to preview saving one unified managed
location for all folder types (organized into `tmp/`, `scratch/`, `cache/`,
`evidence/`, `worktree/` subfolders via `layout = by-kind`) and automatically
wiring unset session slots, `sessions.auto_env`, and all bundled tool profiles.
For a single-type watch location, pass `--mode observe --kind scratch
--retain-days 12`. Saving updates configuration and moves no files. Only
matching folder notes at this location use a location's keep time.

New unified-root, auto-pruning, and session settings (all reachable via
`managed config set` / `managed config reset` with `--dry-run --json`):

- `root.ID.kinds` — `all` or a comma-separated list of folder types (e.g. `cache,scratch`).
- `root.ID.layout` — `by-kind` (per-type subfolders inside one root) or `flat` (direct children; legacy default).
- `kind.TYPE.auto_quarantine`, `kind.TYPE.auto_purge` — `true` or `false` (default `false`). **Ask explicitly before turning on unattended movement or deletion.**
- `root.ID.auto_quarantine`, `root.ID.auto_purge` — `true`, `false`, or `unset` (inherits the folder type's rule). **Ask explicitly before enabling.**
- `sessions.auto_env` — `true` or `false` (default `false`; turned on by `--auto-configure-tools`). Injects managed paths automatically into Quickthorn-launched terminals (`F9`) and Command Dock runs.

Set or reset `root.ID.retain_days` with `managed config set` or `managed config
reset`, both with `--dry-run --json` for a preview. Reset restores the shared
type default. Resetting `root.ID.kind` also clears its location-specific keep
time. Cache folders have no age-based expiry. The setting
`root.ID.quarantine_days` controls how long already set-aside folders stay in
quarantine.

Desktop and terminal Settings show affected folders before you save a keep-time
change or reset. A location that inherits its type's keep time shows the file that
supplies it. Use **Stop managing** to remove a location from the report. Its
folders and files stay where they are.

Use `quickthorn-cli managed scan PATH --out PLAN.json --json` (read-only) to find
existing build caches, test output, and optional scratch folders (`--include-scratch`)
outside managed locations. Review the recommended actions (`move`,
`move_and_link`, `watch_in_place`, `skip`), preview with
`managed intake PLAN.json --dry-run --json`, and only run without `--dry-run`
after the person approves. Relocated folders run through the operation queue
and can be reversed with `quickthorn-cli undo --queue QUEUE_PATH`.

Run `quickthorn-cli managed wiring status --json` without asking: it is read-only and
shows, per item (`user-env`, `system-temp`, `shell-hook:<shell>`,
`claude-hook`, `folders`), what Quickthorn wants, what the user environment holds and
what the current process sees. `restartNeeded: true` means programs started
before the change (the agent itself included) must be restarted. Preview a fix
with `wiring repair --dry-run --json` (each item has `previous` and the
predicted `state`) and apply only after the person approves; `wiring remove`
gives back the previous values. **System-wide temp folder**
(`--system-temp on|off`, default off) sets `TEMP` and `TMP` for every program to
a pinned managed folder; warn that programs cannot write temp files when that
drive is missing at sign-in, and never turn it on without the person's
agreement. Limit a repair to items with `--only ID[,ID]`.

Use `quickthorn-cli managed shell-hook print --shell powershell|pwsh|bash|zsh|fish --json` to
inspect one shell hook, `shell-hook install --dry-run --json`
to preview edits to the person's shell profile, and `shell-hook remove --json`
to undo it cleanly (restoring the original profile byte-for-byte).

Run `quickthorn-cli managed plan --json` without asking to preview cleanup. The
command is read-only unless you pass `--out FILE` to save a copy. Nothing is
moved or deleted. **Set aside** (`quarantine`) means the folder passed the
planning checks. **Keep** (`keep`) means it should stay in place.
**Report only** (`report-only`) means Quickthorn lacks a valid folder note tied to
that path. Review the reasons before suggesting any cleanup.

Run `quickthorn-cli managed purge --json` to preview quarantine cleanup. Confirm
permanent deletion with `--yes` or send eligible folders to the system trash
with `--trash`. The report counts logical regular-file bytes removed, so the
volume's free-space change may differ for sparse files and hard links. Sending
folders to trash reports zero bytes freed.

Run `quickthorn-cli managed recover --json` to reconcile an interrupted apply and
show where the folder ended up. Recovery can run after the saved plan expires.
`managed report --json` shows pending locations and keeps their receipts on
disk. Apply, restore and confirmed purge also check for interrupted applies
before changing folders. A purge run leaves any folder it just recovered in
quarantine for you to review before a later purge.

| The person says | Do |
| --- | --- |
| “Put all my build caches, scratch, and worktrees in one folder and set up my tools” | Preview with `managed config add-location main --path PATH --mode allocate --kinds all --auto-configure-tools --dry-run --json`, confirm, then drop `--dry-run`. |
| “Automatically set managed paths in Quickthorn terminals” | Preview `managed config set sessions.auto_env true --dry-run --json`, confirm, then apply. Undo with `false`. |
| “Also set managed paths in my outside PowerShell / Bash / Zsh / Fish terminals” | Preview `managed shell-hook install --shell SHELL --dry-run --json`, confirm, then drop `--dry-run`. Undo with `managed shell-hook remove --shell SHELL`. |
| “Find my existing build caches and move them into my managed folder” | Run `managed scan PATH --out PLAN.json --json`, show candidates and actions, confirm, then run `managed intake PLAN.json --queue QUEUE_PATH --json`. Undo with `quickthorn-cli undo --queue QUEUE_PATH`. |
| “Auto-quarantine old temporary folders” | Explain the risk first. Only on an explicit yes: `managed config set kind.tmp.auto_quarantine true --dry-run --json`, then apply. Undo with `false`. |
| “Watch this location” | `managed config add-root ID --path PATH --mode observe` |
| “Create scratch folders here” | Add the location with `--mode allocate`, or use `managed config set root.ID.mode allocate` |
| “Leave the location available on my other machines” | `managed config set paths.ID unset` |
| “Stop managing this location” | `managed config remove-root ID` |
| “Keep quarantined folders for seven days” | `managed config set root.ID.quarantine_days 7 --dry-run --json` previews the change. Remove `--dry-run` to save it. Set the value to `unset` to disable purge or `0` to make quarantined folders eligible immediately. |
| “Keep benchmark folders for three days” | `managed config add-kind bench --retain-days 3` |
| “Reset the Scratch lifetime” | `managed config remove-kind scratch` removes its override |
| “Keep this folder forever” | `managed pin PATH`, reversed with `managed unpin PATH` |
| “Always keep folders with these names” | `managed config add-never-touch PATTERN`, reversed with `managed config remove-never-touch PATTERN`. Both accept `--local`, `--dry-run`, and `--json`. |
| “Put new session folders here” | `managed config set sessions.root ID` with an allocate location |
| “Use these locations for tool output” | `managed config set sessions.caches ID` or `managed config set sessions.scratch ID` |
| “Use this tool's managed paths” | `managed profiles enable ID`, reversed with `managed profiles disable ID` |
| “Check my managed folders daily” | Preview the OS scheduler entry with `managed schedule print --json` (installs nothing), confirm, then install with `managed schedule install --json`. Undo with `managed schedule remove --json`. |
| “Set aside expired folders automatically during the daily check” | Explain that this moves expired folders from closed sessions only (open sessions stay untouched). Preview with `managed config set root.ID.auto_quarantine true --dry-run --json`, confirm, then apply with `--yes --json`. Undo with `managed config set root.ID.auto_quarantine false --json`. |
| “Delete set-aside folders automatically after N days” | Explain that this permanently deletes quarantined folders once older than `quarantine_days` and cannot be undone. Ensure `root.ID.quarantine_days` is set, preview with `managed config set root.ID.auto_purge true --dry-run --json`, confirm, then apply with `--yes --json`. Undo with `managed config set root.ID.auto_purge false --json`. |
| “Warn me when disk space is low in this location” | Preview with `managed config set root.ID.low_free_space_bytes 10G --dry-run --json` (accepts bytes or K/M/G/T binary units), then save without `--dry-run`. Undo with `managed config reset root.ID.low_free_space_bytes --json`. |

The desktop now uses Developer Storage. Inspect legacy effects under **Previous
settings** and edit legacy policies through the CLI. Keep existing mappings
when retiring individual hooks. Avoid `--auto-configure-tools` for drive monitoring.

Use `quickthorn-cli managed config remove-missing --dry-run --json` to list missing
locations in `missingLocations`. The field is absent if none qualify. Run without
`--dry-run` to remove the currently eligible settings entries. The CLI checks
again on each invocation. No files are deleted. Locations used by sessions,
unmapped locations and paths with unavailable parents are excluded.

Run `quickthorn-cli managed run-scheduled --json` to execute the scheduled check immediately and update `last-report.json`. Under default settings it writes `last-report.json` and changes nothing. Desktop and terminal show a calm startup notice from `last-report.json` when folders are ready to quarantine or a location's volume is below `low_free_space_bytes`. Review the separate daily job before changing legacy quarantine or purge policies.

Use `managed config set policy.max_retain_days DAYS` to change the upper limit.
Each type's keep period must fit within that limit. See [running Quickthorn](running-quickthorn.md#managed-folders).

Always-keep patterns match whole folder names, ignoring case. Use `*` for any
number of characters or `?` for one character. Patterns in both settings files
apply together. Use `--local` to edit the patterns for this machine.

When a report names an invalid or unreadable folder note, preview a fresh note
with `managed adopt PATH --kind TYPE --replace --dry-run --json`. Show the person
the new keep period and explain that the old note's fields are discarded. After
confirmation, run the command without `--dry-run` and check the report again.

Use `unset` in place of a location ID to clear any session setting. Read
`managed profiles list --repo PATH --json` to see which tools are detected
and which you enabled. Detection and folder labels are advisory. A profile
takes effect only when enabled.

Preview a session with `managed env --shell json --repo PATH --dry-run`.
When starting one in a shell, apply the successful command's output with
`eval` in Bash or Zsh or `Invoke-Expression` in PowerShell. For a hook that
launches child processes, use `--shell json` and pass the `env` object into
those processes. Keep the session ID and close it when the session ends.
See [shell and agent examples](managed-session-setup.md) for complete snippets.
