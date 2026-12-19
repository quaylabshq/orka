import { startTransition, useEffect, useMemo, useState } from "react";
import {
  replaceEqualDeep,
  useQuery,
  useQueryClient,
  type QueryClient,
} from "@tanstack/react-query";
import { invoke } from "../platform/product-command.js";
import type { WorkspaceResource as Resource } from "../../types.js";
import type { Inspection } from "../../types.js";
import type { SkillMarkdown } from "./skill-markdown.js";

export type SkillSummary = Omit<SkillMarkdown, "body">;
export type SkillSummaries = Record<string, SkillSummary | null>;
const emptySummaries: SkillSummaries = {};
export const skillSummaryKey = (skill: Resource) =>
  `${skill.projectId}:${skill.resourceId}:${skill.revision}:${skill.files.find((file) => file.path === "SKILL.md")?.hash ?? ""}`;
const skillMarkdown = (scope: string, id: string, key: string) => ({
  queryKey: ["skill-markdown", scope, key],
  staleTime: Infinity,
  gcTime: Infinity,
  queryFn: async (): Promise<SkillSummary | null> => {
    const value = await invoke<Inspection>("inspect_resource", {
      id,
      file: "SKILL.md",
      conflictId: null,
    });
    if (value.content === null) return null;
    const { readSkillMarkdown } = await import("./skill-markdown.js");
    const { name, description, invalid } = readSkillMarkdown(value.content);
    return { name, description, invalid };
  },
});
const settledSummary = (
  client: QueryClient,
  scope: string,
  { id, key }: { id: string; key: string },
) => {
  const state = client.getQueryState<SkillSummary | null>(
    skillMarkdown(scope, id, key).queryKey,
  );
  return state?.status === "error" && state.data === undefined
    ? null
    : state?.data;
};

export function useSkillMetadata(skill: Resource, scope: string) {
  const key = skill.kind === "skill" ? skillSummaryKey(skill) : "";
  const { data } = useQuery({
    ...skillMarkdown(scope, skill.resourceId, key),
    enabled: Boolean(key),
  });
  return data ?? null;
}

export function useSkillSummaries(
  resources: Resource[],
  scope: string,
): SkillSummaries {
  const client = useQueryClient();
  const manifest = useMemo(
    () =>
      JSON.stringify(
        resources
          .filter((resource) => resource.kind === "skill")
          .map((skill) => ({
            id: skill.resourceId,
            key: skillSummaryKey(skill),
          })),
      ),
    [resources],
  );
  const [result, setResult] = useState<{
    scope: string;
    summaries: SkillSummaries;
  }>(() => ({ scope, summaries: emptySummaries }));
  useEffect(() => {
    const items: { id: string; key: string }[] = JSON.parse(manifest);
    let cancelled = false;
    let index = 0;
    let timer: number | undefined;
    const summaries: SkillSummaries = {};
    const remaining = items.filter((item) => {
      const cached = settledSummary(client, scope, item);
      if (cached === undefined) return true;
      summaries[item.key] = cached;
      return false;
    });
    const nextResult = () => ({ scope, summaries: { ...summaries } });
    const initial = nextResult();
    setResult((current) =>
      current.scope === scope ? replaceEqualDeep(current, initial) : initial,
    );
    const publish = () => {
      window.clearTimeout(timer);
      timer = undefined;
      const next = nextResult();
      startTransition(() =>
        setResult((current) =>
          current.scope === scope ? replaceEqualDeep(current, next) : next,
        ),
      );
    };
    async function worker() {
      while (!cancelled && index < remaining.length) {
        const item = remaining[index++];
        const settled = settledSummary(client, scope, item);
        const summary =
          settled !== undefined
            ? settled
            : await client
                .query(skillMarkdown(scope, item.id, item.key))
                .catch(() => null);
        if (!cancelled) {
          summaries[item.key] = summary;
          timer ??= window.setTimeout(publish, 64);
        }
      }
    }
    if (remaining.length)
      void Promise.all(Array.from({ length: 4 }, () => worker())).then(() => {
        if (!cancelled) publish();
      });
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [client, manifest, scope]);
  return result.scope === scope ? result.summaries : emptySummaries;
}
