import type { ReactNode } from "react";
import type { IconGlyph } from "./icons.js";
import "./empty-state.css";

type EmptyIllustration =
  "project" | "updates" | "session" | "memory" | "plan" | "skill" | "search";

export function EmptyState({
  title,
  description,
  illustration,
  icon: Glyph,
  heading: Heading = "h2",
  announce = false,
  actions,
  details,
}: {
  title: string;
  description?: string;
  illustration?: EmptyIllustration;
  icon?: IconGlyph;
  size?: "collection" | "compact" | "workspace";
  heading?: "h2" | "h3";
  announce?: boolean;
  actions?: ReactNode;
  details?: ReactNode;
}) {
  return (
    <div className="th-empty">
      {illustration && (
        <img
          src={`/empty-states/${illustration}.svg`}
          width={192}
          height={128}
          alt=""
          draggable={false}
        />
      )}
      {Glyph && <Glyph aria-hidden="true" focusable="false" />}
      <div className="th-empty__copy" role={announce ? "status" : undefined}>
        <Heading className="th-empty__title">{title}</Heading>
        {description && <p className="th-empty__description">{description}</p>}
      </div>
      {actions && <div className="th-empty__actions">{actions}</div>}
      {details}
    </div>
  );
}
