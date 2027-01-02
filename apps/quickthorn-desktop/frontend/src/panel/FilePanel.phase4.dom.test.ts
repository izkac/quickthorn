/** @vitest-environment jsdom */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createComponent, createSignal } from "solid-js";
import { render } from "solid-js/web";
import type { Command, PaneChromeSnapshot, Query, QueryResult, Row, WindowResult, WorkspaceSnapshot } from "../generated/api";
import { CoreCommandGateway } from "../coreCommandGateway";
import { chordFromEvent } from "../keys/chord";
import { focusQuickFilter } from "./quickFilterFocus";
import { previewSelectionCommand } from "./selectionPreview";

const boundary = vi.hoisted(() => ({ query: vi.fn() }));
vi.mock("../api", () => ({ query: boundary.query }));
vi.mock("../events", () => ({ onFavoritesInvalidated: async () => () => {} }));
const { FilePanel } = await import("./FilePanel");
let dispose: (() => void) | undefined;
const parent: Row = { name: "..", is_parent: true, is_dir: true, is_hidden: false, is_symlink: false, selected: false, size: 0 };
const apple: Row = { ...parent, name: "apple.txt", is_parent: false, is_dir: false };
const beta: Row = { ...apple, name: "beta.txt" };
let current: WindowResult;
let chrome: PaneChromeSnapshot;
const settle = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  current = { source_id: 7, generation: 1, complete: true, enumeration_phase: "Complete", total: 0, has_parent_entry: true, cursor_index: 0, rows: [parent] };
  chrome = { path: "/fixture", provider_kind: "Virtual", provider_label: "Fixture", breadcrumbs: [], sort_key: "Name", sort_direction: "Asc", filter: null };
  boundary.query.mockImplementation(async (q: Query): Promise<QueryResult> => {
    if (typeof q !== "string" && "PaneChrome" in q) return { PaneChrome: chrome };
    return { Window: current };
  });
});
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); vi.unstubAllGlobals(); vi.useRealTimers(); });

function mount(pointer?: { click?: () => Promise<boolean>; toggle?: () => Promise<boolean> }) {
  const [revision, setRevision] = createSignal(0);
  const activate = vi.fn();
  const click = vi.fn(pointer?.click ?? (() => undefined));
  const toggle = vi.fn(pointer?.toggle ?? (() => undefined));
  const workspace = vi.fn(async () => ({ active_side: "right", left: { active_tab: 4 }, right: { active_tab: 3 } } as WorkspaceSnapshot));
  const send = vi.fn(async (command: Command) => {
    if (typeof command === "object" && "SetFilter" in command) {
      const pattern = command.SetFilter.pattern;
      chrome = { ...chrome, filter: pattern || null };
      current = { ...current, generation: current.generation + 1, total: pattern ? 1 : 2, cursor_index: 1, rows: pattern ? [parent, beta] : [parent, apple, beta] };
    }
    return null;
  });
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(FilePanel, {
    tab: 3, total: 0, side: "right", chromeIdentity: "folder-a",
    get revision() { return revision(); },
    commandGateway: new CoreCommandGateway(send),
    refreshWorkspace: workspace,
    onDriveMenu: vi.fn(), onFavorites: vi.fn(), onRowClick: click, onRowToggle: toggle, onRowActivate: activate,
    onContextMenu: vi.fn(), onBackgroundClick: vi.fn(), onBackgroundContextMenu: vi.fn(), onPointerDragDown: vi.fn(), onCursorRow: vi.fn(),
  }), host);
  return { host, activate, send, workspace, click, toggle, setRevision, list: () => host.querySelector<HTMLElement>(".panel__scroller")!, input: () => host.querySelector<HTMLInputElement>(".panel__quick-filter-input") ?? host.querySelector<HTMLInputElement>('input[type="search"]')! };
}

it("double-click sends the clicked row's entry token so core can follow it", async () => {
  current = { ...current, total: 1, rows: [parent, { ...apple, entry_token: "t-apple" }] };
  const panel = mount(); await settle();
  const row = panel.host.querySelector<HTMLElement>('.row[aria-label="apple.txt"]');
  row!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  expect(panel.activate).toHaveBeenCalledWith(expect.objectContaining({ index: 1, source_id: 7, generation: 1, entry_token: "t-apple" }));
});

/** What the browser sends for one click: a dblclick follows only click number two. */
function nativeClick(row: HTMLElement, detail: number) {
  row.dispatchEvent(new MouseEvent("click", { bubbles: true, detail }));
  if (detail === 2) row.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, detail }));
}

it.each([
  ["counted on", [1, 2, 3, 4, 5, 6]],
  ["capped at three", [1, 2, 3, 3, 3, 3]],
])("rapid clicks on the parent row go up once per two clicks (%s)", async (_name, details) => {
  const panel = mount(); await settle();
  const row = panel.host.querySelector<HTMLElement>(".row--parent")!;
  const ups = details.map(detail => { nativeClick(row, detail); return panel.activate.mock.calls.length; });
  expect(ups).toEqual([0, 1, 1, 2, 2, 3]);
  expect(panel.activate).toHaveBeenLastCalledWith(expect.objectContaining({ index: 0, source_id: 7, tab: 3 }));
});

it("rapid clicks on a file open it once, and a leftover click does not count for the parent row", async () => {
  current = { ...current, total: 1, rows: [parent, apple] };
  const panel = mount(); await settle();
  const up = panel.host.querySelector<HTMLElement>(".row--parent")!;
  const file = panel.host.querySelector<HTMLElement>('.row[aria-label="apple.txt"]')!;
  [1, 2, 3, 4].forEach(detail => nativeClick(file, detail));
  expect(panel.activate).toHaveBeenCalledTimes(1);
  [1, 2, 3].forEach(detail => nativeClick(up, detail));
  expect(panel.activate).toHaveBeenCalledTimes(2);
  [1, 2].forEach(detail => nativeClick(file, detail));
  nativeClick(up, 3);
  expect(panel.activate).toHaveBeenCalledTimes(3);
});

it("phase4 retains an actionable parent row above the empty-folder hint", async () => {
  const panel = mount(); await settle();
  const row = panel.host.querySelector<HTMLElement>(".row--parent");
  expect(row).not.toBeNull();
  expect(row?.querySelector('input[type="checkbox"]')).toBeNull();
  expect(panel.host.textContent).toContain("This folder is empty");
  row!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  expect(panel.activate).toHaveBeenCalledWith(expect.objectContaining({ index: 0, source_id: 7, tab: 3 }));
});

it.each([
  ["Enter", "Enter", false],
  ["ArrowDown", "Down", true],
  ["ArrowUp", "Up", true],
  ["PageDown", "PgDn", true],
  ["F3", "F3", false],
  ["F5", "F5", false],
  ["F8", "F8", false],
  ["Insert", "Insert", true],
])("phase4 %s from quick filter commits once and forwards %s (keeps filter focus: %s)", async (key, chord, keepsFilterFocus) => {
  current = { ...current, total: 2, rows: [parent, apple, beta] };
  const panel = mount(); await settle();
  const received: (string | null)[] = [];
  function onKey(event: KeyboardEvent) {
    if (event.target === panel.list() && document.activeElement === panel.list() && chrome.filter === "beta") {
      received.push(chordFromEvent(event));
    }
  }
  panel.host.querySelector<HTMLButtonElement>(".panel__filter-toggle")!.click();
  await settle();
  const input = panel.input();
  input.focus(); input.value = "beta"; input.dispatchEvent(new Event("input", { bubbles: true }));
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  window.addEventListener("keydown", onKey);
  try {
    input.dispatchEvent(event);
    await vi.advanceTimersByTimeAsync(200); await settle();
  } finally {
    window.removeEventListener("keydown", onKey);
  }
  expect(event.defaultPrevented).toBe(true);
  expect(document.activeElement).toBe(keepsFilterFocus ? input : panel.list());
  expect(panel.host.querySelector(".row--cursor")?.getAttribute("aria-label")).toBe("beta.txt");
  expect(received).toEqual([chord]);
  expect(panel.send.mock.calls.filter(([command]) => typeof command === "object" && "SetFilter" in command)).toEqual([[{ SetFilter: { pattern: "beta" } }]]);
});

it.each([["Enter", "Enter", false], ["ArrowDown", "Down", true], ["ArrowUp", "Up", true]])("Right Alt quick filter forwards the first %s to the focused results exactly once", async (key, chord, keepsFilterFocus) => {
  current = { ...current, total: 2, rows: [parent, apple, beta] };
  const panel = mount(); await settle();
  const received: (string | null)[] = [];
  function onKey(event: KeyboardEvent) {
    if (event.target === panel.list() && document.activeElement === panel.list() && chrome.filter === "b") {
      received.push(chordFromEvent(event));
    }
  }
  focusQuickFilter("right", "b");
  await settle();
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
  window.addEventListener("keydown", onKey);
  try {
    panel.input().dispatchEvent(event);
    await vi.advanceTimersByTimeAsync(200); await settle();
  } finally {
    window.removeEventListener("keydown", onKey);
  }
  expect(event.defaultPrevented).toBe(true);
  expect(document.activeElement).toBe(keepsFilterFocus ? panel.input() : panel.list());
  expect(received).toEqual([chord]);
  expect(panel.activate).not.toHaveBeenCalled();
});

it("keeps filter input focus and caret after ArrowDown so typing continues narrowing the filter", async () => {
  current = { ...current, total: 2, rows: [parent, apple, beta] };
  const panel = mount(); await settle();
  focusQuickFilter("right", "b");
  await settle();
  const input = panel.input();
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(document.activeElement).toBe(input);
  expect(input.selectionStart).toBe(1);
  // Typing further appends to the still-focused filter input.
  input.value = "be";
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(chrome.filter).toBe("be");
  // Holding AltGr while pressing a dead-key digit inserts the digit cleanly into the filter.
  const deadDigit = new KeyboardEvent("keydown", { key: "Dead", code: "Digit9", ctrlKey: true, altKey: true, bubbles: true, cancelable: true });
  input.dispatchEvent(deadDigit);
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(deadDigit.defaultPrevented).toBe(true);
  expect(input.value).toBe("be9");
  expect(chrome.filter).toBe("be9");
});

it("does not forward a quick-filter arrow if focus left the input during commit", async () => {
  const panel = mount(); await settle();
  const step = vi.fn();
  panel.list().addEventListener("keydown", step);
  focusQuickFilter("right", "b");
  await settle();
  panel.input().dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
  const other = document.createElement("button");
  document.body.append(other);
  other.focus();
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(document.activeElement).toBe(other);
  expect(step).not.toHaveBeenCalled();
});

it("phase4 Escape in filtered results clears the filter and leaves focus on the list", async () => {
  chrome = { ...chrome, filter: "beta" };
  current = { ...current, total: 1, rows: [parent, beta], cursor_index: 1 };
  const panel = mount(); await settle();
  panel.list().focus();
  const event = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  panel.list().dispatchEvent(event);
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(event.defaultPrevented).toBe(true);
  expect(chrome.filter).toBeNull();
  expect(document.activeElement).toBe(panel.list());
});

it("phase4 composing Enter leaves filter ownership with the text input", async () => {
  const panel = mount(); await settle();
  panel.host.querySelector<HTMLButtonElement>(".panel__filter-toggle")!.click(); await settle();
  const input = panel.input(); input.focus();
  const event = new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true, cancelable: true });
  input.dispatchEvent(event); await settle();
  expect(event.defaultPrevented).toBe(false);
  expect(panel.send).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(input);
});

it.each(["stale tab", "replaced source", "refused command"])("phase4 filter Enter cannot steal focus after a %s", async scenario => {
  current = { ...current, total: 2, rows: [parent, apple, beta] };
  const panel = mount(); await settle();
  panel.host.querySelector<HTMLButtonElement>(".panel__filter-toggle")!.click(); await settle();
  if (scenario === "stale tab") panel.workspace.mockResolvedValue({ active_side: "right", left: { active_tab: 4 }, right: { active_tab: 999 } } as WorkspaceSnapshot);
  if (scenario === "refused command") panel.send.mockRejectedValueOnce(new Error("fixture refusal"));
  if (scenario === "replaced source") current = { ...current, source_id: 8 };
  const input = panel.input(); input.focus(); input.value = "beta";
  input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  await vi.advanceTimersByTimeAsync(200); await settle();
  expect(document.activeElement).toBe(input);
  expect(panel.activate).not.toHaveBeenCalled();
});

function selectionFixture() {
  current = { ...current, total: 2, rows: [parent, apple, beta], cursor_index: 1,
    selection_context: { revision: 0, context_revision: 0, range: null } } as WindowResult;
}
function fileRow(host: HTMLElement, name: string) {
  return [...host.querySelectorAll<HTMLElement>(".row")].find(row => row.getAttribute("aria-label") === name)!;
}

it("phase4 previews a click before core finishes and drops it on refusal", async () => {
  selectionFixture();
  let release!: (accepted: boolean) => void;
  const panel = mount({ click: () => new Promise(resolve => { release = resolve; }) }); await settle();
  fileRow(panel.host,"beta.txt").click();
  expect(panel.host.querySelector(".row--cursor")?.getAttribute("aria-label")).toBe("beta.txt");
  release(false); await settle();
  expect(panel.host.querySelector(".row--cursor")?.getAttribute("aria-label")).toBe("apple.txt");
});

it("phase4 previews a checkbox mark immediately without changing authoritative rows", async () => {
  selectionFixture();
  let release!: (accepted: boolean) => void;
  const panel = mount({ toggle: () => new Promise(resolve => { release = resolve; }) }); await settle();
  const check = fileRow(panel.host,"beta.txt").querySelector<HTMLInputElement>('input[type="checkbox"]')!;
  check.click();
  expect(check.checked).toBe(true);
  expect(fileRow(panel.host,"beta.txt").classList.contains("row--selected")).toBe(true);
  expect(current.rows[2]!.selected).toBe(false);
  release(false); await settle();
  expect(fileRow(panel.host,"beta.txt").classList.contains("row--selected")).toBe(false);
});

it("phase4 previews Insert and Shift range on rendered rows before dispatch settles", async () => {
  selectionFixture(); const panel = mount(); await settle();
  const inserted = previewSelectionCommand("right","select.toggle",null)!;
  expect(fileRow(panel.host,"apple.txt").classList.contains("row--selected")).toBe(true);
  expect(fileRow(panel.host,"beta.txt").classList.contains("row--cursor")).toBe(true);
  inserted(false); await settle();
  const ranged = previewSelectionCommand("right","select.range_down",{additive:false})!;
  for (const name of ["apple.txt","beta.txt"]) expect(fileRow(panel.host,name).classList.contains("row--selected")).toBe(true);
  expect(panel.host.querySelector(".row--parent")?.classList.contains("row--selected")).toBe(false);
  ranged(false); await settle();
  expect(panel.host.querySelectorAll(".row--selected")).toHaveLength(0);
});

it("phase4 does not repaint an older mark while two checkbox commands are acknowledged", async () => {
  selectionFixture(); const releases: Array<(accepted:boolean)=>void> = [];
  const panel = mount({toggle:() => new Promise(resolve => releases.push(resolve))}); await settle();
  const check = fileRow(panel.host,"beta.txt").querySelector<HTMLInputElement>('input[type="checkbox"]')!;
  check.click(); check.click();
  expect(check.checked).toBe(false);
  releases[0]!(true); releases[1]!(true); await settle();
  current = {...current,cursor_index:2,rows:[parent,apple,{...beta,selected:true}],selection_context:{revision:1,context_revision:1,range:null}};
  panel.setRevision(1); await settle();
  expect(fileRow(panel.host,"beta.txt").classList.contains("row--selected")).toBe(false);
  current = {...current,rows:[parent,apple,beta],selection_context:{revision:2,context_revision:2,range:null}};
  panel.setRevision(2); await settle();
  expect(check.checked).toBe(false);
});

it("phase4 resets a click preview on source replacement and ignores an old refusal", async () => {
  selectionFixture(); const releases: Array<(accepted:boolean)=>void> = [];
  const panel = mount({click:() => new Promise(resolve => releases.push(resolve))}); await settle();
  fileRow(panel.host,"beta.txt").click();
  current = {...current,source_id:99}; panel.setRevision(1); await settle();
  expect(fileRow(panel.host,"apple.txt").classList.contains("row--cursor")).toBe(true);
  fileRow(panel.host,"beta.txt").click();
  releases[0]!(false); await settle();
  expect(fileRow(panel.host,"beta.txt").classList.contains("row--cursor")).toBe(true);
  releases[1]!(false); await settle();
  expect(fileRow(panel.host,"apple.txt").classList.contains("row--cursor")).toBe(true);
});

// UX-23: with the Ext column beside it, Name shows a file's stem (Total
// Commander); a folder keeps its whole name, dots included. The row's
// accessible name stays the full filename.
it("shows a file's stem in Name and a folder's full name", async () => {
  const folder: Row = { ...parent, name: "release.v2", is_parent: false };
  current = { ...current, total: 2, rows: [parent, folder, apple] };
  const panel = mount(); await settle();
  const file = panel.host.querySelector<HTMLElement>('.row[aria-label="apple.txt"]')!;
  expect(file.querySelector(".row__name")?.textContent).toBe("apple");
  expect(file.querySelector(".row__extension")?.textContent).toBe("txt");
  const dir = panel.host.querySelector<HTMLElement>('.row[aria-label="release.v2"]')!;
  expect(dir.querySelector(".row__name")?.textContent).toBe("release.v2");
  expect(dir.querySelector(".row__extension")?.textContent).toBe("");
});

// UX-23: dragging a resizable column's left edge previews on every move and
// completes once, starting from the header cells' rendered widths; a press
// on the edge never sorts.
it("resizes a column from its header edge without sorting", async () => {
  current = { ...current, total: 1, rows: [parent, apple] };
  const previews: unknown[] = [];
  const completes: unknown[] = [];
  const [revision] = createSignal(0);
  const send = vi.fn(async () => null);
  const host = document.createElement("div"); document.body.append(host);
  dispose = render(() => createComponent(FilePanel, {
    tab: 3, total: 0, side: "right", chromeIdentity: "folder-a",
    get revision() { return revision(); },
    commandGateway: new CoreCommandGateway(send),
    refreshWorkspace: vi.fn(async () => ({ active_side: "right", left: { active_tab: 4 }, right: { active_tab: 3 } } as WorkspaceSnapshot)),
    onDriveMenu: vi.fn(), onFavorites: vi.fn(), onRowClick: vi.fn(), onRowToggle: vi.fn(), onRowActivate: vi.fn(),
    onContextMenu: vi.fn(), onBackgroundClick: vi.fn(), onBackgroundContextMenu: vi.fn(), onPointerDragDown: vi.fn(), onCursorRow: vi.fn(),
    onColumnWidthsPreview: (w: unknown) => previews.push(w),
    onColumnWidthsComplete: (w: unknown) => completes.push(w),
  }), host);
  await settle();
  const widths: Record<string, number> = { Ext: 64, Size: 80, Mtime: 128 };
  for (const [key, width] of Object.entries(widths)) {
    const button = host.querySelector<HTMLElement>(`[data-testid="pane-right-sort-${key.toLowerCase()}"]`);
    expect(button, `${key} header`).toBeTruthy();
    button!.getBoundingClientRect = () => ({ width } as DOMRect);
  }
  const handle = host.querySelector<HTMLElement>('[data-testid="pane-right-resize-modified"]')!;
  expect(handle).not.toBeNull();
  const mouse = (target: EventTarget, type: string, clientX: number) =>
    target.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientX }));
  const callsBefore = send.mock.calls.length;
  mouse(handle, "mousedown", 500);
  mouse(window, "mousemove", 480);
  mouse(window, "mouseup", 460);
  mouse(window, "mousemove", 300); // after release: no further preview
  handle.click();
  await settle();
  expect(previews).toEqual([
    { ext: 64, size: 80, modified: 148 },
    { ext: 64, size: 80, modified: 168 },
  ]);
  expect(completes).toEqual([{ ext: 64, size: 80, modified: 168 }]);
  expect(send.mock.calls.length, "a press on the edge never sorts").toBe(callsBefore);
  // Discriminating: the header itself still sorts.
  host.querySelector<HTMLElement>('[data-testid="pane-right-sort-mtime"]')!.click();
  await settle();
  expect(send.mock.calls.length).toBeGreaterThan(callsBefore);
});

it("shows a spinner in the Size cell while Space sizes a folder, then the size", async () => {
  const folder: Row = { ...parent, name: "photos", is_parent: false, size: 4096, dir_size_pending: true };
  current = { ...current, total: 1, rows: [parent, folder] };
  const panel = mount(); await settle();
  const cell = () => panel.host.querySelectorAll<HTMLElement>(".row__size")[1]!;
  expect(cell().querySelector('.action-spinner[aria-label="Calculating size"]')).not.toBeNull();
  expect(cell().textContent).toBe("");
  current = { ...current, generation: 2, rows: [parent, { ...folder, size: 2048, dir_size_pending: false, dir_size_computed: true }] };
  panel.setRevision(1); await settle(); await vi.advanceTimersByTimeAsync(500); await settle();
  expect(cell().querySelector(".action-spinner")).toBeNull();
  expect(cell().textContent).toBe("2.0 KB");
});
