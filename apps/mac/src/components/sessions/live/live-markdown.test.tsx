// @vitest-environment jsdom
import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { ToastProvider } from "../../ui/toasts.js";
import { LiveMarkdown } from "./live-markdown.js";

afterEach(cleanup);

function message(text: string, streaming = false) {
  return (
    <ToastProvider scope="live-markdown">
      <LiveMarkdown text={text} streaming={streaming} />
    </ToastProvider>
  );
}

test("partial and final replies keep formatted tables and copyable fences", () => {
  const partial = [
    "## Sessions",
    "",
    "| Name | Process |",
    "| --- | ---: |",
    "| **Build** | `42` |",
    "",
    "```sh",
    "echo ready",
  ].join("\n");
  const { rerender } = render(message(partial, true));
  const table = screen.getByRole("region", { name: "Markdown table" });
  expect(table.tabIndex).toBe(0);
  expect(within(table).getByText("Build").tagName).toBe("STRONG");
  expect(within(table).getByText("42").tagName).toBe("CODE");
  const shell = screen.getByRole("group", { name: "Shell code" });
  expect(shell.textContent).toBe("echo ready\n");
  rerender(message(partial + "\necho done\n```"));
  expect(shell.textContent).toBe("echo ready\necho done\n");
  expect(screen.getByRole("button", { name: "Copy code" })).toBeTruthy();
});

test("remote content is never embedded and only web links are active", () => {
  const { container } = render(
    message(
      [
        "[Open](https://example.org/) [Local](file:///tmp) [Unsafe](javascript:alert)",
        "![Remote](https://example.org/image.png)",
        "",
        '<img src="https://example.org/raw.png">',
        "",
        "```mermaid",
        "flowchart LR",
        "  A --> B",
        "```",
      ].join("\n"),
    ),
  );
  expect(container.querySelector("img, iframe, script")).toBeNull();
  expect(screen.getAllByRole("link")).toHaveLength(1);
  expect(screen.getByRole("link").getAttribute("href")).toBe(
    "https://example.org/",
  );
  expect(screen.getByRole("group", { name: "Mermaid code" })).toBeTruthy();
});

test("oversized turns stay readable without parsing or truncating them", () => {
  const text = "**start**\n" + "x".repeat(100_000) + "\nend";
  const { container } = render(message(text));
  expect(container.textContent).toBe(text);
  expect(container.querySelector("strong")).toBeNull();
});
