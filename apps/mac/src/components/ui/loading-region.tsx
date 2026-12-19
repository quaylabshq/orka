import React, { createContext, useContext, useEffect } from "react";
import { forgetShapes } from "skullet";
import { Skeleton, SkulletProvider, type SkeletonProps } from "skullet/react";

import { clearPermissionDrafts } from "../settings/settings-permission-model.js";

const LoadingScope = createContext("");
// Skullet draws its own shapes, so it takes the colors and radius of the package's th-skeleton.
const shape = {
  base: "var(--bg-control)",
  highlight: "var(--bg-control-pressed)",
};
const theme = {
  light: shape,
  dark: shape,
  radius: "var(--radius-sm)",
  animation: "pulse" as const,
  speed: "slow" as const,
};

export function LoadingProvider({
  scope,
  children,
}: {
  scope: string;
  children: React.ReactNode;
}) {
  useEffect(() => {
    forgetShapes();
    clearPermissionDrafts();
    return () => forgetShapes();
  }, [scope]);
  return (
    <LoadingScope.Provider value={scope}>
      <SkulletProvider theme={theme} reveal="smart">
        {children}
      </SkulletProvider>
    </LoadingScope.Provider>
  );
}

export function LoadingRegion<T>(
  props: SkeletonProps<T> & { label: string; id: string },
) {
  const scope = useContext(LoadingScope);
  const pending =
    !props.error &&
    !props.empty &&
    (props.loading ||
      (typeof props.children === "function" && props.data == null));
  return (
    <>
      <span className="sr-only" role={pending ? "status" : undefined}>
        {pending ? props.label : ""}
      </span>
      <Skeleton
        {...props}
        key={`${scope}:${props.id}`}
        id=""
        label={undefined}
        className={`loading-region ${props.className ?? ""}`}
      />
    </>
  );
}
