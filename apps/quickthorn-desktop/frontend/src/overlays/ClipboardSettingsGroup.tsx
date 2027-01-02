import { createSignal, For, Show } from "solid-js";
import type { ClipboardClearAfter, ClipboardSettings } from "../generated/api";
import {
  segmentedKeyDownFor,
  SettingChoiceController,
  SettingToggleController,
  updateSettings,
  type SettingChoiceOption,
} from "./setting-controls";
import {
  CLIPBOARD_CLEAR_AFTER_HELP,
  CLIPBOARD_CLEAR_AFTER_LABEL,
  CLIPBOARD_SKIP_HISTORY_HELP,
  CLIPBOARD_SKIP_HISTORY_LABEL,
} from "./settingsSearch";

const CLEAR_AFTER_OPTIONS: readonly SettingChoiceOption<ClipboardClearAfter>[] = [
  { id: "off", label: "Off" },
  { id: "30s", label: "30 sec" },
  { id: "1m", label: "1 min" },
  { id: "5m", label: "5 min" },
];

/** Settings → General → Clipboard: what happens to copies made in Quickthorn. */
export function ClipboardSettingsGroup(props: {
  initial?: ClipboardSettings;
  onSaved?: (settings: ClipboardSettings) => void;
}) {
  const [highlight, setHighlight] = createSignal(0);
  const [skipHistory, setSkipHistory] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const save = async (patch: { clear_after?: ClipboardClearAfter; skip_history?: boolean }) => {
    const stored = (await updateSettings({ clipboard: patch })).clipboard ?? {};
    props.onSaved?.(stored);
    return stored;
  };
  const clearAfter = new SettingChoiceController<ClipboardClearAfter>(
    CLEAR_AFTER_OPTIONS,
    async (value) => (await save({ clear_after: value })).clear_after ?? "off",
    { onHighlightChange: setHighlight, onApplied: () => {}, onError: setError },
  );
  const skip = new SettingToggleController(
    async (value) => (await save({ skip_history: value })).skip_history ?? false,
    { onValueChange: setSkipHistory, onError: setError },
  );
  clearAfter.initialize(props.initial?.clear_after ?? "off");
  skip.initialize(props.initial?.skip_history ?? false);

  return <>
    <div class="appearance-group__head">
      <p class="appearance-group__label">Clipboard</p>
    </div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <p class="appearance-choice__label" id="clipboard-clear-after-label">{CLIPBOARD_CLEAR_AFTER_LABEL}</p>
        <p class="appearance-choice__help" id="clipboard-clear-after-help">{CLIPBOARD_CLEAR_AFTER_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${CLIPBOARD_CLEAR_AFTER_LABEL} to default`}
          disabled={highlight() === 0} onClick={() => void clearAfter.select(0)}>Reset to default</button>
        <div class="appearance-segmented" role="radiogroup" tabIndex={0}
          aria-labelledby="clipboard-clear-after-label" aria-describedby="clipboard-clear-after-help"
          data-testid="clipboard-clear-after-list" data-setting-id="clipboard.clear_after"
          aria-activedescendant={`clipboard-clear-after-option-${CLEAR_AFTER_OPTIONS[highlight()]?.id}`}
          onKeyDown={segmentedKeyDownFor(clearAfter, CLEAR_AFTER_OPTIONS.length)}>
          <For each={CLEAR_AFTER_OPTIONS}>
            {(option, index) => (
              <div id={`clipboard-clear-after-option-${option.id}`} class="appearance-segment"
                classList={{ "appearance-segment--selected": index() === highlight() }}
                role="radio" aria-checked={index() === highlight()}
                data-testid={`clipboard-clear-after-${option.id}`}
                onClick={() => void clearAfter.select(index())}>
                <span class="appearance-segment__label">{option.label}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="clipboard-skip-history">{CLIPBOARD_SKIP_HISTORY_LABEL}</label>
        <p class="appearance-choice__help" id="clipboard-skip-history-help">{CLIPBOARD_SKIP_HISTORY_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${CLIPBOARD_SKIP_HISTORY_LABEL} to default`}
          disabled={!skipHistory()} onClick={() => void skip.set(false)}>Reset to default</button>
        <input id="clipboard-skip-history" class="settings-switch" type="checkbox" checked={skipHistory()}
          data-testid="clipboard-skip-history" data-setting-id="clipboard.skip_history"
          aria-describedby="clipboard-skip-history-help"
          onChange={(event) => void skip.set(event.currentTarget.checked)} />
      </div>
    </div>
    <Show when={error()}>{(text) => <p class="shell-overlay__error" role="alert">{text()}</p>}</Show>
  </>;
}
