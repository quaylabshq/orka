import { invoke } from "../platform/product-command.js";
import type { Snapshot } from "../../types.js";
import { LoadingRegion } from "../ui/loading-region.js";
import { EmptyState } from "../ui/empty-state.js";
import { SettingsHeading, SettingsLoadError } from "./settings-shared.js";
import { useWorkspaceQuery } from "../platform/use-workspace-query.js";

type Devices = NonNullable<Snapshot["devices"]>;
const samples: Devices = [
  {
    id: "sample-one",
    name: "Morgan’s MacBook Pro",
    seen_at: "2026-11-03T09:30:00Z",
    hardwareFamily: "laptop",
  },
  {
    id: "sample-two",
    name: "Studio Mac",
    seen_at: "2026-11-02T12:45:00Z",
    hardwareFamily: "mac-studio",
  },
];
const families = new Set([
  "laptop",
  "all-in-one",
  "mac-mini",
  "mac-studio",
  "mac-pro",
]);
export function DeviceRows({
  devices,
  deviceId,
  localHardwareFamily,
}: {
  devices: Devices;
  deviceId: string;
  localHardwareFamily?: string | null;
}) {
  return (
    <ul className="settings-group settings-device-list">
      {devices.map((device) => {
        const family =
          device.id === deviceId && families.has(localHardwareFamily ?? "")
            ? localHardwareFamily
            : device.hardwareFamily;
        return (
          <li className="settings-device-row" key={device.id}>
            <img
              src={`/devices/${families.has(family ?? "") ? family : "generic"}.png`}
              width={48}
              height={48}
              alt=""
              loading="lazy"
            />
            <div>
              <div className="settings-identity-name">
                <strong>{device.name?.trim() || "Unnamed Mac"}</strong>
                {device.id === deviceId && (
                  <span className="settings-device-label">This Mac</span>
                )}
              </div>
              <p>
                Last seen{" "}
                {device.seen_at && Number.isFinite(Date.parse(device.seen_at))
                  ? new Date(device.seen_at).toLocaleString()
                  : "unavailable"}
              </p>
            </div>
          </li>
        );
      })}
    </ul>
  );
}
export function SettingsDeviceScreen({ state }: { state: Snapshot }) {
  const user = state.user,
    service = state.config?.apiUrl;
  const load = async () => {
    const devices = await invoke<Devices>("settings_command", {
      action: "devices",
      context: { user, service },
    });
    if (!Array.isArray(devices))
      throw new Error("The service returned an invalid device list.");
    return devices;
  };
  const query = useWorkspaceQuery(
    ["devices"],
    load,
    Array.isArray(state.devices) ? state.devices : null,
    JSON.stringify(state.devices),
  );
  return (
    <>
      <SettingsHeading
        title="Devices"
        warnings={[
          ...(query.error && query.data
            ? [
                {
                  id: "devices-refresh",
                  label: "Refresh failed",
                  title: "Couldn’t refresh your Macs",
                  description: "The list shows what Thencee found last time.",
                  action: {
                    label: "Try again",
                    onAction: () => void query.refresh(),
                    retry: { fixed: "Macs refreshed." },
                  },
                },
              ]
            : []),
          ...(query.extended
            ? [
                {
                  id: "devices-slow",
                  label: "Still loading",
                  title: "Still checking your Macs",
                  description: "You can use the other settings meanwhile.",
                },
              ]
            : []),
        ]}
      />
      <LoadingRegion
        id="settings-devices"
        label="Loading your Macs…"
        data={query.data}
        sample={samples}
        loading={!query.data && query.loading}
        empty={query.data?.length === 0}
        emptyMessage={
          <EmptyState size="compact" heading="h3" title="No Macs to show" />
        }
        error={
          !query.data && query.error ? (
            <SettingsLoadError
              title="Couldn’t load your Macs"
              onRetry={() => void query.refresh()}
            />
          ) : undefined
        }
      >
        {(devices) => (
          <DeviceRows
            devices={devices}
            deviceId={state.deviceId}
            localHardwareFamily={state.localHardwareFamily}
          />
        )}
      </LoadingRegion>
    </>
  );
}
