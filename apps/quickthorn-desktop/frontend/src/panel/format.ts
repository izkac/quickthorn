/**
 * Shared size/date formatting for listing rows — the panel grid and the
 * find-overlay hit list render the same `Row` DTO, so both format through
 * these helpers rather than drifting into two conventions.
 */
import type { Row } from "../generated/api";
import { dateFormat, formatDate, formatDateTime, formatDayMonth, formatTime } from "../dateTimeFormat";
import { tcCompat } from "../tcCompat";

const wholeNumber = new Intl.NumberFormat();

/**
 * Format a byte count for the size column.
 *
 * A directory renders as "—" unless core marks its `size` as a recursive
 * total computed by `select.toggle_size` (`Row.dir_size_computed`, ADR-0149).
 * Without that flag a directory's `size` is the provider's raw metadata —
 * on ext4 the 4096-byte inode size — and "4.0 KB" beside every folder would
 * read as content size to a user deciding what to copy. The frontend never
 * guesses which one it is; the wire says.
 */
export function formatSize(row: Row): string {
  if (row.is_dir && row.dir_size_computed !== true) {
    return "—";
  }
  return tcCompat().exact_sizes ? wholeNumber.format(row.size) : formatBytes(row.size);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

/** Format provider mtime from the generated Row DTO; absent metadata stays honest. */
export function formatModified(mtime: number | null | undefined): string {
  const date = validDate(mtime);
  return date ? formatDateTime(date) : "—";
}

function validDate(mtime: number | null | undefined): Date | null {
  if (mtime == null) return null;
  const date = new Date(mtime * 1000);
  return Number.isNaN(date.getTime()) ? null : date;
}

/**
 * The Modified cell's narrow form (UX-23): a column too narrow for
 * `06 Sep 2026 13:22` cut the time off. This year's dates drop the year and
 * keep the time (`06 Sep 13:22`); older dates drop the time and keep the year
 * (`06 Sep 2025`) — the part that still distinguishes them. A date format the
 * user chose always shows in full, so only the time goes. The panel renders
 * both forms and the cell's own width picks one (`.row__modified` container
 * query in base.css).
 */
export function formatModifiedCompact(
  mtime: number | null | undefined,
  now: Date = new Date(),
): string {
  const date = validDate(mtime);
  if (!date) return "—";
  if (dateFormat() !== "standard" || date.getFullYear() !== now.getFullYear()) return formatDate(date);
  return `${formatDayMonth(date)} ${formatTime(date)}`;
}
