import assert from "node:assert/strict";
import test from "node:test";
import { ESLint } from "eslint";

const eslint = new ESLint({
  cwd: new URL("..", import.meta.url).pathname,
  overrideConfig: [
    {
      files: ["apps/mac/src/**/*.{ts,tsx}"],
      languageOptions: { parserOptions: { projectService: false } },
      rules: {
        "@typescript-eslint/no-floating-promises": "off",
        "@typescript-eslint/no-misused-promises": "off",
      },
    },
  ],
});

async function rules(code: string, file = "ui/zz-lint-sample.tsx") {
  const [result] = await eslint.lintText(code, {
    filePath: `apps/mac/src/components/${file}`,
  });
  return result.messages
    .map((message) => message.ruleId)
    .filter((rule) => rule?.startsWith("orka/"));
}

await test("error wording is classified, not matched on screen", async () => {
  for (const code of [
    "export const a = (error: string) => /keychain/i.test(error);",
    'export const a = (error: unknown) => String(error).includes("403:");',
    'export const a = (q: { error?: string }) => q.error?.includes("x");',
    'export const a = (message: string) => message.startsWith("This invite");',
  ])
    assert.deepEqual(await rules(code), ["orka/no-error-text-match"], code);
  for (const code of [
    'export const a = (error: { source: string }) => error.source.startsWith("history:");',
    "export const a = (name: string) => /^[a-z]+$/.test(name);",
    "export const a = (error: unknown) => String(error);",
  ])
    assert.deepEqual(await rules(code), [], code);
  assert.deepEqual(
    await rules(
      "export const a = (error: string) => /symlink/i.test(error);",
      "sync/sync-issues.ts",
    ),
    [],
  );
});

await test("links leave Orka through a native handoff", async () => {
  assert.deepEqual(
    await rules(
      'export const A = () => <a href="https://x.test" target="_blank">x</a>;',
    ),
    ["orka/no-direct-web-link"],
  );
  assert.deepEqual(
    await rules('export const a = () => window.open("https://x.test");'),
    ["orka/no-direct-web-link"],
  );
  assert.deepEqual(
    await rules('export const A = () => <a href="#top">x</a>;'),
    [],
  );
});

await test("menus, popovers and selects come from existing components", async () => {
  for (const name of ["popover", "dropdown-menu", "context-menu", "select"])
    assert.deepEqual(
      await rules(
        `import * as P from "@radix-ui/react-${name}";\nexport default P;`,
      ),
      ["orka/no-new-overlay-primitive"],
    );
  assert.deepEqual(
    await rules(
      'import * as P from "@radix-ui/react-popover";\nexport default P;',
      "sync/sync-menu.tsx",
    ),
    [],
  );
});

await test("colors come from design-system tokens", async () => {
  for (const code of [
    'export const a = "#1a1a1a";',
    'export const a = { color: "rgba(0, 0, 0, 0.4)" };',
    "export const a = (n: number) => `hsl(${n} 50% 50%)`;",
  ])
    assert.deepEqual(await rules(code), ["orka/no-color-literal"], code);
  for (const code of [
    'export const a = "var(--surface-1)";',
    'export const a = "PR #205 fixed it";',
  ])
    assert.deepEqual(await rules(code), [], code);
});

await test("folders import only what their boundary allows", async () => {
  const boundary = ["orka/feature-boundaries"];
  assert.deepEqual(
    await rules(
      'import { a } from "../skills/skill-state.js";\nexport default a;',
      "ui/zz-lint-sample.tsx",
    ),
    boundary,
  );
  assert.deepEqual(
    await rules(
      'export { a } from "../library/index-pages.js";',
      "connectors/zz-lint-sample.tsx",
    ),
    boundary,
  );
  assert.deepEqual(
    await rules(
      'export const a = () => import("../sharing/share-dialog.js");',
      "platform/zz-lint-sample.ts",
    ),
    boundary,
  );
  for (const [code, file] of [
    [
      'import { a } from "../platform/desktop-usage.js";\nexport default a;',
      "ui/zz-lint-sample.tsx",
    ],
    [
      'import { a } from "./button.js";\nexport default a;',
      "ui/zz-lint-sample.tsx",
    ],
    [
      'import { a } from "../projects/project-sources.js";\nexport default a;',
      "account/zz-lint-sample.tsx",
    ],
    [
      'import { a } from "../../types.js";\nexport default a;',
      "connectors/zz-lint-sample.tsx",
    ],
    ['import { a } from "react";\nexport default a;', "ui/zz-lint-sample.tsx"],
  ])
    assert.deepEqual(await rules(code, file), [], code);
});

await test("renderer code runs on the macOS 12.0 WebKit", async () => {
  for (const code of [
    "export const a = (o: object, k: string) => Object.hasOwn(o, k);",
    "export const a = (l: string[]) => l.at(-1);",
    'export const a = (p: string) => p.split("/").at(-1);',
    "export const a = <T,>(v: T) => structuredClone(v);",
    "export const a = (l: number[]) => l.findLast((n) => n > 1);",
    "export const a = (l: number[]) => l.toSorted();",
    "export const a = () => Promise.withResolvers();",
  ])
    assert.deepEqual(await rules(code), ["orka/webkit-baseline"], code);
  for (const code of [
    "export const a = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);",
    "export const a = (l: string[]) => l[l.length - 1];",
    'export const a = (p: string) => p.split("/").pop();',
    'export const a = () => typeof structuredClone === "function";',
    "export const a = (o: object) => Object.keys(o);",
    "export const a = (l: number[]) => [...l].sort();",
  ])
    assert.deepEqual(await rules(code), [], code);
});
