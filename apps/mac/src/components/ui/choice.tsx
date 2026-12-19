import React, { useId } from "react";
import { ChevronRightIcon, type LucideIcon } from "lucide-react";
import { Switch } from "./switch.js";
import "./choice.css";

export type ChoiceOption<T extends string> = {
  value: T;
  title: string;
  hint?: React.ReactNode;
};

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

export function Path({
  value,
  invalid,
  keep,
}: {
  value: string;
  invalid?: boolean;
  keep?: number;
}) {
  const cut =
    keep && value.length > keep
      ? value.length - keep
      : value.replace(/\/+$/, "").lastIndexOf("/");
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
