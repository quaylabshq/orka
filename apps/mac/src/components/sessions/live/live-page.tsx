import React, { useEffect, useState } from "react";
import {
  UsersIcon,
  UserIcon,
  MonitorIcon,
  GitBranchIcon,
  SquarePenIcon,
  SearchIcon,
  RadioIcon,
  RefreshCwIcon,
  FolderIcon,
} from "lucide-react";
import type { Project, ProjectMember } from "../../../types.js";
import { Button } from "../../ui/button.js";
import { Switch } from "../../ui/switch.js";
import { Modal } from "../../ui/modal.js";
import { Icon } from "../../ui/icon.js";
import { PermissionSelect } from "../../access/permission-select.js";
import { TextField } from "../../ui/text-field.js";
import { SourceLabel, sourceName } from "../../projects/source-label.js";
import { ModePicker, modeDescription } from "./session-settings.js";
import { SharedDesktop } from "./shared-desktop.js";
import { memberInitials } from "./sender.js";
import { Conversation } from "./conversation.js";
import {
  live,
  useFeed,
  useSubscription,
  useLiveEvents,
  type Scope,
  type Account,
  type Alert,
  type Selection,
  type Directory,
  type Provider,
  type Room,
  type Local,
} from "./session.js";
import "./live.css";
import "./live-dialog.css";

export function LiveIndicator({ scope }: { scope: Scope }) {
  useSubscription(scope, false);
  const rooms = useFeed(
    () => live<{ rooms: Room[] }>(scope, "list"),
    "team",
    scope.projectId,
    scope.projectId,
  );
  const attention = useFeed(
    () => live<{ sharing: number; approval: number }>(scope, "attention"),
    "local",
    scope.accountId,
  );
  const liveCount =
    rooms.value?.rooms?.filter((r) => !["ended", "offline"].includes(r.state))
      .length ?? 0;
  const { sharing, approval } = attention.value ?? {};
  if (!liveCount && !sharing && !approval) return null;
  return (
    <small
      className="project-section-badge"
      data-status={approval ? "pending" : "open"}
      title={`${liveCount} live · ${sharing ?? 0} sharing · ${approval ?? 0} awaiting approval`}
    >
      {approval
        ? `${approval} waiting`
        : sharing
          ? `${sharing} sharing`
          : liveCount}
    </small>
  );
}

export function LiveAlerts({ account }: { account: Account }) {
  const [error, setError] = useState("");
  useLiveEvents();
  const alerts = useFeed(
    () => live<Alert[]>(account, "alerts"),
    "alerts",
    account.accountId,
  );
  const [now, tick] = useState(Date.now);
  const [dismissed, dismiss] = useState<string[]>([]);
  const alertKey = (a: Alert) => JSON.stringify([a.roomId, a.id, a.revision]);
  const pending = Array.isArray(alerts.value)
    ? alerts.value
        .filter((a) => a.expires > now && !dismissed.includes(alertKey(a)))
        .map((a) => ({
          ...a,
          seconds: Math.min(8, Math.ceil((a.expires - now) / 1000)),
        }))
    : [];
  const showing = pending.length > 0;
  useEffect(() => {
    if (!showing) return;
    tick(Date.now());
    const timer = window.setInterval(() => tick(Date.now()), 200);
    return () => window.clearInterval(timer);
  }, [showing]);
  async function veto(a: Alert) {
    try {
      await live({ ...account, projectId: a.projectId }, "cancel", {
        roomId: a.roomId,
        id: a.id,
        revision: a.revision,
      });
      setError("");
      alerts.refresh();
    } catch (e) {
      setError(String(e));
    }
  }
  if (!pending?.length) return null;
  return (
    <aside className="live-alerts" aria-label="Pending directions">
      {pending.map((a) => (
        <section key={alertKey(a)}>
          <strong role="alert">
            {a.authorName} wants to steer {a.title}
          </strong>
          <p>
            {a.text}
            {!!a.imageCount && ` · ${a.imageCount} attached image(s)`}
          </p>
          <div className="live-toolbar">
            <Button variant="primary" onClick={() => void veto(a)}>
              Cancel steer · {a.seconds}s
            </Button>
            <Button
              variant="tertiary"
              onClick={() =>
                dismiss((previous) => [...previous.slice(-63), alertKey(a)])
              }
            >
              Dismiss
            </Button>
          </div>
        </section>
      ))}
      {error && <p role="alert">{error}</p>}
    </aside>
  );
}

function Start({
  sharing,
  project,
  onClose,
  onStart,
  busy,
  error,
}: {
  project: Project;
  onClose: () => void;
  sharing: boolean;
  onStart: (input: Record<string, string | boolean>) => void;
  busy: boolean;
  error: string;
}) {
  const folders =
    project.sources?.filter(
      (s) => s.path && !s.removedAt && !s.mergedIntoSourceId,
    ) ?? [];
  const [source, setSource] = useState<Provider>("codex");
  const [shareLive, setShareLive] = useState(true);
  const [folder, setFolder] = useState(folders[0]?.id);
  const [mode, changeMode] = useState(fullAccess(source));
  const [title, setTitle] = useState("");
  const folderName = folders.find((f) => f.id === folder)?.name ?? project.name;
  return (
    <Modal
      className="live-dialog live-cover"
      title="New local session"
      fullWidthError
      onClose={() => {
        if (!busy) onClose();
      }}
      closeDisabled={busy}
      error={error}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            type="submit"
            form="live-start"
            variant="primary"
            disabled={busy || !title.trim()}
          >
            {busy ? "Starting…" : "Start session"}
          </Button>
        </>
      }
    >
      <form
        className="live-form"
        id="live-start"
        onSubmit={(event) => {
          event.preventDefault();
          if (busy || !title.trim()) return;
          onStart({
            title: title.trim(),
            source,
            integrations: true,
            shareLive: sharing && shareLive,
            ...(mode ? { mode, confirmed: true } : {}),
            ...(folder ? { sourceId: folder } : {}),
          });
        }}
      >
        <TextField
          label="Session name"
          maxLength={120}
          value={title}
          disabled={busy}
          placeholder="What are you working on?"
          onChange={(e) => setTitle(e.target.value)}
        />
        <div className="live-setting">
          <span>Folder</span>
          {folders.length > 1 && folder ? (
            <PermissionSelect
              label="Working folder"
              value={folder}
              onChange={setFolder}
              disabled={busy}
              options={folders.map((f) => ({ value: f.id, label: f.name }))}
            />
          ) : (
            <span className="live-folder" title={folderName}>
              <FolderIcon size={14} />
              <span>{folderName}</span>
            </span>
          )}
        </div>
        <div className="live-setting">
          <span>Agent</span>
          <div className="live-provider">
            <img
              alt=""
              src={import.meta.env.BASE_URL + "source-icons/" + source + ".svg"}
            />
            <PermissionSelect
              label="Local agent"
              value={source}
              disabled={busy}
              onChange={(value) => {
                setSource(value);
                changeMode(fullAccess(value));
              }}
              options={providers.map((value) => ({
                value,
                label: sourceName(value),
              }))}
            />
          </div>
        </div>
        <div className="live-setting">
          <span>Mode</span>
          <ModePicker
            source={source}
            value={mode}
            onChange={changeMode}
            disabled={busy}
          />
        </div>
        {mode && <p>{modeDescription(mode, source)}</p>}
        {sharing && (
          <>
            <label htmlFor="live-start-share" className="live-setting">
              <span>Share live</span>
              <Switch
                id="live-start-share"
                disabled={busy}
                checked={shareLive}
                onChange={(event) => setShareLive(event.target.checked)}
              />
            </label>
            {shareLive && (
              <p>
                Your first message starts sharing with {project.name}. Writers
                can prompt with your local access and see skills, tools and file
                paths.
              </p>
            )}
          </>
        )}
        {project.sharing?.session && (
          <p>Project settings also share sessions automatically.</p>
        )}
      </form>
    </Modal>
  );
}

function fullAccess(source: Provider): string {
  return source === "claude" ? "Bypass permissions" : "Full access";
}
const providers: Provider[] = ["codex", "claude"];

export function LivePage({
  startRequest,
  consumed,
  scope,
  project,
  members,
}: {
  members: ProjectMember[];
  startRequest?: string;
  consumed: () => void;
  scope: Scope;
  project: Project;
}) {
  const [selection, setSelection] = useState<{
    target: Selection;
    initial?: Local;
  }>();
  const selected = selection?.target;
  function select(target?: Selection, initial?: Local) {
    setSelection(target ? { target, initial } : undefined);
  }
  const [creating, create] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const find = React.useRef<HTMLInputElement>(null);
  useEffect(() => {
    function shortcut(e: KeyboardEvent) {
      if (
        (e.metaKey || e.ctrlKey) &&
        e.key.toLowerCase() === "k" &&
        find.current?.offsetWidth
      ) {
        e.preventDefault();
        e.stopPropagation();
        find.current.focus();
        find.current.select();
      }
    }
    window.addEventListener("keydown", shortcut, true);
    return () => window.removeEventListener("keydown", shortcut, true);
  }, []);
  const [query, setQuery] = useState("");
  const connected = Boolean(
    project.path || project.sources?.some((s) => s.path && !s.removedAt),
  );
  useEffect(() => {
    if (startRequest === scope.projectId) {
      if (connected) create(true);
      else setError("Connect a project folder before starting a chat.");
      consumed();
    }
  }, [scope.projectId, startRequest, consumed, connected]);
  const connection = useSubscription(scope);
  const local = useFeed(
    (last?: Directory) =>
      live<Directory>(scope, "discover", { refresh: !last }),
    "catalog",
    connected ? scope.projectId : undefined,
    scope.projectId,
  );
  const shared = useFeed(
    () => live<{ rooms: Room[]; eligible?: string[] }>(scope, "list"),
    "team",
    scope.projectId,
    scope.projectId,
  );
  function refresh() {
    local.refresh();
    shared.refresh();
  }
  async function open(
    action: "start" | "open",
    input: Record<string, string | boolean>,
  ) {
    setBusy(true);
    setError("");
    try {
      const result = await live<Local>(scope, action, input);
      select({ localId: result.localId }, result);
      create(false);
      refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const headings = { "Team live": UsersIcon, "On this Mac": MonitorIcon };
  type Group = keyof typeof headings;
  const groups = new Map<Group, React.ReactNode[]>();
  function item(
    group: Group,
    key: string,
    title: string,
    source: Provider,
    active: boolean,
    onClick: () => void,
    owner?: string,
    fork?: boolean,
  ) {
    const sharedBy =
      group === "Team live" ? "Shared by " + (owner || "you") : "";
    const detail = [title, sourceName(source), sharedBy, fork && "Fork"]
      .filter(Boolean)
      .join(" · ");
    if (
      ![detail, group]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase())
    )
      return;
    const rows = groups.get(group) ?? [];
    rows.push(
      <button
        type="button"
        className="live-option"
        title={detail}
        aria-label={detail}
        key={key}
        aria-current={active ? "true" : undefined}
        onClick={() => {
          setError("");
          onClick();
        }}
        disabled={busy}
      >
        <SourceLabel source={source} />
        <strong>{title}</strong>
        {fork && <Icon icon={GitBranchIcon} size="sm" variant="secondary" />}
        {sharedBy && (
          <span
            className="live-option-owner"
            title={sharedBy}
            aria-hidden="true"
          >
            {owner ? (
              <bdi>{memberInitials(owner)}</bdi>
            ) : (
              <Icon icon={UserIcon} size="sm" />
            )}
          </span>
        )}
      </button>,
    );
    groups.set(group, rows);
  }
  const opened = local.value?.open.filter((e) => e.running !== false) ?? [];
  const rooms = new Map(
    (shared.value?.rooms ?? []).map((room) => [room.roomId, room]),
  );
  for (const entry of opened) {
    const room = entry.roomId ? rooms.get(entry.roomId) : undefined;
    const sharedHere =
      entry.roomId && room?.state !== "ended" && room?.state !== "offline";
    if (entry.roomId) rooms.delete(entry.roomId);
    item(
      sharedHere ? "Team live" : "On this Mac",
      entry.localId,
      entry.title,
      entry.source,
      selected?.localId === entry.localId ||
        (!!entry.roomId && selected?.roomId === entry.roomId),
      () => select({ localId: entry.localId }),
      undefined,
      entry.continued,
    );
  }
  for (const room of rooms.values()) {
    if (["ended", "offline"].includes(room.state)) continue;
    item(
      "Team live",
      room.roomId,
      room.title,
      room.source,
      selected?.roomId === room.roomId,
      () => select({ roomId: room.roomId }),
      room.ownerId === scope.accountId
        ? undefined
        : room.ownerName || "Teammate",
    );
  }
  for (const e of [...(local.value?.sessions ?? [])].sort(
    (a, b) =>
      Number(b.observed) - Number(a.observed) ||
      (b.updatedAt ?? "").localeCompare(a.updatedAt ?? ""),
  )) {
    if (!e.observed) continue;
    item(
      "On this Mac",
      e.resourceId,
      e.title,
      e.source,
      false,
      () => void open("open", { resourceId: e.resourceId }),
    );
  }
  const newSession = (event: React.MouseEvent<HTMLButtonElement>) => {
    event.currentTarget.focus({ preventScroll: true });
    create(true);
    setError("");
  };
  return (
    <section
      className="live-page"
      aria-label="Live sessions"
      data-selected={Boolean(selected)}
    >
      <aside className="live-directory">
        <div className="live-toolbar">
          <strong>Sessions</strong>
          <Button
            size="sm"
            variant="tertiary"
            aria-label="Refresh live sessions"
            title="Refresh"
            onClick={refresh}
          >
            <Icon icon={RefreshCwIcon} size="sm" />
          </Button>
        </div>
        <label className="live-find">
          <SearchIcon size={15} />
          <input
            ref={find}
            aria-label="Find a session"
            type="search"
            placeholder="Search sessions"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <kbd>⌘ K</kbd>
        </label>
        <button
          className="live-create"
          disabled={!connected || busy}
          onClick={newSession}
        >
          <SquarePenIcon size={16} />
          New chat
        </button>
        <div className="live-list">
          {connection && !shared.error && <p role="status">{connection}</p>}
          {local.error && <p role="alert">{local.error}</p>}
          {shared.error && (
            <p title={shared.error}>
              Team Live is unavailable. You can still work locally.
            </p>
          )}
          {error && !creating && <p role="alert">{error}</p>}
          {connected &&
            (!local.value || (!groups.size && local.value.refreshPending)) &&
            !local.error && <p role="status">Checking this Mac…</p>}
          {!shared.value && !shared.error && (
            <p role="status">Checking team sessions…</p>
          )}
          {(Object.keys(headings) as Group[])
            .filter((group) => groups.has(group))
            .map((group) => (
              <React.Fragment key={group}>
                <h3>
                  <Icon icon={headings[group]} size="sm" />
                  {group}
                </h3>
                {groups.get(group)}
              </React.Fragment>
            ))}
          {!groups.size &&
            (!connected ||
              local.error ||
              (local.value && !local.value.refreshPending)) &&
            (shared.value || shared.error) && (
              <p>{query ? "No matching sessions." : "No running sessions."}</p>
            )}
        </div>
        {connected && local.value?.sharedDesktop && (
          <SharedDesktop key={scope.projectId} scope={scope} />
        )}
      </aside>
      {selected ? (
        <Conversation
          key={selected.localId ?? selected.roomId}
          scope={scope}
          selected={selected}
          initial={selection?.initial}
          members={members
            .filter(
              (m) =>
                m.id !== scope.accountId &&
                shared.value?.eligible?.includes(m.id),
            )
            .map((m) => ({
              userId: m.id,
              name: m.displayName || m.name || "Team member",
            }))}
          automatic={Boolean(project.sharing?.session)}
          sharing={Boolean(shared.value) && !connection}
          refresh={refresh}
          back={() => {
            select(undefined);
            refresh();
          }}
        />
      ) : (
        <div className="live-empty">
          <Icon icon={RadioIcon} size="lg" />
          <h2>{groups.size ? "Choose a session" : "Start a live session"}</h2>
          <p>
            {connected
              ? "Open a running session or start one on this Mac."
              : "Join a team session or connect a project folder to run your own."}
          </p>
          {connected && (
            <Button variant="primary" onClick={newSession}>
              New local session
            </Button>
          )}
        </div>
      )}
      {creating && (
        <Start
          sharing={Boolean(shared.value) && !connection}
          project={project}
          error={error}
          busy={busy}
          onStart={(input) => void open("start", input)}
          onClose={() => create(false)}
        />
      )}
    </section>
  );
}
