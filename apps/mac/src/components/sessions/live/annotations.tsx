import React, { useState } from "react";
import { createRequestId } from "../../../lib/request-id.js";
import { Button } from "../../ui/button.js";
import { Textarea } from "../../ui/textarea.js";
import { TextField } from "../../ui/text-field.js";
import {
  live,
  type Evidence,
  type Local,
  type Scope,
  type Snapshot,
} from "./session.js";

type Preview = Evidence & { review: string; id: string };
type Common = { scope: Scope; snapshot: Snapshot; refresh: () => void };

export function Notes({
  scope,
  snapshot,
  refresh,
  position,
  addToDraft,
}: Common & { position: number; addToDraft?: (text: string) => void }) {
  const [draft, edit] = useState<{ text: string; id: string }>();
  const [busy, save] = useState(false);
  const [error, warn] = useState("");
  const notes =
    snapshot.notes?.filter((note) => note.position === position) ?? [];
  if (!notes.length && !snapshot.canNote) return null;
  async function pin() {
    if (!draft || busy || !draft.text.trim()) return;
    save(true);
    try {
      await live(scope, "note", {
        roomId: snapshot.room.roomId,
        position,
        ...draft,
      });
      edit(undefined);
      warn("");
      refresh();
    } catch (e) {
      warn(String(e));
    } finally {
      save(false);
    }
  }
  return (
    <div className="live-notes">
      {notes.map((note) => (
        <div key={note.id}>
          <strong>{note.authorName} · Note</strong> {note.text}
          {addToDraft && (
            <Button
              size="sm"
              variant="tertiary"
              onClick={() => addToDraft(note.text)}
            >
              Add to draft
            </Button>
          )}
        </div>
      ))}
      {snapshot.canNote &&
        (draft ? (
          <div className="live-form">
            <Textarea
              aria-label="Team note"
              placeholder="Team only. The agent won’t see this note."
              value={draft.text}
              maxLength={4096}
              disabled={busy}
              onChange={(e) =>
                edit({ id: createRequestId(), text: e.target.value })
              }
            />
            {error && <span role="alert">{error}</span>}
            <div className="live-toolbar">
              <Button
                size="sm"
                variant="primary"
                onClick={() => void pin()}
                disabled={busy || !draft.text.trim()}
              >
                Pin note
              </Button>
              <Button
                size="sm"
                onClick={() => {
                  edit(undefined);
                  warn("");
                }}
                disabled={busy}
              >
                Discard
              </Button>
            </div>
          </div>
        ) : (
          <Button
            size="sm"
            variant="tertiary"
            onClick={() => edit({ text: "", id: createRequestId() })}
          >
            Add note
          </Button>
        ))}
    </div>
  );
}

function Selection({
  value,
  ask,
}: {
  value: Evidence;
  ask?: (text: string) => void;
}) {
  const lines =
    value.kind === "excerpt"
      ? `Lines ${value.line}–${value.line + value.text.split("\n").length - 1}`
      : "Changes";
  const caption = `${value.path} · ${lines} · ${value.revision.slice(0, 12)}`;
  return (
    <div className="live-form">
      <div className="live-code-caption">
        <span>{lines}</span>
        <code title={value.revision}>{value.revision.slice(0, 8)}</code>
      </div>
      <pre className="live-code" aria-label={caption}>
        {value.text.split("\n").map((line, offset) => {
          const number = value.line + offset;
          const change =
            value.kind !== "diff"
              ? undefined
              : line.startsWith("+")
                ? "added"
                : line.startsWith("-")
                  ? "removed"
                  : undefined;
          return (
            <span key={number} data-change={change}>
              <i aria-hidden="true">{value.kind === "excerpt" ? number : ""}</i>
              <code>{line || " "}</code>
            </span>
          );
        })}
      </pre>
      {ask && (
        <Button
          size="sm"
          onClick={() =>
            ask(`About ${caption}\n${value.text.slice(0, 800)}\n\n`)
          }
        >
          Ask about this
        </Button>
      )}
    </div>
  );
}

export function Sources({
  scope,
  snapshot,
  host,
  refresh,
  path,
  position,
  ask,
}: Common & {
  path: string;
  host?: Local;
  position: number;
  ask?: (text: string) => void;
}) {
  const [line, select] = useState("1");
  const [preview, show] = useState<Preview>();
  const [busy, wait] = useState(false);
  const [error, warn] = useState("");
  const evidence =
    snapshot.evidence?.filter(
      (item) => item.path === path && item.position === position,
    ) ?? [];
  const data = {
    roomId: snapshot.room.roomId,
    localId: host?.localId,
    path,
    position,
  };
  async function review(kind: Evidence["kind"]) {
    wait(true);
    warn("");
    show(undefined);
    try {
      const result = await live<Preview>(scope, "preview-evidence", {
        ...data,
        kind,
        line: kind === "diff" ? 1 : Number(line),
      });
      show({ ...result, id: createRequestId() });
    } catch (e) {
      warn(String(e));
    } finally {
      wait(false);
    }
  }
  async function share(value: Preview) {
    wait(true);
    warn("");
    try {
      const { kind, line, id, review } = value;
      await live(scope, "evidence", { ...data, kind, line, id, review });
      show(undefined);
      refresh();
    } catch (e) {
      warn(String(e));
    } finally {
      wait(false);
    }
  }
  return (
    <div className="live-form">
      {evidence.map((item) => (
        <Selection key={item.id} value={item} ask={ask} />
      ))}
      {!evidence.length && !host?.roomId && (
        <p>Source unavailable. The owner hasn’t shared code here.</p>
      )}
      {host?.roomId === data.roomId && snapshot.room.state !== "ended" && (
        <>
          <div className="live-toolbar">
            <TextField
              aria-label="First line"
              type="number"
              min={1}
              value={line}
              disabled={busy}
              onChange={(e) => {
                select(e.target.value);
                show(undefined);
              }}
            />
            <Button
              size="sm"
              disabled={busy || Number(line) < 1}
              onClick={() => void review("excerpt")}
            >
              Preview lines
            </Button>
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void review("diff")}
            >
              Preview diff
            </Button>
          </div>
          {preview && (
            <>
              <p>Review these lines before sharing them with the team.</p>
              <Selection value={preview} />
              <Button
                disabled={busy}
                variant="primary"
                onClick={() => void share(preview)}
              >
                Share {preview.kind}
              </Button>
            </>
          )}
          {error && <span role="alert">{error}</span>}
        </>
      )}
    </div>
  );
}
