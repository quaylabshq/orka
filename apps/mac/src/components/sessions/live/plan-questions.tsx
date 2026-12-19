import { useState } from "react";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import { TextField } from "../../ui/text-field.js";
import type { PlanQuestion } from "./session.js";

type Draft = { selected: string[]; other: string };
const empty: Draft = { selected: [], other: "" };
const encoder = new TextEncoder();
type Reply = { answers: Record<string, string[]> } | { skip: true };

export function PlanQuestions({
  questions,
  busy,
  error,
  onClose,
  respond,
}: {
  questions: PlanQuestion[];
  busy: boolean;
  error: string;
  onClose: () => void;
  respond: (reply: Reply) => void;
}) {
  const [draft, setDraft] = useState<Record<string, Draft>>({});
  const answers = Object.fromEntries(
    questions.map(({ id }) => {
      const { selected, other } = draft[id] ?? empty;
      return [id, other.trim() ? [...new Set([...selected, other])] : selected];
    }),
  );
  const ready = questions.every(
    ({ id }) =>
      answers[id].length > 0 &&
      answers[id].every((value) => encoder.encode(value).length <= 4096),
  );
  return (
    <Modal
      title="Plan questions"
      className="live-dialog live-questions"
      fullWidthError
      onClose={() => {
        if (!busy) onClose();
      }}
      closeDisabled={busy}
      error={error}
      footer={
        <>
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={busy} onClick={() => respond({ skip: true })}>
            Skip questions
          </Button>
          <Button
            variant="primary"
            disabled={busy || !ready}
            onClick={() => respond({ answers })}
          >
            Send answers
          </Button>
        </>
      }
    >
      <div className="live-form">
        <p>
          Only the local agent receives your answers. It may repeat them in a
          reply.
        </p>
        {questions.map(
          ({
            id,
            header,
            question,
            options,
            multiSelect,
            allowOther,
            secret,
          }) => {
            const { selected, other } = draft[id] ?? empty;
            function update(selected: string[], other: string) {
              setDraft((previous) => ({
                ...previous,
                [id]: { selected, other },
              }));
            }
            return (
              <fieldset key={id} className="live-question" disabled={busy}>
                <legend>
                  {header && <span>{header}</span>}
                  {question}
                </legend>
                {multiSelect && !!options.length && (
                  <p>Choose all that apply.</p>
                )}
                {options.map(({ label, description }) => (
                  <label key={label}>
                    <input
                      type={multiSelect ? "checkbox" : "radio"}
                      name={id}
                      checked={selected.includes(label)}
                      onChange={(e) => {
                        if (!multiSelect) update([label], "");
                        else
                          update(
                            e.target.checked
                              ? [...selected, label]
                              : selected.filter((s) => s !== label),
                            other,
                          );
                      }}
                    />
                    <span>
                      {label}
                      {description && <small>{description}</small>}
                    </span>
                  </label>
                ))}
                {(allowOther || !options.length) && (
                  <TextField
                    aria-label={question}
                    placeholder={
                      options.length ? "Other answer" : "Your answer"
                    }
                    value={other}
                    disabled={busy}
                    type={secret ? "password" : "text"}
                    autoComplete="off"
                    spellCheck={false}
                    maxLength={4096}
                    error={
                      encoder.encode(other).length > 4096
                        ? "Shorten this answer."
                        : undefined
                    }
                    onChange={(e) =>
                      update(multiSelect ? selected : [], e.target.value)
                    }
                  />
                )}
              </fieldset>
            );
          },
        )}
      </div>
    </Modal>
  );
}
