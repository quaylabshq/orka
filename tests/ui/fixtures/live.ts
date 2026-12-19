import type { Page } from "../support/test.js";
import { resourceLibraryFixture } from "./resource-library.js";

export async function openLive(
  page: Page,
  mode:
    | "team"
    | "owner"
    | "restricted-source"
    | "moving"
    | "peer"
    | "queue"
    | "paused"
    | "private-active"
    | "shared-queue"
    | "waiting"
    | "released"
    | "disabled"
    | "questions"
    | "formatted"
    | "shared"
    | "approval" = "team",
) {
  await resourceLibraryFixture(page, {
    team: true,
    liveEnabled: true,
    online: true,
    withoutRepositories: true,
  });
  await page.evaluate((mode) => {
    const bridge = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            cmd: string,
            params?: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const invoke = bridge.invoke;
    const room = {
      title: "Fix the release checklist",
      ownerId: "teammate",
      ownerName: "Morgan",
      roomId: "team",
      state: "working",
      source: "codex",
      control: "steer",
      turnId: "active",
      accountMode: "Subscription",
      permissionMode: "Workspace write",
      canPrompt: true,
      supportsImages: true,
    };
    const messages = [
      {
        role: "user",
        authorName: "Morgan",
        text: "Can you check why the release notes are missing changes from the last deployment?",
      },
      {
        role: "assistant",
        text: "The release job uses the latest tag as its starting point. That skips three changes from Friday’s deployment.",
        files: ["scripts/release.ts", "docs/releases.md"],
      },
      {
        role: "user",
        authorName: "Avery",
        authorId: "avery",
        text: "Include the migration notes and check the rollback steps.",
      },
    ];
    if (mode === "private-active") {
      for (let n = 1; n <= 16; n++)
        messages.push({
          role: "assistant",
          files: [],
          text: `Reviewing migration step ${n}.`,
        });
    }
    if (mode === "formatted") {
      messages[1].text = "There are **two sessions** in `Checkout`.";
    }
    const local = {
      title: "Review the migration",
      source: "claude",
      state: "idle",
      review: "baseline",
      folder: "/workspace/checkout",
      continued: false,
      sourceTurnId:
        mode === "moving" || mode === "private-active" ? "original-turn" : null,
      forkedMidTurn: false,
      running: true,
      waitingForRelease: false,
      pendingDelivery: false,
      deliveryPaused: false,
      connection: "",
      pendingShare: false,
      timeline: {
        model: "local",
        modelName: "Local model",
        effort: "high",
        tools: [],
      },
      accountMode: "Subscription",
      permissionMode: "Bypass permissions",
      control: "watch",
      shareable: false,
      localId: "personal",
      roomId: "",
      messages,
    };
    const nativeQueue = mode === "queue" || mode === "shared-queue";
    const privateWriter = mode === "paused" || mode === "private-active";
    if (nativeQueue) {
      local.connection = "queue";
      local.control = "redirect";
      local.shareable = true;
    }
    if (mode === "waiting" || mode === "shared-queue") local.roomId = "ours";
    if (mode === "moving") local.state = "working";
    if (mode === "moving" || nativeQueue || privateWriter) {
      local.source = "codex";
      local.permissionMode = "Full access";
    }
    if (mode === "shared") {
      local.shareable = true;
      local.control = "redirect";
      local.roomId = "ours";
      local.state = "working";
    }
    let opened = mode === "shared";
    let writerAccess = true;
    let prompts: {
      id: string;
      images?: string[];
      authorId: string;
      authorName: string;
      revision: number;
      text: string;
      status: string;
    }[] = [];
    let notice = false;
    let modelsAvailable = false;
    const requests =
      mode === "questions"
        ? [
            {
              id: "first",
              description: "Plan questions",
              questions: [
                {
                  id: "q0",
                  header: "Release",
                  question: "Which environment should we use?",
                  options: [
                    {
                      label: "Preview",
                      description: "Review the build before shipping.",
                    },
                    { label: "Production" },
                  ],
                  multiSelect: false,
                  allowOther: true,
                },
                {
                  id: "q1",
                  header: "Coverage",
                  question: "What should we verify?",
                  options: [
                    { label: "Payments" },
                    { label: "Account settings" },
                  ],
                  multiSelect: true,
                  allowOther: true,
                },
                {
                  id: "q2",
                  header: "Notes",
                  question: "Any deployment constraints?",
                  options: [],
                  multiSelect: false,
                  allowOther: true,
                },
              ],
            },
            {
              id: "second",
              description: "Plan question",
              questions: [
                {
                  id: "q0",
                  header: "Private input",
                  question: "Which code should we use?",
                  options: [],
                  secret: true,
                  multiSelect: false,
                  allowOther: true,
                },
              ],
            },
            { id: "last", description: "Run the release checks once" },
          ]
        : [];

    let failedOnce = false;
    const notes: Record<string, string>[] = [];
    const evidence: Record<string, string | number>[] = [];
    if (mode === "formatted") {
      evidence.push({
        id: "sample",
        position: 1,
        kind: "diff",
        path: "scripts/release.ts",
        revision: "a".repeat(64),
        line: 1,
        text: "--- a/scripts/release.ts\n+++ b/scripts/release.ts\n@@ -1 +1,2 @@\n-release()\n+release(checks)\n+verify()",
      });
    }
    const invokeLive = async (
      cmd: string,
      params?: Record<string, unknown>,
    ) => {
      if (cmd !== "live_command") return invoke(cmd, params);
      const input = params?.input as Record<string, string>;
      const mine = input.roomId === "ours";
      switch (params?.action) {
        case "subscribe":
        case "unsubscribe":
          return { ok: true };
        case "list":
          if (mode === "disabled") throw new Error("Unavailable");
          return {
            rooms:
              mode === "team" || mode === "formatted"
                ? [
                    room,
                    {
                      ...room,
                      title: "Archived example",
                      state: "ended",
                      roomId: "ended",
                    },
                    {
                      ...room,
                      title: "Disconnected example",
                      state: "offline",
                      roomId: "offline",
                    },
                  ]
                : local.roomId && opened
                  ? [
                      {
                        ...room,
                        roomId: local.roomId,
                        title: local.title,
                        ownerId: "user",
                        ownerName: "Alex",
                      },
                    ]
                  : [],
            eligible: ["mira"],
          };
        case "discover":
          return {
            open: opened ? [{ ...local }] : [],
            sessions: [
              {
                title: "Old example",
                observed: false,
                source: local.source,
                resourceId: "old",
              },
              {
                title: local.title,
                resourceId: "session",
                source: local.source,
                observed: !opened,
              },
            ],
            errors: ["Archive file unavailable"],
          };
        case "note":
          notes.push({ ...input, authorName: "Alex" });
          return {};
        case "preview-evidence":
          return {
            ...input,
            review: "pinned",
            revision: "a".repeat(64),
            text: "release.prepare()",
          };
        case "evidence":
          if (input.review !== "pinned" || input.text)
            throw new Error("Invalid review");
          evidence.push({
            ...input,
            revision: "a".repeat(64),
            text: "release.prepare()",
          });
          return {};
        case "read":
          return {
            room: mine
              ? {
                  ...room,
                  ...local,
                  ownerId: "user",
                  ownerName: "Alex",
                  roomId: "ours",
                  canPrompt: local.control !== "watch",
                  collaborate: writerAccess,
                  blocked: [],
                  members: [
                    { userId: "teammate", name: "Morgan", canPrompt: true },
                  ],
                }
              : room,
            messages: messages.slice(Number(input.cursor)),
            cursor: messages.length,
            catalog:
              mode === "formatted"
                ? {
                    skills: [
                      {
                        name: "release-notes",
                        description: "Prepare the changelog",
                      },
                    ],
                    connectors: [
                      { name: "git/status", description: "Show pending work" },
                      { name: "git/log", description: "Show commit history" },
                    ],
                    files: ["src/schedule.ts", "src/release.ts"],
                  }
                : undefined,
            timeline: {
              model: "Project default",
              effort: "high",
              tools: [
                {
                  id: "read",
                  position: 1,
                  name: "Read",
                  input: "scripts/release.ts",
                  output: "Starting point is the latest tag",
                  status: "completed",
                },
                {
                  id: "test",
                  position: 3,
                  name: "Shell",
                  input: "git log --oneline -3 " + "long-command-".repeat(90),
                  output: "Update the migration guide",
                  status: "failed",
                },
              ],
            },
            partial:
              mode === "formatted"
                ? [
                    "## Running sessions",
                    "",
                    "| Session | Opened from | Process ID |",
                    "| --- | --- | ---: |",
                    "| **Review checkout** | This Mac | `29923` |",
                    "| **Test billing** | Terminal | `48700` |",
                    "",
                    "Both processes are running.",
                    "",
                    "```sh",
                    "echo ready",
                  ].join("\n")
                : "I found two changes in the migration guide. I’m checking the rollback instructions now.",
            commands: prompts,
            canNote: true,
            notes,
            evidence,
            participants: [
              { name: "Morgan", userId: "teammate" },
              { name: "Avery", userId: "avery" },
            ],
          };
        case "configure":
          writerAccess = Boolean(input.collaborate);
          return {};
        case "start":
          if (!input.integrations) throw new Error("Local tools missing");
          local.pendingShare = Boolean(input.shareLive);
          local.title = input.title;
          local.source = input.source;
          local.shareable = true;
          local.control = input.source === "codex" ? "steer" : "redirect";
          local.permissionMode = input.confirmed ? input.mode : "Default";
          return local;
        case "cancel-share":
          local.pendingShare = false;
          return {};
        case "rename":
          local.title = input.title;
          return {};
        case "options":
          if (input.section !== "model") throw new Error("Catalog unavailable");
          if (!modelsAvailable) {
            modelsAvailable = true;
            throw new Error("Models unavailable");
          }
          return {
            models: [
              { name: "Local model", id: "local", efforts: ["low", "high"] },
            ],
            skills: [],
            connectors: [],
          };
        case "setting":
          if (input.setting === "effort") {
            local.timeline.effort = input.value;
            return {};
          }
          if (input.setting !== "permission" || !input.confirmed)
            throw new Error("Missing confirmation");
          local.permissionMode = input.value;
          return {};
        case "open":
        case "local":
          opened = true;
          if (mode === "released" && local.waitingForRelease) {
            await new Promise<void>((resolve) =>
              window.addEventListener("writerClosed", () => resolve(), {
                once: true,
              }),
            );
            local.control = "redirect";
            local.waitingForRelease = false;
            local.shareable = true;
          }
          if (mode === "approval")
            return {
              ...local,
              control: "redirect",
              state: "approval",
              approval: {
                id: "last",
                description: "Run the release checks once",
              },
            };
          if (mode === "questions")
            return {
              ...local,
              control: "redirect",
              state: requests.length ? "approval" : "idle",
              permissionMode: "Plan mode",
              approval: requests[0],
            };
          return local;
        case "answer":
          if (
            input.id !== requests[0]?.id ||
            input.localId !== local.localId ||
            input.roomId
          )
            throw new Error("Wrong local request");
          if (input.id === "first") {
            if (
              JSON.stringify(input.answers) !==
              JSON.stringify({
                q0: ["Preview"],
                q1: ["Payments", "Account settings", "Reports"],
                q2: ["Friday"],
              })
            )
              throw new Error("Incorrect answers");
            if (!failedOnce) {
              failedOnce = true;
              throw new Error("Try sending again.");
            }
          } else if (!input.skip || input.answers)
            throw new Error("Expected skip");
          requests.shift();
          return {};
        case "approve":
          if (input.id !== "last" || input.allow)
            throw new Error("Expected denial");
          requests.shift();
          return {};
        case "cancel-move":
          local.waitingForRelease = false;
          return {};
        case "move":
        case "fork":
          if (
            input.review !== "baseline" ||
            (input.interruptTurnId ?? null) !== local.sourceTurnId ||
            Boolean(input.allowContinuation) !==
              (params.action === "move" && local.source === "codex")
          )
            throw new Error("Missing review or invalid continuation");
          if (mode === "moving") {
            await new Promise<void>((resolve) =>
              window.addEventListener("finishTurn", () => resolve(), {
                once: true,
              }),
            );
            local.messages.push({
              role: "assistant",
              text: "Ready to review.",
              files: [],
            });
            local.state = "idle";
            local.review = "appended";
          }
          if (mode === "released" && !failedOnce) {
            failedOnce = true;
            throw new Error("Couldn’t move this session.");
          }
          if (mode === "waiting" || mode === "released") {
            local.waitingForRelease = true;
            return { ...local };
          }
          local.continued = params.action === "fork" || privateWriter;
          local.forkedMidTurn = local.continued && !!local.sourceTurnId;
          local.sourceTurnId = null;
          if (!local.continued) {
            if (mode === "peer") local.connection = "peer";
            if (mode === "moving") local.connection = "shared";
          }
          local.control =
            local.connection === "shared" || privateWriter
              ? "steer"
              : "redirect";
          local.shareable = true;
          return local;
        case "cancel-delivery":
          if (
            !local.pendingDelivery ||
            input.roomId ||
            input.localId !== local.localId
          )
            throw new Error("Expected a pending private message");
          local.pendingDelivery = false;
          return {};
        case "send":
          if (nativeQueue) {
            if (
              input.turnId ||
              local.pendingDelivery ||
              (mode === "queue" && !input.images?.length)
            )
              throw new Error("Unexpected delivery");
            local.pendingDelivery = true;
            return {};
          }
          if (
            (mode !== "peer" && !privateWriter) ||
            input.images ||
            input.turnId
          )
            throw new Error("Expected plain text");
          local.messages.push({
            role: "user",
            text: input.text,
            authorName: "Alex",
          });
          return {};
        case "share":
          if (
            !input.collaborate ||
            input.review !== "baseline" ||
            !Array.isArray(input.blocked) ||
            !input.blocked.includes("mira")
          )
            throw new Error("Check collaboration settings");
          if (mode === "restricted-source" && !failedOnce) {
            failedOnce = true;
            throw new Error("403: Source context is unavailable");
          }
          local.roomId = "ours";
          local.state = "working";
          notice = true;
          return {};
        case "end":
          local.roomId = "";
          return {};
        case "queue":
          if (mode === "shared-queue") {
            if (input.turnId || !input.images?.length || !mine)
              throw new Error("Expected a queued shared image");
            local.pendingDelivery = true;
          }
          prompts.push({
            text: input.text,
            images: Array.isArray(input.images) ? input.images : undefined,
            id: input.id,
            revision: 1,
            status: input.turnId === "active" ? "steering" : "queued",
            authorName: "Alex",
            authorId: "user",
          });
          return {};
        case "reorder":
          prompts.reverse();
          return {};
        case "edit":
          prompts[0].text = input.text;
          if (Array.isArray(input.images)) prompts[0].images = input.images;
          prompts[0].revision++;
          return {};
        case "steer":
          if (input.turnId !== "active" || Number(input.revision) !== 2)
            throw new Error("Wrong target");
          prompts[0].status = "steering";
          return {};
        case "cancel":
          prompts = [];
          notice = false;
          return {};
        case "attention":
          return { sharing: local.roomId ? 1 : 0, approval: 0 };
        case "alerts":
          return notice
            ? [
                {
                  title: local.title,
                  id: "notice",
                  projectId: "project",
                  roomId: "ours",
                  revision: 2,
                  authorName: "Morgan",
                  text: "Stop after the permissions check.",
                  expires: Date.now() + 7900,
                },
              ]
            : [];
        default:
          throw new Error("Unknown live action");
      }
    };
    bridge.invoke = async (cmd, params) => {
      const result = await invokeLive(cmd, params);
      // The native bridge returns a fresh snapshot on every read.
      return cmd === "live_command" ? structuredClone(result) : result;
    };
  }, mode);
  await page.getByRole("button", { name: "Live", exact: true }).click();
}

export const photo = {
  name: "example.png",
  mimeType: "image/png",
  buffer: Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
    "base64",
  ),
};
