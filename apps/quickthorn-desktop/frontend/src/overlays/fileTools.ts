/**
 * Properties / Open With controller — bounded, explicit file information.
 *
 * Core owns the work: `Command::PrepareFileTool` starts one request against a
 * captured `FileSource`, `Query::FileTool` pages the bounded window, and
 * `Command::LaunchApplication` hands the *captured request id* — never a
 * freshly re-read selection — to an explicitly chosen application. This module
 * is the desktop's state machine over that contract; the dialog chrome is
 * `FileToolsOverlay.tsx`.
 *
 * Two rules earn their own guards here:
 *
 * 1. **A closed request is closed.** Every await is followed by a generation
 *    check, so a window that arrives after `close()` can neither reopen the
 *    dialog nor write into a newer request's rows.
 * 2. **Unavailable is not zero.** Every `FileMetadata` field is nullable and
 *    `null` means "the probe could not answer", so it renders as an explicit
 *    marker rather than `0` or the Unix epoch.
 */
import type {
  ApplicationChoice,
  ApplicationInfo,
  Command,
  FileInformation,
  FileSource,
  FileToolPurpose,
  FolderTarget,
  FileToolState,
  Query,
  QueryResult,
} from "../generated/api";
import { formatBytes } from "../panel/format";
import { formatDateTime } from "../dateTimeFormat";

/** One page, matching the core-side result bound. */
export const FILE_TOOL_PAGE_LEN = 256;

/** Shown wherever core reported `null` — never a fabricated 0 or epoch. */
export const UNAVAILABLE = "Unavailable";

export interface FileToolSnapshot {
  purpose: FileToolPurpose;
  /** The one request this dialog addresses; null once closed or never started. */
  requestId: number | null;
  state: FileToolState | null;
  rows: FileInformation[];
  applications: ApplicationInfo[];
  /** Explicit reason suggestions could not be produced. */
  applicationsUnavailable: string | null;
  error: string | null;
  loading: boolean;
  processed: number;
  total: number;
}

export interface FileToolController {
  snapshot: () => FileToolSnapshot;
  /** Capture the rendered source once, start a request, and page it. */
  open: (purpose: FileToolPurpose) => Promise<void>;
  /** Release the core-side request; late windows are discarded. */
  close: () => Promise<void>;
  /** Launch an explicit application against the captured request. */
  launch: (application: ApplicationChoice) => Promise<void>;
}

export interface FileToolDeps {
  dispatch: (command: Command) => Promise<QueryResult | null>;
  query: (request: Query) => Promise<QueryResult>;
  /** The pane's rendered identity, read once per request. */
  source: () => FileSource | null;
  /**
   * A background menu's captured folder, read once per Properties request.
   * When present it is the one target, and `source` is not read at all.
   */
  folder?: () => FolderTarget | null;
  /** Backoff between polls of a still-pending window. */
  wait?: () => Promise<void>;
  /**
   * Called after every state transition. Without it a view that reads
   * `snapshot()` once per settled operation can never render the loading
   * state, because the only transition it observes is the last one.
   */
  onChange?: () => void;
}

export type MetadataFieldKind = "size" | "time" | "flag";

export interface MetadataField {
  label: string;
  value: string;
}

function emptySnapshot(purpose: FileToolPurpose): FileToolSnapshot {
  return {
    purpose,
    requestId: null,
    state: null,
    rows: [],
    applications: [],
    applicationsUnavailable: null,
    error: null,
    loading: false,
    processed: 0,
    total: 0,
  };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Honest text for one nullable metadata field. */
export function metadataFieldText(
  value: number | boolean | null | undefined,
  kind: MetadataFieldKind,
): string {
  if (value == null) return UNAVAILABLE;
  if (kind === "flag") return value === true ? "Yes" : "No";
  // The pane's size family, plus the exact count Properties exists to give
  // ("1.5 KB (1,536 bytes)"); below 1 KB the count alone is already exact.
  if (kind === "size") {
    const bytes = Number(value);
    return bytes < 1024 ? `${bytes} bytes` : `${formatBytes(bytes)} (${bytes.toLocaleString("en-US")} bytes)`;
  }
  // Signed Unix epoch seconds; rendered in UTC so the value never depends on
  // where the machine thinks it is.
  return formatDateTime(new Date(Number(value) * 1000), { seconds: true, utc: true });
}

/**
 * Every Properties field for one file, in display order. Fields core could not
 * answer are listed and marked, never dropped — a hidden row and an absent
 * value are indistinguishable to the reader.
 */
export function describeFileInformation(info: FileInformation): MetadataField[] {
  const metadata = info.metadata ?? null;
  return [
    { label: "Type", value: metadata?.kind ?? UNAVAILABLE },
    { label: "Size", value: metadataFieldText(metadata?.size ?? null, "size") },
    { label: "Modified", value: metadataFieldText(metadata?.modified ?? null, "time") },
    { label: "Accessed", value: metadataFieldText(metadata?.accessed ?? null, "time") },
    { label: "Created", value: metadataFieldText(metadata?.created ?? null, "time") },
    { label: "Read-only", value: metadataFieldText(metadata?.read_only ?? null, "flag") },
    {
      label: "Permissions",
      value:
        metadata?.unix_mode == null
          ? UNAVAILABLE
          : metadata.unix_mode.toString(8).padStart(4, "0"),
    },
    { label: "Link target", value: metadata?.link_target ?? UNAVAILABLE },
  ];
}

/** True once core will send no further pages for this request. */
function isTerminal(state: FileToolState): boolean {
  return state !== "Pending" && state !== "Launching";
}

export function createFileToolController(deps: FileToolDeps): FileToolController {
  let state = emptySnapshot("Properties");
  // Bumped by every open and every close: the only thing a late window is
  // allowed to do is notice it is late.
  let generation = 0;
  const wait = deps.wait ?? (() => new Promise<void>((resolve) => setTimeout(resolve, 50)));

  /** Replace the state and tell the view to re-read it. */
  function publish(next: FileToolSnapshot): void {
    state = next;
    deps.onChange?.();
  }

  function readWindow(result: QueryResult) {
    if (!("FileTool" in result)) {
      throw new Error(`expected a FileTool window, got ${Object.keys(result)[0]}`);
    }
    return result.FileTool;
  }

  /** Merge status without touching rows — used while a launch settles. */
  function applyStatus(window: ReturnType<typeof readWindow>): void {
    publish({
      ...state,
      state: window.state,
      error: window.error ?? null,
      applications: [...window.applications],
      applicationsUnavailable: window.applications_unavailable ?? null,
      processed: window.processed,
      total: window.total,
    });
  }

  async function pump(gen: number, request: number): Promise<void> {
    try {
      for (;;) {
        const result = await deps.query({
          FileTool: { request_id: request, offset: state.rows.length, len: FILE_TOOL_PAGE_LEN },
        });
        if (gen !== generation) return;
        const window = readWindow(result);
        const rows = window.rows.length > 0 ? [...state.rows, ...window.rows] : state.rows;
        applyStatus(window);
        publish({ ...state, rows });
        if (window.state === "Failed") break;
        if (isTerminal(window.state) && state.rows.length >= window.total) break;
        if (window.rows.length === 0) await wait();
        if (gen !== generation) return;
      }
    } catch (error) {
      if (gen !== generation) return;
      publish({ ...state, error: errorMessage(error) });
    }
    if (gen === generation) publish({ ...state, loading: false });
  }

  async function open(purpose: FileToolPurpose): Promise<void> {
    const gen = ++generation;
    const folder = purpose === "Properties" ? (deps.folder?.() ?? null) : null;
    const source = folder == null ? deps.source() : null;
    const command: Command | null =
      folder != null
        ? { PrepareFolderProperties: { folder } }
        : source === null || source.source_id === 0
          ? null
          : { PrepareFileTool: { purpose, source } };
    publish({ ...emptySnapshot(purpose), loading: true });
    if (command === null) {
      publish({
        ...state,
        loading: false,
        error: "The rendered file source is unavailable; wait for the pane and try again.",
      });
      return;
    }
    let started: { request_id: number; total: number };
    try {
      const result = await deps.dispatch(command);
      if (gen !== generation) return;
      if (result === null || !("FileToolStarted" in result)) {
        throw new Error("The file tool request did not start.");
      }
      started = result.FileToolStarted;
    } catch (error) {
      if (gen === generation) {
        publish({ ...state, loading: false, error: errorMessage(error) });
      }
      return;
    }
    publish({ ...state, requestId: started.request_id, total: started.total });
    await pump(gen, started.request_id);
  }

  async function close(): Promise<void> {
    const request = state.requestId;
    const purpose = state.purpose;
    generation += 1;
    publish(emptySnapshot(purpose));
    if (request === null) return;
    try {
      await deps.dispatch({ CloseFileTool: { request_id: request } });
    } catch (error) {
      // A close that core already forgot is not a user-visible failure, but a
      // transport failure still belongs on the record.
      console.error("CloseFileTool failed", errorMessage(error));
    }
  }

  async function launch(application: ApplicationChoice): Promise<void> {
    // Captured when the dialog opened. A selection change or navigation since
    // then cannot reach this id, so it cannot redirect the launch.
    const request = state.requestId;
    const gen = generation;
    if (request === null) {
      publish({ ...state, error: "This Open With request is no longer open." });
      return;
    }
    publish({ ...state, loading: true, error: null });
    try {
      await deps.dispatch({ LaunchApplication: { application, request_id: request } });
      for (;;) {
        if (gen !== generation) return;
        const window = readWindow(
          await deps.query({
            FileTool: { request_id: request, offset: state.rows.length, len: FILE_TOOL_PAGE_LEN },
          }),
        );
        if (gen !== generation) return;
        applyStatus(window);
        if (window.state !== "Launching") break;
        await wait();
      }
    } catch (error) {
      if (gen !== generation) return;
      publish({ ...state, error: errorMessage(error) });
    }
    if (gen === generation) publish({ ...state, loading: false });
  }

  return {
    snapshot: () => ({
      ...state,
      rows: [...state.rows],
      applications: [...state.applications],
    }),
    open,
    close,
    launch,
  };
}
