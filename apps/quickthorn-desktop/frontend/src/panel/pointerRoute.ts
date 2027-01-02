import type { PaneSide } from "../generated/api";

export interface PointerModifiers {
  ctrl: boolean;
  shift: boolean;
  /** With `shift`: unmark the range and keep every other mark. */
  deselect?: boolean;
}

export interface PointerIntent extends PointerModifiers {
  activePane: PaneSide;
  targetPane: PaneSide;
  index: number;
}

export interface PointerCommandStep {
  id: string;
  args?: Record<string, unknown>;
  refresh: "workspace" | "window";
}

/** Translate a row pointer gesture into the ordered core commands it requires. */
export function pointerCommandPlan(
  intent: PointerIntent,
): PointerCommandStep[] {
  const steps: PointerCommandStep[] = [];
  if (intent.targetPane !== intent.activePane) {
    steps.push({ id: "panel.switch", refresh: "workspace" });
  }

  if (intent.shift) {
    steps.push({
      id: "select.range_to",
      args: { index: intent.index, additive: intent.ctrl, ...(intent.deselect ? { deselect: true } : {}) },
      refresh: "window",
    });
  } else if (intent.ctrl) {
    steps.push({
      id: "select.toggle_at",
      args: { index: intent.index },
      refresh: "window",
    });
  } else {
    steps.push({
      id: "cursor.to",
      args: { index: intent.index },
      refresh: "window",
    });
  }

  return steps;
}

/**
 * A plain click on pane background: activate that pane, then clear its marks
 * through core (unless `ui.keep_marks` is on). No cursor command — core keeps the existing cursor.
 */
export function pointerBackgroundPlan(
  intent: Pick<PointerIntent, "activePane" | "targetPane">,
  keepMarks = false,
): PointerCommandStep[] {
  const steps: PointerCommandStep[] = [];
  if (intent.targetPane !== intent.activePane) {
    steps.push({ id: "panel.switch", refresh: "workspace" });
  }
  if (!keepMarks) steps.push({ id: "select.clear", refresh: "window" });
  return steps;
}

/** Checkbox clicks toggle exactly that row; modifiers never become a range. */
export function pointerCheckboxPlan(intent: PointerIntent): PointerCommandStep[] {
  const steps: PointerCommandStep[] = [];
  if (intent.targetPane !== intent.activePane) {
    steps.push({ id: "panel.switch", refresh: "workspace" });
  }
  steps.push({
    id: "select.toggle_at",
    args: { index: intent.index },
    refresh: "window",
  });
  return steps;
}
