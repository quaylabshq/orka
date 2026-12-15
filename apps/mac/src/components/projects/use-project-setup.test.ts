// @vitest-environment jsdom
import { act, renderHook, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { afterEach, expect, test, vi } from "vitest";
import { useProjectSetup } from "./use-project-setup.js";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
  Channel: class {
    constructor(readonly onmessage: (value: unknown) => void) {}
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: async () => ["/test/atlas"],
}));
vi.mock("../ui/toasts.js", () => ({ useToastNotice: () => vi.fn() }));

const token = "ab".repeat(24);
const available = {
  status: "available",
  projectName: "Correct service",
  expiresAt: "2027-01-02T03:04:05.000Z",
};

afterEach(() => vi.resetAllMocks());

test("a legacy invite refreshes its preview when the configured service changes", async () => {
  let configuredService = "https://old.example";
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== "invite_preview") return {};
    const service =
      (args as { serviceUrl?: string }).serviceUrl ?? configuredService;
    return service === "https://old.example"
      ? { status: "unavailable" }
      : available;
  });
  const { result, rerender } = renderHook(
    ({ apiUrl }) => useProjectSetup(vi.fn(), vi.fn(), apiUrl),
    { initialProps: { apiUrl: "https://old.example" } },
  );
  await act(async () => result.current.show("join", `orka://join/${token}`));
  await waitFor(() => expect(result.current.invite?.unavailable).toBe(true));

  configuredService = "https://correct.example";
  rerender({ apiUrl: configuredService });
  await waitFor(() =>
    expect(result.current.invite?.title).toBe("Join Correct service"),
  );
  expect(result.current.invite?.unavailable).toBe(false);
  expect(invoke).toHaveBeenCalledWith("invite_preview", {
    token,
    serviceUrl: "https://correct.example",
  });
});

test("a service-bound invite keeps its own preview service when the configured service changes", async () => {
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === "invite_preview" ? available : {},
  );
  const { result, rerender } = renderHook(
    ({ apiUrl }) => useProjectSetup(vi.fn(), vi.fn(), apiUrl),
    { initialProps: { apiUrl: "https://old.example" } },
  );
  await act(async () =>
    result.current.show("join", `https://invite.example/join/${token}`),
  );
  await waitFor(() => expect(result.current.invite?.unavailable).toBe(false));
  rerender({ apiUrl: "https://correct.example" });
  expect(
    vi
      .mocked(invoke)
      .mock.calls.filter(([command]) => command === "invite_preview"),
  ).toEqual([
    ["invite_preview", { token, serviceUrl: "https://invite.example" }],
  ]);
});

type Progress = { onmessage: (value: { waiting: boolean }) => void };

function busyWorkspace() {
  let release: (outcome: { id: string } | Error) => void = () => {};
  let progress: Progress | undefined;
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== "cloud_action") return {};
    progress = (args as { onProgress: Progress }).onProgress;
    progress.onmessage({ waiting: true });
    return new Promise((resolve, reject) => {
      release = (outcome) => {
        if (outcome instanceof Error) return reject(outcome);
        progress?.onmessage({ waiting: false });
        resolve(outcome);
      };
    });
  });
  return { release: (outcome: { id: string } | Error) => release(outcome) };
}

test("one Create click waits for sync and then opens the project", async () => {
  const workspace = busyWorkspace();
  const onProject = vi.fn();
  const { result } = renderHook(() => useProjectSetup(onProject, vi.fn()));
  await act(async () => result.current.show("create"));
  act(() => result.current.setInput("Atlas"));
  let submitted: Promise<void> = Promise.resolve();
  act(() => {
    submitted = result.current.submit();
  });
  await waitFor(() => expect(result.current.waiting).toBe(true));
  expect(result.current.dialog).toBe("create");
  expect(result.current.input).toBe("Atlas");

  await act(async () => {
    workspace.release({ id: "p1" });
    await submitted;
  });
  expect(onProject).toHaveBeenCalledWith("p1");
  expect(result.current.dialog).toBeNull();
  expect(result.current.waiting).toBe(false);
  expect(
    vi
      .mocked(invoke)
      .mock.calls.filter(([command]) => command === "cloud_action"),
  ).toHaveLength(1);
});

test("cancelling while waiting for sync closes the dialog without an error", async () => {
  const workspace = busyWorkspace();
  const onProject = vi.fn();
  const onError = vi.fn();
  const { result } = renderHook(() => useProjectSetup(onProject, onError));
  await act(async () => result.current.show("create"));
  act(() => result.current.setInput("Atlas"));
  let submitted: Promise<void> = Promise.resolve();
  act(() => {
    submitted = result.current.submit();
  });
  await waitFor(() => expect(result.current.waiting).toBe(true));

  act(() => result.current.cancelWait());
  expect(result.current.cancelling).toBe(true);
  expect(invoke).toHaveBeenCalledWith("cancel_project_setup", undefined);
  await act(async () => {
    workspace.release(new Error("Cancelled while waiting for sync to finish."));
    await submitted;
  });
  expect(result.current.dialog).toBeNull();
  expect(onProject).not.toHaveBeenCalled();
  expect(onError).not.toHaveBeenCalledWith(
    expect.stringContaining("Cancelled"),
  );
});

const githubService = "https://github.example";
const folderService = "https://folder.example";

// Like the native command, this rejects a call without a service URL.
function serviceCapabilities() {
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command !== "auth_capabilities") return {};
    const apiUrl = (args as { apiUrl?: string } | undefined)?.apiUrl;
    if (!apiUrl)
      throw new Error("command auth_capabilities missing required key apiUrl");
    return { repositories: { github: apiUrl === githubService ? 1 : 0 } };
  });
}

test("without a configured service, repository setup stays off without calling auth_capabilities", () => {
  serviceCapabilities();
  const { result } = renderHook(() => useProjectSetup(vi.fn(), vi.fn()));
  expect(result.current.repositoryEnabled).toBe(false);
  expect(result.current.sourceMode).toBe("folder");
  expect(
    vi
      .mocked(invoke)
      .mock.calls.filter(([command]) => command === "auth_capabilities"),
  ).toEqual([]);
});

test("a service with GitHub repositories starts a new project from GitHub", async () => {
  serviceCapabilities();
  const { result } = renderHook(() =>
    useProjectSetup(vi.fn(), vi.fn(), githubService),
  );
  await act(async () => result.current.show("create"));
  expect(result.current.repositoryEnabled).toBe(true);
  expect(result.current.sourceMode).toBe("github");
});

test("switching to a service without GitHub repositories removes the choice", async () => {
  serviceCapabilities();
  const { result, rerender } = renderHook(
    ({ apiUrl }) => useProjectSetup(vi.fn(), vi.fn(), apiUrl),
    { initialProps: { apiUrl: githubService } },
  );
  await waitFor(() => expect(result.current.repositoryEnabled).toBe(true));
  act(() => result.current.setSourceMode("github"));
  rerender({ apiUrl: folderService });
  expect(result.current.repositoryEnabled).toBe(false);
  expect(result.current.sourceMode).toBe("folder");
  await waitFor(() =>
    expect(invoke).toHaveBeenCalledWith("auth_capabilities", {
      apiUrl: folderService,
    }),
  );
  expect(result.current.repositoryEnabled).toBe(false);
  expect(result.current.sourceMode).toBe("folder");
});

test("folders picked before the capability check returns stay selected", async () => {
  let respond: (value: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command !== "auth_capabilities") return {};
    return new Promise((resolve) => {
      respond = resolve;
    });
  });
  const { result } = renderHook(() =>
    useProjectSetup(vi.fn(), vi.fn(), githubService),
  );
  await act(async () => result.current.show("create"));
  await act(async () => result.current.selection.choose());
  await act(async () => respond({ repositories: { github: 1 } }));
  expect(result.current.repositoryEnabled).toBe(true);
  expect(result.current.sourceMode).toBe("folder");
  expect(result.current.selection.folders).toEqual(["/test/atlas"]);
});
