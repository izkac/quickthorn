/** @vitest-environment jsdom */
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import { CoreCommandGateway } from "./coreCommandGateway";
import { TransferRequestDialog } from "./keys/TransferRequestDialog";
import type { Command, Query, QueryResult, TransferValidation } from "./generated/api";
import { shouldSuppressChords, type OverlayChordState } from "./overlays/suppress";

let dispose: (() => void) | undefined;
beforeAll(() => {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); this.dispatchEvent(new Event("close")); };
  HTMLElement.prototype.getClientRects = function () { return [{ width: 80, height: 24 }] as unknown as DOMRectList; };
});
afterEach(() => { dispose?.(); dispose = undefined; document.body.innerHTML = ""; vi.useRealTimers(); });
async function flush() { for (let i = 0; i < 30; i++) await Promise.resolve(); }
function deferred<T>() { let resolve!: (v: T) => void; const promise = new Promise<T>(yes => { resolve = yes; }); return { promise, resolve }; }
function valid(capture: number, destination: string): TransferValidation { return { capture, destination, interpretation: "Directory", refusal: null, resolved_destination: destination }; }
function buttonNamed(host: HTMLElement, name: string): HTMLButtonElement {
  const button = Array.from(host.querySelectorAll("button")).find(
    candidate => (candidate.getAttribute("aria-label") ?? candidate.textContent?.trim()) === name,
  );
  if (button == null) throw new Error(`Could not find transfer button named "${name}"`);
  return button;
}
function fixture(options: { probe?: (v: {capture: number; destination: string}) => Promise<TransferValidation>; confirm?: (c: {capture: number; destination: string}) => Promise<QueryResult> } = {}) {
  let capture = 0;
  const commands: Command[] = [];
  const queries: Query[] = [];
  const opener = document.createElement("button"); opener.textContent = "Source pane"; document.body.append(opener); opener.focus();
  const gateway = new CoreCommandGateway(async command => {
    commands.push(command);
    if (typeof command !== "string" && "ConfirmTransfer" in command) {
      const c = command.ConfirmTransfer;
      return options.confirm ? options.confirm(c) : { TransferConfirmation: { validation: valid(c.capture, c.destination), job: c.capture } };
    }
    return null;
  }, async q => {
    queries.push(q);
    if (typeof q !== "string" && "PrepareTransfer" in q) return { TransferDraft: { capture: ++capture, operation: q.PrepareTransfer.operation, count: 1, total_bytes: 13, destination: q.PrepareTransfer.same_folder ? "/src/notes.old.txt" : "/out", origin: { kind: "pane", pane: "left" } } };
    if (typeof q !== "string" && "ValidateTransfer" in q) { const v = q.ValidateTransfer; return { TransferValidation: options.probe ? await options.probe(v) : valid(v.capture, v.destination) }; }
    return { TransferReleased: { capture } };
  });
  const host = document.createElement("div"); document.body.append(host);
  async function open(id = "file.copy") {
    await gateway.execute(id);
    dispose = render(() => TransferRequestDialog({ requests: gateway.transfers }), host);
    await flush();
    const dialog = host.querySelector("dialog")!;
    const select = dialog.querySelectorAll.bind(dialog);
    // jsdom29 groups mixed selectors by selector arm. Browsers promise document
    // order; restore that DOM contract only in this fixture, leaving the real
    // shared focus helper and the key event/active-element assertions intact.
    dialog.querySelectorAll = (<T extends Element>(selector: string): NodeListOf<T> => {
      const nodes = Array.from(select<T>(selector));
      nodes.sort((a, b) => a === b ? 0 : a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1);
      return nodes as unknown as NodeListOf<T>;
    }) as typeof dialog.querySelectorAll;
    return host.querySelector("input")!;
  }
  function key(target: HTMLElement, key: string, init: KeyboardEventInit = {}) { target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, key, ...init })); }
  return { gateway, commands, queries, host, opener, open, key };
}

it("5.4 initial destination focus, native close lifecycle and source focus return", async () => {
  const f = fixture(); const input = await f.open();
  expect(document.activeElement).toBe(input);
  buttonNamed(f.host, "Cancel").click();
  await flush();
  expect(f.host.querySelector("dialog")?.open).toBe(false);
  expect(f.gateway.transfers.state()).toBeNull();
  expect(document.activeElement).toBe(f.opener);
  expect(f.commands).toEqual([]);
});

it("Shift+F5 opens Copy on the file's own path with just its name selected", async () => {
  const f = fixture(); const input = await f.open("file.copy_same_folder");
  expect(f.commands).toEqual([]);
  expect(input.value).toBe("/src/notes.old.txt");
  expect(input.value.slice(input.selectionStart!, input.selectionEnd!)).toBe("notes.old");
});

it("5.4 IME/repeat Enter cannot submit; ordinary Enter confirms once and closes", async () => {
  const f = fixture(); const input = await f.open();
  f.key(input, "Enter", { isComposing: true });
  f.key(input, "Enter", { repeat: true });
  await flush(); expect(f.commands).toEqual([]);
  f.key(input, "Enter"); f.key(input, "Enter"); await flush();
  expect(f.commands).toEqual([{ ConfirmTransfer: { capture: 1, destination: "/out", interpretation: "Directory" } }]);
  expect(f.gateway.transfers.state()).toBeNull();
});

it("5.4 Tab wraps within the modal and overlay suppresses pane chords", async () => {
  const f = fixture(); await f.open();
  const close = buttonNamed(f.host, "Close");
  const copy = buttonNamed(f.host, "Copy");
  copy.focus();
  f.key(copy, "Tab"); expect(document.activeElement).toBe(close);
  f.key(close, "Tab", { shiftKey: true }); expect(document.activeElement).toBe(copy);
  expect(shouldSuppressChords({ transferRequestOpen: true } as unknown as OverlayChordState)).toBe(true);
});

it("5.4 stale input and oversized cleared echo never become confirmation authority", async () => {
  const blocked = deferred<TransferValidation>(); let first = true;
  const f = fixture({ probe: async v => { if (first) { first = false; return blocked.promise; } return { ...valid(v.capture, ""), interpretation: null, refusal: "InvalidPath" }; } });
  await f.open(); f.gateway.transfers.edit("x".repeat(1025)); await flush();
  blocked.resolve(valid(1, "/out")); await flush();
  await f.gateway.transfers.confirm();
  expect(f.commands).toEqual([]);
  expect(f.gateway.transfers.state()?.destination).toBe("x".repeat(1025));
  expect(f.host.textContent).toContain("1024 bytes");
});

it("5.4 late already-accepted confirmation cannot close a newer dialog", async () => {
  const accepted = deferred<QueryResult>();
  const f = fixture({ confirm: () => accepted.promise }); const input = await f.open();
  f.key(input, "Enter"); await flush();
  buttonNamed(f.host, "Cancel").click();
  await f.gateway.execute("file.move"); await flush();
  const owner = f.gateway.transfers.state()?.owner;
  accepted.resolve({ TransferConfirmation: { validation: valid(1, "/out"), job: 91 } }); await flush();
  expect(f.gateway.transfers.state()?.owner).toBe(owner);
  expect(f.gateway.transfers.state()?.operation).toBe("Move");
  expect(f.gateway.transfers.state()?.accepted).toBe(false);
  expect(f.gateway.transfers.state()?.validation?.capture).toBe(2);
  expect(f.gateway.transfers.state()?.validation?.refusal).toBeNull();
  expect(f.commands.filter(c => typeof c !== "string" && "ConfirmTransfer" in c)).toHaveLength(1);
});

it("5.4 a fresh confirmation refusal stays open and editable with its typed reason", async () => {
  const f = fixture({ confirm: async c => ({ TransferConfirmation: { validation: { ...valid(c.capture, c.destination), refusal: "MissingDirectory" }, job: null } }) });
  const input = await f.open(); f.key(input, "Enter"); await flush();
  expect(f.host.querySelector("dialog")?.open).toBe(true);
  expect(input.disabled).toBe(false);
  expect(f.host.textContent).toContain("folder does not exist");
  expect(f.gateway.transfers.state()?.accepted).toBe(false);
});

it("5.4 Busy retries the current editable input with one admitted request at a time", async () => {
  vi.useFakeTimers(); let probes = 0;
  const f = fixture({ probe: async v => ++probes === 1 ? { ...valid(v.capture, v.destination), refusal: "Busy" } : valid(v.capture, v.destination) });
  await f.open(); expect(f.host.textContent).toContain("previous destination check");
  await vi.advanceTimersByTimeAsync(300);
  expect(f.gateway.transfers.state()?.validation?.refusal).toBeNull();
  expect(probes).toBe(2);
});

it("5.4 replacing a native dialog releases its old capture even when close event arrives after new owner", async () => {
  const f = fixture(); await f.open();
  const dialog = f.host.querySelector("dialog")!;
  dialog.close = function () { this.removeAttribute("open"); queueMicrotask(() => this.dispatchEvent(new Event("close"))); };
  await f.gateway.execute("file.move"); await flush();
  expect(f.queries).toContainEqual({ ReleaseTransfer: { capture: 1 } });
  expect(f.gateway.transfers.state()?.operation).toBe("Move");
  expect(f.gateway.transfers.state()?.draft?.capture).toBe(2);
});

it("5.4 destination provider work leaves unrelated gateway commands responsive", async () => {
  const blocked = deferred<TransferValidation>();
  const f = fixture({ probe: () => blocked.promise }); await f.open();
  let switched = false;
  void f.gateway.execute("panel.switch").then(() => { switched = true; }); await flush();
  expect(switched).toBe(true);
  expect(f.commands).toEqual([{ Execute: { id: "panel.switch" } }]);
  blocked.resolve(valid(1, "/out")); await flush();
});

it.each([
  ["ExactPath", "Directory", "keyboard"], ["Directory", "ExactPath", "keyboard"],
  ["ExactPath", "Directory", "button"], ["Directory", "ExactPath", "button"],
] as const)("5.4 I1 %s to %s needs a second explicit %s confirmation of the same capture/path", async (before, after, activation) => {
  let meaning: "Directory" | "ExactPath" = before;
  let attempts = 0;
  const accepted: number[] = [];
  const f = fixture({
    probe: async v => ({ ...valid(v.capture, v.destination), interpretation: meaning }),
    confirm: async c => {
      const validation = { ...valid(c.capture, c.destination), interpretation: meaning };
      if (++attempts === 1) return { TransferConfirmation: { validation: { ...validation, refusal: "InterpretationChanged" }, job: null } };
      accepted.push(c.capture);
      return { TransferConfirmation: { validation, job: c.capture } };
    },
  });
  const input = await f.open();
  f.gateway.transfers.edit("/out/new leaf"); await flush();
  const capture = f.gateway.transfers.state()!.draft!.capture;
  const destination = input.value;
  expect(f.gateway.transfers.state()?.validation?.interpretation).toBe(before);
  meaning = after; // A provider-side directory appeared/disappeared after validation.
  f.key(input, "Enter"); await flush();
  expect(attempts).toBe(1); expect(accepted).toEqual([]);
  expect(f.host.querySelector("dialog")?.open).toBe(true);
  expect(f.host.textContent).toContain(after === "Directory" ? "Directory:" : "Exact path:");
  expect(f.host.textContent).toContain("meaning changed");
  expect(input.value).toBe(destination);
  expect(f.gateway.transfers.state()?.draft?.capture).toBe(capture);
  if (activation === "button") {
    const button = buttonNamed(f.host, "Copy");
    expect(button.disabled).toBe(false);
    button.click();
  } else f.key(input, "Enter");
  await flush();
  expect(attempts).toBe(2); expect(accepted).toEqual([capture]);
  expect(f.commands).toEqual([
    { ConfirmTransfer: { capture, destination, interpretation: before } },
    { ConfirmTransfer: { capture, destination, interpretation: after } },
  ]);
  expect(f.queries.filter(q => typeof q !== "string" && "PrepareTransfer" in q)).toHaveLength(1);
  expect(f.gateway.transfers.state()).toBeNull();
});

/**
 * UX audit 2026-11-17 (D2): with a large selection, the dialog opened while
 * the selection was still being prepared, with the destination disabled and
 * Copy disabled — Cancel was the only focusable control, so an Enter typed
 * right after F5 cancelled the copy.
 */
it("an Enter typed while the selection is prepared lands on the destination and starts the copy once checked", async () => {
  const prepared = deferred<void>();
  const commands: Command[] = [];
  const gateway = new CoreCommandGateway(async command => {
    commands.push(command);
    if (typeof command !== "string" && "ConfirmTransfer" in command) {
      const c = command.ConfirmTransfer;
      return { TransferConfirmation: { validation: valid(c.capture, c.destination), job: 1 } };
    }
    return null;
  }, async q => {
    if (typeof q !== "string" && "PrepareTransfer" in q) {
      await prepared.promise;
      return { TransferDraft: { capture: 7, operation: "Copy", count: 135311, total_bytes: 725668381, destination: "/S/Test", origin: { kind: "pane", pane: "left" } } };
    }
    if (typeof q !== "string" && "ValidateTransfer" in q) return { TransferValidation: valid(q.ValidateTransfer.capture, q.ValidateTransfer.destination) };
    return { TransferReleased: { capture: 7 } };
  });
  const host = document.createElement("div"); document.body.append(host);
  void gateway.execute("file.copy");
  await flush();
  dispose = render(() => TransferRequestDialog({ requests: gateway.transfers }), host);
  await flush();
  const input = host.querySelector("input")!;

  expect(document.activeElement).toBe(input);
  input.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, key: "Enter" }));
  await flush();
  expect(host.querySelector("dialog")?.hasAttribute("open")).toBe(true);
  expect(commands).toEqual([]);

  prepared.resolve();
  await flush();
  expect(commands).toEqual([{ ConfirmTransfer: { capture: 7, destination: "/S/Test", interpretation: "Directory" } }]);
});
