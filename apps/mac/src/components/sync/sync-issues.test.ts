import { expect, test } from "vitest";
import { isTerminalUploadError, writeError } from "./sync-issues.js";

test("a source refusal explains the next step without losing delivery status", () => {
  const refused = "403: Source context is unavailable";
  const message =
    "A linked item is missing or restricted. Check project permissions, then try again.";
  expect(isTerminalUploadError(refused)).toBe(true);
  expect(writeError(refused)).toBe(message);
  expect(writeError(new Error(refused).toString())).toBe(message);
  for (const prefix of [
    "Message sent. Live sharing didn’t start.",
    "Sharing stopped.",
  ]) {
    expect(writeError(`${prefix} ${refused}`)).toBe(`${prefix} ${message}`);
  }
  expect(writeError("403: Resource access denied")).toBe(
    "403: Resource access denied",
  );
});
