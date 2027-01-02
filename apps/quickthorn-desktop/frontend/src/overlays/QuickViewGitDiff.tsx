/**
 * Quick View's Git diff mode (`git-quick-view-diff`): on a changed file the
 * user picks the staged or unstaged diff instead of the file preview. The
 * core reads the cursor file's Git status from the pane scan, so following
 * the cursor never runs Git by itself.
 */
import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import { query } from "../api";
import { dispatch } from "../coreCommandGateway";
import { pageBeyondEdge } from "./pageBeyondEdge";
import type { GitDiffKind, QuickViewGitDiff as Answer } from "../generated/api";
import "./comparison.css";

const WINDOW_ROWS = 200;
const POLL_MS = 150;
const kindLabel: Record<GitDiffKind, string> = { staged: "Staged", unstaged: "Unstaged" };

export function QuickViewGitDiff(props: {
  revision: number;
  gitRevision: string;
  onShown: (shown: boolean) => void;
}) {
  const [answer, setAnswer] = createSignal<Answer>();
  const [offset, setOffset] = createSignal(0);
  const [error, setError] = createSignal("");
  let alive = true;
  let session: number | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Only the newest request paints: a late answer for the previous cursor
  // file must not replace the current one.
  let latest = 0;

  async function refresh() {
    clearTimeout(timer);
    const request = ++latest;
    try {
      const result = await query({ QuickViewGitDiff: { offset: offset(), len: WINDOW_ROWS } });
      if (!alive || request !== latest || typeof result !== "object" || !("QuickViewGitDiff" in result)) return;
      const next = result.QuickViewGitDiff;
      const window = next.window;
      if (window && session !== undefined && window.session !== session && offset() !== 0) {
        // Another file's diff: start from its top.
        session = window.session;
        setOffset(0);
        void refresh();
        return;
      }
      session = window?.session;
      setError("");
      setAnswer(next);
      props.onShown(window != null);
      if (window && (window.status === "comparing" || window.window_pending)) {
        timer = setTimeout(() => void refresh(), POLL_MS);
      }
    } catch (failure) {
      if (alive && request === latest) setError(String(failure));
    }
  }

  async function choose(kind: GitDiffKind | null) {
    try {
      await dispatch({ SetQuickViewGitDiff: { kind } });
      setOffset(0);
      await refresh();
    } catch (failure) {
      setError(String(failure));
    }
  }

  /** Continue reading where the previous slice stopped. */
  async function page(forward: boolean, scroller: HTMLElement) {
    const window = answer()?.window;
    const total = window?.total_rows ?? 0;
    const next = Math.max(0, offset() + (forward ? WINDOW_ROWS : -WINDOW_ROWS));
    if (!window || next === offset() || next >= total) return;
    setOffset(next);
    await refresh();
    scroller.scrollTop = forward ? 0 : scroller.scrollHeight;
  }

  createEffect(on(() => [props.revision, props.gitRevision], () => void refresh()));
  onCleanup(() => {
    alive = false;
    clearTimeout(timer);
    props.onShown(false);
  });

  const rows = () => {
    const window = answer()?.window?.window;
    return window?.kind === "text" ? window.rows : [];
  };

  return (
    <Show when={(answer()?.available.length ?? 0) > 0 || error()}>
      <div class="quick-view__git" data-testid="quick-view-git">
        <div class="quick-view__git-modes" role="group" aria-label="Git diff">
          <button type="button" class="shell-overlay__btn" aria-pressed={answer()?.window == null}
            data-testid="quick-view-git-file" onClick={() => void choose(null)}>File</button>
          <For each={answer()?.available ?? []}>{(kind) =>
            <button type="button" class="shell-overlay__btn" aria-pressed={answer()?.kind === kind}
              data-testid={`quick-view-git-${kind}`} onClick={() => void choose(kind)}>{kindLabel[kind]}</button>
          }</For>
        </div>
        <Show when={error()}>{(message) => <p class="quick-view__git-error" role="alert">{message()}</p>}</Show>
        <Show when={answer()?.window}>{(view) =>
          <div class="quick-view__git-diff comparison-window" tabIndex={0} aria-label="Git diff"
            data-testid="quick-view-git-diff" onKeyDown={(event) => {
              const direction = pageBeyondEdge(event, event.currentTarget);
              if (direction !== "up" && direction !== "down") return;
              event.preventDefault();
              event.stopPropagation();
              void page(direction === "down", event.currentTarget);
            }}>
            <Show when={view().labels}>{(labels) =>
              <div class="comparison-roots"><span>{labels()[0]}</span><span>{labels()[1]}</span></div>
            }</Show>
            <Show when={view().error}>{(failure) => <p role="alert">{failure().reason}</p>}</Show>
            <Show when={view().status === "comparing"}><p role="status">Comparing…</p></Show>
            <Show when={view().status !== "comparing" && view().hunk_count === 0 && !view().error}>
              <p role="status">No differences.</p>
            </Show>
            <Show when={view().mode === "binary"}><p role="status">Binary files differ.</p></Show>
            <table class="comparison-diff">
              <tbody><For each={rows()}>{(row) =>
                <tr classList={{ "comparison-changed": row.hunk != null }}>
                  <td>{row.left?.number}</td><td><code>{row.left?.text}</code></td>
                  <td>{row.right?.number}</td><td><code>{row.right?.text}</code></td>
                </tr>
              }</For></tbody>
            </table>
          </div>
        }</Show>
      </div>
    </Show>
  );
}
