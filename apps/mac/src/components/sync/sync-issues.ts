import type { Project } from "../../types.js";
import { consumerNotice, isConsumer } from "../access/knowledge-roles.js";

export function localOnlyReason(
  error: string,
): "linkedFile" | "tooLarge" | "unsupported" | undefined {
  if (/package contains symlink/i.test(error)) return "linkedFile";
  if (/session exceeds 128 mb/i.test(error)) return "tooLarge";
  if (/unsupported.*version|unsupported.*format/i.test(error))
    return "unsupported";
}

export function syncIssueRecovery(error: string): string | undefined {
  switch (localOnlyReason(error)) {
    case "linkedFile":
      return "The skill stays on this Mac. Replace the link with a regular file you intend to share, then scan again.";
    case "tooLarge":
      return "This session stays on this Mac. Start a new session for future work that you want to sync.";
  }
}

export function isFolderError(error: string): boolean {
  return /folder (changed|unavailable)|mount is missing/i.test(error);
}

export function isTerminalUploadError(error: string | null): boolean {
  return /^4\d\d:/.test(error ?? "") && !/^(401|408|429):/.test(error ?? "");
}

export function serviceStatus(error: unknown): number | undefined {
  const status = /^(?:Error:\s*)?(\d{3}):/.exec(String(error))?.[1];
  return status ? Number(status) : undefined;
}

export function serviceMessage(error: unknown): string {
  return String(error).replace(/^(?:Error:\s*)?(?:\d{3}:\s*)?/, "");
}

export function writeError(
  error: string,
  project?: Pick<Project, "knowledgeRole"> | null,
): string {
  if (/^(?:Error:\s*)?403: knowledge_role_consumer:/.test(error))
    return consumerNotice;
  return isConsumer(project) &&
    serviceStatus(error) === 403 &&
    !/^(?:Error:\s*)?403: (?:project_archived|project_deleted|not_member):/.test(
      error,
    )
    ? consumerNotice
    : error;
}
