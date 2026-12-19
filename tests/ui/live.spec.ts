import { expect, test } from "./support/test.js";
import { openLive, photo } from "./fixtures/live.js";
import type { LibraryWindow } from "./fixtures/resource-library.js";
import type {
  Local,
  Message,
} from "../../apps/mac/src/components/sessions/live/session.js";

type TypingWindow = LibraryWindow & {
  __TAURI_INTERNALS__: {
    invoke: (
      command: string,
      args?: Record<string, unknown>,
    ) => Promise<unknown>;
  };
  typingProbe: {
    reads: number;
    renderReads: number;
    revision: number;
  };
};

test("typing in a long Live conversation leaves its transcript alone while agent updates arrive", async ({
  page,
}) => {
  await openLive(page, "queue");
  await page.evaluate(() => {
    const win = window as unknown as TypingWindow;
    const probe = { reads: 0, renderReads: 0, revision: 0 };
    win.typingProbe = probe;
    const invoke = win.__TAURI_INTERNALS__.invoke;
    const messages: Message[] = Array.from({ length: 80 }, (_, index) => ({
      role: index % 2 ? "assistant" : "user",
      text: `Conversation message ${index + 1}`,
    }));
    win.__TAURI_INTERNALS__.invoke = async (command, args) => {
      const result = await invoke(command, args);
      if (
        command !== "live_command" ||
        (args?.action !== "open" && args?.action !== "local")
      )
        return result;
      if (args.action === "local") probe.reads++;
      const tools = Array.from({ length: 128 }, (_, index) => ({
        id: `tool-${index}`,
        name: "Shell",
        position: Math.floor((index * messages.length) / 128),
        get input() {
          probe.renderReads++;
          return `Inspect step ${index}`;
        },
        output:
          index === 127 ? `Tool output ${probe.revision}` : "Previous output",
        status: index === 127 ? "running" : "completed",
      }));
      return {
        ...(result as Local),
        source: "codex",
        state: "working",
        turnId: "typing-turn",
        control: "redirect",
        connection: undefined,
        shareable: false,
        roomId: "",
        messages: messages.map((message) => ({ ...message })),
        timeline: { model: "local", effort: "high", tools },
        partial: `Incoming update ${probe.revision}`,
      } satisfies Local;
    };
  });
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const field = page.getByRole("textbox", { name: "Message", exact: true });
  await expect(field).toBeVisible();
  await expect(page.locator(".live-message")).toHaveCount(81);
  await expect(page.locator(".session-call")).toHaveCount(128);
  await expect
    .poll(() =>
      page.evaluate(
        () => (window as unknown as TypingWindow).typingProbe.reads,
      ),
    )
    .toBeGreaterThan(0);

  const running = page.locator('.session-call[data-state="running"]');
  await page
    .locator(".session-calls")
    .filter({ has: running })
    .locator("summary")
    .first()
    .click();
  await running.locator("summary").click();
  await expect(running).toHaveAttribute("open", "");
  await expect(
    running.getByText("Tool output 0", { exact: false }),
  ).toBeVisible();
  await field.focus();
  await page.evaluate(() => {
    (window as unknown as TypingWindow).typingProbe.renderReads = 0;
  });
  const draft = "A draft in a long session";
  await field.pressSequentially(draft);
  await expect(field).toHaveValue(draft);
  expect(
    await page.evaluate(
      () => (window as unknown as TypingWindow).typingProbe.renderReads,
    ),
  ).toBe(0);

  const timer = await page.evaluate(() => {
    const win = window as unknown as TypingWindow;
    return window.setInterval(() => {
      win.typingProbe.revision++;
      win.library.emitLiveChange();
    }, 65);
  });
  const appended = " while the agent is working";
  try {
    await field.pressSequentially(appended, { delay: 35 });
    await expect(field).toHaveValue(draft + appended);
    await expect(field).toBeFocused();
  } finally {
    await page.evaluate((id) => window.clearInterval(id), timer);
  }
  const latest = await page.evaluate(() => {
    const win = window as unknown as TypingWindow;
    win.library.emitLiveChange();
    return win.typingProbe.revision;
  });
  expect(latest).toBeGreaterThan(0);
  await expect(
    page.getByText(`Incoming update ${latest}`, { exact: true }),
  ).toBeVisible();
  await expect(running).toHaveAttribute("open", "");
  await expect(
    running.getByText(`Tool output ${latest}`, { exact: false }),
  ).toBeVisible();
  await expect(field).toHaveValue(draft + appended);
});

test("shared sessions appear once above private sessions and keep host controls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1160, height: 800 });
  await openLive(page, "shared");
  const list = page.locator(".live-list");
  const mine = list.getByRole("button", { name: /Review the migration/ });
  await expect(mine).toHaveCount(1);
  await expect(mine).toHaveAccessibleName(/Shared by you/);
  await expect(list.getByRole("heading")).toHaveText(["Team live"]);
  await mine.click();
  await page.getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "End Live" }).click();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "End Live" })
    .click();
  await expect(list.getByRole("heading")).toHaveText(["On this Mac"]);
  await expect(mine).toHaveAttribute("aria-current", "true");
  await expect(mine).not.toHaveAccessibleName(/Shared by/);
});

test("a teammate's session is searchable by owner and sorted ahead of this Mac", async ({
  page,
}) => {
  await openLive(page);
  const list = page.locator(".live-list");
  await expect(list.getByRole("heading")).toHaveText([
    "Team live",
    "On this Mac",
  ]);
  await expect(list.locator("h3 svg")).toHaveCount(2);
  await expect(list.getByRole("button")).toHaveCount(2);
  await page.getByPlaceholder("Search sessions").fill("Morgan");
  await expect(list.getByRole("button")).toHaveAccessibleName(
    /Fix the release checklist.*Shared by Morgan/,
  );
  await expect(list.getByRole("heading")).toHaveText(["Team live"]);
});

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
  await page
    .getByLabel("Message queue")
    .getByRole("button", { name: "Steer", exact: true })
    .click();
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

test("moving an active session keeps the same transcript and focuses the composer in one click", async ({
  page,
}) => {
  await openLive(page, "moving");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await expect(page.getByText(/The release job/)).toBeVisible();
  await page
    .getByRole("button", { name: "Continue here", exact: true })
    .click();
  await expect(page.getByRole("button", { name: "Moving…" })).toBeDisabled();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByText(/The release job/)).toBeVisible();
  await page.evaluate(() => window.dispatchEvent(new Event("finishTurn")));
  await expect(page.getByText("Ready to review.")).toHaveCount(1);
  await expect(page.locator(".live-byline")).not.toContainText("Fork");
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toBeFocused();
});

test("a pending move keeps the shared room open and can be canceled", async ({
  page,
}) => {
  await openLive(page, "waiting");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const move = page.getByRole("button", { name: "Move session", exact: true });
  await move.click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator(".live-byline")).toContainText(
    "Waiting for control",
  );
  await expect(page.locator(".live-byline")).toContainText("Sharing");
  const cancel = page.getByRole("button", { name: "Cancel move" });
  await expect(cancel).toBeFocused();
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toHaveCount(0);
  await page.getByRole("button", { name: "Session menu" }).click();
  await expect(
    page.getByRole("menuitem", { name: "Fork session" }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");
  await cancel.click();
  await expect(move).toBeEnabled();
  await expect(page.locator(".live-byline")).not.toContainText(
    "Waiting for control",
  );
});

test("a failed move can be retried and resumes in place automatically", async ({
  page,
}) => {
  await openLive(page, "released");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const move = page.getByRole("button", { name: "Move session", exact: true });
  await move.click();
  await expect(page.getByRole("alert")).toContainText(
    "Couldn’t move this session.",
  );
  await move.click();
  await expect(page.locator(".live-byline")).toContainText(
    "Waiting for control",
  );
  const share = page.getByRole("button", { name: "Share live" });
  await expect(share).toBeDisabled();
  await page.evaluate(() => window.dispatchEvent(new Event("writerClosed")));
  await expect(share).toBeEnabled();
  await expect(
    page.getByRole("textbox", { name: "Message", exact: true }),
  ).toBeFocused();
  await expect(page.getByRole("button", { name: "Cancel move" })).toHaveCount(
    0,
  );
  await expect(page.locator(".live-byline")).not.toContainText("Fork");
});

for (const mode of ["queue", "shared-queue"] as const) {
  test(`the original session accepts images through the ${mode} without steering`, async ({
    page,
  }) => {
    await openLive(page, mode);
    await page.getByRole("button", { name: /Review the migration/ }).click();
    const prompt = page.getByRole("textbox", { name: "Message", exact: true });
    await expect(
      page.getByText(/Review requests and change settings/),
    ).toBeVisible();
    await expect(
      page.locator(".session-model, .session-permission"),
    ).toHaveCount(0);
    await page.locator(".session-editor input[type=file]").setInputFiles(photo);
    await expect(
      page.getByRole("button", { name: "Preview image 1" }),
    ).toBeVisible();
    await prompt.fill("Review this image");
    await prompt.press("Enter");
    await expect(
      page.getByText(/Queued in the original session/),
    ).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Steer", exact: true }),
    ).toHaveCount(0);
    if (mode === "shared-queue") {
      await expect(
        page.getByRole("button", { name: "Cancel message" }),
      ).toHaveCount(0);
      await expect(page.getByLabel("Message queue").locator("img")).toHaveCount(
        1,
      );
    } else {
      await prompt.fill("Another message");
      await expect(
        page.getByRole("button", { name: "Send", exact: true }),
      ).toBeDisabled();
      await prompt.press("Enter");
      await expect(prompt).toHaveValue("Another message");
      await expect(
        page.getByRole("button", { name: "Share live" }),
      ).toBeDisabled();
      await page.getByRole("button", { name: "Session menu" }).click();
      await page.getByRole("menuitem", { name: "Close session" }).click();
      await expect(page.getByRole("dialog")).toContainText(
        "Unsent prompts will be discarded.",
      );
      await page.keyboard.press("Escape");
      await page.getByRole("button", { name: "Cancel message" }).click();
      await expect(
        page.getByRole("button", { name: "Send", exact: true }),
      ).toBeEnabled();
      await expect(prompt).toHaveValue("Another message");
    }
  });
}

for (const mode of ["paused", "private-active"] as const) {
  test(`continue with full controls from a ${mode} session`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 880, height: 640 });
    await openLive(page, mode);
    await expect(
      page.getByRole("button", { name: /Launch .* with Live/ }),
    ).toHaveCount(0);
    await page.getByRole("button", { name: /Review the migration/ }).click();
    const transcript = page.locator(".live-transcript");
    const button = page.getByRole("button", { name: "Continue here" });
    await expect(button).toBeInViewport({ ratio: 1 });
    await expect(
      page
        .locator(".live-heading")
        .getByRole("button", { name: "Continue here" }),
    ).toHaveCount(0);
    await expect(page.locator(".live-dock-wrap")).toBeHidden();
    const pane = await page.locator(".live-chat").boundingBox();
    const action = await button.boundingBox();
    expect(action!.x + action!.width / 2).toBeCloseTo(
      pane!.x + pane!.width / 2,
      0,
    );
    expect(pane!.y + pane!.height - action!.y - action!.height).toBe(24);
    if (mode === "private-active") {
      await transcript.evaluate((node) => node.scrollTo(0, 0));
      await expect(
        transcript.locator(".live-message").first(),
      ).toBeInViewport();
      await expect(
        transcript.locator(".live-message").last(),
      ).not.toBeInViewport();
      expect(await button.boundingBox()).toEqual(action);
    }
    await button.click();
    const prompt = page.getByRole("textbox", { name: "Message", exact: true });
    await expect(prompt).toBeFocused();
    await expect(page.getByRole("button", { name: "Cancel move" })).toHaveCount(
      0,
    );
    const byline = page.locator(".live-byline");
    await expect(byline).toContainText("Fork");
    if (mode === "private-active") {
      await expect(byline).toContainText("Original left running");
    } else {
      await expect(byline).not.toContainText("Original left running");
    }
    await expect(page.locator(".session-model")).toBeEnabled();
    await expect(page.locator(".session-permission")).toBeEnabled();
    await expect(
      page.getByText(/Review requests and change settings|After Stop/),
    ).toHaveCount(0);
    await prompt.fill("Review this change");
    await prompt.press("Enter");
    await expect(
      page.getByText("Review this change", { exact: true }),
    ).toHaveCount(1);
    await expect(page.getByText(/Queued in the original session/)).toHaveCount(
      0,
    );
  });
}

test("the session menu can explicitly start a separate conversation", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const menu = page.getByRole("button", { name: "Session menu" });
  await menu.click();
  await page.getByRole("menuitem", { name: "Fork session" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toContainText("New replies stay separate.");
  await page.keyboard.press("Escape");
  await expect(
    page.getByRole("button", { name: "Move session", exact: true }),
  ).toBeVisible();
  await menu.click();
  await page.getByRole("menuitem", { name: "Fork session" }).click();
  await dialog.getByRole("button", { name: "Fork session" }).click();
  await expect(page.locator(".live-byline")).toContainText("Fork");
  await expect(
    page.getByRole("button", { name: "Move session", exact: true }),
  ).toHaveCount(0);
});

test("a text connection keeps reviews and unsupported controls in the original app", async ({
  page,
}) => {
  await openLive(page, "peer");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move session", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await expect(page.getByText(/Text only/)).toBeVisible();
  await expect(page.locator(".session-model, .session-permission")).toHaveCount(
    0,
  );
  const prompt = page.getByRole("textbox", { name: "Message", exact: true });
  await page.locator(".session-editor input[type=file]").setInputFiles(photo);
  await expect(
    page.getByText(/Send images from the original session/),
  ).toBeVisible();
  await prompt.fill("Check after release");
  await prompt.press("Enter");
  await expect(
    page.getByRole("article").filter({ hasText: "Check after release" }),
  ).toHaveCount(1);
  await page.getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit session" }).click();
  await expect(
    dialog.getByRole("combobox", { name: "Session mode" }),
  ).toBeDisabled();
  await expect(
    dialog.getByText("Change the mode in the original session."),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Close session" }).click();
  await expect(dialog).toContainText("The original session will keep running.");
});

test("an owner reviews history, moves the session, and can veto outside Live", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move session", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await page.getByRole("button", { name: "Share live" }).click();
  await expect(dialog.getByText(/release notes are missing/)).toHaveCount(0);
  await dialog.getByText("Preview conversation").click();
  await expect(dialog.getByText(/release notes are missing/)).toBeVisible();
  await expect(
    dialog.getByRole("switch", { name: "Allow project writers to prompt" }),
  ).toBeChecked();
  await dialog.getByText("Watch-only exceptions").click();
  await dialog.getByText("Mira", { exact: true }).click();
  await dialog.getByRole("button", { name: "Share live" }).click();
  await expect(page.locator(".live-list").getByRole("heading")).toHaveText([
    "Team live",
  ]);
  await expect(page.locator(".live-option")).toHaveAccessibleName(
    /Shared by you/,
  );
  await page.getByRole("button", { name: "Session menu" }).click();
  await expect(page.getByRole("menuitem", { name: "End Live" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page
    .locator(".project-section")
    .filter({ hasText: "Sessions" })
    .click();
  await page.getByRole("button", { name: /Cancel steer/ }).click();
  await expect(page.getByText(/Morgan wants to steer/)).toHaveCount(0);
});

test("source access errors preserve sharing choices for a retry", async ({
  page,
}) => {
  await openLive(page, "restricted-source");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move session", exact: true }).click();
  await page.getByRole("button", { name: "Share live" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByText("Watch-only exceptions").click();
  await dialog.getByText("Mira", { exact: true }).click();
  const share = dialog.getByRole("button", { name: "Share live" });
  await share.click();
  await expect(
    dialog.getByText(/A linked item is missing or restricted/),
  ).toBeVisible();
  await expect(dialog.getByRole("switch", { name: "Mira" })).toBeChecked();
  await expect(dialog).not.toContainText("403:");
  await share.click();
  await expect(dialog).toHaveCount(0);
  await expect(page.locator(".live-option")).toHaveAccessibleName(
    /Shared by you/,
  );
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
  await expect(page.locator(".live-byline")).toContainText("Morgan’s Mac");
  const sender = page.getByRole("button", {
    name: "Sent by Avery",
    exact: true,
  });
  await sender.hover();
  await expect(page.getByRole("tooltip")).toHaveText("Avery");
  await sender.focus();
  await sender.press("Escape");
  await expect(page.getByRole("tooltip")).toHaveCount(0);
  const add = page.getByRole("button", { name: "Add note" }).first();
  await page.mouse.move(0, 0);
  await expect(add).toHaveCSS("opacity", "0");
  const turn = page.getByRole("article").first();
  await turn.hover();
  await expect(add).toHaveCSS("opacity", "1");
  const paragraph = turn.locator("p").first();
  await paragraph.selectText();
  await paragraph.click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Add note" })).toHaveCount(0);
  await page.evaluate(() => window.getSelection()?.removeAllRanges());
  await turn.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Add note" }).click();
  await expect(page.getByRole("textbox", { name: "Team note" })).toBeFocused();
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
  await page.getByRole("button", { name: "Move session", exact: true }).click();
  const dialog = page.getByRole("dialog");
  await page.getByRole("button", { name: "Share live" }).click();
  await expect(dialog.getByText(/without approval/)).toBeVisible();
  await expect(
    dialog.getByRole("switch", { name: "Allow project writers to prompt" }),
  ).toBeChecked();
  await dialog.getByText("Watch-only exceptions").click();
  await dialog.getByText("Mira", { exact: true }).click();
  await dialog.getByRole("button", { name: "Share live" }).click();
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();
  await expect(page.getByLabel("Pending directions")).toHaveCount(0);
  await page.getByRole("button", { name: "2 files", exact: true }).click();
  await dialog
    .getByRole("button", {
      name: "Review and share code for scripts/release.ts",
    })
    .click();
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
  const group = page.locator(".session-group").last();
  await expect(group.locator("pre")).toBeHidden();
  await group.locator(":scope > summary").click();
  const summary = group.locator(".session-call summary").last();
  await expect(summary).toContainText("failed");
  expect(
    await summary.evaluate(
      (el) => el.clientHeight < 42 && el.scrollWidth <= el.clientWidth,
    ),
  ).toBeTruthy();
  await summary.click();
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

test("the owner can change mode and rename a running session when the model list fails", async ({
  page,
}) => {
  await openLive(page, "owner");
  await expect(page.getByText("Old example")).toHaveCount(0);
  await page.getByRole("button", { name: "New chat" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Session name").fill("Review test results");
  const agent = dialog.getByRole("combobox", { name: "Local agent" });
  const access = dialog.getByRole("combobox", { name: "Session mode" });
  await expect(access).toHaveText("Full access");
  const liveSwitch = dialog.getByRole("switch", { name: "Share live" });
  await expect(liveSwitch).toBeChecked();
  await liveSwitch.uncheck();
  await agent.click();
  await page.getByRole("option", { name: "Claude" }).click();
  await expect(access).toHaveText("Bypass permissions");
  await agent.click();
  await page.getByRole("option", { name: "Codex" }).click();
  await expect(access).toHaveText("Full access");
  await expect(dialog.getByText(/outside the project/)).toBeVisible();
  await dialog.getByRole("button", { name: "Start session" }).click();
  await expect(
    page.getByRole("button", { name: "Cancel live sharing" }),
  ).toHaveCount(0);
  const mode = page.locator(".session-permission");
  await expect(mode).toContainText("Full access");
  await page.locator(".session-model").click();
  await expect(page.getByText(/Couldn’t load models/)).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  const card = page.locator(".session-pop");
  await card.getByRole("button", { name: "Local model" }).click();
  await expect(card.getByText("Select model")).toBeVisible();
  await card
    .getByRole("button", { name: "Local model", pressed: true })
    .click();
  const reasoning = page.getByRole("slider", { name: "Reasoning effort" });
  await expect(reasoning).toHaveAttribute("aria-valuetext", "High");
  await reasoning.press("ArrowLeft");
  await expect(page.locator(".session-model")).toContainText("Low");
  await mode.click();
  await page.getByRole("button", { name: "Auto mode" }).click();
  await page.getByRole("button", { name: "Confirm change" }).click();
  await expect(mode).toContainText("Auto mode");
  await page.getByRole("button", { name: "Session menu" }).click();
  await page.getByRole("menuitem", { name: "Edit session" }).click();
  await dialog.getByLabel("Session name").fill("Fix release results");
  await dialog.getByRole("combobox", { name: "Session mode" }).click();
  await page.getByRole("option", { name: "Plan mode" }).click();
  await dialog.getByRole("button", { name: "Confirm change" }).click();
  await expect(page.locator(".live-heading")).toContainText(
    "Fix release results",
  );
  await expect(mode).toContainText("Plan mode");
});

test("resuming a released session exposes local bypass, plan and auto modes independently of integrations", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  await page.getByRole("button", { name: "Move session", exact: true }).click();
  await page.locator(".session-permission").click();
  for (const name of ["Bypass permissions", "Plan mode", "Auto mode"])
    await expect(
      page.getByRole("button", { name, exact: true }).last(),
    ).toBeVisible();
  await expect(page.getByText(/Couldn’t load/)).toHaveCount(0);
});

test("an image can be previewed, edited out of a queue entry and steered", async ({
  page,
}) => {
  await openLive(page);
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  await expect(
    page.getByText(/Archived example|Disconnected example|Old example/),
  ).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Edit session" })).toHaveCount(
    0,
  );
  const editor = page.locator(".session-editor");
  await editor.locator("input[type=file]").setInputFiles([photo, photo]);
  await editor.getByRole("button", { name: "Preview image 1" }).click();
  await expect(page.getByRole("dialog").getByRole("img")).toBeVisible();
  await page.keyboard.press("Escape");
  await editor.getByRole("textbox").fill("Review this layout");
  await editor.getByRole("button", { name: "Queue", exact: true }).click();
  const queue = page.getByLabel("Message queue");
  await expect(queue.locator("img")).toHaveCount(2);
  await queue.getByRole("button", { name: "Edit Review this layout" }).click();
  await editor.getByRole("button", { name: "Remove image 2" }).click();
  await editor.getByRole("button", { name: "Save edit" }).click();
  await expect(queue.locator("img")).toHaveCount(1);
  await editor.locator("input[type=file]").setInputFiles(photo);
  await expect(
    editor.getByRole("button", { name: "Steer", exact: true }),
  ).toHaveCount(0);
  await editor.getByRole("textbox").press("Meta+Enter");
  await expect(queue.getByText(/Alex · steering/)).toBeVisible();
  await expect(queue.locator("img")).toHaveCount(2);
});

test("slow image preparation stays with the original draft", async ({
  page,
}) => {
  await openLive(page, "shared");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const editor = page.locator(".session-editor");
  const message = editor.getByRole("textbox");
  await message.fill("Earlier message");
  await message.press("Enter");
  const edit = page.getByRole("button", { name: "Edit Earlier message" });
  await expect(edit).toBeEnabled();
  await message.fill("New caption");
  await page.evaluate(() => {
    const decode = window.createImageBitmap;
    const ready = new Promise<void>((resolve) =>
      window.addEventListener("decode-test", () => resolve(), { once: true }),
    );
    window.createImageBitmap = async (file: ImageBitmapSource) => {
      await ready;
      return decode(file);
    };
  });
  await editor.locator("input[type=file]").setInputFiles({
    name: "example.png",
    mimeType: "image/png",
    buffer: Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
      "base64",
    ),
  });
  await expect(edit).toBeDisabled();
  await page.locator(".session-model").click();
  await expect(
    editor.getByRole("button", { name: "Queue", exact: true }),
  ).toBeDisabled();
  await page.evaluate(() => window.dispatchEvent(new Event("decode-test")));
  await expect(editor.locator("img")).toHaveCount(1);
  await expect(message).toHaveValue("New caption");
  await edit.click();
  await expect(editor.locator("img")).toHaveCount(0);
  await message.press("Escape");
  await expect(editor.locator("img")).toHaveCount(1);
});

test("the host answers plan questions separately from the shared queue and one-time approvals", async ({
  page,
}) => {
  await page.setViewportSize({ width: 880, height: 660 });
  await openLive(page, "questions");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const open = page.getByRole("button", { name: "Answer questions" });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Plan questions" });
  const send = dialog.getByRole("button", { name: "Send answers" });
  const preview = dialog.getByRole("radio", { name: /Preview/ });
  await expect(preview).toBeFocused();
  await expect(send).toBeDisabled();
  await preview.check();
  await dialog.getByPlaceholder("Other answer").first().fill("Sandbox");
  await expect(preview).not.toBeChecked();
  await preview.check();
  await dialog.getByRole("checkbox", { name: "Payments" }).check();
  await dialog.getByRole("checkbox", { name: "Account settings" }).check();
  await dialog.getByPlaceholder("Other answer").last().fill("Reports");
  await dialog.getByLabel("Any deployment constraints?").fill("Friday");
  await send.click();
  await expect(dialog.getByRole("alert")).toContainText("Try sending again.");
  await expect(preview).toBeChecked();
  await send.click();
  await expect(dialog).toHaveCount(0);
  await open.click();
  const privateField = dialog.getByLabel("Which code should we use?");
  await expect(privateField).toHaveAttribute("type", "password");
  await expect(privateField).toHaveValue("");
  await privateField.fill("private response");
  await dialog.getByRole("button", { name: "Skip questions" }).click();
  await page.getByRole("button", { name: "Review request" }).click();
  const review = page.getByRole("dialog", { name: "Review tool request" });
  await expect(review).toContainText("Run the release checks once");
  await review.getByRole("button", { name: "Deny" }).click();
  await expect(review).toHaveCount(0);
  await expect(page.getByText("private response")).toHaveCount(0);
  await expect(page.getByLabel("Message queue")).toHaveCount(0);
});

test("finished and streaming replies format tables and code without interrupting reading", async ({
  page,
}) => {
  await openLive(page, "formatted");
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  await expect(
    page.locator("article strong").filter({ hasText: "two sessions" }),
  ).toBeAttached();
  const table = page.getByRole("table");
  await expect(table.getByRole("columnheader")).toHaveCount(3);
  await expect(table.locator("code").first()).toHaveText("29923");
  await expect(page.getByRole("button", { name: "Copy code" })).toBeVisible();
  await page.setViewportSize({ width: 880, height: 660 });
  const transcript = page.locator(".live-transcript");
  await expect
    .poll(() =>
      transcript.evaluate(
        (view) => view.scrollHeight - view.clientHeight - view.scrollTop,
      ),
    )
    .toBeLessThan(2);
  await transcript.evaluate((element) => {
    element.scrollTop = 0;
  });
  await expect(page.getByText("Jump to live")).toHaveCount(0);
  await expect(page.getByText(/Some local sessions/)).toHaveCount(0);
  await expect(page.locator(".session-editor .session-permission")).toHaveCount(
    0,
  );
  await page.getByRole("button", { name: "Session menu" }).click();
  await expect(
    page.getByRole("dialog", { name: "Session details" }),
  ).toContainText("Morgan");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Sources 2" }).click();
  const inspector = page.getByRole("dialog", { name: "Conversation sources" });
  await expect(inspector.getByText("+2")).toBeVisible();
  await expect(inspector.getByText("−1")).toBeVisible();
  await inspector
    .getByRole("button", { name: "Shared code for scripts/release.ts" })
    .click();
  await expect(inspector.getByText("+release(checks)")).toBeVisible();
});

test("reopening access respects an owner's watch-only choice", async ({
  page,
}) => {
  await openLive(page, "shared");
  await page.getByRole("button", { name: /Review the migration/ }).click();
  const inspect = async () => {
    await page.getByRole("button", { name: "Session menu" }).click();
    await page.getByRole("menuitem", { name: "Access" }).click();
  };
  await inspect();
  const writers = page.getByRole("switch", {
    name: "Allow project writers to prompt",
  });
  await expect(writers).toBeChecked();
  await writers.click();
  await page.getByRole("button", { name: "Save access" }).click();
  await expect(writers).toHaveCount(0);
  await inspect();
  await expect(writers).not.toBeChecked();
});

test("the insert menu and slash suggestions preserve the same draft and cursor", async ({
  page,
}) => {
  await openLive(page, "formatted");
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  const field = page.getByRole("textbox", { name: "Message", exact: true });
  const options = page.getByRole("listbox", { name: "Project suggestions" });
  const plus = page.getByRole("button", {
    name: /Attach files.*skills or MCP tools/,
  });
  const search = page.getByRole("searchbox", { name: "Find MCP tools" });
  await field.fill("Review tomorrow");
  await field.evaluate((input) =>
    (input as HTMLTextAreaElement).setSelectionRange(7, 7),
  );
  await plus.press("Enter");
  await page.keyboard.press("ArrowUp");
  await expect(
    page.getByRole("button", { name: "MCP tools", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(search).toBeFocused();
  await search.press("ArrowDown");
  await expect(options.getByRole("option", { selected: true })).toContainText(
    "git/log",
  );
  await search.press("ArrowUp");
  await search.fill("missing");
  await expect(page.getByText("No matches.", { exact: true })).toBeVisible();
  await search.press("Enter");
  await expect(field).toHaveValue("Review tomorrow");
  await search.fill("pending");
  await expect(options.getByRole("option", { selected: true })).toContainText(
    "git/status",
  );
  await search.press("Enter");
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Review Use MCP tool git/status tomorrow");
  await plus.click();
  await page.getByRole("button", { name: "Skills /", exact: true }).click();
  const skills = page.getByRole("searchbox", { name: "Find skills" });
  await expect(skills).toBeFocused();
  await skills.press("Escape");
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Review Use MCP tool git/status tomorrow");
  await plus.click();
  await page.getByRole("button", { name: "Skills /", exact: true }).click();
  await skills.fill("changelog");
  await skills.press("Tab");
  await expect(field).toHaveValue(
    "Review Use MCP tool git/status $release-notes tomorrow",
  );
  await field.fill("Inspect /pending");
  await expect(options.getByRole("option")).toContainText("git/status");
  await field.press("Enter");
  await expect(field).toHaveValue("Inspect Use MCP tool git/status ");
  await plus.click();
  await page.getByRole("button", { name: "Skills /", exact: true }).click();
  await page.getByRole("button", { name: "Back to attachments" }).click();
  await page.getByRole("button", { name: "MCP tools", exact: true }).click();
  await options.getByRole("option", { name: /git\/log/ }).click();
  await expect(field).toHaveValue(
    "Inspect Use MCP tool git/status Use MCP tool git/log ",
  );
});

test("project suggestions attach in place and survive queue edits", async ({
  page,
}) => {
  await openLive(page, "formatted");
  await page.getByRole("button", { name: /Fix the release checklist/ }).click();
  const field = page.getByRole("textbox", { name: "Message", exact: true });
  const options = page.getByRole("listbox", { name: "Project suggestions" });
  await field.fill("Ask person@host about tools.");
  await expect(options).toHaveCount(0);
  await field.fill("Review tomorrow");
  await field.evaluate((input) =>
    (input as HTMLTextAreaElement).setSelectionRange(7, 7),
  );
  await field.pressSequentially("@rel");
  await expect(options.getByRole("option").first()).toContainText(
    "Prepare the changelog",
  );
  await field.press("Enter");
  await expect(field).toHaveValue("Review $release-notes tomorrow");
  await expect(page.locator(".session-token svg")).toHaveCount(1);
  await field.press("Backspace");
  await expect(field).toHaveValue("Review tomorrow");
  await field.fill("Check /release");
  await field.press("Tab");
  await expect(field).toHaveValue("Check $release-notes ");
  await field.pressSequentially("@src/");
  await field.press("ArrowDown");
  await expect(options.getByRole("option", { selected: true })).toHaveText(
    "src/release.ts",
  );
  await field.press("Enter");
  await expect(field).toHaveValue("Check $release-notes @src/release.ts ");
  await field.pressSequentially("@pending");
  await options.getByRole("option", { name: /git\/status/ }).click();
  await expect(field).toHaveValue(
    "Check $release-notes @src/release.ts Use MCP tool git/status ",
  );
  await field.press("Enter");
  await expect(page.getByLabel("Message queue")).toContainText(
    "$release-notes @src/release.ts Use MCP tool git/status",
  );
  await field.press("ArrowUp");
  await expect(page.locator(".session-token")).toHaveCount(3);
  await field.press("Escape");
  await expect(field).toHaveValue("");
});

test("a new session prepares live sharing and can stay local before the first prompt", async ({
  page,
}) => {
  await openLive(page, "owner");
  await page.getByRole("button", { name: "New chat" }).click();
  const dialog = page.getByRole("dialog");
  await expect(
    dialog.getByRole("switch", { name: "Share live" }),
  ).toBeChecked();
  await dialog.getByLabel("Session name").fill("Shared project review");
  await dialog.getByRole("button", { name: "Start session" }).click();
  await page.getByRole("button", { name: "Cancel live sharing" }).click();
  await expect(page.getByRole("button", { name: "Share live" })).toBeVisible();
});
