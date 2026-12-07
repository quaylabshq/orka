#!/bin/bash
set -uo pipefail
cd "$(dirname "$0")/.."
checks=(
  "repository|bun run check:repository"
  "lint|bun lint"
  "format|bun fmt --check"
  "types|bun check"
  "unit tests|bun test --isolate=modules --parallel --timings=tests/timings.json"
  "build|bun run build"
)
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
pids=()
for index in "${!checks[@]}"; do
  command=${checks[$index]#*|}
  (
    start=$(date +%s%N)
    bash -c "$command" >"$logs/$index.log" 2>&1
    status=$?
    echo "$status $(( ($(date +%s%N) - start) / 1000000 ))" >"$logs/$index.result"
  ) &
  pids+=($!)
done
wait "${pids[@]}"
failed=0
for index in "${!checks[@]}"; do
  name=${checks[$index]%%|*}
  read -r status millis <"$logs/$index.result"
  if [ "$status" -ne 0 ]; then
    failed=1
    echo "::group::✗ $name failed (${millis} ms): ${checks[$index]#*|}"
    cat "$logs/$index.log"
    echo "::endgroup::"
  else
    echo "✓ $name (${millis} ms)"
  fi
done
if [ "$failed" -ne 0 ]; then
  echo
  for index in "${!checks[@]}"; do
    read -r status _ <"$logs/$index.result"
    [ "$status" -ne 0 ] && echo "::error title=${checks[$index]%%|*} failed::${checks[$index]#*|}"
  done
fi
exit "$failed"
