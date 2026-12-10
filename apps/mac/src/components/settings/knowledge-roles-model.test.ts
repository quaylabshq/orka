import { describe, expect, it } from "vitest";
import {
  differingRolesNotice,
  mergeChoices,
  roleEnv,
  seatNotes,
  seatReason,
  type KnowledgeRoleSeatPreview,
  type KnowledgeRolesPreview,
} from "./knowledge-roles-model.js";

const reads = { mode: "read", create: "hidden" } as const;
const seat = (
  overrides: Partial<KnowledgeRoleSeatPreview> = {},
): KnowledgeRoleSeatPreview => ({
  userId: "member",
  role: "member",
  access: {
    instructions: reads,
    memory: reads,
    skill: reads,
    plan: reads,
    session: reads,
    env: reads,
  },
  reasons: {
    instructions: "read",
    memory: "read",
    skill: "read",
    plan: "read",
    session: "read",
  },
  classified: "consumer",
  proposed: "consumer",
  gainsRead: [],
  gainsPublishing: [],
  losesSuggest: false,
  deletesToday: false,
  losesDelete: false,
  narrowedItems: [],
  previousEnv: { mode: "publish", create: "publish" },
  env: { mode: "read", create: "hidden" },
  envChanged: true,
  losesEnvRecipients: false,
  ...overrides,
});
const preview = (seats: KnowledgeRoleSeatPreview[]): KnowledgeRolesPreview => ({
  seats,
  pendingInvites: [],
  resourceRules: [],
  accessRequests: [],
  conversionHash: "a".repeat(64),
  policyRevision: 1,
});

describe("knowledge role review", () => {
  it("explains a seat's proposal from what it can do today", () => {
    expect(seatReason(seat())).toBe("Reads only.");
    expect(
      seatReason(
        seat({
          reasons: {
            instructions: "suggest",
            memory: "suggest",
            skill: "read",
            plan: "hidden",
            session: "read",
          },
        }),
      ),
    ).toBe("Suggests changes to project instructions and memories.");
    expect(
      seatReason(
        seat({
          reasons: {
            instructions: "read",
            memory: "create",
            skill: "publish",
            plan: "publish",
            session: "hidden",
          },
        }),
      ),
    ).toBe("Publishes skills and plans, and adds memories.");
    expect(
      seatReason(
        seat({
          reasons: {
            instructions: "hidden",
            memory: "hidden",
            skill: "hidden",
            plan: "hidden",
            session: "hidden",
          },
        }),
      ),
    ).toBe("No access to shared items.");
  });

  it("notes only what changes with the chosen role", () => {
    const changes = seat({
      gainsRead: ["session", "plan"],
      gainsPublishing: ["memory", "session"],
      losesSuggest: true,
      deletesToday: true,
      losesDelete: true,
      narrowedItems: ["a", "b"],
    });
    // Either role reads every category, so the read note leads both lists.
    expect(seatNotes(changes, "consumer", false)).toEqual([
      "Will now read: Sessions, Plans",
      "Can no longer suggest changes",
      "Can no longer edit 2 items shared with them by a rule",
      "Can no longer delete shared items",
    ]);
    // Only the Owner and Admins who contribute delete after the conversion,
    // so a Member loses deletion with either role.
    expect(seatNotes(changes, "contributor", false)).toEqual([
      "Will now read: Sessions, Plans",
      "Gains publishing for memories and sessions",
      "Can no longer delete shared items",
    ]);
    expect(
      seatNotes(seat({ narrowedItems: ["a"] }), "consumer", false),
    ).toEqual(["Can no longer edit 1 item shared with them by a rule"]);
  });

  it("decides deletion with deletesToday for the chosen role", () => {
    // An Admin who only adds sessions publishes nothing yet still deletes
    // their own sessions today.
    const adds = seat({
      role: "admin",
      access: {
        ...seat().access,
        session: { mode: "read", create: "publish" },
      },
      classified: "contributor",
      proposed: "contributor",
      deletesToday: true,
    });
    expect(seatNotes(adds, "consumer", false)).toEqual([
      "Can no longer delete shared items",
    ]);
    expect(seatNotes(adds, "contributor", false)).toEqual([]);
    // Only the Owner and Admins who contribute delete after the conversion.
    const member = seat({
      proposed: "contributor",
      losesDelete: true,
      deletesToday: true,
    });
    for (const role of ["contributor", "consumer"] as const)
      expect(seatNotes(member, role, false)).toEqual([
        "Can no longer delete shared items",
      ]);
    expect(
      seatNotes(
        seat({ role: "admin", deletesToday: false }),
        "consumer",
        false,
      ),
    ).toEqual([]);
  });

  it("shows ENV for the chosen role and who receives ENV sets when ENV is on", () => {
    const consumer = seat({ losesEnvRecipients: true });
    expect(seatNotes(consumer, "consumer", true)).toEqual([
      "ENV sets: Can edit, can add → View only",
      "Can no longer choose who receives ENV sets",
    ]);
    // A contributor keeps its ENV access, so only the recipients change.
    expect(seatNotes(consumer, "contributor", true)).toEqual([
      "Can no longer choose who receives ENV sets",
    ]);
    expect(seatNotes(consumer, "consumer", false)).toEqual([]);
  });

  it("uses the service's ENV for the proposal and the same rule for another choice", () => {
    const contributor = seat({
      proposed: "contributor",
      previousEnv: { mode: "suggest", create: "suggest" },
      env: { mode: "suggest", create: "suggest" },
    });
    expect(roleEnv(contributor, "contributor")).toEqual(contributor.env);
    expect(roleEnv(contributor, "consumer")).toEqual({
      mode: "read",
      create: "hidden",
    });
    const hidden = seat({
      proposed: "contributor",
      previousEnv: { mode: "hidden", create: "hidden" },
    });
    expect(roleEnv(hidden, "consumer")).toEqual({
      mode: "hidden",
      create: "hidden",
    });
    expect(roleEnv(seat(), "contributor")).toEqual(seat().previousEnv);
  });

  it("keeps the Owner's changes and follows the latest proposal elsewhere", () => {
    const before = preview([
      seat({ userId: "a", proposed: "consumer" }),
      seat({ userId: "b", proposed: "consumer" }),
      seat({ userId: "c", proposed: "contributor" }),
    ]);
    const latest = preview([
      seat({ userId: "a", proposed: "consumer" }),
      seat({ userId: "b", proposed: "contributor" }),
      seat({ userId: "d", proposed: "consumer" }),
    ]);
    expect(
      mergeChoices(
        before,
        { a: "contributor", b: "consumer", c: "contributor" },
        latest,
      ),
    ).toEqual({ a: "contributor", b: "contributor", d: "consumer" });
  });

  it("names whose roles differ from the Owner's last choices", () => {
    expect(differingRolesNotice(["Jamie Rivera"])).toBe(
      "This project now uses knowledge roles. Your earlier confirmation went through, so the role for Jamie Rivera differs from your last choice.",
    );
    expect(
      differingRolesNotice(["Jamie Rivera", "Sam Lee", "Riley Park"]),
    ).toBe(
      "This project now uses knowledge roles. Your earlier confirmation went through, so the roles for Jamie Rivera, Sam Lee and Riley Park differ from your last choices.",
    );
    // Past three, the notice names two and counts the rest.
    expect(
      differingRolesNotice([
        "Jamie Rivera",
        "Sam Lee",
        "Riley Park",
        ...Array.from({ length: 13 }, (_, index) => `Member ${index}`),
      ]),
    ).toBe(
      "This project now uses knowledge roles. Your earlier confirmation went through, so the roles for Jamie Rivera, Sam Lee and 14 others differ from your last choices.",
    );
  });
});
