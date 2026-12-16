import {
  CircleCheckBigIcon,
  CircleCheckIcon,
  TriangleAlertIcon,
} from "lucide-react";
import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

export const ONBOARDING_TOAST_MS = 5000;

export interface OnboardingToastInput {
  kind: string;
  message: string;
  action?: { label: string; onClick: () => void };
  sticky?: boolean;
  tone?: "error" | "success" | "neutral";
  large?: boolean;
  selectableText?: { label: string; value: string };
}

interface ToastApi {
  show: (input: OnboardingToastInput) => void;
  clear: (kind?: string) => void;
  setTextFocused: (focused: boolean) => void;
}

const ApiContext = createContext<ToastApi>({
  show() {},
  clear() {},
  setTextFocused() {},
});
const CurrentContext = createContext<OnboardingToastInput | null>(null);

export function OnboardingToastProvider({
  onShow,
  children,
}: {
  onShow?: (kind: string) => void;
  children: React.ReactNode;
}) {
  const [current, setCurrent] = useState<OnboardingToastInput | null>(null);
  const [textFocused, setTextFocused] = useState(false);
  const reported = useRef(onShow);
  useEffect(() => {
    reported.current = onShow;
  }, [onShow]);
  const show = useCallback((input: OnboardingToastInput) => {
    setTextFocused(false);
    setCurrent(input);
    reported.current?.(input.kind);
  }, []);
  const clear = useCallback((kind?: string) => {
    setCurrent((value) => (!kind || value?.kind === kind ? null : value));
  }, []);
  useEffect(() => {
    if (!current || current.sticky || textFocused) return;
    const timer = window.setTimeout(
      () => setCurrent((value) => (value === current ? null : value)),
      ONBOARDING_TOAST_MS,
    );
    return () => window.clearTimeout(timer);
  }, [current, textFocused]);
  const api = useMemo(() => ({ show, clear, setTextFocused }), [show, clear]);
  return (
    <ApiContext.Provider value={api}>
      <CurrentContext.Provider value={current}>
        {children}
      </CurrentContext.Provider>
    </ApiContext.Provider>
  );
}

export const useOnboardingToast = () => useContext(ApiContext);
export const useOnboardingToastKind = () => useContext(CurrentContext)?.kind;

export function OnboardingToastSlot({ floating }: { floating?: boolean }) {
  const current = useContext(CurrentContext);
  const { clear, setTextFocused } = useContext(ApiContext);
  return (
    <div
      className="ob-toast-region"
      role="alert"
      aria-live="assertive"
      aria-atomic="true"
      style={{ display: "contents" }}
    >
      {current && (
        <div
          className={`ob-toast ob-toast--${current.tone ?? "error"}${floating ? " ob-toast--floating" : ""}${current.action ? " ob-toast--actionable" : ""}${current.large ? " ob-toast--large" : ""}${current.selectableText ? " ob-toast--selectable" : ""}`}
          data-kind={current.kind}
        >
          {current.tone === "neutral" ? (
            <CircleCheckBigIcon
              className="ob-toast__icon"
              strokeWidth={1.75}
              aria-hidden="true"
            />
          ) : current.tone === "success" ? (
            <CircleCheckIcon className="ob-toast__icon" aria-hidden="true" />
          ) : (
            <TriangleAlertIcon className="ob-toast__icon" aria-hidden="true" />
          )}
          <span className="ob-toast__message" title={current.message}>
            {current.message}
            {current.selectableText && (
              <span className="ob-toast__selectable-text">
                <span aria-hidden="true">{current.selectableText.value}</span>
                <textarea
                  aria-label={current.selectableText.label}
                  value={current.selectableText.value}
                  rows={1}
                  spellCheck={false}
                  readOnly
                  onFocus={(event) => {
                    event.currentTarget.select();
                    setTextFocused(true);
                  }}
                  onBlur={() => setTextFocused(false)}
                />
              </span>
            )}
          </span>
          {current.action && (
            <button
              type="button"
              className="ob-toast__action"
              onClick={() => {
                const { onClick } = current.action!;
                clear();
                onClick();
              }}
            >
              {current.action.label}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
