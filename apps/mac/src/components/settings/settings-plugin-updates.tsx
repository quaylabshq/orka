import { useCallback, useEffect, useState } from "react";
import { ActivityIndicator } from "../ui/activity-indicator.js";
import { Button } from "../ui/button.js";
import { invoke } from "../platform/product-command.js";

const hostNames = {
  codex: "Codex",
  claude: "Claude Code",
} as const;

interface PluginHostUpdate {
  host: keyof typeof hostNames;
  status:
    | "not_installed"
    | "update_available"
    | "up_to_date"
    | "managed_elsewhere"
    | "disabled"
    | "unavailable"
    | "updated"
    | "error";
  installedVersion: string | null;
}

export interface PluginUpdateStatus {
  bundledVersion: string;
  hosts: PluginHostUpdate[];
}

const statusLabels: Record<PluginHostUpdate["status"], string> = {
  not_installed: "No installation managed by Orka",
  update_available: "Update available",
  up_to_date: "Up to date",
  managed_elsewhere: "Update from its original marketplace",
  disabled: "Enable the plugin in Codex to update it here",
  unavailable: "Plugin controls unavailable",
  updated: "Updated",
  error: "Couldn’t update",
};

type Action = "check" | "update";

export function SettingsPluginUpdates() {
  const [report, setReport] = useState<PluginUpdateStatus | null>(null);
  const [pending, setPending] = useState<Action | null>("check");
  const [failed, setFailed] = useState<Action | null>(null);

  const run = useCallback(async (action: Action) => {
    setPending(action);
    setFailed(null);
    try {
      const result = await invoke<PluginUpdateStatus>(
        action === "check" ? "plugin_update_status" : "update_orka_plugins",
      );
      setReport((previous) => {
        if (action === "check" || !previous) return result;
        return {
          ...result,
          hosts: result.hosts.map<PluginHostUpdate>((host) => {
            const old = previous.hosts.find(
              (entry) => entry.host === host.host,
            );
            if (
              host.status === "unavailable" &&
              (old?.status === "update_available" || old?.status === "error")
            ) {
              return { ...host, status: "error" };
            }
            // An assistant updated on the first attempt can report as current on retry.
            if (
              host.status === "up_to_date" &&
              old?.status === "updated" &&
              old.installedVersion === host.installedVersion
            ) {
              return { ...host, status: "updated" };
            }
            return host;
          }),
        };
      });
    } catch {
      setFailed(action);
    } finally {
      setPending(null);
    }
  }, []);

  useEffect(() => {
    void run("check");
  }, [run]);

  const hasUpdate = report?.hosts.some(
    ({ status }) => status === "update_available",
  );
  const hasFailure = report?.hosts.some(({ status }) => status === "error");
  const reopen = report?.hosts
    .filter(({ status }) => status === "updated")
    .map(({ host }) => hostNames[host]);
  let buttonText = "Update Orka Plugin";
  if (pending === "update") buttonText = "Updating…";
  else if (failed === "check") buttonText = "Retry check";
  else if (failed === "update" || hasFailure)
    buttonText = "Retry plugin update";

  return (
    <section
      className="settings-group connector-card"
      aria-labelledby="connector-updates-title"
    >
      <div className="connector-card-section connector-plugin-update-header">
        <div>
          <h3 id="connector-updates-title">Orka plugin</h3>
          <p
            role={failed === "check" ? "alert" : undefined}
            aria-live={failed === "check" ? undefined : "polite"}
          >
            {report
              ? `Version ${report.bundledVersion} included with Orka`
              : pending === "check"
                ? "Checking installed plugins…"
                : "Couldn’t check installed plugins."}
          </p>
        </div>
        <Button
          className="connector-action-button"
          size="sm"
          disabled={pending !== null || !(hasUpdate || hasFailure || failed)}
          onClick={() => void run(failed === "check" ? "check" : "update")}
        >
          {pending === "update" && <ActivityIndicator />}
          {buttonText}
        </Button>
      </div>
      {report && (
        <dl
          className="connector-card-section connector-plugin-update-status"
          aria-live="polite"
        >
          {report.hosts.map(({ host, installedVersion, status }) => (
            <div key={host}>
              <dt>{hostNames[host]}</dt>
              <dd>
                {installedVersion ? `${installedVersion} · ` : ""}
                {statusLabels[status]}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {reopen?.length ? (
        <div className="connector-card-section">
          <p aria-live="polite">
            Reopen {reopen.join(" and ")} to use the update.
          </p>
        </div>
      ) : null}
      {failed === "update" && (
        <div className="connector-card-section">
          <p role="alert">Couldn’t finish updating the Orka plugin.</p>
        </div>
      )}
    </section>
  );
}
