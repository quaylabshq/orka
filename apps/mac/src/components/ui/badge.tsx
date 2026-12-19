import type { ReactNode } from "react";

/** "unread" is the copper tone for items a teammate changed that you have not seen, and nothing else. */
export type BadgeTone =
  "neutral" | "accent" | "success" | "warning" | "danger" | "unread";

const tones: Record<BadgeTone, string> = {
  neutral: "th-badge",
  accent: "th-badge th-badge--accent",
  success: "th-badge th-badge--success",
  warning: "th-badge th-badge--warning",
  danger: "th-badge th-badge--danger",
  unread: "th-badge th-badge--unread",
};

export function Badge({
  tone = "neutral",
  children,
}: {
  tone?: BadgeTone;
  children: ReactNode;
}) {
  return <span className={tones[tone]}>{children}</span>;
}
