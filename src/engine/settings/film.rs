//! Analogue capture metadata written into positive copies.

use serde::{Deserialize, Serialize};

/// Analogue capture metadata written into positive copies (ExifV3.lua).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmMetadata {
    pub camera_make: String,
    pub camera_model: String,
    pub lens: String,
    pub film_stock: String,
    pub film_iso: String,
    pub shot_at_iso: String,
    pub shutter_speed: String,
    pub aperture: String,
    pub developer: String,
    pub development_notes: String,
}
