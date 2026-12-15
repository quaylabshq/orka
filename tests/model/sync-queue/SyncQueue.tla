----------------------------- MODULE SyncQueue -----------------------------
(***************************************************************************)
(* The desktop background sync queue: apps/mac/src-tauri/src/sync_queue.rs *)
(* and the worker around it in apps/mac/src-tauri/src/sync.rs.             *)
(*                                                                         *)
(* One row per project in the SQLite table `sync_queue`. One worker (the   *)
(* daemon lock in `run_mode` allows only one) claims a row, runs the job,  *)
(* and settles it. Any other connection (the app, a hook, the heartbeat,   *)
(* the job itself) can request a sync or cancel one at any moment, and the *)
(* worker can crash at any moment. Each action below is one SQLite         *)
(* transaction or one autocommit statement in the code, named next to it.  *)
(* The "cleared" worker position exists only for the "settle_two_writes"   *)
(* mutant.                                                                 *)
(*                                                                         *)
(* `not_before` is abstracted to three values, ordered                     *)
(*   "ready" (<= now)  <  "later" (a future time)  <  "running" (RUNNING). *)
(* The SQL `min(not_before, x)` is Min2 on that order.                     *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS
    Projects,   \* project ids, e.g. {"a", "b"}
    MaxClaims,  \* bound on how many jobs the worker claims in one run
    Mutant      \* "none" is the code as written; other values break one line

VARIABLES
    row,        \* sync_queue.not_before per project, or "none" for no row
    claim,      \* meta syncClaim:<project>, 0 for absent
    cancel,     \* meta syncCancel:<project>, 0 for absent
    nextClaim,  \* stands for uuid::Uuid::new_v4(): every claim is new
    pc,         \* where the worker is
    job,        \* the project the worker runs, "-" for none
    outcome,    \* the Outcome run_job returned, "none" before that
    hold,       \* meta syncCancelledAt:<project>, while its hold lasts
    \* History only. The code has no such fields; the rules below need them.
    owed,       \* a request was made and no later job or cancel has covered it
    fresh,      \* a request was made since the last claim or cancel
    stopped,    \* the user cancelled and has not requested since
    signalled   \* the user cancelled this job before its final cancel check

vars == <<row, claim, cancel, nextClaim, pc, job, outcome, hold,
          owed, fresh, stopped, signalled>>

NoJob == "-"
Rank(n) == CASE n = "ready" -> 1 [] n = "later" -> 2 [] n = "running" -> 3
Min2(a, b) == IF Rank(a) <= Rank(b) THEN a ELSE b
Outcomes == {"synced", "skipped", "deferred", "yielded", "outage", "cancelled"}

TypeOK ==
    /\ row \in [Projects -> {"none", "ready", "later", "running"}]
    /\ claim \in [Projects -> 0..MaxClaims]
    /\ cancel \in [Projects -> 0..MaxClaims]
    /\ nextClaim \in 1..(MaxClaims + 1)
    /\ pc \in {"tick", "drain", "run", "decided", "cleared"}
    /\ job \in Projects \cup {NoJob}
    /\ outcome \in Outcomes \cup {"none"}
    /\ hold \in [Projects -> BOOLEAN]
    /\ owed \in [Projects -> BOOLEAN]
    /\ fresh \in [Projects -> BOOLEAN]
    /\ stopped \in [Projects -> BOOLEAN]
    /\ signalled \in [Projects -> BOOLEAN]

Init ==
    /\ row = [p \in Projects |-> "none"]
    /\ claim = [p \in Projects |-> 0]
    /\ cancel = [p \in Projects |-> 0]
    /\ nextClaim = 1
    /\ pc = "tick"
    /\ job = NoJob
    /\ outcome = "none"
    /\ hold = [p \in Projects |-> FALSE]
    /\ owed = [p \in Projects |-> FALSE]
    /\ fresh = [p \in Projects |-> FALSE]
    /\ stopped = [p \in Projects |-> FALSE]
    /\ signalled = [p \in Projects |-> FALSE]

(***************************************************************************)
(* Any connection.                                                         *)
(***************************************************************************)

\* SyncQueue::merge, the single UPSERT behind enqueue, request, request_at,
\* enqueue_all and enqueue_due, and behind the workspace sync a heartbeat
\* requests for a joined project (Heartbeat::refresh in sync_heartbeat.rs).
\* `n` is "later" when a service hold or
\* request_at pushes the new not_before into the future. enqueue_due skips a
\* project while the hold of a cancel lasts; this action doesn't, so the
\* model doesn't check the timer's hold.
Request(p, n) ==
    /\ row' = [row EXCEPT ![p] =
                 IF @ = "none" THEN n
                 ELSE IF Mutant = "merge_keeps_not_before" THEN @
                 ELSE Min2(@, n)]
    /\ owed' = [owed EXCEPT ![p] = TRUE]
    /\ fresh' = [fresh EXCEPT ![p] = TRUE]
    /\ stopped' = [stopped EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<claim, cancel, nextClaim, pc, job, outcome, hold, signalled>>

\* hint() in sync_heartbeat.rs, inside answered()'s IMMEDIATE transaction,
\* for a project that changed on the service: SyncQueue::request queues it
\* only when it has no row (SyncQueue::queued) and no cancel's hold lasts
\* (SyncQueue::held). A hint during the hold isn't a new request.
Hint(p) ==
    /\ row[p] = "none"
    /\ ~hold[p] \/ Mutant = "hint_ignores_cancel_hold"
    /\ row' = [row EXCEPT ![p] = "ready"]
    /\ owed' = [owed EXCEPT ![p] = TRUE]
    /\ fresh' = [fresh EXCEPT ![p] = TRUE]
    /\ stopped' = [stopped EXCEPT ![p] = @ /\ hold[p]]
    /\ UNCHANGED <<claim, cancel, nextClaim, pc, job, outcome, hold, signalled>>

\* SyncQueue::cancel, one IMMEDIATE transaction. `running()` reads the claim.
\* A project with a row (`queued`) also starts the hold of the cancel: it
\* sets syncCancelledAt.
Cancel(p) ==
    LET isRunning == IF Mutant = "running_by_row"
                     THEN row[p] = "running"
                     ELSE claim[p] # 0
    IN  /\ IF isRunning
           THEN /\ cancel' = [cancel EXCEPT ![p] = claim[p]]
                /\ row' = [row EXCEPT ![p] = IF @ = "none" THEN "none" ELSE "running"]
           ELSE /\ cancel' = [cancel EXCEPT ![p] = 0]
                /\ row' = [row EXCEPT ![p] = "none"]
        /\ hold' = [hold EXCEPT ![p] = @ \/ row[p] # "none"]
        /\ owed' = [owed EXCEPT ![p] = FALSE]
        /\ fresh' = [fresh EXCEPT ![p] = FALSE]
        /\ stopped' = [stopped EXCEPT ![p] = TRUE]
        /\ signalled' = [signalled EXCEPT ![p] = @ \/ (job = p /\ pc = "run")]
        /\ UNCHANGED <<claim, nextClaim, pc, job, outcome>>

\* The clock passes a waiting row's not_before.
TimePasses(p) ==
    /\ row[p] = "later"
    /\ row' = [row EXCEPT ![p] = "ready"]
    /\ UNCHANGED <<claim, cancel, nextClaim, pc, job, outcome, hold,
                   owed, fresh, stopped, signalled>>

\* The clock passes the end of a cancel's hold: its syncCancelledAt plus the
\* project's sync interval (SyncQueue::hold_end).
HoldEnds(p) ==
    /\ hold[p]
    /\ hold' = [hold EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<row, claim, cancel, nextClaim, pc, job, outcome,
                   owed, fresh, stopped, signalled>>

(***************************************************************************)
(* The worker: run_mode -> drain_queue -> run_next -> run_job -> settle.   *)
(***************************************************************************)

\* What SyncQueue::recover leaves: a claimed row whose claim was cancelled is
\* deleted, any other claimed row is ready again, and no claim or cancel stays.
\* It keeps syncCancelledAt, so the hold of a cancel lasts.
Recovered ==
    /\ row' = [p \in Projects |->
                 IF /\ row[p] = "running"
                    /\ claim[p] # 0
                    /\ claim[p] = cancel[p]
                    /\ Mutant # "recover_keeps_cancelled"
                 THEN "none"
                 ELSE IF row[p] = "running" THEN "ready" ELSE row[p]]
    /\ claim' = [p \in Projects |-> 0]
    /\ cancel' = [p \in Projects |-> 0]

\* SyncQueue::recover, one transaction, at the top of every run_mode tick.
Recover ==
    /\ pc = "tick"
    /\ Recovered
    /\ pc' = "drain"
    /\ UNCHANGED <<nextClaim, job, outcome, hold, owed, fresh, stopped, signalled>>

\* SyncQueue::recover from a headless pass (`--orka-sync` with flags), in
\* workspace_cycle in sync.rs, from another process at any time. It holds the
\* workspace lock exclusively, and run_next holds it from before a job's claim
\* until the job settles, so it runs only while the worker runs no job.
HeadlessRecover ==
    /\ pc \in {"tick", "drain"} \/ Mutant = "headless_recover_unlocked"
    /\ Recovered
    /\ UNCHANGED <<nextClaim, pc, job, outcome, hold, owed, fresh, stopped, signalled>>

\* drain_queue returns and the loop in run_mode starts its next tick. It
\* returns between jobs: when nothing is ready, foreground work waits, its
\* minute (DRAIN) is up, an update waits to install, or the background
\* worker takes over from the foreground one (`stopping`). Rows may still be
\* ready; the next tick drains them.
NextTick ==
    /\ pc = "drain"
    /\ pc' = "tick"
    /\ UNCHANGED <<row, claim, cancel, nextClaim, job, outcome, hold,
                   owed, fresh, stopped, signalled>>

\* SyncQueue::claim, one IMMEDIATE transaction. Any ready row may be next;
\* priority only orders them.
Claim(p) ==
    /\ pc = "drain"
    /\ row[p] = "ready"
    /\ nextClaim <= MaxClaims
    /\ row' = [row EXCEPT ![p] = "running"]
    /\ claim' = [claim EXCEPT ![p] = nextClaim]
    /\ nextClaim' = nextClaim + 1
    /\ job' = p
    /\ pc' = "run"
    /\ fresh' = [fresh EXCEPT ![p] = FALSE]
    /\ signalled' = [signalled EXCEPT ![p] = FALSE]
    /\ UNCHANGED <<cancel, outcome, hold, owed, stopped>>

\* run_job's final `SyncQueue::cancelled` read (sync.rs). A matching cancel
\* makes the outcome Cancelled; otherwise the job's own result stands.
\* "outage" is an Err that `outage()` accepts; "deferred" covers Deferred
\* and every other Err; "synced" covers Synced and Captured.
Decide(o) ==
    /\ pc = "run"
    /\ outcome' = IF claim[job] # 0 /\ claim[job] = cancel[job] THEN "cancelled" ELSE o
    /\ pc' = "decided"
    /\ UNCHANGED <<row, claim, cancel, nextClaim, job, hold,
                   owed, fresh, stopped, signalled>>

\* settle, one IMMEDIATE transaction: read whether a cancel names this
\* claim, delete the claim and its cancel (SyncQueue::clear), and apply the
\* outcome to the row. A matching cancel overrides the job's own outcome.
\* An outage also pushes other ready rows to the shared retry time; `held`
\* is the set it reaches (capture-only projects are exempt). Synced and
\* Captured also end the hold of a cancel: they delete syncCancelledAt.
\* The transaction first records the job for the heartbeat
\* (sync_heartbeat.rs `finished`), in meta keys this model doesn't read. A
\* settle whose transaction fails rolls back. While another process holds
\* the database, it leaves what a crash before it leaves: run_next returns
\* the error, drain_queue returns, and the next tick's Recover makes the row
\* ready again. That is Crash, then Recover. Any other failure puts the job
\* back (sync_queue.rs `put_back`): a second settle, without `finished`, as
\* for an Err. That is this action with "deferred", which Decide may
\* already choose. A job whose start (`Start::of`) fails is put back the
\* same way before it runs: Claim, Decide("deferred"), Settle.
Settle(held) ==
    /\ \/ pc = "decided" /\ Mutant # "settle_two_writes"
       \/ pc = "cleared"
    /\ LET eff == IF /\ claim[job] # 0
                     /\ claim[job] = cancel[job]
                     /\ Mutant # "settle_ignores_late_cancel"
                  THEN "cancelled" ELSE outcome
           mine == row[job]
           after ==
             CASE eff \in {"synced", "skipped", "cancelled"} ->
                    IF mine = "running" \/ Mutant = "unfenced_delete" THEN "none" ELSE mine
               [] eff = "yielded" ->
                    IF mine = "none" THEN "none" ELSE "ready"
               [] eff \in {"deferred", "outage"} ->
                    IF mine = "none" THEN "none" ELSE Min2(mine, "later")
       IN  /\ row' = [p \in Projects |->
                        IF p = job THEN after
                        ELSE IF eff = "outage" /\ p \in held /\ row[p] = "ready"
                             THEN "later"
                             ELSE row[p]]
           /\ owed' = [owed EXCEPT ![job] =
                         IF eff \in {"synced", "skipped", "cancelled"} THEN fresh[job] ELSE @]
           /\ hold' = [hold EXCEPT ![job] = IF eff = "synced" THEN FALSE ELSE @]
    /\ IF Mutant = "settle_skips_clear"
       THEN UNCHANGED <<claim, cancel>>
       ELSE /\ claim' = [claim EXCEPT ![job] = 0]
            /\ cancel' = [cancel EXCEPT ![job] = 0]
    /\ pc' = "drain"
    /\ job' = NoJob
    /\ outcome' = "none"
    /\ UNCHANGED <<nextClaim, fresh, stopped, signalled>>

\* Only under the "settle_two_writes" mutant: the claim and cancel are
\* deleted in a write of their own, before the row is updated.
SettleClear ==
    /\ Mutant = "settle_two_writes"
    /\ pc = "decided"
    /\ claim' = [claim EXCEPT ![job] = 0]
    /\ cancel' = [cancel EXCEPT ![job] = 0]
    /\ pc' = "cleared"
    /\ UNCHANGED <<row, nextClaim, job, outcome, hold, owed, fresh, stopped, signalled>>

\* The worker process dies. SQLite keeps what was committed; the worker's
\* memory of the job is gone. The next run_mode starts with a tick.
Crash ==
    /\ pc # "tick"
    /\ pc' = "tick"
    /\ job' = NoJob
    /\ outcome' = "none"
    /\ UNCHANGED <<row, claim, cancel, nextClaim, hold, owed, fresh, stopped, signalled>>

Next ==
    \/ \E p \in Projects, n \in {"ready", "later"} : Request(p, n)
    \/ \E p \in Projects : Hint(p)
    \/ \E p \in Projects : Cancel(p)
    \/ \E p \in Projects : TimePasses(p)
    \/ \E p \in Projects : HoldEnds(p)
    \/ Recover
    \/ HeadlessRecover
    \/ NextTick
    \/ \E p \in Projects : Claim(p)
    \/ \E o \in Outcomes \ {"cancelled"} : Decide(o)
    \/ SettleClear
    \/ \E held \in SUBSET Projects : Settle(held)
    \/ Crash

Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* The rules.                                                              *)
(***************************************************************************)

\* A sync that was asked for is never silently dropped: its queue row stays
\* until a job claimed after the request finishes, or the user cancels.
RequestKept == \A p \in Projects : owed[p] => row[p] # "none"

\* A request made while a job runs can be picked up afterwards: it never
\* sits behind the RUNNING marker of the job it arrived during.
RequestRunnable == \A p \in Projects : fresh[p] => row[p] \in {"ready", "later"}

\* A project is marked running only while the worker really runs its job.
\* (After a crash the marks wait for the next tick's recover.)
RunningIsReal ==
    pc # "tick" =>
        \A p \in Projects : (claim[p] # 0 \/ row[p] = "running") => job = p

\* A cancel pressed while a job runs reaches that job: the marker the job
\* reads at its next stage boundary matches its claim, whatever was merged.
CancelReachesRun ==
    \A p \in Projects :
        (signalled[p] /\ job = p /\ pc = "run") =>
            (claim[p] # 0 /\ cancel[p] = claim[p])

Quiet(p) == row[p] \in {"none", "running"}

\* After a cancel, with no new request, the project's job does not become
\* runnable again: not when the cancel lands after the job's final cancel
\* check, not when the worker dies at any point, and not by a heartbeat's
\* hint while the cancel's hold lasts.
CancelSticks == \A p \in Projects : stopped[p] => Quiet(p)
=============================================================================
