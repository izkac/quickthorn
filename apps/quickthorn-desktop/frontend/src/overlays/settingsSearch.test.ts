/**
 * Settings search is a finite, compile-time index of control labels — never
 * stored private values — plus a keyboard controller that highlights and
 * activates a result. These tests pin that contract before the module exists
 * (workspace-settings-redesign); they fail until group 2 lands `settingsSearch.ts`.
 */
import { readFileSync } from "node:fs";

import { describe, expect, it, vi } from "vitest";

import type { SettingsSnapshot } from "../generated/api";
import { SETTINGS_SECTIONS } from "./settings";
import {
  SETTINGS_SEARCH_INDEX,
  searchSettings,
  SettingsSearchController,
  type SettingsSearchEntry,
} from "./settingsSearch";

it("finds the row hover visibility and color settings by plain terms and ids", () => {
  for (const text of ["hover", "mouse", "ui.row_hover"]) {
    expect(searchSettings(text).map(entry => entry.id)).toContain("appearance.row-hover");
  }
  for (const text of ["hover color", "teal", "ui.row_hover_color"]) {
    expect(searchSettings(text).map(entry => entry.id)).toContain("appearance.row-hover-color");
  }
});

it("finds the filename typing mode by its user-facing terms", () => {
  for (const text of ["type-to-jump", "ctrl+alt", "Find filenames by typing"]) {
    expect(searchSettings(text).map(entry => entry.id)).toContain("keymap.quick_search");
  }
});

it("finds the external terminal by its action, shortcut and Windows default", () => {
  for (const text of ["Open Terminal Here", "F9", "cmd.exe"]) {
    expect(searchSettings(text).map(entry => entry.id)).toContain("tools.terminal");
  }
});

/** Shape-complete `SettingsSnapshot` fixture — copied from
 *  `setting-controls.test.ts`, not imported from it (that file is guarded). */
function settingsFixture(overrides: Partial<SettingsSnapshot> = {}): SettingsSnapshot {
  return {
    ui: { first_run_seen: true, theme: "system" },
    keymap: { preset: "quickthorn-default" },
    tools: { editor: "" },
    viewer: { default_mode: "auto", maximized_f3: false, wrap_f3: false, wrap_quick_view: false },
    panel: { show_hidden: false, sort_key: "Name", sort_direction: "Asc" },
    safety: { confirm_permanent_delete: true, confirm_trash: true },
    ...overrides,
  };
}

/** Contract control table: id, section, verbatim label. */
const CONTRACT_CONTROLS: readonly {
  id: string;
  section: SettingsSearchEntry["section"];
  label: string;
}[] = [
  { id: "appearance.background", section: "appearance", label: "Style" },
  { id: "appearance.theme", section: "appearance", label: "Theme" },
  { id: "appearance.system-dark-theme", section: "appearance", label: "When your device is dark" },
  { id: "appearance.accent", section: "appearance", label: "Accent color" },
  { id: "appearance.density", section: "appearance", label: "Density" },
  { id: "appearance.icon-size", section: "appearance", label: "Icon size" },
  { id: "appearance.date-format", section: "appearance", label: "Date format" },
  { id: "appearance.time-format", section: "appearance", label: "Time format" },
  { id: "appearance.icon-sets", section: "appearance", label: "Icon sets" },
  { id: "appearance.cursor-style", section: "appearance", label: "Active row" },
  { id: "appearance.selection-style", section: "appearance", label: "Selected rows" },
  { id: "appearance.selection-opacity", section: "appearance", label: "Selection opacity" },
  { id: "appearance.row-hover", section: "appearance", label: "Row hover highlight" },
  { id: "appearance.row-hover-color", section: "appearance", label: "Row hover color" },
  { id: "ui.folder_tree", section: "appearance", label: "Folder tree" },
  { id: "file-colors", section: "file-colors", label: "File colours" },
  { id: "keymap.preset", section: "keymap", label: "Keymap preset" },
  { id: "keymap.quick_search", section: "keymap", label: "Find filenames by typing" },
  { id: "keymap.commands", section: "keymap", label: "Filter commands" },
  { id: "tools.editor", section: "tools", label: "External editor command" },
  { id: "tools.open-created-file-in-editor", section: "tools", label: "Open created file in editor" },
  {
    id: "tools.remote_edit_sync_mode",
    section: "tools",
    label: "Save changes to remote files and archives",
  },
  { id: "tools.remote_edit_max_bytes", section: "tools", label: "External edit size limit (MB)" },
  { id: "tools.terminal", section: "tools", label: "External terminal" },
  { id: "tools.viewer-mode", section: "tools", label: "Viewer default mode" },
  { id: "tools.wrap-f3", section: "tools", label: "F3 Wrap" },
  { id: "tools.wrap-quick-view", section: "tools", label: "Quick View Wrap" },
  { id: "find.use_system_index", section: "general", label: "Fast name search with the system index" },
  { id: "transfer.verify", section: "general", label: "Verify copies" },
  { id: "transfer.speed_limit", section: "general", label: "Speed limit for all transfers" },
  { id: "general.show-hidden", section: "general", label: "Show hidden entries in the panel" },
  { id: "general.record-recent-folders", section: "general", label: "Keep recent folders" },
  { id: "general.project-places", section: "general", label: "Project places" },
  { id: "general.folder-suggestions", section: "general", label: "Suggest frequently used folders" },
  { id: "general.suggest-network-folders", section: "general", label: "Include network folders" },
  { id: "general.suggest-removable-folders", section: "general", label: "Include removable drives" },
  { id: "general.suggestion-exclusions", section: "general", label: "Excluded folders" },
  { id: "general.clear-suggestions", section: "general", label: "Clear suggestions" },
  {
    id: "general.confirm-permanent-delete",
    section: "general",
    label: "Ask before a permanent (non-trash) delete",
  },
  { id: "safety.offer_elevated_retry", section: "general", label: "Offer to retry with administrator rights" },
  { id: "general.confirm-trash", section: "general", label: "Ask before sending to the trash" },
  { id: "archive.remember_passwords", section: "archives", label: "Remember archive passwords" },
  { id: "performance.write_mode", section: "performance", label: "Write mode for new files" },
  {
    id: "performance.ntfs_mft_scan",
    section: "performance",
    label: "Fast Windows NTFS volume scan (administrator)",
  },
  { id: "tc:ui.right_click_selects", section: "total-commander", label: "Mark files with the right mouse button" },
  { id: "tc:keymap.preset", section: "total-commander", label: "Use Total Commander shortcuts" },
  { id: "tc:keymap.quick_search", section: "total-commander", label: "Type into the command line" },
  { id: "tc:ui.keep_marks", section: "total-commander", label: "Keep files marked on Esc and empty clicks" },
  { id: "tc:ui.confirm_drop", section: "total-commander", label: "Ask before drag and drop copies or moves files" },
  { id: "tc:ui.rename_selects_extension", section: "total-commander", label: "Select the extension too when renaming" },
  { id: "tc:tools.open_created_file_in_editor", section: "total-commander", label: "Open a new file in the editor" },
  { id: "tc:ui.exact_sizes", section: "total-commander", label: "Show file sizes in bytes" },
  { id: "tc:ui.folder_brackets", section: "total-commander", label: "Show folder names in brackets" },
  { id: "ui.auto_view", section: "general", label: "Choose folder views automatically" },
  { id: "ui.thumbnail_size", section: "general", label: "Thumbnail size" },
  { id: "ui.default_column_set", section: "general", label: "Default columns" },
  { id: "ui.thumbnail_cache_max_mb", section: "general", label: "Thumbnail memory limit" },
  { id: "ui.context_menu", section: "general", label: "Right-click menu" },
  { id: "ui.mouse_back_button", section: "general", label: "Mouse back button" },
  { id: "clipboard.clear_after", section: "general", label: "Clear copies after" },
  { id: "clipboard.skip_history", section: "general", label: "Keep copies out of clipboard history" },
  { id: "updates.check", section: "general", label: "Tell me about new versions" },
  { id: "history.keep_days", section: "general", label: "Keep history for" },
  { id: "history.keep_jobs", section: "general", label: "Keep at most" },
  { id: "vcs.git", section: "vcs", label: "Git integration" },
  { id: "vcs.git-dim-ignored", section: "vcs", label: "Dim ignored files" },
  { id: "vcs.svn", section: "vcs", label: "SVN integration" },
  { id: "vcs.badge-position", section: "vcs", label: "Status badge position" },
  { id: "vcs.quick-actions", section: "vcs", label: "Quick VCS actions" },
  { id: "tools.user-commands", section: "tools", label: "User commands" },
  { id: "general.fn-bar-hidden", section: "general", label: "Hide the bottom function-key bar" },
  { id: "general.sort-key", section: "general", label: "Sort by" },
  { id: "general.sort-direction", section: "general", label: "Sort direction" },
];

function stringLeaves(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (value && typeof value === "object") {
    return Object.values(value as Record<string, unknown>).flatMap(stringLeaves);
  }
  return [];
}

function stampSentinels(value: unknown, prefix: string, n = { i: 0 }): unknown {
  if (typeof value === "string") {
    n.i += 1;
    return `${prefix}-${n.i}`;
  }
  if (value && typeof value === "object" && !Array.isArray(value)) {
    const out: Record<string, unknown> = {};
    for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
      out[key] = stampSentinels(child, prefix, n);
    }
    return out;
  }
  return value;
}

/** Discriminating fixture: every row matches `needle`, but labels sort in
 *  the opposite of index order so a relevance/alpha sort would reorder them. */
function matchingIndex(): SettingsSearchEntry[] {
  return [
    {
      id: "keep-first",
      section: "appearance",
      label: "zzz needle",
      description: "later alphabetically",
      keywords: ["alpha-kw"],
    },
    {
      id: "keep-second",
      section: "keymap",
      label: "aaa needle",
      description: "UniqueDescToken",
      keywords: ["beta-kw"],
    },
    {
      id: "keep-third",
      section: "tools",
      label: "mmm needle",
      description: "other",
      keywords: ["gamma-kw"],
    },
  ];
}

describe("SETTINGS_SEARCH_INDEX", () => {
  it("is finite and lists every contract control exactly once with that section and label", () => {
    expect(SETTINGS_SEARCH_INDEX).toHaveLength(CONTRACT_CONTROLS.length);
    const ids = SETTINGS_SEARCH_INDEX.map((entry) => entry.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect([...ids].sort()).toEqual([...CONTRACT_CONTROLS.map((row) => row.id)].sort());
    for (const expected of CONTRACT_CONTROLS) {
      const matches = SETTINGS_SEARCH_INDEX.filter((entry) => entry.id === expected.id);
      expect(matches).toHaveLength(1);
      expect(matches[0]!.section).toBe(expected.section);
      expect(matches[0]!.label).toBe(expected.label);
    }
    for (const term of ["Everything", "locate", "Spotlight", "index", "find.use_system_index"]) {
      expect(searchSettings(term).map((entry) => entry.id)).toContain("find.use_system_index");
    }
    for (const term of ["retention", "finished jobs", "history.keep_days"]) {
      expect(searchSettings(term).map((entry) => entry.id)).toContain("history.keep_days");
    }
    for (const term of ["retention", "finished jobs", "history.keep_jobs"]) {
      expect(searchSettings(term).map((entry) => entry.id)).toContain("history.keep_jobs");
    }
  });

  it("explains coverage and stale results for the system index", () => {
    const setting = SETTINGS_SEARCH_INDEX.find((entry) => entry.id === "find.use_system_index");
    expect(setting?.description).toBe(
      "Name searches on this computer's drives use the system index when it covers them, and results may miss files changed since the index last updated.",
    );
  });

  it("never indexes stored snapshot values, and the module does not import the live workspace", () => {
    const snapshot = stampSentinels(settingsFixture(), "SENTINEL") as SettingsSnapshot;
    snapshot.tools = { ...snapshot.tools, editor: "SENTINEL-EDITOR-CMD" };
    const sentinels = stringLeaves(snapshot);
    expect(sentinels.length).toBeGreaterThan(0);
    expect(sentinels).toContain("SENTINEL-EDITOR-CMD");
    for (const entry of SETTINGS_SEARCH_INDEX) {
      const haystack = [entry.label, entry.description, ...entry.keywords].join("\n");
      for (const sentinel of sentinels) {
        expect(haystack.includes(sentinel)).toBe(false);
      }
    }
    const source = readFileSync(new URL("./settingsSearch.ts", import.meta.url), "utf8");
    expect(source).not.toMatch(/from ["']\.\.\/api["']/);
    expect(source).not.toMatch(/from ["']\.\.\/coreCommandGateway["']/);
    expect(source).not.toMatch(/from ["']\.\.\/panel\//);
  });
});

describe("searchSettings", () => {
  it("returns [] for an empty or whitespace query, and for a query that matches nothing", () => {
    expect(searchSettings("")).toEqual([]);
    expect(searchSettings("   ")).toEqual([]);
    expect(searchSettings("\t\n")).toEqual([]);
    expect(searchSettings("___no-such-setting-xyzzy___")).toEqual([]);
  });

  it("matches label, description, keywords and section label case-insensitively", () => {
    const index = matchingIndex();
    expect(searchSettings("ZZZ NEEDLE", index).map((e) => e.id)).toEqual(["keep-first"]);
    expect(searchSettings("uniquedesctoken", index).map((e) => e.id)).toEqual(["keep-second"]);
    expect(searchSettings("GAMMA-KW", index).map((e) => e.id)).toEqual(["keep-third"]);
    const keymapLabel = SETTINGS_SECTIONS.find((section) => section.id === "keymap")!.label;
    expect(searchSettings(keymapLabel.toUpperCase(), index).map((e) => e.id)).toEqual([
      "keep-second",
    ]);
  });

  it("keeps index order rather than sorting matches", () => {
    const index = matchingIndex();
    expect(searchSettings("needle", index).map((e) => e.id)).toEqual([
      "keep-first",
      "keep-second",
      "keep-third",
    ]);
  });

  it("matches pictured density wording through keywords without renaming the index label", () => {
    expect(searchSettings("row density").map((e) => e.id)).toEqual(["appearance.density"]);
    expect(SETTINGS_SEARCH_INDEX.find((e) => e.id === "appearance.density")!.label).toBe("Density");
  });
});

describe("SettingsSearchController", () => {
  it("clamps move() inside the current results", () => {
    const controller = new SettingsSearchController(
      { onResultsChange: () => {}, onActivate: () => {} },
      matchingIndex(),
    );
    controller.setQuery("needle");
    expect(controller.highlightIndex()).toBe(0);
    controller.move(1);
    expect(controller.highlightIndex()).toBe(1);
    controller.move(99);
    expect(controller.highlightIndex()).toBe(2);
    controller.move(-99);
    expect(controller.highlightIndex()).toBe(0);
  });

  it("activateHighlighted calls onActivate with the highlighted entry", () => {
    const onActivate = vi.fn();
    const index = matchingIndex();
    const controller = new SettingsSearchController(
      { onResultsChange: () => {}, onActivate },
      index,
    );
    controller.setQuery("needle");
    controller.move(1);
    const returned = controller.activateHighlighted();
    expect(returned).toEqual(index[1]);
    expect(onActivate).toHaveBeenCalledTimes(1);
    expect(onActivate).toHaveBeenCalledWith(index[1]);
  });

  it("escape() clears a nonempty query and passes through when empty", () => {
    const controller = new SettingsSearchController(
      { onResultsChange: () => {}, onActivate: () => {} },
      matchingIndex(),
    );
    expect(controller.escape()).toBe("pass-through");
    controller.setQuery("needle");
    expect(controller.query()).toBe("needle");
    expect(controller.escape()).toBe("cleared");
    expect(controller.query()).toBe("");
    expect(controller.results()).toEqual([]);
    expect(controller.escape()).toBe("pass-through");
  });
});

it("says which recent folders are kept and what turning them off deletes (go-to-search review)", () => {
  const entry = SETTINGS_SEARCH_INDEX.find(item => item.id === "general.record-recent-folders")!;
  expect(entry.description).toContain("recent local folders on this device, also after a restart");
  expect(entry.description).toContain("Network and removable folders are kept only when their Include switch is on");
  expect(entry.description).toContain("excluded folders never are");
  expect(entry.description).toContain("Turning this off or Clear recent folders deletes what was kept");
  const section = readFileSync(new URL("./GeneralSection.tsx", import.meta.url), "utf8");
  expect(section).toContain(entry.description);
});

it("finds the administrator retry switch by label, id and platform terms", () => {
  for (const term of ["admin", "elevate", "UAC", "sudo", "safety.offer_elevated_retry", "Offer to retry with administrator rights"]) {
    expect(searchSettings(term).map(entry => entry.id)).toContain("safety.offer_elevated_retry");
  }
});
