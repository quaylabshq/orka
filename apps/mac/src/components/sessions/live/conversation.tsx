import { createRequestId } from "../../../lib/request-id.js";
import React, { useEffect, useRef, useState } from "react";
import { ArrowLeftIcon, ArrowUpIcon, FilesIcon, UsersIcon } from "lucide-react";
import { Button } from "../../ui/button.js";
import { Icon } from "../../ui/icon.js";
import { Drawer, Modal } from "../../ui/modal.js";
import { Switch } from "../../ui/switch.js";
import { Textarea } from "../../ui/textarea.js";
import { sourceName } from "../../projects/source-label.js";
import {
  live,
  extend,
  usePoll,
  type Message,
  type Command,
  type Scope,
  type Snapshot,
  type Local,
  type Selection,
} from "./session.js";

type Panel =
  "move" | "share" | "access" | "files" | "end" | "close" | "approve";
type Run = (
  action: string,
  extra?: Record<string, unknown>,
) => Promise<boolean>;
const status = {
  idle: "Ready",
  working: "Working",
  approval: "Waiting for the owner",
  offline: "Offline",
  ended: "Ended",
};

type Member = { userId: string; name: string };
export function Conversation({
  members,
  automatic,
  scope,
  selected,
  sharing,
  refresh,
  back,
}: {
  members: Member[];
  automatic: boolean;
  scope: Scope;
  selected: Selection;
  sharing: boolean;
  refresh: () => void;
  back: () => void;
}) {
  const local = usePoll(
    () => live<Local>(scope, "local", selected),
    850,
    selected.localId,
  );
  const host = local.value;
  const roomId = host?.roomId ?? selected.roomId;
  const team = usePoll(
    async (previous?: Snapshot) =>
      extend(
        previous,
        await live<Snapshot>(scope, "read", {
          roomId,
          cursor: previous?.cursor ?? 0,
        }),
      ),
    950,
    roomId,
  );
  const room = team.value?.room;
  const current = host ?? room;
  const [panel, show] = useState<Panel>();
  const [preview, freeze] = useState<Local>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [collaborate, enable] = useState(false);
  const [blocked, exclude] = useState<string[]>([]);
  const [updating, changed] = useState<string>();
  const accessVersion = JSON.stringify([
    room?.collaborate,
    [...(room?.blocked ?? [])].sort(),
  ]);
  useEffect(() => {
    if (updating === accessVersion) changed(undefined);
  }, [updating, accessVersion]);
  const [text, write] = useState("");
  const [editing, edit] = useState<Command>();
  const [intent, setIntent] = useState<string>();
  const bottom = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const target = useRef<number | undefined>(undefined);
  function showSource(file: string) {
    target.current = messages.findIndex((m) => m.files?.includes(file));
    closePanel();
  }
  function focusSource(event: Event) {
    if (target.current === undefined) return;
    const turn = bottom.current?.querySelectorAll("article")[target.current];
    target.current = undefined;
    if (turn) {
      event.preventDefault();
      turn.focus({ preventScroll: true });
      turn.scrollIntoView({ block: "center" });
    }
  }
  const messages = team.value?.messages ?? host?.messages ?? [];
  const partial = host?.partial ?? team.value?.partial;
  const queue =
    team.value?.commands.filter(
      (c) => !["sent", "canceled"].includes(c.status),
    ) ?? [];
  const files = [...new Set(messages.flatMap((m) => m.files ?? []))];
  const direct = Boolean(
    host && host.control !== "watch" && (!roomId || !host.shareable),
  );
  const canSend = direct
    ? host?.state === "idle" || Boolean(host?.turnId)
    : room?.canPrompt;
  const closePanel = () => {
    show(undefined);
    freeze(undefined);
    setError("");
  };
  function inspect(next: Panel) {
    freeze(host);
    show(next);
    enable(next === "access" && Boolean(room?.collaborate));
    exclude(next === "access" ? (room?.blocked ?? []) : []);
    setError("");
  }
  useEffect(() => {
    const scroll = bottom.current;
    if (scroll && follow.current) scroll.scrollTop = scroll.scrollHeight;
  }, [messages.length, partial]);
  const run: Run = async (action, extra = {}) => {
    if (busy) return false;
    setBusy(true);
    setError("");
    try {
      await live(scope, action, { ...selected, roomId, ...extra });
      if (action === "configure")
        changed(JSON.stringify([collaborate, [...blocked].sort()]));
      closePanel();
      if (action === "close") {
        back();
        return true;
      }
      if (["share", "end", "move"].includes(action)) refresh();
      local.refresh();
      team.refresh();
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  async function submit() {
    if (!text.trim() || busy || !canSend) return;
    const id = intent ?? createRequestId();
    setIntent(id);
    const ok = editing
      ? await run("edit", { id: editing.id, revision: editing.revision, text })
      : direct
        ? await run("send", { text, turnId: host?.turnId })
        : await run("queue", { id, text });
    if (ok) {
      write("");
      edit(undefined);
      setIntent(undefined);
    }
  }
  const failure = local.error ?? team.error;
  if (!current)
    return (
      <div className="live-empty">
        <p role="status">{failure ?? "Opening conversation…"}</p>
        <Button onClick={back}>Back to sessions</Button>
      </div>
    );
  const steering = current.control === "redirect" ? "Redirect" : "Steer";
  const archived = room?.state === "ended";
  const controlled = host && host.control !== "watch";
  const permissions = Boolean(
    room && room.control !== "watch" && host?.shareable,
  );
  const canReview = Boolean(
    sharing && host?.messages.length && host.state !== "offline",
  );
  const ownerTools = host && (
    <>
      {controlled && host.turnId && (
        <Button size="sm" disabled={busy} onClick={() => void run("interrupt")}>
          Interrupt
        </Button>
      )}
      {!controlled && (
        <Button size="sm" disabled={busy} onClick={() => inspect("move")}>
          Move control
        </Button>
      )}
      {!roomId ? (
        <Button
          size="sm"
          variant="primary"
          disabled={!canReview || busy}
          title={
            !sharing
              ? "Team Live is unavailable"
              : !host.messages.length
                ? "Send a message first"
                : undefined
          }
          onClick={() => inspect("share")}
        >
          Share live
        </Button>
      ) : (
        <>
          {permissions && (
            <Button
              size="sm"
              disabled={busy || Boolean(updating)}
              onClick={() => inspect("access")}
            >
              <Icon icon={UsersIcon} size="sm" /> Access
            </Button>
          )}
          <Button size="sm" disabled={busy} onClick={() => inspect("end")}>
            End Live
          </Button>
        </>
      )}
      {!roomId && (
        <Button
          variant="tertiary"
          size="sm"
          disabled={busy}
          onClick={() => inspect("close")}
        >
          Close
        </Button>
      )}
    </>
  );
  return (
    <section className="live-chat" aria-label={current.title}>
      <header className="live-heading">
        <Button
          size="sm"
          variant="tertiary"
          className="live-back"
          onClick={back}
          aria-label="Back to sessions"
        >
          <Icon icon={ArrowLeftIcon} size="sm" />
        </Button>
        <div>
          <strong title={current.title}>{current.title}</strong>
          <span>
            {sourceName(current.source)} · {status[current.state]} ·{" "}
            {roomId
              ? archived
                ? "Saved in Sessions"
                : host
                  ? "Sharing"
                  : room?.ownerName
              : automatic
                ? "Automatic sharing"
                : "Local"}
          </span>
        </div>
        <Button size="sm" variant="tertiary" onClick={() => inspect("files")}>
          <Icon icon={FilesIcon} size="sm" /> Sources
          {files.length ? " " + files.length : ""}
        </Button>
        {ownerTools}
      </header>
      {(failure || host?.warning || host?.error || (!panel && error)) && (
        <p className="live-notice" role="alert">
          {error || failure || host?.warning || host?.error}
        </p>
      )}
      <div
        className="live-transcript"
        ref={bottom}
        onScroll={({ currentTarget: t }) => {
          follow.current = t.scrollHeight - t.clientHeight - t.scrollTop < 48;
        }}
      >
        {!messages.length && (
          <div className="live-empty">
            <h2>What should we work on?</h2>
            <p>
              {automatic
                ? "Project settings also share sessions automatically."
                : "Send a message to begin."}
            </p>
          </div>
        )}
        {turns(messages).map(({ message: m, position }) => (
          <Bubble
            key={position}
            message={m}
            name={
              m.role === "assistant"
                ? sourceName(current.source)
                : (m.authorName ?? room?.ownerName ?? "You")
            }
          />
        ))}
        {partial && (
          <Bubble
            name={sourceName(current.source)}
            message={{ role: "assistant", text: partial }}
          />
        )}
      </div>
      {host?.approval && (
        <div className="live-notice">
          A local tool needs your permission.{" "}
          <Button size="sm" onClick={() => inspect("approve")}>
            Review request
          </Button>
        </div>
      )}
      {room && queue.length > 0 && (
        <div className="live-queue" aria-label="Message queue">
          {queue.map((c) => {
            const mine = c.authorId === scope.accountId;
            const pending = c.status === "queued" || c.status === "steering";
            const change = (action: string, other = {}) =>
              void run(action, { id: c.id, revision: c.revision, ...other });
            return (
              <div key={c.id} className="live-item">
                <span>
                  <strong>
                    {c.authorName} · {c.status}
                  </strong>
                  <span title={c.text}>{c.text}</span>
                </span>
                {mine && pending && (
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                      edit(c);
                      write(c.text);
                      setIntent(undefined);
                    }}
                  >
                    Edit
                  </Button>
                )}
                {pending && (mine || room.ownerId === scope.accountId) && (
                  <Button
                    size="sm"
                    disabled={busy}
                    onClick={() => change("cancel")}
                  >
                    Cancel
                  </Button>
                )}
                {mine &&
                  room.canPrompt &&
                  room.state === "working" &&
                  room.turnId &&
                  c.status === "queued" && (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => change("steer", { turnId: room.turnId })}
                    >
                      {steering}
                    </Button>
                  )}
                {host && c.status === "unknown" && (
                  <>
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => change("resolve", { status: "sent" })}
                    >
                      Mark sent
                    </Button>
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => change("resolve", { status: "failed" })}
                    >
                      Mark failed
                    </Button>
                  </>
                )}
              </div>
            );
          })}
        </div>
      )}
      {canSend ? (
        <form
          className="live-composer"
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <Textarea
            rows={2}
            maxLength={16384}
            aria-label="Message"
            placeholder={
              editing
                ? "Edit queued message"
                : direct
                  ? "Message the local agent"
                  : "Queue a message for the team"
            }
            value={text}
            disabled={busy}
            onChange={(e) => {
              write(e.target.value);
              setIntent(undefined);
            }}
            onKeyDown={(e) => {
              if (
                e.key === "Enter" &&
                !e.shiftKey &&
                !e.nativeEvent.isComposing
              ) {
                e.preventDefault();
                void submit();
              }
            }}
          />
          <div>
            {editing && (
              <Button
                size="sm"
                variant="tertiary"
                onClick={() => {
                  edit(undefined);
                  write("");
                }}
              >
                Discard edit
              </Button>
            )}
            <Button
              variant="primary"
              size="sm"
              type="submit"
              disabled={busy || !text.trim()}
            >
              <Icon icon={ArrowUpIcon} size="sm" />
              {editing
                ? "Save edit"
                : direct
                  ? host?.turnId
                    ? steering
                    : "Send"
                  : "Queue"}
            </Button>
          </div>
        </form>
      ) : (
        <p className="live-notice">
          {archived
            ? "Live has ended. The conversation remains in shared Sessions."
            : room?.state === "offline"
              ? "Waiting for the host Mac to reconnect."
              : host?.control === "watch"
                ? "Watching the original session. Move control here to send messages."
                : room?.state === "approval"
                  ? "Waiting for local approval."
                  : "Watch only"}
        </p>
      )}
      {panel === "files" && (
        <Drawer
          title="Conversation sources"
          onClose={closePanel}
          onCloseAutoFocus={focusSource}
        >
          <div className="live-form">
            <h2>Sources</h2>
            <p>
              {sourceName(current.source)} · {current.title}
            </p>
            {files.length ? (
              <>
                <p>
                  Choose a file to jump to its reference in the conversation.
                </p>
                {files.map((file) => (
                  <button
                    type="button"
                    className="live-source"
                    key={file}
                    onClick={() => showSource(file)}
                  >
                    <code>{file}</code>
                  </button>
                ))}
              </>
            ) : (
              <p>No project files referenced yet.</p>
            )}
            <Button onClick={closePanel}>Done</Button>
          </div>
        </Drawer>
      )}
      {preview && panel && panel !== "files" && (
        <Modal
          size={panel === "share" || panel === "approve" ? "wide" : "default"}
          title={
            {
              share: "Share this session?",
              access: "Who can send messages?",
              move: "Move control to this Mac?",
              close: "Close local session?",
              end: "End Live?",
              approve: "Review tool request",
            }[panel]
          }
          onClose={closePanel}
          closeDisabled={busy}
          error={error}
          footer={
            <>
              <Button onClick={closePanel} disabled={busy}>
                Cancel
              </Button>
              {panel === "approve" && (
                <Button
                  disabled={busy}
                  onClick={() =>
                    void run("approve", {
                      id: preview.approval?.id,
                      allow: false,
                    })
                  }
                >
                  Deny
                </Button>
              )}
              {
                <Button
                  variant="primary"
                  disabled={busy}
                  onClick={() =>
                    void run(panel === "access" ? "configure" : panel, {
                      blocked,
                      review: preview.review,
                      collaborate,
                      ...(panel === "approve"
                        ? { id: preview.approval?.id, allow: true }
                        : {}),
                    })
                  }
                >
                  {
                    {
                      access: "Save access",
                      share: "Share live",
                      move: "Move control",
                      close: "Close session",
                      end: "End Live",
                      approve: "Allow once",
                    }[panel]
                  }
                </Button>
              }
            </>
          }
        >
          <div className="live-form">
            {panel === "approve" && <pre>{preview.approval?.description}</pre>}
            {panel === "share" && (
              <>
                <p>
                  The team will see the full redacted conversation and future
                  replies. Review it for private details. A copy stays in
                  Sessions until removed.
                </p>
                <div className="live-review">
                  {turns(preview.messages).map(({ message: m, position }) => (
                    <p key={position}>
                      <strong>
                        {m.role === "user" ? "You" : sourceName(current.source)}
                      </strong>{" "}
                      {m.text}
                      {m.files?.map((file) => (
                        <code key={file}>{file}</code>
                      ))}
                    </p>
                  ))}
                </div>
                {!preview.shareable && (
                  <p>
                    Watch only. Collaborative input needs a controlled local
                    agent with eligible API access.
                  </p>
                )}
              </>
            )}
            {panel === "move" && (
              <p>
                Close the original session first. This Mac will reopen it in its
                original folder. Leave the original app disconnected while you
                work here.
              </p>
            )}
            {panel === "end" && (
              <p>
                Stop broadcasting and cancel pending messages. Your local
                session stays open. The team will find the saved copy in
                Sessions and here for four hours.
              </p>
            )}
            {panel === "close" && (
              <p>
                {controlled
                  ? "This stops the local agent, including any work in progress."
                  : "The original session will keep running."}
              </p>
            )}
            {(panel === "access" ||
              (panel === "share" && preview.shareable)) && (
              <>
                <label>
                  Allow project writers to prompt{" "}
                  <Switch
                    checked={collaborate}
                    disabled={busy}
                    onChange={(e) => enable(e.target.checked)}
                  />
                </label>
                <p>
                  Writers can use your local agent while you’re away. You have
                  eight seconds to cancel a direction change. File operations
                  require your approval.
                </p>
                {collaborate && (
                  <>
                    <strong>Watch-only exceptions</strong>
                    <p>
                      Exclude individual people from prompting. Project
                      permissions still apply.
                    </p>
                    {(room?.members ?? members)
                      .filter((m) => m.userId !== scope.accountId)
                      .map((m) => (
                        <label key={m.userId}>
                          {m.name}
                          <Switch
                            disabled={busy}
                            checked={blocked.includes(m.userId)}
                            onChange={(e) =>
                              exclude(
                                e.target.checked
                                  ? [...blocked, m.userId]
                                  : blocked.filter((id) => id !== m.userId),
                              )
                            }
                          />
                        </label>
                      ))}
                    {!room && !members.length && (
                      <p>
                        To review individual access first, share in watch mode
                        and choose Access.
                      </p>
                    )}
                  </>
                )}
              </>
            )}
          </div>
        </Modal>
      )}
    </section>
  );
}

function turns(messages: Message[]) {
  return messages.map((message, position) => ({ message, position }));
}

function Bubble({ message, name }: { message: Message; name: string }) {
  return (
    <article tabIndex={-1} className="live-message" data-role={message.role}>
      <strong>{name}</strong>
      <p>{message.text}</p>
    </article>
  );
}
