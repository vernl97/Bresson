//! Positive-copy export settings and named export presets.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{ExportFormat, OutputSpace, Placement, Sharpening};

/// Positive copy settings (Advanced tab).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub format: ExportFormat,
    pub sixteen_bit: bool,
    pub zip_compression: bool,
    pub jpeg_quality: u8,
    pub space: OutputSpace,
    pub placement: Placement,
    pub subfolder: String,
    pub suffix: String,
    /// File name, see `export::file_name` for the tokens.
    pub name_template: String,
    /// 0 = full resolution.
    pub long_edge: u32,
    pub output_dir: Option<PathBuf>,
    /// Export sharpening; Leave As Set keeps the frame's own setting.
    pub sharpening: Sharpening,
    /// JPEG with an HDR gain map (`engine::gainmap`).
    pub hdr: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            format: ExportFormat::Jpeg,
            sixteen_bit: true,
            zip_compression: true,
            jpeg_quality: 95,
            space: OutputSpace::Srgb,
            placement: Placement::Subfolder,
            subfolder: "Positives".into(),
            suffix: "-positive".into(),
            name_template: "{name}{suffix}".into(),
            long_edge: 0,
            output_dir: None,
            sharpening: Sharpening::LeaveAsSet,
            hdr: false,
        }
    }
}

/// A named set of export settings. The destination is not part of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportPreset {
    pub name: String,
    pub export: ExportSettings,
}

impl ExportPreset {
    /// Presets that ship with the app: lab-style JPEG sizes and an archive TIFF.
    pub fn builtin() -> Vec<ExportPreset> {
        let jpeg = |name: &str, long_edge| ExportPreset {
            name: name.into(),
            export: ExportSettings {
                format: ExportFormat::Jpeg,
                jpeg_quality: 95,
                space: OutputSpace::Srgb,
                long_edge,
                ..Default::default()
            },
        };
        vec![
            jpeg("Lab JPEG M (3000 px)", 3000),
            jpeg("Lab JPEG L (6000 px)", 6000),
            ExportPreset {
                name: "Archive TIFF (16-bit ProPhoto)".into(),
                export: ExportSettings {
                    format: ExportFormat::Tiff,
                    sixteen_bit: true,
                    zip_compression: true,
                    space: OutputSpace::ProPhoto,
                    ..Default::default()
                },
            },
        ]
    }

    fn without_destination(ex: &ExportSettings) -> ExportSettings {
        let d = ExportSettings::default();
        ExportSettings {
            placement: d.placement,
            subfolder: d.subfolder,
            output_dir: None,
            sharpening: d.sharpening,
            ..ex.clone()
        }
    }

    pub fn new(name: &str, ex: &ExportSettings) -> Self {
        Self {
            name: name.trim().into(),
            export: Self::without_destination(ex),
        }
    }

    pub fn matches(&self, ex: &ExportSettings) -> bool {
        Self::without_destination(ex) == self.export
    }

    /// Apply to `ex`, keeping its destination.
    pub fn apply_to(&self, ex: &mut ExportSettings) {
        *ex = ExportSettings {
            placement: ex.placement,
            subfolder: ex.subfolder.clone(),
            output_dir: ex.output_dir.clone(),
            sharpening: ex.sharpening,
            ..self.export.clone()
        };
    }
}
