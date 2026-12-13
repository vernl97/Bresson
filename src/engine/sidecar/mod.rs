//! Per-image persistence (`<image>.nlp.json` next to the scan — the
//! equivalent of the plugin's catalog metadata) and saved defaults.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::curve::Levels;
use super::pipeline::{Analysis, AutoWb, RollBalance};
use super::settings::{FilmMetadata, Settings, fold_point_sliders};

mod cache;
mod defaults;
#[cfg(test)]
mod tests;

pub use cache::{PROXY_EXT, proxy_cache_path, remove_stale_thumbs, thumb_path};
pub use defaults::{
    Defaults, RollInfo, forget_project, load_defaults, load_defaults_from, load_roll_info,
    relocate_project, remember_project, save_defaults, save_defaults_to, save_roll_info,
};

#[cfg(test)]
pub use defaults::roll_info_path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RollData {
    pub id: String,
    /// The roll's levels at one exposure for the whole roll.
    pub levels: Levels,
    /// The roll's colour balance (film slopes and filtration).
    pub balance: RollBalance,
    pub base: [f32; 3],
    pub frames: usize,
    pub excluded: Vec<String>,
    /// Roll-wide auto WB (from the frames' averaged grey densities).
    #[serde(default)]
    pub auto_wb: Option<AutoWb>,
    /// The roll's common exposure value, when frames had EXIF.
    #[serde(default)]
    pub common_ev: Option<f64>,
}

/// Sidecar format version. Version 3 holds density analyses and roll
/// balances; analyses and rolls of older files are dropped when loading
/// (the frame needs a new Convert), their settings and metadata are kept.
pub const VERSION: u32 = 3;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sidecar {
    pub version: u32,
    pub settings: Settings,
    pub analysis: Option<Analysis>,
    pub roll: Option<RollData>,
    pub metadata: FilmMetadata,
    /// Pick / reject mark from culling the roll.
    pub flag: Flag,
}

/// A frame's cull mark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

impl Sidecar {
    pub fn is_converted(&self) -> bool {
        self.analysis.is_some()
    }
}

pub fn project_dir(image: &Path) -> PathBuf {
    let parent = image.parent().unwrap_or(Path::new(""));
    if parent.as_os_str().is_empty() {
        PathBuf::from("NLP")
    } else {
        parent.join("NLP")
    }
}

pub fn sidecar_path(image: &Path) -> PathBuf {
    let name = image
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image");
    project_dir(image).join(format!("{name}.nlp.json"))
}

pub(super) fn legacy_sidecar_path(image: &Path) -> PathBuf {
    let name = image
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image");
    image.with_file_name(format!("{name}.nlp.json"))
}

pub fn load(image: &Path) -> Option<Sidecar> {
    let p = sidecar_path(image);
    let s = if let Ok(s) = std::fs::read_to_string(&p) {
        s
    } else {
        let legacy = legacy_sidecar_path(image);
        let s = std::fs::read_to_string(&legacy).ok()?;
        // Automatically move the legacy file to the NLP folder so the scan folder is clean
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::rename(&legacy, &p).is_err() {
            let _ = std::fs::write(&p, &s);
            let _ = std::fs::remove_file(&legacy);
        }
        s
    };
    parse(&s)
}

/// Parse a sidecar, keeping whatever part of an older one still applies.
fn parse(s: &str) -> Option<Sidecar> {
    let mut v: serde_json::Value = serde_json::from_str(s).ok()?;
    if let Some(settings) = v.get_mut("settings") {
        fold_point_sliders(settings);
    }
    let field = |k: &str| v.get(k).cloned().unwrap_or(serde_json::Value::Null);
    let version = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let current = version >= VERSION;
    Some(Sidecar {
        version,
        settings: serde_json::from_value(field("settings")).unwrap_or_default(),
        analysis: current
            .then(|| serde_json::from_value(field("analysis")).ok())
            .flatten(),
        roll: current
            .then(|| serde_json::from_value(field("roll")).ok())
            .flatten(),
        metadata: serde_json::from_value(field("metadata")).unwrap_or_default(),
        flag: serde_json::from_value(field("flag")).unwrap_or_default(),
    })
}

pub fn save(image: &Path, sc: &Sidecar) -> Result<()> {
    let path = sidecar_path(image);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut sc = sc.clone();
    sc.version = VERSION;
    std::fs::write(&path, serde_json::to_string_pretty(&sc)?)?;
    Ok(())
}

/// Serialize a sidecar on the caller's thread and write it from the
/// background writer, so a slow (network) drive never stalls the UI. Writes
/// go out in order and a newer one for the same file replaces a queued one.
/// Failures come back from `take_save_errors`; `flush` waits for the queue.
pub fn save_queued(image: &Path, sc: &Sidecar) -> Result<()> {
    let mut sc = sc.clone();
    sc.version = VERSION;
    let json = serde_json::to_string_pretty(&sc)?;
    let _ = writer().send(SaveMsg::Write(sidecar_path(image), json));
    Ok(())
}

/// Wait until every queued sidecar write has reached the disk.
pub fn flush() {
    let (tx, rx) = std::sync::mpsc::channel();
    if writer().send(SaveMsg::Flush(tx)).is_ok() {
        let _ = rx.recv();
    }
}

/// Messages about sidecars the writer could not save, oldest first.
pub fn take_save_errors() -> Vec<String> {
    std::mem::take(&mut *SAVE_ERRORS.lock().unwrap_or_else(|e| e.into_inner()))
}

enum SaveMsg {
    Write(PathBuf, String),
    Flush(std::sync::mpsc::Sender<()>),
}

static SAVE_ERRORS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn writer() -> &'static std::sync::mpsc::Sender<SaveMsg> {
    use std::sync::OnceLock;
    static TX: OnceLock<std::sync::mpsc::Sender<SaveMsg>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<SaveMsg>();
        std::thread::Builder::new()
            .name("sidecar-writer".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    // Take everything queued: the last write per file wins.
                    let mut writes: Vec<(PathBuf, String)> = Vec::new();
                    let mut flushes = Vec::new();
                    let mut absorb = |m: SaveMsg| match m {
                        SaveMsg::Write(p, j) => {
                            writes.retain(|(q, _)| *q != p);
                            writes.push((p, j));
                        }
                        SaveMsg::Flush(f) => flushes.push(f),
                    };
                    absorb(first);
                    while let Ok(m) = rx.try_recv() {
                        absorb(m);
                    }
                    for (path, json) in writes {
                        if let Err(e) = write_atomic(&path, &json) {
                            let name = path.file_name().unwrap_or_default().to_string_lossy();
                            SAVE_ERRORS
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push(format!("Could not save settings {name}: {e:#}"));
                        }
                    }
                    for f in flushes {
                        let _ = f.send(());
                    }
                }
            })
            .expect("spawn sidecar writer");
        tx
    })
}

static WRITE_ATOMIC_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Write beside and rename, so a reader never sees a half-written sidecar.
/// The temp name carries the PID and an atomic counter so concurrent
/// writes (or writers in different processes) never clobber one another's
/// `.tmp` file.
pub(super) fn write_atomic(path: &Path, content: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let seq = WRITE_ATOMIC_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{name}.tmp-{}-{seq}", std::process::id()));
    std::fs::write(&tmp, content)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// `$NLP_CONFIG_DIR`, else the platform config folder. Test builds always
/// use a per-process temp folder — host `$NLP_CONFIG_DIR` is deliberately
/// not read under `cfg(test)`, so a test run can never redirect its writes
/// to the user's real config.
pub(super) fn config_dir() -> Option<PathBuf> {
    #[cfg(test)]
    let d = std::env::temp_dir().join(format!("nlp-studio-test-{}", std::process::id()));
    #[cfg(not(test))]
    let d = match std::env::var_os("NLP_CONFIG_DIR") {
        Some(d) => PathBuf::from(d),
        None => dirs::config_dir()?.join("nlp-studio"),
    };
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}
