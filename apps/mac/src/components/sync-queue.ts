import type { SyncQueueEntry } from "../types.js";

/** The short state shown beside a project in the sync panel. */
export function queueStateLabel(
  entry: SyncQueueEntry,
  now = Date.now(),
): string {
  if (entry.cancelRequested) return "Stopping…";
  if (entry.state === "running") return "Syncing";
  if (entry.state === "queued") return "Queued";
  const at = entry.notBefore ? new Date(entry.notBefore).getTime() : NaN;
  if (entry.state === "scheduled") return firstSyncLabel(at, now);
  return `Retry ${retryIn(at, now)}`;
}

/** When a retry runs, as "in 3 min", "in 2 hr", "in 1 day" or "soon". */
export function retryIn(at: number, now = Date.now()): string {
  const minutes = Math.ceil((at - now) / 60_000);
  if (!Number.isFinite(minutes) || minutes <= 0) return "soon";
  if (minutes < 60) return `in ${minutes} min`;
  const hours = Math.ceil(minutes / 60);
  if (hours < 24) return `in ${hours} hr`;
  const days = Math.ceil(hours / 24);
  return `in ${days} ${days === 1 ? "day" : "days"}`;
}

/** A newly connected folder waits a few minutes before its first sync. */
export function firstSyncLabel(at: number, now = Date.now()): string {
  const minutes = Math.ceil((at - now) / 60_000);
  if (!Number.isFinite(minutes) || minutes <= 0) return "Starting shortly";
  return `Starts in ${minutes} min`;
}

export function queueScheduleTitle(entry: SyncQueueEntry): string | undefined {
  const at = entry.notBefore ? new Date(entry.notBefore) : null;
  if (!at || !Number.isFinite(at.getTime())) return undefined;
  const event = entry.state === "scheduled" ? "First sync" : "Retry";
  return `${event} scheduled for ${at.toLocaleString()}`;
}

export function lastSyncLabel(
  value: string | null | undefined,
  now: number,
): string {
  const at = value ? new Date(value).getTime() : NaN;
  if (!Number.isFinite(at)) return "Not synced yet";
  const minutes = Math.floor(Math.max(0, now - at) / 60_000);
  if (!minutes) return "Synced just now";
  if (minutes < 60) return `Synced ${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `Synced ${hours} hr ago`;
  const days = Math.floor(hours / 24);
  return `Synced ${days} ${days === 1 ? "day" : "days"} ago`;
}

/** Native replies are not guaranteed to be a list in older or mocked builds. */
export function queueEntries(value: unknown): SyncQueueEntry[] {
  return Array.isArray(value) ? (value as SyncQueueEntry[]) : [];
}
