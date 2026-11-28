//! Interactive desktop window (winit + wgpu). Click, drag to scroll, wheel to scroll.
//!   cargo run --release --features window --bin window
//! Keys: D = dark/light, Esc = quit.   Render on demand: no frames while nothing moves.
use aras_demo::app::{App, H, W};
use aras_demo::gpu::Gpu;
use aras_demo::text::Text;
use liquid_rust::{GlassId, Vec2};
use std::sync::Arc;
use std::time::Instant;
use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

struct Host {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
    content: Pixmap,
    overlay: Pixmap,
    scale: f32,
}

#[derive(Default)]
struct Runner {
    host: Option<Host>,
    app: Option<App>,
    text: Option<Text>,
    last: Option<Instant>,
    cursor: Vec2,
    down: Option<(Option<GlassId>, Vec2, bool)>, // (glass under finger, start, dragged)
}

impl Host {
    fn new(el: &ActiveEventLoop) -> Self {
        let window = Arc::new(el.create_window(Window::default_attributes().with_title("Aras (demo)").with_inner_size(LogicalSize::new(W as f64, H as f64)).with_resizable(false)).expect("window"));
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: Some(&surface), ..Default::default() })).expect("GPU adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("GPU device");
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("surface config");
        config.format = config.format.add_srgb_suffix();
        // labels blend in gamma space through a UNORM view of the same surface texels
        let raw = config.format.remove_srgb_suffix();
        config.view_formats = vec![raw];
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);
        let (w, h) = (config.width, config.height);
        let scale = w as f32 / W;
        let gpu = Gpu::new(device, queue, config.format, raw, (w, h), scale);
        Self { window, surface, config, gpu, content: Pixmap::new(w, h).unwrap(), overlay: Pixmap::new(w, h).unwrap(), scale }
    }
}

impl Runner {
    fn redraw(&mut self) {
        let (Some(host), Some(app), Some(text)) = (&mut self.host, &mut self.app, &mut self.text) else { return };
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32()).min(0.05);
        self.last = Some(now);
        let moving = app.update(dt);

        let frame = match host.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                host.surface.configure(&host.gpu.device, &host.config);
                host.window.request_redraw();
                return;
            }
            _ => return,
        };
        let dirty = app.take_content_dirty();
        if dirty {
            app.draw_content(&mut host.content, text, host.scale);
            host.gpu.upload_content(&host.content);
        }
        host.overlay.fill(tiny_skia::Color::TRANSPARENT);
        app.draw_labels(&mut host.overlay, text, host.scale);
        host.gpu.upload_overlay(&host.overlay);

        let srgb = frame.texture.create_view(&Default::default());
        let raw = frame.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(host.config.format.remove_srgb_suffix()), ..Default::default() });
        let mut enc = host.gpu.device.create_command_encoder(&Default::default());
        host.gpu.render_glass(&mut enc, &app.scene, dirty, &srgb);
        host.gpu.draw_overlay(&mut enc, &raw);
        host.gpu.queue.submit([enc.finish()]);
        host.window.pre_present_notify();
        host.gpu.queue.present(frame);
        if moving { host.window.request_redraw(); }
    }
    fn wake(&self) { if let Some(h) = &self.host { h.window.request_redraw(); } }
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.host.is_none() {
            el.set_control_flow(ControlFlow::Wait);
            self.host = Some(Host::new(el));
            self.app = Some(App::new(false));
            self.text = Some(Text::new());
            self.wake();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let scale = self.host.as_ref().map_or(1.0, |h| h.scale);
        match ev {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                let p = Vec2::new(position.x as f32 / scale, position.y as f32 / scale);
                if let (Some(app), Some((hit, start, dragged))) = (&mut self.app, &mut self.down) {
                    app.scene.pointer_move(p);
                    if hit.is_none() {
                        if (p - *start).length() > 6.0 { *dragged = true; }
                        if *dragged { app.scroll_by(self.cursor.y - p.y); }
                    }
                }
                self.cursor = p;
                if self.down.is_some() { self.wake(); }
            }
            WindowEvent::MouseInput { button: MouseButton::Left, state, .. } => {
                let Some(app) = &mut self.app else { return };
                match state {
                    ElementState::Pressed => {
                        let hit = if app.menu_open() { None } else { app.scene.pointer_down(self.cursor) };
                        self.down = Some((hit, self.cursor, false));
                    }
                    ElementState::Released => {
                        app.scene.pointer_up();
                        if let Some((hit, _, dragged)) = self.down.take() {
                            if !dragged { app.activate(self.cursor, hit); }
                        }
                    }
                }
                self.wake();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta { MouseScrollDelta::LineDelta(_, y) => y * 40.0, MouseScrollDelta::PixelDelta(p) => p.y as f32 / scale };
                if let Some(app) = &mut self.app { app.scroll_by(-dy); }
                self.wake();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => el.exit(),
                    Key::Character("d") => { if let Some(a) = &mut self.app { let d = !a.dark; a.set_dark(d); } self.wake(); }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let el = EventLoop::new().expect("event loop");
    el.run_app(&mut Runner::default()).expect("run");
}
