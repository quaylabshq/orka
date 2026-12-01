import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import type { invoke } from "../apps/mac/src/components/platform/product-command.js";

type Assert<T extends true> = T;
export type BridgeRejectsUnknownCommand = Assert<
  "snapshott" extends Parameters<typeof invoke>[0] ? false : true
>;

await test("renderer command names match the native handler", () => {
  const native = new URL("../apps/mac/src-tauri/src/", import.meta.url);
  const sources = readdirSync(native, { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".rs"))
    .map((path) => readFileSync(new URL(path, native), "utf8"));
  const renamed = new Map(
    sources.flatMap((source) =>
      [
        ...source.matchAll(
          /#\[tauri::command\(rename = "(\w+)"\)\]\s*pub (?:async )?fn (\w+)/g,
        ),
      ].map((match) => [match[2], match[1]] as const),
    ),
  );
  const handler = /generate_handler!\[([^\]]+)\]/.exec(
    readFileSync(new URL("main.rs", native), "utf8"),
  );
  assert.ok(handler, "main.rs must register its commands in generate_handler!");
  const registered = handler[1]
    .split(",")
    .map((path) => path.trim().split("::").at(-1) ?? "")
    .filter(Boolean)
    .map((name) => renamed.get(name) ?? name);
  const renderer = readFileSync(
    new URL(
      "../apps/mac/src/components/platform/native-command.ts",
      import.meta.url,
    ),
    "utf8",
  );
  assert.deepEqual(
    [...renderer.matchAll(/\| "([^"]+)"/g)].map((match) => match[1]),
    registered,
  );
});
