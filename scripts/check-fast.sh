#!/usr/bin/env bash
# Fast inner-loop check: fmt + all-features clippy (-D warnings) + architecture
# boundaries + Rust/Swift 400-line ratchets + agent-ignore sync + targeted tests.
# Passing: 7 lines (<=15). Failing: first failing step only, filtered to file
# locations / assertion diffs. clippy --all-targets --all-features typechecks
# every target, so there is no separate check step.
set -u
cd "$(dirname "$0")/.."

LOG=$(mktemp)
trap 'rm -f "$LOG"' EXIT
START=$SECONDS

fail() { # $1 = step name
  echo "FAIL $1"
  grep -E '(^error|^Diff in| --> |^src/[^:]+:[0-9]+:|^macos/[^:]+:[0-9]+:|FAILED|panicked at|assertion|left:|right:)' "$LOG" | head -60
  grep -qE '(^error|^src/[^:]+:[0-9]+:|^macos/[^:]+:[0-9]+:|FAILED)' "$LOG" || tail -20 "$LOG"
  exit 1
}

step() { # $1 = label, rest = command
  local label=$1 t0=$SECONDS
  shift
  if ! "$@" >"$LOG" 2>&1; then fail "$label"; fi
  echo "ok $label ($((SECONDS - t0))s)"
}

step fmt    cargo fmt --all -- --check
step clippy cargo clippy --workspace --all-targets --all-features --quiet -- -D warnings

# Architecture boundaries grep cannot enforce via types (single Rust crate):
# engine is pure image processing; session is UI-free application logic;
# ffi exposes the C ABI without reaching into a GUI crate.
forbidden() { # $1 = label, $2 = forbidden pattern, rest = paths to grep
  local label=$1 pattern=$2 hits status=0
  shift 2
  hits=$(grep -rnE "$pattern" "$@" --include='*.rs' 2>/dev/null) || status=$?
  if [ -n "$hits" ]; then
    echo "error: $label must not reference: $pattern"
    printf '%s\n' "$hits"
    return 1
  fi
  if [ "$status" -ne 1 ]; then
    echo "error: boundary grep failed (exit $status) for: $label"
    return 1
  fi
}

check_lines() { # $1 = label, $2 = max lines; file paths on stdin
  local label=$1 max=$2 file lines rc=0
  while IFS= read -r file; do
    lines=$(wc -l < "$file")
    lines=${lines//[[:space:]]/}
    if [ "$lines" -gt "$max" ]; then
      echo "error: $label exceeds $max lines: $file ($lines)"
      rc=1
    fi
  done
  return $rc
}

boundaries() {
  local rc=0
  forbidden 'src/engine'  'crate::(session|ffi|cli|app)|eframe|egui' src/engine  || rc=1
  forbidden 'src/session' 'crate::(ffi|cli|app)|eframe|egui'         src/session || rc=1
  forbidden 'src/ffi'     'crate::(app)|eframe|egui'                 src/ffi     || rc=1
  # Production line ratchet (<=400): Rust tests.rs and the standalone engine
  # harnesses scan_check/perf_bench are exempt; all Swift under macos/NLPStudio
  # is production (Xcode tests live in macos/NLPStudioTests).
  find src -name '*.rs' ! -name 'tests.rs' \
    ! -path 'src/engine/scan_check.rs' ! -path 'src/engine/perf_bench.rs' |
    sort | check_lines 'Rust production file' 400 || rc=1
  find macos/NLPStudio -name '*.swift' |
    sort | check_lines 'Swift production file' 400 || rc=1
  return $rc
}
step boundaries boundaries

sync_ignores() {
  local ref=.ignore file rc=0
  for file in .rgignore .claudeignore .cursorignore; do
    if ! cmp -s "$ref" "$file"; then
      echo "error: $file is out of sync with $ref"
      rc=1
    fi
  done
  return $rc
}
step ignores sync_ignores

# cargo test takes only one positional TESTNAME, so the three filters are
# forwarded after `--` to the test binary (libtest ORs multiple filters).
step golden cargo test --quiet -- chart_quality sidecar::tests settings::tests
step ffi    cargo test --no-default-features --features ffi --quiet ffi::tests

echo "FAST CHECK PASS ($((SECONDS - START))s)"
