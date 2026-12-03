import fc from "fast-check";
import { expect, test } from "vitest";
import {
  activityTime,
  rankedProjects,
  type DiscoveredProject,
} from "./model.js";

const MAX_DATE = 8_640_000_000_000_000;

const timestamp = fc.oneof(
  fc.constant(undefined),
  fc.integer({ min: 1, max: Date.now() + 86_400_000 }),
  fc.double({ noNaN: false }),
  fc.constantFrom(0, -1, MAX_DATE, MAX_DATE + 1, Number.MAX_SAFE_INTEGER),
);

const project = fc.record({
  path: fc.string({ minLength: 1, maxLength: 12 }),
  name: fc.string({ maxLength: 8 }),
  lastActiveAt: timestamp,
  relevance: fc.option(fc.integer({ min: -5, max: 100 }), { nil: undefined }),
  pendingChanges: fc.option(fc.nat(20), { nil: undefined }),
});

const projects = fc
  .uniqueArray(project, { selector: (p) => p.path, maxLength: 12 })
  .map((rows) =>
    rows.map((row): DiscoveredProject => ({
      ...row,
      displayPath: row.path,
      sources: ["codex"],
    })),
  );

// #238: a saved draft can hold activity outside the JavaScript Date range.
test("every activity time is a valid date and unknown activity sorts last", () => {
  fc.assert(
    fc.property(timestamp, (value) => {
      const time = activityTime(value);
      expect(Number.isNaN(new Date(time).getTime())).toBe(false);
      expect(time >= 0).toBe(true);
    }),
  );
});

// #125 and #238: discovery lists projects newest first, and the order is the
// same however the scan happened to return them.
test("ranking is newest first and independent of scan order", () => {
  fc.assert(
    fc.property(
      projects.chain((rows) =>
        fc.tuple(
          fc.constant(rows),
          fc.shuffledSubarray(rows, { minLength: rows.length }),
        ),
      ),
      ([rows, shuffled]) => {
        const ranked = rankedProjects(rows);
        expect(ranked.map((p) => p.path)).toEqual(
          rankedProjects(shuffled).map((p) => p.path),
        );
        expect(new Set(ranked)).toEqual(new Set(rows));
        for (let i = 1; i < ranked.length; i++) {
          expect(
            activityTime(ranked[i - 1].lastActiveAt),
          ).toBeGreaterThanOrEqual(activityTime(ranked[i].lastActiveAt));
        }
      },
    ),
  );
});
