import { describe, expect, it } from "vitest";
import {
  applyBatch,
  applyFailure,
  changeDetail,
  CHECK_LIMIT,
  listConnections,
  listOwnConnections,
  loadReview,
  outcomeSummary,
  revertBatches,
  revertEffects,
  revertProblem,
  revertRetryable,
  REVIEW_LIMIT,
  skipGroups,
  type RevertCall,
  type RevertConnection,
  type RevertItem,
} from "./connection-changes-model.js";

const resource = (n: number) =>
  `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const eligible = (n: number, extra: Partial<RevertItem> = {}): RevertItem => ({
  resourceId: resource(n),
  status: "eligible",
  kind: "memory",
  title: `Change ${n}`,
  expectedRevision: 2,
  targetRevision: 1,
  operation: "restore_revision",
  ...extra,
});
const skipped = (n: number): RevertItem => ({
  resourceId: resource(n),
  status: "skipped",
  reason: "edited_since",
  kind: "plan",
  title: `Change ${n}`,
  expectedRevision: 4,
});

/** A service that answers each request from `answer` and records it. */
function service(answer: (input: Record<string, unknown>) => unknown) {
  const requests: Record<string, unknown>[] = [];
  const call = (async (input: Record<string, unknown>) => {
    requests.push(input);
    const result = answer(input);
    if (result instanceof Error) throw result.message;
    return result;
  }) as RevertCall;
  return { call, requests };
}

/** Preview pages of 100 for each connection, from the items it has when asked. */
function livePages(itemsOf: (connectionId: string) => RevertItem[]) {
  return service((input) => {
    const items = itemsOf(input.connectionId as string);
    const start = input.afterResourceId
      ? items.findIndex((item) => item.resourceId === input.afterResourceId) + 1
      : 0;
    const page = items.slice(start, start + 100);
    return {
      items: page,
      nextAfterResourceId:
        start + 100 < items.length ? page.at(-1)!.resourceId : null,
    };
  });
}
const pages = (byConnection: Record<string, RevertItem[]>) =>
  livePages((connectionId) => byConnection[connectionId] ?? []);
const eligibleIn = <T extends { status: string }>(changes: T[]) =>
  changes.filter((change) => change.status === "eligible");

describe("connection changes", () => {
  it("reads every page of a project's connections", async () => {
    const first: RevertConnection = {
      connectionId: "a",
      authorId: "owner",
      revoked: false,
    };
    const second = { ...first, connectionId: "b", revoked: true };
    const { call, requests } = service((input) =>
      input.afterConnectionId
        ? { connections: [second], nextAfterConnectionId: null }
        : { connections: [first], nextAfterConnectionId: "a" },
    );
    expect(await listConnections(call, "project")).toEqual([first, second]);
    expect(requests).toEqual([
      { action: "list", projectId: "project" },
      { action: "list", projectId: "project", afterConnectionId: "a" },
    ]);
    await expect(
      listConnections(service(() => ({})).call, "project"),
    ).rejects.toThrow("The service returned an invalid connection list.");
  });

  it("lists past a thousand connections and stops on a cursor that doesn't move", async () => {
    const all: RevertConnection[] = Array.from({ length: 1_050 }, (_, n) => ({
      connectionId: resource(n),
      authorId: "owner",
      revoked: false,
    }));
    const { call, requests } = service((input) => {
      const start = input.afterConnectionId
        ? all.findIndex(
            (connection) => connection.connectionId === input.afterConnectionId,
          ) + 1
        : 0;
      const page = all.slice(start, start + 100);
      return {
        connections: page,
        nextAfterConnectionId:
          start + 100 < all.length ? page.at(-1)!.connectionId : null,
      };
    });
    expect(await listConnections(call, "project")).toEqual(all);
    expect(requests).toHaveLength(11);
    const [first] = all;
    const stuck = service(() => ({
      connections: [first],
      nextAfterConnectionId: first.connectionId,
    }));
    await expect(listConnections(stuck.call, "project")).rejects.toThrow(
      "The service returned an invalid connection list.",
    );
    expect(stuck.requests).toHaveLength(2);
  });

  it("lists only this account's connections and leaves out projects it lost", async () => {
    const { call } = service((input) => {
      if (input.projectId === "gone") return new Error("403: Not a member");
      return {
        connections:
          input.projectId === "one"
            ? [
                {
                  connectionId: "cursor",
                  authorId: "OWNER",
                  revoked: false,
                  client: "Cursor",
                },
                // An Owner sees other members' connections, which Settings → Connections leaves to project settings.
                {
                  connectionId: "theirs",
                  authorId: "member",
                  revoked: false,
                  client: "Cursor",
                },
                {
                  connectionId: "old",
                  authorId: "owner",
                  revoked: true,
                  client: "Claude",
                },
              ]
            : [
                {
                  connectionId: "cursor",
                  authorId: "owner",
                  revoked: false,
                  client: "Cursor",
                },
              ],
        nextAfterConnectionId: null,
      };
    });
    const own = await listOwnConnections(call, ["one", "gone", "two"], "owner");
    expect(
      own.map(({ connectionId, projectIds, revoked }) => ({
        connectionId,
        projectIds,
        revoked,
      })),
    ).toEqual([
      { connectionId: "cursor", projectIds: ["one", "two"], revoked: false },
      { connectionId: "old", projectIds: ["one"], revoked: true },
    ]);
    // Other failures still reach Settings.
    await expect(
      listOwnConnections(
        service(() => new Error("Service unavailable")).call,
        ["one"],
        "owner",
      ),
    ).rejects.toBe("Service unavailable");
  });

  it("reviews each connection's changes in order, a page of each connection in turn", async () => {
    const { call, requests } = pages({
      cursor: Array.from({ length: 120 }, (_, n) =>
        n % 3 ? eligible(n) : skipped(n),
      ),
      cli: [eligible(500, { operation: "remove_creation", targetRevision: 0 })],
    });
    const review = await loadReview(call, [
      { projectId: "one", connectionId: "cursor" },
      { projectId: "one", connectionId: "cli" },
    ]);
    expect(review.more).toBe(false);
    expect(review.changes).toHaveLength(121);
    expect(review.changes.at(-1)).toMatchObject({
      connectionId: "cli",
      key: `one/cli/${resource(500)}`,
    });
    expect(requests).toEqual([
      { action: "preview", projectId: "one", connectionId: "cursor" },
      { action: "preview", projectId: "one", connectionId: "cli" },
      {
        action: "preview",
        projectId: "one",
        connectionId: "cursor",
        afterResourceId: resource(99),
      },
    ]);
  });

  it("stops at 500 changes that can be reverted and says more remain", async () => {
    const items = [
      ...Array.from({ length: 150 }, (_, n) => skipped(n)),
      ...Array.from({ length: 600 }, (_, n) => eligible(1000 + n)),
    ];
    const review = await loadReview(pages({ cursor: items }).call, [
      { projectId: "one", connectionId: "cursor" },
    ]);
    expect(review.more).toBe(true);
    expect(
      review.changes.filter((change) => change.status === "eligible"),
    ).toHaveLength(REVIEW_LIMIT);
    // Skipped changes before the limit stay listed.
    expect(
      review.changes.filter((change) => change.status === "skipped"),
    ).toHaveLength(150);

    const exact = await loadReview(
      pages({
        cursor: Array.from({ length: REVIEW_LIMIT }, (_, n) => eligible(n)),
      }).call,
      [{ projectId: "one", connectionId: "cursor" }],
    );
    expect(exact.more).toBe(false);
  });

  it("keeps reaching the rest of a connection's changes, round after round", async () => {
    const reverted = new Set<string>();
    // A reverted change's revert is now its latest edit, so the service skips it.
    const { call } = livePages(() =>
      Array.from({ length: 2_600 }, (_, n) =>
        reverted.has(resource(n)) ? skipped(n) : eligible(n),
      ),
    );
    const offered: number[] = [];
    let more = true;
    for (let round = 0; round < 8 && offered.at(-1) !== 0; round++) {
      const review = await loadReview(call, [
        { projectId: "one", connectionId: "cursor" },
      ]);
      const ready = eligibleIn(review.changes);
      offered.push(ready.length);
      more = review.more;
      for (const change of ready) reverted.add(change.resourceId);
    }
    expect(offered).toEqual([500, 500, 500, 500, 500, 100, 0]);
    expect(more).toBe(false);
  });

  it("reviews every connection, however many skips another one has", async () => {
    const { call } = pages({
      cursor: [
        ...Array.from({ length: 2_000 }, (_, n) => skipped(n)),
        ...Array.from({ length: 600 }, (_, n) => eligible(10_000 + n)),
      ],
      cli: Array.from({ length: 10 }, (_, n) => eligible(20_000 + n)),
    });
    const review = await loadReview(call, [
      { projectId: "one", connectionId: "cursor" },
      { projectId: "one", connectionId: "cli" },
    ]);
    const ready = eligibleIn(review.changes);
    expect(ready).toHaveLength(REVIEW_LIMIT);
    expect(
      ready.filter((change) => change.connectionId === "cli"),
    ).toHaveLength(10);
    expect(review.more).toBe(true);
  });

  it("checks at most 10,000 changes of each connection, and says when it stopped", async () => {
    const { call, requests } = pages({
      cursor: [
        ...Array.from({ length: CHECK_LIMIT + 50 }, (_, n) => skipped(n)),
        eligible(99_999),
      ],
      cli: [eligible(5)],
    });
    const review = await loadReview(call, [
      { projectId: "one", connectionId: "cursor" },
      { projectId: "one", connectionId: "cli" },
    ]);
    expect(CHECK_LIMIT).toBe(10_000);
    expect(
      requests.filter((request) => request.connectionId === "cursor"),
    ).toHaveLength(CHECK_LIMIT / 100);
    expect(review).toMatchObject({ more: false, unchecked: true });
    expect(
      eligibleIn(review.changes).map((change) => change.connectionId),
    ).toEqual(["cli"]);
  });

  it("leaves out a project that refuses the preview, unless every one does", async () => {
    const refused = "403: not_member: Project access denied";
    const live = livePages((connectionId) =>
      connectionId === "cursor"
        ? [eligible(1), eligible(2)]
        : Array.from({ length: 150 }, (_, n) => eligible(10 + n)),
    );
    let gone = false;
    const { call } = service((input) => {
      if (input.projectId === "two" && (gone || input.afterResourceId))
        return new Error(refused);
      gone ||= input.projectId === "two";
      return live.call(input);
    });
    const review = await loadReview(call, [
      { projectId: "two", connectionId: "website" },
      { projectId: "one", connectionId: "cursor" },
    ]);
    // Project two answered once, then refused: none of its changes stay.
    expect(review.changes.map((change) => change.projectId)).toEqual([
      "one",
      "one",
    ]);
    await expect(
      loadReview(service(() => new Error(refused)).call, [
        { projectId: "one", connectionId: "cursor" },
        { projectId: "two", connectionId: "cursor" },
      ]),
    ).rejects.toBe(refused);
    await expect(
      loadReview(service(() => new Error("503: Service unavailable")).call, [
        { projectId: "one", connectionId: "cursor" },
      ]),
    ).rejects.toBe("503: Service unavailable");
  });

  it("lists the first few skipped changes of each reason and counts the rest", () => {
    const changes = [
      ...Array.from({ length: 2_000 }, (_, n) => skipped(n)),
      { ...skipped(5_000), reason: "open_conflict" as const },
      eligible(6_000),
    ].map((item) => ({
      ...item,
      projectId: "one",
      connectionId: "cursor",
      key: item.resourceId,
    }));
    expect(
      skipGroups(changes).map(({ detail, listed, more }) => [
        detail,
        listed.map((change) => change.title),
        more,
      ]),
    ).toEqual([
      ["Edited since this change", ["Change 0", "Change 1", "Change 2"], 1_997],
      ["Resolve the open conflict before reverting", ["Change 5000"], 0],
    ]);
  });

  it("reverts at most 100 changes per request, one connection and project at a time", async () => {
    const review = await loadReview(
      pages({
        cursor: Array.from({ length: 150 }, (_, n) => eligible(n)),
        cli: [eligible(900), skipped(901)],
      }).call,
      [
        { projectId: "one", connectionId: "cursor" },
        { projectId: "one", connectionId: "cli" },
      ],
    );
    let id = 0;
    const batches = revertBatches(review.changes, () => `request-${++id}`);
    expect(
      batches.map(({ connectionId, requestId, items }) => [
        connectionId,
        requestId,
        items.length,
      ]),
    ).toEqual([
      ["cursor", "request-1", 100],
      ["cursor", "request-2", 50],
      ["cli", "request-3", 1],
    ]);
    expect(batches[2].items).toEqual([
      { resourceId: resource(900), expectedRevision: 2 },
    ]);

    const { call, requests } = service(() => ({
      items: [{ resourceId: resource(900), status: "reverted", revision: 3 }],
    }));
    await applyBatch(call, batches[2]);
    expect(requests).toEqual([
      {
        action: "apply",
        projectId: "one",
        connectionId: "cli",
        requestId: "request-3",
        items: [{ resourceId: resource(900), expectedRevision: 2 }],
      },
    ]);
  });

  it("describes restore, delete and skip in the Dashboard's words", () => {
    expect(changeDetail(eligible(1))).toBe("Restore revision 1");
    expect(changeDetail(eligible(1, { operation: "remove_creation" }))).toBe(
      "Remove the created item",
    );
    expect(changeDetail(eligible(1, { operation: "restore_deletion" }))).toBe(
      "Restore the deleted item",
    );
    // Another of the same person's connections may be the editor, so it doesn't say who.
    expect(changeDetail(skipped(1))).toBe("Edited since this change");
    expect(changeDetail({ ...skipped(1), reason: "open_conflict" })).toBe(
      "Resolve the open conflict before reverting",
    );
    expect(changeDetail({ ...eligible(1), status: "reverted" })).toBe(
      "Reverted",
    );
    const chosen = [
      eligible(1),
      eligible(2),
      eligible(3, { operation: "remove_creation" }),
      eligible(4, { operation: "restore_deletion" }),
    ].map((item) => ({
      ...item,
      projectId: "one",
      connectionId: "cursor",
      key: item.resourceId,
    }));
    expect(revertEffects(chosen)).toEqual([
      "2 items go back to an earlier version",
      "1 item the connection created is removed",
      "1 deleted item is restored",
    ]);
    expect(
      outcomeSummary([
        { resourceId: "a", status: "reverted" },
        { resourceId: "b", status: "skipped", reason: "edited_since" },
      ]),
    ).toBe("1 reverted · 1 skipped");
  });

  it("explains a stopped revert and when trying again is safe", () => {
    // Trying again offers the rest, so the message doesn't count them again.
    expect(applyFailure("The service didn’t answer", 100, 150)).toBe(
      "Couldn’t confirm the revert: The service didn’t answer. Try again. Changes already reverted aren’t reverted twice.",
    );
    expect(applyFailure("403: Project access denied.", 0, 2)).toBe(
      "You can no longer revert these changes: Project access denied.",
    );
    // The native client keeps the service's access code after the status.
    expect(
      applyFailure("403: not_member: Project access denied", 100, 150),
    ).toBe(
      "You can no longer revert these changes: Project access denied. It stopped with 50 changes left.",
    );
    expect(revertProblem("404: project_deleted: Project not found")).toBe(
      "Project not found",
    );
    // Settings has to reopen, so trying again here can't help.
    expect(
      applyFailure("Account or service changed. Reopen Settings.", 0, 2),
    ).toBe(
      "Couldn’t confirm the revert: Account or service changed. Reopen Settings.",
    );
    expect(
      [
        "503: Service unavailable",
        "The service didn’t answer",
        "403: not_member: Project access denied",
        "404: Not found",
        "Account or service changed. Reopen Settings.",
      ].map(revertRetryable),
    ).toEqual([true, true, false, false, false]);
  });
});
