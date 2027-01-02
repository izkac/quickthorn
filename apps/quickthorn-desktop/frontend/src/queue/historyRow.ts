/**
 * Presentation for one History row (queue-ui spec "History rows show what
 * happened and offer direct actions"; `design/history-tab/a-strip.html`).
 *
 * Everything comes from `JobInfo` itself — its operation `kind`, the first
 * `source` with its count, the `destination`, counters and `finish_time` —
 * so a History row needs no per-row `TransferDetail` fetch: a page of fifty
 * finished jobs renders from the one `QueueWindow` reply that listed them.
 *
 * - `title` is a past-tense sentence ("Copied 214 items", "Renamed a to b").
 *   It names the item when the job touched exactly one, and counts otherwise.
 * - `status` says what happened: failures beside what succeeded, "Completed"
 *   (with skips when there were any), "Cancelled at N%", or "Failed".
 * - `source`/`destination` are display paths with the full path beside them
 *   for a tooltip. When the title already names the item, the route shows the
 *   folder it is in; a many-source job shows its first source's folder.
 * - `finishTime` renders `JobInfo.finish_time` as a local time. A job with no
 *   finish time (recovered from a journal that predates the field) shows a
 *   dash: its row is listed under "Time unknown" (`historyGroups.ts`), and a
 *   guessed time would be a lie.
 */
import type { JobInfo, OpKind } from "../generated/api";
import type { PhosphorIconName } from "../icons/phosphor";
import { displayPath } from "../nativePath";
import { transferFacts } from "./transferFacts";
import { formatTime } from "../dateTimeFormat";

/**
 * The language History formats dates, times and numbers in: the UI's own
 * (English labels), never the machine's locale, so a heading never reads
 * "Today  nedelja, 6. december". British English gives "Saturday 5 December",
 * 24-hour "09:14" and "1,208", as the panes and the mockup do.
 */
export const HISTORY_LOCALE = "en-GB";

const numberFormat = new Intl.NumberFormat(HISTORY_LOCALE);
export const formatNumber = (value: number): string => numberFormat.format(value);

export type HistoryIconTone = "normal" | "bad" | "muted";
export type HistoryStatusTone = "normal" | "bad" | "warn";

export interface HistoryRoutePart {
  /** What the row shows. */
  text: string;
  /** The full path, for the tooltip. */
  full: string;
}

export interface HistoryRowPresentation {
  title: string;
  icon: PhosphorIconName;
  iconTone: HistoryIconTone;
  status: string;
  statusTone: HistoryStatusTone;
  finishTime: string;
  source?: HistoryRoutePart;
  destination?: HistoryRoutePart;
}

const ICONS: Record<OpKind, PhosphorIconName> = {
  copy: "copy",
  move: "arrowRight",
  "delete-and-trash": "emptyQueue",
  rename: "wrench",
  "new-folder": "folderPlus",
  "create-links": "arrowRight",
  attributes: "wrench",
  archive: "provArchive",
  other: "file",
};

/** The participle the status line uses for what succeeded ("211 copied"). */
const DONE_WORD: Record<string, string> = {
  copy: "copied",
  move: "moved",
  delete: "deleted",
  trash: "moved to Trash",
  rename: "renamed",
  "multi-rename": "renamed",
  mkdir: "created",
  "create-file": "created",
  "create-links": "linked",
  "change-attributes": "changed",
  pack: "packed",
  "split-file": "written",
  "combine-files": "combined",
};

/** Verbs whose title names the one item they created or renamed, whatever the counts say. */
const NAMES_ITEM = new Set(["rename", "mkdir", "create-file", "split-file"]);
const RENAMES = new Set(["rename", "multi-rename"]);

function basename(path: string): string {
  const segments = path.split(/[/\\]+/).filter((segment) => segment.length > 0);
  return segments[segments.length - 1] ?? path;
}

/** The folder a logical path sits in; a drive root (`/C/x` → `/C`) or `/` at the top. */
function parent(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  const cut = trimmed.lastIndexOf("/");
  if (cut <= 0) return "/";
  return trimmed.slice(0, cut);
}

function capitalize(value: string): string {
  return value.length === 0 ? value : value[0]!.toUpperCase() + value.slice(1);
}

function count(value: number, one: string, many: string): string {
  return `${formatNumber(value)} ${value === 1 ? one : many}`;
}

/** Whether the title names the single item instead of counting. */
function namesItem(job: JobInfo): boolean {
  if (NAMES_ITEM.has(job.verb)) return job.source != null;
  return job.source?.count === 1 && job.progress.items_total <= 1;
}

function itemCount(job: JobInfo): number {
  if (job.verb === "multi-rename") return job.source?.count ?? job.progress.items_total;
  return job.progress.items_total > 0 ? job.progress.items_total : (job.source?.count ?? 0);
}

function title(job: JobInfo): string {
  const source = job.source;
  if (source == null) {
    return job.verb === "undo" ? "Undo" : `${capitalize(job.verb)} job ${job.id}`;
  }
  const name = basename(source.path);
  const single = namesItem(job);
  const files = count(itemCount(job), "file", "files");
  const items = count(itemCount(job), "item", "items");
  if ((job.verb === "copy" || job.verb === "move") &&
      (job.failure_count || job.skipped || job.state === "Failed" || job.state === "Cancelled")) {
    return `${capitalize(job.verb)} · ${single ? name : items}`;
  }
  const into = job.destination ? ` into ${basename(job.destination)}` : "";
  switch (job.verb) {
    case "copy":
      return `Copied ${single ? name : items}`;
    case "move":
      return `Moved ${single ? name : items}`;
    case "delete":
      return `Deleted ${single ? name : files}`;
    case "trash":
      return `Moved ${single ? name : items} to Trash`;
    case "rename":
      return job.destination ? `Renamed ${name} to ${basename(job.destination)}` : `Renamed ${name}`;
    case "multi-rename":
      return `Renamed ${items}`;
    case "mkdir":
      return `Created folder ${name}`;
    case "create-links":
      return `Linked ${single ? name : items}${into}`;
    case "create-file":
      return `Created file ${name}`;
    case "change-attributes":
      return `Changed attributes of ${single ? name : files}`;
    case "pack":
      return `Packed ${single ? name : files}${into}`;
    case "split-file":
      return `Split ${name}`;
    case "combine-files":
      return `Combined ${files}${into}`;
    default:
      return `${capitalize(job.verb)} ${single ? name : items}`;
  }
}

function cancelledPercent(job: JobInfo): number | undefined {
  const { bytes_done, bytes_total, items_done, items_total } = job.progress;
  if (bytes_total > 0) return Math.floor((bytes_done * 100) / bytes_total);
  if (items_total > 0) return Math.floor((items_done * 100) / items_total);
  return undefined;
}

function status(job: JobInfo): { status: string; statusTone: HistoryStatusTone } {
  const failed = job.failure_count;
  if (failed > 0) {
    // `items_done` counts every settled item — done, skipped and failed.
    const succeeded = Math.max(0, job.progress.items_done - job.skipped - failed);
    const done = DONE_WORD[job.verb] ?? "done";
    const failedText = `${formatNumber(failed)} failed`;
    return {
      status: [failedText, succeeded ? `${formatNumber(succeeded)} ${done}` : "",
        job.skipped ? `${formatNumber(job.skipped)} skipped` : ""].filter(Boolean).join(" · "),
      statusTone: "bad",
    };
  }
  switch (job.state) {
    case "Failed":
      return { status: "Failed", statusTone: "bad" };
    case "Cancelled": {
      const percent = cancelledPercent(job);
      return { status: percent === undefined ? "Cancelled" : `Cancelled at ${percent}%`, statusTone: "warn" };
    }
    default:
      return {
        status: job.skipped > 0 ? `Completed · ${formatNumber(job.skipped)} skipped` : "Completed",
        statusTone: "normal",
      };
  }
}

/**
 * `finish_time` as "08:55" on the reader's local wall clock, in the chosen
 * time format. No seconds: the day heading above carries the date.
 */
function formatFinishTime(finishTimeMs: number): string {
  return formatTime(new Date(finishTimeMs));
}

function routePart(path: string, shown: string): HistoryRoutePart {
  return { text: displayPath(shown), full: displayPath(path) };
}

export function historyRowPresentation(job: JobInfo): HistoryRowPresentation {
  const { status: statusText, statusTone } = status(job);
  const source = job.source;
  return {
    title: title(job),
    icon: ICONS[job.kind ?? "other"],
    iconTone: statusTone === "bad" ? "bad" : job.state === "Cancelled" ? "muted" : "normal",
    status: statusText,
    statusTone,
    finishTime: job.finish_time == null ? "—" : formatFinishTime(job.finish_time),
    ...(source == null
      ? {}
      : { source: routePart(source.path, namesItem(job) || source.count > 1 ? parent(source.path) : source.path) }),
    // A rename's new name is already in its title; repeating its folder as a
    // route would draw the same folder twice.
    ...(job.destination == null || RENAMES.has(job.verb)
      ? {}
      : { destination: routePart(job.destination, job.destination) }),
  };
}

export function historyTransferFacts(job: JobInfo): string[] {
  return transferFacts(job);
}
