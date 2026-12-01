use aras_demo::{canvas::Canvas, text::Text};
use std::time::Instant;
use tiny_skia::Pixmap;
fn t<F: FnMut()>(name: &str, mut f: F) { f(); let n = 10; let s = Instant::now(); for _ in 0..n { f(); } println!("{name}: {:.1} ms", s.elapsed().as_secs_f64() * 1000.0 / n as f64); }
fn main() {
    let sc = 3.58f32; let (w, h) = ((402.0 * sc) as u32, (874.0 * sc) as u32);
    let mut pm = Pixmap::new(w, h).unwrap();
    let mut text = Text::new();
    t("vgrad full", || { let mut cv = Canvas { pm: &mut pm, s: sc, mirror: true }; cv.rr_vgrad(0.0, 0.0, 402.0, 874.0, 0.0, [249, 249, 255, 255], [249, 249, 255, 255]); });
    t("glow r240", || { let mut cv = Canvas { pm: &mut pm, s: sc, mirror: true }; cv.glow(40.0, 820.0, 240.0, [60, 90, 200, 80]); });
    t("rr card 360x300", || { let mut cv = Canvas { pm: &mut pm, s: sc, mirror: true }; cv.rr(21.0, 100.0, 360.0, 300.0, 28.0, [236, 237, 246, 255]); });
    let layer = Pixmap::new(w, h).unwrap();
    t("blend fullscreen layer", || pm.draw_pixmap(0, 0, layer.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None));
    t("flag x12", || { for i in 0..12 { aras_demo::icons::draw_flag_px(&mut pm, "DE", 100.0 + (i as f32) * 5.0, 600.0, 140.0); } });
    t("icon x12", || { for i in 0..12 { aras_demo::icons::draw_px(&mut pm, "power-outline", 100.0 + (i as f32) * 5.0, 600.0, 70.0, [10, 20, 30, 255]); } });
    t("rr alpha big", || { let mut cv = Canvas { pm: &mut pm, s: sc, mirror: true }; cv.rr(100.0, 100.0, 200.0, 200.0, 60.0, [60, 90, 200, 120]); });
    t("pixmap fill", || pm.fill(tiny_skia::Color::from_rgba8(249, 249, 255, 255)));
    t("text x10", || { let mut cv = Canvas { pm: &mut pm, s: sc, mirror: true }; for i in 0..10 { text.draw(cv.pm, cv.s, "Germany · Frankfurt", 80.0, 100.0 + i as f32 * 30.0, 200.0, 17.0, 600, [20, 20, 30, 255], aras_demo::text::Align::Left); } });
}
