/**
 * The page `check-settings-layout.mjs` measures: the real Settings dialog and
 * the app's own stylesheets, over a stand-in for core that answers every read
 * with the shipped defaults. Nothing here is part of the app.
 */
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { Query } from "../src/generated/api";

const roles = {
  accent: "#e9b452", accent_edge: "#fac463", accent_hover: "#f7c15f", accent_ink: "#201707", adjustment: "none",
  close_to_selection: false, close_to_warning: false, cursor_bg: "#2d2413", cursor_outline: "#f5cb70",
};
const palettes = { dark: roles, light: roles, night_quickthorn: roles };
const rule = { extensions: ["rs", "toml"], editor: "code -g" };
/** `quickthorn-cli settings show --json` on an empty store, with the optional rows opened. */
const SETTINGS = {
  archive: { remember_passwords: "while_open" },
  clipboard: { clear_after: "off", skip_history: false },
  favorites: { record_health: true },
  find: { record_recent_searches: false, use_system_index: "auto" },
  history: { keep_days: 90, keep_jobs: 1000 },
  keymap: { preset: "quickthorn-default", quick_search: "typing" },
  navigation: {
    folder_suggestions: true, project_places: true, record_recent_folders: true, suggest_network_folders: false,
    suggest_removable_folders: false, suggestion_exclusions: ["C:\\Example\\Private"],
  },
  ops: { undo_backup_max_mb: 512, undo_max_steps: 20 },
  panel: { show_hidden: false, sort_direction: "Asc", sort_key: "Name" },
  performance: { ntfs_mft_scan: false, write_mode: "safe" },
  safety: { confirm_permanent_delete: true, confirm_trash: true, offer_elevated_retry: true },
  tools: {
    editor: "", editor_line_args: null, editor_rules: [rule], open_created_file_in_editor: false,
    remote_edit_max_bytes: 67108864, remote_edit_sync_mode: "prompt",
  },
  transfer: { speed_limit: null, verify: false },
  ui: {
    accent: "brass", accent_colors: palettes, auto_view: false, background: "standard", command_dock: true,
    confirm_drop: false, context_menu: "quickthorn", cursor_style: "outline", date_format: "dd.mm.yyyy",
    default_column_set: "default", density: "default", exact_sizes: false, file_icon_set: "system",
    first_run_seen: true, fn_bar_hidden: false, folder_brackets: false, folder_color: "", folder_tree: "off",
    icon_pack: {}, icon_size: "medium", keep_marks: false, mouse_back_button: "previous", native_app_icons: true,
    pane_split_percent: 50, pinned_commands: [], rename_selects_extension: false, right_click_selects: false,
    row_hover: true, row_hover_color: "subtle", selection_opacity: 100, selection_style: "fill",
    system_dark_theme: "dark", theme: "system", thumbnail_cache_max_mb: 64, thumbnail_size: "medium",
    time_format: "24h", toolbar_icon_set: "outline",
  },
  updates: { check: true },
  vcs: { badge_position: "right", git: true, git_dim_ignored: false, quick_actions: true, svn: true },
  viewer: { default_mode: "auto", maximized_f3: false, wrap_f3: false, wrap_quick_view: false },
};

const COMMANDS = [
  ["file.copy", "Copy", ["F5"]], ["file.move", "Move", ["F6", "Shift+F6"]], ["app.settings", "Settings", []],
].map(([id, title, bindings]) => ({
  id, title, bindings, category: "File", args_schema: {}, description: "What this command does.",
  binding_details: (bindings as string[]).map((chord) => ({ args: null, chord })),
}));

const STORAGE = {
  enabled: true, scheduled: true, scheduledRequested: true, automatic: false,
  preferences: { routes: ["cargo"], home: "S:\\Dev" },
  tools: ["Cargo", "Jest", "npm"].map((name) => ({
    id: name.toLowerCase(), name, installed: true, selected: true, evidence: [], capability: "Monitor only", routed: false,
  })),
  inventory: { state: "ready", visited: 12, blocked: [] }, health: "Healthy",
  drives: [{ volume: "S", folders: ["S:\\Projects", "S:\\tmp"], reserve: 100, free: 50, shortfall: 50 }],
  items: [], total: 0, pendingCount: 0, estimated: 20, incomplete: false, measured: 40, removed: 0, recovered: 0,
  notes: [], plan: null,
};

const ANSWERS: Record<string, unknown> = {
  Settings: SETTINGS,
  AccentColors: palettes,
  Commands: COMMANDS,
  FileColorRules: {
    limits: { max_file_bytes: 65536, max_name_patterns: 64, max_pattern_chars: 256, max_preview_rows: 50, max_rules: 128 },
    revision: "1", status: "loaded",
    rules: [{ id: "r1", name: "Archives", color: "red", enabled: true, extensions: ["zip", "7z"] }],
  },
  EditorDiagnostics: {
    detected: [{ id: "code", name: "Visual Studio Code", command: "code", program: "code", args: [] }],
    validation: { args: [], message: "No editor is set.", status: "unset" }, rule_validations: [],
  },
  FolderSuggestions: { records: [], total: 0, more: false, epoch: 1, status: { kind: "ready" } },
  FindIndexStatus: { probe: { availability: { kind: "available", freshness: { kind: "live" } }, backend: "windows_search" }, roots: [] },
  ManagedSettings: { descriptions: [], kinds: [], tools: [], values: [] },
  DeveloperStorage: STORAGE,
};

const unanswered = new Set<string>();
Object.assign(window, {
  unanswered,
  isTauri: true,
  __TAURI_INTERNALS__: {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    transformCallback: () => 0,
    invoke: async (command: string, args?: { query?: Query }) => {
      if (command !== "run_query") return null;
      const query = args!.query!;
      const name = typeof query === "string" ? query : Object.keys(query)[0]!;
      if (name in ANSWERS) return { [name]: ANSWERS[name] };
      unanswered.add(name);
      throw { kind: "Io", message: `${name} has no stand-in answer` };
    },
  },
});

const { SettingsOverlay } = await import("../src/overlays/SettingsOverlay");
const look = new URLSearchParams(location.search);
if (look.get("style") === "modern") document.documentElement.dataset.background = "modern";
const toggled = async () => {};
render(
  () => createComponent(SettingsOverlay, {
    initialSection: look.get("section") as never,
    onDismissed: () => {}, onCommandRegistryChange: () => {},
    gitSettings: { installed: true, enabled: true, dim_ignored: false, badge_position: "right" },
    svnSettings: { installed: true, enabled: true },
    vcsQuickActionsSettings: { enabled: true, git_client_installed: true, svn_client_installed: true },
    onGitSettingChange: toggled, onGitDimIgnoredSettingChange: toggled, onSvnSettingChange: toggled,
    onVcsBadgePositionChange: toggled, onVcsQuickActionsChange: toggled,
    updates: { view: () => null, check: toggled, settingChanged: () => {} } as never,
    userCommands: { commands: [] }, pinnedCommands: [], onSaveUserCommands: toggled, onSetPinnedCommands: toggled,
  }),
  document.getElementById("root")!,
);
