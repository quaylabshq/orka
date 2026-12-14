#!/usr/bin/env node
// Runs the thencee binary from the platform package npm installed.
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { constants } from "node:os";
import { detectLibc, fullPackageName, locate } from "../lib/platform.mjs";

const require = createRequire(import.meta.url);
const found = locate({
  os: process.platform,
  cpu: process.arch,
  libc: detectLibc(),
  resolve: require.resolve,
  full: require("../package.json").name === fullPackageName,
});
if (found.error) {
  console.error(`thencee: ${found.error}`);
  process.exit(1);
}

const child = spawn(found.binary, process.argv.slice(2), { stdio: "inherit" });
// The terminal signals the whole process group; a signal sent to this
// process alone is passed on so the binary can stop the same way.
const forwarded = ["SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT", "SIGBREAK"];
const forward = (signal) => child.kill(signal);
for (const signal of forwarded) {
  try {
    process.on(signal, forward);
  } catch {
    // Not every platform has every signal.
  }
}
child.on("error", (error) => {
  console.error(`thencee: couldn't start ${found.binary}: ${error.message}`);
  process.exit(1);
});
child.on("exit", (code, signal) => {
  if (signal) {
    // Stop with the same signal so callers see how the binary ended.
    for (const name of forwarded) process.removeListener(name, forward);
    process.kill(process.pid, signal);
    process.exit(128 + (constants.signals[signal] ?? 0));
  }
  process.exit(code ?? 1);
});
