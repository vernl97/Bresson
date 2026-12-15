//! Cache locations: proxy and thumbnail paths beside each scan.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::project_dir;

/// Extension of the cached analysis proxies (raw f32 pixels behind a short
/// header; earlier versions named them `.json`).
pub const PROXY_EXT: &str = "prx";
fn proxy_dir() -> Option<&'static Path> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = dirs::cache_dir()?.join("nlp-studio").join("proxies");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    })
    .as_deref()
}

pub fn proxy_cache_path(image: &Path) -> Option<PathBuf> {
    let key = cache_key(image)?;
    Some(proxy_dir()?.join(format!("{key:016x}.{PROXY_EXT}")))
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

fn thumb_path_for_key(image: &Path, key: u64) -> Option<PathBuf> {
    let name = image.file_name()?.to_str()?;
    Some(project_dir(image).join(format!("{name}.{:08x}.thumb", key as u32)))
}

/// The grid thumbnail cache, next to the sidecar in the scan folder's `NLP/`
/// (`<file>.<key>.thumb`; the key changes with the file, so stale ones are
/// recognisable by name).
pub fn thumb_path(image: &Path) -> Option<PathBuf> {
    thumb_path_for_key(image, cache_key(image)?)
}

/// Proxy and thumbnail cache paths computed from one metadata stat of the scan.
pub fn cache_paths(image: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let Some(key) = cache_key(image) else {
        return (None, None);
    };
    let proxy = proxy_dir().map(|d| d.join(format!("{key:016x}.{PROXY_EXT}")));
    let thumb = thumb_path_for_key(image, key);
    (proxy, thumb)
}

struct DirListing {
    dir: PathBuf,
    at: Instant,
    entries: Arc<Vec<(String, PathBuf)>>,
}

/// Remove the thumbnails of `image` left by earlier versions of the file.
/// Lists the roll's `NLP/` directory at most once per short interval and
/// binary-searches the cached sorted names, so loading a roll's proxies does
/// not trigger a full directory scan per frame.
pub fn remove_stale_thumbs(image: &Path, keep: &Path) {
    const TTL: Duration = Duration::from_secs(10);
    static LAST: Mutex<Option<DirListing>> = Mutex::new(None);
    let Some(name) = image.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let dir = project_dir(image);
    let entries = {
        let now = Instant::now();
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = last
            .as_ref()
            .filter(|l| l.dir == dir && now.duration_since(l.at) < TTL)
            .map(|l| l.entries.clone());
        match fresh {
            Some(entries) => entries,
            None => {
                let Ok(rd) = std::fs::read_dir(&dir) else {
                    return;
                };
                let mut entries: Vec<(String, PathBuf)> = rd
                    .filter_map(|e| e.ok())
                    .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
                    .collect();
                entries.sort_by(|a, b| a.0.cmp(&b.0));
                let entries = Arc::new(entries);
                *last = Some(DirListing {
                    dir: dir.clone(),
                    at: now,
                    entries: entries.clone(),
                });
                entries
            }
        }
    };
    let prefix = format!("{name}.");
    let start = entries.partition_point(|(n, _)| n.as_str() < prefix.as_str());
    for (f, p) in &entries[start..] {
        if !f.starts_with(&prefix) {
            break;
        }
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
