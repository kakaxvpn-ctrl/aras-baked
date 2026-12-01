use aras_demo::{app::*, text::Text};
use std::time::Instant;
use tiny_skia::Pixmap;
fn main() {
    let mut text = Text::new();
    for scale in [1.5f32, 2.69, 3.58] {
        let (w, h) = ((402.0 * scale) as u32, (874.0 * scale) as u32);
        for tab in [Tab::Connect, Tab::Servers, Tab::Settings] {
            let mut app = App::new(false);
            app.select_tab(tab);
            for _ in 0..200 { app.update(0.016); }
            let mut content = Pixmap::new(w, h).unwrap();
            let mut overlay = Pixmap::new(w, h).unwrap();
            app.draw_content(&mut content, &mut text, scale);
            app.draw_labels(&mut overlay, &mut text, scale);
            let n = 20;
            let t = Instant::now();
            for _ in 0..n { app.draw_content(&mut content, &mut text, scale); }
            let c = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
            let t = Instant::now();
            for _ in 0..n { overlay.fill(tiny_skia::Color::TRANSPARENT); app.draw_labels(&mut overlay, &mut text, scale); }
            let l = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
            app.fx.edge = false; app.fx.glow = false; app.invalidate_content();
            let t = Instant::now();
            for _ in 0..n { app.draw_content(&mut content, &mut text, scale); }
            let c2 = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
            println!("  no edge/glow: {c2:.1} ms");
            println!("scale {scale:.2} {tab:?}: content {c:.1} ms, labels {l:.1} ms");
        }
    }
}
