import React from "react";

export interface SegmentedOption<T extends string> {
  value: T;
  label: React.ReactNode;
  disabled?: boolean;
}

const steps: Record<string, number> = {
  ArrowLeft: -1,
  ArrowUp: -1,
  ArrowRight: 1,
  ArrowDown: 1,
};

export function SegmentedControl<T extends string>({
  label,
  value,
  options,
  onChange,
  disabled = false,
  className = "",
}: {
  label: string;
  value: T;
  options: SegmentedOption<T>[];
  onChange: (value: T) => void;
  disabled?: boolean;
  className?: string;
}) {
  const enabled = options.filter((option) => !disabled && !option.disabled);
  const stop = enabled.some((option) => option.value === value)
    ? value
    : enabled[0]?.value;
  const move = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    const buttons = [
      ...event.currentTarget.parentElement!.querySelectorAll<HTMLButtonElement>(
        "button:not(:disabled)",
      ),
    ];
    const from = buttons.indexOf(event.currentTarget);
    if (from < 0) return;
    const to =
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? buttons.length - 1
          : event.key in steps
            ? (from + steps[event.key] + buttons.length) % buttons.length
            : -1;
    if (to < 0) return;
    event.preventDefault();
    buttons[to].focus();
  };
  return (
    <div
      className={`th-segmented ${className}`.trim()}
      role="group"
      aria-label={label}
      data-disabled={disabled || undefined}
    >
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          className="th-segmented__item"
          aria-pressed={value === option.value}
          data-state={value === option.value ? "on" : "off"}
          disabled={disabled || option.disabled}
          tabIndex={option.value === stop ? 0 : -1}
          onKeyDown={move}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
