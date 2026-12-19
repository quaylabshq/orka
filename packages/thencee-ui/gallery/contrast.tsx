import { contrast } from "../src/color.js";
import { contrastPairs, resolveToken, themes } from "../src/registry.js";

export function ContrastReport() {
  const failures = themes.reduce(
    (count, theme) =>
      count +
      contrastPairs.filter(
        ({ fg, bg, min }) =>
          contrast(resolveToken(theme, fg), resolveToken(theme, bg)) < min,
      ).length,
    0,
  );
  return (
    <section id="contrast" className="g-section">
      <h2 className="g-section__title">Contrast</h2>
      <p className="g-muted">
        WCAG 2 contrast in both themes. Text needs 4.5:1 and the focus ring
        needs 3:1. Reported, not blocking.{" "}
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
            {themes.map((theme) => (
              <th key={theme}>{theme === "light" ? "Light" : "Dark"}</th>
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
              {themes.map((theme) => {
                const ratio = contrast(
                  resolveToken(theme, fg),
                  resolveToken(theme, bg),
                );
                return (
                  <td key={theme} className={ratio < min ? "g-fail" : "g-pass"}>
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
