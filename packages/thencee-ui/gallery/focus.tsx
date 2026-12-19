// The focus styles side by side in both themes, with the contrast each one draws.
import { NotebookText, Plus, Search } from "lucide-react";
import { composite, contrast, type Hex } from "../src/color.js";
import {
  defaultFocus,
  focusCss,
  focusStyles,
  inkOver,
  paint,
  resolve,
  themes,
  type FocusName,
  type FocusStyle,
  type Theme,
} from "../src/registry.js";

export const focusNames = Object.keys(focusStyles) as FocusName[];

/**
 * Gallery-only rules that swap the focus tokens under `data-focus`. Each theme scope inside
 * redeclares them, so the ink resolves in that scope's theme. More contrast keeps its own ring.
 */
export const focusStyleSheet = focusNames
  .map((name) => {
    const body = Object.entries(focusCss(focusStyles[name]))
      .map(([property, value]) => `${property}: ${value};`)
      .join(" ");
    const scope = ':root:not([data-contrast="more"])';
    return `${scope}[data-focus="${name}"], ${scope} [data-focus="${name}"], ${scope}[data-focus="${name}"] [data-theme]:not([data-focus]) { ${body} }`;
  })
  .join("\n");

const themeLabel = { light: "Light", dark: "Dark" } as const;

/** One of each focus target, every one focused. */
function FocusSet() {
  return (
    <div className="g-focus">
      <div className="g-inline">
        <button type="button" className="th-button" data-force="focus">
          <span className="th-button__content">Share…</span>
        </button>
        <button
          type="button"
          className="th-button th-button--primary"
          data-force="focus"
        >
          <span className="th-button__content">
            <Plus />
            New memory
          </span>
        </button>
      </div>
      <label className="th-input" data-force="focus">
        <Search />
        <input
          className="th-input__control"
          placeholder="Search memories"
          aria-label="Search memories"
          tabIndex={-1}
        />
      </label>
      <div className="th-list g-focus__list" role="listbox" aria-label="Focus">
        <div className="th-list__item" role="option" data-force="focus">
          <span className="th-list__title">One-line row</span>
        </div>
        {["Two-line row", "Selected row"].map((title, index) => (
          <div
            key={title}
            className="th-list__item th-list__item--multiline"
            role="option"
            aria-selected={index === 1}
            data-force="focus"
          >
            <span className="th-list__title">{title}</span>
            <span />
            <span className="th-list__meta">Updated 2 hours ago by Maya</span>
          </div>
        ))}
      </div>
      <nav className="th-sidebar g-sidebar-specimen" aria-label="Focus">
        <div className="th-sidebar__section">
          <a className="th-sidebar__item" href="#focus" data-force="focus">
            <NotebookText />
            <span className="th-sidebar__label">Sidebar item</span>
          </a>
          <a
            className="th-sidebar__item"
            href="#focus"
            aria-current="page"
            data-force="focus"
          >
            <NotebookText />
            <span className="th-sidebar__label">Current item</span>
            <span className="th-sidebar__count">128</span>
          </a>
        </div>
      </nav>
    </div>
  );
}

const ratio = (mark: Hex, surface: Hex) =>
  `${contrast(mark, surface).toFixed(2)}:1`;

/** What focus changes against each surface it is drawn on: its edge, and its tone. */
function measure(theme: Theme, style: FocusStyle) {
  const surfaces = {
    content: paint(theme, "bg-app"),
    sidebar: paint(theme, "bg-subtle"),
    selected: paint(theme, "bg-selected"),
    current: paint(theme, "bg-current", "bg-subtle"),
  };
  const controlInk = style.ring?.ink ?? style.halo?.ink;
  const edge = (surface: Hex, ink = style.row?.ink) =>
    ink ? `edge ${ratio(inkOver(theme, ink, surface), surface)}` : "";
  const tone = (surface: Hex) =>
    style.fill
      ? `tone ${ratio(composite(resolve(theme, style.fill.ref), surface), surface)}`
      : "";
  const both = (surface: Hex) =>
    [edge(surface), tone(surface)].filter(Boolean).join(", ");
  return [
    ["Button or field, on content", edge(surfaces.content, controlInk)],
    ["Button or field, on the sidebar", edge(surfaces.sidebar, controlInk)],
    ["Row", both(surfaces.content)],
    ["Selected row", both(surfaces.selected)],
    ["Current sidebar item", both(surfaces.current)],
  ] as const;
}

export function Focus() {
  return (
    <section id="focus" className="g-section">
      <h2 className="g-section__title">Focus</h2>
      <p className="g-muted">
        Keyboard focus only, through :focus-visible, so a pointer click never
        draws it. Here every element is focused at once, which exaggerates it;
        the sample screen shows one focused row in context. Switch the style for
        the whole gallery with Focus in the header. The default is{" "}
        {focusStyles[defaultFocus].label}.
      </p>
      <div className="g-focus-grid">
        <span />
        {themes.map((theme) => (
          <span key={theme} className="g-specimen__title">
            {themeLabel[theme]}
          </span>
        ))}
        {focusNames.map((name) => {
          const style = focusStyles[name];
          return [
            <div key={`${name}-about`} className="g-focus-grid__about">
              <h3 className="g-focus-grid__name">
                {style.label}
                {name === defaultFocus ? " · default" : ""}
              </h3>
              <p className="g-muted">{style.summary}</p>
            </div>,
            ...themes.map((theme) => (
              <div
                key={`${name}-${theme}`}
                className="g-theme g-focus-grid__cell"
                data-theme={theme}
                data-focus={name}
              >
                <FocusSet />
                <dl className="g-focus-grid__numbers">
                  {measure(theme, style).map(([where, value]) => (
                    <div key={where}>
                      <dt>{where}</dt>
                      <dd>{value || "none"}</dd>
                    </div>
                  ))}
                </dl>
              </div>
            )),
          ];
        })}
      </div>
    </section>
  );
}
