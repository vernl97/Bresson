//! The proxy/thumbnail disk cache: read, write and least-recently-used
//! trimming beside each scan.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::engine::decode::{SourceImage, SourceInfo};
use crate::engine::sidecar;

// ---- proxy cache -----------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct ProxyHeader {
    width: usize,
    height: usize,
    to_melissa: [[f32; 3]; 3],
    as_shot_wb: [f32; 3],
    is_raw: bool,
    info: SourceInfo,
}

const MAGIC: &[u8; 8] = b"NLPPRX04";

pub(super) fn read_cache(p: &Path) -> Option<SourceImage> {
    let mut f = std::fs::File::open(p).ok()?;
    read_cache_file(&mut f)
}

/// Read a cache file from an already open handle: header first, then the
/// pixel payload straight into the output allocation (no intermediate
/// whole-file buffer and no zero-fill copy).
fn read_cache_file(f: &mut std::fs::File) -> Option<SourceImage> {
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ok()?;
    if &head[..8] != MAGIC {
        return None;
    }
    let hl = u32::from_le_bytes(head[8..12].try_into().ok()?) as usize;
    if hl > 1 << 20 {
        return None;
    }
    let mut hbuf = vec![0u8; hl];
    f.read_exact(&mut hbuf).ok()?;
    let h: ProxyHeader = serde_json::from_slice(&hbuf).ok()?;
    let n = h.width.checked_mul(h.height)?;
    let bytes = n.checked_mul(12)?;
    let expected = 12usize.checked_add(hl)?.checked_add(bytes)?;
    if f.metadata().ok()?.len() as usize != expected {
        return None;
    }
    // Written as native f32, as on this (little-endian) host.
    let mut data: Vec<[f32; 3]> = Vec::with_capacity(n);
    {
        let spare = data.spare_capacity_mut();
        // SAFETY: `spare` has room for `bytes` bytes of `[f32; 3]`; the read
        // overwrites every byte, and `set_len` runs only after it succeeds.
        let raw = unsafe { std::slice::from_raw_parts_mut(spare.as_mut_ptr().cast::<u8>(), bytes) };
        f.read_exact(raw).ok()?;
    }
    // SAFETY: every element was initialised by the successful read above.
    unsafe { data.set_len(n) };
    Some(SourceImage {
        width: h.width,
        height: h.height,
        data,
        to_melissa: h.to_melissa,
        as_shot_wb: h.as_shot_wb,
        is_raw: h.is_raw,
        info: h.info,
    })
}

pub(super) fn write_cache(p: &Path, s: &SourceImage) {
    let h = ProxyHeader {
        width: s.width,
        height: s.height,
        to_melissa: s.to_melissa,
        as_shot_wb: s.as_shot_wb,
        is_raw: s.is_raw,
        info: s.info.clone(),
    };
    let Ok(hj) = serde_json::to_vec(&h) else {
        return;
    };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Write beside and rename, so a reader never sees a half-written file.
    // Header and pixel payload stream straight from the image: no temporary
    // full-size copy of the pixel data.
    let Some(name) = p.file_name() else { return };
    let tmp = p.with_file_name(format!("{}.tmp", name.to_string_lossy()));
    let mut head = Vec::with_capacity(12 + hj.len());
    head.extend_from_slice(MAGIC);
    head.extend_from_slice(&(hj.len() as u32).to_le_bytes());
    head.extend_from_slice(&hj);
    if let Ok(mut f) = std::fs::File::create(&tmp)
        && f.write_all(&head).is_ok()
        && f.write_all(bytemuck::cast_slice(&s.data)).is_ok()
    {
        drop(f);
        let _ = std::fs::rename(&tmp, p);
    }
}

pub(super) const CACHE_CAP: u64 = 2 << 30;

/// Read a cache file and mark it as used, so trimming drops the least
/// recently used files rather than the least recently written. One open
/// handle does both the read and the mtime touch.
pub(super) fn read_cache_hit(p: &Path) -> Option<SourceImage> {
    if let Ok(mut f) = std::fs::File::options().read(true).write(true).open(p) {
        let img = read_cache_file(&mut f)?;
        let _ = f.set_modified(std::time::SystemTime::now());
        return Some(img);
    }
    read_cache(p)
}

/// Trim at most once per interval per `(dir, ext)`: every cache miss calls
/// this, and a full directory scan per write made large rolls quadratic on
/// network shares.
pub(super) fn maybe_trim_cache(dir: Option<&Path>, ext: &str, cap: u64) {
    const INTERVAL: Duration = Duration::from_secs(10);
    static LAST: Mutex<Option<(PathBuf, String, Instant)>> = Mutex::new(None);
    let Some(dir) = dir else { return };
    let now = Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((d, e, t)) = last.as_ref()
            && *d == dir
            && e == ext
            && now.duration_since(*t) < INTERVAL
        {
            return;
        }
        *last = Some((dir.to_path_buf(), ext.to_string(), now));
    }
    trim_cache(Some(dir), ext, cap);
}

/// Keep the files with extension `ext` in the cache `dir` under `cap` bytes,
/// dropping the least recently used first. Also sweeps what earlier versions
/// left there (proxies named `.json`, grid thumbnails, which now live in each
/// roll's `NLP/`) and temporary files of writes that never finished.
pub(super) fn trim_cache(dir: Option<&Path>, ext: &str, cap: u64) {
    let Some(rd) = dir.and_then(|d| std::fs::read_dir(d).ok()) else {
        return;
    };
    let now = std::time::SystemTime::now();
    let mut files = Vec::new();
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        let Some(x) = p.extension().and_then(|x| x.to_str()) else {
            continue;
        };
        let Ok(m) = e.metadata() else { continue };
        let Ok(modified) = m.modified() else { continue };
        let stale_tmp = x == "tmp"
            && now
                .duration_since(modified)
                .is_ok_and(|d| d.as_secs() > 3600);
        if x == "json" || x == "thumb" || stale_tmp {
            let _ = std::fs::remove_file(&p);
        } else if x == ext {
            files.push((modified, m.len(), p));
        }
    }
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, len, p) in files {
        if total <= cap {
            break;
        }
        if std::fs::remove_file(p).is_ok() {
            total -= len;
        }
    }
}

pub(super) fn thumb_cache_path(image: &Path) -> Option<PathBuf> {
    sidecar::thumb_path(image)
}

/// The cached grid thumbnail source, if any: about 1 MB against the proxy's 8 MB.
pub fn read_thumb(image: &Path) -> Option<SourceImage> {
    read_cache(&thumb_cache_path(image)?)
}

/// The cached proxy, if any, without ever decoding the image.
pub fn read_cached_proxy(image: &Path) -> Option<SourceImage> {
    read_cache_hit(&sidecar::proxy_cache_path(image)?)
}
