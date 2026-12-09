import assert from "node:assert/strict";
import {
  cpSync,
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
import {
  extract,
  mirrorProblems,
  mirrorReport,
  updateMirror,
} from "./cli-mirror.js";

const repository = fileURLToPath(new URL("..", import.meta.url));
const app = "apps/mac/src-tauri/src";

// A scratch copy of the lock and the app files it names, never the app.
function scratch(t: { after: (done: () => void) => void }) {
  const root = mkdtempSync(join(tmpdir(), "orka-cli-mirror-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const lock = readFileSync(join(repository, "cli/mirror.lock"), "utf8");
  mkdirSync(join(root, "cli"));
  writeFileSync(join(root, "cli/mirror.lock"), lock);
  for (const line of lock.split("\n")) {
    if (!line || line.startsWith("#")) continue;
    const file = line.split(" ")[0];
    mkdirSync(dirname(join(root, app, file)), { recursive: true });
    cpSync(join(repository, app, file), join(root, app, file));
  }
  const edit = (file: string, change: (text: string) => string) => {
    const path = join(root, app, file);
    writeFileSync(path, change(readFileSync(path, "utf8")));
  };
  return { root, edit };
}

void test("a changed app item fails the check until the lock is updated", (t) => {
  const { root, edit } = scratch(t);
  assert.deepEqual(mirrorProblems(root), []);

  // Reindenting isn't a change.
  edit("sources.rs", (text) => text.replaceAll("\n    ", "\n\t"));
  assert.deepEqual(mirrorProblems(root), []);

  edit("sources.rs", (text) =>
    text.replace(/(fn too_broad\([^{]*\{)/, '$1\n    let _ = "new";'),
  );
  edit("plans.rs", (text) => text.replace(/\bfn title\(/, "fn heading("));
  edit("plans.rs", (text) =>
    text.replace(/const MAX_SIZE: u64 = [\d_]+;/, "const MAX_SIZE: u64 = 1;"),
  );
  const problems = mirrorProblems(root);
  assert.deepEqual(problems, [
    "plans.rs MAX_SIZE",
    `plans.rs title: not found in ${app}/plans.rs`,
    "sources.rs too_broad",
  ]);
  assert.match(mirrorReport(problems), /bun scripts\/cli-mirror\.ts --update/);

  // A missing item can't be recorded; a changed one can.
  assert.throws(() => updateMirror(root), /title isn't in/);
  edit("plans.rs", (text) => text.replace(/\bfn heading\(/, "fn title("));
  updateMirror(root);
  assert.deepEqual(mirrorProblems(root), []);
});

void test("items end where their definitions end", () => {
  const text = [
    'const LIMIT: [&str; 2] = ["a;", "}"];',
    "",
    "#[cfg(unix)]",
    "fn pick(bytes: [u8; 4]) -> char {",
    "    // A } in a comment, /* and here */",
    "    let quote = '\"';",
    "    let brace = '}';",
    '    let raw = r#"}"#;',
    '    let text = "\\"}";',
    "    let _: Vec<&'static str> = vec![];",
    "    if bytes[0] == 0 { quote } else { brace }",
    "}",
    "",
    "#[cfg(not(unix))]",
    "fn pick(_: [u8; 4]) -> char {",
    "    'x'",
    "}",
    "",
    "impl Thing {",
    "    pub(crate) fn pick(&self) {}",
    "}",
    "",
    "fn after() {}",
  ].join("\n");
  assert.deepEqual(extract(text, "LIMIT"), [
    'const LIMIT: [&str; 2] = ["a;", "}"];',
  ]);
  const pick = extract(text, "pick");
  assert.equal(pick.length, 3);
  assert.ok(
    pick[0].startsWith("#[cfg(unix)]\nfn pick(") &&
      pick[0].endsWith("brace }\n}"),
  );
  assert.ok(
    pick[1].startsWith("#[cfg(not(unix))]\n") && pick[1].endsWith("'x'\n}"),
  );
  assert.deepEqual(extract(text, "Thing::pick"), [
    "    pub(crate) fn pick(&self) {}",
  ]);
  assert.deepEqual(extract(text, "missing"), []);
});
