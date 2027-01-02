import { displayPath } from "./nativePath";
import { createSignal } from "solid-js";
import type { AliasCompletionWindow, AliasPathError, Command, FolderSearchArgs, FolderSearchRow, FolderSearchWindow, Query, QueryResult, ResolvedAliasPath, TransferDraft, TransferOperation, TransferFilter, TransferOptions, TransferValidation } from "./generated/api";
import { parseSpeedLimit, speedLimitInputText, speedLimitPresets } from "./transferOptions";
import { trackStarting } from "./queue/starting";
import { aliasError, aliasErrorText, aliasExpectation } from "./overlays/aliasPath";
import { DynamicTargetPreview, resolvedDestination, type DynamicDetail } from "./overlays/dynamicTarget";

export type TransferQuery = (query: Query) => Promise<QueryResult>;
export interface TransferRequestLifecycle {
  cancelled: () => void;
  accepted: () => void;
}
export interface TransferRequestState {
  owner: number;
  operation: TransferOperation;
  /** Shift+F5: the field starts with the source itself, ready for a new name. */
  sameFolder?: boolean;
  draft?: TransferDraft;
  destination: string;
  revision: number;
  validation?: TransferValidation;
  confirming: boolean;
  /** Enter arrived before the selection or destination was checked; confirm when it is. */
  confirmQueued?: boolean;
  error?: string;
  filterInput?: string;
  filter?: TransferFilter;
  filterError?: string;
  filterPending?: boolean;
  verify?: boolean;
  /** The user changed Verify; otherwise the saved default applies at submission. */
  verifyChosen?: boolean;
  speedMode?: "off" | "preset" | "custom";
  speedInput?: string;
  speedError?: string;
  speedLimit?: number | null;
  globalSpeedLimit?: number | null;
  optionsLoading?: boolean;
  accepted: boolean;
  suggestions?: FolderSearchWindow;
  aliasCompletions?: AliasCompletionWindow;
  previewAlias?: ResolvedAliasPath;
  suggestionsError?: string;
  resolvingSuggestion?: boolean;
  aliasFailure?: AliasPathError;
  dynamicFavorite?: FolderSearchRow;
  dynamicDetail?: DynamicDetail;
}

/** One workspace owner survives component dismissal, including an outstanding probe. */
export class TransferRequests {
  readonly state;
  readonly #set;
  #owner = 0;
  #probe = false;
  #dirty = false;
  #retry: ReturnType<typeof setTimeout> | undefined;
  #dialog: { owner: number; close: () => void } | undefined;
  #suggestionGeneration = 0;
  #recording = false;
  #lifecycle: { owner: number; hooks: TransferRequestLifecycle } | undefined;
  #dynamic: DynamicTargetPreview;
  #detailGeneration = 0;
  #filterGeneration = 0;

  constructor(
    private readonly capture: <T>(read: () => Promise<T>) => Promise<T>,
    private readonly query: TransferQuery,
    private readonly send: (command: Command) => Promise<QueryResult | null>,
  ) {
    [this.state, this.#set] = createSignal<TransferRequestState | null>(null);
    this.#dynamic = new DynamicTargetPreview(query, intent => send({ Execute: { id: "folders.cancel", args: { intent } } }));
  }

  async open(operation: TransferOperation, sameFolder = false): Promise<null> {
    const previous = this.state();
    this.dismiss();
    clearTimeout(this.#retry);
    // A native close event may arrive after replacement unmounts its owner.
    if (previous?.draft && this.state()?.owner === previous.owner) {
      void this.query({ ReleaseTransfer: { capture: previous.draft.capture } }).catch(() => undefined);
    }
    const owner = ++this.#owner;
    this.#set({ owner, operation, sameFolder, destination: "", revision: 0, confirming: false, accepted: false, optionsLoading: true });
    try {
      // Enqueued immediately, before another workspace command can change the chosen set.
      const result = await this.capture(() => this.query({ PrepareTransfer: { operation, ...(sameFolder ? { same_folder: true } : {}) } }));
      if (typeof result === "string" || !("TransferDraft" in result)) throw new Error("Transfer preparation did not return a draft.");
      const draft = result.TransferDraft;
      if (this.state()?.owner !== owner) {
        void this.query({ ReleaseTransfer: { capture: draft.capture } }).catch(() => undefined);
        return null;
      }
      this.#set(s => s && { ...s, draft, destination: displayPath(draft.destination) });
      void this.#loadVerify(owner);
      this.#dirty = true;
      void this.#validate();
    } catch (error) { this.#error(owner, error); }
    return null;
  }

  /** Queue the entire cache-only source/destination capture before yielding to input. */
  async openRecorded(prepare: (query: TransferQuery) => Promise<QueryResult>,
    current: () => boolean, hooks: TransferRequestLifecycle, previewAlias?: () => ResolvedAliasPath | undefined): Promise<boolean> {
    if (this.#recording || this.state()) return false;
    this.#recording = true;
    const owner = ++this.#owner;
    try {
      const result = await this.capture(() => prepare(this.query));
      if (typeof result === "string" || !("TransferDraft" in result)) throw new Error("Transfer preparation did not return a draft.");
      const draft = result.TransferDraft;
      if (!current() || owner !== this.#owner) {
        void this.query({ ReleaseTransfer: { capture: draft.capture } }).catch(() => undefined);
        return false;
      }
      this.#lifecycle = { owner, hooks };
      this.#set({ owner, operation: draft.operation, draft, destination: displayPath(draft.destination), previewAlias: previewAlias?.(), revision: 0, confirming: false, accepted: false, optionsLoading: true });
      void this.#loadVerify(owner);
      this.#dirty = true;
      void this.#validate();
      return true;
    } finally { this.#recording = false; }
  }

  dismiss(owner = this.state()?.owner): boolean {
    const s = this.state();
    if (!s || s.owner !== owner) return false;
    this.closeSuggestions();
    if (this.#dialog?.owner === owner) { this.#dialog.close(); return true; }
    clearTimeout(this.#retry);
    this.#set(null);
    this.#dirty = false;
    if (s.draft) void this.query({ ReleaseTransfer: { capture: s.draft.capture } }).catch(() => undefined);
    const lifecycle = this.#lifecycle;
    if (lifecycle?.owner !== owner) return false;
    this.#lifecycle = undefined;
    if (s.accepted) lifecycle.hooks.accepted(); else lifecycle.hooks.cancelled();
    return true;
  }

  /** Native close owns disposal; replacement also calls close before unmount. */
  attachDialog(owner: number, close: () => void): () => void {
    this.#dialog = { owner, close };
    return () => { if (this.#dialog?.owner === owner) this.#dialog = undefined; };
  }

  edit(destination: string): void {
    this.#edit(destination, true);
  }

  #edit(destination: string, suggest: boolean): void {
    const s = this.state();
    if (!s?.draft || s.confirming || s.accepted) return;
    this.closeSuggestions();
    this.#set({ ...s, destination, revision: s.revision + 1, confirmQueued: false, validation: undefined, previewAlias: undefined, aliasFailure: undefined, dynamicFavorite: undefined, dynamicDetail: undefined, error: undefined, suggestions: undefined, suggestionsError: undefined, resolvingSuggestion: false });
    this.#dirty = true;
    void this.#validate();
    if (suggest && destination.trim()) void this.#searchDestinations();
  }

  closeSuggestions(): void {
    ++this.#detailGeneration;
    this.#dynamic.retire();
    ++this.#suggestionGeneration;
    this.#set(s => s && { ...s, suggestions: undefined, aliasCompletions: undefined, dynamicFavorite: undefined, dynamicDetail: undefined, suggestionsError: undefined, resolvingSuggestion: false });
  }

  async #searchDestinations(): Promise<void> {
    const s = this.state();
    if (!s?.draft) return;
    const generation = ++this.#suggestionGeneration;
    const query: FolderSearchArgs = { text: s.destination, source: "favorites", mode: "destination", generation, offset: 0, len: 20 };
    try {
      const result = await this.query({ FolderSearch: { query } });
      if (!this.#currentSuggestion(s, generation)) return;
      if (typeof result === "string" || !("FolderSearch" in result)) throw new Error("Favorite suggestions did not return a result.");
      const window = result.FolderSearch;
      if (window.generation !== generation || window.text !== s.destination || window.mode !== "destination" || window.source !== "favorites") return;
      if (window.entry?.kind === "alias") this.#set(current => current && { ...current, aliasCompletions: window.entry?.kind === "alias" ? window.entry.completions ?? undefined : undefined });
      else if (!window.path_input && window.rows.length) this.#set(current => current && { ...current, suggestions: window });
    } catch (error) {
      if (this.#currentSuggestion(s, generation)) this.#set(current => current && { ...current, suggestionsError: String(error) });
    }
  }

  chooseAliasCompletion(index: number): void {
    const row = this.state()?.aliasCompletions?.rows?.[index];
    if (row) this.#edit(row.insert_text, true);
  }

  #currentSuggestion(s: TransferRequestState, generation: number): boolean {
    const current = this.state();
    return current?.owner === s.owner && current.draft?.capture === s.draft?.capture && current.revision === s.revision
      && !current.confirming && !current.accepted && this.#suggestionGeneration === generation;
  }

  async chooseSuggestion(row: FolderSearchRow): Promise<boolean> {
    const s = this.state();
    if (!s || s.confirming || s.accepted || s.resolvingSuggestion) return false;
    if (row.dynamic && s?.suggestions?.rows.includes(row)) {
      if (s.dynamicFavorite?.id !== row.id) { this.selectSuggestion(row); return false; }
      const destination = resolvedDestination(s.dynamicDetail?.resolution);
      if (!destination) return false;
      const current = () => this.state()?.owner === s.owner && this.state()?.revision === s.revision && this.state()?.dynamicFavorite === row;
      this.#set({ ...s, resolvingSuggestion: true });
      try {
        const result = await this.query({ ResolveTransferDestination: { query: { generation: s.revision, input: { kind: "target", source: "favorites", target: destination.target } } } });
        if (!current()) return false;
        if (typeof result === "string" || !("TransferDestination" in result) || result.TransferDestination.generation !== s.revision) return false;
        const picked = result.TransferDestination.destination;
        if (picked.availability.kind !== "available" || !picked.editable_text) { this.#set(value => value && { ...value, suggestionsError: "This target cannot be used in the destination field." }); return false; }
        this.#edit(displayPath(picked.editable_text), false); return true;
      } catch (error) {
        if (current()) this.#set(value => value && { ...value, suggestionsError: String(error) });
        return false;
      } finally { if (current()) this.#set(value => value && { ...value, resolvingSuggestion: false }); }
    }
    if (!s?.suggestions?.rows.includes(row) || s.confirming || s.accepted || s.resolvingSuggestion || row.destination?.availability.kind !== "available") return false;
    const generation = ++this.#suggestionGeneration;
    this.#set({ ...s, resolvingSuggestion: true });
    const query: FolderSearchArgs = { text: s.destination, source: "favorites", mode: "destination", generation, offset: 0, len: 20 };
    try {
      const result = await this.query({ ResolveTransferDestination: { query: { generation,
        input: { kind: "search_result", id: row.id, query, revision: s.suggestions.revision },
      } } });
      if (!this.#currentSuggestion(s, generation)) return false;
      if (typeof result === "string" || !("TransferDestination" in result)) throw new Error("Favorite destination did not return a result.");
      const resolved = result.TransferDestination;
      if (resolved.generation !== generation || resolved.result_id !== row.id || resolved.favorite_id !== row.favorite_id) return false;
      const destination = resolved.destination;
      if (destination.availability.kind !== "available" || !destination.editable_text) {
        this.#set(current => current && { ...current, suggestionsError: "This favorite is no longer available. Open it first or enter a full path." });
        return false;
      }
      this.#edit(displayPath(destination.editable_text), false);
      return true;
    } catch (error) {
      if (this.#currentSuggestion(s, generation)) this.#set(current => current && { ...current, suggestionsError: String(error) });
      return false;
    } finally {
      if (this.#currentSuggestion(s, generation)) this.#set(current => current && { ...current, resolvingSuggestion: false });
    }
  }

  selectSuggestion(row: FolderSearchRow | undefined): void {
    const s = this.state();
    if (!s || s.confirming || s.accepted) return;
    ++this.#detailGeneration;
    this.#dynamic.retire();
    this.#set({ ...s, dynamicFavorite: row?.dynamic ? row : undefined, dynamicDetail: undefined });
    if (row?.dynamic?.class === "no_io") void this.showTarget(false);
  }

  async showTarget(allowFilesystem = true): Promise<void> {
    const s = this.state();
    const failure = s?.aliasFailure;
    const id = s?.dynamicFavorite?.favorite_id ?? (failure?.kind === "dynamic_target" ? failure.favorite_id : undefined);
    if (!s?.draft || !id || s.confirming || s.accepted) return;
    const detailGeneration = ++this.#detailGeneration;
    const current = () => this.#detailGeneration === detailGeneration && this.state()?.owner === s.owner && this.state()?.revision === s.revision && this.state()?.dynamicFavorite === s.dynamicFavorite;
    try {
      const captured = await this.query({ FolderContext: { pane: s.draft.origin.kind === "pane" ? s.draft.origin.pane : undefined } });
      if (!current()) return;
      if (typeof captured === "string" || !("FolderContext" in captured)) throw new Error("Expected the invoking folder context");
      const result = await this.#dynamic.start({ source: { kind: "favorite", id }, context: captured.FolderContext, allow_filesystem: allowFilesystem }, detail => {
        if (current()) this.#set(value => value && { ...value, dynamicDetail: detail });
      });
      if (!current() || !resolvedDestination(result) || s.dynamicFavorite) return;
      const composed = await this.query({ ResolveTransferDestination: { query: { generation: s.revision, context: captured.FolderContext,
        input: { kind: "path", text: s.destination, dynamic_resolution: { intent: result!.intent, generation: result!.generation } } } } });
      if (!current()) return;
      if (typeof composed === "string" || !("TransferDestination" in composed) || composed.TransferDestination.generation !== s.revision || !composed.TransferDestination.alias) throw new Error("Expected a resolved alias destination");
      this.#set(value => value && { ...value, previewAlias: composed.TransferDestination.alias!, aliasFailure: undefined, error: undefined });
      this.#dirty = true; void this.#validate();
    } catch (error) { if (current()) this.#error(s.owner, error); }
  }
  cancelTarget(): void {
    ++this.#detailGeneration;
    this.#dynamic.retire();
    this.#set(s => s && { ...s, dynamicDetail: { resolving: false, error: { kind: { DynamicTarget: { error: { kind: "cancelled" } } }, reason: "Cancellation requested", action: "Retry", target: null } } });
  }

  async #loadVerify(owner: number): Promise<void> {
    let verify: boolean | undefined;
    let globalSpeedLimit: number | null | undefined;
    try {
      const result = await this.query("Settings");
      if (typeof result === "object" && "Settings" in result) {
        verify = result.Settings.transfer?.verify ?? false;
        globalSpeedLimit = result.Settings.transfer?.speed_limit ?? null;
      }
    } catch {
      // Leave the visible choice off if the settings snapshot is unavailable.
    }
    const current = this.state();
    if (current?.owner !== owner) return;
    this.#set({ ...current, verify, globalSpeedLimit, optionsLoading: false });
    if (!this.#probe && !this.#dirty) this.#confirmIfQueued();
  }

  async editFilter(text: string): Promise<void> {
    const s = this.state();
    if (!s?.draft || s.confirming || s.accepted) return;
    const generation = ++this.#filterGeneration;
    this.#set({ ...s, filterInput: text, filter: undefined, filterPending: !!text.trim(), filterError: undefined, confirmQueued: false });
    if (!text.trim()) return;
    let filter: TransferFilter | undefined;
    let filterError: string | undefined;
    try {
      const result = await this.query({ ParseTransferFilter: { text } });
      if (typeof result === "string" || !("TransferFilter" in result)) throw new Error("Could not check the filter.");
      filter = result.TransferFilter;
    } catch (error) {
      filterError = error instanceof Error ? error.message : String(error);
    }
    const current = this.state();
    if (current?.owner !== s.owner || this.#filterGeneration !== generation) return;
    this.#set({ ...current, filter, filterError, filterPending: false });
  }

  setVerify(verify: boolean): void {
    this.#set(s => s?.validation?.verify === "Available" && !s.confirming && !s.optionsLoading
      ? { ...s, verify, verifyChosen: true, confirmQueued: false } : s);
  }

  selectSpeedPreset(choice: string): void {
    this.#set(s => {
      if (!s?.draft || s.confirming || s.accepted) return s;
      if (choice === "off" || choice === "") {
        return { ...s, speedMode: "off", speedInput: undefined, speedLimit: null, speedError: undefined, confirmQueued: false };
      }
      if (choice === "custom") {
        const text = s.speedInput ?? speedLimitInputText(s.speedLimit);
        const trimmed = text.trim();
        if (!trimmed) {
          return { ...s, speedMode: "custom", speedInput: text, speedLimit: null, speedError: undefined, confirmQueued: false };
        }
        const parsed = parseSpeedLimit(text);
        return {
          ...s, speedMode: "custom", speedInput: text,
          speedLimit: "value" in parsed ? parsed.value : undefined,
          speedError: "error" in parsed ? parsed.error : undefined,
          confirmQueued: false,
        };
      }
      const rate = Number(choice);
      if (!Number.isSafeInteger(rate) || rate <= 0) return s;
      return { ...s, speedMode: "preset", speedInput: undefined, speedLimit: rate, speedError: undefined, confirmQueued: false };
    });
  }

  editSpeedLimit(text: string): void {
    if (!text.trim()) {
      this.#set(s => s?.draft && !s.confirming ? {
        ...s, speedMode: "custom", speedInput: text, speedLimit: null, speedError: undefined, confirmQueued: false,
      } : s);
      return;
    }
    const parsed = parseSpeedLimit(text);
    this.#set(s => s?.draft && !s.confirming ? {
      ...s, speedMode: "custom", speedInput: text, speedLimit: "value" in parsed ? parsed.value : undefined,
      speedError: "error" in parsed ? parsed.error : undefined, confirmQueued: false,
    } : s);
  }

  async confirm(): Promise<void> {
    const s = this.state();
    if (!s || s.confirming || s.accepted || s.filterPending || s.filterError || s.speedError) return;
    // UX audit 2026-11-17 (D2/D3): an Enter before the selection and the
    // destination have been checked is remembered, not dropped; the first
    // passing check then confirms it (`#confirmIfQueued`).
    if (!s.draft || s.optionsLoading || this.#probe || this.#dirty || (!s.validation && !s.error)) {
      if (!s.confirmQueued) this.#set({ ...s, confirmQueued: true });
      return;
    }
    // A changed meaning is acknowledged by another explicit, freshly checked confirmation.
    if (s.resolvingSuggestion || (s.validation?.refusal != null && s.validation.refusal !== "InterpretationChanged") || !s.validation?.interpretation) return;
    const options: TransferOptions = {};
    if (s.filter) options.filter = s.filter;
    if (s.speedLimit != null) options.speed_limit = s.speedLimit;
    // The user's own choice is sent as made; core refuses Verify on where the
    // destination cannot read back. An untouched box sends no choice, so the saved
    // default applies, except where Verify shows unavailable: that copies unverified.
    if (s.verifyChosen) options.verify = s.verify === true;
    else if (s.validation.verify != null && s.validation.verify !== "Available") options.verify = false;
    this.#probe = true;
    this.#set({ ...s, confirming: true, confirmQueued: false, error: undefined });
    try {
      const result = await trackStarting(s.operation === "Copy" ? "file.copy" : "file.move", this.send({ ConfirmTransfer: {
        capture: s.draft.capture, destination: s.destination, interpretation: s.validation.interpretation,
        ...(Object.keys(options).length ? { options } : {}),
        ...(s.validation.alias ? { alias_expectation: aliasExpectation(s.validation.alias) } : {}),
      } }));
      if (this.state()?.owner !== s.owner) return;
      if (!result || typeof result === "string" || !("TransferConfirmation" in result)) throw new Error("Transfer confirmation did not return a result.");
      const confirmation = result.TransferConfirmation;
      this.#set(current => current && { ...current, confirming: false, validation: confirmation.validation, accepted: confirmation.job != null });
      if (confirmation.validation.refusal === "Busy") this.#retryCurrent();
    } catch (error) { this.#error(s.owner, error); }
    finally { this.#probe = false; void this.#validate(); }
  }

  #error(owner: number, error: unknown): void {
    if (this.state()?.owner !== owner) return;
    const alias = aliasError(error);
    const current = alias?.kind === "stale_resolution" && alias.current.kind === "resolved" ? alias.current.resolution : undefined;
    this.#set(s => s && { ...s, confirming: false, validation: alias ? undefined : s.validation, previewAlias: alias ? current : s.previewAlias, aliasFailure: alias ?? undefined, error: alias ? aliasErrorText(alias) : String(error) });
    // A stale refusal is an observation, never an implicit second submission.
    if (alias?.kind === "stale_resolution") this.#dirty = true;
  }

  async #validate(): Promise<void> {
    const s = this.state();
    if (this.#probe || !this.#dirty || !s?.draft || s.confirming || s.accepted) return;
    this.#probe = true;
    this.#dirty = false;
    try {
      const result = await this.query({ ValidateTransfer: { capture: s.draft.capture, destination: s.destination,
        ...(s.previewAlias ? { alias_expectation: aliasExpectation(s.previewAlias) } : {}),
      } });
      const current = this.state();
      if (current?.owner !== s.owner || current.revision !== s.revision) return;
      if (typeof result === "string" || !("TransferValidation" in result)) throw new Error("Destination validation did not return a result.");
      const validation = result.TransferValidation;
      const preservePresetAsCustom = current.speedMode === "preset" && current.speedLimit != null
        && !speedLimitPresets(validation).rates_bytes_per_sec.includes(current.speedLimit);
      this.#set({
        ...current,
        validation,
        previewAlias: validation.alias ?? undefined,
        ...(preservePresetAsCustom ? { speedMode: "custom", speedInput: speedLimitInputText(current.speedLimit) } : {}),
      });
      if (validation.refusal === "Busy") this.#retryCurrent();
    } catch (error) { if (this.state()?.revision === s.revision) this.#error(s.owner, error); }
    finally {
      this.#probe = false;
      // Even an obsolete owner's completion must service the current dialog/input.
      if (this.#dirty) void this.#validate();
      else this.#confirmIfQueued();
    }
  }

  /** Honour an early Enter once the current destination has been checked. */
  #confirmIfQueued(): void {
    const s = this.state();
    if (!s?.confirmQueued || s.optionsLoading) return;
    const refusal = s.validation?.refusal;
    // A refusal (including a changed meaning, which needs a fresh explicit
    // confirmation) or an error is shown to the user instead of copying.
    if (refusal != null || s.error || !s.validation?.interpretation) {
      if (refusal !== "Busy") this.#set({ ...s, confirmQueued: false });
      return;
    }
    void this.confirm();
  }

  #retryCurrent(): void {
    clearTimeout(this.#retry);
    this.#retry = setTimeout(() => {
      if (!this.state()) return;
      this.#dirty = true;
      void this.#validate();
    }, 250);
  }
}
