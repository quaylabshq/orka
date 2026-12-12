import { test, expect, type Locator, type Page } from "./support/test.js";
import { restrictedPlansPill } from "./fixtures/lists-index.js";
import { repositoryConnectionsFixture } from "./fixtures/repository-connections.js";
import { settingsFixture } from "./fixtures/settings.js";
import {
  addSkillsButton,
  addSkillsCheckbox,
  addSkillsPopover,
  skillsIndexFixture,
} from "./fixtures/skills-index.js";

// Selects, dialogs and overlays stacked inside one another. Already pinned
// elsewhere and not repeated here: dialog name, Escape and initial focus
// (apps/mac/src/components/ui/modal.test.tsx), dialog focus trap and return
// (state-gate.spec.ts:1268-1300), Settings listboxes on the macOS 12.0 API
// baseline (webkit-baseline.spec.ts:66-118), the invite role placeholder
// (knowledge-roles.spec.ts:1009-1045), Escape from a project menu back to the
// project list (project-context-menu.spec.ts:14-51) and Escape on the idle
// onboarding overlays (onboarding.spec.ts:1003-1043, 2787-2838).

const button = (scope: Locator | Page, name: string) =>
  scope.getByRole("button", { name, exact: true });
/**
 * An outer layer. A modal layer above it hides it from the accessibility
 * tree, so it is found by role including hidden elements; visibility is
 * still checked on screen.
 */
const outer = (page: Page, role: "dialog" | "region", name: string) =>
  page.getByRole(role, { name, exact: true, includeHidden: true });
const settingsRegion = (page: Page) => outer(page, "region", "Settings");

/**
 * Where `upper` overlaps `lower`, whether `upper` is the layer hit at the
 * centre of the overlap and at its own centre.
 */
async function paintsOver(upper: Locator, lower: Locator) {
  const a = (await upper.boundingBox())!;
  const b = (await lower.boundingBox())!;
  const left = Math.max(a.x, b.x);
  const right = Math.min(a.x + a.width, b.x + b.width);
  const top = Math.max(a.y, b.y);
  const bottom = Math.min(a.y + a.height, b.y + b.height);
  expect(right - left, "the layers overlap horizontally").toBeGreaterThan(0);
  expect(bottom - top, "the layers overlap vertically").toBeGreaterThan(0);
  const points = [
    [(left + right) / 2, (top + bottom) / 2],
    [a.x + a.width / 2, a.y + a.height / 2],
  ];
  return upper.evaluate(
    (node, points) =>
      points.map(([x, y]) => node.contains(document.elementFromPoint(x, y))),
    points,
  );
}

test("typeahead in an open permission select focuses the matching option, and Escape closes the select but not Settings", async ({
  page,
}) => {
  const settings = await settingsFixture(page);
  await button(settings, "Permissions").click();
  const access = settings.getByRole("combobox", {
    name: "Admin Skills access",
    exact: true,
  });
  await access.focus();
  await page.keyboard.press("Enter");
  const list = page.getByRole("listbox");
  await expect(list).toBeVisible();
  await page.keyboard.type("n");
  await expect(
    list.getByRole("option", { name: "No access", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  await expect(settingsRegion(page)).toBeVisible();
  await expect(access).toHaveText("Read and write");
  await page.keyboard.press("Space");
  await expect(list).toBeVisible();
  await page.keyboard.type("read o");
  await expect(
    list.getByRole("option", { name: "Read only", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(list).toHaveCount(0);
  await expect(access).toHaveText("Read only");
  await expect(access).toBeFocused();
  await expect(settingsRegion(page)).toBeVisible();
});

test("an empty select in a dialog over Settings shows its placeholder, works by keyboard, and Escape closes one layer at a time", async ({
  page,
}) => {
  const settings = await settingsFixture(page);
  await button(settings, "Profile").click();
  await settings
    .getByRole("textbox", { name: "Display name", exact: true })
    .fill("My edit");
  await page.evaluate(() => {
    Object.assign((window as any).settingsProfile, {
      displayName: "Remote edit",
      revision: "profile-2",
    });
  });
  await button(settings, "Save profile").click();
  const review = outer(page, "dialog", "Review latest profile");
  const resolve = review.getByRole("combobox", {
    name: "Resolve Display name",
    exact: true,
  });
  await expect(resolve).toHaveText("Choose");
  await expect(button(review, "Use reviewed values")).toBeDisabled();

  await resolve.focus();
  await page.keyboard.press("Enter");
  const list = page.getByRole("listbox");
  await expect(list).toBeVisible();
  expect(await paintsOver(list, review)).toEqual([true, true]);
  await page.keyboard.type("u");
  await expect(
    list.getByRole("option", { name: "Use latest", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  await expect(review).toBeVisible();
  await expect(settingsRegion(page)).toBeVisible();
  await expect(resolve).toBeFocused();
  await expect(resolve).toHaveText("Choose");

  await page.keyboard.press("ArrowDown");
  await expect(list).toBeVisible();
  await page.keyboard.type("k");
  await expect(
    list.getByRole("option", { name: "Keep my edit", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(list).toHaveCount(0);
  await expect(resolve).toHaveText("Keep my edit");
  await expect(resolve).toBeFocused();
  await expect(button(review, "Use reviewed values")).toBeEnabled();

  await page.keyboard.press("Escape");
  await expect(review).toHaveCount(0);
  await expect(settingsRegion(page)).toBeVisible();
  await expect(
    settings.getByRole("textbox", { name: "Display name", exact: true }),
  ).toHaveValue("My edit");
});

test("in Connect repository the account popover and repository select open, act by keyboard and close one layer per Escape", async ({
  page,
}) => {
  await repositoryConnectionsFixture(page, { accounts: 2 });
  await page
    .getByRole("region", { name: "Project repositories" })
    .getByRole("button", { name: "Connect repository", exact: true })
    .click();
  const picker = outer(page, "dialog", "Connect repository");
  const trigger = picker.getByRole("button", {
    name: /^GitHub account options/,
  });
  const options = page.getByRole("dialog", {
    name: "GitHub account options",
    exact: true,
  });

  await trigger.focus();
  await page.keyboard.press("Enter");
  await expect(options).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(options).toHaveCount(0);
  await expect(picker).toBeVisible();
  await expect(settingsRegion(page)).toBeVisible();
  await expect(trigger).toBeFocused();

  await trigger.click();
  await expect(options).toBeVisible();
  await options.getByRole("button", { name: "Manage GitHub access" }).focus();
  await page.keyboard.press("Enter");
  await expect(options).toHaveCount(0);
  await expect(
    picker.getByText("Choose repository access on GitHub", { exact: false }),
  ).toBeVisible();

  const repository = picker.getByRole("combobox", {
    name: "Repository",
    exact: true,
  });
  await repository.click();
  const list = page.getByRole("listbox");
  await expect(list).toBeVisible();
  expect(await paintsOver(list, picker)).toEqual([true, true]);
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  await expect(picker).toBeVisible();
  await expect(repository).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(settingsRegion(page)).toBeVisible();
});

test("a project's context menu inside the project list unwinds menu, list, then Settings with Escape", async ({
  page,
}) => {
  await settingsFixture(page);
  const picker = page.getByRole("combobox", {
    name: "Select project",
    exact: true,
  });
  await picker.click();
  const projects = page.getByRole("listbox", {
    name: "Projects",
    exact: true,
    includeHidden: true,
  });
  await page
    .getByRole("option", { name: "Website", exact: true })
    .click({ button: "right" });
  const menu = page.getByRole("menu", {
    name: "Actions for Website",
    exact: true,
  });
  await expect(menu).toBeVisible();
  expect(await paintsOver(menu, projects)).toEqual([true, true]);
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(projects).toBeVisible();
  await expect(settingsRegion(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(projects).toHaveCount(0);
  await expect(settingsRegion(page)).toBeVisible();
  await expect(picker).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(settingsRegion(page)).toHaveCount(0);
});

test("a dialog opened from the Restricted pill keeps the pill's popover, and its select closes first", async ({
  page,
}) => {
  const pill = await restrictedPlansPill(page);
  await pill.click();
  const panel = outer(page, "dialog", "Shared plans are restricted");
  await expect(panel).toBeVisible();
  // Keyboard, because WebKit does not focus a clicked button, so a pointer
  // open returns focus to the panel rather than to the button.
  await button(panel, "Request access").focus();
  await page.keyboard.press("Enter");
  const request = outer(page, "dialog", "Request access");
  await expect(request).toBeVisible();
  const permission = request.getByRole("combobox", {
    name: "Requested permission",
    exact: true,
  });
  await expect(permission).toHaveText("View only");

  await permission.click();
  const list = page.getByRole("listbox");
  await expect(list).toBeVisible();
  expect(await paintsOver(list, request)).toEqual([true, true]);
  await page.keyboard.type("c");
  await expect(
    list.getByRole("option", { name: "Can edit", exact: true }),
  ).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(permission).toHaveText("Can edit");
  await expect(request).toBeVisible();
  await expect(panel).toBeVisible();

  await permission.focus();
  await page.keyboard.press("Enter");
  await expect(list).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(list).toHaveCount(0);
  await expect(request).toBeVisible();
  await expect(panel).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(request).toHaveCount(0);
  await expect(panel).toBeVisible();
  await expect(button(panel, "Request access")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(pill).toBeFocused();
});

test("a toast over Add skills paints over it, a press on it keeps the popover open, and Escape in the popover leaves the toast", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  await skillsIndexFixture(page, { repositories: true, add: "partial" });
  await addSkillsButton(page).click();
  const popover = addSkillsPopover(page);
  for (const name of ["Code review", "Writing guide"])
    await addSkillsCheckbox(page, name).check();
  await button(popover, "Add 2 skills").click();
  const toast = page.getByRole("status").filter({ hasText: "Code review" });
  await expect(toast).toBeVisible();
  await expect(popover).toBeVisible();
  expect(await paintsOver(toast, popover)).toEqual([true, true]);
  // A press on the toast is not an outside press for the popover.
  await toast.click();
  await expect(popover).toBeVisible();

  const destination = popover.getByRole("button", {
    name: "Add to repository",
  });
  await destination.focus();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(popover).toBeVisible();
  await expect(toast).toBeVisible();
  await expect(destination).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);
  await expect(toast).toBeVisible();
});

test("a row's context menu paints over an active toast, and Escape closes the menu but keeps the toast", async ({
  page,
}) => {
  await skillsIndexFixture(page, { count: 60 });
  await addSkillsButton(page).click();
  const popover = addSkillsPopover(page);
  await addSkillsCheckbox(page, "Code review").check();
  await button(popover, "Add 1 skill").click();
  await expect(popover).toHaveCount(0);
  const toast = page.locator("[data-orka-toast]");
  await expect(toast).toBeVisible();
  // An inactive app holds the toast's timer.
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  const box = (await toast.boundingBox())!;
  await page.mouse.click(box.x - 40, box.y + 8, { button: "right" });
  const menu = page.getByRole("menu", { name: "skill actions", exact: true });
  await expect(menu).toBeVisible();
  expect(await paintsOver(menu, toast)).toEqual([true, true]);
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(toast).toBeVisible();
});

test.describe("onboarding overlays", () => {
  /** Onboarding on the given step, with discovery and background sync held until released. */
  async function onboarding(page: Page, step: "discover" | "background") {
    await page.addInitScript((step) => {
      const held: Record<string, () => void> = {};
      const hold = (name: string) =>
        new Promise<void>((resolve) => (held[name] = resolve));
      let draft: Record<string, unknown> = {
        step,
        projects: [],
        selected: [],
        folder: "",
        sharing: { memory: true, session: true, plan: true, skill: true },
      };
      const calls: { command: string; args: any }[] = [];
      Object.assign(window, {
        onboardingCalls: calls,
        release: (name: string) => held[name]?.(),
        isTauri: true,
        __TAURI_INTERNALS__: {
          transformCallback: () => 1,
          unregisterCallback: () => {},
          invoke: async (command: string, args: any = {}) => {
            if (command === "snapshot")
              return {
                user: "user",
                profile: "default",
                config: {
                  apiUrl: "https://cloud.example.test",
                  mode: "cloud",
                  cloudUrl: "https://cloud.example.test",
                  selfHostedUrl: "",
                  syncMinutes: 15,
                },
                projects: [],
                resources: [],
                drafts: [],
                bindings: [],
                conflicts: [],
                activity: [],
                outbox: [],
                errors: [],
                sync: null,
                daemon: null,
                devices: [],
                deviceId: "device",
                background: false,
                onboarding: {
                  active: true,
                  draft,
                  setup: null,
                  location: { ok: true, path: "/Applications/Orka.app" },
                },
                accountProfile: {
                  displayName: "Alex",
                  jobRole: null,
                  avatarUrl: null,
                  avatarData: null,
                  detailsSupported: true,
                  supported: true,
                },
              };
            if (command.startsWith("plugin:")) return null;
            calls.push({ command, args });
            if (command === "background_agent") {
              if (args.enabled) await hold("background");
              return {};
            }
            if (command !== "onboarding_command") return {};
            if (args.action === "checkpoint") draft = args.input;
            if (args.action === "discover") {
              await hold("discovery");
              return {
                projects: [
                  {
                    name: "Orka",
                    path: "/Users/fixture/Developer/orka",
                    displayPath: "~/Developer/orka",
                    sources: ["claude"],
                    readable: true,
                    lastActiveAt: Date.now(),
                    sessions: 3,
                  },
                ],
              };
            }
            if (args.action === "check-discovered-folders")
              return Object.fromEntries(
                args.input.paths.map((path: string) => [path, true]),
              );
            if (args.action === "progress") return draft;
            return { ok: true };
          },
        },
      });
    }, step);
    await page.goto("/");
  }

  /** Presses the pointer on the backdrop beside the dialog. */
  async function pressOutside(page: Page, dialog: Locator) {
    const box = (await dialog.boundingBox())!;
    await page.mouse.click(Math.max(8, box.x / 2), box.y + box.height / 2);
  }

  test("the project search overlay ignores outside presses and Escape while scanning", async ({
    page,
  }) => {
    await onboarding(page, "discover");
    await button(page, "Find my projects").click();
    const progress = page.getByRole("dialog", {
      name: "Fetching your projects",
    });
    await expect(progress).toBeVisible();
    await pressOutside(page, progress);
    await expect(progress).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(progress).toBeVisible();
    await page.evaluate(() => (window as any).release("discovery"));
    await expect(progress).toHaveCount(0);
  });

  test("the background sync dialog ignores outside presses, and Escape while enabling", async ({
    page,
  }) => {
    await onboarding(page, "background");
    const dialog = page.getByRole("dialog", { name: "Keep projects synced" });
    await expect(dialog).toBeVisible();
    await pressOutside(page, dialog);
    await expect(dialog).toBeVisible();
    await button(dialog, "Enable background sync").click();
    await expect(button(dialog, "Not now")).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(dialog).toBeVisible();
    expect(
      await page.evaluate(() =>
        (window as any).onboardingCalls
          .filter((call: any) => call.command === "background_agent")
          .map((call: any) => call.args.enabled),
      ),
    ).toEqual([true]);
    await page.evaluate(() => (window as any).release("background"));
    await expect(dialog).toHaveCount(0);
    await expect(
      page.getByRole("heading", { name: "Invite teammates", exact: true }),
    ).toBeVisible();
  });
});
