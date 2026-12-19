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

const themeLabel = { light: "Light", dark: "Dark" } as const;

function Ladder({ theme }: { theme: Theme }) {
  const app = paint(theme, "bg-app");
  return (
    <div className="g-theme g-ladder" data-theme={theme}>
      <span className="g-specimen__title">{themeLabel[theme]}</span>
      <div className="g-ladder__strip">
        {surfaceLadder.map(({ rung, token }) => {
          const color = paint(theme, token);
          return (
            <div key={token} className="g-ladder__rung">
              <span
                className="g-ladder__swatch"
                style={{ background: `var(--${token})` }}
              />
              <span className="g-ladder__name">{rung}</span>
              <code>--{token}</code>
              <span className="g-muted">
                {color} · {contrast(color, app).toFixed(2)}:1 on the app
              </span>
            </div>
          );
        })}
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
        exception. Panels and overlays are opaque. Fields, controls and row
        states are translucent gray, so each steps whatever surface it sits on
        by the same amount.
      </p>
      <div className="g-columns">
        {themes.map((theme) => (
          <Ladder key={theme} theme={theme} />
        ))}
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
          {surfaceSteps.map(({ label, a, b, kind, shadow }) => (
            <tr key={label}>
              <td>{label}</td>
              <td className="g-muted">{kind}</td>
              <td>{stepMinimum[kind].toFixed(2)}:1</td>
              {themes.map((theme) => {
                const { ratio, lightness } = measureStep(theme, a, b);
                const flat = shadow !== theme && ratio < stepMinimum[kind];
                return (
                  <td key={theme} className={flat ? "g-fail" : "g-pass"}>
                    ΔL {lightness.toFixed(1)} · {ratio.toFixed(3)}:1
                    {shadow === theme ? " · shadow is the edge" : ""}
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
