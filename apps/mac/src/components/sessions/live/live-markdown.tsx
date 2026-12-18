import { memo } from "react";
import Markdown, { type Components } from "react-markdown";
import {
  MarkdownPre,
  markdownRemarkPlugins,
} from "../../reader/markdown-blocks.js";
import { markdownComponents } from "../../reader/resource-content.js";
import "./live-markdown.css";

const components: Components = {
  ...markdownComponents,
  h1: "h3",
  h2: "h4",
  h3: "h5",
  h4: "h6",
  h5: "h6",
  pre: ({ children }) => <MarkdownPre diagrams={false}>{children}</MarkdownPre>,
};

const formattedLimit = 100_000;

export const LiveMarkdown = memo(function LiveMarkdown({
  text,
  streaming = false,
}: {
  text: string;
  streaming?: boolean;
}) {
  if (!text) return null;
  return (
    <div className="live-markdown markdown-content" aria-busy={streaming}>
      {text.length > formattedLimit ? (
        <div className="live-markdown-plain">{text}</div>
      ) : (
        <Markdown
          skipHtml
          remarkPlugins={markdownRemarkPlugins}
          components={components}
        >
          {text}
        </Markdown>
      )}
    </div>
  );
});
