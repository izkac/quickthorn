/** @vitest-environment jsdom */
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Command, SettingsSnapshot } from "../generated/api";

const query = vi.fn();
const dispatch = vi.fn();
vi.mock("../api", () => ({ query }));
vi.mock("../coreCommandGateway", () => ({ dispatch }));
const { DateTimeSettings, datePattern, datePatternParts } = await import("./DateTimeSettings");
const { applyDateTimeFormat, dateFormat, timeFormat } = await import("../dateTimeFormat");

let ui: { date_format: string; time_format: "24h" | "12h" };
let dispose: (() => void) | undefined;
beforeEach(() => {
  ui = { date_format: "standard", time_format: "24h" };
  applyDateTimeFormat(ui);
  query.mockImplementation(async () => ({ Settings: { ui: { ...ui } } as SettingsSnapshot }));
  dispatch.mockReset().mockImplementation(async (command: Command) => {
    Object.assign(ui, (command as { UpdateSettings: object }).UpdateSettings);
  });
});
afterEach(() => {
  dispose?.();
  document.body.innerHTML = "";
});

function mount() {
  const host = document.body.appendChild(document.createElement("div"));
  dispose = render(() => createComponent(DateTimeSettings, { trackWrite: (write) => write }), host);
}
const control = (label: string) => document.querySelector<HTMLSelectElement>(`select[aria-label="${label}"]`);
function pick(label: string, value: string) {
  const select = control(label)!;
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
}

it("saves a named format and a clock, and resets both", async () => {
  mount();
  expect(control("Date format")!.value).toBe("standard");
  expect(control("Order")).toBeNull();
  pick("Date format", "DD.MM.YYYY");
  await vi.waitFor(() => expect(dateFormat()).toBe("DD.MM.YYYY"));
  pick("Time format", "12h");
  await vi.waitFor(() => expect(timeFormat()).toBe("12h"));
  for (const name of ["Date", "Time"]) {
    document.querySelector<HTMLButtonElement>(`[aria-label="Reset ${name} format to default"]`)!.click();
  }
  await vi.waitFor(() => expect([dateFormat(), timeFormat()]).toEqual(["standard", "24h"]));
  expect(control("Date format")!.value).toBe("standard");
});

it("builds a custom format from its parts, starting from the format in use", async () => {
  applyDateTimeFormat(Object.assign(ui, { date_format: "MM/DD/YYYY" }));
  mount();
  pick("Date format", "custom");
  expect(dispatch).not.toHaveBeenCalled();
  expect([control("Order")!.value, control("Separator")!.value, control("Year")!.value]).toEqual(["MDY", "/", "4"]);
  pick("Year", "2");
  await vi.waitFor(() => expect(dateFormat()).toBe("MM/DD/YY"));
  pick("Separator", "-");
  await vi.waitFor(() => expect(dateFormat()).toBe("MM-DD-YY"));
  expect(document.body.textContent).toContain("Example: 09-06-26");
  expect(control("Date format")!.value).toBe("custom");
});

it("goes back to the stored format and says why when a save is refused", async () => {
  mount();
  dispatch.mockRejectedValueOnce(new Error("The disk is full"));
  pick("Date format", "YYYY-MM-DD");
  await vi.waitFor(() => expect(document.querySelector('[role="alert"]')?.textContent).toBe("The disk is full"));
  expect(control("Date format")!.value).toBe("standard");
  expect(dateFormat()).toBe("standard");
});

it("takes every pattern apart and puts it together again", () => {
  for (const order of ["DMY", "MDY", "YMD"]) {
    for (const separator of [".", "/", "-"]) {
      for (const year of ["2", "4"]) {
        const parts = { order, separator, year };
        expect(datePatternParts(datePattern(parts))).toEqual(parts);
      }
    }
  }
});
