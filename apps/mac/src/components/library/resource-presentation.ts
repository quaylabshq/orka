import type { ProjectResource } from "../../types.js";

const untitled: Record<ProjectResource["kind"], string> = {
  session: "Untitled session",
  skill: "Untitled skill",
  memory: "Untitled memory",
  plan: "Untitled plan",
};

export const untitledTitle = (kind: ProjectResource["kind"]) => untitled[kind];

export const displayText = (value: string) =>
  value.replace(/\s*\u2014\s*/g, " · ");

export function sessionFallbackTitle(title: string): string {
  const clean = title
    .trim()
    .replace(/^\[(https?:\/\/[^\]]+)\]\(.*$/, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/^https?:\/\//, "")
    .replace(/\/$/, "");
  if (
    !clean ||
    /^#?\s*AGENTS\.md instructions/i.test(clean) ||
    clean.startsWith("<") ||
    /^Imported session$/i.test(clean)
  ) {
    return untitled.session;
  }
  return displayText(clean);
}

export function resourceDisplayTitle(
  title: string,
  projectPath?: string | null,
): string {
  let display = title.trim().replace(/^Task Group:\s*/i, "");
  if (projectPath && display.startsWith(`${projectPath} `)) {
    display = display.slice(projectPath.length).trim();
  } else if (/^Task Group:\s*/i.test(title)) {
    display = display.replace(/^(?:\/Users\/|\/home\/|[A-Za-z]:\\)\S+\s+/, "");
  }
  if (/^\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}-[\w]{4}-.+\.md$/.test(display)) {
    display = display
      .replace(/^\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}-[\w]{4}-/, "")
      .replace(/\.md$/, "")
      .replace(/_/g, " ");
  }
  return displayText(display || title);
}
