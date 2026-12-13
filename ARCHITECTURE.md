# Architecture Overview — Bresson (`nlp_studio`)

Canonical, living architecture reference: system structure, module boundaries, data stores, external/native APIs,
packaging, safety boundaries, development commands, roadmap, identification, and glossary.

For the user overview/quickstart see [README.md](README.md); for the stage-by-stage conversion algorithm see
[docs/conversion-engine.md](docs/conversion-engine.md); for agent working rules see [AGENTS.md](AGENTS.md).

## 1. Project Structure

```
[Bresson]/
├── Cargo.toml            # Single binary crate `nlp_studio` (workspace root)
├── README.md             # User-facing overview and quickstart
├── ARCHITECTURE.md       # This document
├── AGENTS.md             # Agent working rules and hard constraints
├── src/
│   ├── main.rs           # Entry point: dispatch to GUI or CLI subcommands
│   ├── cli.rs            # Headless `convert` / `scan-prep` / `synth`
│   ├── engine/           # Pure image processing, no UI (no app/session deps)
│   │   ├── mod.rs
│   │   ├── decode/       # RAW/bitmap decode (develop/, geometry/)
│   │   ├── demosaic/     # Full-resolution Bayer/X-Trans demosaic (RCD)
│   │   ├── color/        # MelissaRGB working space, ICC, output transforms
│   │   ├── icc.rs        # ICC profile parsing for decoded bitmaps
│   │   ├── pipeline/
│   │   │   ├── prepare/  # Film base, density preparation, flat field, heal
│   │   │   ├── analyze/  # Levels, neutral axis, auto white balance, skin
│   │   │   ├── roll/     # Roll aggregation (Lab / Darkroom balance)
│   │   │   └── render/   # Renderer: print LUTs, looks, output, HDR gain
│   │   ├── curve/        # Print engine; curve/lut/ holds the lookup tables
│   │   │   └── lut/      # Per-channel LUTs and HDR gain table
│   │   ├── look/         # Photographic looks (look/data/ loads tables)
│   │   │   ├── data/     # Embedded `assets/looks.json` tables
│   │   │   └── filters/  # Sharpening and blur filters
│   │   ├── frame/        # Auto-crop / straighten frame detection
│   │   ├── heal/         # Dust/scratch healing (seamless cloning)
│   │   ├── denoise/      # Guided-filter chroma noise reduction
│   │   ├── burn.rs       # Dodge & burn local print-time strokes
│   │   ├── flat.rs       # Flat-field (uneven-light) correction
│   │   ├── gainmap/      # HDR gain-map JPEG (ISO 21496-1) encoding
│   │   ├── export/       # TIFF/JPEG export, EXIF, ICC embedding (write/)
│   │   ├── settings/     # `Settings`, `AnalysisKey`, export settings
│   │   ├── sidecar/      # `NLP/*.nlp.json`, `NLP/roll.json`, defaults, cache
│   │   ├── presets.rs    # Film/crosstalk/calibration presets (embedded data)
│   │   ├── skin.rs       # Skin-tone detection for the midtone key
│   │   ├── testchart/    # Physically modelled ColorChecker negative (tests)
│   │   ├── batch.rs      # Headless batch conversion used by the CLI
│   │   ├── contact.rs    # Contact-sheet rendering
│   │   └── scan_check.rs # Ignored real-scan quality harness (`#[cfg(test)]`)
│   ├── session/          # UI-free application state and orchestration
│   │   ├── jobs/         # Rayon background job pool (no work on UI thread)
│   │   ├── convert.rs    # Conversion orchestration
│   │   ├── export.rs     # Export orchestration / queue
│   │   ├── library.rs    # Roll/folder library state
│   │   ├── editor.rs     # Editor session state
│   │   ├── history.rs    # Undo/redo history
│   │   └── roll.rs       # Roll state and summaries
│   └── app/              # egui GUI (eframe)
│       ├── mod.rs        # `NlpApp`, screen dispatch, modal tracking
│       ├── editor/       # Single-frame editor (bars/, canvas/, crop/, heal/)
│       ├── folder/       # Roll/folder view
│       ├── grid/         # Roll grid, flags, filters, quick look
│       ├── roll/         # Projects/rolls list and roll covers
│       ├── export_dialog/
│       ├── gpu/          # wgpu preview host code
│       ├── preview.wgsl  # GPU preview shader (parity with curve/ + look/)
│       ├── widgets/      # Theme tokens and shared widgets (form/, icons/, slider/)
│       ├── shortcuts.rs  # Keyboard shortcuts (keep in step with the UI)
│       └── tests.rs      # egui_kittest tours (ignored; need fixtures)
├── scanners/             # Standalone driver crates, excluded from workspace
│   ├── opticfilm/        # Plustek OpticFilm driver (GPL-3, byte-parity port)
│   └── sane/             # SANE bindings (runtime-loaded libsane) + simulated flatbed
├── attic/                # Parked app-side scanner integration, not built
│   └── README.md         # File/symbol-level restoration notes for re-integration
├── assets/               # Embedded data: looks.json, fonts, app/icon icons
├── crosstalk/            # Embedded film dye crosstalk matrices (NegPy, GPL-3)
├── docs/
│   ├── conversion-engine.md  # Stage-by-stage conversion walkthrough
│   └── images/           # README screenshots
├── packaging/
│   ├── make_dmg.sh       # Build `NLP Studio.app` + drag-to-Applications DMG
│   └── AppIcon.icns      # Fallback app icon
└── scripts/
    └── check-fast.sh     # fmt + clippy + boundary greps + 400-line ratchet + golden tests
```

Layer rule, enforced by `scripts/check-fast.sh` boundary greps: `src/app/` → `src/session/` → `src/engine/`;
`src/cli.rs` → `src/engine/` directly. `src/engine/` must not reference the app, session, CLI, or any GUI crate.
`scanners/` must not reference `nlp_studio`, and the app must not reference the driver crates while scanning is
parked.

## 2. High-Level System Diagram

Solid arrows are code/data dependencies in the running app. The dashed arrow from the GPU preview to `curve/` +
`look/` is a parity obligation (the shader must produce the same print as the CPU engine); the dashed scanner link
is parked integration that is not built or linked.

```mermaid
flowchart LR
    user["User"]
    app["src/app/ - egui GUI"]
    gpu["GPU preview (preview.wgsl)"]
    session["src/session/ - UI-free state and jobs"]
    cli["src/cli.rs - convert, scan-prep, synth"]
    subgraph engine["src/engine/ — pure image processing"]
        decode["decode"]
        prepare["prepare"]
        analyze["analyze"]
        roll["roll"]
        render["render / export"]
        curve["curve/ + look/"]
    end
    sidecars["sidecars (NLP/*.nlp.json, NLP/roll.json)"]
    scanners["scanners/ - opticfilm and sane drivers"]
    attic["attic/ - parked scan integration, not built"]

    user --> app
    app --> session
    session --> engine
    cli --> engine
    decode --> prepare
    prepare --> analyze
    analyze --> roll
    roll --> render
    render --> curve
    app -.-> gpu
    gpu -.-> curve
    render --> sidecars
    session --> sidecars
    scanners -.-> attic
```

Data flow inside the engine, per frame: `decode` to linear camera RGB → `prepare` (film base, geometry, density
above the base, crosstalk removal) → `analyze` (levels, neutral axis, auto white balance, skin) → `roll` (aggregate
frames when converting a roll) → `render`/`export` (print LUTs, look, output colour space, optional sharpening and
HDR gain map). See [docs/conversion-engine.md](docs/conversion-engine.md) for the details.

## 3. Core Components

Module responsibilities and internal stack only; external boundary details are in Section 5, packaging in Section
6.

### 3.1. App — `src/app/`

The eframe/egui 0.35 GUI (`NlpApp`): Projects/rolls list, roll grid with pick/reject flags and quick look,
single-frame editor, export/convert dialogs, shortcuts, and toasts. It renders from `src/session/`, forwards
intents as session actions, and consumes session events; it owns no conversion logic and does no disk/heavy work.
Internal stack: Rust, eframe/egui, and the wgpu preview host in `gpu/` + `preview.wgsl` (Section 5).

### 3.2. Session — `src/session/`

UI-free application state behind the GUI: library/roll state, frame list and selection, editor session, undo/redo
history, batch edits, auto-conversion, and export orchestration. Background work (decode proxies, conversion,
export, thumbnails) runs on the rayon pool in `jobs/`; the UI thread only dispatches actions and ticks the session.
No dependency on egui/eframe or `src/app/`. Internal stack: Rust, rayon, `src/engine/` (`Settings`, sidecars).

### 3.3. Engine — `src/engine/`

Pure image processing with no UI/session dependency: the Section 2 pipeline, `curve/` as the print engine
(per-channel LUTs in `curve/lut/`, tone profiles, HDR gain table) and `look/` for measured looks and sharpening.
Also `decode/` + `demosaic/` (RAW via rawler, Section 5; bitmap ICC; full-resolution RCD), `frame/`, `heal/`,
`denoise/`, `burn.rs`, `flat.rs`, `gainmap/`, `export/` (TIFF/JPEG, EXIF, embedded ICC), `color/` (MelissaRGB
working space and output transforms), `settings/`, `sidecar/`, `presets.rs`, and `testchart/` (the modelled
ColorChecker behind the `chart_quality` gate in Section 8). Every channel's print tone is a pure function of its
own density, so rendering is embarrassingly parallel. Internal stack: Rust, image/tiff crates, rayon,
serde/serde_json.

### 3.4. CLI — `src/cli.rs`

Headless subcommands in the same binary (`src/main.rs` dispatches when the first argument is a subcommand,
otherwise launches the GUI with an optional folder/file path): `convert [options] FILES` (batch conversion;
`--roll` analyses files together, plus `--tone`, `--wb`, `--lut`, `--crosstalk`, `--auto-crop`, `--flat`, `--jpg`,
`--hdr`, `--long-edge`, `--name`, `--out`), `scan-prep` (gamma-encode linear TIF scans), and `synth` (write the
modelled ColorChecker negative from `testchart/`). Calls `src/engine/` directly (`engine::batch`, `engine::export`)
and also writes per-frame sidecars.

### 3.5. Standalone scanners — `scanners/`

Driver crates developed outside the workspace while in-app scanning is parked in `attic/`. `opticfilm` is a
byte-parity Rust port of pyopticfilm for Plustek OpticFilm USB scanners (Genesys GL128 / GL845 / GL843 / GL842
ASICs); parity tests compare USB traffic and pixels transaction by transaction against the Python driver on mock
transports. `sane` uses runtime-loaded libsane and adds a simulated flatbed for tests. Neither crate is a
dependency of `nlp_studio` today, and neither may reference it (Section 1). Build/test standalone (Section 8); see
[scanners/opticfilm/README.md](scanners/opticfilm/README.md).

## 4. Data Stores

### 4.1. Per-frame sidecars

`NLP/<image>.nlp.json` beside the scans, in an `NLP/` subfolder of each roll folder (`src/engine/sidecar/`).
Human-readable JSON for non-destructive editing: the frame's `Settings`, its `Analysis` (levels, base, auto WB,
neutral axis, skin) and `AnalysisKey`, film `metadata`, optional roll data, and pick/reject `flag` — no catalog
database, so a roll folder stays portable. Schema: `sidecar::Sidecar` (`version`, `settings`, `analysis`, `roll`,
`metadata`, `flag`); `sidecar::VERSION = 3`. Loading never breaks older sidecars: fields use `#[serde(default)]`,
legacy migrations in `src/engine/sidecar/` are tested, and legacy sidecars next to the image are moved into `NLP/`
on load. Analyses from older versions are dropped (the frame needs a new Convert); settings and metadata are kept.

### 4.2. Shared roll sidecar

`NLP/roll.json`, one per roll folder (`src/engine/sidecar/defaults.rs`): roll-wide metadata shared by every frame —
name, shoot date, film metadata (stock, ISO, push/pull, lab, developer), notes, creation time, and a custom export
directory. Schema: `RollInfo`. The aggregated roll analysis (`RollData`: roll levels, balance, base, excluded
frames, common EV) is stored per frame inside that frame's sidecar (Section 4.1).

### 4.3. Saved defaults

`defaults.json` in the platform config folder (`dirs::config_dir()/nlp-studio/`, override `$NLP_CONFIG_DIR`): last
folder and Projects list, default `Settings` and export settings, user export presets, manual-convert flag, and the
parked Scan panel's `ScanDefaults` (which still round-trips). Schema: `sidecar::Defaults`. App-level preferences
across sessions, distinct from per-roll data.

### 4.4. Caches

Binary files. Analysis proxies (`.prx`, raw f32 pixels) live in `dirs::cache_dir()/nlp-studio/proxies/`, keyed by a
hash of path, size, modification time, and `decode::DECODE_VERSION` (currently `1`), so a decode change invalidates
cached proxies. Grid thumbnails (`<file>.<key>.thumb`) live beside the sidecars in the roll's `NLP/` folder; stale
thumbnails are recognisable by name and removed. Purpose: fast folder opening and analysis without re-decoding full
RAWs. Keys: `PROXY_EXT`, `proxy_cache_path()`, `thumb_path()` in `src/engine/sidecar/cache.rs`.

### 4.5. Embedded data

Static data compiled in, no runtime files needed. `assets/looks.json` holds the measured look tables (Natural,
Frontier, Crystal, Pakon grey curves and hue/saturation/value maps), loaded by `src/engine/look/data/` via
`include_str!`. `crosstalk/*.toml` holds one 3×3 dye-crosstalk correction matrix per film (from NegPy, GPL-3; see
`crosstalk/README.md`), embedded by `presets::crosstalk_profiles()`; the generic C-41 matrix is built into the
engine. `assets/fonts` and app icons are embedded/used by the GUI and packaging. `settings::ENGINE_VERSION = 6`
gates analysis compatibility.

## 5. External Integrations / Native APIs

External/OS/hardware boundaries only.

- **Native pickers and app integration** (`src/app/picker.rs`): native file/folder choosers, revealing exports in
  the file manager, and the macOS Dock icon. `objc2` / `objc2-app-kit` / `objc2-foundation` (`NSOpenPanel`,
  `NSSavePanel`, `NSImage`, `NSApplication`) on macOS; `rfd` file dialogs on other platforms.
- **RAW decoding**: the `rawler` crate (`rawler = 0.8`) decodes camera RAW (Bayer/X-Trans CFA handling, camera
  colour matrices, EXIF), LinearRaw scanner DNGs, and provides the X-Trans Markesteijn demosaic. Bresson bins the
  CFA for proxies and applies its own RCD demosaic at full resolution.
- **GPU preview**: `wgpu` via eframe's `egui_wgpu` callback pass, shader compiled from the embedded WGSL at
  runtime. `src/app/gpu/` + `src/app/preview.wgsl` run curve LUTs, the dodge & burn map, the hue-preserving tone
  profile, look, and output colour transform, in parity with the CPU `curve/` + `look/` renderer (guarded by
  `gpu_preview_matches_the_cpu_renderer`). Falls back to the CPU renderer (also the export path) when wgpu is
  unavailable.
- **Scanner drivers (standalone, not linked into the app)**: `nusb` talks to Plustek OpticFilm scanners over USB
  directly (Genesys ASIC protocols, no libusb); `libloading` runtime-loads libsane for `scanners/sane`. libsane is
  initialised once per process under one lock and never unloaded — `sane_exit` must never be called (dll backend
  thread-exit crash).

## 6. Packaging & Distribution (Deployment & Infrastructure)

Single binary crate `nlp_studio`; no server deployment and no CI/CD pipeline in the repository —
`scripts/check-fast.sh` is the local quality gate.

```bash
cargo build --release        # -> target/release/nlp_studio
packaging/make_dmg.sh        # NLP Studio.app + drag-to-Applications DMG in dist/
```

`packaging/make_dmg.sh` builds the release binary, assembles `NLP Studio.app` (bundle id `com.vernl97.nlpstudio`,
icon from `assets/icon.icon` / `packaging/AppIcon.icns`), signs it (Developer ID if available, else ad-hoc;
optional notarization via `NOTARY_PROFILE`), and creates `dist/NLPStudio-<version>-<arch>.dmg`. The release binary
takes an optional folder/file path argument: `nlp_studio [folder]`.

## 7. Security Considerations

The trust boundary is local: the app accesses only files/folders the user opens or picks, plus its own config/cache
directories. Operational editing invariants are catalogued in [AGENTS.md](AGENTS.md), not here.

- **Offline-only.** No network access, accounts, cloud catalog, or telemetry; all conversion, analysis, and export
  happen locally, so local files never leave the machine through the app. Scans, sidecars, and exports are plain
  files in the user's own folders — no at-rest encryption by design, and no network transit to encrypt.
- **`unsafe` confinement.** Principal `unsafe` surfaces are the aarch64 NEON intrinsics in the engine pipeline
  (`prepare`/`render`, scalar fallback on other targets), the OS picker FFI in `src/app/picker.rs` (`objc2`), and
  the SANE FFI in `scanners/sane/src/ffi.rs` behind safe wrappers.
- **Atomic local writes.** Sidecar saves go through a background writer using write-to-sibling-temp-then-rename
  (`write_atomic`), so a reader never sees a half-written sidecar.
- **Licence isolation (GPL-3).** The OpticFilm driver is GPL-3.0-or-later (a port of pyopticfilm), excluded from
  the workspace and not linked into the app. The `crosstalk/` matrices come from NegPy (GPL-3, personal-use data)
  and are embedded as data; do not redistribute them under another licence.
- **Automated boundary checks.** `scripts/check-fast.sh` greps enforce the Section 1 layer rule between engine,
  session, app, and scanner crates.

## 8. Development & Testing Environment

Install a recent stable Rust toolchain (<https://rustup.rs>), then from the repository root:

```bash
cargo build --release                    # full build -> target/release/nlp_studio [folder]
cargo run --release                      # GUI, starting on the Rolls list
cargo run --release -- /path/to/scans    # GUI on a folder or single file
cargo run --release -- help              # CLI help (convert / scan-prep / synth)
scripts/check-fast.sh                    # fmt + clippy + boundaries + golden tests, ~4s warm
cargo fmt --all                          # deterministic formatting (check-fast verifies)
cargo test --quiet chart_quality                     # single test (<filter> = test name)
cargo test --release                                 # engine + app, incl. quality metrics
cargo test --release chart_quality -- --nocapture    # print chart metrics
cargo test --quiet -- chart_quality sidecar::tests settings::tests   # check-fast golden set
cargo test --manifest-path scanners/opticfilm/Cargo.toml --quiet     # standalone driver parity tests
cargo test --manifest-path scanners/sane/Cargo.toml --quiet          # standalone SANE tests (simulated flatbed)
packaging/make_dmg.sh                                # .app + DMG in dist/ (macOS)
```

Testing: Rust's built-in test runner (`cargo test`). Golden conversion-quality gates live in the engine
(`chart_quality` against the `testchart/` model; bounds only tighten), plus sidecar/settings tests and GPU-vs-CPU
parity tests. UI tours use egui_kittest and are ignored tests needing scan fixtures; real-libsane and real-scan
checks are ignored tests needing hardware/fixtures (see headers in `src/app/tests.rs` and `scanners/sane/tests/`).
Code quality: `cargo fmt` (deterministic, `rustfmt.toml`) and clippy `-D warnings` via check-fast, which also runs
the boundary greps, 400-line ratchet, and golden tests. Run check-fast before committing.

## 9. Future Considerations / Roadmap

- **Scanner re-integration**: the parked app-side integration in `attic/` is documented file-by-file in
  [attic/README.md](attic/README.md); restore it only once the drivers are hardware-validated (next bullet).
- **Real-hardware validation.** The OpticFilm port has passed byte-parity tests against pyopticfilm on mock
  transports but has not yet scanned on a physical scanner; validate in order (`status`, then `lamp`, then a small
  `scan --area` before full frames), including the queued bulk reads used by the 7600i v1 replay. SANE scanning was
  validated against mock/simulated scanners and real libsane's `test` backend, but not yet on real hardware.
- **Architectural debt.** Keep the GPU preview and CPU engine in step as `curve/`/`look/` evolve (Section 5).
  Conversion quality is gated by the modelled `testchart/` (a 3-channel model that can mislead on colour
  questions); keep verifying colour changes on real scans (`scan_check`, ignored test).

## 10. Project Identification

Project Name: Bresson (NLP Studio; binary crate `nlp_studio`)

Repository URL: https://github.com/vernl97/Bresson.git

Primary Contact/Team: Bresson maintainers (repository owner `vernl97`)

Date of Last Update: 2026-12-13

## 11. Glossary / Acronyms

- **MelissaRGB**: The engine's working colour space — ProPhoto primaries, D50 white point, sRGB tone response
  (`src/engine/color/`). Camera/bitmap pixels are matrix-converted into linear MelissaRGB early, and prints are
  made there before conversion to the output space.
- **Lab vs Darkroom**: The two roll modes (`RollMode`). *Lab* gives each frame its own colour/density, fading
  toward the roll balance as the frame's neutral-axis confidence drops (like a lab scanner). *Darkroom* prints the
  whole roll at one setting — the roll's levels and balance for every frame, shifted only by exposure difference.
- **Rebate**: The film rebate (border/sprocket area outside the image frames, including the orange colour-negative
  mask). It defines the film base colour and is detected and trimmed by auto-crop; holder/edge detection classifies
  pixels as outside-image, rebate, or image.
- **Crosstalk**: Dye crosstalk — in colour-negative film each dye layer absorbs some unwanted light of the other
  channels, so measured densities leak between channels. The engine removes it with an inverse 3×3 density matrix
  (generic C-41, or a per-film matrix from `crosstalk/`).
- **AnalysisKey**: The hashable subset of `Settings` that changes the analysed negative (engine version, source,
  image type, colour model, crosstalk matrix/strength, film base mode/sample, flat field). Stored in each
  `Analysis`; when the current `AnalysisKey` differs, the frame needs a new Convert instead of reusing the cached
  analysis.
- **Sidecar**: The small human-readable JSON file that stores a frame's non-destructive edits:
  `NLP/<image>.nlp.json` per frame (`Settings`, `Analysis`, metadata, pick/reject flag) and the shared
  `NLP/roll.json` per roll folder. No catalog database is involved.
- **Gain map**: The HDR component of a gain-map JPEG export (Ultra HDR / ISO 21496-1): a per-pixel linear-light
  gain, derived from the negative's highlight headroom above the paper shoulder (up to two stops), stored alongside
  the SDR print so HDR displays can extend highlights while non-HDR viewers show the unchanged SDR image.
- **RCD**: The RCD-style directional demosaic used at full resolution for Bayer RAW files (`src/engine/demosaic/`):
  direction from vertical/ horizontal activity, ratio-corrected green, colour-difference red/blue. Proxies instead
  bin the CFA; X-Trans uses the Markesteijn pass.
- **OpticFilm**: Plustek's line of USB film scanners (Genesys GL128, GL845, GL843, GL842 ASICs). The driver in
  `scanners/opticfilm` is a byte-parity Rust port of pyopticfilm.
- **SANE**: “Scanner Access Now Easy” — the cross-platform scanner API. `scanners/sane` loads libsane at runtime
  and also provides a simulated flatbed for hardware-free tests.
