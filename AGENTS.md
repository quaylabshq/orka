# Working in this repository

Orka is an alpha macOS desktop app that shares project context between Codex and Claude Code. Read [CONTRIBUTING.md](CONTRIBUTING.md) before changing anything: it has the setup, the checks to run and the change conventions. This file only tells you where guidance lives.

## Layout

- `apps/mac/src`: the React interface and design system.
- `apps/mac/src-tauri/src`: native Rust for indexing, local state, Keychain, sync and packaging.
- `server/`: a reviewed export of the backend. `npm run check:repository` verifies every file against `server/source-manifest.json`, so do not edit it by hand.
- `vendor/`: the checksummed protocol package. Update it with `npm run backend:update`, never by editing its contents.
- `plugins/orka`: the user-facing Codex and Claude integration.
- `docs/`: start with [architecture](docs/architecture.md), [development](docs/development.md) and [verification](docs/verification.md).

## Skills

Maintainers keep engineering skills in `.claude/skills/` and `.agents/skills/`. Both folders are ignored by Git, so a fresh clone does not have them. Check whether they exist before relying on one.

When they are present, load `orka` first. It owns the engineering guidance and routes to the rest:

| Task                                  | Skill                                      |
| ------------------------------------- | ------------------------------------------ |
| Any code change or review             | `orka`, then `orka-code-quality`           |
| Desktop interface work                | `orka-frontend-shipping` and `orka-design` |
| Investigating an issue                | `orka-issue-investigate`                   |
| Reviewing or polishing a pull request | `orka-pr-review-test`, `orka-pr-polish`    |
| Before and after screenshots          | `orka-pr-screenshots`                      |
| A change to the background sync queue | `orka-verify-sync-queue`                   |
| An end-to-end feature, fix or review  | `superorka`                                |

When they are absent, CONTRIBUTING.md and `docs/` are the guidance. Do not guess at what a missing skill would have said.

## Before you report a change as done

- Run the checks in CONTRIBUTING.md that apply to what you touched, and say which ones you ran and which you did not.
- Browser fixtures simulate the native bridge. They do not establish Keychain, filesystem, sync or window behavior; see [verification](docs/verification.md) for what each kind of check proves.
- Leave existing uncommitted work alone, and never commit credentials, database copies, logs, plans or anything under `.orka/`.
