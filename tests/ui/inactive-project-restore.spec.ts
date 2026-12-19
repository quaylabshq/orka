import { test, expect, type Page } from "./support/test.js";
import { settingsFixture, settingsCalls } from "./fixtures/settings.js";
import { memberViewFixture } from "./fixtures/member-view.js";

const archived = {
  id: "archived",
  name: "Archived notes",
  archivedAt: "2026-11-19T00:00:00Z",
  lifecycleRevision: 3,
};
const deleted = {
  id: "deleted",
  name: "Deleted notes",
  deletedAt: "2026-11-19T00:00:00Z",
  purgeAfter: "2026-11-26T00:00:00Z",
  lifecycleRevision: 4,
};

async function openPausedProject(page: Page, name: string) {
  const settings = page.getByRole("region", { name: "Settings", exact: true });
  await settings.getByRole("button", { name: "Projects", exact: true }).click();
  await settings
    .getByRole("listitem")
    .filter({ hasText: name })
    .getByRole("button", { name: "Details", exact: true })
    .click();
  const paused = page.getByRole("region", { name, exact: true });
  await expect(
    paused.getByRole("heading", { name: "Sync paused", exact: true }),
  ).toBeVisible();
  return paused;
}

async function restoreCalls(page: Page) {
  return (await settingsCalls(page))
    .filter((call) => call.args?.action === "restore")
    .map((call) => call.args.input);
}

async function expectBackInProject(page: Page, name: string) {
  await expect(
    page.getByRole("heading", { name: "Sync paused", exact: true }),
  ).toHaveCount(0);
  await expect(
    page.getByText("Project restored", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByRole("combobox", { name: "Select project", exact: true }),
  ).toContainText(name);
  await expect(
    page.getByRole("heading", { name: "Home", exact: true }),
  ).toBeVisible();
}

test("an owner who archived the open project restores it from the paused page", async ({
  page,
}) => {
  await settingsFixture(page, { openSettings: false });
  await page
    .getByRole("combobox", { name: "Select project", exact: true })
    .click();
  await page
    .getByRole("option", { name: "Orka", exact: true })
    .click({ button: "right" });
  await page
    .getByRole("menu", { name: "Actions for Orka", exact: true })
    .getByRole("menuitem", { name: "Archive project", exact: true })
    .click();
  await page
    .getByRole("dialog", { name: "Archive project?" })
    .getByRole("button", { name: "Archive project", exact: true })
    .click();
  const paused = page.getByRole("region", { name: "Orka", exact: true });
  await expect(paused).toContainText(
    "This project is archived by its owner. Sync will resume when it’s restored.",
  );
  await expect(paused).not.toContainText(
    "Only the project owner can restore it.",
  );
  await page.getByRole("button", { name: "Dismiss", exact: true }).click();

  await paused
    .getByRole("button", { name: "Restore project", exact: true })
    .click();
  await expectBackInProject(page, "Orka");
  expect(await restoreCalls(page)).toEqual([
    { projectId: "one", expectedRevision: 2, requestId: expect.any(String) },
  ]);
});

test("a failed restore explains the problem in plain words and retries", async ({
  page,
}) => {
  await settingsFixture(page, {
    archivedProjects: [{ ...archived, role: "owner" }],
    restoreError: "Cloud unavailable; local work stays queued",
  });
  const paused = await openPausedProject(page, "Archived notes");
  await paused
    .getByRole("button", { name: "Restore project", exact: true })
    .click();
  const retry = paused.getByRole("button", { name: "Try again", exact: true });
  await expect(paused.getByRole("alert")).toHaveText(
    "Thencee couldn’t reach the service. Check your connection and try again.",
  );
  await expect(retry).toBeEnabled();
  await expect(
    paused.getByRole("button", { name: "Restore project" }),
  ).toHaveCount(0);
  await expect(
    paused.getByRole("button", { name: "Export", exact: true }),
  ).toBeEnabled();

  await page.evaluate(() => {
    (window as any).settingsControls.restoreError =
      "409: Project changed; refresh and review it again";
  });
  await retry.click();
  await expect(paused.getByRole("alert")).toHaveText(
    "This project changed. Try again.",
  );

  await page.evaluate(() => {
    (window as any).settingsControls.restoreError = "";
  });
  await retry.click();
  await expectBackInProject(page, "Archived notes");
  expect(await restoreCalls(page)).toEqual(
    Array.from({ length: 3 }, () => ({
      projectId: "archived",
      expectedRevision: 3,
      requestId: expect.any(String),
    })),
  );
});

test("restoring is unavailable offline and returns when the Mac reconnects", async ({
  page,
}) => {
  await settingsFixture(page, {
    archivedProjects: [{ ...archived, role: "owner" }],
    offline: true,
  });
  const paused = await openPausedProject(page, "Archived notes");
  const restore = paused.getByRole("button", {
    name: "Restore project",
    exact: true,
  });
  const offline = paused.getByText(
    "You’re offline. Reconnect to restore this project.",
    { exact: true },
  );
  await expect(restore).toBeDisabled();
  await expect(offline).toBeVisible();
  await expect(
    paused.getByRole("button", { name: "Export", exact: true }),
  ).toBeEnabled();

  await page.evaluate(() => {
    (window as any).settingsState.sync.online = true;
  });
  await expect(restore).toBeEnabled();
  await expect(offline).toHaveCount(0);
  expect(await restoreCalls(page)).toEqual([]);
});

for (const [project, role] of [
  [archived, "member"],
  [deleted, "admin"],
] as const) {
  test(`a project ${role} sees that only the owner can restore a paused project`, async ({
    page,
  }) => {
    await settingsFixture(
      page,
      "deletedAt" in project
        ? { deletedProjects: [{ ...project, role }] }
        : { archivedProjects: [{ ...project, role }] },
    );
    const paused = await openPausedProject(page, project.name);
    await expect(paused).toContainText(
      "Only the project owner can restore it.",
    );
    await expect(
      paused.getByRole("button", { name: /Restore|Try again/ }),
    ).toHaveCount(0);
    await expect(
      paused.getByRole("button", { name: "Export", exact: true }),
    ).toBeEnabled();
  });
}

test("restoring shows progress and holds the other actions until it finishes", async ({
  page,
}) => {
  await settingsFixture(page, {
    deletedProjects: [{ ...deleted, role: "owner" }],
    deferRestore: true,
  });
  const paused = await openPausedProject(page, "Deleted notes");
  await paused
    .getByRole("button", { name: "Restore project", exact: true })
    .click();
  const restoring = paused.getByRole("button", {
    name: "Restoring…",
    exact: true,
  });
  await expect(restoring).toHaveAttribute("aria-busy", "true");
  await expect(restoring).toBeDisabled();
  await expect(restoring.locator(".activity-indicator")).toBeVisible();
  await expect(
    paused.getByRole("button", { name: "Export", exact: true }),
  ).toBeDisabled();
  await expect(
    paused.getByRole("button", { name: "Remove from this Mac", exact: true }),
  ).toBeDisabled();

  await page.evaluate(() => (window as any).settingsControls.finishRestore());
  await expectBackInProject(page, "Deleted notes");
  expect(await restoreCalls(page)).toEqual([
    {
      projectId: "deleted",
      expectedRevision: 4,
      requestId: expect.any(String),
    },
  ]);
});

test("purged and removed projects offer no restore, even to their owner", async ({
  page,
}) => {
  await memberViewFixture(page);
  for (const name of ["Purged notes", "Removed notes"]) {
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const paused = await openPausedProject(page, name);
    await expect(
      paused.getByRole("button", { name: /Restore|Try again/ }),
    ).toHaveCount(0);
    await expect(paused).not.toContainText("restore it");
    await expect(paused).not.toContainText("Reconnect to restore");
  }
});
