//! Conversion / editing settings. Field names and defaults mirror
//! `NegativePresets.defaultSettings` from the Lightroom plugin.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub mod export;
pub mod strokes;

mod enums;
mod film;
mod legacy;
#[cfg(test)]
mod tests;

pub use enums::*;
pub use export::{ExportPreset, ExportSettings};
pub use film::FilmMetadata;
pub use legacy::fold_point_sliders;
pub use strokes::{BurnStroke, HealMode, HealSpot};

pub const ENGINE_VERSION: u32 = 6;

/// Every parameter that influences how a frame is rendered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // ---- Convert tab -------------------------------------------------------
    pub source: Source,
    pub image_type: ImageType,
    pub color_model: ColorModel,
    /// Dye crosstalk matrix: a bundled film's id (`presets::crosstalk_profile`),
    /// or empty for the generic C-41 crosstalk.
    pub crosstalk: String,
    /// How much of the crosstalk correction applies, in percent (100 = all).
    pub crosstalk_strength: f32,
    pub film_base: FilmBase,
    /// Linear camera-space multipliers when `film_base == Sampled`.
    pub film_base_sample: [f32; 3],
    /// Detect the frame (crop and straighten) when converting an uncropped frame.
    pub auto_crop: bool,
    /// A frame of the bare light source (or clear film leader) shot like the
    /// negatives; divides out uneven illumination and lens falloff.
    pub flat_field: Option<PathBuf>,

    // ---- Geometry (Lightroom would provide these) ---------------------------
    /// Quarter turns clockwise.
    pub rotation: u8,
    pub flip_h: bool,
    /// Fine rotation (straighten) in degrees, clockwise.
    pub straighten: f32,
    /// Crop insets in percent of the (rotated) frame: left, top, right, bottom.
    pub crop: [f32; 4],
    /// Shape the crop (and auto-crop) keeps.
    pub crop_aspect: CropAspect,

    // ---- Tone ----------------------------------------------------------------
    pub tone_profile: ToneProfile,
    /// Darkroom print exposure in stops (EV): + = shorter print time, lighter.
    pub print_exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    /// "Lights"
    pub highlights: f32,
    /// "Darks"
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    /// "Lab Glow"
    pub glow: f32,
    /// "Lab Fade"
    pub fade: f32,
    /// Chroma noise reduction (0..100): smooths the colour of grain and
    /// sensor noise on the prepared negative, leaving luma alone. Spatial,
    /// like the healed spots, so it stays out of [`AnalysisKey`].
    pub chroma_denoise: f32,

    // ---- Color ---------------------------------------------------------------
    pub wb_mode: WbMode,
    /// Yellow printing filtration from white balance, in CC (+ warmer).
    pub wb_temp: f32,
    /// Magenta printing filtration from white balance, in CC (+ magenta).
    pub wb_tint: f32,
    /// Lab correction as printing filtration in CC:
    /// + takes away red / green / blue.
    pub filtration: [f32; 3],
    /// Master colour balance (whole image): printing filtration in CC, plus
    /// its saturation scaling; same conventions as the tonal ranges below.
    pub master_cyan: f32,
    pub master_tint: f32,
    pub master_temp: f32,
    pub master_sat: f32,
    /// Mids: red <-> cyan (`cyan`), green <-> magenta (`tint`), blue <-> yellow (`temp`).
    pub mid_cyan: f32,
    pub mid_tint: f32,
    pub mid_temp: f32,
    /// Saturation of each range's color tint, in percent: -100 removes the
    /// tint (keeping its brightness), 0 leaves it unchanged, +100 doubles it.
    pub mid_sat: f32,
    pub high_cyan: f32,
    pub high_tint: f32,
    pub high_temp: f32,
    pub high_sat: f32,
    pub high_range: f32,
    pub shadow_cyan: f32,
    pub shadow_tint: f32,
    pub shadow_temp: f32,
    pub shadow_sat: f32,
    pub shadow_range: f32,
    pub lut: Lut,
    /// 0..=200 %
    pub lut_strength: f32,
    /// 1..=10, 5 = neutral (`postSaturation`).
    pub post_saturation: u8,
    pub sharpening: Sharpening,

    // ---- Roll ----------------------------------------------------------------
    /// Use the roll's aggregated analysis instead of the frame's own.
    pub use_roll: bool,
    pub roll_mode: RollMode,

    // ---- Retouching ------------------------------------------------------------
    /// Healed spots, in the order they apply. Specks are too small to matter to the
    /// analysis, so this stays out of [`AnalysisKey`] and a spot needs no Convert.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub heal: Vec<HealSpot>,
    /// Dodge & burn strokes, in the order they apply: local print time, after
    /// the analysis, so it stays out of [`AnalysisKey`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub burn: Vec<BurnStroke>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: Source::DigitalCamera,
            image_type: ImageType::Negative,
            color_model: ColorModel::Basic,
            crosstalk: String::new(),
            crosstalk_strength: 100.0,
            film_base: FilmBase::Auto,
            film_base_sample: [1.0, 1.0, 1.0],
            auto_crop: false,
            flat_field: None,
            rotation: 0,
            flip_h: false,
            straighten: 0.0,
            crop: [0.0; 4],
            crop_aspect: CropAspect::Original,
            tone_profile: ToneProfile::Standard,
            print_exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            glow: 0.0,
            fade: 0.0,
            chroma_denoise: 25.0,
            wb_mode: WbMode::AutoNeutral,
            wb_temp: 0.0,
            wb_tint: 0.0,
            filtration: [0.0; 3],
            master_cyan: 0.0,
            master_tint: 0.0,
            master_temp: 0.0,
            master_sat: 0.0,
            mid_cyan: 0.0,
            mid_tint: 0.0,
            mid_temp: 0.0,
            mid_sat: 0.0,
            high_cyan: 0.0,
            high_tint: 0.0,
            high_temp: 0.0,
            high_sat: 0.0,
            high_range: 5.0,
            shadow_cyan: 0.0,
            shadow_tint: 0.0,
            shadow_temp: 0.0,
            shadow_sat: 0.0,
            shadow_range: 5.0,
            lut: Lut::Frontier,
            lut_strength: 100.0,
            post_saturation: 5,
            sharpening: Sharpening::LeaveAsSet,
            use_roll: false,
            roll_mode: RollMode::Lab,
            heal: Vec::new(),
            burn: Vec::new(),
        }
    }
}

impl Settings {
    /// Defaults for the B+W colour model.
    pub fn apply_mono_defaults(&mut self) {
        self.tone_profile = ToneProfile::LinearGamma;
        self.wb_mode = WbMode::None;
        (self.wb_temp, self.wb_tint) = (0.0, 0.0);
    }

    /// Defaults for slides and already positive scans.
    pub fn apply_positive_defaults(&mut self) {
        self.tone_profile = ToneProfile::Linear;
        self.lut = Lut::None;
        self.wb_mode = WbMode::None;
        (self.wb_temp, self.wb_tint) = (0.0, 0.0);
    }

    /// Settings defaults when the B+W colour model is chosen (`defaultMonoSettings`).
    pub fn is_monochrome(&self) -> bool {
        self.color_model == ColorModel::BlackAndWhite
    }

    /// Fields that change the analysed negative; changing them requires re-analysis.
    pub fn analysis_key(&self) -> AnalysisKey {
        AnalysisKey {
            engine: ENGINE_VERSION,
            source: self.source,
            image_type: self.image_type,
            color_model: self.color_model,
            crosstalk: self.crosstalk.clone(),
            crosstalk_strength: (self.crosstalk_strength * 10.0).round() as i32,
            film_base: self.film_base,
            film_base_sample: self.film_base_sample.map(|v| (v * 10000.0).round() as i32),
            flat_field: self.flat_field.clone(),
        }
    }

    /// Restore the per-frame fields (capture, analysis inputs and geometry)
    /// from `k`, so applying defaults or resetting keeps the conversion.
    pub fn keep_frame_fields(&mut self, k: &Settings) {
        (
            self.source,
            self.image_type,
            self.color_model,
            self.film_base,
            self.film_base_sample,
            self.auto_crop,
            self.use_roll,
        ) = (
            k.source,
            k.image_type,
            k.color_model,
            k.film_base,
            k.film_base_sample,
            k.auto_crop,
            k.use_roll,
        );
        (self.rotation, self.flip_h, self.straighten, self.crop) =
            (k.rotation, k.flip_h, k.straighten, k.crop);
        self.crop_aspect = k.crop_aspect;
        self.heal = k.heal.clone();
        self.burn = k.burn.clone();
        self.flat_field = k.flat_field.clone();
        (self.crosstalk, self.crosstalk_strength) = (k.crosstalk.clone(), k.crosstalk_strength);
    }

    /// Copy only the adjustment parameters (used by paste/sync). Like the
    /// plugin's sync list, the conversion inputs (source, image type, colour
    /// model, crosstalk) stay with the frame, as do its film
    /// base, roll choice and geometry.
    pub fn copy_edit_from(&mut self, o: &Settings) {
        let keep = self.clone();
        *self = o.clone();
        self.keep_frame_fields(&keep);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnalysisKey {
    /// Analyses from another engine version need a new Convert.
    #[serde(default)]
    pub engine: u32,
    /// The source selects the colour model's calibration, which the analysis sees.
    #[serde(default)]
    pub source: Source,
    pub image_type: ImageType,
    pub color_model: ColorModel,
    /// Crosstalk matrix and strength (tenths of a percent); sidecars from
    /// before them used the generic matrix at full strength.
    #[serde(default)]
    pub crosstalk: String,
    #[serde(default = "full_strength")]
    pub crosstalk_strength: i32,
    pub film_base: FilmBase,
    pub film_base_sample: [i32; 3],
    #[serde(default)]
    pub flat_field: Option<PathBuf>,
}

fn full_strength() -> i32 {
    1000
}
