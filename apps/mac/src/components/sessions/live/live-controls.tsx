import {
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import {
  ArrowUp,
  ArrowDown,
  Check,
  ChevronRight,
  CornerDownRight,
  Ellipsis,
  FileText,
  ListEnd,
  LockKeyhole,
  LoaderCircle,
  Paperclip,
  Pencil,
  Plus,
  Puzzle,
  Search,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  X,
  CircleAlert,
  Wrench,
} from "lucide-react";
import "./live-controls.css";

export type Timeline = {
  model: string;
  effort: string;
  skills?: string[];
  connectors?: string[];
  tools: {
    id: string;
    position: number;
    name: string;
    input: string;
    output: string;
    status: string;
  }[];
};
export type Options = {
  models: { id: string; name: string; efforts: string[] }[];
  permissions: string[];
  skills: string[];
  connectors: string[];
  integrations: boolean;
};
type Setting = "model" | "effort" | "permission";

export function ToolRows({
  timeline,
  position,
  ended = false,
}: {
  timeline?: Timeline;
  position?: number;
  ended?: boolean;
}) {
  const rows = timeline?.tools.filter(
    (t) => position === undefined || t.position === position,
  );
  if (!rows?.length) return null;
  return (
    <div className="session-calls">
      {rows.map((call) => {
        const state =
          ended && call.status === "running" ? "interrupted" : call.status;
        const Symbol = /shell|bash|command/i.test(call.name)
          ? Terminal
          : /search|grep/i.test(call.name)
            ? Search
            : /read|file/i.test(call.name)
              ? FileText
              : /edit|write/i.test(call.name)
                ? Pencil
                : Wrench;
        return (
          <details key={call.id} className="session-call" data-state={state}>
            <summary>
              <Symbol size={15} />
              <b>{call.name}</b>
              <span>{call.input.split("\n")[0]}</span>
              {state === "running" ? (
                <LoaderCircle
                  className="session-spin"
                  size={14}
                  aria-label="Running"
                />
              ) : state === "completed" ? (
                <Check size={14} aria-label="Completed" />
              ) : (
                <>
                  <CircleAlert size={14} />
                  {state}
                </>
              )}
              <ChevronRight size={14} />
            </summary>
            <pre>
              {[call.input, call.output].filter(Boolean).join("\n\n") ||
                (state === "running"
                  ? "Waiting for output…"
                  : "No output shared.")}
            </pre>
          </details>
        );
      })}
    </div>
  );
}

type RowProps = {
  text: string;
  author: string;
  status: ReactNode;
  busy: boolean;
  edit?: () => void;
  cancel?: () => void;
  steer?: () => void;
  steerLabel: string;
  move?: (direction: "up" | "down") => void;
  first: boolean;
  last: boolean;
  children?: ReactNode;
};
export function QueueLine({
  text,
  author,
  status,
  busy,
  edit,
  cancel,
  steer,
  steerLabel,
  move,
  first,
  last,
  children,
}: RowProps) {
  const [menu, show] = useState(false);
  const item = useRef<HTMLLIElement>(null);
  useDismiss(item, menu, () => show(false));
  return (
    <li className="session-line" ref={item}>
      <ListEnd size={15} />
      <button
        className="session-line-text"
        aria-label={(edit ? "Edit " : "View prompt ") + text}
        title={text}
        onClick={edit ?? (() => show(!menu))}
        disabled={!!edit && busy}
      >
        <span>{text}</span>
      </button>
      <small title={author}>
        {author}
        {status && <> · {status}</>}
      </small>
      {steer && (
        <button disabled={busy} onClick={steer}>
          <CornerDownRight size={15} />
          {steerLabel}
        </button>
      )}
      {cancel && (
        <button
          disabled={busy}
          onClick={cancel}
          aria-label="Cancel"
          title="Cancel"
        >
          <Trash2 size={15} />
        </button>
      )}
      <button
        title="Prompt options"
        aria-label="Prompt options"
        aria-expanded={menu}
        onClick={() => show(!menu)}
      >
        <Ellipsis size={16} />
      </button>
      {menu && (
        <div className="session-actions">
          <span>{text}</span>
          {edit && (
            <button
              disabled={busy}
              onClick={() => {
                show(false);
                edit();
              }}
            >
              <Pencil size={14} />
              Edit prompt
            </button>
          )}
          {move && (
            <>
              {!first && (
                <button
                  disabled={busy}
                  onClick={() => {
                    show(false);
                    move("up");
                  }}
                >
                  <ArrowUp size={14} />
                  Move up
                </button>
              )}
              {!last && (
                <button
                  disabled={busy}
                  onClick={() => {
                    show(false);
                    move("down");
                  }}
                >
                  <ArrowDown size={14} />
                  Move down
                </button>
              )}
            </>
          )}
        </div>
      )}
      {children}
    </li>
  );
}
function useDismiss(
  ref: RefObject<HTMLElement | null>,
  active: boolean,
  dismiss: () => void,
) {
  useEffect(() => {
    if (!active) return;
    function outside(event: PointerEvent) {
      if (!ref.current?.contains(event.target as Node)) dismiss();
    }
    function key(event: KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        dismiss();
      }
    }
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", key);
    };
  }, [ref, active, dismiss]);
}

type Attachment = { name: string; text: string };
type Menu = "add" | "files" | "skills" | "connectors" | "permission" | "model";
type Props = {
  text: string;
  write: (text: string) => void;
  send: (text: string, immediate?: boolean) => Promise<boolean>;
  working: boolean;
  editLast?: () => void;
  discard?: () => void;
  busy: boolean;
  stale?: boolean;
  field: RefObject<HTMLTextAreaElement | null>;
  label: string;
  action: string;
  placeholder: string;
  foot: ReactNode;
  permission?: string;
  timeline?: Timeline;
  files: string[];
  edit?: ReactNode;
  stop?: () => void;
  options?: () => Promise<Options>;
  configure?: (setting: Setting, value: string) => Promise<boolean>;
};
const effortLabel = (value: string) =>
  value === "xhigh"
    ? "Extra high"
    : value.charAt(0).toUpperCase() + value.slice(1);
const names = {
  files: "Project files",
  skills: "Skills",
  connectors: "MCP tools",
};
const max = 16384;
export function Composer({
  text,
  write,
  send,
  working,
  editLast,
  discard,
  field,
  busy,
  stale,
  action,
  label,
  placeholder,
  edit,
  foot,
  permission,
  timeline,
  stop,
  files,
  options,
  configure,
}: Props) {
  const [menu, setMenu] = useState<Menu>();
  const [catalog, setCatalog] = useState<Options>();
  const [loading, load] = useState(false);
  const [warning, warn] = useState("");
  const [query, search] = useState("");
  const [confirm, ask] = useState("");
  const [attachments, attach] = useState<Attachment[]>([]);
  const attached = edit ? [] : attachments;
  const form = useRef<HTMLFormElement>(null);
  const searchBox = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (!loading && menu) searchBox.current?.focus();
  }, [menu, loading]);
  const picker = useRef<HTMLInputElement>(null);
  const kind = useRef<"files" | "skills" | "connectors">("files");
  const model = catalog?.models.find((m) => m.id === timeline?.model);
  const access = permission?.split(" · ")[0] || "Local permissions";
  const payload = [text, ...attached.map((a) => a.text)]
    .filter(Boolean)
    .join("\n\n");
  const full = payload.length > max;
  const disabled = busy || loading;
  const canStop = !!stop && !payload.trim() && !edit;
  function close() {
    setMenu(undefined);
    search("");
    ask("");
  }
  useDismiss(form, !!menu, close);
  async function open(value: Menu) {
    close();
    if (menu === value) return;
    setMenu(value);
    warn("");
    if (
      options &&
      value !== "add" &&
      value !== "files" &&
      (!catalog || value === "connectors")
    ) {
      load(true);
      try {
        setCatalog(await options());
      } catch {
        warn(
          "Couldn’t load local session settings. Reopen this menu to retry.",
        );
      } finally {
        load(false);
      }
    }
  }
  async function choose(setting: Setting, value: string) {
    if (configure && (await configure(setting, value))) close();
  }
  function add(items: Attachment[]) {
    if (edit) {
      write([text, ...items.map((a) => a.text)].filter(Boolean).join("\n\n"));
    } else
      attach((old) => [
        ...old,
        ...items.filter((a) => !old.some((o) => o.text === a.text)),
      ]);
    close();
    warn("");
    field.current?.focus();
  }
  async function read(batch: FileList) {
    if (!batch.length || disabled) return;
    load(true);
    try {
      if (
        batch.length > 8 ||
        Array.from(batch).reduce((n, f) => n + f.size, 0) > 65536
      )
        throw new Error("Choose up to eight small text files.");
      const items = await Promise.all(
        Array.from(batch).map(async (file) => {
          if (/^\.env($|\.)|\.(key|pem|p12)$/i.test(file.name))
            throw new Error("Don’t attach credentials or environment files.");
          const content = new TextDecoder("utf-8", { fatal: true }).decode(
            await file.arrayBuffer(),
          );
          if (!content.trim() || content.includes("\0"))
            throw new Error("Choose a nonempty UTF-8 text file.");
          const name = file.name.replace(/[\r\n]/g, " ");
          const prefix =
            kind.current === "skills"
              ? "Skill"
              : kind.current === "connectors"
                ? "MCP result"
                : "File";
          return { name, text: "[" + prefix + " · " + name + "]\n" + content };
        }),
      );
      add(items);
    } catch (e) {
      warn(
        e instanceof TypeError
          ? "Choose UTF-8 text files."
          : String(e).replace(/^Error: /, ""),
      );
    } finally {
      load(false);
    }
  }
  async function deliver(immediate: boolean) {
    if (!payload.trim() || disabled || full) return;
    close();
    if (await send(payload, immediate)) {
      if (!edit) attach([]);
      warn("");
    }
  }
  function browse(type: typeof kind.current) {
    kind.current = type;
    picker.current?.click();
    close();
  }
  const found =
    menu === "files"
      ? files
      : menu === "skills"
        ? (catalog?.skills ?? timeline?.skills ?? [])
        : (catalog?.connectors ?? timeline?.connectors ?? []);
  const filtered = found.filter((f) =>
    f.toLowerCase().includes(query.trim().toLowerCase()),
  );
  return (
    <>
      <form
        className="session-editor"
        ref={form}
        onSubmit={(e) => {
          e.preventDefault();
          void deliver(false);
        }}
      >
        {edit && <div className="session-edit">{edit}</div>}
        {attached.length > 0 && (
          <div className="session-chips">
            {attached.map((a, i) => (
              <button
                type="button"
                key={a.text}
                title={a.text}
                aria-label={"Remove " + a.name}
                onClick={() => attach(attached.filter((_, j) => i !== j))}
              >
                <Paperclip size={13} />
                <span>{a.name}</span>
                <X size={13} />
              </button>
            ))}
          </div>
        )}
        {(warning || full) && (
          <div className="session-warning" role="alert">
            {full
              ? "Shorten your prompt or remove a file. The limit is 16,384 characters."
              : warning}
          </div>
        )}
        <input
          type="file"
          hidden
          multiple
          ref={picker}
          onChange={(e) => {
            const files = e.target.files;
            if (files) void read(files);
            e.target.value = "";
          }}
        />
        <textarea
          onDragOver={(e) => {
            if (e.dataTransfer.types.includes("Files")) e.preventDefault();
          }}
          onDrop={(e) => {
            if (e.dataTransfer.files.length) {
              e.preventDefault();
              kind.current = "files";
              void read(e.dataTransfer.files);
            }
          }}
          aria-label={label}
          title={
            working && !edit
              ? "Enter to queue · ⌘/Ctrl Enter to steer · Shift Enter for a new line"
              : "Enter to send · Shift Enter for a new line"
          }
          ref={field}
          value={text}
          rows={2}
          placeholder={placeholder}
          readOnly={busy}
          maxLength={max}
          onChange={(e) => write(e.target.value)}
          onPaste={(e) => {
            if (e.clipboardData.files.length) {
              e.preventDefault();
              kind.current = "files";
              void read(e.clipboardData.files);
            }
          }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            const modifier = e.metaKey || e.ctrlKey;
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              if (!stale && !e.repeat)
                void deliver(modifier && working && !edit);
            }
            if (disabled || menu) return;
            if (e.key === "Escape" && edit) {
              e.preventDefault();
              discard?.();
            }
            if (modifier && e.key.toLowerCase() === "u") {
              e.preventDefault();
              if (!e.repeat) browse("files");
            }
            if (
              e.key === "ArrowUp" &&
              !payload &&
              !edit &&
              editLast &&
              !modifier &&
              !e.shiftKey
            ) {
              e.preventDefault();
              editLast();
            }
            if (
              (e.key === "@" || e.key === "/") &&
              !menu &&
              !text.slice(0, e.currentTarget.selectionStart).split(/\s/).pop()
            ) {
              e.preventDefault();
              void open(e.key === "@" ? "files" : "skills");
            }
          }}
        />
        <div className="session-buttons">
          <button
            type="button"
            className="session-plus"
            aria-label="Attach files, skills or MCP tools"
            disabled={disabled}
            aria-expanded={menu === "add"}
            onClick={() => void open("add")}
          >
            <Plus size={20} />
          </button>
          <button
            type="button"
            className="session-permission"
            data-full={/full access|bypass/i.test(access)}
            title={permission}
            aria-expanded={menu === "permission"}
            onClick={() => void open("permission")}
          >
            <span>{access}</span>
            {!options && <LockKeyhole size={12} />}
          </button>
          <button
            type="button"
            className="session-model"
            title="Model and reasoning"
            aria-expanded={menu === "model"}
            onClick={() => void open("model")}
          >
            <b>{model?.name || timeline?.model || "Default model"}</b>
            {timeline?.effort && <span>{effortLabel(timeline.effort)}</span>}
          </button>
          {canStop ? (
            <button
              className="session-send"
              type="button"
              aria-label="Interrupt"
              title="Stop generating"
              disabled={disabled}
              onClick={stop}
            >
              <Square size={13} fill="currentColor" />
            </button>
          ) : (
            <button
              className="session-send"
              type="submit"
              title={action}
              aria-label={action}
              disabled={disabled || full || !payload.trim()}
            >
              {disabled ? (
                <LoaderCircle className="session-spin" size={16} />
              ) : (
                <ArrowUp size={20} />
              )}
            </button>
          )}
        </div>
        {menu && (
          <div className="session-pop" data-menu={menu}>
            {menu === "add" ? (
              <>
                <button type="button" onClick={() => browse("files")}>
                  <Paperclip size={16} />
                  Attach files
                </button>
                <button type="button" onClick={() => void open("files")}>
                  <FileText size={16} />
                  Project files <kbd>@</kbd>
                </button>
                <button type="button" onClick={() => void open("skills")}>
                  <Sparkles size={16} />
                  Skills <kbd>/</kbd>
                </button>
                <button type="button" onClick={() => void open("connectors")}>
                  <Puzzle size={16} />
                  MCP tools
                  <ChevronRight size={14} />
                </button>
                <small>
                  Attached text is included in the prompt and shared history.
                </small>
              </>
            ) : loading ? (
              <small role="status">Loading options…</small>
            ) : menu === "permission" ? (
              <>
                <strong>Local permissions</strong>
                <small>{permission || access}</small>
                {configure ? (
                  confirm ? (
                    <>
                      <small>
                        Change this session to {confirm}? This applies to
                        everyone prompting this session. Full access can run
                        commands outside the project without approval.
                      </small>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void choose("permission", confirm)}
                      >
                        Confirm change
                      </button>
                      <button type="button" onClick={() => ask("")}>
                        Cancel
                      </button>
                    </>
                  ) : (
                    catalog?.permissions.map((p) => (
                      <button
                        type="button"
                        key={p}
                        onClick={() => ask(p)}
                        disabled={busy || p === access}
                      >
                        {p}
                        {p === access && <Check size={14} />}
                      </button>
                    ))
                  )
                ) : (
                  <small>
                    {options
                      ? "Wait for this turn to finish before changing permissions."
                      : "The owner manages permissions on their Mac."}
                  </small>
                )}
              </>
            ) : menu === "model" ? (
              <>
                <strong>Model</strong>
                {catalog?.models.map((m) => (
                  <button
                    type="button"
                    key={m.id}
                    disabled={busy || !configure}
                    onClick={() => void choose("model", m.id)}
                  >
                    {m.name}
                    {m.id === timeline?.model && <Check size={15} />}
                  </button>
                ))}
                {!catalog?.models.length && (
                  <small>{timeline?.model || "Provider default"}</small>
                )}
                {!!model?.efforts.length && (
                  <>
                    <strong>Reasoning</strong>
                    {model.efforts.map((e) => (
                      <button
                        type="button"
                        disabled={busy || !configure}
                        key={e}
                        onClick={() => void choose("effort", e)}
                      >
                        {effortLabel(e)}
                        {timeline?.effort === e && <Check size={15} />}
                      </button>
                    ))}
                  </>
                )}
                <small>
                  {configure
                    ? "Changes apply to the next turn."
                    : options
                      ? "Wait for this turn to finish before changing models."
                      : "The owner manages the model on their Mac."}
                </small>
              </>
            ) : (
              <>
                <strong>{names[menu]}</strong>
                <input
                  type="search"
                  placeholder={"Find " + names[menu].toLowerCase()}
                  aria-label={"Find " + names[menu].toLowerCase()}
                  ref={searchBox}
                  value={query}
                  onChange={(e) => search(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") e.preventDefault();
                  }}
                />
                {filtered.map((name) => (
                  <button
                    type="button"
                    key={name}
                    onClick={() =>
                      add([
                        {
                          name,
                          text:
                            menu === "files"
                              ? "@" + name
                              : menu === "skills"
                                ? "Use the skill $" + name
                                : "Use MCP tool " + name,
                        },
                      ])
                    }
                  >
                    {name}
                  </button>
                ))}
                {!filtered.length && (
                  <small>
                    {query
                      ? "No matches."
                      : menu === "files"
                        ? "No files referenced yet."
                        : "No available " +
                          names[menu].toLowerCase() +
                          " in this session."}
                  </small>
                )}
                <button type="button" onClick={() => browse(menu)}>
                  <Paperclip size={14} />
                  {menu === "files"
                    ? "Choose a text file"
                    : menu === "skills"
                      ? "Attach SKILL.md"
                      : "Attach MCP result"}
                </button>
              </>
            )}
          </div>
        )}
      </form>
      <div className="session-foot">{foot}</div>
    </>
  );
}
