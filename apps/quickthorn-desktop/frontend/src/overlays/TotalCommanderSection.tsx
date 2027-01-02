import { createSignal, For, onMount, Show } from "solid-js";
import type { SettingsSnapshot } from "../generated/api";
import { applyTcCompat } from "../tcCompat";
import { loadSettingsSnapshot, updateSettings, type SettingsPatch } from "./setting-controls";
import { patchAll, TC_ROWS } from "./totalCommander";

export interface TotalCommanderSectionProps {
  /** The key preset changed, so every shown shortcut may have changed. */
  onRegistryChange: () => void;
  trackWrite?: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
}

export function TotalCommanderSection(props: TotalCommanderSectionProps) {
  const [settings, setSettings] = createSignal<SettingsSnapshot>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");

  const failed = (reason: unknown) =>
    setError(reason instanceof Error ? reason.message : String(reason));
  onMount(() => void loadSettingsSnapshot().then(setSettings, failed));

  async function save(patch: SettingsPatch) {
    if (busy()) return;
    setBusy(true);
    setError("");
    try {
      const write = () => updateSettings(patch);
      const stored = await (props.trackWrite?.(write) ?? write)();
      setSettings(stored);
      applyTcCompat(stored);
      if (patch.preset != null) props.onRegistryChange();
    } catch (reason) {
      failed(reason);
    } finally {
      setBusy(false);
    }
  }

  const allAre = (on: boolean) => {
    const current = settings();
    return current != null && TC_ROWS.every((row) => row.isOn(current) === on);
  };

  return (
    <>
      <h3 class="settings-overlay__panel-title">Total Commander</h3>
      <p class="settings-overlay__panel-copy">
        Each switch makes Quickthorn work the way Total Commander does out of the box. Off is Quickthorn's own way.
      </p>
      <div class="settings-user-commands__bar" style={{ "margin-bottom": "var(--space-3)" }}>
        <button
          type="button"
          class="shell-overlay__btn"
          data-testid="tc-all-on"
          disabled={!settings() || busy() || allAre(true)}
          onClick={() => void save(patchAll(settings()!, true))}
        >
          Turn all on
        </button>
        <button
          type="button"
          class="shell-overlay__btn settings-reset-btn"
          data-testid="tc-reset"
          aria-label="Reset all Total Commander switches to default"
          disabled={!settings() || busy() || allAre(false)}
          onClick={() => void save(patchAll(settings()!, false))}
        >
          Reset to default
        </button>
      </div>
      <For each={TC_ROWS}>
        {(row) => {
          const control = `tc-${row.id.replace(/[._]/g, "-")}`;
          const on = () => settings() != null && row.isOn(settings()!);
          return (
            <div class="appearance-choice settings-row">
              <div class="appearance-choice__copy">
                <label class="appearance-choice__label" for={control}>{row.label}</label>
                <p class="appearance-choice__help" id={`${control}-help`}>{row.help}</p>
              </div>
              <input
                id={control}
                class="settings-switch"
                type="checkbox"
                data-testid={control}
                data-setting-id={settings() ? `tc:${row.id}` : undefined}
                aria-describedby={`${control}-help`}
                aria-busy={busy()}
                disabled={!settings()}
                checked={on()}
                onChange={(event) => {
                  const wanted = event.currentTarget.checked;
                  // Show what is stored until the store has accepted the change.
                  event.currentTarget.checked = on();
                  void save(row.patch(wanted));
                }}
              />
            </div>
          );
        }}
      </For>
      <Show when={error()}>
        <p class="shell-overlay__error" role="alert">{error()}</p>
      </Show>
    </>
  );
}
