/**
 * Presentation helpers for retained folder space-usage scans (`WindowResult.usage`).
 *
 * Core owns every byte total, share (`share_bps`), state, and progress counter.
 * This module only formats those wire values for the Size column and pane footer.
 */
import type { Row, UsageEntry, UsageWindow } from "../generated/api";
import { formatBytes, formatSize } from "./format";
import { formatTime } from "../dateTimeFormat";

export type UsageCellTone = "done" | "scanning" | "attention" | "muted";

export interface UsageCellView {
  text: string;
  spinning: boolean;
  muted: boolean;
  tone: UsageCellTone;
  sharePercent: number | null;
  approximateBar: boolean;
}

export interface UsageFooterOptions {
  /** Volume used bytes from `PaneChrome.capacity`, when known. */
  volumeUsedBytes?: number | null;
  /** True when the pane is positioned at a partition/volume root. */
  isVolumeRoot?: boolean;
}

export interface UsageFooterView {
  text: string;
  running: boolean;
  /** 0..1 determinate progress fill while scanning; null once settled. */
  progressRatio: number | null;
  /** True when progress is byte-weighted against the volume's used space. */
  approximateProgress: boolean;
}

function sharePercentOf(shareBps: number | null | undefined): number | null {
  if (shareBps == null || !Number.isFinite(shareBps)) return null;
  return Math.max(0, Math.min(100, shareBps / 100));
}

/**
 * Format one listing row's Size cell when space usage is active.
 *
 * When `entry` is absent (no active scan or a row outside the scan), falls
 * back to plain {@link formatSize} with no share bar; a folder that Space
 * (`select.toggle_size`) is still sizing shows the spinner alone.
 */
export function formatUsageCell(
  row: Row,
  entry: UsageEntry | null | undefined,
): UsageCellView {
  if (entry == null) {
    return {
      text: row.dir_size_pending ? "" : formatSize(row),
      spinning: row.dir_size_pending === true,
      muted: false,
      tone: "muted",
      sharePercent: null,
      approximateBar: false,
    };
  }

  const sharePercent = sharePercentOf(entry.share_bps);
  switch (entry.state) {
    case "queued":
      return {
        text: "queued",
        spinning: false,
        muted: true,
        tone: "muted",
        sharePercent: null,
        approximateBar: false,
      };
    case "scanning":
      return {
        text: formatBytes(entry.bytes),
        spinning: true,
        muted: false,
        tone: "scanning",
        sharePercent: null,
        approximateBar: false,
      };
    case "incomplete":
      return {
        text: `≥ ${formatBytes(entry.bytes)}`,
        spinning: false,
        muted: false,
        tone: "attention",
        sharePercent,
        approximateBar: sharePercent != null,
      };
    case "excluded":
      return {
        text: "excluded",
        spinning: false,
        muted: true,
        tone: "muted",
        sharePercent: null,
        approximateBar: false,
      };
    case "stale":
      return {
        text: `~${formatBytes(entry.bytes)}`,
        spinning: false,
        muted: false,
        tone: "attention",
        sharePercent,
        approximateBar: sharePercent != null,
      };
    case "done":
      return {
        text: formatBytes(entry.bytes),
        spinning: false,
        muted: false,
        tone: entry.bytes > 0 ? "done" : "muted",
        sharePercent,
        approximateBar: sharePercent != null && Boolean(entry.approximate),
      };
  }
}

/**
 * Format the pane footer's space-usage summary and optional running progress bar:
 * - While running at a volume root with known used bytes:
 *   `"n / m folders · X GB / ~Y GB (~Z%)"` with byte-weighted progress clamped ≤ 99%.
 * - While running in a subfolder (or without volume capacity):
 *   `"n / m folders · X GB · scanning"` with subfolder-ratio progress.
 * - Finished / cancelled: includes folder total bytes when > 0 plus status
 *   (`scanned hh:mm` or `cancelled`) and `"detail not retained"` when capped.
 */
export function formatUsageFooterView(
  usage: UsageWindow | null | undefined,
  options?: UsageFooterOptions,
): UsageFooterView | null {
  if (usage == null) return null;

  const progress = `${usage.subfolders_done} / ${usage.subfolders_total} folders`;
  const parts: string[] = [progress];
  let running = false;
  let progressRatio: number | null = null;
  let approximateProgress = false;

  if (usage.scan === "running") {
    running = true;
    const volumeUsed = options?.volumeUsedBytes;
    if (options?.isVolumeRoot && volumeUsed != null && volumeUsed > 0) {
      const ratio = Math.min(0.99, Math.max(0, usage.folder.bytes / volumeUsed));
      const pct = Math.min(99, Math.round(ratio * 100));
      parts.push(`${formatBytes(usage.folder.bytes)} / ~${formatBytes(volumeUsed)} (~${pct}%)`);
      progressRatio = ratio;
      approximateProgress = true;
    } else {
      if (usage.folder.bytes > 0) {
        parts.push(formatBytes(usage.folder.bytes));
      }
      parts.push("scanning");
      progressRatio =
        usage.subfolders_total > 0
          ? Math.min(0.99, Math.max(0, usage.subfolders_done / usage.subfolders_total))
          : null;
    }
  } else if (usage.scan === "cancelled") {
    if (usage.folder.bytes > 0) {
      parts.push(`≥ ${formatBytes(usage.folder.bytes)}`);
    }
    parts.push("cancelled");
  } else {
    if (usage.folder.bytes > 0) {
      const prefix =
        usage.folder.state === "incomplete"
          ? "≥ "
          : usage.folder.state === "stale"
            ? "~"
            : "";
      parts.push(`${prefix}${formatBytes(usage.folder.bytes)}`);
    }
    if (usage.finished_at != null) {
      const date = new Date(usage.finished_at);
      if (Number.isNaN(date.getTime())) {
        parts.push("scanned");
      } else {
        parts.push(`scanned ${formatTime(date)}`);
      }
    } else {
      parts.push("scanned");
    }
  }

  if (!usage.detail_retained) {
    parts.push("detail not retained");
  }
  return {
    text: parts.join(" · "),
    running,
    progressRatio,
    approximateProgress,
  };
}

/** Convenience wrapper returning only the formatted footer text. */
export function formatUsageFooter(
  usage: UsageWindow | null | undefined,
  options?: UsageFooterOptions,
): string | null {
  return formatUsageFooterView(usage, options)?.text ?? null;
}
