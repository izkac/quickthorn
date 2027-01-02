import { expect, it } from "vitest";
import { SelectionPreview, selectionIntent, type SelectionFrame } from "./selectionPreview";
const initial: SelectionFrame = { source: 7, generation: 2, offset: 0, total: 4, cursor: 1, revision: 0, context: 0,
  rows: [ {key:"parent",index:0,parent:true,selected:false}, ...["a","b","c"].map((key,index) => ({key,index:index+1,parent:false,selected:false})) ] };
const frame = (extra: Partial<SelectionFrame> = {}) => ({ ...initial, ...extra });
const marks = (selected: string[]) => initial.rows.map(row => ({...row,selected:selected.includes(row.key)}));

it("follows a Compact column transition while a selection is pending", () => {
  const preview = new SelectionPreview();
  preview.observe(frame({cursor: 2}));
  preview.prepare({kind:"toggle",advance:false});
  preview.prepare({kind:"step",delta:2,compactArrow:true});
  expect(preview.cursor).toBe(1);
  expect(preview.selected("b",false)).toBe(true);
});

it("previews Insert immediately while leaving its frame unchanged", () => {
  const preview = new SelectionPreview(); preview.observe(frame());
  const done = preview.prepare({kind:"toggle",advance:true})!;
  expect(preview.selected("a",false)).toBe(true); expect(preview.cursor).toBe(2);
  expect(initial.rows[1]!.selected).toBe(false);
  done(true);
  expect(preview.pendingCount).toBe(1);
  preview.observe(frame({cursor:2,revision:1,context:1,rows:marks(["a"])}));
  expect(preview.pendingCount).toBe(0);
});

it("acknowledges repeated opposite toggles in order without snapping back", () => {
  const preview = new SelectionPreview(); preview.observe(frame());
  const first = preview.prepare({kind:"toggle",index:1})!;
  const second = preview.prepare({kind:"toggle",index:1})!;
  first(true); second(true);
  expect(preview.pendingCount).toBe(2); // old flags cannot confirm a cancelling pair
  preview.observe(frame({revision:1,context:1,rows:marks(["a"])}));
  expect(preview.pendingCount).toBe(1); expect(preview.selected("a",true)).toBe(false);
  const third = preview.prepare({kind:"toggle",index:1})!; third(true);
  preview.observe(frame({revision:1,context:1,rows:marks(["a"])}));
  expect(preview.pendingCount).toBe(2); // the first result must not confirm the third toggle
  preview.observe(frame({revision:2,context:2,rows:marks([])}));
  expect(preview.pendingCount).toBe(1); expect(preview.selected("a",false)).toBe(true);
  preview.observe(frame({revision:3,context:3,rows:marks(["a"])}));
  expect(preview.pendingCount).toBe(0);
});

it("unmarks a right-button drag at once and keeps the marks outside it", () => {
  const preview = new SelectionPreview(); preview.observe(frame({cursor:2,rows:marks(["a","b","c"])}));
  preview.prepare(selectionIntent("select.range_to", {index:3,additive:true,deselect:true})!);
  expect(["a","b","c"].map(key => preview.selected(key,true))).toEqual([true,false,false]);
  expect(preview.cursor).toBe(3);
});

it("uses one keyboard range anchor and its additive baseline", () => {
  const preview = new SelectionPreview(); preview.observe(frame({rows:marks(["c"])}));
  preview.prepare({kind:"range",delta:1,additive:true,keyboard:true});
  expect(["a","b","c"].map(key => preview.selected(key,false))).toEqual([true,true,true]);
  preview.prepare({kind:"range",delta:-1,additive:true,keyboard:true});
  expect(["a","b","c"].map(key => preview.selected(key,false))).toEqual([true,false,true]);
  expect(preview.selected("parent",false)).toBe(false);
});

it("drops refused, replaced-source and changed-view feedback and ignores old completions", () => {
  const preview = new SelectionPreview(); preview.observe(frame());
  const refused = preview.prepare({kind:"cursor",index:2})!; refused(false);
  expect(preview.cursor).toBeUndefined();
  const old = preview.prepare({kind:"toggle",index:1})!;
  preview.observe(frame({source:8}));
  preview.prepare({kind:"toggle",index:2}); old(false);
  expect(preview.pendingCount).toBe(1); expect(preview.selected("b",false)).toBe(true);
  preview.observe(frame({source:8,generation:3})); expect(preview.pendingCount).toBe(0);
});

it("keeps rows and pending intents bounded under a stalled core", () => {
  const preview = new SelectionPreview(); preview.observe(frame());
  for (let index=0;index<1000;index++) {
    preview.prepare({kind:"range",delta:1,additive:false,keyboard:true});
    expect(preview.pendingCount).toBeLessThanOrEqual(64);
    expect(preview.retainedRows).toBeLessThanOrEqual(64*128);
  }
});

it("uses core range facts after a viewport change and drops unrelated authoritative changes", () => {
  const preview = new SelectionPreview(); preview.observe(frame());
  preview.prepare({kind:"range",delta:1,additive:true,keyboard:true});
  preview.observe(frame({offset:100,total:150,cursor:101,revision:1,context:1,
    rows:[{key:"far",index:100,parent:false,selected:false},{key:"kept",index:101,parent:false,selected:true}],
    range:{anchor:1,additive:true,baseline:[false,true]}}));
  const done = preview.prepare({kind:"range",delta:-1,additive:true,keyboard:true})!;
  expect(preview.selected("far",false)).toBe(true); expect(preview.selected("kept",false)).toBe(true);
  done(true);
  preview.observe(frame({offset:100,total:150,cursor:101,revision:2,context:2,
    rows:[{key:"far",index:100,parent:false,selected:false},{key:"kept",index:101,parent:false,selected:false}]}));
  expect(preview.pendingCount).toBe(0);
});
