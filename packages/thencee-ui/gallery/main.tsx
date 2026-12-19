import "../src/index.css";
import "./gallery.css";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  copperJob,
  defaultFocus,
  focusStyles,
  type FocusName,
  type Theme,
} from "../src/registry.js";
import { ContrastReport } from "./contrast.js";
import { Focus, focusNames, focusStyleSheet } from "./focus.js";
import { Foundations } from "./foundations.js";
import { SampleScreen } from "./sample-screen.js";
import { Shape } from "./shape.js";
import { Specimens } from "./specimens.js";
import { Surfaces } from "./surfaces.js";

type ThemeChoice = Theme | "system";
type ContrastChoice = "standard" | "more";
type Settings = {
  theme: ThemeChoice;
  contrast: ContrastChoice;
  focus: FocusName;
};

const page = globalThis.window;
const darkQuery = page.matchMedia("(prefers-color-scheme: dark)");

const focusStyle = page.document.createElement("style");
focusStyle.textContent = focusStyleSheet;
page.document.head.append(focusStyle);

/** Theme, contrast and focus style come from the URL, so a screenshot can pin each one. */
function readSettings(): Settings {
  const query = new URLSearchParams(page.location.search);
  const theme = query.get("theme");
  const focus = query.get("focus");
  return {
    theme: theme === "light" || theme === "dark" ? theme : "system",
    contrast: query.get("contrast") === "more" ? "more" : "standard",
    focus: focusNames.includes(focus as FocusName)
      ? (focus as FocusName)
      : defaultFocus,
  };
}

function apply({ theme, contrast, focus }: Settings) {
  const root = page.document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
  if (contrast === "more") root.dataset.contrast = "more";
  else delete root.dataset.contrast;
  root.dataset.focus = focus;
  const query = new URLSearchParams();
  if (theme !== "system") query.set("theme", theme);
  if (contrast === "more") query.set("contrast", contrast);
  if (focus !== defaultFocus) query.set("focus", focus);
  const search = query.toString();
  page.history.replaceState(
    null,
    "",
    `${page.location.pathname}${search ? `?${search}` : ""}${page.location.hash}`,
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
  options: readonly { value: T; label: string; title?: string }[];
  onChange: (value: T) => void;
}) {
  return (
    <div className="g-header__choice">
      <span className="g-muted">{label}</span>
      <div className="th-segmented" role="radiogroup" aria-label={label}>
        {options.map((option) => (
          <button
            key={option.value}
            type="button"
            role="radio"
            className="th-segmented__item"
            aria-checked={option.value === value}
            title={option.title}
            onClick={() => onChange(option.value)}
          >
            {option.label}
          </button>
        ))}
      </div>
    </div>
  );
}

const sections = [
  ["foundations", "Foundations"],
  ["surfaces", "Surfaces"],
  ["focus", "Focus"],
  ["shape", "Shape"],
  ["specimens", "Specimens"],
  ["sample", "Sample screen"],
  ["contrast", "Contrast"],
] as const;

function Gallery() {
  const [settings, setSettings] = useState(readSettings);
  const systemTheme = useSystemTheme();
  const theme = settings.theme === "system" ? systemTheme : settings.theme;
  useEffect(() => apply(settings), [settings]);
  const set = (change: Partial<Settings>) =>
    setSettings((current) => ({ ...current, ...change }));

  return (
    <div className="g-page">
      <header className="g-header">
        <h1 className="g-header__title">Thencee UI</h1>
        <Choice
          label="Theme"
          value={settings.theme}
          options={[
            { value: "system", label: "System" },
            { value: "light", label: "Light" },
            { value: "dark", label: "Dark" },
          ]}
          onChange={(value) => set({ theme: value })}
        />
        <Choice
          label="Contrast"
          value={settings.contrast}
          options={[
            { value: "standard", label: "Standard" },
            { value: "more", label: "More" },
          ]}
          onChange={(value) => set({ contrast: value })}
        />
        <Choice
          label="Focus"
          value={settings.focus}
          options={focusNames.map((name) => ({
            value: name,
            label: focusStyles[name].label.slice(0, 1),
            title: focusStyles[name].label,
          }))}
          onChange={(value) => set({ focus: value })}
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
            Cool greys tinted toward verdigris. Tone separates surfaces and
            shows what is a control; a line is the exception. Inter sets the
            interface, Inter Display the headings and Geist Mono the code. One
            line at control height is a pill; anything taller is rounded.
          </p>
          <p className="g-intro__copper">
            <span className="th-badge th-badge--unread th-badge--dot" />
            {copperJob}
          </p>
        </section>

        <Foundations theme={theme} />
        <Surfaces />
        <Focus />
        <Shape />
        <Specimens />
        <SampleScreen />
        <ContrastReport />
      </main>
    </div>
  );
}

apply(readSettings());
createRoot(page.document.getElementById("root")!).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
