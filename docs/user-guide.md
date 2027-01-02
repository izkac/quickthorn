# Quickthorn user guide

End-user guide for the Quickthorn desktop file manager. For building from source,
CLI scripting, and agent/developer workflows, see [running-quickthorn.md](running-quickthorn.md).
Total Commander users: start with [tc-migration.md](tc-migration.md).
To run a command from a file pane, try the [Windows command line walkthrough](#try-the-command-line-on-windows).

## Install / open

**From an installer** (when you have a release build): install the AppImage/deb,
MSI, or macOS app from a GitHub Release, then launch Quickthorn. Installers are
**unsigned**, so Windows and macOS warn before the first launch; see
[packaging.md](packaging.md) for what to expect. In 0.9.0 the Windows version is
ready to use; the Linux and macOS versions are previews.

**From source** (developers):

```bash
cd apps/quickthorn-desktop/frontend && npm ci && npm run build && cd ../../..
cargo run --release -p quickthorn-desktop -- /path/you/want
```

Omit the path to open on the current working directory. You get dual panes over
real directories and an operation queue for file jobs.

The window reopens on the monitor, position and size you closed it at. If that
monitor is no longer connected, it opens on your main one. On Linux with Wayland,
the desktop chooses the position and only the size comes back.

### New versions

The desktop app tells you in the status bar when a newer version is out.
**What's new** opens its page in your web browser, with the download.
**Skip this version** keeps quiet until the next one, and **Dismiss** until the
next start. Quickthorn does not download or install anything itself.

To find out, it asks GitHub for the latest version at most once a day. The
question contains no account, file or version information, but GitHub sees your
internet address, as with any page you open. To stop it, turn off **Settings →
General → Updates → Tell me about new versions** (`updates.check`).

**Check for Updates** in **Commands** (`Ctrl+P`), or **Check now** next to the
setting, asks right away, also when the setting is off. In a shell, use
`quickthorn-cli updates check`. Version 0.9.3 and older cannot check.

If you installed Quickthorn with winget, `winget upgrade` may offer the new
version a few days later than the note does.

### Terminal UI

There is also a terminal UI (`quickthorn-tui`) for ssh sessions. In it a person can use dual panes, jobs, dialogs, Find, the viewer, quick view, locations, connections, Settings, Help, and Commands. Commands is the palette: `Ctrl+P` opens it in the default preset, the title is `Commands`, and the query line is `Search:`. Find keeps Escape as cancel. Desktop Escape still hides Find. Settings is `Ctrl+,` where the terminal reports that chord, and always reachable from Commands (`ui.settings_open`). Themes are System, Dark, Daylight (`light`), and Night Quickthorn (`night-quickthorn`). Help is F1, and Unassigned sits directly after Panel. Directory names show one trailing `/`; the size column can still say `<DIR>`. Favorites: `Ctrl+D` opens the picker, and the manager is a separate screen. Quick view paints one Close word (`Ctrl+Q Close`). This guide focuses on the desktop app.

## Navigation

Quickthorn is dual-pane. **Tab** switches the active pane, or moves in and out
of the preview while Quick View is open. **Enter** runs
`file.activate` on the current row: directories, synthetic `..` parents, and
allowlisted archives navigate once; a platform-runnable file launches; an
ordinary local file opens with its association (`file.open_system` is
unchanged). **Ctrl+PgDn** stays navigation-only `nav.enter` (directory or
allowlisted archive under the cursor; a regular file is a no-op). Shared
activation targets only the current row, or a click that still matches the
rendered listing. Remote paths, archive members, missing files, and
unsupported runnables refuse with a typed error instead of guessing a shell
command. **Backspace** / **Ctrl+PgUp** go to the parent; **Ctrl+\\** (or
**Ctrl+<** where `\` needs AltGr) jumps to the drive root. In the desktop app,
Ctrl shortcuts on the `\`, `=`, `,` and `` ` `` keys go by the key's position on a US
keyboard, so they work on any layout.

The back and forward buttons on the side of a mouse work in the desktop app.
They act on the pane under the pointer, and on the active pane when the pointer
is elsewhere in the window. Back goes to the folder you were in before, and
forward returns from it, like **Alt+Left** and **Alt+Right**. To make back go up
one folder instead, set **Settings → General → Mouse back button**
(`ui.mouse_back_button`) to **Parent folder**. Trash and Network lists have no
parent folder, so there back always goes to the previous place. The buttons do
nothing while a dialog or menu is open.

With a file list focused, type the start of a filename to jump to it. This
moves the cursor and keeps your marks and filter. After a one-second pause,
your next character starts a new prefix. Press the same letter again to go to the next
name that starts with it. Backspace edits the prefix and Escape clears it. Ctrl+Down and
Ctrl+Up cycle matching names; after that pause Ctrl+Up opens a new tab again. Explicitly assigned shortcuts still win. To
incrementally narrow the list as you type (like Total Commander's quick filter),
hold **Right Alt** (or **Ctrl+Alt**) + a letter, or press **Ctrl+S** (or **Ctrl+F**
in the default preset). In Settings > Keymap, Filename quick search can use plain
typing (the default), Ctrl+Alt typing, or Off. The terminal UI uses the same
setting and matching.

Every folder you can go up from shows a `..` row at the top. Enter or
double-click on it goes up; the cursor starts on it when you enter a folder;
it can't be selected and file operations ignore it; it doesn't appear at a
drive root. The TUI shows it as `↑ ..`.

Press **Shift+F2** (Compare Directories) to replace the marks in both panes
with regular files found only in that pane or newer than their matching file
in the other pane. Quickthorn compares the loaded rows using each pane's filters and
hidden-file setting. Equal or unknown modification times leave matching files
unmarked. The comparison keeps both cursors and the active pane in place and
uses only the metadata already loaded in the two listings.
Basenames match exactly unless both providers report case-insensitive names.

**Runnable types.** Linux (natively tested here): a regular file with execute
permission and a supported shebang or binary is launched with that exact path as
argv0 and the containing directory as cwd. macOS application bundles (`.app`)
and Windows runnables (`.exe`, `.com`, `.bat`, `.cmd`, `.msi`) use their native
launch route; those adapters are compile- and unit-tested, not natively run on
this Linux host. Quickthorn does not execute Windows scripts on POSIX, does not invent
a shell for an empty shebang, and does not concatenate a command string. Success
means the OS accepted the handoff, not that a window appeared.

**Ctrl+T** / **Ctrl+W** open and close tabs; a middle click on a tab closes it
too. **Ctrl+Up** opens the folder or archive under the cursor in a new tab.
**Ctrl+U** swaps panes.
**Ctrl+=** (`Ctrl+Equal`) opens the active pane's folder in the inactive pane
without changing focus. **Ctrl+Left** / **Ctrl+Right** open the directory under
the cursor in the other pane, or the current folder when the cursor is on a file. **Alt+F1** / **Alt+F2** open the locations / drive
menu for the left / right pane. Each tab keeps the sort order you choose as you navigate between
folders. **Ctrl+R** refreshes the active pane and keeps its sort order, cursor and marks.
Changes made by other programs appear on their own. On Windows drives inside WSL
(`/mnt/c`) that can take a few seconds, because Quickthorn has to look for them there.
**Ctrl+D** opens your favorites (Total Commander's directory hotlist), and
nothing else. Press **Ctrl+D** again for recent folders, and once more for open
tabs. Typing searches your favorites first, then other folders and saved
servers; you can also enter a folder path. On a saved favorite, **F2** renames it and
**Delete** (with the search caret at the end) removes it after asking; the
row's **More folder actions** menu has Edit, Rename and Remove too. **Manage
favorites** replaces the picker while it is open and brings it back on Close;
less common settings (kind, target type, view preset) sit under **Advanced**.
**Alt+Down** is per-pane history. **Ctrl+H** toggles hidden files.

On desktop, opening a folder shows **Reading folder…** with the number of entries
read, then reveals the complete sorted list with folders first. You can navigate
away or choose **Cancel** while reading. A cancelled or failed read keeps any
partial results with an explicit stopped or error message. Refreshing a folder
that has already finished loading keeps its existing rows visible while reading
the replacement list.

On desktop, a plain row click places the cursor without changing selection;
clicking in the inactive pane activates that pane first. **Ctrl+click** toggles
that row, **Shift+click** replaces the selection with the inclusive range from
the cursor anchor, and **Ctrl+Shift+click** adds that range. **Shift+Up / Down /
Home / End / PageUp / PageDown** extend the same anchored range from the
keyboard; as in Total Commander, the range is added to marks you already made
with **Insert** or **Space** instead of replacing them. **Esc** in a file list
first closes an empty quick filter bar, then clears a Type-to-Jump prefix or
the quick filter, and otherwise clears the selection. A double-click runs the same `file.activate` as Enter, with the clicked row's
identity so core can refuse a stale listing. Tab labels
are native controls: click a background label to activate its opaque tab, or use
its separately named close button to close it without activating it first.

Right-click a file row to open its command menu; Quickthorn first makes that exact row
the cursor, so actions such as View and Rename target what you clicked. With a
file list focused, **Shift+F10** or the **Menu** key opens the same menu for the
current cursor. On Windows, choose **Windows Explorer Menu…** inside either the
row or folder menu — or press **Shift+Right-click** or **Ctrl+Shift+F10** — to
open the native Windows Explorer shell menu (TortoiseGit, TortoiseSVN, 7-Zip,
etc.) in an isolated helper process. Prefer Explorer on plain right-click (like
Total Commander)? Set **Settings → General → Right-click menu** (`ui.context_menu`)
to **Windows Explorer menu** — plain right-click then opens Explorer with quick
Quickthorn actions at the top (falling back to Quickthorn's menu for archive/remote items),
while **Shift+Right-click** and **Ctrl+Shift+F10** open Quickthorn's menu. Labels and shortcut hints come from the
live command registry, so a binding changed in Settings appears the next time
the menu opens. Use Arrow keys, **Home**, **End**, **Enter** / **Space**, and
**Escape**; keyboard dismissal returns focus to the originating file list.

Coming from Total Commander? **Settings → Total Commander** has a switch for each
default that differs, and **Turn all on** sets them together. With **Mark files
with the right mouse button** (`ui.right_click_selects`), a right-click marks or
unmarks the file, dragging with the right button does the same to every row you
pass, and holding the button for half a second opens the Windows Explorer menu
(Quickthorn's own menu on macOS and Linux). **Shift+Right-click** opens Quickthorn's
menu. The other switches use Total Commander's shortcuts, send typed letters to
the command line, keep marks on **Esc** and empty clicks, ask before drag and drop,
select the extension when renaming, open a new file in the editor, show sizes in
bytes and put folder names in brackets.

Click blank space in a pane — below the last row, or anywhere in an empty
folder — to make that pane active and clear its marks. The cursor stays where it
was. To open the **folder menu**, click **⋯** beside Refresh in either pane.
You can also right-click the current folder in the path, the pane's bottom
status bar, or blank space below the rows. Use this menu to paste, create a
folder or file, add a favorite, refresh, sort or inspect the current folder.
Opening it does not change your marks, and none of its actions
use the marked files. If the pane shows another folder or tab by the time you
choose an action, Quickthorn refuses and asks you to open the menu again. An action
that cannot run right now (for example Paste while another clipboard action is
still finishing) is shown disabled with the reason.

### Toolbar (desktop)

A single toolbar runs along the top of the window, above both panes. It carries
back, forward and up, then Files, Locations, Favorites, Quick view, Find files, Tools and
Settings at the right end. Favorites is a split button: the star and word open
the same saved-folders picker as Ctrl+D; the adjacent chevron opens the compact
Favorites menu. New folder lives on F7 in the shortcut bar.

Open **Files** to create files, folders and links, pack or unpack archives,
test an archive, copy, move, rename or delete items, compare files, change
attributes or view properties. Pack uses the marked items or the cursor row
and proposes the other pane as the destination.

**It acts on the pane you are in.** The toolbar is one global strip over two
panes, so every button resolves the active pane at the moment you click it —
Favorites with the right pane focused opens its picker for the right pane.
Nothing is decided when the button is drawn.

**Settings, Keyboard Help and theme choices live in the toolbar's Settings control**,
and **Find files** is a toolbar button. That matters if you hide the bottom
shortcut bar: those stay reachable, because they are not in the bar you
hid. The Settings popover lists the themes in your current style and includes
**System**. Choose **More appearance settings** to switch styles or pick an accent
color. `Ctrl+,` opens Settings directly.
Cycle Theme remains available from the command palette; it is no longer a row
in this menu. Every toolbar action is an existing command taking its existing
route, so the keyboard shortcut for each one is unchanged.

### Favorites & folders (desktop)

Open with **Ctrl+D**, the toolbar's **Favorites** button or a pane's star-and-chevron.
The pane entrance captures that pane even when
the other one is active. A filled star means the current folder is saved and
shows its favorite label when space permits. The label truncates at 12rem and
hides below a 30rem pane width; the accessible name still gives the saved label.
Click, Enter and Space always open the picker in either state: the star is not
a save/remove toggle. **Add current folder** is
the separate save action. **Add to Favorites** in the folder context menu saves
the captured folder without changing file marks.

The list opens with your saved favorites only, in saved order: favorites without
a group first, then each group under its own heading with a count. Each favorite
is one line; the full path, both folders of a pair, and any problem appear below
the list for the highlighted one. Long paths are shortened from the front.

The buttons above the list are the views: **Favorites**, **Recent** and **Open
tabs**, then **Project** for an active or invalid project and **Suggested** when
suggestions are on and there are learned folders. Press the picker's own
shortcut again (Ctrl+D unless you changed it) to go to the next view, so Ctrl+D
twice always means recent folders. The text you typed is kept. The footer names
the next view.

While the search is empty, **Left** folds the group you are in and **Right** or
**Enter** unfolds a folded one; clicking a heading does the same. **Fold all** and **Unfold all** work on
every group. The highlight skips open headings and stops on folded ones, and
**Ctrl+Up/Down** jump to the previous or next group. Folded groups are
remembered on this machine, also after a restart, and are never part of your
favorites, their import or their export. Quickthorn never folds a group by itself.
**Open … as tabs**, on a group's heading and in the result menu of its
favorites, opens the whole group.

Start typing to filter the list; the best match is highlighted as you type.
**Up/Down** and **PageUp/PageDown** move through the results and the list scrolls
with the highlight. **Home/End** jump to the first or last result while the
search is empty; with text typed they move the caret, and **Ctrl+Home/End**
jump. These keys and typing also work when a button in the picker has focus.
**Esc** clears the typed text first; a second Esc closes the picker.

The toolbar chevron opens the **Favorites menu** for the active pane captured
when it opens. **Favorites quick menu** (`hotlist.quick_menu`) also opens it
from Commands; it has no default chord, and Ctrl+D still opens the full picker.
The menu shows up to 12 distinct favorites in saved order: Ungrouped first,
then groups in saved group order. A separate [Project section](#project-places)
appears when available. Recent and suggested folders are not in this menu; they
have their own views in the full picker. Usage does not reorder favorites.
**More…** opens the full picker for the same pane, with **Favorites** and an
empty query. An empty store shows **No favorites yet** and More; an unavailable store
shows its diagnostic without claiming that there are no saved favorites.

Use **Up/Down**, **Home/End**, **Enter/Space**, or click a menu row to open it.
Digits **1–9** open assigned Quick key slots, even when that favorite falls
outside the 12 visible rows. Letters only move focus to the next matching label.
The picker's New tab / Other pane actions also work here. **Escape** returns
focus to the entrance; **Tab** closes and continues the focus order. An outside
press closes without clicking through. Menu keys do not run workspace commands.

In the full picker, type a name, alias, group or part of a path. Letters typed
in order with gaps also match: `prjqck` finds `Projects\quickthorn`. Such loose
matches always appear after exact, prefix and substring matches, and those
whose letters start words come first. Typing in **Favorites** also searches
inside folded groups. Matching folders that are not favorites follow under **Not
in favorites**: project places, learned and recent folders, open tabs, and
saved SFTP and SMB servers by nickname, host or share. When your favorites match
only loosely and one of those folders matches directly, that folder is
highlighted first. Servers are labelled
**SFTP connection** or **SMB connection** (on the desktop, with **· connected**
when the server is already connected) and connect only when you open them.
Servers do not appear in the other views, the quick menu or destination
search. Arrow keys choose a result; its full path
appears below the list. **Enter**, a row click or **Open** opens in the captured
pane. **Ctrl+Enter** opens a new tab, and **Alt+Enter** opens in the other pane
while preserving source focus and marks. The Open menu also offers a new tab
in the other pane, Copy path and explicit switching to an existing tab.
An Open tabs result switches to the exact named tab. These dialog keys stay
inside the picker; your live Ctrl+D binding appears in its footer.

The same result menu offers **Copy selection here** and **Move selection here**
(default **F5** / **F6** while the picker owns input). These use the chosen files
from the pane that opened the picker, even if that pane is inactive. Choosing
an action records that set and opens the ordinary transfer confirmation; it
does not navigate either pane or start a job. Cancel returns to the same picker
query and selected result. Confirm closes both dialogs and focuses the invoking
pane. The menu and its live shortcut hints remain usable after rebinding; outside
the picker, F5/F6 keep their ordinary Copy/Move meaning. The TUI picker uses the
same core favorites and actions, with no separate store or ranking.

Paste a full native folder path, `~/…`, `./…` or `../…`; relative paths use
the invoking folder. **Tab** accepts an offered local folder completion and
otherwise moves focus. Remote addresses connect only on explicit Open.
Missing folders and stale captured tabs show a refusal and retain your query.
**Escape**, Close or an outside click dismisses the picker; an outside click
does not activate a file behind it.

#### Favorites import and export

In **Favorites & folders**, open **Manage favorites → Import…**. Choose a
source, enter its full native file path or **Use selected file**, then choose
**Preview import**. **Complete parent folder** offers local parent folders; it
does not choose or read the source for you. The preview shows New, Already saved,
Duplicate in source, Unsupported, Needs saved connection, Ambiguous connection,
Unresolved variables, Skipped command and Over limit statuses. Only available
rows have checkboxes. Review all pages; choices survive paging and filtering.
**Import selected** adds the chosen rows in source order as one transaction.
Preview and apply do not check whether target folders exist, list them or connect
to remote servers.

| Source | What to choose and what carries over |
| --- | --- |
| Total Commander | The INI containing `[DirMenu]`, usually `wincmd.ini`; see [Bring your directory hotlist](tc-migration.md#bring-your-directory-hotlist) for submenus, variables, accelerators, numbering, strict encodings and skipped commands. Redirected files must be selected directly. |
| Double Commander | UTF-8 XML containing `DirectoryHotList/HotDir`: normally `doublecmd.xml` in 1.1, or `localconfig.xml` in 1.2. `Name` and `Path` are required; `Target` supplies a pair's second side. Menu/accelerator rules match TC. `cm_` commands are skipped and sort attributes are dropped with a note. DTDs and external entities are refused. |
| Explorer Quick Access | Windows only; no source file. The explicit preview reads filesystem folders from Quick Access. Windows exposes no documented pinned/frequent distinction, so every row says pin state is unknown and starts unchecked. Select only folders you want; nothing imports without a selection. |
| GTK bookmarks | A UTF-8 bookmarks file, normally `$XDG_CONFIG_HOME/gtk-3.0/bookmarks` (also GTK 4), with legacy `~/.gtk-bookmarks` as another explicitly selectable source. Each line contains a URI and optional label. `file://` paths decode percent escapes once; `sftp://` and `smb://` need saved connections. Virtual and other schemes are unsupported. |
| Quickthorn portable favorites | A separately exported `quickthorn-favorites` version 1 TOML document. It preserves order, groups, aliases, quick-key slots, pairs, view presets, Dynamic targets and safe repair information. The current personal `hotlist.toml` store is not this sharing format. |

Finder sidebar import is unsupported: its `.sfl2`/`.sfl3` archive is undocumented
and the `LSSharedFileList` API is deprecated. Windows UNC imports are also
unsupported, including with a matching saved SMB connection; local UNC routing
needs a separate VFS change. Non-Windows UNC classification uses saved SMB
matching, without claiming native Linux/macOS acceptance of this change.

Remote matching requires exactly one existing saved connection with the same
protocol, host (ASCII case-insensitive), effective port, exact username and exact
SMB share. Nicknames do not select a match. An absolute SFTP path must fit the
saved remote root. No match or multiple matches leaves the candidate unavailable;
resolve the saved connections and preview again. Import never creates a
connection, asks for credentials or connects. URI percent syntax stays separate
from native `%NAME%` variables, even for TC/DC URI targets.

File sources select available New rows by default; Explorer selects none.
Already-saved and duplicate targets are reported without overwriting or merging
records. CLI `--select` chooses explicit candidate IDs, `--select-all` chooses
every available candidate and `--exclude` removes IDs last. Digest and favorites/
connections revisions bind a preview to its inputs. If the source or collection
changes, review a fresh preview and confirm again; stale choices cannot silently
apply to different data. **Undo import** reverts the whole batch only in the same
running workspace and refuses after an intervening favorites edit. One-shot CLI
Undo receipts do not survive process exit; Ctrl+Z remains file-job Undo.

Choose **Manage favorites → Export…**, a format and destination, then
**Export favorites**. An existing file needs **Replace file** confirmation;
**Keep existing file** leaves it alone. Favorites stores and their backups are
forbidden destinations. Writes are atomic. **Quickthorn portable favorites** is the
sharing format above: machine-local favorite, group and connection IDs,
revisions, usage history and keymap bindings are omitted. **GTK bookmarks** writes
only representable literal single-folder targets; groups, aliases, quick keys,
pairs, Dynamic and unresolved targets cannot all carry over. The result's
**Not included** section gives the actual dropped counts; pairs and Dynamic
targets are skipped rather than flattened or resolved. View presets have no
GTK representation. Export includes paths, hostnames and connection usernames,
but no credentials. Credential-bearing legacy rows are redacted into repair
entries in portable output or omitted from GTK, rather than sharing their secrets.
Review the file before sharing if folder or server names are private.

The terminal has no import/export wizard. Use [the CLI](running-quickthorn.md#favorites-import-and-export)
against the same favorites path (`--store` there, `QUICKTHORN_HOTLIST_FILE` in TUI),
then **Ctrl+R** in **Manage Favorites**. Native acceptance for this change covers
Windows 10 build 19045 desktop and TUI. Foreign Linux DC/GTK writer fixtures
verify input bytes, not Linux Quickthorn execution. Linux/macOS Quickthorn, Windows 11 and
release performance are not verified by that evidence.

#### Dynamic favorites

In **Manage favorites**, choose **Dynamic** as the target type to save a
template such as `{documents}/Reports/{yyyy}/{mm}`. Quickthorn works out its folder
when you open it. **Folder** targets and **Add current folder** always save a
literal path: braces, `%`, `$` and `@` in those paths keep their ordinary meaning.
Either side of a pair can be dynamic, and a favorite's shortcuts use the same
resolution as opening it from the picker.

| Token | Meaning and placement |
| --- | --- |
| `{yyyy}` | Four-digit local year, such as `2040` |
| `{mm}`, `{dd}` | Zero-padded month `01`–`12` and day `01`–`31` |
| `{yyyy-mm}`, `{yyyy-mm-dd}` | Local year-month or full date, with hyphens |
| `{home}` | Profile/home folder; whole first segment |
| `{desktop}`, `{documents}`, `{downloads}` | Configured user folder; whole first segment |
| `{env:NAME}` | Environment variable; may also appear within a segment |
| `{repo}` | Nearest repository containing the invoking folder; whole first segment |
| `{newest:PATTERN}` | Newest matching child folder; whole last segment |

Names are lowercase and case-sensitive: `{YYYY}` is an error and suggests
`{yyyy}`. Use at most one base token (`home`, `desktop`, `documents`, `downloads`
or `repo`) and one newest token. Date and environment tokens can occur inside
other segments. A local template starts with a base token, an environment token,
or an absolute path for that platform; relative templates and `.`/`..` segments
are invalid. Prefer `/` separators; Windows also accepts `\`. Use `{{` and `}}`
for literal braces: `{home}/{{archive}}/{yyyy}` names `{archive}` under home,
then the year folder. Templates do not expand `@alias`; alias paths can refer
to a dynamic favorite and append their own literal sub-path.

**Date and user folders.** All date tokens in one resolution use one snapshot
of the local date and time zone on the machine running Quickthorn's core, including
for remote favorites. Crossing midnight cannot mix dates. An unavailable local
date is an error, with no UTC fallback.

| Platform | User-folder lookup |
| --- | --- |
| Windows | Shell known folders, including redirected Profile, Desktop, Documents and Downloads; lookup does not check existence |
| Linux | Absolute `$HOME`; Desktop/Documents/Downloads use `$XDG_CONFIG_HOME/user-dirs.dirs` (default `$HOME/.config/user-dirs.dirs`), with the corresponding home subfolder as fallback |
| macOS | Absolute `$HOME` and its fixed `Desktop`, `Documents` and `Downloads` subfolders |

Linux reads at most 64 KiB of user-directory configuration and accepts quoted
absolute paths or `$HOME` prefixes; missing, malformed or oversized configuration
falls back to the home subfolder. No shell runs. Lookup never lists, verifies or
creates the target folders. An unavailable home/known folder is an error; a
Windows redirected UNC folder that the local path parser cannot represent is
reported as an unsupported resolved path.

**Environment input.** Stored templates use `{env:NAME}` on every platform.
In explicit Dynamic editor/CLI input, Windows `%NAME%` and POSIX `$NAME` or
`${NAME}` convert to that form by default. Review the canonical target before
Save; choose **Keep native forms literal** to keep `%NAME%` or `$NAME` as text.
Brace escaping still applies: a literal `${NAME}` is written `${{NAME}}`.
Loaded canonical templates are never converted again. Windows variable names
follow native case-insensitive rules; POSIX names are case-sensitive. Undefined
variables warn but do not block saving valid syntax; opening fails if a variable
is undefined or empty. Values retain native OS characters. There is no shell,
command execution or recursive variable expansion.

**Preview and opening.** Dynamic rows show a **Dynamic** marker and their
canonical template. Opening/searching/filtering/paging the picker and its initial
automatic highlight do no resolution. An explicit selection previews date,
environment and known-folder templates without listing or probing target folders
(platform configuration lookup is allowed). For `{newest:…}` or `{repo}`, use
**Show target** (default **F9** inside the picker) or explicitly open the favorite.
The effective key appears in Keyboard Help and follows rebinding/unbinding;
there is no new global shortcut. Pair previews identify the saved left/right side.
The editor also offers Show target for these templates. In the terminal manager,
**Ctrl+T** switches Folder/Dynamic, **Ctrl+P** edits the target and **Ctrl+L**
switches Convert/Literal while editing it. **Copy template** becomes
**Copy path** when a resolved path is displayed.

If fresh resolution differs from the displayed destination, Quickthorn shows the new
target and keeps the picker open; review it and activate again. Errors preserve
the query, selection and panes. Moving selection, closing or cancelling pending
work retires that request, so a late reply cannot open a folder or replace newer
detail. Slow/stalled work remains cancellable; elapsed time alone does not fail
it. Successful navigation records the concrete folder in recents and keeps the
favorite dynamic. Destination and Find fields receive concrete paths; file-system
aliases need explicit Show target before their guarded commit.

**Newest and repository rules.** `{newest:release-*}` lists its parent once,
without recursion or a metadata request for each child. Only folders whose whole
names match the quick filter's case-insensitive `*`/`?` rules qualify. Dot-prefixed
and provider-hidden entries are skipped unless the pattern starts with `.`.
Latest modification time wins; ties use the greatest name in Unicode code-point
order (non-Unicode names retain native ordering). Missing modification times are
skipped and counted. More than 100,000
parent entries refuses the request; no matching folder reports no-match.
`{repo}` checks the captured invoking folder and its logical parents for an exact
`.git` file or folder, stopping at the first match, provider root or 64 probes.
It never reads `.git`, canonicalizes paths or runs Git. Both tokens are local-only;
repo refuses saved remote, archive and virtual routes, and needs a current folder.
Provider permission/I/O errors remain errors rather than becoming no-match.

**Limits and errors.** A template allows 4,096 UTF-8 bytes and 32 tokens, within
the existing 64 KiB per-target limit. Environment names allow 1–128 UTF-8 bytes,
excluding `=`, braces, separators and controls; newest patterns allow 1–255 UTF-8
bytes, excluding braces and separators. Environment values allow 32,767 native
bytes and resolved paths 32,768 native bytes (Unix bytes or Windows UTF-16 storage
bytes). Results must be absolute and reject substituted `.`/`..`, unsupported
forms and invalid components. Nothing is truncated. Syntax errors identify a
UTF-8 byte offset, with a record ID for invalid stored templates; the editor marks
the entered text. Repair an invalid store and reload: the last valid collection
stays visible, but writes remain disabled until reload succeeds.

**Missing folders.** Resolution creates nothing. A missing target reports its
full destination, nearest existing ancestor (within eight upward probes), ordered
missing segments and whether creation is allowed. **Create folder…** is offered
only for at most eight missing literal/date segments of a local template. Missing
known-folder/environment/repository bases, environment-supplied suffixes,
newest results and remote targets cannot be created this way. The New folder
prompt shows the complete plan; Cancel creates nothing. Confirmation belongs to
that captured favorite, destination and pane, and cannot be carried by a shortcut.
Quickthorn creates one segment at a time as ordinary New folder jobs, starting each
after the previous succeeds. It opens the captured destination only after all
succeed and the capture is still current. Failure, cancellation or a stale pane
stops the chain and reports created segments; it does not silently roll them back.
Queue/Undo follow the provider's ordinary support: on Linux and on local
Windows NTFS volumes these New folder jobs can be undone; elsewhere Undo may be
unavailable, and successful creation does not promise it.

**Saved remote targets.** Choose a saved connection and a Dynamic target relative
to its configured root/share, for example `var/log/{yyyy-mm-dd}`. Only date tokens,
literals and escaped braces are supported; home, environment, repo and newest
tokens are rejected. Canonical text uses `/`, without a leading/trailing slash,
empty interior component, backslash, `.`/`..`, URI, drive or UNC prefix; empty text
means the connection root. Explicit editor/CLI input strips one leading `/` and
shows the result; loaded canonical data rejects it. Remote date preview/pick does
not connect. Opening uses the normal saved-connection and recovery flow. Remote
newest and missing-folder creation are unavailable.

**Storage and rollback.** Any dynamic target, including a pair side, requires
favorites schema **v4**. Removing the last one publishes the lowest version the
remaining content needs: v3 for pairs/presets, otherwise v2. Before raising an
existing vN file, Quickthorn preserves `hotlist.toml.vN.bak`; an existing regular backup
is kept, and backup failure aborts the save. A new store needs no backup. Resolved
paths, preview facts and environment values are never saved. Older readers refuse
unsupported versions without rewriting or substituting an empty store. To return
to an older build, remove unsupported content in the current build first, or close
Quickthorn, preserve the current file separately and restore a supported backup (losing
later edits). Changing just the version number is invalid. See the checked
[store example](../crates/quickthorn-core/hotlist.toml.example) and
[CLI loop](running-quickthorn.md#dynamic-favorite-cli-loop).

#### Alias paths

Give a single-folder favorite a personal **Alias** in Manage favorites, then type
`@proj` or `@proj/src` in Favorites & folders. The picker shows **Open path**
with the favorite label and resolved destination before you open it. Alias lookup
uses an exact Unicode lowercase comparison: `@PROJ` matches `proj`, but `@pro`
and a matching saved label do not select it. Unknown aliases show suggestions
and keep your text. Ordinary paths and searches keep their existing meaning;
there is no new editable breadcrumb path bar.

An alias is 1–64 UTF-8 bytes, with no whitespace, control characters, `/` or
`\`; it cannot start with `@` or equal `.` or `..`. Older invalid aliases still
load and appear in search, flagged as unusable with `@` until edited. An alias
is separate from the saved label, Quick key slot and workspace Keyboard shortcut.
An alias for a pair cannot choose one folder. Explicit alias navigation does
not activate a favorite's view preset or open a pair.

`/` separates child folders everywhere; Windows also accepts `\`. Child names
keep their case and are literal: no wildcards, environment variables or `~`
expansion. Empty and `.` parts are ignored; `..` can return toward the alias
base but cannot climb above it. A trailing separator requests a directory.
Use `./@types` (`.\@types` on Windows) for a literal relative name beginning
with `@`. Opening a listing row named `@types` needs no escape.

Type `@` or an alias prefix for bounded alias suggestions; **Tab** accepts a
highlighted suggestion. After a separator, the picker can complete local child
folders while retaining the alias prefix and exact native filename identity.
It does not offer live remote child completion. Typing an alias never connects
or navigates; explicit Open can connect a saved remote through the usual flow.
All picker destination modes, including Switch to an existing matching tab,
are available. If the alias changes before Open, Quickthorn shows the current target
and waits for another deliberate action. An unrelated store edit does not block
an unchanged destination.

The terminal picker uses the same alias results and typed child identity.
Its scoped defaults are **Enter** (current), **Ctrl+Enter** (new tab),
**Alt+Enter** (other pane) and **Ctrl+Alt+Enter** (new tab in the other pane),
when the terminal reports those distinct key events. **Tab** accepts completion;
**Ctrl+I** retains completion too. Terminal protocols do not all distinguish
these physical chords. Printable Ctrl+Alt characters reported as text are
accepted without running workspace chords.

Aliases are special only in folder-entry fields, Find roots, transfer destinations
and supported CLI content-path arguments. Rename/new-file/new-folder names,
filters and Find patterns, viewer search, Commands/Help/Settings searches,
connection/config/store paths and dropped or pasted file lists stay literal.
Favorite target fields require concrete targets: aliases cannot be saved as
targets or chained through other aliases.

Native acceptance covers Linux desktop navigation, completion, stale retry,
Find and transfer effects, Windows existing-tab switching and actual Slovenian
and German AltGr entry in picker/transfer/Find fields. The packaged Linux PTY
loop covers terminal alias navigation, literal names and errors; Find and
transfer have App/core tests with a terminal test backend. This does not establish
macOS runtime, every physical terminal chord, or terminal layout/IME support.

Favorites survive restart and may share a label: two folders named `src` are
separate shortcuts. Saving the same target again says **Already saved**.
**Saved** appears after persistence, with **Edit** and **Undo**. **Manage
favorites** edits labels, exact targets, one-level groups, unique aliases and
Alt+1…9 quick keys. Quick keys identify favorites independently of filtering.
Move up/down or drag to reorder. Removing a shortcut or group never deletes
folders; group removal moves its shortcuts to Ungrouped. Unsaved edits require
Save, Discard changes or Keep editing. An external edit keeps your draft and
asks you to reload and compare before saving over the new revision.

**Quick key** and **Keyboard shortcut** are separate. A Quick key is a fixed
slot inside Favorites menus/pickers (desktop picker: Alt+1…9; terminal picker:
Ctrl+1…9). A Keyboard shortcut, such as **Alt+Shift+H → Quickthorn**, opens that saved
favorite in the active workspace pane. In Manage favorites, save the favorite
first, then choose **Add shortcut**, press one chord, review the preview and
choose **Confirm shortcut**. Escape cancels capture. The preview names desktop
and terminal displacements, a blocking shorter prefix, scoped-slot overlaps and
documented host interceptions. Shortcut writes take effect immediately in
`keymap.toml`, independently of Save/Cancel for the favorite draft.

Settings → Keymap offers **Change** and **Remove shortcut** on each favorite
binding; Remove shortcut resets that exact chord to its lower layer. **Unbind**
instead masks the chord. Removing a favorite leaves its chords bound: they fail
with a missing-favorite error instead of falling through or opening the picker.
Undo restores the same favorite ID and reconnects those chords. Open Favorites
to repair or reassign a target; a store failure is shown as unavailable rather
than missing. Keyboard Help and Keymap search include bound favorite labels and
their missing/unavailable state. See [CLI binding and recovery instructions](running-quickthorn.md#favorite-shortcuts).

The terminal quick menu uses the same core rows and slot assignments, with its
own menu presentation and saved-folder header marker. Meta chords cannot be
delivered with the current terminal startup configuration; Alt is not Meta.
No enhanced terminal input protocol is enabled.
macOS has no runtime verification. Linux host interception depends on the
desktop/window manager.

A remote favorite refers to a saved connection and a folder within it. For an
unsaved remote, Quickthorn asks you to **Save connection** first. If saving the
favorite then fails, retry that step without creating another connection.
Sign-in and host-key decisions use the existing connection dialog. Forgotten
connections and older unresolved routes stay visible for **Repair favorite…**.
An accepted connection can still have a later listing error in the pane.

Recent folders are bounded to 200 successful visits and are kept on this
device across restarts in `recent-folders.toml`, next to Quickthorn's other data
files. Only local folders on fixed drives are kept, following the same rules as
suggested folders: network and removable drives only when their **Include**
switches are on, and never folders matching **Excluded folders**. Remote and
archive folders stay in the list until Quickthorn closes. Several Quickthorn windows share
one list. **Clear recent folders** deletes the saved list and leaves favorites,
learned folders and tab history. Turning **Keep recent folders** off in
**Settings → General** (desktop) or with `quickthorn-cli settings set` deletes the
saved list and, when folder suggestions are on, the learned-folders file too;
favorites and tab history stay. Both name any file they could not delete. A
damaged file is moved aside to `recent-folders.corrupt.toml` and browsing
continues with an empty list; a file written by a newer Quickthorn is left alone and
not saved over. The desktop lists both under **Recent folders** in Config
diagnostics. An unreadable favorite store
keeps the last valid cache and disables writes until **Reload favorites** succeeds.
See [Favorites storage](favorites-store.md) for migration, limits and rollback.

On desktop, hold a file drag over the toolbar's **Favorites** control for
**600 ms**, then move onto an available favorite and release. This opens a
transfer confirmation for that directory. A Quickthorn drag requests Move when Shift
is held without Ctrl; Ctrl wins and requests Copy. An external drag always
requests Copy, including with Shift. The OS handoff never deletes sources;
Quickthorn performs the job only after confirmation. Unavailable remote favorites
show their reason and never connect automatically.

Dropping exactly one folder on the Favorites control offers **Save folder as
favorite?** instead. Review the offer and choose **Save** explicitly; Cancel
leaves the store unchanged. An existing target is revealed rather than duplicated, and
**Saved**, **Edit** and **Undo** appear after persistence. A remote folder uses
the ordinary Save connection flow when needed.
Windows physical drag is verified; macOS remains unverified.

The window's own titlebar, minimise, maximise and close remain the ones your
operating system draws. Quickthorn does not paint its own.

#### Suggested folders

Suggested folders learn from local folders you successfully open. They are
**off by default**: the measurement did not show that learned ranking beats
plain recency by the required margin. To try them, turn on **Suggest frequently
used folders** in **Settings → General → Navigation**, or set
`navigation.folder_suggestions` to `true`. Recent-folder recording
(`navigation.record_recent_folders`) must also stay on.

With suggestions enabled, the picker's **Suggested** view lists all learned
folders. They are not mixed into Favorites, but typing there finds them under
**Not in favorites**. Favorites keep their saved order and are never duplicated as
suggestions. Suggestions are never exported, imported or synced, and are never
stored with favorites.

For each of at most 500 folders, Quickthorn stores only its path, a fading visit count
and its last-visit UTC date. The count has a seven-day half-life. There are no
times of day, files or visit log in this store. Highlights, failed opens and
cancelled navigation do not count as visits.

The file is `folder-suggestions.toml` in Quickthorn's data folder:

| Platform | Default file |
| --- | --- |
| Windows | `%LOCALAPPDATA%\quickthorn\folder-suggestions.toml` |
| Linux | `$XDG_DATA_HOME/quickthorn/folder-suggestions.toml`, or `~/.local/share/quickthorn/folder-suggestions.toml` when unset |
| macOS | `~/Library/Application Support/quickthorn/folder-suggestions.toml` |

`QUICKTHORN_FOLDER_SUGGESTIONS_FILE` overrides the complete file path. Relative
overrides resolve from the process working directory.

Quickthorn never learns temporary folders, recycle bin or trash folders, its own data
folder, archive contents, remote or virtual locations, or folders whose volume
it cannot identify. Network volumes and removable drives are excluded by
default; **Include network folders** (`navigation.suggest_network_folders`) and
**Include removable drives** (`navigation.suggest_removable_folders`) allow
those filesystem folders. They do not enable remote connections or archives.

Add your own exclusions in the same Settings group, or in
`navigation.suggestion_exclusions`. A pattern excludes the matching folder
**and everything below it**, and purges existing learned matches. Use an
absolute path, a home path starting with `~`, or a pattern starting with `**`.
`/` works everywhere; Windows also accepts `\`. Comparisons ignore case on
Windows and macOS. The limit is 64 patterns, each at most 512 UTF-8 bytes.

| Pattern | Excludes |
| --- | --- |
| `~/Private` | Private in your home folder and all its children; `~` means your home folder |
| `~/work/client-*` | Folders whose names start with `client-` directly under `~/work`; `*` matches within one path segment |
| `~/work/client-?/private` | The private folder under a client name with one character after `client-`; `?` matches one character |
| `**/secrets` | Any folder named secrets, at any depth; `**` spans zero or more path segments |

For example, the settings file can contain
`suggestion_exclusions = ['~/Private', '**/secrets']` under `[navigation]`.

Open a Suggested row's action menu with the pointer, **Menu** key or
**Shift+F10**:

- **Forget suggestion** removes that learned folder and its entry in this session's recents.
  Opening it again can learn it again.
- **Never suggest this folder** forgets it and saves an exclusion for that
  folder and its children.
- **Add to favorites** saves an explicit favorite; learned ranking never moves it.

**Clear suggestions…** in Settings asks for confirmation and clears every
learned folder, while leaving suggestions enabled so new visits can be learned. **Forget
Suggested Folder** (`folders.forget_suggestion`) and **Clear Folder Suggestions**
(`folders.clear_suggestions`) have no default shortcut. Find them in **Commands**
or **Keyboard Help** by name. **Shift+Delete** keeps its permanent-file-delete
meaning and never forgets a suggestion.

Turning suggestions off, or turning off recent-folder recording, deletes the
suggestions file, its corrupt backup and its temporary files. If deletion fails,
Quickthorn stops learning and reports the remaining paths; it retries deletion at the
next start. Turning suggestions back on starts empty. Turn them off **before
downgrading Quickthorn**: older versions leave the suggestions file unused on disk.

`QUICKTHORN_SUGGESTIONS_TRACE` is a separate, opt-in developer measurement trace. Set
it to a local JSONL file path before starting Quickthorn only if you want to record
eligible visits for measurement. **It contains folder paths: never commit or
share it.** It stops at 200,000 lines or 64 MiB. Unset the variable to stop
tracing and delete the trace yourself when finished; turning suggestions off
deletes the suggestions store, not this separate trace. See the
[CLI reference](running-quickthorn.md#durable-folder-suggestions).

### Favorite health and moved folders

Favorites show **recorded observations**, not a live availability check. A last
success means Quickthorn successfully listed that favorite on that local calendar day;
a last failure keeps its day and cause. Both can remain visible. The latest
outcome decides whether a prior failure still needs attention, including when
failure and recovery happen on the same day. No history means **not yet
recorded**, not broken. Opening, searching or filtering the picker, quick menu
or manager never probes the disk or network for these observations.

Only saved-favorite activations record health. Cancelled or superseded opens,
pick-only resolution, same-folder no-ops and **Open once** record nothing.
Successful opens normally record at most once per favorite per local day;
a success after a failure can update it again. Recording runs in the background,
so a just-completed open may appear before its observation does.

`favorites.record_health` defaults to `true`. Use
`quickthorn-cli settings set favorites.record_health false` to clear recorded health
and stop collecting it. Turning it back on starts with empty health. Folder
identity is independent: disabling health keeps identity and eligible future
identity captures. A failure to clear state is reported; the disabled setting
still prevents health recording after restart.

For a supported literal local folder, saving or successfully opening the favorite
records a machine-local identity. The saved **path remains authoritative**.
Identity is only a hint after you explicitly open that favorite and its path is
missing; Quickthorn never silently changes the path. Templates, pairs, Project places,
remote connections and virtual/archive folders do not acquire this local identity.

If Quickthorn finds the same folder at a new path, the picker offers **Moved to… —
update favorite?**. Nothing has changed yet. Review the candidate, then choose:

- **Update and open** saves the new target with the usual revision check and
  **Undo**, then opens it in the pane/tab mode you originally chose. Saved and
  opened are separate outcomes: a later listing can still fail or be superseded.
  Undo restores the saved target; it does not move the folder on disk.
- **Open once** rechecks and opens the candidate in that same mode, without
  saving its path or recording favorite health or identity.
- **Cancel** or **Escape** leaves the favorite and panes unchanged and keeps
  the picker query available for ordinary repair.

Both choices freshly verify identity. An offer expires after five minutes, a
new activation, a changed/removed target or failed candidate verification. If
only other metadata changed, Update reports a revision conflict; verified Open
once remains available until expiry. Trash, ambiguous matches, missing volumes
and timed-out or incomplete searches do not offer an unverified destination.
Without a usable identity, the normal missing-folder behavior remains.

Find **Relocate Moved Favorite Folder** (`hotlist.relocate`) in Commands or
Keyboard Help using *favorite*, *favorites*, *moved*, *renamed* or *relocate*.
It has no default shortcut. It becomes available only while this workspace
holds an unexpired offer; invoking it alone does not start a search.

| Platform / route | Identity support and limits |
| --- | --- |
| Windows local NTFS/ReFS | Requires file-ID lookup support and ordinary read access. Native NTFS rename/move, confirmation, Undo and Recycle Bin refusal were exercised. ReFS and removable/mounted-volume hardware were not exercised. |
| GNU/Linux local filesystem | Requires usable filesystem ID, inode and birth time, plus mount-ID support for lookup. Native ext4 rename/confirmation and CLI/terminal loops were exercised. Nearby search ascends at most three missing levels, searches at most three levels deep and examines at most 10,000 entries under a 500 ms result deadline. **Not found (limited coverage)** can mean the folder moved farther away; it does not prove deletion. |
| macOS local filesystem | Requires persistent object IDs, volume UUID and a reliable birth-time guard. The adapter and Apple-target compilation have checks; native APFS/macOS execution was explicitly skipped by user waiver, so runtime support remains unverified. |
| FAT/exFAT, network and remote/virtual routes | No supported relocation identity. Linux also refuses known network/cluster filesystems, FUSE and overlay. Saved connections may still record health through their ordinary activation. |
| Linux musl | Identity capture refuses with `no_reuse_guard`; GNU/Linux support must not be inferred for musl. |

Lookup stays on the volume reachable through the original path; it never scans
other drives. A changed removable-drive letter or missing mount may report
unavailable or volume mismatch: restore the original mount or repair the saved
path manually. Windows/macOS lookup has a two-second budget; a blocked OS call
cannot be interrupted, and late results are discarded. These limits do not make
ordinary navigation depend on successful identity recording.

Observations live beside the resolved favorites file in `<stem>-state.toml`
(normally `hotlist-state.toml`), separate from favorites metadata and its revision.
Keep this sidecar and its `.corrupt`, `.lock` and temporary siblings out of sync,
export, import and sharing. It contains local-day outcomes and private machine
identity keys, not a visit log or file contents. No raw identity keys appear in
picker/API observations. A missing sidecar starts empty; corruption is preserved
with a diagnostic, and a newer unsupported version is left untouched. Favorites
and navigation remain usable. See the [state format and recovery contract](favorite-state.md)
and [CLI loop](running-quickthorn.md#favorite-relocation-cli-loop).

### Favorite places: pairs, group tabs and view presets

A favorite can be more than one folder. Search for *pair*, *both panes*, *tabs*,
*favorites*, *bookmarks* or *hotlist* in the command palette or Keyboard Help to
find these actions. None has a default key: Ctrl+Z stays file Undo and Ctrl+D
stays the Favorites picker. Their buttons and menus show the live bindings if you add your own.

**Pairs.** A pair saves a **Left** folder and a **Right** folder. Left always
opens in the left pane and Right in the right pane, whichever pane you were in
when you opened it. The picker row shows both paths before anything runs.
**Add both panes as pair** (in the Favorites picker, or F7 in the terminal
picker) saves the two panes' folders as a pair. A pane showing a catalogue, or a
remote folder with no saved connection, has no folder to save, so the button is
disabled with the reason and nothing is saved.

- **Open** adds a new tab in each pane at that side's folder. Your existing tabs,
  cursors and marks are untouched. If a pane already has a tab at that folder,
  Quickthorn switches to it instead of adding another, so opening the same pair twice
  does not pile up tabs.
- **Open in current tabs** navigates both panes' active tabs instead, with Back
  history, and creates no tab.
- **Open swapped** sends the Left folder to the right pane and the Right folder
  to the left pane for this one activation. The stored pair is unchanged; use
  **Swap sides** in Manage favorites to change the stored order.
- If either local folder is missing, or the pane you started from has changed
  since you opened the picker, nothing changes in either pane and the picker stays
  open naming the failing side.
- A remote side is accepted into the normal connection flow: its tab opens at
  the saved folder and shows loading, sign-in or a host-key prompt, and the
  result reads *waiting for the connection*, not *opened*. If it fails, the tab
  stays at that folder in recovery; sign in again from the pane and the same tab
  reopens the folder. A pair or group opens one connection attempt per saved
  server, however many of its folders live there.

**Open group as tabs.** A group row has an **Open group as tabs** button that
names how many folders it will open and in which pane. The group's folders open
as tabs in the pane that opened the picker, in saved order, and the first one
becomes active. A folder already open in that pane is reused. A group opens at
most 16 tabs: with more, Quickthorn asks first and, on confirmation, opens the first
16 and reports how many were not opened. A missing or unreachable folder is
skipped and named, never left as an empty tab, and the rest still open. Pairs
inside a group are skipped and counted, because a pair needs both panes.

**View presets.** Each folder, and each side of a pair, can carry an arrival view
in Manage favorites: **Sort** and direction, **Filter text**, **Hidden files**
(show or hide) and **Cursor: Newest file** (the newest file by modified time;
folders do not count, and an empty folder keeps the first row). Every field
defaults to **Keep**, which leaves the setting alone. A preset applies once, when
you arrive through the favorite. It is not sticky: the next folder you open uses
its normal view, Back, Forward and typed paths never apply a preset, and a
restored session keeps only the sort and hidden-files choices it always saved. If
you click a favorite for the folder you are already in, its preset is applied
in place without a new history entry; a preset-less favorite does nothing.

**Undo open.** After a pair or group opens, the result message and the Commands
list offer **Undo open** (the terminal picker uses F8). It closes the tabs the
activation created, returns tabs it navigated through their own history, and
reactivates each pane's previous tab. It leaves alone, and says so, any tab you
have since navigated, and it keeps a pane's last tab. It does not touch your
favorites, files or marks in other tabs, and it is separate from **Ctrl+Z**. It
remembers only the most recent activation, and only until Quickthorn closes.

The desktop picker and **Manage favorites** show pairs, groups and presets.
In the terminal, the same actions use plain keys inside the picker and manager;
see the [key table](running-quickthorn.md#favorite-places-pairs-presets-group-tabs-and-undo-open).
Without dynamic targets, Quickthorn stores a favorites file as version 2 unless it
holds a pair or a preset; then it writes version 3 and keeps a copy of the earlier
file as `hotlist.toml.v2.bak`. An older Quickthorn cannot read version 3. To go back,
remove every pair and preset first, or restore that backup and lose later
edits; see [Favorites storage](favorites-store.md#pairs-and-view-presets-version-3).
[Dynamic favorites](#dynamic-favorites) require version 4 and its rollback rules.

### Project places

A repository can share folder shortcuts in `.quickthorn/places.toml`. After a
successful folder change, tab switch or session restore, Quickthorn looks for the
nearest such file in the current local folder and its ancestors. The nearest
file wins: nested projects do not merge, and an invalid inner file does not
fall back to an outer one. Discovery applies only to Local/System folders,
not network locations, SFTP, archives or virtual folders. It checks at most
32 folders and does not treat a filesystem or drive root as a project root.

Open the **Favorites & folders** picker with **Ctrl+D** and choose its
**Project** view, or press Ctrl+D until you reach it. It names the project root
folder; details show the full root path. Rows show the label, relative target
and group when present. Search matches these fields and the root folder name,
also while you type in Favorites, where a match listed under **Not in
favorites** has a Project badge. The **Project** view appears only for an active
or invalid project. The terminal picker uses the same project data and badges
these rows in its Project view too. The compact Favorites menu has its own
Project section of at most 12 rows; its More action opens the full Project
picker.

In the terminal picker, **F2** or the picker's own shortcut goes to the next
view, and **Ctrl+G** opens the group you are in as tabs. Folding uses the same
keys as the desktop, except that **Left** and **Right** choose the side of a
pair that has a dynamic folder. Use **Shift+F10** for
Project actions: **a** adds the selected place to favorites, **d** shows
diagnostics, and **s** shows the places file. **Escape** returns from diagnostics
or closes the action menu. These actions use the pane that opened the picker.

Project rows offer the four ordinary Open modes: current pane, new tab,
other pane and a new tab in the other pane. **Copy path** copies the resolved
path. **Add to favorites** saves an independent absolute logical target in
your personal store, initially using the project label. If that target is
already saved, Quickthorn reveals the existing favorite unchanged. A combined
favorite/project row keeps your favorite's identity, label, shortcuts and
activation behavior, with a Project badge. Project files supply no Quick keys,
key bindings or view presets.

Opening or searching the picker reads the session cache, not storage. A
pending discovery shows one quiet checking line; an invalid file shows a
warning with diagnostics while the other views remain usable. Use **Reload
Project Places** after editing the file to refresh both panes. A missing,
linked or stale target leaves the panes unchanged and keeps the picker and
query available with an error beside the row.

#### Authoring and sharing

Create `.quickthorn/places.toml` in the folder you want to use as the project root.
For example:

```toml
version = 1

[[place]]
label = "Project root"
target = "."

[[place]]
label = "Docs"
target = "docs"

[[place]]
label = "Release build"
target = "target/release"
group = "Build"
```

`version = 1` is required. Each `[[place]]` needs `label` and `target`;
`group` is optional. Zero entries are allowed. Validate the file before
sharing it:

```bash
quickthorn-cli project-places check .quickthorn/places.toml
```

Review the diff and commit `.quickthorn/places.toml` with Git to share it with the
team. Targets use the checkout's own root, so teammates do not need the same
absolute path. **Show Project Places File** navigates the pane that invoked
it to `.quickthorn` and focuses `places.toml`, including when the file is invalid.
From there, use the existing **F4** external editor. Quickthorn's project commands
never create, edit or delete the shared file; Add to favorites writes only
your personal favorites store.

The file must be UTF-8 TOML and obey these limits:

| Item | Limit |
| --- | --- |
| File | 64 KiB |
| Places / distinct groups | 100 / 16 |
| Label / group | 1–128 / 1–64 UTF-8 bytes; neither may be blank |
| Target | 1,024 UTF-8 bytes, at most 32 segments, each at most 255 bytes |

Unknown fields invalidate the entire file, including `name`, commands,
scripts, keys and views. Labels and groups reject control and bidirectional
formatting characters. Duplicate labels are allowed; duplicate targets are
invalid. Any error contributes zero places and at most 16 bounded diagnostics
of 256 bytes each, identifying the field and entry, and the line when known.

#### Target and safety rules

Use literal paths relative to the project root, with `/` between segments.
Only a whole target of `.` means the root. Do not use empty, `.` or `..`
segments, absolute paths, backslashes, colons, or a leading `~`, `@`, `$` or
`%`. Aliases, environment variables and templates are never expanded.
Targets also reject `<>"|?*`, controls, trailing spaces or dots in a segment,
and reserved device basenames (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`,
`LPT1`–`LPT9`, with or without an extension, in any case). The same rules
apply on every platform.

A valid target may name a folder that does not exist yet; it stays listed,
and opening it reports the missing folder without moving either pane.
Symbolic links and junctions below the project root are refused when opening
a place. The root may have been reached through a link you chose yourself.
Discovery refuses a linked `.quickthorn` directory or linked/special `places.toml`
file. Project places only navigate and cannot run commands; there is no
per-folder trust prompt.

#### Disabling project places

In Settings, search for `project`, `places` or `.quickthorn` to find the navigation
toggle. `navigation.project_places` defaults to `true`; turning it off takes
effect immediately, persists, clears the session cache, stops automatic
discovery and hides the Project section. Turning it back on discovers the
current folders again. Explicit CLI `project-places list` and `check` still
work on paths you name. See [CLI usage](running-quickthorn.md#project-places).

### Shortcut bar (desktop)

Along the bottom, eight actions with their live key caps: View, Edit, Copy,
Move, New folder, Delete, Terminal and Commands. The caps come from the keymap
you are actually running — rebind a command and the cap follows it, and a
command with no binding shows a button with no cap rather than a key that lies.
Delete shows `Delete` when that key is really bound to it, otherwise whatever
is.

Hide the bar from **Settings → General**; the preference persists across
restarts, and the rest of the window lays out as though the bar were never
there.

### Pane layout (desktop)

The visible separator between the panes can be dragged, but clamps the left pane
to **25–75%** so neither pane collapses. With the separator focused, **Left** and
**Right** resize it, **Home** and **End** choose the bounds, and **Enter** resets
to 50%. Quickthorn saves the final value when a pointer or keyboard resize completes
and restores it on restart before drawing the pane grid. If saving fails, the
live layout remains usable and the status area shows the actionable settings
error rather than claiming success.

These mouse, tab-control, and splitter interactions describe the desktop; the
TUI reuses Quickthorn's core selection, navigation, tab, and keymap behavior but does
not provide pointer chrome or a graphical splitter.

Terminal panes adapt columns to their own width: Name/Ext/Size/Modified at 56
cells or more, Name/Size at 40–55, and Name with directory suffixes below 40.
Cursor `>`, selection `*`, and pending cut `~` have independent marker cells.
Symlinks carry an `@ ` tag inside Name, including when terminal color is absent.
The active tab stays visible when the tab strip overflows; the footer reports
core selection totals and unknown sizes, item count, and capacity when space
permits. Missing capacity is labelled Unknown.

The terminal keymap binds **F12** to `ui.pane_details_open`, a read-only Pane
details view with the full directory, current cursor path/name and tab paths.
Rebinding or explicitly unbinding the chord takes priority; Reset restores
the terminal default. Commands and bottom hints show the live binding.
Use **Up/Down**, **PgUp/PgDn**, **Home/End** to inspect long details, and
**Escape** to close without changing pane state. This is terminal presentation,
not a file Properties command. **Ctrl+F**
edits the captured pane's live filter; **Enter** keeps the last applied filter,
while **Escape** clears it through core.

`QUICKTHORN_KEYMAP_FILE` replaces the complete user keymap TOML path in the terminal
and desktop; a missing file means no overrides. Relative paths use the process
working directory. The shared `[[binding]]` and `[[unbind]]` schema and an
environment example are in `apps/quickthorn-tui/.env.example`. A malformed or unreadable
file is reported with its path while browsing remains available; resetting all
overrides can repair a malformed document.

Each desktop pane also has Name, Ext, Size, and Modified sort buttons, typed
provider/breadcrumb controls, a Location strip, and a live quick-filter field.
Press **Ctrl+F** to focus the active pane's field, type to filter the displayed
window, then press **Enter** to focus the current result without opening it.
**Down** or **Up** moves the cursor one row on the first press and puts focus
in the list. **Escape** in the field or results clears the filter (an active
filename-jump prefix takes the first Escape). The
shown match/lifecycle count is exact for the currently displayed bounded
window, including a filtered empty result.

The **Ext** column shows the final filename extension; folders and dotfiles such
as `.bashrc` keep their full names in **Name**. Sorting by Ext uses the same order
as **Ctrl+F4**. Tooltips and accessible row labels retain the complete filename.

**Settings → Appearance → Rows, icons and more → Icon sets** lets you choose separate styles for
files and the main toolbar. On Windows, a new profile shows files with
**System**, the same icons as Explorer. On other systems files start with
**Outline**, and so does the toolbar everywhere. Upgrading never changes the
icons you already see. **Linea** uses minimal
line drawings and **Offset** adds depth with angled, layered edges. Both
include matching toolbar icons and show the letters PDF even in small file
rows. Choose either directly without importing a pack. **Prism** adds shaded
color, **Solid** uses monochrome silhouettes, and **System** uses your
computer's file associations and Quickthorn's original toolbar symbols. If Windows
has no icon for a type, Quickthorn uses one registered by an installed program, such
as Calibre for EPUB. The matching Outline icon shows while a system icon loads
or if there is none.
Use the sample to compare your choices. Select **Apply icons** to update both
panes and the toolbar, or **Cancel** to discard the preview. **Reset to
Outline** switches both to Outline when applied and keeps your imported pack.

- **Folder color** overrides all ordinary folders. Select **Use set color**
  to restore the chosen style.
- **Keep native application icons** is on by default. Supported local apps
  and shortcuts can show their own icons in the file list. Quickthorn skips this
  lookup on remote, network, archive and offline cloud entries. Turn it off
  to use the chosen set consistently. Ordinary file types come from names
  and entry kinds without reading file contents.
- File layouts share the same selection. Image thumbnails and link symbols
  take precedence. Tiles use scalable artwork instead of stretching small
  system bitmaps.
- **Import a file icon pack** accepts a local JSON file up to 32 KB.
  To create your own pack, edit a copy of [Linea](examples/linea-icons.json),
  [Offset](examples/offset-icons.json) or the [example pack](examples/line-icons.json).
  Each role maps to a single unfilled SVG path on a 64 by 64 canvas.
  Start with `M`, separate
  commands and coordinates with spaces, and use whole numbers from 0 to 64.
  Supported commands are `M L H V Q C Z`. Repeat the command for each
  segment. Each path is limited to 1,024 characters. SVG markup and
  external references are unsupported. Missing roles use Outline. Applying
  an import saves its geometry in your profile and replaces the previous
  pack. **Remove pack** followed by **Apply icons** deletes that copy.

Open **Settings → Appearance** and choose **Style** above the theme tiles.
**Standard** is the default. Switching styles keeps your current light or dark
choice, your shortcuts and the number of visible files. Changes appear immediately.
**Done** closes Settings.

| Standard | Modern | How Modern looks |
| --- | --- | --- |
| Daylight | Porcelain | Pale paper, cobalt tabs, alternating rows and a blue cursor outline |
| Dark | Carbon | Graphite, square tabs, fine row lines and an amber cursor bar |
| Night Quickthorn | Harbor | Rounded slate panes, inset paths and a pale cursor row |

**System** follows your device. A light device uses Daylight or Porcelain.
**When your device is dark** chooses between Dark and Night Quickthorn in
Standard, or Carbon and Harbor in Modern. If you used Soft before, your
settings now open in Modern.

**Accent color** marks the active pane, current file and keyboard focus.
The default is **Brass** in Standard and **Theme color** in Modern.
Choose **Teal**, **Green**, **Violet**, **Pink**, **Graphite** or **Custom color**
to override it. Use the picker or type a code such as `#2A9D8F`. Quickthorn
explains any adjustment it makes for readability and warns when the accent is
close to the selection or warning colors. Changing the accent leaves
selections, buttons and warnings alone.

Expand **Rows, icons and more** for icon sets, folder color, active row,
selected rows, hover and folder tree settings. In Modern, **Theme default**
uses the cursor shown in the table. You can also choose a thin outline,
a bar or an underline.

**Density** offers **Compact**, **Default**, and **Comfortable**, which set row
height to 22px, 27px, and 33px. Density and icon size apply live and persist
independently of each other.

**Icon size** offers Small (14px), Medium (16px,
default), and Large (20px). It applies live and persists independently of row
density; icons are clamped inside the row, so Large does not make Compact rows
taller. The same setting is available through
`quickthorn-cli settings set ui.icon_size large`.

**Date format** and **Time format** set how dates and times look in every list and
dialog. Choose Standard (`06 Sep 2026`), European, British, US or ISO, or **Custom**
to pick the order, the separator and a two- or four-digit year. A narrow Modified
column drops the time but keeps the full date in the format you chose. The terminal
app uses the same choice; its Standard is `2026-09-06`. Date pickers keep your
system's format.

### Folder tree

Use the folder tree to browse several branches of a drive, share or connection
while keeping your place in the file panes.

| Key | What it does |
|---|---|
| **Ctrl+Shift+F8** | Cycles the saved panel layout from **Off** (default) to **One tree for both panes**, then **A tree beside each pane**, then **Off**. A shared tree follows the active pane. A per-pane tree follows its own pane. |
| **Ctrl+F8** | Shows a tree in place of the active tab's file list. Press again to return to the same folder, cursor and selection. Quickthorn keeps Find results or Branch View open if either is already on that tab. |
| **Alt+F10** | Focuses the tree for the active pane. With the panel layout off, this opens a temporary tree unless the tab already shows its own tree. The temporary tree closes when you open a folder from it or return focus to a pane. |

On desktop, **Folder tree** under **Rows, icons and more** in **Settings →
Appearance** also changes the saved layout. Only the panel layout is saved across restarts. In the terminal, Quickthorn
draws panel trees when each file pane can keep at least 40 columns. At narrower
widths, use **Ctrl+F8**, or use **Alt+F10** to show the focused tree in place of
the active list until focus returns. Use the **Commands** palette if your
terminal intercepts a chord.

| Key in tree focus | What it does |
|---|---|
| **Up / Down**, **Home / End**, **PgUp / PgDn** | Move the tree cursor. Use Enter to open the highlighted folder. |
| **Right / Left** | Right expands a folder or moves to its first visible child. Left collapses a branch or moves to its parent. Collapse a loading branch to cancel its read. |
| **Enter / Shift+Enter** | In a tree panel or temporary tree, Enter opens in the followed pane and Shift+Enter opens in the other pane. In an in-pane tree, Enter opens in the other pane and Shift+Enter opens in this tab and restores its file list. |
| **Ctrl+R** | Reloads the highlighted folder's subfolders. |
| **Esc / Tab** | Returns to the file list from a tree panel. An active in-pane tree keeps keyboard focus, so Esc or Tab switches to the other pane. |

On desktop, click a chevron to expand or collapse a branch, or click a folder
name to open it. Quickthorn refuses file operations while the tree has focus. Open
the folder in a file pane to copy, rename or delete it.

The tree starts at the root of a Network or Remote Location that covers the
current folder, or at the root of the enclosing mount. On Windows, a local
tree starts at the drive. The Network browser lists connections. Open a shared
folder there to see its tree.

To reveal the pane's current folder, Quickthorn reads the root and any strict
ancestors it has yet to load. The current folder starts collapsed and reading
its subfolders waits for expansion, except when the current folder is the root
itself. Expanding or reloading a node reads one level of that folder, scanning
its entries to find subfolders. With every tree closed, Quickthorn does no tree work.

The tree has no OS watchers of its own. It updates from pane listings and
Quickthorn's completed file jobs. A change made outside Quickthorn can leave a branch stale
when no pane lists that folder. Select the affected folder in the tree and
press **Ctrl+R** to refresh it.

The tree keeps up to **10,000 subfolders per folder**. If you see **N more
subfolders**, use **Open in pane** on desktop or **Enter** in the terminal to
browse the full listing. Quickthorn keeps up to
**100,000 tree nodes per workspace** and may discard collapsed branches to stay
within that limit. It reloads them when you expand them again. A frontend reads
up to **256 visible rows** per request.

- **Windows:** junctions and directory symlinks appear when the provider
  reports them as directory links.
- **SFTP:** links appear when the server's listing identifies their targets as
  folders. If a connection drops, reconnect through the pane before reloading
  the tree.
- **Archives:** enter an archive in a pane first. The tree shows the opened
  archive on the path to the current folder, including nested archives.
- **OS-mounted shares:** tree reads use the same slow and stalled thresholds
  as file panes for shares marked as Network Locations.

In the terminal, **Commands** shows the tree marker legend. A leading `>`
marks the cursor and `*` marks the followed folder. `+` and `-` mark collapsed
and expanded branches, `?` means unread, and `.` means no subfolders. `~` means
streaming, `:` means slow, and `#` means stalled (press **Left** to cancel).
`!` means failed, `x` means unavailable, and `%count` gives the number of
omitted subfolders.

### Folder views and column sets

Open **Change view** beside the filter icon on either pane’s path bar. The
checkmark shows that tab’s current layout. Switching keeps the cursor
and marked files. Timeline and Grouped temporarily change the sort order.

| View | What you see |
| --- | --- |
| **Details** | One entry per row with separate columns for extension, size and date. |
| **Compact** | Multiple columns of filenames. Entries flow across each row. |
| **Tiles** | A larger file-type icon alongside the filename, size and last modified date. |
| **Thumbnails** | Picture previews with names underneath. **Ctrl+Shift+F1** opens this view or returns to Details. |
| **Timeline** | Folders first, then files grouped by when they were last modified, newest first. |
| **Grouped** | Folders first, then files grouped by file type, extension or size. Within each group, the newest files come first. |
| **Space usage** | A horizontal bar, percentage and size for each measured item. Choosing it on a local disk uses a covering scan or starts a [folder space scan](#folder-space-usage). |

**Timeline** uses local dates. Today and Yesterday take precedence over This
week and Last week. Weeks start on Monday. Remaining files fall under This
month, Last month or Older. Future dates and missing timestamps appear as
Future and Unknown date.

**Grouped** starts with **File type**. Choose **Extension** to collect matching
suffixes regardless of case, or **Size** to split files at 100 KB and 1 MB.
In folders with unusually many distinct suffixes, **Other extensions** collects
overflow so the pane stays responsive.

In either view, click a heading to fold or expand its rows. **Collapse all**
leaves just the headings and the parent entry. **Expand all** brings the
rows back. Each heading shows the item count and, for files, the combined
size after filtering. Arrow keys move between visible entries. Marked files
stay marked even when folded, so check the selection before a file operation.
Switching to an ordinary layout restores your previous sort. Choosing a sort
in either view opens Details with that sort.

**Settings → General → Choose folder views automatically** is off by default.
When on, folder names are matched without regard to case. Pictures, Photos,
Images and Screenshots use Thumbnails. Downloads uses Tiles and node_modules
uses Compact. Other names use Details. A manual choice takes priority until
you leave the folder. Automatic selection never starts a space scan.

With the switch off, ordinary views follow the tab between folders. Space
usage needs a covering scan. Moving outside it returns to Details. The
terminal keeps its list layout.

- **Moving:** In Compact, Down moves down the column, then to the top of the next one. Up retraces that path. Both stop at the outer ends. In Tiles and Thumbnails, Up and Down move one grid row. Left and Right move one entry in all three views.
  Shift with an arrow marks a range, as in the list. Page keys, Home and End
  work as usual.
- **Pictures:** PNG, JPEG, GIF, WebP, BMP, ICO and TIFF files in local folders
  are decoded in the background, only for the tiles you can see. Folders,
  other files, damaged or very large images, and files on network, archive or
  remote locations show their file-type icon instead. Leaving a folder stops
  its unfinished work.
- **Size and memory:** **Settings → General → Thumbnail size** (small 64,
  medium 128 or large 256 pixels) and **Thumbnail memory limit** (8 to 1024
  MB, default 64). Thumbnails are kept in memory only, never written to disk.

**Column sets** add one column to the list. Use the palette's **Choose Column
Set** to step a pane through them, or set the default for new panes under
**Settings → General → Default columns**:

| Set | Adds |
| --- | ---- |
| Standard | Nothing: Name, Ext, Size and Modified |
| Media | **Dimensions** of local images (and the capture date as a tooltip, when the file has one). Filled in shortly after the rows appear, for the rows you can see |
| Permissions | **Attributes**: `r` read-only, `h` hidden, `s` system, `x` executable, `l` link, `-` when not set. Taken from the listing, so it costs nothing. If the system can't say whether an entry is hidden, `h` stays `-` |
| Git | Nothing extra yet. The Git status column and branch appear in every set once Git status is on (`vcs.git`); choosing this set does not turn Git status on |

In the terminal the extra column is the last one in the row; in the CLI,
`query window <pane>` reports it as `columns` and the thumbnail states as
`thumbnails`, and `wait-enrichment <pane>` waits until the visible cells are
filled.

In a CLI workspace, use `exec view.details`, `exec view.compact`,
`exec view.tiles`, `exec view.thumbnails`, `exec view.timeline`, `exec view.grouped` or `exec view.space_usage`.
`query window left` reports `view_mode` for layouts other than Details.
In Timeline, the `timeline` array gives the group for each returned entry.
Both sectioned views report `sections.groups` for the whole filtered folder.
Use `exec view.grouped {"by":"extension"}` (or `file_type` or `size`), then
`exec view.fold {"group":".pdf","collapsed":true}` to fold one group by
its label. Omit `group` to affect all groups. Use `false` to expand.
Use `wait-usage` before reading the completed scan.

## Command Dock

The Command Dock shows the active pane’s folder below the desktop activity row.
Each tab keeps its own unfinished line while Quickthorn is open. Click the command field
or press **Ctrl+backtick** (`` Ctrl+` ``) to focus it. Typing in the file list
still drives filename quick search with the default settings.

### Try the command line on Windows

Open a local folder in either pane and click the command field at the bottom of
Quickthorn. The path beside the field shows where your command will run. These
examples work with both PowerShell and Command Prompt.

1. **List the folder.** Type `dir` and press **Enter**. Open **Output** to
   see the files and folders from that pane. Press **Esc** to close the drawer.
2. **Read a file with spaces in its name.** In a folder containing
   `sample notes.txt`, enter `type "sample notes.txt"`. **Output** shows the
   text inside the file. You can use any text file you already have. To make
   the example file yourself, press **Shift+F4** in the file list, name it
   `sample notes.txt`, select **Open in editor**, then create it. Type a
   line in the editor and save it before running the command.
3. **Insert a filename without typing it.** Click the file in the list,
   focus the command field, type `type` followed by a space, and press
   **Ctrl+Enter**. Quickthorn inserts the selected name with the quotes your shell
   needs. Press **Enter** to read it.
4. **Recall and edit a command.** Press **Alt+F8**, highlight the earlier
   `dir` command, and press **Enter** to put it back in the field. Change it
   to `dir *.txt` and press **Enter** again. The output lists the text files.
5. **Move the pane to another folder.** From a folder below the drive root,
   enter `cd ..`. The active pane moves up one level. Enter `cd -` to return
   to the folder you just left.

**Open a separate Command Prompt.** Click the pane you want, then click
**F9 Terminal** or press **F9**. A new window opens with its prompt in that
pane’s folder. With the Windows default (`cmd.exe`), type `cd` there and press
**Enter** to print its working directory. To use a different terminal for F9,
choose **Settings → Tools → External terminal**.

### Desktop shortcuts

| Key | Desktop Command Dock |
| --- | --- |
| **Enter** | Submit the line. |
| **Shift+Enter** | Send the line to the external terminal for interactive input. |
| **Ctrl+Enter** / **Ctrl+Shift+Enter** | Insert the cursor item’s name or full local path at the caret. |
| **Ctrl+E** | Focus the dock and recall the previous command. |
| **Up** / **Down** or **Ctrl+E** / **Ctrl+X** in the input | Walk backward or forward through history. Going past the newest entry restores your draft. **Ctrl+X** in the pane cuts files. |
| **Alt+F8** | Open command history. Use the arrow keys to highlight a line and **Enter** to put it in the field. Press **Enter** again to run it. |
| **Tab** in the input | On a blank line, move to the next control. On a partial line, complete from history for the first word or from the active pane’s listing for an argument. Press again to cycle suggestions. |
| **Esc** | Close suggestions or **Output** first. With those closed, return to the pane and keep the draft. |

Insert commands quote names and paths for the selected shell. For the pane
folder itself, choose **Insert Folder Path in Command Dock** from **Commands**.
With the `vanilla-tc` preset, **Ctrl+P** inserts the folder. The default
preset uses **Ctrl+P** for **Commands**, and typing `>` first in an empty
dock opens **Commands** with whatever you type after it as the search.
Full paths require a local folder and a real item under the cursor. In remote
and archive panes you can still insert a name.

### What Enter does

- **Go to folder** appears for a standalone `cd <path>`, `cd ..`, `cd -` or a
  drive token such as `X:`. Relative paths start from the pane folder, `cd -`
  goes back in tab history, and a drive token opens the drive root. `cd`
  works in remote and archive panes too. If the target is missing, the pane
  stays where it is.
- A blank line does nothing. A bare folder name or a compound line such as
  `cd src && git status` is shell text.
- For shell text the dock shows the shell name. **No local shell** means the
  pane has no local OS folder, so use a local Location to run the line.
  If the chip says **Shell unavailable**, check the shell setting and environment.

Quickthorn asks for confirmation when a shell line matches a fixed list of patterns,
including recursive deletes, format commands and `git reset --hard`. The warning
shows the matched pattern and the full command, including its target. The dock
shows **Enter to confirm** or **Shift+Enter to confirm**.
Repeat the same shortcut to proceed. Editing the line or leaving the dock
cancels confirmation.
The prompt is a usability aid that only checks those patterns. Review commands
before running them. Shell commands run outside Quickthorn Undo.

### Output and interactive commands

Each captured run gets a fresh non-interactive shell with standard input closed.
It keeps the folder where you submitted it, even if you keep browsing. When the
run ends, Quickthorn refreshes the originating tab if it still shows that folder.

The desktop **Output** drawer shows the run folder, exit status, standard output
and standard error. Use **Run** to switch between retained runs, **Copy** to copy
the displayed output, and **Stop** to end a running shell and its child
processes. While you are in the dock, a failed run opens the drawer with its
exit code, even when it printed nothing. If you have returned to browsing
files, **Output** shows the result and opens the run when you choose it. A
successful run with no output shows a brief status in the dock. New lines
stay in view until you scroll back to read earlier output.

Quickthorn keeps up to **5 runs** per workspace. If all five are running, wait for
one to finish or use **Stop** before starting another. Each run keeps its newest
**1,000 lines** up to **64 KiB**. The drawer shows **Earlier output was dropped**
when that limit is reached. Closing Quickthorn ends capture. Running processes can
outlive Quickthorn, including GUI programs launched from the dock.

Click a local pane, then click **F9 Terminal** on the bottom bar or press **F9**.
The new terminal starts in the folder shown by that pane. On Windows,
the default is Command Prompt (`cmd.exe`). To choose another program, open
**Settings → Tools → External terminal**. Use **Browse** to pick and save the
executable, or type its name or path and choose **Save terminal**. Clearing and saving the field uses
`QUICKTHORN_TERMINAL` if set, then the platform default. **Shell** controls the
language used for Command Dock lines.

Use **Shift+Enter** for programs that need input. It applies the same local
folder and confirmation checks, then hands off to the selected terminal.
If that terminal can open the folder
but cannot accept a command, Quickthorn reports **The terminal opened without the
command.** The line stays in the dock so you can paste it into the terminal.
The drawer’s **Open in terminal** opens a terminal in the run folder when
that folder is active. To run the line there again, submit it from the dock.

### History and privacy

Use a **leading space** before a shell line to leave it out of saved history.
Other submitted shell lines are saved locally in `cmdline_history.json` beside
`settings.toml`. Quickthorn keeps up to 500 distinct lines with the last folder,
run time, use count and exit code when available.

Open command history to see commands from this folder first, then
commands from other folders by recency. Choosing a row fills the draft. Use
**Forget** on a row or choose **Clear Command History** from **Commands**.

If Quickthorn says **Command history is unreadable**, history opens empty. The next
successfully saved command starts a new history. If Quickthorn says **Command history
is available for this session**, check access to the history file.
Reopen **History** to retry saving. Quickthorn merges pending records and available
exit codes into the file without rerunning anything. If **Forget** or **Clear
Command History** fails, the entries stay visible so you can retry.
Closing the window before recovery can lose history still held only in memory.

### Settings, terminal UI and CLI

Under **Window** in desktop **Settings → General**, **Show command dock** is on by default.
Turn it off to hide the row (`[ui] command_dock = false`). The focus shortcut
and other dock entry commands bring it back until focus leaves. While the
editor is hidden, compact controls let you stop a running command or inspect
its result. In
**Settings → Tools**, enter one executable name or path in the **Shell** field and
choose **Save shell**. An empty field shows **Automatic**.

Shell resolution uses `[tools] shell` in `settings.toml`, then `QUICKTHORN_SHELL`
from the process environment. Empty values fall through. Windows checks
`pwsh.exe`, then `powershell.exe`, then `cmd.exe`. On other platforms Quickthorn
uses `$SHELL` or `/bin/sh`. If the configured shell cannot start, check the
setting and `QUICKTHORN_SHELL`. See the [settings example](../crates/quickthorn-core/settings.toml.example).

In `quickthorn-tui`, **Ctrl+O** from the pane focuses the dock above the footer.
In a six-row terminal, the field appears on focus so the idle pane keeps its browsing space.
Use **Tab** to cycle completions or **Alt+F8** to open command history.
**Enter** in history recalls the highlighted line. **Enter** in the dock
submits it and opens the full-screen output view.

Use **Left** and **Right** to read a long output line, or **F8** or **Ctrl+C**
to stop a captured run. **Esc** returns to the pane. To revisit that tab’s
latest retained output, focus the dock and press **F3** with an empty draft.

**Shift+Enter**, where the terminal reports it separately, or **Run Command
in External Terminal** from **Commands** runs interactively in the current
terminal. On an ordinary nonzero exit, the shell output stays visible until
you press **Enter**. Interrupting with **Ctrl+C** returns to Quickthorn automatically.
Use **Commands** for insert actions if your terminal cannot send their shortcuts.

For scripts, use `quickthorn-cli run [--path DIR] [--yes] [--terminal] -- <line>`.
Pass the line as one argument to Quickthorn, preserving any leading space. The
default folder is the current directory. Captured runs stream to the CLI’s
standard output and standard error and return the command’s exit code. A
navigation line prints the resulting path. Use `--yes` for destructive
confirmation or `--terminal` to hand the command to the configured external
terminal without capture.

For example, open PowerShell in a folder containing `sample notes.txt` and
run the following with `quickthorn-cli` on your PATH. The first command lists the
text files in that folder. The second prints its parent folder’s path.

```powershell
quickthorn-cli run --path . -- 'dir *.txt'
quickthorn-cli run --path . -- 'cd ..'
```

## File operations

### When Quickthorn is not allowed to change a file

If a local file operation stops with **Access denied**, choose **Retry with
administrator rights** on the failure card (**E**) or in the job’s issues.
In the terminal, open the job’s actions or errors first. You can turn the
offer off in Settings → General → **Offer to retry with administrator rights**.

1. Review the exact file names and actions. If a move already copied the file,
   the only remaining step may be to remove the source. Check every page.
   Quickthorn excludes remote files, links, unsupported operations and steps where
   it cannot tell what changed. A locked file may need the other app to close it.
2. Confirm in Quickthorn, then approve the Windows UAC or Linux polkit prompt for
   this request. A large selection can require several prompts. The rest of
   Quickthorn stays usable. Declining leaves that request’s files alone. If you
   cancel while the prompt is open, the helper exits without starting work.

Look in the linked job for the result of each action. **Done** means it
succeeded. A copied file keeps its date and its permissions or attributes, and
on Windows the mark of a file downloaded from the internet. On
Linux only the owner can write to a file or folder made this way.
**Changed** means the file or folder no longer matches the review.
**Still denied** means even the administrator could not make the change.
Quickthorn won’t take ownership or change permissions to get around that refusal.
Check both paths after **Unknown**, which can follow an interruption.
A finished job keeps its original errors. A paused question returns if its
retry fails. Changes made with administrator rights cannot be undone, and
Undo cannot step past those changes.

Use the installed Windows MSI or Debian package. If UAC is turned off or
[Windows policy allows elevation without prompting](https://learn.microsoft.com/en-us/windows/security/threat-protection/security-policy-settings/user-account-control-behavior-of-the-elevation-prompt-for-administrators-in-admin-approval-mode),
Windows may approve an administrator’s request without another prompt.
Quickthorn still asks you to review the actions first. An unsigned build can show
an unknown publisher. Decline if you cannot verify the installed helper.

Linux needs a running authentication agent. If another process can swap a name in a folder, Quickthorn refuses to remove,
rename or replace it. Checking after deletion could be too late. You can
still create a new folder or copy to a new name where the filesystem supports
safe publication. Portable builds, AppImage and macOS have no elevated retry.


Selection works like Total Commander: **Insert** toggles and advances; **Space**
toggles (and on a directory, starts a size calculation); **Num+/−/\*** and
**Ctrl+A** for pattern select / deselect / invert / select all; **Alt+Num+** /
**Alt+Num−** to select or deselect all files sharing the cursor's extension
(`Ext` column rule; directories and `..` are never marked); and **Num/** to
restore the previous selection. On desktop, **Num+** and **Num−** open a pattern
field prefilled with the last pattern (or `*.*`); **Up**/**Down** in the field
recall this session's recent patterns.

| Chord | Action |
| ----- | ------ |
| **Ctrl+C / Ctrl+X / Ctrl+V** | Desktop file clipboard: Copy / Cut / Paste into the active directory |
| **F5** | Open Copy with the other pane as the proposed destination |
| **F6** | Open Move with the other pane as the proposed destination |
| **Shift+F6** / **F2** | Rename in place (F2 on desktop; the terminal keeps F2 for Jobs) |
| **F7** | New directory |
| **F8** / **Delete** | Send to OS trash (desktop asks for confirmation by default) |
| **Shift+Delete** | Permanent delete (desktop asks for confirmation by default) |
| **Shift+F4** | Create a new empty file, with an optional **Open in editor** toggle (default controlled by Settings → Tools → **Open created file in editor**, off by default; launches the F4 editor only after a local file is created) |
| **F4** | Open in your external editor: edit local files directly, or [edit writable SFTP and archive files](#external-editing-with-f4) through a tracked local copy |
| **Alt+F5** | Pack the selection into a ZIP, TAR, TAR.GZ/TGZ, or 7z archive in the other pane |
| **Alt+F9** | Unpack selected archives into an editable destination |
| **Alt+Shift+F9** | Test selected archives and show the result |
| **Ctrl+Z** | Undo the latest safely reversible file job, regardless of pane focus; press again to undo older steps |
| **Ctrl+Y** / **Ctrl+Shift+Z** | Redo the step you last undid |
| **Alt+Shift+Enter** | Scan folder space usage recursively for the active local directory (or rescan the current subfolder in place) |

### External editing with F4

Press **F4** on a file to open it in your external editor. Quickthorn checks the
file-extension rules and default editor in **Settings → Tools**, then tries
`VISUAL`, `EDITOR`, or the platform default (Windows `notepad.exe`, macOS
`open -e`, Linux `xdg-open`).

Local files open directly. For a writable SFTP file or a file inside a writable
ZIP (`.zip`), TAR (`.tar`), or gzip-compressed TAR (`.tar.gz` / `.tgz`), Quickthorn
opens a private temporary copy for that edit session. Press **F4** again on
the same file to reopen that copy. Quickthorn notices content changes when you save,
even if the editor replaces the file on save. You do not need to close the editor.

- **Ask before uploading** (`tools.remote_edit_sync_mode = "prompt"`, the
  default): review the saved changes before uploading or re-packing. Saving a
  member can rewrite the archive, so this also avoids re-packing on each autosave.
- **Upload automatically when unchanged** (`"auto"`): Quickthorn writes back
  automatically if the original still matches the last downloaded or uploaded
  contents. In either mode, if Quickthorn detects a change to the original, it leaves
  it untouched and keeps your local copy. Overwriting a detected conflict
  requires your approval.

On desktop, click the edit-session count in the status bar to open
**Edit Sessions**. Choose **Upload / Re-pack changes** to confirm a normal
save-back. For a conflict, review the original and the local copy before
choosing **Overwrite remote**. **Keep local copy** dismisses the dialog
without writing back or closing the session. In the terminal, the **Edit**
indicator shows the session state. Quickthorn opens a prompt when an edit needs
attention and the terminal is ready; press **Alt+E** to open it again.

In the same `quickthorn-cli workspace` session that runs `exec file.edit`, use these
directives (replace `<id>` with the session ID):

| Directive | Action |
| --- | --- |
| `edit-sessions [--json]` | List sessions, their state, and the paths to their local copies. `query edit-sessions [--json]` also works. |
| `edit-session-sync <id> [--force]` | Queue a write-back; use `--force` only to deliberately overwrite a conflict. Run `wait` for the job to finish, then check `edit-sessions` for the result. |
| `edit-session-discard <id>` | Discard local edits without writing them back |
| `edit-session-close <id> [--force]` | Close the session and delete the copy; `--force` also allows deleting unsynced edits |

At startup, Quickthorn removes unchanged copies left by previous runs and shows
unsynced copies as recovered sessions. It does not upload them automatically.
Reconnect to the original to review and save back the recovered edit. If the
original is unavailable, use the local copy path shown in desktop **Edit
Sessions** or `quickthorn-cli workspace`'s `edit-sessions` list to copy the file to a
normal folder before discarding or closing the recovered session.

The default size limit is 64 MiB per file, both when opening it and when saving
it back. In **Settings → Tools**, change **External edit size limit (MB)**, or
set `tools.remote_edit_max_bytes` in bytes. F4 refuses directories, read-only
remotes, and read-only archives such as `.7z` and `.rar`. Copy a read-only file
to a normal folder to edit it.

### Copy and move options: filter, verify, speed limit

The Copy (**F5**) and Move (**F6**) dialogs have an **Options** area below the
destination. Press **Tab** to reach each option. The options you confirm are the
ones the job runs with, and **Esc** discards them.

**Filter.** Type which files to transfer, in Total Commander's form:
`<includes> | <excludes>`. Separate patterns with spaces or `;`. Use double
quotes for names that contain spaces. An exclude that ends in `\` or `/` names
a folder. For example, `*.rs *.toml | *.bak target\ node_modules/` copies only
Rust and TOML files, skips backups, and never enters `target` or
`node_modules`.
- Patterns match file and folder **names**, not paths. They use the same `*`
  and `?` wildcards as Find. Matching ignores case unless `quickthorn-cli` gets
  `--match-case`.
- The dialog shows how it read the filter as you type. A mistake, such as a
  second `|`, is named under the field and blocks confirmation.
- Excluded folders are never opened, so a large `node_modules` costs nothing.
- Folders are created only when something is copied into them.
- The size summary shows totals **before filtering**. Details and History show
  what was excluded, as counts of excluded files and skipped folders.
- A filtered **Move** removes a source folder only when nothing is left in it.
  Folders that still hold excluded files stay where they are, and they stay
  marked, or stay on the clipboard after a Cut.

**Verify.** With **Verify** on, Quickthorn hashes each file as it copies it, reads the
written copy back, and publishes it only if both hashes (SHA-256) match.
- If a check fails, the existing destination file is left untouched. The
  failure appears in Issues as a read-back mismatch or an unreadable copy. A
  verified Move deletes its source only after the copy is verified.
- Verified files are always copied by Quickthorn itself, never by a system fast path
  such as a reflink, so the check covers the bytes Quickthorn wrote.
- Copies take about twice as long.
- On a local disk, the read-back may come from the system's memory cache, so
  it proves Quickthorn wrote the right bytes, not that the disk stored them. Over
  SFTP, the read-back downloads the copy again, and the dialog says so.
- Verify is unavailable, with the reason shown, where the destination cannot
  read a copy back. Archives are an example.
- The default comes from Settings → General → Copy and move → **Verify
  copies**. The palette command **Toggle Verify Copies** flips that default.
  Leave the checkbox untouched to use the default.

**Speed limit.** Enter a rate such as `512K`, `10M` or `1G` (1024-based, per
second), or `off`. The allowed range is 64 KB/s to 100 GB/s.
- A job's limit and the limit for all transfers (Settings → General → Copy and
  move → **Speed limit for all transfers**) both apply. The lower one wins.
- Change a running or paused job's limit in its **Details**. The new value
  appears once the engine confirms it.
- While a transfer waits for its limit, Details says **Waiting for speed
  limit**.
- A file already being copied by a system fast path when a limit is set can
  run up to one 64 MiB segment ahead of the limit. Files started after that
  follow the limit closely.

The same options are available from the command line as `quickthorn-cli copy` and
`move` flags (`--filter`, `--verify`, `--speed-limit`) and with `quickthorn-cli jobs
speed-limit`. See [Running Quickthorn](running-quickthorn.md).

### Folder space usage

Press **Alt+Shift+Enter** (or open **Tools ▾ → Calculate All Directory Sizes** in the desktop toolbar, or run **Calculate All Directory Sizes**, `select.calculate_all_dir_sizes`, from **Commands**) to walk the active local directory once in the background and retain the size tree for the rest of the session.

- **Comparing folders.** Choose **Space usage** in each pane, including on the system drive. Each pane can start its own scan. Both panes and all tabs reuse results for folders in a scanned tree.
- **Reading the Size column and footer.** Both while scanning and after completion, each row shows its state honestly: `queued`, a spinner with bytes counted so far (`…` + bytes in the terminal), `≥` for an incomplete folder (permission error or cancelled scan), `excluded`, and `~` for a stale total. Proportional share bars appear on `done`, `stale`, and `incomplete` rows once the current folder finishes with non-zero bytes (omitted while the folder total is still scanning or zero; approximate bars on `stale` or `incomplete` totals use warning accent styling; drawn in every desktop Size cell and in the terminal when the pane is wide enough). The pane footer reports progress, live counted bytes, and run state — showing a volume-root byte estimate (`n / m folders · X GB / ~Y GB (~Z%)`) and progress bar while scanning a drive root, `n / m folders · X GB · scanning` inside subfolders, `n / m folders · X GB · scanned hh:mm` in local time when finished, and `n / m folders · ≥ X GB · cancelled` after cancellation (narrow 80-column dual-pane terminals use a compact form such as `n/m · hh:mm`, marking an unretained tree with `!` rather than `detail not retained`).
- **Drilling down and sorting.** Opening any subfolder inside the scanned tree shows its retained sizes and share bars immediately without walking again. Sorting by Size orders `done`, `stale`, and `incomplete` folders by their scanned or counted totals and keeps `queued`, `scanning`, `excluded`, and uncomputed folders last (ascending by name) in both sort directions.
- **Rescanning and replacing.** Pressing **Alt+Shift+Enter** inside a subfolder whose detail is retained rescans only that subtree in place and propagates the exact byte delta to its ancestors. Starting a scan elsewhere keeps the other pane's Space usage view running, even if both panes initially shared a tree. You can also start a fresh scan in a folder whose detail was dropped at the record limit.
- **Clearing.** Open **Tools ▾ → Clear Directory Sizes** (or run **Clear Directory Sizes**, `select.clear_dir_sizes`, from **Commands**) to stop and discard the scan shown in the active pane. If both panes share that tree, both lose its results. Other scans continue. Outside a scanned tree, the command clears the active pane's own scan. Closing Quickthorn discards all scans.
- **Limits.** Space usage works on local disks only — remote connections and archives refuse with a typed error. Live staleness tracking observes open local tabs only (no recursive filesystem watcher), so external edits inside closed subfolders are not marked stale until you rescan. Symlinks, Windows junctions/mount points, directories on other volumes, and Unix directories whose filesystem does not report a comparable device identity (for example filesystems without birth time) are marked `excluded` and never double-counted. Retained per-folder detail is capped at 1 000 000 directory records per scan; deeper subtrees still roll into ancestor totals and report `detail not retained` in the desktop and wide terminal footer (or `!` on narrow terminals). Scan results live in memory only and are not saved across restarts.

On desktop and TUI, Copy and Move first show an editable full destination path,
the chosen item count and total bytes, or **Unknown** for an undetermined total.
For one item, an existing directory or a trailing separator means **Directory**;
another final path segment means **Exact path**, the item's new name. Multiple
items always keep their original names in a destination directory. The dialog
states the current meaning before you confirm. Missing directories are refused;
the dialog does not create them. A refusal leaves the path editable with its
reason. Some directory transfers between providers are refused when their
storage identities cannot be compared safely.

Use an absolute Quickthorn path, or on Windows a drive-rooted path such as
`C:\Work\report-copy.txt` or a network folder (below). Relative paths, `~`, remote URI spellings such as
`sftp://host/folder` are not accepted in this field; environment variables are
not expanded. Use the path of an already mounted location. Directory symlink destinations are refused rather than followed.

On Windows you can type a network folder such as `\\server\share\folder`,
even when it is not open in Quickthorn. Capital letters do not matter. Quickthorn uses the
sign-in Windows already has for that server. If the server refuses it or does not
answer, Quickthorn waits half a minute before it asks again.

### Favorites in the destination field

On desktop and TUI, editing the Copy/Move destination to nonempty plain text
such as `archive` offers matching favorites. The initial other-pane path and
explicit paths show no suggestions. No result starts highlighted: **Down**
then **Enter**, or a pointer choice on desktop, fills the favorite's exact
directory path. It never submits; review the filled path and confirm separately.
**Escape** closes the suggestion list first. Unavailable remotes show a reason
and cannot be chosen; suggestions never connect them automatically.

Pressing Enter without a highlighted suggestion preserves the literal input
and uses ordinary validation. Bare `archive` and `report-v2.docx` are therefore
refused by the absolute-only parser; they are not silently expanded into a
favorite or a new name. Use a full absolute path to rename one item at the
destination.

You can also enter `@archive` or `@archive/2026/report-v2.docx`. The preview
shows the favorite label, resolved destination and Directory/Exact path meaning.
A bare alias always means **Directory**, even without a trailing separator;
it never renames a single item. A sub-path uses the ordinary interpretation
rule. Alias-name completion replaces plain favorite suggestions while typing
an alias; this field does not complete child folders. Remote aliases require
an already connected saved connection and never connect automatically. A
changed alias refuses confirmation, displays its current target and requires
another deliberate confirmation before any job is created.

An ordinary pane F5/F6 request captures the chosen files when it opens. A changed
selection, chosen file identity, source location or mount can make that capture
stale; cancel and reopen to choose again. Ordinary listing refreshes, sorting
and filtering keep the capture valid while its chosen identities survive.
Confirmation keeps the displayed destination meaning. The dialog
closes when the job is durably accepted; **Preparing files…** then covers the
storage scan. Changes to storage discovered during preparation are reported by
the job, and an exact target never silently becomes a transfer into a directory.
If a new check displays a different **Exact path**/**Directory** meaning, review
it and confirm again explicitly.

**Enter** confirms once; **Escape** or **Cancel** abandons the request and returns
focus to the invoking surface. Initial focus is in the destination field; Tab
and Shift+Tab reach the actions. Confirmation creates exactly one job; Escape
leaves no job, queue entry or partial destination. In the TUI,
use Left/Right, Home/End, Backspace/Delete to edit, and Ctrl+U to clear the path.
Other jobs keep running while the request is open. Desktop pane drops and paste
transfers retain their direct submission behavior.

In a delete confirmation, Left/Right cycles through the action buttons. Focus
starts on **Delete**; Left selects **Cancel**, and on a trash prompt another
Left selects **Delete permanently**, which sits apart at the left. Enter activates the focused action and Esc
cancels. Tab still reaches the target list, where Up/Down scroll long contents.

Both delete confirmations can be turned off independently in Settings → General
("Ask before sending to the trash" / "Ask before a permanent (non-trash)
delete"). One case always asks regardless of that setting: an item the OS
trash cannot take at all — an archive member, most remote paths, a network share
opened through the Linux desktop — is permanently deleted instead when you
confirm, and the prompt says so.

On desktop, drag a rendered file or directory row to the opposite pane's current
directory. Normal and Ctrl-modified drops copy; Shift-modified drops move, and
Ctrl wins when both are held. An existing selection wins over the dragged row.
When the selection is empty, the dragged row is used. F5/F6 open an editable
transfer request dialog and start only after confirmation. For pane targets:
Drag and drop submit directly without opening that dialog. Favorites targets
use the confirmation flow described above.

A drop on a real child directory row targets that child; background or an
ordinary file row targets the pane's current directory. The `..` parent row
refuses the drop, a target that changed before the drop (a replaced child, a
navigated pane or another tab) refuses instead of falling back to the pane, and
same-pane drops do no work.

OS-accessible files can be dragged into another application; cancellation
never deletes the source. A file without an OS-accessible path yet — most
archive members and some remote files — refuses the drag with a hint to
copy it locally first, the same rule native clipboard handoffs use. External
file drops queue a copy into the hovered pane, including when Shift is
held. Remote and archive sources retain internal drag behavior without an
implicit download. This ships with real native-gesture verification on
Linux; Windows and macOS have no runtime verification yet.

Desktop Copy and Cut use the selection, or the cursor file when nothing is
selected. Paste queues the transfer into the directory active when Paste was
invoked. Text fields retain their usual text shortcuts. Native handoffs require
OS-accessible paths; copy archive members or unsupported remote files locally first.

Marks stay while a transfer runs. When Copy finishes, Quickthorn clears the marks of
successfully copied sources if you have not changed the selection or source
view. Failed, skipped and unfinished sources stay marked when their listing
identities remain valid. Review the queue before retrying a partial job.

After Copy clears marks, **Restore Previous Selection** in the pane's context
menu or command palette selects the surviving copied sources again. It changes
no files and creates no job. Navigation or a full refresh makes that saved
selection unavailable; Quickthorn does not guess that a replacement with the same
name is the original file.

Move and Delete keep the current row on a nearby surviving item; Rename follows
the renamed item in the sorted list when the provider supplies verified file
identity. New Folder follows its verified new folder in the originating tab.
Cursor movement, sorting, filtering or navigation during a job take precedence
over its cursor landing. A full rescan
can invalidate this continuity, and an empty folder has no current file.

Cut does not remove anything until a pasted move runs. Once accepted, that Cut
belongs to its queue job: repeating Paste does not start a second move. For a
failed, cancelled or partial move, review the queue and explicitly Cut any
remaining files again. Quickthorn clears only its own unchanged clipboard offer after
a complete move without skips or failures. It leaves other applications' offers
and newer clipboard contents alone. macOS exports file URLs for copying; Quickthorn's
Cut marker does not promise that Finder will paste them as a move. macOS retains
the consumed offer even after success to avoid clearing a replacement between
separate ownership and clear calls. The Linux clipboard is verified against a
real GTK peer; the Windows and macOS adapters compile and are covered by tests,
but have no runtime verification yet.

Cut staging keeps your marks and adds a separate pending-cut indication to the
source rows. Successfully moved sources lose it; outstanding sources retain it
until the offer is replaced or cleared. This indication is separate from both
selection and the queue's success or failure report.

For privacy, **Clear Clipboard** in the toolbar's **Tools** menu or in **Commands**
empties the system clipboard, whichever app filled it. A pending Cut ends too; no files are
touched. It has no shortcut until you assign one to `clipboard.clear`. On Linux,
text you only selected, for pasting with the middle mouse button, stays.

Two choices in **Settings → General → Clipboard** apply to what you copy in the
desktop app. Both are off by default:

- **Clear copies after** 30 seconds, 1 minute or 5 minutes
  (`clipboard.clear_after`). Closing Quickthorn clears the copy at once. Something
  you copied later, or in another app, is left alone. On macOS the check and the
  clearing are two steps, so a copy made in that same instant could be lost.
- **Keep copies out of clipboard history** (`clipboard.skip_history`) marks copies
  as private. Windows then leaves them out of clipboard history (**Win+V**) and
  its cloud sync. On Linux and macOS it depends on your clipboard manager.

Neither the command nor the timer removes what a clipboard history has already
saved. Some clipboard managers also put the last item back when the clipboard
becomes empty; turn that off in the manager. The terminal UI does not use the
system clipboard, so none of this applies there.

**Properties**, **Open With**, **Copy Path** and **Copy Names** are in the
right-click menu and the command palette (**Ctrl+P**); none has a default chord.

**Properties** asks your operating system to show its own Properties window for
the chosen files — the window your usual file manager shows, with its tabs,
permissions and sharing controls. Quickthorn only asks: it does not own that window,
so where it opens, what it contains and when it closes are the system's business.
Ask for several files and you may get several windows, which is why Quickthorn stops at
**32 items** in one request.

Quickthorn does tell your desktop that *you* asked for it, by passing the activation
token desktops use to decide whether a new window may come to the front. That is
what lets the Properties window open in front of Quickthorn instead of behind it. The
final say is still your desktop's: if its rules or your settings say otherwise,
the window may open unfocused, and Quickthorn does not fight it.

Quickthorn's own Properties dialog opens instead whenever the system one cannot be
used, and the reason is printed at the top of it rather than left for you to
guess. The usual reasons are an entry with no path on disk (an archive member or
a remote file Quickthorn has not downloaded), more than 32 items chosen, or a machine
with no Properties route to ask at all. It is **all or nothing**: one archive
member sends the whole selection to Quickthorn's dialog, and nothing is quietly
dropped or split off to make the system window apply to the rest.

Quickthorn's own dialog shows what the system actually answered for the chosen files:
a field it could not answer reads **Unavailable** rather than `0` or 1970, and
directory sizes are never calculated.

Only the Linux route has been run against a real desktop, where Quickthorn hands the
files to whichever file manager answers on the session bus. The Windows and
macOS routes compile and are covered by tests, but neither has been run on its
own operating system yet. On macOS the first Properties after installing may
raise the system's Automation prompt asking whether Quickthorn may control Finder; an
unanswered prompt counts as "not available" and Quickthorn's own dialog opens instead.

Open With lists installed applications for those
files and launches the one you pick with their exact paths; you can also type the
path of an executable yourself instead of picking from the list. Every chosen file
needs an OS-accessible path, and nothing is downloaded to make one. What you type
is one executable path, never a shell command line — it is passed as a single
argument, so spaces and quotes in it are not split. Both capture
their files when the dialog opens — changing the selection or navigating
afterwards does not change what they act on. Copy Path writes each file's
OS-accessible location — or its Quickthorn path when the provider has none — and Copy
Names the exact filenames, one per line. Both write plain text, so neither needs
a native file handoff.

Jobs run in a background **queue**. Watch the activity band between the pane
footers and the shortcut bar; pause, resume, review conflicts, and cancel from
there. After a crash, recovered jobs can be resumed — the queue is durable on
disk.

The closed band adapts to how much unfinished work there is:

- **Idle** — “No active operations”, a **History** button, and Undo. Unreviewed
  failures stay visible as an issue summary. The idle label is History because
  nothing is active; it still opens the same drawer.
- **One** unfinished job — title, state, Details / Pause-Resume-Review / Cancel,
  current filename, an **Overall** track, bytes, and speed/ETA when known.
- **Two** — two compact rows, each with its own track and addressed controls.
- **Three or more** — one featured job plus state counts and **Queue N**. The
  percentage belongs only to that named job. There is no blended queue percent.

**Queue** opens a drawer on **Active** (every unfinished job: running, paused,
recovered, queued, waiting for a decision). **History** is a separate
newest-finished-first list of completed, cancelled, and failed work. Opening
Queue never dumps you into old history; finishing the last job does not switch
tabs. The drawer replaces the band while it is open.
Active grows with the queue. Drag its top edge to resize it. Press Escape within the drawer to close it.

Drag a waiting operation by its dotted handle to change its position. With the handle focused, use **Alt+Up** or **Alt+Down**. The order applies to this session. Running operations keep their slots.

**Pause all** holds waiting work and asks running jobs to pause at a safe boundary. **Resume all** continues paused jobs. Recovered jobs still need individual approval, and conflicts still need a decision.

**Details** shows progress by size and counts files found inside selected folders. Choose a path to show the source or destination in a pane. **Speed history** charts up to a minute of samples collected while Details is open. Choose **Change** beside the speed limit to see the job and global limits.

Choose **Show files and issues** for the file list and errors. **Review issues** goes directly to errors. **Retry failed files** starts a separate job when retry is available. **Hide** or Escape leaves the job alone. **Cancel operation** asks before stopping remaining work.

Collision and failure cards leave the panes usable and other jobs running.
**Dismiss**, or Escape while the card has focus, leaves the question unanswered.
Reopen it from the activity band's **Review**, or open **Queue**, find the job
on **Active**, and choose **Review** or **Details**. A parked failure counts as
awaiting a decision, even when its card is closed.

On desktop the card floats above the workspace instead of reducing pane height.
It focuses **Skip** when it opens; Enter activates that focused choice. Tab and
Shift+Tab cycle its controls. While the card has focus, **S** skips, **A** skips
all remaining collisions in this job, **O** overwrites, **U** overwrites older,
**R** chooses an automatic name, **N** opens the name field, and **F** leaves the
item as an error. Only available answers act. Letters remain normal text while
editing a replacement name. Dismiss or click a pane to continue other work.

A collision shows the incoming and existing paths, kinds, sizes and modification
times when reported. Missing facts read **Unavailable**; directories are not
recursively sized. Only the choices available for that item appear. **Rename automatically**
uses a derived name such as `report (2).txt`; **Use another name** lets you type
one replacement basename, preserving its spaces. It must be a name, not a path:
empty names, `.` / `..`, separators and provider-invalid names are refused.
Choose **Use name** to answer this collision only. There is no apply-to-all for
a typed name, and an occupied alternative parks again without overwriting
either occupant. The ordinary **Apply to all remaining in this job** applies
only to later collisions in that job.

**Overwrite older** applies only to regular-file copy/move collisions with known
modification times. Quickthorn rereads both sides for each collision and replaces only
a strictly older destination. Equal or newer destinations are skipped; unknown
times or unsupported types never authorize replacement. **Skip all** is an
explicit shortcut for Skip with apply-to-all. **Leave as error** keeps the
destination and reports this item as failed. In the TUI, **U** or **5** chooses
Overwrite older when the current question supports it.

For an item failure, Quickthorn shows its reason and source/destination, with these
choices when available:

- **Retry this item** repeats only the failed work when Quickthorn can prove it will
  not repeat a partial effect. An unavailable Retry has a reason instead of a
  button. A Move whose copy landed but source removal failed cannot be retried
  this way.
- **Skip this item** records the failure and continues; it does not turn that
  item into a successful copy.
- **Skip remaining failures in this job** records the current and later failures
  without asking again. It still processes the other files, and affects no
  other job.
- **Abort job** stops this job. Completed files and their actual progress remain;
  Abort does not roll them back.

If a displayed question has changed before an answer arrives, the answer is
refused. Review the current question before choosing again; Quickthorn does not
silently apply the old answer to a newer item.

For scripts, `quickthorn-cli queue resolve-named` and `quickthorn-cli queue resolve-failure`
provide these answers; see the [queue command reference](running-quickthorn.md#the-operation-queue).

These limits are fixed product bounds, not Settings:

- Queue and file-outcome windows are at most **128** rows. A larger request is
  refused (`WindowLenExceeded`). A length of zero is a valid count-only read.
- Quickthorn keeps at most **1,024** file-outcome rows per job and **8,192**
  engine-wide, dropping the oldest. The file currently transferring is never
  dropped while it runs. An evicted row is **expired**, not Waiting or Copied.
- **Elapsed** time is how long this process has been executing the job,
  including pauses. Time from before a restart is unavailable.
- Speed and ETA come from recent transfer samples (at most 32 over five seconds
  of active work). They disappear after five seconds without a fresh sample,
  and they are never shown while queued, paused, blocked, or finalizing.
- Opening Issues acknowledges the version you actually saw. Later errors stay
  unreviewed. Acknowledgement does not clear failures, delete history, or
  resolve a conflict. After a restart, recovered issues may show as unreviewed
  again.
- Each file-outcome row’s bytes come from the engine. Quickthorn does not invent a
  row’s size from the current item.

Pause, resume, recovered resume, cancel, conflict decisions, recovery, and
global Undo keep their existing meaning. Navigating to another folder does not
change an already-accepted copy’s source or destination.

### Operations History

**History** in the Queue drawer lists finished work, newest first, under day
headings: **Today**, **Yesterday**, the weekday for the rest of the past week,
then the date. Jobs from older Quickthorn versions that have no finish time appear
last, under **Time unknown**. Each row says what happened ("Copied 214 files"),
where from and where to, how it ended, and when.

**Filter strip.** The strip above the list narrows it:

- **All**, **Problems**, **Completed** and **Cancelled**, each with its count.
  Problems means the job failed or some files failed. Completed allows skipped
  files.
- An operation menu: Copy, Move, Delete & Trash, Rename, New folder,
  Attributes, Archive or Other.
- A path field. Press **/** to reach it. It filters as you type and matches
  any part of the source, the destination or a failed file's path, ignoring
  case. **Escape** clears the text first; a second Escape closes the drawer.

The strip also shows how many matching jobs are loaded out of how many there
are. Filters last until Quickthorn closes. When nothing matches, the list says so
("No problems in History") and offers **Clear filters**.

**Retry failed files.** A row whose files failed shows **Retry N** and the
first two failed files with their reasons. Retry starts a new job with only
those files, planned again against the disk as it is now, with the original
job's conflict and error choices. Conflicts are decided again. The new job
appears in Active, and both rows show the link: "Retry of …" on the new one and
"Retried" on the original. Starting a retry counts as reviewing the
original's failures, so it no longer needs attention; if the retry fails
again, the new job does. You can retry the same job again later.

- A retry is a fresh job of the same kind (copy, move, delete, rename and so
  on), not the original one resumed. It does not reuse the original job's
  verify, speed-limit or filter options: it runs without Verify, without a
  per-job speed limit and without a file filter. The speed limit for all
  transfers still applies.
- Quickthorn records at most 1,000 failed files per job. When more failed, Retry
  covers those 1,000 and says so.
- Retry is unavailable, with the reason in the button's tooltip, for jobs from an older
  Quickthorn that did not record which files failed, and for packing an archive,
  splitting, combining and Undo.

**Show source** and **Show destination** open the folder in a pane with the
cursor on the file. The source opens in the active pane, the destination in
the other one. The selection stays as it was. If the file is gone, Quickthorn opens
the nearest folder that still exists and says which file is missing. If the
drive or connection is not available, Quickthorn says so and leaves the panes alone.

**Details** opens the job's dialog. **Remove from history** removes that row
only. Point at a row, or move to it with the keyboard, to see these buttons.

Keys while a History row has focus:

| Key | Action |
| --- | --- |
| **Enter** | Details |
| **R** | Retry failed files |
| **S** | Show source |
| **D** | Show destination |
| **Delete** | Remove from history |
| **/** | Go to the path filter |
| **Up** / **Down** | Move between rows, skipping the day headings |

These keys act only in the drawer; they never reach the panes.

In `quickthorn-tui`, open Jobs (**F2**) and press **Tab** for History. **f** cycles
the status filter, **t** the operation, and **/** edits the path filter
(**Enter** applies it, **Escape** clears it). The title line shows the filter and
the counts. On the selected row, **R** retries the failed files, **S** shows the
source and **D** the destination. The status line explains a refusal or a
missing file.

**How long History keeps jobs.** Settings → General → **History** has two
settings:

- **Keep history for** — finished jobs older than this many days are removed.
  The default is 90 days. Tick **Forever** to keep jobs of any age.
- **Keep at most** — when History holds more finished jobs than this, the
  oldest are removed. The default is 1,000; the range is 10 to 100,000.

When a new value would remove finished jobs, Quickthorn first asks "Remove N entries
from History? This cannot be undone." A change that removes nothing, such as
ticking **Forever**, saves at once. Removal happens as soon as you confirm. Unfinished work and the Undo step are never removed. From a script, use
`quickthorn-cli settings set history.keep_days` or `history.keep_jobs`, with
`--dry-run` to see the count first; see
[Running Quickthorn](running-quickthorn.md#settings-fields-phase-7-slice-7-i--corecli).

**Going back to an older Quickthorn.** This version stores failed files and retry
links in a newer queue file format (12). Once it has recorded a job with failed
files or a retry, an older Quickthorn build refuses to open that queue rather than
misread it. Jobs that failed under an older Quickthorn keep a disabled Retry whose
tooltip says **Failure details weren't recorded for this job**.

### Change attributes

Open **Change Attributes** from **Commands** (`Ctrl+P` → `file.change_attributes`) on desktop or in `quickthorn-tui`, or run `quickthorn-cli attributes` (alias `chmod-attr`).

- **Tri-state patch semantics.** Every field starts **Unchanged** and is omitted from the request unless you explicitly set or clear it. Only the fields you modify are applied; untouched timestamps, flags, and permissions stay as they are.
- **Timestamps.** In the desktop and TUI dialogs, choose **Set to current time** (`set_now`), enter explicit **mtime** and/or **atime** values (UTC ISO-8601 such as `2026-01-15T12:30:00`, `2026-01-15T12:30:00Z`, `2026-01-15T14:30:00+02:00`, or Unix epoch seconds), or copy the modification time from another entry (`reference_path`). In `quickthorn-cli attributes`, pass `--mtime <epoch|now>`, `--atime <epoch|now>`, or `--reference <path>`.
- **Recursive traversal.** Enabling **Recurse into subdirectories** traverses selected real directories while never following symbolic links.
- **Provider capabilities.** Both desktop and TUI query `Query::LocationCapabilities` for the active location and disable unsupported controls with an explanation instead of silently ignoring them:
  - Local Windows supports timestamps (`set_mtime`) and Windows file attributes (`read_only`, `hidden`, `archive`).
  - Local POSIX supports timestamps (`set_mtime`) and octal POSIX mode bits (`0000`–`7777`).
  - SFTP supports `mtime` and POSIX mode bits (no Windows attributes).
  - Read-only archives and other providers without attribute mutation report all capabilities as unsupported and refuse with `Unsupported`.
- **Undo barrier.** Changing attributes is not automatically reversible by `Ctrl+Z`, and submitting an attribute-change job acts as an undo barrier so older undo steps cannot replay across mutated metadata.

### Split file

Open **Split File** from **Commands** (`Ctrl+P` → `file.split`) on desktop or in `quickthorn-tui`, or run `quickthorn-cli split`.

- **Numbered parts and bounds.** Quickthorn splits a single regular file into contiguous fixed-size parts named `<name>.001`, `<name>.002`, …, `<name>.999`, `<name>.1000`, … in the chosen destination directory (defaulting to the inactive pane). The minimum part size is **64 KiB** (65,536 bytes), and Quickthorn enforces a **10,000-part** safety cap before writing.
- **Integrity manifests.** Optionally write a companion **`.crc`** manifest (`filename=`, `size=`, `crc32=`, compatible with Total Commander) or **`.sha256`** manifest (`<64-hex> *<basename>`), or choose **None**.
- **Conflicts and undo.** Existing part or manifest files follow the queue's conflict policy instead of silently clobbering data. Undoing a completed split (`Ctrl+Z`) removes the created part files (and companion manifest) when safe while preserving the original source file untouched.

### Combine files

Open **Combine Files** from **Commands** (`Ctrl+P` → `file.combine`) on desktop or in `quickthorn-tui`, or run `quickthorn-cli combine`.

- **Auto-discovery or explicit list.** Focus a `.001` starter part to auto-discover contiguous parts (`.001`, `.002`, …, `.999`, `.1000`, …) in numeric order, or select multiple parts / pass explicit part paths. Leaving the destination blank lets core derive `<other_pane>/<derived_stem>` from the starter or selected parts.
- **Atomic publish, manifest verification, and undo.** Quickthorn streams parts into a staged temporary file and verifies any companion `.crc` or `.sha256` manifest **by default** before atomically publishing the final file. Pass `--no-verify` in `quickthorn-cli` (or uncheck **Verify companion .crc / .sha256 manifest** in the dialog) to opt out. If verification fails or a part is corrupted, the job fails before publishing and leaves any existing destination file untouched. Undoing a completed combine (`Ctrl+Z`) removes the published destination file (or restores the kept backup if an overwrite occurred) when the provider can prove the inverse is safe.

### Global undo

**Ctrl+Z** and the counter-clockwise **Undo** arrow at the right edge of the
desktop's global activity row run the same `file.undo` command. The clockwise
**Redo** arrow sits beside it and runs `file.redo`. The row sits above the
function-key bar and outside both panes; the operations drawer's footer has the
same two controls. Hover over or focus either control to see the next action,
its shortcut, or why it is unavailable, followed by how many steps there are
(for example "3 steps to undo") and the next steps, up to 5, then "and N more".
A step that cannot run is listed with its reason. An unavailable desktop
shortcut shows that same explanation without submitting a command. Text fields
retain their ordinary editing Undo.

Undo is workspace-global, not pane-owned. Quickthorn keeps a list of your recent
file jobs, newest first, in the order you started them, even if you switch
panes, tabs, or frontends in between. Each **Ctrl+Z** undoes the newest step
still on the list, so pressing it three times undoes your last three file jobs,
newest first, unless a step that cannot be undone stops it sooner (see
barriers below). Undo waits while any file job is active and runs each reversal as
an ordinary queue job with progress and errors.

The list keeps the last 20 steps by default. Two settings under `[ops]` set its
size: `ops.undo_max_steps` (1 to 1000, default 20) is how many steps Quickthorn keeps,
and `ops.undo_backup_max_mb` (default 512 MiB) is how much disk space Quickthorn may
use for copies of files that an operation replaced. When either limit is
reached, Quickthorn drops the oldest steps; they can no longer be undone. An
operation whose replaced files alone are larger than the space limit still
completes, but it cannot be undone. On the desktop, change both under
**Settings → General → History** (**Undo steps to keep** and **Disk space for
undo backups**); see [Undo history size](agent-settings-guide.md#undo-history-size)
for `quickthorn-cli`.

Quickthorn can undo successful **copy, move, rename, multi-rename, create-empty-file,
make-directory (`mkdir`), pack, split, and combine** effects when the provider can prove the inverse is
safe. Trash is undoable only when the OS/backend returns an exact restorable
receipt. An overwrite can restore the exact previous entry from Quickthorn's private
journal-owned backup.

Quickthorn refuses instead of guessing. The control reports **Empty** when nothing
remains, **Busy** while file work is active, and **Unavailable** for an
unsupported provider/trash inverse or an irreversible action. Other common
reasons are: a copied or packed output changed; a move's original path is
occupied; the provider cannot prove the result; or Trash cannot restore the exact item.
Permanent delete and trash that fell back to provider delete are never
recoverable in Quickthorn. They stay on the undo list as a **barrier**: Undo stops
there and says why, and never skips past it to undo an older step. A managed
folder cleanup step (applying or restoring it from **Managed Folders**) can be
undone only while it is the latest step. Once a newer file job lands above it,
it becomes a barrier too; apply or restore it again from Managed Folders
instead. A refusal preserves the current files and does not offer a
force-overwrite path.

From a script, `quickthorn-cli undo --queue DIR` undoes one step and
`quickthorn-cli redo --queue DIR` redoes one; both wait for the job and exit non-zero
with the reason when they refuse. `quickthorn-cli undo --list --queue DIR` shows both
lists, newest first: each step's operation, its job number, and either
`ready` or why it cannot run. Add `--json` for the same list as JSON.

On local Windows NTFS volumes, Copy, Move (within one volume or across NTFS
volumes), Rename, Multi-rename, New folder, New file, and normal Delete to the
Recycle Bin can all be undone with **Ctrl+Z**: Quickthorn recognises each file by its
volume and file ID (ADR-0150) or exact Recycle Bin receipt, and keeps multi-step
chains (such as Copy → Delete to Recycle Bin → Undo → Undo) working as long as
you have not edited the file in between. Undo stays unavailable on volumes
without file IDs (FAT/exFAT, network shares) or when the OS cannot return an
exact Recycle Bin receipt; in that fallback, fixed-volume Recycle Bin items can
still be browsed and restored from Quickthorn's **Trash** view below. The disabled
Undo control explains these limits; successful rename or trash remains
successful, and Quickthorn does not substitute weaker safety checks.

#### Where Undo works

On Windows, Undo works on NTFS drives. It does not work on a drive of another kind,
such as an exFAT or FAT32 USB stick, or on a network drive. Such a drive does not
affect Undo on your other drives, whether it is connected or not.

- **A step made on a drive that is not connected waits.** Undo says that it needs the
  drive. Connect it again and Undo goes on. Until then, the older steps behind it wait
  too, because Undo goes back one step at a time.
- **A different drive under the same letter is not touched.** Undo knows that it is not
  the drive the step was made on.
- **Steps from version 0.9.1 and older** can be undone only while the same NTFS drives
  are connected as when you made them.

### Redo

**Ctrl+Y** and **Ctrl+Shift+Z** run `file.redo` (**Redo File Operation** in
**Commands**). Redo does again the step you last undid, with the same safety
checks as Undo, and that step goes back on the undo list. You can undo and redo
the same step as often as you like. Starting any new file job clears the redo
list: after you undo a rename and then create a folder, Redo has nothing to do.
Inside a text field, **Ctrl+Y** and **Ctrl+Shift+Z** stay the field's own redo,
just as **Ctrl+Z** stays its own undo.

Quickthorn can redo only what it can do again without a saved copy of removed files:
**move, rename, multi-rename, and make-directory**. Undoing a copy, new file,
pack, split, or combine deletes what that job created, and undoing an overwrite
or a trash puts the old files back; Quickthorn keeps no copy to redo those, so Redo
says why it is unavailable instead. Run the original command again in that case.

### Browsing and restoring Trash

Open **Trash** from the Locations menu (**Alt+F1** / **Alt+F2** → **Trash**,
or **Alt+T** inside the terminal Locations picker) or from **Commands**
(**Ctrl+P** → **Open Trash**). Trash opens in the active pane as a temporary
view; it is never saved as a startup tab or favorite location.

The Trash view shows four columns: **Name**, **Original location**, **Deleted**
date, and **Size**, plus a source status strip showing per-volume completion and
any orphaned or malformed metadata counts. Rows stay bounded (up to 100,000
newest items retained in memory); if your OS trash holds more than 100,000
items, a truncation banner appears and **Empty Trash** is disabled so hidden
items are not removed blindly.

- **Restore** (**r** in the terminal, **Restore** button/context menu on desktop)
  returns the selected item(s) to their original path, recreating any missing
  parent directories automatically.
- **Restore to other pane** (**F6**) restores the selected item(s) into the
  opposite pane's local folder.
- **Conflicts (never overwrites):** Restoring never replaces an existing file at
  the destination. When a name collides, the conflict dialog offers **Skip**,
  **Rename** (choosing a unique name beside the existing file), or **Fail** —
  **Overwrite** is never offered.
- **Delete permanently** (**F8** / **Delete** / **Shift+Delete** / **Shift+F8**)
  removes the selected Trash items for good, and **Empty Trash** (**e** in the
  terminal, **Empty Trash** button on desktop) permanently removes every item in
  Trash — including items hidden by an active quick filter. Both always require
  explicit confirmation; no setting turns these prompts off.

**Platform limits:**

- **Windows:** Enumerates and restores items exposed by the Windows Recycle Bin
  (typically fixed local NTFS volumes; FAT/exFAT removable drives and network
  shares do not have a Recycle Bin).
- **Linux:** Reads and restores freedesktop Trash 1.0 bins (`$XDG_DATA_HOME/Trash`
  and mounted local volume topdirs). Network mounts are reported as **Not
  checked** and never walked; restoring across file systems is refused (choose a
  destination on the same volume with **F6**).
- **macOS:** macOS does not expose a supported programmatic restore API for
  Finder Trash. Opening Trash in Quickthorn explains this limit and offers **Open
  Trash in Finder** (**o** in the terminal).

## Archives

Press **Enter** or **Ctrl+PgDn** to browse an archive like a folder.

| Format | Browse | Unpack | Test | Pack |
| --- | --- | --- | --- | --- |
| ZIP (`.zip`) | Yes | Yes | Yes | Yes |
| 7z (`.7z`) | Read-only | Yes | Yes | Yes |
| TAR (`.tar`), gzip (`.tar.gz` / `.tgz`) | Yes | Yes | Yes | Yes |
| TAR with xz (`.tar.xz` / `.txz`), Zstandard (`.tar.zst` / `.tzst`), or bzip2 (`.tar.bz2` / `.tbz2`) | Read-only | Yes | Yes | Yes |
| ISO 9660 and Joliet (`.iso`) | Read-only | Unavailable | Unavailable | Unavailable |
| RAR (`.rar`) | Read-only with the `unrar` build feature, off by default | With `unrar` | Unavailable | Unavailable |

- **Edit (F4).** Open a member of a writable ZIP, TAR, or TAR.GZ/TGZ in your
  external editor. See [External editing with F4](#external-editing-with-f4)
  for how to save it back.
- **Unpack (Alt+F9).** Select one or more archives or place the cursor on one.
  The destination starts at the other pane's folder. On the desktop, expand
  **Extraction options** to change how Quickthorn unpacks files. Enable **Extract
  each archive into its own subfolder** to extract `reports.tar.gz` into
  `reports/`. Keep **Preserve archive paths** on to retain the archive's
  folders, or turn it off to
  put files directly in the extraction folder. Enter a wildcard such as `*.pdf` to
  extract only matching members, or leave it blank to extract everything.
  Press **Enter** to start. Existing destination files go through the queue's
  conflict prompt.
- **Test Archive (Alt+Shift+F9).** Select archives or place the cursor on one.
  Quickthorn verifies archive data and checksums without extracting files. The
  result shows how many members passed and why any checks failed, including
  corruption, encryption, or an unreadable or unsupported archive. In the
  terminal, use **F2**, **History**, and **Details (d)** to reopen a result.
- **Pack (Alt+F5).** Select files or folders and choose a format from the
  Pack column above. Quickthorn creates the archive in the other pane. On the
  desktop, leave all items unticked to pack the active row. Check **Save as**
  for the full output path. If the archive exists, press **Enter** to continue
  and Quickthorn will ask before replacing it. Choose **Suggest another name** to
  keep both archives. To encrypt the files
  in a ZIP, select **Protect with a password** and enter the password twice
  before choosing **Create archive**. The ZIP uses AES-256 and its file names stay visible.
  For a ZIP, **Do not compress** stores the files as they are, so the archive is
  as large as the files. With many small files it saves little or no time, because
  opening the files takes longer than compressing them.
  Use Quickthorn or 7-Zip to extract it. Windows Explorer's built-in ZIP support
  cannot open AES-encrypted ZIP files. Quickthorn currently creates plain 7z archives.

```sh
quickthorn-cli unpack reports.zip photos.7z --dest output --each-subdir --filter '*.pdf'
quickthorn-cli archive-test reports.zip photos.7z --json
```

Create the destination directory before running `quickthorn-cli unpack`. Pass
`--flat` to discard the archive's folder structure. CLI unpack reports
conflicts as failures by default. Use `--on-conflict` to choose another policy.
See the [CLI archive examples](running-quickthorn.md#archive-passwords-on-the-command-line)
for password input.

### Large TAR archives and disc images

On first open, Quickthorn reads through a TAR archive once to build its member
index. Large compressed archives may take a while and show **Indexing
archive…** with progress. Navigate away or close the tab to cancel indexing
when no other tab or operation is waiting for it. Quickthorn keeps the index while
the archive is mounted. It refuses to open a partial index if the archive
exceeds 1,000,000 members or 256 MiB of index data. XZ also has a separate
128 MiB decoder memory limit.

Reading a file late in a compressed TAR can require decompressing everything
up to that file. Quickthorn reuses its position when it can read forward. Use
**Unpack** for bulk extraction.

Quickthorn shows the ISO 9660 tree and uses Joliet names when available. It ignores
Rock Ridge extensions and cannot browse UDF-only images. If an image contains
both ISO 9660 and UDF, Quickthorn shows a notice and lists the ISO 9660 files.
To extract files, enter the image and copy them out with **F5**. A directory
is limited to 65,536 records. For images over 128 MiB on a server or inside
another archive, copy the image to a local folder and open it there.

### Password-protected archives

ZIP files and 7z archives with plain headers let you see file names before
entering a password. Quickthorn asks when you open or copy encrypted contents.
A 7z archive with encrypted headers asks as soon as you try to enter it.
Quickthorn reads ZIP files encrypted with ZipCrypto or WinZip AES and 7z archives
encrypted with AES-256. A non-ASCII ZipCrypto password from an older tool
may be rejected if that tool used a legacy code page.

The password prompt masks what you type and stays open if Quickthorn rejects the
password. When a job is waiting to read an archive, **Skip encrypted files**
skips the files that need this password. If the names are encrypted too, Quickthorn
skips the whole archive. **Cancel** stops the waiting operation.
Restarting Quickthorn clears passwords, so a resumed job may ask again.

Under **Settings → Archives → Remember archive passwords**, **While the
archive is open** keeps the password until the last tab leaves the archive
and all jobs using it finish. **Until Quickthorn closes** also remembers it when
you reopen the archive in the same session. Switching back to the default
immediately clears unused passwords. Use **Forget Archive Passwords** in
**Commands** to clear the remembered passwords at any time.

Quickthorn keeps archive passwords in memory and never saves them to disk or the
OS keychain. The operating system can still capture program memory in swap
or a crash dump.

## Find, view, and rename

### Compare files and synchronize folders

Open **Commands** with **Ctrl+P** on desktop or in the terminal.

- **Compare Files by Content** (`compare.files`) compares two marked files in the
  active pane or the file under each cursor. Text differences have aligned rows
  with line numbers and previous/next change controls. Turn on **Ignore
  whitespace** or **Ignore case** to compare the same pair again. **Hex** shows
  byte offsets and highlights changed bytes. Binary files and files beyond the
  text limits open in hex automatically. In the terminal, **n/p** jump between
  changes, **w/i** toggle text options, and **h** selects hex. Use **Page Up /
  Page Down** to fetch another window and **r** to retry a failed window.
- **Compare Directory Trees** (`sync.start`) opens **Synchronize Directories**
  for the two pane folders. The left and right columns show each file's size
  and modified time. Each folder header reports its own scan count. Select
  either side of a row to see the full relative path and what would change.
  Use the middle column to choose **Copy right**, **Copy left**, **Skip** or
  **Automatic** to restore Quickthorn's proposal. Check the warning before replacing
  a newer file.
- Choose **Two-way sync** or **Mirror left to right**. Mirroring can overwrite
  newer files on the right and delete right-only entries. Set **Compare by**
  to **Content** to verify bytes even when size and date match. Files kept
  online only are then listed under **Issues** instead of being downloaded;
  compare them by size and date. **Options**
  contains the file wildcard, **Ignore dates** and timestamp tolerance.
  Select **Compare** after changing settings. This starts a new comparison
  and clears row overrides.
- One or both folders can be on a network share. Often those changes
  cannot be undone, so check the review first. Some servers and USB sticks give Quickthorn no way
  to notice that a file was replaced after your review; Quickthorn then says so and
  does not synchronize. On macOS this is the case for every folder for now.
- **All**, **Different** and **Issues** cover the whole comparison. Scroll
  continuously or focus the results and use the arrow keys, Page Up, Page Down,
  Home and End. The counts update as Quickthorn compares the folders. In the terminal,
  press **f** to cycle filters.
- The default scan continues past 125,000 entries. Memory use grows with the
  number of files and folders scanned. If a scan stops at an explicit limit
  or a path or depth safety boundary, open a smaller folder and compare again.
  A file wildcard filters results after scanning.
- Select **Preview plan**. Quickthorn counts the proposed actions, then checks paths
  and file contents even if you compared by size and date. Large plans can take
  time. You can browse results while the progress bar advances or choose **Stop**
  to cancel the preview. Neither action changes your files.
- Once the review opens, check the copy, overwrite, and new-folder
  counts for the whole comparison before choosing **Approve and apply**. The preview separates items
  that go to Trash from items that will be permanently removed. Changing the
  options or row selection, or replacing the comparison, requires a fresh preview. An
  incomplete or unreadable scan cannot authorize mirror deletions. Approved
  work runs through the job queue. In the terminal, use **c** to compare,
  **p** to preview, and **y** to approve the preview shown on screen. The
  terminal shows the keys for changing options, filtering and overriding rows.

**Escape** returns to the panes. Use **Stop** on desktop or **x** in the terminal
to cancel active comparison work.

- **Alt+F7** — find files by name (optional content search, which skips
  binary files). The cursor starts in **File name**. Use its clock button
  to open **Recent searches**. Loading one fills the fields and waits for
  you to press **Search**. Recording stays off until you enable it.
  **Aa** and `.*` beside **Containing text** control case and regular
  expressions. The same choices are available on **Advanced**.
  **Current folder** follows the active pane each time you open Find.
  Type a path in **Search in** or choose **Browse…** to use a custom folder.
  Find remembers that choice until you switch back with **Current pane**.
  Earlier results keep their original location until you run a new search.
  You can also search both panes, selected folders, or a **custom list**
  of up to 16 folders. Use **Add folder** to start a list, then browse,
  type another path, or add either pane's folder. Quickthorn flags overlapping
  folders and searches each one once. **File type**
  accepts several groups at once. **Show in pane** feeds every match the
  search collected into the active pane, not only the rows listed in the
  dialog. Each result shows its folder under its name. For positive text
  matches you can see a short excerpt from the original scan, with the
  line and column. Click **Name / folder**, **Size** or **Modified** to
  sort the collected matches. Click again to reverse the order.

  The footer shows elapsed time and keeps the final duration when you
  reopen a search. For **Containing text**, the count above the results
  tracks files processed, including files skipped during reading. The
  number found so far can grow as Quickthorn visits more folders. The estimate
  covers only known files and can change with file size or disk speed.
  Once all folders have been listed, the bar shows the overall percentage.
  Name searches count visited entries or index candidates as they arrive.

  Above the matches, **Filter
  results** narrows the matches already collected by name or path (it does
  not search again; **Clear result filter** brings them all back), the sort
  list orders them by discovery, name, size or date either way, and the
  count reads "N of M matches" while a filter is on. **‹ / ›** (or
  **PgUp/PgDn**, or the arrows past the first or last row) move between pages
  of 50. **F3** or **Preview** shows the highlighted match's text below the
  list: its full path and the lines around the matched text (only the first
  256 KB of a file are read), a notice when the file changed since the
  search, or why a folder, binary file or image has no preview, with **Open
  containing folder**. **Esc** closes the preview first; the next **Esc**
  hides the dialog.

  **Three pages: Search, Advanced, Saved.** Switching pages keeps what you
  typed and the results; the footer's Search/Stop button and status stay in
  view on all of them. **Advanced** holds the rarer criteria:

  - *Name matching* — **Text** (part of the name; `*` and `?` make it a
    wildcard), **Wildcards** (the whole name), **Exact name** or **Regex**,
    matched against **File name** or **Path below the search folder**, with
    **Match case**.
  - *Content matching* (applies when **Containing text** is set) — **Contain
    the text**, **Do not contain the text** or **Match a regular expression**,
    with **Match case** and **Whole words**. "Do not contain" lists a file only
    after Quickthorn has read all of it as text without finding the words; files it
    could not read that way (binary, not UTF-8, unreadable, over 1 GiB) are
    skipped and counted, never listed as matches. So are files that OneDrive,
    iCloud Drive or Dropbox keeps online only: Quickthorn does not download them to
    search in them. Archives kept online only are not searched either.
  - *Entries* — **Files**, **Directories** or **All**, hidden entries included
    or left out, and **Search archives** (off by default) with **Max archive
    depth** (`1`–`8`, default `2`). When enabled (or via
    `quickthorn-cli find --search-archives [--max-archive-depth N]`), Quickthorn inspects
    ZIP, 7z, TAR and compressed TAR archives, plus RAR in builds with `unrar`,
    for name, metadata and content matches without mounting them during the search.
    Search reads XZ-, Zstandard- and bzip2-compressed TAR files at the top level.
    It skips these three formats when they appear inside another archive.
    Jumping to a match, opening it in **F3** or Quick view, or copying it from fed
    results mounts the archive chain on demand.
  - *Size & modified date* — minimum and maximum size (for example `500K`,
    `10M`; both ends inclusive), and **Modified**: any time, the last 24
    hours / 7 / 30 / 365 days, **Within the last…** or **Older than…** a number
    of hours, days, weeks, months or years, or **Between dates…** (first and
    last day both included). Dates use this computer's local time zone. A file
    with no modified time never matches a date criterion; it is counted as
    skipped.
  - *Exclusions* — **Skip files named** and **Skip folders named**
    (semicolon-separated names; `*` and `?` are wildcards). **Common project
    folders** adds `.git`, `node_modules` and `target`. Skipped folders are not
    entered at all. Nothing is excluded unless you ask, and exclusions never
    count as a gap in coverage.
  - *Git ignore rules* — turn on **Skip Git-ignored entries** to skip ignored
    files and whole ignored folders. The option starts off and requires Git
    installed and `[vcs] git = true` in Quickthorn's settings. Files already tracked
    by Git stay searchable. Coverage counts each skipped file or folder once,
    without counting a skipped folder's contents. Find still searches roots
    outside local Git worktrees and shows a notice where the rules did not apply.

  Content hits show the first match as `line:column`, starting at 1. In the Find
  dialog, **View** opens the internal viewer at that source line. After **Show
  in pane**, press **F3** on the highlighted hit for the same jump. Markdown and
  CSV hits open as raw text so the line numbers match the source.

  **Edit** or **F4** opens the highlighted hit in your external editor. To jump
  to the match, choose the editor executable in **Settings → Tools** and set
  `tools.editor_line_args` via `quickthorn-cli settings` (see
  [External editor in `running-quickthorn.md`](running-quickthorn.md#external-editor-phase-6-slice-6d--clicore)
  to preview with `--dry-run`, save, or clear with `null`), or alternatively set
  `editor_line_args` under `[tools]` in `settings.toml`. Use one of these forms
  for the editor you chose.

  | Editor | `tools.editor_line_args` value |
  | --- | --- |
  | VS Code (`code`) | `["--goto", "{path}:{line}:{column}"]` |
  | Notepad++ (`notepad++`) | `["-n{line}", "-c{column}", "{path}"]` |
  | Vim or Neovim (`vim` or `nvim`) | `["+{line}", "{path}"]` |

  Each array item is one argument. Quickthorn fills in the file path, line and column
  when it launches the editor. Leave the setting unset (or clear it to `null`)
  to open the file normally.

  **Alias roots.** Search folders accept `@proj/src` and show the resolved folder
  before Start, on desktop and terminal. A remote alias requires its saved
  connection to be mounted already; Find never connects it. Invalid or changed
  aliases leave the prior search and results intact; a changed preview needs
  another deliberate Start. Successful searches use concrete canonical roots.
  Recent searches record those accepted roots; an unrepresentable native root
  reports a history-recording diagnostic rather than storing a lossy path.

  **Save search** opens **Saved searches** with the name field focused.
  **Load** fills the form and keeps the saved name ready for an update.
  **Duplicate** makes a separately named copy without changing the form.
  On wide screens all three tabs share the same results and selection.

  **Saved searches** stores concrete criteria under a name. A draft still containing an
  alias cannot be saved: replace it with the resolved folder, as the message
  requests. Refusal changes neither saved bytes nor existing results. Ordinary
  unstarted drafts remain saveable. Saving and loading only fill in the
  Search and Advanced pages: nothing runs and the results you have stay.
  Saving under a name that exists offers **Overwrite** instead of replacing it
  silently; rename and delete are on each entry (delete asks first). **Reset criteria** puts every
  criterion back to its default without touching the results. **Recent
  searches** is off by default, because it would keep the last ten searches
  you run, content text included; **Remember recent searches** turns it on
  (setting `[find] record_recent_searches`) and **Clear history** turns it
  off and forgets the list. If the saved-searches file cannot be read or
  written the page says so and saving fails until that is fixed.

  **What the status says.** While running: "Searching…" with hits and items
  scanned. When it ends: **Complete** (everything the criteria allow was
  searched), **Finished, some items skipped** or **No matches, some items
  skipped** (a note says what was not searched, by reason, and **Skipped
  items** lists them a page at a time), **Stopped** (you stopped it; the
  matches so far stay), or **Failed** with the cause and **Retry**. If
  refreshing the rows fails, the dialog says the results may be out of date
  and offers a retry. Searches that use the index show **Index results** and
  the [source and coverage notes](#search-names-with-the-system-index). If a
  folder cannot be read, Find names it in the notes and searches the other
  folders.

  **Leaving the dialog never ends the search.** **Close**, the **×** in the
  header, **Esc** and **Alt+F7** again all hide the dialog: the search keeps
  running, and its criteria, results, highlighted match and scroll position
  stay. While a search is hidden the status bar shows where it stands (for
  example "Find: Searching… 12 hits · 340 scanned") with **Reopen** and, while
  it runs, **Stop**; **Alt+F7** or the toolbar's **Find files** reopens it
  too. A search stopped this way reopens labelled **Stopped**, with the
  matches it found so far. To end a search for good, use **Discard search…**
  in the dialog's footer: it first says what goes — the search and its
  results in every pane that shows them — and only removes them after you
  confirm. Your criteria stay for a new search. If Jump, Show in pane, Stop
  or Discard fails, the dialog stays open with the reason and **Try again**.
  This is a deliberate change from earlier versions, where **Esc** cancelled
  the search and dropped its results; the deviation is recorded in
  [tc-migration.md](tc-migration.md). The terminal UI is unchanged:
  **Esc** there still cancels the search.

  **A pane showing find results** gets its own strip under the tab bar:
  "Find results · *query* · N matches", the searched folder on the line
  below, **Edit search** (reopens the dialog on its Search page with the
  search, criteria and results it kept) and **Close results**. Close results
  returns that tab to its own folder — same folder, highlighted file,
  selection, filter, sort and Back/Forward history as before — without
  closing the tab or ending the search (another pane can still show it, and
  Reopen still has it). It works on the pane you click even when the other
  pane is active, and leaves the active pane where it is. In a narrow pane it
  shrinks to an **×** named "Close find results"; **Commands** also has
  **Close Find Results** for the active tab. From the keyboard, **Shift+Tab**
  from the file list walks up through the pane's controls to the strip's
  buttons; **Tab** on a strip button moves focus on to the next control
  instead of switching panes. If it cannot close (for example
  the tab was closed first), the pane says why, with **Dismiss**. While
  results show, the breadcrumbs read "Find results: *query* in *folder*",
  each row shows the file's name with its folder (relative to the searched
  folder) in a separate **Location** column, and the results work like a
  file list: click a header to sort them (they start in the order they were
  found; matches found after a sort are added at the end until you sort
  again), and mark them with **Insert**, **Space**, **Num +**/**Num −**,
  **Num \***, **Ctrl+A**, **Shift**+arrows, the row checkboxes or
  Ctrl/Shift+click. **F3** views the highlighted match; **F5** copy,
  **F6** move, **F8** delete, **Alt+F5** pack and **Ctrl+M** multi-rename
  act on the marked matches
  (from all their folders), or on the highlighted match when none is
  marked; multi-rename renames each file in its own folder. The pane footer
  counts the marked matches. Copy to the clipboard and drag work on one
  match at a time. Find results cannot be filtered or refreshed: the filter
  button and the pane's Refresh are disabled (the strip says so), filter and
  Refresh keys and Commands entries (**Ctrl+R** included) show the reason in
  the status bar instead of acting, and the folder menu's Refresh is
  disabled with it. To update the results, **Edit search** and search again;
  to refresh the folder, **Close results** first. The folder's own sort,
  filter and selection wait underneath and are back after Close results.

  **Find limits.**
  - A folder listed twice, or inside another listed folder, is detected by
    its path: ignoring letter case on Windows local drives and exactly
    elsewhere. Two paths that reach the same folder through a symbolic link
    or junction are not recognised and are searched separately.
  - "Hidden" means what the folder's own listing marks hidden (the Windows
    hidden attribute; a leading dot on macOS, Linux and SFTP). A place that
    cannot say is treated as not hidden; Quickthorn cannot report "unknown".
  - **Between dates…** uses the computer's local time zone only; other zones
    are not offered.
  - Content search reads at most the first 1 GiB of a file and skips files
    that look binary (a NUL byte in the first 8 KiB), are not valid UTF-8 or
    cannot be read; they are counted under the skipped items.
  - Archive search is bounded for safety: nested archives stop at **Max archive
    depth** (default `2`, maximum `8`), member content scanning caps at 16 MiB
    per member, total uncompressed archive bytes cap at 128 MiB per archive,
    and an expansion-ratio guard (100× past 1 MiB) stops bomb-like streams.
    Encrypted, corrupt, or truncated archives are skipped and reported in the
    coverage notice and **Skipped items** rather than silently ignored.
  - The dialog's automated native tests run on Linux only. On Windows the
    behavior was checked by driving the running app; macOS is not covered.
- **F3** opens the internal viewer. Desktop shows rendered Markdown, a
  window of CSV or TSV rows and columns, or a scrolling PDF. Table controls
  move through rows and columns or jump to a numbered row. In a PDF, scroll
  in either direction or use the page controls to move or jump. The page
  indicator follows the viewport. A PDF that cannot be rendered shows its
  document summary; on macOS that is every PDF for now. Use **Text** or **Hex**
  for the original file, and **Auto** to return to the preview.
- Desktop **Ctrl+F** opens F3 search in text mode. Enable **Regex** to use
  a regular expression on each line. **Match case** controls case sensitivity,
  **Wrap around** allows one boundary crossing, and **Enter** and
  **Shift+Enter** move through matches. Invalid or oversized patterns are
  reported before the search starts. **Ctrl+G** jumps to a one-based line.
- **Ctrl+Q** opens Quick View in the inactive pane and follows the cursor.
  A file kept online only (OneDrive, iCloud Drive, Dropbox) is not downloaded
  just because the cursor is on it. Press **F3** to download and view it.
  Thumbnails and image columns stay empty for such files. Linux does not mark
  them, so Quickthorn cannot tell them apart there.
  **Ctrl+Shift+Q** or the expand icon fills the Quickthorn window with the current
  preview. **Alt+Enter** toggles its size while the preview has the keyboard; in
  the file list it opens Properties.
  **Esc** returns to the split with the same file and mode, and puts the
  keyboard back where it was: in the preview or in the file list. An active
  search field takes the first Esc. To jump in a PDF or table, edit **Page** or **Row**
  and press **Enter**.
  To read the preview without expanding it, press **Tab** (or click it). The
  arrow keys, **PgUp**/**PgDn**, **Home**/**End** and **Space** then scroll the
  preview, and the file list keeps its place. **N** and **P** move to the next
  and previous row and stay in the preview, so you can skim a folder with
  **PgDn**, **N**, **PgDn**, **N**. **Tab** or **Esc** returns to the file list. In
  a table or a Git diff, **PgUp**/**PgDn** at the edge load the rows beyond it;
  in a table, **Left**/**Right** do the same for columns. To switch to the other
  file pane, close Quick View first with **Ctrl+Q**.
  With the preview body focused, press **T** for Text, **H** for Hex, or
  **A** to return to the preview. **Ctrl+Shift+F** opens its search and
  **Ctrl+G** jumps to a line. **Ctrl+F** still focuses the active pane filter.
  Moving the cursor preserves the search draft and cancels the previous
  file's search and PDF preview.

  | Desktop Preview | Files |
  | --- | --- |
  | Formatted document | Markdown (`.md`, `.markdown`) and PDF (`.pdf`) |
  | Structured config | `.env`, `.env.*`, `*.env`, and `env*` / `*.env*` variants ending in `.example`/`.sample`/`.template`/`.local`/`.development`/`.dev`/`.production`/`.prod`/`.staging`/`.test`/`.dist`/`.default` (for example `deploy.env.example`), `.ini`, `.cfg`, `.conf`, `.properties`, and `.editorconfig` — sections, comments, aligned keys and unmasked values (capped at 1 MiB / 4,096 items; falls back to highlighted raw **Text** when larger or malformed) |
  | Formatted JSON / JSONC / XML | `.json`, `.jsonc`, `.json5`, `tsconfig*.json`, and `.xml` — indented and highlighted (capped at 1 MiB / 8,192 lines / depth 64; falls back to raw **Text** when larger or invalid). `.jsonl`, `.ndjson`, `.svg`, and `.plist` stay raw highlighted text. |
  | Table | `.csv` and `.tsv`, with row and column navigation |
  | Image or image metadata | PNG, JPEG, GIF and WebP, detected from the file contents |
  | Document information | `.doc`, `.docx`, `.xls`, `.xlsx`, `.ppt`, `.pptx`, `.odt`, `.ods`, `.odp` and `.epub` |
  | Text with syntax highlighting | Over 50 developer extensions (Rust, Python, JS/TS/JSX/TSX, JSON/JSONC/JSON5/JSONL, TOML, YAML, INI/env/properties, HTML/XML/SVG/PLIST/CSS/SCSS/Less, C/C++, Go, Java, Kotlin, C#, Swift, Zig, Ruby, PHP, Lua, Perl, Shell/PowerShell/Batch, SQL, GraphQL, Protobuf, Terraform/HCL, Nix, Docker, Make, `.log`, `.diff`/`.patch`, Markdown), exact filenames (`Dockerfile`, `Makefile`, `GNUmakefile`, `Justfile`, `CMakeLists.txt`, `Cargo.lock`, `.gitignore`, `.dockerignore`, `.editorconfig`, `.npmrc`, `CODEOWNERS`), compound patterns (`Dockerfile.*`, `*.dockerfile`, `*.mk`), and extensionless files with a `#!` shebang |
  | Other files and extensionless files | Automatically detected text or hex |

- The terminal viewer also renders Markdown, structured config files (`.env`/INI/properties), formatted JSON/JSONC/XML, and CSV or TSV tables, and highlights syntax spans on every supported developer file type. In F3, use **Up** and **Down** or **Page Up** and **Page Down** to
  move through the document. In a table, **Left** and **Right** move between
  columns. **T** opens Text, **H** opens Hex, and **A** returns to automatic
  preview.
  In terminal Quick View, use **Alt+T**, **Alt+H**, or **Alt+A** for those
  modes. Use **/** to open F3 search and **Alt+R** to toggle Regex in the
  search field. Invalid or oversized patterns leave the field open and show
  the reason in the viewer status.
- **Ctrl+M** — multi-rename with live preview; a completed apply can own the
  same global **Ctrl+Z** undo step as every other file job.

### Search names with the system index

A system index is a list of file and folder names kept by your computer or a
separate tool. Find (**Alt+F7**) can use that list for supported name searches
in covered local folders.

On the desktop **Search** page, open **Search method**. **Auto** is the default when you have no saved preference.
It uses an available index for covered folders and scans the rest. Choose
**Search folders** to scan directly. If the index fails or reaches its candidate limit, Auto
scans that folder and keeps the matches already shown. **Index only**
requires coverage for every folder and reports incomplete results if it
reaches the limit. To change the default, open **Settings** > **General** >
**Search** and set **Fast name search with the system index**.

**Maximum depth** applies to all methods. Leave it blank for all levels.
Enter **0** for the selected folder’s own entries or **1** to include the
next level. Auto scans the folder directly at depth zero. Index only checks
each candidate’s depth even if the index returns deeper paths. On Windows,
**Current drive** fills in the active drive as a custom search location.

- On **Windows**, run Everything 1.4.1 or a later 1.4 release and wait for its
  database to load. Quickthorn can confirm coverage for indexed NTFS drives.
  Everything can omit excluded files and folders, and its **Match Diacritics**
  setting can affect matches for accented names.
- On **macOS**, Spotlight uses the built-in `mdfind` tool and needs indexing
  enabled for the volume. It can omit hidden files, system locations and
  folders excluded in Spotlight Privacy. It never looks inside a folder whose
  name starts with a dot, so Quickthorn searches those folders directly.
- On **Linux**, install `plocate` or `mlocate` and have a readable database
  built by `updatedb`. Quickthorn looks for `plocate` first. The `PRUNE*` settings
  in `/etc/updatedb.conf` can exclude paths, folder names and file systems.

Find shows the source, how fresh it is and what it may have missed. Everything
and Spotlight show **live**. Locate shows when its database was last updated.
Quickthorn checks each hit against the current files and search criteria. The index
can still miss new, renamed or excluded entries. Choose **Search folders
instead** to run the same search directly. In the terminal, focus **Search
method** and press **Space** to cycle **Folders**, **Index when possible** and
**Index only**. Press **w** with the finished index results focused to search
folders instead.

For content, regex, path matching or archive searches, use folder search.
**Go to** and filename quick search never query the system index.

Scripts can check availability and coverage for a folder and require the index
for a single search.

```sh
quickthorn-cli find index-status --root . --json
quickthorn-cli find --root . --name "*.log" --index require --json
```

With `--index require`, Find returns an error if it cannot start an index
search for every requested folder. Check the result's coverage even when
the search starts successfully. Use `--index off` to search folders directly.

### Renaming one item, and renaming many

**Shift+F6** (or **Rename** in the row's context menu, or the command palette)
renames **one** item **inline**: the row's filename cell becomes an editable
field, prefilled with the whole basename, with the part before the final dot
selected — so `report.pdf` opens with `report` selected and `.pdf` still
editable. Directories, extensionless files, and names that are only a leading
dot (`.bashrc`) open with the whole name selected instead. The editor stays
inside the filename cell, so long names scroll within the row rather than
resizing it, and it works the same in either pane.

- **Enter** submits the rename (once — key repeat cannot queue a second one)
  and never activates or launches the file. **Escape** cancels and writes
  nothing. Typing edits; the usual text-editing shortcuts stay with the text.
- An unchanged name closes the editor without queueing a job. An invalid name,
  or one that already exists, is refused **with the draft still on screen** and
  an inline error, so the text is never lost.
- A rename that collides only when the job reaches the queue asks through the
  normal conflict card; Quickthorn never overwrites implicitly.
- After a successful rename the current row follows the item into its new
  sorted position, and **Ctrl+Z** undoes the rename like any other file job.
- Clicking another row, scrolling the edited row out of view, or switching pane
  or tab **suspends** the draft instead of committing or discarding it. A
  **Resume rename** / **Discard** banner keeps the text until you decide. Only
  one draft exists at a time; starting another rename asks you to resolve the
  parked one first.

**Ctrl+M** opens a batch preview for the marked files, or for the file under
the cursor if nothing is marked. Check **Old name**, **New name**, and
**Status** before applying. Quickthorn submits the changes as one job, which can be
undone with **Ctrl+Z** after it completes.

- Use `[N]` for the name without its extension, `[E]` for the extension, and
  `[C]` for the counter. An empty mask keeps each original name before Search
  and Replace run. **Regex** enables patterns and capture references such as
  `$1` in Replace. `[C]` works in Replace too.
- `[P]` inserts the immediate parent folder name. Slice a name, extension, or
  parent by character, starting at 1. `[N1-5]` takes the first five characters,
  `[N3-]` starts at the third, and `[N-4]` takes the last four.
- `[YMD]` and `[hms]` insert the local modified date and time in compact form.
  `[Y]`, `[M]`, `[D]`, `[h]`, `[m]`, and `[s]` insert individual parts.
  `[exif.date]`, `[exif.ymd]`, `[exif.width]`, `[exif.height]`, and
  `[exif.camera]` read image fields only when the mask uses them. Missing image
  data expands to empty text and appears as a note on that preview row.

On desktop, insert **Folder**, **Date**, **Counter**, **Name** and **Ext** at
the cursor in **Name pattern**. **More** offers slices, times and image fields.
Try `[P]_[YMD]_[C].[E]` with **Digits** set to 3 to get names such as
`Reports_20261210_001.txt`. **Date format** changes the modified date in the
pattern. Use **Find and replace** to edit part of each name.

**Changes** shows ready rows. **Issues** shows conflicts and invalid names.
Click a new name to correct it, then press **Enter** to keep it or **Esc** to
cancel the edit. The other names still follow your rules. **Clear edited names**
returns to the rules. **Reset** clears the whole draft. The **Rename** count
covers the entire selection, even when filtered. Resolve every issue first.

Use **Presets**
to load saved rules, or enter a name and click **Save preset**. Saving to an
existing name replaces its rules. To delete one, select it (this loads its
rules) and click **Delete preset**. In the terminal, open it with **Ctrl+M**
or, where the terminal sends Ctrl+M as Enter, through the command palette
(**Ctrl+P** in the default keymap). Use **F2** for presets (**Del** deletes
the highlighted one), **F3** to save, **F7** for tokens, **Tab** to move
between fields, and **F9** to apply.

**Edit names…** (terminal **F4**) opens the proposed names in your F4 editor,
one UTF-8 basename per line. Keep each line in its original position, save the
file, then choose **Reload edited names** (terminal **F5**). To return to the
mask, use **Clear edited names** (terminal **F6**). Apply waits for image
metadata and requires a complete list of valid, non-colliding names.

From the CLI, use a mask, a saved preset, or a file containing one UTF-8
basename per path argument. Keep the line order the same as the path order.
The `presets list`, `presets load NAME`, and `presets delete NAME` commands
manage the same preset store as the interactive tools.

```text
quickthorn-cli multi-rename presets save numbered --mask '[N]_[C].[E]'
quickthorn-cli multi-rename --preset numbered photo.jpg picture.jpg
quickthorn-cli multi-rename --names-file names.txt photo.jpg picture.jpg
```

## Connections and network locations

Use **Alt+F1** for the left pane or **Alt+F2** for the right. **Locations**
shows drives, managed folders, saved network locations and other connected
folders. Type to filter or paste a server address. Arrow keys move the
highlight and **Enter** opens the selected place. Opening this menu reads
cached locations and starts no network search.

Choose **Browse network** to see saved locations, connections from this session
and nearby servers together in the current tab. **Find nearby servers** starts
discovery. Use **Refresh** to search again. A machine offering both SMB and
SFTP appears once. Open it for Windows shares and look under **Other ways to
connect** for SFTP. If the share list is restricted, use **Sign in** or
**Enter share name**. The address and actions belong to the selected share.

Use **Esc** or **Back** to return. File operations are available once you
open a folder. The other pane and the other tabs keep their locations.

If a server exposes an endpoint with more than one mount instance (for example a
per-session and a system-wide mount of the same share), Enter opens a bounded
**mount choice** dialog naming each candidate's root and label instead of picking
one — only the chosen mount is opened or disconnected; siblings are untouched.
Protocols Quickthorn cannot browse or connect directly (NFS, AFP, …) show their
own capability reason and a **Copy address** action, never a **Connect** button
that would silently fail.

Choose **Connect…** to set up a location in the invoking pane. Paste a path
in **Server or shared folder**. A Windows share path selects SMB, and a
server URL selects its protocol. With a bare name, choose **Windows shares**
or **SFTP**, or select another connection type. Quickthorn waits for your choice.

Use `ftps://files.example.org` for explicit TLS on port 21. Choose implicit
TLS for servers that require it, usually on port 990. Copied implicit TLS
addresses start with `ftps-implicit://`. For WebDAV, paste
`https://cloud.example.org/remote.php/dav/files/alice/` or use `davs://`.
Choose the bearer option if your server expects a token instead of a password.
Enter secrets only in the sign-in prompt. Quickthorn verifies certificates and
stops on failure. Selecting `ftp://`, `dav://` or `http://` sends both
credentials and files in clear text. Check the **Unencrypted** warning before
connecting. A saved shortcut keeps the protocol and folder. Remembering the
secret in the OS keychain requires separate consent.

In the terminal connection form, press Space on Protocol to cycle through
the choices. On Sign in, Space switches the FTPS mode or cycles through
HTTPS and HTTP with a password or bearer token. Check the port after switching.

FTP uses passive data connections. For both FTP and WebDAV, keep enough local
space for a temporary copy of each file you upload. The server must allow
a temporary sibling and a rename. A server may refuse replacement.

Paste `sftp://user@host:2222/path`, `smb://host/share`, or `\\host\share` to fill the
editable fields automatically, or enter a bare host and choose the protocol.
Switching protocol keeps each draft. Errors leave your entered fields intact.

Open the folder for this session, then use **Save in Locations** to keep a
shortcut. To save without opening, choose **Save only**, enter a name and
press **Save**. **Connect at startup** is optional. Saving a shortcut never
grants permission to store a password.

**SFTP:** enter the username; **Port** and **Starting folder** sit directly in the
address-first form (there is no empty Advanced disclosure). Connect asks before
trusting an unknown host key, showing its host, port, algorithm and complete
fingerprint. A changed host key is refused and there is no accept-any-key shortcut.
**Remember password** starts unchecked: you can sign in for this session without
storing anything, and the password reaches the OS keychain only after a successful
sign-in. A rejected password and a failed keychain write are separate messages.
Passwords are never saved in the connection file. Once connected, browse and copy
with the same panes and queue as local disks. On writable files, use
[F4 to edit and save back](#external-editing-with-f4).

**NAS / SMB:** browse a server through its Network/Server route (above), even when
one of its shares is already mounted, or enter a share manually from setup. Each
share connects independently: opening Public
cannot reuse Storage on the same server. Back returns from the Server route to
the Network route.

Quickthorn matches the complete server and share from OS mount metadata. Friendly labels,
local mount-folder names, and similar hostnames do not prove a match. A mount with
unknown endpoint metadata remains openable as a Location, but cannot satisfy an explicit
SMB connection request. Readable addresses such as `smb://nas.local/Team Files` are
separate from display names and the escaped URL used by the OS.

SMB credentials and mounts belong to the OS. On Linux desktop, connection can show the
GTK/GVfs login dialog; `quickthorn-cli smb-assist --open` can prompt in its terminal.
**Connection details** let you copy the command without running it. Success requires
the exact share to appear as a network Location before Quickthorn opens it. Failure leaves
the pane in place. Startup remount uses a short silent OS request without a login dialog.

**Disconnect** acts only on the selected eligible mount and keeps its saved shortcut.
Forgetting a shortcut is separate from disconnecting. Busy, denied, timed-out, or changed
mounts show an error instead of claiming success; Quickthorn never forces an unmount. If a
queued job is using the mount, Disconnect refuses and links to that queue item instead
of interrupting the transfer.

**Saved shortcuts.** In Locations, choose **Manage saved locations** below
**Trash** or use the menu beside a shortcut. In Network, choose **Manage**
beside Saved locations. Select a record to see the address, sign-in
status and startup preference. **Edit location** lets you change its name
and address together. **Save** updates the same record. **F2** renames the
selected shortcut. **Forget shortcut** removes it and its startup preference.
Live connections, files and system sign-in stay in place.

**While a connection runs.** You see the real stage (verifying the server,
waiting for system sign-in, locating the mount…), never a fake percentage.
**Cancel** stops work Quickthorn can stop; **Stop waiting** is for an OS sign-in window
Quickthorn cannot close — it abandons your open request, says the system window may
remain open, and a mount that arrives later appears in Locations without
hijacking a tab you have since moved or closed. Outcomes are reported separately:
**Connected but not saved** lets you **Retry save** (which does no network work)
or continue without saving, and a start folder you cannot open offers **Choose
folder** or **Retry listing** without asking for your password again. **Save
only** stores the shortcut without connecting.

This release is verified on Linux; Windows and macOS compile and are unit-tested,
but no Windows or macOS runtime is claimed here. Disconnect supports the mounts
each platform actually exposes and states a reason instead of forcing an unmount.
Linux share browsing needs GVfs SMB support, and disconnect supports GVfs shares,
not kernel/privileged mounts. Windows browsing uses the OS network service; disconnect
supports exact mapped drives, not device-less UNC connections. macOS can disconnect a
selected SMB mount but cannot enumerate shares safely; use known shares or manual entry.
Known mounted and saved shares stay usable when browsing is unsupported or fails.

Locations shows mounted and saved entries immediately and reads cached discoveries.
Opening the switcher starts no network browse. Late arrivals and removals update the
open switcher and the Network pane’s Nearby servers section; partial discovery errors do not hide
useful rows — a completed-empty round, a filter with no matches, and an unavailable
helper each show their own message rather than collapsing into one "nothing found".
SFTP discoveries prefill setup without saving or connecting; SMB discoveries appear as
Nearby rows you drill into via Browse network. AFP, NFS, and Windows Publication
Services computer rows give OS-mount advice. WebDAV, secure WebDAV, and FTP say
**Use external client** without launching one. Device-info may improve a label but
never adds its own row. Discovery never mounts, logs in, saves, or reconnects
automatically.

Location reachability and action are separate. **Available** means the cached drive
inspection succeeded, **Unavailable** means it deterministically could not access
the network root, and **Unknown** means there is no conclusive cached fact—it does
not mean offline. A mounted Location opens; a saved disconnected connection offers
Connect.

An SFTP pane chip uses the saved nickname, or `user@host[:port]` for a direct
connection. Network and SFTP chips use a remote accent. Desktop discovery repeats one
bounded DNS-SD + IPv4 local-link WS-Discovery probe; `quickthorn-cli discover` performs one
probe and exits. `quickthorn-cli smb-assist HOST SHARE` prints the same validated plan without
launching anything; `--open` runs the Open sequence and succeeds only when a matching
network Location is listed (otherwise it exits non-zero with the typed reason). A known
remote tab that cannot open stays **Unavailable** on that destination. It does not
become a local folder at the same path, and Quickthorn never invents listing rows — an empty
last-loaded cache is a valid empty pane. Local invalid paths and a corrupt session file
still open on the usual safe local root. Local and catalogue tabs become usable without
waiting for remotes. Opted-in reconnects run in the background through the attempt
coordinator; a live remote listing appears only after that provider is ready. There is
no stack of startup login windows: one dismissible count summary, with per-record
reasons and **Sign in** in Saved connections and Settings → General. A missing
credential is an invitation, not an error. Deliberate Disconnect stays until you
Connect again. SFTP can resume a byte-exact copy through its existing provider retry;
**Stop retrying** is addressed by that attempt and names the affected jobs (ordinary
job Cancel stays job-scoped). It also ends a connect that is already running. A server
that accepts the connection but stays silent fails after 30 seconds, or after two
minutes during sign-in. Flagged SMB rows offer an explicit OS remount and show
the job's actual failed or attention state — they do not promise offset resume. Live
reconnect/status chrome remains later work.

## Settings and keymap

**Ctrl+P** opens the command palette (fuzzy search over every command you can
run from it, with its live chords). With an empty search, commands you ran from
the palette this session come first, then commands with a shortcut. Internal
plumbing and commands that need arguments the palette cannot ask for are left
out; typing a command id still finds a command by id. From the palette, open **Settings** — a five-section overlay
(Appearance, Keymap, Tools, Version control, General) with sidebar search — for theme, keymap
rebinding, editor/viewer defaults, panel defaults, and trash/delete
confirmation.

In the terminal, **Settings → Appearance** also has **Style**, **Accent
color** and **System dark theme**. Press **Enter** to change the focused one
and **0** to reset it; on Accent color, press **c** to type a color code.
**Modern** and a custom color need 24-bit color (true color). Without it, a named
accent uses the nearest basic terminal color. With the **System** theme, the
terminal keeps its own colors, so neither Style nor Accent color changes
them. Settings says so beside the control. **System dark theme** is used by the
desktop app.

**F1 opens Keyboard Help**, a searchable reference projected from the active
command registry and keymap. It includes every command, all alternate bindings and
unbound commands. A binding changed in Settings appears when you close and
reopen Help; there is no separate shortcut list that can drift.

Its **Favorites picker** section shows the keys for changing views, folding and
moving between groups, and the live scoped Copy selection here / Move selection
here bindings (F5/F6 by default). They apply only while
the picker owns keyboard input, separately from the ordinary workspace actions.

Search Help or the palette for *project places*, *favorites*, *bookmarks* or
*hotlist* to find **Reload Project Places**, **Show Project Places File** and
**Add Project Place to Favorites**. These commands have no default bindings;
use the existing picker, menus and palette. See [Project places](#project-places)
for shared files and their safety rules.

Help leads with the action name and its keys:

- **Categories** down the left — All commands, Files, Navigation, Panes,
  Selection, Tabs & history, Locations, Interface — always in that order.
  Picking one narrows the list without clearing your search. In a window
  narrower than 1000px they collapse into a **Category** selector above the
  results.
- **Search** matches the title, the command ID, the category and every live
  chord. `Ctrl + U` and `Ctrl+U` find the same binding. **Clear search** drops
  only the query; **Reset filters** also clears the category and the checkbox.
- **Without shortcuts** lists the commands that have no binding yet. They read
  “No shortcut” — they still work from the palette and the menus.
- The chevron on a row opens **Details**: the stable command ID, the registered
  category, and **Customize this shortcut…**, which opens Settings → Keymap
  with that exact command already selected. **Back to Keyboard Help** returns
  you to the same search and category, with the new binding shown. Opening a
  row's details never runs that command.

If the registry cannot be read, Help says so and offers **Retry** rather than
showing an empty list that looks like "you have no shortcuts".

The **live keymap reference** is generated from whatever map is in effect:

```bash
quickthorn-cli keymap list
quickthorn-cli keymap list --query copy
```

Presets include Quickthorn’s default TC-friendly map and a vanilla-TC overlay. Bindings
are data — rebind anything you need.

Settings → Tools stores **Open created file in editor** (default for Shift+F4,
scriptable as `tools.open_created_file_in_editor`), **F3 Wrap**, and **Quick
View Wrap** separately. The wrap values are scriptable as `viewer.wrap_f3` and
`viewer.wrap_quick_view` through `quickthorn-cli settings set`. The **Wrap**
button above the text in F3 and in Quick View changes the same saved values.

Under **Remote and archive editing (F4)**, **Save changes to remote files and
archives** controls whether Quickthorn asks before saving back.
**External edit size limit (MB)** uses 1,048,576 bytes per MB. See the
[CLI settings guide](agent-settings-guide.md#remote-and-archive-edits) for the
corresponding keys.

### File colours

Use rules to spot archives, large files or recent changes by their name colour.
Quickthorn tries rules from top to bottom. The first enabled rule that matches wins.
All conditions on a rule must hold. Within the name condition, any whole-name
pattern or extension can match. For example, `*.tar.gz` matches a full name
and `zip` matches the last extension. Both ignore letter case. A rule with
no conditions can go last to colour everything else.

A rules file holds up to 128 rules and up to 64 KiB. All rules together can
use up to 256 whole-name patterns, each up to 255 characters.

The nine slots are red, orange, yellow, green, teal, blue, purple, pink and
muted. The theme sets the exact shade. Terminals without colour
support show the usual text.

In the terminal, open **Settings → Appearance**, choose **File colours** and
press **Enter**. Press **A** to add a rule, **Enter** to edit it, **Space** to
turn it on or off, or **Alt+↑/↓** to change its place in the list. In the
edit form, **Enter** applies the rule to your draft. The active pane preview
shows what your draft matches. Press **Ctrl+S** to save.

In the desktop app, open **Settings → File colours**. Choose **Add rule**, or
edit, reorder and turn off the rules in the list. The preview shows which rule
decides the colour of each visible file. Choose **Save rules** when it looks right.

**Size and age.** Size conditions apply to files. The minimum includes the
stated size and the maximum excludes it. Use units like `MB` for decimal sizes
or `MiB` for binary sizes. Age counts from the last modification time. Newer
than `1h` means less than one hour old. Older than `30d` includes exactly 30
days. Use `m`, `h`, `d` or `w`, from one minute through 3,650 days.
An unknown modification time fails both age conditions. A future modification
time counts as age zero. When an age could change a visible row's colour, the
terminal pane refreshes at the next relevant whole minute. Timed colour
updates happen at most once a minute and only when a colour could change.

**Attributes.** In this table, a stated test yields **Yes** when it holds and
**No** otherwise. **Unknown** matches neither Yes nor No. Leave the condition
unset to accept any value.

| Where the entry is | Hidden | Read-only | System | Executable |
|---|---|---|---|---|
| Local Windows | Hidden attribute is set | Read-only attribute is set | System attribute is set | Unknown |
| Local Unix | Name starts with a dot | No write bit is set | Unknown | A file has at least one execute bit |
| SFTP | Name starts with a dot | No write bit is set, if permissions are available | Unknown | A file has at least one execute bit, if permissions are available |
| Archive | Name starts with a dot | Unknown | Unknown | Unknown |

If the SFTP server omits permissions, read-only and executable are unknown.
Unix and SFTP read-only describe permission bits. Access control lists and
read-only mounts can still affect whether you can write. On Windows, use an
extension such as `exe` to colour programs.

**Which colour you see.** Selection text comes first, then Git ignored dimming
when **Dim ignored files** is on, then the rule colour, then the usual colour
for that entry type. Rules affect the name and extension text. A hidden file
shown in the pane can still look dim even when a rule colours it. The parent
entry (`..`) keeps its usual colour.

If `file-colors.toml` is broken, Quickthorn reports the problem and browsing continues
without rules. Open **File colours** in terminal Settings for the file path and
error. After fixing the file, press **Ctrl+R** there to reload it. To replace it
with a new set of rules, press **R** to allow replacement, then save your draft
with **Ctrl+S**. See the [CLI examples](agent-settings-guide.md#file-colour-requests)
for checking a rules file or previewing a folder.

### Version control

Turn on **Git integration** or **SVN integration** in **Settings → Version control**.
In terminal Settings, press **Ctrl+G** for Git or **Alt+G** for SVN. If Quickthorn
shows **Not installed**, install the provider's command-line client and restart Quickthorn.
For TortoiseSVN, select **command line client tools** in its installer.
Scripts and agents can use `quickthorn-cli settings set vcs.git true` or
`quickthorn-cli settings set vcs.svn true`.

From a project folder, choose **Git Changes** or **SVN Changes** under
**Tools → Version control**. In the terminal workspace, press **Ctrl+G** for Git
or **Alt+G** for SVN. The view covers the whole worktree or working copy,
including changes outside the open folder.

- **Git.** The columns show staged and unstaged changes independently.
- **SVN.** The columns show file or directory status and property status
  independently. `D` means scheduled for deletion, `!` means missing or
  incomplete, `X` marks an external, and `K` marks a local lock token. The
  view labels tree conflicts and switched paths.

Press **Enter** on a file to reveal it in the pane that opened the view.
Use **Refresh** (**Ctrl+R** on desktop or **R** in the terminal) to rescan.
SVN opens and refreshes offline. Choose **Check server** (**C** in the
terminal) to see out-of-date paths marked with `*`, current lock owners, and
the time of the check. Paths that are out of date or locked on the server also
appear when you have no local changes to them. Their Content and Properties
columns are blank.

**SVN pane badges** appear when SVN integration is enabled. Files and folders
use the same colors as Git. Blue `N` means unversioned. SVN `R` means replaced
and appears in amber. Hover a badge for content, property or tree conflict
details. The scan reads local status and the badge position applies to both providers.

**Git markers** appear beside names in local worktree panes when
**Settings → Version control → Git integration** is on. The first position is
staged and the second is unstaged. A blank position means no change on that side.
`M` means modified, `T` type changed, `A` added, `D` deleted, `R` renamed,
and `C` copied. Pane badges use blue `N` for untracked, green `A` for added,
amber `M` for modified, violet for rename or copy, red `D` for deleted,
red `!` for a conflict, and muted `I` for ignored. A muted `+N` counts
changed descendants of a folder. An entirely untracked folder has its own `N` badge. The pane header shows the branch and scan state. Stale markers may
be out of date. Turn on **Dim ignored files** in the Git settings to mute
ignored entries, or run `quickthorn-cli settings set vcs.git_dim_ignored true`.

#### Git diffs, file history and blame

With Git integration on, Quickthorn shows what changed in a file without leaving the
file manager. It reads the committed and staged versions from Git and compares
them in Quickthorn's own comparison view; it never changes your files or the index.

- **Diff a change.** In **Git Changes**, press **F3** to compare a row's unstaged
  change (index → on disk), or **Shift+F3** for its staged change (HEAD → index).
  On a file with only one kind of change, **F3** opens that one and
  **Shift+F3** reports that there is no other change to compare. The two sides are labelled
  *HEAD*, *Staged* or *On disk*; an added or deleted file compares against an
  empty side. The ignore-whitespace and Hex options work as for other
  comparisons. A version above 32 MiB reports the limit instead of comparing.
- **Quick View diff.** With Quick View open on a changed file, choose
  **Staged** or **Unstaged** above the preview, or run **Git: Quick View Diff**
  from **Commands** (`Ctrl+P`) to step through file → staged → unstaged. Choose
  **File** to see the file again. Files without Git changes show the normal
  preview.
- **File history.** Run **Git: File History** from **Commands** on the file under
  the cursor. It lists the commits that changed the file, newest first, 50 at a
  time, following renames (a renamed commit shows both paths). **Enter** opens
  the file as it was at that commit; **F3** compares it with the parent commit.
- **Blame.** In File History, choose **Blame 40 lines** (press **B** in the
  terminal) to see the commit, author and date of each line, starting from the
  line you choose. **Next lines** (**N**; **P** goes back in the terminal) moves
  the window. **Stop** cancels a running blame; in the terminal **C** stops or
  closes it. Blame runs only when you ask for it.
- **Browse a Git revision.** Run **Git: Open Revision** from **Commands** inside
  a local Git worktree to pick a branch, tag, recent commit, or type any Git
  revision (such as `HEAD~3` or a commit SHA). Quickthorn opens that revision
  read-only in the opposite pane, landing on the same relative folder if it exists
  at that commit (or the repository root otherwise). The pane header shows the
  requested ref, short commit SHA, and a **Read-only** indicator. Opening a
  branch pins the pane to its commit at open time — later commits on that branch
  never shift the view or a restored session. You can view files (`F3` /
  `Ctrl+Q`), copy files out (`F5`), search (`Alt+F7`), and run **Compare
  Directories** (`Shift+F2`) across two revisions from the same repository
  without reading file contents (differing files are marked in both panes).
  Comparing a revision against a working-tree folder marks only unique files and
  shows a notice suggesting **Directory Sync** for content comparison.
  Submodules are shown as pinned non-enterable entries, Git LFS pointers are
  labelled and read as pointer text without invoking LFS filters, and missing
  objects in a partial clone report unavailable without fetching over the
  network.
- **Stage and unstage files.** In **Git Changes**, press **Space** to mark rows,
  **S** to stage, or **U** to unstage (or use the **Stage** / **Unstage** buttons
  on desktop). From any ordinary local repository pane, select files and run
  **Git: Stage Files** (`git.stage`) or **Git: Unstage Files** (`git.unstage`)
  from **Commands** (`Ctrl+P`). When a file has both staged and unstaged edits,
  Quickthorn asks for confirmation before staging, names the affected files, warns that
  staging replaces the staged version, and reminds you that Git index changes are
  not part of Quickthorn's file undo. Declining leaves the index untouched. Git errors
  such as a held `index.lock` or merge conflict are shown verbatim without
  retrying or removing lock files. Quickthorn does not discard edits, commit, stage
  partial hunks, or run network Git operations here.
- **Open a sibling worktree.** Run **Git: Open Sibling Worktree**
  (`git.open_worktree`) from **Commands** (`Ctrl+P`) inside a local Git
  worktree to see every worktree of that repository with its branch (or detached
  HEAD hash), path, and state badges (main, locked, prunable, bare, missing).
  Choosing one opens it in the opposite pane at the same relative folder, or
  falls back visibly to the worktree root if that folder does not exist there,
  without changing any branch. Missing and bare worktrees are shown as
  unavailable and cannot be opened. Active repository worktrees also appear
  under **Git worktrees** in the **Locations** picker (`Alt+F1` / `Alt+F2`).
  These commands do not ship with default global shortcuts yet and can be bound
  in `keymap.toml`.

With Git integration off, Quickthorn refuses these commands (the desktop greys them
out in **Commands**) and does not run Git.

#### Quick VCS actions (TortoiseGit / TortoiseSVN)

Inside a local Git worktree or SVN working copy on Windows with **TortoiseGit** or **TortoiseSVN** installed, Quickthorn shows a flat section of quick actions directly in the row and folder context menus (no nested submenu):

- **Git:** `Commit…`, `Pull…`, `Push…`, `Show Log…`, and (when targeting a single file) `Diff…`.
- **SVN:** `Commit…`, `Update…`, `Show Log…`, and (when targeting a single file) `Diff…`.

Additional actions (`Revert…`, `Fetch…`, `Add…`, `Lock…`, `Unlock…`) are available in **Commands** (`Ctrl+P`) and can be bound to custom shortcuts in `keymap.toml` (none carry default shortcuts). Quick VCS actions work even if `git.exe` or `svn.exe` CLI scanning is disabled or not installed. Toggle them in **Settings → Version control → Quick VCS actions** (terminal Settings: **Alt+V**), or run `quickthorn-cli settings set vcs.quick_actions false` / `quickthorn-cli vcs run <git|svn> <action> [paths...] --dry-run --json`. Returning focus to Quickthorn after an external VCS action refreshes Git/SVN pane status automatically when CLI integration is enabled.

## Developer Storage

Open **Tools → Developer Storage** or **Settings → Developer Storage**.
Choose a projects folder and a free-space goal. The suggested goal is 15 GiB.
Folders on a drive share its goal. All detected tools start selected. Clear
a checkbox to exclude a tool, or clear **All** to check drive space alone.
Use **Review setup** to check the folders, schedule and permissions before
choosing **Enable monitoring** or **Enable automatic cleanup**.

On later visits, click **Edit tools** beside the selected names. Newly
detected tools are monitored inside approved folders. They get no automatic
permission to redirect or delete files. Exclusions survive reinstalling a tool.
Open the folder count on a drive to see every watched folder and its goal.
**View activity** explains skipped paths and reads that could not finish.
Space readings stay available while the folder scan continues.

**Organize new files from supported tools** directs future writes to one
developer folder. Review each path. Existing files stay where they are.
Restart programs after a cache change. For separate Cargo build folders and
private test temp folders, start commands through `quickthorn-cli managed protect run`
with `--tool`. Other launchers can keep writing to their own paths.
Quickthorn leaves shell profiles and Windows TEMP and TMP alone.

Scheduled checks run at startup and every five minutes. **Repair schedule**
is available when the task needs attention. It does not approve a watched folder
that was deleted and created again: checks skip that folder until you add it
once more. Automatic removal requires a
separate confirmation and applies to verified disposable output only.
Expired supervised temporary files and approved idle Cargo intermediates
can be removed permanently. Manual mode skips scheduling.

**View activity → Review files** shows where data lives and why Quickthorn keeps it. **Free space now**
previews a page of eligible files. Check the paths before confirming.
If the drive is under pressure, Quickthorn stops between folders once it reaches
the recovery goal. A new review shows what remains.
Permanent removal has no undo. The estimate describes logical file sizes.
The result shows the actual increase in free space, which can differ while
other programs are writing. A pending size is unknown.

If a drive stays below its goal, inspect the largest protected items. Quickthorn
leaves dependencies, worktrees, shared temp, final binaries, unverified
tool caches, virtual disks and unknown files alone. A build started through
`managed protect run` can be held before launch. Quickthorn reserves the full
requested growth until the job ends, even as the job writes data. This can
hold a second build early. A check already in progress does not block a job
that fits. Other programs can still fill the drive between checks. **Turn off** revokes cleanup and keeps existing
files and tool integrations.

## Managed folders

Open **Tools → Managed Folders** to compare folders. The desktop starts in
**Reclaimable**, largest first. The bars compare each measured size with
the largest matching folder across all pages. **Unknown** means the scan
could not finish measuring that folder. The total includes measured sizes
only. Use **Refresh** to request a new scan.

Choose **Folder**, **Size** or **Age** to sort, and choose the same heading
again to reverse the order. Press **/** in the list to filter by name or
path. Press **Down** to return to the list, **Page Up** or **Page Down** to
change pages, and **Enter** to open the selected folder. The details pane
shows the full path and cleanup reasons. **Keep folder** adds a user pin.
**Release folder** removes that pin. **Undo** below the list reverses
the last pin change. Other protections still apply.

The estimate at the bottom covers all reclaimable folders, even when you
filter or switch groups. **Review Plan** checks all managed folders. Check
the actual decisions and totals before confirming. Setting a folder aside
moves it to quarantine. It still uses disk space until it is deleted.

Earlier managed locations, schedules, hooks and cache settings still apply.
Open **Previous settings** under **Developer Storage** to inspect them, review
missing locations, stop the old daily job or retire individual integrations.
Use `quickthorn-cli managed config` for legacy policy edits. The **Managed Folders**
command still provides access to pinned and quarantined data. Turning off
drive checks leaves the separate daily job and cache mappings unchanged.

To bring existing build caches, test reports, or scratch folders under
management without hunting for them by hand, open **Managed Folders → Scan &
Move** (or run `quickthorn-cli managed scan` and `quickthorn-cli managed intake`). Quickthorn
scans the folders you choose (skipping `.git`, links, already-managed folders,
and `never_touch` names), shows measured sizes and a recommended action for
each folder (**Move**, **Move + link**, **Watch in place**, or **Skip**), and
only moves what you confirm. Every relocation runs through Quickthorn's operation
queue so **Undo** (`Ctrl+Z` or `quickthorn-cli undo --queue`) can put moved folders
and links back. On macOS Undo cannot do that yet, so a confirmed move is put
back at once and reported as failed; use **Watch in place** there.

From the CLI, you can also enroll a single-purpose watch location with
`managed config add-root ID --path PATH --mode observe`, or use `allocate` if
you want Quickthorn to create folders there. Use `--dry-run --json` to preview any
change.

`managed new scratch --why "Parser repro"` creates a folder with a note that
records why it exists and how long to keep it. `managed report` shows each
direct child, its size or pending size, and what the folder note says. Existing
folders have no keep date until a tool writes a note or you explicitly adopt
them with `managed adopt PATH --kind scratch`. Use `managed pin PATH` to keep a
folder forever, and `managed unpin PATH` to release the user pin. The report
does not move or delete files. See [running Quickthorn](running-quickthorn.md#managed-folders).

The **Tools** menu includes a direct **Managed Folders** entry and shows a
cached badge when folders are ready to review, without scanning disk when the
menu opens. Use `quickthorn-cli managed plan` to preview cleanup. Quickthorn shows which
folders could be set aside, why it would keep others, and which it can only
report on. The preview leaves all managed folders untouched. Save it with
`--out FILE` outside the managed locations. The plan expires after an hour.

| What you want to do | Command and result |
| --- | --- |
| Scan existing project folders for caches and reports | `quickthorn-cli managed scan PATH --out PLAN.json --json` lists candidates with sizes and recommended actions without changing disk. |
| Move or watch reviewed scan candidates | `quickthorn-cli managed intake PLAN.json --json` relocates confirmed folders (with a junction/symlink for `move_and_link`) through the operation queue so Undo can reverse them. |
| Check, repair or remove tool wiring for agents and outside terminals | `quickthorn-cli managed wiring status` shows each item and what a newly started program sees; `wiring repair --dry-run` shows each item's state now and after; drop `--dry-run` to apply (`--system-temp on` also sets `TEMP`/`TMP`); `wiring remove` gives back the previous values. |
| Install or remove one shell hook | `quickthorn-cli managed shell-hook install --shell powershell --dry-run --json` previews the marker block (`powershell`, `pwsh`, `bash`, `zsh`, `fish`); drop `--dry-run` to install, or use `remove` to restore the original profile file. |
| Set aside folders in a reviewed plan | `quickthorn-cli managed apply FILE --json` rechecks each folder, explains skips, and moves eligible folders into the same location's quarantine. The report includes the receipt and queue paths. |
| Get a specific folder back | `quickthorn-cli managed restore RECEIPT_PATH` returns the folder to its original path. If that path is occupied, the folder stays in quarantine. |
| Undo the latest eligible completed queue operation | `quickthorn-cli undo --queue QUEUE_PATH` uses the queue path from the apply or intake report. |
| Preview what can be purged | `quickthorn-cli managed purge --root ID --json` lists eligible folders. Set their keep period with `quickthorn-cli managed config set root.ID.quarantine_days DAYS`. The default `unset` disables purge. `0` allows immediate eligibility. |
| Clear eligible folders | Add `--yes` to the purge command for permanent deletion, or `--trash` to send them to the system trash. |
| Reconcile an interrupted apply | `quickthorn-cli managed recover --json` reports where each recovered folder ended up. `managed report --json` lets you inspect pending entries first. |

Moving a folder into quarantine or the system trash frees zero bytes. After a
permanent purge, the report adds up the logical sizes of regular files removed.
The change in available disk space can differ for sparse files and hard links.
See the [managed-folder walkthrough](running-quickthorn.md#managed-folders).

Use a [managed tool session](running-quickthorn.md#start-a-tool-session-and-shell-hooks) to give
each shell or agent its own temporary folder. Enable profiles for tools
whose cache paths you want Quickthorn to supply, or turn on **Auto-configure tools**
when adding a unified location. For Cargo, each worktree gets its own build
folder. When a manual session ends, use `managed close` to record the end time
in its folder note.

## Honest limits (MVP)

- Installers may be **unsigned** until signing secrets are configured ([packaging.md](packaging.md)).
- Session restore brings back panes, tabs, cursor, and view options. Local and catalogue
  tabs become usable without waiting for remotes. Up to 1,000 selected names per
  tab are restored; larger live selections save no marks and remain intact while
  Quickthorn is open. A known remote tab that cannot open
  stays Unavailable on that destination (empty cache is valid; never invented rows).
  Local invalid paths and a corrupt store still use the safe local root. Missing
  credentials offer **Sign in**, not a `nickname=` log line. Native N13 retry-banner,
  live Waiting band, and denied-folder pane are covered by CLI/core tests, not claimed
  as Playwright-proven.
  Linux WebKitGTK native proof only; Windows and macOS runtime are not claimed.
- Cloud object storage is out of scope.
- Synchronization runs from a reviewed comparison. Recurring plans and automatic
  two-way synchronization are future work.
- Scrolling a 100k listing at a hard 60 fps gate still needs real GPU hardware
  (R9) — filter/sort budgets are already enforced in CI.

When something fails mid-copy, read the job panel: it names the file, the error,
and what you can do next.

## Create a link

Mark the targets, or place the cursor on one item. Open the destination folder
in the other pane. Press **Ctrl+Shift+F5** or choose **Create link** from the
command palette. On the desktop, choose **Files → Create link**. On Windows,
**Files → New junction** opens the same dialog with Junction selected. Choose
the target folder in the active pane and the location for the new junction in
the other pane. **Points to** shows the original item. For a single link,
check **New link** as you edit the name, then choose **Create link** or
**Create junction**. In the terminal,
use Tab to choose the kind and F2 to switch target form. A single link can have
a new name. Multiple links keep their target names. Existing entries are never
overwritten.

- A **symbolic link** stores a path. An absolute path continues to point to
  the same place when the link moves. A relative path travels with a tree
  whose layout stays the same. Quickthorn computes it from the displayed folders
  without resolving intermediate links. Check the preview before submitting.
- A **hard link** gives a regular file another name on the same volume.
  Edits to the file are visible through both names. Replacing a name with
  another file breaks that relationship.
- A **junction** points to a local folder on Windows. It works without
  Developer Mode. If Windows refuses symbolic links, enable Developer Mode
  or use a junction for a folder or a hard link for a file.

Keep targets and destination on the same provider. SFTP hard links require
the server extension. SFTP symbolic links can store absolute or relative
paths. Undo removes only the recorded link. It refuses a changed link
or the last name of a hard-linked file. Without reliable identity, including
on SFTP, remove the link manually.

## User commands and pinned toolbar actions

Define reusable external tools and cross-platform Git/SVN presets in
`commands.toml` inside your Quickthorn user config directory (see
`crates/quickthorn-core/commands.toml.example`). Quickthorn never loads `commands.toml`
from repository or project folders (`.quickthorn/`).

- Manage commands in **Settings → Tools → User commands** — add built-in Git,
  SVN, or editor presets, edit arguments one per line, toggle confirmation
  before running, and click **Pin to toolbar** (`ui.pinned_commands`) to place
  up to four buttons inline on the toolbar (with any extras in a **More…**
  menu).
- Arguments expand typed placeholders (`{active_dir}`, `{inactive_dir}`,
  `{cursor_path}`, `{cursor_name}`, `{cursor_stem}`, `{selected_paths}`,
  `{selected_list_file}`) directly into OS process `argv` without a shell for
  `detached` and `capture` modes. `capture` runs stream live into the existing
  **Command Dock** drawer with Stop and Copy; `terminal` mode quotes arguments
  safely for your configured shell and hands off to your terminal.
- Run saved commands from `Ctrl+P` (desktop and TUI), keybindings in
  `keymap.toml` (`user_command.run` with `args = { id = "<id>" }`), pinned
  toolbar buttons, or headlessly with `quickthorn-cli user-commands list|validate|run
  <id> [--dry-run] [--confirm] [--json]`.

## Which version do I have?

The version stands at the bottom left of **Settings**. In a terminal, use
`quickthorn-cli --version` or `quickthorn-tui --version`. Please name it when you
[report a problem](https://github.com/izkac/quickthorn/issues).
