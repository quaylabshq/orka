import React, { useEffect, useState } from "react";
import {
  SquarePenIcon,
  SearchIcon,
  RadioIcon,
  RefreshCwIcon,
} from "lucide-react";
import type { Project, ProjectMember } from "../../../types.js";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import { Icon } from "../../ui/icon.js";
import { SegmentedControl } from "../../ui/segmented-control.js";
import { TextField } from "../../ui/text-field.js";
import { SourceLabel, sourceName } from "../../projects/source-label.js";
import { ModePicker } from "./session-settings.js";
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
  project,
  onClose,
  onStart,
  busy,
  error,
}: {
  project: Project;
  onClose: () => void;
  onStart: (input: Record<string, string | boolean>) => void;
  busy: boolean;
  error: string;
}) {
  const folders =
    project.sources?.filter(
      (s) => s.path && !s.removedAt && !s.mergedIntoSourceId,
    ) ?? [];
  const [source, setSource] = useState<Provider>("codex");
  const [folder, setFolder] = useState(folders[0]?.id);
  const [mode, changeMode] = useState("");
  const [integrations, include] = useState(false);
  const [title, setTitle] = useState("");
  return (
    <Modal
      title="New local session"
      onClose={onClose}
      closeDisabled={busy}
      error={error}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={busy || !title.trim()}
            onClick={() =>
              onStart({
                title: title.trim(),
                integrations,
                ...(mode ? { mode, confirmed: true } : {}),
                source,
                ...(folder ? { sourceId: folder } : {}),
              })
            }
          >
            {busy ? "Starting…" : "Start session"}
          </Button>
        </>
      }
    >
      <div className="live-form">
        <TextField
          label="Session name"
          maxLength={120}
          value={title}
          placeholder="What are you working on?"
          onChange={(e) => setTitle(e.target.value)}
        />
        <SegmentedControl
          label="Local agent"
          value={source}
          onChange={(value) => {
            setSource(value);
            changeMode("");
          }}
          options={providers.map((value) => ({
            value,
            label: <SourceLabel source={value} />,
          }))}
        />
        <strong>Session mode</strong>
        <ModePicker
          source={source}
          value={mode}
          onChange={changeMode}
          disabled={busy}
        />
        <label>
          <input
            type="checkbox"
            checked={integrations}
            onChange={(e) => include(e.target.checked)}
          />{" "}
          Enable trusted local skills and MCP tools
        </label>
        {integrations && (
          <p>
            Local integrations can run commands and access your accounts. If
            shared, teammates’ prompts can use them too. Enable only for a
            trusted workspace.
          </p>
        )}
        {folders.length > 1 && (
          <div
            className="live-folders"
            role="group"
            aria-label="Working folder"
          >
            {folders.map((f) => (
              <Button
                key={f.id}
                aria-pressed={folder === f.id}
                variant={folder === f.id ? "primary" : "secondary"}
                onClick={() => setFolder(f.id)}
              >
                {f.name}
              </Button>
            ))}
          </div>
        )}
        <p>
          Runs on this Mac in{" "}
          {folders.find((f) => f.id === folder)?.name ?? project.name}.{" "}
          {project.sharing?.session
            ? "Project settings also share sessions automatically."
            : "You decide when to share live."}
        </p>
      </div>
    </Modal>
  );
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
  const [selected, select] = useState<Selection>();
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
    () => live<Directory>(scope, "discover", { refresh: true }),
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
      select({ localId: result.localId });
      create(false);
      refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }
  const groups = new Map<string, React.ReactNode[]>();
  function item(
    group: string,
    key: string,
    title: string,
    source: Provider,
    detail: string,
    active: boolean,
    onClick: () => void,
  ) {
    if (
      ![title, detail, sourceName(source)]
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
        key={key}
        aria-current={active ? "true" : undefined}
        onClick={() => {
          setError("");
          onClick();
        }}
        disabled={busy}
      >
        <strong title={title}>{title}</strong>
        <span>
          <SourceLabel source={source} />
          <span>{detail}</span>
        </span>
      </button>,
    );
    groups.set(group, rows);
  }
  const opened = local.value?.open.filter((e) => e.running !== false) ?? [];
  for (const entry of opened)
    item(
      "On this Mac",
      entry.localId,
      entry.title,
      entry.source,
      entry.roomId ? "Sharing" : "Open",
      selected?.localId === entry.localId,
      () => select({ localId: entry.localId }),
    );
  for (const room of shared.value?.rooms ?? []) {
    if (["ended", "offline"].includes(room.state)) continue;
    if (opened.some((e) => e.roomId === room.roomId)) continue;
    item(
      "Team live",
      room.roomId,
      room.title,
      room.source,
      room.ownerName,
      selected?.roomId === room.roomId,
      () => select({ roomId: room.roomId }),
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
      "Active",
      false,
      () => void open("open", { resourceId: e.resourceId }),
    );
  }
  const newSession = () => {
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
          <strong>Live</strong>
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
          {local.value?.errors.length ? (
            <p>Some local sessions couldn’t be read. Refresh to try again.</p>
          ) : null}
          {shared.error && (
            <p title={shared.error}>
              Team Live is unavailable. You can still work locally.
            </p>
          )}
          {error && !creating && <p role="alert">{error}</p>}
          {connected && !local.value && !local.error && (
            <p role="status">Checking this Mac…</p>
          )}
          {!shared.value && !shared.error && (
            <p role="status">Checking team sessions…</p>
          )}
          {["On this Mac", "Team live"]
            .filter((group) => groups.has(group))
            .map((group) => (
              <React.Fragment key={group}>
                <h3>{group}</h3>
                {groups.get(group)}
              </React.Fragment>
            ))}
          {!groups.size && (shared.value || shared.error) && (
            <p>{query ? "No matching sessions." : "No running sessions."}</p>
          )}
        </div>
        <small className="live-project">{project.name} · Experimental</small>
      </aside>
      {selected ? (
        <Conversation
          key={selected.localId ?? selected.roomId}
          scope={scope}
          selected={selected}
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
              ? "Join a team conversation or open one on this Mac. You choose when to go live."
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
