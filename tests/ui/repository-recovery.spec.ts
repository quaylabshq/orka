import { expect, test } from "@playwright/test";
import { settingsCalls, settingsFixture } from "./fixtures/settings.js";

const desktop = {
  id: "desktop",
  name: "desktop",
  path: "/Projects/desktop",
  folderState: "repository-conflict",
  remoteKey: "a".repeat(64),
} as const;

test("adding local folders keeps the folders that connect when one needs attention", async ({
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
  await expect(
    dialog.getByText("Needs verification", { exact: true }),
  ).toBeVisible();
  await expect(dialog.getByText("New source", { exact: true })).toBeVisible();
  const link = dialog.getByRole("switch", {
    name: "Link new GitHub repositories",
  });
  await expect(link).not.toBeChecked();
  const connect = dialog.getByRole("button", {
    name: "Connect selected folders",
  });
  await connect.click();
  const results = dialog.getByRole("list", { name: "Connection results" });
  await expect(results).toContainText(
    "desktop · Error: Choose the checkout that matches the saved repository.",
  );
  await expect(results).toContainText("docs · Connected on this Mac");
  await link.check();
  const separate = dialog.getByRole("switch", {
    name: "Allow separate sources without a verified match",
  });
  await expect(separate).not.toBeChecked();
  await separate.check();
  await connect.click();
  await expect(results).toContainText("desktop · Connected on this Mac");
  await expect(connect).toBeDisabled();
  const attempts = (await settingsCalls(page))
    .filter(({ args }) => args.action === "connect-source-folder")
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
    .getByRole("button", { name: "Repair connection for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Choose another folder" }).click();
  await expect(dialog.getByRole("status")).toContainText("couldn’t verify");
  await expect(dialog.getByText("Folder · /Projects/website")).toBeVisible();
  await dialog.getByRole("button", { name: "Retry verification" }).click();
  await expect(
    dialog.getByText("Enter the original GitHub repository", { exact: false }),
  ).toBeVisible();
  await dialog
    .getByRole("textbox", { name: "Original GitHub repository" })
    .fill("previous/desktop");
  await dialog.getByRole("button", { name: "Check folder" }).click();
  await expect(dialog.getByRole("status")).toContainText("example/desktop");
  const frame = await dialog.boundingBox();
  const later = await dialog
    .getByRole("button", { name: "Do this later" })
    .boundingBox();
  expect(later!.x).toBeGreaterThan(frame!.x);
  expect(later!.x + later!.width).toBeLessThan(frame!.x + frame!.width);
  expect(
    (await settingsCalls(page)).filter(
      ({ args }) => args.action === "repair-source-folder",
    ),
  ).toHaveLength(0);
  await dialog.getByRole("button", { name: "Repair and connect" }).click();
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
      previousRemote: "previous/desktop",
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
    .getByRole("button", { name: "Repair connection for desktop" })
    .click();
  const dialog = page.getByRole("dialog", {
    name: "Connect repository folder",
  });
  await dialog.getByRole("button", { name: "Choose another folder" }).click();
  await expect(dialog.getByRole("status")).toContainText(
    "matches public desktop",
  );
  await dialog.getByRole("button", { name: "Connect matching source" }).click();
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
