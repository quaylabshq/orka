import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import test from "node:test";
import { check } from "../scripts/check-engine-boundary.js";

/** What the check reports when `engine.rs` holds `code`, with places relative to the crate. */
function problems(code: string) {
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

await test("every desktop reference fails, with each place it occurs", () => {
  assert.deepEqual(problems(run()), []);
  assert.deepEqual(problems(run(executable, executable)), [
    "engine -> updates::executable (engine.rs:2, engine.rs:3)",
  ]);
  assert.deepEqual(problems(run(executable, "crate::profiles::current();")), [
    "engine -> updates::executable (engine.rs:2)",
    "engine -> profiles::current (engine.rs:3)",
  ]);
  assert.deepEqual(problems("pub(crate) use crate::updates;\n"), [
    "engine -> updates (engine.rs:1)",
  ]);
});

await test("Tauri is found through a global path, another name or a command attribute", () => {
  const handle = (tauri: string) =>
    `pub fn run(app: &${tauri}::AppHandle) {}\n`;
  assert.deepEqual(problems(handle("::tauri")), [
    "engine -> tauri (engine.rs:1)",
  ]);
  for (const declaration of ["use tauri as t;", "extern crate tauri as t;"])
    assert.deepEqual(problems(`${declaration}\n${handle("t")}`), [
      "engine -> tauri (engine.rs:1, engine.rs:2)",
    ]);
  assert.deepEqual(problems(`#[tauri::command]\n${handle("::tauri")}`), [
    "engine -> tauri (engine.rs:1, engine.rs:2)",
  ]);
});

await test("a desktop path is found after self, a single colon or another crate name", () => {
  const imported = "engine -> updates (engine.rs:1)";
  const executables = (places: string) =>
    `engine -> updates::executable (${places})`;
  for (const [code, ...expected] of [
    [
      `use crate::updates;\n${run("self::updates::executable();", "updates::executable();")}`,
      imported,
      executables("engine.rs:3, engine.rs:4"),
    ],
    [
      `use crate::updates;\nuse self::updates::executable;\n${run("executable();", "updates::executable();")}`,
      imported,
      executables("engine.rs:2, engine.rs:5"),
    ],
    [
      run(
        'serde_json::json!({"path":crate::updates::executable()});',
        executable,
      ),
      executables("engine.rs:2, engine.rs:3"),
    ],
    [
      `extern crate self as orka;\n${run("orka::updates::executable();", executable)}`,
      executables("engine.rs:3, engine.rs:4"),
    ],
  ])
    assert.deepEqual(problems(code), expected, code);
});
