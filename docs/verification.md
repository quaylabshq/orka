# Verification and limitations

Run checks against the exact source revision being evaluated. Historical private-repository results do not establish that a new public snapshot passes.

## Desktop checks

The public checks cover repository boundaries and protocol checksums, TypeScript, lint and formatting, client unit tests, the production frontend build, browser UI flows, Rust formatting/tests/Clippy, and a native debug app build. Browser fixtures simulate the service and Tauri bridge; they do not establish live sign-in or sync behavior.

Run `bun run test:folder-identity` with a native debug build, Go, Git and Docker.
The test creates two disposable accounts and five repositories, attaches by
path, and checks memory sync in both directions with a local PostgreSQL service.
It simulates authentication and GitHub responses. It checks the first-sync
delay before advancing the local timer. Set `ORKA_TEST_SERVER_ROOT` to run
the same test with another server checkout.

### Design system check

`bun run check:design-system` runs in `scripts/ci-checks.sh`. It counts, per file in `apps/mac/src`, literal colors, radii, font sizes, shadows and durations, raw spacing, `@apply`, icon imports outside `lucide-react`, raw `<button>` elements and inline `style={{...}}` objects. A failure lists each file over its limit and what to use instead. [The baseline](../tests/design-system.baseline.json) records the violations that already exist. The check fails when a file has more than its baseline allows, and also when it has fewer. After removing violations, lower the baseline with `bun run check:design-system --prune` and commit the result. Pruning never raises a count, and it records a newly added rule in full the first time. Raising one means editing the baseline by hand and giving the reason in the PR.

`bun run test:profiles` exercises isolated desktop profiles, callback routing, local settings, and background-agent state. `bun run test:native-smoke` uses an isolated Codex home without running a model turn and requires an installed compatible Codex executable.

The public `server/` workspace has separate build, type, lint, unit, PostgreSQL integration and final-image checks. Its CI builds the OSS image from source and exercises the public Compose configuration with real GoTrue, captured mail, membership isolation, blobs and backup/restore. Desktop checks remain independent. These checks do not establish public DNS/TLS, real provider delivery, external OAuth consent or signed-app handoff; record those separately for an actual deployment.

## Release acceptance

Use the [release checklist](release-checklist.md) for live service and physical two-Mac verification. In particular, native desktop sidebar insertion/removal and active-session protection need checks with the actual supported Codex and Claude Desktop versions.

A source release does not establish a stable binary release. Development downloads are ad-hoc signed. A notarized installer additionally requires Apple acceptance, stapling, signature verification, and Gatekeeper checks; see [manual builds](manual-builds.md).
