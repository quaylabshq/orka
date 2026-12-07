# Contributing to Orka

Orka is an alpha macOS desktop application. Discuss substantial behavior or protocol changes in an issue before implementing them. Small fixes can go directly to a pull request.

## Setup

Run commands from the repository root. Install bun with `scripts/install-bun.sh ~/.bun/bin` (the pinned build in `package.json`), Node.js 24+ for Playwright (CI uses `.node-version`), Rust, Apple's Command Line Tools and [hk](https://hk.jdx.dev) 2.15+ (`brew install hk`), then run `bun install`. It installs git hooks: pre-commit formats and lints staged files, and pre-push runs `scripts/ci-checks.sh`, the same check CI runs. No private repository, registry credentials, Docker stack, or database is required for desktop development. See [local development](docs/development.md).

The self-hosted server is a separate workspace in `server/`. Follow its
[development and verification instructions](server/README.md#direct-compose-and-development).
Running the Compose server requires Docker, a shell and OpenSSL; backend source
development additionally needs Node.js and PostgreSQL test binaries.

## Before submitting

Run the checks relevant to your changes. `scripts/ci-checks.sh` runs the repository check, lint, format, types, unit tests and build at once, as CI does, and lists every failure:

```sh
scripts/ci-checks.sh
bunx playwright install chrome
bun run test:ui
cargo fmt --manifest-path apps/mac/src-tauri/Cargo.toml --check
cargo test --locked --manifest-path apps/mac/src-tauri/Cargo.toml
cargo clippy --locked --manifest-path apps/mac/src-tauri/Cargo.toml --all-targets -- -D warnings
bun run licenses:check
```

Browser tests use Google Chrome on macOS and Playwright Chromium on Linux. Native tests run on macOS. `bun run test:profiles` checks isolated desktop profiles without a service. `bun run test:native-smoke` additionally requires a compatible installed Codex executable; see [session compatibility](docs/session-compatibility.md). Live service and physical two-Mac checks remain separate [release gates](docs/release-checklist.md).

## Change conventions

- Run `bun fmt` and keep `bun lint` and `bun fmt --check` passing.
- Keep native request lifetimes and account/project workflows in their dedicated hooks. Bind asynchronous results to the selected resource and revision, clear stale content, and provide retries for failed reads.
- Call native commands through `invoke` in `apps/mac/src/components/platform/product-command.ts`. When you register a command in `main.rs`, add its name to `native-command.ts`; lint and `bun test` enforce both.
- Renderer components live in feature folders under `apps/mac/src/components`. App entry points compose features. Shared controls in `ui` and the native bridge in `platform` stay below feature code. The `orka/feature-boundaries` options in `.oxlintrc.json` list allowed folder dependencies. The file-level exceptions preserve the loading region's dependency on the Settings permission draft helper and the snapshot's type-only dependency on the onboarding model. Put new components in a configured feature folder and explain any new dependency.
- `scripts/lint-rules.js` holds renderer rules that each encode a recurring review finding. When a rule reports, use the component or classifier it names. Add a file to an allowlist in `.oxlintrc.json` only with a stated reason.
- Keep changes focused and reuse existing protocol schemas, native contracts, and UI components.
- Read the [style guide](docs/design-system/style-guide.md) and the [design gate](docs/design-system/design-gate.md) before changing the interface, then the [components](docs/design-system/components.md). State the design tier in the pull request.
- Preserve app identifiers, Keychain services, account storage, and sync contracts unless an explicit migration accompanies the change.
- Cover behavior changes at the relevant boundary using synthetic fixtures and isolated native homes.
- Keep lockfiles committed. Never commit credentials, database copies, logs, build outputs, or native session history.
- Keep server dependencies and deployment tooling in `server/`, outside the desktop dependency graph. `check:repository` verifies protocol-only desktop vendoring and the imported server source manifest. Maintainers coordinate server changes through the [canonical backend export](server/README.md#source-updates).
- Describe what changed, why, and which checks ran in the pull request.

## Reporting problems

Use a minimal synthetic example and review screenshots and logs before attaching them. For vulnerabilities or accidental credential exposure, follow [SECURITY.md](SECURITY.md).
