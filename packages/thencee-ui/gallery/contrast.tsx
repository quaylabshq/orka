import { contrast } from "../src/color.js";
import {
  contrastPairs,
  directions,
  resolveToken,
  themes,
} from "../src/registry.js";

const columns = directions.flatMap((direction) =>
  themes.map((theme) => ({ direction, theme })),
);

export function ContrastReport() {
  const failures = columns.reduce(
    (count, { direction, theme }) =>
      count +
      contrastPairs.filter(
        ({ fg, bg, min }) =>
          contrast(
            resolveToken(direction, theme, fg),
            resolveToken(direction, theme, bg),
          ) < min,
      ).length,
    0,
  );
  return (
    <section id="contrast" className="g-section">
      <h2 className="g-section__title">Contrast</h2>
      <p className="g-muted">
        WCAG 2 contrast for every direction and theme. Text needs 4.5:1 and the
        focus ring needs 3:1. Reported, not blocking.{" "}
        {failures === 0
          ? "Every pair meets AA."
          : `${failures} pairs are below AA and marked.`}
      </p>
      <table className="g-table g-contrast">
        <thead>
          <tr>
            <th>Text or mark</th>
            <th>On</th>
            <th>Needs</th>
            {columns.map(({ direction, theme }) => (
              <th key={`${direction.id}-${theme}`}>
                {direction.id.toUpperCase()} {theme}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {contrastPairs.map(({ fg, bg, min }) => (
            <tr key={`${fg}-${bg}`}>
              <td>
                <code>--{fg}</code>
              </td>
              <td>
                <code>--{bg}</code>
              </td>
              <td>{min}:1</td>
              {columns.map(({ direction, theme }) => {
                const ratio = contrast(
                  resolveToken(direction, theme, fg),
                  resolveToken(direction, theme, bg),
                );
                return (
                  <td
                    key={`${direction.id}-${theme}`}
                    className={ratio < min ? "g-fail" : "g-pass"}
                  >
                    {ratio.toFixed(2)} {ratio < min ? "Below AA" : "AA"}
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
