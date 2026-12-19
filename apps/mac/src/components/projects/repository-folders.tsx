import { useEffect, useEffectEvent, useId, useRef, useState } from "react";
import type { Project } from "../../types.js";
import { PermissionSelect } from "../access/permission-select.js";
import { productAction } from "../platform/desktop-usage.js";
import { firstSyncLabel } from "../sync/sync-queue.js";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { Switch } from "../ui/switch.js";
import { SourceFolders, useSourceFolders } from "./source-folders.js";
import type { RepositoryController } from "./use-repositories.js";
import { activeSources, repositoryLabel } from "./project-sources.js";
import { RepositoryAuthorization } from "./repository-picker.js";
import { RepositoryRecovery } from "./repository-recovery.js";
import { useFolderAccess } from "./use-folder-access.js";
import {
  attachFolder,
  pendingFolders,
  savePendingFolders,
  type FolderResult,
} from "./attach-folder.js";

function settled(result?: FolderResult) {
  return result?.state === "connected" || result?.state === "already-connected";
}

function note(result: FolderResult) {
  if (result.state === "already-connected")
    return `Skipped · ${result.message ?? "Already connected elsewhere."}`;
  if (result.state === "connected")
    return result.syncAfter
      ? `Connected · Sync ${firstSyncLabel(result.syncAfter).toLowerCase()}`
      : "Connected";
  if (result.reason === "github-access") return "GitHub access needed";
  if (result.reason === "github-sign-in")
    return "Sign in to GitHub to continue";
  return (
    result.message ??
    (result.state === "choose"
      ? "Choose where to connect this folder."
      : "Couldn’t connect. Try again.")
  );
}

export function RepositoryFolders({
  project,
  onClose,
  controller,
  storageKey,
  initialPaths,
}: {
  project: Project;
  onClose: () => void;
  controller: RepositoryController;
  storageKey: string;
  initialPaths?: string[];
}) {
  const { call, refresh, authorization } = controller;
  const projectId = project.id;
  const [paths] = useState(() =>
    initialPaths?.length ? initialPaths : pendingFolders(storageKey),
  );
  const selection = useSourceFolders(paths);
  const [results, setResults] = useState<Record<string, FolderResult>>({});
  const [working, setWorking] = useState(false);
  const [choice, setChoice] = useState<{ sourceId: string; path: string }>();
  const busy = working || controller.busy;
  const [error, setError] = useState("");
  const [rememberGitHub, setRememberGitHub] = useState(false);
  const linkHintId = useId();
  const [reviewRound, setReviewRound] = useState(0);
  const [review, setReview] = useState<{
    scope: string;
    notes: Record<string, string>;
    blocked: ReadonlySet<string>;
  }>();
  const reviewPaths = JSON.stringify(selection.folders);
  const reviewScope = `${projectId}:${reviewRound}:${reviewPaths}`;
  const checking = reviewPaths !== "[]" && review?.scope !== reviewScope;
  const pending = selection.folders.filter(
    (path) => !review?.blocked.has(path) && !settled(results[path]),
  );

  useEffect(() => {
    if (reviewPaths === "[]") return;
    let canceled = false;
    void call<
      {
        path: string;
        state: "matches" | "new" | "verify" | "blocked";
        source?: { name: string };
        message?: string;
      }[]
    >("review-source-folders", { projectId, paths: JSON.parse(reviewPaths) })
      .then((rows) => {
        if (canceled) return;
        setReview({
          scope: reviewScope,
          blocked: new Set(
            rows
              .filter((row) => row.state === "blocked")
              .map((row) => row.path),
          ),
          notes: Object.fromEntries(
            rows.map((row) => [
              row.path,
              row.state === "matches" && row.source
                ? `Matches ${row.source.name}`
                : row.state === "new"
                  ? "New source"
                  : (row.message ?? "Needs checking"),
            ]),
          ),
        });
      })
      .catch(() => {
        if (canceled) return;
        setReview((previous) => ({
          scope: reviewScope,
          notes: Object.fromEntries(
            Object.entries(previous?.notes ?? {}).filter(([path]) =>
              previous?.blocked.has(path),
            ),
          ),
          blocked: previous?.blocked ?? new Set(),
        }));
      });
    return () => {
      canceled = true;
    };
  }, [call, projectId, reviewPaths, reviewScope]);

  async function run(action: () => Promise<unknown>) {
    setError("");
    setWorking(true);
    try {
      await action();
    } catch (error) {
      setError(String(error));
    } finally {
      setWorking(false);
    }
  }

  function save(next: Record<string, FolderResult>) {
    savePendingFolders(
      storageKey,
      pending.filter((path) => !settled(next[path])),
    );
    setResults({ ...next });
  }
  async function connect(targets: string[], separate = false) {
    const record = productAction();
    const next = { ...results };
    let connected = false;
    save(next);
    for (const path of targets) {
      next[path] = await attachFolder(call, projectId, path, {
        ...(rememberGitHub &&
          project.role === "owner" && { rememberGitHub: true }),
        ...(separate && { separateOnUnavailable: true }),
      });
      if (next[path].state === "connected") connected = true;
      save(next);
    }
    if (connected) record("source_connected");
    try {
      await refresh();
    } finally {
      setReviewRound((round) => round + 1);
    }
  }
  const resumedCreate = useRef(false);
  const attachCreated = useEffectEvent(
    (selected: string[]) => void run(() => connect(selected)),
  );
  useEffect(() => {
    if (initialPaths?.length && !resumedCreate.current) {
      resumedCreate.current = true;
      attachCreated(initialPaths);
    }
  }, [initialPaths]);
  const { manageAccess } = useFolderAccess(controller, () => {
    const waiting = pending.filter((path) =>
      ["github-access", "github-sign-in"].includes(results[path]?.reason ?? ""),
    );
    if (!busy && waiting.length) void run(() => connect(waiting));
  });
  const sources = activeSources(project.sources);
  function folderActions(path: string) {
    const result = results[path];
    if (!result || settled(result)) return null;
    if (result.reason === "github-access")
      return (
        <div className="actions">
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void run(manageAccess)}
          >
            Allow access
          </Button>
        </div>
      );
    if (result.reason === "github-sign-in")
      return (
        <div className="actions">
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void controller.run(controller.connectGitHub)}
          >
            Connect GitHub
          </Button>
        </div>
      );
    if (result.state !== "choose") return null;
    return (
      <div className="actions">
        {!!result.sources?.length && (
          <PermissionSelect
            placeholder="Choose source"
            label={`Source for ${path}`}
            disabled={busy}
            value=""
            options={result.sources.map((source) => ({
              value: source.id,
              label: repositoryLabel(sources, source.id) ?? source.name,
            }))}
            onChange={(sourceId) => setChoice({ sourceId, path })}
          />
        )}
        {result.canCreate && project.role === "owner" && (
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void run(() => connect([path], true))}
          >
            Add as new source
          </Button>
        )}
      </div>
    );
  }

  const chosen =
    choice && sources.find((source) => source.id === choice.sourceId);
  if (chosen && choice)
    return (
      <RepositoryRecovery
        source={chosen}
        projectId={projectId}
        owner={project.role === "owner"}
        controller={controller}
        initialPath={choice.path}
        onClose={() => setChoice(undefined)}
        onConnected={() => {
          save({ ...results, [choice.path]: { state: "connected" } });
          setChoice(undefined);
          void run(refresh);
        }}
      />
    );

  const dismiss = () => {
    if (busy) return;
    if (authorization) void controller.run(controller.cancelAuthorization);
    savePendingFolders(storageKey, pending);
    onClose();
  };
  const blocked = new Set(review?.blocked);
  for (const path of selection.folders) {
    if (results[path]?.state === "already-connected") blocked.add(path);
  }
  const ready = pending.filter(
    (path) =>
      !results[path] ||
      results[path].state === "error" ||
      results[path].reason === "retry",
  );
  return (
    <Modal
      title="Connect local folders"
      className="repository-dialog repository-folders-dialog"
      closeDisabled={busy}
      onClose={dismiss}
      error={error || controller.error}
      fullWidthError
      footer={
        <>
          <Button size="sm" disabled={busy} onClick={dismiss}>
            Done
          </Button>
          {!authorization && (
            <Button
              size="sm"
              variant="primary"
              disabled={busy || checking || ready.length === 0}
              onClick={() => void run(() => connect(ready))}
            >
              {busy && <ActivityIndicator />}
              Connect folders
            </Button>
          )}
        </>
      }
    >
      {authorization ? (
        <RepositoryAuthorization controller={controller} />
      ) : (
        <>
          <SourceFolders
            selection={selection}
            busy={busy}
            folderNotes={
              review?.scope === reviewScope ? review.notes : undefined
            }
            folderResults={Object.fromEntries(
              Object.entries(results).map(([path, result]) => [
                path,
                note(result),
              ]),
            )}
            connectedFolders={
              new Set(
                selection.folders.filter(
                  (path) => results[path]?.state === "connected",
                ),
              )
            }
            folderActions={folderActions}
            blockedFolders={blocked}
            run={(action) => void run(action)}
          />
          {pending.length > 0 && project.role === "owner" && (
            <div className="repository-folder-options">
              <div className="repository-folder-option">
                <div>
                  <label htmlFor={`${linkHintId}-switch`}>
                    Link GitHub repositories
                  </label>
                  <p id={linkHintId}>
                    Share new repository names with the project.
                  </p>
                </div>
                <Switch
                  id={`${linkHintId}-switch`}
                  checked={rememberGitHub}
                  disabled={busy}
                  onChange={(event) => setRememberGitHub(event.target.checked)}
                  aria-describedby={linkHintId}
                />
              </div>
            </div>
          )}
        </>
      )}
    </Modal>
  );
}
