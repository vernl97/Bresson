# AGENTS.md — NLP Studio (`nlp_studio`)

Rust egui GUI + headless CLI for converting/editing film negatives and
scanning from Plustek OpticFilm / SANE flatbeds. Single binary crate plus
two scanner crates. Read `docs/conversion-engine.md` before engine changes
and keep it in step with them.

## Directory map

- `src/engine/` — pure image processing, no UI. Pipeline: `pipeline/`
  prepare → analyze → roll → render; `curve.rs` is the print engine.
- `src/app/` — egui GUI (`editor/`, `widgets/`). Heavy work runs on the
  rayon pool in `jobs.rs`, returning `JobResult`s over a channel.
- `src/cli.rs` — headless `convert` / `scan-prep` / `synth` subcommands.
- `scanners/opticfilm/` — Plustek driver, 1:1 Rust port of pyopticfilm (GPL-3).
- `scanners/sane/` — libsane loaded at runtime (`libloading`) + simulated flatbed.
- `assets/`, `crosstalk/` — embedded data; `docs/` — engine doc + images.

## Commands

```bash
scripts/check-fast.sh            # fmt+clippy+check+boundaries+sane+golden, ~6s warm, 7 lines
scripts/check-fast.sh --full     # same + opticfilm parity tests
cargo test --quiet chart_quality # single test (filter = test name, any crate)
cargo test -p sane --quiet       # one crate's tests
cargo build --release            # full build -> target/release/nlp_studio [folder]
cargo fmt --all                  # deterministic formatting (check-fast verifies)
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
  loading of existing sidecars; legacy migrations in `sidecar.rs` are tested.
- `chart_quality` bounds only tighten. The testchart is a 3-channel model:
  verify colour changes on real scans too (`scan_check.rs`, ignored test).
- GPU preview (`src/app/gpu.rs` + `preview.wgsl`) must stay in step with
  `curve.rs`/`look.rs`; `gpu_preview_matches_the_cpu_renderer` guards it.
- OpticFilm is a byte-parity port: keep Rust and pyopticfilm behaviour in
  step, regenerate fixtures (`scanners/opticfilm/tools/gen_fixtures.py`,
  run in the untracked `scanners/pyopticfilm/` checkout), never edit
  fixtures or `src/device/generated.rs` (`@generated … do not edit`).
- SANE: libsane is initialised once per process under one lock and is
  never unloaded; never call `sane_exit` (dll backend thread-exit crash).
- App: no disk/heavy work on the UI thread (use `jobs.rs`); batch edits
  outside the editor call `history::record(&idx)` first; a new modal must
  be added to `modal_open` or screen shortcuts will fire underneath it.
- Scanner worker: one `ScanCmd` at a time; every command ends in exactly
  one `ScanEvent`, which returns the panel phase to Idle.
- UI: use `widgets::theme` tokens and `widgets::primary`/`ghost`, never
  ad-hoc colours; keep `src/app/shortcuts.rs` in step with new shortcuts.
- File-size ratchet: new files aim <400 lines. Exempt: `generated.rs`,
  opticfilm parity modules, and large test files — don't split those
  without parity-test cover.
