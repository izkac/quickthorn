import { describe, expect, it, vi } from "vitest";
import { NativeDragController } from "./nativeDrag";

const source = {source_id: 8, pane: "left" as const, tab: 1, generation: 2, fallback_index: 3};
function fixture() {
  const deps = {prepare: vi.fn(async () => 4), start: vi.fn(async () => {}), cancel: vi.fn(async () => {}),
    finish: vi.fn(async () => {}), importFiles: vi.fn(async () => 9), feedback: vi.fn(), message: vi.fn(), accepted: vi.fn(), sourceEnded: vi.fn()};
  return {deps, drag: new NativeDragController(deps)};
}
describe("native drag gesture", () => {
  it("keeps unsupported native providers on the existing internal DOM route", () => {
    const {deps, drag} = fixture();
    for (const kind of ["Sftp", "Archive", "Virtual", "Unknown"] as const)
      expect(drag.begin(source, kind, 20, 30)).toBe(false);
    expect(deps.prepare).not.toHaveBeenCalled();
    expect(drag.begin(source, "Network", 20, 30)).toBe(true);
    expect(deps.prepare).toHaveBeenCalledWith(source);
  });
  it("does not start a drag after its pointer was released during capture", async () => {
    const {deps, drag} = fixture();
    let ready!: (id: number) => void;
    deps.prepare.mockImplementation(() => new Promise(resolve => { ready = resolve; }));
    drag.begin(source, "Local", 10, 20);
    drag.releasePointer();
    ready(4);
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(deps.start).not.toHaveBeenCalled();
    expect(deps.cancel).toHaveBeenCalledWith(4);
  });
  it("captures the first destination and refuses navigation before drop", async () => {
    const {deps, drag} = fixture();
    const event = {id: 7, kind: "over" as const, x: 1, y: 2, withinQuickthorn: true, sourcePane: "left" as const, shift: true, ctrl: false};
    const target = {pane: "right" as const, tab: 2, path: "/before"};
    await drag.event(event, target);
    expect(deps.feedback).toHaveBeenLastCalledWith({pane: "right", effect: "move"});
    await drag.event({...event, kind: "drop", paths: ["/a"]}, {...target, path: "/after"});
    expect(deps.importFiles).not.toHaveBeenCalled();
    expect(deps.finish).toHaveBeenCalledWith(7, false);
  });
  it("queues exact external paths as copy once despite Shift and repeated callbacks", async () => {
    const {deps, drag} = fixture();
    const event = {id: 8, kind: "drop" as const, x: 1, y: 2, withinQuickthorn: false, sourcePane: null, shift: true, ctrl: false, paths: ["/a &雪#%\n.txt"]};
    const target = {pane: "right" as const, tab: 2, path: "/target"};
    await drag.event(event, target);
    await drag.event(event, target);
    expect(deps.importFiles).toHaveBeenCalledExactlyOnceWith(target, event.paths, false);
    expect(deps.accepted).toHaveBeenCalledWith(9);
    expect(deps.finish).toHaveBeenCalledWith(8, true);
  });
  it("releases the source before asking, and imports only after Yes", async () => {
    for (const answer of [false, true]) {
      const {deps} = fixture();
      const confirm = vi.fn(async () => { expect(deps.importFiles).not.toHaveBeenCalled(); return answer; });
      const drag = new NativeDragController({...deps, confirm});
      const event = {id: 8, kind: "drop" as const, x: 1, y: 2, withinQuickthorn: false, sourcePane: null, shift: false, ctrl: false, paths: ["/a"]};
      await drag.event(event, {pane: "right", tab: 2, path: "/target"});
      expect(deps.finish).toHaveBeenCalledExactlyOnceWith(8, true);
      expect(deps.importFiles).toHaveBeenCalledTimes(answer ? 1 : 0);
      expect(deps.message).not.toHaveBeenCalled();
    }
  });
  it("ignores ended gestures and old terminal callbacks after a newer hover", async () => {
    const {deps, drag} = fixture();
    const old = {id: 4, kind: "over" as const, x: 1, y: 2, withinQuickthorn: false, sourcePane: null, shift: false, ctrl: false};
    const left = {pane: "left" as const, tab: 1, path: "/old"};
    const right = {pane: "right" as const, tab: 2, path: "/new"};
    await drag.event(old, left);
    await drag.event({...old, kind: "end"}, null);
    deps.feedback.mockClear();
    await drag.event(old, left);
    expect(deps.feedback).not.toHaveBeenCalled();
    await drag.event({...old, id: 6}, right);
    deps.feedback.mockClear();
    await drag.event({...old, kind: "error", error: "old failure"}, null);
    await drag.event({...old, id: 5, kind: "end"}, null);
    expect(deps.feedback).not.toHaveBeenCalled();
    expect(deps.message).not.toHaveBeenCalled();
  });
  it("suppresses a capture failure after release or disposal", async () => {
    const {deps, drag} = fixture();
    let reject!: (error: Error) => void;
    deps.prepare.mockImplementation(() => new Promise((_, no) => { reject = no; }));
    drag.begin(source, "Local", 10, 20);
    drag.dispose();
    reject(new Error("stale capture"));
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(deps.message).not.toHaveBeenCalled();
  });
  it("allows crossing panes while preserving each pane's first captured directory", async () => {
    const {deps, drag} = fixture();
    const event = {id: 10, kind: "over" as const, x: 1, y: 2, withinQuickthorn: false, sourcePane: null, shift: false, ctrl: false};
    const left = {pane: "left" as const, tab: 1, path: "/left"};
    const right = {pane: "right" as const, tab: 2, path: "/right"};
    await drag.event(event, left);
    await drag.event(event, right);
    await drag.event({...event, kind: "drop", paths: ["/external"]}, right);
    expect(deps.importFiles).toHaveBeenCalledExactlyOnceWith(right, ["/external"], false);
  });
  it("releases only the matching source gesture after native completion", async () => {
    const {deps, drag} = fixture();
    deps.prepare.mockResolvedValueOnce(4).mockResolvedValueOnce(6);
    drag.begin(source, "Local", 1, 2);
    await new Promise(resolve => setTimeout(resolve, 0));
    const event = {id: 4, kind: "end" as const, x: 1, y: 2, withinQuickthorn: false, sourcePane: null, shift: false, ctrl: false};
    await drag.event(event, null);
    expect(deps.sourceEnded).toHaveBeenCalledTimes(1);
    drag.begin(source, "Local", 1, 2);
    await new Promise(resolve => setTimeout(resolve, 0));
    await drag.event(event, null);
    expect(deps.sourceEnded).toHaveBeenCalledTimes(1);
    await drag.event({...event, id: 6}, null);
    expect(deps.sourceEnded).toHaveBeenCalledTimes(2);
  });
});
