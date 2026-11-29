import type { ReviewRequest, SessionConflict } from "@portable/protocol";
import type {
  Binding,
  LocalDraft,
  ProjectResource,
  Snapshot,
} from "../types.js";
import { actionableRequest, visibleRequest } from "../lib/features.js";

export const bindingResourceId = (binding: Binding) =>
  binding.resourceId ?? binding.base?.resourceId;
export const bindingProjectId = (binding: Binding) =>
  binding.projectId ?? binding.base?.projectId;

function uniqueResourceId(ids: (string | undefined | null)[]) {
  const unique = [...new Set(ids.filter((id): id is string => Boolean(id)))];
  return unique.length === 1 ? unique[0] : undefined;
}

export function latestProjectDrafts(drafts: LocalDraft[], projectId: string) {
  const latest = new Map<string, LocalDraft>();
  for (const draft of drafts) {
    if (draft.projectId !== projectId) continue;
    const previous = latest.get(draft.resource.resourceId);
    if (
      !previous ||
      (draft.updatedAt ?? draft.createdAt) >
        (previous.updatedAt ?? previous.createdAt)
    )
      latest.set(draft.resource.resourceId, draft);
  }
  return [...latest.values()];
}

export interface AttentionItem {
  key: string;
  title: string;
  resourceId?: string;
  kind?: ProjectResource["kind"];
  messages: string[];
  errors: Snapshot["errors"];
  paths: string[];
  requests: ReviewRequest[];
  conflicts: SessionConflict[];
  uploads: Snapshot["outbox"];
  binding?: Binding;
  draft?: LocalDraft;
}

export interface ProjectAttention {
  items: AttentionItem[];
  waitingRequests: ReviewRequest[];
  historyRequests: ReviewRequest[];
}

const skillConflictMessages = new Set([
  "Local skill edits preserved; resolve them before applying the shared update",
  "Skill copies differ between .agents/skills and .claude/skills. Review and align them to resume this skill's sync; both local copies are preserved.",
]);
export const isSkillConflictMessage = (message: string) =>
  skillConflictMessages.has(message);

/** Local history the service could not attribute to a project. */
export const accountIssues = (state: Snapshot) =>
  state.errors.filter((error) =>
    error.source.startsWith("history:unattributed:"),
  );

/** One attention item per resource, regardless of how many local records describe it. */
export function projectAttention(
  state: Snapshot,
  projectId: string,
): ProjectAttention {
  const resources = new Map(state.resources.map((r) => [r.resourceId, r]));
  const items = new Map<string, AttentionItem>();
  const outbox = state.outbox.filter((entry) => entry.project === projectId);
  const requests = (state.reviewRequests ?? []).filter(
    (request) => request.projectId === projectId && visibleRequest(request),
  );
  const allDrafts = (state.drafts ?? []).filter(
    (d) => d.projectId === projectId,
  );
  const knownResources = new Map(
    [
      ...allDrafts.map((draft) => draft.resource),
      ...state.resources.filter((resource) => resource.projectId === projectId),
    ].map((resource) => [resource.resourceId, resource]),
  );
  const errorResourceId = (source: string): string | undefined => {
    if (knownResources.has(source)) return source;
    const installation = `${projectId}:installation:`;
    if (source.startsWith(installation)) {
      const id = source.slice(installation.length);
      return knownResources.has(id) ? id : undefined;
    }
    const publication = `${projectId}:publish:`;
    if (source.startsWith(publication)) {
      const id = source.slice(publication.length);
      return uniqueResourceId([
        ...requests
          .filter((request) => request.id === id)
          .map((request) => request.resourceId),
        ...outbox
          .filter((upload) => upload.id === id)
          .map((upload) => upload.resourceId),
        ...allDrafts
          .filter((draft) =>
            [
              draft.id,
              draft.requestId,
              draft.request?.id,
              draft.submission?.id,
            ].includes(id),
          )
          .map(
            (draft) =>
              draft.submission?.resource?.resourceId ??
              draft.request?.resourceId ??
              draft.resource.resourceId,
          ),
      ]);
    }
    const prefix = `${projectId}:`;
    if (!source.startsWith(prefix)) return;
    const scan = /^(?:(?:source:)?([^:]+):)?scan:(.+)$/.exec(
      source.slice(prefix.length),
    );
    if (!scan) return;
    const [, sourceId, target] = scan;
    return uniqueResourceId(
      [...knownResources.values()]
        .filter((resource) => {
          if (resource.sourceId !== sourceId) return false;
          if (target.startsWith("skills/"))
            return (
              resource.kind === "skill" &&
              resource.logicalPath === target.slice("skills/".length)
            );
          if (target.startsWith("instructions/"))
            return (
              resource.kind === "memory" && resource.logicalPath === target
            );
          if (target.startsWith("plan:")) {
            const embedded =
              /^plan:(codex|claude)\/([^/]+)\/(plan|progress)\.md$/.exec(
                target,
              );
            return (
              embedded !== null &&
              resource.kind === "plan" &&
              resource.source === embedded[1] &&
              resource.logicalPath ===
                `${embedded[1]}/sessions/${embedded[2]}/${embedded[3]}.md`
            );
          }
          if (resource.resourceId === target) return true;
          const path =
            target.startsWith("/") &&
            ["session", "plan"].includes(resource.kind)
              ? target
              : undefined;
          return (
            path !== undefined &&
            state.bindings.some(
              (binding) =>
                bindingProjectId(binding) === projectId &&
                bindingResourceId(binding) === resource.resourceId &&
                binding.paths?.includes(path),
            )
          );
        })
        .map((resource) => resource.resourceId),
    );
  };
  const activeDrafts = latestProjectDrafts(
    allDrafts.filter(
      (draft) =>
        !draft.automaticSharing && ["local", "stale"].includes(draft.status),
    ),
    projectId,
  );
  const item = (key: string, resourceId?: string, title?: string) => {
    const resource = resourceId
      ? (resources.get(resourceId) ?? knownResources.get(resourceId))
      : undefined;
    const existing = items.get(key);
    if (existing) return existing;
    const result: AttentionItem = {
      key,
      resourceId,
      title: resource?.title ?? title ?? "Sync issue",
      kind: resource?.kind,
      messages: [],
      errors: [],
      paths: [],
      requests: [],
      conflicts: [],
      uploads: [],
    };
    items.set(key, result);
    return result;
  };
  for (const request of requests) {
    if (!actionableRequest(request)) continue;
    const key = request.resourceId ?? `request:${request.id}`;
    item(key, request.resourceId, request.title).requests.push(request);
  }
  for (const conflict of state.conflicts) {
    if (resources.get(conflict.resourceId)?.projectId !== projectId) continue;
    item(conflict.resourceId, conflict.resourceId).conflicts.push(conflict);
  }
  for (const binding of state.bindings) {
    const resourceId = bindingResourceId(binding);
    if (
      bindingProjectId(binding) !== projectId ||
      !resourceId ||
      !resources.has(resourceId) ||
      !["review_pending", "update_available", "locally_modified"].includes(
        binding.installationState ?? "",
      )
    )
      continue;
    const entry = item(resourceId, resourceId);
    entry.binding = binding;
    entry.paths.push(...(binding.paths ?? []));
  }
  for (const draft of activeDrafts) {
    const entry = item(
      draft.resource.resourceId,
      draft.resource.resourceId,
      draft.resource.title,
    );
    entry.draft = draft;
    entry.kind ??= draft.resource.kind;
  }
  for (const upload of outbox) {
    if (!upload.error) continue;
    const entry = item(
      upload.resourceId ?? `upload:${upload.id}`,
      upload.resourceId ?? undefined,
      upload.title ?? "Failed upload",
    );
    entry.kind ??= upload.kind ?? undefined;
    entry.uploads.push(upload);
    entry.messages.push(upload.error);
  }
  for (const error of state.errors) {
    const resourceId = errorResourceId(error.source);
    if (
      !resourceId &&
      error.source !== projectId &&
      !error.source.startsWith(projectId + ":")
    )
      continue;
    const entry = item(
      resourceId ?? `issue:${error.source}`,
      resourceId,
      resourceId
        ? undefined
        : error.source === projectId
          ? "Project sync"
          : error.source.slice(projectId.length + 1),
    );
    entry.errors.push(error);
    entry.messages.push(error.error);
  }
  for (const entry of items.values()) {
    entry.messages = [...new Set(entry.messages)];
    entry.paths = [...new Set(entry.paths)];
  }
  return {
    items: [...items.values()],
    waitingRequests: requests.filter(
      (r) => r.status === "pending" && !r.canReview,
    ),
    historyRequests: requests.filter((r) => r.status !== "pending"),
  };
}
