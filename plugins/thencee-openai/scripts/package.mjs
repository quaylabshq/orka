// Builds the ZIP that is uploaded to OpenAI's plugin directory, which serves
// ChatGPT and Codex: a root plugin.json in the Agent Plugins format, mcp.json
// with the Hosted MCP address, the skills and the plugin's icon. The skills
// are the full set in plugins/thencee-desktop/skills, which includes the local
// handoff. The Claude directory's folder carries a set without it.
//
// Usage: node plugins/thencee-openai/scripts/package.mjs [output.zip]
//
// It uploads nothing. It ends by printing what the directory still needs
// before the package can be submitted for review.
import {
  cp,
  lstat,
  mkdir,
  mkdtemp,
  readFile,
  readdir,
  rm,
  writeFile,
} from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const plugin = resolve(root, "../thencee");
const args = process.argv.slice(2);
if (args.length > 1 || args.some((arg) => arg.startsWith("--")))
  throw new Error(
    "Usage: node plugins/thencee-openai/scripts/package.mjs [output.zip]",
  );

const json = async (path) => JSON.parse(await readFile(path, "utf8"));
const manifest = {
  ...(await json(join(plugin, ".claude-plugin", "plugin.json"))),
  ...(await json(join(root, "../thencee-desktop/listing.json"))),
};
const openai = await json(join(root, "openai.json"));
// Review cases join the package once they have been run with the reviewers'
// test account. Until then they stay in review.draft.json, outside the ZIP.
const reviewPath = join(root, "review.json");
const review = existsSync(reviewPath) ? await json(reviewPath) : undefined;

const output = resolve(
  args[0] ?? `artifacts/thencee-openai-plugin-${manifest.version}.zip`,
);
if (!output.endsWith(".zip")) throw new Error("Output must end in .zip");

const fail = (message) => {
  throw new Error(`OpenAI plugin package: ${message}`);
};
const text = (label, value, max) => {
  if (typeof value !== "string" || !value.trim() || value.length > max)
    fail(`${label} must be text of at most ${max} characters`);
};
const url = (label, value, max) => {
  text(label, value, max);
  let parsed;
  try {
    parsed = new URL(value);
  } catch {
    fail(`${label} must be a URL`);
  }
  if (
    parsed.protocol !== "https:" ||
    parsed.username ||
    parsed.password ||
    parsed.hash
  )
    fail(`${label} must be an HTTPS URL without credentials or a fragment`);
};

// The limits OpenAI documents for a public submission.
if (
  !/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(manifest.name) ||
  manifest.name.length > 64
)
  fail("name must be lowercase letters, numbers and single hyphens");
if (!/^\d+\.\d+\.\d+$/.test(manifest.version))
  fail("version must be a semantic version");
text("description", manifest.description, 4000);
text("author.name", manifest.author?.name, 120);
url("author.url", manifest.author.url, 2048);
url("homepage", manifest.homepage, 2048);
url("repository", openai.repository, 2048);
if (!Array.isArray(manifest.keywords) || manifest.keywords.length > 25)
  fail("keywords must list at most 25 terms");

const face = openai.interface;
text("displayName", face.displayName, 30);
text("shortDescription", face.shortDescription, 30);
text("longDescription", face.longDescription, 4000);
text("developerName", face.developerName, 80);
text("category", face.category, 80);
if (
  !Array.isArray(face.capabilities) ||
  face.capabilities.length > 20 ||
  face.capabilities.some(
    (item) => typeof item !== "string" || item.length > 120,
  )
)
  fail("capabilities must list at most 20 labels of at most 120 characters");
for (const key of [
  "websiteURL",
  "supportURL",
  "privacyPolicyURL",
  "termsOfServiceURL",
])
  if (face[key] !== undefined) url(key, face[key], 1024);
const prompts = [face.defaultPrompt ?? []].flat();
if (
  prompts.length > 3 ||
  new Set(prompts).size !== prompts.length ||
  prompts.some(
    (prompt) =>
      typeof prompt !== "string" || prompt.length > 128 || prompt.includes("@"),
  )
)
  fail(
    "defaultPrompt takes up to three different prompts of at most 128 characters",
  );
for (const key of ["composerIcon", "logo"])
  if (face[key] !== "./assets/icon.png")
    fail(`${key} must be ./assets/icon.png`);

const server = openai.mcp;
if (!/^[a-z0-9-]+$/.test(server.name)) fail("the server needs a plain name");
url("MCP server URL", server.url, 2048);
if (server.auth.type !== "oauth" || server.auth.client?.mode !== "dcr")
  fail("the server signs in with OAuth and dynamic client registration");
for (const key of ["authorizationUrl", "tokenUrl", "registrationUrl"])
  url(key, server.auth[key], 2048);
if (Object.keys(server.auth.client).length !== 1)
  fail("with dynamic client registration, client holds only its mode");

// A PNG's size is in its header. Icons must be square, 48 to 4096 pixels a
// side and at most 5 MiB.
const icon = await readFile(join(plugin, ".claude-plugin", "icon.png"));
if (
  icon.subarray(0, 8).toString("latin1") !== "\u0089PNG\r\n\u001a\n" ||
  icon.subarray(12, 16).toString("latin1") !== "IHDR"
)
  fail("the icon must be a PNG");
const [width, height] = [icon.readUInt32BE(16), icon.readUInt32BE(20)];
if (width !== height || width < 48 || width > 4096 || icon.length > 5 * 2 ** 20)
  fail("the icon must be square, 48 to 4096 pixels a side, at most 5 MiB");

if (review) {
  const cases = review.test_cases ?? {};
  for (const entry of cases.positive ?? [])
    for (const key of [
      "description",
      "prompt",
      "tools_triggered",
      "expected_behavior",
    ])
      text(`positive case ${key}`, entry[key], 4000);
  for (const entry of cases.negative ?? [])
    for (const key of ["description", "prompt"])
      text(`negative case ${key}`, entry[key], 4000);
  if (review.demo_recording_url !== undefined)
    url("demo_recording_url", review.demo_recording_url, 2048);
  // Reviewers' sign-in details are entered in the dashboard, never packaged.
  if ("test_credentials" in review || "reviewer_instructions" in review)
    fail("review.json must not hold credentials or reviewer instructions");
}

const directory = await mkdtemp(join(tmpdir(), "thencee-openai-plugin-"));
try {
  const staged = join(directory, manifest.name);
  await mkdir(staged);
  await cp(join(root, "../thencee-desktop/skills"), join(staged, "skills"), {
    recursive: true,
    filter: async (path) => {
      const entry = await lstat(path);
      if (!entry.isFile() && !entry.isDirectory())
        throw new Error(`Invalid plugin package entry: ${path}`);
      return true;
    },
  });
  await mkdir(join(staged, "assets"));
  await writeFile(join(staged, "assets", "icon.png"), icon);
  await cp(join(root, "../../LICENSE"), join(staged, "LICENSE"));

  const write = (name, value) =>
    writeFile(join(staged, name), JSON.stringify(value, null, 2) + "\n");
  await write("plugin.json", {
    $schema: "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json",
    name: manifest.name,
    version: manifest.version,
    description: manifest.description,
    author: manifest.author,
    homepage: manifest.homepage,
    repository: openai.repository,
    license: manifest.license,
    // The listing serves ChatGPT and Codex, so the Claude Code tag stays out.
    keywords: manifest.keywords.filter((word) => word !== "claude-code"),
    extensions: {
      "com.openai": {
        interface: face,
        ...(review ? { review } : {}),
        publication: openai.publication,
      },
    },
  });
  await write("mcp.json", {
    $schema: "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
    mcpServers: {
      [server.name]: {
        type: "streamable-http",
        url: server.url,
        extensions: { "com.openai": { auth: server.auth } },
      },
    },
  });

  const skills = await readdir(join(staged, "skills"));
  for (const skill of skills) {
    const body = await readFile(
      join(staged, "skills", skill, "SKILL.md"),
      "utf8",
    );
    if (
      !body.startsWith(`---\nname: ${skill}\n`) ||
      !body.includes("\ndescription: ")
    )
      throw new Error(`Invalid skill: ${skill}`);
  }

  const archive = join(directory, "plugin.zip");
  const packed = spawnSync("zip", ["-q", "-r", "-X", archive, manifest.name], {
    cwd: directory,
    encoding: "utf8",
  });
  if (packed.status !== 0)
    throw new Error(packed.stderr || "ZIP creation failed");
  const inventory = spawnSync("unzip", ["-Z1", archive], { encoding: "utf8" });
  const paths = inventory.stdout.split("\n").filter(Boolean);
  // The directory refuses lifecycle hooks and app references, and a public
  // package holds nothing that runs.
  if (
    inventory.status !== 0 ||
    paths.some((path) =>
      /(^|\/)(\.\.|node_modules|hooks|bin|libexec|\.app\.json|\.env[^/]*|\.DS_Store|\.mcp\.json|\.codex-plugin|\.claude-plugin)(\/|$)/.test(
        path,
      ),
    )
  )
    throw new Error("Archive inventory validation failed");
  await mkdir(dirname(output), { recursive: true });
  await cp(archive, output);

  const cases = review?.test_cases ?? {};
  const missing = [
    !face.supportURL && "a public HTTPS customer support page (supportURL)",
    (cases.positive ?? []).length !== 5 &&
      "five positive review cases, run with the reviewers' test account",
    (cases.negative ?? []).length !== 3 &&
      "three negative review cases, run with the reviewers' test account",
    !review?.demo_recording_url && "a video walkthrough URL",
  ].filter(Boolean);
  console.log(
    `Created ${output}: ${skills.length} skills, one remote MCP server.` +
      (missing.length
        ? `\nNot ready to submit for review. Still needed in the package:\n${missing.map((item) => `- ${item}`).join("\n")}`
        : ""),
  );
} finally {
  await rm(directory, { recursive: true, force: true });
}
