import { z } from "zod";

// POST /v2/live/* is available when the instance advertises liveSessions: 1.
// A room ID identifies one generation and its saved team session. A device
// may not take over another device's generation, even on the same account.
const project = { projectId: z.uuid() };
const room = { ...project, roomId: z.uuid() };
const host = { ...room, deviceId: z.uuid() };
const cursor = z.int().min(0).max(50_000);
const turn = z.string().min(1).max(256);
const blocked = z.array(z.uuid()).max(1000);
const contextSources = z.array(z.uuid()).max(100);
const stream = {
  state: z.enum(["working", "idle", "approval"]),
  control: z.enum(["watch", "steer", "redirect"]),
  turnId: turn.nullish(),
};
const message = z.strictObject({
  role: z.enum(["user", "assistant"]),
  text: z.string().min(1).max(1_000_000),
  files: z.array(z.string().min(1).max(1024)).max(1000).optional(),
  commandId: z.uuid().nullish(),
});
const messages = z.array(message).max(50_000);
const command = { ...room, id: z.uuid() };
const revision = z.int().min(1);
const pending = { ...command, revision };
const prompt = z.string().min(1).max(16_384);
const outcome = z.enum(["sent", "failed", "unknown"]);

export const liveList = z.strictObject(project);
export const liveRead = z.strictObject({ ...room, cursor: cursor.optional() });
export const liveQueue = z.strictObject({ ...command, text: prompt });
export const liveEdit = z.strictObject({ ...pending, text: prompt });
export const liveCancel = z.strictObject(pending);
export const liveSteer = z.strictObject({ ...pending, turnId: turn });
export const liveCreate = z.strictObject({
  ...host,
  ...stream,
  sourceId: z.uuid().nullish(),
  source: z.enum(["claude", "codex"]),
  sourceResourceId: z.uuid(),
  contextSources,
  title: z.string().min(1).max(256),
  messages: messages.min(1),
  collaborate: z.boolean(),
  blocked: blocked.optional(),
});
export const livePublish = z.strictObject({
  ...host,
  ...stream,
  contextSources: contextSources.optional(),
  messages,
  cursor,
  partial: z.string().max(65_536).nullish(),
});
export const liveConfigure = z.strictObject({
  ...host,
  collaborate: z.boolean(),
  blocked,
});
export const liveClaim = z.strictObject({
  ...host,
  id: z.uuid(),
  revision,
  turnId: turn.nullish(),
});
export const liveReceipt = z.strictObject({
  ...host,
  id: z.uuid(),
  status: outcome,
});
export const liveEnd = z.strictObject(host);

const author = { authorId: z.uuid(), authorName: z.string() };
const time = z.iso.datetime();
const liveRoom = z.strictObject({
  ...room,
  resourceId: z.uuid(),
  title: liveCreate.shape.title,
  source: liveCreate.shape.source,
  ownerId: z.uuid(),
  ownerName: z.string(),
  createdAt: time,
  updatedAt: time,
  endedAt: time.nullable(),
  state: z.enum([...stream.state.options, "offline", "ended"]),
  control: stream.control,
  turnId: turn.nullable(),
  canPrompt: z.boolean(),
  owner: z.boolean(),
  collaborate: z.boolean(),
  blocked: blocked.optional(),
  members: z
    .array(
      z.strictObject({
        userId: z.uuid(),
        name: z.string(),
        canPrompt: z.boolean(),
      }),
    )
    .optional(),
});
const liveCommand = z.strictObject({
  ...author,
  id: z.uuid(),
  text: prompt,
  revision,
  status: z.enum([
    "queued",
    "steering",
    "claimed",
    "canceled",
    "expired",
    ...outcome.options,
  ]),
  dueAt: time.nullable(),
  turnId: turn.nullable(),
});
export const liveDirectory = z.strictObject({ rooms: z.array(liveRoom) });
export const liveHeartbeat = z.strictObject({
  room: liveRoom,
  serverTime: time,
  commands: z.array(liveCommand),
  cursor,
});
export const liveSnapshot = liveHeartbeat.extend({
  messages: z.array(
    message.extend({
      authorId: author.authorId.optional(),
      authorName: author.authorName.optional(),
    }),
  ),
  partial: livePublish.shape.partial,
});
export const liveClaimResult = z.strictObject({ command: liveCommand });
export type LiveRoom = z.infer<typeof liveRoom>;
export type LiveCommand = z.infer<typeof liveCommand>;
export type LiveSnapshot = z.infer<typeof liveSnapshot>;
