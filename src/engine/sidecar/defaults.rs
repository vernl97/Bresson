//! Saved defaults and roll info: the last folder and export presets, the
//! scanner defaults, and each roll's `NLP/roll.json`.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::super::settings::{
    ExportPreset, ExportSettings, FilmMetadata, Settings, fold_point_sliders,
};
use super::{config_dir, write_atomic};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub settings: Settings,
    pub export: ExportSettings,
    /// The user's own export presets (`ExportPreset::builtin` ship with the app).
    pub export_presets: Vec<ExportPreset>,
    pub last_folder: Option<PathBuf>,
    /// Scan folders opened before, most recent first (the Projects list).
    pub projects: Vec<PathBuf>,
    /// Convert frames only when asked, instead of as they load.
    pub manual_convert: bool,
    /// The Scan panel's last choices.
    pub scan: ScanDefaults,
}

/// Scan settings the Scan panel remembers between sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScanDefaults {
    pub dpi: i64,
    pub infrared: bool,
    pub multi_exposure: bool,
    pub passes: i64,
    /// Scanners (by panel key) whose 16-bit data has a tone curve applied.
    pub gamma_encoded: std::collections::BTreeSet<String>,
    /// The source picked per flatbed scanner (by panel key).
    pub source: std::collections::BTreeMap<String, String>,
}

impl Default for ScanDefaults {
    fn default() -> Self {
        Self {
            dpi: 3600,
            infrared: true,
            multi_exposure: false,
            passes: 1,
            gamma_encoded: Default::default(),
            source: Default::default(),
        }
    }
}

/// Move `dir` to the front of the Projects list.
pub fn remember_project(d: &mut Defaults, dir: &Path) {
    d.projects.retain(|p| p != dir);
    d.projects.insert(0, dir.to_path_buf());
}

/// Take `dir` off the Projects list. Startup would re-add it from
/// `last_folder`, so that goes too.
pub fn forget_project(d: &mut Defaults, dir: &Path) {
    d.projects.retain(|p| p != dir);
    if d.last_folder.as_deref() == Some(dir) {
        d.last_folder = None;
    }
}

/// A roll's folder moved: `new` takes the place of `old` in the Projects list.
pub fn relocate_project(d: &mut Defaults, old: &Path, new: &Path) {
    if old == new {
        return;
    }
    if d.projects.iter().any(|p| p == new) {
        d.projects.retain(|p| p != old);
    } else if let Some(p) = d.projects.iter_mut().find(|p| p.as_path() == old) {
        *p = new.to_path_buf();
    }
    if d.last_folder.as_deref() == Some(old) {
        d.last_folder = Some(new.to_path_buf());
    }
}

/// Details for a whole roll, kept in `<folder>/NLP/roll.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RollInfo {
    pub name: String,
    /// Shoot date, free text.
    pub date: String,
    pub metadata: FilmMetadata,
    pub notes: String,
    /// Unix seconds when the roll was first set up.
    pub created: u64,
    /// Custom export folder for this roll.
    pub export_dir: Option<PathBuf>,
}

pub fn roll_info_path(dir: &Path) -> PathBuf {
    dir.join("NLP").join("roll.json")
}

pub fn load_roll_info(dir: &Path) -> Option<RollInfo> {
    let s = std::fs::read_to_string(roll_info_path(dir)).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn save_roll_info(dir: &Path, info: &RollInfo) -> Result<()> {
    let path = roll_info_path(dir);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(info)?)?;
    Ok(())
}

pub fn load_defaults() -> Defaults {
    config_dir()
        .map(|d| load_defaults_from(&d))
        .unwrap_or_default()
}

/// Load persisted defaults from an explicit config directory (e.g. a
/// sandboxed app container or a test harness directory).
pub fn load_defaults_from(dir: &Path) -> Defaults {
    std::fs::read_to_string(dir.join("defaults.json"))
        .ok()
        .and_then(|s| parse_defaults(&s))
        .unwrap_or_default()
}

pub(super) fn parse_defaults(s: &str) -> Option<Defaults> {
    let mut v: serde_json::Value = serde_json::from_str(s).ok()?;
    if let Some(settings) = v.get_mut("settings") {
        fold_point_sliders(settings);
    }
    serde_json::from_value(v).ok()
}

pub fn save_defaults(d: &Defaults) -> Result<()> {
    if let Some(dir) = config_dir() {
        save_defaults_to(&dir, d)?;
    }
    Ok(())
}

/// Save defaults into an explicit config directory.
pub fn save_defaults_to(dir: &Path, d: &Defaults) -> Result<()> {
    write_atomic(
        &dir.join("defaults.json"),
        &serde_json::to_string_pretty(d)?,
    )
}
