import { test, expect } from "./support/test.js";
import { skillsIndexFixture } from "./fixtures/skills-index.js";

// Highlights take their timing from the motion scale in design-system.css: a highlight appears at
// once and fades out over 150ms. Each value is read as the motion starts, so a slow test run cannot
// miss a short transition.

const ease = "cubic-bezier(0.165, 0.84, 0.44, 1)";

test("menu item highlights appear at once, fade out over 150ms and never hold a closing menu open", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  const row = page.getByRole("row").filter({
    has: page.getByRole("button", { name: "code-review", exact: true }),
  });
  await row.click({ button: "right", position: { x: 40, y: 20 } });
  const menu = page.getByRole("menu", { name: "skill actions", exact: true });
  await expect(menu).toBeVisible();
  await menu.evaluate((element) => {
    const runs: unknown[] = [];
    (window as unknown as { runs: unknown[] }).runs = runs;
    element.addEventListener("transitionrun", (event) => {
      const item = event.target as HTMLElement;
      const style = getComputedStyle(item);
      runs.push({
        item: item.textContent,
        property: (event as TransitionEvent).propertyName,
        duration: style.transitionDuration,
        easing: style.transitionTimingFunction,
      });
    });
  });
  const open = menu.getByRole("menuitem", { name: "Open", exact: true });
  const copy = menu.getByRole("menuitem", { name: "Copy link", exact: true });
  await open.hover();
  await expect(open).toBeFocused();
  await copy.hover();
  await expect(copy).toBeFocused();
  // Only the item losing the highlight fades; the item gaining it changes at once.
  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { runs: unknown[] }).runs),
    )
    .toEqual([
      {
        item: "Open",
        property: "background-color",
        duration: "0.15s",
        easing: ease,
      },
    ]);

  await open.hover();
  await page.evaluate(() => {
    let pressed = 0;
    // The window's capture listener runs before the menu's own Escape handling.
    window.addEventListener(
      "keydown",
      () => {
        pressed ||= performance.now();
      },
      { capture: true },
    );
    const state = window as unknown as { closedAfter: Promise<number> };
    state.closedAfter = new Promise((resolve) => {
      new MutationObserver((_, observer) => {
        if (!pressed || document.querySelector('[role="menu"]')) return;
        observer.disconnect();
        resolve(performance.now() - pressed);
      }).observe(document.body, { childList: true, subtree: true });
    });
  });
  await page.keyboard.press("Escape");
  // A menu waits only for its own animations, never for an item's fade.
  expect(
    await page.evaluate(
      () => (window as unknown as { closedAfter: Promise<number> }).closedAfter,
    ),
  ).toBeLessThan(150);
  await expect(page.getByRole("menu")).toHaveCount(0);
  await expect(
    row.getByRole("button", { name: "code-review", exact: true }),
  ).toBeFocused();
});

test("list hover highlights appear at once and fade out over 150ms", async ({
  page,
}) => {
  await skillsIndexFixture(page);
  const nav = page.getByRole("navigation", { name: "Sidebar navigation" });
  const highlight = nav.locator('[data-slot="fluid-hover-highlight"]');
  // The fixture leaves the pointer on the Skills item, so start from outside the list.
  await page.mouse.move(600, 400);
  await expect(highlight).toHaveCount(0);
  await nav.evaluate((element) => {
    const log: { opacity: string; exit: unknown } = { opacity: "", exit: null };
    (window as unknown as { log: typeof log }).log = log;
    new MutationObserver((records) => {
      for (const record of records)
        for (const node of record.addedNodes)
          if (
            node instanceof HTMLElement &&
            node.dataset.slot === "fluid-hover-highlight"
          )
            requestAnimationFrame(() =>
              requestAnimationFrame(() => {
                log.opacity = getComputedStyle(node).opacity;
              }),
            );
    }).observe(element, { childList: true, subtree: true });
    element.addEventListener("mouseleave", () => {
      const shown = element.querySelector(
        '[data-slot="fluid-hover-highlight"]',
      );
      const watch = () => {
        const [fade] = shown?.getAnimations() ?? [];
        if (fade)
          log.exit = {
            duration: fade.effect?.getComputedTiming().duration,
            easing: fade.effect?.getTiming().easing,
          };
        else if (shown?.isConnected) requestAnimationFrame(watch);
      };
      watch();
    });
  });
  const log = () =>
    page.evaluate(
      () =>
        (window as unknown as { log: { opacity: string; exit: unknown } }).log,
    );
  await nav.getByRole("button", { name: /^Memories/ }).hover();
  // Two frames after it appears, an 80ms fade-in would still be part way.
  await expect.poll(async () => (await log()).opacity).toBe("1");
  await page.mouse.move(600, 400);
  await expect
    .poll(async () => (await log()).exit)
    .toEqual({ duration: 150, easing: ease });
  await expect(highlight).toHaveCount(0);
});
