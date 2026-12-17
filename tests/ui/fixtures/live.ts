import type { Page } from "../support/test.js";
import { resourceLibraryFixture } from "./resource-library.js";

export async function openLive(
  page: Page,
  mode: "team" | "owner" | "disabled" = "team",
) {
  await resourceLibraryFixture(page, {
    team: true,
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
      canPrompt: true,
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
        text: "Include the migration notes and check the rollback steps.",
      },
    ];
    const local = {
      title: "Review the migration",
      source: "claude",
      state: "idle",
      review: "baseline",
      control: "watch",
      shareable: false,
      localId: "personal",
      roomId: "",
      messages,
    };
    let prompts: {
      id: string;
      authorId: string;
      authorName: string;
      revision: number;
      text: string;
      status: string;
    }[] = [];
    let notice = false;
    bridge.invoke = async (cmd, params) => {
      if (cmd !== "live_command") return invoke(cmd, params);
      const input = params?.input as Record<string, string>;
      const mine = input.roomId === "ours";
      switch (params?.action) {
        case "list":
          if (mode === "disabled") throw new Error("Unavailable");
          return { rooms: mode === "team" ? [room] : [] };
        case "discover":
          return {
            open: [],
            sessions: [
              {
                title: local.title,
                resourceId: "session",
                source: local.source,
                observed: true,
              },
            ],
            errors: [],
          };
        case "read":
          return {
            room: mine
              ? {
                  ...room,
                  ...local,
                  ownerId: "user",
                  canPrompt: true,
                  collaborate: true,
                  blocked: [],
                  members: [
                    { userId: "teammate", name: "Morgan", canPrompt: true },
                  ],
                }
              : room,
            messages: messages.slice(Number(input.cursor)),
            cursor: messages.length,
            partial:
              "I found two changes in the migration guide. I’m checking the rollback instructions now.",
            commands: prompts,
          };
        case "open":
        case "local":
          return local;
        case "move":
          if (input.review !== "baseline") throw new Error("Missing review");
          local.control = "redirect";
          local.shareable = true;
          return local;
        case "share":
          if (
            !input.collaborate ||
            input.review !== "baseline" ||
            !Array.isArray(input.blocked) ||
            !input.blocked.includes("mira")
          )
            throw new Error("Check collaboration settings");
          local.roomId = "ours";
          notice = true;
          return {};
        case "end":
          local.roomId = "";
          return {};
        case "queue":
          prompts.push({
            text: input.text,
            id: input.id,
            revision: 1,
            status: "queued",
            authorName: "Alex",
            authorId: "user",
          });
          return {};
        case "edit":
          prompts[0].text = input.text;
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
  }, mode);
  await page.getByRole("button", { name: "Live", exact: true }).click();
}
