import { TriangleAlertIcon } from "lucide-react";
import { createContext, useRef, type ReactNode, type Ref } from "react";
import { Button } from "../ui/button.js";
import { EmptyState } from "../ui/empty-state.js";
import { HeadingWarnings, type HeadingWarning } from "../ui/page-heading.js";
import type { Snapshot } from "../../types.js";

export const RevertInFlight = createContext<
  (reverting: boolean, succeeded?: boolean) => void
>(() => undefined);

export interface SettingsEditor {
  dirty: boolean;
  save: () => Promise<true | string>;
  pendingSave?: boolean;
  draftText?: () => string;
  discard: () => void;
}
export const settingsScope = (state: Snapshot, projectId = "") =>
  JSON.stringify([state.profile, state.user, state.config?.apiUrl, projectId]);

export function SettingsHeading({
  title,
  description,
  action,
  headingRef,
  warnings,
}: {
  title: string;
  description?: string;
  action?: ReactNode;
  headingRef?: Ref<HTMLHeadingElement>;
  warnings?: readonly HeadingWarning[];
}) {
  const line = useRef<HTMLDivElement>(null);
  const shown = warnings?.length ? warnings : null;
  return (
    <div className="settings-heading" ref={line}>
      <div>
        <h2 ref={headingRef} tabIndex={-1} title={title}>
          {title}
        </h2>
        {description && <p>{description}</p>}
      </div>
      {(shown || action) && (
        <div className="settings-heading-trailing">
          {shown && (
            <HeadingWarnings
              warnings={shown}
              onRemoved={() => line.current?.querySelector("h2")?.focus()}
            />
          )}
          {action}
        </div>
      )}
      {shown && (
        <span className="sr-only" role="status">
          {shown.map((warning) => warning.title).join(". ")}
        </span>
      )}
    </div>
  );
}

export function SettingsLoadError({
  title,
  detail,
  onRetry,
}: {
  title: string;
  detail?: string;
  onRetry: () => void;
}) {
  return (
    <div role="alert">
      <EmptyState
        size="compact"
        heading="h3"
        icon={TriangleAlertIcon}
        title={title}
        description={detail || undefined}
        actions={
          <Button size="sm" variant="primary" onClick={onRetry}>
            Try again
          </Button>
        }
      />
    </div>
  );
}
