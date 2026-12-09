import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { consumerHandoffNotice } from "../apps/mac/src/components/access/knowledge-roles.js";

await test("a refused project handoff gives a consumer the dialog's own reason", () => {
  // The dialog explains the disabled restriction with this text, and the
  // native command returns it when the service refuses a consumer's handoff.
  const handoffs = readFileSync(
    new URL("../apps/mac/src-tauri/src/handoffs.rs", import.meta.url),
    "utf8",
  );
  const native =
    /pub\(crate\) const CONSUMER_PROJECT_HANDOFF: &str =\s*"([^"]+)";/.exec(
      handoffs,
    );
  assert.ok(native, "handoffs.rs must define CONSUMER_PROJECT_HANDOFF");
  assert.equal(native[1], consumerHandoffNotice);
});
