//! Desktop host and live compact preview. The same App and View survive resize.
mod touch;
use crate::{view::View, App, Field, Tap};
use aura_ui_wgpu::gpu::Gpu;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use touch::{Gesture, TouchInput};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

pub fn run(
    compact: bool,
    select_local: bool,
    demo: bool,
    dir: Option<std::path::PathBuf>,
) -> anyhow::Result<()> {
    let events = EventLoop::new()?;
    let dir = dir
        .or_else(|| std::env::var_os("AURA_DATA_DIR").map(Into::into))
        .unwrap_or_else(|| "aura_data".into());
    let key = std::fs::read_to_string(dir.join("native-local-control")).ok();
    let origin = if select_local {
        anyhow::ensure!(key.is_some(), "Start the account hub on this workstation with AURA_ACCOUNT_HOST=workstation and use its data directory to select local execution");
        std::env::var("AURA_ACCOUNT_URL")
            .or_else(|_| std::env::var("AURA_LOCAL_ACCOUNT_URL"))
            .unwrap_or_else(|_| "http://127.0.0.1:8787".into())
    } else {
        std::env::var("AURA_ACCOUNT_URL").unwrap_or_default()
    };
    let mut app = if demo {
        App::preview()
    } else {
        App::new(origin.clone(), compact)
    };
    if reqwest::Url::parse(&origin)
        .ok()
        .is_some_and(|u| matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))
    {
        app.local_key = key;
    }
    anyhow::ensure!(
        !select_local || app.local_key.is_some(),
        "Local execution requires the workstation's loopback account service"
    );
    app.request_local = select_local;
    let mut host = Host {
        app,
        view: View::default(),
        window: None,
        gpu: None,
        cursor: PhysicalPosition::default(),
        failure: None,
        ime: false,
        touch: TouchInput::default(),
    };
    events.run_app(&mut host)?;
    if let Some(error) = host.failure {
        return Err(error);
    }
    Ok(())
}

struct Host {
    app: App,
    view: View,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    cursor: PhysicalPosition<f64>,
    failure: Option<anyhow::Error>,
    ime: bool,
    touch: TouchInput,
}

impl Host {
    #[allow(clippy::cast_possible_truncation)] // winit uses f64 for logical pixels and wgpu uses f32.
    fn redraw(&mut self, el: &ActiveEventLoop, w: &Window) {
        let scale = w.scale_factor();
        let s = w.inner_size();
        if s.width == 0 || s.height == 0 {
            return;
        }
        if let Some(gpu) = &mut self.gpu {
            if let Err(e) = self
                .view
                .paint(&self.app, gpu, s.width, s.height, scale as f32, true)
            {
                self.failure = Some(e);
                el.exit();
            }
        }
    }
    fn click(&mut self, w: &Window) {
        let scale = w.scale_factor();
        let p = self.cursor.to_logical::<f32>(scale);
        if let Some(t) = self.view.hit(p.x, p.y) {
            if matches!(t, Tap::Preview)
                && self.app.compact
                && f64::from(w.inner_size().width) / scale < 670.
            {
                let _ = w.request_inner_size(LogicalSize::new(1060., 740.));
            }
            self.app.activate(t);
        }
    }

    fn touch_event(&mut self, w: &Window, contact: winit::event::Touch) {
        let scale = w.scale_factor();
        let p = contact.location.to_logical::<f32>(scale);
        match self.touch.handle(contact.id, p, contact.phase) {
            Some(Gesture::Tap) => {
                self.cursor = contact.location;
                self.click(w);
            }
            Some(Gesture::Scroll(dy)) => self.scroll(dy),
            None => {}
        }
    }

    fn scroll(&mut self, dy: f32) {
        self.app.scroll =
            (self.app.scroll + dy * self.view.scroll_sign).clamp(0., self.view.scroll_limit);
    }
    fn commit_text(&mut self, s: &str) {
        self.ime = false;
        if let Some(f) = self.app.field {
            let mut v = self.app.value(f).to_owned();
            v.push_str(s);
            self.app.edit(f, v);
        }
    }

    fn key(&mut self, key: &Key, text: Option<&str>) {
        if matches!(key, Key::Named(NamedKey::Tab)) {
            self.app.field = Some(match self.app.field {
                Some(Field::Email) => Field::Password,
                _ if self.app.signed_in => Field::Composer,
                _ if self.app.connected => Field::Email,
                _ => Field::Origin,
            });
            return;
        }
        let Some(f) = self.app.field else {
            return;
        };
        let mut value = self.app.value(f).to_owned();
        match key {
            Key::Named(NamedKey::Enter) => {
                self.app.activate(match f {
                    Field::Origin => Tap::Connect,
                    Field::Email => Tap::Field(Field::Password),
                    Field::Password => Tap::Login,
                    Field::Composer => Tap::Send,
                    Field::QueueEdit | Field::Search => return,
                });
                return;
            }
            Key::Named(NamedKey::Backspace) => {
                value.pop();
            }
            _ => {
                let Some(s) = text.filter(|s| !s.chars().any(char::is_control)) else {
                    return;
                };
                value.push_str(s);
            }
        }
        self.app.edit(f, value);
    }
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let dim = if self.app.compact {
            (393., 852.)
        } else {
            (1060., 740.)
        };
        let result = (|| -> anyhow::Result<_> {
            let w = Arc::new(
                el.create_window(
                    Window::default_attributes()
                        .with_title("AURA")
                        .with_inner_size(LogicalSize::new(dim.0, dim.1)),
                )?,
            );
            let s = w.inner_size();
            let gpu = Gpu::new(w.clone(), s.width, s.height)?;
            w.set_ime_allowed(true);
            w.request_redraw();
            Ok((w, gpu))
        })();
        match result {
            Ok((w, gpu)) => {
                self.window = Some(w);
                self.gpu = Some(gpu);
            }
            Err(e) => {
                self.failure = Some(e);
                el.exit();
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(w) = self.window.clone() else {
            return;
        };
        let scale = w.scale_factor();
        match event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {}
            WindowEvent::RedrawRequested => {
                self.redraw(el, &w);
                return;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                return;
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                if !self
                    .touch
                    .synthetic_mouse(self.cursor.to_logical::<f32>(scale))
                {
                    self.click(&w);
                }
            }
            WindowEvent::DroppedFile(path)
                if self.app.signed_in && self.app.screen == crate::Screen::Chat =>
            {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("File");
                let mime = match path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "png" => "image/png",
                    "jpeg" | "jpg" => "image/jpeg",
                    "gif" => "image/gif",
                    "webp" => "image/webp",
                    _ => "application/octet-stream",
                };
                match path.metadata() {
                    Ok(m) if m.len() <= 10 * 1024 * 1024 => match std::fs::read(&path) {
                        Ok(data) => self.app.attach(name, mime, &data),
                        Err(e) => self.app.notice = e.to_string(),
                    },
                    _ => self.app.notice = "Could not attach this file (10 MiB maximum).".into(),
                }
            }
            WindowEvent::Touch(contact) => {
                self.touch_event(&w, contact);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 34.,
                    MouseScrollDelta::PixelDelta(p) => p.to_logical::<f32>(scale).y,
                };
                self.scroll(dy);
            }
            WindowEvent::Ime(Ime::Preedit(s, _)) => self.ime = !s.is_empty(),
            WindowEvent::Ime(Ime::Commit(s)) => self.commit_text(&s),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !self.ime =>
            {
                self.key(&event.logical_key, event.text.as_deref());
            }
            _ => return,
        }
        w.request_redraw();
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.app.poll() {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(100),
        ));
    }
}
