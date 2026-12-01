import { test, expect } from "@playwright/test";
import { startupFixture } from "./fixtures/startup.js";

test("startup reaches the welcome screen without APIs newer than the macOS 12.0 WebKit", async ({
  page,
}) => {
  await page.addInitScript(() => {
    for (const [owner, name] of [
      [Object, "hasOwn"],
      [Object, "groupBy"],
      [Promise, "withResolvers"],
      [Array.prototype, "at"],
      [String.prototype, "at"],
      [Array.prototype, "findLast"],
      [Array.prototype, "findLastIndex"],
      [Array.prototype, "toSorted"],
      [Array.prototype, "toReversed"],
      [Array.prototype, "toSpliced"],
      [globalThis, "structuredClone"],
    ] as const)
      Reflect.deleteProperty(owner, name);
  });
  await startupFixture(page);
  expect(await page.evaluate(() => typeof [].at)).toBe("undefined");
  await expect(
    page.getByRole("button", { name: "Sign In", exact: true }),
  ).toBeEnabled();
  await expect(
    page.getByRole("heading", { name: "Get started with Orka" }),
  ).toBeVisible();
});
