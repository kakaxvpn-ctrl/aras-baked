//! Training pairs for the UI upscaler: the same random app state rendered at 1.5 px/pt (what "Low" draws) and at
//! 3.0 px/pt (the ground truth), content + glass only (labels are drawn at native size and never upscaled).
//!   cargo run --release --bin dataset -- out_dir first_index count
use aras_demo::app::{App, H, W};
use aras_demo::sampler::{random_state, rng_for};
use aras_demo::gpu::Headless;
use aras_demo::text::Text;
use tiny_skia::Pixmap;

const LO: f32 = 1.5;
const HI: f32 = 3.0;

struct Rig { gpu: Headless, text: Text, content: Pixmap, overlay: Pixmap, s: f32 }
impl Rig {
    fn new(s: f32) -> Self {
        let size = ((W * s).round() as u32, (H * s).round() as u32);
        Self { gpu: Headless::new(size, s), text: Text::new(), content: Pixmap::new(size.0, size.1).unwrap(), overlay: Pixmap::new(size.0, size.1).unwrap(), s }
    }
    fn frame(&mut self, app: &mut App) -> image::RgbaImage {
        app.invalidate_content();
        app.take_content_dirty();
        app.draw_content(&mut self.content, &mut self.text, self.s);
        self.gpu.gpu.upload_content(&self.content);
        self.overlay.fill(tiny_skia::Color::TRANSPARENT);
        self.gpu.gpu.upload_overlay(&self.overlay);
        self.gpu.render(&app.scene, true);
        self.gpu.read()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).map_or("data", String::as_str));
    let first: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(0);
    let count: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(10);
    std::fs::create_dir_all(out.join("lo")).unwrap();
    std::fs::create_dir_all(out.join("hi")).unwrap();
    let (mut lo, mut hi) = (Rig::new(LO), Rig::new(HI));
    let t0 = std::time::Instant::now();
    for i in first..first + count {
        let mut app = random_state(&mut rng_for(i));
        let a = lo.frame(&mut app);
        let b = hi.frame(&mut app);
        image::DynamicImage::ImageRgba8(a).to_rgb8().save(out.join(format!("lo/{i:04}.png"))).unwrap();
        image::DynamicImage::ImageRgba8(b).to_rgb8().save(out.join(format!("hi/{i:04}.png"))).unwrap();
        eprintln!("{i} ({:.0}s)", t0.elapsed().as_secs_f32());
    }
}
