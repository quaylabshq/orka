// The one source for Thencee tokens. scripts/build-tokens.ts turns it into tokens.css,
// and the gallery and later checks read it directly.
import { contrast, hexToOklch, oklch, type Hex } from "./color.js";

export type Theme = "light" | "dark";
export const themes: readonly Theme[] = ["light", "dark"];

export const steps = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] as const;
export type Step = (typeof steps)[number];
type Twelve<T> = readonly [T, T, T, T, T, T, T, T, T, T, T, T];

/** Each step of every scale has one job, as in Radix Colors. */
export const stepRoles: readonly { steps: readonly Step[]; role: string }[] = [
  { steps: [1, 2], role: "App and subtle backgrounds" },
  { steps: [3, 4, 5], role: "Component fills at rest, hover, pressed" },
  { steps: [6, 7, 8], role: "Borders: subtle, default, strong" },
  { steps: [9, 10], role: "Solid fill and its hover" },
  { steps: [11, 12], role: "Low and high contrast text" },
];

export const scaleNames = [
  "gray",
  "verdigris",
  "copper",
  "green",
  "amber",
  "red",
  "blue",
] as const;
export type ScaleName = (typeof scaleNames)[number];

/** Twelve steps, plus the label color that reads on step 9. */
export type Scale = { steps: Twelve<Hex>; contrast: Hex };
export type RawScales = Record<ScaleName, Scale>;

/** Shapes whose radius a direction chooses. Containers use the scale directly. */
export const radiusRoles = {
  control: "Buttons, icon buttons, fields, search and select triggers",
  item: "List and sidebar item highlights",
  badge: "Badges",
  segmented: "Segmented control track and thumb",
} as const;
export type RadiusRole = keyof typeof radiusRoles;
/** A step of the radius scale. `full` is a pill. */
export type RadiusStep = "sm" | "md" | "lg" | "xl" | "full";

export type Dials = {
  density: {
    name: string;
    controlSm: number;
    controlMd: number;
    controlLg: number;
    row: number;
    /** Extra inline padding inside rounded controls and items, so content clears the curve. */
    inset: number;
  };
  /** Small shapes to large: sm for badges and tooltips, md for banners, lg for menus and toasts, xl for dialogs. */
  radius: {
    name: string;
    sm: number;
    md: number;
    lg: number;
    xl: number;
    roles: Record<RadiusRole, RadiusStep>;
  };
  /**
   * Gray steps 6 to 8 are the borders: subtle, default, strong. Each multiplier scales
   * that step's lightness distance from the app background. 1 keeps the gray curve.
   */
  borders: {
    name: string;
    contrast: readonly [subtle: number, standard: number, strong: number];
  };
  /** Keyboard focus ring. Offset is the gap outside a control; rows draw it inside. */
  focus: { name: string; width: number; offset: number; ring: TokenValue };
  motion: {
    name: string;
    fast: number;
    base: number;
    slow: number;
    easeOut: string;
    easeInOut: string;
  };
};

export const radiusValue = (radius: Dials["radius"], step: RadiusStep) =>
  step === "full" ? "full" : `${radius[step]}px`;

export type DirectionId = "a" | "b" | "c" | "d" | "e";
export type Direction = {
  id: DirectionId;
  name: string;
  rationale: string;
  dials: Dials;
  tokens: Record<Theme, RawScales>;
};

// Tier 1, fixed: identical in every direction and theme.

export const foundations = {
  /** Font roles. src/fonts.css loads all three faces from the package's dependencies. */
  font: {
    display:
      '"Inter Display", "Inter Variable", "Inter", -apple-system, BlinkMacSystemFont, system-ui, sans-serif',
    body: '"Inter Variable", "Inter", -apple-system, BlinkMacSystemFont, system-ui, sans-serif',
    mono: '"Geist Mono Variable", "Geist Mono", ui-monospace, "SF Mono", SFMono-Regular, Menlo, monospace',
  },
  /**
   * Size, line height, weight, tracking, font role. Body is 13px, the macOS default.
   * Inter Display is already set tight, so the display role needs little tracking.
   */
  text: {
    display: [26, 32, 600, "-0.01em", "display"],
    heading: [20, 26, 600, "-0.006em", "display"],
    title: [15, 20, 600, "0em", "display"],
    body: [13, 20, 400, "-0.003em", "body"],
    label: [13, 18, 500, "-0.003em", "body"],
    small: [12, 16, 400, "0em", "body"],
    caption: [11, 14, 500, "0.01em", "body"],
    code: [12, 18, 400, "0em", "mono"],
  },
  /**
   * Inline mono size as a share of the text around it. Geist Mono's x-height is 3% under
   * Inter's and its letters are wider, so at 96% a command reads the same size as the prose.
   */
  monoScale: 0.96,
  /** 4px base. --space-half covers icon and label gaps. */
  space: {
    half: 2,
    1: 4,
    2: 8,
    3: 12,
    4: 16,
    5: 20,
    6: 24,
    8: 32,
    10: 40,
    12: 48,
    16: 64,
  },
  icon: { sm: 14, md: 16, lg: 20 },
  /** Fixed regions, so content never pushes the frame around. */
  layout: {
    "sidebar-width": 232,
    "toolbar-height": 52,
    "list-width": 340,
    "banner-slot": 40,
    "field-message": 16,
    "dialog-width": 440,
    "toast-width": 360,
  },
  z: {
    base: 0,
    sticky: 10,
    dropdown: 100,
    scrim: 200,
    dialog: 210,
    toast: 300,
    tooltip: 400,
  },
  /** Solid fills with no hover step (the primary button) fade instead. */
  opacity: { disabled: 0.45, hover: 0.88, pressed: 0.76 },
  iconStroke: 1.75,
  spin: 900,
} as const;
export type FontRole = keyof typeof foundations.font;

/** Elevation and scrim depend on the theme, never on the direction. */
export const themeValues: Record<
  Theme,
  { scrim: string; shadow: { sm: string; md: string; lg: string } }
> = {
  light: {
    scrim: "rgb(0 0 0 / 0.24)",
    shadow: {
      sm: "0 1px 2px rgb(0 0 0 / 0.06)",
      md: "0 4px 14px rgb(0 0 0 / 0.1), 0 1px 3px rgb(0 0 0 / 0.06)",
      lg: "0 18px 48px rgb(0 0 0 / 0.16), 0 2px 8px rgb(0 0 0 / 0.06)",
    },
  },
  dark: {
    scrim: "rgb(0 0 0 / 0.56)",
    shadow: {
      sm: "0 1px 2px rgb(0 0 0 / 0.4)",
      md: "0 8px 24px rgb(0 0 0 / 0.5), 0 1px 3px rgb(0 0 0 / 0.4)",
      lg: "0 24px 64px rgb(0 0 0 / 0.6), 0 2px 8px rgb(0 0 0 / 0.4)",
    },
  },
};

// Tiers 2 and 3: references to raw steps, identical in every direction.

export type Ref = readonly [ScaleName, Step | "contrast"];
/** A few surfaces flip with the theme, as macOS lifts overlays in dark mode. */
export type TokenValue = Ref | { readonly light: Ref; readonly dark: Ref };
type Token = { readonly ref: TokenValue; readonly use: string };

export const semanticTokens = {
  "bg-app": { ref: ["gray", 1], use: "Window content" },
  "bg-subtle": { ref: ["gray", 2], use: "Sidebar, table header" },
  "bg-panel": {
    ref: { light: ["gray", 1], dark: ["gray", 2] },
    use: "Menus, popovers, dialogs, toasts",
  },
  "bg-field": { ref: ["gray", 1], use: "Text fields" },
  "bg-control": { ref: ["gray", 3], use: "Filled control at rest" },
  "bg-control-hover": { ref: ["gray", 4], use: "Filled control on hover" },
  "bg-control-pressed": { ref: ["gray", 5], use: "Filled control pressed" },
  "bg-hover": { ref: ["gray", 3], use: "Row, menu item, ghost on hover" },
  "bg-pressed": { ref: ["gray", 4], use: "Row, menu item, ghost pressed" },
  "bg-current": { ref: ["gray", 4], use: "Current sidebar item" },
  "bg-selected": { ref: ["verdigris", 4], use: "Selected rows" },
  "bg-selected-hover": { ref: ["verdigris", 5], use: "Selected row on hover" },
  "bg-accent": { ref: ["verdigris", 9], use: "Switch on, progress, sync" },
  "bg-accent-hover": { ref: ["verdigris", 10], use: "Accent fill on hover" },
  "bg-accent-subtle": { ref: ["verdigris", 3], use: "Accent badge" },
  "bg-inverse": { ref: ["gray", 12], use: "Primary button" },
  "bg-unread": { ref: ["copper", 9], use: "Unread dot and count" },
  "bg-success-subtle": { ref: ["green", 3], use: "Success banner" },
  "bg-success": { ref: ["green", 9], use: "Success dot" },
  "bg-warning-subtle": { ref: ["amber", 3], use: "Warning banner" },
  "bg-warning": { ref: ["amber", 9], use: "Warning dot" },
  "bg-danger-subtle": { ref: ["red", 3], use: "Danger banner" },
  "bg-danger": { ref: ["red", 9], use: "Danger button" },
  "bg-danger-hover": { ref: ["red", 10], use: "Danger button on hover" },
  "bg-info-subtle": { ref: ["blue", 3], use: "Info banner" },
  "bg-info": { ref: ["blue", 9], use: "Info dot" },

  "fg-default": { ref: ["gray", 12], use: "Primary text" },
  "fg-muted": { ref: ["gray", 11], use: "Secondary text, placeholders" },
  "fg-inverse": { ref: ["gray", 1], use: "Text on the primary button" },
  "fg-accent": { ref: ["verdigris", 11], use: "Links, accent text" },
  "fg-on-accent": { ref: ["verdigris", "contrast"], use: "Text on accent" },
  "fg-on-unread": { ref: ["copper", "contrast"], use: "Unread count" },
  "fg-success": { ref: ["green", 11], use: "Success text" },
  "fg-on-success": { ref: ["green", "contrast"], use: "Text on success" },
  "fg-warning": { ref: ["amber", 11], use: "Warning text" },
  "fg-on-warning": { ref: ["amber", "contrast"], use: "Text on warning" },
  "fg-danger": { ref: ["red", 11], use: "Errors" },
  "fg-on-danger": { ref: ["red", "contrast"], use: "Danger button label" },
  "fg-info": { ref: ["blue", 11], use: "Info text" },
  "fg-on-info": { ref: ["blue", "contrast"], use: "Text on info" },

  "border-subtle": { ref: ["gray", 6], use: "Dividers, list hairlines" },
  "border-default": { ref: ["gray", 7], use: "Control and panel edges" },
  "border-strong": { ref: ["gray", 8], use: "Control edge on hover" },
  "border-success": { ref: ["green", 7], use: "Success banner edge" },
  "border-warning": { ref: ["amber", 7], use: "Warning banner edge" },
  "border-danger": { ref: ["red", 8], use: "Error field and banner edge" },
  "border-info": { ref: ["blue", 7], use: "Info banner edge" },
} as const satisfies Record<string, Token>;

export const componentTokens = {
  "switch-thumb": {
    ref: { light: ["gray", 1], dark: ["gray", 12] },
    use: "Switch knob stays light in both themes, as on macOS",
  },
  "segmented-thumb": {
    ref: { light: ["gray", 1], dark: ["gray", 5] },
    use: "Selected segment sits above its track",
  },
} as const satisfies Record<string, Token>;

export type SemanticName = keyof typeof semanticTokens;
/** --border-focus is the one color a direction picks, through its focus dial. */
export type TokenName =
  SemanticName | keyof typeof componentTokens | "border-focus";

export const isThemed = (
  value: TokenValue,
): value is { readonly light: Ref; readonly dark: Ref } =>
  !Array.isArray(value);

export function resolve(direction: Direction, theme: Theme, ref: Ref): Hex {
  const scale = direction.tokens[theme][ref[0]];
  return ref[1] === "contrast" ? scale.contrast : scale.steps[ref[1] - 1];
}

export function resolveToken(
  direction: Direction,
  theme: Theme,
  name: TokenName,
): Hex {
  const ref =
    name === "border-focus"
      ? direction.dials.focus.ring
      : { ...semanticTokens, ...componentTokens }[name].ref;
  return resolve(direction, theme, isThemed(ref) ? ref[theme] : ref);
}

/**
 * Pairs the gallery reports against WCAG AA. Text needs 4.5:1, focus rings 3:1 against
 * every surface they are drawn on: outside controls, and inside rows and sidebar items.
 */
export const contrastPairs: readonly {
  fg: TokenName;
  bg: SemanticName;
  min: 4.5 | 3;
}[] = [
  { fg: "fg-default", bg: "bg-app", min: 4.5 },
  { fg: "fg-default", bg: "bg-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-panel", min: 4.5 },
  { fg: "fg-default", bg: "bg-control-pressed", min: 4.5 },
  { fg: "fg-default", bg: "bg-current", min: 4.5 },
  { fg: "fg-default", bg: "bg-selected", min: 4.5 },
  { fg: "fg-muted", bg: "bg-app", min: 4.5 },
  { fg: "fg-muted", bg: "bg-subtle", min: 4.5 },
  { fg: "fg-muted", bg: "bg-panel", min: 4.5 },
  { fg: "fg-muted", bg: "bg-hover", min: 4.5 },
  { fg: "fg-muted", bg: "bg-current", min: 4.5 },
  { fg: "fg-muted", bg: "bg-selected", min: 4.5 },
  { fg: "fg-accent", bg: "bg-app", min: 4.5 },
  { fg: "fg-accent", bg: "bg-accent-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-info-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-warning-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-danger-subtle", min: 4.5 },
  { fg: "fg-success", bg: "bg-success-subtle", min: 4.5 },
  { fg: "fg-warning", bg: "bg-warning-subtle", min: 4.5 },
  { fg: "fg-danger", bg: "bg-danger-subtle", min: 4.5 },
  { fg: "fg-info", bg: "bg-info-subtle", min: 4.5 },
  { fg: "fg-danger", bg: "bg-app", min: 4.5 },
  { fg: "fg-inverse", bg: "bg-inverse", min: 4.5 },
  { fg: "fg-on-accent", bg: "bg-accent", min: 4.5 },
  { fg: "fg-on-unread", bg: "bg-unread", min: 4.5 },
  { fg: "fg-on-success", bg: "bg-success", min: 4.5 },
  { fg: "fg-on-warning", bg: "bg-warning", min: 4.5 },
  { fg: "fg-on-danger", bg: "bg-danger", min: 4.5 },
  { fg: "fg-on-danger", bg: "bg-danger-hover", min: 4.5 },
  { fg: "fg-on-info", bg: "bg-info", min: 4.5 },
  { fg: "border-focus", bg: "bg-app", min: 3 },
  { fg: "border-focus", bg: "bg-subtle", min: 3 },
  { fg: "border-focus", bg: "bg-panel", min: 3 },
  { fg: "border-focus", bg: "bg-hover", min: 3 },
  { fg: "border-focus", bg: "bg-current", min: 3 },
  { fg: "border-focus", bg: "bg-selected", min: 3 },
  { fg: "border-focus", bg: "bg-selected-hover", min: 3 },
];

// Tier 1, per direction: scales generated in OKLCH from a few numbers each.

/** Gray lightness per step and theme, its tint, and how strongly accents tint steps 1 to 8. */
type GrayRecipe = { hue: number; chroma: number; tint: number } & Record<
  Theme,
  Twelve<number>
>;
type SolidRecipe = { hue: number; chroma: number } & Record<
  Theme,
  number | Hex
>;

const white: Hex = "#ffffff";

/** Step 9 and its label. Nudges a solid out of the band where neither label passes. */
function solid(hue: number, chroma: number, anchor: number | Hex) {
  const ink = oklch(0.2, Math.min(chroma, 0.03), hue);
  const pick = (hex: Hex) =>
    contrast(white, hex) >= 4.5
      ? white
      : contrast(ink, hex) >= 4.5
        ? ink
        : undefined;
  if (typeof anchor === "string")
    return { hex: anchor, label: pick(anchor) ?? ink };
  for (let l = anchor; l > 0.3; l -= 0.005) {
    const hex = oklch(l, chroma, hue);
    const label = pick(hex);
    if (label) return { hex, label, l };
  }
  throw new Error(`No readable label for hue ${hue}`);
}

const tint = {
  light: {
    l: [0, -0.004, -0.01, -0.016, -0.022, -0.03, -0.042, -0.06],
    c: [0.04, 0.09, 0.18, 0.27, 0.36, 0.46, 0.58, 0.78],
  },
  dark: {
    l: [0.006, 0.012, 0.022, 0.03, 0.038, 0.048, 0.062, 0.085],
    c: [0.12, 0.17, 0.3, 0.4, 0.47, 0.54, 0.64, 0.8],
  },
} as const;

function grayScale(recipe: GrayRecipe, theme: Theme): Scale {
  const scale = recipe[theme].map((l) =>
    oklch(l, recipe.chroma, recipe.hue),
  ) as unknown as Twelve<Hex>;
  return { steps: scale, contrast: solid(recipe.hue, 0, scale[8]).label };
}

/** Steps 1 to 8 and 11 to 12 follow the direction's gray rhythm; step 9 is fixed. */
function accentScale(
  recipe: SolidRecipe,
  gray: GrayRecipe,
  theme: Theme,
): Scale {
  const { hue, chroma } = recipe;
  const curve = gray[theme];
  const { l, c } = tint[theme];
  const nine = solid(hue, chroma, recipe[theme]);
  const nineL = hexToOklch(nine.hex).l;
  const scale = [
    ...l.map((offset, index) =>
      oklch(curve[index] + offset, chroma * c[index] * gray.tint, hue),
    ),
    nine.hex,
    // Hover moves away from the label color, so the label stays readable.
    oklch(nineL + (nine.label === white ? -0.035 : 0.035), chroma, hue),
    oklch(curve[10] + (theme === "light" ? -0.035 : 0.025), chroma * 0.9, hue),
    oklch(curve[11] + (theme === "light" ? 0.07 : -0.01), chroma * 0.45, hue),
  ] as unknown as Twelve<Hex>;
  return { steps: scale, contrast: nine.label };
}

const verdigris = hexToOklch("#5dafa4");
const copper = hexToOklch("#c4865a");
const solids: Record<Exclude<ScaleName, "gray">, SolidRecipe> = {
  verdigris: {
    hue: verdigris.h,
    chroma: verdigris.c,
    light: 0.615,
    dark: "#5dafa4",
  },
  copper: {
    hue: copper.h,
    chroma: copper.c,
    light: "#c4865a",
    dark: "#c4865a",
  },
  green: { hue: 150, chroma: 0.14, light: 0.6, dark: 0.6 },
  amber: { hue: 78, chroma: 0.16, light: 0.8, dark: 0.8 },
  red: { hue: 26, chroma: 0.19, light: 0.57, dark: 0.57 },
  blue: { hue: 255, chroma: 0.16, light: 0.57, dark: 0.57 },
};

function rawScales(
  base: GrayRecipe,
  { contrast }: Dials["borders"],
): Record<Theme, RawScales> {
  const borders = (curve: Twelve<number>) =>
    curve.map((l, index) =>
      index >= 5 && index <= 7
        ? curve[0] + (l - curve[0]) * contrast[index - 5]
        : l,
    ) as unknown as Twelve<number>;
  const gray = {
    ...base,
    light: borders(base.light),
    dark: borders(base.dark),
  };
  const build = (theme: Theme): RawScales => ({
    gray: grayScale(gray, theme),
    verdigris: accentScale(solids.verdigris, gray, theme),
    copper: accentScale(solids.copper, gray, theme),
    green: accentScale(solids.green, gray, theme),
    amber: accentScale(solids.amber, gray, theme),
    red: accentScale(solids.red, gray, theme),
    blue: accentScale(solids.blue, gray, theme),
  });
  return { light: build("light"), dark: build("dark") };
}

const direction = ({
  gray,
  ...rest
}: Omit<Direction, "tokens"> & { gray: GrayRecipe }): Direction => ({
  ...rest,
  tokens: rawScales(gray, rest.dials.borders),
});

const asTuned = [1, 1, 1] as const;
const boldFocus: Dials["focus"] = {
  name: "Bold",
  width: 2,
  offset: 2,
  ring: ["verdigris", 9],
};
/** Thinner and closer, darker in light and dimmer in dark, so it stays 3:1 on selected rows. */
const quietFocus: Dials["focus"] = {
  name: "Quiet",
  width: 1.5,
  offset: 1,
  ring: { light: ["verdigris", 11], dark: ["verdigris", 8] },
};
/** Crisp drops border contrast here; tone between surfaces does more of the separating. */
const softHairline: Dials["borders"] = {
  name: "Soft hairline",
  contrast: [0.6, 0.8, 0.9],
};

const crispGray: GrayRecipe = {
  hue: verdigris.h,
  chroma: 0.01,
  tint: 1.3,
  light: [
    1, 0.975, 0.955, 0.935, 0.915, 0.83, 0.77, 0.68, 0.64, 0.61, 0.5, 0.22,
  ],
  dark: [
    0.145, 0.18, 0.225, 0.258, 0.29, 0.4, 0.46, 0.54, 0.56, 0.6, 0.79, 0.96,
  ],
};
const crispMotion: Dials["motion"] = {
  name: "Snappy",
  fast: 90,
  base: 150,
  slow: 240,
  easeOut: "cubic-bezier(0.165, 0.84, 0.44, 1)",
  easeInOut: "cubic-bezier(0.4, 0, 0.2, 1)",
};
const crispDensity: Dials["density"] = {
  name: "Mac-native",
  controlSm: 24,
  controlMd: 28,
  controlLg: 32,
  row: 28,
  inset: 0,
};
const scaleRoles: Dials["radius"]["roles"] = {
  control: "md",
  item: "md",
  badge: "sm",
  segmented: "md",
};

export const directions: readonly Direction[] = [
  direction({
    id: "a",
    name: "Quiet",
    rationale:
      "Pure neutral greys, soft borders and softened ink let content carry the screen. Regions separate by tone more than by lines, and compact controls with a medium radius keep it calm.",
    dials: {
      density: {
        name: "Compact",
        controlSm: 28,
        controlMd: 32,
        controlLg: 36,
        row: 32,
        inset: 0,
      },
      radius: {
        name: "Medium",
        sm: 4,
        md: 6,
        lg: 10,
        xl: 14,
        roles: scaleRoles,
      },
      borders: { name: "Soft, low contrast", contrast: asTuned },
      focus: boldFocus,
      motion: {
        name: "Calm",
        fast: 120,
        base: 200,
        slow: 320,
        easeOut: "cubic-bezier(0.25, 1, 0.5, 1)",
        easeInOut: "cubic-bezier(0.65, 0, 0.35, 1)",
      },
    },
    gray: {
      hue: 0,
      chroma: 0,
      tint: 0.75,
      light: [
        0.995, 0.978, 0.958, 0.942, 0.926, 0.915, 0.895, 0.85, 0.67, 0.64, 0.5,
        0.29,
      ],
      dark: [
        0.225, 0.25, 0.28, 0.305, 0.33, 0.345, 0.375, 0.44, 0.56, 0.6, 0.77,
        0.93,
      ],
    },
  }),
  direction({
    id: "b",
    name: "Ink",
    rationale:
      "Warm paper greys and near-black ink read like a well-set document, and copper sits naturally beside them. Comfortable spacing and a larger radius suit long reading of memories and sessions.",
    dials: {
      density: {
        name: "Comfortable",
        controlSm: 32,
        controlMd: 36,
        controlLg: 44,
        row: 40,
        inset: 0,
      },
      radius: {
        name: "Large",
        sm: 6,
        md: 10,
        lg: 14,
        xl: 20,
        roles: scaleRoles,
      },
      borders: { name: "Standard", contrast: asTuned },
      focus: boldFocus,
      motion: {
        name: "Soft",
        fast: 160,
        base: 260,
        slow: 400,
        easeOut: "cubic-bezier(0.32, 0.72, 0, 1)",
        easeInOut: "cubic-bezier(0.45, 0, 0.2, 1)",
      },
    },
    gray: {
      hue: 75,
      chroma: 0.012,
      tint: 1,
      light: [
        0.985, 0.958, 0.938, 0.918, 0.898, 0.875, 0.84, 0.78, 0.63, 0.6, 0.45,
        0.18,
      ],
      dark: [
        0.175, 0.2, 0.24, 0.272, 0.302, 0.34, 0.392, 0.475, 0.56, 0.6, 0.81,
        0.97,
      ],
    },
  }),
  direction({
    id: "c",
    name: "Crisp",
    rationale:
      "White content, cool greys tinted toward verdigris and sharp hairline borders give a precise, tool-like frame. Mac-native control sizes and a tight radius fit the most content in a window.",
    dials: {
      density: crispDensity,
      radius: { name: "Tight", sm: 3, md: 4, lg: 6, xl: 10, roles: scaleRoles },
      borders: { name: "Hairline, high contrast", contrast: asTuned },
      focus: boldFocus,
      motion: crispMotion,
    },
    gray: crispGray,
  }),
  direction({
    id: "d",
    name: "Crisp Rounded",
    rationale:
      "Crisp's cool verdigris greys and snappy motion with generous corners. Controls round to 10px, menus, cards and dialogs round further, and badges and segmented controls are fully round. Softer hairlines and a quiet focus ring let tone do the separating.",
    dials: {
      density: { ...crispDensity, inset: 2 },
      radius: {
        name: "Rounded",
        sm: 6,
        md: 10,
        lg: 16,
        xl: 22,
        roles: { control: "md", item: "md", badge: "full", segmented: "full" },
      },
      borders: softHairline,
      focus: quietFocus,
      motion: crispMotion,
    },
    gray: crispGray,
  }),
  direction({
    id: "e",
    name: "Crisp Pill",
    rationale:
      "Crisp's colors and motion with every control fully round. Buttons, fields, segmented controls, badges and list highlights are pills, and containers take large radii. Controls grow a step so labels clear the round ends.",
    dials: {
      density: {
        name: "Mac-native, one step taller",
        controlSm: 28,
        controlMd: 32,
        controlLg: 36,
        row: 32,
        inset: 4,
      },
      radius: {
        name: "Pill",
        sm: 8,
        md: 12,
        lg: 18,
        xl: 24,
        roles: {
          control: "full",
          item: "full",
          badge: "full",
          segmented: "full",
        },
      },
      borders: softHairline,
      focus: quietFocus,
      motion: crispMotion,
    },
    gray: crispGray,
  }),
];

/** Copper's one job. Shown in the gallery so nobody spends it elsewhere. */
export const copperJob =
  "Copper marks unread items from teammates: the dot and count on a shared memory, skill or inbox message you have not opened. It never marks status, actions or decoration.";
