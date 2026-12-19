import { expect, type Page } from "@playwright/test";

/** Opens a Library tab: from Home's total for it, else from the sidebar's Library item. */
export async function openLibrary(page: Page, tab: string) {
  const tabs = page.getByRole("tablist", { name: "Library", exact: true });
  if (!(await tabs.isVisible())) {
    const total = page
      .getByRole("region", { name: "Project totals" })
      .getByRole("button", { name: new RegExp(`^View ${tab}\\b`, "i") });
    if (await total.isVisible()) await total.click();
    else
      await page
        .getByRole("navigation", { name: "Sidebar navigation" })
        .getByRole("button", { name: "Library", exact: true })
        .click();
  }
  await tabs.getByRole("tab", { name: new RegExp(`^${tab}`) }).click();
}

/** The list shows its tab as selected; a detail page names its list in the window title. */
export async function expectCollection(page: Page, label: string) {
  await expect(
    page
      .locator(".workspace-header h1")
      .or(page.getByRole("tab", { selected: true })),
  ).toHaveText(new RegExp(`^${label}`));
}
