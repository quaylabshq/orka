import { useEffect, useEffectEvent, useState } from "react";
import { invoke } from "../platform/product-command.js";

export type Account = { accountId: string; serviceOrigin: string };
export type Scope = Account & { projectId: string };
export type Provider = "claude" | "codex";
export type Message = {
  role: "assistant" | "user";
  text: string;
  authorName?: string;
  files?: string[];
};
export type Command = {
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
};
export type Room = Connection & {
  roomId: string;
  ownerName: string;
  ownerId: string;
  canPrompt: boolean;
  collaborate: boolean;
  blocked?: string[];
  members?: { userId: string; name: string; canPrompt: boolean }[];
};
export type Snapshot = {
  room: Room;
  messages: Message[];
  partial?: string;
  commands: Command[];
  cursor: number;
};
export type Local = Connection & {
  localId: string;
  roomId?: string;
  shareable: boolean;
  review: string;
  messages: Message[];
  partial?: string;
  approval?: { id: string; description: string };
  warning?: string;
  error?: string;
};
export type Directory = {
  open: Pick<Local, "localId" | "title" | "source" | "roomId">[];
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
  expires: number;
};

export function live<T>(
  scope: Scope | Account,
  action: string,
  data: Record<string, unknown> = {},
) {
  return invoke<T>("live_command", { action, input: { ...data, ...scope } });
}

// Serialize reads. A late response from an old selection cannot refill a new one.
export function usePoll<T>(
  load: (last: T | undefined) => Promise<T>,
  delay: number,
  key: string | undefined,
) {
  const [result, set] = useState<{ key: string; value?: T; error?: string }>();
  const read = useEffectEvent(load);
  const [revision, bump] = useState(0);
  useEffect(() => {
    if (!key) return;
    let current = true;
    let timer: number | undefined;
    let last: T | undefined;
    async function refresh() {
      try {
        last = await read(last);
        if (current) set({ key: key!, value: last });
      } catch (error) {
        last = undefined;
        if (current) set({ key: key!, error: String(error) });
      }
      if (current) timer = window.setTimeout(refresh, delay);
    }
    void refresh();
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [key, delay, revision]);
  return {
    ...(result?.key === key ? result : undefined),
    refresh: () => bump((i) => i + 1),
  };
}

export function extend(previous: Snapshot | undefined, delta: Snapshot) {
  const messages = [...(previous?.messages ?? []), ...delta.messages];
  if (
    messages.length !== delta.cursor ||
    (previous && previous.room.roomId !== delta.room.roomId)
  )
    throw new Error("Refreshing the shared conversation…");
  return { ...delta, messages };
}
