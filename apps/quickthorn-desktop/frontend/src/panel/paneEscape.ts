/**
 * What `Escape` does in a pane list (UX-13, `selection-model` spec).
 *
 * The first applicable step wins and nothing else happens:
 * 1. an open, empty Quick Filter bar closes;
 * 2. an active Type-to-Jump prefix clears (the shell's filename-search route
 *    owns that key, so the panel lets it pass);
 * 3. a non-empty quick filter clears (and its bar closes);
 * 4. a non-empty selection clears through core's `select.clear`.
 */
export type PaneEscapeAction = "closeFilterBar" | "clearJump" | "clearFilter" | "clearSelection" | null;

export interface PaneEscapeState {
  /** The filter bar is shown (opened by Ctrl+F or holding a filter). */
  filterBarOpen: boolean;
  /** The filter text: the uncommitted draft or the committed filter. */
  filterText: string;
  /** A Type-to-Jump prefix is active in this list. */
  jumpActive: boolean;
  /** Core's mark count for the tab; null while unknown. */
  selectedCount: number | null;
  /** `ui.keep_marks`: Escape leaves the marks alone. */
  keepMarks?: boolean;
}

export function paneEscapeAction(state: PaneEscapeState): PaneEscapeAction {
  if (state.filterBarOpen && state.filterText.length === 0) return "closeFilterBar";
  if (state.jumpActive) return "clearJump";
  if (state.filterText.length > 0) return "clearFilter";
  if (!state.keepMarks && (state.selectedCount ?? 0) > 0) return "clearSelection";
  return null;
}
