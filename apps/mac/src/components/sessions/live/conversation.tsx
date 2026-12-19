import { PlanQuestions } from "./plan-questions.js";
import { Sender } from "./sender.js";
import { EditSession } from "./session-settings.js";
import { LiveMarkdown } from "./live-markdown.js";
import { SessionAccess } from "./live-sharing.js";
import { SessionSources, useFileReferences } from "./session-sources.js";
import { Notes } from "./annotations.js";
import { sourceAccessMessage } from "../../../lib/source-access.js";
import { createRequestId } from "../../../lib/request-id.js";
import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  ChevronRightIcon,
  MenuIcon,
  PencilIcon,
  UsersIcon,
  RadioIcon,
  XIcon,
  FileIcon,
  FolderIcon,
  GitForkIcon,
} from "lucide-react";
import { Button } from "../../ui/button.js";
import { Icon } from "../../ui/icon.js";
import { ActionPopover } from "../../library/resource-actions.js";
import { ItemMenuButton, type ItemMenuAction } from "../../ui/item-menu.js";
import { Modal } from "../../ui/modal.js";
import {
  Composer,
  QueueLine,
  PromptImages,
  ToolRows,
  type Options,
} from "./live-controls.js";
import { sourceName } from "../../projects/source-label.js";
import {
  live,
  readConversation,
  useFeed,
  usesOriginalControls,
  type Message,
  type Command,
  type Scope,
  type Snapshot,
  type Local,
  type Selection,
} from "./session.js";

const noMessages: Message[] = [];
const readPositions = new Map<string, number>();
type Panel =
  "fork" | "share" | "access" | "files" | "end" | "close" | "approve";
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
  initial,
  sharing,
  refresh,
  back,
}: {
  members: Member[];
  automatic: boolean;
  scope: Scope;
  selected: Selection;
  initial?: Local;
  sharing: boolean;
  refresh: () => void;
  back: () => void;
}) {
  const local = useFeed(
    async (previous?: Local) => {
      const known =
        previous?.catalog && previous.localId === selected.localId
          ? previous.catalogRevision
          : undefined;
      const next = await live<Local>(scope, "local", {
        ...selected,
        catalogRevision: known,
      });
      if (known && next.catalogRevision === known && !next.catalog)
        next.catalog = previous?.catalog;
      return next;
    },
    "local",
    selected.localId,
    scope.projectId,
    initial,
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
  const approval =
    host?.control !== "watch" && host?.state === "approval"
      ? host.approval
      : undefined;
  const currentRequest =
    approval && preview?.approval?.id === approval.id ? approval : undefined;
  useEffect(() => {
    if (panel === "approve" && !currentRequest) {
      show(undefined);
      freeze(undefined);
      setError("");
    }
  }, [panel, currentRequest]);
  const [changing, setAction] = useState<string>();
  const moving = changing === "move";
  const [reading, readFiles] = useState(false);
  const busy = !!changing || reading;
  const [updating, changed] = useState<string>();
  const accessVersion = JSON.stringify([
    room?.collaborate,
    [...(room?.blocked ?? [])].sort(),
  ]);
  useEffect(() => {
    if (updating === accessVersion) changed(undefined);
  }, [updating, accessVersion]);
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const moveButton = useRef<HTMLButtonElement>(null);
  const focusMove = useRef(false);
  const [settings, showSettings] = useState(false);
  const [images, setImages] = useState<string[]>([]);
  const savedImages = useRef<string[]>([]);
  const saved = useRef("");
  const [text, write] = useState("");
  const [editing, edit] = useState<Command>();
  const [intent, setIntent] = useState<{
    id: string;
    text: string;
    images: string[];
  }>();
  const bottom = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const viewportHeight = useRef(0);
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
  const target = useRef<number | undefined>(undefined);
  function showSource(position: number) {
    target.current = position;
    page((n) => Math.max(n, messages.length - position));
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
  const messages = team.value?.messages ?? host?.messages ?? noMessages;
  const timeline = host?.timeline ?? team.value?.timeline;
  const partial = host?.partial ?? team.value?.partial;
  const queue =
    (team.value?.commands ?? host?.commands)?.filter(
      (c) => !["sent", "canceled"].includes(c.status),
    ) ?? [];
  const files = useFileReferences(messages, team.value?.evidence);
  const unread =
    lastRead?.key === seenKey ? lastRead.initial - lastRead.cursor : 0;
  const peer = host?.connection === "peer";
  const external = usesOriginalControls(host);
  const nativeQueue = host?.connection === "queue";
  const canContinue = host?.source === "codex";
  const waiting = host?.control === "watch" && host.waitingForRelease;
  const direct = Boolean(
    host && host.control !== "watch" && (!roomId || !host.shareable),
  );
  const privateDelivery = nativeQueue && !roomId && host.pendingDelivery;
  const deliveryBlocked = privateDelivery && !editing;
  const canSend = direct
    ? host?.state === "idle" ||
      Boolean(host?.turnId) ||
      (external && host?.state === "working")
    : host?.control !== "watch" && sharing && room?.canPrompt;
  useLayoutEffect(() => {
    if (!focusMove.current || changing) return;
    const button = moveButton.current;
    const target = field.current ?? button;
    if (!target) return;
    if (
      document.activeElement === document.body ||
      document.activeElement === button
    ) {
      target.focus({ preventScroll: true });
      focusMove.current = !!waiting;
    } else focusMove.current = false;
  }, [changing, waiting, canSend, host?.control]);
  function addToDraft(value: string) {
    write((old) => (old ? old + "\n" + value : value));
    setIntent(undefined);
    requestAnimationFrame(() => field.current?.focus());
  }
  const closePanel = () => {
    show(undefined);
    selectCitation(undefined);
    freeze(undefined);
    setError("");
  };
  function inspect(next: Panel) {
    freeze(host);
    show(next);
    setError("");
  }
  const ready = Boolean(current);
  useLayoutEffect(() => {
    const scroll = bottom.current;
    if (!scroll || !ready) return;
    viewportHeight.current = scroll.clientHeight;
    const resize = new ResizeObserver(() => {
      viewportHeight.current = scroll.clientHeight;
      if (follow.current) scroll.scrollTop = scroll.scrollHeight;
    });
    resize.observe(scroll);
    return () => resize.disconnect();
  }, [ready]);
  useLayoutEffect(() => {
    const scroll = bottom.current;
    if (scroll && follow.current) scroll.scrollTop = scroll.scrollHeight;
  }, [
    messages.length,
    timeline,
    partial,
    queue.length,
    host?.approval?.id,
    team.value?.notes?.length,
  ]);
  const run: Run = async (action, extra = {}) => {
    if (busy) return false;
    setAction(action);
    setError("");
    try {
      const result = await live<Local>(scope, action, {
        ...selected,
        roomId,
        ...extra,
      });
      if (action === "move" || action === "fork") local.replace(result);
      closePanel();
      if (action === "close") {
        back();
        return true;
      }
      if (["share", "end", "move", "fork", "cancel-move"].includes(action))
        refresh();
      local.refresh();
      team.refresh();
      return true;
    } catch (e) {
      setError(sourceAccessMessage(String(e)));
      if (
        [
          "answer",
          "approve",
          "move",
          "cancel-move",
          "cancel-delivery",
        ].includes(action)
      )
        local.refresh();
      return false;
    } finally {
      setAction(undefined);
    }
  };
  async function saveSession(title: string, mode: string) {
    if (!host) throw new Error("Reopen the local session.");
    if (title !== host.title) {
      await live(scope, "rename", { ...selected, roomId, title });
      local.refresh();
      team.refresh();
      refresh();
    }
    if (mode) {
      await live(scope, "setting", {
        ...selected,
        setting: "permission",
        value: mode,
        confirmed: true,
      });
      local.refresh();
    }
  }
  function startEdit(c: Command) {
    saved.current = text;
    savedImages.current = images;
    setImages(c.images ?? []);
    edit(c);
    write(c.text);
    setIntent(undefined);
    requestAnimationFrame(() => field.current?.focus());
  }
  function discardEdit() {
    edit(undefined);
    write(saved.current);
    setImages(savedImages.current);
    setIntent(undefined);
  }
  async function submit(text: string, immediate = false) {
    if (!text.trim() || busy || !canSend || deliveryBlocked) return false;
    if (
      immediate &&
      (external ||
        current?.state !== "working" ||
        !current.turnId ||
        queue.some((c) =>
          ["steering", "claimed", "unknown"].includes(c.status),
        ))
    ) {
      setError("Wait for the current action to finish before steering.");
      return false;
    }
    const id =
      intent?.text === text && intent.images === images
        ? intent.id
        : createRequestId();
    setIntent({ id, text, images });
    const media = images.length || editing?.images?.length ? { images } : {};
    if (images.length && (peer || (!direct && !room?.supportsImages))) {
      setError("This session can only receive text here.");
      return false;
    }
    const ok = editing
      ? await run(direct ? "local-edit" : "edit", {
          id: editing.id,
          revision: editing.revision,
          text,
          ...media,
        })
      : direct
        ? !external && !immediate && (host?.turnId || queue.length) && !roomId
          ? await run("local-queue", { id, text, ...media })
          : await run("send", {
              text,
              ...media,
              turnId: external ? undefined : host?.turnId,
            })
        : await run("queue", {
            id,
            text,
            ...media,
            ...(immediate ? { turnId: current?.turnId } : {}),
          });
    if (ok) {
      write(editing ? saved.current : "");
      setImages(editing ? savedImages.current : []);
      edit(undefined);
      setIntent(undefined);
    }
    return ok;
  }
  const failure = local.error ?? team.error;
  const warning = host?.warning || host?.error;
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
  const pendingCommands = queue.filter((c) => c.status === "queued");
  const latestMine = pendingCommands.reduce<Command | undefined>(
    (last, c) => (c.authorId === scope.accountId ? c : last),
    undefined,
  );
  const steering = "Steer";
  const steerReason = external
    ? "Steer from the original session."
    : current.state === "approval"
      ? "Steer after the owner reviews the request."
      : current.state !== "working" || !current.turnId
        ? "Steer is available while the agent is responding."
        : queue.some((item) =>
              ["steering", "claimed", "unknown"].includes(item.status),
            )
          ? "Wait for the previous prompt to be delivered before steering."
          : undefined;
  const archived = room?.state === "ended";
  const controlled = host && host.control !== "watch";
  function activity(state: keyof typeof status) {
    if (waiting) return "Waiting for control";
    if (moving) return "Moving session";
    if (state === "idle") {
      if (host?.control === "watch") return "Watching";
      if (nativeQueue && host.deliveryPaused) return "Waiting for control";
      if (host?.pendingDelivery) return "Queued";
    }
    return status[state];
  }
  function readOnlyReason() {
    if (archived)
      return "Live has ended. The conversation remains in shared Sessions.";
    if (host?.state === "offline") return "The local session disconnected.";
    if (room?.state === "offline")
      return "Waiting for the host Mac to reconnect.";
    if (host?.control === "watch") return null;
    if (room?.state === "approval") return "Waiting for the owner’s input.";
    return "Watch only";
  }
  const notice = canSend ? null : readOnlyReason();
  const permissions = Boolean(
    room &&
    (room.members?.some((m) => m.canHide) ||
      (room.control !== "watch" && host?.shareable)),
  );
  const canReview = Boolean(
    sharing &&
    !waiting &&
    !privateDelivery &&
    host?.messages.length &&
    host.state !== "offline" &&
    !host.commands?.length,
  );
  const requestDialog =
    panel !== "approve" ||
    (currentRequest && !currentRequest.questions?.length);
  function openMenuAction(
    action: "edit" | "end" | "close" | "access" | "fork",
  ) {
    menuTrigger.current?.focus();
    if (action === "edit") showSettings(true);
    else inspect(action);
  }
  const actions: ItemMenuAction[] = [];
  if (host && !archived) {
    actions.push({
      id: "edit",
      label: "Edit session",
      icon: PencilIcon,
      disabled: waiting,
      reason: waiting ? "Finish or cancel the move before editing." : undefined,
      onSelect: () => openMenuAction("edit"),
    });
    if (!controlled && host.running && !waiting && host.messages.length) {
      actions.push({
        id: "fork",
        label: "Fork session",
        icon: GitForkIcon,
        onSelect: () => openMenuAction("fork"),
      });
    }
    if (roomId && permissions) {
      actions.push({
        id: "access",
        label: "Access",
        icon: UsersIcon,
        disabled: Boolean(updating),
        onSelect: () => openMenuAction("access"),
      });
    }
    actions.push(
      roomId
        ? {
            id: "end",
            label: "End Live",
            icon: RadioIcon,
            danger: true,
            separator: true,
            onSelect: () => openMenuAction("end"),
          }
        : {
            id: "close",
            label: "Close session",
            icon: XIcon,
            danger: true,
            separator: true,
            onSelect: () => openMenuAction("close"),
          },
    );
  }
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
          <span
            className="live-byline"
            data-active={!!roomId && !archived && room?.state !== "offline"}
          >
            {sourceName(current.source)} · {activity(current.state)} ·{" "}
            {roomId
              ? archived
                ? "Saved in Sessions"
                : host
                  ? "Sharing"
                  : room?.ownerName
                    ? `${room.ownerName}’s Mac`
                    : "Live"
              : host?.pendingShare
                ? "Live after first prompt"
                : automatic
                  ? "Automatic sharing"
                  : "Local"}
            {host?.continued && " · Fork"}
            {host?.forkedMidTurn && " · Original left running"}
          </span>
        </div>
        {host?.pendingShare && !roomId && (
          <Button
            size="sm"
            disabled={busy}
            title="Share on the first message. Click to keep this session local."
            onClick={() => void run("cancel-share")}
          >
            Cancel live sharing
          </Button>
        )}
        {host && !roomId && !host.pendingShare && (
          <Button
            size="sm"
            variant={controlled ? "primary" : "secondary"}
            disabled={!canReview || busy}
            title={
              waiting
                ? "Finish or cancel the move before sharing."
                : !sharing
                  ? "Team Live is unavailable"
                  : privateDelivery
                    ? "Wait for delivery or cancel the message before sharing."
                    : host.commands?.length
                      ? "Finish or remove private drafts before sharing"
                      : !host.messages.length
                        ? "Send a message first"
                        : undefined
            }
            onClick={(event) => {
              event.currentTarget.focus({ preventScroll: true });
              inspect("share");
            }}
          >
            Share live
          </Button>
        )}
        <SessionSources
          open={panel === "files"}
          onOpenChange={(open) => (open ? inspect("files") : closePanel())}
          onCloseAutoFocus={focusSource}
          files={files}
          messages={messages}
          citation={citation}
          scope={scope}
          snapshot={team.value}
          host={host}
          refresh={team.refresh}
          jump={showSource}
          ask={
            canSend && !editing && !busy
              ? (question) => {
                  addToDraft(question);
                  closePanel();
                }
              : undefined
          }
        />
        {actions.length ? (
          <ItemMenuButton
            triggerRef={menuTrigger}
            label="Session menu"
            disabled={busy}
            actions={actions}
          >
            <Icon icon={MenuIcon} size="sm" />
          </ItemMenuButton>
        ) : (
          room && (
            <ActionPopover
              label="Session details"
              trigger={
                <Button
                  size="sm"
                  aria-label="Session menu"
                  title="Session details"
                >
                  <Icon icon={MenuIcon} size="sm" />
                </Button>
              }
            >
              <div className="live-roster">
                <strong>Session details</strong>
                <div>
                  {room.canPrompt ? "Can prompt" : "Watch only"} ·{" "}
                  {room.ownerName}’s account
                </div>
                {room.permissionMode && (
                  <div>{room.permissionMode.split(" · ")[0]}</div>
                )}
                {timeline?.model && (
                  <div>
                    {timeline.modelName || timeline.model}
                    {timeline.effort && " · " + timeline.effort}
                  </div>
                )}
                {!!team.value?.participants?.length && (
                  <strong>People with access</strong>
                )}
                {team.value?.participants?.map((person) => (
                  <div key={person.userId}>
                    {person.name}
                    {person.userId === room.ownerId ? " · Owner" : ""}
                  </div>
                ))}
              </div>
            </ActionPopover>
          )
        )}
      </header>
      {(failure || warning || (!panel && error)) && (
        <p className="live-notice" role="alert">
          {error || failure || (warning && sourceAccessMessage(warning))}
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
          if (t.clientHeight !== viewportHeight.current) return;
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
        {messages.slice(-limit).map((m, index) => {
          const position = index + Math.max(0, messages.length - limit);
          const byTeammate = room && m.authorId && m.authorId !== room.ownerId;
          return (
            <Notes
              key={position}
              scope={scope}
              snapshot={team.value}
              position={position}
              addToDraft={canSend && !editing && !busy ? addToDraft : undefined}
              refresh={team.refresh}
              files={
                m.files?.length ? (
                  <Button
                    size="sm"
                    variant="tertiary"
                    onClick={() => {
                      selectCitation(position);
                      inspect("files");
                    }}
                  >
                    <FileIcon size={13} />
                    {m.files.length === 1
                      ? "1 file"
                      : m.files.length + " files"}
                  </Button>
                ) : null
              }
            >
              <ToolRows
                timeline={timeline}
                position={position}
                ended={archived}
              />
              <Bubble
                message={m}
                position={position}
                ownerId={room?.ownerId || scope.accountId}
                name={
                  m.role === "assistant"
                    ? sourceName(current.source)
                    : m.authorName?.trim() ||
                      (byTeammate
                        ? "Teammate"
                        : room
                          ? room.ownerName.trim() || "Session host"
                          : "You")
                }
              />
            </Notes>
          );
        })}
        <ToolRows
          timeline={timeline}
          position={messages.length}
          ended={archived}
        />
        {partial && (
          <Bubble
            name={sourceName(current.source)}
            message={{ role: "assistant", text: partial }}
          />
        )}
      </div>
      {approval && (
        <div className="live-notice">
          {approval.questions?.length
            ? "The agent needs your input to continue."
            : "A local tool needs your permission."}{" "}
          <Button
            size="sm"
            disabled={busy}
            onClick={(event) => {
              event.currentTarget.focus({ preventScroll: true });
              inspect("approve");
            }}
          >
            {approval.questions?.length ? "Answer questions" : "Review request"}
          </Button>
        </div>
      )}
      <div className="live-dock-wrap">
        <div className="session-dock">
          {(room || direct) && queue.length > 0 && (
            <div className="session-tray">
              <ol aria-label="Message queue">
                {queue.map((c) => {
                  const mine = c.authorId === scope.accountId;
                  const pending =
                    c.status === "queued" ||
                    c.status === "steering" ||
                    (direct && c.status === "failed");
                  const manage =
                    pending && (mine || room?.ownerId === scope.accountId);
                  const change = (action: string, other = {}) =>
                    void run(direct ? "local-" + action : action, {
                      id: c.id,
                      revision: c.revision,
                      ...other,
                    });
                  const canSteer =
                    editing?.id !== c.id &&
                    manage &&
                    (direct || (sharing && room?.canPrompt)) &&
                    !steerReason &&
                    c.status === "queued";
                  return (
                    <QueueLine
                      key={c.id}
                      text={c.text}
                      images={c.images}
                      steerReason={
                        !external &&
                        manage &&
                        c.status === "queued" &&
                        (direct || room?.canPrompt)
                          ? editing?.id === c.id
                            ? "Save your edit before steering."
                            : steerReason
                          : undefined
                      }
                      author={c.authorName}
                      status={c.status === "queued" ? null : c.status}
                      busy={busy}
                      steerLabel={steering}
                      first={pendingCommands[0] === c}
                      last={pendingCommands[pendingCommands.length - 1] === c}
                      edit={
                        mine && pending && !editing
                          ? () => startEdit(c)
                          : undefined
                      }
                      cancel={manage ? () => change("cancel") : undefined}
                      move={
                        editing?.id !== c.id &&
                        manage &&
                        c.status === "queued" &&
                        (direct || room?.canPrompt)
                          ? (direction) => change("reorder", { direction })
                          : undefined
                      }
                      steer={
                        canSteer
                          ? () => change("steer", { turnId: current.turnId })
                          : undefined
                      }
                    >
                      {mine &&
                        !direct &&
                        ["expired", "failed"].includes(c.status) &&
                        canSend && (
                          <Button
                            size="sm"
                            disabled={
                              busy || Boolean(text) || images.length > 0
                            }
                            onClick={() => {
                              edit(undefined);
                              write(c.text);
                              setImages(c.images ?? []);
                              setIntent(undefined);
                            }}
                          >
                            Use text as draft
                          </Button>
                        )}
                      {host && c.status === "unknown" && (
                        <>
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() =>
                              change("resolve", { status: "sent" })
                            }
                          >
                            Mark sent
                          </Button>
                          <Button
                            size="sm"
                            disabled={busy}
                            onClick={() =>
                              change("resolve", { status: "failed" })
                            }
                          >
                            Mark failed
                          </Button>
                        </>
                      )}
                    </QueueLine>
                  );
                })}
              </ol>
            </div>
          )}
          {canSend ? (
            <Composer
              field={field}
              text={text}
              write={(value) => {
                write(value);
                setIntent(undefined);
              }}
              send={submit}
              working={
                !external &&
                (current.state === "working" || current.state === "approval")
              }
              source={current.source}
              peer={peer}
              pendingDelivery={host?.pendingDelivery}
              deliveryBlocked={deliveryBlocked}
              nativeQueue={
                nativeQueue
                  ? {
                      paused: !!host.deliveryPaused,
                      cancel: !roomId
                        ? () => void run("cancel-delivery")
                        : undefined,
                    }
                  : undefined
              }
              allowImages={!peer && (direct || !!room?.supportsImages)}
              images={images}
              reading={reading}
              readFiles={readFiles}
              setImages={setImages}
              steerReason={steerReason}
              editLast={latestMine ? () => startEdit(latestMine) : undefined}
              discard={discardEdit}
              busy={busy}
              label="Message"
              placeholder={
                editing
                  ? "Edit queued message"
                  : "Work with " + sourceName(current.source)
              }
              action={
                editing
                  ? "Save edit"
                  : direct
                    ? !external && (host?.turnId || queue.length)
                      ? roomId
                        ? steering
                        : "Queue"
                      : "Send"
                    : room?.state === "idle"
                      ? "Send"
                      : "Queue"
              }
              stop={
                controlled && !external && host.turnId
                  ? () => void run("interrupt")
                  : undefined
              }
              permission={current.permissionMode}
              timeline={timeline}
              files={files}
              contextCatalog={host?.catalog ?? team.value?.catalog}
              options={
                controlled && !external
                  ? (section) =>
                      live<Options>(scope, "options", {
                        ...selected,
                        section,
                      })
                  : undefined
              }
              configure={
                controlled && !external && host.state === "idle"
                  ? (setting, value) =>
                      run("setting", {
                        setting,
                        value,
                        confirmed: setting === "permission",
                      })
                  : undefined
              }
              edit={
                editing && (
                  <>
                    Editing queued prompt
                    <button type="button" disabled={busy} onClick={discardEdit}>
                      Discard edit
                    </button>
                  </>
                )
              }
              folder={host?.folder?.split("/").pop()}
            />
          ) : notice ? (
            <p className="live-notice" role="status">
              {notice}
            </p>
          ) : null}
        </div>
      </div>
      {host && !controlled && (
        <Button
          ref={moveButton}
          className="live-continue"
          variant={waiting ? "secondary" : "primary"}
          disabled={busy || (!waiting && !host.messages.length)}
          title={
            !host.messages.length
              ? "Waiting for the first saved message"
              : canContinue && host.sourceTurnId
                ? "Stop this reply if possible. Otherwise, fork while the original keeps running."
                : undefined
          }
          onClick={(event) => {
            event.currentTarget.focus({ preventScroll: true });
            focusMove.current = true;
            if (waiting) void run("cancel-move");
            else
              void run("move", {
                review: host.review,
                ...(canContinue
                  ? {
                      allowContinuation: true,
                      interruptTurnId: host.sourceTurnId,
                    }
                  : {}),
              });
          }}
        >
          {waiting
            ? "Cancel move"
            : moving
              ? "Moving…"
              : canContinue
                ? "Continue here"
                : "Move session"}
          {!waiting && !moving && <Icon icon={ArrowRightIcon} size="sm" />}
        </Button>
      )}
      {host && settings && (
        <EditSession
          host={host}
          close={() => showSettings(false)}
          save={saveSession}
        />
      )}
      {panel === "approve" && !!currentRequest?.questions?.length && (
        <PlanQuestions
          key={currentRequest.id}
          questions={currentRequest.questions}
          busy={busy}
          error={error}
          onClose={closePanel}
          respond={(reply) =>
            void run("answer", { id: currentRequest.id, ...reply })
          }
        />
      )}
      {host &&
        preview &&
        (panel === "share" || (panel === "access" && room)) && (
          <SessionAccess
            scope={scope}
            host={host}
            review={preview}
            room={panel === "access" ? room : undefined}
            members={members}
            busy={busy}
            close={closePanel}
            error={error}
            save={(settings) => {
              if (panel === "share") {
                void run("share", { ...settings, review: preview.review });
              } else {
                void run("configure", settings).then((ok) => {
                  if (ok)
                    changed(
                      JSON.stringify([
                        settings.collaborate,
                        [...settings.blocked].sort(),
                      ]),
                    );
                });
              }
            }}
            hide={(userId, hidden) => void run("hide", { userId, hidden })}
          />
        )}
      {preview &&
        panel &&
        panel !== "files" &&
        panel !== "access" &&
        panel !== "share" &&
        requestDialog && (
          <Modal
            className="live-dialog"
            fullWidthError
            title={
              {
                fork: "Fork this session?",
                close: "Close local session?",
                end: "End Live?",
                approve: "Review tool request",
              }[panel]
            }
            onClose={() => {
              if (!busy) closePanel();
            }}
            closeDisabled={busy}
            onCloseAutoFocus={(event) => {
              if (panel !== "fork") return;
              const next = field.current;
              if (!next) return;
              event.preventDefault();
              next.focus({ preventScroll: true });
            }}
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
                <Button
                  variant="primary"
                  disabled={busy}
                  onClick={() =>
                    void run(panel, {
                      review: preview.review,
                      ...(panel === "approve"
                        ? { id: preview.approval?.id, allow: true }
                        : {}),
                    })
                  }
                >
                  {
                    {
                      fork: busy ? "Forking…" : "Fork session",
                      close: "Close session",
                      end: "End Live",
                      approve: "Allow once",
                    }[panel]
                  }
                </Button>
              </>
            }
          >
            <div className="live-form">
              {panel !== "approve" && <strong>{preview.title}</strong>}
              {panel === "approve" && (
                <pre>{preview.approval?.description}</pre>
              )}
              {panel === "fork" && (
                <>
                  <p>
                    Start a separate conversation from the latest saved
                    messages. New replies stay separate. Both sessions can edit
                    the same files.
                  </p>
                  {preview.roomId && (
                    <p>Your team stays in this Live session.</p>
                  )}
                  {preview.folder && (
                    <div className="live-setting">
                      Folder
                      <span className="live-folder" title={preview.folder}>
                        <FolderIcon size={15} />
                        <span>
                          {preview.folder.split("/").pop() || preview.folder}
                        </span>
                      </span>
                    </div>
                  )}
                  <details className="live-disclosure">
                    <summary>
                      Latest saved message
                      <ChevronRightIcon size={15} />
                    </summary>
                    <div className="live-review">
                      <LiveMarkdown
                        text={
                          host?.messages[host.messages.length - 1]?.text ?? ""
                        }
                      />
                    </div>
                  </details>
                </>
              )}
              {panel === "end" && (
                <>
                  <p>
                    Stop sharing and cancel pending messages. Your local session
                    stays open. The saved copy remains in Sessions.
                  </p>
                  <details className="live-disclosure">
                    <summary>
                      Session summary
                      <ChevronRightIcon size={15} />
                    </summary>
                    <Recap snapshot={team.value} from={0} />
                  </details>
                </>
              )}
              {panel === "close" && (
                <>
                  <p>
                    {controlled && !preview.connection
                      ? "This stops the local agent and any work in progress."
                      : "The original session will keep running."}
                  </p>
                  {(privateDelivery || !!preview.commands?.length) && (
                    <p>Unsent prompts will be discarded.</p>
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
        <p>The agent needs the owner’s input.</p>
      )}
    </div>
  );
}

function Bubble({
  message,
  name,
  position,
  ownerId,
}: {
  message: Message;
  name: string;
  position?: number;
  ownerId?: string;
}) {
  return (
    <article
      tabIndex={-1}
      data-position={position}
      className="live-message"
      data-role={message.role}
    >
      {message.role === "user" ? (
        <Sender name={name} memberId={message.authorId || ownerId || ""} />
      ) : (
        <strong>{name}</strong>
      )}
      <PromptImages images={message.images} />
      <LiveMarkdown text={message.text} streaming={position === undefined} />
    </article>
  );
}
