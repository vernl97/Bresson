use serde::{Deserialize, Serialize};

use crate::engine::settings::Settings;

/// Sidebar sections that can be reset on their own.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditSection {
    /// White balance and tone together.
    Basic,
    Tone,
    WhiteBalance,
    /// Hyper Tone, glow, fade and clipping.
    PrintCharacter,
    /// Colour toning, saturation and LUT.
    Colour,
}

macro_rules! differs {
    ($s:expr, $r:expr; $($f:ident),*) => { false $(|| $s.$f != $r.$f)* };
}
macro_rules! take {
    ($s:expr, $r:expr; $($f:ident),*) => {{ $( $s.$f = $r.$f.clone(); )* }};
}

impl EditSection {
    pub fn title(self) -> &'static str {
        match self {
            EditSection::Basic => "Basic",
            EditSection::Tone => "Tone",
            EditSection::WhiteBalance => "White balance",
            EditSection::PrintCharacter => "Finishing",
            EditSection::Colour => "Colour",
        }
    }

    /// Whether `s` differs from the reference `r` in this section.
    pub fn modified(self, s: &Settings, r: &Settings) -> bool {
        match self {
            EditSection::Basic => {
                EditSection::Tone.modified(s, r) || EditSection::WhiteBalance.modified(s, r)
            }
            EditSection::Tone => differs!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            EditSection::WhiteBalance => s.wb_mode != r.wb_mode,
            EditSection::PrintCharacter => differs!(s, r; glow, fade, chroma_denoise),
            EditSection::Colour => {
                differs!(s, r; master_cyan, master_tint, master_temp, master_sat,
                mid_cyan, mid_tint, mid_temp, mid_sat, high_cyan, high_tint,
                high_temp, high_sat, high_range, shadow_cyan, shadow_tint, shadow_temp,
                shadow_sat, shadow_range, lut, lut_strength, post_saturation)
            }
        }
    }

    /// Reset this section of `s` to the reference `r`.
    pub fn reset(self, s: &mut Settings, r: &Settings) {
        match self {
            EditSection::Basic => {
                EditSection::Tone.reset(s, r);
                EditSection::WhiteBalance.reset(s, r);
            }
            EditSection::Tone => take!(s, r; tone_profile, print_exposure, brightness, contrast,
                highlights, shadows, whites, blacks),
            EditSection::WhiteBalance => take!(s, r; wb_mode, wb_temp, wb_tint),
            EditSection::PrintCharacter => take!(s, r; glow, fade, chroma_denoise),
            EditSection::Colour => take!(s, r; master_cyan, master_tint, master_temp,
                master_sat, mid_cyan, mid_tint, mid_temp, mid_sat, high_cyan,
                high_tint, high_temp, high_sat, high_range, shadow_cyan, shadow_tint,
                shadow_temp, shadow_sat, shadow_range, lut, lut_strength, post_saturation),
        }
    }
}

/// Rotate crop insets [l, t, r, b] with the image.
pub fn rotate_insets(c: [f32; 4], clockwise: bool) -> [f32; 4] {
    if clockwise {
        [c[3], c[0], c[1], c[2]]
    } else {
        [c[1], c[2], c[3], c[0]]
    }
}
