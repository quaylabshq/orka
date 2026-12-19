import { inboxFixture } from "./fixtures/inbox.js";
import { settingsFixture } from "./fixtures/settings.js";
import { expect, test, type Page } from "./support/test.js";

async function openConnection(page: Page) {
  await settingsFixture(page);
  await page.evaluate(() => {
    (window as any).settingsControls.pluginRequestId = "fixture-request";
  });
  await page.getByRole("button", { name: "Connections", exact: true }).click();
  await page
    .getByRole("button", { name: "Review request", exact: true })
    .click();
  return page.getByRole("dialog", { name: "Connect to Thencee", exact: true });
}

test("a primary button has distinct press feedback with reduced motion", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const dialog = await openConnection(page);
  const button = dialog.getByRole("button", {
    name: "Allow connection",
    exact: true,
  });
  await expect(button).toBeEnabled();
  const opacity = () =>
    button.evaluate((element) => getComputedStyle(element).opacity);
  await button.hover();
  const hovered = await opacity();
  await page.mouse.down();
  await expect.poll(opacity).not.toBe(hovered);
  await expect(button).toHaveCSS("transform", "none");
  // Release away from the button so the press does not approve the request.
  const away = (await dialog.getByText("morgan@example.com").boundingBox())!;
  await page.mouse.move(away.x + away.width / 2, away.y + away.height / 2);
  await page.mouse.up();
  await expect(button).toHaveCSS("opacity", "1");
  await expect(dialog).toBeVisible();
});

test("a field shows hover on top of its resting fill", async ({ page }) => {
  await inboxFixture(page);
  await page.getByRole("button", { name: "Inbox", exact: true }).click();
  await page.getByRole("button", { name: "New message", exact: true }).click();
  const composer = page.getByRole("dialog", { name: "New message" });
  const field = composer.locator(".ui-field__control").filter({
    has: page.getByRole("textbox", { name: "Title" }),
  });
  const restingFill = await field.evaluate(
    (element) => getComputedStyle(element).backgroundColor,
  );
  await expect(field).toHaveCSS("box-shadow", "none");
  await field.hover();
  await expect(field).toHaveCSS("box-shadow", /inset/);
  await expect(field).toHaveCSS("background-color", restingFill);
});

test("a compact modal opens at its fixed width with one title row", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  const dialog = await openConnection(page);
  await dialog
    .getByRole("button", { name: "Allow connection", exact: true })
    .click();
  const confirmation = page.getByRole("dialog", {
    name: "Connection approved",
  });
  await expect(confirmation).toBeVisible();
  expect((await confirmation.boundingBox())!.width).toBeCloseTo(340, 0);
  await expect(confirmation.locator("h2")).toHaveCount(1);
  await expect(
    confirmation.getByRole("button", { name: "Close connection" }),
  ).toBeVisible();
});
