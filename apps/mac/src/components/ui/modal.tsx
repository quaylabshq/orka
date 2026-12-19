import React from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { XIcon } from "lucide-react";
import { IconButton } from "./icon-button.js";
import { ToastViewport, useToastEscape } from "./toasts.js";

export type ModalSize = "compact" | "default" | "wide";

const sizes: Record<ModalSize, string> = {
  compact: "th-dialog th-dialog--compact",
  default: "th-dialog",
  wide: "th-dialog th-dialog--wide",
};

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
  const hasFooter = Boolean(footer || error);
  if (legacyFrame)
    return (
      <DialogFrame
        {...events}
        onClose={onClose}
        className={`modal toast-host-modal ${className}`.trim()}
        backdropClassName={`overlay-backdrop ${events.backdropClassName ?? ""}`}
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
      className={`${sizes[size]} ${className}`.trim()}
      backdropClassName={`th-dialog-overlay ${events.backdropClassName ?? ""}`}
    >
      <div className="th-dialog__header">
        <Dialog.Title className="th-dialog__title" title={heading ?? title}>
          {heading ?? title}
        </Dialog.Title>
        {closeButton && (
          <IconButton
            className="th-dialog__close"
            icon={XIcon}
            size="sm"
            variant="tertiary"
            aria-label={closeLabel}
            title="Close"
            disabled={closeDisabled}
            onClick={onClose}
          />
        )}
      </div>
      <div className="th-dialog__body th-dialog__body--stack">{children}</div>
      {hasFooter && (
        <footer
          className={
            error && fullWidthError
              ? "th-dialog__footer th-dialog__footer--wrap"
              : "th-dialog__footer"
          }
        >
          {error && (
            <p
              className="th-dialog__error"
              role="alert"
              title={error}
              tabIndex={fullWidthError ? 0 : undefined}
            >
              {error}
            </p>
          )}
          {footer}
        </footer>
      )}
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
      backdropClassName={`overlay-backdrop ${events.backdropClassName ?? ""}`}
    >
      <Dialog.Title className="sr-only">{title}</Dialog.Title>
      {children}
    </DialogFrame>
  );
}

function focusModalContent(event: Event) {
  const frame = event.currentTarget as HTMLElement;
  event.preventDefault();
  const candidates = frame.querySelectorAll<HTMLElement>(
    ":is(.th-dialog__body, .th-dialog__footer) :is(input, select, textarea, button, a[href], [tabindex])",
  );
  for (const candidate of Array.from(candidates)) {
    if (candidate.tabIndex < 0 || candidate.matches(":disabled")) continue;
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
  backdropClassName,
}: Omit<DialogEvents, "backdropClassName"> & {
  onClose: () => void;
  className: string;
  backdropClassName: string;
  children: React.ReactNode;
  accessibleLabel?: string;
  onOpenAutoFocus?: (event: Event) => void;
}) {
  const [hostsToasts, setHostsToasts] = React.useState(false);
  const frame = React.useCallback((node: HTMLDivElement | null) => {
    if (node && !node.getAnimations?.().length) setHostsToasts(true);
  }, []);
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
          className={backdropClassName.trim()}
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
        />
        <Dialog.Content
          ref={frame}
          className={className}
          aria-describedby={undefined}
          {...(accessibleLabel && {
            "aria-label": accessibleLabel,
            "aria-labelledby": undefined,
          })}
          onKeyDownCapture={onKeyDownCapture}
          onOpenAutoFocus={onOpenAutoFocus}
          onAnimationEnd={(event) => {
            if (event.target === event.currentTarget) setHostsToasts(true);
          }}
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
          {children}
          {hostsToasts && <ToastViewport modal />}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
