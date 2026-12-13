# Attic — parked scanner integration

The app-side scanning feature is preserved here while the OpticFilm
(`scanners/opticfilm`) and SANE (`scanners/sane`) drivers are developed
separately. These files are **not built**: `scanner.rs` (worker thread),
`scan_panel.rs` (Scan panel UI) and `scan_dng.rs` (LinearRaw DNG/TIFF16
writer) are kept verbatim, recoverable from git history, so scanning can
be re-integrated when the drivers are ready.

Re-integration steps, the removed integration points, and the
real-hardware validation still needed are documented once, in
[../ARCHITECTURE.md](../ARCHITECTURE.md) (Section 9). The drivers stay
excluded from the workspace meanwhile; build/test them standalone, e.g.
`cargo test --manifest-path scanners/opticfilm/Cargo.toml`.
