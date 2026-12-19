import {
  CircleAlertIcon,
  InfoIcon,
  TriangleAlertIcon,
  type LucideIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "./button.js";

export type BannerTone = "info" | "warning" | "danger";

export interface BannerAction {
  label: string;
  onClick: () => void;
  disabled?: boolean;
}

const tones: Record<BannerTone, { className: string; icon: LucideIcon }> = {
  info: { className: "th-banner", icon: InfoIcon },
  warning: {
    className: "th-banner th-banner--warning",
    icon: TriangleAlertIcon,
  },
  danger: { className: "th-banner th-banner--danger", icon: CircleAlertIcon },
};

/**
 * Renders its slot even with no message, so the slot's height stays reserved and
 * showing or hiding the banner never moves the content around it.
 */
export function Banner({
  tone = "info",
  action,
  children,
}: {
  tone?: BannerTone;
  action?: BannerAction;
  children?: ReactNode;
}) {
  const { className, icon: Glyph } = tones[tone];
  const shown =
    children !== undefined && children !== null && children !== false;
  return (
    <div className="th-banner-slot">
      {shown && (
        <div
          className={className}
          role={tone === "danger" ? "alert" : "status"}
        >
          <Glyph aria-hidden="true" />
          <span
            className="th-banner__text"
            title={typeof children === "string" ? children : undefined}
          >
            {children}
          </span>
          {action && (
            <div className="th-banner__actions">
              <Button
                size="sm"
                variant={tone === "info" ? "tertiary" : "secondary"}
                disabled={action.disabled}
                onClick={action.onClick}
              >
                {action.label}
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
