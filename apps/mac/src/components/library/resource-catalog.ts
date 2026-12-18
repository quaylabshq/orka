import type { ProjectResource } from "../../types.js";

export function resourceCatalog(
  shared: ProjectResource[],
  local: ProjectResource[],
): ProjectResource[] {
  const key = (resource: ProjectResource) =>
    JSON.stringify([resource.projectId, resource.resourceId]);
  const published = new Map(
    shared.map((resource) => [key(resource), resource]),
  );
  const resources = new Map(published);
  for (const resource of local) {
    const current = published.get(key(resource));
    if (!current && !resource.local) continue;
    if (
      current &&
      (current.deleted
        ? !resource.local
        : resource.local || current.revision > resource.revision)
    )
      continue;
    resources.set(key(resource), resource);
  }
  return [...resources.values()];
}

export type ResourceRow = ProjectResource & {
  skillCopies?: ProjectResource[];
};

function skillVersion(resource: ProjectResource) {
  if (
    resource.kind !== "skill" ||
    !resource.repositoryName ||
    !resource.logicalPath ||
    !resource.files?.some((file) => file.path === "SKILL.md") ||
    resource.files.some((file) => !file.hash)
  )
    return;
  const files = resource.files
    .map(
      ({ path, hash, size, executable }) =>
        [path, hash, size, executable] as const,
    )
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  return JSON.stringify([resource.projectId, resource.logicalPath, files]);
}

export function groupSkillCopies(resources: ProjectResource[]): ResourceRow[] {
  const rows: ResourceRow[] = [];
  const groups = new Map<string, { index: number; sources: Set<string> }>();
  for (const resource of resources) {
    const source = resource.repositorySourceId ?? resource.sourceId;
    const version = source && skillVersion(resource);
    if (source && version) {
      const group = groups.get(version);
      if (!group) {
        groups.set(version, { index: rows.length, sources: new Set([source]) });
      } else if (!group.sources.has(source)) {
        group.sources.add(source);
        const first = rows[group.index];
        if (first.skillCopies) first.skillCopies.push(resource);
        else rows[group.index] = { ...first, skillCopies: [first, resource] };
        continue;
      }
    }
    rows.push(resource);
  }
  return rows;
}
