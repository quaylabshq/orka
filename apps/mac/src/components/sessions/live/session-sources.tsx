import { useMemo, useState } from "react";
import {
  FileCode2,
  ArrowUpRight,
  ChevronRight,
  PanelRightIcon,
  XIcon,
} from "lucide-react";
import { ActionPopover } from "../../library/resource-actions.js";
import { IconButton } from "../../ui/icon-button.js";
import { Button } from "../../ui/button.js";
import { Sources } from "./annotations.js";
import type { Local, Message, Scope, Snapshot } from "./session.js";

type FileRow = { path: string; position: number; changes?: string[] };

export function useFileReferences(
  messages: Message[],
  evidence?: Snapshot["evidence"],
) {
  return useMemo(() => {
    const paths = new Set(messages.flatMap((m) => m.files ?? []));
    for (const item of evidence ?? []) {
      if (messages[item.position]) paths.add(item.path);
    }
    return [...paths];
  }, [messages, evidence]);
}

export function SessionSources({
  open,
  onOpenChange,
  onCloseAutoFocus,
  messages,
  files,
  citation,
  scope,
  snapshot,
  host,
  refresh,
  jump,
  ask,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCloseAutoFocus: (event: Event) => void;
  messages: Message[];
  files: string[];
  citation?: number;
  scope: Scope;
  snapshot?: Snapshot;
  host?: Local;
  refresh: () => void;
  jump: (position: number) => void;
  ask?: (text: string) => void;
}) {
  const evidence = snapshot?.evidence;
  const rows = useMemo(
    () => (open ? fileRows(messages, files, citation, evidence) : []),
    [open, messages, files, citation, evidence],
  );
  const changes = rows.filter((row) => row.changes?.length);
  const other = rows.filter((row) => !row.changes?.length);
  function renderFile(row: FileRow) {
    const { path, position } = row;
    return (
      <FileSource key={JSON.stringify([path, position])} {...row} jump={jump}>
        {snapshot &&
          (row.changes ||
            (host?.roomId && snapshot.room.state !== "ended")) && (
            <Sources
              scope={scope}
              snapshot={snapshot}
              path={path}
              position={position}
              host={host}
              refresh={refresh}
              ask={ask}
            />
          )}
      </FileSource>
    );
  }
  return (
    <ActionPopover
      label="Conversation sources"
      className="live-inspector"
      open={open}
      onOpenChange={onOpenChange}
      onCloseAutoFocus={onCloseAutoFocus}
      trigger={
        <IconButton
          icon={PanelRightIcon}
          size="sm"
          variant="tertiary"
          title="Sources"
          aria-label={files.length ? "Sources " + files.length : "Sources"}
        />
      }
    >
      <div className="live-inspector-head">
        <strong>
          {changes.length
            ? "Changes"
            : citation === undefined
              ? "Sources"
              : "Message sources"}
        </strong>
        <IconButton
          icon={XIcon}
          variant="tertiary"
          size="sm"
          aria-label="Close sources"
          onClick={() => onOpenChange(false)}
        />
      </div>
      {open && (
        <div className="live-inspector-list">
          {!rows.length && <p>No files referenced yet.</p>}
          {changes.map(renderFile)}
          {!!changes.length && !!other.length && (
            <div className="live-source-heading">
              {citation === undefined ? "Sources" : "Message sources"}
            </div>
          )}
          {other.map(renderFile)}
        </div>
      )}
    </ActionPopover>
  );
}

function fileRows(
  messages: Message[],
  files: string[],
  citation?: number,
  evidence?: Snapshot["evidence"],
): FileRow[] {
  const positions = new Map<string, number>();
  if (citation === undefined) {
    messages.forEach((m, position) =>
      m.files?.forEach((path) => {
        if (!positions.has(path)) positions.set(path, position);
      }),
    );
  }
  const shared = new Map<string, Map<number, string[]>>();
  for (const item of evidence ?? []) {
    if (
      !messages[item.position] ||
      (citation !== undefined && item.position !== citation)
    )
      continue;
    const turns = shared.get(item.path) ?? new Map<number, string[]>();
    const changes = turns.get(item.position) ?? [];
    if (item.kind === "diff") changes.push(item.text);
    turns.set(item.position, changes);
    shared.set(item.path, turns);
  }
  return files.flatMap<FileRow>((path) => {
    const turns = shared.get(path);
    if (turns)
      return Array.from(turns, ([position, changes]) => ({
        path,
        position,
        changes,
      }));
    const position = citation ?? positions.get(path);
    if (position === undefined || !messages[position]?.files?.includes(path))
      return [];
    return [{ path, position }];
  });
}

function FileSource({
  path,
  position,
  changes,
  jump,
  children,
}: FileRow & {
  jump: (position: number) => void;
  children: React.ReactNode;
}) {
  const [expanded, expand] = useState(false);
  const split = path.lastIndexOf("/");
  return (
    <div className="live-file">
      <div className="live-file-head">
        <button
          type="button"
          className="live-source"
          aria-label={path}
          title={path}
          onClick={() => jump(position)}
        >
          <FileCode2 size={16} />
          <b>{path.slice(split + 1)}</b>
          {split >= 0 && <span>{path.slice(0, split)}</span>}
          {changes?.length === 1 ? (
            <DiffCount text={changes[0]} />
          ) : (
            <ArrowUpRight size={14} />
          )}
        </button>
        {children && (
          <IconButton
            size="sm"
            variant="tertiary"
            icon={ChevronRight}
            aria-expanded={expanded}
            aria-label={
              (changes ? "Shared code for " : "Review and share code for ") +
              path
            }
            title={changes ? "Shared code" : "Review and share code"}
            onClick={() => expand(!expanded)}
          />
        )}
      </div>
      {expanded && (
        <div className="live-file-review">
          <Button size="sm" variant="tertiary" onClick={() => jump(position)}>
            Go to message {position + 1}
          </Button>
          {children}
        </div>
      )}
    </div>
  );
}

function DiffCount({ text }: { text: string }) {
  const added = text.match(/^\+(?!\+\+ )/gm)?.length ?? 0;
  const removed = text.match(/^-(?!-- )/gm)?.length ?? 0;
  if (!added && !removed) return null;
  return (
    <span className="live-diff-count" title="Lines in shared change">
      <span>+{added}</span> <span>−{removed}</span>
    </span>
  );
}
