import type { QueueDispatchFn } from "./store";
import { ElevationOffer } from "./ElevationOffer";
import { displayPath, displayPathText } from "../nativePath";
import { For, Show, createMemo } from "solid-js";
import { createQuestionAnswer } from "./questionAnswer";
import type { FailureDecision, JobInfo } from "../generated/api";

const ACTIONS: [FailureDecision, string, "retry" | "skip" | "skip_all" | "abort"][] = [
  ["Retry", "Retry this item", "retry"], ["Skip", "Skip this item", "skip"],
  ["SkipAll", "Skip remaining failures in this job", "skip_all"], ["Abort", "Abort job", "abort"],
];

/** Both the automatic card and user-opened details answer the displayed question. */
export function FailureQuestion(props: {
  job: JobInfo;
  onElevate?: QueueDispatchFn;
  onResolve?: (decision: FailureDecision, observed: JobInfo) => Promise<void>;
  onPending?: () => void;
}) {
  const observation = createMemo(() => props.job.state === "AwaitingDecision" && props.job.parked_failure ? props.job : null,
    null, { equals: (a, b) => JSON.stringify([a?.id, a?.generation, a?.parked_failure, a?.decisions]) === JSON.stringify([b?.id, b?.generation, b?.parked_failure, b?.decisions]) });
  return <Show when={observation()} keyed>{(job) => {
    const failure = job.parked_failure!;
    const choices = job.decisions && "Failure" in job.decisions ? job.decisions.Failure : undefined;
    const { busy, error, run } = createQuestionAnswer(props.onPending);
    return <section aria-label="Parked failure" class="conflict-card__failure">
      <p class="conflict-card__body">{displayPathText(failure.reason)}</p>
      <p class="collision-comparison__path">Source: {failure.source == null ? "Unavailable" : displayPath(failure.source)}</p>
      <p class="collision-comparison__path">Destination: {displayPath(failure.target)}</p>
      <For each={ACTIONS}>{([, label, key]) => <Show when={choices && choices[key] !== "Available"}>
        <p class="conflict-card__body">{label}: {typeof choices?.[key] === "object" ? (choices[key] as { Unavailable: { reason: string } }).Unavailable.reason : "Unavailable"}</p>
      </Show>}</For>
      <Show when={!choices}><p class="conflict-card__body">Decision availability is unavailable.</p></Show>
      <ElevationOffer job={job} dispatch={props.onElevate} facts={choices?.retry_elevated ? failure.elevation : undefined} />
      <div class="conflict-card__decisions">
        <For each={ACTIONS.filter(([, , key]) => choices?.[key] === "Available" && props.onResolve)}>{([decision, label]) =>
          <button type="button" class="conflict-card__btn" data-decision={decision} disabled={busy()} aria-busy={busy()} onClick={() => void run(() => props.onResolve!(decision, job))}>{label}</button>
        }</For>
      </div>
      <Show when={error()}>{(text) => <p class="conflict-card__body" role="alert">{text()}</p>}</Show>
    </section>;
  }}</Show>;
}
