import { createEffect, createMemo, For, Index, Show } from "solid-js";
import { displayPath } from "./nativePath";
import { historyWarning, isDockEntry, type CommandDockState } from "./commandDockState";
import { runStatus, type CommandDockRuns } from "./commandDockRuns";
import { chordFromEvent, type KeyEventLike } from "./keys/chord";
import { isTextEntryKey } from "./keys/textInput";
import type { CommandInfo } from "./generated/api";
import { formatDateTime } from "./dateTimeFormat";

function age(timestamp: number): string {
  const seconds = Math.max(0, Math.floor((Date.now() - timestamp) / 1000));
  if (seconds < 60) return "Just now";
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ago`;
  return `${Math.floor(seconds / 86400)} d ago`;
}

export function isCommandDockChord(event: KeyEventLike & { target?: unknown }, bindings: ReadonlySet<string>): boolean {
  if (!(event.target instanceof HTMLInputElement) || event.target.id !== "command-dock-input") return false;
  // Keep normal typing, caret movement, clipboard, and undo on the native input.
  if (!event.ctrlKey && !event.altKey && !event.metaKey && !/^F\d+$/.test(event.key)) return false;
  const key = event.key.toLowerCase();
  if (["arrowleft", "arrowright", "home", "end", "backspace", "delete", "insert", "tab"].includes(key)) return false;
  if ((event.ctrlKey || event.metaKey) && !event.altKey && /^[acvxyz]$/.test(key)) return false;
  const chord = chordFromEvent(event);
  return chord !== null && bindings.has(chord);
}

export function commandDockBindings(commands: readonly Pick<CommandInfo, "id" | "bindings">[]): ReadonlySet<string> {
  return new Set(commands.filter(command => isDockEntry(command.id)).flatMap(command => command.bindings));
}

export function CommandDock(props: {
  dock: CommandDockState;
  runs: CommandDockRuns;
  openHistory: () => void;
  bindings?: ReadonlySet<string>;
  focusHint?: string;
  historyHint?: string;
}) {
  const { dock, runs } = props;
  const folder = () => displayPath(dock.state()?.folder_display ?? dock.scope()?.folder ?? "");
  const prompt = () => {
    const full = folder();
    const separator = /^[A-Za-z]:\\|^\\\\/.test(full) ? "\\" : "/";
    const slash = full.lastIndexOf(separator);
    return slash >= 0 && slash < full.length - 1
      ? [full.slice(0, slash), full.slice(slash)] : [full, ""];
  };
  const mode = () => {
    if (dock.armed()) return dock.armed()?.terminal ? "Shift+Enter to confirm" : "Enter to confirm";
    if (dock.mode() === "navigate") return "Go to folder";
    if (dock.mode() === "palette") return "Commands";
    const state = dock.state();
    if (!state) return "";
    if (!state.is_local) return "No local shell";
    if (state.shell.kind === "unavailable") return "Shell unavailable";
    return state.shell.program.split(/[\\/]/).at(-1);
  };
  const warning = () => dock.armed()?.message ?? dock.message();
  const notice = () => warning() ?? dock.notice();
  const outputRun = () => runs.attention() ?? runs.running() ?? runs.runs()[0];
  const otherResult = () => {
    const pending = runs.attention();
    return pending !== undefined && pending.run !== runs.selected();
  };
  const showOutputStatus = () => runs.selected() === undefined || otherResult();
  const runningInRow = () => runs.run()?.state.kind === "running" ? undefined : runs.running();
  const runAnnouncement = createMemo(() => {
    const run = runs.attention() ?? runs.run() ?? outputRun();
    return run && `${run.line}. ${runStatus(run)}`;
  });
  const completionAnnouncement = () => {
    const window = dock.completion();
    const index = dock.candidate();
    const item = window?.candidates[index];
    return item && `${item.label}, suggestion ${index + 1} of ${window.candidates.length}`;
  };
  let outputButton: HTMLButtonElement | undefined;
  let historyList: HTMLUListElement | undefined;
  let lines: HTMLDivElement | undefined;
  let following = true;
  let followedRun: number | undefined;

  function closeOutput() {
    const active = document.activeElement;
    if (!dock.visible() && active?.closest(".command-dock")) dock.escape();
    else if (active?.closest("#command-dock-drawer")) outputButton?.focus();
    runs.setSelected(undefined);
  }

  function onKeyDown(event: KeyboardEvent) {
    if (isTextEntryKey(event)) { event.stopPropagation(); return; }
    if (props.bindings && isCommandDockChord(event, props.bindings)) return;
    const input = event.target instanceof HTMLInputElement && event.target.id === "command-dock-input";
    let action: (() => void) | undefined;
    if (event.key === "Escape") action = () => {
      if (dock.popover()) {
        dock.focus();
        dock.dismissed();
      } else if (runs.selected() !== undefined) closeOutput();
      else dock.escape();
    };
    const key = event.key.toLowerCase();
    const historyOpen = dock.popover() === "history";
    if (historyOpen && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey) {
      const current = event.target instanceof HTMLElement ? event.target.closest("li") : null;
      const rows = [...(historyList?.querySelectorAll<HTMLButtonElement>("[data-dock-history-choice]") ?? [])];
      const index = rows.findIndex(row => row.parentElement === current);
      if (key === "arrowup" || key === "arrowdown") {
        action = () => rows[index < 0 ? 0 : Math.max(0, Math.min(rows.length - 1, index + (key === "arrowup" ? -1 : 1)))]?.focus();
      } else if (key === "enter" && (input || rows[index] === event.target)) {
        action = () => { if (!event.repeat) (rows[index] ?? rows[0])?.click(); };
      }
    }
    if (input && !historyOpen && !event.altKey && !event.metaKey) {
      if (!event.shiftKey && ((!event.ctrlKey && key === "arrowup") || (event.ctrlKey && key === "e"))) {
        action = () => void dock.walkHistory(-1);
      }
      if (!event.shiftKey && ((!event.ctrlKey && key === "arrowdown") ||
          (event.ctrlKey && key === "x" && event.target.selectionStart === event.target.selectionEnd))) {
        action = () => void dock.walkHistory(1);
      }
      if (!event.ctrlKey && key === "enter") action = () => { if (!event.repeat) void dock.submit(event.shiftKey); };
      if (!event.ctrlKey && !event.shiftKey && key === "tab" && dock.line().trim()) action = () => void dock.complete();
    }
    event.stopPropagation();
    if (action) {
      event.preventDefault();
      action();
    }
  }

  function stop(run: number) {
    // The Stop control disappears when the authoritative terminal state arrives.
    outputButton?.focus();
    void runs.stop(run);
  }

  createEffect(() => {
    if (dock.popover() === "completion" && dock.candidate() >= 0) {
      document.getElementById(`command-dock-candidate-${dock.candidate()}`)?.scrollIntoView?.({ block: "nearest" });
    }
  });
  createEffect(() => {
    const selected = runs.selected();
    const output = runs.output();
    if (selected !== followedRun) {
      following = true;
      followedRun = selected;
    }
    if (selected === undefined || output?.run !== selected || !following) return;
    queueMicrotask(() => {
      if (lines?.isConnected && following && runs.output() === output) lines.scrollTop = lines.scrollHeight;
    });
  });
  createEffect(() => {
    if (dock.popover() === "history") runs.setSelected(undefined);
  });

  return (
    <>
    <span class="command-dock__sr-only" role="status">{runAnnouncement()}</span>
    <span class="command-dock__sr-only" role="status">{completionAnnouncement()}</span>
    <span id="command-dock-notice" class="command-dock__sr-only" role="status">{notice()} {dock.armed() && dock.line()}</span>
    <Show when={dock.visible() || runs.attention() || runs.running() || runs.run()}>
      <section class="command-dock" aria-label="Command dock" data-testid="command-dock"
        onKeyDown={onKeyDown}
        onFocusOut={event => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
            dock.blur();
            if (!dock.visible()) runs.setSelected(undefined);
          }
        }}>
        <div class="command-dock__row" classList={{ "command-dock__row--compact": !dock.visible() }}>
          <Show when={dock.visible()}>
          <span class="command-dock__prompt" data-testid="command-dock-prompt" title={folder()} aria-label={folder()}>
            <span>{prompt()[0]}</span><Show when={prompt()[1]}>
              <span class="command-dock__leaf">{prompt()[1]}</span>
            </Show>
          </span>
          <input type="text" id="command-dock-input" data-testid="command-dock-input"
            ref={dock.setInput} value={dock.line()} disabled={!dock.scope()}
            aria-label="Command line" autocomplete="off" spellcheck={false}
            placeholder={props.focusHint ? `Type a command (${props.focusHint})` : "Type a command"}
            aria-describedby={notice() ? "command-dock-notice" : "command-dock-mode"}
            aria-controls={dock.popover() ? "command-dock-suggestions" : undefined}
            onInput={event => dock.edit(event.currentTarget.value,
              event.currentTarget.selectionStart ?? event.currentTarget.value.length, event.isComposing)}
          />
          <span id="command-dock-mode" class="command-dock__mode" classList={{ "command-dock__warning": !!dock.armed() }}>
            {dock.submitting() ? "Submitting…" : mode()}
          </span>
          </Show>
          <Show when={runningInRow()} fallback={
            <Show when={!dock.armed() && !runs.running() && !runs.run() && runs.success()}>
              <span class="command-dock__mode" role="status">{runs.success()}</span>
            </Show>
          }>
            {run => <>
              <span class="command-dock__running" title={run().line}>{run().line}</span>
              <span class="command-dock__elapsed" aria-label="Elapsed time">{runs.elapsed()} s</span>
              <button type="button" disabled={runs.stopping() !== undefined} onClick={() => stop(run().run)}>Stop</button>
            </>}
          </Show>
          <Show when={dock.visible()}>
          <button type="button" data-testid="command-dock-history" aria-controls="command-dock-suggestions"
            aria-expanded={dock.popover() === "history"} disabled={!dock.scope()}
            title={props.historyHint ? `Command history (${props.historyHint})` : "Command history"}
            onClick={() => {
              if (dock.popover() === "history") { dock.focus(); dock.dismissed(); }
              else { runs.setSelected(undefined); props.openHistory(); }
            }}>Command history</button>
          </Show>
          <Show when={outputRun()}>
            {latest => <button type="button" ref={outputButton} data-testid="command-dock-output"
              class="command-dock__output"
              classList={{ "command-dock__warning": showOutputStatus() &&
                (latest().state.kind === "failed_to_start" || (latest().state.kind === "exited" && runStatus(latest()) !== "Exit 0")) }}
              title={`${latest().line} · ${runStatus(latest())}`}
              aria-expanded={runs.selected() !== undefined} aria-controls="command-dock-drawer"
              onClick={() => {
                if (runs.selected() !== undefined && !otherResult()) closeOutput();
                else { dock.dismissed(); runs.setSelected(latest().run); }
              }}>Output{showOutputStatus() && ` · ${runStatus(latest())}`}</button>}
          </Show>
        </div>
        <div class="command-dock__float">
          <Show when={dock.popover()}>
            <div class="command-dock__overlay" id="command-dock-suggestions"
              role="region" aria-label={dock.popover() === "history" ? "Command history" : "Completions"}>
              <Show when={dock.popover() === "history"} fallback={
                <ul class="command-dock__choices">
                  <For each={dock.completion()?.candidates}>{(item, index) =>
                    <li id={`command-dock-candidate-${index()}`}>
                      <button type="button" classList={{ "command-dock__candidate--active": index() === dock.candidate() }}
                        onClick={() => dock.chooseCompletion(index(), true)}>
                        <code>{item.label}</code><Show when={item.is_directory}><span>Folder</span></Show>
                      </button>
                    </li>}
                  </For>
                </ul>
              }>
                <Show when={historyWarning(dock.history()?.warning)}>
                  <p class="command-dock__warning" role="status">{historyWarning(dock.history()?.warning)}</p>
                </Show>
                <Show when={dock.history()} fallback={<Show when={!notice()}><p role="status">Loading history…</p></Show>}>
                  {history => <Show when={history().entries.length} fallback={<p>No command history</p>}>
                    <ul class="command-dock__choices" ref={historyList}>
                      <For each={history().entries}>{entry =>
                        <li>
                          <button type="button" data-dock-history-choice onClick={() => dock.chooseHistory(entry.line)}
                            title={displayPath(entry.cwd)}>
                            <code>{entry.line}</code>
                            <Show when={entry.cwd === dock.state()?.folder_display}><span>Here</span></Show>
                            <span classList={{ "command-dock__warning": !!entry.last_exit_code }}>
                              {entry.last_exit_code == null ? "No exit status" : `Exit ${entry.last_exit_code}`}
                            </span>
                            <span>{age(entry.last_run_at_unix_ms)}</span>
                          </button>
                          <button type="button" data-dock-forget aria-label={`Forget ${entry.line}`}
                            aria-disabled={dock.historyBusy()} onClick={() => void dock.forget(entry.line)}>Forget</button>
                        </li>}
                      </For>
                    </ul>
                  </Show>}
                </Show>
              </Show>
            </div>
          </Show>
          <Show when={!dock.popover() && runs.run() ? runs.run() : undefined}>
            {run => <div class="command-dock__overlay command-dock__drawer" id="command-dock-drawer"
              role="region" aria-label="Command output">
              <div class="command-dock__run-header">
                <strong title={run().line}>{run().line}</strong>
                <span class="command-dock__mode" classList={{
                  "command-dock__warning": run().state.kind === "failed_to_start" ||
                    (run().state.kind === "exited" && runStatus(run()) !== "Exit 0"),
                }}>{runStatus(run())}</span>
                <button type="button" onClick={closeOutput}>Close</button>
              </div>
              <div class="command-dock__run-folder" title={displayPath(run().cwd)}>{displayPath(run().cwd)}</div>
              <Show when={runs.runs().length > 1}>
                <label>Run <select aria-label="Run" value={run().run} onChange={event => runs.setSelected(Number(event.currentTarget.value))}>
                  <Index each={runs.runs()}>{item => <option value={item().run} selected={item().run === run().run}>
                    {runStatus(item())} · {formatDateTime(new Date(item().started_at_unix_ms), { seconds: true })} · #{item().run} · {item().line}
                  </option>}</Index>
                </select></label>
              </Show>
              <Show when={runs.output()?.dropped_earlier}><p>Earlier output was dropped</p></Show>
              <div class="command-dock__lines" tabindex="0" role="region" aria-label="Captured output" data-testid="command-dock-lines"
                ref={element => { lines = element; following = true; }}
                onScroll={event => {
                  const el = event.currentTarget;
                  following = el.scrollHeight - el.clientHeight - el.scrollTop <= 2;
                }}>
                <Show when={runs.outputError()}><p role="alert">{runs.outputError()}</p></Show>
                <Show when={runs.output()}>{window =>
                  <Show when={window().lines.length} fallback={<p>No output</p>}>
                    <Index each={window().lines}>{line => <div data-stream={line().stream}>
                      <Show when={line().stream === "stderr"}><span class="command-dock__sr-only">Standard error: </span></Show>
                      {line().text || "\u00a0"}
                    </div>}</Index>
                  </Show>}
                </Show>
              </div>
              <div class="command-dock__actions">
                <Show when={run().state.kind === "running"}>
                  <button type="button" disabled={runs.stopping() !== undefined} onClick={() => stop(run().run)}>Stop</button>
                </Show>
                <button type="button" disabled={!runs.output()?.lines.length} onClick={() => void runs.copy()}>Copy</button>
                <button type="button" aria-disabled={!runs.terminalScope()}
                  title={runs.terminalScope() ? undefined : "Show the run folder in the active pane to open a terminal there"}
                  onClick={() => void runs.openTerminal()}>Open in terminal</button>
              </div>
            </div>}
          </Show>
          <Show when={notice()}>
            <div class="command-dock__notice" aria-hidden="true"
              classList={{ "command-dock__warning": !!warning() }}>
              {notice()}
              <Show when={dock.armed()}><code class="command-dock__confirm-line">{dock.line()}</code></Show>
            </div>
          </Show>
        </div>
      </section>
    </Show>
    </>
  );
}
