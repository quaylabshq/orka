import React, { useState } from "react";
import { createRoot } from "react-dom/client";
import { MotionConfig } from "motion/react";
import {
  CopyIcon,
  FolderIcon,
  LockIcon,
  PencilIcon,
  ShareIcon,
  TrashIcon,
} from "lucide-react";
import {
  ToastProvider,
  ToastViewport,
  useToasts,
  type ToastInput,
} from "../../../apps/mac/src/components/ui/toasts.js";
import {
  Modal,
  type ModalSize,
} from "../../../apps/mac/src/components/ui/modal.js";
import { Button } from "../../../apps/mac/src/components/ui/button.js";
import {
  ItemContextMenu,
  ItemMenuButton,
  type ItemMenuAction,
} from "../../../apps/mac/src/components/ui/item-menu.js";
import {
  Badge,
  type BadgeTone,
} from "../../../apps/mac/src/components/ui/badge.js";
import { Banner } from "../../../apps/mac/src/components/ui/banner.js";
import { EmptyState } from "../../../apps/mac/src/components/ui/empty-state.js";
import { ActivityIndicator } from "../../../apps/mac/src/components/ui/activity-indicator.js";
import {
  LoadingProvider,
  LoadingRegion,
} from "../../../apps/mac/src/components/ui/loading-region.js";
import "../../../apps/mac/src/style.css";

const noop = () => undefined;
const actions: ItemMenuAction[] = [
  { id: "rename", label: "Rename…", icon: PencilIcon, onSelect: noop },
  { id: "copy", label: "Copy link", icon: CopyIcon, onSelect: noop },
  {
    id: "move",
    label: "Move to",
    icon: FolderIcon,
    onSelect: noop,
    children: [
      { id: "a", label: "Design", icon: FolderIcon, onSelect: noop },
      { id: "b", label: "Research", icon: FolderIcon, onSelect: noop },
    ],
  },
  {
    id: "share",
    label: "Share with the whole team, including people who join later",
    icon: ShareIcon,
    onSelect: noop,
  },
  {
    id: "lock",
    label: "Restrict access",
    icon: LockIcon,
    onSelect: noop,
    disabled: true,
    reason: "Only owners can restrict access",
  },
  {
    id: "delete",
    label: "Delete memory…",
    icon: TrashIcon,
    onSelect: noop,
    danger: true,
    separator: true,
  },
];

const toasts: Record<string, ToastInput> = {
  success: { title: "Memory shared with the team", kind: "success" },
  info: { title: "Changes will save as a copy", kind: "info" },
  queued: { title: "Upload queued", kind: "queued" },
  warning: { title: "Suggestion needs a fresh review", kind: "warning" },
  error: {
    title: "Couldn’t open session",
    kind: "error",
    action: { label: "Try again", onClick: noop },
  },
};

const paragraph =
  "Everyone in the project loses this memory on their next sync. Teammates who opened it keep a local copy until they refresh. ";

function Demo() {
  const { notify } = useToasts();
  const [modal, setModal] = useState<ModalSize | null>(null);
  return (
    <div className="app">
      <main style={{ padding: 24, display: "grid", gap: 16, overflow: "auto" }}>
        <section data-proof="triggers" style={{ display: "flex", gap: 8 }}>
          <ItemMenuButton actions={actions} label="Memory actions" />
          <ItemContextMenu actions={actions} label="Row actions">
            <Button>Row</Button>
          </ItemContextMenu>
          <Button onClick={() => setModal("compact")}>Open compact</Button>
          <Button onClick={() => setModal("default")}>Open default</Button>
          {Object.keys(toasts).map((kind) => (
            <Button key={kind} onClick={() => notify(toasts[kind])}>
              Toast {kind}
            </Button>
          ))}
        </section>
        <section data-proof="badges" style={{ display: "flex", gap: 8 }}>
          {(
            [
              "neutral",
              "accent",
              "success",
              "warning",
              "danger",
              "unread",
            ] as BadgeTone[]
          ).map((tone) => (
            <Badge key={tone} tone={tone}>
              {tone === "unread" ? "3" : tone}
            </Badge>
          ))}
        </section>
        <section data-proof="banners" style={{ display: "grid", gap: 8 }}>
          <Banner />
          <Banner>3 new memories from Maya are ready to review.</Banner>
          <Banner tone="warning" action={{ label: "Retry", onClick: noop }}>
            Sync paused on this Mac. 3 memories are waiting to upload.
          </Banner>
          <Banner tone="danger" action={{ label: "Details", onClick: noop }}>
            Thencee can’t reach the cloud. Your changes are saved on this Mac
            and will upload when the connection returns, which may take a while.
          </Banner>
        </section>
        <section
          data-proof="empty"
          style={{ display: "grid", gridTemplateColumns: "1fr 1fr" }}
        >
          <EmptyState
            illustration="memory"
            title="No memories yet"
            description="Memories you save from a session appear here for the whole team."
            actions={<Button variant="primary">New memory</Button>}
          />
          <EmptyState
            icon={LockIcon}
            size="compact"
            title="You don’t have access"
            description="Ask an owner to share this project with you."
          />
        </section>
        <section data-proof="loading" style={{ display: "grid", gap: 12 }}>
          <span style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <ActivityIndicator />
            Loading memories…
          </span>
          <LoadingRegion
            id="proof"
            label="Loading memories…"
            loading
            skeleton={
              <div style={{ display: "grid", gap: 8 }}>
                <p style={{ width: 320, height: 12, margin: 0 }} />
                <p style={{ width: 240, height: 12, margin: 0 }} />
                <p style={{ width: 280, height: 12, margin: 0 }} />
              </div>
            }
          >
            <p>Loaded</p>
          </LoadingRegion>
        </section>
        <ToastViewport />
      </main>
      {modal && (
        <Modal
          title={
            modal === "compact"
              ? "Delete memory?"
              : "Share “Release checklist for desktop builds and the sync queue” with the team"
          }
          size={modal}
          onClose={() => setModal(null)}
          error={
            modal === "default"
              ? "Couldn’t share. The project owner limits who can publish to the team, so ask them to review it."
              : undefined
          }
          footer={
            <>
              <Button onClick={() => setModal(null)}>Cancel</Button>
              <Button variant="primary">
                {modal === "compact" ? "Delete" : "Share"}
              </Button>
            </>
          }
        >
          <p>{modal === "compact" ? paragraph : paragraph.repeat(14)}</p>
        </Modal>
      )}
    </div>
  );
}

createRoot(globalThis.document.getElementById("root")!).render(
  <MotionConfig reducedMotion="user">
    <LoadingProvider scope="proof">
      <ToastProvider scope="proof">
        <Demo />
      </ToastProvider>
    </LoadingProvider>
  </MotionConfig>,
);
