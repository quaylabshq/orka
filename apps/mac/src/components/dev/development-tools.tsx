import React, { lazy, Suspense } from "react";

const Agentation =
  import.meta.env.DEV || import.meta.env.MODE === "annotations"
    ? lazy(() => import("./annotation-tools.js"))
    : null;

export function DevelopmentTools({ children }: { children: React.ReactNode }) {
  return (
    <>
      {children}
      {Agentation && (
        <Suspense fallback={null}>
          <Agentation />
        </Suspense>
      )}
    </>
  );
}
