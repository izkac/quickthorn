/**
 * A `var()` whose name nothing sets makes the browser drop the whole
 * declaration in silence: `gap: var(--space-5)` left the two File colours
 * columns touching and the cancel dialog without padding.
 */
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { expect, it } from "vitest";

const src = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const files = readdirSync(src, { recursive: true, encoding: "utf8" });
const read = (pattern: RegExp) =>
  files.filter((file) => pattern.test(file)).map((file) => readFileSync(join(src, file), "utf8")).join("\n");

it("every var() without a fallback names a property that something sets", () => {
  const css = read(/\.css$/).replace(/\/\*[\s\S]*?\*\//g, "");
  const code = read(/(?<!\.test)\.tsx?$/);
  const set = new Set([...css.matchAll(/(--[\w-]+)\s*:/g), ...code.matchAll(/["'`](--[\w-]+)/g)].map((match) => match[1]));
  // Set as `--swatch-${name}`, one per preset accent.
  const computed = /^--swatch-/;
  const used = [...css.matchAll(/var\((--[\w-]+)\s*\)/g)].map((match) => match[1]!);
  expect(used.length).toBeGreaterThan(100);
  expect([...new Set(used)].filter((name) => !set.has(name) && !computed.test(name))).toEqual([]);
});
