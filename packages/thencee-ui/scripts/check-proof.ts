// Measures the Memories proof frames in a running gallery:
// 1. Toggling the banner moves or resizes no other element in the frame.
// 2. No element overflows its region, in every frame and theme.
// 3. A frame holds only package classes and icons, and no inline style.
// Usage: bun packages/thencee-ui/scripts/check-proof.ts [gallery url]
import { chromium, type Page } from "@playwright/test";

const base = process.argv[2] ?? "http://127.0.0.1:5180";
const regions = [
  ".th-app__sidebar",
  ".th-app__content",
  ".th-page__header",
  ".th-page__banner",
  ".th-page__body",
  ".th-split__list",
  ".th-split__detail",
  ".th-toolbar",
];

type Box = { key: string; x: number; y: number; width: number; height: number };

/**
 * Every element in the frame outside the banner, keyed by its path from the frame. An icon counts as its <svg> box:
 * the shapes inside report float noise of about 0.001px after the first repaint, while the <svg> itself stays put.
 * A display: contents wrapper has no box and reports the viewport origin, so it is left out.
 */
function measure(page: Page, frame: string) {
  return page.evaluate((frame) => {
    const root = globalThis.window.document.querySelector(
      `[data-proof="${frame}"]`,
    )!;
    const origin = root.getBoundingClientRect();
    const path = (element: Element) => {
      const steps: number[] = [];
      for (let node = element; node !== root; node = node.parentElement!)
        steps.unshift([...node.parentElement!.children].indexOf(node));
      return steps.join(".");
    };
    return [...root.querySelectorAll("*")]
      .filter(
        (element) =>
          !element.closest(".th-page__banner > *") &&
          element.parentElement?.closest("svg") == null &&
          globalThis.window.getComputedStyle(element).display !== "contents",
      )
      .map((element) => {
        const { x, y, width, height } = element.getBoundingClientRect();
        return {
          key: `${path(element)} ${element.getAttribute("class") ?? element.tagName}`,
          x: x - origin.x,
          y: y - origin.y,
          width,
          height,
        };
      });
  }, frame);
}

function compare(before: Box[], after: Box[]) {
  const next = new Map(after.map((box) => [box.key, box]));
  const moved = before.flatMap((box) => {
    const other = next.get(box.key);
    if (!other) return [`${box.key} disappeared`];
    const delta = Math.max(
      ...(["x", "y", "width", "height"] as const).map((side) =>
        Math.abs(box[side] - other[side]),
      ),
    );
    return delta > 0 ? [`${box.key} moved ${delta.toExponential(2)}px`] : [];
  });
  return { compared: before.length, moved };
}

function audit(page: Page, frame: string) {
  return page.evaluate(
    ({ frame, regions }) => {
      const view = globalThis.window;
      const root = view.document.querySelector(`[data-proof="${frame}"]`)!;
      const problems: string[] = [];
      const label = (element: Element) =>
        `${element.getAttribute("class") ?? element.tagName.toLowerCase()} "${(element.textContent ?? "").trim().slice(0, 24)}"`;
      const app = root.querySelector(".th-app")!;
      const frameBox = root.getBoundingClientRect();
      const appBox = app.getBoundingClientRect();
      if (appBox.width !== frameBox.width || appBox.height !== frameBox.height)
        problems.push(`app frame is ${appBox.width}x${appBox.height}`);
      for (const region of root.querySelectorAll(regions.join(","))) {
        if (region.scrollWidth > region.clientWidth)
          problems.push(`${label(region)} overflows sideways`);
        const scrolls = ["auto", "scroll"].includes(
          view.getComputedStyle(region).overflowY,
        );
        if (!scrolls && region.scrollHeight > region.clientHeight)
          problems.push(`${label(region)} overflows downward`);
      }
      for (const element of root.querySelectorAll("*")) {
        const region = element.parentElement?.closest(regions.join(","));
        if (!region || !root.contains(region)) continue;
        // Content inside a box that clips or scrolls is held by that box, not spilling out of the region.
        let clipped = false;
        for (
          let node = element.parentElement;
          node && node !== region;
          node = node.parentElement
        )
          if (view.getComputedStyle(node).overflowX !== "visible")
            clipped = true;
        if (clipped) continue;
        const box = element.getBoundingClientRect();
        const bounds = region.getBoundingClientRect();
        if (box.width === 0 && box.height === 0) continue;
        const scrolls = view.getComputedStyle(region).overflowY !== "visible";
        if (box.left < bounds.left - 0.5 || box.right > bounds.right + 0.5)
          problems.push(`${label(element)} spills out of ${label(region)}`);
        if (
          !scrolls &&
          (box.top < bounds.top - 0.5 || box.bottom > bounds.bottom + 0.5)
        )
          problems.push(`${label(element)} spills out of ${label(region)}`);
      }
      for (const element of root.querySelectorAll("*")) {
        if (element.hasAttribute("style"))
          problems.push(`${label(element)} has an inline style`);
        const foreign = [...element.classList].filter(
          (name) => !name.startsWith("th-") && !name.startsWith("lucide"),
        );
        if (foreign.length)
          problems.push(`${label(element)} uses ${foreign.join(" ")}`);
      }
      return problems;
    },
    { frame, regions },
  );
}

const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ viewport: { width: 1760, height: 1100 } });
let failed = false;
for (const theme of ["light", "dark"]) {
  await page.goto(`${base}/?theme=${theme}`);
  await page.waitForSelector("[data-proof]");
  await page.evaluate(() => globalThis.window.document.fonts.ready);

  await page.locator('[data-proof="banner-min"]').scrollIntoViewIfNeeded();
  const shown = await measure(page, "banner-min");
  await page.click("[data-proof-toggle]");
  await page.waitForSelector(
    '[data-proof="banner-min"] .th-page__banner:empty',
  );
  const hidden = await measure(page, "banner-min");
  await page.click("[data-proof-toggle]");
  await page.waitForSelector('[data-proof="banner-min"] .th-banner');
  const again = await measure(page, "banner-min");
  for (const [name, result] of [
    ["shown to hidden", compare(shown, hidden)],
    ["hidden to shown", compare(hidden, again)],
  ] as const) {
    console.log(
      `${theme}: banner ${name}: ${result.compared} elements compared, ${result.moved.length} moved`,
    );
    for (const line of result.moved.slice(0, 20)) console.log(`  ${line}`);
    if (result.moved.length) failed = true;
  }

  const frames = await page.$$eval("[data-proof]", (nodes) =>
    nodes.map((node) => (node as HTMLElement).dataset.proof!),
  );
  for (const frame of frames) {
    const problems = await audit(page, frame);
    console.log(`${theme}: ${frame}: ${problems.length} problems`);
    for (const line of problems.slice(0, 20)) console.log(`  ${line}`);
    if (problems.length) failed = true;
  }
}
await browser.close();
process.exit(failed ? 1 : 0);
