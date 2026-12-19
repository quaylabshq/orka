// The shipped focus style in both themes, with the contrast it draws on each surface.
import { NotebookText, Plus, Search } from "lucide-react";
import { composite, contrast, type Hex } from "../src/color.js";
import {
  focusStyle,
  inkOver,
  paint,
  resolveToken,
  themes,
  type Theme,
} from "../src/registry.js";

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
        <div
          className="th-list__item"
          role="option"
          aria-selected={false}
          data-force="focus"
        >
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

/** What focus changes against each surface it is drawn on: an edge on controls, a tone on rows. */
function measure(theme: Theme) {
  const edge = (surface: Hex) =>
    focusStyle.ring
      ? `edge ${ratio(inkOver(theme, focusStyle.ring.ink, surface), surface)}`
      : "";
  const tone = (surface: Hex) =>
    focusStyle.fill
      ? `tone ${ratio(composite(resolveToken(theme, focusStyle.fill), surface), surface)}`
      : "";
  return [
    ["Button or field, on the content sheet", edge(paint(theme, "bg-content"))],
    ["Button or field, on the frame", edge(paint(theme, "bg-app"))],
    ["Row", tone(paint(theme, "bg-content"))],
    ["Selected row", tone(paint(theme, "bg-selected"))],
    ["Sidebar item", tone(paint(theme, "bg-subtle"))],
    ["Current sidebar item", tone(paint(theme, "bg-tint", "bg-subtle"))],
  ] as const;
}

export function Focus() {
  return (
    <section id="focus" className="g-section">
      <h2 className="g-section__title">Focus</h2>
      <p className="g-muted">
        Surface shift. Rows and sidebar items step one tone, with no ring;
        buttons and fields take a soft 1px ring in the text color at 30%, 1px
        out from their edge. Focus is an outline or a background, so it never
        moves anything by a pixel, and it shows only for keyboard focus, through
        :focus-visible. Here every element is focused at once; the sample screen
        shows one focused row in context.
      </p>
      <div className="g-columns">
        {themes.map((theme) => (
          <div key={theme} className="g-theme g-focus-cell" data-theme={theme}>
            <span className="g-specimen__title">{themeLabel[theme]}</span>
            <FocusSet />
            <dl className="g-focus-numbers">
              {measure(theme).map(([where, value]) => (
                <div key={where}>
                  <dt>{where}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          </div>
        ))}
      </div>
    </section>
  );
}
