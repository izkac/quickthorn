import { createEffect, createSignal, on, Show } from "solid-js";
import { parseLimit } from "./historySettings";
import {
  notANumberMessage, saveUndoLimit, undoLimitErrorMessage, UNDO_DEFAULTS, UNDO_LIMIT_COPY,
  type UndoLimitField, type UndoLimits,
} from "./undoSettings";


/** One limit: label, help, whole-number field, unit, Reset to default, and its error. */
function UndoLimitRow(props: {
  field: UndoLimitField;
  stored: number;
  busy: boolean;
  error: string | null;
  onCommit: (text: string) => void;
  onEdit: () => void;
}) {
  const copy = UNDO_LIMIT_COPY[props.field];
  /** `undo-max-steps` / `undo-backup-max-mb`: element ids and test ids. */
  const id = props.field.replaceAll("_", "-");
  const [text, setText] = createSignal(String(props.stored));
  const commit = (value: string) => { setText(value); props.onCommit(value); };
  // A save shows what the store now holds; a refusal leaves the typed text for fixing.
  createEffect(on(() => props.stored, value => setText(String(value)), { defer: true }));
  return <>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for={id}>{copy.label}</label>
        <p class="appearance-choice__help" id={`${id}-help`}>{copy.help}</p>
      </div>
      <div class="history-settings__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${copy.label} to default`}
          disabled={props.busy || props.stored === UNDO_DEFAULTS[props.field]}
          onClick={() => commit(String(UNDO_DEFAULTS[props.field]))}>Reset to default</button>
        <input id={id} class="shell-overlay__filter history-settings__number" type="text" inputmode="numeric"
          autocomplete="off" data-setting-id={copy.id} aria-describedby={`${id}-help ${id}-unit`}
          aria-invalid={props.error ? "true" : undefined} aria-busy={props.busy} value={text()}
          onInput={event => { setText(event.currentTarget.value); props.onEdit(); }}
          onKeyDown={event => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            props.onCommit(text());
          }}
          onChange={() => props.onCommit(text())} />
        <span class="history-settings__unit" id={`${id}-unit`}>{copy.unit}</span>
      </div>
    </div>
    <Show when={props.error}>{message =>
      <p class="shell-overlay__error" role="alert" data-testid={`${id}-error`}>{message()}</p>}</Show>
  </>;
}

/**
 * Settings → General → Undo history: how many steps and how much backup
 * space the global undo keeps. Saves go through `UpdateSettings { ops }`;
 * core validates, and its refusal is shown with the fix.
 */
export function UndoSettingsGroup(props: { initial: UndoLimits; onSaved?: () => void }) {
  const [stored, setStored] = createSignal(props.initial);
  const [busy, setBusy] = createSignal(false);
  const [errors, setErrors] = createSignal<Record<UndoLimitField, string | null>>({ undo_max_steps: null, undo_backup_max_mb: null });
  const [status, setStatus] = createSignal<string | null>(null);
  const setError = (field: UndoLimitField, text: string | null) => setErrors(current => ({ ...current, [field]: text }));

  async function commit(field: UndoLimitField, text: string) {
    if (busy()) return;
    const value = parseLimit(text);
    if (value === null) { setError(field, notANumberMessage(field)); setStatus(null); return; }
    setError(field, null);
    if (value === stored()[field]) return;
    setStatus(null);
    setBusy(true);
    try {
      setStored(await saveUndoLimit(field, value));
      setStatus("Saved.");
      props.onSaved?.();
    } catch (err) {
      // The typed text stays for fixing.
      setError(field, undoLimitErrorMessage(field, err));
    } finally { setBusy(false); }
  }

  const row = (field: UndoLimitField) => <UndoLimitRow field={field} stored={stored()[field]} busy={busy()} error={errors()[field]}
    onCommit={text => void commit(field, text)} onEdit={() => setError(field, null)} />;
  return <div class="history-settings" data-testid="undo-settings">
    <div class="appearance-group__head"><p class="appearance-group__label">Undo history</p></div>
    {row("undo_max_steps")}
    {row("undo_backup_max_mb")}
    <Show when={status()}><p class="appearance-choice__help" role="status" data-testid="undo-settings-status">{status()}</p></Show>
  </div>;
}
