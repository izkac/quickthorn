import type { PaneSide } from "../generated/api";
import { compactArrowTarget } from "./cursorPreview";

/** Bounded display feedback. File operations never read this state. */
export interface PreviewRow { key: string; index: number; parent: boolean; selected: boolean }
export interface SelectionFrame {
  source: number; generation: number; offset: number; total: number;
  cursor: number | null; revision: number; context: number; rows: readonly PreviewRow[];
  range?: { anchor: number; additive: boolean; baseline: readonly boolean[] };
}
export type SelectionIntent =
  | { kind: "cursor"; index: number }
  | { kind: "step"; delta: number; compactArrow?: boolean }
  | { kind: "edge"; edge: "first" | "last" }
  | { kind: "toggle"; index?: number; advance?: boolean }
  | { kind: "range"; index?: number; delta?: number; edge?: "first" | "last"; additive: boolean; keyboard: boolean; deselect?: boolean };

interface Pending {
  token: number; accepted: boolean; cursor: number | null;
  marks: Map<string, boolean>; revision: number; context: number;
}
const MAX_ROWS = 128; // quickthorn-api MAX_ROW_WINDOW_LEN
const MAX_PENDING = 64;

/** A visible-window snapshot per intent, never a directory-sized chosen set. */
export class SelectionPreview {
  #frame: SelectionFrame | null = null;
  #pending: Pending[] = [];
  #serial = 0;
  #gesture: { anchor: number; additive: boolean; baseline: Map<string, boolean> } | null = null;
  #inflight = 0;
  #overflow = false;

  constructor(private readonly changed: () => void = () => {}) {}
  get pendingCount() { return this.#pending.length; }
  get retainedRows() { return this.#pending.reduce((sum, item) => sum + item.marks.size, 0); }
  get active() { return this.#pending.length > 0; }
  get cursor() { return this.#pending.at(-1)?.cursor; }

  selected(key: string, authoritative: boolean): boolean {
    for (let index = this.#pending.length - 1; index >= 0; index--) {
      const desired = this.#pending[index]!.marks.get(key);
      if (desired !== undefined) return desired;
    }
    return authoritative;
  }

  clear() {
    this.#pending = []; this.#gesture = null;
    this.changed();
  }

  invalidate() { this.#frame = null; this.clear(); }

  observe(frame: SelectionFrame) {
    const before = this.#frame;
    const rows = frame.rows.slice(0, MAX_ROWS);
    if (before && (before.source !== frame.source || before.generation !== frame.generation
      || before.offset !== frame.offset || before.rows.length !== rows.length
      || before.rows.some((row, index) => row.key !== rows[index]?.key))) {
      this.clear();
    }
    this.#frame = { ...frame, rows };
    this.#reconcile();
  }

  prepare(intent: SelectionIntent, cursor?: number | null): ((accepted: boolean) => void) | null {
    const frame = this.#frame;
    if (!frame || frame.source === 0) return null;
    if (this.#overflow) return null;
    if (this.#pending.length >= MAX_PENDING) {
      this.clear(); this.#overflow = true;
      return null;
    }
    const base = this.cursor ?? cursor ?? frame.cursor;
    let target = base;
    const marks = new Map<string, boolean>();
    const clamp = (index: number) => Math.min(Math.max(0, index), Math.max(0, frame.total - 1));
    const displayed = (row: PreviewRow) => this.selected(row.key, row.selected);
    if (intent.kind === "cursor" || intent.kind === "step" || intent.kind === "edge") {
      const continuing = this.active || this.#gesture != null || frame.range != null;
      this.#gesture = null;
      if (intent.kind !== "cursor" && !continuing) return null; // existing cursor glide owns pure arrow holds
      target = intent.kind === "cursor" ? clamp(intent.index)
        : intent.kind === "edge" ? (intent.edge === "first" ? 0 : frame.total - 1)
        : base == null ? 0 : intent.compactArrow ? compactArrowTarget(base, frame.total, intent.delta)
        : clamp(base + intent.delta);
    } else if (intent.kind === "toggle") {
      this.#gesture = null;
      target = intent.index ?? base;
      const row = frame.rows.find(row => row.index === target);
      if (!row || row.parent) return null;
      marks.set(row.key, !displayed(row));
      if (intent.advance) target = clamp(row.index + 1);
    } else {
      const first = frame.rows[0]?.parent ? 1 : 0;
      target = intent.index ?? (intent.edge ? (intent.edge === "first" ? 0 : frame.total - 1)
        : base == null ? first : clamp(base + (intent.delta ?? 0)));
      if (!intent.keyboard || this.#gesture?.additive !== intent.additive) {
        const coreRange = !this.active && intent.keyboard && frame.range?.additive === intent.additive ? frame.range : undefined;
        this.#gesture = {
          anchor: coreRange?.anchor ?? base ?? first,
          additive: intent.additive,
          baseline: new Map(frame.rows.map((row, index) => [row.key,
            intent.additive && (coreRange ? coreRange.baseline[index] === true : displayed(row))])),
        };
      }
      const gesture = this.#gesture;
      if (!gesture || target == null) return null;
      const start = Math.min(gesture.anchor, target), end = Math.max(gesture.anchor, target);
      for (const row of frame.rows) if (!row.parent) {
        const inside = row.index >= start && row.index <= end;
        marks.set(row.key, intent.deselect
          ? gesture.baseline.get(row.key) === true && !inside
          : gesture.baseline.get(row.key) === true || inside);
      }
      if (!intent.keyboard) this.#gesture = null;
    }
    const token = ++this.#serial;
    this.#pending.push({ token, accepted: false, cursor: target, marks, revision: frame.revision, context: frame.context });
    this.changed();
    return this.#completion(token);
  }

  #completion(token: number | null): (accepted: boolean) => void {
    this.#inflight++;
    let settled = false;
    return accepted => {
      if (settled) return;
      settled = true; this.#inflight--;
      const item = this.#pending.find(item => item.token === token);
      if (item && !accepted) this.clear();
      else if (item) { item.accepted = true; this.#reconcile(); }
      if (this.#inflight === 0) this.#overflow = false;
      this.changed();
    };
  }

  #reconcile() {
    const frame = this.#frame;
    if (!frame || this.#pending.length === 0) return;
    const actual = new Map(frame.rows.map(row => [row.key, row.selected]));
    const marks = new Map<string, boolean>();
    let consumed = 0, selection = false;
    for (let index = 0; index < this.#pending.length; index++) {
      const item = this.#pending[index]!;
      if (!item.accepted) break;
      for (const [key, value] of item.marks) marks.set(key, value);
      selection ||= item.marks.size > 0;
      const advanced = selection ? frame.revision > item.revision : frame.context > item.context;
      if (advanced && frame.cursor === item.cursor && [...marks].every(([key,value]) => actual.get(key) === value)) consumed = index + 1;
    }
    if (consumed > 0) {
      this.#pending.splice(0, consumed);
      for (const item of this.#pending) { item.revision = frame.revision; item.context = frame.context; }
      this.changed();
    } else {
      const first = this.#pending[0];
      const advanced = first && (first.marks.size > 0 ? frame.revision > first.revision : frame.context > first.context);
      if (advanced && this.#pending.every(item => item.accepted)) this.clear();
    }
  }
}

export function selectionIntent(id: string, args: unknown, rows?: number): SelectionIntent | null {
  const record = args != null && typeof args === "object" ? args as Record<string, unknown> : {};
  const additive = record.additive === true;
  const index = typeof record.index === "number" && Number.isSafeInteger(record.index) && record.index >= 0 ? record.index : undefined;
  const page = typeof record.rows === "number" ? record.rows : rows ?? 20;
  switch (id) {
    case "cursor.to": return index === undefined ? null : {kind:"cursor",index};
    case "cursor.up": return {kind:"step",delta:-1};
    case "cursor.down": return {kind:"step",delta:1};
    case "cursor.page_up": return {kind:"step",delta:-page};
    case "cursor.page_down": return {kind:"step",delta:page};
    case "cursor.first": return {kind:"edge",edge:"first"};
    case "cursor.last": return {kind:"edge",edge:"last"};
    case "select.toggle": return {kind:"toggle",advance:true};
    case "select.toggle_size": return {kind:"toggle"};
    case "select.toggle_at": return index === undefined ? null : {kind:"toggle",index};
    case "select.range_to": return index === undefined ? null : {kind:"range",index,additive:additive || record.deselect === true,keyboard:false,...(record.deselect === true ? {deselect:true} : {})};
    case "select.range_up": return {kind:"range",delta:-1,additive,keyboard:true};
    case "select.range_down": return {kind:"range",delta:1,additive,keyboard:true};
    case "select.range_page_up": return {kind:"range",delta:-page,additive,keyboard:true};
    case "select.range_page_down": return {kind:"range",delta:page,additive,keyboard:true};
    case "select.range_first": return {kind:"range",edge:"first",additive,keyboard:true};
    case "select.range_last": return {kind:"range",edge:"last",additive,keyboard:true};
    default: return null;
  }
}

type PreparePreview = (id: string, args: unknown, rows?: number, discardQueued?: boolean) => ((accepted: boolean) => void) | null;
const panels = new Map<PaneSide, PreparePreview>();
export function registerSelectionPreview(side: PaneSide, prepare: PreparePreview) {
  panels.set(side,prepare);
  return () => { if (panels.get(side) === prepare) panels.delete(side); };
}
export function previewSelectionCommand(side: PaneSide, id: string, args: unknown, rows?: number, discardQueued = false) {
  return panels.get(side)?.(id,args,rows,discardQueued) ?? undefined;
}
