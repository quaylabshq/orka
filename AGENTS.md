# Working in this repository

Orka is an alpha macOS desktop app (Tauri: React renderer in `apps/mac/src`, Rust in `apps/mac/src-tauri/src`) that shares project context between Codex and Claude Code. `server/` and `vendor/` are checksummed imports; do not edit them by hand.

Before reporting a change as done, run the checks that cover what you touched (`npm run lint`, `npm run typecheck`, `npm test`, `npm run test:ui`, `npm run build`, and the `cargo` checks for Rust) and say which ran. Lint and tests encode the repository's rules; when one fails, follow the path its message names instead of suppressing it.

Judgment the checks cannot make:
- Browser tests simulate the native bridge. They do not prove Keychain, filesystem, sync or window behavior.
- Test the states that can co-occur (loading, failure, retry, permission, long content, compact window), not only the happy path.
- Leave unrelated uncommitted work alone.
