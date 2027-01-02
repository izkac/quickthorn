import { describe, expect, it } from "vitest";

import { pointerCommandPlan, type PointerIntent } from "./pointerRoute";

const clickedIndex = 17;
const activePane = "left" as const;

function intent(overrides: Partial<PointerIntent> = {}): PointerIntent {
  return {
    activePane,
    targetPane: activePane,
    index: clickedIndex,
    ctrl: false,
    shift: false,
    ...overrides,
  };
}

describe("pointer command routing", () => {
  it("a right-button drag from a marked row unmarks the range", () => {
    expect(pointerCommandPlan(intent({ ctrl: true, shift: true, deselect: true }))).toEqual([
      { id: "select.range_to", args: { index: clickedIndex, additive: true, deselect: true }, refresh: "window" },
    ]);
  });

  it.each([
    {
      name: "plain click",
      modifiers: {},
      command: {
        id: "cursor.to",
        args: { index: clickedIndex },
        refresh: "window",
      },
    },
    {
      name: "Ctrl-click",
      modifiers: { ctrl: true },
      command: {
        id: "select.toggle_at",
        args: { index: clickedIndex },
        refresh: "window",
      },
    },
    {
      name: "Shift-click",
      modifiers: { shift: true },
      command: {
        id: "select.range_to",
        args: { index: clickedIndex, additive: false },
        refresh: "window",
      },
    },
    {
      name: "Ctrl+Shift-click",
      modifiers: { ctrl: true, shift: true },
      command: {
        id: "select.range_to",
        args: { index: clickedIndex, additive: true },
        refresh: "window",
      },
    },
  ])("routes $name in the active pane", ({ modifiers, command }) => {
    expect(pointerCommandPlan(intent(modifiers))).toEqual([command]);
  });

  it.each([
    { ctrl: false, shift: false },
    { ctrl: true, shift: false },
    { ctrl: false, shift: true },
    { ctrl: true, shift: true },
  ])(
    "switches an inactive pane before routing ctrl=$ctrl shift=$shift",
    (modifiers) => {
      const activePlan = pointerCommandPlan(intent(modifiers));

      expect(
        pointerCommandPlan(intent({ ...modifiers, targetPane: "right" })),
      ).toEqual([{ id: "panel.switch", refresh: "workspace" }, activePlan[0]]);
    },
  );
});
