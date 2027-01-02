/**
 * Keymap section of the Config UI (group 5 / tasks 5.1-5.6, restyled to the
 * Appearance standard by task 02-8).
 *
 * All decision logic — the command list, chord capture, the rebind/unbind/
 * reset/preset round trips, and the synchronous roving highlights — lives in
 * `./keymap.ts` (`KeymapEditorController`), fully unit tested there. This
 * component is only the DOM glue vitest's node environment cannot exercise,
 * the same split `AppearanceSection.tsx`/`appearance.ts` and every other
 * overlay in this directory already use.
 *
 * # Capture never resolves and never runs a command (task 5.2)
 *
 * The armed field hands the raw `KeyboardEvent` straight to
 * `controller.captureKeydown`, which transcribes it with `keys/chord.ts` and
 * dispatches a rebind. Nothing here constructs a resolver, asks core to
 * resolve a chord, or runs a command — `keymap.test.ts`'s structural guard
 * reads this file's source to keep it that way, because behaviour cannot see
 * a resolver call whose result is discarded.
 *
 * # Layout: preset tiles, one bounded command card, one action bar
 *
 * The preset is a pair of tiles, the shape `AppearanceSection.tsx` gives the
 * theme: it is a large, described choice, not a toggle, and the two presets
 * differ by *what kind of shortcuts you get* — something a bare radio label
 * cannot say.
 *
 * The commands are a **bounded, scrolling card** with the actions welded to
 * its bottom edge. Before this, the list ran to its full length and the
 * actions sat under all ~130 rows — off-screen, so "Rebind…" was invisible
 * until you scrolled past the whole keymap. Bounding the list is what makes
 * the action bar reachable, and is why the highlight now scrolls itself into
 * view: a roving highlight inside a scroll box has to.
 *
 * # Why the row actions sit beside the list rather than inside it
 *
 * Every other list in this shell is a `role="listbox"` of `role="option"`
 * rows, and an `option` may not contain interactive children. So the list
 * stays a plain listbox showing each command with **all** its live chords,
 * and the things a user can *do* to the highlighted command live in the
 * action bar below it, as real `<button>`s. That keeps the ARIA valid and
 * makes every action a native Tab stop — the founding "every workflow is
 * complete without a mouse" rule, which two earlier groups were rejected for
 * missing.
 *
 * Keyboard: ArrowUp/ArrowDown move the highlight, Enter arms the highlighted
 * command's binding field, and while armed every key is captured instead
 * (arrow keys are themselves bindable chords, so they must not keep steering
 * the list). Esc leaves capture. The preset tiles are a second, independent
 * radiogroup driven by the same `segmentedKeyAction` the other three sections
 * use — see `SettingsOverlay.tsx`'s header for why each control owns its own
 * handler.
 */
import { createEffect, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { onFavoritesInvalidated } from "../events";

import type { CommandInfo, KeymapPreset, QuickSearchMode } from "../generated/api";
import { loadSettingsSnapshot, updateSettings } from "./setting-controls";
import { applyFilenameSearchMode } from "../keys/quickSearchInput";
import { Glyph } from "./Glyph";
import { FavoriteShortcutField } from "./FavoriteShortcutField";
import { bindingDescription, commandBindingDetails, favoriteBindingId, favoriteBindingLabel, favoriteBindings } from "./favoriteBindings";
import {
  formatKeymapBindings,
  formatRebindNotice,
  KEYMAP_MISSING_TARGET_TITLE,
  KEYMAP_PRESET_OPTIONS,
  keymapCaptureHint,
  keymapCommandCountLabel,
  KeymapEditorController,
  keymapMissingTargetDetail,
  keymapTargetIndex,
  loadKeymapPreset,
} from "./keymap";
import { clampChoiceIndex, segmentedKeyAction } from "./setting-controls";

export interface KeymapSectionProps {
  onRegistryChange: () => void;
  /**
   * An exact command id handed over by Keyboard Help's "Customize this
   * shortcut". The section narrows to that one command and selects it once
   * the live registry has loaded — and when the registry no longer holds
   * it, says so rather than leaving the highlight on whatever came first.
   */
  targetCommandId?: string | null;
  /** Wrap keymap writes so the dialog footer (and Back) can see them. */
  trackWrite?: <A extends unknown[], R>(write: (...args: A) => Promise<R>) => (...args: A) => Promise<R>;
}

export function KeymapSection(props: KeymapSectionProps) {
  const [commands, setCommands] = createSignal<readonly CommandInfo[]>([]);
  const [totalCommands, setTotalCommands] = createSignal(0);
  const [highlightIndex, setHighlightIndex] = createSignal(0);
  const [armed, setArmed] = createSignal(false);
  const [resetAllArmed, setResetAllArmed] = createSignal(false);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [presetHighlight, setPresetHighlight] = createSignal(0);
  const [preset, setPreset] = createSignal<KeymapPreset | null>(null);
  const [searchMode, setSearchMode] = createSignal<QuickSearchMode | null>(null);
  const [searchSaving, setSearchSaving] = createSignal(false);
  const [filter, setFilter] = createSignal("");
  const [loaded, setLoaded] = createSignal(false);
  /** True once the handoff target has been looked for in a loaded registry. */
  const [targetResolved, setTargetResolved] = createSignal(false);

  let listRef: HTMLUListElement | undefined;
  /** Title of the command whose field is armed — captured at arm time, since
   *  the successful rebind reloads the list underneath the highlight. */
  let armedTitle: string | null = null;

  const controller = new KeymapEditorController({
    onCommandsChange: (next) => {
      setCommands(next);
      // The unfiltered listing is the only honest denominator for "3 of 128".
      setTotalCommands(controller.totalCommands());
    },
    onHighlightChange: setHighlightIndex,
    onArmedChange: setArmed,
    onResetAllArmedChange: setResetAllArmed,
    onRebound: (chord, ids) =>
      setNotice(formatRebindNotice(chord, armedTitle ?? chord, ids)),
    onPresetHighlightChange: setPresetHighlight,
    onPresetApplied: setPreset,
    onError: setError,
    onRegistryChange: props.onRegistryChange,
    trackWrite: props.trackWrite,
  });

  onMount(() => {
    void loadSettingsSnapshot().then(settings => setSearchMode(settings.keymap.quick_search ?? "typing"))
      .catch(error => setError(String(error)));
    let alive = true, unlisten: (() => void) | undefined;
    void onFavoritesInvalidated(() => { if (alive) void controller.refresh().catch(error => setError(error instanceof Error ? error.message : String(error))); })
      .then(stop => { if (alive) unlisten = stop; else stop(); }).catch(() => {});
    onCleanup(() => { alive = false; unlisten?.(); });
    // Both reads are fresh queries, not signals seeded with a default: the
    // listing must be the keymap actually in effect (overrides included) and
    // the preset must be the one on disk, however it was last changed.
    //
    // The unfiltered listing is read first even on a Help handoff: it is
    // the only honest denominator for "1 of 128", and seeding the filter
    // straight away would leave the count reading "1 of 0". The handoff then
    // narrows to the same filter a user would have typed, so the exact
    // command is reachable through the section's own list rather than a
    // second, parallel selection path.
    controller
      .setQuery("")
      .then(async () => {
        const target = props.targetCommandId;
        if (target) {
          setFilter(target);
          await controller.setQuery(target);
        }
        setLoaded(true);
        selectHandoffTarget();
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
    loadKeymapPreset()
      .then((current) => {
        setPreset(current);
        controller.initializePreset(current);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  });

  function highlighted(): CommandInfo | undefined {
    return commands()[highlightIndex()];
  }

  /** Select the handed-over command, or report that it is gone. Never falls
   *  back to "the first row" — that is the silent mis-selection this
   *  refuses. */
  function selectHandoffTarget() {
    const target = props.targetCommandId;
    if (!target) return;
    const index = keymapTargetIndex(commands(), target);
    setTargetResolved(true);
    if (index >= 0) controller.select(index);
  }

  const missingTarget = () =>
    targetResolved() &&
    props.targetCommandId != null &&
    keymapTargetIndex(commands(), props.targetCommandId) < 0;

  function presetLabel(): string {
    return KEYMAP_PRESET_OPTIONS.find((option) => option.id === preset())?.label ?? "…";
  }

  /** Keep the roving highlight inside the bounded command card. `nearest`
   *  rather than `center`: arrowing onto a row that is already visible must
   *  not jerk the viewport. Guarded, because a headless DOM may not
   *  implement the options object. */
  createEffect(() => {
    const row = listRef?.children[highlightIndex()];
    if (row instanceof HTMLElement && typeof row.scrollIntoView === "function") {
      row.scrollIntoView({ block: "nearest" });
    }
  });

  function onFilterInput(event: InputEvent & { currentTarget: HTMLInputElement }) {
    const value = event.currentTarget.value;
    setFilter(value);
    setNotice(null);
    void controller.setQuery(value);
  }

  function armHighlighted() {
    setNotice(null);
    armedTitle = highlighted()?.title ?? null;
    controller.arm();
    // Capture is read off the list, so focus must be there — arming from a
    // button click would otherwise leave the keystrokes going to the button.
    listRef?.focus();
  }

  function onListKeyDown(event: KeyboardEvent) {
    if (armed()) {
      // Every key belongs to the capture while armed, including Tab, Enter
      // and the arrows — all of them are chords core can bind. Esc is the
      // one key the controller treats specially (it leaves capture); the
      // preventDefault below also keeps that Esc from reaching the dialog's
      // own close path, so leaving an armed field does not also close
      // Settings. If a browser closes the dialog anyway, capture was
      // abandoned with nothing bound, so neither outcome is a trap.
      event.preventDefault();
      event.stopPropagation();
      void controller.captureKeydown(event);
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      controller.move(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      controller.move(-1);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      armHighlighted();
    }
  }

  /** Preset tiles take the same arrows every other choice control in the
   *  dialog does, through the same pure `segmentedKeyAction`. */
  function onPresetKeyDown(event: KeyboardEvent) {
    const action = segmentedKeyAction(event.key);
    if (action === null) return;
    event.preventDefault();
    if (action === "confirm") {
      event.stopPropagation();
      void controller.selectPreset(controller.presetIndex());
      return;
    }
    void controller.selectPreset(
      clampChoiceIndex(presetHighlight() + action, KEYMAP_PRESET_OPTIONS.length),
    );
  }

  const saveSearchMode = (props.trackWrite ?? (write => write))(async (value: QuickSearchMode) => {
    setSearchSaving(true);
    try {
      const saved = await updateSettings({ quick_search: value });
      setSearchMode(saved.keymap.quick_search ?? "typing");
      applyFilenameSearchMode(saved.keymap.quick_search ?? "typing");
    } catch (error) { setError(String(error)); }
    finally { setSearchSaving(false); }
  });

  return (
    <>
      <h3 class="settings-overlay__panel-title">Keymap</h3>
      <p class="settings-overlay__panel-copy">Choose a preset and rebind commands without leaving the keyboard.</p>
      <label class="appearance-choice__label keymap-search-mode" for="filename-search-mode">
        Find filenames by typing
        <select id="filename-search-mode" class="shell-overlay__filter" data-setting-id="keymap.quick_search" value={searchMode() ?? ""} disabled={searchSaving() || searchMode() === null}
          onChange={event => void saveSearchMode(event.currentTarget.value as QuickSearchMode)}>
          <option value="" disabled hidden>Loading…</option>
          <option value="typing">Plain typing</option>
          <option value="ctrl_alt">Ctrl+Alt typing</option>
          <option value="command_line">Types into the command line</option>
          <option value="off">Off</option>
        </select>
      </label>
      <p class="settings-overlay__panel-copy">Moves the cursor without filtering files or changing marks. Right Alt / Ctrl+Alt + typing (or Ctrl+S / Ctrl+F) opens Quick Filter to narrow the list.</p>

      <div class="appearance-group__head">
        <p class="appearance-group__label" id="keymap-preset-label">
          Preset
        </p>
        <p class="keymap-group__meta" data-testid="keymap-preset-current">
          Active: {presetLabel()}
        </p>
      </div>
      <div
        class="keymap-preset-tiles"
        role="radiogroup"
        aria-labelledby="keymap-preset-label"
        data-testid="keymap-preset-list"
        data-setting-id="keymap.preset"
        tabIndex={0}
        aria-activedescendant={`keymap-preset-option-${KEYMAP_PRESET_OPTIONS[presetHighlight()]?.id}`}
        onKeyDown={onPresetKeyDown}
      >
        <For each={KEYMAP_PRESET_OPTIONS}>
          {(option, index) => (
            <div
              id={`keymap-preset-option-${option.id}`}
              class="keymap-preset-tile"
              classList={{
                "keymap-preset-tile--selected": index() === presetHighlight(),
                "shell-overlay__row--active": index() === presetHighlight(),
              }}
              role="radio"
              aria-checked={index() === presetHighlight()}
              data-testid={`keymap-preset-${option.id}`}
              onClick={() => void controller.selectPreset(index())}
            >
              <span class="keymap-preset-tile__check" aria-hidden="true" />
              <span class="keymap-preset-tile__name shell-overlay__row-title">{option.label}</span>
              <span class="keymap-preset-tile__sub">{option.description}</span>
            </div>
          )}
        </For>
      </div>

      <hr class="settings-overlay__divider" />

      <div class="appearance-group__head">
        <p class="appearance-group__label" id="keymap-commands-label">
          Commands
        </p>
        <p class="keymap-group__meta" data-testid="keymap-command-count">
          {keymapCommandCountLabel(commands().length, totalCommands(), filter().trim() !== "")}
        </p>
      </div>

      <div class="keymap-search">
        <input
          class="shell-overlay__filter keymap-search__input"
          type="text"
          value={filter()}
          placeholder="Search commands"
          aria-label="Search commands"
          data-testid="keymap-filter"
          data-setting-id="keymap.commands"
          onInput={onFilterInput}
        />
        <Glyph name="magnifyingGlass" class="keymap-search__icon" />
      </div>

      <Show when={missingTarget()}>
        <div class="keymap-missing" data-testid="keymap-missing-target" role="status">
          <Glyph name="warning" class="keymap-missing__icon" />
          <span class="keymap-missing__copy">
            <span class="keymap-missing__title">{KEYMAP_MISSING_TARGET_TITLE}</span>
            <span class="keymap-missing__detail">
              {keymapMissingTargetDetail(props.targetCommandId ?? "")}
            </span>
          </span>
        </div>
      </Show>

      <Show when={loaded()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
        <div class="keymap-commands" classList={{ "keymap-commands--armed": armed() }}>
          <ul
            ref={listRef}
            class="keymap-commands__list"
            role="listbox"
            aria-labelledby="keymap-commands-label"
            data-testid="keymap-command-list"
            tabIndex={0}
            aria-activedescendant={`keymap-command-option-${highlighted()?.id}`}
            onKeyDown={onListKeyDown}
          >
            <For
              each={commands()}
              fallback={
                <li class="keymap-commands__empty" data-testid="keymap-no-matches">
                  No command matches “{filter()}”.
                </li>
              }
            >
              {(command, index) => (
                <li
                  id={`keymap-command-option-${command.id}`}
                  class="shell-overlay__row keymap-command"
                  classList={{ "shell-overlay__row--active": index() === highlightIndex() }}
                  role="option"
                  aria-selected={index() === highlightIndex()}
                  aria-label={`${command.title}: ${formatKeymapBindings(commandBindingDetails(command).map(bindingDescription))}`}
                  data-testid={`keymap-command-${command.id}`}
                  onClick={() => controller.select(index())}
                >
                  <span class="shell-overlay__row-main">
                    <span class="shell-overlay__row-title">{command.title}</span>
                    <span class="shell-overlay__row-id">{command.id}</span>
                  </span>
                  {/* Every chord the command is bound at, not one
                      representative — one <kbd> chip each, and a muted
                      "unbound" when there are none. The plain-text spelling
                      stays in the row's `aria-label` above. */}
                  <span class="keymap-command__chords" data-testid={`keymap-bindings-${command.id}`}>
                    <Show
                      when={command.bindings.length > 0}
                      fallback={<span class="keymap-command__unbound">unbound</span>}
                    >
                      <For each={command.bindings}>
                        {(chord) => <kbd class="keymap-kbd">{bindingDescription(commandBindingDetails(command).find(binding => binding.chord === chord) ?? { chord, args: null })}</kbd>}
                      </For>
                    </Show>
                  </span>
                </li>
              )}
            </For>
          </ul>

          <div class="keymap-actions" data-testid="keymap-row-actions">
            <Show
              when={armed()}
              fallback={
                <>
                  <div class="keymap-actions__target">
                    <Show
                      when={highlighted()}
                      fallback={<span class="keymap-actions__hint">Pick a command to rebind it.</span>}
                    >
                      {(command) => (
                        <>
                          <span class="keymap-actions__title">{command().title}</span>
                          <span class="keymap-actions__chips">
                            <For
                              each={command().bindings.filter(chord => !favoriteBindings(command()).some(binding => binding.chord === chord))}
                              fallback={<span class="keymap-command__unbound">no shortcut yet</span>}
                            >
                              {(chord) => (
                                <span class="keymap-chip">
                                  <kbd class="keymap-kbd">{chord}</kbd>
                                  <button
                                    type="button"
                                    class="keymap-chip__btn"
                                    title={`Unbind ${chord}`}
                                    aria-label={`Unbind ${chord}`}
                                    data-testid={`keymap-unbind-${chord}`}
                                    onClick={() => void controller.unbind(chord)}
                                  >
                                    <Glyph name="close" class="keymap-chip__icon" />
                                  </button>
                                  <button
                                    type="button"
                                    class="keymap-chip__btn"
                                    title={`Reset ${chord} to its default`}
                                    aria-label={`Reset ${chord}`}
                                    data-testid={`keymap-reset-${chord}`}
                                    onClick={() => void controller.resetChord(chord)}
                                  >
                                    <Glyph name="arrowCounterClockwise" class="keymap-chip__icon" />
                                  </button>
                                </span>
                              )}
                            </For>
                          </span>
                          <For each={favoriteBindings(command())}>{binding => <div class="keymap-favorite-binding">
                            <span>{favoriteBindingLabel(binding.target)}</span>
                            <FavoriteShortcutField favoriteId={favoriteBindingId(binding)} name={favoriteBindingLabel(binding.target)}
                              bindings={[binding.chord]} allowAdd={false} trackWrite={props.trackWrite} onWritten={async () => {
                                props.onRegistryChange(); await controller.refresh();
                              }} />
                          </div>}</For>
                        </>
                      )}
                    </Show>
                  </div>
                  <button
                    type="button"
                    class="shell-overlay__btn shell-overlay__btn--primary keymap-actions__rebind"
                    data-testid="keymap-rebind"
                    disabled={commands().length === 0 || missingTarget()}
                    onClick={armHighlighted}
                  >
                    Rebind…
                  </button>
                </>
              }
            >
              {/* Says up front that ONE chord is recorded, so a user reaching
                  for a multi-key sequence is told before typing rather than
                  after — see `keymap.ts`'s header for that decision. */}
              <p class="keymap-capture" data-testid="keymap-armed" role="status">
                <span class="keymap-capture__dot" aria-hidden="true" />
                {keymapCaptureHint(highlighted()?.title ?? "")}
              </p>
            </Show>
          </div>
        </div>
      </Show>

      <div class="keymap-footer">
        <Show when={notice()}>
          {(text) => (
            <p class="keymap-notice" data-testid="keymap-displaced" role="status">
              {text()}
            </p>
          )}
        </Show>
        <Show when={error()}>
          {(text) => (
            <p class="shell-overlay__error" data-testid="keymap-error" role="alert">
              {text()}
            </p>
          )}
        </Show>
        <div class="keymap-footer__reset">
          <Show
            when={resetAllArmed()}
            fallback={
              <button
                type="button"
                class="shell-overlay__btn"
                data-testid="keymap-reset-all"
                disabled={missingTarget()}
                onClick={() => controller.requestResetAll()}
              >
                Reset all bindings
              </button>
            }
          >
            <span class="keymap-footer__confirm">
              Reset every binding to the preset's defaults?
            </span>
            <button
              type="button"
              class="shell-overlay__btn"
              data-testid="keymap-reset-all-cancel"
              onClick={() => controller.cancelResetAll()}
            >
              Cancel
            </button>
            <button
              type="button"
              class="shell-overlay__btn shell-overlay__btn--danger"
              data-testid="keymap-reset-all-confirm"
              onClick={() => void controller.confirmResetAll()}
            >
              Reset all
            </button>
          </Show>
        </div>
      </div>
    </>
  );
}
