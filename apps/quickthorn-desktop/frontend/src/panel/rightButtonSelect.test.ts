import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createRightButtonSelect, RIGHT_HOLD_MS } from "./rightButtonSelect";

const RIGHT = 2;

function harness() {
  const sent: string[] = [];
  const hold = vi.fn();
  const gesture = createRightButtonSelect({
    toggle: async (index) => { sent.push(`toggle ${index}`); },
    range: async (index, deselect) => { sent.push(`${deselect ? "unmark" : "mark"} to ${index}`); },
    moveCursor: async (index) => { sent.push(`cursor ${index}`); },
  });
  return { sent, hold, gesture };
}
const row = (index: number, selected = false, parent = false) => ({ index, selected, parent });
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("right-button selection", () => {
  it("toggles the row on release, not on press", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(3), hold);
    await settle();
    expect(sent).toEqual([]);
    gesture.release();
    await settle();
    expect(sent).toEqual(["toggle 3"]);
    await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS * 2);
    expect(hold).not.toHaveBeenCalled();
  });

  it("opens the menu when the button is held, and marks nothing", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(3), hold);
    await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS - 1);
    expect(hold).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(hold).toHaveBeenCalledTimes(1);
    gesture.enter(4, RIGHT);
    gesture.release();
    await settle();
    expect(sent).toEqual([]);
  });

  it("marks every row a drag passes and never opens the menu", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(3), hold);
    gesture.enter(3, RIGHT);
    gesture.enter(6, RIGHT);
    gesture.enter(5, RIGHT);
    await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS * 2);
    gesture.release();
    await settle();
    expect(sent).toEqual(["toggle 3", "mark to 6", "mark to 5"]);
    expect(hold).not.toHaveBeenCalled();
  });

  it("unmarks along a drag that starts on a marked row", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(3, true), hold);
    gesture.enter(4, RIGHT);
    gesture.release();
    await settle();
    expect(sent).toEqual(["toggle 3", "unmark to 4"]);
  });

  it("starts a drag from the parent row at that row, not at the old cursor", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(0, false, true), hold);
    gesture.enter(2, RIGHT);
    gesture.release();
    await settle();
    expect(sent).toEqual(["cursor 0", "mark to 2"]);
  });

  it("drops a press whose release happened outside the window", async () => {
    const { sent, hold, gesture } = harness();
    gesture.press(row(3), hold);
    gesture.enter(5, 0);
    gesture.release();
    await vi.advanceTimersByTimeAsync(RIGHT_HOLD_MS * 2);
    expect(sent).toEqual([]);
    expect(hold).not.toHaveBeenCalled();
  });
});
