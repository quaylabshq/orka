import { LoaderIcon, RefreshCwIcon, TriangleAlertIcon } from "lucide-react";
import React, { useLayoutEffect, useRef, useState } from "react";
import { Button } from "./button.js";
import { IconButton } from "./icon-button.js";
import { Modal } from "./modal.js";
import "./page-heading.css";

export interface HeadingWarning {
  id: string;
  label: string;
  title: string;
  description: string;
  details?: readonly string[];
  action?: {
    label: string;
    busy?: boolean;
    onAction: () => void;
  };
}

export function PageHeading({
  children,
  warnings,
  status,
  actions,
}: {
  children: string;
  warnings?: readonly HeadingWarning[];
  status?: React.ReactNode;
  actions?: React.ReactNode;
}) {
  const heading = useRef<HTMLHeadingElement>(null);
  return (
    <div className="page-heading">
      <h1
        ref={heading}
        className="page-heading-title"
        title={children}
        tabIndex={-1}
      >
        {children}
      </h1>
      <div className="page-heading-trailing">
        {warnings && warnings.length > 0 && (
          <HeadingWarnings
            warnings={warnings}
            onRemoved={() => heading.current?.focus()}
          />
        )}
        {status}
        {actions}
      </div>
      {warnings && (
        <span className="sr-only" role="status">
          {warnings.map((warning) => warning.title).join(". ")}
        </span>
      )}
    </div>
  );
}

export function HeadingRefresh({
  label,
  busy,
  onRefresh,
}: {
  label: string;
  busy: boolean;
  onRefresh: () => void;
}) {
  return (
    <IconButton
      icon={busy ? LoaderIcon : RefreshCwIcon}
      size="sm"
      variant="secondary"
      className="page-heading-refresh"
      aria-label={label}
      title={busy ? "Refreshing…" : label}
      aria-busy={busy}
      aria-disabled={busy || undefined}
      onClick={() => {
        if (!busy) onRefresh();
      }}
    />
  );
}

function HeadingWarnings({
  warnings,
  onRemoved,
}: {
  warnings: readonly HeadingWarning[];
  onRemoved: () => void;
}) {
  const [open, setOpen] = useState(false);
  const pill = useRef<HTMLButtonElement>(null);
  const removed = useRef(onRemoved);
  removed.current = onRemoved;
  useLayoutEffect(() => {
    const button = pill.current;
    return () => {
      if (button && button === document.activeElement)
        requestAnimationFrame(() => removed.current());
    };
  }, []);
  const [only] = warnings;
  const single = warnings.length === 1;
  const act = (warning: HeadingWarning) => {
    setOpen(false);
    warning.action?.onAction();
  };
  return (
    <>
      <button
        ref={pill}
        type="button"
        className="index-status-pill index-access-pill page-heading-pill"
        data-tone="amber"
        data-state={open ? "open" : "closed"}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(true)}
      >
        <TriangleAlertIcon size={12} aria-hidden="true" />
        {single ? only.label : `${warnings.length} warnings`}
      </button>
      {open && (
        <Modal
          title={single ? only.title : `${warnings.length} warnings`}
          size="compact"
          className="page-heading-dialog"
          closeButton={false}
          onClose={() => setOpen(false)}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (pill.current?.isConnected) pill.current.focus();
            else removed.current();
          }}
          footer={
            <>
              <Button size="sm" onClick={() => setOpen(false)}>
                Close
              </Button>
              {single && only.action && (
                <Button
                  size="sm"
                  variant="primary"
                  data-autofocus
                  disabled={only.action.busy}
                  onClick={() => act(only)}
                >
                  {only.action.label}
                </Button>
              )}
            </>
          }
        >
          {single ? (
            <WarningText warning={only} />
          ) : (
            warnings.map((warning) => (
              <section
                key={warning.id}
                className="page-heading-warning"
                aria-labelledby={`page-heading-warning-${warning.id}`}
              >
                <h3 id={`page-heading-warning-${warning.id}`}>
                  {warning.title}
                </h3>
                <WarningText warning={warning} />
                {warning.action && (
                  <Button
                    size="sm"
                    aria-describedby={`page-heading-warning-${warning.id}`}
                    disabled={warning.action.busy}
                    onClick={() => act(warning)}
                  >
                    {warning.action.label}
                  </Button>
                )}
              </section>
            ))
          )}
        </Modal>
      )}
    </>
  );
}

function WarningText({ warning }: { warning: HeadingWarning }) {
  return (
    <>
      <p>{warning.description}</p>
      {warning.details?.map((detail) => (
        <p key={detail} className="page-heading-warning-detail">
          {detail}
        </p>
      ))}
    </>
  );
}
