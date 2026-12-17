# Exercise local agent control

Run this optional check from the repository root on a Mac with the desktop build prerequisites, Node 24 or later, and both agent CLIs installed. The versions exercised were 0.178.0 for the app-server and 2.1.349 for the streaming CLI. Pass absolute paths to the installed executables. Use unmodified executables without wrappers that inject account settings.

```sh
node scripts/live-session-probe/adapters.mjs "$APP_SERVER_CLI" "$STREAM_CLI"
```

The runner builds the native tests, creates disposable workspaces and provider homes, and starts a synthetic model on loopback. It needs no signed-in accounts, paid inference, team service, or second participant. The regular Rust test suite skips this integration case because it depends on those isolated settings.

Each adapter starts a session, detects the active writer, rejects duplicate control, and receives a partial reply. The test rejects an outdated steer, redirects the active response, interrupts the next turn, then confirms that a read and a one-file edit each require a separate local approval. A dummy file changes only inside the temporary workspace. Finally, the agent releases the session and a new child resumes the same ID with the original context.

A passing run covers the installed CLI protocols, tool restrictions and local lifecycle. Account eligibility, real model behavior, internet delivery and team permissions need separate checks.
