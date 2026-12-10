# Local development

## Start the desktop app

Use the [desktop quickstart](../README.md#develop). Run `bun run dev:profile` from the worktree root for a native window. `bun run dev` provides a browser-only renderer at `/onboarding-preview.html`.

## Multiple profiles and worktrees

The native launcher uses an isolated worktree profile, frontend port, and target directory. Use `bun run dev:profile -- --dry-run` to see the selected values or `bun run dev:profile -- --profile alice` to choose a named test profile. The `default` profile keeps its existing storage, Keychain and background-service identity.

Profiles isolate local app state. For account, native session, filesystem, or remote service tests, also use disposable accounts, tool homes, and distinct physical project folders. Disable a worktree profile's background sync before removing the worktree.

## Tests

Use the applicable [contributor checks](../CONTRIBUTING.md) and [verification layers](verification.md). The [public server guide](../server/README.md#direct-compose-and-development) covers independent backend and live-service fixtures.

## Updating the shared protocol

Maintainers with backend release artifacts run `bun run backend:update -- vX.Y.Z [release-directory]`. The updater verifies the artifact and imports only `@portable/protocol` into the desktop. `vendor/manifest.json` records provenance. For server code, follow the independent [canonical source import](../server/README.md#source-updates).

## Plugin native acceptance

Build the debug executable and run `bun run test:plugin-native`. The runner uses an isolated broker, a synthetic service, a test Keychain, and disposable agent homes. Use `python3 -B scripts/plugin-native-acceptance.py --binary <path>` to select another debug executable. See the [plugin guide](../plugins/orka/README.md).

## thencee CLI

`cli/` holds thencee, a standalone command-line client for machines without the desktop app, such as cloud agents and CI. It is its own Cargo workspace with its own lock file and doesn't depend on the desktop crate. Until it links the shared engine crates, it carries copies of the app functions it must match, and each copy names its source. Its golden fixtures come from a second copy, so they can't tell when the app changes. `cli/mirror.lock` does: it records a hash of each app item thencee copies, and `bun run check:repository` fails when one changes. Then make the same change to thencee's copy where it applies, regenerate the fixtures and run `bun scripts/cli-mirror.ts --update`; the [CLI guide](../cli/README.md#development) has the commands.

## Native session storage benchmark

Use `scripts/benchmark-session-storage.py` on macOS with a pinned base, repeated runs, and a separate output file. The harness measures the same synthetic session catalog, reads, exports, and retry fixtures across the two revisions.
