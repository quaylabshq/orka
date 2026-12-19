import React, { useState } from "react";
import { sourceName } from "../../projects/source-label.js";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import { live, type Scope } from "./session.js";

export function SharedDesktop({
  scope,
  help = false,
}: {
  scope: Scope;
  help?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const name = sourceName("codex");
  const close = () => {
    if (!busy) setOpen(false);
  };

  async function launch() {
    setBusy(true);
    setError("");
    try {
      await live(scope, "launch-desktop");
      setOpen(false);
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <Button
        size="sm"
        variant="tertiary"
        onClick={() => {
          setError("");
          setOpen(true);
        }}
      >
        {help ? "Shared control" : `Launch ${name} with Live`}
      </Button>
      {open && (
        <Modal
          className="live-dialog"
          title="Shared control"
          onClose={close}
          closeDisabled={busy}
          error={error}
          fullWidthError
          footer={
            help ? (
              <Button variant="primary" onClick={close}>
                Done
              </Button>
            ) : (
              <>
                <Button disabled={busy} onClick={close}>
                  Cancel
                </Button>
                <Button
                  disabled={busy}
                  variant="primary"
                  onClick={() => void launch()}
                >
                  {busy ? "Launching…" : "Launch with Live"}
                </Button>
              </>
            )
          }
        >
          <div className="live-form">
            {help ? (
              <>
                <p>
                  Stop ends the reply. {name} can keep control of this session
                  until it quits. Send your message here once. Live will start
                  it when the session is released.
                </p>
                <p>
                  Next time, choose Launch {name} with Live on the Live home
                  screen. Both apps will use the same local server so your next
                  message can start immediately after Stop.
                </p>
              </>
            ) : (
              <>
                <p>
                  Launch {name} when it’s closed. Both apps will use the same
                  local server so you can continue here after Stop. Your chats
                  stay private until you share them.
                </p>
                <p>
                  Use this option each time you reopen the app. It starts the
                  server if needed. Some desktop-only tools may be unavailable.
                </p>
              </>
            )}
          </div>
        </Modal>
      )}
    </>
  );
}
