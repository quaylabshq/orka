// OKLCH to sRGB conversion and WCAG 2 contrast, enough to generate and audit token scales.

export type Hex = `#${string}`;
export type Oklch = { l: number; c: number; h: number };

const toLinear = (channel: number) =>
  channel <= 0.040_45 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
const toGamma = (channel: number) =>
  channel <= 0.003_130_8
    ? channel * 12.92
    : 1.055 * channel ** (1 / 2.4) - 0.055;

function hexToLinear(hex: Hex): [number, number, number] {
  const value = Number.parseInt(hex.slice(1), 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255].map((channel) =>
    toLinear(channel / 255),
  ) as [number, number, number];
}

function oklchToLinear({ l, c, h }: Oklch): [number, number, number] {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const lms = [
    l + 0.396_337_777_4 * a + 0.215_803_757_3 * b,
    l - 0.105_561_345_8 * a - 0.063_854_172_8 * b,
    l - 0.089_484_177_5 * a - 1.291_485_548 * b,
  ].map((value) => value ** 3);
  return [
    4.076_741_662_1 * lms[0] -
      3.307_711_591_3 * lms[1] +
      0.230_969_929_2 * lms[2],
    -1.268_438_004_6 * lms[0] +
      2.609_757_401_1 * lms[1] -
      0.341_319_396_5 * lms[2],
    -0.004_196_086_3 * lms[0] -
      0.703_418_614_7 * lms[1] +
      1.707_614_701 * lms[2],
  ];
}

const inGamut = (rgb: number[]) =>
  rgb.every((channel) => channel >= -0.000_1 && channel <= 1.000_1);

/** Converts to the nearest sRGB hex, lowering chroma until the color fits the gamut. */
export function oklch(l: number, c: number, h: number): Hex {
  let low = 0;
  let high = c;
  let rgb = oklchToLinear({ l, c, h });
  if (!inGamut(rgb)) {
    for (let index = 0; index < 24; index++) {
      const mid = (low + high) / 2;
      if (inGamut(oklchToLinear({ l, c: mid, h }))) low = mid;
      else high = mid;
    }
    rgb = oklchToLinear({ l, c: low, h });
  }
  return `#${rgb
    .map((channel) =>
      Math.round(Math.min(1, Math.max(0, toGamma(channel))) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

export function hexToOklch(hex: Hex): Oklch {
  const [r, g, b] = hexToLinear(hex);
  const [lc, mc, sc] = [
    0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b,
    0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b,
    0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b,
  ].map(Math.cbrt);
  const l = 0.210_454_255_3 * lc + 0.793_617_785 * mc - 0.004_072_046_8 * sc;
  const a = 1.977_998_495_1 * lc - 2.428_592_205 * mc + 0.450_593_709_9 * sc;
  const bb = 0.025_904_037_1 * lc + 0.782_771_766_2 * mc - 0.808_675_766 * sc;
  return {
    l,
    c: Math.hypot(a, bb),
    h: ((Math.atan2(bb, a) * 180) / Math.PI + 360) % 360,
  };
}

const luminance = (hex: Hex) => {
  const [r, g, b] = hexToLinear(hex);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

/** Gamma-encoded channels from 0 to 1, then alpha. Six-digit hex is opaque. */
const channels = (hex: Hex) =>
  [1, 3, 5, 7].map((start) =>
    start === 7 && hex.length === 7
      ? 1
      : Number.parseInt(hex.slice(start, start + 2), 16) / 255,
  );
const toHex = (values: number[]) =>
  `#${values
    .map((value) =>
      Math.round(Math.min(1, Math.max(0, value)) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}` as const;

/** Paints a translucent color over an opaque one, as the browser blends them. */
export function composite(fill: Hex, base: Hex): Hex {
  const [r, g, b, alpha] = channels(fill);
  const under = channels(base);
  return toHex(
    [r, g, b].map((value, i) => value * alpha + under[i] * (1 - alpha)),
  );
}

/**
 * The most transparent color that paints `target` over `base`, as Radix derives its alpha
 * scales. `toward` is white for a scale that lightens and black for one that darkens.
 */
export function alphaOver(
  target: Hex,
  base: Hex,
  toward: "black" | "white",
): Hex {
  const ink = toward === "white" ? 1 : 0;
  const goal = channels(target).slice(0, 3);
  const under = channels(base).slice(0, 3);
  const needed = Math.max(
    ...goal.map((value, i) => (value - under[i]) / (ink - under[i])),
  );
  if (needed <= 0) return "#00000000";
  const alpha = Math.ceil(needed * 255) / 255;
  return toHex([
    ...goal.map((value, i) => under[i] + (value - under[i]) / alpha),
    alpha,
  ]);
}

/** WCAG 2 contrast ratio between two opaque colors. */
export function contrast(a: Hex, b: Hex): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}
