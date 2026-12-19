import { type IconGlyph } from "./icons.js";
import React, { useId } from "react";
import { type ControlSize } from "./icon.js";

export interface FieldProps {
  label?: string;
  hint?: string;
  error?: string;
  size?: ControlSize;
  icon?: IconGlyph;
  className?: string;
}

export function useFieldIds(
  id?: string,
  describedBy?: string,
  hint?: string,
  error?: string,
) {
  const generated = useId();
  const inputId = id ?? generated;
  return {
    inputId,
    description:
      [
        describedBy,
        error ? `${inputId}-error` : hint ? `${inputId}-hint` : null,
      ]
        .filter(Boolean)
        .join(" ") || undefined,
  };
}

const sizes = { lg: " th-input--lg", md: "", sm: " th-input--sm" };

export function Field({
  id,
  label,
  hint,
  error,
  size = "md",
  icon: Glyph,
  className = "",
  disabled,
  readOnly,
  multiline,
  trailing,
  children,
}: FieldProps & {
  id: string;
  disabled?: boolean;
  readOnly?: boolean;
  multiline?: boolean;
  trailing?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <div
      className={`th-field ${className}`.trim()}
      data-disabled={disabled || undefined}
      data-readonly={readOnly || undefined}
    >
      {label && (
        <label className="th-field__label" htmlFor={id}>
          {label}
        </label>
      )}
      {multiline ? (
        children
      ) : (
        <div className={`th-input${sizes[size]}`}>
          {Glyph && <Glyph aria-hidden="true" focusable="false" />}
          {children}
          {trailing}
        </div>
      )}
      {(hint !== undefined || error !== undefined) && (
        <span className="th-field__message">
          <span id={`${id}-error`} role="alert">
            {error}
          </span>
          {!error && hint && <span id={`${id}-hint`}>{hint}</span>}
        </span>
      )}
    </div>
  );
}
