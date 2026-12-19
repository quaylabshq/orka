// Static markup on the package classes. States come from the same attributes
// real components set, plus data-force for hover, pressed and focus.
import {
  ChevronsUpDown,
  CircleAlert,
  CircleCheck,
  Copy,
  Ellipsis,
  Info,
  LoaderCircle,
  MessagesSquare,
  NotebookText,
  Pencil,
  Plus,
  Search,
  Share,
  Trash2,
  TriangleAlert,
  WandSparkles,
  X,
} from "lucide-react";
import type { ReactNode } from "react";
import type { Direction, Theme } from "../src/registry.js";

type ButtonState =
  "default" | "hover" | "focus" | "active" | "disabled" | "loading";
const buttonStates: readonly ButtonState[] = [
  "default",
  "hover",
  "focus",
  "active",
  "disabled",
  "loading",
];
const stateLabel: Record<string, string> = {
  default: "Default",
  hover: "Hover",
  focus: "Focus",
  active: "Pressed",
  disabled: "Disabled",
  loading: "Loading",
  error: "Error",
};

const force = (state: string) =>
  state === "hover" || state === "focus" || state === "active"
    ? { "data-force": state }
    : {};

function Button({
  variant,
  state,
  icon,
}: {
  variant: string;
  state: ButtonState;
  icon?: boolean;
}) {
  return (
    <button
      type="button"
      className={[
        "th-button",
        variant && `th-button--${variant}`,
        icon && "th-button--icon",
      ]
        .filter(Boolean)
        .join(" ")}
      disabled={state === "disabled"}
      aria-busy={state === "loading" || undefined}
      aria-label={icon ? "More actions" : undefined}
      {...force(state)}
    >
      <span className="th-button__content">
        {icon ? <Ellipsis /> : variant === "danger" ? "Delete" : "Share"}
      </span>
      <span className="th-button__spinner">
        <LoaderCircle className="th-spinner" />
      </span>
    </button>
  );
}

function Matrix<State extends string>({
  columns,
  rows,
}: {
  columns: readonly State[];
  rows: readonly (readonly [string, (state: State) => ReactNode])[];
}) {
  return (
    <table className="g-matrix">
      <thead>
        <tr>
          <th aria-label="Variant" />
          {columns.map((column) => (
            <th key={column}>{stateLabel[column]}</th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map(([label, render]) => (
          <tr key={label}>
            <th scope="row">{label}</th>
            {columns.map((column) => (
              <td key={column}>{render(column)}</td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

const fieldStates = ["default", "focus", "error", "disabled"] as const;
const invalid = (state: string) =>
  state === "error" ? { "aria-invalid": true as const } : {};

function TextField({ state }: { state: string }) {
  return (
    <div className="th-field">
      <label className="th-field__label" htmlFor={`title-${state}`}>
        Title
      </label>
      <input
        id={`title-${state}`}
        className="th-input"
        defaultValue={state === "default" ? "" : "Release checklist"}
        placeholder="Name this memory"
        disabled={state === "disabled"}
        {...invalid(state)}
        {...force(state)}
      />
      <span className="th-field__message">
        {state === "error" ? "A memory with this title already exists." : ""}
      </span>
    </div>
  );
}

function SearchField({ state }: { state: string }) {
  return (
    <div className="th-field">
      <label className="th-input" {...force(state)}>
        <Search />
        <input
          className="th-input__control"
          placeholder="Search memories"
          aria-label="Search memories"
          disabled={state === "disabled"}
          {...invalid(state)}
        />
      </label>
      <span className="th-field__message">
        {state === "error" ? "Search is unavailable offline." : ""}
      </span>
    </div>
  );
}

function TextArea({ state }: { state: string }) {
  return (
    <div className="th-field">
      <label className="th-field__label" htmlFor={`note-${state}`}>
        Note
      </label>
      <textarea
        id={`note-${state}`}
        className="th-textarea"
        placeholder="What should teammates know?"
        defaultValue={
          state === "default" ? "" : "Run the native smoke test before tagging."
        }
        disabled={state === "disabled"}
        {...invalid(state)}
        {...force(state)}
      />
      <span className="th-field__message">
        {state === "error" ? "Keep notes under 2,000 characters." : ""}
      </span>
    </div>
  );
}

function SelectTrigger({ state }: { state: string }) {
  return (
    <div className="th-field">
      <span className="th-field__label">Share with</span>
      <button
        type="button"
        className="th-select"
        aria-haspopup="listbox"
        disabled={state === "disabled"}
        data-placeholder={state === "default" ? "" : undefined}
        {...invalid(state)}
        {...force(state)}
      >
        <span className="th-select__value">
          {state === "default" ? "Choose a project" : "Thencee desktop"}
        </span>
        <ChevronsUpDown />
      </button>
      <span className="th-field__message">
        {state === "error" ? "Choose a project to share with." : ""}
      </span>
    </div>
  );
}

function SwitchField({ state }: { state: string }) {
  const checked = state === "focus" || state === "disabled";
  return (
    <div className="g-inline">
      <button
        type="button"
        role="switch"
        className="th-switch"
        aria-checked={checked}
        aria-label="Sync sessions"
        data-state={checked ? "checked" : "unchecked"}
        disabled={state === "disabled"}
        {...invalid(state)}
        {...force(state)}
      >
        <span className="th-switch__thumb" />
      </button>
      <span>Sync sessions</span>
    </div>
  );
}

function Segmented({ state }: { state: string }) {
  return (
    <div
      className="th-segmented"
      role="radiogroup"
      aria-label="Filter"
      aria-disabled={state === "disabled" || undefined}
      {...invalid(state)}
    >
      {["All", "Mine", "Shared"].map((label, index) => (
        <button
          key={label}
          type="button"
          role="radio"
          className="th-segmented__item"
          aria-checked={index === 0}
          {...(index === 1 ? force(state) : {})}
        >
          {label}
        </button>
      ))}
    </div>
  );
}

const buttonRows: readonly (readonly [
  string,
  (state: ButtonState) => ReactNode,
])[] = [
  ["Primary", (state) => <Button variant="primary" state={state} />],
  ["Secondary", (state) => <Button variant="" state={state} />],
  ["Ghost", (state) => <Button variant="ghost" state={state} />],
  ["Danger", (state) => <Button variant="danger" state={state} />],
  ["Icon, ghost", (state) => <Button variant="ghost" icon state={state} />],
  ["Icon", (state) => <Button variant="" icon state={state} />],
];

const inputRows: readonly (readonly [string, (state: string) => ReactNode])[] =
  [
    ["Text field", (state) => <TextField state={state} />],
    ["Search field", (state) => <SearchField state={state} />],
    ["Textarea", (state) => <TextArea state={state} />],
    ["Select", (state) => <SelectTrigger state={state} />],
    ["Switch", (state) => <SwitchField state={state} />],
    ["Segmented", (state) => <Segmented state={state} />],
  ];

const tableRows: readonly {
  label: string;
  attributes: Record<string, string | number | boolean>;
}[] = [
  { label: "Default", attributes: {} },
  { label: "Hover", attributes: { "data-force": "hover" } },
  { label: "Selected", attributes: { "aria-selected": true } },
  { label: "Focus", attributes: { "data-force": "focus", tabIndex: 0 } },
];

function Specimen({ title, children }: { title: string; children: ReactNode }) {
  return (
    <figure className="g-specimen">
      <figcaption className="g-specimen__title">{title}</figcaption>
      {children}
    </figure>
  );
}

/** One of each focus target, so the ring can be judged on neutral, selected and filled surfaces. */
function FocusSet() {
  return (
    <div className="g-focus">
      <div className="g-inline">
        <button type="button" className="th-button" data-force="focus">
          <span className="th-button__content">Share…</span>
        </button>
        <button
          type="button"
          className="th-button th-button--primary"
          data-force="focus"
        >
          <span className="th-button__content">
            <Plus />
            New memory
          </span>
        </button>
      </div>
      <label className="th-input" data-force="focus">
        <Search />
        <input
          className="th-input__control"
          placeholder="Search memories"
          aria-label="Search memories"
          tabIndex={-1}
        />
      </label>
      <div className="th-list g-focus__list" role="listbox" aria-label="Focus">
        {["Focused row", "Focused selected row"].map((title, index) => (
          <div
            key={title}
            className="th-list__item"
            role="option"
            aria-selected={index === 1}
            data-force="focus"
          >
            <span className="th-list__title">{title}</span>
            <span />
            <span className="th-list__meta">Updated 2 hours ago by Maya</span>
          </div>
        ))}
      </div>
      <nav className="th-sidebar g-sidebar-specimen" aria-label="Focus">
        <div className="th-sidebar__section">
          <a className="th-sidebar__item" href="#focus" data-force="focus">
            <NotebookText />
            <span className="th-sidebar__label">Focused item</span>
          </a>
          <a
            className="th-sidebar__item"
            href="#focus"
            aria-current="page"
            data-force="focus"
          >
            <NotebookText />
            <span className="th-sidebar__label">Focused current item</span>
            <span className="th-sidebar__count">128</span>
          </a>
        </div>
      </nav>
    </div>
  );
}

export function Specimens({
  direction,
  theme,
}: {
  direction: Direction;
  theme: Theme;
}) {
  return (
    <section id="specimens" className="g-section">
      <h2 className="g-section__title">Specimens</h2>
      <p className="g-muted">
        Package component classes in every state. Hover, pressed and focus are
        forced with data-force so all states show at once.
      </p>

      <h3 id="focus" className="g-subtitle">
        Focus
      </h3>
      <p className="g-muted">
        Keyboard focus on a button, a field, a list row and a sidebar item,
        beside Crisp for comparison.
      </p>
      <div className="g-grid">
        <Specimen
          title={`${direction.id.toUpperCase()} ${direction.name}, ${direction.dials.focus.width}px ring, ${direction.dials.focus.offset}px gap`}
        >
          <div className="g-island">
            <FocusSet />
          </div>
        </Specimen>
        <Specimen title="C Crisp, 2px ring, 2px gap">
          <div className="g-island" data-direction="c" data-theme={theme}>
            <FocusSet />
          </div>
        </Specimen>
      </div>

      <h3 className="g-subtitle">Buttons</h3>
      <Matrix columns={buttonStates} rows={buttonRows} />

      <h3 className="g-subtitle">Inputs</h3>
      <Matrix columns={fieldStates} rows={inputRows} />

      <h3 className="g-subtitle">Overlays</h3>
      <div className="g-grid">
        <Specimen title="Menu">
          <div className="th-menu" role="menu" aria-label="Memory actions">
            <div className="th-menu__heading">Memory</div>
            <div className="th-menu__item" role="menuitem" tabIndex={-1}>
              <Pencil />
              <span className="th-menu__label">Rename…</span>
              <span className="th-menu__shortcut">⌘R</span>
            </div>
            <div
              className="th-menu__item"
              role="menuitem"
              tabIndex={-1}
              data-highlighted=""
            >
              <Copy />
              <span className="th-menu__label">Copy link</span>
              <span className="th-menu__shortcut">⇧⌘C</span>
            </div>
            <div
              className="th-menu__item"
              role="menuitem"
              tabIndex={-1}
              aria-disabled="true"
              data-disabled=""
            >
              <Share />
              <span className="th-menu__label">Share with team…</span>
            </div>
            <hr className="th-menu__separator" />
            <div
              className="th-menu__item th-menu__item--danger"
              role="menuitem"
              tabIndex={-1}
            >
              <Trash2 />
              <span className="th-menu__label">Delete memory…</span>
            </div>
          </div>
        </Specimen>

        <Specimen title="Tooltip">
          <div className="g-inline">
            <button
              type="button"
              className="th-button th-button--ghost th-button--icon"
              aria-label="New memory"
              data-force="hover"
            >
              <Plus />
            </button>
            <div className="th-tooltip" role="tooltip">
              New memory
              <span className="th-tooltip__shortcut">⌘N</span>
            </div>
          </div>
        </Specimen>

        <Specimen title="Toast">
          <div className="th-toast th-toast--success g-toast" role="status">
            <CircleCheck />
            <div>
              <div className="th-toast__title">Shared with Thencee desktop</div>
              <div className="th-toast__description">
                Teammates see it the next time they sync.
              </div>
            </div>
            <div className="th-toast__actions">
              <button
                type="button"
                className="th-button th-button--ghost th-button--icon th-button--sm"
                aria-label="Dismiss"
              >
                <X />
              </button>
            </div>
          </div>
        </Specimen>

        <Specimen title="Dialog">
          <div className="g-stage">
            <div className="th-dialog-overlay" />
            <div
              className="th-dialog"
              role="dialog"
              aria-modal="true"
              aria-labelledby="dialog-title"
            >
              <div className="th-dialog__header">
                <h4 id="dialog-title" className="th-dialog__title">
                  Delete this memory?
                </h4>
                <p className="th-dialog__description">
                  Teammates lose it on their next sync. You can’t undo this.
                </p>
              </div>
              <div className="th-dialog__body">
                <span className="th-badge">Release checklist</span>
              </div>
              <div className="th-dialog__footer">
                <button type="button" className="th-button">
                  <span className="th-button__content">Cancel</span>
                </button>
                <button type="button" className="th-button th-button--danger">
                  <span className="th-button__content">Delete</span>
                </button>
              </div>
            </div>
          </div>
        </Specimen>
      </div>

      <h3 className="g-subtitle">Banner slot</h3>
      <p className="g-muted">
        The slot keeps its height when empty, so a banner never moves content.
      </p>
      <div className="g-stack">
        <div
          className="th-banner-slot g-reserved"
          aria-label="Empty banner slot"
        />
        <div className="th-banner-slot">
          <div className="th-banner" role="status">
            <Info />
            <span className="th-banner__text">
              3 new memories from Maya are ready to review.
            </span>
            <div className="th-banner__actions">
              <button
                type="button"
                className="th-button th-button--ghost th-button--sm"
              >
                <span className="th-button__content">Review</span>
              </button>
            </div>
          </div>
        </div>
        <div className="th-banner-slot">
          <div className="th-banner th-banner--warning" role="status">
            <TriangleAlert />
            <span className="th-banner__text">
              Sync paused on this Mac. 3 memories are waiting to upload.
            </span>
            <div className="th-banner__actions">
              <button type="button" className="th-button th-button--sm">
                <span className="th-button__content">Retry</span>
              </button>
            </div>
          </div>
        </div>
        <div className="th-banner-slot">
          <div className="th-banner th-banner--danger" role="alert">
            <CircleAlert />
            <span className="th-banner__text">
              Thencee can’t reach the cloud. Your changes are saved on this Mac
              and will upload when the connection returns. This sentence runs
              long on purpose so you can see the banner truncate in its slot
              instead of growing taller.
            </span>
            <div className="th-banner__actions">
              <button type="button" className="th-button th-button--sm">
                <span className="th-button__content">Details</span>
              </button>
              <button
                type="button"
                className="th-button th-button--ghost th-button--icon th-button--sm"
                aria-label="Dismiss"
              >
                <X />
              </button>
            </div>
          </div>
        </div>
      </div>

      <div className="g-grid">
        <Specimen title="Empty state">
          <div className="th-empty">
            <WandSparkles />
            <h4 className="th-empty__title">No skills yet</h4>
            <p className="th-empty__description">
              Skills you save from a session appear here for the whole team.
            </p>
            <button type="button" className="th-button th-button--primary">
              <span className="th-button__content">
                <Plus />
                New skill
              </span>
            </button>
          </div>
        </Specimen>

        <Specimen title="Loading state">
          <div className="g-loading" aria-busy="true">
            <div className="g-inline g-muted">
              <LoaderCircle className="th-spinner" />
              Loading sessions…
            </div>
            {[0.7, 0.5, 0.62].map((width) => (
              <div key={width} className="g-loading__row">
                <span
                  className="th-skeleton"
                  style={{ width: `${width * 100}%` }}
                />
                <span
                  className="th-skeleton"
                  style={{ width: `${width * 60}%` }}
                />
              </div>
            ))}
          </div>
        </Specimen>
      </div>

      <h3 className="g-subtitle">Table rows</h3>
      <div className="g-frame g-frame--table">
        <table className="th-table">
          <colgroup>
            <col />
            <col className="g-col-type" />
            <col className="g-col-date" />
          </colgroup>
          <thead>
            <tr>
              <th className="th-table__head">Name</th>
              <th className="th-table__head">Type</th>
              <th className="th-table__head">Updated</th>
            </tr>
          </thead>
          <tbody>
            {tableRows.map(({ label, attributes }) => (
              <tr key={label} className="th-table__row" {...attributes}>
                <td className="th-table__cell">
                  {label} · Release checklist for desktop builds
                </td>
                <td className="th-table__cell th-table__cell--muted">Skill</td>
                <td className="th-table__cell th-table__cell--muted">Today</td>
              </tr>
            ))}
            <tr className="th-table__row">
              <td
                className="th-table__cell"
                title="Long text · How the sync queue retries uploads after the Mac wakes from sleep and the network comes back"
              >
                Long text · How the sync queue retries uploads after the Mac
                wakes from sleep and the network comes back
              </td>
              <td className="th-table__cell th-table__cell--muted">Memory</td>
              <td className="th-table__cell th-table__cell--muted">Dec 12</td>
            </tr>
          </tbody>
        </table>
      </div>

      <div className="g-grid">
        <Specimen title="Toolbar">
          <div className="g-frame">
            <div className="th-toolbar">
              <h4 className="th-toolbar__title">Sessions</h4>
              <span className="th-toolbar__spacer" />
              <label className="th-input g-toolbar-search">
                <Search />
                <input
                  className="th-input__control"
                  placeholder="Search"
                  aria-label="Search sessions"
                />
              </label>
              <span className="th-toolbar__divider" />
              <button
                type="button"
                className="th-button th-button--ghost th-button--icon"
                aria-label="More actions"
              >
                <Ellipsis />
              </button>
              <button type="button" className="th-button th-button--primary">
                <span className="th-button__content">Share…</span>
              </button>
            </div>
          </div>
        </Specimen>

        <Specimen title="Sidebar items">
          <nav className="th-sidebar g-sidebar-specimen" aria-label="Library">
            <div className="th-sidebar__section">
              <a className="th-sidebar__item" href="#specimens">
                <NotebookText />
                <span className="th-sidebar__label">Default</span>
              </a>
              <a
                className="th-sidebar__item"
                href="#specimens"
                data-force="hover"
              >
                <NotebookText />
                <span className="th-sidebar__label">Hover</span>
              </a>
              <a
                className="th-sidebar__item"
                href="#specimens"
                data-force="focus"
              >
                <NotebookText />
                <span className="th-sidebar__label">Focus</span>
              </a>
              <a
                className="th-sidebar__item"
                href="#specimens"
                aria-current="page"
              >
                <NotebookText />
                <span className="th-sidebar__label">Current</span>
                <span className="th-sidebar__count">128</span>
              </a>
              <a className="th-sidebar__item" href="#specimens">
                <MessagesSquare />
                <span className="th-sidebar__label">Unread from teammates</span>
                <span className="th-badge th-badge--unread">3</span>
              </a>
              <a
                className="th-sidebar__item"
                href="#specimens"
                aria-disabled="true"
              >
                <NotebookText />
                <span className="th-sidebar__label">Disabled</span>
              </a>
            </div>
          </nav>
        </Specimen>
      </div>
    </section>
  );
}
