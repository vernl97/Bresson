//! The proxy/thumbnail disk cache: read, write and least-recently-used
//! trimming beside each scan.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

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
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    if buf.len() < 12 || &buf[..8] != MAGIC {
        return None;
    }
    let hl = u32::from_le_bytes(buf[8..12].try_into().ok()?) as usize;
    let h: ProxyHeader = serde_json::from_slice(buf.get(12..12 + hl)?).ok()?;
    let body = buf.get(12 + hl..)?;
    if body.len() != h.width * h.height * 12 {
        return None;
    }
    // Written as native f32, as on this (little-endian) host.
    let mut data = vec![[0.0f32; 3]; h.width * h.height];
    bytemuck::cast_slice_mut::<[f32; 3], u8>(&mut data).copy_from_slice(body);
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
    let mut out = Vec::with_capacity(12 + hj.len() + s.data.len() * 12);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(hj.len() as u32).to_le_bytes());
    out.extend_from_slice(&hj);
    out.extend_from_slice(bytemuck::cast_slice(&s.data));
    // Write beside and rename, so a reader never sees a half-written file.
    let Some(name) = p.file_name() else { return };
    let tmp = p.with_file_name(format!("{}.tmp", name.to_string_lossy()));
    if std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(&out))
        .is_ok()
    {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub(super) const CACHE_CAP: u64 = 2 << 30;

/// Read a cache file and mark it as used, so trimming drops the least
/// recently used files rather than the least recently written.
pub(super) fn read_cache_hit(p: &Path) -> Option<SourceImage> {
    let img = read_cache(p)?;
    if let Ok(f) = std::fs::File::options().write(true).open(p) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(img)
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
