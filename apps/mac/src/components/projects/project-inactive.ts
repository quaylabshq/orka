import { createRequestId } from "../../lib/request-id.js";
import type { Project } from "../../types.js";
import { invoke } from "../platform/product-command.js";

export type InactiveReason = "archived" | "deleted" | "purged" | "removed";

export function inactiveReason(project: Project): InactiveReason | null {
  if (project.purged) return "purged";
  if (project.revoked || project.detachedAt) return "removed";
  if (project.deletedAt) return "deleted";
  if (project.archivedAt) return "archived";
  return null;
}

export function changeProjectArchive(
  target: Project,
  action: "archive" | "restore",
) {
  return invoke("project_command", {
    action,
    input: {
      projectId: target.id,
      requestId: createRequestId(),
      expectedRevision: target.lifecycleRevision ?? 0,
    },
  });
}

function restoreDeadline(project: Project): string | null {
  const value = project.purgeAfter;
  if (!value) return null;
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleDateString(undefined, {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

function changeCount(count = 0): number {
  return Number.isFinite(count) && count > 0 ? Math.floor(count) : 0;
}

export function inactiveMessage(project: Project): string {
  switch (inactiveReason(project)) {
    case "archived":
      return "This project is archived by its owner. Sync will resume when it’s restored.";
    case "deleted": {
      const deadline = restoreDeadline(project);
      const reason = "This project is deleted by its owner.";
      if (!deadline) return reason;
      const held = changeCount(project.heldChanges);
      const waiting =
        held > 0
          ? `${held} ${held === 1 ? "change is" : "changes are"} queued to sync if restored by ${deadline}.`
          : `Sync can resume if the project is restored by ${deadline}.`;
      return `${reason} Thencee keeps capturing your changes on this Mac. ${waiting} Captured edits become local drafts if the project is purged.`;
    }
    case "purged":
      return "This project was permanently deleted. Its shared content is no longer available.";
    case "removed":
      return "Access to this project was removed.";
    default:
      return "";
  }
}

const restoreProblems: [RegExp, string][] = [
  [
    /^Cloud unavailable; local work stays queued$/,
    "Thencee couldn’t reach the service. Check your connection and try again.",
  ],
  [
    /^409: The project restore window has expired/,
    "This project can no longer be restored. Its restore window has ended.",
  ],
  [/^409: /, "This project changed. Try again."],
  [/^403: /, "Only the project owner can restore it."],
  [
    /^Another operation is in progress\. Try again shortly\.$/,
    "Another operation is in progress. Try again shortly.",
  ],
];

export function restoreProblem(error: unknown): string {
  const text = String(error).replace(/^Error:\s*/, "");
  return (
    restoreProblems.find(([pattern]) => pattern.test(text))?.[1] ??
    "Couldn’t restore this project. Try again."
  );
}

export function removalWarning(project?: Project): string {
  const pending = changeCount(project?.pendingChanges);
  const included = pending
    ? `${pending} pending ${pending === 1 ? "change" : "changes"}`
    : "pending changes";
  return `Export first to save captured project content. Removing this project clears cached files and ${included} on this Mac. Saved local drafts and your project folders stay on disk.`;
}
