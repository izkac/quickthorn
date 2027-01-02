/**
 * The one place the desktop app turns a date or time into text, so the formats
 * chosen in Settings (`ui.date_format`, `ui.time_format`) hold on every screen.
 * Headings that name a day ("Monday", "6 September") and dates people type
 * have their own rules and do not come through here.
 */
import { createSignal } from "solid-js";
import type { TimeFormat, UiSettingsSnapshot } from "./generated/api";

/** `standard`, or a pattern core has checked, such as `DD.MM.YYYY`. */
const [dateFormat, setDateFormat] = createSignal("standard");
const [timeFormat, setTimeFormat] = createSignal<TimeFormat>("24h");
export { dateFormat, timeFormat };

export function applyDateTimeFormat(ui: Pick<UiSettingsSnapshot, "date_format" | "time_format">): void {
  setDateFormat(ui.date_format ?? "standard");
  setTimeFormat(ui.time_format ?? "24h");
  // A 12-hour time is longer, so the Modified column gets more room (base.css).
  document.documentElement.toggleAttribute("data-time-12h", timeFormat() === "12h");
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"] as const;
const two = (value: number) => String(value).padStart(2, "0");

export interface TimeOptions {
  seconds?: boolean;
  /** Show the UTC date and time and say so, instead of local time. */
  utc?: boolean;
}

/** `06 Sep`, the day and month of the standard format. */
export function formatDayMonth(date: Date, utc = false): string {
  return utc
    ? `${two(date.getUTCDate())} ${MONTHS[date.getUTCMonth()]}`
    : `${two(date.getDate())} ${MONTHS[date.getMonth()]}`;
}

export function formatDate(date: Date, format = dateFormat(), utc = false): string {
  const year = String(utc ? date.getUTCFullYear() : date.getFullYear()).padStart(4, "0");
  if (format === "standard") return `${formatDayMonth(date, utc)} ${year}`;
  return format
    .replace("YYYY", year)
    .replace("YY", year.slice(-2))
    .replace("MM", two((utc ? date.getUTCMonth() : date.getMonth()) + 1))
    .replace("DD", two(utc ? date.getUTCDate() : date.getDate()));
}

export function formatTime(date: Date, options: TimeOptions = {}, format = timeFormat()): string {
  const hours = options.utc ? date.getUTCHours() : date.getHours();
  let text = `:${two(options.utc ? date.getUTCMinutes() : date.getMinutes())}`;
  if (options.seconds) text += `:${two(date.getSeconds())}`;
  text = format === "12h"
    ? `${two(((hours + 11) % 12) + 1)}${text} ${hours < 12 ? "AM" : "PM"}`
    : two(hours) + text;
  return options.utc ? `${text} UTC` : text;
}

export function formatDateTime(date: Date, options: TimeOptions = {}): string {
  return `${formatDate(date, dateFormat(), options.utc)} ${formatTime(date, options)}`;
}
