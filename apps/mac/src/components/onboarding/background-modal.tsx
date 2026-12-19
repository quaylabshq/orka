import { PanelTopIcon, RefreshCwIcon, UsersIcon } from "lucide-react";
import React, { useEffect, useRef } from "react";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";

export type BackgroundModalState = "ask" | "turning" | "settings";

export function BackgroundSyncModal({
  state,
  solo,
  toast,
  onTurnOn,
  onOpenSettings,
  onNotNow,
}: {
  state: BackgroundModalState;
  solo: boolean;
  toast?: React.ReactNode;
  onTurnOn: () => void;
  onOpenSettings: () => void;
  onNotNow: () => void;
}) {
  const settings = state === "settings";
  const turning = state === "turning";
  const primary = useRef<HTMLButtonElement>(null);
  const was = useRef(state);
  useEffect(() => {
    if (was.current === "turning" && state !== "turning")
      primary.current?.focus();
    was.current = state;
  }, [state]);
  const title = settings
    ? "Allow Thencee in System Settings"
    : solo
      ? "Always have the latest in every agent?"
      : "Always have the latest from your team?";
  const lines = settings
    ? [
        "Open Login Items & Extensions",
        "Turn on Thencee under Allow in the Background",
        "Return here and sync starts",
      ]
    : [
        "Syncs even when the window is closed",
        solo
          ? "Every agent gets your latest work"
          : "Shared updates sync without opening Thencee",
        "See sync status in the menu bar",
      ];
  const glyphs = [RefreshCwIcon, UsersIcon, PanelTopIcon];
  return (
    <Modal
      title={title}
      onClose={() => {
        if (!turning) onNotNow();
      }}
      className="ob-background"
      onEscapeKeyDown={(event) => {
        if (turning) event.preventDefault();
      }}
      footer={
        <>
          <Button disabled={turning} onClick={onNotNow}>
            Not now
          </Button>
          <Button
            ref={primary}
            variant="primary"
            disabled={turning}
            onClick={settings ? onOpenSettings : onTurnOn}
          >
            {settings
              ? "Open System Settings"
              : turning
                ? "Turning on…"
                : "Turn on"}
          </Button>
        </>
      }
    >
      <ul className="ob-background__lines">
        {lines.map((line, index) => {
          const Glyph = glyphs[index];
          return (
            <li key={line}>
              <span aria-hidden="true">
                <Glyph size={12} strokeWidth={1.75} />
              </span>
              {line}
            </li>
          );
        })}
      </ul>
      {toast}
    </Modal>
  );
}
