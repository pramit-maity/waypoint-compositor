//! Windows viewer. One surface frame per redraw, with no pixel readback.
use browser_compositor::{Compositor, Gpu, Result, wgpu as w};
use std::{collections::BTreeMap, sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};
struct View {
    window: Arc<Window>,
    surface: w::Surface<'static>,
    gpu: Gpu,
    config: w::SurfaceConfiguration,
    configured: bool,
}
struct App {
    c: Compositor,
    view: Option<View>,
    hardware: bool,
    hdr: bool,
    cursor: [f32; 2],
    dragging: bool,
    mods: ModifiersState,
    last: Instant,
    drag_time: Instant,
    touches: BTreeMap<u64, glam::Vec2>,
    error: Option<String>,
}
impl App {
    fn open(&self, events: &ActiveEventLoop) -> Result<View> {
        let [width, height] = self.c.viewport();
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes().with_inner_size(PhysicalSize::new(width, height)),
                )
                .map_err(|e| e.to_string())?,
        );
        let instance = w::Instance::new(&w::InstanceDescriptor {
            backends: if self.hdr {
                w::Backends::DX12
            } else {
                w::Backends::DX12 | w::Backends::VULKAN
            },
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = Gpu::for_surface(&instance, &surface, self.hardware || self.hdr, self.hdr)?;
        let caps = surface.get_capabilities(gpu.adapter());
        let mut config = surface
            .get_default_config(gpu.adapter(), width, height)
            .ok_or("no supported swap chain")?;
        use w::TextureFormat as F;
        let linear = self.c.plan()?.linear();
        let formats = if self.hdr {
            [F::Rgba16Float; 2]
        } else if linear {
            [F::Bgra8UnormSrgb, F::Rgba8UnormSrgb]
        } else {
            [F::Bgra8Unorm, F::Rgba8Unorm]
        };
        config.format = formats
            .into_iter()
            .find(|f| caps.formats.contains(f))
            .ok_or("no matching surface color format")?;
        config.present_mode = w::PresentMode::Fifo;
        println!("{} | {:?}", gpu.description(), config.format);
        window.set_title(&format!(
            "Component 8   •   {}   •   Wheel to scroll   /   Ctrl + wheel to zoom",
            gpu.info().name
        ));
        Ok(View {
            window,
            surface,
            gpu,
            config,
            configured: false,
        })
    }
    fn draw(&mut self) -> Result<()> {
        let Some(v) = &mut self.view else {
            return Ok(());
        };
        let size = v.window.inner_size();
        let (w, h) = (size.width, size.height);
        if w == 0 || h == 0 {
            return Ok(());
        }
        if self.c.viewport() != [w, h] {
            self.c.resize(w, h)?;
            v.configured = false;
        }
        if !v.configured {
            if w.max(h) > v.gpu.device().limits().max_texture_dimension_2d {
                return Err("window exceeds adapter limit".into());
            }
            v.config.width = w;
            v.config.height = h;
            v.surface.configure(v.gpu.device(), &v.config);
            v.configured = true
        }
        let frame = match v.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(w::SurfaceError::Lost | w::SurfaceError::Outdated) => {
                v.configured = false;
                v.window.request_redraw();
                return Ok(());
            }
            Err(w::SurfaceError::Timeout) => {
                v.window.request_redraw();
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        let plan = self.c.plan()?;
        v.gpu.compose_into(&plan, &frame.texture, self.hdr)?;
        v.window.pre_present_notify();
        frame.present();
        if self.c.active() {
            v.window.request_redraw()
        }
        Ok(())
    }
    fn valid(&self) -> bool {
        let [w, h] = self.c.viewport();
        self.cursor[0] >= 0.
            && self.cursor[1] >= 0.
            && self.cursor[0] < w as f32
            && self.cursor[1] < h as f32
    }
    fn drag(&mut self, p: [f32; 2]) -> Result<()> {
        let now = Instant::now();
        let ms = (now - self.drag_time).as_secs_f32() * 1000.;
        self.drag_time = now;
        self.c.drag_to(p, ms.min(60000.))
    }
    fn pinch(&self) -> Option<(glam::Vec2, f32)> {
        let mut it = self.touches.values();
        let (a, b) = (*it.next()?, *it.next()?);
        Some(((a + b) * 0.5, a.distance(b).max(1.)))
    }
    fn handle(&mut self, events: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32() * 1000.;
        self.last = now;
        let active = self.c.active();
        if active {
            self.c.tick(dt.min(1000.))?
        }
        let mut changed = true;
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::ModifiersChanged(mods) => {
                self.mods = mods.state();
                changed = false
            }
            WindowEvent::Focused(false) => {
                self.touches.clear();
                self.dragging = false;
                self.c.end_drag(false);
                self.mods = ModifiersState::empty()
            }
            WindowEvent::Resized(_) => (),
            WindowEvent::RedrawRequested => return self.draw(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                if self.dragging {
                    self.drag(self.cursor)?
                } else {
                    changed = false
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.touches.is_empty() => {
                if state == ElementState::Pressed && self.valid() {
                    self.c.begin_drag(self.cursor)?;
                    self.drag_time = now;
                    self.dragging = true
                } else {
                    self.c.end_drag((now - self.drag_time).as_millis() < 100);
                    self.dragging = false
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.valid() => {
                let (mut x, mut y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * 44., -y * 44.),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32, -p.y as f32),
                };
                if self.mods.control_key() {
                    self.c
                        .zoom_at(self.cursor, self.c.zoom() * (-y * 0.0025).exp())?
                } else {
                    if self.mods.shift_key() && x == 0. {
                        x = y;
                        y = 0.
                    }
                    self.c.wheel(self.cursor, [x, y])?;
                }
            }
            WindowEvent::Touch(t) => {
                let p = glam::Vec2::new(t.location.x as f32, t.location.y as f32);
                self.cursor = p.into();
                match t.phase {
                    TouchPhase::Started => {
                        self.dragging = false;
                        self.c.end_drag(false);
                        self.touches.insert(t.id, p);
                        if self.touches.len() == 1 && self.valid() {
                            self.c.begin_drag(self.cursor)?;
                            self.drag_time = now;
                        }
                    }
                    TouchPhase::Moved => {
                        let before = self.pinch();
                        self.touches.insert(t.id, p);
                        if let (Some((old, a)), Some((center, b))) = (before, self.pinch()) {
                            self.c.zoom_at(old.into(), self.c.zoom() * b / a)?;
                            let offset = glam::Vec2::from(self.c.offset("root").unwrap())
                                + (old - center) / self.c.zoom();
                            self.c.scroll_to("root", offset.into(), false)?;
                        } else {
                            self.drag(self.cursor)?
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.touches.remove(&t.id);
                        self.c.end_drag(
                            t.phase == TouchPhase::Ended
                                && self.touches.is_empty()
                                && (now - self.drag_time).as_millis() < 100,
                        );
                        if self.touches.len() == 1 {
                            self.cursor = (*self.touches.values().next().unwrap()).into();
                            if self.valid() {
                                self.c.begin_drag(self.cursor)?;
                                self.drag_time = now;
                            }
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let [w, h] = self.c.viewport();
                let center = [w as f32 / 2., h as f32 / 2.];
                let [x, y] = self.c.offset("root").unwrap();
                let v = h as f32 / self.c.zoom();
                let dest = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => {
                        events.exit();
                        return Ok(());
                    }
                    Key::Named(NamedKey::Home) => [x, 0.],
                    Key::Named(NamedKey::End) => [x, self.c.bounds("root").unwrap()[1]],
                    Key::Named(NamedKey::PageDown | NamedKey::Space) => [x, y + v * 0.86],
                    Key::Named(NamedKey::PageUp) => [x, y - v * 0.86],
                    Key::Named(NamedKey::ArrowDown) => [x, y + 55.],
                    Key::Named(NamedKey::ArrowUp) => [x, y - 55.],
                    Key::Named(NamedKey::ArrowLeft) => [x - 55., y],
                    Key::Named(NamedKey::ArrowRight) => [x + 55., y],
                    Key::Character(k)
                        if self.mods.control_key() && matches!(k, "0" | "+" | "=" | "-") =>
                    {
                        let z = match k {
                            "0" => 1.,
                            "-" => self.c.zoom() / 1.15,
                            _ => self.c.zoom() * 1.15,
                        };
                        self.c.zoom_at(center, z)?;
                        if let Some(v) = &self.view {
                            v.window.request_redraw()
                        }
                        return Ok(());
                    }
                    _ => return Ok(()),
                };
                self.c.scroll_to("root", dest, true)?;
            }
            _ => changed = false,
        }
        if (changed || active)
            && let Some(v) = &self.view
        {
            v.window.request_redraw()
        }
        Ok(())
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.view.is_some() {
            return;
        }
        match self.open(events) {
            Ok(v) => {
                v.window.request_redraw();
                self.last = Instant::now();
                self.view = Some(v)
            }
            Err(e) => {
                self.error = Some(e);
                events.exit()
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Err(e) = self.handle(events, event) {
            self.error = Some(e);
            events.exit()
        }
    }
}
pub fn launch(c: Compositor, backend: &str, hdr: bool) -> super::R<()> {
    let mut app = App {
        c,
        view: None,
        hardware: backend == "hardware",
        hdr,
        cursor: [0.; 2],
        dragging: false,
        mods: ModifiersState::empty(),
        last: Instant::now(),
        drag_time: Instant::now(),
        touches: BTreeMap::new(),
        error: None,
    };
    let events = EventLoop::new()?;
    events.run_app(&mut app)?;
    if let Some(e) = app.error {
        return Err(e.into());
    }
    Ok(())
}
