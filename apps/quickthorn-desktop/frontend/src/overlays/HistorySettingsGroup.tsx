import { createSignal, Show } from "solid-js";
import {
  HISTORY_DEFAULTS, historyErrorMessage, isLowering, notANumberMessage, parseLimit, previewHistoryLimit,
  removalQuestion, saveHistoryLimit, savedMessage, storedValue, type HistoryField, type HistoryLimits,
} from "./historySettings";

interface Pending { field: HistoryField; value: number; removed: number }

/** Settings → General → History: how long and how many finished jobs History keeps. */
export function HistorySettingsGroup(props: { initial: HistoryLimits; onSaved?: () => void }) {
  const [stored, setStored] = createSignal(props.initial);
  /** The day count Forever returns to: the last stored non-zero value. */
  let lastDays = props.initial.keepDays || HISTORY_DEFAULTS.keepDays;
  const [daysText, setDaysText] = createSignal(String(lastDays));
  const [jobsText, setJobsText] = createSignal(String(props.initial.keepJobs));
  const [forever, setForever] = createSignal(props.initial.keepDays === 0);
  const [busy, setBusy] = createSignal(false);
  const [pending, setPending] = createSignal<Pending | null>(null);
  const [errors, setErrors] = createSignal<Record<HistoryField, string | null>>({ history_keep_days: null, history_keep_jobs: null });
  const [status, setStatus] = createSignal<string | null>(null);
  let daysInput: HTMLInputElement | undefined, jobsInput: HTMLInputElement | undefined, foreverInput: HTMLInputElement | undefined;

  const setError = (field: HistoryField, text: string | null) => setErrors(current => ({ ...current, [field]: text }));
  /** Show what the store holds. */
  function settle(limits: HistoryLimits) {
    setStored(limits);
    if (limits.keepDays !== 0) lastDays = limits.keepDays;
    setForever(limits.keepDays === 0);
    setDaysText(String(lastDays));
    setJobsText(String(limits.keepJobs));
  }
  function focusField(field: HistoryField) {
    const target = field === "history_keep_jobs" ? jobsInput : forever() ? foreverInput : daysInput;
    queueMicrotask(() => target?.focus());
  }

  async function save(field: HistoryField, value: number) {
    const { limits, update } = await saveHistoryLimit(field, value);
    settle(limits);
    setStatus(savedMessage(update));
    props.onSaved?.();
  }
  /** Raising saves at once; lowering asks core for the count first and asks the user when anything would go. */
  async function commit(field: HistoryField, value: number) {
    if (busy() || pending()) return;
    setError(field, null);
    setStatus(null);
    const from = storedValue(stored(), field);
    if (value === from) { settle(stored()); return; }
    setBusy(true);
    try {
      if (isLowering(field, from, value)) {
        const removed = await previewHistoryLimit(field, value);
        if (removed > 0) { setPending({ field, value, removed }); return; }
      }
      await save(field, value);
    } catch (err) {
      // The typed text stays for fixing; the switch shows what is stored.
      setError(field, historyErrorMessage(err));
      setForever(stored().keepDays === 0);
    } finally { setBusy(false); }
  }
  function commitText(field: HistoryField) {
    if (busy() || pending()) return;
    const value = parseLimit(field === "history_keep_days" ? daysText() : jobsText());
    if (value === null) { setError(field, notANumberMessage(field)); setStatus(null); return; }
    void commit(field, value);
  }
  function setForeverDraft(on: boolean) {
    if (busy() || pending()) { setForever(stored().keepDays === 0); return; }
    setForever(on);
    void commit("history_keep_days", on ? 0 : parseLimit(daysText()) ?? lastDays);
  }
  function reset(field: HistoryField) {
    if (field === "history_keep_days") { setForever(false); setDaysText(String(HISTORY_DEFAULTS.keepDays)); }
    else setJobsText(String(HISTORY_DEFAULTS.keepJobs));
    void commit(field, field === "history_keep_days" ? HISTORY_DEFAULTS.keepDays : HISTORY_DEFAULTS.keepJobs);
  }
  async function confirm() {
    const request = pending();
    if (!request || busy()) return;
    setBusy(true);
    try { await save(request.field, request.value); }
    catch (err) { setError(request.field, historyErrorMessage(err)); setForever(stored().keepDays === 0); }
    finally { setPending(null); setBusy(false); focusField(request.field); }
  }
  function cancel() {
    const request = pending();
    if (!request) return;
    setPending(null);
    settle(stored());
    focusField(request.field);
  }
  const onEnter = (field: HistoryField) => (event: KeyboardEvent) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    commitText(field);
  };

  return <div class="history-settings" data-testid="history-settings">
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="history-keep-days">Keep history for</label>
        <p class="appearance-choice__help" id="history-keep-days-help">
          Finished jobs older than this are removed from History. Forever keeps them regardless of age.</p>
      </div>
      <div class="history-settings__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label="Reset Keep history for to default"
          disabled={busy() || stored().keepDays === HISTORY_DEFAULTS.keepDays} onClick={() => reset("history_keep_days")}>Reset to default</button>
        <input id="history-keep-days" ref={daysInput} class="shell-overlay__filter history-settings__number" type="text"
          inputmode="numeric" autocomplete="off" data-setting-id="history.keep_days"
          aria-describedby="history-keep-days-help history-keep-days-unit" aria-invalid={errors().history_keep_days ? "true" : undefined}
          aria-busy={busy()} disabled={forever()} value={daysText()}
          onInput={event => { setDaysText(event.currentTarget.value); setError("history_keep_days", null); }}
          onKeyDown={onEnter("history_keep_days")} onChange={() => commitText("history_keep_days")} />
        <span class="history-settings__unit" id="history-keep-days-unit">days</span>
        <input id="history-keep-forever" ref={foreverInput} class="settings-switch" type="checkbox"
          data-testid="history-keep-forever" checked={forever()}
          onChange={event => setForeverDraft(event.currentTarget.checked)} />
        <label class="history-settings__unit" for="history-keep-forever">Forever</label>
      </div>
    </div>
    <Show when={errors().history_keep_days}>{text =>
      <p class="shell-overlay__error" role="alert" data-testid="history-keep-days-error">{text()}</p>}</Show>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="history-keep-jobs">Keep at most</label>
        <p class="appearance-choice__help" id="history-keep-jobs-help">
          When History holds more finished jobs than this, the oldest are removed.</p>
      </div>
      <div class="history-settings__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label="Reset Keep at most to default"
          disabled={busy() || stored().keepJobs === HISTORY_DEFAULTS.keepJobs} onClick={() => reset("history_keep_jobs")}>Reset to default</button>
        <input id="history-keep-jobs" ref={jobsInput} class="shell-overlay__filter history-settings__number" type="text"
          inputmode="numeric" autocomplete="off" data-setting-id="history.keep_jobs"
          aria-describedby="history-keep-jobs-help history-keep-jobs-unit" aria-invalid={errors().history_keep_jobs ? "true" : undefined}
          aria-busy={busy()} value={jobsText()}
          onInput={event => { setJobsText(event.currentTarget.value); setError("history_keep_jobs", null); }}
          onKeyDown={onEnter("history_keep_jobs")} onChange={() => commitText("history_keep_jobs")} />
        <span class="history-settings__unit" id="history-keep-jobs-unit">entries</span>
      </div>
    </div>
    <Show when={errors().history_keep_jobs}>{text =>
      <p class="shell-overlay__error" role="alert" data-testid="history-keep-jobs-error">{text()}</p>}</Show>
    <Show when={pending()}>{request =>
      <div class="suggestion-settings__confirm history-settings__confirm" role="alertdialog" aria-modal="false"
        aria-label="Remove History entries" data-testid="history-confirm">
        <p>{removalQuestion(request().removed)}</p>
        <button type="button" class="shell-overlay__btn shell-overlay__btn--primary" disabled={busy()} data-testid="history-confirm-yes"
          ref={element => queueMicrotask(() => element.focus())} onClick={() => void confirm()}>Remove</button>
        <button type="button" class="shell-overlay__btn" data-testid="history-confirm-cancel" onClick={cancel}>Cancel</button>
      </div>}</Show>
    <Show when={status()}><p class="appearance-choice__help" role="status" data-testid="history-settings-status">{status()}</p></Show>
  </div>;
}
