import { useEffect, useState } from "react";
import type { ProjectResource } from "../../types.js";
import {
  useFeatureFlagEvaluation,
  useFlagExposure,
  type Variant,
} from "../platform/feature-flags.js";
import { Modal } from "../ui/modal.js";
import { PrivateCloudDialog } from "./private-cloud-dialog.js";
import { ShareDialog, type ShareDialogContext } from "./share-dialog.js";

export function ResourceShareDialog({
  resource,
  context,
  canSavePrivately,
  onClose,
  onCloseAutoFocus,
}: {
  resource: ProjectResource;
  context: ShareDialogContext;
  canSavePrivately: boolean;
  onClose: () => void;
  onCloseAutoFocus: (event: Event) => void;
}) {
  const scope = {
    accountId: context.state.user,
    serviceOrigin: context.state.config?.apiUrl,
    projectId: resource.projectId,
  };
  const evaluation = useFeatureFlagEvaluation(scope, canSavePrivately);
  const [initial, setInitial] = useState<{
    onlyMe: boolean;
    variant?: Variant;
  }>();
  const [teamSelected, setTeamSelected] = useState(false);
  useEffect(() => {
    if (evaluation === null) return;
    const variant = evaluation.default_sharing_policy;
    setInitial(
      (current) =>
        current ?? {
          onlyMe: canSavePrivately && variant === "treatment",
          variant,
        },
    );
  }, [canSavePrivately, evaluation]);
  useFlagExposure(
    scope,
    "default_sharing_policy",
    initial?.variant,
    canSavePrivately && context.isCurrent(resource),
  );
  if (!initial) {
    return (
      <Modal
        title="Share item"
        onClose={onClose}
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <p role="status">Preparing preview…</p>
      </Modal>
    );
  }
  if (initial.onlyMe && !teamSelected) {
    return (
      <PrivateCloudDialog
        resource={resource}
        accountId={scope.accountId}
        serviceOrigin={scope.serviceOrigin}
        stale={!context.isCurrent(resource)}
        savingOff={!canSavePrivately}
        onRefresh={() => void context.onRefresh()}
        canChooseTeam={
          resource.kind === "session"
            ? context.hasSession(resource)
            : context.isCurrent(resource)
        }
        onChooseTeam={() => setTeamSelected(true)}
        onClose={onClose}
        onCloseAutoFocus={onCloseAutoFocus}
      />
    );
  }
  return (
    <ShareDialog
      resource={resource}
      context={context}
      onClose={onClose}
      onCloseAutoFocus={onCloseAutoFocus}
    />
  );
}
