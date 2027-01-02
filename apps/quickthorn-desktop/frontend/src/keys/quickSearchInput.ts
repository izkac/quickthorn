import type { QuickSearchAction, QuickSearchMode } from "../generated/api";
import { isEditableTarget, isTextEntryKey, type TextInputKeyEvent } from "./textInput";

let mode: QuickSearchMode = "typing";
export const filenameSearchMode = () => mode;
export function applyFilenameSearchMode(value: QuickSearchMode) { mode = value; }

export interface FilenameSearchInput { action: QuickSearchAction; text?: string }

let rightAltPressed = false;
export const isRightAltPressed = () => rightAltPressed;
export function setRightAltPressed(down: boolean) { rightAltPressed = down; }

/**
 * Right Alt (AltGr / Ctrl+Alt on European Windows layouts, or AltRight on US
 * layouts) + a printable key opens the pane's incremental Quick Filter seeded
 * with that letter or digit.
 *
 * On Windows European layouts Chromium sets `getModifierState("AltGraph")` and
 * may clear both `ctrlKey` and `altKey` on the printable keydown, so we check
 * `AltGraph` and tracked `rightAltDown` directly rather than requiring `altKey`.
 * Uses `event.code` for AltGr-remapped letters (e.g. Slovenian Right Alt+F →
 * `[` / Right Alt+D → `Đ`) and AltGr dead-key number rows (e.g. Slovenian
 * Right Alt+1..0 → `Dead` accents) as well as Numpad digits, while preserving
 * QWERTZ/AZERTY plain letters (`event.key`).
 */
export function quickFilterSeedInput(event: TextInputKeyEvent, rightAltDown: boolean): string | null {
  if (
    isEditableTarget(event.target) ||
    event.metaKey ||
    event.isComposing ||
    event.keyCode === 229 ||
    event.key === "Process"
  ) {
    return null;
  }
  const altGraph = event.getModifierState?.("AltGraph") === true;
  const rightAltOrCtrlAlt = altGraph || (event.ctrlKey && event.altKey) || (rightAltDown && !event.ctrlKey);
  if (!rightAltOrCtrlAlt) return null;
  if (/^[a-zA-Z0-9]$/.test(event.key)) return event.key;
  const letter = event.code ? /^Key([A-Z])$/.exec(event.code) : null;
  if (letter) return event.shiftKey ? letter[1]! : letter[1]!.toLowerCase();
  const digit = event.code ? /^(?:Digit|Numpad)([0-9])$/.exec(event.code) : null;
  if (digit) return digit[1]!;
  if (event.key === "Dead") return null;
  if ([...event.key].length === 1 && !/\p{Cc}/u.test(event.key)) return event.key;
  return null;
}

/**
 * Resolve a physical digit (or US Right-Alt letter) when Right Alt / AltGr is
 * still held down inside the Quick Filter `<input>` itself.
 *
 * On European layouts like Slovenian, `Right Alt + 1..0` produces a `Dead`
 * accent key (`´`, `ˇ`, …) that would otherwise break typing `Right Alt + 999`;
 * on US layouts `Right Alt` sets `altKey` without `AltGraph`, which would
 * otherwise forward the second character out of the input. Ordinary AltGr
 * printable symbols (`@`, `[`, `\`, `č`) return `null` so the input receives
 * them natively.
 */
export function quickFilterHeldRightAltChar(event: TextInputKeyEvent, rightAltDown: boolean): string | null {
  if (event.metaKey || event.isComposing || event.keyCode === 229 || event.key === "Process") {
    return null;
  }
  const altGraph = event.getModifierState?.("AltGraph") === true || (event.ctrlKey && event.altKey);
  const digit = event.code ? /^(?:Digit|Numpad)([0-9])$/.exec(event.code) : null;
  if (altGraph) {
    if (event.key === "Dead" && digit) return digit[1]!;
    if (event.code?.startsWith("Numpad") && digit) return digit[1]!;
    return null;
  }
  if (rightAltDown && event.altKey && !event.ctrlKey) {
    if (/^[a-zA-Z0-9]$/.test(event.key)) return event.key;
    const letter = event.code ? /^Key([A-Z])$/.exec(event.code) : null;
    if (letter) return event.shiftKey ? letter[1]! : letter[1]!.toLowerCase();
    if (digit) return digit[1]!;
  }
  return null;
}

/** A candidate only: bound commands retain priority over printable text. */
export function filenameSearchInput(event: TextInputKeyEvent, choice: QuickSearchMode, active: boolean): FilenameSearchInput | null {
  if (
    choice === "off" ||
    isTextEntryKey(event) ||
    isEditableTarget(event.target) ||
    event.metaKey ||
    event.getModifierState?.("AltGraph") === true
  ) {
    return null;
  }
  if (active && !event.ctrlKey && !event.altKey) {
    if (event.key === "Backspace") return { action: "backspace" };
    if (event.key === "Escape") return { action: "clear" };
  }
  if (active && event.ctrlKey && !event.altKey) {
    if (event.key === "ArrowDown") return { action: "next" };
    if (event.key === "ArrowUp") return { action: "previous" };
  }
  // command_line: the same keys, which the shell puts on the command line.
  const typing = choice !== "ctrl_alt" ? !event.ctrlKey && !event.altKey : event.ctrlKey && event.altKey;
  if (!typing || [...event.key].length !== 1 || /\p{Cc}/u.test(event.key)) return null;
  return { action: "text", text: event.key };
}
