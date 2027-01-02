/**
 * File history of the cursor file, following renames, plus blame of a line
 * range on request (`git-quick-view-diff`).
 *
 * ↑/↓ move, PageUp/PageDown change page (loading more commits at the end),
 * Enter views the file at the highlighted commit, F3 compares it with its
 * parent, Esc closes. Blame never runs until the Blame button.
 */
import { batch, createSignal, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { query } from "../api";
import { coreCommands } from "../coreCommandGateway";
import type { GitBlameAnswer, GitFileHistoryPage, GitHistoryCommit } from "../generated/api";
import { VCS_POLL_MS } from "./vcsChanges";
import { formatDateTime } from "../dateTimeFormat";

/** Commits one window shows; the core answers at most 50. */
export const HISTORY_WINDOW = 50;

/** Lines one Blame press covers; the core allows up to 500. */
export const BLAME_WINDOW = 40;

const when = (seconds: number) => formatDateTime(new Date(seconds * 1000), { seconds: true });
const short = (oid: string) => oid.slice(0, 8);

/** What a screen reader says for a commit row. */
export function commitLabel(commit: GitHistoryCommit): string {
  const renamed = commit.parent_path !== commit.path ? `, renamed from ${commit.parent_path}` : "";
  return `${short(commit.oid)} ${commit.summary}, ${commit.author}, ${when(commit.time)}, ${commit.path}${renamed}`;
}

export function GitHistoryOverlay(props: { onClose: () => void; onViewer: () => void; onDiff: () => void }) {
  const [page, setPage] = createSignal<GitFileHistoryPage>("Pending");
  const [blame, setBlame] = createSignal<GitBlameAnswer>("Idle");
  const [highlight, setHighlight] = createSignal(0);
  /** The page asked for, and the page whose commits are on screen. */
  const [offset, setOffset] = createSignal(0);
  const [painted, setPainted] = createSignal(0);
  const [loading, setLoading] = createSignal(false);
  const [start, setStart] = createSignal(1);
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  let dialog: HTMLDialogElement | undefined;
  let alive = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Only the newest poll paints; a late answer for another page is dropped. */
  let latest = 0;

  const ready = () => {
    const current = page();
    return typeof current === "object" && "Ready" in current ? current.Ready : undefined;
  };
  const unavailable = () => {
    const current = page();
    return typeof current === "object" && "Unavailable" in current ? current.Unavailable : undefined;
  };
  const blamed = () => {
    const current = blame();
    return typeof current === "object" && "Ready" in current ? current.Ready : undefined;
  };
  const blameFailure = () => {
    const current = blame();
    return typeof current === "object" && "Unavailable" in current ? current.Unavailable : undefined;
  };
  const commits = () => ready()?.commits ?? [];
  const active = () => Math.max(0, Math.min(highlight(), commits().length - 1));

  /** Read both answers; keep polling while either is still loading. */
  async function poll() {
    clearTimeout(timer);
    const request = ++latest;
    const wanted = offset();
    try {
      const [history, lines] = await Promise.all([
        query({ GitFileHistory: { offset: wanted, limit: HISTORY_WINDOW } }),
        query("GitBlame"),
      ]);
      if (!alive || request !== latest) return;
      const next = typeof history === "object" && "GitFileHistory" in history ? history.GitFileHistory : undefined;
      const answer = typeof next === "object" && "Ready" in next ? next.Ready : undefined;
      // A page past the loaded commits: keep the current page painted while
      // more load, and stay on it if loading more found nothing or failed.
      const beyond = answer !== undefined && wanted > 0 && answer.commits.length === 0;
      batch(() => {
        setLoading(answer?.loading ?? false);
        if (next !== undefined && !beyond) {
          setPage(next);
          setPainted(wanted);
        } else if (beyond && !answer.loading) {
          setOffset(painted());
          if (answer.error) setError(answer.error);
        }
        if (typeof lines === "object" && "GitBlame" in lines) setBlame(lines.GitBlame);
      });
      if (page() === "Pending" || loading() || blame() === "Pending") {
        timer = setTimeout(() => void poll(), VCS_POLL_MS);
      }
    } catch (failure) {
      if (alive && request === latest) setError(String(failure));
    }
  }

  async function run(command: Parameters<typeof coreCommands.dispatch>[0], after?: () => void) {
    if (busy()) return;
    setBusy(true);
    setError("");
    try {
      await coreCommands.dispatch(command);
      after?.();
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
      if (alive) void poll();
    }
  }

  function openCommit(kind: "view" | "diff") {
    const current = ready();
    if (!current || commits().length === 0) return;
    const at = { generation: current.generation, index: painted() + active() };
    void run(kind === "view" ? { ViewGitHistoryCommit: at } : { DiffGitHistoryCommit: at }, () => {
      if (kind === "view") props.onViewer();
      else props.onDiff();
      dialog?.close();
    });
  }

  function requestBlame(first: number) {
    const from = Math.max(1, first);
    setStart(from);
    void run({ BlameGitFile: { path: null, start: from, end: from + BLAME_WINDOW - 1 } });
  }

  const canPrevious = () => painted() > 0 && !busy() && !loading();
  const canNext = () => {
    const current = ready();
    return !!current && !busy() && !loading() &&
      (painted() + HISTORY_WINDOW < current.total || current.has_more);
  };
  function turn(forward: boolean) {
    const current = ready();
    if (!current || !(forward ? canNext() : canPrevious())) return;
    const next = painted() + (forward ? HISTORY_WINDOW : -HISTORY_WINDOW);
    batch(() => { setOffset(next); setHighlight(0); });
    if (forward && next >= current.total) void run("LoadMoreGitFileHistory");
    else void poll();
  }

  function move(index: number) {
    setHighlight(Math.max(0, Math.min(index, commits().length - 1)));
    document.getElementById(`git-history-row-${active()}`)?.scrollIntoView({ block: "nearest" });
  }

  function onKeyDown(event: KeyboardEvent) {
    if (event.target instanceof HTMLButtonElement || event.target instanceof HTMLInputElement) return;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const step: Record<string, () => void> = {
      ArrowDown: () => move(active() + 1),
      ArrowUp: () => move(active() - 1),
      Home: () => move(0),
      End: () => move(commits().length - 1),
      PageDown: () => turn(true),
      PageUp: () => turn(false),
      Enter: () => openCommit("view"),
      F3: () => openCommit("diff"),
    };
    const handler = step[event.key];
    if (!handler) return;
    event.preventDefault();
    event.stopPropagation();
    handler();
  }

  onMount(() => {
    dialog?.showModal();
    dialog?.focus();
    // `git.file_history` already asked the core for the first page.
    void poll();
  });
  onCleanup(() => {
    alive = false;
    clearTimeout(timer);
    // Blame runs only while someone looks at it.
    void coreCommands.dispatch("CancelGitBlame").catch(() => {});
  });

  return (
    <dialog ref={dialog} class="shell-overlay git-changes git-history" data-testid="git-history" tabIndex={-1}
      aria-label="File History" onClose={props.onClose} onKeyDown={onKeyDown}>
      <header class="shell-overlay__header git-changes__header">
        <div class="git-changes__title-row">
          <h2 class="shell-overlay__title">File History</h2>
          <Show when={ready()}>{result =>
            <span class="git-changes__branch" data-testid="git-history-file">{result().file}</span>
          }</Show>
        </div>
        <p class="shell-overlay__hint">Commits that changed this file, following renames.</p>
      </header>

      <div class="shell-overlay__body git-changes__body">
        <Switch>
          <Match when={page() === "Pending"}>
            <p class="git-changes__state-title" role="status">Reading the history…</p>
          </Match>
          <Match when={page() === "Disabled"}>
            <p class="git-changes__state-title" data-testid="git-history-disabled">
              Git integration is off. Turn it on in Settings → Version control.
            </p>
          </Match>
          <Match when={page() === "Closed"}>
            <p class="git-changes__state-title">No file history is open.</p>
          </Match>
          <Match when={unavailable()}>{message =>
            <p class="git-changes__notice-text" role="alert" data-testid="git-history-unavailable">
              <strong>History is unavailable.</strong> {message()}
            </p>
          }</Match>
          <Match when={ready()}>{result => <>
            <Show when={result().commits.length > 0} fallback={<p class="git-changes__state-title">No commits changed this file.</p>}>
              <div class="git-changes__scroll">
                <ul class="shell-overlay__list git-changes__list" data-testid="git-history-list" role="listbox" tabIndex={0}
                  aria-label="Commits" aria-activedescendant={`git-history-row-${active()}`}>
                  <For each={result().commits}>{(commit, index) =>
                    <li id={`git-history-row-${index()}`} class="shell-overlay__row git-changes__row"
                      classList={{ "shell-overlay__row--active": index() === active() }}
                      role="option" aria-selected={index() === active()} aria-label={commitLabel(commit)}
                      data-testid={`git-history-row-${index()}`}
                      onClick={() => setHighlight(index())} onDblClick={() => { setHighlight(index()); openCommit("view"); }}>
                      <code class="git-changes__marker">{short(commit.oid)}</code>
                      <span class="git-changes__path">
                        <span class="git-changes__name">{commit.summary}</span>
                        <span class="git-changes__folder">{commit.author} · {when(commit.time)}</span>
                        <Show when={commit.parent_path !== commit.path}>
                          <span class="git-changes__renamed">{commit.path} ← {commit.parent_path}</span>
                        </Show>
                      </span>
                    </li>
                  }</For>
                </ul>
              </div>
            </Show>
            <Show when={result().error}>{failure =>
              <p class="git-changes__notice-text" role="alert">{failure()}</p>
            }</Show>
            <div class="git-changes__pager">
              <button type="button" class="shell-overlay__btn" data-testid="git-history-previous"
                disabled={!canPrevious()} onClick={() => turn(false)}>Previous</button>
              <span class="git-changes__range" data-testid="git-history-range">
                {result().commits.length === 0 ? 0 : painted() + 1}–{painted() + result().commits.length} of {result().total}{result().has_more ? "+" : ""}
              </span>
              <button type="button" class="shell-overlay__btn" data-testid="git-history-next"
                disabled={!canNext()} onClick={() => turn(true)}>{loading() ? "Loading…" : "Next"}</button>
            </div>
          </>}</Match>
        </Switch>

        <Show when={ready()}>
        <section class="git-history__blame" aria-label="Blame">
          <div class="git-changes__buttons">
            <label>From line <input type="number" min="1" value={start()} data-testid="git-blame-start"
              onChange={(event) => setStart(Math.max(1, Number(event.currentTarget.value) || 1))} /></label>
            <button type="button" class="shell-overlay__btn" data-testid="git-blame-run" disabled={busy() || blame() === "Pending"}
              onClick={() => requestBlame(start())}>Blame {BLAME_WINDOW} lines</button>
            <Show when={blamed()}>
              <button type="button" class="shell-overlay__btn" disabled={busy()}
                onClick={() => requestBlame(start() + BLAME_WINDOW)}>Next lines</button>
            </Show>
            <Show when={blame() === "Pending"}>
              <button type="button" class="shell-overlay__btn" data-testid="git-blame-cancel"
                onClick={() => void run("CancelGitBlame")}>Stop</button>
            </Show>
          </div>
          <Show when={blameFailure()}>{failure => <p class="git-changes__notice-text" role="alert">{failure()}</p>}</Show>
          <Show when={blamed()}>{result =>
            <table class="comparison-diff" data-testid="git-blame-lines">
              <thead><tr><th scope="col">Line</th><th scope="col">Commit</th><th scope="col">Author</th><th scope="col">Date</th><th scope="col">Summary</th></tr></thead>
              <tbody><For each={result().lines}>{line =>
                <tr><td>{line.line}</td><td><code>{/^0+$/.test(line.oid) ? "Not committed" : short(line.oid)}</code></td>
                  <td>{line.author}</td><td>{when(line.time)}</td><td>{line.summary}</td></tr>
              }</For></tbody>
            </table>
          }</Show>
        </section>
        </Show>
        <Show when={error()}>{message => <p class="git-changes__notice-text" role="alert">{message()}</p>}</Show>
      </div>

      <footer class="shell-overlay__actions git-changes__actions">
        <div class="git-changes__hints" aria-hidden="true">
          <span class="git-changes__hint"><kbd class="git-changes__kbd">↵</kbd><span>View at commit</span></span>
          <span class="git-changes__hint"><kbd class="git-changes__kbd">F3</kbd><span>Compare with parent</span></span>
          <span class="git-changes__hint"><kbd class="git-changes__kbd">Esc</kbd><span>Close</span></span>
        </div>
        <button type="button" class="shell-overlay__btn shell-overlay__btn--primary" onClick={() => dialog?.close()}>Close</button>
      </footer>
    </dialog>
  );
}
