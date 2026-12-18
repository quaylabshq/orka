import { useState } from "react";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import { TextField } from "../../ui/text-field.js";
import type { Local, Provider } from "./session.js";

export function modes(source: Provider) {
  return [
    "Default",
    "Plan mode",
    "Auto mode",
    ...(source === "claude"
      ? ["Accept edits", "Bypass permissions"]
      : ["Full access"]),
  ];
}

export function modeDescription(mode: string, source: Provider) {
  switch (mode) {
    case "Full access":
    case "Bypass permissions":
      return "The agent can change files outside the project and run commands without asking. This applies to everyone who can prompt this session.";
    case "Plan mode":
      return "Explore the project and propose a plan before making changes.";
    case "Auto mode":
      return "The agent reviews requests automatically. It may still ask you to review some actions.";
    case "Accept edits":
      return "Allow file edits automatically. Other actions may need your review.";
    default:
      return source === "codex"
        ? "Allow project edits. Review requests for additional access on this Mac."
        : "Review tool requests on this Mac.";
  }
}

export function ModePicker({
  source,
  value,
  onChange,
  current,
  disabled,
}: {
  source: Provider;
  value: string;
  onChange: (mode: string) => void;
  current?: string;
  disabled?: boolean;
}) {
  return (
    <>
      <div className="live-modes" role="group" aria-label="Session mode">
        {["", ...modes(source).filter((mode) => mode !== current)].map(
          (mode) => (
            <Button
              key={mode}
              size="sm"
              disabled={disabled}
              aria-pressed={value === mode}
              variant={value === mode ? "primary" : "secondary"}
              onClick={() => onChange(mode)}
            >
              {mode || current || "Use local settings"}
            </Button>
          ),
        )}
      </div>
      {value && <p>{modeDescription(value, source)}</p>}
    </>
  );
}

export function EditSession({
  host,
  close,
  save,
}: {
  host: Local;
  close: () => void;
  save: (title: string, mode: string) => Promise<void>;
}) {
  const [title, rename] = useState(host.title);
  const [mode, select] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, show] = useState("");
  const allowed = host.control !== "watch" && host.state === "idle";
  async function apply() {
    setBusy(true);
    try {
      await save(title.trim(), mode);
      close();
    } catch (e) {
      show(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Modal
      title="Edit session"
      closeDisabled={busy}
      onClose={close}
      error={error}
      footer={
        <>
          <Button disabled={busy} onClick={close}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={
              busy ||
              !title.trim() ||
              (!mode && title.trim() === host.title) ||
              (!!mode && !allowed)
            }
            onClick={() => void apply()}
          >
            {mode ? "Confirm change" : "Save name"}
          </Button>
        </>
      }
    >
      <div className="live-form">
        <TextField
          label="Session name"
          value={title}
          maxLength={120}
          onChange={(e) => rename(e.target.value)}
        />
        <strong>Session mode</strong>
        <ModePicker
          source={host.source}
          value={mode}
          current={host.permissionMode?.split(" · ")[0]}
          onChange={select}
          disabled={busy || !allowed}
        />
        {!allowed && (
          <p>
            {host.control === "watch"
              ? "Move control to this Mac to change the mode."
              : "Finish the current turn and review pending requests before changing the mode."}
          </p>
        )}
        {host.roomId && <p>Everyone in this session will see your changes.</p>}
      </div>
    </Modal>
  );
}
