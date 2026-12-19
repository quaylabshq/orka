// Layout pieces and the spacing each one owns.
import "./layout.css";
import { Info, NotebookText, Search } from "lucide-react";
import type { ReactNode } from "react";
import { longTitle, memories, ReleaseChecklist } from "./memory-content.js";
import { addSection } from "./sections.js";

const ownership: readonly (readonly [string, string, string])[] = [
  [
    "th-app",
    "Sidebar width, the sheet's inset, and the title bar inset at the top of the sidebar",
    "Padding inside the content region",
  ],
  [
    "th-page",
    "Header height, banner slot height and its inset, body scrolling",
    "Body padding; the piece that fills the body sets its own inset",
  ],
  [
    "th-split",
    "List width, independent scrolling of both panes",
    "Pane padding; the list and the reading column inset themselves",
  ],
  [
    "th-stack, th-row",
    "The gap between their children",
    "Padding, and any margin on a child",
  ],
  [
    "th-reading",
    "Measure, centering, the inset around it, the gap between its blocks",
    "Spacing inside a block",
  ],
  ["th-prose", "Rhythm between Markdown elements", "Anything outside itself"],
];

const states: readonly (readonly [string, string, string, string])[] = [
  [
    "th-app",
    "Not interactive; its children carry hover, pressed, disabled and current",
    "Regions keep their size while children load, empty or fail",
    "Sidebar never widens; the content region clips",
  ],
  [
    "th-page",
    "Body shows the focus ring when it scrolls by keyboard",
    "Errors take the reserved banner slot",
    "The banner truncates in its slot; the body scrolls",
  ],
  [
    "th-split",
    "Each pane shows the focus ring when it scrolls by keyboard",
    "A pane holds a skeleton, an empty state or nothing",
    "40 rows scroll in the list pane only",
  ],
  [
    "th-stack, th-row",
    "Not interactive",
    "Hold skeletons at the size of their content",
    "th-row__fill truncates; th-row--wrap wraps",
  ],
  [
    "th-reading",
    "Not interactive; links and code blocks inside take focus",
    "Holds skeleton lines",
    "Long words break; wide code and tables scroll in their own box",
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
    <table className="g-table g-ownership">
      <thead>
        <tr>
          {head.map((cell) => (
            <th key={cell}>{cell}</th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map(([piece, ...cells]) => (
          <tr key={piece}>
            <td>
              <code>{piece}</code>
            </td>
            {cells.map((cell) => (
              <td key={cell} className="g-wrap">
                {cell}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Specimen({ title, children }: { title: string; children: ReactNode }) {
  return (
    <figure className="g-specimen">
      <figcaption className="g-specimen__title">{title}</figcaption>
      {children}
    </figure>
  );
}

function MiniSidebar() {
  return (
    <nav className="th-sidebar" aria-label="Specimen">
      <div className="th-sidebar__section">
        <a className="th-sidebar__item" href="#layout" aria-current="page">
          <NotebookText />
          <span className="th-sidebar__label">Memories</span>
        </a>
      </div>
    </nav>
  );
}

function MiniToolbar() {
  return (
    <div className="th-toolbar">
      <label className="th-input">
        <Search />
        <input
          className="th-input__control"
          placeholder="Search memories"
          aria-label="Search memories"
        />
      </label>
    </div>
  );
}

function MiniRows({ count }: { count: number }) {
  return (
    <div className="th-list" role="listbox" aria-label="Memories">
      {memories.slice(0, count).map((memory, index) => (
        <div
          key={memory.title}
          className="th-list__item"
          role="option"
          aria-selected={index === 0}
        >
          <span className="th-list__title">
            {index + 1}. {memory.title}
          </span>
        </div>
      ))}
    </div>
  );
}

function Frame({ banner, focus }: { banner?: boolean; focus?: boolean }) {
  return (
    <div className="g-proof g-proof--specimen">
      <div className="th-app">
        <div className="th-app__sidebar g-region" data-region="Sidebar region">
          <MiniSidebar />
        </div>
        <div className="th-app__content">
          <div className="th-page">
            <div className="th-page__header g-region" data-region="Header slot">
              <MiniToolbar />
            </div>
            <div className="th-page__banner g-region" data-region="Banner slot">
              {banner && (
                <div className="th-banner" role="status">
                  <Info />
                  <span className="th-banner__text">
                    3 new memories from Maya are ready to review.
                  </span>
                </div>
              )}
            </div>
            <div className="th-page__body">
              <div className="th-split">
                <div
                  className="th-split__list g-region"
                  data-region="List pane"
                >
                  <MiniRows count={40} />
                </div>
                <div
                  className={`th-split__detail${focus ? "" : " g-region"}`}
                  data-region="Detail pane"
                  {...(focus ? { "data-force": "focus" } : {})}
                >
                  <div className="th-reading">
                    <ReleaseChecklist />
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

const gaps = ["1", "2", "3", "4", "6", "8"] as const;

function Layout() {
  return (
    <section id="layout" className="g-section">
      <h2 className="g-section__title">Layout</h2>
      <p className="g-muted">
        Layout owns spacing. Regions have fixed sizes, a stack or row sets the
        gap between its children, and nothing sets an outer margin, so pieces
        compose without extra space.
      </p>
      <Table head={["Piece", "Owns", "Never sets"]} rows={ownership} />

      <h3 className="g-subtitle">App frame, page and split</h3>
      <div className="th-stack th-stack--gap-6">
        <Specimen title="Banner slot reserved and empty; 40 rows scroll in the list pane">
          <Frame />
        </Specimen>
        <Specimen title="Banner showing; every other region stays put">
          <Frame banner />
        </Specimen>
        <Specimen title="Focus: a pane scrolled by keyboard">
          <Frame focus />
        </Specimen>
      </div>

      <h3 className="g-subtitle">States</h3>
      <Table
        head={["Piece", "Interaction", "Loading, empty, error", "Long content"]}
        rows={states}
      />

      <h3 className="g-subtitle">Stack</h3>
      <div className="g-pair">
        <Specimen title="Gap modifiers: 1, 2, 3, 4 (default), 6, 8">
          <div className="th-row th-row--start th-row--gap-6">
            {gaps.map((gap) => (
              <div
                key={gap}
                className={`th-stack${gap === "4" ? "" : ` th-stack--gap-${gap}`}`}
              >
                <span className="g-box">{gap}</span>
                <span className="g-box">{gap}</span>
                <span className="g-box">{gap}</span>
              </div>
            ))}
          </div>
        </Specimen>
        <Specimen title="Alignment: stretch (default), start, center, end">
          <div className="th-row th-row--start th-row--gap-6">
            {["", "start", "center", "end"].map((align) => (
              <div
                key={align}
                className={`th-stack th-stack--gap-2 g-col${align ? ` th-stack--${align}` : ""}`}
              >
                <span className="g-box">{align || "stretch"}</span>
                <span className="g-box">Wider block</span>
              </div>
            ))}
          </div>
        </Specimen>
      </div>

      <h3 className="g-subtitle">Row</h3>
      <div className="g-pair">
        <Specimen title="Gap modifiers: 1, 2 (default), 3, 4, 6">
          <div className="th-stack th-stack--gap-3">
            {["1", "2", "3", "4", "6"].map((gap) => (
              <div
                key={gap}
                className={`th-row${gap === "2" ? "" : ` th-row--gap-${gap}`}`}
              >
                <span className="g-box">{gap}</span>
                <span className="g-box">{gap}</span>
                <span className="g-box">{gap}</span>
              </div>
            ))}
          </div>
        </Specimen>
        <Specimen title="Alignment: center (default), start, baseline; between">
          <div className="th-stack th-stack--gap-3">
            {["", "start", "baseline"].map((align) => (
              <div
                key={align}
                className={`th-row${align ? ` th-row--${align}` : ""}`}
              >
                <span className="g-box g-box--tall">{align || "center"}</span>
                <span className="g-box">Short</span>
              </div>
            ))}
            <div className="th-row th-row--between">
              <span className="g-box">between</span>
              <span className="g-box">end</span>
            </div>
          </div>
        </Specimen>
        <Specimen title="Long content: th-row__fill truncates, actions keep their size">
          <div className="th-row">
            <span className="g-box g-box--text th-row__fill" title={longTitle}>
              {longTitle}
            </span>
            <span className="g-box">Action</span>
          </div>
        </Specimen>
        <Specimen title="th-row--wrap: the same gap between lines">
          <div className="th-row th-row--wrap">
            {memories.slice(0, 9).map((memory) => (
              <span key={memory.title} className="g-box">
                {memory.repository}
              </span>
            ))}
          </div>
        </Specimen>
      </div>

      <h3 className="g-subtitle">Reading column</h3>
      <p className="g-muted">
        The dashed line is the measure. The column centers in a wide region and
        owns the inset around it.
      </p>
      <div className="g-island">
        <div className="th-reading g-measure">
          <ReleaseChecklist />
        </div>
      </div>
    </section>
  );
}

addSection({ id: "layout", label: "Layout", Section: Layout });
