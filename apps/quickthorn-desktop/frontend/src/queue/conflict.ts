/**
 * Hybrid conflict-card focus policy.
 *
 * One focused card at a time. Dismiss ≠ resolve. The panel reopens a dismissed
 * park and badges remaining parked jobs.
 */
import { displayPath } from "../nativePath";
import { createSignal, type Accessor } from "solid-js";

import type { Command, ConflictDecision, JobConflict, JobInfo } from "../generated/api";

export interface ConflictFocus {
  focusedId: Accessor<number | null>;
  /** Feed the latest Jobs query result; may auto-open a newly parked job. */
  observe: (jobs: readonly JobInfo[]) => void;
  dismiss: () => void;
  reopen: (jobId: number) => void;
  clearAfterResolve: (jobId: number) => void;
  canReopen: (jobId: number) => boolean;
}

/** Last path segment of a VFS path (`/out/report` → `report`). */
export function conflictName(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  const at = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return at < 0 ? trimmed : trimmed.slice(at + 1);
}

/** Folder holding a VFS path (`/out/report` → `/out`, `/report` → `/`). */
export function conflictFolder(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  const at = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return at <= 0 ? "/" : trimmed.slice(0, at);
}

/**
 * The card's one collision line (UX-25): the name once and the folder it
 * collides in — the full source and target paths used to be repeated three
 * times across the card.
 */
export function formatConflictBody(collision: JobConflict | null | undefined): string {
  if (!collision) {
    return "Destination already exists.";
  }
  const what = collision.existing_is_dir ? "A folder" : "An item";
  return `${what} named “${conflictName(collision.target)}” already exists in ${displayPath(conflictFolder(collision.target))}.`;
}

/** The read-only question `job` is parked on, if any. */
export function readOnlyOf(job: JobInfo) {
  return job.decisions && "ReadOnly" in job.decisions ? job.decisions.ReadOnly : undefined;
}

/** Whether the card shows a question for `job` — the same rule the card renders by. */
export function conflictQuestionOpen(job: JobInfo | null | undefined): boolean {
  return job?.state === "AwaitingDecision" && (job.parked_on != null || job.parked_failure != null || (job.decisions != null && "ArchivePassword" in job.decisions) || readOnlyOf(job) != null);
}

export function createConflictFocus(): ConflictFocus {
  const [focusedId, setFocusedId] = createSignal<number | null>(null);
  const dismissed = new Set<number>();
  const parkedGeneration = new Map<number, number>();

  function observe(jobs: readonly JobInfo[]): void {
    const parkedIds = new Set<number>();
    const newlyParked: number[] = [];

    for (const job of jobs) {
      if (job.state === "AwaitingDecision") {
        parkedIds.add(job.id);
        // An answer can park on a new question before a poll sees Running.
        if (parkedGeneration.get(job.id) !== job.generation) {
          newlyParked.push(job.id);
          dismissed.delete(job.id);
        }
        parkedGeneration.set(job.id, job.generation);
      } else {
        parkedGeneration.delete(job.id);
      }
    }

    for (const id of [...parkedGeneration.keys()]) {
      if (!jobs.some((j) => j.id === id)) {
        parkedGeneration.delete(id);
        dismissed.delete(id);
      }
    }

    for (const id of [...dismissed]) {
      if (!parkedIds.has(id)) {
        dismissed.delete(id);
      }
    }

    const previousFocus = focusedId();
    const focusLostPark =
      previousFocus != null && !parkedIds.has(previousFocus);
    if (focusLostPark) {
      setFocusedId(null);
    }

    if (focusedId() != null) {
      return;
    }

    // Prefer a job that just entered AwaitingDecision; after the focused
    // card's job leaves park, open another remaining non-dismissed park.
    const pick =
      newlyParked.find((id) => !dismissed.has(id)) ??
      (focusLostPark
        ? [...parkedIds].find((id) => !dismissed.has(id))
        : undefined);
    if (pick != null) {
      setFocusedId(pick);
    }
  }

  return {
    focusedId,
    observe,
    dismiss: () => {
      const id = focusedId();
      if (id != null) {
        dismissed.add(id);
        setFocusedId(null);
      }
    },
    reopen: (jobId: number) => {
      dismissed.delete(jobId);
      setFocusedId(jobId);
    },
    clearAfterResolve: (jobId: number) => {
      dismissed.delete(jobId);
      if (focusedId() === jobId) {
        setFocusedId(null);
      }
    },
    canReopen: (jobId: number) => dismissed.has(jobId) || focusedId() !== jobId,
  };
}

/** Parked jobs not shown in the focused card — panel badge count. */
export function remainingParkedCount(
  jobs: readonly JobInfo[],
  focusedId: number | null,
): number {
  return jobs.filter(
    (j) => j.state === "AwaitingDecision" && j.id !== focusedId,
  ).length;
}

export function resolveConflictCommand(
  jobId: number,
  decision: ConflictDecision,
  applyToAll: boolean,
  expectedGeneration?: number,
): Command {
  return {
    ResolveConflict: {
      job: jobId,
      decision,
      apply_to_all: applyToAll,
      ...(expectedGeneration === undefined ? {} : { expected_generation: expectedGeneration }),
    },
  };
}
