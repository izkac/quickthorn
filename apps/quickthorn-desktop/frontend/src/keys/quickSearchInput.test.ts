import { expect, it } from "vitest";
import { filenameSearchInput, quickFilterHeldRightAltChar, quickFilterSeedInput } from "./quickSearchInput";
const key = (value: string, extra = {}) => ({ key: value, ctrlKey: false, altKey: false, ...extra });

it("uses plain typing by default and restricts alternative modes", () => {
  expect(filenameSearchInput(key("č"), "typing", false)).toEqual({ action: "text", text: "č" });
  expect(filenameSearchInput(key("b", { ctrlKey: true }), "typing", false)).toBeNull();
  expect(filenameSearchInput(key("b"), "ctrl_alt", false)).toBeNull();
  expect(filenameSearchInput(key("b"), "command_line", false)).toEqual({ action: "text", text: "b" });
  expect(filenameSearchInput(key("b", { ctrlKey: true, altKey: true }), "command_line", false)).toBeNull();
  expect(filenameSearchInput(key("b", { ctrlKey: true, altKey: true }), "ctrl_alt", false)).toEqual({ action: "text", text: "b" });
  expect(filenameSearchInput(key("b"), "off", false)).toBeNull();
});
it("leaves editable controls and text composition in charge", () => {
  for (const extra of [{ isComposing: true }, { keyCode: 229 }, { target: { tagName: "INPUT" } }, { target: { isContentEditable: true } }]) {
    expect(filenameSearchInput(key("b", extra), "typing", false)).toBeNull();
  }
  expect(filenameSearchInput(key("Dead"), "typing", false)).toBeNull();
});
it("edits or cycles only an existing search", () => {
  expect(filenameSearchInput(key("Backspace"), "typing", false)).toBeNull();
  expect(filenameSearchInput(key("Backspace"), "typing", true)).toEqual({ action: "backspace" });
  expect(filenameSearchInput(key("Escape"), "typing", true)).toEqual({ action: "clear" });
  expect(filenameSearchInput(key("ArrowDown", { ctrlKey: true }), "typing", true)).toEqual({ action: "next" });
});
it("seeds Quick Filter on Right Alt or Ctrl+Alt typing including AltGr-mapped European letters", () => {
  // Windows AltGr (Ctrl+Alt) plain letter and QWERTZ y/z preservation
  expect(quickFilterSeedInput(key("h", { ctrlKey: true, altKey: true, code: "KeyH" }), true)).toBe("h");
  expect(quickFilterSeedInput(key("z", { ctrlKey: true, altKey: true, code: "KeyY" }), true)).toBe("z");
  // Slovenian AltGr-mapped letters fall back to the physical letter key
  expect(quickFilterSeedInput(key("[", { ctrlKey: true, altKey: true, code: "KeyF" }), true)).toBe("f");
  expect(quickFilterSeedInput(key("Đ", { ctrlKey: true, altKey: true, code: "KeyD" }), true)).toBe("d");
  expect(quickFilterSeedInput(key("€", { ctrlKey: true, altKey: true, code: "KeyE" }), true)).toBe("e");
  expect(quickFilterSeedInput(key("|", { ctrlKey: true, altKey: true, code: "KeyW" }), true)).toBe("w");
  // US keyboard Right Alt without Ctrl
  expect(quickFilterSeedInput(key("h", { altKey: true, code: "KeyH" }), true)).toBe("h");
  // Windows Chromium AltGraph quirk: ctrlKey and altKey are cleared while AltGraph modifier state is true
  const altGraph = { getModifierState: (name: string) => name === "AltGraph" };
  expect(quickFilterSeedInput(key("t", { code: "KeyT", ...altGraph }), true)).toBe("t");
  expect(quickFilterSeedInput(key("[", { code: "KeyF", ...altGraph }), true)).toBe("f");
  expect(quickFilterSeedInput(key("t", { code: "KeyT", ...altGraph }), false)).toBe("t");
  // AltGraph must never fall through into plain-typing Jump-to
  expect(filenameSearchInput(key("t", { code: "KeyT", ...altGraph }), "typing", false)).toBeNull();
  // Left Alt alone, plain typing, modifier keys, and editable targets do not seed Quick Filter
  expect(quickFilterSeedInput(key("h", { altKey: true, code: "KeyH" }), false)).toBeNull();
  expect(quickFilterSeedInput(key("h", { code: "KeyH" }), false)).toBeNull();
  expect(quickFilterSeedInput(key("AltGraph", { ctrlKey: true, altKey: true, code: "AltRight" }), true)).toBeNull();
  expect(quickFilterSeedInput(key("h", { ctrlKey: true, altKey: true, target: { tagName: "INPUT" } }), true)).toBeNull();
});

it("seeds Quick Filter for Right Alt + digits including European AltGr dead-key number rows and Numpad", () => {
  const altGraph = { getModifierState: (name: string) => name === "AltGraph" };
  // Slovenian / Central European AltGr+1..0 emit key="Dead" (accent dead keys)
  expect(quickFilterSeedInput(key("Dead", { ctrlKey: true, altKey: true, code: "Digit9", ...altGraph }), true)).toBe("9");
  expect(quickFilterSeedInput(key("Dead", { ctrlKey: true, altKey: true, code: "Digit0" }), false)).toBe("0");
  expect(quickFilterSeedInput(key("Dead", { code: "Digit5", ...altGraph }), true)).toBe("5");
  // Non-letter/non-digit dead keys still return null
  expect(quickFilterSeedInput(key("Dead", { ctrlKey: true, altKey: true, code: "BracketLeft", ...altGraph }), true)).toBeNull();
  // Numpad digits under Right Alt / AltGr
  expect(quickFilterSeedInput(key("9", { altKey: true, code: "Numpad9" }), true)).toBe("9");
  expect(quickFilterSeedInput(key("PageUp", { ctrlKey: true, altKey: true, code: "Numpad9", ...altGraph }), true)).toBe("9");
  // Plain dead key without Right Alt must not seed Quick Filter
  expect(quickFilterSeedInput(key("Dead", { code: "Digit9" }), false)).toBeNull();
});

it("resolves held Right Alt digits and US Right Alt chars inside the Quick Filter input without blocking AltGr symbols", () => {
  const altGraph = { getModifierState: (name: string) => name === "AltGraph" };
  // Holding Right Alt while typing 999 on European dead-key layout
  expect(quickFilterHeldRightAltChar(key("Dead", { ctrlKey: true, altKey: true, code: "Digit9", ...altGraph }), true)).toBe("9");
  expect(quickFilterHeldRightAltChar(key("9", { ctrlKey: true, altKey: true, code: "Numpad9", ...altGraph }), true)).toBe("9");
  // Ordinary AltGr symbols pass through natively
  expect(quickFilterHeldRightAltChar(key("@", { ctrlKey: true, altKey: true, code: "KeyV", ...altGraph }), true)).toBeNull();
  expect(quickFilterHeldRightAltChar(key("[", { ctrlKey: true, altKey: true, code: "KeyF", ...altGraph }), true)).toBeNull();
  // Holding Right Alt on US layout keeps digits and letters in the input; Left Alt still forwards
  expect(quickFilterHeldRightAltChar(key("9", { altKey: true, code: "Digit9" }), true)).toBe("9");
  expect(quickFilterHeldRightAltChar(key("b", { altKey: true, code: "KeyB" }), true)).toBe("b");
  expect(quickFilterHeldRightAltChar(key("9", { altKey: true, code: "Digit9" }), false)).toBeNull();
});
