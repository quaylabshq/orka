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
  FolderIcon,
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
import { effortLabel, ModelPicker } from "./model-picker.js";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import type { Provider } from "./session.js";
import { modes, modeDescription } from "./session-settings.js";
import { prepareImages, validImages } from "./images.js";
import {
  PromptField,
  useReferences,
  promptText,
  matches,
  insertReference,
  ReferenceLabel,
  type LiveCatalog,
} from "./live-references.js";
export type { LiveCatalog } from "./live-references.js";
import "./live-controls.css";

export type Timeline = {
  model: string;
  modelName?: string;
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
  const running = !ended && rows.some((row) => row.status === "running");
  const failed = rows.filter((row) => row.status === "failed").length;
  const shell = /shell|bash|command|exec_command/i;
  const commands = rows.every((row) => shell.test(row.name));
  return (
    <details className="session-calls session-group">
      <summary>
        {running ? (
          <LoaderCircle className="session-spin" size={15} />
        ) : commands ? (
          <Terminal size={15} />
        ) : (
          <Wrench size={15} />
        )}
        {commands
          ? running
            ? "Running commands"
            : "Ran commands"
          : running
            ? "Using tools"
            : "Used tools"}
        {rows.length > 1 && <span>· {rows.length} total</span>}
        {failed > 0 && <strong>· {failed} failed</strong>}
        <ChevronRight size={14} />
      </summary>
      <div className="session-steps">
        {rows.map((call) => {
          const state =
            ended && call.status === "running" ? "interrupted" : call.status;
          const command = shell.test(call.name);
          const Symbol = command
            ? Terminal
            : /search|grep/i.test(call.name)
              ? Search
              : /read|file/i.test(call.name)
                ? FileText
                : /edit|write/i.test(call.name)
                  ? Pencil
                  : Wrench;
          const preview = call.input.split("\n")[0];
          return (
            <details key={call.id} className="session-call" data-state={state}>
              <summary>
                <Symbol size={15} />
                <span>
                  {command
                    ? state === "running"
                      ? "Running"
                      : "Ran"
                    : call.name}{" "}
                  {preview}
                </span>
                {state === "running" ? (
                  <LoaderCircle
                    className="session-spin"
                    size={14}
                    aria-label="Running"
                  />
                ) : state !== "completed" ? (
                  <strong>
                    <CircleAlert size={14} />
                    {state}
                  </strong>
                ) : null}
                <ChevronRight size={14} />
              </summary>
              <div className="session-result">
                <div>{call.name}</div>
                <pre>
                  {[
                    call.input && (command ? "$ " : "") + call.input,
                    call.output,
                  ]
                    .filter(Boolean)
                    .join("\n\n") ||
                    (state === "running"
                      ? "Waiting for output…"
                      : "No output shared.")}
                </pre>
                <div>
                  {state === "completed" ? (
                    <>
                      <Check size={14} /> Success
                    </>
                  ) : (
                    state
                  )}
                </div>
              </div>
            </details>
          );
        })}
      </div>
    </details>
  );
}

export function PromptImages({
  images,
  remove,
}: {
  images?: string[];
  remove?: (index: number) => void;
}) {
  const [preview, open] = useState<string>();
  if (!validImages(images) || !images.length) return null;
  return (
    <div className="session-images">
      {images.map((src, index) => (
        <div
          key={
            src + images.slice(0, index).filter((item) => item === src).length
          }
        >
          <button
            type="button"
            onClick={(event) => {
              event.currentTarget.focus({ preventScroll: true });
              open(src);
            }}
            aria-label={`Preview image ${index + 1}`}
          >
            <img src={src} alt="" />
          </button>
          {remove && (
            <button
              type="button"
              onClick={() => remove(index)}
              aria-label={`Remove image ${index + 1}`}
            >
              <X size={12} />
            </button>
          )}
        </div>
      ))}
      {preview && (
        <Modal
          size="wide"
          className="live-preview"
          title="Image preview"
          onClose={() => open(undefined)}
        >
          <img
            className="session-preview"
            src={preview}
            alt="Prompt attachment"
          />
        </Modal>
      )}
    </div>
  );
}

type RowProps = {
  images?: string[];
  steerReason?: string;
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
  images,
  steerReason,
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
      <PromptImages images={images} />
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
      {(steer || steerReason) && (
        <button disabled={busy || !steer} title={steerReason} onClick={steer}>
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
  source: Provider;
  images: string[];
  allowImages: boolean;
  peer?: boolean;
  pendingDelivery?: boolean;
  deliveryBlocked?: boolean;
  nativeQueue?: {
    paused: boolean;
    open: () => void;
    cancel?: () => void;
  };
  reading: boolean;
  readFiles: (preparing: boolean) => void;
  setImages: (images: string[]) => void;
  steerReason?: string;
  text: string;
  write: (text: string) => void;
  send: (text: string, immediate?: boolean) => Promise<boolean>;
  working: boolean;
  editLast?: () => void;
  discard?: () => void;
  busy: boolean;
  field: RefObject<HTMLTextAreaElement | null>;
  label: string;
  action: string;
  placeholder: string;
  folder?: string;
  permission?: string;
  timeline?: Timeline;
  contextCatalog?: LiveCatalog;
  files: string[];
  edit?: ReactNode;
  stop?: () => void;
  options?: (section: "model" | "skills" | "connectors") => Promise<Options>;
  configure?: (setting: Setting, value: string) => Promise<boolean>;
};
const names = {
  files: "Project files",
  skills: "Skills",
  connectors: "MCP tools",
};
const max = 16384;
export function Composer({
  source,
  images,
  allowImages,
  peer,
  pendingDelivery,
  deliveryBlocked,
  nativeQueue,
  reading,
  readFiles,
  setImages,
  steerReason,
  text,
  write,
  send,
  working,
  editLast,
  discard,
  field,
  busy,
  action,
  label,
  placeholder,
  edit,
  folder,
  permission,
  timeline,
  contextCatalog,
  stop,
  files,
  options,
  configure,
}: Props) {
  const [menu, setMenu] = useState<Menu>();
  const [catalog, setCatalog] = useState<Options>();
  const [failedMenu, failure] = useState<"model" | "skills" | "connectors">();
  const generation = useRef(0);
  const [loading, load] = useState(false);
  const pendingRead = useRef<AbortController | null>(null);
  useEffect(
    () => () => {
      pendingRead.current?.abort();
      readFiles(false);
    },
    [readFiles],
  );
  const [warning, warn] = useState("");
  const [query, search] = useState("");
  const [limit, setLimit] = useState(100);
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
  const entries = useReferences(
    contextCatalog,
    files,
    catalog?.skills ?? timeline?.skills,
    catalog?.connectors ?? timeline?.connectors,
    source === "claude" ? "/" : "$",
  );
  const content = [promptText(text, entries), ...attached.map((a) => a.text)]
    .filter(Boolean)
    .join("\n\n");
  const payload =
    !content.trim() && images.length ? "Review the attached images." : content;
  const full = payload.length > max;
  const disabled = busy || loading || reading;
  const canStop = !!stop && !edit;
  function close() {
    generation.current++;
    load(false);
    setMenu(undefined);
    search("");
    setLimit(100);
    ask("");
    failure(undefined);
  }
  useDismiss(form, !!menu, close);
  async function open(value: Menu, retry = false) {
    close();
    if ((menu === value && !retry) || reading) return;
    setMenu(value);
    warn("");
    if (
      !options ||
      (contextCatalog && value !== "model") ||
      value === "permission" ||
      value === "add" ||
      value === "files"
    )
      return;
    const request = generation.current;
    load(true);
    try {
      const result = await options(value);
      if (request === generation.current) setCatalog(result);
    } catch {
      if (request === generation.current) failure(value);
    } finally {
      if (request === generation.current) load(false);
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
    if (!batch.length || disabled || pendingRead.current) return;
    const request = new AbortController();
    pendingRead.current = request;
    readFiles(true);
    try {
      const photos = Array.from(batch).filter((f) =>
        f.type.startsWith("image/"),
      );
      const documents = Array.from(batch).filter(
        (f) => !f.type.startsWith("image/"),
      );
      if (photos.length && !allowImages)
        throw new Error(
          peer
            ? "Send images from the original session."
            : "This session can only receive text here.",
        );
      if (
        documents.length > 8 ||
        documents.reduce((n, f) => n + f.size, 0) > 65536
      )
        throw new Error("Choose up to eight small text files.");
      const items = await Promise.all(
        documents.map(async (file) => {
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
      const added = await prepareImages(photos, images);
      if (request.signal.aborted) return;
      if (added.length) setImages([...images, ...added]);
      if (items.length) add(items);
      else {
        warn("");
        field.current?.focus();
      }
    } catch (e) {
      warn(
        e instanceof TypeError
          ? "Choose UTF-8 text files."
          : String(e).replace(/^Error: /, ""),
      );
    } finally {
      pendingRead.current = null;
      if (!request.signal.aborted) readFiles(false);
    }
  }
  async function deliver(immediate: boolean) {
    if (
      !payload.trim() ||
      disabled ||
      full ||
      deliveryBlocked ||
      (immediate && steerReason)
    )
      return;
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
  const filtered = menu ? matches(entries, query, menu, limit + 1) : [];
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
        <PromptImages
          images={images}
          remove={
            disabled
              ? undefined
              : (i) => setImages(images.filter((_, j) => i !== j))
          }
        />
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
        <PromptField
          entries={entries}
          field={field}
          write={write}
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
          value={text}
          rows={2}
          placeholder={placeholder}
          readOnly={busy}
          maxLength={max}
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
              if (!e.repeat) void deliver(modifier && working && !edit);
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
          {options && (
            <>
              {" "}
              <button
                type="button"
                className="session-permission"
                data-full={/full access|bypass/i.test(access)}
                title={permission}
                aria-expanded={menu === "permission"}
                onClick={() => void open("permission")}
              >
                <span>{access}</span>
              </button>
              <button
                type="button"
                className="session-model"
                title="Model and reasoning"
                aria-expanded={menu === "model"}
                onClick={() => void open("model")}
              >
                <b>
                  {timeline?.modelName ||
                    model?.name ||
                    timeline?.model ||
                    "Default model"}
                </b>
                {timeline?.effort && (
                  <span>{effortLabel(timeline.effort)}</span>
                )}
              </button>
            </>
          )}
          {canStop && (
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
          )}
          {(!canStop || payload.trim()) && (
            <button
              className="session-send"
              type="submit"
              title={action}
              aria-label={action}
              disabled={disabled || full || deliveryBlocked || !payload.trim()}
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
                  {allowImages ? "Attach files or images" : "Attach files"}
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
                  Attachments go to the agent and are visible to people in this
                  live session.
                </small>
              </>
            ) : loading ? (
              <small role="status">Loading options…</small>
            ) : failedMenu === menu ? (
              <>
                <small role="alert">
                  Couldn’t load{" "}
                  {menu === "model" ? "models" : names[menu].toLowerCase()} from
                  the local agent.
                </small>
                <button type="button" onClick={() => void open(menu, true)}>
                  Try again
                </button>
              </>
            ) : menu === "permission" ? (
              <>
                <strong>Session mode</strong>
                <small>{permission || access}</small>
                {options &&
                  (confirm && configure ? (
                    <>
                      <small>
                        Change this session to {confirm}?{" "}
                        {modeDescription(confirm, source)} This changes the mode
                        for everyone in this session.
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
                    modes(source).map((mode) => (
                      <button
                        type="button"
                        key={mode}
                        onClick={() => ask(mode)}
                        title={modeDescription(mode, source)}
                        disabled={busy || !configure || mode === access}
                      >
                        {mode}
                        {mode === access && <Check size={14} />}
                      </button>
                    ))
                  ))}
                {!configure && (
                  <small>
                    {options
                      ? "Finish the turn and review any pending requests before changing the mode."
                      : "The owner manages the mode on their Mac."}
                  </small>
                )}
              </>
            ) : menu === "model" ? (
              <>
                <ModelPicker
                  models={catalog?.models ?? []}
                  current={model}
                  effort={timeline?.effort}
                  disabled={busy || !configure}
                  choose={choose}
                />
                {!configure && (
                  <small>
                    Wait for this turn to finish before changing models.
                  </small>
                )}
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
                  onChange={(e) => {
                    search(e.target.value);
                    setLimit(100);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") e.preventDefault();
                  }}
                />
                {filtered.slice(0, limit).map((item) => (
                  <button
                    type="button"
                    key={item.name}
                    title={item.description || item.name}
                    onClick={() => {
                      if (item.kind === "files")
                        add([{ name: item.name, text: item.token }]);
                      else {
                        insertReference({ field, write }, item.token);
                        close();
                      }
                    }}
                  >
                    <ReferenceLabel item={item} />
                  </button>
                ))}
                {filtered.length > limit && (
                  <button type="button" onClick={() => setLimit(limit + 100)}>
                    Show more
                  </button>
                )}
                {!filtered.length && (
                  <small>
                    {query
                      ? "No matches."
                      : menu === "files"
                        ? "No project files available."
                        : "No available " +
                          names[menu].toLowerCase() +
                          " in this session."}
                  </small>
                )}
                <button type="button" onClick={() => browse(menu)}>
                  <Paperclip size={14} />
                  {menu === "files"
                    ? allowImages
                      ? "Choose a text file or image"
                      : "Choose a text file"
                    : menu === "skills"
                      ? "Attach SKILL.md"
                      : "Attach MCP result"}
                </button>
              </>
            )}
          </div>
        )}
      </form>
      {nativeQueue ? (
        <div className="session-foot" role="status">
          {nativeQueue.paused
            ? pendingDelivery
              ? "Queue paused. Start the message in the original session."
              : "After Stop, start queued messages in the original session."
            : pendingDelivery
              ? "Queued in the original session. Delivery can take a few seconds."
              : "Review requests and change settings in the original session."}
          {nativeQueue.paused && (
            <Button size="sm" disabled={busy} onClick={nativeQueue.open}>
              Open original
            </Button>
          )}
          {pendingDelivery && nativeQueue.cancel && (
            <Button size="sm" disabled={busy} onClick={nativeQueue.cancel}>
              Cancel message
            </Button>
          )}
        </div>
      ) : peer ? (
        <div className="session-foot" role="status">
          {pendingDelivery
            ? "Waiting for delivery. Check the original session for a request."
            : "Text only · Review requests and change settings in the original session."}
        </div>
      ) : (
        folder && (
          <div className="session-foot">
            <FolderIcon size={13} />
            <span>{folder}</span>
          </div>
        )
      )}
    </>
  );
}
