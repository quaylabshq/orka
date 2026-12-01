# Memory consolidation with JEV

## Learned-memory sync

Orka compares the uploader’s base snapshot, the accepted memory and the incoming text under the project transaction lock. It applies independent additions and uncontested deletions locally in the planner, and deduplicates identical edits. Replacements, overlapping changes and different concurrent insertions at the same position go to JEV. The provider receives the base, current and incoming text of each disputed span in a batch. It also receives whether the server has the common base and which text came from the shared head or the submitted edit. These roles travel with their text when Orka reverses the input order. The instructions ask JEV to compare both edits against the base, distinguish their subjects and scopes, and preserve binding exceptions. The prompt asks JEV to keep one copy of equivalent facts. Contradictions in unrelated files or independent additions at different positions fall outside this comparison.

A curated memory can bind to another readable memory in its repository and scope through `memory.mirrorOf` when it is created. Its file must match the source revision exactly. When the source and proposed data agree the write records the source resource ID and revision. Stored Markdown remains compatible with ordinary clients. Resource or server arrival times alone do not establish which wording is authoritative.

The server uses JEV 1.13.0 for eligible disputed passages. It can keep the accepted text, use the incoming text, retain both compatible values, or abstain. An abstention creates a quiet hold. Intermediate decisions require agreement with a second presentation in which the versions trade places, under the same five-second deadline. A provider failure leaves the original upload queued for retry.

### Quiet holds

An ambiguous learned-memory upload saves the original submission and both complete alternatives in the existing governance store. Uncontested edits are retained in both variants. The active resource stays at its previously accepted revision. There is no owner task or decision notification. The author and authorized project owner can inspect the retained versions by the original request ID. Ordinary suggestions for publication and governed instruction files keep their existing permission checks.

The server omits the disputed memory and its derived context from agent context while a publisher's hold is outstanding. A hold from a suggestion-only author cannot suppress an accepted memory. Sync returns the currently visible affected resource IDs in `heldMemoryIds`. This list is authoritative after permission changes or a later source update.

Each retained conflict records an evidence score. A score of `0` means there is no matching evidence, or direct citations disagree. A score of `1` means a readable same-scope citation supports an alternative, or the designated source matches without a qualifying revision. Both scores keep the hold.

A score of `2` closes the hold. Orka looks for independently published proposal bytes on the same target, or a newer exact revision of its designated source. It checks the target's recorded source revision, repository, scope and current permissions. A metadata edit can preserve earlier proof. To identify a source confirmation, Orka checks up to 16 prior source snapshots for an actual content change or an exact re-publication against the previous revision. For an identical manifest, the stored request hash must match the exact upload from a registered device of that publisher. It can release the accepted bytes or publish the exact proposed bytes against the still-pinned target. If source and target already adopted an identical composition containing both complete alternatives, Orka can close the old hold without publishing another revision.

The server checks for evidence when the hold is created, on an upload retry, on authorized request inspection, and when a linked record changes. Normal project sync also checks up to 16 previously unscored holds per pull. The live request reports `evidenceScore` and `evidenceReason`. An original upload receipt keeps its score at the time of the upload. Earlier receipts can omit the fields. Records already closed before scoring also keep their terminal disposition without an inferred score. If the first lookup has already confirmed the accepted copy, the retention acknowledgment carries score `2`, the current accepted resource revision and the effective `withholdContext` flag.

A service with the `memoryHold: 1` capability accepts `POST /v2/sync/push?memoryDecision=2`. A held upload returns HTTP 200 with `memoryDecision.status` set to `held` and its stable `requestId`. Selected sharing with the same option returns `{status: "held", receipt}`. Earlier clients receive their compatible closed, unpublished result. A client already watching a pending request sees a terminal author-only summary without an unread notification. Existing pending and stale memory reviews become passive on upgrade. The foreground owner-approval operation cannot publish a held variant.

### Provider configuration and failures

The shared server settings are `MEMORY_JEV_ENABLED` (default `true`) and `JEV_API_KEY` (`TYPESAFE_API_KEY` is the compatibility alias). Set the key only on the server. For learned memories, more than 128 disputed spans or over 24,000 serialized span bytes retains the competing versions without a provider call. Disabled or unavailable inference and invalid responses on inputs within the limits defer the upload for retry. The provider gets a five-second total deadline with at most one retry for a transient failure. Whole-resource deletions use the existing version and permission checks.

## Verification

The PostgreSQL memory integration suite exercises quiet holds, older-client receipts, reviewed suggestions, filtering, source revisions and retries. Resolver unit tests cover input limits, provider failures and structurally verified scope.
