# AGENTS.md — NLP Studio (`nlp_studio`)

Rust egui GUI + headless CLI for converting/editing film negatives and
scanning from Plustek OpticFilm / SANE flatbeds (currently parked, see
`attic/`). Single binary crate; driver crates live outside the workspace.
Read `docs/conversion-engine.md` before engine changes
and keep it in step with them.

## Directory map

- `src/engine/` — pure image processing, no UI. Pipeline: `pipeline/`
  prepare → analyze → roll → render; `curve/` is the print engine.
- `src/app/` — egui GUI (`editor/`, `widgets/`). Heavy work runs on the
  rayon pool in `jobs/`, returning `JobResult`s over a channel.
- `src/cli.rs` — headless `convert` / `scan-prep` / `synth` subcommands.
- `scanners/opticfilm/` — Plustek driver, 1:1 Rust port of pyopticfilm (GPL-3);
  `scanners/sane/` — runtime-loaded libsane + simulated flatbed. Both are
  **excluded from the workspace** and developed standalone (see below).
- `attic/` — parked app-side scanner integration, not built (`attic/README.md`).
- `assets/`, `crosstalk/` — embedded data; `docs/` — engine doc + images.

## Commands

```bash
scripts/check-fast.sh            # fmt+clippy+check+boundaries+golden, ~15s warm, 6 lines (cold ~12min)
cargo test --quiet chart_quality # single test (filter = test name)
cargo build --release            # full build -> target/release/nlp_studio [folder]
packaging/make_dmg.sh            # .app + drag-to-Applications DMG in dist/
cargo fmt --all                  # deterministic formatting (check-fast verifies)
cargo test --manifest-path scanners/opticfilm/Cargo.toml --quiet  # driver, standalone
cargo test --manifest-path scanners/sane/Cargo.toml --quiet       # driver, standalone
```

GUI: run the release binary with an optional folder/file path argument.
Ignored tests (egui_kittest tours, real libsane, real scans) need fixtures
or hardware — see `src/app/tests.rs` / `scanners/sane/tests/` headers.

## Hard constraints (not enforced by linters — everything else is)

- `src/engine/` must not depend on `crate::app`, egui, or eframe
  (also grep-enforced in `check-fast.sh`); scanner crates never use `nlp_studio`.
- New `Settings` field that affects analysis → add it to `AnalysisKey`
  (else frames wrongly skip re-analysis). New fields need `#[serde(default)]`.
- Bump `settings::ENGINE_VERSION` when analysis meaning changes;
  `sidecar::VERSION` when stored sidecar/roll shape changes.
- Sidecars: `NLP/<image>.nlp.json`, shared `NLP/roll.json`. Never break
  loading of existing sidecars; legacy migrations in `sidecar/` are tested.
- `chart_quality` bounds only tighten. The testchart is a 3-channel model:
  verify colour changes on real scans too (`scan_check.rs`, ignored test).
- GPU preview (`src/app/gpu/` + `preview.wgsl`) must stay in step with
  `curve/`/`look/`; `gpu_preview_matches_the_cpu_renderer` guards it.
- OpticFilm is a byte-parity port: keep Rust and pyopticfilm behaviour in
  step, regenerate fixtures (`scanners/opticfilm/tools/gen_fixtures.py`,
  run in the untracked `scanners/pyopticfilm/` checkout), never edit
  fixtures or `src/device/generated.rs` (`@generated … do not edit`).
- SANE: libsane is initialised once per process under one lock and is
  never unloaded; never call `sane_exit` (dll backend thread-exit crash).
- App: no disk/heavy work on the UI thread (use `jobs/`); batch edits
  outside the editor call `history::record(&idx)` first; a new modal must
  be added to `modal_open` or screen shortcuts will fire underneath it.
- Scanning is parked in `attic/` (not built); re-integration steps are in
  `attic/README.md`. The app must not depend on the driver crates meanwhile.
- UI: use `widgets::theme` tokens and `widgets::primary`/`ghost`, never
  ad-hoc colours; keep `src/app/shortcuts.rs` in step with new shortcuts.
- File-size ratchet: new files aim <400 lines. Exempt: `generated.rs`,
  opticfilm parity modules, and large test files — don't split those
  without parity-test cover.
