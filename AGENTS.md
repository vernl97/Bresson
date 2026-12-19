# AGENTS.md — NLP Studio (`nlp_studio`)

Rust engine/session library + headless CLI for converting/editing film
negatives, with a SwiftUI + Metal macOS app in `macos/` linking the FFI
staticlib. Single Rust crate. Read `ARCHITECTURE.md` for the canonical system
structure and `docs/conversion-engine.md` before engine changes; keep both in
step with them. `ARCHITECTURE.md` §7 covers security/trust boundaries; the
hard constraints below are the operational rulebook.

## Directory map

- `src/engine/` — pure image processing, no UI: `pipeline/` prepare → analyze → roll → render, `curve/`, `look/`, `decode/`, `sidecar/`.
- `src/session/` — UI-free app state: roll/sidecar management, rayon `jobs/`, `preview/`, export orchestration.
- `src/ffi/` — C ABI over `session` for the macOS app (`dispatch`, `preview/`, `tools`).
- `src/cli.rs` — headless `convert` / `synth` subcommands; `macos/` — SwiftUI + Metal app (`Bridge/`, `Editor/`, `Roll/`, `Metal/`, `DesignSystem/`, `Preview/`, `Welcome/`, tests in `macos/NLPStudioTests/`).
- `assets/`, `crosstalk/` — embedded data; `docs/` — engine doc + images; `scripts/` — `check-fast.sh`, `build-rust-ffi.sh`; `.github/workflows/ci.yml` — hosted CI.

## Commands

```bash
scripts/check-fast.sh                                              # fast gate: fmt+all-features clippy+boundaries+ratchets+ignore-sync+full cargo test+FFI tests (~4s warm)
cargo test --quiet chart_quality                                   # single test filter (<filter> = test name)
cargo test --no-default-features --features ffi --quiet ffi::tests # FFI contract tests
cargo build --release                                              # CLI build -> target/release/nlp_studio
scripts/build-rust-ffi.sh [fast|release]                           # staticlib for the SwiftUI app
cargo fmt --all                                                    # deterministic formatting (check-fast verifies)
xcodebuild -project macos/NLPStudio.xcodeproj -scheme NLPStudio    # macOS app
xcodebuild test -project macos/NLPStudio.xcodeproj -scheme NLPStudio # Swift wire + Metal parity tests
packaging/make_dmg.sh                                              # .app + drag-to-Applications DMG in dist/
```

The Rust binary is CLI-only; the GUI lives in `macos/`. Default `cargo test`
covers engine/session/CLI; FFI tests need `--no-default-features --features ffi`.
`Cargo.toml` `[profile.test]` uses `opt-level = 1` so the full suite is fast;
`check-fast.sh` runs it plus the FFI contract tests. CI
(`.github/workflows/ci.yml`) runs on pushes to `main`, pull requests, and manual
dispatch on GitHub's `xcode-27` runner (macOS 27, Xcode 27.3; the app deploys
to macOS 26): it runs `check-fast.sh`, then unsigned `xcodebuild test`.
`MetalParityTests` skips when there is no Metal device. Ignored real-scan tests
never run in the gate or CI because the scans are not in git — see
`src/engine/scan_check.rs` headers.

## Hard constraints (not enforced by linters — everything else is)

- New `Settings` field affecting analysis → add to `AnalysisKey` (else frames
  wrongly skip re-analysis); new fields need `#[serde(default)]`.
- Bump `settings::ENGINE_VERSION` when analysis meaning changes;
  `sidecar::VERSION` when stored sidecar/roll shape changes.
- Sidecars: `NLP/<image>.nlp.json`, shared `NLP/roll.json`. Never break loading
  of existing sidecars; legacy migrations in `sidecar/` are tested.
- `chart_quality` bounds only tighten. The testchart is a 3-channel model:
  verify colour changes on real scans too (`scan_check.rs`, ignored test).
- GPU preview (`macos/NLPStudio/Metal/Preview.metal`) must stay in step with
  `curve/`/`look/`; `macos/NLPStudioTests/MetalParityTests.swift` guards it.
- FFI wire changes must land on both sides: `src/ffi/` JSON actions/snapshots
  and the `macos/NLPStudio/Bridge/Wire*.swift` models (plus wire tests).
- Every `extern "C"` function runs its body through a `src/ffi/guard.rs`
  guard, or a panic aborts the app; never set `panic = "abort"`.
- App: no disk/heavy work on the UI thread (use `src/session/jobs/` through
  the FFI); batch edits outside the editor call `history::record(&idx)` first.
- UI: use `macos/NLPStudio/DesignSystem/Tokens.swift` and shared styles,
  never ad-hoc colours; keep SwiftUI shortcuts in step with the bridge
  commands.
- Line ratchet (enforced by `check-fast.sh`): production Rust files under
  `src/` (except `tests.rs`, `scan_check.rs`, `perf_bench.rs`) and all Swift
  files under `macos/NLPStudio/` stay <=400 lines. New production files/modules
  aim <300 lines. Don't split large test files without test cover.
- Search-ignore sync: `.ignore`, `.rgignore`, `.claudeignore`, `.cursorignore`
  must stay byte-identical (`check-fast.sh` uses `cmp`). `Cargo.lock` is
  tracked in git for this binary crate but ignored in those search files;
  `crosstalk/*.toml` and tracked docs stay searchable. Update all four together.
