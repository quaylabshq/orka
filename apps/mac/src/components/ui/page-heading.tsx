import "./page-heading.css";

/** A screen's static title. It stays put while the screen's content scrolls. */
export function PageHeading({ children }: { children: string }) {
  return (
    <h1 className="page-heading" title={children}>
      {children}
    </h1>
  );
}
