// One composed window at the 1160 by 800 minimum size, to judge the system in context.
import {
  ChevronsUpDown,
  Ellipsis,
  FolderGit2,
  Inbox,
  MessagesSquare,
  NotebookText,
  Plus,
  Search,
  Share,
  TriangleAlert,
  WandSparkles,
} from "lucide-react";

const memories = [
  {
    title: "Release checklist for desktop builds",
    meta: "Updated 2 hours ago by Maya",
    shared: true,
  },
  {
    title: "Why the sync queue retries after sleep",
    meta: "Updated yesterday by you",
    shared: true,
  },
  {
    title: "Keychain prompts on first launch",
    meta: "Updated Dec 14 by Ravi",
    shared: false,
  },
  {
    title: "Naming rules for shared skills",
    meta: "Updated Dec 11 by Maya",
    shared: true,
  },
  {
    title: "Session handoff between two Macs when one is offline",
    meta: "Updated Dec 9 by you",
    shared: false,
  },
] as const;

export function SampleScreen() {
  return (
    <section id="sample" className="g-section">
      <h2 className="g-section__title">Sample screen</h2>
      <p className="g-muted">
        The frame and sidebar hold the content sheet. Keyboard focus rests on
        the second memory.
      </p>
      <div className="g-window" data-sample-screen>
        <nav className="th-sidebar" aria-label="Thencee">
          <div className="g-window__brand">Thencee</div>
          <div className="th-sidebar__section">
            <a className="th-sidebar__item" href="#sample" aria-current="page">
              <NotebookText />
              <span className="th-sidebar__label">Memories</span>
              <span className="th-sidebar__count">128</span>
            </a>
            <a className="th-sidebar__item" href="#sample">
              <WandSparkles />
              <span className="th-sidebar__label">Skills</span>
              <span className="th-sidebar__count">24</span>
            </a>
            <a className="th-sidebar__item" href="#sample">
              <MessagesSquare />
              <span className="th-sidebar__label">Sessions</span>
              <span className="th-badge th-badge--unread">3</span>
            </a>
            <a className="th-sidebar__item" href="#sample">
              <Inbox />
              <span className="th-sidebar__label">Inbox</span>
              <span
                className="th-badge th-badge--unread th-badge--dot"
                aria-label="Unread"
              />
            </a>
          </div>
          <div className="th-sidebar__section">
            <div className="th-sidebar__heading">Repositories</div>
            <a className="th-sidebar__item" href="#sample">
              <FolderGit2 />
              <span className="th-sidebar__label">thencee-desktop</span>
            </a>
            <a className="th-sidebar__item" href="#sample">
              <FolderGit2 />
              <span className="th-sidebar__label">thencee-dashboard</span>
            </a>
          </div>
          <div className="th-sidebar__footer">
            <button type="button" className="th-sidebar__item g-picker">
              <span className="g-avatar" aria-hidden="true">
                T
              </span>
              <span className="th-sidebar__label">Thencee desktop</span>
              <ChevronsUpDown />
            </button>
          </div>
        </nav>

        <div className="g-window__main">
          <div className="th-toolbar">
            <h3 className="th-toolbar__title">Memories</h3>
            <div className="th-segmented" role="radiogroup" aria-label="Show">
              {["All", "Mine", "Shared"].map((label, index) => (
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
            <span className="th-toolbar__spacer" />
            <label className="th-input g-toolbar-search">
              <Search />
              <input
                className="th-input__control"
                placeholder="Search memories"
                aria-label="Search memories"
              />
            </label>
            <button type="button" className="th-button th-button--primary">
              <span className="th-button__content">
                <Plus />
                New memory
              </span>
            </button>
          </div>

          <div className="g-window__banner">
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
          </div>

          <div className="g-window__panes">
            <div
              className="th-list g-window__list"
              role="listbox"
              aria-label="Memories"
            >
              {memories.map((memory, index) => (
                <div
                  key={memory.title}
                  className="th-list__item th-list__item--multiline"
                  role="option"
                  aria-selected={index === 0}
                  tabIndex={index === 0 ? 0 : -1}
                  data-force={index === 1 ? "focus" : undefined}
                >
                  <span className="th-list__title">{memory.title}</span>
                  {memory.shared ? (
                    <span className="th-badge th-badge--accent">Shared</span>
                  ) : (
                    <span />
                  )}
                  <span className="th-list__meta">{memory.meta}</span>
                </div>
              ))}
            </div>

            <article className="g-detail">
              <header className="g-detail__header">
                <h2 className="g-detail__title">
                  Release checklist for desktop builds
                </h2>
                <div className="g-detail__actions">
                  <button type="button" className="th-button">
                    <span className="th-button__content">
                      <Share />
                      Share…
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
              </header>
              <p className="g-detail__meta">
                <span className="th-badge th-badge--accent">Shared</span>
                <span>Updated 2 hours ago by Maya · Used in 6 sessions</span>
                <code>memories/release-checklist.md</code>
              </p>
              <div className="g-detail__body">
                <p>
                  Before tagging a desktop release, run the native smoke test on
                  a clean Mac and confirm the Keychain prompt appears once.
                </p>
                <p>
                  Check that memories, skills and sessions sync both ways with a
                  second Mac signed in to the same project.
                </p>
                <ol>
                  <li>Bump the version in the app and the installer.</li>
                  <li>
                    Run <code>bun run test:native-smoke</code> and attach its
                    log to the release.
                  </li>
                  <li>Share the build with the team for one day of testing.</li>
                </ol>
                <pre className="g-code">
                  <code>
                    {
                      "bun run package:local\nshasum -a 256 artifacts/Thencee-local.dmg"
                    }
                  </code>
                </pre>
              </div>
            </article>
          </div>
        </div>
      </div>
    </section>
  );
}
