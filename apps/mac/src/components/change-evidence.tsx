import React from "react";
import type { ChangeEvidence, ProjectResource, Snapshot } from "../types.js";

const reasons: Record<string, string> = {
  conflicting_versions: "The versions conflict.",
  unverified_combination: "A combined version still needs verification.",
  verified_merge: "The edits passed the skill’s merge checks.",
  accepted_revision: "The files match the accepted revision.",
  accepted_candidate:
    "The saved combination matches the accepted skill revision.",
  no_verified_evidence: "No source confirms either version.",
  conflicting_citations: "The cited memories support different versions.",
  corroborating_citation: "A cited memory supports one version.",
  source_matches_without_proof:
    "The source matches, but its revision history is inconclusive.",
  accepted_target_revision:
    "A later accepted revision contains the proposed change.",
  verified_source_and_target:
    "The source and the accepted memory confirm the combined text.",
  verified_revision: "An accepted revision settled this change.",
  verified_source_revision: "The designated source confirms this version.",
};

export function evidenceNote(evidence?: ChangeEvidence, date?: string) {
  const score = evidence?.evidenceScore;
  if (score !== 0 && score !== 1 && score !== 2) return null;
  const fallback = [
    "The available evidence cannot settle this change.",
    "There is a possible resolution awaiting verification.",
    "Orka verified this change.",
  ];
  return (
    <p className="detail-info-note">
      {date && (
        <time dateTime={date}>{new Date(date).toLocaleString()} · </time>
      )}
      Change evidence {score}/2.{" "}
      {reasons[evidence?.evidenceReason ?? ""] ?? fallback[score]}
    </p>
  );
}

export function memoryEvidenceNote(
  resource: ProjectResource,
  requests: Snapshot["reviewRequests"],
  user: string | null,
) {
  if (!user || resource.kind !== "memory" || resource.local) return null;
  const changes = (requests ?? []).filter(
    (r) =>
      r.projectId === resource.projectId &&
      r.resourceId === resource.resourceId &&
      r.author === user &&
      r.decisionKind === "memory_conflict" &&
      r.retained,
  );
  const held = changes.filter((r) => r.evidenceScore !== 2);
  // Show all open changes. Once they settle, show the most recent assessed change.
  const visible = held.length
    ? held.filter((r) => r.evidenceScore === 0 || r.evidenceScore === 1)
    : changes
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
        .slice(0, 1);
  if (!visible.length) return null;
  return visible.map((r) => (
    <React.Fragment key={r.id}>
      {evidenceNote(r, visible.length > 1 ? r.createdAt : undefined)}
    </React.Fragment>
  ));
}
