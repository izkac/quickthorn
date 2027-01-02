import { ArchiveIndexNotice } from "./ArchiveIndexNotice";
import { PaneViewPicker } from "./PaneViewPicker";
import { crumbLabel, displayPath, pathHost } from "../nativePath";
import { fileSourceOf, registerFileSource, registerVisibleFileWindow } from "./fileSource";
/**
 * The virtualized file panel.
 *
 * Ported from `spikes/r9-webview-fps`, which proved this shape against a
 * synthetic 100k fixture; the fixture is replaced by real `Query::ListWindow`
 * calls. The arithmetic lives in {@link ./window} as pure functions so the
 * property that matters — bounded transfer — is tested without a DOM.
 *
 * Three things this component deliberately does not do:
 *
 * - **decide what a row means.** `is_dir`, `selected`, `is_hidden` all arrive
 *   decided; the panel picks a CSS class.
 * - **track a cursor.** `cursor_index` comes from core on every window. A
 *   locally-held index is correct until a sort reorders the view underneath
 *   it, after which it silently points at a different file — the aliasing
 *   hazard ADR-0011 records for `EntryId`s.
 * - **sort or filter.** Both are commands; the panel only renders the result.
 */
import { createEffect, createMemo, createSignal, For, Index, on, onCleanup, onMount, Show, untrack, type JSX } from "solid-js";

import { query } from "../api";
import { onFavoritesInvalidated } from "../events";
import {
  deriveKeyboardContextMenuIntent,
  type ContextMenuIntent,
} from "../context-menu/contextMenuOrchestration";
import type { AddressedOutcome, CoreCommandGateway } from "../coreCommandGateway";
import { recordRoundtrip, registerPanel } from "../instrument";
import type { ColumnWidths, FileSource, ProviderKind, PaneViewMode, PaneSide, Row, SelectionSummary, VcsBadgePosition, WindowResult, WorkspaceSnapshot } from "../generated/api";
import { createFilePanelSortOrchestrator } from "./filePanelSortOrchestrator";
import { paneChromeIdentity } from "../refreshClass";
import { closeFindResults, fetchPanelWindow } from "./paneChromeController";
import { FindResultsStrip, findResultsHeading, matchCount } from "./FindResultsStrip";
import { FedHitLocation, FedHitName } from "./FedHitName";
import { matchPosition } from "../overlays/find";
import { describeGitMarker, describeSvnMarker, gitMarkerAt, vcsFooterStatus, type VcsFooterStatus } from "./gitMarkers";
import { createFindResultsExit } from "./findResultsExit";
import {
  FED_FILTER_REASON,
  isFedPane,
  visibleFilterText,
} from "./fedPaneRestrictions";
import { paneEscapeAction } from "./paneEscape";
import { tcCompat } from "../tcCompat";
import { createFilePanelForcedRefreshEffect } from "./filePanelForcedRefresh";
import {
  cloneForwardedKeyEvent,
  createStatusController,
  filterMatchStatus,
  shouldForwardQuickFilterKey,
  shouldKeepQuickFilterFocus,
} from "./quickFilter";
import { isRightAltPressed, quickFilterHeldRightAltChar } from "../keys/quickSearchInput";
import { registerQuickFilter } from "./quickFilterFocus";
import { registerPathEdit } from "./pathEditFocus";
import { crumbMenuStep, fitHiddenCrumbs, isCrumbHidden } from "./breadcrumbFit";
import { captureFolderContext, openFolder } from "../overlays/hotlist";
import { panelEmptyCopy, panelState, panelStatus, panelWorkingIndicator } from "./panelState";
import { paneBackTestId, paneBreadcrumbTestId, paneCancelTestId, paneDriveMenuTestId, paneFooterTestId, paneListingStateTestId, paneProgressTestId, paneRefreshTestId, paneRetryTestId, paneRowsTestId, paneSortTestId } from "./paneTestIds";
import { FileArtwork } from "../icons/FileArtwork";
import { fileRole, icons } from "../icons/iconSets";
import { rowIconDevicePx } from "../theme";
import { PHOSPHOR_VIEWBOX, phosphorPaths } from "../icons/phosphor";
import { paneCapacityPresentation } from "./paneCapacity";
import { paneSelectionSummary } from "./paneFooter";
import { createSingleFlightTrailingRequest } from "../listingRefreshGate";
import { providerChipClass, providerGlyph, providerPresentation } from "./paneLocations";
import { paneSortHeaders, sameSortHeaders, type VisibleSortKey } from "./sortHeaders";
import { fileNameParts, pendingExtension } from "./fileNameParts";
import {
  initialSelection,
  inlineRenameTestId,
  isRenameRow,
  type RenameTarget,
} from "./inlineRename";
import { createFileTypeIcons, embeddedIconKey, fileTypeKey, themedArt, usableThemedSrc, type FileTypeArt } from "./fileTypeIcons";
import { createTabBoundPanelProjection } from "./tabBoundPanelProjection";
import type { PointerModifiers } from "./pointerRoute";
import { createPaneBackgroundPointer } from "./backgroundPointer";
import type { FolderContextMenuIntent } from "../context-menu/folderContextMenu";
import { registerPageRows, registerVerticalStep } from "./viewports";
import { columnCellText, columnSetLabel, gridColumnsFor, gridPlacement, thumbnailKey, thumbnailUrl, tileGeometry } from "./thumbnailGrid";
import { SelectionPreview, registerSelectionPreview, selectionIntent, type SelectionIntent } from "./selectionPreview";
import { createRightButtonSelect } from "./rightButtonSelect";
import {
  absolutePreview,
  previewAccountsFor,
  previewDisplayIndex,
  reconcilePreview,
  registerPreviewStepper,
  stepPreview,
  type CursorPreview,
} from "./cursorPreview";
import { rowOptionId, virtualOptionMetadata } from "./virtualListAccessibility";
import { dropDestination, hoveredRowAt, type DropTargetResolver } from "./dropDestination";
import { dropTargetPresentation, type DropTargetFeedback } from "./dropTargetFeedback";
import { decideCursorReveal, sameListingIdentity, type CursorRevealIdentity } from "./cursorReveal";
import { createViewportResizeCorrection } from "./viewportResize";
import {
  addressListingRow,
  needsPagePrefetch,
  needsRefetch,
  pageWindowFor,
  placeRows,
  rowAtListingIndex,
  firstVisibleEntry,
  scrollTopToRevealCursor,
  scrollTopWithinRows,
  firstScreenFor,
  windowFor,
} from "./window";
import { sectionLayout } from "./folderSections";
import { formatBytes, formatModified, formatModifiedCompact, formatSize } from "./format";
import { formatUsageCell, formatUsageFooterView } from "./spaceUsage";
import { resizedWidths, type ResizableColumn } from "./columnWidths";
import { contentTotal, isParentRow, parentEntryCells, viewLength } from "./parentEntry";

/**
 * The `--row-height` token in CSS pixels — the one definition of row
 * geometry (`tokens.css` re-picks it per `data-density`). Read from the
 * root's computed style rather than duplicated as a literal; the panel
 * re-reads it when the density attribute changes. The fallback only matters
 * where there is no stylesheet to read, but it still has to equal the default
 * token — a fallback that disagrees is the "second JS literal" the capability
 * bars, and it is the kind nothing rendered would ever reveal.
 * `src/styles/densityTokens.test.ts` holds the two together.
 */
function readRowHeightToken(): number {
  const raw = getComputedStyle(document.documentElement).getPropertyValue("--row-height");
  const parsed = Number.parseFloat(raw);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : 27;
}

function roleClass(row: Row): string {
  if (row.is_symlink) return "row--symlink";
  if (row.is_dir) return "row--dir";
  return "row--file";
}

// A folder tint opts out of the system folder bitmap. Links always keep
// their dedicated symbol, including links whose target is a directory.
function usePack(row: Row): boolean {
  return !row.is_symlink && (icons().file_icon_set !== "system" || (row.is_dir && !!icons().folder_color));
}

function EntryIcon(props: { row: Row; src?: string }) {
  // The themed image this cell already failed to decode, if any — see
  // `usableThemedSrc` for why this holds the URL rather than a flag.
  const [failedSrc, setFailedSrc] = createSignal<string | null>(null);
  return (
    <Show
      when={
        !props.row.is_symlink
          ? usableThemedSrc(props.src, failedSrc())
          : undefined
      }
      fallback={
        <Show when={!props.row.is_symlink} fallback={
          <svg class="row__icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
            <path d={phosphorPaths.symlink} />
          </svg>
        }>
          {/* The System set draws as Outline here, until or instead of the
              system's own image. */}
          <FileArtwork role={fileRole(fileTypeKey(props.row))} options={icons()} />
        </Show>
      }
    >
      {(src) => (
        <img
          class="row__icon"
          src={src()}
          alt=""
          aria-hidden="true"
          onError={() => setFailedSrc(src())}
        />
      )}
    </Show>
  );
}

/**
 * The parent row's glyph: the reference's up-arrow in the icon column
 * (`pane-parent-entry`). Navigation, not a folder, so it never takes a themed
 * folder image; colour follows the row through `currentColor`.
 */
function ParentEntryIcon() {
  return (
    <svg class="row__icon row__icon--parent" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
      <path d={phosphorPaths.arrowUp} />
    </svg>
  );
}

/** List artwork can be a small shell bitmap. Draw the large fallback at
 * the tile's resolution, keeping the native association beside the name. */
function TileIcon(props: { row: Row }) {
  const label = createMemo(() => {
    const ext = fileNameParts(props.row).extension;
    return /^[a-z0-9]{1,5}$/i.test(ext) ? ext.toUpperCase() : "";
  });
  return (
    <Show when={!usePack(props.row)} fallback={
      <FileArtwork role={fileRole(fileTypeKey(props.row))} options={icons()} large />
    }>
      <Show when={!props.row.is_symlink && label()} fallback={<EntryIcon row={props.row} />}>
        <svg class="row__icon row__type-sheet" viewBox="0 0 64 64" aria-hidden="true" data-type={label()}>
          <path fill="currentColor" opacity=".14" d="M10 6h28l16 16v36H10z" />
          <path fill="none" stroke="currentColor" stroke-width="3" stroke-linejoin="round"
            d="M54 31v-9L38 6H14a4 4 0 0 0-4 4v44a4 4 0 0 0 4 4h36a4 4 0 0 0 4-4M38 6v16h16M18 22h12M18 29h21" />
          <rect x="14" y="34" width="48" height="19" rx="3" fill="currentColor" />
          <text x="38" y="48" text-anchor="middle" font-weight="700"
            font-size={label().length > 4 ? "10" : label().length > 3 ? "12" : "14"}>{label()}</text>
        </svg>
      </Show>
    </Show>
  );
}

/**
 * The empty-state icon for a directory whose enumeration is complete with
 * zero entries — an open folder, so "this folder is empty" reads as the
 * same folder shape a user already recognizes from the row list, held open
 * to show there is nothing inside.
 */
function EmptyDirectoryIcon() {
  return (
    <svg class="empty-state__icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
      <path d={phosphorPaths.dirOpen} />
    </svg>
  );
}

/** Clicked-row identity for shared `file.activate` (same optional fields as FileActivateArgs). */
export interface RowActivateTarget {
  index: number;
  source_id: number;
  generation: number;
  pane: PaneSide;
  tab: number;
  /** Lets core follow the clicked object when the listing moved since render. */
  entry_token?: string | null;
}

export interface FilePanelProps {
  treeMode?: boolean;
  folderTree?: JSX.Element;
  /** Which tab's rows to show — opaque, per ADR-0010. */
  tab: number;
  /** Entry count for this tab, so the scroller can be sized before any fetch. */
  total: number;
  /**
   * What the tab's core chrome currently describes — path, listing kind,
   * sort — as one comparable string from the Workspace snapshot. When it
   * changes without the tab changing (navigation, chord-driven sort, find
   * feed), the pane's chrome must be re-read; nothing else refreshes it.
   */
  chromeIdentity: string;
  /** Bumped by the owner to force a bounded window re-read after listing invalidation. */
  revision?: number;
  gitRevision?: number;
  gitDimIgnored?: boolean;
  gitBadgePosition?: VcsBadgePosition;
  onOpenGitChanges?: () => void;
  onOpenSvnChanges?: () => void;
  /**
   * UX-23: a column-edge drag in the header. `preview` fires on every move,
   * `complete` once on release; the shell applies the widths to both panes
   * and persists the completed ones.
   */
  onColumnWidthsPreview?: (widths: ColumnWidths) => void;
  onColumnWidthsComplete?: (widths: ColumnWidths) => void;
  /** Bumped after startup hydration or Locations refreshes cached pane capacity. */
  capacityRevision?: number;
  /** The one startup drive-capacity hydration request has not settled yet. */
  capacityPending?: boolean;
  /** Owning pane side — drives the stable `data-testid` on the row scroller. */
  side: PaneSide;
  /**
   * Optional banner rendered between the pane chrome and the listing (the
   * N13 provider-retry banner, workspace-network-recovery task 5.1). The
   * shell composes it; the panel only gives it this one slot.
   */
  banner?: JSX.Element;
  /** A transfer into this folder is still being planned (`preparingInto`). */
  incoming?: string | null;
  /** Drive-menu button: open this pane's locations dropdown (shell routes it). */
  onDriveMenu: () => void;
  onSaveLocation?: () => void;
  onFavorites?: () => void;
  favoritesPickerBinding?: string;
  /** Workspace-wide exclusive product-command gateway. */
  commandGateway: CoreCommandGateway;
  /** Refresh and publish Workspace so addressed activation can be confirmed. */
  refreshWorkspace: () => Promise<WorkspaceSnapshot>;
  /** Single click on a row: forward its position and native selection modifiers. */
  onRowClick: (index: number, modifiers: PointerModifiers) => void | Promise<boolean>;
  /** Checkbox click: toggle exactly that row through core. */
  onRowToggle: (index: number) => void | Promise<boolean>;
  /** Double-click on a row: shared `file.activate` with that row's identity. */
  onRowActivate: (target: RowActivateTarget) => void;
  /** Right-click or Shift+F10: report a shell-owned menu-open intent. */
  onContextMenu: (intent: ContextMenuIntent) => void;
  /** Shift+Right-click (on release) or Ctrl+Shift+F10: open native OS shell menu directly. */
  onSystemContextMenu?: (intent: ContextMenuIntent) => void;
  /** When true (Windows + `ui.context_menu = "system"`), plain right-click and
   *  Menu/Shift+F10 open the native Explorer menu on release while Shift+Right-click
   *  and Ctrl+Shift+F10 open Quickthorn's HTML menu. */
  defaultSystemContextMenu?: boolean;
  /** `ui.right_click_selects`: a right click or drag marks rows, and holding the
   *  button opens the menu a plain right-click would open. */
  rightClickSelects?: boolean;
  /** Plain click on blank pane space: the shell activates the pane and clears marks. */
  onBackgroundClick: () => void;
  /** Escape in the list with nothing transient left to close: clear the marks (UX-13). */
  onEscapeClearSelection?: () => void;
  /** Right-click on blank pane space: report a folder menu-open intent. */
  onBackgroundContextMenu: (intent: FolderContextMenuIntent) => void;
  /** Shift+Right-click on blank pane space (on release): open native OS folder menu directly. */
  onBackgroundSystemContextMenu?: (intent: FolderContextMenuIntent, extendedVerbs: boolean) => void;
  onPointerDragDown: (source: FileSource, kind: ProviderKind, x: number, y: number) => void;
  /**
   * The row an inline rename editor is open on plus the shell-owned draft
   * text, or `null`. The shell owns the draft and the key handling
   * (`inlineRename.ts` + `paneRenameDraft.ts`); the panel only decides *which*
   * row renders the input, and does that through {@link isRenameRow} so a
   * recycled `<Index>` row can never adopt an editor it does not own. The
   * input's value is the shell's draft text, never the rendered row name:
   * otherwise the editor would display something the draft does not hold.
   */
  renaming?: { target: RenameTarget; text: string; error: string | null } | null;
  /** The editor's input changed — the shell applies it to the one draft. */
  onRenameText?: (text: string) => void;
  /** A keydown from the editor's input — the shell owns what the key means. */
  onRenameKey?: (event: KeyboardEvent) => void;
  /**
   * The editor left the DOM while the shell still held a live draft — a scroll
   * recycled the captured row away. The shell suspends; it never discards.
   */
  onRenameEditorUnmounted?: () => void;
  /**
   * Register a resolver and a revealer for this pane/tab's rows, returning a
   * cleanup that unregisters them. The shell asks the resolver for the captured
   * identity of a row it was told about by index (the context menu's row), and
   * calls the revealer when it needs the listing moved so an absolute index is
   * inside the rendered window (opening or resuming an inline rename).
   */
  registerRenameRowResolver?: (
    pane: PaneSide,
    tab: number,
    resolve: (index: number) => RenameTarget | null,
    reveal: (index: number) => void,
  ) => () => void;
  /**
   * Register this pane/tab's drop target resolver, returning its cleanup. The
   * shell asks it where a drop at a window point lands; only this panel holds
   * the rendered window a hovered row must be checked against.
   */
  registerDropTargetResolver?: (pane: PaneSide, tab: number, resolve: DropTargetResolver) => () => void;
  /**
   * The exact target and effect the current drag would drop into, as the shell
   * published it from the destination the drop submits, or `null`. The panel
   * highlights the child row and names the target without changing row geometry.
   */
  dropTarget?: DropTargetFeedback | null;
  /**
   * The row the current window holds at the captured draft index, or `null`
   * when that index no longer resolves. Reported on every rendered window so a
   * listing refresh (watch event, sort, filter, rescan) can reattach the draft
   * only through the identity evidence, never through the rendered position.
   */
  onRenameRowResolved?: (row: RenameTarget | null) => void;
  /**
   * The cursor row's captured identity, reported whenever the rendered window
   * or the cursor changes. The shell needs it to open the inline editor from a
   * chord; this panel is the only place the rendered window lives.
   */
  onCursorRow: (target: RenameTarget) => void;
  /**
   * Edit search in the fed pane's strip: the shell shows its one Find dialog
   * again, on the Search page, with the search it already holds.
   */
  onEditSearch?: () => void;
  findSources?: readonly string[];
  /**
   * Core accepted this pane's Close results for `tab` (the gateway already
   * refreshed the workspace and this pane); the shell refreshes what else
   * follows the active cursor — quick view — and keeps keyboard focus.
   */
  onFindResultsClosed?: (tab: number, outcome: AddressedOutcome) => void;
}

function PaneBadge(props: { id: string; provider: string; description: { text: string; label: string } }) {
  const text = () => props.description.text;
  return (
    <span class="row__git-marker" id={props.id} role="img" aria-label={props.description.label} title={props.description.label}
      data-vcs-provider={props.provider}>
      {text().startsWith("+") ? text() : Array.from(text(), mark => <span data-vcs-mark={mark}>{mark}</span>)}
    </span>
  );
}

export function FilePanel(props: FilePanelProps) {
  const projectionState = createTabBoundPanelProjection(() => props.tab);
  const owningTab = () => props.tab;
  const window_ = projectionState.window;
  const [badgeRefresh, setBadgeRefresh] = createSignal<{
    listing: WindowResult;
    window: Pick<WindowResult, "view_mode" | "sections" | "git" | "svn" | "columns" | "thumbnails">;
  }>();
  const badgeWindow = () => {
    const listing = window_();
    const refresh = badgeRefresh();
    return refresh && refresh.listing === listing ? refresh.window : listing;
  };
  const git = () => badgeWindow()?.git;
  const svn = () => badgeWindow()?.svn;
  // Column-set cells and thumbnails ride the same race-safe decoration
  // refresh as Git markers (core's EnrichmentChanged bumps gitRevision).
  const columnCells = () => badgeWindow()?.columns;
  const thumbnailCells = () => badgeWindow()?.thumbnails;
  const sections = createMemo(() => {
    const groups = badgeWindow()?.sections?.groups;
    return groups?.length ? sectionLayout(groups, !!window_()?.has_parent_entry) : undefined;
  });
  const allFolded = () => sections()?.headings.every(h => h.collapsed) ?? false;
  // Row geometry follows the `--row-height` token (re-picked per
  // `data-density`); the signal keeps the spacer/translate arithmetic and
  // the window fetches in step when density changes at runtime.
  const [rowToken, setRowHeight] = createSignal(readRowHeightToken());
  const layout = createMemo<PaneViewMode>(() => badgeWindow()?.view_mode ?? (thumbnailCells() ? "thumbnails" : "details"));
  const tile = createMemo(() => {
    switch (layout()) {
      case "compact": return { imagePx: 0, widthPx: 200, heightPx: rowToken() };
      case "tiles": return { imagePx: 48, widthPx: 260, heightPx: Math.max(76, rowToken() * 3) };
      case "thumbnails": return tileGeometry(thumbnailCells()?.size ?? "medium");
      default: return null;
    }
  }, null, { equals: (a, b) => a?.imagePx === b?.imagePx && a?.heightPx === b?.heightPx });
  const [scrollerWidth, setScrollerWidth] = createSignal(0);
  const gridColumns = createMemo(() => {
    const geometry = tile();
    return geometry == null ? 1 : gridColumnsFor(scrollerWidth(), geometry);
  });
  const setLabel = () => (layout() === "details" ? columnSetLabel(columnCells()?.set) : null);
  // A Git invalidation carries decorations only. Its reply can race a cursor
  // move or a directory change, so never publish the listing from this read.
  let appliedBadges: { tab: number; revision: number } | undefined;
  const refreshBadges = createSingleFlightTrailingRequest(async () => {
    const tab = props.tab;
    const revision = props.gitRevision;
    const listing = window_();
    const request = projectionState.held();
    if (!listing || !request || !revision ||
        (tab === appliedBadges?.tab && revision === appliedBadges.revision)) return;
    const { window } = await fetchPanelWindow(query, tab, request);
    if (listing !== window_() || window.source_id !== listing.source_id ||
        window.generation !== listing.generation || window.rows.length !== listing.rows.length ||
        !window.rows.every((row, i) => row.name === listing.rows[i]?.name)) return;
    setBadgeRefresh({
      listing,
      window: { view_mode: window.view_mode, sections: window.sections, git: window.git, svn: window.svn, columns: window.columns, thumbnails: window.thumbnails },
    });
    appliedBadges = { tab, revision };
  });
  createEffect(() => {
    // An invalidation can arrive before the first window (or while the user
    // changes folders). Service it once the corresponding rows are published.
    const revision = props.gitRevision;
    if (window_() && revision && (props.tab !== appliedBadges?.tab || revision !== appliedBadges.revision)) refreshBadges();
  });
  // Hold the previous VCS gutter and footer while background discovery is
  // `pending` on the same tab so entering an uncached subfolder never flickers
  // the right-side column or status pill.
  const stableVcs = createMemo<{
    tab: number;
    hasGutter: boolean;
    footer: VcsFooterStatus | null;
    provider: "Git" | "SVN";
  }>((prev) => {
    const tab = props.tab;
    const sameTab = prev != null && prev.tab === tab;
    const status = git();
    const workingCopy = svn();
    const active = workingCopy ?? status;
    if (active != null && active.state === "pending") {
      return sameTab ? prev : { tab, hasGutter: false, footer: null, provider: workingCopy ? "SVN" : "Git" };
    }
    return {
      tab,
      hasGutter: active != null && active.state !== "unavailable",
      footer: vcsFooterStatus(status, workingCopy),
      provider: workingCopy ? "SVN" : "Git",
    };
  });
  const vcsName = () => stableVcs().provider;
  const vcsFooter = () => stableVcs().footer;
  const hasGitGutter = () => stableVcs().hasGutter;
  const badgePosition = () => props.gitBadgePosition ?? "right";
  const showLeftGitBadge = () => hasGitGutter() && badgePosition() === "left";
  const showRightGitColumn = () => hasGitGutter() && badgePosition() === "right";
  const chrome = projectionState.chrome;
  const archiveTargets = createMemo(() => {
    const snapshot = chrome();
    if (snapshot?.provider_kind !== "Archive") return [];
    return snapshot.breadcrumbs.slice().reverse()
      .filter(crumb => /\.(?:tar(?:\.(?:gz|xz|zst|bz2))?|tgz|txz|tzst|tbz2|iso)$/i.test(crumb.label))
      .map(crumb => crumb.target);
  }, [], { equals: (a, b) => a.length === b.length && a.every((path, index) => path === b[index]) });
  const savedFolder = () => chrome()?.saved_folder;
  const savedName = () => { const saved = savedFolder(); return saved?.kind === "saved" ? saved.name : null; };
  const favoritesLabel = () => `Favorites for ${props.side} pane` + (savedName() != null
    ? `, current folder saved as ${savedName()}`
    : savedFolder()?.kind === "unavailable" ? ", saved state unavailable" : "");
  const favoritesTitle = () => {
    const saved = savedFolder();
    let text = "Open Favorites for this pane" + (props.favoritesPickerBinding ? ` (${props.favoritesPickerBinding})` : "");
    if (saved?.kind === "unavailable") text += ` — Saved state unavailable: ${saved.diagnostic}`;
    if (saved?.kind === "saved") {
      text += ` — ${saved.name}${saved.group ? ` (${saved.group})` : ""}`;
      if (saved.other_names.length) text += `; also ${saved.other_names.join(", ")}`;
      const remaining = saved.other_count - saved.other_names.length;
      if (remaining > 0) text += `; ${remaining} more`;
    }
    return text;
  };
  const held = projectionState.held;
  /** Sort, quick filter and selection are off while the tab shows find results (4.5). */
  const fedPane = () => isFedPane(chrome());
  /**
   * Every submitted search root a fed pane's rows are named relative to; null
   * when not fed. A core that predates `roots` reports only the first root.
   */
  const fedHitRoots = (): readonly string[] | null => {
    if (!fedPane()) return null;
    const info = chrome()?.find_results;
    return info?.roots != null && info.roots.length > 0 ? info.roots : [info?.root ?? ""];
  };
  const [failure, setFailure] = createSignal<string | null>(null);
  const draft = projectionState.draft;
  const [filterOpen, setFilterOpen] = createSignal(false);
  // A fed pane's rows are not filtered: its folder's filter row stays closed
  // (and the field empty) until Close results brings the folder back.
  const filterExpanded = () => !fedPane() && (filterOpen() || draft().length > 0);
  const [statusMessage, setStatusMessage] = createSignal("");
  const [announcementCount, setAnnouncementCount] = createSignal(0);
  const capacityRevision = () => props.capacityRevision ?? 0;
  const [settledCapacityRevision, setSettledCapacityRevision] = createSignal(capacityRevision());
  /**
   * Vertical offset (px, within `.panel__listing-viewport`) of the edited row,
   * or `null` when no inline error is showing. See `measureRenameError`.
   */
  const [renameErrorTop, setRenameErrorTop] = createSignal<number | null>(null);

  let scroller: HTMLDivElement | undefined;
  let filterInput: HTMLInputElement | undefined;
  let forwardingFilterNav = false;
  const [scrollbarWidth, setScrollbarWidth] = createSignal(0);
  const syncScrollerBox = () => {
    if (scroller == null) return;
    // Read both widths before mutating reactive styles so updating
    // `--panel-scrollbar-width` never forces a synchronous layout on the next read.
    const offsetWidth = scroller.offsetWidth;
    const clientWidth = scroller.clientWidth;
    setScrollbarWidth(Math.max(0, offsetWidth - clientWidth));
    setScrollerWidth(clientWidth);
  };

  // UX-09: the breadcrumb bar keeps the current folder visible by collapsing
  // leading ancestors into "…", and turns into an editable path (Ctrl+L, or a
  // click on its empty space).
  let crumbNav: HTMLElement | undefined;
  let crumbMore: HTMLButtonElement | undefined;
  let crumbMenu: HTMLDivElement | undefined;
  let pathInput: HTMLInputElement | undefined;
  const [hiddenCrumbs, setHiddenCrumbs] = createSignal(0);
  const [crumbMenuOpen, setCrumbMenuOpen] = createSignal(false);
  const [pathEdit, setPathEdit] = createSignal<{ text: string; error: string | null; busy: boolean } | null>(null);
  /** Measure outside any reactive batch, so each try reaches the DOM at once. */
  function fitBreadcrumbs() {
    const nav = crumbNav;
    if (nav == null || nav.hidden) return;
    const count = chrome()?.breadcrumbs.length ?? 0;
    const hidden = fitHiddenCrumbs(count, (tryHidden) => {
      setHiddenCrumbs(tryHidden);
      // The current folder may shrink, so it absorbs overflow the nav itself
      // never reports: it must fit unclipped too.
      const current = nav.querySelector<HTMLElement>('[aria-current="location"]');
      return nav.scrollWidth <= nav.clientWidth && (current == null || current.scrollWidth <= current.clientWidth);
    });
    setHiddenCrumbs(hidden);
    if (hidden === 0) setCrumbMenuOpen(false);
  }
  // By content: every refresh brings a new list, and measuring lays out the page.
  const crumbText = createMemo(() => JSON.stringify(chrome()?.breadcrumbs));
  const fedPaneMemo = createMemo(() => fedPane());
  const pathEditClosed = createMemo(() => pathEdit() == null);
  createEffect(on([crumbText, fedPaneMemo, pathEditClosed], () => queueMicrotask(fitBreadcrumbs)));
  /** The nav mounts with the chrome; a narrower or wider pane re-fits it. */
  function attachCrumbNav(nav: HTMLElement) {
    crumbNav = nav;
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => fitBreadcrumbs());
    observer.observe(nav);
    onCleanup(() => observer.disconnect());
  }
  const hiddenCrumbItems = () => (chrome()?.breadcrumbs ?? []).slice(1, hiddenCrumbs() + 1);
  function crumbMenuItems(): HTMLButtonElement[] {
    return [...(crumbMenu?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? [])];
  }
  function openCrumbMenu(focus: "first" | "last" = "first") {
    setCrumbMenuOpen(true);
    queueMicrotask(() => {
      const items = crumbMenuItems();
      (focus === "first" ? items[0] : items.at(-1))?.focus();
    });
  }
  function closeCrumbMenu(refocus: boolean) {
    setCrumbMenuOpen(false);
    if (refocus) crumbMore?.focus();
  }
  function handleCrumbMenuKey(event: KeyboardEvent) {
    const items = crumbMenuItems();
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") claimPaneKey(event);
      closeCrumbMenu(event.key === "Escape");
      return;
    }
    const next = crumbMenuStep(event.key, at, items.length);
    if (next == null) return;
    claimPaneKey(event);
    items[next]?.focus();
  }
  function handleCrumbMoreKey(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      claimPaneKey(event);
      openCrumbMenu(event.key === "ArrowDown" ? "first" : "last");
    }
  }
  function openPathEditor() {
    const path = chrome()?.path;
    if (path == null) return;
    setCrumbMenuOpen(false);
    setPathEdit({ text: displayPath(path), error: null, busy: false });
    queueMicrotask(() => {
      pathInput?.focus();
      pathInput?.select();
    });
  }
  function closePathEditor() {
    setPathEdit(null);
    scroller?.focus();
  }
  /** Enter: the typed path (native `C:\…` or logical `/C/…`) opens through core's folder resolver. */
  async function submitPathEdit() {
    const edit = pathEdit();
    const text = edit?.text.trim() ?? "";
    if (edit == null || edit.busy) return;
    if (text === "") {
      setPathEdit({ ...edit, error: "Enter a folder path" });
      return;
    }
    setPathEdit({ ...edit, busy: true, error: null });
    try {
      const context = await captureFolderContext(props.side);
      await openFolder({ intent: `path-bar-${crypto.randomUUID()}`, context, destination: { path: text }, mode: "current" });
      if (pathEdit() != null) closePathEditor();
    } catch (error) {
      const current = pathEdit();
      if (current != null) {
        setPathEdit({ ...current, busy: false, error: error instanceof Error ? error.message : String(error) });
        queueMicrotask(() => pathInput?.focus());
      }
    }
  }
  function handlePathKey(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape") {
      claimPaneKey(event);
      closePathEditor();
    } else if (event.key === "Enter") {
      claimPaneKey(event);
      void submitPathEdit();
    }
  }
  function focusFilter(seed?: string) {
    if (isFedPane(chrome())) return;
    setFilterOpen(true);
    if (seed !== undefined) {
      projectionState.editDraft(seed);
      void applyFilter(seed);
    }
    const applyFocus = () => {
      if (!filterInput) return;
      filterInput.focus();
      if (seed !== undefined) filterInput.setSelectionRange(seed.length, seed.length);
    };
    applyFocus();
    queueMicrotask(applyFocus);
  }
  // UX-13: an empty filter bar the user left open does not follow the pane
  // into another folder.
  createEffect(on(() => chrome()?.path, () => {
    if (draft().length === 0 && document.activeElement !== filterInput) setFilterOpen(false);
  }, { defer: true }));
  const status = createStatusController(setStatusMessage);
  // The acceptance run needs a scroller to drive and a row count to check.
  // Registration is a no-op unless the run turned instrumentation on.
  const publish = () => registerPanel(() => scroller, () => rows().length);

  /** A row's rendered height: the token, or a whole tile in Thumbnails view. */
  const rowHeight = () => tile()?.heightPx ?? rowToken();
  function currentViewport() {
    return {
      heightPx: scroller?.clientHeight ?? 0,
      scrollTopPx: scroller?.scrollTop ?? 0,
      rowHeightPx: rowHeight(),
      columns: gridColumns(),
      sections: sections(),
    };
  }

  const sortOrchestrator = createFilePanelSortOrchestrator({
    queryCore: query,
    commandGateway: props.commandGateway,
    pane: () => props.side,
    tab: () => props.tab,
    refreshWorkspace: props.refreshWorkspace,
    chrome,
    window: window_,
    publish: (projection, request, chromeFresh) => {
      projectionState.publish(projection.tab, projection.chrome, projection.window, request, chromeFresh);
      setFailure(null);
    },
    onAddressedPublished: () => {
      void props.refreshWorkspace().catch(() => {});
    },
    publishChrome: (tab, nextChrome) => projectionState.publishChrome(tab, nextChrome),
    resolveFullWindow: (total) => firstScreenFor(glideViewport(), total),
    fail: setFailure,
    recordRoundtrip,
  });
  onCleanup(() => sortOrchestrator.dispose());
  onMount(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void onFavoritesInvalidated(() => {
      if (alive) void sortOrchestrator.refreshChrome();
    }).then((stop) => { if (alive) unlisten = stop; else stop(); });
    onCleanup(() => { alive = false; unlisten?.(); });
  });

  // Keyboard glide: where cursor movement wants the viewport. The scroll
  // itself only goes as far as the rows already drawn — scrolling ahead of
  // them is what flashed the pane blank under held PgUp/PgDn — and each
  // landed window carries it further. Window fetches aim at the target.
  let glideTargetPx: number | null = null;
  let glideDirection: 1 | -1 | undefined;
  function glideViewport() {
    const viewport = currentViewport();
    return glideTargetPx == null ? viewport : { ...viewport, scrollTopPx: glideTargetPx };
  }
  function continueGlide() {
    if (glideTargetPx == null || scroller == null) return;
    const viewport = currentViewport();
    const next = scrollTopWithinRows(glideTargetPx, viewport, held(), rows().length);
    if (next !== viewport.scrollTopPx) scroller.scrollTop = next;
    if (next === glideTargetPx) glideTargetPx = null;
  }
  function glideTo(targetPx: number, direction?: 1 | -1) {
    glideTargetPx = targetPx;
    glideDirection = direction;
    continueGlide();
    void fetchWindow(false, direction);
  }
  // While paging is under way every refetch keeps its direction. A symmetric
  // window (post-command refresh, scroll event) sized for where the view had
  // been used to replace the directional one and leave the next page blank.
  const activePagingDirection = () =>
    glideTargetPx != null || untrack(preview) != null ? glideDirection : undefined;

  // Single-flight with a trailing rerun. Under key auto-repeat every press
  // used to START a new bounded fetch, and the orchestrator's latest-wins
  // guard then discarded every response that landed while a newer request
  // existed — so while presses kept coming NOTHING published, the held rows
  // froze, and the pane went blank as the view glided away. One fetch in
  // flight plus one queued rerun (re-reading the viewport when it runs)
  // publishes every round trip instead.
  let windowFetchActive = false;
  let windowFetchQueued = false;
  let windowFetchQueuedForce = false;
  let windowFetchQueuedDirection: 1 | -1 | undefined;
  let lastObservedTab = props.tab;
  let lastObservedChrome = props.chromeIdentity;
  let lastObservedRevision = props.revision;
  let lastObservedTotal = props.total;
  let bypassNavigationDedupe = false;
  const isProjectionSettled = () => sortOrchestrator.isSettled();
  const forceExplicitWindowRefresh = () => {
    bypassNavigationDedupe = true;
    try {
      void fetchWindow(true);
    } finally {
      bypassNavigationDedupe = false;
    }
  };
  async function fetchWindow(force = false, pagingDirection = activePagingDirection()) {
    const tab = props.tab;
    const chromeId = props.chromeIdentity;
    const revision = props.revision;
    const total = props.total;
    const navigationChanged = tab !== lastObservedTab || chromeId !== lastObservedChrome;
    const revisionMoved = revision !== lastObservedRevision;
    const totalMoved = total !== lastObservedTotal;
    lastObservedTab = tab;
    lastObservedChrome = chromeId;
    lastObservedRevision = revision;
    lastObservedTotal = total;
    // When Workspace updates tab/chromeIdentity and total in the same snapshot,
    // the tab/chrome effect already launched a full projection; skip only that
    // duplicate total-triggered ListWindow while the projection is in flight.
    // Explicit forced refreshes (file_colors_recheck_at, settings/density,
    // layout/grid changes, evicted thumbnails) and revision bumps
    // (ListingInvalidated, FileColorsChanged) always run.
    if (
      force
      && !bypassNavigationDedupe
      && navigationChanged
      && totalMoved
      && !revisionMoved
      && !isProjectionSettled()
    ) {
      return;
    }
    const readingProbe = initialReading() && window_() != null;
    if (!force && !readingProbe) {
      const viewport = glideViewport();
      const needsWindow = pagingDirection == null
        ? needsRefetch(viewport, listingTotal(), held())
        : needsPagePrefetch(viewport, listingTotal(), held(), pagingDirection);
      if (!needsWindow) return;
    }
    if (windowFetchActive) {
      windowFetchQueued = true;
      windowFetchQueuedForce ||= force;
      if (pagingDirection != null) windowFetchQueuedDirection = pagingDirection;
      return;
    }
    windowFetchActive = true;
    let direction = pagingDirection;
    try {
      do {
        windowFetchQueued = false;
        // Shadowed on purpose: the trailing rerun must see where the view
        // is NOW, not where it was when the fetch was first requested.
        let request;
        if (initialReading() && window_() != null) {
          request = { offset: 0, len: 0 };
        } else {
          const viewport = glideViewport();
          request = direction == null
            ? windowFor(viewport, listingTotal())
            : pageWindowFor(viewport, listingTotal(), direction);
        }
        direction = undefined;
        await sortOrchestrator.fetchWindow(request);
        if (windowFetchQueued) {
          const queuedViewport = glideViewport();
          const queuedDirection = windowFetchQueuedDirection;
          const stillNeeded = windowFetchQueuedForce || (queuedDirection == null
            ? needsRefetch(queuedViewport, listingTotal(), held())
            : needsPagePrefetch(
                queuedViewport,
                listingTotal(),
                held(),
                queuedDirection,
              ));
          windowFetchQueuedForce = false;
          windowFetchQueuedDirection = undefined;
          if (stillNeeded) {
            direction = queuedDirection;
          } else {
            windowFetchQueued = false;
          }
        }
      } while (windowFetchQueued);
    } finally {
      windowFetchActive = false;
    }
  }

  // A tab load owns the initial chrome/window pair. Listing invalidations and
  // streaming totals use only the bounded window hot path.
  //
  // `tabIdentity` is a memo, not `() => props.tab` directly: props re-read
  // through each new Workspace snapshot object, so a bare accessor re-fires
  // this effect on EVERY workspace refetch — one full initial projection
  // per pane per refetch, and each of those resets the quick-filter draft
  // (in a churning directory that wiped what the user was typing). The
  // memo's equality check confines the effect to real tab changes.
  const tabIdentity = createMemo(() => props.tab);
  createEffect(on(tabIdentity, () =>
    void sortOrchestrator.initial(firstScreenFor(currentViewport(), props.total))));
  // Navigation, chord-driven sorts, and find feeds change the tab's chrome
  // WITHOUT changing the tab id — before the memo above, the effect-refire
  // storm refreshed chrome by accident; this is that dependency made
  // explicit. Memoized the same way, so a workspace refetch that changed
  // nothing fetches nothing. Deferred: mount belongs to `initial`.
  const chromeIdentity = createMemo(() => props.chromeIdentity);
  createEffect(on(chromeIdentity, (identity) => {
    // Skip duplicate full projection when the already-published chrome for this
    // tab matches the incoming Workspace chromeIdentity AND no older sequenced
    // fetch is still in flight (prevents A->B->A from letting B's in-flight
    // fetch overwrite A).
    const matchesSettled = () => {
      const current = chrome();
      return (
        current != null
        && owningTab() === props.tab
        && current.listing_kind !== "find_results"
        && sortOrchestrator.isSettled()
        && paneChromeIdentity(current, 0) === identity
      );
    };
    if (matchesSettled()) return;
    if (
      sortOrchestrator.deferIfTransitionInFlight(() => {
        if (chromeIdentity() !== identity || matchesSettled()) return;
        void sortOrchestrator.fetch(firstScreenFor(currentViewport(), listingTotal()));
      })
    ) {
      return;
    }
    void sortOrchestrator.fetch(firstScreenFor(currentViewport(), listingTotal()));
  }, { defer: true }));
  // A folder opens with only the rows on screen; the overscan follows once
  // they are painted.
  createEffect(on(window_, () => {
    if (initialReading() || rows().length >= listingTotal()) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const frame = requestAnimationFrame(() => {
      timer = setTimeout(() => void fetchWindow());
    });
    onCleanup(() => {
      cancelAnimationFrame(frame);
      if (timer !== undefined) clearTimeout(timer);
    });
  }, { defer: true }));
  createEffect(on([tabIdentity, chromeIdentity, window_], ([, , window], previous) => {
    // Navigation also invalidates a deadline when the previous rows are
    // still visible while the next window is in flight.
    const deadline = window?.file_colors_recheck_at;
    if (deadline == null || window === previous?.[2]) return;

    const due = Math.max(Date.now() + 60_000, deadline * 1000);
    let timer: ReturnType<typeof setTimeout>;
    function schedule() {
      // Web timers take a signed 32-bit delay. Long age rules can exceed it.
      timer = setTimeout(() => {
        if (Date.now() < due) schedule();
        else forceExplicitWindowRefresh();
      }, Math.min(due - Date.now(), 2_147_483_647));
    }
    schedule();
    onCleanup(() => clearTimeout(timer));
  }));
  createFilePanelForcedRefreshEffect(() => props.revision, () => props.total, () => void fetchWindow(true));
  createEffect(on(capacityRevision, async (revision) => {
    try {
      await sortOrchestrator.refreshChrome();
    } finally {
      if (capacityRevision() === revision) setSettledCapacityRevision(revision);
    }
  }, { defer: true }));

  // Reveal only a new core cursor/listing identity. Repeated bounded windows
  // preserve manual scroll; a real null cursor invalidates the comparison;
  // and transient tab gaps wait for their next atomic chrome/window pair.
  let lastCursorProjection: CursorRevealIdentity | undefined;
  createEffect(() => {
    if (scroller == null) return;
    const previous = lastCursorProjection;
    const decision = decideCursorReveal(lastCursorProjection, owningTab(), chrome(), window_());
    lastCursorProjection = decision.next;
    const cursorIndex = decision.revealCursorIndex;
    if (cursorIndex == null) return;
    // Within one listing, a landing the keyboard preview accounts for is
    // behind the display; revealing it scrolled the pane back mid-glide.
    const sameListing = previous != null && decision.next != null
      && sameListingIdentity(previous, decision.next);
    if (sameListing && previewAccountsFor(untrack(preview), cursorIndex)) return;

    const viewport = currentViewport();
    const next = scrollTopToRevealCursor(cursorIndex, viewport, listingTotal());
    if (sameListing && glideTargetPx != null) {
      glideTo(next);
    } else if (next !== viewport.scrollTopPx) {
      scroller.scrollTop = next;
      void fetchWindow();
    }
  });
  // Each landed window carries a pending glide onto its rows, in the same
  // flush that drew them, so no frame shows the scroll ahead of the rows.
  createEffect(on(window_, continueGlide, { defer: true }));
  // A new tab or listing starts from its own reveal, never an old target.
  createEffect(on([tabIdentity, chromeIdentity], () => {
    glideTargetPx = null;
  }, { defer: true }));

  const initialReading = () => !fedPane()
    && panelWorkingIndicator(panelState(failure(), window_()))
    && (window_() == null || window_()?.initial_read_count != null);
  const initialReadCount = () => window_()?.initial_read_count ?? 0;
  const initialReadCopy = () => `${initialReadCount().toLocaleString()} ${initialReadCount() === 1 ? "entry" : "entries"} read`;
  const rows = () => initialReading() ? [] : window_()?.rows ?? [];
  // The row the shell's inline rename editor is open on. Composed here, from
  // this pane's tab and the window's listing identity, so the markup below can
  // decide per row through `isRenameRow` rather than trusting an index.
  const renameTarget = (index: number, row: Row): RenameTarget => ({
    index,
    generation: window_()?.generation ?? 0,
    source_id: window_()?.source_id ?? 0,
    pane: props.side,
    tab: props.tab,
    name: row.name,
    is_dir: row.is_dir,
    // Core's object token travels with the row it was read for; the shell
    // captures it when the editor opens and hands it back for validation.
    entry_token: row.entry_token ?? undefined,
    // The parent entry is never renamable; the shell's one gateway refuses it.
    ...(row.is_parent === true ? { is_parent: true } : {}),
  });
  /**
   * Whether this row renders the editor.
   *
   * The comparison is on the captured identity's *stable* fields: the rendered
   * position, the listing source, and the pane/tab. The listing generation is
   * deliberately taken from the captured target rather than the window, because
   * reconciliation re-binds the draft to a confirmed row under a newer
   * generation — comparing the window's generation would unmount the editor the
   * moment core confirmed continuity, which is exactly the opposite of
   * reattaching.
   */
  const renamingThisRow = (index: number, row: Row) => {
    const captured = props.renaming?.target;
    if (captured == null) return false;
    return isRenameRow(captured, {
      ...renameTarget(index, row),
      generation: captured.generation,
    });
  };
  /**
   * The inline error's copy, or `null` when there is nothing to show.
   *
   * A plain accessor rather than a `<Show>` callback so the banner below is a
   * single element whose `ref` runs once: the measurement it performs reads
   * layout, and a Solid keyed callback child would re-create the node on every
   * error change for no benefit.
   */
  const renameErrorCopy = () => (props.renaming == null ? null : props.renaming.error);

  /**
   * Anchor the inline rename error to the edited row.
   *
   * Review round 1, finding 1: the error used to render INSIDE the row, one
   * row-height below it (`top: 100%`), where `.row`'s `contain: layout paint`
   * clipped it away — invisible to a sighted user while `toBeVisible()` still
   * passed. It therefore lives at the viewport level (outside every clipped
   * subtree) and is positioned here, from the row's own geometry, so it still
   * reads as that row's error.
   *
   * Runs as an EFFECT, not from the banner's `ref`. A `ref` runs once, when the
   * element is created — and at that instant `<Index>` has not yet written the
   * edited row's `data-rename-row` (it lands in the same commit), so the
   * measurement would find no row and park the banner `visibility: hidden`
   * forever. The effect re-runs whenever the error, the window rows or the
   * captured target change, which is exactly when the answer can change; the
   * banner element is looked up by id because the viewport element it is
   * positioned against is a static ancestor.
   */
  const measureRenameError = () => {
    const captured = props.renaming?.target;
    const rows = window_()?.rows;
    if (captured == null || scroller == null || rows == null) {
      setRenameErrorTop(null);
      return;
    }
    const row = scroller.querySelector<HTMLElement>(
      `.row[data-rename-row="${captured.index}"]`,
    );
    const banner = document.getElementById(inlineRenameTestId(props.side).error);
    const viewport = banner?.parentElement;
    if (row == null || viewport == null) {
      setRenameErrorTop(null);
      return;
    }
    setRenameErrorTop(row.getBoundingClientRect().bottom - viewport.getBoundingClientRect().top);
  };
  createEffect(measureRenameError);

  /**
   * Report an *unmounted* editor while the shell still believes its draft is
   * live: that is scrolling having recycled the captured row out of the
   * rendered window. Reported instead of intercepting the scroller's own
   * handler, which the chrome-wiring audit pins to `fetchWindow` alone.
   */
  createEffect(() => {
    if (props.renaming == null) return;
    const selector = `[data-testid="${inlineRenameTestId(props.side).input}"]`;
    // The editor is not necessarily in the DOM the instant the shell's draft
    // goes live: opening or Resuming may need this pane to scroll the captured
    // row back into the window first. Only an editor that was *seen* and then
    // left is the scroll-recycle this reports; an editor that has not appeared
    // yet is a reveal in flight.
    let editorSeen = document.querySelector(selector) != null;
    const observer = new MutationObserver(() => {
      const input = document.querySelector<HTMLInputElement>(selector);
      if (input == null) {
        if (editorSeen) props.onRenameEditorUnmounted?.();
        return;
      }
      editorSeen = true;
      // The virtual window moves row nodes as it re-slices; a move detaches and
      // reattaches the node, which blurs an input that was already focused. A
      // live draft means this editor is the shell's one editor, so focus comes
      // back to it when nothing else holds it.
      if (document.activeElement === document.body) input.focus();
    });
    observer.observe(document.body, { childList: true, subtree: true });
    onCleanup(() => observer.disconnect());
  });

  /**
   * Publish this panel's row resolver and row revealer for its pane and tab.
   *
   * The shell needs a captured row identity for a row it did not click — the
   * one a context menu was invoked on — and only this panel holds the rendered
   * window that identity is made of. Registering a resolver keeps the shell
   * from re-deriving an identity out of a listing it does not render.
   *
   * The revealer is the same seam in the other direction: opening an editor and
   * Resuming one both need the listing moved so the captured row is inside the
   * rendered window, and the panel is the only owner of that scroller. It is
   * deliberately the *shell's* call — a live draft must not drag the listing
   * back when the user scrolls it away, because that scroll is the suspend the
   * spec asks for.
   */
  createEffect(() => {
    const publisher = props.registerRenameRowResolver;
    if (publisher == null) return;
    const resolve = (index: number): RenameTarget | null => {
      const rendered = window_();
      if (rendered == null) return null;
      const row = rowAtListingIndex(rendered.rows, held()?.offset ?? 0, index);
      return row == null ? null : renameTarget(index, row);
    };
    onCleanup(publisher(props.side, props.tab, resolve, revealListingIndex));
  });

  /**
   * Where a drop at window point (x, y) lands (`pane-mouse-actions`): the row
   * node under the pointer is checked against the window rendered right now,
   * so a recycled node never lends a stale identity to the drop.
   */
  createEffect(() => {
    const publisher = props.registerDropTargetResolver;
    if (publisher == null) return;
    const resolve: DropTargetResolver = (folder, x, y) => {
      const rendered = window_();
      const element = document.elementFromPoint(x, y);
      const hovered = element != null && scroller?.contains(element) ? hoveredRowAt(element, props.side) : null;
      return dropDestination(folder, rendered == null ? null : {
        source_id: rendered.source_id,
        generation: rendered.generation,
        rowAt: (index) => rowAtListingIndex(rendered.rows, held()?.offset ?? 0, index),
      }, hovered);
    };
    onCleanup(publisher(props.side, props.tab, resolve));
  });

  /**
   * What this pane shows for the drag's target, read against the window
   * rendered right now. The row index is its own memo so a pointer move that
   * keeps the same row does not re-run every row's class binding.
   */
  const dropPresentation = createMemo(() => {
    const rendered = window_();
    return dropTargetPresentation(props.dropTarget ?? null, {
      pane: props.side,
      tab: props.tab,
      source_id: rendered?.source_id,
      generation: rendered?.generation ?? 0,
      folderPath: chrome()?.path ?? null,
      rowAt: (index) => rowAtListingIndex(rows(), held()?.offset ?? 0, index),
    });
  });
  const dropTargetRow = createMemo(() => dropPresentation()?.rowIndex ?? null);

  /**
   * Scroll the listing so the entry at `index` is inside the rendered window.
   *
   * The same minimum-movement arithmetic the cursor reveal uses, on the pane's
   * own scroller: a draft whose row scrolled away cannot come back until the
   * listing moves, and the panel is the only place that owns the scroller. The
   * fetch is what actually brings the row into `rows()`.
   */
  function revealListingIndex(index: number) {
    if (scroller == null) return;
    // A row this pane is already rendering needs no reveal, and must not be
    // nudged by one: the scroller stays still for a visible row (that is what
    // `scrollTopToRevealCursor`'s safe region is for), and a move here would
    // recycle the row — and its editor — for nothing, which reads to the draft
    // as "the rows moved".
    if (rowAtListingIndex(rows(), held()?.offset ?? 0, index) != null) return;
    const viewport = currentViewport();
    const next = scrollTopToRevealCursor(index, viewport, listingTotal());
    if (next !== viewport.scrollTopPx) {
      scroller.scrollTop = next;
    }
    void fetchWindow();
  }

  /**
   * Report the row the listing currently holds at the captured draft index.
   *
   * The rendered window is the panel's own state, so this fires on whatever
   * moved it — a watch-driven re-read, a sort, a filter, a rescan. The shell
   * decides what it means; this only says what is there now.
   *
   * The captured index is an **absolute listing index** and the window is a
   * bounded slice from `held().offset`, so it is addressed through
   * {@link addressListingRow} rather than read out of the slice. An index the
   * window does not hold is no evidence at all — reporting it as `null` used to
   * suspend a draft whose row had merely been scrolled away — so a `reveal` is
   * reported as nothing at all and the shell's own reveal call is what moves
   * the listing back.
   *
   * Only the pane and tab that own the draft report (UX-08): every panel
   * receives the one draft, and another pane's `null` at the captured index
   * would read as "the row is gone".
   */
  createEffect(() => {
    if (props.renaming == null) return;
    const captured = props.renaming.target;
    if (captured.pane !== props.side || captured.tab !== props.tab) return;
    const rendered = window_();
    if (rendered == null || rendered.generation === 0) {
      props.onRenameRowResolved?.(null);
      return;
    }
    const address = addressListingRow(
      rendered.rows,
      held()?.offset ?? 0,
      captured.index,
      listingTotal(),
    );
    if (address.kind === "reveal") {
      return;
    }
    props.onRenameRowResolved?.(
      address.kind === "missing" ? null : renameTarget(captured.index, address.row),
    );
  });

  /**
   * Report the cursor row's captured identity to the shell.
   *
   * The shell needs it to open the inline editor from a chord or the context
   * menu, and only this panel holds the rendered window that identity comes
   * from — the cursor index plus the listing generation/source pair. Reported
   * only when the row is actually in the rendered window, so the shell never
   * captures an identity this pane cannot address.
   */
  let lastReportedCursorRow = "";
  createEffect(() => {
    const rendered = window_();
    const index = rendered?.cursor_index;
    if (rendered == null || index == null) return;
    const row = rowAtListingIndex(rendered.rows, held()?.offset ?? 0, index);
    if (row == null) return;
    const target = renameTarget(index, row);
    const signature = `${target.index}\u0000${target.generation}\u0000${target.source_id}\u0000${target.pane}\u0000${target.tab}\u0000${target.name}`;
    if (signature === lastReportedCursorRow) return;
    lastReportedCursorRow = signature;
    props.onCursorRow(target);
  });
  const [iconPaths, setIconPaths] = createSignal<ReadonlyMap<string, FileTypeArt>>(new Map());
  const fileIcons = createFileTypeIcons({ publish: setIconPaths });
  createEffect(() => {
    const win = window_();
    const ch = chrome();
    const localDirectory = (ch?.provider_kind === "Local" || ch?.provider_kind === "System") && ch.listing_kind !== "find_results";
    fileIcons.setWindow(
      `${props.tab}:${props.chromeIdentity}:${win?.generation ?? ""}`,
      rows(),
      win && localDirectory && icons().native_app_icons
        ? { tab: props.tab, generation: win.generation, scopeKey: props.chromeIdentity }
        : undefined,
      icons().file_icon_set === "system",
      rowIconDevicePx(),
    );
  });
  onCleanup(() => fileIcons.dispose());
  // Workspace total is only a bootstrap size. The first bounded response
  // replaces it for every rendered and requested listing decision. This is
  // the VIEW length: content plus the pinned parent row core emits for a
  // directory `nav.parent` can leave (`pane-parent-entry`). Indices the pane
  // sends back are view indices; the footer counts content only.
  const listingTotal = () => initialReading() ? 0 : viewLength(window_(), props.total);
  // Optimistic cursor preview (ADR-0079): while relative cursor steps are in
  // flight, this holds the chain of promised landings so held keys glide one
  // row per press instead of repainting in round-trip bursts. Render sugar
  // only — every action still resolves through core's authoritative
  // cursor_index; landed windows consume the chain's confirmations in
  // dispatch order (`reconcilePreview`).
  const [preview, setPreview] = createSignal<CursorPreview | null>(null);
  const [selectionPaint, setSelectionPaint] = createSignal(0);
  const selectionPreview = new SelectionPreview(() => setSelectionPaint(value => value + 1));
  const displayedCursorIndex = () => {
    selectionPaint();
    return selectionPreview.cursor ?? previewDisplayIndex(preview()) ?? window_()?.cursor_index ?? null;
  };
  const previewKey = (row: Row, index: number) => row.entry_token ?? `${index}:${row.name}`;
  const displayedSelected = (row: Row, index: number) => {
    selectionPaint();
    return !isParentRow(row) && selectionPreview.selected(previewKey(row,index),row.selected);
  };
  createEffect(() => {
    const window = window_(), context = window?.selection_context;
    if (!window || !context || initialReading() || fedPane()) { selectionPreview.invalidate(); return; }
    const offset = held()?.offset ?? 0;
    selectionPreview.observe({ source:window.source_id ?? 0, generation:window.generation, offset,
      total:viewLength(window,props.total), cursor:window.cursor_index ?? null,
      revision:context.revision, context:context.context_revision,
      rows:window.rows.map((row,index) => ({key:previewKey(row,offset+index),index:offset+index,parent:isParentRow(row),selected:row.selected})),
      range:context.range ? {anchor:context.range.anchor_index,additive:context.range.additive,baseline:context.range.baseline_selected} : undefined,
    });
  });
  function prepareSelection(intent: SelectionIntent) {
    const settled = selectionPreview.prepare(intent, displayedCursorIndex());
    if (settled) setPreview(null);
    return settled;
  }
  function sendPointer(index: number, modifiers: PointerModifiers, checkbox = false) {
    const intent: SelectionIntent = checkbox || modifiers.ctrl && !modifiers.shift ? {kind:"toggle",index}
      : modifiers.shift ? {kind:"range",index,additive:modifiers.ctrl,keyboard:false,deselect:modifiers.deselect}
      : {kind:"cursor",index};
    const settled = prepareSelection(intent);
    let done: Promise<void> = Promise.resolve();
    try {
      const result = checkbox ? props.onRowToggle(index) : props.onRowClick(index,modifiers);
      done = Promise.resolve(result).then(accepted => settled?.(accepted !== false), () => settled?.(false));
    } catch { settled?.(false); }
    scroller?.focus();
    return { previewed: settled != null, done };
  }
  function previewPointer(index: number, modifiers: PointerModifiers, checkbox = false) {
    return sendPointer(index, modifiers, checkbox).previewed;
  }
  const rightSelect = createRightButtonSelect({
    toggle: (index) => sendPointer(index, { ctrl: true, shift: false }).done,
    range: (index, deselect) => sendPointer(index, { ctrl: true, shift: true, deselect }).done,
    moveCursor: (index) => sendPointer(index, { ctrl: false, shift: false }).done,
  });
  // The row under the press, until the gesture acts on it. Marks go by
  // position, so a listing that moved meanwhile must not mark another file.
  let rightPress: { index: number; name: string } | null = null;
  function dropMovedRightPress() {
    const pressed = rightPress;
    rightPress = null;
    if (pressed != null && rows()[pressed.index - (held()?.offset ?? 0)]?.name !== pressed.name) rightSelect.cancel();
  }
  function releaseRightButton(event: MouseEvent) {
    if (event.button !== 2) return;
    dropMovedRightPress();
    rightSelect.release();
  }
  onMount(() => window.addEventListener("mouseup", releaseRightButton));
  onCleanup(() => {
    window.removeEventListener("mouseup", releaseRightButton);
    rightSelect.cancel();
  });
  // Cursor previews change at input rate. Row data changes only when a
  // bounded core window lands, so keep those object identities separate.
  const positioned = createMemo(() => placeRows(rows(), held()?.offset ?? 0, null));
  const [coreSelectionSummary, setCoreSelectionSummary] = createSignal<SelectionSummary | null>(null);
  const selectionRevision = createMemo(() =>
    window_()?.selection_context?.revision ?? (props.revision ?? 0),
  );
  // One summary query in flight per pane, plus one trailing: chrome identity
  // moves with every landed batch, and a query per batch sent ~150 of them
  // through the workspace lock while a 135k-entry folder streamed in.
  const refreshSelectionSummary = createSingleFlightTrailingRequest(async () => {
    const requested = props.tab;
    try {
      const result = await query({ SelectionSummary: { tab: props.tab } });
      if (props.tab !== requested) return;
      if ("SelectionSummary" in result) setCoreSelectionSummary(result.SelectionSummary);
    } catch {
      if (props.tab === requested) setCoreSelectionSummary(null);
    }
  });
  let lastSummaryTab: number | undefined;
  let lastSummaryRevision: number | undefined;
  createEffect(on(() => [props.tab, selectionRevision(), props.chromeIdentity, initialReading()] as const, ([tab, rev, , reading]) => {
    if (reading) return;
    const selectionMoved = tab !== lastSummaryTab || rev !== lastSummaryRevision;
    lastSummaryTab = tab;
    lastSummaryRevision = rev;
    // When nothing is selected in this pane, a listing-only chrome update
    // cannot create selected rows — skip the round-trip SelectionSummary IPC.
    if (!selectionMoved && coreSelectionSummary()?.selected_count === 0) {
      return;
    }
    refreshSelectionSummary();
  }));
  const selectionSummary = createMemo(() =>
    paneSelectionSummary({
      listingTotal: contentTotal(window_(), props.total),
      // A fed pane's summary is its marked hits; core answers it per tab
      // (UX-10), while the folder's own marks wait underneath.
      summary: coreSelectionSummary(),
    }),
  );
  const renderedCursorOptionId = () => {
    const cursor = displayedCursorIndex();
    const offset = held()?.offset ?? 0;
    return cursor != null && cursor >= offset && cursor < offset + rows().length
      ? rowOptionId(props.side, cursor)
      : undefined;
  };
  const state = () => panelState(failure(), window_());
  const initialReadStatus = () => {
    const progress = `Reading folder… ${initialReadCopy()}`;
    return state().kind === "slow" || state().kind === "stalled"
      ? panelStatus(state(), progress)
      : progress;
  };
  createEffect(() => {
    const changed = status.publish(initialReading()
      ? initialReadStatus()
      : panelStatus(state(), filterMatchStatus(chrome()?.filter ?? null, window_())));
    if (changed) {
      setAnnouncementCount(status.workCount());
    }
  });
  onMount(() => {
    onCleanup(registerFileSource(props.side, () => fileSourceOf(props.side, props.tab, window_()), initialReading));
    onCleanup(registerVisibleFileWindow(props.side, () => {
      const rendered = window_();
      const ch = chrome();
      if (rendered == null || ch == null || initialReading()) return null;
      const viewport = currentViewport();
      const rowPx = viewport.rowHeightPx > 0 ? viewport.rowHeightPx : rowHeight();
      const heldOffset = held()?.offset ?? 0;
      const perRow = gridColumns();
      const first = viewport.heightPx > 0
        ? Math.max(0, firstVisibleEntry(viewport))
        : heldOffset;
      const visible = viewport.heightPx > 0
        ? (Math.ceil(viewport.heightPx / rowPx) + 1) * perRow
        : Math.max(rendered.rows.length, 20);
      const total = listingTotal();
      const offset = total > 0 ? Math.min(first, Math.max(0, total - 1)) : 0;
      return {
        tab: props.tab,
        path: ch.path,
        generation: rendered.generation,
        git: rendered.git,
        heldOffset,
        offset,
        len: Math.max(1, Math.min(visible, 200)),
      };
    }));
    publish();
    // A resize keeps a visible cursor row visible and re-reads the window the
    // new height needs (`pane-mouse-actions`). The scroller's own size is the
    // source — window resizes, splitter drags and chrome growth all change it —
    // and a burst of notifications becomes one correction per animation frame.
    const viewportResize = createViewportResizeCorrection({
      measure: currentViewport,
      cursorIndex: displayedCursorIndex,
      total: listingTotal,
      setScrollTop: (px) => {
        if (scroller != null) scroller.scrollTop = px;
      },
      refreshWindow: () => void fetchWindow(),
      requestFrame: (run) => requestAnimationFrame(run),
      cancelFrame: (handle) => cancelAnimationFrame(handle),
    });
    const resizeObserver = new ResizeObserver(() => {
      syncScrollerBox();
      viewportResize.observe();
    });
    if (scroller != null) {
      syncScrollerBox();
      resizeObserver.observe(scroller);
    }
    onCleanup(() => {
      resizeObserver.disconnect();
      viewportResize.dispose();
    });
    // The chord resolver asks for this pane's page size on every
    // PgUp/PgDn — see `panel/viewports.ts` for why a registry and not a
    // signal. It is measured live, so the first page after a resize uses the
    // new capacity even before the coalesced correction has run.
    onCleanup(registerPageRows(props.side, () => viewportResize.pageRows()));
    onCleanup(registerVerticalStep(props.side, () => gridColumns()));
    onCleanup(registerSelectionPreview(props.side,(id,args,rows,discardQueued) => {
      if (discardQueued) selectionPreview.invalidate();
      const plain = selectionIntent(id,args,rows);
      // Only plain Compact arrows cross from one column to another.
      const intent = plain && "delta" in plain && plain.delta != null && gridColumns() > 1 &&
        /^(cursor\.(up|down)|select\.range_(up|down))$/.test(id)
        ? { ...plain, delta: plain.delta * gridColumns(), compactArrow: plain.kind === "step" && layout() === "compact" }
        : plain;
      if (!intent) { if (id.startsWith("select.")) selectionPreview.invalidate(); return null; }
      return prepareSelection(intent);
    }));
    onCleanup(
      registerPreviewStepper(props.side, {
        step: (delta, paging) => {
          if (scroller == null) return;
          const next = stepPreview(preview(), window_()?.cursor_index, listingTotal(), delta,
            layout() === "compact" && !paging);
          if (next === preview()) return;
          setPreview(next);
          const shown = previewDisplayIndex(next);
          if (shown == null) return;
          // Glide with the previewed row under the same minimum-movement
          // margins as an authoritative reveal; the overscan check keeps the
          // held window covering where we are heading.
          const target = scrollTopToRevealCursor(shown, glideViewport(), listingTotal());
          glideTo(target, paging ? (delta > 0 ? 1 : -1) : undefined);
        },
        absolute: (edge, discardQueued, inFlight) => {
          if (scroller == null) return;
          const next = absolutePreview(
            preview(),
            window_()?.cursor_index,
            listingTotal(),
            edge,
            discardQueued,
            inFlight,
          );
          if (next === preview()) return;
          setPreview(next);
          const shown = previewDisplayIndex(next);
          if (shown == null) return;
          glideTo(scrollTopToRevealCursor(shown, glideViewport(), listingTotal()));
        },
        discard: () => setPreview(null),
      }),
    );
    // Reconciliation: landed windows consume the chain's promised landings
    // in dispatch order — a promised index confirms progress and keeps the
    // rest, the chain's anchor confirms nothing, and any index the chain
    // never promised (click, sort, filter, navigation — another mover)
    // replaces the preview with authoritative truth.
    createEffect(() => {
      const authoritative = window_()?.cursor_index;
      const chain = preview();
      if (authoritative != null && chain != null) {
        setPreview(reconcilePreview(chain, authoritative));
      }
    });

    onCleanup(registerQuickFilter(props.side, () => ({ focus: focusFilter })));
    onCleanup(registerPathEdit(props.side, openPathEditor));
    // A density change re-picks the `--row-height` token; re-read it, restore
    // the cursor's one-row safe margin at the new geometry, and re-fetch the
    // window the new row count implies.
    const densityObserver = new MutationObserver(() => {
      const next = readRowHeightToken();
      if (next === rowToken()) return;
      setRowHeight(next);
      const cursorIndex = window_()?.cursor_index;
      if (cursorIndex != null && scroller != null) {
        scroller.scrollTop = scrollTopToRevealCursor(cursorIndex, currentViewport(), listingTotal());
      }
      forceExplicitWindowRefresh();
    });
    densityObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-density"],
    });
    onCleanup(() => densityObserver.disconnect());
  });

  const failureMessage = () => {
    const s = state();
    return s.kind === "failed" ? s.message : null;
  };
  const listingBusy = () => ["loading", "streaming", "slow", "stalled"].includes(state().kind);
  const emptyCopy = () => panelEmptyCopy(chrome()?.filter ?? null);
  const emptyState = () => (
    <div class="empty-state" style={{ top: window_()?.has_parent_entry ? `${rowHeight()}px` : "0" }}>
      <EmptyDirectoryIcon />
      <p class="empty-state__title">{emptyCopy().title}</p>
      <p class="empty-state__hint">{emptyCopy().hint}</p>
    </div>
  );
  const paneLabel = () => `${props.side === "left" ? "Left" : "Right"} pane`;
  const capacityPending = () => props.capacityPending || capacityRevision() !== settledCapacityRevision();
  const capacity = () => paneCapacityPresentation(chrome()?.capacity, capacityPending());
  const usageFooter = createMemo(() =>
    formatUsageFooterView(window_()?.usage, {
      volumeUsedBytes: capacity().usedBytes,
      isVolumeRoot: (chrome()?.breadcrumbs.length ?? 0) <= 1,
    }),
  );
  // Compared by what the buttons show, not by identity: bounded window
  // publishes repeat the same sort on every scroll step, and rebuilding the
  // header each time clamped the listing's scrollTop (`sameSortHeaders`).
  const headers = createMemo(() => {
    const snapshot = chrome();
    return snapshot == null ? [] : paneSortHeaders(snapshot);
  }, [], { equals: sameSortHeaders });

  /**
   * UX-23: drag a resizable column's left edge. The starting widths are the
   * header cells' rendered widths, so the first drag starts from whatever the
   * stylesheet's defaults currently resolve to. Mouse events with window
   * listeners, not pointer capture: this file deliberately has no pointer
   * handlers (the row drag's WebKit constraints, `FilePanel.dragDrop`).
   */
  let columnDrag: { column: ResizableColumn; startX: number; start: ColumnWidths; handle: HTMLElement } | null = null;
  const RESIZABLE: Partial<Record<VisibleSortKey, ResizableColumn>> = { Ext: "ext", Size: "size", Mtime: "modified" };
  function headerWidths(handle: HTMLElement): ColumnWidths | null {
    const header = handle.closest(".panel__sort");
    const width = (key: VisibleSortKey) =>
      header?.querySelector<HTMLElement>(`[data-testid="${paneSortTestId(props.side, key)}"]`)?.getBoundingClientRect().width;
    const ext = width("Ext"), size = width("Size"), modified = width("Mtime");
    return ext == null || size == null || modified == null ? null : { ext: Math.round(ext), size: Math.round(size), modified: Math.round(modified) };
  }
  function moveColumnDrag(move: MouseEvent) {
    if (columnDrag == null) return;
    props.onColumnWidthsPreview?.(resizedWidths(columnDrag.start, columnDrag.column, columnDrag.startX, move.clientX));
  }
  function endColumnDrag(up: MouseEvent) {
    const drag = columnDrag;
    if (drag == null) return;
    columnDrag = null;
    window.removeEventListener("mousemove", moveColumnDrag);
    window.removeEventListener("mouseup", endColumnDrag);
    delete drag.handle.dataset.dragging;
    const widths = resizedWidths(drag.start, drag.column, drag.startX, up.clientX);
    props.onColumnWidthsPreview?.(widths);
    props.onColumnWidthsComplete?.(widths);
  }
  function beginColumnDrag(down: MouseEvent, column: ResizableColumn) {
    if (down.button !== 0 || columnDrag != null) return;
    const handle = down.currentTarget as HTMLElement;
    const start = headerWidths(handle);
    if (start == null) return;
    // A press on the edge is a resize: no text selection, no sort button press.
    down.preventDefault();
    down.stopPropagation();
    columnDrag = { column, startX: down.clientX, start, handle };
    handle.dataset.dragging = "true";
    window.addEventListener("mousemove", moveColumnDrag);
    window.addEventListener("mouseup", endColumnDrag);
  }
  onCleanup(() => {
    window.removeEventListener("mousemove", moveColumnDrag);
    window.removeEventListener("mouseup", endColumnDrag);
  });

  function changeLayout(mode: PaneViewMode | "fold", args?: Record<string, string | boolean>) {
    scroller?.focus({ preventScroll: true });
    const sectionRequest = held() ?? windowFor(currentViewport(), listingTotal());
    void sortOrchestrator.chooseLayout(mode, sectionRequest, args).then(() => {
      // Folding may shrink the view to less than the old window offset.
      if (scroller) void fetchWindow();
    });
  }

  async function sortByHeader(key: VisibleSortKey) {
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    await sortOrchestrator.activate(key, request);
  }

  // Single-flight leading-edge commit with latest-wins trailing coalesce.
  // The first keystroke dispatches immediately (0 ms delay instead of waiting
  // behind a fixed debounce timer). Any additional keystrokes arriving while a
  // SetFilter round-trip is in flight coalesce into one trailing commit with
  // the latest pattern as soon as the active request resolves, so rapid typing
  // never builds a queue backlog.
  let filterInFlight = false;
  let filterPending = false;
  let filterPattern = "";
  let filterCommitPromise: Promise<Awaited<ReturnType<typeof sortOrchestrator.filter>>> | null = null;
  let filterWaiters: Array<(outcome: Awaited<ReturnType<typeof sortOrchestrator.filter>>) => void> = [];
  function applyFilter(pattern: string) {
    filterPattern = pattern;
    const settled = new Promise<Awaited<ReturnType<typeof sortOrchestrator.filter>>>((resolve) =>
      filterWaiters.push(resolve),
    );
    if (filterInFlight) {
      filterPending = true;
    } else {
      filterCommitPromise = commitFilter();
    }
    return settled;
  }

  function ensureFilterCommitted(
    pattern: string,
  ): Promise<Awaited<ReturnType<typeof sortOrchestrator.filter>>> {
    if (filterInFlight && !filterPending && filterPattern === pattern && filterCommitPromise != null) {
      return filterCommitPromise;
    }
    if (!filterInFlight && !filterPending && (chrome()?.filter ?? "") === pattern) {
      return Promise.resolve("published");
    }
    return applyFilter(pattern);
  }

  function commitFilter(): Promise<Awaited<ReturnType<typeof sortOrchestrator.filter>>> {
    filterInFlight = true;
    filterPending = false;
    const waiters = filterWaiters;
    filterWaiters = [];
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    const running = sortOrchestrator.filter(filterPattern, request).then((outcome) => {
      filterInFlight = false;
      if (filterPending) {
        const next = commitFilter();
        filterCommitPromise = next;
        return next.then((latest) => {
          for (const resolve of waiters) resolve(latest);
          return latest;
        });
      }
      filterCommitPromise = null;
      for (const resolve of waiters) resolve(outcome);
      return outcome;
    });
    filterCommitPromise = running;
    return running;
  }

  async function handleFilterKey(event: KeyboardEvent) {
    if (event.isComposing) return;
    const heldRightAltChar = quickFilterHeldRightAltChar(event, isRightAltPressed());
    if (heldRightAltChar != null) {
      claimPaneKey(event);
      const input = event.currentTarget as HTMLInputElement;
      const start = input.selectionStart ?? input.value.length;
      const end = input.selectionEnd ?? input.value.length;
      input.setRangeText(heldRightAltChar, start, end, "end");
      projectionState.editDraft(input.value);
      void applyFilter(input.value);
      return;
    }
    if (event.key === "Escape" && visibleFilterText(chrome(), draft()).length === 0) {
      // UX-13: Escape in an empty filter closes the bar and returns to rows.
      claimPaneKey(event);
      setFilterOpen(false);
      scroller?.focus();
      return;
    }
    if (!shouldForwardQuickFilterKey(event)) {
      await clearFilter(event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const tab = props.tab;
    const source = window_()?.source_id;
    const input = event.currentTarget as HTMLInputElement;
    const pattern = input.value;
    const caretStart = input.selectionStart;
    const caretEnd = input.selectionEnd;
    const keepFilterFocus = shouldKeepQuickFilterFocus(event);
    const outcome = await ensureFilterCommitted(pattern);
    if (
      outcome === "published" &&
      props.tab === tab &&
      window_()?.source_id === source &&
      document.activeElement === filterInput &&
      scroller
    ) {
      forwardingFilterNav = keepFilterFocus;
      try {
        scroller.focus();
        // Route navigation, activation (Enter), and file operations directly
        // through the focused list's normal keymap handling so Quick Filter
        // never blocks moving, opening, or acting on filtered entries.
        if (document.activeElement === scroller) {
          scroller.dispatchEvent(cloneForwardedKeyEvent(event));
        }
        // Keep focus in the filter box after moving/marking filtered rows so
        // the user can keep typing or backspacing to narrow results further.
        if (keepFilterFocus && filterInput && document.activeElement === scroller) {
          filterInput.focus();
          if (caretStart != null && caretEnd != null) {
            filterInput.setSelectionRange(caretStart, caretEnd);
          }
        }
      } finally {
        forwardingFilterNav = false;
      }
    }
  }

  function handleListKey(event: KeyboardEvent) {
    if (event.key === "Escape" && !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey) {
      // UX-13: empty filter bar, then Type-to-Jump, then filter, then marks.
      const action = paneEscapeAction({
        filterBarOpen: filterExpanded(),
        filterText: visibleFilterText(chrome(), draft()),
        jumpActive: Boolean(window_()?.quick_search?.prefix),
        selectedCount: coreSelectionSummary()?.selected_count ?? null,
        keepMarks: tcCompat().keep_marks === true,
      });
      if (action === "closeFilterBar" || action === "clearSelection") {
        claimPaneKey(event);
        if (action === "closeFilterBar") setFilterOpen(false);
        else props.onEscapeClearSelection?.();
        return;
      }
      if (action === "clearFilter") {
        // The bar would otherwise stay open, empty, once the filter clears.
        setFilterOpen(false);
        void clearFilter(event);
        return;
      }
      // "clearJump": the shell's filename-search route owns this Escape.
    }
    openKeyboardContextMenu(event);
  }

  async function clearFilter(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    projectionState.editDraft("");
    const outcome = await applyFilter("");
    if (outcome === "published") scroller?.focus();
  }

  /** This panel handled the key: no browser default, no shell chord. */
  function claimPaneKey(event: KeyboardEvent) {
    event.preventDefault();
    event.stopPropagation();
  }

  /**
   * Close results: return THIS tab (captured now, at the click) to its own
   * folder through `find.close_results` — never the tab's ✕, never a
   * search cancel, and no activation, so an inactive pane's close leaves the
   * active pane where it is.
   */
  const findResultsExit = createFindResultsExit({
    tab: () => props.tab,
    close: (tab) => sortOrchestrator.exitFindResults(
      tab,
      held() ?? windowFor(currentViewport(), listingTotal()),
      (intent) => closeFindResults(props.commandGateway, intent),
    ),
    closed: (tab, outcome) => props.onFindResultsClosed?.(tab, outcome),
    refused: () => restoreCloseResultsFocus(),
  });
  function closeResults() {
    return findResultsExit.close();
  }

  /**
   * After a refused Close results: the button was disabled while core
   * answered, which can drop focus. Give it back — to Close results while
   * the results still show, else to the rows — but only when focus was lost
   * (to the page, or it is still on the control); never steal it from where
   * the user moved on to.
   */
  function restoreCloseResultsFocus() {
    const control = document.querySelector<HTMLElement>(`[data-testid="pane-${props.side}-find-close"]`);
    const active = document.activeElement;
    if (active != null && active !== document.body && active !== control) return;
    if (control != null) control.focus();
    else scroller?.focus();
  }

  async function navigateBreadcrumb(target: string) {
    setCrumbMenuOpen(false);
    // UX-09: Windows has no folder at "/" — its root crumb offers the drives.
    if (target === "/" && pathHost() === "windows") {
      props.onDriveMenu();
      return;
    }
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    await sortOrchestrator.navigate(target, request);
  }

  async function refreshCurrentPane() {
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    await sortOrchestrator.refresh(request);
  }

  async function historyBackCurrentPane() {
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    await sortOrchestrator.historyBack(request);
  }

  async function cancelCurrentPaneListing() {
    const request = held() ?? windowFor(currentViewport(), listingTotal());
    await sortOrchestrator.cancel(request);
  }

  function openKeyboardContextMenu(event: KeyboardEvent) {
    const isShiftF10 = !(event.key !== "F10" || !event.shiftKey);
    const isMenuKey = event.key === "ContextMenu";
    if ((!isShiftF10 && !isMenuKey) || scroller == null) return;
    event.preventDefault();
    event.stopPropagation();
    const activeId = renderedCursorOptionId();
    const intent = deriveKeyboardContextMenuIntent({
      side: props.side,
      tab: props.tab,
      source: {pane:props.side,tab:props.tab,source_id:window_()?.source_id ?? 0,generation:window_()?.generation ?? 0,fallback_index:null},
      windowOffset: held()?.offset ?? 0,
      renderedRowCount: rows().length,
      cursorIndex: window_()?.cursor_index,
      origin: scroller,
      rowForIndex: () => activeId == null ? null : document.getElementById(activeId),
    });
    if (intent == null) return;
    const rowForCursor = rows()[intent.index - (held()?.offset ?? 0)];
    const isFile = rowForCursor != null && !rowForCursor.is_dir && !isParentRow(rowForCursor);
    if (isShiftF10 && event.ctrlKey && props.onSystemContextMenu != null) {
      if (props.defaultSystemContextMenu) {
        props.onContextMenu({ ...intent, invocation: "keyboard", isFile });
      } else {
        props.onSystemContextMenu({ ...intent, invocation: "keyboard", extendedVerbs: false, isFile });
      }
      return;
    }
    if (props.defaultSystemContextMenu && props.onSystemContextMenu != null) {
      props.onSystemContextMenu({ ...intent, invocation: "keyboard", extendedVerbs: false, isFile });
      return;
    }
    props.onContextMenu({ ...intent, invocation: "keyboard", isFile });
  }

  let rightPointerMenuIndex: number | null = null;
  /** Clicks on `..` after the second of a rapid series, not yet paired up. */
  let extraParentClicks = 0;

  function publishRowContextMenu(event: MouseEvent, index: number) {
    if (scroller == null) return;
    const row = rows()[index - (held()?.offset ?? 0)];
    props.onContextMenu({
      side: props.side,
      tab: props.tab,
      index,
      invocation: "pointer",
      isFile: row != null && !row.is_dir && !isParentRow(row),
      source: {pane:props.side,tab:props.tab,source_id:window_()?.source_id ?? 0,generation:window_()?.generation ?? 0,fallback_index:index},
      anchor: { x: event.clientX, y: event.clientY },
      origin: scroller,
    });
  }

  function pressRightSelect(event: MouseEvent, index: number) {
    const row = rows()[index - (held()?.offset ?? 0)];
    if (row == null || scroller == null) return;
    // Captured now: the menu must open for the pressed row, or be refused,
    // when the listing changes during the hold.
    const intent: ContextMenuIntent = {
      side: props.side,
      tab: props.tab,
      index,
      invocation: "pointer",
      extendedVerbs: false,
      rightButtonHeld: true,
      isFile: !row.is_dir && !isParentRow(row),
      source: {pane:props.side,tab:props.tab,source_id:window_()?.source_id ?? 0,generation:window_()?.generation ?? 0,fallback_index:index},
      anchor: { x: event.clientX, y: event.clientY },
      origin: scroller,
    };
    rightPress = { index, name: row.name };
    rightSelect.press({ index, selected: displayedSelected(row, index), parent: isParentRow(row) }, () => {
      rightPress = null;
      if (props.defaultSystemContextMenu && props.onSystemContextMenu != null) props.onSystemContextMenu(intent);
      else props.onContextMenu(intent);
    });
  }

  function openRightPointerContextMenu(event: MouseEvent, index: number) {
    if (event.button !== 2) return;
    if (props.rightClickSelects && !event.shiftKey) {
      pressRightSelect(event, index);
      return;
    }
    // Shift+Right-click (or plain right-click in Explorer-default mode) opens
    // on button release (`contextmenu`) so releasing the mouse button never
    // selects a native Win32 menu item.
    if (event.shiftKey && props.onSystemContextMenu != null) return;
    if (props.defaultSystemContextMenu && props.onSystemContextMenu != null) return;
    rightPointerMenuIndex = index;
    publishRowContextMenu(event, index);
  }

  function openNativeContextMenu(event: MouseEvent, index: number) {
    event.preventDefault();
    // The press already marked the row, started a drag or opened the menu.
    if (props.rightClickSelects && !event.shiftKey) return;
    if (props.defaultSystemContextMenu && props.onSystemContextMenu != null) {
      rightPointerMenuIndex = null;
      if (event.shiftKey) {
        publishRowContextMenu(event, index);
        return;
      }
      if (scroller == null) return;
      props.onSystemContextMenu({
        side: props.side,
        tab: props.tab,
        index,
        invocation: "pointer",
        extendedVerbs: false,
        source: {pane:props.side,tab:props.tab,source_id:window_()?.source_id ?? 0,generation:window_()?.generation ?? 0,fallback_index:index},
        anchor: { x: event.clientX, y: event.clientY },
        origin: scroller,
      });
      return;
    }
    if (event.shiftKey && props.onSystemContextMenu != null) {
      rightPointerMenuIndex = null;
      if (scroller == null) return;
      props.onSystemContextMenu({
        side: props.side,
        tab: props.tab,
        index,
        invocation: "pointer",
        extendedVerbs: true,
        source: {pane:props.side,tab:props.tab,source_id:window_()?.source_id ?? 0,generation:window_()?.generation ?? 0,fallback_index:index},
        anchor: { x: event.clientX, y: event.clientY },
        origin: scroller,
      });
      return;
    }
    if (rightPointerMenuIndex === index) {
      rightPointerMenuIndex = null;
      return;
    }
    publishRowContextMenu(event, index);
  }

  // Blank scroller space (below the rows, or an empty pane) is background.
  // Row gestures bubble here too; `backgroundPointer` ignores anything that
  // started on a row, so rows keep their click, checkbox and drag behavior.
  const backgroundPointer = createPaneBackgroundPointer();

  function buildBackgroundContextMenuIntent(
    event: MouseEvent,
    trigger?: HTMLButtonElement,
  ): FolderContextMenuIntent | null {
    const rendered = window_();
    if (scroller == null || rendered == null) return null;
    const rect = trigger?.getBoundingClientRect();
    return {
      kind: "folder",
      side: props.side,
      tab: props.tab,
      source: {pane:props.side,tab:props.tab,source_id:rendered.source_id ?? 0,generation:rendered.generation,fallback_index:null},
      anchor: rect ? { x: rect.left, y: rect.bottom } : { x: event.clientX, y: event.clientY },
      origin: trigger ?? scroller,
    };
  }

  function publishBackgroundContextMenu(event: MouseEvent, trigger?: HTMLButtonElement) {
    const intent = buildBackgroundContextMenuIntent(event, trigger);
    if (intent != null) props.onBackgroundContextMenu(intent);
  }

  function openFolderMenu(event: MouseEvent) {
    event.preventDefault();
    publishBackgroundContextMenu(event);
  }

  function handleBackgroundMouseDown(event: MouseEvent) {
    if (
      event.button === 2 &&
      props.onBackgroundSystemContextMenu != null &&
      (event.shiftKey || props.defaultSystemContextMenu)
    ) {
      return;
    }
    if (backgroundPointer.mouseDown(event) === "menu") publishBackgroundContextMenu(event);
  }

  function handleBackgroundClick(event: MouseEvent) {
    if (!backgroundPointer.click(event)) return;
    // Keep keyboard focus in this pane, including an empty one.
    scroller?.focus();
    props.onBackgroundClick();
  }

  function handleBackgroundContextMenu(event: MouseEvent) {
    event.preventDefault();
    if (!backgroundPointer.contextMenu(event)) return;
    if (props.defaultSystemContextMenu && props.onBackgroundSystemContextMenu != null) {
      if (event.shiftKey) {
        publishBackgroundContextMenu(event);
        return;
      }
      const intent = buildBackgroundContextMenuIntent(event);
      if (intent != null) props.onBackgroundSystemContextMenu(intent, false);
      return;
    }
    if (event.shiftKey && props.onBackgroundSystemContextMenu != null) {
      const intent = buildBackgroundContextMenuIntent(event);
      if (intent != null) props.onBackgroundSystemContextMenu(intent, true);
      return;
    }
    publishBackgroundContextMenu(event);
  }

  // --- Thumbnails view geometry (see `thumbnailGrid.ts`) -----------------
  const placement = () => gridPlacement(held()?.offset ?? 0, gridColumns());
  const spacerHeight = () => {
    const grouped = sections();
    if (grouped) return grouped.slots * rowHeight();
    const geometry = tile();
    return geometry == null
      ? listingTotal() * rowHeight()
      : Math.ceil(listingTotal() / gridColumns()) * geometry.heightPx;
  };
  const rowsTop = () => {
    const geometry = tile();
    return geometry == null ? (held()?.offset ?? 0) * rowHeight() : placement().topRow * geometry.heightPx;
  };
  const leadingCells = () => (tile() == null ? [] : Array.from({ length: placement().leading }, (_, i) => i));
  // Decoded PNGs for the window's tiles, as data URLs. Holds only keys the
  // current window still shows; `thumbnailUrl` keeps a few more for scrolling back.
  const [thumbnailSrcs, setThumbnailSrcs] = createSignal(new Map<string, string>());
  const evictedThumbnails = new Set<string>();
  function thumbnailSrc(rowIdx: number): string | undefined {
    const key = thumbnailKey(thumbnailCells()?.cells[rowIdx]);
    if (key == null) return undefined;
    const src = thumbnailSrcs().get(key);
    if (src === undefined) {
      void thumbnailUrl(key).then((url) => {
        if (url == null) {
          // Core evicted it. One refetch re-queues the decode; the redone
          // thumbnail comes back under the same key.
          if (!evictedThumbnails.has(key)) {
            evictedThumbnails.add(key);
            forceExplicitWindowRefresh();
          }
          return;
        }
        evictedThumbnails.delete(key);
        setThumbnailSrcs((previous) => {
          const next = new Map<string, string>();
          for (const cell of thumbnailCells()?.cells ?? []) {
            const shown = thumbnailKey(cell);
            const kept = shown == null ? undefined : previous.get(shown);
            if (shown != null && kept !== undefined) next.set(shown, kept);
          }
          next.set(key, url);
          return next;
        });
      });
    }
    return src;
  }
  // Core steps Up/Down by the grid width this pane lays out; tell it.
  let reportedGrid: { tab: number; columns: number } | undefined;
  createEffect(() => {
    if (tile() == null) return;
    const columns = gridColumns();
    const tab = props.tab;
    if (reportedGrid?.tab === tab && reportedGrid.columns === columns) return;
    reportedGrid = { tab, columns };
    void props.commandGateway.execute("view.grid_columns", { columns, pane: props.side }).catch(() => {
      reportedGrid = undefined;
    });
  });
  // Entering or leaving Thumbnails (or a resize changing the grid width)
  // changes what a scroll pixel means: keep the cursor in view and refetch.
  createEffect(on([rowHeight, gridColumns], () => {
    const cursorIndex = window_()?.cursor_index;
    if (cursorIndex != null && scroller != null) {
      scroller.scrollTop = scrollTopToRevealCursor(cursorIndex, currentViewport(), listingTotal());
    }
    forceExplicitWindowRefresh();
  }, { defer: true }));

  return (
    <div
      class="panel"
      classList={{
        "panel--fed": fedPane(),
        "panel--folder-tree": props.treeMode,
        "panel--git-col": showRightGitColumn(),
        "panel--set-col": setLabel() != null,
        "panel--thumbnails": layout() === "thumbnails",
        "panel--compact": layout() === "compact",
        "panel--tiles": layout() === "tiles",
        "panel--sectioned": layout() === "timeline" || layout() === "grouped",
        "panel--usage": layout() === "space_usage",
      }}
      style={tile() == null ? undefined : {
        "--grid-columns": String(gridColumns()),
        "--tile-width": `${tile()!.widthPx}px`,
        "--tile-image": `${tile()!.imagePx}px`,
      }}
    >
      {/* Fed find results are not a folder: the pane gets its own search
          strip under the tab bar — the accent chip names what produced the
          results, with Edit search and Close results beside it and the
          searched location on its own line. The breadcrumb row below
          gives way to a "Find results: <query> in <root>" heading (UX-10):
          the folder underneath, which Close results returns to, is not what
          the rows are. */}
      <Show when={chrome()}>
        {(snapshot) => (
          <Show when={snapshot().listing_kind === "find_results" ? (snapshot().find_results ?? null) : null}>
            {(info) => (
              <FindResultsStrip
                side={props.side}
                location={info().root}
                closing={findResultsExit.closing()}
                onClose={() => void closeResults()}
                onEditSearch={() => props.onEditSearch?.()}
                sources={props.findSources}
              >
                <span
                  class="panel__find-badge"
                  data-testid={`pane-${props.side}-find-badge`}
                  title={`${info().pattern} · ${matchCount(info().total)} · in ${displayPath(info().root)}`}
                >
                  <span class="panel__find-badge-label">Find results</span>
                  <span class="panel__find-badge-query">{info().pattern} · {matchCount(info().total)}</span>
                </span>
              </FindResultsStrip>
            )}
          </Show>
        )}
      </Show>
      {/* A refused Close results, said in this pane. Outside the fed-only
          strip on purpose: when the tab closed first, the pane already shows
          another tab by the time core answers. */}
      <Show when={findResultsExit.error()}>
        {(message) => (
          <p class="panel__find-close-error" role="alert" data-testid={`pane-${props.side}-find-close-error`}>
            <span>{message()}</span>
            <button type="button" class="panel__find-close-dismiss" onClick={() => findResultsExit.dismissError()}>
              Dismiss
            </button>
          </p>
        )}
      </Show>
      <ArchiveIndexNotice targets={archiveTargets()} listingBusy={listingBusy} />
      <div class="panel__path-filter">
      <Show when={chrome()}>
        {(snapshot) => {
          const provider = () => providerPresentation(snapshot().provider_kind, snapshot().provider_label);
          return <div class="panel__chrome">
            <button
              type="button"
              class="panel__drive-menu"
              data-testid={paneDriveMenuTestId(props.side)}
              aria-label={`${paneLabel()} locations`}
              title="Open a drive or location"
              onClick={() => props.onDriveMenu()}
            >
              <svg class="panel__drive-menu-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                <path d={phosphorPaths.driveMenu} />
              </svg>
            </button>
            {/* UX-10: while fed, the breadcrumbs (the folder underneath) give
                way to what the rows are. */}
            <Show when={pathEdit() == null && snapshot().listing_kind === "find_results" ? (snapshot().find_results ?? null) : null}>
              {(info) => (
                <p class="panel__find-heading" data-testid={`pane-${props.side}-find-heading`} title={displayPath(info().root)}>
                  {findResultsHeading(info())}
                </p>
              )}
            </Show>
            {/* UX-09: a click on the bar's empty space edits the path; leading
                ancestors that do not fit wait behind "…". */}
            <nav class="panel__breadcrumbs" hidden={fedPane() || pathEdit() != null} aria-label={`${paneLabel()} location`} data-testid={`pane-${props.side}-breadcrumbs`}
              data-fit ref={attachCrumbNav} onClick={(event) => { if (event.target === event.currentTarget) openPathEditor(); }}>
              <For each={snapshot().breadcrumbs}>{(crumb, index) =>
                <>
                  <Show when={index() === 1 && hiddenCrumbs() > 0}>
                    <span class="panel__breadcrumb-separator" aria-hidden="true">
                      <svg viewBox={PHOSPHOR_VIEWBOX} fill="currentColor"><path d={phosphorPaths.caretRight} /></svg>
                    </span>
                    <button type="button" class="panel__breadcrumb-more" ref={crumbMore} data-testid={`pane-${props.side}-breadcrumb-more`}
                      aria-haspopup="menu" aria-expanded={crumbMenuOpen()} aria-controls={`pane-${props.side}-breadcrumb-menu`}
                      aria-label={`${hiddenCrumbs()} more ${hiddenCrumbs() === 1 ? "folder" : "folders"}`}
                      title={hiddenCrumbItems().map((hidden) => crumbLabel(hidden)).join(" › ")}
                      onClick={() => (crumbMenuOpen() ? closeCrumbMenu(false) : openCrumbMenu())} onKeyDown={handleCrumbMoreKey}>…</button>
                  </Show>
                  <Show when={index() > 0}>
                    <span class="panel__breadcrumb-separator" aria-hidden="true" hidden={isCrumbHidden(index(), hiddenCrumbs())}>
                      <svg viewBox={PHOSPHOR_VIEWBOX} fill="currentColor"><path d={phosphorPaths.caretRight} /></svg>
                    </span>
                  </Show>
                  <button type="button" data-testid={paneBreadcrumbTestId(props.side, index())} data-target={crumb.target}
                    aria-current={index() === snapshot().breadcrumbs.length - 1 ? "location" : undefined}
                    aria-label={index() === 0 && crumb.target === "/" && pathHost() === "windows" ? "Drives and locations" : crumbLabel(crumb)}
                    hidden={isCrumbHidden(index(), hiddenCrumbs())}
                    onContextMenu={event => {
                      if (index() === snapshot().breadcrumbs.length - 1) openFolderMenu(event);
                    }}
                    onClick={() => void navigateBreadcrumb(crumb.target)}>
                    <Show when={index() === 0} fallback={crumbLabel(crumb)}>
                      <span class={providerChipClass(snapshot().provider_kind)} data-testid={`pane-${props.side}-provider`}>
                        <Show
                          when={crumb.label === "/" || snapshot().provider_kind === "System"}
                          fallback={
                            <svg class="panel__provider-icon" data-icon={provider().icon} viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                              <For each={providerGlyph(snapshot().provider_kind).paths}>{(path) => <path d={path} />}</For>
                            </svg>
                          }
                        >
                          <svg class="panel__breadcrumb-home" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                            <path d={phosphorPaths.house} />
                          </svg>
                        </Show>
                        <Show when={crumb.label !== "/"}>{crumb.label}</Show>
                      </span>
                    </Show>
                  </button>
                </>
              }</For>
              <Show when={snapshot().git_revision?.read_only}>
                <span class="panel__revision-ro" data-testid={`pane-${props.side}-git-revision-ro`}>
                  Read-only
                </span>
              </Show>
            </nav>
            <Show when={crumbMenuOpen() && hiddenCrumbs() > 0}>
              <div class="panel__breadcrumb-menu" role="menu" id={`pane-${props.side}-breadcrumb-menu`} ref={crumbMenu}
                aria-label="Hidden folders" data-testid={`pane-${props.side}-breadcrumb-menu`}
                style={{ left: `${crumbMore?.offsetLeft ?? 0}px` }}
                onKeyDown={handleCrumbMenuKey}
                onFocusOut={(event) => {
                  const next = event.relatedTarget as Node | null;
                  if (next == null || (!crumbMenu?.contains(next) && next !== crumbMore)) closeCrumbMenu(false);
                }}>
                <For each={hiddenCrumbItems()}>{(hidden) =>
                  <button type="button" role="menuitem" tabIndex={-1} class="panel__breadcrumb-menu-item" data-target={hidden.target}
                    onClick={() => { closeCrumbMenu(false); void navigateBreadcrumb(hidden.target); }}>{displayPath(hidden.target)}</button>
                }</For>
              </div>
            </Show>
            <Show when={pathEdit()}>{(edit) =>
              <div class="panel__path-edit">
                <input ref={pathInput} class="panel__path-input" type="text" data-testid={`pane-${props.side}-path-input`}
                  aria-label={`${paneLabel()} path`} aria-invalid={edit().error != null}
                  aria-describedby={edit().error != null ? `pane-${props.side}-path-error` : undefined}
                  value={edit().text} disabled={edit().busy} spellcheck={false} autocomplete="off"
                  onInput={(event) => setPathEdit({ ...edit(), text: event.currentTarget.value, error: null })}
                  onKeyDown={handlePathKey}
                  onBlur={() => {
                    // Leaving the field cancels, unless a submit is still running
                    // or the whole window lost focus.
                    if (!edit().busy && document.hasFocus()) setPathEdit(null);
                  }} />
                <Show when={edit().error}>{(message) =>
                  <span class="panel__path-error" role="alert" id={`pane-${props.side}-path-error`}
                    data-testid={`pane-${props.side}-path-error`}>{message()}</span>
                }</Show>
              </div>
            }</Show>
            <Show when={props.onSaveLocation}>
              <button type="button" class="net-save-location" onClick={() => props.onSaveLocation?.()}>Save in Locations</button>
            </Show>
            <Show when={props.onFavorites}><button type="button" class="panel__favorites"
              data-testid={"pane-" + props.side + "-favorites"} aria-label={favoritesLabel()} data-saved={savedName() != null}
              aria-haspopup="dialog" title={favoritesTitle()} onClick={() => props.onFavorites?.()}
              onKeyDown={event => {
                if (!event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && (event.key === " " || event.key === "Enter")) event.stopPropagation();
              }}>
              <svg class="panel__drive-menu-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true"><path d={savedName() != null ? phosphorPaths.starFill : phosphorPaths.star} /></svg>
              <Show when={savedName() != null}><span class="panel__favorites-label">{savedName()}</span></Show>
              <svg class="panel__favorites-chevron" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true"><path d={phosphorPaths.caretDown} /></svg>
            </button></Show>
            <Show when={!fedPane()}>
              <PaneViewPicker id={`pane-${props.side}-view`} pane={paneLabel()}
                mode={layout()} local={snapshot().provider_kind === "Local" || snapshot().provider_kind === "System"}
                onChoose={mode => {
                  if (mode === layout()) scroller?.focus();
                  else changeLayout(mode);
                }} />
            </Show>
            <button
              type="button"
              class="panel__filter-toggle"
              data-testid={`pane-${props.side}-filter-toggle`}
              aria-controls={`pane-${props.side}-quick-filter`}
              aria-expanded={filterExpanded()}
              aria-label={`${paneLabel()} quick filter`}
              title={fedPane() ? FED_FILTER_REASON : "Filter files"}
              disabled={fedPane()}
              onClick={() => focusFilter()}
            >
              <svg class="panel__filter-toggle-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                <path d={phosphorPaths.magnifyingGlass} />
              </svg>
            </button>
            <button
              type="button"
              class="panel__refresh"
              data-testid={paneRefreshTestId(props.side)}
              aria-label={`Refresh ${paneLabel().toLowerCase()} (Ctrl+R)`}
              title="Refresh pane (Ctrl+R)"
              // Would drop fed results: off while fed, explained by the
              // strip's note (FED_PANE_NOTE) and, for Ctrl+R, FED_REFRESH_REASON.
              disabled={fedPane()}
              onClick={() => void refreshCurrentPane()}
            >
              <svg class="panel__refresh-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                <path d={phosphorPaths.arrowClockwise} />
              </svg>
            </button>
            <button type="button" class="panel__folder-menu"
              data-testid={`pane-${props.side}-folder-menu`}
              aria-label={`${paneLabel()} folder actions`} title="Folder actions" aria-haspopup="menu"
              on:keydown={event => {
                if (event.key === "Enter" || event.key === " " || event.key === "ArrowDown") {
                  claimPaneKey(event);
                  if (!event.repeat) event.currentTarget.click();
                }
              }}
              onClick={event => publishBackgroundContextMenu(event, event.currentTarget)}>
              <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <circle cx="4" cy="12" r="2" /><circle cx="12" cy="12" r="2" /><circle cx="20" cy="12" r="2" />
              </svg>
            </button>
          </div>;
        }}
      </Show>
      <div class="panel__filter" classList={{ "panel__filter--open": filterExpanded() }}>
        <label for={`pane-${props.side}-quick-filter`}>{paneLabel()} quick filter</label>
        <span class="panel__filter-field">
          <input
            id={`pane-${props.side}-quick-filter`}
            ref={filterInput}
            type="search"
            data-testid={`pane-${props.side}-quick-filter`}
            value={visibleFilterText(chrome(), draft())}
            placeholder="Filter files..."
            aria-label={`${paneLabel()} quick filter`}
            disabled={fedPane()}
            onInput={(event) => {
              projectionState.editDraft(event.currentTarget.value);
              void applyFilter(event.currentTarget.value);
            }}
            onKeyDown={(event) => void handleFilterKey(event)}
            onBlur={() => {
              if (!forwardingFilterNav && draft().length === 0) setFilterOpen(false);
            }}
          />
          <svg class="panel__filter-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
            <path d={phosphorPaths.magnifyingGlass} />
          </svg>
        </span>
      </div>
      </div>
      {/* Provider-retry banner slot (N13) — between the chrome it belongs
          under and the listing it speaks about. */}
      {props.banner}
      <Show when={window_()?.quick_search}>{search => (
        <div class="panel__filename-search" aria-hidden="true">
          <span>Jump to: {search().prefix}</span>
          <Show when={!search().matched}><span>No match</span></Show>
          <span>Ctrl+↑/↓ matches · Esc clears</span>
        </div>
      )}</Show>
      <p
        class="panel__status"
        classList={{
          "panel__status--streaming": state().kind === "streaming",
          "panel__status--slow": state().kind === "slow" || state().kind === "stalled",
        }}
        data-testid={`pane-${props.side}-status`}
        data-announcement-count={announcementCount()}
        role="status"
        aria-live="polite"
        aria-atomic="true"
      >{statusMessage()}<Show when={window_()?.quick_search}>{search => (
        <span> Jump to: {search().prefix}. {search().matched ? "" : "No match. "}Ctrl+Up or Down finds another match; Escape clears.</span>
      )}</Show></p>
      <Show when={layout() === "timeline" || layout() === "grouped"}>
        <div class="section-controls" role="group" aria-label="Folder grouping">
          <button type="button" aria-pressed={layout() === "timeline"}
            onClick={() => changeLayout("timeline")}>Timeline</button>
          <button type="button" aria-pressed={layout() === "grouped"}
            onClick={() => changeLayout("grouped")}>Grouped</button>
          <Show when={layout() === "grouped"}>
            <label><span>Group by</span>
              <select aria-label="Group by" value={badgeWindow()?.sections?.by ?? "file_type"}
                onChange={e => changeLayout("grouped", { by: e.currentTarget.value })}>
                <option value="file_type">File type</option>
                <option value="extension">Extension</option>
                <option value="size">Size</option>
              </select>
            </label>
          </Show>
          <button type="button" class="section-controls__fold" disabled={!sections()}
            onClick={() => changeLayout("fold", { collapsed: !allFolded() })}>
            {allFolded() ? "Expand all" : "Collapse all"}
          </button>
        </div>
      </Show>
      <div
        class="panel__sort"
        style={{ "--panel-scrollbar-width": `${scrollbarWidth()}px` }}
        role="group"
        aria-label={`${paneLabel()} sort controls`}
      >
        <For each={headers()}>
          {(header) => (<>
            {/* A fed pane's Location column (UX-10) sits right of Name. It
                is a label, not a sort control. */}
            <Show when={fedPane() && header.key === "Ext"}>
              <span class="panel__sort-label" data-testid={`pane-${props.side}-location-header`}>Location</span>
            </Show>
            <button
              type="button"
              class="panel__sort-button"
              data-sort-key={header.key}
              data-testid={paneSortTestId(props.side, header.key)}
              aria-label={header.accessibleName}
              aria-pressed={header.pressed}
              onClick={() => void sortByHeader(header.key)}
            >
              <span>{header.visibleLabel}</span>
              <span class="panel__sort-direction" aria-hidden="true">{header.visibleIndicator}</span>
              <Show when={layout() !== "timeline" && layout() !== "grouped" && RESIZABLE[header.key]}>
                {(column) => (
                  <span
                    class="panel__col-resize"
                    data-testid={`pane-${props.side}-resize-${column()}`}
                    aria-hidden="true"
                    onMouseDown={(down) => beginColumnDrag(down, column())}
                    /* A press on the edge is a resize, never a sort. */
                    onClick={(click) => {
                      click.preventDefault();
                      click.stopPropagation();
                    }}
                  />
                )}
              </Show>
            </button>
          </>)}
        </For>
        <Show when={showRightGitColumn()}>
          <span class="panel__sort-label panel__sort-label--vcs" data-testid={`pane-${props.side}-vcs-header`}>{vcsName()}</span>
        </Show>
        <Show when={setLabel()}>
          {(label) => (
            <span class="panel__sort-label panel__sort-label--set" data-testid={`pane-${props.side}-set-header`}>{label()}</span>
          )}
        </Show>
      </div>
      <Show when={failureMessage()}>
        {(message) => <p class="panel__error" role="alert" data-testid={`pane-${props.side}-listing-error`}>{message()}</p>}
      </Show>
      <Show when={state().kind === "failed"}>
        <button
          type="button"
          class="panel__retry"
          data-testid={paneRetryTestId(props.side)}
          onClick={() => void refreshCurrentPane()}
        >
          Retry
        </button>
      </Show>
      {/* The scroller stays mounted in every state — `fetchWindow` reads its
          `clientHeight` to size the first request, so it must exist before
          any row has ever landed, not only once there is content to scroll. */}
      <div class="panel__listing-viewport">
        <div
          class="panel__scroller"
          data-pane={props.side}
          data-tab={props.tab}
          data-source-id={window_()?.source_id}
          data-search-active={Boolean(window_()?.quick_search?.prefix)}
          data-testid={paneRowsTestId(props.side)}
          role="listbox"
          aria-label={`${paneLabel()} files`}
          aria-busy={listingBusy()}
          aria-multiselectable="true"
          aria-activedescendant={renderedCursorOptionId()}
          ref={scroller}
          onScroll={() => void fetchWindow()}
          onKeyDown={handleListKey}
          onMouseDown={handleBackgroundMouseDown}
          onMouseUp={(event) => backgroundPointer.mouseUp(event)}
          onClick={handleBackgroundClick}
          onContextMenu={handleBackgroundContextMenu}
          tabindex="0"
        >
          <Show
            when={state().kind === "empty" && !sections() && !props.incoming && !window_()?.has_parent_entry}
            fallback={
              <>
              {/* Full-height spacer: the scrollbar reflects the whole directory
                 while only a window of rows exists in the DOM. */}
              <div class="panel__spacer" style={{ height: `${spacerHeight()}px` }}>
                <Index each={sections()?.headings}>{heading => (
                  <div class="section-span" style={{ top: `${heading().slot * rowHeight()}px`,
                    height: `${(1 + heading().length) * rowHeight()}px` }}>
                    <button type="button" class="section-heading" aria-expanded={!heading().collapsed}
                      style={{ height: `${rowHeight()}px` }}
                      onMouseDown={e => e.stopPropagation()} onMouseUp={e => e.stopPropagation()}
                      onKeyDown={e => e.stopPropagation()}
                      onClick={e => {
                        e.stopPropagation();
                        changeLayout("fold", { group: heading().label, collapsed: !heading().collapsed });
                      }}>
                      <svg aria-hidden="true" viewBox={PHOSPHOR_VIEWBOX}>
                        <path d={heading().collapsed ? phosphorPaths.caretRight : phosphorPaths.caretDown} />
                      </svg>
                      <span class="section-heading__label">{heading().label}</span>
                      <span>({heading().count.toLocaleString()})</span>
                      <span class="section-heading__rule" />
                      <Show when={heading().label !== "Folders"}>{formatBytes(heading().bytes)}</Show>
                    </button>
                  </div>
                )}</Index>
                <div
                  class="panel__rows"
                  style={{ transform: `translateY(${rowsTop()}px)` }}
                >
                  {/* Thumbnails view: pad the first grid row so each entry
                      keeps its column when the window starts mid-row. */}
                  <Index each={leadingCells()}>{() => <div class="row-placeholder" aria-hidden="true" />}</Index>
                  {/* `<Index>`, not `<For>`: row identity is positional here,
                      so the DOM nodes survive a re-fetch and only their
                      contents update. With `<For>` every window response
                      re-created every row (new object identities), and the
                      hover indicator visibly blinked on each cursor move. */}
                  <Index each={positioned()}>
                    {(entry, rowIdx) => {
                      const option = () => virtualOptionMetadata(props.side, entry(), listingTotal());
                      const groupLabel = () => sections()?.label(entry().index);
                      const marker = () => gitMarkerAt(git(), rowIdx);
                      const markerDescription = createMemo(
                        () => {
                          const workingCopy = svn();
                          if (workingCopy) {
                            const value = workingCopy.markers[rowIdx];
                            return hasGitGutter() && value ? describeSvnMarker(value) : null;
                          }
                          const value = marker();
                          return value == null ? null : describeGitMarker(value);
                        },
                        undefined,
                        {
                          equals: (prev, next) =>
                            prev?.text === next?.text && prev?.label === next?.label,
                        },
                      );
                      const describedBy = () => {
                        const descriptions = [];
                        if (entry().row.pending_cut) descriptions.push(`${option().id}-cut`);
                        if (markerDescription()) descriptions.push(`${option().id}-git`);
                        return descriptions.join(" ") || undefined;
                      };
                      return (
                      <div
                        class="row"
                        draggable="false"
                        role="option"
                        id={option().id}
                        aria-label={entry().row.name}
                        title={entry().row.name}
                        data-file-color={isParentRow(entry().row) ? undefined : entry().row.file_color?.slot}
                        /* The parent row's name is `..`; say what it is. */
                        aria-description={isParentRow(entry().row) ? "Parent folder" : groupLabel() || undefined}
                        data-rename-row={
                          renamingThisRow(entry().index, entry().row)
                            ? String(entry().index)
                            : undefined
                        }
                        aria-selected={displayedSelected(entry().row,entry().index)}
                        /* Pending-cut is NOT selection, so it must not touch
                           `aria-selected` or the row's own label. It gets its
                           own description instead, pointing at the badge
                           rendered inside the row — `file-interchange`
                           requires the state to carry an accessible
                           description, and `aria-label` on the option
                           overrides child text, so a bare span would be
                           silent. */
                        aria-describedby={describedBy()}
                        aria-posinset={option().posInSet}
                        /* Keep stripes fixed to the listing when virtual rows are recycled. */
                        data-stripe={entry().index % 2 === 0 ? "" : undefined}
                        aria-setsize={option().setSize}
                        /* One diffed effect owns every dynamic class. A reactive
                           `class` alongside `classList` clobbers: when a reused
                           row's role changes (dir → file on entering a
                           directory), re-setting className wipes the classes
                           whose classList inputs did not change — the cursor
                           paint vanished exactly there. */
                        classList={{
                          [roleClass(entry().row)]: true,
                          "row--parent": isParentRow(entry().row),
                          "row--selected": displayedSelected(entry().row,entry().index),
                          "row--pending-cut": entry().row.pending_cut,
                          "row--cursor": displayedCursorIndex() === entry().index,
                          "row--hidden": entry().row.is_hidden,
                          "row--git-ignored": props.gitDimIgnored === true && marker() === "ignored",
                          "row--drop-target": dropTargetRow() === entry().index,
                          "row--hit": fedHitRoots() != null,
                        }}
                        style={{ height: `${rowHeight()}px`,
                          top: sections() ? `${(sections()!.slotOf(entry().index) - entry().index) * rowHeight()}px` : undefined }}
                        onMouseDown={(event) => {
                          openRightPointerContextMenu(event, entry().index);
                          const rendered = window_();
                          if (event.button !== 0 || rendered == null || rendered.source_id == null || rendered.source_id === 0) return;
                          // The parent row is navigation, never a drag source.
                          if (isParentRow(entry().row)) return;
                          props.onPointerDragDown({source_id: rendered.source_id, pane: props.side, tab: props.tab,
                            generation: rendered.generation, fallback_index: entry().index},
                          chrome()?.provider_kind ?? "Unknown", event.clientX, event.clientY);
                        }}
                        onMouseEnter={(event) => {
                          if (rightPress != null && rightPress.index !== entry().index) dropMovedRightPress();
                          rightSelect.enter(entry().index, event.buttons);
                        }}
                        onMouseUp={(event) => {
                          if (event.button === 2) rightPointerMenuIndex = null;
                        }}
                        onClick={(event) => {
                          if (event.button !== 0) return;
                          previewPointer(entry().index, {
                            ctrl: event.ctrlKey,
                            shift: event.shiftKey,
                          });
                          // The browser sends dblclick for click two of a rapid
                          // series only, until the mouse moves or rests. Going up
                          // several folders is clicks 3-4, 5-6, ... on `..`.
                          extraParentClicks = isParentRow(entry().row) && event.detail > 2 ? extraParentClicks + 1 : 0;
                          if (extraParentClicks === 2) {
                            extraParentClicks = 0;
                            event.currentTarget.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
                          }
                        }}
                        onDblClick={() => {
                          const rendered = window_();
                          if (rendered == null) return;
                          props.onRowActivate({
                            index: entry().index,
                            source_id: rendered.source_id ?? 0,
                            generation: rendered.generation,
                            pane: props.side,
                            tab: props.tab,
                            entry_token: entry().row.entry_token,
                          });
                        }}
                        onContextMenu={(event) => openNativeContextMenu(event, entry().index)}
                      >
                        <Show when={layout() === "thumbnails" || layout() === "tiles"}>
                          <span class="row__thumb" aria-hidden="true">
                            <Show
                              when={layout() === "thumbnails" && thumbnailSrc(rowIdx)}
                              fallback={
                                <Show when={!isParentRow(entry().row)} fallback={<ParentEntryIcon />}>
                                  <TileIcon row={entry().row} />
                                </Show>
                              }
                            >
                              {(src) => <img class="row__thumb-image" src={src()} alt="" draggable={false} />}
                            </Show>
                          </span>
                        </Show>
                        <span class="row__name-cell">
                          {/* The parent row is never selectable: no checkbox,
                              only a same-width slot so its glyph lines up
                              with every other row's icon. */}
                          <Show
                            when={!isParentRow(entry().row)}
                            fallback={<span class="row__check-slot" aria-hidden="true" />}
                          >
                          <input
                            type="checkbox"
                            class="row__check"
                            classList={{ "row__check--on": displayedSelected(entry().row,entry().index) }}
                            name={`pane-${props.side}-select-${entry().index}`}
                            checked={displayedSelected(entry().row,entry().index)}
                            tabindex={-1}
                            aria-label={`Select ${entry().row.name}`}
                            onClick={(event) => {
                              event.stopPropagation();
                              if (!previewPointer(entry().index,{ctrl:false,shift:false},true)) event.preventDefault();
                              scroller?.focus();
                            }}
                            onDblClick={(event) => {
                              event.preventDefault();
                              event.stopPropagation();
                            }}
                          />
                          </Show>
                          <Show when={showLeftGitBadge()}>
                            <Show
                              when={markerDescription()}
                              fallback={<span class="row__git-marker-slot" aria-hidden="true" />}
                            >
                              {description => (
                                <PaneBadge id={option().id + "-git"} provider={vcsName()} description={description()} />
                              )}
                            </Show>
                          </Show>
                          <Show
                            when={!isParentRow(entry().row)}
                            fallback={<ParentEntryIcon />}
                          >
                          <EntryIcon
                            row={entry().row}
                            src={(icons().native_app_icons ? themedArt(iconPaths().get(embeddedIconKey(entry().row))) : undefined)
                              ?? (usePack(entry().row) ? undefined : themedArt(iconPaths().get(fileTypeKey(entry().row))))}
                          />
                          </Show>
                          {/* The inline editor replaces the name TEXT of the
                              captured row only. {@link isRenameRow} compares
                              the captured listing identity, so a recycled
                              `<Index>` row at the same position cannot adopt
                              it and a batch of unrelated marks can never open
                              one. The row keeps its grid columns and its
                              inline `height`, and `.row__rename` scrolls long
                              text instead of growing the row. */}
                          <Show
                            when={renamingThisRow(entry().index, entry().row)}
                            fallback={
                              <Show when={fedHitRoots() == null}>
                                <span class="row__name">{fileNameParts(entry().row).stem}</span>
                              </Show>
                            }
                          >
                            <input
                              class="row__rename row__rename-input"
                              data-testid={inlineRenameTestId(props.side).input}
                              type="text"
                              value={props.renaming?.text ?? entry().row.name}
                              aria-label={`Rename ${entry().row.name}`}
                              aria-describedby={
                                props.renaming?.error != null
                                  ? inlineRenameTestId(props.side).error
                                  : undefined
                              }
                              aria-invalid={props.renaming?.error != null ? "true" : undefined}
                              autocomplete="off"
                              spellcheck={false}
                              /* The shell owns what a key means for the draft
                                 (`editingKey`); the panel only forwards it. */
                              onKeyDown={(event) => props.onRenameKey?.(event)}
                              onInput={(event) => props.onRenameText?.(event.currentTarget.value)}
                              /* A live draft means the shell asked for this
                                 editor; Resume only reveals the row after a
                                 fetch, so the input takes focus when it
                                 appears (the shell's own attempt is earlier). */
                              ref={(element) => {
                                if (props.renaming != null && document.activeElement !== element) {
                                  element.focus();
                                }
                              }}
                              /* Opens with the stem selected — the shell's
                                 `initialSelection` decides the range. */
                              onFocus={(event) => {
                                const range = initialSelection(entry().row);
                                event.currentTarget.setSelectionRange(range.start, range.end);
                              }}
                              /* A click inside the editor is not a click that
                                 leaves the row; the row's own handler would
                                 otherwise suspend the draft the user is
                                 typing into. */
                              onClick={(event) => event.stopPropagation()}
                              /* Pressing inside the editor selects text; it must
                                 not arm the row's drag, which would park the
                                 draft the user is typing into. */
                              onMouseDown={(event) => event.stopPropagation()}
                              onDblClick={(event) => event.preventDefault()}
                            />
                          </Show>
                          {/* A tile has no Ext column: keep the extension
                              visible after the (possibly clipped) stem. */}
                          <Show when={layout() !== "details" && !renamingThisRow(entry().index, entry().row) && fileNameParts(entry().row).extension}>
                            {(extension) => <span class="row__tile-extension">.{extension()}</span>}
                          </Show>
                          {/* A fed row names the hit's file instead of the plain
                              full-path name above, and the folder goes in the
                              Location cell. An open rename editor always wins. */}
                          <Show when={fedHitRoots() != null && !renamingThisRow(entry().index, entry().row)}>
                            <FedHitName path={entry().row.name} />
                            <Show when={matchPosition(entry().row.match_line, entry().row.match_column)}>
                              {(position) => <span class="row__match-position">{`Line ${position()}`}</span>}
                            </Show>
                          </Show>
                          {/* Its own appearance and its own words — never the
                              selected style and never the selected aria text.
                              "Waiting" on purpose: a staged Cut has removed
                              nothing, and a pasted one is not finished until
                              core proves each source moved. */}
                          <Show when={entry().row.entry_kind}>
                            {(kind) => (
                              <span
                                class="row__entry-kind"
                                data-testid={
                                  kind().kind === "git_submodule"
                                    ? "row-entry-kind-submodule"
                                    : "row-entry-kind-lfs"
                                }
                              >
                                {kind().kind === "git_submodule"
                                  ? `Submodule ${(kind() as Extract<NonNullable<Row["entry_kind"]>, { kind: "git_submodule" }>).short_commit}`
                                  : "LFS pointer"}
                              </span>
                            )}
                          </Show>
                          <Show when={entry().row.pending_cut}>
                            <span
                              class="row__cut"
                              id={`${virtualOptionMetadata(props.side, entry(), listingTotal()).id}-cut`}
                            >
                              Pending cut — waiting to be moved
                            </span>
                          </Show>
                        </span>
                        {/* A fed pane's Location column (UX-10): the hit's
                            folder under the search root, its own cell. */}
                        <Show when={fedHitRoots()}>
                          {(roots) => <FedHitLocation path={entry().row.name} roots={roots()} />}
                        </Show>
                        {/* The extension's own column, and deliberately NOT a
                            second editor. Review round 1 found the previous
                            `<input type="text">` here was focusable and inert:
                            no `onInput`, no `onKeyDown`, and a value read from
                            the row rather than the draft, so it accepted
                            keystrokes and discarded them while disagreeing with
                            the editor. The whole basename — extension included —
                            is edited in the one input to the left, so this is
                            plain text that CANNOT take focus: it never traps a
                            keystroke, never disagrees with the draft, and
                            `tabindex="-1"` (with no interactive role) keeps it
                            out of the tab order while `aria-hidden` keeps the
                            duplicated text out of the a11y tree. */}
                        <span
                          class="row__extension"
                          data-testid={
                            renamingThisRow(entry().index, entry().row)
                              ? `${inlineRenameTestId(props.side).input}-extension`
                              : undefined
                          }
                          tabindex="-1"
                          aria-hidden="true"
                        >
                          {/* While this row is being renamed the cell follows the
                              DRAFT, not the row, so it cannot state an extension
                              the pending name no longer has. The whole basename
                              (extension included) is edited in the input to its
                              left, so this cell is a duplicate view of the same
                              text — never a second source of truth. */}
                          {renamingThisRow(entry().index, entry().row)
                            ? pendingExtension(
                                props.renaming?.text ?? entry().row.name,
                                entry().row.is_dir,
                              )
                            : isParentRow(entry().row)
                              ? parentEntryCells(entry().row).extension
                              : fileNameParts(entry().row).extension}
                        </span>
                        <span class="row__size">
                          <Show
                            when={tile() == null && !isParentRow(entry().row) && window_()?.usage != null}
                            fallback={
                              isParentRow(entry().row)
                                ? parentEntryCells(entry().row).size
                                : entry().row.dir_size_pending
                                  ? <span class="action-spinner usage-size__spinner" role="img" aria-label="Calculating size" />
                                  : formatSize(entry().row)
                            }
                          >
                            {(() => {
                              const cell = () =>
                                formatUsageCell(entry().row, window_()?.usage?.rows[rowIdx]);
                              return (
                                <span
                                  class={`usage-size usage-size--${cell().tone}`}
                                  classList={{ "usage-size--italic": cell().muted }}
                                >
                                  <span class="usage-size__label">
                                    <Show when={cell().spinning}>
                                      <span class="action-spinner usage-size__spinner" aria-hidden="true" />
                                    </Show>
                                    <span>{cell().text}</span>
                                  </span>
                                  <Show when={cell().sharePercent != null}>
                                    <Show when={layout() === "space_usage"}>
                                      <span class="usage-percent">{cell().approximateBar ? "~" : ""}{cell().sharePercent?.toFixed(1)}%</span>
                                    </Show>
                                    <span class="usage-share-track" aria-hidden="true">
                                      <span
                                        class="usage-share-fill"
                                        classList={{ "usage-share-fill--approx": cell().approximateBar }}
                                        style={{ width: `${cell().sharePercent}%` }}
                                      />
                                    </span>
                                  </Show>
                                </span>
                              );
                            })()}
                          </Show>
                        </span>
                        {/* Both date forms; the cell's own width picks one
                            (`.row__modified` container query, UX-23). */}
                        <span class="row__modified">
                          <span class="row__modified-full">
                            {isParentRow(entry().row) ? parentEntryCells(entry().row).modified : formatModified(entry().row.mtime)}
                          </span>
                          <span class="row__modified-short">
                            {isParentRow(entry().row) ? parentEntryCells(entry().row).modified : formatModifiedCompact(entry().row.mtime)}
                          </span>
                        </span>
                        <Show when={showRightGitColumn()}>
                          <span class="row__vcs-cell">
                            <Show when={markerDescription()}>
                              {description => (
                                <PaneBadge id={option().id + "-git"} provider={vcsName()} description={description()} />
                              )}
                            </Show>
                          </span>
                        </Show>
                        <Show when={setLabel()}>
                          {(() => {
                            const cell = () => columnCellText(columnCells()?.cells[rowIdx]);
                            return <span class="row__set-cell" title={cell().title}>{cell().text}</span>;
                          })()}
                        </Show>
                      </div>
                      );
                    }}
                  </Index>
                </div>
              </div>
              <Show when={state().kind === "empty" && !sections() && !props.incoming}>{emptyState()}</Show>
              </>
            }
          >
            {/* Empty directory, enumeration complete: the shared empty-state
                pattern (icon, one-line title, one-line hint) rather than a
                bare zero-row listing — the panel's own long-standing comment
                about a partial listing being indistinguishable from an empty
                one is what this state resolves, now that it renders `complete`
                instead of only reasoning about it in a comment. */}
            {emptyState()}
          </Show>
        </div>
        <Show when={panelWorkingIndicator(state())}>
          <div
            class="panel__listing-state"
            data-testid={paneListingStateTestId(props.side)}
          >
            <div class="panel__listing-state-content">
              <span
                class="panel__listing-spinner"
                data-testid={paneProgressTestId(props.side)}
                role="progressbar"
                aria-label={`${paneLabel()} listing progress`}
              />
              <Show when={initialReading()}>
                <span>Reading folder…</span>
                <span class="panel__listing-count">{initialReadCopy()}</span>
                <Show when={state().kind === "slow" || state().kind === "stalled"}>
                  <span>{panelStatus(state(), "")}</span>
                </Show>
              </Show>
              <Show when={initialReading() || state().kind === "stalled"}>
                <div class="panel__listing-actions">
                  <button
                    type="button"
                    class="panel__cancel"
                    data-testid={paneCancelTestId(props.side)}
                    onClick={() => void cancelCurrentPaneListing()}
                  >
                    Cancel
                  </button>
                </div>
              </Show>
            </div>
          </div>
        </Show>
        <Show when={!panelWorkingIndicator(state()) && props.incoming}>
          {(text) => (
            <div class="panel__listing-state" data-testid={`${props.side}-pane-incoming`}>
              <div class="panel__listing-state-content">
                <span class="panel__listing-spinner" aria-hidden="true" />
                <span>{text()}</span>
              </div>
            </div>
          )}
        </Show>
        {/* The inline rename error, OUT of the row it belongs to.
            `.row` carries `contain: layout paint`, so an error positioned below
            a row inside that subtree is clipped away entirely — which is what
            review round 1 found (the screenshot showed no error text at all).
            At the viewport level it is outside every clipped subtree; it is
            positioned from the edited row's own geometry by
            `measureRenameError`, so it still appears directly under that row
            without adding a grid item or changing any row height. `role="alert"`
            carries it to assistive tech, and its `id` is what the editor's
            `aria-describedby` names. It sits after the listing-state overlay so
            the scroller and that overlay stay siblings in the markup. */}
        {renameErrorCopy() && (
          <p
            id={inlineRenameTestId(props.side).error}
            class="row__rename-error"
            data-testid={inlineRenameTestId(props.side).error}
            role="alert"
            style={{
              "--rename-error-top": `${renameErrorTop() ?? 0}px`,
              visibility: renameErrorTop() == null ? "hidden" : "visible",
            }}
          >
            {renameErrorCopy()}
          </p>
        )}
        <Show when={state().kind === "cancelled"}>
          <div
            class="panel__listing-state"
            data-testid={paneListingStateTestId(props.side)}
          >
            <div class="panel__listing-state-content">
              <span class="panel__listing-stopped">Loading stopped</span>
              <div class="panel__listing-actions">
                <button
                  type="button"
                  class="panel__retry"
                  data-testid={paneRetryTestId(props.side)}
                  onClick={() => void refreshCurrentPane()}
                >
                  Retry
                </button>
                <button
                  type="button"
                  class="panel__back"
                  data-testid={paneBackTestId(props.side)}
                  onClick={() => void historyBackCurrentPane()}
                >
                  Back
                </button>
              </div>
            </div>
          </div>
        </Show>
        {/* The drag's exact target and effect. At the viewport level, outside
            the virtualized window, so it never moves a row or takes the pointer. */}
        <Show when={dropPresentation()}>
          {(presentation) => (
            <p class="panel__drop-target" data-testid={`pane-${props.side}-drop-target`} aria-hidden="true">
              {presentation().label}
            </p>
          )}
        </Show>
        {props.folderTree}
      </div>
      <footer class="panel__footer" data-testid={paneFooterTestId(props.side)} onContextMenu={openFolderMenu}>
        <div class="panel__footer-left">
          <span class="panel__footer-summary" data-testid={`pane-${props.side}-summary`}>
            {selectionSummary()}<Show when={sections()}>{s => ` · ${s().headings.length} ${s().headings.length === 1 ? "group" : "groups"}`}</Show>
          </span>
          <Show when={vcsFooter()}>{status => {
            const onOpen = () => status().provider === "SVN" ? props.onOpenSvnChanges : props.onOpenGitChanges;
            const title = () => onOpen() ? `${status().title} — Open ${status().provider} Changes` : status().title;
            return (
              <button
                type="button"
                class="panel__vcs-status"
                classList={{
                  "panel__vcs-status--refreshing": status().tone === "refreshing",
                  "panel__vcs-status--stale": status().tone === "stale",
                  "panel__vcs-status--unavailable": status().tone === "unavailable",
                }}
                id={`pane-${props.side}-vcs-status`}
                data-testid={`pane-${props.side}-vcs-status`}
                data-vcs-provider={status().provider}
                title={title()}
                aria-label={title()}
                disabled={!onOpen()}
                onClick={() => onOpen()?.()}
              >
                <svg class="panel__vcs-icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                  <path d={phosphorPaths.gitBranch} />
                </svg>
                <span class="panel__vcs-label">{status().label}</span>
                <Show when={status().detail}>{detail => (
                  <span class="panel__vcs-detail">{detail()}</span>
                )}</Show>
              </button>
            );
          }}</Show>
        </div>
        <Show when={usageFooter()}>
          {(summary) => (
            <span
              class="panel__usage-footer"
              classList={{ "panel__usage-footer--running": summary().running }}
              data-testid={`pane-${props.side}-usage-footer`}
            >
              <Show when={summary().progressRatio != null}>
                <span class="panel__usage-track" aria-hidden="true">
                  <span
                    class="panel__usage-fill"
                    style={{ width: `${Math.round(summary().progressRatio! * 100)}%` }}
                  />
                </span>
              </Show>
              <span class="panel__usage-text">{summary().text}</span>
            </span>
          )}
        </Show>
        <section
          class="panel__capacity"
          data-testid={`pane-${props.side}-capacity`}
          data-capacity-state={capacity().state}
          data-capacity-level={capacity().level}
          data-total-bytes={capacity().totalBytes ?? undefined}
          data-available-bytes={capacity().availableBytes ?? undefined}
        >
          <Show
            when={capacity().state === "known"}
            fallback={<span class="panel__capacity-unavailable">{capacity().wideCopy}</span>}
          >
            <span class="panel__capacity-copy">
              <span class="panel__capacity-free">{capacity().freeCopy}</span>
              <span class="panel__capacity-used"> of {capacity().totalCopy}</span>
            </span>
          </Show>
          <Show when={capacity().usedRatio != null}>
            <div
              class="panel__capacity-track"
              data-testid={`pane-${props.side}-capacity-track`}
              role="meter"
              aria-label={`${paneLabel()} used space`}
              aria-valuemin={0}
              aria-valuemax={capacity().totalBytes!}
              aria-valuenow={capacity().usedBytes!}
              aria-valuetext={capacity().meterText!}
            >
              <span
                class="panel__capacity-fill"
                data-testid={`pane-${props.side}-capacity-fill`}
                style={{ width: `${capacity().usedRatio! * 100}%` }}
              />
            </div>
          </Show>
        </section>
      </footer>
    </div>
  );
}
