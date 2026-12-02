//! Random but reproducible app states, shared by the dataset generator and the upscaler evaluation.
use crate::app::{App, Conn, Tab};
use liquid_rust::Vec2;

pub struct Rng(u64);
impl Rng {
    pub fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    pub fn f(&mut self) -> f32 { (self.next() >> 40) as f32 / (1u64 << 24) as f32 }
    pub fn below(&mut self, n: usize) -> usize { (self.next() % n as u64) as usize }
    pub fn chance(&mut self, p: f32) -> bool { self.f() < p }
}

fn center(r: [f32; 4]) -> Vec2 { Vec2::new(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5) }
fn run(app: &mut App, frames: usize) { for _ in 0..frames { app.update(1.0 / 60.0); } }
fn settle(app: &mut App) { while app.update(1.0 / 120.0) {} }

pub fn random_state(rng: &mut Rng) -> App {
    let mut app = App::new(rng.chance(0.5));
    app.auto_connect = true;
    app.selected = rng.below(12);
    for t in app.tools_on.iter_mut() { *t = rng.chance(0.5); }
    app.fx.edge = rng.chance(0.85);
    app.fx.glow = rng.chance(0.85);
    app.fx.strength = 2 + rng.below(3) as u8;
    settle(&mut app);
    let rects = App::hit_rects();
    let rect = |n: &str| rects.iter().find(|r| r.0 == n).map(|r| r.1);
    let tab = [Tab::Connect, Tab::Servers, Tab::Settings][rng.below(3)];
    app.select_tab(tab);
    settle(&mut app);
    match tab {
        Tab::Connect => match rng.below(4) {
            0 => {}
            1 => { if let Some(r) = rect("connect") { app.tap(center(r)); run(&mut app, rng.below(100)); } }
            2 => { if let Some(r) = rect("connect") { app.tap(center(r)); run(&mut app, 100 + rng.below(240)); } }
            _ => { if let Some(r) = rect("connect") { app.tap(center(r)); run(&mut app, 120); app.tap(center(r)); run(&mut app, rng.below(30)); } }
        },
        _ => { let m = app.max_scroll(); app.set_scroll(rng.f() * m); }
    }
    if rng.chance(0.25) {
        if let Some(r) = rect("more") { app.tap(center(r)); }
        if rng.chance(0.5) { settle(&mut app); } else { run(&mut app, rng.below(30)); }
    }
    if rng.chance(0.3) { let n = rng.below(12); run(&mut app, n); }
    let _ = Conn::Off;
    app
}


/// The generator the same index always gives the same state.
pub fn rng_for(i: usize) -> Rng {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (i as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    for _ in 0..4 { rng.next(); }
    rng
}
