import React, { useContext, useEffect, useId, useRef, useState } from "react";
import {
  ArrowLeftIcon,
  ChevronDownIcon,
  FileTextIcon,
  PanelRightCloseIcon,
  PanelRightIcon,
} from "lucide-react";
import { Button } from "../ui/button.js";
import { IconButton } from "../ui/icon-button.js";
import { Icon } from "../ui/icon.js";
import { ActionPopover } from "../library/resource-actions.js";
import {
  DetailBackContext,
  detailPanelOpen,
  type DetailOption,
} from "./detail-option.js";
import type { DetailLayoutProps } from "./detail-layout.js";

const WIDE_WIDTH = 1080;
const words = (text: string | null | undefined) =>
  (text ?? "").replace(/\s+/g, " ").trim().toLowerCase();

/** Marks the document's first heading when it repeats the item's title, so the title shows once. */
function useTitleOnce(
  body: React.RefObject<HTMLDivElement | null>,
  title: string,
) {
  useEffect(() => {
    const root = body.current;
    if (!root) return;
    const sync = () => {
      for (const article of root.querySelectorAll(".markdown-content")) {
        const first = article.firstElementChild;
        if (
          first?.tagName === "H1" &&
          words(first.textContent) === words(title)
        )
          first.setAttribute("data-repeats-title", "");
      }
    };
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(root, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [body, title]);
}

export function DetailOptionLayout({
  option,
  layout,
  label,
  infoLabel,
  className,
  file,
  title,
  status,
  titleBadge,
  summary,
  meta,
  facts,
  accessRequest,
  note,
  infoActions,
  primaryActions,
  context,
  toolbar,
  toolbarForced,
  toolbarUnavailable,
  files,
  readerRef,
  bodyClassName = "detail-document",
  children,
  overlay,
}: DetailLayoutProps & { option: DetailOption }) {
  const back = useContext(DetailBackContext);
  const infoHeadingId = useId();
  const filesHeadingId = useId();
  const bodyRef = useRef<HTMLDivElement>(null);
  useTitleOnce(bodyRef, title);
  const narrow = layout.width > 0 && layout.width < WIDE_WIDTH;
  const [panelChoice, setPanelChoice] = useState<boolean | null>(
    detailPanelOpen || null,
  );
  const panelShown =
    option === "a" || (option === "b" ? (panelChoice ?? !narrow) : !narrow);

  const backButton = back && (
    <Button
      size="sm"
      variant="tertiary"
      className="dopt-back"
      onClick={back.onBack}
    >
      <Icon icon={ArrowLeftIcon} /> {back.label}
    </Button>
  );
  const heading = (
    <div className="dopt-heading">
      <div className="dopt-title-row">
        <h2 className="detail-title">{title}</h2>
        {titleBadge}
        {status && <div className="dopt-pills">{status}</div>}
      </div>
      {summary}
    </div>
  );
  const factList = (
    <dl className="detail-facts">
      {facts.map((fact) => (
        <div className="detail-fact" key={fact.label}>
          <dt>
            {fact.icon && (
              <Icon icon={fact.icon} size="sm" variant="tertiary" />
            )}
            {fact.label}
          </dt>
          <dd>{fact.value}</dd>
        </div>
      ))}
    </dl>
  );
  const actions = (primaryActions || accessRequest) && (
    <div className="dopt-actions">
      {primaryActions}
      {accessRequest}
    </div>
  );
  const fileList = files && <ul className="detail-file-list">{files.rows}</ul>;
  const filePicker = files && (
    <ActionPopover
      label="Files"
      align="start"
      className="detail-files-popover"
      trigger={
        <Button
          size="sm"
          variant="secondary"
          className="dopt-file-picker"
          aria-label={`Files, ${files.count}. Showing ${file ?? ""}`}
        >
          <Icon icon={FileTextIcon} />
          <span className="dopt-file-picker-name">{file}</span>
          <span className="dopt-file-picker-count">{files.count}</span>
          <Icon icon={ChevronDownIcon} />
        </Button>
      }
    >
      {fileList}
    </ActionPopover>
  );
  const toolbarRow = (start: React.ReactNode, end?: React.ReactNode) =>
    (start || end) && (
      <div
        className="detail-toolbar"
        data-forced-markdown={toolbarForced || undefined}
        data-unavailable={toolbarUnavailable || undefined}
      >
        <div className="detail-toolbar-start">{start}</div>
        {end && <div className="detail-toolbar-end">{end}</div>}
      </div>
    );
  const body = (
    <div className={bodyClassName} ref={bodyRef}>
      {children}
    </div>
  );
  const panel = (content: React.ReactNode) => (
    <aside
      className="detail-rail dopt-panel"
      aria-label={`${label} information`}
    >
      <section className="dopt-card" aria-labelledby={infoHeadingId}>
        {content}
      </section>
    </aside>
  );
  const panelHeading = (end?: React.ReactNode) => (
    <div className="dopt-card-head">
      <h2 id={infoHeadingId} className="detail-card-label">
        {infoLabel ?? `${label} info`}
      </h2>
      {end}
    </div>
  );
  const filesSection = files && (
    <section className="dopt-files" aria-labelledby={filesHeadingId}>
      <h3 id={filesHeadingId} className="dopt-files-heading">
        Files <span className="detail-files-count">{files.count}</span>
      </h3>
      {fileList}
    </section>
  );

  let reader: React.ReactNode;
  let aside: React.ReactNode = null;
  if (option === "a") {
    reader = (
      <>
        {backButton}
        {heading}
        {context}
        {toolbarRow(toolbar)}
        {body}
      </>
    );
    aside = panel(
      <>
        {panelHeading(infoActions)}
        {actions}
        {factList}
        {note}
        {filesSection}
      </>,
    );
  } else if (option === "b") {
    const toggle = (
      <IconButton
        icon={panelShown ? PanelRightCloseIcon : PanelRightIcon}
        size="sm"
        variant="tertiary"
        aria-label={
          panelShown
            ? `Hide ${label.toLowerCase()} info`
            : `Show ${label.toLowerCase()} info`
        }
        aria-expanded={panelShown}
        onClick={() => setPanelChoice(!panelShown)}
      />
    );
    reader = (
      <>
        <div className="dopt-bar">
          {backButton}
          <div className="dopt-bar-end">
            {actions}
            {infoActions}
            {toggle}
          </div>
        </div>
        {heading}
        {context}
        {toolbarRow(
          (filePicker || toolbar) && (
            <div className="dopt-toolbar-group">
              {filePicker}
              {toolbar}
            </div>
          ),
        )}
        {body}
      </>
    );
    if (panelShown)
      aside = panel(
        <>
          {panelHeading()}
          {factList}
          {note}
        </>,
      );
  } else {
    reader = (
      <>
        {backButton}
        {heading}
        {narrow && (
          <>
            <p className="detail-meta">{meta}</p>
            <div className="dopt-actions-row">
              {actions}
              {infoActions}
            </div>
            {note && <div className="detail-compact-notes">{note}</div>}
          </>
        )}
        {context}
        <div className="dopt-body" data-files={files ? "" : undefined}>
          {files && (
            <nav className="dopt-filenav" aria-labelledby={filesHeadingId}>
              <h3 id={filesHeadingId} className="dopt-files-heading">
                Files <span className="detail-files-count">{files.count}</span>
              </h3>
              {fileList}
            </nav>
          )}
          <div className="dopt-doc">
            {toolbarRow(toolbar)}
            {body}
          </div>
        </div>
      </>
    );
    if (!narrow)
      aside = panel(
        <>
          {panelHeading(infoActions)}
          {factList}
          {note}
          {actions}
        </>,
      );
  }

  return (
    <section
      ref={layout.ref}
      className={`resource-detail ${className} detail-layout dopt dopt--${option}`}
      data-layout={narrow ? "narrow" : "wide"}
      data-panel={aside ? "shown" : "hidden"}
      aria-label={`${label} details`}
    >
      <div className="detail-reader" ref={readerRef}>
        {reader}
      </div>
      {aside}
      {overlay}
    </section>
  );
}
