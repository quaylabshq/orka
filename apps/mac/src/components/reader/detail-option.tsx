import React, { createContext, useMemo } from "react";

export type DetailOption = "a" | "b" | "c";

const params = new URLSearchParams(
  typeof window === "undefined" ? "" : window.location.search,
);
const requested = params.get("detail-layout");

export const detailOption: DetailOption | null =
  requested === "a" || requested === "b" || requested === "c"
    ? requested
    : null;
export const detailPanelOpen = params.get("detail-panel") === "open";

export const DetailBackContext = createContext<{
  label: string;
  onBack: () => void;
} | null>(null);

export function DetailBack({
  label,
  onBack,
  children,
}: {
  label: string;
  onBack: () => void;
  children: React.ReactNode;
}) {
  const value = useMemo(() => ({ label, onBack }), [label, onBack]);
  return <DetailBackContext value={value}>{children}</DetailBackContext>;
}
