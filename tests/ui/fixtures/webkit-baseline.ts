import type { Page } from "@playwright/test";

export function removeNewerApis(page: Page, bridgeUsesStructuredClone = false) {
  return page.addInitScript((bridgeUsesStructuredClone) => {
    const newerApis = [
      [Object, "hasOwn"],
      [Object, "groupBy"],
      [Map, "groupBy"],
      [Array, "fromAsync"],
      [Promise, "withResolvers"],
      [Crypto.prototype, "randomUUID"],
      [Array.prototype, "at"],
      [String.prototype, "at"],
      [Array.prototype, "findLast"],
      [Array.prototype, "findLastIndex"],
      [Array.prototype, "toSorted"],
      [Array.prototype, "toReversed"],
      [Array.prototype, "toSpliced"],
    ] as const;
    for (const [owner, name] of newerApis) Reflect.deleteProperty(owner, name);
    if (!bridgeUsesStructuredClone) {
      Reflect.deleteProperty(globalThis, "structuredClone");
    }
  }, bridgeUsesStructuredClone);
}
