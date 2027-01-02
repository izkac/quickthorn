/**
 * General section of the Config UI (tasks 6.2 + 6.3, restyled to the
 * Appearance standard by task 02-7): how the panel lists a directory, how
 * careful a permanent delete or a trash is, and — when something went wrong
 * at startup — why.
 *
 * Logic lives in `./general.ts` and `./diagnostics.ts` (and under them
 * `./setting-controls.ts`), all unit tested; this file is DOM glue only, the
 * same split every other section in this directory uses.
 *
 * # Keyboard-first
 *
 * The booleans are native `<input type="checkbox" class="settings-switch">`
 * — Tab stops for free, toggled with Space, each with a sibling `<label>`
 * whose `for` reaches the whole row for a mouse. The two sort pickers are
 * `role="radiogroup"` `appearance-segmented` pills — the same idiom
 * `AppearanceSection.tsx`'s Density/Icon-size pickers use — driven by
 * `segmentedKeyAction` (`./setting-controls.ts`).
 *
 * # Why the config-load diagnostics are *also* here
 *
 * They are on the statusbar too (`main.tsx`), which is where a user actually
 * notices them — see `./diagnostics.ts`'s header for that argument. This
 * section is the place someone who *is* looking can see all five stores at
 * once, including the queue, whose statusbar line is fed by `QueueStatus`.
 * Nothing is rendered at all when every store loaded cleanly: an empty
 * problems card is noise, and the spec requires a healthy start to report
 * nothing.
 */
import { ThumbnailSettingsGroup } from "./ThumbnailSettingsGroup";
import { thumbnailSettingsFrom, type ThumbnailSettings } from "./thumbnailSettings";
import { createSignal, For, onMount, Show } from "solid-js";
import {
  CONTEXT_MENU_MODE_HELP,
  CONTEXT_MENU_MODE_LABEL,
  ELEVATED_RETRY_HELP,
  ELEVATED_RETRY_LABEL,
  MOUSE_BACK_BUTTON_HELP,
  MOUSE_BACK_BUTTON_LABEL,
} from "./settingsSearch";
import { ClipboardSettingsGroup } from "./ClipboardSettingsGroup";
import { TransferSettingsGroup } from "./TransferSettingsGroup";
import { UpdateSettingsGroup } from "./UpdateSettingsGroup";
import type { Updates } from "../updates/updates";
import { FindIndexSettingRow } from "./FindIndexSettingRow";
import { HistorySettingsGroup } from "./HistorySettingsGroup";
import { historyLimitsFrom, type HistoryLimits } from "./historySettings";
import { UndoSettingsGroup } from "./UndoSettingsGroup";
import { undoLimitsFrom, type UndoLimits } from "./undoSettings";
import { SuggestionSettingsGroup } from "./SuggestionSettingsGroup";

import type { ClipboardSettings, ContextMenuMode, FindIndexSetting, MouseBackButton, SortDirection, SortKey, TransferSettingsSnapshot, UpdatesSettings } from "../generated/api";
import { configProblems, loadConfigDiagnostics, type ConfigProblem } from "./diagnostics";
import {
  CONTEXT_MENU_MODE_OPTIONS,
  createConfirmDeleteController,
  createConfirmTrashController,
  createContextMenuModeController,
  createFnBarHiddenController,
  createMouseBackButtonController,
  createProjectPlacesController,
  createRecordRecentFoldersController,
  createShowHiddenController,
  createSortDirectionController,
  createSortKeyController,
  generalSettingsFrom,
  MOUSE_BACK_BUTTON_OPTIONS,
  projectPlacesFrom,
  SORT_DIRECTION_OPTIONS,
  SORT_KEY_OPTIONS,
} from "./general";
import {
  loadSettingsSnapshot,
  segmentedKeyDownFor,
  SettingToggleController,
  updateSettings,
} from "./setting-controls";

export function GeneralSection(props: {
  onHistorySettingsSaved?: () => void;
  onUndoSettingsSaved?: () => void;
  onContextMenuModeSaved?: (mode: ContextMenuMode) => void;
  onMouseBackButtonSaved?: (choice: MouseBackButton) => void;
  onClipboardSaved?: (settings: ClipboardSettings) => void;
  updates?: Updates;
}) {
  const [showHidden, setShowHidden] = createSignal(false);
  const [confirmDelete, setConfirmDelete] = createSignal(true);
  const [offerElevated, setOfferElevated] = createSignal(true);
  const [confirmTrash, setConfirmTrash] = createSignal(true);
  const [fnBarHidden, setFnBarHidden] = createSignal(false);
  const [showDock, setShowDock] = createSignal(true);
  const [recordRecentFolders, setRecordRecentFolders] = createSignal(true);
  const [projectPlaces, setProjectPlaces] = createSignal(true);
  const [sortKeyHighlight, setSortKeyHighlight] = createSignal(0);
  const [sortDirectionHighlight, setSortDirectionHighlight] = createSignal(0);
  const [contextMenuHighlight, setContextMenuHighlight] = createSignal(0);
  const [mouseBackHighlight, setMouseBackHighlight] = createSignal(0);
  const [error, setError] = createSignal<string | null>(null);
  const [problems, setProblems] = createSignal<ConfigProblem[]>([]);
  const [transfer, setTransfer] = createSignal<TransferSettingsSnapshot | null>();
  const [clipboard, setClipboard] = createSignal<ClipboardSettings>();
  const [updates, setUpdates] = createSignal<UpdatesSettings>();
  const [loaded, setLoaded] = createSignal(false);
  const [indexDefault, setIndexDefault] = createSignal<FindIndexSetting>("auto");
  const [historyLimits, setHistoryLimits] = createSignal<HistoryLimits | null>(null);
  const [undoLimits, setUndoLimits] = createSignal<UndoLimits | null>(null);
  const [thumbnails, setThumbnails] = createSignal<ThumbnailSettings | null>(null);

  const hidden = createShowHiddenController({ onValueChange: setShowHidden, onError: setError });
  const confirm = createConfirmDeleteController({
    onValueChange: setConfirmDelete,
    onError: setError,
  });
  const elevated = new SettingToggleController(
    async value => (await updateSettings({ offer_elevated_retry: value })).safety.offer_elevated_retry ?? true,
    { onValueChange: setOfferElevated, onError: setError },
  );
  const confirmTrashCtrl = createConfirmTrashController({
    onValueChange: setConfirmTrash,
    onError: setError,
  });
  const fnBar = createFnBarHiddenController({ onValueChange: setFnBarHidden, onError: setError });
  const commandDock = new SettingToggleController(
    async value => (await updateSettings({ command_dock: value })).ui.command_dock ?? true,
    { onValueChange: setShowDock, onError: setError },
  );
  const recentFolders = createRecordRecentFoldersController({ onValueChange: setRecordRecentFolders, onError: setError });
  const places = createProjectPlacesController({ onValueChange: setProjectPlaces, onError: setError });
  const sortKey = createSortKeyController({
    onHighlightChange: setSortKeyHighlight,
    onApplied: () => {},
    onError: setError,
  });
  const sortDirection = createSortDirectionController({
    onHighlightChange: setSortDirectionHighlight,
    onApplied: () => {},
    onError: setError,
  });
  const contextMenuMode = createContextMenuModeController({
    onHighlightChange: setContextMenuHighlight,
    onApplied: (mode) => props.onContextMenuModeSaved?.(mode),
    onError: setError,
  });
  const mouseBackButton = createMouseBackButtonController({
    onHighlightChange: setMouseBackHighlight,
    onApplied: (choice) => props.onMouseBackButtonSaved?.(choice),
    onError: setError,
  });

  onMount(() => {
    loadSettingsSnapshot()
      .then((snapshot) => {
        const settings = generalSettingsFrom(snapshot);
        hidden.initialize(settings.showHidden);
        confirm.initialize(settings.confirmPermanentDelete);
        confirmTrashCtrl.initialize(settings.confirmTrash);
        elevated.initialize(snapshot.safety.offer_elevated_retry ?? true);
        fnBar.initialize(settings.fnBarHidden);
        commandDock.initialize(snapshot.ui.command_dock ?? true);
        recentFolders.initialize(settings.recordRecentFolders);
        places.initialize(projectPlacesFrom(snapshot));
        sortKey.initialize(settings.sortKey);
        sortDirection.initialize(settings.sortDirection);
        contextMenuMode.initialize(settings.contextMenuMode);
        mouseBackButton.initialize(settings.mouseBackButton);
        setIndexDefault(snapshot.find?.use_system_index ?? "auto");
        setHistoryLimits(historyLimitsFrom(snapshot));
        setUndoLimits(undoLimitsFrom(snapshot));
        setThumbnails(thumbnailSettingsFrom(snapshot));
        setTransfer(snapshot.transfer);
        setClipboard(snapshot.clipboard);
        setUpdates(snapshot.updates);
        setLoaded(true);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));

    // Separate from the settings read on purpose: this is the *shell's* own
    // surface (`bridge.rs`'s `config_diagnostics`), not a core query, and a
    // settings file that failed to parse is exactly the case where the
    // settings read above may be answering defaults.
    loadConfigDiagnostics()
      .then((diagnostics) => setProblems(configProblems(diagnostics)))
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  });

  const onSortKeyKeyDown = segmentedKeyDownFor<SortKey>(sortKey, SORT_KEY_OPTIONS.length);
  const onSortDirectionKeyDown = segmentedKeyDownFor<SortDirection>(
    sortDirection,
    SORT_DIRECTION_OPTIONS.length,
  );
  const onContextMenuModeKeyDown = segmentedKeyDownFor<ContextMenuMode>(
    contextMenuMode,
    CONTEXT_MENU_MODE_OPTIONS.length,
  );
  const onMouseBackButtonKeyDown = segmentedKeyDownFor<MouseBackButton>(
    mouseBackButton,
    MOUSE_BACK_BUTTON_OPTIONS.length,
  );

  return (
    <>
      <h3 class="settings-overlay__panel-title">General</h3>
      <p class="settings-overlay__panel-copy">Listing, navigation, safety prompts, and the function-key bar.</p>
      <Show when={loaded()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
        <div class="appearance-group__head">
          <p class="appearance-group__label">Search</p>
        </div>
        <FindIndexSettingRow initial={indexDefault()} />
        <hr class="settings-overlay__divider" />
        <TransferSettingsGroup initial={transfer()} />
        <hr class="settings-overlay__divider" />
        <ClipboardSettingsGroup initial={clipboard()} onSaved={props.onClipboardSaved} />
        <hr class="settings-overlay__divider" />
        <UpdateSettingsGroup initial={updates()} updates={props.updates} />
        <hr class="settings-overlay__divider" />
        <div class="appearance-group__head">
          <p class="appearance-group__label">Listing</p>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label" id="general-sort-key-label">
              Sort by
            </p>
            <p class="appearance-choice__help">Which column orders the panel listing.</p>
          </div>
          <div
            class="appearance-segmented"
            role="radiogroup"
            aria-labelledby="general-sort-key-label"
            data-testid="general-sort-key-list"
            data-setting-id="general.sort-key"
            tabIndex={0}
            aria-activedescendant={`general-sort-key-option-${SORT_KEY_OPTIONS[sortKeyHighlight()]?.id}`}
            onKeyDown={onSortKeyKeyDown}
          >
            <For each={SORT_KEY_OPTIONS}>
              {(option, index) => (
                <div
                  id={`general-sort-key-option-${option.id}`}
                  class="appearance-segment"
                  classList={{ "appearance-segment--selected": index() === sortKeyHighlight() }}
                  role="radio"
                  aria-checked={index() === sortKeyHighlight()}
                  data-testid={`general-sort-key-${option.id}`}
                  onClick={() => void sortKey.select(index())}
                >
                  <span class="appearance-segment__label">{option.label}</span>
                </div>
              )}
            </For>
          </div>
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label" id="general-sort-direction-label">
              Sort direction
            </p>
            <p class="appearance-choice__help">Ascending or descending order in the panel.</p>
          </div>
          <div
            class="appearance-segmented"
            role="radiogroup"
            aria-labelledby="general-sort-direction-label"
            data-testid="general-sort-direction-list"
            data-setting-id="general.sort-direction"
            tabIndex={0}
            aria-activedescendant={`general-sort-direction-option-${SORT_DIRECTION_OPTIONS[sortDirectionHighlight()]?.id}`}
            onKeyDown={onSortDirectionKeyDown}
          >
            <For each={SORT_DIRECTION_OPTIONS}>
              {(option, index) => (
                <div
                  id={`general-sort-direction-option-${option.id}`}
                  class="appearance-segment"
                  classList={{ "appearance-segment--selected": index() === sortDirectionHighlight() }}
                  role="radio"
                  aria-checked={index() === sortDirectionHighlight()}
                  data-testid={`general-sort-direction-${option.id}`}
                  onClick={() => void sortDirection.select(index())}
                >
                  <span class="appearance-segment__label">{option.label}</span>
                </div>
              )}
            </For>
          </div>
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-show-hidden">
              Show hidden entries in the panel
            </label>
            <p class="appearance-choice__help" id="general-show-hidden-help">
              Include dotfiles and hidden names in the listing.
            </p>
          </div>
          <input
            id="general-show-hidden"
            class="settings-switch"
            type="checkbox"
            checked={showHidden()}
            data-testid="general-show-hidden"
            data-setting-id="general.show-hidden"
            aria-describedby="general-show-hidden-help"
            onChange={(event) => void hidden.set(event.currentTarget.checked)}
          />
        </div>

        <hr class="settings-overlay__divider" />

        <div class="appearance-group__head">
          <p class="appearance-group__label">Navigation</p>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-project-places">
              Project places
            </label>
            <p class="appearance-choice__help" id="general-project-places-help">
              Project places are read from .quickthorn/places.toml in local folders and only navigate.
            </p>
          </div>
          <input
            id="general-project-places"
            class="settings-switch"
            type="checkbox"
            checked={projectPlaces()}
            data-testid="general-project-places"
            data-setting-id="general.project-places"
            aria-describedby="general-project-places-help"
            onChange={(event) => void places.set(event.currentTarget.checked)}
          />
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-record-recent-folders">Keep recent folders</label>
            <p class="appearance-choice__help" id="general-record-recent-folders-help">Quickthorn keeps recent local folders on this device, also after a restart. Network and removable folders are kept only when their Include switch is on, and excluded folders never are. Turning this off or Clear recent folders deletes what was kept. Favorites and tab history stay available.</p>
          </div>
          <input id="general-record-recent-folders" class="settings-switch" type="checkbox"
            checked={recordRecentFolders()} data-testid="general-record-recent-folders"
            data-setting-id="general.record-recent-folders" aria-describedby="general-record-recent-folders-help"
            onChange={(event) => void recentFolders.set(event.currentTarget.checked)} />
        </div>
        <SuggestionSettingsGroup recentFolders={recordRecentFolders()} />
        <hr class="settings-overlay__divider" />
        <div class="appearance-group__head">
          <p class="appearance-group__label">Safety</p>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-confirm-delete">
              Ask before a permanent (non-trash) delete
            </label>
            <p class="appearance-choice__help" id="general-confirm-delete-help">
              Safety prompt before files are removed for good.
            </p>
          </div>
          <input
            id="general-confirm-delete"
            class="settings-switch"
            type="checkbox"
            checked={confirmDelete()}
            data-testid="general-confirm-delete"
            data-setting-id="general.confirm-permanent-delete"
            aria-describedby="general-confirm-delete-help"
            onChange={(event) => void confirm.set(event.currentTarget.checked)}
          />
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-confirm-trash">
              Ask before sending to the trash
            </label>
            <p class="appearance-choice__help" id="general-confirm-trash-help">
              Safety prompt before files go to the trash.
            </p>
          </div>
          <input
            id="general-confirm-trash"
            class="settings-switch"
            type="checkbox"
            checked={confirmTrash()}
            data-testid="general-confirm-trash"
            data-setting-id="general.confirm-trash"
            aria-describedby="general-confirm-trash-help"
            onChange={(event) => void confirmTrashCtrl.set(event.currentTarget.checked)}
          />
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-elevated-retry">{ELEVATED_RETRY_LABEL}</label>
            <p class="appearance-choice__help" id="general-elevated-retry-help">{ELEVATED_RETRY_HELP}</p>
          </div>
          <div class="settings-row__control">
            <button type="button" class="shell-overlay__btn settings-reset-btn" aria-label={`Reset ${ELEVATED_RETRY_LABEL} to default`}
              disabled={offerElevated()} onClick={() => void elevated.set(true)}>
              Reset to default
            </button>
            <input
              id="general-elevated-retry"
              class="settings-switch"
              type="checkbox"
              checked={offerElevated()}
              data-setting-id="safety.offer_elevated_retry"
              aria-describedby="general-elevated-retry-help"
              onChange={event => void elevated.set(event.currentTarget.checked)}
            />
          </div>
        </div>

        <hr class="settings-overlay__divider" />

        <div class="appearance-group__head">
          <p class="appearance-group__label">History</p>
        </div>
        <Show when={historyLimits()}>
          {(limits) => <HistorySettingsGroup initial={limits()} onSaved={props.onHistorySettingsSaved} />}
        </Show>
        <hr class="settings-overlay__divider" />
        <Show when={undoLimits()}>
          {(limits) => <UndoSettingsGroup initial={limits()} onSaved={props.onUndoSettingsSaved} />}
        </Show>

        <hr class="settings-overlay__divider" />

        <div class="appearance-group__head">
          <p class="appearance-group__label">Thumbnails and columns</p>
        </div>
        <Show when={thumbnails()}>
          {(initial) => <ThumbnailSettingsGroup initial={initial()} />}
        </Show>

        <hr class="settings-overlay__divider" />

        <div class="appearance-group__head">
          <p class="appearance-group__label">Window</p>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-command-dock">Show command dock</label>
            <p class="appearance-choice__help" id="general-command-dock-help">
              You can still focus the dock with its shortcut when this is off.
            </p>
          </div>
          <input id="general-command-dock" class="settings-switch" type="checkbox"
            data-testid="general-command-dock" aria-describedby="general-command-dock-help"
            checked={showDock()} onChange={event => void commandDock.set(event.currentTarget.checked)} />
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="general-fn-bar-hidden">
              Hide the bottom function-key bar
            </label>
            <p class="appearance-choice__help" id="general-fn-bar-hidden-help">
              Hide the F-key strip along the bottom of the window.
            </p>
          </div>
          <input
            id="general-fn-bar-hidden"
            class="settings-switch"
            type="checkbox"
            checked={fnBarHidden()}
            data-testid="general-fn-bar-hidden"
            data-setting-id="general.fn-bar-hidden"
            aria-describedby="general-fn-bar-hidden-help"
            onChange={(event) => void fnBar.set(event.currentTarget.checked)}
          />
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label" id="general-context-menu-label">
              {CONTEXT_MENU_MODE_LABEL}
            </p>
            <p class="appearance-choice__help">{CONTEXT_MENU_MODE_HELP}</p>
          </div>
          <div class="settings-row__control">
            <button
              type="button"
              class="shell-overlay__btn settings-reset-btn"
              aria-label={`Reset ${CONTEXT_MENU_MODE_LABEL} to default`}
              disabled={contextMenuHighlight() === 0}
              onClick={() => void contextMenuMode.select(0)}
            >
              Reset to default
            </button>
            <div
              class="appearance-segmented"
              role="radiogroup"
              aria-labelledby="general-context-menu-label"
              data-testid="general-context-menu-list"
              data-setting-id="ui.context_menu"
              tabIndex={0}
              aria-activedescendant={`general-context-menu-option-${CONTEXT_MENU_MODE_OPTIONS[contextMenuHighlight()]?.id}`}
              onKeyDown={onContextMenuModeKeyDown}
            >
              <For each={CONTEXT_MENU_MODE_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`general-context-menu-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === contextMenuHighlight() }}
                    role="radio"
                    aria-checked={index() === contextMenuHighlight()}
                    data-testid={`general-context-menu-${option.id}`}
                    onClick={() => void contextMenuMode.select(index())}
                  >
                    <span class="appearance-segment__label">{option.label}</span>
                  </div>
                )}
              </For>
            </div>
          </div>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label" id="general-mouse-back-label">
              {MOUSE_BACK_BUTTON_LABEL}
            </p>
            <p class="appearance-choice__help">{MOUSE_BACK_BUTTON_HELP}</p>
          </div>
          <div class="settings-row__control">
            <button
              type="button"
              class="shell-overlay__btn settings-reset-btn"
              aria-label={`Reset ${MOUSE_BACK_BUTTON_LABEL} to default`}
              disabled={mouseBackHighlight() === 0}
              onClick={() => void mouseBackButton.select(0)}
            >
              Reset to default
            </button>
            <div
              class="appearance-segmented"
              role="radiogroup"
              aria-labelledby="general-mouse-back-label"
              data-testid="general-mouse-back-list"
              data-setting-id="ui.mouse_back_button"
              tabIndex={0}
              aria-activedescendant={`general-mouse-back-option-${MOUSE_BACK_BUTTON_OPTIONS[mouseBackHighlight()]?.id}`}
              onKeyDown={onMouseBackButtonKeyDown}
            >
              <For each={MOUSE_BACK_BUTTON_OPTIONS}>
                {(option, index) => (
                  <div
                    id={`general-mouse-back-option-${option.id}`}
                    class="appearance-segment"
                    classList={{ "appearance-segment--selected": index() === mouseBackHighlight() }}
                    role="radio"
                    aria-checked={index() === mouseBackHighlight()}
                    data-testid={`general-mouse-back-${option.id}`}
                    onClick={() => void mouseBackButton.select(index())}
                  >
                    <span class="appearance-segment__label">{option.label}</span>
                  </div>
                )}
              </For>
            </div>
          </div>
        </div>
      </Show>

      <Show when={problems().length > 0}>
        <p class="settings-overlay__label" id="general-config-problems-label">
          Configuration files that failed to load
        </p>
        <ul
          class="settings-overlay__problems"
          aria-labelledby="general-config-problems-label"
          data-testid="general-config-problems"
        >
          <For each={problems()}>
            {(problem) => (
              <li
                class="settings-overlay__problem"
                data-testid={`general-config-problem-${problem.id}`}
              >
                <span class="settings-overlay__problem-label">{problem.label}</span>
                {/* The shell's own reason, verbatim — it names the file and
                    the problem; a generic "config failed" would be worse
                    than the silence it replaces. */}
                <span class="settings-overlay__problem-reason">{problem.reason}</span>
              </li>
            )}
          </For>
        </ul>
      </Show>

      <Show when={error()}>
        {(text) => (
          <p class="shell-overlay__error" data-testid="general-error" role="alert">
            {text()}
          </p>
        )}
      </Show>
    </>
  );
}
