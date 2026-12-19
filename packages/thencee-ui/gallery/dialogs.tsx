// Dialogs: the closed set of types, the content rules, the pieces they need in every state, and the app's
// real dialogs rebuilt from package classes beside their screenshots.
import "./dialogs.css";
import { ChevronRight, Copy, SlidersHorizontal } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button, Choice, type Mode, Path, StatusLine } from "./dialog-kit.js";
import { specs, type Spec } from "./dialog-specs.js";
import { addSection } from "./sections.js";
import { type Row, state, States } from "./patterns.js";

const types: readonly (readonly [string, string, string, string, string])[] = [
  [
    "Confirm",
    "Ask before an action that loses something or is hard to undo",
    "sm, 380",
    "A question title. A subject when the action targets one thing. One sentence: what is lost and for whom.",
    "Cancel, then the title’s verb. Danger only when it destroys.",
  ],
  [
    "Notice",
    "One fact to acknowledge",
    "sm, 380",
    "A statement title and at most two sentences. No body region.",
    "One verb, or Close and one verb.",
  ],
  [
    "Form",
    "Make or change one thing, including picking from a list",
    "md, 440",
    "A task title. Five controls at most, facts as a plain list, one disclosure at most. A long list scrolls inside itself.",
    "Cancel, then one primary. A second path goes in the aside.",
  ],
  [
    "Share",
    "Decide who can see something, then get the link",
    "md, 440",
    "A subject naming what is shared. Visible to, then what is included. Once created, the link as a path and the facts as a plain list.",
    "Cancel, then Create or Share. Once created: Close, then Copy link.",
  ],
  [
    "Review",
    "Read longer content, then decide",
    "lg, 640",
    "The only body that scrolls as a whole: diffs, permissions, questions.",
    "Cancel, then the decision.",
  ],
];

const rules: readonly (readonly [string, string])[] = [
  [
    "Paths and URLs",
    "One line, mono. The head truncates so the end stays visible. The full value is on hover; a path you may copy gets a Copy button. Shown once per screen.",
  ],
  [
    "Facts and decisions",
    "A fact is plain text in th-dl--plain, a muted term and no fill. A decision is a filled control. A fact you can change gets a ghost button beside it, not a field.",
  ],
  [
    "Disclosure",
    "Only for controls most people never change. The summary states their current values. The body never repeats a fact shown above it. One per dialog.",
  ],
  [
    "Actions",
    "One primary, last in the footer. Cancel, or Close when nothing can be cancelled, before it. No close button in the header: Cancel and Escape close.",
  ],
  [
    "Errors and progress",
    "The footer’s status line, one line, reserved when empty, so the dialog never changes size. A busy button keeps its width; the status line names what is happening. Field errors take the field’s message slot.",
  ],
  [
    "Length",
    "A confirm or notice says at most two sentences. A form holds five controls at most, and neither a form nor a share body scrolls. When one would, it belongs on a page or in a review.",
  ],
  [
    "Long lists",
    "th-choice--scroll shows four and a half rows and scrolls inside itself. The dialog never grows past the window.",
  ],
  [
    "Titles and names",
    "A title is one line and never holds a name the person typed. The subject does, and truncates.",
  ],
  [
    "Copy",
    "The twelve rules in copy-cuts.md, section 1. scripts/check-dialogs.ts checks every string in these frames against them.",
  ],
];

function Table({
  head,
  rows,
}: {
  head: readonly string[];
  rows: readonly (readonly string[])[];
}) {
  return (
    <table className="g-table">
      <thead>
        <tr>
          {head.map((cell) => (
            <th key={cell}>{cell}</th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row[0]}>
            {row.map((cell, index) => (
              <td key={index} className="g-wrap">
                {cell}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

const longUrl =
  "https://share.thencee.app/projects/thencee-desktop-and-service-release-coordination/sessions/7Qm2vX9kLp4RtN8sWc3yZ";

function CopyPath({ value, force }: { value: string; force?: string }) {
  return (
    <span className="th-row g-measure-sm">
      <span className="th-row__fill">
        <Path value={value} />
      </span>
      <button
        type="button"
        className="th-button th-button--ghost th-button--icon th-button--sm"
        aria-label={`Copy ${value}`}
        title={`Copy ${value}`}
        data-force={force}
      >
        <Copy />
      </button>
    </span>
  );
}

const pathRows: readonly Row[] = [
  state("Default", <CopyPath value="/Projects/thencee/private-repo" />),
  state(
    "Hover",
    "The text never changes on hover; the title tooltip shows the full value.",
  ),
  state(
    "Focus",
    <CopyPath value="/Projects/thencee/private-repo" force="focus" />,
  ),
  state(
    "Disabled",
    <span className="g-measure-sm">
      <span className="th-path" aria-disabled="true">
        <span className="th-path__head">/Projects/thencee</span>
        <span className="th-path__tail">
          <bdi>/private-repo</bdi>
        </span>
      </span>
    </span>,
  ),
  state(
    "Loading",
    <span className="th-path" aria-busy="true">
      <span className="th-skeleton" />
    </span>,
  ),
  state(
    "Error",
    <span className="g-measure-sm">
      <Path value="/Projects/thencee/missing-folder" invalid />
    </span>,
  ),
  state("Long content", <CopyPath value={longUrl} />),
];

function ChoiceSpecimen({
  force,
  disabled,
  invalid,
  long,
}: {
  force?: string;
  disabled?: boolean;
  invalid?: boolean;
  long?: boolean;
}) {
  return (
    <fieldset
      className="th-choice g-measure-sm"
      aria-invalid={invalid || undefined}
      disabled={disabled}
    >
      <legend className="th-choice__legend">
        Visible to
        <span className="th-choice__legend-meta">Expires in 7 days</span>
      </legend>
      <div className="th-choice__options">
        <label className="th-choice__item" data-force={force}>
          <input
            className="th-choice__input"
            type="radio"
            name={`choice-${force ?? ""}${disabled ? "d" : ""}${invalid ? "i" : ""}${long ? "l" : ""}`}
            defaultChecked={!invalid}
          />
          <span className="th-choice__text">
            <span className="th-choice__title">
              {long
                ? "Teammates in Thencee desktop and service release"
                : "Team"}
            </span>
            <span className="th-choice__hint">
              {long
                ? "Sign-in required, with an account in this project on this service"
                : "Sign-in required"}
            </span>
          </span>
        </label>
        <Choice
          name={`choice-${force ?? ""}${disabled ? "d" : ""}${invalid ? "i" : ""}${long ? "l" : ""}`}
          title="Anyone with the link"
          hint="No sign-in required"
        />
      </div>
    </fieldset>
  );
}

const choiceRows: readonly Row[] = [
  state("Default", <ChoiceSpecimen />),
  state("Hover", <ChoiceSpecimen force="hover" />),
  state("Focus", <ChoiceSpecimen force="focus" />),
  state(
    "Selected",
    "The first option in every specimen: a current fill and a filled dot.",
  ),
  state("Disabled", <ChoiceSpecimen disabled />),
  state(
    "Loading",
    <div className="th-choice g-measure-sm" aria-busy="true">
      <div className="th-choice__options">
        <div className="th-choice__item">
          <span className="th-choice__input" />
          <span className="th-skeleton" />
        </div>
      </div>
    </div>,
  ),
  state("Error", <ChoiceSpecimen invalid />),
  state("Long content", <ChoiceSpecimen long />),
];

function DisclosureSpecimen({
  force,
  open,
  disabled,
  long,
}: {
  force?: string;
  open?: boolean;
  disabled?: boolean;
  long?: boolean;
}) {
  return (
    <details
      className="th-disclosure g-measure-sm"
      open={open}
      aria-disabled={disabled || undefined}
    >
      <summary className="th-disclosure__summary" data-force={force}>
        <SlidersHorizontal aria-hidden="true" />
        <span className="th-disclosure__label">
          {long
            ? "Options for previews, skills and watch-only teammates"
            : "Options"}
        </span>
        <span className="th-disclosure__value">
          {long
            ? "Previews off · Skills and file paths on · 3 teammates watch only"
            : "Previews off"}
        </span>
        <ChevronRight aria-hidden="true" />
      </summary>
      <div className="th-disclosure__body">
        <div className="th-choice__options">
          <label className="th-choice__item th-choice__item--wrap">
            <span className="th-choice__text">
              <span className="th-choice__title">Include tool previews</span>
              <span className="th-choice__hint">
                Tool names always show. Previews are redacted but may include
                private code.
              </span>
            </span>
            <button
              type="button"
              role="switch"
              className="th-switch"
              aria-checked="false"
            >
              <span className="th-switch__thumb" />
            </button>
          </label>
        </div>
      </div>
    </details>
  );
}

const disclosureRows: readonly Row[] = [
  state("Default", <DisclosureSpecimen />),
  state("Hover", <DisclosureSpecimen force="hover" />),
  state("Focus", <DisclosureSpecimen force="focus" />),
  state("Pressed", <DisclosureSpecimen force="active" />),
  state("Open", <DisclosureSpecimen open />),
  state("Disabled", <DisclosureSpecimen disabled />),
  state(
    "Loading",
    "Doesn’t apply: the dialog shows the disclosure once its values are known.",
  ),
  state(
    "Error",
    "A control inside shows its own error; the summary keeps its values.",
  ),
  state("Long content", <DisclosureSpecimen long />),
];

function Footer({ mode }: { mode: "empty" | "error" | "busy" | "long" }) {
  const status =
    mode === "error"
      ? { kind: "error" as const, text: "Couldn’t create the link. Try again." }
      : mode === "long"
        ? {
            kind: "error" as const,
            text: "Couldn’t connect this repository because GitHub stopped answering while the clone was starting. Try again.",
          }
        : mode === "busy"
          ? { kind: "busy" as const, text: "Creating link…" }
          : null;
  return (
    <div className="th-dialog__footer g-footer-specimen">
      <StatusLine status={status} />
      <div className="th-dialog__actions">
        <Button disabled={mode === "busy"}>Cancel</Button>
        <Button variant="primary" busy={mode === "busy"}>
          Create link
        </Button>
      </div>
    </div>
  );
}

const footerRows: readonly Row[] = [
  state("Default", <Footer mode="empty" />),
  state("Error", <Footer mode="error" />),
  state("Loading", <Footer mode="busy" />),
  state("Long content", <Footer mode="long" />),
  state(
    "Hover, focus, pressed, disabled",
    "The buttons carry these; see Specimens. The status line is never interactive.",
  ),
];

/** Words a reader meets: tokens with a letter or digit, so “·” doesn’t count. */
export function countWords(text: string) {
  return text.split(/\s+/).filter((token) => /[\p{L}\p{N}]/u.test(token))
    .length;
}

function Compare({ spec }: { spec: Spec }) {
  const [mode, setMode] = useState<Mode>("default");
  const light = useRef<HTMLDivElement>(null);
  const [after, setAfter] = useState<number | null>(null);
  useEffect(() => {
    if (mode !== "default" || !light.current) return;
    setAfter(countWords(light.current.innerText));
  }, [mode]);
  const before = countWords(spec.before.text.join(" "));
  const modes: readonly { mode: Mode; label: string }[] = [
    { mode: "default", label: "Default" },
    { mode: "error", label: "Error" },
    { mode: "loading", label: "Loading" },
    ...(spec.extra ?? []),
  ];
  return (
    <div className="g-dialog" data-proof-dialog={spec.id}>
      <div className="g-dialog__head">
        <h3 className="g-dialog__name">{spec.name}</h3>
        <span className="th-badge">{spec.kind}</span>
        <span className="g-muted" data-words={`${before}:${after ?? ""}`}>
          {before} words before, {after ?? "…"} after
        </span>
        <div
          className="th-segmented g-dialog__modes"
          role="radiogroup"
          aria-label={`${spec.name} state`}
        >
          {modes.map((item) => (
            <button
              key={item.mode}
              type="button"
              role="radio"
              className="th-segmented__item"
              aria-checked={item.mode === mode}
              data-proof-mode={item.mode}
              onClick={() => setMode(item.mode)}
            >
              {item.label}
            </button>
          ))}
        </div>
      </div>
      <div className="g-dialog__compare">
        <figure className="g-dialog__figure">
          <figcaption className="g-specimen__title">
            Before · {spec.before.caption}
          </figcaption>
          <img
            className="g-dialog__before"
            src={`./before/${spec.before.image}.png`}
            alt={`${spec.name} before the redesign`}
          />
        </figure>
        {(["light", "dark"] as const).map((theme) => (
          <figure key={theme} className="g-dialog__figure">
            <figcaption className="g-specimen__title">
              After · {theme}
            </figcaption>
            <div
              ref={theme === "light" ? light : undefined}
              className="g-dialog-stage"
              data-theme={theme}
              data-proof-frame={`${spec.id}-${theme}`}
            >
              {spec.render(mode)}
            </div>
          </figure>
        ))}
      </div>
      <div className="g-dialog__states">
        {(["error", "loading", "long"] as const).map((item) => (
          <figure key={item} className="g-dialog__figure">
            <figcaption className="g-specimen__title">
              {item === "long"
                ? "Long content"
                : item[0].toUpperCase() + item.slice(1)}
            </figcaption>
            {item === "long" && spec.longNote ? (
              <p className="g-states__note">{spec.longNote}</p>
            ) : (
              <div
                className="g-dialog-stage"
                data-proof-static={`${spec.id}-${item}`}
              >
                {spec.render(item)}
              </div>
            )}
          </figure>
        ))}
      </div>
      <table className="g-table g-dialog__removed">
        <thead>
          <tr>
            <th>Removed</th>
            <th>What still tells the person</th>
          </tr>
        </thead>
        <tbody>
          {spec.removed.map(([gone, kept]) => (
            <tr key={gone}>
              <td className="g-wrap">{gone}</td>
              <td className="g-wrap">{kept}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {spec.behavior && (
        <p className="g-muted g-dialog__behavior">
          Behavior change: {spec.behavior}
        </p>
      )}
    </div>
  );
}

function Dialogs() {
  return (
    <section id="dialogs" className="g-section">
      <h2 className="g-section__title">Dialogs</h2>
      <p className="g-muted">
        Five types, each with fixed regions: a header that names the task and
        its subject, a body that holds the decision, and a footer with a
        reserved status line above the actions. The real dialogs below are built
        from package classes only, with their real copy.
      </p>
      <Table
        head={["Type", "Job", "Width", "Header and body", "Footer"]}
        rows={types}
      />
      <p className="g-muted">
        Not dialogs: a Settings section opened in a modal (Updates, Connections)
        belongs on its page, and an image preview is a viewer.
      </p>

      <h3 className="g-subtitle">Content rules</h3>
      <Table head={["Rule", "What it says"]} rows={rules} />

      <h3 className="g-subtitle">Path</h3>
      <States rows={pathRows} />
      <h3 className="g-subtitle">Choice list</h3>
      <States rows={choiceRows} />
      <h3 className="g-subtitle">Disclosure</h3>
      <States rows={disclosureRows} />
      <h3 className="g-subtitle">Dialog footer</h3>
      <States rows={footerRows} />

      <h3 className="g-subtitle">The app’s dialogs, before and after</h3>
      <div className="th-stack th-stack--gap-8">
        {specs.map((spec) => (
          <Compare key={spec.id} spec={spec} />
        ))}
      </div>
    </section>
  );
}

addSection({ id: "dialogs", label: "Dialogs", Section: Dialogs });
