// @vitest-environment jsdom
import { act, cleanup, renderHook } from "@testing-library/react";
import { useSyncExternalStore } from "react";
import { emptySyncStatus, syncStatusScope } from "./sync-status.js";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type {
  Project,
  Snapshot,
  SyncProgress,
  SyncQueueEntry,
} from "../../types.js";
import { useWorkspace } from "./use-workspace.js";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

function useWorkspaceWithStatus() {
  const workspace = useWorkspace();
  const snapshot = useSyncExternalStore(
    workspace.syncStatus.subscribe,
    workspace.syncStatus.getSnapshot,
  );
  const status =
    snapshot.scope === syncStatusScope(workspace.state)
      ? snapshot
      : emptySyncStatus;
  return { ...workspace, queue: status.queue, progress: status.progress };
}

function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((finish) => {
    resolve = finish;
  });
  return { promise, resolve };
}

const entry = (projectId: string): SyncQueueEntry => ({
  projectId,
  state: "queued",
  reason: "local",
  attempts: 0,
  notBefore: null,
});

function bridge() {
  let snapshot: Snapshot = {
    profile: "work",
    user: "alice",
    config: { apiUrl: "https://work.example", syncMinutes: 15 },
    projects: [],
    resources: [],
    bindings: [],
    conflicts: [],
    activity: [],
    outbox: [],
    errors: [],
    sync: { online: true },
    daemon: { running: true },
    devices: [],
    deviceId: "device",
    background: true,
  };
  const reads: ReturnType<typeof deferred<SyncQueueEntry[]>>[] = [];
  vi.mocked(invoke).mockImplementation((command) => {
    if (command === "snapshot")
      return Promise.resolve(structuredClone(snapshot));
    if (command === "sync_progress")
      return Promise.resolve({
        user: snapshot.user,
        progress: snapshot.syncProgress ?? null,
      });
    if (command === "sync_queue_state") {
      const read = deferred<SyncQueueEntry[]>();
      reads.push(read);
      return read.promise;
    }
    return Promise.resolve({});
  });
  return {
    reads,
    switch: (change: Partial<Snapshot>) => {
      snapshot = { ...snapshot, ...change };
    },
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.mocked(invoke).mockReset();
  vi.spyOn(document, "hidden", "get").mockReturnValue(false);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

for (const change of [
  { user: "bob" },
  { config: { apiUrl: "https://other.example", syncMinutes: 15 } },
  { profile: "personal" },
] satisfies Partial<Snapshot>[]) {
  test(`queue replies stay in their account, service and profile scope: ${JSON.stringify(change)}`, async () => {
    const native = bridge();
    const observations: {
      scope: string;
      projects: string[];
    }[] = [];
    const { result } = renderHook(() => {
      const workspace = useWorkspaceWithStatus();
      observations.push({
        scope: JSON.stringify([
          workspace.state.profile,
          workspace.state.user,
          workspace.state.config?.apiUrl,
        ]),
        projects: workspace.queue.map((job) => job.projectId),
      });
      return workspace;
    });
    await act(async () => {});
    expect(native.reads).toHaveLength(1);
    await act(async () => native.reads[0].resolve([entry("alice-project")]));
    expect(result.current.queue).toEqual([entry("alice-project")]);

    let earlier: Promise<void> = Promise.resolve();
    act(() => {
      earlier = result.current.refreshQueue();
    });
    const oldRefresh = result.current.refreshQueue;
    expect(native.reads).toHaveLength(2);
    native.switch(change);
    await act(async () => result.current.refresh());
    expect(native.reads).toHaveLength(3);
    expect(result.current.queue).toEqual([]);
    const changedScope = observations.at(-1)?.scope;
    expect(
      observations
        .filter((observation) => observation.scope === changedScope)
        .every(
          (observation) => !observation.projects.includes("alice-project"),
        ),
    ).toBe(true);

    await act(async () => native.reads[2].resolve([entry("current-project")]));
    await act(async () => {
      native.reads[1].resolve([entry("alice-late-project")]);
      await earlier;
    });
    expect(result.current.queue).toEqual([entry("current-project")]);
    await act(async () => oldRefresh());
    expect(native.reads).toHaveLength(3);
  });
}

test("an explicit refresh after Cancel wins over an earlier queue poll", async () => {
  const native = bridge();
  const { result } = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  expect(native.reads).toHaveLength(1);
  let refresh: Promise<void> = Promise.resolve();
  act(() => {
    refresh = result.current.refreshQueue();
  });
  expect(native.reads).toHaveLength(2);
  await act(async () => {
    native.reads[1].resolve([entry("remaining-project")]);
    await refresh;
  });
  await act(async () => native.reads[0].resolve([entry("cancelled-project")]));
  expect(result.current.queue).toEqual([entry("remaining-project")]);
});

test("unmount invalidates delayed queue replies and stops later refreshes", async () => {
  const native = bridge();
  const { result, unmount } = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  const refresh = result.current.refreshQueue;
  expect(native.reads).toHaveLength(1);
  unmount();
  const afterUnmount = refresh();
  expect(native.reads).toHaveLength(1);
  await act(async () => native.reads[0].resolve([entry("late-project")]));
  await afterUnmount;
  expect(native.reads).toHaveLength(1);
  expect(vi.getTimerCount()).toBe(0);
});

test("a post-action snapshot supersedes a delayed read from the previous account", async () => {
  const native = bridge();
  const { result } = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  const oldSnapshot = result.current.state;
  const pending = deferred<Snapshot>();
  vi.mocked(invoke).mockImplementationOnce(() => pending.promise);
  const oldRead = result.current.refreshSnapshot();
  await act(async () =>
    result.current.run(async () => native.switch({ user: "bob" })),
  );
  expect(result.current.state.user).toBe("bob");
  await act(async () => {
    pending.resolve(oldSnapshot);
    expect(await oldRead).toBeUndefined();
  });
  expect(result.current.state.user).toBe("bob");
});

test("reopening restores the last project even when an earlier save reply is pending", async () => {
  const native = bridge();
  const first: Project = { id: "first", name: "First", role: "owner" };
  const second: Project = { id: "second", name: "Second", role: "owner" };
  const last: Project = { id: "last", name: "Last", role: "owner" };
  const earlierReply = deferred<void>();
  const originalInvoke = vi.mocked(invoke).getMockImplementation()!;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "remember_project" && args && "projectId" in args) {
      const id = String(args.projectId);
      native.switch({ lastProjectId: id });
      return id === second.id ? earlierReply.promise : Promise.resolve();
    }
    return originalInvoke(command, args);
  });
  native.switch({ projects: [first, second, last] });
  const open = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  expect(open.result.current.project).toBe(first.id);
  await act(async () => open.result.current.setProject(second.id));
  await act(async () => open.result.current.setProject(last.id));
  expect(open.result.current.project).toBe(last.id);
  open.unmount();

  const reopened = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  expect(reopened.result.current.project).toBe(last.id);
  await act(async () => earlierReply.resolve(undefined));
  native.switch({ projects: [first] });
  await act(async () => reopened.result.current.refresh());
  expect(reopened.result.current.project).toBe(first.id);
});

test("switching accounts restores that account's project even when catalogs overlap", async () => {
  const native = bridge();
  const first: Project = { id: "first", name: "First", role: "owner" };
  const last: Project = { id: "last", name: "Last", role: "owner" };
  native.switch({ projects: [first, last], lastProjectId: last.id });
  const { result } = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  expect(result.current.project).toBe(last.id);
  const selectBeforeSwitch = result.current.setProject;

  native.switch({ user: "bob", lastProjectId: first.id });
  await act(async () => result.current.refresh());
  expect(result.current.project).toBe(first.id);
  act(() => selectBeforeSwitch(last.id));
  expect(result.current.project).toBe(first.id);
  expect(
    vi
      .mocked(invoke)
      .mock.calls.some(([command]) => command === "remember_project"),
  ).toBe(false);
});

test("fresh unchanged snapshots retain their state and update native selection ordering", async () => {
  const native = bridge();
  const first: Project = { id: "first", name: "First", role: "owner" };
  const second: Project = { id: "second", name: "Second", role: "owner" };
  native.switch({ projects: [first, second], projectSelectionEpoch: 1 });
  const { result } = renderHook(useWorkspace);
  await act(async () => {});
  const previous = result.current.state;

  native.switch({
    projectSelectionEpoch: 2,
    daemon: { running: true, heartbeat: "2026-12-19T10:30:00Z" },
  });
  await act(async () => result.current.refresh());
  expect(result.current.state).toBe(previous);

  await act(async () => result.current.setProject(second.id));
  expect(vi.mocked(invoke)).toHaveBeenCalledWith(
    "remember_project",
    expect.objectContaining({ selectionOrder: [2, 1] }),
  );

  native.switch({ projects: [first, { ...second, name: "Renamed" }] });
  await act(async () => result.current.refresh());
  expect(result.current.state.projects[1].name).toBe("Renamed");
  expect(result.current.state.projects[0]).toBe(previous.projects[0]);
  expect(result.current.state.resources).toBe(previous.resources);
});

test("sync progress and queue updates reach subscribers without rendering the workspace", async () => {
  const native = bridge();
  let renders = 0;
  const { result } = renderHook(() => {
    renders += 1;
    return useWorkspace();
  });
  await act(async () => {});
  await act(async () => native.reads[0].resolve([]));
  const workspaceRenders = renders;
  const workspace = result.current.state;
  const notices: ReturnType<typeof result.current.syncStatus.getSnapshot>[] =
    [];
  const unsubscribe = result.current.syncStatus.subscribe(() =>
    notices.push(result.current.syncStatus.getSnapshot()),
  );

  const progress = { label: "Uploading", completed: 3, total: 10 };
  native.switch({ syncProgress: progress });
  await act(async () => vi.advanceTimersByTimeAsync(500));
  await act(async () => native.reads[1].resolve([entry("queued-project")]));
  expect(result.current.syncStatus.getSnapshot()).toMatchObject({
    progress,
    queue: [entry("queued-project")],
  });
  expect(notices).toHaveLength(2);
  expect(result.current.state).toBe(workspace);
  expect(renders).toBe(workspaceRenders);
  unsubscribe();
});

test("late progress from the same account on a different service is discarded", async () => {
  const native = bridge();
  const old = deferred<{ user: string; progress: SyncProgress }>();
  const invokeBridge = vi.mocked(invoke).getMockImplementation()!;
  let first = true;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === "sync_progress" && first) {
      first = false;
      return old.promise;
    }
    return invokeBridge(command, args);
  });
  const { result } = renderHook(useWorkspaceWithStatus);
  await act(async () => {});
  const progress = { label: "Current service", completed: 1, total: 4 };
  native.switch({
    config: { apiUrl: "https://other.example", syncMinutes: 15 },
    syncProgress: progress,
  });
  await act(async () => result.current.refresh());
  expect(result.current.progress).toEqual(progress);
  await act(async () =>
    old.resolve({ user: "alice", progress: { label: "Old service" } }),
  );
  expect(result.current.progress).toEqual(progress);
});
