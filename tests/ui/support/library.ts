import type { Page } from "@playwright/test";

export type LibraryTab = "Memories" | "Skills" | "Sessions" | "Plans";

/** Opens a Library tab, from the sidebar's Library item when the tabs are not shown. */
export async function openLibrary(page: Page, tab: LibraryTab | string) {
  const tabs = page.getByRole("tablist", { name: "Library", exact: true });
  if (!(await tabs.isVisible()))
    await page
      .getByRole("navigation", { name: "Sidebar navigation" })
      .getByRole("button", { name: "Library", exact: true })
      .click();
  await tabs.getByRole("tab", { name: new RegExp(`^${tab}`) }).click();
}
