import { useMemo } from "react";
import type { Resource } from "@portable/protocol";
import {
  defaultIndexFilters,
  indexPages,
  type IndexFilters,
} from "./index-pages.js";

type Kind = Resource["kind"];
const opening = (kind: Kind): IndexFilters => ({
  ...defaultIndexFilters,
  sort: indexPages[kind].defaultSort,
});
const initial: Record<Kind, IndexFilters> = {
  memory: opening("memory"),
  skill: opening("skill"),
  session: opening("session"),
  plan: opening("plan"),
};

export function useIndexFilters(scope: string) {
  return useMemo(() => {
    const filters = { ...initial };
    return {
      scope,
      get: (kind: Kind) => filters[kind],
      set: (kind: Kind, next: IndexFilters) => {
        filters[kind] = next;
      },
    };
  }, [scope]);
}

export type IndexFilterCache = ReturnType<typeof useIndexFilters>;
