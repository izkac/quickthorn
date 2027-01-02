import { createMemo, createSignal, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { pickFolder, query } from "../api";
import { CoreError } from "../coreError";
import { execute } from "../coreCommandGateway";
import type {
  ManagedFolderGroup, ManagedFolderReport, ManagedIntakeAction, ManagedIntakeChoice,
  ManagedIntakeReport, ManagedMutation, ManagedPlanWindow, ManagedQuarantineWindow,
  ManagedReportView, ManagedReportWindow, ManagedScanReport, ManagedVerdict,
} from "../generated/api";
import { displayPath, displayPathText } from "../nativePath";
import { formatBytes } from "../panel/format";
import { Glyph } from "./Glyph";
import { toolLabel } from "./managedSettings";
import "./managed-folders.css";
import { formatDateTime } from "../dateTimeFormat";

const PAGE_SIZE = 25;
const POLL_MS = 150;
const GROUPS: ReadonlyArray<readonly [ManagedFolderGroup, string]> = [
  ["reclaimable", "Reclaimable"], ["active", "Active"], ["blocked", "Blocked"],
  ["worktrees", "Worktrees"], ["caches", "Caches"],
];
const VERDICTS: Record<ManagedVerdict, string> = {
  keep: "Keep", quarantine: "Set aside", "report-only": "Report only",
};

type Section = "folders" | "plan" | "quarantine" | "scan";
type ReadyPlan = Extract<ManagedPlanWindow, { state: "ready" }>;
type Page =
  | { section: "folders"; data: ManagedReportWindow }
  | { section: "plan"; data: ReadyPlan }
  | { section: "quarantine"; data: ManagedQuarantineWindow };

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function age(seconds: number | null | undefined): string | undefined {
  if (seconds == null) return undefined;
  const days = Math.floor(seconds / 86400);
  if (days > 0) return days === 1 ? "1 day old" : `${days} days old`;
  const hours = Math.floor(seconds / 3600);
  return hours === 0 ? "Less than an hour old" : hours === 1 ? "1 hour old" : `${hours} hours old`;
}

function dateTime(value: string): string {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : formatDateTime(date);
}

function folderName(path: string) {
  return displayPath(path).split(/[\\/]/).pop() || displayPath(path);
}

function folderReasons(folder: ManagedFolderReport): string[] {
  return [...new Set([...(folder.reason ? [folder.reason] : []), ...folder.reasons])];
}

function mutationStatus(result: ManagedMutation): string | undefined {
  switch (result.state) {
    case "pending": return "Working on managed folders…";
    case "applied": {
      const { quarantinedCount, skippedCount, notAttempted, quarantinedBytes } = result;
      return [
        `Set aside ${quarantinedCount} ${quarantinedCount === 1 ? "folder" : "folders"} (${formatBytes(quarantinedBytes)}).`,
        skippedCount ? `Skipped ${skippedCount}.` : "",
        notAttempted ? `${notAttempted} left to review.` : "",
      ].filter(Boolean).join(" ");
    }
    case "restored": return `Restored ${displayPath(result.report.restored)}.`;
    default: return undefined;
  }
}

export function ManagedFoldersOverlay(props: {
  initialSection?: Section;
  activeFolderPath?: string;
  inactiveFolderPath?: string;
  onReclaimableCount?: (count: number) => void;
  onClose: () => void;
  onOpenFolder: () => void;
  onOperations: (job?: number) => void;
}) {
  const [section, setSection] = createSignal<Section>(props.initialSection ?? "folders");
  const [group, setGroup] = createSignal<ManagedFolderGroup>("reclaimable");
  const [view, setView] = createSignal<ManagedReportView>({ sort: "size", descending: true, filter: "" });
  const [counts, setCounts] = createSignal<ManagedReportWindow["counts"]>();
  const [estimate, setEstimate] = createSignal<NonNullable<ManagedReportWindow["summary"]>["reclaimable"]>();
  const [page, setPage] = createSignal<Page>();
  const [offset, setOffset] = createSignal(0);
  const [highlight, setHighlight] = createSignal(0);
  const [loading, setLoading] = createSignal(true);
  const [error, setError] = createSignal("");
  const [lastPin, setLastPin] = createSignal<{ path: string; pinned: boolean }>();
  const [acting, setActing] = createSignal(false);
  const [scanning, setScanning] = createSignal(false);
  const [intakeProgress, setIntakeProgress] = createSignal<{
    total: number;
    totalBytes: number;
    done?: number;
    bytesDone?: number;
    failed?: number;
  }>();
  const [pickingScanFolder, setPickingScanFolder] = createSignal(false);
  const [mutation, setMutation] = createSignal<ManagedMutation>({ state: "idle" });
  const [scanRootsText, setScanRootsText] = createSignal(
    props.activeFolderPath ? displayPath(props.activeFolderPath) : "",
  );
  const [scanIncludeScratch, setScanIncludeScratch] = createSignal(true);
  const [scanReport, setScanReport] = createSignal<ManagedScanReport>();
  const [scanActions, setScanActions] = createSignal<Record<string, ManagedIntakeAction>>({});
  const [scanChecked, setScanChecked] = createSignal<Record<string, boolean>>({});
  const [intakeReport, setIntakeReport] = createSignal<ManagedIntakeReport>();
  let dialog: HTMLDialogElement | undefined;
  let filterInput: HTMLInputElement | undefined;
  let list: HTMLUListElement | undefined;
  let pageRevision = 0;
  let mutationRevision = 0;
  let pageTimer: ReturnType<typeof setTimeout> | undefined;
  let mutationTimer: ReturnType<typeof setTimeout> | undefined;
  let intakePollTimer: ReturnType<typeof setInterval> | undefined;
  let reviewedPlanId: string | undefined;
  let disposed = false;

  const busy = () => acting() || mutation().state === "pending";
  const rows = createMemo<Array<{ path: string; folder?: ManagedFolderReport; meta?: string; reasons?: string[] }>>(() => {
    const current = page();
    switch (current?.section) {
      case "folders": return current.data.rows.map(({ folder }) => ({
        path: folder.path, folder,
      }));
      case "plan": return current.data.rows.map(row => ({
        path: row.path,
        meta: row.bytes == null ? VERDICTS[row.verdict] : `${VERDICTS[row.verdict]} · ${formatBytes(row.bytes)}`,
        reasons: [...row.reasons, ...(row.bytesReason ? [row.bytesReason] : [])],
      }));
      case "quarantine": return current.data.rows.map(row => ({
        path: row.original,
        meta: `${formatBytes(row.bytes)} · Set aside ${dateTime(row.quarantinedAt)}`,
        reasons: [],
      }));
      default: return [];
    }
  });
  const total = () => page()?.data.total ?? 0;
  const report = () => {
    const current = page();
    return current?.section === "folders" ? current.data : undefined;
  };
  const summary = () => report()?.summary;
  const selectedFolder = () => report()?.rows[highlight()]?.folder;
  const selectedReceipt = () => {
    const current = page();
    return current?.section === "quarantine" ? current.data.rows[highlight()]?.receipt : undefined;
  };
  const plan = () => {
    const current = page();
    return current?.section === "plan" ? current.data : undefined;
  };
  const issues = () => {
    const current = page();
    return current && current.section !== "plan" ? current.data.issues : [];
  };
  const skips = createMemo(() => {
    const current = mutation();
    return current.state === "applied"
      ? current.skips.flatMap(row => row.status === "skipped" ? [{ path: row.path, reasons: row.reasons }] : [])
      : [];
  });
  const mutationError = () => {
    const current = mutation();
    switch (current.state) {
      case "failed": return new CoreError(current.error).message;
      case "applied": return current.stopReason ? displayPathText(current.stopReason) : undefined;
      case "restored": return current.report.warning ? displayPathText(current.report.warning) : undefined;
    }
  };

  async function fetchPage(target: Section, start: number, selectedGroup: ManagedFolderGroup, refresh: boolean): Promise<Page | undefined> {
    switch (target) {
      case "folders": {
        const reply = await query({ ManagedReportWindow: {
          group: selectedGroup, view: view(), offset: start, limit: PAGE_SIZE, ...(refresh ? { refresh } : {}),
        } });
        if ("ManagedReportWindow" in reply) {
          const data = reply.ManagedReportWindow;
          return data.pending ? undefined : { section: target, data };
        }
        break;
      }
      case "quarantine": {
        const reply = await query({ ManagedQuarantineWindow: {
          offset: start, limit: PAGE_SIZE, ...(refresh ? { refresh } : {}),
        } });
        if ("ManagedQuarantineWindow" in reply) {
          const data = reply.ManagedQuarantineWindow;
          return data.pending ? undefined : { section: target, data };
        }
        break;
      }
      case "plan": {
        const reply = await query({ ManagedPlanWindow: { offset: start, limit: PAGE_SIZE } });
        if ("ManagedPlanWindow" in reply) {
          const data = reply.ManagedPlanWindow;
          if (data.state === "ready") return { section: target, data };
          if (data.state === "pending") return;
          if (data.state === "failed") throw new CoreError(data.error);
          throw new Error("The plan is unavailable. Go back and review a new plan.");
        }
        break;
      }
    }
    throw new Error("Quickthorn did not return the requested managed folders page.");
  }

  async function loadPage(target: Section, start: number, selectedGroup: ManagedFolderGroup, version: number, refresh = false) {
    try {
      const result = await fetchPage(target, start, selectedGroup, refresh);
      if (version !== pageRevision) return;
      if (!result) {
        pageTimer = setTimeout(() => void loadPage(target, start, selectedGroup, version), POLL_MS);
        return;
      }
      if (result.section === "plan") {
        if (reviewedPlanId && result.data.planId !== reviewedPlanId) {
          throw new Error("The plan changed. Go back and review a new plan.");
        }
        reviewedPlanId = result.data.planId;
      }
      if (start > 0 && start >= result.data.total) {
        const lastOffset = Math.floor(Math.max(0, result.data.total - 1) / PAGE_SIZE) * PAGE_SIZE;
        setOffset(lastOffset);
        void loadPage(target, lastOffset, selectedGroup, version);
        return;
      }
      if (result.section === "folders") {
        setCounts(result.data.counts);
        setEstimate(result.data.summary?.reclaimable);
        props.onReclaimableCount?.(result.data.counts.reclaimable ?? 0);
      }
      setPage(result);
      setLoading(false);
    } catch (failure) {
      if (version !== pageRevision) return;
      setError(errorText(failure));
      setLoading(false);
    }
  }

  function showPage(target: Section, start = 0, refresh = false) {
    setLastPin(undefined);
    if (refresh || section() !== "folders" || acting()) setEstimate(undefined);
    clearTimeout(pageTimer);
    setSection(target);
    setPage(undefined);
    setOffset(start);
    setHighlight(0);
    setError("");
    setLoading(true);
    if (list) list.scrollTop = 0;
    void loadPage(target, start, group(), ++pageRevision, refresh);
  }

  async function pollMutation(version: number, refreshAfter: boolean) {
    try {
      const reply = await query("ManagedMutation");
      if (version !== mutationRevision) return;
      if (!("ManagedMutation" in reply)) throw new Error("Quickthorn did not return the managed folder operation.");
      const result = reply.ManagedMutation;
      setMutation(result);
      if (result.state === "pending") {
        mutationTimer = setTimeout(() => void pollMutation(version, true), POLL_MS);
      } else if (refreshAfter) {
        showPage(section() === "quarantine" ? "quarantine" : "folders");
      }
    } catch (failure) {
      if (version !== mutationRevision) return;
      setError(errorText(failure));
      setMutation({ state: "idle" });
    }
  }

  async function run(action: () => Promise<unknown>, after: () => void) {
    if (busy() || disposed) return;
    setActing(true);
    setError("");
    try {
      await action();
      if (!disposed) after();
    } catch (failure) {
      if (!disposed) setError(errorText(failure));
    } finally {
      if (!disposed) setActing(false);
    }
  }

  function changeView(next: ManagedReportView) {
    setView(next);
    showPage("folders");
  }

  function sortBy(sort: ManagedReportView["sort"]) {
    changeView({ ...view(), sort, descending: view().sort === sort ? !view().descending : sort !== "name" });
  }

  function openFolder() {
    const folder = selectedFolder();
    if (folder) void run(() => execute("managed.open", { path: folder.path }), props.onOpenFolder);
  }

  function changeKeep(path: string, pinned: boolean, undo = false) {
    const id = pinned ? "managed.pin" : "managed.unpin";
    void run(() => execute(id, { path }), () => {
      showPage("folders", offset());
      if (!undo) setLastPin({ path, pinned });
      focusList();
    });
  }

  function reviewPlan() {
    void run(() => execute("managed.plan", {}), () => {
      reviewedPlanId = undefined;
      showPage("plan");
      focusList();
    });
  }

  function watchMutation() {
    clearTimeout(mutationTimer);
    setMutation({ state: "pending" });
    void pollMutation(++mutationRevision, true);
  }

  function confirmPlan() {
    const reviewed = plan();
    if (!reviewed?.quarantineCount || busy() || loading() || error()) return;
    if (Date.parse(reviewed.expires) <= Date.now()) {
      setError("The plan expired. Go back and review a new plan.");
      return;
    }
    void run(() => execute("managed.apply", { planId: reviewed.planId }), watchMutation);
  }

  function restoreFolder() {
    const receipt = selectedReceipt();
    if (receipt) void run(() => execute("managed.restore", { receipt }), watchMutation);
  }

  function focusList() {
    queueMicrotask(() => list?.focus());
  }

  function select(index: number) {
    if (!rows().length) return;
    setHighlight(Math.max(0, Math.min(index, rows().length - 1)));
    list?.children[highlight()]?.scrollIntoView({ block: "nearest" });
  }

  function canPage(delta: number) {
    const next = offset() + delta * PAGE_SIZE;
    return !busy() && !loading() && next >= 0 && next < total();
  }

  function turnPage(delta: number) {
    if (canPage(delta)) showPage(section(), offset() + delta * PAGE_SIZE);
  }

  function onListWheel(event: WheelEvent) {
    if (!list || event.ctrlKey || event.shiftKey) return;
    if (event.deltaY > 0 && list.scrollTop + list.clientHeight >= list.scrollHeight - 1) turnPage(1);
    if (event.deltaY < 0 && list.scrollTop === 0) turnPage(-1);
  }

  function onListKey(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    switch (event.key) {
      case "Escape":
        if (section() !== "folders" || !view().filter) return;
        changeView({ ...view(), filter: "" });
        break;
      case "/":
        if (section() !== "folders") return;
        filterInput?.focus();
        break;
      case "ArrowUp": select(highlight() - 1); break;
      case "ArrowDown": select(highlight() + 1); break;
      case "Home": select(0); break;
      case "End": select(rows().length - 1); break;
      case "PageUp": turnPage(-1); break;
      case "PageDown": turnPage(1); break;
      case "Enter": openFolder(); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  function showSection(target: "folders" | "quarantine") {
    showPage(target);
    focusList();
  }

  function openScanSection() {
    clearTimeout(pageTimer);
    ++pageRevision;
    setPage(undefined);
    setSection("scan");
    setLoading(false);
    setError("");
    setIntakeReport(undefined);
  }

  const parsedScanRoots = createMemo(() => {
    const items = scanRootsText()
      .split(/[\r\n,]+/)
      .map(item => item.trim())
      .filter(Boolean);
    const seen = new Set<string>();
    const unique: string[] = [];
    for (const item of items) {
      const key = item.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        unique.push(item);
      }
    }
    return unique;
  });

  function addScanRoot(rawPath: string) {
    const formatted = displayPath(rawPath).trim();
    if (!formatted) return;
    const current = parsedScanRoots();
    if (current.some(item => item.toLowerCase() === formatted.toLowerCase())) return;
    setScanRootsText([...current, formatted].join(", "));
  }

  function removeScanRoot(target: string) {
    const next = parsedScanRoots().filter(item => item !== target);
    setScanRootsText(next.join(", "));
  }

  async function browseScanFolder() {
    if (pickingScanFolder() || busy()) return;
    setPickingScanFolder(true);
    setError("");
    try {
      const picked = await pickFolder("Choose folder to scan");
      if (picked) {
        addScanRoot(picked);
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPickingScanFolder(false);
    }
  }

  const paneSuggestions = createMemo(() => {
    const existing = new Set(parsedScanRoots().map(item => item.toLowerCase()));
    const suggestions: Array<{ label: string; path: string }> = [];
    if (props.activeFolderPath) {
      const formatted = displayPath(props.activeFolderPath);
      if (!existing.has(formatted.toLowerCase())) {
        suggestions.push({ label: "Active pane", path: formatted });
      }
    }
    if (props.inactiveFolderPath) {
      const formatted = displayPath(props.inactiveFolderPath);
      if (
        !existing.has(formatted.toLowerCase())
        && !suggestions.some(s => s.path.toLowerCase() === formatted.toLowerCase())
      ) {
        suggestions.push({ label: "Other pane", path: formatted });
      }
    }
    return suggestions;
  });

  const selectedScanCandidates = createMemo(() => {
    const report = scanReport();
    if (!report) return [];
    return report.candidates.filter(
      cand => scanChecked()[cand.path] && (scanActions()[cand.path] ?? cand.recommendedAction) !== "skip",
    );
  });

  const selectedScanBytes = createMemo(() =>
    selectedScanCandidates().reduce((sum, cand) => sum + (cand.bytes ?? 0), 0),
  );

  function setAllScanChecked(checked: boolean) {
    const report = scanReport();
    if (!report) return;
    const next: Record<string, boolean> = {};
    for (const cand of report.candidates) {
      const action = scanActions()[cand.path] ?? cand.recommendedAction;
      next[cand.path] = checked && action !== "skip";
    }
    setScanChecked(next);
  }

  async function runScan() {
    const roots = parsedScanRoots();
    if (roots.length === 0) {
      setError("Choose or enter at least one local folder path to scan.");
      return;
    }
    setActing(true);
    setScanning(true);
    setError("");
    setIntakeReport(undefined);
    try {
      const reply = await query({
        ManagedScan: {
          request: {
            roots,
            includeScratch: scanIncludeScratch(),
          },
        },
      });
      if (!("ManagedScan" in reply)) throw new Error("Quickthorn did not return scan findings.");
      const result = reply.ManagedScan;
      setScanReport(result);
      const actions: Record<string, ManagedIntakeAction> = {};
      const checked: Record<string, boolean> = {};
      for (const cand of result.candidates) {
        actions[cand.path] = cand.recommendedAction;
        checked[cand.path] = cand.recommendedAction !== "skip";
      }
      setScanActions(actions);
      setScanChecked(checked);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setScanning(false);
      setActing(false);
    }
  }

  async function pollIntakeJobProgress(expectedTotal: number, expectedBytes: number) {
    try {
      const reply = await query("Jobs");
      if (disposed || !intakeProgress() || !("Jobs" in reply)) return;
      const running = [...reply.Jobs]
        .reverse()
        .find(job => job.state === "Running" && job.kind === "move");
      if (!running) return;
      setIntakeProgress({
        total: running.progress.items_total || expectedTotal,
        totalBytes: running.progress.bytes_total || expectedBytes,
        done: running.progress.items_done,
        bytesDone: running.progress.bytes_done,
        failed: running.failure_count,
      });
    } catch {
      // Best-effort live progress polling; completion comes from ManagedIntake.
    }
  }

  async function confirmIntake() {
    const report = scanReport();
    if (!report || busy()) return;
    const selected = report.candidates.filter(
      cand => scanChecked()[cand.path] && (scanActions()[cand.path] ?? cand.recommendedAction) !== "skip",
    );
    const choices: ManagedIntakeChoice[] = selected.map(cand => ({
      path: cand.path,
      kind: cand.kind,
      tool: cand.tool ?? null,
      targetRoot: cand.targetRoot ?? null,
      action: scanActions()[cand.path] ?? cand.recommendedAction,
    }));
    if (choices.length === 0) {
      setError("Check at least one folder to move, link, or watch in place.");
      return;
    }
    const plannedBytes = selected.reduce((sum, cand) => sum + (cand.bytes ?? 0), 0);
    setActing(true);
    setError("");
    setIntakeReport(undefined);
    setIntakeProgress({ total: choices.length, totalBytes: plannedBytes });
    clearInterval(intakePollTimer);
    intakePollTimer = setInterval(() => {
      void pollIntakeJobProgress(choices.length, plannedBytes);
    }, 200);
    try {
      const reply = await query({ ManagedIntake: { items: choices, dry_run: false } });
      if (!("ManagedIntake" in reply)) throw new Error("Quickthorn did not return the Scan & Move outcome.");
      const outcome = reply.ManagedIntake;
      setIntakeReport(outcome);
      const settledPaths = new Set(
        outcome.items
          .filter(item =>
            item.status === "moved"
            || item.status === "moved_and_linked"
            || item.status === "watched_in_place")
          .map(item => item.path),
      );
      if (settledPaths.size > 0) {
        setScanReport(prev => {
          if (!prev) return prev;
          const remaining = prev.candidates.filter(cand => !settledPaths.has(cand.path));
          const remainingBytes = remaining.reduce((sum, cand) => sum + (cand.bytes ?? 0), 0);
          return { ...prev, candidates: remaining, totalBytes: remainingBytes };
        });
      }
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      clearInterval(intakePollTimer);
      intakePollTimer = undefined;
      setIntakeProgress(undefined);
      setActing(false);
    }
  }

  onMount(() => {
    dialog?.showModal();
    if (props.initialSection === "scan") {
      openScanSection();
    } else {
      focusList();
      showPage(props.initialSection ?? "folders");
    }
    void pollMutation(++mutationRevision, false);
  });
  onCleanup(() => {
    disposed = true;
    ++pageRevision;
    ++mutationRevision;
    clearTimeout(pageTimer);
    clearTimeout(mutationTimer);
    clearInterval(intakePollTimer);
  });

  function shareOfEstimate(folder: ManagedFolderReport) {
    const sizes = estimate();
    if (group() !== "reclaimable" || !sizes?.bytes || sizes.unknown || folder.size.state !== "known") return "";
    const share = 100 * folder.size.bytes / sizes.bytes;
    return ` · ${share > 0 && share < 1 ? "<1" : Math.round(share)}% of reclaimable space`;
  }

  function operations() {
    const result = mutation();
    props.onOperations(result.state === "restored" ? result.job ?? undefined : undefined);
  }

  function Pager() {
    return <Show when={total() > 0}>
      <div class="managed-folders__pager managed-folders__numbers">
        <span>{offset() + 1}–{offset() + rows().length} of {total()}</span>
        <Show when={total() > PAGE_SIZE}>
          <button type="button" class="shell-overlay__btn" aria-label="Previous page"
            disabled={!canPage(-1)} onClick={() => { turnPage(-1); focusList(); }}>
            <Glyph name="arrowLeft" class="managed-icon" />
          </button>
          <button type="button" class="shell-overlay__btn" aria-label="Next page"
            disabled={!canPage(1)} onClick={() => { turnPage(1); focusList(); }}>
            <Glyph name="arrowRight" class="managed-icon" />
          </button>
        </Show>
      </div>
    </Show>;
  }

  return (
    <dialog ref={dialog} class="shell-overlay managed-folders" data-testid="managed-folders" data-section={section()}
      aria-labelledby="managed-folders-title" onClose={props.onClose}>
      <header class="shell-overlay__header">
        <div class="managed-folders__toolbar">
          <h2 class="shell-overlay__title" id="managed-folders-title">Managed Folders</h2>
          <Show when={section() === "folders"}>
            <button type="button" class="shell-overlay__btn" disabled={busy()}
              data-testid="managed-tab-scan" onClick={openScanSection}>
              <Glyph name="folderPlus" class="managed-icon" />Scan &amp; Move
            </button>
            <button type="button" class="shell-overlay__btn" disabled={busy()}
              data-testid="managed-folders-quarantine" onClick={() => showSection("quarantine")}>
              <Glyph name="provArchive" class="managed-icon" />Quarantine
            </button>
            <button type="button" class="shell-overlay__btn" data-testid="managed-folders-operations" onClick={operations}>
              <Glyph name="emptyQueue" class="managed-icon" />Operations
            </button>
            <button type="button" class="shell-overlay__btn" disabled={busy() || loading()} aria-label="Refresh" title="Refresh"
              onClick={() => { showPage("folders", offset(), true); focusList(); }}>
              <Glyph name="arrowClockwise" class="managed-icon" />
            </button>
            <button type="button" class="shell-overlay__btn" aria-label="Close" title="Close" onClick={props.onClose}>
              <Glyph name="close" class="managed-icon" />
            </button>
          </Show>
        </div>
        <Show when={section() === "folders"}>
          <div class="managed-folders__groups" role="group" aria-label="Folder groups">
            <For each={GROUPS}>{([id, label]) =>
              <button type="button" class="shell-overlay__btn" aria-pressed={group() === id} classList={{ "managed-folders__blocked": id === "blocked" }}
                data-testid={`managed-folders-group-${id}`} disabled={busy()}
                onClick={() => { setGroup(id); setView({ ...view(), filter: "" }); showSection("folders"); }}>
                {label} <span>{counts() ? counts()?.[id] ?? 0 : "…"}</span>
              </button>
            }</For>
          </div>
        </Show>
        <Show when={section() === "plan"}>
          <h3>Review Plan</h3>
          <p class="shell-overlay__hint">This plan covers all managed folders. Moving folders to quarantine frees no space until deletion.</p>
          <Show when={plan()}>{reviewed =>
            <p class="shell-overlay__hint managed-folders__numbers" data-testid="managed-folders-plan-totals">
              {reviewed().quarantineCount} to set aside ({formatBytes(reviewed().bytes)}) · {reviewed().keepCount} to keep
              {" · "}{reviewed().reportOnlyCount} report only · Expires {dateTime(reviewed().expires)}
            </p>
          }</Show>
        </Show>
        <Show when={section() === "quarantine"}><h3>Quarantine</h3></Show>
        <Show when={section() === "scan"}>
          <div class="managed-scan-header">
            <h3>Scan &amp; Move</h3>
            <p class="managed-scan-header__copy">
              Find existing build caches, test outputs, and scratch folders and move them into your managed location with one undoable step.
            </p>
          </div>
        </Show>
      </header>

      <div class="managed-folders__body">
        <Show when={section() === "scan"} fallback={
          <div class="managed-folders__workspace">
            <div class="managed-folders__table">
              <Show when={section() === "folders"}>
                <div class="managed-folders__tools">
                  <label>
                    <Glyph name="magnifyingGlass" class="managed-icon" />
                    <input ref={filterInput} type="search" aria-label="Filter folders" placeholder="Filter folders"
                      value={view().filter} disabled={busy()}
                      onInput={event => changeView({ ...view(), filter: event.currentTarget.value })}
                      onKeyDown={event => {
                        if (event.key === "Escape" && view().filter) {
                          event.preventDefault();
                          changeView({ ...view(), filter: "" });
                        } else if (event.key === "ArrowDown" || event.key === "Enter") {
                          event.preventDefault();
                          focusList();
                        }
                      }} />
                  </label>
                  <Show when={summary()?.matching}>{sizes =>
                    <span aria-live="polite">
                      <Show when={group() === "reclaimable" && sizes().unknown === 0 && sizes().bytes > 0 && total() > 3 && !view().filter.trim()}
                        fallback={<>{formatBytes(sizes().bytes)} measured{sizes().unknown ? " · " + sizes().unknown + " unknown" : ""}</>}>
                        Largest 3 folders · <b>{formatBytes(sizes().largestThree)}</b> ({Math.round(100 * sizes().largestThree / sizes().bytes)}%)
                      </Show>
                    </span>
                  }</Show>
                </div>
                <div class="managed-folders__columns">
                  <For each={["name", "size", "age"] as const}>{column =>
                    <button type="button" disabled={busy()} aria-pressed={view().sort === column}
                      aria-label={`Sort by ${{ name: "Folder", size: "Size", age: "Age" }[column]}${view().sort === column ? (view().descending ? ", descending" : ", ascending") : ""}`}
                      onClick={() => sortBy(column)}>
                      {{ name: "Folder", size: "Size", age: "Age" }[column]}
                      <Show when={view().sort === column}>
                        <Glyph name={view().descending ? "caretDown" : "caretUp"} class="managed-icon" />
                      </Show>
                    </button>
                  }</For>
                </div>
              </Show>
              <Show when={loading()}>
                <p class="shell-overlay__loading" role="status">
                  {section() === "plan" ? "Preparing the plan…" : "Loading managed folders…"}
                </p>
              </Show>
              <Show when={!loading() && !error() && !rows().length}>
                <p class="shell-overlay__loading">{section() === "quarantine" ? "No folders to restore." : view().filter ? "No matching folders. Try a shorter name." : "No folders to show."}</p>
              </Show>
              <ul ref={list} class="shell-overlay__list managed-folders__list" role="listbox" tabIndex={0}
                aria-label={section() === "plan" ? "Planned folders" : section() === "quarantine" ? "Quarantined folders" : "Managed folders"}
                aria-activedescendant={rows().length ? `managed-folder-row-${highlight()}` : undefined}
                aria-busy={loading()} onKeyDown={onListKey} onWheel={onListWheel}>
                <For each={rows()}>{(row, index) =>
                  <li id={`managed-folder-row-${index()}`} class="shell-overlay__row managed-folders__row"
                    classList={{ "shell-overlay__row--active": index() === highlight() }}
                    role="option" aria-selected={index() === highlight()}
                    onClick={() => { select(index()); focusList(); }}
                    onDblClick={() => { select(index()); openFolder(); }}>
                    <Show when={row.folder} keyed fallback={
                      <>
                        <span class="managed-folders__path">{displayPath(row.path)}</span>
                        <span class="managed-folders__meta">{row.meta}</span>
                        <For each={row.reasons}>{reason => <span class="managed-folders__reason">{displayPathText(reason)}</span>}</For>
                      </>
                    }>{folder =>
                      <>
                        <span class="managed-folders__name" title={displayPath(row.path)}>
                          <Glyph name="dir" class="managed-icon" /><span>{folderName(row.path)}</span>
                        </span>
                        <span class="managed-folders__size">
                          <Show when={folder.size.state === "known" && folder.size} fallback="Unknown">{size =>
                            <>
                              <meter aria-hidden="true" min="0" max={Math.max(1, summary()?.matching.largest ?? size().bytes)} value={size().bytes} />
                              {formatBytes(size().bytes)}
                            </>
                          }</Show>
                        </span>
                        <span>{age(folder.ageSeconds)?.replace(/ old$/, "") ?? "Unknown"}</span>
                      </>
                    }</Show>
                  </li>
                }</For>
              </ul>
              <Show when={section() === "folders"}>
                <Show when={lastPin()} fallback={<Pager />}>{change =>
                  <div class="managed-folders__pager">
                    <span role="status">{change().pinned ? "Kept" : "Released"} · {folderName(change().path)}</span>
                    <button class="shell-overlay__btn" type="button" disabled={busy()}
                      onClick={() => changeKeep(change().path, !change().pinned, true)}>Undo</button>
                    <button class="shell-overlay__btn" type="button" aria-label="Dismiss" onClick={() => { setLastPin(undefined); focusList(); }}>
                      <Glyph name="close" class="managed-icon" />
                    </button>
                  </div>
                }</Show>
              </Show>
            </div>
            <Show when={section() === "folders"}>
              <aside class="managed-folders__inspector" aria-label="Selected folder" tabIndex={0}>
                <Show when={selectedFolder()} fallback={<p>Select a folder to see its details.</p>} keyed>{folder =>
                  <>
                    <h3><Glyph name="dir" class="managed-icon" />{folderName(folder.path)}</h3>
                    <p class="managed-folders__path">{displayPath(folder.path)}</p>
                    <div class="managed-folders__commands">
                      <button type="button" class="shell-overlay__btn" disabled={busy()}
                        data-testid="managed-folders-open" onClick={openFolder}>
                        <Glyph name="dirOpen" class="managed-icon" />Open
                      </button>
                      <button type="button" class="shell-overlay__btn" disabled={busy()}
                        data-testid="managed-folders-keep" onClick={() => changeKeep(folder.path, !folder.pins.includes("user"))}>
                        <Glyph name="lock" class="managed-icon" />{folder.pins.includes("user") ? "Release folder" : "Keep folder"}
                      </button>
                    </div>
                    <h4><Glyph name="info" class="managed-icon" />
                      {folder.pins.includes("user") ? "Kept by you" : {
                        reclaimable: "Ready to set aside", active: "Active", blocked: "Blocked",
                        worktrees: "Worktree", caches: "Kept automatically",
                      }[group()]}
                    </h4>
                    <For each={folderReasons(folder)}>{reason => <p>{displayPathText(reason)}</p>}</For>
                    <h4>Folder details</h4>
                    <dl>
                      <dt>Size</dt><dd>{folder.size.state === "known" ? formatBytes(folder.size.bytes) + shareOfEstimate(folder) : "Unknown"}</dd>
                      <Show when={age(folder.ageSeconds)}>{value => <><dt>Age</dt><dd>{value()}</dd></>}</Show>
                      <Show when={folder.kind}><dt>Type</dt><dd>{folder.kind}</dd></Show>
                      <Show when={folder.producer}><dt>Created by</dt><dd>{folder.producer}</dd></Show>
                      <Show when={folder.retainUntil}>{date => <><dt>Keep until</dt> <dd>{dateTime(date())}</dd></>}</Show>
                    </dl>
                  </>
                }</Show>
              </aside>
            </Show>
          </div>
        }>
          <div class="managed-folders__scan">
            <div class="managed-scan-box">
              <div class="managed-scan-box__head">
                <label for="managed-scan-roots" class="managed-scan-box__label">Folders to scan</label>
                <span class="managed-scan-box__hint">
                  Separate multiple folders with commas, or pick them with Browse.
                </span>
              </div>
              <form
                class="managed-scan-toolbar"
                onSubmit={event => {
                  event.preventDefault();
                  void runScan();
                }}
              >
                <input
                  id="managed-scan-roots"
                  data-testid="managed-scan-roots"
                  class="shell-overlay__filter managed-scan-toolbar__input"
                  spellcheck={false}
                  autocomplete="off"
                  value={scanRootsText()}
                  placeholder="e.g. S:\Projects or /home/me/projects"
                  onInput={event => setScanRootsText(event.currentTarget.value)}
                  disabled={busy()}
                />
                <button
                  type="button"
                  class="shell-overlay__btn managed-scan-btn-icon"
                  data-testid="managed-scan-browse"
                  disabled={busy() || pickingScanFolder()}
                  onClick={() => void browseScanFolder()}
                >
                  <Glyph name="dirOpen" class="managed-scan-glyph" />
                  {pickingScanFolder() ? "Opening…" : "Browse…"}
                </button>
                <button
                  type="submit"
                  class="shell-overlay__btn shell-overlay__btn--primary"
                  data-testid="managed-scan-run"
                  disabled={busy() || parsedScanRoots().length === 0}
                >
                  {scanning() ? "Scanning…" : "Scan"}
                </button>
              </form>

              <Show when={parsedScanRoots().length > 0}>
                <div class="managed-scan-chips" aria-label="Selected folders to scan">
                  <For each={parsedScanRoots()}>{root => (
                    <span class="managed-scan-chip">
                      <Glyph name="dir" class="managed-scan-chip__icon" />
                      <span class="managed-scan-chip__path" title={root}>{root}</span>
                      <button
                        type="button"
                        class="managed-scan-chip__remove"
                        aria-label={`Remove ${root}`}
                        disabled={busy()}
                        onClick={() => removeScanRoot(root)}
                      >
                        <Glyph name="close" class="managed-scan-chip__close" />
                      </button>
                    </span>
                  )}</For>
                </div>
              </Show>

              <div class="managed-scan-options">
                <label class="managed-scan-checkbox">
                  <input
                    type="checkbox"
                    data-testid="managed-scan-scratch"
                    checked={scanIncludeScratch()}
                    onChange={event => setScanIncludeScratch(event.currentTarget.checked)}
                    disabled={busy()}
                  />
                  <span>Also include standalone <code>tmp</code> / <code>scratch</code> folders</span>
                </label>

                <Show when={paneSuggestions().length > 0}>
                  <div class="managed-scan-suggestions">
                    <For each={paneSuggestions()}>{item => (
                      <button
                        type="button"
                        class="shell-overlay__btn managed-scan-suggest-btn"
                        disabled={busy()}
                        title={item.path}
                        onClick={() => addScanRoot(item.path)}
                      >
                        + {item.label}
                      </button>
                    )}</For>
                  </div>
                </Show>
              </div>
            </div>

            <Show when={scanning()}>
              <div class="managed-scan-progress" role="status" aria-live="polite" data-testid="managed-scan-progress">
                <div class="managed-scan-progress__head">
                  <span class="managed-scan-progress__title">Scanning folders and measuring sizes…</span>
                  <span class="managed-scan-progress__meta">{parsedScanRoots().length} {parsedScanRoots().length === 1 ? "location" : "locations"}</span>
                </div>
                <div class="managed-scan-progress__track" role="progressbar" aria-label="Scanning folders">
                  <div class="managed-scan-progress__fill managed-scan-progress__fill--indeterminate" />
                </div>
              </div>
            </Show>

            <Show when={intakeProgress()}>{progress => {
              const determinate = () => progress().done !== undefined && progress().total > 0;
              const pct = () => determinate()
                ? Math.min(100, Math.round(((progress().done ?? 0) / progress().total) * 100))
                : 0;
              return (
                <div class="managed-scan-progress" role="status" aria-live="polite" data-testid="managed-intake-progress">
                  <div class="managed-scan-progress__head">
                    <span class="managed-scan-progress__title">
                      <Show
                        when={determinate()}
                        fallback={
                          <>Preparing and moving {progress().total} {progress().total === 1 ? "folder" : "folders"}…</>
                        }
                      >
                        Moving {progress().done} of {progress().total} {progress().total === 1 ? "folder" : "folders"}
                      </Show>
                    </span>
                    <span class="managed-scan-progress__meta managed-folders__numbers">
                      <Show when={determinate()}>
                        {pct()}%
                        <Show when={progress().totalBytes > 0}>
                          {" · "}{formatBytes(progress().bytesDone ?? 0)} / {formatBytes(progress().totalBytes)}
                        </Show>
                        <Show when={(progress().failed ?? 0) > 0}>
                          {" · "}{progress().failed} failed
                        </Show>
                      </Show>
                      <Show when={!determinate() && progress().totalBytes > 0}>
                        {formatBytes(progress().totalBytes)}
                      </Show>
                    </span>
                  </div>
                  <div
                    class="managed-scan-progress__track"
                    role="progressbar"
                    aria-label="Moving selected folders"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={determinate() ? pct() : undefined}
                  >
                    <div
                      class="managed-scan-progress__fill"
                      classList={{ "managed-scan-progress__fill--indeterminate": !determinate() }}
                      style={determinate() ? { width: `${pct()}%` } : undefined}
                    />
                  </div>
                </div>
              );
            }}</Show>

            <Show when={intakeReport()}>{result => {
              const items = () => result().items;
              const movedCount = () => items().filter(
                item => item.status === "moved" || item.status === "moved_and_linked",
              ).length;
              const watchedCount = () => items().filter(item => item.status === "watched_in_place").length;
              const failedItems = () => items().filter(item => item.status === "failed");
              return (
                <>
                  <Show when={failedItems().length > 0}>
                    <div class="managed-scan-banner managed-scan-banner--error" role="alert" data-testid="managed-intake-failures">
                      <p class="managed-scan-banner__title">
                        {movedCount() === 0 && watchedCount() === 0
                          ? `Scan & Move could not move any selected folders (${failedItems().length} failed).`
                          : `Scan & Move finished with ${failedItems().length} failed (${movedCount()} moved, ${formatBytes(result().movedBytes)} relocated, ${watchedCount()} watched).${movedCount() > 0 ? " Use Undo to restore moved folders." : ""}`}
                      </p>
                      <ul class="managed-scan-banner__list">
                        <For each={failedItems()}>{item => (
                          <li>
                            <strong>{displayPath(item.path)}</strong> — {displayPathText(item.reason ?? "Could not move folder.")}
                          </li>
                        )}</For>
                      </ul>
                    </div>
                  </Show>
                  <Show when={failedItems().length === 0}>
                    <div class="managed-scan-banner managed-scan-banner--success" role="status" data-testid="managed-intake-status">
                      <p class="managed-scan-banner__title">
                        Scan &amp; Move finished ({movedCount()} moved, {formatBytes(result().movedBytes)} relocated, {watchedCount()} watched).
                        {movedCount() > 0 ? " Use Undo to restore moved folders." : ""}
                      </p>
                    </div>
                  </Show>
                </>
              );
            }}</Show>

            <Show when={!scanning() && !scanReport()}>
              <div class="managed-scan-guide">
                <p class="managed-scan-guide__title">How Scan &amp; Move works</p>
                <ul class="managed-scan-guide__list">
                  <li>
                    <strong>Finds heavy generated folders</strong> — Cargo <code>target</code>, npm/pnpm/Gradle/Go/uv caches, Playwright reports, and optional scratch folders. Skips <code>.git</code>, links, and already-managed roots.
                  </li>
                  <li>
                    <strong>Recommends the safest action</strong> — <em>Move + link</em> keeps builds working transparently via directory links, <em>Move</em> relocates standalone outputs, or <em>Watch in place</em> leaves folders where they are.
                  </li>
                  <li>
                    <strong>Review before moving</strong> — nothing changes until you confirm, and <strong>Ctrl+Z</strong> undoes moved folders.
                  </li>
                </ul>
              </div>
            </Show>

            <Show when={scanReport()}>{report => (
              <div class="managed-scan-results">
                <div class="managed-scan-summary">
                  <div class="managed-scan-summary__stats">
                    <strong>
                      Found {report().candidates.length} {report().candidates.length === 1 ? "folder" : "folders"}
                    </strong>
                    <span class="managed-folders__meta managed-folders__numbers">
                      {report().incomplete || report().candidates.some(c => c.bytes == null) || report().totalComplete === false
                        ? `Total pending · ${formatBytes(report().totalBytes)} measured`
                        : `${formatBytes(report().totalBytes)} total`}
                      <Show when={selectedScanCandidates().length > 0}>
                        {" · "}{selectedScanCandidates().length} selected ({formatBytes(selectedScanBytes())})
                      </Show>
                    </span>
                    <Show when={report().incomplete && report().incompleteReason}>
                      <span class="managed-scan-badge managed-scan-badge--warn">{report().incompleteReason}</span>
                    </Show>
                  </div>
                  <Show when={report().candidates.length > 0}>
                    <div class="managed-scan-summary__actions">
                      <button
                        type="button"
                        class="shell-overlay__btn managed-scan-suggest-btn"
                        disabled={busy()}
                        onClick={() => setAllScanChecked(true)}
                      >Select all</button>
                      <button
                        type="button"
                        class="shell-overlay__btn managed-scan-suggest-btn"
                        disabled={busy()}
                        onClick={() => setAllScanChecked(false)}
                      >Clear</button>
                    </div>
                  </Show>
                </div>

                <Show
                  when={report().candidates.length > 0}
                  fallback={
                    <div class="managed-scan-empty">
                      <p class="managed-scan-empty__title">No movable folders found</p>
                      <Show when={report().incomplete && report().incompleteReason}>
                        {reason => <p class="managed-scan-empty__copy">{reason()}</p>}
                      </Show>
                      <p class="managed-scan-empty__copy">
                        Scanned {report().visitedEntries} entries
                        {report().skippedManagedRoots > 0 ? ` · skipped ${report().skippedManagedRoots} already-managed` : ""}
                        {report().skippedProtected > 0 ? ` · skipped ${report().skippedProtected} protected` : ""}.
                        Try narrowing the scan to a specific folder such as your Projects or Temp directory.
                      </p>
                    </div>
                  }
                >
                  <ul class="shell-overlay__list managed-folders__list managed-scan-list" aria-label="Discovered folders">
                    <For each={report().candidates}>{cand => {
                      const currentAction = () => scanActions()[cand.path] ?? cand.recommendedAction;
                      const isChecked = () => !!scanChecked()[cand.path];
                      return (
                        <li
                          class="managed-scan-item"
                          classList={{ "managed-scan-item--selected": isChecked() }}
                          data-testid="managed-scan-row"
                        >
                          <div class="managed-scan-item__main">
                            <input
                              type="checkbox"
                              class="managed-scan-item__check"
                              data-testid="managed-scan-check"
                              checked={isChecked()}
                              onChange={event => setScanChecked(prev => ({ ...prev, [cand.path]: event.currentTarget.checked }))}
                              disabled={busy()}
                            />
                            <div class="managed-scan-item__info">
                              <span class="managed-scan-item__path" title={displayPath(cand.path)}>
                                {displayPath(cand.path)}
                              </span>
                              <div class="managed-scan-item__badges">
                                <span class="managed-scan-badge">{cand.kind}</span>
                                <Show when={cand.tool}>{tool => (
                                  <span class="managed-scan-badge">{toolLabel(tool())}</span>
                                )}</Show>
                                <span class="managed-scan-badge managed-folders__numbers">
                                  {cand.bytes != null ? formatBytes(cand.bytes) : "Size unknown"}
                                </span>
                                <Show when={cand.crossVolumeWarning}>
                                  <span class="managed-scan-badge managed-scan-badge--warn">Different drive</span>
                                </Show>
                              </div>
                              <span class="managed-scan-item__reason">{displayPathText(cand.reason)}</span>
                            </div>
                          </div>
                          <select
                            class="shell-overlay__filter managed-scan-item__action"
                            aria-label={`Action for ${cand.path}`}
                            value={currentAction()}
                            onChange={event => {
                              const next = event.currentTarget.value as ManagedIntakeAction;
                              setScanActions(prev => ({ ...prev, [cand.path]: next }));
                              setScanChecked(prev => ({ ...prev, [cand.path]: next !== "skip" }));
                            }}
                            disabled={busy()}
                          >
                            <option value="move">Move</option>
                            <option value="move_and_link">Move + link</option>
                            <option value="watch_in_place">Watch in place</option>
                            <option value="skip">Skip</option>
                          </select>
                        </li>
                      );
                    }}</For>
                  </ul>
                </Show>
              </div>
            )}</Show>
          </div>
        </Show>
        <Show when={issues().length}>
          <details class="managed-folders__messages">
            <summary>{issues().length} report {issues().length === 1 ? "issue" : "issues"}</summary>
            <ul><For each={issues()}>{issue => <li>{displayPathText(issue)}</li>}</For></ul>
          </details>
        </Show>
        <Show when={error() || mutationError()}>
          <p class="shell-overlay__error managed-folders__messages" role="alert">{error() || mutationError()}</p>
        </Show>
        <Show when={mutationStatus(mutation())}>{status =>
          <p class="shell-overlay__hint managed-folders__messages" role="status">{status()}</p>
        }</Show>
        <Show when={skips().length}>
          <details class="managed-folders__messages">
            <summary>Why folders were skipped</summary>
            <ul><For each={skips()}>{row =>
              <li>{displayPath(row.path)} · {row.reasons.map(reason => displayPathText(reason)).join(" · ")}</li>
            }</For></ul>
          </details>
        </Show>
      </div>

      <footer class="shell-overlay__actions managed-folders__actions">
        <Show when={section() !== "folders"}><Pager /></Show>
        <Switch>
          <Match when={section() === "folders"}>
            <Show when={estimate()}>{sizes =>
              <div class="managed-folders__estimate">
                <Glyph name="provLocal" class="managed-icon" />
                <div>
                  <strong>{formatBytes(sizes().bytes)} {sizes().unknown ? "measured" : "reclaimable"}</strong>
                  <div>All reclaimable folders · {counts()?.reclaimable ?? 0}{sizes().unknown ? " · " + sizes().unknown + " unknown" : ""} · Space is freed after deletion</div>
                </div>
              </div>
            }</Show>
            <button type="button" class="shell-overlay__btn shell-overlay__btn--primary" disabled={busy()}
              data-testid="managed-folders-review" onClick={reviewPlan}>Review Plan <Glyph name="arrowRight" class="managed-icon" /></button>
          </Match>
          <Match when={section() === "scan"}>
            <button type="button" class="shell-overlay__btn" disabled={busy()}
              onClick={() => showSection("folders")}>Back to Folders</button>
            <button type="button" class="shell-overlay__btn shell-overlay__btn--primary"
              data-testid="managed-intake-confirm"
              disabled={busy() || selectedScanCandidates().length === 0}
              onClick={() => void confirmIntake()}>
              <Show
                when={intakeProgress()}
                fallback={
                  selectedScanCandidates().length > 0
                    ? `Confirm & Move (${selectedScanCandidates().length})`
                    : "Confirm & Move"
                }
              >{p => p().done !== undefined ? `Moving ${p().done} / ${p().total}…` : "Moving…"}</Show>
            </button>
          </Match>
          <Match when={section() === "plan"}>
            <button type="button" class="shell-overlay__btn" disabled={busy()}
              onClick={() => showSection("folders")}>Back to Folders</button>
            <button type="button" class="shell-overlay__btn shell-overlay__btn--primary"
              disabled={!plan()?.quarantineCount || busy() || loading() || !!error()}
              data-testid="managed-folders-confirm" onClick={confirmPlan}>Confirm Set Aside</button>
          </Match>
          <Match when={section() === "quarantine"}>
            <button type="button" class="shell-overlay__btn" disabled={busy()}
              onClick={() => showSection("folders")}>Back to Folders</button>
            <button type="button" class="shell-overlay__btn shell-overlay__btn--primary"
              disabled={!selectedReceipt() || busy()} data-testid="managed-folders-restore" onClick={restoreFolder}>Restore</button>
          </Match>
        </Switch>
        <Show when={section() !== "folders"}>
          <Show when={section() !== "scan"}>
            <button type="button" class="shell-overlay__btn" disabled={busy() || section() === "plan" || loading()}
              onClick={() => { showPage(section(), offset(), true); focusList(); }}>Refresh</button>
          </Show>
          <button type="button" class="shell-overlay__btn" data-testid="managed-folders-operations"
            onClick={operations}>
            Operations
          </button>
          <button type="button" class="shell-overlay__btn" onClick={props.onClose}>Close</button>
        </Show>
      </footer>
    </dialog>
  );
}
