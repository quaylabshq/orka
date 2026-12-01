import React, { lazy, Suspense, useState } from "react";

const DesignSystem = import.meta.env.DEV
  ? lazy(() => import("./design-system.js"))
  : null;

const Agentation =
  import.meta.env.DEV || import.meta.env.MODE === "annotations"
    ? lazy(() => import("./annotation-tools.js"))
    : null;

export function DevelopmentTools({ children }: { children: React.ReactNode }) {
  const [designSystem, setDesignSystem] = useState(
    import.meta.env.DEV &&
      new URLSearchParams(window.location.search).has("design-system"),
  );
  return (
    <>
      {children}
      {Agentation && (
        <Suspense fallback={null}>
          <Agentation />
        </Suspense>
      )}
      {DesignSystem && designSystem && (
        <Suspense fallback={null}>
          <DesignSystem onClose={() => setDesignSystem(false)} />
        </Suspense>
      )}
    </>
  );
}
