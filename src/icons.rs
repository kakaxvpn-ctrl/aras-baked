//! Real vector icons: Ionicons (MIT, iOS-style outline/filled pairs), rendered with resvg and tinted.
//! The SVGs live in `assets/icons/`; Ionicons' licence is next to them.
use crate::canvas::Rgba;
use resvg::{tiny_skia, usvg};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    // Rasterised icon / flag tiles. Parsing an SVG and rendering it every frame was the biggest CPU cost of scrolling.
    static ICON_TILES: RefCell<HashMap<(String, u32, [u8; 3]), Pixmap>> = RefCell::new(HashMap::new());
    static FLAG_TILES: RefCell<HashMap<(String, u32), Pixmap>> = RefCell::new(HashMap::new());
}

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn source(name: &str) -> Option<&'static str> {
            match name { $($name => Some(include_str!(concat!("../assets/icons/", $name, ".svg"))),)* _ => None }
        }
    };
}
icons!("power", "power-outline", "globe", "globe-outline", "settings", "settings-outline", "search-outline", "chevron-forward",
       "arrow-down", "arrow-up", "shield-checkmark-outline", "git-network-outline", "flash-outline", "swap-horizontal-outline",
       "moon-outline", "contrast-outline", "speedometer-outline", "information-circle-outline", "hardware-chip-outline", "time-outline",
       "water-outline", "ellipsis-horizontal-outline", "layers-outline", "radio-button-on-outline", "sparkles-outline",
       "menu-outline", "add-outline", "ellipsis-vertical", "share-social-outline", "create-outline", "trash-outline", "checkmark", "copy-outline", "git-branch-outline", "document-text-outline", "apps-outline", "qr-code-outline", "clipboard-outline", "link-outline", "swap-vertical-outline", "refresh-outline", "lock-closed-outline", "language-outline", "notifications-outline", "wifi-outline", "ban-outline", "rocket-outline", "cloud-download-outline", "server-outline", "terminal-outline", "finger-print-outline", "shuffle-outline", "cut-outline", "eye-outline", "warning-outline", "locate-outline", "code-slash-outline", "paper-plane-outline", "cube-outline", "shield-checkmark", "heart-outline");

/// Draws icon `name` centred on pixel (`cx`, `cy`), `size` pixels square, in colour `c`.
pub fn draw_px(pm: &mut Pixmap, name: &str, cx: f32, cy: f32, size: f32, c: Rgba) {
    let Some(src) = source(name) else { return };
    let px = size.ceil().max(1.0) as u32;
    let key = (name.to_string(), px, [c[0], c[1], c[2]]);
    ICON_TILES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key) {
            let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
            let svg = src.replace("#000", &hex).replacen("<svg ", &format!("<svg fill=\"{hex}\" "), 1); // filled variants have no colour of their own
            let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) else { return };
            let Some(mut tile) = Pixmap::new(px, px) else { return };
            let k = size / tree.size().width();
            resvg::render(&tree, Transform::from_scale(k, k), &mut tile.as_mut());
            if cache.len() > 256 { cache.clear(); }
            cache.insert(key.clone(), tile);
        }
        let Some(tile) = cache.get(&key) else { return };
        let paint = PixmapPaint { opacity: c[3] as f32 / 255.0, ..PixmapPaint::default() };
        pm.draw_pixmap((cx - size * 0.5).round() as i32, (cy - size * 0.5).round() as i32, tile.as_ref(), &paint, Transform::identity(), None);
    });
}

macro_rules! flags {
    ($($code:literal => $file:literal),* $(,)?) => {
        fn flag_source(code: &str) -> Option<&'static str> {
            match code { $($code => Some(include_str!(concat!("../assets/flags/", $file, ".svg"))),)* _ => None }
        }
    };
}
flags!("DE" => "de", "NL" => "nl", "TR" => "tr", "AE" => "ae", "FI" => "fi", "JP" => "jp", "US" => "us", "FR" => "fr", "GB" => "gb", "SE" => "se", "CA" => "ca", "SG" => "sg");

/// A country flag (flag-icons, MIT, square versions) cropped to a circle, centred on pixel (`cx`, `cy`), `d` pixels across.
/// The finished round tile (with its hairline) is cached, so a frame only blits it.
pub fn draw_flag_px(pm: &mut Pixmap, code: &str, cx: f32, cy: f32, d: f32) -> bool {
    let Some(src) = flag_source(code) else { return false };
    let px = d.ceil().max(2.0) as u32;
    let key = (code.to_string(), px);
    FLAG_TILES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key) {
            let Ok(tree) = usvg::Tree::from_str(src, &usvg::Options::default()) else { return false };
            let Some(mut flat) = Pixmap::new(px, px) else { return false };
            let k = px as f32 / tree.size().width();
            resvg::render(&tree, Transform::from_scale(k, k), &mut flat.as_mut());
            let Some(mut round) = Pixmap::new(px, px) else { return false };
            let r = px as f32 * 0.5;
            let Some(path) = tiny_skia::PathBuilder::from_circle(r, r, r) else { return false };
            let mut paint = tiny_skia::Paint::default();
            paint.anti_alias = true;
            paint.shader = tiny_skia::Pattern::new(flat.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bicubic, 1.0, Transform::identity());
            round.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
            // hairline so pale flags (Japan, Finland) keep their edge
            let mut edge = tiny_skia::Paint::default();
            edge.anti_alias = true;
            edge.set_color_rgba8(0, 0, 0, 36);
            let stroke = tiny_skia::Stroke { width: (px as f32 * 0.012).max(1.0), ..Default::default() };
            round.stroke_path(&path, &edge, &stroke, Transform::identity(), None);
            if cache.len() > 128 { cache.clear(); }
            cache.insert(key.clone(), round);
        }
        let Some(tile) = cache.get(&key) else { return false };
        pm.draw_pixmap((cx - px as f32 * 0.5).round() as i32, (cy - px as f32 * 0.5).round() as i32, tile.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
        true
    })
}
