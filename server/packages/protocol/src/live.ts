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
const details = {
  supportsImages: z.boolean().optional(),
  permissionMode: z.string().max(100).optional(),
  accountMode: z
    .enum(["Subscription", "API key", "Managed", "Local", "Unknown", ""])
    .optional(),
  activity: z.string().max(256).optional(),
};
const timeline = z
  .strictObject({
    model: z.string().max(128),
    effort: z.string().max(64),
    skills: z.array(z.string().min(1).max(128)).max(128).optional(),
    connectors: z.array(z.string().min(1).max(260)).max(128).optional(),
    tools: z
      .array(
        z.strictObject({
          id: z.string().min(1).max(80),
          position: cursor,
          name: z.string().min(1).max(128),
          status: z.enum(["running", "completed", "failed", "interrupted"]),
          input: z.string().max(1024),
          output: z.string().max(4096),
        }),
      )
      .max(128),
  })
  .optional();
const stream = {
  timeline,
  ...details,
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
const images = z.array(z.string().min(1).max(524_288)).max(4).optional();
const outcome = z.enum(["sent", "failed", "unknown"]);

export const liveList = z.strictObject(project);
export const liveEvents = liveList;
export const liveLease = z.strictObject(host);
const pin = { id: z.uuid(), position: z.int().min(0).max(49_999) };
const note = { ...pin, text: z.string().min(1).max(4096) };
const evidence = {
  ...pin,
  path: z.string().min(1).max(1024),
  revision: z.string().regex(/^[a-f0-9]{64}$/),
  kind: z.enum(["excerpt", "diff"]),
  line: z.int().min(1).max(2_147_483_647),
  text: z.string().min(1).max(16_384),
};
export const liveNote = z.strictObject({ ...room, ...note });
export const liveEvidence = z.strictObject({ ...host, ...evidence });
export const liveRead = z.strictObject({ ...room, cursor: cursor.optional() });
export const liveQueue = z.strictObject({
  ...command,
  text: prompt,
  images,
  turnId: turn.optional(),
});
export const liveEdit = z.strictObject({ ...pending, text: prompt, images });
export const liveMove = z.strictObject({
  ...pending,
  direction: z.enum(["up", "down"]),
});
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
export const liveRename = z.strictObject({
  ...host,
  title: liveCreate.shape.title,
});
export const livePublish = z.strictObject({
  ...host,
  ...stream,
  contextSources: contextSources.optional(),
  messages,
  cursor,
  partial: z.string().max(65_536).nullish(),
});
export const liveHide = z.strictObject({
  ...host,
  userId: z.uuid(),
  hidden: z.boolean(),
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
  ...details,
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
        hidden: z.boolean().optional(),
        canHide: z.boolean().optional(),
      }),
    )
    .optional(),
});
const liveCommand = z.strictObject({
  ...author,
  id: z.uuid(),
  text: prompt,
  images,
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
  timeline,
  messages: z.array(
    message.extend({
      images,
      authorId: author.authorId.optional(),
      authorName: author.authorName.optional(),
    }),
  ),
  partial: livePublish.shape.partial,
  canNote: z.boolean().optional(),
  notes: z
    .array(z.strictObject({ ...note, ...author, createdAt: time }))
    .optional(),
  evidence: z.array(z.strictObject(evidence)).optional(),
  participants: z
    .array(z.strictObject({ userId: z.uuid(), name: z.string() }))
    .optional(),
});
export const liveClaimResult = z.strictObject({ command: liveCommand });
export type LiveRoom = z.infer<typeof liveRoom>;
export type LiveCommand = z.infer<typeof liveCommand>;
export type LiveSnapshot = z.infer<typeof liveSnapshot>;
