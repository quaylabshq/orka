// Run with a debug desktop, Go and Docker. Only the GitHub provider and
// disposable account authentication use the API's test-only callbacks.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import {
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  realpath,
  rename,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { setTimeout as sleep } from "node:timers/promises";

const home = await realpath(await mkdtemp(join(tmpdir(), "folder-identity-")));
const accounts = [randomUUID(), randomUUID()];
const original = ["one", "two", "three", "four", "five"].map(
  (name) => "team/" + name,
);
const current = [
  "team/renamed",
  "next/two",
  "next/service",
  "next/web",
  "team/five",
];
const secret = randomBytes(32).toString("hex");
const container = "folder-test-" + randomUUID();
const bridge = join(home, "api");
const desktop = resolve(
  process.env.ORKA_TEST_NATIVE_BINARY ??
    "apps/mac/src-tauri/target/debug/portable-workspace-mac",
);
let moved = false;
let denied = true;
let registering = true;
let lastLookups = 0;
let device = 0;

// The last repo only moves on disk. All five IDs remain stable across
// independent clones even when no checkout ever saw the old GitHub URL.
function github(input: {
  url: string;
  headers: Record<string, string>;
  body?: string;
}) {
  const { pathname } = new URL(input.url);
  const reply = (value: unknown, status = 200) => ({
    status,
    body: JSON.stringify(value),
  });
  if (pathname === "/login/device/code")
    return reply({
      device_code: String(++device),
      user_code: "ABCD-EFGH",
      verification_uri: "https://github.com/login/device",
      expires_in: 900,
      interval: 5,
    });
  if (pathname === "/login/oauth/access_token") {
    const id = JSON.parse(input.body!).device_code;
    return reply({
      access_token: "fixture-" + id,
      refresh_token: randomUUID(),
      expires_in: 28800,
    });
  }
  const actor = input.headers.Authorization?.match(
    /^Bearer fixture-([12])$/,
  )?.[1];
  if (!actor) return reply({}, 401);
  if (pathname === "/user")
    return reply({ id: Number(actor), login: "fixture-" + actor });
  if (moved && pathname === "/repos/" + original[0]) {
    // Someone else has claimed the old address.
    return reply({
      id: 900,
      full_name: original[0],
      default_branch: "main",
      private: true,
    });
  }
  const names = moved ? current : original;
  const i = names.findIndex(
    (name, index) =>
      pathname === "/repos/" + name ||
      pathname === "/repositories/" + (index + 200),
  );
  if (i < 0) return reply({}, 404);
  if (registering && actor === "1" && i === 4 && ++lastLookups > 1)
    return reply({}, 403);
  if (denied && actor === "2" && i === 3) return reply({}, 403);
  return reply({
    id: i + 200,
    full_name: names[i],
    default_branch: "main",
    private: true,
  });
}

const callback = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    if (request.headers.get("x-orka-test-secret") !== secret)
      return new Response(null, { status: 403 });
    const input = await request.json();
    if (input.method === "github")
      return Response.json({ result: github(input) });
    if (input.method === "authenticate" && accounts.includes(input.token))
      return Response.json({ result: input.token });
    return Response.json({
      error: { message: "Unknown fixture", status: 403 },
    });
  },
});
const cleanup: (() => Promise<void>)[] = [];
function start(command: string, args: string[], env: NodeJS.ProcessEnv) {
  const child = spawn(command, args, {
    env: { HOME: home, PATH: process.env.PATH, ...env },
    stdio: ["pipe", "pipe", "inherit"],
  });
  const closed = new Promise<void>((done) => child.once("close", () => done()));
  cleanup.unshift(async () => {
    child.kill();
    await closed;
  });
  const lines = createInterface({ input: child.stdout })[
    Symbol.asyncIterator
  ]();
  return async <T>(input?: unknown): Promise<T> => {
    if (input) child.stdin.write(JSON.stringify(input) + "\n");
    const line = await lines.next();
    assert.ok(!line.done, command + " exited");
    return JSON.parse(line.value);
  };
}

const docker = (...args: string[]) =>
  execFileSync("docker", args, {
    encoding: "utf8",
    env: { ...process.env, POSTGRES_PASSWORD: secret },
  }).trim();
const sql = (query: string) =>
  docker(
    "exec",
    container,
    "psql",
    "-v",
    "ON_ERROR_STOP=1",
    "-U",
    "postgres",
    "-tAc",
    query,
  );
async function startApi() {
  execFileSync(
    "go",
    ["build", "-tags", "orkatest", "-o", bridge, "./cmd/orka-test-server"],
    { cwd: process.env.ORKA_TEST_SERVER_ROOT ?? "server" },
  );
  docker(
    "run",
    "--rm",
    "-d",
    "--name",
    container,
    "-p",
    "127.0.0.1::5432",
    "-e",
    "POSTGRES_PASSWORD",
    "postgres:17",
  );
  cleanup.unshift(async () => {
    docker("rm", "-f", container);
  });
  const host = docker("port", container, "5432/tcp");
  for (let n = 0; n < 60; n++) {
    if (
      docker(
        "exec",
        container,
        "sh",
        "-c",
        "pg_isready -h 127.0.0.1 -U postgres || true",
      ).includes("accepting connections")
    )
      break;
    assert.ok(n < 59, "PostgreSQL was not ready");
    await sleep(250);
  }
  const read = start(bridge, [], {
    DATABASE_URL: `postgresql://postgres:${secret}@${host}/postgres?sslmode=disable`,
    BLOB_ROOT: join(home, "blobs"),
    MEMORY_JEV_ENABLED: "false",
    ORKA_TEST_SECRET: secret,
    ORKA_TEST_CALLBACK: callback.url.origin,
  });
  const { origin } = await read<{ origin: string }>();
  const control = async (method: string, args = {}) => {
    const response = await fetch(origin + "/control", {
      method: "POST",
      headers: {
        "content-type": "application/json",
        "x-orka-test-secret": secret,
      },
      body: JSON.stringify({ method, args }),
    });
    const result = await response.json();
    assert.ok(!result.error, result.error?.message);
    return result.result;
  };
  await control("migrate");
  await control("configure", {
    settings: { mode: "self-hosted", password: true },
    github: {
      enabled: true,
      clientId: "fixture",
      clientSecret: randomUUID(),
      appSlug: "fixture",
      encryptionKey: randomBytes(32).toString("base64"),
      webhookSecret: randomUUID(),
    },
  });
  const projectId: string = await control("createProject", {
    user: accounts[0],
    name: "Five folders",
    governed: true,
  });
  sql(
    `insert into orka.members values ('${projectId}','${accounts[1]}','member')`,
  );
  return { origin, projectId };
}

type Source = { id: string; name: string; path?: string; repository?: unknown };
async function profile(index: number, origin: string, projectId: string) {
  const root = join(home, "profile-" + index);
  const user = accounts[index];
  await mkdir(root);
  const learning = join(root, "learning");
  const call = start(desktop, ["--orka-native-test"], {
    ORKA_TEST_HOME: root,
    HOME: root,
    CLAUDE_CONFIG_DIR: learning,
  });
  async function request<T>(input: unknown) {
    const reply = await call<{ value: T; error?: string }>(input);
    if (reply.error) throw new Error(reply.error);
    return reply.value;
  }
  await request({ action: "setup", user, url: origin, projectId, sources: [] });
  const catalog = async () => {
    const response = await request<{
      projects: { id: string; sources: Source[] }[];
    }>({ action: "project", operation: "list", input: {} });
    return response.projects.find((project) => project.id === projectId)!
      .sources;
  };
  await catalog();
  await request({
    action: "project",
    operation: "sharing-kind",
    input: { projectId, kind: "memory", enabled: true },
  });
  const authorize = async (action: string, input = {}) => {
    const response = await fetch(origin + "/v2/github/action", {
      method: "POST",
      headers: {
        Authorization: "Bearer " + user,
        "Content-Type": "application/json",
        "X-Orka-Governance": "1",
      },
      body: JSON.stringify({ action, input }),
    });
    const data = await response.json();
    assert.ok(response.ok, data.error);
    return data;
  };
  const signIn = async () => {
    const { id } = await authorize("begin");
    sql(
      `update orka.github_authorizations set next_poll_at=now() where id='${id}'`,
    );
    assert.equal((await authorize("poll", { id })).connected, true);
  };
  const inspect = <T>(fn: (db: DatabaseSync) => T) => {
    const db = new DatabaseSync(
      join(
        root,
        "orka",
        "services",
        createHash("sha256").update(origin).digest("hex"),
        user,
        "sync.sqlite",
      ),
    );
    try {
      return fn(db);
    } finally {
      db.close();
    }
  };
  return {
    catalog,
    signIn,
    root,
    connect: async (path: string, expected = "connected") => {
      const result = await request<{
        state: string;
        reason?: string;
        message?: string;
      }>({
        action: "repository",
        operation: "attach-folder",
        context: { user, service: origin },
        input: { projectId, path },
      });
      assert.equal(result.state, expected, JSON.stringify(result));
      return result;
    },
    learn: async (path: string, author: string, i: number) => {
      const dir = join(
        learning,
        "projects",
        path.replace(/[^A-Za-z0-9]/g, "-"),
        "memory",
      );
      await mkdir(dir, { recursive: true });
      await writeFile(
        join(dir, author + ".md"),
        author + " learning for folder " + i + "\n",
      );
    },
    sync: async () => {
      // Governed projects pull permissions before uploading queued changes.
      for (let pass = 0; pass < 3; pass++) await request({ action: "sync" });
    },
    // Move only the local grace period into the past. No source mappings,
    // remote identities or queue rows are seeded or altered by the test.
    elapseGrace: () =>
      inspect((db) =>
        db.exec(
          "UPDATE meta SET value='0' WHERE key LIKE 'source-sync-after:%'",
        ),
      ),
    pending: () =>
      inspect((db) =>
        db
          .prepare(
            "SELECT path,error FROM outbox UNION ALL SELECT source AS path,error FROM errors",
          )
          .all(),
      ),
  };
}

function git(path: string, ...args: string[]) {
  return execFileSync("git", ["-C", path, ...args], {
    encoding: "utf8",
    env: { HOME: home, PATH: process.env.PATH, GIT_CONFIG_NOSYSTEM: "1" },
  }).trim();
}

async function run() {
  const { origin, projectId } = await startApi();
  const owner = await profile(0, origin, projectId);
  const paths: string[] = [];
  for (const [i, name] of original.entries()) {
    const path = join(owner.root, "folder-" + i);
    git(home, "init", "-q", "-b", "main", path);
    git(
      path,
      "-c",
      "user.name=Fixture",
      "-c",
      "user.email=fixture@example.invalid",
      "commit",
      "-qm",
      "Initial",
      "--allow-empty",
    );
    git(path, "remote", "add", "origin", "https://github.com/" + name + ".git");
    await owner.connect(path);
    paths.push(path);
  }
  const identities = () =>
    sql(
      "select count(*) from orka.source_repositories where repository ? 'privateId'",
    );
  assert.equal(identities(), "0");
  await owner.signIn();
  await owner.sync();
  assert.equal(identities(), "4");
  registering = false;
  const registered = await owner.catalog();
  assert.equal(registered.length, 5);
  const ids = paths.map(
    (path) => registered.find((row) => row.path === path)!.id,
  );
  assert.equal(new Set(ids).size, 5);
  for (const [i, path] of paths.entries()) await owner.learn(path, "Owner", i);
  await owner.sync();
  const uploaded = () =>
    sql("select count(*) from orka.resources where payload->>'kind'='memory'");
  assert.equal(uploaded(), "0");
  assert.equal(identities(), "5", "refresh remembers an interrupted link");
  owner.elapseGrace();
  await owner.sync();

  assert.deepEqual(owner.pending(), []);
  assert.equal(uploaded(), "5");
  moved = true;
  const member = await profile(1, origin, projectId);
  await member.signIn();
  // A private identity helps find a source without sharing repository names.
  const response = await fetch(origin + "/v2/projects", {
    headers: {
      Authorization: "Bearer " + accounts[1],
      "X-Orka-Governance": "1",
    },
  });
  assert.ok(response.ok);
  const catalog = await response.text();
  assert.doesNotMatch(catalog, /privateId|github\.com|team\/|next\//);
  const clones = current.map((name, i) => {
    const path = join(member.root, "checkout-" + (10 - i));
    git(home, "clone", "-q", "--no-local", paths[i], path);
    git(path, "remote", "set-url", "origin", "git@github.com:" + name + ".git");
    return path;
  });
  const unrelated = join(member.root, "reused");
  git(home, "clone", "-q", "--no-local", paths[0], unrelated);
  git(
    unrelated,
    "remote",
    "set-url",
    "origin",
    "git@github.com:" + original[0] + ".git",
  );
  await member.connect(unrelated, "error");
  assert.ok((await member.catalog()).every((row) => !row.path));
  for (const i of [2, 0, 4, 3, 1]) {
    if (i === 3)
      assert.equal(
        (await member.connect(clones[i], "unavailable")).reason,
        "github-access",
      );
    else await member.connect(clones[i]);
  }
  function check(sources: Source[]) {
    assert.equal(sources.length, 5);
    for (const [i, id] of ids.entries()) {
      const source = sources.find((row) => row.id === id)!;
      assert.equal(source.path ?? null, denied && i === 3 ? null : clones[i]);
      assert.ok(!source.repository);
    }
  }
  check(await member.catalog());
  // A single denied checkout must not block the four other folders.
  member.elapseGrace();
  await member.sync();
  for (const [i, path] of clones.entries()) {
    if (i === 3)
      await assert.rejects(readdir(join(path, ".orka/memory/resources")), {
        code: "ENOENT",
      });
    else await checkCache(path, ["Owner learning for folder " + i + "\n"]);
  }
  denied = false;
  await member.connect(clones[3]);
  check(await member.catalog());

  const old = clones[4];
  clones[4] = join(member.root, "moved");
  await rename(old, clones[4]);
  await member.connect(clones[4]);
  check(await member.catalog());
  member.elapseGrace();
  await member.sync();
  async function checkCache(path: string, expected: string[]) {
    const dir = join(path, ".orka/memory/resources");
    const contents = await Promise.all(
      (await readdir(dir)).map((id) =>
        readFile(join(dir, id, "content.md"), "utf8"),
      ),
    );
    assert.deepEqual(contents.sort(), expected.sort());
  }
  for (const [i, path] of clones.entries()) {
    await checkCache(path, ["Owner learning for folder " + i + "\n"]);
    await member.learn(path, "Member", i);
  }
  await member.sync();
  assert.deepEqual(member.pending(), []);
  assert.equal(uploaded(), "10");
  await owner.sync();
  for (const [i, path] of paths.entries()) {
    await checkCache(path, [
      "Owner learning for folder " + i + "\n",
      "Member learning for folder " + i + "\n",
    ]);
  }
  assert.deepEqual(owner.pending(), []);
  assert.deepEqual(member.pending(), []);
  console.log(
    "Passed five path-only folder connections on two accounts, repository moves, permission recovery and memory sync in both directions.",
  );
}
try {
  await run();
} finally {
  for (const stop of cleanup) await stop();
  await callback.stop(true);
  await rm(home, { recursive: true, force: true });
}
