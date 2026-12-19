// Run from the repository root with the installed stream CLI's absolute path.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdir, mkdtemp, realpath, rm, symlink } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { build } from "./build.mjs";
import { fixture } from "./fixture.mjs";

const binary = process.argv[2];
assert(
  binary && isAbsolute(binary),
  "Pass the absolute path to the stream CLI.",
);
const executable = await build();

void test("submit during a native reply, then continue in the original window", async () => {
  const root = await realpath(await mkdtemp("/tmp/peer-"));
  const local = await fixture();
  let child;
  try {
    const cwd = join(root, "workspace");
    const home = join(root, "home");
    const bin = join(home, ".local/bin");
    const env = {
      HOME: home,
      ORKA_TEST_HOME: home,
      TMPDIR: join(root, "tmp"),
      PATH: "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
      CLAUDE_CONFIG_DIR: join(home, "stream"),
      CODEX_HOME: join(home, "rpc"),
      ANTHROPIC_BASE_URL: local.origin,
    };
    for (const path of [
      cwd,
      bin,
      env.TMPDIR,
      env.CLAUDE_CONFIG_DIR,
      env.CODEX_HOME,
    ]) {
      await mkdir(path, { recursive: true });
    }
    await symlink(binary, join(bin, "claude"));
    child = spawn(
      executable,
      [
        "live_runtime::peer::tests::open_writer",
        "--exact",
        "--ignored",
        "--nocapture",
      ],
      { env, cwd, stdio: ["ignore", "pipe", "inherit"], timeout: 45000 },
    );
    const exited = once(child, "close").then(([code]) => assert.equal(code, 0));
    const lines = createInterface({ input: child.stdout });
    const exercise = async () => {
      const first = await local.request(0);
      for await (const line of lines) {
        if (line.includes("release native reply")) {
          assert.equal(first.closed, false);
          first.release();
          break;
        }
      }
      const second = await local.request(1);
      assert.match(
        JSON.stringify(second.input),
        /probe-native.*Reply-1.*probe-live/,
      );
      second.release();
      const third = await local.request(2);
      assert.match(
        JSON.stringify(third.input),
        /probe-live.*Reply-2.*probe-return/,
      );
      third.release();
    };
    await Promise.all([exited, exercise()]);
    assert.equal(local.requests.length, 3);
  } finally {
    if (child && child.exitCode === null && child.signalCode === null) {
      child.kill();
      await once(child, "close");
    }
    local.close();
    await rm(root, { recursive: true, force: true, maxRetries: 3 });
  }
});
