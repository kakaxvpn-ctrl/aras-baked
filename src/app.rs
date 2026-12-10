//! Aras: an Xray-core client UI. Fake data only: nothing here talks to Xray yet.
//!
//! Layers (see the liquid-rust-ios-apps skill):
//!   1. `draw_content`  -> everything opaque: background, server cards, grouped lists (never glass)
//!   2. liquid-rust     -> glass only: header buttons, subscription chip, slide-to-connect bar, drawer, menus
//!   3. `draw_labels`   -> glyphs and text on top of the glass
//! The layout is left-to-right (English), drawn directly in a 402 pt wide design space.

use crate::logic::{bus::{self, Ext}, demo, engine::{Core, Engine, Event, MockCore, NullPlatform, Platform, State}, link, store::Store, xray::Opts};
use std::sync::Arc;
use crate::canvas::{alpha, mix, Canvas, Rgba};
use crate::text::{Align, Text};
use liquid_rust::{Color, Glass, GlassId, Material, Rect, Scene, Shape, Spring, Vec2};
use tiny_skia::Pixmap;

pub const W: f32 = 402.0;
/// Design height of the screen in points. 874 is the reference iPhone; the Android host sets the real one
/// (call [`set_h`] before `App::new`) so the slide bar always sits at the bottom of any phone.
pub const H: f32 = 874.0;
static H_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x445a_8000); // 874.0
pub fn h() -> f32 { f32::from_bits(H_BITS.load(std::sync::atomic::Ordering::Relaxed)) }
pub fn set_h(v: f32) { H_BITS.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed); }

const MX: f32 = 16.0; // side margin, 8 pt grid
const CW: f32 = 370.0; // card / group width
const CARD_H: f32 = 80.0;
const CARD_SEL_H: f32 = 144.0;
const ACT_Y: f32 = 88.0;
const ACT_H: f32 = 44.0;
const ACT_X: f32 = 32.0;
const ACT_GAP: f32 = 8.0;
const ACT_W: f32 = (CW - 32.0 - 16.0) / 3.0;
const HDR_Y: f32 = 48.0;
const BTN: f32 = 36.0;
const TRACK_W: f32 = 370.0;
const TRACK_H: f32 = 60.0;
const KNOB: f32 = 60.0;
const DRAWER_W: f32 = 270.0;
const POP_W: f32 = 224.0;
const POP_ITEM: f32 = 40.0;
fn slider_y() -> f32 { h() - 30.0 - TRACK_H }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Configs, PerApp, Routing, Logs, Settings, About }
impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Configs, Tab::PerApp, Tab::Routing, Tab::Logs, Tab::Settings, Tab::About];
    fn title(self) -> &'static str {
        match self { Tab::Configs => "Config", Tab::PerApp => "Per-app proxy", Tab::Routing => "Routing", Tab::Logs => "Logs", Tab::Settings => "Settings", Tab::About => "About" }
    }
    /// Icons of the glass capsule in the top-right corner.
    fn cap_icons(self) -> &'static [&'static str] {
        match self {
            Tab::Configs => &["search-outline", "add-outline", "ellipsis-vertical"],
            Tab::PerApp => &["search-outline"],
            Tab::Routing => &["add-outline"],
            Tab::Logs => &["copy-outline", "trash-outline"],
            _ => &[],
        }
    }
}
const NAV: [(&str, &str, Tab); 5] = [
    ("Configs", "layers-outline", Tab::Configs),
    ("Per-app proxy", "hardware-chip-outline", Tab::PerApp),
    ("Routing", "git-branch-outline", Tab::Routing),
    ("Logs", "time-outline", Tab::Logs),
    ("Settings", "settings-outline", Tab::Settings),
];
const ADD_ITEMS: [(&str, &str); 4] = [("Scan QR code", "qr-code-outline"), ("Import from clipboard", "clipboard-outline"), ("Add subscription", "link-outline"), ("Create manually", "create-outline")];
const MORE_ITEMS: [(&str, &str); 4] = [("Test all latency", "speedometer-outline"), ("Sort by ping", "swap-vertical-outline"), ("Remove unreachable", "trash-outline"), ("Update subscriptions", "refresh-outline")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Conn { Off, Connecting(f32), On(f32) }

/// One card, derived from a stored `Profile`.
#[derive(Clone)]
pub struct Server {
    pub id: u64, pub name: String, pub host: String, pub proto: &'static str, pub transport: String, pub security: String,
    /// Milliseconds; 0 = timeout or not tested.
    pub ping: u32, pub code: String, pub hue: Rgba, pub group: usize,
}
const HUES: [Rgba; 10] = [[255, 149, 0, 255], [255, 59, 48, 255], [255, 45, 85, 255], [52, 199, 89, 255], [0, 122, 255, 255], [175, 82, 222, 255],
    [0, 199, 190, 255], [255, 184, 0, 255], [50, 173, 230, 255], [88, 86, 214, 255]];
fn hue_of(s: &str) -> Rgba { HUES[s.bytes().fold(7usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize)) % HUES.len()] }
/// Two-letter country code if the name carries a flag emoji (regional indicators), else empty.
fn code_of(name: &str) -> String {
    let ri: Vec<char> = name.chars().filter(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c)).take(2).map(|c| (b'A' + (c as u32 - 0x1F1E6) as u8) as char).collect();
    if ri.len() == 2 { return ri.into_iter().collect(); }
    String::new()
}
fn initials(name: &str) -> String { name.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase() }
thread_local! { static GROUP_NAMES: std::cell::RefCell<Vec<String>> = Default::default(); }
fn group_count() -> usize { GROUP_NAMES.with(|g| g.borrow().len().clamp(1, 3)) }
fn group_name(i: usize) -> String { GROUP_NAMES.with(|g| g.borrow().get(i).cloned().unwrap_or_default()) }

const APPS: [(&str, &str, &str, Rgba); 10] = [
    ("Telegram", "T", "org.telegram.messenger", [38, 150, 220, 255]),
    ("Chrome", "C", "com.android.chrome", [66, 133, 244, 255]),
    ("Instagram", "I", "com.instagram.android", [214, 41, 118, 255]),
    ("YouTube", "Y", "com.google.android.youtube", [235, 40, 40, 255]),
    ("WhatsApp", "W", "com.whatsapp", [37, 190, 98, 255]),
    ("Spotify", "S", "com.spotify.music", [29, 170, 80, 255]),
    ("Gmail", "G", "com.google.android.gm", [225, 80, 60, 255]),
    ("Maps", "M", "com.google.android.apps.maps", [52, 168, 83, 255]),
    ("Play Store", "P", "com.android.vending", [0, 150, 136, 255]),
    ("Bank", "B", "ir.bank.mobile", [100, 100, 120, 255]),
];
const PRESETS: [(&str, &str); 4] = [("Bypass LAN & Iran", "Local and Iranian traffic goes direct"), ("Global proxy", "Everything goes through the proxy"), ("Bypass LAN & China", "Local and Chinese traffic goes direct"), ("Block ads only", "Only ads and trackers are blocked")];
const RULES: [(&str, &str, &str, Rgba); 5] = [
    ("geosite:category-ads-all", "Ads and trackers", "Block", [235, 70, 60, 255]),
    ("geoip:private", "LAN and local addresses", "Direct", [38, 150, 80, 255]),
    ("geosite:ir · geoip:ir", "Iranian sites and IPs", "Direct", [38, 150, 80, 255]),
    ("domain:github.com", "Always through the proxy", "Proxy", [51, 85, 224, 255]),
    ("geosite:google", "Google services", "Proxy", [51, 85, 224, 255]),
];
/// Ping value meaning "tested, no answer" (0 = not tested yet).
pub const TIMEOUT: u32 = 9999;
const STRATEGIES: [&str; 3] = ["AsIs", "IPIfNonMatch", "IPOnDemand"];
/// (time, level 0 debug / 1 info / 2 warning / 3 error, message)
const LOGS: [(&str, u8, &str); 22] = [
    ("09:35:02", 1, "core: Xray 1.8.24 started"),
    ("09:35:02", 1, "config: 7 outbounds, 5 routing rules"),
    ("09:35:02", 0, "dns: remote 1.1.1.1 (DoH), local system"),
    ("09:35:03", 1, "inbound: socks 127.0.0.1:10808"),
    ("09:35:03", 1, "inbound: http 127.0.0.1:10809"),
    ("09:35:03", 1, "tun: interface up, mtu 1500"),
    ("09:35:04", 1, "vless: Frankfurt · Hetzner handshake ok"),
    ("09:35:04", 0, "reality: server name www.microsoft.com"),
    ("09:35:11", 1, "routing: api.telegram.org -> proxy"),
    ("09:35:11", 1, "routing: 192.168.1.20 -> direct"),
    ("09:35:14", 0, "sniffing: tls, domain youtube.com"),
    ("09:35:19", 2, "dns: slow answer from 1.1.1.1 (812 ms)"),
    ("09:35:26", 1, "routing: ads.example.net -> block"),
    ("09:35:31", 3, "vmess: Amsterdam 03 timeout after 5 s"),
    ("09:35:31", 2, "balancer: switching to Frankfurt · Hetzner"),
    ("09:35:40", 1, "subscription: import sub updated, 5 configs"),
    ("09:35:48", 0, "mux: 4 streams on one connection"),
    ("09:36:02", 1, "routing: github.com -> proxy"),
    ("09:36:15", 2, "tls: certificate expires in 6 days"),
    ("09:36:21", 3, "hysteria2: Helsinki Backup unreachable"),
    ("09:36:30", 1, "stats: up 1.8 MB/s, down 12.4 MB/s"),
    ("09:36:45", 1, "dns: cache 214 entries"),
];

// ---- settings state ----
const F_N: usize = 12;
const F_AUTOCONNECT: usize = 0;
const F_NOTIF: usize = 1;
const F_KILL: usize = 2;
const F_IPV6: usize = 3;
const F_LAN: usize = 4;
const F_ADS: usize = 5;
const F_MUX: usize = 6;
const F_FRAG: usize = 7;
const F_SNIFF: usize = 8;
const F_INSECURE: usize = 9;
const F_FAKEDNS: usize = 10;
const F_AUTOUPD: usize = 11;
const FLAG_DEFAULT: [bool; F_N] = [false, true, true, false, false, true, false, true, true, false, false, true];
const C_MODE: usize = 0;
const C_LOG: usize = 1;
const C_FP: usize = 2;
const C_DNS: usize = 3;
const C_LANG: usize = 4;
const C_UPD: usize = 5;
const CHOICES: [&[&str]; 6] = [
    &["VPN", "Proxy only"], &["None", "Error", "Warning", "Info", "Debug"], &["Chrome", "Firefox", "Safari", "Randomized"],
    &["Cloudflare", "Google", "Quad9", "Custom"], &["English", "Persian", "Russian", "Chinese"], &["6 hours", "12 hours", "24 hours", "Manual"],
];
const CHOICE_DEFAULT: [u8; 6] = [0, 3, 0, 0, 0, 2];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    None, Select(usize), Group(usize), Delete(usize), Share(usize), Edit(usize),
    Flag(usize), Cycle(usize), Dark, ReduceTransparency, ReduceMotion,
    App(usize), AppMode(bool), Preset(usize), Rule(usize), Strategy(usize), LogFilter(usize),
    FxBar, FxMore, FxMenu, FxEdge, FxFps, FxStrength, FxQuality, FxUpscale,
}

enum Lead { None, Icon(&'static str, Rgba), Letter(String, Rgba), Dot(Rgba) }
enum Trail { None, Toggle(bool), Value(String), Chevron, ValueChevron(String), Check(bool), Badge(&'static str, Rgba, bool) }
struct Row { title: String, sub: Option<String>, lead: Lead, trail: Trail, act: Act, h: f32 }
enum Item {
    Header(&'static str), Card(usize, bool), Group(Vec<Row>), Segment(Vec<(&'static str, Act)>, usize),
    Status, Hero, Spacer(f32), Note(&'static str),
}
fn item_h(it: &Item) -> f32 {
    match it {
        Item::Header(_) => 30.0, Item::Card(_, sel) => (if *sel { CARD_SEL_H } else { CARD_H }) + 8.0, Item::Group(r) => r.iter().map(|r| r.h).sum::<f32>() + 16.0,
        Item::Segment(..) => 52.0, Item::Status => 114.0, Item::Hero => 176.0, Item::Spacer(h) => *h, Item::Note(_) => 30.0,
    }
}

/// Test switches for the Liquid glass cost: every glass group can be turned off (flat instead).
#[derive(Clone, Copy, Debug)]
pub struct Fx { pub bar: bool, pub more: bool, pub menu: bool, pub edge: bool, pub fps: bool, pub strength: u8, pub quality: u8, pub upscale: u8 }
impl Default for Fx { fn default() -> Self { Self { bar: true, more: true, menu: true, edge: true, fps: false, strength: 4, quality: 1, upscale: 0 } } }
impl Fx {
    pub const STRENGTHS: [u32; 5] = [0, 25, 50, 75, 100];
    /// Render resolution cap, in pixels per point (0 = native). The Android host reads this.
    pub const QUALITY: [f32; 4] = [1.5, 2.0, 2.5, 0.0];
    pub const QUALITY_NAMES: [&'static str; 4] = ["Low", "Medium", "High", "Native"];
    pub fn k(&self) -> f32 { Self::STRENGTHS[self.strength as usize] as f32 / 100.0 }
    pub const UPSCALE_NAMES: [&'static str; 2] = ["Off", "FSR"];
    pub fn px_per_pt(&self) -> f32 { Self::QUALITY[self.quality as usize] }
}

type LayerKey = (u8, bool, bool, u32, u32);

pub struct App {
    /// Edge fades over the lists: static per tab group/theme/scale, so rendered once and blended.
    top_cache: std::cell::RefCell<Option<(LayerKey, Pixmap, Vec<(u32, u32)>)>>,
    pub fx: Fx,
    /// What the host actually renders (set by the Android host): shown in the test section.
    pub diag: String,
    /// "58 fps  4.1 ms", filled in by the host while it is drawing frames; shown when `fx.fps` is on.
    pub fps_text: String,
    quality_changed: bool,
    pub scene: Scene,
    pub tab: Tab,
    pub conn: Conn,
    pub dark: bool,
    pub selected: usize,
    group: usize,
    order: Vec<usize>,
    flags: [bool; F_N],
    choices: [u8; 6],
    /// Real backend: stored profiles, settings, connection engine. In previews it holds demo data and the handshake is simulated.
    pub store: Store,
    pub engine: Engine,
    live: bool,
    servers: Vec<Server>,
    apps: Vec<(String, String)>,
    toast: Option<(String, f32)>,
    order_ids: Vec<u64>,
    busy: f32,
    bypass: bool,
    preset: usize,
    strategy: usize,
    rules_on: [bool; 5],
    log_filter: usize,
    logs_cleared: bool,
    pub scroll: f32,
    /// True: the fake handshake finishes by itself after 1.6 s. False: wait for `set_connected()` (a real core).
    pub auto_connect: bool,
    time: f32,
    // glass
    menu_btn: Option<GlassId>,
    top_cap: Option<GlassId>,
    chip: Option<GlassId>,
    slider: Option<GlassId>,
    drawer: Option<GlassId>,
    pop: Option<GlassId>,
    pop_kind: u8, // 1 add, 2 more
    flat_drawer: bool,
    flat_pop: bool,
    btn_gone: bool,
    hdr_vis: bool,
    idle: f32,
    strip: std::cell::RefCell<Option<((u8, bool, u32, u32), Pixmap)>>,
    strip_stale: std::cell::Cell<bool>,
    /// Rows below this y (in the coordinates being drawn) are skipped. Infinite while building the tall strip.
    cull_to: std::cell::Cell<f32>,
    drawer_a: f32,
    chip_x: f32,
    chip_w: f32,
    knob: f32,
    drag: bool,
    nudge: f32,
    content_dirty: bool,
}

/// Rough chip geometry (x, width) of subscription chip `i`: the glass and its label use the same numbers.
fn chip_geom(i: usize) -> (f32, f32) {
    let mut x = MX;
    for g in 0..group_count() {
        let w = (group_name(g).chars().count() + 4) as f32 * 6.9 + 32.0;
        if g == i { return (x, w); }
        x += w + 6.0;
    }
    (x, 100.0)
}

impl App {
    pub fn new(dark: bool) -> Self {
        let mut scene = Scene::new();
        scene.appearance.dark = dark;
        scene.appearance.transparency = 0.12;
        scene.appearance.adapt_to_content = false; // 0.2.6 has no ink read-back: glass follows the scheme
        let mut app = Self {
            top_cache: Default::default(), fx: Fx::default(), diag: String::from("desktop"), fps_text: String::new(), quality_changed: false,
            scene, tab: Tab::Configs, conn: Conn::Off, dark, selected: 0, group: 0, order: vec![],
            flags: FLAG_DEFAULT, choices: CHOICE_DEFAULT, store: demo::store(), engine: Engine::new(Arc::new(MockCore::default()), Arc::new(NullPlatform::default())), live: false, servers: vec![],
            apps: APPS.iter().map(|a| (a.2.to_string(), a.0.to_string())).collect(), toast: None, order_ids: vec![], busy: 0.0,
            bypass: false, preset: 0, strategy: 1, rules_on: [true; 5], log_filter: 0, logs_cleared: false,
            scroll: 0.0, auto_connect: true, time: 0.0,
            menu_btn: None, top_cap: None, chip: None, slider: None, drawer: None, pop: None, pop_kind: 0,
            flat_drawer: false, flat_pop: false, btn_gone: false, hdr_vis: true, idle: 1.0, strip: Default::default(), strip_stale: std::cell::Cell::new(true), cull_to: std::cell::Cell::new(f32::INFINITY), drawer_a: 0.0, chip_x: 12.0, chip_w: 100.0, knob: 0.0, drag: false, nudge: 0.0, content_dirty: true,
        };
        app.refresh();
        app.sync_glass();
        let (x, w) = chip_geom(0);
        app.chip_x = x;
        app.chip_w = w;
        app
    }

    // ---------- geometry ----------
    fn menu_rect() -> Rect { Rect::new(MX, HDR_Y, BTN, BTN) }
    fn cap_rect(tab: Tab) -> Option<Rect> {
        let n = tab.cap_icons().len();
        if n == 0 { return None; }
        let w = BTN + (n as f32 - 1.0) * 46.0;
        Some(Rect::new(W - MX - w, HDR_Y, w, BTN))
    }
    fn slider_rect() -> Rect { Rect::new((W - TRACK_W) * 0.5, slider_y(), TRACK_W, TRACK_H) }
    fn drawer_rect() -> Rect { Rect::new(10.0, 54.0, DRAWER_W, h() - 54.0 - 35.0) }
    fn pop_items(&self) -> &'static [(&'static str, &'static str); 4] { if self.pop_kind == 1 { &ADD_ITEMS } else { &MORE_ITEMS } }
    fn pop_rect(&self) -> Rect {
        let c = Self::cap_rect(Tab::Configs).unwrap_or(Self::menu_rect());
        Rect::new(W - MX - POP_W, c.y + c.height + 8.0, POP_W, POP_ITEM * 4.0 + 16.0)
    }
    fn chip_rect(&self) -> Rect { Rect::new(self.chip_x, 100.0, self.chip_w, 36.0) }
    /// Where the list starts under the pinned header.
    fn origin(&self) -> f32 { if self.tab == Tab::Configs { 156.0 } else { 104.0 } }
    fn top_solid(&self) -> f32 { if self.tab == Tab::Configs { 144.0 } else { 96.0 } }

    // ---------- theme ----------
    fn pick(&self, l: Rgba, d: Rgba) -> Rgba { if self.dark { d } else { l } }
    fn bg(&self) -> Rgba { self.pick([241, 242, 251, 255], [14, 16, 24, 255]) }
    fn ink(&self) -> Rgba { self.pick([20, 22, 32, 255], [236, 237, 245, 255]) }
    fn ink2(&self) -> Rgba { self.pick([96, 100, 118, 255], [150, 154, 174, 255]) }
    fn card(&self) -> Rgba { self.pick([255, 255, 255, 255], [26, 28, 40, 255]) }
    fn card_edge(&self) -> Rgba { self.pick([226, 228, 241, 255], [40, 43, 58, 255]) }
    fn card_sel(&self) -> Rgba { self.pick([225, 231, 253, 255], [30, 40, 84, 255]) }
    fn sep(&self) -> Rgba { self.pick([232, 233, 243, 255], [42, 45, 60, 255]) }
    fn primary(&self) -> Rgba { self.pick([51, 85, 224, 255], [124, 152, 255, 255]) }
    fn green(&self) -> Rgba { self.pick([38, 150, 80, 255], [110, 210, 140, 255]) }
    fn flat_glass(&self) -> Rgba { self.pick([255, 255, 255, 255], [44, 47, 64, 255]) }
    /// Soft tinted pill: (background, text) for a base colour.
    fn pill(&self, c: Rgba) -> (Rgba, Rgba) {
        if self.dark { (alpha(c, 0.26), mix(c, [255, 255, 255, 255], 0.45)) } else { (alpha(c, 0.14), mix(c, [0, 0, 0, 255], 0.40)) }
    }
    fn ping_color(p: u32) -> Rgba { if p == 0 || p >= 250 { [214, 50, 130, 255] } else if p < 100 { [38, 150, 80, 255] } else { [214, 120, 20, 255] } }
    fn proto_color(p: &str) -> Rgba {
        match p { "VLESS" => [51, 85, 224, 255], "VMESS" => [140, 80, 200, 255], "TROJAN" => [30, 150, 142, 255], "HYSTERIA2" => [214, 50, 130, 255],
                  "MIERU" => [176, 110, 30, 255], "SHADOWSOCKS" => [0, 130, 200, 255], _ => [110, 114, 130, 255] }
    }

    // ---------- glass ----------
    fn gm(&self, m: Material) -> Material {
        let k = self.fx.k();
        Material { refraction: m.refraction * k, depth: m.depth * k, dispersion: m.dispersion * k, splay: m.splay * k, specular: m.specular * k, rim: m.rim * k, ..m }
    }
    fn glass() -> Material {
        Material { refraction: 1.0, depth: 72.0, dispersion: 0.4, frost: 1.0, splay: 0.18, specular: 0.7, rim: 0.12, rim_shade: 0.16, hairline: 0.06, edge: 0.10,
                   shadow: liquid_rust::Shadow { offset_y: 10.0, blur: 22.0, opacity: 0.07 }, ..Material::clear() }
    }
    fn btn_material(&self) -> Material {
        self.gm(Material { frost: 9.0, tint: Some(Color::hex(0xFFFFFF).with_alpha(if self.dark { 0.0 } else { 0.40 })), ..Self::glass() })
    }
    fn chip_material(&self) -> Material {
        self.gm(Material { frost: 9.0, tint: Some(Color::hex(0x3355E0).with_alpha(if self.dark { 0.30 } else { 0.22 })), ..Self::glass() })
    }
    fn slider_material(&self) -> Material {
        let m = Material { frost: 12.0, ..Self::glass() };
        match self.conn {
            Conn::On(_) => self.gm(m).tint(Color::hex(0x26A050).with_alpha(0.40)),
            Conn::Connecting(_) => self.gm(m).tint(Color::hex(0x3355E0).with_alpha(0.32)),
            Conn::Off => self.gm(Material { tint: Some(Color::hex(0xFFFFFF).with_alpha(if self.dark { 0.0 } else { 0.35 })), ..m }),
        }
    }
    fn panel_material(&self) -> Material {
        self.gm(Material { frost: 16.0, depth: 52.0, specular: 0.95, rim: 0.2, shadow: liquid_rust::Shadow { offset_y: 14.0, blur: 34.0, opacity: 0.22 },
                           tint: Some(Color::hex(0xFFFFFF).with_alpha(if self.dark { 0.0 } else { 0.55 })), ..Self::glass() })
    }

    /// Rebuilds every glass of the scene for the current tab and test switches.
    /// Glass is created and removed, never hidden: a switched-off element costs nothing on the GPU.
    fn sync_glass(&mut self) {
        for id in [self.drawer.take(), self.pop.take(), self.menu_btn.take()].into_iter().flatten() { self.scene.remove(id); }
        self.flat_drawer = false;
        self.flat_pop = false;
        self.btn_gone = false;
        self.pop_kind = 0;
        if self.fx.more && self.hdr_vis { self.menu_btn = Some(self.scene.add(Glass::new(Self::menu_rect()).shape(Shape::Capsule).material(self.btn_material()).interactive())); }
        self.build_chrome();
        self.dirty();
    }

    /// Header (menu button, capsule, chip) hides the moment a scroll starts and returns right after it stops.
    fn set_header(&mut self, vis: bool) {
        if self.hdr_vis == vis || self.menu_open() { return; }
        self.hdr_vis = vis;
        self.dirty();
        if vis {
            if self.fx.more && self.menu_btn.is_none() { self.menu_btn = Some(self.scene.add(Glass::new(Self::menu_rect()).shape(Shape::Capsule).material(self.btn_material()).interactive())); }
            self.build_chrome();
        } else {
            for id in [self.menu_btn.take(), self.top_cap.take(), self.chip.take()].into_iter().flatten() { self.scene.remove(id); }
        }
    }

    /// The glass that sits on the page (not the menu button / drawer): header capsule, chip, slide bar.
    fn build_chrome(&mut self) {
        for id in [self.top_cap.take(), self.chip.take(), self.slider.take()].into_iter().flatten() { self.scene.remove(id); }
        let fx = self.fx;
        if fx.more && self.hdr_vis {
            if let Some(r) = Self::cap_rect(self.tab) {
                self.top_cap = Some(self.scene.add(Glass::new(r).shape(Shape::Capsule).material(self.btn_material()).interactive()));
            }
            if self.tab == Tab::Configs {
                self.chip = Some(self.scene.add(Glass::new(self.chip_rect()).shape(Shape::Capsule).material(self.chip_material()).z(1)));
            }
        }
        if fx.bar && self.tab == Tab::Configs {
            self.slider = Some(self.scene.add(Glass::new(Self::slider_rect()).shape(Shape::Capsule).material(self.slider_material())));
        }
    }

    fn restyle(&mut self) {
        let sp = Spring::new(0.25, 0.0);
        if let Some(m) = self.menu_btn { self.scene.set_material_with(m, self.btn_material(), sp); }
        if let Some(m) = self.top_cap { self.scene.set_material_with(m, self.btn_material(), sp); }
        if let Some(m) = self.chip { self.scene.set_material_with(m, self.chip_material(), sp); }
        if let Some(m) = self.slider { self.scene.set_material_with(m, self.slider_material(), sp); }
        if let Some(m) = self.drawer { self.scene.set_material_with(m, self.panel_material(), sp); }
        if let Some(m) = self.pop { self.scene.set_material_with(m, self.panel_material(), sp); }
        self.dirty();
    }

    // ---------- settings persistence ----------
    /// Settings worth keeping across launches, as `key=value` lines.
    pub fn prefs(&self) -> String {
        let f = &self.fx;
        let b = |v: bool| if v { '1' } else { '0' };
        let bits = |a: &[bool]| a.iter().map(|v| b(*v)).collect::<String>();
        let ch: String = self.choices.iter().map(|c| char::from(b'0' + *c)).collect();
        format!("dark={}\nrt={}\nrm={}\nselected={}\ngroup={}\nflags={}\nchoices={}\nbypass={}\npreset={}\nstrategy={}\nrules={}\nbar={}\nmore={}\nmenu={}\nedge={}\nfps={}\nstrength={}\nquality={}\nupscale={}\n",
            b(self.dark), b(self.scene.appearance.reduce_transparency), b(self.scene.appearance.reduce_motion), self.selected, self.group,
            bits(&self.flags), ch, b(self.bypass), self.preset, self.strategy, bits(&self.rules_on),
            b(f.bar), b(f.more), b(f.menu), b(f.edge), b(f.fps), f.strength, f.quality, f.upscale)
    }

    /// Restores `prefs()` output. Unknown or broken lines are ignored.
    pub fn load_prefs(&mut self, text: &str) {
        fn bits(v: &str, out: &mut [bool]) { for (i, c) in v.trim().chars().take(out.len()).enumerate() { out[i] = c == '1'; } }
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let n: usize = v.trim().parse().unwrap_or(0);
            let on = v.trim() == "1";
            match k {
                "dark" => self.set_dark(on),
                "rt" => self.scene.appearance.reduce_transparency = on,
                "rm" => self.scene.appearance.reduce_motion = on,
                "selected" => if !self.live && n < self.servers.len() { self.selected = n; },
                "group" => if n < 3 { self.group = n; },
                "flags" => bits(v, &mut self.flags),
                "choices" => for (i, c) in v.trim().chars().take(6).enumerate() {
                    if let Some(d) = c.to_digit(10) { if (d as usize) < CHOICES[i].len() { self.choices[i] = d as u8; } }
                },
                "bypass" => self.bypass = on,
                "preset" => if n < PRESETS.len() { self.preset = n; },
                "strategy" => if n < 3 { self.strategy = n; },
                "rules" => bits(v, &mut self.rules_on),
                "bar" => self.fx.bar = on,
                "more" => self.fx.more = on,
                "menu" => self.fx.menu = on,
                "edge" => self.fx.edge = on,
                "fps" => self.fx.fps = on,
                "strength" => self.fx.strength = n.min(4) as u8,
                "quality" => self.fx.quality = n.min(3) as u8,
                "upscale" => self.fx.upscale = n.min(1) as u8,
                _ => {}
            }
        }
        let (x, w) = chip_geom(self.group);
        self.chip_x = x;
        self.chip_w = w;
        self.sync_glass();
        self.restyle();
        self.dirty();
    }

    fn dirty(&mut self) { self.content_dirty = true; self.strip_stale.set(true); }
    pub fn sync_glass_pub(&mut self) { self.sync_glass(); }
    pub fn take_quality_changed(&mut self) -> bool { std::mem::take(&mut self.quality_changed) }
    pub fn take_content_dirty(&mut self) -> bool { std::mem::take(&mut self.content_dirty) }
    /// Forces the next frame to redraw the content layer (after the window or its size changed).
    pub fn invalidate_content(&mut self) { self.dirty(); }
    pub fn menu_open(&self) -> bool { self.drawer.is_some() || self.pop.is_some() || self.flat_drawer || self.flat_pop }

    /// Changes whenever the label layer would look different. The host skips redrawing and re-uploading
    /// the (full-size) label texture while it stays the same, e.g. during a plain scroll.
    pub fn overlay_stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.tab as u8, self.dark, self.group, self.pop_kind, self.flat_drawer, self.flat_pop, self.log_filter, self.hdr_vis).hash(&mut h);
        let f = &self.fx;
        (f.bar, f.more, f.menu, f.strength, f.upscale).hash(&mut h);
        match self.conn { Conn::Off => 0u32, Conn::Connecting(t) => 1 + (t * 30.0) as u32, Conn::On(_) => 100_000 }.hash(&mut h);
        (self.knob.to_bits(), self.nudge.to_bits(), self.chip_x.to_bits(), self.chip_w.to_bits(), self.drawer_a.to_bits()).hash(&mut h);
        self.diag.hash(&mut h);
        if self.fx.fps { self.fps_text.hash(&mut h); }
        if let Some((m, t)) = &self.toast { m.hash(&mut h); ((t * 10.0) as u32).hash(&mut h); }
        self.fx.fps.hash(&mut h);
        for id in [self.menu_btn, self.top_cap, self.chip, self.slider, self.drawer, self.pop].into_iter().flatten() {
            if let Some(r) = self.scene.current_frame(id) { (r.x.to_bits(), r.y.to_bits(), r.width.to_bits(), r.height.to_bits()).hash(&mut h); }
        }
        h.finish()
    }

    // ---------- input ----------
    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.scene.appearance.dark = dark;
        self.dirty();
    }
    pub fn scroll_by(&mut self, dy: f32) { self.set_scroll(self.scroll + dy); }
    pub fn set_scroll(&mut self, y: f32) {
        let max = self.max_scroll();
        let y = y.clamp(0.0, max);
        if y != self.scroll { self.scroll = y; self.content_dirty = true; self.idle = 0.0; self.set_header(false); }
    }
    pub fn select_tab(&mut self, t: Tab) {
        if self.drawer.is_some() || self.flat_drawer { self.close_drawer(); }
        if self.tab == t { return; }
        self.tab = t;
        self.scroll = 0.0;
        self.dirty();
        self.build_chrome();
    }
    pub fn max_scroll(&self) -> f32 {
        let pad = if self.tab == Tab::Configs { 128.0 } else { 70.0 };
        (self.content_height() + pad - h()).max(0.0)
    }
    fn content_height(&self) -> f32 { self.origin() + self.items().iter().map(item_h).sum::<f32>() }

    /// A tap (down+up) at `p` in points. Returns true if anything reacted.
    pub fn tap(&mut self, p: Vec2) -> bool {
        let hit = if self.menu_open() { None } else { self.scene.pointer_down(p) };
        self.scene.pointer_up();
        self.activate(p, hit)
    }

    /// Slide-to-connect: finger down on the left end of the bar (only while off).
    pub fn slider_down(&mut self, p: Vec2) -> bool {
        if self.tab != Tab::Configs || self.menu_open() || !matches!(self.conn, Conn::Off) { return false; }
        let t = Self::slider_rect();
        if p.x >= t.x && p.x <= t.x + KNOB + 36.0 && p.y >= t.y - 6.0 && p.y <= t.y + t.height + 6.0 { self.drag = true; return true; }
        false
    }
    pub fn slider_move(&mut self, p: Vec2) {
        if !self.drag { return; }
        let t = Self::slider_rect();
        self.knob = ((p.x - t.x - 4.0 - KNOB * 0.5) / (t.width - 8.0 - KNOB)).clamp(0.0, 1.0);
    }
    pub fn slider_up(&mut self) {
        if !self.drag { return; }
        self.drag = false;
        if self.knob > 0.8 { self.toggle_conn(); } else if self.knob < 0.05 { self.nudge = 1.0; }
    }

    /// Runs a tap's effect. `hit` is what `scene.pointer_down(p)` returned (windowed hosts call
    /// pointer_down on press for the glass press feedback, and this on release).
    pub fn activate(&mut self, p: Vec2, _hit: Option<GlassId>) -> bool {
        // 1. drawer: items navigate, anything else closes it
        if self.drawer.is_some() || self.flat_drawer {
            let r = Self::drawer_rect();
            if p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y && p.y <= r.y + r.height {
                if p.y > r.y + r.height - 60.0 { self.select_tab(Tab::About); }
                else if p.y > r.y + 88.0 {
                    let i = ((p.y - r.y - 88.0) / 50.0) as usize;
                    if i < NAV.len() { self.select_tab(NAV[i].2); }
                }
                return true;
            }
            self.close_drawer();
            return true;
        }
        // 2. popover menu
        if self.pop.is_some() || self.flat_pop {
            let r = self.pop_rect();
            let kind = self.pop_kind;
            if p.x >= r.x && p.x <= r.x + r.width && p.y >= r.y + 8.0 && p.y < r.y + 8.0 + POP_ITEM * 4.0 {
                let i = ((p.y - r.y - 8.0) / POP_ITEM) as usize;
                self.pop_action(kind, i);
            }
            self.close_pop();
            return true;
        }
        // 3. header
        let mr = Self::menu_rect();
        if self.hdr_vis && p.x >= mr.x - 6.0 && p.x <= mr.x + mr.width + 6.0 && p.y >= mr.y - 6.0 && p.y <= mr.y + mr.height + 6.0 { self.open_drawer(); return true; }
        if let Some(cr) = Self::cap_rect(self.tab).filter(|_| self.hdr_vis) {
            if p.x >= cr.x - 6.0 && p.x <= cr.x + cr.width + 6.0 && p.y >= cr.y - 6.0 && p.y <= cr.y + cr.height + 6.0 {
                let n = self.tab.cap_icons().len();
                let i = (((p.x - cr.x).max(0.0) / cr.width * n as f32) as usize).min(n - 1);
                match (self.tab, i) {
                    (Tab::Configs, 1) => self.open_pop(1),
                    (Tab::Configs, 2) => self.open_pop(2),
                    (Tab::Logs, 1) => { self.logs_cleared = true; self.dirty(); }
                    _ => {}
                }
                return true;
            }
        }
        // 4. subscription chips
        if self.hdr_vis && self.tab == Tab::Configs && p.y >= 94.0 && p.y <= 142.0 {
            for g in 0..group_count() {
                let (x, w) = chip_geom(g);
                if p.x >= x - 3.0 && p.x <= x + w + 3.0 { return self.do_act(Act::Group(g)); }
            }
        }
        // 5. slide bar: a tap only hints at the gesture
        if self.tab == Tab::Configs {
            let s = Self::slider_rect();
            if p.x >= s.x && p.x <= s.x + s.width && p.y >= s.y && p.y <= s.y + s.height {
                if matches!(self.conn, Conn::Off) { self.nudge = 1.0; } else { self.toggle_conn(); } // connected: one tap disconnects
                return true;
            }
        }
        // 6. content
        let (top, bot) = (self.origin() - 12.0, if self.tab == Tab::Configs { slider_y() - 4.0 } else { h() - 20.0 });
        if p.y > top && p.y < bot {
            if let Some(a) = self.hit_content(p) { return self.do_act(a); }
        }
        false
    }

    fn hit_content(&self, p: Vec2) -> Option<Act> {
        let mut y = self.origin() - self.scroll;
        for it in self.items() {
            let ih = item_h(&it);
            if p.y >= y && p.y < y + ih {
                match &it {
                    Item::Card(i, sel) if p.y < y + if *sel { CARD_SEL_H } else { CARD_H } && p.x >= MX && p.x <= MX + CW => {
                        if *sel && p.y >= y + ACT_Y - 4.0 && p.x >= ACT_X - 4.0 {
                            let k = (((p.x - ACT_X) / (ACT_W + ACT_GAP)).max(0.0) as usize).min(2);
                            return Some([Act::Share(*i), Act::Edit(*i), Act::Delete(*i)][k]);
                        }
                        return Some(Act::Select(*i));
                    }
                    Item::Group(rows) => {
                        let mut ry = y;
                        for r in rows { if p.y >= ry && p.y < ry + r.h { return if r.act == Act::None { None } else { Some(r.act) }; } ry += r.h; }
                    }
                    Item::Segment(segs, _) if p.y < y + 36.0 => {
                        let i = (((p.x - MX).max(0.0) / (CW / segs.len() as f32)) as usize).min(segs.len() - 1);
                        return Some(segs[i].1);
                    }
                    _ => {}
                }
                return None;
            }
            y += ih;
        }
        None
    }

    fn do_act(&mut self, a: Act) -> bool {
        match a {
            Act::None => return false,
            Act::Select(i) => self.select(i),
            Act::Group(g) => {
                self.group = g;
                self.scroll = 0.0;
                if let Some(first) = self.order.iter().copied().find(|&i| self.servers[i].group == g) {
                    if self.servers.get(self.selected).map_or(true, |s| s.group != g) { self.select(first); }
                }
            }
            Act::Delete(i) => {
                if let Some(id) = self.servers.get(i).map(|s| s.id) { self.store.remove(id); self.persist(); self.refresh(); }
                self.set_scroll(self.scroll);
            }
            Act::Share(i) => {
                if let Some(p) = self.servers.get(i).and_then(|s| self.store.get(s.id)) { let l = link::to_link(p); self.engine.platform.share(&l); }
            }
            Act::Edit(_) => self.say("The editor is not available yet"),
            Act::Flag(i) => { self.flags[i] = !self.flags[i]; self.sync_opts(); }
            Act::Cycle(i) => { self.choices[i] = (self.choices[i] + 1) % CHOICES[i].len() as u8; self.sync_opts(); }
            Act::Dark => { let d = !self.dark; self.set_dark(d); self.restyle(); }
            Act::ReduceTransparency => self.scene.appearance.reduce_transparency = !self.scene.appearance.reduce_transparency,
            Act::ReduceMotion => self.scene.appearance.reduce_motion = !self.scene.appearance.reduce_motion,
            Act::App(i) => {
                if let Some(pkg) = self.apps.get(i).map(|a| a.0.clone()) {
                    if let Some(k) = self.store.apps.iter().position(|a| *a == pkg) { self.store.apps.remove(k); } else { self.store.apps.push(pkg); }
                    self.persist();
                }
            }
            Act::AppMode(b) => { self.bypass = b; self.store.bypass_apps = b; self.persist(); }
            Act::Preset(i) => { self.preset = i; self.sync_opts(); }
            Act::Rule(i) => self.rules_on[i] = !self.rules_on[i],
            Act::Strategy(i) => self.strategy = i,
            Act::LogFilter(i) => self.log_filter = i,
            Act::FxBar => { self.fx.bar = !self.fx.bar; self.sync_glass(); }
            Act::FxMore => { self.fx.more = !self.fx.more; self.sync_glass(); }
            Act::FxMenu => self.fx.menu = !self.fx.menu,
            Act::FxEdge => self.fx.edge = !self.fx.edge,
            Act::FxFps => self.fx.fps = !self.fx.fps,
            Act::FxStrength => { self.fx.strength = (self.fx.strength + 1) % 5; self.restyle(); }
            Act::FxQuality => { self.fx.quality = (self.fx.quality + 1) % 4; self.quality_changed = true; }
            Act::FxUpscale => { self.fx.upscale = (self.fx.upscale + 1) % 2; self.quality_changed = true; }
        }
        self.dirty();
        true
    }

    fn pop_action(&mut self, kind: u8, i: usize) {
        let g = self.group;
        match (kind, i) {
            (1, 0) => self.engine.platform.scan_qr(),
            (1, 1) => { let t = self.engine.platform.clipboard(); self.import_text(&t); }
            (1, 2) => { let t = self.engine.platform.clipboard(); self.add_subscription(t.trim()); }
            (1, 3) => self.say("The manual editor is not available yet"),
            (2, 0) => {
                let ps: Vec<_> = self.store.profiles.iter().filter(|p| p.group == g).cloned().collect();
                if ps.is_empty() { self.say("No configs to test"); } else { self.engine.test_pings(ps); self.busy = 40.0; }
            }
            (2, 1) => {
                let rank = |p: u32| if p == 0 || p >= TIMEOUT { u32::MAX } else { p };
                let mut ids: Vec<(u32, u64)> = self.servers.iter().map(|s| (rank(s.ping), s.id)).collect();
                ids.sort(); self.order_ids = ids.into_iter().map(|x| x.1).collect(); self.refresh();
            }
            (2, 2) => {
                let dead: Vec<u64> = self.servers.iter().filter(|s| s.ping >= TIMEOUT).map(|s| s.id).collect();
                for id in &dead { self.store.remove(*id); }
                self.persist(); self.refresh(); self.say(&format!("Removed {}", dead.len()));
            }
            (2, 3) => { self.engine.update_subscriptions(&self.store); self.busy = 30.0; self.say("Updating subscriptions…"); }
            _ => {}
        }
        self.set_scroll(self.scroll);
        self.dirty();
    }

    // ---------- backend ----------
    /// Switch from demo data to the real store/engine/platform (Android host).
    pub fn attach(&mut self, core: Arc<dyn Core>, platform: Arc<dyn Platform>, dir: std::path::PathBuf) {
        self.store = Store::load(dir);
        self.engine = Engine::new(core, platform);
        self.live = true;
        self.auto_connect = false;
        self.bypass = self.store.bypass_apps;
        let installed = self.engine.platform.installed_apps();
        let list: Vec<(String, String)> = installed.lines().filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
        self.apps = list;
        self.refresh();
        self.sync_opts();
    }
    fn say(&mut self, m: &str) { self.toast = Some((m.to_string(), 2.6)); self.engine.log(m); self.content_dirty = true; }
    fn persist(&self) { if self.live { let _ = self.store.save(); } }
    fn select(&mut self, i: usize) {
        self.selected = i;
        if let Some(id) = self.servers.get(i).map(|s| s.id) { self.store.selected = id; self.persist(); }
    }
    /// Rebuilds the card list from the store, keeping the user's ordering and selection.
    fn refresh(&mut self) {
        GROUP_NAMES.with(|g| *g.borrow_mut() = self.store.groups.iter().map(|g| g.name.clone()).collect());
        self.servers = self.store.profiles.iter().map(|p| {
            let (t, sec) = p.badges();
            Server { id: p.id, name: p.name.chars().filter(|c| !('\u{1F1E6}'..='\u{1F1FF}').contains(c)).collect::<String>().trim().to_string(), host: p.display_host(), proto: p.proto.label(), transport: t, security: sec, ping: p.ping, code: code_of(&p.name), hue: hue_of(&p.host), group: p.group.min(2) }
        }).collect();
        let present: Vec<u64> = self.servers.iter().map(|s| s.id).collect();
        self.order_ids.retain(|id| present.contains(id));
        for id in present { if !self.order_ids.contains(&id) { self.order_ids.push(id); } }
        self.order = self.order_ids.iter().filter_map(|id| self.servers.iter().position(|s| s.id == *id)).collect();
        self.selected = self.servers.iter().position(|s| s.id == self.store.selected).or_else(|| self.order.first().copied()).unwrap_or(0);
        if self.group >= group_count() { self.group = 0; }
        self.dirty();
    }
    fn import_text(&mut self, text: &str) {
        let t = text.trim();
        if t.starts_with("http://") || t.starts_with("https://") { return self.add_subscription(t); }
        let n = self.store.import_text(t, self.group);
        if n > 0 { self.persist(); self.refresh(); }
        self.say(&if n > 0 { format!("Imported {n} config{}", if n == 1 { "" } else { "s" }) } else { "No supported link found".to_string() });
    }
    fn add_subscription(&mut self, url: &str) {
        if !(url.starts_with("http://") || url.starts_with("https://")) { return self.say("Copy the subscription link first"); }
        if self.store.groups.len() >= 3 { return self.say("At most 3 groups"); }
        let host: String = url.split("://").nth(1).unwrap_or(url).split(['/', '?']).next().unwrap_or("").chars().take(14).collect();
        let name = if host.is_empty() { format!("Sub {}", self.store.groups.len()) } else { host };
        let g = self.store.add_group(&name, url);
        self.group = g; self.persist(); self.refresh();
        self.engine.update_subscriptions(&self.store); self.busy = 30.0;
        self.say("Downloading subscription…");
    }
    /// Core options from the Settings and Routing screens.
    fn ui_opts(&self) -> Opts {
        let mut o = self.store.opts.clone();
        o.log_level = ["none", "error", "warning", "info", "debug"][self.choices[C_LOG] as usize].into();
        o.dns = match self.choices[C_DNS] { 0 => vec!["1.1.1.1".into(), "1.0.0.1".into()], 1 => vec!["8.8.8.8".into(), "8.8.4.4".into()], 2 => vec!["9.9.9.9".into(), "149.112.112.112".into()], _ => o.dns };
        o.bypass_lan = self.flags[F_LAN] || self.preset != 1;
        o.block_ads = self.flags[F_ADS] || self.preset == 3;
        o.bypass_ir = self.preset == 0;
        o.ipv6 = self.flags[F_IPV6]; o.mux = self.flags[F_MUX]; o.sniffing = self.flags[F_SNIFF];
        o.domain_strategy = STRATEGIES[self.strategy].into();
        o
    }
    fn sync_opts(&mut self) { if self.live { self.store.opts = self.ui_opts(); self.persist(); } }

    /// Moves backend events into the UI. True while something is still pending.
    fn pump(&mut self, dt: f32) -> bool {
        for e in bus::drain() {
            match e { Ext::Vpn(up) => self.engine.vpn_event(up), Ext::Qr(t) => self.import_text(&t) }
        }
        for e in self.engine.poll(&mut self.store) {
            match e {
                Event::Ping(..) | Event::SubscriptionUpdated(..) => { self.persist(); self.refresh(); }
                Event::Toast(m) => self.say(&m),
                _ => {}
            }
        }
        match (self.engine.state, self.conn) {
            (State::On, Conn::Connecting(_)) => self.set_connected(),
            (State::Off | State::Failed, Conn::Connecting(_) | Conn::On(_)) => { self.conn = Conn::Off; self.after_conn_change(); }
            _ => {}
        }
        if self.engine.pinging() { self.busy = self.busy.max(1.0); } else if self.busy > 0.0 { self.busy -= dt; }
        if let Some((_, t)) = &mut self.toast { *t -= dt; if *t <= 0.0 { self.toast = None; self.content_dirty = true; } }
        self.busy > 0.0 || self.toast.is_some()
    }

    // ---------- connection ----------
    fn toggle_conn(&mut self) {
        if self.live {
            match self.conn {
                Conn::Off => {
                    if self.store.profiles.is_empty() { return self.say("Add a config first"); }
                    self.sync_opts();
                    self.engine.connect(&self.store);
                    if self.engine.state == State::Connecting { self.conn = Conn::Connecting(0.0); }
                }
                _ => { self.engine.disconnect(); self.conn = Conn::Off; }
            }
            self.after_conn_change();
            return;
        }
        self.conn = match self.conn { Conn::Off => Conn::Connecting(0.0), Conn::Connecting(_) | Conn::On(_) => Conn::Off };
        self.after_conn_change();
    }
    fn after_conn_change(&mut self) {
        if let Some(s) = self.slider { self.scene.set_material_with(s, self.slider_material(), Spring::new(0.3, 0.0)); }
        self.dirty();
    }
    /// The core reported a working tunnel.
    pub fn set_connected(&mut self) {
        if !matches!(self.conn, Conn::Connecting(_)) { return; }
        self.conn = Conn::On(0.0);
        self.after_conn_change();
    }

    // ---------- drawer and menus ----------
    fn open_drawer(&mut self) {
        if self.drawer.is_some() || self.flat_drawer { return; }
        for id in [self.top_cap.take(), self.chip.take(), self.slider.take()].into_iter().flatten() { self.scene.remove(id); }
        if !self.fx.menu { self.flat_drawer = true; self.dirty(); return; }
        let r = Self::drawer_rect();
        let panel = Glass::new(r).shape(Shape::Rounded(44.0)).material(self.panel_material()).z(3);
        self.drawer = Some(match self.menu_btn { Some(b) => self.scene.morph_from(b, panel, Spring::EMERGE), None => self.scene.add(panel) });
        self.dirty();
    }
    fn close_drawer(&mut self) {
        if self.flat_drawer { self.flat_drawer = false; }
        if self.btn_gone {
            self.btn_gone = false;
            if self.drawer.is_some() && self.fx.more { self.menu_btn = Some(self.scene.add(Glass::new(Self::menu_rect()).shape(Shape::Capsule).material(self.btn_material()).interactive())); }
        }
        match (self.drawer.take(), self.menu_btn) {
            (Some(m), Some(b)) => self.scene.shrink_into(m, b, Spring::RECEDE),
            (Some(m), None) => self.scene.remove(m),
            _ => {}
        }
        self.build_chrome();
        self.dirty();
    }
    fn open_pop(&mut self, kind: u8) {
        if self.pop.is_some() || self.flat_pop { return; }
        self.pop_kind = kind;
        if !self.fx.menu { self.flat_pop = true; self.dirty(); return; }
        let r = self.pop_rect();
        let panel = Glass::new(r).shape(Shape::Rounded(26.0)).material(self.panel_material()).z(3);
        self.pop = Some(match self.top_cap { Some(c) => self.scene.morph_from(c, panel, Spring::EMERGE), None => self.scene.add(panel) });
    }
    fn close_pop(&mut self) {
        self.flat_pop = false;
        match (self.pop.take(), self.top_cap) {
            (Some(m), Some(c)) => self.scene.shrink_into(m, c, Spring::RECEDE),
            (Some(m), None) => self.scene.remove(m),
            _ => {}
        }
        self.pop_kind = 0;
        self.dirty();
    }

    // ---------- time ----------
    /// Advance by `dt` seconds. True while something moves: only then ask the host for another frame.
    pub fn update(&mut self, dt: f32) -> bool {
        let mut moving = self.scene.update(dt);
        if self.live || self.toast.is_some() { moving |= self.pump(dt); }
        let mut fade_to_connected = false;
        match &mut self.conn {
            Conn::Connecting(t) => {
                *t += dt;
                self.time += dt;
                moving = true;
                if *t > 1.6 && self.auto_connect { fade_to_connected = true; }
            }
            Conn::On(t) => {
                let before = t.floor();
                *t += dt;
                if t.floor() != before { self.dirty(); moving = true; } // timer + stats tick once a second
            }
            Conn::Off => {}
        }
        if fade_to_connected { self.set_connected(); }
        // header returns shortly after the scroll (and any fling) has stopped
        if !self.hdr_vis {
            self.idle += dt;
            moving = true;
            if self.idle > 0.12 { self.set_header(true); }
        }
        // once the drawer has landed, the menu button under it is not needed (it would shine through the glass)
        if let (Some(d), false) = (self.drawer, self.btn_gone) {
            if let (Some(f), Some(b)) = (self.scene.current_frame(d), self.menu_btn) {
                if f.height >= Self::drawer_rect().height - 1.0 { self.scene.remove(b); self.menu_btn = None; self.btn_gone = true; }
            }
        }
        // scrim
        let target = if self.drawer.is_some() || self.flat_drawer { 1.0 } else { 0.0 };
        if (self.drawer_a - target).abs() > 0.004 { self.drawer_a += (target - self.drawer_a) * (1.0 - (-dt * 12.0).exp()); self.content_dirty = true; moving = true; }
        else if self.drawer_a != target { self.drawer_a = target; self.content_dirty = true; }
        // slide knob
        let kt = 0.0;
        if !self.drag && (self.knob - kt).abs() > 0.002 { self.knob += (kt - self.knob) * (1.0 - (-dt * 12.0).exp()); moving = true; }
        else if !self.drag { self.knob = kt; }
        if self.nudge > 0.0 { self.nudge = (self.nudge - dt * 2.6).max(0.0); moving = true; }
        // subscription chip glides to the active group
        let (cx, cw) = chip_geom(self.group);
        if (self.chip_x - cx).abs() > 0.1 || (self.chip_w - cw).abs() > 0.1 {
            let k = 1.0 - (-dt * 16.0).exp();
            self.chip_x += (cx - self.chip_x) * k;
            self.chip_w += (cw - self.chip_w) * k;
            moving = true;
            if let Some(c) = self.chip { let r = self.chip_rect(); self.scene.place(c, r); }
        } else if self.chip_x != cx || self.chip_w != cw {
            self.chip_x = cx; self.chip_w = cw;
            if let Some(c) = self.chip { let r = self.chip_rect(); self.scene.place(c, r); }
        }
        moving
    }
}

// ---------- lists ----------
impl App {
    fn items(&self) -> Vec<Item> {
        let (blue, purple, orange, green, teal, red, indigo) =
            ([0, 122, 255, 255], [175, 82, 222, 255], [255, 149, 0, 255], [52, 199, 89, 255], [0, 150, 160, 255], [255, 59, 48, 255], [88, 86, 214, 255]);
        let ic = |n: &'static str, c: Rgba| Lead::Icon(n, c);
        let row = |t: &str, s: Option<&str>, lead: Lead, trail: Trail, act: Act| Row { title: t.into(), sub: s.map(Into::into), lead, trail, act, h: if s.is_some() { 64.0 } else { 56.0 } };
        let fl = |i: usize, t: &str, s: Option<&str>, n: &'static str, c: Rgba| row(t, s, ic(n, c), Trail::Toggle(self.flags[i]), Act::Flag(i));
        let ch = |i: usize, t: &str, s: Option<&str>, n: &'static str, c: Rgba| row(t, s, ic(n, c), Trail::ValueChevron(CHOICES[i][self.choices[i] as usize].to_string()), Act::Cycle(i));
        let mut v: Vec<Item> = vec![];
        match self.tab {
            Tab::Configs => {
                for &i in self.order.iter().filter(|&&i| self.servers[i].group == self.group) { v.push(Item::Card(i, i == self.selected)); }
            }
            Tab::PerApp => {
                v.push(Item::Segment(vec![("Proxy selected apps", Act::AppMode(false)), ("Bypass selected apps", Act::AppMode(true))], self.bypass as usize));
                v.push(Item::Note(if self.bypass { "Selected apps skip the tunnel." } else { "Only selected apps use the tunnel." }));
                v.push(Item::Header("APPS"));
                if self.apps.is_empty() { v.push(Item::Note("No apps found.")); }
                v.push(Item::Group(self.apps.iter().enumerate().map(|(i, (pkg, name))| Row {
                    title: name.clone(), sub: Some(pkg.clone()), lead: Lead::Letter(name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), hue_of(pkg)),
                    trail: Trail::Toggle(self.store.apps.contains(pkg)), act: Act::App(i), h: 64.0 }).collect()));
            }
            Tab::Routing => {
                v.push(Item::Header("DOMAIN STRATEGY"));
                v.push(Item::Segment(STRATEGIES.iter().enumerate().map(|(i, s)| (*s, Act::Strategy(i))).collect(), self.strategy));
                v.push(Item::Header("PRESET"));
                v.push(Item::Group(PRESETS.iter().enumerate().map(|(i, (t, s))| row(t, Some(s), ic(["globe-outline", "swap-horizontal-outline", "globe-outline", "ban-outline"][i], [blue, green, orange, red][i]), Trail::Check(self.preset == i), Act::Preset(i))).collect()));
                v.push(Item::Header("RULES"));
                v.push(Item::Group(RULES.iter().enumerate().map(|(i, (t, s, b, c))| Row {
                    title: (*t).into(), sub: Some((*s).into()), lead: Lead::None, trail: Trail::Badge(b, *c, self.rules_on[i]), act: Act::Rule(i), h: 64.0 }).collect()));
                v.push(Item::Note("Rules run top to bottom. The first match wins."));
            }
            Tab::Logs => {
                v.push(Item::Segment(vec![("All", Act::LogFilter(0)), ("Info", Act::LogFilter(1)), ("Warning", Act::LogFilter(2)), ("Error", Act::LogFilter(3))], self.log_filter));
                let entries: Vec<(String, u8, String)> = if self.live {
                    self.engine.log.iter().map(|l| {
                        let (t, m) = l.split_once(' ').unwrap_or(("", l));
                        let lw = m.to_lowercase();
                        let lvl = if lw.contains("fail") || lw.contains("error") || lw.contains("denied") { 3 } else if lw.contains("warn") || lw.contains("timeout") { 2 } else { 1 };
                        (t.to_string(), lvl, m.to_string())
                    }).collect()
                } else { LOGS.iter().map(|(t, l, m)| (t.to_string(), *l, m.to_string())).collect() };
                let lines: Vec<Row> = if self.logs_cleared { vec![] } else {
                    entries.iter().rev().filter(|(_, l, _)| self.log_filter == 0 || *l as usize == self.log_filter)
                        .map(|(t, l, m)| Row { title: format!("{t}  {m}"), sub: None, lead: Lead::Dot([[150, 154, 174, 255], [51, 85, 224, 255], [255, 149, 0, 255], [255, 59, 48, 255]][*l as usize]), trail: Trail::None, act: Act::None, h: 28.0 }).collect()
                };
                if lines.is_empty() { v.push(Item::Spacer(24.0)); v.push(Item::Note("No log entries.")); } else { v.push(Item::Spacer(4.0)); v.push(Item::Group(lines)); }
            }
            Tab::Settings => {
                v.push(Item::Header("GENERAL"));
                v.push(Item::Group(vec![
                    row("Dark mode", None, ic("moon-outline", purple), Trail::Toggle(self.dark), Act::Dark),
                    ch(C_LANG, "Language", None, "language-outline", blue),
                    fl(F_AUTOCONNECT, "Connect on launch", None, "rocket-outline", orange),
                    fl(F_NOTIF, "Notifications", Some("Speed and connection status"), "notifications-outline", green),
                ]));
                v.push(Item::Header("VPN"));
                v.push(Item::Group(vec![
                    ch(C_MODE, "Mode", Some("VPN routes the whole phone"), "shield-checkmark-outline", blue),
                    fl(F_KILL, "Kill switch", Some("Block traffic if the tunnel drops"), "lock-closed-outline", red),
                    fl(F_IPV6, "IPv6", None, "globe-outline", teal),
                    fl(F_LAN, "Allow LAN", Some("Reach local devices while connected"), "wifi-outline", indigo),
                    fl(F_ADS, "Block ads", Some("Uses the built-in geosite list"), "ban-outline", orange),
                ]));
                v.push(Item::Header("XRAY CORE"));
                v.push(Item::Group(vec![
                    ch(C_LOG, "Log level", None, "document-text-outline", teal),
                    fl(F_MUX, "Multiplexing", Some("Mux.Cool: fewer handshakes"), "shuffle-outline", blue),
                    fl(F_FRAG, "TLS fragment", Some("Split ClientHello to dodge DPI"), "cut-outline", purple),
                    fl(F_SNIFF, "Sniffing", Some("Detect the domain from traffic"), "eye-outline", green),
                    ch(C_FP, "TLS fingerprint", Some("uTLS client hello"), "finger-print-outline", indigo),
                    fl(F_INSECURE, "Allow insecure", Some("Skip certificate checks"), "warning-outline", red),
                    row("SOCKS port", None, ic("terminal-outline", teal), Trail::Value(self.store.opts.socks_port.to_string()), Act::None),
                    row("HTTP port", None, ic("terminal-outline", blue), Trail::Value("10809".into()), Act::None),
                ]));
                v.push(Item::Header("DNS"));
                v.push(Item::Group(vec![
                    ch(C_DNS, "Remote DNS", Some("Encrypted (DoH)"), "server-outline", blue),
                    fl(F_FAKEDNS, "FakeDNS", Some("Faster routing by domain"), "locate-outline", orange),
                ]));
                v.push(Item::Header("SUBSCRIPTIONS"));
                v.push(Item::Group(vec![
                    fl(F_AUTOUPD, "Auto update", None, "cloud-download-outline", green),
                    ch(C_UPD, "Update interval", None, "time-outline", teal),
                ]));
                v.push(Item::Header("APPEARANCE"));
                v.push(Item::Group(vec![
                    row("Reduce transparency", Some("Glass becomes more opaque"), ic("contrast-outline", blue), Trail::Toggle(self.scene.appearance.reduce_transparency), Act::ReduceTransparency),
                    row("Reduce motion", Some("No springs or stretching"), ic("speedometer-outline", orange), Trail::Toggle(self.scene.appearance.reduce_motion), Act::ReduceMotion),
                ]));
                v.push(Item::Header("LIQUID GLASS (TEST)"));
                let fx = self.fx;
                v.push(Item::Group(vec![
                    row("Show FPS", Some("Frame rate and CPU time per frame"), ic("speedometer-outline", green), Trail::Toggle(fx.fps), Act::FxFps),
                    row("Edge fade", Some("Fade under the header and slide bar"), ic("contrast-outline", teal), Trail::Toggle(fx.edge), Act::FxEdge),
                    row("Header glass", Some("Menu button, capsule, chip"), ic("layers-outline", blue), Trail::Toggle(fx.more), Act::FxMore),
                    row("Slide bar glass", Some("Off = flat bar"), ic("power-outline", green), Trail::Toggle(fx.bar), Act::FxBar),
                    row("Drawer and menus", Some("Off = flat panels"), ic("apps-outline", purple), Trail::Toggle(fx.menu), Act::FxMenu),
                    row("Effect amount", Some("Tap to cycle 0 / 25 / 50 / 75 / 100%"), ic("sparkles-outline", purple), Trail::Value(format!("{}%", Fx::STRENGTHS[fx.strength as usize])), Act::FxStrength),
                    row("Upscale", Some("Render low, sharpen up. Text stays crisp"), ic("sparkles-outline", teal), Trail::Value(Fx::UPSCALE_NAMES[fx.upscale as usize].to_string()), Act::FxUpscale),
                    row("Render info", Some("Internal buffer to screen"), ic("information-circle-outline", blue), Trail::Value(self.diag.clone()), Act::None),
                    row("Render quality", Some("Lower = smoother. Phone only"), ic("speedometer-outline", orange), Trail::Value(Fx::QUALITY_NAMES[fx.quality as usize].to_string()), Act::FxQuality),
                ]));
            }
            Tab::About => {
                v.push(Item::Hero);
                v.push(Item::Header("CORE"));
                v.push(Item::Group(vec![
                    row("Core", None, ic("cube-outline", blue), Trail::Value(if self.live { self.engine.core.version() } else { "preview".into() }), Act::None),
                    row("Configs", None, ic("layers-outline", teal), Trail::Value(self.store.profiles.len().to_string()), Act::None),
                ]));
                v.push(Item::Header("LINKS"));
                v.push(Item::Group(vec![
                    row("Source code", None, ic("code-slash-outline", indigo), Trail::Chevron, Act::None),
                    row("Telegram channel", None, ic("paper-plane-outline", blue), Trail::Chevron, Act::None),
                    row("Support the project", None, ic("heart-outline", red), Trail::Chevron, Act::None),
                ]));
                v.push(Item::Header("OPEN SOURCE LICENCES"));
                let lic = |n: &str, l: &str| row(n, None, Lead::None, Trail::Value(l.into()), Act::None);
                v.push(Item::Group(vec![lic("Xray-core", "MPL-2.0"), lic("liquid-rust", "MIT"), lic("Inter", "OFL-1.1"), lic("Ionicons", "MIT"), lic("flag-icons", "MIT"), lic("tiny-skia · resvg · cosmic-text", "BSD / MIT")]));
            }
        }
        v
    }

    fn draw_item(&self, cv: &mut Canvas, text: &mut Text, it: &Item, y: f32) {
        match it {
            Item::Header(t) => text.draw(cv.pm, cv.s, t, MX + 16.0, y + 19.0, 320.0, 12.0, 600, self.ink2(), Align::Left),
            Item::Note(t) => text.draw(cv.pm, cv.s, t, MX + 16.0, y + 8.0, 340.0, 12.0, 400, self.ink2(), Align::Left),
            Item::Spacer(_) => {}
            Item::Card(i, sel) => self.draw_card(cv, text, *i, *sel, y),
            Item::Status => self.draw_status(cv, text, y),
            Item::Hero => {
                cv.circle(201.0, y + 56.0, 40.0, self.primary());
                cv.icon("power", 201.0, y + 56.0, 42.0, self.pick([255, 255, 255, 255], [10, 20, 60, 255]));
                text.draw(cv.pm, cv.s, "Aras", 0.0, y + 116.0, W, 24.0, 700, self.ink(), Align::Center);
                text.draw(cv.pm, cv.s, "v2.4.0 · Xray-core 1.8.24", 0.0, y + 142.0, W, 14.0, 400, self.ink2(), Align::Center);
            }
            Item::Segment(segs, sel) => {
                let n = segs.len() as f32;
                let sw = CW / n;
                cv.rr(MX, y, CW, 36.0, 18.0, self.pick([226, 228, 242, 255], [32, 35, 50, 255]));
                cv.rr(MX + 2.0 + *sel as f32 * sw, y + 2.0, sw - 4.0, 32.0, 16.0, self.pick([255, 255, 255, 255], [62, 68, 100, 255]));
                for (i, (label, _)) in segs.iter().enumerate() {
                    let c = if i == *sel { self.ink() } else { self.ink2() };
                    text.draw(cv.pm, cv.s, label, MX + i as f32 * sw, y + 18.0, sw, 14.0, 600, c, Align::Center);
                }
            }
            Item::Group(rows) => {
                let total: f32 = rows.iter().map(|r| r.h).sum();
                cv.rr(MX, y + 1.5, CW, total, 20.0, alpha([40, 50, 110, 255], if self.dark { 0.0 } else { 0.05 }));
                cv.rr(MX, y, CW, total, 20.0, self.card_edge());
                cv.rr(MX + 1.0, y + 1.0, CW - 2.0, total - 2.0, 19.0, self.card());
                let mut ry = y;
                let n = rows.len();
                for (i, r) in rows.iter().enumerate() {
                    if ry + r.h > -8.0 && ry < self.cull_to.get() { self.draw_row(cv, text, r, ry, i + 1 < n); }
                    ry += r.h;
                }
            }
        }
    }

    fn draw_row(&self, cv: &mut Canvas, text: &mut Text, r: &Row, y: f32, separator: bool) {
        let cy = y + r.h * 0.5;
        let dim = matches!(r.trail, Trail::Badge(_, _, false));
        let lx = MX + 16.0;
        let text_x = match &r.lead {
            Lead::None => lx,
            Lead::Dot(c) => { cv.circle(lx + 6.0, cy, 3.0, *c); lx + 18.0 }
            Lead::Icon(name, c) => {
                cv.rr(lx, cy - 16.0, 32.0, 32.0, 10.0, alpha(*c, if self.dark { 0.24 } else { 0.15 }));
                cv.icon(name, lx + 16.0, cy, 19.0, if self.dark { mix(*c, [255, 255, 255, 255], 0.35) } else { mix(*c, [0, 0, 0, 255], 0.30) });
                lx + 44.0
            }
            Lead::Letter(l, c) => {
                cv.rr(lx, cy - 17.0, 34.0, 34.0, 10.0, *c);
                text.draw(cv.pm, cv.s, l.as_str(), lx, cy, 34.0, 16.0, 700, [255, 255, 255, 255], Align::Center);
                lx + 46.0
            }
        };
        let rt = MX + CW - 14.0;
        let mut right = rt;
        match &r.trail {
            Trail::None => {}
            Trail::Toggle(on) => {
                let (w, hh) = (46.0, 28.0);
                let x = rt - w;
                cv.rr(x, cy - hh * 0.5, w, hh, hh * 0.5, if *on { self.primary() } else { self.pick([200, 203, 220, 255], [64, 68, 90, 255]) });
                let kx = if *on { x + w - hh * 0.5 } else { x + hh * 0.5 };
                cv.circle(kx, cy + 1.0, 12.0, alpha([0, 0, 0, 255], 0.12));
                cv.circle(kx, cy, 12.0, [255, 255, 255, 255]);
                right = x - 12.0;
            }
            Trail::Value(v) => {
                let w = text.measure(v, 14.0, 400);
                text.draw(cv.pm, cv.s, v, rt - 220.0, cy, 220.0, 14.0, 400, self.ink2(), Align::Right);
                right = rt - w - 12.0;
            }
            Trail::ValueChevron(v) => {
                let w = text.measure(v, 14.0, 400);
                text.draw(cv.pm, cv.s, v, rt - 22.0 - 200.0, cy, 200.0, 14.0, 400, self.ink2(), Align::Right);
                cv.icon("chevron-forward", rt - 6.0, cy, 13.0, alpha(self.ink2(), 0.8));
                right = rt - 22.0 - w - 12.0;
            }
            Trail::Chevron => { cv.icon("chevron-forward", rt - 6.0, cy, 13.0, alpha(self.ink2(), 0.8)); right = rt - 24.0; }
            Trail::Check(on) => { if *on { cv.icon("checkmark", rt - 8.0, cy, 21.0, self.primary()); } right = rt - 28.0; }
            Trail::Badge(t, c, on) => {
                let (bg, fg) = self.pill(*c);
                let w = text.measure(t, 12.0, 700) + 20.0;
                let k = if *on { 1.0 } else { 0.45 };
                cv.rr(rt - w, cy - 11.0, w, 22.0, 11.0, alpha(bg, k));
                text.draw(cv.pm, cv.s, t, rt - w, cy, w, 12.0, 700, alpha(fg, k), Align::Center);
                right = rt - w - 12.0;
            }
        }
        let tcol = if dim { self.ink2() } else { self.ink() };
        let (ty, sy) = if r.sub.is_some() { (cy - 9.0, cy + 10.0) } else { (cy, cy) };
        let small = r.h < 40.0;
        text.draw(cv.pm, cv.s, &r.title, text_x, ty, (right - text_x).max(40.0), if small { 12.0 } else { 16.0 }, if small { 400 } else { 600 }, tcol, Align::Left);
        if let Some(sub) = &r.sub { text.draw(cv.pm, cv.s, sub, text_x, sy, (right - text_x).max(40.0), 12.0, 400, self.ink2(), Align::Left); }
        if separator && !small { cv.rr(text_x, y + r.h - 0.5, rt - text_x, 0.7, 0.0, self.sep()); }
    }

    /// One server. Collapsed: name, address, two tags, ping. Selected: the card grows and offers Share / Edit / Delete
    /// as three real 44 pt buttons (nothing is crammed into the row).
    fn draw_card(&self, cv: &mut Canvas, text: &mut Text, i: usize, sel: bool, y: f32) {
        let s = &self.servers[i];
        let hh = if sel { CARD_SEL_H } else { CARD_H };
        let r = 22.0;
        cv.rr(MX, y + 1.5, CW, hh, r, alpha([40, 50, 110, 255], if self.dark { 0.0 } else { 0.07 }));
        if sel {
            cv.rr(MX, y, CW, hh, r, self.primary());
            cv.rr(MX + 2.0, y + 2.0, CW - 4.0, hh - 4.0, r - 2.0, self.card_sel());
        } else {
            cv.rr(MX, y, CW, hh, r, self.card_edge());
            cv.rr(MX + 1.0, y + 1.0, CW - 2.0, hh - 2.0, r - 1.0, self.card());
        }
        // flag with a soft ring
        let (fx, fy) = (MX + 36.0, y + 40.0);
        cv.circle(fx, fy, 22.0, self.pick([224, 226, 240, 255], [46, 49, 66, 255]));
        if s.code.is_empty() || !cv.flag(&s.code, fx, fy, 40.0) {
            cv.circle(fx, fy, 20.0, s.hue);
            text.draw(cv.pm, cv.s, &initials(&s.name), fx - 20.0, fy, 40.0, 14.0, 700, [255, 255, 255, 255], Align::Center);
        }
        let tx0 = MX + 68.0;
        text.draw(cv.pm, cv.s, &s.name, tx0, y + 21.0, 200.0, 16.0, 700, if sel { self.primary() } else { self.ink() }, Align::Left);
        text.draw(cv.pm, cv.s, &s.host, tx0, y + 41.0, 200.0, 13.0, 400, self.ink2(), Align::Left);
        // tags: protocol + transport only (security is in the editor)
        let mut tx = tx0;
        for (k, t) in [s.proto, s.transport.as_str()].into_iter().enumerate() {
            let c = if k == 0 { Self::proto_color(t) } else { [110, 114, 130, 255] };
            let (bg, fg) = self.pill(c);
            let tw = text.measure(t, 11.5, 600);
            cv.rr(tx, y + 52.0, tw + 16.0, 20.0, 10.0, if sel && k > 0 { alpha(bg, 0.8) } else { bg });
            text.draw(cv.pm, cv.s, t, tx, y + 62.0, tw + 16.0, 11.5, 600, fg, Align::Center);
            tx += tw + 16.0 + 6.0;
        }
        // ping pill
        let label = if s.ping == 0 { "— ms".to_string() } else if s.ping >= TIMEOUT { "timeout".to_string() } else { format!("{} ms", s.ping) };
        let (bg, fg) = self.pill(Self::ping_color(s.ping));
        let pw = text.measure(&label, 13.0, 700) + 32.0;
        let pr = MX + CW - 14.0;
        cv.rr(pr - pw, y + 14.0, pw, 24.0, 12.0, bg);
        cv.circle(pr - pw + 12.0, y + 26.0, 3.2, fg);
        text.draw(cv.pm, cv.s, &label, pr - pw + 20.0, y + 26.0, pw - 18.0, 13.0, 700, fg, Align::Left);
        if sel {
            cv.rr(MX + 16.0, y + 80.0, CW - 32.0, 0.8, 0.0, alpha(self.primary(), 0.25));
            for (k, (n, label)) in [("share-social-outline", "Share"), ("create-outline", "Edit"), ("trash-outline", "Delete")].into_iter().enumerate() {
                let bx = ACT_X + k as f32 * (ACT_W + ACT_GAP);
                let col = if k == 2 { self.pick([186, 28, 28, 255], [255, 150, 150, 255]) } else { self.primary() };
                cv.rr(bx, y + ACT_Y, ACT_W, ACT_H, 14.0, alpha(col, if self.dark { 0.20 } else { 0.10 }));
                cv.icon(n, bx + 28.0, y + ACT_Y + ACT_H * 0.5, 18.0, col);
                text.draw(cv.pm, cv.s, label, bx + 44.0, y + ACT_Y + ACT_H * 0.5, ACT_W - 48.0, 14.0, 600, col, Align::Left);
            }
        }
    }

    fn draw_status(&self, cv: &mut Canvas, text: &mut Text, y: f32) {
        let Conn::On(t) = self.conn else { return };
        let g = self.green();
        cv.rr(MX, y + 1.5, CW, 102.0, 22.0, alpha([40, 50, 110, 255], if self.dark { 0.0 } else { 0.05 }));
        cv.rr(MX, y, CW, 102.0, 22.0, self.card_edge());
        cv.rr(MX + 1.0, y + 1.0, CW - 2.0, 100.0, 21.0, self.card());
        cv.circle(MX + 34.0, y + 31.0, 18.0, alpha(g, 0.16));
        cv.icon("shield-checkmark", MX + 34.0, y + 31.0, 20.0, g);
        text.draw(cv.pm, cv.s, "Connected", MX + 62.0, y + 24.0, 160.0, 16.0, 700, g, Align::Left);
        text.draw(cv.pm, cv.s, &self.servers[self.selected].name, MX + 62.0, y + 43.0, 180.0, 13.0, 400, self.ink2(), Align::Left);
        let s = t as u32 + 754;
        text.draw(cv.pm, cv.s, &format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60), MX + CW - 140.0, y + 31.0, 124.0, 16.0, 600, self.ink(), Align::Right);
        cv.rr(MX + 16.0, y + 64.0, CW - 32.0, 0.7, 0.0, self.sep());
        let dl = 12.4 + 3.1 * (t * 0.9).sin();
        let ul = 1.8 + 0.6 * (t * 1.3).cos();
        for (k, (n, v, c)) in [("arrow-down", dl, g), ("arrow-up", ul, self.primary())].into_iter().enumerate() {
            let x = MX + 16.0 + k as f32 * (CW * 0.5);
            cv.icon(n, x + 8.0, y + 83.0, 16.0, c);
            text.draw(cv.pm, cv.s, &format!("{v:.1} MB/s"), x + 24.0, y + 83.0, 140.0, 14.0, 600, self.ink(), Align::Left);
        }
    }

    // ---------- layer 1: content ----------
    /// The whole list is drawn once into a tall strip (`strip`) and kept; a scroll frame is then a row copy.
    /// The strip is redrawn only when the data changes (`dirty()`), never because of scrolling.
    pub fn draw_content(&self, pm: &mut Pixmap, text: &mut Text, scale: f32) {
        text.mirror = false;
        let b = self.bg();
        pm.fill(tiny_skia::Color::from_rgba8(b[0], b[1], b[2], b[3]));
        let (pw, ph) = (pm.width(), pm.height());
        let items = self.items();
        let total: f32 = items.iter().map(item_h).sum();
        let strip_h = (total * scale).ceil() as u32 + 1;
        if (pw as u64) * (strip_h as u64) * 4 <= 64_000_000 {
            let key = (self.tab as u8, self.dark, pw, strip_h);
            let mut slot = self.strip.borrow_mut();
            if self.strip_stale.replace(false) || slot.as_ref().map_or(true, |(k, _)| *k != key) {
                let mut sp = match slot.take() { Some((_, p)) if p.width() == pw && p.height() == strip_h => p, _ => Pixmap::new(pw, strip_h).expect("strip") };
                sp.fill(tiny_skia::Color::from_rgba8(b[0], b[1], b[2], b[3]));
                {
                    self.cull_to.set(f32::INFINITY);
                    let mut c = Canvas { pm: &mut sp, s: scale, mirror: false };
                    let mut y = 0.0;
                    for it in &items { self.draw_item(&mut c, text, it, y); y += item_h(it); }
                }
                *slot = Some((key, sp));
            }
            if let Some((_, sp)) = slot.as_ref() {
                let oy = ((self.origin() - self.scroll) * scale).round() as i32;
                let (r0, r1) = (oy.max(0), (oy + strip_h as i32).min(ph as i32));
                let rb = pw as usize * 4;
                let dst = pm.data_mut();
                let src = sp.data();
                for r in r0..r1 {
                    let s0 = (r - oy) as usize * rb;
                    let d0 = r as usize * rb;
                    dst[d0..d0 + rb].copy_from_slice(&src[s0..s0 + rb]);
                }
            }
        } else {
            self.cull_to.set(h() + 8.0);
            let mut cv = Canvas { pm, s: scale, mirror: false };
            let mut y = self.origin() - self.scroll;
            for it in &items {
                let ih = item_h(it);
                if y + ih > -10.0 && y < h() + 10.0 { self.draw_item(&mut cv, text, it, y); }
                y += ih;
            }
        }
        let mut cv = Canvas { pm, s: scale, mirror: false };
        self.draw_edge(&mut cv);
        if self.drawer_a > 0.01 {
            cv.rr(0.0, 0.0, W, h(), 0.0, [0, 0, 0, (self.drawer_a * 0.30 * 255.0) as u8]);
        }
    }

    /// Fade under the pinned header and the slide bar, so glass and its labels stay legible while rows pass beneath.
    /// Static per tab group/theme/scale, so rendered once into its own pixmap and blended.
    fn draw_edge(&self, cv: &mut Canvas) {
        if !self.fx.edge { return; }
        let (pw, ph) = (cv.pm.width(), cv.pm.height());
        let key: LayerKey = ((if self.tab == Tab::Configs { 1 } else { 0 }) | if self.hdr_vis { 2 } else { 0 }, self.dark, true, pw, ph);
        let mut slot = self.top_cache.borrow_mut();
        if slot.as_ref().map_or(true, |(k, _, _)| *k != key) {
            let Some(mut layer) = Pixmap::new(pw, ph) else { return };
            {
                let mut lc = Canvas { pm: &mut layer, s: cv.s, mirror: false };
                let bg = self.bg();
                let clear = [bg[0], bg[1], bg[2], 0];
                let ts = if self.hdr_vis { self.top_solid() } else { 36.0 };
                lc.rr(0.0, 0.0, W, ts, 0.0, bg);
                lc.rr_vgrad(0.0, ts, W, 22.0, 0.0, bg, clear);
                let y0 = if self.tab == Tab::Configs { slider_y() - 30.0 } else { h() - 56.0 };
                lc.rr_vgrad(0.0, y0, W, 34.0, 0.0, clear, alpha(bg, 0.92));
                lc.rr(0.0, y0 + 34.0, W, h() - y0 - 34.0, 0.0, alpha(bg, 0.92));
            }
            let spans = row_spans(&layer);
            *slot = Some((key, layer, spans));
        }
        if let Some((_, layer, spans)) = slot.as_ref() { blend_over(cv.pm, layer, spans); }
    }
}

// ---------- layer 3: labels over the glass ----------
impl App {
    pub fn draw_labels(&self, pm: &mut Pixmap, text: &mut Text, scale: f32) {
        text.mirror = false;
        let mut cv = Canvas { pm, s: scale, mirror: false };
        let ink = self.ink();
        let frame = |id: GlassId| self.scene.current_frame(id).unwrap_or_default();
        let open = self.drawer.is_some() || self.flat_drawer;

        // FPS readout (test): a small pill in the top-left corner
        if self.fx.fps && !self.fps_text.is_empty() {
            let w = 124.0;
            cv.rr(12.0, 20.0, w, 20.0, 10.0, if self.dark { [0, 0, 0, 170] } else { [20, 24, 36, 190] });
            text.draw(cv.pm, cv.s, &self.fps_text, 12.0, 30.0, w, 11.0, 600, [255, 255, 255, 255], Align::Center);
        }

        if let Some((m, t)) = &self.toast {
            let w = (text.measure(m, 13.0, 600) + 32.0).min(CW);
            let a = (t / 0.3).min(1.0);
            let y = slider_y() - 52.0;
            cv.rr((W - w) * 0.5, y, w, 34.0, 17.0, alpha(if self.dark { [235, 238, 250, 255] } else { [24, 28, 44, 255] }, 0.94 * a));
            text.draw(cv.pm, cv.s, m, (W - w) * 0.5, y + 17.0, w, 13.0, 600, if self.dark { [20, 24, 40, 255] } else { [255, 255, 255, 255] }, Align::Center);
        }

        if !open {
            if self.hdr_vis {
                // header: menu button, title, capsule
                let mr = Self::menu_rect();
                let btn = |cv: &mut Canvas, r: Rect| {
                    // flat stand-in for glass that is switched off
                    cv.rr(r.x, r.y + 1.5, r.width, r.height, r.height * 0.5, alpha([40, 50, 110, 255], if self.dark { 0.0 } else { 0.08 }));
                    cv.rr(r.x, r.y, r.width, r.height, r.height * 0.5, self.flat_glass());
                };
                if self.menu_btn.is_none() { btn(&mut cv, mr); }
                cv.icon("menu-outline", mr.x + BTN * 0.5, mr.y + BTN * 0.5, 20.0, ink);
                let cap = Self::cap_rect(self.tab);
                let title_w = cap.map_or(W - 80.0, |c| c.x - 64.0 - 6.0);
                text.draw(cv.pm, cv.s, self.tab.title(), 64.0, HDR_Y + BTN * 0.5, title_w, 26.0, 700, ink, Align::Left);
                if let Some(c) = cap {
                    if self.top_cap.is_none() { btn(&mut cv, c); }
                    let icons = self.tab.cap_icons();
                    for (k, n) in icons.iter().enumerate() {
                        cv.icon(n, c.x + (k as f32 + 0.5) * c.width / icons.len() as f32, c.y + BTN * 0.5, 20.0, ink);
                    }
                }

                if self.tab == Tab::Configs {
                    // subscription chips: the selected one sits on glass
                    let counts = |g: usize| self.order.iter().filter(|&&i| self.servers[i].group == g).count();
                    let cr = self.chip_rect();
                    if self.chip.is_none() {
                        cv.rr(cr.x, cr.y, cr.width, cr.height, cr.height * 0.5, self.pick([220, 228, 252, 255], [40, 52, 104, 255]));
                    }
                    for g in 0..3 {
                        let (x, w) = chip_geom(g);
                        if (self.pop.is_some() || self.flat_pop) && x + w > self.pop_rect().x + 4.0 { continue; }
                        let sel = g == self.group;
                        let label = format!("{} ({})", group_name(g), counts(g));
                        let col = if sel { self.pick([28, 44, 150, 255], [200, 212, 255, 255]) } else { self.primary() };
                        text.draw(cv.pm, cv.s, &label, x, cr.y + cr.height * 0.5, w, 15.0, if sel { 700 } else { 500 }, col, Align::Center);
                    }
                }
            }

            // popover menu
            if self.flat_pop {
                let r = self.pop_rect();
                cv.rr(r.x, r.y + 3.0, r.width, r.height, 26.0, alpha([0, 0, 0, 255], 0.10));
                cv.rr(r.x, r.y, r.width, r.height, 26.0, self.flat_glass());
            }
            if let Some(p) = self.pop {
                let f = frame(p);
                let a = ((f.height / (POP_ITEM * 4.0 + 16.0) - 0.45) / 0.45).clamp(0.0, 1.0);
                self.pop_labels(&mut cv, text, f.x, f.y, a);
            } else if self.flat_pop {
                let r = self.pop_rect();
                self.pop_labels(&mut cv, text, r.x, r.y, 1.0);
            }
        } else {
            self.drawer_labels(&mut cv, text);
        }

        // slide to connect
        if self.tab == Tab::Configs && !open { self.slider_labels(&mut cv, text); }
    }

    fn pop_labels(&self, cv: &mut Canvas, text: &mut Text, x: f32, y: f32, a: f32) {
        if a <= 0.0 { return; }
        let ink = self.ink();
        let items = self.pop_items();
        for (i, (label, icon)) in items.iter().enumerate() {
            let cy = y + 8.0 + POP_ITEM * (i as f32 + 0.5);
            cv.icon(icon, x + 26.0, cy, 18.0, alpha(ink, a));
            text.draw(cv.pm, cv.s, label, x + 48.0, cy, POP_W - 60.0, 15.0, 500, alpha(ink, a), Align::Left);
        }
    }

    fn drawer_labels(&self, cv: &mut Canvas, text: &mut Text) {
        let ink = self.ink();
        let f = match self.drawer { Some(d) => self.scene.current_frame(d).unwrap_or_default(), None => Self::drawer_rect() };
        let full = Self::drawer_rect().height;
        if self.flat_drawer { cv.rr(f.x, f.y, f.width, f.height, 44.0, self.flat_glass()); }
        let a = if self.flat_drawer { 1.0 } else { ((f.height / full - 0.5) / 0.4).clamp(0.0, 1.0) };
        if a <= 0.0 { return; }
        // header: logo + name
        cv.circle(f.x + 44.0, f.y + 52.0, 24.0, alpha(self.primary(), a));
        cv.icon("power", f.x + 44.0, f.y + 52.0, 26.0, alpha(self.pick([255, 255, 255, 255], [10, 20, 60, 255]), a));
        text.draw(cv.pm, cv.s, "Aras", f.x + 80.0, f.y + 44.0, 170.0, 22.0, 700, alpha(ink, a), Align::Left);
        text.draw(cv.pm, cv.s, "v2.4.0 · Xray-core 1.8.24", f.x + 80.0, f.y + 66.0, 180.0, 12.5, 400, alpha(self.ink2(), a), Align::Left);
        // items
        let sel_pill = alpha(self.pick([222, 229, 253, 255], [44, 56, 110, 255]), a);
        let item = |cv: &mut Canvas, text: &mut Text, cy: f32, name: &str, icon: &str, on: bool| {
            if on { cv.rr(f.x + 12.0, cy - 22.0, f.width - 24.0, 44.0, 22.0, sel_pill); }
            let col = if on { self.primary() } else { ink };
            cv.icon(icon, f.x + 38.0, cy, 21.0, alpha(if on { self.primary() } else { self.ink2() }, a));
            text.draw(cv.pm, cv.s, name, f.x + 64.0, cy, f.width - 80.0, 17.0, if on { 700 } else { 500 }, alpha(col, a), Align::Left);
        };
        for (i, (name, icon, t)) in NAV.iter().enumerate() {
            item(cv, text, f.y + 88.0 + 50.0 * i as f32 + 22.0, name, icon, *t == self.tab);
        }
        cv.rr(f.x + 20.0, f.y + f.height - 60.0, f.width - 40.0, 0.8, 0.0, alpha(self.sep(), a));
        item(cv, text, f.y + f.height - 34.0, "About & licences", "information-circle-outline", self.tab == Tab::About);
    }

    /// Slide to connect (off) / tap to disconnect (connecting, connected). No knob disc: a chevron that you drag.
    fn slider_labels(&self, cv: &mut Canvas, text: &mut Text) {
        let t = match self.slider.and_then(|s| self.scene.current_frame(s)) { Some(f) => f, None => Self::slider_rect() };
        if self.slider.is_none() {
            cv.rr(t.x, t.y + 2.0, t.width, t.height, t.height * 0.5, alpha([40, 50, 110, 255], if self.dark { 0.0 } else { 0.08 }));
            let base = match self.conn { Conn::On(_) => mix(self.flat_glass(), self.green(), 0.25), Conn::Connecting(_) => mix(self.flat_glass(), self.primary(), 0.2), Conn::Off => self.flat_glass() };
            cv.rr(t.x, t.y, t.width, t.height, t.height * 0.5, base);
        }
        let cy = t.y + t.height * 0.5;
        let on = matches!(self.conn, Conn::On(_));
        let connecting = matches!(self.conn, Conn::Connecting(_));
        let label = match self.conn { Conn::Off => "Slide to connect", Conn::Connecting(_) => "Connecting…", Conn::On(_) => "Tap to disconnect" };
        let lc = if on { self.pick([20, 100, 50, 255], [150, 230, 175, 255]) } else if connecting { self.pick([30, 50, 160, 255], [190, 205, 255, 255]) } else { self.pick([96, 100, 118, 255], [190, 194, 210, 255]) };
        let zone = t.x + KNOB * 0.5 + 6.0; // centre of the chevron / status icon
        text.draw(cv.pm, cv.s, label, t.x + KNOB + 4.0, cy, t.width - KNOB - 24.0, 18.0, 600, lc, Align::Center);
        if connecting {
            let a0 = self.time * 6.0;
            let pts: Vec<(f32, f32)> = (0..=18).map(|i| { let a = a0 + i as f32 / 18.0 * 4.4; (zone + 11.0 * a.cos(), cy + 11.0 * a.sin()) }).collect();
            cv.poly(&pts, false, 3.0, self.primary());
        } else if on {
            cv.icon("power", zone, cy, 26.0, self.green());
        } else {
            // the chevron follows the finger; a soft fill shows how far the slide has gone
            let kmax = t.width - 8.0 - KNOB;
            let off = (self.nudge * std::f32::consts::PI).sin() * 0.14;
            let k = (self.knob + off).clamp(0.0, 1.0);
            let x = t.x + 4.0 + k * kmax + KNOB * 0.5 + 2.0;
            if k > 0.02 { cv.rr(t.x + 4.0, t.y + 4.0, k * kmax + KNOB, t.height - 8.0, (t.height - 8.0) * 0.5, alpha(self.primary(), 0.22)); }
            let c = self.pick([60, 64, 90, 255], [226, 228, 244, 255]);
            cv.icon("chevron-forward", x - 6.0, cy, 28.0, c);
            cv.icon("chevron-forward", x + 9.0, cy, 28.0, alpha(c, 0.4));
        }
    }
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
