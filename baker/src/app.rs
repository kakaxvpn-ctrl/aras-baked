//! ArasClient beta demo. Fake data only: nothing here talks to Xray.
//!
//! Layers (see the liquid-rust-ios-apps skill):
//!   1. `draw_content`  -> everything opaque: background, orb, cards, lists (never glass)
//!   2. liquid-rust     -> glass only: toolbar buttons, tab bar, connect button, search, menu
//!   3. `draw_labels`   -> glyphs and text on top of the glass
//! The layout is designed RTL and mirrored for LTR (English): `Canvas::mirror` / `Text::mirror` for content,
//! mirrored rects for glass. Set `MIRROR = false` for a right-to-left build.

use crate::canvas::{alpha, mix, Canvas, Rgba};
use crate::text::{Align, Text};
use liquid_rust::{Color, Glass, GlassId, Material, Rect, Scene, Shape, Spring, Vec2};
use tiny_skia::Pixmap;

pub const W: f32 = 402.0;
/// Design height of the screen in points. 874 is the reference iPhone; the Android host sets the real one
/// (call [`set_h`] before `App::new`) so the tab bar always sits at the bottom of any phone.
pub const H: f32 = 874.0;
static H_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x445a_8000); // 874.0
pub fn h() -> f32 { f32::from_bits(H_BITS.load(std::sync::atomic::Ordering::Relaxed)) }
pub fn set_h(v: f32) { H_BITS.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed); }

const TOOLBAR_Y: f32 = 67.0;
const BAR_W: f32 = 320.0;
const BAR_H: f32 = 62.0;
pub const MENU_W: f32 = 218.0;
pub const MENU_ITEM: f32 = 40.0;
pub const MENU_ITEMS: [&str; 5] = ["Add from clipboard", "Scan QR code", "Test server latency", "Sort by ping", "Refresh subscription"];
fn bar_y() -> f32 { h() - 25.0 - BAR_H }
/// Design space is RTL; true mirrors everything for English.
pub const MIRROR: bool = true;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Connect, Servers, Settings }
impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Connect, Tab::Servers, Tab::Settings];
    fn label(self) -> &'static str { match self { Tab::Connect => "Connect", Tab::Servers => "Servers", Tab::Settings => "Settings" } }
    fn index(self) -> usize { Self::ALL.iter().position(|t| *t == self).unwrap() }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Conn { Off, Connecting(f32), On(f32) }

pub struct Server { pub name: &'static str, pub proto: &'static str, pub code: &'static str, pub ping: u32, pub hue: Rgba }

pub const SERVERS: [Server; 12] = [
    Server { name: "Germany · Frankfurt", proto: "VLESS · Reality · TCP", code: "DE", ping: 42, hue: [255, 149, 0, 255] },
    Server { name: "Netherlands · Amsterdam", proto: "VLESS · Reality · gRPC", code: "NL", ping: 55, hue: [255, 59, 48, 255] },
    Server { name: "Türkiye · Istanbul", proto: "VMess · WS · TLS", code: "TR", ping: 71, hue: [255, 45, 85, 255] },
    Server { name: "UAE · Dubai", proto: "Trojan · TLS", code: "AE", ping: 96, hue: [52, 199, 89, 255] },
    Server { name: "Finland · Helsinki", proto: "VLESS · Reality · TCP", code: "FI", ping: 63, hue: [0, 122, 255, 255] },
    Server { name: "Japan · Tokyo", proto: "Hysteria2 · UDP", code: "JP", ping: 188, hue: [175, 82, 222, 255] },
    Server { name: "USA · New York", proto: "VLESS · XHTTP", code: "US", ping: 164, hue: [88, 86, 214, 255] },
    Server { name: "France · Paris", proto: "VMess · WS · TLS", code: "FR", ping: 69, hue: [0, 199, 190, 255] },
    Server { name: "UK · London", proto: "Trojan · TLS", code: "GB", ping: 81, hue: [255, 184, 0, 255] },
    Server { name: "Sweden · Stockholm", proto: "VLESS · Reality · TCP", code: "SE", ping: 77, hue: [50, 173, 230, 255] },
    Server { name: "Canada · Montréal", proto: "Shadowsocks", code: "CA", ping: 142, hue: [255, 100, 130, 255] },
    Server { name: "Singapore", proto: "Hysteria2 · UDP", code: "SG", ping: 214, hue: [162, 132, 94, 255] },
];

const TOOLS: [(&str, &str); 4] = [
    ("Psiphon", "Bypass filtering, zero setup"),
    ("Tor", "Layered routing: slower, more anonymous"),
    ("Aether", "Fast helper core"),
    ("Mieru", "Obfuscated proxy"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act { None, Select(usize), Tool(usize), Dark, ReduceTransparency, ReduceMotion, FxBar, FxConnect, FxSearch, FxMore, FxMenu, FxBubble, FxStrength, FxQuality, FxEdge, FxGlow, FxUpscale, FxFps }
impl Act {
    /// Stable name for the baked-frame player's manifest ("select:3", "tool:1", "dark", "rt", "rm", "").
    pub fn name(self) -> String {
        match self {
            Act::None => String::new(),
            Act::Select(i) => format!("select:{i}"),
            Act::Tool(i) => format!("tool:{i}"),
            Act::Dark => "dark".into(),
            Act::ReduceTransparency => "rt".into(),
            Act::ReduceMotion => "rm".into(),
            _ => "fx".into(),
        }
    }
}

enum Lead { Flag(&'static str, Rgba, bool), Icon(&'static str, Rgba) }
enum Trail { None, Ping(u32), Toggle(bool), Value(String), Chevron }
struct Row { title: String, sub: Option<String>, lead: Lead, trail: Trail, act: Act, h: f32 }
struct Section { header: &'static str, rows: Vec<Row> }

/// Test switches for the Liquid glass cost: every glass element can be turned off (flat M3 instead).
#[derive(Clone, Copy, Debug)]
pub struct Fx { pub bar: bool, pub connect: bool, pub search: bool, pub more: bool, pub menu: bool, pub bubble: bool, pub edge: bool, pub glow: bool, pub fps: bool, pub strength: u8, pub quality: u8, pub upscale: u8 }
impl Default for Fx { fn default() -> Self { Self { bar: true, connect: true, search: true, more: true, menu: true, bubble: false, edge: true, glow: true, fps: false, strength: 4, quality: 1, upscale: 0 } } }
impl Fx {
    pub const STRENGTHS: [u32; 5] = [0, 25, 50, 75, 100];
    /// Render resolution cap, in pixels per point (0 = native). The Android host reads this.
    pub const QUALITY: [f32; 4] = [1.5, 2.0, 2.5, 0.0];
    pub const QUALITY_NAMES: [&'static str; 4] = ["Low", "Medium", "High", "Native"];
    pub fn k(&self) -> f32 { Self::STRENGTHS[self.strength as usize] as f32 / 100.0 }
    pub const UPSCALE_NAMES: [&'static str; 4] = ["Off", "FSR-style", "Edge-aware", "AI (CNN)"];
    pub fn px_per_pt(&self) -> f32 { Self::QUALITY[self.quality as usize] }
}

type LayerKey = (u8, bool, bool, bool, u32, u32, u32);

pub struct App {
    /// Edge fades + colour glows drawn over the lists: static per tab/theme/scale, so rendered once and blended.
    top_cache: std::cell::RefCell<Option<(LayerKey, Pixmap, Vec<(u32, u32)>)>>,
    glow_cache: std::cell::RefCell<Option<(LayerKey, Pixmap, Vec<(u32, u32)>)>>,
    pub fx: Fx,
    /// What the host actually renders (set by the Android host): shown in the test section.
    pub diag: String,
    /// "58 fps  4.1 ms", filled in by the host while it is drawing frames; shown when `fx.fps` is on.
    pub fps_text: String,
    /// Set when the render-quality option changed; the host takes it and rebuilds its buffers.
    quality_changed: bool,
    flat_menu: bool,
    bubble: Option<GlassId>,
    pub scene: Scene,
    pub tab: Tab,
    pub conn: Conn,
    pub dark: bool,
    pub selected: usize,
    pub tools_on: [bool; 4],
    pub scroll: f32,
    /// Bake mode: leave out text that changes every second (timer, speeds); the player draws it live.
    pub bake: bool,
    /// Bake mode: draw the server list without the selected-row ring and blue title. The player draws the
    /// selected row itself (a sprite), so one set of scrolling frames serves every selection.
    pub hide_selection: bool,
    /// True: the fake handshake finishes by itself after 1.6 s. False: wait for `set_connected()` (a real core).
    pub auto_connect: bool,
    time: f32,
    conn_a: f32,
    sel_x: f32,
    action: Option<GlassId>,
    more: Option<GlassId>,
    menu: Option<GlassId>,
    tab_bar: Option<GlassId>,
    content_dirty: bool,
}

/// Mirrors a design-space x (an RTL layout) when building for LTR.
fn mx(x: f32, w: f32) -> f32 {
    if MIRROR { W - x - w } else { x }
}

impl App {
    pub fn new(dark: bool) -> Self {
        let mut scene = Scene::new();
        scene.appearance.dark = dark;
        scene.appearance.transparency = 0.12; // more tint: white label on the primary button needs the contrast
        scene.appearance.adapt_to_content = false; // 0.2.6 has no ink read-back: glass follows the scheme
        let mut app = Self {
            top_cache: Default::default(), glow_cache: Default::default(), fx: Fx::default(), diag: String::from("desktop"), fps_text: String::new(), quality_changed: false, flat_menu: false, bubble: None,
            scene, tab: Tab::Connect, conn: Conn::Off, dark, selected: 0, tools_on: [false, false, true, false],
            scroll: 0.0, bake: false, hide_selection: false, auto_connect: true, time: 0.0, conn_a: 0.0, sel_x: 0.0, action: None, more: None, menu: None, tab_bar: None, content_dirty: true,
        };
        app.sync_glass();
        app.sel_x = app.tab_cx(Tab::Connect);
        app
    }

    // ---------- geometry ----------
    fn tab_cx(&self, t: Tab) -> f32 {
        let left = (W - BAR_W) * 0.5;
        if MIRROR { left + (t.index() as f32 + 0.5) * (BAR_W / 3.0) } else { left + BAR_W - (t.index() as f32 + 0.5) * (BAR_W / 3.0) }
    }
    fn connect_rect() -> Rect { Rect::new((W - 320.0) * 0.5, bar_y() - 14.0 - 56.0, 320.0, 56.0) }
    fn search_rect() -> Rect { Rect::new((W - 360.0) * 0.5, bar_y() - 12.0 - 52.0, 360.0, 52.0) }

    fn bar_rect() -> Rect { Rect::new((W - BAR_W) * 0.5, bar_y(), BAR_W, BAR_H) }
    fn more_rect() -> Rect { Rect::new(mx(16.0, 44.0), TOOLBAR_Y, 44.0, 44.0) }
    fn bubble_rect(&self) -> Rect {
        let tw = BAR_W / 3.0;
        Rect::new(self.sel_x - tw * 0.5 + 1.0, bar_y() + 3.0, tw - 2.0, BAR_H - 6.0)
    }

    /// Keep the set of glass in the scene in step with the tab and the test switches.
    /// Glass is created and removed, never hidden: a switched-off element costs nothing on the GPU.
    fn sync_glass(&mut self) {
        let fx = self.fx;
        if let Some(m) = self.menu.take() { self.scene.remove(m); }
        self.flat_menu = false;
        if let Some(m) = self.more.take() { self.scene.remove(m); }
        if self.tab == Tab::Servers && fx.more {
            self.more = Some(self.scene.add(Glass::new(Self::more_rect()).material(self.gm(Material { frost: 9.0, ..Self::glass() })).interactive()));
        }
        if let Some(a) = self.action.take() { self.scene.remove(a); }
        self.action = match self.tab {
            Tab::Connect if fx.connect => Some(self.scene.add(Glass::new(Self::connect_rect()).shape(Shape::Capsule).material(self.connect_material()).interactive())),
            Tab::Servers if fx.search => Some(self.scene.add(Glass::new(Self::search_rect()).shape(Shape::Capsule).material(self.gm(Self::glass())).interactive())),
            _ => None,
        };
        if let Some(t) = self.tab_bar.take() { self.scene.remove(t); }
        if fx.bar { self.tab_bar = Some(self.scene.add(Glass::new(Self::bar_rect()).shape(Shape::Capsule).material(self.gm(Self::glass())))); }
        if let Some(b) = self.bubble.take() { self.scene.remove(b); }
        if fx.bubble {
            let r = self.bubble_rect();
            self.bubble = Some(self.scene.add(Glass::new(r).shape(Shape::Capsule).material(self.bubble_material()).z(2)));
        }
        self.content_dirty = true;
    }

    /// Scales a glass material's optical effects by the test "effect" setting (0 = flat, 1 = full).
    fn gm(&self, m: Material) -> Material {
        let k = self.fx.k();
        Material { refraction: m.refraction * k, depth: m.depth * k, dispersion: m.dispersion * k, splay: m.splay * k, specular: m.specular * k, rim: m.rim * k, ..m }
    }

    /// The tab bubble: a small, clear, strongly refracting drop with a faint primary tint.
    fn bubble_material(&self) -> Material {
        self.gm(Material { refraction: 1.0, depth: 40.0, dispersion: 0.5, frost: 0.0, splay: 0.3, specular: 0.9, rim: 0.2, rim_shade: 0.18,
                           shadow: liquid_rust::Shadow { offset_y: 4.0, blur: 10.0, opacity: 0.10 },
                           tint: Some(Color::hex(0x415F91).with_alpha(if self.dark { 0.10 } else { 0.06 })), ..Material::clear() })
    }

    /// Strong liquid glass: a wide, steep bevel that visibly bends what is behind it, chromatic split,
    /// bright specular rim, only a hint of frost so the backdrop stays sharp and readable.
    fn glass() -> Material {
        Material { refraction: 1.0, depth: 72.0, dispersion: 0.4, frost: 1.0, splay: 0.18, specular: 0.7, rim: 0.12, rim_shade: 0.16, hairline: 0.06, edge: 0.10,
                   shadow: liquid_rust::Shadow { offset_y: 10.0, blur: 22.0, opacity: 0.07 }, ..Material::clear() }
    }

    fn connect_material(&self) -> Material {
        match self.conn { Conn::On(_) => self.gm(Self::glass()).tint(Color::hex(0x386A20).with_alpha(0.5)), _ => self.gm(Self::glass()).tint(Color::hex(0x415F91).with_alpha(0.5)) }
    }

    /// Re-applies the effect strength to every live glass (no rebuild).
    fn restyle(&mut self) {
        let sp = Spring::new(0.25, 0.0);
        if let Some(m) = self.more { self.scene.set_material_with(m, self.gm(Material { frost: 9.0, ..Self::glass() }), sp); }
        if let Some(a) = self.action {
            let m = match self.tab { Tab::Connect => self.connect_material(), _ => self.gm(Self::glass()) };
            self.scene.set_material_with(a, m, sp);
        }
        if let Some(t) = self.tab_bar { self.scene.set_material_with(t, self.gm(Self::glass()), sp); }
        if let Some(b) = self.bubble { self.scene.set_material_with(b, self.bubble_material(), sp); }
        self.content_dirty = true;
    }

    /// Settings worth keeping across launches, as `key=value` lines.
    pub fn prefs(&self) -> String {
        let f = &self.fx;
        let b = |v: bool| if v { 1 } else { 0 };
        format!("dark={}\nrt={}\nrm={}\ntools={}{}{}{}\nselected={}\nbar={}\nconnect={}\nsearch={}\nmore={}\nmenu={}\nbubble={}\nedge={}\nglow={}\nfps={}\nstrength={}\nquality={}\nupscale={}\n",
            b(self.dark), b(self.scene.appearance.reduce_transparency), b(self.scene.appearance.reduce_motion),
            b(self.tools_on[0]), b(self.tools_on[1]), b(self.tools_on[2]), b(self.tools_on[3]), self.selected,
            b(f.bar), b(f.connect), b(f.search), b(f.more), b(f.menu), b(f.bubble), b(f.edge), b(f.glow), b(f.fps), f.strength, f.quality, f.upscale)
    }

    /// Restores `prefs()` output. Unknown or broken lines are ignored.
    pub fn load_prefs(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let n: usize = v.chars().next().and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
            let on = v.trim() == "1";
            match k {
                "dark" => self.set_dark(on),
                "rt" => self.scene.appearance.reduce_transparency = on,
                "rm" => self.scene.appearance.reduce_motion = on,
                "tools" => for (i, c) in v.chars().take(4).enumerate() { self.tools_on[i] = c == '1'; },
                "selected" => if let Ok(i) = v.trim().parse::<usize>() { if i < SERVERS.len() { self.selected = i; } },
                "bar" => self.fx.bar = on,
                "connect" => self.fx.connect = on,
                "search" => self.fx.search = on,
                "more" => self.fx.more = on,
                "menu" => self.fx.menu = on,
                "bubble" => self.fx.bubble = on,
                "edge" => self.fx.edge = on,
                "glow" => self.fx.glow = on,
                "fps" => self.fx.fps = on,
                "strength" => self.fx.strength = n.min(4) as u8,
                "quality" => self.fx.quality = n.min(3) as u8,
                "upscale" => self.fx.upscale = n.min(3) as u8,
                _ => {}
            }
        }
        self.sync_glass();
        self.restyle();
        self.content_dirty = true;
    }

    pub fn sync_glass_pub(&mut self) { self.sync_glass(); }
    /// Changes whenever the label layer would look different. The host skips redrawing and re-uploading
    /// the (full-size) label texture while it stays the same, e.g. during a plain scroll.
    pub fn overlay_stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.tab as u8, self.dark, self.menu_open(), self.selected, self.sel_x.to_bits()).hash(&mut h);
        let f = &self.fx;
        (f.bar, f.connect, f.search, f.more, f.menu, f.bubble, f.strength, f.upscale).hash(&mut h);
        match self.conn { Conn::Off => 0u32, Conn::Connecting(t) => 1 + (t * 30.0) as u32, Conn::On(_) => 100_000 }.hash(&mut h);
        self.conn_a.to_bits().hash(&mut h);
        self.diag.hash(&mut h);
        if self.fx.fps { self.fps_text.hash(&mut h); }
        self.fx.fps.hash(&mut h);
        for id in [self.action, self.more, self.menu, self.tab_bar, self.bubble].into_iter().flatten() {
            if let Some(r) = self.scene.current_frame(id) { (r.x.to_bits(), r.y.to_bits(), r.width.to_bits(), r.height.to_bits()).hash(&mut h); }
        }
        h.finish()
    }

    pub fn take_quality_changed(&mut self) -> bool { std::mem::take(&mut self.quality_changed) }

    // ---------- input ----------
    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.scene.appearance.dark = dark;
        self.content_dirty = true;
    }
    pub fn scroll_by(&mut self, dy: f32) { self.set_scroll(self.scroll + dy); }
    pub fn set_scroll(&mut self, y: f32) {
        let max = self.max_scroll();
        self.scroll = y.clamp(0.0, max);
        self.content_dirty = true;
    }
    pub fn select_tab(&mut self, t: Tab) {
        if self.tab == t { return; }
        self.tab = t;
        self.scroll = 0.0;
        self.content_dirty = true;
        self.sync_glass();
    }

    /// A tap (down+up) at `p` in points. Returns true if anything reacted.
    pub fn tap(&mut self, p: Vec2) -> bool {
        let hit = if self.menu.is_some() { None } else { self.scene.pointer_down(p) };
        self.scene.pointer_up();
        self.activate(p, hit)
    }

    /// Runs the tap's effect. `hit` is what `scene.pointer_down(p)` returned (windowed hosts call
    /// pointer_down on press for the glass press feedback, and this on release).
    pub fn activate(&mut self, p: Vec2, hit: Option<GlassId>) -> bool {
        // 1. open menu: any tap closes it
        if self.menu.is_some() {
            self.close_menu();
            return true;
        }
        // 1b. flat (glass-off) ⋯ button and its flat menu
        if self.flat_menu { self.flat_menu = false; self.content_dirty = true; return true; }
        if self.tab == Tab::Servers && self.more.is_none() {
            let r = Self::more_rect();
            if p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height { self.open_menu(); return true; }
        }
        // 2. glass
        if let Some(id) = hit {
            if Some(id) == self.more { self.open_menu(); }
            else if Some(id) == self.action && self.tab == Tab::Connect { self.on_action(); }
            return true;
        }
        // 3. tab bar (not interactive glass: the selection capsule is host drawn)
        let bar = self.tab_bar.and_then(|t| self.scene.current_frame(t)).unwrap_or(Self::bar_rect());
        if p.y >= bar.y && p.y <= bar.y + bar.height && p.x >= bar.x && p.x <= bar.x + bar.width {
            let d = if MIRROR { p.x - bar.x } else { bar.x + bar.width - p.x };
            let i = ((d / (bar.width / 3.0)) as usize).min(2);
            self.select_tab(Tab::ALL[i]);
            return true;
        }
        // 4. rows
        if self.tab != Tab::Connect {
            for (act, y, h) in self.row_hits() {
                if p.y >= y && p.y < y + h && p.y > 111.0 && p.y < bar_y() - 6.0 {
                    return self.do_act(act);
                }
            }
        } else if p.y >= 520.0 && p.y <= 596.0 {
            self.select_tab(Tab::Servers);
            return true;
        }
        false
    }

    fn do_act(&mut self, a: Act) -> bool {
        match a {
            Act::None => return false,
            Act::Select(i) => self.selected = i,
            Act::Tool(i) => self.tools_on[i] = !self.tools_on[i],
            Act::Dark => { let d = !self.dark; self.set_dark(d); }
            Act::ReduceTransparency => self.scene.appearance.reduce_transparency = !self.scene.appearance.reduce_transparency,
            Act::ReduceMotion => self.scene.appearance.reduce_motion = !self.scene.appearance.reduce_motion,
            Act::FxBar => { self.fx.bar = !self.fx.bar; self.sync_glass(); }
            Act::FxConnect => { self.fx.connect = !self.fx.connect; self.sync_glass(); }
            Act::FxSearch => { self.fx.search = !self.fx.search; self.sync_glass(); }
            Act::FxMore => { self.fx.more = !self.fx.more; self.sync_glass(); }
            Act::FxMenu => self.fx.menu = !self.fx.menu,
            Act::FxUpscale => { self.fx.upscale = (self.fx.upscale + 1) % 4; self.quality_changed = true; }
            Act::FxFps => self.fx.fps = !self.fx.fps,
            Act::FxEdge => self.fx.edge = !self.fx.edge,
            Act::FxGlow => self.fx.glow = !self.fx.glow,
            Act::FxBubble => { self.fx.bubble = !self.fx.bubble; self.sync_glass(); }
            Act::FxStrength => { self.fx.strength = (self.fx.strength + 1) % 5; self.restyle(); }
            Act::FxQuality => { self.fx.quality = (self.fx.quality + 1) % 4; self.quality_changed = true; }
        }
        self.content_dirty = true;
        true
    }

    fn on_action(&mut self) {
        self.conn = match self.conn { Conn::Off => Conn::Connecting(0.0), Conn::Connecting(_) | Conn::On(_) => Conn::Off };
        if let Some(a) = self.action {
            self.scene.set_material_with(a, self.connect_material(), Spring::new(0.3, 0.0));
        }
        self.content_dirty = true;
    }

    /// The core reported a working tunnel.
    pub fn set_connected(&mut self) {
        if !matches!(self.conn, Conn::Connecting(_)) { return; }
        self.conn = Conn::On(0.0);
        self.content_dirty = true;
        if let Some(a) = self.action {
            self.scene.set_material_with(a, self.connect_material(), Spring::new(0.3, 0.0));
        }
    }

    pub fn max_scroll(&self) -> f32 { (self.content_height() - (h() - 190.0)).max(0.0) }

    /// Tap targets in points (LTR/mirrored when `MIRROR`): what a baked-frame player needs as its hidden hit layer.
    pub fn hit_rects() -> Vec<(&'static str, [f32; 4])> {
        let c = Self::connect_rect();
        vec![
            ("connect", [c.x, c.y, c.width, c.height]),
            ("tabbar", [(W - BAR_W) * 0.5, bar_y(), BAR_W, BAR_H]),
            ("server_card", [16.0, 520.0, 370.0, 76.0]),
            ("search", [Self::search_rect().x, Self::search_rect().y, Self::search_rect().width, Self::search_rect().height]),
        ]
    }

    /// Forces the next frame to redraw the content layer (after the window or its size changed).
    pub fn invalidate_content(&mut self) { self.content_dirty = true; }

    pub fn menu_open(&self) -> bool { self.menu.is_some() || self.flat_menu }

    pub fn open_menu(&mut self) {
        if self.menu.is_some() || self.flat_menu || self.tab != Tab::Servers { return; }
        if !self.fx.menu { self.flat_menu = true; self.content_dirty = true; return; }
        let b = self.more.and_then(|m| self.scene.glass(m).map(|g| g.frame)).unwrap_or(Self::more_rect());
        let h = MENU_ITEM * MENU_ITEMS.len() as f32 + 12.0;
        let panel = Glass::new(Rect::new(mx(16.0, MENU_W), b.y + b.height + 8.0, MENU_W, h)).shape(Shape::Rounded(28.0)).material(self.gm(Material { frost: 16.0, depth: 52.0, specular: 0.95, rim: 0.2, shadow: liquid_rust::Shadow { offset_y: 14.0, blur: 34.0, opacity: 0.22 }, tint: Some(Color::hex(0x415F91).with_alpha(if self.dark { 0.0 } else { 0.10 })), ..Self::glass() })).z(1);
        self.menu = Some(match self.more { Some(more) => self.scene.morph_from(more, panel, Spring::EMERGE), None => self.scene.add(panel) });
    }
    pub fn close_menu(&mut self) {
        if self.flat_menu { self.flat_menu = false; self.content_dirty = true; }
        match (self.menu.take(), self.more) {
            (Some(m), Some(more)) => self.scene.shrink_into(m, more, Spring::RECEDE),
            (Some(m), None) => self.scene.remove(m),
            _ => {}
        }
    }

    // ---------- time ----------
    pub fn take_content_dirty(&mut self) -> bool { std::mem::take(&mut self.content_dirty) }

    /// Advance by `dt` seconds. True while something moves: only then ask the host for another frame.
    pub fn update(&mut self, dt: f32) -> bool {
        let mut moving = self.scene.update(dt);
        let mut fade_to_connected = false;
        match &mut self.conn {
            Conn::Connecting(t) => {
                *t += dt;
                self.time += dt;
                self.content_dirty = true;
                moving = true;
                if *t > 1.6 && self.auto_connect { fade_to_connected = true; }
            }
            Conn::On(t) => {
                let before = t.floor();
                *t += dt;
                if t.floor() != before { self.content_dirty = true; moving = true; } // timer + stats tick once a second
            }
            Conn::Off => {}
        }
        if fade_to_connected { self.set_connected(); }
        let target = if matches!(self.conn, Conn::On(_)) { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt * 7.0).exp();
        if (self.conn_a - target).abs() > 0.002 { self.conn_a += (target - self.conn_a) * k; self.content_dirty = true; moving = true; } else { self.conn_a = target; }
        let tx = self.tab_cx(self.tab);
        if (self.sel_x - tx).abs() > 0.1 { self.sel_x += (tx - self.sel_x) * (1.0 - (-dt * 16.0).exp()); moving = true; } else { self.sel_x = tx; }
        if let Some(b) = self.bubble { let r = self.bubble_rect(); self.scene.place(b, r); }
        moving
    }

    // ---------- model of lists ----------
    fn sections(&self) -> Vec<Section> {
        match self.tab {
            Tab::Servers => {
                let row = |i: usize| { let s = &SERVERS[i]; Row { title: s.name.into(), sub: Some(s.proto.into()), lead: Lead::Flag(s.code, s.hue, i == self.selected && !self.hide_selection), trail: Trail::Ping(s.ping), act: Act::Select(i), h: 64.0 } };
                vec![Section { header: "Suggested", rows: (0..4).map(row).collect() }, Section { header: "All servers", rows: (4..12).map(row).collect() }]
            }
            Tab::Settings => {
                let ic = |n: &'static str, c: Rgba| Lead::Icon(n, c);
                let (blue, purple, orange, green, teal) = ([0, 122, 255, 255], [175, 82, 222, 255], [255, 149, 0, 255], [52, 199, 89, 255], [0, 150, 160, 255]);
                let tool_icons = ["shield-checkmark-outline", "git-network-outline", "flash-outline", "swap-horizontal-outline"];
                vec![
                    Section { header: "Helper cores", rows: TOOLS.iter().enumerate().map(|(i, (n, d))| Row { title: (*n).into(), sub: Some((*d).into()), lead: ic(tool_icons[i], [blue, purple, orange, green][i]), trail: Trail::Toggle(self.tools_on[i]), act: Act::Tool(i), h: 64.0 }).collect() },
                    Section { header: "Appearance", rows: vec![
                        Row { title: "Dark mode".into(), sub: None, lead: ic("moon-outline", purple), trail: Trail::Toggle(self.dark), act: Act::Dark, h: 56.0 },
                        Row { title: "Reduce transparency".into(), sub: Some("Glass becomes more opaque".into()), lead: ic("contrast-outline", blue), trail: Trail::Toggle(self.scene.appearance.reduce_transparency), act: Act::ReduceTransparency, h: 64.0 },
                        Row { title: "Reduce motion".into(), sub: Some("No springs or stretching".into()), lead: ic("speedometer-outline", orange), trail: Trail::Toggle(self.scene.appearance.reduce_motion), act: Act::ReduceMotion, h: 64.0 },
                    ] },
                    Section { header: "Liquid glass (test)", rows: {
                        let fx = self.fx;
                        let tg = |t: &str, sub: &str, i: &'static str, c: Rgba, on: bool, a: Act| Row { title: t.into(), sub: Some(sub.into()), lead: ic(i, c), trail: Trail::Toggle(on), act: a, h: 64.0 };
                        vec![
                            tg("Show FPS", "Frame rate and CPU time per frame", "speedometer-outline", green, fx.fps, Act::FxFps),
                            tg("Edge fade", "Top/bottom fade under bars (costly)", "contrast-outline", teal, fx.edge, Act::FxEdge),
                            tg("Backdrop glows", "Soft colour blobs behind glass", "sparkles-outline", orange, fx.glow, Act::FxGlow),
                            tg("Tab bar glass", "Off = flat Material 3 bar", "layers-outline", blue, fx.bar, Act::FxBar),
                            tg("Tab bubble", "Glass drop marks the active tab", "water-outline", teal, fx.bubble, Act::FxBubble),
                            tg("Connect button", "Off = flat filled button", "power-outline", green, fx.connect, Act::FxConnect),
                            tg("Search bar", "Servers tab", "search-outline", purple, fx.search, Act::FxSearch),
                            tg("More button", "Servers tab, top corner", "ellipsis-horizontal-outline", orange, fx.more, Act::FxMore),
                            tg("More menu", "Off = flat menu panel", "radio-button-on-outline", blue, fx.menu, Act::FxMenu),
                            Row { title: "Effect amount".into(), sub: Some("Tap to cycle 0 / 25 / 50 / 75 / 100%".into()), lead: ic("sparkles-outline", purple), trail: Trail::Value(format!("{}%", Fx::STRENGTHS[fx.strength as usize])), act: Act::FxStrength, h: 64.0 },
                            Row { title: "Upscale".into(), sub: Some("Render low, sharpen up. Text stays crisp".into()), lead: ic("sparkles-outline", teal), trail: Trail::Value(Fx::UPSCALE_NAMES[fx.upscale as usize].to_string()), act: Act::FxUpscale, h: 64.0 },
                            Row { title: "Render info".into(), sub: Some("Internal buffer to screen. up = upscaler active".into()), lead: ic("information-circle-outline", blue), trail: Trail::Value(self.diag.clone()), act: Act::None, h: 64.0 },
                            Row { title: "Render quality".into(), sub: Some("Lower = smoother. Phone only".into()), lead: ic("speedometer-outline", orange), trail: Trail::Value(Fx::QUALITY_NAMES[fx.quality as usize].to_string()), act: Act::FxQuality, h: 64.0 },
                        ]
                    } },
                    Section { header: "About", rows: vec![
                        Row { title: "Version".into(), sub: None, lead: ic("information-circle-outline", blue), trail: Trail::Value("0.1.0 beta".to_string()), act: Act::None, h: 56.0 },
                        Row { title: "Subscription".into(), sub: None, lead: ic("time-outline", teal), trail: Trail::Value("23 days left".to_string()), act: Act::None, h: 56.0 },
                        Row { title: "Xray core".into(), sub: None, lead: ic("hardware-chip-outline", green), trail: Trail::Chevron, act: Act::None, h: 56.0 },
                    ] },
                ]
            }
            Tab::Connect => vec![],
        }
    }
    fn content_height(&self) -> f32 {
        let mut y = 128.0;
        for s in self.sections() { y += 28.0 + s.rows.iter().map(|r| r.h).sum::<f32>() + 20.0; }
        y
    }
    /// Every row of the current tab as (action, top y, height) in points, at the current scroll offset.
    pub fn row_hits(&self) -> Vec<(Act, f32, f32)> {
        let mut out = vec![];
        let mut y = 128.0 - self.scroll;
        for s in self.sections() {
            y += 28.0;
            for r in &s.rows { out.push((r.act, y, r.h)); y += r.h; }
            y += 20.0;
        }
        out
    }

    // ---------- theme ----------
    // Material 3 colour roles (seed: blue). Light / dark.
    fn pick(&self, l: Rgba, d: Rgba) -> Rgba { if self.dark { d } else { l } }
    fn ink(&self) -> Rgba { self.pick([25, 28, 32, 255], [226, 226, 233, 255]) }            // on-surface
    fn ink2(&self) -> Rgba { self.pick([68, 71, 78, 255], [196, 198, 208, 255]) }           // on-surface-variant
    fn card(&self) -> Rgba { self.pick([236, 237, 247, 255], [29, 32, 36, 255]) }           // surface-container
    fn sep(&self) -> Rgba { self.pick([196, 198, 208, 255], [68, 71, 78, 255]) }            // outline-variant
    fn outline(&self) -> Rgba { self.pick([116, 119, 127, 255], [142, 144, 153, 255]) }
    fn primary(&self) -> Rgba { self.pick([65, 95, 145, 255], [170, 199, 255, 255]) }
    fn on_primary(&self) -> Rgba { self.pick([255, 255, 255, 255], [10, 48, 95, 255]) }
    fn primary_container(&self) -> Rgba { self.pick([214, 227, 255, 255], [40, 71, 119, 255]) }
    fn on_primary_container(&self) -> Rgba { self.pick([0, 27, 62, 255], [214, 227, 255, 255]) }
    fn secondary_container(&self) -> Rgba { self.pick([219, 226, 249, 255], [62, 71, 89, 255]) }
    fn on_secondary_container(&self) -> Rgba { self.pick([19, 28, 44, 255], [219, 226, 249, 255]) }
    fn green(&self) -> Rgba { self.pick([56, 106, 32, 255], [156, 214, 125, 255]) }
    fn green_container(&self) -> Rgba { self.pick([184, 240, 154, 255], [32, 82, 12, 255]) }
    fn conn_color(&self) -> Rgba { mix(self.primary(), self.green(), self.conn_a) }
    fn conn_container(&self) -> Rgba { mix(self.primary_container(), self.green_container(), self.conn_a) }
    fn on_conn_container(&self) -> Rgba { mix(self.on_primary_container(), self.pick([6, 33, 0, 255], [184, 240, 154, 255]), self.conn_a) }

    // ---------- layer 1: content ----------
    pub fn draw_content(&self, pm: &mut Pixmap, text: &mut Text, scale: f32) {
        text.mirror = MIRROR;
        let mut cv = Canvas { pm, s: scale, mirror: MIRROR };
        let (top, bot) = self.bg();
        if top == bot {
            cv.pm.fill(tiny_skia::Color::from_rgba8(top[0], top[1], top[2], top[3]));
        } else {
            cv.rr_vgrad(0.0, 0.0, W, h(), 0.0, top, bot);
        }
        match self.tab {
            Tab::Connect => self.content_connect(&mut cv, text),
            _ => {
                self.content_lists(&mut cv, text);
                self.draw_top_layer(&mut cv);
            }
        }
    }

    /// Edge fades and glows over the lists. They do not change while scrolling, so they are rendered once into
    /// their own pixmap and blended: six full-screen radial gradients per frame were ~40 ms.
    fn draw_top_layer(&self, cv: &mut Canvas) {
        if !self.fx.edge && !self.fx.glow { return; }
        let (pw, ph) = (cv.pm.width(), cv.pm.height());
        let key: LayerKey = (self.tab as u8, self.dark, self.fx.edge, self.fx.glow, pw, ph, 0);
        let mut slot = self.top_cache.borrow_mut();
        if slot.as_ref().map_or(true, |(k, _, _)| *k != key) {
            let Some(mut layer) = Pixmap::new(pw, ph) else { return };
            {
                let mut lc = Canvas { pm: &mut layer, s: cv.s, mirror: cv.mirror };
                if self.fx.edge { self.scroll_edge(&mut lc); }
                if self.fx.glow {
                    // soft colour under the floating glass, so it has something to bend and tint
                    lc.glow(40.0, 820.0, 240.0, alpha(self.primary(), 0.34));
                    lc.glow(370.0, 835.0, 240.0, alpha([255, 112, 90, 255], 0.24));
                    lc.glow(200.0, 870.0, 200.0, alpha(self.green(), 0.22));
                    lc.glow(360.0, 50.0, 200.0, alpha([255, 184, 0, 255], 0.14));
                    if self.tab == Tab::Servers {
                        // colour right behind the ⋯ button, so its glass has something to bend
                        lc.glow(24.0, 89.0, 90.0, alpha(self.primary(), 0.50));
                        lc.glow(56.0, 112.0, 60.0, alpha([255, 112, 90, 255], 0.40));
                    }
                }
            }
            // per row: the span that has any colour, so empty areas are skipped when blending
            let spans = row_spans(&layer);
            *slot = Some((key, layer, spans));
        }
        if let Some((_, layer, spans)) = slot.as_ref() {
            blend_over(cv.pm, layer, spans);
        }
    }

    /// Scroll edge effect: content fades into the page colour under the floating bars, so glass
    /// and its labels stay legible while rows still pass underneath and get refracted.
    fn scroll_edge(&self, cv: &mut Canvas) {
        let clear = |c: Rgba| [c[0], c[1], c[2], 0];
        let top = self.bg_at(96.0);
        let top0 = self.bg_at(0.0);
        cv.rr_vgrad(0.0, 0.0, W, 96.0, 0.0, top0, top);
        cv.rr_vgrad(0.0, 96.0, W, 44.0, 0.0, top, clear(top));
        if self.tab != Tab::Servers {
            // rows ghost out before they reach the tab bar, so labels over the glass stay readable
            let y0 = bar_y() - 64.0;
            let (c0, c1) = (self.bg_at(y0 + 40.0), self.bg_at(h()));
            cv.rr_vgrad(0.0, y0, W, 40.0, 0.0, clear(c0), alpha(c0, 0.9));
            cv.rr_vgrad(0.0, y0 + 40.0, W, h() - y0 - 40.0, 0.0, alpha(c0, 0.9), alpha(c1, 0.92));
        }
        if self.tab == Tab::Servers {
            let y0 = Self::search_rect().y - 36.0;
            let (c0, c1) = (self.bg_at(y0 + 40.0), self.bg_at(h()));
            cv.rr_vgrad(0.0, y0, W, 40.0, 0.0, clear(c0), alpha(c0, 0.9));
            cv.rr_vgrad(0.0, y0 + 40.0, W, h() - y0 - 40.0, 0.0, alpha(c0, 0.9), alpha(c1, 0.92));
        }
    }

    fn bg_at(&self, y: f32) -> Rgba {
        let (t, b) = self.bg();
        mix(t, b, y / h())
    }

    fn bg(&self) -> (Rgba, Rgba) {
        if self.dark { ([17, 19, 24, 255], [17, 19, 24, 255]) } else { ([249, 249, 255, 255], [249, 249, 255, 255]) }  // surface
    }

    fn content_connect(&self, cv: &mut Canvas, text: &mut Text) {
        let (cx, cy) = (W * 0.5, 292.0);
        let c = self.conn_color();
        // M3 expressive shape: a large rounded square that relaxes towards a circle when connected.
        let r = 64.0 + 20.0 * self.conn_a;
        if let Conn::Connecting(_) = self.conn {
            for k in 0..3 {
                let ph = (self.time * 0.7 + k as f32 / 3.0).fract();
                let g = 84.0 + ph * 50.0;
                cv.rr(cx - g, cy - g, 2.0 * g, 2.0 * g, r + ph * 50.0, alpha(c, (1.0 - ph) * 0.22));
            }
        }
        cv.rr(cx - 104.0, cy - 104.0, 208.0, 208.0, r + 20.0, alpha(self.conn_container(), 0.55));
        cv.rr(cx - 84.0, cy - 84.0, 168.0, 168.0, r, self.conn_container());
        cv.icon("power-outline", cx, cy, 84.0, self.on_conn_container());

        let (title, sub) = match self.conn {
            Conn::Off => ("Not connected".to_string(), "Your traffic isn't protected yet".to_string()),
            Conn::Connecting(_) => ("Connecting…".to_string(), "Establishing a secure tunnel".to_string()),
            Conn::On(t) => ("Connected".to_string(), { let s = t as u32 + 754; if self.bake { String::new() } else { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }),
        };
        text.draw(cv.pm, cv.s, &title, 0.0, 440.0, W, 30.0, 700, self.ink(), Align::Center);
        let subc = if matches!(self.conn, Conn::On(_)) { self.green() } else { self.ink2() };
        text.draw(cv.pm, cv.s, &sub, 0.0, 474.0, W, if matches!(self.conn, Conn::On(_)) { 20.0 } else { 15.0 }, 600, subc, Align::Center);

        // a soft, natural colour wash (no hard shapes): warm light top-left, cool light bottom-right, green when connected
        let k = 0.55;
        // static except for conn_a, so cached (quantised to 1/24 so the fade stays smooth but rarely re-renders)
        let q = (self.conn_a * 24.0).round() as u32;
        let (pw, ph) = (cv.pm.width(), cv.pm.height());
        let key: LayerKey = (9, self.dark, true, true, pw, ph, q);
        let mut slot = self.glow_cache.borrow_mut();
        if slot.as_ref().map_or(true, |(kk, _, _)| *kk != key) {
            if let Some(mut layer) = Pixmap::new(pw, ph) {
                {
                    let mut lc = Canvas { pm: &mut layer, s: cv.s, mirror: cv.mirror };
                    let ca = q as f32 / 24.0;
                    lc.glow(40.0, 60.0, 260.0, alpha([255, 184, 0, 255], 0.22 * k));
                    lc.glow(380.0, 150.0, 240.0, alpha(self.primary(), 0.30 * k));
                    lc.glow(30.0, 790.0, 260.0, alpha(mix(self.primary(), self.green(), ca), 0.55 * k));
                    lc.glow(380.0, 800.0, 260.0, alpha([255, 112, 90, 255], 0.35 * k));
                }
                let spans = row_spans(&layer);
                *slot = Some((key, layer, spans));
            }
        }
        if let Some((_, layer, spans)) = slot.as_ref() { blend_over(cv.pm, layer, spans); }
        drop(slot);
        self.draw_server_card(cv, text, self.selected);

        // stats
        let on = if let Conn::On(t) = self.conn { Some(t) } else { None };
        let dl = on.map_or("0".to_string(), |t| format!("{:.1}", 12.4 + 3.1 * (t * 0.9).sin()));
        let ul = on.map_or("0".to_string(), |t| format!("{:.1}", 1.8 + 0.6 * (t * 1.3).cos()));
        for (i, (label, val, col)) in [("Download", dl, self.primary()), ("Upload", ul, self.green())].into_iter().enumerate() {
            let x = if i == 0 { 209.0 } else { 16.0 };
            let (cx, top) = (x + 177.0 * 0.5, 604.0);
            cv.rr(x, top, 177.0, 96.0, 24.0, self.card());
            cv.rr(cx - 14.0, top + 10.0, 28.0, 28.0, 10.0, alpha(col, 0.18));
            cv.icon(if i == 0 { "arrow-down" } else { "arrow-up" }, cx, top + 24.0, 16.0, col);
            if !(self.bake && on.is_some()) { text.draw(cv.pm, cv.s, &format!("{val} MB/s"), x, top + 56.0, 177.0, 20.0, 600, self.ink(), Align::Center); }
            text.draw(cv.pm, cv.s, label, x, top + 79.0, 177.0, 13.0, 400, self.ink2(), Align::Center);
        }
    }

    /// The selected-server card of the Connect page (opaque, never under glass).
    fn draw_server_card(&self, cv: &mut Canvas, text: &mut Text, idx: usize) {
        let s = &SERVERS[idx];
        cv.rr(16.0, 520.0, 370.0, 76.0, 28.0, self.card());
        if !cv.flag(s.code, 350.0, 558.0, 44.0) {
            cv.circle(350.0, 558.0, 22.0, s.hue);
            text.draw(cv.pm, cv.s, s.code, 328.0, 558.0, 44.0, 15.0, 700, [255, 255, 255, 255], Align::Center);
        }
        text.draw(cv.pm, cv.s, s.name, 120.0, 546.0, 198.0, 17.0, 600, self.ink(), Align::Right);
        text.draw(cv.pm, cv.s, s.proto, 120.0, 570.0, 198.0, 13.0, 400, self.ink2(), Align::Right);
        cv.icon("chevron-forward", 36.0, 558.0, 18.0, alpha(self.ink2(), 0.8));
        text.draw(cv.pm, cv.s, &format!("{} ms", s.ping), 54.0, 558.0, 70.0, 15.0, 600, ping_color(s.ping), Align::Left);
    }

    /// Sprite for a baked-frame player: just the server card for server `idx`, on a transparent pixmap.
    pub fn draw_card_sprite(&self, pm: &mut Pixmap, text: &mut Text, scale: f32, idx: usize) {
        text.mirror = MIRROR;
        let mut cv = Canvas { pm, s: scale, mirror: MIRROR };
        self.draw_server_card(&mut cv, text, idx);
    }

    /// Sprite for a baked-frame player: the lists of the current tab (cards, rows, toggles) without the page
    /// background or scroll fade, on a transparent pixmap. Crop one row out of it.
    pub fn draw_lists_sprite(&self, pm: &mut Pixmap, text: &mut Text, scale: f32) {
        text.mirror = MIRROR;
        let mut cv = Canvas { pm, s: scale, mirror: MIRROR };
        self.content_lists(&mut cv, text);
    }

    fn content_lists(&self, cv: &mut Canvas, text: &mut Text) {
        let mut y = 128.0 - self.scroll;
        let (left, right) = (16.0, 386.0);
        let page_h = h();
        for sec in self.sections() {
            if y > -20.0 && y < page_h { text.draw(cv.pm, cv.s, sec.header, left, y + 10.0, right - left - 12.0, 14.0, 600, self.primary(), Align::Right); }
            y += 28.0;
            let total: f32 = sec.rows.iter().map(|r| r.h).sum();
            if y < page_h && y + total > -20.0 { cv.rr(left, y, right - left, total, 28.0, self.card()); }
            let n = sec.rows.len();
            for (i, r) in sec.rows.iter().enumerate() {
                // rows fully off screen are not drawn at all
                if y + r.h > -8.0 && y < page_h + 8.0 { self.draw_row(cv, text, r, y, i + 1 < n); }
                y += r.h;
            }
            y += 20.0;
        }
    }

    fn draw_row(&self, cv: &mut Canvas, text: &mut Text, r: &Row, y: f32, separator: bool) {
        let cy = y + r.h * 0.5;
        let mut text_right;
        match &r.lead {
            Lead::Flag(code, hue, selected) => {
                if *selected { cv.rr(22.0, y + 4.0, 358.0, r.h - 8.0, 22.0, self.secondary_container()); }
                if !cv.flag(code, 350.0, cy, 40.0) {
                    cv.circle(350.0, cy, 20.0, *hue);
                    text.draw(cv.pm, cv.s, code, 330.0, cy, 40.0, 14.0, 700, [255, 255, 255, 255], Align::Center);
                }
                text_right = 350.0 - 20.0 - 12.0;
            }
            Lead::Icon(name, c) => {
                cv.rr(330.0, cy - 20.0, 40.0, 40.0, 14.0, alpha(*c, if self.dark { 0.22 } else { 0.14 }));
                cv.icon(name, 350.0, cy, 24.0, if self.dark { mix(*c, [255, 255, 255, 255], 0.35) } else { mix(*c, [0, 0, 0, 255], 0.15) });
                text_right = 350.0 - 20.0 - 12.0;
            }
        }
        let selected = matches!(&r.lead, Lead::Flag(_, _, true));
        let tcol = if selected { self.on_secondary_container() } else { self.ink() };
        let (ty, sy) = if r.sub.is_some() { (cy - 11.0, cy + 11.0) } else { (cy, cy) };
        text.draw(cv.pm, cv.s, &r.title, 120.0, ty, text_right - 120.0, 17.0, 600, tcol, Align::Right);
        if let Some(sub) = &r.sub { text.draw(cv.pm, cv.s, sub, 100.0, sy, text_right - 100.0, 13.0, 400, self.ink2(), Align::Right); }
        match &r.trail {
            Trail::Ping(p) => text.draw(cv.pm, cv.s, &format!("{p} ms"), 28.0, cy, 80.0, 15.0, 600, ping_color(*p), Align::Left),
            Trail::Toggle(on) => {
                let (x, w, h) = (28.0, 52.0, 32.0);
                if *on {
                    cv.rr(x, cy - h * 0.5, w, h, h * 0.5, self.primary());
                    cv.circle(x + w - h * 0.5, cy, 12.0, self.on_primary());
                } else {
                    cv.rr(x, cy - h * 0.5, w, h, h * 0.5, self.outline());
                    cv.rr(x + 2.0, cy - h * 0.5 + 2.0, w - 4.0, h - 4.0, h * 0.5 - 2.0, self.pick([226, 226, 236, 255], [51, 53, 58, 255]));
                    cv.circle(x + h * 0.5, cy, 8.0, self.outline());
                }
            }
            Trail::Value(v) => text.draw(cv.pm, cv.s, v, 28.0, cy, 120.0, 15.0, 400, self.ink2(), Align::Left),
            Trail::Chevron => cv.icon("chevron-forward", 38.0, cy, 18.0, alpha(self.ink2(), 0.8)),
            Trail::None => {}
        }
        if separator && !selected { cv.rr(32.0, y + r.h - 0.5, text_right - 32.0, 0.5, 0.0, alpha(self.sep(), 0.7)); }
    }

    // ---------- layer 3: labels over the glass ----------
    pub fn draw_labels(&self, pm: &mut Pixmap, text: &mut Text, scale: f32) {
        text.mirror = false; // labels are positioned from the (already mirrored) glass frames
        let mut cv = Canvas { pm, s: scale, mirror: false };
        let ink = self.ink();
        let frame = |id: GlassId| self.scene.current_frame(id).unwrap_or_default();

        // FPS readout (test): a small pill in the top-left corner
        if self.fx.fps && !self.fps_text.is_empty() {
            let w = 128.0;
            let x = 12.0;
            cv.rr(x, 30.0, w, 24.0, 12.0, if self.dark { [0, 0, 0, 170] } else { [20, 24, 36, 190] });
            text.draw(cv.pm, cv.s, &self.fps_text, x, 42.0, w, 12.0, 600, [255, 255, 255, 255], Align::Center);
        }
        // toolbar
        let title = match self.tab { Tab::Connect => "Aras", Tab::Servers => "Servers", Tab::Settings => "Settings" };
        text.draw(cv.pm, cv.s, title, 100.0, TOOLBAR_Y + 22.0, W - 200.0, 19.0, 700, ink, Align::Center);
        // the ⋯ button (Servers only) and its menu
        if self.menu.is_none() && let Some(more) = self.more {
            let m = frame(more);
            for i in 0..3 { cv.circle(m.x + 12.0 + 10.0 * i as f32, m.y + 22.0, 2.4, ink); }
        }
        if let Some(menu) = self.menu {
            let f = frame(menu);
            let full = MENU_ITEM * MENU_ITEMS.len() as f32 + 12.0;
            let a = ((f.height / full - 0.45) / 0.45).clamp(0.0, 1.0);
            if a > 0.0 {
                for (i, label) in MENU_ITEMS.iter().enumerate() {
                    let cy = f.y + 6.0 + MENU_ITEM * (i as f32 + 0.5);
                    text.draw(cv.pm, cv.s, label, f.x + 18.0, cy, f.width - 36.0, 15.0, 400, alpha(ink, a), if MIRROR { Align::Left } else { Align::Right });
                    if i + 1 < MENU_ITEMS.len() { cv.rr(f.x + 18.0, cy + MENU_ITEM * 0.5 - 0.25, f.width - 36.0, 0.5, 0.0, alpha(self.sep(), a)); }
                }
            }
        }

        // flat Material 3 stand-ins for glass that is switched off
        let flat = if self.dark { [43, 45, 52, 255] } else { [231, 233, 244, 255] };
        if self.tab == Tab::Servers && self.more.is_none() {
            let m = Self::more_rect();
            cv.rr(m.x, m.y, m.width, m.height, 22.0, flat);
            if !self.flat_menu { for i in 0..3 { cv.circle(m.x + 12.0 + 10.0 * i as f32, m.y + 22.0, 2.4, ink); } }
        }
        if self.flat_menu {
            let m = Self::more_rect();
            let full = MENU_ITEM * MENU_ITEMS.len() as f32 + 12.0;
            let (x, y) = (mx(16.0, MENU_W), m.y + m.height + 8.0);
            cv.rr(x, y, MENU_W, full, 28.0, flat);
            for (i, label) in MENU_ITEMS.iter().enumerate() {
                let cy = y + 6.0 + MENU_ITEM * (i as f32 + 0.5);
                text.draw(cv.pm, cv.s, label, x + 18.0, cy, MENU_W - 36.0, 15.0, 400, ink, if MIRROR { Align::Left } else { Align::Right });
                if i + 1 < MENU_ITEMS.len() { cv.rr(x + 18.0, cy + MENU_ITEM * 0.5 - 0.25, MENU_W - 36.0, 0.5, 0.0, self.sep()); }
            }
        }
        if self.action.is_none() {
            match self.tab {
                Tab::Connect => {
                    let r = Self::connect_rect();
                    cv.rr(r.x, r.y, r.width, r.height, 28.0, self.conn_color());
                    let label = match self.conn { Conn::Off => "Connect", Conn::Connecting(_) => "Cancel", Conn::On(_) => "Disconnect" };
                    text.draw(cv.pm, cv.s, label, r.x, r.y + r.height * 0.5, r.width, 18.0, 700, self.on_primary(), Align::Center);
                }
                Tab::Servers => {
                    let r = Self::search_rect();
                    cv.rr(r.x, r.y, r.width, r.height, 26.0, flat);
                    let iy = r.y + r.height * 0.5;
                    let ix = if MIRROR { r.x + 28.0 } else { r.x + r.width - 28.0 };
                    crate::icons::draw_px(cv.pm, "search-outline", ix * cv.s, iy * cv.s, 22.0 * cv.s, self.ink2());
                    if MIRROR { text.draw(cv.pm, cv.s, "Search servers", r.x + 50.0, iy, r.width - 70.0, 17.0, 400, self.ink2(), Align::Left); }
                    else { text.draw(cv.pm, cv.s, "Search servers", r.x + 20.0, iy, r.width - 70.0, 17.0, 400, self.ink2(), Align::Right); }
                }
                _ => {}
            }
        }

        // floating action
        if let Some(a) = self.action {
            let f = frame(a);
            match self.tab {
                Tab::Connect => {
                    let label = match self.conn { Conn::Off => "Connect", Conn::Connecting(_) => "Cancel", Conn::On(_) => "Disconnect" };
                    // Label by contrast: 0.2.6's tinted glass is pale in light mode, so use a dark shade of the tint there.
                    let tint: Rgba = if matches!(self.conn, Conn::On(_)) { [56, 106, 32, 255] } else { [65, 95, 145, 255] };
                    let on_tint = if self.dark { [255, 255, 255, 255] } else { mix(tint, [0, 0, 0, 255], 0.62) };
                    text.draw(cv.pm, cv.s, label, f.x, f.y + f.height * 0.5, f.width, 18.0, 700, on_tint, Align::Center);
                }
                Tab::Servers => {
                    let iy = f.y + f.height * 0.5;
                    let ix = if MIRROR { f.x + 28.0 } else { f.x + f.width - 28.0 };
                    crate::icons::draw_px(cv.pm, "search-outline", ix * cv.s, iy * cv.s, 22.0 * cv.s, self.ink2());
                    if MIRROR {
                        text.draw(cv.pm, cv.s, "Search servers", f.x + 50.0, iy, f.width - 70.0, 17.0, 400, self.ink2(), Align::Left);
                    } else {
                        text.draw(cv.pm, cv.s, "Search servers", f.x + 20.0, iy, f.width - 70.0, 17.0, 400, self.ink2(), Align::Right);
                    }
                }
                _ => {}
            }
        }

        // tab bar: selection capsule (host drawn, never a second glass), icons, names
        let bar = self.tab_bar.map(frame).unwrap_or(Self::bar_rect());
        let tw = bar.width / 3.0;
        if self.tab_bar.is_none() { cv.rr(bar.x, bar.y, bar.width, bar.height, bar.height * 0.5, flat); }
        if self.bubble.is_none() {
            cv.rr(self.sel_x - tw * 0.5 + 2.0, bar.y + 4.0, tw - 4.0, bar.height - 8.0, 27.0, alpha(self.secondary_container(), 0.95));
        }
        for t in Tab::ALL {
            let cx = self.tab_cx(t);
            let col = if t == self.tab { self.on_secondary_container() } else { self.ink2() };
            tab_icon(&mut cv, t, cx, bar.y + 22.0, col, t == self.tab);
            text.draw(cv.pm, cv.s, t.label(), cx - tw * 0.5, bar.y + 46.0, tw, 11.0, 600, col, Align::Center);
        }
    }
}

fn ping_color(p: u32) -> Rgba { if p < 80 { [52, 199, 89, 255] } else if p < 150 { [255, 149, 0, 255] } else { [255, 59, 48, 255] } }

fn tab_icon(cv: &mut Canvas, t: Tab, cx: f32, cy: f32, c: Rgba, active: bool) {
    let name = match (t, active) {
        (Tab::Connect, false) => "power-outline", (Tab::Connect, true) => "power",
        (Tab::Servers, false) => "globe-outline", (Tab::Servers, true) => "globe",
        (Tab::Settings, false) => "settings-outline", (Tab::Settings, true) => "settings",
    };
    crate::icons::draw_px(cv.pm, name, cx * cv.s, cy * cv.s, 26.0 * cv.s, c);
}

/// Premultiplied source-over of `src` onto `dst` (same size), only inside each row's `(from, to)` span.
/// tiny-skia's draw_pixmap takes ~20 ms for a full-screen layer; most of ours is empty.
fn blend_over(dst: &mut Pixmap, src: &Pixmap, spans: &[(u32, u32)]) {
    let w = dst.width() as usize;
    let sd = src.data();
    let dd = dst.data_mut();
    for (y, &(a, b)) in spans.iter().enumerate() {
        let (a, b) = (a as usize, b as usize);
        if a >= b { continue; }
        let base = y * w * 4;
        for (d, s) in dd[base + a * 4..base + b * 4].chunks_exact_mut(4).zip(sd[base + a * 4..base + b * 4].chunks_exact(4)) {
            let sa = s[3] as u32;
            if sa == 0 { continue; }
            if sa == 255 { d.copy_from_slice(s); continue; }
            let ia = 255 - sa;
            for k in 0..4 {
                d[k] = (s[k] as u32 + (((d[k] as u32 * ia + 128) * 257) >> 16)).min(255) as u8;
            }
        }
    }
}

fn row_spans(layer: &Pixmap) -> Vec<(u32, u32)> {
    let (pw, ph) = (layer.width() as usize, layer.height() as usize);
    (0..ph).map(|y| {
        let row = &layer.data()[y * pw * 4..(y + 1) * pw * 4];
        let first = row.chunks_exact(4).position(|p| p[3] != 0);
        let last = row.chunks_exact(4).rposition(|p| p[3] != 0);
        match (first, last) { (Some(a), Some(b)) => (a as u32, b as u32 + 1), _ => (0, 0) }
    }).collect()
}
