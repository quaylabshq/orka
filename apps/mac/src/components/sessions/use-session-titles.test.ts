// @vitest-environment jsdom
import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { invoke } from "../platform/product-command.js";
import type { ProjectResource } from "../../types.js";
import {
  useSessionTitleCache,
  useSessionTitles,
} from "./use-session-titles.js";

vi.mock("../platform/product-command.js", () => ({ invoke: vi.fn() }));

const session = (id: string) =>
  ({
    resourceId: id,
    projectId: "project",
    kind: "session",
    title: "",
    revision: 1,
    files: [],
  }) as never as ProjectResource;

afterEach(() => {
  vi.resetAllMocks();
});

test("a title that couldn’t load stays reported while a changed list loads", async () => {
  let failing = true;
  let release = () => {};
  vi.mocked(invoke).mockImplementation(async (_command, args) => {
    const { id } = args as { id: string };
    if (id === "broken") {
      if (!failing) await new Promise<void>((resolve) => (release = resolve));
      throw new Error("unreadable");
    }
    return `Title of ${id}`;
  });
  const { result, rerender } = renderHook(
    ({ resources }) =>
      useSessionTitles(resources, true, useSessionTitleCache("workspace")),
    { initialProps: { resources: [session("broken")] } },
  );
  await waitFor(() => expect(result.current.unavailable).toBe(true));

  failing = false;
  rerender({ resources: [session("broken"), session("added")] });
  expect(result.current.loading).toBe(true);
  expect(result.current.unavailable).toBe(true);

  release();
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.unavailable).toBe(true);
  expect(result.current.previews.added?.title).toBe("Title of added");
});
