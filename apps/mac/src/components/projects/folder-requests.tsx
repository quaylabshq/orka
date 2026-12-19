import { useQuery } from "@tanstack/react-query";
import type { Project } from "../../types.js";
import { useWorkspaceScope } from "../platform/workspace-cache.js";
import { Button } from "../ui/button.js";
import { activeSources } from "./project-sources.js";
import type { RepositoryController } from "./use-repositories.js";

interface FolderRequest {
  requestId: string;
  requesterName?: string | null;
  sourceId: string;
  remote: string;
  expectedRemoteKey: string;
  expectedRevision: number;
  expectedRepositoryId: string;
}

export function FolderRequests({
  project,
  controller,
}: {
  project: Project;
  controller: RepositoryController;
}) {
  const { call, busy, run, refresh } = controller;
  const projectId = project.id;
  const scope = useWorkspaceScope();
  const { data, refetch, error } = useQuery({
    queryKey: ["folder-requests", scope, projectId],
    queryFn: () =>
      call<{ requests: FolderRequest[] }>("folder-requests", { projectId }),
    gcTime: 0,
    refetchOnWindowFocus: "always",
    refetchInterval: 30000,
  });
  async function review(request: FolderRequest, accept: boolean) {
    if (accept) {
      const {
        sourceId,
        remote,
        expectedRemoteKey,
        expectedRevision,
        expectedRepositoryId,
      } = request;
      const result = await call<{ state: string }>("remember-folder", {
        projectId,
        sourceId,
        remote,
        expectedRemoteKey,
        expectedRevision,
        expectedRepositoryId,
        confirm: true,
        requestId: request.requestId,
      });
      if (result.state !== "verified")
        throw new Error(
          "Couldn’t verify the repository. Check your GitHub access and try again.",
        );
      await refresh();
    } else {
      await call("dismiss-folder-request", {
        projectId,
        requestId: request.requestId,
      });
    }
    await refetch();
  }
  if (error && !data)
    return (
      <Button size="sm" disabled={busy} onClick={() => void refetch()}>
        Retry loading folder requests
      </Button>
    );
  if (!data?.requests.length) return null;
  return (
    <section
      className="repository-panel repository-requests"
      aria-label="Folder requests"
    >
      <h3>Folder requests</h3>
      {data.requests.map((request) => {
        const source = activeSources(project.sources).find(
          (row) => row.id === request.sourceId,
        );
        if (!source) return null;
        return (
          <div key={request.requestId} className="repository-source">
            <p>
              {request.requesterName || "A teammate"} wants to connect{" "}
              <strong>{request.remote}</strong> to{" "}
              <strong>{source.name}</strong>. Confirm only if this repository
              belongs to the existing source and its shared history.
            </p>
            <div className="actions">
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void run(() => review(request, false))}
              >
                Dismiss
              </Button>
              <Button
                size="sm"
                variant="primary"
                disabled={busy}
                onClick={() => void run(() => review(request, true))}
              >
                Confirm repository
              </Button>
            </div>
          </div>
        );
      })}
    </section>
  );
}
