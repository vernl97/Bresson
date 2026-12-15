//! The per-frame shader-ready data: the negative and the look/curve tables
//! the shader reads.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::engine::curve::{LUT_SIZE, PRINT_TONE_PER_STOP};
use crate::engine::look::LOOK_GRID;
use crate::engine::pipeline::{Negative, Renderer};

/// Grey-curve entries after the look map in the tables buffer.
pub const GREY_KNOTS: usize = 11;
pub const TABLE_LEN: usize = LUT_SIZE + LOOK_GRID[0] * LOOK_GRID[1] * LOOK_GRID[2] + GREY_KNOTS;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// A negative as an RGBA32F density buffer (alpha unused).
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

/// A negative's dodge & burn map (stops per pixel) as an R32F buffer
/// of the negative's size. Its own buffer, so painting a stroke resends only it.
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
    pub fn none() -> Self {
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
    /// Whether `other` carries the same shader inputs (ignoring the fresh
    /// id), so a preview update can reuse an already-uploaded view.
    pub fn same_parts(&self, other: &ViewData) -> bool {
        self.tables == other.tables
            && self.look == other.look
            && self.out == other.out
            && self.local_k == other.local_k
            && self.local.as_ref().map(|l| l.id) == other.local.as_ref().map(|l| l.id)
    }

    /// Keep `prev` (same id, already uploaded) when its shader inputs match.
    pub fn reuse(prev: Option<&Arc<Self>>, next: Arc<Self>) -> Arc<Self> {
        match prev {
            Some(prev) if prev.same_parts(&next) => prev.clone(),
            _ => next,
        }
    }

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
                tables.extend_from_slice(t.grid);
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
