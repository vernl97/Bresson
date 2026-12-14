//! Cache locations: proxy and thumbnail paths beside each scan.

use std::path::{Path, PathBuf};

use super::project_dir;

/// Extension of the cached analysis proxies (raw f32 pixels behind a short
/// header; earlier versions named them `.json`).
pub const PROXY_EXT: &str = "prx";
pub fn proxy_cache_path(image: &Path) -> Option<PathBuf> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let key = cache_key(image)?;
    let dir = DIR.get_or_init(|| {
        let dir = dirs::cache_dir()?.join("nlp-studio").join("proxies");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    });
    Some(dir.as_ref()?.join(format!("{key:016x}.{PROXY_EXT}")))
}

fn cache_key(image: &Path) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let md = std::fs::metadata(image).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    super::super::decode::DECODE_VERSION.hash(&mut h);
    image.hash(&mut h);
    md.len().hash(&mut h);
    md.modified().ok()?.hash(&mut h);
    Some(h.finish())
}

/// The grid thumbnail cache, next to the sidecar in the scan folder's `NLP/`
/// (`<file>.<key>.thumb`; the key changes with the file, so stale ones are
/// recognisable by name).
pub fn thumb_path(image: &Path) -> Option<PathBuf> {
    let name = image.file_name()?.to_str()?;
    Some(project_dir(image).join(format!("{name}.{:08x}.thumb", cache_key(image)? as u32)))
}

/// Remove the thumbnails of `image` left by earlier versions of the file.
pub fn remove_stale_thumbs(image: &Path, keep: &Path) {
    let Some(name) = image.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let Ok(rd) = std::fs::read_dir(project_dir(image)) else {
        return;
    };
    let prefix = format!("{name}.");
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        let fname = e.file_name();
        let f = fname.to_string_lossy();
        // `<name>.<8 hex>.thumb` exactly, so `a.tif` leaves `a.tif.b.tif.*` alone.
        let is_thumb = f
            .strip_prefix(&prefix)
            .and_then(|r| r.strip_suffix(".thumb"))
            .is_some_and(|k| k.len() == 8 && k.bytes().all(|b| b.is_ascii_hexdigit()));
        if is_thumb && p != keep {
            let _ = std::fs::remove_file(p);
        }
    }
}
