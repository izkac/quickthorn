import {
  createEffect,
  createSignal,
  For,
  Index,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { pickFolder, query } from "../api";
import type { StorageReport, StorageRequest } from "../generated/api";
import { formatBytes } from "../panel/format";
import { formatTime } from "../dateTimeFormat";

const pageSize = 12;
const btn = "shell-overlay__btn";
const primary = btn + " shell-overlay__btn--primary";

export function DeveloperStorage(props: {
  targetSetting?: { id: string; seq: number };
}) {
  const [status, setStatus] = createSignal<StorageReport>();
  const [result, setResult] = createSignal<StorageReport>();

  const [size, setSize] = createSignal("15G");
  const [automatic, setAutomatic] = createSignal(false);
  const [manual, setManual] = createSignal(false);
  const [pending, setPending] = createSignal<StorageRequest>();
  const [error, setError] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [cleaning, setCleaning] = createSignal(false);
  const [checkpoint, setCheckpoint] = createSignal("");
  const [offset, setOffset] = createSignal(0);
  const [editing, setEditing] = createSignal(false);
  let generation = 0;

  async function ask(request: StorageRequest, background = false) {
    if (background && (busy() || pending())) return;
    const run = ++generation;
    if (!background) {
      setBusy(true);
      setError("");
      setCleaning(request.action === "clean" && !!request.yes);
      setCheckpoint("");
    }
    try {
      const reply = await query({ DeveloperStorage: { request } });
      if (run !== generation) return;
      if (
        !reply ||
        typeof reply !== "object" ||
        !("DeveloperStorage" in reply)
      ) {
        throw Error("Storage status is unavailable.");
      }
      const report = reply.DeveloperStorage;
      if (request.action === "status") {
        setStatus(report);
        if (!report.enabled && !editing() && !pending()) edit(report, "setup");
      } else {
        setResult(report);
        setOffset(request.offset ?? 0);
        if (request.dryRun) {
          setPending({
            ...request,
            plan: report.plan,
            dryRun: false,
            yes: true,
          });
          queueMicrotask(() =>
            section.querySelector<HTMLElement>("[data-confirm]")?.focus(),
          );
        } else if (request.action !== "scan") {
          setPending(undefined);
          setStatus(report);
          setEditing(false);
          if (!report.enabled) edit(report, "setup");
          else {
            restoreFocus();
            queueMicrotask(() => void ask({ action: "status" }, true));
          }
        }
      }
    } catch (e) {
      if (run === generation && !background)
        setError(e instanceof Error ? e.message : String(e));
    } finally {
      if (run === generation) {
        setBusy(false);
        setCleaning(false);
      }
    }
  }

  onMount(() => {
    void ask({ action: "status" });
    const timer = setInterval(
      () => void ask({ action: "status" }, true),
      30000,
    );
    const progress = setInterval(async () => {
      if (!cleaning()) return;
      const current = generation;
      try {
        const reply = await query({
          DeveloperStorage: { request: { action: "status" } },
        });
        if (
          current === generation &&
          cleaning() &&
          "DeveloperStorage" in reply
        ) {
          const current = reply.DeveloperStorage.progress;
          setCheckpoint(
            current ? `${current.removed} files removed · ${current.path}` : "",
          );
        }
      } catch {
        /* The active request supplies its own result. */
      }
    }, 2000);
    onCleanup(() => {
      ++generation;
      clearInterval(timer);
      clearInterval(progress);
    });
  });

  async function stopCleanup() {
    try {
      await query({
        DeveloperStorage: { request: { action: "cancel", yes: true } },
      });
      setCheckpoint(
        "Stopping at the next batch. Removed files cannot be restored.",
      );
    } catch (e) {
      setError(String(e));
    }
  }

  function scan(start: number) {
    void ask({ action: "scan", offset: start, limit: pageSize });
  }
  function page(start: number) {
    if (pending()?.action === "clean") {
      void ask({
        action: "clean",
        dryRun: true,
        offset: start,
        limit: pageSize,
      });
    } else scan(start);
  }
  type Tool = NonNullable<StorageReport["tools"]>[number] & {
    id: string;
    name: string;
  };
  const detected = (r?: StorageReport) =>
    (r?.tools ?? []).filter((t): t is Tool => !!t.id && !!t.name);
  const [tools, setTools] = createSignal<Tool[]>([]);
  const [excluded, setExcluded] = createSignal<string[]>([]);
  const [paths, setPaths] = createSignal<string[]>([]);
  const [original, setOriginal] = createSignal<string[]>([]);
  const [protectedPaths, setProtected] = createSignal<string[]>([]);
  const [home, setHome] = createSignal("");
  const [organize, setOrganize] = createSignal(false);
  const [routes, setRoutes] = createSignal<string[]>([]);
  const [restore, setRestore] = createSignal<string[]>([]);
  const [activity, setActivity] = createSignal(false);
  const [editor, setEditor] = createSignal("setup");
  let invoker = "";
  let section!: HTMLElement;
  const selected = (t: Tool) => !excluded().includes(t.id);
  const installed = () => tools().filter((t) => t.installed);
  const selectedCount = () => installed().filter(selected).length;
  const names = (r: StorageReport) =>
    detected(r)
      .filter((t) => t.selected && t.installed)
      .map((t) => t.name);
  const summary = (r: StorageReport) => {
    const list = names(r);
    return list.length
      ? list.slice(0, 4).join(", ") +
          (list.length > 4 ? " +" + (list.length - 4) + " more" : "")
      : "No tools selected";
  };
  function toggle(values: string[], value: string, on: boolean) {
    return on
      ? [...new Set([...values, value])]
      : values.filter((v) => v !== value);
  }
  function review() {
    const watch = paths()
      .map((s) => s.trim())
      .filter(Boolean);
    const forget = original().filter((p) => !watch.includes(p));
    const r = status();
    const keep = r?.preferences?.routes ?? [];
    const changedHome = organize() && home() !== r?.preferences?.home;
    const changedRoutes =
      organize() && routes().some((id) => !keep.includes(id));
    const requested = organize()
      ? routes().filter((id) => !excluded().includes(id))
      : [];
    const next = [...new Set([...keep, ...requested])].filter(
      (id) => !restore().includes(id),
    );
    const permissions = automatic()
      ? tools()
          .filter((t) => t.id === "cargo" && t.installed && selected(t))
          .map((t) => t.id)
      : [];
    void ask({
      action: "configure",
      watch,
      forget,
      keepFree: size(),
      automatic: automatic(),
      manual: manual(),
      excludedTools: excluded(),
      protectFolders: protectedPaths(),
      restore: restore(),
      ...(editor() === "setup" || editor() === "cleanup"
        ? { cleanupTools: permissions }
        : {}),
      ...(changedHome || changedRoutes || restore().length
        ? { routes: next, home: home() || undefined }
        : {}),
      dryRun: true,
    });
  }
  function back() {
    setPending(undefined);
    setResult(undefined);
    setError("");
    queueMicrotask(() =>
      section.querySelector<HTMLButtonElement>("[data-review]")?.focus(),
    );
  }
  function restoreFocus() {
    queueMicrotask(() =>
      Array.from(section.querySelectorAll<HTMLButtonElement>("button"))
        .find(
          (b) => (b.getAttribute("aria-label") ?? b.textContent) === invoker,
        )
        ?.focus(),
    );
  }
  function cancel() {
    back();
    setEditing(false);
    restoreFocus();
  }
  function edit(r: StorageReport, mode: string, index = -1, from = "") {
    invoker = from;
    setEditor(mode);
    const drive = r.drives[index];
    const reserve = drive?.reserve ?? 15 * 2 ** 30;
    setSize(
      mode === "add"
        ? ""
        : reserve % 2 ** 30 === 0
          ? reserve / 2 ** 30 + "G"
          : String(reserve),
    );
    setOriginal(drive?.folders ?? []);
    setPaths(
      drive?.folders ?? (mode === "add" || mode === "setup" ? [""] : []),
    );
    setAutomatic(r.automatic);
    setManual(!!r.enabled && !r.scheduledRequested);
    setTools(detected(r));
    setExcluded(r.preferences?.excludedTools ?? []);
    setProtected(r.preferences?.protectFolders ?? []);
    setHome(r.preferences?.home ?? r.suggestedHome ?? "");
    const existing = r.preferences?.routes ?? [];
    setOrganize(
      mode === "tools" && (existing.length > 0 || from === "Change folder"),
    );
    setRoutes(
      existing.length
        ? existing
        : detected(r)
            .filter((t) => t.canRoute && t.installed && !t.path)
            .map((t) => t.id),
    );
    setRestore([]);
    setEditing(true);
    setResult(undefined);
    setError("");
    if (from)
      queueMicrotask(() =>
        section
          .querySelector<HTMLElement>(
            ".storage-editor input, .storage-editor button",
          )
          ?.focus(),
      );
  }
  let focused: number | undefined;
  createEffect(() => {
    const target = props.targetSetting;
    const r = status();
    if (!target || !r || focused === target.seq || pending()) return;
    const mode =
      target.id === "managed.add-location"
        ? "add"
        : target.id.startsWith("profiles.") || target.id === "storage.tools"
          ? "tools"
          : target.id === "storage.cleanup"
            ? "cleanup"
            : undefined;
    if (!mode) return;
    focused = target.seq;
    if (r.enabled && !editing()) edit(r, mode);
    queueMicrotask(() => {
      const labels = {
        add: ".storage-folder",
        tools: '[aria-label="All detected tools"]',
        cleanup: "[data-cleanup]",
      };
      const controls = Array.from(
        section.querySelectorAll<HTMLInputElement>("[data-tool]"),
      );
      (
        controls.find((el) => "profiles." + el.dataset.tool === target.id) ??
        section.querySelector<HTMLElement>(labels[mode])
      )?.focus();
    });
  });
  async function refreshTools() {
    const watch = paths()
      .map((path) => path.trim())
      .filter(Boolean);
    if (!watch.length || editor() !== "setup") {
      await ask({ action: "status" });
      setTools(detected(status()));
      return;
    }
    const run = ++generation;
    setBusy(true);
    setError("");
    try {
      const reply = await query({
        DeveloperStorage: {
          request: {
            action: "configure",
            watch,
            keepFree: size(),
            manual: true,
            dryRun: true,
          },
        },
      });
      if (run === generation && "DeveloperStorage" in reply)
        setTools(detected(reply.DeveloperStorage));
    } catch (e) {
      if (run === generation) setError(String(e));
    } finally {
      if (run === generation) setBusy(false);
    }
  }
  async function pick(i: number) {
    try {
      const chosen = await pickFolder(
        i < 0 ? "Choose developer folder" : "Choose a folder to monitor",
      );
      if (!chosen) return;
      if (i < 0) setHome(chosen);
      else {
        setPaths(paths().map((p, n) => (n === i ? chosen : p)));
        if (editor() === "setup") await refreshTools();
      }
    } catch (e) {
      setError(String(e));
    }
  }
  function escape(e: KeyboardEvent) {
    if (e.key !== "Escape" || busy()) return;
    if (pending() || (editing() && status()?.enabled)) {
      e.stopPropagation();
      e.preventDefault();
      if (pending()?.action === "configure") back();
      else cancel();
    }
  }
  const bytes = formatBytes;
  return (
    <section
      ref={section}
      class="storage"
      aria-label="Developer Storage"
      aria-busy={busy()}
      onKeyDown={escape}
    >
      <Show when={status()}>
        {(s) => (
          <>
            <Show when={!pending() && s().health === "Old schedule remains"}>
              <button
                class={btn}
                onClick={() => void ask({ action: "disable", dryRun: true })}
              >
                Finish turning off
              </button>
            </Show>
            <Show when={!editing() && !pending()}>
              <div class="managed-summary-strip" role="status">
                <strong>{s().health}</strong>
                <Show when={s().lastCheck}>
                  {(t) => (
                    <span>
                      Space checked {formatTime(new Date(t() * 1000), { seconds: true })}
                    </span>
                  )}
                </Show>
                <Show
                  when={s().inProgress || s().inventory?.state === "scanning"}
                >
                  <span>Scanning folders</span>
                </Show>
                <Show when={s().inventory?.blocked?.length}>
                  <span>Some folders couldn't be checked</span>
                </Show>
              </div>

              <div class="ds-drives">
                <For each={s().drives}>
                  {(d, i) => {
                    const label =
                      d.folders.length +
                      " " +
                      (d.folders.length === 1 ? "folder" : "folders");
                    const name =
                      d.folders[0]?.match(/^[A-Za-z]:/)?.[0] ??
                      d.folders[0] ??
                      d.volume;
                    return (
                      <div class="ds-drive">
                        <strong class="storage-path">{name}</strong>
                        <span>
                          {d.free == null
                            ? "Unavailable"
                            : bytes(d.free) + " free"}
                        </span>
                        <span>Keep {bytes(d.reserve)} free</span>
                        <button
                          type="button"
                          class={btn}
                          aria-label={name + " · " + label}
                          onClick={() =>
                            edit(s(), "drive", i(), name + " · " + label)
                          }
                        >
                          {label}
                        </button>
                        <Show when={d.reserved}>
                          <span>{bytes(d.reserved ?? 0)} reserved</span>
                        </Show>
                        <Show when={d.free != null && d.shortfall}>
                          <strong class="storage-warn">
                            {bytes(d.shortfall ?? 0)} short
                          </strong>
                        </Show>
                      </div>
                    );
                  }}
                </For>
              </div>
              <div class="ds-row">
                <strong>Developer files</strong>
                <span class="storage-path">
                  {s().preferences?.home ?? "Keep in place"}
                </span>
                <button
                  class={btn}
                  onClick={() => edit(s(), "tools", -1, "Change folder")}
                >
                  Change folder
                </button>
              </div>
              <div class="ds-row">
                <strong>Tools</strong>
                <span
                  class="storage-path"
                  aria-label={names(s()).length + " selected"}
                >
                  {summary(s())}
                </span>
                <button
                  class={btn}
                  onClick={() => edit(s(), "tools", -1, "Edit tools")}
                >
                  Edit tools
                </button>
              </div>
              <div class="ds-row">
                <strong>Cleanup</strong>
                <span>
                  {s().automatic ? "Automatic when space runs low" : "Manual"}
                </span>
                <button
                  class={btn}
                  onClick={() => edit(s(), "cleanup", -1, "Change cleanup")}
                >
                  Change cleanup
                </button>
              </div>
              <div class="managed-summary-strip">
                <button
                  class={primary}
                  disabled={busy()}
                  onClick={() =>
                    void ask({ action: "clean", dryRun: true, limit: pageSize })
                  }
                >
                  Free space now
                </button>
                <button
                  class={btn}
                  aria-expanded={activity()}
                  onClick={() => setActivity(!activity())}
                >
                  View activity
                </button>
                <button
                  class={btn}
                  onClick={() => edit(s(), "add", -1, "Add folder")}
                >
                  Add folder
                </button>
                <Show when={!s().scheduled && s().scheduledRequested}>
                  <button
                    class={btn}
                    onClick={() => void ask({ action: "repair", dryRun: true })}
                  >
                    Repair schedule
                  </button>
                </Show>
                <button
                  class={btn}
                  onClick={() => void ask({ action: "disable", dryRun: true })}
                >
                  Turn off
                </button>
              </div>
              <Show when={activity()}>
                <div class="ds-detail">
                  <span>
                    Last recovery ·{" "}
                    {s().lastRecovered == null
                      ? "No cleanup recorded"
                      : bytes(s().lastRecovered ?? 0)}
                  </span>
                  <span>{s().inventory?.visited ?? 0} entries checked</span>
                  <For
                    each={[
                      ...(s().inventory?.blocked ?? []),
                      ...(s().overrides ?? []),
                      ...s().notes,
                    ]}
                  >
                    {(note) => <div class="storage-path">{note}</div>}
                  </For>
                  <button
                    type="button"
                    class={btn}
                    disabled={busy()}
                    onClick={() => scan(0)}
                  >
                    Review files
                  </button>
                </div>
              </Show>
            </Show>
            <Show when={editing() && !pending()}>
              <div class="storage-editor">
                <Show when={["setup", "drive", "add"].includes(editor())}>
                  <strong>Monitored folders</strong>
                  <Index each={paths()}>
                    {(path, i) => (
                      <div class="ds-path">
                        <input
                          class="storage-folder"
                          aria-label={"Folder to monitor " + (i + 1)}
                          placeholder="Projects or build folder"
                          value={path()}
                          onInput={(e) => {
                            const v = e.currentTarget.value;
                            setPaths(paths().map((p, n) => (n === i ? v : p)));
                          }}
                        />
                        <button class={btn} onClick={() => void pick(i)}>
                          Choose folder
                        </button>
                        <Show when={path()}>
                          <label>
                            <input
                              type="checkbox"
                              checked={protectedPaths().includes(path())}
                              onChange={(e) =>
                                setProtected(
                                  toggle(
                                    protectedPaths(),
                                    path(),
                                    e.currentTarget.checked,
                                  ),
                                )
                              }
                            />{" "}
                            Always keep
                          </label>
                        </Show>
                        <Show when={paths().length > 1 || editor() === "drive"}>
                          <button
                            class={btn}
                            onClick={() =>
                              setPaths(paths().filter((_, n) => n !== i))
                            }
                          >
                            Remove
                          </button>
                        </Show>
                      </div>
                    )}
                  </Index>
                  <div class="managed-summary-strip">
                    <label>
                      Keep free on this drive{" "}
                      <input
                        placeholder={
                          editor() === "add" ? "Existing goal or 15G" : "15G"
                        }
                        value={size()}
                        onInput={(e) => setSize(e.currentTarget.value)}
                      />
                    </label>
                    <button
                      class={btn}
                      onClick={() => setPaths([...paths(), ""])}
                    >
                      Add folder
                    </button>
                  </div>
                </Show>
                <Show when={editor() === "setup" || editor() === "tools"}>
                  <label>
                    <input
                      type="checkbox"
                      checked={organize()}
                      onChange={(e) => setOrganize(e.currentTarget.checked)}
                    />{" "}
                    Organize new files from supported tools
                  </label>
                  <Show when={organize()}>
                    <div class="ds-path">
                      <input
                        class="storage-folder"
                        aria-label="Developer folder"
                        placeholder="Existing developer folder"
                        value={home()}
                        onInput={(e) => setHome(e.currentTarget.value)}
                      />
                      <button class={btn} onClick={() => void pick(-1)}>
                        Choose home
                      </button>
                    </div>
                    <span class="storage-path">
                      Existing files stay in place. Review new paths before
                      applying them.
                    </span>
                  </Show>
                  <div class="ds-row">
                    <strong>Detected tools</strong>
                    <span>
                      {selectedCount()} of {installed().length} selected
                    </span>
                    <label>
                      <input
                        type="checkbox"
                        aria-label="All detected tools"
                        disabled={!installed().length}
                        checked={
                          !!installed().length &&
                          selectedCount() === installed().length
                        }
                        ref={(el) =>
                          createEffect(() => {
                            el.indeterminate =
                              selectedCount() > 0 &&
                              selectedCount() < installed().length;
                          })
                        }
                        onChange={(e) =>
                          setExcluded(
                            e.currentTarget.checked
                              ? excluded().filter(
                                  (id) => !installed().some((t) => t.id === id),
                                )
                              : [
                                  ...new Set([
                                    ...excluded(),
                                    ...installed().map((t) => t.id),
                                  ]),
                                ],
                          )
                        }
                      />{" "}
                      All
                    </label>
                  </div>
                  <Show when={!installed().length}>
                    <span>
                      No installations found. You can still monitor space.
                    </span>
                  </Show>
                  <For
                    each={tools().filter(
                      (t) => t.installed || !t.selected || t.routed,
                    )}
                  >
                    {(t) => (
                      <div class="ds-tool">
                        <label>
                          <input
                            data-tool={t.id}
                            aria-label={"Monitor " + t.name}
                            type="checkbox"
                            checked={selected(t)}
                            onChange={(e) =>
                              setExcluded(
                                toggle(
                                  excluded(),
                                  t.id,
                                  !e.currentTarget.checked,
                                ),
                              )
                            }
                          />{" "}
                          {t.name}
                        </label>
                        <details>
                          <summary>
                            {t.installed ? t.capability : "Unavailable"}
                          </summary>
                          <For
                            each={[
                              ...(t.evidence ?? []),
                              ...(t.path ? [t.path] : []),
                            ]}
                          >
                            {(p) => <div class="storage-path">{p}</div>}
                          </For>
                          <Show when={t.routed}>
                            <label>
                              <input
                                type="checkbox"
                                checked={restore().includes(t.id)}
                                onChange={(e) =>
                                  setRestore(
                                    toggle(
                                      restore(),
                                      t.id,
                                      e.currentTarget.checked,
                                    ),
                                  )
                                }
                              />{" "}
                              Restore previous path
                            </label>
                          </Show>
                        </details>
                        <Show
                          when={
                            organize() && t.canRoute && selected(t) && !t.routed
                          }
                        >
                          <label>
                            <input
                              type="checkbox"
                              checked={routes().includes(t.id)}
                              onChange={(e) =>
                                setRoutes(
                                  toggle(
                                    routes(),
                                    t.id,
                                    e.currentTarget.checked,
                                  ),
                                )
                              }
                            />{" "}
                            Organize
                          </label>
                        </Show>
                      </div>
                    )}
                  </For>
                  <button
                    type="button"
                    class={btn}
                    disabled={busy()}
                    onClick={async () => {
                      await refreshTools();
                    }}
                  >
                    Refresh tools
                  </button>
                </Show>
                <Show when={editor() === "setup" || editor() === "cleanup"}>
                  <label>
                    <input
                      type="checkbox"
                      checked={!manual()}
                      onChange={(e) => {
                        setManual(!e.currentTarget.checked);
                        setAutomatic(false);
                      }}
                    />{" "}
                    Check every five minutes, even when Quickthorn is closed
                  </label>
                  <label>
                    <input
                      type="checkbox"
                      disabled={manual()}
                      data-cleanup
                      checked={automatic()}
                      onChange={(e) => setAutomatic(e.currentTarget.checked)}
                    />{" "}
                    Clean up automatically when space runs low
                  </label>
                  <span class="storage-path">
                    Permanently deletes verified disposable files. No undo.
                  </span>
                </Show>
                <div class="managed-summary-strip ds-actions">
                  <button
                    type="button"
                    data-review
                    class={primary}
                    disabled={
                      busy() ||
                      (organize() && !home().trim()) ||
                      ((!s().enabled || editor() === "add") &&
                        !paths().some((p) => p.trim()))
                    }
                    onClick={review}
                  >
                    {s().enabled ? "Review changes" : "Review setup"}
                  </button>
                  <Show when={s().enabled}>
                    <button
                      type="button"
                      class={btn}
                      disabled={busy()}
                      onClick={cancel}
                    >
                      Cancel
                    </button>
                  </Show>
                </div>
              </div>
            </Show>
          </>
        )}
      </Show>
      <Show when={result()}>
        {(r) => (
          <>
            <Show
              when={r().total || pending()?.action === "clean" || r().removed}
            >
              <strong>
                {r().total} items · {formatBytes(r().measured)} measured ·{" "}
                {formatBytes(r().estimated)} eligible
              </strong>
              <Show when={r().incomplete || r().pendingCount}>
                <span>Partial scan · {r().pendingCount} sizes pending</span>
              </Show>
              <Show when={r().removed}>
                <span>
                  {r().removed} files removed · {formatBytes(r().recovered)}{" "}
                  increase in free space
                </span>
              </Show>
              <div class="storage-results">
                <For each={r().items}>
                  {(item) => (
                    <div>
                      <strong>
                        {item.kind} ·{" "}
                        {item.bytes == null
                          ? "Pending"
                          : formatBytes(item.bytes)}
                      </strong>
                      <div class="storage-path">{item.path}</div>
                      {item.reason}
                    </div>
                  )}
                </For>
              </div>
              <Show
                when={
                  r().total > pageSize &&
                  (!pending() || pending()?.action === "clean")
                }
              >
                <div class="managed-summary-strip">
                  <button
                    type="button"
                    class={btn}
                    disabled={busy() || !offset()}
                    onClick={() => page(offset() - pageSize)}
                  >
                    Previous
                  </button>
                  <button
                    type="button"
                    class={btn}
                    disabled={busy() || offset() + pageSize >= r().total}
                    onClick={() => page(offset() + pageSize)}
                  >
                    Next
                  </button>
                </div>
              </Show>
            </Show>
            <Show when={pending()}>
              {(p) => (
                <>
                  <For each={r().notes}>
                    {(note) => <span class="storage-path">{note}</span>}
                  </For>
                  <Show when={p().action === "configure"}>
                    <strong>{r().health}</strong>
                    <span>
                      Monitor · {names(r()).join(", ") || "Drive space only"}
                    </span>
                    <span>
                      Excluded tools ·{" "}
                      {p()
                        .excludedTools?.map(
                          (id) => tools().find((t) => t.id === id)?.name ?? id,
                        )
                        .join(", ") || "None"}
                    </span>
                    <Show when={p().home}>
                      <span class="storage-path">
                        Developer folder · {p().home}
                      </span>
                    </Show>
                    <For each={p().protectFolders}>
                      {(path) => (
                        <span class="storage-path">Always keep · {path}</span>
                      )}
                    </For>
                    <For each={r().overrides}>
                      {(v) => <div class="storage-path">{v}</div>}
                    </For>
                    <For each={r().drives}>
                      {(d) => (
                        <div class="storage-path">
                          {d.folders.join(" · ")} — keep{" "}
                          {formatBytes(d.reserve)} free
                        </div>
                      )}
                    </For>
                    <span>
                      {p().automatic
                        ? "Automatic cleanup applies to all listed folders. Permanent deletion cannot be undone."
                        : "Monitoring only. Nothing will be deleted automatically."}
                    </span>
                  </Show>
                  <Show when={p().action === "clean"}>
                    <span>
                      Delete eligible files on this page permanently. This
                      cannot be undone.
                    </span>
                  </Show>
                  <Show when={p().action === "disable"}>
                    Stop checks and automatic cleanup. Files and tool settings
                    stay in place.
                  </Show>
                  <Show when={p().action === "repair"}>
                    Restore the five-minute schedule for these drives.
                  </Show>
                  <div class="managed-summary-strip ds-actions">
                    <button
                      type="button"
                      class={primary}
                      disabled={
                        busy() ||
                        (p().action === "clean" &&
                          (!r().plan || !r().estimated))
                      }
                      data-confirm
                      onClick={() => void ask(p())}
                    >
                      {p().action === "clean"
                        ? "Delete permanently"
                        : p().action === "configure"
                          ? status()?.enabled
                            ? "Apply changes"
                            : p().automatic
                              ? "Enable automatic cleanup"
                              : "Enable monitoring"
                          : "Confirm"}
                    </button>
                    <button
                      type="button"
                      class={btn}
                      disabled={busy()}
                      onClick={() =>
                        p().action === "configure" ? back() : cancel()
                      }
                    >
                      {p().action === "configure" ? "Back" : "Cancel"}
                    </button>
                  </div>
                </>
              )}
            </Show>
          </>
        )}
      </Show>
      <Show when={busy()}>
        <span role="status">
          {checkpoint() ||
            (cleaning() ? "Removing reviewed files…" : "Checking storage…")}
        </span>
      </Show>
      <Show when={cleaning()}>
        <button type="button" class={btn} onClick={() => void stopCleanup()}>
          Stop cleanup
        </button>
      </Show>
      <Show when={error()}>
        <div role="alert" class="managed-banner managed-banner--error">
          {error()}
        </div>
      </Show>
    </section>
  );
}
