import type {
  Flag,
  FlagScope,
  Variant,
} from "../../apps/mac/src/components/platform/feature-flags.js";
import { inboxFixture, firstTeam } from "./fixtures/inbox.js";
import { history, signedOut } from "./fixtures/onboarding-2.js";
import {
  resourceLibraryFixture,
  type LibraryWindow,
} from "./fixtures/resource-library.js";
import { expect, test, type Page } from "./support/test.js";
import { openLibrary } from "./support/library.js";

type Exposure = { flag: Flag; variant: Variant; scope: FlagScope };
type FlagWindow = Window & {
  flagExposures: Exposure[];
  __TAURI_INTERNALS__: {
    invoke: (
      command: string,
      args?: Record<string, unknown>,
    ) => Promise<unknown>;
  };
};

async function flags(page: Page, variant: Variant) {
  await page.addInitScript((variant) => {
    const host = window as unknown as FlagWindow;
    host.flagExposures = [];
    const wrap = (bridge: FlagWindow["__TAURI_INTERNALS__"]) => {
      if (!bridge) return bridge;
      const original = bridge.invoke.bind(bridge);
      bridge.invoke = async (command, args) => {
        if (command === "read_feature_flags") {
          const scope = args?.scope as FlagScope;
          return scope.projectId
            ? {
                default_sharing_policy: variant,
                compact_session_tools_nudge: variant,
                inbox_handoff_cta: variant,
              }
            : {
                onboarding_mcp_autoconnect: variant,
                project_picker_default_selection: variant,
                menu_bar_first_launch: variant,
              };
        }
        if (command === "record_flag_exposure") {
          host.flagExposures.push(args as unknown as Exposure);
          return true;
        }
        const result = await original(command, args);
        if (command === "snapshot" && result && typeof result === "object") {
          const snapshot = result as { projects: { id: string }[] };
          return {
            ...result,
            platform: "macos",
            lastProjectId: snapshot.projects[0]?.id,
          };
        }
        return result;
      };
      return bridge;
    };
    let bridge = wrap(host.__TAURI_INTERNALS__);
    Object.defineProperty(host, "__TAURI_INTERNALS__", {
      configurable: true,
      get: () => bridge,
      set: (value) => {
        bridge = wrap(value);
      },
    });
  }, variant);
}

function exposures(page: Page) {
  return page.evaluate(() => (window as unknown as FlagWindow).flagExposures);
}

async function openShare(page: Page, menuLabel: string) {
  await openLibrary(page, "Sessions");
  await page
    .getByRole("button", { name: "Private session notes", exact: true })
    .click({ button: "right" });
  await page.getByRole("menuitem", { name: menuLabel, exact: true }).click();
}

test("workspace treatments suggest the recent project and default new shares to Only me", async ({
  page,
}) => {
  await flags(page, "treatment");
  await resourceLibraryFixture(page, {
    privateCloud: true,
    teamCompactSessions: true,
  });
  await expect(
    page.getByText("Thencee is available in the Mac menu bar"),
  ).toBeVisible();
  await page.getByRole("combobox", { name: "Select project" }).click();
  await expect(
    page.getByRole("listbox", { name: "Projects" }).getByText("Last opened"),
  ).toBeVisible();
  await page.keyboard.press("Escape");

  await openShare(page, "Share…");
  const privatePreview = page.getByRole("dialog", { name: "Save as Only me" });
  await expect(privatePreview).toBeVisible();
  await expect(
    privatePreview.getByRole("button", {
      name: "Save as Only me",
      exact: true,
    }),
  ).toBeEnabled();
  await privatePreview
    .getByRole("button", { name: "Share with team…" })
    .click();
  const teamPreview = page.getByRole("dialog", { name: "Share with team" });
  await expect(
    teamPreview.getByText(/share tool calls, their inputs, and their results/),
  ).toBeVisible();
  await expect(
    teamPreview.getByRole("switch", { name: "Include tool calls and results" }),
  ).not.toBeChecked();
  const actions = await page.evaluate(
    () => (window as unknown as LibraryWindow).library.calls,
  );
  expect(
    actions.filter(
      ({ args }) =>
        args.action === "share" || args.action === "save-private-cloud",
    ),
  ).toHaveLength(0);

  await expect
    .poll(() => exposures(page))
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          flag: "menu_bar_first_launch",
          variant: "treatment",
          scope: expect.not.objectContaining({ projectId: expect.any(String) }),
        }),
        expect.objectContaining({
          flag: "project_picker_default_selection",
          variant: "treatment",
        }),
        expect.objectContaining({
          flag: "default_sharing_policy",
          variant: "treatment",
          scope: expect.objectContaining({ projectId: expect.any(String) }),
        }),
        expect.objectContaining({
          flag: "compact_session_tools_nudge",
          variant: "treatment",
          scope: expect.objectContaining({ projectId: expect.any(String) }),
        }),
      ]),
    );
});

test("control keeps the team preview and existing compact share text", async ({
  page,
}) => {
  await flags(page, "control");
  await resourceLibraryFixture(page, {
    privateCloud: true,
    teamCompactSessions: true,
  });
  await openShare(page, "Share with team…");
  const team = page.getByRole("dialog", { name: "Share with team" });
  await expect(
    team.getByRole("switch", { name: "Include tool calls and results" }),
  ).toBeVisible();
  await expect(
    team.getByText(/share tool calls, their inputs, and their results/),
  ).toHaveCount(0);
  await expect
    .poll(() => exposures(page))
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          flag: "default_sharing_policy",
          variant: "control",
        }),
        expect.objectContaining({
          flag: "compact_session_tools_nudge",
          variant: "control",
        }),
      ]),
    );
});

test("Inbox highlights the existing claim action only for an eligible project message", async ({
  page,
}) => {
  await flags(page, "treatment");
  await inboxFixture(page);
  await page.getByRole("button", { name: "Inbox", exact: true }).click();
  await page
    .getByRole("button", { name: /^Review the onboarding copy/ })
    .click();
  const claim = page
    .getByRole("region", { name: "Reading pane" })
    .getByRole("button", { name: "Assign to me" });
  await expect(claim).toHaveClass(/ui-button--primary/);
  await expect
    .poll(() => exposures(page))
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          flag: "inbox_handoff_cta",
          variant: "treatment",
          scope: expect.objectContaining({ projectId: firstTeam }),
        }),
      ]),
    );
});

test("the recent project suggestion follows a selection before the next snapshot", async ({
  page,
}) => {
  await flags(page, "treatment");
  await inboxFixture(page);
  const picker = page.getByRole("combobox", { name: "Select project" });
  const options = page.getByRole("listbox", { name: "Projects" });
  await picker.click();
  await expect(
    options.getByRole("option", { name: "Studio Last opened" }),
  ).toBeVisible();
  await options.getByRole("option", { name: "Research", exact: true }).click();
  await picker.click();
  await expect(
    options.getByRole("option", { name: "Research Last opened" }),
  ).toBeVisible();
});

test("onboarding explains MCP setup while leaving connection actions explicit", async ({
  page,
}) => {
  await flags(page, "treatment");
  await signedOut(page, {
    step: "syncing",
    draft: { at: "agents", setup: "team", projects: history, reviewed: true },
  });
  await expect(
    page.getByText(/Connect an agent over MCP to use your library/),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Skip", exact: true }),
  ).toBeEnabled();
  await expect
    .poll(() => exposures(page))
    .toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          flag: "onboarding_mcp_autoconnect",
          variant: "treatment",
        }),
      ]),
    );
});
