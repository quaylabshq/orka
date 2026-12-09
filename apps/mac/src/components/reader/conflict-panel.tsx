import { useProductView } from "../platform/desktop-usage.js";
import { TriangleAlertIcon } from "lucide-react";
import React from "react";
import type { SessionConflict } from "@portable/protocol";
import { consumerNotice } from "../access/knowledge-roles.js";
import { sessionRecoverySharingHint } from "../sync/session-recovery.js";
import { Button } from "../ui/button.js";
import type {
  SessionActionName,
  SessionVersion,
} from "../library/use-resource-actions.js";

const summaries = {
  deletedWithOthers: {
    text: "Keeping it deleted or restoring this version closes every incoming version for this session. Create a copy to preserve one separately.",
    consumer:
      "Keeping it deleted or restoring this version closes every incoming version for this session.",
  },
  deleted: {
    text: "Review the incoming copy before deciding whether to restore the session.",
    consumer: "Review the incoming copy.",
  },
  session: {
    text: "Open sessions stay untouched. Override applies after the session closes.",
    consumer: "Open sessions stay untouched.",
  },
  item: {
    text: "Review the shared and incoming versions before choosing which to keep.",
    consumer: "Review the shared and incoming versions.",
  },
};

export function ConflictPanel({
  conflict,
  deviceId,
  user,
  owner,
  busy,
  recovery,
  sharingOff,
  multipleCandidates,
  canPublish,
  canCopy,
  consumer = false,
  localTranscript,
  preview,
  onPreview,
  onResolve,
}: {
  conflict: SessionConflict;
  deviceId: string;
  user: string | null;
  owner: string;
  busy: boolean;
  recovery?: boolean;
  sharingOff?: boolean;
  multipleCandidates?: boolean;
  canPublish?: boolean;
  canCopy?: boolean;
  consumer?: boolean;
  localTranscript?: { selected: boolean; onSelect: () => void };
  /** The conflict being read, or empty for the shared version. */
  preview: string;
  onPreview: (conflictId: string) => void;
  onResolve: (
    action: SessionActionName,
    conflictId: string,
    selected: SessionVersion,
  ) => void;
}) {
  useProductView("conflict_viewed", conflict.id);
  const local: SessionVersion =
    conflict.deviceId === deviceId ? "candidate" : "current";
  const remote: SessionVersion = local === "current" ? "candidate" : "current";
  const ownerOnly =
    busy || sharingOff || owner !== user || canPublish === false;
  const session = conflict.candidate.kind === "session";
  const summary =
    summaries[
      recovery
        ? multipleCandidates
          ? "deletedWithOthers"
          : "deleted"
        : session
          ? "session"
          : "item"
    ];
  return (
    <div className="conflict rounded-xl border border-line bg-panel">
      <strong>
        <TriangleAlertIcon size={16} aria-hidden="true" />
        {recovery
          ? "This shared session was deleted."
          : session
            ? "Two session versions need a choice."
            : "Two versions need a choice."}
      </strong>
      <p>{consumer ? summary.consumer : summary.text}</p>
      {sharingOff && <p>{sessionRecoverySharingHint}</p>}
      {consumer && <p>{consumerNotice}</p>}
      <div className="actions">
        {localTranscript && (
          <Button
            aria-pressed={localTranscript.selected}
            onClick={localTranscript.onSelect}
            variant="secondary"
            size="sm"
          >
            View local transcript
          </Button>
        )}
        {!recovery && (
          <Button
            aria-pressed={!preview && !localTranscript?.selected}
            onClick={() => onPreview("")}
            variant="secondary"
            size="sm"
          >
            View shared version
          </Button>
        )}
        <Button
          aria-pressed={preview === conflict.id}
          onClick={() => onPreview(conflict.id)}
          variant="secondary"
          size="sm"
        >
          View incoming version
        </Button>
        {!consumer && (
          <>
            <Button
              disabled={ownerOnly}
              onClick={() =>
                onResolve("keep", conflict.id, recovery ? "current" : local)
              }
              variant="secondary"
              size="sm"
            >
              {recovery ? "Keep deleted" : "Keep local"}
            </Button>
            <Button
              disabled={ownerOnly}
              onClick={() =>
                onResolve(
                  "override",
                  conflict.id,
                  recovery ? "candidate" : remote,
                )
              }
              variant="secondary"
              size="sm"
            >
              {recovery ? "Restore session" : "Override"}
            </Button>
            <Button
              disabled={
                busy ||
                sharingOff ||
                conflict.author !== user ||
                canCopy === false
              }
              onClick={() =>
                onResolve("copy", conflict.id, recovery ? "candidate" : local)
              }
              variant="tertiary"
              size="sm"
            >
              Create copy
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
