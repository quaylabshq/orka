// Run with: node --test "cli/npm/test/*.mjs"
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  binaryName,
  packageName,
  platforms,
} from "../thencee/lib/platform.mjs";

const npm = join(dirname(fileURLToPath(import.meta.url)), "..");
const version = readFileSync(join(npm, "..", "Cargo.toml"), "utf8").match(
  /^version = "([^"]+)"/m,
)[1];

// Fake binaries for every target, and a run of the assembly script.
function setup(t, skip = []) {
  const folder = mkdtempSync(join(tmpdir(), "thencee-assemble-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  for (const platform of platforms) {
    if (skip.includes(platform.name)) continue;
    const target = join(folder, "binaries", platform.target);
    mkdirSync(target, { recursive: true });
    writeFileSync(join(target, binaryName(platform.os)), platform.name);
  }
  const out = join(folder, "out");
  const assemble = (...args) =>
    spawnSync(
      process.execPath,
      [
        join(npm, "assemble.mjs"),
        ...args,
        "--binaries",
        join(folder, "binaries"),
        "--out",
        out,
      ],
      {
        encoding: "utf8",
        env: { ...process.env, GITHUB_REPOSITORY: "example/thencee-fork" },
      },
    );
  const read = (name) =>
    JSON.parse(readFileSync(join(out, name, "package.json"), "utf8"));
  return { out, assemble, read };
}

void test("packages pin every platform build to the same version", (t) => {
  const { out, assemble, read } = setup(t);
  const result = assemble(version);
  assert.equal(result.status, 0, result.stderr);

  const main = read("thencee");
  assert.equal(main.name, "thencee");
  assert.equal(main.version, version);
  assert.deepEqual(main.bin, { thencee: "bin/thencee.mjs" });
  assert.deepEqual(
    main.optionalDependencies,
    Object.fromEntries(
      platforms.map((platform) => [packageName(platform), version]),
    ),
  );
  assert.equal(
    main.repository.url,
    "git+https://github.com/example/thencee-fork.git",
  );
  for (const file of [
    "bin/thencee.mjs",
    "lib/platform.mjs",
    "README.md",
    "LICENSE",
  ])
    assert.ok(existsSync(join(out, "thencee", file)), file);

  for (const platform of platforms) {
    const folder = `cli-${platform.name}`;
    const manifest = read(folder);
    assert.equal(manifest.name, packageName(platform));
    assert.equal(manifest.version, version);
    assert.deepEqual(manifest.os, [platform.os]);
    assert.deepEqual(manifest.cpu, [platform.cpu]);
    assert.deepEqual(manifest.libc, platform.libc && [platform.libc]);
    assert.equal(manifest.bin, undefined);
    assert.equal(manifest.repository.url, main.repository.url);
    const binary = join(out, folder, "bin", binaryName(platform.os));
    assert.equal(readFileSync(binary, "utf8"), platform.name);
    if (process.platform !== "win32")
      assert.equal(statSync(binary).mode & 0o777, 0o755);
  }
  // Nothing runs at install time.
  for (const name of ["thencee", ...platforms.map((p) => `cli-${p.name}`)])
    assert.equal(read(name).scripts, undefined, name);
});

void test("the version must match the crate", (t) => {
  const { assemble } = setup(t);
  const result = assemble("99.0.0");
  assert.equal(result.status, 1);
  assert.match(result.stderr, /cli\/Cargo\.toml is at/);
  assert.match(assemble("v1").stderr, /isn't a version/);
});

void test("every platform binary is required", (t) => {
  const { assemble } = setup(t, ["win32-arm64-msvc"]);
  const result = assemble(version);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /missing .*aarch64-pc-windows-msvc/);
});
