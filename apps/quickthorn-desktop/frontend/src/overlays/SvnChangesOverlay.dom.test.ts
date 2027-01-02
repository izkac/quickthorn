/** @vitest-environment jsdom */
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { SvnChangeRow, SvnServerCheckState } from "../generated/api";
import { formatDateTime } from "../dateTimeFormat";
import { SvnChangesOverlay } from "./SvnChangesOverlay";

const { query, dispatch } = vi.hoisted(() => ({ query: vi.fn(), dispatch: vi.fn() }));
vi.mock("../api", () => ({ query }));
vi.mock("../coreCommandGateway", () => ({ coreCommands: { dispatch } }));

let dispose: (() => void) | undefined;

beforeEach(() => {
  query.mockReset();
  dispatch.mockReset().mockResolvedValue(null);
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: () => {} });
  Object.defineProperty(HTMLElement.prototype, "scrollIntoView", { configurable: true, value: () => {} });
});

afterEach(() => {
  dispose?.();
  document.body.replaceChildren();
});

const pageSize = 25;
const fixture = { root: "C:/working-copy", url: "file:///repo/trunk", range: [7, 9], total: pageSize + 1 };

function row(path: string, changes: Partial<SvnChangeRow> = {}): SvnChangeRow {
  return {
    path, content: "normal", properties: "none", tree_conflicted: false, switched: false,
    external: false, external_root: null, local_lock: false, out_of_date: null,
    server_lock_owner: null, can_jump: true, ...changes,
  };
}

function ready(rows: SvnChangeRow[], generation: number, server: SvnServerCheckState = "NotRun",
  refreshing = false, error: string | null = null) {
  return { SvnChanges: { Ready: {
    working_copy_root: fixture.root, repository_url: fixture.url, revision_range: fixture.range,
    generation, total: fixture.total, rows, partial: true, server_check: server, refreshing, error,
  } } };
}

function mount() {
  dispose = render(() => createComponent(SvnChangesOverlay, { onClose: () => {}, onJump: () => {} }), document.body);
}

function button(name: string) {
  const found = [...document.querySelectorAll("button")].find(node => node.textContent === name);
  expect(found).toBeDefined();
  return found!;
}

function option(path: string) {
  const found = [...document.querySelectorAll<HTMLElement>('[role="option"]')]
    .find(node => node.getAttribute("aria-label")?.startsWith(path + ". "));
  expect(found).toBeDefined();
  return found!;
}

function key(name: string, ctrlKey = false) {
  const list = document.querySelector('[role="listbox"]');
  expect(list).not.toBeNull();
  const event = new KeyboardEvent("keydown", { key: name, ctrlKey, bubbles: true, cancelable: true });
  list!.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
}

it("pages, refreshes and opens the highlighted available row from the keyboard", async () => {
  const missing = row("missing", { content: "missing", can_jump: false });
  const changed = row("dir/changed", { content: "modified", properties: "conflicted" });
  const next = row("next");
  const firstPage = ready([missing, changed], 1);
  const refreshed = ready([missing, changed], 2);
  query.mockResolvedValueOnce(firstPage).mockResolvedValueOnce(ready([next], 1))
    .mockResolvedValueOnce(firstPage).mockResolvedValueOnce(refreshed);
  dispatch.mockImplementation(command => typeof command === "object" ? new Promise(() => {}) : Promise.resolve(null));
  mount();
  await vi.waitFor(() => option(missing.path));
  key("Enter");
  expect(dispatch).not.toHaveBeenCalled();
  key("PageDown");
  await vi.waitFor(() => option(next.path));
  key("PageUp");
  await vi.waitFor(() => option(changed.path));
  key("ArrowDown");
  expect(option(changed.path).getAttribute("aria-selected")).toBe("true");
  expect(option(changed.path).getAttribute("aria-label")).toContain("Content: Modified, Properties: Conflicted");
  key("r", true);
  await vi.waitFor(() => expect(option(changed.path).hasAttribute("aria-disabled")).toBe(false));
  key("Enter");
  expect(dispatch.mock.calls).toEqual([
    ["RefreshSvnChanges"], [{ JumpSvnChange: { generation: refreshed.SvnChanges.Ready.generation, index: 1 } }],
  ]);
  expect(query.mock.calls.map(([request]) => request.SvnChanges.offset)).toEqual([0, pageSize, 0, 0]);
});

it("points to Version control settings when SVN integration is disabled", async () => {
  query.mockResolvedValueOnce({ SvnChanges: "Disabled" });
  mount();
  await vi.waitFor(() => expect(document.body.textContent).toContain("Settings → Version control"));
});

it("shows server-only rows with blank local columns and retains them after a failed retry", async () => {
  const updated = row("updated.txt", { out_of_date: true });
  const locked = row("locked.txt", { content: "none", out_of_date: false, server_lock_owner: "repo-user", can_jump: false });
  const checkedAt = Date.UTC(2026, 11, 3, 11) / 1000;
  const rows = [updated, locked];
  const clean = ready([], 1);
  clean.SvnChanges.Ready.total = 0;
  const checked = ready(rows, 2, { Done: { checked_at: checkedAt } });
  checked.SvnChanges.Ready.total = rows.length;
  const failed = ready(rows, 2, { AuthenticationFailed: "credentials required" });
  failed.SvnChanges.Ready.total = rows.length;
  query.mockResolvedValueOnce(clean).mockResolvedValueOnce(checked).mockResolvedValueOnce({
    SvnChanges: { Ready: { ...failed.SvnChanges.Ready, previous_server_check_at: checkedAt } },
  });
  mount();
  await vi.waitFor(() => expect(document.querySelector('[data-testid="svn-changes-clean"]')).not.toBeNull());
  button("Check server").click();
  await vi.waitFor(() => option(updated.path));
  expect(document.querySelector('[data-testid="svn-changes-clean"]')).toBeNull();
  for (const { path } of rows) {
    expect([...option(path).querySelectorAll(".git-changes__marker")].map(marker => marker.textContent))
      .toEqual([" ", " "]);
  }
  expect(option(locked.path).getAttribute("aria-disabled")).toBe("true");
  button("Check server").click();
  await vi.waitFor(() => expect(document.body.textContent).toMatch(/authentication failed.*credentials required/i));
  expect(document.body.textContent).toContain(formatDateTime(new Date(checkedAt * 1000), { seconds: true }));
  expect(option(updated.path).textContent).toContain("* Out of date");
  expect(option(locked.path).textContent).toContain("Lock owner: repo-user");
});

it("renders SVN headers, independent status columns and markers from an explicit server check", async () => {
  const property = row("property.txt", { properties: "modified" });
  const external = row("external", { content: "external", external: true });
  const modifiedExternal = row("file-external", { content: "modified", external: true });
  const changed = row("external/nested.txt", {
    content: "modified", properties: "conflicted", external_root: fixture.root + "/external",
    tree_conflicted: true, switched: true, local_lock: true,
  });
  const rows = [property, external, modifiedExternal, changed];
  const checkedAt = Date.UTC(2026, 11, 3, 11) / 1000;
  const owner = "repo-user";
  query.mockResolvedValueOnce(ready(rows, 1))
    .mockResolvedValueOnce(ready(rows, 0, "Running", true))
    .mockResolvedValueOnce(ready([property, external, { ...changed, out_of_date: true, server_lock_owner: owner }],
      2, { Done: { checked_at: checkedAt } }))
    .mockResolvedValueOnce(ready(rows, 3, { AuthenticationFailed: "credentials required" }));
  mount();
  await vi.waitFor(() => option(changed.path));
  const body = () => document.body.textContent ?? "";
  expect(body()).toContain(fixture.root);
  expect(body()).toContain(fixture.url);
  expect(body()).toContain(fixture.range.join("–"));
  expect(body()).toMatch(/partial coverage/i);
  const markers = (path: string) => [...option(path).querySelectorAll(".git-changes__marker")]
    .map(marker => marker.textContent);
  expect(markers(property.path)).toEqual([" ", "M"]);
  expect(markers(external.path)[0]).toBe("X");
  expect(markers(modifiedExternal.path)[0]).toBe("M");
  expect(option(modifiedExternal.path).textContent).toContain("X External");
  expect(markers(changed.path)).toEqual(["M", "C"]);
  expect(option(changed.path).textContent).toMatch(/tree conflict.*switched.*K/i);
  expect(option(changed.path).textContent).toContain(changed.external_root);
  expect(dispatch).not.toHaveBeenCalled();
  button("Check server").click();
  await vi.waitFor(() => expect(body()).toMatch(/Checking server/));
  expect(dispatch).toHaveBeenCalledWith("CheckSvnServer");
  await vi.waitFor(() => expect(body()).toContain(formatDateTime(new Date(checkedAt * 1000), { seconds: true })));
  expect(option(changed.path).textContent).toContain("* Out of date");
  expect(option(changed.path).textContent).toContain(owner);
  button("Check server").click();
  await vi.waitFor(() => expect(body()).toMatch(/authentication failed.*credentials required/i));
});

it("keeps the displayed page inactive during delayed paging and jumps from the new generation", async () => {
  const first = row("first");
  const next = row("next");
  const delivered = ready([next], 8);
  let deliver!: (answer: typeof delivered) => void;
  query.mockResolvedValueOnce(ready([first], 7))
    .mockImplementationOnce(() => new Promise(resolve => { deliver = resolve; }));
  dispatch.mockImplementation(() => new Promise(() => {}));
  mount();
  await vi.waitFor(() => option(first.path));
  button("Next").click();
  expect(option(first.path).getAttribute("aria-disabled")).toBe("true");
  option(first.path).click();
  expect(dispatch).not.toHaveBeenCalled();
  deliver(delivered);
  await vi.waitFor(() => option(next.path).click());
  expect(dispatch).toHaveBeenCalledWith({
    JumpSvnChange: { generation: delivered.SvnChanges.Ready.generation, index: pageSize },
  });
});

it("announces refresh and scan errors with stale rows and keeps unavailable rows inactive", async () => {
  const old = row("old");
  const missing = row("missing", { content: "missing", can_jump: false });
  query.mockResolvedValueOnce(ready([old], 1))
    .mockResolvedValueOnce(ready([old], 0, "NotRun", true))
    .mockResolvedValueOnce(ready([old], 2, "NotRun", false, "timed out"))
    .mockResolvedValueOnce(ready([missing], 3));
  mount();
  await vi.waitFor(() => option(old.path));
  button("Refresh").click();
  expect(dispatch).toHaveBeenCalledWith("RefreshSvnChanges");
  await vi.waitFor(() => expect(document.querySelector('[role="status"]')?.textContent).toMatch(/Refreshing/));
  expect(option(old.path).getAttribute("aria-disabled")).toBe("true");
  await vi.waitFor(() => expect(document.querySelector('[role="alert"]')?.textContent).toContain("timed out"));
  expect(option(old.path).getAttribute("aria-disabled")).toBe("true");
  button("Refresh").click();
  await vi.waitFor(() => expect(option(missing.path).getAttribute("aria-disabled")).toBe("true"));
});

it("keeps Refresh and Check server steadily disabled without flickering or recreating rows during polls", async () => {
  vi.useFakeTimers();
  try {
    const file = row("src/a.txt", { content: "modified" });
    query
      .mockResolvedValueOnce({ SvnChanges: "Pending" })
      .mockResolvedValueOnce({ SvnChanges: "Pending" })
      .mockResolvedValueOnce(ready([file], 1))
      .mockResolvedValueOnce(ready([file], 0, "NotRun", true))
      .mockResolvedValueOnce(ready([file], 0, "NotRun", true))
      .mockResolvedValueOnce(ready([file], 2, "NotRun", false));
    mount();

    const refreshBtn = document.querySelector<HTMLButtonElement>('[data-testid="svn-changes-refresh"]')!;
    const checkBtn = document.querySelector<HTMLButtonElement>('[data-testid="svn-changes-check"]')!;
    const pendingRefreshStates: boolean[] = [refreshBtn.disabled];
    const pendingObserver = new MutationObserver(() => pendingRefreshStates.push(refreshBtn.disabled));
    pendingObserver.observe(refreshBtn, { attributes: true, attributeFilter: ["disabled"] });

    await vi.advanceTimersByTimeAsync(150);
    expect(refreshBtn.disabled).toBe(true);
    expect(checkBtn.disabled).toBe(true);
    expect(pendingRefreshStates).toEqual([true]);

    await vi.advanceTimersByTimeAsync(150);
    pendingObserver.disconnect();
    expect(refreshBtn.disabled).toBe(false);
    expect(checkBtn.disabled).toBe(false);
    expect(pendingRefreshStates).toEqual([true, false]);

    refreshBtn.click();
    await vi.advanceTimersByTimeAsync(10);
    expect(refreshBtn.disabled).toBe(true);
    expect(checkBtn.disabled).toBe(true);

    const rowNode = option(file.path);
    const refreshStates: boolean[] = [];
    const nextBtn = document.querySelector<HTMLButtonElement>('[data-testid="svn-changes-next"]')!;
    const nextStates: boolean[] = [];
    const rObs = new MutationObserver(() => refreshStates.push(refreshBtn.disabled));
    const nObs = new MutationObserver(() => nextStates.push(nextBtn.disabled));
    rObs.observe(refreshBtn, { attributes: true, attributeFilter: ["disabled"] });
    nObs.observe(nextBtn, { attributes: true, attributeFilter: ["disabled"] });

    await vi.advanceTimersByTimeAsync(150);
    expect(refreshStates).toEqual([]);
    expect(nextStates).toEqual([]);
    expect(option(file.path)).toBe(rowNode);

    await vi.advanceTimersByTimeAsync(150);
    rObs.disconnect();
    nObs.disconnect();
    expect(refreshBtn.disabled).toBe(false);
    expect(refreshStates).toEqual([false]);
    expect(nextStates).toEqual([]);
  } finally {
    vi.useRealTimers();
  }
});

it("splits Windows backslash paths cleanly, formats single revisions, and strips verbatim prefixes on Windows", async () => {
  const originalUa = navigator.userAgent;
  Object.defineProperty(navigator, "userAgent", {
    configurable: true,
    value: "Mozilla/5.0 (Windows NT 10.0; Win64; x64)",
  });
  try {
    const winRow = row("trunk\\src\\app\\server\\data\\archived.info", { content: "unversioned" });
    query.mockResolvedValueOnce({
      SvnChanges: {
        Ready: {
          working_copy_root: "\\\\?\\S:\\demo",
          repository_url: "https://svn.example.test:8443/svn/demo",
          revision_range: [12345, 12345],
          generation: 1,
          total: 1,
          rows: [winRow],
          partial: false,
          server_check: "NotRun",
          refreshing: false,
          error: null,
        },
      },
    });
    mount();
    await vi.waitFor(() => option(winRow.path));
    const item = option(winRow.path);
    expect(item.querySelector(".git-changes__name")!.textContent).toBe("archived.info");
    expect(item.querySelector(".git-changes__folder")!.textContent).toBe("trunk\\src\\app\\server\\data\\");
    const body = document.body.textContent ?? "";
    expect(body).toContain("S:\\demo");
    expect(body).not.toContain("\\\\?\\S:\\demo");
    expect(body).toContain("r12345");
    expect(body).not.toContain("12345–12345");
  } finally {
    Object.defineProperty(navigator, "userAgent", { configurable: true, value: originalUa });
  }
});
