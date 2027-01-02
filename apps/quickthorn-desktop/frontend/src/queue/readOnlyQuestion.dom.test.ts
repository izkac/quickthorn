/** @vitest-environment jsdom */
import { afterEach, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { Command, JobInfo, QueueSummary, ReadOnlyDecision, ReadOnlyDecisions } from "../generated/api";
import { QueueConflictCard } from "./QueueConflictCard";
import { TransferDetails } from "./TransferDetails.tsx";
import { JobPanel } from "./JobPanel";
import { ActivityRow } from "./ActivityRow.tsx";
import { attentionCount } from "./attentionCount";
import { stateNote } from "./activitySummary";
import { createQueueStore } from "./store";

const path = "/src/report.txt";
const available: ReadOnlyDecisions = { delete: "Available", skip: "Available" };
function parked(decisions: ReadOnlyDecisions = available, isDir = false): JobInfo {
  return {
    id: 23, generation: 91, state: "AwaitingDecision", verb: "delete", failure_count: 0, skipped: 0, awaiting_resume: false,
    progress: { items_done: 1, items_total: 3, bytes_done: 5, bytes_total: 10 }, parked_on: null, parked_failure: null,
    decisions: { ReadOnly: { path, is_dir: isDir, decisions } },
  };
}
const summary: QueueSummary = { active_total: 1, history_total: 0, unreviewed_issue_total: 0, featured: [parked().id], order_generation: 1,
  counts: { queued: 0, running: 0, paused: 0, awaiting_decision: 1, completed: 0, completed_with_errors: 0, failed: 0, cancelled: 0 } };
const disposers: (() => void)[] = [];
afterEach(() => { disposers.splice(0).forEach((dispose) => dispose()); document.body.innerHTML = ""; });
function mount(component: () => ReturnType<typeof QueueConflictCard>) {
  const host = document.createElement("div"); document.body.append(host); disposers.push(render(component, host)); return host;
}
async function setup(job: JobInfo, fail?: string) {
  const sent: Command[] = [];
  const queue = createQueueStore({ query: async () => ({ Jobs: [job] }), dispatch: async (c) => {
    sent.push(c); if (fail) throw new Error(fail); return null;
  } });
  await queue.refreshJobs();
  return { sent, queue };
}
type Surface = "card" | "details";
function open(surface: Surface, job: JobInfo, queue: Awaited<ReturnType<typeof setup>>["queue"]) {
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  return mount(() => surface === "card" ? createComponent(QueueConflictCard, { get job() { return queue.focusedConflictId() === job.id ? job : null; }, queue })
    : createComponent(TransferDetails, { job, observation: undefined, onClose: () => {}, onAction: () => {},
      onLoadFileOutcomes: () => {}, onNeedJobErrors: () => {}, onAcknowledgeIssues: () => {},
      onResolveReadOnly: (decision: ReadOnlyDecision, all: boolean, observed: JobInfo) =>
        queue.resolveReadOnly(observed.id, decision, all, observed.generation),
      onCancelReadOnly: (observed: JobInfo) => queue.cancelJob(observed.id) }));
}
const buttons = (host: HTMLElement) => [...host.querySelectorAll<HTMLButtonElement>(".conflict-card__decisions button")];
const labels = (host: HTMLElement) => buttons(host).map((b) => b.textContent);
const resolve = (job: JobInfo, decision: ReadOnlyDecision, all: boolean): Command =>
  ({ ResolveReadOnly: { job: job.id, decision, apply_to_all: all, expected_generation: job.generation! } });

const ALL = ["Delete", "Delete all read-only", "Skip", "Skip all read-only", "Cancel"];
const ANSWERS: [string, (job: JobInfo) => Command][] = [
  ["Delete", (job) => resolve(job, "Delete", false)],
  ["Delete all read-only", (job) => resolve(job, "Delete", true)],
  ["Skip", (job) => resolve(job, "Skip", false)],
  ["Skip all read-only", (job) => resolve(job, "Skip", true)],
  ["Cancel", (job) => ({ CancelJob: { job: job.id } })],
];

it.each(["card", "details"] as const)("5.1 %s names the read-only file and offers the five answers", async (surface) => {
  const job = parked(); const { queue } = await setup(job);
  const host = open(surface, job, queue);
  expect(host.textContent).toContain(path);
  expect(host.textContent).toContain("file is read-only");
  expect(labels(host)).toEqual(ALL);
  // Keyboard reachable: native buttons, none taken out of the tab order.
  expect(buttons(host).every((b) => b.tabIndex >= 0 && !b.disabled)).toBe(true);
});

it("5.1 a folder is called a folder and the card has its own title", async () => {
  const job = parked(available, true); const { queue } = await setup(job);
  const host = open("card", job, queue);
  expect(host.textContent).toContain("folder is read-only");
  expect(host.querySelector('[role="dialog"]')?.getAttribute("aria-label")).toBe("Read-only decision");
  expect(host.querySelector("h2")?.textContent).toBe(`Read-only — job #${job.id}`);
});

it.each(["card", "details"] as const)("5.1 %s dispatches the exact command for each answer", async (surface) => {
  for (const [label, command] of ANSWERS) {
    const job = parked(); const { queue, sent } = await setup(job);
    const host = open(surface, job, queue);
    buttons(host).find((b) => b.textContent === label)!.click();
    await vi.waitFor(() => expect(sent).toEqual([command(job)]));
    disposers.splice(0).forEach((dispose) => dispose()); document.body.innerHTML = "";
  }
});

it.each([["delete", ["Skip", "Skip all read-only", "Cancel"]], ["skip", ["Delete", "Delete all read-only", "Cancel"]]] as const)(
  "5.1 an unavailable %s hides its answers and shows the reason", async (key, expected) => {
    const reason = `No ${key} here`;
    const job = parked({ ...available, [key]: { Unavailable: { reason } } }); const { queue } = await setup(job);
    const host = open("card", job, queue);
    expect(labels(host)).toEqual(expected);
    expect(host.textContent).toContain(reason);
    expect(host.textContent!.includes("S Skip")).toBe(key !== "skip");
  });

it("5.1 a refused answer stays on the card with its message", async () => {
  const job = parked(); const { queue } = await setup(job, "Stale read-only question");
  const host = open("card", job, queue);
  buttons(host)[0]!.click();
  await vi.waitFor(() => expect(host.querySelector('[role="alert"]')?.textContent).toContain("Stale read-only question"));
  expect(queue.focusedConflictId()).toBe(job.id);
});

it.each([["s", false], ["a", true]] as const)("5.1 the %s key skips like the collision card", async (key, all) => {
  const job = parked(); const { queue, sent } = await setup(job);
  const host = open("card", job, queue);
  host.querySelector('[role="dialog"]')!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  await vi.waitFor(() => expect(sent).toEqual([resolve(job, "Skip", all)]));
});

it("5.1 Esc dismisses without deciding; attention, band and drawer still reach the question", async () => {
  const job = parked(); const { queue, sent } = await setup(job);
  const host = open("card", job, queue);
  expect(queue.focusedConflictId()).toBe(job.id);
  host.querySelector('[role="dialog"]')!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  expect(queue.focusedConflictId()).toBeNull();
  expect(host.querySelector('[role="dialog"]')).toBeNull();
  expect(sent).toEqual([]);
  expect(attentionCount(summary)).toBe(1);
  expect(stateNote(job)).toBe("Waiting on a read-only item");
  const noop = () => undefined;
  const band = mount(() => createComponent(ActivityRow, { queueSummary: summary, jobs: [job], observation: noop,
    onNeedTransferDetail: noop, pendingActions: {}, panelOpen: false, undo: undefined, onTogglePanel: noop, onUndo: noop,
    onJobAction: (_id, action) => { void queue.runJobAction(job, action); }, onOpenDetails: noop }));
  expect(band.textContent).toContain("report.txt is read-only");
  const bandReview = band.querySelector<HTMLButtonElement>('[data-action="reopenConflict"]')!;
  bandReview.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); bandReview.click();
  await vi.waitFor(() => expect(queue.focusedConflictId()).toBe(job.id)); queue.dismissConflict();
  const drawer = mount(() => createComponent(JobPanel, { open: true, jobs: [job], queueSummary: summary,
    activeWindow: { jobs: [job], total: 1 }, historyWindow: undefined, remainingParked: 1, errorsFor: noop, observation: noop,
    onNeedTransferDetail: noop, pendingActions: {}, onAction: (observed, action) => { void queue.runJobAction(observed, action); },
    onLoadWindow: noop, onOpenDetails: noop, onClose: noop, undo: undefined, onUndo: noop }));
  expect(drawer.textContent).toContain("1 needs attention");
  const drawerReview = drawer.querySelector<HTMLButtonElement>('[data-action="reopenConflict"]')!;
  drawerReview.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); drawerReview.click();
  await vi.waitFor(() => expect(queue.focusedConflictId()).toBe(job.id));
  expect(sent).toEqual([]);
});
