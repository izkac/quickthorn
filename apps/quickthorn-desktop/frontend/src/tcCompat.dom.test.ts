/** @vitest-environment jsdom */
import { afterEach, expect, it } from "vitest";
import type { Row, SettingsSnapshot } from "./generated/api";
import { filenameSearchMode } from "./keys/quickSearchInput";
import { formatSize } from "./panel/format";
import { initialSelection } from "./panel/inlineRename";
import { paneEscapeAction } from "./panel/paneEscape";
import { pointerBackgroundPlan } from "./panel/pointerRoute";
import { applyTcCompat, tcCompat } from "./tcCompat";

const apply = (ui: object, keymap: object = {}) => applyTcCompat({ ui, keymap } as SettingsSnapshot);
const file = { name: "report.txt", is_dir: false, size: 1_234_567 } as Row;
afterEach(() => apply({}));

it("keeps Quickthorn's own display and rename while every switch is off", () => {
  apply({});
  expect(formatSize(file)).toBe("1.2 MB");
  expect(initialSelection(file)).toMatchObject({ start: 0, end: "report".length });
  expect(document.documentElement.hasAttribute("data-folder-brackets")).toBe(false);
  expect(filenameSearchMode()).toBe("typing");
});

it("shows whole byte counts, but never a byte count for an unmeasured folder", () => {
  apply({ exact_sizes: true });
  expect(formatSize(file)).toBe(new Intl.NumberFormat().format(1_234_567));
  expect(formatSize({ ...file, is_dir: true })).toBe("—");
  expect(document.documentElement.hasAttribute("data-exact-sizes")).toBe(true);
});

it("selects the extension too when a rename starts", () => {
  apply({ rename_selects_extension: true });
  expect(initialSelection(file)).toMatchObject({ start: 0, end: "report.txt".length });
});

it("turns brackets and the command line typing mode on and off again", () => {
  apply({ folder_brackets: true }, { quick_search: "command_line" });
  expect(document.documentElement.hasAttribute("data-folder-brackets")).toBe(true);
  expect(filenameSearchMode()).toBe("command_line");
  apply({});
  expect(document.documentElement.hasAttribute("data-folder-brackets")).toBe(false);
  expect(tcCompat().folder_brackets).toBeUndefined();
});

it("keeps marks on Escape and on a click in empty space", () => {
  const state = { filterBarOpen: false, filterText: "", jumpActive: false, selectedCount: 3 };
  expect(paneEscapeAction({ ...state, keepMarks: true })).toBeNull();
  expect(paneEscapeAction({ ...state, filterText: "a", keepMarks: true })).toBe("clearFilter");
  expect(pointerBackgroundPlan({ activePane: "left", targetPane: "right" }, true).map((step) => step.id))
    .toEqual(["panel.switch"]);
  expect(pointerBackgroundPlan({ activePane: "left", targetPane: "left" }, true)).toEqual([]);
});
