import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import {
  RepositoryAuthorization,
  type RepositorySource,
} from "./repository-picker.js";
import type { RepositoryController } from "./use-repositories.js";
import { useFolderAccess } from "./use-folder-access.js";
import { pendingFolders, savePendingFolders } from "./attach-folder.js";

type Verification = {
  state:
    | "verified"
    | "different"
    | "needs-owner"
    | "unavailable"
    | "repairable"
    | "confirm";
  reason?: "github-sign-in" | "github-access" | "retry";
  message?: string;
  checkoutRemote?: string;
  previousRemote?: string;
  repository?: { id: string; fullName: string };
  matchingSource?: { id: string; name: string };
  alreadyConnected?: { id: string; name: string; path?: string };
  expectedRemoteKey?: string;
  expectedRevision?: number;
};

export function RepositoryRecovery({
  source,
  projectId,
  owner,
  controller,
  storageKey,
  onClose,
  onConnected,
  onRequestAccess,
  initialPath,
}: {
  source: RepositorySource;
  projectId: string;
  owner: boolean;
  controller: RepositoryController;
  storageKey?: string;
  onClose: () => void;
  onConnected: () => void;
  onRequestAccess?: () => void;
  initialPath?: string;
}) {
  const { call, authorization, identity } = controller;
  const [path, setPath] = useState<string | undefined>(
    () =>
      initialPath ??
      (storageKey && pendingFolders(storageKey)[0]) ??
      (source.folderState === "reconnect"
        ? undefined
        : (source.path ?? undefined)),
  );
  const [verification, setVerification] = useState<Verification>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [requested, setRequested] = useState(false);
  const matching = verification?.matchingSource;
  const alreadyConnected = verification?.alreadyConnected;
  const folderPath = alreadyConnected?.path ?? path;
  const found =
    verification?.repository?.fullName ?? verification?.checkoutRemote;
  const state = verification?.state;
  const busy = pending || controller.busy;
  const signIn =
    state === "unavailable" && verification?.reason === "github-sign-in";
  const checkAccess =
    state === "unavailable" && verification?.reason === "github-access";
  const confirm = state === "confirm" && identity;
  const share = state === "repairable" && !identity && owner;
  const needsOwner = confirm && !owner;
  const locked = useRef(false);

  async function run(task: () => Promise<void>) {
    if (locked.current) return;
    locked.current = true;
    setError("");
    setPending(true);
    try {
      await task();
    } catch (error) {
      setError(String(error));
    } finally {
      locked.current = false;
      setPending(false);
    }
  }

  function finish() {
    if (storageKey) savePendingFolders(storageKey, []);
    onConnected();
  }

  async function connect(folder: string, sourceId = source.id) {
    await call("connect-source-folder", { projectId, sourceId, path: folder });
    finish();
  }

  async function verify(folder: string) {
    if (
      initialPath &&
      !source.remoteKey &&
      !source.repository &&
      !source.repositoryIdentity
    )
      return connect(folder);
    if (storageKey) savePendingFolders(storageKey, [folder]);
    const result = await call<Verification>("verify-source-folder", {
      projectId,
      sourceId: source.id,
      path: folder,
      ...(identity && { identity: true }),
    });
    if (result.alreadyConnected) {
      if (storageKey) savePendingFolders(storageKey, []);
    } else if (
      result.state === "verified" ||
      (identity && result.state === "repairable")
    ) {
      await connect(folder);
      return;
    }
    setVerification(result);
  }

  const connectChoice = useEffectEvent(
    (folder: string) => void run(() => verify(folder)),
  );
  useEffect(() => {
    if (initialPath) connectChoice(initialPath);
  }, [initialPath]);

  const { waiting, manageAccess } = useFolderAccess(controller, () => {
    if (path && (checkAccess || signIn)) void run(() => verify(path));
  });
  const onApproval = useEffectEvent(() => {
    if (requested && path && needsOwner && !authorization)
      void run(() => verify(path));
  });
  useEffect(() => {
    onApproval();
  }, [source.repositoryRevision]);
  useEffect(() => {
    if (!requested) return;
    const refresh = () => onApproval();
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [requested]);

  async function chooseFolder() {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Choose a repository folder",
      defaultPath: folderPath,
    });
    if (!selected) return;
    setPath(selected);
    setVerification(undefined);
    setRequested(false);
    await verify(selected);
  }

  async function confirmFolder() {
    if (!path || !verification?.repository) return;
    const input = {
      projectId,
      sourceId: source.id,
      remote: verification.checkoutRemote,
    };
    if (needsOwner) {
      const result = await call<{ state: string }>("request-folder", input);
      if (result.state === "requested") setRequested(true);
      else await verify(path);
      return;
    }
    await call("repair-source-folder", {
      projectId,
      sourceId: source.id,
      path,
      ...(confirm
        ? { confirm: true, identity: true, remote: input.remote }
        : { previousRemote: verification.previousRemote }),
      expectedRemoteKey: verification.expectedRemoteKey,
      expectedRevision: verification.expectedRevision,
      expectedRepositoryId: verification.repository.id,
    });
    finish();
  }

  const dismiss = () => {
    if (busy) return;
    if (authorization) void controller.run(controller.cancelAuthorization);
    onClose();
  };

  function action(): [string, () => void] {
    if (alreadyConnected || (requested && needsOwner)) return ["Done", dismiss];
    if (signIn)
      return [
        "Connect GitHub",
        () => void controller.run(controller.connectGitHub),
      ];
    if (checkAccess && !waiting)
      return ["Allow access", () => void run(manageAccess)];
    if (matching && path)
      return ["Connect", () => void run(() => connect(path, matching.id))];
    if (confirm || share)
      return [
        needsOwner ? "Ask owner" : share ? "Link and connect" : "Connect",
        () => void run(confirmFolder),
      ];
    if (!path || state === "different" || state === "needs-owner")
      return initialPath
        ? ["Back", dismiss]
        : ["Choose folder", () => void run(chooseFolder)];
    return [
      state === "unavailable" || error ? "Retry" : "Connect folder",
      () => void run(() => verify(path)),
    ];
  }

  function folderStatus() {
    if (alreadyConnected)
      return `Already connected as ${alreadyConnected.name}.`;
    if (matching)
      return `This folder matches ${matching.name}. Connect it there instead?`;
    if (needsOwner)
      return requested
        ? "Waiting for a project owner to confirm this repository."
        : "Ask a project owner to confirm this repository. They’ll see its GitHub name.";
    if (confirm)
      return "Use this repository for the existing source? It will keep its shared history and queued changes.";
    if (share)
      return "Linking shares the repository name with the project and keeps its history.";
    if (state === "different")
      return (
        verification?.message ??
        "This folder belongs to a different repository."
      );
    if (state === "needs-owner")
      return "Choose a matching folder or update the server to confirm a move.";
    if (signIn) return "Sign in to GitHub to connect this folder.";
    if (checkAccess)
      return "Allow access on GitHub. We’ll resume when you return.";
    if (state === "unavailable")
      return "Couldn’t verify this folder. Try again.";
    return "";
  }

  const [primary, onPrimary] = action();
  const status = folderStatus();
  return (
    <Modal
      title="Connect repository folder"
      className="repository-dialog"
      closeDisabled={busy}
      onClose={dismiss}
      error={error || (signIn || checkAccess ? controller.error : "")}
      fullWidthError
      footer={
        <>
          {primary !== "Done" && primary !== "Back" && (
            <Button size="sm" disabled={busy} onClick={dismiss}>
              Later
            </Button>
          )}
          {!authorization && (
            <Button
              size="sm"
              variant="primary"
              disabled={busy}
              onClick={onPrimary}
            >
              {pending && <ActivityIndicator />}
              {primary}
            </Button>
          )}
        </>
      }
    >
      <div className="repository-connection-summary">
        <dl className="repository-connection-details">
          <div>
            <dt>Source</dt>
            <dd>{source.repository?.fullName ?? source.name}</dd>
          </div>
          {folderPath && (
            <div>
              <dt>Folder</dt>
              <dd className="repository-connection-folder">
                <span>{folderPath}</span>
                {!authorization &&
                  !initialPath &&
                  !alreadyConnected &&
                  primary !== "Choose folder" && (
                    <Button
                      size="sm"
                      className="repository-source-options"
                      aria-label="Change folder"
                      disabled={busy}
                      onClick={() => void run(chooseFolder)}
                    >
                      Change
                    </Button>
                  )}
              </dd>
            </div>
          )}
          {found && !matching && !alreadyConnected && (
            <div>
              <dt>Found</dt>
              <dd>{found}</dd>
            </div>
          )}
        </dl>
      </div>
      {authorization ? (
        <RepositoryAuthorization controller={controller} />
      ) : (
        <p role="status" className={status ? undefined : "sr-only"}>
          {status}
        </p>
      )}
      {checkAccess && !authorization && (
        <details className="repository-help">
          <summary>Still need access?</summary>
          {onRequestAccess && (
            <Button size="sm" disabled={busy} onClick={onRequestAccess}>
              Request access
            </Button>
          )}
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void controller.run(controller.connectGitHub)}
          >
            Connect another GitHub account
          </Button>
        </details>
      )}
    </Modal>
  );
}
