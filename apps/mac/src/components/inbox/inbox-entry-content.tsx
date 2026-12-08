import { useState } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { LoadingRegion } from "../ui/loading-region.js";
import { Modal } from "../ui/modal.js";
import { WebLink } from "../ui/web-link.js";
import {
  useInboxImage,
  type InboxAccount,
  type InboxImage,
} from "./use-inbox.js";

const inboxMarkdown: Components = {
  a: WebLink,
  table: ({ children }) => (
    <div
      className="markdown-table"
      role="region"
      aria-label="Markdown table"
      // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Keyboard users must be able to scroll wide tables.
      tabIndex={0}
    >
      <table>{children}</table>
    </div>
  ),
  pre: ({ children }) => (
    // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Keyboard users must be able to scroll long code lines.
    <pre tabIndex={0}>{children}</pre>
  ),
  img: ({ src, alt }) => (
    <WebLink href={typeof src === "string" ? src : undefined}>
      {alt || "Linked image"}
    </WebLink>
  ),
};

function InboxAttachment({
  account,
  messageId,
  image,
}: {
  account: InboxAccount;
  messageId: string;
  image: InboxImage;
}) {
  const [fullSize, setFullSize] = useState(false);
  const [failedImage, setFailedImage] = useState<string>();
  const query = useInboxImage(account, messageId, image.id);
  const src = query.data;
  if (query.isError || (src && src === failedImage))
    return (
      <p className="inbox-image-status">Image unavailable: {image.name}</p>
    );
  if (!src)
    return (
      <LoadingRegion
        id={image.id}
        label={`Loading ${image.name}`}
        loading
        skeleton={
          <div
            className="collection-skeleton inbox-image-placeholder"
            aria-hidden="true"
          />
        }
      >
        <div />
      </LoadingRegion>
    );
  return (
    <>
      <button
        type="button"
        className="inbox-image-thumbnail"
        aria-label={`View full size: ${image.name}`}
        onClick={() => setFullSize(true)}
      >
        <img src={src} alt={image.name} onError={() => setFailedImage(src)} />
        <span>{image.name}</span>
      </button>
      {fullSize && (
        <Modal
          title={image.name}
          size="wide"
          onClose={() => setFullSize(false)}
        >
          <div
            className="inbox-image-full"
            role="region"
            aria-label="Full-size image"
            // oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Focus enables keyboard scrolling at full resolution.
            tabIndex={0}
          >
            <img src={src} alt={image.name} />
          </div>
        </Modal>
      )}
    </>
  );
}

export function InboxEntryContent({
  account,
  messageId,
  body,
  images,
  reply = false,
}: {
  account: InboxAccount;
  messageId: string;
  body: string;
  images?: InboxImage[];
  reply?: boolean;
}) {
  return (
    <>
      <div
        className={`markdown-content inbox-markdown ${reply ? "inbox-reply-body" : "inbox-reader-body"}`}
      >
        <Markdown remarkPlugins={[remarkGfm]} components={inboxMarkdown}>
          {body}
        </Markdown>
      </div>
      {Boolean(images?.length) && (
        <ul className="inbox-image-list" aria-label="Image attachments">
          {images?.map((image) => (
            <li key={image.id}>
              <InboxAttachment
                account={account}
                messageId={messageId}
                image={image}
              />
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
