//! Proxy and preview loading: the disk cache on top of the decoder, plus
//! network-folder detection and proxy concurrency.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::engine::decode::{self, SourceImage};
use crate::engine::sidecar;

use super::super::types::THUMB_SIZE;
use super::cache::{CACHE_CAP, maybe_trim_cache, read_cache_hit, write_cache};
use super::{EDITOR_SIZE, PROXY_SIZE};

static NETWORK_FOLDER: AtomicBool = AtomicBool::new(false);

/// Note whether the open folder is on a network drive, where waiting on the
/// share, not the CPU, limits loading.
pub fn set_network_folder(dir: &Path) {
    NETWORK_FOLDER.store(is_network_path(dir), Ordering::Relaxed);
}

/// How many proxy decodes to keep in flight.
pub fn proxy_concurrency() -> usize {
    let cpu = (rayon::current_num_threads() / 2).max(2);
    if NETWORK_FOLDER.load(Ordering::Relaxed) {
        cpu.max(6)
    } else {
        cpu
    }
}

#[cfg(unix)]
fn is_network_path(p: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(p.as_os_str().as_bytes()) else {
        return false;
    };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        let name: Vec<u8> = st
            .f_fstypename
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect();
        matches!(
            name.as_slice(),
            b"smbfs" | b"nfs" | b"afpfs" | b"webdav" | b"cifs"
        )
    }
    #[cfg(target_os = "linux")]
    {
        // smb2, cifs, nfs, ncpfs
        matches!(
            st.f_type as u64,
            0xFE53_4D42 | 0xFF53_4D42 | 0x6969 | 0x564C
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = st;
        false
    }
}

#[cfg(not(unix))]
fn is_network_path(p: &Path) -> bool {
    // UNC paths (\\server\share).
    p.to_string_lossy().starts_with(r"\\")
}

/// Load the analysis/thumbnail proxy, using the disk cache when possible.
pub fn load_proxy(path: &Path) -> anyhow::Result<SourceImage> {
    let cache = sidecar::proxy_cache_path(path);
    if let Some(img) = cache.as_deref().and_then(read_cache_hit) {
        return Ok(img);
    }
    let img = decode::load(path, Some(PROXY_SIZE))?;
    if let Some(c) = &cache {
        write_cache(c, &img);
        maybe_trim_cache(c.parent(), sidecar::PROXY_EXT, CACHE_CAP);
    }
    Ok(img)
}

/// [`load_proxy`] for the grid's background job: a cache miss returns the
/// decoded proxy immediately and streams the cache file to disk on the pool.
fn load_proxy_async(path: &Path, cache: Option<&Path>) -> anyhow::Result<Arc<SourceImage>> {
    if let Some(img) = cache.and_then(read_cache_hit) {
        return Ok(Arc::new(img));
    }
    let img = Arc::new(decode::load(path, Some(PROXY_SIZE))?);
    if let Some(c) = cache {
        let c = c.to_path_buf();
        let img = img.clone();
        rayon::spawn(move || {
            write_cache(&c, &img);
            maybe_trim_cache(c.parent(), sidecar::PROXY_EXT, CACHE_CAP);
        });
    }
    Ok(img)
}

/// Downscale a proxy to the grid thumbnail source.
fn make_thumb(p: &SourceImage) -> SourceImage {
    let (data, width, height) = decode::downscale(&p.data, p.width, p.height, THUMB_SIZE);
    SourceImage {
        data,
        width,
        height,
        to_melissa: p.to_melissa,
        as_shot_wb: p.as_shot_wb,
        is_raw: p.is_raw,
        info: p.info.clone(),
    }
}

fn editor_cache_path(image: &Path) -> Option<PathBuf> {
    sidecar::proxy_cache_path(image).map(|c| c.with_extension("ed"))
}

/// Load the editor preview, from the local disk cache when possible, so
/// reopening a frame on a network drive does not read the whole file again.
/// A cache miss writes the decoded preview to disk on the pool while the UI
/// already receives the pixels, so a large/first write never delays the
/// first rendered preview.
pub fn load_editor(path: &Path) -> anyhow::Result<Arc<SourceImage>> {
    let cache = editor_cache_path(path);
    if let Some(img) = cache.as_deref().and_then(read_cache_hit) {
        return Ok(Arc::new(img));
    }
    let img = Arc::new(decode::load(path, Some(EDITOR_SIZE))?);
    if let Some(c) = cache {
        let img = img.clone();
        rayon::spawn(move || {
            write_cache(&c, &img);
            maybe_trim_cache(c.parent(), "ed", CACHE_CAP);
        });
    }
    Ok(img)
}

pub(crate) fn load_proxy_and_thumb(path: &Path) -> anyhow::Result<(Arc<SourceImage>, SourceImage)> {
    let (proxy_cache, thumb_cache) = sidecar::cache_paths(path);
    let proxy = load_proxy_async(path, proxy_cache.as_deref())?;
    if let Some(c) = &thumb_cache
        && let Some(thumb) = super::cache::read_cache(c)
    {
        return Ok((proxy, thumb));
    }
    let thumb = make_thumb(&proxy);
    if let Some(c) = &thumb_cache
        && !c.exists()
    {
        let _ = std::fs::create_dir_all(sidecar::project_dir(path));
        write_cache(c, &thumb);
        sidecar::remove_stale_thumbs(path, c);
    }
    Ok((proxy, thumb))
}

// ---- conversion ------------------------------------------------------------------
