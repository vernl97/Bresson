//! Writing the exported picture: TIFF tags per format and a JPEG encode.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use anyhow::{Context, Result};
use image::ImageEncoder;
use rayon::prelude::*;
use tiff::encoder::{Compression, DeflateLevel, TiffEncoder, colortype};
use tiff::tags::Tag;

use super::*;

#[allow(clippy::too_many_arguments)]
pub fn write_tiff(
    path: &Path,
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    sixteen: bool,
    zip: bool,
    icc: &[u8],
    meta: &FilmMetadata,
    info: &decode::SourceInfo,
) -> Result<()> {
    let f =
        BufWriter::new(File::create(path).with_context(|| format!("create {}", path.display()))?);
    let mut enc = TiffEncoder::new(f)?;
    if zip {
        enc = enc.with_compression(Compression::Deflate(DeflateLevel::Balanced));
    }
    let make = if meta.camera_make.is_empty() {
        info.make.clone()
    } else {
        meta.camera_make.clone()
    };
    let model = if meta.camera_model.is_empty() {
        info.model.clone()
    } else {
        meta.camera_model.clone()
    };
    let desc = description(meta);
    macro_rules! write_img {
        ($ct:ty, $data:expr) => {{
            let mut img = enc.new_image::<$ct>(w as u32, h as u32)?;
            let d = img.encoder();
            d.write_tag(Tag::IccProfile, icc)?;
            d.write_tag(Tag::Software, SOFTWARE)?;
            if !make.is_empty() {
                d.write_tag(Tag::Make, make.as_str())?;
            }
            if !model.is_empty() {
                d.write_tag(Tag::Model, model.as_str())?;
            }
            if !desc.is_empty() {
                d.write_tag(Tag::ImageDescription, desc.as_str())?;
            }
            img.write_data(&$data)?;
        }};
    }
    if sixteen {
        let mut data = vec![0u16; px.len() * 3];
        data.par_chunks_mut(3)
            .zip(px.par_iter())
            .for_each(|(d, p)| {
                d.copy_from_slice(&p.map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16));
            });
        write_img!(colortype::RGB16, data);
    } else {
        let mut data = vec![0u8; px.len() * 3];
        data.par_chunks_mut(3)
            .zip(px.par_iter())
            .for_each(|(d, p)| {
                d.copy_from_slice(&p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            });
        write_img!(colortype::RGB8, data);
    }
    Ok(())
}

/// The encoded JPEG of encoded output pixels, with ICC and EXIF.
pub(super) fn encode_jpeg(
    w: usize,
    h: usize,
    px: &[[f32; 3]],
    quality: u8,
    icc: &[u8],
    meta: &FilmMetadata,
) -> Result<Vec<u8>> {
    let mut data = vec![0u8; px.len() * 3];
    data.par_chunks_mut(3)
        .zip(px.par_iter())
        .for_each(|(d, p)| {
            d.copy_from_slice(&p.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        });
    let mut v = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, quality.clamp(1, 100));
    let _ = enc.set_icc_profile(icc.to_vec());
    let _ = enc.set_exif_metadata(build_exif(meta));
    enc.write_image(&data, w as u32, h as u32, image::ExtendedColorType::Rgb8)?;
    Ok(v)
}
