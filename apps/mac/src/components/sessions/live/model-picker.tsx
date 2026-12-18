import { useState } from "react";
import { Check, ChevronRight } from "lucide-react";
import type { Options } from "./live-controls.js";

export const effortLabel = (value: string) =>
  value === "xhigh"
    ? "Extra high"
    : value.charAt(0).toUpperCase() + value.slice(1);

type Model = Options["models"][number];
type PickerProps = {
  models: Model[];
  current?: Model;
  effort?: string;
  disabled: boolean;
  choose: (setting: "model" | "effort", value: string) => Promise<void>;
};

export function ModelPicker({
  models,
  current,
  effort,
  disabled,
  choose,
}: PickerProps) {
  const [list, showList] = useState(false);
  const [preview, setPreview] = useState<string>();
  const efforts = current?.efforts ?? [];
  const choices =
    effort && efforts.includes(effort) ? efforts : ["", ...efforts];
  const selected = Math.max(0, choices.indexOf(preview ?? effort ?? ""));
  const label = effortLabel(choices[selected]) || "Default";
  function commit(value: string) {
    const choice = choices[Number(value)];
    if (choice && choice !== effort) void choose("effort", choice);
    setPreview(undefined);
  }

  if (list || !current || !efforts.length)
    return (
      <>
        <strong>Select model</strong>
        {models.map((model) => (
          <button
            type="button"
            key={model.id}
            title={model.id}
            disabled={disabled && model !== current}
            aria-pressed={model === current}
            onClick={() =>
              model === current
                ? showList(false)
                : void choose("model", model.id)
            }
          >
            <span>{model.name}</span>
            {model === current && <Check size={15} />}
          </button>
        ))}
        {!models.length && <small>Provider default</small>}
      </>
    );

  return (
    <div className="session-effort">
      <strong>{label}</strong>
      <button type="button" title="Select model" onClick={() => showList(true)}>
        <span>{current.name}</span>
        <ChevronRight size={14} />
      </button>
      {choices.length > 1 && (
        <div className="session-slider">
          {choices.map((level, i) => (
            <span
              key={level}
              data-active={i <= selected}
              data-current={i === selected}
            />
          ))}
          <input
            aria-label="Reasoning effort"
            aria-valuetext={label}
            type="range"
            disabled={disabled}
            min={0}
            max={choices.length - 1}
            value={selected}
            onChange={({ currentTarget }) =>
              setPreview(choices[Number(currentTarget.value)])
            }
            onPointerUp={({ currentTarget }) => commit(currentTarget.value)}
            onPointerCancel={() => setPreview(undefined)}
            onKeyUp={({ currentTarget }) => commit(currentTarget.value)}
          />
        </div>
      )}
    </div>
  );
}
