//! Headless renderer: PNG snapshots of every state, and frame sequences for video.
//!   cargo run --release --bin render -- out_dir            (snapshots)
//!   cargo run --release --bin render -- out_dir frames     (+ PNG sequences for ffmpeg)
use aras_demo::app::{App, Tab, H, W};
use aras_demo::gpu::Headless;
use aras_demo::text::Text;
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
        save(rig.frame(&mut app), &format!("{tag}-1-connect-off.png"));

        // connect: tap the primary button, run past the fake handshake
        app.tap(p(201.0, 745.0));
        for _ in 0..70 { app.update(1.0 / 60.0); }
        save(rig.frame(&mut app), &format!("{tag}-2-connecting.png"));
        for _ in 0..180 { app.update(1.0 / 60.0); }
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-3-connected.png"));

        // servers, scrolled so rows pass under the glass
        app.select_tab(Tab::Servers);
        app.set_scroll(260.0);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-5-servers-scrolled.png"));
        app.set_scroll(0.0);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-5a-servers.png"));
        app.tap(p(364.0, 89.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-5b-servers-menu.png"));
        app.tap(p(300.0, 600.0));
        settle(&mut app);
        app.select_tab(Tab::Settings);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-6-settings.png"));
        app.set_scroll(400.0);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-7-settings-scrolled.png"));

        app.fx.edge = false; app.fx.glow = false; app.select_tab(Tab::Servers); app.set_scroll(260.0); settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-15-no-edge.png"));
        app.fx.edge = true; app.fx.glow = true; app.select_tab(Tab::Settings); app.invalidate_content(); settle(&mut app);
        app.fx.fps = true; app.fps_text = "60 fps  4.1 ms".into(); app.select_tab(Tab::Servers); settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-16-fps.png"));
        app.fx.fps = false; app.select_tab(Tab::Settings); settle(&mut app);
        // liquid glass test section + the bubble tab indicator
        app.set_scroll(700.0);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-8-fx-section.png"));
        app.fx.bubble = true; app.sync_glass_pub();
        app.set_scroll(0.0);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-9-bubble-settings.png"));
        app.select_tab(Tab::Connect);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-10-bubble-connect.png"));
        app.select_tab(Tab::Servers);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-11-bubble-servers.png"));
        // everything glass off: flat M3
        app.fx.bar = false; app.fx.connect = false; app.fx.search = false; app.fx.more = false; app.fx.menu = false; app.fx.bubble = false;
        app.sync_glass_pub();
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-12-flat-servers.png"));
        app.tap(p(364.0, 89.0));
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-13-flat-menu.png"));
        app.tap(p(300.0, 700.0));
        app.select_tab(Tab::Connect);
        settle(&mut app);
        save(rig.frame(&mut app), &format!("{tag}-14-flat-connect.png"));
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
            app.select_tab(Tab::Servers); app.set_scroll(260.0); settle(&mut app); app.take_content_dirty();
            app.draw_content(&mut content, &mut text, lo);
            g.gpu.upload_content(&content);
            app.draw_labels(&mut overlay, &mut text, lo);
            g.gpu.upload_overlay(&overlay);
            g.render(&app.scene, true);
            let img = g.read();
            let big = image::imageops::resize(&img, ow, oh, image::imageops::FilterType::Triangle);
            save(big, "up-bilinear.png");
        }
        for (name, mode) in [("fsr", Some((0u32, 0.7f32))), ("edge", Some((1, 0.7))), ("ai", Some((2, 0.0))), ("off", None)] {
            let mut g = match mode { Some(m) => Headless::new_up((iw, ih), (ow, oh), lo, Some(m)), None => Headless::new((ow, oh), S) };
            let (cs, ls) = if mode.is_some() { (lo, S) } else { (S, S) };
            let mut text = Text::new();
            let mut content = Pixmap::new(if mode.is_some() { iw } else { ow }, if mode.is_some() { ih } else { oh }).unwrap();
            let mut overlay = Pixmap::new(ow, oh).unwrap();
            let mut app = App::new(false);
            app.select_tab(Tab::Servers);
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
            if i == 20 { app.tap(p(201.0, 745.0)); }
            if i == 180 { app.tap(p(201.0, 745.0)); }
            app.update(1.0 / 60.0);
            rig.frame(&mut app).save(dir.join(format!("{n:04}.png"))).unwrap();
            n += 1;
        }
    }
}
