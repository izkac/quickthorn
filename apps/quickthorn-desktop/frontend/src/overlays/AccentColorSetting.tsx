/**
 * Accent color: six named colors and a custom one with a picker and a code
 * field. Every color shown comes from core. A color being picked is previewed
 * on the sample and the Custom swatch only, and saved when the picker closes
 * or a code is entered.
 */
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";

import type { AccentPalettes, AccentRoles, BackgroundChoice } from "../generated/api";
import type { ExplicitTheme } from "../theme";
import {
  ACCENT_PRESET_OPTIONS,
  accentLabel,
  accentNotes,
  AccentPreview,
  COLOR_CODE_ERROR,
  parseColorCode,
  resolveAccent,
  type ResolvedAccent,
} from "./accentColor";
import { selectAccent } from "./appearance";
import { clampChoiceIndex, segmentedKeyAction, SettingChoiceController } from "./setting-controls";

const OPTIONS = [...ACCENT_PRESET_OPTIONS, { id: "custom", label: "Custom color" }] as const;

export interface AccentColorSettingProps {
  /** The stored accent when the section opened. */
  initial: string;
  background: BackgroundChoice;
  /** The theme on screen. */
  theme: ExplicitTheme;
  /** Colors to draw the sample with while picking, or `null` for the saved ones. */
  onPreview: (roles: AccentRoles | null) => void;
  trackWrite: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
}

export function AccentColorSetting(props: AccentColorSettingProps) {
  /** The chosen accent: a preset name or `#rrggbb`. */
  const [accent, setAccent] = createSignal(props.initial);
  const [error, setError] = createSignal<string | null>(null);
  /** Custom is selected but nothing has been written for it yet. */
  const [picking, setPicking] = createSignal(false);
  /** Custom was chosen last, so its fields stay open even if the write was refused. */
  const [fieldsOpen, setFieldsOpen] = createSignal(props.initial.startsWith("#"));
  const [code, setCode] = createSignal("");
  const [invalid, setInvalid] = createSignal(false);
  const [swatches, setSwatches] = createSignal<Record<string, AccentPalettes>>({});
  const [saved, setSaved] = createSignal<ResolvedAccent | null>(null);
  const [preview, setPreview] = createSignal<ResolvedAccent | null>(null);
  /** Whether the user touched the picker or the field since it was filled. */
  let edited = false;

  const fail = (err: unknown) => setError(err instanceof Error ? err.message : String(err));
  // The choice controller settles on what is stored, whichever write answers
  // last. Custom colors join its list of values as they turn up.
  const values: { id: string; label: string }[] = [...ACCENT_PRESET_OPTIONS];
  function indexOfValue(value: string): number {
    const found = values.findIndex((option) => option.id === value);
    return found >= 0 ? found : values.push({ id: value, label: value }) - 1;
  }
  const persist = props.trackWrite(selectAccent);
  async function write(value: string): Promise<string> {
    try {
      const stored = await persist(value);
      indexOfValue(stored);
      return stored;
    } catch (err) {
      // While the refused color is still in the field, Enter may write it again.
      if (value === code()) edited = true;
      throw err;
    }
  }
  const controller = new SettingChoiceController<string>(values, write, {
    onHighlightChange: (index) => setAccent(values[index]!.id),
    onApplied: () => {},
    onError: setError,
  });
  indexOfValue(props.initial);
  controller.initialize(props.initial);
  const previewer = new AccentPreview((color) => resolveAccent(props.background, color), setPreview, fail);

  const isCustom = () => accent().startsWith("#");
  const checked = () => (picking() || isCustom() ? "custom" : accent());
  const showFields = () => fieldsOpen() || checked() === "custom";
  const checkedIndex = () => OPTIONS.findIndex((option) => option.id === checked());

  /** Fill the field and the picker with the color Custom starts from. */
  function startCode() {
    edited = false;
    setInvalid(false);
    setCode(isCustom() ? accent() : (swatches()[accent()]?.[paletteKey()].accent ?? ""));
  }
  const paletteKey = () => (props.theme === "night-quickthorn" ? "night_quickthorn" : props.theme);
  /** The picker stays on the last valid color while the field holds something else. */
  const pickerColor = createMemo<string>((last) => parseColorCode(code()) ?? last, "");

  // Custom chosen before the colors arrived: fill the field unless the user has.
  createEffect(
    on(
      swatches,
      () => {
        if (showFields() && !edited && code() === "") startCode();
      },
      { defer: true },
    ),
  );

  onMount(() => {
    if (isCustom()) startCode();
  });
  onCleanup(() => previewer.clear());

  // Swatches: once per background.
  createEffect(
    on(
      () => props.background,
      (background) => {
        Promise.all(ACCENT_PRESET_OPTIONS.map(async ({ id }) => [id, await resolveAccent(background, id)] as const))
          .then((entries) => {
            if (background === props.background) setSwatches(Object.fromEntries(entries));
          })
          .catch(fail);
      },
    ),
  );

  // The saved custom color, for its swatch and notes.
  createEffect(() => {
    const color = accent();
    const background = props.background;
    if (!color.startsWith("#")) return;
    resolveAccent(background, color)
      .then((palettes) => {
        if (color === accent() && background === props.background) setSaved({ color, palettes });
      })
      .catch(fail);
  });

  // A preview made for the other background is out of date.
  createEffect(
    on(
      () => props.background,
      () => {
        const color = preview()?.color;
        if (color && previewer.active) previewer.ask(color);
      },
      { defer: true },
    ),
  );

  createEffect(() => props.onPreview(preview()?.palettes[paletteKey()] ?? null));
  onCleanup(() => props.onPreview(null));

  /** The custom color to describe: the one being picked, else the saved one. */
  const shown = () => {
    if (preview()) return preview();
    const stored = saved();
    return stored && stored.color === accent() && checked() === "custom" ? stored : null;
  };
  const notes = () => {
    const custom = shown();
    return custom ? accentNotes(custom.palettes[paletteKey()]) : "";
  };

  /** Save `value`; a preview stays on screen until the write has landed. */
  function save(value: string) {
    const epoch = previewer.stop();
    setPicking(false);
    void controller.select(indexOfValue(value)).then(() => previewer.clear(epoch));
  }

  function choose(index: number) {
    const option = OPTIONS[index]!;
    if (option.id === "custom") {
      if (checked() === "custom") return;
      setPicking(true);
      setFieldsOpen(true);
      startCode();
      return;
    }
    setFieldsOpen(false);
    edited = false;
    // Already chosen and not refused: only close what Custom opened.
    if (option.id === accent() && !error()) {
      setPicking(false);
      previewer.clear();
      return;
    }
    save(option.id);
  }

  function commitCode() {
    if (!edited) return;
    const color = parseColorCode(code());
    if (color === null) {
      setInvalid(true);
      return;
    }
    edited = false;
    setCode(color);
    if (color === accent()) previewer.clear();
    else save(color);
  }

  function pick(color: string) {
    edited = true;
    setInvalid(false);
    setCode(color);
    previewer.ask(color);
  }

  function onListKeyDown(event: KeyboardEvent) {
    const action = segmentedKeyAction(event.key);
    if (action === null) return;
    event.preventDefault();
    if (action === "confirm") {
      event.stopPropagation();
      return;
    }
    choose(clampChoiceIndex(checkedIndex() + action, OPTIONS.length));
  }

  const swatchProperties = () =>
    Object.fromEntries(
      Object.entries(swatches()).map(([id, palettes]) => [`--swatch-${id}`, palettes[paletteKey()].accent_edge]),
    );
  /** The Custom swatch's own color; without one it shows the named colors. */
  const customColor = () => shown()?.palettes[paletteKey()].accent_edge;
  const label = () => (checked() === "custom" ? "Custom" : accentLabel(OPTIONS[checkedIndex()]!, props.background));

  return (
    <>
      <div class="appearance-choice">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Accent color: {label()}</p>
          <p class="appearance-choice__help">Marks the active pane, the current file and keyboard focus.</p>
        </div>
        <div class="appearance-choice__controls">
          <button
            type="button"
            class="shell-overlay__btn settings-reset-btn"
            aria-label="Reset Accent color to default"
            disabled={checked() === "brass"}
            onClick={() => choose(0)}
          >
            Reset to default
          </button>
          <div
            class="appearance-swatches"
            role="radiogroup"
            aria-label="Accent color"
            data-testid="appearance-accent-list"
            data-setting-id="appearance.accent"
            tabIndex={0}
            aria-activedescendant={`appearance-accent-option-${checked()}`}
            style={swatchProperties()}
            onKeyDown={onListKeyDown}
          >
            <For each={OPTIONS}>
              {(option, index) => (
                <div
                  id={`appearance-accent-option-${option.id}`}
                  class="appearance-swatch"
                  classList={{ "appearance-swatch--checked": checked() === option.id }}
                  role="radio"
                  aria-checked={checked() === option.id}
                  aria-label={accentLabel(option, props.background)}
                  title={accentLabel(option, props.background)}
                  data-testid={`appearance-accent-${option.id}`}
                  onClick={() => choose(index())}
                >
                  <span
                    class="appearance-swatch__dot"
                    classList={{ "appearance-swatch__dot--any": option.id === "custom" && !customColor() }}
                    style={
                      option.id !== "custom"
                        ? { background: `var(--swatch-${option.id})` }
                        : customColor()
                          ? { background: customColor() }
                          : {}
                    }
                    aria-hidden="true"
                  />
                </div>
              )}
            </For>
          </div>
        </div>
        <Show when={showFields()}>
          <div class="appearance-accent">
            <input
              type="color"
              class="appearance-accent__picker"
              aria-label="Pick a custom accent color"
              title="Pick a color"
              value={pickerColor()}
              onInput={(event) => pick(event.currentTarget.value)}
              onChange={commitCode}
            />
            <input
              type="text"
              class="name-prompt__input appearance-accent__code"
              aria-label="Custom accent color code"
              aria-invalid={invalid()}
              spellcheck={false}
              maxLength={7}
              value={code()}
              onInput={(event) => {
                edited = true;
                setInvalid(false);
                setCode(event.currentTarget.value);
              }}
              onBlur={commitCode}
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                event.stopPropagation();
                commitCode();
              }}
            />
            <p
              class="appearance-accent__note"
              classList={{ "appearance-accent__note--error": invalid() }}
              role="status"
              data-testid="appearance-accent-note"
            >
              {invalid() ? COLOR_CODE_ERROR : notes()}
            </p>
          </div>
        </Show>
      </div>
      <Show when={error()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
    </>
  );
}
