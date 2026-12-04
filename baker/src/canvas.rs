//! Tiny vector helper (tiny-skia) for the content and label layers. All units are points.

use tiny_skia::{Color, FillRule, GradientStop, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Point, RadialGradient, LinearGradient, Rect, SpreadMode, Stroke, Transform};

pub type Rgba = [u8; 4];

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let f = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [f(0), f(1), f(2), f(3)]
}
pub fn alpha(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], (c[3] as f32 * a.clamp(0.0, 1.0)).round() as u8]
}

pub struct Canvas<'a> {
    pub pm: &'a mut Pixmap,
    pub s: f32,
    /// Mirror x inside the 402 pt design space (RTL design -> LTR).
    pub mirror: bool,
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], c[3]);
    p.anti_alias = true;
    p
}

fn rr_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.5522847 * r;
    let mut b = PathBuilder::new();
    b.move_to(x + r, y);
    b.line_to(x + w - r, y);
    b.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    b.line_to(x + w, y + h - r);
    b.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    b.line_to(x + r, y + h);
    b.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    b.close();
    b.finish()
}

impl Canvas<'_> {
    fn t(&self) -> Transform {
        Transform::from_scale(self.s, self.s)
    }
    fn mx(&self, x: f32, w: f32) -> f32 {
        if self.mirror { crate::app::W - x - w } else { x }
    }
    /// A real SVG icon (Ionicons) centred on (`cx`, `cy`), `size` pt square. Icons are never mirrored, only their position.
    pub fn icon(&mut self, name: &str, cx: f32, cy: f32, size: f32, c: Rgba) {
        let cx = if self.mirror { crate::app::W - cx } else { cx };
        crate::icons::draw_px(self.pm, name, cx * self.s, cy * self.s, size * self.s, c);
    }
    /// Country flag (by two-letter code) as a circle, `d` pt across; false if there is no such flag.
    pub fn flag(&mut self, code: &str, cx: f32, cy: f32, d: f32) -> bool {
        let cx = if self.mirror { crate::app::W - cx } else { cx };
        crate::icons::draw_flag_px(self.pm, code, cx * self.s, cy * self.s, d * self.s)
    }
    pub fn rr(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        let x = self.mx(x, w);
        if let Some(p) = rr_path(x, y, w, h, r) {
            self.pm.fill_path(&p, &paint(c), FillRule::Winding, self.t(), None);
        }
    }
    pub fn rr_vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Rgba, bottom: Rgba) {
        let x = self.mx(x, w);
        let mut p = Paint::default();
        p.anti_alias = true;
        let col = |c: Rgba| Color::from_rgba8(c[0], c[1], c[2], c[3]);
        p.shader = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![GradientStop::new(0.0, col(top)), GradientStop::new(1.0, col(bottom))],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(tiny_skia::Shader::SolidColor(col(top)));
        if let Some(path) = rr_path(x, y, w, h, r) {
            self.pm.fill_path(&path, &p, FillRule::Winding, self.t(), None);
        }
    }
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.rr(cx - r, cy - r, r * 2.0, r * 2.0, r, c);
    }
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgba) {
        let pts: Vec<(f32, f32)> = (0..=72).map(|i| {
            let a = i as f32 / 72.0 * std::f32::consts::TAU;
            (cx + r * a.cos(), cy + r * a.sin())
        }).collect();
        self.poly(&pts, true, width, c);
    }
    pub fn poly(&mut self, pts: &[(f32, f32)], closed: bool, width: f32, c: Rgba) {
        let mut b = PathBuilder::new();
        for (i, (x, y)) in pts.iter().enumerate() {
            let x = &self.mx(*x, 0.0);
            if i == 0 { b.move_to(*x, *y) } else { b.line_to(*x, *y) }
        }
        if closed { b.close(); }
        if let Some(p) = b.finish() {
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }
    /// Soft radial glow, fades to transparent at radius `r`.
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        let cx = self.mx(cx, 0.0);
        let col = |a: u8| Color::from_rgba8(c[0], c[1], c[2], a);
        let mut p = Paint::default();
        p.shader = RadialGradient::new(
            Point::from_xy(cx, cy),
            Point::from_xy(cx, cy),
            r,
            vec![GradientStop::new(0.0, col(c[3])), GradientStop::new(1.0, col(0))],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(tiny_skia::Shader::SolidColor(col(0)));
        if let Some(rect) = Rect::from_xywh(cx - r, cy - r, r * 2.0, r * 2.0) {
            self.pm.fill_rect(rect, &p, self.t(), None);
        }
    }
}
