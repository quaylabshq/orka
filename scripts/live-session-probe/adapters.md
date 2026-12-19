# Exercise local agent control

## Isolated native tools

Run this optional check from the repository root on a Mac with the desktop build prerequisites, Node 24 or later, and both agent CLIs installed. The versions exercised were 0.178.0 for the app-server and 2.1.349 for the streaming CLI. Pass absolute paths to unmodified executables without wrappers that inject account settings.

```sh
node scripts/live-session-probe/adapters.mjs "$APP_SERVER_CLI" "$STREAM_CLI"
node scripts/live-session-probe/shared-thread.mjs "$APP_SERVER_CLI"
node scripts/live-session-probe/peer.mjs "$STREAM_CLI"
```

The runner builds the native tests and starts a synthetic model on loopback. Each case gets a disposable provider home, permission settings and workspace. The test needs no signed-in account or paid inference. The regular Rust test suite skips this case because it depends on that isolation.

Each provider runs once with ordinary permissions and once with full access set in its temporary owner profile. The test verifies exact prompt text, stale steer rejection, interruption and delivery of partial replies through native events. The model requests a native read and an edit to a dummy file. In ordinary mode the write waits for a local, single-use approval. In full access mode the provider handles the edit directly. The test also exercises duplicate control rejection, handover through the local catalog, and reopening the same conversation with its original mode.

**Continue here** stops only the selected turn on a verified shared connection and resumes the same thread. With a private writer, it forks saved history immediately in the original folder. The tests hold the original reply open until the fork receives its first prompt. They check that a late reply stays in the original, permissions carry over, approvals and image input work, and the next prompt is delivered once after Stop.

The shared-thread test connects during a turn, sends from each surface, checks steering, attachments and file approval, then detaches while the original window keeps working. It also checks that a new local conversation can use a compatible shared server. A server with different account or tool settings is ineligible.

The peer test sends plain text into a running session through its local inbox and checks the reply and native follow-up share one transcript. Attachments, approvals, settings and interruption stay in the original window. The recipient can hold or reject incoming messages. An inbox acknowledgment alone does not confirm delivery. Live waits for the matching message in the saved conversation and never automatically resends an uncertain delivery.

## Optional subscription check

With both local CLIs already signed in to subscriptions, this separate check opens idle sessions in temporary directories using the existing native logins. It sends no prompts, approves no actions and reports only the account category and readiness. A CLI may record an empty session in its normal history.

```sh
env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u ANTHROPIC_AUTH_TOKEN -u ORKA_TEST_HOME \
  LIVE_VERIFY_SUBSCRIPTION=1 cargo test --locked --manifest-path apps/mac/src-tauri/Cargo.toml \
  live_runtime::tests::subscription_handshake_only -- --ignored --exact --nocapture
```

These checks cover native control and login detection. Real model responses, internet delivery, team permissions and account eligibility require separate verification.
