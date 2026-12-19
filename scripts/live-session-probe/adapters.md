# Exercise local agent control

## Isolated native tools

Run this optional check from the repository root on a Mac with the desktop build prerequisites, Node 24 or later, and both agent CLIs installed. The versions exercised were 0.178.0 for the app-server and 2.1.349 for the streaming CLI. Pass absolute paths to unmodified executables without wrappers that inject account settings.

```sh
node scripts/live-session-probe/adapters.mjs "$APP_SERVER_CLI" "$STREAM_CLI"
```

The runner builds the native tests and starts a synthetic model on loopback. Each case gets a disposable provider home, permission settings and workspace. The test needs no signed-in account or paid inference. The regular Rust test suite skips this case because it depends on that isolation.

Each provider runs once with ordinary permissions and once with full access set in its temporary owner profile. The test verifies exact prompt text, stale steer rejection, interruption and delivery of partial replies through native events. The model requests a native read and an edit to a dummy file. In ordinary mode the write waits for a local, single-use approval. In full access mode the provider handles the edit directly. The test also exercises duplicate control rejection, handover through the local catalog, and reopening the same conversation with its original mode.

A second handover starts while the original is answering. Move control must create a separate session in the same folder, preserve the saved conversation and keep the reviewed permissions even if the local default changed. The test sends a prompt in each window and checks that later replies stay in their respective histories.

## Optional subscription check

With both local CLIs already signed in to subscriptions, this separate check opens idle sessions in temporary directories using the existing native logins. It sends no prompts, approves no actions and reports only the account category and readiness. A CLI may record an empty session in its normal history.

```sh
env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u ANTHROPIC_AUTH_TOKEN -u ORKA_TEST_HOME \
  LIVE_VERIFY_SUBSCRIPTION=1 cargo test --locked --manifest-path apps/mac/src-tauri/Cargo.toml \
  live_runtime::tests::subscription_handshake_only -- --ignored --exact --nocapture
```

These checks cover native control and login detection. Real model responses, internet delivery, team permissions and account eligibility require separate verification.
