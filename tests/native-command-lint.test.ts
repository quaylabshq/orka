import assert from "node:assert/strict";
import test from "node:test";
import { ESLint } from "eslint";

await test("renderer lint keeps Tauri invoke on the typed bridge", async () => {
  const eslint = new ESLint();
  const filePath = "apps/mac/src/components/workspace/use-workspace.ts";
  const cases = [
    [
      'import { invoke as raw } from "@tauri-apps/api/core"; void raw("snapshott");',
      "no-restricted-imports",
    ],
    [
      'import { core } from "@tauri-apps/api"; void core.invoke("snapshott");',
      "no-restricted-imports",
    ],
    [
      'import * as tauri from "@tauri-apps/api"; void tauri.core.invoke("snapshott");',
      "no-restricted-imports",
    ],
    [
      'void import("@tauri-apps/api/core").then(({ invoke }) => invoke("snapshott"));',
      "no-restricted-syntax",
    ],
    [
      'void import(`@tauri-apps/api`).then(({ core }) => core.invoke("snapshott"));',
      "no-restricted-syntax",
    ],
    [
      'void import("@tauri-apps/api/" + "core").then(({ invoke }) => invoke("snapshott"));',
      "no-restricted-syntax",
    ],
    [
      'void import("@tauri-apps/api/core" as const).then(({ invoke }) => invoke("snapshott"));',
      "no-restricted-syntax",
    ],
    ['import { isTauri } from "@tauri-apps/api/core"; void isTauri();', null],
    [
      'import { invoke } from "./product-command.js"; void invoke("snapshot");',
      null,
    ],
    ['void import("@tauri-apps/api/event");', null],
    ["void import(`@tauri-apps/api/event`);", null],
  ] as const;

  for (const [source, restrictedBy] of cases) {
    const [result] = await eslint.lintText(source, { filePath });
    assert.deepEqual(
      result.messages.map(({ ruleId }) => ruleId),
      restrictedBy ? [restrictedBy] : [],
      source,
    );
  }
});
