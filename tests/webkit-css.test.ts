import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { parse } from "postcss";

const source = fileURLToPath(new URL("../apps/mac/src/", import.meta.url));
const newerCss =
  /@starting-style|(?<![\w-])linear\(|transition-behavior|allow-discrete|view-transition|:popover-open/gi;

function newerCssIn(contents: string, from?: string) {
  const root = parse(contents, { from });
  root.walkComments((comment) => {
    comment.remove();
  });
  return root.toString().match(newerCss) ?? [];
}

await test("renderer styles use no CSS newer than the macOS 12 WebKit", () => {
  for (const sample of [
    "@starting-style { .menu { opacity: 0 } }",
    ".menu { transition-timing-function: linear(0, 0.5 40%, 1) }",
    ".menu { transition-behavior: allow-discrete }",
    ".menu { transition: display 50ms allow-discrete }",
    "::view-transition-old(root) { animation: none }",
    ".menu { view-transition-name: menu }",
    ".menu:popover-open { opacity: 1 }",
  ])
    assert.notDeepEqual(newerCssIn(sample), [], sample);
  assert.deepEqual(
    newerCssIn(
      "/* linear( */ .menu { background: linear-gradient(red, blue); transition: opacity 50ms linear }",
    ),
    [],
  );
  const found = readdirSync(source, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".css"))
    .flatMap((path) =>
      newerCssIn(readFileSync(join(source, path), "utf8"), path).map(
        (match) => `${path}: ${match}`,
      ),
    );
  assert.deepEqual(
    found,
    [],
    "Orka supports macOS 12. Build motion from opacity and transform with design tokens instead.",
  );
});
