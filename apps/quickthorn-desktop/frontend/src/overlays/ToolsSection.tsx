/**
 * Tools section of the Config UI (task 6.1, restyled to the Appearance
 * standard by task 02-7): external editor picker (detected editors, native
 * Browse, command with optional flags, live validation, and per-extension F4
 * rules), the external terminal executable, the command dock shell, and
 * the viewer's default mode and line wrapping.
 *
 * All decision logic — the option list, the reads, the writes, and the
 * synchronous control state — lives in `./tools.ts` and, under it,
 * `./setting-controls.ts`, both fully unit tested. This component is only the
 * DOM glue vitest's node environment cannot exercise, the same split
 * `AppearanceSection.tsx`/`appearance.ts` and `KeymapSection.tsx`/`keymap.ts`
 * already use.
 */
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { pickEditorExecutable, pickTerminalExecutable } from "../api";
import type {
  DetectedEditorSnapshot,
  EditorRuleSnapshot,
  EditorValidationSnapshot,
  ViewerDefaultMode,
} from "../generated/api";
import { RemoteEditSettings } from "./RemoteEditSettings";
import { segmentedKeyDownFor, SettingTextController, updateSettings } from "./setting-controls";
import {
  createEditorController,
  createF3WrapController,
  createOpenCreatedFileInEditorController,
  createQuickViewWrapController,
  createViewerModeController,
  editorStatus,
  formatExtensionsList,
  loadEditorDiagnostics,
  loadToolsSettings,
  matchesDetectedEditor,
  parseExtensionsInput,
  VIEWER_MODE_OPTIONS,
  writeEditorRules,
  type ToolsSettings,
} from "./tools";

export function ToolsSection() {
  const [editorDraft, setEditorDraft] = createSignal("");
  const [editorStored, setEditorStored] = createSignal("");
  const [editorRules, setEditorRules] = createSignal<EditorRuleSnapshot[]>([]);
  const [detectedEditors, setDetectedEditors] = createSignal<DetectedEditorSnapshot[]>([]);
  const [validation, setValidation] = createSignal<EditorValidationSnapshot | null>(null);
  const [ruleValidations, setRuleValidations] = createSignal<EditorValidationSnapshot[]>([]);
  const [browsing, setBrowsing] = createSignal(false);
  const [savingRules, setSavingRules] = createSignal(false);
  const [ruleExtensionsDraft, setRuleExtensionsDraft] = createSignal("");
  const [ruleEditorDraft, setRuleEditorDraft] = createSignal("");
  const [viewerHighlight, setViewerHighlight] = createSignal(0);
  const [openCreatedFileInEditor, setOpenCreatedFileInEditor] = createSignal(false);
  const [wrapF3, setWrapF3] = createSignal(false);
  const [wrapQuickView, setWrapQuickView] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  const [loaded, setLoaded] = createSignal<ToolsSettings>();
  const [terminalDraft, setTerminalDraft] = createSignal("");
  const [terminalStored, setTerminalStored] = createSignal("");
  const terminal = new SettingTextController(
    async value => (await updateSettings({ terminal: value })).tools.terminal ?? "",
    { onDraftChange: setTerminalDraft, onStoredChange: setTerminalStored, onError: setError },
  );
  const [shellDraft, setShellDraft] = createSignal("");
  const [shellStored, setShellStored] = createSignal("");
  const shell = new SettingTextController(
    async value => (await updateSettings({ shell: value.trim() })).tools.shell ?? "",
    { onDraftChange: setShellDraft, onStoredChange: setShellStored, onError: setError },
  );

  let validationTimer: ReturnType<typeof setTimeout> | null = null;
  let validationRequestId = 0;

  async function refreshDiagnostics(command?: string) {
    const requestId = ++validationRequestId;
    try {
      const diag = await loadEditorDiagnostics(command);
      if (requestId !== validationRequestId) return;
      setDetectedEditors(diag.detected);
      setValidation(diag.validation);
      setRuleValidations(diag.rule_validations ?? []);
    } catch {
      // Diagnostics are advisory; do not block editing or clobber save errors.
    }
  }

  function scheduleValidation(command: string) {
    if (validationTimer !== null) clearTimeout(validationTimer);
    validationTimer = setTimeout(() => {
      validationTimer = null;
      void refreshDiagnostics(command);
    }, 150);
  }

  onCleanup(() => {
    if (validationTimer !== null) clearTimeout(validationTimer);
  });

  const editor = createEditorController({
    onDraftChange: setEditorDraft,
    onStoredChange: (stored) => {
      setEditorStored(stored);
      void refreshDiagnostics(stored);
    },
    onError: setError,
  });

  const openCreatedInEditor = createOpenCreatedFileInEditorController({
    onValueChange: setOpenCreatedFileInEditor,
    onError: setError,
  });

  const viewer = createViewerModeController({
    onHighlightChange: setViewerHighlight,
    onApplied: () => {},
    onError: setError,
  });

  const f3Wrap = createF3WrapController({
    onValueChange: setWrapF3,
    onError: setError,
  });

  const quickViewWrap = createQuickViewWrapController({
    onValueChange: setWrapQuickView,
    onError: setError,
  });

  onMount(() => {
    // A fresh query on mount, not a signal seeded with a default: the section
    // must show what `Query::Settings` actually holds, including a value
    // changed by the CLI or a hand-edited settings.toml.
    loadToolsSettings()
      .then((settings) => {
        editor.initialize(settings.editor);
        terminal.initialize(settings.terminal);
        shell.initialize(settings.shell);
        setEditorRules(settings.editorRules);
        openCreatedInEditor.initialize(settings.openCreatedFileInEditor);
        viewer.initialize(settings.viewerMode);
        f3Wrap.initialize(settings.wrapF3);
        quickViewWrap.initialize(settings.wrapQuickView);
        setLoaded(settings);
        void refreshDiagnostics(settings.editor);
      })
      .catch((err: unknown) => setError(err instanceof Error ? err.message : String(err)));
  });

  async function selectDetectedEditor(command: string) {
    setError(null);
    editor.setDraft(command);
    await editor.submit();
  }

  async function browseForExecutable(target: "editor" | "editor-rule" | "terminal") {
    if (browsing()) return;
    setBrowsing(true);
    setError(null);
    try {
      const picked = await (target === "terminal" ? pickTerminalExecutable() : pickEditorExecutable());
      if (!picked) return;
      if (target === "editor-rule") {
        setRuleEditorDraft(picked);
        return;
      }
      const field = target === "terminal" ? terminal : editor;
      field.setDraft(picked);
      await field.submit();
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBrowsing(false);
    }
  }

  async function addEditorRule(event: SubmitEvent) {
    event.preventDefault();
    const extensions = parseExtensionsInput(ruleExtensionsDraft());
    const command = ruleEditorDraft().trim();
    if (extensions.length === 0) {
      setError("Enter at least one file extension (for example: rs, toml, md).");
      return;
    }
    if (command.length === 0) {
      setError("Choose or enter an editor command for this file-type rule.");
      return;
    }
    setSavingRules(true);
    setError(null);
    try {
      const next = [...editorRules(), { extensions, editor: command }];
      const stored = await writeEditorRules(next);
      setEditorRules(stored);
      setRuleExtensionsDraft("");
      setRuleEditorDraft("");
      void refreshDiagnostics(editorDraft());
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingRules(false);
    }
  }

  async function removeEditorRule(index: number) {
    setSavingRules(true);
    setError(null);
    try {
      const next = editorRules().filter((_, idx) => idx !== index);
      const stored = await writeEditorRules(next);
      setEditorRules(stored);
      void refreshDiagnostics(editorDraft());
    } catch (err: unknown) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSavingRules(false);
    }
  }

  const onViewerKeyDown = segmentedKeyDownFor<ViewerDefaultMode>(viewer, VIEWER_MODE_OPTIONS.length);

  return (
    <>
      <h3 class="settings-overlay__panel-title">Tools</h3>
      <p class="settings-overlay__panel-copy">Configure the editor, external terminal, command dock, and viewer.</p>
      <Show when={loaded()} fallback={<p class="shell-overlay__loading">Loading…</p>}>
        <div class="appearance-group__head">
          <p class="appearance-group__label">Editor (F4)</p>
        </div>

        <Show when={detectedEditors().length > 0}>
          <div class="settings-editor__detected" data-testid="tools-editor-detected">
            <p class="appearance-choice__label">Default F4 editor</p>
            <p class="appearance-choice__help">
              Click an installed editor to set it as your default F4 editor immediately:
            </p>
            <div class="settings-editor__chips" role="group" aria-label="Detected editors">
              <button
                type="button"
                class="settings-editor__chip"
                classList={{ "settings-editor__chip--selected": editorStored() === "" }}
                aria-pressed={editorStored() === ""}
                data-testid="tools-editor-chip-automatic"
                onClick={() => void selectDetectedEditor("")}
              >
                Automatic
              </button>
              <For each={detectedEditors()}>
                {(item) => (
                  <button
                    type="button"
                    class="settings-editor__chip"
                    classList={{
                      "settings-editor__chip--selected": matchesDetectedEditor(editorStored(), item),
                    }}
                    aria-pressed={matchesDetectedEditor(editorStored(), item)}
                    title={item.command}
                    data-testid={`tools-editor-chip-${item.id}`}
                    onClick={() => void selectDetectedEditor(item.command)}
                  >
                    {item.name}
                  </button>
                )}
              </For>
            </div>
          </div>
        </Show>

        <form
          data-testid="tools-editor-form"
          onSubmit={(event) => {
            // Plain form, deliberately not `method="dialog"` — that would
            // close the Settings overlay on every save.
            event.preventDefault();
            void editor.submit();
          }}
        >
          <label class="appearance-choice__label" for="tools-editor-input">
            External editor command
          </label>
          <p class="appearance-choice__help">
            Leave empty to use VISUAL, EDITOR, then the platform default. Quote paths with spaces when adding flags (for example: &quot;C:\...\Code.exe&quot; --reuse-window).
          </p>
          <div class="settings-editor__field">
            <input
              id="tools-editor-input"
              class="shell-overlay__filter"
              style={{ flex: "1" }}
              type="text"
              value={editorDraft()}
              placeholder="Automatic: VISUAL, EDITOR, then the platform default"
              data-testid="tools-editor-input"
              data-setting-id="tools.editor"
              onInput={(event) => {
                const value = event.currentTarget.value;
                editor.setDraft(value);
                scheduleValidation(value);
              }}
            />
            <button
              type="button"
              class="shell-overlay__btn"
              data-testid="tools-editor-browse"
              disabled={browsing()}
              onClick={() => void browseForExecutable("editor")}
            >
              Browse…
            </button>
            <button
              type="submit"
              class="shell-overlay__btn shell-overlay__btn--primary"
              data-testid="tools-editor-save"
              disabled={editorDraft() === editorStored()}
            >
              Save editor
            </button>
          </div>
          <p class="appearance-choice__help settings-editor__status" data-testid="tools-editor-stored">
            {editorStatus(editorDraft(), editorStored())}
          </p>
          <Show when={validation()}>
            {(check) => (
              <p
                class="appearance-choice__help settings-editor__validation"
                data-status={check().status}
                data-testid="tools-editor-validation"
              >
                {check().message}
              </p>
            )}
          </Show>
        </form>

        <details
          class="settings-editor__rules"
          data-testid="tools-editor-rules"
          open={editorRules().length > 0}
        >
          <summary class="settings-editor__rules-summary">
            Per-extension overrides
            {editorRules().length > 0 ? ` (${editorRules().length})` : " (optional)"}
          </summary>
          <p class="appearance-choice__help">
            Use a different F4 editor for specific extensions (for example: rs, toml, md). First matching rule wins; all other files use the default F4 editor above.
          </p>
          <Show when={editorRules().length > 0}>
            <ul class="settings-editor__rule-list" data-testid="tools-editor-rule-list">
              <For each={editorRules()}>
                {(rule, index) => (
                  <li class="settings-editor__rule-row" data-testid="tools-editor-rule-row">
                    <div class="settings-editor__rule-info">
                      <span class="settings-editor__rule-exts">
                        {formatExtensionsList(rule.extensions)}
                      </span>
                      <code class="settings-editor__rule-cmd">{rule.editor}</code>
                      <Show when={ruleValidations()[index()]}>
                        {(check) => (
                          <Show when={check().status !== "valid"}>
                            <span
                              class="settings-editor__validation"
                              data-status={check().status}
                            >
                              {check().message}
                            </span>
                          </Show>
                        )}
                      </Show>
                    </div>
                    <button
                      type="button"
                      class="shell-overlay__btn"
                      disabled={savingRules()}
                      data-testid={`tools-editor-rule-remove-${index()}`}
                      onClick={() => void removeEditorRule(index())}
                    >
                      Remove
                    </button>
                  </li>
                )}
              </For>
            </ul>
          </Show>
          <form class="settings-editor__rule-form" data-testid="tools-editor-rule-form" onSubmit={(e) => void addEditorRule(e)}>
            <input
              type="text"
              class="shell-overlay__filter settings-editor__rule-ext-input"
              aria-label="File extensions"
              placeholder="rs, toml, md"
              data-testid="tools-editor-rule-extensions"
              value={ruleExtensionsDraft()}
              disabled={savingRules()}
              onInput={(e) => setRuleExtensionsDraft(e.currentTarget.value)}
            />
            <Show when={detectedEditors().length > 0}>
              <select
                class="find-overlay__select settings-editor__rule-preset"
                aria-label="Fill command from a detected editor"
                data-testid="tools-editor-rule-preset"
                disabled={savingRules()}
                onChange={(e) => {
                  const chosen = e.currentTarget.value;
                  if (chosen) setRuleEditorDraft(chosen);
                  e.currentTarget.value = "";
                }}
              >
                <option value="">Fill detected…</option>
                <For each={detectedEditors()}>
                  {(item) => <option value={item.command}>{item.name}</option>}
                </For>
              </select>
            </Show>
            <input
              type="text"
              class="shell-overlay__filter settings-editor__rule-cmd-input"
              aria-label="Editor command for extensions"
              placeholder="Editor command or path"
              data-testid="tools-editor-rule-command"
              value={ruleEditorDraft()}
              disabled={savingRules()}
              onInput={(e) => setRuleEditorDraft(e.currentTarget.value)}
            />
            <button
              type="button"
              class="shell-overlay__btn"
              disabled={browsing() || savingRules()}
              data-testid="tools-editor-rule-browse"
              onClick={() => void browseForExecutable("editor-rule")}
            >
              Browse…
            </button>
            <button
              type="submit"
              class="shell-overlay__btn shell-overlay__btn--primary"
              disabled={
                savingRules() ||
                parseExtensionsInput(ruleExtensionsDraft()).length === 0 ||
                ruleEditorDraft().trim().length === 0
              }
              data-testid="tools-editor-rule-add"
            >
              Add rule
            </button>
          </form>
        </details>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="tools-open-created-file-in-editor">
              Open created file in editor
            </label>
            <p class="appearance-choice__help" id="tools-open-created-file-in-editor-help">
              Default for New file (Shift+F4): launch the F4 editor after creating a local file.
            </p>
          </div>
          <input
            id="tools-open-created-file-in-editor"
            class="settings-switch"
            type="checkbox"
            data-testid="tools-open-created-file-in-editor"
            data-setting-id="tools.open-created-file-in-editor"
            aria-describedby="tools-open-created-file-in-editor-help"
            checked={openCreatedFileInEditor()}
            onChange={(event) => void openCreatedInEditor.set(event.currentTarget.checked)}
          />
        </div>

        <Show when={loaded()}>
          {settings => <RemoteEditSettings mode={settings().remoteEditSyncMode} maxBytes={settings().remoteEditMaxBytes} />}
        </Show>

        <hr class="settings-overlay__divider" />

        <form onSubmit={(event) => {
          event.preventDefault();
          void terminal.submit();
        }}>
          <label class="appearance-choice__label" for="tools-terminal">External terminal</label>
          <p class="appearance-choice__help" id="tools-terminal-help">
            Open Terminal Here (F9 by default) starts this program in the active folder.
            Enter an executable name or path without quotes or arguments.
            Leave empty to use QUICKTHORN_TERMINAL or the platform default (cmd.exe on Windows).
          </p>
          <div class="settings-editor__field">
            <input
              id="tools-terminal"
              class="shell-overlay__filter"
              style={{ flex: "1", "min-width": "0" }}
              type="text"
              autocomplete="off"
              spellcheck={false}
              placeholder="Automatic"
              data-testid="tools-terminal"
              data-setting-id="tools.terminal"
              aria-describedby="tools-terminal-help"
              value={terminalDraft()}
              onInput={(event) => terminal.setDraft(event.currentTarget.value)}
            />
            <button
              type="button"
              class="shell-overlay__btn"
              aria-label="Browse for terminal executable"
              data-testid="tools-terminal-browse"
              disabled={browsing()}
              onClick={() => void browseForExecutable("terminal")}
            >
              Browse…
            </button>
            <button
              type="submit"
              class="shell-overlay__btn shell-overlay__btn--primary"
              data-testid="tools-terminal-save"
              disabled={terminalDraft() === terminalStored()}
            >
              Save terminal
            </button>
          </div>
          <p class="appearance-choice__help settings-editor__status" data-testid="tools-terminal-stored" role="status">
            {terminalDraft() === terminalStored()
              ? "Saved. Takes effect the next time you open a terminal."
              : "Unsaved. Press Enter or Save terminal."}
          </p>
        </form>

        <hr class="settings-overlay__divider" />

        <div class="appearance-group__head">
          <p class="appearance-group__label">Command dock</p>
        </div>
        <form onSubmit={event => { event.preventDefault(); void shell.submit(); }}>
          <label class="appearance-choice__label" for="tools-shell">Shell</label>
          <p class="appearance-choice__help" id="tools-shell-help">Leave empty to use QUICKTHORN_SHELL or the platform default.</p>
          <div class="settings-editor__field">
            <input id="tools-shell" class="shell-overlay__filter" type="text" autocomplete="off" spellcheck={false}
              data-testid="tools-shell" aria-describedby="tools-shell-help" placeholder="Automatic"
              value={shellDraft()} onInput={event => shell.setDraft(event.currentTarget.value)} />
            <button type="submit" class="shell-overlay__btn shell-overlay__btn--primary" data-testid="tools-shell-save"
              disabled={shellDraft() === shellStored()}>Save shell</button>
          </div>
        </form>

        <hr class="settings-overlay__divider" />
        <div class="appearance-group__head">
          <p class="appearance-group__label">Viewer</p>
        </div>
        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <p class="appearance-choice__label" id="tools-viewer-label">
              Default mode
            </p>
            <p class="appearance-choice__help">
              How F3 opens a file. Auto detects text vs. binary per file.
            </p>
          </div>
          <div
            class="appearance-segmented"
            role="radiogroup"
            aria-labelledby="tools-viewer-label"
            data-testid="tools-viewer-list"
            data-setting-id="tools.viewer-mode"
            tabIndex={0}
            aria-activedescendant={`tools-viewer-option-${VIEWER_MODE_OPTIONS[viewerHighlight()]?.id}`}
            onKeyDown={onViewerKeyDown}
          >
            <For each={VIEWER_MODE_OPTIONS}>
              {(option, index) => (
                <div
                  id={`tools-viewer-option-${option.id}`}
                  class="appearance-segment"
                  classList={{ "appearance-segment--selected": index() === viewerHighlight() }}
                  role="radio"
                  aria-checked={index() === viewerHighlight()}
                  data-testid={`tools-viewer-${option.id}`}
                  onClick={() => void viewer.select(index())}
                >
                  <span class="appearance-segment__label">{option.label}</span>
                </div>
              )}
            </For>
          </div>
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="tools-wrap-f3">
              F3 Wrap
            </label>
            <p class="appearance-choice__help" id="tools-wrap-f3-help">
              Wrap long lines in the full-file viewer.
            </p>
          </div>
          <input
            id="tools-wrap-f3"
            class="settings-switch"
            type="checkbox"
            data-testid="tools-wrap-f3"
            data-setting-id="tools.wrap-f3"
            aria-describedby="tools-wrap-f3-help"
            checked={wrapF3()}
            onChange={(event) => void f3Wrap.set(event.currentTarget.checked)}
          />
        </div>

        <div class="appearance-choice settings-row">
          <div class="appearance-choice__copy">
            <label class="appearance-choice__label" for="tools-wrap-quick-view">
              Quick View Wrap
            </label>
            <p class="appearance-choice__help" id="tools-wrap-quick-view-help">
              Wrap long lines in the side preview.
            </p>
          </div>
          <input
            id="tools-wrap-quick-view"
            class="settings-switch"
            type="checkbox"
            data-testid="tools-wrap-quick-view"
            data-setting-id="tools.wrap-quick-view"
            aria-describedby="tools-wrap-quick-view-help"
            checked={wrapQuickView()}
            onChange={(event) => void quickViewWrap.set(event.currentTarget.checked)}
          />
        </div>
      </Show>
      <Show when={error()}>
        {(text) => (
          <p class="shell-overlay__error" data-testid="tools-error" role="alert">
            {text()}
          </p>
        )}
      </Show>
    </>
  );
}
