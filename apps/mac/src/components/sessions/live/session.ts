import { useCallback, useEffect, useEffectEvent, useState } from "react";
import { replaceEqualDeep } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { createRequestId } from "../../../lib/request-id.js";
import { invoke } from "../../platform/product-command.js";

export type Account = { accountId: string; serviceOrigin: string };
export type Scope = Account & { projectId: string };
export type Provider = "claude" | "codex";
export type Message = {
  images?: string[];
  role: "assistant" | "user";
  text: string;
  authorName?: string;
  authorId?: string;
  files?: string[];
};
export type Command = {
  images?: string[];
  id: string;
  revision: number;
  authorId: string;
  authorName: string;
  text: string;
  status:
    | "queued"
    | "steering"
    | "claimed"
    | "unknown"
    | "sent"
    | "canceled"
    | "expired"
    | "failed";
  dueAt?: string;
};
type Connection = {
  source: Provider;
  title: string;
  state: "idle" | "working" | "approval" | "offline" | "ended";
  control: "watch" | "steer" | "redirect";
  turnId?: string;
  accountMode?: string;
  permissionMode?: string;
  activity?: string;
};
export type Room = Connection & {
  supportsImages?: boolean;
  roomId: string;
  ownerName: string;
  ownerId: string;
  canPrompt: boolean;
  collaborate: boolean;
  blocked?: string[];
  members?: {
    userId: string;
    name: string;
    canPrompt: boolean;
    hidden?: boolean;
    canHide?: boolean;
  }[];
};
export type Evidence = {
  path: string;
  revision: string;
  position: number;
  kind: "excerpt" | "diff";
  text: string;
  line: number;
};
export type Snapshot = {
  catalog?: import("./live-controls.js").LiveCatalog;
  catalogRevision?: string;
  timeline?: import("./live-controls.js").Timeline;
  participants?: { userId: string; name: string }[];
  canNote?: boolean;
  notes?: { id: string; position: number; text: string; authorName: string }[];
  evidence?: (Evidence & { id: string })[];
  room: Room;
  messages: Message[];
  partial?: string;
  commands: Command[];
  cursor: number;
};
export type PlanQuestion = {
  id: string;
  header: string;
  question: string;
  options: { label: string; description?: string }[];
  multiSelect: boolean;
  allowOther: boolean;
  secret?: boolean;
};
export type Local = Connection & {
  catalog?: import("./live-controls.js").LiveCatalog;
  catalogRevision?: string;
  pendingShare?: boolean;
  timeline?: import("./live-controls.js").Timeline;
  integrations?: boolean;
  commands?: Command[];
  localId: string;
  running?: boolean;
  folder?: string;
  continued?: boolean;
  sourceTurnId?: string | null;
  forkedMidTurn?: boolean;
  connection?: "shared" | "peer" | "queue" | null;
  deliveryPaused?: boolean;
  pendingDelivery?: boolean;
  waitingForRelease?: boolean;
  roomId?: string;
  shareable: boolean;
  review: string;
  messages: Message[];
  partial?: string;
  approval?: { id: string; description: string; questions?: PlanQuestion[] };
  warning?: string;
  error?: string;
};
export function usesOriginalControls(host?: Local) {
  return host?.connection === "peer" || host?.connection === "queue";
}

export type Directory = {
  open: Pick<
    Local,
    "localId" | "title" | "source" | "roomId" | "running" | "continued"
  >[];
  sessions: {
    resourceId: string;
    title: string;
    source: Provider;
    observed: boolean;
    updatedAt?: string;
  }[];
  errors: string[];
  refreshPending?: boolean;
};
export type Selection =
  { localId: string; roomId?: never } | { roomId: string; localId?: never };
export type Alert = Pick<Command, "id" | "revision" | "authorName" | "text"> & {
  roomId: string;
  projectId: string;
  title: string;
  imageCount?: number;
  expires: number;
};

function displayName(value: string) {
  return /^(?:Member [a-f0-9]{8}|[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/i.test(
    value,
  )
    ? "Teammate"
    : value;
}

export async function live<T>(
  scope: Scope | Account,
  action: string,
  data: Record<string, unknown> = {},
) {
  const result = await invoke<T>("live_command", {
    action,
    input: { ...data, ...scope },
  });
  if (["list", "alerts", "read"].includes(action)) {
    const snapshot = result as Partial<Snapshot> & { rooms?: Room[] };
    for (const room of snapshot.rooms ??
      (snapshot.room ? [snapshot.room] : [])) {
      room.ownerName = displayName(room.ownerName);
      for (const member of room.members ?? [])
        member.name = displayName(member.name);
    }
    for (const p of snapshot.participants ?? []) p.name = displayName(p.name);
    for (const row of [
      ...(snapshot.commands ?? []),
      ...(snapshot.messages ?? []),
      ...(snapshot.notes ?? []),
      ...(Array.isArray(result) ? (result as Alert[]) : []),
    ]) {
      if (row.authorName) row.authorName = displayName(row.authorName);
    }
  }
  if (["share", "end", "cancel"].includes(action)) notify({ kind: "alerts" });
  return result;
}

type Feed = "team" | "local" | "alerts" | "catalog";
type Invalidation = { projectId?: string; kind: Feed | "lost" | "unavailable" };
const listeners = new Set<(event: Invalidation) => void>();
function notify(event: Invalidation) {
  for (const receive of listeners) receive(event);
}

export function useLiveEvents() {
  useEffect(() => {
    let active = true;
    const cleanup = listen<Invalidation>("live-change", ({ payload }) => {
      if (active) notify(payload);
    })
      .then((stop) => {
        if (active) {
          notify({ kind: "alerts" });
          notify({ kind: "team" });
          notify({ kind: "local" });
        }
        return stop;
      })
      .catch(() => undefined);
    return () => {
      active = false;
      void cleanup.then((stop) => stop?.());
    };
  }, []);
}

export function useSubscription(
  { projectId, accountId, serviceOrigin }: Scope,
  catalog = true,
) {
  const [status, show] = useState("");
  useEffect(() => {
    const scope = { projectId, accountId, serviceOrigin };
    const input = { subscription: createRequestId(), catalog };
    let active = true;
    const receive = (event: Invalidation) => {
      if (event.projectId !== projectId) return;
      if (event.kind === "lost") show("Reconnecting to Live…");
      if (event.kind === "unavailable") show("Team Live is unavailable.");
      if (event.kind === "team") show("");
    };
    listeners.add(receive);
    const start = live(scope, "subscribe", input).catch(() => {
      if (active) show("Team Live is unavailable.");
    });
    return () => {
      listeners.delete(receive);
      active = false;
      void start.then(() => live(scope, "unsubscribe", input)).catch(() => {});
    };
  }, [projectId, accountId, serviceOrigin, catalog]);
  return status;
}

export function useFeed<T>(
  load: (last: T | undefined) => Promise<T>,
  kind: Feed,
  key: string | undefined,
  projectId?: string,
  initial?: T,
) {
  const [result, set] = useState<
    { key: string; value?: T; error?: string } | undefined
  >(() => (key && initial ? { key, value: initial } : undefined));
  const read = useEffectEvent(load);
  const [revision, bump] = useState(0);
  useEffect(() => {
    if (!key) return;
    const currentKey = key;
    let active = true;
    let loading = false;
    let dirty = false;
    let last: T | undefined;
    let timer: number | undefined;
    async function refresh() {
      if (!active || loading) return;
      dirty = false;
      loading = true;
      try {
        const next = await read(last);
        last = next;
        if (active)
          set((previous) => {
            const value =
              previous?.key === currentKey
                ? replaceEqualDeep(previous.value, next)
                : next;
            return previous?.key === currentKey &&
              previous.value === value &&
              previous.error === undefined
              ? previous
              : { key: currentKey, value };
          });
      } catch (error) {
        last = undefined;
        if (active) set({ key: currentKey, error: String(error) });
      } finally {
        loading = false;
        if (active && dirty) schedule();
      }
    }
    function schedule() {
      dirty = true;
      if (loading || timer !== undefined) return;
      timer = window.setTimeout(
        () => {
          timer = undefined;
          void refresh();
        },
        kind === "catalog" ? 65 : kind === "team" ? 100 : 0,
      );
    }
    const receive = (event: Invalidation) => {
      if (projectId && event.projectId && event.projectId !== projectId) return;
      if (
        event.kind === kind ||
        (kind === "team" && event.kind === "unavailable")
      )
        schedule();
    };
    listeners.add(receive);
    void refresh();
    return () => {
      active = false;
      listeners.delete(receive);
      window.clearTimeout(timer);
    };
  }, [key, kind, projectId, revision]);
  const refresh = useCallback(() => bump((i) => i + 1), []);
  const replace = useCallback(
    (value: T) => {
      if (key) set({ key, value });
    },
    [key],
  );
  return {
    ...(result?.key === key ? result : undefined),
    refresh,
    replace,
  };
}

export function extend(previous: Snapshot | undefined, delta: Snapshot) {
  const messages = [...(previous?.messages ?? []), ...delta.messages];
  if (
    messages.length !== delta.cursor ||
    (previous && previous.room.roomId !== delta.room.roomId)
  )
    throw new Error("Refreshing the shared conversation…");
  const catalog =
    delta.catalog ??
    (delta.catalogRevision &&
    delta.catalogRevision === previous?.catalogRevision
      ? previous?.catalog
      : undefined);
  return { ...delta, messages, catalog };
}

export async function readConversation(
  scope: Scope,
  roomId: string,
  last?: Snapshot,
): Promise<Snapshot> {
  const read = (cursor: number) =>
    live<Snapshot>(scope, "read", {
      roomId,
      cursor,
      ...(cursor && last?.catalog && last.catalogRevision
        ? { catalogRevision: last.catalogRevision }
        : {}),
    });
  if (last?.cursor && last.room.roomId === roomId) {
    const delta = await read(last.cursor).catch(() => undefined);
    if (
      delta &&
      delta.room.roomId === roomId &&
      delta.messages.length + last.cursor === delta.cursor
    )
      return extend(last, delta);
  }
  const checkpoint = await read(0);
  if (checkpoint.room.roomId !== roomId)
    throw new Error("The shared session changed. Reopen Live.");
  return extend(undefined, checkpoint);
}
