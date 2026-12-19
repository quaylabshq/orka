import { test, expect } from "./support/test.js";
import { AxeBuilder } from "@axe-core/playwright";
import {
  resourceLibraryFixture,
  type LibraryWindow,
} from "./fixtures/resource-library.js";
import { openLibrary } from "./support/library.js";

for (const width of [1160, 900]) {
  for (const { label, kind, headings } of [
    {
      label: "Sessions",
      kind: "session",
      headings: ["Session", "Agent", "Repository", "Updated", "Status"],
    },
    {
      label: "Memories",
      kind: "memory",
      headings: ["Memory", "Agent", "Repository", "Updated", "Status"],
    },
    {
      label: "Plans",
      kind: "plan",
      headings: ["Plan", "Repository", "Updated", "Status"],
    },
  ]) {
    test(`${label} loading fits at ${width}px and leaves navigation usable`, async ({
      page,
    }, info) => {
      await page.setViewportSize({ width, height: width === 900 ? 640 : 800 });
      await resourceLibraryFixture(page, { emptyShared: true, defer: true });
      await openLibrary(page, label);
      const collection = page.getByRole("region", {
        name: new RegExp(`^${label}$`, "i"),
      });
      const skeleton = collection.locator(".collection-skeleton");
      await expect(skeleton).toBeVisible();
      await expect(collection.locator(".loading-region")).toHaveAttribute(
        "aria-busy",
        "true",
      );
      const loading = collection
        .getByRole("status")
        .filter({ hasText: `Loading ${label.toLowerCase()}…` });
      await expect(loading).toHaveCount(1);
      await expect(loading).toHaveClass("sr-only");
      await expect(skeleton).not.toContainText(/Loading/);
      await expect(skeleton.locator("thead th")).toHaveText([...headings, ""]);
      const rows = skeleton.locator("tbody tr");
      await expect(rows).toHaveCount(8);
      expect((await rows.first().boundingBox())!.height).toBe(44);
      await expect(collection.locator("[skullet-own]")).toHaveCSS(
        "mask-image",
        "linear-gradient(rgb(0, 0, 0) 35%, rgba(0, 0, 0, 0))",
      );
      await expect(collection.getByText(/Checking|Looking for/)).toHaveCount(0);
      await expect(skeleton.getByRole("button")).toHaveCount(0);
      await expect(
        page.getByRole("combobox", { name: "Select project", exact: true }),
      ).toBeEnabled();
      expect(
        await skeleton.evaluate(
          (element) => element.scrollWidth <= element.clientWidth,
        ),
      ).toBe(true);
      await expect(
        skeleton.locator(".collection-skeleton-bar").first(),
      ).toHaveCSS("animation-name", "none");
      await page.screenshot({
        path: info.outputPath(`${kind}-loading-${width}.png`),
      });
      if (kind === "session")
        expect((await new AxeBuilder({ page }).analyze()).violations).toEqual(
          [],
        );
      await page.evaluate(() =>
        (window as unknown as LibraryWindow).library.finishCatalog?.(),
      );
      await expect(
        page.getByRole("button", {
          name: `Private ${kind} notes`,
          exact: true,
        }),
      ).toBeVisible();
      await expect(skeleton).toHaveCount(0);
      await expect(collection.locator("thead th")).toHaveText([
        ...headings,
        "Actions",
      ]);
    });
  }
}

for (const label of ["Sessions", "Memories", "Plans"])
  test(`${label} loading in a shared project draws the columns its rows get`, async ({
    page,
  }) => {
    await resourceLibraryFixture(page, {
      emptyShared: true,
      defer: true,
      team: true,
    });
    await openLibrary(page, label);
    const collection = page.getByRole("region", {
      name: new RegExp(`^${label}$`, "i"),
    });
    const skeleton = collection.locator(".collection-skeleton");
    await expect(skeleton).toBeVisible();
    const headings = await skeleton.locator("thead th").allTextContents();
    expect(headings).toContain(label === "Memories" ? "Updated by" : "Owner");
    await page.evaluate(() =>
      (window as unknown as LibraryWindow).library.finishCatalog?.(),
    );
    await expect(skeleton).toHaveCount(0);
    await expect(collection.locator("thead th")).toHaveText([
      ...headings.slice(0, -1),
      "Actions",
    ]);
  });

test("loading breathes softly, stops with reduced motion, and refresh retains real rows", async ({
  page,
}) => {
  await resourceLibraryFixture(page, { emptyShared: true, defer: true });
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await openLibrary(page, "Sessions");
  const skeleton = page.locator(".collection-skeleton-bar").first();
  await expect(skeleton).toHaveCSS("animation-name", "loading-breathe");
  await expect(skeleton).toHaveCSS("animation-duration", "2.4s");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(skeleton).toHaveCSS("animation-name", "none");
  await page.evaluate(() =>
    (window as unknown as LibraryWindow).library.finishCatalog?.(),
  );
  const item = page.getByRole("button", {
    name: "Private session notes",
    exact: true,
  });
  await expect(item).toBeVisible();
  await page
    .getByRole("button", { name: "Refresh local items", exact: true })
    .click();
  await expect(item).toBeEnabled();
  await expect(skeleton).toHaveCount(0);
  await expect(
    page.getByRole("status").filter({ hasText: "Refreshing sessions…" }),
  ).toHaveCount(1);
  await item.click();
  await expect(page.getByLabel("Conversation", { exact: true })).toContainText(
    "Private session conversation",
  );
});

test("a first load hides the open tab's count and marks Refresh busy, and a refresh over rows keeps them", async ({
  page,
}) => {
  await resourceLibraryFixture(page, { emptyShared: true, defer: true });
  await openLibrary(page, "Sessions");
  const tab = page.getByRole("tab", { name: /^Sessions/ });
  const refresh = page.getByRole("button", {
    name: "Refresh local items",
    exact: true,
  });
  const item = page.getByRole("button", {
    name: "Private session notes",
    exact: true,
  });
  await expect(page.locator(".collection-skeleton")).toBeVisible();
  await expect(tab).toHaveText(/^Sessions$/);
  await expect(refresh).toHaveAttribute("aria-busy", "true");
  await expect(refresh).toBeDisabled();
  await expect(refresh).toHaveAttribute("title", "Refreshing…");
  await page.evaluate(() =>
    (window as unknown as LibraryWindow).library.finishCatalog?.(),
  );
  await expect(item).toBeVisible();
  await expect(tab).toHaveText(/^Sessions\s*[1-9]\d*$/);
  const loaded = (await tab.textContent())!;
  await expect(refresh).toHaveAttribute("aria-busy", "false");
  await refresh.click();
  await expect(refresh).toHaveAttribute("aria-busy", "true");
  await expect(refresh).toBeFocused();
  await expect(tab).toHaveText(loaded);
  await expect(item).toBeVisible();
});
