import { Notes, Sources } from "./annotations.js";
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
  readConversation,
  useFeed,
  type Message,
  type Command,
  type Scope,
  type Snapshot,
  type Local,
  type Selection,
} from "./session.js";

const readPositions = new Map<string, number>();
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
  const local = useFeed(
    () => live<Local>(scope, "local", selected),
    "local",
    selected.localId,
    scope.projectId,
  );
  const host = local.value;
  const roomId = host?.roomId ?? selected.roomId;
  const team = useFeed(
    (previous?: Snapshot) => readConversation(scope, roomId!, previous),
    "team",
    roomId,
    scope.projectId,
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
  const [behind, markBehind] = useState(false);
  const [limit, page] = useState(80);
  const [citation, selectCitation] = useState<number>();
  const seenKey = JSON.stringify([
    scope.serviceOrigin,
    scope.accountId,
    scope.projectId,
    roomId,
  ]);
  const [lastRead, keep] = useState<{
    key: string;
    cursor: number;
    initial: number;
  }>();
  const cursor = team.value?.cursor;
  useEffect(() => {
    if (cursor === undefined || !roomId || behind) return;
    const previous = readPositions.get(seenKey);
    keep((old) =>
      old?.key === seenKey
        ? old
        : { key: seenKey, cursor: previous ?? cursor, initial: cursor },
    );
    if (readPositions.size >= 200)
      readPositions.delete(readPositions.keys().next().value!);
    readPositions.set(seenKey, cursor);
  }, [cursor, roomId, seenKey, behind]);
  function jumpToLive() {
    const scroll = bottom.current;
    if (scroll) scroll.scrollTop = scroll.scrollHeight;
    follow.current = true;
    markBehind(false);
  }
  const target = useRef<number | undefined>(undefined);
  function showSource(file: string) {
    target.current =
      citation ?? messages.findIndex((m) => m.files?.includes(file));
    page((n) => Math.max(n, messages.length - target.current!));
    closePanel();
  }
  function focusSource(event: Event) {
    if (target.current === undefined) return;
    const turn = bottom.current?.querySelector<HTMLElement>(
      `[data-position="${target.current}"]`,
    );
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
  const files = [
    ...new Set(
      (citation === undefined ? messages : [messages[citation]]).flatMap(
        (m) => m?.files ?? [],
      ),
    ),
  ];
  const unread =
    lastRead?.key === seenKey ? lastRead.initial - lastRead.cursor : 0;
  const direct = Boolean(
    host && host.control !== "watch" && (!roomId || !host.shareable),
  );
  const canSend = direct
    ? host?.state === "idle" || Boolean(host?.turnId)
    : sharing && room?.canPrompt;
  function addToDraft(value: string) {
    write((old) => (old ? old + "\n" + value : value));
    setIntent(undefined);
    requestAnimationFrame(() =>
      bottom.current?.parentElement?.querySelector("textarea")?.focus(),
    );
  }
  const closePanel = () => {
    if (panel === "move" && roomId && host?.localId)
      void live(scope, "cancel-move", { localId: host.localId, roomId }).catch(
        () => {},
      );
    show(undefined);
    selectCitation(undefined);
    freeze(undefined);
    setError("");
  };
  function inspect(next: Panel) {
    if (next === "move" && roomId && host?.localId)
      void live(scope, "prepare-move", { localId: host.localId, roomId }).catch(
        (e) => setError(String(e)),
      );
    freeze(host);
    show(next);
    enable(next === "access" && Boolean(room?.collaborate));
    exclude(next === "access" ? (room?.blocked ?? []) : []);
    setError("");
  }
  useEffect(() => {
    const scroll = bottom.current;
    if (scroll && follow.current) scroll.scrollTop = scroll.scrollHeight;
  }, [
    messages.length,
    partial,
    queue.length,
    host?.approval?.id,
    team.value?.notes?.length,
  ]);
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
        {failure && (
          <Button
            onClick={() => {
              local.refresh();
              team.refresh();
            }}
          >
            Try again
          </Button>
        )}
        <Button onClick={back}>Back to sessions</Button>
      </div>
    );
  const steering = current.control === "redirect" ? "Redirect" : "Steer";
  const archived = room?.state === "ended";
  const controlled = host && host.control !== "watch";
  const permissions = Boolean(
    room &&
    (room.members?.some((m) => m.canHide) ||
      (room.control !== "watch" && host?.shareable)),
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
      {room && (
        <div className="live-notice live-context">
          <span>
            {room.activity || (room.canPrompt ? "Can prompt" : "Watching")} ·{" "}
            {room.ownerName}’s{" "}
            {room.accountMode?.toLowerCase() || "local account"}
            {room.permissionMode && ` · ${room.permissionMode}`}
          </span>
          {team.value?.participants?.length ? (
            <details>
              <summary>{team.value.participants.length} with access</summary>
              {team.value.participants.map((p) => p.name).join(", ")}
            </details>
          ) : null}
        </div>
      )}
      {!room && host?.activity && (
        <div className="live-notice">{host.activity}</div>
      )}
      {(failure || host?.warning || host?.error || (!panel && error)) && (
        <p className="live-notice" role="alert">
          {error || failure || host?.warning || host?.error}
        </p>
      )}
      {unread > 0 && lastRead && (
        <details className="live-notice live-catchup">
          <summary>{unread} new since your last visit</summary>
          <Recap snapshot={team.value} from={lastRead.cursor} />
          <Button
            size="sm"
            onClick={(e) => {
              e.currentTarget.closest("details")?.removeAttribute("open");
              page(messages.length);
              requestAnimationFrame(() =>
                bottom.current
                  ?.querySelector(`[data-position="${lastRead.cursor}"]`)
                  ?.scrollIntoView({ block: "center" }),
              );
            }}
          >
            Go to first new message
          </Button>
        </details>
      )}
      <div
        className="live-transcript"
        ref={bottom}
        onScroll={({ currentTarget: t }) => {
          follow.current = t.scrollHeight - t.clientHeight - t.scrollTop < 48;
          markBehind(!follow.current);
        }}
      >
        {messages.length > limit && (
          <Button
            size="sm"
            onClick={() => {
              const scroll = bottom.current;
              const offset = scroll && scroll.scrollHeight - scroll.scrollTop;
              page((n) => n + 80);
              requestAnimationFrame(() => {
                if (scroll && offset)
                  scroll.scrollTop = scroll.scrollHeight - offset;
              });
            }}
          >
            Show earlier messages
          </Button>
        )}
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
        {turns(messages)
          .slice(-limit)
          .map(({ message: m, position }) => {
            const byTeammate =
              room && m.authorId && m.authorId !== room.ownerId;
            return (
              <div key={position} className="live-turn">
                <Bubble
                  message={m}
                  position={position}
                  name={
                    m.role === "assistant"
                      ? sourceName(current.source)
                      : byTeammate
                        ? `${m.authorName ?? "Member"} via ${room.ownerName}’s account`
                        : (m.authorName ?? room?.ownerName ?? "You")
                  }
                />
                <div className="live-turn-tools">
                  {m.files?.length ? (
                    <Button
                      size="sm"
                      variant="tertiary"
                      onClick={() => {
                        selectCitation(position);
                        inspect("files");
                      }}
                    >
                      {m.files.length === 1
                        ? "1 file"
                        : `${m.files.length} files`}
                    </Button>
                  ) : null}
                  {team.value && (
                    <Notes
                      scope={scope}
                      snapshot={team.value}
                      position={position}
                      addToDraft={canSend && !editing ? addToDraft : undefined}
                      refresh={team.refresh}
                    />
                  )}
                </div>
              </div>
            );
          })}
        {partial && (
          <Bubble
            name={sourceName(current.source)}
            message={{ role: "assistant", text: partial }}
          />
        )}
      </div>
      {behind && (
        <div className="live-notice">
          <Button size="sm" onClick={jumpToLive}>
            Jump to live
          </Button>
        </div>
      )}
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
                    {c.authorId !== room.ownerId &&
                      ` · via ${room.ownerName}’s account`}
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
                {(mine || room.ownerId === scope.accountId) &&
                  sharing &&
                  room.canPrompt &&
                  !queue.some((item) =>
                    ["steering", "claimed", "unknown"].includes(item.status),
                  ) &&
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
                {mine &&
                  (c.status === "expired" || c.status === "failed") &&
                  canSend && (
                    <Button
                      size="sm"
                      disabled={busy || Boolean(text)}
                      onClick={() => {
                        edit(undefined);
                        write(c.text);
                        setIntent(undefined);
                      }}
                    >
                      Use as draft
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
                  : room?.state === "idle"
                    ? "Message the shared agent"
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
                  : room?.state === "idle"
                    ? "Send"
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
                  <div className="live-form" key={file}>
                    <button
                      type="button"
                      className="live-source"
                      onClick={() => showSource(file)}
                    >
                      <code>{file}</code>
                    </button>
                    {team.value && (
                      <Sources
                        scope={scope}
                        snapshot={team.value}
                        path={file}
                        host={host}
                        refresh={team.refresh}
                        position={
                          citation ??
                          messages.findIndex((m) => m.files?.includes(file))
                        }
                        ask={
                          canSend && !editing
                            ? (question) => {
                                write((old) =>
                                  old ? old + "\n" + question : question,
                                );
                                setIntent(undefined);
                                closePanel();
                                requestAnimationFrame(() =>
                                  bottom.current?.parentElement
                                    ?.querySelector("textarea")
                                    ?.focus(),
                                );
                              }
                            : undefined
                        }
                      />
                    )}
                  </div>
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
                  disabled={
                    busy ||
                    (panel === "move" && host?.review !== preview.review)
                  }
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
                    Watch only. Move control here to let writers send messages
                    through your signed-in local agent.
                  </p>
                )}
              </>
            )}
            {panel === "move" && (
              <>
                <p>
                  {preview.roomId &&
                    "We’ll keep Live open for two minutes while you move control. "}
                  Finish the current turn and close the original session. This
                  Mac will reopen it in its original folder. Leave the original
                  app disconnected while you work here.
                  {preview.folder && <code>{preview.folder}</code>}
                  {preview.permissionMode && (
                    <strong>{preview.permissionMode}</strong>
                  )}
                </p>
                <p>
                  Unsaved provider state may be lost. Files in your checkout
                  stay in place.
                </p>
                {preview.messages.length > 0 && (
                  <div className="live-review">
                    <strong>Last recorded message</strong>
                    <p>{preview.messages[preview.messages.length - 1].text}</p>
                  </div>
                )}
                {host && host.review !== preview.review && (
                  <Button onClick={() => freeze(host)}>
                    Review latest message
                  </Button>
                )}
              </>
            )}
            {panel === "end" && (
              <>
                <Recap snapshot={team.value} from={0} />
                <p>
                  Stop broadcasting and cancel pending messages. Your local
                  session stays open. The team will find the saved copy in
                  Sessions and here for four hours.
                </p>
                {controlled && (
                  <p>
                    To resume in the original app, close the local session here
                    after ending Live.
                  </p>
                )}
              </>
            )}
            {panel === "close" && (
              <p>
                {controlled
                  ? "This stops the local agent, including any work in progress."
                  : "The original session will keep running."}
              </p>
            )}
            {panel === "access" && room?.members?.some((m) => m.canHide) && (
              <>
                <strong>Live and saved conversation</strong>
                <p>
                  Changes apply immediately and also affect the copy in
                  Sessions. Restoring access follows the project’s permissions.
                </p>
                {room.members
                  .filter((m) => m.canHide)
                  .map((m) => (
                    <div className="live-toolbar" key={m.userId}>
                      <strong>{m.name}</strong>
                      <Button
                        disabled={busy}
                        size="sm"
                        onClick={() =>
                          void run("hide", {
                            userId: m.userId,
                            hidden: !m.hidden,
                          })
                        }
                      >
                        {m.hidden ? "Restore project access" : "Remove access"}
                      </Button>
                    </div>
                  ))}
              </>
            )}
            {((panel === "access" && preview.shareable) ||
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
                  Writers use your local account and its usage limits, even when
                  you’re away. Queued messages run when ready. You have eight
                  seconds to cancel a direction change. Files and tools follow
                  your current permissions.
                </p>
                <p>
                  <strong>
                    {preview.accountMode || "Local account"} ·{" "}
                    {preview.permissionMode || "Local settings"}
                  </strong>
                  {preview.folder && <code>{preview.folder}</code>}
                  {/bypass|full access|unrestricted|danger/i.test(
                    preview.permissionMode ?? "",
                  ) && (
                    <span className="live-bypass">
                      Tools may run without asking you first.
                    </span>
                  )}
                </p>
                {collaborate && (
                  <>
                    <strong>Watch-only exceptions</strong>
                    <p>
                      Exclude individual people from prompting. Project
                      permissions still apply.
                    </p>
                    {(room?.members ?? members)
                      .filter(
                        (m) =>
                          m.userId !== scope.accountId &&
                          !("hidden" in m && m.hidden),
                      )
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

function Recap({ snapshot, from }: { snapshot?: Snapshot; from: number }) {
  if (!snapshot) return null;
  const rows = snapshot.messages.slice(from);
  const prompts = rows.filter((m) => m.role === "user");
  const last = prompts[prompts.length - 1];
  const files = [...new Set(rows.flatMap((m) => m.files ?? []))];
  const remaining = snapshot.commands.filter((c) =>
    ["unknown", "claimed", "queued", "steering"].includes(c.status),
  ).length;
  return (
    <div className="live-form">
      {last && (
        <p>
          <strong>
            Latest request · {last.authorName ?? snapshot.room.ownerName}
          </strong>
          <br />
          {last.text.slice(0, 320)}
          {last.text.length > 320 ? "…" : ""}
        </p>
      )}
      {files.length > 0 && (
        <p>
          <strong>Referenced files</strong>
          <br />
          {files.slice(0, 6).join(", ")}
          {files.length > 6 ? ` and ${files.length - 6} more` : ""}
        </p>
      )}
      {remaining > 0 && <p>Pending or unconfirmed messages · {remaining}</p>}
      {snapshot.room.state === "approval" && (
        <p>A tool request needs the owner’s attention.</p>
      )}
    </div>
  );
}

function turns(messages: Message[]) {
  return messages.map((message, position) => ({ message, position }));
}

function Bubble({
  message,
  name,
  position,
}: {
  message: Message;
  name: string;
  position?: number;
}) {
  return (
    <article
      tabIndex={-1}
      data-position={position}
      className="live-message"
      data-role={message.role}
    >
      <strong>{name}</strong>
      <p>{message.text}</p>
    </article>
  );
}
