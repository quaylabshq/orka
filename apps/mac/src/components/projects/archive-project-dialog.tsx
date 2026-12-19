import type { Project } from "../../types.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { projectLabel } from "../workspace/project-navigation.js";

export function ArchiveProjectDialog({
  project,
  onArchive,
  onClose,
  onCloseAutoFocus,
}: {
  project: Project;
  onArchive: () => void;
  onClose: () => void;
  onCloseAutoFocus?: (event: Event) => void;
}) {
  return (
    <Modal
      title={`Archive ${projectLabel(project)}?`}
      className="settings-confirm project-lifecycle-confirm"
      size="compact"
      onClose={onClose}
      onCloseAutoFocus={onCloseAutoFocus}
      footer={
        <>
          <Button size="sm" onClick={onClose}>
            Cancel
          </Button>
          <Button
            size="sm"
            variant="secondary"
            className="project-lifecycle-danger"
            onClick={onArchive}
          >
            Archive
          </Button>
        </>
      }
    >
      <p>
        Pending invites and public links will be removed and won’t come back if
        you restore.
      </p>
    </Modal>
  );
}
