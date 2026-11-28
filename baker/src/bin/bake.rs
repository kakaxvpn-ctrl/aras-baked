//! The "baker": renders the whole app with liquid-rust once, offline, into frame sequences that a phone
//! can play back with no GPU shader (see android/).
//!
//!   cargo run --release --bin bake -- <out> [variant ...]
//!
//! Output: `<out>/frames/<variant>/<seq>/NNNN.jpg`, `<out>/frames/<variant>/sprites/*.png` and `<out>/manifest.json`.
//!
//! A *variant* is one look of the whole app: `dark`, `dark_rt`, `light`, `light_rt` (`_rt` = Reduce Transparency).
//! Switching theme or Reduce Transparency in the player swaps variants (with a cross-fade). Everything else that
//! can change on screen without changing the glass (the selected server, the Tools toggles, Reduce Motion) is a
//! *sprite*: a small transparent PNG the player draws on top of the frames.
//!
//! Knobs (environment): BAKE_SCALE (pixels per point, default 2.0), BAKE_QUALITY (JPEG 1-100, default 90),
//! BAKE_FPS (frames per second of transitions, default 60), BAKE_STEP (scroll step of the Servers list in
//! points, default 1).
use aras_demo::app::{Act, App, Tab, H, MENU_ITEM, MENU_ITEMS, MENU_LEFT, MENU_W, W};
use aras_demo::gpu::Headless;
use aras_demo::text::Text;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use liquid_rust::Vec2;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use tiny_skia::{IntRect, Pixmap};

/// (name, dark, reduce transparency)
const VARIANTS: [(&str, bool, bool); 4] = [("dark", true, false), ("dark_rt", true, true), ("light", false, false), ("light_rt", false, true)];

#[derive(Clone, Copy)]
struct Cfg { s: f32, q: u8, fps: f32, step: f32 }

fn env_f32(name: &str, default: f32) -> f32 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).filter(|v: &f32| *v > 0.0).unwrap_or(default)
}

impl Cfg {
    fn from_env() -> Self {
        Self { s: env_f32("BAKE_SCALE", 2.0), q: env_f32("BAKE_QUALITY", 90.0).clamp(1.0, 100.0) as u8, fps: env_f32("BAKE_FPS", 60.0), step: env_f32("BAKE_STEP", 1.0) }
    }
    /// Frames for `secs` seconds of motion.
    fn frames(&self, secs: f32) -> usize { ((secs * self.fps).round() as usize).max(2) }
}

struct Rig { gpu: Headless, text: Text, content: Pixmap, overlay: Pixmap, s: f32, size: (u32, u32) }

impl Rig {
    fn new(s: f32) -> Self {
        let size = ((W * s).round() as u32, (H * s).round() as u32);
        Self { gpu: Headless::new(size, s), text: Text::new(), content: Pixmap::new(size.0, size.1).unwrap(), overlay: Pixmap::new(size.0, size.1).unwrap(), s, size }
    }
    fn frame(&mut self, app: &mut App) -> image::RgbaImage {
        let dirty = app.take_content_dirty();
        if dirty {
            app.draw_content(&mut self.content, &mut self.text, self.s);
            self.gpu.gpu.upload_content(&self.content);
        }
        self.overlay.fill(tiny_skia::Color::TRANSPARENT);
        app.draw_labels(&mut self.overlay, &mut self.text, self.s);
        self.gpu.gpu.upload_overlay(&self.overlay);
        self.gpu.render(&app.scene, dirty);
        self.gpu.read()
    }

    /// Draws `new` and `base` on transparent pixmaps and writes the `r` rectangle (points) of the *difference* as a PNG:
    /// only pixels that change are kept, so the sprite never hides the glass lighting underneath it.
    fn sprite(&mut self, path: &Path, r: [f32; 4], base: impl FnOnce(&mut Pixmap, &mut Text, f32), new: impl FnOnce(&mut Pixmap, &mut Text, f32)) {
        let mut a = Pixmap::new(self.size.0, self.size.1).unwrap();
        let mut b = Pixmap::new(self.size.0, self.size.1).unwrap();
        base(&mut a, &mut self.text, self.s);
        new(&mut b, &mut self.text, self.s);
        let w = self.size.0 as usize;
        let (da, db) = (a.data().to_vec(), b.data_mut());
        for i in 0..w * self.size.1 as usize {
            if da[i * 4..i * 4 + 4] == db[i * 4..i * 4 + 4] { db[i * 4..i * 4 + 4].fill(0); }
        }
        let px = |v: f32| (v * self.s).round();
        let rect = IntRect::from_xywh(px(r[0]) as i32, px(r[1]) as i32, px(r[2]) as u32, px(r[3]) as u32).expect("sprite rect");
        b.clone_rect(rect).expect("sprite crop").save_png(path).expect("write sprite");
    }
}

#[derive(Clone, Copy)]
struct Variant { name: &'static str, dark: bool, rt: bool }

struct Baker {
    cfg: Cfg,
    rig: Rig,
    out: PathBuf,
    variant: &'static str,
    seqs: Vec<(String, usize, f32)>,
    recorded: bool,
    bytes: u64,
    frames: usize,
}

impl Baker {
    fn dir(&self) -> PathBuf { self.out.join("frames").join(self.variant) }

    fn save(&mut self, seq: &str, i: usize, img: &image::RgbaImage) {
        let dir = self.dir().join(seq);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = img.dimensions();
        let rgb: Vec<u8> = img.as_raw().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        let mut buf = Vec::new();
        let mut enc = Encoder::new(&mut buf, self.cfg.q);
        enc.set_sampling_factor(SamplingFactor::F_1_1); // full-resolution colour: no fringes on coloured text and rings
        enc.set_optimized_huffman_tables(true);
        enc.encode(&rgb, w as u16, h as u16, ColorType::Rgb).unwrap();
        self.bytes += buf.len() as u64;
        self.frames += 1;
        std::fs::write(dir.join(format!("{i:04}.jpg")), buf).unwrap();
    }

    fn done(&mut self, seq: &str, n: usize, fps: f32) {
        eprintln!("  {}/{seq}: {n} frames @ {fps:.1} fps", self.variant);
        if !self.recorded { self.seqs.push((seq.to_string(), n, fps)); }
    }

    /// Advance `dt` seconds in 1/240 s sub-steps (springs stay accurate).
    fn step(app: &mut App, dt: f32) {
        let n = (dt / (1.0 / 240.0)).ceil().max(1.0) as u32;
        for _ in 0..n { app.update(dt / n as f32); }
    }

    fn capture(&mut self, app: &mut App, seq: &str, n: usize, fps: f32) {
        for i in 0..n {
            Self::step(app, 1.0 / fps);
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

fn fresh(v: Variant) -> App {
    let mut a = App::new(v.dark);
    a.scene.appearance.reduce_transparency = v.rt;
    a.bake = true;
    a.auto_connect = false;
    settle(&mut a);
    a
}
fn settle(a: &mut App) { while a.update(1.0 / 120.0) {} }
fn tap(a: &mut App, r: [f32; 4]) { a.tap(Vec2::new(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)); }

/// A connected tunnel, at rest.
fn connected(v: Variant, rect: &dyn Fn(&str) -> [f32; 4]) -> App {
    let mut a = fresh(v);
    tap(&mut a, rect("connect"));
    for _ in 0..60 { a.update(1.0 / 60.0); }
    a.set_connected();
    settle(&mut a);
    a
}

fn bake_variant(b: &mut Baker, v: Variant, rect: &dyn Fn(&str) -> [f32; 4]) {
    b.variant = v.name;
    let _ = std::fs::remove_dir_all(b.dir());
    let cfg = b.cfg;
    let (fps, step) = (cfg.fps, cfg.step);
    eprintln!("variant {} (dark {}, reduce transparency {})", v.name, v.dark, v.rt);

    eprintln!("connect flow");
    let mut a = fresh(v);
    b.still(&mut a, "off");
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "connect_start", cfg.frames(0.5), fps);
    // one full ring period (1/0.7 s) is an exact loop
    let period = 1.0 / 0.7;
    let n = cfg.frames(period);
    let loop_fps = n as f32 / period;
    for i in 0..n {
        Baker::step(&mut a, period / n as f32);
        let img = b.rig.frame(&mut a);
        b.save("connecting", i, &img);
    }
    b.done("connecting", n, loop_fps);
    a.set_connected();
    b.capture(&mut a, "to_on", cfg.frames(0.8), fps);
    b.still(&mut a, "on");
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "to_off", cfg.frames(0.8), fps);
    let mut a = fresh(v);
    tap(&mut a, rect("connect"));
    for _ in 0..60 { a.update(1.0 / 60.0); }
    tap(&mut a, rect("connect"));
    b.capture(&mut a, "cancel", cfg.frames(0.5), fps);

    eprintln!("servers: scroll-scrubbed (the player draws the selected row)");
    let mut a = fresh(v);
    a.hide_selection = true;
    a.select_tab(Tab::Servers);
    settle(&mut a);
    let max = a.max_scroll();
    let n = (max / step).ceil() as usize + 1;
    for i in 0..n {
        a.set_scroll((i as f32 * step).min(max));
        let img = b.rig.frame(&mut a);
        b.save("servers", i, &img);
    }
    b.done("servers", n, 1.0);

    eprintln!("tabs");
    for (tab, name) in [(Tab::Tools, "tools"), (Tab::Settings, "settings")] {
        let mut a = fresh(v);
        a.select_tab(tab);
        b.still(&mut a, name);
    }

    eprintln!("menu morphs");
    let open = cfg.frames(0.54);
    let close = cfg.frames(0.34);
    for (name, tab, on, hide) in [
        ("connect", Tab::Connect, false, false),
        ("connect_on", Tab::Connect, true, false),
        ("servers", Tab::Servers, false, true),
        ("tools", Tab::Tools, false, false),
        ("settings", Tab::Settings, false, false),
    ] {
        let mut a = if on { connected(v, rect) } else { fresh(v) };
        a.hide_selection = hide;
        a.select_tab(tab);
        settle(&mut a);
        tap(&mut a, rect("more"));
        b.capture(&mut a, &format!("menu_open_{name}"), open, fps);
        settle(&mut a);
        a.tap(Vec2::new(200.0, 600.0));
        b.capture(&mut a, &format!("menu_close_{name}"), close, fps);
    }

    eprintln!("sprites");
    bake_sprites(b, v);
    b.recorded = true;
}

/// Rows of `tab` at scroll 0: (action, top y, height) in points.
fn rows(v: Variant, tab: Tab) -> Vec<(Act, f32, f32)> {
    let mut a = fresh(v);
    a.select_tab(tab);
    a.row_hits()
}

fn bake_sprites(b: &mut Baker, v: Variant) {
    let dir = b.dir().join("sprites");
    std::fs::create_dir_all(&dir).unwrap();
    // Connect card: the frames have server 0 baked in
    let card = [16.0, 520.0, 370.0, 76.0];
    let base = fresh(v);
    for i in 0..12 {
        let a = fresh(v);
        b.rig.sprite(&dir.join(format!("card_{i}.png")), card, |pm, t, s| base.draw_card_sprite(pm, t, s, 0), |pm, t, s| a.draw_card_sprite(pm, t, s, i));
    }
    // the selected row of the Servers list: the frames are baked with the selection hidden
    for (act, y, h) in rows(v, Tab::Servers) {
        let Act::Select(i) = act else { continue };
        let mk = |sel: bool| {
            let mut a = fresh(v);
            a.select_tab(Tab::Servers);
            a.hide_selection = !sel;
            a.selected = i;
            a.scroll = (y - 200.0).max(0.0); // keeps the row on the pixmap; the crop follows it
            a
        };
        let (a0, a1) = (mk(false), mk(true));
        let top = y - a1.scroll;
        b.rig.sprite(&dir.join(format!("row_{i}.png")), [16.0, top, 370.0, h], |pm, t, s| a0.draw_lists_sprite(pm, t, s), |pm, t, s| a1.draw_lists_sprite(pm, t, s));
    }
    // Tools rows, off and on, against the baked default
    let default = fresh(v).tools_on;
    for (act, y, h) in rows(v, Tab::Tools) {
        let Act::Tool(k) = act else { continue };
        let mk = |on: bool| {
            let mut a = fresh(v);
            a.select_tab(Tab::Tools);
            a.tools_on[k] = on;
            a
        };
        let base = mk(default[k]);
        for on in [false, true] {
            let a = mk(on);
            b.rig.sprite(&dir.join(format!("tool_{k}_{}.png", if on { "on" } else { "off" })), [16.0, y, 370.0, h], |pm, t, s| base.draw_lists_sprite(pm, t, s), |pm, t, s| a.draw_lists_sprite(pm, t, s));
        }
    }
    // Reduce Motion row, off and on (baked: off)
    if let Some((_, y, h)) = rows(v, Tab::Settings).into_iter().find(|r| r.0 == Act::ReduceMotion) {
        let mk = |on: bool| {
            let mut a = fresh(v);
            a.select_tab(Tab::Settings);
            a.scene.appearance.reduce_motion = on;
            a
        };
        let base = mk(false);
        for on in [false, true] {
            let a = mk(on);
            b.rig.sprite(&dir.join(format!("rm_{}.png", if on { "on" } else { "off" })), [16.0, y, 370.0, h], |pm, t, s| base.draw_lists_sprite(pm, t, s), |pm, t, s| a.draw_lists_sprite(pm, t, s));
        }
    }
}

fn write_manifest(b: &Baker, rects: &[(&'static str, [f32; 4])]) {
    let cfg = b.cfg;
    let mut m = String::new();
    let _ = write!(m, "{{\n  \"w\": {W}, \"h\": {H}, \"scale\": {},\n  \"variants\": [", cfg.s);
    for (i, (name, _, _)) in VARIANTS.iter().enumerate() {
        let _ = write!(m, "\"{name}\"{}", if i + 1 < VARIANTS.len() { ", " } else { "" });
    }
    let _ = write!(m, "],\n  \"seqs\": {{\n");
    for (i, (name, n, fps)) in b.seqs.iter().enumerate() {
        let _ = write!(m, "    \"{name}\": {{\"n\": {n}, \"fps\": {fps:.3}}}{}\n", if i + 1 < b.seqs.len() { "," } else { "" });
    }
    let max = {
        let mut a = fresh(Variant { name: "dark", dark: true, rt: false });
        a.select_tab(Tab::Servers);
        settle(&mut a);
        a.max_scroll()
    };
    let _ = write!(m, "  }},\n  \"servers\": {{\"step_pt\": {}, \"max_scroll_pt\": {max}}},\n  \"menu_left\": {MENU_LEFT},\n  \"hits\": {{\n", cfg.step);
    for (i, (name, r)) in rects.iter().enumerate() {
        let _ = write!(m, "    \"{name}\": [{}, {}, {}, {}]{}\n", r[0], r[1], r[2], r[3], if i + 1 < rects.len() { "," } else { "" });
    }
    // rows of each tab at scroll 0 (design points): what a tap on a list does
    let v = Variant { name: "dark", dark: true, rt: false };
    let _ = write!(m, "  }},\n  \"rows\": {{\n");
    for (ti, (key, tab)) in [("servers", Tab::Servers), ("tools", Tab::Tools), ("settings", Tab::Settings)].into_iter().enumerate() {
        let list = rows(v, tab);
        let _ = write!(m, "    \"{key}\": [");
        for (i, (act, y, h)) in list.iter().enumerate() {
            let _ = write!(m, "[\"{}\", {y}, {h}]{}", act.name(), if i + 1 < list.len() { ", " } else { "" });
        }
        let _ = write!(m, "]{}\n", if ti < 2 { "," } else { "" });
    }
    let items = MENU_ITEMS.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(", ");
    let more = rects.iter().find(|r| r.0 == "more").unwrap().1;
    let _ = write!(
        m,
        "  }},\n  \"menu\": {{\"x\": {MENU_LEFT}, \"y\": {}, \"w\": {MENU_W}, \"item_h\": {MENU_ITEM}, \"pad\": 8, \"items\": [{items}]}},\n  \"list_clip\": [118, 716],\n",
        more[1] + more[3] + 8.0
    );
    // text the player draws live over baked frames (design points, LTR); stats follow the theme's ink
    let _ = write!(
        m,
        "  \"ink\": {{\"dark\": \"#F5F5F7\", \"light\": \"#121216\"}},\n  \"live\": {{\n    \"timer\": {{\"x\": 0, \"y\": 474, \"w\": 402, \"size\": 20, \"align\": \"center\", \"color\": \"#34C759\", \"bold\": true}},\n    \"download\": {{\"x\": 24, \"y\": 674, \"w\": 161, \"size\": 20, \"align\": \"left\", \"color\": \"#F5F5F7\", \"bold\": true}},\n    \"upload\": {{\"x\": 217, \"y\": 674, \"w\": 161, \"size\": 20, \"align\": \"left\", \"color\": \"#F5F5F7\", \"bold\": true}}\n  }}\n}}\n"
    );
    std::fs::write(b.out.join("manifest.json"), m).unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = PathBuf::from(args.first().cloned().unwrap_or_else(|| "out".into()));
    let wanted: Vec<Variant> = if args.len() > 1 {
        args[1..].iter().map(|n| {
            let (name, dark, rt) = *VARIANTS.iter().find(|v| v.0 == n).unwrap_or_else(|| panic!("unknown variant {n}; use one of dark, dark_rt, light, light_rt"));
            Variant { name, dark, rt }
        }).collect()
    } else {
        VARIANTS.iter().map(|&(name, dark, rt)| Variant { name, dark, rt }).collect()
    };
    std::fs::create_dir_all(&out).unwrap();
    let cfg = Cfg::from_env();
    eprintln!("scale {} ({}x{} px), JPEG quality {}, {} fps, servers step {} pt", cfg.s, (W * cfg.s).round(), (H * cfg.s).round(), cfg.q, cfg.fps, cfg.step);
    let rects = App::hit_rects();
    let rect = |n: &str| rects.iter().find(|r| r.0 == n).unwrap().1;
    let mut b = Baker { cfg, rig: Rig::new(cfg.s), out: out.clone(), variant: "", seqs: vec![], recorded: false, bytes: 0, frames: 0 };
    let t0 = std::time::Instant::now();
    for v in wanted {
        bake_variant(&mut b, v, &rect);
    }
    write_manifest(&b, &rects);
    eprintln!("done: {} frames, {:.1} MB, {:.0} s", b.frames, b.bytes as f64 / 1e6, t0.elapsed().as_secs_f32());
}
