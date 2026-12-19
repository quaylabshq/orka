import type React from "react";
import type { ProjectResource } from "../../types.js";
import { Button } from "../ui/button.js";
import { groupSkillCopies } from "./resource-catalog.js";
import "./library-tabs.css";

export type LibraryKind = ProjectResource["kind"];

export const libraryTabs: readonly { kind: LibraryKind; label: string }[] = [
  { kind: "memory", label: "Memories" },
  { kind: "skill", label: "Skills" },
  { kind: "session", label: "Sessions" },
  { kind: "plan", label: "Plans" },
];

export const libraryPanelId = "library-panel";
export const libraryTabId = (kind: LibraryKind) => `library-tab-${kind}`;

export function isLibraryKind(page: string): page is LibraryKind {
  return libraryTabs.some((tab) => tab.kind === page);
}

/** Items per tab. Skill copies count once; a kind still loading has no count. */
export function libraryCounts(
  resources: readonly ProjectResource[],
  projectId: string,
  pending: readonly LibraryKind[],
): Partial<Record<LibraryKind, number>> {
  const counts: Partial<Record<LibraryKind, number>> = {};
  const skills: ProjectResource[] = [];
  for (const item of resources) {
    if (item.projectId !== projectId || item.deleted) continue;
    if (item.kind === "skill") skills.push(item);
    else counts[item.kind] = (counts[item.kind] ?? 0) + 1;
  }
  counts.skill = groupSkillCopies(skills).length;
  for (const { kind } of libraryTabs) {
    if (pending.includes(kind)) delete counts[kind];
    else counts[kind] ??= 0;
  }
  return counts;
}

// Each tab's list remounts with its own toolbar, and this switch with it, so
// the tab chosen from the keyboard takes focus when it mounts.
let focusOnMount: LibraryKind | null = null;

/** The Library's tab switch. Arrow keys move between tabs and select them. */
export function LibraryTabs({
  kind,
  counts,
  onSelect,
}: {
  kind: LibraryKind;
  counts: Partial<Record<LibraryKind, number>>;
  onSelect: (kind: LibraryKind) => void;
}) {
  const move = (event: React.KeyboardEvent, index: number) => {
    const last = libraryTabs.length - 1;
    const next =
      event.key === "ArrowRight"
        ? index === last
          ? 0
          : index + 1
        : event.key === "ArrowLeft"
          ? index === 0
            ? last
            : index - 1
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? last
              : undefined;
    if (next === undefined) return;
    event.preventDefault();
    const target = libraryTabs[next].kind;
    if (target === kind) return;
    focusOnMount = target;
    onSelect(target);
  };
  return (
    <div
      className="segmented-control library-tabs"
      role="tablist"
      aria-label="Library"
    >
      {libraryTabs.map((tab, index) => (
        <Button
          key={tab.kind}
          ref={(element) => {
            if (element && focusOnMount === tab.kind) {
              focusOnMount = null;
              element.focus();
            }
          }}
          id={libraryTabId(tab.kind)}
          role="tab"
          aria-selected={tab.kind === kind}
          aria-controls={libraryPanelId}
          tabIndex={tab.kind === kind ? 0 : -1}
          size="sm"
          variant="tertiary"
          className="segmented-control-option"
          onClick={() => onSelect(tab.kind)}
          onKeyDown={(event) => move(event, index)}
        >
          {tab.label}
          {counts[tab.kind] !== undefined && (
            <span className="library-tab-count">{counts[tab.kind]}</span>
          )}
        </Button>
      ))}
    </div>
  );
}
