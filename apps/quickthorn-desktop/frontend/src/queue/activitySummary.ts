/**
 * What the activity strip says about a single job.
 *
 * Extracted from `ActivityRow.tsx` so it can be tested: it was private to the
 * component, untested, and two of the three group-02 review findings about the
 * strip lived in it (deferrals `02-3-shortcut-bar` / `02-5-width-and-focus`).
 * The component keeps the rendering; the wording lives here.
 */
import type { JobInfo } from "../generated/api";
import { readOnlyOf } from "./conflict";

/**
 * Every verb `quickthorn-ops` can emit, not the four the strip happened to cover.
 *
 * `crates/quickthorn-ops/src/job.rs` `Job::verb()` is the complete list: copy, move,
 * delete, trash, rename, multi-rename, mkdir, create-file, pack, undo. The map
 * used to hold four of them, and the gap fell on the worst one: `file.trash`
 * is the shortcut bar's single danger-coloured action and the most-travelled
 * destructive path, and it read "Trash 3 files" through the capitalize
 * fallback while the far rarer `file.delete_permanent` read "Deleting".
 */
export const VERB_GERUND: Record<string, string> = {
  copy: "Copying",
  move: "Moving",
  delete: "Deleting",
  trash: "Moving to Trash",
  rename: "Renaming",
  "multi-rename": "Renaming",
  mkdir: "Creating folder",
  "create-file": "Creating file",
  "create-links": "Creating links",
  pack: "Packing",
  undo: "Undoing",
};

/** Icon role per verb; the component maps these onto vendored glyph paths. */
export type VerbIconRole = "copy" | "move" | "trash" | "mkdir" | "rename" | "generic";

export function verbIconRole(verb: string): VerbIconRole {
  switch (verb.trim().toLowerCase()) {
    case "copy":
      return "copy";
    case "move":
      return "move";
    case "trash":
    case "delete":
      return "trash";
    case "mkdir":
      return "mkdir";
    case "rename":
    case "multi-rename":
      return "rename";
    default:
      return "generic";
  }
}

/**
 * The folder a parked job wanted to write into.
 *
 * `JobConflict.target` is documented as "where the job wanted to write" — the
 * *conflicting item's* full path, e.g. `/backup/settings.toml`. Appending it
 * raw produced "Copying 2 files to /backup/settings.toml": a file path
 * presented as a destination folder, which is what the reference draws as
 * "Backup". Reported on the live product by the group-02 reviewer and
 * confirmed against a real held job during visual acceptance.
 *
 * Returns the containing folder's name, or undefined when the path has no
 * parent to name (a bare basename, a root, or nothing at all) — in which case
 * the caller says nothing rather than guessing.
 */
export function destinationFolder(target: string | null | undefined): string | undefined {
  if (!target) return undefined;
  const segments = target.split(/[/\\]+/).filter((segment) => segment.length > 0);
  // The last segment is the conflicting item itself; its parent is the folder.
  if (segments.length < 2) return undefined;
  return segments[segments.length - 2];
}

/**
 * The strip's one-line summary for a single job.
 *
 * `JobInfo` carries `verb` and the four progress counters, and a destination
 * only once the job has *parked on a conflict* (`parked_on.target`). A running
 * copy has `parked_on: null`, so the destination is appended when it exists
 * and left off otherwise rather than invented (deferral `02-4-activity-strip`).
 */
export function operationSummary(job: JobInfo): string {
  const verb = job.verb.trim();
  const lead =
    VERB_GERUND[verb.toLowerCase()] ??
    (verb ? `${verb.charAt(0).toUpperCase()}${verb.slice(1)}` : "Working");
  const items = job.progress.items_total;
  const scope = items > 0 ? ` ${items} ${items === 1 ? "file" : "files"}` : "";
  const folder = destinationFolder(job.parked_on?.target);
  return `${lead}${scope}${folder ? ` to ${folder}` : ""}`;
}

/**
 * The job's real state beside the summary — a paused, parked, recovered or
 * errored job must not read as quiet progress.
 */
export function stateNote(job: JobInfo): string | undefined {
  switch (job.state) {
    case "Running":
      return undefined;
    case "Queued":
      return job.awaiting_resume ? "Recovered — needs resume" : "Queued";
    case "Paused":
      return "Paused";
    case "AwaitingDecision":
      if (readOnlyOf(job)) return "Waiting on a read-only item";
      return job.decisions && "ArchivePassword" in job.decisions ? "Waiting for archive password" : "Waiting on a conflict";
    case "CompletedWithErrors":
      if (job.failure_count === 0) return `Finished · ${job.skipped} skipped`;
      return job.failure_count === 1 ? "Finished with 1 error" : `Finished with ${job.failure_count} errors`;
    case "Failed":
      return "Failed";
    case "Cancelled":
      return "Cancelled";
    case "Completed":
      return "Completed";
  }
}
