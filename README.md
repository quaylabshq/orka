<p align="center">
  <img src="docs/assets/thencee-icon@2x.png" width="88" height="88" alt="Thencee app icon">
</p>

<h1 align="center">Thencee</h1>

<p align="center"><strong>A multiplayer app for AI coding tools.</strong></p>

<p align="center">
  <a href="https://github.com/quaylabshq/thencee/releases"><img src="https://img.shields.io/github/v/release/quaylabshq/thencee?include_prereleases&amp;filter=v*&amp;sort=semver&amp;label=desktop&amp;color=5266b8" alt="Latest desktop release, including alphas"></a>
  <a href="https://github.com/quaylabshq/thencee/actions/workflows/ci.yml"><img src="https://github.com/quaylabshq/thencee/actions/workflows/ci.yml/badge.svg?branch=main" alt="Checks on main"></a>
  <a href="https://github.com/quaylabshq/thencee/releases"><img src="https://img.shields.io/badge/macOS-12%2B-555555" alt="macOS 12 or later"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPLv3-555555" alt="GPLv3 license"></a>
</p>

<p align="center">
  <a href="https://www.thencee.com/download"><strong>Download for macOS</strong></a> ·
  <a href="https://www.thencee.com/">Website</a> ·
  <a href="https://www.thencee.com/docs">Documentation</a>
</p>

Your AI doesn’t know what your teammate’s AI knows. You copy and paste to keep them on the same page.

Thencee is an open-source macOS app for developers on fast-moving software teams. It shares a project’s memories, skills, and coding sessions with your teammates and the AI coding tools they use. Use Thencee Cloud or run the server yourself. Your code stays in Git.

## What you can do

- **Stop explaining the same project.** Memories and instructions written in one tool are available to your teammates and their tools.
- **Reuse what works.** Share a skill once, with its whole folder, and anyone on the project can run it.
- **See why a decision was made.** Read a teammate’s session to see what was tried and what changed, or open it in the tool it came from.
- **Choose what is shared.** Each kind of item stays on this Mac, goes to your private cloud, or is shared with the team. You can set this per project.
- **Work in parallel.** A frontend developer and a backend developer can work on separate tasks in the same project and build on the same decisions.

## Get started

1. [Download the universal DMG](https://www.thencee.com/download), open it, and drag Thencee into **Applications**. It runs on Apple Silicon and Intel Macs with macOS 12 or later.
2. Open Thencee and sign in with GitHub or your email. To use your own server, choose **Connect to your server**.
3. Choose the projects to add. Thencee looks for projects you’ve used with Claude Code and Codex.
4. Choose what to share: memories, skills, and sessions.
5. Connect your AI coding tools, then invite your team.

Claude Code and Codex connect from the app. For Cursor, GitHub Copilot, Gemini CLI, Windsurf, Cline, OpenCode, and Zed, Thencee gives you a setup prompt to paste into the tool.

Nothing is shared until you choose it. See [sharing controls](docs/selective-sharing.md) and the [data and security model](docs/security-model.md).

Thencee is **alpha software**. Syncing a session between tools has the limits described in [session compatibility](docs/session-compatibility.md).

## Use it from the command line

The `thencee` CLI brings a project’s shared items into a Git checkout and shares one local item back. It works without the desktop app.

```sh
npx thencee --help
```

See the [CLI guide](cli/README.md).

## Self-host

Run the server with Docker Compose, Git, and OpenSSL. You don’t need a Thencee Cloud account. To try it on this computer:

```sh
git clone https://github.com/quaylabshq/thencee.git
cd thencee/server
sh ./orka-server setup --local --email you@example.com
sh ./orka-server credentials
```

Use your email as the login name; no email is sent. In Thencee, choose **Connect to your server**, enter `http://127.0.0.1:8080`, and sign in with the credentials shown. Local mode can be reached only from this computer.

The [server guide](server/README.md) covers prerequisites, [hosting for your team over HTTPS](server/README.md#run-a-server-for-your-team), [installing from an image](server/README.md#operator-releases), backups, and upgrades.

## Develop

On macOS, install Node.js 24+, jq, Rust, Apple’s Command Line Tools, and hk 2.15+ (`brew install hk`). Install the pinned Bun build with `scripts/install-bun.sh ~/.bun/bin`. `bun install` also installs the Git hooks.

```sh
git clone https://github.com/quaylabshq/thencee.git
cd thencee
bun install
bun run dev:profile
```

- `bun run dev` serves the interface in a browser. Open `/onboarding-preview.html` there to preview onboarding. The workspace and native features need Tauri.
- `scripts/ci-checks.sh` runs the same checks as CI. The pre-push hook runs them too, without CI’s time limits.
- `bun run mac` builds the app and the DMG.

[Development guide](docs/development.md) · [Contributing and checks](CONTRIBUTING.md) · [Architecture](docs/architecture.md) · [Manual builds](docs/manual-builds.md) · [Plugins](plugins/thencee/README.md)

---

[GNU GPL version 3 only](LICENSE) · [Contributors](AUTHORS.md) · [License notices](THIRD_PARTY_NOTICES.md) · [Report a vulnerability](SECURITY.md)
