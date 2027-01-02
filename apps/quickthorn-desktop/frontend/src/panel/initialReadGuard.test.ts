import { afterEach, expect, it, vi } from "vitest";
import { guardInitialReadDispatch } from "./initialReadGuard";
import { paneInitialReading, registerFileSource, renderedFileSource } from "./fileSource";

const cleanups: (() => void)[] = [];
afterEach(() => { cleanups.splice(0).forEach(clean => clean()); });

it("initial loading offers no file source until its rows are revealed", () => {
  let reading = true;
  const source = { pane: "right" as const, tab: 3, source_id: 7, generation: 1, fallback_index: null };
  cleanups.push(registerFileSource("right", () => source, () => reading));
  expect(paneInitialReading("right")).toBe(true);
  expect(renderedFileSource("right")).toBeNull();
  reading = false;
  expect(renderedFileSource("right")).toEqual(source);
});

it.each(["file.copy", "file.delete", "file.activate", "file.rename", "cursor.down", "select.all", "nav.enter", "nav.open_in_other_pane", "nav.open_in_new_tab"])("initial loading refuses %s before dispatch", async id => {
  const next = vi.fn(async () => false);
  const explain = vi.fn();
  expect(await guardInitialReadDispatch(() => true, explain, next)(id)).toBe(true);
  expect(next).not.toHaveBeenCalled();
  expect(explain).toHaveBeenCalledWith(expect.stringContaining("Reading folder"));
});

it("a key typed during reading cannot act on unseen rows if the scan finishes during resolution", async () => {
  let reading = true;
  const next = vi.fn(async () => false);
  const action = guardInitialReadDispatch(() => reading, vi.fn(), next);
  reading = false;
  expect(await action("file.delete")).toBe(true);
  expect(next).not.toHaveBeenCalled();
});

it.each(["nav.parent", "nav.back", "nav.refresh", "listing.cancel", "panel.switch", "tab.next", "hotlist.go"])("initial loading keeps %s available", async id => {
  const next = vi.fn(async () => false);
  expect(await guardInitialReadDispatch(() => true, vi.fn(), next)(id)).toBe(false);
  expect(next).toHaveBeenCalledWith(id);
});

it("the completed list permits file commands again", async () => {
  const next = vi.fn(async () => false);
  expect(await guardInitialReadDispatch(() => false, vi.fn(), next)("file.copy")).toBe(false);
  expect(next).toHaveBeenCalledWith("file.copy");
});
