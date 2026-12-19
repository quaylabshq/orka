// Exercise both live clients against one installed server and disposable profile.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import {
  mkdir,
  mkdtemp,
  realpath,
  rm,
  stat,
  symlink,
  watch,
  writeFile,
} from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { test } from "node:test";
import { build } from "./build.mjs";
import { fixture } from "./fixture.mjs";

const binary = process.argv[2];
assert(binary && isAbsolute(binary), "Pass the absolute app-server CLI path.");
const executable = await build();

async function exercise(local) {
  const first = await local.request(0);
  assert.match(JSON.stringify(first.input), /probe-one/);
  const steer = await local.request(1);
  await first.untilClosed();
  assert.match(JSON.stringify(steer.input), /probe-one.*probe-steer/);
  steer.release();
  const review = await local.request(2);
  assert.match(JSON.stringify(review.input), /Reply-2.*probe-review/);
  assert.match(JSON.stringify(review.input), /data:image\/jpeg;base64,/);
  review.release();
  (await local.request(3)).release();
  const native = await local.request(4);
  assert.match(
    JSON.stringify(native.input),
    /probe-review.*Reply-4.*probe-from-original/,
  );
  native.release();
  const detached = await local.request(5);
  assert.match(
    JSON.stringify(detached.input),
    /probe-from-original.*Reply-5.*probe-after-detach/,
  );
  detached.release();
}

async function ready(directory) {
  const socket = join(directory, "app-server-control.sock");
  for await (const event of watch(directory, {
    signal: AbortSignal.timeout(10000),
  })) {
    if (
      event.filename === "app-server-control.sock" &&
      (await stat(socket)).isSocket()
    )
      return;
  }
  throw new Error("Local server did not become ready");
}

async function run(name, mode, exercise) {
  const root = await realpath(await mkdtemp("/tmp/room-"));
  const cwd = join(root, "workspace");
  const home = join(root, "home");
  const bin = join(home, ".local/bin");
  const env = {
    HOME: home,
    TMPDIR: join(root, "tmp"),
    PATH: "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
    ORKA_TEST_HOME: home,
    TEST_SERVER: mode,
    CODEX_HOME: join(home, "rpc"),
    CLAUDE_CONFIG_DIR: join(home, "stream"),
  };
  const dir = join(env.CODEX_HOME, "app-server-control");
  const local = await fixture();
  let server, client;
  try {
    for (const path of [cwd, bin, env.TMPDIR, dir, env.CLAUDE_CONFIG_DIR])
      await mkdir(path, { recursive: true, mode: 0o700 });
    await symlink(binary, join(bin, "codex"));
    const file = join(cwd, "fixture.txt");
    await writeFile(file, "fixture-body");
    if (name === "exercise_shared_thread")
      local.options.steps = { 2: { editFile: file, requestAccess: true } };
    if (mode === "finished")
      local.options.steps = { 3: { editFile: file, requestAccess: true } };
    await writeFile(
      join(env.CODEX_HOME, "config.toml"),
      `model_provider = "fixture"
model = "gpt-5.4"
sandbox_mode = "${mode === "stopped" ? "danger-full-access" : "read-only"}"
approval_policy = "${mode === "stopped" ? "never" : "on-request"}"
check_for_update_on_startup = false
[model_providers.fixture]
name = "Local fixture"
base_url = "${local.origin}/v1"
wire_api = "responses"
supports_websockets = false
request_max_retries = 0
stream_max_retries = 0
[analytics]
enabled = false
`,
    );
    if (name !== "exercise_private_continue") {
      const started = ready(dir);
      const args = ["app-server", "--listen", "unix://"];
      if (mode === "restricted") {
        args.push("-c", "notify=[]");
        for (const feature of ["hooks", "plugins", "apps", "computer_use"])
          args.push("--disable", feature);
      }
      server = spawn(binary, args, {
        env,
        cwd,
        stdio: "inherit",
        timeout: 50000,
      });
      await started;
    }
    client = spawn(
      executable,
      [
        "live_runtime::app_server::shared::exercise::" + name,
        "--ignored",
        "--exact",
        "--nocapture",
      ],
      { env, cwd, stdio: "inherit", timeout: 40000 },
    );
    const result = once(client, "close").then(([code]) =>
      assert.equal(code, 0, "Native control failed"),
    );
    await Promise.all([result, exercise(local, cwd)]);
  } finally {
    for (const process of [client, server]) {
      if (process && process.exitCode === null && process.signalCode === null) {
        const closed = once(process, "close");
        process.kill();
        const timer = setTimeout(() => process.kill("SIGKILL"), 2000);
        await closed;
        clearTimeout(timer);
      }
    }
    local.close();
    await rm(root, { recursive: true, force: true, maxRetries: 3 });
  }
}

void test("original and Live clients share the active native thread", async () => {
  await run("exercise_shared_thread", "default", exercise);
});

for (const mode of ["restricted", "default"]) {
  void test("new Live session on " + mode + " server", async () => {
    await run("exercise_shared_start", mode, async (local) => {
      const first = await local.request(0);
      assert.match(JSON.stringify(first.input), /probe-live-start/);
      first.release();
      if (mode === "restricted") {
        const second = await local.request(1);
        assert.match(
          JSON.stringify(second.input),
          /probe-live-start.*Reply-1.*probe-native-follow/,
        );
        second.release();
        const interrupted = await local.request(2);
        assert.match(JSON.stringify(interrupted.input), /probe-native-stop/);
        await interrupted.untilClosed();
        const resumed = await local.request(3);
        assert.match(
          JSON.stringify(resumed.input),
          /probe-native-follow.*probe-after-stop/,
        );
        resumed.release();
      }
    });
  });
}

void test("an interrupted private thread starts its exact pending input on release", async () => {
  await run("exercise_private_release", "default", async (local) => {
    const first = await local.request(0);
    await first.untilClosed();
    const followup = await local.request(1);
    assert.match(JSON.stringify(followup.input), /before-stop.*after-stop/);
    assert.match(JSON.stringify(followup.input), /data:image\/jpeg;base64,/);
    followup.release();
  });
});

for (const mode of ["after", "during"]) {
  void test(
    "move " + mode + " a reply continues in place with both clients open",
    async () => {
      await run("exercise_moved_stop", mode, async (local) => {
        const stopped = await local.request(0);
        await stopped.untilClosed();
        const resumed = await local.request(1);
        assert.match(
          JSON.stringify(resumed.input),
          /probe-before-move.*probe-after-move/,
        );
        resumed.release();
        const original = await local.request(2);
        assert.match(
          JSON.stringify(original.input),
          /probe-after-move.*Reply-2.*probe-back-in-place/,
        );
        original.release();
        await (await local.request(3)).untilClosed();
        const next = await local.request(4);
        const history = JSON.stringify(next.input);
        assert.match(
          history,
          /probe-back-in-place.*Reply-3.*probe-stop-here.*probe-immediate/,
        );
        assert.equal(history.match(/probe-immediate/g)?.length, 1);
        next.release();
      });
    },
  );
}
for (const mode of ["active", "stopped", "finished", "finishing"]) {
  void test(
    "continue from a private " + mode + " turn without a shared server",
    async () => {
      await run("exercise_private_continue", mode, async (local) => {
        const first = await local.request(0);
        if (mode === "finished") first.release();
        if (mode === "stopped") await first.untilClosed();
        const next = await local.request(1);
        if (mode === "finishing") first.release();
        if (mode === "active") await first.untilClosed();
        const input = JSON.stringify(next.input);
        assert.match(input, /probe-private.*probe-controlled/);
        if (mode === "finished") assert.match(input, /Reply-1/);
        else assert.doesNotMatch(input, /Reply-1/);
        assert.match(input, /data:image\/jpeg;base64,/);
        await next.untilClosed();
        const resumed = await local.request(2);
        const history = JSON.stringify(resumed.input);
        assert.match(
          history,
          /probe-private.*probe-controlled.*probe-immediate/,
        );
        assert.equal(history.match(/probe-immediate/g)?.length, 1);
        resumed.release();
        if (mode === "finished") {
          const review = await local.request(3);
          assert.match(JSON.stringify(review.input), /probe-review/);
          review.release();
          (await local.request(4)).release();
        }
      });
    },
  );
}
