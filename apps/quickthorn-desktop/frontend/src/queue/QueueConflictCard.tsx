import type { JobInfo } from "../generated/api";
import { ConflictCard } from "./ConflictCard";
import type { QueueStore } from "./store";

/** Shell wiring for the rendered observation and the ordinary queue dispatcher. */
export function QueueConflictCard(props: { job: JobInfo | null | undefined; queue: QueueStore }) {
  return (
    <ConflictCard
      job={props.job}
      onDismiss={() => props.queue.dismissConflict()}
      onResolve={(decision, applyToAll, observed) => props.queue.resolveConflict(observed.id, decision, applyToAll, observed.generation)}
      onResolveNamed={(name, observed) => props.queue.resolveConflictNamed(observed.id, name, observed.generation)}
      onElevate={props.queue.requestElevation}
      onResolveFailure={(decision, observed) => props.queue.resolveFailure(observed.id, decision, observed.generation)}
      onResolveReadOnly={(decision, applyToAll, observed) => props.queue.resolveReadOnly(observed.id, decision, applyToAll, observed.generation)}
      onCancel={(observed) => props.queue.cancelJob(observed.id)}
    />
  );
}
