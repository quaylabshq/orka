#!/bin/bash
# Runs every frontend check in parallel and reports all failures, including any check that runs past its budget.
# Budgets are wall time on a 4-core runner. Tests and the build run at lower priority so the quick checks are timed on their own cost, not on queueing behind them.
# Lower budgets as checks get faster, never raise them.
set -uo pipefail
enforce_budget=true
case "${1:-}" in
  "") ;;
  --correctness-only) enforce_budget=false ;;
  *) echo "Usage: $0 [--correctness-only]" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.." || exit 1
checks=(
  "repository|1000|bun run check:repository"
  "lint|4000|bun lint"
  "format|1000|bun fmt --check"
  "types|5000|bun check"
  "unit tests|30000|nice -n 10 bun test --isolate=modules --parallel --timings=tests/timings.json"
  "build|15000|nice -n 10 bun run build"
)
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
pids=()
for index in "${!checks[@]}"; do
  command=${checks[$index]#*|*|}
  (
    export LC_ALL=C
    TIMEFORMAT='%3R'
    { time bash -c "$command" >"$logs/$index.log" 2>&1; } 2>"$logs/$index.time"
    status=$?
    IFS=. read -r seconds fraction <"$logs/$index.time"
    printf '%s %s\n' "$status" "$((10#$seconds * 1000 + 10#$fraction))" >"$logs/$index.result"
  ) &
  pids+=($!)
done
wait "${pids[@]}"
failed=0
for index in "${!checks[@]}"; do
  IFS="|" read -r name budget command <<<"${checks[$index]}"
  if [[ ! -s "$logs/$index.result" ]] || ! read -r status millis <"$logs/$index.result"; then
    failed=1
    echo "::error title=$name failed::No result from the check worker"
  elif [ "$status" -ne 0 ]; then
    failed=1
    echo "::group::✗ $name failed (${millis} ms): $command"
    cat "$logs/$index.log"
    echo "::endgroup::"
    echo "::error title=$name failed::$command"
  elif "$enforce_budget" && [ "$millis" -gt "$budget" ]; then
    failed=1
    echo "✗ $name (${millis} ms, budget ${budget} ms)"
    echo "::error title=$name is over budget::$command took ${millis} ms; its budget is ${budget} ms"
  elif "$enforce_budget"; then
    echo "✓ $name (${millis} ms, budget ${budget} ms)"
  else
    echo "✓ $name (${millis} ms)"
  fi
done
exit "$failed"
