//! Headless renderer: PNG snapshots of every state, and frame sequences for video.
//!   cargo run --release --bin render -- out_dir            (snapshots)
//!   cargo run --release --bin render -- out_dir frames     (+ PNG sequences for ffmpeg)
use aras::app::{App, Tab, H, W};
use aras::gpu::Headless;
use aras::text::Text;
use liquid_rust::Vec2;
use tiny_skia::Pixmap;

const S: f32 = 4.0;

struct Rig { gpu: Headless, text: Text, content: Pixmap, overlay: Pixmap }

impl Rig {
    fn new() -> Self {
        let size = ((W * S) as u32, (H * S) as u32);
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

fn settle(app: &mut App) { while app.update(1.0 / 120.0) {} }
fn p(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(args.get(1).map_or("out", String::as_str));
    let frames = args.iter().any(|a| a == "frames");
    std::fs::create_dir_all(&out).unwrap();
    let mut rig = Rig::new();
    let save = |img: image::RgbaImage, name: &str| { img.save(out.join(name)).unwrap(); eprintln!("wrote {name}"); };

    for dark in [false, true] {
        let tag = if dark { "dark" } else { "light" };
        let mut app = App::new(dark);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-1-configs.png"));
        app.set_scroll(300.0);
        for _ in 0..3 { app.update(1.0 / 120.0); }
        save(rig.frame(&mut app), &format!("{tag}-2a-scrolling-header-hidden.png"));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-2-configs-scrolled.png"));
        app.set_scroll(0.0);
        settle(&mut app);
        // slide to connect
        app.slider_down(p(70.0, 814.0));
        for i in 0..=10 { app.slider_move(p(70.0 + 26.0 * i as f32, 814.0)); }
        app.slider_up();
        for _ in 0..40 { app.update(1.0 / 60.0); }
        save(rig.frame(&mut app), &format!("{tag}-3-connecting.png"));
        for _ in 0..200 { app.update(1.0 / 60.0); }
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-4-connected.png"));
        app.tap(p(326.0, 64.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-5-menu-add.png"));
        app.tap(p(100.0, 700.0));
        settle(&mut app);
        app.tap(p(369.0, 64.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-6-menu-more.png"));
        app.tap(p(100.0, 700.0));
        settle(&mut app);
        app.tap(p(170.0, 113.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-7-group.png"));
        app.tap(p(30.0, 64.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-8-drawer.png"));
        for (i, t) in [Tab::PerApp, Tab::Routing, Tab::Logs, Tab::Settings, Tab::About].into_iter().enumerate() {
            app.select_tab(t);
            settle(&mut app);
            save(rig.frame(&mut app), &format!("{tag}-{}-{:?}.png", 9 + i, t));
            if t == Tab::Settings {
                app.set_scroll(700.0);
                settle(&mut app);
                save(rig.frame(&mut app), &format!("{tag}-14-settings-scrolled.png"));
                app.set_scroll(1400.0);
                settle(&mut app);
                save(rig.frame(&mut app), &format!("{tag}-15-settings-end.png"));
            }
        }
        // glass off: flat fallbacks
        app.fx.bar = false; app.fx.more = false; app.fx.menu = false;
        app.select_tab(Tab::Configs);
        app.sync_glass_pub();
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-16-flat.png"));
        app.fx.fps = true; app.fps_text = "60 fps  4.1 ms".into();
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-17-fps.png"));
    }

    if args.iter().any(|a| a == "up") {
        // upscaler comparison: render at 1.5 px/pt, output at S px/pt (labels at full size)
        let lo = 1.5f32;
        let (iw, ih) = ((W * lo) as u32, (H * lo) as u32);
        let (ow, oh) = ((W * S) as u32, (H * S) as u32);
        {
            // baseline: what "Upscale: Off" looks like on the phone (everything at low res, stretched by the compositor)
            let mut g = Headless::new((iw, ih), lo);
            let mut text = Text::new();
            let mut content = Pixmap::new(iw, ih).unwrap();
            let mut overlay = Pixmap::new(iw, ih).unwrap();
            let mut app = App::new(false);
            app.select_tab(Tab::Configs); app.set_scroll(260.0); settle(&mut app); app.take_content_dirty();
            app.draw_content(&mut content, &mut text, lo);
            g.gpu.upload_content(&content);
            app.draw_labels(&mut overlay, &mut text, lo);
            g.gpu.upload_overlay(&overlay);
            g.render(&app.scene, true);
            let img = g.read();
            let big = image::imageops::resize(&img, ow, oh, image::imageops::FilterType::Triangle);
            save(big, "up-bilinear.png");
        }
        for (name, mode) in [("fsr", Some(0.7f32)), ("off", None)] {
            let mut g = match mode { Some(m) => Headless::new_up((iw, ih), (ow, oh), lo, Some(m)), None => Headless::new((ow, oh), S) };
            let (cs, ls) = if mode.is_some() { (lo, S) } else { (S, S) };
            let mut text = Text::new();
            let mut content = Pixmap::new(if mode.is_some() { iw } else { ow }, if mode.is_some() { ih } else { oh }).unwrap();
            let mut overlay = Pixmap::new(ow, oh).unwrap();
            let mut app = App::new(false);
            app.select_tab(Tab::Configs);
            app.set_scroll(260.0);
            settle(&mut app);
            app.take_content_dirty();
            app.draw_content(&mut content, &mut text, cs);
            g.gpu.upload_content(&content);
            app.draw_labels(&mut overlay, &mut text, ls);
            g.gpu.upload_overlay(&overlay);
            g.render(&app.scene, true);
            save(g.read(), &format!("up-{name}.png"));
        }
    }

    if frames {
        // connect flow, dark
        let mut app = App::new(true);
        settle(&mut app);
        let dir = out.join("seq-connect");
        std::fs::create_dir_all(&dir).unwrap();
        let mut n = 0;
        for i in 0..260 {
            if i == 20 { app.slider_down(p(70.0, 814.0)); app.slider_move(p(330.0, 814.0)); app.slider_up(); }
            if i == 180 { app.tap(p(200.0, 814.0)); }
            app.update(1.0 / 60.0);
            rig.frame(&mut app).save(dir.join(format!("{n:04}.png"))).unwrap();
            n += 1;
        }
    }
}
