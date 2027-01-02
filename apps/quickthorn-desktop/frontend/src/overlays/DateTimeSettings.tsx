/** Appearance's date and time rows: named formats, or the parts of a custom one. */
import { createEffect, createSignal, For, Show } from "solid-js";
import { applyDateTimeFormat, dateFormat, formatDate, formatTime, timeFormat } from "../dateTimeFormat";
import { updateSettings, type SettingsPatch } from "./setting-controls";

const EXAMPLE = new Date(2026, 8, 6, 14, 5);

export const DATE_PRESETS = [
  { id: "standard", label: "Standard" },
  { id: "DD.MM.YYYY", label: "European" },
  { id: "DD/MM/YYYY", label: "British" },
  { id: "MM/DD/YYYY", label: "US" },
  { id: "YYYY-MM-DD", label: "ISO" },
] as const;

const ORDERS = [
  { id: "DMY", label: "Day, month, year" },
  { id: "MDY", label: "Month, day, year" },
  { id: "YMD", label: "Year, month, day" },
] as const;
const SEPARATORS = [
  { id: ".", label: "Dot (.)" },
  { id: "/", label: "Slash (/)" },
  { id: "-", label: "Dash (-)" },
] as const;
const YEARS = [
  { id: "4", label: "4 digits" },
  { id: "2", label: "2 digits" },
] as const;
const CLOCKS = [
  { id: "24h", label: "24-hour" },
  { id: "12h", label: "12-hour" },
] as const;

interface DateParts {
  order: string;
  separator: string;
  year: string;
}

/** The parts of a stored pattern. Standard has none, so Custom starts as British. */
export function datePatternParts(format: string): DateParts {
  const pattern = format === "standard" ? "DD/MM/YYYY" : format;
  return {
    order: pattern.replace(/[^DMY]/g, "").replace(/(.)\1+/g, "$1"),
    separator: pattern.replace(/[DMY]/g, "").charAt(0),
    year: pattern.includes("YYYY") ? "4" : "2",
  };
}

export function datePattern({ order, separator, year }: DateParts): string {
  return [...order].map((part) => part.repeat(part === "Y" ? Number(year) : 2)).join(separator);
}

function Choice(props: {
  label: string;
  settingId?: string;
  options: readonly { id: string; label: string }[];
  value: string;
  onPick: (id: string) => void;
}) {
  return (
    <select
      aria-label={props.label}
      data-setting-id={props.settingId}
      onChange={(event) => props.onPick(event.currentTarget.value)}
    >
      <For each={props.options}>
        {(option) => <option value={option.id} selected={option.id === props.value}>{option.label}</option>}
      </For>
    </select>
  );
}

export function DateTimeSettings(props: {
  trackWrite: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
}) {
  // What the controls show: the stored formats, or a pick that is being saved.
  const [date, setDate] = createSignal(dateFormat());
  const [time, setTime] = createSignal<string>(timeFormat());
  const [customOpen, setCustomOpen] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const showStored = () => {
    setDate(dateFormat());
    setTime(timeFormat());
  };
  createEffect(showStored);

  const write = props.trackWrite(updateSettings);
  let latest = 0;
  async function save(patch: SettingsPatch) {
    const id = (latest += 1);
    setError(null);
    try {
      const stored = await write(patch);
      if (id === latest) applyDateTimeFormat(stored.ui);
    } catch (failure) {
      if (id === latest) setError(failure instanceof Error ? failure.message : String(failure));
    }
    if (id === latest) showStored();
  }

  const saveDate = (date_format: string) => {
    setDate(date_format);
    void save({ date_format });
  };
  const saveTime = (time_format: string) => {
    setTime(time_format);
    void save({ time_format });
  };

  const isCustom = () => customOpen() || !DATE_PRESETS.some((preset) => preset.id === date());
  const parts = () => datePatternParts(date());
  const savePart = (part: Partial<DateParts>) => saveDate(datePattern({ ...parts(), ...part }));

  function pickDate(id: string) {
    setCustomOpen(id === "custom");
    if (id !== "custom") saveDate(id);
    else if (date() === "standard") savePart({});
  }

  return (
    <>
      <div class="appearance-choice appearance-choice--wraps">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Date format</p>
          <p class="appearance-choice__help">Used for every date in lists and dialogs. Date pickers keep your system's format.</p>
        </div>
        <div class="appearance-choice__controls">
          <button
            type="button"
            class="shell-overlay__btn settings-reset-btn"
            aria-label="Reset Date format to default"
            disabled={date() === "standard"}
            onClick={() => pickDate("standard")}
          >
            Reset to default
          </button>
          <Choice
            label="Date format"
            settingId="appearance.date-format"
            value={isCustom() ? "custom" : date()}
            options={[
              ...DATE_PRESETS.map(({ id, label }) => ({ id, label: `${label} (${formatDate(EXAMPLE, id)})` })),
              { id: "custom", label: "Custom" },
            ]}
            onPick={pickDate}
          />
        </div>
      </div>
      <Show when={isCustom()}>
        <div class="appearance-choice appearance-choice--wraps" role="group" aria-label="Custom date format">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label">Custom date format</p>
            <p class="appearance-choice__help">Example: {formatDate(EXAMPLE, date())}</p>
          </div>
          <div class="appearance-choice__controls">
            <Choice label="Order" options={ORDERS} value={parts().order} onPick={(order) => savePart({ order })} />
            <Choice label="Separator" options={SEPARATORS} value={parts().separator} onPick={(separator) => savePart({ separator })} />
            <Choice label="Year" options={YEARS} value={parts().year} onPick={(year) => savePart({ year })} />
          </div>
        </div>
      </Show>
      <div class="appearance-choice appearance-choice--wraps">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Time format</p>
          <p class="appearance-choice__help">Used for every time in lists and dialogs.</p>
        </div>
        <div class="appearance-choice__controls">
          <button
            type="button"
            class="shell-overlay__btn settings-reset-btn"
            aria-label="Reset Time format to default"
            disabled={time() === "24h"}
            onClick={() => saveTime("24h")}
          >
            Reset to default
          </button>
          <Choice
            label="Time format"
            settingId="appearance.time-format"
            value={time()}
            options={CLOCKS.map(({ id, label }) => ({ id, label: `${label} (${formatTime(EXAMPLE, {}, id)})` }))}
            onPick={saveTime}
          />
        </div>
      </div>
      <Show when={error()}>{(text) => <p class="shell-overlay__error" role="alert">{text()}</p>}</Show>
    </>
  );
}
