/** @vitest-environment jsdom */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import type { PaneChromeSnapshot, Query, QueryResult, Row, WindowResult, WorkspaceSnapshot } from "../generated/api";
import { CoreCommandGateway } from "../coreCommandGateway";
import { RIGHT_HOLD_MS } from "./rightButtonSelect";

const boundary = vi.hoisted(() => ({ query: vi.fn() }));
vi.mock("../api", () => ({ query: boundary.query }));
vi.mock("../events", () => ({ onFavoritesInvalidated: async () => () => {} }));
const { FilePanel } = await import("./FilePanel");

const parent: Row = { name: "..", is_parent: true, is_dir: true, is_hidden: false, is_symlink: false, selected: false, size: 0 };
const file = (name: string, selected = false): Row => ({ ...parent, name, is_parent: false, is_dir: false, selected });
let current: WindowResult;
let dispose: (() => void) | undefined;
const settle = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const rows = [parent, file("apple.txt"), file("beta.txt"), file("cedar.txt", true)];
  current = { source_id: 7, generation: 1, complete: true, enumeration_phase: "Complete", total: rows.length, has_parent_entry: true, cursor_index: 0, rows };
  const chrome: PaneChromeSnapshot = { path: "/fixture", provider_kind: "Virtual", provider_label: "Fixture", breadcrumbs: [], sort_key: "Name", sort_direction: "Asc", filter: null };
  boundary.query.mockImplementation(async (q: Query): Promise<QueryResult> =>
    typeof q !== "string" && "PaneChrome" in q ? { PaneChrome: chrome } : { Window: current });
});
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); vi.unstubAllGlobals(); vi.useRealTimers(); });

function mount(options: { selects: boolean; explorer?: boolean }) {
  const [revision, setRevision] = createSignal(0);
  const click = vi.fn(async () => true);
  const menu = vi.fn();
  const explorer = vi.fn();
  const host = document.createElement("div");
  document.body.append(host);
  dispose = render(() => createComponent(FilePanel, {
    tab: 3, total: 0, side: "right", chromeIdentity: "folder-a",
    get revision() { return revision(); },
    commandGateway: new CoreCommandGateway(vi.fn(async () => null)),
    refreshWorkspace: vi.fn(async () => ({ active_side: "right", left: { active_tab: 4 }, right: { active_tab: 3 } } as WorkspaceSnapshot)),
    rightClickSelects: options.selects,
    defaultSystemContextMenu: options.explorer === true,
    onSystemContextMenu: explorer,
    onDriveMenu: vi.fn(), onFavorites: vi.fn(), onRowClick: click, onRowToggle: vi.fn(), onRowActivate: vi.fn(),
    onContextMenu: menu, onBackgroundClick: vi.fn(), onBackgroundContextMenu: vi.fn(), onPointerDragDown: vi.fn(), onCursorRow: vi.fn(),
  }), host);
  const at = (name: string) => host.querySelector<HTMLElement>(`.row[aria-label="${name}"]`)!;
  const fire = (name: string, type: string, init: MouseEventInit = {}) =>
    at(name).dispatchEvent(new MouseEvent(type, { bubbles: type !== "mouseenter", cancelable: true, button: 2, buttons: 2, ...init }));
  const release = (name: string) => { fire(name, "mouseup", { buttons: 0 }); fire(name, "contextmenu", { buttons: 0 }); };
  return { click, menu, explorer, fire, release, setRevision };
}

it("a right click toggles the row's mark and opens no menu", async () => {
  const panel = mount({ selects: true, explorer: true });
  await settle();
  panel.fire("beta.txt", "mousedown");
  panel.release("beta.txt");
  await settle();
  await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS * 2);
  expect(panel.click.mock.calls).toEqual([[2, { ctrl: true, shift: false }]]);
  expect(panel.menu).not.toHaveBeenCalled();
  expect(panel.explorer).not.toHaveBeenCalled();
});

it("a right drag marks the rows it passes, and unmarks them from a marked row", async () => {
  const panel = mount({ selects: true });
  await settle();
  panel.fire("apple.txt", "mousedown");
  panel.fire("beta.txt", "mouseenter");
  panel.release("beta.txt");
  await settle();
  expect(panel.click.mock.calls).toEqual([
    [1, { ctrl: true, shift: false }],
    [2, { ctrl: true, shift: true, deselect: false }],
  ]);
  panel.click.mockClear();
  panel.fire("cedar.txt", "mousedown");
  panel.fire("beta.txt", "mouseenter");
  panel.release("beta.txt");
  await settle();
  expect(panel.click.mock.calls).toEqual([
    [3, { ctrl: true, shift: false }],
    [2, { ctrl: true, shift: true, deselect: true }],
  ]);
});

it("holding opens the Explorer menu for the pressed row without marking it", async () => {
  const panel = mount({ selects: true, explorer: true });
  await settle();
  panel.fire("beta.txt", "mousedown");
  await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS);
  expect(panel.explorer).toHaveBeenCalledTimes(1);
  expect(panel.explorer).toHaveBeenCalledWith(expect.objectContaining({
    index: 2, rightButtonHeld: true, source: expect.objectContaining({ source_id: 7, generation: 1, fallback_index: 2 }),
  }));
  panel.release("beta.txt");
  await settle();
  expect(panel.click).not.toHaveBeenCalled();
});

it("holding opens Quickthorn's menu where there is no Explorer menu", async () => {
  const panel = mount({ selects: true });
  await settle();
  panel.fire("beta.txt", "mousedown");
  await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS);
  expect(panel.menu).toHaveBeenCalledTimes(1);
  expect(panel.explorer).not.toHaveBeenCalled();
});

it("Shift+right-click still opens the other menu", async () => {
  const panel = mount({ selects: true, explorer: true });
  await settle();
  panel.fire("beta.txt", "mousedown", { shiftKey: true });
  panel.fire("beta.txt", "mouseup", { shiftKey: true, buttons: 0 });
  panel.fire("beta.txt", "contextmenu", { shiftKey: true, buttons: 0 });
  await settle();
  expect(panel.menu).toHaveBeenCalledTimes(1);
  expect(panel.click).not.toHaveBeenCalled();
});

it("does not mark another file when the listing moved under the press", async () => {
  const panel = mount({ selects: true });
  await settle();
  panel.fire("beta.txt", "mousedown");
  current = { ...current, generation: 2, total: 3, rows: [parent, file("beta.txt"), file("cedar.txt")] };
  panel.setRevision(1);
  await settle();
  await vi.advanceTimersByTimeAsync(50);
  panel.release("cedar.txt");
  await settle();
  expect(panel.click).not.toHaveBeenCalled();
});

it("opens the menu on a plain right press while the setting is off", async () => {
  const panel = mount({ selects: false });
  await settle();
  panel.fire("beta.txt", "mousedown");
  expect(panel.menu).toHaveBeenCalledTimes(1);
  panel.release("beta.txt");
  await settle();
  expect(panel.click).not.toHaveBeenCalled();
});
