/**
 * Settings footer status: in-flight writes, the quiet outcome of the
 * highest-issued generation, and the idle copy per section.
 */
import type { SettingsSectionId } from "./settings";

export type SettingsSaveState =
  | { kind: "idle" }
  | { kind: "saving"; pending: number }
  | { kind: "error"; reason: string };

export const FOOTER_IDLE_COPY: Record<SettingsSectionId, string> = {
  appearance: "Use Apply icons for icon sets. Other changes apply immediately.",
  "file-colors": "The workspace uses your saved rules.",
  keymap: "Changes apply immediately.",
  tools: "Save text fields with Enter or their Save button.",
  vcs: "Changes apply immediately.",
  archives: "Changes apply immediately.",
  general: "Changes apply immediately.",
  "total-commander": "Changes apply immediately.",
  performance: "Changes apply immediately to new transfers and scans.",
  managed: "Existing files stay where they are.",
};

export class SettingsSaveTracker {
  #issued = 0;
  #pending = 0;
  #highestSettled = 0;
  #quiet: SettingsSaveState = { kind: "idle" };
  #state: SettingsSaveState = { kind: "idle" };
  #waiters: Array<() => void> = [];

  constructor(private readonly onChange: (state: SettingsSaveState) => void) {}

  /** Wrap any write so its lifecycle is tracked; returns a function with the
   *  same signature that resolves/rejects exactly as the original did. */
  track<A extends unknown[], R>(write: (...args: A) => Promise<R>): (...args: A) => Promise<R> {
    return (...args: A): Promise<R> => {
      this.#issued += 1;
      const generation = this.#issued;
      this.#pending += 1;
      this.#set({ kind: "saving", pending: this.#pending });
      return write(...args).then(
        (value) => {
          this.#onSettle(generation, { kind: "idle" });
          return value;
        },
        (err: unknown) => {
          const reason = err instanceof Error ? err.message : String(err);
          this.#onSettle(generation, { kind: "error", reason });
          throw err;
        },
      );
    };
  }

  state(): SettingsSaveState {
    return this.#state;
  }

  /**
   * Resolves once nothing is in flight.
   *
   * Leaving Settings must not discard a write core has already been asked
   * to make — "Back to Keyboard Help" waits on this rather than closing the
   * dialog out from under a pending save, so a failure still reaches the
   * footer under the existing settings lifecycle. Rejection is not
   * propagated: this reports *quiescence*, and the outcome (idle or error)
   * is already in `state()`.
   */
  settled(): Promise<void> {
    if (this.#pending === 0) return Promise.resolve();
    return new Promise<void>((resolve) => this.#waiters.push(resolve));
  }

  #onSettle(generation: number, quiet: SettingsSaveState): void {
    this.#pending -= 1;
    if (generation >= this.#highestSettled) {
      this.#highestSettled = generation;
      this.#quiet = quiet;
    }
    if (this.#pending > 0) {
      this.#set({ kind: "saving", pending: this.#pending });
      return;
    }
    this.#set(this.#quiet);
    const waiters = this.#waiters;
    this.#waiters = [];
    for (const resolve of waiters) resolve();
  }

  #set(state: SettingsSaveState): void {
    this.#state = state;
    this.onChange(state);
  }
}
