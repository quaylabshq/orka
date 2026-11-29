import { useId, useState } from "react";
import type { Snapshot } from "../../types.js";
import { Button } from "../button.js";
import { accountIssues } from "../sync-attention.js";

/** Account issues from the last sync, kept out of the sync panel. */
export function SettingsDiagnostics({ state }: { state: Snapshot }) {
  const issues = accountIssues(state);
  const [open, setOpen] = useState(false);
  const list = useId();
  return (
    <div className="settings-row settings-diagnostics">
      <div>
        <h3>Diagnostics</h3>
        <p>
          {issues.length
            ? `${issues.length} account ${issues.length === 1 ? "issue" : "issues"} from the last sync`
            : "No account issues from the last sync"}
        </p>
      </div>
      {issues.length > 0 && (
        <Button
          size="sm"
          aria-expanded={open}
          aria-controls={list}
          onClick={() => setOpen(!open)}
        >
          {open ? "Hide logs" : "View logs"}
        </Button>
      )}
      {open && issues.length > 0 && (
        <ul id={list} className="settings-diagnostics-list">
          {issues.map((issue) => (
            <li key={issue.source}>
              <p>{issue.error}</p>
              <small>
                {issue.source.slice("history:unattributed:".length)}
              </small>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
