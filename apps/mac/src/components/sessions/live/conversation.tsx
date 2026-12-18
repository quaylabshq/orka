import { PlanQuestions } from "./plan-questions.js";
import { EditSession } from "./session-settings.js";
import { Notes, Sources } from "./annotations.js";
import { createRequestId } from "../../../lib/request-id.js";
import React, { useEffect, useRef, useState } from "react";
import { ArrowLeftIcon, FilesIcon, PencilIcon, UsersIcon } from "lucide-react";
import { Button } from "../../ui/button.js";
import { Icon } from "../../ui/icon.js";
import { ActionPopover } from "../../library/resource-actions.js";
import { FileCode2, ArrowUpRight, ChevronRight, XIcon } from "lucide-react";
import { Modal } from "../../ui/modal.js";
import { Switch } from "../../ui/switch.js";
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
  const [changing, setBusy] = useState(false);
  const [reading, readFiles] = useState(false);
  const busy = changing || reading;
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
  const [catalog, setCatalog] =
    useState<Pick<Options, "skills" | "connectors">>();
  const [shareDetails, details] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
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
  const timeline = host?.timeline ?? team.value?.timeline;
  const partial = host?.partial ?? team.value?.partial;
  const queue =
    (team.value?.commands ?? host?.commands)?.filter(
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
    details(false);
    setCatalog(undefined);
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
    timeline,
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
      if (action === "answer" || action === "approve") local.refresh();
      return false;
    } finally {
      setBusy(false);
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
  async function includeCatalog() {
    setBusy(true);
    try {
      const { skills, connectors } = await live<Options>(scope, "options", {
        ...selected,
        section: "integrations",
      });
      setCatalog({ skills, connectors });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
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
    if (!text.trim() || busy || !canSend) return false;
    if (
      immediate &&
      (current?.state !== "working" ||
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
    if (images.length && !direct && !room?.supportsImages) {
      setError("The host needs to update before receiving images.");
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
        ? !immediate && (host?.turnId || queue.length) && !roomId
          ? await run("local-queue", { id, text, ...media })
          : await run("send", { text, ...media, turnId: host?.turnId })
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
  const steerReason =
    current.state === "approval"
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
  const permissions = Boolean(
    room &&
    (room.members?.some((m) => m.canHide) ||
      (room.control !== "watch" && host?.shareable)),
  );
  const canReview = Boolean(
    sharing &&
    host?.messages.length &&
    host.state !== "offline" &&
    !host.commands?.length,
  );
  const requestDialog =
    panel !== "approve" ||
    (currentRequest && !currentRequest.questions?.length);
  const ownerTools = host && (
    <>
      {controlled && host.turnId && (!canSend || text.trim()) && (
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
              : host.commands?.length
                ? "Finish or remove private drafts before sharing"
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
          <span
            className="live-byline"
            data-active={!!roomId && !archived && room?.state !== "offline"}
          >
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
        {host && !archived && (
          <Button
            size="sm"
            variant="tertiary"
            aria-label="Edit session"
            title="Edit session"
            disabled={busy}
            onClick={() => showSettings(true)}
          >
            <Icon icon={PencilIcon} size="sm" />
          </Button>
        )}
        <ActionPopover
          label="Conversation sources"
          className="live-inspector"
          open={panel === "files"}
          onOpenChange={(open) => (open ? inspect("files") : closePanel())}
          onCloseAutoFocus={focusSource}
          trigger={
            <Button size="sm" variant="tertiary">
              <Icon icon={FilesIcon} size="sm" /> Sources
              {files.length ? " " + files.length : ""}
            </Button>
          }
        >
          {" "}
          <div className="live-inspector-head">
            <FilesIcon size={16} />
            <strong>Sources</strong>
            <span>{files.length}</span>

            <Button
              size="sm"
              variant="tertiary"
              aria-label="Close sources"
              onClick={closePanel}
            >
              <XIcon size={15} />
            </Button>
          </div>
          <div className="live-inspector-list">
            {files.length === 0 && <p>No project files referenced yet.</p>}
            {files.map((file, index) => {
              const split = file.lastIndexOf("/");
              const canExpand =
                !!team.value &&
                (!!host?.roomId ||
                  team.value.evidence?.some(
                    (e) =>
                      e.path === file &&
                      e.position ===
                        (citation ??
                          messages.findIndex((m) => m.files?.includes(file))),
                  ));
              return (
                <div className="live-file" key={file}>
                  <div className="live-file-head">
                    <button
                      type="button"
                      className="live-source"
                      onClick={() => showSource(file)}
                      title={file}
                      aria-label={file}
                    >
                      <FileCode2 size={16} />
                      <b>{file.slice(split + 1)}</b>
                      {split >= 0 && <span>{file.slice(0, split)}</span>}
                      <ArrowUpRight size={14} />
                    </button>
                  </div>
                  {team.value && canExpand && (
                    <details open={index === 0}>
                      <summary>
                        <ChevronRight size={14} />{" "}
                        {host?.roomId ? "Review and share code" : "Shared code"}
                      </summary>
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
                          canSend && !editing && !busy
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
                    </details>
                  )}
                </div>
              );
            })}
          </div>
        </ActionPopover>
        {team.value?.participants?.length ? (
          <div className="live-people" aria-label="With access">
            {team.value.participants.slice(0, 3).map((p) => (
              <span key={p.userId} title={p.name}>
                {p.name.charAt(0)}
              </span>
            ))}
          </div>
        ) : null}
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
                <ToolRows
                  timeline={timeline}
                  position={position}
                  ended={archived}
                />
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
                      addToDraft={
                        canSend && !editing && !busy ? addToDraft : undefined
                      }
                      refresh={team.refresh}
                    />
                  )}
                </div>
              </div>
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
      {behind && (
        <div className="live-notice">
          <Button size="sm" onClick={jumpToLive}>
            Jump to live
          </Button>
        </div>
      )}
      {approval && (
        <div className="live-notice">
          {approval.questions?.length
            ? "The agent needs your input to continue."
            : "A local tool needs your permission."}{" "}
          <Button size="sm" disabled={busy} onClick={() => inspect("approve")}>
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
                current.state === "working" || current.state === "approval"
              }
              source={current.source}
              allowImages={direct || !!room?.supportsImages}
              images={images}
              reading={reading}
              readFiles={readFiles}
              setImages={setImages}
              steerReason={steerReason}
              redirect={current.control === "redirect"}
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
                    ? host?.turnId || queue.length
                      ? roomId
                        ? steering
                        : "Queue"
                      : "Send"
                    : room?.state === "idle"
                      ? "Send"
                      : "Queue"
              }
              stop={
                controlled && host.turnId
                  ? () => void run("interrupt")
                  : undefined
              }
              permission={current.permissionMode}
              timeline={timeline}
              files={files}
              options={
                controlled
                  ? (section) =>
                      live<Options>(scope, "options", {
                        ...selected,
                        section,
                      })
                  : undefined
              }
              configure={
                controlled && host.state === "idle"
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
              foot={
                <>
                  <span>
                    {host?.folder?.split("/").pop() ??
                      sourceName(current.source)}
                  </span>
                  <span>
                    {room
                      ? room.ownerName + "’s account"
                      : (current.accountMode ?? "Local agent")}{" "}
                    · {status[current.state]}
                  </span>
                </>
              }
            />
          ) : (
            <p className="live-notice">
              {archived
                ? "Live has ended. The conversation remains in shared Sessions."
                : room?.state === "offline"
                  ? "Waiting for the host Mac to reconnect."
                  : host?.control === "watch"
                    ? "Watching the original session. Move control here to send messages."
                    : room?.state === "approval"
                      ? "Waiting for the owner’s input."
                      : "Watch only"}
            </p>
          )}
        </div>
      </div>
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
      {preview && panel && panel !== "files" && requestDialog && (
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
                      ...(panel === "share" ? { shareDetails, catalog } : {}),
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
            {panel === "close" && !!preview.commands?.length && (
              <p>Closing also discards unsent local prompts.</p>
            )}
            {panel === "approve" && <pre>{preview.approval?.description}</pre>}
            {panel === "share" && (
              <>
                <p>
                  The team will see the full redacted conversation and future
                  replies. Review it for private details. A copy stays in
                  Sessions until removed.
                </p>
                {preview.control !== "watch" &&
                  (catalog ? (
                    <div>
                      <p>Shared skills and MCP tools</p>
                      <p>
                        {[...catalog.skills, ...catalog.connectors].join(
                          ", ",
                        ) || "No available integrations."}
                      </p>
                      <Button size="sm" onClick={() => setCatalog(undefined)}>
                        Remove list
                      </Button>
                    </div>
                  ) : (
                    <Button
                      size="sm"
                      disabled={busy}
                      onClick={() => void includeCatalog()}
                    >
                      Include skill and MCP tool names
                    </Button>
                  ))}
                <label>
                  <input
                    type="checkbox"
                    checked={shareDetails}
                    onChange={(e) => details(e.target.checked)}
                  />{" "}
                  Include redacted tool inputs and output previews. These may
                  contain private code and file contents.
                </label>
                <p>
                  Tool names and status are visible to everyone with access.
                  {preview.integrations
                    ? " Local integrations are enabled for all prompts."
                    : ""}
                </p>
                <div className="live-review">
                  {shareDetails && <ToolRows timeline={preview.timeline} />}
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
        <p>The agent needs the owner’s input.</p>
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
      <PromptImages images={message.images} />
      <p>{message.text}</p>
    </article>
  );
}
