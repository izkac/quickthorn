/**
 * The Total Commander switches the desktop panes read (`[ui]` in
 * `settings.toml`). One shared signal, so a switch saved in Settings reaches
 * both panes at once without a prop for each.
 */
import { createSignal } from "solid-js";
import type { SettingsSnapshot, UiSettingsSnapshot } from "./generated/api";
import { applyFilenameSearchMode } from "./keys/quickSearchInput";

export type TcSwitch =
  | "right_click_selects"
  | "keep_marks"
  | "confirm_drop"
  | "rename_selects_extension"
  | "exact_sizes"
  | "folder_brackets";

const [tcCompat, setTcCompat] = createSignal<Partial<Pick<UiSettingsSnapshot, TcSwitch>>>({});
export { tcCompat };

export function applyTcCompat(settings: Pick<SettingsSnapshot, "ui" | "keymap">): void {
  setTcCompat(settings.ui);
  applyFilenameSearchMode(settings.keymap.quick_search ?? "typing");
  const root = document.documentElement;
  root.toggleAttribute("data-exact-sizes", settings.ui.exact_sizes === true);
  root.toggleAttribute("data-folder-brackets", settings.ui.folder_brackets === true);
}
