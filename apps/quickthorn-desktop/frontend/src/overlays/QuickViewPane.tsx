/** Ctrl+Q follows the active pane. Expanded reading keeps the same mounted
 * preview and uses the dialog top layer to make the covered panes inert. */
import type { WithArchivePassword } from "../keys/archivePasswords";
import { Glyph } from "./Glyph";
import { claimsBrowserAccelerator } from "../keys/keyboardRoute";
import { isMaximizeShortcut } from "./viewerChrome";
import { formatBytes } from "../panel/format";
import { richKind } from "./richPreview";
import { displayPath } from "../nativePath";
import { createEffect, createSignal, on, onCleanup, onMount, Show } from "solid-js";

import { query } from "../api";
import { dispatch, execute } from "../coreCommandGateway";
import { FilePreview, previewMetaLabel } from "./FilePreview.tsx";
import { QuickViewGitDiff } from "./QuickViewGitDiff";
import {
  createFilePreviewController,
  type FilePreviewController,
} from "./filePreview";
import { isQuickViewSizeShortcut } from "./quickview";
import { createQuickViewReader } from "./quickViewReader";

/** Find the visible paragraph or table row before a change in reading width. */
function readingAnchor(scroller: HTMLElement | null) {
  if (!scroller?.scrollTop) return;
  const blocks = scroller.querySelector("article, .reader-table tbody")?.children;
  if (!blocks?.length) return;
  const top = scroller.getBoundingClientRect().top;
  let first = 0;
  let end = blocks.length;
  while (first < end) {
    const mid = Math.floor((first + end) / 2);
    if (blocks[mid]!.getBoundingClientRect().bottom <= top) first = mid + 1;
    else end = mid;
  }
  const block = blocks[first];
  if (!block) return;
  const rect = block.getBoundingClientRect();
  return { block, fraction: (top - rect.top) / Math.max(1, rect.height) };
}

export interface QuickViewProps {
  /** Injected controller (tests). When omitted, builds a quick-view one. */
  controller?: FilePreviewController;
  withArchivePassword?: WithArchivePassword;
  /** Bump after cursor moves / executed commands; mount always loads once. */
  revision?: number;
  /** Changes when a Git scan lands or Git is switched on or off. */
  gitRevision?: string;
  /** Key that moves the keyboard into the split preview; shown in the header. */
  readKey?: string;
  onControllerReady?: (controller: FilePreviewController | null) => void;
  onBarClosed?: () => void;
}

export function QuickView(props: QuickViewProps) {
  const controller =
    props.controller ??
    createFilePreviewController({
      query,
      withArchivePassword: props.withArchivePassword,
      source: "quick-view",
      execute: (id, args) => execute(id, args as Record<string, unknown>),
      settings: {
        readWrap: async () => {
          const result = await query("Settings");
          if (!("Settings" in result)) throw new Error("expected Settings result");
          return result.Settings.viewer.wrap_quick_view;
        },
        updateWrap: async (value) => {
          await dispatch({ UpdateSettings: { wrap_quick_view: value } });
        },
      },
    });

  const [tick, setTick] = createSignal(0);
  const snap = () => {
    tick();
    return controller.snapshot();
  };

  // TC-style focus (quick-view-focus-and-rich-preview): DOM focus only,
  // routed around by `keys/keyboardRoute.ts` — core's `active_side` never
  // learns about it. `focused` drives the active-pane chrome and key hint
  // below; the reader reports it and holds focus while the body is replaced.
  const [focused, setFocused] = createSignal(false);
  let reader: ReturnType<typeof createQuickViewReader> | undefined;
  let rootRef!: HTMLDivElement;
  let hostRef!: HTMLDivElement;
  let dialogRef!: HTMLDialogElement;
  const [expanded, setExpanded] = createSignal(false);
  /** The keyboard was in the split preview when it was expanded, not in the list. */
  let expandedFromPreview = false;
  // A chosen Git diff replaces the file body; the preview stays mounted.
  const [gitDiffShown, setGitDiffShown] = createSignal(false);
  const path = () => displayPath(snap().path ?? snap().folder?.path ?? "");
  const meta = () => {
    const state = snap();
    const kind = richKind(state.path, state.documentKind, state.richPreview);
    if (state.modeExplicit || (!kind && !state.documentKind)) return previewMetaLabel(state);
    const type =
      kind === "markdown"
        ? "Markdown"
        : kind === "key-value"
          ? "Config"
          : state.path?.split(".").pop()?.toUpperCase();
    return [type, state.fileSize == null ? null : formatBytes(state.fileSize)].filter(Boolean).join(" · ");
  };
  function focusReader() {
    (rootRef.querySelector<HTMLElement>("[data-preview-body]") ??
      rootRef.querySelector<HTMLElement>("[data-testid=quick-view-expand]"))?.focus({ preventScroll: true });
  }
  function toggleExpanded() {
    // Moving a live node between parents resets its scroll offset in WebView2.
    // Restore it before the PDF ResizeObserver scales it to the new page height.
    const scroller = rootRef.querySelector<HTMLElement>("[data-preview-body]");
    const top = scroller?.scrollTop ?? 0;
    const left = scroller?.scrollLeft ?? 0;
    const anchor = readingAnchor(scroller);
    if (expanded()) {
      dialogRef.close();
      hostRef.append(rootRef);
      setExpanded(false);
      if (expandedFromPreview) reader?.focus();
      else props.onBarClosed?.();
    } else {
      expandedFromPreview = rootRef.contains(document.activeElement);
      dialogRef.append(rootRef);
      dialogRef.showModal();
      setExpanded(true);
      focusReader();
    }
    if (scroller && anchor) {
      const rect = anchor.block.getBoundingClientRect();
      scroller.scrollTo(left, scroller.scrollTop + rect.top - scroller.getBoundingClientRect().top +
        rect.height * anchor.fraction);
    } else {
      scroller?.scrollTo(left, top);
    }
  }
  function readerKey(event: KeyboardEvent) {
    if ((isMaximizeShortcut(event) && !event.shiftKey) || isQuickViewSizeShortcut(event) ||
        (expanded() && event.key === "Escape")) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) toggleExpanded();
      return;
    }
    if (!expanded()) return;
    if (event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey && event.key.toLowerCase() === "q") {
      toggleExpanded();
      return; // Let the normal Ctrl+Q command close Quick View.
    }
    // The covered file panes must never receive file-operation chords.
    event.stopPropagation();
    if (claimsBrowserAccelerator(event)) event.preventDefault();
    if (event.ctrlKey && !event.altKey && !event.metaKey) {
      const key = event.key.toLowerCase();
      if (key === "g" || key === "f" && event.shiftKey) {
        event.preventDefault();
        if (key === "g") void controller.openGoto();
        else void controller.openSearch();
      }
    }
  }

  /** Click anywhere in the pane focuses the preview — unless the click
   *  already natively focused something inside (a search/goto control),
   *  which must keep its own focus. */
  function focusPreviewOnClick() {
    const active = document.activeElement;
    if (active instanceof HTMLElement && active !== rootRef && rootRef?.contains(active)) return;
    reader?.focus();
  }

  onMount(() => {
    reader = createQuickViewReader(rootRef, setFocused);
    onCleanup(() => reader?.dispose());
    // The header renders path/meta from the controller too — its own
    // subscription, cleaned on unmount (FilePreview subscribes separately
    // for the body).
    onCleanup(controller.subscribe(() => setTick((n) => n + 1)));
    props.onControllerReady?.(controller);
    onCleanup(() => {
      props.onControllerReady?.(null);
      controller.dispose();
    });
    void controller.attach();
  });
  // Deferred: the mount already attached; without defer a remount carrying
  // a non-zero revision (pane swap) double-loaded (review nit 6).
  createEffect(on(() => props.revision ?? 0, (rev) => {
    if (rev === 0) return;
    controller.attachDebounced();
  }, { defer: true }));
  // While a folder summary is still `counting`, refresh it quietly in place
  // so the card updates without flickering into "Loading…". Once settled
  // (`complete`/`truncated`/`failed`), or when there is nothing to preview
  // (`folder == null`), stop polling altogether — a restored session whose
  // listing has not landed yet heals via `onListingInvalidated` ->
  // `refreshMissing()` in `main.tsx`.
  createEffect(() => {
    if (!snap().missing) return;
    const folder = snap().folder;
    if (folder == null || folder.state !== "counting") return;
    const timer = setInterval(() => {
      void controller.refreshFolderSummary();
    }, 300);
    onCleanup(() => clearInterval(timer));
  });

  return (
    <div class="quick-view-host" ref={hostRef}>
      <dialog ref={dialogRef} class="quick-view-window" aria-label="Expanded Quick View"
        onCancel={(event) => { event.preventDefault(); toggleExpanded(); }} />
      <div role="region" onKeyDown={readerKey} class="quick-view"
        classList={{ "quick-view--focused": focused() }}
        data-testid="quick-view"
        aria-label="Quick view"
        tabindex="-1"
        ref={rootRef}
        onClick={focusPreviewOnClick}
      >
        <header class="quick-view__header">
          <p class="quick-view__meta" data-testid="quick-view-meta">
            <span data-testid="quick-view-path" title={path()}>{path().split(/[\\/]/).at(-1) || path() || "—"}</span>
            <Show when={meta()}>{(label) => <span class="quick-view__stats" data-testid="quick-view-stats">{label()}</span>}</Show>
            <Show when={!expanded() && (focused() || props.readKey)}>
              <span class="quick-view__keys" data-testid="quick-view-keys">
                <Show when={focused()} fallback={<><kbd>{props.readKey}</kbd> Read</>}>
                  <kbd>N</kbd> Next <kbd>P</kbd> Previous <kbd>Esc</kbd> Back
                </Show>
              </span>
            </Show>
          </p>
        </header>
        <QuickViewGitDiff revision={props.revision ?? 0} gitRevision={props.gitRevision ?? ""} onShown={setGitDiffShown} />
        <div class="quick-view__body" hidden={gitDiffShown()}>
          <FilePreview
            controller={controller}
            testIdPrefix="quick-view"
            focusable
            richEnabled
            onBarClosed={() => expanded() ? focusReader() : props.onBarClosed?.()}
            // A mouse press must not take the keyboard from where it is:
            // leaving full window returns it there.
            sizeControl={<button type="button" class="viewer-overlay__icon-btn"
              onMouseDown={(event) => event.preventDefault()}
              data-testid="quick-view-expand" aria-pressed={expanded()}
              aria-label={expanded() ? "Restore split view" : "Expand Quick View"}
              title={expanded() ? "Restore split view (Esc or Alt+Enter)" : "Expand Quick View (Ctrl+Shift+Q)"}
              aria-keyshortcuts="Control+Shift+Q Alt+Enter" onClick={(event) => { event.stopPropagation(); toggleExpanded(); }}>
              <Glyph name={expanded() ? "cornersIn" : "cornersOut"} class="reader-glyph" />
            </button>}
          />
        </div>
      </div>
    </div>
  );
}
