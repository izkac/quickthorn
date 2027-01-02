/**
 * Config UI overlay: a left sidebar (heading, search chrome, section nav,
 * "Quickthorn" brand) beside a scrolling content panel and a sticky footer with
 * status + Done. The sections mount through Switch/Match. Esc and Done both
 * call `.close()`; the parent
 * reacts to `onClose`. Done is additive on the existing Close control: same
 * `.shell-overlay__actions` > `.shell-overlay__btn` path two e2e specs click.
 *
 * Keyboard: ArrowUp/ArrowDown/Enter on the section list, `tabIndex={0}` and
 * `aria-activedescendant` on that list. Search narrows the static index in
 * the sidebar; activating a result mounts that section and focuses the
 * control. Tab cycles search → section list → (the active section's
 * controls) → Done.
 */
import { QUICKTHORN_VERSION } from "../version";
import type { Updates } from "../updates/updates";
import { createEffect, createResource, createSignal, For, Match, onMount, Show, Switch } from "solid-js";

import { type PhosphorIconName } from "../icons/phosphor";
import type { ClipboardSettings, ContextMenuMode, FolderTreeLayout, MouseBackButton, PaneSide } from "../generated/api";
import { AppearanceSection } from "./AppearanceSection";
import { FileColorsSection, type FileColorsCloseGuard } from "./FileColorsSection";
import { Glyph } from "./Glyph";
import { closeShellDialog } from "./dialog";
import { ArchiveSettingsSection } from "./ArchiveSettingsSection";
import { PerformanceSettingsSection } from "./PerformanceSettingsSection";
import { GeneralSection } from "./GeneralSection";
import { KeymapSection } from "./KeymapSection";
import { ManagedFoldersSettings } from "./ManagedFoldersSettings";
import { loadManagedSettings, managedSettingsSearch } from "./managedSettings";
import { UNDO_SETTINGS_SEARCH } from "./undoSettings";
import { ToolsSection } from "./ToolsSection";
import { TotalCommanderSection } from "./TotalCommanderSection";
import { UserCommandsCard, type UserCommandsCardProps } from "./UserCommandsCard";
import { VcsSection, type VcsSectionProps } from "./VcsSection";
import {
  clampSettingsIndex,
  defaultSettingsIndex,
  SETTINGS_SECTIONS,
  settingsSectionIndex,
  settingsSectionLabel,
  type SettingsSectionId,
} from "./settings";
import { focusSettingWhenPresent, rafFocusClock } from "./focusSetting";
import {
  SettingsSearchController,
  SETTINGS_SEARCH_INDEX,
  type SettingsSearchEntry,
} from "./settingsSearch";
import { FOOTER_IDLE_COPY, SettingsSaveTracker, type SettingsSaveState } from "./settingsStatus";

/** Pictured sidebar glyph per section. */
const SECTION_ICONS: Record<SettingsSectionId, PhosphorIconName> = {
  appearance: "monitor",
  "file-colors": "squaresFour",
  keymap: "keyboard",
  tools: "wrench",
  vcs: "gitBranch",
  general: "gear",
  "total-commander": "squaresFour",
  performance: "gear",
  archives: "file",
  managed: "folderPlus",
};

export interface SettingsOverlayProps {
  activeSide?: PaneSide;
  activeFolderPath?: string;
  folderTree?: FolderTreeLayout;
  onFolderTreeSaved?: (layout: FolderTreeLayout) => void;
  onContextMenuModeSaved?: (mode: ContextMenuMode) => void;
  onMouseBackButtonSaved?: (choice: MouseBackButton) => void;
  onClipboardSaved?: (settings: ClipboardSettings) => void;
  updates?: Updates;
  gitSettings?: VcsSectionProps["git"];
  onGitSettingChange?: (enabled: boolean) => Promise<void>;
  onGitDimIgnoredSettingChange?: (enabled: boolean) => Promise<void>;
  onVcsBadgePositionChange?: VcsSectionProps["onVcsBadgePositionChange"];
  svnSettings?: { installed: boolean; enabled: boolean };
  onSvnSettingChange?: (enabled: boolean) => Promise<void>;
  vcsQuickActionsSettings?: VcsSectionProps["quickActions"];
  onVcsQuickActionsChange?: VcsSectionProps["onQuickActionsChange"];
  userCommands?: UserCommandsCardProps["snapshot"];
  pinnedCommands?: UserCommandsCardProps["pinnedCommands"];
  onSaveUserCommands?: UserCommandsCardProps["onSaveCommands"];
  onSetPinnedCommands?: UserCommandsCardProps["onSetPinnedCommands"];
  /** A History retention limit was saved — the parent reloads History. */
  onHistorySettingsSaved?: () => void;
  /** An undo limit was saved — lowering one drops old steps, so the parent re-reads undo status. */
  onUndoSettingsSaved?: () => void;
  /** Dialog closed (Esc or the Done button) — parent clears its open signal. */
  onDismissed: () => void;
  /** A keymap edit changed live command labels or bindings. */
  onCommandRegistryChange: () => void;
  /** Open on this section instead of the default Appearance landing. */
  initialSection?: SettingsSectionId;
  initialSettingId?: string;
  /** Exact command Keyboard Help asked to customize, if this is a handoff. */
  keymapTargetCommandId?: string | null;
  /**
   * Present only for a Help-originated visit — an ordinary Settings opening
   * must not carry a stale return action from someone else's round trip.
   */
  onBackToHelp?: () => void;
  /** Jump from Settings into Managed Folders Scan & Move after saving a new root. */
  onOpenManagedScan?: () => void;
}

export function SettingsOverlay(props: SettingsOverlayProps) {
  // The section nav has no separate "highlighted vs applied" state — moving
  // the highlight *is* selecting the section, same as clicking a row already
  // did before this fix, and there is no side effect to gate behind a
  // separate confirm step (unlike the picker overlays' Enter, which opens a
  // location or runs a command). `sectionIndex` is the single source of
  // truth; `activeSection()` derives the id from it so mouse and keyboard
  // can never disagree about which section is active.
  const [sectionIndex, setSectionIndex] = createSignal(
    props.initialSection ? settingsSectionIndex(props.initialSection) : defaultSettingsIndex(),
  );
  const [saveState, setSaveState] = createSignal<SettingsSaveState>({ kind: "idle" });
  const [searchQuery, setSearchQuery] = createSignal("");
  const [searchResults, setSearchResults] = createSignal<SettingsSearchEntry[]>([]);
  const [searchHighlight, setSearchHighlight] = createSignal(0);
  const [managedTargetSetting, setManagedTargetSetting] = createSignal<
    { id: string; seq: number } | undefined
  >(props.initialSettingId ? { id: props.initialSettingId, seq: 0 } : undefined);
  const saveTracker = new SettingsSaveTracker(setSaveState);
  let dialogRef: HTMLDialogElement | undefined;
  let sectionListRef: HTMLUListElement | undefined;
  let fileColorsGuard: FileColorsCloseGuard | null = null;
  /** Set by Back so the one dialog close path can tell a contextual return
   *  from an ordinary dismissal — same shape as Help's customize handoff. */
  let returningToHelp = false;

  const search = new SettingsSearchController({
    onResultsChange: (results, highlightIndex) => {
      setSearchResults(results);
      setSearchHighlight(highlightIndex);
    },
    onActivate: (entry) => activateSearchEntry(entry),
  });
  const [managedSettings, { refetch: refreshManagedSettings }] = createResource(loadManagedSettings);
  createEffect(() => {
    const snapshot = managedSettings()?.snapshot;
    search.replaceIndex([...SETTINGS_SEARCH_INDEX, ...UNDO_SETTINGS_SEARCH, ...managedSettingsSearch(snapshot)]);
  });

  onMount(() => {
    dialogRef?.showModal();
    // Explicit focus on the primary list, same as `PaletteOverlay` focusing
    // its filter input — without this, `showModal()` (no `autofocus`
    // descendant here) leaves the dialog itself focused and a keyboard user
    // would need an extra Tab before ArrowDown/ArrowUp do anything.
    sectionListRef?.focus();
  });

  function highlightIndex(): number {
    return clampSettingsIndex(sectionIndex(), SETTINGS_SECTIONS.length);
  }

  function activeSection(): SettingsSectionId {
    return SETTINGS_SECTIONS[highlightIndex()]!.id;
  }

  function selectIndex(index: number) {
    const target = clampSettingsIndex(index, SETTINGS_SECTIONS.length);
    if (target !== highlightIndex() && activeSection() === "file-colors" && fileColorsGuard) {
      if (fileColorsGuard.isSaving()) return;
      if (fileColorsGuard.isDirty()) {
        fileColorsGuard.promptDiscard(() => setSectionIndex(target));
        return;
      }
    }
    setSectionIndex(target);
  }

  function footerStatus(): string {
    const state = saveState();
    if (state.kind === "saving") return "Saving…";
    if (state.kind === "error") return state.reason;
    return FOOTER_IDLE_COPY[activeSection()];
  }

  function activateSearchEntry(entry: SettingsSearchEntry) {
    const index = SETTINGS_SECTIONS.findIndex((section) => section.id === entry.section);
    selectIndex(index);
    if (entry.section === "managed") {
      setManagedTargetSetting((prev) => ({ id: entry.id, seq: (prev?.seq ?? 0) + 1 }));
    } else {
      focusSettingWhenPresent(dialogRef, entry.id, rafFocusClock, undefined, entry.fallbackId);
    }
  }

  function onSearchInput(event: InputEvent & { currentTarget: HTMLInputElement }) {
    search.setQuery(event.currentTarget.value);
    setSearchQuery(search.query());
  }

  function onSearchKeyDown(event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      search.move(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      search.move(-1);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      search.activateHighlighted();
      return;
    }
    if (event.key === "Escape" && search.escape() === "cleared") {
      event.stopPropagation();
      event.preventDefault();
      setSearchQuery(search.query());
    }
  }

  function requestClose() {
    if (activeSection() === "file-colors" && fileColorsGuard) {
      if (fileColorsGuard.isSaving()) return;
      if (fileColorsGuard.isEditing()) {
        fileColorsGuard.cancelEdit();
        return;
      }
      if (fileColorsGuard.isDirty()) {
        fileColorsGuard.promptDiscard(() => closeShellDialog(dialogRef));
        return;
      }
    }
    closeShellDialog(dialogRef);
  }

  function onDialogCancel(event: Event) {
    if (activeSection() === "file-colors" && fileColorsGuard) {
      if (fileColorsGuard.isSaving()) {
        event.preventDefault();
        return;
      }
      if (fileColorsGuard.isEditing()) {
        event.preventDefault();
        fileColorsGuard.cancelEdit();
        return;
      }
      if (fileColorsGuard.isDirty()) {
        event.preventDefault();
        fileColorsGuard.promptDiscard(() => closeShellDialog(dialogRef));
      }
    }
  }

  /**
   * Back to Keyboard Help. Waits for whatever this visit already dispatched
   * before closing: a rebind in flight is not discarded to make the
   * transition look quick, and a failure stays visible in the footer under
   * the existing settings lifecycle.
   */
  async function requestBackToHelp() {
    await saveTracker.settled();
    returningToHelp = true;
    closeShellDialog(dialogRef);
  }

  function onDialogClose() {
    const back = returningToHelp;
    returningToHelp = false;
    if (back && props.onBackToHelp) props.onBackToHelp();
    else props.onDismissed();
  }

  function onNavKeyDown(event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      selectIndex(highlightIndex() + 1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      selectIndex(highlightIndex() - 1);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      // The highlight already applied the section (see the comment on
      // `sectionIndex` above) — Enter re-affirms the current highlight
      // rather than doing nothing, matching the sibling overlays' idiom of
      // handling Enter explicitly instead of silently ignoring it.
      selectIndex(highlightIndex());
    }
  }

  return (
    <dialog
      ref={dialogRef}
      class="shell-overlay settings-overlay"
      data-testid="settings-overlay"
      data-section={activeSection()}
      aria-label="Settings"
      onCancel={onDialogCancel}
      onClose={onDialogClose}
    >
      <aside class="settings-overlay__sidebar">
        <h2 class="settings-overlay__sidebar-title">Settings</h2>
        <div class="settings-overlay__search-wrap">
          <input
            type="search"
            class="shell-overlay__filter settings-overlay__search"
            data-testid="settings-search-input"
            placeholder="Find a setting..."
            aria-label="Find a setting"
            value={searchQuery()}
            aria-expanded={searchQuery().trim() !== ""}
            aria-controls="settings-search-results"
            aria-activedescendant={
              searchResults()[searchHighlight()]
                ? `settings-search-option-${searchResults()[searchHighlight()]!.id}`
                : undefined
            }
            onInput={onSearchInput}
            onKeyDown={onSearchKeyDown}
          />
          <Glyph name="magnifyingGlass" class="settings-overlay__search-icon" />
        </div>
        <Show
          when={searchQuery().trim() !== ""}
          fallback={
            <nav class="settings-overlay__nav">
              <ul
                ref={sectionListRef}
                class="shell-overlay__list"
                // The dialog reuses `.shell-overlay__list` for the sections list
                // AND for every option list inside a section, so the class alone
                // addresses four lists at once. The visual-foundation harness
                // measures this list's rect on its own; a named hook is what keeps
                // that measurement about the sidebar instead of the whole body.
                data-testid="settings-sections-list"
                role="listbox"
                aria-label="Settings sections"
                tabIndex={0}
                aria-activedescendant={`settings-section-option-${activeSection()}`}
                onKeyDown={onNavKeyDown}
              >
                <For each={SETTINGS_SECTIONS}>
                  {(section, index) => (
                    <li
                      id={`settings-section-option-${section.id}`}
                      class="shell-overlay__row"
                      classList={{
                        "shell-overlay__row--active": index() === highlightIndex(),
                      }}
                      role="option"
                      aria-selected={index() === highlightIndex()}
                      data-testid={`settings-section-tab-${section.id}`}
                      onClick={() => selectIndex(index())}
                    >
                      <Glyph name={SECTION_ICONS[section.id]} class="settings-overlay__nav-icon" />
                      <span class="shell-overlay__row-main">
                        <span class="shell-overlay__row-title">{section.label}</span>
                      </span>
                    </li>
                  )}
                </For>
              </ul>
            </nav>
          }
        >
          <Show
            when={searchResults().length > 0}
            fallback={
              <p class="settings-overlay__search-empty" data-testid="settings-search-empty">
                No matching settings.
              </p>
            }
          >
            <ul
              id="settings-search-results"
              class="shell-overlay__list settings-overlay__search-results"
              data-testid="settings-search-results"
              role="listbox"
              aria-label="Matching settings"
            >
              <For each={searchResults()}>
                {(entry, index) => (
                  <li
                    id={`settings-search-option-${entry.id}`}
                    class="shell-overlay__row"
                    classList={{
                      "shell-overlay__row--active": index() === searchHighlight(),
                    }}
                    role="option"
                    aria-selected={index() === searchHighlight()}
                    data-testid={`settings-search-result-${entry.id}`}
                    onClick={() => activateSearchEntry(entry)}
                  >
                    <span class="shell-overlay__row-main">
                      <span class="shell-overlay__row-title">{entry.label}</span>
                      <span class="settings-overlay__search-desc">{entry.description}</span>
                      <span class="shell-overlay__row-id">{settingsSectionLabel(entry.section)}</span>
                    </span>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </Show>
        <p class="settings-overlay__brand">Quickthorn {QUICKTHORN_VERSION}</p>
      </aside>
      <div class="settings-overlay__main">
        <Show when={props.onBackToHelp}>
          <button
            type="button"
            class="settings-overlay__back"
            data-testid="settings-back-to-help"
            onClick={() => void requestBackToHelp()}
          >
            <Glyph name="arrowLeft" class="settings-overlay__back-icon" />
            Back to Keyboard Help
          </button>
        </Show>
        <button
          type="button"
          class="settings-overlay__close"
          data-testid="settings-close"
          aria-label="Close settings"
          onClick={() => requestClose()}
        >
          <Glyph name="close" class="settings-overlay__close-icon" />
        </button>
        <div
          class="settings-overlay__panel settings-overlay__scroll"
          classList={{
            "settings-overlay__panel--file-colors": activeSection() === "file-colors",
            "settings-overlay__panel--managed": activeSection() === "managed",
          }}
          data-testid={`settings-section-${activeSection()}`}
          // Named after the section it holds: the panel's contents swap when
          // the nav highlight moves, and a region a screen reader can name is
          // what tells the user the swap happened.
          role="group"
          aria-label={settingsSectionLabel(activeSection())}
        >
          {/* One live component per section. The managed settings metadata
              also supplies the descriptions and control IDs for search. */}
          <Switch>
              <Match when={activeSection() === "appearance"}>
                <AppearanceSection trackWrite={(write) => saveTracker.track(write)}
                  folderTree={props.folderTree} onFolderTreeSaved={props.onFolderTreeSaved} />
              </Match>
            <Match when={activeSection() === "file-colors"}>
              <FileColorsSection
                activeSide={props.activeSide}
                gitDimIgnored={props.gitSettings?.enabled === true && props.gitSettings?.dim_ignored === true}
                onGuardChange={(guard) => {
                  fileColorsGuard = guard;
                }}
              />
            </Match>
            <Match when={activeSection() === "keymap"}>
              <KeymapSection
                onRegistryChange={props.onCommandRegistryChange}
                targetCommandId={props.keymapTargetCommandId}
                trackWrite={(write) => saveTracker.track(write)}
              />
            </Match>
            <Match when={activeSection() === "tools"}>
              <>
                <ToolsSection />
                <Show when={props.userCommands && props.onSaveUserCommands && props.onSetPinnedCommands}>
                  <UserCommandsCard
                    snapshot={props.userCommands!}
                    pinnedCommands={props.pinnedCommands ?? []}
                    onSaveCommands={props.onSaveUserCommands!}
                    onSetPinnedCommands={props.onSetPinnedCommands!}
                  />
                </Show>
              </>
            </Match>
            <Match when={activeSection() === "vcs"}>
              <VcsSection
                git={props.gitSettings}
                onGitChange={props.onGitSettingChange}
                onGitDimIgnoredChange={props.onGitDimIgnoredSettingChange}
                onVcsBadgePositionChange={props.onVcsBadgePositionChange}
                svn={props.svnSettings}
                onSvnChange={props.onSvnSettingChange}
                quickActions={props.vcsQuickActionsSettings}
                onQuickActionsChange={props.onVcsQuickActionsChange}
                trackWrite={(write) => saveTracker.track(write)}
              />
            </Match>
            <Match when={activeSection() === "total-commander"}>
              <TotalCommanderSection
                onRegistryChange={props.onCommandRegistryChange}
                trackWrite={(write) => saveTracker.track(write)}
              />
            </Match>
            <Match when={activeSection() === "performance"}>
              <PerformanceSettingsSection />
            </Match>
            <Match when={activeSection() === "archives"}>
              <ArchiveSettingsSection />
            </Match>
            <Match when={activeSection() === "general"}>
              <GeneralSection
                onHistorySettingsSaved={props.onHistorySettingsSaved}
                onUndoSettingsSaved={props.onUndoSettingsSaved}
                onContextMenuModeSaved={props.onContextMenuModeSaved}
                onMouseBackButtonSaved={props.onMouseBackButtonSaved}
                onClipboardSaved={props.onClipboardSaved}
                updates={props.updates}
              />
            </Match>
            <Match when={activeSection() === "managed"}>
              <ManagedFoldersSettings
                snapshot={managedSettings()?.snapshot}
                loadError={managedSettings()?.error}
                activeFolderPath={props.activeFolderPath}
                targetSetting={managedTargetSetting()}
                onReload={refreshManagedSettings}
                onOpenScanMove={props.onOpenManagedScan}
                trackWrite={(write) => saveTracker.track(write)}
              />
            </Match>
          </Switch>
        </div>
      </div>
      <div class="shell-overlay__actions" data-testid="settings-footer">
        <p class="settings-overlay__status" data-testid="settings-footer-status" aria-live="polite">
          <Glyph name="checkCircle" class="settings-overlay__status-icon" />
          <span>{footerStatus()}</span>
        </p>
        <button
          type="button"
          class="shell-overlay__btn"
          classList={{ "shell-overlay__btn--primary": activeSection() !== "managed", "settings-overlay__done": true }}
          data-testid="settings-done"
          onClick={() => requestClose()}
        >Done</button>
      </div>
    </dialog>
  );
}
