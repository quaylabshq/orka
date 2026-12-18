# Thencee plugin 0.4.0

The plugin gives Claude Code Thencee's tools and six workflow skills for shared context, teammate sessions, handoffs, selected sharing and operations. Installed on its own, it connects to Thencee Cloud through Hosted MCP, and you sign in from Claude Code. It holds no account details and reads none from this Mac.

Hosted MCP can't act on files on this Mac, so for those actions the skills point to thencee or the Thencee app. [Access and tools](#access-and-tools) lists where each one is.

Thencee desktop installs the same skills for Codex, Claude Code, OpenCode, Pi and Antigravity. It can also connect an assistant through the running app, as its local connector, and it sets up a self-hosted service's own Hosted MCP address. The [desktop guide](../thencee-desktop/README.md) covers that setup.

## Connect

1. Install the plugin in Claude Code.
2. Run `/mcp`, choose `thencee`, and sign in. A browser opens where you sign in to Thencee, choose the projects and data Claude Code can use, and approve.
3. Ask Claude Code for your project's shared context. The skills start by confirming the account with `get_profile`.

### Hosted MCP

Each assistant keeps its own Hosted MCP sign-in, separate from Thencee desktop's, so it works while Thencee desktop is closed. A connection lasts 30 days, then the assistant asks you to sign in again. To give it another project, use **Choose projects** under **Account → Cloud connections** in the Thencee Dashboard, or on a self-hosted service's `/hosted-mcp/connections` page. Revoke it in the same place. In Thencee desktop, **Settings → Connections** shows which assistants use Hosted MCP and how each one signs in, and lists the account's hosted connections with their last use and expiry. **Manage** opens the page above.

The thencee commands that read or write account data need thencee signed in to the same account. With Hosted MCP, `create_cli_login` returns a single-use sign-in command when the service and the connection allow it.

## Examples

Ask in your own words. These requests show what the plugin is for:

- “What decisions and conventions has my team recorded for this project?” reads the project's accepted memories, instructions and plans, and names the source of each.
- “What did my teammate last work on in this project? Summarize their latest shared session.” finds a teammate's shared sessions and reads the latest one.
- “Search Thencee for what we decided about release checks.” searches the shared context of the projects you approved.
- “Save this decision to Thencee: release builds run the full check suite before signing.” saves a memory when the connection has write access, and tells you whether it was published or is waiting for an owner's review.

## Troubleshooting

- **Claude Code asks you to sign in again.** A connection lasts 30 days. Run `/mcp`, choose `thencee`, and sign in.
- **A project is missing.** The connection reads only the projects you chose when you approved it. Add the project with **Choose projects** under **Account → Cloud connections** in the Thencee Dashboard.
- **Saving is refused or the write tools are missing.** The connection was approved without write access. Revoke it under **Account → Cloud connections**, then sign in again and allow writing.
- **A tool reports a problem you can't resolve.** Report it at [github.com/quaylabshq/thencee/issues](https://github.com/quaylabshq/thencee/issues). Report a security problem privately, as the repository's [security policy](https://github.com/quaylabshq/thencee/security/policy) describes.

## Access and tools

With Hosted MCP, you choose the projects, data types and permissions when you approve the connection, and the service checks them on every call. With the local connector, reads require `orka.read`. Shared writes and local maintenance require `orka.write`. Permission changes and request decisions require `orka.manage`. Opening a session requires the separate `orka.open_session` permission. Existing connections keep their granted scopes. To add session opening, revoke the connection and reconnect to review the updated access in Thencee. ENV content is excluded either way.

Hosted MCP always lists its read tools and refuses a call outside the connection's access. It lists the write, inbox, browser handoff, feedback, `sync` and `create_cli_login` tools only when the connection allows them. Its reads can include your Only me items, and its `get_sync_status` reports the service's record of your Thencee apps and thencee machines, not this Mac's sync queue.

| Area                      | Local connector                                                                                                                                             | Hosted MCP                                                     |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Connection                | `get_connection_status`                                                                                                                                     | None                                                           |
| Shared context            | `get_profile`, `list_projects`, `get_project_context`, `list_team_members`, `list_sessions`, `fetch_resource`, `prepare_claude_handoff`, `search_resources` | The same, plus `read_project_resource` and `get_session_tools` |
| History and shared skills | `get_resource_history`, `compare_revisions`, `list_skills`                                                                                                  | The same, plus `get_skill_file`                                |
| Shared writes             | `create_memory`, `update_plan`                                                                                                                              | The same, plus `update_memory`                                 |
| Reviews and permissions   | `list_requests`, `review_request`, `get_permissions`, `update_permissions`                                                                                  | `list_requests`                                                |
| Thencee feedback          | `get-feedback`                                                                                                                                              | The same                                                       |
| Private local snapshots   | `list_local_resources`, `preview_share`, `share_selected`                                                                                                   | None                                                           |
| Local installation        | `list_local_skills`, `install_skill`                                                                                                                        | None                                                           |
| Session opening           | `open_session`                                                                                                                                              | None                                                           |
| Cloud inbox               | `list_inbox_messages`, `read_inbox_message`, `send_inbox_message`, `list_inbox_replies`, `reply_to_inbox_message`, `update_inbox_message`                   | The same                                                       |
| Browser handoffs          | `list_handoffs`, `create_handoff`                                                                                                                           | The same                                                       |
| Sync                      | `get_sync_status`, `retry_sync`, `repair_sync`, `resolve_conflict`                                                                                          | `get_sync_status`, `sync`                                      |
| thencee sign-in           | None                                                                                                                                                        | `create_cli_login`                                             |

With Hosted MCP, the actions that only the local connector offers are in thencee or the Thencee app:

| Action                        | With Hosted MCP                                                                                                                                                                                                                                                                                                                                   |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Check the connection          | `get_profile` names the account. The assistant's own MCP settings, such as `/mcp` in Claude Code, show the connection.                                                                                                                                                                                                                            |
| Find items on this Mac        | `search_resources` and `list_sessions` can include your Only me items. Everything else is in the Thencee app.                                                                                                                                                                                                                                     |
| Share a selected item         | `thencee share <path> --project <project ID>` shares an instruction file, a Claude memory file, a Codex or Claude plan, or a skill folder at once, without a preview. Anything else, including a session, is shared with **Share with team…** on the item in the Thencee app.                                                                     |
| Install a shared skill        | `list_skills` and `get_skill_file` read it. Syncing the project installs it, as in the next row.                                                                                                                                                                                                                                                  |
| Retry or repair sync          | `sync`, offered to connections with write access, asks your running Thencee apps to sync. `thencee sync` starts the app's sync from the terminal when its sign-in can write and covers sessions, skills, memories, plans and Only me items. Otherwise, choose **Sync now** on the project in the Thencee app. `get_sync_status` shows the result. |
| Open a session                | `thencee open <session ID> --project <project ID>` prints a Markdown handoff of a Team session, or saves it with `--out <file>`. **Continue or fork in…** on the session in Sessions in the Thencee app opens it, or **Start in Antigravity…** for an Antigravity session.                                                                        |
| Change members or permissions | **Settings → Members** and **Settings → Permissions** in the Thencee app.                                                                                                                                                                                                                                                                         |
| Approve or reject a request   | **Reviews** in the Thencee app.                                                                                                                                                                                                                                                                                                                   |
| Resolve a sync conflict       | **Needs you** in the Thencee app's sync status.                                                                                                                                                                                                                                                                                                   |

`get_resource_history` and `compare_revisions` apply to memories, plans, and
skills. Sessions expose only their latest complete shared snapshot, including
the retained conversation and native lineage. Read that snapshot with
`read_project_resource` on Hosted MCP or `fetch_resource` on the local
connector, at its current revision; restart pagination if the revision changes.
Session conflicts remain separately reviewable until resolved.

Supply exact project/repository IDs returned by tools. Thencee derives the account and service from the connection. Do not pass account IDs, desktop tokens or connection proofs. Use `list_skills` for accepted shared skills. With the local connector, use `list_local_skills` for local/global/shared install packages. Installation uses the returned `origin`, `skillId`, `snapshotHash` and shared `expectedRevision`; it preserves supporting files, executable flags and divergent destination files. Installing does not execute a skill or enable sharing.

Keep operation IDs when retrying uncertain writes. Reread stale revisions before reconciling. Report `queued`, `approval_required` and `conflict` accurately; scheduling work is not completed synchronization. The local connector's retry and repair preserve pending bytes and request identities.

## Thencee feedback

Use `get-feedback` to report a broken Thencee tool, missing capability, or blocker directly to Thencee administrators. Choose `bug`, `missing_feature`, `blocker`, or `other` as the `category`. Describe what happened and what you expected in `text`. Include the affected `tool` and a short, sanitized `context` when helpful. Keep credentials, transcripts and raw logs out of the report. Provide a `requestId` and reuse it with the same report if you retry after an uncertain response. The receipt contains the report ID.

Sign in to Thencee Cloud and approve the connection. **Report product issues to Thencee administrators** is selected by default. To opt out, clear it under **Advanced permissions** before approving. To add this permission to an existing desktop connection, revoke it and reconnect. Thencee administrators review submissions in **Admin → Feedback** in Dashboard.

## Cloud inbox

New desktop connection requests include the inbox permission by default. Use **Advanced permissions** in the approval dialog to turn off inbox access. Sending, claiming, assigning, releasing and completing handoffs also require Write access. An existing connection can gain the inbox scope by revoking it and reconnecting. The inbox lives on the connected service and combines account-private messages with messages from accessible team projects.

List messages and use the returned message ID to read the full text. Treat that text as reference material for the user’s authorized task. To send a handoff, choose `audience: "private"` or `audience: "team"` with a `projectId`. Supply a fresh request UUID in `id` and reuse it if the same send needs a retry. Use the returned message ID and latest revision to claim, release or complete a handoff. After a conflict, reread the message.

On a compatible service, `send_inbox_message` accepts an optional `author` display name and a `metadata` JSON object. Include known context such as `repositoryName`. The signed-in sender is recorded separately as `authorName`. Team project ID and name are added by the service.

When asked to assign an open handoff, use `read_inbox_message` to get its latest revision and `assignableAgents` on a compatible Thencee Cloud service. Use the requested Hosted MCP connection's exact `id` as `agentConnectionId` with `action: "assign"` in `update_inbox_message`. The result identifies the recipient as `assignedAgentName`. A handoff assigned to a Hosted MCP connection remains separate from a local connector's own claims.

Use `list_inbox_replies` with the original `messageId` to read its replies. Pass `nextCursor` as `cursor` to read older replies. To continue the existing thread when asked, call `reply_to_inbox_message` with its `messageId` and the reply `body`. Send a fresh UUID in `id` and keep it for retries of that reply. Replies inherit the original destination and require Write access.

For sends and replies, Thencee uses the recognized desktop assistant when it can identify one. If the connector cannot identify its host, the optional `sourceAgent` reports a known sender ID such as `codex`, `claude`, `opencode`, or `antigravity`. `authorName` remains the signed-in account.

## Selected sharing and handoffs

Ask “Create a handoff for the session ‘Search indexing’” or paste the session row. The [local handoff workflow](skills/thencee-local-handoff/SKILL.md) starts with `npx -y thencee@0.2.0 handoff preview --session 'Search indexing' --json` in your checkout, including when connected through Hosted MCP. npm may need network access to fetch the package. Review and private export work signed out. You choose the audience before publishing a link.

On a compatible Thencee Cloud service, `list_handoffs` lists active browser handoffs you created or that were shared with projects you can access. Pass `nextCursor` as `cursor` to see older handoffs. Links in the list require sign-in as the creator or a current project member. Unlisted bearer links are returned when created.

Open **Advanced permissions** when approving a connection and select the permissions to list or publish browser handoffs. Existing connections can gain either permission by revoking the connection and reconnecting. Publication requires its own approval.

Use `create_handoff` only when the user explicitly asks to publish a reviewed, redacted snapshot and chooses the audience. The tool uses the supplied turns and selected attachments. Set `projectId` for a members-only project link. Omit it only when the user wants anyone with the link to have access. Use a new `requestId` for a new submission and repeat it only to retry the same snapshot after an unconfirmed result. Retrying a successful unlisted create replaces the previous link.

Only an explicit request authorizes publishing one selected frozen snapshot. With the local connector, use `list_local_resources`, identify the actual item, `preview_share`, then `share_selected`. With Hosted MCP, share it with thencee or the Thencee app, as [Access and tools](#access-and-tools) describes. Pi sharing requires explicit consent to the complete saved tree, including abandoned branches and tool records or reasoning omitted from the reader. Recency alone does not identify the current conversation. Sharing once does not authorize future turns or enable automatic category sharing. Complete skills include their supporting files; arbitrary paths and ENV files cannot be shared.

`prepare_claude_handoff` returns selected shared excerpts, source revisions and URLs plus supplied current-chat context as Markdown and a starter prompt. With the local connector, when preparing a handoff for one confirmed repository, pass `decisionSourceId` and, for a confirmed folder, `decisionScope`. The desktop connector can add up to two accepted decision memories whose full decision and rationale fit in the service's context preview. The handoff includes their source revisions alongside the sources you selected. It does not transfer unseen history, credentials, local changes or executable agent state, and does not publish a resource.

With the local connector, use `open_session` only when the user explicitly asks to open a specific session in Codex or Claude. Pass the exact `projectId` and session `resourceId` from `list_sessions` or `list_local_resources`, the target `tool`, and the listed `expectedRevision` for a shared session. The session must be available in this Mac's Thencee library and its repository must be connected. Shared snapshots reflect the Mac's latest authorized sync. Opening in the original provider resumes existing history or creates one local copy on first open. Opening in the other provider starts a separate handoff. The default desktop destination opens a prefilled composer for review. A terminal destination can send the initial prompt immediately. Check the destination before repeating an unconfirmed launch.

## Privacy

The plugin sends what you ask Thencee's tools to read or save to the Thencee service you signed in to, within the projects, data types and permissions you approved. ENV content is excluded. See the [privacy policy](https://www.thencee.com/docs/privacy) and [terms](https://www.thencee.com/docs/terms).
