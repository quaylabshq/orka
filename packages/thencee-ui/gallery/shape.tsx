// The shape rule side by side: one line at control height is a pill, anything taller is rounded.
import { Ellipsis, Plus, Search, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { MemoryMenu } from "./specimens.js";

const rows = [
  {
    title: "Release checklist for desktop builds",
    meta: "Updated 2 hours ago by Maya",
    shared: true,
  },
  {
    title: "Keychain prompts on first launch",
    meta: "Updated Dec 14 by Ravi",
    shared: false,
  },
] as const;

/** The same two rows, once as one-line pills and once with a meta line as blocks. */
function Rows({ multiline }: { multiline: boolean }) {
  return (
    <div
      className="th-list g-shape__list"
      role="listbox"
      aria-label={multiline ? "Two lines" : "One line"}
    >
      {rows.map(({ title, meta, shared }, index) => (
        <div
          key={title}
          className={`th-list__item${multiline ? " th-list__item--multiline" : ""}`}
          role="option"
          aria-selected={index === 0}
        >
          <span className="th-list__title">{title}</span>
          {shared ? (
            <span className="th-badge th-badge--accent">Shared</span>
          ) : (
            <span />
          )}
          {multiline && <span className="th-list__meta">{meta}</span>}
        </div>
      ))}
    </div>
  );
}

function Pair({
  label,
  pill,
  block,
}: {
  label: string;
  pill: ReactNode;
  block: ReactNode;
}) {
  return (
    <tr>
      <th scope="row">{label}</th>
      <td>{pill}</td>
      <td>{block}</td>
    </tr>
  );
}

export function Shape() {
  return (
    <section id="shape" className="g-section">
      <h2 className="g-section__title">Shape</h2>
      <p className="g-muted">
        A shape takes its radius from what it is. One line at control height is
        a pill. Anything taller, or holding content, is rounded, and a pill
        inside it keeps its own shape.
      </p>
      <table className="g-matrix g-shape">
        <thead>
          <tr>
            <th aria-label="Element" />
            <th>Pill, --radius-control, one line at control height</th>
            <th>Rounded, --radius-block, taller or holding content</th>
          </tr>
        </thead>
        <tbody>
          <Pair
            label="List row"
            pill={<Rows multiline={false} />}
            block={<Rows multiline />}
          />
          <Pair
            label="Field"
            pill={
              <label className="th-input">
                <Search />
                <input
                  className="th-input__control"
                  placeholder="Search memories"
                  aria-label="Search memories"
                />
              </label>
            }
            block={
              <textarea
                className="th-textarea"
                aria-label="Note"
                defaultValue="Run the native smoke test before tagging, and attach its log to the release."
              />
            }
          />
          <Pair
            label="Action"
            pill={
              <div className="g-inline">
                <button type="button" className="th-button">
                  <span className="th-button__content">Retry</span>
                </button>
                <button type="button" className="th-button th-button--primary">
                  <span className="th-button__content">
                    <Plus />
                    New memory
                  </span>
                </button>
                <button
                  type="button"
                  className="th-button th-button--ghost th-button--icon"
                  aria-label="More actions"
                >
                  <Ellipsis />
                </button>
              </div>
            }
            block={
              <div className="th-banner-slot">
                <div className="th-banner th-banner--warning" role="status">
                  <TriangleAlert />
                  <span className="th-banner__text">
                    Sync paused on this Mac.
                  </span>
                  <div className="th-banner__actions">
                    <button type="button" className="th-button th-button--sm">
                      <span className="th-button__content">Retry</span>
                    </button>
                  </div>
                </div>
              </div>
            }
          />
          <tr>
            <th scope="row">Menu</th>
            <td colSpan={2}>
              <div className="g-shape__nested">
                <MemoryMenu />
                <p className="g-muted">
                  A rounded container around pill items. The menu’s --radius-lg
                  is the items’ half height plus its 4px padding, so the corners
                  stay concentric.
                </p>
              </div>
            </td>
          </tr>
        </tbody>
      </table>
    </section>
  );
}
