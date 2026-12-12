//! The choice enums of the settings (source, levels, export and so on),
//! with their labels and defaults.

use serde::{Deserialize, Serialize};

macro_rules! choice_enum {
    ($(#[$m:meta])* $name:ident { $($var:ident => $label:expr),+ $(,)? } default $def:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
        pub enum $name { $($var),+ }
        /// Unknown values (choices that no longer exist) load as the default.
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = String::deserialize(d)?;
                Ok(match v.as_str() {
                    $(stringify!($var) => $name::$var,)+
                    _ => $name::default(),
                })
            }
        }
        impl $name {
            #[allow(dead_code)]
            pub const ALL: &'static [$name] = &[$($name::$var),+];
            #[allow(dead_code)]
            pub fn label(self) -> &'static str { match self { $($name::$var => $label),+ } }
        }
        impl Default for $name { fn default() -> Self { $name::$def } }
    };
}

choice_enum!(
    /// Scan source (Convert tab). Only affects defaults / instructions.
    Source {
        DigitalCamera => "Digital Camera",
        VueScanRaw => "VueScan / SilverFast DNG",
        TifScan => "TIF Scan (gamma 1.8 / 2.2)",
        LinearScan => "Linear Scan (gamma 1.0)",
    } default DigitalCamera
);

impl Source {
    /// Default film base handling for frames from this scan source.
    pub fn default_film_base(self) -> FilmBase {
        match self {
            Source::TifScan | Source::LinearScan => FilmBase::Off,
            Source::DigitalCamera | Source::VueScanRaw => FilmBase::Auto,
        }
    }
}

choice_enum!(
    /// What the frame is.
    ImageType {
        Negative => "Negative (C-41 / B&W)",
        Positive => "Positive (Slide)",
        EditOnly => "Edit Only (already positive)",
    } default Negative
);

choice_enum!(
    ColorModel {
        Basic => "Basic",
        Frontier => "Frontier",
        Noritsu => "Noritsu",
        BlackAndWhite => "B+W",
        None => "None",
    } default Basic
);

choice_enum!(
    /// How the orange mask / film base is neutralised before analysis.
    /// Mirrors sampling the border with Lightroom's WB eyedropper.
    FilmBase {
        Auto => "Auto (brightest area)",
        Sampled => "Sampled border",
        AsShot => "As shot",
        Off => "Off",
    } default Auto
);

choice_enum!(
    /// Tone curve the negative is printed with (the plugin's profiles).
    ToneProfile {
        Logarithmic => "Cinematic - Log",
        LogarithmicRich => "Cinematic - Rich",
        LogarithmicFlat => "Cinematic - Flat",
        Standard => "Print - Standard",
        AllSoft => "Print - Soft",
        AllHard => "Print - Hard",
        HighlightHard => "Print - Highlight Hard",
        HighlightSoft => "Print - Highlight Soft",
        ShadowHard => "Print - Shadow Hard",
        ShadowSoft => "Print - Shadow Soft",
        Linear => "Linear",
        LinearGamma => "Linear + Gamma",
        LinearDeep => "Linear + Deep",
        LinearFlat => "Linear + Flat",
    } default Standard
);

choice_enum!(
    /// The plugin's `film` setting (WB dropdown).
    WbMode {
        AutoNeutral => "Auto-Neutral",
        AutoWarm => "Auto-Warm",
        AutoCool => "Auto-Cool",
        AutoMix => "Auto-Mix",
        AutoAvg => "Auto-AVG",
        Standard => "Standard",
        Kodak => "Kodak",
        Fuji => "Fuji",
        CineT => "Cine-T",
        CineD => "Cine-D",
        None => "None",
        Custom => "Custom",
    } default AutoNeutral
);

choice_enum!(
    Lut {
        None => "None",
        Natural => "Natural",
        Frontier => "Frontier",
        Crystal => "Crystal",
        Pakon => "Pakon",
    } default Frontier
);

choice_enum!(
    Sharpening {
        LeaveAsSet => "Leave As Set",
        Off => "Off",
        Lab => "Lab",
        Scanner => "Scanner",
    } default LeaveAsSet
);

choice_enum!(
    /// How a roll's frames are printed. Both use the film's channel slopes
    /// from the roll; Lab sets each frame's colour and density from the
    /// frame, Darkroom prints the whole roll at one balance and exposure.
    RollMode {
        Lab => "Lab (per frame)",
        Darkroom => "Darkroom (one setting)",
    } default Lab
);

choice_enum!(
    /// Shape of the crop rectangle. Fixed ratios follow the frame's
    /// orientation (a 2:3 crop of a portrait frame is portrait).
    CropAspect {
        Original => "Original",
        Free => "Free",
        Square => "1:1",
        OneTwo => "1:2",
        TwoThree => "2:3",
        ThreeFour => "3:4",
        FourFive => "4:5",
        FiveSeven => "5:7",
        LetterSheet => "8.5:11",
        NineSixteen => "9:16",
    } default Original
);

impl CropAspect {
    /// Short side : long side, for the fixed ratios.
    pub fn short_long(self) -> Option<f32> {
        Some(match self {
            Self::Original | Self::Free => return None,
            Self::Square => 1.0,
            Self::OneTwo => 1.0 / 2.0,
            Self::TwoThree => 2.0 / 3.0,
            Self::ThreeFour => 3.0 / 4.0,
            Self::FourFive => 4.0 / 5.0,
            Self::FiveSeven => 5.0 / 7.0,
            Self::LetterSheet => 8.5 / 11.0,
            Self::NineSixteen => 9.0 / 16.0,
        })
    }

    /// Width : height of the crop for a frame of aspect `frame` (w / h), or
    /// `None` when the shape is free.
    pub fn ratio(self, frame: f32) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Original => Some(frame),
            _ => self
                .short_long()
                .map(|r| if frame >= 1.0 { 1.0 / r } else { r }),
        }
    }
}

choice_enum!(
    ExportFormat {
        Tiff => "TIF",
        Jpeg => "JPG",
    } default Tiff
);

choice_enum!(
    OutputSpace {
        Srgb => "sRGB",
        AdobeRgb => "AdobeRGB",
        ProPhoto => "ProPhotoRGB",
    } default Srgb
);

choice_enum!(
    Placement {
        Subfolder => "Subfolder",
        SameFolder => "Same folder (stack)",
    } default Subfolder
);
