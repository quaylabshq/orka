// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import React from "react";
import { afterEach, expect, test, vi } from "vitest";
import { Badge } from "./badge.js";
import { Banner } from "./banner.js";

afterEach(cleanup);

test("a badge takes only the closed set of tones", () => {
  render(
    <>
      <Badge>Draft</Badge>
      <Badge tone="danger">Conflict</Badge>
    </>,
  );
  // @ts-expect-error tones are a closed set
  expect(<Badge tone="purple">Invalid</Badge>).toBeTruthy();
  expect(screen.getByText("Draft").className).toBe("th-badge");
  expect(screen.getByText("Conflict").className).toBe(
    "th-badge th-badge--danger",
  );
});

test("an empty banner keeps its slot, and a danger banner alerts", () => {
  const { container, rerender } = render(<Banner tone="danger" />);
  expect(container.querySelector(".th-banner-slot")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();

  const onClick = vi.fn();
  rerender(
    <Banner tone="danger" action={{ label: "Retry", onClick }}>
      Sync failed
    </Banner>,
  );
  expect(screen.getByRole("alert").textContent).toContain("Sync failed");
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(onClick).toHaveBeenCalledTimes(1);
  // @ts-expect-error banners have no success tone
  expect(<Banner tone="success">Saved</Banner>).toBeTruthy();
});

test("info and warning banners announce politely", () => {
  render(<Banner tone="warning">Sync paused</Banner>);
  expect(screen.getByRole("status").textContent).toContain("Sync paused");
});
