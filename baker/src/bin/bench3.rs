use aras_demo::{app::*, text::Text};
use std::time::Instant;
use tiny_skia::Pixmap;
fn main() {
    let mut text = Text::new();
    for scale in [1.5f32, 3.58] {
        let (w, h) = ((402.0 * scale) as u32, (874.0 * scale) as u32);
        for tab in [Tab::Servers, Tab::Settings] {
            let mut app = App::new(false);
            app.select_tab(tab);
            for _ in 0..200 { app.update(0.016); }
            let mut content = Pixmap::new(w, h).unwrap();
            let mut overlay = Pixmap::new(w, h).unwrap();
            app.draw_content(&mut content, &mut text, scale);
            app.draw_labels(&mut overlay, &mut text, scale);
            let (mut tc, mut tl, mut ts, mut tu, mut labels) = (0.0, 0.0, 0.0, 0.0, 0);
            if std::env::var("NOTOP").is_ok() { app.fx.edge = false; app.fx.glow = false; app.invalidate_content(); }
            let mut last = app.overlay_stamp();
            let n = 120;
            for i in 0..n {
                app.scroll_by(if (i / 40) % 2 == 0 { 9.0 } else { -9.0 });
                let t = Instant::now(); app.update(0.008); tu += t.elapsed().as_secs_f64();
                let t = Instant::now(); app.take_content_dirty(); app.draw_content(&mut content, &mut text, scale); tc += t.elapsed().as_secs_f64();
                let t = Instant::now(); let st = app.overlay_stamp(); ts += t.elapsed().as_secs_f64();
                if st != last { last = st; labels += 1; let t = Instant::now(); overlay.fill(tiny_skia::Color::TRANSPARENT); app.draw_labels(&mut overlay, &mut text, scale); tl += t.elapsed().as_secs_f64(); }
            }
            let ms = |x: f64| x * 1000.0 / n as f64;
            println!("scale {scale:.2} {tab:?} scroll frame: update {:.2} content {:.2} stamp {:.3} labels {:.2} ms/frame (labels redrawn {labels}/{n})", ms(tu), ms(tc), ms(ts), ms(tl));
        }
    }
}
