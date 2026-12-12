//! The per-frame GPU data: the negative texture and the look/curve tables
//! the shader reads.

use std::sync::Arc;

use eframe::egui_wgpu::wgpu;

use crate::engine::curve::{LUT_SIZE, PRINT_TONE_PER_STOP};
use crate::engine::pipeline::{Negative, Renderer};

use super::{GREY_KNOTS, TABLE_LEN, next_id};

/// A negative uploaded as an RGBA32F density texture (alpha unused).
pub struct NegData {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texels: Vec<[f32; 4]>,
}

impl NegData {
    pub fn new(neg: &Negative) -> Arc<Self> {
        Arc::new(Self {
            id: next_id(),
            width: neg.width as u32,
            height: neg.height as u32,
            texels: neg.data.iter().map(|d| [d[0], d[1], d[2], 0.0]).collect(),
        })
    }
}

/// A negative's dodge & burn map (stops per pixel), uploaded as an R32F texture
/// of the negative's size. Its own upload, so painting a stroke resends only it.
pub struct LocalData {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texels: Vec<f32>,
}

impl LocalData {
    /// `None` when the negative has no map.
    pub fn new(neg: &Negative) -> Option<Arc<Self>> {
        let m = neg.local.as_ref()?;
        Some(Arc::new(Self {
            id: next_id(),
            width: neg.width as u32,
            height: neg.height as u32,
            texels: m.clone(),
        }))
    }

    /// The empty map: a single texel, drawn with no effect.
    pub(super) fn none() -> Self {
        Self {
            id: 0,
            width: 1,
            height: 1,
            texels: vec![0.0],
        }
    }
}

/// Everything a renderer contributes: curve tables, look and output matrix.
pub struct ViewData {
    pub id: u64,
    pub tables: Vec<[f32; 4]>,
    /// Look strength, saturation, has tables, identity.
    pub look: [f32; 4],
    /// Output matrix rows, luminance weights in w.
    pub out: [[f32; 4]; 3],
    /// Print tone per stop of dodge & burn (0 draws without it).
    pub local_k: f32,
    pub local: Option<Arc<LocalData>>,
}

impl ViewData {
    /// `local`: the negative's dodge & burn map, drawn when `r` converts.
    pub fn new(r: &Renderer, local: Option<Arc<LocalData>>) -> Arc<Self> {
        let (lut, look, out) = r.gpu_parts();
        let mut tables: Vec<[f32; 4]> = (0..LUT_SIZE)
            .map(|i| {
                [
                    lut.tone[0][i],
                    lut.tone[1][i],
                    lut.tone[2][i],
                    lut.profile[i],
                ]
            })
            .collect();
        let (look_params, look_tables) = match look {
            Some(l) => {
                let (k, sat, identity) = l.params();
                let t = l.tables();
                let flag = |b: bool| if b { 1.0 } else { 0.0 };
                ([k, sat, flag(t.is_some()), flag(identity)], t)
            }
            None => ([0.0, 1.0, 0.0, 1.0], None),
        };
        match look_tables {
            Some(t) => {
                tables.extend(t.grid);
                tables.extend(
                    (0..GREY_KNOTS).map(|i| [t.grey[0][i], t.grey[1][i], t.grey[2][i], 0.0]),
                );
            }
            None => tables.resize(TABLE_LEN, [0.0; 4]),
        }
        debug_assert_eq!(tables.len(), TABLE_LEN);
        let local = local.filter(|_| r.curve_lut().is_some());
        let local_k = if local.is_some() {
            PRINT_TONE_PER_STOP
        } else {
            0.0
        };
        Arc::new(Self {
            id: next_id(),
            tables,
            look: look_params,
            out,
            local_k,
            local,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct Params {
    pub(super) uv: [f32; 4],
    pub(super) out0: [f32; 4],
    pub(super) out1: [f32; 4],
    pub(super) out2: [f32; 4],
    pub(super) look: [f32; 4],
    pub(super) lut: [f32; 4],
    /// Negative width, height; print tone per stop of dodge & burn.
    pub(super) size: [f32; 4],
}

/// One drawable image (main view, or the "before" side of the split).
pub(super) struct Slot {
    pub(super) view: u64,
    pub(super) neg: u64,
    pub(super) local: u64,
    pub(super) tables: wgpu::Buffer,
    pub(super) params: wgpu::Buffer,
    pub(super) bind_group: Option<wgpu::BindGroup>,
}
