import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { activateTabCommand, closeTabCommand, newTabCommand } from "./tabActions";

const here = dirname(fileURLToPath(import.meta.url));
const mainSource = readFileSync(resolve(here, "../main.tsx"), "utf8");
const paneSource = mainSource.slice(
  mainSource.indexOf("function Pane("),
  mainSource.indexOf("function App("),
);

function tagWithClass(className: string): string {
  const classIndex = paneSource.indexOf(`class="${className}"`);
  expect(classIndex, `${className} exists inside Pane`).toBeGreaterThan(-1);
  const openIndex = paneSource.lastIndexOf("<", classIndex);
  const tagTail = paneSource.slice(openIndex);
  const closeMatch = /\n\s*>/.exec(tagTail);
  expect(closeMatch, `${className} opening tag closes`).not.toBeNull();
  return tagTail.slice(0, closeMatch!.index + closeMatch![0].length);
}

describe("opaque tab command mapping", () => {
  it("maps distinct opaque ids directly to activation", () => {
    const backgroundTab = 7_310_041;
    const otherTab = backgroundTab + 97;

    expect(activateTabCommand(backgroundTab)).toEqual({
      id: "tab.activate",
      args: { tab: backgroundTab },
    });
    expect(activateTabCommand(otherTab)).toEqual({
      id: "tab.activate",
      args: { tab: otherTab },
    });
    expect(activateTabCommand(backgroundTab)).not.toEqual(
      activateTabCommand(otherTab),
    );
  });

  it("maps close to tab.close without activation or pane switching", () => {
    const backgroundTab = 4_200_019;
    const command = closeTabCommand(backgroundTab);

    expect(command).toEqual({ id: "tab.close", args: { tab: backgroundTab } });
    expect(command.id).not.toBe("tab.activate");
    expect(JSON.stringify(command)).not.toContain("panel.switch");
  });

  it("maps new tab to tab.new without a tab argument", () => {
    expect(newTabCommand()).toEqual({ id: "tab.new" });
  });
});

describe("Pane tab controls", () => {
  it("closes a tab on middle click, except the last or a locked one", () => {
    const tab = tagWithClass("tabstrip__tab");
    expect(tab).toContain("event.button !== 1 || props.pane.tabs.length < 2 || tab.locked");
    expect(tab).toContain("props.onCloseTab(tab.tab)");
  });

  it("renders the label as a named native button with opaque activation", () => {
    const label = tagWithClass("tabstrip__label");

    expect(label).toMatch(/^<button\b/);
    expect(label).toContain('type="button"');
    expect(label).toContain("data-tab-id={tab.tab}");
    expect(label).toContain("aria-label={paneRouteLabel(tab.route)}");
    expect(label).toContain("aria-current={");
    expect(label).toContain("onClick={() => props.onActivateTab(tab.tab)}");
  });

  it("keeps close as a full-path-named sibling and stops click propagation", () => {
    const label = tagWithClass("tabstrip__label");
    const close = tagWithClass("tabstrip__close");
    const labelEnd = paneSource.indexOf("</button>", paneSource.indexOf(label));
    const closeStart = paneSource.indexOf(close);
    expect(close).toMatch(/^<button\b/);
    expect(close).toContain('type="button"');
    expect(close).toContain("aria-label={`Close tab ${paneRouteLabel(tab.route)}`}");
    expect(closeStart).toBeGreaterThan(labelEnd);
    expect(close).toContain("stopPropagation()");
    expect(close).toContain("props.onCloseTab(tab.tab)");
    expect(close).not.toContain("onActivateTab");
  });

  it("does not expose close when core would refuse the last tab", () => {
    const closeStart = paneSource.indexOf('class="tabstrip__close"');
    const precedingSource = paneSource.slice(
      Math.max(0, closeStart - 300),
      closeStart,
    );

    expect(precedingSource).toContain("props.pane.tabs.length > 1");
  });

  it("exposes a new-tab control and an Active pane mark", () => {
    const add = tagWithClass("tabstrip__new");
    expect(add).toMatch(/^<button\b/);
    expect(add).toContain('type="button"');
    expect(add).toContain("props.onNewTab(props.pane.active_tab)");
    expect(paneSource).toContain("tabstrip__active-mark");
    expect(paneSource).toContain("Active pane");
  });
});

describe("App tab command orchestration", () => {
  function handlerSource(
    name: "activateTab" | "closeTab" | "newTab",
    nextMarker: string,
  ): string {
    const start = mainSource.indexOf(`async function ${name}(`);
    expect(start, `${name} production handler exists`).toBeGreaterThan(-1);
    const end = mainSource.indexOf(nextMarker, start);
    expect(end, `${name} has a stable following handler`).toBeGreaterThan(
      start,
    );
    return mainSource.slice(start, end);
  }

  it("executes activation and routes the result through shared refresh/error handling", () => {
    const handler = handlerSource("activateTab", "async function closeTab(");

    expect(handler).toContain("activateTabCommand(tab)");
    expect(handler).toContain("await execute(command.id, command.args)");
    expect(handler).toContain("handleExecutedCommand(command.id)");
    expect(handler).toContain(
      "setMessage(err instanceof Error ? err.message : String(err))",
    );
  });

  it("executes close without activation and routes refresh/errors", () => {
    const handler = handlerSource(
      "closeTab",
      "async function newTab(",
    );

    expect(handler).toContain("closeTabCommand(tab)");
    expect(handler).not.toContain("activateTabCommand");
    expect(handler).toContain("await execute(command.id, command.args)");
    expect(handler).toContain("handleExecutedCommand(command.id)");
    expect(handler).toContain(
      "setMessage(err instanceof Error ? err.message : String(err))",
    );
  });

  it("activates the addressed pane tab before opening a new tab", () => {
    const handler = handlerSource(
      "newTab",
      "async function routePointerFromMouse(",
    );

    expect(handler).toContain("activateTabCommand(tab)");
    expect(handler).toContain("newTabCommand()");
    expect(handler).toContain("await execute(activate.id, activate.args)");
    expect(handler).toContain("await execute(command.id)");
  });
});
