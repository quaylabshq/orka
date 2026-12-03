import fc from "fast-check";
import { afterEach, expect, test, vi } from "vitest";
import { createRequestId } from "./request-id.js";

const UUID_V4 =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

afterEach(() => {
  vi.restoreAllMocks();
});

// #265: macOS 12.0 WebKit has no crypto.randomUUID, so every random byte
// sequence has to become a UUID v4 the native side accepts.
test("any random bytes become a well-formed UUID v4", () => {
  fc.assert(
    fc.property(fc.uint8Array({ minLength: 16, maxLength: 16 }), (bytes) => {
      vi.spyOn(crypto, "getRandomValues").mockImplementation((target) => {
        (target as Uint8Array).set(bytes);
        return target;
      });
      const id = createRequestId();
      expect(id).toMatch(UUID_V4);
      const random = id.replaceAll("-", "");
      const expected = Array.from(bytes, (b) =>
        b.toString(16).padStart(2, "0"),
      ).join("");
      // Only the version and variant bits differ from the random bytes.
      for (const [index, char] of [...random].entries()) {
        if (index !== 12 && index !== 16) expect(char).toBe(expected[index]);
      }
    }),
  );
});

// #253 and #265: the Object.hasOwn fallback answers exactly like the native
// method for any object and key.
test("the Object.hasOwn fallback matches the native method", async () => {
  const native = Object.hasOwn;
  Reflect.deleteProperty(Object, "hasOwn");
  try {
    vi.resetModules();
    await import("./webkit-compat.js");
    const fallback = Object.hasOwn;
    expect(fallback).not.toBe(native);
    const key = fc.oneof(
      fc.string({ maxLength: 4 }),
      fc.constantFrom("toString", "__proto__", "constructor", "length", "0"),
      fc.integer({ min: -1, max: 3 }),
    );
    fc.assert(
      fc.property(
        fc.oneof(
          fc.object(),
          fc.array(fc.anything()),
          fc.dictionary(fc.string(), fc.nat()),
        ),
        key,
        (object, name) => {
          expect(fallback(object, name)).toBe(native(object, name));
        },
      ),
    );
  } finally {
    Object.defineProperty(Object, "hasOwn", {
      value: native,
      configurable: true,
      writable: true,
    });
  }
});
