import {
  CircleCheckIcon,
  CloudOffIcon,
  LoaderIcon,
  TriangleAlertIcon,
} from "lucide-react";
import { useEffect, useState } from "react";

export type SyncPillState = "syncing" | "synced" | "offline" | "attention";
export const SYNCED_PILL_MS = 4000;

const labels: Record<SyncPillState, string> = {
  syncing: "Syncing",
  synced: "Synced",
  offline: "Offline",
  attention: "Needs attention",
};

export function SyncPill({
  state,
  quiet,
}: {
  state: SyncPillState | null;
  quiet?: boolean;
}) {
  const [seen, setSeen] = useState(state);
  const [over, setOver] = useState(state === "synced");
  if (seen !== state) {
    setSeen(state);
    if (state !== "synced") setOver(false);
  }
  useEffect(() => {
    if (state !== "synced") return;
    const timer = setTimeout(() => setOver(true), SYNCED_PILL_MS);
    return () => clearTimeout(timer);
  }, [state]);
  if (!state || (state === "synced" && over)) return null;
  const props = { strokeWidth: 1.75, "aria-hidden": true } as const;
  return (
    <span
      className={`ob-state ob-state--${state}`}
      role={quiet ? undefined : "status"}
    >
      {state === "syncing" ? (
        <LoaderIcon {...props} className="ob-spin" />
      ) : state === "synced" ? (
        <CircleCheckIcon
          className="ob-done-mark"
          size={12}
          strokeWidth={1.75}
          aria-hidden="true"
        />
      ) : state === "offline" ? (
        <CloudOffIcon {...props} />
      ) : (
        <TriangleAlertIcon {...props} />
      )}
      <span className={state === "syncing" ? "ob-shimmer" : undefined}>
        {labels[state]}
      </span>
    </span>
  );
}
