import { useState } from "react";
import {
  ChevronRightIcon,
  EyeIcon,
  UsersIcon,
  Settings2Icon,
  MessagesSquareIcon,
} from "lucide-react";
import { Button } from "../../ui/button.js";
import { Modal } from "../../ui/modal.js";
import { Switch } from "../../ui/switch.js";
import { SourceLabel, sourceName } from "../../projects/source-label.js";
import { ToolRows, type Options } from "./live-controls.js";
import { LiveMarkdown } from "./live-markdown.js";
import { live, type Local, type Scope, type Room } from "./session.js";

type Member = { userId: string; name: string };
type Settings = {
  collaborate: boolean;
  blocked: string[];
  shareDetails?: boolean;
  catalog?: Pick<Options, "skills" | "connectors">;
};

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
  const [catalog, setCatalog] = useState<Settings["catalog"]>();
  const [checking, check] = useState(false);
  const [issue, warn] = useState("");
  const [preview, expand] = useState(false);
  const disabled = busy || checking;
  const people = (room?.members ?? members).filter(
    (person) =>
      person.userId !== scope.accountId &&
      !("hidden" in person && person.hidden),
  );

  const full = /bypass|full access|unrestricted|danger/i.test(
    review.permissionMode ?? "",
  );
  async function includeCatalog() {
    check(true);
    warn("");
    try {
      const { skills, connectors } = await live<Options>(scope, "options", {
        localId: host.localId,
        section: "integrations",
      });
      setCatalog({ skills, connectors });
    } catch (e) {
      warn(String(e));
    } finally {
      check(false);
    }
  }
  return (
    <Modal
      title={room ? "Session access" : "Share live"}
      className={room ? "live-dialog" : "live-dialog live-cover"}
      fullWidthError
      error={error || issue}
      closeDisabled={disabled}
      onClose={() => {
        if (!disabled) close();
      }}
      footer={
        <>
          <Button onClick={close} disabled={disabled}>
            Cancel
          </Button>
          {(!room || review.shareable) && (
            <Button
              variant="primary"
              disabled={disabled}
              onClick={() =>
                save({
                  collaborate: review.shareable && collaborate,
                  blocked,
                  ...(!room ? { shareDetails, catalog } : {}),
                })
              }
            >
              {room ? "Save access" : "Share live"}
            </Button>
          )}
        </>
      }
    >
      <div className="live-form">
        <div className="live-session-name">
          <SourceLabel source={review.source} />
          <strong title={host.title}>{host.title}</strong>
        </div>
        {!room && (
          <p>
            Your project team can follow the redacted conversation and new
            replies. A copy stays in Sessions until removed.
          </p>
        )}
        {review.shareable ? (
          <>
            <label htmlFor="live-writers" className="live-sharing-option">
              <UsersIcon size={16} aria-hidden />
              <span>Allow project writers to prompt</span>
              <Switch
                id="live-writers"
                checked={collaborate}
                disabled={disabled}
                onChange={(event) => enable(event.target.checked)}
              />
            </label>
            {collaborate && (
              <p>
                Writers use your account and local tools even when you’re away.{" "}
                {full && "Commands and file edits can run without approval. "}
                You have eight seconds to cancel a steer.
              </p>
            )}
            {collaborate && people.length > 0 && (
              <details className="live-disclosure">
                <summary>
                  <EyeIcon size={16} />
                  Watch-only exceptions{" "}
                  {blocked.length > 0 && <span>{blocked.length}</span>}
                  <ChevronRightIcon size={15} />
                </summary>
                <p>
                  Restrict selected writers to watching. Project permissions
                  still apply.
                </p>
                {people.map((person) => (
                  <label key={person.userId} className="live-setting">
                    <span>{person.name}</span>
                    <Switch
                      disabled={disabled}
                      checked={blocked.includes(person.userId)}
                      onChange={(event) =>
                        exclude(
                          event.target.checked
                            ? [...blocked, person.userId]
                            : blocked.filter((id) => id !== person.userId),
                        )
                      }
                    />
                  </label>
                ))}
              </details>
            )}
          </>
        ) : (
          <p>Watch only. Move control here to let writers prompt the agent.</p>
        )}
        {room && !!room.members?.length && (
          <details className="live-disclosure">
            <summary>
              <UsersIcon size={16} />
              People with access
              <ChevronRightIcon size={15} />
            </summary>
            {room.members.some((person) => person.canHide) && (
              <p>
                Removing or restoring access also applies to the saved
                conversation immediately.
              </p>
            )}
            {room.members.map((person) => (
              <div className="live-setting" key={person.userId}>
                <span>
                  {person.name}
                  <small>
                    {person.hidden
                      ? "Access removed"
                      : person.userId === scope.accountId
                        ? "Owner"
                        : person.canPrompt
                          ? "Can prompt"
                          : "Watch only"}
                  </small>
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
          </details>
        )}
        {!room && (
          <>
            <details className="live-disclosure">
              <summary>
                <Settings2Icon size={16} />
                Sharing options
                <ChevronRightIcon size={15} />
              </summary>
              <label htmlFor="live-previews" className="live-setting">
                <span>Include tool previews</span>
                <Switch
                  id="live-previews"
                  checked={shareDetails}
                  disabled={disabled}
                  onChange={(event) => details(event.target.checked)}
                />
              </label>
              <p>
                Tool names and status are visible. Redacted input and output
                previews may include private code.
              </p>
              {review.control !== "watch" && (
                <>
                  <label htmlFor="live-catalog" className="live-setting">
                    <span>Include skill and MCP tool names</span>
                    <Switch
                      id="live-catalog"
                      checked={!!catalog}
                      disabled={disabled}
                      onChange={(event) => {
                        if (event.target.checked) void includeCatalog();
                        else setCatalog(undefined);
                      }}
                    />
                  </label>
                  {checking && <p role="status">Checking available tools…</p>}
                  {catalog && (
                    <p>
                      {[...catalog.skills, ...catalog.connectors].join(", ") ||
                        "No available integrations."}
                    </p>
                  )}
                </>
              )}
            </details>
            <details
              className="live-disclosure"
              onToggle={(event) => expand(event.currentTarget.open)}
            >
              <summary>
                <MessagesSquareIcon size={16} />
                Preview conversation
                <ChevronRightIcon size={15} />
              </summary>
              {preview && (
                <div className="live-review">
                  {shareDetails && <ToolRows timeline={host.timeline} />}
                  {Array.from(
                    host.messages.entries(),
                    ([position, message]) => (
                      <div key={position}>
                        <strong>
                          {message.role === "user"
                            ? "You"
                            : sourceName(host.source)}
                        </strong>
                        <LiveMarkdown text={message.text} />
                        {message.files?.map((file) => (
                          <code key={file}>{file}</code>
                        ))}
                      </div>
                    ),
                  )}
                </div>
              )}
            </details>
          </>
        )}
      </div>
    </Modal>
  );
}
