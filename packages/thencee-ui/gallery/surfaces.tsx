// The surface ladder in both themes, and the measured tone step between every pair of
// neighbors that must read apart without a line.
import {
  measureStep,
  paint,
  stepMinimum,
  surfaceLadder,
  surfaceSteps,
  themes,
  type Theme,
} from "../src/registry.js";
import { contrast } from "../src/color.js";
import { ChevronsUpDown, Ellipsis, Search, TriangleAlert } from "lucide-react";
import { DividedCard, RowsCard } from "./specimens.js";

const themeLabel = { light: "Light", dark: "Dark" } as const;

function Ladder({ theme }: { theme: Theme }) {
  const sheet = paint(theme, "bg-content");
  return (
    <div className="g-theme g-ladder" data-theme={theme}>
      <span className="g-specimen__title">{themeLabel[theme]}</span>
      <div className="g-ladder__strip">
        {surfaceLadder.map(({ rung, token, on }) => {
          const color = on ? paint(theme, token, on) : paint(theme, token);
          return (
            <div key={token} className="g-ladder__rung">
              <span
                className="g-ladder__swatch"
                style={{
                  background: `linear-gradient(var(--${token}), var(--${token})), var(--${on ?? token})`,
                }}
              />
              <span className="g-ladder__name">{rung}</span>
              <code>--{token}</code>
              <span className="g-muted">
                {color} · {contrast(color, sheet).toFixed(2)}:1 on the sheet
              </span>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** The same controls with the default edges and with more contrast. */
function Edges({ mode }: { mode: "standard" | "more" }) {
  return (
    <div className="g-theme g-edges" data-contrast={mode}>
      <span className="g-specimen__title">
        {mode === "more" ? "More contrast" : "Standard"}
      </span>
      <div className="g-inline">
        <label className="th-input">
          <Search />
          <input
            className="th-input__control"
            placeholder="Search memories"
            aria-label="Search memories"
          />
        </label>
        <button type="button" className="th-select g-edges__select">
          <span className="th-select__value">Thencee desktop</span>
          <ChevronsUpDown />
        </button>
      </div>
      <div className="g-inline">
        <button type="button" className="th-button">
          <span className="th-button__content">Share…</span>
        </button>
        <button
          type="button"
          className="th-button th-button--ghost th-button--icon"
          aria-label="More actions"
        >
          <Ellipsis />
        </button>
        <div className="th-segmented" role="radiogroup" aria-label="Show">
          {["All", "Mine"].map((label, index) => (
            <button
              key={label}
              type="button"
              role="radio"
              className="th-segmented__item"
              aria-checked={index === 0}
            >
              {label}
            </button>
          ))}
        </div>
        <button
          type="button"
          role="switch"
          className="th-switch"
          aria-checked="false"
          aria-label="Sync sessions"
          data-state="unchecked"
        >
          <span className="th-switch__thumb" />
        </button>
        <span className="th-badge">Draft</span>
      </div>
      <div className="th-banner-slot">
        <div className="th-banner th-banner--warning" role="status">
          <TriangleAlert />
          <span className="th-banner__text">Sync paused on this Mac.</span>
          <div className="th-banner__actions">
            <button type="button" className="th-button th-button--sm">
              <span className="th-button__content">Retry</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

export function Surfaces() {
  return (
    <section id="surfaces" className="g-section">
      <h2 className="g-section__title">Surfaces</h2>
      <p className="g-muted">
        Tone separates regions and shows what is a control; a line is the
        exception. In light the frame and sidebar are a soft gray and the
        content rests on a white sheet; in dark the content sits on the darkest
        tone and everything above it is lighter. Surfaces are opaque. Fields,
        controls and row states are translucent gray, so each steps whatever
        surface it sits on, frame or sheet, by the same amount.
      </p>
      <div className="g-columns">
        {themes.map((theme) => (
          <Ladder key={theme} theme={theme} />
        ))}
      </div>

      <h3 className="g-subtitle">Cards</h3>
      <p className="g-muted">
        In light a card is open: no fill, the white sheet inside a 6% line. In
        dark it keeps the lighter fill and draws no line. Neither theme wraps
        cards in a gray area.
      </p>
      <div className="g-columns">
        {themes.map((theme) => (
          <div key={theme} className="g-theme g-cards" data-theme={theme}>
            <span className="g-specimen__title">{themeLabel[theme]}</span>
            <DividedCard />
            <RowsCard />
          </div>
        ))}
      </div>

      <h3 className="g-subtitle">More contrast</h3>
      <p className="g-muted">
        When the person turns on Increase contrast, prefers-contrast: more draws
        the edges that tone carries by default, and focus becomes a solid 2px
        ring. Contrast in the header forces it for the whole gallery.
      </p>
      <div className="g-columns">
        <Edges mode="standard" />
        <Edges mode="more" />
      </div>

      <h3 className="g-subtitle">Measured steps</h3>
      <p className="g-muted">
        Lightness difference in OKLCH, times 100, and WCAG luminance contrast
        between neighbors. Regions and affordances need{" "}
        {stepMinimum.region.toFixed(2)}:1, a state change{" "}
        {stepMinimum.state.toFixed(2)}:1. The contrast counts screen glare,
        which flattens dark tones, so dark needs larger lightness steps to pass.
      </p>
      <table className="g-table g-steps">
        <thead>
          <tr>
            <th>Neighbors</th>
            <th>Kind</th>
            <th>Needs</th>
            {themes.map((theme) => (
              <th key={theme}>{themeLabel[theme]}</th>
            ))}
          </tr>
        </thead>
        <tbody>
          {surfaceSteps.map(({ label, a, b, kind, exempt }) => (
            <tr key={label}>
              <td>{label}</td>
              <td className="g-muted">{kind}</td>
              <td>{stepMinimum[kind].toFixed(2)}:1</td>
              {themes.map((theme) => {
                const { ratio, lightness } = measureStep(theme, a, b);
                const excused =
                  exempt?.theme === "both" || exempt?.theme === theme;
                const flat = !excused && ratio < stepMinimum[kind];
                return (
                  <td key={theme} className={flat ? "g-fail" : "g-pass"}>
                    ΔL {lightness.toFixed(1)} · {ratio.toFixed(3)}:1
                    {excused ? ` · ${exempt.why}` : ""}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
