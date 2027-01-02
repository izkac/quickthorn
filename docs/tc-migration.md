# Your hands already know Quickthorn

Quickthorn keeps Total Commander’s core chords so a TC user can switch without
relearning muscle memory. This one-pager is the cheat sheet. The live map (after
any rebinds) is always:

```bash
quickthorn-cli keymap list
```

## Make the rest feel the same

**Settings → Total Commander** has one switch for each default that differs:
marking with the right mouse button (hold it for the Explorer menu), Total
Commander's shortcuts, typing into the command line, keeping marks on Esc, asking
before drag and drop, selecting the extension when renaming, opening a new file in
the editor, sizes in bytes and `[folder]` names. **Turn all on** sets them together.

Still different: folders follow the chosen sort order instead of always sorting by
name, and numbers in names sort by value (`file2` before `file10`).

## Chord cheat sheet

| Chord | Total Commander | Quickthorn |
| ----- | --------------- | ---- |
| Tab | Other panel | Other pane |
| Shift+F2 | Compare Directories | Mark unique and newer files in both loaded pane listings |
| Ctrl+P → Compare Files by Content | Compare by Content | Aligned text and hex comparison in desktop and terminal |
| Ctrl+P → Compare Directory Trees | Synchronize Dirs | Recursive comparison, row overrides, and explicit plan preview and approval |
| Ctrl+backtick (`` Ctrl+` ``) / Ctrl+O | Command line | Focus the Command Dock on desktop / in the terminal pane. In the dock, Enter submits and Esc returns to the pane with the draft kept. |
| Ctrl+Enter | Insert cursor name | Insert the name quoted for the shell. In the Favorites picker this opens a new tab. |
| Ctrl+Shift+Enter | Insert cursor path | Insert the full local path quoted for the shell. |
| Ctrl+E | Recall a command | Focus the dock and recall the previous command. In the desktop dock, Ctrl+E / Ctrl+X walk back and forward. |
| Alt+F8 | Command history | Open **History**. Choosing an entry fills the draft. |
| F3 | View | Internal viewer |
| Ctrl+F1 / Ctrl+F2 | Brief / full view | Compact / Details view |
| Ctrl+Shift+F1 | Thumbnails view | Thumbnails view for the active pane (local folders; other locations show file-type icons). Arrow keys move through the grid; Shift+arrows mark. Ctrl+Shift+F1 again returns to the list. |
| Ctrl+P → Choose Column Set | Custom columns | Built-in sets only: Standard, Media (Dimensions), Permissions (Attributes), Git (the status column shows in every set once `vcs.git` is on). No user-defined columns or plugins. |
| F4 | Edit | External editor for local files; [tracked local copies](user-guide.md#external-editing-with-f4) for writable SFTP files and archive members |
| Ctrl+Shift+F5 | [Create shortcut](https://www.ghisler.com/efaqfile.htm) | Create a filesystem link in the other pane. Far users (`Alt+F6`) and MC users (`Ctrl+X S` or `Ctrl+X L`) can use this chord or **Create link** in the palette. |
| Shift+F4 | New file + edit | Create empty file with optional **Open in editor** toggle (`tools.open_created_file_in_editor`, off by default) |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / Cut / Paste | Desktop file clipboard; text fields keep text shortcuts |
| Ctrl+F4 | Sort by extension | Sort by the Ext column |
| F5 | Copy | Confirm Copy with an editable destination, initially the other pane; one item can receive a new name |
| Shift+F5 | Copy under a new name in the same folder | Same: the Copy dialog opens with the file's own path and its name selected. With several items it starts with their folder. |
| Alt+Enter | Properties | The system's Properties window. Where there is none (an archive member, a remote entry, more than 32 items), Quickthorn shows its own dialog and says why. In the terminal app it shows the pane details, like F12. |
| F6 | Move / rename | Confirm Move with an editable destination, initially the other pane; one item can receive a new name |
| Shift+F6 | Rename | Rename in place (desktop also binds **F2**, the Explorer rename key; TC's F2 re-read is Ctrl+R, or F2 under the `vanilla-tc` preset) |
| F7 | Mkdir | New directory |
| F8 / Del | Delete | Trash (OS recycle, confirm by default) |
| Ctrl+F8 | Tree in place of the active panel, with Enter opening in the other panel | Same placement and Enter target. Quickthorn applies it to the active tab and restores its file list when toggled back. |
| Ctrl+Shift+F8 | Cycle separate tree panel layouts | Cycles **Off → One tree for both panes → A tree beside each pane → Off** and saves the layout. |
| Alt+F10 | Open a modal tree dialog | Focuses the tree for the active pane. With the layout off, Quickthorn shows a temporary tree unless the active tab already shows a tree. |
| Shift+Del / Shift+F8 | Delete permanently | Permanent delete (confirm on desktop and terminal) |
| Enter | Open / enter | Open / enter dir or archive |
| Backspace | Parent | Parent |
| Ctrl+\\ / Ctrl+< | Root | Drive root (Ctrl+< suits layouts where \\ needs AltGr) |
| Ctrl+PgUp | Parent | Parent |
| Ctrl+PgDn | Enter archive/dir | Enter dir or archive |
| Alt+F1 / Alt+F2 | Drive left / right | Locations menu left / right |
| Ctrl+R | Refresh, keeping the cursor and the selection | Same |
| Ctrl+U | Swap panels | Swap panes |
| Ctrl+T / Ctrl+W | New / close tab | New / close tab |
| Ctrl+D | Directory hotlist | Your favorites only, with groups you can fold. Press Ctrl+D again for recent folders, then open tabs (deviation: the second press does not close it; Escape does). Type to search, or enter a path. The manager is a separate screen |
| Alt+Down | History | Pane history |
| Insert | Select + advance | Select + advance |
| Shift+Up / Down / Home / End / PgUp / PgDn | Range select | Inclusive range from the keyboard anchor, added to existing Insert/Space marks as in TC |
| Space | Select (+ dir size) | Select (+ async dir size) |
| Alt+Shift+Enter | Count space occupied by all subdirectories | Scan folder space usage recursively (`select.calculate_all_dir_sizes`): retained for instant drill-down, share bars, and in-place subtree rescan; clear via Commands (`select.clear_dir_sizes`) |
| Num + / − / \* | Pattern select | Same |
| Ctrl+Num + / − | Select / deselect all | Same (folders included, like Ctrl+A) |
| Alt+Num + / − | Select / deselect same extension | Same (files only; skips folders and `..`) |
| Num / | Restore selection | Restore previous selection |
| Ctrl+A | Select all | Select all |
| Alt+F7 | Find files | Find files (desktop: while the dialog is open, Alt+F7 hides it and the search keeps running; Alt+F7 again reopens the same search) |
| Ctrl+M | Multi-rename | Desktop and terminal Multi-rename with presets, mask tokens, and Edit names in the F4 editor |
| Ctrl+Left / Right | Open the folder under the cursor in the other panel; on a file, the current folder | Same (`..` does nothing) |
| Ctrl+Up | Open the folder under the cursor in a new tab | Same, archives too. Within a second of typing a file name it goes to the previous match instead. |
| Middle click on a tab | Close the tab | Same (not the last tab or a locked one) |
| Ctrl+= (`Ctrl+Equal`) | Target = Source | Open active pane's folder in inactive pane (focus stays) |
| Ctrl+H | (often custom) | Toggle hidden files |
| Alt+F5 | Pack | Create a ZIP, 7z, TAR, or TAR compressed with gzip, xz, Zstandard or bzip2 in the other pane. |
| Alt+F9 | Unpack | Extract selected archives, starting with the other pane as the destination. Choose whether to keep paths, use one folder per archive, or match members by wildcard. |
| Alt+Shift+F9 | Test archives | Verify the selected archives and see any failures without extracting files. |
| Ctrl+P → Change Attributes (`file.change_attributes`) | Files → Change Attributes | Capability-aware desktop & TUI dialog (tri-state Windows flags, POSIX octal mode, timestamps / `--reference`, recursive) and `quickthorn-cli attributes` (alias `chmod-attr`) |
| Ctrl+P → Split File (`file.split`) | Files → Split File | Desktop & TUI dialog and `quickthorn-cli split`: `<name>.001`.. parts (≥ 64 KiB, ≤ 10,000 parts) with optional TC-compatible `.crc` or `.sha256` manifest |
| Ctrl+P → Combine Files (`file.combine`) | Files → Combine Files | Desktop & TUI dialog and `quickthorn-cli combine`: `.001` auto-discovery or selected parts, atomic publish, and default `.crc` / `.sha256` manifest verification |

The `..` row behaves as in Total Commander: Enter on it goes up, and the cursor lands on `..` when you enter a folder.

Quickthorn's **Ctrl+M** uses `[N]`, `[E]`, and `[C]` for name, extension, and
counter. Saved presets store the whole rule set, including search, counter,
and case. Quickthorn stores them in `multi_rename_presets.toml` beside
`settings.toml`. **Edit names…** opens the preview in your F4 editor. Save
with the same number and order of lines, then reload the list to check it
before applying. The terminal opens presets with **F2** and uses **F4** to
edit names and **F5** to reload. [All rename tokens and CLI examples](user-guide.md#renaming-one-item-and-renaming-many)

See the [Command Dock guide](user-guide.md#command-dock) for output, history,
and interactive commands. The terminal can only use shortcuts it reports to
Quickthorn. Use **Commands** to reach insert actions if a chord is unavailable. For
TC-style `usercmd.ini` / custom button-bar external tools, configure
`commands.toml` in **Settings → Tools → User commands** (safe argv
placeholders including `{selected_list_file}` for TC's `%L`, bindable via
`user_command.run` in `keymap.toml`, and pinnable to the toolbar via
`ui.pinned_commands`).

Quickthorn refuses file operations in tree focus. From an in-pane tree, **Esc** or
**Tab** switches to the other pane. From a separate tree panel, both keys
return focus to the file list. See [Folder tree](user-guide.md#folder-tree).

## Favorites as Copy/Move destinations

TC users can keep treating **Ctrl+D** as the directory hotlist. Quickthorn also offers
favorites directly in the **F5** Copy / **F6** Move destination field on desktop
and TUI: edit to a nonempty plain name, press **Down**, then **Enter** to fill
the exact directory. No result is highlighted initially, and filling never
starts a job; confirm again to submit. Bare Enter keeps the literal text and
ordinary absolute-path validation, so `archive` or `report-v2.docx` alone is
refused. Explicit paths and the unchanged initial destination do not open
suggestions. `@archive` explicitly chooses an alias and always means a
directory; `@archive/sub/new-name` uses the ordinary destination interpretation.
The preview shows the resolved destination. A changed alias requires another
confirmation; a remote alias requires an already connected saved connection.

Inside Favorites & folders, **Copy selection here** / **Move selection here**
(default F5/F6) use the pane that opened the picker, even when inactive, and
open the same confirmation. Cancel restores the picker query and selected
result; confirmation closes it and returns focus to that pane. Visible menu
actions and Keyboard Help show live scoped bindings after a rebind. Outside
the picker, the ordinary F5/F6 bindings still apply. Unavailable remote
destinations show why and do not connect automatically.

## Copy and move options: "Only files of this type", Verify, speed limit

Each TC copy option has a Quickthorn counterpart in the **F5** / **F6** dialog's
**Options** area. Reach it with **Tab**.

| In TC | In Quickthorn | Difference |
| ----- | ------- | ---------- |
| **Only files of this type** (`*.txt *.doc \| *.bak node_modules\`) | **Filter** field, same text form | Patterns match names only, never paths. Excluded folders are not entered. Folders are created only when they receive files. A filtered Move leaves non-empty source folders in place |
| **Verify** (copy, then compare) | **Verify** checkbox; default in Settings → Copy and move → **Verify copies** | Quickthorn compares SHA-256 hashes **before** publishing, so a failed check leaves the old destination file untouched. A local read-back may come from the memory cache. Unavailable where the destination cannot read a copy back |
| Speed limit for background transfers | **Speed limit** per job (dialog, or **Details** while it runs), plus **Speed limit for all transfers** in Settings | Rates are 1024-based (`512K`, `10M`, `off`). When both limits are set, the lower one applies |

See [Copy and move options](user-guide.md#copy-and-move-options-filter-verify-speed-limit).

## Trash / Recycle Bin view

Total Commander has no built-in Recycle Bin panel; it relies on the OS shell
window. Quickthorn adds a session-scoped **Trash** view reached from the Locations
menu (**Alt+F1** / **Alt+F2** → **Trash**, or **Alt+T** in the terminal
Locations picker) or **Commands → Open Trash** (`trash.open`).

Inside the Trash view, familiar TC keys keep safe, predictable meanings:

| Chord | Meaning in Trash view |
| ----- | --------------------- |
| **F6** | Restore the chosen Trash item(s) into the opposite pane's local folder (never overwrites existing files). |
| **F8** / **Delete** / **Shift+Delete** / **Shift+F8** | Permanently delete the chosen Trash item(s) after explicit confirmation (cannot be turned off by settings). |

See [Browsing and restoring Trash](user-guide.md#browsing-and-restoring-trash)
for columns, conflict choices, Empty Trash, and platform limits.

## Directory hotlist quick access

TC has no equivalent of Quickthorn's personal alias paths. Directory Opus users can
map the idea of `/alias` to Quickthorn's `@alias` or `@alias/sub`. Assign the alias
in Manage favorites; only the exact alias (Unicode lowercase comparison)
resolves, never a label or unique prefix. It is separate from quick-key slots
and workspace hotkeys. Type `./@name` for a literal relative folder beginning
with `@`. Alias navigation opens one folder without applying a favorite's view
preset; a pair alias is not a single-folder destination. See
[alias paths](user-guide.md#alias-paths) for completion, Find and literal contexts.

TC's **Ctrl+D** directory-hotlist menu maps most closely to Quickthorn's compact
**Favorites menu**, opened by the toolbar chevron or **Favorites quick menu**
in Commands (`hotlist.quick_menu`, no default chord). Quickthorn keeps **Ctrl+D** for
the searchable full picker; the toolbar's star/word body and each pane's star
also open that picker. A filled pane star reports a saved folder and never
toggles saving. More… in the quick menu opens the full picker for the same pane.

Quickthorn's [Project places](user-guide.md#project-places) are shared navigation
data in a repository's `.quickthorn/places.toml`, separate from your personal hotlist.
The nearest file supplies a Project section in the picker and compact menu;
nested files do not merge. Unlike TC hotlist command entries, project places
cannot run commands or scripts: targets are literal folders inside the project
root, with no alias, environment-variable or template expansion. They carry no
hotkeys, Quick keys or view presets. **Add Project Place to Favorites** saves
an independent personal favorite; it never edits the shared file. **Reload
Project Places** and **Show Project Places File** are also available through
command search. All three have no default chord, so Ctrl+D keeps its existing
picker role.

TC hotlist hotkeys map to Quickthorn's per-favorite **Keyboard shortcut**, assigned
in Manage favorites or through `quickthorn-cli keymap set` with the stable favorite
ID. For example, Alt+Shift+H can open the favorite named Quickthorn. Review desktop
and terminal conflicts before confirming. A **Quick key** slot is different:
digits 1–9 work inside the quick menu, and Alt+1…9 in the desktop picker
(Ctrl+1…9 in the terminal picker), regardless of filtering or visible position.
Letters in the quick menu move focus and never open a folder.

TC hotlist entries that carry a **target** (second-pane) path map to a Quickthorn
**pair**: the source path becomes **Left** and the target path becomes **Right**.
TC opens the source in the active panel and the target in the other one; Quickthorn
pairs are fixed, so Left always opens in the left pane. If you used a TC entry
from the right panel, use **Open swapped** for the mirrored layout. **Open in
current tabs** keeps the sides fixed and only reuses the existing tabs instead
of adding new ones.
A TC entry with no target is an ordinary favorite. Import creates these pairs;
**Add both panes as pair** also saves the current layout. A pair carries optional per-side view presets (sort,
filter, hidden files, newest-file cursor), which TC's hotlist has no equivalent
for. See [Favorite places](user-guide.md#favorite-places-pairs-group-tabs-and-view-presets).

Quickthorn can also remember machine-local health and folder identity. An explicit
open of a missing supported local favorite can offer **Moved to…** with
**Update and open**, **Open once** and Cancel; it never repairs a saved path
automatically. Update has ordinary favorite Undo. The separate state sidecar
must stay out of hotlist sharing/sync. See
[health, relocation and platform limits](user-guide.md#favorite-health-and-moved-folders).

Favorite shortcuts persist in `keymap.toml`, separately from favorite edits.
Removing the favorite leaves its chord bound with a missing-target failure;
Undo reconnects the same ID. **Remove shortcut** resets that chord, restoring
the lower keymap layer; **Unbind** masks it. See
[binding and recovery](running-quickthorn.md#favorite-shortcuts).

Meta favorite chords are undeliverable with current TUI startup; Alt is not
Meta, and no enhanced input protocol is enabled. macOS runtime has not been
tested; Linux interception depends on the desktop/window manager. See the
native coverage and limits.

## Bring your directory hotlist

Open **Ctrl+D → Manage favorites → Import…**, choose **Total Commander**, enter
the full source-file path (or **Use selected file**), then **Preview import**.
Review the grouped statuses and checkboxes before **Import selected**. Nothing
is saved by previewing. Encoding and missing-variable inputs appear when needed;
changing them requires a new preview. **Close** cancels the preview.

For a headless dry run, start in a folder containing a copy named `wincmd.ini`.
This Windows PowerShell example uses separate Quickthorn stores; replace the explicit
`COMMANDER_PATH` value with the original TC installation folder:

```powershell
quickthorn-cli hotlist import --from tc .\wincmd.ini --dry-run --store .\quickthorn-hotlist.toml --connections-store .\quickthorn-connections.toml --set-var 'COMMANDER_PATH=C:\totalcmd'
```

The command prints `import-summary:` and one `import-candidate:` JSON record per
candidate. Dry run leaves favorites, backups and locks unchanged. Use the
[complete isolated CLI example](running-quickthorn.md#favorites-import-and-export)
to select or exclude candidates and bind apply to the dry run's source digest
and store revision. Removing `--dry-run` applies in that invocation; review the
selection first. Import adds records without replacing existing favorites.

- The outermost submenu becomes one group. Deeper names become label prefixes:
  Work / Daily / Logs becomes group Work and label `Daily › Logs`. Separators
  disappear. Existing group names match case-insensitively.
- `&3 Logs` becomes `3 Logs`, keeping the digit. Slot 3 is assigned only if that
  digit occurs once across the whole source and the slot is free. Other `&`
  markers disappear; `&&` becomes a literal ampersand. Import does not create
  workspace keyboard shortcuts.
- Native paths recognize `%NAME%`. Quickthorn does not guess application-specific
  values such as `%COMMANDER_PATH%` or `%DC_CONFIG_PATH%`. A missing value is
  reported. An explicit `--set-var NAME=VALUE` substitutes once as a fixed
  literal fragment, which survives restart without that variable; percent text
  and braces inside the value are never expanded recursively. Other supported
  local environment references remain Dynamic `{env:NAME}` references and use
  the environment when opened. Unsupported remote environment references fold
  once at import; saved remote Dynamic targets support dates, not environment
  tokens. URI percent escapes always follow URI syntax, including inside TC/DC:
  `/%41%42` means `/AB`, while raw `%NAME%` in a URI is invalid URI syntax.
- `cmdN=cd …` imports a folder. `pathN` supplies the pair's fixed Right side,
  with `cmdN` on Left; use **Open swapped** if needed. TC has no Quickthorn view
  presets to import. Command entries, including `cm_…`, are reported and
  skipped, never executed; reports omit their arguments.
- Numbering starts at `menu1` and stops at the first missing `menuN`; later
  numbered keys are reported as ignored. `RedirectSection` is reported but
  never followed: select the redirected file itself. Relative, drive-relative,
  shell-namespace and filesystem-plugin targets are unsupported. Windows UNC
  imports are unsupported pending separate local VFS routing, even when a saved
  SMB connection matches.

TC decoding is strict: file-level UTF-8/UTF-16LE BOMs and per-value UTF-8
signatures are honored. Auto uses UTF-8 when the whole unsigned file is valid
UTF-8; otherwise Windows uses its system ANSI code page. Elsewhere that legacy
fallback is unavailable, so choose an encoding rather than guessing ambiguous
bytes. Choices are `utf-8`, `utf-16le`, `windows-1252` on every platform, and
`codepage:N` on Windows. UTF-16BE is unsupported. A value that cannot decode
becomes an unsupported candidate; no replacement characters are inserted.

The desktop offers **Undo import** for the whole batch. It uses the favorites
Undo receipt in that same running workspace, and refuses if another favorite
edit has changed the collection; it does not erase intervening edits. A one-shot
CLI process exits with its receipt, so a later process cannot undo that import.
Use one `quickthorn-cli workspace` session for scripted import and Undo. The terminal
has no import wizard: use the CLI against the same store, then **Ctrl+R** in
**Manage Favorites** to reload. See the [source, privacy and platform limits](user-guide.md#favorites-import-and-export).

## Define colors by file type

Total Commander's **Configuration → Colors → Define colors by file type** maps
to Quickthorn's [File colours](user-guide.md#file-colours). Recreate the rules in the
same order. Use a name pattern for a mask such as `*.tar.gz`, or an extension
for a type such as `zip`. For a saved search, carry over the name, entry type,
attribute, size or relative modified-age conditions that Quickthorn supports. Choose
the closest theme colour slot for each rule. The first enabled match wins.

Import from the `[Colors]` section of `wincmd.ini` is deferred. Total Commander
stores exact colour values, so mapping them to Quickthorn's nine theme slots requires
a colour choice. Some filters also refer to saved searches whose conditions
must be read from Total Commander's search settings.

## Deliberate deviations (§7.2)

TC hotlist paths such as `%USERPROFILE%\Projects` map to an explicit Quickthorn
**Dynamic** favorite with `{env:USERPROFILE}/Projects`. Windows Dynamic input
converts `%VAR%` by default and shows the canonical form before Save; a literal
Folder favorite keeps `%VAR%` unchanged. Stored templates always use `{env:NAME}`;
POSIX `$NAME`/`${NAME}` input converts only on POSIX. The keep-literal choice and
`{{`/`}}` brace escapes preserve real names containing those characters. This is
path substitution only, with no shell execution. See
[Dynamic favorites](user-guide.md#dynamic-favorites) for dates, known folders,
newest/repo rules, preview, creation limits and v4 rollback.

TC has no learned folder suggestions. Quickthorn's **Suggested folders** are an
opt-in, local-only addition and leave the hotlist's saved order untouched.
Use the row menu's **Forget** or **Never suggest this folder** to remove a
suggestion; these actions never use **Shift+Delete**, which retains its
permanent-file-delete meaning. See [what is learned and how to erase it](user-guide.md#suggested-folders).

Inside the desktop Favorites picker, **Ctrl+Enter** means New tab and
**Alt+Enter** means Other pane. The visible Open menu offers both actions, plus
New tab in other pane. These are local dialog actions; they do not change
workspace bindings such as a customized Alt+Enter for Properties. **Alt+1…9**
opens the assigned favorite by stable ID, independent of the current filter.

These chords mean something different on purpose. TC behavior stays reachable via
rebind or the vanilla-TC preset where noted.

| Chord | In TC | In Quickthorn | Why |
| ----- | ----- | ------- | --- |
| **Ctrl+F** | FTP connect | Focus the active pane's live quick filter | Modern “find in view” expectation; **Ctrl+S** and **Right Alt / Ctrl+Alt + typing** also open and incrementally narrow the pane like Total Commander's quick filter. Esc clears and returns to the rows. Connections live in the palette / connection manager / hotlist |
| **Ctrl+L** | Calculate occupied space | **Edit path** inline in the active pane's breadcrumb bar | Browser/Explorer address-bar habit; Enter opens a typed `C:\…` path, Esc returns to the rows. Space already sizes the folder under the cursor. Kept by the vanilla-TC preset (no separate occupied-space command) |
| **Ctrl+P** | Copy path to command line | **Commands** by default. With `vanilla-tc`, insert the active pane folder in the Command Dock. | The terminal **Commands** screen has a **Search:** field. **Copy Path to Clipboard** (`file.copy_path`) copies exact paths via the desktop palette or context menu. |
| **Ctrl+Z** | Edit file comment | **Undo latest safe file job** | Quickthorn does not implement TC's `descript.ion` comment editor. The familiar OS undo chord instead undoes the newest file job on a workspace-global, pane-independent list; press it again for older steps. It refuses changed paths, collisions, active work, and unsupported recovery rather than guessing |
| **Ctrl+Y**, **Ctrl+Shift+Z** | No file redo (TC has no file undo) | **Redo the step you last undid** | The usual OS redo chords. Any new file job clears what can be redone |
| **Alt+F4** | Exit (Windows) | Left to the OS | Window close is a platform convention |
| **Esc** in the desktop Find dialog | Closes the search dialog (and ends the search) | **Hides** the dialog; the search, its criteria and results stay, and the status bar offers Reopen / Stop | Leaving the dialog must not throw away a running search or its results. Close, the header **×** and a repeated **Alt+F7** behave the same. **Discard search…** in the dialog ends a search for good, after asking. The terminal UI keeps Esc = cancel |

**Close find results** (`find.close_results`) has no default chord. Use the **Close results** button on a pane showing find results, or **Commands** (Ctrl+P → *Close Find Results*); it returns that tab to its own folder and keeps the search. Bind it in your keymap if you want a key.

### Archives

Press **F4** on a file inside a writable ZIP, TAR, or TAR.GZ/TGZ, as in Total
Commander. Quickthorn opens a tracked private copy in your external editor and
asks before re-packing it by default. It checks the original for changes
before saving back. Read-only formats such as 7z and RAR still need a manual
copy-out. See [External editing with F4](user-guide.md#external-editing-with-f4).

For Total Commander's **Encrypt** checkbox, use **Encrypt with a password**
in Quickthorn's **Pack** dialog. Select ZIP and enter the password twice to create
an AES-256 ZIP. ZIP file names stay visible. Quickthorn can open existing encrypted
7z archives, including ones whose file names are hidden. Creation of encrypted
7z archives is currently unavailable.

Quickthorn asks for a password when you enter a 7z with encrypted headers or try to
read a protected file in a ZIP or 7z. A wrong password keeps the masked prompt
open so you can retry. In a waiting job, you can skip encrypted files or cancel.
By default, Quickthorn forgets the password when the last tab closes the archive and
the last job using it finishes. [Archive guide](user-guide.md#password-protected-archives)

If your Total Commander setup uses packer plugins for xz, bzip2 or ISO, Quickthorn
can open the corresponding TAR archives and ISO 9660 images directly. Quickthorn
also browses and packs Zstandard-compressed TAR. See the [Total Commander
plugin list](https://www.ghisler.com/plugins.htm) and Quickthorn's [format
table](user-guide.md#archives).

### FTP and WebDAV

Open **Locations** with **Alt+F1** or **Alt+F2** and choose **Connect to server**.
Use FTPS or WebDAV over HTTPS for encrypted transfers. Quickthorn supports passive
FTP only. Set up the connection in Quickthorn and enter the password or token at
sign-in. Quickthorn does not import Total Commander passwords.

### SFTP

On a writable SFTP file, **F4** follows the familiar edit, save, and upload
workflow. Quickthorn notices saves without waiting for your editor to quit. By
default it asks before uploading. You can opt into automatic upload when the
original is unchanged, but a detected conflict always requires an explicit
overwrite. Use the edit-session indicator on desktop or **Alt+E** in the
terminal to review the session. For read-only remotes, copy the file to a
local folder first.

### As Administrator

For Total Commander’s **As Administrator**, use **Retry with administrator
rights** on an eligible local access failure. Quickthorn never runs elevated as
a whole. Review the [remaining actions](user-guide.md#when-quickthorn-is-not-allowed-to-change-a-file)
before approving the one-shot helper. Undo stops at an elevated change.

### Find and undo

Total Commander can use Everything for fast name searches on Windows. In Quickthorn,
**Alt+F7** starts with **Search folders** by default. To use a running
Everything index for a covered local folder, choose **Use Everything when
possible** under **Search method**. **Search folders instead** repeats an
indexed search directly. For requirements on each platform, see the
[system index guide](user-guide.md#search-names-with-the-system-index).

**Search archives** in **Alt+F7** mirrors Total Commander's archive-search option: it is off by default and lives on the Find dialog's **Advanced** page (and in `quickthorn-tui`'s Advanced criteria or `quickthorn-cli find --search-archives`). Jumping to, viewing (**F3**), or copying a matched archive member mounts the archive chain on demand; encrypted, corrupt, or limit-truncated archives are reported in the coverage notice instead of skipped silently.

Total Commander has no undo for file operations. Quickthorn keeps your last 20 file
jobs by default (`ops.undo_max_steps`), so **Ctrl+Z** can step back through
several of them, newest first, and **Ctrl+Y** or **Ctrl+Shift+Z** redoes a
move, rename, multi-rename or new folder you just undid. The same undo is available from the
counter-clockwise Undo arrow at the right edge of the desktop's global activity
row, above the function-key bar and outside both panes, with a Redo arrow beside
it. Hover over or focus either one to see the next steps (up to 5, then "and N
more"), how many there are, and why a step is blocked. Set how many steps to
keep under Settings → General → History. Undo covers copy, move,
rename, multi-rename, create, mkdir, pack, and exactly restorable trash;
permanent delete remains permanent and stops Undo from reaching older steps.
See [Global undo](user-guide.md#global-undo).

Everything else in the daily set above matches TC closely enough that your hands
should land correctly. In the default preset, open **Commands** with **Ctrl+P**
to find an action and see its current binding. With `vanilla-tc`, type `>` first
in the dock to reach **Commands** or assign the palette its own shortcut.
