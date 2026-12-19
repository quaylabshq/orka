// The app's real dialogs rebuilt from package classes, with real copy. Each spec renders one dialog in any
// mode, records the words its "before" screenshot shows, and lists what was removed and what still says it.
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Folder,
  Mail,
  MessagesSquare,
  SlidersHorizontal,
} from "lucide-react";
import type { ReactNode } from "react";
import {
  Button,
  Choice,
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
  /** Why the long-content state doesn’t apply, when the dialog shows no variable text. */
  longNote?: string;
};

type Extra = { mode: Mode; label: string };

const longRepo =
  "quaylabs-engineering-platform/desktop-release-automation-and-signing";
const longClone =
  "/Users/margarethe.vandersloot-okonkwo/Projects/long-workspace-long-workspace-long-workspace-long-workspace-long-workspace/desktop-release-automation-and-signing";
const longSession =
  "Review the migration plan for the sync queue and the retry policy before Friday’s release cut";
const longProject = "Thencee desktop and service release coordination";

// Before text lists what the screenshot shows outside fields; placeholders and field values count on neither side.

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
        <div className="th-choice__options">
          <Setting
            title="Include tool calls"
            hint={`${long ? "214" : "1"} available. Inputs and outputs are redacted and trimmed.`}
            disabled={busy}
          />
        </div>
      </div>
    </Dialog>
  );
}

function fileNotice(mode: Mode) {
  const busy = mode === "loading";
  return (
    <Dialog
      id={`file-paths-${mode}`}
      size="sm"
      title="File paths in automatic sharing"
      description="Automatically shared sessions include project file paths, which teammates can see. Sharing continues either way."
      status={statusFor(
        mode,
        "Couldn’t save your choice. Try again.",
        "Saving…",
      )}
      actions={
        <>
          <Button disabled={busy}>Close</Button>
          <Button variant="primary" busy={busy}>
            Don’t show again
          </Button>
        </>
      }
    />
  );
}

function archiveProject(mode: Mode) {
  const busy = mode === "loading";
  return (
    <Dialog
      id={`archive-${mode}`}
      size="sm"
      title="Archive project?"
      subject={
        <Subject
          icon={<Folder aria-hidden="true" />}
          name={mode === "long" ? longProject : "Product"}
        />
      }
      description="Sync pauses until you restore it in Settings."
      status={statusFor(
        mode,
        "Couldn’t archive the project. Try again.",
        "Archiving…",
      )}
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Archive project
          </Button>
        </>
      }
    />
  );
}

const recentFolders = [
  "thencee-desktop",
  "thencee-api",
  "thencee-dashboard",
  "release-notes",
  "design-system-research-and-benchmarks-for-the-desktop-redesign",
  "fixtures",
  "private-repo",
  "playground",
  "website",
].map((name, index) => ({
  title: name,
  hint: (
    <Path
      value={`/Users/margarethe.vandersloot-okonkwo/Projects/long-workspace-long-workspace/${name}`}
    />
  ),
  checked: index === 0,
}));

const sharingDefaults = [
  ["Memories", "Share automatically"],
  ["Sessions", "Only when asked"],
  ["Plans", "Only when asked"],
  ["Skills", "Share automatically"],
] as const;

function createProject(mode: Mode) {
  const long = mode === "long";
  const busy = mode === "loading";
  return (
    <Dialog
      id={`create-${mode}`}
      title="Create project"
      status={statusFor(
        mode,
        "Couldn’t create the project. Try again.",
        "Creating project…",
      )}
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Create project
          </Button>
        </>
      }
    >
      <div className="th-stack">
        <div className="th-field">
          <label className="th-field__label" htmlFor={`project-name-${mode}`}>
            Name
          </label>
          <input
            id={`project-name-${mode}`}
            className="th-input"
            disabled={busy}
            defaultValue={
              long
                ? "Thencee desktop and service release coordination for the winter launch"
                : "Product"
            }
          />
        </div>
        {long ? (
          <FolderList disabled={busy} />
        ) : (
          <fieldset className="th-choice" disabled={busy}>
            <FolderLegend />
            <div className="th-choice__options">
              <div className="th-choice__item">
                <span className="th-choice__text">
                  <span className="th-choice__hint">No recent projects</span>
                </span>
              </div>
            </div>
          </fieldset>
        )}
        <details className="th-disclosure">
          <summary className="th-disclosure__summary">
            <span className="th-disclosure__label">Sharing</span>
            <span className="th-disclosure__value">
              Memories and skills share automatically
            </span>
            <ChevronRight aria-hidden="true" />
          </summary>
          <div className="th-disclosure__body">
            <dl className="th-dl th-dl--plain">
              {sharingDefaults.map(([kind, value]) => (
                <div key={kind}>
                  <dt className="th-dl__term">{kind}</dt>
                  <dd className="th-dl__value">
                    <button type="button" className="th-select" disabled={busy}>
                      <span className="th-select__value">{value}</span>
                      <ChevronDown aria-hidden="true" />
                    </button>
                  </dd>
                </div>
              ))}
            </dl>
          </div>
        </details>
      </div>
    </Dialog>
  );
}

function FolderLegend() {
  return (
    <legend className="th-choice__legend">
      Folders
      <span className="th-row th-row--gap-1">
        <Button variant="ghost" size="sm">
          Browse…
        </Button>
        <Button variant="ghost" size="sm">
          Scan parent folder
        </Button>
      </span>
    </legend>
  );
}

function FolderList({ disabled }: { disabled: boolean }) {
  return (
    <fieldset className="th-choice" disabled={disabled}>
      <FolderLegend />
      <ChoiceList type="checkbox" options={recentFolders} />
    </fieldset>
  );
}

function ChoiceList({
  type,
  options,
}: {
  type: "radio" | "checkbox";
  options: readonly { title: string; hint?: ReactNode; checked?: boolean }[];
}) {
  return (
    <div className="th-choice__options th-choice__options--scroll">
      {options.map((option) => (
        <Choice
          key={option.title}
          name={option.title}
          type={type}
          {...option}
        />
      ))}
    </div>
  );
}

function invite(mode: Mode) {
  const long = mode === "long";
  const busy = mode === "loading";
  return (
    <Dialog
      id={`invite-${mode}`}
      title="Invite teammate"
      subject={
        <Subject
          icon={<Folder aria-hidden="true" />}
          name={long ? longProject : "Product"}
        />
      }
      status={statusFor(
        mode,
        "Couldn’t send the invite. Try again.",
        "Sending invite…",
      )}
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Send invite
          </Button>
        </>
      }
    >
      <div className="th-stack">
        <div className="th-row">
          <div
            className="th-segmented"
            role="radiogroup"
            aria-label="Invite by"
          >
            <button
              type="button"
              role="radio"
              className="th-segmented__item"
              aria-checked="true"
              disabled={busy}
            >
              Email
            </button>
            <button
              type="button"
              role="radio"
              className="th-segmented__item"
              aria-checked="false"
              disabled={busy}
            >
              Link
            </button>
          </div>
        </div>
        <div className="th-field">
          <label className="th-field__label" htmlFor={`invite-email-${mode}`}>
            Email
          </label>
          <span className="th-input">
            <Mail aria-hidden="true" />
            <input
              id={`invite-email-${mode}`}
              className="th-input__control"
              type="email"
              disabled={busy}
              placeholder="teammate@example.com"
              defaultValue={
                long
                  ? "margarethe.vandersloot-okonkwo@engineering.quaylabs-example.com"
                  : "sam@example.com"
              }
            />
          </span>
          <span className="th-field__message" data-one-line>
            They sign in with this address. Expires in 24 hours.
          </span>
        </div>
        <ChoiceGroup
          legend="Access"
          disabled={busy}
          options={[
            {
              title: "View",
              hint: "Read and post in the Inbox",
              checked: true,
            },
            { title: "Edit", hint: "Also share to the team" },
          ]}
        />
      </div>
    </Dialog>
  );
}

const teammates = [
  "Maya Chen",
  "Ravi Kumar",
  "Dana Whitfield",
  "Margarethe Vandersloot-Okonkwo",
  "Sam Ortiz",
  "Priya Natarajan",
  "Jonas Albrecht",
  "Lea Moreau",
  "Tomás Herrera",
].map((name, index) => ({ title: name, checked: index < 3 }));

function canvasShare(mode: Mode) {
  const long = mode === "long";
  const busy = mode === "loading";
  return (
    <Dialog
      id={`canvas-${mode}`}
      title="Share session"
      subject={
        <Subject
          icon={<MessagesSquare aria-hidden="true" />}
          name={long ? longSession : "Review the migration"}
          meta="Claude"
        />
      }
      description="Your team can follow the redacted conversation. A copy stays in Sessions until removed."
      status={statusFor(
        mode,
        "Couldn’t share the session. Try again.",
        "Sharing session…",
      )}
      aside={
        <Button variant="ghost" size="sm" disabled={busy}>
          Preview conversation
        </Button>
      }
      actions={
        <>
          <Button disabled={busy}>Cancel</Button>
          <Button variant="primary" busy={busy}>
            Share session
          </Button>
        </>
      }
    >
      <div className="th-stack th-stack--gap-2">
        <div className="th-choice__options">
          <Setting
            title="Let teammates with Edit access prompt"
            hint="They use your account and local tools, even when you’re away. Commands and file edits can run without approval. You have 8 seconds to cancel each steer."
            on
            disabled={busy}
          />
        </div>
        <details
          className="th-disclosure"
          open={mode === "options" || undefined}
        >
          <summary className="th-disclosure__summary">
            <SlidersHorizontal aria-hidden="true" />
            <span className="th-disclosure__label">Options</span>
            <span className="th-disclosure__value">
              {long || mode === "options"
                ? "Previews off · Skills and file paths on · 3 watch only"
                : "Previews off · Skills and file paths on"}
            </span>
            <ChevronRight aria-hidden="true" />
          </summary>
          <div className="th-disclosure__body">
            <div className="th-choice__options">
              <Setting
                title="Include tool previews"
                hint="Tool names always show. Previews are redacted but may include private code."
              />
              <Setting
                title="Share skills and file paths"
                hint="Includes tool descriptions. File contents stay on this Mac."
                on
              />
            </div>
            <fieldset className="th-choice">
              <legend className="th-choice__legend">Watch only</legend>
              <ChoiceList type="checkbox" options={teammates} />
            </fieldset>
          </div>
        </details>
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
  {
    id: "file-paths",
    name: "File paths in automatic sharing",
    kind: "Notice",
    longNote:
      "Doesn’t apply: the notice shows no name, path or count that can grow.",
    before: {
      image: "file-paths",
      caption: "Home, the first time a project shares sessions automatically.",
      text: [
        "File paths in automatic sharing",
        "Automatic session sharing will include project-relative file paths that teammates can see. Conversation sync continues while this notice is pending.",
        "Later",
        "Got it",
      ],
    },
    render: fileNotice,
    removed: [
      [
        "“Conversation sync continues while this notice is pending.”",
        "“Sharing continues either way.” Same consequence, without “pending”.",
      ],
      [
        "“Later” and “Got it”",
        "“Close” hides it for this launch; “Don’t show again” saves the choice. The labels say what each does.",
      ],
    ],
  },
  {
    id: "archive-project",
    name: "Archive project",
    kind: "Confirm",
    before: {
      image: "archive-project",
      caption:
        "No dialog today: one click archives, then a toast offers only Dismiss.",
      text: [],
    },
    render: archiveProject,
    removed: [
      [
        "Nothing; this dialog is new",
        "Archive acted on one click while Delete asked first. Now both confirm, and only Delete asks you to type the name.",
      ],
    ],
    behavior:
      "Archive project in Settings and in the project picker opens this confirm before it calls changeProjectArchive. Whether archiving hides the project for teammates is still open (copy draft, clarification 9), so the sentence says only what the code shows.",
  },
  {
    id: "create-project",
    name: "Create project",
    kind: "Form",
    before: {
      image: "create-project",
      caption: "Sidebar, Add project. No recent projects found.",
      text: [
        "Create project",
        "Project name",
        "Recent projects",
        "No recent projects found. Browse folders to choose any folder on this Mac.",
        "Browse folders",
        "Scan parent folder",
        "Share from this Mac",
        "Share individual snapshots from an item’s menu or with the Thencee plugin.",
        "Memories",
        "Share automatically",
        "Sessions",
        "Only when asked",
        "Plans",
        "Only when asked",
        "Skills",
        "Share automatically",
        "Cancel",
        "Create project",
      ],
    },
    render: createProject,
    removed: [
      [
        "The search field over an empty list",
        "Nothing needs to. With few folders the list is short; a long list scrolls inside itself. Search returns when there are more than ten folders.",
      ],
      [
        "“No recent projects found. Browse folders to choose any folder on this Mac.”",
        "“No recent projects”, with Browse… beside the Folders label (empty-state rule).",
      ],
      [
        "“Share from this Mac”, its sentence and four selects always open",
        "The Sharing disclosure states the defaults in one line and holds the four selects.",
      ],
      [
        "The folder icon inside the name field, and “Project name”",
        "“Name”; the title says it is a project.",
      ],
    ],
    behavior:
      "The search field shows only above ten folders. The sharing selects move into a disclosure; their values and what they save don’t change.",
  },
  {
    id: "invite",
    name: "Invite teammate",
    kind: "Form",
    before: {
      image: "invite",
      caption: "Settings, Members, Invite member. Email chosen.",
      text: [
        "Invite member",
        "Invite a teammate to Orka.",
        "Email",
        "Link",
        "Email address",
        "They’ll sign in with this address. Expires in 24 hours.",
        "Role",
        "Choose a role",
        "Done",
        "Send invite",
      ],
    },
    render: invite,
    removed: [
      [
        "“Invite a teammate to Orka.”",
        "The title says it; the subject names the project.",
      ],
      [
        "The Role select with “Contributor: can publish to the team” and “Consumer: reads, and posts in the Inbox”",
        "Access: View or Edit, each with a one-line hint. Contributor and Consumer are retired.",
      ],
      ["“Done” and the close button", "Cancel and Escape."],
    ],
  },
  {
    id: "canvas-share",
    name: "Share session (Canvas)",
    kind: "Share",
    extra: [{ mode: "options", label: "Options open" }],
    before: {
      image: "canvas-share",
      caption: "Canvas, Share live, with full access on.",
      text: [
        "Share live",
        "Claude",
        "Review the migration",
        "Your project team can follow the redacted conversation and new replies. A copy stays in Sessions until removed.",
        "Allow project writers to prompt",
        "Writers use your account and local tools even when you’re away. Commands and file edits can run without approval. You have eight seconds to cancel a steer.",
        "Watch-only exceptions",
        "Sharing options",
        "Preview conversation",
        "Cancel",
        "Share live",
      ],
    },
    render: canvasShare,
    removed: [
      ["The cover artwork", "Nothing needs to: it carried no information."],
      [
        "“Allow project writers to prompt” and the paragraph under it",
        "One switch, “Let teammates with Edit access prompt”, with the consequence as its hint.",
      ],
      [
        "Three disclosures: Watch-only exceptions, Sharing options, Preview conversation",
        "One Options disclosure whose summary states the current values. Preview conversation is a button in the footer.",
      ],
      [
        "“Live” in the title and the button",
        "“Share session” (Live is renamed Canvas; the button repeats the title).",
      ],
    ],
    behavior:
      "Preview conversation becomes a footer button that swaps the body for the redacted preview, with Back. Watch-only teammates move into Options as a checkbox list; the data sent on Share doesn’t change.",
  },
];
