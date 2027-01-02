/**
 * Queue query store — Jobs / Job / JobErrors / Undo, refreshed on invalidation.
 *
 * `JobUpdated` is an address: this store re-queries. Progress, conflicts, and
 * outcomes come from query results, never from the event payload alone.
 *
 * Startup is show-and-wait: `refreshJobs` lists recovered work and never
 * dispatches resume. Conflict focus auto-opens from query results.
 */
import { batch, createSignal, type Accessor } from "solid-js";

import type {
  Command,
  ConflictDecision,
  FailureDecision,
  ReadOnlyDecision,
  FileOutcomeWindow,
  JobErrorWindow,
  JobInfo,
  Observation,
  Query,
  QueryResult,
  QueueSummary,
  QueueView,
  QueueWindow,
  RetryOutcome,
  RevealWhich,
  UndoInfo,
} from "../generated/api";
import { isActiveJob } from "./aggregate";
import { canActivateRedo, canActivateUndo } from "./activityRow";
import { ACTIVE_PAGE_SIZE, HISTORY_PAGE_SIZE, MAX_QUEUE_WINDOW_LEN } from "./drawerPaging";
import { createConflictFocus, remainingParkedCount, resolveConflictCommand } from "./conflict";
import { commandForAction, type JobAction } from "./controls";
import { mergeQueueWindowPage, type QueueWindowState } from "./drawerPaging";
import {
  DEFAULT_FILTER,
  filtersEqual,
  historyCountsView,
  toQueryFilter,
  type HistoryCountsView,
  type HistoryFilterState,
} from "./historyFilter";

export const JOB_ERRORS_WINDOW = 50;
export type IssuePage = JobErrorWindow & { offset?: number };

/**
 * Command pending/refusal feedback for one job's addressed control
 * (OPERATIONS.md "Controls and states": "After sending a command, show
 * pending state until acknowledged and display any error next to that
 * operation; never optimistically claim it paused.").
 *
 * `error` absent means "dispatched, not yet confirmed" (pending spinner).
 * `error` present means the engine refused it — kept on screen until the
 * *next* `runJobAction` on the same job overwrites it, deliberately not
 * auto-cleared by the next unrelated `onJobUpdated`: a refusal is a fact
 * worth reading, not a spinner to time out.
 */
export interface PendingAction {
  action: JobAction;
  error?: string;
}

export type QueueQueryFn = (q: Query) => Promise<QueryResult>;
/** What `Command::RevealJobPath` showed: the folder, the item, and the first missing path when the item is gone. */
export type RevealedPath = Extract<QueryResult, { Revealed: unknown }>["Revealed"];
export type QueueDispatchFn = (command: Command) => Promise<QueryResult | null>;

export interface QueueStore {
  requestElevation?: QueueDispatchFn;
  jobs: Accessor<JobInfo[]>;
  /** Authoritative global undo status; undefined only until the first query lands. */
  undo: Accessor<UndoInfo | undefined>;
  job: (id: number) => Accessor<JobInfo | null | undefined>;
  jobErrors: (id: number) => Accessor<IssuePage | undefined>;
  /** `Query::QueueSummary` — the closed band's authority; undefined until the first query lands. */
  queueSummary: Accessor<QueueSummary | undefined>;
  /**
   * A bounded, paginated `Query::QueueWindow` view (Active or History),
   * loaded independently per view — undefined until `refreshQueueWindow` has
   * been called for that view at least once. See `drawerPaging.ts`.
   */
  queueWindow: (view: QueueView) => Accessor<QueueWindowState | undefined>;
  refreshQueueWindow: (view: QueueView, offset: number, len: number) => Promise<QueueWindow>;
  /**
   * The History filter every History window request sends (`historyFilter.ts`).
   * Kept in memory only: it lasts while the app runs and resets on restart.
   */
  historyFilter: Accessor<HistoryFilterState>;
  /**
   * Replace the History filter. When it asks core for something different,
   * History reloads from the top (offset 0, one page) and replies still in
   * flight for the previous filter are ignored.
   */
  setHistoryFilter: (next: HistoryFilterState) => Promise<void>;
  /**
   * The filter the History window on screen was loaded under. It differs
   * from `historyFilter` between a filter change and core's reply to it,
   * while the previous filter's rows are still shown.
   */
  historyWindowFilter: Accessor<HistoryFilterState | undefined>;
  /** Status counts from the latest History reply; undefined until one lands. */
  historyCounts: Accessor<HistoryCountsView | undefined>;
  /**
   * `Query::TransferDetail` for one job, bounded per id — undefined until
   * `refreshTransferDetail(id)` has been called for that id at least once.
   * Never paged: the band fetches this only for the at-most-two jobs a mode
   * actually names (`bandSelection.ts`).
   */
  transferDetail: (id: number) => Accessor<Observation | undefined>;
  /** Pending/refusal feedback per addressed job id — see `PendingAction`. */
  pendingActions: Accessor<Record<number, PendingAction>>;
  panelOpen: Accessor<boolean>;
  /**
   * Job the next drawer open should address (Queue targeting). Undefined when
   * Queue opened the drawer without targeting a row.
   */
  panelFocusJobId: Accessor<number | undefined>;
  openPanel: (jobId?: number) => void;
  closePanel: () => void;
  /**
   * Job whose transfer-details dialog is open. Fetching `TransferDetail`
   * happens while this id is set; closing it dispatches no pause/cancel.
   */
  detailsJobId: Accessor<number | undefined>;
  openDetails: (jobId: number) => Promise<void>;
  closeDetails: () => void;
  focusedConflictId: Accessor<number | null>;
  remainingParked: Accessor<number>;
  refreshJobs: () => Promise<JobInfo[]>;
  refreshUndo: () => Promise<UndoInfo>;
  refreshJob: (id: number) => Promise<JobInfo | null>;
  refreshJobErrors: (id: number, offset?: number) => Promise<JobErrorWindow>;
  refreshQueueSummary: () => Promise<QueueSummary>;
  refreshTransferDetail: (id: number) => Promise<Observation>;
  /**
   * `Query::FileOutcomeWindow` for one job — undefined until
   * `refreshFileOutcomeWindow` has been called for that id at least once.
   */
  fileOutcomeWindow: (id: number) => Accessor<FileOutcomeWindow | undefined>;
  /** Absolute file index of `fileOutcomeWindow(id).rows[0]` (see `outcomeBase`). */
  fileOutcomeOffset: (id: number) => Accessor<number>;
  refreshFileOutcomeWindow: (id: number, offset: number, len: number) => Promise<FileOutcomeWindow>;
  /** `Command::AcknowledgeIssues` for the failure-count version actually displayed. */
  acknowledgeIssues: (jobId: number, version: number) => Promise<void>;
  /** `Command::ClearHistory` — removes every finished job while keeping active work and Undo. */
  clearHistory: () => Promise<void>;
  /** `Command::DismissHistoryJob` — removes one finished job from History. */
  dismissHistoryJob: (jobId: number) => Promise<void>;
  /**
   * `Command::RetryFailed` — retry a finished job's failed items as a new,
   * linked job. On submission the summary, jobs and loaded windows refresh so
   * the new job shows in Active and the band, and the original shows it was
   * retried. Undefined when a retry of the same job is still in flight (a
   * second press must not submit a second job).
   */
  retryFailed: (jobId: number) => Promise<RetryOutcome | undefined>;
  /**
   * `Command::RevealJobPath` — show a finished job's source or destination
   * in a pane with the cursor on it. Core picks the pane (source: active,
   * destination: the other). Returns what core showed.
   */
  revealJobPath: (jobId: number, which: RevealWhich) => Promise<RevealedPath>;
  /** Re-sync summary/history/jobs after an external clear (e.g., command palette `queue.clear_history`). */
  syncAfterHistoryCleared: () => Promise<void>;
  /** Dispatch the shared command only for an authoritative Ready state. */
  runUndo: () => Promise<boolean>;
  /** `file.redo`, under the same rule: only when core reports redo Ready. */
  runRedo: () => Promise<boolean>;
  /** Invalidate from `JobUpdated`: Jobs + Job + Undo; JobErrors only if already visible. */
  onJobUpdated: (jobId: number) => Promise<void>;
  pauseJob: (id: number) => Promise<void>;
  resumeJob: (id: number) => Promise<void>;
  resumeRecoveredJob: (id: number) => Promise<void>;
  cancelJob: (id: number) => Promise<void>;
  runJobAction: (job: JobInfo, action: JobAction) => Promise<void>;
  resolveConflict: (
    jobId: number,
    decision: ConflictDecision,
    applyToAll: boolean,
    expectedGeneration?: number,
  ) => Promise<void>;
  dismissConflict: () => void;
  resolveConflictNamed: (jobId: number, name: string, expectedGeneration: number) => Promise<void>;
  resolveFailure: (jobId: number, decision: FailureDecision, expectedGeneration: number) => Promise<void>;
  resolveReadOnly: (jobId: number, decision: ReadOnlyDecision, applyToAll: boolean, expectedGeneration: number) => Promise<void>;
  reopenConflict: (jobId: number) => void;
}

/**
 * Whether an action on a job is still in flight — its controls stay disabled
 * until core's answer lands, so a slow Cancel shows it was heard instead of
 * looking ignored.
 */
export function jobActionBusy(pending: PendingAction | undefined): boolean {
  return pending != null && !pending.error;
}

export function createQueueStore(deps: {
  query: QueueQueryFn;
  dispatch?: QueueDispatchFn;
  /** Terminal query results can change pane selection without a listing event. */
  onTerminalJob?: (job: JobInfo, readDetail: () => Promise<Observation>) => void | Promise<void>;
}): QueueStore {
  const [jobs, setJobs] = createSignal<JobInfo[]>([]);
  const [undo, setUndo] = createSignal<UndoInfo>();
  const [jobById, setJobById] = createSignal<Record<number, JobInfo | null>>({});
  const [errorsById, setErrorsById] = createSignal<Record<number, IssuePage>>({});
  const [queueSummary, setQueueSummary] = createSignal<QueueSummary>();
  const [activeWindow, setActiveWindow] = createSignal<QueueWindowState>();
  const [historyWindow, setHistoryWindow] = createSignal<QueueWindowState>();
  const [historyFilter, setHistoryFilterState] = createSignal<HistoryFilterState>(DEFAULT_FILTER);
  const [historyCounts, setHistoryCounts] = createSignal<HistoryCountsView>();
  const [historyWindowFilter, setHistoryWindowFilter] = createSignal<HistoryFilterState>();
  /** Bumped when the History filter changes, so a reply for the previous filter cannot write. */
  let historyFilterEpoch = 0;
  const [transferDetailById, setTransferDetailById] = createSignal<Record<number, Observation>>(
    {},
  );
  const [fileOutcomeById, setFileOutcomeById] = createSignal<Record<number, FileOutcomeWindow>>({});
  const [pendingActions, setPendingActions] = createSignal<Record<number, PendingAction>>({});
  const [panelOpen, setPanelOpen] = createSignal(false);
  const [panelFocusJobId, setPanelFocusJobId] = createSignal<number | undefined>(undefined);
  const [detailsJobId, setDetailsJobId] = createSignal<number | undefined>(undefined);
  /** Bumped on open/close/replace so a late Details fetch cannot write. */
  let detailsEpoch = 0;
  const transferDetailInFlight = new Map<number, Promise<Observation>>();
  const transferDetailQueued = new Set<number>();
  const fileOutcomeInFlight = new Map<number, Promise<FileOutcomeWindow>>();
  const fileOutcomeQueued = new Map<number, { offset: number; len: number }>();
  const [fileOutcomeBaseById, setFileOutcomeBaseById] = createSignal<Record<number, number>>({});
  /** Job ids for which the errors view has been opened (failures visible). */
  const visibleErrors = new Set<number>();
  const conflict = createConflictFocus();

  function dropFileOutcomes(id: number): void {
    fileOutcomeQueued.delete(id);
    setFileOutcomeBaseById((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    setFileOutcomeById((prev) => {
      if (!(id in prev)) return prev;
      const next = { ...prev };
      delete next[id];
      return next;
    });
  }

  async function send(command: Command): Promise<void> {
    if (!deps.dispatch) {
      throw new Error("queue store: dispatch is not configured");
    }
    await deps.dispatch(command);
  }

  async function refreshJobs(): Promise<JobInfo[]> {
    const result = await deps.query("Jobs");
    if (!("Jobs" in result)) {
      throw new Error(`expected a Jobs result, got ${Object.keys(result)[0]}`);
    }
    setJobs(result.Jobs);
    conflict.observe(result.Jobs);
    return result.Jobs;
  }

  async function refreshJob(id: number): Promise<JobInfo | null> {
    const result = await deps.query({ Job: { job: id } });
    if (!("Job" in result)) {
      throw new Error(`expected a Job result, got ${Object.keys(result)[0]}`);
    }
    setJobById((prev) => ({ ...prev, [id]: result.Job }));
    return result.Job;
  }

  async function refreshUndo(): Promise<UndoInfo> {
    const result = await deps.query("Undo");
    if (!("Undo" in result)) {
      throw new Error(`expected an Undo result, got ${Object.keys(result)[0]}`);
    }
    setUndo(result.Undo);
    return result.Undo;
  }

  async function refreshJobErrors(id: number, offset = 0): Promise<JobErrorWindow> {
    const result = await deps.query({
      JobErrors: { job: id, offset, len: JOB_ERRORS_WINDOW },
    });
    if (!("JobErrors" in result)) {
      throw new Error(`expected a JobErrors result, got ${Object.keys(result)[0]}`);
    }
    visibleErrors.add(id);
    setErrorsById((prev) => ({ ...prev, [id]: offset ? { ...result.JobErrors, offset } : result.JobErrors }));
    return result.JobErrors;
  }

  async function refreshQueueSummary(): Promise<QueueSummary> {
    const result = await deps.query("QueueSummary");
    if (!("QueueSummary" in result)) {
      throw new Error(`expected a QueueSummary result, got ${Object.keys(result)[0]}`);
    }
    setQueueSummary(result.QueueSummary);
    return result.QueueSummary;
  }

  async function refreshQueueWindow(view: QueueView, offset: number, len: number): Promise<QueueWindow> {
    const epoch = historyFilterEpoch;
    const filterState = historyFilter();
    const filter = view === "History" ? toQueryFilter(filterState) : undefined;
    const result = await deps.query({ QueueWindow: { view, offset, len, ...(filter ? { filter } : {}) } });
    if (!("QueueWindow" in result)) {
      throw new Error(`expected a QueueWindow result, got ${Object.keys(result)[0]}`);
    }
    if (view === "History") {
      if (epoch !== historyFilterEpoch) return result.QueueWindow;
      setHistoryCounts(historyCountsView(result.QueueWindow.counts));
    }
    const setWindow = view === "Active" ? setActiveWindow : setHistoryWindow;
    const getWindow = view === "Active" ? activeWindow : historyWindow;
    const prev = getWindow() ?? { jobs: [], total: 0 };
    batch(() => {
      setWindow(mergeQueueWindowPage(prev, { jobs: result.QueueWindow.jobs, offset, total: result.QueueWindow.total }));
      if (view === "History") setHistoryWindowFilter(filterState);
    });
    return result.QueueWindow;
  }

  async function setHistoryFilter(next: HistoryFilterState): Promise<void> {
    const changed = !filtersEqual(historyFilter(), next);
    setHistoryFilterState(next);
    if (!changed) return;
    historyFilterEpoch += 1;
    await refreshQueueWindow("History", 0, HISTORY_PAGE_SIZE);
  }

  async function loadTransferDetail(id: number): Promise<Observation> {
    const epoch = detailsEpoch;
    const forDetails = detailsJobId() === id;
    const result = await deps.query({ TransferDetail: { job: id } });
    if (!("TransferDetail" in result)) {
      throw new Error(`expected a TransferDetail result, got ${Object.keys(result)[0]}`);
    }
    if (forDetails && (detailsEpoch !== epoch || detailsJobId() !== id)) {
      return result.TransferDetail;
    }
    setTransferDetailById((prev) => ({ ...prev, [id]: result.TransferDetail }));
    return result.TransferDetail;
  }

  async function refreshTransferDetail(id: number): Promise<Observation> {
    const existing = transferDetailInFlight.get(id);
    if (existing) {
      transferDetailQueued.add(id);
      return existing;
    }
    const run = (async () => {
      try {
        return await loadTransferDetail(id);
      } finally {
        transferDetailInFlight.delete(id);
        if (transferDetailQueued.delete(id)) {
          void refreshTransferDetail(id);
        }
      }
    })();
    transferDetailInFlight.set(id, run);
    return run;
  }

  async function loadFileOutcomeWindow(
    id: number,
    offset: number,
    len: number,
  ): Promise<FileOutcomeWindow> {
    const epoch = detailsEpoch;
    // Callers page relative to the window's first row; core indexes files
    // absolutely and keeps only the newest ones. A head read (offset 0)
    // re-anchors near the live edge instead of asking for index 0, which on
    // a big job is long expired.
    const known = fileOutcomeById()[id];
    let base = offset === 0 && known !== undefined
      ? outcomeBase(known, transferDetailById()[id], len)
      : (fileOutcomeBaseById()[id] ?? 0);
    let page = await queryFileOutcomes(id, base + offset, len);
    if (offset === 0 && page.rows[0] === "Expired") {
      if (page.retained_from < page.total) {
        base = outcomeBase(page, transferDetailById()[id], len);
        page = await queryFileOutcomes(id, base, len);
      } else {
        base = page.retained_from;
        page = { ...page, rows: [] };
      }
    }
    if (detailsEpoch !== epoch) {
      return page;
    }
    const existing = fileOutcomeById()[id];
    if (existing !== undefined && page.generation < existing.generation) {
      return page;
    }
    const sameGeneration = existing !== undefined && page.generation === existing.generation;
    const replace = offset === 0 || existing === undefined || !sameGeneration;
    const rows = replace ? page.rows : [...existing.rows.slice(0, offset), ...page.rows];
    // A replaced window starts where this page did.
    if (replace) setFileOutcomeBaseById((prev) => ({ ...prev, [id]: base + offset }));
    setFileOutcomeById((prev) => ({ ...prev, [id]: { ...page, rows } }));
    return page;
  }

  async function queryFileOutcomes(id: number, offset: number, len: number): Promise<FileOutcomeWindow> {
    const result = await deps.query({ FileOutcomeWindow: { job: id, offset, len } });
    if (!("FileOutcomeWindow" in result)) {
      throw new Error(`expected a FileOutcomeWindow result, got ${Object.keys(result)[0]}`);
    }
    return result.FileOutcomeWindow;
  }

  async function refreshFileOutcomeWindow(
    id: number,
    offset: number,
    len: number,
  ): Promise<FileOutcomeWindow> {
    const existing = fileOutcomeInFlight.get(id);
    if (existing) {
      fileOutcomeQueued.set(id, { offset, len });
      return existing;
    }
    const epoch = detailsEpoch;
    const run = (async () => {
      try {
        return await loadFileOutcomeWindow(id, offset, len);
      } finally {
        fileOutcomeInFlight.delete(id);
        const queued = fileOutcomeQueued.get(id);
        if (queued !== undefined) {
          fileOutcomeQueued.delete(id);
          if (detailsEpoch === epoch) {
            void refreshFileOutcomeWindow(id, queued.offset, queued.len);
          }
        }
      }
    })();
    fileOutcomeInFlight.set(id, run);
    return run;
  }

  async function acknowledgeIssues(jobId: number, version: number): Promise<void> {
    await send({ AcknowledgeIssues: { job: jobId, version } });
  }

  function evictJobCaches(ids: Iterable<number>): void {
    const removed = new Set(ids);
    if (removed.size === 0) return;
    const currentDetails = detailsJobId();
    if (currentDetails !== undefined && removed.has(currentDetails)) {
      closeDetails();
    }
    for (const id of removed) {
      visibleErrors.delete(id);
      dropFileOutcomes(id);
    }
    setTransferDetailById((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const id of removed) {
        if (id in next) {
          delete next[id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
    setErrorsById((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const id of removed) {
        if (id in next) {
          delete next[id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
    setJobById((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const id of removed) {
        if (id in next) {
          delete next[id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
    setPendingActions((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const id of removed) {
        if (id in next) {
          delete next[id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }

  async function syncAfterHistoryCleared(): Promise<void> {
    const activeIds = new Set<number>(
      jobs()
        .filter((job) => isActiveJob(job.state))
        .map((job) => job.id),
    );
    const terminalIds = new Set<number>([
      ...(historyWindow()?.jobs.map((job) => job.id) ?? []),
      ...jobs()
        .filter((job) => !isActiveJob(job.state))
        .map((job) => job.id),
    ]);
    for (const cached of [
      ...Object.keys(fileOutcomeById()),
      ...Object.keys(transferDetailById()),
      ...Object.keys(errorsById()),
    ]) {
      const id = Number(cached);
      if (!activeIds.has(id)) {
        terminalIds.add(id);
      }
    }
    evictJobCaches(terminalIds);
    const tasks: Promise<unknown>[] = [refreshQueueSummary(), refreshJobs()];
    if (historyWindow() !== undefined || panelOpen()) {
      tasks.push(refreshQueueWindow("History", 0, HISTORY_PAGE_SIZE));
    }
    await Promise.all(tasks);
  }

  async function clearHistory(): Promise<void> {
    await send("ClearHistory");
    await syncAfterHistoryCleared();
  }

  async function dismissHistoryJob(jobId: number): Promise<void> {
    await send({ DismissHistoryJob: { job: jobId } });
    evictJobCaches([jobId]);
    const tasks: Promise<unknown>[] = [refreshQueueSummary(), refreshJobs()];
    if (historyWindow() !== undefined || panelOpen()) {
      tasks.push(reloadHistoryKeepingDepth());
    }
    await Promise.all(tasks);
  }

  /**
   * Reload History from the top, keeping how many rows were loaded. Core
   * refuses a window longer than `MAX_QUEUE_WINDOW_LEN`, so a deeper list is
   * asked for in pages, one after another: the first (offset 0) replaces the
   * loaded set and each later one appends right after it. Every page goes
   * through `refreshQueueWindow`, so a filter change mid-way still keeps a
   * stale page from writing — and ends the reload.
   */
  async function reloadHistoryKeepingDepth(): Promise<void> {
    // Rows still from the previous filter say nothing about this filter's depth.
    const shown = historyWindowFilter();
    const current = shown !== undefined && filtersEqual(shown, historyFilter());
    const depth = Math.max(current ? (historyWindow()?.jobs.length ?? 0) : 0, HISTORY_PAGE_SIZE);
    const epoch = historyFilterEpoch;
    for (let offset = 0; offset < depth; offset += MAX_QUEUE_WINDOW_LEN) {
      const len = Math.min(MAX_QUEUE_WINDOW_LEN, depth - offset);
      const page = await refreshQueueWindow("History", offset, len);
      if (epoch !== historyFilterEpoch || page.jobs.length < len) return;
    }
  }

  /** Jobs whose retry is in flight. */
  const retrying = new Set<number>();

  async function retryFailed(jobId: number): Promise<RetryOutcome | undefined> {
    if (retrying.has(jobId)) return undefined;
    retrying.add(jobId);
    try {
      if (!deps.dispatch) throw new Error("queue store: dispatch is not configured");
      const result = await deps.dispatch({ RetryFailed: { job: jobId, dry_run: false } });
      if (result == null || !("RetryFailed" in result)) {
        throw new Error(`expected a RetryFailed result, got ${result == null ? "nothing" : Object.keys(result)[0]}`);
      }
      const outcome = result.RetryFailed;
      if ("Submitted" in outcome) {
        const tasks: Promise<unknown>[] = [refreshQueueSummary(), refreshJobs()];
        const active = activeWindow();
        if (active !== undefined || panelOpen()) {
          tasks.push(refreshQueueWindow("Active", 0, Math.max(active?.jobs.length ?? 0, ACTIVE_PAGE_SIZE)));
        }
        if (historyWindow() !== undefined || panelOpen()) {
          tasks.push(reloadHistoryKeepingDepth());
        }
        await Promise.all(tasks);
      }
      return outcome;
    } finally {
      retrying.delete(jobId);
    }
  }

  async function revealJobPath(jobId: number, which: RevealWhich): Promise<RevealedPath> {
    if (!deps.dispatch) throw new Error("queue store: dispatch is not configured");
    const result = await deps.dispatch({ RevealJobPath: { job: jobId, which, pane: null } });
    if (result == null || !("Revealed" in result)) {
      throw new Error(`expected a Revealed result, got ${result == null ? "nothing" : Object.keys(result)[0]}`);
    }
    return result.Revealed;
  }

  function closeDetails(): void {
    detailsEpoch += 1;
    const closed = detailsJobId();
    setDetailsJobId(undefined);
    if (closed !== undefined) {
      dropFileOutcomes(closed);
    }
  }

  async function onJobUpdated(jobId: number): Promise<void> {
    const prevJob = jobById()[jobId] ?? jobs().find((entry) => entry.id === jobId);
    const knownInList = jobs().some((entry) => entry.id === jobId);
    const updated = await refreshJob(jobId);
    const steadyRunningTick =
      knownInList &&
      prevJob != null &&
      updated != null &&
      prevJob.state === "Running" &&
      updated.state === "Running" &&
      prevJob.failure_count === updated.failure_count &&
      prevJob.decisions == null &&
      updated.decisions == null &&
      prevJob.parked_failure == null &&
      updated.parked_failure == null;

    const tasks: Promise<unknown>[] = [];
    if (steadyRunningTick) {
      // Progress-only tick on an already-running job: patch in-memory lists
      // directly instead of refetching all 1,000 History jobs or reloading
      // History pages on every progress event.
      setJobs((prev) => prev.map((entry) => (entry.id === jobId ? updated : entry)));
      setActiveWindow((prev) =>
        prev
          ? {
              ...prev,
              jobs: prev.jobs.map((entry) => (entry.id === jobId ? updated : entry)),
            }
          : prev,
      );
      if (undo()?.state !== "Busy") {
        tasks.push(refreshUndo());
      }
      if (panelOpen() && jobId in transferDetailById()) {
        tasks.push(refreshTransferDetail(jobId));
      }
    } else {
      if (knownInList && updated != null) {
        // Patch the existing job in place instead of refetching up to 1,000
        // History jobs via `Query::Jobs` on every state transition.
        const nextJobs = jobs().map((entry) => (entry.id === jobId ? updated : entry));
        setJobs(nextJobs);
        conflict.observe(nextJobs);
        tasks.push(refreshUndo());
      } else {
        tasks.push(refreshJobs(), refreshUndo());
      }
      if (panelOpen()) {
        const active = activeWindow();
        if (active !== undefined) {
          tasks.push(refreshQueueWindow("Active", 0, Math.max(active.jobs.length, ACTIVE_PAGE_SIZE)));
        }
        const history = historyWindow();
        if (history !== undefined) {
          tasks.push(reloadHistoryKeepingDepth());
        }
        // Featured (closed band) plus already-cached observations for jobs
        // actually in the loaded windows. A Details-only cache for a job that
        // is neither featured nor in those windows stays idle — closing the
        // dialog must not keep a hidden detail subscription alive.
        const visibleIds = new Set<number>([
          ...(queueSummary()?.featured ?? []),
          ...(active?.jobs.map((job) => job.id) ?? []),
          ...(history?.jobs.map((job) => job.id) ?? []),
        ]);
        for (const id of Object.keys(transferDetailById()).map(Number)) {
          if (visibleIds.has(id)) {
            tasks.push(refreshTransferDetail(id));
          }
        }
      }
    }
    if (visibleErrors.has(jobId)) {
      tasks.push(refreshJobErrors(jobId, errorsById()[jobId]?.offset));
    }
    const details = detailsJobId();
    if (details === jobId) {
      if (!(steadyRunningTick && panelOpen() && jobId in transferDetailById())) {
        tasks.push(refreshTransferDetail(details));
      }
      const outcomes = fileOutcomeById()[details];
      if (outcomes !== undefined) {
        tasks.push(refreshFileOutcomeWindow(details, 0, Math.max(outcomes.rows.length, 1)));
      }
    }
    await Promise.all(tasks);
    if (updated != null && !isActiveJob(updated.state)) {
      // Read detail after observing terminal state so the report includes the last archive.
      await deps.onTerminalJob?.(updated, () => loadTransferDetail(jobId));
    }
    // Authoritative state has landed for this job: a plain pending mark is
    // now stale and clears. A refusal's error text is a fact worth keeping
    // on screen — it persists until the user tries the control again
    // (`runJobAction` overwrites it below), not until the next unrelated
    // authoritative snapshot.
    setPendingActions((prev) => {
      const current = prev[jobId];
      if (!current || current.error) return prev;
      const next = { ...prev };
      delete next[jobId];
      return next;
    });
  }

  async function runJobAction(info: JobInfo, action: JobAction): Promise<void> {
    // One action at a time per job: the controls are disabled while one is
    // in flight (`jobActionBusy`), and a second click must not queue behind it.
    if (jobActionBusy(pendingActions()[info.id])) return;
    if (action === "showErrors") {
      await refreshJobErrors(info.id);
      return;
    }
    if (action === "reopenConflict") {
      closeDetails();
      conflict.reopen(info.id);
      return;
    }
    const command = commandForAction(info.id, action);
    if (!command) return;
    setPendingActions((prev) => ({ ...prev, [info.id]: { action } }));
    try {
      await send(command);
    } catch (err) {
      setPendingActions((prev) => ({
        ...prev,
        [info.id]: { action, error: err instanceof Error ? err.message : String(err) },
      }));
      throw err;
    }
  }

  /** One step of the global undo action, then the status it changed. */
  async function runUndoStep(id: "file.undo" | "file.redo", ready: boolean): Promise<boolean> {
    if (!ready) return false;
    await send({ Execute: { id } });
    await Promise.all([refreshJobs(), refreshUndo()]);
    return true;
  }

  const runUndo = () => runUndoStep("file.undo", canActivateUndo(undo()));
  const runRedo = () => runUndoStep("file.redo", canActivateRedo(undo()));

  async function resolveConflict(
    jobId: number,
    decision: ConflictDecision,
    applyToAll: boolean,
    expectedGeneration?: number,
  ): Promise<void> {
    await send(resolveConflictCommand(jobId, decision, applyToAll, expectedGeneration));
    clearAnsweredQuestion(jobId, expectedGeneration);
  }

  function clearAnsweredQuestion(jobId: number, generation?: number): void {
    if (generation === undefined || jobs().find((job) => job.id === jobId)?.generation === generation) {
      conflict.clearAfterResolve(jobId);
    }
  }

  async function resolveConflictNamed(jobId: number, name: string, expectedGeneration: number): Promise<void> {
    await send({ ResolveConflictNamed: { job: jobId, name, expected_generation: expectedGeneration } });
    clearAnsweredQuestion(jobId, expectedGeneration);
  }

  async function resolveFailure(jobId: number, decision: FailureDecision, expectedGeneration: number): Promise<void> {
    await send({ ResolveFailure: { job: jobId, decision, expected_generation: expectedGeneration } });
    clearAnsweredQuestion(jobId, expectedGeneration);
  }

  async function resolveReadOnly(jobId: number, decision: ReadOnlyDecision, applyToAll: boolean, expectedGeneration: number): Promise<void> {
    await send({ ResolveReadOnly: { job: jobId, decision, apply_to_all: applyToAll, expected_generation: expectedGeneration } });
    clearAnsweredQuestion(jobId, expectedGeneration);
  }

  return {
    jobs,
    undo,
    job: (id) => () => jobById()[id],
    jobErrors: (id) => () => errorsById()[id],
    queueSummary,
    queueWindow: (view) => (view === "Active" ? activeWindow : historyWindow),
    refreshQueueWindow,
    historyFilter,
    historyWindowFilter,
    setHistoryFilter,
    historyCounts,
    transferDetail: (id) => () => transferDetailById()[id],
    pendingActions,
    panelOpen,
    panelFocusJobId,
    openPanel: (jobId?: number) => {
      setPanelFocusJobId(jobId);
      setPanelOpen(true);
    },
    closePanel: () => {
      setPanelFocusJobId(undefined);
      setPanelOpen(false);
    },
    detailsJobId,
    openDetails: async (jobId: number) => {
      detailsEpoch += 1;
      const previous = detailsJobId();
      if (previous !== undefined && previous !== jobId) {
        dropFileOutcomes(previous);
      }
      setDetailsJobId(jobId);
      await refreshTransferDetail(jobId);
    },
    closeDetails,
    focusedConflictId: conflict.focusedId,
    remainingParked: () => remainingParkedCount(jobs(), conflict.focusedId()),
    refreshJobs,
    refreshUndo,
    refreshJob,
    refreshJobErrors,
    refreshQueueSummary,
    refreshTransferDetail,
    fileOutcomeWindow: (id) => () => fileOutcomeById()[id],
    fileOutcomeOffset: (id) => () => fileOutcomeBaseById()[id] ?? 0,
    refreshFileOutcomeWindow,
    acknowledgeIssues,
    clearHistory,
    dismissHistoryJob,
    retryFailed,
    async requestElevation(command) {
      if (!deps.dispatch) throw new Error("The queue is unavailable.");
      const result = await deps.dispatch(command);
      if (result && "ElevatedJob" in result) {
        if (typeof command === "object" && "RetryElevated" in command && command.RetryElevated.generation != null) conflict.dismiss();
        void refreshJobs().catch(() => undefined);
      }
      return result;
    },
    revealJobPath,
    syncAfterHistoryCleared,
    runUndo,
    runRedo,
    onJobUpdated,
    pauseJob: (id) => send({ PauseJob: { job: id } }),
    resumeJob: (id) => send({ ResumeJob: { job: id } }),
    resumeRecoveredJob: (id) => send({ ResumeRecovered: { job: id } }),
    cancelJob: (id) => send({ CancelJob: { job: id } }),
    runJobAction,
    resolveConflict,
    resolveConflictNamed,
    resolveFailure,
    resolveReadOnly,
    dismissConflict: () => conflict.dismiss(),
    reopenConflict: (jobId) => conflict.reopen(jobId),
  };
}

/**
 * Where a head read of a job's file outcomes should start: a few rows before
 * the settle frontier while it runs (done rows, then the live one, then
 * pending), the last page once everything settled, the oldest retained row while
 * the job's observation has not landed — never before what core still retains. ponytail: settle order ≈ file order; parallel small files
 * can settle a little out of order, which only shifts the view by a row or two.
 */
export function outcomeBase(
  page: Pick<FileOutcomeWindow, "retained_from" | "total">,
  observation: Pick<Observation, "file_outcomes"> | undefined,
  len: number,
): number {
  const outcomes = observation?.file_outcomes;
  if (!outcomes) return page.retained_from;
  const settled = outcomes.succeeded + outcomes.skipped + outcomes.failed;
  const lastPage = Math.max(0, page.total - len);
  return Math.max(page.retained_from, Math.min(Math.max(0, settled - 5), lastPage));
}
