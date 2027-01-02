import { createSignal, Show } from "solid-js";
import type { UpdatesSettings } from "../generated/api";
import { updateText, type Updates } from "../updates/updates";
import { SettingToggleController, updateSettings } from "./setting-controls";
import { UPDATES_CHECK_HELP, UPDATES_CHECK_LABEL } from "./settingsSearch";

/** Settings → General → Updates: whether the app looks for new versions by itself. */
export function UpdateSettingsGroup(props: { initial?: UpdatesSettings; updates?: Updates }) {
  const [check, setCheck] = createSignal(true);
  const [error, setError] = createSignal<string | null>(null);
  const toggle = new SettingToggleController(
    async (value) => {
      const stored = (await updateSettings({ updates: { check: value } })).updates?.check ?? true;
      props.updates?.settingChanged(stored);
      return stored;
    },
    { onValueChange: setCheck, onError: setError },
  );
  toggle.initialize(props.initial?.check ?? true);

  return <>
    <div class="appearance-group__head">
      <p class="appearance-group__label">Updates</p>
    </div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="updates-check">{UPDATES_CHECK_LABEL}</label>
        <p class="appearance-choice__help" id="updates-check-help">{UPDATES_CHECK_HELP}</p>
        <Show when={props.updates?.view()}>
          {(view) => <p class="appearance-choice__help" role="status" data-testid="updates-result">{updateText(view())}</p>}
        </Show>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${UPDATES_CHECK_LABEL} to default`}
          disabled={check()} onClick={() => void toggle.set(true)}>Reset to default</button>
        <Show when={props.updates}>
          {(updates) => (
            <button type="button" class="shell-overlay__btn" data-testid="updates-check-now"
              disabled={updates().view()?.kind === "checking"} onClick={() => void updates().check()}>Check now</button>
          )}
        </Show>
        <input id="updates-check" class="settings-switch" type="checkbox" checked={check()}
          data-testid="updates-check" data-setting-id="updates.check" aria-describedby="updates-check-help"
          onChange={(event) => void toggle.set(event.currentTarget.checked)} />
      </div>
    </div>
    <Show when={error()}>{(text) => <p class="shell-overlay__error" role="alert">{text()}</p>}</Show>
  </>;
}
