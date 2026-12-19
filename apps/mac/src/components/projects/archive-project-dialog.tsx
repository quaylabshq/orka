import { FolderIcon } from "lucide-react";
import type { Project } from "../../types.js";
import { Button } from "../ui/button.js";
import { Modal } from "../ui/modal.js";
import { projectLabel } from "../workspace/project-navigation.js";

/** Archiving is reversible, so the confirm focuses its action, not Cancel. */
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
      title="Archive project?"
      className="project-lifecycle-confirm"
      size="compact"
      subject={{ icon: FolderIcon, name: projectLabel(project) }}
      description="Pending invites and public links will be removed and won’t come back if you restore."
      onClose={onClose}
      onCloseAutoFocus={onCloseAutoFocus}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" onClick={onArchive}>
            Archive project
          </Button>
        </>
      }
    />
  );
}
