import type { Command, FileDestination, FolderOpenContext, HotlistGoArgs, PaneSide, QueryResult, WorkspaceSnapshot } from "./generated/api";
import { sendCoreCommand } from "./coreCommandBridge";
import { trackStarting } from "./queue/starting";
import { query as queryCore } from "./api";
import { dockScope, sameDockScope, type DockScope } from "./commandDockScope";
import { TransferRequests, type TransferQuery } from "./transferRequest";

export type CommandSender = (command: Command) => Promise<QueryResult | null>;
export type AddressedOutcome = "published" | "superseded" | "stale";
export type TransferOutcome = "executed" | "stale";

export interface AddressedRefresh<C, W> {
  tab: number;
  chrome: C;
  window: W;
}

export interface AddressedCommand<C, W> {
  pane: PaneSide;
  tab: number;
  mutation: Command;
  refreshWorkspace: () => Promise<WorkspaceSnapshot>;
  refetch: () => Promise<AddressedRefresh<C, W>>;
  publish: (result: AddressedRefresh<C, W>) => void;
}

export interface TransferIntent {
  sourcePane: PaneSide;
  sourceTab: number;
  sourceIndex: number;
  sourceGeneration: number;
  destinationPane: PaneSide;
  destinationTab: number;
  effect: "copy" | "move";
  /** The captured drop target core resolves; omitted keeps the other pane's folder. */
  destination?: FileDestination;
  refreshWorkspace: () => Promise<WorkspaceSnapshot>;
}

/**
 * The workspace command exclusion domain. Public methods enqueue; the scoped
 * sender passed into a unit is deliberately private so an atomic unit cannot
 * re-enter its own queue and deadlock.
 */
export class CoreCommandGateway {
  #tail: Promise<void> = Promise.resolve();
  #tokens: Record<PaneSide, number> = { left: 0, right: 0 };
  #issuedCommandCount = 0;
  #isTrashRouteActive: () => boolean = () => false;
  #onKeymapOrTreeCommand: (() => void) | null = null;

  readonly transfers: TransferRequests;

  constructor(private readonly send: CommandSender, private readonly read: TransferQuery = queryCore) {
    this.transfers = new TransferRequests(read => this.capture(read), read, command => this.send(command));
  }

  /** Register a synchronous check for whether the active pane shows the Trash route. */
  setTrashRouteActiveCheck(check: () => boolean): void {
    this.#isTrashRouteActive = check;
  }

  /** Register a listener notified when a command may change keymap or folder-tree focus. */
  setKeymapInvalidationListener(listener: (() => void) | null): void {
    this.#onKeymapOrTreeCommand = listener;
  }

  /** Read-only count of commands that reached the serialized sender. */
  get issuedCommandCount(): number {
    return this.#issuedCommandCount;
  }

  /** Wait until the queue stays empty, including work added while waiting. */
  async awaitIdle(): Promise<void> {
    let observed: Promise<void>;
    do {
      observed = this.#tail;
      await observed;
    } while (observed !== this.#tail);
  }

  /** A bounded coherent core read ordered with commands; never pass native I/O here. */
  capture<T>(read: () => Promise<T>): Promise<T> {
    return this.#enqueue(() => read());
  }

  dispatch(command: Command): Promise<QueryResult | null> {
    // Retirement must reach core while an off-lock command is awaiting I/O.
    if (typeof command !== "string" && "Execute" in command && command.Execute.id === "folders.cancel") {
      this.#issuedCommandCount += 1;
      return this.send(command);
    }
    return this.#enqueue((raw) => raw(command));
  }

  /** Validate a dock intent in the same queue turn as its mutation. */
  dispatchDock(scope: DockScope, command: Command, current: () => boolean): Promise<QueryResult | null> {
    return this.#enqueue(async raw => {
      if (!current()) return null;
      const snapshot = await this.read("Workspace");
      if (!("Workspace" in snapshot) || !sameDockScope(scope, dockScope(snapshot.Workspace))) {
        throw new Error("The active folder changed. Review the command and try again.");
      }
      return current() ? raw(command) : null;
    });
  }

  /** Keep a favorite replacement's new binding and old reset in one queue turn. */
  rebindFavoriteShortcut(chord: string, id: string, previousChord?: string): Promise<{ resetError: string | null }> {
    return this.#enqueue(async raw => {
      const result = await raw({ RebindKey: { chord, command: "hotlist.go", args: { id } } });
      if (!result || !("KeymapRebound" in result)) throw new Error("Expected a persisted shortcut receipt.");
      if (previousChord && previousChord !== chord) {
        try { await raw({ ResetKeymap: { chord: previousChord } }); }
        catch (error) { return { resetError: error instanceof Error ? error.message : String(error) }; }
      }
      return { resetError: null };
    });
  }

  executeComparisonControl(
    session: number,
    id: "compare.cancel" | "sync.cancel" | "sync.preview" | "sync.set_action",
    args?: Record<string, unknown>,
  ): Promise<QueryResult | null> {
    return this.#enqueue(async raw => {
      const range = { offset: 0, len: 0 };
      const result = await this.read(id === "compare.cancel" ? { DiffWindow: range } : { SyncWindow: range });
      const active = "DiffWindow" in result ? result.DiffWindow : "SyncWindow" in result ? result.SyncWindow : undefined;
      if (active?.session !== session) throw new Error("The comparison changed.");
      return raw({ Execute: { id, ...(args === undefined ? {} : { args }) } });
    });
  }

  applyReviewedSync(session: number, digest: string): Promise<QueryResult | null> {
    return this.#enqueue(async raw => {
      const result = await this.read({ SyncWindow: { offset: 0, len: 0 } });
      if (!("SyncWindow" in result) || result.SyncWindow.session !== session ||
          result.SyncWindow.plan_status !== "previewed" || result.SyncWindow.preview?.plan_digest !== digest) {
        throw new Error("The comparison changed. Review a new preview.");
      }
      return raw({ Execute: { id: "sync.apply", args: { plan_digest: digest } } });
    });
  }

  execute(id: string, args?: unknown, bindingChord?: string): Promise<QueryResult | null> {
    const record = typeof args === "object" && args !== null ? args as Record<string, unknown> : undefined;
    if ((id === "file.copy" || id === "file.move") && record?.destination == null) {
      if (id === "file.move" && this.#isTrashRouteActive()) {
        return trackStarting(id, this.dispatch({
          Execute: {
            id,
            ...(args === undefined ? {} : { args: args as Record<string, unknown> }),
            ...(bindingChord === undefined ? {} : { binding_chord: bindingChord }),
          },
        }));
      }
      return this.transfers.open(id === "file.copy" ? "Copy" : "Move");
    }
    if (id === "file.copy_same_folder") return this.transfers.open("Copy", true);
    return trackStarting(id, this.dispatch({ Execute: {
      id,
      // Execute's Value wire accepts arbitrary JSON, including invalid values
      // returned by an opaque user binding. Preserve it for core's validator;
      // the schema generator currently describes Value as an object.
      ...(args === undefined ? {} : { args: args as Record<string, unknown> }),
      ...(bindingChord === undefined ? {} : { binding_chord: bindingChord }),
    } }));
  }

  /** Pack resolves its inputs at submission. Validate and submit in one queue turn. */
  executeContextPack(token: number, args: Record<string, unknown>): Promise<QueryResult | null> {
    return trackStarting("file.pack", this.#enqueue(async raw => {
      await raw({ Execute: { id: "select.context_validate", args: { token } } });
      return raw({ Execute: { id: "file.pack", args } });
    }));
  }

  /** Observe the invoking pane and dispatch the original binding in one queue turn.
   * Core still captures omitted context itself. This observation is UI-only;
   * it never rewrites binding arguments or reconstructs a relocation offer. */
  favoriteActivation(args: HotlistGoArgs, bindingChord?: string): Promise<{ response: QueryResult | null; context: FolderOpenContext }> {
    return this.#enqueue(async raw => {
      let context = args.context;
      if (!context) {
        const result = await this.read({ FolderContext: {} });
        if (!("FolderContext" in result)) throw new Error("Expected a FolderContext result");
        context = result.FolderContext;
      }
      const response = await raw({ Execute: { id: "hotlist.go", args: args as Record<string, unknown>, ...(bindingChord === undefined ? {} : { binding_chord: bindingChord }) } });
      return { response, context };
    });
  }

  addressed<C, W>(intent: AddressedCommand<C, W>): Promise<AddressedOutcome> {
    const token = ++this.#tokens[intent.pane];
    return this.#enqueue(async (raw) => {
      await raw({ Execute: { id: "tab.activate", args: { tab: intent.tab } } });
      const workspace = await intent.refreshWorkspace();
      if (
        workspace.active_side !== intent.pane
        || activeTab(workspace, intent.pane) !== intent.tab
      ) {
        return "stale";
      }
      if (this.#tokens[intent.pane] !== token) return "superseded";

      await raw(intent.mutation);
      const result = await intent.refetch();
      if (this.#tokens[intent.pane] !== token) return "superseded";
      if (result.tab !== intent.tab) return "stale";
      intent.publish(result);
      return "published";
    });
  }

  /**
   * One pane action whose mutation names its own tab (core resolves the id)
   * and must NOT activate it first — unlike {@link addressed}. Closing an
   * inactive pane's find results is the case: activation would move
   * active-pane focus. The mutation runs first; a refusal rejects the unit
   * and nothing is published. After core accepts, the refresh is published
   * only while the pane still shows `tab` and no later action on this pane
   * superseded it. Callers build `mutation` from the tab they captured, so a
   * pane that changes tabs while this waits in the queue cannot retarget it.
   */
  tabAddressed<C, W>(intent: AddressedCommand<C, W>): Promise<AddressedOutcome> {
    const token = ++this.#tokens[intent.pane];
    return this.#enqueue(async (raw) => {
      await raw(intent.mutation);
      const workspace = await intent.refreshWorkspace();
      if (activeTab(workspace, intent.pane) !== intent.tab) return "stale";
      if (this.#tokens[intent.pane] !== token) return "superseded";
      const result = await intent.refetch();
      if (this.#tokens[intent.pane] !== token) return "superseded";
      if (result.tab !== intent.tab) return "stale";
      intent.publish(result);
      return "published";
    });
  }

  transfer(intent: TransferIntent): Promise<TransferOutcome> {
    return trackStarting(intent.effect === "copy" ? "file.copy" : "file.move", this.#enqueue(async (raw) => {
      if (intent.sourcePane === intent.destinationPane) return "stale";
      if (
        intent.destination != null
        && (intent.destination.pane !== intent.destinationPane
          || intent.destination.tab !== intent.destinationTab)
      ) {
        return "stale";
      }

      const beforeActivation = await intent.refreshWorkspace();
      if (
        activeTab(beforeActivation, intent.sourcePane) !== intent.sourceTab
        || activeTab(beforeActivation, intent.destinationPane) !== intent.destinationTab
      ) {
        return "stale";
      }

      await raw({ Execute: { id: "tab.activate", args: { tab: intent.sourceTab } } });
      const afterActivation = await intent.refreshWorkspace();
      if (
        afterActivation.active_side !== intent.sourcePane
        || activeTab(afterActivation, intent.sourcePane) !== intent.sourceTab
        || activeTab(afterActivation, intent.destinationPane) !== intent.destinationTab
      ) {
        return "stale";
      }

      await raw({
        Execute: {
          id: "cursor.to",
          args: { index: intent.sourceIndex, generation: intent.sourceGeneration },
        },
      });
      await raw({
        Execute: {
          id: intent.effect === "copy" ? "file.copy" : "file.move",
          ...(intent.destination == null ? {} : { args: { destination: intent.destination } }),
        },
      });
      return "executed";
    }));
  }

  #enqueue<T>(unit: (raw: CommandSender) => Promise<T>): Promise<T> {
    const raw: CommandSender = (command) => {
      this.#issuedCommandCount += 1;
      if (!mayAffectChordResolution(command)) return this.send(command);
      this.#onKeymapOrTreeCommand?.();
      return this.send(command).finally(() => this.#onKeymapOrTreeCommand?.());
    };
    const run = this.#tail.then(() => unit(raw));
    this.#tail = run.then(() => undefined, () => undefined);
    return run;
  }
}

function mayAffectChordResolution(command: Command): boolean {
  if (typeof command === "string") return false;
  if (
    "RebindKey" in command
    || "UnbindKey" in command
    || "ResetKeymap" in command
    || "UpdateSettings" in command
    || "SetFolderTreeLayout" in command
  ) {
    return true;
  }
  if ("Execute" in command) {
    const id = command.Execute.id;
    return id.startsWith("tree.") || id.startsWith("hotlist.");
  }
  return false;
}

function activeTab(workspace: WorkspaceSnapshot, pane: PaneSide): number {
  return pane === "left" ? workspace.left.active_tab : workspace.right.active_tab;
}

/** The sole production, workspace-wide gateway instance. */
export const coreCommands = new CoreCommandGateway(sendCoreCommand);
export const dispatch = coreCommands.dispatch.bind(coreCommands);
export const rebindFavoriteShortcut = coreCommands.rebindFavoriteShortcut.bind(coreCommands);
export const execute = coreCommands.execute.bind(coreCommands);
export const executeComparisonControl = coreCommands.executeComparisonControl.bind(coreCommands);
export const applyReviewedSync = coreCommands.applyReviewedSync.bind(coreCommands);
export const executeFavoriteActivation = coreCommands.favoriteActivation.bind(coreCommands);
