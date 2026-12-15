//! The preview window: winit's, drawn with `aura-ui-wgpu`, a phone's
//! size; the mouse taps and scrolls, the keyboard types.

use aura_mobile::{App, MemoryStore, Options};
use aura_ui_wgpu::{Display, Fonts};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};
use zui::event::KeyCode;
use zui::{Edges, Point, Size};

/// How often the app's network updates are looked for while idle.
const POLL: Duration = Duration::from_millis(100);

/// Points a wheel line scrolls.
const LINE: f32 = 40.0;

/// Open the window and run until it closes.
pub(crate) fn run(options: &Options) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut preview = Preview {
        app: App::new(options, Box::new(MemoryStore::default())),
        fonts: Fonts::new(),
        window: None,
        cursor: Point::default(),
        failed: None,
    };
    event_loop
        .run_app(&mut preview)
        .map_err(|e| e.to_string())?;
    preview.failed.map_or(Ok(()), Err)
}

/// The window and what it shows.
struct Preview {
    app: App,
    fonts: Fonts,
    window: Option<(Arc<Window>, Display)>,
    /// Where the mouse is, in points
    cursor: Point,
    failed: Option<String>,
}

impl Preview {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attributes = Window::default_attributes()
            .with_title("AURA phone preview")
            .with_inner_size(LogicalSize::new(393.0, 852.0));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| e.to_string())?,
        );
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::from_env_or_default());
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let display = Display::new(&instance, surface, (size.width, size.height))
            .map_err(|e| e.to_string())?;
        self.window = Some((window, display));
        Ok(())
    }

    fn redraw(&mut self) {
        let Some((window, display)) = &mut self.window else {
            return;
        };
        let scale = window.scale_factor();
        let size = window.inner_size().to_logical::<f32>(scale);
        let background = self.app.background();
        let frame = self.app.render(
            Size::new(size.width, size.height),
            Edges::default(),
            &self.fonts,
        );
        #[allow(clippy::cast_possible_truncation)]
        let scale = scale as f32;
        if let Err(error) = display.draw(&self.fonts, &frame.list, scale, background) {
            self.failed = Some(error.to_string());
        }
    }

    fn key(&mut self, event: &KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        let code = match &event.logical_key {
            Key::Named(NamedKey::Enter) => Some(KeyCode::Enter),
            Key::Named(NamedKey::Backspace) => Some(KeyCode::Backspace),
            Key::Named(NamedKey::Delete) => Some(KeyCode::Delete),
            Key::Named(NamedKey::Escape) => Some(KeyCode::Escape),
            Key::Named(NamedKey::ArrowLeft) => Some(KeyCode::Left),
            Key::Named(NamedKey::ArrowRight) => Some(KeyCode::Right),
            Key::Named(NamedKey::Home) => Some(KeyCode::Home),
            Key::Named(NamedKey::End) => Some(KeyCode::End),
            _ => None,
        };
        match (code, &event.text) {
            (Some(code), _) => self.app.press(code),
            (None, Some(text)) if !text.chars().any(char::is_control) => {
                self.app.type_text(text);
            }
            _ => {}
        }
    }

    fn scale(&self) -> f64 {
        self.window.as_ref().map_or(1.0, |(w, _)| w.scale_factor())
    }

    fn request_redraw(&self) {
        if let Some((window, _)) = &self.window {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for Preview {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            if let Err(error) = self.open(event_loop) {
                self.failed = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some((_, display)) = &mut self.window {
                    display.resize((size.width, size.height));
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::CursorMoved { position, .. } => {
                let at: PhysicalPosition<f64> = position;
                let at = at.to_logical::<f32>(self.scale());
                self.cursor = Point::new(at.x, at.y);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.app.tap(self.cursor),
            WindowEvent::MouseWheel { delta, .. } => self.app.scroll(match delta {
                MouseScrollDelta::LineDelta(_, y) => y * LINE,
                #[allow(clippy::cast_possible_truncation)]
                MouseScrollDelta::PixelDelta(p) => p.y as f32,
            }),
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            _ => return,
        }
        self.request_redraw();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.poll() {
            self.request_redraw();
        }
        if self.failed.is_some() {
            event_loop.exit();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + POLL));
    }
}
