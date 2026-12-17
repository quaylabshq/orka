// Exercise the Rust adapters against installed executables and loopback inference.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import {
  mkdir,
  mkdtemp,
  realpath,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fixture, waitFor } from "./fixture.mjs";

const binaries = { codex: process.argv[2], claude: process.argv[3] };
for (const path of Object.values(binaries)) {
  assert(
    path && isAbsolute(path),
    "Pass two absolute CLI paths. See adapters.md.",
  );
}

async function build() {
  const child = spawn(
    "cargo",
    [
      "test",
      "--manifest-path",
      "apps/mac/src-tauri/Cargo.toml",
      "--locked",
      "--no-run",
      "--message-format=json",
    ],
    { stdio: ["ignore", "pipe", "inherit"] },
  );
  const exited = once(child, "close");
  let executable;
  for await (const line of createInterface({ input: child.stdout })) {
    const output = JSON.parse(line);
    if (output.reason === "compiler-message") {
      process.stderr.write(output.message.rendered);
    }
    if (
      output.profile?.test &&
      output.target.name === "portable-workspace-mac"
    ) {
      executable = output.executable;
    }
  }
  assert.equal((await exited)[0], 0, "Native tests did not compile");
  assert(executable, "Missing test executable");
  return executable;
}

async function exercise(local, file, streaming) {
  const first = await local.request(0);
  const tools = streaming
    ? ["Read", "Edit"]
    : ["read_project_file", "edit_project_file", "message_user"];
  assert.deepEqual(first.tools.toSorted(), tools.toSorted());
  const second = await local.request(1);
  assert.match(JSON.stringify(second.input), /probe-one.*probe-two/);
  await waitFor(() => first.closed, "redirected stream closing");
  second.release();
  const interrupted = await local.request(2);
  local.options.readFile = file;
  const read = await local.request(3);
  await waitFor(() => interrupted.closed, "interrupted stream closing");
  local.options.editFile = file;
  read.release();
  const edit = await local.request(4);
  assert.match(JSON.stringify(edit.input), /fixture-body/);
  edit.release();
  (await local.request(5)).release();
  const resumed = await local.request(6);
  assert.match(JSON.stringify(resumed.input), /probe-one.*probe-after/);
  resumed.release();
}

const executable = await build();
for (const [tool, binary] of Object.entries(binaries)) {
  void test(tool + " isolated adapter", async () => {
    const root = await realpath(await mkdtemp("/tmp/room-"));
    const local = await fixture();
    let child;
    try {
      const cwd = join(root, "workspace");
      const home = join(root, "home");
      const bin = join(home, ".local/bin");
      const env = {
        HOME: home,
        TMPDIR: join(root, "tmp"),
        PATH: "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
        ORKA_TEST_HOME: home,
        TEST_PROVIDER: tool,
        CODEX_HOME: join(home, "rpc"),
        CLAUDE_CONFIG_DIR: join(home, "stream"),
        ANTHROPIC_BASE_URL: local.origin,
        ANTHROPIC_API_KEY: "local-fixture",
      };
      for (const path of [
        cwd,
        bin,
        env.TMPDIR,
        env.CODEX_HOME,
        env.CLAUDE_CONFIG_DIR,
      ]) {
        await mkdir(path, { recursive: true });
      }
      await symlink(binary, join(bin, tool));
      const file = join(cwd, "fixture.txt");
      await writeFile(file, "fixture-body");
      await writeFile(
        join(env.CODEX_HOME, "config.toml"),
        `model_provider = "fixture"
model = "gpt-5.4"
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
[mcp_servers.unused]
command = "disabled-fixture-integration"
`,
      );
      child = spawn(
        executable,
        [
          "live_runtime::tests::exercise_local_adapters",
          "--ignored",
          "--exact",
        ],
        { env, cwd, stdio: "inherit", timeout: 60000 },
      );
      const result = once(child, "close").then(([code]) => {
        assert.equal(code, 0, "Native adapter test failed");
      });
      await Promise.all([result, exercise(local, file, tool === "claude")]);
    } finally {
      if (child && child.exitCode === null && child.signalCode === null) {
        child.kill();
        await once(child, "close");
      }
      local.close();
      await rm(root, { recursive: true, force: true, maxRetries: 3 });
    }
  });
}
