import "../src/index.css";
import "./gallery.css";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  copperJob,
  directions,
  radiusValue,
  type Direction,
  type Theme,
} from "../src/registry.js";
import { ContrastReport } from "./contrast.js";
import { Foundations } from "./foundations.js";
import { SampleScreen } from "./sample-screen.js";
import { Specimens } from "./specimens.js";

type ThemeChoice = Theme | "system";
type View = { direction: Direction; theme: ThemeChoice };

const page = globalThis.window;
const defaultDirection = directions.find(({ id }) => id === "d")!;

function dialSummary({
  dials: { density, radius, borders, focus, motion },
}: Direction): readonly (readonly [string, string])[] {
  const contrast = borders.contrast.every((k) => k === 1)
    ? ""
    : `, ${borders.contrast.map((k) => `${k * 100}%`).join("/")} contrast`;
  return [
    [
      "Density",
      `${density.name}, controls ${density.controlSm}/${density.controlMd}/${density.controlLg}px`,
    ],
    [
      "Radius",
      `${radius.name}, controls ${radiusValue(radius, radius.roles.control)}, menus ${radius.lg}px, dialogs ${radius.xl}px`,
    ],
    ["Borders", `${borders.name}${contrast}`],
    ["Focus", `${focus.name}, ${focus.width}px ring, ${focus.offset}px gap`],
    ["Motion", `${motion.name}, ${motion.base}ms`],
  ];
}

const darkQuery = page.matchMedia("(prefers-color-scheme: dark)");

function readUrl(): View {
  const params = new URLSearchParams(page.location.search);
  const theme = params.get("theme");
  return {
    direction:
      directions.find(({ id }) => id === params.get("direction")) ??
      defaultDirection,
    theme: theme === "light" || theme === "dark" ? theme : "system",
  };
}

function apply({ direction, theme }: View) {
  const root = page.document.documentElement;
  root.dataset.direction = direction.id;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
  const params = new URLSearchParams({ direction: direction.id });
  if (theme !== "system") params.set("theme", theme);
  page.history.replaceState(null, "", `?${params}`);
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
  ["specimens", "Specimens"],
  ["sample", "Sample screen"],
  ["contrast", "Contrast"],
] as const;

function Gallery() {
  const [view, setView] = useState(readUrl);
  const systemTheme = useSystemTheme();
  const theme = view.theme === "system" ? systemTheme : view.theme;
  const { direction } = view;
  useEffect(() => apply(view), [view]);

  return (
    <div className="g-page">
      <header className="g-header">
        <strong className="g-header__title">Thencee UI</strong>
        <Choice
          label="Direction"
          value={direction.id}
          options={directions.map(({ id, name }) => ({
            value: id,
            label: `${id.toUpperCase()} ${name}`,
          }))}
          onChange={(id) =>
            setView({
              ...view,
              direction: directions.find((item) => item.id === id) ?? direction,
            })
          }
        />
        <Choice
          label="Theme"
          value={view.theme}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          onChange={(choice) => setView({ ...view, theme: choice })}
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
        <section className="g-intro" aria-labelledby="direction-name">
          <h1 id="direction-name" className="g-intro__name">
            {direction.id.toUpperCase()}. {direction.name}
          </h1>
          <p className="g-intro__rationale">{direction.rationale}</p>
          <dl className="g-dials">
            {dialSummary(direction).map(([label, value]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
          <p className="g-intro__copper">
            <span className="th-badge th-badge--unread th-badge--dot" />
            {copperJob}
          </p>
        </section>

        <Foundations direction={direction} theme={theme} />
        <Specimens direction={direction} theme={theme} />
        <SampleScreen />
        <ContrastReport />
      </main>
    </div>
  );
}

apply(readUrl());
createRoot(page.document.getElementById("root")!).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
