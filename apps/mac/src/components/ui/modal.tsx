import React from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { CircleAlertIcon, type LucideIcon } from "lucide-react";
import { motion } from "motion/react";
import { Button } from "./button.js";
import { useUiMotion } from "./use-ui-motion.js";
import { ToastViewport, useToastEscape } from "./toasts.js";
import "./modal.css";

export type ModalSize = "compact" | "default" | "wide";

interface DialogEvents {
  onEscapeKeyDown?: (event: KeyboardEvent) => void;
  onCloseAutoFocus?: (event: Event) => void;
  onKeyDownCapture?: React.KeyboardEventHandler<HTMLDivElement>;
  dismissOnBackdrop?: boolean;
  backdropClassName?: string;
}

export interface ModalProps extends DialogEvents {
  title: string;
  heading?: string;
  subject?: { icon: LucideIcon; name: string; meta?: string };
  description?: React.ReactNode;
  progress?: string;
  onClose: () => void;
  size?: ModalSize;
  footer?: React.ReactNode;
  error?: string;
  fullWidthError?: boolean;
  closeButton?: boolean;
  closeLabel?: string;
  closeDisabled?: boolean;
  className?: string;
  children?: React.ReactNode;
  legacyFrame?: boolean;
}

export function Modal({
  title,
  heading,
  subject,
  description,
  progress,
  onClose,
  size = "default",
  footer,
  error,
  fullWidthError = false,
  closeButton = true,
  closeLabel = "Close",
  closeDisabled,
  className = "",
  children,
  legacyFrame = false,
  ...events
}: ModalProps) {
  const actions =
    footer ??
    (closeButton ? (
      <Button
        aria-label={closeLabel === "Close" ? undefined : closeLabel}
        disabled={closeDisabled}
        onClick={onClose}
      >
        Close
      </Button>
    ) : undefined);
  const hasFooter = Boolean(actions || error);
  if (legacyFrame)
    return (
      <DialogFrame
        {...events}
        onClose={onClose}
        className={`modal toast-host-modal ${className}`.trim()}
      >
        <Dialog.Title className="sr-only">{title}</Dialog.Title>
        {children}
      </DialogFrame>
    );
  return (
    <DialogFrame
      {...events}
      onClose={onClose}
      accessibleLabel={heading ? title : undefined}
      onOpenAutoFocus={focusModalContent}
      className={`modal toast-host-modal ui-modal ui-modal--${size} ${className}`.trim()}
    >
      <div className="ui-modal-header">
        <Dialog.Title title={heading ?? title}>{heading ?? title}</Dialog.Title>
        {subject && (
          <div className="ui-modal-subject">
            <subject.icon aria-hidden="true" />
            <span className="ui-modal-subject-name" title={subject.name}>
              {subject.name}
            </span>
            {subject.meta && (
              <span className="ui-modal-subject-meta" title={subject.meta}>
                {subject.meta}
              </span>
            )}
          </div>
        )}
        {description && <p className="ui-modal-description">{description}</p>}
      </div>
      <div className="ui-modal-body" data-has-footer={hasFooter || undefined}>
        {children}
      </div>
      {hasFooter &&
        (error ? (
          <p
            className="ui-modal-status ui-modal-error"
            role="alert"
            title={error}
            tabIndex={fullWidthError ? 0 : undefined}
            data-full-width-error={fullWidthError || undefined}
          >
            <CircleAlertIcon aria-hidden="true" />
            <span>{error}</span>
          </p>
        ) : progress ? (
          <p className="ui-modal-status ui-modal-progress" role="status">
            {progress}
          </p>
        ) : (
          <div className="ui-modal-status" aria-hidden="true" />
        ))}
      {actions && <footer className="ui-modal-footer">{actions}</footer>}
    </DialogFrame>
  );
}

export function Drawer({
  title,
  onClose,
  className = "",
  children,
  ...events
}: DialogEvents & {
  title: string;
  onClose: () => void;
  className?: string;
  children: React.ReactNode;
}) {
  return (
    <DialogFrame
      {...events}
      onClose={onClose}
      className={`drawer ${className}`.trim()}
      entryScale={1}
    >
      <Dialog.Title className="sr-only">{title}</Dialog.Title>
      {children}
    </DialogFrame>
  );
}

const focusable = "input, select, textarea, button, a[href], [tabindex]";
const textEntry =
  "input:not([type=checkbox], [type=radio], [type=button], [type=hidden]), textarea";

function focusModalContent(event: Event) {
  const frame = event.currentTarget as HTMLElement;
  event.preventDefault();
  const enabled = (selector: string) =>
    Array.from(frame.querySelectorAll<HTMLElement>(selector)).filter(
      (element) => element.tabIndex >= 0 && !element.matches(":disabled"),
    );
  const actions = enabled(".ui-modal-footer button");
  const waiting = !!frame.querySelector(
    ".ui-modal-footer > button:last-child:disabled",
  );
  const main = waiting ? undefined : actions.pop();
  const footer = !main
    ? actions
    : main.matches("[class*=danger]")
      ? [...actions, main]
      : [main, ...actions];
  const body = enabled(`.ui-modal-body :is(${focusable})`);
  const candidates = [
    ...enabled("[data-autofocus]"),
    ...(waiting
      ? [...body, ...footer]
      : [...enabled(`.ui-modal-body :is(${textEntry})`), ...footer, ...body]),
  ];
  for (const candidate of candidates) {
    candidate.focus();
    if (document.activeElement === candidate) return;
  }
  frame.focus();
}

function DialogFrame({
  onClose,
  className,
  children,
  accessibleLabel,
  onOpenAutoFocus,
  onEscapeKeyDown,
  onCloseAutoFocus,
  onKeyDownCapture,
  dismissOnBackdrop = false,
  backdropClassName = "",
  entryScale = 0.97,
}: DialogEvents & {
  onClose: () => void;
  className: string;
  children: React.ReactNode;
  accessibleLabel?: string;
  onOpenAutoFocus?: (event: Event) => void;
  entryScale?: number;
}) {
  const { transition, reduced } = useUiMotion("--duration-slow");
  const [hostsToasts, setHostsToasts] = React.useState(
    reduced || entryScale === 1,
  );
  const dismissToastOnEscape = useToastEscape();
  const [returnFocusTo] = React.useState(() =>
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  return (
    <Dialog.Root open onOpenChange={(value) => !value && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay
          asChild
          onPointerDown={
            dismissOnBackdrop
              ? (event) => {
                  if (
                    event.button === 0 &&
                    !event.defaultPrevented &&
                    event.target === event.currentTarget
                  )
                    onClose();
                }
              : undefined
          }
        >
          <motion.div
            className={`overlay-backdrop ${backdropClassName}`.trim()}
            initial={reduced ? false : { opacity: 0 }}
            animate={{ opacity: 1 }}
            transition={transition}
          />
        </Dialog.Overlay>
        <Dialog.Content
          asChild
          className={className}
          aria-describedby={undefined}
          {...(accessibleLabel && {
            "aria-label": accessibleLabel,
            "aria-labelledby": undefined,
          })}
          onKeyDownCapture={onKeyDownCapture}
          onOpenAutoFocus={onOpenAutoFocus}
          onEscapeKeyDown={(event) => {
            if (!dismissToastOnEscape(event)) onEscapeKeyDown?.(event);
          }}
          onCloseAutoFocus={(event) => {
            onCloseAutoFocus?.(event);
            if (event.defaultPrevented) return;
            event.preventDefault();
            returnFocusTo?.focus();
          }}
        >
          <motion.div
            initial={reduced ? false : { opacity: 0, scale: entryScale }}
            animate={{ opacity: 1, scale: 1 }}
            transition={transition}
            onAnimationComplete={() => setHostsToasts(true)}
          >
            {children}
            {hostsToasts && <ToastViewport modal />}
          </motion.div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
