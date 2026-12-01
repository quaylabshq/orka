import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { ESLint } from "eslint";

const eslint = new ESLint({
  cwd: fileURLToPath(new URL("..", import.meta.url)),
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

async function rules(code: string, file = "zz-lint-sample.tsx") {
  const [result] = await eslint.lintText(code, {
    filePath: `apps/mac/src/components/${file}`,
  });
  assert.equal(result.fatalErrorCount, 0, JSON.stringify(result.messages));
  return result.messages
    .map((message) => message.ruleId)
    .filter((rule) => rule?.startsWith("orka/"));
}

await test("error wording is classified, not matched on screen", async () => {
  for (const code of [
    "export const a = (error: string) => /keychain/i.test(error);",
    "export const a = (message: string) => /^4\\d\\d:/.exec(message);",
    "const stale = /stale/i; export const a = (message: string) => stale.test(message);",
    "const stale = /stale/i; export const a = (message: string) => stale.exec(message);",
    'export const a = (error: unknown) => String(error).includes("403:");',
    'export const a = (error: unknown) => String(error).trim().toLowerCase().includes("403:");',
    'export const a = (q: { error?: string }) => q.error?.includes("x");',
    'export const a = (message: string) => message.startsWith("This invite");',
  ])
    assert.deepEqual(await rules(code), ["orka/no-error-text-match"], code);
  for (const code of [
    'export const a = (error: { source: string }) => error.source.startsWith("history:");',
    "export const a = (name: string) => /^[a-z]+$/.test(name);",
    "export const a = (error: unknown) => String(error);",
    "const pattern = /x/; export const source = pattern.source;\n" +
      "export const a = (message: string, pattern: { test(input: string): boolean }) => pattern.test(message);",
  ])
    assert.deepEqual(await rules(code), [], code);
  assert.deepEqual(
    await rules(
      "export const a = (error: string) => /symlink/i.test(error);",
      "sync-issues.ts",
    ),
    [],
  );
});

await test("links leave Orka through a native handoff", async () => {
  for (const code of [
    'export const A = () => <a href="https://x.test" target="_blank">x</a>;',
    'export const A = () => <a href="http://x.test">x</a>;',
    'export const A = () => <a href={"https://x.test"}>x</a>;',
    'export const A = () => <a href="//x.test">x</a>;',
    'const url = "https://x.test"; export const A = () => <a href={url}>x</a>;',
    'export const A = () => <a href={"https://x.test/" + "docs"}>x</a>;',
    'export const a = () => window.open("https://x.test");',
  ])
    assert.deepEqual(await rules(code), ["orka/no-direct-web-link"], code);
  for (const code of [
    'export const A = () => <a href="#top">x</a>;',
    'export const A = () => <a href="#top" target="_self">x</a>;',
    'const target = "_SELF"; export const A = () => <a href="#top" target={target}>x</a>;',
    "const Panel = ({ target }: { target: string }) => <div>{target}</div>;\n" +
      'export const A = () => <Panel target="_blank" />;',
  ])
    assert.deepEqual(await rules(code), [], code);
});

await test("menus, popovers and selects come from existing components", async () => {
  for (const name of ["popover", "dropdown-menu", "context-menu", "select"])
    assert.deepEqual(
      await rules(
        `import * as P from "@radix-ui/react-${name}";\nexport default P;`,
      ),
      ["orka/no-new-overlay-primitive"],
    );
  for (const code of [
    'export { Root } from "@radix-ui/react-popover";',
    'export * from "@radix-ui/react-select";',
    'export const load = () => import("@radix-ui/react-dropdown-menu");',
    "export const load = () => import(`@radix-ui/react-context-menu`);",
  ])
    assert.deepEqual(
      await rules(code),
      ["orka/no-new-overlay-primitive"],
      code,
    );
  assert.deepEqual(
    await rules(
      'import type { PopoverProps } from "@radix-ui/react-popover";\nexport type Props = PopoverProps;',
    ),
    [],
  );
  assert.deepEqual(
    await rules(
      'import * as P from "@radix-ui/react-popover";\nexport default P;',
      "sync-menu.tsx",
    ),
    [],
  );
});

await test("colors come from design-system tokens", async () => {
  for (const code of [
    'export const a = "#1a1a1a";',
    'export const a = { color: "rgba(0, 0, 0, 0.4)" };',
    "export const a = (n: number) => `hsl(${n} 50% 50%)`;",
    'export const A = () => <div style={{ border: "1px solid #1a1a1a" }} />;',
    'export const a = { color: "var(--text-color, #123456)" };',
    'export const A = () => <div className="bg-[#123456]" />;',
    'export const A = () => <path fill="url(#face) #123456" />;',
  ])
    assert.deepEqual(await rules(code), ["orka/no-color-literal"], code);
  for (const code of [
    'export const a = "var(--surface-1)";',
    'export const a = "PR #205 fixed it";',
    'export const a = "See issue #123456 for details";',
    'export const A = () => <a href="#feed">Feed</a>;',
    'export const A = () => <a href={"#feed"}>Feed</a>;',
    'export const A = () => <path fill="url(#face)" />;',
    'export const A = () => <div style={{ filter: "url(#fade)" }} />;',
  ])
    assert.deepEqual(await rules(code), [], code);
});
