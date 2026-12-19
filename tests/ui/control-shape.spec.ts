import { fileURLToPath } from "node:url";
import { test, expect, type Locator, type Page } from "./support/test.js";
import { listsIndexFixture } from "./fixtures/lists-index.js";
import { inboxFixture } from "./fixtures/inbox.js";
import { settingsFixture } from "./fixtures/settings.js";

// The design system's shape rule: every one-line control is a pill. A control under 44px tall must
// have a radius of at least half its height. Rows are not controls, so the sidebar's items, the
// Settings navigation, table rows and menu items keep their own radius.
const controls = [
  "button",
  "select",
  "[role=combobox]",
  "input:not([type=checkbox], [type=radio], [type=range], [type=hidden], .ui-field__input)",
  ".ui-field__control:not(.ui-field__control--multiline)",
  ".segmented-control",
  ".sync-status",
  ".settings-copy-value",
].join(", ");
const rows = [
  ".sidebar *",
  ".settings-nav-group *",
  "tr, tr *, [role=row], [role=row] *",
  "[role=menu] *, [role=listbox] *",
  // A field draws its shape on .ui-field__control; the button inside a trailing slot sits in its round end.
  ".ui-field__control *",
].join(", ");

async function squareControls(page: Page) {
  return page.evaluate(
    ({ controls, rows }) =>
      Array.from(document.querySelectorAll<HTMLElement>(controls))
        .filter((element) => !element.matches(rows))
        .flatMap((element) => {
          const box = element.getBoundingClientRect();
          const style = getComputedStyle(element);
          const painted =
            !/rgba\(0, 0, 0, 0\)|transparent/.test(style.backgroundColor) ||
            parseFloat(style.borderTopWidth) > 0;
          if (!painted || box.height === 0 || box.height >= 44) return [];
          if (style.visibility === "hidden") return [];
          const radius = parseFloat(style.borderTopLeftRadius);
          if (radius >= box.height / 2 - 0.5) return [];
          const name =
            element.getAttribute("aria-label") ??
            element.textContent?.trim().slice(0, 40) ??
            "";
          return [
            `${element.tagName.toLowerCase()}.${[...element.classList].join(".")} “${name}” ${Math.round(box.height)}px tall, ${radius}px radius`,
          ];
        }),
    { controls, rows },
  );
}

for (const scheme of ["dark", "light"] as const)
  test.describe(`one-line controls are pills (${scheme})`, () => {
    test.use({ colorScheme: scheme });

    test("on a list screen's toolbar", async ({ page }) => {
      await listsIndexFixture(page);
      await page
        .getByRole("button", { name: /^(Memories|Library)\b/ })
        .first()
        .click();
      await expect(page.getByRole("searchbox").first()).toBeVisible();
      expect(await squareControls(page)).toEqual([]);
    });

    test("in the Inbox", async ({ page }) => {
      await inboxFixture(page);
      await page
        .getByRole("button", { name: /^Inbox/ })
        .first()
        .click();
      await expect(
        page.getByRole("group", { name: /status/i }).first(),
      ).toBeVisible();
      expect(await squareControls(page)).toEqual([]);
    });

    test("in Settings and a dialog", async ({ page }) => {
      const settings = await settingsFixture(page, { emailInvites: true });
      expect(await squareControls(page)).toEqual([]);
      await settings
        .getByRole("button", { name: "Profile", exact: true })
        .click();
      expect(await squareControls(page)).toEqual([]);
      await settings
        .getByRole("button", { name: "Members", exact: true })
        .click();
      await settings
        .getByRole("button", { name: "Invite teammate", exact: true })
        .click();
      await expect(page.getByRole("dialog")).toBeVisible();
      expect(await squareControls(page)).toEqual([]);
    });
  });

// Everything that floats is one family with dialogs: the content tone, the overlay line and the
// dialog shadow.
async function offFamily(surface: Locator) {
  return surface.evaluate((element) => {
    const probe = document.createElement("div");
    probe.style.cssText =
      "position:fixed;visibility:hidden;border:1px solid var(--border-overlay);background:var(--bg-content);box-shadow:var(--shadow-lg)";
    element.parentElement!.append(probe);
    const want = getComputedStyle(probe);
    const have = getComputedStyle(element);
    const keys = [
      "backgroundColor",
      "borderTopColor",
      "borderTopWidth",
      "boxShadow",
    ] as const;
    const off = keys
      .filter((key) => have[key] !== want[key])
      .map((key) => `${key}: ${have[key]} (want ${want[key]})`);
    probe.remove();
    return off;
  });
}

for (const scheme of ["dark", "light"] as const)
  test.describe(`menus, popovers and toasts match dialogs (${scheme})`, () => {
    test.use({ colorScheme: scheme });
    // The app pins data-theme="dark" in index.html, so the color scheme alone leaves it dark.
    const paint = (page: Page) =>
      page.evaluate((theme) => {
        document.documentElement.dataset.theme = theme;
      }, scheme);

    test("a row menu and the Sync panel", async ({ page }) => {
      await listsIndexFixture(page);
      await paint(page);
      await page
        .getByRole("button", { name: /^(Plans|Library)\b/ })
        .first()
        .click();
      const plans = page.getByRole("tab", { name: /^Plans/ });
      if (await plans.isVisible()) await plans.click();
      await page
        .getByRole("button", { name: "Conflicts panel handoff", exact: true })
        .click({ button: "right" });
      const menu = page.getByRole("menu");
      await expect(menu).toBeVisible();
      expect(await offFamily(menu)).toEqual([]);
      await page.keyboard.press("Escape");
      await expect(menu).toHaveCount(0);
      await page.locator(".workspace-header .sync-status").click();
      const sync = page.getByRole("dialog", {
        name: "Sync status and notifications",
      });
      await expect(sync).toBeVisible();
      expect(await offFamily(sync)).toEqual([]);
    });

    test("a toast", async ({ page }) => {
      await page.route("**/toast-fixture", (route) =>
        route.fulfill({
          contentType: "text/html",
          body: `<!doctype html><html lang="en"><head><title>Toast</title></head><body><div id="root"></div><script type="module" src="/@fs/${fileURLToPath(new URL("./fixtures/toasts.ts", import.meta.url))}"></script></body></html>`,
        }),
      );
      await page.goto("/toast-fixture");
      await page
        .getByRole("button", { name: "Show info", exact: true })
        .click();
      await paint(page);
      const toast = page.locator("[data-orka-toast]");
      await expect(toast).toBeVisible();
      expect(await offFamily(toast)).toEqual([]);
    });
  });
