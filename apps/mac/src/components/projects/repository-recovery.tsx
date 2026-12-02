import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { TextField } from "../ui/text-field.js";
import type { RepositorySource } from "./repository-picker.js";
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
  expectedRemoteKey?: string;
  expectedRevision?: number;
};

export type RecoverySelection = { path?: string; previousRemote: string };

export function RepositoryRecovery({
  source,
  projectId,
  owner,
  call,
  onClose,
  onConnected,
  onGitHub,
  onAddRepository,
  selection,
}: {
  source: RepositorySource;
  projectId: string;
  owner: boolean;
  call: RepositoryController["call"];
  onClose: (selection: RecoverySelection) => void;
  onConnected: () => void;
  onGitHub: (selection: RecoverySelection) => void;
  onAddRepository?: () => void;
  selection?: RecoverySelection;
}) {
  const [path, setPath] = useState(selection?.path ?? source.path ?? undefined);
  const [previousRemote, setPreviousRemote] = useState(
    selection?.previousRemote ?? "",
  );
  const [verification, setVerification] = useState<Verification>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [copied, setCopied] = useState(false);
  const [repairDetails, setRepairDetails] = useState(Boolean(previousRemote));
  const matching = verification?.matchingSource;
  const found =
    verification?.repository?.fullName ?? verification?.checkoutRemote;
  const state = verification?.state;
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

  async function run(task: () => Promise<void>) {
    setError("");
    setCopied(false);
    setBusy(true);
    try {
      await task();
    } catch (error) {
      setError(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function verify(folder: string) {
    setVerification(undefined);
    const result = await call<Verification>("verify-source-folder", {
      projectId,
      sourceId: source.id,
      path: folder,
      ...(previousRemote.trim() && { previousRemote: previousRemote.trim() }),
    });
    setVerification(result);
    if (result.state === "needs-owner" && owner) setRepairDetails(true);
  }

  async function chooseFolder() {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Choose a repository folder",
      defaultPath: path,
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
        ...(previousRemote.trim() && { previousRemote: previousRemote.trim() }),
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

  const canConnect = state === "verified" || repairable || Boolean(matching);
  const canCheck = Boolean(path) && (state !== "different" || repairDetails);
  const primary = repairable
    ? "Repair and connect"
    : matching
      ? "Connect matching source"
      : canConnect
        ? "Connect folder"
        : !canCheck
          ? "Choose folder"
          : state === "unavailable"
            ? "Retry verification"
            : "Check folder";
  const later = () => {
    if (!busy) onClose({ path, previousRemote });
  };

  return (
    <Modal
      title="Connect repository folder"
      className="repository-dialog"
      closeDisabled={busy}
      onClose={later}
      error={error}
      fullWidthError
      footer={
        <>
          <Button size="sm" disabled={busy} onClick={later}>
            Do this later
          </Button>
          {canCheck && (
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void run(chooseFolder)}
            >
              Choose another folder
            </Button>
          )}
          <Button
            size="sm"
            variant="primary"
            disabled={busy}
            onClick={() =>
              void run(
                canConnect
                  ? connect
                  : canCheck
                    ? () => verify(path!)
                    : chooseFolder,
              )
            }
          >
            {busy && <ActivityIndicator />}
            {primary}
          </Button>
        </>
      }
    >
      <p className="break-all">
        Source · {source.repository?.fullName ?? source.name}
      </p>
      {path && <p className="break-all">Folder · {path}</p>}
      <p role="status">
        {state === "verified"
          ? "This folder matches the saved repository."
          : matching
            ? `This folder matches ${matching.name} in this project.`
            : repairable
              ? previousRemote.trim()
                ? `GitHub verified ${repairable.fullName}. Repair links this repository for the project and keeps the source’s shared history.`
                : `GitHub verified the saved address as ${repairable.fullName}. Confirm this is the original repository before linking it for the project.`
              : state === "different"
                ? (verification?.message ??
                  "This folder belongs to a different repository. Choose the original checkout, or add this repository as a separate source.")
                : state === "needs-owner"
                  ? owner
                    ? "Enter the original GitHub repository to check whether it moved. You can also choose the original checkout."
                    : "A project owner can verify the original repository and repair this source. You can continue with other sources."
                  : state === "unavailable"
                    ? "Orka couldn’t verify this folder yet. Your selection is ready to retry."
                    : "Choose a checkout for this source. Orka will check the repository before connecting it."}
      </p>
      {(state === "different" || state === "needs-owner") &&
        found &&
        !matching && <p className="break-all">Found · {found}</p>}
      {verification?.state === "unavailable" &&
        verification.reason !== "retry" &&
        verification.reason && (
          <Button
            size="sm"
            disabled={busy}
            onClick={() => onGitHub({ path, previousRemote })}
          >
            {verification.reason === "github-sign-in"
              ? "Connect GitHub"
              : "Check GitHub access"}
          </Button>
        )}
      {state === "different" && !matching && owner && onAddRepository && (
        <Button size="sm" disabled={busy} onClick={onAddRepository}>
          Add as separate source
        </Button>
      )}
      {verification?.state === "needs-owner" && !owner && (
        <Button
          size="sm"
          disabled={busy}
          onClick={() =>
            void run(async () => {
              await navigator.clipboard.writeText(
                `Could you check the Git repository for the Orka source “${source.name}”?` +
                  (found ? ` My checkout points to ${found}.` : ""),
              );
              setCopied(true);
            })
          }
        >
          {copied ? "Copied" : "Copy details for a project owner"}
        </Button>
      )}
      {owner &&
        !source.repository &&
        !repairable &&
        (repairDetails ? (
          <TextField
            label="Original GitHub repository"
            hint="Enter its previous owner/repo or GitHub URL."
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
      {repairable && verification?.previousRemote && (
        <p className="break-all">
          Original repository · {verification.previousRemote}
        </p>
      )}
    </Modal>
  );
}
