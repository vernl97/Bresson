//! Per-image persistence (`<image>.nlp.json` next to the scan — the
//! equivalent of the plugin's catalog metadata) and saved defaults.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::curve::Levels;
use super::pipeline::{Analysis, AutoWb, RollBalance};
use super::settings::{FilmMetadata, Settings, fold_point_sliders};

mod cache;
mod defaults;
mod queue;
#[cfg(test)]
mod tests;

pub use cache::{PROXY_EXT, cache_paths, proxy_cache_path, remove_stale_thumbs, thumb_path};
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

fn read_sidecar_text(image: &Path) -> Option<String> {
    let p = sidecar_path(image);
    if let Ok(s) = std::fs::read_to_string(&p) {
        return Some(s);
    }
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
    Some(s)
}

pub fn load(image: &Path) -> Option<Sidecar> {
    let p = sidecar_path(image);
    if let Some(sc) = queue::cached(&p) {
        let mut sc = (*sc).clone();
        sc.version = VERSION;
        return Some(sc);
    }
    let s = read_sidecar_text(image)?;
    parse(&s)
}

/// The lightweight fields the Projects cover pass needs from a sidecar.
#[derive(Clone, Copy, Debug)]
pub struct SidecarSummary {
    pub flag: Flag,
    pub converted: bool,
}

#[derive(Deserialize)]
struct SidecarSummaryOut {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    flag: Flag,
    #[serde(default)]
    analysis: Option<serde::de::IgnoredAny>,
}

/// Read only a sidecar's flag and whether it has a current analysis, skipping
/// the expensive settings/analysis/roll decode for the Projects screen.
pub fn load_summary(image: &Path) -> Option<SidecarSummary> {
    let p = sidecar_path(image);
    if let Some(sc) = queue::cached(&p) {
        return Some(SidecarSummary {
            flag: sc.flag,
            converted: sc.analysis.is_some(),
        });
    }
    let s = read_sidecar_text(image)?;
    match serde_json::from_str::<SidecarSummaryOut>(&s) {
        Ok(out) => Some(SidecarSummary {
            flag: out.flag,
            converted: out.version >= VERSION && out.analysis.is_some(),
        }),
        Err(_) => parse(&s).map(|sc| SidecarSummary {
            flag: sc.flag,
            converted: sc.is_converted(),
        }),
    }
}

/// Parse a sidecar, keeping whatever part of an older one still applies.
fn parse(s: &str) -> Option<Sidecar> {
    // Current files decode straight into the typed struct: no DOM tree, no
    // per-field clones. Legacy files (retired point-slider fields, or a DOM
    // parse failure) fall through to the migration path below.
    if !s.contains("\"white_clip\"")
        && !s.contains("\"black_clip\"")
        && let Ok(mut sc) = serde_json::from_str::<Sidecar>(s)
    {
        if sc.version < VERSION {
            sc.analysis = None;
            sc.roll = None;
        }
        return Some(sc);
    }
    let mut v: serde_json::Value = serde_json::from_str(s).ok()?;
    if let Some(settings) = v.get_mut("settings") {
        fold_point_sliders(settings);
    }
    let version = v.get("version").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
    let current = version >= VERSION;
    let mut take = |k: &str| {
        v.as_object_mut()
            .and_then(|o| o.remove(k))
            .unwrap_or(serde_json::Value::Null)
    };
    Some(Sidecar {
        version,
        settings: serde_json::from_value(take("settings")).unwrap_or_default(),
        analysis: current
            .then(|| serde_json::from_value(take("analysis")).ok())
            .flatten(),
        roll: current
            .then(|| serde_json::from_value(take("roll")).ok())
            .flatten(),
        metadata: serde_json::from_value(take("metadata")).unwrap_or_default(),
        flag: serde_json::from_value(take("flag")).unwrap_or_default(),
    })
}

/// Borrowed view that injects the current [`VERSION`] without cloning the
/// sidecar before serializing.
#[derive(Serialize)]
struct SidecarOut<'a> {
    version: u32,
    settings: &'a Settings,
    analysis: &'a Option<Analysis>,
    roll: &'a Option<RollData>,
    metadata: &'a FilmMetadata,
    flag: Flag,
}

fn to_json(sc: &Sidecar) -> Result<String> {
    let out = SidecarOut {
        version: VERSION,
        settings: &sc.settings,
        analysis: &sc.analysis,
        roll: &sc.roll,
        metadata: &sc.metadata,
        flag: sc.flag,
    };
    Ok(serde_json::to_string(&out)?)
}

pub fn save(image: &Path, sc: &Sidecar) -> Result<()> {
    let path = sidecar_path(image);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, to_json(sc)?)?;
    Ok(())
}

fn queued_snapshot(sc: &Sidecar) -> Arc<Sidecar> {
    let mut snapshot = sc.clone();
    snapshot.version = VERSION;
    Arc::new(snapshot)
}

/// Queue a sidecar write from the background writer: the caller's thread only
/// clones the sidecar, and JSON serialization and the disk write happen off
/// the UI thread. Reads see the latest queued sidecar; a newer write for the
/// same file replaces a queued one. Failures come back from `take_save_errors`.
pub fn save_queued(image: &Path, sc: &Sidecar) -> Result<()> {
    queue::save(sidecar_path(image), queued_snapshot(sc));
    Ok(())
}

/// Queue a batch of sidecar writes with one queue lock and one writer wake-up.
pub fn save_queued_many(items: &[(&Path, &Sidecar)]) -> Result<()> {
    let snapshots = items
        .iter()
        .map(|(image, sc)| (sidecar_path(image), queued_snapshot(sc)))
        .collect();
    queue::save_many(snapshots);
    Ok(())
}

/// Write every queued sidecar on the calling thread. Unlike waiting on the
/// lower-QoS background writer, this never triggers a priority inversion.
pub fn flush() {
    queue::flush();
}

/// Messages about sidecars the writer could not save, oldest first.
pub fn take_save_errors() -> Vec<String> {
    queue::take_errors()
}

static WRITE_ATOMIC_COUNTER: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Write beside and rename, so a reader never sees a half-written sidecar.
/// The temp name carries the PID and an atomic counter so concurrent
/// writes (or writers in different processes) never clobber one another's
/// `.tmp` file.
pub(super) fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let tmp = write_temp(path, content)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = remove_temp(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Write `content` to a unique temp file beside `path` for an atomic rename.
pub(super) fn write_temp(path: &Path, content: &str) -> Result<PathBuf> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let seq = WRITE_ATOMIC_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{name}.tmp-{}-{seq}", std::process::id()));
    std::fs::write(&tmp, content)?;
    Ok(tmp)
}

pub(super) fn remove_temp(tmp: &Path) -> std::io::Result<()> {
    std::fs::remove_file(tmp)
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
