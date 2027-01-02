import { createSignal, onMount, Show } from "solid-js";
import type { ArchivePasswordRetention } from "../generated/api";
import { ARCHIVE_RETENTION_HELP, ARCHIVE_RETENTION_LABEL } from "./settingsSearch";
import { loadSettingsSnapshot, updateSettings } from "./setting-controls";

const DEFAULT_RETENTION: ArchivePasswordRetention = "while_open";

export function ArchiveSettingsSection() {
  const [saved, setSaved] = createSignal<ArchivePasswordRetention>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [success, setSuccess] = createSignal(false);

  function failed(reason: unknown) {
    setError(reason instanceof Error ? reason.message : String(reason));
  }
  onMount(() => {
    void loadSettingsSnapshot().then(snapshot => setSaved(snapshot.archive?.remember_passwords ?? DEFAULT_RETENTION), failed);
  });

  async function save(value: ArchivePasswordRetention) {
    if (busy() || value === saved()) return;
    setBusy(true);
    setError("");
    setSuccess(false);
    try {
      const snapshot = await updateSettings({ remember_passwords: value });
      setSaved(snapshot.archive?.remember_passwords ?? DEFAULT_RETENTION);
      setSuccess(true);
    } catch (reason) {
      failed(reason);
    } finally {
      setBusy(false);
    }
  }

  return <>
    <h3 class="settings-overlay__panel-title">Archives</h3>
    <p class="settings-overlay__panel-copy">How long Quickthorn remembers archive passwords.</p>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="archive-password-retention">{ARCHIVE_RETENTION_LABEL}</label>
        <p class="appearance-choice__help" id="archive-password-retention-help">{ARCHIVE_RETENTION_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn"
          disabled={!saved() || saved() === DEFAULT_RETENTION || busy()}
          aria-label="Reset archive password retention to default" onClick={() => void save(DEFAULT_RETENTION)}>Reset to default</button>
        <select id="archive-password-retention" class="find-overlay__select" data-setting-id={saved() ? "archive.remember_passwords" : undefined}
          aria-describedby="archive-password-retention-help" disabled={!saved() || busy()} aria-busy={busy()}
          onChange={event => {
            const value = event.currentTarget.value as ArchivePasswordRetention;
            event.currentTarget.value = saved() ?? DEFAULT_RETENTION;
            void save(value);
          }}>
          <option value="while_open" selected={(saved() ?? DEFAULT_RETENTION) === "while_open"}>While the archive is open</option>
          <option value="until_exit" selected={saved() === "until_exit"}>Until Quickthorn closes</option>
        </select>
      </div>
    </div>
    <Show when={error()}><p class="shell-overlay__error" role="alert">{error()}</p></Show>
    <Show when={success()}><p class="appearance-choice__help" role="status">Saved</p></Show>
  </>;
}
