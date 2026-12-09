import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import test from "node:test";
import { type Boundary, check } from "../scripts/check-engine-boundary.js";

const boundary: Boundary = {
  engine: ["engine"],
  desktop: ["main", "profiles", "updates"],
  known: {
    "engine -> updates::executable": {
      count: 2,
      reason: "Hooks call back into the app.",
    },
  },
};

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
