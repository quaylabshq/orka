// The one source for Thencee tokens. scripts/build-tokens.ts turns it into tokens.css,
// and the gallery and later checks read it directly.
import { composite, contrast, hexToOklch, oklch, type Hex } from "./color.js";

export type Theme = "light" | "dark";
export const themes: readonly Theme[] = ["light", "dark"];

export const steps = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] as const;
export type Step = (typeof steps)[number];
type Twelve<T> = readonly [T, T, T, T, T, T, T, T, T, T, T, T];

/** Each step of every scale has one job, as in Radix Colors. */
export const stepRoles: readonly { steps: readonly Step[]; role: string }[] = [
  {
    steps: [1, 2],
    role: "Backgrounds: the content sheet, the app frame, panels, cards and wells",
  },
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

/** A step of the radius scale. `full` is a pill. */
export type RadiusStep = "sm" | "md" | "lg" | "xl" | "full";
export type RadiusRole = "control" | "block";
/**
 * The shape rule. A shape takes its role from what it is: one line at control height is a
 * pill, anything taller or holding a block of content is rounded. Containers such as
 * menus, toasts and dialogs use the scale directly.
 */
export const radiusRoles: Record<
  RadiusRole,
  { step: RadiusStep; use: string }
> = {
  control: {
    step: "full",
    use: "One line at control height: buttons, fields, search, select triggers, segmented controls, badges, and one-line sidebar items, menu items and list rows",
  },
  block: {
    step: "md",
    use: "Taller than one line or holding content: two-line list rows, cards, textareas, code blocks, banners",
  },
};

// Tier 1, fixed: identical in both themes.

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
    /** Measure of a reading column: about 80 characters of body text. */
    "reading-width": 520,
    "banner-slot": 40,
    "field-message": 16,
    /** Dialog widths by type: sm for confirm and notice, the default for form and share, lg for review. */
    "dialog-width-sm": 380,
    "dialog-width": 440,
    "dialog-width-lg": 640,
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
  /** Mac-native heights one step taller, so labels clear the round ends of a pill. */
  control: { sm: 28, md: 32, lg: 36 },
  row: 32,
  /** Extra inline padding inside rounded controls and items, so content clears the curve. */
  curveInset: 4,
  /**
   * Small shapes to large: sm for tooltips and inline marks, md for blocks, lg for menus
   * and toasts, xl for dialogs. lg is half of --control-sm plus a menu's 4px padding, so
   * pill menu items sit concentric inside it.
   */
  radius: {
    sm: 6,
    md: 12,
    lg: 18,
    xl: 24,
  },
  motion: {
    fast: 90,
    base: 150,
    slow: 240,
    easeOut: "cubic-bezier(0.165, 0.84, 0.44, 1)",
    easeInOut: "cubic-bezier(0.4, 0, 0.2, 1)",
  },
} as const;
export type FontRole = keyof typeof foundations.font;

export const radiusValue = (step: RadiusStep) =>
  step === "full" ? "full" : `${foundations.radius[step]}px`;

/**
 * Elevation and scrim depend on the theme. Overlays separate by elevation, never by an
 * outline. The first layer of md and lg is a tight contact shadow: in light it is the
 * overlay's edge, since white cannot step above a white page; in dark the overlay's lighter
 * tone is the edge, and the contact shadow keeps a rim where one overlay opens over another.
 */
export const themeValues: Record<
  Theme,
  { scrim: string; shadow: { sm: string; md: string; lg: string } }
> = {
  light: {
    scrim: "rgb(0 0 0 / 0.24)",
    shadow: {
      sm: "0 1px 2px rgb(0 0 0 / 0.08)",
      md: "0 0 1px rgb(0 0 0 / 0.2), 0 2px 4px rgb(0 0 0 / 0.04), 0 8px 24px rgb(0 0 0 / 0.1)",
      lg: "0 0 1px rgb(0 0 0 / 0.2), 0 4px 12px rgb(0 0 0 / 0.06), 0 24px 56px rgb(0 0 0 / 0.16)",
    },
  },
  dark: {
    scrim: "rgb(0 0 0 / 0.56)",
    shadow: {
      sm: "0 1px 2px rgb(0 0 0 / 0.4)",
      md: "0 0 1px rgb(0 0 0 / 0.8), 0 2px 4px rgb(0 0 0 / 0.3), 0 8px 24px rgb(0 0 0 / 0.5)",
      lg: "0 0 1px rgb(0 0 0 / 0.8), 0 4px 12px rgb(0 0 0 / 0.4), 0 24px 64px rgb(0 0 0 / 0.6)",
    },
  },
};

// Tiers 2 and 3: references to raw steps.

/** A step of a scale. */
export type Ref = readonly [ScaleName, Step | "contrast"];
/**
 * A flat tint over whatever surface is beneath, as an opacity per theme. The ink is the gray
 * text color in light and white in dark, so a tint lightens in dark and darkens in light.
 */
export type Tint = { readonly tint: Record<Theme, number> };
/** A few surfaces flip with the theme, as macOS lifts overlays in dark mode. */
export type TokenValue =
  Ref | "transparent" | Tint | { readonly light: Ref; readonly dark: Ref };
/** `more` replaces the value when the person asks for more contrast. */
type Token = {
  readonly ref: TokenValue;
  readonly use: string;
  readonly more?: Ref;
};

export const semanticTokens = {
  "bg-app": {
    ref: { light: ["gray", 2], dark: ["gray", 1] },
    use: "App background: the window frame behind the sidebar and the content sheet. The darker tone in both themes: a soft gray in light, the darkest tone in dark",
  },
  "bg-content": {
    ref: { light: ["gray", 1], dark: ["gray", 2] },
    use: "The content sheet, where lists, detail and editors sit. The lighter tone in both themes, resting on the frame: white in light, one step above the frame in dark",
  },
  "bg-subtle": {
    ref: { light: ["gray", 2], dark: ["gray", 1] },
    use: "Panels: the sidebar. One with the frame in both themes",
  },
  "bg-card": {
    ref: { light: ["gray", 1], dark: ["gray", 2] },
    use: "Cards, tables and grouped blocks on the content sheet. Open in both themes: the sheet shows through inside --border-card",
  },
  "bg-panel": {
    ref: { light: ["gray", 1], dark: ["gray", 6] },
    use: "Tooltips: the lightest surface in dark. Everything else that floats, dialogs, menus, popovers and toasts, is one family: --bg-content, --border-overlay and --shadow-lg",
  },
  "bg-current": {
    ref: { light: ["gray", 1], dark: ["gray", 3] },
    use: "The current item in a navigation column on the sidebar tone: the sidebar and the Settings sections. It reads lighter than the column in both themes: white in light, one step above the content sheet in dark",
  },
  "bg-tint": {
    ref: { tint: { light: 0.06, dark: 0.06 } },
    use: "The one fill, over any surface: hover on rows, menu items and ghost buttons; wells such as fields and code; filled controls at rest such as secondary buttons, segmented tracks and badges",
  },
  "bg-tint-strong": {
    ref: { tint: { light: 0.09, dark: 0.08 } },
    use: "Pressed, and hover on anything that already rests on the tint",
  },
  "bg-selected": { ref: ["verdigris", 4], use: "Selected rows" },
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

  "border-subtle": {
    ref: { tint: { light: 0.06, dark: 0.06 } },
    use: "A line at standard contrast, a tint like the fills: a table header rule, and a divider inside a card, panel or menu. Fields, dialogs and menus have no outline; tone separates them",
    more: ["gray", 8],
  },
  "border-default": {
    ref: ["gray", 7],
    use: "A stronger line, when one is allowed",
  },
  "border-strong": {
    ref: ["gray", 8],
    use: "The strongest line, when one is allowed",
  },
  "border-edge": {
    ref: "transparent",
    use: "The edge of a control, banner, overlay or panel. None by default, since tone separates them; drawn when the person asks for more contrast, at 3:1 or more on the frame and the sheet",
    more: ["gray", 10],
  },
  "border-overlay": {
    ref: { tint: { light: 0.08, dark: 0.08 } },
    use: "The edge of a dialog. A dialog takes the content sheet's tone, --bg-content, so this line and --shadow-lg, not a lighter fill, separate it from the dimmed page. Stronger under more contrast",
    more: ["gray", 10],
  },
  "border-card": {
    ref: { tint: { light: 0.06, dark: 0.06 } },
    use: "The edge of a card, table or grouped block: the 6% line in both themes, since the card is open on the sheet. Stronger under more contrast",
    more: ["gray", 10],
  },
  "border-success": {
    ref: ["green", 7],
    use: "Success edge, when one is allowed",
  },
  "border-warning": {
    ref: ["amber", 7],
    use: "Warning edge, when one is allowed",
  },
  "border-danger": {
    ref: ["red", 8],
    use: "Error edge on fields and controls",
  },
  "border-info": { ref: ["blue", 7], use: "Info edge, when one is allowed" },
  "border-focus": {
    ref: ["gray", 9],
    use: "Neutral focus color as one opaque step, for code that needs a single color. Components draw focus from the --focus-* tokens",
  },
} as const satisfies Record<string, Token>;

export const componentTokens = {
  "switch-thumb": {
    ref: { light: ["gray", 1], dark: ["gray", 12] },
    use: "Switch knob stays light in both themes, as on macOS",
  },
  "segmented-thumb": {
    ref: { light: ["gray", 1], dark: ["gray", 6] },
    use: "Selected segment sits above its track: white in light, two steps lighter in dark",
  },
} as const satisfies Record<string, Token>;

export type SemanticName = keyof typeof semanticTokens;
export type TokenName = SemanticName | keyof typeof componentTokens;

export const isThemed = (
  value: TokenValue,
): value is { readonly light: Ref; readonly dark: Ref } =>
  typeof value === "object" && "light" in value;

export const isTint = (value: TokenValue): value is Tint =>
  typeof value === "object" && "tint" in value;

/** The ink a tint lays down: the gray text color in light, white in dark. */
export const tintInk: Record<Theme, Ref | "white"> = {
  light: ["gray", 12],
  dark: "white",
};

/** The CSS variable for a raw step: `--gray-3`, `--verdigris-contrast`. */
export const stepVar = ([scale, step]: Ref) => `--${scale}-${step}`;

export function resolve(theme: Theme, ref: Ref): Hex {
  const scale = scales[theme][ref[0]];
  return ref[1] === "contrast" ? scale.contrast : scale.steps[ref[1] - 1];
}

const allTokenDefs: Record<TokenName, Token> = {
  ...semanticTokens,
  ...componentTokens,
};

/** The value a token holds, which is translucent for the tints. */
export function resolveToken(theme: Theme, name: TokenName): Hex {
  const { ref } = allTokenDefs[name];
  if (ref === "transparent") return "#00000000";
  if (isTint(ref)) {
    const ink = tintInk[theme];
    const alpha = Math.round(ref.tint[theme] * 255)
      .toString(16)
      .padStart(2, "0");
    return `${ink === "white" ? white : resolve(theme, ink)}${alpha}`;
  }
  return resolve(theme, isThemed(ref) ? ref[theme] : ref);
}

/** What the eye sees: a token painted over a surface, the app background unless named. */
export function paint(
  theme: Theme,
  name: TokenName,
  on: SemanticName = "bg-app",
): Hex {
  const under =
    on === "bg-app" ? resolveToken(theme, "bg-app") : paint(theme, on);
  return composite(resolveToken(theme, name), under);
}

/**
 * Text pairs the gallery reports against WCAG AA, 4.5:1. `on` names the surface under a
 * translucent background, the app background unless set: the darker of the two in light,
 * so the worst case. Focus is measured in the gallery's Focus section.
 */
export const contrastPairs: readonly {
  fg: TokenName;
  bg: SemanticName;
  on?: SemanticName;
  min: 4.5;
}[] = [
  { fg: "fg-default", bg: "bg-app", min: 4.5 },
  { fg: "fg-default", bg: "bg-content", min: 4.5 },
  { fg: "fg-default", bg: "bg-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-panel", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint", on: "bg-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint-strong", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint-strong", on: "bg-card", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint-strong", on: "bg-content", min: 4.5 },
  { fg: "fg-default", bg: "bg-tint-strong", on: "bg-panel", min: 4.5 },
  { fg: "fg-default", bg: "bg-selected", min: 4.5 },
  { fg: "fg-muted", bg: "bg-app", min: 4.5 },
  { fg: "fg-muted", bg: "bg-content", min: 4.5 },
  { fg: "fg-muted", bg: "bg-subtle", min: 4.5 },
  { fg: "fg-muted", bg: "bg-card", min: 4.5 },
  { fg: "fg-muted", bg: "bg-panel", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint", on: "bg-content", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint", on: "bg-subtle", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint", on: "bg-card", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint", on: "bg-panel", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint-strong", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint-strong", on: "bg-card", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint-strong", on: "bg-content", min: 4.5 },
  { fg: "fg-muted", bg: "bg-tint-strong", on: "bg-panel", min: 4.5 },
  { fg: "fg-muted", bg: "bg-selected", min: 4.5 },
  { fg: "fg-accent", bg: "bg-app", min: 4.5 },
  { fg: "fg-accent", bg: "bg-subtle", min: 4.5 },
  { fg: "fg-accent", bg: "bg-accent-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-info-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-warning-subtle", min: 4.5 },
  { fg: "fg-default", bg: "bg-danger-subtle", min: 4.5 },
  { fg: "fg-success", bg: "bg-success-subtle", min: 4.5 },
  { fg: "fg-warning", bg: "bg-warning-subtle", min: 4.5 },
  { fg: "fg-danger", bg: "bg-danger-subtle", min: 4.5 },
  { fg: "fg-info", bg: "bg-info-subtle", min: 4.5 },
  { fg: "fg-danger", bg: "bg-app", min: 4.5 },
  { fg: "fg-danger", bg: "bg-content", min: 4.5 },
  { fg: "fg-danger", bg: "bg-tint", min: 4.5 },
  { fg: "fg-inverse", bg: "bg-inverse", min: 4.5 },
  { fg: "fg-on-accent", bg: "bg-accent", min: 4.5 },
  { fg: "fg-on-unread", bg: "bg-unread", min: 4.5 },
  { fg: "fg-on-success", bg: "bg-success", min: 4.5 },
  { fg: "fg-on-warning", bg: "bg-warning", min: 4.5 },
  { fg: "fg-on-danger", bg: "bg-danger", min: 4.5 },
  { fg: "fg-on-danger", bg: "bg-danger-hover", min: 4.5 },
  { fg: "fg-on-info", bg: "bg-info", min: 4.5 },
];

/** A scale step at an opacity. */
export type Ink = { readonly ref: Ref; readonly alpha: number };

/**
 * How keyboard focus looks, and only for :focus-visible, so a pointer click never draws it.
 * Components read four tokens: `--focus-ring` outside a control's edge after a
 * `--focus-offset` gap, and `--focus-fill` and `--focus-row` inside rows and sidebar items,
 * as a tone laid over the row's own fill and an inset line. Each is an outline, a
 * background or a shadow, so focus never moves anything by a pixel.
 */
export type FocusStyle = {
  readonly ring?: {
    readonly ink: Ink;
    readonly width: number;
    readonly gap: number;
  };
  readonly row?: { readonly ink: Ink; readonly width: number };
  readonly fill?: TokenName;
};

const text: Ref = ["gray", 12];

/**
 * Surface shift. Rows and sidebar items lay the strong tint over their own fill, with no
 * ring, so focus reads a step above hover and the current item. Buttons and fields take a
 * soft 1px ring in the text color at 30%, 1px out from their edge.
 */
export const focusStyle: FocusStyle = {
  ring: { ink: { ref: text, alpha: 0.3 }, width: 1, gap: 1 },
  fill: "bg-tint-strong",
};

/** Under more contrast, focus is a solid 2px ring in the text color everywhere. */
export const moreContrastFocus: FocusStyle = {
  ring: { ink: { ref: text, alpha: 1 }, width: 2, gap: 1 },
  row: { ink: { ref: text, alpha: 1 }, width: 2 },
};

const inkCss = ({ ref, alpha }: Ink) =>
  alpha === 1
    ? `var(${stepVar(ref)})`
    : `color-mix(in srgb, var(${stepVar(ref)}) ${Math.round(alpha * 100)}%, transparent)`;
/** The focus tokens as CSS declarations. */
export function focusCss({
  ring,
  row,
  fill,
}: FocusStyle): Record<string, string> {
  return {
    "--focus-width": `${ring?.width ?? row?.width ?? 0}px`,
    "--focus-offset": `${ring?.gap ?? 0}px`,
    "--focus-ring": ring ? `${ring.width}px solid ${inkCss(ring.ink)}` : "none",
    "--focus-row": row
      ? `inset 0 0 0 ${row.width}px ${inkCss(row.ink)}`
      : "0 0 0 0 transparent",
    "--focus-fill": fill ? `var(--${fill})` : "transparent",
  };
}

/** An ink as the eye sees it over an opaque surface. */
export const inkOver = (theme: Theme, { ref, alpha }: Ink, surface: Hex) => {
  const color = composite(resolve(theme, ref), surface);
  const opacity = Math.round(alpha * 255)
    .toString(16)
    .padStart(2, "0");
  return composite(`${color}${opacity}` as Hex, surface);
};

/** Contrast of a mark or text painted on a background, itself painted over `on`. */
export function pairContrast(
  theme: Theme,
  { fg, bg, on }: { fg: TokenName; bg: SemanticName; on?: SemanticName },
) {
  const surface = paint(theme, bg, on);
  return contrast(composite(resolveToken(theme, fg), surface), surface);
}

/**
 * The surface ladder as the gallery draws it, from the frame up. Fills are translucent, so
 * each is shown on the surface it mostly sits on.
 */
export const surfaceLadder: readonly {
  rung: string;
  token: SemanticName;
  on?: SemanticName;
}[] = [
  { rung: "App background: the frame", token: "bg-app" },
  { rung: "Sidebar", token: "bg-subtle" },
  { rung: "Content sheet", token: "bg-content" },
  { rung: "Card: open, outlined in both themes", token: "bg-card" },
  { rung: "Raised: selected rows", token: "bg-selected" },
  { rung: "Overlay: menus, popovers, toasts", token: "bg-panel" },
  {
    rung: "Tint: fields, controls at rest, hover",
    token: "bg-tint",
    on: "bg-content",
  },
  {
    rung: "Strong tint: pressed, hover on a tint",
    token: "bg-tint-strong",
    on: "bg-content",
  },
];

/** A token on its own, or a translucent fill and the surface under it. */
export type Paint = SemanticName | readonly [SemanticName, SemanticName];
export type StepKind = "region" | "affordance" | "state";

/**
 * The least luminance contrast each kind of neighbor needs to read apart with no line. WCAG
 * contrast counts screen glare, which flattens dark tones, so dark needs larger lightness
 * steps than light to pass, as it does to the eye.
 */
export const stepMinimum: Record<StepKind, number> = {
  region: 1.1,
  affordance: 1.1,
  state: 1.05,
};

/**
 * Every pair of neighbors that tone alone must separate. `exempt` marks a pair that is not
 * meant to step in one theme, and says what carries it instead.
 */
export const surfaceSteps: readonly {
  label: string;
  a: Paint;
  b: Paint;
  kind: StepKind;
  exempt?: { theme: Theme | "both"; why: string };
}[] = [
  {
    label: "Sidebar, content sheet",
    a: "bg-subtle",
    b: "bg-content",
    kind: "region",
  },
  {
    label: "Content sheet, frame",
    a: "bg-content",
    b: "bg-app",
    kind: "region",
  },
  {
    label: "Overlay, content sheet",
    a: "bg-panel",
    b: "bg-content",
    kind: "region",
    exempt: { theme: "light", why: "shadow is the edge" },
  },
  {
    label: "Dialog, content sheet",
    a: "bg-content",
    b: "bg-content",
    kind: "region",
    exempt: {
      theme: "both",
      why: "a dialog takes the sheet's tone; --border-overlay and the shadow are its edge over the dimmed page",
    },
  },
  {
    label: "Dialog edge, dialog",
    a: ["border-overlay", "bg-content"],
    b: "bg-content",
    kind: "region",
  },
  {
    label: "Overlay, frame and sidebar",
    a: "bg-panel",
    b: "bg-subtle",
    kind: "region",
  },
  {
    label: "Overlay, card",
    a: "bg-panel",
    b: "bg-card",
    kind: "region",
    exempt: { theme: "light", why: "shadow is the edge" },
  },
  {
    label: "Banner, content sheet",
    a: "bg-warning-subtle",
    b: "bg-content",
    kind: "region",
  },
  {
    label: "Tint (field, button, hovered row), content sheet",
    a: ["bg-tint", "bg-content"],
    b: "bg-content",
    kind: "affordance",
  },
  {
    label: "Tint, frame",
    a: ["bg-tint", "bg-app"],
    b: "bg-app",
    kind: "affordance",
  },
  {
    label: "Tint (hovered item), sidebar",
    a: ["bg-tint", "bg-subtle"],
    b: "bg-subtle",
    kind: "affordance",
  },
  {
    label: "Current item, sidebar",
    a: "bg-current",
    b: "bg-subtle",
    kind: "affordance",
  },
  {
    label: "Current item hovered, current item",
    a: ["bg-tint", "bg-current"],
    b: "bg-current",
    kind: "state",
  },
  {
    label: "Tint, card",
    a: ["bg-tint", "bg-card"],
    b: "bg-card",
    kind: "affordance",
  },
  {
    label: "Tint (field, menu item highlight), overlay",
    a: ["bg-tint", "bg-panel"],
    b: "bg-panel",
    kind: "affordance",
  },
  {
    label: "Tint, warning banner",
    a: ["bg-tint", "bg-warning-subtle"],
    b: "bg-warning-subtle",
    kind: "affordance",
  },
  {
    label: "Strong tint, tint (control hover, row pressed), content sheet",
    a: ["bg-tint-strong", "bg-content"],
    b: ["bg-tint", "bg-content"],
    kind: "state",
  },
  {
    label: "Strong tint, tint, card",
    a: ["bg-tint-strong", "bg-card"],
    b: ["bg-tint", "bg-card"],
    kind: "state",
  },
  {
    label: "Strong tint, tint, overlay",
    a: ["bg-tint-strong", "bg-panel"],
    b: ["bg-tint", "bg-panel"],
    kind: "state",
  },
  {
    label: "Strong tint, tint (item pressed), sidebar",
    a: ["bg-tint-strong", "bg-subtle"],
    b: ["bg-tint", "bg-subtle"],
    kind: "state",
  },
  {
    label: "Selected row, content sheet",
    a: "bg-selected",
    b: "bg-content",
    kind: "state",
  },
  {
    label: "Selected row, hovered row",
    a: "bg-selected",
    b: ["bg-tint", "bg-content"],
    kind: "state",
  },
  {
    label: "Selected row hovered, selected",
    a: ["bg-tint", "bg-selected"],
    b: "bg-selected",
    kind: "state",
  },
];

const paintOf = (theme: Theme, value: Paint) =>
  typeof value === "string"
    ? paint(theme, value)
    : paint(theme, value[0], value[1]);

/** Luminance contrast and OKLCH lightness difference, times 100, between two neighbors. */
export function measureStep(theme: Theme, a: Paint, b: Paint) {
  const [one, two] = [paintOf(theme, a), paintOf(theme, b)];
  return {
    ratio: contrast(one, two),
    lightness: Math.abs(hexToOklch(one).l - hexToOklch(two).l) * 100,
  };
}

// Tier 1 color: scales generated in OKLCH from a few numbers each.

/** Gray lightness per step and theme, its tint, and how strongly accents tint steps 1 to 8. */
type GrayRecipe = {
  hue: number;
  chroma: Record<Theme, number>;
  tint: number;
} & Record<Theme, Twelve<number>>;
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
    oklch(l, recipe.chroma[theme], recipe.hue),
  ) as unknown as Twelve<Hex>;
  return { steps: scale, contrast: solid(recipe.hue, 0, scale[8]).label };
}

/** Steps 1 to 8 and 11 to 12 follow the gray rhythm; step 9 is fixed. */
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

/**
 * Cool greys tinted toward verdigris. Steps 1 to 5 are the surface ladder, spaced so each
 * step clears the minimum in `surfaceSteps`. Dark needs larger lightness steps than light
 * for the same visible difference, because the eye resolves less tone near black.
 */
const gray: GrayRecipe = {
  hue: verdigris.h,
  chroma: { light: 0.0055, dark: 0.01 },
  tint: 1.3,
  light: [
    1, 0.955, 0.932, 0.912, 0.892, 0.88, 0.816, 0.712, 0.64, 0.61, 0.47, 0.22,
  ],
  dark: [
    0.148, 0.206, 0.245, 0.27, 0.295, 0.32, 0.4, 0.5005, 0.56, 0.6, 0.79, 0.96,
  ],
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
export const scales: Record<Theme, RawScales> = {
  light: build("light"),
  dark: build("dark"),
};

/** Copper's one job. Shown in the gallery so nobody spends it elsewhere. */
export const copperJob =
  "Copper marks unread items from teammates: the dot and count on a shared memory, skill or inbox message you have not opened. It never marks status, actions or decoration.";
