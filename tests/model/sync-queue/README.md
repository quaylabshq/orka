# Desktop sync queue model

Every background sync on the Mac goes through one SQLite table, `sync_queue`. The app, hooks and the running job itself can request or cancel a sync at any moment, and the worker can die at any moment. Tests check the orderings someone wrote down. This check tries every ordering of those steps for two projects and three jobs, and tells you whether a rule can break.

## What is checked

A TLA+ model of the queue, `SyncQueue.tla`, checked with TLC. Five rules hold for the code as written:

| Rule               | In plain words                                                                                                                                                                                                                                         | Harm if it breaks                                                                                                 |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| `RequestKept`      | A sync that was asked for stays queued until a job claimed after the request finishes, or the user cancels.                                                                                                                                            | A “Sync now” or a local change is silently dropped; teammates do not get it until something else triggers a sync. |
| `RequestRunnable`  | A request that arrives while a job runs can be picked up afterwards.                                                                                                                                                                                   | The request hides behind the running marker and is deleted with the finished job.                                 |
| `RunningIsReal`    | A project is marked running only while the worker really runs its job.                                                                                                                                                                                 | The queue panel shows a job that is not running, and a Cancel is sent to nothing.                                 |
| `CancelReachesRun` | A Cancel pressed while a job runs reaches that job at its next stage boundary, whatever requests were merged meanwhile.                                                                                                                                | Cancel appears to work and the job keeps uploading.                                                               |
| `CancelSticks`     | After a Cancel, with no new request, the job does not become runnable again. This includes a Cancel that lands after the job's last cancel check, a crash at any point, and a heartbeat's hint while the Cancel's hold lasts, which is no new request. | A sync the user stopped starts again by itself.                                                                   |

There are no open findings. The first run of this check found two ways a cancelled job could come back: a Cancel landing after `run_job`'s last `SyncQueue::cancelled` read, and a crash between the two writes `settle` used to make. Both were replayed against the real functions and fixed by making `settle` one transaction that reads the cancel, clears the markers and updates the row. The `settle_two_writes` and `settle_ignores_late_cancel` self-tests keep that fix from being undone unnoticed, alongside the Rust tests `a_cancel_after_the_last_check_still_stops_the_job` and `a_cancelled_job_stays_cancelled_when_settling_fails`. The `hint_ignores_cancel_hold` self-test keeps a heartbeat's hint, for a project that changed on the service, from restarting a sync someone cancelled while the Cancel's hold lasts, alongside the Rust test `a_change_on_the_service_doesnt_restart_a_cancelled_sync`.

## What is not checked

- Bounds: two projects, three claimed jobs per run. A pass covers the model at these bounds, not every size.
- The model is hand-written. It is only as good as its match to the code; see “Keep the model in step”.
- Not modelled: the workspace `*` job (it behaves as a project that cannot be cancelled), priorities and `requested_at` (they only order ready rows; the model lets any ready row go next), `attempts` and backoff lengths, the `syncOutage` hold beyond “a request may land in the future” and “an outage pushes other ready rows later”, the timer in `enqueue_due` (the model lets it request at any time, so its own check of a Cancel's hold isn't checked), progress keys, the workspace lock, and everything a job does while it runs (outbox, pull, files).
- Assumed: one worker at a time (the `daemon.lock` in `run_mode`), each SQLite transaction is atomic, and every claim identity is new.
- Only safety. Nothing here proves a queued job eventually runs.

## Run it

```sh
bun run verify:sync-queue
```

About 15 seconds. The first run downloads a pinned TLC (tla2tools 1.7.4) and, when no Java is installed, a pinned Temurin 21 runtime into `~/.cache/orka-verify`; both are verified by checksum. Nothing is installed system-wide.

Exit 0 and `Baseline matches.` means: the five rules hold, any recorded finding still fails (none are recorded now), and each self-test (one deliberately broken line) is still caught. Lines read:

- `OK` as expected.
- `KNOWN` a recorded finding still fails. Expected.
- `BROKEN` the code as written now breaks a rule that held. Treat as a bug until shown otherwise.
- `CHANGED` a recorded finding now holds. See “When a finding is fixed”.
- `BLIND` a self-test no longer fails. The rule or the model was weakened; fix that before trusting any pass.

`check.sh --trace RULE` prints TLC's counterexample for one rule. `check.sh --tools` prints the Java binary and the TLC jar the check uses.

## Does my change touch this?

```sh
tests/model/sync-queue/check.sh --drift
```

It lists covered files changed since the sync commit, committed or not. Covered code:

| Model action      | Code (all under `apps/mac/src-tauri/src/`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Request`         | `sync_queue.rs` `SyncQueue::merge`, the UPSERT behind `enqueue`, `request`, `request_at`, `enqueue_all`, `enqueue_due`, `accept_request`; also the sync requests a heartbeat hands out, `sync_heartbeat.rs` `answered()`, and the workspace sync `Heartbeat::refresh` requests for a joined project this Mac doesn't know                                                                                                                                                                                  |
| `Hint`            | `sync_heartbeat.rs` `hint()`, inside `answered()`'s IMMEDIATE transaction: `SyncQueue::queued`, `SyncQueue::held`, then `SyncQueue::request` for a project that changed on the service. It queues only a project with no row, and not while a Cancel's hold lasts; self-test `hint_ignores_cancel_hold`                                                                                                                                                                                                    |
| `Cancel`          | `sync_queue.rs` `SyncQueue::cancel` and `running`; it also starts the Cancel's hold (`syncCancelledAt`) when the project has a row                                                                                                                                                                                                                                                                                                                                                                         |
| `HoldEnds`        | no code; time passing the end of the hold, `SyncQueue::hold_end` (the Cancel's time plus the project's interval)                                                                                                                                                                                                                                                                                                                                                                                           |
| `Recover`         | `sync_queue.rs` `SyncQueue::recover`; called at the top of each tick in `sync.rs` `run_mode`                                                                                                                                                                                                                                                                                                                                                                                                               |
| `HeadlessRecover` | `sync.rs` `workspace_cycle`: `SyncQueue::recover` in a headless `--orka-sync` pass (with flags), from another process, while it holds `workspace.lock` exclusively. `run_next` holds that lock (shared for a project job) from before a job's claim until it settles, so this runs only while the worker runs no job. Added with quaylabshq/orka#413 (`fd040045`); self-test `headless_recover_unlocked`                                                                                                   |
| `NextTick`        | `sync.rs` `drain_queue` returning to the `run_mode` loop. It returns between jobs when nothing is ready, foreground work waits, `DRAIN` (60 s) is up, an update waits to install, or the background worker takes over from the foreground one (`stopping`), so rows may still be ready. The model already lets it return between any two jobs                                                                                                                                                              |
| `Claim`           | `sync_queue.rs` `SyncQueue::claim` and `next`, called from `run_next`                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `Decide`          | `sync.rs` `run_job`: the `SyncQueue::cancelled` read after `sync_job` returns; `sync_queue.rs` `SyncQueue::cancelled`                                                                                                                                                                                                                                                                                                                                                                                      |
| `Settle`          | `sync_queue.rs` `settle`: one IMMEDIATE transaction holding the `cancelled` read, `SyncQueue::clear` and the row update for each `Outcome`; Synced and Captured also end the Cancel's hold. The transaction first records the job for the heartbeat (`sync_heartbeat.rs` `finished`), in meta keys the model doesn't read. A settle whose transaction fails leaves what `Crash` before it leaves, and the next tick's `Recover` reruns the job; Rust test `a_job_whose_ending_cant_be_recorded_runs_again` |
| `SettleClear`     | no code; exists only for the `settle_two_writes` self-test                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `Crash`           | the process ending anywhere after a claim                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

**Sync commit:** `SYNC_COMMIT` in `check.sh`. Covered code has changed since the model was last edited, in quaylabshq/orka#426, #440, #444 and #412. Until someone confirms each action against that code and moves the sync commit, a pass covers the queue as the model describes it, and `check.sh --drift` lists the files to read.

Any new writer to `sync_queue`, or to the `syncClaim:`, `syncCancel:` and `syncCancelledAt:` meta keys, is covered code even if it lives in another file. Search for those names before deciding a change is out of scope.

## Keep the model in step

The check runs on the model, so a code change is only checked after the model says the same thing.

1. Run `check.sh --drift` and read the diff of each listed file since the sync commit.
2. For each changed step, change the matching action in `SyncQueue.tla`. One action is one SQLite transaction or one autocommit statement. If the code splits a transaction in two, split the action; if it joins two writes into one transaction, join the actions. Getting this wrong hides or invents races.
3. Run `check.sh`.
4. Move the sync commit forward (in `check.sh`) only after you have confirmed, action by action, that the model describes the code at the new commit. A passing run alone is not that confirmation.

Keep the `Mutant` branches. Each one mirrors a single broken line and proves its rule can still fail. If you remove or rewrite the line a mutant mirrors, replace the mutant with one that breaks the new code in the same way, and keep its entry in `MUTANTS` in `check.sh`.

## When a rule breaks

First decide whether the model or the code is wrong.

1. Get the path: `check.sh --trace RULE`, and read the path step by step.
2. Replay the path against the real functions, one call per step, as a scratch test in the `tests` module of `sync_queue.rs` (`queue_db`, `rows` and `interval` are the helpers there). Run it with `cargo test --manifest-path apps/mac/src-tauri/Cargo.toml <test name> -- --test-threads=1`.
3. If the real code does the same thing, it is a bug. Report it with the path in the code's words. Fix the code only if the task covers it.
4. If the real code does not, the model is wrong. Fix the action that differs from the code. Never weaken a rule, add a guard the code does not have, or add an exception to make a run pass.

A change that is meant to alter a rule (for example, Cancel should now keep earlier requests) needs the rule rewritten on purpose: say so in your report, update the table above, and add or adjust the mutant that proves the new rule can fail.

## Recording and retiring a finding

When the code really breaks a rule and the fix is out of scope, keep the main run honest: split the failing case into its own rule in the model (the main rule excludes it with a history variable, the new rule covers only it), add the new rule to `FINDINGS` in `check.sh`, and describe the counterexample in this file in the code's words. The check then prints `KNOWN` for it.

When the code is later fixed, update the model to match and run `check.sh`. The line turns to `CHANGED`. Remove the rule from `FINDINGS`, fold the case back into the main rule, update this file, and run again.

## Files

- `SyncQueue.tla` the model, with the code location in a comment on each action.
- `SyncQueue.cfg` bounds and the rules that must hold.
- `check.sh` the one command; holds the tool versions, the sync commit, the findings and the self-tests.
