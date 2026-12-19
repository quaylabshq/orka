# Thencee plugin for OpenAI's plugin directory

OpenAI lists a plugin once for ChatGPT and Codex. This folder builds the ZIP that is uploaded there from the [Thencee plugin](../thencee/README.md): its icon and the skills in [the desktop package](../thencee-desktop/skills), which include the local handoff, with a root `plugin.json` in the Agent Plugins format and an `mcp.json` that names Hosted MCP. It connects to Thencee Cloud, and the person signs in from ChatGPT or Codex. The package holds nothing that runs.

```sh
node plugins/thencee-openai/scripts/package.mjs
```

The ZIP is written to `artifacts/thencee-openai-plugin-<version>.zip`. The command uploads nothing, and it ends by listing what the package still needs before it can be submitted for review.

## What is here

- `openai.json` holds what only OpenAI reads: the listing text, the release notes, and the Hosted MCP address with its sign-in addresses. The name, version, description, author and license come from the plugin's own manifest.
- `review.draft.json` holds five positive and three negative review cases. They are drafts: nobody has run them with a reviewers' test account. Once they have been run and corrected, save the file as `review.json`, add `demo_recording_url`, and the packager includes it.
- `scripts/package.mjs` checks the listing against the limits OpenAI documents and builds the ZIP.

Reviewers' sign-in details are entered in OpenAI's dashboard. Never put them in this folder.

## Before submitting

The package still needs a public customer support page for `supportURL`, the review cases run with a test account that holds sample data, and a recorded walkthrough. The service needs to answer OpenAI's domain check at `https://mcp.thencee.com/.well-known/openai-apps-challenge` and to offer the account's verified email address through an OpenID Connect UserInfo address.
