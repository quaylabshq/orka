import { createRequestId } from "../../lib/request-id.js";
import {
  CheckIcon,
  CopyIcon,
  MessagesSquareIcon,
  ShieldAlertIcon,
} from "lucide-react";
import React, { useEffect, useId, useRef, useState } from "react";
import type {
  HandoffSessionSelection,
  LocalHandoffSelection,
  Project,
  ProjectResource,
  SessionSnapshotDownload,
} from "../../types.js";
import { Button } from "../ui/button.js";
import { Path } from "../ui/choice.js";
import { Icon } from "../ui/icon.js";
import { Modal } from "../ui/modal.js";
import { invoke } from "../platform/product-command.js";
import { readsToolCalls } from "../projects/source-label.js";
import {
  consumerHandoffNotice,
  isConsumer,
} from "../access/knowledge-roles.js";
import { fileSize } from "./share-dialog.js";
import { Switch } from "../ui/switch.js";
import { TextField } from "../ui/text-field.js";
import "./browser-handoff-dialog.css";

const NOTE_LIMIT = 500;
const MEMORY_LIMIT = 50;
const SKILL_LIMIT = 50;
const SNAPSHOT_CHANGED =
  "The session or a selected memory changed. Reopen the handoff to review it again.";
const SKILL_SNAPSHOT_CHANGED =
  "The session or a selected memory or skill changed. Reopen the handoff to review it again.";
const SECRET_PREFIX = "HANDOFF_SECRET:";

export interface HandoffCandidateMemory {
  version: string;
  id: string;
  slug: string;
  title: string;
  scope: "local" | "shared";
  preselected: boolean;
  byteSize: number;
  redactionCount: number;
}

export interface HandoffCandidateSkill {
  id: string;
  version: string;
  title: string;
  scope: "local" | "shared";
  sourceLabel?: string;
}

export interface HandoffCandidates {
  sessionSnapshot: (SessionSnapshotDownload | LocalHandoffSelection) & {
    title: string;
  };
  session: {
    id: string;
    title: string;
    source: string;
    messageCount: number;
    toolCallCount: number;
  };
  memories: HandoffCandidateMemory[];
  skills?: HandoffCandidateSkill[];
}

export interface CreateHandoffReceipt {
  id: string;
  url: string;
  createdAt: string;
  expiresAt: string;
  requestId: string;
  redactionCount: number;
  messageCount: number;
  toolCallCount: number;
  memoryCount: number;
  skillCount?: number;
}

export function handoffSourceLabel(source?: string | null) {
  switch (source) {
    case "claude":
      return "Claude Code";
    case "codex":
      return "Codex";
    case "pi":
      return "Pi";
    case "opencode":
      return "OpenCode";
    case "antigravity":
      return "Antigravity";
    default:
      return source?.trim() || "Session";
  }
}

export function formatHandoffDate(iso?: string | null) {
  if (!iso) return null;
  const parsed = Date.parse(iso);
  if (!Number.isFinite(parsed)) return null;
  return new Intl.DateTimeFormat(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  }).format(new Date(parsed));
}

function countLabel(count: number, singular: string, plural: string) {
  return `${count} ${count === 1 ? singular : plural}`;
}

function AttachmentList({
  legend,
  meta,
  items,
  selected,
  limit,
  noun,
  disabled,
  onToggle,
  onSelectAll,
  onClear,
}: {
  legend: string;
  meta?: string;
  items: { id: string; title: string; hint: string; label?: string }[];
  selected: ReadonlySet<string>;
  limit: number;
  noun: [string, string];
  disabled: boolean;
  onToggle: (id: string) => void;
  onSelectAll: () => void;
  onClear: () => void;
}) {
  const full = selected.size >= limit;
  return (
    <fieldset
      className="th-choice browser-handoff-attachments"
      aria-label={legend}
    >
      <legend className="th-choice__legend">
        {legend}
        <span className="th-choice__legend-meta">
          {selected.size} of {items.length} selected
          {meta && ` · ${meta}`}
        </span>
      </legend>
      <div
        className={
          items.length > 5
            ? "th-choice__options th-choice__options--scroll"
            : "th-choice__options"
        }
        role="group"
        aria-label={`${legend} to attach`}
      >
        {items.map((item) => {
          const checked = selected.has(item.id);
          const rowDisabled = disabled || (!checked && full);
          return (
            <label
              key={item.id}
              className="th-choice__item"
              data-disabled={rowDisabled || undefined}
            >
              <input
                className="th-choice__input"
                type="checkbox"
                checked={checked}
                disabled={rowDisabled}
                aria-label={item.label}
                onChange={() => onToggle(item.id)}
              />
              <span className="th-choice__text">
                <span className="th-choice__title" title={item.title}>
                  {item.title}
                </span>
                <span className="th-choice__hint">{item.hint}</span>
              </span>
            </label>
          );
        })}
      </div>
      <div className="browser-handoff-bulk">
        <Button
          size="sm"
          variant="tertiary"
          disabled={disabled || selected.size >= Math.min(items.length, limit)}
          onClick={onSelectAll}
        >
          {items.length > limit ? `Select up to ${limit}` : "Select all"}
        </Button>
        <Button
          size="sm"
          variant="tertiary"
          disabled={disabled || selected.size === 0}
          onClick={onClear}
        >
          Clear
        </Button>
        {items.length > limit && (
          <span className="browser-handoff-status">
            {full
              ? `${limit} ${noun[1]} selected. Uncheck one to choose another.`
              : `Choose up to ${limit} ${noun[1]} per link.`}
          </span>
        )}
      </div>
    </fieldset>
  );
}

function selectAttachments(
  current: string[],
  candidates: { id: string }[],
  limit: number,
) {
  const remaining = candidates.filter(({ id }) => !current.includes(id));
  return [
    ...current,
    ...remaining.slice(0, limit - current.length).map(({ id }) => id),
  ];
}

function validateReceiptUrl(
  raw: unknown,
  linkOrigin: string | null,
  projectHandoffId: string | null,
): string {
  const invalid = "The Thencee service returned an unexpected handoff link.";
  if (typeof raw !== "string" || !raw || !linkOrigin) throw new Error(invalid);
  let url: URL;
  let expected: URL;
  try {
    url = new URL(raw);
    expected = new URL(linkOrigin);
  } catch {
    throw new Error(invalid);
  }
  if (url.protocol !== "https:" && url.protocol !== "http:")
    throw new Error(invalid);
  const validPath =
    projectHandoffId === null
      ? /^\/handoff\/[a-f0-9]{64}$/.test(url.pathname)
      : /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(
          projectHandoffId,
        ) && url.pathname === `/handoff/${projectHandoffId}`;
  if (
    url.origin !== expected.origin ||
    !validPath ||
    url.username ||
    url.password ||
    url.search ||
    url.hash
  )
    throw new Error(invalid);
  return url.href;
}

const DEFAULT_SECRET_MESSAGE =
  "Thencee found a secret it couldn’t remove from this handoff, so nothing was sent.";

function parseHandoffFailure(failure: unknown): {
  kind: "secret" | "general";
  message: string;
  preserveRequestId: boolean;
} {
  const objectFailure =
    failure && typeof failure === "object"
      ? (failure as {
          message?: unknown;
          kind?: unknown;
          preserveRequestId?: unknown;
        })
      : null;
  const raw = (
    typeof objectFailure?.message === "string"
      ? objectFailure.message
      : failure instanceof Error
        ? failure.message
        : String(failure)
  ).trim();
  const isSecret =
    objectFailure?.kind === "secret" || raw.startsWith(SECRET_PREFIX);
  const cleanMessage = raw.startsWith(SECRET_PREFIX)
    ? raw.slice(SECRET_PREFIX.length).trim()
    : raw;
  if (isSecret) {
    return {
      kind: "secret",
      message: cleanMessage || DEFAULT_SECRET_MESSAGE,
      preserveRequestId: false,
    };
  }
  if (typeof objectFailure?.preserveRequestId === "boolean") {
    return {
      kind: "general",
      message: cleanMessage || "Couldn’t create handoff link.",
      preserveRequestId: objectFailure.preserveRequestId,
    };
  }
  const terminal =
    /^(400|404|409|413|422):/.test(raw) ||
    /^Invalid\b/.test(raw) ||
    raw.includes("This request ID was already used") ||
    raw.includes("Use a new request ID") ||
    raw.includes("doesn’t support browser handoffs") ||
    raw.includes("doesn't support browser handoffs") ||
    raw.includes("Handoff unavailable") ||
    /too large for your (?:Thencee|Orka) service/.test(raw) ||
    raw.includes("too large to send") ||
    raw.includes("exceeds payload size limit") ||
    raw.includes("no longer available") ||
    raw.includes("Account or service changed") ||
    raw.includes("Session not found") ||
    raw.includes("no readable conversation") ||
    raw.includes("Choose a session to hand off") ||
    raw.includes("Keep the handoff note to ") ||
    raw.includes("Browser handoffs support Claude Code") ||
    raw.includes("rejected this handoff") ||
    raw.includes("Nothing was shared");
  return {
    kind: "general",
    message: cleanMessage || "Couldn’t create handoff link.",
    preserveRequestId: !terminal,
  };
}

export function BrowserHandoffDialog({
  resource,
  sessionSelection,
  accountId,
  serviceOrigin,
  linkOrigin,
  supportsSkills = false,
  project,
  stale,
  onConversationStale,
  onClose,
  onCloseAutoFocus,
}: {
  resource: ProjectResource;
  sessionSelection?: HandoffSessionSelection;
  accountId: string | null;
  serviceOrigin?: string;
  linkOrigin: string | null;
  supportsSkills?: boolean;
  project?: Pick<Project, "id" | "name" | "knowledgeRole">;
  stale: boolean;
  onConversationStale?: (resourceId: string) => void;
  onClose: () => void;
  onCloseAutoFocus?: (event: Event) => void;
}) {
  const [initialScope] = useState(() => ({ accountId, serviceOrigin }));
  const scopeChanged =
    !accountId ||
    !serviceOrigin ||
    accountId !== initialScope.accountId ||
    serviceOrigin !== initialScope.serviceOrigin;

  const [candidates, setCandidates] = useState<HandoffCandidates | null>(null);
  const [loading, setLoading] = useState(!(stale || scopeChanged));
  const [snapshotChanged, setSnapshotChanged] = useState("");
  const [loadError, setLoadError] = useState("");
  const [loadAttempt, setLoadAttempt] = useState(0);

  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [selectedSkillIds, setSelectedSkillIds] = useState<string[]>([]);
  const [handoffNote, setHandoffNote] = useState("");
  const [includeToolCalls, setIncludeToolCalls] = useState(false);
  const [audience, setAudience] = useState<
    "unlisted" | { projectId: string } | null
  >(null);
  const [refusedProject, setRefusedProject] = useState(false);

  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<{
    kind: "secret" | "general";
    message: string;
  } | null>(null);
  const [receipt, setReceipt] = useState<
    (CreateHandoffReceipt & { projectName: string | null }) | null
  >(null);
  const [copyStatus, setCopyStatus] = useState("");
  const [receiptError, setReceiptError] = useState("");

  const showReceipt = Boolean(receipt && !scopeChanged);
  const showStale =
    !showReceipt &&
    (scopeChanged || Boolean(snapshotChanged) || (stale && !submitting));

  const activeRef = useRef(true);
  const scopeRef = useRef({ accountId, serviceOrigin });
  scopeRef.current = { accountId, serviceOrigin };
  const pendingRequestRef = useRef<{
    signature: string;
    requestId: string;
  } | null>(null);
  const copyButtonRef = useRef<HTMLButtonElement>(null);
  const secretAlertRef = useRef<HTMLDivElement>(null);
  const projectAlertRef = useRef<HTMLParagraphElement>(null);
  const toolsSwitchId = useId();
  const toolsHintId = useId();
  const toolsTitleId = useId();
  const audienceId = useId();
  const unlistedHintId = useId();
  const projectHintId = useId();

  useEffect(() => {
    activeRef.current = true;
    return () => {
      activeRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (receipt && !scopeChanged) copyButtonRef.current?.focus();
  }, [receipt, scopeChanged]);

  useEffect(() => {
    if (
      submitError?.kind === "secret" &&
      typeof secretAlertRef.current?.scrollIntoView === "function"
    ) {
      secretAlertRef.current.scrollIntoView({ block: "nearest" });
    }
  }, [submitError]);

  useEffect(() => {
    if (showStale || !accountId || !serviceOrigin) {
      setLoading(false);
      return;
    }
    let canceled = false;
    setLoading(true);
    setLoadError("");
    setSubmitError(null);
    pendingRequestRef.current = null;
    void invoke<HandoffCandidates>("handoff_candidates", {
      sessionId: resource.resourceId,
      sessionSnapshot: sessionSelection,
      accountId,
      serviceOrigin,
      ...(supportsSkills && { includeSkills: true }),
    })
      .then((result) => {
        if (canceled || !activeRef.current) return;
        setCandidates(result);
        setSelectedIds([]);
        setSelectedSkillIds([]);
        setIncludeToolCalls(false);
        setAudience(null);
        pendingRequestRef.current = null;
      })
      .catch((failure: unknown) => {
        if (canceled || !activeRef.current) return;
        setCandidates(null);
        const { message } = parseHandoffFailure(failure);
        if (
          message === SNAPSHOT_CHANGED ||
          message === SKILL_SNAPSHOT_CHANGED
        ) {
          if (message === SNAPSHOT_CHANGED && !sessionSelection?.conflictId)
            onConversationStale?.(resource.resourceId);
          setSnapshotChanged(message);
        } else setLoadError(message);
      })
      .finally(() => {
        if (!canceled && activeRef.current) setLoading(false);
      });
    return () => {
      canceled = true;
    };
  }, [
    loadAttempt,
    resource.resourceId,
    sessionSelection,
    accountId,
    serviceOrigin,
    showStale,
    supportsSkills,
    onConversationStale,
  ]);

  const memories = candidates?.memories ?? [];
  const selectedSet = new Set(selectedIds);
  const selectedMemories = memories.filter((memory) =>
    selectedSet.has(memory.id),
  );
  const orderedMemoryIds = selectedMemories.map((memory) => memory.id);
  const skills = supportsSkills ? (candidates?.skills ?? []) : [];
  const selectedSkillSet = new Set(selectedSkillIds);
  const selectedSkills = skills.filter((skill) =>
    selectedSkillSet.has(skill.id),
  );
  const trimmedNote = handoffNote.trim();
  const noteChars = Array.from(trimmedNote).length;
  const noteTooLong = noteChars > NOTE_LIMIT;
  const hasMessages = (candidates?.session.messageCount ?? 0) > 0;
  const hasTools = (candidates?.session.toolCallCount ?? 0) > 0;
  const effectiveIncludeTools = hasTools && includeToolCalls;
  const projectChosen = audience !== null && audience !== "unlisted";
  const projectChanged = projectChosen && audience.projectId !== project?.id;
  const projectNotice = projectChanged
    ? "This project is no longer available. Reopen the handoff to review access."
    : isConsumer(project) || refusedProject
      ? consumerHandoffNotice
      : null;
  const canCreate =
    !submitting &&
    !loading &&
    !showStale &&
    hasMessages &&
    !noteTooLong &&
    (audience === "unlisted" || (projectChosen && !projectNotice));
  const selectionSignature = JSON.stringify([
    resource.resourceId,
    orderedMemoryIds,
    trimmedNote,
    effectiveIncludeTools,
    selectedSkills.map(({ id, version }) => [id, version]),
    audience,
  ]);

  useEffect(() => {
    if (!submitting && projectChosen && projectNotice)
      projectAlertRef.current?.focus();
  }, [submitting, projectChosen, projectNotice]);

  const toggleMemory = (id: string) => {
    setSubmitError(null);
    setSelectedIds((current) => {
      if (current.includes(id)) return current.filter((item) => item !== id);
      return current.length < MEMORY_LIMIT ? [...current, id] : current;
    });
  };

  const selectAllMemories = () => {
    setSubmitError(null);
    setSelectedIds((current) =>
      selectAttachments(current, memories, MEMORY_LIMIT),
    );
  };

  const clearMemories = () => {
    setSubmitError(null);
    setSelectedIds([]);
  };

  const toggleSkill = (id: string) => {
    setSubmitError(null);
    setSelectedSkillIds((current) => {
      if (current.includes(id)) return current.filter((item) => item !== id);
      return current.length < SKILL_LIMIT ? [...current, id] : current;
    });
  };

  const selectAllSkills = () => {
    setSubmitError(null);
    setSelectedSkillIds((current) =>
      selectAttachments(current, skills, SKILL_LIMIT),
    );
  };

  const clearSkills = () => {
    setSubmitError(null);
    setSelectedSkillIds([]);
  };

  const submit = async () => {
    if (!canCreate || !candidates || !accountId || !serviceOrigin) return;
    const requestId =
      pendingRequestRef.current?.signature === selectionSignature
        ? pendingRequestRef.current.requestId
        : createRequestId();
    pendingRequestRef.current = { signature: selectionSignature, requestId };
    const startedAccount = accountId;
    const startedService = serviceOrigin;
    setSubmitting(true);
    setSubmitError(null);
    try {
      const result = await invoke<CreateHandoffReceipt>("create_handoff", {
        input: {
          sessionId: resource.resourceId,
          sessionSnapshot: candidates.sessionSnapshot,
          memoryIds: orderedMemoryIds,
          memoryVersions: Object.fromEntries(
            selectedMemories.map((memory) => [memory.id, memory.version]),
          ),
          handoffNote: trimmedNote || null,
          includeToolCalls: effectiveIncludeTools,
          ...(projectChosen && { projectId: audience.projectId }),
          ...(selectedSkills.length > 0 && {
            skillVersions: Object.fromEntries(
              selectedSkills.map((skill) => [skill.id, skill.version]),
            ),
          }),
          requestId,
          accountId: startedAccount,
          serviceOrigin: startedService,
        },
      });
      if (
        !activeRef.current ||
        scopeRef.current.accountId !== startedAccount ||
        scopeRef.current.serviceOrigin !== startedService
      )
        return;
      let validatedUrl: string;
      try {
        validatedUrl = validateReceiptUrl(
          result?.url,
          linkOrigin,
          projectChosen ? (result?.id ?? "") : null,
        );
      } catch (error) {
        throw {
          kind: "general",
          message:
            error instanceof Error
              ? error.message
              : "The Thencee service returned an unexpected handoff link.",
          preserveRequestId: true,
        };
      }
      pendingRequestRef.current = null;
      setReceipt({
        ...result,
        url: validatedUrl,
        projectName: projectChosen ? project?.name || "this project" : null,
      });
      setCopyStatus("");
      setReceiptError("");
    } catch (failure: unknown) {
      if (
        !activeRef.current ||
        scopeRef.current.accountId !== startedAccount ||
        scopeRef.current.serviceOrigin !== startedService
      )
        return;
      const parsed = parseHandoffFailure(failure);
      if (
        parsed.message === SNAPSHOT_CHANGED ||
        parsed.message === SKILL_SNAPSHOT_CHANGED
      ) {
        pendingRequestRef.current = null;
        if (
          parsed.message === SNAPSHOT_CHANGED &&
          !candidates.sessionSnapshot.conflictId
        )
          onConversationStale?.(resource.resourceId);
        setSnapshotChanged(parsed.message);
        return;
      }
      if (!parsed.preserveRequestId) {
        pendingRequestRef.current = null;
      }
      if (projectChosen && parsed.message === consumerHandoffNotice) {
        setRefusedProject(true);
        return;
      }
      setSubmitError({ kind: parsed.kind, message: parsed.message });
    } finally {
      if (activeRef.current) setSubmitting(false);
    }
  };

  const copyLink = async () => {
    if (!receipt || scopeChanged) return;
    try {
      await navigator.clipboard.writeText(receipt.url);
      setCopyStatus("Link copied.");
      setReceiptError("");
    } catch {
      setCopyStatus("");
      setReceiptError(
        "Couldn’t copy the link. Select it and copy it manually.",
      );
    }
  };

  const sessionTitle = candidates?.session.title || resource.title;
  const source = candidates?.session.source ?? resource.source;
  const sessionSource = handoffSourceLabel(source);
  const localHandoff = Boolean(sessionSelection?.localContentRevision);
  const toolCallsRead = !localHandoff && readsToolCalls(resource.source);
  const expiresLabel = formatHandoffDate(receipt?.expiresAt);
  const subjectMeta = candidates
    ? `${sessionSource} · ${countLabel(candidates.session.messageCount, "message", "messages")}`
    : sessionSource;
  const receiptIncludes =
    receipt &&
    [
      countLabel(receipt.messageCount, "message", "messages"),
      receipt.toolCallCount > 0 &&
        countLabel(receipt.toolCallCount, "tool call", "tool calls"),
      receipt.memoryCount > 0 &&
        countLabel(receipt.memoryCount, "memory", "memories"),
      supportsSkills &&
        (receipt.skillCount ?? 0) > 0 &&
        countLabel(receipt.skillCount ?? 0, "skill", "skills"),
    ]
      .filter(Boolean)
      .join(", ");

  const footer = showReceipt ? (
    <>
      <div className="ui-modal-aside">
        <Button
          size="sm"
          variant="tertiary"
          onClick={() => {
            if (!receipt) return;
            setReceiptError("");
            void invoke("open_web_link", { url: receipt.url }).catch(() =>
              setReceiptError(
                "Couldn’t open your browser. Copy the link to open it manually.",
              ),
            );
          }}
        >
          Preview in browser
        </Button>
      </div>
      <Button size="sm" variant="tertiary" onClick={onClose}>
        Close
      </Button>
      <Button
        ref={copyButtonRef}
        size="sm"
        variant="primary"
        onClick={() => void copyLink()}
      >
        <Icon icon={copyStatus ? CheckIcon : CopyIcon} size="sm" />
        Copy link
      </Button>
    </>
  ) : showStale ? (
    <Button
      size="sm"
      variant="tertiary"
      disabled={submitting}
      onClick={onClose}
    >
      Close
    </Button>
  ) : loadError && !candidates ? (
    <>
      <Button size="sm" variant="tertiary" onClick={onClose}>
        Cancel
      </Button>
      <Button
        size="sm"
        variant="primary"
        onClick={() => setLoadAttempt((value) => value + 1)}
      >
        Try again
      </Button>
    </>
  ) : (
    <>
      <Button
        size="sm"
        variant="tertiary"
        disabled={submitting}
        onClick={onClose}
      >
        Cancel
      </Button>
      <Button
        size="sm"
        variant="primary"
        disabled={!canCreate}
        aria-busy={submitting || undefined}
        onClick={() => void submit()}
      >
        {submitError && !submitting ? "Try again" : "Create link"}
      </Button>
    </>
  );

  return (
    <Modal
      title={showReceipt ? "Link ready" : "Share link"}
      subject={{
        icon: MessagesSquareIcon,
        name: sessionTitle,
        meta: subjectMeta,
      }}
      className="browser-handoff-dialog"
      closeDisabled={submitting}
      error={
        showReceipt
          ? receiptError || undefined
          : !showStale && submitError?.kind === "general"
            ? submitError.message
            : undefined
      }
      progress={
        showReceipt
          ? copyStatus ||
            (receipt?.projectName
              ? undefined
              : "Copy this link now. Thencee can’t show it again.")
          : submitting
            ? "Creating link…"
            : undefined
      }
      fullWidthError
      footer={footer}
      onClose={() => {
        if (!submitting) onClose();
      }}
      onEscapeKeyDown={(event) => {
        if (submitting) event.preventDefault();
      }}
      onCloseAutoFocus={onCloseAutoFocus}
    >
      {showReceipt && receipt ? (
        <dl className="th-dl th-dl--plain" aria-label="Link details">
          <div>
            <dt className="th-dl__term">Link</dt>
            <dd className="th-dl__value">
              <Path value={receipt.url} keep={16} />
            </dd>
          </div>
          <div>
            <dt className="th-dl__term">Visible to</dt>
            <dd className="th-dl__value">
              {receipt.projectName ? "Team" : "Anyone with the link"}
            </dd>
          </div>
          <div>
            <dt className="th-dl__term">Includes</dt>
            <dd className="th-dl__value">{receiptIncludes}</dd>
          </div>
          <div>
            <dt className="th-dl__term">Redacted</dt>
            <dd className="th-dl__value">
              {receipt.redactionCount > 0
                ? countLabel(receipt.redactionCount, "secret", "secrets")
                : "Nothing"}
            </dd>
          </div>
          <div>
            <dt className="th-dl__term">Expires</dt>
            <dd className="th-dl__value">{expiresLabel ?? "In 7 days"}</dd>
          </div>
        </dl>
      ) : showStale ? (
        <p className="browser-handoff-alert" role="alert">
          {scopeChanged
            ? "Account or service changed. Open Share link again."
            : snapshotChanged
              ? sessionSelection && snapshotChanged === SNAPSHOT_CHANGED
                ? "The content changed. Reopen the session to review it before sharing."
                : snapshotChanged
              : "This session is no longer available. Close this dialog to continue."}
        </p>
      ) : loading ? (
        <div className="browser-handoff-loading" aria-busy="true">
          <p className="browser-handoff-status" role="status">
            Loading link options…
          </p>
          <div className="browser-handoff-skeleton" aria-hidden="true">
            <span />
            <span />
            <span />
          </div>
        </div>
      ) : loadError ? (
        <p className="browser-handoff-alert" role="alert">
          {loadError}
        </p>
      ) : candidates ? (
        <div className="browser-handoff-form">
          {!hasMessages && (
            <p className="browser-handoff-alert" role="alert">
              This session has no readable conversation to share.
            </p>
          )}
          <TextField
            label="Note (optional)"
            placeholder="What should the next person focus on?"
            value={handoffNote}
            disabled={submitting}
            hint={
              handoffNote.length > 0 && !noteTooLong
                ? `${noteChars} / ${NOTE_LIMIT} characters`
                : undefined
            }
            error={
              noteTooLong
                ? `Keep the note to ${NOTE_LIMIT} characters or fewer.`
                : undefined
            }
            onChange={(event) => {
              setSubmitError(null);
              setHandoffNote(event.currentTarget.value);
            }}
          />

          <fieldset className="th-choice">
            <legend className="th-choice__legend">
              <span id={audienceId}>Visible to</span>
              <span className="th-choice__legend-meta">Expires in 7 days</span>
            </legend>
            <div
              className="th-choice__options"
              role="radiogroup"
              aria-labelledby={audienceId}
              aria-required="true"
            >
              {(project || projectChosen) && (
                <label className="th-choice__item">
                  <input
                    className="th-choice__input"
                    type="radio"
                    name={projectNotice ? undefined : audienceId}
                    checked={projectChosen}
                    disabled={submitting || !!projectNotice}
                    aria-labelledby={`${audienceId}-project`}
                    aria-describedby={projectHintId}
                    onChange={() => {
                      if (!project) return;
                      setSubmitError(null);
                      setAudience({ projectId: project.id });
                    }}
                  />
                  <span className="th-choice__text">
                    <span
                      className="th-choice__title"
                      id={`${audienceId}-project`}
                      title={project?.name}
                    >
                      Team
                    </span>
                    {!projectNotice && (
                      <span className="th-choice__hint" id={projectHintId}>
                        Sign-in required
                      </span>
                    )}
                  </span>
                </label>
              )}
              <label className="th-choice__item">
                <input
                  className="th-choice__input"
                  type="radio"
                  name={audienceId}
                  checked={audience === "unlisted"}
                  disabled={submitting}
                  aria-labelledby={`${audienceId}-unlisted`}
                  aria-describedby={unlistedHintId}
                  onChange={() => {
                    setSubmitError(null);
                    setAudience("unlisted");
                  }}
                />
                <span className="th-choice__text">
                  <span
                    className="th-choice__title"
                    id={`${audienceId}-unlisted`}
                  >
                    Anyone with the link
                  </span>
                  <span className="th-choice__hint" id={unlistedHintId}>
                    No sign-in required
                  </span>
                </span>
              </label>
            </div>
            {projectNotice && (
              <p
                className="browser-handoff-notice"
                id={projectHintId}
                role={projectChosen ? "alert" : undefined}
                tabIndex={-1}
                ref={projectAlertRef}
              >
                {projectNotice}
              </p>
            )}
          </fieldset>

          <div className="th-choice__options">
            <label
              className="th-choice__item th-choice__item--wrap"
              htmlFor={toolsSwitchId}
            >
              <span className="th-choice__text">
                <span className="th-choice__title" id={toolsTitleId}>
                  Include tool calls
                </span>
                <span className="th-choice__hint" id={toolsHintId}>
                  {hasTools
                    ? `${candidates.session.toolCallCount} available. Inputs and outputs are redacted and trimmed.`
                    : localHandoff
                      ? "This link includes conversation text only."
                      : toolCallsRead
                        ? "This session has no tool calls."
                        : `Links don’t include tool calls from ${sessionSource} sessions.`}
                </span>
              </span>
              <Switch
                id={toolsSwitchId}
                checked={effectiveIncludeTools}
                disabled={submitting || !hasTools}
                aria-labelledby={toolsTitleId}
                aria-describedby={toolsHintId}
                onChange={(event) => {
                  setSubmitError(null);
                  setIncludeToolCalls(event.currentTarget.checked);
                }}
              />
            </label>
          </div>

          {memories.length > 0 && (
            <AttachmentList
              legend="Memories"
              items={memories.map((memory) => ({
                id: memory.id,
                title: memory.title,
                hint: [
                  memory.scope === "shared" ? "Shared" : "Local",
                  fileSize(memory.byteSize),
                  memory.redactionCount > 0 &&
                    `${countLabel(memory.redactionCount, "secret", "secrets")} redacted`,
                ]
                  .filter(Boolean)
                  .join(" · "),
              }))}
              selected={selectedSet}
              limit={MEMORY_LIMIT}
              noun={["memory", "memories"]}
              disabled={submitting}
              onToggle={toggleMemory}
              onSelectAll={selectAllMemories}
              onClear={clearMemories}
            />
          )}
          {skills.length > 0 && (
            <AttachmentList
              legend="Skills"
              meta={
                selectedSkills.length > 0 ? "Redacted text in ZIP" : undefined
              }
              items={skills.map((skill) => {
                const scope = skill.scope === "shared" ? "Shared" : "Local";
                return {
                  id: skill.id,
                  title: skill.title,
                  hint: [skill.sourceLabel, scope].filter(Boolean).join(" · "),
                  label: skill.sourceLabel
                    ? `${skill.title}, ${skill.sourceLabel}, ${scope}`
                    : undefined,
                };
              })}
              selected={selectedSkillSet}
              limit={SKILL_LIMIT}
              noun={["skill", "skills"]}
              disabled={submitting}
              onToggle={toggleSkill}
              onSelectAll={selectAllSkills}
              onClear={clearSkills}
            />
          )}

          {submitError?.kind === "secret" && (
            <div
              ref={secretAlertRef}
              className="browser-handoff-alert browser-handoff-alert--secret"
              role="alert"
            >
              <Icon icon={ShieldAlertIcon} size="sm" />
              <div>
                <strong>A secret blocked this link</strong>
                <p>{submitError.message}</p>
                <p>
                  {trimmedNote ||
                  selectedSkills.length ||
                  selectedMemories.length ||
                  effectiveIncludeTools
                    ? "Check your selections for sensitive information, then try again."
                    : "Review the conversation for sensitive information before sharing."}
                </p>
              </div>
            </div>
          )}
        </div>
      ) : null}
    </Modal>
  );
}
