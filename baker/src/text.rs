//! Text layer. liquid-rust has no text, so the host shapes and draws it.
//! cosmic-text shapes (bidi + complex scripts); Inter is OFL, safe to ship on Android.

use cosmic_text::{Attrs, Buffer, Color as CColor, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
pub use cosmic_text::Align;
use tiny_skia::{Paint, Pixmap, Rect, Transform};

const REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../fonts/Inter-Bold.ttf");

pub struct Text {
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
        Self { fs: FontSystem::new_with_locale_and_db("en-US".into(), db), cache: SwashCache::new(), mirror: false }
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
        let (ox, oy) = (x * scale, yc * scale - lh * 0.5);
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
    }
}
