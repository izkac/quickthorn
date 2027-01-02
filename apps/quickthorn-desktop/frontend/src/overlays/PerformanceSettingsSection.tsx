import { createSignal, onMount, Show } from "solid-js";
import type { PerformanceSettingsUpdate, WriteMode } from "../generated/api";
import {
  PERFORMANCE_NTFS_MFT_HELP,
  PERFORMANCE_NTFS_MFT_LABEL,
  PERFORMANCE_WRITE_MODE_HELP,
  PERFORMANCE_WRITE_MODE_LABEL,
} from "./settingsSearch";
import { loadSettingsSnapshot, updateSettings } from "./setting-controls";

const DEFAULT_WRITE_MODE: WriteMode = "safe";
const DEFAULT_NTFS_MFT_SCAN = false;

export function PerformanceSettingsSection() {
  const [writeMode, setWriteMode] = createSignal<WriteMode>();
  const [ntfsMftScan, setNtfsMftScan] = createSignal<boolean>();
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal("");
  const [success, setSuccess] = createSignal(false);

  function failed(reason: unknown) {
    setError(reason instanceof Error ? reason.message : String(reason));
  }

  onMount(() => {
    void loadSettingsSnapshot().then((snapshot) => {
      setWriteMode(snapshot.performance?.write_mode ?? DEFAULT_WRITE_MODE);
      setNtfsMftScan(snapshot.performance?.ntfs_mft_scan ?? DEFAULT_NTFS_MFT_SCAN);
    }, failed);
  });

  async function save(patch: PerformanceSettingsUpdate) {
    if (busy()) return;
    setBusy(true);
    setError("");
    setSuccess(false);
    try {
      const snapshot = await updateSettings({ performance: patch });
      setWriteMode(snapshot.performance?.write_mode ?? DEFAULT_WRITE_MODE);
      setNtfsMftScan(snapshot.performance?.ntfs_mft_scan ?? DEFAULT_NTFS_MFT_SCAN);
      setSuccess(true);
    } catch (reason) {
      failed(reason);
    } finally {
      setBusy(false);
    }
  }

  return <>
    <h3 class="settings-overlay__panel-title">Performance</h3>
    <p class="settings-overlay__panel-copy">How files are written and drives are scanned.</p>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="performance-write-mode">{PERFORMANCE_WRITE_MODE_LABEL}</label>
        <p class="appearance-choice__help" id="performance-write-mode-help">{PERFORMANCE_WRITE_MODE_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button
          type="button"
          class="shell-overlay__btn settings-reset-btn"
          disabled={!writeMode() || writeMode() === DEFAULT_WRITE_MODE || busy()}
          aria-label="Reset write mode to default"
          onClick={() => void save({ write_mode: DEFAULT_WRITE_MODE })}
        >
          Reset to default
        </button>
        <select
          id="performance-write-mode"
          class="find-overlay__select"
          data-setting-id={writeMode() ? "performance.write_mode" : undefined}
          aria-describedby="performance-write-mode-help"
          disabled={!writeMode() || busy()}
          aria-busy={busy()}
          onChange={(event) => {
            const value = event.currentTarget.value as WriteMode;
            event.currentTarget.value = writeMode() ?? DEFAULT_WRITE_MODE;
            if (value !== writeMode()) {
              void save({ write_mode: value });
            }
          }}
        >
          <option value="safe" selected={(writeMode() ?? DEFAULT_WRITE_MODE) === "safe"}>Safe (default)</option>
          <option value="fast" selected={writeMode() === "fast"}>Fast (direct new files)</option>
        </select>
      </div>
    </div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="performance-ntfs-mft-scan">{PERFORMANCE_NTFS_MFT_LABEL}</label>
        <p class="appearance-choice__help" id="performance-ntfs-mft-scan-help">{PERFORMANCE_NTFS_MFT_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button
          type="button"
          class="shell-overlay__btn settings-reset-btn"
          disabled={ntfsMftScan() === undefined || ntfsMftScan() === DEFAULT_NTFS_MFT_SCAN || busy()}
          aria-label="Reset NTFS volume scan to default"
          onClick={() => void save({ ntfs_mft_scan: DEFAULT_NTFS_MFT_SCAN })}
        >
          Reset to default
        </button>
        <input
          id="performance-ntfs-mft-scan"
          class="settings-switch"
          type="checkbox"
          data-setting-id={ntfsMftScan() !== undefined ? "performance.ntfs_mft_scan" : undefined}
          aria-describedby="performance-ntfs-mft-scan-help"
          checked={ntfsMftScan() ?? DEFAULT_NTFS_MFT_SCAN}
          disabled={ntfsMftScan() === undefined || busy()}
          aria-busy={busy()}
          onChange={(event) => {
            const next = event.currentTarget.checked;
            event.currentTarget.checked = ntfsMftScan() ?? DEFAULT_NTFS_MFT_SCAN;
            void save({ ntfs_mft_scan: next });
          }}
        />
      </div>
    </div>
    <Show when={error()}><p class="shell-overlay__error" role="alert">{error()}</p></Show>
    <Show when={success()}><p class="appearance-choice__help" role="status">Saved</p></Show>
  </>;
}
