import { useEffect } from "react";

const textInputTypes = new Set([
  "text",
  "search",
  "email",
  "url",
  "password",
  "number",
  "tel",
]);

export function hasNativeTextMenu(target: EventTarget | null) {
  if (!(target instanceof Element)) return false;
  const input = target.closest("input");
  if (
    (input && textInputTypes.has(input.type)) ||
    target.closest(
      'textarea, [contenteditable]:not([contenteditable="false"]), a[href], [data-native-context-menu]',
    )
  )
    return true;
  const selection = window.getSelection();
  return Boolean(
    selection &&
    !selection.isCollapsed &&
    selection.anchorNode &&
    (target.contains(selection.anchorNode) ||
      selection.containsNode(target, true)),
  );
}

export function useWebViewMenuPolicy() {
  useEffect(() => {
    const menu = (event: MouseEvent) => {
      if (!event.defaultPrevented && !hasNativeTextMenu(event.target))
        event.preventDefault();
    };
    document.addEventListener("contextmenu", menu);
    return () => document.removeEventListener("contextmenu", menu);
  }, []);
}
