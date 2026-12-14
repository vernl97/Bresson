# AGENTS.md — NLP Studio (`nlp_studio`)

Rust engine/session library + headless CLI for converting/editing film
negatives, with a SwiftUI + Metal macOS app in `macos/` linking the FFI
staticlib. Single Rust binary crate. Read `ARCHITECTURE.md` for the
canonical system structure and `docs/conversion-engine.md` before engine
changes; keep both in step with them. `ARCHITECTURE.md` §7 covers
security/trust boundaries; the hard constraints below are the operational
rulebook.

## Directory map

- `src/engine/` — pure image processing, no UI. Pipeline: `pipeline/`
  prepare → analyze → roll → render; `curve/` is the print engine.
- `src/session/` — UI-free application state, roll/sidecar management,
  rayon `jobs/` pool, export orchestration.
- `src/ffi/` — C ABI over `session` for the macOS app (dispatch, preview, tools).
- `src/cli.rs` — headless `convert` / `scan-prep` / `synth` subcommands.
- `macos/` — SwiftUI + Metal app (Xcode project, `Bridge/`, `Editor/`, `Roll/`,
  `Metal/`, tests); links `libnlp_studio.a` from `scripts/build-rust-ffi.sh`.
- `scanners/` — `opticfilm/` Plustek driver, 1:1 Rust port of pyopticfilm
  (GPL-3); `sane/` runtime-loaded libsane + simulated flatbed. Standalone,
  excluded from the workspace.
- `attic/` — parked app-side scanner integration, not built (`attic/README.md`).
- `assets/`, `crosstalk/` — embedded data; `docs/` — engine doc + images.

## Commands

```bash
scripts/check-fast.sh            # fmt+clippy+check+boundaries+golden, ~4s warm, <=7 lines
cargo test --quiet chart_quality # single test (<filter> = test name)
cargo build --release            # CLI build -> target/release/nlp_studio
scripts/build-rust-ffi.sh        # staticlib for the SwiftUI app
cargo fmt --all                  # deterministic formatting (check-fast verifies)
xcodebuild -project macos/NLPStudio.xcodeproj -scheme NLPStudio  # macOS app
packaging/make_dmg.sh            # .app + drag-to-Applications DMG in dist/
cargo test --manifest-path scanners/opticfilm/Cargo.toml --quiet  # standalone driver test
cargo test --manifest-path scanners/sane/Cargo.toml --quiet       # standalone driver test
```

The Rust binary is CLI-only; the GUI lives in `macos/`. Ignored tests
(real libsane, real scans) need fixtures/hardware — see
`scanners/sane/tests/` and `src/engine/scan_check.rs` headers.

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
- OpticFilm is a byte-parity port: keep Rust/pyopticfilm behaviour in step,
  regenerate fixtures (`scanners/opticfilm/tools/gen_fixtures.py`, run in the
  untracked `scanners/pyopticfilm/` checkout), never edit fixtures or
  `src/device/generated.rs` (`@generated … do not edit`).
- SANE: libsane is initialised once per process under one lock and is never
  unloaded; never call `sane_exit` (dll backend thread-exit crash).
- App: no disk/heavy work on the UI thread (use `src/session/jobs/` through
  the FFI); batch edits outside the editor call `history::record(&idx)` first.
- UI: use `macos/NLPStudio/DesignSystem/Tokens.swift` and shared styles,
  never ad-hoc colours; keep SwiftUI shortcuts in step with the bridge
  commands.
- New production files/modules aim <300 lines. Exempt: `generated.rs`,
  OpticFilm parity modules, and large test files — don't split those
  without parity-test cover.
