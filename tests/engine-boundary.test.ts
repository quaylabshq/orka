import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import test from "node:test";
import { type Known, check } from "../scripts/check-engine-boundary.js";

const twoExecutables: Known = {
  "engine -> updates::executable": {
    count: 2,
    reason: "Hooks call back into the app.",
  },
};

/** What the check reports when `engine.rs` holds `code`, with places relative to the crate. */
function problems(code: string, known = twoExecutables) {
  const source = mkdtempSync(join(tmpdir(), "engine-boundary-"));
  try {
    writeFileSync(
      join(source, "main.rs"),
      "mod engine;\nmod profiles;\nmod updates;\nfn main() {}\n",
    );
    writeFileSync(join(source, "profiles.rs"), "pub fn current() {}\n");
    writeFileSync(join(source, "updates.rs"), "pub fn executable() {}\n");
    writeFileSync(join(source, "engine.rs"), code);
    const boundary = {
      engine: ["engine"],
      desktop: ["main", "profiles", "updates"],
      known,
    };
    return check(source, boundary).map((problem) =>
      problem.replaceAll(source + sep, ""),
    );
  } finally {
    rmSync(source, { recursive: true });
  }
}

/** An engine function whose body is `lines`, one statement each, from line 2. */
const run = (...lines: string[]) =>
  `pub fn run() {\n${lines.map((line) => `    ${line}\n`).join("")}}\n`;
const executable = "crate::updates::executable();";

await test("a known reference allows exactly its count of places", () => {
  assert.deepEqual(problems(run(executable, executable)), []);
  assert.deepEqual(problems(run(executable, executable, executable)), [
    "engine -> updates::executable: 3 places, 2 allowed (engine.rs:2, engine.rs:3, engine.rs:4)",
  ]);
  assert.deepEqual(problems(run(executable)), [
    "engine -> updates::executable: 1 of 2 allowed places remain. Lower its count in the known references.",
  ]);
  assert.deepEqual(problems(run()), [
    "engine -> updates::executable no longer occurs. Remove it from the known references.",
  ]);
  assert.deepEqual(
    problems(run(executable, executable, "crate::profiles::current();")),
    ["engine -> profiles::current (engine.rs:4)"],
  );
});

await test("Tauri is found through a global path or another name", () => {
  const handle = (tauri: string) =>
    `pub fn run(app: &${tauri}::AppHandle) {}\n`;
  assert.deepEqual(problems(handle("::tauri"), {}), [
    "engine -> tauri (engine.rs:1)",
  ]);
  for (const declaration of ["use tauri as t;", "extern crate tauri as t;"])
    assert.deepEqual(problems(`${declaration}\n${handle("t")}`, {}), [
      "engine -> tauri (engine.rs:1, engine.rs:2)",
    ]);
  assert.deepEqual(problems(`#[tauri::command]\n${handle("::tauri")}`, {}), []);
});

await test("a desktop path is found after self, a single colon or another crate name", () => {
  for (const code of [
    `use crate::updates;\n${run("self::updates::executable();", "updates::executable();")}`,
    `use crate::updates;\nuse self::updates::executable;\n${run("executable();", "updates::executable();")}`,
    run(
      'serde_json::json!({"path":crate::updates::executable()});',
      executable,
    ),
    `extern crate self as orka;\n${run("orka::updates::executable();", executable)}`,
  ])
    assert.deepEqual(problems(code), [], code);
});
