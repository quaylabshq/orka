import "./page-heading.css";

export function PageHeading({ children }: { children: string }) {
  return (
    <h1 className="page-heading" title={children}>
      {children}
    </h1>
  );
}
