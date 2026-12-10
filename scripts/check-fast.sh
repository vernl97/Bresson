#!/usr/bin/env bash
# Fast inner-loop check: fmt + boundary greps + clippy(-D warnings) + check
# + sane tests + one engine golden test. Passing: <=7 lines. Failing: first
# failing step only, filtered to file locations / assertion diffs.
# Usage: scripts/check-fast.sh [--full]   (--full adds opticfilm parity tests)
set -u
cd "$(dirname "$0")/.."

LOG=$(mktemp)
trap 'rm -f "$LOG"' EXIT
START=$SECONDS

fail() { # $1 = step name
  echo "FAIL $1"
  grep -E '(^error|^warning| --> |FAILED|panicked at|assertion|left:|right:|diff)' "$LOG" | head -60
  grep -qE '(^error|FAILED)' "$LOG" || tail -20 "$LOG"
  exit 1
}

step() { # $1 = label, rest = command
  local label=$1; shift
  local t0=$SECONDS
  if ! "$@" >"$LOG" 2>&1; then fail "$label"; fi
  echo "ok $label ($((SECONDS - t0))s)"
}

step fmt       cargo fmt --all -- --check
step clippy    cargo clippy --workspace --all-targets --quiet -- -D warnings
step check     cargo check --workspace --all-targets --quiet

# Architecture boundaries grep cannot enforce via types (single binary crate):
# engine is pure image processing; scanner crates never depend on the app.
boundaries() {
  ! grep -rnE 'crate::app|eframe|egui' src/engine --include='*.rs' >/dev/null &&
  ! grep -rn 'nlp_studio' scanners/opticfilm/src scanners/sane/src --include='*.rs' >/dev/null
}
step boundaries boundaries

step sane      cargo test -p sane --quiet
step golden    cargo test --quiet chart_quality

if [ "${1:-}" = "--full" ]; then
  step opticfilm cargo test -p opticfilm --quiet
fi

echo "FAST CHECK PASS ($((SECONDS - START))s)"
