#!/usr/bin/env node
/**
 * Settings layout gate: does every control in Settings fit, and is it ours?
 *
 * Several General rows used a button class that no stylesheet defines, so
 * they showed the browser's own grey button with "Reset to default" broken
 * over three lines; beside them "Windows Explorer menu" ran out of its
 * segment. Nothing failed, because only layout can see either.
 *
 * Opens every section of the real Settings dialog, at the window's minimum
 * width (tauri.conf.json `minWidth`) and its default width, and fails on:
 *
 * 1. a button the app does not style;
 * 2. a button or segment label that breaks over lines or is cut off;
 * 3. a control that leaves the panel, or a panel that scrolls sideways;
 * 4. setting text squeezed into a narrow column by the control beside it;
 * 5. an empty gap under a setting's text;
 * 6. controls that do not end on the same right edge, with the reset button first.
 *
 * Usage: `npm run check:settings-layout`. Set SETTINGS_SHOTS=<folder> to also
 * save a picture of every section.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { createServer } from "vite";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const { minWidth, width, height } = JSON.parse(read("../../tauri.conf.json")).app.windows[0];
const sections = [...read("../src/overlays/settings.ts").matchAll(/\{ id: "([^"]+)", label:/g)].map((m) => m[1]);
// The app's stylesheets in the app's order, so a new one is not forgotten.
const styles = [...read("../src/main.tsx").matchAll(/^import "\.(\/[^"]+\.css)";/gm)].map((m) => `/src${m[1]}`);
if (sections.length < 5 || styles.length < 5) throw new Error("could not read the sections or stylesheets");

const PAGE = `<!doctype html><html><head><meta charset="utf-8" />
${styles.map((href) => `<link rel="stylesheet" href="${href}" />`).join("\n")}
</head><body><div id="root"></div><script type="module" src="/scripts/settings-layout-page.ts"></script></body></html>`;

const server = await createServer({
  root, logLevel: "error", server: { port: 0, host: "127.0.0.1", hmr: false },
  plugins: [{
    name: "settings-layout-page",
    configureServer: ({ middlewares }) => void middlewares.use((request, response, next) => {
      if (!request.url?.startsWith("/settings-layout")) return next();
      response.setHeader("Content-Type", "text/html");
      response.end(PAGE);
    }),
  }],
});
await server.listen();
const base = server.resolvedUrls.local[0];

/** Runs in the page: every layout fault, as readable lines. */
function faults() {
  const out = [];
  const panel = document.querySelector(".settings-overlay__panel-body") ?? document.querySelector(".settings-overlay__panel");
  const box = (element) => element.getBoundingClientRect();
  const shown = (element) => box(element).width > 0 && box(element).height > 0;
  const name = (element) => {
    const row = element.closest(".appearance-choice, .remote-edit-setting")?.querySelector(".appearance-choice__label");
    return `"${(element.textContent || element.id || element.className).trim().slice(0, 40)}"${row ? ` in "${row.textContent.trim()}"` : ""}`;
  };
  const textLines = (element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    return new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size;
  };
  const edge = box(panel);
  if (panel.scrollWidth > panel.clientWidth) out.push(`the panel scrolls sideways by ${panel.scrollWidth - panel.clientWidth}px`);
  for (const control of panel.querySelectorAll("button, input, select, .appearance-segmented")) {
    if (!shown(control)) continue;
    if (box(control).right > edge.right + 0.5 || box(control).left < edge.left - 0.5) out.push(`${name(control)} leaves the panel`);
    if (control.tagName !== "BUTTON") continue;
    if (getComputedStyle(control).borderTopStyle === "outset") out.push(`${name(control)} is an unstyled browser button`);
    if (!control.children.length && textLines(control) > 1) out.push(`${name(control)} breaks over ${textLines(control)} lines`);
    if (!control.children.length && control.scrollWidth > control.clientWidth) out.push(`${name(control)} is cut off`);
  }
  for (const label of panel.querySelectorAll(".appearance-segment__label")) {
    if (!shown(label)) continue;
    const range = document.createRange();
    range.selectNodeContents(label);
    const text = box(range), segment = box(label.closest(".appearance-segment"));
    if (text.left < segment.left + 3 || text.right > segment.right - 3) {
      out.push(`segment ${name(label)} needs ${Math.ceil(text.width)}px plus space, has ${Math.floor(segment.width)}px`);
    }
  }
  for (const copy of panel.querySelectorAll(".appearance-choice__copy")) {
    const textEnd = Math.max(...[...copy.children].filter(shown).map((line) => box(line).bottom));
    if (shown(copy) && textEnd < box(copy).bottom - 8) {
      out.push(`there is an empty gap under ${name(copy.firstElementChild)}`);
    }
    if (shown(copy) && box(copy).width < 200 && textLines(copy) > 4) out.push(`text of ${name(copy.firstElementChild)} is squeezed to ${Math.round(box(copy).width)}px`);
  }
  for (const row of panel.querySelectorAll(".appearance-choice")) {
    const last = row.lastElementChild;
    if (!shown(row) || last.matches(".appearance-choice__copy")) continue;
    if (Math.abs(box(row).right - box(last).right) > 1) out.push(`the control of ${name(last)} ends ${Math.round(box(row).right - box(last).right)}px before the others`);
    const reset = [...row.querySelectorAll("button")].find((button) => button.textContent.trim() === "Reset to default");
    if (reset && box(reset).right > box(row).right - 20) out.push(`${name(reset)} sits after its control`);
  }
  return out;
}

const failures = [];
const browser = await chromium.launch();
try {
  // Modern has its own control sizes; one width is enough to see them.
  await Promise.all([[width, "standard"], [minWidth, "standard"], [minWidth, "modern"]].map(async ([windowWidth, style]) => {
    const page = await browser.newPage({ viewport: { width: windowWidth, height } });
    let section;
    page.on("pageerror", (error) => failures.push(`${section}: page error: ${error.message}`));
    for (section of sections) {
      await page.goto(`${base}settings-layout?section=${section}&style=${style}`, { waitUntil: "networkidle" });
      await page.locator(`.settings-overlay[data-section="${section}"]`).waitFor();
      await page.evaluate(() => document.fonts.ready);
      // Folded settings are settings too.
      await page.evaluate(() => document.querySelectorAll(".settings-overlay details").forEach((fold) => { fold.open = true; }));
      const missing = await page.evaluate(() => [...window.unanswered]);
      if (missing.length) failures.push(`${section}: the page needs a stand-in answer for ${missing.join(", ")}`);
      for (const fault of await page.evaluate(faults)) failures.push(`${section} (${style}) at ${windowWidth}px: ${fault}`);
      if (process.env.SETTINGS_SHOTS) {
        await page.addStyleTag({ content: ".shell-overlay.settings-overlay { height: 98vh; max-height: none; }" });
        const whole = await page.evaluate(() => document.querySelector(".settings-overlay__panel").scrollHeight);
        await page.setViewportSize({ width: windowWidth, height: whole + 160 });
        await page.screenshot({ path: `${process.env.SETTINGS_SHOTS}/${section}-${style}-${windowWidth}.png` });
        await page.setViewportSize({ width: windowWidth, height });
      }
    }
    await page.close();
  }));
} finally {
  await browser.close();
  await server.close();
}

if (failures.length) {
  console.error(`settings layout: ${failures.length} fault(s)\n  ${failures.join("\n  ")}`);
  process.exit(1);
}
console.log(`settings layout: ${sections.length} sections fit at ${width}px and ${minWidth}px`);
