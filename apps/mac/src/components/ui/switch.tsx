import React, {
  forwardRef,
  useImperativeHandle,
  useLayoutEffect,
  useRef,
} from "react";
import { motion, useReducedMotion, useSpring } from "motion/react";
import { spring } from "../../lib/springs.js";

export type SwitchProps = Omit<
  React.InputHTMLAttributes<HTMLInputElement>,
  "type" | "role" | "size"
>;

export const Switch = forwardRef<HTMLInputElement, SwitchProps>(function Switch(
  { className = "", ...props },
  ref,
) {
  const input = useRef<HTMLInputElement>(null);
  useImperativeHandle(ref, () => input.current!, []);
  const reducedMotion = useReducedMotion();
  const keyboard = useRef(false);
  const hovered = useRef(false);
  const pressed = useRef(false);
  const gesture = useRef<{
    pointerId: number;
    startX: number;
    startPosition: number;
    position: number;
    dragged: boolean;
  } | null>(null);
  const suppressClick = useRef(false);
  const clearClickFrame = useRef(0);
  const resetFrame = useRef(0);
  const thumb = useRef<HTMLSpanElement>(null);
  const x = useSpring(0, spring.moderate);
  const y = useSpring(0, spring.moderate);
  const scaleX = useSpring(1, spring.moderate);
  const scaleY = useSpring(1, spring.moderate);

  function geometry() {
    const track = input.current?.parentElement;
    const knob = thumb.current;
    if (!track || !knob) return { travel: 0, size: 1 };
    return {
      travel: track.clientWidth - knob.offsetWidth - 2 * knob.offsetLeft,
      size: knob.offsetWidth || 1,
    };
  }

  function updateThumb(direct = false) {
    const element = input.current;
    if (!element) return;
    const { travel, size } = geometry();
    const still =
      reducedMotion || keyboard.current || element.matches(":disabled");
    const extra = still ? 0 : pressed.current ? 4 : hovered.current ? 2 : 0;
    const shrink = !still && pressed.current ? 4 : 0;
    const checked = props.checked ?? element.checked;
    const position = gesture.current?.dragged
      ? gesture.current.position
      : checked
        ? travel
        : 0;
    const values = [
      [x, Math.min(position, travel - extra)],
      [y, shrink / 2],
      [scaleX, (size + extra) / size],
      [scaleY, (size - shrink) / size],
    ] as const;
    for (const [value, target] of values) {
      if (still || direct) value.jump(target);
      else value.set(target);
    }
  }

  const placed = useRef(false);
  useLayoutEffect(() => {
    updateThumb(!placed.current);
    placed.current = true;
  });
  useLayoutEffect(() => {
    const form = input.current?.form;
    const reset = () => {
      cancelAnimationFrame(resetFrame.current);
      resetFrame.current = requestAnimationFrame(() => updateThumb(true));
    };
    form?.addEventListener("reset", reset);
    return () => {
      form?.removeEventListener("reset", reset);
    };
  });
  useLayoutEffect(
    () => () => {
      cancelAnimationFrame(clearClickFrame.current);
      cancelAnimationFrame(resetFrame.current);
    },
    [],
  );

  function suppressDragClick() {
    suppressClick.current = true;
    cancelAnimationFrame(clearClickFrame.current);
    clearClickFrame.current = requestAnimationFrame(() => {
      suppressClick.current = false;
    });
  }
  function cancelGesture() {
    const active = gesture.current;
    if (!active) return;
    suppressDragClick();
    gesture.current = null;
    pressed.current = false;
    if (input.current?.hasPointerCapture(active.pointerId)) {
      input.current.releasePointerCapture(active.pointerId);
    }
    updateThumb();
  }

  return (
    <span className="th-switch">
      <input
        {...props}
        ref={input}
        type="checkbox"
        role="switch"
        className={`th-switch__input ${className}`.trim()}
        onChange={(event) => {
          props.onChange?.(event);
          updateThumb();
        }}
        onClick={(event) => {
          props.onClick?.(event);
          if (event.detail > 0) keyboard.current = false;
        }}
        onKeyDown={(event) => {
          props.onKeyDown?.(event);
          suppressClick.current = false;
          keyboard.current = true;
          hovered.current = false;
          updateThumb(true);
        }}
        onPointerEnter={(event) => {
          props.onPointerEnter?.(event);
          hovered.current = event.pointerType === "mouse";
          keyboard.current = false;
          updateThumb();
        }}
        onPointerLeave={(event) => {
          props.onPointerLeave?.(event);
          hovered.current = false;
          updateThumb();
        }}
        onPointerDown={(event) => {
          props.onPointerDown?.(event);
          if (
            event.defaultPrevented ||
            event.button !== 0 ||
            event.currentTarget.matches(":disabled")
          )
            return;
          suppressClick.current = false;
          keyboard.current = false;
          pressed.current = true;
          const position = event.currentTarget.checked ? geometry().travel : 0;
          gesture.current = {
            pointerId: event.pointerId,
            startX: event.clientX,
            startPosition: position,
            position,
            dragged: false,
          };
          event.currentTarget.setPointerCapture(event.pointerId);
          updateThumb();
        }}
        onPointerMove={(event) => {
          props.onPointerMove?.(event);
          const active = gesture.current;
          if (!active || active.pointerId !== event.pointerId) return;
          const delta = event.clientX - active.startX;
          active.dragged ||= Math.abs(delta) > 2;
          if (!active.dragged) return;
          active.position = Math.max(
            0,
            Math.min(geometry().travel, active.startPosition + delta),
          );
          updateThumb(true);
        }}
        onPointerUp={(event) => {
          props.onPointerUp?.(event);
          const active = gesture.current;
          if (!active || active.pointerId !== event.pointerId) return;
          gesture.current = null;
          pressed.current = false;
          if (active.dragged) {
            if (
              !event.defaultPrevented &&
              active.position > geometry().travel / 2 !==
                event.currentTarget.checked
            )
              event.currentTarget.click();
            suppressDragClick();
          }
          updateThumb();
        }}
        onPointerCancel={(event) => {
          props.onPointerCancel?.(event);
          cancelGesture();
        }}
        onLostPointerCapture={(event) => {
          props.onLostPointerCapture?.(event);
          if (gesture.current) cancelGesture();
        }}
        onClickCapture={(event) => {
          if (suppressClick.current) {
            event.preventDefault();
            event.stopPropagation();
            suppressClick.current = false;
            return;
          }
          props.onClickCapture?.(event);
        }}
      />
      <motion.span
        ref={thumb}
        className="th-switch__thumb"
        aria-hidden="true"
        style={{
          x,
          y,
          scaleX,
          scaleY,
          originX: 0,
          originY: 0,
          transition: "none",
        }}
      />
    </span>
  );
});
