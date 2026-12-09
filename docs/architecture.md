# Architecture

- `apps/mac/src` renders the React interface and calls native commands through the Tauri bridge. The [design system](design-system/style-guide.md) governs the desktop.
- `apps/mac/src-tauri/src` owns indexing, SQLite state, Keychain authentication, import and export, background synchronization, and native windows and packaging. It owns the sync loop.
- `vendor/` supplies the checksummed desktop client protocol. Use the [protocol update procedure](development.md#updating-the-shared-protocol). The public [server snapshot](../server/README.md#source-updates) is a separate workspace and reviewed export of the canonical backend. Cloud and self-hosted deployments share desktop contracts.
- [The Orka plugin](../plugins/orka/README.md) exposes user-facing context and sharing operations through the desktop broker.

## Data flow

The native daemon indexes selected categories and uses a persistent outbox and project cursor to resume synchronization. Viewing a resource from the separate private local catalog does not queue publication. Share and pull operations follow current server authorization and the user’s settings. See [the security model](security-model.md) and [governed sharing](governed-sharing.md).

## Project lifecycle

Local and shared resource identities remain separately scoped to the account, service and project. Disconnecting a source retains local files and shared history. The [usage guide](usage.md) describes connecting, sharing and reviewing changes.

## Native modules

Entry points and commands live in the Tauri workspace. Keep account and project workflows in their dedicated hooks and use the shared command bridge rather than calling Tauri from feature components. Test native contracts with [the applicable checks](verification.md).

## Sync engine boundary

The sync engine covers indexing, local state, sync and the assistant integrations it serves. It will move into crates that other hosts share, so its modules reach the desktop app through `host.rs` rather than calling it directly. Each entry point registers a host and sets the data folders before any data access: the base folder and the folder of its profile. Data access fails until the profile's folder is set, so a host that sets only the base folder cannot read the default profile's data by mistake. Tests have no entry point and use `ORKA_TEST_HOME`. The host supplies bearer tokens, account change and usage hooks, ENV and update state, the profile name and the executable that hooks call. Long-running engine commands report progress through callbacks and run on tokio.

[The engine boundary check](../scripts/check-engine-boundary.ts) lists the engine and desktop modules. Engine code may not use Tauri, `commands` or a desktop module, although the `#[tauri::command]` wrappers an engine module exposes may use Tauri types. The check also lists the desktop references that remain, with the number of places that use each and the reason, so a new place fails it. Run it with `bun run check:engine-boundary`.
