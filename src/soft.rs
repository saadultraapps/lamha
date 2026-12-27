//! The last way to draw the window: with the processor only, for PCs where OpenGL does not work at all
//! (for example Windows 7 with only Windows' basic display driver). Slower, but always available.
use crate::app::LamhaApp;
use crate::platform::Shared;
use eframe::egui::{self, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId, ViewportInfo};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

enum UserEvent { Repaint(Instant) }

struct Running {
    window: Rc<Window>,
    state: egui_winit::State,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    render: EguiSoftwareRender,
    app: LamhaApp,
    info: ViewportInfo,
    close_asked: bool,
}

struct Runner {
    vp: ViewportBuilder,
    shared: Arc<Shared>,
    hidden: bool,
    ctx: egui::Context,
    run: Option<Running>,
    error: Option<String>,
    repaint_at: Option<Instant>,
}

impl Runner {
    fn start(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let window = Rc::new(egui_winit::create_window(&self.ctx, el, &self.vp).map_err(|e| e.to_string())?);
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?;
        let state = egui_winit::State::new(self.ctx.clone(), ViewportId::ROOT, &*window, Some(window.scale_factor() as f32), None, None);
        let mut info = ViewportInfo::default();
        egui_winit::update_viewport_info(&mut info, &self.ctx, &window, true);
        crate::log("window made, drawing with the processor (no OpenGL)");
        use raw_window_handle::HasWindowHandle;
        let handle = window.window_handle().ok().map(|h| h.as_raw());
        let app = LamhaApp::create(&self.ctx, handle, self.shared.clone(), self.hidden);
        crate::log("editor ready");
        self.run = Some(Running { window, state, surface, render: EguiSoftwareRender::new(ColorFieldOrder::Bgra), app, info, close_asked: false });
        Ok(())
    }

    /// Returns true when the program should end
    fn paint(&mut self) -> Result<bool, String> {
        let Some(r) = self.run.as_mut() else { return Ok(false) };
        egui_winit::update_viewport_info(&mut r.info, &self.ctx, &r.window, false);
        let mut input = r.state.take_egui_input(&r.window);
        input.viewports.insert(ViewportId::ROOT, r.info.clone());
        r.info.events.clear();
        let app = &mut r.app;
        let out = self.ctx.run(input, |ctx| app.frame(ctx));
        r.state.handle_platform_output(&r.window, out.platform_output);

        let mut end = false;
        if let Some(vo) = out.viewport_output.get(&ViewportId::ROOT) {
            let cancel = vo.commands.iter().any(|c| matches!(c, ViewportCommand::CancelClose));
            if vo.commands.iter().any(|c| matches!(c, ViewportCommand::Close)) || (r.close_asked && !cancel) { end = true; }
            let mut actions = Vec::new();
            egui_winit::process_viewport_commands(&self.ctx, &mut r.info, vo.commands.iter().filter(|c| !matches!(c, ViewportCommand::Close | ViewportCommand::CancelClose)).cloned(), &r.window, &mut actions);
            self.repaint_at = if vo.repaint_delay.is_zero() { Some(Instant::now()) } else { Instant::now().checked_add(vo.repaint_delay) };
        }
        r.close_asked = false;
        if end { return Ok(true); }

        let size = r.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return Ok(false) };
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        r.surface.resize(w, h).map_err(|e| e.to_string())?;
        let mut buf = r.surface.buffer_mut().map_err(|e| e.to_string())?;
        buf.fill(0);
        {
            // softbuffer hands out 0RGB words; the renderer writes B, G, R, A bytes, which is the same layout
            let bytes: &mut [[u8; 4]] = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut [u8; 4], buf.len()) };
            let mut target = BufferMutRef::new(bytes, w.get() as usize, h.get() as usize);
            r.render.render(&mut target, &prims, &out.textures_delta, out.pixels_per_point);
        }
        buf.present().map_err(|e| e.to_string())?;
        Ok(false)
    }

    fn finish(&mut self, el: &ActiveEventLoop) {
        if let Some(r) = self.run.as_mut() { r.app.exit(); r.window.set_visible(false); }
        el.exit();
    }
}

impl ApplicationHandler<UserEvent> for Runner {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.run.is_none() && self.error.is_none() {
            if let Err(e) = self.start(el) { self.error = Some(e); el.exit(); }
        }
    }
    fn user_event(&mut self, el: &ActiveEventLoop, ev: UserEvent) {
        let UserEvent::Repaint(when) = ev;
        self.repaint_at = Some(self.repaint_at.map_or(when, |t| t.min(when)));
        self.about_to_wait(el);
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        match self.repaint_at {
            Some(t) if t <= Instant::now() => { self.repaint_at = None; if let Some(r) = &self.run { r.window.request_redraw(); } el.set_control_flow(ControlFlow::Wait); }
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if self.run.is_none() { return; }
        if let WindowEvent::RedrawRequested = event {
            match self.paint() {
                Ok(true) => self.finish(el),
                Ok(false) => {}
                Err(e) => { self.error = Some(e); self.finish(el); }
            }
            return;
        }
        let Some(r) = self.run.as_mut() else { return };
        match event {
            WindowEvent::RedrawRequested => {}
            WindowEvent::CloseRequested => {
                // let the editor decide: it may keep running next to the clock
                r.info.events.push(ViewportEvent::Close);
                r.close_asked = true;
                r.window.request_redraw();
            }
            other => {
                let resp = r.state.on_window_event(&r.window, &other);
                if resp.repaint || matches!(other, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) { r.window.request_redraw(); }
            }
        }
    }
}

pub fn run(vp: ViewportBuilder, shared: Arc<Shared>, hidden: bool) -> Result<(), String> {
    let el: EventLoop<UserEvent> = EventLoop::with_user_event().build().map_err(|e| e.to_string())?;
    let ctx = egui::Context::default();
    let proxy = el.create_proxy();
    ctx.set_request_repaint_callback(move |info| { let _ = proxy.send_event(UserEvent::Repaint(Instant::now() + info.delay)); });
    let mut runner = Runner { vp, shared, hidden, ctx, run: None, error: None, repaint_at: None };
    el.run_app(&mut runner).map_err(|e| e.to_string())?;
    match runner.error { Some(e) => Err(e), None => Ok(()) }
}
