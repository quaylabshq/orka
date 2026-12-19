import { type IconGlyph } from "./icons.js";
import React, { forwardRef } from "react";
import { Button, type ButtonProps } from "./button.js";

export interface IconButtonProps extends Omit<ButtonProps, "children"> {
  icon: IconGlyph;
  "aria-label": string;
}

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(
  function IconButton(
    { icon: Glyph, size = "md", className = "", ...props },
    ref,
  ) {
    return (
      <Button
        {...props}
        ref={ref}
        size={size}
        className={`th-button--icon ${className}`.trim()}
      >
        <Glyph aria-hidden="true" focusable="false" />
      </Button>
    );
  },
);
