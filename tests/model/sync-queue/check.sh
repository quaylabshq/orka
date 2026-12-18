#!/bin/sh
# Model-checks the desktop sync queue (SyncQueue.tla) with TLC.
#   check.sh           run everything and compare with the recorded baseline
#   check.sh --trace R print TLC's counterexample for rule R
#   check.sh --drift   show covered code changed since the sync commit
#   check.sh --tools   print the java binary and tla2tools.jar this check uses
set -u
here=$(cd "$(dirname "$0")" && pwd)
model="$here"
repo=$(cd "$here" && git rev-parse --show-toplevel)

# The commit at which the model was last confirmed to describe the code.
SYNC_COMMIT=6e72583d1a9775543d2aef3637e208b89658d01c
QUEUE=apps/mac/src-tauri/src/sync_queue.rs
WORKER=apps/mac/src-tauri/src/sync.rs
HEARTBEAT=apps/mac/src-tauri/src/sync_heartbeat.rs

# Rules the current code is known to break. Each must still fail.
FINDINGS=""
# One broken line each, and the rule that must catch it.
MUTANTS="unfenced_delete:RequestKept
merge_keeps_not_before:RequestRunnable
settle_skips_clear:RunningIsReal
running_by_row:CancelReachesRun
recover_keeps_cancelled:CancelSticks
settle_two_writes:CancelSticks
settle_ignores_late_cancel:CancelSticks
headless_recover_unlocked:CancelReachesRun
hint_ignores_cancel_hold:CancelSticks"

TLC_VERSION=1.7.4
TLC_SHA=936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88
JRE_VERSION=21.0.5_11
JRE_TAG=jdk-21.0.5%2B11
cache=${XDG_CACHE_HOME:-$HOME/.cache}/orka-verify

sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
fetch() { # url sha destination
  [ -f "$3" ] && [ "$(sha "$3")" = "$2" ] && return 0
  mkdir -p "$(dirname "$3")"
  echo "Downloading $1" >&2
  curl -fsSL --retry 2 -o "$3.part" "$1" || { echo "Download failed: $1" >&2; exit 2; }
  [ "$(sha "$3.part")" = "$2" ] || { echo "Checksum mismatch: $1" >&2; rm -f "$3.part"; exit 2; }
  mv "$3.part" "$3"
}
tools() {
  jar=${TLA2TOOLS:-$cache/tla2tools-$TLC_VERSION.jar}
  [ -n "${TLA2TOOLS:-}" ] || fetch \
    "https://github.com/tlaplus/tlaplus/releases/download/v$TLC_VERSION/tla2tools.jar" "$TLC_SHA" "$jar"
  if [ -n "${JAVA:-}" ]; then java=$JAVA
  elif command -v java >/dev/null && java -version >/dev/null 2>&1; then java=$(command -v java)
  else
    case "$(uname -s)-$(uname -m)" in
      Darwin-arm64) arch=aarch64; jsha=12249a1c5386957c93fc372260c483ae921b1ec6248a5136725eabd0abc07f93 ;;
      Darwin-x86_64) arch=x64; jsha=0e0dcb571f7bf7786c111fe066932066d9eab080c9f86d8178da3e564324ee81 ;;
      *) echo "No Java found. Install Java 11 or later, or set JAVA to a java binary." >&2; exit 2 ;;
    esac
    home=$cache/jre-$JRE_VERSION-$arch
    java=$home/Contents/Home/bin/java
    if [ ! -x "$java" ]; then
      tgz=$cache/jre-$JRE_VERSION-$arch.tar.gz
      fetch "https://github.com/adoptium/temurin21-binaries/releases/download/$JRE_TAG/OpenJDK21U-jre_${arch}_mac_hotspot_$JRE_VERSION.tar.gz" "$jsha" "$tgz"
      mkdir -p "$home" && tar -xzf "$tgz" -C "$home" --strip-components 1 || exit 2
    fi
  fi
}

# run <mutant> <rule>... : prints "pass", "fail <rule>" or "error"; log in $out
out=$(mktemp)
run() {
  mutant=$1; shift
  work=$(mktemp -d)
  cp "$model/SyncQueue.tla" "$work/"
  if [ $# -eq 0 ]; then
    sed "s/Mutant = \"none\"/Mutant = \"$mutant\"/" "$model/SyncQueue.cfg" > "$work/SyncQueue.cfg"
  else
    { sed -n '/^CONSTANTS/,/^NEXT/p' "$model/SyncQueue.cfg" | sed "s/Mutant = \"none\"/Mutant = \"$mutant\"/"
      echo "INVARIANTS"; for rule in "$@"; do echo "    $rule"; done; } > "$work/SyncQueue.cfg"
  fi
  (cd "$work" && "$java" -XX:+UseParallelGC -cp "$jar" tlc2.TLC -workers 1 \
     -config SyncQueue.cfg SyncQueue.tla) > "$out" 2>&1
  if grep -q "No error has been found" "$out"; then echo pass
  elif grep -q "^Error: Invariant .* is violated" "$out"; then
    echo "fail $(sed -n 's/^Error: Invariant \(.*\) is violated.*/\1/p' "$out" | head -1)"
  else echo error; fi
}

case "${1:-}" in
  --tools) tools; echo "java: $java"; echo "tla2tools: $jar"; exit 0 ;;
  --drift)
    cd "$repo" || exit 2
    echo "Covered code changed since $SYNC_COMMIT (committed and uncommitted):"
    git diff --stat "$SYNC_COMMIT" -- "$QUEUE"
    git diff --stat "$SYNC_COMMIT" \
      -G'SyncQueue::(cancelled|recover|claim|settle|run_next|next)|fn (run_job|sync_job|drain_queue|run_mode)' -- "$WORKER"
    git diff --stat "$SYNC_COMMIT" -G'fn hint|SyncQueue::(queued|held|request)' -- "$HEARTBEAT"
    exit 0 ;;
  --trace)
    tools; rule=${2:?name a rule}
    result=$(run none "$rule"); cat "$out"; echo "Result: $result"; exit 0 ;;
  "") ;;
  *) sed -n '2,6p' "$0"; exit 2 ;;
esac

tools
bad=0
note() { printf '%-9s %s\n' "$1" "$2"; }

result=$(run none)
case $result in
  pass) note OK "code as written: RequestKept, RequestRunnable, RunningIsReal, CancelReachesRun, CancelSticks hold" ;;
  fail*) note BROKEN "code as written breaks ${result#fail }. Trace: check.sh --trace ${result#fail }"; bad=1 ;;
  *) note ERROR "TLC did not finish:"; cat "$out"; exit 2 ;;
esac

for rule in $FINDINGS; do
  result=$(run none "$rule")
  case $result in
    "fail $rule") note KNOWN "$rule still fails (recorded finding)" ;;
    pass) note CHANGED "$rule now holds. If the code fixed it, move it from FINDINGS to SyncQueue.cfg"; bad=1 ;;
    *) note ERROR "$rule: unexpected result '$result'"; bad=1 ;;
  esac
done

for entry in $MUTANTS; do
  mutant=${entry%%:*}; rule=${entry#*:}
  result=$(run "$mutant" "$rule")
  case $result in
    "fail $rule") note OK "self-test: $mutant is caught by $rule" ;;
    *) note BLIND "self-test: $mutant should break $rule but got '$result'"; bad=1 ;;
  esac
done

if [ "$bad" -eq 0 ]; then echo "Baseline matches."; else echo "Baseline does NOT match. Read README.md before changing the model."; fi
exit "$bad"
