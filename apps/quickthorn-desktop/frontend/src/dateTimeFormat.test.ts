/** @vitest-environment jsdom */
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { applyDateTimeFormat, formatDateTime } from "./dateTimeFormat";
import { formatModified, formatModifiedCompact } from "./panel/format";

const moment = new Date(2026, 8, 6, 13, 2, 5);
const seconds = moment.getTime() / 1000;
const now = new Date(2026, 10, 21);
afterEach(() => applyDateTimeFormat({ date_format: "standard", time_format: "24h" }));

describe("chosen date and time formats", () => {
  it.each([
    ["standard", "24h", "06 Sep 2026 13:02", "06 Sep 13:02"],
    ["standard", "12h", "06 Sep 2026 01:02 PM", "06 Sep 01:02 PM"],
    ["DD.MM.YYYY", "24h", "06.09.2026 13:02", "06.09.2026"],
    ["MM/DD/YY", "12h", "09/06/26 01:02 PM", "09/06/26"],
    ["YYYY-MM-DD", "24h", "2026-09-06 13:02", "2026-09-06"],
  ] as const)("%s with %s", (date_format, time_format, full, compact) => {
    applyDateTimeFormat({ date_format, time_format });
    expect(formatModified(seconds)).toBe(full);
    expect(formatModifiedCompact(seconds, now)).toBe(compact);
    expect(document.documentElement.hasAttribute("data-time-12h")).toBe(time_format === "12h");
  });

  it("names midnight and noon correctly on a 12-hour clock", () => {
    applyDateTimeFormat({ date_format: "DD.MM.YYYY", time_format: "12h" });
    expect(formatDateTime(new Date(2026, 0, 2, 0, 0, 9), { seconds: true })).toBe("02.01.2026 12:00:09 AM");
    expect(formatDateTime(new Date(2026, 0, 2, 12, 0))).toBe("02.01.2026 12:00 PM");
  });

  it("can show UTC and says so", () => {
    expect(formatDateTime(new Date(Date.UTC(2026, 11, 31, 23, 59, 1)), { seconds: true, utc: true }))
      .toBe("31 Dec 2026 23:59:01 UTC");
  });

  it("is the only place that turns a date into text", () => {
    // Day headings in History name weekdays and months, which no format changes.
    const allowed = new Set(["dateTimeFormat.ts", "queue/historyGroups.ts"]);
    const root = resolve(process.cwd(), "src");
    const offenders = (readdirSync(root, { recursive: true }) as string[])
      .map((file) => file.replaceAll("\\", "/"))
      .filter((file) => /\.tsx?$/.test(file) && !/\.test\.tsx?$|^generated\//.test(file) && !allowed.has(file))
      .filter((file) =>
        /toLocale(Date|Time)String|Intl\.DateTimeFormat|new Date\([^)\n]*\)+\.toLocaleString/.test(
          readFileSync(resolve(root, file), "utf8"),
        ));
    expect(offenders).toEqual([]);
  });
});
