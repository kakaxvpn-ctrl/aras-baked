//! Upscaler comparison through the real GPU passes: the same states as the dataset, drawn at 1.5 px/pt and upscaled
//! x2 by each mode to the size of the 3.0 px/pt ground truth.
//!   cargo run --release --bin upeval -- out_dir first count        (writes out_dir/m<mode>/NNNN.png, 0 FSR, 1 edge, 2 AI)
use aras_demo::app::{H, W};
use aras_demo::gpu::Headless;
use aras_demo::sampler::{random_state, rng_for};
use aras_demo::text::Text;
use tiny_skia::Pixmap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).map_or("up", String::as_str));
    let first: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(1500);
    let count: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(10);
    let modes: Vec<u32> = args.get(4).map_or(vec![0, 1, 2], |m| m.split(',').filter_map(|v| v.parse().ok()).collect());
    let (lo_s, hi_s) = (1.5f32, 3.0f32);
    let lo = ((W * lo_s).round() as u32, (H * lo_s).round() as u32);
    let hi = ((W * hi_s).round() as u32, (H * hi_s).round() as u32);
    for &m in &modes { std::fs::create_dir_all(out.join(format!("m{m}"))).unwrap(); }
    let mut rigs: Vec<(u32, Headless)> = modes.iter().map(|&m| (m, Headless::new_up(lo, hi, lo_s, Some((m, 0.5))))).collect();
    let mut text = Text::new();
    let mut content = Pixmap::new(lo.0, lo.1).unwrap();
    let overlay = Pixmap::new(hi.0, hi.1).unwrap();
    for i in first..first + count {
        let mut app = random_state(&mut rng_for(i));
        app.invalidate_content();
        app.take_content_dirty();
        app.draw_content(&mut content, &mut text, lo_s);
        for (m, g) in rigs.iter_mut() {
            g.gpu.upload_content(&content);
            g.gpu.upload_overlay(&overlay);
            g.render(&app.scene, true);
            image::DynamicImage::ImageRgba8(g.read()).to_rgb8().save(out.join(format!("m{m}/{i:04}.png"))).unwrap();
        }
        eprintln!("{i}");
    }
}
