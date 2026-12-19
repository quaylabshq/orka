import React, { useId } from "react";
import { ChevronRightIcon, type LucideIcon } from "lucide-react";
import { Switch } from "./switch.js";

// Dialog pieces from the design system: th-choice, th-disclosure and th-path. Each renders package
// classes only, so the app and the gallery draw them the same way.

export type ChoiceOption<T extends string> = {
  value: T;
  title: string;
  hint?: React.ReactNode;
};

/** One choice from a short list where each option needs a one-line hint, such as who can see a link. */
export function ChoiceGroup<T extends string>({
  legend,
  meta,
  value,
  options,
  disabled,
  onChange,
}: {
  legend: React.ReactNode;
  meta?: React.ReactNode;
  value: T;
  options: readonly ChoiceOption<T>[];
  disabled?: boolean;
  onChange: (value: T) => void;
}) {
  const name = useId();
  return (
    <fieldset className="th-choice" disabled={disabled}>
      <legend className="th-choice__legend">
        {legend}
        {meta && <span className="th-choice__legend-meta">{meta}</span>}
      </legend>
      <div className="th-choice__options">
        {options.map((option) => (
          <label key={option.value} className="th-choice__item">
            <input
              className="th-choice__input"
              type="radio"
              name={name}
              checked={option.value === value}
              onChange={() => onChange(option.value)}
            />
            <span className="th-choice__text">
              <span className="th-choice__title" title={option.title}>
                {option.title}
              </span>
              {option.hint && (
                <span className="th-choice__hint">{option.hint}</span>
              )}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

/** Several choices from a list, such as teammates. Past five it scrolls inside its block. */
export function CheckList({
  legend,
  options,
  checked,
  disabled,
  onChange,
}: {
  legend: React.ReactNode;
  options: readonly { value: string; title: string; hint?: React.ReactNode }[];
  checked: ReadonlySet<string>;
  disabled?: boolean;
  onChange: (value: string, checked: boolean) => void;
}) {
  return (
    <fieldset className="th-choice" disabled={disabled}>
      <legend className="th-choice__legend">{legend}</legend>
      <div
        className={
          options.length > 5
            ? "th-choice__options th-choice__options--scroll"
            : "th-choice__options"
        }
      >
        {options.map((option) => (
          <label key={option.value} className="th-choice__item">
            <input
              className="th-choice__input"
              type="checkbox"
              checked={checked.has(option.value)}
              onChange={(event) =>
                onChange(option.value, event.currentTarget.checked)
              }
            />
            <span className="th-choice__text">
              <span className="th-choice__title" title={option.title}>
                {option.title}
              </span>
              {option.hint && (
                <span className="th-choice__hint">{option.hint}</span>
              )}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}

/** An on and off setting: its title, the consequence as a hint, and a switch. Put it in SettingGroup. */
export function Setting({
  title,
  hint,
  ...props
}: {
  title: string;
  hint?: React.ReactNode;
} & Omit<React.ComponentProps<typeof Switch>, "title">) {
  return (
    <label className="th-choice__item th-choice__item--wrap">
      <span className="th-choice__text">
        <span className="th-choice__title" title={title}>
          {title}
        </span>
        {hint && <span className="th-choice__hint">{hint}</span>}
      </span>
      <Switch {...props} />
    </label>
  );
}

export function SettingGroup({ children }: { children: React.ReactNode }) {
  return <div className="th-choice__options">{children}</div>;
}

/** Controls most people never change. The summary states their current values while closed. */
export function Disclosure({
  icon: Icon,
  label,
  value,
  open,
  onToggle,
  children,
}: {
  icon?: LucideIcon;
  label: string;
  value: React.ReactNode;
  open?: boolean;
  onToggle?: (open: boolean) => void;
  children: React.ReactNode;
}) {
  return (
    <details
      className="th-disclosure"
      open={open}
      onToggle={(event) => onToggle?.(event.currentTarget.open)}
    >
      <summary className="th-disclosure__summary">
        {Icon && <Icon aria-hidden="true" />}
        <span className="th-disclosure__label">{label}</span>
        <span className="th-disclosure__value">{value}</span>
        <ChevronRightIcon aria-hidden="true" />
      </summary>
      <div className="th-disclosure__body">{children}</div>
    </details>
  );
}

/** A path or URL on one line; the head truncates so its last segment stays visible. */
export function Path({ value, invalid }: { value: string; invalid?: boolean }) {
  const cut = value.replace(/\/+$/, "").lastIndexOf("/");
  const head = cut > 0 ? value.slice(0, cut) : "";
  const tail = cut > 0 ? value.slice(cut) : value;
  return (
    <span className="th-path" title={value} aria-invalid={invalid || undefined}>
      {head && <span className="th-path__head">{head}</span>}
      <span className="th-path__tail">
        <bdi>{tail}</bdi>
      </span>
    </span>
  );
}
