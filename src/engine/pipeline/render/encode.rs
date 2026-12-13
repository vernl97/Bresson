use crate::engine::color;
use crate::engine::settings::OutputSpace;

/// The output encoder of a render: a branchless L1-resident table for the
/// transfer curves that are linear on their first interval, the exact
/// two-branch one for Adobe RGB's pure power.
#[derive(Clone, Copy)]
pub(super) enum OutEncoder {
    /// sRGB / ProPhoto: linear at 0, so the lookup has no special case.
    Fast(&'static color::LinearZeroLut),
    /// Adobe RGB: vertical at 0, so its first interval is computed exactly.
    Exact(&'static color::EncodeLut),
}

impl OutEncoder {
    pub(super) fn new(space: OutputSpace) -> Self {
        match space {
            OutputSpace::Srgb => Self::Fast(color::srgb_encode_fast_lut()),
            OutputSpace::AdobeRgb => Self::Exact(color::adobe_encode_lut()),
            OutputSpace::ProPhoto => Self::Fast(color::prophoto_encode_fast_lut()),
        }
    }
}

/// An encoder table, as a type: [`super::Renderer::render`] resolves the encoder
/// once per frame, so the pixel loop has one direct table lookup where it
/// used to dispatch on [`super::encode::OutEncoder`] per pixel.
pub(super) trait Encode {
    fn encode(&self, v: f32) -> f32;
}

impl Encode for color::LinearZeroLut {
    #[inline(always)]
    fn encode(&self, v: f32) -> f32 {
        color::LinearZeroLut::get(self, v)
    }
}

impl Encode for color::EncodeLut {
    #[inline(always)]
    fn encode(&self, v: f32) -> f32 {
        color::EncodeLut::get(self, v)
    }
}

/// The output stage of [`super::Renderer::output`] with its decoder, matrix and
/// encoder already resolved: the body of the frame loops below.
#[inline(always)]
pub(super) fn encode_output<E: Encode>(
    dec: &color::LinearZeroLut,
    m: &[[f32; 3]; 3],
    luma: [f32; 3],
    enc: &E,
    mel_enc: [f32; 3],
) -> [f32; 3] {
    let lin = [
        dec.get(mel_enc[0]),
        dec.get(mel_enc[1]),
        dec.get(mel_enc[2]),
    ];
    let o = color::compress_gamut(color::mul3(m, lin), luma);
    [enc.encode(o[0]), enc.encode(o[1]), enc.encode(o[2])]
}
