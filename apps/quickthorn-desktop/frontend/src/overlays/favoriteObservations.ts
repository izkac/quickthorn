import type { FavoriteFailureCause, FavoriteHealthObservation, FavoriteIdentityStatus, FavoriteIdentityUnsupportedReason, HotlistEntry } from "../generated/api";
import { formatDate } from "../dateTimeFormat";

const failureCauses: Record<FavoriteFailureCause, string> = {
  not_found: "Folder not found", not_a_folder: "Target was not a folder", access_denied: "Access was denied",
  volume_unavailable: "Volume was unavailable", io_error: "Read failed", unsupported_target: "Target was unsupported",
  connection_missing: "Saved connection was missing", unreachable: "Connection was unreachable",
  authentication_failed: "Sign-in failed", host_key_rejected: "Server identity was rejected",
};
const unsupportedReasons: Record<FavoriteIdentityUnsupportedReason, string> = {
  file_system: "Cannot follow renames or moves on this file system",
  network_volume: "Cannot follow renames or moves on a network volume",
  no_volume_key: "This volume did not provide a stable identity",
  no_reuse_guard: "This file system cannot safely distinguish a replaced folder",
  not_a_folder: "The saved target was not a folder",
  access_denied: "Access to record the folder identity was denied",
  non_local_route: "Folder identity is unavailable through this non-local route",
  foreign_platform: "The recorded identity belongs to another operating system",
};

/** The cause in a word or two, for the end of a one-line row. */
const shortCauses: Record<FavoriteFailureCause, string> = {
  not_found: "Not found", not_a_folder: "Not a folder", access_denied: "Access denied",
  volume_unavailable: "Volume unavailable", io_error: "Read failed", unsupported_target: "Not supported",
  connection_missing: "No connection", unreachable: "Unreachable",
  authentication_failed: "Sign-in failed", host_key_rejected: "Server rejected",
};

/** Treat stored YYYY-MM-DD values as calendar dates, independent of time zone and DST. */
function calendarDayNumber(year: number, month: number, date: number): number {
  const day = new Date(0);
  day.setUTCFullYear(year, month, date);
  return day.getTime() / 86_400_000;
}
function relativeDay(day: string, today: Date): string {
  const [year, month, date] = day.split("-").map(Number);
  const days = calendarDayNumber(today.getFullYear(), today.getMonth(), today.getDate()) - calendarDayNumber(year!, month! - 1, date!);
  return days === 0 ? "today" : days === 1 ? "yesterday" : days > 1 ? `${days} days ago` : formatDate(new Date(year!, month! - 1, date!));
}

export function recordedHealthLabel(health?: FavoriteHealthObservation | null, today = new Date()): string | null {
  if (!health) return null;
  if (health.last_outcome === "failure") {
    if (!health.last_failure) return null;
    return ["Couldn't open", health.last_failure_cause ? failureCauses[health.last_failure_cause] : null, relativeDay(health.last_failure, today)].filter(Boolean).join(" · ");
  }
  return health.last_success ? `Opened ${relativeDay(health.last_success, today)}` : null;
}

/** Only a failed latest open is worth a warning on the row. */
export function recordedFailureLabel(health?: FavoriteHealthObservation | null): string | null {
  if (health?.last_outcome !== "failure") return null;
  return health.last_failure_cause ? shortCauses[health.last_failure_cause] : "Couldn't open";
}

export function recordedIdentityLabel(identity?: FavoriteIdentityStatus | null, entry?: HotlistEntry | null): string | null {
  switch (identity?.status) {
    case "recorded": return "Follows renames and moves on this volume";
    case "unsupported": return unsupportedReasons[identity.reason];
    case "not_yet_recorded": return "Will be recorded on the next successful open";
    case "not_applicable":
      if (entry?.kind === "pair") return "Folder identity does not apply to pairs";
      if (entry?.target.kind === "saved_connection" || entry?.target.kind === "remote_template") return "Folder identity does not apply to remote favorites";
      if (entry?.target.kind === "template") return "Folder identity does not apply to dynamic favorites";
      return "Folder identity does not apply to this target";
    default: return null;
  }
}
