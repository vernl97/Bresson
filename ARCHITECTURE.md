# Architecture Overview — Bresson (`nlp_studio`)

This document is the canonical, living architecture reference for Bresson:
system structure, module boundaries, data stores, external/native APIs,
packaging, safety invariants, development commands, roadmap, identification,
and glossary. Update it as the codebase evolves.

For the user-facing overview and quickstart see [README.md](README.md).
For the stage-by-stage conversion algorithm see
[docs/conversion-engine.md](docs/conversion-engine.md). For agent working
rules see [AGENTS.md](AGENTS.md).

## 1. Project Structure

This section provides a high-level overview of the project's directory and
file structure, categorised by architectural layer or major functional area.
It is essential for quickly navigating the codebase, locating relevant files,
and understanding the overall organization and separation of concerns.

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
│   └── README.md         # Pointer to Section 9 of this document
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

Layer rule, enforced by `scripts/check-fast.sh` boundary greps:
`src/app/` → `src/session/` → `src/engine/`; `src/cli.rs` → `src/engine/`
directly. `src/engine/` must not reference the app, session, CLI, or any GUI
crate. `scanners/` must not reference `nlp_studio`, and the app must not
reference the driver crates while scanning is parked.

## 2. High-Level System Diagram

Major components, module boundaries, and the conversion data flow.
Solid arrows are code/data dependencies in the running app; the dashed
arrow from the GPU preview to `curve/` + `look/` is a parity obligation
(the shader must produce the same print as the CPU engine), and the
dashed scanner link is parked integration that is not built or linked.

```mermaid
flowchart LR
    user["User"]
    app["src/app/ - egui GUI"]
    gpu["GPU preview - preview.wgsl"]
    session["src/session/ - UI-free state and jobs"]
    cli["src/cli.rs - convert, scan-prep, synth"]
    engine["src/engine/ - pure image processing"]
    curve["curve/ + look/ - print engine and looks"]
    decode["decode"]
    prepare["prepare"]
    analyze["analyze"]
    roll["roll"]
    render["render / export"]
    sidecars["NLP/*.nlp.json and NLP/roll.json"]
    scanners["scanners/ - standalone opticfilm and sane drivers"]
    attic["attic/ - parked scan integration, not built"]

    user --> app
    app --> session
    session --> engine
    cli --> engine
    engine --> decode
    decode --> prepare
    prepare --> analyze
    analyze --> roll
    roll --> render
    engine --> curve
    app -.-> gpu
    gpu -.-> curve
    render --> sidecars
    session --> sidecars
    scanners -.-> attic
```

Data flow inside the engine, per frame: `decode` to linear camera RGB →
`prepare` (film base, geometry, density above the base, crosstalk removal) →
`analyze` (levels, neutral axis, auto white balance, skin) → `roll`
(aggregate frames when converting a roll) → `render`/`export` (print LUTs,
look, output colour space, optional sharpening and HDR gain map). Results
and settings persist in sidecars (`NLP/*.nlp.json` per frame, shared
`NLP/roll.json` per roll folder). See
[docs/conversion-engine.md](docs/conversion-engine.md) for the details.

## 3. Core Components

### 3.1. App — `src/app/`

Name: GUI (`NlpApp`)

Description: The eframe/egui interface: Projects/rolls list, roll grid with
pick/reject flags and quick look, single-frame editor, export and convert
dialogs, keyboard shortcuts, and toasts. It renders from `src/session/`,
forwards user intents as session actions, and consumes session events to
update textures and view-local widgets. It owns no conversion logic and
does no disk or heavy work itself. The editor preview can run on the GPU:
`src/app/gpu/` + `preview.wgsl` implement the curve LUTs, dodge & burn,
look, and output transform in wgpu, in parity with `curve/` + `look/`
(guarded by `gpu_preview_matches_the_cpu_renderer`); the CPU renderer is
the fallback and the export path.

Technologies: Rust, eframe/egui 0.35, wgpu (via eframe),
`src/app/preview.wgsl`, native pickers (Section 5).

Deployment: Single native binary; packaged on macOS as `NLP Studio.app`
(Section 6).

### 3.2. Session — `src/session/`

Name: Application session / orchestration layer

Description: UI-free application state behind the GUI: library and roll
state, frame list and selection, editor session, undo/redo history, batch
edits, auto-conversion, and export orchestration. All background work runs
on the rayon pool in `src/session/jobs/` (decode proxies, conversion,
export, thumbnails); the UI thread only dispatches actions and ticks the
session. This layer has no dependency on egui/eframe or `src/app/`.

Technologies: Rust, rayon (job pool), `src/engine/` (`Settings`, sidecars).

Deployment: In-process layer of the single binary; also exercised headlessly
by session tests.

### 3.3. Engine — `src/engine/`

Name: Conversion engine

Description: Pure image processing with no UI or session dependency.
Pipeline: `pipeline/prepare` → `pipeline/analyze` → `pipeline/roll` →
`pipeline/render`; `curve/` is the print engine (per-channel LUTs in
`curve/lut/`, tone profiles, HDR gain table) and `look/` applies measured
photographic looks and sharpening. Also: `decode/` + `demosaic/` (RAW via
rawler, bitmap ICC handling, full-resolution demosaic), `frame/` (rebate/
holder detection and straightening), `heal/`, `denoise/`, `burn.rs`,
`flat.rs`, `gainmap/`, `export/` (TIFF/JPEG, EXIF, embedded ICC), `color/`
(MelissaRGB working space and output transforms), `settings/`, `sidecar/`,
`presets.rs`, and `testchart/` (the modelled ColorChecker used by the
`chart_quality` gate). Every channel's print tone is a pure function of its
own density, so rendering is embarrassingly parallel (rayon).

Technologies: Rust, rawler, image/tiff crates, rayon, serde/serde_json.

Deployment: In-process library code of the single binary; directly callable
from the CLI with no GUI.

### 3.4. CLI — `src/cli.rs`

Name: Headless command-line interface

Description: `nlp_studio convert [options] FILES` (batch conversion, with
`--roll` analysing files together, `--tone`, `--wb`, `--lut`, `--crosstalk`,
`--auto-crop`, `--flat`, `--jpg`, `--hdr`, `--long-edge`, `--name`, `--out`),
`scan-prep` (gamma-encode linear TIF scans), and `synth` (write the modelled
ColorChecker negative from `testchart/`). `src/main.rs` dispatches to the
CLI when the first argument is a subcommand, otherwise launches the GUI
with an optional folder/file path. The CLI calls `src/engine/` directly
(`engine::batch`, `engine::export`) and also writes per-frame sidecars.

Technologies: Rust, rayon; same engine as the GUI.

Deployment: Same single binary, no display required.

### 3.5. Standalone scanners — `scanners/`

Name: Driver crates (`scanners/opticfilm`, `scanners/sane`)

Description: Scanner drivers developed outside the workspace while in-app
scanning is parked in `attic/`. `scanners/opticfilm` is a byte-parity Rust
port of pyopticfilm for Plustek OpticFilm USB scanners (Genesys GL128 /
GL845 / GL843 / GL842 ASICs): parity tests compare USB traffic and pixels
transaction by transaction against the Python driver on mock transports.
`scanners/sane` binds libsane, loaded at runtime, plus a simulated flatbed
for tests. Neither crate is a dependency of `nlp_studio` today; the app
boundary grep forbids referencing them from `src/app/`, and they must never
reference `nlp_studio`. Build and test them standalone (Section 8); see
[scanners/opticfilm/README.md](scanners/opticfilm/README.md).

Technologies: Rust; `nusb` (USB, no libusb) for OpticFilm; `libloading`
runtime-loaded libsane for SANE.

Deployment: Standalone crates only; not linked into the app binary until
the `attic/` integration is restored (Section 9).

## 4. Data Stores

### 4.1. Per-frame sidecars

Name: Frame sidecars (`NLP/<image>.nlp.json`)

Type: Human-readable JSON files beside the scans, in an `NLP/` subfolder of
each roll folder (`src/engine/sidecar/`).

Purpose: Non-destructive editing. Each sidecar stores the frame's `Settings`,
its `Analysis` (levels, base, auto WB, neutral axis, skin) and the
`AnalysisKey` it was computed with, film `metadata`, optional roll data, and
the pick/reject `flag`. A roll folder stays portable: no catalog database.

Key Schemas/Collections: `sidecar::Sidecar` (`version`, `settings`,
`analysis`, `roll`, `metadata`, `flag`). Format version is
`sidecar::VERSION = 3` (`VERSION=3`). Loading never breaks older sidecars:
fields use `#[serde(default)]`, legacy migrations live in `src/engine/sidecar/`
(tested), and legacy sidecars next to the image are moved into `NLP/` on load.
Analyses from older versions are dropped (the frame needs a new Convert);
settings and metadata are kept. Bump `sidecar::VERSION` when the stored
shape changes.

### 4.2. Shared roll sidecar

Name: Roll info (`NLP/roll.json`)

Type: JSON, one per roll folder (`src/engine/sidecar/defaults.rs`).

Purpose: Roll-wide metadata shared by every frame in the folder: name,
shoot date, film metadata (stock, ISO, push/pull, lab, developer), notes,
creation time, and a custom export directory. The aggregated roll analysis
(`RollData`: roll levels, balance, base, excluded frames, common EV) is
stored per frame inside that frame's sidecar (Section 4.1).

Key Schemas/Collections: `RollInfo`; `RollData` in `sidecar::Sidecar::roll`.

### 4.3. Saved defaults

Name: User defaults (`defaults.json`)

Type: JSON in the platform config folder (`dirs::config_dir()/nlp-studio/`,
override with `$NLP_CONFIG_DIR`): last folder and Projects list, default
`Settings` and export settings, user export presets, manual-convert flag,
and the parked Scan panel's `ScanDefaults` (which still round-trips).

Purpose: App-level preferences across sessions; distinct from per-roll data.

Key Schemas/Collections: `sidecar::Defaults` in `defaults.json`.

### 4.4. Caches

Name: Proxy and thumbnail caches

Type: Binary cache files. Analysis proxies (`.prx`, raw f32 pixels) live in
`dirs::cache_dir()/nlp-studio/proxies/`, keyed by a hash of path, size,
modification time, and `decode::DECODE_VERSION` (currently `1`), so a decode
change invalidates cached proxies. Grid thumbnails (`<file>.<key>.thumb`)
live beside the sidecars in the roll's `NLP/` folder; stale thumbnails are
recognisable by name and removed.

Purpose: Fast folder opening and analysis without re-decoding full RAWs.

Key Schemas/Collections: `PROXY_EXT`, `proxy_cache_path()`, `thumb_path()`
in `src/engine/sidecar/cache.rs`.

### 4.5. Embedded data

Name: Looks and crosstalk matrices (compiled in)

Type: Static data embedded at build time, no runtime files needed.

Purpose: `assets/looks.json` holds the measured look tables (Natural,
Frontier, Crystal, Pakon grey curves and hue/saturation/value maps), loaded
by `src/engine/look/data/` via `include_str!`. `crosstalk/*.toml` holds one
3×3 dye-crosstalk correction matrix per film (from NegPy, GPL-3; see
`crosstalk/README.md`), embedded by `presets::crosstalk_profiles()`. The
generic C-41 matrix is built into the engine. `assets/fonts` and app icons
are embedded/used by the GUI and packaging.

Key Schemas/Collections: `assets/looks.json`; `crosstalk/*.toml`
(`CROSSTALK_FILES` in `src/engine/presets.rs`); `settings::ENGINE_VERSION = 6`
gates analysis compatibility (Section 7).

## 5. External Integrations / APIs

### 5.1. Native platform APIs (file pickers, app integration)

Service Name: Native open/save panels and macOS app integration

Purpose: Native file/folder choosers (`src/app/picker.rs`), revealing
exports in the file manager, and setting the macOS Dock icon.

Integration Method: `objc2` / `objc2-app-kit` / `objc2-foundation`
(`NSOpenPanel`, `NSSavePanel`, `NSImage`, `NSApplication`) on macOS;
`rfd` file dialogs on other platforms. Direct FFI/library calls, no network.

### 5.2. RAW decoding

Service Name: `rawler`

Purpose: Decoding camera RAW files (Bayer/X-Trans CFA handling, camera
colour matrices, EXIF), LinearRaw scanner DNGs, and X-Trans Markesteijn
demosaic. Bresson bins the CFA for proxies and applies its own RCD demosaic
at full resolution.

Integration Method: Rust crate dependency (`rawler = 0.8`).

### 5.3. GPU preview

Service Name: `wgpu` (via eframe's `egui_wgpu` renderer)

Purpose: Editor preview in `src/app/gpu/` running `src/app/preview.wgsl`:
curve LUTs, dodge & burn map, hue-preserving tone profile, look, and output
colour transform on the GPU, in parity with the CPU `curve/` + `look/`
renderer. Falls back to CPU rendering when wgpu is unavailable.

Integration Method: `eframe::egui_wgpu` callback pass; shader compiled from
the embedded WGSL source at runtime.

### 5.4. Scanner drivers (standalone)

Service Name: `nusb` (OpticFilm USB) and `libsane` (SANE flatbeds)

Purpose: `scanners/opticfilm` talks to Plustek OpticFilm scanners over USB
directly (Genesys ASIC protocols, no libusb). `scanners/sane` drives SANE
backends through libsane, loaded at runtime.

Integration Method: `nusb` crate (OpticFilm); `libloading` runtime-loaded
libsane (SANE). libsane is initialised once per process under one lock and
is never unloaded — `sane_exit` must never be called (dll backend
thread-exit crash). Neither driver is linked into the app while scanning
is parked (Section 9).

### 5.5. Explicitly none (offline-only)

Service Name: —

Purpose: Bresson is offline-only: no accounts, no cloud catalog, no network
services, no telemetry. All conversion, analysis, and export happen locally
from files the user points at.

Integration Method: No network dependencies in `Cargo.toml`.

## 6. Deployment & Infrastructure

Cloud Provider: None. Bresson is a local desktop application; there is no
server deployment, account system, or hosted service.

Key Services Used: Single Rust binary crate (`nlp_studio`). Development and
CI-equivalent checks run locally via `scripts/check-fast.sh` (Section 7/8).

Build and packaging:

```bash
cargo build --release        # -> target/release/nlp_studio
packaging/make_dmg.sh        # NLP Studio.app + drag-to-Applications DMG in dist/
```

`packaging/make_dmg.sh` builds the release binary, assembles
`NLP Studio.app` (bundle id `com.vernl97.nlpstudio`, icon from
`assets/icon.icon`/`packaging/AppIcon.icns`), signs it (Developer ID if
available, else ad-hoc; optional notarization via `NOTARY_PROFILE`), and
creates `dist/NLPStudio-<version>-<arch>.dmg`. The release binary takes an
optional folder/file path argument to open directly:
`nlp_studio [folder]`. There is no CI/CD pipeline in the repository;
`scripts/check-fast.sh` is the local quality gate.

Monitoring & Logging: None in production. Diagnostics are local: toasts in
the UI, `chart_quality`/`scan_check` test harnesses, and the OpticFilm
driver's trace JSON in standalone tests.

## 7. Security Considerations

Authentication: None. Single-user local desktop app; no accounts or remote
users exist.

Authorization: None applicable. The app only accesses files and folders the
user opens or picks, plus its own config/cache directories.

Data Encryption: None at rest by design: scans, sidecars, and exports are
plain files in the user's own folders. There is no network transit to
encrypt (offline-only, Section 5.5).

Key Security Tools/Practices: Safety here is architectural — module
boundaries, invariants, and licence isolation, enforced by
`scripts/check-fast.sh`:

- **Boundaries + size ratchet.** `scripts/check-fast.sh` greps for forbidden
  references: `src/engine` must not reference `crate::app`, `crate::session`,
  `crate::cli`, `eframe`, or `egui`; `src/session` must not reference
  `crate::app`, `eframe`, or `egui`; `src/app` must not reference
  `opticfilm`/`sane`; the scanner crates must not reference `nlp_studio`.
  It also enforces a **400-line limit** on production files under `src/`
  (tests and the `scan_check`/`perf_bench` harnesses are exempt).
- **Analysis invalidation.** A new `Settings` field that affects analysis
  must be added to `AnalysisKey` (with `#[serde(default)]` on new fields),
  or frames wrongly skip re-analysis. Bump `settings::ENGINE_VERSION`
  (currently `6`) when analysis meaning changes, and `sidecar::VERSION`
  (currently `3`) when the stored sidecar/roll shape changes. Never break
  loading of existing sidecars; legacy migrations are tested.
- **Atomic writes.** Sidecar saves go through a background writer using
  write-to-sibling-temp-then-rename (`write_atomic`), so a reader never
  sees a half-written sidecar and a slow drive never stalls the UI.
- **No UI-thread work.** Disk and heavy work must not run on the UI thread;
  use the `src/session/jobs/` pool. GPU preview code must stay in step with
  `curve/`/`look/` (`gpu_preview_matches_the_cpu_renderer` guards it).
- **Licence isolation (GPL-3).** The OpticFilm driver is GPL-3.0-or-later
  (a port of pyopticfilm) and is excluded from the workspace and not linked
  into the app. The `crosstalk/` matrices come from NegPy (GPL-3,
  personal-use data) and are embedded as data; do not redistribute them
  under another licence.
- **Offline-only.** No network access, accounts, or external services
  (Section 5.5), so local files never leave the machine through the app.

## 8. Development & Testing Environment

Local Setup Instructions: Install a recent stable Rust toolchain
(<https://rustup.rs>), then build and run from the repository root:

```bash
cargo build --release                    # full build -> target/release/nlp_studio [folder]
cargo run --release                      # GUI, starting on the Rolls list
cargo run --release -- /path/to/scans    # GUI on a folder or single file
cargo run --release -- help              # CLI help (convert / scan-prep / synth)
scripts/check-fast.sh                    # fmt + clippy + boundaries + golden tests, ~4s warm
cargo fmt --all                          # deterministic formatting (check-fast verifies)
```

Testing Frameworks: Rust's built-in test runner (`cargo test`). Golden
conversion-quality gates live in the engine (`chart_quality` against the
`testchart/` model; bounds only tighten), plus sidecar/settings tests and
GPU-vs-CPU parity tests. UI tours use egui_kittest and are ignored tests
needing scan fixtures; real-libsane and real-scan checks are ignored tests
needing hardware/fixtures (see headers in `src/app/tests.rs` and
`scanners/sane/tests/`).

```bash
cargo test --quiet chart_quality                     # single test (<filter> = test name)
cargo test --release                                 # engine + app, incl. quality metrics
cargo test --release chart_quality -- --nocapture    # print chart metrics
cargo test --quiet -- chart_quality sidecar::tests settings::tests   # the check-fast golden set
cargo test --manifest-path scanners/opticfilm/Cargo.toml --quiet     # standalone driver parity tests
cargo test --manifest-path scanners/sane/Cargo.toml --quiet          # standalone SANE tests (simulated flatbed)
packaging/make_dmg.sh                                # .app + DMG in dist/ (macOS)
```

Code Quality Tools: `cargo fmt` (deterministic formatting, `rustfmt.toml`),
clippy with all lints denied (`-D warnings` via check-fast), the boundary
greps and 400-line ratchet in `scripts/check-fast.sh`, and the golden tests
it runs. There is no separate CI pipeline in the repo; run check-fast before
committing.

## 9. Future Considerations / Roadmap

- **Re-integrate parked scanning (`attic/`).** The app-side scanner
  integration is preserved verbatim in `attic/` (not built):
  `attic/scanner.rs` (scanner worker thread, device listing,
  prescan/scan plumbing; was `src/app/scanner.rs`, includes unit tests),
  `attic/scan_panel.rs` (Scan panel UI and `ScanState`; was
  `src/app/scan_panel.rs`), and `attic/scan_dng.rs` (LinearRaw DNG / TIFF16
  writer; was `src/engine/scan_dng.rs`). Git history holds the pre-parking
  state. Removed with them (recover from the commit before parking): the
  Scan button and panel rendering in `folder.rs`, `JobResult::Scan` in the
  jobs pool, the `NlpApp.scan` field / `add_scanned_frame` / scan-event
  handling in `mod.rs`, and the four scan-panel kittest tests in
  `src/app/tests.rs`. Kept on purpose: `sidecar::Defaults.scan`
  (`ScanDefaults`) still round-trips through `defaults.json`, and the
  scan-source settings (VueScan/SilverFast/TIF) still apply to converting
  existing scan files. Re-integration steps: (1) remove the two drivers
  from `[workspace] exclude` in the root `Cargo.toml` and restore
  `opticfilm`/`sane` path dependencies on `nlp_studio`; (2) move the three
  files back (`src/app/`, `src/app/`, `src/engine/`), restore the `mod`
  declarations and the integration points above; (3) `scripts/check-fast.sh`
  regains its sane/opticfilm steps. See the pointer in
  [attic/README.md](attic/README.md).
- **Real-hardware driver validation.** The OpticFilm Rust port has passed
  byte-parity tests against pyopticfilm on mock transports, but has not yet
  run a scan on a physical scanner (the outstanding real-hardware checks);
  validate in order (`status`, then
  `lamp`, then a small `scan --area` before full frames), including the
  queued bulk reads used by the 7600i v1 replay. SANE scanning was validated
  against mock/simulated scanners and real libsane's `test` backend, but not
  yet on real hardware. No in-app scanning ships until both drivers are
  hardware-validated and the `attic/` integration is restored.
- **Keep the GPU preview and CPU engine in step** as `curve/`/`look/`
  evolve; any print-model change must land in both `src/app/preview.wgsl`
  and the CPU renderer, guarded by the parity test.
- **Conversion quality** is gated by the modelled `testchart/` (a 3-channel
  model that can mislead on colour questions); continue verifying colour
  changes on real scans (`scan_check`, ignored test) and only tighten
  `chart_quality` bounds.

## 10. Project Identification

Project Name: Bresson (NLP Studio; binary crate `nlp_studio`)

Repository URL: https://github.com/vernl97/Bresson.git

Primary Contact/Team: Bresson maintainers (repository owner `vernl97`)

Date of Last Update: 2026-12-13

## 11. Glossary / Acronyms

- **MelissaRGB**: The engine's working colour space — ProPhoto primaries,
  D50 white point, sRGB tone response (`src/engine/color/`). Camera/bitmap
  pixels are matrix-converted into linear MelissaRGB early, and prints are
  made there before conversion to the output space.
- **Lab vs Darkroom**: The two roll modes (`RollMode`). *Lab* gives each
  frame its own colour/density, fading toward the roll balance as the
  frame's neutral-axis confidence drops (like a lab scanner). *Darkroom*
  prints the whole roll at one setting — the roll's levels and balance for
  every frame, shifted only by exposure difference.
- **Rebate**: The film rebate (border/sprocket area outside the image
  frames, including the orange colour-negative mask). It defines the film
  base colour and is detected and trimmed by auto-crop; holding/edge
  detection classifies pixels as outside-image, rebate, or image.
- **Crosstalk**: Dye crosstalk — in colour-negative film each dye layer
  absorbs some unwanted light of the other channels, so measured densities
  leak between channels. The engine removes it with an inverse 3×3 density
  matrix (generic C-41, or a per-film matrix from `crosstalk/`).
- **AnalysisKey**: The hashable subset of `Settings` that changes the
  analysed negative (engine version, source, image type, colour model,
  crosstalk matrix/strength, film base mode/sample, flat field). Stored in
  each `Analysis`; when the current `AnalysisKey` differs, the frame needs
  a new Convert instead of reusing the cached analysis.
- **Sidecar**: The small human-readable JSON file that stores a frame's
  non-destructive edits: `NLP/<image>.nlp.json` per frame (`Settings`,
  `Analysis`, metadata, pick/reject flag) and the shared `NLP/roll.json`
  per roll folder. No catalog database is involved.
- **Gain map**: The HDR component of a gain-map JPEG export (Ultra HDR /
  ISO 21496-1): a per-pixel linear-light gain, derived from the negative's
  highlight headroom above the paper shoulder (up to two stops), stored
  alongside the SDR print so HDR displays can extend highlights while
  non-HDR viewers show the unchanged SDR image.
- **RCD**: The RCD-style directional demosaic used at full resolution for
  Bayer RAW files (`src/engine/demosaic/`): direction from vertical/
  horizontal activity, ratio-corrected green, colour-difference red/blue.
  Proxies instead bin the CFA; X-Trans uses rawler's Markesteijn pass.
- **OpticFilm**: Plustek's line of USB film scanners (Genesys GL128, GL845,
  GL843, GL842 ASICs). The driver in `scanners/opticfilm` is a byte-parity
  Rust port of pyopticfilm.
- **SANE**: “Scanner Access Now Easy” — the cross-platform scanner API.
  `scanners/sane` loads libsane at runtime and also provides a simulated
  flatbed for hardware-free tests.
