//! Real vector icons: Ionicons (MIT, iOS-style outline/filled pairs), rendered with resvg and tinted.
//! The SVGs live in `baker/icons/`; Ionicons' licence is next to them.
use crate::canvas::Rgba;
use resvg::{tiny_skia, usvg};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn source(name: &str) -> Option<&'static str> {
            match name { $($name => Some(include_str!(concat!("../icons/", $name, ".svg"))),)* _ => None }
        }
    };
}
icons!("power", "power-outline", "globe", "globe-outline", "settings", "settings-outline", "search-outline", "chevron-forward",
       "arrow-down", "arrow-up", "shield-checkmark-outline", "git-network-outline", "flash-outline", "swap-horizontal-outline",
       "moon-outline", "contrast-outline", "speedometer-outline", "information-circle-outline", "hardware-chip-outline", "time-outline");

/// Draws icon `name` centred on pixel (`cx`, `cy`), `size` pixels square, in colour `c`.
pub fn draw_px(pm: &mut Pixmap, name: &str, cx: f32, cy: f32, size: f32, c: Rgba) {
    let Some(src) = source(name) else { return };
    let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let svg = src.replace("#000", &hex).replacen("<svg ", &format!("<svg fill=\"{hex}\" "), 1); // filled variants have no colour of their own
    let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) else { return };
    let px = size.ceil().max(1.0) as u32;
    let Some(mut tile) = Pixmap::new(px, px) else { return };
    let k = size / tree.size().width();
    resvg::render(&tree, Transform::from_scale(k, k), &mut tile.as_mut());
    let paint = PixmapPaint { opacity: c[3] as f32 / 255.0, ..PixmapPaint::default() };
    pm.draw_pixmap((cx - size * 0.5).round() as i32, (cy - size * 0.5).round() as i32, tile.as_ref(), &paint, Transform::identity(), None);
}
