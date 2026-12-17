import { test, expect, type Page } from "./support/test.js";
import { skillsIndexFixture } from "./fixtures/skills-index.js";

const action = (page: Page) =>
  page.getByRole("menuitem", { name: "Move to global…", exact: true });
const opener = (page: Page) =>
  page.getByRole("button", { name: "Actions for code-review", exact: true });
const dialog = (page: Page) =>
  page.getByRole("dialog", { name: "Move to global" });
const confirm = (page: Page) =>
  dialog(page).getByRole("button", { name: "Move to global" });

test("move to global shows both locations, guards the Git change and disappears on refresh", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await skillsIndexFixture(page, { moveToGlobal: "hold" });
  await opener(page).press("Enter");
  await action(page).press("Enter");
  const review = dialog(page);
  const heading = review.getByRole("heading", { name: "Move to global" });
  await expect(review.getByRole("progressbar")).toBeVisible();
  await expect(confirm(page)).toBeDisabled();
  const title = await heading.boundingBox();
  const button = await confirm(page).boundingBox();
  await page.evaluate(() =>
    (
      window as Window & { finishMovePreview?: () => void }
    ).finishMovePreview?.(),
  );
  await expect(review.getByRole("listitem")).toHaveText([
    "/test/orka/.agents/skills/code-review",
    "/Users/test/.agents/skills/code-review",
  ]);
  await expect(review).toContainText(
    "stages the project files for removal in Git",
  );
  expect(await heading.boundingBox()).toEqual(title);
  expect(await confirm(page).boundingBox()).toEqual(button);
  await confirm(page).click();
  const working = review.getByRole("button", { name: "Working…" });
  await expect(working).toBeDisabled();
  expect(await working.boundingBox()).toEqual(button);
  await expect(review.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(review).toBeVisible();
  await page.evaluate(() =>
    (window as Window & { finishMove?: () => void }).finishMove?.(),
  );
  await expect(review).toBeHidden();
  await expect(
    page.getByText(/Review and commit the staged removals/),
  ).toBeVisible();
  await opener(page).click();
  await expect(
    page.getByRole("menuitem", { name: "Open", exact: true }),
  ).toBeVisible();
  await expect(action(page)).toHaveCount(0);
});

test("the reader offers a fresh review after a stale move and restores keyboard focus", async ({
  page,
}) => {
  await skillsIndexFixture(page, { moveToGlobal: "changed" });
  await page.locator('.index-table-open[title="code-review"]').click();
  const more = page.getByRole("button", { name: "More skill actions" });
  await more.click();
  await page
    .getByRole("menuitem", { name: "More actions" })
    .press("ArrowRight");
  await action(page).click();
  await confirm(page).click();
  const review = dialog(page);
  await expect(review.getByRole("alert")).toContainText(
    "Review the move again.",
  );
  await expect(confirm(page)).toBeDisabled();
  await review.getByRole("button", { name: "Try again" }).click();
  await expect(confirm(page)).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(review).toBeHidden();
  await expect(more).toBeFocused();
});

test("long move paths remain readable in the compact review after retry", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 640 });
  await skillsIndexFixture(page, { moveToGlobal: "error", extremes: true });
  const row = page.locator(
    '.index-table-open[title^="issue-investigate-followup"]',
  );
  await row.press("Shift+F10");
  await action(page).click();
  const review = dialog(page);
  await expect(review.getByRole("alert")).toContainText("uncommitted");
  await expect(confirm(page)).toBeDisabled();
  await review.getByRole("button", { name: "Try again" }).click();
  await expect(confirm(page)).toBeEnabled();
  const paths = review.getByRole("listitem");
  await expect(paths).toHaveCount(2);
  expect(
    await paths.evaluateAll((items) =>
      items.every((item) => item.scrollWidth <= item.clientWidth),
    ),
  ).toBe(true);
  await review.getByRole("button", { name: "Cancel" }).click();
  await expect(row).toBeFocused();
});

test("a disconnected checkout cannot start a move from an older skill listing", async ({
  page,
}) => {
  await skillsIndexFixture(page, { moveToGlobal: "ok", disconnected: true });
  await opener(page).click();
  await expect(
    page.getByRole("menuitem", { name: "Open in editor" }),
  ).toBeDisabled();
  await expect(action(page)).toHaveCount(0);
});
