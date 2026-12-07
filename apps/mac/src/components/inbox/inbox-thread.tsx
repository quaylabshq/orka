import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { createRequestId } from "../../lib/request-id.js";
import { CollectionSkeleton } from "../library/collection-skeleton.js";
import { Button } from "../ui/button.js";
import { LoadingRegion } from "../ui/loading-region.js";
import { Textarea } from "../ui/textarea.js";
import { useToasts } from "../ui/toasts.js";
import { UpdatedTime } from "../ui/updated-time.js";
import {
  inboxAccessLost,
  useReplyToInboxMessage,
  type InboxAccount,
  type useInboxReplies,
} from "./use-inbox.js";

const REPLY_LIMIT = 8000;

function ReplyComposer({
  account,
  messageId,
  disabled,
}: {
  account: InboxAccount;
  messageId: string;
  disabled: boolean;
}) {
  const [draft, setDraft] = useState("");
  const [validation, setValidation] = useState<string>();
  const input = useRef<HTMLTextAreaElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const attempted = useRef<{ body: string; id: string } | null>(null);
  const submitting = useRef(false);
  const reply = useReplyToInboxMessage(account, messageId);
  const { notify } = useToasts();
  const body = draft.trim();
  const locked = disabled || reply.isPending;
  const sendError = reply.isError
    ? inboxAccessLost(reply.error)
      ? "This thread is no longer available."
      : "Couldn’t confirm your reply. Try sending it again."
    : undefined;

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!body || locked || submitting.current) return;
    if (Array.from(body).length > REPLY_LIMIT) {
      setValidation("Use at most 8,000 characters.");
      input.current?.focus();
      return;
    }
    if (attempted.current?.body !== body)
      attempted.current = { body, id: createRequestId() };
    submitting.current = true;
    try {
      await reply.mutateAsync(attempted.current);
      attempted.current = null;
      setDraft("");
      if (
        document.activeElement === document.body ||
        form.current?.contains(document.activeElement)
      ) {
        input.current?.focus();
      }
      notify({ title: "Reply sent" });
    } catch {
      // Keep the draft and reuse the same request ID when delivery is uncertain.
    } finally {
      submitting.current = false;
    }
  };

  return (
    <form
      ref={form}
      className="inbox-reply-form"
      onSubmit={(event) => void submit(event)}
    >
      <Textarea
        ref={input}
        label="Write a reply"
        value={draft}
        rows={3}
        readOnly={locked}
        error={validation ?? sendError}
        onChange={(event) => {
          setDraft(event.target.value);
          if (validation) setValidation(undefined);
          if (reply.isError) reply.reset();
        }}
      />
      <Button
        size="sm"
        variant="primary"
        type="submit"
        disabled={!body || locked}
      >
        {reply.isPending ? "Sending…" : "Send reply"}
      </Button>
    </form>
  );
}

export function InboxThread({
  account,
  messageId,
  replies,
}: {
  account: InboxAccount;
  messageId: string;
  replies: ReturnType<typeof useInboxReplies>;
}) {
  const heading = useId();
  const older = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLOListElement>(null);
  const restoreOlderFocus = useRef(false);
  useEffect(() => {
    if (replies.isFetchingNextPage || !restoreOlderFocus.current) return;
    restoreOlderFocus.current = false;
    if (document.activeElement === document.body)
      (older.current ?? list.current)?.focus({ preventScroll: true });
  }, [replies.isFetchingNextPage, replies.data, replies.error]);
  const entries = Array.from(
    new Map(
      replies.data?.pages.flatMap(({ items }) =>
        items.map((item) => [item.id, item] as const),
      ),
    ).values(),
  ).reverse();
  const now = new Date();

  return (
    <section className="inbox-thread" aria-labelledby={heading}>
      <h3 id={heading}>Replies</h3>
      {replies.isPending && (
        <LoadingRegion
          id={`${heading}-loading`}
          label="Loading replies"
          loading
          skeleton={<CollectionSkeleton />}
        >
          <div />
        </LoadingRegion>
      )}
      {replies.isError && (
        <p className="inbox-action-error" role="alert">
          Couldn’t load replies.
        </p>
      )}
      {!replies.isFetchingNextPage &&
        replies.isError &&
        !replies.isFetchNextPageError && (
          <Button
            size="sm"
            type="button"
            onClick={() => void replies.refetch()}
          >
            Try again
          </Button>
        )}
      {replies.hasNextPage && (
        <Button
          ref={older}
          size="sm"
          disabled={replies.isFetching}
          onClick={() => {
            restoreOlderFocus.current =
              document.activeElement === older.current;
            void replies.fetchNextPage();
          }}
        >
          {replies.isFetchingNextPage
            ? "Loading older replies…"
            : replies.isFetchNextPageError
              ? "Retry loading older replies"
              : "Load older replies"}
        </Button>
      )}
      {entries.length > 0 && (
        <ol
          ref={list}
          className="inbox-replies"
          aria-label="Replies"
          tabIndex={-1}
        >
          {entries.map((reply) => (
            <li className="inbox-thread-reply" key={reply.id}>
              <p className="inbox-reader-meta">
                <bdi>{reply.authorName}</bdi>
                <UpdatedTime value={reply.createdAt} now={now} label="Sent" />
              </p>
              <p className="inbox-reader-body">{reply.body}</p>
            </li>
          ))}
        </ol>
      )}
      <ReplyComposer
        account={account}
        messageId={messageId}
        disabled={!replies.data}
      />
    </section>
  );
}
