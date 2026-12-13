# Attic — parked scanner integration

The app-side scanning feature lives here while the OpticFilm
(`scanners/opticfilm`) and SANE (`scanners/sane`) drivers are developed
separately. These files are **not built**: they are preserved verbatim (git
history has the pre-parking state) so scanning can be re-integrated when the
drivers are ready. High-level roadmap context is in
[../ARCHITECTURE.md](../ARCHITECTURE.md) (Section 9); the file- and
symbol-level restoration notes below live only here.

- `scanner.rs` — scanner worker thread, device listing, prescan/scan
  plumbing (was `src/app/scanner.rs`; includes its unit tests)
- `scan_panel.rs` — the Scan panel UI and `ScanState`
  (was `src/app/scan_panel.rs`)
- `scan_dng.rs` — LinearRaw DNG / TIFF16 writer for scan output
  (was `src/engine/scan_dng.rs`)

Removed with them (recover from git history, e.g. the commit before parking):
the Scan button and panel rendering in `folder.rs`, `JobResult::Scan` in the
jobs pool (`src/session/jobs/`), the `NlpApp.scan` field /
`add_scanned_frame` / scan-event handling in `mod.rs`
(`src/app/mod.rs`), and the four scan-panel kittest tests in
`src/app/tests.rs`.

Kept in place on purpose: `sidecar::Defaults.scan` (`ScanDefaults`) still
round-trips through `defaults.json`, and the scan-*source* settings
(VueScan/SilverFast/TIF) still apply to converting existing scan files.

Driver crates are excluded from the workspace (see root `Cargo.toml`
`exclude`); build/test them standalone with e.g.
`cargo test --manifest-path scanners/opticfilm/Cargo.toml`. Neither driver
has yet been validated on real hardware (see ARCHITECTURE.md Section 9).

## Re-integrating

1. Remove the two drivers from `[workspace] exclude` in the root `Cargo.toml`
   and restore `opticfilm`/`sane` path dependencies on `nlp_studio`.
2. Move the three files back (`src/app/`, `src/app/`, `src/engine/`), restore
   the `mod` declarations and the integration points listed above
   (`folder.rs`, `JobResult::Scan`, `NlpApp.scan`, `add_scanned_frame`, and
   the four scan-panel kittest tests in `src/app/tests.rs`).
3. `scripts/check-fast.sh` regains its sane/opticfilm steps.
