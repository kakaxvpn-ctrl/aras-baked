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
use liquid_rust::{Color, ContainerId, Glass, GlassId, Material, Rect, Scene, Shape, Spring, Vec2};
use tiny_skia::Pixmap;

pub const W: f32 = 402.0;
pub const H: f32 = 874.0;

const TOOLBAR_Y: f32 = 67.0;
const BAR_W: f32 = 360.0;
const BAR_H: f32 = 62.0;
const BAR_Y: f32 = H - 25.0 - BAR_H;
pub const MENU_W: f32 = 250.0;
pub const MENU_ITEM: f32 = 48.0;
pub const MENU_ITEMS: [&str; 5] = ["Add from clipboard", "Scan QR code", "Test server latency", "Sort by ping", "Refresh subscription"];
/// Design space is RTL; true mirrors everything for English.
pub const MIRROR: bool = true;
/// Left edge (pt) of the menu panel once it is open: the baked-frame player keeps its live overlays out of it.
pub const MENU_LEFT: f32 = if MIRROR { W - 16.0 - MENU_W } else { 16.0 };

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Connect, Servers, Tools, Settings }
impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Connect, Tab::Servers, Tab::Tools, Tab::Settings];
    fn label(self) -> &'static str { match self { Tab::Connect => "Connect", Tab::Servers => "Servers", Tab::Tools => "Tools", Tab::Settings => "Settings" } }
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
pub enum Act { None, Select(usize), Tool(usize), Dark, ReduceTransparency, ReduceMotion }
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
        }
    }
}

enum Lead { None, Flag(&'static str, Rgba, bool), Dot(Rgba) }
enum Trail { None, Ping(u32), Toggle(bool), Value(String), Chevron }
struct Row { title: String, sub: Option<String>, lead: Lead, trail: Trail, act: Act, h: f32 }
struct Section { header: &'static str, rows: Vec<Row> }

pub struct App {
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
    more: GlassId,
    pill: Option<GlassId>,
    action: Option<GlassId>,
    tab_bar: GlassId,
    menu: Option<GlassId>,
    #[allow(dead_code)]
    toolbar: ContainerId,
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
        let toolbar = scene.add_container(14.0, 0);
        let more = scene.add(Glass::new(Rect::new(mx(16.0, 44.0), TOOLBAR_Y, 44.0, 44.0)).material(Self::glass()).interactive().container(toolbar));
        let tab_bar = scene.add(Glass::new(Rect::new((W - BAR_W) * 0.5, BAR_Y, BAR_W, BAR_H)).shape(Shape::Capsule).material(Self::glass()));
        let mut app = Self {
            scene, tab: Tab::Connect, conn: Conn::Off, dark, selected: 0, tools_on: [false, false, true, false],
            scroll: 0.0, bake: false, hide_selection: false, auto_connect: true, time: 0.0, conn_a: 0.0, sel_x: 0.0, more, pill: None, action: None, tab_bar, menu: None, toolbar, content_dirty: true,
        };
        app.sync_glass();
        app.sel_x = app.tab_cx(Tab::Connect);
        app
    }

    // ---------- geometry ----------
    fn tab_cx(&self, t: Tab) -> f32 {
        let left = (W - BAR_W) * 0.5;
        if MIRROR { left + (t.index() as f32 + 0.5) * (BAR_W / 4.0) } else { left + BAR_W - (t.index() as f32 + 0.5) * (BAR_W / 4.0) }
    }
    fn connect_rect() -> Rect { Rect::new((W - 320.0) * 0.5, BAR_Y - 14.0 - 56.0, 320.0, 56.0) }
    fn search_rect() -> Rect { Rect::new((W - 360.0) * 0.5, BAR_Y - 12.0 - 52.0, 360.0, 52.0) }

    /// Keep the set of glass in the scene in step with the tab. Glass is created and removed, never hidden.
    fn sync_glass(&mut self) {
        let want_pill = self.tab == Tab::Connect;
        if want_pill && self.pill.is_none() {
            self.pill = Some(self.scene.add(Glass::new(Rect::new(mx(W - 16.0 - 132.0, 132.0), TOOLBAR_Y, 132.0, 44.0)).shape(Shape::Capsule).material(Self::glass()).interactive()));
        } else if !want_pill && let Some(p) = self.pill.take() {
            self.scene.remove(p);
        }
        if let Some(a) = self.action.take() { self.scene.remove(a); }
        self.action = match self.tab {
            Tab::Connect => {
                let r = Self::connect_rect();
                Some(self.scene.add(Glass::new(r).shape(Shape::Capsule).material(self.connect_material()).interactive()))
            }
            Tab::Servers => Some(self.scene.add(Glass::new(Self::search_rect()).shape(Shape::Capsule).material(Self::glass()).interactive())),
            _ => None,
        };
    }

    /// Strong liquid glass: a wide, steep bevel that visibly bends what is behind it, chromatic split,
    /// bright specular rim, only a hint of frost so the backdrop stays sharp and readable.
    fn glass() -> Material {
        Material { refraction: 1.0, depth: 48.0, dispersion: 0.55, frost: 3.0, splay: 0.5, specular: 0.95, rim: 0.32, rim_shade: 0.12, hairline: 0.2, edge: 0.3,
                   shadow: liquid_rust::Shadow { offset_y: 10.0, blur: 20.0, opacity: 0.10 }, ..Material::clear() }
    }

    fn connect_material(&self) -> Material {
        match self.conn { Conn::On(_) => Self::glass().tint(Color::hex(0x386A20).with_alpha(0.62)), _ => Self::glass().tint(Color::hex(0x415F91).with_alpha(0.62)) }
    }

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
        self.close_menu();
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
        // 2. glass
        if let Some(id) = hit {
            if id == self.more { self.open_menu(); }
            else if Some(id) == self.action && self.tab == Tab::Connect { self.on_action(); }
            return true;
        }
        // 3. tab bar (not interactive glass: the selection capsule is host drawn)
        let bar = self.scene.current_frame(self.tab_bar).unwrap_or_default();
        if p.y >= bar.y && p.y <= bar.y + bar.height && p.x >= bar.x && p.x <= bar.x + bar.width {
            let d = if MIRROR { p.x - bar.x } else { bar.x + bar.width - p.x };
            let i = ((d / (bar.width / 4.0)) as usize).min(3);
            self.select_tab(Tab::ALL[i]);
            return true;
        }
        // 4. rows
        if self.tab != Tab::Connect {
            for (act, y, h) in self.row_hits() {
                if p.y >= y && p.y < y + h && p.y > 111.0 && p.y < BAR_Y - 6.0 {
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

    pub fn max_scroll(&self) -> f32 { (self.content_height() - (H - 190.0)).max(0.0) }

    /// Tap targets in points (LTR/mirrored when `MIRROR`): what a baked-frame player needs as its hidden hit layer.
    pub fn hit_rects() -> Vec<(&'static str, [f32; 4])> {
        let c = Self::connect_rect();
        vec![
            ("more", [mx(16.0, 44.0), TOOLBAR_Y, 44.0, 44.0]),
            ("connect", [c.x, c.y, c.width, c.height]),
            ("tabbar", [(W - BAR_W) * 0.5, BAR_Y, BAR_W, BAR_H]),
            ("server_card", [16.0, 520.0, 370.0, 76.0]),
            ("search", [Self::search_rect().x, Self::search_rect().y, Self::search_rect().width, Self::search_rect().height]),
        ]
    }

    pub fn menu_open(&self) -> bool { self.menu.is_some() }

    pub fn open_menu(&mut self) {
        if self.menu.is_some() { return; }
        let b = self.scene.glass(self.more).map(|g| g.frame).unwrap_or_default();
        let h = MENU_ITEM * MENU_ITEMS.len() as f32 + 16.0;
        let panel = Glass::new(Rect::new(mx(16.0, MENU_W), b.y + b.height + 8.0, MENU_W, h)).shape(Shape::Rounded(34.0)).material(Material { frost: 9.0, depth: 40.0, ..Self::glass() }).z(1);
        self.menu = Some(self.scene.morph_from(self.more, panel, Spring::EMERGE));
    }
    pub fn close_menu(&mut self) {
        if let Some(m) = self.menu.take() { self.scene.shrink_into(m, self.more, Spring::RECEDE); }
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
        moving
    }

    // ---------- model of lists ----------
    fn sections(&self) -> Vec<Section> {
        match self.tab {
            Tab::Servers => {
                let row = |i: usize| { let s = &SERVERS[i]; Row { title: s.name.into(), sub: Some(s.proto.into()), lead: Lead::Flag(s.code, s.hue, i == self.selected && !self.hide_selection), trail: Trail::Ping(s.ping), act: Act::Select(i), h: 64.0 } };
                vec![Section { header: "Suggested", rows: (0..4).map(row).collect() }, Section { header: "All servers", rows: (4..12).map(row).collect() }]
            }
            Tab::Tools => vec![Section {
                header: "Helper cores",
                rows: TOOLS.iter().enumerate().map(|(i, (n, d))| Row { title: (*n).into(), sub: Some((*d).into()), lead: Lead::Dot([[0, 136, 255, 255], [175, 82, 222, 255], [255, 149, 0, 255], [52, 199, 89, 255]][i]), trail: Trail::Toggle(self.tools_on[i]), act: Act::Tool(i), h: 64.0 }).collect(),
            }],
            Tab::Settings => vec![
                Section { header: "Appearance", rows: vec![
                    Row { title: "Dark mode".into(), sub: None, lead: Lead::None, trail: Trail::Toggle(self.dark), act: Act::Dark, h: 52.0 },
                    Row { title: "Reduce transparency".into(), sub: Some("Glass becomes more opaque".into()), lead: Lead::None, trail: Trail::Toggle(self.scene.appearance.reduce_transparency), act: Act::ReduceTransparency, h: 60.0 },
                    Row { title: "Reduce motion".into(), sub: Some("No springs or stretching".into()), lead: Lead::None, trail: Trail::Toggle(self.scene.appearance.reduce_motion), act: Act::ReduceMotion, h: 60.0 },
                ] },
                Section { header: "About", rows: vec![
                    Row { title: "Version".into(), sub: None, lead: Lead::None, trail: Trail::Value("0.1.0 beta".to_string()), act: Act::None, h: 52.0 },
                    Row { title: "Subscription".into(), sub: None, lead: Lead::None, trail: Trail::Value("23 days".to_string()), act: Act::None, h: 52.0 },
                    Row { title: "Xray core".into(), sub: None, lead: Lead::None, trail: Trail::Chevron, act: Act::None, h: 52.0 },
                ] },
            ],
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
        cv.rr_vgrad(0.0, 0.0, W, H, 0.0, top, bot);
        match self.tab {
            Tab::Connect => self.content_connect(&mut cv, text),
            _ => {
                self.content_lists(&mut cv, text);
                self.scroll_edge(&mut cv);
            }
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
        if self.tab == Tab::Servers {
            let y0 = Self::search_rect().y - 36.0;
            let (c0, c1) = (self.bg_at(y0 + 40.0), self.bg_at(H));
            cv.rr_vgrad(0.0, y0, W, 40.0, 0.0, clear(c0), c0);
            cv.rr_vgrad(0.0, y0 + 40.0, W, H - y0 - 40.0, 0.0, c0, c1);
        }
    }

    fn bg_at(&self, y: f32) -> Rgba {
        let (t, b) = self.bg();
        mix(t, b, y / H)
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
        let white = self.on_conn_container();
        let pts: Vec<(f32, f32)> = (0..=48).map(|i| { let a = (42.0 + 276.0 * i as f32 / 48.0).to_radians(); (cx + 30.0 * a.sin(), cy - 30.0 * a.cos()) }).collect();
        cv.poly(&pts, false, 6.0, white);
        cv.poly(&[(cx, cy - 40.0), (cx, cy - 6.0)], false, 6.0, white);

        let (title, sub) = match self.conn {
            Conn::Off => ("Not connected".to_string(), "Your traffic isn't protected yet".to_string()),
            Conn::Connecting(_) => ("Connecting…".to_string(), "Establishing a secure tunnel".to_string()),
            Conn::On(t) => ("Connected".to_string(), { let s = t as u32 + 754; if self.bake { String::new() } else { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }),
        };
        text.draw(cv.pm, cv.s, &title, 0.0, 440.0, W, 30.0, 700, self.ink(), Align::Center);
        let subc = if matches!(self.conn, Conn::On(_)) { self.green() } else { self.ink2() };
        text.draw(cv.pm, cv.s, &sub, 0.0, 474.0, W, if matches!(self.conn, Conn::On(_)) { 20.0 } else { 15.0 }, 600, subc, Align::Center);

        // abstract wallpaper behind the glass: a few crisp rings and discs near the edges, so the bevels visibly bend
        // them while the labels stay over calm colour
        let k = if self.dark { 1.0 } else { 0.9 };
        let (pr, gr, co, ye) = (self.primary(), self.green(), [255u8, 112, 90, 255], [255u8, 184, 0, 255]);
        cv.glow(60.0, 810.0, 170.0, alpha(pr, 0.45 * k));
        cv.glow(345.0, 800.0, 170.0, alpha(gr, 0.45 * k));
        cv.ring(24.0, 815.0, 52.0, 9.0, alpha(pr, 0.9 * k));
        cv.ring(392.0, 806.0, 46.0, 8.0, alpha(gr, 0.9 * k));
        cv.circle(56.0, 748.0, 13.0, alpha(ye, 0.9 * k));
        cv.circle(352.0, 742.0, 10.0, alpha(co, 0.9 * k));
        cv.glow(60.0, 95.0, 150.0, alpha(ye, 0.35 * k));
        cv.glow(345.0, 85.0, 150.0, alpha(pr, 0.40 * k));
        cv.ring(18.0, 120.0, 40.0, 8.0, alpha(co, 0.9 * k));
        cv.ring(396.0, 60.0, 48.0, 9.0, alpha(ye, 0.9 * k));
        cv.circle(380.0, 132.0, 10.0, alpha(pr, 0.9 * k));
        self.draw_server_card(cv, text, self.selected);

        // stats
        let on = if let Conn::On(t) = self.conn { Some(t) } else { None };
        let dl = on.map_or("0".to_string(), |t| format!("{:.1}", 12.4 + 3.1 * (t * 0.9).sin()));
        let ul = on.map_or("0".to_string(), |t| format!("{:.1}", 1.8 + 0.6 * (t * 1.3).cos()));
        for (i, (label, val, col)) in [("Download", dl, self.primary()), ("Upload", ul, self.green())].into_iter().enumerate() {
            let x = if i == 0 { 209.0 } else { 16.0 };
            cv.rr(x, 612.0, 177.0, 84.0, 24.0, self.card());
            cv.rr(x + 177.0 - 46.0, 612.0 + 14.0, 32.0, 32.0, 12.0, alpha(col, 0.18));
            let (ax, ay) = (x + 177.0 - 30.0, 612.0 + 30.0);
            let d = if i == 0 { 1.0 } else { -1.0 };
            cv.poly(&[(ax, ay - 5.0 * d), (ax, ay + 5.0 * d), (ax - 4.0, ay + 1.0 * d)], false, 2.0, col);
            cv.poly(&[(ax, ay + 5.0 * d), (ax + 4.0, ay + 1.0 * d)], false, 2.0, col);
            text.draw(cv.pm, cv.s, label, x + 16.0, 612.0 + 30.0, 110.0, 14.0, 400, self.ink2(), Align::Right);
            if !(self.bake && on.is_some()) { text.draw(cv.pm, cv.s, &format!("{val} MB/s"), x + 8.0, 612.0 + 62.0, 161.0, 20.0, 600, self.ink(), Align::Right); }
        }
    }

    /// The selected-server card of the Connect page (opaque, never under glass).
    fn draw_server_card(&self, cv: &mut Canvas, text: &mut Text, idx: usize) {
        let s = &SERVERS[idx];
        cv.rr(16.0, 520.0, 370.0, 76.0, 28.0, self.card());
        cv.circle(350.0, 558.0, 22.0, s.hue);
        text.draw(cv.pm, cv.s, s.code, 328.0, 558.0, 44.0, 15.0, 700, [255, 255, 255, 255], Align::Center);
        text.draw(cv.pm, cv.s, s.name, 120.0, 546.0, 198.0, 17.0, 600, self.ink(), Align::Right);
        text.draw(cv.pm, cv.s, s.proto, 120.0, 570.0, 198.0, 13.0, 400, self.ink2(), Align::Right);
        cv.poly(&[(38.0, 549.0), (32.0, 558.0), (38.0, 567.0)], false, 2.0, alpha(self.ink2(), 0.7));
        text.draw(cv.pm, cv.s, &format!("{} ms", s.ping), 48.0, 558.0, 70.0, 15.0, 600, ping_color(s.ping), Align::Left);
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
        for sec in self.sections() {
            text.draw(cv.pm, cv.s, sec.header, left, y + 10.0, right - left - 12.0, 14.0, 600, self.primary(), Align::Right);
            y += 28.0;
            let total: f32 = sec.rows.iter().map(|r| r.h).sum();
            cv.rr(left, y, right - left, total, 28.0, self.card());
            let n = sec.rows.len();
            for (i, r) in sec.rows.iter().enumerate() {
                self.draw_row(cv, text, r, y, i + 1 < n);
                y += r.h;
            }
            y += 20.0;
        }
    }

    fn draw_row(&self, cv: &mut Canvas, text: &mut Text, r: &Row, y: f32, separator: bool) {
        let cy = y + r.h * 0.5;
        let mut text_right = 370.0;
        match &r.lead {
            Lead::Flag(code, hue, selected) => {
                if *selected { cv.rr(22.0, y + 4.0, 358.0, r.h - 8.0, 22.0, self.secondary_container()); }
                cv.circle(350.0, cy, 20.0, *hue);
                text.draw(cv.pm, cv.s, code, 330.0, cy, 40.0, 14.0, 700, [255, 255, 255, 255], Align::Center);
                text_right = 350.0 - 20.0 - 12.0;
            }
            Lead::Dot(c) => { cv.rr(330.0, cy - 20.0, 40.0, 40.0, 14.0, alpha(*c, 0.16)); cv.circle(350.0, cy, 6.0, *c); text_right = 350.0 - 20.0 - 12.0; }
            Lead::None => {}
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
            Trail::Chevron => cv.poly(&[(38.0, cy - 7.0), (30.0, cy), (38.0, cy + 7.0)], false, 2.0, alpha(self.ink2(), 0.7)),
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

        // toolbar
        let title = match self.tab { Tab::Connect => "Aras", Tab::Servers => "Servers", Tab::Tools => "Tools", Tab::Settings => "Settings" };
        text.draw(cv.pm, cv.s, title, 100.0, TOOLBAR_Y + 22.0, W - 200.0, 19.0, 700, ink, Align::Center);
        if self.menu.is_none() {
            let m = frame(self.more);
            for i in 0..3 { cv.circle(m.x + 12.0 + 10.0 * i as f32 + 0.0, m.y + 22.0, 2.4, ink); }
        }
        if let Some(p) = self.pill {
            let f = frame(p);
            if MIRROR {
                cv.circle(f.x + 18.0, f.y + 22.0, 4.0, [255, 184, 0, 255]);
                text.draw(cv.pm, cv.s, "23 days left", f.x + 32.0, f.y + 22.0, f.width - 40.0, 14.0, 600, ink, Align::Left);
            } else {
                cv.circle(f.x + f.width - 18.0, f.y + 22.0, 4.0, [255, 184, 0, 255]);
                text.draw(cv.pm, cv.s, "23 days left", f.x + 8.0, f.y + 22.0, f.width - 34.0, 14.0, 600, ink, Align::Right);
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
                    cv.ring(ix - 1.0, iy - 1.0, 7.0, 2.0, self.ink2());
                    cv.poly(&[(ix + 4.0, iy + 4.0), (ix + 9.0, iy + 9.0)], false, 2.0, self.ink2());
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
        let bar = frame(self.tab_bar);
        let tw = bar.width / 4.0;
        cv.rr(self.sel_x - tw * 0.5 + 2.0, bar.y + 4.0, tw - 4.0, bar.height - 8.0, 27.0, alpha(self.secondary_container(), 0.95));
        for t in Tab::ALL {
            let cx = self.tab_cx(t);
            let col = if t == self.tab { self.on_secondary_container() } else { self.ink2() };
            tab_icon(&mut cv, t, cx, bar.y + 22.0, col);
            text.draw(cv.pm, cv.s, t.label(), cx - tw * 0.5, bar.y + 46.0, tw, 11.0, 600, col, Align::Center);
        }

        // menu items
        if let Some(menu) = self.menu {
            let f = frame(menu);
            let full = MENU_ITEM * MENU_ITEMS.len() as f32 + 16.0;
            let a = ((f.height / full - 0.45) / 0.45).clamp(0.0, 1.0);
            if a > 0.0 {
                for (i, label) in MENU_ITEMS.iter().enumerate() {
                    let cy = f.y + 8.0 + MENU_ITEM * (i as f32 + 0.5);
                    text.draw(cv.pm, cv.s, label, f.x + 20.0, cy, f.width - 40.0, 17.0, 400, alpha(ink, a), if MIRROR { Align::Left } else { Align::Right });
                    if i + 1 < MENU_ITEMS.len() { cv.rr(f.x + 20.0, cy + MENU_ITEM * 0.5 - 0.25, f.width - 40.0, 0.5, 0.0, alpha(self.sep(), a)); }
                }
            }
        }
    }
}

fn ping_color(p: u32) -> Rgba { if p < 80 { [52, 199, 89, 255] } else if p < 150 { [255, 149, 0, 255] } else { [255, 59, 48, 255] } }

fn tab_icon(cv: &mut Canvas, t: Tab, cx: f32, cy: f32, c: Rgba) {
    let w = 1.9;
    match t {
        Tab::Connect => {
            let pts: Vec<(f32, f32)> = (0..=24).map(|i| { let a = (45.0 + 270.0 * i as f32 / 24.0).to_radians(); (cx + 8.0 * a.sin(), cy - 8.0 * a.cos() + 1.0) }).collect();
            cv.poly(&pts, false, w, c);
            cv.poly(&[(cx, cy - 10.0), (cx, cy - 1.0)], false, w, c);
        }
        Tab::Servers => {
            cv.ring(cx, cy, 9.5, w, c);
            let el: Vec<(f32, f32)> = (0..=36).map(|i| { let a = i as f32 / 36.0 * std::f32::consts::TAU; (cx + 4.2 * a.cos(), cy + 9.5 * a.sin()) }).collect();
            cv.poly(&el, true, w * 0.8, c);
            cv.poly(&[(cx - 9.5, cy), (cx + 9.5, cy)], false, w * 0.8, c);
        }
        Tab::Tools => {
            for (i, (k, y)) in [(0.3, -6.0), (0.7, 0.0), (0.45, 6.0)].into_iter().enumerate() {
                let _ = i;
                cv.poly(&[(cx - 10.0, cy + y), (cx + 10.0, cy + y)], false, w, c);
                cv.circle(cx - 10.0 + 20.0 * k, cy + y, 3.2, c);
            }
        }
        Tab::Settings => {
            cv.ring(cx, cy, 3.6, w, c);
            cv.ring(cx, cy, 8.0, w, c);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                cv.poly(&[(cx + 9.5 * a.cos(), cy + 9.5 * a.sin()), (cx + 12.0 * a.cos(), cy + 12.0 * a.sin())], false, w, c);
            }
        }
    }
}
