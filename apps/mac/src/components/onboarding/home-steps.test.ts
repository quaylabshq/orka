import { afterEach, expect, test } from "bun:test";
import type { ProjectResource } from "../../types.js";
import {
  isTeammateSkill,
  readHomeChecklist,
  visibleSteps,
  writeHomeChecklist,
  type HomeSignals,
} from "./home-steps.js";

const skill = {
  resourceId: "deploy-checklist",
  projectId: "acme-web",
  kind: "skill",
  title: "deploy-checklist",
  owner: "maya",
} as ProjectResource;

const fresh: HomeSignals = {
  members: 1,
  sharingOff: false,
  shared: true,
  prompted: false,
  background: false,
  github: true,
  repository: false,
  teammateSkill: undefined,
  triedTeammateSkill: false,
  agents: 0,
};
const finished: HomeSignals = {
  ...fresh,
  prompted: true,
  background: true,
  repository: true,
  agents: 2,
};

const shown = (signals: Partial<HomeSignals>) =>
  visibleSteps({ ...fresh, ...signals }).map(({ id, done }) =>
    done ? `${id}:done` : id,
  );

test("a solo project lists only the steps one person can finish", () => {
  expect(shown({ teammateSkill: skill })).toEqual([
    "prompt",
    "background",
    "github",
    "agent",
  ]);
  expect(shown({ ...finished, members: 0 })).toEqual([
    "prompt:done",
    "background:done",
    "github:done",
    "agent:done",
  ]);
});

test("a second member adds Invite a teammate, already done, and Try a teammate’s skill once one is shared", () => {
  expect(shown({ members: 2 })).toEqual([
    "prompt",
    "background",
    "invite:done",
    "github",
    "agent",
  ]);
  expect(shown({ ...finished, members: 2, teammateSkill: skill })).toEqual([
    "prompt:done",
    "background:done",
    "invite:done",
    "github:done",
    "skill",
    "agent:done",
  ]);
  expect(
    shown({
      ...finished,
      members: 2,
      teammateSkill: skill,
      triedTeammateSkill: true,
    }),
  ).toContain("skill:done");
});

test("Turn on sharing leads when setup shared nothing, and is done once the project shares", () => {
  expect(shown({ sharingOff: true, shared: false })[0]).toBe("sharing");
  expect(shown({ sharingOff: true, shared: true })[0]).toBe("sharing:done");
  expect(shown({ sharingOff: false, shared: false })).not.toContain("sharing");
});

test("Connect a GitHub repo shows while the server answers, and only a server that can’t link repositories leaves it out", () => {
  expect(shown({ github: null })).toContain("github");
  expect(shown({ github: false })).not.toContain("github");
  expect(shown({ github: false, repository: true })).toContain("github:done");
});

test("Connect a second agent is done at two agents", () => {
  expect(shown({ agents: 1 })).toContain("agent");
  expect(shown({ agents: 2 })).toContain("agent:done");
});

test("a teammate’s skill is someone else’s shared skill in this project", () => {
  const trying = (change: object, projectId = "acme-web", user = "alex") =>
    isTeammateSkill({ ...skill, ...change }, projectId, user);
  expect(trying({})).toBe(true);
  expect(trying({}, "acme-web", "maya")).toBe(false);
  expect(trying({}, "acme-api")).toBe(false);
  expect(trying({ local: true })).toBe(false);
  expect(trying({ deleted: true })).toBe(false);
  expect(trying({ kind: "memory" })).toBe(false);
  expect(trying({ owner: "" })).toBe(false);
});

const stored = new Map<string, string>();
afterEach(() => {
  stored.clear();
  Reflect.deleteProperty(globalThis, "localStorage");
});
const storage = () =>
  Object.assign(globalThis, {
    localStorage: {
      getItem: (key: string) => stored.get(key) ?? null,
      setItem: (key: string, value: string) => stored.set(key, value),
    },
  });

test("the checklist record is kept per account and project, and each change keeps the rest", () => {
  storage();
  expect(readHomeChecklist("alex", "acme-web")).toEqual({});
  writeHomeChecklist("alex", "acme-web", { triedTeammateSkill: true });
  expect(
    writeHomeChecklist("alex", "acme-web", { closed: "dismissed" }),
  ).toEqual({ closed: "dismissed", triedTeammateSkill: true });
  expect(readHomeChecklist("alex", "acme-web")).toEqual({
    closed: "dismissed",
    triedTeammateSkill: true,
  });
  expect(readHomeChecklist("alex", "acme-api")).toEqual({});
  expect(readHomeChecklist("maya", "acme-web")).toEqual({});
});

test("an unreadable or unknown record reads as a fresh checklist", () => {
  storage();
  writeHomeChecklist("alex", "acme-web", { closed: "dismissed" });
  const [key] = stored.keys();
  stored.set(key, "{");
  expect(readHomeChecklist("alex", "acme-web")).toEqual({});
  stored.set(key, JSON.stringify({ closed: "later", triedTeammateSkill: 1 }));
  expect(readHomeChecklist("alex", "acme-web")).toEqual({});
  Reflect.deleteProperty(globalThis, "localStorage");
  expect(readHomeChecklist("alex", "acme-web")).toEqual({});
  expect(
    writeHomeChecklist("alex", "acme-web", { closed: "completed" }),
  ).toEqual({ closed: "completed" });
});
