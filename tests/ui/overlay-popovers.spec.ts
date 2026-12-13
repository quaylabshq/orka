import { test, expect, type Locator, type Page } from "./support/test.js";
import {
  addSkillsButton as addSkills,
  addSkillsCheckbox as pickSkill,
  addSkillsPopover,
  skillsIndexFixture,
} from "./fixtures/skills-index.js";
import { skillFixture, detail } from "./fixtures/skill-detail.js";
import { settingsFixture } from "./fixtures/settings.js";
import { restrictedPlansPill } from "./fixtures/lists-index.js";
import { syncAttentionFixture } from "./fixtures/sync-attention.js";
import { settled } from "./fixtures/preview-card.js";

// Popover behaviour that must survive a change of primitives: how each opens, where focus lands,
// where it goes back to, and what dismisses it. Elements are found by role and name only.
// Already pinned elsewhere: Add skills held open while adding (global-skills.spec.ts) and by a press
// on a toast (there and in overlay-nesting.spec.ts), the Restricted panel kept under its Request
// access dialog (overlay-nesting.spec.ts) and the project switcher's keys (workspace-shell.spec.ts).

const keyboardOpeners = ["Enter", "Space"] as const;

/** Nothing inside the app holds focus: the closed popover did not hand it back to its trigger. */
const expectFocusOnPage = (page: Page) =>
  expect
    .poll(() => page.evaluate(() => document.activeElement === document.body))
    .toBe(true);

async function expectEscapeReturnsFocus(
  page: Page,
  popover: Locator,
  trigger: Locator,
) {
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);
  await expect(trigger).toBeFocused();
}

test("Add skills opens by pointer and keyboard into its search and Escape returns focus", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  const trigger = addSkills(page);
  const popover = addSkillsPopover(page);
  const search = popover.getByRole("searchbox", {
    name: "Search global skills",
  });
  await trigger.click();
  await expect(search).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(search).toBeFocused();
    await expectEscapeReturnsFocus(page, popover, trigger);
  }
});

test("Add skills closes when an outside press ends, without taking focus back to its trigger", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await addSkills(page).click();
  const popover = addSkillsPopover(page);
  await expect(popover).toBeVisible();
  await page.getByRole("heading", { name: "Skills", level: 1 }).hover();
  await page.mouse.down();
  // Unlike a menu, the popover stays open while the button is held, also past any exit motion.
  await expect(popover).toBeVisible();
  await settled(popover);
  await expect(popover).toBeVisible();
  await page.mouse.up();
  await expect(popover).toHaveCount(0);
  await expectFocusOnPage(page);
});

test("while adding, Add skills keeps focus on itself through Escape and outside presses", async ({
  page,
}) => {
  await skillsIndexFixture(page, { add: "hold" });
  const trigger = addSkills(page);
  const popover = addSkillsPopover(page);
  await trigger.click();
  await pickSkill(page, "Code review").check();
  await popover
    .getByRole("button", { name: "Add 1 skill", exact: true })
    .click();
  await expect(popover).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(popover).toBeFocused();
  const heading = (await page
    .getByRole("heading", { name: "Skills", level: 1 })
    .boundingBox())!;
  await page.mouse.click(
    heading.x + heading.width / 2,
    heading.y + heading.height / 2,
  );
  await expect(popover).toBeFocused();
  await page.evaluate(() => (window as any).finishAdd());
  await expect(popover).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("an action popover opens on its first item and returns focus only after Escape", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  await skillFixture(page);
  const view = detail(page);
  const trigger = view.getByRole("button", { name: "Files, 4", exact: true });
  const popover = page.getByRole("dialog", { name: "Files", exact: true });
  const first = popover.getByRole("button", { name: /SKILL\.md/ });
  await trigger.click();
  await expect(first).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(first).toBeFocused();
    await expectEscapeReturnsFocus(page, popover, trigger);
  }
  await trigger.click();
  await view
    .getByRole("heading", { name: "issue-investigate-followup", exact: true })
    .click();
  await expect(popover).toHaveCount(0);
  await expectFocusOnPage(page);
});

test("the collapsed sidebar update popover focuses Close and dismisses like the other popovers", async ({
  page,
}) => {
  await settingsFixture(page, {
    openSettings: false,
    update: {
      installedVersion: "0.3.0",
      update: { version: "0.3.1", sha256: "a".repeat(64), notes: "Fixes." },
    },
  });
  await page.getByRole("button", { name: "Collapse sidebar" }).click();
  const trigger = page.getByRole("button", { name: "Update available" });
  const popover = page.getByRole("dialog", { name: "Available update" });
  const close = popover.getByRole("button", { name: "Close update" });
  await trigger.click();
  await expect(close).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(close).toBeFocused();
    await expectEscapeReturnsFocus(page, popover, trigger);
  }
  await trigger.click();
  await page.getByRole("heading", { level: 1 }).click();
  await expect(popover).toHaveCount(0);
  await expectFocusOnPage(page);
});

test("the Restricted pill opens a panel that takes focus and dismisses on Escape or an outside press", async ({
  page,
}) => {
  const trigger = await restrictedPlansPill(page);
  const panel = page.getByRole("dialog", {
    name: "Shared plans are restricted",
  });
  await trigger.click();
  await expect(panel).toBeFocused();
  await expectEscapeReturnsFocus(page, panel, trigger);
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(panel).toBeFocused();
    await expectEscapeReturnsFocus(page, panel, trigger);
  }
  await trigger.click();
  await page.getByRole("heading", { name: "Plans", level: 1 }).click();
  await expect(panel).toHaveCount(0);
  await expectFocusOnPage(page);
});

const projectPicker = (page: Page) =>
  page.getByRole("combobox", { name: "Select project", exact: true });
const projectOption = (page: Page, name: string) =>
  page.getByRole("option", { name, exact: true });

test("the project switcher focuses the chosen project on open and returns focus after a pointer choice", async ({
  page,
}) => {
  await settingsFixture(page, { openSettings: false });
  const trigger = projectPicker(page);
  const list = page.getByRole("listbox", { name: "Projects", exact: true });
  await trigger.click();
  await expect(projectOption(page, "Orka")).toBeFocused();
  await projectOption(page, "Website").click();
  await expect(list).toHaveCount(0);
  await expect(trigger).toContainText("Website");
  await expect(trigger).toBeFocused();
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(projectOption(page, "Website")).toBeFocused();
    await expectEscapeReturnsFocus(page, list, trigger);
  }
  await trigger.press("ArrowUp");
  await expect(projectOption(page, "Website")).toBeFocused();
  await expectEscapeReturnsFocus(page, list, trigger);
  await trigger.click();
  await page.getByRole("heading", { level: 1 }).click();
  await expect(list).toHaveCount(0);
  await expectFocusOnPage(page);
});

test("the project switcher closes before an option's menu action runs and then hands focus on", async ({
  page,
}) => {
  await settingsFixture(page, { openSettings: false, websiteRole: "owner" });
  const trigger = projectPicker(page);
  const list = page.getByRole("listbox", { name: "Projects", exact: true });
  const actions = page.getByRole("menu", {
    name: "Actions for Website",
    exact: true,
  });
  // An action that leaves focus alone returns it to the switcher's trigger.
  await trigger.click();
  await projectOption(page, "Website").press("Shift+F10");
  await actions
    .getByRole("menuitem", { name: "Open project", exact: true })
    .press("Enter");
  await expect(list).toHaveCount(0);
  await expect(trigger).toContainText("Website");
  await expect(trigger).toBeFocused();

  // An action that opens a dialog runs once the list has gone, and the dialog keeps focus.
  await trigger.click();
  await projectOption(page, "Orka").click({ button: "right" });
  await page.evaluate(() => {
    const order: string[] = [];
    (window as unknown as { order: string[] }).order = order;
    new MutationObserver(() => {
      for (const [step, present] of [
        ["list closed", !document.querySelector('[role="listbox"]')],
        [
          "dialog opened",
          Array.from(document.querySelectorAll('[role="dialog"]')).some(
            (dialog) => !dialog.querySelector('[role="listbox"]'),
          ),
        ],
      ] as const)
        if (present && !order.includes(step)) order.push(step);
    }).observe(document.body, { childList: true, subtree: true });
  });
  await page
    .getByRole("menu", { name: "Actions for Orka", exact: true })
    .getByRole("menuitem", { name: "Delete project…", exact: true })
    .click();
  const dialog = page.getByRole("dialog", { name: "Delete project?" });
  await expect(
    dialog.getByRole("textbox", { name: "Project name", exact: true }),
  ).toBeFocused();
  await expect(list).toHaveCount(0);
  expect(
    await page.evaluate(() => (window as unknown as { order: string[] }).order),
  ).toEqual(["list closed", "dialog opened"]);
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("Advanced permissions opens from the keyboard and an outside press keeps focus in the consent dialog", async ({
  page,
}) => {
  await settingsFixture(page);
  await page.evaluate(() => {
    (window as any).settingsControls.pluginRequestId = "fixture-request";
  });
  await page.getByRole("button", { name: "Connections", exact: true }).click();
  await page
    .getByRole("button", { name: "Review request", exact: true })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect to Orka",
    exact: true,
  });
  const trigger = dialog.getByRole("button", { name: "Advanced permissions" });
  const popover = dialog.getByRole("dialog", { name: "Advanced permissions" });
  const close = popover.getByRole("button", { name: "Close permissions" });
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(close).toBeFocused();
    await expectEscapeReturnsFocus(page, popover, trigger);
    await expect(dialog).toBeVisible();
  }
  await trigger.click();
  await dialog
    .getByText("This app provided its name. Access ends when it quits.")
    .click();
  await expect(popover).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(trigger).not.toBeFocused();
  await expect(
    dialog.getByRole("region", { name: "Connection details" }),
  ).toBeFocused();
});

const syncChip = (page: Page) =>
  page.getByRole("button", { name: /^Needs you, \d+ items$/ });
const syncPanel = (page: Page) =>
  page.getByRole("dialog", { name: "Sync status and notifications" });

test("the sync menu opens on Sync settings and dismisses on Escape or an outside press", async ({
  page,
}) => {
  await syncAttentionFixture(page);
  await page.goto("/");
  const trigger = syncChip(page);
  const popover = syncPanel(page);
  const settings = popover.getByRole("button", { name: "Sync settings" });
  await trigger.click();
  await expect(settings).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
  for (const key of keyboardOpeners) {
    await trigger.press(key);
    await expect(settings).toBeFocused();
    await expectEscapeReturnsFocus(page, popover, trigger);
  }
  await trigger.click();
  await page.getByRole("heading", { level: 1 }).click();
  await expect(popover).toHaveCount(0);
  await expectFocusOnPage(page);
});

test("View details opens the sync menu on the failed action, while the chip opens it as usual", async ({
  page,
}) => {
  await syncAttentionFixture(page);
  await page.goto("/");
  await page.evaluate(() => {
    window.attentionFixture.fail = { sync_now: "Cloud refused the request" };
  });
  const trigger = syncChip(page);
  const popover = syncPanel(page);
  await trigger.click();
  await popover.getByRole("button", { name: "Sync now", exact: true }).click();
  const dismiss = popover.getByRole("button", {
    name: "Dismiss Couldn’t request sync",
  });
  await expect(dismiss).toBeVisible();
  await expectEscapeReturnsFocus(page, popover, trigger);
  await trigger.click();
  await expect(
    popover.getByRole("button", { name: "Sync settings" }),
  ).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
  await page.getByRole("button", { name: "View details", exact: true }).click();
  await expect(dismiss).toBeFocused();
  await expectEscapeReturnsFocus(page, popover, trigger);
});
