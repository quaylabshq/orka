// Screenshots every redesigned dialog in every state and theme from a running gallery, copies the before
// screenshots beside them, and writes an index.html that shows before next to after.
// Usage: bun packages/thencee-ui/scripts/shoot-dialogs.ts <gallery url> <output folder>
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type Page } from "@playwright/test";

const base = process.argv[2] ?? "http://127.0.0.1:5195";
const out = process.argv[3];
if (!out) throw new Error("Pass an output folder.");
const themes = ["light", "dark"] as const;
const gallery = fileURLToPath(new URL("../gallery/", import.meta.url));

type Shot = { dialog: string; name: string; state: string; files: string[] };

async function open(page: Page, theme: string) {
  await page.goto(`${base}/?theme=${theme}#dialogs`);
  await page.locator("[data-proof-dialog]").first().waitFor();
  await page.evaluate(() => globalThis.document.fonts.ready);
}

async function shoot(page: Page, selector: string, file: string) {
  const target = page.locator(selector);
  await target.scrollIntoViewIfNeeded();
  await target.screenshot({ path: join(out, file), animations: "disabled" });
  return file;
}

mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({
  viewport: { width: 1600, height: 1000 },
  deviceScaleFactor: 2,
});
await open(page, "light");
const dialogs = await page.$$eval("[data-proof-dialog]", (nodes) =>
  nodes.map((node) => ({
    id: node.getAttribute("data-proof-dialog")!,
    name: node.querySelector(".g-dialog__name")!.textContent!,
    image: node.querySelector("img")!.getAttribute("src")!,
    words: node.querySelector("[data-words]")!.getAttribute("data-words")!,
    modes: [...node.querySelectorAll("[data-proof-mode]")].map((button) =>
      button.getAttribute("data-proof-mode")!,
    ),
  })),
);

const shots: Shot[] = [];
for (const dialog of dialogs) {
  const before = `${dialog.id}--before.png`;
  copyFileSync(join(gallery, dialog.image), join(out, before));
  shots.push({
    dialog: dialog.name,
    name: dialog.id,
    state: "before",
    files: [before],
  });
}

for (const theme of themes) {
  await open(page, theme);
  for (const dialog of dialogs) {
    const states = ["error", "loading", "long"];
    for (const mode of [
      "default",
      ...dialog.modes.filter(
        (m) => !["default", "error", "loading"].includes(m),
      ),
    ]) {
      await page
        .locator(
          `[data-proof-dialog="${dialog.id}"] [data-proof-mode="${mode}"]`,
        )
        .click();
      const file = await shoot(
        page,
        `[data-proof-frame="${dialog.id}-${theme}"] .th-dialog`,
        `${dialog.id}--${mode}--${theme}.png`,
      );
      add(dialog, mode, file);
    }
    await page
      .locator(`[data-proof-dialog="${dialog.id}"] [data-proof-mode="default"]`)
      .click();
    for (const state of states) {
      const frame = `[data-proof-static="${dialog.id}-${state}"]`;
      if ((await page.locator(frame).count()) === 0) continue;
      const file = await shoot(
        page,
        `[data-proof-static="${dialog.id}-${state}"] .th-dialog`,
        `${dialog.id}--${state}--${theme}.png`,
      );
      add(dialog, state, file);
    }
  }
}
await browser.close();

function add(
  dialog: { id: string; name: string },
  state: string,
  file: string,
) {
  const shot = shots.find(
    (item) => item.name === dialog.id && item.state === state,
  );
  if (shot) shot.files.push(file);
  else
    shots.push({ dialog: dialog.name, name: dialog.id, state, files: [file] });
}

const sections = dialogs
  .map((dialog) => {
    const [before, after] = dialog.words.split(":");
    const rows = shots
      .filter((shot) => shot.name === dialog.id && shot.state !== "before")
      .map(
        (shot) =>
          `<figure><figcaption>${shot.state}</figcaption><div class="pair">${shot.files
            .map(
              (file) =>
                `<img src="${file}" alt="${dialog.name}, ${shot.state}">`,
            )
            .join("")}</div></figure>`,
      )
      .join("");
    return `<section><h2>${dialog.name}</h2><p>${before} words before, ${after} after.</p><div class="row"><figure><figcaption>before</figcaption><img class="before" src="${dialog.id}--before.png" alt="${dialog.name} before"></figure>${rows}</div></section>`;
  })
  .join("");

writeFileSync(
  join(out, "index.html"),
  `<!doctype html><meta charset="utf-8"><title>Thencee dialogs, before and after</title>
<style>
body{font:14px/1.4 -apple-system,system-ui,sans-serif;margin:32px;background:#f4f5f5;color:#1b1d1d}
h1{font-size:22px}h2{font-size:17px;margin:40px 0 4px}p{margin:0 0 12px;color:#5b6060}
.row{display:flex;flex-wrap:wrap;gap:20px;align-items:flex-start}
figure{margin:0}figcaption{font-size:12px;color:#5b6060;margin-bottom:6px;text-transform:capitalize}
.pair{display:flex;gap:12px;align-items:flex-start}
img{display:block;width:auto;max-height:640px;zoom:0.5;border-radius:12px}
img.before{zoom:1}
</style>
<h1>Thencee dialogs, before and after</h1>
<p>Each after state shows light, then dark. Screenshots at 2x; the before screenshots are the app at 1x.</p>
${sections}`,
);
console.log(
  `${shots.reduce((sum, shot) => sum + shot.files.length, 0)} images in ${out}`,
);
