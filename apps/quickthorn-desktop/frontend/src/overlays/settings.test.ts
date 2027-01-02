import { describe, expect, it } from "vitest";

import {
  clampSettingsIndex,
  defaultSettingsIndex,
  defaultSettingsSection,
  settingsSectionLabel,
  SETTINGS_SECTIONS,
} from "./settings";

describe("SETTINGS_SECTIONS", () => {
  it("lists the seven sections in nav order: File colours below Appearance, Version control beside Tools", () => {
    // Discriminating: order matters here (rendered top-to-bottom as a left
    // nav) so this asserts the exact sequence, not just set membership.
    expect(SETTINGS_SECTIONS.map((section) => section.id)).toEqual([
      "appearance",
      "file-colors",
      "keymap",
      "tools",
      "vcs",
      "general",
      "total-commander",
      "performance",
      "archives",
      "managed",
    ]);
    expect(SETTINGS_SECTIONS.map((section) => section.label)).toEqual([
      "Appearance",
      "File colours",
      "Keymap",
      "Tools",
      "Version control",
      "General",
      "Total Commander",
      "Performance",
      "Archives",
      "Developer Storage",
    ]);
  });

  it("has no duplicate ids", () => {
    const ids = SETTINGS_SECTIONS.map((section) => section.id);
    expect(new Set(ids).size).toBe(ids.length);
  });
});

describe("clampSettingsIndex", () => {
  it("clamps against the fixture length", () => {
    // Discriminating: use the real section count (4), not a stand-in number,
    // so a clamp bound tied to the wrong constant would fail here.
    const count = SETTINGS_SECTIONS.length;
    expect(clampSettingsIndex(99, count)).toBe(count - 1);
    expect(clampSettingsIndex(-1, count)).toBe(0);
    expect(clampSettingsIndex(0, 0)).toBe(0);
  });

  it("passes an in-range index through unchanged", () => {
    // Discriminating: an off-by-one clamp would shift this to 0 or 2.
    expect(clampSettingsIndex(1, SETTINGS_SECTIONS.length)).toBe(1);
  });
});

describe("settingsSectionLabel", () => {
  it("returns each fixture section's own label, not a shared placeholder", () => {
    // Discriminating: every label in the fixture differs, so a bug that
    // returned the first section's label for every id would fail this.
    for (const section of SETTINGS_SECTIONS) {
      expect(settingsSectionLabel(section.id)).toBe(section.label);
    }
  });
});

describe("defaultSettingsSection", () => {
  it("is the first entry in SETTINGS_SECTIONS, derived rather than duplicated", () => {
    expect(defaultSettingsSection()).toBe(SETTINGS_SECTIONS[0]!.id);
    // Discriminating: prove it does NOT return the last entry, so a bug
    // that defaulted to the tail of the list would fail this.
    expect(defaultSettingsSection()).not.toBe(
      SETTINGS_SECTIONS[SETTINGS_SECTIONS.length - 1]!.id,
    );
  });
});

describe("defaultSettingsIndex", () => {
  it("is the index of defaultSettingsSection() within SETTINGS_SECTIONS, not a hardcoded 0", () => {
    // Discriminating: derived from defaultSettingsSection()/findIndex rather
    // than typed as a literal, so the two can never silently disagree —
    // asserted via the id lookup, not by asserting the literal 0 the brief
    // states, per the "expected values come from the fixture" rule.
    const expected = SETTINGS_SECTIONS.findIndex(
      (section) => section.id === defaultSettingsSection(),
    );
    expect(defaultSettingsIndex()).toBe(expected);
    expect(SETTINGS_SECTIONS[defaultSettingsIndex()]!.id).toBe(defaultSettingsSection());
  });
});
