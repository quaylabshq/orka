// Patterns the Memories screen needs, each in every state. Interaction states are forced with data-force.
import "./layout.css";
import { Ellipsis, FolderOpen, SquarePen, User } from "lucide-react";
import type { ReactNode } from "react";
import {
  Avatar,
  longPath,
  longTitle,
  MemoryFacts,
  MemoryProperties,
  people,
  ReleaseChecklist,
} from "./memory-content.js";
import { addSection } from "./sections.js";

export type Row = readonly [string, ReactNode];

/** One state: its specimen, or a string saying why the state doesn’t apply. */
export const state = (name: string, specimen: ReactNode): Row => [
  name,
  specimen,
];

export function States({ rows }: { rows: readonly Row[] }) {
  return (
    <div className="g-states">
      {rows.map(([name, specimen]) => (
        <div key={name} className="g-states__row">
          <div className="g-states__name">{name}</div>
          <div className="g-states__specimen">
            {typeof specimen === "string" ? (
              <span className="g-states__note">{specimen}</span>
            ) : (
              specimen
            )}
          </div>
        </div>
      ))}
    </div>
  );
}

const force = (state?: string) => (state ? { "data-force": state } : {});

function Header({
  title = "Release checklist for desktop builds",
  meta,
  actions = true,
  state,
  busy,
}: {
  title?: string;
  meta?: string;
  actions?: boolean;
  state?: "hover" | "focus" | "active" | "disabled";
  busy?: boolean;
}) {
  return (
    <header className="th-page-header">
      <div className="th-page-header__text">
        <h4 className="th-page-header__title" title={busy ? undefined : title}>
          {busy ? <span className="th-skeleton" /> : title}
        </h4>
        {(meta || busy) && (
          <p className="th-page-header__meta">
            {busy ? <span className="th-skeleton" /> : meta}
          </p>
        )}
      </div>
      {actions && (
        <div className="th-page-header__actions">
          <button
            type="button"
            className="th-button"
            disabled={busy || state === "disabled"}
            {...force(state === "disabled" ? undefined : state)}
          >
            <span className="th-button__content">
              <SquarePen />
              Open in editor
            </span>
          </button>
          <button
            type="button"
            className="th-button th-button--ghost th-button--icon"
            aria-label="More actions"
            disabled={busy || state === "disabled"}
          >
            <Ellipsis />
          </button>
        </div>
      )}
    </header>
  );
}

const headerRows: readonly Row[] = [
  state("Default", <Header />),
  state("With meta", <Header meta="thencee-desktop · Updated 2 hours ago" />),
  state("Hover", <Header state="hover" />),
  state("Focus", <Header state="focus" />),
  state("Pressed", <Header state="active" />),
  state("Disabled", <Header state="disabled" />),
  state("Selected", "Doesn’t apply: a header is never selected."),
  state("Loading", <Header busy />),
  state("Empty", <Header title="MEMORY.md" actions={false} />),
  state(
    "Error",
    "Doesn’t change: a load error takes the page’s banner slot and the header stays.",
  ),
  state(
    "Long content",
    <Header title={longTitle} meta={`${longPath} · Updated 2 hours ago`} />,
  ),
];

const factRows: readonly Row[] = [
  state("Default", <MemoryFacts />),
  state("Hover", <MemoryFacts pathState={{ "data-force": "hover" }} />),
  state("Focus", <MemoryFacts pathState={{ "data-force": "focus" }} />),
  state("Pressed", <MemoryFacts pathState={{ "data-force": "active" }} />),
  state("Disabled", <MemoryFacts pathState={{ disabled: true }} />),
  state(
    "Current",
    <MemoryFacts
      pathState={{ "aria-expanded": "true", "aria-haspopup": "menu" }}
    />,
  ),
  state(
    "Loading",
    <div className="th-facts" aria-busy="true">
      <span className="th-facts__item">
        <span className="th-avatar" aria-busy="true" />
        <span className="th-skeleton" />
      </span>
      <span className="th-facts__item">
        <span className="th-skeleton" />
      </span>
    </div>,
  ),
  state(
    "Empty",
    <div className="g-measure">
      <div className="th-facts" />
    </div>,
  ),
  state(
    "Error",
    <div className="th-facts">
      <span className="th-facts__item">
        <span className="th-avatar" aria-hidden="true">
          Y
        </span>
        <span className="th-facts__text">You</span>
      </span>
      <button
        type="button"
        className="th-facts__item th-facts__item--danger"
        title="Find the file again"
      >
        <FolderOpen aria-hidden="true" />
        <span className="th-facts__text">Missing on this Mac</span>
      </button>
    </div>,
  ),
  state(
    "Long content",
    <MemoryFacts
      person={{ name: "Margarethe Vandersloot-Okonkwo", initials: "MV" }}
      updated="Updated December 12 at 11:42 PM"
      path={longPath}
    />,
  ),
];

const avatarRows: readonly Row[] = [
  state(
    "Default",
    <div className="th-row th-row--gap-3">
      <Avatar person={people.maya} />
      <Avatar person={people.ravi} />
      <Avatar person={people.you} />
    </div>,
  ),
  state(
    "Hover, focus, pressed",
    "Don’t apply: an avatar never acts on its own. The row or button around it carries these states.",
  ),
  state(
    "Disabled",
    "Doesn’t apply on its own; it dims with a disabled row or button around it.",
  ),
  state(
    "Selected",
    <div className="th-list g-focus__list" role="listbox" aria-label="Rows">
      {[false, true].map((selected) => (
        <div
          key={String(selected)}
          className="th-list__item"
          role="option"
          aria-selected={selected}
          {...force(selected ? undefined : "hover")}
        >
          <span className="th-list__title">
            {selected ? "On a selected row" : "On a hovered row"}
          </span>
          <Avatar person={people.ravi} />
        </div>
      ))}
    </div>,
  ),
  state("Loading", <span className="th-avatar" aria-busy="true" />),
  state(
    "Empty",
    <span className="th-avatar" role="img" aria-label="Unknown person">
      <User />
    </span>,
  ),
  state(
    "Error",
    "Same as empty: a person Thencee can’t identify shows the icon.",
  ),
  state(
    "Long content",
    <Avatar
      person={{ name: "Margarethe Vandersloot-Okonkwo", initials: "MV" }}
    />,
  ),
];

function Properties({
  rows,
  busy,
}: {
  rows: readonly (readonly [string, string])[];
  busy?: boolean;
}) {
  return (
    <dl className="th-dl" aria-busy={busy || undefined}>
      {rows.map(([term, value]) => (
        <div key={term}>
          <dt className="th-dl__term" title={term}>
            <code>{term}</code>
          </dt>
          <dd className="th-dl__value">
            {busy ? <span className="th-skeleton" /> : value}
          </dd>
        </div>
      ))}
    </dl>
  );
}

const dlRows: readonly Row[] = [
  state("Default", <MemoryProperties />),
  state(
    "Hover, focus, pressed, disabled, selected",
    "Don’t apply: a definition list only shows values.",
  ),
  state(
    "Loading",
    <Properties
      busy
      rows={[
        ["name", ""],
        ["description", ""],
        ["type", ""],
      ]}
    />,
  ),
  state(
    "Empty",
    <Properties
      rows={[
        ["name", "release-checklist"],
        ["description", '""'],
      ]}
    />,
  ),
  state(
    "Error",
    "Doesn’t render: front matter the reader can’t parse stays in the document as text.",
  ),
  state(
    "Long content",
    <Properties
      rows={[
        ["metadata.release.checklist.steps[12].owner", "Maya"],
        [
          "source",
          "https://thencee.com/releases/0.3.52/logs/native-smoke-test-on-a-clean-mac.txt",
        ],
        [
          "description",
          "Steps to run before tagging a desktop release, including signing, notarization, the native smoke test on a clean Mac and a sync check with a second Mac.",
        ],
      ]}
    />,
  ),
];

function ProseLink({ state }: { state: string }) {
  return (
    <div className="th-prose">
      <p>
        Signing steps live in the{" "}
        <a
          href="#patterns"
          {...(state === "disabled"
            ? { "aria-disabled": "true" }
            : force(state === "default" ? undefined : state))}
        >
          release runbook
        </a>
        .
      </p>
    </div>
  );
}

const proseRows: readonly Row[] = [
  state("Default", <ReleaseChecklist />),
  state("Hover", <ProseLink state="hover" />),
  state(
    "Focus",
    <div className="th-stack th-stack--gap-3">
      <ProseLink state="focus" />
      <div className="th-prose">
        <pre data-force="focus">
          <code>bun run test:native-smoke</code>
        </pre>
      </div>
    </div>,
  ),
  state("Pressed", <ProseLink state="active" />),
  state("Disabled", <ProseLink state="disabled" />),
  state(
    "Selected",
    "Doesn’t apply: selected text takes the system highlight. Task boxes are read-only.",
  ),
  state(
    "Loading",
    <div className="th-prose" aria-busy="true">
      {Array.from({ length: 6 }, (_, index) => (
        <span key={index} className="th-skeleton" />
      ))}
    </div>,
  ),
  state(
    "Empty",
    "An empty file renders nothing; the header and facts above it stay.",
  ),
  state(
    "Error",
    "Doesn’t render: a file that fails to load shows its error in the banner slot.",
  ),
  state("Long content", <ReleaseChecklist long />),
];

function Patterns() {
  return (
    <section id="patterns" className="g-section">
      <h2 className="g-section__title">Patterns</h2>
      <p className="g-muted">
        What the Memories list and detail need beyond the existing components,
        each in every state. A state that doesn’t apply says why.
      </p>

      <h3 className="g-subtitle">Page header</h3>
      <States rows={headerRows} />

      <h3 className="g-subtitle">Facts</h3>
      <p className="g-muted">
        Static facts are plain text. The path is a button, so it sits on a
        filled pill.
      </p>
      <States rows={factRows} />

      <h3 className="g-subtitle">Avatar</h3>
      <States rows={avatarRows} />

      <h3 className="g-subtitle">Definition list</h3>
      <States rows={dlRows} />

      <h3 className="g-subtitle">Prose</h3>
      <States rows={proseRows} />
    </section>
  );
}

addSection({ id: "patterns", label: "Patterns", Section: Patterns });
