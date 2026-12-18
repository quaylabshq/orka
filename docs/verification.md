# Verification and limitations

Run checks against the exact source revision being evaluated. Historical private-repository results do not establish that a new public snapshot passes.

## Desktop checks

The public checks cover repository boundaries and protocol checksums, TypeScript, lint and formatting, client unit tests, the production frontend build, browser UI flows, Rust formatting/tests/Clippy, and a native debug app build. Browser fixtures simulate the service and Tauri bridge; they do not establish live sign-in or sync behavior.

`bun run test:profiles` exercises isolated desktop profiles, callback routing, local settings, and background-agent state. `bun run test:native-smoke` uses an isolated Codex home without running a model turn and requires an installed compatible Codex executable.

The public `server/` workspace has separate build, type, lint, unit, PostgreSQL integration and final-image checks. Its CI builds the OSS image from source and exercises the public Compose configuration with real GoTrue, captured mail, membership isolation, blobs and backup/restore. Desktop checks remain independent. These checks do not establish public DNS/TLS, real provider delivery, external OAuth consent or signed-app handoff; record those separately for an actual deployment.

## Driving the renderer

`bun run verify:ui` starts the renderer in Chrome on one of the fixtures in `tests/ui/fixtures`, drives it by role and accessible name, and saves evidence in `artifacts/verify/<run>/`. Run it without arguments for every command.

```sh
bun run verify:ui fixtures
bun run verify:ui launch --fixture settings
bun run verify:ui doctor
bun run verify:ui click --role button --name "Sync & startup" --exact
bun run verify:ui snapshot --path settings/sync.aria.txt
bun run verify:ui screenshot --path settings/sync.png
bun run verify:ui stop
```

Require every `doctor` line to say `ok` before driving, and relaunch after editing source. Take a snapshot to learn a screen's names. A proof follows the user's path from a normal entry point, captures the state before and after the action, and names the fixture, viewport and revision that `doctor` prints. For an action that reaches the native side, add the recorded command and arguments, read with `eval` from the call log the fixture keeps on `window`. For a layout claim, capture 1160x800 and 900x640. Look at each screenshot before citing it.

## Sync queue model

`bun run verify:sync-queue` model-checks the background sync queue with TLA+ in about 20 seconds and runs in Checks. Read [the model's guide](../tests/model/sync-queue/README.md) before changing `sync_queue.rs` or the queue calls in `sync.rs` and `sync_heartbeat.rs`.

## Release acceptance

Use the [release checklist](release-checklist.md) for live service and physical two-Mac verification. In particular, native desktop sidebar insertion/removal and active-session protection need checks with the actual supported Codex and Claude Desktop versions.

A source release does not establish a stable binary release. Development downloads are ad-hoc signed. A notarized installer additionally requires Apple acceptance, stapling, signature verification, and Gatekeeper checks; see [manual builds](manual-builds.md).
