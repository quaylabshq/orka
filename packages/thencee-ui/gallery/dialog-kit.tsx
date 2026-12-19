// Markup helpers for the Dialogs section. Each renders package classes only, so a frame proves the package
// alone can build the dialog.
import { CircleAlert, LoaderCircle } from "lucide-react";
import { type ReactNode, useId } from "react";

export type Mode =
  "default" | "error" | "loading" | "long" | "done" | "options";
export type Size = "sm" | "md" | "lg";
export type Status = { kind: "error" | "busy"; text: string } | null;

/** A path or URL split so its last segment, with the slash before it, stays visible. */
export function Path({ value, invalid }: { value: string; invalid?: boolean }) {
  const cut = value.replace(/\/+$/, "").lastIndexOf("/");
  const head = cut > 0 ? value.slice(0, cut) : "";
  const tail = cut > 0 ? value.slice(cut) : value;
  return (
    <span
      className="th-path"
      title={value}
      aria-invalid={invalid || undefined}
      data-one-line
    >
      {head && <span className="th-path__head">{head}</span>}
      <span className="th-path__tail">
        <bdi>{tail}</bdi>
      </span>
    </span>
  );
}

export function Button({
  children,
  variant,
  size,
  busy,
  disabled,
  label,
}: {
  children: ReactNode;
  variant?: "primary" | "danger" | "ghost";
  size?: "sm";
  busy?: boolean;
  disabled?: boolean;
  label?: string;
}) {
  const classes = ["th-button"];
  if (variant) classes.push(`th-button--${variant}`);
  if (size) classes.push(`th-button--${size}`);
  return (
    <button
      type="button"
      className={classes.join(" ")}
      aria-busy={busy || undefined}
      aria-label={label}
      disabled={disabled}
    >
      <span className="th-button__content">{children}</span>
      <span className="th-button__spinner" aria-hidden="true">
        <LoaderCircle className="th-spinner" />
      </span>
    </button>
  );
}

/** The reserved line: empty, an error, or what is in progress. */
export function StatusLine({ status }: { status: Status }) {
  if (!status) return <p className="th-dialog__status" role="status" />;
  if (status.kind === "error")
    return (
      <p key="error" className="th-dialog__status" role="alert">
        <CircleAlert aria-hidden="true" />
        <span className="th-dialog__status-text" title={status.text}>
          {status.text}
        </span>
      </p>
    );
  return (
    <p className="th-dialog__status" role="status">
      <span className="th-dialog__status-text">{status.text}</span>
    </p>
  );
}

export function Subject({
  icon,
  name,
  meta,
}: {
  icon: ReactNode;
  name: string;
  meta?: string;
}) {
  return (
    <div className="th-dialog__subject" data-one-line>
      {icon}
      <span className="th-dialog__subject-name" title={name}>
        {name}
      </span>
      {meta && (
        <span className="th-dialog__subject-meta" title={meta}>
          {meta}
        </span>
      )}
    </div>
  );
}

export function Dialog({
  id,
  size = "md",
  title,
  subject,
  description,
  children,
  status,
  aside,
  actions,
}: {
  id: string;
  size?: Size;
  title: string;
  subject?: ReactNode;
  description?: string;
  children?: ReactNode;
  status: Status;
  aside?: ReactNode;
  actions: ReactNode;
}) {
  return (
    <div
      className={`th-dialog${size === "md" ? "" : ` th-dialog--${size}`}`}
      role="dialog"
      aria-modal="true"
      aria-labelledby={id}
    >
      <div className="th-dialog__header">
        <h4 id={id} className="th-dialog__title" title={title} data-one-line>
          {title}
        </h4>
        {subject}
        {description && <p className="th-dialog__description">{description}</p>}
      </div>
      {children && <div className="th-dialog__body">{children}</div>}
      <div className="th-dialog__footer">
        <StatusLine status={status} />
        <div className="th-dialog__actions">
          {aside && <div className="th-dialog__aside">{aside}</div>}
          {actions}
        </div>
      </div>
    </div>
  );
}

/** A labeled radio or checkbox option with a one-line hint. */
export function Choice({
  name,
  title,
  hint,
  checked,
  type = "radio",
  disabled,
  wrap,
  end,
  force,
}: {
  name: string;
  title: string;
  hint?: ReactNode;
  checked?: boolean;
  type?: "radio" | "checkbox";
  disabled?: boolean;
  wrap?: boolean;
  end?: ReactNode;
  force?: string;
}) {
  return (
    <label
      className={`th-choice__item${wrap ? " th-choice__item--wrap" : ""}`}
      data-force={force}
    >
      <input
        className="th-choice__input"
        type={type}
        name={name}
        defaultChecked={checked}
        disabled={disabled}
      />
      <span className="th-choice__text">
        <span className="th-choice__title" title={title} data-one-line>
          {title}
        </span>
        {hint && (
          <span className="th-choice__hint" data-one-line={!wrap || undefined}>
            {hint}
          </span>
        )}
      </span>
      {end && <span className="th-choice__end">{end}</span>}
    </label>
  );
}

/** An on and off setting: its title, the consequence as a hint, and a switch. Put it in th-choice__options. */
export function Setting({
  title,
  hint,
  on,
  disabled,
}: {
  title: string;
  hint?: string;
  on?: boolean;
  disabled?: boolean;
}) {
  return (
    <label className="th-choice__item th-choice__item--wrap">
      <span className="th-choice__text">
        <span className="th-choice__title" title={title} data-one-line>
          {title}
        </span>
        {hint && <span className="th-choice__hint">{hint}</span>}
      </span>
      <button
        type="button"
        role="switch"
        className="th-switch"
        aria-checked={on ? "true" : "false"}
        aria-label={title}
        disabled={disabled}
      >
        <span className="th-switch__thumb" />
      </button>
    </label>
  );
}

/** A labeled group of choices. Every frame gets its own radio name, so frames never share a selection. */
export function ChoiceGroup({
  legend,
  meta,
  type = "radio",
  disabled,
  scroll,
  options,
}: {
  legend: ReactNode;
  meta?: ReactNode;
  type?: "radio" | "checkbox";
  disabled?: boolean;
  scroll?: boolean;
  options: readonly {
    title: string;
    hint?: ReactNode;
    checked?: boolean;
    end?: ReactNode;
  }[];
}) {
  const name = useId();
  return (
    <fieldset className="th-choice" disabled={disabled}>
      <legend className="th-choice__legend">
        {legend}
        {meta && <span className="th-choice__legend-meta">{meta}</span>}
      </legend>
      <div
        className={
          scroll
            ? "th-choice__options th-choice__options--scroll"
            : "th-choice__options"
        }
      >
        {options.map((option) => (
          <Choice key={option.title} name={name} type={type} {...option} />
        ))}
      </div>
    </fieldset>
  );
}
