use super::*;
use crate::engine::pipeline::{Negative, Renderer};
use crate::engine::settings::{BurnStroke, Lut, OutputSpace, Settings};

/// Draw `neg` with `r` offscreen at its own size; RGBA16F target, so the
/// shader returns linear values, encoded here like the CPU does.
fn render_gpu(neg: &Negative, r: &Renderer) -> Option<Vec<[f32; 3]>> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    let format = wgpu::TextureFormat::Rgba32Float;
    let mut gp = GpuPreview::new(&device, format, true);
    let (neg_d, view) = (NegData::new(neg), ViewData::new(r, LocalData::new(neg)));
    gp.prepare(&device, &queue, 0, &neg_d, &view, [0.0, 0.0, 1.0, 1.0]);
    let (w, h) = (neg.width as u32, neg.height as u32);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let tv = target.create_view(&Default::default());
    let row = (w * 16).div_ceil(256) * 256;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &tv,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        gp.draw(&mut pass, 0);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &out,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    out.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .ok()?;
    let data = out.slice(..).get_mapped_range();
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h as usize {
        let line: &[[f32; 4]] = bytemuck::cast_slice(&data[y * row as usize..][..w as usize * 16]);
        px.extend(
            line.iter()
                .map(|p| [p[0], p[1], p[2]].map(crate::engine::color::srgb_encode)),
        );
    }
    Some(px)
}

/// The shader draws what the CPU renderer draws.
#[test]
fn gpu_preview_matches_the_cpu_renderer() {
    let chart = crate::engine::testchart::negative(0.0);
    let strokes = vec![
        BurnStroke {
            points: vec![[0.2, 0.3], [0.7, 0.4]],
            radius: 0.1,
            ev: 0.8,
            ..BurnStroke::default()
        },
        BurnStroke {
            points: vec![[0.6, 0.7]],
            radius: 0.15,
            ev: -1.2,
            ..BurnStroke::default()
        },
    ];
    for (lut, burn) in [
        (Lut::None, vec![]),
        (Lut::Frontier, vec![]),
        (Lut::Pakon, vec![]),
        (Lut::Frontier, strokes),
    ] {
        let s = Settings {
            lut,
            post_saturation: 7,
            burn,
            ..Settings::default()
        };
        let base = crate::engine::pipeline::resolve_base(&chart.src, &s, None);
        let neg = crate::engine::pipeline::prepare_negative(&chart.src, &s, base);
        let a = crate::engine::pipeline::analyze(&neg, &s, base, None);
        for levels in [Some(&a.levels), None] {
            let r = Renderer::new(&s, levels, OutputSpace::Srgb);
            let Some(gpu) = render_gpu(&neg, &r) else {
                eprintln!("no GPU adapter; skipping");
                return;
            };
            let cpu = r.render(&neg, 0.0);
            let worst = cpu
                .iter()
                .zip(&gpu)
                .map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0f32, f32::max))
                .fold(0.0f32, f32::max);
            eprintln!(
                "{lut:?} converted={}: GPU vs CPU worst {:.2}/255",
                levels.is_some(),
                worst * 255.0
            );
            assert!(
                worst < 0.5 / 255.0,
                "{lut:?} converted={}: differs by {:.2}/255",
                levels.is_some(),
                worst * 255.0
            );
        }
    }
}
