//! Cache of prepared [`Renderer`]s for the preview: curve tables, look and
//! output setup depend on a subset of `Settings`, so geometry / heal / burn /
//! denoise edits reuse the same baked tables instead of rebuilding them.

use crate::engine::curve::Levels;
use crate::engine::pipeline::Renderer;
use crate::engine::settings::{
    ColorModel, ImageType, Lut, OutputSpace, Settings, Sharpening, ToneProfile,
};

/// Everything [`Renderer::new`] + `with_megapixels` depend on, copied out so
/// the key is cheap to build and compare on every preview tick.
#[derive(PartialEq)]
struct Key {
    levels: Option<Levels>,
    mp: u32,
    image_type: ImageType,
    tone_profile: ToneProfile,
    color_model: ColorModel,
    brightness: f32,
    contrast: f32,
    highlights: f32,
    shadows: f32,
    whites: f32,
    blacks: f32,
    glow: f32,
    fade: f32,
    print_exposure: f32,
    wb_temp: f32,
    wb_tint: f32,
    filtration: [f32; 3],
    master_cyan: f32,
    master_tint: f32,
    master_temp: f32,
    master_sat: f32,
    mid_cyan: f32,
    mid_tint: f32,
    mid_temp: f32,
    mid_sat: f32,
    high_cyan: f32,
    high_tint: f32,
    high_temp: f32,
    high_sat: f32,
    high_range: f32,
    shadow_cyan: f32,
    shadow_tint: f32,
    shadow_temp: f32,
    shadow_sat: f32,
    shadow_range: f32,
    lut: Lut,
    lut_strength: f32,
    post_saturation: u8,
    sharpening: Sharpening,
}

impl Key {
    fn new(s: &Settings, levels: Option<&Levels>, mp: f32) -> Self {
        Self {
            levels: levels.copied(),
            mp: mp.to_bits(),
            image_type: s.image_type,
            tone_profile: s.tone_profile,
            color_model: s.color_model,
            brightness: s.brightness,
            contrast: s.contrast,
            highlights: s.highlights,
            shadows: s.shadows,
            whites: s.whites,
            blacks: s.blacks,
            glow: s.glow,
            fade: s.fade,
            print_exposure: s.print_exposure,
            wb_temp: s.wb_temp,
            wb_tint: s.wb_tint,
            filtration: s.filtration,
            master_cyan: s.master_cyan,
            master_tint: s.master_tint,
            master_temp: s.master_temp,
            master_sat: s.master_sat,
            mid_cyan: s.mid_cyan,
            mid_tint: s.mid_tint,
            mid_temp: s.mid_temp,
            mid_sat: s.mid_sat,
            high_cyan: s.high_cyan,
            high_tint: s.high_tint,
            high_temp: s.high_temp,
            high_sat: s.high_sat,
            high_range: s.high_range,
            shadow_cyan: s.shadow_cyan,
            shadow_tint: s.shadow_tint,
            shadow_temp: s.shadow_temp,
            shadow_sat: s.shadow_sat,
            shadow_range: s.shadow_range,
            lut: s.lut,
            lut_strength: s.lut_strength,
            post_saturation: s.post_saturation,
            sharpening: s.sharpening,
        }
    }
}

#[derive(Default)]
pub(super) struct RenderCache {
    main: Option<(Key, Renderer)>,
    before: Option<(Key, Renderer)>,
}

impl RenderCache {
    /// A renderer for `s` (base, without dodge & burn suppression), reused
    /// when its curve/look inputs are unchanged.
    pub(super) fn get(
        &mut self,
        before: bool,
        s: &Settings,
        levels: Option<&Levels>,
        mp: f32,
    ) -> Renderer {
        let key = Key::new(s, levels, mp);
        let slot = if before {
            &mut self.before
        } else {
            &mut self.main
        };
        if let Some((cached_key, cached)) = slot
            && *cached_key == key
        {
            return cached.clone();
        }
        let renderer = Renderer::new(s, levels, OutputSpace::Srgb).with_megapixels(mp);
        *slot = Some((key, renderer.clone()));
        renderer
    }
}
