// Writes src/tokens.css from src/registry.ts. `--check` fails when the file is stale.
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import {
  componentTokens,
  contrastPairs,
  focusCss,
  focusStyle,
  moreContrastFocus,
  foundations,
  isThemed,
  isTint,
  measureStep,
  pairContrast,
  radiusRoles,
  scaleNames,
  scales,
  semanticTokens,
  stepMinimum,
  stepVar,
  steps,
  surfaceSteps,
  themeValues,
  themes,
  tintInk,
  type Ref,
  type Theme,
  type TokenValue,
} from "../src/registry.js";

const path = fileURLToPath(new URL("../src/tokens.css", import.meta.url));
const px = (value: number) => `${value}px`;
const rule = (selector: string, lines: string[]) =>
  `${selector} {\n${lines.map((line) => `  ${line}`).join("\n")}\n}`;
const ref = (value: Ref) => `var(${stepVar(value)})`;
/** A themed value: a step per theme, or a tint of that theme's ink. */
const themedValue = (theme: Theme, value: TokenValue) => {
  if (isThemed(value)) return ref(value[theme]);
  if (!isTint(value)) return undefined;
  const ink = tintInk[theme];
  if (value.tint[theme] === 0) return "transparent";
  return `color-mix(in srgb, ${ink === "white" ? ink : ref(ink)} ${Math.round(value.tint[theme] * 100)}%, transparent)`;
};

// Tokens live on :root. Any element can set data-theme or data-contrast to restyle its subtree,
// so every scope redeclares the tokens that point at a themed step.
const scopes = ":root, [data-theme], [data-contrast]";
const light = ':root, [data-theme="light"]';
const dark = '[data-theme="dark"]';
const systemDark = ':root:not([data-theme="light"])';
const more = '[data-contrast="more"], [data-contrast="more"] [data-theme]';
const systemMore =
  ':root:not([data-contrast="standard"]), :root:not([data-contrast="standard"]) [data-theme]:not([data-contrast])';

function fixed() {
  const {
    font,
    text,
    space,
    icon,
    iconStroke,
    layout,
    z,
    opacity,
    spin,
    monoScale,
    control,
    row,
    curveInset,
    radius,
    motion,
  } = foundations;
  return [
    ...Object.entries(font).map(([role, stack]) => `--font-${role}: ${stack};`),
    ...Object.entries(text).flatMap(
      ([name, [size, line, weight, tracking, role]]) => [
        `--text-${name}: ${weight} ${px(size)}/${px(line)} var(--font-${role});`,
        `--text-${name}-tracking: ${tracking};`,
      ],
    ),
    `--font-mono-scale: ${monoScale};`,
    ...Object.entries(space).map(
      ([name, value]) => `--space-${name}: ${px(value)};`,
    ),
    ...Object.entries(icon).map(
      ([name, value]) => `--icon-${name}: ${px(value)};`,
    ),
    ...Object.entries(layout).map(
      ([name, value]) => `--layout-${name}: ${px(value)};`,
    ),
    ...Object.entries(z).map(([name, value]) => `--z-${name}: ${value};`),
    ...Object.entries(opacity).map(
      ([name, value]) => `--opacity-${name}: ${value};`,
    ),
    `--icon-stroke: ${iconStroke};`,
    `--duration-spin: ${spin}ms;`,
    ...Object.entries(control).map(
      ([size, value]) => `--control-${size}: ${px(value)};`,
    ),
    `--row-height: ${px(row)};`,
    `--curve-inset: ${px(curveInset)};`,
    `--radius-sm: ${px(radius.sm)};`,
    `--radius-md: ${px(radius.md)};`,
    `--radius-lg: ${px(radius.lg)};`,
    `--radius-xl: ${px(radius.xl)};`,
    "--radius-full: 999px;",
    ...Object.entries(radiusRoles).map(
      ([role, { step }]) => `--radius-${role}: var(--radius-${step});`,
    ),
    // A row inset in a block by --space-half keeps its corners concentric with the block's.
    "--radius-block-inset: calc(var(--radius-block) - var(--space-half));",
    `--duration-fast: ${motion.fast}ms;`,
    `--duration-base: ${motion.base}ms;`,
    `--duration-slow: ${motion.slow}ms;`,
    `--ease-out: ${motion.easeOut};`,
    `--ease-in-out: ${motion.easeInOut};`,
  ];
}

const allTokens = Object.entries({ ...semanticTokens, ...componentTokens });

/** Color scales, elevation, scrim, and the few tokens that flip with the theme. */
const themed = (theme: Theme) => [
  `color-scheme: ${theme};`,
  ...scaleNames.flatMap((name) => [
    ...steps.map(
      (step) => `--${name}-${step}: ${scales[theme][name].steps[step - 1]};`,
    ),
    `--${name}-contrast: ${scales[theme][name].contrast};`,
  ]),
  `--scrim: ${themeValues[theme].scrim};`,
  ...Object.entries(themeValues[theme].shadow).map(
    ([name, value]) => `--shadow-${name}: ${value};`,
  ),
  ...allTokens.flatMap(([name, { ref: value }]) => {
    const css = themedValue(theme, value);
    return css ? [`--${name}: ${css};`] : [];
  }),
];
const declarations = (values: Record<string, string>) =>
  Object.entries(values).map(([name, value]) => `${name}: ${value};`);
const shared = [
  ...allTokens.flatMap(([name, { ref: value }]) =>
    isThemed(value) || isTint(value)
      ? []
      : [`--${name}: ${value === "transparent" ? value : ref(value)};`],
  ),
  ...declarations(focusCss(focusStyle)),
];
const moreContrast = [
  ...allTokens.flatMap(([name, token]) =>
    "more" in token && token.more ? [`--${name}: ${ref(token.more)};`] : [],
  ),
  ...declarations(focusCss(moreContrastFocus)),
];

const css = [
  "/* Generated by scripts/build-tokens.ts from src/registry.ts. Edit the registry, then run `bun run tokens`. */",
  "/* Tier 1, fixed: type, space, layout, layers, shape, motion. */",
  rule(":root", fixed()),
  "/* Tier 1, color: scales and the values that flip with the theme. Light unless the theme says dark. */",
  rule(light, themed("light")),
  rule(dark, themed("dark")),
  `@media (prefers-color-scheme: dark) {\n${rule(systemDark, themed("dark"))}\n}`,
  "/* Tiers 2 and 3: semantic and component tokens that point at the same step in both themes, and the focus style. */",
  rule(scopes, shared),
  "/* More contrast draws the edges that tone carries by default. data-contrast forces either mode. */",
  rule(more, moreContrast),
  `@media (prefers-contrast: more) {\n${rule(systemMore, moreContrast)}\n}`,
  "/* Motion tokens collapse when the person asks for reduced motion. */",
  `@media (prefers-reduced-motion: reduce) {\n${rule(":root", [
    "--duration-fast: 0ms;",
    "--duration-base: 0ms;",
    "--duration-slow: 0ms;",
  ])}\n}`,
].join("\n\n");

const formatted = spawnSync(
  process.execPath,
  ["fmt", "--stdin-filepath", "tokens.css"],
  { input: `${css}\n`, encoding: "utf8" },
);
if (formatted.status !== 0) throw new Error(formatted.stderr);

if (process.argv.includes("--check")) {
  if (readFileSync(path, "utf8") !== formatted.stdout) {
    console.error(
      "tokens.css is stale. Run `bun run tokens` in packages/thencee-ui.",
    );
    process.exit(1);
  }
} else {
  writeFileSync(path, formatted.stdout);
}

const failures = themes.flatMap((theme) =>
  contrastPairs.flatMap((pair) => {
    const ratio = pairContrast(theme, pair);
    const { fg, bg, on, min } = pair;
    return ratio < min
      ? [
          `${theme}: ${fg} on ${bg}${on ? ` over ${on}` : ""} ${ratio.toFixed(2)} < ${min}`,
        ]
      : [];
  }),
);
console.log(
  failures.length
    ? `${failures.length} contrast pairs below AA:\n${failures.join("\n")}`
    : "Every contrast pair meets AA.",
);

const flat = themes.flatMap((theme) =>
  surfaceSteps.flatMap(({ label, a, b, kind, exempt }) => {
    const { ratio } = measureStep(theme, a, b);
    const exempted = exempt?.theme === "both" || exempt?.theme === theme;
    return !exempted && ratio < stepMinimum[kind]
      ? [`${theme}: ${label} ${ratio.toFixed(3)} < ${stepMinimum[kind]}`]
      : [];
  }),
);
console.log(
  flat.length
    ? `${flat.length} surface steps too flat to separate without a line:\n${flat.join("\n")}`
    : "Every surface step clears its minimum.",
);
