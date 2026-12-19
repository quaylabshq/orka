import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

type Baseline = Record<string, Record<string, number>>;

const script = fileURLToPath(
  new URL("../scripts/check-design-system.ts", import.meta.url),
);
const baselineFile = "tests/design-system.baseline.json";

/** Runs the check in a repository that holds `files` and `baseline`. */
function run(files: Record<string, string>, baseline: Baseline, prune = false) {
  const root = mkdtempSync(join(tmpdir(), "design-system-"));
  try {
    mkdirSync(join(root, "apps/mac/src"), { recursive: true });
    for (const [file, text] of Object.entries({
      ...files,
      [baselineFile]: JSON.stringify(baseline),
    })) {
      mkdirSync(dirname(join(root, file)), { recursive: true });
      writeFileSync(join(root, file), text);
    }
    const result = spawnSync(
      process.execPath,
      [script, ...(prune ? ["--prune"] : [])],
      { cwd: root, encoding: "utf8" },
    );
    return {
      status: result.status,
      output: result.stdout + result.stderr,
      baseline: JSON.parse(
        readFileSync(join(root, baselineFile), "utf8"),
      ) as Baseline,
    };
  } finally {
    rmSync(root, { recursive: true });
  }
}

/**
 * Each violation adds one to `check`, and to every check in `also`. The
 * allowed text adds nothing.
 */
const samples: {
  check: string;
  file: string;
  violation: string;
  allowed?: string;
  also?: Record<string, number>;
}[] = [
  {
    check: "design-literal",
    file: "apps/mac/src/components/sample/sample.css",
    violation: ".sample { color: #123456; }\n",
    allowed:
      ".sample { color: var(--text-primary); border-radius: var(--radius-control); }\n",
  },
  {
    check: "design-literal",
    file: "apps/mac/src/components/sample/sample.tsx",
    violation: 'export const a = "#123456";\n',
    allowed: 'export const b = "var(--text-primary)";\n',
  },
  {
    check: "spacing-literal",
    file: "apps/mac/src/components/sample/sample.css",
    violation: ".sample { padding: 13px; }\n",
    allowed:
      ".sample { margin: 0 auto; padding: 0px; gap: var(--space-2); top: 50%; inset: calc(var(--space-1) * -1); }\n",
  },
  {
    check: "spacing-literal",
    file: "apps/mac/src/components/sample/sample.css",
    violation: ".sample { inset-inline-start: 0.5rem; }\n",
  },
  {
    check: "spacing-literal",
    file: "apps/mac/src/components/sample/sample.css",
    violation: ".sample { @apply m-0 hover:px-3 top-1/2; }\n",
    also: { "apply-usage": 1 },
  },
  {
    check: "apply-usage",
    file: "apps/mac/src/components/sample/sample.css",
    violation: ".sample { @apply flex items-center; }\n",
    allowed: ".sample { display: flex; }\n",
  },
  {
    check: "icon-set",
    file: "apps/mac/src/components/sample/sample.tsx",
    violation: 'import { CheckIcon } from "@primer/octicons-react";\n',
    allowed:
      'import { Check } from "lucide-react";\nimport { Glyph } from "../ui/icons.js";\n',
  },
  {
    check: "icon-set",
    file: "apps/mac/src/components/sample/sample.ts",
    violation: 'export const icons = () => import("react-icons/fa");\n',
  },
  {
    check: "raw-button",
    file: "apps/mac/src/components/sample/sample.tsx",
    violation: 'export const raw = <button type="button" />;\n',
    allowed: 'export const shared = <Button variant="primary" />;\n',
  },
  {
    check: "inline-style",
    file: "apps/mac/src/components/sample/sample.tsx",
    violation: "export const inline = <div style={{ width: 1 }} />;\n",
    allowed: 'export const styled = <div className="sample" />;\n',
  },
];

const report = (check: string, file: string, allowed: number, found: number) =>
  `${check} ${file}: ${allowed} allowed, ${found} found`;

for (const { check, file, violation, allowed = "", also = {} } of samples)
  await test(`${check} counts \`${violation.trim()}\`, passes at its baseline and fails when one is added or removed`, () => {
    const files = (count: number) => ({
      [file]: allowed + violation.repeat(count),
    });
    const baseline = Object.fromEntries(
      Object.entries({ [check]: 1, ...also }).map(([id, count]) => [
        id,
        { [file]: count },
      ]),
    );

    assert.equal(run(files(1), baseline).status, 0);

    const added = run(files(2), baseline);
    assert.equal(added.status, 1);
    assert.ok(added.output.includes(report(check, file, 1, 2)), added.output);

    const removed = run(files(0), baseline);
    assert.equal(removed.status, 1);
    assert.ok(
      removed.output.includes(report(check, file, 1, 0)),
      removed.output,
    );
    assert.ok(
      removed.output.includes("bun run check:design-system --prune"),
      removed.output,
    );
  });

const file = "apps/mac/src/components/sample/sample.css";
const literal = ".sample { color: #123456; }\n";

await test("pruning lowers a baseline to what remains", () => {
  const pruned = run(
    { [file]: literal },
    { "design-literal": { [file]: 2 } },
    true,
  );
  assert.equal(pruned.status, 0, pruned.output);
  assert.deepEqual(pruned.baseline["design-literal"], { [file]: 1 });
});

await test("pruning never raises a baseline", () => {
  const pruned = run(
    { [file]: literal.repeat(3) },
    { "design-literal": { [file]: 1 } },
    true,
  );
  assert.equal(pruned.status, 1);
  assert.ok(
    pruned.output.includes(report("design-literal", file, 1, 3)),
    pruned.output,
  );
  assert.deepEqual(pruned.baseline["design-literal"], { [file]: 1 });
});

await test("pruning records a check that has no baseline yet", () => {
  const pruned = run({ [file]: literal.repeat(2) }, {}, true);
  assert.equal(pruned.status, 0, pruned.output);
  assert.deepEqual(pruned.baseline["design-literal"], { [file]: 2 });
});

await test("token sources may hold raw values", () => {
  const tokens =
    ":root { --text-primary: #123456; } .token { padding: 13px; }\n";
  const checked = run(
    {
      "apps/mac/src/design-system.css": tokens,
      "packages/thencee-ui/tokens.css": tokens,
    },
    {},
  );
  assert.equal(checked.status, 0, checked.output);
});

await test("shared UI components may render a <button>", () => {
  const button = 'export const Button = () => <button type="button" />;\n';
  const checked = run(
    {
      "apps/mac/src/components/ui/button.tsx": button,
      "apps/mac/src/components/ui/onboarding/shell.tsx": button,
    },
    {},
  );
  assert.equal(checked.status, 0, checked.output);
});
