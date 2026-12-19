# Architecture Overview — Bresson (`nlp_studio`)

This document is the canonical, living architecture reference for Bresson:
system structure, module boundaries, data stores, external/native APIs,
packaging, architectural invariants, development commands, roadmap,
identification, and glossary. Update it as the codebase evolves.

For the user-facing overview and quickstart see [README.md](README.md).
For the stage-by-stage conversion algorithm see
[docs/conversion-engine.md](docs/conversion-engine.md). For agent working
rules and pre-commit constraints see [AGENTS.md](AGENTS.md).

## 1. Project Structure

Directory and file structure categorised by architectural layer and major
functional area:

```
[Bresson]/
├── .github/
│   └── workflows/
│       └── ci.yml        # Hosted CI: check-fast.sh + unsigned xcodebuild test
├── Cargo.toml            # Single binary crate `nlp_studio` (workspace root)
├── README.md             # User-facing overview and quickstart
├── ARCHITECTURE.md       # This document
├── AGENTS.md             # Agent working rules and hard constraints
├── rustfmt.toml          # Deterministic formatting config
├── src/
│   ├── lib.rs            # Library root: engine, session, optional cli/ffi
│   ├── main.rs           # Headless CLI entry point
│   ├── cli.rs            # Headless `convert` / `synth`
│   ├── test_support.rs   # Shared test helpers (`#[cfg(test)]`)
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
│   │   ├── curve/        # Print engine; lookup tables and level fits
│   │   │   ├── levels/   # Levels / neutral-axis / tone fits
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
│   │   ├── sidecar/      # `NLP/*.nlp.json`, `NLP/roll.json`, defaults, cache, queued writer
│   │   ├── presets.rs    # Film/crosstalk/calibration presets (embedded data)
│   │   ├── skin.rs       # Skin-tone detection for the midtone key
│   │   ├── testchart/    # Physically modelled ColorChecker negative (tests)
│   │   ├── batch.rs      # Headless batch conversion used by the CLI
│   │   ├── contact.rs    # Contact-sheet rendering
│   │   ├── scan_check.rs # Ignored real-scan quality harness (`#[cfg(test)]`)
│   │   └── perf_bench.rs # Standalone performance harness (exempt from line ratchet)
│   ├── session/          # UI-free application state and orchestration
│   │   ├── jobs/         # Rayon background job pool (no work on UI thread)
│   │   ├── library/      # Roll/folder library state and persistence
│   │   ├── preview/      # Preview request/cache/render state
│   │   ├── roll/         # Roll session state and summaries
│   │   ├── tools/        # Crop/heal/burn session tool state
│   │   ├── types/        # Frame/edit/roll/progress/UI types
│   │   ├── action.rs     # Serializable `Action` user intents
│   │   ├── events.rs     # Serializable `SessionEvent` worker results
│   │   ├── runtime.rs    # Revisioned dispatch/event plumbing
│   │   ├── summary.rs    # Snapshot builders (roll/editor/projects)
│   │   ├── snapshot.rs   # Serializable snapshot types
│   │   ├── images.rs     # `ImageRegistry` for id-addressed pixels
│   │   ├── gpu_data.rs   # GPU preview table/transform payloads
│   │   ├── auto.rs       # Auto-conversion and roll-pass orchestration
│   │   ├── batch.rs      # Batch edits across selected frames
│   │   ├── proxy.rs      # Proxy/thumbnail load orchestration
│   │   ├── convert.rs    # Conversion orchestration
│   │   ├── export.rs     # Export orchestration / queue
│   │   ├── editor.rs     # Editor session state
│   │   ├── history.rs    # Undo/redo history
│   │   ├── lifecycle.rs  # Session startup/shutdown and loading
│   │   ├── results.rs    # Worker result application
│   │   └── work.rs       # Tick/work scheduling helpers
│   └── ffi/              # C ABI for the macOS app (staticlib)
│       ├── mod.rs        # Handle, image views, lifecycle/free functions
│       ├── dispatch.rs   # JSON `Action` dispatch and snapshots
│       ├── lease.rs      # Image-view leases
│       ├── preview/      # CPU/GPU preview requests, update and readout
│       └── tools.rs      # Crop/heal/burn tool endpoints
├── macos/                # SwiftUI + Metal macOS app (links libnlp_studio.a)
│   ├── NLPStudio/        # App, Bridge/, Editor/, Roll/, Metal/, DesignSystem/, Preview/, Welcome/
│   ├── NLPStudioTests/   # Wire-model and Metal-vs-CPU parity tests
│   └── NLPStudio.xcodeproj
├── assets/               # Embedded data: looks.json, fonts, app icons
├── crosstalk/            # Embedded film dye crosstalk matrices (NegPy, GPL-3)
├── docs/
│   └── conversion-engine.md  # Stage-by-stage conversion walkthrough
├── packaging/
│   ├── make_dmg.sh       # Build `NLP Studio.app` + drag-to-Applications DMG
│   └── AppIcon.icns      # Fallback app icon
└── scripts/
    ├── build-rust-ffi.sh # Build the FFI staticlib (debug/fast/release)
    └── check-fast.sh     # fmt + all-features clippy + boundaries + Rust/Swift line ratchets + ignore sync + full cargo test + FFI tests
```

Layer rule, enforced by `scripts/check-fast.sh` boundary greps:
`macos/` → `src/ffi/` → `src/session/` → `src/engine/`; `src/cli.rs` →
`src/engine/` directly. `src/engine/` must not reference the FFI layer,
session, CLI, or any GUI crate (`crate::app`, `eframe`, `egui`).
`src/session/` must not reference `crate::ffi`, `crate::cli`, `crate::app`,
`eframe`, or `egui`; `src/ffi/` must not reference GUI crates. Production
Rust and Swift files stay <=400 lines (see §7).

## 2. High-Level System Diagram

Top-level module boundaries and data flow. Solid arrows are code/data
dependencies in the running app; the dashed parity arrows require the
GPU preview shader to match `curve/` + `look/` in the CPU engine.

```mermaid
flowchart LR
    user["User"] --> app["macos/ (SwiftUI GUI)"]
    app --> ffi["src/ffi/ (C ABI staticlib)"]
    ffi --> session["src/session/ (state & jobs)"]
    session --> engine["src/engine/ (pure processing)"]
    cli["src/cli.rs (CLI)"] --> engine

    app -. "preview" .-> gpu["macos/ Metal (Preview.metal)"]
    gpu -. "parity" .-> curve["engine/curve/ + look/"]

    engine --> sidecars["NLP/*.nlp.json & NLP/roll.json"]
    session --> sidecars
```

Per-frame data flow inside `src/engine/`:
`decode` (linear camera RGB) → `prepare` (film base, geometry, density above
base, crosstalk removal) → `analyze` (levels, neutral axis, auto WB, skin)
→ `roll` (aggregate frames when converting a roll) → `render`/`export`
(print LUTs, look, output colour space, optional sharpening and HDR gain
map). See [docs/conversion-engine.md](docs/conversion-engine.md) for stage
details.

## 3. Core Components

### 3.1. macOS App — `macos/`

- **Responsibility:** The SwiftUI + Metal interface: Projects/rolls list,
  roll grid with pick/reject flags and quick look, single-frame editor,
  export and convert dialogs, keyboard shortcuts, and toasts.
- **Boundaries:** Lives outside the Rust workspace and links the FFI
  staticlib (`libnlp_studio.a`) produced by `scripts/build-rust-ffi.sh`.
  It renders from session snapshots, forwards user intents as JSON
  `Action` values, and consumes `SessionEvent`s. It owns no conversion
  logic and performs no disk or heavy work on the UI thread.
- **Preview path:** `macos/NLPStudio/Metal/Preview.metal` accelerates curve
  LUTs, dodge & burn, look, and output transform on the GPU in parity with
  `curve/` + `look/` (guarded by `NLPStudioTests/MetalParityTests.swift`);
  the CPU renderer is the fallback and the export path.

### 3.2. FFI — `src/ffi/`

- **Responsibility:** A C ABI over `src/session/` for the macOS app: an
  opaque handle owning a `Session` and `PreviewEngine`, JSON
  dispatch/snapshot entry points, CPU and GPU preview requests, image
  views that borrow handle memory, and the crop/heal/burn tool endpoints.
- **Boundaries:** Depends on `session` and `engine` only; never on a GUI
  framework. C strings returned by `*_json`
  functions are caller-owned (`nlp_string_free`); borrowed image views stay
  valid until freed, replaced, or the handle is released.
- **Panics:** Every `nlp_*` function runs its body through `src/ffi/guard.rs`,
  which turns a Rust panic into the function's usual failure value (null,
  false, 0 or empty JSON) plus one error toast. Calls that may change the
  preview mark it stale, or fully reset it if its own update panicked; ticks
  and read-only calls leave it alone. `Session::tick` isolates its steps, so
  one that panics can't skip autosave. This needs `panic = "unwind"`.
- **Build:** `cargo build --no-default-features --features ffi` (or
  `scripts/build-rust-ffi.sh [debug|fast|release]`; Xcode Debug uses the
  `fast` profile, Release uses `release`).

### 3.3. Session — `src/session/`

- **Responsibility:** UI-free application state and orchestration behind the
  GUI: library and roll state, frame list and selection, editor session,
  undo/redo history, batch edits, auto-conversion, and export queues.
- **Boundaries:** Has zero dependency on a GUI framework, the FFI layer, or
  the macOS app. Runs all background work (proxy decoding, conversion,
  export, thumbnails) on the `rayon` pool in `src/session/jobs/`; the UI
  thread only dispatches actions and ticks the session.
- **UI contract:** the session is driven by serializable [`Action`] values
  (`dispatch`) and reports back as serializable [`SessionEvent`]s
  (`take_events`); a UI renders from `roll_snapshot` (including the Projects
  rows) and `editor_snapshot` (each stamps the session `revision`, which
  changes on every dispatch and on every busy tick), so a front end never reads
  `Session` fields directly. Finished pixels live in the session
  `ImageRegistry` and travel by id: thumbnails, covers and overlays are
  replaced as a set, releasing the images they replace; the UI copies
  pixels into its own textures and calls `release_image` for anything it
  consumes outside a snapshot slot. This keeps the SwiftUI app and any
  future front end on the same state machine.

### 3.4. Engine — `src/engine/`

- **Responsibility:** Pure image processing and persistence models:
  - Pipeline: `pipeline/prepare` → `pipeline/analyze` → `pipeline/roll` →
    `pipeline/render`.
  - Print & look: `curve/` (per-channel LUTs in `curve/lut/`, tone profiles,
    HDR gain table) and `look/` (measured photographic looks and sharpening).
  - Pre/post & IO: `decode/` + `demosaic/` (RCD full-res demosaic, CFA-binned
    proxies), `frame/` (auto-crop/straighten), `heal/`, `denoise/`, `burn.rs`,
    `flat.rs`, `gainmap/` (ISO 21496-1), `export/` (TIFF/JPEG, EXIF, ICC),
    `color/` (MelissaRGB working space), `settings/`, `sidecar/`, `presets.rs`,
    and `testchart/` (modelled ColorChecker for `chart_quality`).
- **Boundaries:** No UI or session dependencies; callable directly by the CLI.
  Every channel's print tone is a pure function of its own density, making
  rendering parallel across pixels via `rayon`.

### 3.5. CLI — `src/cli.rs`

- **Responsibility:** Headless subcommands dispatched from `src/main.rs`:
  - `nlp_studio convert [options] FILES` (`--roll`, `--roll-process`, `--tone`,
    `--wb`, `--lut`, `--crosstalk`, `--crosstalk-strength`, `--auto-crop`,
    `--aspect`, `--flat`, `--jpg`, `--hdr`, `--long-edge`, `--name`, `--out`)
  - `synth` (write the modelled ColorChecker negative from `testchart/`)
- **Boundaries:** Calls `src/engine/` directly (`engine::batch`,
  `engine::export`) without `src/session/` or a display server, and writes
  per-frame sidecars.

## 4. Data Stores

### 4.1. Per-Frame Sidecars (`NLP/<image>.nlp.json`)

- **Type & Location:** Human-readable JSON in an `NLP/` subfolder of each
  roll folder (`src/engine/sidecar/`). Keeps roll folders portable with no
  catalog database.
- **Schema & Versioning:** `sidecar::Sidecar` (`version`, `settings`,
  `analysis`, `roll`, `metadata`, `flag`), currently `sidecar::VERSION = 3`.
  All fields use `#[serde(default)]` and tested legacy migrations in
  `src/engine/sidecar/` (legacy sidecars next to the image move into `NLP/`
  on load). Analyses from older versions are dropped (requiring re-Convert),
  while settings and metadata are preserved. Bump `sidecar::VERSION` when
  the stored shape changes.

### 4.2. Shared Roll Sidecar (`NLP/roll.json`)

- **Type & Location:** JSON, one per roll folder
  (`src/engine/sidecar/defaults.rs`).
- **Schema:** `RollInfo` stores roll-wide metadata (`name`, `date`, the
  `FilmMetadata` block — camera make/model, lens, film stock, film ISO,
  shot-at ISO, shutter, aperture, developer, development notes — plus `notes`,
  `created`, and `export_dir`). Aggregated roll analysis (`RollData`: id, roll
  levels, balance, base, frame count, excluded frames, auto WB, common EV) is
  stored per frame in `Sidecar::roll`.

### 4.3. User Defaults (`defaults.json`)

- **Type & Location:** JSON in `dirs::config_dir()/nlp-studio/` (override
  with `$NLP_CONFIG_DIR`).
- **Schema:** `sidecar::Defaults` stores last folder, Projects list, default
  `Settings` and export settings, user export presets, and the
  manual-convert flag.

### 4.4. Caches

- **Analysis proxies (`.prx`) and editor previews (`.ed`):** Binary files in
  `dirs::cache_dir()/nlp-studio/proxies/`, keyed by a hash of path, size,
  mtime, and `decode::DECODE_VERSION` (currently `1`). Each is a JSON header
  (after magic `NLPPRX04`) followed by raw `f32` pixels; `.ed` caches the
  full-size editor preview (`load_editor`) for network folders. Each cache is
  trimmed least-recently-used to a 2 GiB cap (`CACHE_CAP`).
- **Grid thumbnails (`<file>.<key>.thumb`):** Stored in each roll's `NLP/`
  folder in the same proxy cache format; stale thumbnails are identified by
  filename and pruned.
- **Key types:** `PROXY_EXT`, `proxy_cache_path()`, and `thumb_path()` in
  `src/engine/sidecar/cache.rs`; read/write/trim logic in
  `src/session/jobs/cache.rs`.

### 4.5. Embedded Build-Time Data

- `assets/looks.json`: Measured look tables (Natural, Frontier, Crystal,
  Pakon grey curves and HSV maps), embedded via `include_str!` in
  `src/engine/look/data/`.
- `crosstalk/*.toml`: Per-film 3×3 dye-crosstalk matrices (from NegPy,
  GPL-3; see `crosstalk/README.md`), embedded by
  `presets::crosstalk_profiles()` (`CROSSTALK_FILES` in
  `src/engine/presets.rs`). Generic C-41 is built into the engine.
- `assets/fonts` and app icons: Embedded by the contact-sheet renderer and
  used by macOS packaging.

## 5. External Integrations & Native APIs

| Integration | Crate / Mechanism | Usage & Constraints |
|---|---|---|
| **macOS UI shell** | SwiftUI + AppKit (Xcode project in `macos/`) | Native windows, file pickers, menus, and the roll/editor UI; links the Rust staticlib and calls the C ABI in `src/ffi/`. |
| **RAW decoding** | `rawler = 0.8` | Decodes camera RAWs (Bayer/X-Trans CFA, camera colour matrices, EXIF), LinearRaw scanner DNGs, and X-Trans Markesteijn demosaic. |
| **GPU preview** | Metal (`macos/NLPStudio/Metal/`) | `Preview.metal` renders the editor preview from session `gpudata` (curve LUTs, dodge & burn, look, output); falls back to CPU rendering if Metal is unavailable. |

## 6. Deployment & Infrastructure

- **Runtime model:** Offline-only native desktop app (SwiftUI + Metal) and
  a headless CLI (`nlp_studio [convert|synth]`). No cloud
  services, accounts, network dependencies in `Cargo.toml`, or telemetry.
- **Build & macOS packaging:**
  ```bash
  cargo build --release                 # -> target/release/nlp_studio (CLI)
  scripts/build-rust-ffi.sh release     # -> target/release/libnlp_studio.a
  open macos/NLPStudio.xcodeproj        # build the SwiftUI app in Xcode
  ```
  The Xcode project runs `scripts/build-rust-ffi.sh "$RUST_PROFILE"` as a
  build phase and links `libnlp_studio.a` (`RUST_PROFILE = fast` for Debug,
  `release` for Release). `packaging/make_dmg.sh` runs a Release
  `xcodebuild`, applies the icon/version and Developer ID (or ad-hoc)
  signature, and writes the drag-to-Applications DMG.
- **CI & diagnostics:** Hosted CI (`.github/workflows/ci.yml`) runs on pushes
  to `main`, pull requests, and manual dispatch on GitHub's `xcode-27` runner
  (macOS 27, Xcode 27.3; the app deploys to macOS 26), with Rust pinned to
  1.94.0 and cargo caching. It runs `scripts/check-fast.sh`, then unsigned
  `xcodebuild test`; `MetalParityTests` skips when there is no Metal device.
  Ignored real-scan tests never run in the gate or CI because the scans are
  not in git. Production diagnostics are local UI toasts and the
  `chart_quality`/`scan_check` harnesses.

## 7. Architectural Invariants & Security

Keep this section aligned with [AGENTS.md](AGENTS.md). Because Bresson is
an offline-only local desktop app with no authentication, network transit, or
encryption at rest, safety is enforced via structural invariants and
`scripts/check-fast.sh`:

1. **Module boundaries & 400-line file ratchet:** `scripts/check-fast.sh`
   enforces import greps (`src/engine` cannot reference `crate::app`,
   `crate::session`, `crate::ffi`, `crate::cli`, `eframe`, or `egui`;
   `src/session` cannot reference `crate::app`, `crate::ffi`, `crate::cli`,
   `eframe`, or `egui`; `src/ffi` cannot reference `crate::app`, `eframe`, or
   `egui`) and a **400-line limit** on production Rust files under `src/`
   (`tests.rs` and the `scan_check`/`perf_bench` harnesses are exempt) and on
   all production Swift files under `macos/NLPStudio/` (Xcode tests live in
   `macos/NLPStudioTests/`). The script also checks that `.ignore`,
   `.rgignore`, `.claudeignore`, and `.cursorignore` are byte-identical.
2. **Analysis & sidecar invalidation:** Any new `Settings` field affecting
   analysis must be included in `AnalysisKey` (with `#[serde(default)]` on
   new fields) so frames do not wrongly reuse stale analyses. Bump
   `settings::ENGINE_VERSION` (currently `6`) when analysis semantics
   change, and `sidecar::VERSION` (currently `3`) when stored sidecar/roll
   schemas change. Never break backward-compatible loading of existing
   sidecars.
3. **Atomic sidecar writes:** Sidecar saves go through a background writer
   using write-to-sibling-temp-then-rename (`write_atomic`) so readers
   never observe partial files and slow drives never stall the UI.
4. **No UI-thread blocking & GPU/CPU parity:** Disk and heavy compute must
   run on `src/session/jobs/`, never on the UI thread. Any print-model
   change in `curve/` or `look/` must also land in
   `macos/NLPStudio/Metal/Preview.metal` (`MetalParityTests.swift` guards
   parity).
5. **GPL-3 licence isolation:** `crosstalk/*.toml` (from `NegPy`) is
   GPL-3. Do not redistribute the `crosstalk/` matrices under another
   licence.

## 8. Development & Testing Environment

Local setup requires a recent stable Rust toolchain (<https://rustup.rs>):

```bash
cargo build --release                    # CLI -> target/release/nlp_studio
cargo run --release -- help              # CLI help (convert / synth)
scripts/build-rust-ffi.sh fast           # staticlib for SwiftUI app Debug (no LTO)
scripts/build-rust-ffi.sh release        # staticlib for SwiftUI app Release/DMG
open macos/NLPStudio.xcodeproj           # build/run the macOS app in Xcode
scripts/check-fast.sh                    # fmt + all-features clippy (-D warnings) + boundaries + Rust/Swift line ratchets + ignore sync + full cargo test + FFI tests (~4s warm)
cargo fmt --all                          # deterministic formatting (rustfmt.toml)
```

Test commands:

```bash
cargo test --quiet chart_quality                                   # single test filter
cargo test --release                                               # engine + session + CLI tests, incl. quality metrics
cargo test --release chart_quality -- --nocapture                  # print chart metrics
cargo test --no-default-features --features ffi --quiet ffi::tests # FFI contract tests
xcodebuild test -project macos/NLPStudio.xcodeproj -scheme NLPStudio # wire + Metal parity tests
```

Ignored tests requiring real scans live in `src/engine/scan_check.rs`; they
never run in the gate or CI because the scans are not in git.
Always run `scripts/check-fast.sh` before committing.

## 9. Future Considerations / Roadmap

- **GPU preview parity & conversion quality:** Keep
  `macos/NLPStudio/Metal/Preview.metal` in step with `curve/` + `look/`,
  verify colour changes against real scans via `scan_check`, and only
  tighten `chart_quality` bounds.

## 10. Project Identification

- **Project Name:** Bresson (NLP Studio; binary crate `nlp_studio`)
- **Repository URL:** <https://github.com/vernl97/Bresson.git>
- **Maintainers:** Bresson maintainers (`vernl97`)
- **Last Updated:** 2026-12-15

## 11. Glossary & Acronyms

- **MelissaRGB:** The engine's working colour space — ProPhoto primaries,
  D50 white point, sRGB tone response (`src/engine/color/`). Camera/bitmap
  pixels are matrix-converted into linear MelissaRGB early, and prints are
  made there before conversion to the output space.
- **Lab vs Darkroom:** The two roll modes (`RollMode`). *Lab* gives each
  frame its own colour/density, fading toward the roll balance as the
  frame's neutral-axis confidence drops (like a lab scanner). *Darkroom*
  prints the whole roll at one setting — the roll's levels and balance for
  every frame, shifted only by exposure difference.
- **Rebate:** The film rebate (border/sprocket area outside the image
  frames, including the orange colour-negative mask). It defines the film
  base colour and is detected and trimmed by auto-crop; holder/edge
  detection classifies pixels as outside-image, rebate, or image.
- **Crosstalk:** Dye crosstalk — in colour-negative film each dye layer
  absorbs some unwanted light of the other channels, so measured densities
  leak between channels. The engine removes it with an inverse 3×3 density
  matrix (generic C-41, or a per-film matrix from `crosstalk/`).
- **AnalysisKey:** The hashable subset of `Settings` that changes the
  analysed negative (engine version, source, image type, colour model,
  crosstalk matrix/strength, film base mode/sample, flat field). Stored in
  each `Analysis`; when the current `AnalysisKey` differs, the frame needs
  a new Convert instead of reusing the cached analysis.
- **Sidecar:** The small human-readable JSON file that stores a frame's
  non-destructive edits: `NLP/<image>.nlp.json` per frame (`Settings`,
  `Analysis`, metadata, pick/reject flag) and the shared `NLP/roll.json`
  per roll folder. No catalog database is involved.
- **Gain map:** The HDR component of a gain-map JPEG export (Ultra HDR /
  ISO 21496-1): a per-pixel linear-light gain, derived from the negative's
  highlight headroom above the paper shoulder (up to two stops), stored
  alongside the SDR print so HDR displays can extend highlights while
  non-HDR viewers show the unchanged SDR image.
- **RCD:** The RCD-style directional demosaic used at full resolution for
  Bayer RAW files (`src/engine/demosaic/`): direction from vertical/
  horizontal activity, ratio-corrected green, colour-difference red/blue.
  Proxies instead bin the CFA; X-Trans uses `rawler`'s Markesteijn pass.
