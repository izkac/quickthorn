import { applyIcons, iconOptions } from "./icons/iconSets";
import { displayPath, displayPathText, pathHost } from "./nativePath";
import { createReconciledPaneRefresh, observeClipboardOwnership } from "./clipboard/ownership";
import { ClipboardController, isClipboardCommand } from "./clipboard/controller";
import { clipboardNative } from "./clipboard/native";
import { clipboardPrivacyActive, guardSelectionCopy } from "./clipboard/text";
import { createUpdates } from "./updates/updates";
import { UpdateNotice } from "./overlays/UpdateNotice";
import { paneInitialReading, renderedFileSource } from "./panel/fileSource";
import { guardInitialReadDispatch } from "./panel/initialReadGuard";
import { closedTabIsActive } from "./panel/findResultsExit";
import { fedPaneRestrictionFor, guardFedPaneDispatch } from "./panel/fedPaneRestrictions";
import type { ColumnWidths, ContextScope, TabSnapshot, FileSource, FileDestination, FileToolPurpose, ProviderKind, TrashCapture, UserCommandDefinition, UserCommandRunPlan } from "./generated/api";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { NativeDragController, type NativeDragEvent } from "./panel/nativeDrag";
import { PointerDrag } from "./panel/pointerDrag";
import { resolveDropTarget, type ShellDropTarget } from "./panel/favoriteDropTargets";
import { FavoriteDropMenuController, emptyFavoriteDropMenu } from "./panel/favoriteDropMenu";
import { FavoriteDropMenu } from "./panel/FavoriteDropMenuView";
import { FavoriteDropTransfers } from "./panel/favoriteDropTransfer";
import { DroppedFavoriteOffer, type DroppedFavoriteState } from "./overlays/droppedFavorite";
import { DroppedFavoriteOverlay } from "./overlays/DroppedFavoriteOverlay";
import { isUserCommandRunId, splitPinnedToolbarActions, USER_COMMAND_PIN_PREFIX } from "./overlays/userCommands";
import type { DropFolder, DropTargetResolver } from "./panel/dropDestination";
import type { DropTargetFeedback } from "./panel/dropTargetFeedback";
/**
 * The app: two panes, their tab strips, the keyboard, and invalidation.
 *
 * Everything here is arrangement. What it must NOT grow is any decision about
 * what a key means, how rows sort, or what a path looks like — those live in
 * core, and reaching for them here is what turns a swappable shell into a
 * rewrite.
 */
import { render } from "solid-js/web";
import { createStore } from "solid-js/store";
import { createEffect, createMemo, createResource, createRoot, createSignal, ErrorBoundary, For, lazy, Match, onCleanup, onMount, Show, Switch, type JSX } from "solid-js";
import { installSelectMenu } from "./selectMenu";
import { hydratePaneCapacity, query, queueStatus, refreshPaneCapacity, CoreError } from "./api";
import { coreCommands, dispatch, execute } from "./coreCommandGateway";
import { PHOSPHOR_VIEWBOX, phosphorPaths } from "./icons/phosphor";
import { ContextMenu } from "./context-menu/ContextMenu";
import {
  activateContextMenuCommand,
  contextPrepareArgs,
  createContextMenuDismissal,
  formatContextMenuScope,
  openContextMenuAfterCursorPlacement,
  serializeContextMenuOpens,
  type ContextMenuIntent,
} from "./context-menu/contextMenuOrchestration";
import {
  projectContextMenu,
  restorePreviousAvailableFor,
  vcsQuickActionsAvailableFor,
  type ContextMenuCommand,
} from "./context-menu/contextMenuModel";
import {
  activateFolderContextMenuCommand,
  FOLDER_MENU_STALE_MESSAGE,
  folderContextPrepareArgs,
  formatFolderContextMenuScope,
  projectFolderContextMenu,
  type FolderContextMenuIntent,
  type FolderMenuAction,
} from "./context-menu/folderContextMenu";
import type { FolderTarget } from "./generated/api";
import {
  CONTEXT_MENU_AUTORUN_FILE_A,
  CONTEXT_MENU_AUTORUN_FILE_B,
  contextMenuAutorunRequested,
  reportContextMenuResult,
  type ContextMenuAutorunObservation,
} from "./context-menu/contextMenuAutorun";
import { autorunRequested, enableInstrumentationForAutorun, runAcceptance } from "./acceptance";
import {
  onFileColorsChanged,
  onFindUpdated,
  onFolderTreeChanged,
  onJobUpdated,
  onListingInvalidated,
  onLocationsChanged,
  onRecoveryChanged,
  onSpaceUsageChanged,
  onTrashUpdated,
} from "./events";
import { createJobRefreshCoalescer } from "./queue/refreshCoalescer";
import {
  eventCount,
  panelUnderTest,
  recordEvent,
  renderedRowCount,
  roundtripSamples,
} from "./instrument";
import { introAutorunRequested, reportIntroResult } from "./intro/autorun";
import { IntroOverlay } from "./intro/IntroOverlay";
import {
  introAutorunSucceeded,
  shouldShowIntro,
} from "./intro/registry";
import { ConfirmDeletePrompt } from "./keys/ConfirmDeletePrompt";
import {
  ConfirmDeleteGate,
  confirmationRequiredReason,
  confirmationRequiredTarget,
  type ConfirmDeleteRequest,
} from "./keys/confirmDelete";
import { claimsBrowserAccelerator, CommandKeyHold, routeKeyDown, type RoutableKeyEvent } from "./keys/keyboardRoute";
import { filenameSearchInput, filenameSearchMode, isRightAltPressed, quickFilterSeedInput, setRightAltPressed } from "./keys/quickSearchInput";
import { routeFilenameSearch } from "./keys/filenameSearchRoute";
import { previewSelectionCommand } from "./panel/selectionPreview";
import { LinkPrompt } from "./keys/LinkPrompt";
import { EditSessionsChrome } from "./edit-sessions/EditSessionsChrome";
import { NamePrompt } from "./keys/NamePromptDialog";
import { ArchivePasswordDialog } from "./keys/ArchivePasswordDialog";
import { answerArchiveJob, archivePasswordGate, type WithArchivePassword } from "./keys/archivePasswords";
import type { PackArgs } from "./generated/api";
import { PackPrompt } from "./keys/PackPromptDialog";
import { UnpackDialog } from "./keys/UnpackDialog";
import { ArchiveTestResultDialog } from "./keys/ArchiveTestResultDialog";
import { createArchiveTestResults } from "./keys/archiveTestResults";
import { ChangeAttributesDialog } from "./keys/ChangeAttributesDialog";
import { SplitFileDialog } from "./keys/SplitFileDialog";
import { CombineFilesDialog } from "./keys/CombineFilesDialog";
import { defaultCombineDestination } from "./keys/attributesSplitDialogs";
import { PatternPrompt } from "./overlays/PatternPromptDialog";
import { archivePromptDefaults } from "./keys/archivePromptDefaults";
import { recordPattern } from "./overlays/patternPrompt";
import { TransferRequestDialog } from "./keys/TransferRequestDialog";
import {
  argumentPromptKind,
  confirmedFileCreateArgs,
  confirmedNameArgs,
  newFolderPathProblem,
  requiresInlineRename,
  UNPACK_COMMAND,
} from "./keys/namePrompt";
import { isCursorOrSelectionOnly, paneChromeIdentity, reordersActiveWindow } from "./refreshClass";
import { createSingleFlightTrailingRequest } from "./listingRefreshGate";
import { ChordResolver, type ExecutedPane } from "./keys/resolver";
import { fileTabSnapshot, isTrashRoute, paneRouteLabel } from "./paneRoutes";
const HistoryOverlay = lazy(() => import("./overlays/HistoryOverlay").then((m) => ({ default: m.HistoryOverlay })));
const HotlistOverlay = lazy(() => import("./overlays/HotlistOverlay").then((m) => ({ default: m.HotlistOverlay })));
import { FavoritesQuickMenu } from "./overlays/FavoritesQuickMenu";
import { FavoriteChordFeedback, type FavoriteChordFailure, type FavoriteChordProgress } from "./overlays/FavoriteChordFeedback";
import { finishFavoriteChordOpen } from "./overlays/favoriteChordCompletion";
import { placeFeedback } from "./overlays/placeFeedback";
import { PlaceFeedback } from "./overlays/PlaceFeedbackView";
import { shouldSuppressChords } from "./overlays/suppress";
import { LocationsOverlay } from "./overlays/LocationsOverlay";
import {
  UserCommandConfirmDialog,
  type PendingUserCommandConfirm,
} from "./overlays/UserCommandConfirmDialog";
import { AddNetworkLocationOverlay } from "./overlays/AddNetworkLocationOverlay";
import { type NetworkLocationDraft } from "./overlays/addNetworkLocation";
import { captureFolderContext, loadHotlist } from "./overlays/hotlist";
import type { FavoriteRelocationHandoff } from "./overlays/favoriteRelocation";
import { pickerBindingHint } from "./overlays/pickerHint";
import type { FavoriteMutationResult, FolderOpenContext, FolderOpenMode, HotlistGoArgs } from "./generated/api";
import { executePaletteCommand, loadAllCommands } from "./overlays/palette";
import { PaletteOverlay } from "./overlays/PaletteOverlay";
import { DropConfirmDialog, type DropQuestion } from "./overlays/DropConfirmDialog";
import { applyTcCompat, tcCompat } from "./tcCompat";
import { applyDateTimeFormat } from "./dateTimeFormat";
const HelpOverlay = lazy(() => import("./overlays/HelpOverlay").then((m) => ({ default: m.HelpOverlay })));
import {
  createHelpFocusRestorer,
  createHelpOverlayLifecycle,
} from "./overlays/helpFocus";
import { initialHelpFilters, type HelpFilters } from "./overlays/help";
import { HelpKeymapHandoff } from "./overlays/helpHandoff";
import { FunctionKeyBar } from "./fnbar/FunctionKeyBar";
import { fnBarHiddenFromSettings } from "./fnbar/fnBar";
import {
  CATALOGUE_UNAVAILABLE_COMMAND_IDS,
  TRASH_UNAVAILABLE_COMMAND_IDS,
  catalogueRouteUnavailableReason,
} from "./fnbar/shortcutRoster";
import { Toolbar } from "./toolbar/Toolbar";
import { createActivateAtResolvedPane } from "./toolbar/toolbarPaneDispatch";
import { toolbarMenuItems } from "./toolbar/toolbarMenu";
import { toolbarToolsGroups, withManagedBadge } from "./toolbar/toolsMenu";
import {
  loadConfigDiagnostics,
  statusbarConfigProblems,
  type ConfigProblem,
} from "./overlays/diagnostics";
import { createPropertiesRouter } from "./overlays/propertiesRoute";
import { showSystemProperties } from "./overlays/systemProperties";
import {
  createShellMenuRouter,
  QUICKTHORN_MORE_MENU_ACTION_ID,
  isFindResultsListingKind,
  mergedQuickthornItemsForFolder,
  mergedQuickthornItemsForSelection,
  planFindModeCommandAction,
  samePathList,
} from "./overlays/shellMenuRoute";
import {
  cancelSystemShellMenu,
  isSystemShellMenuAvailable,
  showSystemShellMenu,
  warmSystemShellMenu,
} from "./overlays/systemShellMenu";
import { hotlistPickerSource, routeExecutedShellOverlay } from "./overlays/routing";
import { createShellCommandActivator } from "./shellCommandRoute";
const GitChangesOverlay = lazy(() => import("./overlays/GitChangesOverlay").then((m) => ({ default: m.GitChangesOverlay })));
const GitHistoryOverlay = lazy(() => import("./overlays/GitHistoryOverlay").then((m) => ({ default: m.GitHistoryOverlay })));
const GitRevisionOverlay = lazy(() => import("./overlays/GitRevisionOverlay").then((m) => ({ default: m.GitRevisionOverlay })));
const GitWorktreeOverlay = lazy(() => import("./overlays/GitWorktreeOverlay").then((m) => ({ default: m.GitWorktreeOverlay })));
import { GitStageConfirmDialog } from "./overlays/GitStageConfirmDialog";
const SvnChangesOverlay = lazy(() => import("./overlays/SvnChangesOverlay").then((m) => ({ default: m.SvnChangesOverlay })));
const ManagedFoldersOverlay = lazy(() => import("./overlays/ManagedFoldersOverlay").then((m) => ({ default: m.ManagedFoldersOverlay })));
const SettingsOverlay = lazy(() => import("./overlays/SettingsOverlay").then((m) => ({ default: m.SettingsOverlay })));
import { loadSettingsSnapshot, settingsWritesSettled, updateSettings } from "./overlays/setting-controls";
import { findSourceLabels } from "./overlays/findIndex";
import type { SettingsSectionId } from "./overlays/settings";
import { FindBackgroundStatus } from "./overlays/FindBackgroundStatus";
import { createWorkspaceFindController, FindOverlay } from "./overlays/FindOverlay";
const MultiRenameOverlay = lazy(() => import("./overlays/MultiRenameOverlay").then((m) => ({ default: m.MultiRenameOverlay })));
const ViewerOverlay = lazy(() => import("./overlays/ViewerOverlay").then((m) => ({ default: m.ViewerOverlay })));
const ComparisonOverlay = lazy(() => import("./overlays/ComparisonOverlay").then((m) => ({ default: m.ComparisonOverlay })));
import { QuickView } from "./overlays/QuickViewPane";
import {
  isQuickViewEditableShortcut,
  isQuickViewPaneExpandShortcut,
  isQuickViewPreviewFocusTarget,
  paneShowsQuickView,
  QUICKVIEW_WINDOW_LEN,
  quickViewReaderAction,
  routeQuickViewLocalShortcut,
} from "./overlays/quickview";
import { focusQuickViewReader, quickViewReaderKeepsFocus } from "./overlays/quickViewReader";
import type { FilePreviewController } from "./overlays/filePreview";
import { dismissFind, findPaneFolder, returnFindFocus } from "./overlays/find";
import { dismissMultiRename } from "./overlays/multirename";
import {
  canAcceptHostKey,
  createConnectionsController,
  dismissConnections,
  sftpLocationId,
} from "./overlays/connections";
const ConnectionsOverlay = lazy(() => import("./overlays/ConnectionsOverlay").then((m) => ({ default: m.ConnectionsOverlay })));
import {
  addLocationDraft,
  editLocationDraft,
} from "./overlays/savedLocationDrafts";
const FileToolsOverlay = lazy(() => import("./overlays/FileToolsOverlay").then((m) => ({ default: m.FileToolsOverlay })));
import { ReconnectNotice } from "./overlays/ReconnectNotice";
import {
  dismissReconnectNotice,
  initialReconnectNoticeState,
  loadReconnectNotice,
} from "./overlays/reconnectNoticeState";
import { ManagedStartupNotice } from "./overlays/ManagedStartupNotice";
import {
  dismissManagedStartupNotice,
  initialManagedStartupNoticeState,
  loadManagedStartupNotice,
} from "./overlays/managedStartupNoticeState";
import {
  connectionsAutorunRequested,
  loadConnectionsAutorunFixture,
  reportConnectionsResult,
} from "./connections-autorun";
import {
  listingStallAutorunRequested,
  runListingStallAutorun,
} from "./listing-stall-autorun";
import {
  captureNetworkingAdvisoryState,
  loadNetworkingAutorunFixture,
  networkingAdvisoryStateUnchanged,
  networkingAutorunRequested,
  networkingAutorunShouldDrive,
  releaseNetworkingDiscovery,
  reportNetworkingResult,
  type NetworkingAutorunObservation,
} from "./networking-autorun";
import { dismissViewer, focusPaneRows, VIEW_WINDOW_LEN } from "./overlays/viewer";
import { routeCatalogueKey } from "./panel/catalogueKeys";
import { FilePanel, type RowActivateTarget } from "./panel/FilePanel";
import { FolderTree, treeViewAddress, type SubscribeFolderTree } from "./panel/FolderTree";
import { FolderTreeColumn } from "./panel/FolderTreeColumn";
import type { ClipboardSettings, ContextMenuMode, FolderTreeLayout, MouseBackButton } from "./generated/api";
import { CataloguePanel, type OpenTarget } from "./panel/CataloguePanel.tsx";
import { TrashPanel } from "./panel/TrashPanel.tsx";
import { buildTrashCapture } from "./panel/trashPanel";
import { UnavailablePanel } from "./panel/UnavailablePanel";
import { RecoveryBanner } from "./panel/RecoveryBanner";
import {
  findRecoveryRow,
  liveRetryFor,
  recoveryStopCopy,
  unavailableRoute,
  visibleStopOutcome,
  type StopOutcomeLine,
} from "./panel/recoveryPane";
import { createDesktopRecoveryPoll } from "./panel/liveRecoveryPoll";
import { restoreSummaryText, summarizeRestore } from "./overlays/restoreSummary";
import { MountChoiceOverlay } from "./overlays/MountChoiceOverlay";
import { ambiguousMountCandidates } from "./overlays/mountChoice";
import { inlineRenameTestId, isRenameRow, parentRenameRefusal, type RenameTarget } from "./panel/inlineRename";
import { readCursorRenameTarget } from "./panel/cursorRenameTarget";
import {
  applyPaneRenameKey,
  beginPaneRename,
  discardPaneRenameDraft,
  paneRenameEditorFor,
  paneRenameStatus,
  reconcilePaneRename,
  sameCapturedRenameTarget,
  resumePaneRenameDraft,
  settlePaneRenameJob,
  settlePaneRenameSubmission,
  setPaneRenameText,
  settlePaneRename,
  suspendPaneRenameDraft,
  type PaneRenameDraft,
  type PaneRenameContinuity,
  type PaneRenameJobState,
  type PaneRenameSuspendReason,
} from "./panel/paneRenameDraft";
import { runPaneCapacityHydration } from "./panel/paneCapacity";
import { emptyDragState, type DropRequest } from "./panel/dragDrop";
import {
  createDragDropOrchestrator,
  type DragFeedback,
} from "./panel/dragDropOrchestrator";
import { PaneSplitter } from "./panel/PaneSplitter";
import { tabContextMenuEntries } from "./panel/tabMenu";
import {
  applyColumnWidths,
  columnWidthsFromSettings,
  createColumnWidthsPersistence,
  persistColumnWidths,
} from "./panel/columnWidths";
import { paneDriveMenuTestId, paneRowsTestId, paneTestId } from "./panel/paneTestIds";
import { createActivePaneFocus, focusInPaneTree } from "./panel/activePaneFocus";
import {
  completePaneSplit as completePaneSplitPersistence,
  createPaneSplitPersistence,
  paneSplitFromSettings,
  persistPaneSplitSetting,
} from "./panel/paneSplitPersistence";
import { activateTabCommand, closeTabCommand, newTabCommand } from "./panel/tabActions";
import {
  pointerBackgroundPlan,
  pointerCheckboxPlan,
  pointerCommandPlan,
  type PointerCommandStep,
  type PointerModifiers,
} from "./panel/pointerRoute";
import { createSideButtons, sideButtonCommand } from "./panel/sideButtons";
import {
  executedPaneTab,
  pageRows,
  verticalStep,
} from "./panel/viewports";
import {
  discardCursorPreview,
  previewCursorAbsolute,
  previewCursorStep,
} from "./panel/cursorPreview";
import { focusQuickFilter } from "./panel/quickFilterFocus";
import { openPathEdit } from "./panel/pathEditFocus";
import { QueueConflictCard } from "./queue/QueueConflictCard";
import { conflictQuestionOpen } from "./queue/conflict";
import { suppressUnavailableUndo } from "./queue/activityRow";
import { JobPanel } from "./queue/JobPanel";
import { retryOutcomeMessage, revealMessage } from "./queue/historyActions";
import { CommandDock, commandDockBindings, isCommandDockChord } from "./CommandDock";
import { createCommandDock, errorText, isDockEntry } from "./commandDockState";
import { createCommandDockRuns } from "./commandDockRuns";
import { dockScope, sameDockScope, type DockScope } from "./commandDockScope";
import { onCmdlineRunUpdated } from "./events";
import "./styles/commandDock.css";
import { ActivityRow } from "./queue/ActivityRow.tsx";
import { TransferDetails } from "./queue/TransferDetails.tsx";
import { CancelOperation } from "./queue/CancelOperation";
import { operationTitle } from "./queue/operationTitle";
import { ACTIVE_PAGE_SIZE } from "./queue/drawerPaging";
import { createQueueStore } from "./queue/store";
import { preparingInto } from "./queue/routeDestination";
import {
  applyCursorStyle,
  applyDensity,
  applyIconSize,
  applyRowHover,
  applyRowHoverColor,
  applySelectionOpacity,
  applySelectionStyle,
  applyAppearance,
  expectedThemeAttribute,
  isDarkThemeActive,
} from "./theme";
import {
  activePanePath,
  pickLocationDifferingFrom,
  pickRebindableCommand,
  pickThemeDifferingFrom,
  pickUnboundChord,
  type ConfigUiObservation,
  type FindAutorunObservation,
  type MultiRenameAutorunObservation,
  type ConnectionsAutorunObservation,
  type QuickViewAutorunObservation,
  type ViewerAutorunObservation,
} from "./overlays/autorun-proof";
import { loadTheme, selectTheme, THEME_OPTIONS } from "./overlays/appearance";
import { loadKeymapCommands, rebindChord } from "./overlays/keymap";
import {
  CONFIG_UI_CHORD_CANDIDATES,
  configUiAutorunRequested,
  reportConfigUiResult,
  resolvedCommandForChord,
} from "./config-ui-autorun";
import {
  loadDiscoveredLocations,
  loadLocationMenu,
  loadLocations,
  openLocation,
} from "./overlays/locations";
import { overlaysAutorunRequested, reportOverlaysResult } from "./overlays-autorun";
import {
  locationsMenuAutorunRequested,
  reportLocationsMenuResult,
} from "./locations-menu-autorun";
import { reportThemeCycleResult, themeCycleAutorunRequested } from "./theme-cycle-autorun";
import {
  VIEWER_AUTORUN_LARGE_FILE,
  reportViewerResult,
  viewerAutorunRequested,
} from "./viewer-autorun";
import {
  QUICKVIEW_AUTORUN_FILE_A,
  QUICKVIEW_AUTORUN_FILE_B,
  quickViewAutorunRequested,
  reportQuickViewResult,
} from "./quickview-autorun";
import {
  FIND_AUTORUN_NAME_PATTERN,
  FIND_AUTORUN_SEED_DIR,
  FIND_AUTORUN_TARGET_FILE,
  findAutorunRequested,
  reportFindResult,
} from "./find-autorun";
import {
  MULTI_RENAME_AUTORUN_FILE_A,
  MULTI_RENAME_AUTORUN_FILE_B,
  MULTI_RENAME_AUTORUN_RENAMED_A,
  MULTI_RENAME_AUTORUN_RENAMED_B,
  MULTI_RENAME_AUTORUN_REPLACE,
  MULTI_RENAME_AUTORUN_SEARCH,
  multiRenameAutorunRequested,
  reportMultiRenameResult,
} from "./multirename-autorun";
import type {
  CatalogueMount,
  ConnectionInfo,
  LocationCapabilities,
  PaneSnapshot,
  PaneSide,
  ProviderRecoveryRef,
  QueryResult,
  RecoveryTabSnapshot,
  RestoreSnapshotResult,
  SettingsSnapshot,
  ViewResult,
  WorkspaceSnapshot,
} from "./generated/api";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/editSessions.css";
import "./styles/folderTree.css";
import "./styles/history.css";
import "./styles/forms.css";
import "./panel/network.css";
import "./styles/modern.css";
/**
 * Warning-triangle icon shared by the two shell-level failure states
 * (workspace load failure, the ErrorBoundary fallback) — the vendored
 * Phosphor glyph (ADR-0072), recolored by role tokens via `currentColor`.
 */
function WarningIcon() {
  return (
    <svg class="empty-state__icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
      <path d={phosphorPaths.warning} />
    </svg>
  );
}

/**
 * "No tab" icon for a pane whose active tab cannot be resolved — an empty
 * browser-frame glyph from the same vendored Phosphor set.
 */
function NoTabIcon() {
  return (
    <svg class="empty-state__icon" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
      <path d={phosphorPaths.noTab} />
    </svg>
  );
}

/** Ask core for the pane/tab structure. Bounded by tab count, never by directory size. */
async function loadWorkspace(): Promise<WorkspaceSnapshot> {
  const result: QueryResult = await query("Workspace");
  if (!("Workspace" in result)) {
    // The bridge answered a different query than the one asked. Better to say
    // so than to render an empty frame that looks like an empty directory.
    throw new Error(`expected a Workspace result, got ${Object.keys(result)[0]}`);
  }
  return result.Workspace;
}

/** Which mode-tagged payload a fresh `Query::View` carried — null if empty. */
function viewPayloadKind(view: ViewResult): "text" | "hex" | "image" | null {
  const { payload } = view;
  if ("Text" in payload) return "text";
  if ("Hex" in payload) return "hex";
  if ("Image" in payload) return "image";
  return null;
}

/**
 * Read the settings and apply theme, background and accent to the document.
 *
 * Used both at boot (before first render, so no frame paints in the wrong
 * theme) and after `ui.theme_cycle` executes (so the live shell re-applies
 * without a restart). A settings query failure must not block either path —
 * it leaves the document as it was (no attribute, on first boot) and lets the
 * rest of the shell surface its own errors.
 *
 * Returns the fetched snapshot (or `null` on failure/mismatch) rather than
 * discarding it: boot also needs `ui.first_run_seen` to decide whether to
 * show the intro (`intro/registry.ts`'s `shouldShowIntro`), and reusing this
 * one query for both is one local IPC call instead of two. The post-cycle
 * re-apply call site (below) still just discards the return value — it only
 * ever wanted the theme side effect.
 */
async function loadAndApplyTheme(): Promise<SettingsSnapshot | null> {
  try {
    const result: QueryResult = await query("Settings");
    if ("Settings" in result) {
      applyAppearance(result.Settings.ui);
      applyDensity(result.Settings.ui.density ?? "default");
      applyIconSize(result.Settings.ui.icon_size ?? "medium");
      applyIcons(iconOptions(result.Settings.ui));
      applyCursorStyle(result.Settings.ui.cursor_style ?? "outline");
      applySelectionStyle(result.Settings.ui.selection_style ?? "fill");
      applySelectionOpacity(result.Settings.ui.selection_opacity ?? 100);
      applyRowHover(result.Settings.ui.row_hover ?? true);
      applyRowHoverColor(result.Settings.ui.row_hover_color ?? "subtle");
      applyTcCompat(result.Settings);
      applyDateTimeFormat(result.Settings.ui);
      return result.Settings;
    }
    // The bridge answered a different query than the one asked (see
    // loadWorkspace above) — logged, not thrown: boot must not block on it.
    console.error(`expected a Settings result, got ${Object.keys(result)[0]}`);
    return null;
  } catch (err) {
    console.error("could not load settings for theming", err);
    return null;
  }
}

/**
 * The last path segment, for a tab label.
 *
 * Presentation only — the tab is addressed by its opaque id everywhere it
 * matters (ADR-0010), and two tabs on the same directory therefore share a
 * label while staying entirely distinct. Splitting on both separators so a
 * Windows path labels correctly too.
 */
function tabLabel(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1]! : path;
}

function Pane(props: {
  pane: PaneSnapshot;
  active: boolean;
  treeColumn?: JSX.Element;
  subscribeTree: SubscribeFolderTree;
  onTreeAction: (id: string) => void;
  onTreeError: (message: string) => void;
  onTreeMenuOpenChange: (open: boolean) => void;
  onTreeClosedWithFocus: () => void;
  revisionOf: (tab: number) => number;
  gitRevisionOf: (tab: number) => number;
  gitDimIgnored: boolean;
  gitBadgePosition: "right" | "left";
  onOpenGitChanges?: () => void;
  onOpenSvnChanges?: () => void;
  capacityRevision: number;
  capacityPending: boolean;
  /** Drive-menu button in the pane chrome — opens this pane's locations dropdown. */
  onDriveMenu: () => void;
  onFavorites: () => void;
  favoritesPickerBinding?: string;
  /** Everything a Network/Server route body needs from the shell. */
  catalogue: {
    revision: number;
    onBack: (pane: PaneSide) => void;
    onNetworkLocation: (draft: NetworkLocationDraft, pane: ExecutedPane) => void;
    onManageSaved: (pane: ExecutedPane, nickname?: string) => void;
    onChooseMount: (pane: PaneSide, target: OpenTarget, candidates: CatalogueMount[]) => void;
    onOpened: (pane: PaneSide, draft?: NetworkLocationDraft) => void;
    saveAction: (pane: PaneSide, tab: number, path: string) => (() => void) | undefined;
    onOpenFailure: (pane: PaneSide, target: OpenTarget, error: unknown) => void;
  };
  /**
   * Everything the recovery views need from the shell (workspace-network-
   * recovery, task 5.1): the N14 Unavailable pane and the N13 retry banner.
   * `rowOf` is a getter, not a snapshot — it must stay reactive so a
   * `RecoveryChanged` re-query re-renders the banner/pane in place.
   */
  recovery: {
    rowOf: (pane: PaneSide, tab: number) => RecoveryTabSnapshot | null;
    stopOutcomeOf: (tab: number) => StopOutcomeLine | null;
    onStopRetrying: (row: RecoveryTabSnapshot) => void;
    onOpenConnections: () => void;
  };
  /** Everything the Trash route panel needs from the shell. */
  trash: {
    otherPaneIsFile: boolean;
    onRunTrashCommand: (
      commandId: "trash.restore" | "trash.restore_to" | "trash.purge" | "trash.empty",
      capture: TrashCapture,
    ) => Promise<void>;
    onBack: (tab: number) => void;
    onError: (message: string | null) => void;
    onFocusPane: (side: PaneSide, tab: number) => Promise<void>;
  };
  /** Ctrl+Q: replace listing with quick-view in the inactive pane. */
  showQuickView: boolean;
  withQuickViewArchivePassword: WithArchivePassword;
  quickViewRevision: number;
  /** Changes when a Git scan lands or Git is switched on or off. */
  quickViewGitRevision: string;
  /** Binding that moves the keyboard into the preview (`panel.switch`). */
  quickViewReadKey?: string;
  onQuickViewControllerReady: (controller: FilePreviewController | null) => void;
  onQuickViewBarClosed: () => void;
  /** Refresh Workspace after addressed activation so the gateway can confirm it. */
  refreshWorkspace: () => Promise<WorkspaceSnapshot>;
  /** Edit search in a fed pane's strip: reopen the Find dialog on its Search page. */
  onEditSearch: () => void;
  findSources: readonly string[];
  /** Core accepted a fed pane's Close results for this tab. */
  onFindResultsClosed: (tab: number) => void;
  /** Tab label — activates the named tab by opaque id. */
  onActivateTab: (tab: number) => void;
  /** Tabstrip ✕ — closes the named tab (by opaque id), active or not. */
  onCloseTab: (tab: number) => void;
  /** UX-31: right-click on a tab opens its menu (lock, duplicate, close, reopen). */
  onTabContextMenu: (tab: TabSnapshot, anchor: { x: number; y: number }, origin: HTMLElement) => void;
  /** Tabstrip + — new tab in this pane, addressed through the active tab. */
  onNewTab: (tab: number) => void;
  /** Row single click: route its index and native selection modifiers. */
  onRowClick: (side: PaneSide, index: number, modifiers: PointerModifiers) => void | Promise<boolean>;
  /** Row checkbox: toggle exactly that row through core. */
  onRowToggle: (side: PaneSide, index: number) => void | Promise<boolean>;
  /** Row double-click: shared `file.activate` with the clicked row's identity. */
  onRowActivate: (target: RowActivateTarget) => void;
  /** Row right-click / Shift+F10: shell owns cursor placement and popup state. */
  onContextMenu: (intent: ContextMenuIntent) => void;
  /** Shift+Right-click / Ctrl+Shift+F10: open native OS shell menu directly. */
  onSystemContextMenu?: (intent: ContextMenuIntent) => void;
  /** When true, plain right-click opens the native Explorer menu on release. */
  defaultSystemContextMenu?: boolean;
  /** When true, right-click marks rows and holding the button opens the menu. */
  rightClickSelects?: boolean;
  /** Plain click on blank pane space: activate that pane and clear its marks. */
  onBackgroundClick: (side: PaneSide) => void;
  /** Escape in a pane list with nothing transient to close: clear its marks. */
  onEscapeClearSelection: (side: PaneSide) => void;
  /** Right-click on blank pane space: open the captured folder menu. */
  onBackgroundContextMenu: (intent: FolderContextMenuIntent) => void;
  /** Shift+Right-click on blank pane space: open native OS folder menu directly. */
  onBackgroundSystemContextMenu?: (intent: FolderContextMenuIntent, extendedVerbs: boolean) => void;
  /**
   * The shell's one inline rename draft, projected for this pane. The shell
   * passes it to both panes; `isRenameRow` inside the panel decides which row
   * (if any) renders the editor, so a pane that does not own the draft renders
   * nothing.
   */
  renaming: { target: RenameTarget; text: string; error: string | null } | null;
  onRenameText: (text: string) => void;
  onRenameKey: (event: KeyboardEvent) => void;
  /** The live editor left the DOM — a scroll recycled the captured row away. */
  onRenameEditorUnmounted: () => void;
  /** The row the pane's current window holds at the captured draft index. */
  onRenameRowResolved: (row: RenameTarget | null) => void;
  /** Register this pane/tab's row resolver and revealer; returns its cleanup. */
  registerRenameRowResolver: (
    pane: PaneSide,
    tab: number,
    resolve: (index: number) => RenameTarget | null,
    reveal: (index: number) => void,
  ) => () => void;
  /** Register this pane/tab's drop target resolver; returns its cleanup. */
  registerDropTargetResolver: (pane: PaneSide, tab: number, resolve: DropTargetResolver) => () => void;
  /**
   * The pane's cursor row, reported whenever it changes. The shell needs A
   * captured row identity to open the inline editor from a chord; the panel is
   * the only place that holds the rendered window the identity comes from.
   */
  onCursorRow: (target: RenameTarget) => void;
  dragFeedback: DragFeedback | null;
  /** The exact target and effect a drop would submit; the panel highlights and names it. */
  dropTarget: DropTargetFeedback | null;
  /** Target-pane cue for a transfer into `folder` still preparing. */
  incomingFor: (folder: string) => string | null;
  onPointerDragDown: (source: FileSource, kind: ProviderKind, x: number, y: number) => void;
  /** UX-23: header column-edge drags, applied to both panes by the shell. */
  onColumnWidthsPreview: (widths: ColumnWidths) => void;
  onColumnWidthsComplete: (widths: ColumnWidths) => void;
  onDragOver: (request: DropRequest) => DragFeedback | null;
  onDragLeave: (pane: PaneSide) => void;
  onDrop: (request: DropRequest) => void;
}) {
  const activeTab = () => props.pane.tabs.find((tab) => tab.tab === props.pane.active_tab);
  const [treeTab, setTreeTab] = createSignal<number>();
  const isDragTarget = () => props.dragFeedback?.pane === props.pane.side;

  const dragRequest = (event: DragEvent): DropRequest | null => {
    const tab = activeTab();
    if (tab == null || fileTabSnapshot(tab) == null) return null;
    return {
      pane: props.pane.side,
      tab: tab.tab,
      types: Array.from(event.dataTransfer?.types ?? []),
      ctrlKey: event.ctrlKey,
      shiftKey: event.shiftKey,
    };
  };

  const acceptDrag = (event: DragEvent) => {
    const request = dragRequest(event);
    if (request == null) return null;
    const feedback = props.onDragOver(request);
    if (feedback == null || event.dataTransfer == null) return null;
    event.preventDefault();
    event.dataTransfer.dropEffect = feedback.effect;
    return request;
  };

  /**
   * The N13 retry banner for a live `file` route genuinely mid-retry — a
   * recovery row with no cause and a live retry ref. Unavailable tabs are
   * handled by `UnavailablePanel` instead; a live tab with nothing retrying
   * renders no banner at all.
   */
  const recoveryBannerFor = (tab: number) => {
    const row = props.recovery.rowOf(props.pane.side, tab);
    const retry = liveRetryFor(row);
    if (row == null || row.cause != null || retry == null) return null;
    return (
      <RecoveryBanner
        side={props.pane.side}
        retry={retry}
        stopOutcome={visibleStopOutcome(props.recovery.stopOutcomeOf(tab), row)}
        onStopRetrying={() => props.recovery.onStopRetrying(row)}
      />
    );
  };

  return (
    <div class="pane-with-tree">
    {props.treeColumn}
    <section
      class="pane"
      data-active={String(props.active)}
      data-side={props.pane.side}
      data-drag-target={String(isDragTarget())}
      data-drag-effect={isDragTarget() ? props.dragFeedback?.effect : undefined}
      data-testid={paneTestId(props.pane.side)}
      onDragEnter={acceptDrag}
      onDragOver={acceptDrag}
      onDragLeave={(event) => {
        if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
        props.onDragLeave(props.pane.side);
      }}
      onDrop={(event) => {
        const request = acceptDrag(event);
        if (request != null) props.onDrop(request);
      }}
    >
      <Show when={isDragTarget()}>
        <span
          class="pane__drop-feedback"
          data-testid={`pane-${props.pane.side}-drop-feedback`}
          aria-hidden="true"
        >
          {props.dragFeedback?.effect === "move" ? "Move" : "Copy"}
        </span>
      </Show>
      {/* The strip renders even for a single tab: a pane that grows a second
          tab should not change shape under the user. */}
      <nav class="tabstrip" aria-label={`${props.pane.side} pane tabs`}>
        <For each={props.pane.tabs}>
          {(tab) => (
            <span
              class="tabstrip__tab"
              classList={{
                "tabstrip__tab--active": tab.tab === props.pane.active_tab,
                "tabstrip__tab--locked": tab.locked === true,
              }}
              title={tab.locked ? `${paneRouteLabel(tab.route)} (locked)` : paneRouteLabel(tab.route)}
              data-testid={`pane-${props.pane.side}-tab-${tab.tab}`}
              // Middle click closes the tab, as in Total Commander and browsers.
              // The press is taken too, or Windows starts scrolling by mouse.
              onMouseDown={(event) => { if (event.button === 1) event.preventDefault(); }}
              onAuxClick={(event) => {
                if (event.button !== 1 || props.pane.tabs.length < 2 || tab.locked) return;
                event.preventDefault();
                props.onCloseTab(tab.tab);
              }}
              onContextMenu={(event) => {
                event.preventDefault();
                event.stopPropagation();
                props.onTabContextMenu(tab, { x: event.clientX, y: event.clientY }, event.currentTarget);
              }}
            >
              <Show when={tab.locked}>
                <svg class="tabstrip__lock" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                  <path d={phosphorPaths.lock} />
                </svg>
              </Show>
              <button
                type="button"
                class="tabstrip__label"
                data-tab-id={tab.tab}
                aria-label={paneRouteLabel(tab.route)}
                aria-current={tab.tab === props.pane.active_tab ? "page" : undefined}
                onClick={() => props.onActivateTab(tab.tab)}
              >
                {tab.route.kind === "file" ? tabLabel(displayPath(tab.route.path)) : paneRouteLabel(tab.route)}
              </button>
              {/* Core refuses to close a column's last tab, or a locked one
                  (UX-31); not rendering the ✕ at all says the same thing
                  without an error round trip. */}
              <Show when={props.pane.tabs.length > 1 && !tab.locked}>
                <button
                  type="button"
                  class="tabstrip__close"
                  aria-label={`Close tab ${paneRouteLabel(tab.route)}`}
                  title="Close tab"
                  onClick={(event) => {
                    event.stopPropagation();
                    props.onCloseTab(tab.tab);
                  }}
                >
                  <svg viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
                    <path d={phosphorPaths.close} />
                  </svg>
                </button>
              </Show>
            </span>
          )}
        </For>
        <Show when={props.showQuickView || (activeTab() ? !fileTabSnapshot(activeTab()!) : true)}>
          <button type="button" class="tabstrip__new" data-testid={"pane-" + props.pane.side + "-favorites"}
            aria-label={"Favorites for " + props.pane.side + " pane"} title={props.favoritesPickerBinding ? `Favorites (${props.favoritesPickerBinding})` : "Favorites"} onClick={props.onFavorites}
            onKeyDown={event => {
              if (!event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && (event.key === " " || event.key === "Enter")) event.stopPropagation();
            }}>
            <svg viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true"><path d={phosphorPaths.star} /></svg>
            <svg class="panel__favorites-chevron" viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true"><path d={phosphorPaths.caretDown} /></svg>
          </button>
        </Show>
        <button
          type="button"
          class="tabstrip__new"
          aria-label={`New ${props.pane.side} pane tab`}
          title="New tab"
          onClick={() => props.onNewTab(props.pane.active_tab)}
        >
          <svg viewBox={PHOSPHOR_VIEWBOX} fill="currentColor" aria-hidden="true">
            <path d={phosphorPaths.plus} />
          </svg>
        </button>
        <span class="tabstrip__active-mark" aria-hidden={props.active ? undefined : "true"}>
          <span class="tabstrip__active-dot" />
          Active pane
        </span>
      </nav>
      <Show
        when={activeTab()}
        fallback={
          <div class="pane__body empty-state">
            <NoTabIcon />
            <p class="empty-state__title">No tab selected</p>
            <p class="empty-state__hint">Open or select a tab to browse a folder here.</p>
          </div>
        }
      >
        {(tab) => (
          <Show when={fileTabSnapshot(tab())} fallback={
            <Show
              when={isTrashRoute(tab().route)}
              fallback={
                <Show
                  when={unavailableRoute(tab().route)}
                  fallback={
                    <CataloguePanel
                      route={tab().route}
                      side={props.pane.side}
                      revision={props.catalogue.revision}
                      commandGateway={coreCommands}
                      refreshWorkspace={props.refreshWorkspace}
                      onBack={() => props.catalogue.onBack(props.pane.side)}
                      onNetworkLocation={(draft) => props.catalogue.onNetworkLocation(draft, props.pane.side)}
                      onPlaces={props.onDriveMenu}
                      onManageSaved={name => props.catalogue.onManageSaved(props.pane.side, name)}
                      onChooseMount={props.catalogue.onChooseMount}
                      onOpened={draft => props.catalogue.onOpened(props.pane.side, draft)}
                      onOpenFailure={props.catalogue.onOpenFailure}
                    />
                  }
                >
                  {(route) => (
                    <UnavailablePanel
                      route={route()}
                      side={props.pane.side}
                      tab={tab().tab}
                      row={props.recovery.rowOf(props.pane.side, tab().tab)}
                      stopOutcome={visibleStopOutcome(
                        props.recovery.stopOutcomeOf(tab().tab),
                        props.recovery.rowOf(props.pane.side, tab().tab),
                      )}
                      commandGateway={coreCommands}
                      refreshWorkspace={props.refreshWorkspace}
                      onOpenConnections={props.recovery.onOpenConnections}
                      onStopRetrying={props.recovery.onStopRetrying}
                    />
                  )}
                </Show>
              }
            >
              <TrashPanel
                side={props.pane.side}
                tab={tab().tab}
                revision={props.revisionOf(tab().tab)}
                otherPaneIsFile={props.trash.otherPaneIsFile}
                commandGateway={coreCommands}
                onRunTrashCommand={props.trash.onRunTrashCommand}
                onBack={props.trash.onBack}
                onError={props.trash.onError}
                onFocusPane={props.trash.onFocusPane}
              />
            </Show>
          }>
            {(fileTab) => (
          <Show
            when={props.showQuickView}
            fallback={
              <FilePanel
                tab={fileTab().tab}
                treeMode={treeTab() === fileTab().tab}
                folderTree={
                  <For each={[fileTab().tab]}>
                    {tab => (
                      <FolderTree view={{ tab }} side={props.pane.side} gateway={coreCommands} canFocus={props.active}
                        subscribe={props.subscribeTree} onPresence={present => setTreeTab(present ? tab : undefined)}
                        onMenuOpenChange={props.onTreeMenuOpenChange} onTemporaryClosedWithFocus={props.onTreeClosedWithFocus}
                        onAction={props.onTreeAction} onError={props.onTreeError} />
                    )}
                  </For>
                }
                total={fileTab().total}
                banner={recoveryBannerFor(fileTab().tab)}
                incoming={props.incomingFor(fileTab().path)}
                chromeIdentity={paneChromeIdentity(fileTab(), props.revisionOf(fileTab().tab))}
                gitRevision={props.gitRevisionOf(fileTab().tab)}
                revision={props.revisionOf(fileTab().tab)}
                gitDimIgnored={props.gitDimIgnored}
                gitBadgePosition={props.gitBadgePosition}
                onOpenGitChanges={props.onOpenGitChanges}
                onOpenSvnChanges={props.onOpenSvnChanges}
                capacityRevision={props.capacityRevision}
                capacityPending={props.capacityPending}
                side={props.pane.side}
                onDriveMenu={props.onDriveMenu}
                onSaveLocation={props.catalogue.saveAction(props.pane.side, fileTab().tab, fileTab().path)}
                onFavorites={props.onFavorites}
                favoritesPickerBinding={props.favoritesPickerBinding}
                commandGateway={coreCommands}
                refreshWorkspace={props.refreshWorkspace}
                onRowClick={(index, modifiers) =>
                  props.onRowClick(props.pane.side, index, modifiers)
                }
                onRowToggle={(index) => props.onRowToggle(props.pane.side, index)}
                onRowActivate={props.onRowActivate}
                onContextMenu={props.onContextMenu}
                onSystemContextMenu={props.onSystemContextMenu}
                defaultSystemContextMenu={props.defaultSystemContextMenu}
                rightClickSelects={props.rightClickSelects}
                onBackgroundClick={() => props.onBackgroundClick(props.pane.side)}
                onEscapeClearSelection={() => props.onEscapeClearSelection(props.pane.side)}
                onBackgroundContextMenu={props.onBackgroundContextMenu}
                onBackgroundSystemContextMenu={props.onBackgroundSystemContextMenu}
                onPointerDragDown={props.onPointerDragDown}
                onColumnWidthsPreview={props.onColumnWidthsPreview}
                onColumnWidthsComplete={props.onColumnWidthsComplete}
                renaming={props.renaming}
                onRenameText={props.onRenameText}
                onRenameKey={props.onRenameKey}
                onRenameEditorUnmounted={props.onRenameEditorUnmounted}
                onRenameRowResolved={props.onRenameRowResolved}
                registerRenameRowResolver={props.registerRenameRowResolver}
                registerDropTargetResolver={props.registerDropTargetResolver}
                dropTarget={props.dropTarget}
                onCursorRow={props.onCursorRow}
                onEditSearch={props.onEditSearch}
                findSources={props.findSources}
                onFindResultsClosed={props.onFindResultsClosed}
              />
            }
          >
            <QuickView
              revision={props.quickViewRevision}
              gitRevision={props.quickViewGitRevision}
              readKey={props.quickViewReadKey}
              withArchivePassword={props.withQuickViewArchivePassword}
              onControllerReady={props.onQuickViewControllerReady}
              onBarClosed={props.onQuickViewBarClosed}
            />
          </Show>
            )}
          </Show>
        )}
      </Show>
    </section>
    </div>
  );
}

interface AppProps {
  initialFolderTree: FolderTreeLayout;
  initialContextMenuMode: ContextMenuMode;
  initialMouseBackButton: MouseBackButton;
  initialClipboard: ClipboardSettings | undefined;
  /** Whether the boot-time `Query::Settings` snapshot says the first-run
   *  intro has not been dismissed yet — decided before mount (`shouldShowIntro`)
   *  so the dialog either exists or doesn't from the very first frame. */
  initialShowIntro: boolean;
  /** Persisted pane geometry from that same pre-render settings snapshot. */
  initialPaneSplitPercent: number;
  /** Whether that snapshot says the function-key bar starts hidden. */
  initialFnBarHidden: boolean;
  initialCommandDock: boolean;
  initialPinnedCommands: string[];
  /** Listing column widths from that snapshot; `null` keeps the stylesheet defaults (UX-23). */
  initialColumnWidths: ColumnWidths | null;
}

function App(props: AppProps) {
  const [workspace, { refetch }] = createResource(loadWorkspace);
  const [folderTreeLayout, setFolderTreeLayout] = createSignal(props.initialFolderTree);
  const [treeWidths, setTreeWidths] = createStore<Partial<Record<"shared" | PaneSide, number>>>({});
  const [openTreeMenus, setOpenTreeMenus] = createSignal(0);
  const treeMenuOpenChange = (open: boolean) => setOpenTreeMenus(count => count + (open ? 1 : -1));
  const treeSubscribers = new Map<string, () => void>();
  const subscribeTree: SubscribeFolderTree = (view, refresh) => {
    const address = treeViewAddress(view);
    treeSubscribers.set(address, refresh);
    return () => { if (treeSubscribers.get(address) === refresh) treeSubscribers.delete(address); };
  };
  onMount(() => {
    const listener = onFolderTreeChanged(view => {
      resolver.invalidateCache();
      treeSubscribers.get(treeViewAddress(view))?.();
    });
    onCleanup(() => {
      void listener.then(unlisten => unlisten(), () => undefined);
    });
  });
  const [gitSettings, { refetch: refetchGitSettings }] = createResource(async () => {
    const result = await query("GitSettings").catch(() => undefined);
    return result && typeof result === "object" && "GitSettings" in result
      ? result.GitSettings : undefined;
  });
  const [gitChangesOpen, setGitChangesOpen] = createSignal(false);
  const [gitHistoryOpen, setGitHistoryOpen] = createSignal(false);
  const [gitRevisionOpen, setGitRevisionOpen] = createSignal(false);
  const [gitWorktreeOpen, setGitWorktreeOpen] = createSignal(false);
  const [pendingGitStageConfirm, setPendingGitStageConfirm] = createSignal<
    import("./generated/api").GitStageConfirmationPrompt | null
  >(null);

  function handleGitStageOrWorktreeResult(result: unknown) {
    if (!result || typeof result !== "object") return;
    if ("GitIndexOutcome" in result) {
      const outcome = (result as { GitIndexOutcome: import("./generated/api").GitIndexOutcome }).GitIndexOutcome;
      if (outcome.status === "confirmation_required") {
        setMessage(null);
        setPendingGitStageConfirm(outcome.prompt);
      } else {
        setPendingGitStageConfirm(null);
        setMessage(outcome.message);
        if (outcome.status === "applied") void refetch();
      }
      return;
    }
    if ("GitWorktreeOpened" in result) {
      const opened = (result as { GitWorktreeOpened: import("./generated/api").GitWorktreeOpenOutcome }).GitWorktreeOpened;
      if (opened.message) setMessage(opened.message);
      void refetch();
    }
  }

  async function resolveShellGitStageConfirm(confirmed: boolean) {
    setPendingGitStageConfirm(null);
    try {
      const result = await coreCommands.dispatch({ ConfirmGitStage: { confirmed } });
      handleGitStageOrWorktreeResult(result);
    } catch (error) {
      setMessage(String(error));
    }
  }
  const [svnSettings, { refetch: refetchSvnSettings }] = createResource(async () => {
    const result = await query("SvnSettings").catch(() => undefined);
    return result && typeof result === "object" && "SvnSettings" in result
      ? result.SvnSettings : undefined;
  });
  const [vcsQuickActionsSettings, { refetch: refetchVcsQuickActionsSettings }] = createResource(async () => {
    const result = await query("VcsQuickActionsSettings").catch(() => undefined);
    return result && typeof result === "object" && "VcsQuickActionsSettings" in result
      ? result.VcsQuickActionsSettings : undefined;
  });
  const [userCommandsSnapshot, { refetch: refetchUserCommands }] = createResource(async () => {
    const result = await query("UserCommands").catch(() => undefined);
    return result && typeof result === "object" && "UserCommands" in result
      ? result.UserCommands
      : { commands: [], path: null, load_error: null };
  });
  const [pinnedCommands, setPinnedCommands] = createSignal<string[]>(props.initialPinnedCommands);
  const [pendingUserCommandConfirm, setPendingUserCommandConfirm] = createSignal<{
    plan: UserCommandRunPlan;
    scope?: ContextScope;
  } | null>(null);

  function handleUserCommandOutcome(
    outcome: import("./generated/api").UserCommandRunOutcome,
    scope?: ContextScope,
  ) {
    if (outcome.kind === "confirmation_required") {
      setMessage(null);
      setPendingUserCommandConfirm({ plan: outcome.plan, scope });
    } else if (outcome.kind === "started_capture") {
      setMessage(null);
      void dockRuns.refresh();
      dockRuns.setSelected(outcome.run_id);
    } else if (outcome.kind === "launched_detached" || outcome.kind === "launched_terminal") {
      setMessage(`Launched ${outcome.plan.title}`);
    }
  }

  async function runUserCommand(
    id: string,
    options?: { scope?: ContextScope; confirmed?: boolean },
  ) {
    try {
      const result = await coreCommands.dispatch({
        RunUserCommand: {
          id,
          scope: options?.scope ?? null,
          dry_run: false,
          confirmed: options?.confirmed ?? false,
        },
      });
      if (result && typeof result === "object" && "UserCommandOutcome" in result) {
        handleUserCommandOutcome(result.UserCommandOutcome, options?.scope);
      }
    } catch (error) {
      setMessage(String(error));
    }
  }

  function activateCommandOrUserCommand(id: string) {
    if (id.startsWith(USER_COMMAND_PIN_PREFIX)) {
      void runUserCommand(id.slice(USER_COMMAND_PIN_PREFIX.length));
      return;
    }
    void activateShellCommand(id);
  }
  const [svnChangesOpen, setSvnChangesOpen] = createSignal(false);
  const [managedFoldersOpen, setManagedFoldersOpen] = createSignal(false);
  const [managedInitialSection, setManagedInitialSection] = createSignal<"folders" | "scan">("folders");
  const [managedReclaimableCount, setManagedReclaimableCount] = createSignal(0);

  async function openGitChanges(pane?: PaneSide) {
    try {
      await coreCommands.dispatch({ OpenGitChanges: { pane: pane ?? resolveActiveSide() } });
      setGitChangesOpen(true);
    } catch (error) {
      setMessage(String(error));
    }
  }
  async function openSvnChanges(pane?: PaneSide) {
    try {
      await coreCommands.dispatch({ OpenSvnChanges: { pane: pane ?? resolveActiveSide() } });
      setSvnChangesOpen(true);
    } catch (error) {
      setMessage(String(error));
    }
  }
  const requestListingWorkspaceRefresh = createSingleFlightTrailingRequest(() => refetch());
  const refreshWorkspaceForChrome = async (): Promise<WorkspaceSnapshot> => {
    const refreshed = await refetch();
    if (refreshed == null) throw new Error("Workspace refresh returned no snapshot");
    return refreshed;
  };
  const [liveSplitPercent, setLiveSplitPercent] = createSignal(props.initialPaneSplitPercent);
  const [paneSplitError, setPaneSplitError] = createSignal<string | null>(null);
  const paneSplitPersistence = createPaneSplitPersistence({
    write: (percent) => persistPaneSplitSetting(updateSettings, percent),
    onSuccess: () => setPaneSplitError(null),
    onFailure: (error) =>
      setPaneSplitError(error instanceof Error ? error.message : String(error)),
  });
  const completePaneSplit = (percent: number) =>
    completePaneSplitPersistence(
      paneSplitPersistence,
      () => setPaneSplitError(null),
      percent,
    );
  // UX-23: one set of column widths for both panes, held as root custom
  // properties; a completed drag persists through core like the split does.
  applyColumnWidths(document.documentElement.style, props.initialColumnWidths);
  const [columnWidthsError, setColumnWidthsError] = createSignal<string | null>(null);
  const columnWidthsPersistence = createColumnWidthsPersistence({
    write: (widths) => persistColumnWidths(updateSettings, widths),
    onSuccess: () => setColumnWidthsError(null),
    onFailure: (error) =>
      setColumnWidthsError(error instanceof Error ? error.message : String(error)),
  });
  const previewColumnWidths = (widths: ColumnWidths) =>
    applyColumnWidths(document.documentElement.style, widths);
  const completeColumnWidths = (widths: ColumnWidths) => {
    previewColumnWidths(widths);
    void columnWidthsPersistence.persist(widths);
  };
  // Function-key bar: visibility is read once before first render and kept live
  // when the Settings toggle writes it; its buttons are a projection of the
  // command registry, loaded once and refreshed after in-app keymap editing.
  const [fnBarHidden, setFnBarHidden] = createSignal(props.initialFnBarHidden);
  const [dockEnabled, setDockEnabled] = createSignal(props.initialCommandDock);
  const [contextMenuMode, setContextMenuMode] = createSignal<ContextMenuMode>(
    props.initialContextMenuMode,
  );
  const [mouseBackButton, setMouseBackButton] = createSignal<MouseBackButton>(
    props.initialMouseBackButton,
  );
  const [clipboardSettings, setClipboardSettings] = createSignal(props.initialClipboard);
  const updates = createUpdates();
  onMount(() => onCleanup(updates.start()));
  const [fnBarCommands, { refetch: refetchCommands }] = createResource(() => loadAllCommands());
  const dockBindings = createMemo(() => commandDockBindings(fnBarCommands() ?? []));
  const paneSwitchBindings = createMemo(() =>
    new Set(fnBarCommands()?.find(command => command.id === "panel.switch")?.bindings));
  const dockBindingHint = (id: string) => fnBarCommands()?.find(command => command.id === id)?.bindings[0];
  // Must come after fnBarCommands: createMemo runs at once, so reading it
  // earlier throws "Cannot access before initialization" on startup.
  const pinnedToolbar = createMemo(() =>
    splitPinnedToolbarActions(
      pinnedCommands(),
      userCommandsSnapshot()?.commands ?? [],
      fnBarCommands() ?? [],
    ),
  );
  const [contextMenuIntent, setContextMenuIntent] = createSignal<ContextMenuIntent | null>(null);
  // The pane background's folder menu (pane-mouse-actions). Never open at the
  // same time as the row menu; each open closes the other.
  const [folderMenuIntent, setFolderMenuIntent] = createSignal<FolderContextMenuIntent | null>(null);
  // A New folder / New file prompt opened from a folder menu: submit validates
  // this captured scope first, so a moved pane refuses instead of creating
  // somewhere else. Null for prompts opened any other way.
  let folderNamePrompt: { id: string; token: number } | null = null;
  const refreshShellSettings = async () => {
    try {
      const settings = await loadSettingsSnapshot();
      setFnBarHidden(fnBarHiddenFromSettings(settings));
      setFolderTreeLayout(settings.ui.folder_tree ?? "off");
      resolver.invalidateCache();
      setDockEnabled(settings.ui.command_dock ?? true);
      setContextMenuMode(settings.ui.context_menu ?? "quickthorn");
      applyTcCompat(settings);
      applyDateTimeFormat(settings.ui);
      setMouseBackButton(settings.ui.mouse_back_button ?? "previous");
      setClipboardSettings(settings.clipboard);
      dock.refreshState(value => value + 1);
    } catch {
      // A settings read failure leaves the last-known visibility in place —
      // the statusbar config-diagnostics line already reports the store fault.
    }
  };
  const [pending, setPending] = createSignal<readonly string[]>([]);
  const [message, setMessage] = createSignal<string | null>(null);
  const [dragState, setDragState] = createSignal(emptyDragState());
  const [dragFeedback, setDragFeedback] = createSignal<DragFeedback | null>(null);
  // The exact child directory or pane folder the drag would drop into, published
  // by the same controllers, from the same destination, as each drop submits.
  const [dropTarget, setDropTarget] = createSignal<DropTargetFeedback | null>(null);
  const [favoriteDropSnapshot, setFavoriteDropSnapshot] = createSignal(emptyFavoriteDropMenu());
  const [favoriteDropFeedback, setFavoriteDropFeedback] = createSignal<string | null>(null);
  const [droppedFavoriteState, setDroppedFavoriteState] = createSignal<DroppedFavoriteState | null>(null);
  const droppedFavoriteOffer = new DroppedFavoriteOffer({query, execute, changed: setDroppedFavoriteState,
    canPresent: () => !document.querySelector("dialog[open]") && !coreCommands.transfers.state(), message: setMessage});
  const favoriteDropMenu = new FavoriteDropMenuController({query, changed: setFavoriteDropSnapshot,
    feedback: setFavoriteDropFeedback, message: setMessage,
    hitTest: (x, y) => nativeDropTarget({x, y})});
  const favoriteTransfers = new FavoriteDropTransfers({
    capture: source => coreCommands.capture(() => invoke<number>("drag_prepare", {source, requireNative: false})),
    claim: id => invoke<number>("drag_claim", {id}),
    cancel: id => invoke("drag_cancel", {id}),
    finish: (id, accepted) => invoke("drag_finish", {id, accepted}),
    menu: favoriteDropMenu, requests: coreCommands.transfers, query, message: setMessage,
    controlDrop: async handoff => {
      if (document.querySelector("dialog[open]") || coreCommands.transfers.state()) {
        setMessage("Close the open dialog before saving a dropped folder."); return false;
      }
      const accepted = await droppedFavoriteOffer.open(handoff);
      if (!accepted) setMessage("Finish the current dropped-folder offer first.");
      return accepted;
    },
  });
  const [dropQuestion, setDropQuestion] = createSignal<DropQuestion | null>(null);
  /** Null when drops need no question (`ui.confirm_drop` is off). */
  const askBeforeDrop = (drop: Omit<DropQuestion, "answer">): Promise<boolean> | null => {
    if (tcCompat().confirm_drop !== true) return null;
    dropQuestion()?.answer(false);
    return new Promise(resolve => setDropQuestion({
      ...drop,
      answer: accepted => { setDropQuestion(null); resolve(accepted); },
    }));
  };
  const dragDrop = createDragDropOrchestrator({
    state: dragState,
    setState: setDragState,
    confirm: operation => askBeforeDrop({ move: operation.effect === "move", folder: operation.destination?.path }),
    transfer: (intent) => coreCommands.transfer(intent),
    refreshWorkspace: refreshWorkspaceForChrome,
    publishFeedback: setDragFeedback,
    publishTarget: setDropTarget,
    onExecuted: handleExecutedCommand,
    onError: setMessage,
  });
  const dragOver = (request: DropRequest) => dragDrop.over(request);
  const dropOnPane = (request: DropRequest) => void dragDrop.drop(request);
  const nativeDrag = new NativeDragController({
    prepare: source => coreCommands.capture(() => invoke<number>("drag_prepare", {source})),
    start: (id, x, y) => invoke("drag_start", {id, x, y}),
    cancel: id => invoke("drag_cancel", {id}),
    finish: (id, accepted) => invoke("drag_finish", {id, accepted}),
    confirm: (destination, paths, move) => askBeforeDrop({ move, count: paths.length, folder: destination.path }),
    importFiles: async (destination, paths, move) => {
      const result = await coreCommands.dispatch({ImportFiles: {destination, sources: paths,
        intent: move ? "Move" : "Copy", conflict: "Ask", error: "Continue"}});
      if (result == null || !("JobQueued" in result)) throw new Error("The dropped files did not return a queued job.");
      return result.JobQueued;
    },
    feedback: setDragFeedback,
    target: setDropTarget,
    message: setMessage,
    accepted: job => { void queue.onJobUpdated(job); },
    sourceEnded: () => pointerDrag.cancel(),
    // A drop onto a pane leaves the edited row like a click-away: the inline
    // rename draft parks with its text and is never committed.
    dropped: () => suspendRename("left-the-row"),
    favoriteHover: (event, target) => favoriteDropMenu.hover(event.id, target, event.recorded === true && event.shift && !event.ctrl, event.x, event.y),
    favoriteDrop: async (event, target) => {
      await favoriteTransfers.nativeDrop(event, target);
    },
    favoriteEnd: () => favoriteDropMenu.finish(),
  });
  const beginNativeDrag = (source: FileSource, kind: ProviderKind, x: number, y: number) => nativeDrag.begin(source, kind, x, y);
  const pointerDrag = new PointerDrag({native: beginNativeDrag, start: source => dragDrop.start(source),
    capture: (source, gesture) => favoriteTransfers.capturePointer(source, gesture),
    cancelCapture: gesture => favoriteTransfers.cancelPointer(gesture),
    // Dragging a row away parks a pending inline rename; it never commits it.
    began: () => suspendRename("left-the-row"),
    over: request => dragDrop.over(request), drop: request => void dragDrop.drop(request), cancel: () => dragDrop.cancel(),
    leave: pane => dragDrop.leave(pane),
    favoriteHover: hover => favoriteDropMenu.hover(-hover.gesture, hover.target, hover.shift && !hover.ctrl, pointerDropPosition.x, pointerDropPosition.y),
    favoriteDrop: hover => { void favoriteTransfers.pointerDrop(hover); },
    favoriteEnd: () => favoriteDropMenu.finish()});
  const pointerDropPosition = {x: 0, y: 0};
  const pointerDragDown = (source: FileSource, kind: ProviderKind, x: number, y: number) => pointerDrag.down(source, kind, x, y);
  function nativeDropTarget(event: {x: number; y: number}): ShellDropTarget | null {
    return resolveDropTarget(document.elementFromPoint(event.x, event.y), hit => paneDropTarget(hit, event));
  }
  function paneDropTarget(hit: Element, event: {x: number; y: number}): FileDestination | null {
    const element = hit.closest<HTMLElement>(".pane[data-side]");
    const side = element?.dataset.side;
    const snapshot = workspace();
    if ((side !== "left" && side !== "right") || snapshot == null || workspace.error != null) return null;
    const pane = snapshot[side];
    const tab = pane.tabs.find(tab => tab.tab === pane.active_tab);
    if (tab == null || tab.path == null || tab.route.kind !== "file") return null;
    const folder: DropFolder = {pane: side, tab: tab.tab, path: tab.path};
    // The pane resolves the row under the pointer against its rendered window:
    // a child directory, the pane folder, or no target at all.
    const resolve = dropTargetResolvers.get(`${side}:${tab.tab}`);
    return resolve == null ? folder : resolve(folder, event.x, event.y);
  }
  const dropTargetResolvers = new Map<string, DropTargetResolver>();
  function registerDropTargetResolver(pane: PaneSide, tab: number, resolve: DropTargetResolver): () => void {
    const key = `${pane}:${tab}`;
    dropTargetResolvers.set(key, resolve);
    return () => {
      if (dropTargetResolvers.get(key) === resolve) dropTargetResolvers.delete(key);
    };
  }
  // Shell queue attach status — surface prepare/attach failures in the statusbar.
  const [queueError, setQueueError] = createSignal<string | null>(null);
  const [writesAvailable, setWritesAvailable] = createSignal(true);
  // Startup failures. Queue and connections have dedicated surfaces;
  // these are the remaining shell-owned diagnostics, which otherwise fail
  // completely silently — see `overlays/diagnostics.ts` for why the statusbar
  // and not only the Config UI.
  const [configProblems, setConfigProblems] = createSignal<ConfigProblem[]>([]);
  // The saved-connection recovery notice is local to this process. Its state
  // remembers dismissal even if diagnostics are read again during this launch.
  const [reconnectNotice, setReconnectNotice] = createSignal(initialReconnectNoticeState());
  const [managedStartupNotice, setManagedStartupNotice] = createSignal(
    initialManagedStartupNoticeState(),
  );
  // The diagnostics *read* failing is its own fact, distinct from any store
  // having failed to load — see the catch in `onMount`.
  const [diagnosticsError, setDiagnosticsError] = createSignal<string | null>(null);
  // Pending prompted command id while its argument dialog is open; null =
  // closed. mkdir/create use the name dialog, file.pack the Pack dialog and
  // select.pattern[_deselect] the pattern dialog (`argumentPromptKind`).
  // `file.rename` never lands here — its name comes from the row's inline
  // editor (`paneRenameDraft.ts`), reached through `onNeedsRename` below.
  const [namePromptId, setNamePromptId] = createSignal<string | null>(null);
  let initialLinkKind: "junction" | undefined;
  let contextPackPrompt: { intent: ContextMenuIntent; finish: () => void } | undefined;
  const [createOpenInEditorDefault, setCreateOpenInEditorDefault] = createSignal(false);
  let lastSeenEditorNoticeSeq = 0;
  createEffect(() => {
    const ws = workspace.error == null ? workspace() : undefined;
    const notice = ws?.editor_notice;
    if (notice != null && notice.seq > lastSeenEditorNoticeSeq) {
      lastSeenEditorNoticeSeq = notice.seq;
      setMessage(
        notice.error.action
          ? `${notice.error.reason} ${notice.error.action}`
          : notice.error.reason,
      );
    }
  });
  /** Prefill for the Pack dialog, captured when it opens. */
  const [archiveDefaults, setArchiveDefaults] = createSignal<Awaited<ReturnType<typeof archivePromptDefaults>>>();
  const [attributesPromptDefaults, setAttributesPromptDefaults] = createSignal<{
    targetSummary: string;
    capabilities: LocationCapabilities;
  }>({
    targetSummary: "Current selection",
    capabilities: { set_mtime: false, set_windows_attrs: false, set_posix_mode: false },
  });
  const [splitPromptDefaults, setSplitPromptDefaults] = createSignal<{
    sourceName: string;
    destinationDir: string | null;
  }>({ sourceName: "Current file", destinationDir: null });
  const [combinePromptDefaults, setCombinePromptDefaults] = createSignal<{
    inputSummary: string;
    destination: string;
  }>({ inputSummary: "Selected parts", destination: "" });
  /**
   * The workspace's ONE inline rename draft. Held here, not in a row: rows are
   * keyed positionally by `<Index>`, so a draft that lived on one would move to
   * whatever object the listing recycled into that slot.
   */
  const [renameDraft, setRenameDraft] = createSignal<PaneRenameDraft | null>(null);
  /**
   * The row a context-menu Rename was invoked on, resolved through the pane
   * that renders it. Set just before routing the command, consumed once.
   */
  let renameTargetToOpen: RenameTarget | null = null;
  /**
   * Per-pane row resolvers. The shell holds captured row identities, but only
   * a panel can build one from the window it renders, so the panel registers
   * the resolver and the shell asks for the row it needs.
   */
  const renameRowResolvers = new Map<string, (index: number) => RenameTarget | null>();
  /**
   * Per-pane revealers, registered alongside the resolvers. Only the panel owns
   * the scroller, so moving the listing to an absolute index is its job; only
   * the shell knows *when* (opening or Resuming a rename, never a user scroll
   * the draft is supposed to suspend on).
   */
  const renameRowRevealers = new Map<string, (index: number) => void>();
  /**
   * The row the pane's window currently holds at the draft's captured index,
   * as last reported. Reconciliation compares this against the draft's
   * captured identity; `undefined` means no window has reported yet.
   */
  const [renameRow, setRenameRow] = createSignal<RenameTarget | null | undefined>(undefined);
  /**
   * The active pane's cursor row, as last reported by the panel that renders
   * it. Its source scope fences a fresh core capture before opening a rename;
   * its cached cursor position and name never choose the editor's target.
   */
  const [cursorRenameTarget, setCursorRenameTarget] = createSignal<RenameTarget | null>(null);
  /** The captured target whose Resume is mid-flight (double-Resume guard). */
  let resumeInFlight = false;
  // First-run intro visibility. Closed by `IntroOverlay`'s own dismissal
  // path (`onDismissed`), never written here directly.
  const [introOpen, setIntroOpen] = createSignal(props.initialShowIntro);
  // Discoverability overlays (palette / hotlist / history) — mutually
  // exclusive with each other and with the name prompt / intro for chord
  // feeding (`shouldSuppressChords`).
  const [paletteOpen, setPaletteOpen] = createSignal(false);
  const [paletteQuery, setPaletteQuery] = createSignal("");
  const dock = createCommandDock({
    scope: () => {
      const current = workspace.error == null ? workspace() : undefined;
      return current ? dockScope(current) : undefined;
    },
    visible: dockEnabled, query, dispatch,
    dispatchInScope: (scope, command, current) => coreCommands.dispatchDock(scope, command, current),
    openPalette: text => {
      setPaletteQuery(text);
      setPaletteOpen(true);
    },
    focusPane: () => focusPaneRows(resolveActiveSide()),
    refreshWorkspace: () => void refetch(),
    onRunStarted: () => void dockRuns.refresh(),
  });
  const dockRuns = createCommandDockRuns({
    query, dispatch, scope: dock.scope, canAutoOpen: () => dock.hasFocus() && !dock.popover(),
    onError: dock.setMessage, onNotice: dock.setNotice,
    openTerminal: scope => coreCommands.dispatchDock(scope,
      { Execute: { id: "shell.open_terminal" } }, () => dock.scope() === scope),
  });
  onMount(() => {
    const listener = onCmdlineRunUpdated(dockRuns.onRunUpdated);
    void listener.then(() => dockRuns.refresh()).catch(error => dock.setMessage(errorText(error)));
    onCleanup(() => { void listener.then(unlisten => unlisten()).catch(() => undefined); });
  });

  onMount(() => {
    const refreshGit = () => { void coreCommands.dispatch("AppFocused").catch(() => undefined); };
    window.addEventListener("focus", refreshGit);
    onCleanup(() => window.removeEventListener("focus", refreshGit));
  });

  async function activateDockEntry(id: string) {
    const current = dock.entryGuard();
    try {
      const result = await execute(id);
      if (!current() || shouldSuppressChords(overlayChordState())) return;
      dock.handleEntry(id, result && "CmdlineInsertText" in result ? result.CmdlineInsertText : undefined);
    } catch (error) { setMessage(errorText(error)); }
  }
  const [helpOpen, setHelpOpen] = createSignal(false);
  const [hotlistOpen, setHotlistOpen] = createSignal(false);
  const [hotlistCapture, setHotlistCapture] = createSignal<Promise<FolderOpenContext>>();
  const [hotlistRelocation, setHotlistRelocation] = createSignal<FavoriteRelocationHandoff>();
  const [hotlistPane, setHotlistPane] = createSignal<PaneSide>();
  const [hotlistManage, setHotlistManage] = createSignal(false);
  const [favoriteChordFailure, setFavoriteChordFailure] = createSignal<FavoriteChordFailure>();
  const [favoriteChordProgress, setFavoriteChordProgress] = createSignal<FavoriteChordProgress>();
  const [hotlistFeedback, setHotlistFeedback] = createSignal<FavoriteMutationResult>();
  const [hotlistAdd, setHotlistAdd] = createSignal(false);
  const [hotlistMode, setHotlistMode] = createSignal<FolderOpenMode>();
  const [hotlistSource, setHotlistSource] = createSignal<"favorites" | "project">("favorites");
  const [favoritesQuickMenu, setFavoritesQuickMenu] = createSignal<{
    capture: Promise<FolderOpenContext>; origin: HTMLElement; anchor: () => DOMRect | undefined; initialFocus: "first" | "last";
  }>();
  const [historyOpen, setHistoryOpen] = createSignal(false);
  const [locationsOpen, setLocationsOpen] = createSignal(false);
  const [networkLocationDraft, setNetworkLocationDraft] =
    createSignal<NetworkLocationDraft | null>(null);
  const [networkingAutorunActive, setNetworkingAutorunActive] = createSignal(false);
  const [networkingClipboard, setNetworkingClipboard] = createSignal<string | null>(null);
  const [locationsRevision, setLocationsRevision] = createSignal(0);
  const [locationsEventGeneration, setLocationsEventGeneration] = createSignal(0);
  /** A catalogue row, addressed inside one pane's body — never globally. */
  const catalogueRowSelector = (pane: PaneSide, id: string): string =>
    `[data-testid="catalogue-${pane}"] [data-row-id=${JSON.stringify(id)}]`;
  /**
   * The one open mount chooser (N19), raised either by a row that already
   * lists several mounts or by core's own `AmbiguousMount` refusal.
   */
  const [mountChoice, setMountChoice] = createSignal<{
    title: string;
    address: string;
    candidates: CatalogueMount[];
    pane: PaneSide;
    /** Where focus goes back to — scoped to the pane that asked. */
    focusSelector: string;
  } | null>(null);
  /**
   * What a Network/Server pane body reaches the shell through.
   *
   * A getter, not a snapshot: `revision` must stay reactive so a
   * `LocationsChanged` invalidation re-reads the catalogue in place.
   */
  /**
   * The active pane's route kind when it is a catalogue, else null — the one
   * place the shell asks "are file commands available here?".
   */
  const activeRouteKind = (): "file" | "git_revision" | "network" | "server" | "unavailable" | "trash" | null => {
    const ws = workspace.error != null ? null : workspace();
    if (ws == null) return null;
    const pane = ws.active_side === "left" ? ws.left : ws.right;
    const route = pane.tabs.find((tab) => tab.tab === pane.active_tab)?.route;
    return route?.kind ?? null;
  };
  coreCommands.setTrashRouteActiveCheck(() => activeRouteKind() === "trash");

  const activeCatalogueRouteKind = (): "network" | "server" | null => {
    const kind = activeRouteKind();
    return kind === "network" || kind === "server" ? kind : null;
  };

  const paneHasFileRoute = (side: PaneSide): boolean => {
    const ws = workspace.error != null ? null : workspace();
    if (ws == null) return false;
    const pane = side === "left" ? ws.left : ws.right;
    const tab = pane.tabs.find((t) => t.tab === pane.active_tab);
    return tab?.route.kind === "file" || tab?.route.kind === "git_revision";
  };

  async function runTrashCommand(
    commandId: "trash.restore" | "trash.restore_to" | "trash.purge" | "trash.empty",
    capture: TrashCapture,
  ): Promise<void> {
    setMessage(null);
    const mark = confirmDeleteGate.mark(capture.tab);
    const args = commandId === "trash.purge" || commandId === "trash.empty"
      ? { capture, confirmed: false }
      : { capture };
    try {
      await execute(commandId, args);
      handleExecutedCommand(commandId);
    } catch (err) {
      const target = confirmationRequiredTarget(err);
      if (target != null && (commandId === "trash.purge" || commandId === "trash.empty")) {
        confirmDeleteGate.request(
          {
            commandId,
            target,
            reason: confirmationRequiredReason(err) ?? undefined,
            trashCapture: capture,
          },
          mark,
        );
        return;
      }
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function focusTrashPane(side: PaneSide, tab?: number): Promise<void> {
    const ws = workspace.error != null ? null : workspace();
    if (ws == null) return;
    const targetTab = tab ?? ws[side].active_tab;
    if (ws.active_side === side && ws[side].active_tab === targetTab) return;
    try {
      await execute("tab.activate", { tab: targetTab });
      handleExecutedCommand("tab.activate", undefined, { refresh: false });
      await refetch();
    } catch {
      // Leave workspace untouched if the tab closed before focus landed.
    }
  }

  function backFromTrashPane(side: PaneSide, tab: number): void {
    void (async () => {
      await focusTrashPane(side, tab);
      await activateShellCommand("nav.history_back");
    })();
  }

  type ShortcutOffer = { tab: number; path: string; draft: NetworkLocationDraft };
  const [shortcutOffers, setShortcutOffers] = createSignal<Partial<Record<PaneSide, ShortcutOffer>>>({});
  function networkOpened(pane: PaneSide, draft?: NetworkLocationDraft) {
    setShortcutOffers(previous => ({ ...previous, [pane]: undefined }));
    handleExecutedCommand("locations.open", pane, { refresh: false });
    void refreshWorkspaceForChrome().then(ws => {
      const current = ws[pane].tabs.find(tab => tab.tab === ws[pane].active_tab);
      if (!current?.path || !draft || !fileTabSnapshot(current)) return;
      const offer: ShortcutOffer = {
        tab: current.tab, path: current.path, draft: { ...draft, addressInput: undefined, connectImmediately: false, intent: "save" },
      };
      setShortcutOffers(previous => ({ ...previous, [pane]: offer }));
    }).catch(error => setMessage(String(error)));
  }

  const catalogueShell = {
    get revision() {
      return locationsRevision();
    },
    onBack: (pane: PaneSide) => void focusTrashPane(pane).then(() => {
      if (resolveActiveSide() === pane) void activateShellCommand("nav.history_back");
    }),
    onNetworkLocation: (draft: NetworkLocationDraft, pane: ExecutedPane) => {
      setLocationsPane(pane);
      setNetworkLocationDraft(draft);
    },
    onManageSaved: openSavedLocations,
    onChooseMount: (pane: PaneSide, target: OpenTarget, candidates: CatalogueMount[]) =>
      setMountChoice({
        title: target.label,
        address: target.address,
        candidates,
        // The pane that asked, not whichever pane is active by the time the
        // modal opens.
        pane,
        focusSelector: catalogueRowSelector(pane, target.id),
      }),
    onOpened: networkOpened,
    saveAction(pane: PaneSide, tab: number, path: string) {
      const offer = shortcutOffers()[pane];
      if (!offer || offer.tab !== tab || offer.path !== path) return undefined;
      return () => {
        setLocationsPane(pane);
        setNetworkLocationDraft(offer.draft);
      };
    },
    /**
     * A refused open. When core refused because the endpoint is mounted more
     * than once, the refusal *is* the question — raise the chooser with the
     * candidates core named rather than reporting a dead end.
     */
    onOpenFailure: (pane: PaneSide, target: OpenTarget, error: unknown) => {
      const candidates = ambiguousMountCandidates(error);
      if (candidates == null) {
        setMessage(error instanceof Error ? error.message : String(error));
        return;
      }
      setMountChoice({
        title: target.label,
        address: target.address,
        candidates,
        pane,
        focusSelector: catalogueRowSelector(pane, target.id),
      });
    },
  };
  const [locationsListenerReady, setLocationsListenerReady] = createSignal(false);
  const [paneCapacityPending, setPaneCapacityPending] = createSignal(true);
  const [paneCapacityRevision, setPaneCapacityRevision] = createSignal(0);
  let capacityRefreshInFlight = false;
  const refreshLocalPaneCapacity = () => {
    if (paneCapacityPending() || capacityRefreshInFlight) return;
    capacityRefreshInFlight = true;
    void refreshPaneCapacity()
      .then((changed) => {
        if (changed) {
          setPaneCapacityRevision((revision) => revision + 1);
        }
      })
      .catch(() => {})
      .finally(() => {
        capacityRefreshInFlight = false;
      });
  };
  /**
   * workspace-network-recovery (tasks 5.1/5.2): the shared recovery snapshot
   * and the startup restore report. `Event::RecoveryChanged` carries only a
   * generation — both are always re-queried on it, so a missed event costs
   * latency, never truth (same contract as `locationsRevision` above).
   */
  const [recoveryRows, setRecoveryRows] = createSignal<RecoveryTabSnapshot[]>([]);
  const [restoreSnapshot, setRestoreSnapshot] = createSignal<RestoreSnapshotResult | null>(null);
  /**
   * The last Stop-retrying outcome per tab. Stored shell-side (not in the
   * banner/panel) so it survives the N13 banner unmounting into the N14
   * pane; `visibleStopOutcome` clears it the moment it would describe a
   * newer attempt or a tab that left the recovery set.
   */
  const [stopOutcomes, setStopOutcomes] = createSignal<Record<number, StopOutcomeLine>>({});

  /** Re-read the bounded recovery snapshot (default window covers any real tab count). */
  async function refreshRecoverySnapshot(): Promise<void> {
    try {
      const result = await query({ RecoverySnapshot: { window: { offset: 0, len: 128 } } });
      if (!("RecoverySnapshot" in result)) return;
      const snapshot = result.RecoverySnapshot;
      if (snapshot.status === "window") setRecoveryRows(snapshot.tabs);
    } catch {
      // Best-effort: a failed read leaves the last truthful rows on screen.
    }
  }

  function recoveryRowOf(pane: PaneSide, tab: number): RecoveryTabSnapshot | null {
    return findRecoveryRow(recoveryRows(), pane, tab);
  }

  /**
   * The shared Stop-retrying dispatch, addressed by attempt id — the
   * provider-owned attempt, never a job-scoped Cancel. Resolves to the
   * disclosure copy (`recoveryStopCopy`: the real outcome plus the affected
   * jobs/tabs scope core snapshotted before acting), or null when core did
   * not answer with a RecoveryStop result. Throws on dispatch failure so an
   * in-dialog caller can show the error beside the control.
   */
  async function dispatchStopRecoveryAttempt(
    row: RecoveryTabSnapshot,
    attemptId: number,
  ): Promise<string | null> {
    const result = await coreCommands.dispatch({
      StopRecoveryAttempt: { path: row.path, attempt: attemptId },
    });
    const text = result != null && "RecoveryStop" in result
      ? recoveryStopCopy(result.RecoveryStop)
      : null;
    if (text != null) {
      setStopOutcomes((previous) => ({ ...previous, [row.tab]: { attempt: attemptId, text } }));
    }
    await refreshRecoverySnapshot();
    return text;
  }

  /**
   * Stop retrying from a pane surface. The pane reports errors through the
   * shell message line and keeps the outcome for the banner/pane to
   * disclose.
   */
  async function stopRecoveryAttempt(row: RecoveryTabSnapshot): Promise<void> {
    const retry = liveRetryFor(row);
    if (retry == null) return;
    try {
      await dispatchStopRecoveryAttempt(row, retry.attempt_id);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /**
   * The transfer-details dialog's Stop retrying (workspace-network-recovery,
   * task 5.3). The attempt's `path` comes from the recovery-snapshot row
   * currently reporting this attempt id — the same routing core documents
   * for the pane path — never guessed from the job's route legs. When no
   * row carries the attempt the resolver returns undefined and the dialog
   * offers no control rather than a dead one.
   */
  function jobStopRetryRun(ref: ProviderRecoveryRef): (() => Promise<string>) | undefined {
    const row = recoveryRows().find((entry) => entry.retry?.attempt_id === ref.attempt_id);
    if (row == null) return undefined;
    return async () => {
      const text = await dispatchStopRecoveryAttempt(row, ref.attempt_id);
      return text ?? "Stop request sent — the queue shows the latest state.";
    };
  }

  /**
   * Re-read the startup restore report and feed the one dismissible count
   * summary (task 5.2). The query itself folds in settled auto-reconnect
   * attempts core-side, so this poll is what moves `pending` entries into
   * `connected`/`reconnect_failures` — polling it IS the startup driver,
   * not a second observer.
   */
  async function refreshRestoreSummary(): Promise<void> {
    let snapshot: RestoreSnapshotResult;
    try {
      const result = await query("RestoreSnapshot");
      if (!("RestoreSnapshot" in result)) return;
      snapshot = result.RestoreSnapshot;
    } catch {
      return;
    }
    setRestoreSnapshot(snapshot);
    let connections: ConnectionInfo[] = [];
    try {
      const listed = await query("Connections");
      if ("Connections" in listed) connections = [...listed.Connections];
    } catch {
      // Without the records, every failure classifies as a plain failure —
      // the count summary stays truthful, just less specific.
      connections = [];
    }
    const text = restoreSummaryText(summarizeRestore(snapshot, connections));
    if (text != null) {
      setReconnectNotice((state) => loadReconnectNotice(state, text));
    }
  }

  /** Startup poll: restore no longer blocks startup, so settled reconnects
   *  arrive after the first paint. Bounded — pending attempts have their
   *  own core-side timeouts; this loop only re-reads their outcomes. */
  let restorePolling = false;
  async function pollRestoreSummary(): Promise<void> {
    if (restorePolling) return;
    restorePolling = true;
    try {
      for (let round = 0; round < 40; round += 1) {
        await refreshRestoreSummary();
        const latest = restoreSnapshot();
        if (latest == null || latest.pending === 0) return;
        await new Promise((resolve) => setTimeout(resolve, 1500));
      }
    } finally {
      restorePolling = false;
    }
  }

  createDesktopRecoveryPoll(workspace, recoveryRows, refreshRecoverySnapshot);

  /** The recovery half of the pane shell — a getter surface, like `catalogueShell`. */
  const recoveryShell = {
    rowOf: (pane: PaneSide, tab: number) => recoveryRowOf(pane, tab),
    stopOutcomeOf: (tab: number) => stopOutcomes()[tab] ?? null,
    onStopRetrying: (row: RecoveryTabSnapshot) => void stopRecoveryAttempt(row),
    onOpenConnections: () => setConnectionsOpen(true),
  };

  // Config UI overlay (group 3 — empty shell; sections' contents are
  // groups 4-7's own tasks). Same mutual-exclusion / chord-suppression
  // membership as the other discoverability overlays.
  const [settingsOpen, setSettingsOpen] = createSignal(false);
  const [settingsTargetId, setSettingsTargetId] = createSignal<string>();
  const [settingsMenuOpen, setSettingsMenuOpen] = createSignal(false);
  const [settingsEntrySection, setSettingsEntrySection] = createSignal<SettingsSectionId | undefined>(
    undefined,
  );
  // Keyboard Help's filters survive a contextual Keymap visit and reset on
  // any independent reopening; the shell owns them because Help unmounts in
  // between. `helpHandoffOpen` is that visit itself — it keeps workspace
  // chords suppressed across the gap where neither dialog is modal, and it
  // is what makes "Back to Keyboard Help" appear for this visit only.
  const [helpFilters, setHelpFilters] = createSignal<HelpFilters>(initialHelpFilters());
  const [helpFocusCommandId, setHelpFocusCommandId] = createSignal<string | null>(null);
  const [keymapTargetCommandId, setKeymapTargetCommandId] = createSignal<string | null>(null);
  const [helpHandoffOpen, setHelpHandoffOpen] = createSignal(false);
  // F3 viewer modal (phase-7-iii). Opened after `view.open` executes; closed
  // via dismissViewer (Esc / Close / re-F3) which also runs `view.close`.
  const [viewerOpen, setViewerOpen] = createSignal(false);
  const [comparisonOpen, setComparisonOpen] = createSignal<{ kind: "diff" | "sync"; args?: Record<string, unknown> }>();
  // Alt+F7 find panel (phase-7-iii). Opened after `find.start` executes.
  // Every close route (Close, X, Escape, re-Alt+F7, jump, feed) hides it
  // without cancelling (workspace-find-redesign 4.1): ONE controller for the
  // workspace session keeps the draft, results and the dialog's place, and
  // while hidden the statusbar watches a running search through it
  // (`FindBackgroundStatus`, rows-free `Query::FindStatus` reads).
  const [findOpen, setFindOpen] = createSignal(false);
  const findController = createWorkspaceFindController();
  const [findSources, setFindSources] = createSignal<readonly string[]>([]);
  onCleanup(findController.subscribe(() => {
    const { coverage, query } = findController.snapshot();
    setFindSources(findSourceLabels(coverage, query));
  }));
  // Ctrl+M multi-rename dialog (phase-7-iii). Opened after
  // `file.multi_rename.preview` executes; Close releases preview and editor state.
  const [multiRenameOpen, setMultiRenameOpen] = createSignal(false);
  // Connection manager (phase-7-iii). Palette-opened via connections.manager_open;
  // no default chord (V2 D12).
  const [connectionsOpen, setConnectionsOpen] = createSignal(false);
  const [managerTarget, setManagerTarget] = createSignal<{ pane: ExecutedPane; nickname?: string }>();
  function openSavedLocations(pane: ExecutedPane, nickname?: string) {
    setManagerTarget({ pane, nickname });
    setConnectionsOpen(true);
  }
  // Properties / Open With dialog (desktop-file-tools). Opened after the
  // `file.properties` / `file.open_with` UI entry command executes; the
  // purpose doubles as the open flag so only one file tool is ever up.
  const [fileToolPurpose, setFileToolPurpose] = createSignal<FileToolPurpose | null>(null);
  // Why Quickthorn's own dialog opened instead of the operating system's, when the
  // Properties route fell back (system-file-properties). `null` for Open With
  // and for a system route that was taken.
  const [fileToolReason, setFileToolReason] = createSignal<string | null>(null);
  // The folder a background menu's Properties fell back for; null means the
  // dialog captures the pane's chosen set as before.
  const [fileToolFolder, setFileToolFolder] = createSignal<FolderTarget | null>(null);
  let fileToolCaptureQueued: (() => void) | undefined;

  function openFileTool(purpose: FileToolPurpose, reason: string | null, folder?: FolderTarget) {
    setFileToolFolder(folder ?? null);
    setFileToolReason(reason);
    if (fileToolPurpose() != null) return;
    return new Promise<void>((resolve) => {
      fileToolCaptureQueued = resolve;
      setFileToolPurpose(purpose);
    });
  }
  // `file.properties` goes through the core route decision, never straight to
  // a dialog: the OS dialog when every chosen entry has an OS path and the
  // route is reachable, Quickthorn's own with the stated reason otherwise.
  const propertiesRouter = createPropertiesRouter({
    query,
    handOff: showSystemProperties,
    source: () => renderedFileSource(resolveActiveSide()),
    openFallback: (reason, folder) => openFileTool("Properties", reason, folder),
    refused: setMessage,
  });
  const [systemMenuAvailable, setSystemMenuAvailable] = createSignal(false);
  const [shellMenuActive, setShellMenuActive] = createSignal(false);
  // Holding the right button opens the Explorer menu, as in Total Commander.
  const explorerMenuDefault = () =>
    systemMenuAvailable() && (contextMenuMode() === "system" || tcCompat().right_click_selects === true);

  // Pre-warm the isolated Windows shell-menu worker whenever Explorer-default
  // mode is active so the first plain right-click avoids the cold DLL load.
  createEffect(() => {
    if (explorerMenuDefault()) {
      void warmSystemShellMenu();
    }
  });

  const [shellMenuLoading, setShellMenuLoading] = createSignal<{ clientX: number; clientY: number } | null>(null);

  // Single shared router so a second right-click supersedes any in-flight build
  // and drops stale delegate/invoke results from an earlier popup.
  const shellMenuRouter = createShellMenuRouter({
    query,
    showPopup: showSystemShellMenu,
    isDarkTheme: isDarkThemeActive,
    onActiveChange: setShellMenuActive,
    onLoadingChange: setShellMenuLoading,
    onUnavailable: setMessage,
    onError: setMessage,
  });

  function activeRowAnchorForSystemMenu(side: PaneSide): {
    clientX: number;
    clientY: number;
    excludeRect?: [number, number, number, number];
  } {
    const list = document.querySelector<HTMLElement>(`[data-testid="${paneRowsTestId(side)}"]`);
    const cursorRow = list?.querySelector<HTMLElement>(".row--cursor");
    if (cursorRow != null) {
      const rect = cursorRow.getBoundingClientRect();
      return {
        clientX: rect.left,
        clientY: rect.bottom,
        excludeRect: [rect.left, rect.top, rect.right, rect.bottom],
      };
    }
    const rect = list?.getBoundingClientRect();
    if (rect != null) {
      return { clientX: rect.left + 24, clientY: rect.top + 32 };
    }
    return { clientX: 64, clientY: 64 };
  }

  async function resolveDelegatedPasteDestination(
    intent: ContextMenuIntent,
    source: FileSource,
    decidedPaths: readonly string[],
  ): Promise<FileDestination | null> {
    if (decidedPaths.length === 1) {
      try {
        const exported = await query({
          ExportFiles: {
            source_id: source.source_id,
            pane: source.pane,
            tab: source.tab,
            generation: source.generation,
            fallback_index: null,
            require_native: true,
          },
        });
        if ("FileExport" in exported && exported.FileExport.entries.length === 1) {
          const entry = exported.FileExport.entries[0];
          if (entry != null) {
            const win = await query({ ListWindow: { tab: intent.tab, offset: intent.index, len: 1 } });
            if ("Window" in win && win.Window.rows[0]?.name === entry.name && win.Window.rows[0].is_dir) {
              return { pane: intent.side, tab: intent.tab, path: entry.path };
            }
          }
        }
      } catch {
        // Fall through to the active pane folder when target metadata cannot be probed.
      }
    }
    return activeFileDestination();
  }

  async function runSystemMenuForItems(
    intent: ContextMenuIntent,
    opts: {
      extendedVerbs: boolean;
      rightButtonHeld?: boolean;
      keyboard: boolean;
      includeQuickthornItems: boolean;
      fallbackToQuickthornMenu: boolean;
      findMode: boolean;
    },
  ): Promise<{ openQuickthornMenuAfter: boolean }> {
    const source = intent.source ?? renderedFileSource(intent.side);
    if (source == null || source.source_id === 0) {
      if (opts.fallbackToQuickthornMenu) {
        return { openQuickthornMenuAfter: true };
      }
      setMessage("Windows Explorer menu is unavailable: no active listing.");
      return { openQuickthornMenuAfter: false };
    }
    let openQuickthornMenuAfter = false;
    const verifyLiveItems = async (
      decidedPaths: readonly string[],
    ): Promise<FileSource | null> => {
      if (!opts.findMode) {
        if (intent.scope == null || !(await validateContextMenuScope(intent))) {
          setMessage("The selection changed while the Explorer menu was open. Try again.");
          return null;
        }
      }
      if (!contextMenuIdentityIsCurrent(intent)) {
        setMessage("The selection changed while the Explorer menu was open. Try again.");
        return null;
      }
      // In directory mode, drop fallback_index so cursor drift or mark changes
      // can never redirect a delegated verb to other files. In Find mode, keep
      // the captured source (shell_menu_route_for_find validates generation,
      // source_id, and exact marks/row).
      const verifySource: FileSource = opts.findMode
        ? source
        : { ...source, fallback_index: null };
      const rechecked = await query({
        ShellMenuRoute: { source: verifySource, probe_support: false },
      });
      if (
        !("ShellMenuRoute" in rechecked) ||
        rechecked.ShellMenuRoute.route !== "System" ||
        !samePathList(rechecked.ShellMenuRoute.paths, decidedPaths)
      ) {
        setMessage("The selection changed while the Explorer menu was open. Try again.");
        return null;
      }
      return verifySource;
    };

    await shellMenuRouter.routeItems(
      source,
      {
        clientX: intent.anchor.x,
        clientY: intent.anchor.y,
        excludeRect: intent.excludeRect,
        extendedVerbs: opts.extendedVerbs,
        rightButtonHeld: opts.rightButtonHeld,
        keyboard: opts.keyboard,
        ...(opts.includeQuickthornItems
          ? {
              quickthornItems: (paths: readonly string[]) =>
                mergedQuickthornItemsForSelection(paths.length, opts.findMode),
            }
          : {}),
      },
      {
        onUnavailable: (reason) => {
          if (opts.fallbackToQuickthornMenu) {
            openQuickthornMenuAfter = true;
            return;
          }
          setMessage(reason);
        },
        onCancelled: () => intent.origin.focus(),
        onInvoked: () => {
          setStale(intent.tab, (n) => n + 1);
          requestListingWorkspaceRefresh();
        },
        onQuickthornAction: async (commandId, decidedPaths) => {
          if (commandId === QUICKTHORN_MORE_MENU_ACTION_ID) {
            openQuickthornMenuAfter = true;
            return;
          }
          const verified = await verifyLiveItems(decidedPaths);
          if (verified == null) return;
          if (opts.findMode) {
            const chosenRes = await query({
              ShellMenuRoute: {
                source: { ...source, fallback_index: null },
                probe_support: false,
              },
            });
            const chosenPaths =
              "ShellMenuRoute" in chosenRes && chosenRes.ShellMenuRoute.route === "System"
                ? chosenRes.ShellMenuRoute.paths
                : null;
            const plan = planFindModeCommandAction(commandId, verified, decidedPaths, chosenPaths);
            if (plan.kind === "refuse") {
              setMessage(plan.message);
              return;
            }
          }
          await activateShellCommand(commandId, opts.findMode ? undefined : intent);
          if (!opts.findMode && (commandId === "file.copy" || commandId === "file.move")) {
            const owner = coreCommands.transfers.state()?.owner;
            if (owner == null) return;
            await new Promise<void>((resolve) =>
              createRoot((dispose) => {
                createEffect(() => {
                  if (coreCommands.transfers.state()?.owner === owner) return;
                  dispose();
                  resolve();
                });
              }),
            );
          }
        },
        onDelegateToQuickthorn: async (commandId, verb, decidedPaths) => {
          const verified = await verifyLiveItems(decidedPaths);
          if (verified == null) return;
          if (opts.findMode) {
            const chosenRes = await query({
              ShellMenuRoute: {
                source: { ...source, fallback_index: null },
                probe_support: false,
              },
            });
            const chosenPaths =
              "ShellMenuRoute" in chosenRes && chosenRes.ShellMenuRoute.route === "System"
                ? chosenRes.ShellMenuRoute.paths
                : null;
            const plan = planFindModeCommandAction(commandId, verified, decidedPaths, chosenPaths);
            if (plan.kind === "refuse") {
              setMessage(plan.message);
              return;
            }
            if (plan.kind === "run_clipboard") {
              await clipboard.run(commandId, plan.source, activeFileDestination());
              return;
            }
            await activateShellCommand(commandId, undefined);
            return;
          }
          if (verb === "paste") {
            const destination = await resolveDelegatedPasteDestination(
              intent,
              verified,
              decidedPaths,
            );
            await clipboard.run("file.clipboard_paste", null, destination);
            return;
          }
          if (verb === "cut" || verb === "copy") {
            await clipboard.run(commandId, verified, activeFileDestination());
            return;
          }
          if (requiresInlineRename(commandId)) {
            if (decidedPaths.length !== 1) {
              setMessage("Rename requires a single selected item.");
              return;
            }
            renameTargetToOpen = resolveRenameTarget(intent.side, intent.tab, intent.index);
          }
          await activateShellCommand(commandId, intent);
        },
      },
    );
    return { openQuickthornMenuAfter };
  }

  async function runSystemMenuForFolder(
    folder: FolderTarget,
    intent: Pick<FolderContextMenuIntent, "side" | "tab" | "anchor" | "origin" | "scope">,
    opts: {
      extendedVerbs: boolean;
      keyboard: boolean;
      includeQuickthornItems: boolean;
      fallbackToQuickthornMenu: boolean;
    },
  ): Promise<{ openQuickthornMenuAfter: boolean }> {
    let openQuickthornMenuAfter = false;
    const verifyLiveFolder = async (decidedPaths: readonly string[]): Promise<boolean> => {
      if (intent.scope == null || !(await validateFolderToken(intent.scope.token))) return false;
      if (!contextMenuIdentityIsCurrent(intent)) {
        setMessage(FOLDER_MENU_STALE_MESSAGE);
        return false;
      }
      const rechecked = await query({
        FolderShellMenuRoute: { folder, probe_support: false },
      });
      if (
        !("ShellMenuRoute" in rechecked) ||
        rechecked.ShellMenuRoute.route !== "System" ||
        !samePathList(rechecked.ShellMenuRoute.paths, decidedPaths)
      ) {
        setMessage(FOLDER_MENU_STALE_MESSAGE);
        return false;
      }
      return true;
    };

    await shellMenuRouter.routeFolder(
      folder,
      {
        clientX: intent.anchor.x,
        clientY: intent.anchor.y,
        extendedVerbs: opts.extendedVerbs,
        keyboard: opts.keyboard,
        ...(opts.includeQuickthornItems ? { quickthornItems: mergedQuickthornItemsForFolder() } : {}),
      },
      {
        onUnavailable: (reason) => {
          if (opts.fallbackToQuickthornMenu) {
            openQuickthornMenuAfter = true;
            return;
          }
          setMessage(reason);
        },
        onCancelled: () => intent.origin.focus(),
        onInvoked: () => {
          setStale(intent.tab, (n) => n + 1);
          requestListingWorkspaceRefresh();
        },
        onQuickthornAction: async (commandId, decidedPaths) => {
          if (commandId === QUICKTHORN_MORE_MENU_ACTION_ID) {
            openQuickthornMenuAfter = true;
            return;
          }
          if (!(await verifyLiveFolder(decidedPaths))) return;
          if (
            (commandId === "file.mkdir" || commandId === "file.create") &&
            intent.scope != null
          ) {
            folderNamePrompt = { id: commandId, token: intent.scope.token };
            await openArgumentPrompt(commandId);
            return;
          }
          await activateShellCommand(commandId);
        },
        onDelegateToQuickthorn: async (commandId, _verb, decidedPaths) => {
          if (!(await verifyLiveFolder(decidedPaths))) return;
          if (commandId === "file.clipboard_paste") {
            await clipboard.run("file.clipboard_paste", null, {
              pane: folder.pane,
              tab: folder.tab,
              path: folder.path,
            });
            return;
          }
          setMessage("That action is not supported on the folder background.");
        },
      },
    );
    return { openQuickthornMenuAfter };
  }

  async function openSystemContextMenu(intent: ContextMenuIntent): Promise<void> {
    if (!systemMenuAvailable()) {
      setMessage("Windows Explorer menu is only available on Windows.");
      return;
    }
    setMessage(null);
    suspendRename("left-the-row");
    dismissOpenContextMenu();
    setFolderMenuIntent(null);
    const explorerDefault = explorerMenuDefault();
    let capturedScope: ContextScope | null = null;
    let openQuickthornMenuAfter = false;
    try {
      if (intent.side !== resolveActiveSide()) {
        await execute("panel.switch");
        handleExecutedCommand("panel.switch", undefined, { refresh: false });
        await refetch();
      }
      const isFindMode = isFindResultsListingKind(activeListingKind());
      if (!isFindMode) {
        const result = await execute("select.context_prepare", contextPrepareArgs(intent));
        if (result == null || !("ContextScope" in result)) return;
        capturedScope = result.ContextScope;
        handleExecutedCommand("select.context_prepare");
        if (capturedScope.parent_only) {
          if (explorerDefault) {
            openQuickthornMenuAfter = true;
          } else {
            setMessage("Windows Explorer menu is unavailable for the parent '..' entry.");
          }
          return;
        }
      }
      if (!contextMenuIdentityIsCurrent(intent)) return;
      const outcome = await runSystemMenuForItems(
        capturedScope == null ? intent : { ...intent, scope: capturedScope },
        {
          extendedVerbs: intent.extendedVerbs === true,
          rightButtonHeld: intent.rightButtonHeld === true,
          keyboard: intent.invocation === "keyboard",
          includeQuickthornItems: explorerDefault,
          fallbackToQuickthornMenu: explorerDefault && !isFindMode,
          findMode: isFindMode,
        },
      );
      openQuickthornMenuAfter = outcome.openQuickthornMenuAfter;
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    } finally {
      if (capturedScope != null) {
        await execute("select.context_release", { token: capturedScope.token }).catch(() => undefined);
      }
    }
    if (openQuickthornMenuAfter) {
      await openContextMenu(intent);
    }
  }

  async function openFolderSystemContextMenu(
    intent: FolderContextMenuIntent,
    extendedVerbs: boolean,
  ): Promise<void> {
    if (!systemMenuAvailable()) {
      setMessage("Windows Explorer menu is only available on Windows.");
      return;
    }
    setMessage(null);
    suspendRename("left-the-row");
    dismissOpenContextMenu();
    setFolderMenuIntent(null);
    const explorerDefault = explorerMenuDefault();
    let capturedScope: ContextScope | null = null;
    let openQuickthornMenuAfter = false;
    try {
      if (intent.side !== resolveActiveSide()) {
        await execute("panel.switch");
        handleExecutedCommand("panel.switch", undefined, { refresh: false });
        await refetch();
      }
      const result = await execute("select.context_prepare", folderContextPrepareArgs(intent));
      if (result == null || !("ContextScope" in result) || result.ContextScope.folder == null) {
        return;
      }
      const folder = result.ContextScope.folder;
      capturedScope = result.ContextScope;
      if (!contextMenuIdentityIsCurrent(intent)) return;
      const outcome = await runSystemMenuForFolder(
        folder,
        { ...intent, scope: capturedScope },
        {
          extendedVerbs,
          keyboard: false,
          includeQuickthornItems: explorerDefault,
          fallbackToQuickthornMenu: explorerDefault,
        },
      );
      openQuickthornMenuAfter = outcome.openQuickthornMenuAfter;
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    } finally {
      if (capturedScope != null) {
        await execute("select.context_release", { token: capturedScope.token }).catch(() => undefined);
      }
    }
    if (openQuickthornMenuAfter) {
      await openFolderContextMenu(intent);
    }
  }

  async function openSystemMenuFromActivePane(): Promise<void> {
    if (!systemMenuAvailable()) {
      setMessage("Windows Explorer menu is only available on Windows.");
      return;
    }
    const side = resolveActiveSide();
    const source = renderedFileSource(side);
    if (source == null || source.source_id === 0) {
      setMessage("Windows Explorer menu is unavailable: no active listing.");
      return;
    }
    let cursorIndex = source.fallback_index;
    if (cursorIndex == null) {
      try {
        const win = await query({ ListWindow: { tab: source.tab, offset: 0, len: 0 } });
        if ("Window" in win && win.Window.cursor_index != null) {
          cursorIndex = win.Window.cursor_index;
        }
      } catch {
        cursorIndex = null;
      }
    }
    if (cursorIndex == null) {
      setMessage("Windows Explorer menu is unavailable: no active item.");
      return;
    }
    const anchor = activeRowAnchorForSystemMenu(side);
    const origin =
      document.querySelector<HTMLElement>(`[data-testid="${paneRowsTestId(side)}"]`) ??
      document.body;
    await openSystemContextMenu({
      side,
      tab: source.tab,
      index: cursorIndex,
      source: { ...source, fallback_index: cursorIndex },
      anchor: { x: anchor.clientX, y: anchor.clientY },
      excludeRect: anchor.excludeRect,
      origin,
      invocation: "keyboard",
      extendedVerbs: false,
    });
  }
  // Ctrl+Q quick-view (first-class-file-preview): enablement is CORE
  // workspace state, read from the snapshot — no local flag to drift or be
  // lost on restart. The shell keeps only a reload revision the inactive
  // pane's preview follows (debounced in the controller). NOT in
  // shouldSuppressChords — workspace chords stay live.
  const quickViewEnabled = () => {
    if (workspace.error != null) return false;
    return workspace()?.quick_view_enabled ?? false;
  };
  const [quickViewRevision, setQuickViewRevision] = createSignal(0);
  let quickViewController: FilePreviewController | null = null;
  // The permanent-delete confirmation core asked for (group 7); null = no
  // prompt. Written only by `confirmDeleteGate` below, never directly — the
  // gate is what keeps "one prompt, one answer" true.
  const [confirmDelete, setConfirmDelete] = createSignal<ConfirmDeleteRequest | null>(null);
  /** Target pane for the open locations overlay (Alt+F1 left / Alt+F2 right). */
  const [locationsPane, setLocationsPane] = createSignal<ExecutedPane>("left");
  // The dialog's own `close()`, handed up by `IntroOverlay.exposeClose` once
  // it mounts — task 8.3's autorun calls this exact function so it drives
  // the same dismissal path the button does, rather than writing the
  // settings flag itself. Null until the overlay has mounted and exposed it.
  let introDismiss: (() => void) | null = null;
  // Per-tab revision counter. Keyed by tab so an event for the left pane does
  // not make the right pane re-read a directory nothing touched — which on a
  // slow network share would be a real cost, not a theoretical one.
  const [revisions, setRevisions] = createStore<Record<number, number>>({});
  const [gitRevisions, setGitRevisions] = createStore<Record<number, number>>({});
  // Bumped by Git markers AND enrichment (column-set cells, thumbnails): the
  // panes re-read their window's decorations on either; Quick View's diff
  // follows Git alone.
  const [decorationRevisions, setDecorationRevisions] = createStore<Record<number, number>>({});
  const clipboard = new ClipboardController({
    gateway: coreCommands, native: clipboardNative,
    message: setMessage,
    accepted: (job) => { void queue.onJobUpdated(job); },
    settled: () => refreshReconciledPanes(),
  });
  function activeFileDestination(): FileDestination | null {
    if (workspace.error != null) return null;
    const snapshot = workspace();
    if (snapshot == null) return null;
    const pane = snapshot.active_side === "left" ? snapshot.left : snapshot.right;
    const tab = pane.tabs.find(tab => tab.tab === pane.active_tab);
    return tab == null || tab.path == null || tab.route.kind !== "file" ? null : {pane: snapshot.active_side, tab: tab.tab, path: tab.path};
  }
  /**
   * Core's own answer to "would `select.restore_previous` succeed on this
   * tab?" — `TabSnapshot.restore_previous_available`, read from the same
   * workspace snapshot the panes render from, for the tab the menu was opened
   * over rather than whichever tab is active now.
   *
   * A bounded flag and nothing else crosses: which rows would come back, and
   * the evidence they were verified against, stay in core. False whenever the
   * snapshot is unavailable, so the menu never offers an action that would
   * refuse with `RestoreUnavailable`.
   */
  function restorePreviousAvailable(side: PaneSide, tab: number): boolean {
    if (workspace.error != null) return false;
    return restorePreviousAvailableFor(workspace(), side, tab);
  }
  function captureClipboardAction(source: FileSource | null = renderedFileSource(resolveActiveSide())) {
    const destination = activeFileDestination();
    return async (id: string): Promise<boolean> => {
      if (!isClipboardCommand(id)) return false;
      await clipboard.run(id, source, destination);
      return true;
    };
  }
  /**
   * What the shell does with a resolved command before core sees it: in a
   * pane showing find results, Refresh is refused and explained (it would
   * drop the results — workspace-find-redesign 5.3 finding 11); the
   * clipboard commands run on the shell's clipboard.
   */
  function captureShellAction(source: FileSource | null = renderedFileSource(resolveActiveSide())) {
    const next = guardFedPaneDispatch(
      activeListingKind,
      (text) => setMessage(text),
      guardInitialReadDispatch(
        () => paneInitialReading(resolveActiveSide()),
        (text) => setMessage(text),
        captureClipboardAction(source),
      ),
    );
    return async (id: string) => {
      if (id === "file.undo" || id === "file.redo") setMessage(null);
      if (await suppressUnavailableUndo(id, query, text => setMessage(text))) return true;
      return next(id);
    };
  }
  const archivePasswords = archivePasswordGate(execute);
  const executeWithArchivePassword: typeof execute = (id, args, chord) =>
    archivePasswords.run(() => execute(id, args, chord));
  const resolver = new ChordResolver({
    captureShellAction: captureShellAction,
    execute: executeWithArchivePassword,
    cacheKey: () =>
      folderTreeLayout() === "off" && document.querySelector('[role="tree"]') == null
        ? "pane"
        : null,
    onFolderOpenProgress: (result, args) => {
      setFavoriteChordProgress(result ? { result, args } : undefined);
    },
    onPlaceResult: result => { void placeFeedback.fromResult(result); },
    onUserCommandOutcome: outcome => { handleUserCommandOutcome(outcome); },
    // The active pane's visible row count is the page PgUp/PgDn move by;
    // the panel owning that pane measures it (`panel/viewports.ts`).
    pageRows: (pane) => pageRows(pane ?? resolveActiveSide()),
    verticalStep: (pane) => verticalStep(pane ?? resolveActiveSide()),
    // Optimistic cursor preview (ADR-0079): relative steps shift the
    // highlight before the round trip so held keys glide. Resolution just
    // named the command; nothing has been dispatched yet, and a failed
    // dispatch is reconciled away by the next authoritative window.
    onWillExecute: (id, rows, discardQueued, inFlight, pane, args) => {
      const side = pane ?? resolveActiveSide();
      const inFlightPreview =
        inFlight?.id === "cursor.up" || inFlight?.id === "cursor.page_up"
          ? -(inFlight.rows ?? 1)
          : inFlight?.id === "cursor.down" || inFlight?.id === "cursor.page_down"
            ? (inFlight.rows ?? 1)
            : inFlight?.id === "cursor.first"
              ? "first"
              : inFlight?.id === "cursor.last"
                ? "last"
                : undefined;
      if (id === "cursor.up" || id === "cursor.page_up") {
        void previewCursorStep(side, -(rows ?? verticalStep(side)), id === "cursor.page_up");
      } else if (id === "cursor.down" || id === "cursor.page_down") {
        void previewCursorStep(side, rows ?? verticalStep(side), id === "cursor.page_down");
      } else if (id === "cursor.first") {
        void previewCursorAbsolute(side, "first", discardQueued ?? false, inFlightPreview);
      } else if (id === "cursor.last") {
        void previewCursorAbsolute(side, "last", discardQueued ?? false, inFlightPreview);
      }
      return previewSelectionCommand(side,id,args,rows,discardQueued ?? false);
    },
  });
  coreCommands.setKeymapInvalidationListener(() => resolver.invalidateCache());
  onCleanup(() => coreCommands.setKeymapInvalidationListener(null));
  // Raised by core's typed `ConfirmationRequired` refusal of a permanent
  // delete, and the only thing that re-issues one confirmed. `onDeleted`
  // runs the same post-execute routing every other command gets, so a
  // confirmed delete refreshes the panes by the ordinary path.
  const confirmDeleteGate = new ConfirmDeleteGate(execute, {
    onPromptChange: setConfirmDelete,
    onError: (text) => setMessage(text),
    onDeleted: (id) => handleExecutedCommand(id),
  });
  const archiveTests = createArchiveTestResults(setMessage);
  const queue = createQueueStore({
    query,
    dispatch,
    onTerminalJob: (job, readDetail) => {
      refreshReconciledPanes();
      refreshLocalPaneCapacity();
      return archiveTests.onTerminalJob(job, readDetail);
    },
  });
  const [cancelJob, setCancelJob] = createSignal<number>();
  function requestJobAction(...[job, action]: Parameters<typeof queue.runJobAction>) {
    if (action === "cancel") setCancelJob(job.id);
    else void queue.runJobAction(job, action).catch(() => { /* The addressed row shows the error. */ });
  }

  // Featured jobs are the ones the band already fetches `TransferDetail` for.
  const incomingFor = (folder: string) =>
    preparingInto((queue.queueSummary()?.featured ?? []).map((id) => queue.transferDetail(id)()), folder);

  const focusedConflictJob = () => {
    const id = queue.focusedConflictId();
    if (id == null) return null;
    return queue.jobs().find((j) => j.id === id) ?? null;
  };

  const observedArchiveJob = createMemo(focusedConflictJob, null, {
    equals: (a, b) => a?.id === b?.id && a?.generation === b?.generation,
  });
  const archiveJobPrompt = createMemo(() => {
    const job = observedArchiveJob();
    if (job?.state !== "AwaitingDecision" || !job.decisions || !("ArchivePassword" in job.decisions)) return null;
    const question = job.decisions.ArchivePassword;
    return {
      archive: question.archive,
      skip: question.purpose === "Read",
      create: question.purpose === "Create",
      rejected: question.purpose === "Read" && question.attempt > 1,
      answer: answerArchiveJob(execute, dispatch, job, question),
    };
  });

  const setStale = (tab: number, next: (n: number) => number) =>
    setRevisions(tab, (current) => next(current ?? 0));
  const refreshReconciledPanes = createReconciledPaneRefresh(
    refreshWorkspaceForChrome,
    tab => setStale(tab, n => n + 1),
    error => setMessage(String(error)),
  );
  onMount(() => {
    const stop = observeClipboardOwnership(
      clipboardNative, refreshReconciledPanes, error => setMessage(String(error)),
    );
    onCleanup(stop);
    onCleanup(guardSelectionCopy(
      () => clipboardPrivacyActive(clipboardSettings()), error => setMessage(String(error)),
    ));
  });

  /**
   * Task 8.3's `QUICKTHORN_UI_AUTORUN=intro` route: wait for the intro to mount
   * and expose its dialog's `close()`, call it (the same call the button's
   * `onClick` makes), then confirm what actually happened rather than
   * assuming success.
   *
   * Important: the dialog closing is *not* proof the settings write landed.
   * A `<dialog>`'s `.close()` flips its `open` attribute unconditionally,
   * even when the `UpdateSettings` dispatch its `close` handler triggers
   * fails (an unwritable settings path, a core refusal) — so reporting
   * `!introOpen()` as success (an earlier version of this function did)
   * prints `INTRO_UI_OK` on a write that never happened. So after the
   * dialog closes, this re-issues `Query::Settings` fresh and requires the
   * persisted flag (`introAutorunSucceeded`) before reporting ok — the same
   * distinction `quickthorn-cli settings` would show a human checking by hand.
   *
   * Polling, not an event: `introDismiss` and `introOpen` are plain
   * variables/signals here, not promises, and this mirrors `acceptance.ts`'s
   * own `waitForRows` — the established shape for "wait on this window's
   * state from outside its render cycle" in this codebase.
   */
  async function runIntroAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 30_000;

    while (introDismiss == null && performance.now() < deadline) {
      await sleep(50);
    }
    if (introDismiss == null) {
      console.error("intro autorun: the intro never exposed its dismissal path");
      await reportIntroResult(false);
      return;
    }

    introDismiss();

    while (introOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (introOpen()) {
      console.error("intro autorun: the dialog never closed after close() was called");
      await reportIntroResult(false);
      return;
    }

    // Re-query rather than trust `!introOpen()`: the dialog can close
    // (`.close()` always flips `open`) even when the `UpdateSettings`
    // dispatch inside the `close` handler failed — see this function's doc.
    let persisted: SettingsSnapshot | null = null;
    try {
      const result: QueryResult = await query("Settings");
      if ("Settings" in result) {
        persisted = result.Settings;
      } else {
        console.error(
          `intro autorun: expected a Settings result, got ${Object.keys(result)[0]}`,
        );
      }
    } catch (err) {
      console.error("intro autorun: could not re-query settings to verify persistence", err);
    }

    await reportIntroResult(introAutorunSucceeded(persisted));
  }

  /**
   * F23 / route 2 (Part B), `QUICKTHORN_UI_AUTORUN=theme-cycle`: prove the
   * `desktop-shell` spec's "Theme command applies live" scenario — the theme
   * changing *without a restart* — which the cold-boot `resolved_theme` field
   * on the ordinary acceptance run (route 1, Part A) cannot touch, since that
   * only ever observes whatever theme the process booted with.
   *
   * `ui.theme_cycle` ships with no default binding (task 4.1, deliberate), so
   * no chord can ever resolve to it — `ChordResolver.feed` has nothing to
   * feed. This calls `execute` directly instead: the same function
   * `resolver.feed` and `submitNamedCommand` call, imported from the same
   * `./api` module, so it is genuinely the production dispatch path and not
   * a parallel one invented for the test. The only thing missing really is
   * the binding.
   *
   * Before and after dispatch, this calls `loadAndApplyTheme()` — production code, not
   * harness code: it is the exact re-apply the `onKeyDown` switch below
   * triggers for a *bound* `ui.theme_cycle` execution, doing a real
   * `Query::Settings` round trip against core rather than assuming what
   * `execute` wrote. That distinction matters here the same way it did for
   * the intro (see `runIntroAutorun`'s doc): if `execute` silently failed to
   * persist, this re-query would read back the *old* theme, which `themeCycleAutorunSucceeded` treats as failure — the
   * assertion cannot pass on a dispatch that did nothing.
   *
   * What this does NOT do, on purpose: write `data-theme` itself, or assume
   * a target value. Both would make the token pass regardless of whether the
   * dispatch or the re-apply actually worked.
   */
  async function runThemeCycleAutorun(): Promise<void> {
    const observe = (settings: SettingsSnapshot | null) => ({
      settings,
      seen: {
        stored: settings?.ui.theme ?? "unread",
        attr: document.documentElement.getAttribute("data-theme"),
      },
    });
    const before = observe(await loadAndApplyTheme());
    // A failed read or dispatch reports the unchanged state, which fails.
    const fail = () => reportThemeCycleResult(before.seen, before.seen, "");
    if (before.settings === null) {
      await fail();
      return;
    }
    try {
      await execute("ui.theme_cycle");
    } catch (err) {
      console.error("theme-cycle autorun: execute(\"ui.theme_cycle\") failed", err);
      await fail();
      return;
    }
    const after = observe(await loadAndApplyTheme());
    if (after.settings === null) {
      await fail();
      return;
    }
    await reportThemeCycleResult(before.seen, after.seen, expectedThemeAttribute(after.settings.ui));
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=overlays`: open the command palette through the real
   * `palette.open` execute + shell routing path, then confirm `hotlist.add`
   * the same way `PaletteOverlay` would (`executePaletteCommand`), and
   * require a fresh `Query::Hotlist` to show growth. Dialog-open alone must
   * not print `OVERLAYS_UI_OK`.
   */
  async function runOverlaysAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 30_000;

    try {
      await execute("palette.open");
    } catch (err) {
      console.error("overlays autorun: execute(\"palette.open\") failed", err);
      await reportOverlaysResult(0, 0);
      return;
    }
    // Same post-execute routing a chord / palette confirm uses for this id.
    handleExecutedCommand("palette.open");

    while (!paletteOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!paletteOpen()) {
      console.error("overlays autorun: palette never opened after palette.open");
      await reportOverlaysResult(0, 0);
      return;
    }

    let beforeCount = 0;
    try {
      beforeCount = (await loadHotlist()).length;
    } catch (err) {
      console.error("overlays autorun: could not query Hotlist before add", err);
      await reportOverlaysResult(0, 0);
      return;
    }

    try {
      // Same execute path PaletteOverlay.confirmAt uses for a normal pick.
      await executePaletteCommand("hotlist.add");
    } catch (err) {
      console.error("overlays autorun: palette pick hotlist.add failed", err);
      await reportOverlaysResult(beforeCount, beforeCount);
      return;
    }
    // Mirror PaletteOverlay onConfirm: close the dialog signal, then route.
    setPaletteOpen(false);
    handleExecutedCommand("hotlist.add");

    let afterCount = beforeCount;
    try {
      afterCount = (await loadHotlist()).length;
    } catch (err) {
      console.error("overlays autorun: could not re-query Hotlist after add", err);
      await reportOverlaysResult(beforeCount, beforeCount);
      return;
    }

    await reportOverlaysResult(beforeCount, afterCount);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=locations-menu`: open the locations overlay through the
   * real `panel.drive_menu` execute + shell routing path, pick a location
   * whose root differs from the left pane path, call `locations.open`, and
   * require a fresh `Query::Workspace` to show that path. Dialog-open alone
   * must not print `LOCATIONS_MENU_UI_OK`.
   */
  async function runLocationsMenuAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 30_000;

    let beforePath = "";
    try {
      const ws = await loadWorkspace();
      beforePath = activePanePath(ws, "left") ?? "";
    } catch (err) {
      console.error("locations-menu autorun: could not query Workspace before open", err);
      await reportLocationsMenuResult("", "", "");
      return;
    }

    try {
      await execute("panel.drive_menu", { pane: "left" });
    } catch (err) {
      console.error("locations-menu autorun: execute(\"panel.drive_menu\") failed", err);
      await reportLocationsMenuResult(beforePath, beforePath, "");
      return;
    }
    handleExecutedCommand("panel.drive_menu", "left");

    while (!locationsOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!locationsOpen()) {
      console.error("locations-menu autorun: locations overlay never opened");
      await reportLocationsMenuResult(beforePath, beforePath, "");
      return;
    }

    let locations;
    try {
      locations = await loadLocations();
    } catch (err) {
      console.error("locations-menu autorun: could not query Locations", err);
      await reportLocationsMenuResult(beforePath, beforePath, "");
      return;
    }

    const picked = pickLocationDifferingFrom(locations, beforePath);
    if (picked == null) {
      console.error(
        "locations-menu autorun: no location with a root differing from",
        beforePath,
      );
      await reportLocationsMenuResult(beforePath, beforePath, "");
      return;
    }

    try {
      // Same execute path LocationsOverlay.pick uses for a normal confirm.
      await openLocation(picked.id, "left");
    } catch (err) {
      console.error("locations-menu autorun: locations.open failed", err);
      await reportLocationsMenuResult(beforePath, beforePath, picked.root);
      return;
    }
    // Mirror LocationsOverlay onConfirm: close the dialog signal, then refetch.
    setLocationsOpen(false);
    void refetch();

    let afterPath = beforePath;
    try {
      const ws = await loadWorkspace();
      afterPath = activePanePath(ws, "left") ?? beforePath;
    } catch (err) {
      console.error("locations-menu autorun: could not re-query Workspace after open", err);
      await reportLocationsMenuResult(beforePath, beforePath, picked.root);
      return;
    }

    await reportLocationsMenuResult(beforePath, afterPath, picked.root);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=config-ui` (task 8.1): open the Config UI through the
   * real `ui.settings_open` execute + shell routing path, then drive the two
   * capabilities the overlay exists to add and **re-read core for both**.
   *
   * What is asserted, and why each half needs its own re-read:
   *
   * - **Theme.** `selectTheme` is the exact function `ThemeListController`
   *   calls when a row is picked. Afterwards a fresh `Query::Settings`
   *   (`loadTheme`) says what the store really holds and `data-theme` says
   *   what the DOM really shows. An `UpdateSettings` that silently failed
   *   leaves the first unchanged; a persist that never re-applied leaves the
   *   second stale. Neither may print the token.
   * - **Rebind.** `rebindChord` is the exact dispatch
   *   `KeymapEditorController.captureKeydown` makes. The chord is one the
   *   composed keymap currently leaves free, so `Query::ResolveChord`
   *   answering with the command afterwards can only be true if the rebind
   *   reached the keymap file and the shell recomposed — the slice's third
   *   live defect, where every rebind was refused for want of an attached
   *   store.
   *
   * What this does NOT do, on purpose: read a row's DOM state, or assume a
   * target theme or chord. Both would let the token pass on a shell that
   * changed nothing. Driving the actual list rows with real key events is
   * `e2e/config-ui-keyboard.spec.ts`'s job (task 8.2) — a webview is the only
   * place that can be proven, and this mode is what proves the same
   * capabilities are reachable at all when no Playwright harness is present.
   */
  async function runConfigUiAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 30_000;
    // Seeded so that every early return is a *failing* observation: equal
    // before/after themes and an unresolved chord are exactly what
    // `configUiAutorunSucceeded` refuses.
    const observed: ConfigUiObservation = {
      themeBefore: "system",
      themeAfter: "system",
      themeAttr: null,
      chord: "",
      command: "",
      resolvedTo: null,
    };

    try {
      await execute("ui.settings_open");
    } catch (err) {
      console.error("config-ui autorun: execute(\"ui.settings_open\") failed", err);
      await reportConfigUiResult(observed);
      return;
    }
    // Same post-execute routing a chord / palette confirm uses for this id.
    handleExecutedCommand("ui.settings_open");

    while (!settingsOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!settingsOpen()) {
      console.error("config-ui autorun: the Config UI never opened after ui.settings_open");
      await reportConfigUiResult(observed);
      return;
    }

    // --- Appearance: a theme picked here must reach the store and the DOM ---
    try {
      observed.themeBefore = await loadTheme();
      observed.themeAfter = observed.themeBefore;
    } catch (err) {
      console.error("config-ui autorun: could not read the stored theme", err);
      await reportConfigUiResult(observed);
      return;
    }
    const picked = pickThemeDifferingFrom(
      THEME_OPTIONS.map((option) => option.id),
      observed.themeBefore,
      document.documentElement.getAttribute("data-theme"),
    );
    if (picked === null) {
      console.error(
        "config-ui autorun: no explicit theme differs from the stored",
        observed.themeBefore,
      );
      await reportConfigUiResult(observed);
      return;
    }
    try {
      // The picker's own round trip: UpdateSettings, re-query, applyAppearance.
      await selectTheme(picked);
      observed.themeAfter = await loadTheme();
      observed.themeAttr = document.documentElement.getAttribute("data-theme");
    } catch (err) {
      console.error("config-ui autorun: the theme pick failed", err);
      await reportConfigUiResult(observed);
      return;
    }

    // --- Keymap: a rebind must change what the chord reaches, live ---
    let commands;
    try {
      commands = await loadKeymapCommands("");
    } catch (err) {
      console.error("config-ui autorun: could not query Commands", err);
      await reportConfigUiResult(observed);
      return;
    }
    const chord = pickUnboundChord(CONFIG_UI_CHORD_CANDIDATES, commands);
    const target = pickRebindableCommand(commands);
    if (chord === null || target === null) {
      console.error(
        "config-ui autorun: no free chord, or no command a bare chord can dispatch",
        { chord, target: target?.id ?? null },
      );
      await reportConfigUiResult(observed);
      return;
    }
    observed.chord = chord;
    observed.command = target.id;
    try {
      // The keymap editor's own dispatch — `Command::RebindKey`.
      await rebindChord(chord, target.id);
    } catch (err) {
      console.error("config-ui autorun: RebindKey was refused", err);
      await reportConfigUiResult(observed);
      return;
    }
    try {
      observed.resolvedTo = await resolvedCommandForChord(chord);
    } catch (err) {
      console.error("config-ui autorun: could not re-resolve the rebound chord", err);
      await reportConfigUiResult(observed);
      return;
    }

    await reportConfigUiResult(observed);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=viewer` (task 2.4): open the viewer through the real
   * `view.open` execute + shell routing path (F3's command), then prove the
   * loop via **fresh `Query::View` re-queries** — never the dialog's open
   * signal alone.
   *
   * Sequence:
   * 1. Wait for workspace; place the cursor on the large seeded fixture.
   * 2. `execute("view.open")` + overlay routing; wait until `viewerOpen`.
   * 3. Fresh View at offset 0 — require a real text/hex/image payload.
   * 4. `view.set_mode` hex + fresh View — require hex mode.
   * 5. Scroll segment: page further View windows while sampling rAF frames
   *    (viewer-scroll percentiles for the relative baseline gate).
   * 6. Dismiss via the same path Esc uses; require a fresh View to fail with
   *    `NoViewerSession`.
   */
  async function runViewerAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 60_000;
    const frameMs: number[] = [];
    const observed: ViewerAutorunObservation = {
      openedPayloadKind: null,
      modeAfterSwitch: null,
      closedClearedSession: false,
      scrollFrameCount: 0,
      scrollPages: 0,
    };

    const fail = async () => {
      observed.scrollFrameCount = frameMs.length;
      await reportViewerResult(observed, frameMs);
    };

    // --- wait for workspace + place cursor on the seeded large file ---
    let tabId: number | null = null;
    while (performance.now() < deadline) {
      try {
        const ws = await loadWorkspace();
        const pane = ws.active_side === "left" ? ws.left : ws.right;
        tabId = pane.active_tab;
        break;
      } catch {
        await sleep(50);
      }
    }
    if (tabId == null) {
      console.error("viewer autorun: workspace never became ready");
      await fail();
      return;
    }

    let fileIndex: number | null = null;
    while (fileIndex == null && performance.now() < deadline) {
      try {
        const listed = await query({
          ListWindow: { tab: tabId, offset: 0, len: 500 },
        });
        if ("Window" in listed) {
          const idx = listed.Window.rows.findIndex(
            (row) => row.name === VIEWER_AUTORUN_LARGE_FILE && !row.is_dir,
          );
          if (idx >= 0) fileIndex = idx;
        }
      } catch (err) {
        console.error("viewer autorun: ListWindow failed while finding fixture", err);
      }
      if (fileIndex == null) await sleep(50);
    }
    if (fileIndex == null) {
      console.error(
        `viewer autorun: seeded fixture ${VIEWER_AUTORUN_LARGE_FILE} never appeared in the listing`,
      );
      await fail();
      return;
    }

    try {
      await execute("cursor.to", { index: fileIndex });
      handleExecutedCommand("cursor.to");
    } catch (err) {
      console.error("viewer autorun: cursor.to on fixture failed", err);
      await fail();
      return;
    }

    // --- open via the real view.open path (same as F3) ---
    try {
      await execute("view.open");
    } catch (err) {
      console.error("viewer autorun: execute(\"view.open\") failed", err);
      await fail();
      return;
    }
    handleExecutedCommand("view.open");

    while (!viewerOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!viewerOpen()) {
      console.error("viewer autorun: viewer never opened after view.open");
      await fail();
      return;
    }

    // Give ViewerOverlay's initial loadWindow a moment, then re-query fresh.
    await sleep(100);

    try {
      const result = await query({ View: { offset: 0, len: VIEW_WINDOW_LEN } });
      if (!("View" in result)) {
        throw new Error(`expected a View result, got ${Object.keys(result)[0]}`);
      }
      observed.openedPayloadKind = viewPayloadKind(result.View);
    } catch (err) {
      console.error("viewer autorun: fresh Query::View after open failed", err);
      await fail();
      return;
    }

    // --- mode switch via view.set_mode + fresh View ---
    try {
      await execute("view.set_mode", { mode: "hex" });
    } catch (err) {
      console.error("viewer autorun: execute(\"view.set_mode\") failed", err);
      await fail();
      return;
    }
    try {
      const result = await query({ View: { offset: 0, len: VIEW_WINDOW_LEN } });
      if (!("View" in result)) {
        throw new Error(`expected a View result, got ${Object.keys(result)[0]}`);
      }
      if (result.View.mode === "hex" && "Hex" in result.View.payload) {
        observed.modeAfterSwitch = "hex";
      }
    } catch (err) {
      console.error("viewer autorun: fresh Query::View after set_mode failed", err);
      await fail();
      return;
    }

    // --- scroll segment: page View windows while sampling rAF frames ---
    const SCROLL_PAGES = 4;
    let offset = VIEW_WINDOW_LEN;
    for (let page = 0; page < SCROLL_PAGES && performance.now() < deadline; page += 1) {
      const before = performance.now();
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => resolve());
      });
      frameMs.push(performance.now() - before);
      try {
        const result = await query({ View: { offset, len: VIEW_WINDOW_LEN } });
        if ("View" in result) {
          observed.scrollPages += 1;
        }
      } catch (err) {
        console.error("viewer autorun: scroll View page failed", err);
      }
      const afterQuery = performance.now();
      frameMs.push(afterQuery - before);
      offset += VIEW_WINDOW_LEN;
    }
    // Extra frame samples so percentiles are stable (same idea as acceptance.ts).
    for (let i = 0; i < 60 && performance.now() < deadline; i += 1) {
      const t0 = performance.now();
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => resolve());
      });
      frameMs.push(performance.now() - t0);
    }
    observed.scrollFrameCount = frameMs.length;

    // --- dismiss + require NoViewerSession on a fresh View ---
    closeViewerOverlay();
    while (viewerOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    // dismissViewer is async; give view.close a beat to land.
    await sleep(100);
    try {
      await query({ View: { offset: 0, len: VIEW_WINDOW_LEN } });
      console.error("viewer autorun: Query::View still succeeded after close");
    } catch (err) {
      if (err instanceof CoreError && err.api.kind === "NoViewerSession") {
        observed.closedClearedSession = true;
      } else {
        console.error("viewer autorun: close failed with unexpected error", err);
      }
    }

    await reportViewerResult(observed, frameMs);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=quick-view` (task 3.3): enable quick-view through the
   * real `view.quick_toggle` execute path (Ctrl+Q's command), then prove the
   * loop via **fresh `Query::QuickView` re-queries** — never the local
   * `showQuickView` shell flag alone.
   *
   * Sequence:
   * 1. Wait for workspace; place the cursor on seeded fixture A.
   * 2. `execute("view.quick_toggle")` + shell enable; fresh QuickView → path A.
   * 3. `cursor.to` fixture B; fresh QuickView → path B (must differ from A).
   * 4. Toggle off; require a fresh QuickView to fail with `QuickViewDisabled`.
   */
  async function runQuickViewAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 60_000;
    const observed: QuickViewAutorunObservation = {
      pathAfterEnable: null,
      pathAfterCursorMove: null,
      disabledAfterToggleOff: false,
    };

    const fail = async () => {
      await reportQuickViewResult(observed);
    };

    let tabId: number | null = null;
    while (performance.now() < deadline) {
      try {
        const ws = await loadWorkspace();
        const pane = ws.active_side === "left" ? ws.left : ws.right;
        tabId = pane.active_tab;
        break;
      } catch {
        await sleep(50);
      }
    }
    if (tabId == null) {
      console.error("quick-view autorun: workspace never became ready");
      await fail();
      return;
    }

    const findIndex = async (name: string): Promise<number | null> => {
      while (performance.now() < deadline) {
        try {
          const listed = await query({
            ListWindow: { tab: tabId!, offset: 0, len: 500 },
          });
          if ("Window" in listed) {
            const idx = listed.Window.rows.findIndex(
              (row) => row.name === name && !row.is_dir,
            );
            if (idx >= 0) return idx;
          }
        } catch (err) {
          console.error("quick-view autorun: ListWindow failed while finding fixture", err);
        }
        await sleep(50);
      }
      return null;
    };

    const indexA = await findIndex(QUICKVIEW_AUTORUN_FILE_A);
    if (indexA == null) {
      console.error(
        `quick-view autorun: seeded fixture ${QUICKVIEW_AUTORUN_FILE_A} never appeared`,
      );
      await fail();
      return;
    }

    try {
      await execute("cursor.to", { index: indexA });
      handleExecutedCommand("cursor.to");
    } catch (err) {
      console.error("quick-view autorun: cursor.to on fixture A failed", err);
      await fail();
      return;
    }

    // --- enable via the real view.quick_toggle path (same as Ctrl+Q) ---
    try {
      await execute("view.quick_toggle");
    } catch (err) {
      console.error("quick-view autorun: execute(\"view.quick_toggle\") failed", err);
      await fail();
      return;
    }
    handleExecutedCommand("view.quick_toggle");

    // Give QuickView's initial load a moment, then re-query fresh.
    await sleep(100);

    try {
      const result = await query({
        QuickView: { offset: 0, len: QUICKVIEW_WINDOW_LEN },
      });
      if (!("View" in result)) {
        throw new Error(`expected a View result, got ${Object.keys(result)[0]}`);
      }
      observed.pathAfterEnable = result.View.path;
    } catch (err) {
      console.error("quick-view autorun: fresh Query::QuickView after enable failed", err);
      await fail();
      return;
    }

    // --- move cursor to fixture B; core syncs quick-view on land ---
    const indexB = await findIndex(QUICKVIEW_AUTORUN_FILE_B);
    if (indexB == null) {
      console.error(
        `quick-view autorun: seeded fixture ${QUICKVIEW_AUTORUN_FILE_B} never appeared`,
      );
      await fail();
      return;
    }
    try {
      await execute("cursor.to", { index: indexB });
      handleExecutedCommand("cursor.to");
    } catch (err) {
      console.error("quick-view autorun: cursor.to on fixture B failed", err);
      await fail();
      return;
    }
    await sleep(100);

    try {
      const result = await query({
        QuickView: { offset: 0, len: QUICKVIEW_WINDOW_LEN },
      });
      if (!("View" in result)) {
        throw new Error(`expected a View result, got ${Object.keys(result)[0]}`);
      }
      observed.pathAfterCursorMove = result.View.path;
    } catch (err) {
      console.error("quick-view autorun: fresh Query::QuickView after cursor move failed", err);
      await fail();
      return;
    }

    // --- toggle off; require QuickViewDisabled ---
    try {
      await execute("view.quick_toggle");
    } catch (err) {
      console.error("quick-view autorun: execute(\"view.quick_toggle\") off failed", err);
      await fail();
      return;
    }
    handleExecutedCommand("view.quick_toggle");
    await sleep(100);

    try {
      await query({ QuickView: { offset: 0, len: QUICKVIEW_WINDOW_LEN } });
      console.error("quick-view autorun: Query::QuickView still succeeded after disable");
    } catch (err) {
      if (err instanceof CoreError && err.api.kind === "QuickViewDisabled") {
        observed.disabledAfterToggleOff = true;
      } else {
        console.error("quick-view autorun: disable failed with unexpected error", err);
      }
    }

    await reportQuickViewResult(observed);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=find` (task 4.4): start find through the real
   * `find.start` execute + shell routing path (Alt+F7's command), then prove
   * the loop via **fresh `Query::Find` / Workspace re-queries** — never the
   * dialog's open signal alone.
   *
   * Sequence:
   * 1. Wait for workspace; note active pane root (seed dir is under it).
   * 2. `execute("find.start", {name, root})` + overlay routing; wait until
   *    `findOpen`.
   * 3. Poll fresh Find until complete; require hit count > 0 and the seeded
   *    target among rows.
   * 4. `find.jump` on that hit; fresh Workspace cursor name must equal the
   *    hit leaf.
   * 5. Dismiss with cancel; require a fresh Find to fail with `NoFindSession`.
   */
  async function runFindAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 60_000;
    const observed: FindAutorunObservation = {
      hitCountAfterComplete: null,
      jumpedHitPath: null,
      cursorNameAfterJump: null,
      cancelledClearedSession: false,
    };

    const fail = async () => {
      await reportFindResult(observed);
    };

    let rootPath: string | null = null;
    while (performance.now() < deadline) {
      try {
        const ws = await loadWorkspace();
        rootPath = activePanePath(ws, ws.active_side === "right" ? "right" : "left");
        if (rootPath) break;
      } catch {
        await sleep(50);
      }
    }
    if (rootPath == null) {
      console.error("find autorun: workspace never became ready");
      await fail();
      return;
    }

    const findRoot = `${rootPath.replace(/\/$/, "")}/${FIND_AUTORUN_SEED_DIR}`;

    // --- start via the real find.start path (same as Alt+F7 + form) ---
    try {
      await execute("find.start", {
        name: FIND_AUTORUN_NAME_PATTERN,
        root: findRoot,
      });
    } catch (err) {
      console.error('find autorun: execute("find.start") failed', err);
      await fail();
      return;
    }
    handleExecutedCommand("find.start");

    while (!findOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!findOpen()) {
      console.error("find autorun: find panel never opened after find.start");
      await fail();
      return;
    }

    // --- poll fresh Find until complete ---
    let jumpedIndex: number | null = null;
    while (performance.now() < deadline) {
      try {
        const result = await query({ Find: { offset: 0, len: 50 } });
        if (!("Find" in result)) {
          throw new Error(`expected a Find result, got ${Object.keys(result)[0]}`);
        }
        const find = result.Find;
        if (find.window.complete) {
          if (find.window.enumeration_phase === "Failed") {
            console.error(
              "find autorun: Find completed as Failed",
              find.window.listing_error,
            );
            await fail();
            return;
          }
          observed.hitCountAfterComplete = find.window.total;
          const idx = find.window.rows.findIndex((row) =>
            row.name.endsWith(FIND_AUTORUN_TARGET_FILE),
          );
          if (idx >= 0) {
            jumpedIndex = idx;
            observed.jumpedHitPath = find.window.rows[idx]!.name;
          } else {
            console.error(
              `find autorun: completed Find never listed ${FIND_AUTORUN_TARGET_FILE}`,
              find.window.rows.map((r) => r.name),
            );
            await fail();
            return;
          }
          break;
        }
      } catch (err) {
        console.error("find autorun: fresh Query::Find while polling failed", err);
      }
      await sleep(100);
    }
    if (jumpedIndex == null || observed.jumpedHitPath == null) {
      console.error("find autorun: Find never completed with the seeded hit");
      await fail();
      return;
    }

    // --- jump + fresh Workspace cursor ---
    try {
      await execute("find.jump", { index: jumpedIndex });
      handleExecutedCommand("find.jump");
    } catch (err) {
      console.error('find autorun: execute("find.jump") failed', err);
      await fail();
      return;
    }
    await sleep(150);
    try {
      const result = await query("CursorPath");
      if (!("CursorPath" in result)) {
        throw new Error(`expected CursorPath, got ${Object.keys(result)[0]}`);
      }
      const path = result.CursorPath;
      observed.cursorNameAfterJump =
        path != null
          ? (path.split(/[/\\]/).filter(Boolean).pop() ?? null)
          : null;
    } catch (err) {
      console.error("find autorun: fresh CursorPath after jump failed", err);
      await fail();
      return;
    }

    // --- cancel + require NoFindSession ---
    // Closing only hides the dialog now; the session is dropped explicitly.
    try {
      await findController.cancel();
    } catch (err) {
      console.error("find autorun: find.cancel failed", err);
    }
    closeFindOverlay();
    while (findOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    await sleep(100);
    try {
      await query({ Find: { offset: 0, len: 50 } });
      console.error("find autorun: Query::Find still succeeded after cancel");
    } catch (err) {
      if (err instanceof CoreError && err.api.kind === "NoFindSession") {
        observed.cancelledClearedSession = true;
      } else {
        console.error("find autorun: cancel failed with unexpected error", err);
      }
    }

    await reportFindResult(observed);
  }

  /**
   * `QUICKTHORN_UI_AUTORUN=multi-rename` (task 5.4): select the seeded pair, drive
   * preview → apply → job settle → fresh listing → undo → fresh listing via
   * real execute + Query paths — never the dialog open signal alone.
   *
   * Sequence:
   * 1. Wait for workspace; select both seed files via `select.pattern`.
   * 2. `execute("file.multi_rename.preview", rules)` + overlay routing.
   * 3. `execute("file.multi_rename.apply", rules)`; track its exact job id.
   * 4. Fresh ListWindow must list renamed basenames (not originals).
   * 5. Query global Undo and require Ready for that apply id.
   * 6. `execute("file.undo")`; poll the ordinary undo job; fresh ListWindow
   *    restores originals and a fresh global Undo query reports Empty.
   */
  async function runMultiRenameAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    let deadline = performance.now() + 60_000;
    const rules = {
      search: MULTI_RENAME_AUTORUN_SEARCH,
      replace: MULTI_RENAME_AUTORUN_REPLACE,
    };
    const observed: MultiRenameAutorunObservation = {
      namesAfterApply: null,
      namesAfterUndo: null,
      applyJobCompleted: false,
      globalUndoOwnedApply: false,
      undoJobCompleted: false,
      globalUndoSpent: false,
      expectedRenamed: [
        MULTI_RENAME_AUTORUN_RENAMED_A,
        MULTI_RENAME_AUTORUN_RENAMED_B,
      ],
      expectedOriginals: [
        MULTI_RENAME_AUTORUN_FILE_A,
        MULTI_RENAME_AUTORUN_FILE_B,
      ],
    };

    const fail = async () => {
      await reportMultiRenameResult(observed);
    };

    let tabId: number | null = null;
    while (performance.now() < deadline) {
      try {
        const ws = await loadWorkspace();
        const pane = ws.active_side === "left" ? ws.left : ws.right;
        tabId = pane.active_tab;
        break;
      } catch {
        await sleep(50);
      }
    }
    if (tabId == null) {
      console.error("multi-rename autorun: workspace never became ready");
      await fail();
      return;
    }

    // Wait until both seed files are listed.
    while (performance.now() < deadline) {
      try {
        const listed = await query({
          ListWindow: { tab: tabId, offset: 0, len: 500 },
        });
        if ("Window" in listed) {
          const names = new Set(listed.Window.rows.map((r) => r.name));
          if (
            names.has(MULTI_RENAME_AUTORUN_FILE_A) &&
            names.has(MULTI_RENAME_AUTORUN_FILE_B)
          ) {
            break;
          }
        }
      } catch (err) {
        console.error("multi-rename autorun: ListWindow while waiting for seed", err);
      }
      await sleep(50);
    }

    try {
      await execute("select.pattern", {
        pattern: "quickthorn-multirename-*.txt",
      });
      handleExecutedCommand("select.pattern");
    } catch (err) {
      console.error("multi-rename autorun: select.pattern failed", err);
      await fail();
      return;
    }

    try {
      await execute("file.multi_rename.preview", rules);
      handleExecutedCommand("file.multi_rename.preview");
    } catch (err) {
      console.error("multi-rename autorun: preview failed", err);
      await fail();
      return;
    }

    while (!multiRenameOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!multiRenameOpen()) {
      console.error("multi-rename autorun: overlay never opened after preview");
      await fail();
      return;
    }

    try {
      await execute("file.multi_rename.apply", rules);
      handleExecutedCommand("file.multi_rename.apply");
    } catch (err) {
      console.error("multi-rename autorun: apply failed", err);
      await fail();
      return;
    }

    let applyJobId: number | null = null;
    deadline = performance.now() + 60_000;
    while (performance.now() < deadline) {
      try {
        const preview = await query("MultiRenamePreview");
        if ("MultiRenamePreview" in preview) {
          applyJobId = preview.MultiRenamePreview.apply_job_id ?? null;
        }
        if (applyJobId != null) {
          const result = await query({ Job: { job: applyJobId } });
          if ("Job" in result && result.Job?.state === "Completed") {
            observed.applyJobCompleted = true;
            break;
          }
          if (
            "Job" in result &&
            (result.Job?.state === "Failed" || result.Job?.state === "Cancelled")
          ) {
            console.error("multi-rename autorun: apply job failed", result.Job);
            await fail();
            return;
          }
        }
      } catch (err) {
        console.error("multi-rename autorun: Jobs poll failed", err);
      }
      await sleep(50);
    }
    if (!observed.applyJobCompleted || applyJobId == null) {
      console.error("multi-rename autorun: exact apply job never completed");
      await fail();
      return;
    }

    await sleep(100);
    try {
      const listed = await query({
        ListWindow: { tab: tabId, offset: 0, len: 500 },
      });
      if (!("Window" in listed)) {
        throw new Error(`expected Window, got ${Object.keys(listed)[0]}`);
      }
      observed.namesAfterApply = listed.Window.rows.map((r) => r.name);
    } catch (err) {
      console.error("multi-rename autorun: ListWindow after apply failed", err);
      await fail();
      return;
    }

    try {
      const undo = await query("Undo");
      observed.globalUndoOwnedApply =
        "Undo" in undo &&
        undo.Undo.state === "Ready" &&
        undo.Undo.source_job_id === applyJobId;
      if (!observed.globalUndoOwnedApply) {
        console.error(
          "multi-rename autorun: global undo does not belong to apply job",
          undo,
        );
        await fail();
        return;
      }
    } catch (err) {
      console.error("multi-rename autorun: global Undo query failed", err);
      await fail();
      return;
    }

    let undoJobId: number | null = null;
    try {
      const result = await execute("file.undo");
      handleExecutedCommand("file.undo");
      if (result != null && "JobQueued" in result) {
        undoJobId = result.JobQueued;
      }
    } catch (err) {
      console.error("multi-rename autorun: shared file.undo failed", err);
      await fail();
      return;
    }

    // The reverse is one ordinary queue job with verb `undo`.
    deadline = performance.now() + 60_000;
    while (performance.now() < deadline) {
      try {
        if (undoJobId == null) {
          const jobs = await query("Jobs");
          if ("Jobs" in jobs) {
            undoJobId =
              [...jobs.Jobs]
                .reverse()
                .find((job) => job.verb === "undo" && job.id > applyJobId)?.id ??
              null;
          }
        }
        if (undoJobId != null) {
          const result = await query({ Job: { job: undoJobId } });
          if ("Job" in result && result.Job?.state === "Completed") {
            observed.undoJobCompleted = true;
            break;
          }
          if (
            "Job" in result &&
            (result.Job?.state === "Failed" || result.Job?.state === "Cancelled")
          ) {
            console.error("multi-rename autorun: undo job failed", result.Job);
            await fail();
            return;
          }
        }
      } catch (err) {
        console.error("multi-rename autorun: Jobs poll after undo failed", err);
      }
      await sleep(50);
    }
    if (!observed.undoJobCompleted) {
      console.error("multi-rename autorun: ordinary undo job never completed");
      await fail();
      return;
    }

    await sleep(100);
    try {
      const listed = await query({
        ListWindow: { tab: tabId, offset: 0, len: 500 },
      });
      if (!("Window" in listed)) {
        throw new Error(`expected Window, got ${Object.keys(listed)[0]}`);
      }
      observed.namesAfterUndo = listed.Window.rows.map((r) => r.name);
    } catch (err) {
      console.error("multi-rename autorun: ListWindow after undo failed", err);
      await fail();
      return;
    }

    try {
      const undo = await query("Undo");
      if ("Undo" in undo) {
        observed.globalUndoSpent = undo.Undo.state === "Empty";
      }
    } catch (err) {
      console.error("multi-rename autorun: global Undo after reverse failed", err);
    }

    await reportMultiRenameResult(observed);
  }


  /**
   * Whether `pane`/`tab` still exists in the workspace snapshot. A closed tab
   * is why a draft is suspended rather than silently dropped: the text has to
   * stay available to copy or discard.
   */
  function workspaceKnowsTab(pane: PaneSide, tab: number): boolean {
    if (workspace.error != null) return false;
    const snapshot = workspace();
    if (snapshot == null) return false;
    const column = pane === "left" ? snapshot.left : snapshot.right;
    return column.tabs.some((candidate) => candidate.tab === tab);
  }

  /** Suspend an edited draft or close it if the name is unchanged. */
  function suspendRename(reason: PaneRenameSuspendReason) {
    const draft = renameDraft();
    if (draft == null) return;
    const next = suspendPaneRenameDraft(draft, reason);
    if (next !== draft) setRenameDraft(next);
  }

  /**
   * Open the inline rename editor on `target` — the one gateway every entry
   * point uses (`file.rename` from the chord, the palette, the fn-bar and the
   * context menu all route here through `requiresInlineRename`).
   *
   * At most one draft per workspace: an existing one is never replaced, and
   * the banner asks the user to Resume or Discard instead.
   */
  function openInlineRename(target: RenameTarget | null) {
    if (target == null) return;
    // The `..` row is navigation, not an entry: say so instead of opening an
    // editor core would refuse (`pane-parent-entry`).
    const refusal = parentRenameRefusal(target);
    if (refusal != null) {
      setMessage(refusal);
      return;
    }
    const opened = beginPaneRename(renameDraft(), target);
    if (opened.decision !== null) {
      // Never refuse silently: that read as "rename stopped working". The same
      // row simply comes back; any other row is told what is in the way.
      const existing = opened.existing;
      if (existing?.state === "suspended" && isRenameRow(existing.target, target)) {
        void resumeInlineRename();
      } else if (existing?.state === "submitting") {
        setMessage(`The rename to ${existing.text} is still being saved.`);
      } else if (existing != null) {
        setMessage(`Finish the rename of ${existing.text} first: Resume rename or Discard it.`);
      }
      return;
    }
    setMessage(null);
    forgetRenameRow();
    setRenameDraft(opened.draft);
    // The captured row may have scrolled out of the rendered window since the
    // shell last heard about it (a stale chord target). The editor only exists
    // on a rendered row, so the pane brings it back; for a row already in the
    // window this moves nothing.
    revealRenameRow(target.pane, target.tab, target.index);
    queueMicrotask(() => {
      document
        .querySelector<HTMLInputElement>(
          `[data-testid="${inlineRenameTestId(target.pane).input}"]`,
        )
        ?.focus();
    });
  }

  /**
   * `file.rename` reached the shell chrome. Open on the row the menu was
   * invoked on when there is one; otherwise capture core's current cursor
   * row in command order.
   */
  async function openInlineRenameFromChrome() {
    const requested = renameTargetToOpen;
    renameTargetToOpen = null;
    if (requested != null) { openInlineRename(requested); return; }
    const pane = resolveActiveSide();
    const tab = activeTabId();
    if (tab == null) return;
    const current = () => workspaceShowsTab(pane, tab) === true;
    try {
      const target = await coreCommands.capture(() => readCursorRenameTarget(pane, tab, async (offset, len) => {
        const result = await query({ ListWindow: { tab, offset, len } });
        return "Window" in result ? result.Window : null;
      }, current));
      if (target == null || !current()) return;
      const rendered = cursorRenameTarget();
      if (rendered != null && rendered.pane === pane && rendered.tab === tab && rendered.source_id !== target.source_id) return;
      setStale(tab, (n) => n + 1);
      openInlineRename(target);
    } catch (error) {
      if (current()) setMessage(error instanceof Error ? error.message : String(error));
    }
  }

  /** Register (or clear) one pane/tab's row resolver and revealer. */
  function registerRenameRowResolver(
    pane: PaneSide,
    tab: number,
    resolve: (index: number) => RenameTarget | null,
    reveal: (index: number) => void,
  ): () => void {
    const key = `${pane}:${tab}`;
    renameRowResolvers.set(key, resolve);
    renameRowRevealers.set(key, reveal);
    return () => {
      if (renameRowResolvers.get(key) === resolve) renameRowResolvers.delete(key);
      if (renameRowRevealers.get(key) === reveal) renameRowRevealers.delete(key);
    };
  }

  /**
   * Ask the pane that renders `tab` to move its listing so the entry at
   * `index` is inside the window. Inert when the row is already rendered — the
   * reveal keeps the viewport still for a visible row — so opening a rename
   * never jumps the pane.
   */
  function revealRenameRow(pane: PaneSide, tab: number, index: number) {
    renameRowRevealers.get(`${pane}:${tab}`)?.(index);
  }

  /**
   * Drop the last-reported row before a draft opens or resumes.
   *
   * A report is evidence *for the draft that was live when it arrived*. A new
   * editor must not be judged against the previous draft's row: that report can
   * carry an older listing generation than the identity the shell just
   * captured, and asking core to confirm a superseded generation refuses a row
   * the user is looking at — which suspends a rename that never had a chance.
   * Clearing it makes the shell wait for the pane to say what this draft's own
   * row is now.
   */
  function forgetRenameRow() {
    if (renameRow() !== undefined) setRenameRow(undefined);
  }

  /**
   * The captured identity of the row the context menu was invoked on, or
   * `null` when that pane/tab has no rendered resolver. Resuming through the
   * panel's own window is what makes "Rename" work on a row the cursor is not
   * on — the cursor never moved for a right-click.
   */
  function resolveRenameTarget(pane: PaneSide, tab: number, index: number): RenameTarget | null {
    return renameRowResolvers.get(`${pane}:${tab}`)?.(index) ?? null;
  }

  /** The editor's input changed; only the live draft accepts text. */
  function renameTextChanged(text: string) {
    const draft = renameDraft();
    if (draft == null) return;
    setRenameDraft(setPaneRenameText(draft, text));
  }

  /**
   * One keydown from the editor. `inlineRename.ts` decides what the key means;
   * Enter submits at most once and Escape cancels this live draft (a
   * *suspended* draft has no editor, so Escape cannot silently discard it).
   */
  function renameKeyDown(event: KeyboardEvent) {
    const draft = renameDraft();
    if (draft == null || draft.state !== "live") return;
    const outcome = applyPaneRenameKey(draft, {
      key: event.key,
      ctrl: event.ctrlKey,
      shift: event.shiftKey,
      meta: event.metaKey,
      isComposing: event.isComposing,
    });
    setRenameDraft(outcome.draft);
    if (outcome.command === null) {
      // A key the editor does not own (F5, Ctrl+R, …) belongs to the shell.
      if (event.key === "Tab" || event.key === "Escape" || event.key === "Enter") {
        event.preventDefault();
      }
      return;
    }
    event.preventDefault();
    if (outcome.command.kind === "cancel") {
      setRenameDraft(discardPaneRenameDraft().draft);
      return;
    }
    void submitRenameDraft(outcome.draft, outcome.command.name);
  }

  /**
   * Submit the one permitted rename through the shared gateway. The arguments
   * are core's `RenameArgs`: the new name plus the captured row identity, so
   * core refuses if that row no longer names the same object.
   */
  async function submitRenameDraft(draft: PaneRenameDraft, name: string) {
    const target = draft.target;
    try {
      const result = await coreCommands.execute("file.rename", {
        name,
        index: target.index,
        generation: target.generation,
        source_id: target.source_id,
        pane: target.pane,
        tab: target.tab,
        // The object token core minted for this row. Core checks it under the
        // same lock hold that resolves the row, so a slot recycled after the
        // shell's own revalidation refuses instead of renaming the impostor.
        ...(target.entry_token == null ? {} : { entry_token: target.entry_token }),
      });
      const job =
        result != null && "JobQueued" in result ? (result.JobQueued as number) : null;
      setRenameDraft((current) =>
        current == null ? current : settlePaneRenameSubmission(current, job),
      );
      handleExecutedCommand("file.rename");
    } catch (err) {
      // A preflight refusal never reached the queue: the draft stays exactly
      // where it was, with the entered text and an inline error instead of a
      // statusbar message after the editor has already closed.
      setRenameDraft((current) =>
        current == null ? current : settlePaneRename(current, err),
      );
    }
  }

  /**
   * Whether the workspace snapshot currently shows `pane`'s `tab` in front.
   * `null` when the snapshot cannot answer — still loading, or in a terminal
   * error state.
   */
  function workspaceShowsTab(pane: PaneSide, tab: number): boolean | null {
    if (workspace.error != null) return null;
    const snapshot = workspace();
    if (snapshot == null) return null;
    const column = pane === "left" ? snapshot.left : snapshot.right;
    return snapshot.active_side === pane && column.active_tab === tab;
  }

  /**
   * Resume the parked draft — one attempt at a time.
   *
   * Resume is a reveal, not a state flip. The draft may have parked on
   * `pane-navigation` or `tab-navigation`, so its own tab comes back to the
   * front first — `tab.activate` is core's command for exactly that, and
   * activating by id makes its pane active too. The panel then scrolls the
   * captured row back into its rendered window (the editor only exists on a
   * row the pane is showing), and, when the listing moved underneath the
   * draft, asks core to confirm continuity before adopting it. A draft that
   * cannot be brought back stays parked with its text and the reason it
   * parked for.
   *
   * The awaited snapshot is what keeps the reconciliation effect from
   * suspending the restored draft right back for a disagreement core has
   * already resolved.
   */
  async function resumeInlineRename() {
    const draft = renameDraft();
    if (draft == null || draft.state !== "suspended" || resumeInFlight) return;
    resumeInFlight = true;
    try {
      if (!workspaceKnowsTab(draft.target.pane, draft.target.tab)) {
        setRenameDraft(
          suspendPaneRenameDraft(draft, "tab-closed"),
        );
        return;
      }
      if (workspaceShowsTab(draft.target.pane, draft.target.tab) === false) {
        // The existing tabstrip path: `tab.activate` brings the draft's own
        // tab — and its pane — back to the front.
        await activateTab(draft.target.tab);
        await refetch();
        if (workspaceShowsTab(draft.target.pane, draft.target.tab) !== true) return;
      }
      // The row may have been scrolled out of the rendered window before the
      // draft parked; the editor only exists on a row the pane is showing, so
      // the pane reveals the captured index first and the editor comes back
      // when that window lands.
      revealRenameRow(draft.target.pane, draft.target.tab, draft.target.index);
      forgetRenameRow();
      setRenameDraft(resumePaneRenameDraft(draft));
      queueMicrotask(() => {
        document
          .querySelector<HTMLInputElement>(
            `[data-testid="${inlineRenameTestId(draft.target.pane).input}"]`,
          )
          ?.focus();
      });
    } finally {
      resumeInFlight = false;
    }
  }

  /**
   * Follow the submitted rename job to its real outcome.
   *
   * A late collision is not a submit-time error: core queues the job and it
   * parks as `AwaitingDecision`, resolved through the existing `ConflictCard`
   * (this adds no second conflict surface). Only the queue's authoritative
   * terminal state clears the draft on success or recovers it with its text on
   * failure — the shell never reports success because a submission returned.
   */
  createEffect(() => {
    const draft = renameDraft();
    if (draft == null || draft.state !== "submitting" || draft.job == null) return;
    const job = queue.job(draft.job)();
    if (job == null) return;
    // The whole report, not just the state name: `CompletedWithErrors` for a
    // one-target rename means it did NOT rename, and only the counters say so.
    const outcome = settlePaneRenameJob(draft, {
      state: job.state as PaneRenameJobState,
      failure_count: job.failure_count,
      skipped: job.skipped,
    });
    // A parked job leaves the draft exactly as it is — the existing conflict
    // card owns resolution — so the message is the only new fact.
    if (outcome.parked && outcome.message != null) setMessage(outcome.message);
    if (outcome.draft != null && outcome.draft !== draft) setRenameDraft(outcome.draft);
  });

  /** The explicit discard decision: the only way a parked draft goes away. */
  function discardInlineRename() {
    setRenameDraft(discardPaneRenameDraft().draft);
  }

  /**
   * The editor left the DOM while the shell still believed its draft was live:
   * a scroll recycled the captured row out of the rendered window. Suspend —
   * the text and the captured identity stay available for Resume or Discard.
   */
  function renameScrolled() {
    const draft = renameDraft();
    if (draft != null && draft.state === "live") {
      suspendRename("scrolled");
    }
  }

  /**
   * The panel reported its cursor row. Kept only for the active pane and tab,
   * so a background pane's stale cursor can never open an editor in the pane
   * the user is actually looking at.
   */
  function noteCursorRow(target: RenameTarget) {
    if (workspace.error != null) return;
    const snapshot = workspace();
    if (snapshot == null) return;
    if (target.pane !== snapshot.active_side) return;
    const column = target.pane === "left" ? snapshot.left : snapshot.right;
    if (column.active_tab !== target.tab) return;
    setCursorRenameTarget(target);
  }

  /**
   * The pane the draft lives in reported the row its current window holds at
   * the captured index. Only that pane and tab may move the draft.
   */
  function noteRenameRow(row: RenameTarget | null) {
    const draft = renameDraft();
    if (draft == null) return;
    if (row != null && (row.pane !== draft.target.pane || row.tab !== draft.target.tab)) {
      return;
    }
    // Same object as last time: writing it again would only re-run the
    // reconciliation effect for no new evidence.
    const previous = renameRow();
    if (
      previous !== undefined &&
      previous?.index === row?.index &&
      previous?.generation === row?.generation &&
      previous?.source_id === row?.source_id &&
      previous?.name === row?.name &&
      previous?.is_dir === row?.is_dir
    ) {
      return;
    }
    setRenameRow(row);
  }

  /**
   * Reconcile the one draft against the listing.
   *
   * The captured identity is the evidence. A row at the same index means
   * nothing on its own — a recycled `<Index>` row can wear the same basename —
   * so reattachment additionally asks core, through the read-only
   * `Query::RenameTargetValidate`, whether the row's OBJECT TOKEN is still the
   * one the draft captured. Only when core confirms and the identity agrees
   * does the draft adopt the fresh generation; anything else suspends it with
   * its text and its original target intact.
   */
  createEffect(() => {
    const draft = renameDraft();
    // Read the reported row so this effect re-runs when the listing does.
    const row = renameRow();
    if (draft == null || draft.state !== "live") return;
    if (!workspaceKnowsTab(draft.target.pane, draft.target.tab)) {
      suspendRename("tab-closed");
      return;
    }
    // Pane and tab navigation park the draft too: the editor belongs to the
    // row it was opened on, not to whichever column or tab is in front now.
    if (workspace.error == null) {
      const snapshot = workspace();
      if (snapshot != null) {
        const column = draft.target.pane === "left" ? snapshot.left : snapshot.right;
        if (snapshot.active_side !== draft.target.pane) {
          suspendRename("pane-navigation");
          return;
        }
        if (column.active_tab !== draft.target.tab) {
          suspendRename("tab-navigation");
          return;
        }
      }
    }
    if (row === undefined) return;
    if (row == null) {
      // Nothing at the captured index any more — but the object may only
      // have moved (UX-08: rows shift when siblings arrive or leave). Core
      // follows the captured token; only its "not found" parks the draft.
      void confirmRenameContinuity(draft, null);
      return;
    }
    // Synchronous decision first, so a row that provably cannot be the captured
    // object never costs a round trip.
    const capturedToken = draft.target.entry_token;
    if (row.generation === draft.target.generation) {
      const definitelyMoved =
        row.source_id !== draft.target.source_id ||
        row.name !== draft.target.name ||
        row.is_dir !== draft.target.is_dir;
      if (definitelyMoved) {
        setRenameDraft(reconcilePaneRename(draft, row, false).draft);
        return;
      }
      // Nothing observably moved. Core's object token is still the deciding
      // evidence: a DIFFERENT token is a different object at this index (a
      // freed slot is recycled by the next insert and the replacement can wear
      // the same basename), and a token that is missing on either side proves
      // nothing. In both cases the draft must not stay attached on the
      // strength of a name.
      if (capturedToken == null || row.entry_token !== capturedToken) {
        setRenameDraft(reconcilePaneRename(draft, row, false).draft);
        return;
      }
      return;
    }
    void confirmRenameContinuity(draft, row);
  });

  /**
   * Core's authoritative answer to "is the row at the captured index still the
   * object the draft was opened on?" — a **read-only** query.
   *
   * This used to call `select.context_prepare`, which is not a probe: that
   * command places the cursor and REPLACES the whole selection, hidden marks
   * included (`crates/quickthorn-core/src/workspace/selection.rs`). A watch-driven
   * listing batch landing under an open editor therefore destroyed unrelated
   * marks, contradicting the capability's "regardless of unrelated marks" and
   * the core contract pinned by
   * `crates/quickthorn-core/tests/rename_captured_target.rs` ("marks are independent
   * of the captured rename target").
   *
   * `Query::RenameTargetValidate` answers the same continuity question with no
   * cursor write, no selection write and no keyboard-range reset, and it
   * answers it by OBJECT IDENTITY: core re-derives the row's opaque token and
   * compares it with the one the draft captured. `sameCapturedRenameTarget` is
   * the whole decision — a matching basename is never enough.
   */
  async function confirmRenameContinuity(draft: PaneRenameDraft, reported: RenameTarget | null) {
    const token = draft.target.entry_token;
    // No reported row: ask about the captured position itself.
    const row = reported ?? draft.target;
    let answer: PaneRenameContinuity = {
      resolved: false,
      pane: row.pane,
      tab: row.tab,
      generation: row.generation,
      source_id: row.source_id,
      name: row.name,
      entry_token: "",
      index: row.index,
    };
    try {
      const result = await query({
        RenameTargetValidate: {
          tab: row.tab,
          index: row.index,
          generation: row.generation,
          source_id: row.source_id,
          entry_token: token ?? "",
        },
      });
      if ("RenameTarget" in result) {
        // Core's wire spelling is `same_object`; the shell's continuity shape
        // names the same fact `resolved`.
        const identity = result.RenameTarget;
        answer = {
          resolved: identity.same_object,
          pane: row.pane,
          tab: row.tab,
          generation: identity.generation,
          source_id: identity.source_id,
          name: identity.name,
          entry_token: identity.entry_token,
          index: identity.index ?? row.index,
        };
      }
    } catch {
      // `answer` keeps its unresolved default.
    }
    const current = renameDraft();
    // Nothing to reconcile if the draft moved on while core was answering.
    if (current == null || current !== draft || current.state !== "live") return;
    const confirmed = sameCapturedRenameTarget(current, answer);
    // Already attached exactly there: writing the draft again would only
    // re-run the reconciliation effect against the same (older) pane report
    // and ask core the same question again.
    if (
      confirmed &&
      current.target.index === answer.index &&
      current.target.generation === answer.generation &&
      current.target.entry_token === answer.entry_token
    ) {
      return;
    }
    // Reattach to where core found the OBJECT — its index, generation and
    // token — never to whatever row the pane reported at the old index.
    const located: RenameTarget | null = confirmed
      ? {
          ...current.target,
          index: answer.index,
          generation: answer.generation,
          entry_token: answer.entry_token,
        }
      : reported;
    const outcome = reconcilePaneRename(current, located, confirmed);
    setRenameDraft(outcome.draft);
  }

  /**
   * Open the argument dialog of a prompted command (UX-02). Chords, the
   * palette, the fn-bar and the context menu all arrive here through
   * `onNeedsName`. The Pack dialog is prefilled from core's mark count, the
   * active pane's rendered cursor row and folder, and shows the other pane's
   * folder — where core's `file.pack` writes the archive.
   */
  async function openArgumentPrompt(id: string, contextIntent?: ContextMenuIntent, linkKind?: "junction") {
    const kind = argumentPromptKind(id);
    if (kind === "link") initialLinkKind = linkKind;
    if (kind === "pack" || kind === "unpack") {
      setArchiveDefaults(await archiveDefaultsNow(kind, contextIntent));
    }
    if (kind === "pack") {
      if (contextIntent != null) {
        return new Promise<void>((finish) => {
          contextPackPrompt = { intent: contextIntent, finish };
          setNamePromptId(id);
        });
      }
    }
    if (kind === "attributes") {
      const defaults = await attributesPromptDefaultsNow();
      if (defaults == null) return;
      setAttributesPromptDefaults(defaults);
    }
    if (kind === "split") setSplitPromptDefaults(await splitPromptDefaultsNow());
    if (kind === "combine") setCombinePromptDefaults(await combinePromptDefaultsNow());
    if (id === "file.create") {
      try {
        const settings = await loadSettingsSnapshot();
        setCreateOpenInEditorDefault(Boolean(settings.tools.open_created_file_in_editor));
      } catch {
        setCreateOpenInEditorDefault(false);
      }
    }
    setNamePromptId(id);
  }

  function activeOtherPaneFolder(): string | null {
    const side = resolveActiveSide();
    const ws = workspace.error == null ? workspace() : undefined;
    const other = side === "left" ? ws?.right : ws?.left;
    return other?.tabs.find((candidate) => candidate.tab === other.active_tab)?.path ?? null;
  }

  function activeCursorName(): string | null {
    const side = resolveActiveSide();
    const tab = activeTabId();
    const cursor = cursorRenameTarget();
    return cursor != null && cursor.pane === side && cursor.tab === tab ? cursor.name : null;
  }

  async function activeSelectionCount(): Promise<number> {
    const tab = activeTabId();
    if (tab == null) return 0;
    try {
      const result = await query({ SelectionSummary: { tab } });
      if ("SelectionSummary" in result) return result.SelectionSummary.selected_count;
    } catch {
      // Unreadable selection count falls back to focused row summary.
    }
    return 0;
  }

  async function attributesPromptDefaultsNow(): Promise<{
    targetSummary: string;
    capabilities: LocationCapabilities;
  } | null> {
    const selectedCount = await activeSelectionCount();
    const cursorName = activeCursorName();
    const targetSummary = selectedCount > 0
      ? `${selectedCount} selected ${selectedCount === 1 ? "item" : "items"}`
      : cursorName ?? "Current selection";
    try {
      const result = await query({ LocationCapabilities: {} });
      if (!("LocationCapabilities" in result)) {
        setMessage("Unable to read location attribute capabilities.");
        return null;
      }
      return { targetSummary, capabilities: result.LocationCapabilities };
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async function splitPromptDefaultsNow(): Promise<{ sourceName: string; destinationDir: string | null }> {
    const selectedCount = await activeSelectionCount();
    const cursorName = activeCursorName();
    const sourceName = selectedCount > 0
      ? `${selectedCount} selected ${selectedCount === 1 ? "file" : "files"}`
      : cursorName ?? "Current file";
    return {
      sourceName,
      destinationDir: activeOtherPaneFolder(),
    };
  }

  async function combinePromptDefaultsNow(): Promise<{ inputSummary: string; destination: string }> {
    const selectedCount = await activeSelectionCount();
    const cursorName = activeCursorName();
    const inputSummary = selectedCount > 0
      ? `${selectedCount} selected ${selectedCount === 1 ? "part" : "parts"}`
      : cursorName ?? "Selected parts";
    return {
      inputSummary,
      destination: defaultCombineDestination(activeOtherPaneFolder(), cursorName, selectedCount),
    };
  }

  function promptFolder() {
    const ws = workspace.error == null ? workspace() : undefined;
    return ws ? activePanePath(ws, resolveActiveSide()) : null;
  }

  async function archiveDefaultsNow(kind: "pack" | "unpack", context?: ContextMenuIntent) {
    const side = resolveActiveSide();
    const ws = workspace.error == null ? workspace() : undefined;
    const tab = ws?.[side].active_tab;
    const other = side === "left" ? ws?.right : ws?.left;
    const cursor = cursorRenameTarget();
    const destinationTab = other?.tabs.find(candidate => candidate.tab === other.active_tab);
    return archivePromptDefaults({
      sourceTab: tab,
      destinationTab: kind === "pack" && destinationTab?.listing_kind !== "find_results" ? destinationTab?.tab : undefined,
      folder: promptFolder(),
      destination: destinationTab?.path ?? null,
      cursor: cursor?.pane === side && cursor.tab === tab ? cursor : null,
      pointerTarget: context?.invocation === "pointer" ? context.scope : undefined,
      selectedCount: await activeSelectionCount(),
    }, query);
  }

  async function submitNamedCommand(commandId: string, rawName: string, openInEditor?: boolean) {
    // The dialogs hand over a validated value; only its argument field differs.
    const args = argumentPromptKind(commandId) === "pattern"
      ? (rawName.length > 0 ? { pattern: rawName } : null)
      : commandId === "file.create"
        ? confirmedFileCreateArgs(rawName, openInEditor)
        : confirmedNameArgs(rawName);
    if (args == null) {
      return;
    }
    if ("pattern" in args) recordPattern(args.pattern);
    setNamePromptId(null);
    // A prompt opened from a folder menu creates in that captured folder only.
    const folderPrompt = folderNamePrompt;
    folderNamePrompt = null;
    if (folderPrompt?.id === commandId && !(await validateFolderToken(folderPrompt.token))) {
      return;
    }
    try {
      await execute(commandId, args);
      handleExecutedCommand(commandId);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function submitPackCommand(name: string, protection?: Omit<PackArgs, "name">) {
    const args = { name, ...protection };
    const pack = contextPackPrompt;
    if (pack) {
      const scope = pack.intent.scope;
      if (!scope || !contextMenuIdentityIsCurrent(pack.intent)) {
        throw new Error("The Pack target changed. Open the menu on the file again.");
      }
      await coreCommands.executeContextPack(scope.token, args);
    } else {
      await execute("file.pack", args);
    }
    cancelPackPrompt();
    handleExecutedCommand("file.pack");
  }

  function cancelPackPrompt() {
    const pack = contextPackPrompt;
    contextPackPrompt = undefined;
    setNamePromptId(null);
    pack?.finish();
  }

  async function submitStructuredCommand(commandId: string, args: object) {
    setNamePromptId(null);
    folderNamePrompt = null;
    try {
      await execute(commandId, args as Record<string, unknown>);
      handleExecutedCommand(commandId);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /**
   * Resolve the locations-overlay target pane: prefer execute args, else
   * fall back to the workspace active side (palette confirm without pane).
   */
  function resolveLocationsPane(pane?: ExecutedPane): ExecutedPane {
    if (pane === "left" || pane === "right") return pane;
    if (workspace.error == null) {
      const ws = workspace();
      if (ws?.active_side === "left" || ws?.active_side === "right") {
        return ws.active_side;
      }
    }
    return "left";
  }


  /**
   * Deterministic continuous-networking product loop: open the real Locations
   * route while both composite children are gated empty, release the worker,
   * require the merged cache query to render broader rows into that same
   * overlay, prove advisory clicks are inert, then inspect the real SFTP form.
   */
  async function runNetworkingAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 120_000;
    let fixture;
    try {
      fixture = await loadNetworkingAutorunFixture();
    } catch (error) {
      console.error("networking autorun: fixture unavailable", error);
      return;
    }
    const assistedSmbHost = fixture.assistedSmbHost ?? "";
    const assistedSmbShare = fixture.assistedSmbShare ?? "";
    const observed: NetworkingAutorunObservation = {
      lateArrival: false,
      eventQuery: false,
      menuLive: false,
      mdnsExtra: false,
      wsComputer: false,
      deviceLabel: false,
      deviceInfoAbsent: false,
      advisoryInert: false,
      partialError: false,
      sftpPrefill: false,
      manualDialog: false,
      manualAddressFilled: false,
      manualSaved: false,
      manualPaneUnchanged: false,
      manualCredentialsPresent: false,
      manualConnectionCountBefore: 0,
      manualConnectionCountAfter: 0,
      savedNickname: null,
      savedHost: null,
      savedPort: null,
      savedUsername: null,
      savedRemoteRoot: null,
      savedAutoReconnect: null,
      savedCredentialPresent: null,
      savedConnected: null,
      assistedDialog: false,
      assistedPlan: false,
      assistedCopied: false,
      assistedOpened: false,
      assistedCredentialsPresent: false,
      assistedStateUnchanged: false,
      discoveryCount: 0,
      smbHost: null,
      smbLocationId: null,
      assistedSmbHost: null,
      assistedSmbLocationId: null,
      assistedPlanUrl: null,
      assistedPlanCommand: null,
      assistedCopiedCommand: null,
      sftpHost: null,
      partialErrorService: null,
      reachableAvailability: null,
      unavailableAvailability: null,
      prefillNickname: null,
      prefillHost: null,
      prefillPort: null,
      prefillUsername: null,
    };
    const finish = async () => reportNetworkingResult(observed, fixture);

    try {
      await execute("panel.drive_menu", { pane: "left" });
      handleExecutedCommand("panel.drive_menu", "left");
    } catch (error) {
      console.error("networking autorun: locations route failed", error);
      await finish();
      return;
    }
    while (!locationsOpen() && performance.now() < deadline) await sleep(50);
    if (!locationsOpen()) {
      console.error("networking autorun: locations overlay never opened");
      await finish();
      return;
    }

    let locationsOverlay: HTMLElement | null = null;
    while (locationsOverlay == null && performance.now() < deadline) {
      locationsOverlay = document.querySelector<HTMLElement>('[data-testid="locations-overlay"]');
      if (locationsOverlay == null) await sleep(50);
    }
    if (locationsOverlay == null) {
      console.error("networking autorun: rendered locations overlay missing");
      await finish();
      return;
    }

    while (!locationsListenerReady() && performance.now() < deadline) await sleep(50);
    if (!locationsListenerReady()) {
      console.error("networking autorun: locations event listener never became ready");
      await finish();
      return;
    }

    while (
      !locationsOverlay.textContent?.includes("No discovered services found.") &&
      performance.now() < deadline
    ) await sleep(50);
    const initialEmpty = locationsOverlay.textContent?.includes("No discovered services found.") === true
      && !locationsOverlay.textContent?.includes(fixture.sftpHost);
    if (!initialEmpty) {
      console.error("networking autorun: initial cached discovery was not empty");
      await finish();
      return;
    }

    try {
      const base = await loadLocationMenu();
      observed.reachableAvailability = base.find(
        (item) => item.label === fixture.reachableLabel,
      )?.availability ?? null;
      observed.unavailableAvailability = base.find(
        (item) => item.label === fixture.unavailableLabel,
      )?.availability ?? null;
    } catch (error) {
      console.error("networking autorun: locations availability query failed", error);
      await finish();
      return;
    }

    const beforeRevision = locationsRevision();
    const beforeGeneration = locationsEventGeneration();
    try {
      await releaseNetworkingDiscovery();
    } catch (error) {
      console.error("networking autorun: could not release discovery gate", error);
      await finish();
      return;
    }
    while (
      locationsRevision() <= beforeRevision &&
      performance.now() < deadline
    ) await sleep(50);
    const eventArrived = locationsRevision() > beforeRevision
      && locationsEventGeneration() > beforeGeneration;
    if (!eventArrived) {
      console.error("networking autorun: LocationsChanged did not reach the frontend");
      await finish();
      return;
    }

    let discovery;
    try {
      discovery = await loadDiscoveredLocations();
    } catch (error) {
      console.error("networking autorun: fresh discovered-locations query failed", error);
      await finish();
      return;
    }
    observed.discoveryCount = discovery.candidates.length;
    const smb = discovery.candidates.find(
      (candidate) => candidate.kind === "smb" && candidate.host === fixture.smbHost,
    );
    const assistedSmb = discovery.candidates.find(
      (candidate) => candidate.kind === "smb"
        && candidate.host === assistedSmbHost
        && candidate.location_id == null,
    );
    const sftp = discovery.candidates.find(
      (candidate) => candidate.kind === "sftp" && candidate.host === fixture.sftpHost,
    );
    const extra = discovery.candidates.find(
      (candidate) => candidate.kind === "external"
        && candidate.service_type === fixture.extraServiceType
        && candidate.host === fixture.extraHost,
    );
    const wsd = discovery.candidates.find(
      (candidate) => candidate.kind === "os_mount"
        && candidate.service_type === fixture.wsdServiceType
        && candidate.host === fixture.wsdHost,
    );
    observed.smbHost = smb?.host ?? null;
    observed.smbLocationId = smb?.location_id ?? null;
    observed.assistedSmbHost = assistedSmb?.host ?? null;
    observed.assistedSmbLocationId = assistedSmb?.location_id ?? null;
    observed.sftpHost = sftp?.host ?? null;
    observed.partialErrorService = discovery.errors.find(
      (error) => error.service_type === fixture.partialErrorService,
    )?.service_type ?? null;
    observed.mdnsExtra = extra != null;
    observed.wsComputer = wsd != null;
    observed.deviceLabel = extra?.instance_name === fixture.deviceLabel;
    observed.deviceInfoAbsent = discovery.candidates.every(
      (candidate) => candidate.service_type !== fixture.deviceInfoServiceType,
    );
    observed.partialError = observed.partialErrorService === fixture.partialErrorService;
    observed.lateArrival = initialEmpty
      && assistedSmb != null
      && sftp != null
      && extra != null
      && wsd != null;
    observed.eventQuery = eventArrived
      && discovery.candidates.length === fixture.expectedDiscoveryCount
      && sftp != null
      && assistedSmb != null
      && extra != null
      && wsd != null;

    let rows: HTMLElement[] = [];
    let assistedSmbRow: HTMLElement | undefined;
    let sftpRow: HTMLElement | undefined;
    let extraRow: HTMLElement | undefined;
    let wsdRow: HTMLElement | undefined;
    while (
      (assistedSmbRow == null || sftpRow == null || extraRow == null || wsdRow == null)
      && performance.now() < deadline
    ) {
      rows = Array.from(locationsOverlay.querySelectorAll<HTMLElement>('[data-location-focus]'));
      assistedSmbRow = rows.find((row) => row.textContent?.includes(assistedSmbHost));
      sftpRow = rows.find((row) => row.textContent?.includes(fixture.sftpHost));
      extraRow = rows.find((row) => row.textContent?.includes(fixture.extraHost));
      wsdRow = rows.find((row) => row.textContent?.includes(fixture.wsdHost));
      if (assistedSmbRow == null || sftpRow == null || extraRow == null || wsdRow == null) {
        await sleep(50);
      }
    }
    observed.menuLive = document.querySelector('[data-testid="locations-overlay"]') === locationsOverlay
      && sftpRow != null
      && assistedSmbRow != null
      && extraRow != null
      && wsdRow != null
      && locationsOverlay.contains(sftpRow)
      && locationsOverlay.contains(assistedSmbRow)
      && locationsOverlay.contains(extraRow)
      && locationsOverlay.contains(wsdRow)
      && extraRow.textContent?.includes(fixture.deviceLabel) === true
      && extraRow.textContent?.includes("Use external client") === true
      && wsdRow.textContent?.includes("Mount with OS") === true
      && locationsOverlay.textContent?.includes(fixture.deviceInfoServiceType) === false
      && locationsOverlay.textContent?.includes(fixture.partialErrorService) === true;
    if (
      !observed.menuLive
      || assistedSmbRow == null
      || sftpRow == null
      || extraRow == null
      || wsdRow == null
    ) {
      console.error("networking autorun: broader rows did not render in the still-open overlay");
      await finish();
      return;
    }

    const loadConnectionState = async () => {
      const result = await query("Connections");
      if (!("Connections" in result)) {
        throw new Error(`expected a Connections result, got ${Object.keys(result)[0]}`);
      }
      return result.Connections;
    };
    let advisoryBefore;
    try {
      const [workspaceBefore, connectionsBefore] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      advisoryBefore = captureNetworkingAdvisoryState(
        coreCommands.issuedCommandCount,
        workspaceBefore,
        connectionsBefore,
      );
    } catch (error) {
      console.error("networking autorun: could not snapshot advisory state", error);
      await finish();
      return;
    }

    extraRow.click();
    wsdRow.click();
    await coreCommands.awaitIdle();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    await coreCommands.awaitIdle();
    try {
      const [workspaceAfter, connectionsAfter] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      const advisoryAfter = captureNetworkingAdvisoryState(
        coreCommands.issuedCommandCount,
        workspaceAfter,
        connectionsAfter,
      );
      observed.advisoryInert = networkingAdvisoryStateUnchanged(advisoryBefore, advisoryAfter)
        && document.querySelector('[data-testid="locations-overlay"]') === locationsOverlay
        && locationsOpen()
        && !connectionsOpen()
        && document.querySelector('[data-testid="connections-overlay"]') == null;
    } catch (error) {
      console.error("networking autorun: could not verify advisory state", error);
      await finish();
      return;
    }

    let assistedBefore;
    try {
      const [workspaceBefore, connectionsBefore] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      assistedBefore = captureNetworkingAdvisoryState(0, workspaceBefore, connectionsBefore);
    } catch (error) {
      console.error("networking autorun: could not snapshot assisted-mount state", error);
      await finish();
      return;
    }

    assistedSmbRow.click();
    while (!document.querySelector('[data-testid="network-manual-share"]') && performance.now() < deadline) await sleep(50);
    document.querySelector<HTMLButtonElement>('[data-testid="network-manual-share"]')?.click();
    let networkDialog: HTMLElement | null = null;
    while (networkDialog == null && performance.now() < deadline) {
      networkDialog = document.querySelector<HTMLElement>(
        '[data-testid="add-network-location-overlay"]',
      );
      if (networkDialog == null) await sleep(50);
    }
    const assistedAddress = networkDialog?.querySelector<HTMLInputElement>(
      '[data-testid="network-location-address"]',
    );
    const assistedType = networkDialog?.querySelector<HTMLSelectElement>(
      '[data-testid="network-location-type"]',
    );
    const assistedShare = networkDialog?.querySelector<HTMLInputElement>(
      '[data-testid="network-location-share"]',
    );
    const assistedAutoReconnect = networkDialog?.querySelector<HTMLInputElement>(
      '[data-testid="network-location-auto-reconnect"]',
    );
    const modalInputs = Array.from(
      networkDialog?.querySelectorAll<HTMLInputElement>("input") ?? [],
    );
    observed.assistedCredentialsPresent = modalInputs.some(
      (input) => input.type === "password",
    );
    observed.assistedDialog = networkDialog != null
      && assistedAddress != null
      && modalInputs.includes(assistedAddress)
      && assistedType?.value === "smb"
      && assistedAddress.value.includes(assistedSmbHost)
      && assistedShare != null
      && modalInputs.includes(assistedShare)
      && assistedShare?.value === ""
      && assistedAutoReconnect == null
      && document.activeElement === assistedShare;
    if (!observed.assistedDialog || assistedShare == null || networkDialog == null) {
      console.error("networking autorun: unmounted SMB row did not open the focused dialog");
      await finish();
      return;
    }

    assistedShare.value = assistedSmbShare;
    assistedShare.dispatchEvent(new InputEvent("input", { bubbles: true }));
    networkDialog.querySelector("summary")?.click();
    let plan: HTMLElement | null = null;
    while (plan == null && performance.now() < deadline) {
      plan = networkDialog.querySelector<HTMLElement>(
        '[data-testid="network-location-smb-plan"]',
      );
      if (plan == null) await sleep(50);
    }
    observed.assistedPlanUrl = networkDialog
      .querySelector<HTMLElement>('[data-testid="network-location-smb-url"]')
      ?.textContent ?? null;
    observed.assistedPlanCommand = networkDialog
      .querySelector<HTMLElement>('[data-testid="network-location-smb-command"]')
      ?.textContent ?? null;
    observed.assistedPlan = plan != null
      && assistedShare.value === assistedSmbShare
      && observed.assistedPlanUrl != null
      && observed.assistedPlanCommand != null;
    if (!observed.assistedPlan) {
      console.error("networking autorun: assistance plan did not render");
      await finish();
      return;
    }

    networkDialog
      .querySelector<HTMLButtonElement>('[data-testid="network-location-smb-copy"]')
      ?.click();
    while (!networkDialog.textContent?.includes("Command copied.") && performance.now() < deadline) {
      await sleep(50);
    }
    observed.assistedCopiedCommand = networkingClipboard();
    observed.assistedCopied = networkDialog.textContent?.includes("Command copied.") === true
      && observed.assistedCopiedCommand === observed.assistedPlanCommand;

    networkDialog
      .querySelector<HTMLButtonElement>('[data-testid="network-location-connect"]')
      ?.click();
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    await coreCommands.awaitIdle();
    while (
      document.querySelector('[data-testid="add-network-location-overlay"]') === networkDialog
      && networkDialog.querySelector('[role="alert"]') == null
      && performance.now() < deadline
    ) await sleep(50);
    const overlayAfterOpen = document.querySelector('[data-testid="add-network-location-overlay"]');
    observed.assistedOpened = overlayAfterOpen !== networkDialog
      || networkDialog.querySelector('[role="alert"]') != null;

    try {
      const [workspaceAfter, connectionsAfter] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      const assistedAfter = captureNetworkingAdvisoryState(0, workspaceAfter, connectionsAfter);
      observed.assistedStateUnchanged = networkingAdvisoryStateUnchanged(
        assistedBefore,
        assistedAfter,
      );
    } catch (error) {
      console.error("networking autorun: could not verify assisted-mount state", error);
      await finish();
      return;
    }

    if (document.querySelector('[data-testid="add-network-location-overlay"]') === networkDialog) {
      networkDialog
        .querySelector<HTMLButtonElement>('[data-testid="network-location-close"]')
        ?.click();
    }
    while (networkLocationDraft() != null && performance.now() < deadline) await sleep(50);
    try {
      await execute("panel.drive_menu", { pane: "left" });
      handleExecutedCommand("panel.drive_menu", "left");
    } catch (error) {
      console.error("networking autorun: could not reopen Locations for SFTP", error);
      await finish();
      return;
    }
    let reopenedLocations: HTMLElement | null = null;
    sftpRow = undefined;
    while (sftpRow == null && performance.now() < deadline) {
      reopenedLocations = document.querySelector<HTMLElement>('[data-testid="locations-overlay"]');
      sftpRow = Array.from(
        reopenedLocations?.querySelectorAll<HTMLElement>('[data-location-focus]') ?? [],
      ).find((row) => row.textContent?.includes(fixture.sftpHost));
      if (sftpRow == null) await sleep(50);
    }
    if (sftpRow == null) {
      console.error("networking autorun: SFTP row missing after assisted dialog closed");
      await finish();
      return;
    }
    sftpRow.click();
    let sftpDialog: HTMLElement | null = null;
    while (sftpDialog == null && performance.now() < deadline) {
      sftpDialog = document.querySelector<HTMLElement>(
        '[data-testid="add-network-location-overlay"]',
      );
      if (sftpDialog == null) await sleep(50);
    }
    if (sftpDialog == null) {
      console.error("networking autorun: SFTP row did not open the unified dialog");
      await finish();
      return;
    }
    const sftpType = sftpDialog.querySelector<HTMLSelectElement>(
      '[data-testid="network-location-type"]',
    );
    sftpDialog.querySelector<HTMLButtonElement>('[data-testid="network-location-save-only"]')?.click();
    const nickname = sftpDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-nickname"]',
    );
    const host = sftpDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-address"]',
    );
    const port = sftpDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-port"]',
    );
    const username = sftpDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-username"]',
    );
    observed.prefillNickname = nickname?.value ?? null;
    observed.prefillHost = host?.value ?? null;
    observed.prefillPort = port == null ? null : Number.parseInt(port.value, 10);
    observed.prefillUsername = username?.value ?? null;
    observed.sftpPrefill = !locationsOpen()
      && networkLocationDraft() != null
      && sftpType?.value === "sftp"
      && document.querySelector('[data-testid="locations-overlay"]') == null
      && observed.prefillNickname === fixture.sftpNickname
      && observed.prefillHost === fixture.sftpHost
      && observed.prefillPort === 22
      && observed.prefillUsername === "";

    sftpDialog
      .querySelector<HTMLButtonElement>('[data-testid="network-location-close"]')
      ?.click();
    while (networkLocationDraft() != null && performance.now() < deadline) await sleep(50);

    let manualWorkspaceBefore: WorkspaceSnapshot;
    let manualConnectionsBefore: Awaited<ReturnType<typeof loadConnectionState>>;
    try {
      [manualWorkspaceBefore, manualConnectionsBefore] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      observed.manualConnectionCountBefore = manualConnectionsBefore.length;
      await execute("panel.drive_menu", { pane: "left" });
      handleExecutedCommand("panel.drive_menu", "left");
    } catch (error) {
      console.error("networking autorun: could not prepare manual add", error);
      await finish();
      return;
    }

    let manualLocations: HTMLElement | null = null;
    let manualAddButton: HTMLButtonElement | undefined;
    while (manualAddButton == null && performance.now() < deadline) {
      manualLocations = document.querySelector<HTMLElement>('[data-testid="locations-overlay"]');
      manualAddButton = Array.from(
        manualLocations?.querySelectorAll<HTMLButtonElement>("button") ?? [],
      ).find((button) => button.textContent?.trim() === "Connect to server");
      if (manualAddButton == null) await sleep(50);
    }
    if (manualAddButton == null) {
      console.error("networking autorun: manual Add network location action missing");
      await finish();
      return;
    }
    manualAddButton.click();

    let manualDialog: HTMLElement | null = null;
    while (manualDialog == null && performance.now() < deadline) {
      manualDialog = document.querySelector<HTMLElement>(
        '[data-testid="add-network-location-overlay"]',
      );
      if (manualDialog == null) await sleep(50);
    }
    const manualType = manualDialog?.querySelector<HTMLSelectElement>(
      '[data-testid="network-location-type"]',
    );
    const manualAddress = manualDialog?.querySelector<HTMLInputElement>(
      '[data-testid="network-location-address"]',
    );
    const manualInputs = Array.from(
      manualDialog?.querySelectorAll<HTMLInputElement>("input") ?? [],
    );
    observed.manualCredentialsPresent = manualInputs.some((input) => {
      const identity = `${input.type} ${input.name} ${input.id}`.toLowerCase();
      return identity.includes("password")
        || identity.includes("credential")
        || identity.includes("secret");
    });
    observed.manualDialog = manualDialog != null
      && manualType?.value === ""
      && manualAddress != null
      && !observed.manualCredentialsPresent
      && !locationsOpen()
      && document.querySelector('[data-testid="locations-overlay"]') == null;
    if (!observed.manualDialog || manualDialog == null || manualAddress == null) {
      console.error("networking autorun: manual action did not open secret-free SFTP form");
      await finish();
      return;
    }

    manualAddress.value = fixture.manualSftpAddress;
    manualAddress.dispatchEvent(new InputEvent("input", { bubbles: true }));
    manualDialog.querySelector<HTMLButtonElement>('[data-testid="network-location-save-only"]')?.click();
    const manualNickname = manualDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-nickname"]',
    );
    const manualHost = new URL(manualAddress.value).hostname;
    const manualPort = manualDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-port"]',
    );
    const manualUsername = manualDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-username"]',
    );
    const manualRemoteRoot = manualDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-remote-root"]',
    );
    const manualAutoReconnect = manualDialog.querySelector<HTMLInputElement>(
      '[data-testid="network-location-auto-reconnect"]',
    );
    observed.manualAddressFilled = manualAddress.value === fixture.manualSftpAddress
      && manualHost === fixture.manualSftpHost
      && Number.parseInt(manualPort?.value ?? "", 10) === fixture.manualSftpPort
      && manualUsername?.value === fixture.manualSftpUsername
      && manualRemoteRoot?.value === fixture.manualSftpRemoteRoot;
    if (
      !observed.manualAddressFilled
      || manualNickname == null
      || manualAutoReconnect == null
    ) {
      console.error("networking autorun: manual SFTP address did not fill the visible fields");
      await finish();
      return;
    }

    manualNickname.value = fixture.manualSftpNickname;
    manualNickname.dispatchEvent(new InputEvent("input", { bubbles: true }));
    manualAutoReconnect.checked = fixture.manualSftpAutoReconnect;
    manualAutoReconnect.dispatchEvent(new Event("change", { bubbles: true }));
    manualDialog
      .querySelector<HTMLButtonElement>('[data-testid="network-location-save-only"]')
      ?.click();
    while (!manualDialog.textContent?.includes("Saved. Not connected.") && performance.now() < deadline) await sleep(50);
    manualDialog.querySelector<HTMLButtonElement>('[data-testid="network-location-close"]')?.click();
    while (networkLocationDraft() != null && performance.now() < deadline) await sleep(50);

    try {
      const [manualWorkspaceAfter, manualConnectionsAfter] = await Promise.all([
        loadWorkspace(),
        loadConnectionState(),
      ]);
      observed.manualConnectionCountAfter = manualConnectionsAfter.length;
      const saved = manualConnectionsAfter.find(
        (connection) => connection.nickname === fixture.manualSftpNickname,
      );
      observed.savedNickname = saved?.nickname ?? null;
      observed.savedHost = saved?.host ?? null;
      observed.savedPort = saved?.port ?? null;
      observed.savedUsername = saved?.username ?? null;
      observed.savedRemoteRoot = saved?.remote_root ?? null;
      observed.savedAutoReconnect = saved?.auto_reconnect ?? null;
      observed.savedCredentialPresent = saved?.credential_present ?? null;
      observed.savedConnected = saved?.connected ?? null;
      observed.manualPaneUnchanged = networkingAdvisoryStateUnchanged(
        captureNetworkingAdvisoryState(0, manualWorkspaceBefore, []),
        captureNetworkingAdvisoryState(0, manualWorkspaceAfter, []),
      );
      observed.manualSaved = observed.manualConnectionCountAfter
          === observed.manualConnectionCountBefore + 1
        && observed.savedNickname === fixture.manualSftpNickname
        && observed.savedHost === fixture.manualSftpHost
        && observed.savedPort === fixture.manualSftpPort
        && observed.savedUsername === fixture.manualSftpUsername
        && observed.savedRemoteRoot === fixture.manualSftpRemoteRoot
        && observed.savedAutoReconnect === fixture.manualSftpAutoReconnect
        && observed.savedCredentialPresent === false
        && observed.savedConnected === false;
    } catch (error) {
      console.error("networking autorun: fresh manual SFTP query failed", error);
      await finish();
      return;
    }

    await finish();
  }


  /**
   * QUICKTHORN_UI_AUTORUN=connections product loop (task 6.4):
   * 1. Open manager via connections.manager_open.
   * 2. Save fixture connection; fresh Query::Connections shows it.
   * 3. First-time connect → password → TOFU accept against empty known_hosts.
   * 4. Fresh query: connected + credential_present; open remote + ListWindow has marker.
   * 5. Disconnect → not connected; delete → gone.
   * 6. Host-key mismatch (tampered known_hosts): refusal, no accept.
   */
  async function runConnectionsAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 120_000;
    const observed: ConnectionsAutorunObservation = {
      saved: false,
      tofuAccepted: false,
      connected: false,
      credentialPresent: false,
      remoteListingOk: false,
      paneKind: null,
      paneLabel: null,
      expectedPaneLabel: "",
      disconnected: false,
      deleted: false,
      mismatchRefused: false,
    };

    const fail = async () => {
      await reportConnectionsResult(observed);
    };

    let fixture;
    try {
      fixture = await loadConnectionsAutorunFixture();
    } catch (err) {
      console.error("connections autorun: fixture unavailable", err);
      await fail();
      return;
    }
    observed.expectedPaneLabel = fixture.nickname;

    const controller = createConnectionsController({ query, dispatch });
    controller.setKnownHostsPath(fixture.knownHostsPath);

    try {
      await execute("connections.manager_open");
      handleExecutedCommand("connections.manager_open");
    } catch (err) {
      console.error("connections autorun: manager_open failed", err);
      await fail();
      return;
    }

    while (!connectionsOpen() && performance.now() < deadline) {
      await sleep(50);
    }
    if (!connectionsOpen()) {
      console.error("connections autorun: overlay never opened");
      await fail();
      return;
    }

    controller.setForm({
      nickname: fixture.nickname,
      host: fixture.host,
      port: fixture.port,
      username: fixture.user,
      remote_root: "/",
      auto_reconnect: false,
      kind: "sftp",
    });
    try {
      await controller.save();
    } catch (err) {
      console.error("connections autorun: save failed", err);
      await fail();
      return;
    }
    const afterSave = controller.snapshot().connections.find(
      (c) => c.nickname === fixture.nickname,
    );
    if (afterSave == null) {
      console.error("connections autorun: saved nickname missing from query");
      await fail();
      return;
    }
    observed.saved = true;

    try {
      await controller.connect(fixture.nickname);
    } catch (err) {
      console.error("connections autorun: connect (password prompt) failed", err);
      await fail();
      return;
    }
    if (controller.snapshot().passwordPrompt == null) {
      console.error("connections autorun: expected first-time password prompt");
      await fail();
      return;
    }
    try {
      // The autorun fixture drives the legacy stored-credential path, so its
      // consent is explicit rather than the controller's unchecked default.
      await controller.submitPassword(fixture.password, true);
    } catch (err) {
      console.error("connections autorun: submitPassword failed", err);
      await fail();
      return;
    }
    const tofu = controller.snapshot().hostKeyPrompt;
    if (tofu == null || tofu.kind !== "untrusted") {
      console.error("connections autorun: expected TOFU untrusted prompt", tofu);
      await fail();
      return;
    }
    if (!canAcceptHostKey(tofu)) {
      console.error("connections autorun: TOFU must be acceptable");
      await fail();
      return;
    }
    try {
      await controller.acceptHostKey();
    } catch (err) {
      console.error("connections autorun: acceptHostKey failed", err);
      await fail();
      return;
    }
    observed.tofuAccepted = true;

    const afterConnect = controller.snapshot().connections.find(
      (c) => c.nickname === fixture.nickname,
    );
    if (!afterConnect?.connected || !afterConnect.credential_present) {
      console.error("connections autorun: not connected/credential after TOFU", afterConnect);
      await fail();
      return;
    }
    observed.connected = true;
    observed.credentialPresent = true;

    const locId = sftpLocationId(
      fixture.user,
      fixture.host,
      fixture.port,
      "/",
    );
    try {
      await execute("locations.open", { id: locId, pane: "left" });
      handleExecutedCommand("locations.open");
      await refetch();
    } catch (err) {
      console.error("connections autorun: locations.open failed", err);
      await fail();
      return;
    }

    let listingOk = false;
    while (performance.now() < deadline) {
      try {
        const ws = await loadWorkspace();
        const pane = ws.left;
        const listed = await query({
          ListWindow: { tab: pane.active_tab, offset: 0, len: 200 },
        });
        if ("Window" in listed) {
          const names = listed.Window.rows.map((r) => r.name);
          if (names.includes(fixture.marker)) {
            listingOk = true;
            break;
          }
        }
      } catch (err) {
        console.error("connections autorun: ListWindow", err);
      }
      await sleep(50);
    }
    if (!listingOk) {
      console.error("connections autorun: marker missing from remote listing");
      await fail();
      return;
    }
    observed.remoteListingOk = true;

    try {
      const ws = await loadWorkspace();
      const chromeResult = await query({ PaneChrome: { tab: ws.left.active_tab } });
      if (!('PaneChrome' in chromeResult)) {
        throw new Error(`expected PaneChrome, got ${Object.keys(chromeResult)[0]}`);
      }
      observed.paneKind = chromeResult.PaneChrome.provider_kind;
      observed.paneLabel = chromeResult.PaneChrome.provider_label;
    } catch (error) {
      console.error("connections autorun: PaneChrome label query failed", error);
      await fail();
      return;
    }

    try {
      await controller.disconnect(fixture.nickname);
    } catch (err) {
      console.error("connections autorun: disconnect failed", err);
      await fail();
      return;
    }
    if (
      controller.snapshot().connections.find((c) => c.nickname === fixture.nickname)
        ?.connected
    ) {
      console.error("connections autorun: still connected after disconnect");
      await fail();
      return;
    }
    observed.disconnected = true;

    try {
      // Forget is addressed by the stable record id; the legacy nickname
      // adapter is gone, so the autorun resolves the id the same way the
      // manager's own Forget row does.
      const toForget = controller
        .snapshot()
        .connections.find((c) => c.nickname === fixture.nickname);
      if (toForget == null) {
        throw new Error(`unknown connection: ${fixture.nickname}`);
      }
      controller.requestForget(toForget.id);
      await controller.confirmForget();
    } catch (err) {
      console.error("connections autorun: delete failed", err);
      await fail();
      return;
    }
    if (
      controller.snapshot().connections.some((c) => c.nickname === fixture.nickname)
    ) {
      console.error("connections autorun: nickname still listed after delete");
      await fail();
      return;
    }
    observed.deleted = true;

    // Re-save + mismatch refusal against tampered known_hosts.
    controller.setForm({
      nickname: fixture.nickname,
      host: fixture.host,
      port: fixture.port,
      username: fixture.user,
      remote_root: "/",
      auto_reconnect: false,
      kind: "sftp",
    });
    await controller.save();
    controller.setKnownHostsPath(fixture.mismatchKnownHostsPath);
    // Credential is on file from earlier store_password — keychain connect.
    await controller.connect(fixture.nickname);
    const mismatch = controller.snapshot().hostKeyPrompt;
    if (mismatch == null || mismatch.kind !== "mismatch") {
      console.error("connections autorun: expected HostKeyMismatch refusal", mismatch);
      await fail();
      return;
    }
    if (canAcceptHostKey(mismatch)) {
      console.error("connections autorun: mismatch must never be acceptable");
      await fail();
      return;
    }
    observed.mismatchRefused = true;

    await reportConnectionsResult(observed);
  }

  /**
   * Pane-chrome drive-menu button: the same `panel.drive_menu` execute +
   * shell routing path the Alt+F1/F2 chord takes, targeted at the clicked pane.
   */
  async function driveMenuFor(pane: ExecutedPane): Promise<void> {
    await execute("panel.drive_menu", { pane });
    handleExecutedCommand("panel.drive_menu", pane);
  }

  /** Open routed shell chrome after a UI entry-point command succeeds. */
  const helpFocus = createHelpFocusRestorer({
    findPaneRows: (side) =>
      document.querySelector<HTMLElement>(`[data-testid="${paneRowsTestId(side)}"]`),
    // Menu-originated Help returns to the Settings trigger: the toolbar
    // restores it before routing, so the focused control at capture time is
    // already the right one. A pane-originated F1 captures the pane rows
    // through the same read and keeps its existing restore path.
    activeControl: () => {
      const active = document.activeElement;
      return active instanceof HTMLElement && active !== document.body ? active : null;
    },
    fallback: (side) => focusPaneRows(side),
  });
  const helpLifecycle = createHelpOverlayLifecycle({
    getOpen: helpOpen,
    setOpen: setHelpOpen,
    capture: () => helpFocus.capture(resolveActiveSide()),
    restore: () => helpFocus.restore(resolveActiveSide()),
  });

  function openFavoritesQuickMenu(invoker?: HTMLButtonElement, initialFocus: "first" | "last" = "first", pane?: PaneSide) {
    if (favoritesQuickMenu()) { setFavoritesQuickMenu(undefined); return; }
    resolver.reset();
    let capturedSide = pane ?? resolveActiveSide();
    const capture = captureFolderContext(pane).then(context => { capturedSide = context.source.pane; return context; });
    const active = document.activeElement;
    const origin = invoker ?? (active instanceof HTMLElement && active !== document.body ? active
      : document.querySelector<HTMLElement>(`[data-testid="${paneRowsTestId(capturedSide)}"]`) ?? document.body);
    setFavoritesQuickMenu({ capture, origin, initialFocus, anchor: () => invoker?.getBoundingClientRect()
      ?? document.querySelector<HTMLElement>(`.pane[data-side="${capturedSide}"] .tabstrip`)?.getBoundingClientRect() });
  }

  function openShellOverlayFor(id: string, pane?: ExecutedPane, pickerArgs?: HotlistGoArgs, comparisonArgs?: Record<string, unknown>) {
    let fileToolOpening: Promise<unknown> | undefined;
    routeExecutedShellOverlay(id, (target) => {
      if (target === "palette") { setPaletteQuery(""); setPaletteOpen(true); }
      else if (target === "history") setHistoryOpen(true);
      else if (target === "favorites-quick-menu") openFavoritesQuickMenu(undefined, "first", pane);
      else if (target === "hotlist") {
        setHotlistRelocation(undefined);
        setHotlistAdd(false);
        setHotlistSource(hotlistPickerSource(id));
        setHotlistPane(pane);
        setHotlistCapture(() => pickerArgs?.context ? Promise.resolve(pickerArgs.context) : captureFolderContext(pane));
        setHotlistMode(pickerArgs?.mode);
        setHotlistManage(id === "hotlist.manage_open");
        setHotlistOpen(true);
      }
      else if (target === "locations") {
        setLocationsPane(resolveLocationsPane(pane));
        setLocationsOpen(true);
      } else if (target === "settings") setSettingsOpen(true);
      else if (target === "managed-folders") {
        setManagedInitialSection("folders");
        setManagedFoldersOpen(true);
      }
      else if (target === "managed-tools" || target === "developer-storage") {
        setSettingsEntrySection("managed");
        setSettingsTargetId(target === "managed-tools" ? "managed.tools-heading" : undefined);
        setSettingsOpen(true);
      }
      else if (target === "help") helpLifecycle.open();
      else if (target === "viewer") setViewerOpen(true);
      else if (target === "diff" || target === "sync") setComparisonOpen({ kind: target, args: comparisonArgs });
      else if (target === "find") setFindOpen(true);
      else if (target === "multi-rename") setMultiRenameOpen(true);
      else if (target === "connections") setConnectionsOpen(true);
      else if (target === "file-properties") fileToolOpening = propertiesRouter.route();
      else if (target === "open-with") fileToolOpening = openFileTool("OpenWith", null);
      else if (target === "system-menu") fileToolOpening = openSystemMenuFromActivePane();
      else if (target === "git-history") setGitHistoryOpen(true);
      else if (target === "git-revision") setGitRevisionOpen(true);
      else if (target === "git-worktree") setGitWorktreeOpen(true);
    });
    return fileToolOpening;
  }

  function adoptFavoriteRelocation(handoff: FavoriteRelocationHandoff) {
    setMessage(null); setFavoriteChordFailure(undefined);
    openShellOverlayFor("hotlist.go", handoff.context.source.pane, { ...handoff.args, context: handoff.context });
    setHotlistRelocation(handoff);
  }

  /** Active pane side for focus restore after modal dismiss. */
  /** What the active pane's shown tab lists (`find_results` while fed), from the Workspace snapshot. */
  function activeListingKind(): string | null {
    if (workspace.error != null) return null;
    const ws = workspace();
    if (ws == null) return null;
    const pane = ws.active_side === "left" ? ws.left : ws.right;
    return pane.tabs.find((tab) => tab.tab === pane.active_tab)?.listing_kind ?? null;
  }

  function resolveActiveSide(): ExecutedPane {
    if (workspace.error == null) {
      const ws = workspace();
      if (ws?.active_side === "left" || ws?.active_side === "right") {
        return ws.active_side;
      }
    }
    return "left";
  }

  /** Esc / Close / re-F3 — drop session, clear signal, focus pane rows. */
  function closeViewerOverlay() {
    void dismissViewer({
      execute,
      clearOpen: () => setViewerOpen(false),
      focusPane: () => focusPaneRows(resolveActiveSide()),
    });
  }

  /**
   * Find panel dismiss — every route hides without `find.cancel`
   * (workspace-find-redesign 4.1): the controller keeps the search and
   * watches it for the statusbar while the dialog is hidden. Jump and feed
   * move pane-visible state (navigation, find-results mode) while the dialog
   * was open, so the workspace snapshot must catch up — otherwise the pane
   * keeps rendering the pre-jump/pre-feed projection.
   */
  function closeFindOverlay(refreshPanes = false, returnFocus: HTMLElement | null = null) {
    dismissFind({
      clearOpen: () => {
        setFindOpen(false);
        findController.hide();
      },
      // Back to whatever opened Find (toolbar button, pane rows); the active
      // pane when that element is gone or after jump/feed moved the panes.
      focusPane: () => returnFindFocus(returnFocus, () => focusPaneRows(resolveActiveSide())),
    });
    if (refreshPanes) {
      void refetch();
    }
  }

  /**
   * Edit search from a fed pane's strip (workspace-find-redesign 4.3): the
   * workspace's one Find dialog, back on its Search page with the search,
   * draft and results the controller kept. Nothing starts until the user
   * submits, and the fed pane keeps its results.
   */
  function editFindSearch() {
    findController.rememberDialog({ page: "search", view: "criteria" });
    setFindOpen(true);
  }

  /**
   * A fed pane's Close results was accepted by core (4.4). The gateway
   * already refreshed the workspace and that pane; what is left is quick
   * view, which previews the ACTIVE pane's cursor (core moved it from the
   * hit back to the folder entry), and keyboard focus, which the removed
   * Close button may have held. Nothing here activates a pane.
   */
  function findResultsClosed(tab: number) {
    const ws = workspace.error == null ? workspace() : undefined;
    if (quickViewEnabled() && ws != null && closedTabIsActive(ws, tab)) {
      setQuickViewRevision((n) => n + 1);
    }
    if (document.activeElement == null || document.activeElement === document.body) {
      focusPaneRows(resolveActiveSide());
    }
  }

  /** Multi-rename dismiss — clear signal and restore pane focus. */
  function closeMultiRenameOverlay() {
    void dismissMultiRename({
      clearOpen: () => setMultiRenameOpen(false),
      focusPane: () => focusPaneRows(resolveActiveSide()),
    });
  }

  /** Esc / Close — clear the open signal and restore pane focus. The core
   *  request itself is released by the dialog's own `CloseFileTool`. */
  function closeFileToolOverlay() {
    setFileToolPurpose(null);
    setFileToolReason(null);
    setFileToolFolder(null);
    focusPaneRows(resolveActiveSide());
  }

  function closeConnectionsOverlay() {
    const pane = managerTarget()?.pane ?? resolveLocationsPane();
    setManagerTarget(undefined);
    void dismissConnections({
      clearOpen: () => setConnectionsOpen(false),
      focusPane: () => focusPaneRows(pane),
    });
  }

  /**
   * One shell-owned Help → Settings/Keymap → Help context.
   *
   * Help is closed before Settings opens and reopened only after Settings
   * closes, so the two are never simultaneously modal, and the origin
   * captured when Help first opened is the one Done hands back to.
   */
  const helpKeymapHandoff = new HelpKeymapHandoff({
    closeHelp: () => helpLifecycle.closeForHandoff(),
    openHelp: (filters, focusCommandId) => {
      setHelpFilters(filters);
      setHelpFocusCommandId(focusCommandId);
      setHelpHandoffOpen(false);
      helpLifecycle.reopen();
    },
    openKeymap: (targetCommandId) => {
      setKeymapTargetCommandId(targetCommandId);
      setSettingsEntrySection("keymap");
      setHelpHandoffOpen(true);
      setSettingsOpen(true);
    },
    closeSettings: () => {
      setSettingsOpen(false);
      setSettingsEntrySection(undefined);
      setKeymapTargetCommandId(null);
      void refreshShellSettings();
    },
    restoreOrigin: () => {
      setHelpHandoffOpen(false);
      // Done ends the visit for good: the workspace, not Help, is where the
      // user asked to be, so the next independent F1 starts clean rather
      // than reopening on filters from a round trip they already finished.
      setHelpFilters(initialHelpFilters());
      setHelpFocusCommandId(null);
      helpFocus.restore(resolveActiveSide());
    },
  });

  function closeHelpOverlay() {
    // A later independent opening starts on All commands, empty query,
    // checkbox off — the visit's remembered filters die with the visit.
    setHelpFilters(helpKeymapHandoff.reset());
    setHelpFocusCommandId(null);
    setHelpHandoffOpen(false);
    helpLifecycle.close();
  }

  function restoreTreeFocusToPane() {
    const target = document.activeElement;
    if (target !== document.body && !target?.closest(".folder-tree")) return;
    focusPaneRows(resolveActiveSide());
  }

  function restoreTreeFocusAfterClose() {
    void Promise.resolve(refetch()).then(restoreTreeFocusToPane);
  }

  /**
   * Shared post-execute shell effects for chord resolve and palette confirm:
   * refresh classification, theme re-apply, and overlay routing.
   */
  function handleExecutedCommand(
    id: string,
    pane?: ExecutedPane,
    options: { refresh?: boolean; comparisonArgs?: Record<string, unknown> } = {},
  ) {
    // Undo, Redo, and user_command.run own their status feedback; their job
    // events or UserCommandOutcome handler drive follow-up updates directly.
    if (
      isClipboardCommand(id) ||
      id === "file.undo" ||
      id === "file.redo" ||
      isUserCommandRunId(id)
    ) {
      return;
    }
    setMessage(null);
    updates.settle();
    if (id === "ui.check_updates") {
      void updates.check();
      return;
    }
    // Any executed command may have moved the cursor or the selection, and so
    // what a permanent delete would resolve to. The chord path witnesses this
    // in `keyboardRoute.ts` (where it is under test); this call covers the
    // callers that do not go through a chord — palette confirm, the overlay
    // pickers, the autoruns. Counting a chord execution on both paths is
    // harmless: the gate compares marks for *change*, never for magnitude.
    confirmDeleteGate.noteExecution();
    if (id === "queue.clear_history") {
      void queue.syncAfterHistoryCleared().catch(() => {});
      return;
    }
    if (id.startsWith("tree.")) {
      if (id === "tree.panel_cycle") void refreshShellSettings();
      if (id === "tree.open") void refetch();
      if (id === "tree.focus") focusInPaneTree(document, resolveActiveSide());
      if (id === "tree.unfocus") restoreTreeFocusAfterClose();
      return;
    }
    // The quick filter does nothing in a pane showing find results (core
    // keeps it a no-op over the overlay): say so rather than swallow the key
    // (workspace-find-redesign 4.5; sort and marks work there since UX-10).
    const restricted = fedPaneRestrictionFor(id, activeListingKind());
    if (restricted != null) {
      setMessage(restricted);
      return;
    }
    // Opening a request only captures intent. Refreshing both panes here
    // competes with its destination check; accepted jobs have their own events.
    if ((id === "file.copy" || id === "file.copy_same_folder" || id === "file.move") && coreCommands.transfers.state() != null) {
      return;
    }
    if (id === "ui.quick_filter_open") {
      focusQuickFilter(resolveActiveSide());
      return;
    }
    if (id === "ui.path_edit_open") {
      openPathEdit(resolveActiveSide());
      return;
    }
    if (id === "view.quick_search_open") {
      quickViewController?.openSearch();
      return;
    }
    // Toggling quick view off while its preview holds DOM focus must return
    // the keyboard to the active pane rows (desktop-viewer spec) — checked
    // ahead of the toggle branch below so that branch's body stays exactly
    // what `quickview.test.ts`'s source pin expects.
    if (id === "view.quick_toggle" && isQuickViewPreviewFocusTarget(document.activeElement)) {
      focusPaneRows(resolveActiveSide());
    }
    // Ctrl+Q: core flipped Workspace.quick_view_enabled — re-read the
    // snapshot so both panes derive the swap from core truth. A refetch no
    // longer disturbs FilePanel (tab/chrome identities are memoized), so
    // the old remount hazard this branch used to dodge is gone.
    if (id === "view.quick_toggle") {
      setQuickViewRevision(0);
      void refetch();
      return;
    }
    if (id === "compare.files" || id === "sync.start") {
      openShellOverlayFor(id, pane, undefined, options.comparisonArgs);
      return;
    }
    if (id === "panel.compare_dirs") {
      if (options.refresh !== false && workspace.error == null) {
        const ws = workspace();
        if (ws) {
          setStale(ws.left.active_tab, (n) => n + 1);
          setStale(ws.right.active_tab, (n) => n + 1);
        }
        void query("Workspace").then((res) => {
          if (res && typeof res === "object" && "Workspace" in res) {
            setMessage(res.Workspace.compare_notice ?? null);
          }
        }).catch(() => {});
      }
      return;
    }
    // Cursor / selection only change marks inside an unchanged directory —
    // re-query the active tab window instead of remounting both panes via
    // a full Workspace reload (that was the Up/Down flicker).
    if (options.refresh !== false) {
      if (isCursorOrSelectionOnly(id)) {
        // `workspace()` throws while the resource sits in a terminal error
        // state (Solid's Suspense-oriented contract) — checked first so an
        // uncaught throw here would not surface as an unhandled rejection.
        if (workspace.error == null) {
          const ws = workspace();
          if (ws) {
            const tab = executedPaneTab(ws, pane);
            setStale(tab, (n) => n + 1);
          }
        }
      } else {
        // Path, tabs, file ops, pane switch: snapshot must catch up.
        void refetch();
        // A fed pane's re-sort emits no listing event (UX-10): re-query its
        // window as well.
        if (reordersActiveWindow(id) && workspace.error == null) {
          const ws = workspace();
          if (ws) setStale(executedPaneTab(ws, pane), (n) => n + 1);
        }
      }
    }
    // theme_cycle / row_hover_toggle wrote the next value to the settings store
    // (core owns the state) — the shell only knows to re-read and re-apply.
    if (id === "ui.theme_cycle" || id === "ui.row_hover_toggle") {
      void loadAndApplyTheme();
    }
    if (id === "nav.refresh" || id === "file.delete" || id === "file.trash") {
      refreshLocalPaneCapacity();
    }
    // Remaining commands re-target the preview while enabled (cursor /
    // selection / path) — toggle handled above. The controller debounces.
    if (quickViewEnabled()) {
      setQuickViewRevision((n) => n + 1);
    }
    // view.close from a non-UI path (e.g. palette, once reachable): clear the
    // open signal and restore pane focus without re-dispatching.
    if (id === "view.close") {
      setViewerOpen(false);
      focusPaneRows(resolveActiveSide());
      return;
    }
    // Picker-only Go invocations were intercepted before Execute. A completed
    // targeted Go is navigation and must not reopen the picker afterward.
    if (id !== "hotlist.go") return openShellOverlayFor(id, pane);
  }

  /**
   * A function-key-bar button was clicked. Same path the palette confirm uses:
   * execute the command through the gateway (unless it is a picker-only id, of
   * which the fixed roster has none), then run the post-execute shell routing so
   * overlay-opening commands (`view.open`, `find.start`, `palette.open`,
   * `ui.settings_open`) behave identically to invoking them from the palette.
   */
  const routeShellActivation = createShellCommandActivator({
    // A palette or chrome pick of a place command shows its outcome like the picker does.
    execute: async (id, args) => { const result = await execute(id, args); void placeFeedback.fromResult(result); handleGitStageOrWorktreeResult(result); return result; },
    withArchivePassword: archivePasswords.run,
    activeTab: activeTabId,
    confirmDelete: confirmDeleteGate,
    onExecuted: handleExecutedCommand,
    onNeedsName: (id) => void openArgumentPrompt(id),
    onNeedsRename: () => openInlineRenameFromChrome(),
    onNeedsHotlist: () => openShellOverlayFor("hotlist.go"),
    onFailed: setMessage,
  });

  /**
   * Task 2.2: address to the pane resolved fresh at THIS call, not one
   * memoized when the button was rendered — `panel.drive_menu` is the one
   * toolbar command with an explicit `PaneArgs` target, so it alone routes
   * through `driveMenuFor`; everything else keeps the existing implicit-
   * active-pane path (desktop-shell spec: "Concurrent pane action cannot
   * redirect a toolbar operation"; proven in `toolbarPaneDispatch.test.ts`).
   *
   * `onDriveMenuFailed: setMessage` gives `driveMenuFor` the same failure
   * containment `routeShellActivation` already has, on the one path the
   * fn-bar, palette, context menu and toolbar all share (fix round 1:
   * without this, a `panel.drive_menu` failure was an unhandled rejection
   * with no user-visible message).
   */
  const activateAtResolvedPane = createActivateAtResolvedPane({
    resolveActiveSide,
    routeShellActivation,
    driveMenuFor,
    onDriveMenuFailed: setMessage,
  });

  async function activateShellCommand(id: string, contextIntent?: ContextMenuIntent, linkKind?: "junction") {
    setMessage(null);
    if (isDockEntry(id)) { await activateDockEntry(id); return; }
    if (await captureShellAction()(id)) return;
    if (id === "file.create_link" && linkKind) {
      await openArgumentPrompt(id, undefined, linkKind);
      return;
    }
    if (contextIntent != null && id === "file.pack") {
      // Pack resolves its inputs at submission. Keep the scope while the prompt owns it.
      await openArgumentPrompt(id, contextIntent);
      return;
    }
    if (contextIntent != null && id === "file.trash") {
      const result = await coreCommands.capture(() => query("ChosenScope"));
      if (!("ChosenScope" in result)) throw new Error("Unable to capture the delete target.");
      await routeShellActivation(id, result.ChosenScope);
      return;
    }
    if (
      id === "trash.restore" ||
      id === "trash.restore_to" ||
      id === "trash.purge" ||
      id === "trash.empty"
    ) {
      const side = resolveActiveSide();
      const tab = activeTabId();
      if (tab == null) {
        setMessage("No active Trash tab.");
        return;
      }
      try {
        const res = await coreCommands.capture(() =>
          query({ TrashWindow: { pane: side, tab, offset: 0, len: 0 } }),
        );
        if ("TrashWindow" in res) {
          await runTrashCommand(id, buildTrashCapture(res.TrashWindow));
          return;
        }
      } catch (err) {
        setMessage(err instanceof Error ? err.message : String(err));
        return;
      }
    }
    await activateAtResolvedPane(id);
  }

  /**
   * The tab a file command would resolve in — core's active tab as the shell
   * last saw it, or `null` when the snapshot cannot say (still loading, or in
   * a terminal error state). Only ever a *refinement* of the delete prompt's
   * staleness guard: `null` makes it count every listing invalidation instead
   * of just this tab's, which fails safe.
   */
  function activeTabId(): number | null {
    if (workspace.error != null) return null;
    const ws = workspace();
    if (!ws) return null;
    return ws.active_side === "left" ? ws.left.active_tab : ws.right.active_tab;
  }

  /** Activate the named opaque tab and refetch its owning pane's state. */
  async function activateTab(tab: number) {
    setMessage(null);
    const command = activateTabCommand(tab);
    try {
      await execute(command.id, command.args);
      handleExecutedCommand(command.id);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  // UX-31: the tab strip's right-click menu. One open at a time; the row and
  // folder menus close when it opens.
  const [tabMenuIntent, setTabMenuIntent] = createSignal<{
    tab: TabSnapshot;
    tabCount: number;
    active: boolean;
    anchor: { x: number; y: number };
    origin: HTMLElement;
  } | null>(null);
  function openTabContextMenu(tab: TabSnapshot, anchor: { x: number; y: number }, origin: HTMLElement) {
    dismissOpenContextMenu();
    setFolderMenuIntent(null);
    const ws = workspace();
    const pane = ws == null ? undefined : [ws.left, ws.right].find((column) => column.tabs.some((t) => t.tab === tab.tab));
    setTabMenuIntent({
      tab,
      tabCount: pane?.tabs.length ?? 1,
      active: pane?.active_tab === tab.tab && ws?.active_side === pane?.side,
      anchor,
      origin,
    });
  }
  async function runTabMenuCommand(id: string, tab: number) {
    setMessage(null);
    try {
      switch (id) {
        case "tab.new":
          return await newTab(tab);
        case "tab.close":
          return await closeTab(tab);
        case "tab.close_others": {
          const activate = activateTabCommand(tab);
          await execute(activate.id, activate.args);
          handleExecutedCommand(activate.id);
          await execute("tab.close_others");
          handleExecutedCommand("tab.close_others");
          return;
        }
        case "tab.lock_toggle":
          await execute("tab.lock_toggle", { tab });
          handleExecutedCommand("tab.lock_toggle");
          return;
        case "tab.reopen_closed":
          await execute("tab.reopen_closed");
          handleExecutedCommand("tab.reopen_closed");
          return;
      }
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /**
   * Tabstrip ✕: close the named tab (opaque id, any column, active or not)
   * and refresh through the same post-execute path a chord would take.
   * `tab.close` is not cursor-only, so `handleExecutedCommand` refetches the
   * workspace snapshot — which is what removes the tab from the strip.
   */
  async function closeTab(tab: number) {
    setMessage(null);
    const command = closeTabCommand(tab);
    try {
      await execute(command.id, command.args);
      handleExecutedCommand(command.id);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /** Address this pane's active tab, then open a new tab in that column. */
  async function newTab(tab: number) {
    setMessage(null);
    try {
      const activate = activateTabCommand(tab);
      await execute(activate.id, activate.args);
      handleExecutedCommand(activate.id);
      const command = newTabCommand();
      await execute(command.id);
      handleExecutedCommand(command.id);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  let pointerRevision = 0;
  let pointerPaneAction: { scope: DockScope; ready: Promise<boolean> } | undefined;

  function runPointerPlan(side: PaneSide, plan: PointerCommandStep[]): Promise<boolean> {
    const revision = ++pointerRevision;
    const snapshot = workspace.error == null ? workspace() : undefined;
    const scope = snapshot ? dockScope(snapshot, side) : undefined;
    const ready = apply();
    pointerPaneAction = scope ? { scope, ready } : undefined;
    void ready.then(() => {
      if (pointerRevision === revision) pointerPaneAction = undefined;
    });
    return ready;

    async function apply(): Promise<boolean> {
      try {
        for (const step of plan) {
          await execute(step.id, step.args);
          if (step.refresh === "workspace") {
            handleExecutedCommand(step.id, undefined, { refresh: false });
            // Publish the new active pane before refreshing its cursor window.
            await refetch();
            if (pointerRevision !== revision || resolveActiveSide() !== side ||
                (scope && !sameDockScope(dock.scope(), scope))) return false;
          } else {
            handleExecutedCommand(step.id);
          }
        }
        return true;
      } catch (error) {
        setMessage(errorText(error));
        return false;
      }
    }
  }

  async function routePointerFromMouse(
    side: PaneSide,
    index: number,
    modifiers: PointerModifiers,
  ): Promise<boolean> {
    setMessage(null);
    // Clicking a row parks an inline rename before changing the cursor.
    suspendRename("left-the-row");
    return runPointerPlan(side, pointerCommandPlan({
      activePane: resolveActiveSide(),
      targetPane: side,
      index,
      ...modifiers,
    }));
  }

  function routeCheckboxFromMouse(side: PaneSide, index: number): Promise<boolean> {
    setMessage(null);
    return runPointerPlan(side, pointerCheckboxPlan({
      activePane: resolveActiveSide(),
      targetPane: side,
      index,
      ctrl: false,
      shift: false,
    }));
  }

  /** A background click activates the pane and clears its marks, keeping its cursor. */
  function routeBackgroundClickFromMouse(side: PaneSide): Promise<boolean> {
    setMessage(null);
    suspendRename("left-the-row");
    return runPointerPlan(side, pointerBackgroundPlan(
      { activePane: resolveActiveSide(), targetPane: side },
      tcCompat().keep_marks === true,
    ));
  }

  /**
   * Escape in the active pane's list, once no empty filter bar, Type-to-Jump
   * prefix or quick filter is left to clear (UX-13): core's `select.clear`.
   */
  async function clearSelectionFromEscape(side: PaneSide): Promise<void> {
    if (side !== resolveActiveSide()) return;
    try {
      await execute("select.clear");
      handleExecutedCommand("select.clear");
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /** A side mouse button: activate the pane it was pressed over, then go back or forward there. */
  async function navigateFromSideButton(side: PaneSide, direction: "back" | "forward"): Promise<void> {
    suspendRename("left-the-row");
    await focusTrashPane(side);
    // The tab closed or the switch failed: never navigate the other pane.
    if (resolveActiveSide() !== side) return;
    const pane = workspace.error == null ? workspace()?.[side] : undefined;
    const route = pane?.tabs.find(tab => tab.tab === pane.active_tab)?.route.kind;
    await activateShellCommand(sideButtonCommand(direction, mouseBackButton(), route));
  }

  function contextMenuIdentityIsCurrent(
    identity: Pick<ContextMenuIntent, "side" | "tab">,
  ): boolean {
    if (workspace.error != null) return false;
    const snapshot = workspace();
    if (snapshot == null || snapshot.active_side !== identity.side) return false;
    const pane = identity.side === "left" ? snapshot.left : snapshot.right;
    return pane.active_tab === identity.tab;
  }

  // One open at a time: a right-click publishes twice (button press and the
  // native contextmenu event), and two concurrent inactive-pane opens each
  // toggled `panel.switch` (UX-15b).
  const openContextMenu = serializeContextMenuOpens(openContextMenuNow);
  // Ending the row target changes neither the rendered marks nor the cursor.
  const contextMenuDismissal = createContextMenuDismissal(async (token) => {
    await execute("select.context_release", { token });
  });

  function dismissOpenContextMenu() {
    const intent = contextMenuIntent();
    if (intent == null) return;
    setContextMenuIntent(null);
    contextMenuDismissal.dismissed(intent);
  }

  async function openContextMenuNow(intent: ContextMenuIntent) {
    setFolderMenuIntent(null);
    return openContextMenuAfterCursorPlacement(intent, {
      prepareScope: async (current) => {
        if (current.side !== resolveActiveSide()) {
          await execute("panel.switch");
          handleExecutedCommand("panel.switch", undefined, { refresh: false });
          await refetch();
        }
        const result = await execute("select.context_prepare", contextPrepareArgs(current));
        if (result == null || !("ContextScope" in result)) return null;
        handleExecutedCommand("select.context_prepare");
        return result.ContextScope;
      },
      isCurrent: contextMenuIdentityIsCurrent,
      publishOpen: setContextMenuIntent,
    });
  }

  async function validateContextMenuScope(current: ContextMenuIntent): Promise<boolean> {
    if (current.scope == null) return false;
    try {
      await execute("select.context_validate", { token: current.scope.token });
      return true;
    } catch {
      return false;
    }
  }

  createEffect(() => {
    const intent = contextMenuIntent();
    if (intent != null && !contextMenuIdentityIsCurrent(intent)) {
      // Unmount skips onDismiss; release here so the row target cannot stay behind.
      dismissOpenContextMenu();
    }
  });

  createEffect(() => {
    const intent = folderMenuIntent();
    if (intent != null && !contextMenuIdentityIsCurrent(intent)) {
      setFolderMenuIntent(null);
    }
  });

  /**
   * Background right-click: activate the pane, capture its current folder
   * through core (marks untouched), then publish the folder menu. A refusal
   * (for example a listing replaced under the click) is shown, not opened.
   */
  async function openFolderContextMenu(intent: FolderContextMenuIntent): Promise<boolean> {
    setMessage(null);
    // A background right-click leaves the edited row: park a pending inline
    // rename with its text before anything else runs. Never commit it.
    suspendRename("left-the-row");
    dismissOpenContextMenu();
    setFolderMenuIntent(null);
    try {
      if (intent.side !== resolveActiveSide()) {
        await execute("panel.switch");
        handleExecutedCommand("panel.switch", undefined, { refresh: false });
        await refetch();
      }
      const result = await execute("select.context_prepare", folderContextPrepareArgs(intent));
      if (result == null || !("ContextScope" in result) || result.ContextScope.folder == null) {
        return false;
      }
      if (!contextMenuIdentityIsCurrent(intent)) return false;
      setFolderMenuIntent({ ...intent, scope: result.ContextScope });
      return true;
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  /** `select.context_validate` for a folder scope; a stale one says so. */
  async function validateFolderToken(token: number): Promise<boolean> {
    try {
      await execute("select.context_validate", { token });
      return true;
    } catch {
      setMessage(FOLDER_MENU_STALE_MESSAGE);
      return false;
    }
  }

  /** Perform one validated folder action against its captured folder. */
  async function performFolderMenuAction(action: FolderMenuAction, intent: FolderContextMenuIntent): Promise<void> {
    if (action.kind === "paste") {
      // The destination is the captured folder; core refuses it if it moved.
      await clipboard.run("file.clipboard_paste", null, action.destination);
    } else if (action.kind === "name") {
      folderNamePrompt = { id: action.id, token: action.token };
      await openArgumentPrompt(action.id);
    } else if (action.kind === "properties") {
      await propertiesRouter.routeFolder(action.folder);
    } else if (action.kind === "systemMenu") {
      await runSystemMenuForFolder(action.folder, intent, {
        extendedVerbs: false,
        keyboard: false,
        includeQuickthornItems: false,
        fallbackToQuickthornMenu: false,
      });
    } else if (action.kind === "userCommand") {
      await runUserCommand(action.id, { scope: action.scope });
    } else {
      try {
        if (action.id === "hotlist.add") {
          const captured = await captureFolderContext(intent.side);
          if (captured.source.tab !== intent.tab || !intent.scope || !await validateFolderToken(intent.scope.token)) return;
          const draft = await query({ FolderFavoriteDraft: { source: captured.source } });
          if ("FolderFavoriteDraft" in draft && draft.FolderFavoriteDraft.connection) {
            if (!await validateFolderToken(intent.scope.token)) return;
            setHotlistFeedback(undefined);
            setHotlistPane(intent.side);
            setHotlistCapture(() => Promise.resolve(captured));
            setHotlistManage(false);
            setHotlistAdd(true);
            setHotlistSource("favorites");
            setHotlistOpen(true);
            return;
          }
        }
        const result = await execute(action.id, action.args);
        if (action.id === "hotlist.add" && result && "FavoriteMutation" in result) {
          setHotlistFeedback(result.FavoriteMutation);
          openShellOverlayFor("hotlist.go", resolveActiveSide());
          return;
        }
        handleExecutedCommand(action.id);
      } catch (err) {
        setMessage(err instanceof Error ? err.message : String(err));
      }
    }
  }

  function activateOpenFolderContextMenu(
    intent: FolderContextMenuIntent,
    entry: ContextMenuCommand,
  ): Promise<boolean> {
    // No folder action may run over a live inline rename draft (inert when the
    // menu's open already parked it, or while a submission is in flight).
    suspendRename("left-the-row");
    return activateFolderContextMenuCommand(intent, entry, {
      close: () => {
        setFolderMenuIntent(null);
        intent.origin.focus();
      },
      isCurrent: contextMenuIdentityIsCurrent,
      validate: (current) =>
        current.scope == null ? Promise.resolve(false) : validateFolderToken(current.scope.token),
      perform: (action) => performFolderMenuAction(action, intent),
    });
  }

  async function activateOpenContextMenu(id: string): Promise<boolean> {
    const intent = contextMenuIntent();
    if (intent == null) return false;
    return contextMenuDismissal.activate(intent, () => activateContextMenuCommand(intent, id, {
      close: () => {
        if (contextMenuIntent() === intent) setContextMenuIntent(null);
      },
      isCurrent: contextMenuIdentityIsCurrent,
      validate: validateContextMenuScope,
      route: async (id) => {
        if (id === "file.system_menu") {
          await runSystemMenuForItems(intent, {
            extendedVerbs: false,
            keyboard: intent.invocation === "keyboard",
            includeQuickthornItems: false,
            fallbackToQuickthornMenu: false,
            findMode: false,
          });
          return;
        }
        if (id.startsWith("vcs.")) {
          await execute(id, intent.scope ? { scope: intent.scope } : undefined);
          return;
        }
        if (id.startsWith(USER_COMMAND_PIN_PREFIX)) {
          await runUserCommand(id.slice(USER_COMMAND_PIN_PREFIX.length), {
            scope: intent.scope,
          });
          return;
        }
        if (requiresInlineRename(id)) {
          renameTargetToOpen = resolveRenameTarget(intent.side, intent.tab, intent.index);
        }
        if (await captureClipboardAction(intent.source ?? null)(id)) return;
        await activateShellCommand(id, intent);
        if (id === "file.copy" || id === "file.move") {
          // Transfer validation still compares the live choice with its draft.
          const owner = coreCommands.transfers.state()?.owner;
          if (owner == null) return;
          await new Promise<void>((resolve) => createRoot((dispose) => {
            createEffect(() => {
              if (coreCommands.transfers.state()?.owner === owner) return;
              dispose();
              resolve();
            });
          }));
        }
      },
    }));
  }

  async function runContextMenuAutorun(): Promise<void> {
    const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
    const deadline = performance.now() + 60_000;
    const observed: ContextMenuAutorunObservation = {
      initialCursorPath: null,
      targetPath: null,
      cursorBeforeAction: null,
      viewPathAfterAction: null,
    };
    const freshCursorPath = async (): Promise<string | null> => {
      const result = await query("CursorPath");
      if (!("CursorPath" in result)) {
        throw new Error(`expected CursorPath, got ${Object.keys(result)[0]}`);
      }
      return result.CursorPath;
    };

    try {
      let ws: WorkspaceSnapshot | null = null;
      while (ws == null && performance.now() < deadline) {
        if (workspace.error == null) ws = workspace() ?? null;
        if (ws == null) await sleep(50);
      }
      if (ws == null) throw new Error("workspace never became ready");
      const pane = ws.active_side === "left" ? ws.left : ws.right;
      observed.initialCursorPath = await freshCursorPath();

      let targetIndex: number | null = null;
      while (targetIndex == null && performance.now() < deadline) {
        const listed = await query({ ListWindow: { tab: pane.active_tab, offset: 0, len: 500 } });
        if ("Window" in listed && listed.Window.complete) {
          const candidates = new Set([
            CONTEXT_MENU_AUTORUN_FILE_A,
            CONTEXT_MENU_AUTORUN_FILE_B,
          ]);
          const index = listed.Window.rows.findIndex((row) => {
            if (!candidates.has(row.name) || row.is_dir) return false;
            return observed.initialCursorPath == null || !observed.initialCursorPath.endsWith(row.name);
          });
          if (index >= 0) {
            targetIndex = index;
            const rootPath = pane.tabs.find((tab) => tab.tab === pane.active_tab)?.path ?? "";
            const separator = rootPath.includes("\\") ? "\\" : "/";
            observed.targetPath = `${rootPath.replace(/[\\/]$/, "")}${separator}${listed.Window.rows[index]!.name}`;
          }
        }
        if (targetIndex == null) await sleep(50);
      }
      const origin = document.querySelector<HTMLElement>(
        `[data-testid="pane-${ws.active_side}-rows"]`,
      ) ?? undefined;
      if (targetIndex == null || origin == null || observed.targetPath == null) {
        throw new Error("non-cursor fixture row never became available");
      }

      const opened = await openContextMenu({
        side: ws.active_side,
        tab: pane.active_tab,
        index: targetIndex,
        anchor: { x: 0, y: 0 },
        origin,
      });
      if (!opened) throw new Error("context menu did not publish after cursor placement");
      observed.cursorBeforeAction = await freshCursorPath();
      if (!(await activateOpenContextMenu("view.open"))) {
        throw new Error("context action was refused");
      }
      const view = await query({ View: { offset: 0, len: 1 } });
      if (!("View" in view)) throw new Error(`expected View, got ${Object.keys(view)[0]}`);
      observed.viewPathAfterAction = view.View.path;
    } catch (err) {
      console.error("context-menu autorun failed", err);
    }
    await reportContextMenuResult(observed);
  }

  /** Double-click: pane switch + cursor via the pointer plan, then `file.activate`. */
  async function activateRowFromMouse(target: RowActivateTarget) {
    if (!(await routePointerFromMouse(target.pane, target.index, { ctrl: false, shift: false }))) {
      return;
    }
    try {
      await archivePasswords.run(() => execute("file.activate", {
        index: target.index,
        source_id: target.source_id,
        generation: target.generation,
        pane: target.pane,
        tab: target.tab,
        ...(target.entry_token ? { entry_token: target.entry_token } : {}),
      }));
      handleExecutedCommand("file.activate");
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    }
  }

  /**
   * Sequencing lives in `keys/keyboardRoute.ts` — the mark placement and the
   * confirm-prompt's chord suppression are decisions a `.tsx` cannot have
   * tests for. What stays here is only the shell's own effects.
   */
  // Quick View's Git diff re-asks when any pane's Git scan lands or the
  // `[vcs] git` setting flips (git-quick-view-diff review).
  const quickViewGitRevision = () =>
    `${gitSettings()?.enabled === true}:${Object.values(gitRevisions).reduce((sum, n) => sum + n, 0)}`;
  const overlayChordState = () => ({
    confirmDeleteOpen: confirmDeleteGate.pending() !== null || dropQuestion() != null,
    introOpen: introOpen(),
    namePromptOpen: namePromptId() != null || archivePasswords.prompt() != null || archiveJobPrompt() != null,
    paletteOpen: paletteOpen(),
    helpOpen: helpOpen(),
    hotlistOpen: hotlistOpen(),
    favoritesQuickMenuOpen: favoritesQuickMenu() !== undefined,
    historyOpen: historyOpen(),
    locationsOpen: locationsOpen(),
    addNetworkLocationOpen: networkLocationDraft() != null,
    settingsOpen: settingsOpen() || gitChangesOpen() || gitHistoryOpen() || gitRevisionOpen() || svnChangesOpen() || managedFoldersOpen(),
    settingsMenuOpen: settingsMenuOpen(),
    helpHandoffActive: helpHandoffOpen(),
    viewerOpen: viewerOpen() || (quickViewEnabled() && document.querySelector(".quick-view-window[open]") != null),
    comparisonOpen: comparisonOpen() != null,
    findOpen: findOpen(),
    multiRenameOpen: multiRenameOpen(),
    connectionsOpen: connectionsOpen(),
    fileToolOpen: fileToolPurpose() != null,
    contextMenuOpen: contextMenuIntent() != null || openTreeMenus() > 0 || shellMenuActive(),
    transferDetailsOpen: queue.detailsJobId() != null || archiveTests.current() != null,
    transferRequestOpen: coreCommands.transfers.state() != null,
    conflictOpen: conflictQuestionOpen(focusedConflictJob()),
  });
  // UX-01: the one place that returns DOM focus to the active pane's list
  // (startup, Tab, any overlay that closed without handing focus elsewhere).
  createActivePaneFocus({
    activeFolder: () => activeFileDestination()?.path ?? null,
    activeSide: () => {
      if (workspace.error != null) return null;
      const side = workspace()?.active_side;
      return side === "left" || side === "right" ? side : null;
    },
    overlayOwnsFocus: () => shouldSuppressChords(overlayChordState()),
    readerKeepsFocus: quickViewReaderKeepsFocus,
    operationPromptOpen: () => namePromptId() != null || confirmDeleteGate.pending() != null,
    revision: () => (workspace.error == null ? workspace() : undefined),
    focusPane: focusPaneRows,
  });
  const commandKeyHold = new CommandKeyHold();
  function toggleQuickViewSize() {
    document.querySelector<HTMLButtonElement>('[data-testid="quick-view-expand"]')?.click();
  }

  /** Tab in and out of the split preview; N / P change file while reading. */
  function routeQuickViewReader(event: RoutableKeyEvent): boolean {
    if (!quickViewEnabled() || resolver.sequence.length > 0) return false;
    const action = quickViewReaderAction(event, paneSwitchBindings());
    if (action == null || (action === "enter" && !focusQuickViewReader())) return false;
    event.preventDefault();
    if (action === "leave") focusPaneRows(resolveActiveSide());
    if (action === "next" || action === "previous") void stepQuickViewFile(action);
    return true;
  }

  async function stepQuickViewFile(direction: "next" | "previous") {
    // A page of one row moves one entry in every layout; `cursor.down` would
    // move a whole grid row in Thumbnails.
    const id = direction === "next" ? "cursor.page_down" : "cursor.page_up";
    try {
      await execute(id, { rows: 1 });
      handleExecutedCommand(id);
    } catch (error) {
      setMessage(error instanceof Error ? error.message : String(error));
    }
  }

  async function onKeyDown(event: KeyboardEvent) {
    // The active pane shows the Network list: its navigation keys belong to
    // that list even when focus sits on the page body. Without this they went
    // to core and answered "this action requires a file route" (NW3). A key
    // pressed on a button or field keeps its own meaning.
    const keyTarget = event.target;
    if (shellMenuActive()) {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        void cancelSystemShellMenu();
      }
      return;
    }
    const dockEntryCurrent = dock.entryGuard();
    if (
      activeCatalogueRouteKind() != null &&
      !shouldSuppressChords(overlayChordState()) &&
      !(keyTarget instanceof HTMLElement && keyTarget.closest(".folder-tree")) &&
      !(keyTarget instanceof HTMLElement && keyTarget.closest("button, a, input, select, textarea, [contenteditable]") != null) &&
      routeCatalogueKey(resolveActiveSide(), event)
    ) {
      event.preventDefault();
      return;
    }
    const list = event.target instanceof HTMLElement && event.target.matches(".panel__scroller[data-source-id]") ? event.target : null;
    if (isRightAltEvent(event)) setRightAltPressed(true);
    else if (isRightAltPressed() && !event.altKey && typeof event.getModifierState === "function" && !event.getModifierState("AltGraph")) setRightAltPressed(false);
    const activation = pointerPaneAction;
    const clickRevision = pointerRevision;
    const clickedPane = activation && list?.dataset.pane === activation.scope.pane &&
      list.dataset.tab === String(activation.scope.tab) ? activation : undefined;
    const dockEntryAllowed = () => clickRevision === pointerRevision &&
      dockEntryCurrent(clickedPane?.scope) && !shouldSuppressChords(overlayChordState());
    const rightAltDown = isRightAltPressed();
    const filterSeed = list ? quickFilterSeedInput(event, rightAltDown) : null;
    const listTarget = list ? { pane: list.dataset.pane as PaneSide, tab: Number(list.dataset.tab), source_id: Number(list.dataset.sourceId) } : null;
    // Right Alt / AltGraph has no chord syntax in core: open and focus Quick
    // Filter synchronously so the very next typed letter lands in the filter
    // box instead of racing an async chord-resolution IPC into Jump-to.
    // Also handle Ctrl+Alt+Dead (AltGr dead-key digits on European layouts)
    // synchronously because `isTextEntryKey` would otherwise drop `Dead`.
    const immediateRightAltFilter = filterSeed != null && listTarget != null &&
      (rightAltDown || event.getModifierState?.("AltGraph") === true || (event.ctrlKey && event.altKey && event.key === "Dead")) &&
      resolver.sequence.length === 0 &&
      !shouldSuppressChords({ ...overlayChordState(), confirmDeleteOpen: confirmDeleteGate.pending() !== null });
    if (immediateRightAltFilter) {
      event.preventDefault();
      if (list?.dataset.searchActive === "true") {
        void execute("cursor.quick_search", { action: "clear", ...listTarget }).catch(() => undefined);
      }
      focusQuickFilter(listTarget.pane, filterSeed);
      return;
    }
    const candidate = filterSeed || !list ? null : filenameSearchInput(event, filenameSearchMode(), list.dataset.searchActive === "true");
    const searchTarget = candidate ? listTarget : null;
    // Let the user's keymap resolve first. Only the same, still-mounted reader may expand.
    const readerToExpand = list && isQuickViewPaneExpandShortcut(event, rightAltDown) &&
      resolver.sequence.length === 0 && quickViewEnabled() ? quickViewController : null;
    if (candidate || filterSeed || readerToExpand) event.preventDefault();
    await routeKeyDown(event, {
      hold: commandKeyHold,
      // A key typed before the copy/move dialog appeared belongs to it:
      // Enter confirms (once checked), Escape cancels. Other dialogs drop
      // held keys rather than guess.
      handOverToModal: (keyEvent) => {
        const transfers = coreCommands.transfers;
        if (transfers.state() == null) return;
        if (keyEvent.key === "Enter") void transfers.confirm();
        else if (keyEvent.key === "Escape") transfers.dismiss();
      },
      overlays: overlayChordState,
      activeTab: activeTabId,
      gate: confirmDeleteGate,
      feed: (keyEvent) => {
        if (document.activeElement?.id === "command-dock-input" && keyEvent.target !== document.activeElement) {
          return Promise.resolve({ kind: "ignored" });
        }
        return routeFilenameSearch(candidate, searchTarget, {
          feed: () => resolver.feed(keyEvent, clickedPane
            ? async () => await clickedPane.ready && dockEntryAllowed()
            : dockEntryAllowed, isCommandDockChord(keyEvent, dockBindings())),
          executed: pane => filenameSearchMode() === "command_line" ? { kind: "ignored" }
            : { kind: "executed", id: "cursor.quick_search", pane },
          current: () => (list === document.activeElement || (filenameSearchMode() === "command_line" && dock.hasFocus())) && list?.dataset.sourceId === String(listTarget?.source_id) && list?.dataset.tab === String(listTarget?.tab) && !shouldSuppressChords(overlayChordState()),
          execute: async args => {
            if (filenameSearchMode() === "command_line") dock.handleEntry("cmdline.focus", args.text ?? "");
            else await execute("cursor.quick_search", args);
          },
          quickFilterSeed: filterSeed && listTarget ? {
            seed: filterSeed,
            open: () => {
              if (list?.dataset.searchActive === "true") {
                void execute("cursor.quick_search", { action: "clear", ...listTarget }).catch(() => undefined);
              }
              return focusQuickFilter(listTarget.pane, filterSeed);
            },
          } : null,
        });
      },
      confirmationReason: () => resolver.lastConfirmationReason,
      allowEditableTarget: (keyEvent) =>
        quickViewEnabled() && isQuickViewEditableShortcut(keyEvent) || isCommandDockChord(keyEvent, dockBindings()),
      routeLocalShortcut: (keyEvent) => quickViewEnabled() && quickViewController != null &&
        routeQuickViewLocalShortcut(keyEvent, () => quickViewController?.openGoto(), toggleQuickViewSize) ||
        routeQuickViewReader(keyEvent),
      isQuickViewPreviewFocused: (keyEvent) => isQuickViewPreviewFocusTarget(keyEvent.target),
      restoreQuickViewFocus: () => focusPaneRows(resolveActiveSide()),
      setPending,
      onExecuted: (id, pane, _rows, folderOpen, comparisonArgs, dockInsert) => {
        if (isDockEntry(id)) {
          if (dockEntryAllowed()) dock.handleEntry(id, dockInsert);
          return;
        }
        if (!folderOpen) { handleExecutedCommand(id, pane, { comparisonArgs }); return; }
        setFavoriteChordFailure(undefined);
        handleExecutedCommand(id, pane, { refresh: false });
        void finishFavoriteChordOpen(folderOpen, { refresh: refetch, focus: focusPaneRows,
          overlayOwnsFocus: () => shouldSuppressChords(overlayChordState()) }).catch(error => setMessage(String(error)));
      },
      onNeedsName: (id) => {
        setMessage(null);
        void openArgumentPrompt(id);
      },
      // Shift+F6 captures the current core row after queued input, then opens
      // its editor. A rendered preview never chooses the operation target.
      onNeedsRename: () => {
        setMessage(null);
        openInlineRenameFromChrome();
      },
      onRelocation: adoptFavoriteRelocation,
      onNeedsHotlist: (args) => {
        setMessage(null);
        openShellOverlayFor("hotlist.go", undefined, args);
      },
      // A failed dispatch never lands the landing a previewed cursor step
      // promised — drop the preview so the highlight falls back to core's
      // authoritative cursor instead of waiting for it (ADR-0079).
      onFailed: (message, pane, error, args) => {
        if (!args) discardCursorPreview(pane ?? resolveActiveSide());
        setMessage(message);
        setFavoriteChordFailure(error && args ? { error, args } : undefined);
      },
      onUnbound: () => {
        setMessage(null);
        if (readerToExpand && readerToExpand === quickViewController && list === document.activeElement &&
          !shouldSuppressChords(overlayChordState())) toggleQuickViewSize();
      },
    });
  }

  function isRightAltEvent(event: KeyboardEvent): boolean {
    return event.code === "AltRight" || event.key === "AltGraph" || (event.key === "Alt" && event.location === 2);
  }

  function onKeyUp(event: KeyboardEvent) {
    if (isRightAltEvent(event)) setRightAltPressed(false);
    resolver.release(event);
  }
  onMount(() => {
    onCleanup(installSelectMenu());
    let suppressDragClick = false;
    const resetDragClick = () => { suppressDragClick = false; pointerDrag.cancel(); nativeDrag.releasePointer(); };
    const moveDragPointer = (event: MouseEvent) => {
      if (!pointerDrag.tracking) return;
      pointerDropPosition.x = event.clientX; pointerDropPosition.y = event.clientY;
      if (pointerDrag.move(event.clientX, event.clientY, (event.buttons & 1) !== 0, event.shiftKey, event.ctrlKey,
        nativeDropTarget({x: event.clientX, y: event.clientY}))) { suppressDragClick = true; event.preventDefault(); }
    };
    const releaseDragPointer = (event: MouseEvent) => {
      if (pointerDrag.tracking) pointerDrag.up(event.shiftKey, event.ctrlKey, nativeDropTarget({x: event.clientX, y: event.clientY}));
      nativeDrag.releasePointer();
    };
    const afterDragClick = (event: MouseEvent) => { if (suppressDragClick) { suppressDragClick = false; event.preventDefault(); event.stopImmediatePropagation(); } };
    // Escape mid-drag cancels the internal gesture (a native gesture's own
    // cancellation is the native adapter's business, not this listener's —
    // `PointerDrag.key` already refuses when the tracked gesture is native).
    // Capture phase so this runs, and can stop propagation, before the
    // ordinary keydown/routeKeyDown pipeline below sees the same Escape.
    const cancelDragOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") favoriteDropMenu.finish();
      if (event.key === "Escape" && pointerDrag.key("Escape")) {
        suppressDragClick = false;
        event.preventDefault();
        event.stopImmediatePropagation();
      }
    };
    const updateDragModifiers = (event: KeyboardEvent) => {
      if (event.key === "Shift" || event.key === "Control") pointerDrag.modifiers(event.shiftKey, event.ctrlKey);
    };
    const blockBrowserCtrlAccelerators = (event: KeyboardEvent) => {
      if (isRightAltEvent(event)) setRightAltPressed(true);
      if (event.ctrlKey && claimsBrowserAccelerator(event)) event.preventDefault();
    };
    const clearRightAltOnKeyUp = (event: KeyboardEvent) => {
      if (isRightAltEvent(event)) setRightAltPressed(false);
    };
    const freezeKeyDuringShellMenu = (event: KeyboardEvent) => {
      if (!shellMenuActive()) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        void cancelSystemShellMenu();
      }
    };
    const freezePointerDuringShellMenu = (event: MouseEvent) => {
      if (!shellMenuActive()) return;
      // Allow a second right-click to supersede a slow in-flight build.
      if (event.button === 2) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const sideButtons = createSideButtons({
      blocked: () => shouldSuppressChords(overlayChordState()) || folderMenuIntent() != null ||
        tabMenuIntent() != null || document.querySelector("dialog[open]") != null,
      activeSide: resolveActiveSide,
      navigate: (side, direction) => void navigateFromSideButton(side, direction),
    });
    // Before the listeners below, and in the capture phase: menus close on
    // `pointerdown`, and the press must still see them open.
    window.addEventListener("pointerdown", sideButtons.press, true);
    window.addEventListener("mousedown", sideButtons.press, true);
    window.addEventListener("mouseup", sideButtons.release, true);
    window.addEventListener("keydown", freezeKeyDuringShellMenu, true);
    window.addEventListener("pointerdown", freezePointerDuringShellMenu, true);
    window.addEventListener("mousedown", freezePointerDuringShellMenu, true);
    window.addEventListener("click", freezePointerDuringShellMenu, true);
    window.addEventListener("dblclick", freezePointerDuringShellMenu, true);
    window.addEventListener("mousemove", moveDragPointer, {passive: false});
    window.addEventListener("mousedown", resetDragClick, true);
    window.addEventListener("mouseup", releaseDragPointer);
    window.addEventListener("click", afterDragClick, true);
    window.addEventListener("keydown", blockBrowserCtrlAccelerators, true);
    window.addEventListener("keyup", clearRightAltOnKeyUp, true);
    window.addEventListener("keydown", cancelDragOnEscape, true);
    window.addEventListener("keydown", updateDragModifiers, true);
    window.addEventListener("keyup", updateDragModifiers, true);
    const nativeDragListener = listen<NativeDragEvent>("quickthorn-native-drag", ({payload}) => {
      void nativeDrag.event(payload, nativeDropTarget(payload));
    });
    onCleanup(() => {
      favoriteTransfers.dispose();
      droppedFavoriteOffer.dispose();
      favoriteDropMenu.finish();
      nativeDrag.dispose();
      pointerDrag.cancel();
      window.removeEventListener("pointerdown", sideButtons.press, true);
      window.removeEventListener("mousedown", sideButtons.press, true);
      window.removeEventListener("mouseup", sideButtons.release, true);
      window.removeEventListener("keydown", freezeKeyDuringShellMenu, true);
      window.removeEventListener("pointerdown", freezePointerDuringShellMenu, true);
      window.removeEventListener("mousedown", freezePointerDuringShellMenu, true);
      window.removeEventListener("click", freezePointerDuringShellMenu, true);
      window.removeEventListener("dblclick", freezePointerDuringShellMenu, true);
      window.removeEventListener("mousemove", moveDragPointer);
      window.removeEventListener("mousedown", resetDragClick, true);
      window.removeEventListener("mouseup", releaseDragPointer);
      window.removeEventListener("click", afterDragClick, true);
      window.removeEventListener("keydown", blockBrowserCtrlAccelerators, true);
      window.removeEventListener("keyup", clearRightAltOnKeyUp, true);
      window.removeEventListener("keydown", cancelDragOnEscape, true);
      window.removeEventListener("keydown", updateDragModifiers, true);
      window.removeEventListener("keyup", updateDragModifiers, true);
      void nativeDragListener.then(unlisten => unlisten());
    });
    window.addEventListener("keydown", (event) => void onKeyDown(event));
    window.addEventListener("keyup", onKeyUp);
    // A partial chord should not survive the window losing focus: the user
    // has gone elsewhere and the next key belongs to whatever they do next.
    window.addEventListener("blur", () => {
      setRightAltPressed(false);
      resolver.reset();
      setPending([]);
    });

    void runPaneCapacityHydration({
      hydrate: hydratePaneCapacity,
      settle: () => {
        setPaneCapacityPending(false);
        setPaneCapacityRevision((revision) => revision + 1);
      },
      reportFailure: (error) => console.error("could not hydrate pane capacity", error),
    });

    const onWindowFocusCapacity = () => refreshLocalPaneCapacity();
    window.addEventListener("focus", onWindowFocusCapacity);
    const capacityPollId = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        refreshLocalPaneCapacity();
      }
    }, 5_000);
    onCleanup(() => {
      window.removeEventListener("focus", onWindowFocusCapacity);
      window.clearInterval(capacityPollId);
    });

    void queueStatus()
      .then((status) => {
        setQueueError(status.queueError);
        setWritesAvailable(status.writesAvailable);
      })
      .catch((err: unknown) => {
        setQueueError(err instanceof Error ? err.message : String(err));
        setWritesAvailable(false);
      });

    // Task 6.3: the shell's own config-load diagnostics. Read once at mount,
    // like `queueStatus` above — these are startup facts about which files
    // this process resolved, not live state to poll. A failure to *read* them
    // is itself reported rather than swallowed, since silence is the exact
    // problem this closes.
    void loadConfigDiagnostics()
      .then((diagnostics) => {
        setConfigProblems(statusbarConfigProblems(diagnostics));
        setReconnectNotice((state) =>
          loadReconnectNotice(state, diagnostics.connectionsError),
        );
      })
      .catch((err: unknown) => {
        // Reported on its own line, not dressed up as one of the five store
        // failures: this is the bridge call itself failing, and claiming
        // `settings.toml` was malformed would send the user to the wrong file.
        setDiagnosticsError(err instanceof Error ? err.message : String(err));
      });

    void query("ManagedLastReport")
      .then((reply) => {
        if ("ManagedLastReport" in reply) {
          setManagedStartupNotice((state) =>
            loadManagedStartupNotice(state, reply.ManagedLastReport),
          );
        }
      })
      .catch(() => {
        // Missing or unreadable last-report.json stays quiet at startup.
      });

    // Task 8.3: QUICKTHORN_UI_AUTORUN=intro drives the intro's own dismissal path
    // (via `introDismiss`, exposed once `IntroOverlay` mounts) rather than
    // writing the settings flag directly — see `runIntroAutorun`'s doc.
    void introAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runIntroAutorun();
    });

    // F23 / route 2 (Part B): QUICKTHORN_UI_AUTORUN=theme-cycle drives
    // execute("ui.theme_cycle") directly (see `runThemeCycleAutorun`'s doc —
    // there is no binding for the resolver to reach) and confirms the
    // resolved theme changed with no restart.
    void themeCycleAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runThemeCycleAutorun();
    });

    // Phase 2B-ii: QUICKTHORN_UI_AUTORUN=overlays opens the palette via
    // palette.open, picks hotlist.add, and requires Query::Hotlist growth.
    void overlaysAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runOverlaysAutorun();
    });

    // Phase 2B-ii: QUICKTHORN_UI_AUTORUN=locations-menu opens via panel.drive_menu,
    // picks a differing location root, and requires Query::Workspace path change.
    void locationsMenuAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runLocationsMenuAutorun();
    });

    // Task 8.1: QUICKTHORN_UI_AUTORUN=config-ui opens the Config UI via
    // ui.settings_open, picks a theme other than the stored one, rebinds a
    // free chord, and requires a fresh Query::Settings *and* a fresh
    // Query::ResolveChord to reflect both — see `runConfigUiAutorun`'s doc.
    void configUiAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runConfigUiAutorun();
    });

    // Task 2.4: QUICKTHORN_UI_AUTORUN=viewer opens via view.open, re-queries View,
    // switches mode, scrolls the large fixture, closes, and requires
    // NoViewerSession — see `runViewerAutorun`'s doc.
    void viewerAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runViewerAutorun();
    });

    // Task 3.3: QUICKTHORN_UI_AUTORUN=quick-view toggles via view.quick_toggle,
    // re-queries QuickView after enable and cursor move, disables, and
    // requires QuickViewDisabled — see `runQuickViewAutorun`'s doc.
    void quickViewAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runQuickViewAutorun();
    });

    // Task 4.4: QUICKTHORN_UI_AUTORUN=find opens via find.start, polls Find to
    // completion, jumps, verifies cursor, cancels — see `runFindAutorun`'s doc.
    void findAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runFindAutorun();
    });

    // Task 5.4: QUICKTHORN_UI_AUTORUN=multi-rename previews, applies, settles the
    // job, verifies renamed listings, undoes, verifies restore — see
    // `runMultiRenameAutorun`'s doc.
    void multiRenameAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runMultiRenameAutorun();
    });

    // Task 6.4: QUICKTHORN_UI_AUTORUN=connections — full save/connect/TOFU/listing/
    // disconnect/delete + mismatch refusal — see `runConnectionsAutorun`.
    void connectionsAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runConnectionsAutorun();
    });

    // A real path-scoped provider hang must render Stalled before this driver
    // can activate Cancel and Retry and count the resulting DOM rows.
    void listingStallAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runListingStallAutorun();
    });

    // Networking-visible-discovery: deterministic drive/discovery fixtures,
    // cached query facts, and the real correlated SMB action helper.
    void networkingAutorunRequested().then((wanted) => {
      if (!wanted) return;
      setNetworkingAutorunActive(true);
      void networkingAutorunShouldDrive().then((shouldDrive) => {
        if (shouldDrive) void runNetworkingAutorun();
      });
    });

    void contextMenuAutorunRequested().then((wanted) => {
      if (!wanted) return;
      void runContextMenuAutorun();
    });

    // An acceptance run drives this same window: same assets, same code path,
    // measured. A separate build would measure something other than what
    // ships. Collection itself was already turned on in boot, before the
    // panes mounted and registered — see `enableInstrumentationForAutorun`.
    void autorunRequested().then((wanted) => {
      if (!wanted) return;
      void runAcceptance({
        scroller: panelUnderTest,
        renderedRows: renderedRowCount,
        total: () => {
          // These two callbacks outlive the initial load — the acceptance
          // run keeps polling through whatever the workspace resource does
          // later, including a failure — so `workspace()`'s throw-while-
          // errored contract has to be guarded here too, same as `onKeyDown`.
          if (workspace.error != null) return 0;
          const ws = workspace();
          if (!ws) return 0;
          const pane = ws.active_side === "left" ? ws.left : ws.right;
          return pane.tabs.find((t) => t.tab === pane.active_tab)?.total ?? 0;
        },
        eventsReceived: eventCount,
        roundtrips: roundtripSamples,
        timeOneQuery: async (offset: number) => {
          if (workspace.error != null) return 0;
          const ws = workspace();
          if (!ws) return 0;
          const pane = ws.active_side === "left" ? ws.left : ws.right;
          const tab = pane.active_tab;
          const started = performance.now();
          await query({ ListWindow: { tab, offset, len: 120 } });
          return performance.now() - started;
        },
      });
    });

    // Trailing debounced Workspace refresh for known-tab listing invalidations:
    // coalesces 150+ streaming batches into one trailing refresh 250 ms after
    // the last event, with a 1000 ms max-wait backstop so continuous churn still
    // refreshes periodically without flooding the workspace lock.
    let listingWorkspaceTimer: ReturnType<typeof setTimeout> | undefined;
    let listingWorkspaceBurstStart: number | undefined;
    const LISTING_WORKSPACE_DEBOUNCE_MS = 250;
    const LISTING_WORKSPACE_MAX_WAIT_MS = 1000;
    onCleanup(() => {
      if (listingWorkspaceTimer !== undefined) clearTimeout(listingWorkspaceTimer);
    });

    // Core says which tab went stale; the panel re-queries it. The tab id is
    // an address, not data — nothing rendered comes from the event itself,
    // which is what lets the shell's pump coalesce and drop them.
    void onListingInvalidated((tab) => {
      recordEvent();
      setStale(tab, (n) => n + 1);
      // The only witness the shell has of a rescan, which can re-point a
      // tab's chosen set with no command executing at all — so an open
      // permanent-delete confirmation for this tab must stop being
      // confirmable (`keys/confirmDelete.ts`, "the hazard these witnesses
      // only narrow").
      confirmDeleteGate.noteListingInvalidated(tab);
      // A restored quick-view can mount before its tab's listing finishes
      // streaming (review F2), or an empty folder can gain its first file:
      // quietly re-check when the active tab's listing updates instead of
      // polling on a timer.
      if (quickViewEnabled() && tab === activeTabId()) {
        void quickViewController?.refreshMissing();
      }
      // Refresh immediately if this tab isn't in the snapshot yet; otherwise
      // coalesce bursts into one trailing refresh (250 ms idle, 1000 ms max-wait).
      const currentWs = workspace.error == null ? workspace() : undefined;
      const tabKnown = currentWs != null
        && (currentWs.left.tabs.some((t) => t.tab === tab)
          || currentWs.right.tabs.some((t) => t.tab === tab));
      if (!tabKnown) {
        if (listingWorkspaceTimer !== undefined) {
          clearTimeout(listingWorkspaceTimer);
          listingWorkspaceTimer = undefined;
        }
        listingWorkspaceBurstStart = undefined;
        requestListingWorkspaceRefresh();
      } else {
        const now = Date.now();
        if (listingWorkspaceBurstStart === undefined) {
          listingWorkspaceBurstStart = now;
        }
        if (now - listingWorkspaceBurstStart >= LISTING_WORKSPACE_MAX_WAIT_MS) {
          if (listingWorkspaceTimer !== undefined) {
            clearTimeout(listingWorkspaceTimer);
            listingWorkspaceTimer = undefined;
          }
          listingWorkspaceBurstStart = undefined;
          requestListingWorkspaceRefresh();
        } else {
          if (listingWorkspaceTimer !== undefined) clearTimeout(listingWorkspaceTimer);
          const remaining = Math.min(
            LISTING_WORKSPACE_DEBOUNCE_MS,
            LISTING_WORKSPACE_MAX_WAIT_MS - (now - listingWorkspaceBurstStart),
          );
          listingWorkspaceTimer = setTimeout(() => {
            listingWorkspaceTimer = undefined;
            listingWorkspaceBurstStart = undefined;
            requestListingWorkspaceRefresh();
          }, remaining);
        }
      }
    }, (tab) => {
      recordEvent();
      setGitRevisions(tab, n => (n ?? 0) + 1);
      setDecorationRevisions(tab, n => (n ?? 0) + 1);
    }, (tab) => {
      recordEvent();
      setDecorationRevisions(tab, n => (n ?? 0) + 1);
    }).then(() => {
      // Catch a restored listing that finished between QuickView's mount
      // attach and async listener registration.
      if (quickViewEnabled()) void quickViewController?.refreshMissing();
    });

    void isSystemShellMenuAvailable().then((available) => setSystemMenuAvailable(available));

    void onTrashUpdated((_side, tab) => {
      recordEvent();
      setRevisions(tab, (n) => (n ?? 0) + 1);
      confirmDeleteGate.noteListingInvalidated(tab);
    });

    // JobUpdated re-queries queue state; only an authoritative terminal result
    // asks for reconciled pane state (Copy need not emit a source listing event).
    // Single-flight trailing with 0 ms artificial sleep: `quickthorn-ops::Engine`
    // already throttles steady Running ticks to 50 ms and emits state
    // transitions (Completed / Failed / AwaitingDecision) immediately, so the
    // UI sees job completion without waiting out a 100 ms timer gap while still
    // coalescing any burst that arrives while a refresh is in flight.
    const invalidateJob = createJobRefreshCoalescer((jobs) =>
      Promise.all([
        ...jobs.map((job) => queue.onJobUpdated(job)),
        // The band's own authority (`QueueSummary.active_total`/`featured`) is
        // a separate query from Jobs/Job/Undo — re-query it on the same
        // address rather than re-deriving it from `queue.jobs()`.
        queue.refreshQueueSummary().catch(() => {
          // Engine may be absent in some test fixtures; band stays idle.
        }),
      ]),
      0,
    );
    void onJobUpdated((job) => {
      recordEvent();
      invalidateJob(job);
    });
    void onFindUpdated((session) => {
      recordEvent();
      findController.onFindUpdated(session);
    });

    let disposedLocationsListener = false;
    let unlistenLocations: (() => void) | undefined;
    void onLocationsChanged((generation) => {
      setLocationsEventGeneration(generation);
      setLocationsRevision((revision) => revision + 1);
    }).then((unlisten) => {
      if (disposedLocationsListener) unlisten();
      else {
        unlistenLocations = unlisten;
        setLocationsListenerReady(true);
      }
    });
    onCleanup(() => {
      disposedLocationsListener = true;
      unlistenLocations?.();
    });

    // RecoveryChanged re-queries both recovery surfaces: the pane rows
    // (N13 banner / N14 pane) and the startup restore summary (task 5.2).
    // The Workspace snapshot rides along because the same event can mean a
    // route changed kind — a tab settled Unavailable or reopened live after
    // a reconnect — and the route is what the pane dispatch reads.
    let disposedRecoveryListener = false;
    let unlistenRecovery: (() => void) | undefined;
    void onRecoveryChanged(() => {
      recordEvent();
      void refreshRecoverySnapshot();
      void refreshRestoreSummary();
      requestListingWorkspaceRefresh();
    }).then((unlisten) => {
      if (disposedRecoveryListener) unlisten();
      else unlistenRecovery = unlisten;
    });
    onCleanup(() => {
      disposedRecoveryListener = true;
      unlistenRecovery?.();
    });

    // SpaceUsageChanged carries only a generation address; re-query both
    // visible tabs so active Size cells, share bars, and footers refresh.
    let disposedSpaceUsageListener = false;
    let unlistenSpaceUsage: (() => void) | undefined;
    const refreshVisibleWindows = () => {
      recordEvent();
      const ws = workspace();
      if (ws) {
        setStale(ws.left.active_tab, (n) => n + 1);
        setStale(ws.right.active_tab, (n) => n + 1);
      }
    };
    void onSpaceUsageChanged(refreshVisibleWindows).then((unlisten) => {
      if (disposedSpaceUsageListener) unlisten();
      else unlistenSpaceUsage = unlisten;
    });
    onCleanup(() => {
      disposedSpaceUsageListener = true;
      unlistenSpaceUsage?.();
    });
    const fileColorsListener = onFileColorsChanged(refreshVisibleWindows);
    onCleanup(() => { void fileColorsListener.then(unlisten => unlisten()).catch(() => undefined); });

    // Initial reads: tabs restored Unavailable at startup are already facts
    // before any event, and the restore report is what drives the count
    // summary's settle polling.
    void refreshRecoverySnapshot();
    void pollRestoreSummary();

    void queue.refreshJobs().catch(() => {
      // Engine may be absent in some test fixtures; strip stays idle.
    });
    void queue.refreshQueueSummary().catch(() => {
      // Engine may be absent in some test fixtures; band stays idle.
    });
    void queue.refreshUndo().catch(() => {
      // Engine may be absent in some test fixtures; undo stays in its loading state.
    });
  });

  return (
    <div class="app">
      {/* Outside the fn-bar's `!fnBarHidden()` guard (desktop-shell spec:
          "Overlay entries remain available without the bottom bar") — Find
          and the relocated Settings/Help/Themes menu must stay reachable
          whether or not the shortcut bar is shown. */}
      <Toolbar
        commands={fnBarCommands() ?? []}
        menuItems={toolbarMenuItems(fnBarCommands() ?? [])}
        toolsItems={withManagedBadge(toolbarToolsGroups(fnBarCommands() ?? []), managedReclaimableCount())}
        onNewJunction={pathHost() === "windows" ? () => void activateShellCommand("file.create_link", undefined, "junction") : undefined}
        onActivate={(id) => void activateShellCommand(id)}
        onOpenAppearance={() => {
          setSettingsEntrySection("appearance");
          void activateShellCommand("ui.settings_open");
        }}
        onMenuOpenChange={setSettingsMenuOpen}
        onThemeLateError={setMessage}
        onOpenQuickMenu={(invoker, edge) => openFavoritesQuickMenu(invoker, edge)}
        quickMenuOpen={favoritesQuickMenu() !== undefined}
        favoritesPickerOpen={hotlistOpen()}
        pinnedActions={pinnedToolbar().inline}
        pinnedOverflow={pinnedToolbar().overflow}
        onActivatePinned={(id) => activateCommandOrUserCommand(id)}
        backCommandId="nav.history_back"
        forwardCommandId="nav.history_forward"
        upCommandId="nav.parent"
        locationsCommandId="panel.drive_menu"
        hotlistCommandId="hotlist.go"
        quickViewCommandId="view.quick_toggle"
        findCommandId="find.start"
        onOpenGitChanges={gitSettings()?.enabled ? () => void openGitChanges() : undefined}
        onOpenSvnChanges={svnSettings()?.enabled ? () => void openSvnChanges() : undefined}
      />
      <FavoriteDropMenu snapshot={favoriteDropSnapshot()} controller={favoriteDropMenu} />
      <Show when={favoritesQuickMenu()}>{request => <FavoritesQuickMenu
        onRegistryChange={() => void refetchCommands()}
        capture={request().capture} origin={request().origin} anchor={request().anchor} initialFocus={request().initialFocus}
        onDismiss={() => setFavoritesQuickMenu(undefined)}
        onRelocation={adoptFavoriteRelocation}
        onMore={(context, source) => {
          setHotlistAdd(false); setHotlistManage(false); setHotlistMode(undefined); setHotlistFeedback(undefined);
          setHotlistSource(source === "project" ? "project" : "favorites");
          setHotlistPane(context.source.pane); setHotlistCapture(() => Promise.resolve(context)); setHotlistOpen(true);
        }}
        onOpened={pane => { void Promise.resolve(refetch()).then(() => focusPaneRows(pane)); }}
      />}</Show>
      <Show when={favoriteDropFeedback()}>{text => <div class="favorite-drop-feedback" role="status">{text()}</div>}</Show>
      {/* Native `<dialog>` renders in the top layer regardless of DOM
          position (D8) — mounted here, once, only while `introOpen()`. */}
      <Show when={introOpen()}>
        <IntroOverlay
          onDismissed={() => setIntroOpen(false)}
          exposeClose={(close) => {
            introDismiss = close;
          }}
        />
      </Show>
      {/* `workspace.error` is read first, and separately from `workspace()`:
          the resource accessor throws its stored error when read reactively
          (Solid's Suspense-oriented contract), so calling it inside `Show`'s
          `when` before checking `.error` would route a failed initial query
          straight to the top-level ErrorBoundary — a raw, unstyled crash
          screen with no retry — instead of this actionable state. */}
      <Show
        when={workspace.error}
        fallback={
          <Show when={workspace()} fallback={<div class="pane__body">opening…</div>}>
            {(ws) => (
              <div class="tree-workspace">
                <Show when={folderTreeLayout() !== "per_pane"}>
                  <FolderTreeColumn view="shared" temporary={folderTreeLayout() === "off"} canFocus
                    width={treeWidths.shared} onWidth={width => setTreeWidths("shared", width)}
                    gateway={coreCommands} subscribe={subscribeTree}
                    onMenuOpenChange={treeMenuOpenChange} onTemporaryClosedWithFocus={restoreTreeFocusAfterClose}
                    onAction={handleExecutedCommand} onError={setMessage} />
                </Show>
              <div
                class="panes"
                style={{
                  "grid-template-columns": `minmax(0, calc(${liveSplitPercent()}% - var(--pane-separator-width) / 2)) var(--pane-separator-width) minmax(0, calc(${100 - liveSplitPercent()}% - var(--pane-separator-width) / 2))`,
                }}
              >
                <Pane
                  pane={ws().left}
                  treeColumn={
                    <Show when={folderTreeLayout() === "per_pane"}>
                      <FolderTreeColumn view={{ side: "left" }} side="left" canFocus={ws().active_side === "left"}
                        width={treeWidths.left} onWidth={width => setTreeWidths("left", width)}
                        gateway={coreCommands} subscribe={subscribeTree}
                        onMenuOpenChange={treeMenuOpenChange} onTemporaryClosedWithFocus={restoreTreeFocusAfterClose}
                        onAction={handleExecutedCommand} onError={setMessage} />
                    </Show>
                  }
                  subscribeTree={subscribeTree}
                  onTreeAction={handleExecutedCommand}
                  onTreeError={setMessage}
                  onTreeMenuOpenChange={treeMenuOpenChange}
                  onTreeClosedWithFocus={restoreTreeFocusAfterClose}
                  active={ws().left.side === ws().active_side}
                  revisionOf={(tab) => revisions[tab] ?? 0}
                  gitRevisionOf={(tab) => decorationRevisions[tab] ?? 0}
                  gitDimIgnored={gitSettings()?.enabled === true && gitSettings()?.dim_ignored === true}
                  gitBadgePosition={gitSettings()?.badge_position ?? "right"}
                  onOpenGitChanges={gitSettings()?.enabled ? () => void openGitChanges("left") : undefined}
                  onOpenSvnChanges={svnSettings()?.enabled ? () => void openSvnChanges("left") : undefined}
                  capacityRevision={paneCapacityRevision()}
                  capacityPending={paneCapacityPending()}
                  onDriveMenu={() => void driveMenuFor("left")}
                  onFavorites={() => { setHotlistFeedback(undefined); openShellOverlayFor("hotlist.go", "left"); }}
                  favoritesPickerBinding={pickerBindingHint(fnBarCommands() ?? [])}
                  catalogue={catalogueShell}
                  recovery={recoveryShell}
                  trash={{
                    otherPaneIsFile: paneHasFileRoute("right"),
                    onRunTrashCommand: runTrashCommand,
                    onBack: (tab) => backFromTrashPane("left", tab),
                    onError: setMessage,
                    onFocusPane: focusTrashPane,
                  }}
                  refreshWorkspace={refreshWorkspaceForChrome}
                  showQuickView={paneShowsQuickView(
                    quickViewEnabled(),
                    ws().left.side,
                    ws().active_side,
                  )}
                  quickViewRevision={quickViewRevision()}
                  quickViewGitRevision={quickViewGitRevision()}
                  quickViewReadKey={dockBindingHint("panel.switch")}
                  withQuickViewArchivePassword={archivePasswords.run}
                  onQuickViewControllerReady={(controller) => (quickViewController = controller)}
                  onQuickViewBarClosed={() => focusPaneRows(resolveActiveSide())}
                  onEditSearch={editFindSearch}
                  findSources={findSources()}
                  onFindResultsClosed={findResultsClosed}
                  onActivateTab={(tab) => void activateTab(tab)}
                  onCloseTab={(tab) => void closeTab(tab)}
                  onTabContextMenu={openTabContextMenu}
                  onNewTab={(tab) => void newTab(tab)}
                  onRowClick={(side, index, modifiers) =>
                    routePointerFromMouse(side, index, modifiers)
                  }
                  onRowToggle={(side, index) => routeCheckboxFromMouse(side, index)}
                  onRowActivate={(target) => void activateRowFromMouse(target)}
                  onContextMenu={(intent) => void openContextMenu(intent)}
                  onSystemContextMenu={(intent) => void openSystemContextMenu(intent)}
                  defaultSystemContextMenu={explorerMenuDefault()}
                  rightClickSelects={tcCompat().right_click_selects === true}
                  onBackgroundClick={(side) => void routeBackgroundClickFromMouse(side)}
                  onEscapeClearSelection={(side) => void clearSelectionFromEscape(side)}
                  onBackgroundContextMenu={(intent) => void openFolderContextMenu(intent)}
                  onBackgroundSystemContextMenu={(intent, extended) =>
                    void openFolderSystemContextMenu(intent, extended)
                  }
                  renaming={paneRenameEditorFor(renameDraft())}
                  onRenameText={renameTextChanged}
                  onRenameKey={renameKeyDown}
                  onRenameEditorUnmounted={() => renameScrolled()}
                  onRenameRowResolved={noteRenameRow}
                  registerRenameRowResolver={registerRenameRowResolver}
                  registerDropTargetResolver={registerDropTargetResolver}
                  onCursorRow={noteCursorRow}
                  dragFeedback={dragFeedback()}
                  dropTarget={dropTarget()}
                  incomingFor={incomingFor}
                  onPointerDragDown={pointerDragDown}
                  onColumnWidthsPreview={previewColumnWidths}
                  onColumnWidthsComplete={completeColumnWidths}
                  onDragOver={dragOver}
                  onDragLeave={(pane) => dragDrop.leave(pane)}
                  onDrop={dropOnPane}
                />
                <PaneSplitter
                  value={liveSplitPercent()}
                  onPreview={setLiveSplitPercent}
                  onComplete={completePaneSplit}
                />
                <Pane
                  pane={ws().right}
                  treeColumn={
                    <Show when={folderTreeLayout() === "per_pane"}>
                      <FolderTreeColumn view={{ side: "right" }} side="right" canFocus={ws().active_side === "right"}
                        width={treeWidths.right} onWidth={width => setTreeWidths("right", width)}
                        gateway={coreCommands} subscribe={subscribeTree}
                        onMenuOpenChange={treeMenuOpenChange} onTemporaryClosedWithFocus={restoreTreeFocusAfterClose}
                        onAction={handleExecutedCommand} onError={setMessage} />
                    </Show>
                  }
                  subscribeTree={subscribeTree}
                  onTreeAction={handleExecutedCommand}
                  onTreeError={setMessage}
                  onTreeMenuOpenChange={treeMenuOpenChange}
                  onTreeClosedWithFocus={restoreTreeFocusAfterClose}
                  active={ws().right.side === ws().active_side}
                  revisionOf={(tab) => revisions[tab] ?? 0}
                  gitRevisionOf={(tab) => decorationRevisions[tab] ?? 0}
                  gitDimIgnored={gitSettings()?.enabled === true && gitSettings()?.dim_ignored === true}
                  gitBadgePosition={gitSettings()?.badge_position ?? "right"}
                  onOpenGitChanges={gitSettings()?.enabled ? () => void openGitChanges("right") : undefined}
                  onOpenSvnChanges={svnSettings()?.enabled ? () => void openSvnChanges("right") : undefined}
                  capacityRevision={paneCapacityRevision()}
                  capacityPending={paneCapacityPending()}
                  onDriveMenu={() => void driveMenuFor("right")}
                  onFavorites={() => { setHotlistFeedback(undefined); openShellOverlayFor("hotlist.go", "right"); }}
                  favoritesPickerBinding={pickerBindingHint(fnBarCommands() ?? [])}
                  catalogue={catalogueShell}
                  recovery={recoveryShell}
                  trash={{
                    otherPaneIsFile: paneHasFileRoute("left"),
                    onRunTrashCommand: runTrashCommand,
                    onBack: (tab) => backFromTrashPane("right", tab),
                    onError: setMessage,
                    onFocusPane: focusTrashPane,
                  }}
                  refreshWorkspace={refreshWorkspaceForChrome}
                  showQuickView={paneShowsQuickView(
                    quickViewEnabled(),
                    ws().right.side,
                    ws().active_side,
                  )}
                  quickViewRevision={quickViewRevision()}
                  quickViewGitRevision={quickViewGitRevision()}
                  quickViewReadKey={dockBindingHint("panel.switch")}
                  withQuickViewArchivePassword={archivePasswords.run}
                  onQuickViewControllerReady={(controller) => (quickViewController = controller)}
                  onQuickViewBarClosed={() => focusPaneRows(resolveActiveSide())}
                  onEditSearch={editFindSearch}
                  findSources={findSources()}
                  onFindResultsClosed={findResultsClosed}
                  onActivateTab={(tab) => void activateTab(tab)}
                  onCloseTab={(tab) => void closeTab(tab)}
                  onTabContextMenu={openTabContextMenu}
                  onNewTab={(tab) => void newTab(tab)}
                  onRowClick={(side, index, modifiers) =>
                    routePointerFromMouse(side, index, modifiers)
                  }
                  onRowToggle={(side, index) => routeCheckboxFromMouse(side, index)}
                  onRowActivate={(target) => void activateRowFromMouse(target)}
                  onContextMenu={(intent) => void openContextMenu(intent)}
                  onSystemContextMenu={(intent) => void openSystemContextMenu(intent)}
                  defaultSystemContextMenu={explorerMenuDefault()}
                  rightClickSelects={tcCompat().right_click_selects === true}
                  onBackgroundClick={(side) => void routeBackgroundClickFromMouse(side)}
                  onEscapeClearSelection={(side) => void clearSelectionFromEscape(side)}
                  onBackgroundContextMenu={(intent) => void openFolderContextMenu(intent)}
                  onBackgroundSystemContextMenu={(intent, extended) =>
                    void openFolderSystemContextMenu(intent, extended)
                  }
                  renaming={paneRenameEditorFor(renameDraft())}
                  onRenameText={renameTextChanged}
                  onRenameKey={renameKeyDown}
                  onRenameEditorUnmounted={() => renameScrolled()}
                  onRenameRowResolved={noteRenameRow}
                  registerRenameRowResolver={registerRenameRowResolver}
                  registerDropTargetResolver={registerDropTargetResolver}
                  onCursorRow={noteCursorRow}
                  dragFeedback={dragFeedback()}
                  dropTarget={dropTarget()}
                  incomingFor={incomingFor}
                  onPointerDragDown={pointerDragDown}
                  onColumnWidthsPreview={previewColumnWidths}
                  onColumnWidthsComplete={completeColumnWidths}
                  onDragOver={dragOver}
                  onDragLeave={(pane) => dragDrop.leave(pane)}
                  onDrop={dropOnPane}
                />
              </div>
              </div>
            )}
          </Show>
        }
      >
        {(err) => (
          <div class="pane__body empty-state empty-state--danger" role="alert">
            <WarningIcon />
            <p class="empty-state__title">Workspace failed to load</p>
            <p class="empty-state__hint">
              {err() instanceof Error ? (err() as Error).message : String(err())}
            </p>
            <button
              type="button"
              class="empty-state__action"
              disabled={workspace.loading}
              onClick={() => void refetch()}
            >
              {workspace.loading ? "Retrying…" : "Retry"}
            </button>
          </div>
        )}
      </Show>
      <QueueConflictCard
        job={archiveJobPrompt() ? null : focusedConflictJob()}
        queue={queue}
      />
      <Show when={archivePasswords.prompt() ?? archiveJobPrompt()} keyed>
        {prompt => <ArchivePasswordDialog {...prompt} />}
      </Show>
      {/* One suspended inline rename. Visible, keyboard-reachable controls —
          "Resume rename" and "Discard" — because a parked draft must never be
          either committed or silently dropped. The banner sits above the name
          dialog z-order-wise in the DOM, but the two can never both be up: a
          suspended draft does not block `file.mkdir`/`file.create`. */}
      <Show when={paneRenameStatus(renameDraft())}>
        {(status) => (
          <div class="rename-banner" role="status" data-testid="inline-rename-suspended">
            <p class="rename-banner__text">{status().text}</p>
            <div class="rename-banner__actions">
              <button
                type="button"
                class="rename-banner__btn rename-banner__btn--primary"
                onClick={() => void resumeInlineRename()}
              >
                Resume rename
              </button>
              <button
                type="button"
                class="rename-banner__btn"
                data-testid="inline-rename-discard"
                onClick={() => discardInlineRename()}
              >
                Discard
              </button>
            </div>
          </div>
        )}
      </Show>
      <Show when={coreCommands.transfers.state()?.owner} keyed>
        {(owner) => {
          void owner;
          const side = resolveActiveSide();
          return <TransferRequestDialog requests={coreCommands.transfers} restoreFocus={() => focusPaneRows(side)} />;
        }}
      </Show>
      <Show when={archiveTests.current()} keyed>
        {(report) => <ArchiveTestResultDialog report={report} onClose={archiveTests.dismiss} />}
      </Show>
      <Show when={namePromptId()}>
        {(id) => (
          <Switch
            fallback={
              <NamePrompt
                commandId={id()}
                destination={promptFolder()}
                initialOpenInEditor={id() === "file.create" ? createOpenInEditorDefault() : undefined}
                validate={id() === "file.mkdir" ? newFolderPathProblem : undefined}
                onConfirm={(name, openInEditor) => {
                  void submitNamedCommand(id(), name, openInEditor);
                }}
                onCancel={() => {
                  folderNamePrompt = null;
                  setNamePromptId(null);
                }}
              />
            }
          >
            <Match when={argumentPromptKind(id()) === "link"}>
              <LinkPrompt
                initialKind={initialLinkKind}
                load={async () => {
                  const result = await query("LinkOptions");
                  if (!("LinkOptions" in result)) throw new Error("Unable to check link options.");
                  return result.LinkOptions;
                }}
                submit={async args => {
                  await execute("file.create_link", args);
                  setNamePromptId(null);
                  handleExecutedCommand("file.create_link");
                }}
                cancel={() => setNamePromptId(null)}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "pack"}>
              <PackPrompt
                initialName={archiveDefaults()!.name}
                destination={archiveDefaults()!.destination}
                source={archiveDefaults()!.source}
                destinationNames={archiveDefaults()!.destinationNames}
                onConfirm={submitPackCommand}
                onCancel={cancelPackPrompt}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "unpack"}>
              <UnpackDialog
                initialDestination={archiveDefaults()!.destination}
                source={archiveDefaults()!.source}
                onConfirm={(args) => void submitStructuredCommand(UNPACK_COMMAND, args)}
                onCancel={() => setNamePromptId(null)}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "pattern"}>
              <PatternPrompt
                commandId={id()}
                onConfirm={(pattern) => void submitNamedCommand(id(), pattern)}
                onCancel={() => setNamePromptId(null)}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "attributes"}>
              <ChangeAttributesDialog
                targetSummary={attributesPromptDefaults().targetSummary}
                capabilities={attributesPromptDefaults().capabilities}
                onConfirm={(args) => void submitStructuredCommand(id(), args)}
                onCancel={() => setNamePromptId(null)}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "split"}>
              <SplitFileDialog
                sourceName={splitPromptDefaults().sourceName}
                initialDestinationDir={splitPromptDefaults().destinationDir}
                onConfirm={(args) => void submitStructuredCommand(id(), args)}
                onCancel={() => setNamePromptId(null)}
              />
            </Match>
            <Match when={argumentPromptKind(id()) === "combine"}>
              <CombineFilesDialog
                inputSummary={combinePromptDefaults().inputSummary}
                initialDestination={combinePromptDefaults().destination}
                onConfirm={(args) => void submitStructuredCommand(id(), args)}
                onCancel={() => setNamePromptId(null)}
              />
            </Match>
          </Switch>
        )}
      </Show>
      <Show when={confirmDelete()}>
        {(request) => (
          <ConfirmDeletePrompt
            request={request()}
            onAccept={() => void confirmDeleteGate.accept()}
            onAcceptPermanent={() => void confirmDeleteGate.acceptPermanent()}
            onDismiss={() => confirmDeleteGate.dismiss()}
          />
        )}
      </Show>
      <Show when={paletteOpen()}>
        <PaletteOverlay
          initialQuery={paletteQuery()}
          userCommands={userCommandsSnapshot()?.commands ?? []}
          disabledReason={(command) => {
            const quick = vcsQuickActionsSettings();
            if ((command.id === "git.file_history" || command.id === "git.quick_view_diff") && !gitSettings()?.enabled) {
              return "Git integration is turned off in Settings → Version control.";
            }
            if (command.id.startsWith("vcs.git.")) {
              if (quick && !quick.enabled) {
                return "Quick VCS actions are turned off in Settings → Version control.";
              }
              if (quick && !quick.git_client_installed) {
                return quick.git_unavailable_reason ?? "Install TortoiseGit to use Git quick actions.";
              }
            }
            if (command.id.startsWith("vcs.svn.")) {
              if (quick && !quick.enabled) {
                return "Quick VCS actions are turned off in Settings → Version control.";
              }
              if (quick && !quick.svn_client_installed) {
                return quick.svn_unavailable_reason ?? "Install TortoiseSVN to use SVN quick actions.";
              }
            }
            return undefined;
          }}
          onConfirm={(id) => {
            setPaletteOpen(false);
            activateCommandOrUserCommand(id);
          }}
          onCancel={() => setPaletteOpen(false)}
        />
      </Show>
      <Show when={helpOpen()}>
        <HelpOverlay
          initialFilters={helpFilters()}
          focusCommandId={helpFocusCommandId()}
          onDismissed={() => closeHelpOverlay()}
          onCustomize={(commandId, filters) => {
            setHelpFocusCommandId(null);
            helpKeymapHandoff.customize(filters, commandId);
          }}
        />
      </Show>
      <Show when={droppedFavoriteState() !== null}>
        <DroppedFavoriteOverlay controller={droppedFavoriteOffer} state={droppedFavoriteState()} onRegistryChange={() => void refetchCommands()} />
      </Show>
      <Show when={hotlistOpen()}>
        <HotlistOverlay
          onRegistryChange={() => void refetchCommands()}
          keymapRevision={fnBarCommands()}
          pane={hotlistPane()}
          capture={hotlistCapture()}
          initialRelocation={hotlistRelocation()}
          onRelocationOpen={result => {
            void finishFavoriteChordOpen(result, { refresh: refetch, focus: focusPaneRows,
              overlayOwnsFocus: () => shouldSuppressChords(overlayChordState()) }).catch(error => setMessage(String(error)));
          }}
          initialManage={hotlistManage()}
          initialFeedback={hotlistFeedback()}
          initialAdd={hotlistAdd()}
          initialMode={hotlistMode()}
          initialSource={hotlistSource()}
          onOpenQueue={job => queue.openPanel(job)}
          onLocations={(pane) => void driveMenuFor(pane).catch(error => setMessage(String(error)))}
          onSuggestionSettings={() => {
            setSettingsEntrySection("general");
            setSettingsOpen(true);
          }}
          onConfirm={(transferPane) => {
            setHotlistOpen(false);
            setHotlistFeedback(undefined);
            setMessage(null);
            if (transferPane) {
              void refreshWorkspaceForChrome().then(async workspace => {
                await execute("tab.activate", { tab: workspace[transferPane].active_tab });
                await refetch();
                focusPaneRows(transferPane);
              }).catch(error => setMessage(String(error)));
            } else void Promise.resolve(refetch()).then(() => focusPaneRows(resolveActiveSide()));
          }}
          onCancel={() => { setHotlistOpen(false); setHotlistFeedback(undefined); }}
        />
      </Show>
      <Show when={historyOpen()}>
        <HistoryOverlay
          pane={workspace()?.active_side}
          onConfirm={() => {
            setHistoryOpen(false);
            setMessage(null);
            void refetch();
          }}
          onCancel={() => setHistoryOpen(false)}
        />
      </Show>
      <Show when={locationsOpen()}>
        <LocationsOverlay
          pane={locationsPane()}
          locationsRevision={locationsRevision()}
          onConfirm={(commandId) => {
            const pane = locationsPane();
            setLocationsOpen(false);
            const focusRoute = commandId === "trash.open" || commandId === "locations.browse_network";
            // Solid coalesces same-tick refetches. Await the one refresh that mounts the new pane.
            handleExecutedCommand(commandId, pane, { refresh: !focusRoute });
            if (focusRoute) {
              void refreshWorkspaceForChrome()
                .then(async fresh => {
                  await focusTrashPane(pane, fresh[pane].active_tab);
                  focusPaneRows(pane);
                })
                .catch(reason => setMessage(String(reason)));
            }
          }}
          onNetworkLocation={(draft) => {
            setLocationsOpen(false);
            setNetworkLocationDraft(draft);
          }}
          onManageSaved={(nickname) => {
            setLocationsOpen(false);
            openSavedLocations(locationsPane(), nickname);
          }}
          onChooseMount={(row, candidates) => {
            const pane = locationsPane();
            setLocationsOpen(false);
            setMountChoice({
              title: row.label,
              address: row.detail,
              candidates,
              pane,
              // The menu is gone by then; focus returns to the button that
              // opened it, in the pane that invoked it.
              focusSelector: `[data-testid="${paneDriveMenuTestId(pane)}"]`,
            });
          }}
          onCancel={() => setLocationsOpen(false)}
        />
      </Show>
      <Show when={networkLocationDraft()}>
        {(draft) => (
          <AddNetworkLocationOverlay
            initialDraft={draft()}
            pane={locationsPane()}
            onPlaces={() => { setNetworkLocationDraft(null); void driveMenuFor(locationsPane()); }}
            onBrowseServer={async host => {
              const pane = locationsPane();
              await coreCommands.dispatch({ NavigateRoute: { pane, route: { kind: "server", host, filter: "", cursor: null } } });
              await refreshWorkspaceForChrome();
            }}
            writeClipboard={networkingAutorunActive()
              ? async (text) => {
                setNetworkingClipboard(text);
              }
              : undefined}
            onMutation={(id) => {
              setLocationsRevision(revision => revision + 1);
              if (id.startsWith("connections.")) {
                setShortcutOffers(previous => ({ ...previous, [locationsPane()]: undefined }));
              }
              handleExecutedCommand(id, undefined, { refresh: false });
            }}
            onOpened={draft => networkOpened(locationsPane(), draft)}
            onClose={() => setNetworkLocationDraft(null)}
          />
        )}
      </Show>
      <Show when={gitChangesOpen()}>
        <GitChangesOverlay
          onClose={() => setGitChangesOpen(false)}
          onJump={() => void refetch()}
          onDiff={() => setComparisonOpen({ kind: "diff" })}
        />
      </Show>
      <Show when={gitHistoryOpen()}>
        <GitHistoryOverlay
          onClose={() => setGitHistoryOpen(false)}
          onViewer={() => setViewerOpen(true)}
          onDiff={() => setComparisonOpen({ kind: "diff" })}
        />
      </Show>
      <Show when={gitRevisionOpen()}>
        <GitRevisionOverlay
          onClose={() => setGitRevisionOpen(false)}
          onOpened={() => void refetch()}
        />
      </Show>
      <Show when={gitWorktreeOpen()}>
        <GitWorktreeOverlay
          onClose={() => setGitWorktreeOpen(false)}
          onOpened={(notice) => {
            if (notice) setMessage(notice);
            void refetch();
          }}
        />
      </Show>
      <Show when={pendingGitStageConfirm()} keyed>
        {(prompt) => (
          <GitStageConfirmDialog
            prompt={prompt}
            onConfirm={() => void resolveShellGitStageConfirm(true)}
            onCancel={() => void resolveShellGitStageConfirm(false)}
          />
        )}
      </Show>
      <Show when={svnChangesOpen()}>
        <SvnChangesOverlay
          onClose={() => setSvnChangesOpen(false)}
          onJump={() => void refetch()}
        />
      </Show>
      <Show when={managedFoldersOpen()}>
        <ManagedFoldersOverlay
          initialSection={managedInitialSection()}
          activeFolderPath={(() => {
            const ws = workspace();
            if (!ws) return undefined;
            return activePanePath(ws, ws.active_side === "right" ? "right" : "left") ?? undefined;
          })()}
          inactiveFolderPath={(() => {
            const ws = workspace();
            if (!ws) return undefined;
            return activePanePath(ws, ws.active_side === "right" ? "left" : "right") ?? undefined;
          })()}
          onReclaimableCount={setManagedReclaimableCount}
          onClose={() => setManagedFoldersOpen(false)}
          onOpenFolder={() => {
            setManagedFoldersOpen(false);
            void Promise.resolve(refetch()).then(() => focusPaneRows(resolveActiveSide()));
          }}
          onOperations={(job) => {
            setManagedFoldersOpen(false);
            queue.openPanel(job);
          }}
        />
      </Show>
      <Show when={settingsOpen()}>
        <SettingsOverlay
          onOpenManagedScan={() => {
            setSettingsOpen(false);
            setManagedInitialSection("scan");
            setManagedFoldersOpen(true);
          }}
          activeSide={workspace()?.active_side}
          activeFolderPath={(() => {
            const ws = workspace();
            if (!ws) return undefined;
            return activePanePath(ws, ws.active_side === "right" ? "right" : "left") ?? undefined;
          })()}
          folderTree={folderTreeLayout()}
          onFolderTreeSaved={setFolderTreeLayout}
          onContextMenuModeSaved={setContextMenuMode}
          onMouseBackButtonSaved={setMouseBackButton}
          onClipboardSaved={setClipboardSettings}
          updates={updates}
          gitSettings={gitSettings()}
          onGitSettingChange={async (enabled) => {
            await coreCommands.dispatch({ SetGitEnabled: { enabled } });
            await refetchGitSettings();
            const ws = workspace();
            if (ws) {
              setStale(ws.left.active_tab, (n) => n + 1);
              setStale(ws.right.active_tab, (n) => n + 1);
            }
          }}
          onGitDimIgnoredSettingChange={async (enabled) => {
            await coreCommands.dispatch({ SetGitDimIgnored: { enabled } });
            await refetchGitSettings();
          }}
          onVcsBadgePositionChange={async (position) => {
            await coreCommands.dispatch({ SetVcsBadgePosition: { position } });
            await refetchGitSettings();
          }}
          svnSettings={svnSettings()}
          onSvnSettingChange={async (enabled) => {
            await coreCommands.dispatch({ SetSvnEnabled: { enabled } });
            await refetchSvnSettings();
            const ws = workspace();
            if (ws) {
              setStale(ws.left.active_tab, (n) => n + 1);
              setStale(ws.right.active_tab, (n) => n + 1);
            }
          }}
          vcsQuickActionsSettings={vcsQuickActionsSettings()}
          onVcsQuickActionsChange={async (enabled) => {
            await coreCommands.dispatch({ SetVcsQuickActionsEnabled: { enabled } });
            await refetchVcsQuickActionsSettings();
            await refetch();
          }}
          userCommands={userCommandsSnapshot() ?? { commands: [], path: null, load_error: null }}
          pinnedCommands={pinnedCommands()}
          onSaveUserCommands={async (commands: UserCommandDefinition[]) => {
            await coreCommands.dispatch({ SaveUserCommands: { commands } });
            await refetchUserCommands();
          }}
          onSetPinnedCommands={async (nextPins: string[]) => {
            await coreCommands.dispatch({ SetPinnedCommands: { pinned_commands: nextPins } });
            setPinnedCommands(nextPins);
            await refetchUserCommands();
          }}
          onHistorySettingsSaved={() => void queue.syncAfterHistoryCleared().catch(() => {})}
          onUndoSettingsSaved={() => void queue.refreshUndo().catch(() => {})}
          initialSection={settingsEntrySection()}
          initialSettingId={settingsTargetId()}
          keymapTargetCommandId={keymapTargetCommandId()}
          onBackToHelp={
            helpHandoffOpen() ? () => void helpKeymapHandoff.back() : undefined
          }
          onCommandRegistryChange={() => void refetchCommands()}
          onDismissed={() => {
            const contextual = helpKeymapHandoff.active();
            setSettingsOpen(false);
            setSettingsEntrySection(undefined);
            setSettingsTargetId(undefined);
            setKeymapTargetCommandId(null);
            // The General section may have toggled fn_bar_hidden — reflect it
            // live, once a change made just before closing has been saved.
            void settingsWritesSettled().then(() => {
              void refreshShellSettings();
              void loadAndApplyTheme();
            });
            // Done ends a contextual visit: the workspace, not Help, is what
            // the user asked to get back to.
            if (contextual) helpKeymapHandoff.done();
          }}
        />
      </Show>
      <Show keyed when={comparisonOpen()}>{(comparison) =>
        <ComparisonOverlay kind={comparison.kind} startArgs={comparison.args} onClose={() => {
          setComparisonOpen(undefined);
          focusPaneRows(resolveActiveSide());
        }} />
      }</Show>
      <Show when={viewerOpen()}>
        <ViewerOverlay onClose={() => closeViewerOverlay()} />
      </Show>
      <Show when={findOpen()}>
        <FindOverlay
          activePanePath={(() => {
            if (workspace.error != null) return undefined;
            const ws = workspace();
            if (!ws) return undefined;
            return activePanePath(ws, resolveActiveSide()) ?? undefined;
          })()}
          activeTab={activeTabId() ?? undefined}
          panes={(() => {
            // Each pane's folder, for the custom folder list's "Add this pane"
            // / "Add other pane" (and the remote identity its route carries).
            if (workspace.error != null) return undefined;
            const ws = workspace();
            if (!ws) return undefined;
            const side = resolveActiveSide();
            return {
              active: findPaneFolder(ws, side),
              other: findPaneFolder(ws, side === "left" ? "right" : "left"),
            };
          })()}
          controller={findController}
          resumeOnMount
          onViewerOpened={() => setViewerOpen(true)}
          onClose={(refreshPanes, returnFocus) => closeFindOverlay(refreshPanes, returnFocus)}
          // Core dropped every pane's fed results with the search.
          onDiscarded={() => void refetch()}
          // A Jump / Show in pane that landed after the dialog was hidden.
          onPanesChanged={() => void refetch()}
        />
      </Show>
      <Show when={multiRenameOpen()}>
        <MultiRenameOverlay
          resumeOnMount
          undo={queue.undo}
          refreshUndo={queue.refreshUndo}
          onClose={() => closeMultiRenameOverlay()}
        />
      </Show>
      <Show when={fileToolPurpose()}>
        {(purpose) => (
          <FileToolsOverlay
            purpose={purpose()}
            reason={fileToolReason()}
            source={() => renderedFileSource(resolveActiveSide())}
            folder={() => fileToolFolder()}
            onCaptureQueued={() => {
              const finish = fileToolCaptureQueued;
              fileToolCaptureQueued = undefined;
              finish?.();
            }}
            onClose={() => closeFileToolOverlay()}
          />
        )}
      </Show>
      <Show when={mountChoice()}>
        {(request) => (
          <MountChoiceOverlay
            title={request().title}
            address={request().address}
            candidates={request().candidates}
            pane={request().pane}
            returnFocus={() =>
              document.querySelector<HTMLElement>(request().focusSelector)?.focus()}
            onOpened={() => handleExecutedCommand("locations.open")}
            onClose={() => setMountChoice(null)}
          />
        )}
      </Show>
      <Show when={connectionsOpen()}>
        <ConnectionsOverlay
          pane={managerTarget()?.pane ?? resolveLocationsPane()}
          initialNickname={managerTarget()?.nickname}
          onPlaces={() => {
            const pane = managerTarget()?.pane ?? resolveLocationsPane();
            closeConnectionsOverlay();
            void driveMenuFor(pane);
          }}
          onOpenLocation={async (entry) => {
            const pane = managerTarget()?.pane ?? resolveLocationsPane();
            if (entry.connected) {
              try {
                await coreCommands.execute("locations.open", { id: entry.location_id, pane });
              } catch (reason) {
                const candidates = ambiguousMountCandidates(reason);
                if (!candidates) throw reason;
                closeConnectionsOverlay();
                setMountChoice({ title: entry.nickname, address: entry.host, candidates, pane,
                  focusSelector: '[data-testid="' + paneDriveMenuTestId(pane) + '"]' });
                return;
              }
            } else {
              closeConnectionsOverlay();
              setLocationsPane(pane);
              setNetworkLocationDraft({ ...editLocationDraft(entry), intent: "connect", connectImmediately: true });
              return;
            }
            closeConnectionsOverlay();
            handleExecutedCommand("locations.open", pane);
          }}
          resumeOnMount
          onMutation={(id) => {
            setLocationsRevision(revision => revision + 1);
            handleExecutedCommand(id, undefined, { refresh: false });
          }}
          // Add/Edit route into the one shared editor instead of a second
          // address form (task 5.6); the manager closes so the two modal steps
          // never stack.
          onAddLocation={() => {
            const pane = managerTarget()?.pane;
            closeConnectionsOverlay();
            // The invoking pane is the active side the manager was opened
            // from; without this the editor reads a stale/default pane and the
            // attempt targets a read-only half (RI-3).
            setLocationsPane(pane ?? resolveLocationsPane());
            setNetworkLocationDraft(addLocationDraft());
          }}
          onEditLocation={(entry) => {
            const pane = managerTarget()?.pane;
            closeConnectionsOverlay();
            setLocationsPane(pane ?? resolveLocationsPane());
            setNetworkLocationDraft(editLocationDraft(entry));
          }}
          // A refused Disconnect points at the existing queue. Nothing is
          // force-unmounted and no job is cancelled.
          onOpenQueue={(jobId) => {
            closeConnectionsOverlay();
            queue.openPanel(jobId);
          }}
          onViewOperation={(jobId) => {
            closeConnectionsOverlay();
            queue.openPanel(jobId);
            void queue.openDetails(jobId);
          }}
          onClose={() => closeConnectionsOverlay()}
        />
      </Show>
      <Show when={cancelJob()} keyed>
        {id => {
          const job = () => queue.jobs().find(candidate => candidate.id === id);
          return <CancelOperation
            title={job() ? operationTitle(job()!, queue.transferDetail(id)()) : `Operation ${id}`}
            onAnswer={confirmed => {
              setCancelJob(undefined);
              const target = job();
              if (confirmed && target && ["Running", "Queued", "Paused", "AwaitingDecision"].includes(target.state)) {
                void queue.runJobAction(target, "cancel").catch(() => { /* Shown beside the job. */ });
              }
            }}
          />;
        }}
      </Show>
      <JobPanel
        onQueueCommand={async command => {
          await dispatch(command);
          await Promise.all([queue.refreshJobs(), queue.refreshQueueSummary(),
            queue.refreshQueueWindow("Active", 0, Math.max(ACTIVE_PAGE_SIZE, queue.queueWindow("Active")()?.jobs.length ?? 0))]);
        }}
        open={queue.panelOpen()}
        jobs={queue.jobs()}
        queueSummary={queue.queueSummary()}
        activeWindow={queue.queueWindow("Active")()}
        historyWindow={queue.queueWindow("History")()}
        historyFilter={queue.historyFilter()}
        historyWindowFilter={queue.historyWindowFilter()}
        historyCounts={queue.historyCounts()}
        onHistoryFilterChange={(next) => {
          void queue.setHistoryFilter(next).catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onNeedJobErrors={(jobId) => {
          void queue.refreshJobErrors(jobId).catch(() => {
            // Best-effort: the failure peek stays empty until a later refresh.
          });
        }}
        onRetryFailed={(jobId) => {
          void queue.retryFailed(jobId).then((outcome) => {
            const text = outcome ? retryOutcomeMessage(outcome) : null;
            if (text) setMessage(text);
          }).catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onRevealJobPath={(jobId, which) => {
          void queue.revealJobPath(jobId, which).then((shown) => {
            // Core navigated a pane; show its new listing.
            void refetch();
            const text = revealMessage(shown);
            if (text) setMessage(text);
          }).catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        lookupJob={(id) => queue.job(id)()}
        onNeedJob={(id) => {
          void queue.refreshJob(id).catch(() => {
            // Best-effort: the "Retry of …" line names no original until this lands.
          });
        }}
        remainingParked={queue.remainingParked()}
        errorsFor={(id) => queue.jobErrors(id)()}
        observation={(jobId) => queue.transferDetail(jobId)()}
        onNeedTransferDetail={(jobId) => {
          void queue.refreshTransferDetail(jobId).catch(() => {
            // Best-effort: the drawer degrades honestly when this has not landed.
          });
        }}
        pendingActions={queue.pendingActions()}
        focusJobId={queue.panelFocusJobId()}
        onAction={(job, action) => {
          requestJobAction(job, action);
        }}
        onLoadWindow={(view, offset, len) => {
          void queue.refreshQueueWindow(view, offset, len).catch(() => {
            // Best-effort: the drawer degrades honestly (its current loaded
            // page stays as-is) when a page fetch fails, same as a slow
            // first query elsewhere in this store.
          });
        }}
        onOpenDetails={(jobId) => {
          void queue.openDetails(jobId);
        }}
        onClose={() => queue.closePanel()}
        onClearHistory={() => {
          void queue.clearHistory().catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onDismissHistoryJob={(jobId) => {
          void queue.dismissHistoryJob(jobId).catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        undo={queue.undo()}
        onUndo={() => {
          void queue.runUndo().catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onRedo={() => {
          void queue.runRedo().catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
      />
      <Show when={queue.detailsJobId()}>
        {(detailsId) => {
          const detailsJob = () =>
            queue.jobs().find((candidate) => candidate.id === detailsId()) ??
            queue.job(detailsId())() ??
            null;
          return (
            <Show when={detailsJob()}>
              {(job) => (
                <TransferDetails
                  onReveal={async (id, which) => {
                    const shown = await queue.revealJobPath(id, which);
                    void refetch();
                    const text = revealMessage(shown);
                    if (text) setMessage(text);
                  }}
                  onRetry={async id => {
                    const outcome = await queue.retryFailed(id);
                    const reason = outcome && retryOutcomeMessage(outcome);
                    if (reason) throw new Error(reason);
                  }}
                  job={job()}
                  observation={queue.transferDetail(job().id)()}
                  pending={queue.pendingActions()[job().id]}
                  fileOutcomes={queue.fileOutcomeWindow(job().id)()}
                  fileOutcomesOffset={queue.fileOutcomeOffset(job().id)()}
                  jobErrors={queue.jobErrors(job().id)()}
                  onClose={() => queue.closeDetails()}
                  onAction={(target, action) => {
                    requestJobAction(target, action);
                  }}
                  onSetSpeedLimit={async (id, limit) => {
                    await dispatch({ SetJobSpeedLimit: { job: id, limit } });
                    await queue.refreshTransferDetail(id);
                  }}
                  onElevate={queue.requestElevation}
                  onResolveFailure={(decision, observed) => queue.resolveFailure(observed.id, decision, observed.generation)}
                  onResolveReadOnly={(decision, all, observed) => queue.resolveReadOnly(observed.id, decision, all, observed.generation)}
                  onCancelReadOnly={(observed) => queue.cancelJob(observed.id)}
                  onLoadFileOutcomes={(id, offset, len) => {
                    void queue.refreshFileOutcomeWindow(id, offset, len).catch(() => {
                      // Best-effort: the dialog keeps the last honest page.
                    });
                  }}
                  onNeedJobErrors={(id, offset) => {
                    void queue.refreshJobErrors(id, offset).catch(() => {
                      // Best-effort: Issues stays empty until a later retry.
                    });
                  }}
                  onAcknowledgeIssues={(id, version) => {
                    void queue.acknowledgeIssues(id, version).catch(() => {
                      // Acknowledgement is session-scoped; a refusal is not a UI crash.
                    });
                  }}
                  stopRetryFor={(ref) => jobStopRetryRun(ref)}
                />
              )}
            </Show>
          );
        }}
      </Show>
      <ActivityRow
        queueSummary={queue.queueSummary()}
        jobs={queue.jobs()}
        observation={(jobId) => queue.transferDetail(jobId)()}
        onNeedTransferDetail={(jobId) => {
          void queue.refreshTransferDetail(jobId).catch(() => {
            // Best-effort: the band degrades honestly (no current file/speed/
            // ETA) when this has not landed yet, same as a slow first query.
          });
        }}
        pendingActions={queue.pendingActions()}
        panelOpen={queue.panelOpen()}
        undo={queue.undo()}
        onTogglePanel={() => {
          if (queue.panelOpen()) queue.closePanel();
          else queue.openPanel();
        }}
        onUndo={() => {
          void queue.runUndo().catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onRedo={() => {
          void queue.runRedo().catch((err) => {
            setMessage(err instanceof Error ? err.message : String(err));
          });
        }}
        onJobAction={(jobId, action) => {
          // The strip addresses a job by opaque id; the dispatch route is the
          // job panel's, not a second one into the queue store.
          const job = queue.jobs().find((candidate) => candidate.id === jobId);
          if (job) requestJobAction(job, action);
        }}
        onOpenDetails={(jobId) => {
          void queue.openDetails(jobId);
        }}
      />
      <Show when={dropQuestion()} keyed>
        {(question) => <DropConfirmDialog question={question} />}
      </Show>
      <Show when={pendingUserCommandConfirm()} keyed>
        {(pending) => (
          <UserCommandConfirmDialog
            pending={pending}
            onConfirm={(current: PendingUserCommandConfirm) => {
              setPendingUserCommandConfirm(null);
              void runUserCommand(current.plan.id, {
                scope: current.scope,
                confirmed: true,
              });
            }}
            onCancel={() => setPendingUserCommandConfirm(null)}
          />
        )}
      </Show>
      <CommandDock dock={dock} runs={dockRuns} bindings={dockBindings()} focusHint={dockBindingHint("cmdline.focus")}
        historyHint={dockBindingHint("cmdline.history_open")} openHistory={() => void activateDockEntry("cmdline.history_open")} />
      {/* UX-20: the status line is part of the activity area, not a band of
          its own. It sits directly under the activity row and collapses
          entirely while it has nothing to say (`.statusbar` in base.css), so
          there is no permanent strip holding only the app's name. */}
      <footer class="statusbar">
        <Show when={columnWidthsError()}>
          {(text) => (
            <span class="statusbar__error" data-column-widths-status="error">
              Column widths: {text()}
            </span>
          )}
        </Show>
        <Show when={paneSplitError()}>
          {(text) => (
            <span class="statusbar__error" data-pane-split-status="error">
              Pane layout: {text()}
            </span>
          )}
        </Show>
        <Show when={!writesAvailable() && !queueError()}>
          <span class="statusbar__error" data-queue-status="unavailable">
            File operations unavailable — no operation engine attached
          </span>
        </Show>
        <Show when={queueError()}>
          {(text) => (
            <span class="statusbar__error" data-queue-status="error">
              Queue: {text()}
            </span>
          )}
        </Show>
        {/* Same treatment the queue reason already got, for the other stores:
            a malformed settings, keymap, or hotlist file is explained
            here at startup rather than only inside a settings
            screen the user had no reason to open. Nothing renders when every
            store loaded cleanly, and the text is the shell's own reason —
            naming the file and the problem — never a composed one. */}
        <For each={configProblems()}>
          {(problem) => (
            <span class="statusbar__error" data-config-status={problem.id}>
              {problem.label}: {problem.reason}
            </span>
          )}
        </For>
        <Show when={reconnectNotice().reason}>
          {(reason) => (
            <ReconnectNotice
              reason={reason()}
              onOpenConnections={() => setConnectionsOpen(true)}
              onDismiss={() => setReconnectNotice(dismissReconnectNotice)}
            />
          )}
        </Show>
        <Show when={managedStartupNotice().message}>
          {(message) => (
            <ManagedStartupNotice
              message={message()}
              hasWarning={managedStartupNotice().hasWarning}
              onOpenManaged={() => {
                setManagedStartupNotice(dismissManagedStartupNotice);
                setManagedFoldersOpen(true);
              }}
              onDismiss={() => setManagedStartupNotice(dismissManagedStartupNotice)}
            />
          )}
        </Show>
        <UpdateNotice updates={updates} />
        <EditSessionsChrome onInvalidated={recordEvent} />
        {/* A hidden Find dialog's search: where it stands, Reopen, Stop. */}
        <Show when={!findOpen()}>
          <FindBackgroundStatus controller={findController} onReopen={() => setFindOpen(true)} />
        </Show>
        <Show when={diagnosticsError()}>
          {(text) => (
            <span class="statusbar__error" data-config-status="unavailable">
              Config diagnostics unavailable: {text()}
            </span>
          )}
        </Show>
        <Show when={pending().length > 0}>
          {/* A prefix chord is waiting for its second key — shown, because a
              silently-armed keymap looks like a frozen window. */}
          <span class="statusbar__pending">{pending().join(", ")}, …</span>
        </Show>
        <Show when={message()}>{(text) => <span class="statusbar__error">{displayPathText(text())}</span>}</Show>
        <PlaceFeedback onUndone={() => void Promise.resolve(refetch()).then(() => focusPaneRows(resolveActiveSide()))} />
        <FavoriteChordFeedback failure={favoriteChordFailure()} progress={favoriteChordProgress()}
          onRegistryChange={() => void refetchCommands()} onRepaired={id => {
            if (favoriteChordFailure()?.args.id === id) { setFavoriteChordFailure(undefined); setMessage(null); }
          }} />
      </footer>
      <Show when={!fnBarHidden()}>
        <FunctionKeyBar
          commands={fnBarCommands() ?? []}
          routeKind={activeRouteKind() ?? undefined}
          unavailableIds={
            activeRouteKind() === "trash"
              ? TRASH_UNAVAILABLE_COMMAND_IDS
              : activeCatalogueRouteKind() == null
                ? undefined
                : CATALOGUE_UNAVAILABLE_COMMAND_IDS
          }
          unavailableReason={(() => {
            const kind = activeCatalogueRouteKind();
            return kind == null ? undefined : catalogueRouteUnavailableReason(kind);
          })()}
          onActivate={(id) => void activateShellCommand(id)}
        />
      </Show>
      <Show when={shellMenuLoading()}>
        {(at) => (
          <div
            class="shell-menu-loading"
            role="status"
            style={{
              left: `min(${at().clientX}px, calc(100vw - 18rem))`,
              top: `min(${at().clientY}px, calc(100vh - 3rem))`,
            }}
          >
            <span class="action-spinner" aria-hidden="true" />
            Opening Explorer menu…
            <span class="shell-menu-loading__hint">Esc to cancel</span>
          </div>
        )}
      </Show>
      {/* Each popup owns its captured intent through close-to-dispatch. A live
          non-keyed Show accessor becomes invalid while closing the menu. */}
      <Show when={contextMenuIntent()} keyed>
        {(intent) => {
          const scope = intent.scope;
          return (
          <ContextMenu
            anchor={intent.anchor}
            origin={intent.origin}
            scope={scope}
            scopeCaption={
              scope == null ? undefined : formatContextMenuScope(scope)
            }
            entries={
              // Availability-gated entries (`select.restore_previous`, Windows
              // `file.system_menu`, and VCS quick actions) are included only when live state allows them.
              (() => {
                if (intent.scope?.parent_only === true) {
                  return projectContextMenu(fnBarCommands() ?? [], { parentOnly: true });
                }
                const restore = restorePreviousAvailable(intent.side, intent.tab);
                const system = systemMenuAvailable();
                const vcs = vcsQuickActionsAvailableFor(workspace(), intent.side, intent.tab);
                const userCmds = userCommandsSnapshot()?.commands ?? [];
                if (!restore && !system && !vcs.git && !vcs.svn && userCmds.length === 0) {
                  return projectContextMenu(fnBarCommands() ?? []);
                }
                const singleFileTarget =
                  intent.isFile === true && (intent.scope == null || intent.scope.count === 1);
                return projectContextMenu(fnBarCommands() ?? [], {
                  restorePreviousAvailable: restore,
                  systemMenuAvailable: system,
                  gitQuickActionsAvailable: vcs.git,
                  svnQuickActionsAvailable: vcs.svn,
                  singleFileTarget,
                  userCommands: userCmds,
                });
              })()
            }
            onActivate={(id) => {
              void activateOpenContextMenu(id).catch((err) => {
                setMessage(err instanceof Error ? err.message : String(err));
              });
            }}
            onDismiss={() => {
              setContextMenuIntent(null);
              contextMenuDismissal.dismissed(intent);
            }}
          />
          );
        }}
      </Show>
      <Show when={tabMenuIntent()} keyed>
        {(intent) => (
          <ContextMenu
            anchor={intent.anchor}
            origin={intent.origin}
            entries={tabContextMenuEntries(
              intent.tab,
              { tabCount: intent.tabCount, active: intent.active },
              fnBarCommands() ?? [],
            )}
            onActivate={(id) => {
              setTabMenuIntent(null);
              void runTabMenuCommand(id, intent.tab.tab);
            }}
            onDismiss={() => setTabMenuIntent(null)}
          />
        )}
      </Show>
      <Show when={folderMenuIntent()} keyed>
        {(intent) => (
          <ContextMenu
            anchor={intent.anchor}
            origin={intent.origin}
            scope={intent.scope}
            scopeCaption={
              intent.scope == null ? undefined : formatFolderContextMenuScope(intent.scope)
            }
            entries={(() => {
              const vcs = vcsQuickActionsAvailableFor(workspace(), intent.side, intent.tab);
              return projectFolderContextMenu(fnBarCommands() ?? [], {
                clipboardBusy: clipboard.busy,
                fed: activeListingKind() === "find_results",
                systemMenuAvailable: systemMenuAvailable(),
                gitQuickActionsAvailable: vcs.git,
                svnQuickActionsAvailable: vcs.svn,
                userCommands: userCommandsSnapshot()?.commands ?? [],
              });
            })()}
            onActivate={(_id, entry) => void activateOpenFolderContextMenu(intent, entry)}
            onDismiss={() => setFolderMenuIntent(null)}
          />
        )}
      </Show>
    </div>
  );
}

const root = document.getElementById("root");
if (!root) {
  throw new Error("#root is missing from index.html");
}

// Settings load — and theme, background and accent are applied — before the first `render()` call,
// per "the shell applies the persisted theme before first render": mounting
// first and applying the attribute after would paint one frame in whatever
// theme the OS default happens to be. The same snapshot also decides
// whether the first-run intro should be present from the very first frame
// (`shouldShowIntro`) — a `null` snapshot (query failed) means "don't show
// it": an intro that cannot confirm `first_run_seen` has nothing honest to
// render from the registry either.
// Instrumentation is settled in the same pre-render step, for the reason
// `enableInstrumentationForAutorun` records: panels register at mount, and a
// collector switched on after that mount measures nothing.
void Promise.all([loadAndApplyTheme(), enableInstrumentationForAutorun()]).then(([settings]) => {
  render(
    () => (
      <ErrorBoundary
        fallback={(err: unknown) => (
          // Outside `App`, so this has no access to app state and must stay
          // self-contained — the shared empty-state pattern plus the raw
          // error text, styled instead of a bare `<pre>` dump.
          <div class="empty-state empty-state--danger" role="alert">
            <WarningIcon />
            <p class="empty-state__title">Quickthorn hit an unexpected error</p>
            <p class="empty-state__hint">
              {err instanceof Error ? `${err.name}: ${err.message}` : String(err)}
            </p>
          </div>
        )}
      >
        <App
          initialFolderTree={settings?.ui.folder_tree ?? "off"}
          initialContextMenuMode={settings?.ui.context_menu ?? "quickthorn"}
          initialMouseBackButton={settings?.ui.mouse_back_button ?? "previous"}
          initialClipboard={settings?.clipboard}
          initialShowIntro={settings != null && shouldShowIntro(settings)}
          initialPaneSplitPercent={paneSplitFromSettings(settings)}
          initialFnBarHidden={fnBarHiddenFromSettings(settings)}
          initialCommandDock={settings?.ui.command_dock ?? true}
          initialPinnedCommands={settings?.ui.pinned_commands ?? []}
          initialColumnWidths={columnWidthsFromSettings(settings)}
        />
      </ErrorBoundary>
    ),
    root,
  );
});
