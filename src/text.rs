//! Text layer. liquid-rust has no text, so the host shapes and draws it.
//! cosmic-text shapes (bidi + complex scripts); Inter is OFL, safe to ship on Android.

use cosmic_text::{Attrs, Buffer, Color as CColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
pub use cosmic_text::Align;
use tiny_skia::{Paint, Pixmap, Rect, Transform};

const REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

type TileKey = (String, u32, u32, u16, [u8; 4], u8, u32);

pub struct Text {
    /// Rendered strings. Shaping and rasterising glyphs every frame cost more than everything else in a scroll frame.
    tiles: std::collections::HashMap<TileKey, Option<(Pixmap, i32)>>,
    widths: std::collections::HashMap<(String, u32, u16), f32>,
    fs: FontSystem,
    cache: SwashCache,
    /// Mirror x positions and left/right alignment inside a 402 pt wide design space (RTL design -> LTR).
    pub mirror: bool,
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

impl Text {
    pub fn new() -> Self {
        let mut db = cosmic_text::fontdb::Database::new();
        for f in [REGULAR, SEMIBOLD, BOLD] {
            db.load_font_data(f.to_vec());
        }
        db.set_sans_serif_family("Inter");
        Self { tiles: Default::default(), widths: Default::default(), fs: FontSystem::new_with_locale_and_db("en-US".into(), db), cache: SwashCache::new(), mirror: false }
    }

    /// Width of `s` in points at `size` / `weight` (cached).
    pub fn measure(&mut self, s: &str, size: f32, weight: u16) -> f32 {
        let key = (s.to_string(), size.to_bits(), weight);
        if let Some(w) = self.widths.get(&key) { return *w; }
        let attrs = Attrs::new().family(Family::Name("Inter")).weight(Weight(weight));
        let mut b = Buffer::new(&mut self.fs, Metrics::new(size, (size * 1.4).ceil()));
        b.set_size(&mut self.fs, None, None);
        b.set_text(&mut self.fs, s, &attrs, Shaping::Advanced);
        b.shape_until_scroll(&mut self.fs, false);
        let w = b.layout_runs().map(|r| r.line_w).fold(0.0_f32, f32::max);
        if self.widths.len() > 600 { self.widths.clear(); }
        self.widths.insert(key, w);
        w
    }

    /// Draws `s` inside the box `x..x+w` (points), vertically centred on `yc`.
    /// `align` is visual: use `Align::Right` for Persian, `Align::Center` for titles.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, pm: &mut Pixmap, scale: f32, s: &str, x: f32, yc: f32, w: f32, size: f32, weight: u16, color: [u8; 4], align: Align) {
        let (x, align) = if self.mirror {
            (crate::app::W - x - w, match align { Align::Left => Align::Right, Align::Right => Align::Left, a => a })
        } else {
            (x, align)
        };
        // Whole-pixel origin, so a string rendered once can be reused at any scroll offset.
        let lh0 = (size * scale * 1.4).ceil();
        let (ox, oy) = ((x * scale).round() as i32, (yc * scale - lh0 * 0.5).round() as i32);
        let al = match align { Align::Left => 0u8, Align::Right => 1, Align::Center => 2, _ => 3 };
        let key: TileKey = (s.to_string(), scale.to_bits(), size.to_bits(), weight, color, al, w.to_bits());
        if !self.tiles.contains_key(&key) {
            if self.tiles.len() > 400 { self.tiles.clear(); }
            let tile = self.render_tile(s, scale, w, size, weight, color, align);
            self.tiles.insert(key.clone(), tile);
        }
        if let Some(Some((tile, _))) = self.tiles.get(&key) {
            pm.draw_pixmap(ox, oy, tile.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_tile(&mut self, s: &str, scale: f32, w: f32, size: f32, weight: u16, color: [u8; 4], align: Align) -> Option<(Pixmap, i32)> {
        let attrs = Attrs::new().family(Family::Name("Inter")).weight(Weight(weight));
        // Shrink to fit: a label wider than its box would wrap onto a second line and overprint the row below.
        let mut px = size * scale;
        {
            let mut probe = Buffer::new(&mut self.fs, Metrics::new(px, (px * 1.4).ceil()));
            probe.set_size(&mut self.fs, None, None);
            probe.set_text(&mut self.fs, s, &attrs, Shaping::Advanced);
            probe.shape_until_scroll(&mut self.fs, false);
            let wide = probe.layout_runs().map(|r| r.line_w).fold(0.0_f32, f32::max);
            let room = w * scale;
            if wide > room && wide > 0.0 {
                px = (px * room / wide * 0.99).max(px * 0.7);
            }
        }
        let lh = (px * 1.4).ceil();
        let mut buf = Buffer::new(&mut self.fs, Metrics::new(px, lh));
        buf.set_size(&mut self.fs, Some(w * scale), Some(lh * 2.0));
        buf.set_text(&mut self.fs, s, &attrs, Shaping::Advanced);
        for line in buf.lines.iter_mut() {
            line.set_align(Some(align));
        }
        buf.shape_until_scroll(&mut self.fs, false);
        let mut pm = Pixmap::new((w * scale).ceil() as u32 + 4, lh as u32 + 4)?;
        let pm = &mut pm;
        let (ox, oy) = (0.0f32, 0.0f32);
        let base = CColor::rgba(color[0], color[1], color[2], color[3]);
        buf.draw(&mut self.fs, &mut self.cache, base, |gx, gy, gw, gh, c| {
            if c.a() == 0 {
                return;
            }
            let mut p = Paint::default();
            p.set_color_rgba8(c.r(), c.g(), c.b(), c.a());
            if let Some(r) = Rect::from_xywh(ox + gx as f32, oy + gy as f32, gw as f32, gh as f32) {
                pm.fill_rect(r, &p, Transform::identity(), None);
            }
        });
        Some((std::mem::replace(pm, Pixmap::new(1, 1)?), 0))
    }
}
