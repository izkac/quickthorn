import type { TransferIntent, TransferOutcome } from "../coreCommandGateway";
import {
  beginDrag,
  clearDrag,
  decideDrop,
  type DragDropState,
  type DragOperation,
  type DragSource,
  type DropRequest,
} from "./dragDrop";
import type { DropTargetFeedback } from "./dropTargetFeedback";

export interface DragFeedback {
  pane: DropRequest["pane"];
  effect: "copy" | "move";
}

export interface DragDropOrchestratorOptions {
  state: () => DragDropState;
  setState: (state: DragDropState) => void;
  /** Asks first when `ui.confirm_drop` is on; absent or null means go ahead. */
  confirm?: (operation: DragOperation) => Promise<boolean> | null;
  transfer: (intent: TransferIntent) => Promise<TransferOutcome>;
  refreshWorkspace: TransferIntent["refreshWorkspace"];
  publishFeedback: (feedback: DragFeedback | null) => void;
  /** The exact target and effect a drop would submit, cleared with the feedback. */
  publishTarget?: (target: DropTargetFeedback | null) => void;
  onExecuted: (id: "file.copy" | "file.move") => void;
  onError: (message: string) => void;
}

export type DropOutcome = "executed" | "refused" | "failed";

/** Shell-owned native drag lifecycle; file meaning remains in core. */
export function createDragDropOrchestrator(options: DragDropOrchestratorOptions) {
  let feedback: DragFeedback | null = null;
  let destination: Pick<DropRequest, "pane" | "tab"> | null = null;

  const publish = (next: DragFeedback | null, target: DropTargetFeedback | null = null) => {
    feedback = next;
    options.publishFeedback(next);
    options.publishTarget?.(next == null ? null : target);
  };

  const clear = (terminal: "drop" | "end" | "cancel" | "refuse" | "failure") => {
    options.setState(clearDrag(options.state(), terminal));
    destination = null;
    publish(null);
  };

  return {
    start(source: DragSource) {
      destination = null;
      options.setState(beginDrag(options.state(), source));
      publish(null);
    },

    over(request: DropRequest): DragFeedback | null {
      const operation = decideDrop(options.state(), request);
      if (operation == null) {
        publish(null);
        return null;
      }
      destination ??= { pane: request.pane, tab: request.tab };
      if (destination.pane !== request.pane || destination.tab !== request.tab) {
        publish(null);
        return null;
      }
      const next = { pane: operation.destinationPane, effect: operation.effect };
      // The target is the operation a drop here would transfer, not a guess.
      publish(next, {
        pane: operation.destinationPane,
        tab: operation.destinationTab,
        effect: operation.effect,
        destination: operation.destination ?? null,
      });
      return next;
    },

    leave(pane: DropRequest["pane"]) {
      if (feedback?.pane === pane) publish(null);
    },

    end() {
      clear("end");
    },

    cancel() {
      clear("cancel");
    },

    async drop(request: DropRequest): Promise<DropOutcome> {
      if (
        destination != null
        && (destination.pane !== request.pane || destination.tab !== request.tab)
      ) {
        clear("refuse");
        return "refused";
      }
      const operation = decideDrop(options.state(), request);
      if (operation == null) {
        clear("refuse");
        return "refused";
      }

      // The native lifecycle is terminal as soon as this accepted drop is
      // captured. Do not let this transfer's later settlement clear a newer
      // drag that may start while the gateway unit is still pending.
      clear("drop");
      const question = options.confirm?.(operation);
      if (question != null && !(await question)) return "refused";
      try {
        const outcome = await options.transfer({
          ...operation,
          refreshWorkspace: options.refreshWorkspace,
        });
        if (outcome === "stale") {
          return "refused";
        }
        options.onExecuted(operation.effect === "copy" ? "file.copy" : "file.move");
        return "executed";
      } catch (error) {
        options.onError(error instanceof Error ? error.message : String(error));
        return "failed";
      }
    },
  };
}
