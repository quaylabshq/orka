import test from "node:test";
import assert from "node:assert/strict";
import type { Resource, ReviewRequest } from "@portable/protocol";
import type {
  LocalDraft,
  ProjectResource,
  Snapshot,
} from "../apps/mac/src/types.js";
import {
  accountIssues,
  projectAttention,
  workspaceAttention,
} from "../apps/mac/src/components/sync-attention.js";
import {
  applyPageFilters,
  defaultIndexFilters,
  indexPages,
} from "../apps/mac/src/components/index-pages.js";
import {
  skillBinding,
  skillReviewState,
} from "../apps/mac/src/components/skill-review-state.js";
import { skillStatus } from "../apps/mac/src/components/skill-status.js";

const resource = {
  resourceId: "skill",
  projectId: "one",
  kind: "skill",
  title: "Writing guide",
} as Resource;
const draft = (
  id: string,
  status = "local",
  date = "2026-11-01T10:00:00Z",
): LocalDraft => ({ id, projectId: "one", resource, status, createdAt: date });
const request = (
  id: string,
  status: ReviewRequest["status"],
  canReview: boolean,
): ReviewRequest => ({
  id,
  projectId: "one",
  resourceId: resource.resourceId,
  title: resource.title,
  author: "author",
  type: "change",
  status,
  canReview,
  unread: true,
  createdAt: "2026-11-01T10:00:00Z",
  baseRevision: 1,
  policyRevision: 1,
  previewHash: "hash",
});
const snapshot = (overrides: Partial<Snapshot> = {}): Snapshot => ({
  user: "user",
  config: null,
  projects: [],
  resources: [resource],
  bindings: [],
  conflicts: [],
  activity: [],
  outbox: [],
  errors: [],
  sync: { online: true },
  daemon: { running: true },
  devices: [],
  deviceId: "device",
  background: true,
  ...overrides,
});

await test("attention requires a pending review decision, regardless of unread state", () => {
  const result = projectAttention(
    snapshot({
      reviewRequests: [
        request("approved", "approved", true),
        request("rejected", "rejected", true),
        request("waiting", "pending", false),
        { ...request("pending", "pending", true), unread: false },
      ],
    }),
    "one",
  );
  assert.equal(result.items.length, 1);
  assert.deepEqual(
    result.items[0].requests.map((r) => r.id),
    ["pending"],
  );
  assert.deepEqual(
    result.waitingRequests.map((r) => r.id),
    ["waiting"],
  );
  assert.deepEqual(
    result.historyRequests.map((r) => r.id),
    ["approved", "rejected"],
  );
});

await test("a resource counts once across request, partial binding, draft, error and failed upload", () => {
  const binding = {
    resourceId: "skill",
    projectId: "one",
    installationState: "locally_modified",
    paths: [
      "/project/.agents/skills/writing",
      "/project/.claude/skills/writing",
    ],
  };
  const state = snapshot({
    reviewRequests: [request("review", "pending", true)],
    bindings: [binding],
    drafts: [draft("local")],
    errors: [{ source: "skill", error: "Local edits preserved" }],
    outbox: [
      {
        id: "upload",
        project: "one",
        resourceId: "skill",
        error: "Local edits preserved",
      },
    ],
  });
  const result = projectAttention(state, "one");
  assert.equal(result.items.length, 1);
  const item = result.items[0];
  assert.equal(item.binding, binding);
  assert.equal(item.draft?.id, "local");
  assert.equal(item.uploads.length, 1);
  assert.equal(item.requests.length, 1);
  assert.deepEqual(item.messages, ["Local edits preserved"]);
  assert.equal(item.paths.length, 2);
  assert.equal(skillBinding(state, resource), binding);
});

await test("foreign project operations and their last-error copy do not leak into this project", () => {
  const error = "409: Resource changed";
  const state = snapshot({
    resources: [
      resource,
      { ...resource, resourceId: "other", projectId: "two" },
    ],
    errors: [{ source: "other", error }],
    outbox: [{ id: "upload", project: "two", resourceId: "other", error }],
    sync: { online: true, error },
  });
  assert.equal(projectAttention(state, "one").items.length, 0);
  assert.equal(projectAttention(state, "two").items.length, 1);
});

await test("distinct project errors stay separate and unattributed history is an account issue", () => {
  const state = snapshot({
    errors: [
      { source: "one:folder-a", error: "Folder unavailable" },
      { source: "one:folder-b", error: "Folder unavailable" },
      {
        source: "history:unattributed:session.jsonl",
        error: "Transcript cannot be read",
      },
    ],
  });
  assert.equal(projectAttention(state, "one").items.length, 2);
  assert.deepEqual(accountIssues(state), [
    {
      source: "history:unattributed:session.jsonl",
      error: "Transcript cannot be read",
    },
  ]);
  assert.equal(projectAttention(state, "two").items.length, 0);
});

await test("newer publication does not hide a still-unresolved local snapshot", () => {
  const saved = draft("unresolved");
  const published = draft("published", "published", "2026-11-02T10:00:00Z");
  const selected = projectAttention(
    snapshot({ drafts: [published, saved] }),
    "one",
  );
  assert.equal(selected.items[0].draft?.id, "unresolved");
});

await test("newest actionable capture is one review", () => {
  const saved = {
    ...draft("older"),
    resource: {
      ...resource,
      files: [
        { path: "SKILL.md", hash: "old-bytes", size: 10, executable: false },
      ],
    },
  };
  const current = draft("newer", "local", "2026-11-02T10:00:00Z");
  const archived = {
    ...draft("archived", "dismissed", "2026-10-01T10:00:00Z"),
    dismissalReason: "superseded",
  };
  const selected = projectAttention(
    snapshot({ drafts: [saved, archived, current] }),
    "one",
  );
  assert.equal(selected.items.length, 1);
  assert.equal(selected.items[0].draft?.id, "newer");
});

await test("session conflicts stay actionable", () => {
  const session = {
    ...resource,
    resourceId: "session",
    kind: "session" as const,
  };
  const copy = { ...session, resourceId: "copy" };
  const conflict = {
    id: "conflict",
    resourceId: "session",
    revision: 4,
    author: "author",
    deviceId: "other",
    candidate: session,
  };
  const state = snapshot({
    resources: [session, copy],
    conflicts: [conflict],
    outbox: [
      {
        id: "session-upload",
        project: "one",
        resourceId: "session",
        error: "409: Session changed",
      },
    ],
    activity: [
      {
        id: "copy-event",
        type: "session_copied",
        author: "author",
        notifyOwner: "user",
        resourceId: "session",
        copyId: "copy",
      },
    ],
  });
  const selected = projectAttention(state, "one");
  assert.equal(selected.items.length, 1);
  assert.deepEqual(selected.items[0].conflicts, [conflict]);
});

await test("detached bindings with no resource do not invent review targets", () => {
  assert.equal(
    projectAttention(
      snapshot({
        bindings: [
          {
            resourceId: "detached",
            projectId: "one",
            installationState: "locally_modified",
          },
        ],
      }),
      "one",
    ).items.length,
    0,
  );
});

await test("native scanner, installation recovery and publication aliases share one resource review", () => {
  const skill = { ...resource, sourceId: "source-a", logicalPath: "writing" };
  const message = "Local skill edits preserved";
  for (const scanId of ["one:source-a", "one:source:source-a"]) {
    const selected = projectAttention(
      snapshot({
        resources: [skill],
        bindings: [
          {
            resourceId: "skill",
            projectId: "one",
            installationState: "locally_modified",
          },
        ],
        drafts: [{ ...draft("local"), resource: skill }],
        reviewRequests: [request("review-request", "pending", true)],
        errors: [
          { source: "skill", error: message },
          { source: `${scanId}:scan:skills/writing`, error: message },
          {
            source: "one:installation:skill",
            error: "Installation recovery pending",
          },
          {
            source: "one:publish:review-request",
            error: "Publication needs review",
          },
          { source: "one:publish:local", error: "Local draft needs review" },
        ],
      }),
      "one",
    );
    assert.equal(selected.items.length, 1);
    assert.equal(selected.items[0].resourceId, "skill");
    assert.equal(selected.items[0].messages.length, 4);
    assert.equal(selected.items[0].requests.length, 1);
    assert.equal(selected.items[0].draft?.id, "local");
  }
});

await test("a scoped native skill read error overrides an update and matches the read-failure filter", () => {
  const unreadable = {
    ...resource,
    sourceId: "source-a",
    logicalPath: "writing",
  };
  const sameName = {
    ...unreadable,
    resourceId: "other-skill",
    sourceId: "source-b",
  };
  const state = snapshot({
    resources: [unreadable, sameName],
    bindings: [
      {
        resourceId: unreadable.resourceId,
        projectId: unreadable.projectId,
        installationState: "update_available",
      },
    ],
    errors: [
      {
        source: "one:source-a:scan:skills/writing",
        error: "Permission denied (os error 13)",
      },
    ],
  });
  const attention = projectAttention(state, "one");
  const statusOf = (item: ProjectResource) =>
    skillStatus({
      resource: item,
      conflicted: false,
      attention: attention.items.find(
        ({ resourceId }) => resourceId === item.resourceId,
      ),
      review: skillReviewState(item, state, { governed: true }),
    });
  assert.equal(statusOf(unreadable)?.key, "could-not-read");
  assert.equal(statusOf(sameName), null);
  assert.deepEqual(
    applyPageFilters(
      indexPages.skill,
      state.resources,
      { ...defaultIndexFilters, picks: { statuses: ["could-not-read"] } },
      {
        displayTitle: (item) => item.title,
        memberName: (id) => id,
        user: state.user,
        statusOf,
      },
    ),
    [unreadable],
  );
});

await test("legacy unscoped scanner aliases match only the exact unscoped logical identity", () => {
  const instruction = {
    ...resource,
    resourceId: "instruction",
    kind: "memory" as const,
    logicalPath: "instructions/AGENTS.md",
  };
  const skill = { ...resource, logicalPath: "writing" };
  const selected = projectAttention(
    snapshot({
      resources: [skill, instruction],
      errors: [
        { source: "skill", error: "Skill differs" },
        { source: "one:scan:skills/writing", error: "Skill differs" },
        { source: "instruction", error: "Instructions differ" },
        {
          source: "one:scan:instructions/AGENTS.md",
          error: "Instructions differ",
        },
      ],
    }),
    "one",
  );
  assert.deepEqual(
    selected.items.map((item) => item.resourceId),
    ["skill", "instruction"],
  );
});

await test("publication aliases follow frozen prepared IDs and queued operation identities", () => {
  const prepared = {
    ...resource,
    resourceId: "published-memory",
    kind: "memory" as const,
  };
  const original = { ...prepared, resourceId: "private-memory" };
  const saved: LocalDraft = {
    ...draft("draft-record", "proposed"),
    resource: original,
    requestId: "request-id",
    submission: {
      id: "frozen-operation",
      resource: { resourceId: prepared.resourceId },
    },
    automaticSharing: true,
  };
  const selected = projectAttention(
    snapshot({
      resources: [prepared],
      drafts: [saved],
      outbox: [
        {
          id: "queued-operation",
          project: "one",
          resourceId: prepared.resourceId,
          error: "Upload blocked",
        },
      ],
      errors: [
        { source: "one:publish:request-id", error: "Review required" },
        { source: "one:publish:draft-record", error: "Review required" },
        { source: "one:publish:frozen-operation", error: "Review required" },
        { source: "one:publish:queued-operation", error: "Review required" },
      ],
    }),
    "one",
  );
  assert.equal(selected.items.length, 1);
  assert.equal(selected.items[0].resourceId, prepared.resourceId);
  assert.deepEqual(selected.items[0].messages, [
    "Upload blocked",
    "Review required",
  ]);
});

await test("unknown and ambiguous scanner aliases remain separate diagnostics despite equal messages", () => {
  const first = {
    ...resource,
    resourceId: "first",
    sourceId: "source-a",
    logicalPath: "writing",
  };
  const second = { ...first, resourceId: "second", sourceId: "source-b" };
  const errors = [
    { source: "first", error: "Local edits preserved" },
    { source: "second", error: "Local edits preserved" },
    { source: "one:scan:skills/writing", error: "Local edits preserved" },
    {
      source: "one:source-unknown:scan:skills/writing",
      error: "Local edits preserved",
    },
    {
      source: "one:source-a:scan:skills/unknown",
      error: "Local edits preserved",
    },
  ];
  const selected = projectAttention(
    snapshot({ resources: [first, second], errors }),
    "one",
  );
  assert.equal(selected.items.length, errors.length);
  assert.equal(selected.items.filter((item) => item.resourceId).length, 2);
  const ambiguous = projectAttention(
    snapshot({
      resources: [first, { ...first, resourceId: "same-source-duplicate" }],
      errors: [
        {
          source: "one:source-a:scan:skills/writing",
          error: "Review required",
        },
      ],
    }),
    "one",
  );
  assert.equal(ambiguous.items.length, 1);
  assert.equal(ambiguous.items[0].resourceId, undefined);
});

await test("unknown installation/publication aliases and conflicting publication identities are not guessed", () => {
  const selected = projectAttention(
    snapshot({
      reviewRequests: [request("ambiguous", "pending", true)],
      outbox: [
        {
          id: "ambiguous",
          project: "one",
          resourceId: "another-resource",
          error: "Review required",
        },
      ],
      errors: [
        { source: "one:publish:ambiguous", error: "Review required" },
        { source: "one:publish:unknown", error: "Review required" },
        { source: "one:installation:unknown", error: "Review required" },
        { source: "two:installation:skill", error: "Foreign project" },
      ],
    }),
    "one",
  );
  assert.equal(selected.items.length, 5);
  assert.equal(selected.items.filter((item) => !item.resourceId).length, 3);
  assert.equal(
    selected.items.some((item) => item.messages.includes("Foreign project")),
    false,
  );
});

await test("exact scanner binding paths and resource deletion IDs retain source boundaries", () => {
  const session = {
    ...resource,
    resourceId: "session",
    sourceId: "source-a",
    kind: "session" as const,
  };
  const plan = {
    ...session,
    resourceId: "plan",
    kind: "plan" as const,
    source: "codex" as const,
    logicalPath: "codex/sessions/native/plan.md",
  };
  const selected = projectAttention(
    snapshot({
      resources: [session, plan],
      bindings: [
        {
          resourceId: "session",
          projectId: "one",
          paths: ["/synthetic/transcript.jsonl"],
        },
        { resourceId: "plan", projectId: "one", paths: ["/synthetic/plan.md"] },
      ],
      errors: [
        { source: "session", error: "Session differs" },
        {
          source: "one:source-a:scan:/synthetic/transcript.jsonl",
          error: "Session differs",
        },
        { source: "one:source-a:scan:session", error: "Session differs" },
        { source: "plan", error: "Plan differs" },
        {
          source: "one:source-a:scan:/synthetic/plan.md",
          error: "Plan differs",
        },
        {
          source: "one:source-a:scan:plan:codex/native/plan.md",
          error: "Plan differs",
        },
        {
          source: "one:source-b:scan:/synthetic/transcript.jsonl",
          error: "Wrong source",
        },
      ],
    }),
    "one",
  );
  assert.equal(selected.items.length, 3);
  assert.equal(
    selected.items.find((item) => item.resourceId === "session")?.messages
      .length,
    1,
  );
  assert.equal(
    selected.items.find((item) => item.resourceId === "plan")?.messages.length,
    1,
  );
  assert.equal(
    selected.items.find((item) => item.messages.includes("Wrong source"))
      ?.resourceId,
    undefined,
  );
});

await test("embedded plan diagnostics use native provider/session/name spellings", () => {
  for (const [provider, name] of [
    ["codex", "plan.md"],
    ["codex", "progress.md"],
    ["claude", "plan.md"],
  ] as const) {
    const plan = {
      ...resource,
      resourceId: "plan",
      kind: "plan" as const,
      source: provider,
      sourceId: "source-a",
      logicalPath: `${provider}/sessions/native-session/${name}`,
    };
    const selected = projectAttention(
      snapshot({
        resources: [plan],
        errors: [
          { source: "plan", error: "Plan differs" },
          {
            source: `one:source-a:scan:plan:${provider}/native-session/${name}`,
            error: "Plan differs",
          },
        ],
      }),
      "one",
    );
    assert.equal(selected.items.length, 1);
    assert.equal(selected.items[0].resourceId, "plan");
    assert.deepEqual(selected.items[0].messages, ["Plan differs"]);
  }
});

await test("project, configured Claude and external native plan files resolve only their exact bound paths", () => {
  for (const [provider, logicalPath, path] of [
    [
      "codex",
      "codex/files/nested/release.md",
      "/synthetic/project/.codex/plans/nested/release.md",
    ],
    [
      "claude",
      "claude/files/release.md",
      "/synthetic/project/.claude/plans/release.md",
    ],
    [
      "claude",
      "claude/files/custom.md",
      "/synthetic/project/review-plans/custom.md",
    ],
    [
      "codex",
      "codex/native/release.md",
      "/synthetic/codex-home/plans/release.md",
    ],
    [
      "claude",
      "claude/native/release.md",
      "/synthetic/claude-home/plans/release.md",
    ],
  ] as const) {
    const plan = {
      ...resource,
      resourceId: "plan",
      kind: "plan" as const,
      source: provider,
      sourceId: "source-a",
      logicalPath,
    };
    const selected = projectAttention(
      snapshot({
        resources: [plan],
        bindings: [{ resourceId: "plan", projectId: "one", paths: [path] }],
        errors: [
          { source: "plan", error: "Plan file unavailable" },
          {
            source: `one:source-a:scan:${path}`,
            error: "Plan file unavailable",
          },
        ],
      }),
      "one",
    );
    assert.equal(selected.items.length, 1);
    assert.equal(selected.items[0].resourceId, "plan");
  }
});

await test("plan aliases preserve unknown providers, mismatched scopes, reference failures and ambiguous paths", () => {
  const plan = {
    ...resource,
    resourceId: "plan",
    kind: "plan" as const,
    source: "codex" as const,
    sourceId: "source-a",
    logicalPath: "codex/sessions/native/plan.md",
  };
  const session = { ...plan, resourceId: "session", kind: "session" as const };
  const errors = [
    {
      source: "one:source-a:scan:plan:codex/sessions/native/plan.md",
      error: "Non-native alias spelling",
    },
    {
      source: "one:source-a:scan:plan:unknown/native/plan.md",
      error: "Unknown provider",
    },
    {
      source: "one:source-b:scan:plan:codex/native/plan.md",
      error: "Wrong repository",
    },
    {
      source: "one:source-a:scan:plan:claude/native/plan.md",
      error: "Wrong provider",
    },
    {
      source: "one:source-a:scan:plans:/synthetic/transcript.jsonl",
      error: "Cannot discover plan references",
    },
    {
      source: "one:source-a:scan:/synthetic/other/plan.md",
      error: "Different plan path",
    },
  ];
  const selected = projectAttention(
    snapshot({
      resources: [plan, session],
      bindings: [
        { resourceId: "plan", projectId: "one", paths: ["/synthetic/plan.md"] },
        {
          resourceId: "session",
          projectId: "one",
          paths: ["/synthetic/transcript.jsonl"],
        },
      ],
      errors,
    }),
    "one",
  );
  assert.equal(selected.items.length, errors.length);
  assert.equal(
    selected.items.every((item) => item.resourceId === undefined),
    true,
  );
  const ambiguous = projectAttention(
    snapshot({
      resources: [plan, { ...plan, resourceId: "another-plan" }],
      bindings: [
        { resourceId: "plan", projectId: "one", paths: ["/synthetic/plan.md"] },
        {
          resourceId: "another-plan",
          projectId: "one",
          paths: ["/synthetic/plan.md"],
        },
      ],
      errors: [
        {
          source: "one:source-a:scan:/synthetic/plan.md",
          error: "Ambiguous plan path",
        },
      ],
    }),
    "one",
  );
  assert.equal(ambiguous.items.length, 1);
  assert.equal(ambiguous.items[0].resourceId, undefined);
});

await test("workspace attention preserves per-project associations across native record types", () => {
  const skill = { ...resource, sourceId: "repo", logicalPath: "writing" };
  const foreign = { ...skill, projectId: "two", resourceId: "other-skill" };
  const localDraft = {
    ...draft("draft-only"),
    projectId: "two",
    resource: { ...foreign, resourceId: "draft-skill" },
  };
  const state = snapshot({
    projects: ["one", "two", "empty"].map((id) => ({
      id,
      name: id,
      role: "owner",
    })),
    resources: [skill, foreign],
    drafts: [localDraft],
    reviewRequests: [
      request("request", "pending", true),
      {
        ...request("waiting", "pending", false),
        projectId: "two",
        resourceId: foreign.resourceId,
      },
    ],
    bindings: [
      {
        projectId: "two",
        resourceId: foreign.resourceId,
        installationState: "locally_modified",
      },
    ],
    conflicts: [
      {
        id: "conflict",
        resourceId: foreign.resourceId,
        revision: 4,
        author: "author",
        deviceId: "device",
        candidate: foreign,
      },
    ],
    outbox: [
      {
        id: "failed-upload",
        project: "two",
        resourceId: foreign.resourceId,
        error: "503: Busy",
      },
    ],
    errors: [
      {
        source: "one:source:repo:scan:skills/writing",
        error: "First project's skill",
      },
      {
        source: "two:repo:scan:skills/writing",
        error: "Second project's skill",
      },
      { source: "draft-skill", error: "Unpublished draft" },
      { source: "two:publish:failed-upload", error: "Upload alias" },
      { source: "two:installation:other-skill", error: "Installation alias" },
      { source: "one", error: "Project issue" },
      { source: "other-skill", error: "Resource error" },
      { source: "detached:scan:skills/writing", error: "Inactive project" },
      { source: "history:unattributed:file", error: "Account issue" },
    ],
  });
  const all = workspaceAttention(state);
  for (const { project, resources, outbox, ...attention } of all) {
    assert.deepEqual(attention, projectAttention(state, project.id));
    assert.deepEqual(
      resources,
      state.resources.filter((resource) => resource.projectId === project.id),
    );
    assert.deepEqual(
      outbox,
      state.outbox.filter((upload) => upload.project === project.id),
    );
  }
  assert.equal(all.length, 3);
  assert.deepEqual(
    all[0].items.map((item) => item.key),
    ["skill", "issue:one"],
  );
  assert.deepEqual(
    all[1].items.map((item) => item.key),
    // Both candidates share the same scoped scan target. Keep that ambiguity.
    ["other-skill", "draft-skill", "issue:two:repo:scan:skills/writing"],
  );
  assert.equal(all[2].items.length, 0);
});

await test("absolute scan errors index binding paths once and keep ambiguous resource IDs separate", () => {
  const resources = Array.from({ length: 120 }, (_, index) => ({
    ...resource,
    resourceId: index === 0 ? "/synthetic/exact.jsonl" : "id-" + index,
    kind: "session" as const,
    sourceId: "source-a",
  }));
  let pathReads = 0;
  const bindings = resources.map(({ resourceId }, index) => ({
    projectId: "one",
    resourceId,
    get paths() {
      pathReads++;
      return [
        index === 1
          ? "/synthetic/exact.jsonl"
          : "/synthetic/" + index + ".jsonl",
      ];
    },
  }));
  const errors = [
    {
      source: "one:source-a:scan:/synthetic/missing.jsonl",
      error: "Unindexed file",
    },
    { source: "one:source-a:scan:/synthetic/119.jsonl", error: "Indexed file" },
    {
      source: "one:source-a:scan:/synthetic/exact.jsonl",
      error: "Path and resource ID conflict",
    },
  ];
  const result = projectAttention(
    snapshot({ resources, bindings, errors }),
    "one",
  );
  assert.deepEqual(
    result.items.map((item) => item.resourceId),
    [undefined, "id-119", undefined],
  );
  assert.equal(pathReads, bindings.length);
});

await test("quiet skill alternatives stay outside attention without hiding an explicit proposal", () => {
  const retained = draft("retain", "retained", "2026-12-01T10:00:00Z");
  const state = snapshot({
    bindings: [
      {
        resourceId: resource.resourceId,
        projectId: "one",
        installationState: "retained",
        skillReviewFingerprint: "fingerprint",
      },
    ],
    drafts: [retained],
  });
  assert.deepEqual(projectAttention(state, "one").items, []);
  const review = skillReviewState(resource, state, { governed: true });
  assert.equal(review.incoming, false);
  assert.equal(review.outgoing, false);
  state.drafts!.push(draft("explicit", "proposed", "2026-11-30T10:00:00Z"));
  assert.equal(
    skillReviewState(resource, state, { governed: true }).pending,
    true,
  );
  state.reviewRequests = [request("explicit", "pending", true)];
  assert.equal(projectAttention(state, "one").items.length, 1);
});
