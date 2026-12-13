//! Per-frame GPU buffers owned by the UI layer (`Params` and `Slot`); the
//! shader-ready negative and curve/look tables now live in
//! [`crate::session::gpu_data`] and are re-exported here.

use eframe::egui_wgpu::wgpu;

pub use crate::session::gpu_data::{GREY_KNOTS, LocalData, NegData, TABLE_LEN, ViewData};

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
