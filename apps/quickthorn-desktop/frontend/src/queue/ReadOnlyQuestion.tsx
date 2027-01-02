import { For, Show, createMemo } from "solid-js";
import type { DecisionAvailability, JobInfo, ReadOnlyDecision } from "../generated/api";
import { displayPath } from "../nativePath";
import { readOnlyOf } from "./conflict";
import { createQuestionAnswer } from "./questionAnswer";

const ACTIONS: { id: string; label: string; decision: ReadOnlyDecision; all: boolean }[] = [
  { id: "Delete", label: "Delete", decision: "Delete", all: false },
  { id: "DeleteAll", label: "Delete all read-only", decision: "Delete", all: true },
  { id: "Skip", label: "Skip", decision: "Skip", all: false },
  { id: "SkipAll", label: "Skip all read-only", decision: "Skip", all: true },
];
const unavailableReason = (choice: DecisionAvailability) =>
  typeof choice === "object" ? choice.Unavailable.reason : undefined;

/** Both the automatic card and user-opened details answer the displayed question. */
export function ReadOnlyQuestion(props: {
  job: JobInfo;
  onResolve?: (decision: ReadOnlyDecision, applyToAll: boolean, observed: JobInfo) => Promise<void>;
  onCancel?: (observed: JobInfo) => Promise<void>;
  onPending?: () => void;
}) {
  const observation = createMemo(() => props.job.state === "AwaitingDecision" && readOnlyOf(props.job) ? props.job : null,
    null, { equals: (a, b) => JSON.stringify([a?.id, a?.generation, a?.decisions]) === JSON.stringify([b?.id, b?.generation, b?.decisions]) });
  return <Show when={observation()} keyed>{(job) => {
    const question = readOnlyOf(job)!;
    const choices = question.decisions;
    const { busy, error, run } = createQuestionAnswer(props.onPending);
    const offered = ACTIONS.filter((action) => props.onResolve && choices[action.decision === "Delete" ? "delete" : "skip"] === "Available");
    const kind = question.is_dir ? "folder" : "file";
    return <section aria-label="Read-only item" class="conflict-card__failure">
      <p class="conflict-card__body">This {kind} is read-only.</p>
      <p class="collision-comparison__path">{displayPath(question.path)}</p>
      <For each={[["Delete", choices.delete], ["Skip", choices.skip]] as const}>{([label, choice]) =>
        <Show when={unavailableReason(choice)}>{(reason) => <p class="conflict-card__body">{label}: {reason()}</p>}</Show>
      }</For>
      <div class="conflict-card__decisions">
        <For each={offered}>{(action) =>
          <button type="button" class="conflict-card__btn" data-decision={action.id} data-skip-all={action.id === "SkipAll" ? "" : undefined}
            disabled={busy()} aria-busy={busy()} onClick={() => void run(() => props.onResolve!(action.decision, action.all, job))}>{action.label}</button>
        }</For>
        <Show when={props.onCancel}>
          <button type="button" class="conflict-card__btn" data-decision="Cancel" disabled={busy()}
            onClick={() => void run(() => props.onCancel!(job))}>Cancel</button>
        </Show>
      </div>
      <Show when={error()}>{(text) => <p class="conflict-card__body" role="alert">{text()}</p>}</Show>
    </section>;
  }}</Show>;
}
