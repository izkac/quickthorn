import type { QueueDispatchFn } from "./store";
/**
 * Hybrid conflict card — one focused park at a time.
 * Dismiss sends no ResolveConflict; decisions + apply-to-all do.
 */
import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";

import type { ConflictDecision, FailureDecision, JobInfo, ReadOnlyDecision } from "../generated/api";
import { claimsBrowserAccelerator } from "../keys/keyboardRoute";
import { conflictQuestionOpen, formatConflictBody, readOnlyOf } from "./conflict";
import { CollisionComparison } from "./CollisionComparison";
import { FailureQuestion } from "./FailureQuestion";
import { ReadOnlyQuestion } from "./ReadOnlyQuestion";

const DECISIONS: ConflictDecision[] = ["Skip", "Overwrite", "OverwriteOlder", "Rename", "Fail"];
const LABELS: Record<ConflictDecision, string> = { Skip: "Skip", Overwrite: "Overwrite", OverwriteOlder: "Overwrite older", Rename: "Rename automatically", Fail: "Leave as error" };
const ANSWER_KEYS: Record<string, string> = { e: "RetryElevated", s: "Skip", o: "Overwrite", u: "OverwriteOlder", r: "Rename", f: "Fail", a: "SkipAll", n: "Name" };
const CHOICE_LABELS: Record<string, string> = { skip: "Skip", overwrite: "Overwrite", overwrite_older: "Overwrite older", rename: "Rename automatically", fail: "Leave as error", supplied_name: "Use another name" };

export interface ConflictCardProps {
  job: JobInfo | null | undefined;
  onDismiss: () => void;
  onResolve: (decision: ConflictDecision, applyToAll: boolean, observed: JobInfo) => void | Promise<void>;
  onResolveNamed?: (name: string, observed: JobInfo) => Promise<void>;
  onElevate?: QueueDispatchFn;
  onResolveFailure?: (decision: FailureDecision, observed: JobInfo) => Promise<void>;
  onResolveReadOnly?: (decision: ReadOnlyDecision, applyToAll: boolean, observed: JobInfo) => Promise<void>;
  onCancel?: (observed: JobInfo) => Promise<void>;
}

export function ConflictCard(props: ConflictCardProps) {
  // Keep the return target across replacement questions. A button from the
  // previous question is disconnected when the next question closes.
  let returnFocus: HTMLElement | undefined;
  // Poll responses are new objects. Only a different question owns a new form.
  const observation = createMemo(() => conflictQuestionOpen(props.job) ? props.job : null,
    null, { equals: (a, b) => JSON.stringify([a?.id, a?.generation, a?.parked_on, a?.parked_failure, a?.decisions]) === JSON.stringify([b?.id, b?.generation, b?.parked_on, b?.parked_failure, b?.decisions]) });

  return (
    <Show when={observation()} keyed>
      {(job) => {
        let card: HTMLDivElement | undefined;
        let ownedFocus = false;
        let transferObserver: MutationObserver | undefined;
        const active = document.activeElement;
        if (active instanceof HTMLElement && active !== document.body && !active.closest(".conflict-card")) returnFocus = active;
        const focusDefault = () => {
          if (card?.isConnected && !document.querySelector("dialog[open]")) {
            (card.querySelector<HTMLElement>('[data-decision="Skip"]:not(:disabled)') ?? card).focus();
          }
        };
        onMount(() => queueMicrotask(() => {
          const dialog = document.querySelector("dialog[open]");
          if (!dialog) { focusDefault(); return; }
          if (!dialog.matches(".transfer-request")) return;
          // A small job can park before its opening transfer dialog unmounts.
          // Let that dialog close and restore pane focus before taking over.
          transferObserver = new MutationObserver(() => {
            if (dialog.isConnected && dialog.hasAttribute("open")) return;
            transferObserver?.disconnect();
            queueMicrotask(() => {
              const active = document.activeElement;
              if (active instanceof HTMLElement && active !== document.body && !active.closest("dialog, .conflict-card")) returnFocus = active;
              focusDefault();
            });
          });
          transferObserver.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["open"] });
        }));
        onCleanup(() => {
          transferObserver?.disconnect();
          const previousFocus = returnFocus;
          const owned = ownedFocus && (document.activeElement === document.body || card?.contains(document.activeElement));
          queueMicrotask(() => {
            if (owned && previousFocus instanceof HTMLElement && previousFocus.isConnected
              && (document.activeElement === document.body || card?.contains(document.activeElement))) previousFocus.focus();
          });
        });
        const [applyToAll, setApplyToAll] = createSignal(false);
        const [naming, setNaming] = createSignal(false);
        const [name, setName] = createSignal("");
        const [busy, setBusy] = createSignal(false);
        const [error, setError] = createSignal<string>();
        const collision = () => job.parked_on;
        const choices = job.decisions && "Collision" in job.decisions ? job.decisions.Collision : undefined;
        const available = (decision: ConflictDecision) => !choices ? decision !== "OverwriteOlder"
          : choices[decision === "OverwriteOlder" ? "overwrite_older" : decision.toLowerCase() as "skip" | "overwrite" | "rename" | "fail"] === "Available";
        function keepFocusWhilePending() {
          if (card?.contains(document.activeElement)) card.focus();
        }
        async function useName() {
          if (busy() || !name() || !props.onResolveNamed) return;
          keepFocusWhilePending();
          setBusy(true); setError(undefined);
          try { await props.onResolveNamed(name(), job); }
          catch (err) { setError(err instanceof Error ? err.message : String(err)); }
          finally { setBusy(false); }
        }
        async function useDecision(decision: ConflictDecision, all = applyToAll()) {
          if (busy()) return;
          keepFocusWhilePending();
          setBusy(true); setError(undefined);
          try { await props.onResolve(decision, all, job); }
          catch (err) { setError(err instanceof Error ? err.message : String(err)); }
          finally { setBusy(false); }
        }
        function onCardKey(e: KeyboardEvent, root: HTMLElement) {
          e.stopPropagation();
          if (claimsBrowserAccelerator(e)) e.preventDefault();
          if (e.isComposing) return;
          if (e.key === "Escape") { e.preventDefault(); props.onDismiss(); return; }
          if (e.key === "Tab") {
            const controls = [...root.querySelectorAll<HTMLElement>('button, input, [tabindex]')]
              .filter(control => control.tabIndex >= 0 && !control.matches(":disabled"));
            const first = controls[0]; const last = controls.at(-1);
            if (e.shiftKey ? document.activeElement === first : document.activeElement === last) {
              e.preventDefault(); (e.shiftKey ? last : first)?.focus();
            }
            return;
          }
          if (e.target instanceof HTMLInputElement && e.target.type !== "checkbox") return;
          if (e.repeat || e.ctrlKey || e.altKey || e.metaKey || naming()) return;
          const answer = ANSWER_KEYS[e.key.toLowerCase()];
          if (answer) {
            const selector = answer === "SkipAll" ? '[data-skip-all]' : answer === "Name" ? '[data-name-choice]' : `[data-decision="${answer}"]`;
            const button = root.querySelector<HTMLButtonElement>(selector);
            if (button && !button.disabled) { e.preventDefault(); button.click(); }
          }
        }
        // UX-05: while the question is open it owns the keyboard. Workspace
        // chords are gated in the shell (`conflictOpen`); a key pressed with
        // focus outside the card (after a click on a pane) is brought back
        // here, so the answer letters and Esc keep working.
        onMount(() => {
          const redirect = (e: KeyboardEvent) => {
            if (card == null || card.contains(e.target as Node) || document.querySelector("dialog[open]")) return;
            if (e.target instanceof HTMLElement && e.target.closest("input, textarea, select, [contenteditable]")) return;
            focusDefault();
            if (!card.contains(document.activeElement)) return;
            if (e.key === "Tab") { e.preventDefault(); e.stopPropagation(); return; }
            if (e.key === "Enter") {
              // Native activation still targets the pane that received keydown.
              e.preventDefault();
              e.stopPropagation();
              const button = document.activeElement;
              if (!e.repeat && !e.isComposing && !e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey &&
                  button instanceof HTMLButtonElement && button.dataset.decision === "Skip") button.click();
              return;
            }
            onCardKey(e, card);
          };
          window.addEventListener("keydown", redirect, true);
          onCleanup(() => window.removeEventListener("keydown", redirect, true));
        });
        const readOnly = readOnlyOf(job) !== undefined;
        const kind = job.parked_failure ? "Failure" : readOnly ? "Read-only" : "Conflict";
        return (
          <div
            class="conflict-card"
            ref={card}
            tabindex="-1"
            role="dialog"
            aria-modal="false"
            aria-label={`${kind} decision`}
            data-job-id={job.id}
            onFocusIn={() => { ownedFocus = true; }}
            onFocusOut={event => {
              // Disabling a pending button may drop focus to body. A real
              // move to another control gives ownership away immediately.
              if (event.relatedTarget instanceof Node && !card?.contains(event.relatedTarget)) ownedFocus = false;
            }}
            onKeyDown={(e) => onCardKey(e, e.currentTarget)}
          >
            <header class="conflict-card__header">
              <h2 class="conflict-card__title">{kind} — job #{job.id}</h2>
              <button
                type="button"
                class="conflict-card__dismiss"
                aria-label="Dismiss conflict card"
                onClick={() => props.onDismiss()}
              >
                Dismiss
              </button>
            </header>
            <Show when={!readOnly} fallback={<>
              <ReadOnlyQuestion job={job} onResolve={props.onResolveReadOnly} onCancel={props.onCancel} onPending={keepFocusWhilePending} />
              <p class="conflict-card__body">{readOnlyOf(job)?.decisions.skip === "Available" ? "S Skip · A Skip all · " : ""}Esc Dismiss</p>
            </>}>
            <Show when={job.parked_failure} fallback={<>
            <p class="conflict-card__body">{formatConflictBody(collision())}</p>
            <Show when={collision()}>{(facts) => <CollisionComparison collision={facts()} compact />}</Show>
            <For each={choices ? Object.entries(choices) : []}>{([decision, choice]) =>
              <Show when={choice !== "Available"}>
                <p class="conflict-card__body">{CHOICE_LABELS[decision] ?? decision}: {choice != null && typeof choice === "object" ? choice.Unavailable.reason : "Unavailable"}</p>
              </Show>
            }</For>
            <Show when={naming()} fallback={<>
            <label class="conflict-card__apply">
              <input
                type="checkbox"
                checked={applyToAll()}
                disabled={busy()}
                onChange={(e) => setApplyToAll(e.currentTarget.checked)}
              />
              Apply to all remaining in this job
            </label>
            <div class="conflict-card__decisions">
              <For each={DECISIONS.filter(available)}>
                {(decision) => (
                  <button
                    type="button"
                    class="conflict-card__btn"
                    data-decision={decision}
                    disabled={busy()}
                    aria-busy={busy()}
                    onClick={() => void useDecision(decision)}
                  >
                    {LABELS[decision]}
                  </button>
                )}
              </For>
              <Show when={available("Skip")}>
                <button type="button" class="conflict-card__btn" data-skip-all disabled={busy()} onClick={() => void useDecision("Skip", true)}>Skip all</button>
              </Show>
              <Show when={choices?.supplied_name === "Available" && props.onResolveNamed}>
                <button type="button" class="conflict-card__btn" data-name-choice disabled={busy()} onClick={() => { setApplyToAll(false); setNaming(true); }}>Use another name</button>
              </Show>
            </div>
            <p class="conflict-card__body">
              {[
                available("Skip") ? "S Skip · A Skip all" : null,
                available("Overwrite") ? "O Overwrite" : null,
                available("OverwriteOlder") ? "U Overwrite older" : null,
                available("Rename") ? "R Rename" : null,
                choices?.supplied_name === "Available" && props.onResolveNamed ? "N Name" : null,
                available("Fail") ? "F Leave as error" : null,
                "Esc Dismiss",
              ].filter((part): part is string => part != null).join(" · ")}
            </p>
            </>}>
              <label class="conflict-card__name">Replacement name
                <input class="name-prompt__input" aria-label="Replacement name" value={name()} disabled={busy()}
                  ref={(input) => queueMicrotask(() => { if (input.isConnected) input.focus(); })}
                  onInput={(e) => setName(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") { e.preventDefault(); if (!e.isComposing && !e.repeat) void useName(); }
                  }} />
              </label>
              <div class="conflict-card__decisions">
                <button type="button" class="conflict-card__btn" disabled={busy() || !name()} aria-busy={busy()} onClick={() => void useName()}>Use name</button>
                <button type="button" class="conflict-card__btn" disabled={busy()} onClick={() => { setNaming(false); setError(undefined); }}>Other choices</button>
              </div>
            </Show>
            <Show when={error()}>{(text) => <p class="conflict-card__body" role="alert">{text()}</p>}</Show>
            </>}>
              <FailureQuestion onElevate={props.onElevate} job={job} onResolve={props.onResolveFailure} onPending={keepFocusWhilePending} />
            </Show>
            </Show>
          </div>
        );
      }}
    </Show>
  );
}
