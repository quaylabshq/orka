import { replaceEqualDeep } from "@tanstack/react-query";
import type { Snapshot, SyncProgress, SyncQueueEntry } from "../../types.js";

export const syncStatusScope = (state: Snapshot) =>
  JSON.stringify([
    state.profile,
    state.user,
    state.config?.apiUrl,
    state.daemon?.running,
  ]);

interface SyncStatusSnapshot {
  scope: string;
  progress: SyncProgress | null;
  queue: SyncQueueEntry[];
}

export const emptySyncStatus: SyncStatusSnapshot = {
  scope: "",
  progress: null,
  queue: [],
};

export function createSyncStatus() {
  let current = emptySyncStatus;
  const listeners = new Set<() => void>();
  const publish = (next: SyncStatusSnapshot) => {
    const shared = replaceEqualDeep(current, next);
    if (shared === current) return;
    current = shared;
    for (const listener of listeners) listener();
  };
  return {
    getSnapshot: () => current,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    snapshot: (scope: string, progress: SyncProgress | null) =>
      publish({
        scope,
        progress,
        queue: current.scope === scope ? current.queue : [],
      }),
    progress: (scope: string, progress: SyncProgress | null) => {
      if (current.scope === scope) publish({ ...current, progress });
    },
    queue: (scope: string, queue: SyncQueueEntry[]) => {
      if (current.scope === scope) publish({ ...current, queue });
    },
  };
}

export type SyncStatusStore = ReturnType<typeof createSyncStatus>;
