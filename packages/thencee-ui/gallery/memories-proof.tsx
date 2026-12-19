// The Memories list and detail assembled from package classes only: no gallery class and no inline
// style inside a frame. scripts/check-proof.ts measures these frames.
import "./layout.css";
import {
  ChevronsUpDown,
  CircleAlert,
  Ellipsis,
  FolderGit2,
  House,
  Inbox,
  ListChecks,
  ListFilter,
  MessagesSquare,
  NotebookText,
  Search,
  SquarePen,
  TriangleAlert,
  WandSparkles,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import {
  Avatar,
  longPath,
  longTitle,
  MemoryFacts,
  MemoryProperties,
  memories,
  ReleaseChecklist,
  StatusBadge,
  type Memory,
} from "./memory-content.js";
import { addSection } from "./sections.js";

type State = "default" | "banner" | "loading" | "empty" | "error" | "long";
type Size = "min" | "large";

const longRows: readonly Memory[] = [
  { ...memories[3], title: longTitle },
  {
    ...memories[8],
    title:
      "release-checklist-for-desktop-builds-signed-and-notarized-before-tagging.md",
  },
  ...memories.slice(2),
];

function Sidebar({ state }: { state: State }) {
  const count =
    state === "loading" || state === "empty" || state === "error"
      ? undefined
      : state === "long"
        ? "1,240"
        : "14";
  return (
    <nav className="th-sidebar" aria-label="Thencee">
      <div className="th-sidebar__section">
        <a className="th-sidebar__item" href="#proof">
          <House />
          <span className="th-sidebar__label">Home</span>
        </a>
        <a className="th-sidebar__item" href="#proof">
          <Inbox />
          <span className="th-sidebar__label">Inbox</span>
          <span
            className="th-badge th-badge--unread th-badge--dot"
            aria-label="Unread"
          />
        </a>
        <a className="th-sidebar__item" href="#proof" aria-current="page">
          <NotebookText />
          <span className="th-sidebar__label">Memories</span>
          {count && <span className="th-sidebar__count">{count}</span>}
        </a>
        <a className="th-sidebar__item" href="#proof">
          <WandSparkles />
          <span className="th-sidebar__label">Skills</span>
          <span className="th-sidebar__count">24</span>
        </a>
        <a className="th-sidebar__item" href="#proof">
          <MessagesSquare />
          <span className="th-sidebar__label">Sessions</span>
          <span className="th-badge th-badge--unread">3</span>
        </a>
        <a className="th-sidebar__item" href="#proof">
          <ListChecks />
          <span className="th-sidebar__label">Plans</span>
        </a>
      </div>
      <div className="th-sidebar__footer">
        <button type="button" className="th-sidebar__item">
          <FolderGit2 />
          <span className="th-sidebar__label">
            {state === "long"
              ? "Thencee desktop and the shared release tooling"
              : "Thencee desktop"}
          </span>
          <ChevronsUpDown />
        </button>
      </div>
    </nav>
  );
}

function Toolbars({ state }: { state: State }) {
  const idle = state === "loading" || state === "empty" || state === "error";
  return (
    <div className="th-page__header th-split">
      <div className="th-toolbar">
        <label className="th-input">
          <Search />
          <input
            className="th-input__control"
            placeholder="Search memories"
            aria-label="Search memories"
            disabled={idle}
          />
        </label>
        <button
          type="button"
          className="th-button th-button--ghost th-button--icon"
          aria-label="Filter and sort"
          disabled={idle}
        >
          <ListFilter />
        </button>
      </div>
      <div className="th-toolbar">
        <div
          className="th-segmented"
          role="radiogroup"
          aria-label="Show as"
          aria-disabled={idle || undefined}
        >
          {["Formatted", "Markdown"].map((label, index) => (
            <button
              key={label}
              type="button"
              role="radio"
              className="th-segmented__item"
              aria-checked={index === 0}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

function Banner({ state }: { state: State }) {
  if (state === "error")
    return (
      <div className="th-banner th-banner--danger" role="alert">
        <CircleAlert />
        <span className="th-banner__text">
          Couldn’t check this Mac for memories.
        </span>
        <div className="th-banner__actions">
          <button
            type="button"
            className="th-button th-button--ghost th-button--sm"
          >
            <span className="th-button__content">Details</span>
          </button>
          <button type="button" className="th-button th-button--sm">
            <span className="th-button__content">Try again</span>
          </button>
        </div>
      </div>
    );
  return (
    <div className="th-banner th-banner--warning" role="status">
      <TriangleAlert />
      <span className="th-banner__text">
        {state === "long"
          ? "Sync paused on this Mac because the project folder moved. 12 memories are waiting to upload and will go out when Thencee finds the folder again."
          : "Sync paused on this Mac. 3 memories are waiting to upload."}
      </span>
      <div className="th-banner__actions">
        <button type="button" className="th-button th-button--sm">
          <span className="th-button__content">Retry</span>
        </button>
      </div>
    </div>
  );
}

function Rows({ rows }: { rows: readonly Memory[] }) {
  return (
    <div className="th-list" role="listbox" aria-label="Memories">
      {rows.map((memory, index) => (
        <div
          key={memory.title}
          className="th-list__item th-list__item--multiline"
          role="option"
          aria-selected={index === 0}
          tabIndex={index === 0 ? 0 : -1}
        >
          <span className="th-list__title" title={memory.title}>
            {memory.title}
          </span>
          <span className="th-row th-row--gap-1">
            {memory.status && <StatusBadge status={memory.status} />}
            <Avatar person={memory.person} />
          </span>
          <span className="th-list__meta">
            {memory.repository} · {memory.updated}
          </span>
        </div>
      ))}
    </div>
  );
}

function LoadingRows() {
  return (
    <div className="th-list" aria-busy="true" aria-label="Loading memories">
      {Array.from({ length: 13 }, (_, index) => (
        <div
          key={index}
          className="th-list__item th-list__item--multiline"
          aria-hidden="true"
        >
          <span className="th-list__title">
            <span className="th-skeleton" />
          </span>
          <span className="th-avatar" aria-busy="true" />
        </div>
      ))}
    </div>
  );
}

function DetailHeader({ title, busy }: { title: string; busy?: boolean }) {
  return (
    <header className="th-page-header">
      <div className="th-page-header__text">
        <h2 className="th-page-header__title" title={busy ? undefined : title}>
          {busy ? <span className="th-skeleton" /> : title}
        </h2>
      </div>
      <div className="th-page-header__actions">
        <button type="button" className="th-button" disabled={busy}>
          <span className="th-button__content">
            <SquarePen />
            Open in editor
          </span>
        </button>
        <button
          type="button"
          className="th-button th-button--ghost th-button--icon"
          aria-label="More actions"
          disabled={busy}
        >
          <Ellipsis />
        </button>
      </div>
    </header>
  );
}

function Detail({ state }: { state: State }) {
  if (state === "empty" || state === "error") return null;
  if (state === "loading")
    return (
      <article className="th-reading" aria-busy="true" aria-label="Loading">
        <div className="th-stack th-stack--gap-2">
          <DetailHeader title="" busy />
          <div className="th-facts" aria-hidden="true">
            <span className="th-facts__item">
              <span className="th-avatar" aria-busy="true" />
              <span className="th-skeleton" />
            </span>
            <span className="th-facts__item">
              <span className="th-skeleton" />
            </span>
          </div>
        </div>
        <div className="th-prose" aria-hidden="true">
          {Array.from({ length: 7 }, (_, index) => (
            <span key={index} className="th-skeleton" />
          ))}
        </div>
      </article>
    );
  const long = state === "long";
  return (
    <article className="th-reading">
      <div className="th-stack th-stack--gap-2">
        <DetailHeader
          title={long ? longTitle : "Release checklist for desktop builds"}
        />
        <MemoryFacts {...(long ? { path: longPath } : {})} />
      </div>
      <MemoryProperties />
      <ReleaseChecklist long={long} />
    </article>
  );
}

function List({ state }: { state: State }) {
  if (state === "loading") return <LoadingRows />;
  if (state === "error") return null;
  if (state === "empty")
    return (
      <div className="th-empty">
        <NotebookText />
        <h3 className="th-empty__title">No memories yet</h3>
        <p className="th-empty__description">
          Thencee finds AGENTS.md, CLAUDE.md and other memory files in connected
          folders.
        </p>
        <button type="button" className="th-button th-button--primary">
          <span className="th-button__content">
            <FolderGit2 />
            Connect folder
          </span>
        </button>
      </div>
    );
  return <Rows rows={state === "long" ? longRows : memories.slice(0, 14)} />;
}

export function MemoriesScreen({
  state,
  banner,
}: {
  state: State;
  banner: boolean;
}) {
  return (
    <div className="th-app">
      <div className="th-app__sidebar">
        <Sidebar state={state} />
      </div>
      <div className="th-app__content">
        <div className="th-page">
          <Toolbars state={state} />
          <div className="th-page__banner">
            {banner && <Banner state={state} />}
          </div>
          <div className="th-page__body">
            <div className="th-split">
              <div className="th-split__list">
                <List state={state} />
              </div>
              <div className="th-split__detail">
                <Detail state={state} />
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function Frame({
  id,
  size,
  children,
}: {
  id: string;
  size: Size;
  children: ReactNode;
}) {
  return (
    <div className="g-proof-scroll">
      <div className={`g-proof g-proof--${size}`} data-proof={id}>
        {children}
      </div>
    </div>
  );
}

function BannerToggle() {
  const [shown, setShown] = useState(true);
  return (
    <>
      <div className="g-inline">
        <button
          type="button"
          role="switch"
          className="th-switch"
          aria-checked={shown}
          aria-label="Show banner"
          data-state={shown ? "checked" : "unchecked"}
          data-proof-toggle
          onClick={() => setShown(!shown)}
        >
          <span className="th-switch__thumb" />
        </button>
        <span>Show the banner. Nothing else in the frame moves.</span>
      </div>
      <Frame id="banner-min" size="min">
        <MemoriesScreen state="default" banner={shown} />
      </Frame>
    </>
  );
}

const frames: readonly {
  id: string;
  title: string;
  state: State;
  size: Size;
  note?: string;
}[] = [
  {
    id: "default-min",
    title: "Default, 1160 × 800",
    state: "default",
    size: "min",
  },
  {
    id: "loading-min",
    title: "Loading, 1160 × 800",
    state: "loading",
    size: "min",
    note: "Skeletons hold the size of what they stand in for.",
  },
  {
    id: "empty-min",
    title: "Empty, 1160 × 800",
    state: "empty",
    size: "min",
    note: "The toolbars stay, disabled, so nothing jumps when the first memory arrives.",
  },
  {
    id: "error-min",
    title: "Error, 1160 × 800",
    state: "error",
    size: "min",
    note: "The error takes the reserved banner slot.",
  },
  {
    id: "long-min",
    title: "Long content, 1160 × 800",
    state: "long",
    size: "min",
    note: "A 120-character title, a long unbroken path, 40 rows, a long banner, a wide table and a long code line.",
  },
  {
    id: "default-large",
    title: "Default, 1600 × 1000",
    state: "default",
    size: "large",
  },
  {
    id: "long-large",
    title: "Long content, 1600 × 1000",
    state: "long",
    size: "large",
  },
];

function Proof() {
  return (
    <section id="proof" className="g-section">
      <h2 className="g-section__title">Memories proof</h2>
      <p className="g-muted">
        The Memories list and detail built from package classes only. Inside
        each frame there is no gallery class and no inline style.
      </p>

      <h3 className="g-subtitle">Banner showing and hidden, 1160 × 800</h3>
      <BannerToggle />

      {frames.map(({ id, title, state, size, note }) => (
        <div key={id}>
          <h3 className="g-subtitle">{title}</h3>
          {note && <p className="g-muted">{note}</p>}
          <Frame id={id} size={size}>
            <MemoriesScreen
              state={state}
              banner={state === "error" || state === "long"}
            />
          </Frame>
        </div>
      ))}
    </section>
  );
}

addSection({ id: "proof", label: "Memories proof", Section: Proof });
