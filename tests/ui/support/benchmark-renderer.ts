// Compare owned Vite renderers with the same synthetic data and browser.
// BASE_RENDERER_URL=http://127.0.0.1:5190 RENDERER_URL=http://127.0.0.1:5189 bun tests/ui/support/benchmark-renderer.ts
import { chromium, type Page } from "@playwright/test";
import { listsIndexFixture } from "../fixtures/lists-index.js";
import { detailGalleryFixture } from "../fixtures/detail-gallery.js";
import { inboxFixture, type InboxFixture } from "../fixtures/inbox.js";

const targets = [
  ...(process.env.BASE_RENDERER_URL
    ? [{ revision: "base", url: process.env.BASE_RENDERER_URL }]
    : []),
  {
    revision: "candidate",
    url: process.env.RENDERER_URL ?? "http://127.0.0.1:5174",
  },
];
const repeats = Number(process.env.RENDERER_SAMPLES ?? 3);
const names = [
  "WorkspaceApp",
  "ResourceIndex",
  "IndexRow",
  "applyPageFilters",
  "resolveSyncPanel",
  "indexSyncPanelAttention",
  "FormattedFileMarkdown",
  "InboxMessageRow",
  "InboxEntryContent",
  "InboxBody",
];

async function observe(page: Page, action: () => Promise<void>) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  await cdp.send("Profiler.enable");
  await cdp.send("Profiler.startPreciseCoverage", {
    callCount: true,
    detailed: true,
  });
  const metrics = async () =>
    Object.fromEntries(
      (await cdp.send("Performance.getMetrics")).metrics.map(
        ({ name, value }) => [name, value],
      ),
    );
  const before = await metrics();
  await action();
  const after = await metrics();
  const { result } = await cdp.send("Profiler.takePreciseCoverage");
  await cdp.send("Profiler.stopPreciseCoverage");
  await cdp.detach();
  const counts = Object.fromEntries(names.map((name) => [name, 0]));
  for (const script of result) {
    if (!script.url.includes("/src/")) continue;
    for (const fn of script.functions) {
      if (names.includes(fn.functionName))
        counts[fn.functionName] += fn.ranges[0].count;
    }
  }
  return {
    counts,
    scriptMs: (after.ScriptDuration - before.ScriptDuration) * 1000,
    taskMs: (after.TaskDuration - before.TaskDuration) * 1000,
  };
}

// Reproduce fresh JSON bridge objects and the native selection epoch.
async function installSyncWorkload(page: Page) {
  await page.evaluate(() => {
    const bridge = (window as any).__TAURI_INTERNALS__;
    const invoke = bridge.invoke;
    let epoch = 0;
    let completed = 0;
    (window as any).benchmarkActive = false;
    bridge.invoke = async (name: string, args: unknown) => {
      const progress = () => ({
        projectId: "one",
        label: "Uploading",
        direction: "upload",
        total: 1000,
        completed,
      });
      if (name === "sync_progress" && (window as any).benchmarkActive) {
        completed++;
        return { user: "user", progress: progress() };
      }
      if (name === "sync_queue_state") return [];
      const response = await invoke(name, args);
      if (name === "snapshot")
        return {
          ...structuredClone(response),
          projectSelectionEpoch: ++epoch,
          syncProgress: (window as any).benchmarkActive ? progress() : null,
        };
      return response;
    };
  });
}

const activateSync = (page: Page) =>
  page.evaluate(() => ((window as any).benchmarkActive = true));

async function listWorkload(page: Page, sessions: number) {
  await listsIndexFixture(page, { sessions });
  await page.getByRole("button", { name: /^Sessions/ }).click();
  await page.locator(".index-table tbody th").first().waitFor();
  const search = page.getByRole("searchbox", { name: /Search sessions/i });
  await search.waitFor();
  await installSyncWorkload(page);
  await page.waitForTimeout(3500);
  const idle = await observe(page, () => page.waitForTimeout(6200));
  await activateSync(page);
  const active = await observe(page, () => page.waitForTimeout(3200));
  await page.getByRole("button", { name: /^Syncing/ }).waitFor();
  const typing = await observe(page, async () => {
    await search.focus();
    await page.evaluate(() => {
      const times: number[] = [];
      (window as any).benchmarkTimes = times;
      document.addEventListener(
        "input",
        (event) => {
          if (!(event.target instanceof HTMLInputElement)) return;
          const start = performance.now();
          requestAnimationFrame(() => times.push(performance.now() - start));
        },
        { capture: true },
      );
    });
    for (const key of "Archived session 1") {
      await page.keyboard.insertText(key);
      await page.evaluate(
        () =>
          new Promise<void>((resolve) =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
          ),
      );
    }
    if ((await search.inputValue()) !== "Archived session 1")
      throw new Error("Search input lost text");
    const titles = await page.locator(".index-table-open").allTextContents();
    if (
      !titles.length ||
      !titles.every((title) =>
        title.toLowerCase().includes("archived session 1"),
      )
    )
      throw new Error("Search results are stale");
  });
  const times = await page.evaluate(
    () => (window as any).benchmarkTimes as number[],
  );
  return { idle, active, typing, inputToFrameMs: times };
}

async function readerWorkload(page: Page) {
  const sections = Array.from(
    { length: 120 },
    (_, index) =>
      `## Decision ${index + 1}\n\nReview the **synthetic** notes and the [reference](https://example.invalid/).\n\n- Verify the expected result.\n- Preserve the previous version.\n\n| Step | State |\n| --- | --- |\n| Review | Ready |\n`,
  ).join("\n");
  const view = await detailGalleryFixture(page, {
    kind: "memory",
    content: sections,
  });
  const reader = view.getByRole("article", { name: "Rendered Markdown" });
  await reader
    .getByRole("heading", { name: "Decision 120", exact: true })
    .waitFor({ state: "attached" });
  await installSyncWorkload(page);
  await page.waitForTimeout(3500);
  await activateSync(page);
  const active = await observe(page, () => page.waitForTimeout(3200));
  await page.getByRole("button", { name: /^Syncing/ }).waitFor();
  if ((await reader.getByRole("heading").count()) !== 120)
    throw new Error("Reader lost content");
  return { active };
}

async function inboxWorkload(page: Page) {
  await inboxFixture(page);
  await page.evaluate(() => {
    const { items } = (window as unknown as InboxFixture).inboxState;
    const prototype = items[0];
    for (let index = 0; index < 100; index++)
      items.push({
        ...prototype,
        id: crypto.randomUUID(),
        title: `Synthetic handoff ${index + 1}`,
      });
  });
  await page.getByRole("button", { name: "Inbox", exact: true }).click();
  const rows = page.locator(".inbox-row");
  await rows.nth(103).waitFor({ state: "attached" });
  await rows.first().hover();
  await page.waitForTimeout(500);
  const hover = await observe(page, async () => {
    for (let index = 0; index < 20; index++) {
      await rows.nth(1 + (index % 4)).hover();
      await page.waitForTimeout(40);
    }
  });
  if ((await rows.count()) !== 104) throw new Error("Inbox lost rows");
  return { hover };
}

const browser = await chromium.launch({
  channel: process.platform === "darwin" ? "chrome" : undefined,
});
try {
  const workloads = [
    { name: "sessions-16", run: (page: Page) => listWorkload(page, 16) },
    { name: "sessions-2000", run: (page: Page) => listWorkload(page, 2000) },
    { name: "markdown-120-sections", run: readerWorkload },
    { name: "inbox-104-rows", run: inboxWorkload },
  ];
  for (const workload of workloads) {
    for (let sample = 1; sample <= repeats; sample++) {
      const order =
        sample % 2 || targets.length === 1 ? targets : [targets[1], targets[0]];
      for (const target of order) {
        const context = await browser.newContext({
          baseURL: target.url,
          viewport: { width: 1160, height: 800 },
          colorScheme: "dark",
        });
        try {
          const page = await context.newPage();
          const result = await workload.run(page);
          console.log(
            JSON.stringify({
              workload: workload.name,
              revision: target.revision,
              sample,
              ...result,
            }),
          );
        } finally {
          await context.close();
        }
      }
    }
  }
} finally {
  await browser.close();
}
