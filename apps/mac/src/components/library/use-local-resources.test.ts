// @vitest-environment jsdom
import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "../platform/product-command.js";
import type { Project } from "../../types.js";
import { useLocalResources } from "./use-local-resources.js";

vi.mock("../platform/product-command.js", () => ({ invoke: vi.fn() }));

const project = {
  id: "project",
  path: "/work/app",
  sources: [],
} as never as Project;
const render = () =>
  renderHook(() =>
    useLocalResources({
      scope: "workspace",
      project,
      page: "session",
      user: "user",
      serviceOrigin: "https://service.example",
    }),
  );

afterEach(() => {
  vi.resetAllMocks();
});

test("a saved list without diagnostics loads and settles every count", async () => {
  vi.mocked(invoke).mockImplementation(async (_command, args) =>
    (args as { refresh: boolean }).refresh
      ? { resources: [], errors: [] }
      : { resources: [] },
  );
  const { result } = render();
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.pendingCounts).toEqual([]);
  expect(result.current.unsettledCounts).toEqual([]);
});

test("a list whose refresh failed stays unsettled so its count is left out", async () => {
  vi.mocked(invoke).mockImplementation(async (_command, args) => {
    if ((args as { refresh: boolean }).refresh) throw new Error("Folder gone");
    return { resources: [], errors: [] };
  });
  const { result } = render();
  await waitFor(() =>
    expect(result.current.errors).toEqual(["Error: Folder gone"]),
  );
  expect(result.current.unsettledCounts).toEqual(["session"]);
});
