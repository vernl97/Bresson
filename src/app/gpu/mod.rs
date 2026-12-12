//! GPU editor preview: draws the negative through the print curves and the
//! look in a wgpu fragment shader (`preview.wgsl`), so the preview stays at
//! full editor resolution while sliders move. The CPU renderer remains the
//! reference (exports, thumbnails, the histogram and readout) and the
//! fallback when wgpu is not available.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};

use crate::engine::curve::{LUT_DMAX, LUT_DMIN, LUT_SIZE};
use crate::engine::look::LOOK_GRID;

mod data;
#[cfg(test)]
mod tests;

pub use data::{LocalData, NegData, ViewData};
use data::{Params, Slot};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Grey-curve entries after the look map in the tables buffer.
const GREY_KNOTS: usize = 11;
const TABLE_LEN: usize = LUT_SIZE + LOOK_GRID[0] * LOOK_GRID[1] * LOOK_GRID[2] + GREY_KNOTS;

/// GPU state kept in egui's callback resources.
pub struct GpuPreview {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    linear_target: bool,
    neg: Option<(u64, wgpu::TextureView)>,
    /// Dodge & burn maps by id (0: the empty one), kept while a slot uses them.
    locals: HashMap<u64, wgpu::TextureView>,
    slots: HashMap<u8, Slot>,
}

impl GpuPreview {
    /// `linear_output`: the target stores linear values (sRGB or float
    /// formats); otherwise the shader writes display-encoded sRGB.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, linear_output: bool) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("preview"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../preview.wgsl").into()),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("preview"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    3,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("preview"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("preview"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            linear_target: linear_output,
            neg: None,
            locals: HashMap::new(),
            slots: HashMap::new(),
        }
    }

    /// Upload changed data and keep the slot's bind group current.
    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: u8,
        neg: &NegData,
        view: &ViewData,
        uv: [f32; 4],
    ) {
        if self.neg.as_ref().map(|n| n.0) != Some(neg.id) {
            let tex = upload(
                device,
                queue,
                "preview negative",
                wgpu::TextureFormat::Rgba32Float,
                (neg.width, neg.height),
                bytemuck::cast_slice(&neg.texels),
                16,
            );
            self.neg = Some((neg.id, tex));
        }
        let none = LocalData::none();
        let local = view.local.as_deref().unwrap_or(&none);
        self.locals.entry(local.id).or_insert_with(|| {
            upload(
                device,
                queue,
                "preview dodge & burn",
                wgpu::TextureFormat::R32Float,
                (local.width, local.height),
                bytemuck::cast_slice(&local.texels),
                4,
            )
        });
        let s = self.slots.entry(slot).or_insert_with(|| Slot {
            view: 0,
            neg: 0,
            local: u64::MAX,
            tables: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("preview tables"),
                size: (TABLE_LEN * 16) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("preview params"),
                size: std::mem::size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            bind_group: None,
        });
        if s.view != view.id {
            queue.write_buffer(&s.tables, 0, bytemuck::cast_slice(&view.tables));
            s.view = view.id;
        }
        let params = Params {
            uv,
            out0: view.out[0],
            out1: view.out[1],
            out2: view.out[2],
            look: view.look,
            lut: [
                LUT_DMIN as f32,
                LUT_DMAX as f32,
                LUT_SIZE as f32,
                if self.linear_target { 1.0 } else { 0.0 },
            ],
            size: [neg.width as f32, neg.height as f32, view.local_k, 0.0],
        };
        queue.write_buffer(&s.params, 0, bytemuck::bytes_of(&params));
        if s.neg != neg.id || s.local != local.id || s.bind_group.is_none() {
            let tex = &self.neg.as_ref().unwrap().1;
            let local_tex = &self.locals[&local.id];
            s.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("preview"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: s.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(tex),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: s.tables.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(local_tex),
                    },
                ],
            }));
            s.neg = neg.id;
            s.local = local.id;
        }
        // Maps no slot draws any more.
        let used: Vec<u64> = self.slots.values().map(|s| s.local).collect();
        self.locals.retain(|id, _| *id == 0 || used.contains(id));
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, slot: u8) {
        let Some(bg) = self.slots.get(&slot).and_then(|s| s.bind_group.as_ref()) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A texture of `size` filled with `data` (`texel` bytes each), as a view.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    data: &[u8],
    texel: u32,
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * texel),
            rows_per_image: Some(height),
        },
        size,
    );
    tex.create_view(&Default::default())
}

/// Register the GPU preview with eframe's wgpu renderer; `false` when the
/// app runs without wgpu.
pub fn install(cc: &eframe::CreationContext<'_>) -> bool {
    let Some(rs) = cc.wgpu_render_state.as_ref() else {
        return false;
    };
    let preview = GpuPreview::new(&rs.device, rs.target_format, rs.target_format.is_srgb());
    rs.renderer.write().callback_resources.insert(preview);
    true
}

/// Paint `part` (u0, v0, u1, v1) of the negative into `rect`.
pub fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    slot: u8,
    neg: &Arc<NegData>,
    view: &Arc<ViewData>,
    part: [f32; 4],
) {
    painter.add(egui_wgpu::Callback::new_paint_callback(
        rect,
        PreviewCallback {
            slot,
            neg: neg.clone(),
            view: view.clone(),
            uv: part,
        },
    ));
}

struct PreviewCallback {
    slot: u8,
    neg: Arc<NegData>,
    view: Arc<ViewData>,
    uv: [f32; 4],
}

impl CallbackTrait for PreviewCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(p) = resources.get_mut::<GpuPreview>() {
            p.prepare(device, queue, self.slot, &self.neg, &self.view, self.uv);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(p) = resources.get::<GpuPreview>() {
            p.draw(pass, self.slot);
        }
    }
}
