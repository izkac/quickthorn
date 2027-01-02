import { readFileSync } from "node:fs";
import { describe, expect, it, vi } from "vitest";

import { QUICKTHORN_DRAG_MIME, emptyDragState } from "./dragDrop";
import { createDragDropOrchestrator, type DragFeedback } from "./dragDropOrchestrator";

const source = { pane: "left" as const, tab: 11, index: 4, generation: 9 };
const target = (overrides: Partial<Parameters<ReturnType<typeof createDragDropOrchestrator>["over"]>[0]> = {}) => ({
  pane: "right" as const,
  tab: 22,
  types: [QUICKTHORN_DRAG_MIME],
  ctrlKey: false,
  shiftKey: false,
  ...overrides,
});

function harness(transferResult: "executed" | "stale" | Error = "executed", confirm?: () => Promise<boolean>) {
  let state = emptyDragState();
  let feedback: DragFeedback | null = null;
  const executed: string[] = [];
  const errors: string[] = [];
  const transfer = vi.fn(async () => {
    if (transferResult instanceof Error) throw transferResult;
    return transferResult;
  });
  const orchestrator = createDragDropOrchestrator({
    state: () => state,
    setState: (next) => { state = next; },
    transfer,
    confirm,
    refreshWorkspace: async () => ({}) as never,
    publishFeedback: (next) => { feedback = next; },
    onExecuted: (id) => executed.push(id),
    onError: (message) => errors.push(message),
  });
  return { orchestrator, transfer, executed, errors, feedback: () => feedback };
}

describe("shell drag/drop orchestration", () => {
  it("is called by the production shell and routes both rendered panes", () => {
    const main = readFileSync(new URL("../main.tsx", import.meta.url), "utf8");
    expect(main).toContain('from "./panel/dragDropOrchestrator"');
    expect(main).toContain("createDragDropOrchestrator({");
    expect(main).toContain("transfer: (intent) => coreCommands.transfer(intent)");
    expect(main.match(/onDragOver=\{dragOver\}/g)).toHaveLength(2);
    expect(main.match(/onDrop=\{dropOnPane\}/g)).toHaveLength(2);
  });

  it("routes copy and move through the atomic gateway with drop-time modifiers", async () => {
    const copy = harness();
    copy.orchestrator.start(source);
    expect(copy.orchestrator.over(target())).toEqual({ pane: "right", effect: "copy" });
    expect(await copy.orchestrator.drop(target())).toBe("executed");
    expect(copy.transfer).toHaveBeenCalledWith(expect.objectContaining({
      sourcePane: "left", sourceTab: 11, sourceIndex: 4, sourceGeneration: 9,
      destinationPane: "right", destinationTab: 22, effect: "copy",
    }));
    expect(copy.executed).toEqual(["file.copy"]);
    expect(copy.feedback()).toBeNull();

    const move = harness();
    move.orchestrator.start(source);
    expect(await move.orchestrator.drop(target({ shiftKey: true }))).toBe("executed");
    expect(move.transfer).toHaveBeenCalledWith(expect.objectContaining({ effect: "move" }));
    expect(move.executed).toEqual(["file.move"]);
  });

  it("asks before a drop when told to, and does nothing on No", async () => {
    for (const [answer, outcome, calls] of [[false, "refused", 0], [true, "executed", 1]] as const) {
      const confirm = vi.fn(async () => answer);
      const h = harness("executed", confirm);
      h.orchestrator.start(source);
      expect(await h.orchestrator.drop(target())).toBe(outcome);
      expect(confirm).toHaveBeenCalledWith(expect.objectContaining({ effect: "copy" }));
      expect(h.transfer).toHaveBeenCalledTimes(calls);
    }
  });

  it("refuses same-pane and external drops without a gateway call", async () => {
    const h = harness();
    h.orchestrator.start(source);
    expect(h.orchestrator.over(target({ pane: "left" }))).toBeNull();
    expect(await h.orchestrator.drop(target({ types: ["text/plain"] }))).toBe("refused");
    expect(h.transfer).not.toHaveBeenCalled();
    expect(h.feedback()).toBeNull();
  });

  it("reports gateway failures and clears state so a later drag can run", async () => {
    const failed = harness(new Error("generation changed"));
    failed.orchestrator.start(source);
    expect(await failed.orchestrator.drop(target())).toBe("failed");
    expect(failed.errors).toEqual(["generation changed"]);
    expect(failed.feedback()).toBeNull();

    failed.orchestrator.start(source);
    expect(failed.orchestrator.over(target())).toEqual({ pane: "right", effect: "copy" });
    failed.orchestrator.end();
    expect(failed.feedback()).toBeNull();
  });

  it("does not let a pending transfer clear a newer native drag lifecycle", async () => {
    let state = emptyDragState();
    let feedback: DragFeedback | null = null;
    let resolveFirst: ((outcome: "executed") => void) | undefined;
    let transferCount = 0;
    const transfer = vi.fn(async () => {
      transferCount += 1;
      if (transferCount === 1) {
        return new Promise<"executed">((resolve) => { resolveFirst = resolve; });
      }
      return "executed" as const;
    });
    const orchestrator = createDragDropOrchestrator({
      state: () => state,
      setState: (next) => { state = next; },
      transfer,
      refreshWorkspace: async () => ({}) as never,
      publishFeedback: (next) => { feedback = next; },
      onExecuted: () => undefined,
      onError: () => undefined,
    });

    orchestrator.start(source);
    const pendingFirst = orchestrator.drop(target());
    orchestrator.end();

    const secondSource = { ...source, tab: 12, index: 7, generation: 10 };
    orchestrator.start(secondSource);
    expect(orchestrator.over(target({ shiftKey: true }))).toEqual({ pane: "right", effect: "move" });

    resolveFirst?.("executed");
    expect(await pendingFirst).toBe("executed");
    expect(state.source).toEqual(secondSource);
    expect(feedback).toEqual({ pane: "right", effect: "move" });

    expect(await orchestrator.drop(target({ shiftKey: true }))).toBe("executed");
    expect(transfer).toHaveBeenCalledTimes(2);
  });
});
