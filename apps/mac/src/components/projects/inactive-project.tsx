import { useState } from "react";
import { invoke } from "../platform/product-command.js";
import { save } from "@tauri-apps/plugin-dialog";
import {
  DownloadIcon,
  FolderIcon,
  PauseIcon,
  RotateCcwIcon,
} from "lucide-react";
import type { Project } from "../../types.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { Icon } from "../ui/icon.js";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { projectLabel } from "../workspace/project-navigation.js";
import {
  changeProjectArchive,
  inactiveMessage,
  inactiveReason,
  removalWarning,
  restoreProblem,
} from "./project-inactive.js";
import { useToasts } from "../ui/toasts.js";
import type { Run } from "../library/use-resource-actions.js";

const errorText = (error: unknown) => String(error).replace(/^Error:\s*/, "");

export function InactiveProject({
  project,
  busy,
  offline,
  run,
}: {
  project: Project;
  busy: boolean;
  offline: boolean;
  run: Run;
}) {
  const { notify } = useToasts();
  const [exporting, setExporting] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [removalError, setRemovalError] = useState("");
  const [restoring, setRestoring] = useState(false);
  const [restoreError, setRestoreError] = useState("");
  const [error, setError] = useState("");
  const name = projectLabel(project);
  const reason = inactiveReason(project);
  const restorable = reason === "archived" || reason === "deleted";
  const canRestore = restorable && project.role === "owner";
  const restoreProject = async () => {
    if (busy || restoring || offline) return;
    setRestoreError("");
    setRestoring(true);
    try {
      await run(() => changeProjectArchive(project, "restore"), {
        successTitle: "Project restored",
      });
    } catch (cause) {
      setRestoreError(restoreProblem(cause));
    } finally {
      setRestoring(false);
    }
  };
  const removeProject = async () => {
    if (busy || removing) return;
    setRemoving(true);
    setRemovalError("");
    try {
      await run(
        () =>
          invoke("project_command", {
            action: "remove",
            input: { projectId: project.id },
          }),
        { successTitle: "Project removed from this Mac" },
      );
      setConfirming(false);
    } catch (cause) {
      setRemovalError(errorText(cause));
    } finally {
      setRemoving(false);
    }
  };
  const exportProject = async () => {
    setError("");
    setExporting(true);
    try {
      const destination = await save({
        title: "Export project",
        defaultPath: `${name.replace(/[^\w.-]+/g, "-") || "project"}.zip`,
        filters: [{ name: "Zip archive", extensions: ["zip"] }],
      });
      if (!destination) return;
      const cachedOnly = await invoke<boolean>("export_project", {
        projectId: project.id,
        destination,
      });
      notify(
        cachedOnly
          ? {
              kind: "warning",
              title: "Saved content exported. Recent edits may be missing.",
            }
          : { kind: "success", title: "Project exported" },
      );
    } catch (cause) {
      setError(errorText(cause));
    } finally {
      setExporting(false);
    }
  };
  return (
    <section className="inactive-project" aria-label={name}>
      <div className="inactive-project-banner">
        <div className="inactive-project-icon">
          <Icon icon={PauseIcon} size="lg" />
        </div>
        <div className="inactive-project-copy">
          <h2>Sync paused</h2>
          <p>{inactiveMessage(project)}</p>
          {restorable && !canRestore && (
            <p>Only the project owner can restore it.</p>
          )}
        </div>
        <p className="inactive-project-hint">
          Export the content saved on this Mac before removing the project.
        </p>
        <div className="inactive-project-actions">
          {canRestore && (
            <Button
              variant="primary"
              aria-busy={restoring}
              disabled={busy || restoring || exporting || offline}
              onClick={() => void restoreProject()}
            >
              {restoring ? (
                <ActivityIndicator />
              ) : (
                <Icon icon={RotateCcwIcon} />
              )}
              {restoring
                ? "Restoring…"
                : restoreError
                  ? "Try again"
                  : "Restore project"}
            </Button>
          )}
          <Button
            variant={canRestore ? "secondary" : "primary"}
            aria-busy={exporting}
            disabled={busy || exporting || restoring}
            onClick={() => void exportProject()}
          >
            {exporting ? <ActivityIndicator /> : <Icon icon={DownloadIcon} />}
            {exporting ? "Exporting…" : "Export"}
          </Button>
          <Button
            disabled={busy || exporting || restoring}
            onClick={() => {
              setRemovalError("");
              setConfirming(true);
            }}
          >
            Remove from this Mac
          </Button>
        </div>
        {canRestore && offline ? (
          <p className="project-lifecycle-feedback" role="status">
            You’re offline. Reconnect to restore this project.
          </p>
        ) : (
          restoreError && (
            <p className="project-lifecycle-feedback" role="alert">
              {restoreError}
            </p>
          )
        )}
        {error && (
          <p className="project-lifecycle-feedback" role="alert">
            {error}
          </p>
        )}
      </div>
      {confirming && (
        <Modal
          title="Remove from this Mac?"
          className="settings-confirm project-lifecycle-confirm"
          onClose={() => {
            if (!busy && !removing) setConfirming(false);
          }}
          size="compact"
          closeDisabled={busy || removing}
          footer={
            <>
              <Button
                size="sm"
                disabled={busy || removing}
                onClick={() => setConfirming(false)}
              >
                Keep it
              </Button>
              <Button
                size="sm"
                className="project-lifecycle-danger"
                aria-busy={removing}
                disabled={busy || removing}
                onClick={() => void removeProject()}
              >
                {removing && <ActivityIndicator />}
                Remove
              </Button>
            </>
          }
        >
          <div className="project-lifecycle-target">
            <Icon icon={FolderIcon} variant="tertiary" />
            <span>{name}</span>
          </div>
          <p>{removalWarning(project)}</p>
          {removalError && (
            <p className="project-lifecycle-feedback" role="alert">
              {removalError}
            </p>
          )}
        </Modal>
      )}
    </section>
  );
}
