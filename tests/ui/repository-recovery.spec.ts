import { expect, test } from "./support/test.js";
import {
  coveringSource,
  duplicateSourceRows,
  settingsCalls,
  settingsFixture,
} from "./fixtures/settings.js";

const desktop = {
  id: "desktop",
  name: "desktop",
  path: "/Projects/desktop",
  folderState: "repository-conflict",
  remoteKey: "a".repeat(64),
} as const;

test("covered local folders are unavailable before connecting the remaining folders", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [coveringSource],
    repositoryRecovery: "folder-overlap",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  const covered = dialog.getByRole("checkbox", { name: /^notes-app/ });
  const connect = dialog.getByRole("button", { name: "Connect folders" });
  await covered.click();
  await expect(covered).toBeDisabled();
  await expect(covered).toBeFocused();
  await covered.press("Space");
  await expect(covered).not.toBeChecked();
  await expect(connect).toBeDisabled();
  await expect(
    dialog.getByText("A connected source folder already covers this location"),
  ).toBeVisible();

  await dialog.getByRole("checkbox", { name: /^docs/ }).check();
  await expect(dialog.getByText("New source", { exact: true })).toBeVisible();
  await connect.click();
  await expect(dialog.getByText("Connected", { exact: true })).toBeVisible();
  await expect(
    dialog.getByRole("switch", { name: "Allow separate sources" }),
  ).toHaveCount(0);
  expect(
    (await settingsCalls(page))
      .filter(({ args }) => args.action === "attach-folder")
      .map(({ args }) => args.input.path),
  ).toEqual(["/Projects/docs"]);
});

test("a failed recheck keeps known covered folders unavailable", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [coveringSource],
    repositoryRecovery: "folder-overlap",
    failFolderReviewAfterFirst: true,
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  const covered = dialog.getByRole("checkbox", { name: /^notes-app/ });
  await covered.click();
  await expect(covered).toBeDisabled();
  await dialog.getByRole("checkbox", { name: /^docs/ }).check();
  await expect(
    dialog.getByRole("button", { name: "Connect folders" }),
  ).toBeEnabled();
  await expect(covered).toBeDisabled();
  await expect(covered).not.toBeChecked();
  await expect(
    dialog.getByText("A connected source folder already covers this location"),
  ).toBeVisible();
});

test("a folder that becomes covered after review does not offer a separate connection", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    repositoryRecovery: "folder-overlap-after-review",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  const covered = dialog.getByRole("checkbox", { name: /^notes-app/ });
  await covered.check();
  await expect(dialog.getByText("New source", { exact: true })).toBeVisible();
  const connect = dialog.getByRole("button", { name: "Connect folders" });
  await connect.click();
  await expect(covered).toBeDisabled();
  await expect(covered).not.toBeChecked();
  await expect(connect).toBeDisabled();
  await expect(
    dialog.getByRole("switch", { name: "Allow separate sources" }),
  ).toHaveCount(0);
});

test("adding local folders keeps the folders that connect when one needs attention", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    repositoryRecovery: "folder-selection",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  await expect(dialog.getByText("2 repositories found.")).toHaveAttribute(
    "role",
    "status",
  );
  await dialog.getByRole("checkbox", { name: /^desktop/ }).check();
  await dialog.getByRole("checkbox", { name: /^docs/ }).check();
  await expect(
    dialog.getByText("Needs checking", { exact: true }),
  ).toBeVisible();
  await expect(dialog.getByText("New source", { exact: true })).toBeVisible();
  const link = dialog.getByRole("switch", {
    name: "Link GitHub repositories",
  });
  await expect(link).not.toBeChecked();
  const connect = dialog.getByRole("button", {
    name: "Connect folders",
  });
  await connect.click();
  const folders = dialog.getByRole("group", { name: "Folders" });
  await expect(folders.getByRole("status").nth(0)).toHaveText(
    "Choose where to connect this folder.",
  );
  await expect(folders.getByRole("status").nth(1)).toHaveText("Connected");
  await link.check();
  await expect(
    dialog.getByRole("switch", { name: "Allow separate sources" }),
  ).toHaveCount(0);
  await folders.getByRole("button", { name: "Add as new source" }).click();
  await expect(folders.getByRole("status").nth(0)).toHaveText("Connected");
  await expect(connect).toBeDisabled();
  const attempts = (await settingsCalls(page))
    .filter(({ args }) => args.action === "attach-folder")
    .map(({ args }) => [
      args.input.path,
      args.input.rememberGitHub,
      args.input.separateOnUnavailable,
    ]);
  expect(attempts).toEqual([
    ["/Projects/desktop", undefined, undefined],
    ["/Projects/docs", undefined, undefined],
    ["/Projects/desktop", true, true],
  ]);
});

test("choosing a source reviews only that folder and returns to the original list", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    repositoryRecovery: "folder-selection",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  await dialog.getByRole("checkbox", { name: /^desktop/ }).check();
  await dialog.getByRole("checkbox", { name: /^docs/ }).check();
  await dialog.getByRole("button", { name: "Connect folders" }).click();
  await dialog
    .getByRole("combobox", { name: "Source for /Projects/desktop" })
    .click();
  await page.getByRole("option", { name: "desktop" }).click();
  const review = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await expect(review.getByRole("status")).toContainText("shared history");
  await review.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(dialog.getByText("Connected", { exact: true })).toHaveCount(2);
  const operations = (await settingsCalls(page)).map(({ args }) => args);
  expect(
    operations
      .filter(({ action }) => action === "attach-folder")
      .map(({ input }) => input.path),
  ).toEqual(["/Projects/desktop", "/Projects/docs"]);
  expect(
    operations
      .filter(({ action }) => action === "verify-source-folder")
      .map(({ input }) => input.path),
  ).toEqual(["/Projects/desktop"]);
});

test("an extra checkout is skipped without claiming that both paths sync", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [{ ...desktop, folderState: "connected" }],
    repositoryRecovery: "folder-duplicate",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Add folders" }).click();
  const connect = dialog.getByRole("button", { name: "Connect folders" });
  await connect.click();
  await expect(
    dialog.getByText("Skipped · Already connected at /Projects/desktop."),
  ).toBeVisible();
  await expect(dialog.getByRole("checkbox")).not.toBeChecked();
  await expect(connect).toBeDisabled();
  await expect(
    dialog.getByRole("button", { name: "Add as new source" }),
  ).toHaveCount(0);
});

test("same-named local sources can be distinguished without connecting to GitHub", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: ["alpha", "bravo"].map((id) => ({
      id,
      name: "desktop",
      path: null,
      folderState: "locate",
    })),
    repositoryRecovery: "folder-selection",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Scan parent folder" }).click();
  await dialog.getByRole("checkbox", { name: /^desktop/ }).check();
  await dialog.getByRole("button", { name: "Connect folders" }).click();
  await dialog
    .getByRole("combobox", { name: "Source for /Projects/desktop" })
    .click();
  await page.getByRole("option", { name: "desktop · bravo" }).click();
  await expect(dialog.getByText("Connected", { exact: true })).toBeVisible();
  const operations = (await settingsCalls(page)).map(({ args }) => args);
  expect(
    operations
      .filter(({ action }) => action === "connect-source-folder")
      .map(({ input }) => input.sourceId),
  ).toEqual(["bravo"]);
  expect(
    operations.filter(({ action }) => action === "verify-source-folder"),
  ).toHaveLength(0);
});

test("an owner can retry verification and repair the existing source with queued work", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    queued: true,
    repositoryRecovery: "retry",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await expect(dialog.getByRole("status")).toContainText("Couldn’t verify");
  await expect(
    dialog.getByText("/Projects/website", { exact: true }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Retry", exact: true }).click();
  await expect(dialog.getByRole("textbox")).toHaveCount(0);
  await expect(dialog.getByText("example/desktop")).toBeVisible();
  await expect(dialog.getByRole("status")).toContainText("shared history");
  const frame = await dialog.boundingBox();
  const later = await dialog
    .getByRole("button", { name: "Later", exact: true })
    .boundingBox();
  expect(later!.x).toBeGreaterThan(frame!.x);
  expect(later!.x + later!.width).toBeLessThan(frame!.x + frame!.width);
  expect(
    (await settingsCalls(page)).filter(
      ({ args }) => args.action === "repair-source-folder",
    ),
  ).toHaveLength(0);
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(
    (await settingsCalls(page))
      .filter(({ args }) => args.action === "repair-source-folder")
      .map(({ args }) => args.input),
  ).toEqual([
    {
      projectId: "one",
      sourceId: "desktop",
      path: "/Projects/website",
      remote: "example/desktop",
      confirm: true,
      identity: true,
      expectedRemoteKey: "a".repeat(64),
      expectedRevision: 0,
      expectedRepositoryId: "1234",
    },
  ]);
});

test("a member can attach a folder to the source it matches", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [
      desktop,
      {
        id: "public",
        name: "public desktop",
        path: null,
        folderState: "locate",
      },
    ],
    role: "member",
    repositoryRecovery: "matching-source",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await expect(dialog.getByRole("status")).toContainText(
    "matches public desktop",
  );
  await dialog.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(
    (await settingsCalls(page)).find(
      ({ args }) => args.action === "connect-source-folder",
    )?.args.input,
  ).toEqual({
    projectId: "one",
    sourceId: "public",
    path: "/Projects/website",
  });
});

test("a member requests owner confirmation without sharing a local path and can pick another folder", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    role: "member",
    repositoryRecovery: "owner-verification",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog
    .getByRole("button", { name: "Connect folder", exact: true })
    .click();
  await dialog.getByRole("button", { name: "Ask owner", exact: true }).click();
  await expect(dialog.getByRole("status")).toContainText(
    "Waiting for a project owner",
  );
  const calls = await settingsCalls(page);
  expect(
    calls.find(({ args }) => args.action === "request-folder")?.args.input,
  ).toEqual({
    projectId: "one",
    sourceId: "desktop",
    remote: "example/desktop",
  });
  expect(
    calls.filter(({ args }) =>
      ["connect-source-folder", "repair-source-folder"].includes(args.action),
    ),
  ).toHaveLength(0);
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await expect(dialog).toHaveCount(0);
  expect(
    (await settingsCalls(page)).find(
      ({ args }) => args.action === "connect-source-folder",
    )?.args.input.path,
  ).toEqual("/Projects/website");
});

test("a requested folder connects automatically after the owner approves it", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    role: "member",
    repositoryRecovery: "approved-folder",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog
    .getByRole("button", { name: "Connect folder", exact: true })
    .click();
  await dialog.getByRole("button", { name: "Ask owner", exact: true }).click();
  await expect(dialog.getByRole("status")).toContainText(
    "Waiting for a project owner",
  );
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(dialog).toHaveCount(0);
  expect(
    (await settingsCalls(page))
      .filter(({ args }) => args.action === "connect-source-folder")
      .map(({ args }) => args.input.path),
  ).toEqual(["/Projects/desktop"]);
});

test("only pending folders return after dismissal, with no writes until Connect", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    role: "member",
    repositoryRecovery: "folder-access",
  });
  const open = settings.getByRole("button", { name: "Add local folders" });
  await open.click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Add folders" }).click();
  await dialog.getByRole("button", { name: "Connect folders" }).click();
  await expect(
    dialog.getByRole("button", { name: "Allow access" }),
  ).toBeEnabled();
  await dialog.getByRole("button", { name: "Done" }).click();
  const saved = await page.evaluate(() =>
    Object.entries(localStorage)
      .filter(([key]) => key.startsWith("pending-folders:"))
      .map(([, value]) => JSON.parse(value)),
  );
  expect(saved).toEqual([["/Projects/client"]]);

  const other = await page.context().newPage();
  const otherSettings = await settingsFixture(other, {
    sourceRows: [desktop],
    role: "owner",
    repositoryRecovery: "folder-access",
  });
  await otherSettings
    .getByRole("button", { name: "Add local folders" })
    .click();
  const otherDialog = other.getByRole("dialog", {
    name: "Connect local folders",
  });
  await expect(otherDialog).toBeVisible();
  await expect(otherDialog.getByRole("checkbox")).toHaveCount(0);
  await other.close();

  await open.click();
  await expect(dialog.getByRole("checkbox")).toHaveCount(1);
  await expect(dialog.getByRole("checkbox", { name: /^client/ })).toBeChecked();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  expect(
    (await settingsCalls(page)).filter(
      ({ args }) => args.action === "attach-folder",
    ),
  ).toHaveLength(5);
  await dialog.getByRole("button", { name: "Connect folders" }).click();
  await expect(dialog.getByText("Connected", { exact: true })).toBeVisible();
});

for (const accept of [true, false])
  test(`an owner can ${accept ? "approve" : "dismiss"} a private repository request`, async ({
    page,
  }) => {
    const settings = await settingsFixture(page, {
      sourceRows: [desktop],
      repositoryRecovery: "owner-request",
    });
    const panel = settings.getByRole("region", { name: "Folder requests" });
    await expect(panel).toContainText("Sam wants to connect example/desktop");
    await panel
      .getByRole("button", { name: accept ? "Confirm repository" : "Dismiss" })
      .click();
    await expect(panel).toHaveCount(0);
    const writes = (await settingsCalls(page)).filter(({ args }) =>
      ["remember-folder", "dismiss-folder-request"].includes(args.action),
    );
    expect(writes).toHaveLength(1);
    expect(writes[0].args.input).toEqual(
      accept
        ? {
            projectId: "one",
            sourceId: "desktop",
            remote: "example/desktop",
            expectedRemoteKey: "a".repeat(64),
            expectedRevision: 0,
            expectedRepositoryId: "1234",
            confirm: true,
            requestId: "request1",
          }
        : { projectId: "one", requestId: "request1" },
    );
  });

test("an older server cannot silently replace a remote or ask for its old address", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    repositoryRecovery: "old-recovery",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog
    .getByRole("button", { name: "Connect folder", exact: true })
    .click();
  await expect(dialog.getByRole("status")).toContainText("update the server");
  await expect(dialog.getByRole("textbox")).toHaveCount(0);
  expect(
    (await settingsCalls(page)).filter(({ args }) =>
      [
        "request-folder",
        "repair-source-folder",
        "connect-source-folder",
      ].includes(args.action),
    ),
  ).toHaveLength(0);
});

test("five paths are matched without source IDs and only a denied folder resumes after access", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    role: "member",
    repositoryRecovery: "folder-access",
  });
  await settings.getByRole("button", { name: "Add local folders" }).click();
  const dialog = page.getByRole("dialog", { name: "Connect local folders" });
  await dialog.getByRole("button", { name: "Add folders" }).click();
  await dialog.getByRole("button", { name: "Connect folders" }).click();
  await expect(dialog.getByText("Connected", { exact: true })).toHaveCount(4);
  await expect(
    dialog.getByRole("button", { name: "Allow access" }),
  ).toBeInViewport();
  await expect(
    dialog.getByRole("checkbox", { name: /^service/ }),
  ).toBeInViewport();
  await expect(dialog.getByRole("switch")).toHaveCount(0);
  await expect(
    dialog.getByRole("button", { name: "Add as new source" }),
  ).toHaveCount(0);
  await dialog.getByRole("button", { name: "Allow access" }).click();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect(dialog.getByText("Connected", { exact: true })).toHaveCount(5);
  expect(
    (await settingsCalls(page))
      .filter(({ args }) => args.action === "attach-folder")
      .map(({ args }) => args.input),
  ).toEqual(
    ["desktop", "docs", "website", "client", "service", "client"].map(
      (name) => ({ projectId: "one", path: "/Projects/" + name }),
    ),
  );
});

for (const role of ["owner", "member"] as const) {
  test(`repository repair from an already connected legacy source for a project ${role}`, async ({
    page,
  }) => {
    const settings = await settingsFixture(page, {
      sourceRows: [{ ...desktop, folderState: "connected" }],
      role,
      repositoryRecovery: "repair",
    });
    const options = settings.getByRole("button", {
      name: "Options for desktop",
      exact: true,
    });
    await options.press("Enter");
    const repair = page.getByRole("menuitem", { name: "Change folder" });
    if (role === "member") {
      await expect(repair).toHaveCount(0);
      return;
    }
    await repair.press("Enter");
    const dialog = page.getByRole("dialog", {
      name: "Connect repository folder",
    });
    await expect(dialog).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(options).toBeFocused();
    await options.press("Enter");
    await repair.press("Enter");
    await dialog
      .getByRole("button", { name: "Connect folder", exact: true })
      .click();
    await expect(dialog.getByRole("textbox")).toHaveCount(0);
    await dialog.getByRole("button", { name: "Connect", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(
      (await settingsCalls(page)).find(
        ({ args }) => args.action === "repair-source-folder",
      )?.args.input,
    ).toMatchObject({
      sourceId: desktop.id,
      remote: "example/desktop",
      confirm: true,
      identity: true,
    });
  });
}

test("checking the stale folder shows the already-connected checkout without prompting", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [...duplicateSourceRows],
    repositoryRecovery: "reuse-default-connection",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await expect(
    dialog.getByText("/Projects/desktop", { exact: true }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Connect folder" }).click();
  await expect(dialog.getByRole("status")).toHaveText(
    "Already connected as public desktop.",
  );
  await expect(
    dialog.getByText("/Projects/website", { exact: true }),
  ).toBeVisible();
  await expect(
    dialog.getByRole("textbox", { name: "Original GitHub repository" }),
  ).toHaveCount(0);
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toHaveCount(0);
  expect(
    (await settingsCalls(page)).filter(({ args }) =>
      ["connect-source-folder", "repair-source-folder"].includes(args.action),
    ),
  ).toEqual([]);
});

test("changing folders discards the prior owner confirmation", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [...duplicateSourceRows],
    repositoryRecovery: "already-connected",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Connect folder" }).click();
  await expect(dialog.getByText("example/desktop")).toBeVisible();
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await expect(dialog.getByRole("status")).toHaveText(
    "Already connected as public desktop.",
  );
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(dialog).toHaveCount(0);
  const calls = await settingsCalls(page);
  expect(
    calls.find(({ args }) => args.input?.path === "/Projects/website")?.args
      .input,
  ).toEqual({
    path: "/Projects/website",
    projectId: "one",
    sourceId: "desktop",
    identity: true,
  });
  expect(
    calls.filter(({ args }) =>
      [
        "connect-source-folder",
        "repair-source-folder",
        "merge-source",
      ].includes(args.action),
    ),
  ).toEqual([]);
});

test("an owner can confirm a merge into the linked source", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [...duplicateSourceRows],
    repositoryRecovery: "already-connected",
    sourceMerge: true,
    queued: true,
  });
  await settings
    .getByRole("button", { name: "Options for desktop", exact: true })
    .click();
  await page.getByRole("menuitem", { name: "Merge source…" }).click();
  const dialog = page.getByRole("dialog", { name: "Merge source folders?" });
  await expect(dialog).toContainText(
    "History from desktop will appear under public desktop.",
  );
  await expect(dialog).toContainText("Existing access stays the same.");
  expect(
    (await settingsCalls(page)).some(
      ({ args }) => args.action === "merge-source",
    ),
  ).toBe(false);
  await dialog.getByRole("button", { name: "Merge source folders" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(
    settings.getByRole("button", { name: "Options for desktop", exact: true }),
  ).toHaveCount(0);
  await expect(
    settings.getByRole("button", { name: "Options for public desktop" }),
  ).toBeVisible();
  expect(
    (await settingsCalls(page)).find(
      ({ args }) => args.action === "merge-source",
    )?.args.input,
  ).toEqual({
    projectId: "one",
    sourceId: "desktop",
    targetSourceId: "public",
  });
});

for (const role of ["owner", "member"] as const)
  test(`the merge action stays hidden for ${role === "owner" ? "older services" : "members"}`, async ({
    page,
  }) => {
    const settings = await settingsFixture(page, {
      sourceRows: [...duplicateSourceRows],
      repositoryRecovery: "already-connected",
      sourceMerge: role === "member",
      role,
    });
    await settings
      .getByRole("button", { name: "Options for desktop", exact: true })
      .click();
    await expect(
      page.getByRole("menu", { name: "Options for desktop" }),
    ).toBeVisible();
    await expect(
      page.getByRole("menuitem", { name: "Merge source…" }),
    ).toHaveCount(0);
  });

for (const reason of ["github-access", "github-sign-in"] as const) {
  test(`a folder connection resumes once after ${reason}`, async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 640 });
    const settings = await settingsFixture(page, {
      sourceRows: [desktop],
      repositoryRecovery: reason,
    });
    await settings
      .getByRole("button", { name: "Connect folder for desktop" })
      .click();
    const dialog = page.getByRole("dialog", {
      name: "Connect repository folder",
    });
    await dialog.getByRole("button", { name: "Change folder" }).click();
    if (reason === "github-access") {
      await dialog.getByRole("button", { name: "Allow access" }).click();
      await expect(dialog.getByRole("button", { name: "Retry" })).toBeEnabled();
      await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    } else {
      await dialog.getByRole("button", { name: "Connect GitHub" }).click();
      await expect(dialog.getByText("ABCD-EFGH")).toBeVisible();
    }
    await expect(dialog).toHaveCount(0, { timeout: 10000 });
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    const calls = await settingsCalls(page);
    expect(
      calls
        .filter(({ args }) => args.action === "verify-source-folder")
        .map(({ args }) => args.input.path),
    ).toEqual(["/Projects/website", "/Projects/website"]);
    expect(
      calls.filter(({ args }) => args.action === "connect-source-folder"),
    ).toHaveLength(1);
  });
}

test("a verified transfer reconnects directly and keeps repository names private", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    sourceRows: [desktop],
    repositoryRecovery: "original-clone",
  });
  await settings
    .getByRole("button", { name: "Connect folder for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await expect(dialog).toHaveCount(0);
  const calls = await settingsCalls(page);
  expect(
    calls.find(({ args }) => args.action === "connect-source-folder")?.args
      .input,
  ).toEqual({
    projectId: "one",
    sourceId: "desktop",
    path: "/Projects/website",
  });
  expect(
    calls.filter(({ args }) => args.action === "repair-source-folder"),
  ).toHaveLength(0);
});

test("a denied member can request access or switch accounts without losing their folder", async ({
  page,
}) => {
  const settings = await settingsFixture(page, {
    role: "member",
    sourceRows: [{ ...desktop, repository: duplicateSourceRows[1].repository }],
    repositoryRecovery: "denied-member",
  });
  const open = settings.getByRole("button", {
    name: "Connect folder",
    exact: true,
  });
  await open.click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Change folder" }).click();
  await dialog.getByText("Still need access?").click();
  await expect(
    dialog.getByRole("button", { name: "Connect another GitHub account" }),
  ).toBeVisible();
  await dialog.getByRole("button", { name: "Request access" }).click();
  await expect(
    page.getByRole("textbox", { name: "Reason for repository access" }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await open.click();
  await expect(
    dialog.getByText("/Projects/website", { exact: true }),
  ).toBeVisible();
});
