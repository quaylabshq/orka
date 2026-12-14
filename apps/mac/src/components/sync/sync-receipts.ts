import type { Snapshot, SyncReceipt } from "../../types.js";

export const needsChoice = "Needs your choice";

const held = new Map([
  ["conflict", "Someone changed it first"],
  ["review", "Waiting for the Owner"],
  ["memory_hold", "Waiting for evidence"],
]);

const dropped = new Map([
  ["unchanged", "Already up to date"],
  ["superseded", "Another version kept"],
  ["rejected_in_review", "Rejected in review"],
  ["stale_in_review", "Changed during review"],
]);

export const awaitsChoice = ({ outcome, reason }: SyncReceipt) =>
  (outcome === "held" && reason === "conflict") ||
  (outcome === "rejected" && reason === "skill_merge_conflict");

export function receiptStatus({ outcome, reason }: SyncReceipt): string | null {
  switch (outcome) {
    case "kept":
      return "Kept";
    case "merged":
      return "Merged with a teammate’s edit";
    case "held":
      return held.get(reason ?? "") ?? null;
    case "dropped":
      return dropped.get(reason ?? "") ?? null;
    case "rejected":
      return reason === "skill_merge_conflict"
        ? "Couldn’t merge with a teammate’s edit"
        : "Upload refused";
    default:
      return null;
  }
}

const kinds: Partial<Record<string, string>> = {
  memory: "Memory",
  instructions: "Instructions",
  plan: "Plan",
  skill: "Skill",
  session: "Session",
};

export function receiptTitles(
  receipts: SyncReceipt[],
  state: Pick<Snapshot, "resources" | "outbox" | "drafts">,
) {
  const key = (projectId: string, resourceId: string) =>
    `${projectId}:${resourceId}`;
  const wanted = new Set(
    receipts.map(({ projectId, resourceId }) => key(projectId, resourceId)),
  );
  const titles = new Map<string, string>();
  const add = (
    projectId: string,
    resourceId: string,
    title?: string | null,
  ) => {
    const id = key(projectId, resourceId);
    if (title && wanted.has(id) && !titles.has(id)) titles.set(id, title);
  };
  for (const resource of state.resources)
    add(resource.projectId, resource.resourceId, resource.title);
  for (const upload of state.outbox)
    if (upload.resourceId) add(upload.project, upload.resourceId, upload.title);
  for (const draft of state.drafts ?? [])
    add(draft.projectId, draft.resource.resourceId, draft.resource.title);
  return ({ projectId, resourceId, kind }: SyncReceipt) =>
    titles.get(key(projectId, resourceId)) ?? kinds[kind] ?? "Item";
}
