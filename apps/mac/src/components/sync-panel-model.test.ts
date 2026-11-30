import type { Resource, ReviewRequest } from "@portable/protocol";
import { describe, expect, test } from "vitest";
import type { Snapshot, SyncQueueEntry } from "../types.js";
import {
  presentNow,
  resolveSyncPanel,
  type SyncPanelInput,
} from "./sync-panel-model.js";
import { lastSyncLabel, queueStateLabel } from "./sync-queue.js";

const now = Date.parse("2026-11-20T12:00:00Z");
const minutes = (n: number) => new Date(now + n * 60_000).toISOString();

const base: Snapshot = {
  user: "me",
  config: { apiUrl: "https://test.local", syncMinutes: 15 },
  projects: [
    { id: "one", name: "Product", role: "owner", path: "/Users/me/product" },
    { id: "two", name: "Docs", role: "owner", path: "/Users/me/docs" },
  ],
  resources: [],
  bindings: [],
  conflicts: [],
  activity: [],
  outbox: [],
  errors: [],
  sync: { online: true, lastSync: minutes(-5) },
  daemon: { running: true },
  devices: [],
  deviceId: "device",
  background: true,
};

const resource = (
  resourceId: string,
  projectId: string,
  kind: Resource["kind"],
  title: string,
) =>
  ({
    resourceId,
    projectId,
    kind,
    title,
    source: "codex",
    logicalPath: `${kind}/${resourceId}`,
    files: [],
    deleted: false,
    owner: "me",
    updatedBy: "me",
    updatedAt: minutes(-60),
    hash: "hash",
    revision: 1,
  }) as Resource;

const entry = (
  projectId: string,
  extra: Partial<SyncQueueEntry> = {},
): SyncQueueEntry => ({
  projectId,
  state: "queued",
  reason: "timer",
  attempts: 0,
  notBefore: null,
  ...extra,
});

const conflicted: Partial<Snapshot> = {
  resources: [resource("session", "one", "session", "Implementation session")],
  conflicts: [
    {
      id: "conflict",
      resourceId: "session",
      revision: 2,
      author: "sam",
      deviceId: "other",
      candidate: resource(
        "session",
        "one",
        "session",
        "Implementation session",
      ),
    },
  ],
};

function panel(
  overrides: Partial<Snapshot> = {},
  queue: SyncQueueEntry[] = [],
  input: Partial<SyncPanelInput> = {},
) {
  return resolveSyncPanel({
    state: { ...base, ...overrides },
    projectId: "one",
    queue,
    now,
    memberName: (id) => (id === "sam" ? "Sam" : id),
    ...input,
  });
}

const rows = (result: ReturnType<typeof panel>) =>
  result.needsYou.flatMap((group) => group.rows);

describe("Now priority", () => {
  test("no account shows only Sign in, whatever else is happening", () => {
    const result = panel({ user: null, ...conflicted }, [
      entry("one", { state: "running" }),
    ]);
    expect(result.now).toEqual({ kind: "signedOut" });
    expect(result.tabs).toEqual([]);
    expect(result.needsYou).toEqual([]);
    expect(result.upNext).toEqual([]);
    expect(presentNow(result.now, now).action?.label).toBe("Sign in");
  });

  test("a lost sign-in reported by the producer outranks sync off and progress", () => {
    const result = panel(
      {
        sync: { online: false, error: "401: expired", reason: "signedOut" },
        daemon: { running: false },
      },
      [entry("one", { state: "running" })],
    );
    expect(result.now.kind).toBe("signedOut");
    expect(result.chip.label).toBe("Signed out");
  });

  test("sync off keeps reviews reachable but hides the queue and the switcher", () => {
    const result = panel({ daemon: { running: false }, ...conflicted }, [
      entry("two"),
    ]);
    expect(result.now.kind).toBe("syncOff");
    expect(result.tabs).toEqual(["needsYou"]);
    expect(result.upNext).toEqual([]);
    expect(rows(result).map((row) => row.label)).toEqual(["Resolve"]);
    expect(presentNow(result.now, now)).toMatchObject({
      heading: "Sync is off",
      detail: "Background sync is off",
      action: { label: "Turn on", run: { kind: "turnOn" } },
    });
  });

  test("account error + syncing: the failure takes the Now block and the running project moves to Up next", () => {
    const result = panel(
      {
        sync: {
          online: false,
          error: "503: Service unavailable",
          reason: "service",
        },
        syncProgress: {
          projectId: "one",
          label: "Uploading changes",
          completed: 2,
          total: 8,
          direction: "upload",
        },
      },
      [
        entry("one", { state: "running" }),
        entry("two", { state: "waiting", notBefore: minutes(1) }),
      ],
    );
    expect(result.now).toMatchObject({ kind: "accountError" });
    expect(presentNow(result.now, now)).toMatchObject({
      icon: "cloudOff",
      tone: "amber",
      heading: "Can’t connect",
      detail: "Next try in 1 min",
      action: { label: "Retry", run: { kind: "syncNow" } },
    });
    expect(result.upNext.map((row) => [row.name, row.pill])).toEqual([
      ["Product", "Syncing"],
      ["Docs", "Retry in 1 min"],
    ]);
    expect(result.chip.name).toBe("Can’t connect");
  });

  test("an account error without a scheduled retry shows the error itself", () => {
    const result = panel({
      sync: { online: false, error: "503: Service unavailable" },
    });
    expect(presentNow(result.now, now).detail).toBe("503: Service unavailable");
  });

  test("offline + queued + needs you: no action, queued work says Offline, the panel opens on Needs you", () => {
    const result = panel(
      {
        sync: {
          online: false,
          error: "Cloud unavailable; local work stays queued",
          reason: "offline",
        },
        ...conflicted,
      },
      [entry("two"), entry("one", { state: "waiting", notBefore: minutes(3) })],
    );
    expect(result.now.kind).toBe("offline");
    expect(presentNow(result.now, now).action).toBeNull();
    expect(result.upNext.map((row) => [row.pill, row.tone])).toEqual([
      ["Offline", "neutral"],
      ["Offline", "neutral"],
    ]);
    expect(result.defaultTab).toBe("needsYou");
    expect(result.tabs).toEqual(["needsYou", "upNext"]);
    expect(result.chip).toMatchObject({
      label: "Offline",
      name: "Offline, 1 item needs you",
      count: 1,
    });
  });

  test("stopping outranks the transfer it interrupts and disables Stop", () => {
    const result = panel(
      {
        syncProgress: {
          projectId: "one",
          label: "Uploading changes",
          detail: "Product · AGENTS.md",
          completed: 2,
          total: 8,
        },
      },
      [entry("one", { state: "running", cancelRequested: true }), entry("two")],
    );
    expect(result.now).toEqual({
      kind: "stopping",
      projectName: "Product",
      item: "AGENTS.md",
    });
    expect(presentNow(result.now, now)).toMatchObject({
      icon: "ring",
      heading: "Stopping…",
      detail: "Product · Finishing AGENTS.md",
      action: { label: "Stop", run: null },
    });
    expect(result.upNext.map((row) => row.name)).toEqual(["Docs"]);
  });

  test("a measurable upload shows its direction, count, item and Stop for its project", () => {
    const result = panel(
      {
        syncProgress: {
          projectId: "one",
          label: "Uploading changes",
          detail: "Product · AGENTS.md",
          completed: 2,
          total: 8,
          direction: "upload",
        },
      },
      [entry("one", { state: "running" })],
    );
    expect(presentNow(result.now, now)).toEqual({
      icon: "upload",
      heading: "Uploading changes",
      detail: "Product · 2 of 8 changes · AGENTS.md",
      progress: { label: "Uploading changes", completed: 2, total: 8 },
      action: {
        label: "Stop",
        accessibleLabel: "Stop sync for Product",
        run: { kind: "cancel", projectId: "one" },
      },
    });
    expect(result.upNext).toEqual([]);
    expect(result.chip).toMatchObject({ label: "Syncing", count: 0 });
  });

  test("download direction picks its icon from the field, not the label", () => {
    const result = panel(
      {
        syncProgress: {
          projectId: "one",
          label: "Applying updates on this Mac",
          detail: "Product · plan.md",
          completed: 5,
          total: 12,
          direction: "download",
        },
      },
      [entry("one", { state: "running" })],
    );
    expect(presentNow(result.now, now)).toMatchObject({
      icon: "download",
      detail: "Product · 5 of 12 updates · plan.md",
    });
    const legacy = panel({
      syncProgress: { label: "Downloading updates", completed: 1, total: 4 },
    });
    expect(presentNow(legacy.now, now).icon).toBe("sync");
  });

  test("an unknown total is checking, and a different project's phase is never attributed", () => {
    const unknown = panel(
      {
        syncProgress: {
          projectId: "one",
          label: "Checking local files",
          detail: "Product · .agents/skills/writing/SKILL.md",
          completed: 0,
          total: null,
        },
      },
      [entry("one", { state: "running" })],
    );
    expect(unknown.now).toEqual({
      kind: "checking",
      projectName: "Product",
      label: "Checking local files",
      detail: "Product · .agents/skills/writing/SKILL.md",
      stop: "one",
    });
    const stale = panel(
      {
        syncProgress: {
          projectId: "two",
          label: "Downloading updates",
          detail: "Docs-only phase",
          completed: 4,
          total: 5,
        },
      },
      [entry("one", { state: "running" })],
    );
    expect(stale.now).toEqual({
      kind: "checking",
      projectName: "Product",
      label: "Preparing sync",
      detail: "Product",
      stop: "one",
    });
    const workspace = panel({
      syncProgress: { label: "Waiting for sync to start…" },
    });
    expect(workspace.now).toMatchObject({ detail: "2 projects", stop: null });
    expect(presentNow(workspace.now, now).action).toEqual({
      label: "Stop",
      run: null,
    });
  });

  test("waiting to retry outranks pending changes and uses the Up next wording", () => {
    const result = panel(
      { outbox: [{ id: "a", project: "one", error: null }] },
      [entry("two", { state: "waiting", notBefore: minutes(3) })],
    );
    expect(presentNow(result.now, now)).toMatchObject({
      icon: "clock",
      tone: "amber",
      heading: "Waiting to retry",
      detail: "Retry in 3 min",
      action: { label: "Sync now" },
    });
    expect(result.upNext[0]).toMatchObject({
      pill: "Retry in 3 min",
      tone: "amber",
      cancel: "two",
    });
    expect(result.chip.label).toBe("Waiting to retry");
  });

  test("queued work and a scheduled first sync stay visible after a successful sync", () => {
    const scheduled = entry("two", {
      state: "scheduled",
      notBefore: minutes(5),
    });
    const first = panel({}, [scheduled]);
    expect(first.chip.label).toBe("First sync scheduled");
    expect(first.upNext[0].title).toBe(
      `First sync scheduled for ${new Date(minutes(5)).toLocaleString()}`,
    );
    expect(presentNow(first.now, now)).toMatchObject({
      heading: "First sync scheduled",
      detail: "Starts in 5 min",
      action: null,
    });

    const ready = panel({}, [scheduled, entry("one")]);
    expect(ready.chip.label).toBe("Queued");
    expect(presentNow(ready.now, now)).toMatchObject({
      heading: "Sync queued",
      detail: "1 project waiting to sync",
    });
  });

  test("pending changes, connecting, never synced and up to date", () => {
    const pending = panel({
      outbox: [
        { id: "a", project: "one", error: null },
        { id: "b", project: "two", error: null },
        { id: "c", project: "two", error: null },
      ],
    });
    expect(presentNow(pending.now, now)).toMatchObject({
      heading: "3 changes waiting",
      detail: "They upload on the next sync",
    });
    expect(pending.chip).toMatchObject({
      label: "Pending",
      name: "Changes pending",
    });
    const connecting = panel({ sync: null });
    expect(presentNow(connecting.now, now)).toMatchObject({
      heading: "Connecting…",
      action: null,
    });
    const never = panel({ sync: { online: true } });
    expect(presentNow(never.now, now)).toMatchObject({
      heading: "Connected",
      detail: "Not synced yet",
      action: { label: "Sync now" },
    });
    const current = panel();
    expect(presentNow(current.now, now)).toMatchObject({
      icon: "check",
      heading: "Up to date",
      detail: "Synced 5 min ago · 2 projects",
    });
    expect(current.tabs).toEqual([]);
    expect(current.chip).toEqual({
      label: "Up to date",
      name: "Up to date",
      indicator: { kind: "dot", tone: "green" },
      count: 0,
    });
  });
});

describe("Needs you", () => {
  test("groups every project and identifies a lone group outside the selected project", () => {
    const both = panel({
      resources: [
        ...conflicted.resources!,
        resource("guide", "two", "skill", "Writing guide"),
      ],
      conflicts: conflicted.conflicts,
      outbox: [
        {
          id: "up",
          project: "two",
          resourceId: "guide",
          error: "503: Service unavailable",
        },
      ],
    });
    expect(
      both.needsYou.map((group) => [
        group.label,
        group.rows.map(
          (row) => `${row.heading} / ${row.reason} / ${row.label}`,
        ),
      ]),
    ).toEqual([
      [
        "Product",
        ["Implementation session / Edited here and in the team copy / Resolve"],
      ],
      [
        "Docs",
        ["Writing guide / Upload failed · 503: Service unavailable / Retry"],
      ],
    ]);
    expect(both.chip).toMatchObject({
      label: "Needs you",
      name: "Needs you, 2 items",
      indicator: { kind: "dot", tone: "amber" },
    });
    expect(panel(conflicted).needsYou[0].label).toBeNull();
    expect(panel(conflicted, [], { projectId: "two" }).needsYou[0].label).toBe(
      "Product",
    );
  });

  test("a missing folder absorbs its scan errors and keeps the project's other rows", () => {
    const result = panel({
      projects: [
        {
          id: "one",
          name: "Product",
          role: "owner",
          sources: [
            {
              id: "src",
              name: "docs",
              path: "/Users/me/code/docs",
              folderState: "reconnect",
            },
          ],
        },
      ],
      errors: [
        {
          source: "one:src:scan:skills/x",
          error: "Connected folder unavailable; deletions paused",
        },
      ],
      // An update with no message of its own is not a folder error.
      resources: [resource("notes", "one", "plan", "Release notes")],
      bindings: [
        {
          resourceId: "notes",
          projectId: "one",
          installationState: "update_available",
        },
      ],
    });
    expect(rows(result).map((row) => row.kind)).toEqual(["review", "folder"]);
    expect(rows(result)[1]).toEqual({
      key: "one:folder:src",
      kind: "folder",
      heading: "Project folder",
      reason: "~/code/docs can’t be found",
      label: "Reconnect",
      action: {
        kind: "reconnect",
        projectId: "one",
        sourceId: "src",
        path: "/Users/me/code/docs",
      },
    });
  });

  test("each attention item gets exactly one kind, in the registry order", () => {
    const resources = [
      resource("plan", "one", "plan", "Release notes"),
      resource("stale", "one", "plan", "Roadmap"),
      resource("pricing", "one", "plan", "Pricing plan"),
      resource("rejected", "one", "plan", "Changelog"),
      resource("big", "one", "session", "Design review session"),
      resource("codex", "one", "session", "Codex session"),
      resource("linked", "one", "skill", "Linked skill"),
      resource("continued", "one", "session", "Planning session"),
    ];
    const request: ReviewRequest = {
      id: "req",
      projectId: "one",
      resourceId: "pricing",
      title: "Pricing plan",
      author: "sam",
      type: "change",
      status: "pending",
      canReview: true,
      unread: true,
      createdAt: minutes(-10),
      baseRevision: 1,
      policyRevision: 1,
      previewHash: "hash",
    };
    const result = panel({
      projects: [base.projects[0]],
      resources,
      reviewRequests: [request],
      bindings: [
        {
          resourceId: "continued",
          projectId: "one",
          installationState: "update_available",
        },
      ],
      outbox: [
        {
          id: "held",
          project: "one",
          resourceId: "plan",
          kind: "plan",
          reviewable: true,
          error: "Queued plan upload needs review",
        },
        {
          id: "changed",
          project: "one",
          resourceId: "stale",
          kind: "plan",
          reviewable: true,
          error:
            "409: Resource changed; refresh and review the exact version again",
        },
        {
          id: "rejected",
          project: "one",
          resourceId: "rejected",
          error: "413: file too large",
        },
      ],
      errors: [
        { source: "big", error: "Session exceeds 128 MB" },
        { source: "codex", error: "Unsupported transcript format" },
        { source: "linked", error: "Package contains symlink" },
        { source: "one", error: "Project index is unreadable" },
      ],
    });
    expect(
      rows(result).map((row) => [row.kind, row.heading, row.reason, row.label]),
    ).toEqual([
      ["review", "Planning session", "Continued on another Mac", "Review"],
      ["queuedUpload", "Release notes", "Upload held for review", "Review"],
      ["request", "Pricing plan", "Sam requested your review", "Review"],
      [
        "sharedVersionChanged",
        "Roadmap",
        "Shared version changed since you queued it",
        "Review",
      ],
      [
        "uploadRejected",
        "Changelog",
        "Rejected by server · 413: file too large",
        "View",
      ],
      [
        "tooLarge",
        "Design review session",
        "Over 128 MB, stays on this Mac",
        "Open",
      ],
      ["unsupported", "Codex session", "Unsupported transcript format", "Open"],
      ["linkedFile", "Linked skill", "Linked file, stays on this Mac", "Open"],
      ["projectIssue", "Project sync", "Project index is unreadable", "Retry"],
    ]);
    const actions = Object.fromEntries(
      rows(result).map((row) => [row.kind, row.action]),
    );
    expect(actions.queuedUpload).toEqual({
      kind: "reviewUpload",
      uploadId: "held",
    });
    expect(actions.request).toEqual({ kind: "requests", projectId: "one" });
    expect(actions.uploadRejected).toEqual({
      kind: "open",
      projectId: "one",
      resourceId: "rejected",
    });
    expect(actions.projectIssue).toEqual({
      kind: "rescanProject",
      projectId: "one",
    });
  });

  test("scan recovery works before the item has a resource ID", () => {
    const errors = [
      {
        source: "one:source:repo:scan:/Users/me/chats/big.jsonl",
        error: "Session exceeds 128 MB; source preserved",
      },
      {
        source: "one:repo:scan:plans:/Users/me/chats/plans:old.jsonl",
        error: "Unsupported transcript format",
      },
      { source: "one:scan:skills/writing", error: "Package contains symlink" },
      {
        source: "one:scan:/Users/me/chats/corrupt.jsonl",
        error: "Unknown or corrupt native transcript; source preserved",
      },
      {
        source: "one:metadata:/not-a-scan-path",
        error: "Unsupported metadata format",
      },
    ];
    const byHeading = new Map(
      rows(panel({ errors })).map((row) => [row.heading, row]),
    );
    expect(byHeading.get("~/chats/big.jsonl")).toMatchObject({
      action: { kind: "copyPath", path: "/Users/me/chats/big.jsonl" },
      reason: expect.stringMatching(/start a new session/i),
    });
    expect(byHeading.get("~/chats/plans:old.jsonl")).toMatchObject({
      action: { kind: "copyPath", path: "/Users/me/chats/plans:old.jsonl" },
    });
    expect(byHeading.get("skills/writing")).toMatchObject({
      action: { kind: "rescanProject", projectId: "one" },
      reason: expect.stringMatching(/replace the symbolic link/i),
    });
    expect(byHeading.get("~/chats/corrupt.jsonl")).toMatchObject({
      action: { kind: "rescanProject", projectId: "one" },
      label: "Retry",
    });
    expect(byHeading.get("metadata:/not-a-scan-path")).toMatchObject({
      action: null,
      reason: expect.stringMatching(/supported format/),
    });
  });

  test("setup and a failed action are workspace rows above the projects", () => {
    const setup = (deferred: boolean, step = "review") =>
      ({
        step,
        deferred,
        selected: ["/a", "/b", "/c"],
        projects: [
          { path: "/a", name: "Research", status: "synced" },
          { path: "/b", name: "Notes", status: "synced" },
          { path: "/c", name: "Site", status: "pending" },
        ],
      }) as unknown as NonNullable<Snapshot["onboarding"]>["setup"];
    const paused = panel(
      { onboarding: { setup: setup(false) } as Snapshot["onboarding"] },
      [],
      {
        actionError: { title: "Couldn’t save change", error: "No permission" },
      },
    );
    expect(
      rows(paused).map((row) => [row.heading, row.reason, row.label]),
    ).toEqual([
      ["Setup paused", "2 of 3 projects synced", "Resume"],
      ["Couldn’t save change", "No permission", "Dismiss"],
    ]);
    expect(paused.needsYou[0].projectId).toBeNull();
    const saved = panel({
      onboarding: { setup: setup(true) } as Snapshot["onboarding"],
    });
    expect(rows(saved).map((row) => row.heading)).toEqual(["Setup saved"]);
    const running = panel({
      onboarding: { setup: setup(false, "syncing") } as Snapshot["onboarding"],
    });
    expect(rows(running)).toEqual([]);
  });

  test("a failed action already shown by the account or a row is not repeated", () => {
    const result = panel(
      { sync: { online: false, error: "503: down", reason: "service" } },
      [],
      { actionError: { title: "Couldn’t request sync", error: "503: down" } },
    );
    expect(rows(result)).toEqual([]);
  });
});

describe("Up next", () => {
  test("pills follow queue state, and waiting-on-team rows come from every project", () => {
    const waiting: ReviewRequest = {
      id: "mine",
      projectId: "two",
      resourceId: "guide",
      title: "Team guide",
      author: "me",
      type: "change",
      status: "pending",
      canReview: false,
      unread: false,
      createdAt: minutes(-10),
      baseRevision: 1,
      policyRevision: 1,
      previewHash: "hash",
    };
    const result = panel({ reviewRequests: [waiting] }, [
      entry("one"),
      entry("two", { state: "scheduled", notBefore: minutes(5) }),
    ]);
    expect(
      result.upNext.map((row) => [row.name, row.pill, row.tone, row.cancel]),
    ).toEqual([
      ["Product", "Queued", "neutral", "one"],
      ["Docs", "Starts in 5 min", "blue", "two"],
      ["Team guide", "Waiting on team", "neutral", undefined],
    ]);
    expect(result.defaultTab).toBe("upNext");
  });

  test("a stopping project shown outside the Now block cannot be cancelled again", () => {
    const result = panel(
      { sync: { online: false, error: "503", reason: "service" } },
      [entry("one", { state: "running", cancelRequested: true })],
    );
    expect(result.upNext[0]).toMatchObject({
      pill: "Stopping…",
      cancel: undefined,
    });
  });
});

test("queue and last-sync wording", () => {
  expect(
    queueStateLabel(
      entry("one", { state: "waiting", notBefore: minutes(3) }),
      now,
    ),
  ).toBe("Retry in 3 min");
  expect(
    queueStateLabel(
      entry("one", { state: "waiting", notBefore: minutes(150) }),
      now,
    ),
  ).toBe("Retry in 3 hr");
  expect(queueStateLabel(entry("one", { state: "waiting" }), now)).toBe(
    "Retry soon",
  );
  expect(lastSyncLabel(minutes(-5), now)).toBe("Synced 5 min ago");
  expect(lastSyncLabel(undefined, now)).toBe("Not synced yet");
});
