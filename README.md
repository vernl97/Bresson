# Bresson

**Convert and manage film negatives in one fast native app.**

Bresson turns camera scans and film-scanner output into finished positives. It reads RAW negatives (a camera pointed at a light table), TIFF/JPEG/PNG scans and scanner DNGs produced by film scanners. A density-based print engine converts each frame, and you edit, cull and export from a Lightroom-style interface. There is also a headless CLI for batch work.

It is a native macOS app (SwiftUI + Metal) backed by a Rust engine, plus a headless CLI: no Lightroom, no catalog database, no subscription. Edits live in small human-readable JSON sidecars next to your scans, so a roll folder stays portable.

![A roll as a grid of converted frames](docs/images/roll-grid.png)

## Why it exists

Film photographers digitise rolls, not single images. Generic photo editors treat a scan as a digital photo; Bresson treats it as a negative that belongs to a roll.

- **Density-based conversion.** A scan becomes per-channel density above the film base, and that density is printed onto a paper curve, the way a lab print is made. Neutrals stay neutral from shadows to highlights; the film's crossover and dye crosstalk are modelled rather than fought with sliders.
- **Roll-aware.** Frames are analysed together. *Lab* mode gives each frame its own colour and density, like a lab scanner. *Darkroom* mode prints the whole roll at one setting. Roll info (film stock, ISO, push/pull, lab, developer) is shared across frames and ends up in EXIF and file names.
- **Automatic frame prep.** Film rebate and holder are detected and trimmed; frames are cropped and straightened for you. Unconverted frames convert automatically when a folder opens.
- **Scanning, parked for now.** In-app scanning from Plustek OpticFilm scanners and SANE flatbeds is parked in `attic/` while the driver crates in `scanners/` are developed separately. Converting existing scanner output works as usual.
- **Non-destructive and open.** Settings go to `NLP/<file>.nlp.json`, roll metadata to `NLP/roll.json`.

## Tour

### Rolls and the grid

The start screen lists your rolls with a mosaic of three frames each. Opening one shows a uniform grid with pick / reject flags (`P` / `X` / `U`), filters (All, Picks, Unflagged, Rejected), box selection, and a Space quick look. Export and the contact sheet act on the selection, or on the frames on show.

Hold `N` to see the raw negatives behind the grid:

![The same roll shown as negatives](docs/images/roll-negatives.png)

### Editor

A single-frame editor with a histogram / curves panel, tone profile, white balance (presets, neutral eyedropper, temperature and tint), exposure and tone sliders, colour toning and looks, before / after and split views, and a clipping overlay. A filmstrip runs along the bottom.

Tools: **Crop & Straighten** (aspect lock, level line, auto frame detection), **Heal** (dust and scratch spots, Lightroom-style), and **Dodge & Burn** (a local print-time brush).

![The editor](docs/images/editor.png)

### Scanning (parked)

In-app scanning is parked: the scan panel and its worker thread are preserved in `attic/` (not built), and the OpticFilm and SANE driver crates are excluded from the workspace so they can be developed and tested standalone (see Tests below, and `attic/README.md` for re-integration). Scanner-produced files — VueScan/SilverFast DNGs, linear TIFFs — still open, convert and join rolls exactly as before.

### Export

Positives as TIFF (8/16-bit) or JPEG in sRGB, AdobeRGB or ProPhoto, with an embedded ICC profile and EXIF, optional HDR gain-map JPEGs, presets, size limits and a file-name template. A contact sheet JPEG of a roll is one click.

## Install and run

You need a recent stable [Rust toolchain](https://rustup.rs) and Xcode.

```bash
scripts/build-rust-ffi.sh                # build libnlp_studio.a
open macos/NLPStudio.xcodeproj           # build and run the app in Xcode

cargo run --release -- help              # CLI help (convert / scan-prep / synth)
```

## Command line

```bash
cargo run --release -- convert [--roll] [--roll-process NAME] [--tone NAME] [--wb NAME] \
    [--lut NAME] [--auto-crop] [--aspect NAME] [--flat FILE] [--jpg] [--hdr] \
    [--long-edge PX] [--name TEMPLATE] [--out DIR] FILES
cargo run --release -- scan-prep FILES     # gamma-encode linear TIF scans
cargo run --release -- synth [out.tif] [ev]  # write the modelled ColorChecker negative
```

- `--roll` analyses the files together (2+ frames); `--roll-process` is `Lab` (default) or `Darkroom`.
- `--auto-crop` crops and straightens to the detected frame, in the shape given by `--aspect` (Original, Free, 1:1, 2:3, 4:5, …).
- `--flat` divides out uneven light with a flat-field frame.
- `--name` takes the export file-name template (`{name}`, `{n:03}`, `{stock}`, `{iso}`, `{date}`).

## Keyboard

Press `?` in the app for the full shortcut sheet. A few to start: `Enter` opens a frame, `Space` quick-looks, `P` / `X` / `U` flag, `C` crop, `Q` heal, `K` dodge & burn, `B` before / after, `J` clipping, `⌘Z` undo.

## How the conversion works

For each frame: decode to linear RGB, find the film base, convert to density, remove dye crosstalk, analyse levels on a 600 px proxy (neutral-axis fit, crossover bend, skin-aware midtone), then print through a tone profile with white-balance filtration, looks and an output colour space. The roll supplies the film's properties; Lab mode fades each frame towards the roll balance as its own confidence drops.

Conversion quality is measured on a physically modelled ColorChecker negative (`src/engine/testchart/`) and on real rolls. See [docs/conversion-engine.md](docs/conversion-engine.md) for the stage-by-stage walkthrough and [ARCHITECTURE.md](ARCHITECTURE.md) for the system structure.

## Repository layout

| Path | Contents |
|---|---|
| `src/engine/` | Pure image processing: decode, density, analysis, print engine, looks, export |
| `src/session/` | UI-free application state, roll/sidecar management, background jobs, export orchestration |
| `src/ffi/` | C ABI over the session for the macOS app (dispatch, preview, tools) |
| `macos/` | SwiftUI + Metal macOS app (Xcode project, bridges the FFI staticlib) |
| `src/cli.rs` | The `convert`, `scan-prep` and `synth` commands |
| `scanners/opticfilm` | Plustek OpticFilm driver: a parity-tested Rust port of pyopticfilm (GPL-3); standalone, excluded from the workspace |
| `scanners/sane` | SANE bindings (libsane loaded at runtime) and a simulated flatbed; standalone, excluded from the workspace |
| `attic/` | Parked app-side scanner integration (scan panel and worker), not built |
| `crosstalk/` | Film dye crosstalk matrices (see its README) |
| `docs/` | Engine documentation ([docs/conversion-engine.md](docs/conversion-engine.md)) |
| `ARCHITECTURE.md` | Canonical architecture reference (structure, data stores, packaging, roadmap) |

For the full layout and how the pieces fit together, see [ARCHITECTURE.md](ARCHITECTURE.md).

## Tests

```bash
cargo test --release                        # engine + session + FFI, including conversion quality metrics
cargo test --release chart_quality -- --nocapture
cargo test --manifest-path scanners/opticfilm/Cargo.toml --release  # driver parity with pyopticfilm (standalone)
cargo test --manifest-path scanners/sane/Cargo.toml --release       # SANE layer against its simulated flatbed (standalone)
xcodebuild test -project macos/NLPStudio.xcodeproj -scheme NLPStudio  # Swift wire models + Metal parity
```

## Status and licence

The driver crates are developed standalone, excluded from the workspace; their in-app scanning integration is parked in `attic/`. Scanning was validated against mock and simulated scanners (and real libsane's `test` backend) but has not yet run on real hardware. The OpticFilm driver crate is GPL-3 (the app does not currently link it). Film crosstalk data comes from NegPy (GPL-3, personal use).
