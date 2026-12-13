#!/usr/bin/env bash
# Fast inner-loop check: fmt + clippy(-D warnings) + boundary greps +
# file-size ratchet + golden/sidecar/settings tests. Passing: 5 lines (<=6).
# Failing: first failing step only, filtered to file locations / assertion diffs.
# clippy --workspace --all-targets already performs full rustc
# typechecking on all targets, so there is no separate check step.
# Driver crates are excluded from the workspace (see attic/README.md);
# test them standalone via --manifest-path scanners/<crate>/Cargo.toml.
set -u
cd "$(dirname "$0")/.."

LOG=$(mktemp)
trap 'rm -f "$LOG"' EXIT
START=$SECONDS

fail() { # $1 = step name
  echo "FAIL $1"
  grep -E '(^error|^warning|Diff in| --> |FAILED|panicked at|assertion|left:|right:|diff|^src/[^:]+:[0-9]+:|^scanners/[^:]+:[0-9]+:)' "$LOG" | head -60
  grep -qE '(^error|FAILED|^src/[^:]+:[0-9]+:|^scanners/[^:]+:[0-9]+:)' "$LOG" || tail -20 "$LOG"
  exit 1
}

step() { # $1 = label, rest = command
  local label=$1; shift
  local t0=$SECONDS
  if ! "$@" >"$LOG" 2>&1; then fail "$label"; fi
  echo "ok $label ($((SECONDS - t0))s)"
}

step fmt    cargo fmt --all -- --check
step clippy cargo clippy --workspace --all-targets --quiet -- -D warnings

# Architecture boundaries grep cannot enforce via types (single binary crate):
# engine is pure image processing; session is UI-free application logic;
# app must not depend on the parked scanner crates (opticfilm/sane);
# scanner crates never depend on the app. Each rule prints offending hits.
forbidden() { # $1 = label, $2 = forbidden pattern, rest = paths to grep
  local label=$1 pattern=$2; shift 2
  local hits status=0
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
  return 0
}

boundaries() {
  local rc=0
  forbidden 'src/engine'                                'crate::app|crate::session|crate::cli|eframe|egui' src/engine || rc=1
  forbidden 'src/session'                               'crate::app|eframe|egui'                              src/session || rc=1
  forbidden 'src/app'                                   'opticfilm|sane'                                     src/app || rc=1
  forbidden 'scanners/opticfilm/src scanners/sane/src'  'nlp_studio'                                         scanners/opticfilm/src scanners/sane/src || rc=1
  forbidden 'src/ffi'                                   'crate::app|eframe|egui'                             src/ffi || rc=1
  # File-size ratchet: production files stay <= 400 lines (tests and the
  # standalone engine harnesses scan_check/perf_bench are exempt).
  local file lines
  while IFS= read -r file; do
    lines=$(wc -l < "$file")
    lines=${lines//[[:space:]]/}
    if [ "$lines" -gt 400 ]; then
      echo "error: production file exceeds 400 lines: $file ($lines lines)"
      rc=1
    fi
  done < <(find src -name '*.rs' ! -name 'tests.rs' ! -path 'src/engine/scan_check.rs' ! -path 'src/engine/perf_bench.rs' | sort)
  return $rc
}
step boundaries boundaries

# cargo test takes only one positional TESTNAME, so the three filters are
# forwarded after `--` to the test binary (libtest ORs multiple filters).
step golden cargo test --quiet -- chart_quality sidecar::tests settings::tests
step ffi    cargo test --no-default-features --features ffi --quiet ffi::tests

echo "FAST CHECK PASS ($((SECONDS - START))s)"
