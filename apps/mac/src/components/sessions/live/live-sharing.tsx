import { useState } from "react";
import {
  MessagesSquareIcon,
  SlidersHorizontalIcon,
  UsersIcon,
} from "lucide-react";
import { Button } from "../../ui/button.js";
import { CheckList, Disclosure } from "../../ui/choice.js";
import { Modal } from "../../ui/modal.js";
import { Switch } from "../../ui/switch.js";
import { sourceName } from "../../projects/source-label.js";
import { ToolRows } from "./live-controls.js";
import { LiveMarkdown } from "./live-markdown.js";
import {
  usesOriginalControls,
  type Local,
  type Scope,
  type Room,
} from "./session.js";

type Member = { userId: string; name: string };
type Settings = {
  collaborate: boolean;
  blocked: string[];
  shareDetails?: boolean;
  shareCatalog?: boolean;
};

function SettingRow({
  id,
  title,
  hint,
  checked,
  disabled,
  onChange,
}: {
  id: string;
  title: string;
  hint?: string;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="th-choice__item th-choice__item--wrap" htmlFor={id}>
      <span className="th-choice__text">
        <span className="th-choice__title">{title}</span>
        {hint && <span className="th-choice__hint">{hint}</span>}
      </span>
      <Switch
        id={id}
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}

export function SessionAccess({
  scope,
  review,
  host,
  room,
  members,
  busy,
  error,
  close,
  save,
  hide,
}: {
  scope: Scope;
  review: Local;
  host: Local;
  room?: Room;
  members: Member[];
  busy: boolean;
  error: string;
  close: () => void;
  save: (settings: Settings) => void;
  hide: (userId: string, hidden: boolean) => void;
}) {
  const [collaborate, enable] = useState(
    room ? room.collaborate : review.shareable,
  );
  const [blocked, exclude] = useState(room?.blocked ?? []);
  const [shareDetails, details] = useState(false);
  const [shareCatalog, setCatalog] = useState(true);
  const [preview, expand] = useState(false);
  const disabled = busy;
  const people = (room?.members ?? members).filter(
    (person) =>
      person.userId !== scope.accountId &&
      !("hidden" in person && person.hidden),
  );

  const canShareCatalog =
    review.control !== "watch" && !usesOriginalControls(review);
  const full = /bypass|full access|unrestricted|danger/i.test(
    review.permissionMode ?? "",
  );
  const watchOnly = review.shareable && collaborate && people.length > 0;
  const watchCount = blocked.filter((id) =>
    people.some((person) => person.userId === id),
  ).length;
  const summary =
    [
      !room && `Previews ${shareDetails ? "on" : "off"}`,
      !room &&
        canShareCatalog &&
        `Skills and file paths ${shareCatalog ? "on" : "off"}`,
      watchOnly && watchCount > 0 && `${watchCount} watch only`,
    ]
      .filter(Boolean)
      .join(" · ") || "Everyone can prompt";
  return (
    <Modal
      title={room ? "Session access" : "Share session"}
      subject={{
        icon: MessagesSquareIcon,
        name: host.title,
        meta: sourceName(review.source),
      }}
      description={
        room
          ? undefined
          : "Your team can follow the redacted conversation. A copy stays in Sessions until removed."
      }
      className="live-share-dialog"
      fullWidthError
      error={error || undefined}
      closeDisabled={disabled}
      onClose={() => {
        if (!disabled) close();
      }}
      footer={
        <>
          {!room && (
            <div className="ui-modal-aside">
              <Button
                size="sm"
                variant="tertiary"
                aria-expanded={preview}
                onClick={() => expand((open) => !open)}
              >
                {preview ? "Hide preview" : "Preview conversation"}
              </Button>
            </div>
          )}
          <Button
            size="sm"
            variant="tertiary"
            onClick={close}
            disabled={disabled}
          >
            Cancel
          </Button>
          {(!room || review.shareable) && (
            <Button
              size="sm"
              variant="primary"
              disabled={disabled}
              onClick={() =>
                save({
                  collaborate: review.shareable && collaborate,
                  blocked,
                  ...(!room
                    ? {
                        shareDetails,
                        shareCatalog: canShareCatalog && shareCatalog,
                      }
                    : {}),
                })
              }
            >
              {room ? "Save access" : "Share session"}
            </Button>
          )}
        </>
      }
    >
      <div className="live-form">
        {review.shareable ? (
          <div className="th-choice__options">
            <SettingRow
              id="live-writers"
              title="Let teammates with Edit access prompt"
              hint={[
                "They use your account and local tools, even when you’re away.",
                full && "Commands and file edits can run without approval.",
                usesOriginalControls(review)
                  ? "Review requests in the original session."
                  : "You have 8 seconds to cancel each steer.",
              ]
                .filter(Boolean)
                .join(" ")}
              checked={collaborate}
              disabled={disabled}
              onChange={enable}
            />
          </div>
        ) : (
          <p>
            Watch only. Move the session here to let writers prompt the agent.
          </p>
        )}
        {(!room || watchOnly) && (
          <Disclosure
            icon={SlidersHorizontalIcon}
            label="Options"
            value={summary}
          >
            {!room && (
              <div className="th-choice__options">
                <SettingRow
                  id="live-previews"
                  title="Include tool previews"
                  hint="Tool names always show. Previews are redacted but may include private code."
                  checked={shareDetails}
                  disabled={disabled}
                  onChange={details}
                />
                {canShareCatalog && (
                  <SettingRow
                    id="live-catalog"
                    title="Share skills and file paths"
                    hint="Includes tool descriptions. File contents stay on this Mac."
                    checked={shareCatalog}
                    disabled={disabled}
                    onChange={setCatalog}
                  />
                )}
              </div>
            )}
            {watchOnly && (
              <CheckList
                legend="Watch only"
                options={people.map((person) => ({
                  value: person.userId,
                  title: person.name,
                }))}
                checked={new Set(blocked)}
                disabled={disabled}
                onChange={(userId, checked) =>
                  exclude(
                    checked
                      ? [...blocked, userId]
                      : blocked.filter((id) => id !== userId),
                  )
                }
              />
            )}
          </Disclosure>
        )}
        {room && !!room.members?.length && (
          <Disclosure
            icon={UsersIcon}
            label="People with access"
            value={String(room.members.length)}
          >
            {room.members.some((person) => person.canHide) && (
              <p>
                Removing or restoring access also applies to the saved
                conversation immediately.
              </p>
            )}
            <div className="th-choice__options">
              {room.members.map((person) => (
                <div
                  className="th-choice__item th-choice__item--wrap"
                  key={person.userId}
                >
                  <span className="th-choice__text">
                    <span className="th-choice__title" title={person.name}>
                      {person.name}
                    </span>
                    <span className="th-choice__hint">
                      {person.hidden
                        ? "Access removed"
                        : person.userId === scope.accountId
                          ? "Owner"
                          : person.canPrompt
                            ? "Can prompt"
                            : "Watch only"}
                    </span>
                  </span>
                  {person.canHide && (
                    <Button
                      disabled={disabled}
                      size="sm"
                      onClick={() => hide(person.userId, !person.hidden)}
                    >
                      {person.hidden ? "Restore access" : "Remove access"}
                    </Button>
                  )}
                </div>
              ))}
            </div>
          </Disclosure>
        )}
        {!room && preview && (
          <div
            className="live-review"
            role="region"
            aria-label="Conversation preview"
          >
            {shareDetails && <ToolRows timeline={host.timeline} />}
            {Array.from(host.messages.entries(), ([position, message]) => (
              <div key={position}>
                <strong>
                  {message.role === "user" ? "You" : sourceName(host.source)}
                </strong>
                <LiveMarkdown text={message.text} />
                {message.files?.map((file) => (
                  <code key={file}>{file}</code>
                ))}
              </div>
            ))}
          </div>
        )}
      </div>
    </Modal>
  );
}
