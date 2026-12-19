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
import { fixture } from "./fixture.mjs";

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

function userInputs(entry) {
  return entry.input
    .filter((message) => message.role === "user")
    .flatMap((message) =>
      typeof message.content === "string"
        ? [message.content]
        : message.content
            .map((block) => block.text)
            .filter((text) => text && !text.startsWith("[Image: source: ")),
    );
}

function imageCount(entry) {
  return entry.input
    .filter((message) => message.role === "user")
    .flatMap((message) => message.content)
    .filter((block) =>
      block.type === "input_image"
        ? block.image_url?.startsWith("data:image/jpeg;base64,/9j/")
        : block.type === "image" &&
          block.source?.type === "base64" &&
          block.source.media_type === "image/jpeg" &&
          block.source.data.startsWith("/9j/"),
    ).length;
}

async function exercise(local, streaming) {
  const first = await local.request(0);
  assert(first.tools.includes(streaming ? "Edit" : "exec_command"));
  assert.equal(userInputs(first).at(-1), "probe-one");
  assert.equal(imageCount(first), 1);
  const second = await local.request(1);
  assert.equal(userInputs(second).at(-1), "probe-two");
  assert.equal(imageCount(second), 3);
  assert.match(JSON.stringify(second.input), /probe-one.*probe-two/);
  await first.untilClosed();
  second.release();
  const interrupted = await local.request(2);
  const read = await local.request(3);
  await interrupted.untilClosed();
  read.release();
  const edit = await local.request(4);
  assert.match(JSON.stringify(edit.input), /fixture-body/);
  edit.release();
  (await local.request(5)).release();
  const resumed = await local.request(6);
  assert.match(JSON.stringify(resumed.input), /probe-one.*probe-after/);
  resumed.release();
  const parent = await local.request(7);
  const branch = await local.request(8);
  assert.equal(parent.closed, false);
  assert.match(
    JSON.stringify(branch.input),
    /probe-after.*Reply-7.*probe-branch/,
  );
  assert.doesNotMatch(JSON.stringify(branch.input), /Reply-8/);
  branch.release();
  parent.release();
  const continued = await local.request(9);
  assert.match(
    JSON.stringify(continued.input),
    /probe-running.*Reply-8.*probe-original-next/,
  );
  assert.doesNotMatch(JSON.stringify(continued.input), /probe-branch|Reply-9/);
  continued.release();
}

const executable = await build();
for (const [tool, binary] of Object.entries(binaries)) {
  for (const access of ["normal", "full"]) {
    void test(
      tool + " isolated adapter with " + access + " access",
      async () => {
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
            TEST_ACCESS: access,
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
          local.options.steps = {
            3: { readFile: file },
            4: { editFile: file, requestAccess: access === "normal" },
          };
          if (access === "full") {
            await writeFile(
              join(env.CLAUDE_CONFIG_DIR, "settings.json"),
              JSON.stringify({
                permissions: { defaultMode: "bypassPermissions" },
              }),
            );
          }
          await writeFile(
            join(env.CODEX_HOME, "config.toml"),
            `model_provider = "fixture"
model = "gpt-5.4"
sandbox_mode = "${access === "normal" ? "read-only" : "danger-full-access"}"
approval_policy = "${access === "normal" ? "on-request" : "never"}"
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
          await Promise.all([result, exercise(local, tool === "claude")]);
        } finally {
          if (child && child.exitCode === null && child.signalCode === null) {
            child.kill();
            await once(child, "close");
          }
          local.close();
          await rm(root, { recursive: true, force: true, maxRetries: 3 });
        }
      },
    );
  }
}
