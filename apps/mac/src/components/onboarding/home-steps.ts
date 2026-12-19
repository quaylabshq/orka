import type { ProjectResource } from "../../types.js";

export type HomeStepId =
  "sharing" | "prompt" | "background" | "invite" | "github" | "skill" | "agent";

export interface HomeSignals {
  members: number;
  sharingOff: boolean;
  shared: boolean;
  prompted: boolean;
  background: boolean;
  github: boolean | null;
  repository: boolean;
  teammateSkill: ProjectResource | undefined;
  triedTeammateSkill: boolean;
  agents: number;
}

interface HomeStepDefinition {
  id: HomeStepId;
  title: string;
  audience: "everyone" | "team";
  offered?: (signals: HomeSignals) => boolean;
  done: (signals: HomeSignals) => boolean;
}

const homeSteps: HomeStepDefinition[] = [
  {
    id: "sharing",
    title: "Turn on sharing",
    audience: "everyone",
    offered: (signals) => signals.sharingOff,
    done: (signals) => signals.shared,
  },
  {
    id: "prompt",
    title: "Run your first prompt",
    audience: "everyone",
    done: (signals) => signals.prompted,
  },
  {
    id: "background",
    title: "Turn on background sync",
    audience: "everyone",
    done: (signals) => signals.background,
  },
  {
    id: "invite",
    title: "Invite a teammate",
    audience: "team",
    done: (signals) => signals.members > 1,
  },
  {
    id: "github",
    title: "Connect a GitHub repo",
    audience: "everyone",
    offered: (signals) => signals.github !== false || signals.repository,
    done: (signals) => signals.repository,
  },
  {
    id: "skill",
    title: "Try a teammate’s skill",
    audience: "team",
    offered: (signals) => Boolean(signals.teammateSkill),
    done: (signals) => signals.triedTeammateSkill,
  },
  {
    id: "agent",
    title: "Connect a second agent",
    audience: "everyone",
    done: (signals) => signals.agents >= 2,
  },
];

export interface VisibleStep {
  id: HomeStepId;
  title: string;
  done: boolean;
}

export function visibleSteps(signals: HomeSignals): VisibleStep[] {
  const team = signals.members > 1;
  return homeSteps
    .filter(
      (step) =>
        (step.audience === "everyone" || team) &&
        (step.offered?.(signals) ?? true),
    )
    .map(({ id, title, done }) => ({ id, title, done: done(signals) }));
}

export const isTeammateSkill = (
  item: ProjectResource,
  projectId: string,
  user: string | null,
) =>
  item.projectId === projectId &&
  item.kind === "skill" &&
  !item.deleted &&
  !item.local &&
  Boolean(item.owner) &&
  item.owner !== user;

export interface HomeChecklistRecord {
  closed?: "completed" | "dismissed";
  triedTeammateSkill?: true;
}

const recordKey = (scope: string, projectId: string) =>
  `home-checklist:${scope}:${projectId}`;

export function readHomeChecklist(
  scope: string,
  projectId: string,
): HomeChecklistRecord {
  let stored: unknown;
  try {
    stored = JSON.parse(
      localStorage.getItem(recordKey(scope, projectId)) ?? "null",
    );
  } catch {
    return {};
  }
  const { closed, triedTeammateSkill } = (stored ?? {}) as Record<
    string,
    unknown
  >;
  return {
    ...((closed === "completed" || closed === "dismissed") && { closed }),
    ...(triedTeammateSkill === true && { triedTeammateSkill }),
  };
}

export function writeHomeChecklist(
  scope: string,
  projectId: string,
  change: HomeChecklistRecord,
) {
  const next = { ...readHomeChecklist(scope, projectId), ...change };
  try {
    localStorage.setItem(recordKey(scope, projectId), JSON.stringify(next));
  } catch {
    return next;
  }
  return next;
}
