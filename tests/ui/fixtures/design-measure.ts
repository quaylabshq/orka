import type { Page } from "@playwright/test";

export type Audit = Record<string, string[]>;

export function measure(): Audit {
  const tokens = new Set<string>();
  const families = new Set<string>();
  const family = (value: string) =>
    value
      .split(",")[0]
      .trim()
      .replace(/^["']|["']$/g, "")
      .toLowerCase();
  const walk = (rules: CSSRuleList) => {
    for (const rule of Array.from(rules)) {
      if ("cssRules" in rule) walk(rule.cssRules as CSSRuleList);
      if (!("style" in rule)) continue;
      const style = rule.style as CSSStyleDeclaration;
      for (const name of Array.from(style)) {
        if (!name.startsWith("--")) continue;
        tokens.add(name);
        const raw = style.getPropertyValue(name).trim();
        if (
          /font/.test(name) &&
          !/weight|size|height|spacing|feature/.test(name) &&
          raw &&
          !raw.startsWith("var(")
        )
          families.add(family(raw));
      }
    }
  };
  for (const sheet of Array.from(document.styleSheets)) {
    try {
      walk(sheet.cssRules);
    } catch {
      continue;
    }
  }
  const host = document.createElement("div");
  const probe = document.createElement("div");
  host.style.cssText =
    "position:absolute;visibility:hidden;width:0;height:0;overflow:hidden";
  host.append(probe);
  document.body.append(host);
  const resolve = (
    property: string,
    name: string,
    first: string,
    second: string,
  ) => {
    host.style.setProperty(property, first);
    probe.style.setProperty(property, `var(${name})`);
    const a = getComputedStyle(probe).getPropertyValue(property);
    host.style.setProperty(property, second);
    const b = getComputedStyle(probe).getPropertyValue(property);
    probe.style.removeProperty(property);
    return a === b ? a : undefined;
  };
  const allowed = {
    color: new Set<string>(),
    fontSize: new Set<string>(),
    radius: new Set(["0px"]),
    shadow: new Set(["none"]),
  };
  for (const name of tokens) {
    const color = resolve("color", name, "rgb(1, 2, 3)", "rgb(3, 2, 1)");
    if (color) allowed.color.add(color);
    if (/size/.test(name) && !/icon|height|width/.test(name)) {
      const size = resolve("font-size", name, "11px", "13px");
      if (size) allowed.fontSize.add(size);
    }
    if (/radius/.test(name)) {
      probe.style.setProperty("border-top-left-radius", `var(${name})`);
      allowed.radius.add(getComputedStyle(probe).borderTopLeftRadius);
      probe.style.removeProperty("border-top-left-radius");
    }
    if (/shadow/.test(name)) {
      probe.style.setProperty("box-shadow", `var(${name})`);
      allowed.shadow.add(getComputedStyle(probe).boxShadow);
      probe.style.removeProperty("box-shadow");
    }
  }
  host.remove();
  families.add(family(getComputedStyle(document.body).fontFamily));

  const found: Record<string, Set<string>> = {
    color: new Set(),
    background: new Set(),
    border: new Set(),
    fontSize: new Set(),
    fontFamily: new Set(),
    radius: new Set(),
    gradient: new Set(),
    glass: new Set(),
    shadow: new Set(),
    smallTargets: new Set(),
    overflow: new Set(),
  };
  const clear = (value: string) =>
    value === "transparent" ||
    /,\s*0\)$/.test(value) ||
    /\/\s*0\)$/.test(value);
  const ownText = (element: Element) =>
    Array.from(element.childNodes).some(
      (node) => node.nodeType === 3 && node.textContent?.trim(),
    );
  const label = (element: Element) => {
    const name =
      element.getAttribute("aria-label") ??
      (element.textContent ?? "").trim().replace(/\s+/g, " ").slice(0, 40);
    const className =
      typeof element.className === "string"
        ? element.className.trim().split(/\s+/)[0]
        : "";
    return `${element.tagName.toLowerCase()}${className ? `.${className}` : ""} "${name}"`;
  };
  const visible = Array.from(document.body.querySelectorAll("*")).filter(
    (element) => {
      if (element.closest("svg") && element.tagName.toLowerCase() !== "svg")
        return false;
      const box = element.getBoundingClientRect();
      if (!box.width || !box.height) return false;
      const style = getComputedStyle(element);
      return (
        style.visibility !== "hidden" &&
        style.display !== "none" &&
        Number(style.opacity) !== 0
      );
    },
  );
  for (const element of visible) {
    const style = getComputedStyle(element);
    if (ownText(element)) {
      if (!allowed.color.has(style.color)) found.color.add(style.color);
      if (!allowed.fontSize.has(style.fontSize))
        found.fontSize.add(style.fontSize);
      if (!families.has(family(style.fontFamily)))
        found.fontFamily.add(family(style.fontFamily));
    }
    if (
      !clear(style.backgroundColor) &&
      !allowed.color.has(style.backgroundColor)
    )
      found.background.add(style.backgroundColor);
    if (
      parseFloat(style.borderTopWidth) > 0 &&
      style.borderTopStyle !== "none" &&
      !clear(style.borderTopColor) &&
      !allowed.color.has(style.borderTopColor)
    )
      found.border.add(style.borderTopColor);
    if (style.backgroundImage.includes("gradient(")) {
      const stops =
        style.backgroundImage.match(
          /rgba?\([^)]*\)|color\([^)]*\)|oklab\([^)]*\)|oklch\([^)]*\)|color-mix\([^)]*\)/g,
        ) ?? [];
      if (stops.some((stop) => !clear(stop) && !allowed.color.has(stop)))
        found.gradient.add(
          style.backgroundImage.replace(/\s+/g, " ").slice(0, 120),
        );
    }
    if (style.backdropFilter && style.backdropFilter !== "none")
      found.glass.add(style.backdropFilter);
    if (
      !allowed.shadow.has(style.boxShadow) &&
      style.boxShadow.replace(/rgba\(0, 0, 0, 0\)[^,]*,?\s*/g, "").trim()
    )
      found.shadow.add(style.boxShadow.replace(/\s+/g, " ").slice(0, 120));
    const radius = style.borderTopLeftRadius;
    if (
      radius !== "0px" &&
      !allowed.radius.has(radius) &&
      !radius.endsWith("%") &&
      parseFloat(radius) < 500
    )
      found.radius.add(radius);
    if (
      element.matches(
        "button, a[href], input, select, textarea, [role=button], [role=tab], [role=menuitem], [role=switch], [role=checkbox], [role=option]",
      )
    ) {
      const field = element.matches("input, textarea, select")
        ? element.parentElement?.closest("label, [class*='field']")
        : null;
      const box = (field ?? element).getBoundingClientRect();
      if (box.width < 24 || box.height < 24)
        found.smallTargets.add(label(element));
    }
  }
  if (document.documentElement.scrollWidth > innerWidth + 1)
    found.overflow.add("horizontal");
  return Object.fromEntries(
    Object.entries(found).map(([key, values]) => [key, [...values].sort()]),
  );
}

export async function settled(page: Page) {
  await page.evaluate(() =>
    Promise.race([
      Promise.all(
        document
          .getAnimations()
          .filter((animation) =>
            Number.isFinite(
              Number(animation.effect?.getComputedTiming().endTime),
            ),
          )
          .map((animation) => animation.finished.catch(() => undefined)),
      ),
      new Promise((done) => setTimeout(done, 2000)),
    ]),
  );
  await page.waitForTimeout(150);
  return page.evaluate(measure);
}
