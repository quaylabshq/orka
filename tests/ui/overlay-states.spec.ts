import { fileURLToPath } from "node:url";
import { test, expect, type Page } from "./support/test.js";

const proof = process.env.OVERLAY_PROOF_DIR ?? "artifacts/overlay-states";

async function fixture(page: Page, theme: "dark" | "light" = "dark") {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.route("**/overlay-states-fixture", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: `<!doctype html><html lang="en" data-theme="${theme}"><head><title>Overlay states</title></head><body><div id="root"></div><script type="module" src="/@fs/${fileURLToPath(new URL("./fixtures/overlay-states.tsx", import.meta.url))}"></script></body></html>`,
    }),
  );
  await page.goto("/overlay-states-fixture");
  await expect(
    page.getByRole("button", { name: "Memory actions", exact: true }),
  ).toBeVisible();
}

test("a menu opens, arrow keys move the highlight, and Escape returns focus", async ({
  page,
}) => {
  await fixture(page);
  const trigger = page.getByRole("button", {
    name: "Memory actions",
    exact: true,
  });
  await trigger.focus();
  await page.keyboard.press("Enter");
  const menu = page.getByRole("menu", { name: "Memory actions" });
  await expect(menu).toBeVisible();
  const items = menu.getByRole("menuitem");
  await expect(items.first()).toHaveAttribute("data-highlighted", "");
  await page.keyboard.press("ArrowDown");
  await expect(items.nth(1)).toHaveAttribute("data-highlighted", "");
  await expect(items.first()).not.toHaveAttribute("data-highlighted");
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("a modal traps focus and returns it on close", async ({ page }) => {
  await fixture(page);
  const trigger = page.getByRole("button", {
    name: "Open compact",
    exact: true,
  });
  await trigger.click();
  const dialog = page.getByRole("dialog", { name: "Delete memory?" });
  await expect(dialog).toBeVisible();
  for (let step = 0; step < 6; step += 1) {
    await page.keyboard.press("Tab");
    expect(
      await dialog.evaluate((node) => node.contains(document.activeElement)),
    ).toBe(true);
  }
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("a toast can be dismissed with the keyboard", async ({ page }) => {
  await fixture(page);
  const trigger = page.getByRole("button", {
    name: "Toast error",
    exact: true,
  });
  await trigger.click();
  const toast = page.locator("[data-orka-toast]");
  await expect(toast.getByRole("alert")).toHaveText("Couldn’t open session");
  await page.keyboard.press("Alt+t");
  await expect(toast.getByRole("button", { name: "Try again" })).toBeFocused();
  await page.keyboard.press("Tab");
  const dismiss = toast.getByRole("button", { name: "Dismiss" });
  await expect(dismiss).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(toast).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

for (const theme of ["dark", "light"] as const) {
  test(`every overlay and feedback state renders in ${theme}`, async ({
    page,
  }) => {
    test.setTimeout(60000);
    await fixture(page, theme);
    const shot = (name: string, target = page.locator("body")) =>
      target.screenshot({ path: `${proof}/${theme}-${name}.png` });

    await shot("badges", page.locator("[data-proof=badges]"));
    await shot("banners", page.locator("[data-proof=banners]"));
    await shot("empty", page.locator("[data-proof=empty]"));
    await shot("loading", page.locator("[data-proof=loading]"));

    const trigger = page.getByRole("button", {
      name: "Memory actions",
      exact: true,
    });
    await trigger.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("menu")).toBeVisible();
    await page.getByRole("menuitem", { name: /Share with the whole/ }).hover();
    await shot("menu-highlighted-long");
    await page.getByRole("menuitem", { name: "Move to", exact: true }).hover();
    await expect(page.getByRole("menu").nth(1)).toBeVisible();
    await shot("menu-submenu-open");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await page
      .getByRole("button", { name: "Row", exact: true })
      .click({ button: "right" });
    await page.getByRole("menuitem", { name: "Delete memory…" }).hover();
    await shot("menu-context-danger");
    await page.keyboard.press("Escape");

    for (const size of ["compact", "default"]) {
      await page
        .getByRole("button", { name: `Open ${size}`, exact: true })
        .click();
      await expect(page.getByRole("dialog")).toBeVisible();
      await shot(`modal-${size}`);
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
    }

    for (const kind of ["success", "info", "queued", "warning", "error"]) {
      await page
        .getByRole("button", { name: `Toast ${kind}`, exact: true })
        .click();
      const toast = page.locator("[data-orka-toast]");
      await expect(toast).toHaveAttribute("data-kind", kind);
      await toast.hover();
      await shot(`toast-${kind}`, page.locator(".toast-viewport"));
      await toast.getByRole("button", { name: "Dismiss" }).click();
      await expect(toast).toHaveCount(0);
    }
  });
}
