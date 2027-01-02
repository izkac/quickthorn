/** @vitest-environment jsdom */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createComponent } from "solid-js";
import { render } from "solid-js/web";
import type { Command, SettingsSnapshot } from "../generated/api";

const boundary = vi.hoisted(() => ({ query: vi.fn(), send: vi.fn() }));
vi.mock("../api", () => ({ query: boundary.query }));
vi.mock("../coreCommandBridge", () => ({ sendCoreCommand: boundary.send }));
const { TotalCommanderSection } = await import("./TotalCommanderSection");
const { applyTcCompat, tcCompat } = await import("../tcCompat");

let stored: SettingsSnapshot;
let writes: object[];
let dispose: (() => void) | undefined;
const registryChanged = vi.fn();
const settle = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };
const box = (id: string) => document.querySelector<HTMLInputElement>(`#${id}`)!;
const button = (id: string) => document.querySelector<HTMLButtonElement>(`[data-testid="${id}"]`)!;

beforeEach(async () => {
  stored = {
    ui: { first_run_seen: true, theme: "system" },
    keymap: { preset: "quickthorn-default", quick_search: "typing" },
    tools: { editor: "" },
  } as SettingsSnapshot;
  writes = [];
  registryChanged.mockReset();
  boundary.query.mockImplementation(async () => ({ Settings: structuredClone(stored) }));
  boundary.send.mockImplementation(async (command: Command) => {
    const patch = (command as { UpdateSettings: Record<string, unknown> }).UpdateSettings;
    writes.push(patch);
    for (const [key, value] of Object.entries(patch)) {
      const section = key === "preset" || key === "quick_search" ? stored.keymap
        : key === "open_created_file_in_editor" ? stored.tools : stored.ui;
      Object.assign(section, { [key]: value });
    }
    return null;
  });
  const host = document.body.appendChild(document.createElement("div"));
  dispose = render(() => createComponent(TotalCommanderSection, { onRegistryChange: registryChanged }), host);
  await settle();
});
afterEach(() => {
  dispose?.();
  document.body.replaceChildren();
  applyTcCompat({ ui: {}, keymap: {} } as SettingsSnapshot);
});

it("saves the right mouse button switch and applies it to the panes at once", async () => {
  box("tc-ui-right-click-selects").click();
  await settle();
  expect(writes).toEqual([{ right_click_selects: true }]);
  expect(box("tc-ui-right-click-selects").checked).toBe(true);
  expect(tcCompat().right_click_selects).toBe(true);
  expect(registryChanged).not.toHaveBeenCalled();
});

it("shows the stored value and the reason when a change is refused", async () => {
  boundary.send.mockRejectedValueOnce(new Error("settings.toml is read-only"));
  box("tc-ui-exact-sizes").click();
  await settle();
  expect(box("tc-ui-exact-sizes").checked).toBe(false);
  expect(document.querySelector('[role="alert"]')!.textContent).toContain("read-only");
});

it("turns everything on in one write, and back to default", async () => {
  button("tc-all-on").click();
  await settle();
  expect(writes).toHaveLength(1);
  expect(stored.keymap).toMatchObject({ preset: "vanilla-tc", quick_search: "command_line" });
  expect(registryChanged).toHaveBeenCalledOnce();
  const boxes = [...document.querySelectorAll<HTMLInputElement>("input.settings-switch")];
  expect(boxes).toHaveLength(9);
  expect(boxes.every((input) => input.checked)).toBe(true);
  expect(button("tc-all-on").disabled).toBe(true);

  button("tc-reset").click();
  await settle();
  expect(writes).toHaveLength(2);
  expect(boxes.some((input) => input.checked)).toBe(false);
  expect(stored.keymap).toMatchObject({ preset: "quickthorn-default", quick_search: "typing" });
});

it("leaves another typing choice alone when resetting", async () => {
  stored.keymap.quick_search = "off";
  box("tc-ui-keep-marks").click();
  await settle();
  button("tc-reset").click();
  await settle();
  expect(writes.at(-1)).toEqual({ keep_marks: false });
  expect(stored.keymap.quick_search).toBe("off");
});
