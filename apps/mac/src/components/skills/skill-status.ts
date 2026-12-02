import {
  ArrowDownToLineIcon,
  BanIcon,
  CircleAlertIcon,
  ClockIcon,
  CloudAlertIcon,
  FileWarningIcon,
  HourglassIcon,
  MessageSquareIcon,
  MonitorDownIcon,
  PauseIcon,
  PencilIcon,
  TriangleAlertIcon,
} from "lucide-react";
import type { ProjectResource } from "../../types.js";
import type { IconGlyph } from "../ui/icons.js";
import type { SkillReviewState } from "./skill-review-state.js";
import {
  isSkillConflictMessage,
  type AttentionItem,
} from "../sync/sync-attention.js";
import { isTerminalUploadError } from "../sync/sync-issues.js";

export type SkillStatusTone = "red" | "amber" | "blue" | "neutral";

export type SkillStatusKey =
  | "conflict"
  | "upload-failed"
  | "could-not-read"
  | "sync-issue"
  | "sharing-blocked"
  | "update-blocked"
  | "awaiting-approval"
  | "update-available"
  | "ready-to-install"
  | "suggestion"
  | "sharing-queued"
  | "sharing-paused"
  | "local-edits";

export interface IndexStatus<Key extends string = string> {
  key: Key;
  label: string;
  tone: SkillStatusTone;
  icon: IconGlyph;
}

type SkillStatus = IndexStatus<SkillStatusKey>;

const status = (
  key: SkillStatusKey,
  label: string,
  tone: SkillStatusTone,
  icon: IconGlyph,
): SkillStatus => ({ key, label, tone, icon });

export const skillStatuses: SkillStatus[] = [
  status("conflict", "Conflict", "red", TriangleAlertIcon),
  status("upload-failed", "Upload failed", "red", CloudAlertIcon),
  status("could-not-read", "Couldn’t read", "red", FileWarningIcon),
  status("sync-issue", "Sync issue", "red", CircleAlertIcon),
  status("sharing-blocked", "Sharing blocked", "amber", BanIcon),
  status("update-blocked", "Update blocked", "amber", BanIcon),
  status("awaiting-approval", "Awaiting approval", "amber", HourglassIcon),
  status("update-available", "Update available", "blue", MonitorDownIcon),
  status("ready-to-install", "Ready to install", "blue", ArrowDownToLineIcon),
  status("suggestion", "Suggestion", "blue", MessageSquareIcon),
  status("sharing-queued", "Sharing queued", "neutral", ClockIcon),
  status("sharing-paused", "Sharing paused", "neutral", PauseIcon),
  status("local-edits", "Local edits", "neutral", PencilIcon),
];

const byKey = new Map(skillStatuses.map((item) => [item.key, item]));
const tones: SkillStatusTone[] = ["red", "amber", "blue", "neutral"];

export const statusRank = (value: IndexStatus | null) =>
  value ? tones.indexOf(value.tone) : tones.length;

export interface SkillStatusInput {
  resource: ProjectResource;
  conflicted: boolean;
  attention?: AttentionItem;
  review: SkillReviewState;
}

const unreadable =
  /^(Cannot|Could not|Couldn’t|Couldn't) (read|scan)\b|^Cannot inspect skill folder$/i;

const legacyReadError =
  /^(?:IO error for operation on .+: )?(?:Operation not permitted|No such file or directory|Input\/output error|Permission denied|Not a directory|Is a directory) \(os error (?:1|2|5|13|20|21)\)$/;

export const isReadFailure = (error: string, ownFile: boolean) =>
  unreadable.test(error) || (ownFile && legacyReadError.test(error));

function couldNotRead(
  resource: ProjectResource,
  { source, error }: AttentionItem["errors"][number],
) {
  return isReadFailure(
    error,
    source.endsWith(`:scan:skills/${resource.logicalPath}`),
  );
}

export function skillStatus({
  resource,
  conflicted,
  attention,
  review,
}: SkillStatusInput): SkillStatus | null {
  const pick = (key: SkillStatusKey) => byKey.get(key) ?? null;
  if (conflicted) return pick("conflict");

  const sharingBlocked = resource.local && resource.sharing === "blocked";
  const uploads = attention?.uploads ?? [];
  const blockedUpload =
    sharingBlocked &&
    uploads.length === 1 &&
    isTerminalUploadError(uploads[0].error);
  if (uploads.length && !blockedUpload) return pick("upload-failed");

  const errors = attention?.errors.filter(
    ({ error }) => !review.incomingBlocked || !isSkillConflictMessage(error),
  );
  if (errors?.length)
    return pick(
      errors.every((error) => couldNotRead(resource, error))
        ? "could-not-read"
        : "sync-issue",
    );

  if (resource.local) {
    if (sharingBlocked) return pick("sharing-blocked");
    if (resource.sharing === "approval") return pick("awaiting-approval");
    if (resource.sharing === "queued") return pick("sharing-queued");
    if (resource.sharing === "paused") return pick("sharing-paused");
    return null;
  }
  if (review.incomingBlocked) return pick("update-blocked");
  if (review.pending) return pick("awaiting-approval");
  if (review.incoming)
    return pick(
      review.binding?.installationState === "review_pending"
        ? "ready-to-install"
        : "update-available",
    );
  if (attention?.requests.some((request) => request.canReview))
    return pick("suggestion");
  return review.outgoing || resource.localChanges ? pick("local-edits") : null;
}
