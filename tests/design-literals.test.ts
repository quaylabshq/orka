import assert from "node:assert/strict";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { basename } from "node:path";
import test from "node:test";

const checks: [string, RegExp][] = [
  [
    "color",
    /#(?:[0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})\b|\b(?:rgb|hsl)a?\(/,
  ],
  ["radius", /border(?:-[a-z]+)*-radius\s*:\s*[^;]*\d+px|rounded-\[/],
  ["font size", /font-size\s*:\s*[\d.]+(?:px|rem|em)|\btext-\[\d/],
  ["font family", /font-family\s*:\s*(?!var\(|inherit)/],
  ["shadow", /box-shadow\s*:\s*(?!var\(|none)/],
  ["gradient", /(?:linear|radial|conic)-gradient\(/],
  [
    "motion timing",
    /(?:transition|animation)(?:-duration)?\s*:\s*[^;]*\b\d+(?:ms|s)\b/,
  ],
  ["!important", /!important/],
];

await test("renderer styles add no literal values where a design token belongs", () => {
  const source = new URL("../apps/mac/src/", import.meta.url);
  const baselinePath = new URL(
    "design-literals.baseline.json",
    import.meta.url,
  );
  const counts: Record<string, number> = {};
  for (const path of readdirSync(source, {
    recursive: true,
    encoding: "utf8",
  })) {
    if (
      !/\.(css|tsx)$/.test(path) ||
      path.includes(".test.") ||
      path === "design-system.css"
    )
      continue;
    for (const line of readFileSync(new URL(path, source), "utf8").split(
      "\n",
    )) {
      if (line.trimStart().startsWith("import ")) continue;
      for (const [name, pattern] of checks)
        if (pattern.test(line)) {
          const key = `${basename(path)}: ${name}`;
          counts[key] = (counts[key] ?? 0) + 1;
        }
    }
  }
  const sorted = Object.fromEntries(
    Object.entries(counts).sort(([a], [b]) => a.localeCompare(b)),
  );
  if (process.env.ORKA_DESIGN_BASELINE === "write") {
    writeFileSync(baselinePath, JSON.stringify(sorted, null, 2) + "\n");
    return;
  }
  const baseline = JSON.parse(readFileSync(baselinePath, "utf8")) as Record<
    string,
    number
  >;
  const added = Object.entries(sorted)
    .filter(([key, count]) => count > (baseline[key] ?? 0))
    .map(
      ([key, count]) =>
        `${key} (${baseline[key] ?? 0} allowed, ${count} found)`,
    );
  assert.deepEqual(
    added,
    [],
    "A style file gained a literal value. Use a token from apps/mac/src/design-system.css. See docs/design-system/design-gate.md.",
  );
});
