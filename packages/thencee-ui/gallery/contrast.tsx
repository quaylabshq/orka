import { contrastPairs, pairContrast, themes } from "../src/registry.js";

export function ContrastReport() {
  const failures = themes.reduce(
    (count, theme) =>
      count +
      contrastPairs.filter((pair) => pairContrast(theme, pair) < pair.min)
        .length,
    0,
  );
  return (
    <section id="contrast" className="g-section">
      <h2 className="g-section__title">Contrast</h2>
      <p className="g-muted">
        WCAG 2 contrast of text in both themes, which needs 4.5:1. A translucent
        fill is measured over the surface named after it. Focus has its own
        numbers in Focus. Reported, not blocking.{" "}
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
          {contrastPairs.map((pair) => (
            <tr key={`${pair.fg}-${pair.bg}-${pair.on ?? ""}`}>
              <td>
                <code>--{pair.fg}</code>
              </td>
              <td>
                <code>--{pair.bg}</code>
                {pair.on && (
                  <>
                    {" over "}
                    <code>--{pair.on}</code>
                  </>
                )}
              </td>
              <td>{pair.min}:1</td>
              {themes.map((theme) => {
                const value = pairContrast(theme, pair);
                return (
                  <td
                    key={theme}
                    className={value < pair.min ? "g-fail" : "g-pass"}
                  >
                    {value.toFixed(2)} {value < pair.min ? "Below AA" : "AA"}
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
