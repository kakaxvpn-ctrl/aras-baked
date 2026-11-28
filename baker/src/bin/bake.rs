//! The "baker": renders the whole app with liquid-rust once, offline, into frame sequences that a phone
//! can play back with no GPU shader (see android/). Output: <out>/frames/<seq>/NNNN.jpg + <out>/manifest.json
//!   cargo run --release --bin bake -- ../android/app/src/main/assets
use aras_demo::app::{App, Tab, H, W};
use aras_demo::gpu::Headless;
use aras_demo::text::Text;
use image::codecs::jpeg::JpegEncoder;
use liquid_rust::Vec2;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use tiny_skia::Pixmap;

const S: f32 = 1.5; // bake scale: 603 x 1311 px
const Q: u8 = 84; // JPEG quality
const DARK: bool = true;

struct Rig { gpu: Headless, text: Text, content: Pixmap, overlay: Pixmap }

impl Rig {
    fn new() -> Self {
        let size = ((W * S).round() as u32, (H * S).round() as u32);
        Self { gpu: Headless::new(size, S), text: Text::new(), content: Pixmap::new(size.0, size.1).unwrap(), overlay: Pixmap::new(size.0, size.1).unwrap() }
    }
    fn frame(&mut self, app: &mut App) -> image::RgbaImage {
        let dirty = app.take_content_dirty();
        if dirty {
            app.draw_content(&mut self.content, &mut self.text, S);
            self.gpu.gpu.upload_content(&self.content);
        }
        self.overlay.fill(tiny_skia::Color::TRANSPARENT);
        app.draw_labels(&mut self.overlay, &mut self.text, S);
        self.gpu.gpu.upload_overlay(&self.overlay);
        self.gpu.render(&app.scene, dirty);
        self.gpu.read()
    }
}

struct Baker { rig: Rig, out: PathBuf, seqs: Vec<(String, usize, f32)>, bytes: u64 }

impl Baker {
    fn save(&mut self, seq: &str, i: usize, img: &image::RgbaImage) {
        let dir = self.out.join("frames").join(seq);
        std::fs::create_dir_all(&dir).unwrap();
        let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        let mut buf = Vec::new();
        JpegEncoder::new_with_quality(&mut buf, Q).encode_image(&rgb).unwrap();
        self.bytes += buf.len() as u64;
        std::fs::write(dir.join(format!("{i:04}.jpg")), buf).unwrap();
    }
    fn done(&mut self, seq: &str, n: usize, fps: f32) {
        eprintln!("  {seq}: {n} frames @ {fps} fps");
        self.seqs.push((seq.to_string(), n, fps));
    }
    /// Advance `dt` seconds in 1/240 s sub-steps (springs stay accurate), then capture.
    fn step(app: &mut App, dt: f32) {
        let n = (dt / (1.0 / 240.0)).ceil().max(1.0) as u32;
        for _ in 0..n { app.update(dt / n as f32); }
    }
    fn capture(&mut self, app: &mut App, seq: &str, n: usize, fps: f32, dt: f32) {
        for i in 0..n {
            Self::step(app, dt);
            let img = self.rig.frame(app);
            self.save(seq, i, &img);
        }
        self.done(seq, n, fps);
    }
    fn still(&mut self, app: &mut App, seq: &str) {
        while app.update(1.0 / 120.0) {}
        let img = self.rig.frame(app);
        self.save(seq, 0, &img);
        self.done(seq, 1, 1.0);
    }
}

fn fresh() -> App {
    let mut a = App::new(DARK);
    a.bake = true;
    a.auto_connect = false;
    while a.update(1.0 / 120.0) {}
    a
}
fn settle(a: &mut App) { while a.update(1.0 / 120.0) {} }
fn tap(a: &mut App, r: [f32; 4]) { a.tap(Vec2::new(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)); }

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "out".into()));
    let _ = std::fs::remove_dir_all(out.join("frames"));
    std::fs::create_dir_all(&out).unwrap();
    let rects = App::hit_rects();
    let rect = |n: &str| rects.iter().find(|r| r.0 == n).unwrap().1;
    let mut b = Baker { rig: Rig::new(), out: out.clone(), seqs: vec![], bytes: 0 };
    let t0 = std::time::Instant::now();

    eprintln!("connect flow");
    let mut a = fresh();
    b.still(&mut a, "off");
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "connect_start", 15, 30.0, 1.0 / 30.0);
    // one full ring period (1/0.7 s) in 29 frames = exact loop at 20 fps
    let period = 1.0 / 0.7;
    b.capture(&mut a, "connecting", 29, 29.0 / period, period / 29.0);
    a.set_connected();
    b.capture(&mut a, "to_on", 24, 30.0, 1.0 / 30.0);
    b.still(&mut a, "on");
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "to_off", 24, 30.0, 1.0 / 30.0);
    let mut a = fresh();
    tap(&mut a, rect("connect"));
    for _ in 0..60 { a.update(1.0 / 60.0); }
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "cancel", 15, 30.0, 1.0 / 30.0);

    eprintln!("servers: scroll-scrubbed");
    let mut a = fresh();
    a.select_tab(Tab::Servers);
    settle(&mut a);
    let (step, max) = (3.0f32, a.max_scroll());
    let n = (max / step).ceil() as usize + 1;
    for i in 0..n {
        a.set_scroll((i as f32 * step).min(max));
        let img = b.rig.frame(&mut a);
        b.save("servers", i, &img);
    }
    b.done("servers", n, 1.0);

    eprintln!("tabs");
    for (tab, name) in [(Tab::Tools, "tools"), (Tab::Settings, "settings")] {
        let mut a = fresh();
        a.select_tab(tab);
        b.still(&mut a, name);
    }

    eprintln!("menu morphs over each tab");
    for (tab, name) in [(Tab::Connect, "connect"), (Tab::Servers, "servers"), (Tab::Tools, "tools"), (Tab::Settings, "settings")] {
        let mut a = fresh();
        a.select_tab(tab);
        settle(&mut a);
        tap(&mut a, rect("more"));
        b.capture(&mut a, &format!("menu_open_{name}"), 16, 30.0, 1.0 / 30.0);
        settle(&mut a);
        a.tap(Vec2::new(200.0, 600.0));
        b.capture(&mut a, &format!("menu_close_{name}"), 10, 30.0, 1.0 / 30.0);
    }

    // manifest (hand-written JSON: no serde needed)
    let mut m = String::new();
    let _ = write!(m, "{{\n  \"w\": {W}, \"h\": {H}, \"scale\": {S},\n  \"seqs\": {{\n");
    for (i, (name, n, fps)) in b.seqs.iter().enumerate() {
        let _ = write!(m, "    \"{name}\": {{\"n\": {n}, \"fps\": {fps:.3}}}{}\n", if i + 1 < b.seqs.len() { "," } else { "" });
    }
    let _ = write!(m, "  }},\n  \"servers\": {{\"step_pt\": {step}, \"max_scroll_pt\": {max}}},\n  \"hits\": {{\n");
    for (i, (name, r)) in rects.iter().enumerate() {
        let _ = write!(m, "    \"{name}\": [{}, {}, {}, {}]{}\n", r[0], r[1], r[2], r[3], if i + 1 < rects.len() { "," } else { "" });
    }
    // text the player draws live over baked frames (design points, LTR)
    let _ = write!(m, "  }},\n  \"live\": {{\n    \"timer\": {{\"x\": 0, \"y\": 474, \"w\": 402, \"size\": 20, \"align\": \"center\", \"color\": \"#34C759\", \"bold\": true}},\n    \"download\": {{\"x\": 24, \"y\": 674, \"w\": 161, \"size\": 20, \"align\": \"left\", \"color\": \"#F5F5F7\", \"bold\": true}},\n    \"upload\": {{\"x\": 217, \"y\": 674, \"w\": 161, \"size\": 20, \"align\": \"left\", \"color\": \"#F5F5F7\", \"bold\": true}}\n  }}\n}}\n");
    std::fs::write(Path::new(&out).join("manifest.json"), m).unwrap();
    let frames: usize = b.seqs.iter().map(|s| s.1).sum();
    eprintln!("done: {frames} frames, {:.1} MB, {:.0} s", b.bytes as f64 / 1e6, t0.elapsed().as_secs_f32());
}
