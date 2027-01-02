/**
 * Structural source assertions for task 02-7-tools-general-polish: Tools and
 * General must be rebuilt on the Appearance visual language (grouped rows,
 * segmented controls, switch-styled checkboxes) and must drop the old
 * stacked-listbox / bare-toggle / "Stored:" idiom. Vitest runs in
 * `environment: "node"`, so `.tsx` glue is asserted by reading the files —
 * the same idiom `SettingsRedesign.source.test.ts` already uses.
 */
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const tools = readFileSync(resolve(here, "./ToolsSection.tsx"), "utf8");
const general = readFileSync(resolve(here, "./GeneralSection.tsx"), "utf8");
const css = readFileSync(resolve(here, "../styles/base.css"), "utf8");

const SECTIONS: readonly { file: string; source: string }[] = [
  { file: "ToolsSection.tsx", source: tools },
  { file: "GeneralSection.tsx", source: general },
];

describe("Tools and General drop the old stacked-listbox idiom", () => {
  for (const { file, source } of SECTIONS) {
    it(`${file} no longer renders a shell-overlay__list, a settings-overlay__toggle row, or a "Stored:" hint`, () => {
      expect(source).not.toContain('class="shell-overlay__list"');
      expect(source).not.toContain("settings-overlay__toggle");
      expect(source).not.toContain("Stored:");
    });

    it(`${file} uses the Appearance segmented/group/switch building blocks`, () => {
      expect(source).toContain("appearance-segmented");
      expect(source).toContain("appearance-group__label");
      expect(source).toContain('class="settings-switch"');
      expect(source).toContain("aria-describedby");
    });
  }
});

describe("base.css carries the switch and control-group rules", () => {
  it("defines .settings-switch and its :checked state", () => {
    expect(css).toMatch(/\.settings-switch\s*\{/);
    expect(css).toMatch(/\.settings-switch:checked\s*\{/);
  });

  it("keeps per-setting Reset to default buttons single-line and stops selects from crushing them", () => {
    const resetRule = css.match(/\.shell-overlay__btn\.settings-reset-btn\s*\{[^}]+\}/)?.[0] ?? "";
    expect(resetRule).toContain("white-space: nowrap");
    expect(resetRule).toContain("flex-shrink: 0");
    const selectRule = css.match(/\.settings-row__control\s+\.find-overlay__select\s*\{[^}]+\}/)?.[0] ?? "";
    expect(selectRule).toContain("width: auto");
  });
});

describe("Tools editor save button is truthfully disabled when there is nothing to save", () => {
  it("disables the Save editor button while the draft equals the stored value", () => {
    expect(tools).toMatch(/disabled=\{editorDraft\(\)\s*===\s*editorStored\(\)\}/);
  });
});

describe("the two pure helpers this task adds are exported from their real modules", () => {
  it("tools.ts exports editorStatus", async () => {
    const mod: Record<string, unknown> = await import("./tools");
    expect(typeof mod.editorStatus).toBe("function");
  });

  it("setting-controls.ts exports segmentedKeyAction", async () => {
    const mod: Record<string, unknown> = await import("./setting-controls");
    expect(typeof mod.segmentedKeyAction).toBe("function");
  });
});
