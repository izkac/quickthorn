import type { ContextScope, FileSource, PaneSide } from "../generated/api";
import type { Point } from "./contextMenuGeometry";

export interface ContextMenuIntent {
  source?: FileSource;
  side: PaneSide;
  tab: number;
  index: number;
  anchor: Point;
  /** Optional CSS-pixel rect of the anchored row (for native popup rcExclude). */
  excludeRect?: [number, number, number, number];
  /** Request extended Windows Explorer verbs (when Shift is held on click). */
  extendedVerbs?: boolean;
  /** Opened by holding the right button, which is still down. */
  rightButtonHeld?: boolean;
  origin: HTMLElement;
  invocation?: "pointer" | "keyboard";
  /** True when the clicked/focused row is a regular file (gates single-file VCS Diff…). */
  isFile?: boolean;
  scope?: ContextScope;
}

interface ContextMenuOpenDependencies {
  placeCursor?: (side: PaneSide, index: number) => Promise<boolean>;
  prepareScope?: (intent: ContextMenuIntent) => Promise<ContextScope | null>;
  isCurrent: (identity: Pick<ContextMenuIntent, "side" | "tab">) => boolean;
  publishOpen: (intent: ContextMenuIntent) => void;
}

interface ContextMenuActivationDependencies {
  close: () => void;
  isCurrent: (identity: Pick<ContextMenuIntent, "side" | "tab">) => boolean;
  route: (id: string) => Promise<unknown>;
  validate?: (intent: ContextMenuIntent) => Promise<boolean>;
}

const CONTEXT_MENU_MUTATING_IDS = new Set([
  "file.copy",
  "file.move",
  "file.pack",
  "file.rename",
  "file.trash",
  "file.clipboard_copy",
  "file.clipboard_cut",
  "file.clipboard_paste",
  "file.copy_path",
  "file.copy_names",
  "select.toggle_size",
]);

export function contextMenuActionRequiresValidation(id: string): boolean {
  return CONTEXT_MENU_MUTATING_IDS.has(id);
}

export function formatContextMenuScope(scope: Pick<ContextScope, "name" | "count">): string {
  return `${scope.name} · ${scope.count}`;
}

export function contextPrepareArgs(intent: ContextMenuIntent): Record<string, unknown> {
  const args: Record<string, unknown> = {};
  if (intent.invocation !== "keyboard") {
    args.index = intent.index;
  }
  if (intent.source != null) {
    args.generation = intent.source.generation;
    args.source_id = intent.source.source_id;
    args.pane = intent.source.pane;
    args.tab = intent.source.tab;
  }
  return args;
}

/** Close first, then dispatch only while the menu's pane/tab identity is live. */
export async function activateContextMenuCommand(
  intent: ContextMenuIntent,
  id: string,
  dependencies: ContextMenuActivationDependencies,
): Promise<boolean> {
  if (contextMenuActionRequiresValidation(id)) {
    const valid = dependencies.validate == null ? false : await dependencies.validate(intent);
    if (!valid) {
      dependencies.close();
      return false;
    }
  }
  dependencies.close();
  if (!dependencies.isCurrent(intent)) return false;
  await dependencies.route(id);
  return true;
}

/** Capture menu-action scope through core before the shell-owned popup signal. */
export async function openContextMenuAfterCursorPlacement(
  intent: ContextMenuIntent,
  dependencies: ContextMenuOpenDependencies,
): Promise<boolean> {
  if (dependencies.prepareScope != null) {
    const scope = await dependencies.prepareScope(intent);
    if (scope == null) return false;
    if (!dependencies.isCurrent(intent)) return false;
    dependencies.publishOpen({ ...intent, scope });
    return true;
  }
  if (dependencies.placeCursor == null) return false;
  if (!(await dependencies.placeCursor(intent.side, intent.index))) return false;
  if (!dependencies.isCurrent(intent)) return false;
  dependencies.publishOpen(intent);
  return true;
}

interface KeyboardContextMenuTarget {
  source?: FileSource;
  side: PaneSide;
  tab: number;
  windowOffset: number;
  renderedRowCount: number;
  cursorIndex: number | null | undefined;
  origin: HTMLElement;
  rowForIndex: (index: number) => HTMLElement | null;
}

/** Build a keyboard-open intent only from the bounded window's core cursor. */
export function deriveKeyboardContextMenuIntent(
  target: KeyboardContextMenuTarget,
): ContextMenuIntent | null {
  const { cursorIndex } = target;
  if (
    cursorIndex == null ||
    cursorIndex < target.windowOffset ||
    cursorIndex >= target.windowOffset + target.renderedRowCount
  ) {
    return null;
  }
  const row = target.rowForIndex(cursorIndex);
  if (row == null) return null;
  const bounds = row.getBoundingClientRect();
  return {
    ...(target.source === undefined ? {} : {source: {...target.source, fallback_index: cursorIndex}}),
    side: target.side,
    tab: target.tab,
    index: cursorIndex,
    anchor: { x: bounds.left, y: bounds.bottom },
    excludeRect: [bounds.left, bounds.top, bounds.right, bounds.bottom],
    origin: target.origin,
    invocation: "keyboard",
  };
}

/**
 * Run row-menu opens one at a time (UX-15b). A right-click publishes on the
 * button press and again from the native `contextmenu` event that follows the
 * button release on Windows. In the inactive pane both opens read the old
 * active side and each sent the `panel.switch` toggle, so the second switched
 * straight back and neither menu opened. Chained, the second open sees the
 * pane the first one activated and only re-captures the same row.
 */
export function serializeContextMenuOpens(
  open: (intent: ContextMenuIntent) => Promise<boolean>,
): (intent: ContextMenuIntent) => Promise<boolean> {
  let tail: Promise<unknown> = Promise.resolve();
  return (intent) => {
    const run = tail.then(() => open(intent), () => open(intent));
    tail = run.catch(() => undefined);
    return run;
  };
}

/** Keep the row target live until its action settles, or release it on dismissal. */
export function createContextMenuDismissal(release: (token: number) => Promise<unknown>) {
  const handled = new WeakSet<ContextMenuIntent>();
  return {
    async activate(intent: ContextMenuIntent, action: () => Promise<boolean>): Promise<boolean> {
      if (handled.has(intent)) return false;
      handled.add(intent);
      try {
        return await action();
      } finally {
        if (intent.scope != null) {
          await release(intent.scope.token).catch(() => undefined);
        }
      }
    },
    /** True when a release was sent. */
    dismissed(intent: ContextMenuIntent): boolean {
      if (handled.has(intent) || intent.scope == null) return false;
      handled.add(intent);
      void release(intent.scope.token).catch(() => undefined);
      return true;
    },
  };
}
