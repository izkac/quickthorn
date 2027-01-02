import { createSignal } from "solid-js";
import type { TransferSettingsSnapshot, TransferSettingsUpdate } from "../generated/api";
import { GLOBAL_LIMIT_HELP, GLOBAL_LIMIT_LABEL, VERIFY_HELP, VERIFY_LABEL, parseSpeedLimit, speedLimitText } from "../transferOptions";
import { updateSettings } from "./setting-controls";

export function TransferSettingsGroup(props: { initial?: TransferSettingsSnapshot | null }) {
  const [saved, setSaved] = createSignal(props.initial);
  const [input, setInput] = createSignal<string>();
  const [error, setError] = createSignal<string>();
  const [busy, setBusy] = createSignal(false);
  const draft = () => input() === undefined ? undefined : parseSpeedLimit(input()!);
  const validation = () => {
    const value = draft();
    return value && "error" in value ? value.error : undefined;
  };
  async function save(transfer: TransferSettingsUpdate) {
    if (busy()) return;
    setBusy(true);
    setError(undefined);
    try {
      setSaved((await updateSettings({ transfer })).transfer);
      if ("speed_limit" in transfer) setInput(undefined);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally { setBusy(false); }
  }
  function saveLimit() {
    const parsed = draft();
    if (parsed && "value" in parsed) void save({ speed_limit: parsed.value });
  }
  function resetLimit() {
    if (saved()?.speed_limit == null) {
      setInput(undefined);
      setError(undefined);
      return;
    }
    void save({ speed_limit: null });
  }
  return <>
    <div class="appearance-group__head"><p class="appearance-group__label">Copy and move</p></div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="transfer-default-verify">{VERIFY_LABEL}</label>
        <p class="appearance-choice__help" id="transfer-default-verify-help">{VERIFY_HELP}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label="Reset Verify copies to default"
          disabled={busy() || !(saved()?.verify ?? false)} onClick={() => void save({ verify: false })}>Reset to default</button>
        <input id="transfer-default-verify" class="settings-switch" type="checkbox" data-setting-id="transfer.verify"
          aria-describedby="transfer-default-verify-help" disabled={busy()} checked={saved()?.verify ?? false}
          onChange={event => {
            const value = event.currentTarget.checked;
            event.currentTarget.checked = saved()?.verify ?? false;
            void save({ verify: value });
          }} />
      </div>
    </div>
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <label class="appearance-choice__label" for="transfer-global-limit">{GLOBAL_LIMIT_LABEL}</label>
        <p class="appearance-choice__help" id="transfer-global-limit-help">{GLOBAL_LIMIT_HELP}</p>
        <p class="appearance-choice__help">Current limit · {speedLimitText(saved()?.speed_limit)}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label="Reset Speed limit for all transfers to default"
          disabled={busy() || (saved()?.speed_limit == null && input() === undefined)} onClick={resetLimit}>Reset to default</button>
        <input id="transfer-global-limit" class="name-prompt__input" data-setting-id="transfer.speed_limit"
          aria-describedby="transfer-global-limit-help transfer-settings-error" aria-invalid={!!validation()} readOnly={busy()} value={input() ?? String(saved()?.speed_limit ?? "off")}
          onInput={event => { setInput(event.currentTarget.value); setError(undefined); }}
          onKeyDown={event => {
            if (event.key === "Enter") { event.preventDefault(); event.stopPropagation(); saveLimit(); }
          }} />
        <button type="button" class="shell-overlay__btn" disabled={busy() || !draft() || !!validation()} onClick={saveLimit}>Apply</button>
      </div>
    </div>
    <p id="transfer-settings-error" class="shell-overlay__error" role="status">{validation() ?? error()}</p>
  </>;
}
