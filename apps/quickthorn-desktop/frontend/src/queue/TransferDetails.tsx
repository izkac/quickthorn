import { ElevationOffer, outcomeText } from "./ElevationOffer";
/**
 * Job-addressed transfer details dialog — OPERATIONS.md "Transfer details
 * dialog". Native `<dialog>` via the shared shell overlay, not a second
 * system. Close/Escape leave the job running.
 *
 * Runtime caller: `main.tsx` mounts this while `queue.detailsJobId` is set.
 * Details from `ActivityRow` and `JobPanel` call `queue.openDetails`.
 */
import { displayPath, displayPathText } from "../nativePath";
import { For, Index, Show, createEffect, createMemo, createSignal, on, onMount } from "solid-js";

import type { FailureDecision, ReadOnlyDecision, FileOutcomeWindow, JobInfo, Observation, ProviderRecoveryRef } from "../generated/api";
import { PHOSPHOR_VIEWBOX, phosphorPaths } from "../icons/phosphor";
import { closeShellDialog } from "../overlays/dialog";
import { Glyph } from "../overlays/Glyph";
import { SpeedHistory } from "./SpeedHistory";
import { retryControl } from "./historyActions";
import { operationIcon, waitingRef } from "./bandText";
import { ArchiveTestResult } from "../keys/ArchiveTestResultDialog";
import { archiveTestReport } from "../keys/archiveTestResults";
import { CollisionComparison } from "./CollisionComparison";
import { FailureQuestion } from "./FailureQuestion";
import { ReadOnlyQuestion } from "./ReadOnlyQuestion";
import { parseSpeedLimit, speedLimitInputText, speedLimitText } from "../transferOptions";
import { transferFacts } from "./transferFacts";
import { controlsFor, type JobAction } from "./controls";
import { JOB_ERRORS_WINDOW, jobActionBusy, type IssuePage, type PendingAction, type QueueDispatchFn } from "./store";
import {
  FILE_OUTCOME_PAGE_SIZE,
  fileOutcomeIcon,
  fileOutcomeIconTone,
  fileOutcomeName,
  fileOutcomeState,
  fileOutcomeTransferred,
  fileOutcomesEmptyNote,
  filesTabLabel,
  hasMoreFileOutcomes,
  issuesTabLabel,
  retainedRangeText,
} from "./fileOutcomes";
import {
  OVERALL_PROGRESS_LABEL,
  copyDisplayedPath,
  detailsPresentation,
  type DetailsTrack,
} from "./transferDetails";

export interface TransferDetailsProps {
  job: JobInfo;
  observation: Observation | undefined;
  pending?: PendingAction;
  fileOutcomes?: FileOutcomeWindow;
  /** Absolute file index of `fileOutcomes.rows[0]`. */
  fileOutcomesOffset?: number;
  jobErrors?: IssuePage;
  onClose: () => void;
  onReveal?: (id: number, which: "source" | "destination") => Promise<void>;
  onRetry?: (id: number) => Promise<void>;
  onSetSpeedLimit?: (job: number, limit: number | null) => Promise<void>;
  onAction: (job: JobInfo, action: JobAction) => void;
  onElevate?: QueueDispatchFn;
  onResolveFailure?: (decision: FailureDecision, observed: JobInfo) => Promise<void>;
  onResolveReadOnly?: (decision: ReadOnlyDecision, applyToAll: boolean, observed: JobInfo) => Promise<void>;
  onCancelReadOnly?: (observed: JobInfo) => Promise<void>;
  onLoadFileOutcomes: (jobId: number, offset: number, len: number) => void;
  onNeedJobErrors: (jobId: number, offset?: number) => void;
  onAcknowledgeIssues: (jobId: number, version: number) => void;
  /**
   * Resolve the addressed Stop-retrying run for a live waiting ref
   * (workspace-network-recovery, task 5.3), or undefined when the shell
   * cannot address that attempt — then no control is offered rather than a
   * dead button. The run resolves to the shared-scope disclosure text
   * (`recoveryStopCopy`): this is attempt-addressed (`StopRecoveryAttempt`),
   * never the footer's per-job Cancel (`CancelJob`), and deliberately not
   * part of `controls.ts`'s per-job `JobAction` gating.
   */
  stopRetryFor?: (ref: ProviderRecoveryRef) => (() => Promise<string>) | undefined;
}

function trackPercent(track: DetailsTrack): number {
  return track.kind === "known" ? (track.percent ?? 0) : 0;
}

function trackValueText(track: DetailsTrack): string {
  if (track.kind === "indeterminate") return "Indeterminate";
  if (track.kind === "omitted") return "Unavailable";
  return `${trackPercent(track)}%`;
}

function RouteRow(props: { label: string; path: string; open?: () => void }) {
  const shown = () => displayPath(props.path);
  return (
    <div class="transfer-details__route-row">
      <span class="transfer-details__route-label">{props.label}</span>
      <Show when={props.open} fallback={<span class="transfer-details__route-path" title={shown()}>{shown()}</span>}>
        <button type="button" class="transfer-details__route-path" title={`Show in pane · ${shown()}`}
          onClick={() => props.open?.()}>{shown()}</button>
      </Show>
      <button
        type="button"
        class="transfer-details__copy"
        aria-label={`Copy path ${shown()}`}
        onClick={() => void copyDisplayedPath(shown())}
      >
        <Glyph name="copy" class="transfer-details__copy-icon" />
        Copy path
      </button>
    </div>
  );
}

export function TransferDetails(props: TransferDetailsProps) {
  let dialogRef: HTMLDialogElement | undefined;
  const [editing, setEditing] = createSignal(false);
  const [expanded, setExpanded] = createSignal(false);
  const [actionError, setActionError] = createSignal<string>();
  const [acting, setActing] = createSignal(false);
  async function perform(action: (id: number) => Promise<void>) {
    if (acting()) return;
    const id = props.job.id;
    setActing(true);
    setActionError(undefined);
    try {
      await action(id);
      if (id === props.job.id) requestClose();
    } catch (reason) {
      if (id === props.job.id) setActionError(displayPathText(reason instanceof Error ? reason.message : String(reason)));
    } finally { setActing(false); }
  }
  function reveal(which: "source" | "destination") {
    const open = props.onReveal;
    if (!open || (!isTerminal() && !["copy", "move"].includes(props.job.verb))) return;
    return () => void perform(id => open(id, which));
  }
  const [limitInput, setLimitInput] = createSignal<string>();
  const [limitError, setLimitError] = createSignal<string>();
  const [limitBusy, setLimitBusy] = createSignal(false);
  // The last observation's limits outlive the job's terminal transition, so a
  // request in flight when the job ends still shows its outcome against them.
  // Both are per job: switching Details to another job starts clean.
  const limitSnapshot = createMemo<{ job: number; observation?: Observation }>(previous => ({
    job: props.job.id,
    observation: props.observation ?? (previous?.job === props.job.id ? previous.observation : undefined),
  }));
  const limitObservation = () => limitSnapshot().observation;
  const [limitRequested, setLimitRequested] = createSignal(false);
  const jobId = createMemo(() => props.job.id);
  createEffect(on(jobId, () => {
    setEditing(false);
    setExpanded(false);
    setActionError(undefined);
    setTab("files");
    setLimitRequested(false);
    setLimitError(undefined);
    setLimitInput(undefined);
  }, { defer: true }));
  const canSetLimit = () => props.onSetSpeedLimit && props.observation &&
    (props.job.verb === "copy" || props.job.verb === "move") &&
    ["Queued", "Running", "Paused", "AwaitingDecision"].includes(props.job.state);
  const showLimit = () => canSetLimit() || (limitRequested() && limitObservation() != null);
  async function setLimit() {
    if (limitBusy() || !canSetLimit()) return;
    const parsed = parseSpeedLimit(limitInput() ?? String(props.observation?.job_speed_limit ?? "off"));
    if ("error" in parsed) { setLimitError(parsed.error); return; }
    setLimitRequested(true);
    setLimitBusy(true);
    setLimitError(undefined);
    try {
      await props.onSetSpeedLimit?.(props.job.id, parsed.value);
      setLimitInput(undefined);
    } catch (reason) {
      setLimitError(reason instanceof Error ? reason.message : String(reason));
    } finally { setLimitBusy(false); }
  }
  const [tab, setTab] = createSignal<"files" | "issues">("files");
  const [stopBusy, setStopBusy] = createSignal(false);
  const [stopOutcome, setStopOutcome] = createSignal<{ attempt: number; text: string } | null>(null);
  const [stopError, setStopError] = createSignal<string | null>(null);
  const isTerminal = () =>
    props.job.state === "Completed" ||
    props.job.state === "CompletedWithErrors" ||
    props.job.state === "Cancelled" ||
    props.job.state === "Failed";
  const presented = createMemo(() => detailsPresentation(props.job, props.observation));
  const compactFile = () => ["Files processed", "Items processed"].includes(presented().currentFile.label);
  const retry = () => retryControl(props.job);
  const showOutcomeCounts = () =>
    Boolean(presented().outcomeCounts) &&
    !(isTerminal() && !props.observation?.file_outcomes.split_known);
  const emptyFilesNote = () => fileOutcomesEmptyNote(props.fileOutcomes);
  const actions = () => controlsFor(props.job);
  const middleAction = (): JobAction | undefined =>
    actions().find(
      (action) =>
        action === "pause" ||
        action === "resume" ||
        action === "resumeRecovered" ||
        action === "reopenConflict",
    );
  const currentPath = () => props.observation?.current_item?.path;
  /** The current file's own percentage. A file at 55% may belong to an
   * operation at 64%; this never reads the overall track. */
  const currentFilePercentText = (): string | undefined => {
    const file = presented().currentFile;
    return file.kind === "known" ? `${file.percent}%` : undefined;
  };
  const filesTotal = () =>
    props.fileOutcomes?.total ??
    (props.observation
      ? props.observation.file_outcomes.succeeded +
        props.observation.file_outcomes.skipped +
        props.observation.file_outcomes.failed +
        props.observation.file_outcomes.pending
      : 0);
  const issueOffset = () => props.jobErrors?.offset ?? 0;
  const issuesTotal = () => props.jobErrors?.total ?? props.job.failure_count;

  onMount(() => {
    dialogRef?.showModal();
  });

  createEffect(() => {
    if (!expanded() || tab() !== "files") return;
    if (props.fileOutcomes !== undefined) return;
    props.onLoadFileOutcomes(props.job.id, 0, FILE_OUTCOME_PAGE_SIZE);
  });

  createEffect(() => {
    if (!expanded() || tab() !== "issues") return;
    const errors = props.jobErrors;
    if (!errors) {
      props.onNeedJobErrors(props.job.id);
      return;
    }
    props.onAcknowledgeIssues(props.job.id, errors.total);
  });

  function requestClose() {
    closeShellDialog(dialogRef);
  }

  /** The addressed Stop run for the current waiting ref, when the shell can address it. */
  const stopRetryRun = () => {
    const ref = waitingRef(props.observation);
    return ref != null && props.stopRetryFor != null ? props.stopRetryFor(ref) : undefined;
  };

  /**
   * A stored Stop outcome stays readable only while it still describes this
   * attempt: a newer attempt id on the same job makes it a lie (the same
   * rule `recoveryPane.ts`'s `visibleStopOutcome` applies pane-side).
   */
  const visibleStopOutcome = () => {
    const outcome = stopOutcome();
    if (outcome == null) return null;
    const ref = waitingRef(props.observation);
    if (ref != null && ref.attempt_id !== outcome.attempt) return null;
    return outcome.text;
  };

  async function runStopRetrying(run: () => Promise<string>): Promise<void> {
    const ref = waitingRef(props.observation);
    if (ref == null || stopBusy()) return;
    setStopBusy(true);
    setStopError(null);
    try {
      const text = await run();
      setStopOutcome({ attempt: ref.attempt_id, text });
    } catch (err) {
      setStopError(err instanceof Error ? err.message : String(err));
    } finally {
      setStopBusy(false);
    }
  }

  function onDialogClose() {
    props.onClose();
    queueMicrotask(() => {
      if (typeof document === "undefined") return;
      const active = document.activeElement;
      if (active instanceof HTMLElement && active !== document.body && document.body.contains(active)) {
        return;
      }
      document.querySelector<HTMLElement>('[aria-controls="job-panel"]')?.focus();
    });
  }

  return (
    <dialog
      ref={dialogRef}
      class="shell-overlay transfer-details"
      aria-labelledby="transfer-details-title"
      onClose={onDialogClose}
    >
      <header class="transfer-details__header">
        <svg class="transfer-details__file-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
          <path d={phosphorPaths[operationIcon(props.job.verb)]} />
        </svg>
        <div class="transfer-details__heading">
          <h2 id="transfer-details-title" class="transfer-details__title">
            {presented().title}
          </h2>
          <span class="transfer-details__state" aria-live="polite">
            {presented().stateLabel}
          </span>
        </div>
        <button
          type="button"
          class="transfer-details__icon-btn"
          aria-label="Close"
          onClick={() => requestClose()}
        >
          <Glyph name="close" class="transfer-details__icon" />
        </button>
      </header>

      <div class="transfer-details__body">
        <Show when={isTerminal() && archiveTestReport(props.observation)}>
          {(report) => <ArchiveTestResult report={report()}
            completed={props.job.state === "Completed" || props.job.state === "CompletedWithErrors"} />}
        </Show>
        <Show when={props.job.elevation}>{audit =>
          <section aria-label="Administrator retry">
            <p>{audit().consent ? outcomeText(audit().consent) : "Waiting for administrator approval"}</p>
            <For each={audit().outcomes}>{(outcome, i) => <p>Item {(audit().items[i()] ?? i()) + 1} · {outcomeText(outcome)}</p>}</For>
          </section>
        }</Show>
        <FailureQuestion onElevate={props.onElevate} job={props.job} onResolve={props.onResolveFailure} />
        <ReadOnlyQuestion job={props.job} onResolve={props.onResolveReadOnly} onCancel={props.onCancelReadOnly} />
        <Show when={props.job.parked_on}>{(facts) => <CollisionComparison collision={facts()} />}</Show>
        <Show when={actionError() || props.pending?.error}>
          {error => <div class="transfer-details__error" role="alert">{error()}</div>}
        </Show>
        <Show when={issuesTotal() > 0}>
          <div class="transfer-details__attention">
            <strong>{issuesTotal().toLocaleString("en-GB")} {issuesTotal() === 1 ? "issue" : "issues"}</strong>
            <button type="button" class="shell-overlay__btn" data-action="review-issues" onClick={() => {
              setExpanded(true);
              setTab("issues");
              dialogRef?.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
            }}>Review issues</button>
            <Show when={props.onRetry && retry().kind === "available"}>
              <button type="button" class="shell-overlay__btn" disabled={acting()}
                onClick={() => props.onRetry && void perform(props.onRetry)}>Retry failed files</button>
            </Show>
          </div>
        </Show>
        <Show when={presented().from || presented().to}>
          <section class="transfer-details__route" aria-label="Route">
            <Show when={presented().from}>
              {(leg) => <RouteRow label="From" path={leg().path} open={reveal("source")} />}
            </Show>
            <Show when={presented().to}>
              {(leg) => <RouteRow label="To" path={leg().path} open={reveal("destination")} />}
            </Show>
          </section>
        </Show>

        {/* N13 for one job (task 5.3): the provider retry this operation is
            genuinely blocked on. The section stays mounted while its Stop
            outcome is readable so the dialog's footer — Cancel included —
            does not jump the moment the wait ends. Stop retrying is
            attempt-addressed and discloses its shared scope; the footer's
            Cancel stays the per-job action. */}
        <Show when={presented().waiting != null || visibleStopOutcome() != null}>
          <section class="transfer-details__waiting" aria-label="Connection recovery">
            <Show when={presented().waiting}>
              {(waiting) => (
                <div class="transfer-details__waiting-line">
                  <svg
                    class="transfer-details__waiting-icon"
                    viewBox={PHOSPHOR_VIEWBOX}
                    fill="currentColor"
                    aria-hidden="true"
                  >
                    <path d={phosphorPaths.warning} />
                  </svg>
                  <span class="transfer-details__waiting-label">{waiting().label}</span>
                  <Show when={waiting().hint}>
                    {(hint) => <span class="transfer-details__waiting-hint">{hint()}</span>}
                  </Show>
                  <Show when={stopRetryRun()}>
                    {(run) => (
                      <button
                        type="button"
                        class="shell-overlay__btn"
                        data-action="stop-retrying"
                        disabled={stopBusy()}
                        aria-busy={stopBusy()}
                        onClick={() => void runStopRetrying(run())}
                      >
                        Stop retrying
                      </button>
                    )}
                  </Show>
                </div>
              )}
            </Show>
            <Show when={visibleStopOutcome()}>
              {(text) => (
                <p class="transfer-details__waiting-outcome" role="status">
                  {text()}
                </p>
              )}
            </Show>
            <Show when={stopError()}>
              {(text) => (
                <p class="transfer-details__error" role="alert">
                  {text()}
                </p>
              )}
            </Show>
          </section>
        </Show>

        <section class="transfer-details__block" aria-label={OVERALL_PROGRESS_LABEL}>
          <div class="transfer-details__block-head">
            <Show when={presented().overall.kind === "known"} fallback={<strong>{OVERALL_PROGRESS_LABEL}</strong>}>
              <strong class="transfer-details__overall-percent">{presented().overall.percent}%</strong>
            </Show>
            <span>{presented().overall.bytesText}</span>
            <Show when={!isTerminal() && presented().remaining}>
              {time => <strong class="transfer-details__eta">{time()}{time().startsWith("About") ? " left" : ""}</strong>}
            </Show>
          </div>
          <span
            class="transfer-details__track"
            classList={{ "transfer-details__track--indeterminate": presented().overall.kind === "indeterminate" }}
            role="progressbar"
            aria-label={OVERALL_PROGRESS_LABEL}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={presented().overall.kind === "known" ? trackPercent(presented().overall) : undefined}
            aria-valuetext={trackValueText(presented().overall)}
          >
            <Show when={presented().overall.kind === "indeterminate"}>
              <span class="transfer-details__bar transfer-details__bar--indeterminate" />
            </Show>
            <Show when={presented().overall.kind === "known"}>
              <span class="transfer-details__bar" style={{ width: `${trackPercent(presented().overall)}%` }} />
            </Show>
          </span>
          <div class="transfer-details__stats">
            <Show when={showOutcomeCounts() && presented().outcomeCounts !== "Unavailable"}>
              <span>{presented().outcomeCounts}</span>
            </Show>
            <Show when={!isTerminal() && presented().speed}><span>{presented().speed}</span></Show>
            <Show when={presented().elapsed && presented().elapsed !== "Unavailable"}>
              <span>{presented().elapsed} elapsed</span>
            </Show>
          </div>
          <Show when={props.observation?.unit === "Bytes" && (!isTerminal() || props.observation?.timing.rate_bytes_per_sec != null)}>
            <SpeedHistory job={props.job.id} observation={props.observation} running={props.job.state === "Running"} />
          </Show>
        </section>

        <Show when={!isTerminal() && presented().currentFile.kind !== "omitted"}>
          <section class="transfer-details__block" aria-label={presented().currentFile.label}>
            <div class="transfer-details__current-line">
              <span class="transfer-details__route-label">{compactFile() ? "Current" : presented().currentFile.label}</span>
              <Show when={presented().currentFile.phaseNote}>
                {(note) => <p class="transfer-details__current-name">{note()}</p>}
              </Show>
              <Show when={presented().currentFile.name}>
                {(name) => <p class="transfer-details__current-name" title={name()}>{name()}</p>}
              </Show>
              <Show when={!compactFile() && currentFilePercentText()}>
                {(text) => <span class="transfer-details__percent">{text()}</span>}
              </Show>
            </div>
            <Show when={!compactFile()}>
              <span
                class="transfer-details__track"
                classList={{ "transfer-details__track--indeterminate": presented().currentFile.kind === "indeterminate" }}
                role="progressbar"
                aria-label={presented().currentFile.label}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={presented().currentFile.kind === "known" ? trackPercent(presented().currentFile) : undefined}
                aria-valuetext={trackValueText(presented().currentFile)}
              >
                <Show when={presented().currentFile.kind === "indeterminate"}>
                  <span class="transfer-details__bar transfer-details__bar--indeterminate" />
                </Show>
                <Show when={presented().currentFile.kind === "known"}>
                  <span class="transfer-details__bar" style={{ width: `${trackPercent(presented().currentFile)}%` }} />
                </Show>
              </span>
              <p class="transfer-details__meta">
                <Show when={presented().currentFile.bytesText}>{(text) => <>{text()}</>}</Show>
              </p>
            </Show>
          </section>
        </Show>

        <Show when={transferFacts(props.job, props.observation).length > 0 || showLimit()}>
          <section class="transfer-details__block transfer-details__options" aria-label="Transfer options">
            <For each={transferFacts(props.job, props.observation)}>{fact => <p>{fact}</p>}</For>
            <Show when={showLimit()}>
              <div class="transfer-details__limit">
                <span>Speed limit</span>
                <strong>{speedLimitText(limitObservation()?.effective_speed_limit)}</strong>
                <Show when={limitObservation()?.waiting_for_speed_limit}>Waiting for speed limit</Show>
                <button type="button" class="shell-overlay__btn" data-action="edit-limit" aria-expanded={editing()} disabled={limitBusy()}
                  onClick={() => { setEditing(!editing()); setLimitInput(undefined); setLimitError(undefined); }}>
                  {editing() ? "Done" : "Change…"}
                </button>
              </div>
              <Show when={editing()}>
                <div class="transfer-details__limit-editor">
                <p>Job speed limit · {speedLimitText(limitObservation()?.job_speed_limit)}</p>
                <p>Global speed limit · {speedLimitText(limitObservation()?.global_speed_limit)}</p>
                <label class="name-prompt__field">Change job speed limit
                  <input class="name-prompt__input" value={limitInput() ?? (speedLimitInputText(limitObservation()?.job_speed_limit) || "off")}
                    disabled={limitBusy() || !canSetLimit()} aria-invalid={!!limitError()} aria-describedby="job-speed-limit-status"
                    onInput={event => { setLimitInput(event.currentTarget.value); setLimitError(undefined); }}
                    onKeyDown={event => {
                      if (event.key === "Enter") { event.preventDefault(); event.stopPropagation(); void setLimit(); }
                    }} />
                </label>
                <button type="button" class="shell-overlay__btn" disabled={limitBusy() || !canSetLimit()} onClick={() => void setLimit()}>Apply speed limit</button>
                <small>Enter a rate such as 512K or 20M, or type off for no job limit.</small>
                <p id="job-speed-limit-status" role="status" class="shell-overlay__error">{limitError()}</p>
                </div>
              </Show>
            </Show>
          </section>
        </Show>
        <button type="button" class="transfer-details__disclosure" aria-expanded={expanded()}
          onClick={() => setExpanded(!expanded())}>
          {expanded() ? "Hide files and issues" : "Show files and issues"}
        </button>
        <Show when={expanded()}>
          <section class="transfer-details__tabs-block">
            <div class="transfer-details__tabs" role="tablist" aria-label="Files and issues">
              <button
                type="button"
                role="tab"
                class="transfer-details__tab"
                classList={{ "transfer-details__tab--active": tab() === "files" }}
                aria-selected={tab() === "files"}
                aria-label={filesTabLabel(filesTotal())}
                onClick={() => setTab("files")}
              >
                Files
                <span class="transfer-details__tab-count">{filesTotal().toLocaleString("en-GB")}</span>
              </button>
              <button
                type="button"
                role="tab"
                class="transfer-details__tab"
                classList={{ "transfer-details__tab--active": tab() === "issues" }}
                aria-selected={tab() === "issues"}
                aria-label={issuesTabLabel(issuesTotal())}
                onClick={() => setTab("issues")}
              >
                Issues
                <span class="transfer-details__tab-count">{issuesTotal()}</span>
              </button>
            </div>

            <Show when={tab() === "files"}>
              <div class="transfer-details__files" role="tabpanel">
                {/* Always mounted while active: toggling it between files moved the table. */}
                <Show when={!isTerminal()}>
                  <p class="transfer-details__current-summary">
                    {presented().currentFile.phaseNote ?? presented().currentFile.name ?? " "}
                    <Show when={presented().currentFile.bytesText}>
                      {(text) => <> · {text()}</>}
                    </Show>
                  </p>
                </Show>
                <Show
                  when={emptyFilesNote()}
                  fallback={
                    <>
                      <div class="transfer-details__files-list">
                        <table class="transfer-details__table">
                          <thead>
                            <tr>
                              <th>File</th>
                              <th>Status</th>
                              <th>Transferred</th>
                            </tr>
                          </thead>
                          <tbody>
                            {/* `<Index>`, not `<For>` (task 9.4). `<For>` keys by item
                                REFERENCE, and every authoritative refresh delivers a
                                fresh `FileOutcomeWindow` whose rows are new objects —
                                so every `<tr>` was destroyed and rebuilt several times
                                a second, and the in-progress row's spin animation
                                restarted from zero each time (the "twitching" icon the
                                user reported). A row's identity in this table IS its
                                position: it is a bounded window over a retained range,
                                whose entries stay in place while their status and
                                transferred bytes legitimately change as the copy
                                advances. `<Index>` keys by position and updates the
                                cells in place, which is what that shape wants. The
                                spinner's `prefers-reduced-motion` rule is unaffected —
                                it applies to the class, which resolves the same way. */}
                            <Index each={props.fileOutcomes?.rows ?? []}>
                              {(row) => (
                                <tr>
                                  <td>{fileOutcomeName(row())}</td>
                                  <td>
                                    <svg
                                      class={`transfer-details__table-icon transfer-details__table-icon--${fileOutcomeIconTone(row(), { currentPath: currentPath() })}`}
                                      viewBox={PHOSPHOR_VIEWBOX}
                                      fill="currentColor"
                                      aria-hidden="true"
                                    >
                                      <path d={phosphorPaths[fileOutcomeIcon(row(), { currentPath: currentPath() })]} />
                                    </svg>
                                    {fileOutcomeState(row(), { verb: props.job.verb, currentPath: currentPath() })}
                                  </td>
                                  <td>{fileOutcomeTransferred(row(), props.observation?.current_item ?? undefined)}</td>
                                </tr>
                              )}
                            </Index>
                          </tbody>
                        </table>
                      </div>
                      <Show when={props.fileOutcomes}>
                        {(page) => (
                          <div class="transfer-details__paging">
                            <span>
                              {retainedRangeText(page(), props.fileOutcomesOffset)}
                              <Show when={page().retained_from > 0 && page().retained_from < page().total}>
                                {" · "}oldest {page().retained_from.toLocaleString()} not kept
                              </Show>
                            </span>
                            <Show when={hasMoreFileOutcomes(page(), props.fileOutcomesOffset)}>
                              <button
                                type="button"
                                class="shell-overlay__btn"
                                onClick={() =>
                                  props.onLoadFileOutcomes(props.job.id, page().rows.length, FILE_OUTCOME_PAGE_SIZE)
                                }
                              >
                                Load more
                              </button>
                            </Show>
                          </div>
                        )}
                      </Show>
                    </>
                  }
                >
                  {(note) => <p class="transfer-details__files-empty">{note()}</p>}
                </Show>
              </div>
            </Show>

            <Show when={tab() === "issues"}>
              <div class="transfer-details__issues" role="tabpanel">
                <Show when={isTerminal() && issuesTotal() > 1 && props.jobErrors?.errors.some(row => row.elevation?.eligibility === "Eligible")}>
                  <ElevationOffer job={props.job} all dispatch={props.onElevate} issues={props.jobErrors?.errors} />
                </Show>
                <Show when={issuesTotal() > JOB_ERRORS_WINDOW}>
                  <nav aria-label="Issue pages">
                    <button type="button" aria-label="Previous issues" disabled={!issueOffset()}
                      onClick={() => props.onNeedJobErrors(props.job.id, Math.max(0, issueOffset()-JOB_ERRORS_WINDOW))}>Previous</button>
                    <span>{issueOffset()+1}–{issueOffset()+(props.jobErrors?.errors.length ?? 0)} of {issuesTotal()}</span>
                    <button type="button" aria-label="Next issues"
                      disabled={(props.jobErrors?.errors.length ?? 0) < JOB_ERRORS_WINDOW || issueOffset()+JOB_ERRORS_WINDOW >= issuesTotal()}
                      onClick={() => props.onNeedJobErrors(props.job.id, issueOffset()+JOB_ERRORS_WINDOW)}>Next</button>
                  </nav>
                </Show>
                <ul class="transfer-details__issue-list" aria-label="Job errors">
                  <For each={props.jobErrors?.errors ?? []}>
                    {(err, i) => (
                      <li>
                        {displayPath(err.path)}: {displayPathText(err.reason)}{err.kind ? ` (${err.kind})` : ""}
                        <ElevationOffer job={props.job} item={issueOffset() + i()} facts={err.elevation} dispatch={props.onElevate} />
                      </li>
                    )}
                  </For>
                </ul>
              </div>
            </Show>
          </section>
        </Show>
      </div>

      <footer class="transfer-details__footer">
        <Show when={props.job.state === "Running"} fallback={<span />}>
          <p class="transfer-details__helper">
            <Glyph name="info" class="transfer-details__helper-icon" />
            {props.job.verb === "copy"
              ? "Closing this window keeps the copy running."
              : "Closing this window keeps the operation running."}
          </p>
        </Show>
        <div class="transfer-details__footer-actions">
          <Show when={actions().includes("cancel")}>
            <button
              type="button"
              class="shell-overlay__btn shell-overlay__btn--danger"
              data-action="cancel"
              aria-label="Cancel operation"
              aria-busy={props.pending?.action === "cancel" && !props.pending?.error}
              aria-disabled={jobActionBusy(props.pending)}
              onClick={() => props.onAction(props.job, "cancel")}
            >
              <Show when={props.pending?.action === "cancel" && !props.pending?.error}>
                <span class="action-spinner" aria-hidden="true" />
              </Show>
              Cancel operation
            </button>
          </Show>
          <Show when={middleAction()}>
            {(action) => (
              <button
                type="button"
                class="shell-overlay__btn"
                data-action={action()}
                aria-label={action() === "pause" ? "Pause" : action() === "reopenConflict" ? "Review" : "Resume"}
                aria-busy={props.pending?.action === action() && !props.pending?.error}
                aria-disabled={jobActionBusy(props.pending)}
                onClick={() => props.onAction(props.job, action())}
              >
                <Show
                  when={props.pending?.action === action() && !props.pending?.error}
                  fallback={
                    <Show when={action() === "pause"}>
                      <Glyph name="pause" class="transfer-details__icon" />
                    </Show>
                  }
                >
                  <span class="action-spinner" aria-hidden="true" />
                </Show>
                {action() === "pause" ? "Pause" : action() === "reopenConflict" ? "Review" : "Resume"}
              </button>
            )}
          </Show>
          <button type="button" class="shell-overlay__btn shell-overlay__btn--primary" onClick={() => requestClose()}>{isTerminal() ? "Close" : "Hide"} <kbd>Esc</kbd></button>
        </div>
      </footer>
    </dialog>
  );
}
