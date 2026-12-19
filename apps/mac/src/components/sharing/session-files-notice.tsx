import { useState } from "react";
import { invoke } from "../platform/product-command.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";

export function SessionFilesNotice({
  user,
  service,
}: {
  user: string;
  service: string;
}) {
  const [dismissed, setDismissed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string>();
  if (dismissed) return null;

  async function acknowledge() {
    setSaving(true);
    setError(undefined);
    try {
      await invoke("settings_command", {
        action: "acknowledge-session-files-notice",
        context: { user, service },
      });
      setDismissed(true);
    } catch {
      setError("Couldn’t save your choice. Try again.");
    } finally {
      setSaving(false);
    }
  }

  return (
    <Modal
      title="File paths in automatic sharing"
      size="compact"
      closeButton={false}
      dismissOnBackdrop={false}
      onClose={() => {
        if (!saving) setDismissed(true);
      }}
      description="Automatically shared sessions include project file paths, which teammates can see. Sharing continues either way."
      error={error}
      progress={saving ? "Saving…" : undefined}
      footer={
        <>
          <Button disabled={saving} onClick={() => setDismissed(true)}>
            Close
          </Button>
          <Button
            variant="primary"
            disabled={saving}
            onClick={() => void acknowledge()}
          >
            Don’t show again
          </Button>
        </>
      }
    />
  );
}
