import { LoaderCircleIcon } from "lucide-react";
import React, { forwardRef } from "react";
import type { ControlSize } from "./icon.js";

export type ButtonVariant = "primary" | "secondary" | "tertiary";

const variants = {
  primary: " th-button--primary",
  secondary: "",
  tertiary: " th-button--ghost",
};
const sizes = { lg: " th-button--lg", md: "", sm: " th-button--sm" };

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ControlSize;
  loading?: boolean;
}

function labelled(children: React.ReactNode) {
  const nodes: React.ReactNode[] = [];
  let text = "";
  const flush = () => {
    if (!text) return;
    nodes.push(
      <span key={`label-${nodes.length}`} className="th-button__label">
        {text}
      </span>,
    );
    text = "";
  };
  for (const child of React.Children.toArray(children)) {
    if (typeof child === "string" || typeof child === "number") {
      text += child;
    } else {
      flush();
      nodes.push(child);
    }
  }
  flush();
  return nodes;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  function Button(
    {
      variant = "secondary",
      size = "md",
      type = "button",
      className = "",
      loading = false,
      children,
      onClick,
      ...props
    },
    ref,
  ) {
    const busy =
      loading || props["aria-busy"] === true || props["aria-busy"] === "true";
    return (
      <button
        {...props}
        ref={ref}
        type={type}
        aria-busy={busy || undefined}
        onClick={loading ? (event) => event.preventDefault() : onClick}
        className={`th-button${variants[variant]}${sizes[size]} ${className}`.trim()}
      >
        <span className="th-button__content">{labelled(children)}</span>
        {busy && (
          <span className="th-button__spinner">
            <LoaderCircleIcon className="th-spinner" aria-hidden="true" />
          </span>
        )}
      </button>
    );
  },
);
