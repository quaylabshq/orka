import { expect, test } from "@playwright/test";
import { settingsCalls, settingsFixture } from "./fixtures/settings.js";

test("private bulk save requires confirmation and can pause MCP reads", async ({
  page,
}) => {
  const settings = await settingsFixture(page, { privateCloudBulk: true });
  await settings.getByRole("button", { name: "Connections & MCPs" }).click();
  const cloud = settings.getByRole("region", { name: "Private Cloud" });
  const bulk = cloud.getByRole("switch", { name: "Save all to Private Cloud" });
  const access = cloud.getByRole("switch", {
    name: "Allow read-only access via MCP",
  });
  await expect(bulk).not.toBeChecked();
  await expect(access).toHaveCount(0);
  await bulk.check();
  await expect(access).toBeChecked();
  await access.uncheck();
  await expect(access).not.toBeChecked();
  const beforeSave = await settingsCalls(page);
  expect(beforeSave).toContainEqual(
    expect.objectContaining({
      command: "settings_command",
      args: expect.objectContaining({
        action: "set-private-mcp-access",
        input: { allowMcpRead: false },
      }),
    }),
  );
  expect(
    beforeSave.some(({ args }) => args?.action === "save-all-private-cloud"),
  ).toBe(false);
  await cloud.getByRole("button", { name: "Save all", exact: true }).click();
  await expect(cloud.getByRole("status")).toHaveText(
    "3 saved · 2 skipped · 0 could not be saved",
  );
});

test("older services do not show Private Cloud bulk settings", async ({
  page,
}) => {
  const settings = await settingsFixture(page, { olderService: true });
  await settings.getByRole("button", { name: "Connections & MCPs" }).click();
  await expect(
    settings.getByRole("region", { name: "Private Cloud" }),
  ).toHaveCount(0);
});
