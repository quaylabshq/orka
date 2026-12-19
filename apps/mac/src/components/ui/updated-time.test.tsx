// @vitest-environment jsdom
import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { UpdatedTime } from "./updated-time.js";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("relative labels advance without a render from their parent", async () => {
  vi.useFakeTimers();
  const date = new Date("2026-12-19T10:00:00Z");
  vi.setSystemTime(date);
  let parentRenders = 0;
  function Parent() {
    parentRenders++;
    return <UpdatedTime value={date.toISOString()} />;
  }
  render(<Parent />);
  expect(screen.getByText("Just now")).toBeTruthy();
  await act(async () => vi.advanceTimersByTimeAsync(60_000));
  expect(screen.getByText("1m ago")).toBeTruthy();
  expect(parentRenders).toBe(1);
});
