import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";

export async function build() {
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
