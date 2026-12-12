import { test, expect, type Page } from "./support/test.js";
import {
  addSkillsButton,
  addSkillsPopover,
  skillsIndexFixture,
} from "./fixtures/skills-index.js";
import { resourceLibraryFixture } from "./fixtures/resource-library.js";

// Behaviour of context menus and "…" menus that must survive a change of menu primitives.
// Shift+F10 and focus return after Escape are pinned in resource-context-menu.spec.ts, Control-click
// and dismissing a menu by clicking another row in lists-index.spec.ts, submenu ArrowRight in
// item-menu.test.tsx and a nested menu closing before its picker in project-context-menu.spec.ts.
// Right-clicking a second row while a row's context menu is open leaves no menu open today, with
// focus on the second row's name. That outcome is pinned below so a change in either direction is
// noticed and decided, not slipped in.
// Today a click in either menu cannot reach the row (the context menu renders outside the row's React
// tree and the actions cell stops clicks), so the click half of the propagation test guards that
// structure; its key half also guards the menus' own key handling.

const row = (page: Page, name: string) =>
  page
    .getByRole("row")
    .filter({ has: page.getByRole("button", { name, exact: true }) });
const opener = (page: Page, name: string) =>
  row(page, name).getByRole("button", { name, exact: true });
const rightClick = (page: Page, name: string) =>
  row(page, name).click({ button: "right", position: { x: 40, y: 20 } });
const skillMenu = (page: Page) =>
  page.getByRole("menu", { name: "skill actions", exact: true });
const skillOpened = (page: Page) =>
  page.getByRole("button", { name: "Back to Skills", exact: true });
const sort = (page: Page) => page.getByRole("button", { name: /^Sort/ });
const filter = (page: Page) => page.getByRole("button", { name: /^Filter/ });

test("right-clicking a row while another row's … menu is open opens the row's context menu", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await row(page, "code-review")
    .getByRole("button", { name: "Actions for code-review", exact: true })
    .click();
  await expect(
    page.getByRole("menu", { name: "Actions for code-review", exact: true }),
  ).toBeVisible();
  await rightClick(page, "pr-polish");
  await expect(page.getByRole("menu")).toHaveCount(1);
  await expect(skillMenu(page)).toBeVisible();
  await expect(skillOpened(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(opener(page, "pr-polish")).toBeFocused();
});

test("right-clicking a row while another row's context menu is open leaves no menu open and focuses the row clicked", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await rightClick(page, "code-review");
  await expect(skillMenu(page)).toBeVisible();
  await rightClick(page, "pr-polish");
  await expect(opener(page, "pr-polish")).toBeFocused();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(skillOpened(page)).toHaveCount(0);
});

test("clicks and keys inside an open menu stay in the menu and never reach the row", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await rightClick(page, "code-review");
  const menu = skillMenu(page);
  await menu.getByRole("separator").click();
  await menu.click({ position: { x: 2, y: 2 } });
  await expect(menu).toBeVisible();
  await expect(skillOpened(page)).toHaveCount(0);
  // A key that reached the row would reopen its menu at the row's corner instead of the pointer.
  const placed = await menu.boundingBox();
  await page.keyboard.press("ArrowDown");
  for (const [key, focused] of [
    ["Shift+F10", "Open in editor"],
    ["ContextMenu", "Copy file content"],
  ]) {
    await page.keyboard.press(key);
    await page.keyboard.press("ArrowDown");
    await expect(
      menu.getByRole("menuitem", { name: focused, exact: true }),
    ).toBeFocused();
    await expect(page.getByRole("menu")).toHaveCount(1);
    expect(await menu.boundingBox()).toEqual(placed);
  }
  await page.keyboard.press("Escape");
  await expect(opener(page, "code-review")).toBeFocused();
  const more = row(page, "code-review").getByRole("button", {
    name: "Actions for code-review",
    exact: true,
  });
  await more.click();
  const actions = page.getByRole("menu", {
    name: "Actions for code-review",
    exact: true,
  });
  await expect(actions).toBeVisible();
  await actions.getByRole("separator").click();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+F10");
  await page.keyboard.press("ArrowDown");
  await expect(
    actions.getByRole("menuitem", { name: "Open in editor", exact: true }),
  ).toBeFocused();
  await expect(skillMenu(page)).toHaveCount(0);
  await expect(page.getByRole("menu")).toHaveCount(1);
  await expect(skillOpened(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(more).toBeFocused();
});

test("choosing a context menu action returns focus to the row it came from", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await rightClick(page, "code-review");
  await skillMenu(page)
    .getByRole("menuitem", { name: "Copy link", exact: true })
    .click();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(opener(page, "code-review")).toBeFocused();
});

test("arrow keys, Home, End and typeahead move through a row menu and skip unavailable actions", async ({
  page,
}) => {
  await skillsIndexFixture(page, { disconnected: true });
  await rightClick(page, "code-review");
  const menu = skillMenu(page);
  const item = (name: string) =>
    menu.getByRole("menuitem", { name, exact: true });
  await expect(item("Open in editor")).toBeDisabled();
  await page.keyboard.press("ArrowDown");
  await expect(item("Open")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(item("Open")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(item("Copy file content")).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(item("Open")).toBeFocused();
  await page.keyboard.press("End");
  await expect(item("Delete shared skill…")).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(item("Delete shared skill…")).toBeFocused();
  await page.keyboard.press("Home");
  await expect(item("Open")).toBeFocused();
  await page.keyboard.press("c");
  await expect(item("Copy file content")).toBeFocused();
  await page.keyboard.press("c");
  await expect(item("Compare with previous revision")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(opener(page, "code-review")).toBeFocused();
  // A reopened menu starts a fresh typeahead search, so several letters match one action.
  await rightClick(page, "code-review");
  await page.keyboard.type("com");
  await expect(item("Compare with previous revision")).toBeFocused();
  await page.keyboard.press("Escape");
  await rightClick(page, "code-review");
  await page.keyboard.press("e");
  await expect(item("Export ZIP…")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(opener(page, "code-review")).toBeFocused();
});

test("Escape in a row submenu closes the whole menu and ArrowLeft closes only the submenu", async ({
  page,
}) => {
  await resourceLibraryFixture(page, { emptyLocal: true });
  const memory = page
    .getByRole("list", { name: "Recently updated resources" })
    .getByRole("button", { name: /^My shared memory/ });
  await memory.click({ button: "right" });
  const more = page.getByRole("menuitem", {
    name: "More actions",
    exact: true,
  });
  await more.focus();
  await page.keyboard.press("ArrowRight");
  const submenu = page.getByRole("menu", { name: "More actions" });
  await expect(submenu.getByRole("menuitem").first()).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(submenu).toHaveCount(0);
  await expect(more).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(submenu.getByRole("menuitem").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(memory).toBeFocused();
});

test("sort choices close the sort menu and return focus to its button", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  await sort(page).click();
  const name = page.getByRole("menuitemradio", { name: "Name", exact: true });
  await expect(name).toBeChecked();
  await page
    .getByRole("menuitemradio", { name: "Last updated", exact: true })
    .click();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(sort(page)).toBeFocused();
  await expect(sort(page)).toContainText("Last updated");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menuitemradio").first()).toBeFocused();
  await page.keyboard.press("End");
  const last = page.getByRole("menuitemradio").last();
  await expect(last).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(sort(page)).toBeFocused();
  await sort(page).click();
  await expect(page.getByRole("menuitemradio").last()).toBeChecked();
  await page.keyboard.press("Escape");
  await expect(sort(page)).toBeFocused();
});

test("filter checkboxes keep the menu open so several can be chosen", async ({
  page,
}) => {
  await skillsIndexFixture(page, { conflict: true, locals: true });
  await filter(page).click();
  await page.getByRole("menuitem", { name: "Status", exact: true }).click();
  const conflict = page.getByRole("menuitemcheckbox", {
    name: "Conflict",
    exact: true,
  });
  const edits = page.getByRole("menuitemcheckbox", {
    name: "Local edits",
    exact: true,
  });
  await conflict.click();
  await expect(conflict).toBeChecked();
  await expect(page.getByRole("menu")).toHaveCount(2);
  await expect(conflict).toBeFocused();
  await edits.focus();
  await page.keyboard.press("Enter");
  await expect(edits).toBeChecked();
  await page.keyboard.press("Space");
  await expect(edits).not.toBeChecked();
  await expect(page.getByRole("menu")).toHaveCount(2);
  await expect(conflict).toBeChecked();
  // Escape in the submenu closes the whole filter menu.
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(filter(page)).toBeFocused();
  await expect(filter(page)).toContainText("1");
});

test("pressing a text field outside an open menu closes the menu as the press starts and keeps focus in the field", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  const search = page.getByRole("searchbox", { name: "Search skills" });
  await sort(page).click();
  await expect(page.getByRole("menu")).toBeVisible();
  await search.hover();
  await page.mouse.down();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await page.mouse.up();
  await expect(search).toBeFocused();
  await page.keyboard.type("re");
  await expect(search).toHaveValue("re");
});

test("choosing a repository in Add skills closes only that menu and returns focus to it", async ({
  page,
}) => {
  await skillsIndexFixture(page, { repositories: "many" });
  await addSkillsButton(page).click();
  const dialog = addSkillsPopover(page);
  const destination = dialog.getByRole("button", {
    name: "Add to repository",
    exact: true,
  });
  await destination.click();
  const backend = page.getByRole("menuitemradio", {
    name: "backend",
    exact: true,
  });
  await expect(
    page.getByRole("menuitemradio", { name: "desktop", exact: true }),
  ).toBeChecked();
  await backend.click();
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(destination).toContainText("backend");
  await expect(destination).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(backend).toBeChecked();
  await expect(page.getByRole("menuitemradio").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(dialog).toBeVisible();
  await expect(destination).toBeFocused();
});
