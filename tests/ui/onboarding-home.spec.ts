import { AxeBuilder } from "@axe-core/playwright";
import {
  drawnAt,
  onboardingCalls,
  onboardingCopied,
  release,
  signedOut,
  type SignedOutOptions,
} from "./fixtures/onboarding-2.js";
import { expect, test, type Page } from "./support/test.js";
import { expectCollection } from "./support/library.js";

test.use({ viewport: { width: 1160, height: 800 } });

const checklist = (page: Page) =>
  page.getByRole("region", { name: "Finish setting up Thencee" });
const steps = (page: Page) => checklist(page).locator(".ob-home__step");
const step = (page: Page, title: string) =>
  steps(page).filter({ hasText: title });
const progress = (page: Page) => checklist(page).locator(".ob-home__progress");
const updates = (page: Page) =>
  page.getByRole("heading", { name: "Recent updates", exact: true });
const dismiss = (page: Page) =>
  checklist(page).getByRole("button", { name: "Dismiss checklist" });
const usage = async (page: Page) =>
  (await onboardingCalls(page, "record_desktop_usage")).flatMap(
    (args) => args.events as string[],
  );
const actions = async (page: Page, action: string) =>
  (await onboardingCalls(page, "onboarding_command"))
    .filter((args) => args.action === action)
    .map((args) => args.input as Record<string, unknown>);

const solo = [
  "Run your first prompt",
  "Turn on background sync",
  "Connect a GitHub repo",
  "Connect a second agent",
];
const withTeammate: SignedOutOptions["home"] = {
  teammates: ["maya"],
  skillFrom: "maya",
};

function open(
  page: Page,
  options: SignedOutOptions["home"] = {},
  more: SignedOutOptions = {},
) {
  return signedOut(page, {
    plugins: { claude: "installed", codex: "installed" },
    ...more,
    home: { ...options, draft: { backgroundAsked: true, ...options.draft } },
  });
}

async function home(
  page: Page,
  options: SignedOutOptions["home"] = {},
  more: SignedOutOptions = {},
) {
  await page.clock.setFixedTime(drawnAt);
  await open(page, options, more);
  await expect(checklist(page)).toBeVisible();
}

/** Home’s setup has mounted, which asks for agent status, and drew no checklist. */
async function closed(page: Page) {
  await expect(updates(page)).toBeVisible();
  await expect
    .poll(async () => (await actions(page, "agents")).length)
    .toBeGreaterThan(0);
  await expect(checklist(page)).toHaveCount(0);
}

async function turnOnBackgroundSync(page: Page) {
  await step(page, "Turn on background sync")
    .getByRole("button", { name: "Turn on" })
    .click();
  await page
    .getByRole("dialog", { name: "Always have the latest from your team?" })
    .getByRole("button", { name: "Turn on" })
    .click();
  await expect(page.locator(".ob-home-toast")).toHaveText(
    "Background sync is on.",
  );
}

test("a solo project lists only the steps one person can finish, with the one already done last, and has no accessibility violations", async ({
  page,
}) => {
  await home(page);
  await expect(steps(page).locator(".ob-home__title")).toHaveText(solo);
  await expect(progress(page)).toHaveText("1 of 4");
  await expect(steps(page).locator(".ob-home__action")).toHaveText([
    "Copy",
    "Turn on",
    "Connect",
  ]);
  await expect(checklist(page).getByText("Invite a teammate")).toHaveCount(0);
  await expect(checklist(page).getByText("Try a teammate’s skill")).toHaveCount(
    0,
  );
  await expect(dismiss(page)).toBeVisible();
  await expect(
    step(page, "Connect a second agent").getByRole("button"),
  ).toHaveCount(0);
  await expect(
    step(page, "Connect a second agent").getByRole("img"),
  ).toHaveAccessibleName("Done");
  await expect(updates(page)).toBeVisible();
  const first = (await checklist(page).boundingBox())!;
  const recent = (await page.locator(".home-updates").boundingBox())!;
  expect(recent.y).toBeGreaterThan(first.y + first.height);
  expect(
    (await new AxeBuilder({ page }).include(".project-home").analyze())
      .violations,
  ).toEqual([]);
});

test("at 1440 by 900 the checklist sits beside Recent updates", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await home(page);
  const list = (await checklist(page).boundingBox())!;
  const recent = (await page.locator(".home-updates").boundingBox())!;
  expect(list.width).toBe(400);
  expect(list.y).toBe(recent.y);
  expect(list.x).toBeGreaterThan(recent.x + recent.width);
});

test("nothing shared in setup adds Turn on sharing first, which opens the project’s sharing settings", async ({
  page,
}) => {
  await home(page, {
    sharing: { session: false, skill: false, memory: false, plan: false },
    draft: {
      share: {
        session: { on: false, to: "private" },
        skill: { on: false, to: "team" },
        memory: { on: false, to: "team" },
      },
    },
  });
  await expect(steps(page).locator(".ob-home__title")).toHaveText([
    "Turn on sharing",
    ...solo,
  ]);
  await expect(progress(page)).toHaveText("1 of 5");
  await step(page, "Turn on sharing")
    .getByRole("button", { name: "Turn on" })
    .click();
  await expect(
    page.getByRole("button", { name: "Settings", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.getByText("Sharing", { exact: true })).toBeVisible();
});

test("finishing the last solo step through the background sync modal closes the checklist, and it stays closed after a reload", async ({
  page,
}) => {
  await home(page, { repository: true }, { activity: { read: true } });
  await expect(progress(page)).toHaveText("3 of 4");
  await expect(steps(page).locator(".ob-home__action")).toHaveText(["Turn on"]);
  await turnOnBackgroundSync(page);
  await expect(checklist(page)).toHaveCount(0);
  await expect(updates(page)).toBeVisible();
  await page.reload();
  await closed(page);
});

test("the checklist waits for agent status before it can close", async ({
  page,
}) => {
  await home(
    page,
    { repository: true, background: true },
    { activity: { read: true }, hold: ["agents"] },
  );
  await expect(progress(page)).toHaveText("2 of 4");
  await expect(
    step(page, "Run your first prompt").getByRole("button"),
  ).toHaveText("Copy");
  await release(page);
  await expect(checklist(page)).toHaveCount(0);
  await expect(updates(page)).toBeVisible();
});

test("Dismiss closes the checklist without recording a control, and it stays closed after a reload", async ({
  page,
}) => {
  await home(page);
  await dismiss(page).click();
  await expect(checklist(page)).toHaveCount(0);
  await expect(updates(page)).toBeVisible();
  expect(
    (await usage(page)).filter((event) =>
      event.startsWith("onboarding_control_used:home"),
    ),
  ).toEqual([]);
  await page.reload();
  await closed(page);
});

test("a team project adds Invite a teammate, already done, and Try a teammate’s skill, which View opens and then counts as done until every step is", async ({
  page,
}) => {
  await home(
    page,
    { ...withTeammate, repository: true },
    {
      activity: { read: true },
    },
  );
  await expect(progress(page)).toHaveText("4 of 6");
  await expect(steps(page).locator(".ob-home__title")).toHaveText([
    "Turn on background sync",
    "Try a teammate’s skill",
    "Run your first prompt",
    "Invite a teammate",
    "Connect a GitHub repo",
    "Connect a second agent",
  ]);
  await expect(
    step(page, "Invite a teammate").getByRole("img"),
  ).toHaveAccessibleName("Done");
  await expect(
    step(page, "Try a teammate’s skill").getByRole("img"),
  ).toHaveAccessibleName("To do");
  await step(page, "Try a teammate’s skill")
    .getByRole("button", { name: "View" })
    .click();
  await expectCollection(page, "Skills");
  await expect(
    page.getByRole("heading", { name: "deploy-checklist" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(progress(page)).toHaveText("5 of 6");
  await expect(
    step(page, "Try a teammate’s skill").getByRole("img"),
  ).toHaveAccessibleName("Done");
  await turnOnBackgroundSync(page);
  await expect(checklist(page)).toHaveCount(0);
  await page.reload();
  await closed(page);
});

test("opening a teammate’s skill from Skills also counts as trying it", async ({
  page,
}) => {
  await home(page, withTeammate);
  await page.getByRole("button", { name: /^View Skills/ }).click();
  await page.getByText("deploy-checklist", { exact: true }).click();
  await expect(
    page.getByRole("heading", { name: "deploy-checklist" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(
    step(page, "Try a teammate’s skill").getByRole("img"),
  ).toHaveAccessibleName("Done");
});

test("a project dismissed while solo stays dismissed after a teammate joins", async ({
  page,
}) => {
  await home(page);
  await dismiss(page).click();
  await expect(checklist(page)).toHaveCount(0);
  await open(page, withTeammate);
  await closed(page);
  await page.getByRole("button", { name: /^View Skills/ }).click();
  await expect(
    page.getByText("deploy-checklist", { exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await closed(page);
});

test("Copy copies the first prompt and shows Copied for a moment", async ({
  page,
}) => {
  await home(page);
  await step(page, "Run your first prompt")
    .getByRole("button", { name: "Copy" })
    .click();
  await expect(
    step(page, "Run your first prompt").getByRole("button", { name: "Copied" }),
  ).toBeVisible();
  expect(await onboardingCopied(page)).toEqual([
    "Use Thencee to find what my teammates decided about auth, then follow it in this change.",
  ]);
  await page.clock.runFor(2500);
  await expect(
    step(page, "Run your first prompt").getByRole("button", { name: "Copy" }),
  ).toBeVisible();
});

test("a refused copy says so in a toast at the bottom of Home", async ({
  page,
}) => {
  await home(page, {}, { clipboard: false });
  await step(page, "Run your first prompt")
    .getByRole("button", { name: "Copy" })
    .click();
  await expect(page.getByRole("alert")).toContainText(
    "Couldn’t copy the prompt.",
  );
});

test("Connect on a GitHub repo opens the repository setup, and Connect on a second agent opens Connections", async ({
  page,
}) => {
  await home(page, {}, { plugins: { claude: "installed" } });
  await expect(
    step(page, "Connect a second agent").getByRole("button"),
  ).toHaveText("Connect");
  await step(page, "Connect a GitHub repo")
    .getByRole("button", { name: "Connect" })
    .click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await step(page, "Connect a second agent")
    .getByRole("button", { name: "Connect" })
    .click();
  await expect(
    page.getByRole("button", { name: "Settings", exact: true }),
  ).toHaveAttribute("aria-current", "page");
  await expect(
    page.getByRole("heading", { name: "Connections", level: 2 }),
  ).toBeVisible();
});

test("a server that can’t link GitHub repositories leaves that step out", async ({
  page,
}) => {
  await home(page);
  await page.evaluate(() => {
    const control = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = control.invoke;
    control.invoke = async (command, args) =>
      command === "repository_command" && args.action === "capabilities"
        ? { enabled: false }
        : invoke(command, args);
  });
  await page.getByRole("button", { name: /^View Skills/ }).click();
  await page.getByRole("button", { name: "Home", exact: true }).click();
  await expect(steps(page).locator(".ob-home__title")).toHaveText(
    solo.filter((title) => title !== "Connect a GitHub repo"),
  );
});

test("the step buttons record what was pressed without names", async ({
  page,
}) => {
  await home(page, withTeammate);
  await step(page, "Run your first prompt")
    .getByRole("button", { name: "Copy" })
    .click();
  await step(page, "Try a teammate’s skill")
    .getByRole("button", { name: "View" })
    .click();
  await expect
    .poll(async () =>
      (await usage(page)).filter((event) =>
        event.startsWith("onboarding_control_used:home"),
      ),
    )
    .toEqual([
      "onboarding_control_used:home:prompt_copy:first",
      "onboarding_control_used:home:view:none",
    ]);
  const sent = (await usage(page)).join("\n");
  for (const secret of ["acme", "maya", "deploy-checklist"])
    expect(sent).not.toContain(secret);
});

test("while the first sync runs Home’s header shows Syncing, and a problem shows Needs attention that opens the sync panel", async ({
  page,
}) => {
  await home(page, { draft: { step: "syncing" } });
  await expect(page.locator(".workspace-header .ob-state")).toHaveText(
    "Syncing",
  );
  await page.close();
});

test("a sync problem shows Needs attention in Home’s header, which opens the sync panel", async ({
  page,
}) => {
  await home(page, { draft: { step: "sync-error" } });
  const pill = page.getByRole("button", { name: "Needs attention" });
  await expect(pill).toBeVisible();
  await pill.click();
  await expect(
    page.getByRole("dialog", { name: "Sync status and notifications" }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(pill).toBeFocused();
  expect(
    (await new AxeBuilder({ page }).include(".workspace-header").analyze())
      .violations,
  ).toEqual([]);
});

test("once the first sync is done the header goes back to its usual status", async ({
  page,
}) => {
  await home(page);
  await expect(page.locator(".workspace-header .ob-state")).toHaveCount(0);
  await expect(page.locator(".workspace-header .sync-status")).toBeVisible();
  expect(await actions(page, "adjust")).toEqual([]);
});
