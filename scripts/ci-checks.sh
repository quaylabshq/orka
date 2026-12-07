#!/bin/bash
# Runs every frontend check in parallel and reports all failures, including any check that runs past its budget.
# Budgets are wall time on a 4-core runner. Tests and the build run at lower priority so the quick checks are timed on their own cost, not on queueing behind them.
# Lower budgets as checks get faster, never raise them.
set -uo pipefail
cd "$(dirname "$0")/.."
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
    start=$(date +%s%N)
    bash -c "$command" >"$logs/$index.log" 2>&1
    status=$?
    echo "$status $(( ($(date +%s%N) - start) / 1000000 ))" >"$logs/$index.result"
  ) &
  pids+=($!)
done
wait "${pids[@]}"
errors=()
for index in "${!checks[@]}"; do
  IFS="|" read -r name budget command <<<"${checks[$index]}"
  read -r status millis <"$logs/$index.result"
  if [ "$status" -ne 0 ]; then
    errors+=("$name failed::$command")
    echo "::group::✗ $name failed (${millis} ms): $command"
    cat "$logs/$index.log"
    echo "::endgroup::"
  elif [ "$millis" -gt "$budget" ]; then
    errors+=("$name is over budget::$command took ${millis} ms; its budget is ${budget} ms")
    echo "✗ $name (${millis} ms, budget ${budget} ms)"
  else
    echo "✓ $name (${millis} ms, budget ${budget} ms)"
  fi
done
for error in "${errors[@]}"; do echo "::error title=${error%%::*}::${error#*::}"; done
[ "${#errors[@]}" -eq 0 ]
