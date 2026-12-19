import React, { useEffect, useRef, useState } from "react";
import type { Project, ProjectResource, Snapshot } from "../../types.js";
import {
  onboardingEvents,
  useOnboardingStep,
} from "../platform/onboarding-events.js";
import type { OnboardingToastKind } from "../platform/onboarding-vocabulary.js";
import { WorkspaceCache } from "../platform/workspace-cache.js";
import { activeSources } from "../projects/project-sources.js";
import { useRepositoryCommand } from "../projects/use-repositories.js";
import {
  OnboardingToastProvider,
  OnboardingToastSlot,
  useOnboardingToast,
} from "../ui/onboarding/toast.js";
import {
  BackgroundSyncModal,
  type BackgroundModalState,
} from "./background-modal.js";
import { HomeChecklist, type HomeStepAction } from "./home-checklist.js";
import {
  isTeammateSkill,
  readHomeChecklist,
  visibleSteps,
  writeHomeChecklist,
  type HomeStepId,
} from "./home-steps.js";
import {
  nothingShared,
  promptActivity,
  promptSet,
  promptSets,
  promptText,
  promptWorked,
  readableSelection,
  type AgentActivity,
  type OnboardingDraft,
} from "./model.js";
import { agentStatus, beginAgentSetup, localAgents } from "./use-agents.js";
import { onboardingCommand } from "./use-onboarding.js";
import "./home.css";

export const COPIED_MS = 2000;

export interface HomeActions {
  settings: (section: "connections" | "sync" | "members") => void;
  projectSettings: (section: "sharing" | "folder") => void;
  repository: () => void;
  open: (resource: ProjectResource) => void;
}

interface Parts {
  checklist: React.ReactNode;
  toast: React.ReactNode;
}

type Scope = { user: string | null; service?: string };

const asked = new Set<string>();

function useGitHub(state: Snapshot) {
  const call = useRepositoryCommand(state);
  const [enabled, setEnabled] = useState<boolean | null>(null);
  useEffect(() => {
    let live = true;
    void call<{ enabled: boolean }>("capabilities").then(
      (value) => {
        if (live) setEnabled(value.enabled);
      },
      () => {
        if (live) setEnabled(false);
      },
    );
    return () => {
      live = false;
    };
  }, [call]);
  return enabled;
}

function useAgentSignals(
  scope: Scope,
  kind: keyof AgentActivity,
  promptProjectId?: string,
) {
  const [agents, setAgents] = useState<{
    count: number;
    activity: AgentActivity | null;
  } | null>(null);
  const { user, service } = scope;
  useEffect(() => {
    let live = true;
    const context = { user, service };
    const read = () => {
      void Promise.all([
        agentStatus(context, kind, promptProjectId).catch(() => null),
        localAgents(),
      ]).then(([status, local]) => {
        if (live)
          setAgents({
            count: local.length + (status?.hosted?.connected?.length ?? 0),
            activity: status?.activity ?? null,
          });
      });
    };
    read();
    window.addEventListener("focus", read);
    return () => {
      live = false;
      window.removeEventListener("focus", read);
    };
  }, [user, service, kind, promptProjectId]);
  return agents;
}

export function HomeSetup({
  state,
  project,
  resources,
  refresh,
  actions,
  children,
}: {
  state: Snapshot;
  project: Project;
  resources: ProjectResource[];
  refresh: () => Promise<unknown>;
  actions: HomeActions;
  children: (parts: Parts) => React.ReactNode;
}) {
  const home = state.onboarding?.home;
  if (!home || state.onboarding?.active)
    return <>{children({ checklist: null, toast: null })}</>;
  return (
    <OnboardingToastProvider
      onShow={(kind) =>
        onboardingEvents.toast(
          kind.startsWith("background") ? "background_sync" : "home",
          kind as OnboardingToastKind,
        )
      }
    >
      <HomeSetupBody
        home={home}
        state={state}
        project={project}
        resources={resources}
        refresh={refresh}
        actions={actions}
      >
        {children}
      </HomeSetupBody>
    </OnboardingToastProvider>
  );
}

function HomeSetupBody({
  home,
  state,
  project,
  resources,
  refresh,
  actions,
  children,
}: {
  home: OnboardingDraft;
  state: Snapshot;
  project: Project;
  resources: ProjectResource[];
  refresh: () => Promise<unknown>;
  actions: HomeActions;
  children: (parts: Parts) => React.ReactNode;
}) {
  const toast = useOnboardingToast();
  const scope = { user: state.user, service: state.config?.apiUrl };
  const key = `${scope.user}:${scope.service}`;
  const chosen = readableSelection(home);
  const set = promptSet(home);
  const kind = promptActivity(set);
  const promptProject =
    set === "c"
      ? chosen.find((candidate) => candidate.status !== "skipped")
      : undefined;
  const agents = useAgentSignals(scope, kind, promptProject?.projectId);
  const github = useGitHub(state);
  const workspaceScope = WorkspaceCache.scope(state);
  const [record, setRecord] = useState(() =>
    readHomeChecklist(workspaceScope, project.id),
  );
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const backgroundOn = state.background === true;
  const [modal, setModal] = useState<BackgroundModalState | null>(() =>
    !home.backgroundAsked && !backgroundOn && !asked.has(key) ? "ask" : null,
  );
  const settingsReturn = useRef<(() => void) | undefined>(undefined);
  useEffect(
    () => () => {
      clearTimeout(timer.current);
      settingsReturn.current?.();
    },
    [],
  );
  const stopWaiting = () => {
    settingsReturn.current?.();
    settingsReturn.current = undefined;
  };
  useEffect(() => {
    if (!modal || asked.has(key)) return;
    asked.add(key);
    void onboardingCommand(
      "adjust",
      { backgroundAsked: true },
      { user: state.user, service: state.config?.apiUrl },
    ).catch(() => {});
  }, [modal, key, state.user, state.config?.apiUrl]);

  const copyPrompt = () => {
    onboardingEvents.control("home", "prompt_copy", "first");
    void beginAgentSetup(scope, kind, promptProject?.projectId).catch(() => {});
    void navigator.clipboard
      .writeText(promptText(promptSets[set][0], promptProject?.name))
      .then(
        () => {
          clearTimeout(timer.current);
          setCopied(true);
          timer.current = setTimeout(() => setCopied(false), COPIED_MS);
        },
        () =>
          toast.show({ kind: "other", message: "Couldn’t copy the prompt." }),
      );
  };

  const teammateSkill = resources.find((item) =>
    isTeammateSkill(item, project.id, state.user),
  );
  const steps = visibleSteps({
    members:
      state.governance?.find((entry) => entry.projectId === project.id)?.catalog
        .members?.length ?? 0,
    sharingOff:
      chosen.length > 0 &&
      nothingShared(
        home,
        chosen.map((row) => row.path),
      ),
    shared: Boolean(
      project.sharing &&
      (project.sharing.memory ||
        project.sharing.skill ||
        project.sharing.session ||
        project.sharing.plan),
    ),
    prompted: Boolean(agents?.activity && promptWorked(set, agents.activity)),
    background: backgroundOn,
    github,
    repository: activeSources(project.sources).some(
      (source) => source.repository,
    ),
    teammateSkill,
    triedTeammateSkill: record.triedTeammateSkill === true,
    agents: agents?.count ?? 0,
  });
  const complete = steps.every((step) => step.done);
  useEffect(() => {
    if (complete && !record.closed)
      setRecord(
        writeHomeChecklist(workspaceScope, project.id, { closed: "completed" }),
      );
  }, [complete, record.closed, workspaceScope, project.id]);
  const stepActions: Record<HomeStepId, HomeStepAction> = {
    sharing: {
      label: "Turn on",
      onAction: () => {
        onboardingEvents.control("home", "type_toggle", "on");
        actions.projectSettings("sharing");
      },
    },
    prompt: copied
      ? { label: "Copied", icon: "copied", onAction: copyPrompt }
      : { label: "Copy", icon: "copy", onAction: copyPrompt },
    background: {
      label: "Turn on",
      onAction: () => {
        onboardingEvents.control("home", "background_on");
        setModal("ask");
      },
    },
    invite: { label: "Invite", onAction: () => actions.settings("members") },
    github: {
      label: "Connect",
      icon: "link",
      onAction: () => {
        onboardingEvents.control("home", "github");
        actions.repository();
      },
    },
    skill: {
      label: "View",
      onAction: () => {
        if (!teammateSkill) return;
        onboardingEvents.control("home", "view");
        actions.open(teammateSkill);
      },
    },
    agent: {
      label: "Connect",
      onAction: () => {
        onboardingEvents.control("home", "agent_connect");
        actions.settings("connections");
      },
    },
  };

  const turnOn = async (done?: () => void) => {
    setModal("turning");
    toast.clear("background_on");
    let result: { on: boolean; problem?: string } | null;
    try {
      result = await onboardingCommand<{ on: boolean; problem?: string }>(
        "background",
        {},
        scope,
      );
    } catch {
      setModal("ask");
      toast.show({
        kind: "background_on",
        message: "Couldn’t turn on background sync.",
        action: {
          label: "Try again",
          onClick: () => {
            onboardingEvents.control("background_sync", "toast_action");
            void turnOn(done);
          },
        },
      });
      return;
    }
    if (!result?.on) {
      setModal("settings");
      return;
    }
    done?.();
    setModal(null);
    void refresh();
    toast.show({
      kind: "background_enabled",
      message: "Background sync is on.",
      tone: "neutral",
    });
  };
  return (
    <>
      {children({
        checklist:
          record.closed || complete ? null : (
            <HomeChecklist
              steps={steps}
              actions={stepActions}
              onDismiss={() =>
                setRecord(
                  writeHomeChecklist(workspaceScope, project.id, {
                    closed: "dismissed",
                  }),
                )
              }
            />
          ),
        toast: modal ? null : (
          <div className="ob-home-toast">
            <OnboardingToastSlot />
          </div>
        ),
      })}
      {modal && (
        <BackgroundSync
          state={modal}
          solo={home.setup === "solo"}
          onTurnOn={(done) => void turnOn(done)}
          onOpenSettings={(done) => {
            void onboardingCommand(
              "open-settings",
              { kind: "login" },
              scope,
            ).catch(() => {});
            stopWaiting();
            const back = () => {
              stopWaiting();
              void turnOn(done);
            };
            window.addEventListener("focus", back);
            settingsReturn.current = () =>
              window.removeEventListener("focus", back);
          }}
          onClose={() => {
            stopWaiting();
            toast.clear();
            setModal(null);
          }}
        />
      )}
    </>
  );
}

function BackgroundSync({
  state,
  solo,
  onTurnOn,
  onOpenSettings,
  onClose,
}: {
  state: BackgroundModalState;
  solo: boolean;
  onTurnOn: (done: () => void) => void;
  onOpenSettings: (done: () => void) => void;
  onClose: () => void;
}) {
  const step = useOnboardingStep("background_sync");
  const [left, setLeft] = useState<number | null>(null);
  useEffect(() => {
    const place = () => {
      const canvas = document.querySelector(".project-home");
      setLeft(canvas ? canvas.getBoundingClientRect().left + 16 : null);
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, []);
  return (
    <BackgroundSyncModal
      state={state}
      solo={solo}
      toast={
        <div
          className="ob-background__toast"
          style={left === null ? undefined : { left }}
        >
          <OnboardingToastSlot />
        </div>
      }
      onTurnOn={() => {
        onboardingEvents.control("background_sync", "background_on");
        onTurnOn(step.completed);
      }}
      onOpenSettings={() => {
        onboardingEvents.control("background_sync", "open_system_settings");
        onOpenSettings(step.completed);
      }}
      onNotNow={() => {
        onboardingEvents.control("background_sync", "background_not_now");
        step.skipped();
        onClose();
      }}
    />
  );
}
