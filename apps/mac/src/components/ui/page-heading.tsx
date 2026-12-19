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
  const actions = warnings.flatMap((warning) =>
    warning.action ? [warning.action] : [],
  );
  const act = () => {
    setOpen(false);
    for (const action of actions) if (!action.busy) action.onAction();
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
          description={single ? only.description : undefined}
          size="compact"
          closeButton={false}
          onClose={() => setOpen(false)}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (pill.current?.isConnected) pill.current.focus();
            else removed.current();
          }}
          footer={
            <>
              <Button onClick={() => setOpen(false)}>Close</Button>
              {actions.length > 0 && (
                <Button
                  variant="primary"
                  disabled={actions.every((action) => action.busy)}
                  onClick={act}
                >
                  {single ? actions[0].label : "Try all"}
                </Button>
              )}
            </>
          }
        >
          {single ? (
            only.details?.length ? (
              <WarningList
                items={only.details.map((detail) => ({
                  key: detail,
                  hint: detail,
                }))}
              />
            ) : null
          ) : (
            <WarningList
              items={warnings.map((warning) => ({
                key: warning.id,
                title: warning.title,
                hint: warning.description,
              }))}
            />
          )}
        </Modal>
      )}
    </>
  );
}

function WarningList({
  items,
}: {
  items: readonly { key: string; title?: string; hint: string }[];
}) {
  return (
    <div
      className={
        items.length > 5
          ? "th-choice__options th-choice__options--scroll"
          : "th-choice__options"
      }
    >
      {items.map((item) => (
        <div key={item.key} className="th-choice__item th-choice__item--wrap">
          <span className="th-choice__text">
            {item.title && (
              <span className="th-choice__title" title={item.title}>
                {item.title}
              </span>
            )}
            <span className="th-choice__hint">{item.hint}</span>
          </span>
        </div>
      ))}
    </div>
  );
}
