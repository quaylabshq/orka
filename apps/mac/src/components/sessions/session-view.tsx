import { UserIcon } from "lucide-react";
import React, {
  memo,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import Markdown from "react-markdown";
import { markdownRemarkPlugins } from "../reader/markdown-blocks.js";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Button } from "../ui/button.js";
import { Icon } from "../ui/icon.js";
import { SourceLabel, sourceName } from "../projects/source-label.js";
import { markdownComponents } from "../reader/resource-content.js";
import { useSessionMessages } from "./use-session-messages.js";
import type {
  ResourceSource,
  SessionMessage,
  SessionSnapshotDownload,
} from "../../types.js";
import {
  DetailLayout,
  type DetailLayoutProps,
} from "../reader/detail-layout.js";
import { LoadingRegion } from "../ui/loading-region.js";
import { ReaderState } from "../skills/skill-state.js";

const sampleMessages: SessionMessage[] = [
  {
    index: 0,
    role: "user",
    text: "Review the current project and suggest the next steps.",
  },
  {
    index: 1,
    role: "assistant",
    text: "I’ll check the existing approach and the decisions behind it.\n\nThen I’ll work through the relevant changes and verify the result.",
  },
  {
    index: 2,
    role: "user",
    text: "Keep the existing behavior and project context in mind.",
  },
];

export type SessionViewMode = "conversation" | "transcript";

const SessionTurn = memo(function SessionTurn({
  message,
  raw,
  source,
}: {
  message: SessionMessage;
  raw: boolean;
  source: ResourceSource;
}) {
  const user = message.role === "user";
  const speaker = user ? "You" : sourceName(source);
  return (
    <article
      className={
        user
          ? "session-turn session-turn--user"
          : "session-turn session-turn--assistant"
      }
      aria-label={speaker}
    >
      <div className="session-turn-speaker">
        {user ? (
          <>
            <Icon icon={UserIcon} size="sm" variant="primary" />
            <span>You</span>
          </>
        ) : (
          <SourceLabel source={source} />
        )}
      </div>
      <div className="session-turn-body">
        {raw ? (
          <pre className="content">{message.text}</pre>
        ) : (
          <div className="markdown-content">
            <Markdown
              remarkPlugins={markdownRemarkPlugins}
              components={markdownComponents}
            >
              {message.text}
            </Markdown>
          </div>
        )}
      </div>
    </article>
  );
});

export interface SessionViewProps {
  id: string;
  contentKey: string;
  refreshOnMount?: boolean;
  conflictId: string;
  source: ResourceSource;
  shell: Omit<DetailLayoutProps, "children" | "readerRef" | "bodyClassName">;
  mode: SessionViewMode;
  transcriptOnly: boolean;
  onConversationSnapshot?: (snapshot: SessionSnapshotDownload | null) => void;
  /** Show turns as literal text instead of rendered Markdown. */
  raw: boolean;
  transcript: (
    readerRef: React.RefObject<HTMLDivElement | null>,
  ) => React.ReactNode;
  offline: boolean;
}

export function SessionView({
  id,
  contentKey,
  refreshOnMount,
  conflictId,
  source,
  shell,
  mode,
  transcriptOnly,
  onConversationSnapshot,
  raw,
  transcript,
  offline,
}: SessionViewProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [scrollMargin, setScrollMargin] = useState(0);
  const session = useSessionMessages(
    id,
    conflictId,
    contentKey,
    refreshOnMount,
    !transcriptOnly,
  );
  const { messages, total, loading, error, removed, hasMore, loadMore, retry } =
    session;
  useLayoutEffect(() => {
    onConversationSnapshot?.(session.sessionSnapshot);
    return () => onConversationSnapshot?.(null);
  }, [onConversationSnapshot, session.sessionSnapshot]);
  const initialLoading = session.pending && !error;
  const conversation = mode === "conversation";
  const conversationPosition = useRef(0);
  useLayoutEffect(() => {
    conversationPosition.current = 0;
  }, [id, conflictId]);
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    if (!conversation || !scroller) return;
    scroller.scrollTop = conversationPosition.current;
    const save = () => {
      conversationPosition.current = scroller.scrollTop;
    };
    scroller.addEventListener("scroll", save, { passive: true });
    return () => scroller.removeEventListener("scroll", save);
  }, [conversation, id, conflictId]);
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    const list = listRef.current;
    if (!scroller || !list) return;
    const measure = () =>
      setScrollMargin(
        list.getBoundingClientRect().top -
          scroller.getBoundingClientRect().top +
          scroller.scrollTop,
      );
    measure();
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    });
    observer.observe(scroller);
    for (const child of Array.from(scroller.children))
      if (!child.contains(list)) observer.observe(child);
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [conversation, initialLoading]);
  const virtualizer = useVirtualizer({
    count: messages.length,
    enabled: conversation,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 160,
    overscan: 6,
    scrollMargin,
    useAnimationFrameWithResizeObserver: true,
    getItemKey: (index) => messages[index].index,
  });
  const items = virtualizer.getVirtualItems();
  const lastVisible = items[items.length - 1]?.index ?? -1;
  useEffect(() => {
    if (
      conversation &&
      hasMore &&
      !loading &&
      !error &&
      lastVisible >= messages.length - 5
    )
      loadMore();
  }, [
    conversation,
    hasMore,
    loading,
    error,
    lastVisible,
    messages.length,
    loadMore,
  ]);
  const retryButton = (
    <Button size="sm" variant="tertiary" onClick={retry}>
      Retry
    </Button>
  );
  return (
    <DetailLayout {...shell} readerRef={scrollRef} bodyClassName="session-body">
      {!conversation ? (
        transcript(scrollRef)
      ) : (
        <div
          className="session-conversation"
          aria-label="Conversation"
          aria-busy={loading}
        >
          {removed && (
            <ReaderState
              illustration="preview-unavailable"
              title="Removed in this version"
              message="This version removes the session from shared history."
            />
          )}
          {error && messages.length === 0 && (
            <ReaderState
              tone={offline ? "status" : "alert"}
              illustration={
                offline ? "file-unavailable-offline" : "preview-unavailable"
              }
              title={
                offline
                  ? "Conversation unavailable offline"
                  : "Couldn’t load this conversation"
              }
              message={offline ? "Reconnect and sync to load it." : undefined}
              action={retryButton}
            />
          )}
          {error && messages.length > 0 && (
            <p className="content-message" role="alert">
              {error} {retryButton}
            </p>
          )}
          {!error && !removed && total === 0 && (
            <ReaderState
              illustration="empty-markdown-body"
              title="No conversation messages"
              message="View the transcript for setup and tool records."
            />
          )}
          <LoadingRegion
            id={`session:${id}:${conflictId}`}
            label="Loading messages…"
            loading={initialLoading}
          >
            {initialLoading ? (
              <div>
                {sampleMessages.map((message) => (
                  <SessionTurn
                    key={message.index}
                    message={message}
                    raw={raw}
                    source={source}
                  />
                ))}
              </div>
            ) : (
              <div
                ref={listRef}
                className="session-turns"
                style={{ height: virtualizer.getTotalSize() }}
              >
                {items.map((item) => (
                  <div
                    key={item.key}
                    data-index={item.index}
                    ref={virtualizer.measureElement}
                    className="session-turn-slot"
                    style={{
                      transform: `translateY(${item.start - scrollMargin}px)`,
                    }}
                  >
                    <SessionTurn
                      message={messages[item.index]}
                      raw={raw}
                      source={source}
                    />
                  </div>
                ))}
              </div>
            )}
          </LoadingRegion>
          {!error && hasMore && (
            <div className="session-load-more">
              {loading ? (
                <span role="status">Loading messages…</span>
              ) : (
                <Button size="sm" variant="secondary" onClick={loadMore}>
                  Show more messages
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </DetailLayout>
  );
}
