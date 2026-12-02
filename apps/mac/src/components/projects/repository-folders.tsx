import { useEffect, useId, useState } from "react";
import { useDesktopFeature } from "../platform/desktop-usage.js";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { Switch } from "../ui/switch.js";
import { SourceFolders, useSourceFolders } from "./source-folders.js";
import type { RepositoryController } from "./use-repositories.js";

export function RepositoryFolders({
  projectId,
  onClose,
  refresh,
  call,
}: {
  projectId: string;
  onClose: () => void;
  refresh: () => Promise<unknown>;
  call: RepositoryController["call"];
}) {
  const selection = useSourceFolders();
  const startFeature = useDesktopFeature();
  const [results, setResults] = useState<Record<string, { error?: string }>>(
    {},
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [rememberGitHub, setRememberGitHub] = useState(false);
  const [separateOnUnavailable, setSeparateOnUnavailable] = useState(false);
  const linkHintId = useId();
  const separateHintId = useId();
  const [review, setReview] = useState<{
    scope: string;
    notes: Record<string, string>;
  }>();
  const pending = selection.folders.filter(
    (path) => !results[path] || results[path].error,
  );
  const reviewPaths = JSON.stringify(selection.folders);

  useEffect(() => {
    if (reviewPaths === "[]") return;
    let canceled = false;
    void call<
      {
        path: string;
        state: "matches" | "new" | "verify";
        source?: { name: string };
        message?: string;
      }[]
    >("review-source-folders", { projectId, paths: JSON.parse(reviewPaths) })
      .then((rows) => {
        if (canceled) return;
        setReview({
          scope: reviewPaths,
          notes: Object.fromEntries(
            rows.map((row) => [
              row.path,
              row.state === "matches" && row.source
                ? `Matches ${row.source.name}`
                : row.state === "new"
                  ? "New source"
                  : (row.message ?? "Needs verification"),
            ]),
          ),
        });
      })
      .catch(() => {});
    return () => {
      canceled = true;
    };
  }, [call, projectId, reviewPaths]);

  async function run(action: () => Promise<unknown>) {
    setError("");
    setBusy(true);
    try {
      await action();
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function connect() {
    const recordConnected = startFeature("feature:source_connected");
    const next = { ...results };
    let connected = false;
    for (const path of pending) {
      try {
        if (
          await call<boolean>("connect-source-folder", {
            projectId,
            path,
            ...(rememberGitHub && { rememberGitHub: true }),
            ...(separateOnUnavailable && { separateOnUnavailable: true }),
          })
        ) {
          connected = true;
        }
        next[path] = {};
      } catch (error) {
        next[path] = { error: String(error) };
      }
      setResults({ ...next });
    }
    if (connected) recordConnected();
    await refresh();
  }

  return (
    <Modal
      title="Connect local folders"
      className="repository-dialog"
      closeDisabled={busy}
      onClose={() => {
        if (!busy) onClose();
      }}
      error={error}
      fullWidthError
      footer={
        <>
          <Button size="sm" disabled={busy} onClick={onClose}>
            Done
          </Button>
          <Button
            size="sm"
            variant="primary"
            disabled={busy || pending.length === 0}
            onClick={() => void run(connect)}
          >
            {busy && <ActivityIndicator />}
            Connect selected folders
          </Button>
        </>
      }
    >
      <SourceFolders
        selection={selection}
        busy={busy}
        folderNotes={review?.scope === reviewPaths ? review.notes : undefined}
        run={(action) => void run(action)}
      />
      {selection.folders.length > 0 && (
        <>
          <label className="flex items-center gap-2 text-label-sm">
            <Switch
              checked={rememberGitHub}
              disabled={busy}
              onChange={(event) => setRememberGitHub(event.target.checked)}
              aria-describedby={linkHintId}
            />
            Link new GitHub repositories
          </label>
          <p id={linkHintId}>
            Orka links repositories it can verify with your GitHub access.
            Linking shares their names with the project and helps Orka find them
            after a move. Members need their own GitHub access to clone.
          </p>
        </>
      )}
      {Object.keys(results).length > 0 && (
        <ul
          aria-label="Connection results"
          aria-live="polite"
          className="space-y-2"
        >
          {Object.entries(results).map(([path, result]) => (
            <li key={path} className="break-all">
              {selection.candidates.find((candidate) => candidate.path === path)
                ?.name ?? path}
              {" · "}
              {result.error ?? "Connected on this Mac"}
            </li>
          ))}
        </ul>
      )}
      {pending.some((path) => results[path]?.error) && (
        <>
          <label className="flex items-center gap-2 text-label-sm">
            <Switch
              checked={separateOnUnavailable}
              disabled={busy}
              onChange={(event) =>
                setSeparateOnUnavailable(event.target.checked)
              }
              aria-describedby={separateHintId}
            />
            Allow separate sources when GitHub is unavailable
          </label>
          <p id={separateHintId}>
            Turn this on only for folders you intend to add as new sources. Orka
            still reuses a matching source when it can verify one.
          </p>
        </>
      )}
    </Modal>
  );
}
