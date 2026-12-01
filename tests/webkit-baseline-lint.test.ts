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

async function rules(code: string) {
  const [result] = await eslint.lintText(code, {
    filePath: "apps/mac/src/components/webkit-lint-sample.tsx",
  });
  assert.equal(result.fatalErrorCount, 0, JSON.stringify(result.messages));
  return result.messages.map((message) => message.ruleId);
}

await test("renderer code runs on the macOS 12.0 WebKit", async () => {
  for (const code of [
    "export const a = (o: object, k: string) => Object.hasOwn(o, k);",
    'export const a = (o: object, k: string) => Object["hasOwn"](o, k);',
    "export const a = (l: string[]) => l.at(-1);",
    'export const a = (l: string[]) => l["at"](-1);',
    'export const a = (p: string) => p.split("/").at(-1);',
    "export const a = <T,>(v: T) => structuredClone(v);",
    "export const a = <T,>(v: T) => globalThis.structuredClone(v);",
    "export const a = (l: number[]) => l.findLast((n) => n > 1);",
    "export const a = (l: number[]) => l.toSorted();",
    "export const a = () => Promise.withResolvers();",
    "export const a = () => crypto.randomUUID();",
    'export const a = () => window.crypto["randomUUID"]();',
    'export const a = () => globalThis["Object"].groupBy;',
  ])
    assert.deepEqual(await rules(code), ["orka/webkit-baseline"], code);
  for (const code of [
    "export const a = (o: object, k: string) => Object.prototype.hasOwnProperty.call(o, k);",
    "export const a = (l: string[]) => l[l.length - 1];",
    'export const a = (p: string) => p.split("/").pop();',
    'export const a = () => typeof structuredClone === "function";',
    'export const a = () => typeof Object.hasOwn === "function";',
    'export const a = () => typeof globalThis["structuredClone"] === "function";',
    "export const a = (crypto: { randomUUID: () => string }) => crypto.randomUUID();",
    "export const a = (o: object) => Object.keys(o);",
    "export const a = (l: number[]) => [...l].sort();",
  ])
    assert.deepEqual(await rules(code), [], code);
});
