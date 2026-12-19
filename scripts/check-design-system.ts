import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, sep } from "node:path";
import { parse } from "postcss";

type Counts = Map<string, number>;
type Check = {
  id: string;
  description: string;
  count: (root: string) => Counts;
};
type Baseline = Record<string, Record<string, number>>;

const source = "apps/mac/src";
const tokenFile = `${source}/design-system.css`;
const baselineFile = "tests/design-system.baseline.json";
const pruneCommand = "bun run check:design-system --prune";

function perFile(
  includes: (file: string) => boolean,
  violations: (text: string, file: string) => number,
) {
  return (root: string) => {
    const counts: Counts = new Map();
    for (const path of readdirSync(join(root, source), {
      recursive: true,
      encoding: "utf8",
    })) {
      const file = `${source}/${path.split(sep).join("/")}`;
      if (file.includes(".test.") || !includes(file)) continue;
      const found = violations(readFileSync(join(root, file), "utf8"), file);
      if (found) counts.set(file, found);
    }
    return counts;
  };
}

const colors =
  /#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})(?![\w-])|\b(?:rgba?|hsla?|hwb|(?:ok)?(?:lab|lch)|color)\([^()]*\)/gi;
const lengths = /(?:\d*\.)?\d+(?:(?:px|rem|em|vw|vh)\b|%)/i;
const colorProperty = /^(?:color|(?:-webkit-)?[a-z-]+-color|fill|stroke)$/;
const literalKeyword = /^[a-z]+$/i;
const colorKeywords =
  /^(?:transparent|currentcolor|inherit|none|unset|initial|revert)$/i;
const cssUrl = /\burl\(\s*(?:"[^"]*"|'[^']*'|[^)]*)\s*\)/gi;
const durations = /(?:\d*\.)?\d+(?:ms|s)\b/i;
const jsxLiterals =
  /\b(?:rounded-\[[^\]]+\]|text-\[\d[^\]]*\]|(?:border\w*Radius|fontSize|fontFamily|boxShadow|backdropFilter)\s*:\s*(?:"[^"]*"|'[^']*'|\d+(?:\.\d+)?))/g;

function declarationUsesLiteral(property: string, value: string) {
  if (
    /border(?:-[a-z]+)*-radius$/.test(property) ||
    property.endsWith("font-size")
  )
    return lengths.test(value);
  if (/^(font-family|box-shadow)$/.test(property))
    return !/^(?:var\(|inherit$|none$|unset$|initial$|revert(?:-layer)?$)/.test(
      value,
    );
  if (/^(?:-webkit-)?backdrop-filter$/.test(property)) return value !== "none";
  if (colorProperty.test(property) && literalKeyword.test(value))
    return !colorKeywords.test(value);
  if (/^(?:transition|animation)(?:-duration|-delay)?$/.test(property))
    return durations.test(value);
  return false;
}

function jsxUsesLiteral(value: string) {
  const property = value.match(/^\w+(?=\s*:)/)?.[0];
  if (!property) return lengths.test(value);
  const raw = value
    .slice(value.indexOf(":") + 1)
    .trim()
    .replace(/^["']|["']$/g, "");
  if (/^\d/.test(raw)) return Number(raw) !== 0 || lengths.test(raw);
  const cssProperty = property.replace(
    /[A-Z]/g,
    (char) => `-${char.toLowerCase()}`,
  );
  return declarationUsesLiteral(cssProperty, raw);
}

function designLiterals(text: string, file: string) {
  let found = 0;
  if (file.endsWith(".css")) {
    parse(text, { from: file }).walkDecls(({ prop, value, important }) => {
      if (
        important ||
        declarationUsesLiteral(prop, value) ||
        value.replace(cssUrl, "").match(colors)
      )
        found++;
    });
    return found;
  }
  for (const line of text.split("\n")) {
    if (line.trimStart().startsWith("import ")) continue;
    found += line.match(colors)?.length ?? 0;
    for (const [literal] of line.matchAll(jsxLiterals))
      if (jsxUsesLiteral(literal)) found++;
    found += line.match(/!important/g)?.length ?? 0;
  }
  return found;
}

const spacingProperty =
  /^(?:(?:padding|margin|inset)(?:-[a-z]+)*|(?:row-|column-)?gap|top|right|bottom|left)$/;
const tokenReference = /var\((?:[^()]|\([^()]*\))*\)/g;
const rawLength = /(?:\d*\.)?\d+(?:px|r?em)\b/gi;
const tailwindSpacing =
  /^-?(?:[pm][xytrblse]?|(?:gap|space)(?:-[xy])?|inset(?:-[xy])?|top|right|bottom|left|start|end)-(.+)$/;
const scaleFree = /^(?:0|auto|full|\d+\/\d+|\[(?:var\(.*\)|[\d.]+%)\])$/;

function spacingLiterals(text: string, file: string) {
  let found = 0;
  const root = parse(text, { from: file });
  root.walkDecls(({ prop, value }) => {
    const lengths = value.replace(tokenReference, "").match(rawLength) ?? [];
    if (
      spacingProperty.test(prop) &&
      lengths.some((length) => parseFloat(length) !== 0)
    )
      found++;
  });
  root.walkAtRules("apply", ({ params }) => {
    for (const utility of params.split(/\s+/)) {
      const value = utility
        .replace(/^.*:/, "")
        .replace(/^!/, "")
        .match(tailwindSpacing)?.[1];
      if (value !== undefined && !scaleFree.test(value)) found++;
    }
  });
  return found;
}

const moduleSpecifier = /\b(?:from|import)\s*\(?\s*["']([^"']+)["']/g;

function iconImports(text: string) {
  return [...text.matchAll(moduleSpecifier)].filter(([, specifier]) => {
    const name = specifier.match(/^(?:@[\w.-]+\/)?[\w.-]+/)?.[0] ?? "";
    return name !== "lucide-react" && /icon|fontawesome|feather/i.test(name);
  }).length;
}

const css = (file: string) => file.endsWith(".css");
const tsx = (file: string) => file.endsWith(".tsx");
const occurrences = (pattern: RegExp) => (text: string) =>
  text.match(pattern)?.length ?? 0;

const checks: Check[] = [
  {
    id: "design-literal",
    description:
      "Use a token from apps/mac/src/design-system.css instead of a literal color, radius, font size, font family, shadow, backdrop filter, duration or !important.",
    count: perFile(
      (file) => /\.(?:css|tsx)$/.test(file) && file !== tokenFile,
      designLiterals,
    ),
  },
  {
    id: "spacing-literal",
    description:
      "Take padding, margin, gap and offsets from the spacing scale with var(...), not raw px, rem or em or a Tailwind spacing utility. 0, auto and percentages are fine.",
    count: perFile((file) => css(file) && file !== tokenFile, spacingLiterals),
  },
  {
    id: "apply-usage",
    description:
      "Tailwind is being removed. Write the declarations with tokens instead of @apply.",
    count: perFile(css, (text, file) => {
      let found = 0;
      parse(text, { from: file }).walkAtRules("apply", () => {
        found++;
      });
      return found;
    }),
  },
  {
    id: "icon-set",
    description: "Import icons from lucide-react, the only icon set.",
    count: perFile((file) => /\.tsx?$/.test(file), iconImports),
  },
  {
    id: "raw-button",
    description:
      "Use Button or IconButton from components/ui instead of a raw <button>.",
    count: perFile(
      (file) => tsx(file) && !file.startsWith(`${source}/components/ui/`),
      occurrences(/<button\b/g),
    ),
  },
  {
    id: "inline-style",
    description: "Move style={{...}} into a CSS class that uses tokens.",
    count: perFile(tsx, occurrences(/\bstyle=\{\s*\{/g)),
  },
];

function total(counts: Counts) {
  const values = [...counts.values()];
  return `${values.reduce((sum, count) => sum + count, 0)} in ${values.length} files`;
}

/** A recorded check only goes down. A check with no record yet is recorded as found. */
function lower(baseline: Baseline, found: Map<Check, Counts>) {
  const lowered: Baseline = {};
  for (const [check, counts] of found) {
    const allowed = baseline[check.id];
    lowered[check.id] = {};
    for (const file of [...counts.keys()].sort()) {
      const count = Math.min(
        counts.get(file) ?? 0,
        allowed ? (allowed[file] ?? 0) : Infinity,
      );
      if (count) lowered[check.id][file] = count;
    }
  }
  return lowered;
}

if (import.meta.main) {
  const prune = process.argv.includes("--prune");
  const found = new Map(checks.map((check) => [check, check.count(".")]));
  let baseline = JSON.parse(readFileSync(baselineFile, "utf8")) as Baseline;
  if (prune) {
    baseline = lower(baseline, found);
    writeFileSync(baselineFile, JSON.stringify(baseline, null, 2) + "\n");
  }

  const added: string[] = [];
  const stale: string[] = [];
  const advice = new Set<string>();
  for (const [check, counts] of found) {
    const allowed = baseline[check.id] ?? {};
    for (const file of [
      ...new Set([...Object.keys(allowed), ...counts.keys()]),
    ].sort()) {
      const limit = allowed[file] ?? 0;
      const count = counts.get(file) ?? 0;
      const line = `  ${check.id} ${file}: ${limit} allowed, ${count} found`;
      if (count > limit) {
        added.push(line);
        advice.add(`${check.id}: ${check.description}`);
      } else if (count < limit) stale.push(line);
    }
  }
  if (added.length)
    console.error(
      [
        "The design system check found more violations than its baseline allows:",
        ...added,
        ...advice,
        "",
      ].join("\n"),
    );
  if (stale.length)
    console.error(
      [
        `The design system baseline records violations that are gone. Lower it with \`${pruneCommand}\`:`,
        ...stale,
        "",
      ].join("\n"),
    );
  if (added.length || stale.length) process.exit(1);
  console.log(
    `Design system check passed. Baseline: ${[...found]
      .map(([check, counts]) => `${check.id} ${total(counts)}`)
      .join(", ")}.`,
  );
}
