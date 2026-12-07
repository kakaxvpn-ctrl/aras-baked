//! Android host: NativeActivity + wgpu (Vulkan) around the same `App` / `Gpu` / `Text` as the desktop window.
//! No Java or Kotlin code at all: the APK only declares `android.app.NativeActivity` and loads `libaras.so`.
//! Render on demand: while nothing moves the loop sleeps in `poll_events(None)`.
use crate::app::{self, App, W};
use crate::gpu::Gpu;
use crate::text::Text;
use android_activity::input::{InputEvent, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use liquid_rust::{GlassId, Vec2};
use raw_window_handle::{AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::ptr::NonNull;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

/// Everything that exists only while Android gives us a window.
struct Host {
    // drop order: the surface must go before the window it was made from
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    content: Pixmap,
    overlay: Pixmap,
    scale: f32,
    /// scale of the label overlay (native when an upscaler is on)
    out_scale: f32,
    /// native screen pixels per point (touch coordinates)
    touch: f32,
    info: String,
    _window: ndk::native_window::NativeWindow,
}

impl Host {
    fn new(window: ndk::native_window::NativeWindow, cap: f32, upscale: u32) -> Option<(Self, f32)> {
        let (nw, nh) = (window.width().max(1) as u32, window.height().max(1) as u32);
        // fit the design (402 pt wide) to the screen width; very short screens shrink instead of squashing
        let mut touch = nw as f32 / W;
        let mut h_pt = nh as f32 / touch;
        if h_pt < 780.0 {
            touch = nh as f32 / 780.0;
            h_pt = 780.0;
        }
        // render-quality cap: draw fewer pixels per point and let the compositor scale the buffer up
        let scale = if cap > 0.0 { touch.min(cap) } else { touch };
        let (w, h) = (((W * scale).round() as u32).max(1), ((h_pt * scale).round() as u32).max(1));
        let low = scale < touch;
        let up = upscale > 0 && low;
        let (w, h) = if low { (w, h) } else { (nw, nh) };
        // plain cap: the compositor stretches the small buffer. Upscaler: keep the native surface, scale ourselves.
        if low && !up { let _ = window.set_buffers_geometry(w as i32, h as i32, None); } else { let _ = window.set_buffers_geometry(0, 0, None); }
        let scale = if low { w as f32 / W } else { touch };
        let (sw, sh) = if up { (nw, nh) } else { (w, h) };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let raw_window = RawWindowHandle::AndroidNdk(AndroidNdkWindowHandle::new(NonNull::new(window.ptr().as_ptr().cast())?));
        let surface = unsafe {
            instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle { raw_display_handle: Some(RawDisplayHandle::Android(AndroidDisplayHandle::new())), raw_window_handle: raw_window })
                .ok()?
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: Some(&surface), ..Default::default() })).ok()?;
        log::info!("adapter: {:?}", adapter.get_info());
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        let mut config = surface.get_default_config(&adapter, sw, sh)?;
        config.format = config.format.add_srgb_suffix();
        let raw = config.format.remove_srgb_suffix();
        config.view_formats = vec![raw];
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);
        let mut gpu = Gpu::new(device, queue, config.format, raw, (w, h), scale);
        if up { gpu = gpu.with_upscale((nw, nh), 0.7, true); }
        let out_scale = if up { touch } else { scale };
        let host = Self { surface, config, gpu, content: Pixmap::new(w, h)?, overlay: Pixmap::new(sw, sh)?, scale, out_scale, touch, info: format!("{w}x{h} > {sw}x{sh}{}", if up { " up" } else { "" }), _window: window };
        Some((host, h_pt))
    }
}

#[derive(Default)]
struct State {
    host: Option<Host>,
    prefs_path: Option<std::path::PathBuf>,
    files_dir: Option<std::path::PathBuf>,
    platform: Option<std::sync::Arc<dyn crate::logic::engine::Platform>>,
    /// last label-layer stamp that was uploaded; the labels are only redrawn when it changes
    ov_stamp: Option<u64>,
    /// FPS meter: frames and CPU time of the current window
    meter: Option<(Instant, u32, f64)>,
    win_size: (i32, i32),
    saved: String,
    window: Option<ndk::native_window::NativeWindow>,
    app: Option<App>,
    text: Option<Text>,
    last: Option<Instant>,
    dirty: bool,
    moving: bool,
    /// (glass under the finger, start, dragged)
    down: Option<(Option<GlassId>, Vec2, bool)>,
    slide: bool,
    finger: Vec2,
    finger_t: Option<Instant>,
    vel: f32,   // pt/s, scroll direction
    fling: f32, // pt/s
}

impl State {
    /// Connects the UI to the Go core (libaras_core.so, loaded by MainActivity's process) and the Kotlin shell.
    fn attach_backend(&self, a: &mut App) {
        use crate::logic::engine::{Core, GoCore, MockCore};
        let (Some(dir), Some(platform)) = (self.files_dir.clone(), self.platform.clone()) else { log::error!("no files dir / platform: running in preview mode"); return };
        let core: std::sync::Arc<dyn Core> = match GoCore::open("libaras_core.so") {
            Ok(c) => std::sync::Arc::new(c),
            Err(e) => { log::error!("libaras_core.so: {e}"); std::sync::Arc::new(MockCore::default()) }
        };
        core.init(&dir.to_string_lossy(), "");
        log::info!("core: {}", core.version());
        a.attach(core, platform, dir);
    }

    fn init(&mut self, window: ndk::native_window::NativeWindow) {
        self.host = None;
        if self.app.is_none() || self.text.is_none() {
            let mut a = App::new(false);
            a.fx.quality = 0; // Low by default (1.5 px/pt): the phone is the slow case
            if let Some(text) = self.prefs_path.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) { a.load_prefs(&text); }
            self.attach_backend(&mut a);
            self.saved = a.prefs();
            self.app = Some(a);
            self.text = Some(Text::new());
        }
        let cap = self.app.as_ref().map_or(1.5, |a| a.fx.px_per_pt());
        let up = self.app.as_ref().map_or(0, |a| a.fx.upscale as u32);
        self.window = Some(window.clone());
        self.win_size = (window.width(), window.height());
        self.ov_stamp = None;
        let Some((host, h_pt)) = Host::new(window, cap, up) else {
            log::error!("could not create the GPU surface");
            return;
        };
        app::set_h(h_pt);
        if let Some(a) = &mut self.app { a.diag = host.info.clone(); }
        self.host = Some(host);
        self.dirty = true;
        self.last = None;
        if let Some(a) = &mut self.app { a.invalidate_content(); }
    }

    fn needs_frame(&self) -> bool {
        self.host.is_some() && (self.dirty || self.moving || self.fling.abs() > 12.0)
    }

    fn input(&mut self, ev: &InputEvent) -> InputStatus {
        let InputEvent::MotionEvent(m) = ev else { return InputStatus::Unhandled };
        let (Some(host), Some(app)) = (&self.host, &mut self.app) else { return InputStatus::Unhandled };
        if m.pointer_count() == 0 { return InputStatus::Handled; }
        let ptr = m.pointer_at_index(0);
        let p = Vec2::new(ptr.x() / host.touch, ptr.y() / host.touch);
        let now = Instant::now();
        match m.action() {
            MotionAction::Down => {
                let hit = if app.menu_open() { None } else { app.scene.pointer_down(p) };
                self.down = Some((hit, p, false));
                self.slide = app.slider_down(p);
                self.finger = p;
                self.finger_t = Some(now);
                self.vel = 0.0;
                self.fling = 0.0;
            }
            MotionAction::Move => {
                if self.slide { app.slider_move(p); }
                else if let Some((hit, start, dragged)) = &mut self.down {
                    app.scene.pointer_move(p);
                    if hit.is_none() {
                        if (p - *start).length() > 10.0 { *dragged = true; }
                        if *dragged {
                            let dy = self.finger.y - p.y;
                            app.scroll_by(dy);
                            if let Some(t) = self.finger_t {
                                let dt = (now - t).as_secs_f32().max(0.001);
                                self.vel = 0.6 * self.vel + 0.4 * (dy / dt);
                            }
                        }
                    }
                }
                self.finger = p;
                self.finger_t = Some(now);
            }
            MotionAction::Up | MotionAction::Cancel => {
                app.scene.pointer_up();
                if self.slide { app.slider_up(); self.slide = false; self.down = None; }
                else if let Some((hit, _, dragged)) = self.down.take() {
                    if !dragged && m.action() == MotionAction::Up { app.activate(p, hit); }
                    if dragged && self.vel.abs() > 250.0 { self.fling = self.vel.clamp(-4500.0, 4500.0); }
                }
            }
            _ => {}
        }
        if matches!(m.action(), MotionAction::Up | MotionAction::Cancel) {
            let now_prefs = app.prefs();
            if now_prefs != self.saved {
                if let Some(p) = &self.prefs_path { let _ = std::fs::write(p, &now_prefs); }
                self.saved = now_prefs;
            }
        }
        self.dirty = true;
        if app.take_quality_changed() { if let Some(w) = self.window.clone() { self.init(w); } }
        InputStatus::Handled
    }

    fn redraw(&mut self) {
        let (Some(host), Some(app), Some(text)) = (&mut self.host, &mut self.app, &mut self.text) else { return };
        let now = Instant::now();
        let gap = self.last.map_or(0.0, |l| (now - l).as_secs_f32());
        let dt = gap.min(0.05);
        self.last = Some(now);
        if self.fling.abs() > 12.0 && self.down.is_none() {
            app.scroll_by(self.fling * dt);
            self.fling *= (-3.2 * dt).exp();
        } else if self.down.is_none() {
            self.fling = 0.0;
        }
        // an idle pause is not a slow frame: restart the meter after one
        if gap > 0.3 || self.meter.is_none() { self.meter = Some((now, 0, 0.0)); }
        self.moving = app.update(dt);
        self.dirty = false;

        let frame = match host.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                host.surface.configure(&host.gpu.device, &host.config);
                self.dirty = true;
                return;
            }
            _ => { self.dirty = true; return; }
        };
        let dirty = app.take_content_dirty();
        if dirty {
            app.draw_content(&mut host.content, text, host.scale);
            host.gpu.upload_content(&host.content);
        }
        let stamp = app.overlay_stamp();
        if self.ov_stamp != Some(stamp) {
            host.overlay.fill(tiny_skia::Color::TRANSPARENT);
            app.draw_labels(&mut host.overlay, text, host.out_scale);
            host.gpu.upload_overlay(&host.overlay);
            self.ov_stamp = Some(stamp);
        }

        let srgb = frame.texture.create_view(&Default::default());
        let raw = frame.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(host.config.format.remove_srgb_suffix()), ..Default::default() });
        let mut enc = host.gpu.device.create_command_encoder(&Default::default());
        host.gpu.render_glass(&mut enc, &app.scene, dirty, &srgb);
        host.gpu.draw_overlay(&mut enc, &raw);
        host.gpu.queue.submit([enc.finish()]);
        let work = now.elapsed().as_secs_f64();
        host.gpu.queue.present(frame);
        if let Some((t0, n, cpu)) = &mut self.meter {
            *n += 1;
            *cpu += work;
            let el = t0.elapsed().as_secs_f32();
            if el >= 0.5 && *n >= 3 {
                app.fps_text = format!("{:.0} fps  {:.1} ms", *n as f32 / el, *cpu * 1000.0 / *n as f64);
                self.meter = Some((Instant::now(), 0, 0.0));
            }
        }
    }
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("aras"));
    std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
    let mut st = State::default();
    st.prefs_path = app.internal_data_path().map(|d| d.join("settings.txt"));
    st.files_dir = app.internal_data_path();
    st.platform = crate::jni_bridge::AndroidPlatform::new(app.vm_as_ptr(), app.activity_as_ptr())
        .map(|p| std::sync::Arc::new(p) as std::sync::Arc<dyn crate::logic::engine::Platform>);
    let mut quit = false;
    while !quit {
        let timeout = if st.needs_frame() { Some(Duration::ZERO) } else { Some(Duration::from_millis(300)) };
        app.poll_events(timeout, |event| {
            if let PollEvent::Main(ev) = event {
                match ev {
                    MainEvent::InitWindow { .. } => {
                        if let Some(w) = app.native_window() { st.init(w); }
                    }
                    MainEvent::TerminateWindow { .. } => { st.host = None; st.window = None; }
                    MainEvent::WindowResized { .. } | MainEvent::RedrawNeeded { .. } | MainEvent::ContentRectChanged { .. } => {
                        // Rebuilding the GPU context is expensive: only do it when the surface really changed size.
                        if let Some(w) = app.native_window() {
                            if st.host.is_none() || (w.width(), w.height()) != st.win_size { st.init(w); } else { st.dirty = true; }
                        }
                    }
                    MainEvent::Resume { .. } | MainEvent::GainedFocus => st.dirty = true,
                    MainEvent::Destroy => quit = true,
                    _ => {}
                }
            }
        });
        if crate::logic::bus::pending() { st.dirty = true; }
        if let Ok(mut it) = app.input_events_iter() {
            while it.next(|e| st.input(e)) {}
        }
        if st.needs_frame() { st.redraw(); }
    }
}
