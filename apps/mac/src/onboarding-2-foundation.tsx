import "./lib/webkit-compat.js";
import { useEffect } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";
import {
  OnboardingButton,
  OnboardingCentred,
  OnboardingFooter,
  OnboardingShell,
} from "./components/ui/onboarding/shell.js";
import { SyncPill } from "./components/ui/onboarding/sync-pill.js";
import { Button } from "./components/ui/button.js";
import { Modal } from "./components/ui/modal.js";
import {
  OnboardingToastProvider,
  useOnboardingToast,
} from "./components/ui/onboarding/toast.js";

const state = new URLSearchParams(location.search).get("state") ?? "centred";

function Toast() {
  const toast = useOnboardingToast();
  useEffect(() => {
    toast.show({
      kind: "profile_save",
      message: "Couldn’t save your profile.",
      action: { label: "Try again", onClick() {} },
      sticky: true,
    });
  }, [toast]);
  return null;
}

function Foundation() {
  if (state === "centred")
    return (
      <OnboardingShell centred>
        <OnboardingCentred
          title="Thencee couldn’t start"
          lines={
            <p className="ob-centred__line">Its local data wouldn’t open.</p>
          }
        >
          <OnboardingButton variant="primary" wide>
            Try again
          </OnboardingButton>
        </OnboardingCentred>
      </OnboardingShell>
    );
  return (
    <OnboardingToastProvider>
      <OnboardingShell
        dot={1}
        status={state === "pill" ? <SyncPill state="attention" /> : undefined}
        title="Who are you?"
        headline={"Your profile,\non every project"}
        visual={null}
        footer={
          <OnboardingFooter onBack={state === "toast" ? undefined : () => {}}>
            {state !== "toast" && (
              <OnboardingButton variant="tertiary">Skip</OnboardingButton>
            )}
            <OnboardingButton variant="primary">Choose setup</OnboardingButton>
          </OnboardingFooter>
        }
      >
        {state === "toast" && <Toast />}
        {state === "modal" && (
          <Modal
            size="compact"
            title="Join Acme Web?"
            description="Maya Chen invited you to this project."
            onClose={() => {}}
            footer={
              <>
                <Button>Cancel</Button>
                <Button variant="primary">Join project</Button>
              </>
            }
          />
        )}
      </OnboardingShell>
    </OnboardingToastProvider>
  );
}

if (import.meta.env.DEV)
  createRoot(document.getElementById("root")!).render(<Foundation />);
