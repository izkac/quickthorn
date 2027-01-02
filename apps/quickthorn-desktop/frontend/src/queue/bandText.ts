/**
 * Truthful per-row wording, track shape and current-file/speed/ETA text for
 * the closed activity band — OPERATIONS.md "Controls and states" table.
 *
 * `JobInfo.progress` alone cannot tell a real zero from an unknown total
 * (`bytes_total: 0` means both). `Query::TransferDetail`'s `Observation`
 * (`total: WorkTotal`) can, so every function here takes it as an optional
 * second argument: present once the band has fetched it for the job being
 * shown, absent before that fetch lands or while it is not fetched at all
 * (e.g. a job the band is not currently displaying). Every function
 * degrades honestly when it is absent — no invented percentage, no
 * placeholder filename, no fabricated rate — never a page over every active
 * job to obtain it (`store.ts`'s `transferDetail` is a per-job, bounded
 * fetch, called only for the at-most-two jobs a band mode names).
 */
import { displayPathText } from "../nativePath";
import { readOnlyOf } from "./conflict";
import type { JobInfo, Observation, ProviderRecoveryRef, QueueStateCounts } from "../generated/api";
import type { PhosphorIconName } from "../icons/phosphor";
import { formatBytes } from "../panel/format";

/** The compact band's progress track — OPERATIONS.md: known / not-started / indeterminate. */
export type RowTrack =
  | { kind: "known"; percent: number }
  | { kind: "not-started" }
  | { kind: "indeterminate" };

export interface RowPresentation {
  /** The state text — e.g. "Running", "Paused", "notes.txt already exists". */
  headline: string;
  track: RowTrack;
  /** "640 MB of 1 GB" / "Size unknown" / undefined when there is nothing truthful to say yet. */
  bytesText?: string;
  /** Basename only; undefined means genuinely unknown — never a placeholder. */
  currentFile?: string;
  /** Undefined while paused/blocked or genuinely unavailable — never invented. */
  speedEta?: string;
  /**
   * The provider retry this job is genuinely blocked on (workspace-network-
   * recovery, task 5.3), straight from `Observation.waiting` — undefined
   * whenever the engine is not reporting one (including before Observation
   * has loaded: absent degrades to the ordinary Running text, never an
   * invented wait).
   */
  waiting?: ProviderRecoveryRef;
}

/** The compact band's track label next to the current filename (OPERATIONS.md). */
export const OVERALL_TRACK_LABEL = "Overall";

/**
 * The row's operation glyph (task 8.2 — the mockups draw a distinct icon
 * per row, e.g. a copy-files icon vs. a move arrow). Only these two verbs
 * have a distinct vendored glyph today (ADR-0072's Phosphor set); vendoring
 * a new icon per remaining verb (rename/remove/create) is out of scope for
 * this visual-parity unit, so every other verb shares the generic file
 * glyph rather than inventing a meaning no icon actually carries.
 */
export function operationIcon(verb: string): PhosphorIconName {
  if (verb === "move") return "arrowRight";
  if (verb === "copy") return "copy";
  return "file";
}

/**
 * The band's outside-the-fill percent text (task 8.2 — moving it out of
 * `.activity-row__bar` is the fix for the clipped-digits defect: a narrow
 * fill can no longer clip a percentage that never renders inside it).
 * Undefined for not-started/indeterminate tracks — OPERATIONS.md's empty
 * "Not started" track and clearly-labelled indeterminate track carry their
 * own text; a bare "0%" here would be an invented number, not a fact.
 */
export function percentText(track: RowTrack): string | undefined {
  return track.kind === "known" ? `${track.percent}%` : undefined;
}

function basename(path: string): string {
  const segments = path.split(/[/\\]+/).filter((segment) => segment.length > 0);
  return segments[segments.length - 1] ?? path;
}

/**
 * The provider retry this job is genuinely blocked on, or undefined.
 * `Observation.waiting` is set only while the engine is actually waiting on
 * a recoverable provider attempt (task 3.5) — this helper adds nothing,
 * it just keeps the null-to-undefined narrowing in one place.
 */
export function waitingRef(observation: Observation | undefined): ProviderRecoveryRef | undefined {
  return observation?.waiting ?? undefined;
}

export interface WaitingCopy {
  /** The N13 band/details state text — the mockup's exact words. */
  label: string;
  /** The next-retry hint when the provider publishes a delay, else undefined. */
  hint?: string;
}

/**
 * N13 operation-waiting copy from the provider's own retry observation —
 * the same fact the pane banner (`recoveryPane.ts`'s `retryBannerCopy`)
 * reads, never a UI timer.
 */
export function waitingCopy(ref: ProviderRecoveryRef): WaitingCopy {
  return {
    label: "Waiting for connection",
    hint: ref.next_retry_in_ms != null
      ? `Next retry in ${Math.max(1, Math.ceil(ref.next_retry_in_ms / 1000))} s`
      : undefined,
  };
}

/** "notes.txt already exists" — OPERATIONS.md's Awaiting decision example. */
export function conflictReason(job: JobInfo): string | undefined {
  if (job.parked_failure) return displayPathText(job.parked_failure.reason);
  const readOnly = readOnlyOf(job);
  if (readOnly) return `${basename(readOnly.path)} is read-only`;
  const target = job.parked_on?.target;
  return target ? `${basename(target)} already exists` : undefined;
}

/**
 * `upNext` is true only when the caller has independent evidence this is the
 * next job execution will start — the "many" mode's tier-3 featured fallback
 * (`bandMode`'s/the engine's "next queued job") is the one case the band can
 * assert this truthfully without paging the whole queue; single/two mode
 * never set it.
 */
export function headline(
  job: JobInfo,
  observation: Observation | undefined,
  opts: { upNext?: boolean } = {},
): string {
  switch (job.state) {
    case "Queued":
      if (job.awaiting_resume) return "Interrupted · Resume required";
      return opts.upNext ? "Queued · Up next" : "Queued";
    case "Running":
      if (observation?.phase === "AwaitingApproval" || (job.elevation && !job.elevation.consent)) return "Waiting for administrator approval";
      // A provider-owned reconnect the engine is genuinely blocked on
      // outranks the plain state word (N13; design decision 3) — the job is
      // still Running, "Waiting for connection" is what it is doing.
      if (waitingRef(observation)) return "Waiting for connection";
      if (observation?.phase === "Preparing") return "Preparing files…";
      if (job.verb === "pack" && observation?.phase === "Finalizing") return "Finalizing archive…";
      return "Running";
    case "Paused":
      return "Paused";
    case "AwaitingDecision":
      return conflictReason(job) ?? "Waiting on a decision";
    case "CompletedWithErrors":
      if (job.failure_count === 0) return `Finished · ${job.skipped} skipped`;
      return job.failure_count === 1
        ? "Finished with 1 error"
        : `Finished with ${job.failure_count} errors`;
    case "Failed":
      return "Failed";
    case "Cancelled":
      return "Cancelled";
    case "Completed":
      return "Completed";
  }
}

/** Resolved byte work, distinct from measured transferred bytes. */
export function processedBytes(job: JobInfo): number | undefined {
  if (job.skipped > 0 && job.progress.bytes_skipped == null) return undefined;
  return job.progress.bytes_done + (job.progress.bytes_skipped ?? 0);
}

export function hasJobErrors(job: JobInfo): boolean {
  return job.state === "Failed" || (job.state === "CompletedWithErrors" && job.failure_count > 0);
}

export function track(job: JobInfo, observation?: Observation): RowTrack {
  // Fresh queued work — never a stray leftover percentage.
  if (job.state === "Queued" && !job.awaiting_resume) return { kind: "not-started" };

  if (observation) {
    if (job.verb === "pack" && observation.phase === "Finalizing") return { kind: "indeterminate" };
    if (observation.total === "Unknown") return { kind: "indeterminate" };
    const total = observation.total.Known;
    if (total <= 0) return { kind: "indeterminate" };
    const done = observation.unit === "Bytes" ? processedBytes(job) : job.progress.items_done;
    if (done == null) return job.progress.items_total > 0 ? { kind: "known", percent: Math.min(100, Math.round(job.progress.items_done / job.progress.items_total * 100)) } : { kind: "indeterminate" };
    return { kind: "known", percent: Math.min(100, Math.round((done / total) * 100)) };
  }

  // Observation not loaded yet — best-effort from the bounded JobInfo
  // counters, same honesty rule: no total means indeterminate, not zero.
  if (job.progress.bytes_total > 0 && processedBytes(job) != null) {
    return {
      kind: "known",
      percent: Math.min(100, Math.round((processedBytes(job)! / job.progress.bytes_total) * 100)),
    };
  }
  return { kind: "indeterminate" };
}

export function bytesText(job: JobInfo, observation?: Observation): string | undefined {
  if (observation?.total === "Unknown") return "Size unknown";
  if (observation?.unit === "Items") return `${job.progress.items_done} of ${job.progress.items_total} items`;
  const total = observation?.total.Known ?? job.progress.bytes_total;
  const done = processedBytes(job);
  if (done == null) return `${job.progress.items_done} of ${job.progress.items_total} items · ${job.skipped} skipped`;
  if (total <= 0 && !observation) return undefined;
  const text = `${formatBytes(done)} of ${formatBytes(total)}`;
  return job.skipped > 0 ? `${text} processed · ${formatBytes(job.progress.bytes_skipped ?? 0)} skipped` : text;
}

/**
 * The current filename, or undefined — deliberately never a placeholder.
 *
 * Finding F127: a file under 1 MiB never emits a byte-progress callback, and
 * starting an item sets the current file without emitting an event, so a
 * `JobUpdated`-triggered re-query legitimately answers with no current item
 * most of the time. Returning undefined (never "Reading…" or a stale name)
 * is what lets the caller degrade honestly instead of inventing activity.
 */
export function currentFileName(observation?: Observation): string | undefined {
  const path = observation?.current_item?.path;
  return path ? basename(path) : undefined;
}

function formatEta(ms: number): string {
  const totalSeconds = Math.round(ms / 1000);
  if (totalSeconds < 60) return `About ${totalSeconds}s left`;
  const totalMinutes = Math.round(totalSeconds / 60);
  if (totalMinutes < 60) return `About ${totalMinutes}m left`;
  const hours = Math.round(totalMinutes / 60);
  return `About ${hours}h left`;
}

/** Undefined while paused, blocked (AwaitingDecision) or waiting on a reconnect, or genuinely not yet known — never invented. */
export function speedEtaText(job: JobInfo, observation?: Observation): string | undefined {
  if (job.verb === "pack" && observation?.phase === "Finalizing") return undefined;
  if (job.state === "Paused" || job.state === "AwaitingDecision") return undefined;
  // Bytes stay frozen at their last authoritative counters while the engine
  // waits on a provider retry; a rate/ETA measured before the interruption
  // would read as live progress, so the wait shows neither (design
  // decision 3: "bytes/rate/ETA do not progress during wait").
  if (waitingRef(observation)) return undefined;
  if (!observation) return undefined;
  const { rate_bytes_per_sec, rate_files_per_sec, eta_ms } = observation.timing;
  const parts: string[] = [];
  if (rate_bytes_per_sec != null) parts.push(`${formatBytes(rate_bytes_per_sec)}/s`);
  if (rate_files_per_sec != null) parts.push(`${rate_files_per_sec} files/s`);
  if (eta_ms != null) parts.push(formatEta(eta_ms));
  if (parts.length > 0) return parts.join(" · ");
  // Rate and ETA are measured in bytes; an item-counted job never gets one.
  return job.state === "Running" && observation.unit === "Bytes" ? "Calculating…" : undefined;
}

/**
 * The "two"/"many" band header — OPERATIONS.md: "Shared header says
 * '1 running · 1 queued', for example." Only non-zero groups appear, in a
 * fixed order, so the header never claims a group that is not there.
 */
export function stateCountsSummary(counts: QueueStateCounts): string {
  const parts: string[] = [];
  if (counts.running > 0) parts.push(`${counts.running} running`);
  if (counts.queued > 0) parts.push(`${counts.queued} queued`);
  if (counts.paused > 0) parts.push(`${counts.paused} paused`);
  if (counts.awaiting_decision > 0) parts.push(`${counts.awaiting_decision} awaiting decision`);
  return parts.join(" · ");
}

export function rowPresentation(
  job: JobInfo,
  observation: Observation | undefined,
  opts: { upNext?: boolean } = {},
): RowPresentation {
  return {
    headline: headline(job, observation, opts),
    track: track(job, observation),
    bytesText: bytesText(job, observation),
    currentFile: currentFileName(observation),
    speedEta: speedEtaText(job, observation),
    waiting: waitingRef(observation),
  };
}
