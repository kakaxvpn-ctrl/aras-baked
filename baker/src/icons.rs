//! Real vector icons: Ionicons (MIT, iOS-style outline/filled pairs), rendered with resvg and tinted.
//! The SVGs live in `baker/icons/`; Ionicons' licence is next to them.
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
            match name { $($name => Some(include_str!(concat!("../icons/", $name, ".svg"))),)* _ => None }
        }
    };
}
icons!("power", "power-outline", "globe", "globe-outline", "settings", "settings-outline", "search-outline", "chevron-forward",
       "arrow-down", "arrow-up", "shield-checkmark-outline", "git-network-outline", "flash-outline", "swap-horizontal-outline",
       "moon-outline", "contrast-outline", "speedometer-outline", "information-circle-outline", "hardware-chip-outline", "time-outline",
       "water-outline", "ellipsis-horizontal-outline", "layers-outline", "radio-button-on-outline", "sparkles-outline");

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
            match code { $($code => Some(include_str!(concat!("../flags/", $file, ".svg"))),)* _ => None }
        }
    };
}
flags!("DE" => "de", "NL" => "nl", "TR" => "tr", "AE" => "ae", "FI" => "fi", "JP" => "jp", "US" => "us", "FR" => "fr", "GB" => "gb", "SE" => "se", "CA" => "ca", "SG" => "sg");

/// A country flag (flag-icons, MIT, square versions) cropped to a circle, centred on pixel (`cx`, `cy`), `d` pixels across.
pub fn draw_flag_px(pm: &mut Pixmap, code: &str, cx: f32, cy: f32, d: f32) -> bool {
    let Some(src) = flag_source(code) else { return false };
    let px = d.ceil().max(2.0) as u32;
    let key = (code.to_string(), px);
    let (x, y) = (cx - px as f32 * 0.5, cy - px as f32 * 0.5);
    let Some(path) = tiny_skia::PathBuilder::from_circle(cx, cy, px as f32 * 0.5) else { return false };
    let done = FLAG_TILES.with(|cache| {
        let mut cache = cache.borrow_mut();
        if !cache.contains_key(&key) {
            let Ok(tree) = usvg::Tree::from_str(src, &usvg::Options::default()) else { return false };
            let Some(mut tile) = Pixmap::new(px, px) else { return false };
            let k = px as f32 / tree.size().width();
            resvg::render(&tree, Transform::from_scale(k, k), &mut tile.as_mut());
            if cache.len() > 128 { cache.clear(); }
            cache.insert(key.clone(), tile);
        }
        let Some(tile) = cache.get(&key) else { return false };
        let mut paint = tiny_skia::Paint::default();
        paint.anti_alias = true;
        paint.shader = tiny_skia::Pattern::new(tile.as_ref(), tiny_skia::SpreadMode::Pad, tiny_skia::FilterQuality::Bicubic, 1.0, Transform::from_translate(x, y));
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
        true
    });
    if !done { return false; }
    // hairline so pale flags (Japan, Finland) keep their edge
    let mut edge = tiny_skia::Paint::default();
    edge.anti_alias = true;
    edge.set_color_rgba8(0, 0, 0, 36);
    let stroke = tiny_skia::Stroke { width: (px as f32 * 0.012).max(1.0), ..Default::default() };
    pm.stroke_path(&path, &edge, &stroke, Transform::identity(), None);
    true
}
