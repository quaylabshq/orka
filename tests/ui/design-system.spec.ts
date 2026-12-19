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
  await button.hover();
  await expect(button).toHaveCSS("opacity", "0.88");
  await page.mouse.down();
  await expect(button).toHaveCSS("opacity", "0.76");
  await expect(button).toHaveCSS("transform", "none");
  // Release away from the button so the press does not approve the request.
  const away = (await dialog.getByText("morgan@example.com").boundingBox())!;
  await page.mouse.move(away.x + away.width / 2, away.y + away.height / 2);
  await page.mouse.up();
  await expect(button).toHaveCSS("opacity", "1");
  await expect(dialog).toBeVisible();
});

test("a field hover deepens its fill without drawing an edge", async ({
  page,
}) => {
  await inboxFixture(page);
  await page.getByRole("button", { name: "Inbox", exact: true }).click();
  await page.getByRole("button", { name: "New message", exact: true }).click();
  const composer = page.getByRole("dialog", { name: "New message" });
  const field = composer.locator(".ui-field__control").filter({
    has: page.getByRole("textbox", { name: "Title" }),
  });
  // The composer opens with focus in Title; move it so the field is at rest.
  await composer.getByRole("button", { name: "Cancel", exact: true }).focus();
  const look = () =>
    field.evaluate((element) => {
      const context = document
        .createElement("canvas")
        .getContext("2d", { willReadFrequently: true })!;
      const paint = (...colors: string[]) => {
        for (const color of colors) {
          context.fillStyle = "#010203";
          context.fillStyle = color;
          if (context.fillStyle === "#010203")
            throw new Error(`The canvas cannot paint ${color}`);
          context.fillRect(0, 0, 1, 1);
        }
        return Array.from(context.getImageData(0, 0, 1, 1).data.subarray(0, 3));
      };
      let surface = element.parentElement!;
      const opaque = (color: string) =>
        paint("#000000", color).join() === paint("#ffffff", color).join();
      while (
        surface.parentElement &&
        !opaque(getComputedStyle(surface).backgroundColor)
      )
        surface = surface.parentElement;
      const behind = getComputedStyle(surface).backgroundColor;
      const { backgroundColor, boxShadow, outlineStyle } =
        getComputedStyle(element);
      const base = paint(behind);
      const distance = paint(behind, backgroundColor).reduce(
        (sum, value, index) => sum + Math.abs(value - base[index]),
        0,
      );
      return { distance, boxShadow, outlineStyle };
    });
  const resting = await look();
  expect(resting).toMatchObject({ boxShadow: "none", outlineStyle: "none" });
  expect(resting.distance).toBeGreaterThan(0);
  await field.hover();
  await expect
    .poll(async () => (await look()).distance)
    .toBeGreaterThan(resting.distance);
  expect(await look()).toMatchObject({
    boxShadow: "none",
    outlineStyle: "none",
  });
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
  expect((await confirmation.boundingBox())!.width).toBeCloseTo(380, 0);
  await expect(confirmation.locator("h2")).toHaveCount(1);
  await expect(confirmation.locator(".ui-modal-header button")).toHaveCount(0);
  await expect(
    confirmation.getByRole("button", { name: "Done" }),
  ).toBeFocused();
});
