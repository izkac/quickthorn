import { createSignal, For, Show } from "solid-js";
import type { ColumnSetId, ThumbnailSize } from "../generated/api";
import { SettingChoiceController, segmentedKeyDownFor, type SettingChoiceOption } from "./setting-controls";
import {
  AUTO_VIEW_HELP, AUTO_VIEW_LABEL, writeAutoView,
  COLUMN_SET_OPTIONS, DEFAULT_COLUMN_SET_HELP, DEFAULT_COLUMN_SET_LABEL, parseCacheMb, THUMBNAIL_CACHE_DEFAULT_MB,
  THUMBNAIL_CACHE_HELP, THUMBNAIL_CACHE_LABEL, THUMBNAIL_SIZE_HELP, THUMBNAIL_SIZE_LABEL, THUMBNAIL_SIZE_OPTIONS,
  writeDefaultColumnSet, writeThumbnailCacheMb, writeThumbnailSize, type ThumbnailSettings,
} from "./thumbnailSettings";

const message = (err: unknown) => (err instanceof Error ? err.message : String(err));

/** One segmented choice row, as General's other choices render it. */
function ChoiceRow<T extends string>(props: {
  id: string;
  settingId: string;
  label: string;
  help: string;
  options: readonly SettingChoiceOption<T>[];
  defaultValue: T;
  initial: T;
  write: (value: T) => Promise<T>;
  onError: (text: string | null) => void;
}) {
  const [highlight, setHighlight] = createSignal(0);
  const controller = new SettingChoiceController(props.options, props.write, {
    onHighlightChange: setHighlight,
    onApplied: () => {},
    onError: props.onError,
  });
  controller.initialize(props.initial);
  const defaultIndex = controller.indexOf(props.defaultValue);
  const onKeyDown = segmentedKeyDownFor<T>(controller, props.options.length);
  return (
    <div class="appearance-choice settings-row">
      <div class="appearance-choice__copy">
        <p class="appearance-choice__label" id={`${props.id}-label`}>{props.label}</p>
        <p class="appearance-choice__help">{props.help}</p>
      </div>
      <div class="settings-row__control">
        <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${props.label} to default`}
          disabled={highlight() === defaultIndex}
          onClick={() => void controller.select(defaultIndex)}>
          Reset to default
        </button>
        <div class="appearance-segmented" role="radiogroup" aria-labelledby={`${props.id}-label`}
          data-testid={`${props.id}-list`} data-setting-id={props.settingId} tabIndex={0}
          aria-activedescendant={`${props.id}-option-${props.options[highlight()]?.id}`} onKeyDown={onKeyDown}>
          <For each={props.options}>
            {(option, index) => (
              <div id={`${props.id}-option-${option.id}`} class="appearance-segment"
                classList={{ "appearance-segment--selected": index() === highlight() }}
                role="radio" aria-checked={index() === highlight()} data-testid={`${props.id}-${option.id}`}
                onClick={() => void controller.select(index())}>
                <span class="appearance-segment__label">{option.label}</span>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}

/** Settings → General → Thumbnails and columns. */
export function ThumbnailSettingsGroup(props: { initial: ThumbnailSettings }) {
  const [error, setError] = createSignal<string | null>(null);
  const [cacheText, setCacheText] = createSignal(String(props.initial.cacheMb));
  const [cacheError, setCacheError] = createSignal<string | null>(null);

  async function commitCache() {
    const mb = parseCacheMb(cacheText());
    if (mb == null) {
      setCacheError("Enter a whole number of MB from 8 to 1024.");
      return;
    }
    setCacheError(null);
    try {
      setCacheText(String(await writeThumbnailCacheMb(mb)));
    } catch (err) {
      setCacheError(message(err));
    }
  }

  return (
    <>
      <ChoiceRow<"off" | "on"> id="general-auto-view" settingId="ui.auto_view"
        label={AUTO_VIEW_LABEL} help={AUTO_VIEW_HELP} options={[{ id: "off", label: "Off" }, { id: "on", label: "On" }]}
        defaultValue="off" initial={props.initial.autoView} write={writeAutoView} onError={setError} />
      <ChoiceRow<ThumbnailSize> id="general-thumbnail-size" settingId="ui.thumbnail_size"
        label={THUMBNAIL_SIZE_LABEL} help={THUMBNAIL_SIZE_HELP} options={THUMBNAIL_SIZE_OPTIONS}
        defaultValue="medium" initial={props.initial.size} write={writeThumbnailSize} onError={setError} />
      <ChoiceRow<ColumnSetId> id="general-default-column-set" settingId="ui.default_column_set"
        label={DEFAULT_COLUMN_SET_LABEL} help={DEFAULT_COLUMN_SET_HELP} options={COLUMN_SET_OPTIONS}
        defaultValue="default" initial={props.initial.columnSet} write={writeDefaultColumnSet} onError={setError} />
      <Show when={error()}>
        {(text) => <p class="shell-overlay__error" role="alert" data-testid="general-thumbnail-error">{text()}</p>}
      </Show>
      <div class="appearance-choice settings-row">
        <div class="appearance-choice__copy">
          <label class="appearance-choice__label" for="general-thumbnail-cache">{THUMBNAIL_CACHE_LABEL}</label>
          <p class="appearance-choice__help" id="general-thumbnail-cache-help">{THUMBNAIL_CACHE_HELP}</p>
        </div>
        <div class="settings-row__control">
          <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${THUMBNAIL_CACHE_LABEL} to default`}
            disabled={cacheText() === String(THUMBNAIL_CACHE_DEFAULT_MB)}
            onClick={() => { setCacheText(String(THUMBNAIL_CACHE_DEFAULT_MB)); void commitCache(); }}>
            Reset to default
          </button>
          <input id="general-thumbnail-cache" class="shell-overlay__filter history-settings__number" type="text"
            inputmode="numeric" autocomplete="off" data-setting-id="ui.thumbnail_cache_max_mb"
            data-testid="general-thumbnail-cache" aria-describedby="general-thumbnail-cache-help"
            aria-invalid={cacheError() ? "true" : undefined} value={cacheText()}
            onInput={(event) => setCacheText(event.currentTarget.value)}
            onKeyDown={(event) => { if (event.key === "Enter") void commitCache(); }}
            onChange={() => void commitCache()} />
        </div>
      </div>
      <Show when={cacheError()}>
        {(text) => <p class="shell-overlay__error" role="alert" data-testid="general-thumbnail-cache-error">{text()}</p>}
      </Show>
    </>
  );
}
