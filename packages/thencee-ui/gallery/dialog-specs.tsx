// The app's real dialogs rebuilt from package classes, with real copy. Each spec renders one dialog in any
// mode, records the words its "before" screenshot shows, and lists what was removed and what still says it.
import { Copy, MessagesSquare } from "lucide-react";
import type { ReactNode } from "react";
import {
  Button,
  ChoiceGroup,
  Dialog,
  type Mode,
  Path,
  Setting,
  type Status,
  Subject,
} from "./dialog-kit.js";

export type Kind = "Confirm" | "Notice" | "Form" | "Share" | "Review";

export type Spec = {
  id: string;
  name: string;
  kind: Kind;
  /** Modes beyond default, error and loading that this dialog has. */
  extra?: readonly Extra[];
  before: { image: string; caption: string; text: readonly string[] };
  render: (mode: Mode) => ReactNode;
  removed: readonly (readonly [string, string])[];
  /** Behavior the app must change, beyond markup, to ship this design. */
  behavior?: string;
};

type Extra = { mode: Mode; label: string };

const longRepo =
  "quaylabs-engineering-platform/desktop-release-automation-and-signing";
const longClone =
  "/Users/margarethe.vandersloot-okonkwo/Projects/long-workspace-long-workspace-long-workspace-long-workspace-long-workspace/desktop-release-automation-and-signing";
const longSession =
  "Review the migration plan for the sync queue and the retry policy before Friday’s release cut";
const longProject = "Thencee desktop and service release coordination";

/** Error and progress text per mode, so every dialog maps modes to its own words. */
function statusFor(mode: Mode, error: string, busy: string): Status {
  if (mode === "error") return { kind: "error", text: error };
  if (mode === "loading") return { kind: "busy", text: busy };
  return null;
}

function connectRepository(mode: Mode) {
  const long = mode === "long";
  const busy = mode === "loading";
  return (
    <Dialog
      id={`connect-${mode}`}
      title="Connect repository"
      status={statusFor(
        mode,
        "Couldn’t connect this repository. Try again.",
        "Connecting…",
      )}
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Connect repository
          </Button>
        </>
      }
    >
      <dl className="th-dl th-dl--plain">
        <div>
          <dt className="th-dl__term">Repository</dt>
          <dd className="th-dl__value">
            <Path value={long ? longRepo : "fixtures/private-repo"} />
          </dd>
        </div>
        <div>
          <dt className="th-dl__term">Clone to</dt>
          <dd className="th-dl__value">
            <span className="th-row">
              <span className="th-row__fill">
                <Path
                  value={
                    long
                      ? longClone
                      : "/Projects/long-workspace-long-workspace-long-workspace-long-workspace-long-workspace-/private-repo"
                  }
                />
              </span>
              <Button variant="ghost" size="sm" disabled={busy}>
                Change…
              </Button>
            </span>
          </dd>
        </div>
      </dl>
    </Dialog>
  );
}

function shareLink(mode: Mode) {
  const long = mode === "long";
  const busy = mode === "loading";
  const subject = (
    <Subject
      icon={<MessagesSquare aria-hidden="true" />}
      name={long ? longSession : "Private session notes"}
      meta={long ? "Claude Code · 1,284 messages" : "Codex · 5 messages"}
    />
  );
  if (mode === "done")
    return (
      <Dialog
        id="share-link-done"
        title="Link ready"
        subject={subject}
        status={null}
        aside={
          <Button variant="ghost" size="sm">
            Preview in browser
          </Button>
        }
        actions={
          <>
            <Button>Close</Button>
            <Button variant="primary">
              <Copy aria-hidden="true" />
              Copy link
            </Button>
          </>
        }
      >
        <dl className="th-dl th-dl--plain">
          <div>
            <dt className="th-dl__term">Link</dt>
            <dd className="th-dl__value">
              <Path value="https://share.thencee.app/h/7Qm2vX9kLp4RtN8sWc3yZ" />
            </dd>
          </div>
          <div>
            <dt className="th-dl__term">Visible to</dt>
            <dd className="th-dl__value">Team</dd>
          </div>
          <div>
            <dt className="th-dl__term">Includes</dt>
            <dd className="th-dl__value">5 messages, 1 tool call</dd>
          </div>
          <div>
            <dt className="th-dl__term">Redacted</dt>
            <dd className="th-dl__value">2 secrets</dd>
          </div>
          <div>
            <dt className="th-dl__term">Expires</dt>
            <dd className="th-dl__value">December 26</dd>
          </div>
        </dl>
      </Dialog>
    );
  return (
    <Dialog
      id={`share-link-${mode}`}
      title="Share link"
      subject={subject}
      status={statusFor(
        mode,
        "Couldn’t create the link. Try again.",
        "Creating link…",
      )}
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Create link
          </Button>
        </>
      }
    >
      <div className="th-stack">
        <div className="th-field">
          <label className="th-field__label" htmlFor={`note-${mode}`}>
            Note (optional)
          </label>
          <input
            id={`note-${mode}`}
            className="th-input"
            placeholder="What should the next person focus on?"
            disabled={busy}
            defaultValue={
              long
                ? "Start with the retry policy section; the queue migration depends on it and the rollback steps are still unverified."
                : undefined
            }
          />
        </div>
        <ChoiceGroup
          legend="Visible to"
          meta="Expires in 7 days"
          disabled={busy}
          options={[
            { title: "Team", hint: "Sign-in required", checked: true },
            { title: "Anyone with the link", hint: "No sign-in required" },
          ]}
        />
        <Setting
          title="Include tool calls"
          hint={`${long ? "214" : "1"} available. Inputs and outputs are redacted and trimmed.`}
          disabled={busy}
        />
      </div>
    </Dialog>
  );
}

export const specs: readonly Spec[] = [
  {
    id: "connect-repository",
    name: "Connect repository",
    kind: "Form",
    before: {
      image: "connect-repository",
      caption: "Settings, General. Linked repository, Change location open.",
      text: [
        "Connect repository",
        "GitHub connected",
        "@fixture-owner",
        "fixtures/private-repo",
        "Clone to /Projects/long-workspace-…/private-repo",
        "Change location",
        "Workspace location",
        "/Projects/long-workspace-…",
        "Choose folder",
        "Checkout folder name",
        "private-repo",
        "Connect repository",
      ],
    },
    render: connectRepository,
    removed: [
      [
        "“GitHub connected” and the account picker",
        "The Repository row names the linked repository. The account picker stays in the step where you choose a repository, where the account decides what is listed.",
      ],
      [
        "The second copy of the path under “Workspace location”",
        "Clone to shows the path once, on one line, with the folder name at its end visible. The full path is on hover.",
      ],
      [
        "The “Change location” disclosure and “Choose folder”",
        "Change… beside the path opens one macOS save panel that picks the folder and names it.",
      ],
      [
        "The “Checkout folder name” field",
        "The last segment of the Clone to path is the folder name; the save panel renames it.",
      ],
      ["The close button", "Cancel and Escape close the dialog."],
    ],
    behavior:
      "Change… calls the Tauri save dialog with the current path as its default, then splits the result into the folder and the name. Today it calls open() for the folder and a text field for the name.",
  },
  {
    id: "share-link",
    name: "Share link",
    kind: "Share",
    extra: [{ mode: "done", label: "Link ready" }],
    before: {
      image: "share-link",
      caption: "Sessions, item menu, Share handoff link. Team selected.",
      text: [
        "Share handoff link",
        "Private session notes",
        "Codex",
        "Includes 5 messages",
        "Project memories",
        "No project memories available to attach.",
        "Project skills",
        "Skill attachments are unavailable on this service.",
        "Handoff note (optional)",
        "What should the next person focus on?",
        "Include tool calls",
        "1 tool call available. Inputs and outputs are redacted and size-capped.",
        "Who can view and download this redacted copy?",
        "Expires in 7 days",
        "Project members",
        "Sign in to Library",
        "Anyone with the link",
        "Unlisted · No sign-in required",
        "Cancel",
        "Create handoff link",
      ],
    },
    render: shareLink,
    removed: [
      [
        "The two empty boxes: “No project memories available to attach.” and “Skill attachments are unavailable on this service.”",
        "Nothing needs to. A list with nothing to attach offers no choice, so it doesn’t show. When memories or skills exist, each is one checkbox list.",
      ],
      [
        "“Who can view and download this redacted copy?”",
        "The Visible to label; the options name the audiences (approved cut).",
      ],
      [
        "“Unlisted” and “Sign in to Library”",
        "The hints “No sign-in required” and “Sign-in required”. The project is in the title tooltip.",
      ],
      [
        "“handoff” in the title, the note label and the button",
        "“Share link”, “Note (optional)” and “Create link” (glossary: link).",
      ],
      [
        "On the ready step: the link field with its own Copy link button, and “Only current members of {project} can open this link.”",
        "The link shows once as a path; Copy link is the footer’s primary action; Visible to: Team says who can open it.",
      ],
    ],
  },
];
