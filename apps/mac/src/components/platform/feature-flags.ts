import { useEffect, useRef, useState } from "react";
import { invoke } from "./product-command.js";

export type Flag =
  | "onboarding_mcp_autoconnect"
  | "project_picker_default_selection"
  | "menu_bar_first_launch"
  | "default_sharing_policy"
  | "compact_session_tools_nudge"
  | "inbox_handoff_cta";

export type Variant = "control" | "treatment";
type Values = Partial<Record<Flag, Variant>>;

export interface FlagScope {
  accountId?: string | null;
  serviceOrigin?: string;
  projectId?: string;
}

const noFlags: Values = {};

export function useFeatureFlagEvaluation(
  { accountId, serviceOrigin, projectId }: FlagScope,
  enabled = true,
): Values | null {
  const key = JSON.stringify([accountId, serviceOrigin, projectId]);
  const [evaluation, setEvaluation] = useState<{
    key: string;
    flags: Values;
  }>();
  useEffect(() => {
    if (!enabled || !accountId || !serviceOrigin) return;
    let current = true;
    const load = () => {
      void invoke<Values | null>("read_feature_flags", {
        scope: { accountId, serviceOrigin, projectId },
      }).then(
        (flags) => current && setEvaluation({ key, flags: flags ?? noFlags }),
        () => current && setEvaluation({ key, flags: noFlags }),
      );
    };
    load();
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") load();
    }, 60_000);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [accountId, enabled, key, projectId, serviceOrigin]);
  if (!enabled || !accountId || !serviceOrigin) return noFlags;
  return evaluation?.key === key ? evaluation.flags : null;
}

export function useFeatureFlags(scope: FlagScope, enabled = true): Values {
  return useFeatureFlagEvaluation(scope, enabled) ?? noFlags;
}

export function useFlagExposure(
  { accountId, serviceOrigin, projectId }: FlagScope,
  flag: Flag,
  variant: Variant | undefined,
  shown: boolean,
) {
  const lastSent = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (
      !shown ||
      !accountId ||
      !serviceOrigin ||
      (variant !== "control" && variant !== "treatment")
    )
      return;
    const key = JSON.stringify([
      accountId,
      serviceOrigin,
      projectId,
      flag,
      variant,
    ]);
    let pending = false;
    const send = () => {
      if (document.hidden || pending || lastSent.current === key) return;
      pending = true;
      void invoke<boolean>("record_flag_exposure", {
        scope: { accountId, serviceOrigin, projectId },
        flag,
        variant,
      }).then(
        (sent) => {
          pending = false;
          if (sent) lastSent.current = key;
        },
        () => {
          pending = false;
        },
      );
    };
    send();
    document.addEventListener("visibilitychange", send);
    return () => document.removeEventListener("visibilitychange", send);
  }, [accountId, flag, projectId, serviceOrigin, shown, variant]);
}
