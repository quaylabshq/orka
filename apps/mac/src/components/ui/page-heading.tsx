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
    onAction: (options?: { reported: boolean }) => void;
    retry?: { fixed: string };
  };
}

type Attempt = { id: string; fixed: string };

function focusUntilBlur(element: HTMLElement | null) {
  if (!element) return;
  element.tabIndex = -1;
  element.addEventListener("blur", () => element.removeAttribute("tabindex"), {
    once: true,
  });
  element.focus();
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
      <h1 ref={heading} className="page-heading-title" title={children}>
        {children}
      </h1>
      <div className="page-heading-trailing">
        {warnings && warnings.length > 0 && (
          <HeadingWarnings
            warnings={warnings}
            onRemoved={() => focusUntilBlur(heading.current)}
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
      const focus = document.activeElement;
      if (button !== focus && !focus?.closest('[role="dialog"]')) return;
      requestAnimationFrame(() => {
        if (!document.activeElement || document.activeElement === document.body)
          removed.current();
      });
    };
  }, []);
  const [attempt, setAttempt] = useState<Attempt[] | null>(null);
  const [only] = warnings;
  const single = warnings.length === 1;
  const retries = warnings.filter((warning) => warning.action?.retry);
  const others = warnings.filter(
    (warning) => warning.action && !warning.action.retry,
  );
  const busy = (id: string) =>
    Boolean(warnings.find((warning) => warning.id === id)?.action?.busy);
  const present = (id: string) => warnings.some((warning) => warning.id === id);
  const trying = attempt?.some((entry) => busy(entry.id));
  const outcome = attempt && !trying ? result(attempt, present) : undefined;
  const close = () => {
    setOpen(false);
    setAttempt(null);
  };
  const run = (warning: HeadingWarning) => {
    close();
    warning.action?.onAction();
  };
  const waiting = trying || retries.every((warning) => warning.action!.busy);
  const tryAll = () => {
    if (waiting) return;
    setAttempt(
      retries.map((warning) => ({
        id: warning.id,
        fixed: warning.action!.retry!.fixed,
      })),
    );
    for (const warning of retries) warning.action!.onAction({ reported: true });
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
          progress={trying ? "Trying again…" : undefined}
          error={outcome}
          onClose={close}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (pill.current?.isConnected) pill.current.focus();
            else removed.current();
          }}
          footer={
            <>
              <Button onClick={close}>Close</Button>
              {single && only.action ? (
                <Button
                  variant="primary"
                  disabled={only.action.busy}
                  onClick={() => run(only)}
                >
                  {only.action.label}
                </Button>
              ) : (
                <>
                  {retries.length > 0 && (
                    <Button
                      variant={others.length ? "secondary" : "primary"}
                      aria-disabled={waiting || undefined}
                      onClick={tryAll}
                    >
                      {retries.length > 1 ? "Try all" : "Try again"}
                    </Button>
                  )}
                  {others.map((warning) => (
                    <Button
                      key={warning.id}
                      variant="primary"
                      disabled={warning.action!.busy}
                      onClick={() => run(warning)}
                    >
                      {warning.action!.label}
                    </Button>
                  ))}
                </>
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

function result(attempt: Attempt[], present: (id: string) => boolean) {
  const failed = attempt.filter((entry) => present(entry.id));
  if (!failed.length) return undefined;
  const fixed = attempt.filter((entry) => !present(entry.id));
  const still = failed.length === 1 ? "this" : "these";
  return fixed.length
    ? `${fixed.map((entry) => entry.fixed).join(" ")} Trying again didn’t fix ${still}.`
    : `Trying again didn’t fix ${still}.`;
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
