// Assembles the npm packages for a release: one package per platform with
// its binary, and the main `thencee` package that depends on all of them.
//
//   node cli/npm/assemble.mjs <version> --binaries <folder> [--out <folder>]
//
// <folder> holds <rust target>/thencee, or thencee.exe for Windows. The
// version must match cli/Cargo.toml so `thencee --version` agrees with npm.
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { binaryName, packageName, platforms } from "./thencee/lib/platform.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const cli = join(here, "..");
const root = join(cli, "..");

const fail = (message) => {
  console.error(`assemble: ${message}`);
  process.exit(1);
};

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    binaries: { type: "string" },
    out: { type: "string", default: join(here, "dist") },
  },
});
const [version] = positionals;
if (positionals.length !== 1 || !values.binaries)
  fail("usage: assemble.mjs <version> --binaries <folder> [--out <folder>]");
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version))
  fail(`${version} isn't a version like 1.2.3 or 1.2.3-beta.1.`);
const manifest = readFileSync(join(cli, "Cargo.toml"), "utf8");
const crateVersion = manifest.match(/^version = "([^"]+)"/m)?.[1];
if (version !== crateVersion)
  fail(
    `cli/Cargo.toml is at ${crateVersion}. Change its version to ${version} first, so the binary reports the same version.`,
  );
const out = resolve(values.out);
if (existsSync(out) && readdirSync(out).length > 0)
  fail(`${out} isn't empty. Remove it or pass another --out folder.`);

// npm checks provenance against the repository that built the package.
const repository = process.env.GITHUB_REPOSITORY
  ? `https://github.com/${process.env.GITHUB_REPOSITORY}`
  : manifest.match(/^repository = "([^"]+)"/m)?.[1];
const common = {
  version,
  license: "GPL-3.0-only",
  repository: {
    type: "git",
    url: `git+${repository}.git`,
    directory: "cli",
  },
  // A prerelease goes out under the next tag, so `npx thencee`, which
  // installs latest, never picks one. npm refuses a prerelease without a tag.
  ...(version.includes("-") ? { publishConfig: { tag: "next" } } : {}),
};
const write = (folder, contents) =>
  writeFileSync(
    join(folder, "package.json"),
    `${JSON.stringify(contents, null, 2)}\n`,
  );

for (const platform of platforms) {
  const binary = join(
    values.binaries,
    platform.target,
    binaryName(platform.os),
  );
  if (!existsSync(binary)) fail(`missing ${binary}`);
  const folder = join(out, `cli-${platform.name}`);
  mkdirSync(join(folder, "bin"), { recursive: true });
  const target = join(folder, "bin", binaryName(platform.os));
  copyFileSync(binary, target);
  chmodSync(target, 0o755);
  copyFileSync(join(root, "LICENSE"), join(folder, "LICENSE"));
  writeFileSync(
    join(folder, "README.md"),
    `# ${packageName(platform)}\n\nThe thencee binary for ${platform.name}. Install [thencee](https://www.npmjs.com/package/thencee) instead; it uses this package on matching machines.\n`,
  );
  write(folder, {
    name: packageName(platform),
    description: `The thencee binary for ${platform.name}`,
    ...common,
    os: [platform.os],
    cpu: [platform.cpu],
    ...(platform.libc ? { libc: [platform.libc] } : {}),
    files: ["bin"],
    preferUnplugged: true,
  });
}

const main = join(out, "thencee");
const template = JSON.parse(
  readFileSync(join(here, "thencee", "package.json"), "utf8"),
);
for (const part of ["bin", "lib"])
  cpSync(join(here, "thencee", part), join(main, part), { recursive: true });
chmodSync(join(main, "bin", "thencee.mjs"), 0o755);
copyFileSync(join(root, "LICENSE"), join(main, "LICENSE"));
copyFileSync(join(cli, "README.md"), join(main, "README.md"));
write(main, {
  ...template,
  ...common,
  optionalDependencies: Object.fromEntries(
    platforms.map((platform) => [packageName(platform), version]),
  ),
});
console.log(`Assembled thencee ${version} in ${out}`);
