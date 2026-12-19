import { useState } from "react";
import { Button } from "../../ui/button.js";
import { PermissionSelect } from "../../access/permission-select.js";
import { Modal } from "../../ui/modal.js";
import { TextField } from "../../ui/text-field.js";
import { usesOriginalControls, type Local, type Provider } from "./session.js";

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
      return "The agent can run commands and edit files outside the project without asking.";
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
    <PermissionSelect
      label="Session mode"
      disabled={disabled}
      value={value || "inherit"}
      onChange={(mode) => onChange(mode === "inherit" ? "" : mode)}
      options={[
        { value: "inherit", label: current || "Use local settings" },
        ...modes(source)
          .filter((mode) => mode !== current)
          .map((mode) => ({ label: mode, value: mode })),
      ]}
    />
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
  const allowed =
    host.control !== "watch" &&
    !usesOriginalControls(host) &&
    host.state === "idle";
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
      className="live-dialog"
      fullWidthError
      closeDisabled={busy}
      onClose={() => {
        if (!busy) close();
      }}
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
          disabled={busy}
          value={title}
          maxLength={120}
          onChange={(e) => rename(e.target.value)}
        />
        <div className="live-setting">
          <span>Mode</span>
          <ModePicker
            source={host.source}
            value={mode}
            current={host.permissionMode?.split(" · ")[0]}
            onChange={select}
            disabled={busy || !allowed}
          />
        </div>
        {mode && <p>{modeDescription(mode, host.source)}</p>}
        {!allowed && (
          <p>
            {usesOriginalControls(host)
              ? "Change the mode in the original session."
              : host.control === "watch"
                ? "Move this session to see its available controls."
                : "Change the mode once this turn and any reviews finish."}
          </p>
        )}
        {host.roomId && <p>Everyone in this session will see your changes.</p>}
      </div>
    </Modal>
  );
}
