/**
 * Appearance section — the sample listing, the style, the theme tiles, density
 * and icon size, then a closed group with the row, icon and folder tree settings.
 *
 * Decision logic lives in `./appearance.ts` (`ThemeListController` and its
 * twins). This component is the DOM glue.
 *
 * Keyboard: the theme radiogroup owns ArrowLeft/Right/Up/Down in the order the
 * tiles are shown, Enter/Space confirm. Highlight-is-select stays — a
 * keyboard user gets the identical effect a mouse user always had.
 * Density and icon-size use segmented radiogroups with the same
 * highlight-is-select arrows.
 */
import { batch, createSignal, For, onMount, Show } from "solid-js";

import type {
  AccentRoles,
  BackgroundChoice,
  CursorStyleChoice,
  DensityChoice,
  FolderTreeLayout,
  IconSizeChoice,
  RowHoverColorChoice,
  SelectionStyleChoice,
  SystemDarkTheme,
  ThemeChoice,
} from "../generated/api";
import {
  applySelectionOpacity,
  renderedTheme,
  resolveTheme,
  SELECTION_OPACITY_MAX,
  SELECTION_OPACITY_MIN,
} from "../theme";
import {
  clampChoiceIndex,
  loadSettingsSnapshot,
  segmentedKeyAction,
  segmentedKeyDownFor,
  SettingChoiceController,
} from "./setting-controls";
import {
  BACKGROUND_OPTIONS,
  CURSOR_STYLE_OPTIONS,
  cursorStyleLabel,
  CursorStyleListController,
  DENSITY_OPTIONS,
  DensityListController,
  ICON_SIZE_OPTIONS,
  IconSizeListController,
  loadCursorStyle,
  loadDensity,
  loadIconSize,
  loadRowHover,
  loadRowHoverColor,
  loadSelectionOpacity,
  loadSelectionStyle,
  ROW_HOVER_COLOR_OPTIONS,
  RowHoverColorListController,
  selectBackground,
  selectCursorStyle,
  selectDensity,
  selectIconSize,
  selectRowHover,
  selectRowHoverColor,
  SELECTION_STYLE_OPTIONS,
  SelectionStyleListController,
  selectSelectionOpacity,
  selectSelectionStyle,
  selectSystemDarkTheme,
  selectTheme,
  SYSTEM_DARK_OPTIONS,
  THEME_OPTIONS,
  THEME_TILE_OPTIONS,
  themeLabel,
  ThemeListController,
  themeSwatchPanes,
  type ThemeOption,
} from "./appearance";
import { AccentColorSetting } from "./AccentColorSetting";
import { SampleListing } from "./SampleListing.tsx";
import { IconSettings } from "./IconSettings";
import { FolderTreeSettingRow } from "./FolderTreeSettingRow";
import { DateTimeSettings } from "./DateTimeSettings";
import { applyDateTimeFormat } from "../dateTimeFormat";
import { dispatch } from "../coreCommandGateway";

/** Pictured segment order — not DENSITY_OPTIONS insertion order. */
const DENSITY_SEGMENT_IDS = ["compact", "default", "comfortable"] as const;
/** Pictured segment order — not ICON_SIZE_OPTIONS insertion order. */
const ICON_SIZE_SEGMENT_IDS = ["small", "medium", "large"] as const;
/** Segment order for active row indicator style. */
const CURSOR_STYLE_SEGMENT_IDS = ["outline", "thin", "bar", "underline"] as const;
/** Segment order for selected row visual style. */
const SELECTION_STYLE_SEGMENT_IDS = ["fill", "square", "bar", "minimal"] as const;
/** Segment order for hovered row tint colour. */
const ROW_HOVER_COLOR_SEGMENT_IDS = ["subtle", "teal", "green", "purple", "rose"] as const;

export interface AppearanceSectionProps {
  trackWrite?: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
  folderTree?: FolderTreeLayout;
  onFolderTreeSaved?: (layout: FolderTreeLayout) => void;
}

export function AppearanceSection(props: AppearanceSectionProps) {
  const [theme, setTheme] = createSignal<ThemeChoice | null>(null);
  const [highlightIndex, setHighlightIndex] = createSignal(0);
  const [error, setError] = createSignal<string | null>(null);
  const [systemDarkTheme, setSystemDarkTheme] = createSignal<SystemDarkTheme>("dark");
  const [systemDarkIndex, setSystemDarkIndex] = createSignal(0);
  const [systemDarkError, setSystemDarkError] = createSignal<string | null>(null);
  const [background, setBackground] = createSignal<BackgroundChoice>("standard");
  const [backgroundIndex, setBackgroundIndex] = createSignal(0);
  const [backgroundError, setBackgroundError] = createSignal<string | null>(null);
  const [accent, setAccent] = createSignal("brass");
  const [accentPreview, setAccentPreview] = createSignal<AccentRoles | null>(null);
  const [density, setDensity] = createSignal<DensityChoice | null>(null);
  const [densityHighlightIndex, setDensityHighlightIndex] = createSignal(0);
  const [densityError, setDensityError] = createSignal<string | null>(null);
  const [iconSize, setIconSize] = createSignal<IconSizeChoice | null>(null);
  const [iconSizeHighlightIndex, setIconSizeHighlightIndex] = createSignal(0);
  const [iconSizeError, setIconSizeError] = createSignal<string | null>(null);
  const [cursorStyle, setCursorStyle] = createSignal<CursorStyleChoice | null>(null);
  const [cursorStyleHighlightIndex, setCursorStyleHighlightIndex] = createSignal(0);
  const [cursorStyleError, setCursorStyleError] = createSignal<string | null>(null);
  const [selectionStyle, setSelectionStyle] = createSignal<SelectionStyleChoice | null>(null);
  const [selectionStyleHighlightIndex, setSelectionStyleHighlightIndex] = createSignal(0);
  const [selectionStyleError, setSelectionStyleError] = createSignal<string | null>(null);
  const [selectionOpacity, setSelectionOpacity] = createSignal<number | null>(null);
  const [selectionOpacityError, setSelectionOpacityError] = createSignal<string | null>(null);
  let selectionOpacityWriteId = 0;
  const [rowHover, setRowHover] = createSignal<boolean | null>(null);
  const [rowHoverError, setRowHoverError] = createSignal<string | null>(null);
  let rowHoverWriteId = 0;
  const [rowHoverColor, setRowHoverColor] = createSignal<RowHoverColorChoice | null>(null);
  const [rowHoverColorHighlightIndex, setRowHoverColorHighlightIndex] = createSignal(0);
  const [rowHoverColorError, setRowHoverColorError] = createSignal<string | null>(null);

  const track = <A extends unknown[], R>(write: (...args: A) => Promise<R>) =>
    props.trackWrite ? props.trackWrite(write) : write;

  const controller = new ThemeListController(
    {
      onHighlightChange: setHighlightIndex,
      onThemeApplied: setTheme,
      onError: setError,
    },
    track(selectTheme),
  );

  const systemDarkController = new SettingChoiceController<SystemDarkTheme>(
    SYSTEM_DARK_OPTIONS,
    track(selectSystemDarkTheme),
    { onHighlightChange: setSystemDarkIndex, onApplied: setSystemDarkTheme, onError: setSystemDarkError },
  );

  const backgroundController = new SettingChoiceController<BackgroundChoice>(
    BACKGROUND_OPTIONS,
    track(selectBackground),
    { onHighlightChange: setBackgroundIndex, onApplied: setBackground, onError: setBackgroundError },
  );

  const densityController = new DensityListController(
    {
      onHighlightChange: setDensityHighlightIndex,
      onDensityApplied: setDensity,
      onError: setDensityError,
    },
    track(selectDensity),
  );

  // A third control, not a mode of the second: `ui.icon_size` is independent
  // of `ui.density`, so it gets its own controller, its own stored value and
  // its own error line.
  const iconSizeController = new IconSizeListController(
    {
      onHighlightChange: setIconSizeHighlightIndex,
      onIconSizeApplied: setIconSize,
      onError: setIconSizeError,
    },
    track(selectIconSize),
  );

  const cursorStyleController = new CursorStyleListController(
    {
      onHighlightChange: setCursorStyleHighlightIndex,
      onCursorStyleApplied: setCursorStyle,
      onError: setCursorStyleError,
    },
    track(selectCursorStyle),
  );

  const selectionStyleController = new SelectionStyleListController(
    {
      onHighlightChange: setSelectionStyleHighlightIndex,
      onSelectionStyleApplied: setSelectionStyle,
      onError: setSelectionStyleError,
    },
    track(selectSelectionStyle),
  );

  const rowHoverColorController = new RowHoverColorListController(
    {
      onHighlightChange: setRowHoverColorHighlightIndex,
      onRowHoverColorApplied: setRowHoverColor,
      onError: setRowHoverColorError,
    },
    track(selectRowHoverColor),
  );

  const persistRowHover = track(selectRowHover);

  function commitRowHover(next: boolean) {
    const previous = rowHover();
    const writeId = (rowHoverWriteId += 1);
    setRowHoverError(null);
    setRowHover(next);
    void persistRowHover(next)
      .then((persisted) => {
        if (writeId !== rowHoverWriteId) return;
        setRowHover(persisted);
      })
      .catch((err: unknown) => {
        if (writeId !== rowHoverWriteId) return;
        setRowHoverError(err instanceof Error ? err.message : String(err));
        if (previous !== null) {
          setRowHover(previous);
        }
      });
  }

  const persistSelectionOpacity = track(selectSelectionOpacity);

  function previewSelectionOpacity(next: number) {
    setSelectionOpacityError(null);
    setSelectionOpacity(next);
    applySelectionOpacity(next);
  }

  function commitSelectionOpacity(next: number) {
    const previous = selectionOpacity();
    const writeId = (selectionOpacityWriteId += 1);
    setSelectionOpacityError(null);
    void persistSelectionOpacity(next)
      .then((persisted) => {
        if (writeId !== selectionOpacityWriteId) return;
        setSelectionOpacity(persisted);
      })
      .catch((err: unknown) => {
        if (writeId !== selectionOpacityWriteId) return;
        setSelectionOpacityError(err instanceof Error ? err.message : String(err));
        if (previous !== null) {
          setSelectionOpacity(previous);
          applySelectionOpacity(previous);
        }
      });
  }

  onMount(() => {
    // A fresh query on mount, not a signal seeded with a default — the
    // picker must show whatever `Query::Settings` actually holds (F23 /
    // task 4.2), including a theme changed by another surface (the CLI, a
    // hand-edited settings.toml, a previous session) since this window last
    // opened this overlay.
    loadSettingsSnapshot()
      .then(({ ui }) => {
        // One update, so the device-dark row appears with its stored value.
        batch(() => {
          applyDateTimeFormat(ui);
          setAccent(ui.accent ?? "brass");
          setTheme(ui.theme);
          controller.initialize(ui.theme);
          setSystemDarkTheme(ui.system_dark_theme ?? "dark");
          systemDarkController.initialize(ui.system_dark_theme ?? "dark");
          setBackground(ui.background ?? "standard");
          backgroundController.initialize(ui.background ?? "standard");
        });
      })
      .catch((err: unknown) => {
        setError(err instanceof Error ? err.message : String(err));
      });
    // Same mount-time rule for the density picker (ADR-0072).
    loadDensity()
      .then((current) => {
        setDensity(current);
        densityController.initialize(current);
      })
      .catch((err: unknown) => {
        setDensityError(err instanceof Error ? err.message : String(err));
      });
    // …and for the icon-size picker.
    loadIconSize()
      .then((current) => {
        setIconSize(current);
        iconSizeController.initialize(current);
      })
      .catch((err: unknown) => {
        setIconSizeError(err instanceof Error ? err.message : String(err));
      });
    // …and for the active-row indicator picker.
    loadCursorStyle()
      .then((current) => {
        setCursorStyle(current);
        cursorStyleController.initialize(current);
      })
      .catch((err: unknown) => {
        setCursorStyleError(err instanceof Error ? err.message : String(err));
      });
    // …and for the selected-rows style and opacity pickers.
    loadSelectionStyle()
      .then((current) => {
        setSelectionStyle(current);
        selectionStyleController.initialize(current);
      })
      .catch((err: unknown) => {
        setSelectionStyleError(err instanceof Error ? err.message : String(err));
      });
    loadSelectionOpacity()
      .then((current) => {
        setSelectionOpacity(current);
      })
      .catch((err: unknown) => {
        setSelectionOpacityError(err instanceof Error ? err.message : String(err));
      });
    loadRowHover()
      .then((current) => {
        setRowHover(current);
      })
      .catch((err: unknown) => {
        setRowHoverError(err instanceof Error ? err.message : String(err));
      });
    loadRowHoverColor()
      .then((current) => {
        setRowHoverColor(current);
        rowHoverColorController.initialize(current);
      })
      .catch((err: unknown) => {
        setRowHoverColorError(err instanceof Error ? err.message : String(err));
      });
  });

  function listKeyDownFor(
    target:
      | DensityListController
      | IconSizeListController
      | CursorStyleListController
      | SelectionStyleListController
      | RowHoverColorListController,
  ) {
    return (event: KeyboardEvent) => {
      const ids =
        target === rowHoverColorController
          ? ROW_HOVER_COLOR_SEGMENT_IDS
          : target === selectionStyleController
            ? SELECTION_STYLE_SEGMENT_IDS
            : target === cursorStyleController
              ? CURSOR_STYLE_SEGMENT_IDS
              : target === iconSizeController
                ? ICON_SIZE_SEGMENT_IDS
                : DENSITY_SEGMENT_IDS;
      const options =
        target === rowHoverColorController
          ? ROW_HOVER_COLOR_OPTIONS
          : target === selectionStyleController
            ? SELECTION_STYLE_OPTIONS
            : target === cursorStyleController
              ? CURSOR_STYLE_OPTIONS
              : target === iconSizeController
                ? ICON_SIZE_OPTIONS
                : DENSITY_OPTIONS;
      const arrow =
        event.key === "ArrowDown" || event.key === "ArrowRight"
          ? 1
          : event.key === "ArrowUp" || event.key === "ArrowLeft"
            ? -1
            : 0;
      if (arrow !== 0) {
        event.preventDefault();
        // Walk DENSITY_OPTIONS / ICON_SIZE_OPTIONS / CURSOR_STYLE_OPTIONS /
        // SELECTION_STYLE_OPTIONS order.
        const visible = new Set<string>(ids);
        let next = target.highlightIndex();
        for (let step = 0; step < options.length; step += 1) {
          next = clampChoiceIndex(next + arrow, options.length);
          const id = options[next]?.id;
          if (id && visible.has(id)) {
            void target.select(next);
            return;
          }
        }
        return;
      }
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        event.stopPropagation();
        void target.confirmHighlighted();
      }
    };
  }

  /** The theme tiles step in the order shown, not in the stored option order. */
  function onThemeKeyDown(event: KeyboardEvent) {
    const action = segmentedKeyAction(event.key);
    if (action === null) return;
    event.preventDefault();
    if (action === "confirm") {
      event.stopPropagation();
      void controller.confirmHighlighted();
      return;
    }
    const current = THEME_TILE_OPTIONS.findIndex(
      (option) => option.id === THEME_OPTIONS[controller.highlightIndex()]?.id,
    );
    selectThemeId(THEME_TILE_OPTIONS[clampChoiceIndex(current + action, THEME_TILE_OPTIONS.length)]!.id);
  }

  const onDensityListKeyDown = listKeyDownFor(densityController);
  const onIconSizeListKeyDown = listKeyDownFor(iconSizeController);
  const onCursorStyleListKeyDown = listKeyDownFor(cursorStyleController);
  const onSelectionStyleListKeyDown = listKeyDownFor(selectionStyleController);
  const onRowHoverColorListKeyDown = listKeyDownFor(rowHoverColorController);

  function selectThemeId(id: ThemeChoice) {
    const index = THEME_OPTIONS.findIndex((option) => option.id === id);
    if (index >= 0) void controller.select(index);
  }

  function tileSelected(id: ThemeChoice): boolean {
    return THEME_OPTIONS[highlightIndex()]?.id === id;
  }

  return (
    <>
      <h3 class="settings-overlay__panel-title">Appearance</h3>
      <p class="settings-overlay__panel-copy">Make Quickthorn comfortable for the way you work.</p>
      <SampleListing accent={accentPreview()} />
      <div class="appearance-choice appearance-choice--wraps">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Style</p>
          <p class="appearance-choice__help">Changes the colors, controls and default accent for every theme.</p>
        </div>
        <Show when={theme()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
          <div class="appearance-choice__controls">
            <button
              type="button"
              class="shell-overlay__btn settings-reset-btn"
              aria-label="Reset Style to default"
              disabled={background() === "standard"}
              onClick={() => void backgroundController.select(0)}
            >
              Reset to default
            </button>
            <div
              class="appearance-segmented"
              role="radiogroup"
              aria-label="Style"
              data-testid="appearance-background-list"
              data-setting-id="appearance.background"
              tabIndex={0}
              aria-activedescendant={`appearance-background-option-${BACKGROUND_OPTIONS[backgroundIndex()]?.id}`}
              onKeyDown={segmentedKeyDownFor(backgroundController, BACKGROUND_OPTIONS.length)}
            >
              <For each={BACKGROUND_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`appearance-background-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === backgroundIndex() }}
                    role="radio"
                    aria-checked={index() === backgroundIndex()}
                    data-testid={`appearance-background-${option.id}`}
                    onClick={() => void backgroundController.select(index())}
                  >
                    <span class="appearance-segment__label">{option.label}</span>
                  </div>
                )}
              </For>
            </div>
          </div>
        </Show>
      </div>
      <Show when={backgroundError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
      <Show when={theme()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
        <p class="appearance-group__label">Theme</p>
        <div class="appearance-theme">
          <div
            class="appearance-theme-tiles"
            role="radiogroup"
            aria-label="Theme"
            data-testid="appearance-theme-list"
            data-setting-id="appearance.theme"
            tabIndex={0}
            aria-activedescendant={`appearance-theme-option-${THEME_OPTIONS[highlightIndex()]?.id}`}
            onKeyDown={onThemeKeyDown}
          >
            <For each={THEME_TILE_OPTIONS}>
              {(option) => (
                <ThemeTile
                  option={option}
                  background={background()}
                  systemDarkTheme={systemDarkTheme()}
                  selected={tileSelected(option.id)}
                  onSelect={() => selectThemeId(option.id)}
                />
              )}
            </For>
          </div>
        </div>
      </Show>
      <Show when={error()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
      <Show when={theme() === "system"}>
        <div class="appearance-choice appearance-choice--wraps appearance-choice--under-tiles">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label">When your device is dark</p>
            <p class="appearance-choice__help">System uses {themeLabel("light", background())} when your device is light.</p>
          </div>
          <div class="appearance-choice__controls">
            <button
              type="button"
              class="shell-overlay__btn settings-reset-btn"
              aria-label="Reset When your device is dark to default"
              disabled={systemDarkTheme() === "dark"}
              onClick={() => void systemDarkController.select(0)}
            >
              Reset to default
            </button>
            <div
              class="appearance-segmented"
              role="radiogroup"
              aria-label="When your device is dark"
              data-testid="appearance-system-dark-list"
              data-setting-id="appearance.system-dark-theme"
              tabIndex={0}
              aria-activedescendant={`appearance-system-dark-option-${SYSTEM_DARK_OPTIONS[systemDarkIndex()]?.id}`}
              onKeyDown={segmentedKeyDownFor(systemDarkController, SYSTEM_DARK_OPTIONS.length)}
            >
              <For each={SYSTEM_DARK_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`appearance-system-dark-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === systemDarkIndex() }}
                    role="radio"
                    aria-checked={index() === systemDarkIndex()}
                    data-testid={`appearance-system-dark-${option.id}`}
                    onClick={() => void systemDarkController.select(index())}
                  >
                    <span class="appearance-segment__label">{themeLabel(option.id, background())}</span>
                  </div>
                )}
              </For>
            </div>
          </div>
        </div>
      </Show>
      <Show when={systemDarkError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
      <hr class="settings-overlay__divider" />
      <Show when={theme()}>
        {(stored) => (
          <AccentColorSetting
            initial={accent()}
            background={background()}
            theme={renderedTheme() ?? resolveTheme(stored(), systemDarkTheme(), false)}
            onPreview={setAccentPreview}
            trackWrite={track}
          />
        )}
      </Show>
      <div class="appearance-choice">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Density</p>
          <p class="appearance-choice__help">Choose how many files fit in a pane.</p>
        </div>
        <Show when={density()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
          <div
            class="appearance-segmented"
            role="radiogroup"
            aria-label="Density"
            data-testid="appearance-density-list"
            data-setting-id="appearance.density"
            tabIndex={0}
            aria-activedescendant={`appearance-density-option-${DENSITY_OPTIONS[densityHighlightIndex()]?.id}`}
            onKeyDown={onDensityListKeyDown}
          >
            <For each={DENSITY_OPTIONS}>
              {(option, index) => (
                <div
                  id={`appearance-density-option-${option.id}`}
                  class="appearance-segment"
                  classList={{ "appearance-segment--selected": index() === densityHighlightIndex() }}
                  style={{ order: String(DENSITY_SEGMENT_IDS.indexOf(option.id)) }}
                  role="radio"
                  aria-checked={index() === densityHighlightIndex()}
                  data-testid={`appearance-density-${option.id}`}
                  onClick={() => densityController.select(index())}
                >
                  <span class="appearance-segment__label">{option.label}</span>
                </div>
              )}
            </For>
          </div>
        </Show>
      </div>
      <Show when={densityError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
      <div class="appearance-choice">
        <div class="appearance-choice__copy">
          <p class="appearance-choice__label">Icon size</p>
          <p class="appearance-choice__help">Independent of row density.</p>
        </div>
        <Show when={iconSize()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
          <div
            class="appearance-segmented"
            role="radiogroup"
            aria-label="Icon size"
            data-testid="appearance-icon-size-list"
            data-setting-id="appearance.icon-size"
            tabIndex={0}
            aria-activedescendant={`appearance-icon-size-option-${ICON_SIZE_OPTIONS[iconSizeHighlightIndex()]?.id}`}
            onKeyDown={onIconSizeListKeyDown}
          >
            <For each={ICON_SIZE_OPTIONS}>
              {(option, index) => (
                <div
                  id={`appearance-icon-size-option-${option.id}`}
                  class="appearance-segment"
                  classList={{ "appearance-segment--selected": index() === iconSizeHighlightIndex() }}
                  style={{ order: String(ICON_SIZE_SEGMENT_IDS.indexOf(option.id)) }}
                  role="radio"
                  aria-checked={index() === iconSizeHighlightIndex()}
                  data-testid={`appearance-icon-size-${option.id}`}
                  onClick={() => iconSizeController.select(index())}
                >
                  <span class="appearance-segment__label">{option.label}</span>
                </div>
              )}
            </For>
          </div>
        </Show>
      </div>
      <Show when={iconSizeError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
      <DateTimeSettings trackWrite={track} />
      <details class="appearance-more">
        <summary class="appearance-more__summary">Rows, icons and more</summary>
        <IconSettings trackWrite={track} />
        <div class="appearance-choice">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label">Active row</p>
            <p class="appearance-choice__help">Choose how the active row indicator is drawn.</p>
          </div>
          <Show when={cursorStyle()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
            <div
              class="appearance-segmented appearance-segmented--wide"
              role="radiogroup"
              aria-label="Active row"
              data-testid="appearance-cursor-style-list"
              data-setting-id="appearance.cursor-style"
              tabIndex={0}
              aria-activedescendant={`appearance-cursor-style-option-${CURSOR_STYLE_OPTIONS[cursorStyleHighlightIndex()]?.id}`}
              onKeyDown={onCursorStyleListKeyDown}
            >
              <For each={CURSOR_STYLE_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`appearance-cursor-style-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === cursorStyleHighlightIndex() }}
                    style={{ order: String(CURSOR_STYLE_SEGMENT_IDS.indexOf(option.id)) }}
                    role="radio"
                    aria-checked={index() === cursorStyleHighlightIndex()}
                    data-testid={`appearance-cursor-style-${option.id}`}
                    onClick={() => cursorStyleController.select(index())}
                  >
                    <span class="appearance-segment__label">{cursorStyleLabel(option, background())}</span>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
        <Show when={cursorStyleError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
        <div class="appearance-choice">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label">Selected rows</p>
            <p class="appearance-choice__help">Choose how marked rows are highlighted.</p>
          </div>
          <Show when={selectionStyle()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
            <div
              class="appearance-segmented appearance-segmented--wide"
              role="radiogroup"
              aria-label="Selected rows"
              data-testid="appearance-selection-style-list"
              data-setting-id="appearance.selection-style"
              tabIndex={0}
              aria-activedescendant={`appearance-selection-style-option-${SELECTION_STYLE_OPTIONS[selectionStyleHighlightIndex()]?.id}`}
              onKeyDown={onSelectionStyleListKeyDown}
            >
              <For each={SELECTION_STYLE_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`appearance-selection-style-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === selectionStyleHighlightIndex() }}
                    style={{ order: String(SELECTION_STYLE_SEGMENT_IDS.indexOf(option.id)) }}
                    role="radio"
                    aria-checked={index() === selectionStyleHighlightIndex()}
                    data-testid={`appearance-selection-style-${option.id}`}
                    onClick={() => selectionStyleController.select(index())}
                  >
                    <span class="appearance-segment__label">{option.label}</span>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
        <Show when={selectionStyleError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
        <div class="appearance-choice">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="appearance-selection-opacity-input">
              Selection opacity
            </label>
            <p class="appearance-choice__help">Adjust the selection fill strength.</p>
          </div>
          <Show when={selectionOpacity() !== null} fallback={<p class="shell-overlay__loading">Loading…</p>}>
            <div class="appearance-opacity">
              <input
                id="appearance-selection-opacity-input"
                class="appearance-opacity__slider"
                type="range"
                min={SELECTION_OPACITY_MIN}
                max={SELECTION_OPACITY_MAX}
                step={5}
                value={selectionOpacity() ?? SELECTION_OPACITY_MAX}
                aria-label="Selection opacity"
                data-testid="appearance-selection-opacity"
                data-setting-id="appearance.selection-opacity"
                onInput={(event) => previewSelectionOpacity(Number(event.currentTarget.value))}
                onChange={(event) => commitSelectionOpacity(Number(event.currentTarget.value))}
              />
              <span
                class="appearance-opacity__value"
                data-testid="appearance-selection-opacity-value"
              >
                {selectionOpacity()}%
              </span>
            </div>
          </Show>
        </div>
        <Show when={selectionOpacityError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
        <div class="appearance-choice">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="appearance-row-hover-input">
              Row hover highlight
            </label>
            <p class="appearance-choice__help" id="appearance-row-hover-help">
              Highlight the file row under the mouse pointer. Applies immediately.
            </p>
          </div>
          <Show when={rowHover() !== null} fallback={<p class="shell-overlay__loading">Loading…</p>}>
            <div class="appearance-choice__controls">
              <button
                type="button"
                class="shell-overlay__btn settings-reset-btn"
                aria-label="Reset Row hover highlight to default"
                disabled={rowHover() === true}
                onClick={() => commitRowHover(true)}
              >
                Reset to default
              </button>
              <input
                id="appearance-row-hover-input"
                class="settings-switch"
                type="checkbox"
                checked={rowHover() ?? true}
                data-testid="appearance-row-hover"
                data-setting-id="appearance.row-hover"
                aria-describedby="appearance-row-hover-help"
                onChange={(event) => commitRowHover(event.currentTarget.checked)}
              />
            </div>
          </Show>
        </div>
        <Show when={rowHoverError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
        <div
          class="appearance-choice"
          classList={{ "appearance-choice--muted": rowHover() === false }}
        >
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label">Row hover color</p>
            <p class="appearance-choice__help">
              {rowHover() === false
                ? "Row hover highlight is off. Turn it on above to show this tint."
                : "Choose the tint shown under the mouse pointer. Stays distinct from the active row and selected rows."}
            </p>
          </div>
          <Show when={rowHoverColor()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
            <div class="appearance-choice__controls">
              <button
                type="button"
                class="shell-overlay__btn settings-reset-btn"
                aria-label="Reset Row hover color to default"
                disabled={rowHoverColor() === "subtle"}
                onClick={() => void rowHoverColorController.select(0)}
              >
                Reset to default
              </button>
              <div
                class="appearance-segmented appearance-segmented--colors"
                role="radiogroup"
                aria-label="Row hover color"
                data-testid="appearance-row-hover-color-list"
                data-setting-id="appearance.row-hover-color"
                tabIndex={0}
                aria-activedescendant={`appearance-row-hover-color-option-${ROW_HOVER_COLOR_OPTIONS[rowHoverColorHighlightIndex()]?.id}`}
                onKeyDown={onRowHoverColorListKeyDown}
              >
                <For each={ROW_HOVER_COLOR_OPTIONS}>
                  {(option, index) => (
                    <div
                      id={`appearance-row-hover-color-option-${option.id}`}
                      class="appearance-segment"
                      classList={{ "appearance-segment--selected": index() === rowHoverColorHighlightIndex() }}
                      style={{ order: String(ROW_HOVER_COLOR_SEGMENT_IDS.indexOf(option.id)) }}
                      role="radio"
                      aria-checked={index() === rowHoverColorHighlightIndex()}
                      data-testid={`appearance-row-hover-color-${option.id}`}
                      onClick={() => void rowHoverColorController.select(index())}
                    >
                      <span
                        class={`appearance-segment__swatch appearance-segment__swatch--${option.id}`}
                        aria-hidden="true"
                      />
                      <span class="appearance-segment__label">{option.label}</span>
                    </div>
                  )}
                </For>
              </div>
            </div>
          </Show>
        </div>
        <Show when={rowHoverColorError()}>{(text) => <p class="shell-overlay__error">{text()}</p>}</Show>
        <hr class="settings-overlay__divider" />
        <FolderTreeSettingRow value={props.folderTree ?? "off"} dispatch={track(dispatch)} onSaved={props.onFolderTreeSaved} />
      </details>
    </>
  );
}

function ThemeTile(props: {
  option: ThemeOption;
  background: BackgroundChoice;
  systemDarkTheme: SystemDarkTheme;
  selected: boolean;
  onSelect: () => void;
}) {
  return (
    <div
      id={`appearance-theme-option-${props.option.id}`}
      class="appearance-theme-tile"
      classList={{
        "appearance-theme-tile--selected": props.selected,
        "shell-overlay__row--active": props.selected,
      }}
      role="radio"
      aria-checked={props.selected}
      data-testid={`appearance-theme-${props.option.id}`}
      onClick={props.onSelect}
    >
      <ThemeScene id={props.option.id} systemDarkTheme={props.systemDarkTheme} />
      <span class="appearance-theme-tile__check" aria-hidden="true" />
      <div class="appearance-theme-tile__caption">
        <span class="appearance-theme-tile__name">{themeLabel(props.option.id, props.background)}</span>
        <Show when={props.option.id === "system"}>
          <span class="appearance-theme-tile__sub">Match your device</span>
        </Show>
      </div>
    </div>
  );
}

/**
 * Miniature two-pane workspace, drawn from the real role tokens: each half
 * carries `data-theme`, and `tokens.css` re-picks the theme's roles under
 * `.appearance-theme-tile__scene[data-theme]`, so the tile shows the theme's
 * own surfaces, folder ink, selection fill and cursor — not a
 * hand-picked approximation. System splits the light theme | the chosen dark one.
 */
interface SceneRow {
  kind: "dir" | "file";
  width: string;
  state?: "selected" | "cursor";
}

const SCENE_LEFT: readonly SceneRow[] = [
  { kind: "dir", width: "44%" },
  { kind: "dir", width: "36%" },
  { kind: "dir", width: "40%" },
  { kind: "file", width: "52%" },
  { kind: "file", width: "46%", state: "selected" },
  { kind: "file", width: "38%" },
];

const SCENE_RIGHT: readonly SceneRow[] = [
  { kind: "dir", width: "40%" },
  { kind: "dir", width: "48%" },
  { kind: "dir", width: "34%" },
  { kind: "file", width: "50%" },
  { kind: "dir", width: "42%", state: "cursor" },
  { kind: "file", width: "36%" },
];

function ThemeScene(props: { id: ThemeChoice; systemDarkTheme: SystemDarkTheme }) {
  const halves = () => {
    const [left, right] = themeSwatchPanes(props.id, props.systemDarkTheme);
    return [
      { theme: left, rows: SCENE_LEFT },
      { theme: right, rows: SCENE_RIGHT },
    ];
  };
  return (
    <div class="appearance-theme-tile__preview" aria-hidden="true">
      <For each={halves()}>
        {(half) => (
          <div class="appearance-theme-tile__scene" data-theme={half.theme}>
            <div class="appearance-theme-tile__chrome">
              <span class="appearance-theme-tile__bar appearance-theme-tile__bar--wide" />
              <span class="appearance-theme-tile__bar" />
              <span class="appearance-theme-tile__bar" />
            </div>
            <div class="appearance-theme-tile__head">
              <span class="appearance-theme-tile__bar" />
              <span class="appearance-theme-tile__bar appearance-theme-tile__bar--size" />
            </div>
            <For each={half.rows}>
              {(row) => (
                <div
                  class="appearance-theme-tile__row"
                  classList={{
                    "appearance-theme-tile__row--dir": row.kind === "dir",
                    "appearance-theme-tile__row--selected": row.state === "selected",
                    "appearance-theme-tile__row--cursor": row.state === "cursor",
                  }}
                >
                  <span class="appearance-theme-tile__glyph" />
                  <span
                    class="appearance-theme-tile__bar appearance-theme-tile__bar--name"
                    style={{ width: row.width }}
                  />
                  <span class="appearance-theme-tile__bar appearance-theme-tile__bar--size" />
                </div>
              )}
            </For>
          </div>
        )}
      </For>
    </div>
  );
}
