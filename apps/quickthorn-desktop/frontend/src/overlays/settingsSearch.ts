/**
 * Settings-search index and keyboard controller.
 *
 * The index contains labels, descriptions and keywords only. It never
 * contains a stored value, a path, a credential or a command
 * listing. Matching is a trimmed, case-insensitive substring over those
 * fields plus the section label; results keep index order.
 */
import {
  clampSettingsIndex,
  SETTINGS_SECTIONS,
  type SettingsSectionId,
} from "./settings";

import { GLOBAL_LIMIT_HELP, GLOBAL_LIMIT_LABEL, VERIFY_HELP, VERIFY_LABEL } from "../transferOptions";
import { INDEX_SETTING_HELP, INDEX_SETTING_LABEL } from "./findIndex";
import { FOLDER_TREE_HELP, FOLDER_TREE_LABEL } from "./folderTreeSetting";
import {
  DEFAULT_COLUMN_SET_HELP, DEFAULT_COLUMN_SET_LABEL, THUMBNAIL_CACHE_HELP, THUMBNAIL_CACHE_LABEL, THUMBNAIL_SIZE_HELP,
  AUTO_VIEW_HELP, AUTO_VIEW_LABEL, THUMBNAIL_SIZE_LABEL,
} from "./thumbnailSettings";

export const ELEVATED_RETRY_LABEL = "Offer to retry with administrator rights";
export const ELEVATED_RETRY_HELP = "When Quickthorn is not allowed to change a file, offer to try again with administrator approval. Quickthorn always shows what will change and the system always asks first.";
export const ARCHIVE_RETENTION_LABEL = "Remember archive passwords";
export const ARCHIVE_RETENTION_HELP = "Passwords are kept only in memory and are never saved to disk.";
export const PERFORMANCE_WRITE_MODE_LABEL = "Write mode for new files";
export const PERFORMANCE_WRITE_MODE_HELP = "Safe (default) writes to a hidden temporary file, renames atomically, and keeps per-file Undo. Fast writes brand-new unverified files directly for maximum speed on many small files; overwrites still stay atomic, but Undo is unavailable and an abrupt crash can leave a partial new file.";
export const PERFORMANCE_NTFS_MFT_LABEL = "Fast Windows NTFS volume scan (administrator)";
export const PERFORMANCE_NTFS_MFT_HELP = "Read the NTFS Master File Table directly for faster space usage when Quickthorn runs as administrator on NTFS drives. Falls back cleanly to the normal parallel scanner otherwise.";
export const REMOTE_EDIT_MODE_LABEL = "Save changes to remote files and archives";
export const REMOTE_EDIT_MODE_HELP = "When you save in an external editor, Quickthorn can ask first or write changes back automatically if the original has not changed.";
export const REMOTE_EDIT_LIMIT_LABEL = "External edit size limit (MB)";
export const REMOTE_EDIT_LIMIT_HELP = "Largest remote or archive file Quickthorn can open in an external editor. The default is 64 MB (1 MB = 1,048,576 bytes).";
export const CONTEXT_MENU_MODE_LABEL = "Right-click menu";
export const CONTEXT_MENU_MODE_HELP = "Choose whether plain right-click opens Quickthorn's menu or the Windows Explorer menu (with quick Quickthorn actions at the top). Shift+Right-click always opens the other menu. Applies immediately on Windows; macOS and Linux always use Quickthorn's menu.";
export const MOUSE_BACK_BUTTON_LABEL = "Mouse back button";
export const MOUSE_BACK_BUTTON_HELP = "Choose where the back button on the side of the mouse goes: the folder you were in before, or one folder up. The forward button always goes forward again through the folders you went back from. Applies immediately.";
export const CLIPBOARD_CLEAR_AFTER_LABEL = "Clear copies after";
export const CLIPBOARD_CLEAR_AFTER_HELP = "Empties the clipboard this long after you copy in Quickthorn, or when you close it. Newer copies stay. An unpasted Cut is dropped; no files are touched. Applies to the next copy.";
export const CLIPBOARD_SKIP_HISTORY_LABEL = "Keep copies out of clipboard history";
export const CLIPBOARD_SKIP_HISTORY_HELP = "Marks what you copy in Quickthorn as private, so Windows clipboard history (Win+V) and its cloud sync do not keep it. Some clipboard managers on Linux and macOS follow the mark; others ignore it. Applies to the next copy.";
export const UPDATES_CHECK_LABEL = "Tell me about new versions";
export const UPDATES_CHECK_HELP = "Once a day, Quickthorn asks GitHub for the latest version and tells you in the status bar when there is a newer one. Nothing is downloaded or installed. GitHub sees your internet address, but no account or file information.";

/** Copy for the Total Commander section's switches, by stored setting. */
export const TC_ROW_COPY = {
  "ui.right_click_selects": {
    label: "Mark files with the right mouse button",
    help: "Right-click marks a file, and dragging with the right button marks several. Hold the button for half a second to open the Windows Explorer menu (Quickthorn's menu on macOS and Linux). Shift+Right-click opens Quickthorn's menu. Replaces the Right-click menu choice in General.",
  },
  "keymap.preset": {
    label: "Use Total Commander shortcuts",
    help: "The same choice as the Vanilla preset in Keymap. Shortcuts you changed yourself stay.",
  },
  "keymap.quick_search": {
    label: "Type into the command line",
    help: "Letters typed in a file list go to the command line instead of jumping to a file name. Ctrl+Alt and a letter still filters the list. Esc returns to the list. Keymap has the other typing choices.",
  },
  "ui.keep_marks": {
    label: "Keep files marked on Esc and empty clicks",
    help: "Pressing Esc or clicking empty space in a file list no longer clears the marks.",
  },
  "ui.confirm_drop": {
    label: "Ask before drag and drop copies or moves files",
    help: "Shows what will happen and where the files go, so a slip of the mouse changes nothing.",
  },
  "ui.rename_selects_extension": {
    label: "Select the extension too when renaming",
    help: "Renaming in the list starts with the whole name selected, not only the part before the extension.",
  },
  "tools.open_created_file_in_editor": {
    label: "Open a new file in the editor",
    help: "Shift+F4 opens the file it created. The same choice as in Tools.",
  },
  "ui.exact_sizes": {
    label: "Show file sizes in bytes",
    help: "The Size column shows 1,234,567 instead of 1.2 MB.",
  },
  "ui.folder_brackets": {
    label: "Show folder names in brackets",
    help: "Folders look like [Documents]. Only the display changes, not the name.",
  },
} as const;
export type TcRowId = keyof typeof TC_ROW_COPY;

const TC_KEYWORDS: Record<TcRowId, readonly string[]> = {
  "ui.right_click_selects": ["right click", "right button", "select", "hold", "explorer menu", "context menu"],
  "keymap.preset": ["keyboard", "keys", "vanilla"],
  "keymap.quick_search": ["typing", "command line", "quick search", "letters"],
  "ui.keep_marks": ["escape", "selection", "deselect", "background"],
  "ui.confirm_drop": ["drag", "drop", "confirm", "mouse"],
  "ui.rename_selects_extension": ["rename", "extension", "f2", "shift+f6"],
  "tools.open_created_file_in_editor": ["new file", "create", "shift+f4", "editor"],
  "ui.exact_sizes": ["size", "bytes", "kb", "mb"],
  "ui.folder_brackets": ["folder", "square brackets", "directory"],
};

export interface SettingsSearchEntry {
  /** Stable control target id. The destination control carries data-setting-id={id}. */
  id: string;
  section: SettingsSectionId;
  /** The visible label of the control, verbatim. */
  label: string;
  /** Short descriptive copy shown under the label in results. */
  description: string;
  keywords: readonly string[];
  /** Where to put focus while this control is not shown. */
  fallbackId?: string;
}

/** Finite, compile-time index. Never contains a stored value, a path, a
 *  credential or a command listing. */
export const SETTINGS_SEARCH_INDEX: readonly SettingsSearchEntry[] = [
  {
    id: "appearance.background",
    section: "appearance",
    label: "Style",
    description: "Choose the Standard or Modern theme family.",
    keywords: ["background", "soft", "glare", "brightness", "contrast", "night", "look", "appearance", "standard", "modern", "porcelain", "carbon", "harbor", "ui.background"],
  },
  {
    id: "appearance.theme",
    section: "appearance",
    label: "Theme",
    description: "Colour scheme for the workspace chrome and panes.",
    keywords: ["colors", "look", "daylight", "night", "dark", "porcelain", "carbon", "harbor"],
  },
  {
    id: "appearance.system-dark-theme",
    section: "appearance",
    label: "When your device is dark",
    description: "The theme System uses on a dark device. Shown while Theme is System.",
    keywords: ["system", "night", "dark", "device", "brightness", "glare", "contrast", "dim", "eyes", "carbon", "harbor", "ui.system_dark_theme"],
    fallbackId: "appearance.theme",
  },
  {
    id: "appearance.accent",
    section: "appearance",
    label: "Accent color",
    description: "Marks the active pane, the current file and keyboard focus.",
    keywords: ["color", "colour", "highlight", "brand", "focus", "custom", "brass", "theme color", "ui.accent"],
  },
  {
    id: "appearance.density",
    section: "appearance",
    label: "Density",
    description: "How many files fit in a pane.",
    keywords: ["compact", "comfortable", "rows", "spacing", "row density"],
  },
  {
    id: "appearance.icon-size",
    section: "appearance",
    label: "Icon size",
    description: "Glyph size in listing rows, independent of density.",
    keywords: ["icons", "glyph", "small", "large"],
  },
  {
    id: "appearance.date-format",
    section: "appearance",
    label: "Date format",
    description: "How dates look in lists and dialogs.",
    keywords: ["day", "month", "year", "modified", "iso", "european", "british", "us", "custom", "region", "ui.date_format"],
  },
  {
    id: "appearance.time-format",
    section: "appearance",
    label: "Time format",
    description: "A 24-hour or 12-hour clock.",
    keywords: ["clock", "hour", "24-hour", "12-hour", "am", "pm", "region", "ui.time_format"],
  },
  {
    id: "appearance.icon-sets",
    section: "appearance",
    label: "Icon sets",
    description: "File and toolbar icons, folder color, native application icons and imported packs.",
    keywords: ["outline", "linea", "offset", "solid", "prism", "system", "folder colour", "SVG", "ui.file_icon_set", "ui.toolbar_icon_set", "ui.native_app_icons", "ui.folder_color", "ui.icon_pack"],
  },
  {
    id: "appearance.cursor-style",
    section: "appearance",
    label: "Active row",
    description: "How the active row indicator is drawn in file panes.",
    keywords: ["pointer", "cursor", "indicator", "border", "outline", "theme default", "thin", "bar", "underline", "focus"],
  },
  {
    id: "appearance.selection-style",
    section: "appearance",
    label: "Selected rows",
    description: "How marked rows are highlighted in file panes.",
    keywords: ["selection", "selected", "highlight", "fill", "square", "corners", "bar", "minimal"],
  },
  {
    id: "appearance.selection-opacity",
    section: "appearance",
    label: "Selection opacity",
    description: "Strength of the selection highlight fill color.",
    keywords: ["selection", "selected", "opacity", "transparency", "alpha", "color", "tint"],
  },
  {
    id: "appearance.row-hover",
    section: "appearance",
    label: "Row hover highlight",
    description: "Highlight the file row under the mouse pointer. Applies immediately.",
    keywords: ["hover", "mouse", "pointer", "highlight", "visibility", "hide", "off", "row hover", "ui.row_hover"],
  },
  {
    id: "appearance.row-hover-color",
    section: "appearance",
    label: "Row hover color",
    description: "Choose the tint shown under the mouse pointer when row hover is on.",
    keywords: ["hover", "hover color", "hover colour", "mouse", "pointer", "tint", "subtle", "teal", "green", "purple", "rose", "ui.row_hover_color"],
  },
  {
    id: "ui.folder_tree",
    section: "appearance",
    label: FOLDER_TREE_LABEL,
    description: FOLDER_TREE_HELP,
    keywords: ["tree", "sidebar", "navigation pane", "directory tree", "ui.folder_tree"],
  },
  {
    id: "file-colors",
    section: "file-colors",
    label: "File colours",
    description: "Colour file names and extensions with rules.",
    keywords: ["colour", "color", "highlight", "colour by file type", "file-colors"],
  },
  {
    id: "keymap.preset",
    section: "keymap",
    label: "Keymap preset",
    description: "Which default binding set the workspace starts from.",
    keywords: ["bindings", "shortcuts", "vanilla"],
  },
  {
    id: "keymap.quick_search",
    section: "keymap",
    label: "Find filenames by typing",
    description: "Move to a filename without filtering or changing marks.",
    keywords: ["type-to-jump", "filename", "plain typing", "ctrl+alt", "quick search"],
  },
  {
    id: "keymap.commands",
    section: "keymap",
    label: "Filter commands",
    description: "Find a command in the keymap editor.",
    keywords: ["shortcut", "rebind", "filter"],
  },
  {
    id: "tools.editor",
    section: "tools",
    label: "External editor command",
    description: "Program used to open the current file for editing.",
    keywords: ["vis", "visual", "f4"],
  },
  {
    id: "tools.open-created-file-in-editor",
    section: "tools",
    label: "Open created file in editor",
    description: "Default for New file (Shift+F4): launch the F4 editor after creating a local file.",
    keywords: ["shift+f4", "new file", "create", "editor", "f4"],
  },
  {
    id: "tools.remote_edit_sync_mode",
    section: "tools",
    label: REMOTE_EDIT_MODE_LABEL,
    description: REMOTE_EDIT_MODE_HELP,
    keywords: ["save back", "sync", "upload", "re-pack", "f4", "tools.remote_edit_sync_mode"],
  },
  {
    id: "tools.remote_edit_max_bytes",
    section: "tools",
    label: REMOTE_EDIT_LIMIT_LABEL,
    description: REMOTE_EDIT_LIMIT_HELP,
    keywords: ["maximum file size", "download", "sftp", "f4", "tools.remote_edit_max_bytes"],
  },
  {
    id: "tools.terminal",
    section: "tools",
    label: "External terminal",
    description: "Program launched in the active folder.",
    keywords: ["f9", "command prompt", "cmd.exe", "open terminal here", "quickthorn_terminal"],
  },
  {
    id: "tools.viewer-mode",
    section: "tools",
    label: "Viewer default mode",
    description: "How F3 opens a file when detection is not forced.",
    keywords: ["viewer", "text", "hex"],
  },
  {
    id: "tools.wrap-f3",
    section: "tools",
    label: "F3 Wrap",
    description: "Wrap long lines in the full-file viewer.",
    keywords: ["wrapping", "word wrap"],
  },
  {
    id: "tools.wrap-quick-view",
    section: "tools",
    label: "Quick View Wrap",
    description: "Wrap long lines in the side preview.",
    keywords: ["wrapping", "preview"],
  },
  {
    id: "find.use_system_index",
    section: "general",
    label: INDEX_SETTING_LABEL,
    description: INDEX_SETTING_HELP,
    keywords: ["Everything", "locate", "Spotlight", "index", "folder search", "Find", "find.use_system_index"],
  },
  {
    id: "transfer.verify",
    section: "general",
    label: VERIFY_LABEL,
    description: VERIFY_HELP,
    keywords: ["check", "bandwidth", "throttle", "transfer.verify"],
  },
  {
    id: "transfer.speed_limit",
    section: "general",
    label: GLOBAL_LIMIT_LABEL,
    description: GLOBAL_LIMIT_HELP,
    keywords: ["check", "bandwidth", "throttle", "transfer.speed_limit"],
  },
  {
    id: "general.show-hidden",
    section: "general",
    label: "Show hidden entries in the panel",
    description: "Include dotfiles and hidden names in the listing.",
    keywords: ["dotfiles", "hidden files"],
  },
  {
    id: "general.record-recent-folders",
    section: "general",
    label: "Keep recent folders",
    description: "Quickthorn keeps recent local folders on this device, also after a restart. Network and removable folders are kept only when their Include switch is on, and excluded folders never are. Turning this off or Clear recent folders deletes what was kept. Favorites and tab history stay available.",
    keywords: ["navigation", "recent", "privacy", "favorites", "history", "go to", "restart", "saved", "remember", "clear"],
  },
  {
    id: "general.project-places",
    section: "general",
    label: "Project places",
    description: "Project places are read from .quickthorn/places.toml in local folders and only navigate.",
    keywords: ["project", "places", ".quickthorn", "favorites"],
  },
  {
    id: "general.folder-suggestions",
    section: "general",
    label: "Suggest frequently used folders",
    description: "Learns the local folders you visit, on this device only. Turning this off deletes what was learned.",
    keywords: ["suggestions", "suggested", "frequent", "history", "recent", "privacy", "learn"],
  },
  {
    id: "general.suggest-network-folders",
    section: "general",
    label: "Include network folders",
    description: "Mapped drives and network shares are skipped unless this is on.",
    keywords: ["suggestions", "frequent", "network", "nas", "history"],
  },
  {
    id: "general.suggest-removable-folders",
    section: "general",
    label: "Include removable drives",
    description: "USB sticks, SD cards and other removable media are skipped unless this is on.",
    keywords: ["suggestions", "frequent", "usb", "removable", "history"],
  },
  {
    id: "general.suggestion-exclusions",
    section: "general",
    label: "Excluded folders",
    description: "Folders matching these patterns are never suggested.",
    keywords: ["suggestions", "exclude", "exclusions", "privacy", "frequent", "history"],
  },
  {
    id: "general.clear-suggestions",
    section: "general",
    label: "Clear suggestions",
    description: "Removes every learned folder. Favorites and session recents stay.",
    keywords: ["suggestions", "forget", "frequent", "history", "privacy"],
  },
  {
    id: "general.confirm-permanent-delete",
    section: "general",
    label: "Ask before a permanent (non-trash) delete",
    description: "Safety prompt before files are removed for good.",
    keywords: ["safety", "confirm", "erase"],
  },
  {
    id: "safety.offer_elevated_retry",
    section: "general",
    label: ELEVATED_RETRY_LABEL,
    description: ELEVATED_RETRY_HELP,
    keywords: ["admin", "elevate", "UAC", "sudo", "safety.offer_elevated_retry"],
  },
  {
    id: "general.confirm-trash",
    section: "general",
    label: "Ask before sending to the trash",
    description: "Safety prompt before files go to the trash.",
    keywords: ["safety", "recycle"],
  },
  {
    id: "archive.remember_passwords",
    section: "archives",
    label: ARCHIVE_RETENTION_LABEL,
    description: ARCHIVE_RETENTION_HELP,
    keywords: ["password", "archive", "zip", "7z", "retention", "encryption"],
  },
  ...(Object.keys(TC_ROW_COPY) as TcRowId[]).map((id): SettingsSearchEntry => ({
    id: `tc:${id}`,
    section: "total-commander",
    label: TC_ROW_COPY[id].label,
    description: TC_ROW_COPY[id].help,
    keywords: ["total commander", "tc", ...TC_KEYWORDS[id], id],
  })),
  {
    id: "performance.write_mode",
    section: "performance",
    label: PERFORMANCE_WRITE_MODE_LABEL,
    description: PERFORMANCE_WRITE_MODE_HELP,
    keywords: ["fast", "safe", "speed", "turbo", "staging", "direct", "copy", "unpack", "undo", "write mode", "performance.write_mode"],
  },
  {
    id: "performance.ntfs_mft_scan",
    section: "performance",
    label: PERFORMANCE_NTFS_MFT_LABEL,
    description: PERFORMANCE_NTFS_MFT_HELP,
    keywords: ["ntfs", "mft", "usn", "wiztree", "space usage", "volume scan", "admin", "speed", "performance.ntfs_mft_scan"],
  },
  {
    id: "ui.auto_view",
    section: "general",
    label: AUTO_VIEW_LABEL,
    description: AUTO_VIEW_HELP,
    keywords: ["automatic", "auto view", "folder layout", "compact", "tiles", "thumbnails", "ui.auto_view"],
  },
  {
    id: "ui.thumbnail_size",
    section: "general",
    label: THUMBNAIL_SIZE_LABEL,
    description: THUMBNAIL_SIZE_HELP,
    keywords: ["thumbnails", "thumbnail view", "preview", "pictures", "images", "grid", "icons", "ui.thumbnail_size"],
  },
  {
    id: "ui.default_column_set",
    section: "general",
    label: DEFAULT_COLUMN_SET_LABEL,
    description: DEFAULT_COLUMN_SET_HELP,
    keywords: ["columns", "column set", "custom columns", "dimensions", "media", "attributes", "permissions", "git", "ui.default_column_set"],
  },
  {
    id: "ui.thumbnail_cache_max_mb",
    section: "general",
    label: THUMBNAIL_CACHE_LABEL,
    description: THUMBNAIL_CACHE_HELP,
    keywords: ["thumbnails", "cache", "memory", "ram", "limit", "ui.thumbnail_cache_max_mb"],
  },
  {
    id: "ui.context_menu",
    section: "general",
    label: CONTEXT_MENU_MODE_LABEL,
    description: CONTEXT_MENU_MODE_HELP,
    keywords: [
      "right click",
      "right-click",
      "context menu",
      "explorer",
      "windows explorer",
      "shell menu",
      "tortoise",
      "tortoisegit",
      "tortoisesvn",
      "7-zip",
      "ui.context_menu",
    ],
  },
  {
    id: "ui.mouse_back_button",
    section: "general",
    label: MOUSE_BACK_BUTTON_LABEL,
    description: MOUSE_BACK_BUTTON_HELP,
    keywords: [
      "mouse",
      "back",
      "forward",
      "side button",
      "thumb button",
      "extra button",
      "parent folder",
      "previous folder",
      "history",
      "up",
      "ui.mouse_back_button",
    ],
  },
  {
    id: "clipboard.clear_after",
    section: "general",
    label: CLIPBOARD_CLEAR_AFTER_LABEL,
    description: CLIPBOARD_CLEAR_AFTER_HELP,
    keywords: ["clipboard", "clear clipboard", "privacy", "private", "copy", "timer", "automatic", "seconds", "clipboard.clear_after"],
  },
  {
    id: "clipboard.skip_history",
    section: "general",
    label: CLIPBOARD_SKIP_HISTORY_LABEL,
    description: CLIPBOARD_SKIP_HISTORY_HELP,
    keywords: ["clipboard", "privacy", "private", "win+v", "clipboard manager", "cloud", "sync", "secret", "clipboard.skip_history"],
  },
  {
    id: "updates.check",
    section: "general",
    label: UPDATES_CHECK_LABEL,
    description: UPDATES_CHECK_HELP,
    keywords: ["update", "upgrade", "release", "version", "notify", "notification", "github", "privacy", "internet", "updates.check"],
  },
  {
    id: "history.keep_days",
    section: "general",
    label: "Keep history for",
    description: "Finished jobs older than this are removed from History. Forever keeps them regardless of age.",
    keywords: ["history", "retention", "forever", "days", "operations", "queue", "history.keep_days"],
  },
  {
    id: "history.keep_jobs",
    section: "general",
    label: "Keep at most",
    description: "When History holds more finished jobs than this, the oldest are removed.",
    keywords: ["history", "retention", "entries", "limit", "operations", "queue", "history.keep_jobs"],
  },
  {
    id: "general.fn-bar-hidden",
    section: "general",
    label: "Hide the bottom function-key bar",
    description: "Hide the F-key strip along the bottom of the window.",
    keywords: ["function keys", "f-keys"],
  },
  {
    id: "general.sort-key",
    section: "general",
    label: "Sort by",
    description: "Which column orders the panel listing.",
    keywords: ["name", "size", "date", "order"],
  },
  {
    id: "general.sort-direction",
    section: "general",
    label: "Sort direction",
    description: "Ascending or descending order in the panel.",
    keywords: ["ascending", "descending"],
  },
  {
    id: "vcs.git",
    section: "vcs",
    label: "Git integration",
    description: "Adds Git Changes to the Tools menu for local worktrees.",
    keywords: ["git", "vcs", "vcs.git", "source control", "changes", "changed files", "worktree", "repository"],
  },
  {
    id: "vcs.git-dim-ignored",
    section: "vcs",
    label: "Dim ignored files",
    description: "Show files Git ignores in a softer text colour.",
    keywords: ["gitignore", ".gitignore", "vcs.git_dim_ignored", "ignored files", "dim files"],
  },
  {
    id: "vcs.svn",
    section: "vcs",
    label: "SVN integration",
    description: "Adds SVN Changes to the Tools menu for local working copies.",
    keywords: ["svn", "subversion", "tortoise", "tortoisesvn", "vcs.svn", "working copy"],
  },
  {
    id: "vcs.badge-position",
    section: "vcs",
    label: "Status badge position",
    description: "Choose where Git and SVN status badges appear in file panes.",
    keywords: ["git", "svn", "badge", "column", "position", "left", "right", "vcs.badge_position", "status"],
  },
  {
    id: "vcs.quick-actions",
    section: "vcs",
    label: "Quick VCS actions",
    description: "Show Git and SVN quick actions in context menus and the command palette using TortoiseGit or TortoiseSVN.",
    keywords: ["quick", "quick vcs", "tortoise", "tortoisegit", "tortoisesvn", "commit", "pull", "push", "update", "log", "history", "vcs.quick_actions", "context menu"],
  },
  {
    id: "tools.user-commands",
    section: "tools",
    label: "User commands",
    description: "Run your own external tools and cross-platform Git/SVN presets from commands.toml and pin actions to the toolbar.",
    keywords: ["user commands", "commands.toml", "pinned", "toolbar", "ui.pinned_commands", "presets", "git", "svn", "capture", "external tools"],
  },
];

function sectionLabelFor(id: SettingsSectionId): string {
  return SETTINGS_SECTIONS.find((section) => section.id === id)?.label ?? id;
}

function haystack(entry: SettingsSearchEntry): string {
  return [entry.label, entry.description, ...entry.keywords, sectionLabelFor(entry.section)]
    .join("\n")
    .toLowerCase();
}

/** Trimmed, case-insensitive substring match over label, description,
 *  keywords and the section label; "" (or whitespace) → []; results keep
 *  index order (stable). */
export function searchSettings(
  query: string,
  index: readonly SettingsSearchEntry[] = SETTINGS_SEARCH_INDEX,
): SettingsSearchEntry[] {
  const needle = query.trim().toLowerCase();
  if (needle === "") return [];
  return index.filter((entry) => haystack(entry).includes(needle));
}

export interface SettingsSearchCallbacks {
  onResultsChange: (results: SettingsSearchEntry[], highlightIndex: number) => void;
  /** Enter on a result (or click): the caller selects entry.section, mounts it,
   *  then focuses [data-setting-id=entry.id]. */
  onActivate: (entry: SettingsSearchEntry) => void;
}

export class SettingsSearchController {
  readonly #callbacks: SettingsSearchCallbacks;
  #index: readonly SettingsSearchEntry[];
  #query = "";
  #results: SettingsSearchEntry[] = [];
  #highlightIndex = 0;

  constructor(callbacks: SettingsSearchCallbacks, index: readonly SettingsSearchEntry[] = SETTINGS_SEARCH_INDEX) {
    this.#callbacks = callbacks;
    this.#index = index;
  }

  setQuery(query: string): void {
    this.#query = query;
    this.#results = searchSettings(query, this.#index);
    this.#highlightIndex = 0;
    this.#emit();
  }

  replaceIndex(index: readonly SettingsSearchEntry[]): void {
    this.#index = index;
    const activeId = this.#results[this.#highlightIndex]?.id;
    this.#results = searchSettings(this.#query, index);
    this.#highlightIndex = Math.max(0, this.#results.findIndex(entry => entry.id === activeId));
    this.#emit();
  }

  query(): string {
    return this.#query;
  }

  results(): SettingsSearchEntry[] {
    return this.#results;
  }

  highlightIndex(): number {
    return this.#highlightIndex;
  }

  move(delta: number): void {
    this.#highlightIndex = clampSettingsIndex(this.#highlightIndex + delta, this.#results.length);
    this.#emit();
  }

  activateHighlighted(): SettingsSearchEntry | undefined {
    const entry = this.#results[this.#highlightIndex];
    if (!entry) return undefined;
    this.#callbacks.onActivate(entry);
    return entry;
  }

  /** Escape: nonempty query → clears it and returns "cleared" (caller must
   *  stopPropagation + preventDefault so the dialog does not close); empty →
   *  "pass-through" (caller lets the native dialog cancel run). */
  escape(): "cleared" | "pass-through" {
    if (this.#query === "") return "pass-through";
    this.clear();
    return "cleared";
  }

  clear(): void {
    this.#query = "";
    this.#results = [];
    this.#highlightIndex = 0;
    this.#emit();
  }

  #emit(): void {
    this.#callbacks.onResultsChange(this.#results, this.#highlightIndex);
  }
}
