/**
 * Shared size/date formatting for listing rows — the panel grid and the
 * find-overlay hit list render the same `Row` DTO, so both format through
 * these helpers rather than drifting into two conventions.
 */
import type { Row } from "../generated/api";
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

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"] as const;

/** Format provider mtime from the generated Row DTO; absent metadata stays honest. */
export function formatModified(mtime: number | null | undefined): string {
  if (mtime == null) return "—";
  const date = new Date(mtime * 1000);
  if (Number.isNaN(date.getTime())) return "—";
  const day = String(date.getDate()).padStart(2, "0");
  const month = MONTHS[date.getMonth()];
  const year = date.getFullYear();
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return `${day} ${month} ${year} ${hours}:${minutes}`;
}

/**
 * The Modified cell's narrow form (UX-23): a column too narrow for
 * `06 Sep 2026 13:22` cut the time off. This year's dates drop the year and
 * keep the time (`06 Sep 13:22`); older dates drop the time and keep the year
 * (`06 Sep 2025`) — the part that still distinguishes them. The panel renders
 * both forms and the cell's own width picks one (`.row__modified` container
 * query in base.css).
 */
export function formatModifiedCompact(
  mtime: number | null | undefined,
  now: Date = new Date(),
): string {
  if (mtime == null) return "—";
  const date = new Date(mtime * 1000);
  if (Number.isNaN(date.getTime())) return "—";
  const day = String(date.getDate()).padStart(2, "0");
  const month = MONTHS[date.getMonth()];
  if (date.getFullYear() !== now.getFullYear()) return `${day} ${month} ${date.getFullYear()}`;
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  return `${day} ${month} ${hours}:${minutes}`;
}
