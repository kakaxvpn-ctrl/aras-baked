//! GPU host for liquid-rust: content texture -> glass -> label overlay.
//! The same `Gpu` serves the headless snapshot tool and the winit window.

use liquid_rust::{Frame, Renderer, Scene};
use tiny_skia::Pixmap;

const OVERLAY_WGSL: &str = r#"
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: VOut;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    o.uv = vec2<f32>((p[i].x + 1.0) * 0.5, (1.0 - p[i].y) * 0.5);
    return o;
}
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, i.uv);
}
"#;

pub const CONTENT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    renderer: Renderer,
    pub size: (u32, u32),
    pub scale: f32,
    content: wgpu::Texture,
    content_view: wgpu::TextureView,
    overlay: wgpu::Texture,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}

impl Gpu {
    /// `format`: the sRGB target format glass renders into. `raw_format`: the same texels viewed as UNORM,
    /// so labels blend in encoded (gamma) space like Figma and UIKit do. The target must allow both views.
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, raw_format: wgpu::TextureFormat, size: (u32, u32), scale: f32) -> Self {
        let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
        let tex = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label), size: extent, mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
            })
        };
        let content = tex("aras content", CONTENT_FORMAT, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let overlay = tex("aras overlay", wgpu::TextureFormat::Rgba8Unorm, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let content_view = content.create_view(&Default::default());
        let overlay_view = overlay.create_view(&Default::default());

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("aras overlay"), source: wgpu::ShaderSource::Wgsl(OVERLAY_WGSL.into()) });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("aras overlay"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: raw_format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest, ..Default::default() });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("aras overlay"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&overlay_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let renderer = Renderer::new(&device, format);
        Self { device, queue, renderer, size, scale, content, content_view, overlay, pipeline, bind }
    }

    fn upload(&self, tex: &wgpu::Texture, pm: &Pixmap) {
        let (w, h) = self.size;
        assert_eq!((pm.width(), pm.height()), (w, h), "pixmap must match the GPU size");
        self.queue.write_texture(
            tex.as_image_copy(),
            pm.data(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    pub fn upload_content(&self, pm: &Pixmap) {
        self.upload(&self.content, pm);
    }
    pub fn upload_overlay(&self, pm: &Pixmap) {
        self.upload(&self.overlay, pm);
    }

    /// Glass over the content texture, into `target` (an sRGB view).
    pub fn render_glass(&mut self, enc: &mut wgpu::CommandEncoder, scene: &Scene, content_changed: bool, target: &wgpu::TextureView) {
        self.renderer.render(
            &self.device, &self.queue, enc,
            &Frame { content: &self.content_view, target, size: self.size, scale: self.scale, content_changed },
            scene,
        );
    }

    /// Labels over the glass. `target_raw` must be a UNORM view of the same texels, so they blend in encoded
    /// (gamma) space like Figma and UIKit do. Windowed hosts get that with `view_formats`; the headless host
    /// copies the sRGB target into a UNORM texture first (copy-compatible, no view_formats needed).
    pub fn draw_overlay(&self, enc: &mut wgpu::CommandEncoder, target_raw: &wgpu::TextureView) {
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("aras overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_raw, depth_slice: None, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Software-GPU-friendly offscreen rendering for tests and snapshots.
pub struct Headless {
    pub gpu: Gpu,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    raw: wgpu::Texture,
    raw_view: wgpu::TextureView,
}

impl Headless {
    pub fn new(size: (u32, u32), scale: f32) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("no GPU adapter");
        eprintln!("adapter: {}", adapter.get_info().name);
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("device");
        let format = CONTENT_FORMAT;
        let raw_format = wgpu::TextureFormat::Rgba8Unorm;
        let mk = |label, format, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        let target = mk("aras target", format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let raw = mk("aras raw", raw_format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC);
        let target_view = target.create_view(&Default::default());
        let raw_view = raw.create_view(&Default::default());
        Self { gpu: Gpu::new(device, queue, format, raw_format, size, scale), target, target_view, raw, raw_view }
    }

    pub fn render(&mut self, scene: &Scene, content_changed: bool) {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.gpu.render_glass(&mut enc, scene, content_changed, &self.target_view);
        let (w, h) = self.gpu.size;
        enc.copy_texture_to_texture(self.target.as_image_copy(), self.raw.as_image_copy(), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
        self.gpu.draw_overlay(&mut enc, &self.raw_view);
        self.gpu.queue.submit([enc.finish()]);
    }

    pub fn read(&self) -> image::RgbaImage {
        let (w, h) = self.gpu.size;
        let row = (4 * w).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: u64::from(row * h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self.raw.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit([enc.finish()]);
        buf.map_async(wgpu::MapMode::Read, .., |r| r.expect("map"));
        self.gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
        let data = buf.get_mapped_range(..).expect("range");
        let mut px = Vec::with_capacity((4 * w * h) as usize);
        for y in 0..h {
            let st = (y * row) as usize;
            px.extend_from_slice(&data[st..st + (4 * w) as usize]);
        }
        image::RgbaImage::from_raw(w, h, px).expect("pixels")
    }
}
