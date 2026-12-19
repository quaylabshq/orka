// Measures the redesigned dialogs in a running gallery, in light and dark:
// 1. Showing and clearing an error or a busy state changes no dialog's size and moves no button.
// 2. In every state, including the longest content, no one-line element wraps, nothing spills out of the
//    dialog, the dialog fits a 1160x800 window, a path keeps its end visible, and the frame uses package
//    classes only.
// 3. Every string obeys the copy rules that a script can check (copy draft, section 1).
// Usage: bun packages/thencee-ui/scripts/check-dialogs.ts [gallery url]
import { chromium, type Page } from "@playwright/test";

const base = process.argv[2] ?? "http://127.0.0.1:5195";
const maxHeight = 800 - 64;

type Box = { key: string; x: number; y: number; width: number; height: number };
type Copy = {
  kind: string;
  title: string;
  description: string;
  buttons: string[];
  primary: string;
  errors: string[];
  progress: string[];
  texts: string[];
  repeated: string[];
};

/** The dialog and every button in it, relative to the stage that holds it. */
function measure(page: Page, frame: string) {
  return page.evaluate((frame) => {
    const stage = globalThis.document.querySelector(
      `[data-proof-frame="${frame}"]`,
    )!;
    const origin = stage.getBoundingClientRect();
    const dialog = stage.querySelector(".th-dialog")!;
    return [dialog, ...dialog.querySelectorAll("button")].map(
      (element, index): Box => {
        const { x, y, width, height } = element.getBoundingClientRect();
        return {
          key: index === 0 ? "dialog" : `button "${element.textContent}"`,
          x: x - origin.x,
          y: y - origin.y,
          width,
          height,
        };
      },
    );
  }, frame);
}

function moved(before: Box[], after: Box[]) {
  return before.flatMap((box, index) => {
    const other = after[index];
    if (!other) return [`${box.key} disappeared`];
    const delta = Math.max(
      ...(["x", "y", "width", "height"] as const).map((side) =>
        Math.abs(box[side] - other[side]),
      ),
    );
    return delta > 0.01 ? [`${box.key} moved ${delta.toFixed(2)}px`] : [];
  });
}

/** Layout rules for every dialog on the page, whatever state it is in. */
function audit(page: Page) {
  return page.evaluate((maxHeight) => {
    const view = globalThis.window;
    const problems: string[] = [];
    const frames = view.document.querySelectorAll(
      "[data-proof-frame], [data-proof-static]",
    );
    for (const frame of frames) {
      const name =
        frame.getAttribute("data-proof-frame") ??
        frame.getAttribute("data-proof-static");
      const dialog = frame.querySelector(".th-dialog")!;
      const bounds = dialog.getBoundingClientRect();
      if (bounds.height > maxHeight)
        problems.push(`${name}: ${bounds.height}px tall`);
      const lines = (element: Element) => {
        const range = view.document.createRange();
        range.selectNodeContents(element);
        const tops: number[] = [];
        for (const rect of range.getClientRects()) {
          if (rect.width === 0) continue;
          if (!tops.some((top) => Math.abs(top - rect.top) < 4))
            tops.push(rect.top);
        }
        return tops.length;
      };
      const oneLine = dialog.querySelectorAll(
        "[data-one-line], .th-button__content, .th-dialog__status, .th-path, .th-dl__term, .th-disclosure__summary, .th-choice__legend, .th-select__value",
      );
      for (const element of oneLine)
        if (!element.querySelector("button") && lines(element) > 1)
          problems.push(
            `${name}: "${element.textContent?.slice(0, 32)}" wraps to ${lines(element)} lines`,
          );
      for (const element of dialog.querySelectorAll("*")) {
        let clipped = false;
        for (
          let node = element.parentElement;
          node && node !== dialog;
          node = node.parentElement
        )
          if (view.getComputedStyle(node).overflowX !== "visible")
            clipped = true;
        if (clipped) continue;
        const box = element.getBoundingClientRect();
        if (box.width === 0 && box.height === 0) continue;
        if (box.left < bounds.left - 0.5 || box.right > bounds.right + 0.5)
          problems.push(
            `${name}: ${element.getAttribute("class") ?? element.tagName} spills out sideways`,
          );
      }
      for (const scroller of dialog.querySelectorAll(
        ".th-dialog__body, .th-choice__options",
      ))
        if (scroller.scrollWidth > scroller.clientWidth)
          problems.push(`${name}: ${scroller.className} scrolls sideways`);
      const kind = frame
        .closest("[data-proof-dialog]")!
        .querySelector(".g-dialog__head .th-badge")!.textContent;
      const body = dialog.querySelector(".th-dialog__body");
      const opened = dialog.querySelector(".th-disclosure[open]");
      if (
        (kind === "Form" || kind === "Share") &&
        body &&
        !opened &&
        body.scrollHeight > body.clientHeight + 1
      )
        problems.push(`${name}: a ${kind.toLowerCase()} body scrolls`);
      // The last character of every path is on screen: its text ends inside the tail's box.
      for (const path of dialog.querySelectorAll(".th-path")) {
        const tail = path
          .querySelector(".th-path__tail")!
          .getBoundingClientRect();
        const text = path.querySelector(".th-path__tail > bdi")!;
        const range = view.document.createRange();
        range.selectNodeContents(text);
        const rects = [...range.getClientRects()];
        const end = Math.max(...rects.map((rect) => rect.right));
        if (end > tail.right + 0.5)
          problems.push(
            `${name}: the end of ${path.getAttribute("title")} is cut`,
          );
      }
      for (const element of [dialog, ...dialog.querySelectorAll("*")]) {
        if (element.hasAttribute("style"))
          problems.push(`${name}: inline style on ${element.tagName}`);
        for (const token of element.classList)
          if (!token.startsWith("th-") && !token.startsWith("lucide"))
            problems.push(`${name}: class ${token} is not from the package`);
      }
    }
    return problems;
  }, maxHeight);
}

function collectCopy(page: Page) {
  return page.evaluate(() => {
    const text = (element: Element | null) =>
      (element?.textContent ?? "").replace(/\s+/g, " ").trim();
    const out: Record<string, Copy> = {};
    for (const block of globalThis.document.querySelectorAll(
      "[data-proof-dialog]",
    )) {
      const id = block.getAttribute("data-proof-dialog")!;
      const kind = text(block.querySelector(".g-dialog__head .th-badge"));
      const dialogs = [...block.querySelectorAll(".th-dialog")];
      const first = dialogs[0];
      const pick = (selector: string) =>
        dialogs.flatMap((dialog) =>
          [...dialog.querySelectorAll(selector)].map(text),
        );
      const buttons = pick(".th-button__content");
      const placeholders = dialogs.flatMap((dialog) =>
        [...dialog.querySelectorAll("[placeholder]")].map((input) =>
          input.getAttribute("placeholder")!,
        ),
      );
      out[id] = {
        kind,
        title: text(first.querySelector(".th-dialog__title")),
        description: text(first.querySelector(".th-dialog__description")),
        buttons: [...new Set(buttons)],
        primary: text(
          first.querySelector(".th-button--primary .th-button__content"),
        ),
        errors: [...new Set(pick('.th-dialog__status[role="alert"]'))],
        progress: [
          ...new Set(pick('.th-dialog__status[role="status"]').filter(Boolean)),
        ],
        texts: [
          ...new Set([
            ...pick(
              ".th-dialog__title, .th-dialog__description, .th-dialog__subject-meta, .th-dl__term, .th-choice__title, .th-choice__hint:not(:has(.th-path)), .th-choice__legend, .th-field__label, .th-field__message, .th-disclosure__label, .th-disclosure__value, .th-select__value, .th-segmented__item",
            ),
            ...buttons,
            ...placeholders,
          ]),
        ],
        repeated: [
          ...first.querySelectorAll(
            ".th-dialog__description, .th-dialog__subject-name, .th-dl__value, .th-path, .th-choice__title, .th-choice__hint, .th-field__label, .th-field__message, .th-disclosure__label",
          ),
        ]
          .filter(
            (element, _, all) =>
              !element.querySelector("button, input") &&
              !all.some(
                (other) => other !== element && other.contains(element),
              ),
          )
          .map(text)
          .filter((value, index, all) => value && all.indexOf(value) !== index),
      };
    }
    return out;
  });
}

const verbs = new Set([
  "Archive",
  "Browse…",
  "Cancel",
  "Change…",
  "Close",
  "Connect",
  "Copy",
  "Create",
  "Don’t",
  "Preview",
  "Scan",
  "Send",
  "Share",
]);
const banned: readonly [RegExp, string][] = [
  [/\b(please|successfully|simply|we|us)\b/i, "R12 banned word"],
  [/[!—–]|\s-\s/, "R12 exclamation or dash"],
  [
    /\b(resources?|snapshots?|receipts?|queued?|server|JSON|compression|IPC)\b/i,
    "R12 internal term",
  ],
  [
    /\b(handoffs?|Live|members?|Members|Contributor|Consumer|Orka|Retry|unlisted|workspace|Reader|Publisher|Done|OK|Confirm|Yes)\b/,
    "R10 or R4 retired word",
  ],
  [/['"]/, "straight quote or apostrophe"],
];
const words = (value: string) =>
  value.split(/\s+/).filter((token) => /[\p{L}\p{N}]/u.test(token)).length;
const sentences = (value: string) =>
  value.split(/(?<=[.?])\s+/).filter(Boolean).length;

function checkCopy(copy: Record<string, Copy>) {
  const problems: string[] = [];
  for (const [id, item] of Object.entries(copy)) {
    const fail = (rule: string, value: string) =>
      problems.push(`${id}: ${rule}: “${value}”`);
    for (const value of [...item.texts, ...item.errors, ...item.progress])
      for (const [pattern, rule] of banned)
        if (pattern.test(value)) fail(rule, value);
    for (const button of item.buttons) {
      if (words(button) > 3) fail("R4 button over three words", button);
      if (!verbs.has(button.split(" ")[0]))
        fail("R4 button doesn’t start with a known verb", button);
    }
    for (const error of item.errors)
      if (
        !/^Couldn’t \S+ .+\. \S.*\.$/.test(error) ||
        /\b\d{3}\b|Error:/.test(error)
      )
        fail("R7 error shape", error);
    for (const busy of item.progress)
      if (words(busy) > 3 || !busy.endsWith("…"))
        fail("R12 loading text", busy);
    if (item.title.endsWith(".")) fail("title ends with a period", item.title);
    if (item.kind === "Confirm") {
      if (!item.title.endsWith("?"))
        fail("R5 confirm title is not a question", item.title);
      if (sentences(item.description) > 1)
        fail("R5 confirm body over one sentence", item.description);
      if (item.primary.split(" ")[0] !== item.title.split(" ")[0])
        fail("R5 confirm verb doesn’t match the title", item.primary);
    }
    if (item.kind === "Notice" && sentences(item.description) > 2)
      fail("notice over two sentences", item.description);
    for (const value of item.repeated) fail("R11 said twice", value);
  }
  return problems;
}

const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ viewport: { width: 1600, height: 800 } });
const failures: string[] = [];
let measured = 0;
let copy: Record<string, Copy> = {};
for (const theme of ["light", "dark"] as const) {
  await page.goto(`${base}/?theme=${theme}#dialogs`);
  await page.locator("[data-proof-dialog]").first().waitFor();
  await page.evaluate(() => globalThis.document.fonts.ready);
  const ids = await page.$$eval("[data-proof-dialog]", (nodes) =>
    nodes.map((node) => node.getAttribute("data-proof-dialog")!),
  );
  for (const id of ids) {
    const click = (mode: string) =>
      page
        .locator(`[data-proof-dialog="${id}"] [data-proof-mode="${mode}"]`)
        .click();
    for (const frame of [`${id}-light`, `${id}-dark`]) {
      await click("default");
      const rest = await measure(page, frame);
      for (const mode of ["error", "default", "loading", "default"]) {
        await click(mode);
        const now = await measure(page, frame);
        for (const problem of moved(rest, now))
          failures.push(`${frame} after ${mode}: ${problem}`);
        measured += 1;
      }
    }
    const modes = await page.$$eval(
      `[data-proof-dialog="${id}"] [data-proof-mode]`,
      (nodes) => nodes.map((node) => node.getAttribute("data-proof-mode")!),
    );
    for (const mode of modes) {
      await click(mode);
      failures.push(
        ...(await audit(page)).map((p) => `${theme} ${mode}: ${p}`),
      );
    }
    await click("default");
  }
  if (theme === "light") copy = await collectCopy(page);
}
await browser.close();

failures.push(...checkCopy(copy));
const unique = [...new Set(failures)];
const counts = await (async () => {
  const lines: string[] = [];
  for (const [id, item] of Object.entries(copy))
    lines.push(`${id} (${item.kind}): ${item.texts.length} strings`);
  return lines;
})();
console.log(counts.join("\n"));
console.log(
  `${Object.keys(copy).length} dialogs, ${measured} state changes measured in light and dark.`,
);
if (unique.length) {
  console.error(unique.join("\n"));
  process.exit(1);
}
console.log(
  "No size change or button move, no wrap or spill, and every string passes the copy checks.",
);
