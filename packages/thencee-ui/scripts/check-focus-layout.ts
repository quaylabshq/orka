// Proves keyboard focus never moves layout. Focuses every focusable element in the gallery,
// one at a time, in both themes and both contrast modes, and fails if any box moves or
// resizes: the element's own, its parent's and grandparent's, or any of their children's.
// Usage: bun packages/thencee-ui/scripts/check-focus-layout.ts [gallery url]
import { chromium } from "@playwright/test";

type Report = {
  focused: number;
  visible: number;
  unchanged: string[];
  moved: string[];
};

const url = process.argv[2] ?? "http://127.0.0.1:5180/";
const modes = [
  ["light", "standard"],
  ["dark", "standard"],
  ["light", "more"],
  ["dark", "more"],
] as const;

// Installed Chrome on macOS, as the repository's Playwright config uses.
const browser = await chromium.launch({
  channel: process.platform === "darwin" ? "chrome" : undefined,
});
let failed = false;
try {
  for (const [theme, contrast] of modes) {
    const page = await browser.newPage({
      viewport: { width: 1440, height: 900 },
    });
    const query = new URLSearchParams({ theme });
    if (contrast === "more") query.set("contrast", "more");
    await page.goto(`${url}?${query}`);
    await page.evaluate(() => globalThis.document.fonts.ready);
    // A viewport as tall as the page, so focusing never scrolls and every box stays put.
    const height = await page.evaluate(
      () => globalThis.document.documentElement.scrollHeight,
    );
    await page.setViewportSize({ width: 1440, height });
    // A key press first, so focus from script matches :focus-visible as keyboard focus does.
    await page.keyboard.press("Shift");
    const report: Report = await page.evaluate(() => {
      // The page's globals, named through globalThis as the gallery does.
      const { document, getComputedStyle, Element, HTMLElement } = globalThis;
      const settle = () => {
        for (const animation of document.getAnimations()) {
          if (animation.effect?.getComputedTiming().endTime !== Infinity)
            animation.finish();
        }
      };
      const name = (element: Element) =>
        `${element.tagName.toLowerCase()}.${[...element.classList].join(".")} "${(element.textContent ?? "").trim().slice(0, 24) || element.getAttribute("aria-label") || ""}"`;
      const boxes = (elements: Element[]) =>
        elements
          .map((element) => {
            const { x, y, width, height } = element.getBoundingClientRect();
            return `${x},${y},${width},${height}`;
          })
          .join("|");
      const looks = (elements: Element[]) =>
        elements
          .map((element) => {
            const style = getComputedStyle(element);
            return [
              style.outlineStyle,
              style.outlineWidth,
              style.outlineColor,
              style.boxShadow,
              style.backgroundImage,
              style.backgroundColor,
            ].join(";");
          })
          .join("|");

      const focusable = [
        ...document.querySelectorAll<HTMLElement>(
          "a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]",
        ),
      ].filter((element) => element.getClientRects().length > 0);

      const report: Report = {
        focused: 0,
        visible: 0,
        unchanged: [],
        moved: [],
      };
      for (const element of focusable) {
        const parent = element.parentElement;
        const grandparent = parent?.parentElement;
        const watched = [
          ...new Set(
            [
              element,
              parent,
              grandparent,
              ...(parent?.children ?? []),
              ...(grandparent?.children ?? []),
            ].filter((each): each is Element => each instanceof Element),
          ),
        ];
        const drawn = [element, parent].filter(
          (each): each is HTMLElement => each instanceof HTMLElement,
        );

        (document.activeElement as HTMLElement | null)?.blur();
        settle();
        const before = boxes(watched);
        const restLook = looks(drawn);

        element.focus({ preventScroll: true });
        settle();
        if (document.activeElement !== element) continue;
        report.focused += 1;
        if (element.matches(":focus-visible")) report.visible += 1;
        if (boxes(watched) !== before) report.moved.push(name(element));
        if (
          looks(drawn) === restLook &&
          !element.closest("[data-force~='focus']")
        )
          report.unchanged.push(name(element));
      }
      (document.activeElement as HTMLElement | null)?.blur();
      return report;
    });
    await page.close();

    failed ||= report.moved.length > 0;
    console.log(
      `${theme}, ${contrast} contrast: focused ${report.focused}, ${report.visible} as :focus-visible, ${report.moved.length} moved a box.`,
    );
    for (const each of report.moved) console.log(`  moved: ${each}`);
    if (report.unchanged.length)
      console.log(
        `  no visible focus on ${report.unchanged.length}: ${report.unchanged.join(", ")}`,
      );
  }
} finally {
  await browser.close();
}
process.exit(failed ? 1 : 0);
