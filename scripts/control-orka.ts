#!/usr/bin/env bun
import { spawn, execFileSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { createServer as createHttpServer } from "node:http";
import { createRequire } from "node:module";
import { createServer as createNetServer } from "node:net";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

type Flags = Record<string, string | true>;
type State = {
  daemonPid: number;
  vitePid: number;
  url: string;
  controlPort: number;
  root: string;
  revision: string;
  dirty: boolean;
  fixture: string;
  viewport: string;
  startedAt: string;
};

const usage = `control-orka: drive the Orka desktop renderer for verification.

  fixtures                               list the fixtures and their options files
  launch --fixture <name> [--export <fn>] [--scene '<json>' | --scene-file <file>] [--clock <iso time>]
         [--viewport 1160x800] [--headed]
  doctor
  click|hover|fill|press|wait   <target> [--value <text>] [--key <key>] [--timeout <ms>]
  snapshot --path <file> [<target>]      ARIA snapshot of the page or one element
  screenshot --path <file> [--full]
  eval --expr '<js expression>'          read page state as JSON; do not mutate
  resize --viewport <WxH>
  stop

  <target> is one of:
    --role <role> --name <accessible name> [--exact] [--nth <i>]
    --text <visible text> [--exact] [--nth <i>]
    --label <form label>
    --selector <css>

  Common flags: --root <checkout> (default: cwd), --run <name> (default: default).
  State and logs live in <root>/artifacts/verify/<run>/. Evidence paths are relative to it.`;

function parse(argv: string[]): { command: string; flags: Flags } {
  const [command = "", ...rest] = argv;
  const flags: Flags = {};
  for (let i = 0; i < rest.length; i++) {
    const item = rest[i];
    if (!item.startsWith("--")) fail(`Unexpected argument: ${item}`);
    const next = rest[i + 1];
    if (next === undefined || next.startsWith("--"))
      flags[item.slice(2)] = true;
    else flags[item.slice(2)] = rest[++i];
  }
  return { command, flags };
}

function fail(message: string): never {
  console.error(message);
  process.exit(1);
}

const text = (flags: Flags, name: string) =>
  typeof flags[name] === "string" ? flags[name] : undefined;

function locations(flags: Flags) {
  const root = resolve(text(flags, "root") ?? process.cwd());
  const run = join(
    root,
    "artifacts",
    "verify",
    text(flags, "run") ?? "default",
  );
  return {
    root,
    run,
    stateFile: join(run, "state.json"),
    log: join(run, "daemon.log"),
  };
}

const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

function git(root: string, ...args: string[]) {
  return execFileSync("git", ["-C", root, ...args], {
    encoding: "utf8",
  }).trim();
}

const freePort = () =>
  new Promise<number>((done, reject) => {
    const server = createNetServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      const port = typeof address === "object" && address ? address.port : 0;
      server.close(() => done(port));
    });
  });

const stoppers: (() => void)[] = [];
const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

function readState(stateFile: string): State {
  if (!existsSync(stateFile) || !readFileSync(stateFile, "utf8"))
    fail(
      `No running instance for this run. Start one with: launch --fixture <name>`,
    );
  return JSON.parse(readFileSync(stateFile, "utf8")) as State;
}

async function send(state: State, body: unknown) {
  const response = await fetch(`http://127.0.0.1:${state.controlPort}/`, {
    method: "POST",
    body: JSON.stringify(body),
  }).catch(() => undefined);
  if (!response) fail("The control daemon is not answering. Run: doctor");
  const result = (await response.json()) as {
    ok: boolean;
    value?: unknown;
    error?: string;
  };
  if (!result.ok) fail(result.error ?? "Command failed");
  return result.value;
}

function listFixtures(flags: Flags) {
  const folder = join(locations(flags).root, "tests/ui/fixtures");
  for (const file of readdirSync(folder).sort()) {
    const exported = [
      ...readFileSync(join(folder, file), "utf8").matchAll(
        /^export (?:async )?function (\w+)\(\s*page\b/gm,
      ),
    ].map(([, name]) => name);
    if (exported.length)
      console.log(
        `${file.replace(/\.ts$/, "").padEnd(24)} ${exported.join(", ")}`,
      );
  }
  console.log(
    "Read tests/ui/fixtures/<name>.ts for the options each one takes.",
  );
}

async function launch(flags: Flags) {
  const { root, run, stateFile, log } = locations(flags);
  const fixture =
    text(flags, "fixture") ??
    fail(
      "launch needs --fixture <name>. They are the files in tests/ui/fixtures.",
    );
  if (!existsSync(join(root, "tests/ui/fixtures", `${fixture}.ts`)))
    fail(`No fixture at tests/ui/fixtures/${fixture}.ts in ${root}`);
  if (existsSync(stateFile)) {
    const raw = readFileSync(stateFile, "utf8");
    const old = raw ? (JSON.parse(raw) as State) : undefined;
    if (old && alive(old.daemonPid))
      fail(
        `Run "${text(flags, "run") ?? "default"}" is already live at ${old.url}. Stop it first or pass --run <other name>.`,
      );
  }
  mkdirSync(run, { recursive: true });
  writeFileSync(
    join(run, "launch.json"),
    JSON.stringify({
      root,
      fixture,
      exportName: text(flags, "export"),
      scene: text(flags, "scene")
        ? JSON.parse(text(flags, "scene") as string)
        : undefined,
      sceneFile: text(flags, "scene-file")
        ? resolve(text(flags, "scene-file") as string)
        : undefined,
      clock: text(flags, "clock"),
      viewport: text(flags, "viewport") ?? "1160x800",
      headed: flags.headed === true,
    }),
  );
  writeFileSync(stateFile, "");
  const out = openSync(log, "w");
  const daemon = spawn(
    process.execPath,
    [
      process.argv[1],
      "__daemon",
      "--root",
      root,
      "--run",
      text(flags, "run") ?? "default",
    ],
    {
      cwd: root,
      detached: true,
      stdio: ["ignore", out, out],
    },
  );
  daemon.unref();
  for (let waited = 0; waited < 120_000; waited += 500) {
    await sleep(500);
    const raw = existsSync(stateFile) ? readFileSync(stateFile, "utf8") : "";
    if (raw) {
      const state = JSON.parse(raw) as State;
      console.log(
        `Ready: ${state.url} fixture=${state.fixture} viewport=${state.viewport} revision=${state.revision.slice(0, 8)}${state.dirty ? " (dirty)" : ""}`,
      );
      console.log(`Run folder: ${run}`);
      return;
    }
    if (daemon.pid && !alive(daemon.pid)) break;
  }
  fail(
    `Launch failed. Last log lines:\n${readFileSync(log, "utf8").split("\n").slice(-25).join("\n")}`,
  );
}

async function daemon(flags: Flags) {
  const { root, run, stateFile } = locations(flags);
  const config = JSON.parse(readFileSync(join(run, "launch.json"), "utf8")) as {
    root: string;
    fixture: string;
    exportName?: string;
    scene?: unknown;
    sceneFile?: string;
    clock?: string;
    viewport: string;
    headed: boolean;
  };
  const [width, height] = config.viewport.split("x").map(Number);
  const port = await freePort();
  const url = `http://127.0.0.1:${port}`;
  const vite = spawn(
    process.execPath,
    ["run", "--cwd", "apps/mac", "dev", "--port", String(port), "--strictPort"],
    {
      cwd: root,
      detached: true,
      stdio: "inherit",
      env: { ...process.env, VITE_ORKA_CLOUD_URL: "https://api.tryorca.ai" },
    },
  );
  const stopVite = () => {
    try {
      if (vite.pid) process.kill(-vite.pid, "SIGTERM");
    } catch {
      /* already gone */
    }
  };
  stoppers.push(stopVite);
  let up = false;
  for (let waited = 0; waited < 90_000 && !up; waited += 500) {
    await sleep(500);
    up = await fetch(url).then(
      (r) => r.ok,
      () => false,
    );
    if (vite.exitCode !== null) break;
  }
  if (!up) {
    stopVite();
    throw new Error(`The dev server did not answer at ${url}`);
  }
  const require = createRequire(join(root, "package.json"));
  const { chromium } =
    require("@playwright/test") as typeof import("@playwright/test");
  const browser = await chromium.launch({
    headless: !config.headed,
    channel: process.platform === "darwin" ? "chrome" : undefined,
  });
  stoppers.push(() => void browser.close());
  const context = await browser.newContext({
    baseURL: url,
    viewport: { width, height },
  });
  await context.addInitScript("globalThis.__name = (value) => value;");
  const page = await context.newPage();
  page.on("console", (message) => {
    if (message.type() === "error")
      console.log(`[page error] ${message.text()}`);
  });
  page.on("pageerror", (error) =>
    console.log(`[page exception] ${error.message}`),
  );
  const module = (await import(
    pathToFileURL(join(root, "tests/ui/fixtures", `${config.fixture}.ts`)).href
  )) as Record<string, unknown>;
  const exportName =
    config.exportName ??
    Object.keys(module).find(
      (name) => name.endsWith("Fixture") && typeof module[name] === "function",
    ) ??
    (typeof module.open === "function" ? "open" : undefined);
  if (!exportName || typeof module[exportName] !== "function")
    throw new Error(
      `tests/ui/fixtures/${config.fixture}.ts has no fixture function. Pass --export <name>. Exports: ${Object.keys(module).join(", ")}`,
    );
  let scene: unknown = config.scene ?? {};
  if (config.sceneFile) {
    const loaded = config.sceneFile.endsWith(".json")
      ? (JSON.parse(readFileSync(config.sceneFile, "utf8")) as unknown)
      : (
          (await import(pathToFileURL(config.sceneFile).href)) as {
            default: unknown;
          }
        ).default;
    scene =
      typeof loaded === "function"
        ? (loaded as (fixtures: unknown) => unknown)(module)
        : loaded;
  }
  if (config.clock) await page.clock.setFixedTime(new Date(config.clock));
  await (module[exportName] as (...args: unknown[]) => Promise<unknown>)(
    page,
    scene,
  );
  if (page.url() === "about:blank") await page.goto("/");
  await page.setViewportSize({ width, height });
  await page.locator("#root main").first().waitFor({ timeout: 30_000 });

  type Request = Flags & { action: string };
  const target = (request: Request) => {
    const exact = request.exact === true;
    const base =
      typeof request.role === "string"
        ? page.getByRole(
            request.role as Parameters<typeof page.getByRole>[0],
            typeof request.name === "string"
              ? { name: request.name, exact }
              : undefined,
          )
        : typeof request.text === "string"
          ? page.getByText(request.text, { exact })
          : typeof request.label === "string"
            ? page.getByLabel(request.label, { exact })
            : typeof request.selector === "string"
              ? page.locator(request.selector)
              : undefined;
    if (!base) return undefined;
    return typeof request.nth === "string"
      ? base.nth(Number(request.nth))
      : base;
  };
  const evidence = (path: unknown) => {
    if (typeof path !== "string") throw new Error("Pass --path <file>");
    const file = isAbsolute(path) ? path : join(run, path);
    mkdirSync(dirname(file), { recursive: true });
    return file;
  };
  const act = async (request: Request): Promise<unknown> => {
    const timeout =
      typeof request.timeout === "string" ? Number(request.timeout) : 10_000;
    const locator = target(request);
    const need = () =>
      locator ??
      (() => {
        throw new Error(
          "Pass a target: --role/--name, --text, --label or --selector",
        );
      })();
    switch (request.action) {
      case "ping":
        return {
          url: page.url(),
          title: await page.title(),
          rendered: (await page.locator("#root main").count()) > 0,
          loadError:
            (await page
              .getByRole("alert")
              .filter({ hasText: "Could not load Orka" })
              .count()) > 0,
          fonts: await page.evaluate(
            `[...document.fonts].filter((font) => font.status === "loaded").map((font) => font.family).filter((family, index, all) => all.indexOf(family) === index)`,
          ),
        };
      case "click":
        await need().click({ timeout });
        return "clicked";
      case "hover":
        await need().hover({ timeout });
        return "hovered";
      case "fill":
        await need().fill(
          typeof request.value === "string" ? request.value : "",
          { timeout },
        );
        return "filled";
      case "press":
        if (typeof request.key !== "string")
          throw new Error("Pass --key <key>");
        if (locator) await locator.press(request.key, { timeout });
        else await page.keyboard.press(request.key);
        return "pressed";
      case "wait":
        await need()
          .first()
          .waitFor({
            state: request.hidden === true ? "hidden" : "visible",
            timeout,
          });
        return request.hidden === true ? "hidden" : "visible";
      case "snapshot": {
        const file = evidence(request.path);
        writeFileSync(
          file,
          (await (locator ?? page.locator("body")).ariaSnapshot({ timeout })) +
            "\n",
        );
        return file;
      }
      case "screenshot": {
        const file = evidence(request.path);
        await page.screenshot({
          path: file,
          fullPage: request.full === true,
          animations: "disabled",
        });
        return file;
      }
      case "eval":
        if (typeof request.expr !== "string")
          throw new Error("Pass --expr '<js expression>'");
        return page.evaluate(`(${request.expr})`);
      case "resize": {
        if (typeof request.viewport !== "string")
          throw new Error("Pass --viewport <WxH>");
        const [w, h] = request.viewport.split("x").map(Number);
        await page.setViewportSize({ width: w, height: h });
        return `${w}x${h}`;
      }
      default:
        throw new Error(`Unknown action: ${request.action}`);
    }
  };

  const control = createHttpServer((request, response) => {
    let body = "";
    request.on("data", (chunk) => (body += chunk));
    request.on("end", () => {
      void act(JSON.parse(body) as Request).then(
        (value) => response.end(JSON.stringify({ ok: true, value })),
        (error: Error) =>
          response.end(
            JSON.stringify({
              ok: false,
              error: error.message.split("\n").slice(0, 12).join("\n"),
            }),
          ),
      );
    });
  });
  await new Promise<void>((done) => control.listen(0, "127.0.0.1", done));
  const address = control.address();
  const state: State = {
    daemonPid: process.pid,
    vitePid: vite.pid ?? 0,
    url,
    controlPort: typeof address === "object" && address ? address.port : 0,
    root,
    revision: git(root, "rev-parse", "HEAD"),
    dirty: git(root, "status", "--porcelain", "--untracked-files=no") !== "",
    fixture: `${config.fixture}#${exportName}`,
    viewport: config.viewport,
    startedAt: new Date().toISOString(),
  };
  writeFileSync(stateFile, JSON.stringify(state, null, 2));
  const shutdown = () => {
    void browser.close().finally(() => {
      stopVite();
      process.exit(0);
    });
  };
  process.on("SIGTERM", shutdown);
  process.on("SIGINT", shutdown);
}

async function doctor(flags: Flags) {
  const { root, stateFile } = locations(flags);
  if (!existsSync(stateFile) || !readFileSync(stateFile, "utf8"))
    fail(
      "FAIL no instance for this run. Start one with: launch --fixture <name>",
    );
  const state = JSON.parse(readFileSync(stateFile, "utf8")) as State;
  const checks: [string, boolean, string][] = [];
  checks.push([
    "control daemon is ours and alive",
    alive(state.daemonPid),
    `pid ${state.daemonPid}`,
  ]);
  checks.push([
    "dev server is ours and alive",
    alive(state.vitePid),
    `pid ${state.vitePid}`,
  ]);
  checks.push([
    "dev server answers",
    await fetch(state.url).then(
      (r) => r.ok,
      () => false,
    ),
    state.url,
  ]);
  const ping = (await fetch(`http://127.0.0.1:${state.controlPort}/`, {
    method: "POST",
    body: JSON.stringify({ action: "ping" }),
  })
    .then((r) => r.json())
    .catch(() => undefined)) as
    | {
        ok: boolean;
        value?: {
          url: string;
          rendered: boolean;
          loadError: boolean;
          fonts: string[];
        };
      }
    | undefined;
  checks.push([
    "app rendered in the browser",
    ping?.value?.rendered === true,
    ping?.value?.url ?? "no answer",
  ]);
  checks.push([
    "app loaded without a startup error",
    ping?.value?.loadError === false,
    "no 'Could not load Orka' alert",
  ]);
  checks.push([
    "the app's own fonts loaded",
    (ping?.value?.fonts?.length ?? 0) > 0,
    ping?.value?.fonts?.join(", ") ||
      "none loaded: text is in a fallback font, so captures and sizes are wrong. Run bun install in this checkout; do not symlink node_modules from another one",
  ]);
  checks.push([
    "serving the checkout you named",
    state.root === root,
    state.root,
  ]);
  const revision = git(root, "rev-parse", "HEAD");
  checks.push([
    "checkout is at the launched revision",
    revision === state.revision,
    `launched ${state.revision.slice(0, 8)}, now ${revision.slice(0, 8)}`,
  ]);
  for (const [name, ok, detail] of checks)
    console.log(`${ok ? "ok  " : "FAIL"} ${name} (${detail})`);
  console.log(
    `fixture ${state.fixture}, viewport ${state.viewport}, started ${state.startedAt}${state.dirty ? ", launched with uncommitted tracked changes" : ""}`,
  );
  if (checks.some(([, ok]) => !ok)) process.exit(1);
}

async function stop(flags: Flags) {
  const { stateFile } = locations(flags);
  if (!existsSync(stateFile) || !readFileSync(stateFile, "utf8"))
    return console.log("Nothing to stop.");
  const state = JSON.parse(readFileSync(stateFile, "utf8")) as State;
  if (alive(state.daemonPid)) process.kill(state.daemonPid, "SIGTERM");
  for (
    let waited = 0;
    waited < 8000 && (alive(state.daemonPid) || alive(state.vitePid));
    waited += 250
  )
    await sleep(250);
  if (alive(state.vitePid)) {
    try {
      process.kill(-state.vitePid, "SIGKILL");
    } catch {
      /* already gone */
    }
  }
  if (alive(state.daemonPid)) process.kill(state.daemonPid, "SIGKILL");
  writeFileSync(stateFile, "");
  console.log(
    "Stopped the instance this run started. Evidence in the run folder is kept.",
  );
}

const { command, flags } = parse(process.argv.slice(2));
if (command === "launch") await launch(flags);
else if (command === "fixtures") listFixtures(flags);
else if (command === "__daemon")
  await daemon(flags).catch((error: Error) => {
    console.log(error.stack ?? error.message);
    for (const stopper of stoppers) stopper();
    process.exit(1);
  });
else if (command === "doctor") await doctor(flags);
else if (command === "stop") await stop(flags);
else if (
  [
    "click",
    "hover",
    "fill",
    "press",
    "wait",
    "snapshot",
    "screenshot",
    "eval",
    "resize",
  ].includes(command)
) {
  const value = await send(readState(locations(flags).stateFile), {
    ...flags,
    action: command,
  });
  console.log(
    typeof value === "string" ? value : JSON.stringify(value, null, 2),
  );
} else {
  console.log(usage);
  if (command && command !== "help") process.exit(1);
}
