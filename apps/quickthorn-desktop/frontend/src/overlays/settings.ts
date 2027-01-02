/**
 * Pure helpers for the Config UI overlay's section list.
 *
 * This module is the section list and its arithmetic only — it queries and
 * dispatches nothing, by design. Section components own their reads and
 * writes; keeping the nav ignorant of them is
 * what lets the section arithmetic be unit-tested without a DOM or a bridge.
 */

export type SettingsSectionId = "appearance" | "file-colors" | "keymap" | "tools" | "vcs" | "general" | "total-commander" | "performance" | "managed" | "archives";

export interface SettingsSection {
  id: SettingsSectionId;
  label: string;
}

/** The sections this shell reserves, in the order they render in the
 *  left nav. Version control sits beside Tools, where its views open. */
export const SETTINGS_SECTIONS: readonly SettingsSection[] = [
  { id: "appearance", label: "Appearance" },
  { id: "file-colors", label: "File colours" },
  { id: "keymap", label: "Keymap" },
  { id: "tools", label: "Tools" },
  { id: "vcs", label: "Version control" },
  { id: "general", label: "General" },
  { id: "total-commander", label: "Total Commander" },
  { id: "performance", label: "Performance" },
  { id: "archives", label: "Archives" },
  { id: "managed", label: "Developer Storage" },
];

/** The section shown when the overlay first opens. */
export function defaultSettingsSection(): SettingsSectionId {
  return SETTINGS_SECTIONS[0]!.id;
}

/** Index of `defaultSettingsSection()` within `SETTINGS_SECTIONS` — what
 *  `SettingsOverlay.tsx` seeds its keyboard-nav index signal with, derived
 *  rather than assumed to be `0` so the two can never silently disagree. */
export function defaultSettingsIndex(): number {
  return settingsSectionIndex(defaultSettingsSection());
}

/** Index of a named section within `SETTINGS_SECTIONS`, clamped. */
export function settingsSectionIndex(id: SettingsSectionId): number {
  return clampSettingsIndex(
    SETTINGS_SECTIONS.findIndex((section) => section.id === id),
    SETTINGS_SECTIONS.length,
  );
}

/** Keep the highlighted index inside `[0, count)` (or `0` when empty) — same
 *  clamp shape as `clampPaletteIndex`/`clampLocationsIndex`, so ArrowUp/
 *  ArrowDown on the section nav can never point past either end of the
 *  fixed list. */
export function clampSettingsIndex(index: number, count: number): number {
  if (count <= 0) return 0;
  if (index < 0) return 0;
  if (index >= count) return count - 1;
  return index;
}

/** Label for a section id — the pure id→label lookup `SettingsOverlay.tsx`
 *  used to do inline (as `activeLabel()`), moved here so it is unit-tested
 *  rather than hiding in a `.tsx` vitest's node environment cannot exercise.
 *  Falls back to the raw id defensively; `SettingsSectionId` is exhaustive
 *  over `SETTINGS_SECTIONS` so every well-typed caller always finds a match. */
export function settingsSectionLabel(id: SettingsSectionId): string {
  return SETTINGS_SECTIONS.find((section) => section.id === id)?.label ?? id;
}
