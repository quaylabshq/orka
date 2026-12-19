import { ArrowLeftIcon } from "lucide-react";
import React, { useCallback, useState } from "react";
import { defaultProjectRules } from "@portable/protocol";
import type { Project, Snapshot } from "../../types.js";
import { ProjectLogs } from "../projects/project-logs.js";
import { Button } from "../ui/button.js";
import { PermissionSetup } from "../projects/permission-setup.js";
import { governanceCall, useGovernanceCatalog } from "./project-permissions.js";
import { projectLabel } from "../workspace/project-navigation.js";
import { useToastNotice } from "../ui/toasts.js";
import { LoadingRegion } from "../ui/loading-region.js";

export type ManagementSection = "members" | "requests" | "logs";
export function MembersPage({
  project,
  state,
  onBack,
  onRefresh,
}: {
  project: Project;
  state: Snapshot;
  onBack: () => void;
  onRefresh: () => Promise<void>;
}) {
  const {
    data: catalog,
    error: loadError,
    reload: load,
  } = useGovernanceCatalog(project.id, project.policyRevision);
  const [busy, setBusy] = useState(false);
  const [actionError, setError] = useState("");
  const error =
    actionError ||
    (loadError ? `Could not load members and permissions. ${loadError}` : "");
  const setMessage = useToastNotice();
  const call = useCallback(
    <T,>(action: string, input: Record<string, unknown> = {}) =>
      governanceCall<T>(action, { projectId: project.id, ...input }),
    [project.id],
  );
  const run = async (fn: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await fn();
      await load();
      await onRefresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="members-page" aria-label="Manage">
      <div className="management-content">
        <div className="management-heading">
          <div>
            <h2>{projectLabel(project)}</h2>
            <p>Project activity.</p>
          </div>
          <Button
            size="sm"
            variant="tertiary"
            disabled={busy}
            onClick={() => void run(load)}
          >
            Refresh
          </Button>
        </div>
        <div className="management-toolbar">
          <Button
            size="sm"
            variant="secondary"
            className="management-back"
            onClick={onBack}
          >
            <ArrowLeftIcon size={16} aria-hidden="true" />
            Back to Members
          </Button>
        </div>
        {error && <p role="alert">{error}</p>}
        <LoadingRegion
          id={`management:${project.id}:logs`}
          label="Loading members and permissions…"
          loading={!catalog && !error}
          error={
            !catalog && error ? (
              <p>
                If this service does not support member permissions, update the
                Thencee service and try again.
              </p>
            ) : undefined
          }
        >
          {!catalog ? (
            <p>Loading project access…</p>
          ) : (
            <>
              {!catalog.governed && (
                <PermissionSetup
                  catalog={catalog}
                  queuedChanges={
                    state.outbox.filter((item) => item.project === project.id)
                      .length
                  }
                  busy={busy}
                  onEnable={() =>
                    void run(async () => {
                      await call("activate", {
                        expectedPolicyRevision: catalog.policyRevision,
                        rules: defaultProjectRules,
                      });
                    })
                  }
                />
              )}
              <ProjectLogs call={call} />
            </>
          )}
        </LoadingRegion>
      </div>
    </section>
  );
}
