import { expect, test } from "./support/test.js";
import { openLive } from "./fixtures/live.js";

test("a project writer can inspect sources, edit, steer and withdraw a queued prompt", async ({
  page,
}) => {
  await openLive(page);
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  await expect(page.getByText(/The release job/)).toBeVisible();
  await page.getByRole("button", { name: "Sources 2" }).click();
  await expect(
    page.getByRole("button", { name: "scripts/release.ts" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "scripts/release.ts" }).click();
  await expect(
    page.getByRole("article").filter({ hasText: "The release job" }),
  ).toBeFocused();
  const message = page.getByRole("textbox", { name: "Message", exact: true });
  await message.fill("Check the fallback.");
  await page.getByRole("button", { name: "Queue", exact: true }).click();
  await expect(message).toHaveValue("");
  await message.press("ArrowUp");
  await expect(message).toHaveValue("Check the fallback.");
  await message.press("Escape");
  await expect(message).toHaveValue("");
  await page.getByRole("button", { name: "Edit Check the fallback." }).click();
  await message.fill("Check the rollback command in the release script.");
  await page.getByRole("button", { name: "Save edit" }).click();
  await expect(
    page.getByText("Check the rollback command in the release script.", {
      exact: true,
    }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Steer", exact: true }).click();
  await expect(page.getByText(/Alex · steering/)).toBeVisible();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.getByText(/Alex · steering/)).toHaveCount(0);
  await message.fill("Check for a failing test.");
  await message.press("Meta+Enter");
  await expect(page.getByText(/Alex · steering/)).toBeVisible();
  const picker = page.waitForEvent("filechooser");
  await message.press("Meta+u");
  await (await picker).setFiles([]);
});

test("an owner reviews history, hands over control, and can veto outside Live", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move control" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Move control" }).click();
  await page.getByRole("button", { name: "Share live" }).click();
  await expect(dialog.getByText(/release notes are missing/)).toBeVisible();
  await dialog.getByText("Allow project writers to prompt").click();
  await dialog.getByText("Mira", { exact: true }).click();
  await dialog.getByRole("button", { name: "Share live" }).click();
  await expect(page.getByRole("button", { name: "End Live" })).toBeVisible();
  await page
    .locator(".project-section")
    .filter({ hasText: "Sessions" })
    .click();
  await page.getByRole("button", { name: /Cancel steer/ }).click();
  await expect(page.getByText(/Morgan wants to steer/)).toHaveCount(0);
});

test("compact, older services keep local sessions private and usable", async ({
  page,
}) => {
  await page.setViewportSize({ width: 880, height: 660 });
  await openLive(page, "disabled");
  await expect(page.getByText(/Team Live is unavailable/)).toBeVisible();
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await expect(page.getByRole("button", { name: "Share live" })).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Back to sessions" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Back to sessions" }).click();
  await expect(
    page.getByRole("button", { name: /Review the migration/ }),
  ).toBeVisible();
});

test("writer attribution and notes stay separate from agent drafts", async ({
  page,
}) => {
  await openLive(page);
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  await expect(page.getByText("Avery via Morgan’s account")).toBeVisible();
  await page.getByRole("button", { name: "Add note" }).first().click();
  await page
    .getByRole("textbox", { name: "Team note" })
    .fill("Pending team sign-off");
  await page.getByRole("button", { name: "Pin note" }).click();
  await expect(page.getByText("Pending team sign-off")).toBeVisible();
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toHaveValue("");
  await page.getByRole("button", { name: "Add to draft" }).click();
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toHaveValue("Pending team sign-off");
  await expect(page.getByLabel("Message queue")).toHaveCount(0);
});

test("the owner reviews a specific revision before offering it in a draft", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move control" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Move control" }).click();
  await page.getByRole("button", { name: "Share live" }).click();
  await expect(dialog.getByText(/Bypass permissions/)).toBeVisible();
  await dialog.getByText("Allow project writers to prompt").click();
  await dialog.getByText("Mira", { exact: true }).click();
  await dialog.getByRole("button", { name: "Share live" }).click();
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
  await expect(page.getByLabel("Pending directions")).toHaveCount(0);
  await page.getByRole("button", { name: "2 files", exact: true }).click();
  await dialog.getByRole("button", { name: "Preview lines" }).first().click();
  await expect(dialog.getByText("release.prepare()")).toBeVisible();
  await dialog.getByRole("button", { name: "Share excerpt" }).click();
  await dialog.getByRole("button", { name: "Ask about this" }).click();
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toHaveValue(/scripts\/release.ts.*aaaaaaaaaaaa\nrelease.prepare/);
  await expect(page.getByLabel("Message queue")).toHaveCount(0);
});

test("live tools, queue order and attached context stay in the conversation", async ({
  page,
}) => {
  await openLive(page);
  await expect(page.getByRole("searchbox")).toBeVisible();
  await expect(page.getByRole("button", { name: "New chat" })).toBeVisible();
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  await page.locator(".session-call summary").last().click();
  await expect(page.locator(".session-call pre").last()).toBeVisible();
  const prompt = page.getByRole("textbox", { name: "Message", exact: true });
  await prompt.fill("Unsent draft");
  await page
    .getByRole("button", { name: "Attach files, skills or MCP tools" })
    .click();
  await page.getByRole("button", { name: /Project files/ }).click();
  const search = page.getByRole("searchbox", { name: "Find project files" });
  await search.fill("releases");
  await search.press("Enter");
  await expect(prompt).toHaveValue("Unsent draft");
  await page.getByRole("button", { name: "docs/releases.md" }).click();
  await prompt.fill("Review the changes");
  await prompt.press("Enter");
  const queue = page.getByLabel("Message queue");
  await expect(queue).toContainText("@docs/releases.md");
  const dropped = await page.evaluateHandle(() => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["Dropped draft"], "draft.txt"));
    return transfer;
  });
  await prompt.dispatchEvent("dragover", { dataTransfer: dropped });
  await prompt.dispatchEvent("drop", { dataTransfer: dropped });
  await dropped.dispose();
  await page.getByRole("button", { name: "Remove draft.txt" }).click();
  await expect(queue).not.toContainText("Dropped draft");
  await page.locator(".session-editor input[type=file]").setInputFiles({
    name: "sample.md",
    mimeType: "text/plain",
    buffer: Buffer.from("A release checklist"),
  });
  await page.getByRole("button", { name: "Queue", exact: true }).click();
  await expect(queue).toContainText("A release checklist");
  await queue.getByRole("button", { name: "Prompt options" }).last().click();
  await queue.getByRole("button", { name: "Move up" }).click();
  await expect(queue.getByRole("listitem").first()).toContainText(
    "A release checklist",
  );
});
