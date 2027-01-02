import { createSignal } from "solid-js";

/** Busy and error state for a parked question: one answer in flight, a refusal stays on screen. */
export function createQuestionAnswer(onPending?: () => void) {
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string>();
  async function run(send: () => Promise<void>) {
    if (busy()) return;
    onPending?.();
    setBusy(true); setError(undefined);
    try { await send(); }
    catch (err) { setError(err instanceof Error ? err.message : String(err)); }
    finally { setBusy(false); }
  }
  return { busy, error, run };
}
