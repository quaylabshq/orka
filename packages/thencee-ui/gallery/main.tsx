import "../src/index.css";
import "./gallery.css";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { copperJob, type Theme } from "../src/registry.js";
import { ContrastReport } from "./contrast.js";
import { Foundations } from "./foundations.js";
import { SampleScreen } from "./sample-screen.js";
import { Shape } from "./shape.js";
import { Specimens } from "./specimens.js";
import { Surfaces } from "./surfaces.js";

type ThemeChoice = Theme | "system";

const page = globalThis.window;
const darkQuery = page.matchMedia("(prefers-color-scheme: dark)");

function readTheme(): ThemeChoice {
  const theme = new URLSearchParams(page.location.search).get("theme");
  return theme === "light" || theme === "dark" ? theme : "system";
}

function apply(theme: ThemeChoice) {
  const root = page.document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
  page.history.replaceState(
    null,
    "",
    theme === "system" ? page.location.pathname : `?theme=${theme}`,
  );
}

function useSystemTheme(): Theme {
  const [dark, setDark] = useState(darkQuery.matches);
  useEffect(() => {
    const update = () => setDark(darkQuery.matches);
    darkQuery.addEventListener("change", update);
    return () => darkQuery.removeEventListener("change", update);
  }, []);
  return dark ? "dark" : "light";
}

function Choice<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="th-segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          className="th-segmented__item"
          aria-checked={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

const sections = [
  ["foundations", "Foundations"],
  ["surfaces", "Surfaces"],
  ["shape", "Shape"],
  ["specimens", "Specimens"],
  ["sample", "Sample screen"],
  ["contrast", "Contrast"],
] as const;

function Gallery() {
  const [choice, setChoice] = useState(readTheme);
  const systemTheme = useSystemTheme();
  const theme = choice === "system" ? systemTheme : choice;
  useEffect(() => apply(choice), [choice]);

  return (
    <div className="g-page">
      <header className="g-header">
        <h1 className="g-header__title">Thencee UI</h1>
        <Choice
          label="Theme"
          value={choice}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          onChange={setChoice}
        />
        <nav className="g-header__nav" aria-label="Sections">
          {sections.map(([id, label]) => (
            <a key={id} href={`#${id}`}>
              {label}
            </a>
          ))}
        </nav>
      </header>

      <main className="g-main">
        <section className="g-intro" aria-label="About">
          <p className="g-intro__rationale">
            Cool greys tinted toward verdigris, soft hairlines and a quiet focus
            ring. Inter sets the interface, Inter Display the headings and Geist
            Mono the code. One line at control height is a pill; anything taller
            is rounded.
          </p>
          <p className="g-intro__copper">
            <span className="th-badge th-badge--unread th-badge--dot" />
            {copperJob}
          </p>
        </section>

        <Foundations theme={theme} />
        <Surfaces />
        <Shape />
        <Specimens />
        <SampleScreen />
        <ContrastReport />
      </main>
    </div>
  );
}

apply(readTheme());
createRoot(page.document.getElementById("root")!).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
