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

/// Spatial upscaler (one pass, no motion vectors). Mode 0 is FSR1-style: Catmull-Rom reconstruction with an
/// anti-ringing clamp and a contrast-limited sharpen (EASU/RCAS ideas). Mode 1 is edge-aware (Snapdragon GSR-style):
/// it also smooths along the local edge direction, which removes stair-steps on diagonal edges.
const UPSCALE_WGSL: &str = r#"
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var o: VOut;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    o.uv = vec2<f32>((p[i].x + 1.0) * 0.5, (1.0 - p[i].y) * 0.5);
    return o;
}
struct U { src: vec2<f32>, mode: f32, sharp: f32, enc: vec4<f32> };
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var lin: sampler;
@group(0) @binding(2) var<uniform> u: U;

fn lum(c: vec3<f32>) -> f32 { return dot(c, vec3<f32>(0.299, 0.587, 0.114)); }
fn enc(c: vec3<f32>) -> vec3<f32> {
    // only when the texture had to be sampled as sRGB (no UNORM view available): back to gamma space
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}
fn s(uv: vec2<f32>) -> vec3<f32> {
    let c = textureSampleLevel(tex, lin, uv, 0.0).rgb;
    return select(c, enc(c), u.enc.x > 0.5);
}

fn catmull(uv: vec2<f32>) -> vec3<f32> {
    let pos = uv * u.src;
    let c = floor(pos - 0.5) + 0.5;
    let f = pos - c;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let o12 = w2 / w12;
    let t0 = (c - 1.0) / u.src;
    let t3 = (c + 2.0) / u.src;
    let t12 = (c + o12) / u.src;
    var r = vec3<f32>(0.0);
    r += s(vec2<f32>(t0.x, t0.y)) * w0.x * w0.y;
    r += s(vec2<f32>(t12.x, t0.y)) * w12.x * w0.y;
    r += s(vec2<f32>(t3.x, t0.y)) * w3.x * w0.y;
    r += s(vec2<f32>(t0.x, t12.y)) * w0.x * w12.y;
    r += s(vec2<f32>(t12.x, t12.y)) * w12.x * w12.y;
    r += s(vec2<f32>(t3.x, t12.y)) * w3.x * w12.y;
    r += s(vec2<f32>(t0.x, t3.y)) * w0.x * w3.y;
    r += s(vec2<f32>(t12.x, t3.y)) * w12.x * w3.y;
    r += s(vec2<f32>(t3.x, t3.y)) * w3.x * w3.y;
    return r;
}

//AI_DECL
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
    let uv = i.uv;
    let px = 1.0 / u.src;
    let pos = uv * u.src;
    let c = floor(pos - 0.5) + 0.5;
    // the four nearest source texels bound the result (anti-ringing)
    let a = s((c) * px); let b = s((c + vec2<f32>(1.0, 0.0)) * px);
    let d = s((c + vec2<f32>(0.0, 1.0)) * px); let e = s((c + vec2<f32>(1.0, 1.0)) * px);
    let lo = min(min(a, b), min(d, e));
    let hi = max(max(a, b), max(d, e));
    var col = catmull(uv);
    if (u.mode > 0.5) {
        let gx = lum(s((c + vec2<f32>(1.0, 0.0)) * px)) - lum(s((c - vec2<f32>(1.0, 0.0)) * px));
        let gy = lum(s((c + vec2<f32>(0.0, 1.0)) * px)) - lum(s((c - vec2<f32>(0.0, 1.0)) * px));
        let g = length(vec2<f32>(gx, gy));
        if (g > 0.02) {
            let t = normalize(vec2<f32>(-gy, gx)) * px * 0.7;
            let along = 0.5 * (s(uv + t) + s(uv - t));
            col = mix(col, along, clamp(g * 5.0, 0.0, 0.55));
        }
    }
    col = clamp(col, lo, hi);
//AI_USE
    // contrast-limited sharpen: unsharp against a small blur, kept inside the local range
    let q = px * 0.75;
    let blur = 0.25 * (s(uv + vec2<f32>(q.x, 0.0)) + s(uv - vec2<f32>(q.x, 0.0)) + s(uv + vec2<f32>(0.0, q.y)) + s(uv - vec2<f32>(0.0, q.y)));
    col = clamp(col + u.sharp * (col - blur), lo - 0.03, hi + 0.03);
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
"#;

/// UI upscaler: five 3x3 convolutions at the *source* resolution (RGBA -> 8, three times CReLU 16 -> 8, CReLU 16 -> 12),
/// the Anime4K "CNN" layout (bloc97, MIT) with weights trained from scratch on renders of this app. The last layer's
/// 12 channels are an RGB residual for the four sub-pixels of a 2x grid, added on top of the clamped Catmull-Rom image.
/// It never runs at output size.
const AI_COMMON: &str = r#"
struct Dims { w: u32, h: u32, enc: u32, pad: u32 };
@group(0) @binding(0) var<uniform> d: Dims;
@group(0) @binding(1) var<storage, read> wts: array<f32>;
@group(0) @binding(2) var<storage, read_write> outb: array<vec4<f32>>;
fn mulk(base: u32, v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(wts[base], wts[base + 1u], wts[base + 2u], wts[base + 3u]) * v.x
         + vec4<f32>(wts[base + 4u], wts[base + 5u], wts[base + 6u], wts[base + 7u]) * v.y
         + vec4<f32>(wts[base + 8u], wts[base + 9u], wts[base + 10u], wts[base + 11u]) * v.z
         + vec4<f32>(wts[base + 12u], wts[base + 13u], wts[base + 14u], wts[base + 15u]) * v.w;
}
fn off(i: u32) -> vec2<i32> {
    // same tap order as the reference: x = -1,0,1 outer; y = -1,0,1 inner
    return vec2<i32>(i32(i / 3u) - 1, i32(i % 3u) - 1);
}
fn clampc(p: vec2<i32>) -> vec2<i32> { return clamp(p, vec2<i32>(0), vec2<i32>(i32(d.w) - 1, i32(d.h) - 1)); }
fn enc3(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}
"#;
const AI_IN: &str = r#"
const OG: u32 = 2u;
@group(0) @binding(3) var src: texture_2d<f32>;
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= d.w || id.y >= d.h) { return; }
    let c0 = vec2<i32>(id.xy);
    for (var o = 0u; o < OG; o++) {
        var r = vec4<f32>(0.0);
        for (var i = 0u; i < 9u; i++) {
            var t = textureLoad(src, clampc(c0 + off(i)), 0);
            if (d.enc != 0u) { t = vec4<f32>(enc3(t.rgb), t.a); }
            r += mulk((i * OG + o) * 16u, t);
        }
        let bb = 9u * OG * 16u + 4u * o;
        outb[(id.y * d.w + id.x) * OG + o] = r + vec4<f32>(wts[bb], wts[bb + 1u], wts[bb + 2u], wts[bb + 3u]);
    }
}
"#;
/// Hidden layers read 8 channels (2 x vec4) as CReLU (-> 4 groups) and write `OG` groups: 2 in the middle, 3 (R, G, B
/// for the four sub-pixels) in the last layer.
const AI_MID: &str = r#"
const IG: u32 = 2u;
@group(0) @binding(3) var<storage, read> inb: array<vec4<f32>>;
@compute @workgroup_size(8, 8) fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= d.w || id.y >= d.h) { return; }
    let c0 = vec2<i32>(id.xy);
    for (var o = 0u; o < OG; o++) {
        var r = vec4<f32>(0.0);
        for (var i = 0u; i < 9u; i++) {
            let p = clampc(c0 + off(i));
            let pix = (u32(p.y) * d.w + u32(p.x)) * IG;
            for (var g = 0u; g < IG; g++) {
                let v = inb[pix + g];
                r += mulk(((i * 2u * IG + g) * OG + o) * 16u, max(v, vec4<f32>(0.0)));
                r += mulk(((i * 2u * IG + IG + g) * OG + o) * 16u, max(-v, vec4<f32>(0.0)));
            }
        }
        let bb = 9u * 2u * IG * OG * 16u + 4u * o;
        outb[(id.y * d.w + id.x) * OG + o] = r + vec4<f32>(wts[bb], wts[bb + 1u], wts[bb + 2u], wts[bb + 3u]);
    }
}
"#;

struct Ai {
    /// (pipeline, bind group) per layer, run in order at source resolution
    layers: Vec<(wgpu::ComputePipeline, wgpu::BindGroup)>,
    groups: (u32, u32),
    _bufs: Vec<wgpu::Buffer>,
}

struct Up {
    ai: Option<Ai>,
    mid_srgb: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uni: wgpu::Buffer,
    _mid: wgpu::Texture,
}

pub const CONTENT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    renderer: Renderer,
    /// Internal render size (content + glass).
    pub size: (u32, u32),
    /// Output size (the target). Equals `size` unless an upscaler is on; labels are drawn at this size.
    pub out_size: (u32, u32),
    pub scale: f32,
    up: Option<Up>,
    content: wgpu::Texture,
    content_view: wgpu::TextureView,
    overlay: wgpu::Texture,
    overlay_pipeline_raw: wgpu::TextureFormat,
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
        Self { device, queue, renderer, size, out_size: size, scale, up: None, content, content_view, overlay, overlay_pipeline_raw: raw_format, pipeline, bind }
    }

    fn upload(&self, tex: &wgpu::Texture, pm: &Pixmap, size: (u32, u32)) {
        let (w, h) = size;
        assert_eq!((pm.width(), pm.height()), (w, h), "pixmap must match the GPU size");
        self.queue.write_texture(
            tex.as_image_copy(),
            pm.data(),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }
    pub fn upload_content(&self, pm: &Pixmap) {
        self.upload(&self.content, pm, self.size);
    }
    pub fn upload_overlay(&self, pm: &Pixmap) {
        self.upload(&self.overlay, pm, self.out_size);
    }

    /// Compute passes of the CNN (see `models/README.md`). Returns the layers and the buffer holding the last layer's
    /// output: per source pixel, R, G and B residuals (one vec4 each) for the four sub-pixels of the 2x grid.
    fn build_ai(d: &wgpu::Device, queue: &wgpu::Queue, src: &wgpu::TextureView, size: (u32, u32), decode: bool) -> (Ai, wgpu::Buffer) {
        const W: &[u8] = include_bytes!("../models/ui-cnn-2x.bin");
        let floats: Vec<f32> = W.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        // (start, floats) per layer: kernels [tap][in group][out group] as 4x4 blocks, then the biases
        let spans = [(0usize, 296usize), (296, 1160), (1456, 1160), (2616, 1160), (3776, 1740)];
        assert_eq!(floats.len(), 5516, "ui-cnn-2x.bin has the wrong size");
        let px = (size.0 as u64) * (size.1 as u64);
        let mk = |label, groups: u64| d.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: px * 16 * groups, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
        let (a, b, r) = (mk("aras cnn a", 2), mk("aras cnn b", 2), mk("aras cnn r", 3));
        let dims = d.create_buffer(&wgpu::BufferDescriptor { label: Some("aras cnn dims"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let dv: [u32; 4] = [size.0, size.1, decode as u32, 0];
        queue.write_buffer(&dims, 0, unsafe { std::slice::from_raw_parts(dv.as_ptr().cast(), 16) });
        let module = |label, src: String| d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let in_mod = module("aras cnn in", format!("{AI_COMMON}{AI_IN}"));
        let mid_mod = module("aras cnn mid", format!("{AI_COMMON}const OG: u32 = 2u;\n{AI_MID}"));
        let last_mod = module("aras cnn last", format!("{AI_COMMON}const OG: u32 = 3u;\n{AI_MID}"));
        let mut layers = Vec::new();
        let mut bufs = vec![dims.clone()];
        for (n, (start, len)) in spans.iter().enumerate() {
            let wb = d.create_buffer(&wgpu::BufferDescriptor { label: Some("aras cnn w"), size: (*len as u64) * 4, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
            queue.write_buffer(&wb, 0, unsafe { std::slice::from_raw_parts(floats[*start..*start + *len].as_ptr().cast(), len * 4) });
            let m = match n { 0 => &in_mod, 4 => &last_mod, _ => &mid_mod };
            let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("aras cnn"), layout: None, module: m, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
            // ping-pong: texture -> a -> b -> a -> b -> r
            let (inp, out) = match n { 1 => (&a, &b), 2 => (&b, &a), 3 => (&a, &b), 4 => (&b, &r), _ => (&a, &a) };
            let third = if n == 0 { wgpu::BindingResource::TextureView(src) } else { inp.as_entire_binding() };
            let out_buf = if n == 0 { &a } else { out };
            let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("aras cnn"), layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: dims.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wb.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: out_buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: third },
                ],
            });
            layers.push((pipeline, bind));
            bufs.push(wb);
        }
        bufs.push(a);
        bufs.push(b);
        (Ai { layers, groups: (size.0.div_ceil(8), size.1.div_ceil(8)), _bufs: bufs }, r)
    }

    /// Render glass at the internal `size`, then upscale to `out` (the real target) with a sharpening pass.
    /// Labels are drawn on top at the full output size, so text stays crisp. `mode`: 0 FSR1-style, 1 edge-aware.
    pub fn with_upscale(mut self, out: (u32, u32), mode: u32, sharp: f32, raw_views: bool) -> Self {
        let d = &self.device;
        // Vulkan (Android) can view the sRGB buffer as UNORM; some software adapters cannot: then decode in the shader.
        let mid = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("aras mid"), size: wgpu::Extent3d { width: self.size.0, height: self.size.1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: CONTENT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: if raw_views { &[wgpu::TextureFormat::Rgba8Unorm] } else { &[] },
        });
        let mid_srgb = mid.create_view(&Default::default());
        let mid_raw = if raw_views { mid.create_view(&wgpu::TextureViewDescriptor { format: Some(wgpu::TextureFormat::Rgba8Unorm), ..Default::default() }) } else { mid.create_view(&Default::default()) };
        let ai_mode = mode >= 2;
        let src_wgsl = if ai_mode { UPSCALE_WGSL.replace("//AI_DECL", "@group(0) @binding(3) var<storage, read> resid: array<vec4<f32>>;\nfn residual(uv: vec2<f32>) -> vec3<f32> {\n    // the network's 2x grid (w*2 x h*2), bilinear so any output size works; 3 vec4 (R, G, B) per source pixel\n    let w = i32(u.src.x); let h = i32(u.src.y);\n    let g = uv * u.src * 2.0 - 0.5;\n    let g0 = floor(g);\n    let f = g - g0;\n    var r = array<vec3<f32>, 4>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));\n    for (var k = 0; k < 4; k++) {\n        let gx = clamp(i32(g0.x) + (k & 1), 0, w * 2 - 1);\n        let gy = clamp(i32(g0.y) + (k >> 1), 0, h * 2 - 1);\n        let base = u32((gy >> 1) * w + (gx >> 1)) * 3u;\n        let sub = (gx & 1) + (gy & 1) * 2;\n        r[k] = vec3<f32>(resid[base][sub], resid[base + 1u][sub], resid[base + 2u][sub]);\n    }\n    return mix(mix(r[0], r[1], f.x), mix(r[2], r[3], f.x), f.y);\n}").replace("//AI_USE", "    if (u.mode > 1.5) { return vec4<f32>(clamp(col + residual(uv), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0); }") } else { UPSCALE_WGSL.replace("//AI_DECL", "").replace("//AI_USE", "") };
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("aras upscale"), source: wgpu::ShaderSource::Wgsl(src_wgsl.into()) });
        let pipeline = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("aras upscale"), layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module, entry_point: Some("fs"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: self.overlay_pipeline_raw, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None, cache: None,
        });
        let uni = d.create_buffer(&wgpu::BufferDescriptor { label: Some("aras upscale u"), size: 32, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let data: [f32; 8] = [self.size.0 as f32, self.size.1 as f32, mode as f32, sharp, if raw_views { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0];
        self.queue.write_buffer(&uni, 0, bytemuck_cast(&data));
        let lin = d.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        // the AI path: four convolutions at source size, then the final pass adds their residual
        let ai = if ai_mode { Some(Self::build_ai(d, &self.queue, &mid_raw, self.size, !raw_views)) } else { None };
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&mid_raw) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&lin) },
            wgpu::BindGroupEntry { binding: 2, resource: uni.as_entire_binding() },
        ];
        if let Some((_, last)) = &ai { entries.push(wgpu::BindGroupEntry { binding: 3, resource: last.as_entire_binding() }); }
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("aras upscale"), layout: &pipeline.get_bind_group_layout(0), entries: &entries });
        let ai = ai.map(|(a, _)| a);
        // the label overlay now lives at output size
        let extent = wgpu::Extent3d { width: out.0, height: out.1, depth_or_array_layers: 1 };
        self.overlay = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("aras overlay"), size: extent, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
        });
        let ov = self.overlay.create_view(&Default::default());
        let nearest = d.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Nearest, min_filter: wgpu::FilterMode::Nearest, ..Default::default() });
        self.bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("aras overlay"), layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&ov) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&nearest) },
            ],
        });
        self.out_size = out;
        self.up = Some(Up { ai, mid_srgb, pipeline, bind, uni, _mid: mid });
        self
    }

    /// Glass over the content texture, into `target` (an sRGB view). With an upscaler the glass goes to the
    /// internal buffer instead and `draw_overlay` upscales it into the real target.
    pub fn render_glass(&mut self, enc: &mut wgpu::CommandEncoder, scene: &Scene, content_changed: bool, target: &wgpu::TextureView) {
        let target = match &self.up { Some(u) => &u.mid_srgb, None => target };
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
        if let Some(u) = &self.up {
            let _ = &u.uni;
            if let Some(ai) = &u.ai {
                let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("aras cnn"), timestamp_writes: None });
                for (pipe, bind) in &ai.layers {
                    cp.set_pipeline(pipe);
                    cp.set_bind_group(0, bind, &[]);
                    cp.dispatch_workgroups(ai.groups.0, ai.groups.1, 1);
                }
            }
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("aras upscale"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_raw, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&u.pipeline);
            pass.set_bind_group(0, &u.bind, &[]);
            pass.draw(0..3, 0..1);
        }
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

fn bytemuck_cast(d: &[f32; 8]) -> &[u8] { unsafe { std::slice::from_raw_parts(d.as_ptr().cast(), 32) } }


/// Software-GPU-friendly offscreen rendering for tests and snapshots.
pub struct Headless {
    pub gpu: Gpu,
    target: wgpu::Texture,
    target_view: wgpu::TextureView,
    raw: wgpu::Texture,
    raw_view: wgpu::TextureView,
}

impl Headless {
    pub fn new(size: (u32, u32), scale: f32) -> Self { Self::new_up(size, size, scale, None) }

    /// `up`: (mode, sharpness) renders at `size` and upscales to `out`.
    pub fn new_up(size: (u32, u32), out: (u32, u32), scale: f32, up: Option<(u32, f32)>) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("no GPU adapter");
        eprintln!("adapter: {}", adapter.get_info().name);
        let raw_views = adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VIEW_FORMATS);
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).expect("device");
        let format = CONTENT_FORMAT;
        let raw_format = wgpu::TextureFormat::Rgba8Unorm;
        let mk = |label, format, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: out.0, height: out.1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        let target = mk("aras target", format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let raw = mk("aras raw", raw_format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC);
        let target_view = target.create_view(&Default::default());
        let raw_view = raw.create_view(&Default::default());
        let mut gpu = Gpu::new(device, queue, format, raw_format, size, scale);
        if let Some((mode, sharp)) = up { gpu = gpu.with_upscale(out, mode, sharp, raw_views); }
        Self { gpu, target, target_view, raw, raw_view }
    }

    pub fn render(&mut self, scene: &Scene, content_changed: bool) {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.gpu.render_glass(&mut enc, scene, content_changed, &self.target_view);
        let (w, h) = self.gpu.out_size;
        if self.gpu.up.is_none() { enc.copy_texture_to_texture(self.target.as_image_copy(), self.raw.as_image_copy(), wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }); }
        self.gpu.draw_overlay(&mut enc, &self.raw_view);
        self.gpu.queue.submit([enc.finish()]);
    }

    pub fn read(&self) -> image::RgbaImage {
        let (w, h) = self.gpu.out_size;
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
