#!/usr/bin/env node
/**
 * Text-fit gate — does text fit the box that clips it?
 *
 * Layout measurements in one browser:
 *
 * 1. Row descenders (UX-18), below.
 * 2. Function-key bar cells (UX-20): at every window width from the window's
 *    minimum (tauri.conf.json `minWidth`) up, no shortcut cell may ellipsise
 *    its label — "Ctrl+P Commands" clipped to "Comma…" at 960px when the
 *    eight cells were forced equal.
 *
 * Row descenders (UX-18) — does a row name keep its descenders?
 *
 * `.row__name` truncates with `overflow: hidden`, which clips at its own
 * line box. At the inherited `--line-tight` (1.2) the line box was 15.59px
 * while the font's content area needed 16px, so `g p q y` lost their tails
 * (`icon.png` read `icon.pnq`) in every pane and in Settings' Sample listing.
 *
 * Like `check-icon-clamp.mjs`, this is a browser measurement against the real
 * `tokens.css` and `base.css`: only layout knows whether a line box is tall
 * enough for the font it holds. For every density, the text's own glyph box
 * (a Range over the text node: the font's ascent + descent) must lie inside
 * its overflow-clipped cell, and the cell inside its row. Fractional
 * rectangles, not `scrollHeight`/`clientHeight`: those round to whole pixels
 * and called 15.59 vs 16 a tie.
 *
 * 3. Modified column (UX-23): at every column width the panel can give it
 *    (the narrow-pane 6rem and the default 8rem), the date form that shows
 *    must not ellipsise — a narrow cell switches to `06 Sep 13:22`. Also on a
 *    12-hour clock, whose column is wider.
 *
 * Usage: `npm run check:text-fit`. Exits non-zero, naming each failing cell.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const styles = (name) =>
  readFileSync(fileURLToPath(new URL(`../src/styles/${name}`, import.meta.url)), "utf8");

const DENSITIES = ["default", "compact", "comfortable"];
/** Every overflow-clipped text cell a listing row renders. */
const CELLS = ["name", "extension", "modified", "hit-head"];

const PAGE = `<!doctype html>
<html>
  <head>
    <style>${styles("tokens.css")}</style>
    <style>${styles("base.css")}</style>
  </head>
  <body>
    <div class="pane panel" data-active="true">
      <div class="row row--file row--selected" id="row" style="height: var(--row-height)">
        <span class="row__name-cell">
          <span class="row__name" id="name">gypsy_quip.jpg</span>
          <span class="row__hit"><span class="row__hit-name">
            <span class="row__hit-name-head" id="hit-head">gypsy_quip</span>
            <span class="row__hit-name-tail">.jpg</span>
          </span></span>
        </span>
        <span class="row__extension" id="extension">jpg</span>
        <span class="row__size">1 KB</span>
        <span class="row__modified" id="modified"><span class="row__modified-full">09 Jul 2026 12:34</span><span class="row__modified-short">09 Jul 12:34</span></span>
      </div>
    </div>
  </body>
</html>`;

/** The bar `FunctionKeyBar.tsx` renders under the default keymap (rosterKeyCap). */
const FNBAR_CELLS = [
  ["F3", "View"], ["F4", "Edit"], ["F5", "Copy"], ["F6", "Move"], ["F7", "New folder"],
  ["F8", "Delete"], ["F9", "Terminal"], ["Ctrl+P", "Commands"],
];
const FNBAR_PAGE = `<!doctype html>
<html>
  <head>
    <style>${styles("tokens.css")}</style>
    <style>${styles("base.css")}</style>
  </head>
  <body style="margin: 0">
    <div class="fnbar" role="toolbar">${FNBAR_CELLS.map(([cap, label]) =>
      `<button type="button" class="fnbar__button"><span class="fnbar__cap">${cap}</span>` +
      `<span class="fnbar__label">${label}</span></button>`).join("")}</div>
  </body>
</html>`;
const MIN_WINDOW_WIDTH = JSON.parse(
  readFileSync(fileURLToPath(new URL("../../tauri.conf.json", import.meta.url)), "utf8"),
).app.windows.find((w) => w.label === "main").minWidth;
// 1281: the first width above the narrow rule, where the cells are equal again.
const FNBAR_WIDTHS = [MIN_WINDOW_WIDTH, 960, 1024, 1280, 1281, 1600];

const failures = [];
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  await page.setContent(PAGE);
  for (const density of DENSITIES) {
    const cells = await page.evaluate(
      ([density, ids]) => {
        const root = document.documentElement;
        if (density === "default") root.removeAttribute("data-density");
        else root.setAttribute("data-density", density);
        const row = document.getElementById("row").getBoundingClientRect();
        return ids.map((id) => {
          const el = document.getElementById(id);
          const rect = el.getBoundingClientRect();
          const range = document.createRange();
          range.selectNodeContents(el);
          const glyphs = range.getBoundingClientRect();
          return {
            id,
            clipped: Math.max(rect.top - glyphs.top, glyphs.bottom - rect.bottom),
            inside: rect.top >= row.top - 0.5 && rect.bottom <= row.bottom + 0.5,
          };
        });
      },
      [density, CELLS],
    );
    for (const cell of cells) {
      if (cell.clipped > 0.01) {
        failures.push(`density=${density} .${cell.id}: glyphs overflow the clipped cell by ` +
          `${cell.clipped.toFixed(2)}px — descenders are cut off`);
      }
      if (!cell.inside) failures.push(`density=${density} .${cell.id}: overflows its row`);
    }
  }
  // Same row, Modified track forced to each width the panel uses.
  for (const [track, clock] of [["6rem", ""], ["8rem", ""], ["8rem", " PM"], ["var(--col-modified)", " PM"]]) {
    const fit = await page.evaluate(([track, clock]) => {
      document.documentElement.toggleAttribute("data-time-12h", clock !== "");
      document.querySelector(".row__modified-full").textContent = `09 Jul 2026 12:34${clock}`;
      document.querySelector(".row__modified-short").textContent = `09 Jul 12:34${clock}`;
      document.documentElement.removeAttribute("data-density");
      const pane = document.querySelector(".panel");
      pane.style.setProperty("--panel-columns", `minmax(0, 1fr) 4rem 5rem ${track}`);
      const cell = document.getElementById("modified");
      const shown = [...cell.children].filter((child) => getComputedStyle(child).display !== "none");
      const result = { shown: shown.length, text: shown[0]?.textContent, clipped: cell.scrollWidth > cell.clientWidth };
      pane.style.removeProperty("--panel-columns");
      return result;
    }, [track, clock]);
    if (track.startsWith("var") && !fit.text?.includes("2026")) failures.push(`12-hour column shows "${fit.text}", expected the full date`);
    if (fit.shown !== 1) failures.push(`Modified at ${track}: ${fit.shown} date forms shown, expected 1`);
    if (fit.clipped) failures.push(`Modified at ${track}: "${fit.text}" is clipped`);
  }

  // A separately truncated extension must still read as part of the filename.
  for (const mode of ["compact", "tiles", "usage", "sectioned"]) {
    const gap = await page.evaluate((mode) => {
      document.querySelector(".panel").className = `pane panel panel--${mode}`;
      const cell = document.querySelector(".row__name-cell");
      cell.innerHTML = '<span class="row__name">Report</span><span class="row__tile-extension">.pdf</span>';
      return cell.lastElementChild.getBoundingClientRect().left - cell.firstElementChild.getBoundingClientRect().right;
    }, mode);
    if (Math.abs(gap) > 0.01) failures.push(`${mode} has a ${gap}px gap before the extension`);
  }

  const bar = await browser.newPage();
  await bar.setContent(FNBAR_PAGE);
  for (const width of FNBAR_WIDTHS) {
    await bar.setViewportSize({ width, height: 200 });
    const clipped = await bar.evaluate(() =>
      [...document.querySelectorAll(".fnbar__button")]
        .filter((button) => {
          const label = button.querySelector(".fnbar__label");
          return label.scrollWidth > label.clientWidth || button.scrollWidth > button.clientWidth;
        })
        .map((button) => button.textContent),
    );
    for (const cell of clipped) failures.push(`fn-bar at ${width}px: "${cell}" is clipped`);
  }

  if (failures.length > 0) {
    console.error("text-fit check: FAIL");
    for (const failure of failures) console.error(`  - ${failure}`);
    process.exit(1);
  }
  console.log(`text-fit check: PASS  (${DENSITIES.length} densities x ${CELLS.length} clipped row ` +
    `cells; fn-bar at ${FNBAR_WIDTHS.join("/")}px)`);
} finally {
  await browser.close();
}
