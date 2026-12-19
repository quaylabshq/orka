import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useEffectEvent, useState } from "react";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { TextField } from "../ui/text-field.js";
import {
  RepositoryAuthorization,
  type RepositorySource,
} from "./repository-picker.js";
import type { RepositoryController } from "./use-repositories.js";

type Verification = {
  state:
    "verified" | "different" | "needs-owner" | "unavailable" | "repairable";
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

export type RecoverySelection = { path?: string; previousRemote: string };

export function RepositoryRecovery({
  source,
  projectId,
  projectName,
  owner,
  controller,
  onClose,
  onConnected,
  onRequestAccess,
  onAddRepository,
  selection,
}: {
  source: RepositorySource;
  projectId: string;
  projectName: string;
  owner: boolean;
  controller: RepositoryController;
  onClose: (selection?: RecoverySelection) => void;
  onConnected: () => void;
  onRequestAccess?: (selection: RecoverySelection) => void;
  onAddRepository?: () => void;
  selection?: RecoverySelection;
}) {
  const { call, authorization, authorizationConnectedVersion } = controller;
  const [awaitingAccess, setAwaitingAccess] = useState(false);
  const [path, setPath] = useState(
    selection?.path ??
      (source.folderState === "reconnect"
        ? undefined
        : (source.path ?? undefined)),
  );
  const [previousRemote, setPreviousRemote] = useState(
    selection?.previousRemote ?? "",
  );
  const [verification, setVerification] = useState<Verification>();
  const [pending, setPending] = useState<"primary" | "check-again">();
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const [repairDetails, setRepairDetails] = useState(Boolean(previousRemote));
  const matching = verification?.matchingSource;
  const alreadyConnected = verification?.alreadyConnected;
  const folderPath = alreadyConnected?.path ?? path;
  const found =
    verification?.repository?.fullName ?? verification?.checkoutRemote;
  const state = verification?.state;
  const busy = pending !== undefined || controller.busy;
  const signIn =
    state === "unavailable" && verification?.reason === "github-sign-in";
  const checkAccess =
    state === "unavailable" && verification?.reason === "github-access";
  const needsOwner = state === "needs-owner" && !owner;
  const repairable =
    owner &&
    verification?.state === "repairable" &&
    verification.repository &&
    verification.expectedRemoteKey !== undefined &&
    verification.expectedRevision !== undefined
      ? {
          expectedRemoteKey: verification.expectedRemoteKey,
          expectedRevision: verification.expectedRevision,
          expectedRepositoryId: verification.repository.id,
          fullName: verification.repository.fullName,
        }
      : null;

  async function run(
    task: () => Promise<void>,
    action: NonNullable<typeof pending> = "primary",
  ) {
    setError("");
    setCopied(false);
    setPending(action);
    try {
      await task();
    } catch (error) {
      setError(String(error));
    } finally {
      setPending(undefined);
    }
  }

  async function verify(folder: string) {
    setAwaitingAccess(false);
    if (!needsOwner || folder !== path) setVerification(undefined);
    const result = await call<Verification>("verify-source-folder", {
      projectId,
      sourceId: source.id,
      path: folder,
      ...(previousRemote.trim() && { previousRemote: previousRemote.trim() }),
    });
    setVerification(result);
    if (result.state === "needs-owner" && owner) setRepairDetails(true);
  }

  const recheck = useEffectEvent(() => {
    if (path && !pending && !authorization && (checkAccess || signIn))
      void run(() => verify(path));
  });
  useEffect(() => {
    if (!awaitingAccess) return;
    const onFocus = () => recheck();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [awaitingAccess]);
  useEffect(() => {
    if (authorizationConnectedVersion) recheck();
  }, [authorizationConnectedVersion]);

  async function manageAccess() {
    const status =
      controller.status ??
      (await call<{ installationUrl: string }>("status", {}));
    setAwaitingAccess(true);
    try {
      await controller.openGitHub(status.installationUrl);
    } catch (error) {
      setAwaitingAccess(false);
      throw error;
    }
  }

  async function chooseFolder() {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Choose a repository folder",
      defaultPath: folderPath,
    });
    if (!selected) return;
    setPath(selected);
    await verify(selected);
  }

  async function connect() {
    if (!path) return;
    if (repairable) {
      await call("repair-source-folder", {
        projectId,
        sourceId: source.id,
        path,
        previousRemote: verification?.previousRemote ?? previousRemote.trim(),
        expectedRemoteKey: repairable.expectedRemoteKey,
        expectedRevision: repairable.expectedRevision,
        expectedRepositoryId: repairable.expectedRepositoryId,
      });
    } else {
      await call("connect-source-folder", {
        projectId,
        sourceId: matching?.id ?? source.id,
        path,
      });
    }
    onConnected();
  }

  async function copyOwnerRequest() {
    const request = [
      `Could you verify the GitHub repository for the “${source.name}” source in the “${projectName}” Thencee project?`,
      ...(found ? [`My checkout points to ${found}.`] : []),
      "In Thencee, select the project and open Settings → General. Under Source folders, open this source’s options and choose Repair connection (or Locate Folder or Reconnect folder, if shown). Select a checkout. If the repository moved, enter its original GitHub repository to verify the move.",
      "Please let me know when I can check my folder again.",
    ].join("\n\n");
    try {
      await navigator.clipboard.writeText(request);
      setCopied(true);
    } catch {
      setError("Couldn’t copy the request. Try again.");
    }
  }

  const canConnect = state === "verified" || repairable || Boolean(matching);
  const canCheck = Boolean(path) && (state !== "different" || repairDetails);
  function primaryAction(): [string, () => void] {
    if (alreadyConnected) return ["Done", dismiss];
    if (signIn)
      return [
        "Connect GitHub",
        () => void controller.run(controller.connectGitHub),
      ];
    if (checkAccess && !awaitingAccess)
      return ["Check GitHub access", () => void run(manageAccess)];
    if (canConnect) {
      const label = repairable
        ? "Repair and connect"
        : matching
          ? "Connect matching source"
          : "Connect folder";
      return [label, () => void run(connect)];
    }
    if (needsOwner)
      return ["Copy request for owner", () => void run(copyOwnerRequest)];
    if (!canCheck || !path)
      return ["Choose folder", () => void run(chooseFolder)];
    return [
      state === "unavailable" ? "Retry" : "Check folder",
      () => void run(() => verify(path)),
    ];
  }
  const originalRemote = verification?.previousRemote ?? previousRemote.trim();
  const movedRemote =
    repairable &&
    originalRemote &&
    originalRemote.toLowerCase() !== repairable.fullName.toLowerCase();
  function folderStatus() {
    if (alreadyConnected)
      return `Already connected as ${alreadyConnected.name}.`;
    if (matching) return `Matches ${matching.name}.`;
    if (state === "verified") return "Repository matches.";
    if (repairable)
      return movedRemote
        ? "Links the repository to this project and keeps shared history."
        : "Confirm the original repository to link it for the project and keep shared history.";
    if (state === "different")
      return (
        verification?.message ??
        "This folder belongs to a different repository."
      );
    if (needsOwner)
      return copied
        ? "Request copied. Send it to a project owner, then check again after they verify the repository."
        : "Ask a project owner to verify this repository. Check again after they finish.";
    if (state === "needs-owner")
      return "Enter the original repository so GitHub can confirm the move.";
    if (signIn) return "Sign in to GitHub to verify this folder.";
    if (checkAccess)
      return "Allow access to this repository on GitHub. We’ll check this folder when you return.";
    if (state === "unavailable") return "Couldn’t verify this folder.";
    return "";
  }

  const dismiss = () => {
    if (busy) return;
    if (authorization) void controller.run(controller.cancelAuthorization);
    onClose(alreadyConnected ? undefined : { path, previousRemote });
  };

  const [primary, onPrimary] = primaryAction();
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
          {!alreadyConnected && (
            <Button size="sm" disabled={busy} onClick={dismiss}>
              Later
            </Button>
          )}
          {needsOwner && path && (
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void run(() => verify(path), "check-again")}
            >
              {pending === "check-again" && <ActivityIndicator />}
              Check again
            </Button>
          )}
          {!authorization && (
            <Button
              size="sm"
              variant="primary"
              disabled={busy}
              onClick={onPrimary}
            >
              {pending === "primary" && <ActivityIndicator />}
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
                {!authorization && (canCheck || canConnect) && (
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
          {repairable ? (
            <div>
              <dt>Repository</dt>
              <dd>
                {movedRemote && (
                  <>
                    {originalRemote} <span aria-hidden="true">→</span>
                    <span className="sr-only"> to </span>{" "}
                  </>
                )}
                {repairable.fullName}
              </dd>
            </div>
          ) : (
            (state === "different" || state === "needs-owner") &&
            found &&
            !matching && (
              <div>
                <dt>Found</dt>
                <dd>{found}</dd>
              </div>
            )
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
            <Button
              size="sm"
              disabled={busy}
              onClick={() => onRequestAccess({ path, previousRemote })}
            >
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
      {state === "different" && !matching && owner && onAddRepository && (
        <Button size="sm" disabled={busy} onClick={onAddRepository}>
          Add as separate source
        </Button>
      )}
      {owner &&
        !signIn &&
        !checkAccess &&
        !source.repository &&
        !repairable &&
        !alreadyConnected &&
        (repairDetails ? (
          <TextField
            label="Original GitHub repository"
            hint="Previous owner/repository or GitHub URL."
            value={previousRemote}
            maxLength={300}
            disabled={busy}
            onChange={(event) => {
              setPreviousRemote(event.target.value);
              setVerification(undefined);
            }}
          />
        ) : (
          <Button
            size="sm"
            disabled={busy}
            onClick={() => setRepairDetails(true)}
          >
            My repository moved
          </Button>
        ))}
    </Modal>
  );
}
