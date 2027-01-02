/**
 * The "Total Commander" settings section as data: one switch per difference.
 * On is Total Commander's own default, off is Quickthorn's. Three rows are
 * settings that also live in another section and write the same value there.
 */
import type { SettingsSnapshot } from "../generated/api";
import type { SettingsPatch } from "./setting-controls";
import { TC_ROW_COPY, type TcRowId } from "./settingsSearch";

export interface TcRow {
  id: TcRowId;
  label: string;
  help: string;
  isOn: (settings: SettingsSnapshot) => boolean;
  patch: (on: boolean) => SettingsPatch;
}

const uiRow = (
  key:
    | "right_click_selects"
    | "keep_marks"
    | "confirm_drop"
    | "rename_selects_extension"
    | "exact_sizes"
    | "folder_brackets",
): TcRow => ({
  id: `ui.${key}`,
  ...TC_ROW_COPY[`ui.${key}`],
  isOn: (settings) => settings.ui[key] === true,
  patch: (on) => ({ [key]: on }),
});

export const TC_ROWS: readonly TcRow[] = [
  uiRow("right_click_selects"),
  {
    id: "keymap.preset",
    ...TC_ROW_COPY["keymap.preset"],
    isOn: (settings) => settings.keymap.preset === "vanilla-tc",
    patch: (on) => ({ preset: on ? "vanilla-tc" : "quickthorn-default" }),
  },
  {
    id: "keymap.quick_search",
    ...TC_ROW_COPY["keymap.quick_search"],
    isOn: (settings) => settings.keymap.quick_search === "command_line",
    patch: (on) => ({ quick_search: on ? "command_line" : "typing" }),
  },
  uiRow("keep_marks"),
  uiRow("confirm_drop"),
  uiRow("rename_selects_extension"),
  {
    id: "tools.open_created_file_in_editor",
    ...TC_ROW_COPY["tools.open_created_file_in_editor"],
    isOn: (settings) => settings.tools.open_created_file_in_editor === true,
    patch: (on) => ({ open_created_file_in_editor: on }),
  },
  uiRow("exact_sizes"),
  uiRow("folder_brackets"),
];

/** One write that turns every row on or off, so it saves all or nothing. Rows
 *  already there are left out: "off" must not reset another typing choice. */
export function patchAll(settings: SettingsSnapshot, on: boolean): SettingsPatch {
  return Object.assign({}, ...TC_ROWS.filter((row) => row.isOn(settings) !== on).map((row) => row.patch(on)));
}
