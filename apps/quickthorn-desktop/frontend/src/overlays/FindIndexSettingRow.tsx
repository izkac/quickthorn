import { createSignal, onMount, Show } from "solid-js";
import { query } from "../api";
import type { FindIndexProbe, FindIndexSetting } from "../generated/api";
import {
  INDEX_SETTING_HELP, INDEX_SETTING_LABEL, indexAvailabilityLabel, indexBackendName, readFindIndexStatus,
} from "./findIndex";
import { updateSettings } from "./setting-controls";

export function FindIndexSettingRow(props: { initial: FindIndexSetting }) {
  const [saved, setSaved] = createSignal(props.initial);
  const [draft, setDraft] = createSignal(props.initial);
  const [probe, setProbe] = createSignal<FindIndexProbe | null>(null);
  const [availabilityFailed, setAvailabilityFailed] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const [feedback, setFeedback] = createSignal<{ text: string; failed: boolean } | null>(null);

  onMount(() => {
    void readFindIndexStatus(query).then(
      status => setProbe(status.probe),
      () => setAvailabilityFailed(true),
    );
  });

  async function save(value: FindIndexSetting) {
    if (busy()) return;
    setDraft(value);
    setFeedback(null);
    setBusy(true);
    try {
      const confirmed = (await updateSettings({ use_system_index: value })).find?.use_system_index ?? "auto";
      setSaved(confirmed);
      setDraft(confirmed);
      setFeedback({ text: "Saved", failed: false });
    } catch (error) {
      setFeedback({ text: error instanceof Error ? error.message : String(error), failed: true });
    } finally {
      setBusy(false);
    }
  }

  return <>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="find-index-default">{INDEX_SETTING_LABEL}</label>
        <p class="appearance-choice__help" id="find-index-default-help">{INDEX_SETTING_HELP}</p>
        <p class="appearance-choice__help" id="find-index-default-availability" role="status">
          <Show when={probe()} fallback={availabilityFailed() ? "Index availability could not be checked." : "Checking index availability…"}>
            {value => indexAvailabilityLabel(value())}
          </Show>
        </p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" disabled={busy() || (saved() === "auto" && draft() === "auto")}
          aria-label="Reset fast name search to default" onClick={() => void save("auto")}>Reset to default</button>
        <select id="find-index-default" class="find-overlay__select" data-setting-id="find.use_system_index"
          aria-describedby="find-index-default-help find-index-default-availability" aria-busy={busy()}
          disabled={busy()} onChange={event => void save(event.currentTarget.value as FindIndexSetting)}>
          <option value="off" selected={draft() === "off"}>Search folders</option>
          <option value="auto" selected={draft() === "auto"}>Use {indexBackendName(probe()?.backend)} when possible</option>
        </select>
      </div>
    </div>
    <Show when={feedback()}>{result =>
      <p class={result().failed ? "shell-overlay__error" : "appearance-choice__help"} role={result().failed ? "alert" : "status"}>
        {result().text}
        <Show when={result().failed}>
          {" "}<button type="button" class="shell-overlay__btn" onClick={() => void save(draft())}>Try again</button>
        </Show>
      </p>
    }</Show>
  </>;
}
