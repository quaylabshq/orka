// Sample Memories content shared by the pattern specimens and the proof frame.
import { Clock, FolderOpen, Laptop, Users } from "lucide-react";

export type Person = { name: string; initials: string };
export type Status = {
  label: string;
  tone?: "warning" | "danger" | "info";
};
export type Memory = {
  title: string;
  repository: string;
  updated: string;
  person: Person;
  status?: Status;
};

export const people = {
  maya: { name: "Maya", initials: "M" },
  ravi: { name: "Ravi", initials: "R" },
  dana: { name: "Dana", initials: "D" },
  you: { name: "You", initials: "Y" },
} satisfies Record<string, Person>;

/** Exactly 120 characters, for the long-content state. */
export const longTitle =
  "Why the sync queue retries uploads after the Mac wakes from sleep, and what Thencee shows while it waits for the network";

export const longPath =
  "thencee-desktop/apps/mac/src-tauri/resources/memories/release-checklist-for-desktop-builds-signed-and-notarized-before-tagging.md";

const titles = [
  "Release checklist for desktop builds",
  "AGENTS.md",
  "CLAUDE.md",
  "Why the sync queue retries after sleep",
  "Keychain prompts on first launch",
  "Naming rules for shared skills",
  "Session handoff between two Macs",
  "MEMORY.md",
  "Figma token sync and theming",
  "Native smoke test on a clean Mac",
  "Sharded pull request checks",
  "Release notes voice",
  "How reviews reach the owner",
  "Offline edits and conflict copies",
  "Project folder discovery rules",
  "Signing and notarization steps",
  "When to save as Only me",
  "Inbox message threading",
  "Plugin authorization flow",
  "Sidebar counts and unread dots",
  "Search ranking for memories",
  "Archive and restore a project",
  "Error copy for upload failures",
  "Menu bar window behavior",
  "Background sync budget",
  "Repository connection prompts",
  "Plan files and their reviews",
  "Live session catch-up",
  "Database migration checklist",
  "Server snapshot updates",
  "Desktop update channel",
  "Onboarding sharing step",
  "Access requests from consumers",
  "Copy link formats",
  "Markdown rendering rules",
  "Mermaid diagrams in memories",
  "Settings at the minimum window size",
  "Toast or banner",
  "Crash reports and logs",
  "Focus ring on selected rows",
];
const repositories = ["thencee-desktop", "thencee-api", "thencee-dashboard"];
const times = [
  "40m ago",
  "2h ago",
  "5h ago",
  "1d ago",
  "2d ago",
  "3d ago",
  "5d ago",
  "Dec 12",
];
const team = [people.maya, people.you, people.ravi, people.dana];
const statuses: Record<number, Status> = {
  1: { label: "Needs review", tone: "warning" },
  4: { label: "Local edits", tone: "info" },
  6: { label: "Conflict", tone: "danger" },
  9: { label: "Upload failed", tone: "danger" },
  12: { label: "Waiting to sync" },
};

export const memories: readonly Memory[] = titles.map((title, index) => ({
  title,
  repository: repositories[index % repositories.length],
  updated: times[Math.min(Math.floor(index / 2), times.length - 1)],
  person: team[index % team.length],
  status: statuses[index],
}));

export function StatusBadge({ status }: { status: Status }) {
  return (
    <span className="th-badge">
      {status.tone && (
        <span
          className={`th-badge th-badge--dot th-badge--${status.tone}`}
          aria-hidden="true"
        />
      )}
      {status.label}
    </span>
  );
}

export function Avatar({ person }: { person: Person }) {
  return (
    <span
      className="th-avatar"
      title={person.name}
      aria-label={person.name}
      role="img"
    >
      {person.initials}
    </span>
  );
}

/** The facts under a memory's title: who, when, where it is shared, and its path, which reveals the file. */
export function MemoryFacts({
  person = people.maya,
  updated = "Updated 2 hours ago",
  shared = true,
  path = "thencee-desktop/docs/release-checklist.md",
  pathState,
}: {
  person?: Person;
  updated?: string;
  shared?: boolean;
  path?: string;
  pathState?: Record<string, string | boolean>;
}) {
  return (
    <div className="th-facts">
      <span className="th-facts__item">
        <span className="th-avatar" aria-hidden="true">
          {person.initials}
        </span>
        <span className="th-facts__text">{person.name}</span>
      </span>
      <span className="th-facts__item">
        <Clock aria-hidden="true" />
        <span className="th-facts__text">{updated}</span>
      </span>
      <span className="th-facts__item">
        {shared ? <Users aria-hidden="true" /> : <Laptop aria-hidden="true" />}
        <span className="th-facts__text">
          {shared ? "Shared with team" : "Only on this Mac"}
        </span>
      </span>
      <button
        type="button"
        className="th-facts__item"
        title={`Show ${path} in Finder`}
        {...pathState}
      >
        <FolderOpen aria-hidden="true" />
        <span className="th-facts__text th-facts__path">{path}</span>
      </button>
    </div>
  );
}

export function MemoryProperties() {
  return (
    <dl className="th-dl" aria-label="Properties">
      <div>
        <dt className="th-dl__term">
          <code>name</code>
        </dt>
        <dd className="th-dl__value">release-checklist</dd>
      </div>
      <div>
        <dt className="th-dl__term">
          <code>description</code>
        </dt>
        <dd className="th-dl__value">
          Steps to run before tagging a desktop release
        </dd>
      </div>
      <div>
        <dt className="th-dl__term">
          <code>type</code>
        </dt>
        <dd className="th-dl__value">project</dd>
      </div>
    </dl>
  );
}

/** A realistic memory, as the Markdown renderer would emit it. */
export function ReleaseChecklist({ long = false }: { long?: boolean }) {
  return (
    <div className="th-prose">
      <p>
        Run this before tagging any desktop release. It takes about 20 minutes
        on a clean Mac.
      </p>
      <h2>Before tagging</h2>
      <ol>
        <li>
          Bump the version in <code>apps/mac/package.json</code> and{" "}
          <code>tauri.conf.json</code>.
        </li>
        <li>
          Run <code>bun run test:native-smoke</code> and attach its log to the
          release.
        </li>
        <li>Confirm the Keychain prompt appears once on first launch.</li>
      </ol>
      <h2>Sync check</h2>
      <ul>
        <li>Sign in on a second Mac with the same project.</li>
        <li>
          Edit a memory on one Mac and confirm it arrives on the other within a
          minute.
          <ul>
            <li>Shared memories arrive first.</li>
            <li>Only me copies never leave the Mac.</li>
          </ul>
        </li>
      </ul>
      <ul>
        <li>
          <input type="checkbox" defaultChecked disabled aria-label="Done" />
          Shared skills sync both ways
        </li>
        <li>
          <input type="checkbox" disabled aria-label="Not done" />
          Session handoff resumes on the second Mac
        </li>
      </ul>
      <blockquote>
        <p>
          If the smoke test stops at Keychain, delete the test item in Keychain
          Access and run it again.
        </p>
      </blockquote>
      <figure className="th-prose__code">
        <figcaption className="th-prose__code-header">
          <span>bash</span>
          <button
            type="button"
            className="th-button th-button--ghost th-button--sm"
          >
            <span className="th-button__content">Copy</span>
          </button>
        </figcaption>
        <pre>
          <code>
            {long
              ? "bun run package:local --target universal-apple-darwin --bundles dmg --config src-tauri/tauri.release.conf.json --verbose\nshasum -a 256 artifacts/Thencee-local.dmg"
              : "bun run package:local\nshasum -a 256 artifacts/Thencee-local.dmg"}
          </code>
        </pre>
      </figure>
      <table>
        <thead>
          <tr>
            <th>Check</th>
            <th>Owner</th>
            <th>Time</th>
            {long && <th>Notes</th>}
          </tr>
        </thead>
        <tbody>
          <tr>
            <td>Native smoke test</td>
            <td>Ravi</td>
            <td>8 min</td>
            {long && (
              <td>
                Run on a Mac that has never had Thencee installed, signed in to
                a fresh account
              </td>
            )}
          </tr>
          <tr>
            <td>Sync both ways</td>
            <td>Maya</td>
            <td>5 min</td>
            {long && <td>Use two Macs on different networks</td>}
          </tr>
        </tbody>
      </table>
      <p>
        Signing steps live in the <a href="#proof">release runbook</a>.
        {long && (
          <>
            {" "}
            The full log from the last run is at{" "}
            https://thencee.com/releases/0.3.52/logs/native-smoke-test-on-a-clean-mac-signed-in-to-a-fresh-account.txt
            and stays there for 30 days.
          </>
        )}
      </p>
      <hr />
      <p>Last reviewed after the 0.3.52 release.</p>
    </div>
  );
}
