import { batch, createSignal, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { query } from "../api";
import { coreCommands } from "../coreCommandGateway";
import type { SvnChangeRow, SvnChangesPage, SvnServerCheckState } from "../generated/api";
import { displayPath } from "../nativePath";
import { Glyph } from "./Glyph";
import {
  formatRevisionRange,
  sameSvnPage,
  splitChangePath,
  svnMarkerTone,
  VCS_PAGE_SIZE,
  VCS_POLL_MS,
} from "./vcsChanges";
import { formatDateTime } from "../dateTimeFormat";

const STATUS: Record<string, readonly [string, string]> = {
  none: [" ", "No change"],
  normal: [" ", "No change"],
  modified: ["M", "Modified"],
  added: ["A", "Added"],
  deleted: ["D", "Scheduled for deletion"],
  replaced: ["R", "Replaced"],
  conflicted: ["C", "Conflicted"],
  missing: ["!", "Missing"],
  incomplete: ["!", "Incomplete"],
  unversioned: ["?", "Unversioned"],
  obstructed: ["~", "Obstructed"],
  external: ["X", "External"],
  ignored: ["I", "Ignored"],
};

function status(state: string): readonly [string, string] {
  return STATUS[state] ?? [state, state];
}

interface RowDetail {
  text: string;
  tone: "neutral" | "attention" | "external";
}

function rowDetails(row: SvnChangeRow, checked: boolean): RowDetail[] {
  const details: RowDetail[] = [];
  if (row.external && row.content !== "external") details.push({ text: "X External", tone: "external" });
  if (row.switched) details.push({ text: "Switched", tone: "external" });
  if (row.local_lock) details.push({ text: "K Local lock", tone: "neutral" });
  if (checked && row.out_of_date) details.push({ text: "* Out of date", tone: "attention" });
  if (checked && row.server_lock_owner) details.push({ text: `Lock owner: ${row.server_lock_owner}`, tone: "attention" });
  if (row.external_root) details.push({ text: `External root: ${displayPath(row.external_root)}`, tone: "neutral" });
  return details;
}

type ServerStatusTone = "idle" | "running" | "ok" | "error";

function serverStatusInfo(state: SvnServerCheckState): { text: string; tone: ServerStatusTone } {
  if (state === "NotRun") return { text: "Server: not checked", tone: "idle" };
  if (state === "Running") return { text: "Checking server…", tone: "running" };
  if ("Done" in state) {
    return { text: `Server checked at ${formatDateTime(new Date(state.Done.checked_at * 1000), { seconds: true })}`, tone: "ok" };
  }
  if ("AuthenticationFailed" in state) {
    return { text: `Server authentication failed. ${state.AuthenticationFailed}`, tone: "error" };
  }
  const failure = "MissingExecutable" in state ? state.MissingExecutable : state.Failed;
  return { text: `Server check failed. ${failure}`, tone: "error" };
}

export function SvnChangesOverlay(props: { onClose: () => void; onJump: () => void }) {
  const [displayed, setDisplayed] = createSignal<{ offset: number; page: SvnChangesPage }>({
    offset: 0, page: "Pending",
  });
  const offset = () => displayed().offset;
  const page = () => displayed().page;
  const [fetchingPage, setFetchingPage] = createSignal(false);
  const [polling, setPolling] = createSignal(false);
  const [scanPending, setScanPending] = createSignal(false);
  const [error, setError] = createSignal("");
  const [action, setAction] = createSignal<"refresh" | "check" | "jump">();
  const [highlight, setHighlight] = createSignal(0);
  const busy = () => action() !== undefined;
  let dialog: HTMLDialogElement | undefined;
  let revision = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function load(start: number, version: number, isPoll: boolean) {
    if (!isPoll) setFetchingPage(true);
    try {
      const result = await query({ SvnChanges: { offset: start, limit: VCS_PAGE_SIZE } });
      if (version !== revision || typeof result !== "object" || !("SvnChanges" in result)) return;
      const current = result.SvnChanges;
      const readyPage = typeof current === "object" && "Ready" in current ? current.Ready : undefined;
      if (readyPage && !readyPage.refreshing && start >= readyPage.total) {
        const lastOffset = Math.floor(Math.max(0, readyPage.total - 1) / VCS_PAGE_SIZE) * VCS_PAGE_SIZE;
        if (lastOffset !== start) {
          showPage(lastOffset);
          return;
        }
      }
      const keepPolling = current === "Pending" || !!readyPage?.refreshing;
      batch(() => {
        setError("");
        setScanPending(current === "Pending");
        setPolling(keepPolling);
        if (current !== "Pending") {
          const moved = start !== offset();
          if (moved) setHighlight(0);
          if (moved || !sameSvnPage(page(), current)) {
            setDisplayed({ offset: start, page: current });
          }
        }
        if (!isPoll) setFetchingPage(false);
      });
      if (keepPolling) {
        timer = setTimeout(() => void load(start, version, true), VCS_POLL_MS);
      }
    } catch (failure) {
      if (version === revision) {
        batch(() => {
          setError(String(failure));
          setPolling(false);
          setScanPending(false);
          if (!isPoll) setFetchingPage(false);
        });
      }
    } finally {
      if (version === revision && !isPoll) setFetchingPage(false);
    }
  }

  function showPage(start: number) {
    clearTimeout(timer);
    batch(() => {
      setError("");
      setPolling(false);
      setFetchingPage(true);
    });
    void load(start, ++revision, false);
  }

  async function rescan(kind: "refresh" | "check") {
    clearTimeout(timer);
    batch(() => {
      setAction(kind);
      setError("");
      setPolling(false);
    });
    const version = ++revision;
    try {
      await coreCommands.dispatch(kind === "refresh" ? "RefreshSvnChanges" : "CheckSvnServer");
      if (version === revision) await load(offset(), version, false);
    } catch (failure) {
      if (version === revision) {
        batch(() => {
          setError(String(failure));
          setPolling(false);
        });
      }
    } finally {
      setAction(undefined);
    }
  }

  async function jump(generation: number, index: number) {
    setAction("jump");
    try {
      await coreCommands.dispatch({ JumpSvnChange: { generation, index } });
      props.onJump();
      dialog?.close();
    } catch (failure) {
      setError(String(failure));
    } finally {
      setAction(undefined);
    }
  }

  const ready = () => {
    const current = page();
    return typeof current === "object" && "Ready" in current ? current.Ready : undefined;
  };
  const unavailable = () => {
    const current = page();
    return typeof current === "object" && "Unavailable" in current ? current.Unavailable : undefined;
  };
  const checking = () => action() === "check" || (polling() && ready()?.server_check === "Running");
  const refreshing = () =>
    action() === "refresh" || (polling() && (scanPending() || (!!ready()?.refreshing && !checking())));
  const scanning = () => refreshing() || checking() || (page() === "Pending" && !error());
  const rows = () => ready()?.rows ?? [];
  const active = () => Math.max(0, Math.min(highlight(), rows().length - 1));
  const total = () => ready()?.total ?? 0;
  const totalPages = () => Math.max(1, Math.ceil(total() / VCS_PAGE_SIZE));
  const currentPage = () => Math.floor(offset() / VCS_PAGE_SIZE) + 1;
  const canPrevious = () => offset() > 0 && !busy() && !fetchingPage();
  const canNext = () => !!ready() && offset() + VCS_PAGE_SIZE < total() && !busy() && !fetchingPage();
  const canRefresh = () => !busy() && !fetchingPage() && !polling();
  const canCheckServer = () => !!ready() && !busy() && !fetchingPage() && !polling() && !refreshing() && !checking();

  function blocked(row: SvnChangeRow): string | undefined {
    const current = ready();
    if (!row.can_jump) return "This path cannot be opened.";
    if (!current || busy() || fetchingPage() || scanPending() || error() || current.refreshing
      || current.error || current.generation === 0) return "Wait for a successful scan.";
    return undefined;
  }

  function open(index: number) {
    const row = rows()[index];
    const current = ready();
    if (!row || !current || blocked(row)) return;
    void jump(current.generation, offset() + index);
  }

  function move(index: number) {
    setHighlight(Math.max(0, Math.min(index, rows().length - 1)));
    document.getElementById(`svn-change-row-${active()}`)?.scrollIntoView({ block: "nearest" });
  }

  function onKeyDown(event: KeyboardEvent) {
    if (event.target instanceof HTMLButtonElement && (event.key === "Enter" || event.key === " ")) return;
    const step: Record<string, () => void> = {
      ArrowDown: () => move(active() + 1),
      ArrowUp: () => move(active() - 1),
      Home: () => move(0),
      End: () => move(rows().length - 1),
      PageDown: () => { if (canNext()) showPage(offset() + VCS_PAGE_SIZE); },
      PageUp: () => { if (canPrevious()) showPage(offset() - VCS_PAGE_SIZE); },
      Enter: () => open(active()),
    };
    const handler = event.ctrlKey && event.key.toLowerCase() === "r"
      ? () => { if (canRefresh()) void rescan("refresh"); }
      : event.ctrlKey || event.altKey ? undefined : step[event.key];
    if (!handler) return;
    event.preventDefault();
    event.stopPropagation();
    handler();
  }

  function focusList(list: HTMLUListElement) {
    queueMicrotask(() => {
      const focused = document.activeElement;
      if (list.isConnected && (focused == null || focused === document.body || focused === dialog)) list.focus();
    });
  }

  onMount(() => {
    dialog?.showModal();
    dialog?.focus();
    showPage(0);
  });
  onCleanup(() => {
    ++revision;
    clearTimeout(timer);
  });

  return (
    <dialog
      ref={dialog}
      class="shell-overlay git-changes svn-changes"
      data-testid="svn-changes"
      tabIndex={-1}
      aria-label="SVN Changes"
      onClose={props.onClose}
      onKeyDown={onKeyDown}
    >
      <header class="shell-overlay__header git-changes__header">
        <div class="git-changes__title-row">
          <div class="git-changes__title-group">
            <h2 class="shell-overlay__title">SVN Changes</h2>
            <Show when={ready()}>
              {result => (
                <>
                  <span class="git-changes__branch" title="Working copy revision">
                    {formatRevisionRange(result().revision_range)}
                  </span>
                  <span class="git-changes__count-pill" classList={{ "git-changes__count-pill--clean": result().total === 0 }}>
                    {result().total === 0
                      ? "Clean"
                      : `${result().total.toLocaleString()} ${result().total === 1 ? "change" : "changes"}`}
                  </span>
                </>
              )}
            </Show>
          </div>
          <button
            type="button"
            class="git-changes__close-icon-btn"
            aria-label="Close SVN Changes"
            title="Close (Esc)"
            onClick={() => dialog?.close()}
          >
            <Glyph name="close" class="git-changes__close-icon" />
          </button>
        </div>
        <p class="shell-overlay__hint git-changes__subtitle">
          Whole working copy, including files outside the active folder.
        </p>
      </header>

      <div class="git-changes__progress-track" classList={{ "git-changes__progress-track--active": scanning() || fetchingPage() }} aria-hidden="true">
        <div class="git-changes__progress-bar" />
      </div>

      <div class="shell-overlay__body git-changes__body">
        <Switch>
          <Match when={page() === "Pending"}>
            <div class="git-changes__state" role="status">
              <span class="action-spinner git-changes__state-spinner" aria-hidden="true" />
              <p class="git-changes__state-title">Scanning the working copy…</p>
              <p class="git-changes__state-detail">Reading local SVN status without contacting the server.</p>
            </div>
          </Match>
          <Match when={page() === "Disabled"}>
            <div class="git-changes__state" data-testid="svn-changes-disabled">
              <Glyph name="provNetwork" class="git-changes__state-icon" />
              <p class="git-changes__state-title">SVN integration is off</p>
              <p class="git-changes__state-detail">Turn it on in Settings → Version control.</p>
            </div>
          </Match>
          <Match when={page() === "Closed"}>
            <div class="git-changes__state">
              <Glyph name="provNetwork" class="git-changes__state-icon" />
              <p class="git-changes__state-title">No working copy open</p>
              <p class="git-changes__state-detail">Open SVN Changes from a folder inside an SVN working copy.</p>
            </div>
          </Match>
          <Match when={unavailable()}>{message =>
            <div class="git-changes__notice git-changes__notice--padded" data-testid="svn-changes-unavailable">
              <Glyph name="warning" class="git-changes__notice-icon" />
              <p class="git-changes__notice-text"><strong>SVN status is unavailable.</strong> {message()}</p>
            </div>
          }</Match>
          <Match when={ready()}>{result => {
            const server = () => serverStatusInfo(checking() ? "Running" : result().server_check);
            const rootDisplay = () => displayPath(result().working_copy_root);
            return <>
              <div class="svn-changes__meta-strip">
                <div class="svn-changes__meta-grid">
                  <div class="svn-changes__meta-item">
                    <span class="svn-changes__meta-label">Working copy</span>
                    <span class="svn-changes__meta-value" title={rootDisplay()}>{rootDisplay()}</span>
                  </div>
                  <div class="svn-changes__meta-item">
                    <span class="svn-changes__meta-label">Repository</span>
                    <span class="svn-changes__meta-value" title={result().repository_url}>{result().repository_url}</span>
                  </div>
                </div>
                <div class="svn-changes__server-row">
                  <span
                    class={`svn-changes__server-pill svn-changes__server-pill--${server().tone}`}
                    role={checking() ? "status" : undefined}
                  >
                    <Show when={server().tone === "running"} fallback={
                      <span class="svn-changes__server-dot" aria-hidden="true" />
                    }>
                      <span class="action-spinner svn-changes__server-spinner" aria-hidden="true" />
                    </Show>
                    <span>{server().text}</span>
                  </span>
                  <Show when={result().previous_server_check_at != null}>
                    <span class="svn-changes__prev-check">
                      Last successful server check: {formatDateTime(new Date((result().previous_server_check_at ?? 0) * 1000), { seconds: true })}
                    </span>
                  </Show>
                </div>
              </div>

              <Show when={result().partial || refreshing() || (fetchingPage() && !refreshing() && !checking()) || (!error() && !refreshing() && result().error)}>
                <div class="git-changes__banners">
                  <Show when={result().partial}>
                    <div class="git-changes__notice git-changes__notice--warn">
                      <Glyph name="warning" class="git-changes__notice-icon git-changes__notice-icon--warn" />
                      <p class="git-changes__notice-text"><strong>Partial coverage.</strong> Some paths could not be checked.</p>
                    </div>
                  </Show>
                  <Show when={refreshing()}>
                    <p class="git-changes__status" role="status">
                      <Glyph name="arrowClockwise" class="git-changes__status-icon git-changes__spin" />
                      Refreshing. Showing the previous scan.
                    </p>
                  </Show>
                  <Show when={fetchingPage() && !refreshing() && !checking()}>
                    <p class="git-changes__status" role="status">
                      <span class="action-spinner git-changes__status-spinner" aria-hidden="true" />
                      Loading changes…
                    </p>
                  </Show>
                  <Show when={!error() && !refreshing() && result().error}>{failure =>
                    <div class="git-changes__notice" role="alert">
                      <Glyph name="warning" class="git-changes__notice-icon" />
                      <p class="git-changes__notice-text">
                        <strong>Refresh failed.</strong> Showing the previous scan. {failure()}
                      </p>
                    </div>
                  }</Show>
                </div>
              </Show>

              <Show when={result().total === 0}>
                <div class="git-changes__state git-changes__state--clean">
                  <Glyph name="checkCircle" class="git-changes__clean-icon" />
                  <p class="git-changes__state-title" data-testid="svn-changes-clean">
                    {refreshing() || fetchingPage() || result().error || error()
                      ? "The previous scan found no changes." : "Working copy is clean."}
                  </p>
                </div>
              </Show>

              <Show when={result().rows.length > 0}>
                <div class="git-changes__columns" aria-hidden="true">
                  <span>Content</span><span>Properties</span><span>File</span>
                </div>
                <div class="git-changes__scroll">
                  <ul
                    ref={focusList}
                    class="shell-overlay__list git-changes__list"
                    data-testid="svn-changes-list"
                    role="listbox"
                    tabIndex={0}
                    aria-label="Changed paths"
                    aria-activedescendant={`svn-change-row-${active()}`}
                  >
                    <For each={result().rows}>{(row, index) => {
                      const path = splitChangePath(row.path);
                      const columns = [["Content", status(row.content)], ["Properties", status(row.properties)]] as const;
                      const details = () => rowDetails(row, !refreshing());
                      const isBlocked = () => blocked(row);
                      const label = () => `${row.path}. ${[
                        ...columns.map(([side, [, word]]) => `${side}: ${word}`),
                        ...(row.tree_conflicted ? ["Tree conflict"] : []),
                        ...details().map(d => d.text),
                      ].join(", ")}`;
                      return (
                        <li
                          id={`svn-change-row-${index()}`}
                          data-testid={`svn-change-row-${index()}`}
                          class="shell-overlay__row git-changes__row"
                          classList={{ "shell-overlay__row--active": index() === active() }}
                          role="option"
                          aria-selected={index() === active()}
                          aria-disabled={isBlocked() ? "true" : undefined}
                          aria-label={label()}
                          title={isBlocked() ?? "Open in its pane"}
                          onClick={() => { setHighlight(index()); open(index()); }}
                        >
                          <For each={columns}>{([side, [marker, word]]) => {
                            const tone = svnMarkerTone(marker);
                            return (
                              <span
                                class={`git-changes__marker git-changes__marker--${tone}`}
                                title={`${side}: ${word}`}
                              >{marker}</span>
                            );
                          }}</For>
                          <span class="git-changes__path">
                            <span class="git-changes__name">{path.name}</span>
                            <Show when={path.folder}>
                              <span class="git-changes__folder">{path.folder}</span>
                            </Show>
                          </span>
                          <span class="git-changes__row-end">
                            <Show when={row.tree_conflicted}>
                              <span class="git-changes__conflict">Tree conflict</span>
                            </Show>
                            <Show when={index() === active() && !isBlocked()}>
                              <kbd class="git-changes__row-enter" aria-hidden="true">↵</kbd>
                            </Show>
                          </span>
                          <Show when={details().length > 0}>
                            <span class="svn-changes__details">
                              <For each={details()}>{detail =>
                                <span class={`svn-changes__chip svn-changes__chip--${detail.tone}`}>{detail.text}</span>
                              }</For>
                            </span>
                          </Show>
                        </li>
                      );
                    }}</For>
                  </ul>
                </div>
              </Show>
            </>;
          }}</Match>
        </Switch>
        <Show when={error()}>{message =>
          <div class="git-changes__banners">
            <div class="git-changes__notice" role="alert">
              <Glyph name="warning" class="git-changes__notice-icon" />
              <p class="git-changes__notice-text">{message()}{ready() ? " Showing the previous page." : ""}</p>
            </div>
          </div>
        }</Show>
      </div>

      <footer class="shell-overlay__actions git-changes__actions">
        <div class="git-changes__footer-left">
          <Show when={ready() && total() > 0}>
            <div class="git-changes__pager">
              <Show when={totalPages() > 2}>
                <button
                  type="button"
                  class="shell-overlay__btn git-changes__page-edge"
                  aria-label="First page"
                  title="First page"
                  disabled={!canPrevious()}
                  onClick={() => showPage(0)}
                >«</button>
              </Show>
              <button
                type="button"
                class="shell-overlay__btn"
                aria-label="Previous page"
                title="Previous page (PageUp)"
                data-testid="svn-changes-previous"
                disabled={!canPrevious()}
                onClick={() => showPage(offset() - VCS_PAGE_SIZE)}
              >Previous</button>
              <span class="git-changes__range-group">
                <span class="git-changes__range" data-testid="svn-changes-range">
                  {offset() + 1}–{Math.min(offset() + rows().length, total())} of {total()}
                </span>
                <Show when={totalPages() > 1}>
                  <span class="git-changes__page-num">({currentPage()}/{totalPages()})</span>
                </Show>
              </span>
              <button
                type="button"
                class="shell-overlay__btn"
                aria-label="Next page"
                title="Next page (PageDown)"
                data-testid="svn-changes-next"
                disabled={!canNext()}
                onClick={() => showPage(offset() + VCS_PAGE_SIZE)}
              >Next</button>
              <Show when={totalPages() > 2}>
                <button
                  type="button"
                  class="shell-overlay__btn git-changes__page-edge"
                  aria-label="Last page"
                  title="Last page"
                  disabled={!canNext()}
                  onClick={() => showPage((totalPages() - 1) * VCS_PAGE_SIZE)}
                >»</button>
              </Show>
            </div>
          </Show>
          <div class="git-changes__hints" aria-hidden="true">
            <span class="git-changes__hint"><kbd class="git-changes__kbd">↑↓</kbd><span>Move</span></span>
            <span class="git-changes__hint"><kbd class="git-changes__kbd">↵</kbd><span>Open</span></span>
            <span class="git-changes__hint"><kbd class="git-changes__kbd">Ctrl+R</kbd><span>Refresh</span></span>
            <span class="git-changes__hint"><kbd class="git-changes__kbd">Esc</kbd><span>Close</span></span>
          </div>
        </div>
        <div class="git-changes__buttons">
          <button
            type="button"
            class="shell-overlay__btn git-changes__action-btn"
            title="Refresh (Ctrl+R)"
            data-testid="svn-changes-refresh"
            disabled={!canRefresh()}
            onClick={() => void rescan("refresh")}
          >
            <Glyph name="arrowClockwise" class={`git-changes__btn-icon${refreshing() || (page() === "Pending" && !error()) ? " git-changes__spin" : ""}`} />Refresh</button>
          <button
            type="button"
            class="shell-overlay__btn git-changes__action-btn"
            data-testid="svn-changes-check"
            disabled={!canCheckServer()}
            onClick={() => void rescan("check")}
          >
            <Show
              when={checking()}
              fallback={<Glyph name="provNetwork" class="git-changes__btn-icon" />}
            >
              <span class="action-spinner git-changes__btn-spinner" aria-hidden="true" />
            </Show>Check server</button>
          <button
            type="button"
            class="shell-overlay__btn shell-overlay__btn--primary"
            data-testid="svn-changes-close"
            onClick={() => dialog?.close()}
          >Close</button>
        </div>
      </footer>
    </dialog>
  );
}
