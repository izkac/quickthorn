import type { FileDestination, FileSource, ProviderKind } from "../generated/api";
import type { DragFeedback } from "./dragDropOrchestrator";
import type { DropTargetFeedback } from "./dropTargetFeedback";
import type { FavoriteDropTarget, ShellDropTarget } from "./favoriteDropTargets";

export interface NativeDragEvent {
  id: number;
  kind: "over" | "drop" | "leave" | "end" | "error";
  x: number;
  y: number;
  withinQuickthorn: boolean;
  sourcePane: "left" | "right" | null;
  shift: boolean;
  ctrl: boolean;
  /** Set by the native adapter only for its actual retained outgoing source. */
  recorded?: boolean;
  paths?: string[];
  error?: string;
}
interface Dependencies {
  prepare: (source: FileSource) => Promise<number>;
  start: (id: number, x: number, y: number) => Promise<void>;
  cancel: (id: number) => Promise<void>;
  finish: (id: number, accepted: boolean) => Promise<void>;
  /** Asks first when `ui.confirm_drop` is on; absent or null means go ahead. */
  confirm?: (destination: FileDestination, paths: string[], move: boolean) => Promise<boolean> | null;
  importFiles: (destination: FileDestination, paths: string[], move: boolean) => Promise<number>;
  feedback: (feedback: DragFeedback | null) => void;
  /** The exact target and effect a drop would import into, cleared with the feedback. */
  target?: (target: DropTargetFeedback | null) => void;
  message: (message: string) => void;
  accepted: (job: number) => void;
  sourceEnded?: () => void;
  /** A drop landed on a pane (once per drop, before importing). */
  dropped?: () => void;
  favoriteHover?: (event: NativeDragEvent, target: FavoriteDropTarget | null) => void;
  /** Owns the native handoff. Capture menu data synchronously: favoriteEnd
   * clears only drag UI immediately after dispatch, before this promise settles. */
  favoriteDrop?: (event: NativeDragEvent, target: FavoriteDropTarget) => Promise<void> | void;
  favoriteEnd?: () => void;
}
/** Native waits never occupy the workspace command queue. */
export class NativeDragController {
  #gesture = 0;
  #session: {id: number; destinations: Partial<Record<"left" | "right", FileDestination>>} | null = null;
  #terminal = 0;
  #disposed = false;
  #sourceId: number | null = null;
  constructor(private readonly deps: Dependencies) {}
  begin(source: FileSource, kind: ProviderKind, x: number, y: number): boolean {
    if (this.#disposed || !["Local", "System", "Network"].includes(kind)) return false;
    const gesture = ++this.#gesture;
    this.#sourceId = null;
    void this.deps.prepare(source).then(async id => {
      if (gesture !== this.#gesture) { await this.deps.cancel(id); return; }
      this.#sourceId = id;
      try { await this.deps.start(id, x, y); }
      catch (error) { await this.deps.cancel(id); if (this.#sourceId === id) this.#sourceId = null; throw error; }
    }).catch(error => { if (gesture === this.#gesture) this.deps.message(String(error)); });
    return true;
  }
  #feedback(next: DragFeedback | null, target: DropTargetFeedback | null = null): void {
    this.deps.feedback(next);
    this.deps.target?.(next == null ? null : target);
  }
  releasePointer(): void { this.#gesture++; }
  dispose(): void {
    this.#disposed = true; this.releasePointer();
    if (this.#sourceId != null) void this.deps.cancel(this.#sourceId).catch(error => this.deps.message(String(error)));
    if (this.#session != null) void this.deps.finish(this.#session.id, false).catch(error => this.deps.message(String(error)));
    this.#sourceId = null; this.#session = null; this.deps.favoriteEnd?.();
  }
  async event(event: NativeDragEvent, hit: FileDestination | ShellDropTarget | null): Promise<void> {
    if ((event.kind === "end" || event.kind === "error") && this.#sourceId === event.id) {
      this.#sourceId = null;
      this.deps.sourceEnded?.();
    }
    if (this.#disposed || event.id <= this.#terminal || event.id < (this.#session?.id ?? 0)) return;
    const favorite = hit != null && "kind" in hit && hit.kind !== "pane" ? hit : null;
    let target = hit != null && "kind" in hit ? (hit.kind === "pane" ? hit.destination : null) : hit;
    if (event.kind === "drop" && favorite != null) {
      this.#terminal = event.id; this.#session = null; this.#feedback(null);
      try {
        let pending: Promise<void> | void;
        try {
          if (this.deps.favoriteDrop == null) throw new Error("Favorites drops are not available yet. Drop on a pane instead.");
          pending = this.deps.favoriteDrop(event, favorite);
        } finally { this.deps.favoriteEnd?.(); }
        await pending;
      } catch (error) {
        this.deps.message(String(error));
        await this.deps.finish(event.id, false).catch(error => this.deps.message(String(error)));
      }
      return;
    }
    if (event.kind === "over" && favorite != null) {
      if (this.#session?.id !== event.id) this.#session = {id: event.id, destinations: {}};
      this.#feedback(null); this.deps.favoriteHover?.(event, favorite); return;
    }
    if (event.kind === "over" || event.kind === "leave") this.deps.favoriteHover?.(event, null);
    if (event.kind === "drop" || event.kind === "end" || event.kind === "error") this.deps.favoriteEnd?.();
    if (event.kind === "error") {
      this.#terminal = event.id;
      this.#session = null;
      this.deps.message(event.error ?? "Native drag failed; try again.");
      this.#feedback(null);
      return;
    }
    if (event.kind === "leave") { this.#feedback(null); return; }
    if (event.kind === "end") {
      this.#terminal = event.id;
      if (this.#session?.id === event.id) this.#session = null;
      this.#feedback(null);
      return;
    }
    if (this.#session?.id !== event.id) this.#session = {id: event.id, destinations: {}};
    if (event.withinQuickthorn && target?.pane === event.sourcePane) target = null;
    if (target != null) this.#session.destinations[target.pane] ??= {...target};
    const captured = target == null ? null : this.#session.destinations[target.pane];
    const valid = captured != null && target != null && captured.pane === target.pane
      && captured.tab === target.tab && captured.path === target.path;
    const move = event.withinQuickthorn && event.shift && !event.ctrl;
    if (event.kind === "over") {
      const effect = move ? "move" : "copy";
      // The hovered target is what a drop now would import into.
      if (valid && target != null) this.#feedback({pane: captured.pane, effect}, {pane: captured.pane, tab: captured.tab, effect, destination: target});
      else this.#feedback(null);
      return;
    }
    this.#terminal = event.id;
    this.#session = null;
    this.#feedback(null);
    if (target != null) this.deps.dropped?.();
    let accepted = false, acknowledged = false;
    try {
      if (!valid || target == null || event.paths == null) throw new Error("The drop destination changed or is unavailable; drag again.");
      const question = this.deps.confirm?.(target, event.paths, move);
      if (question != null) {
        // The source must not wait for a person: Linux gives up after 15 s.
        acknowledged = true;
        await this.deps.finish(event.id, true).catch(error => this.deps.message(String(error)));
        if (!(await question)) return;
      }
      // The folder must be the one first captured for this pane; the target
      // itself is the drop-time one, so a hovered child row is honoured.
      const job = await this.deps.importFiles(target, event.paths, move);
      accepted = true;
      this.deps.accepted(job);
    } catch (error) { this.deps.message(String(error)); }
    finally { if (!acknowledged) await this.deps.finish(event.id, accepted).catch(error => this.deps.message(String(error))); }
  }
}
