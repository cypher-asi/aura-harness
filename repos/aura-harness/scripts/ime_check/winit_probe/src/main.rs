//! Logs a winit window's input method, key and focus events to stdout,
//! each with the wall-clock time in milliseconds, for
//! `scripts/ime_check/run.py --winit-probe`.

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

#[derive(Default)]
struct Probe {
    window: Option<Window>,
}

fn log(line: &str) {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{ms} {line}");
    let _ = out.flush();
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title("IME-PROBE")
            .with_inner_size(LogicalSize::new(1320.0, 860.0));
        match event_loop.create_window(attributes) {
            Ok(window) => {
                window.set_ime_allowed(true);
                // Where the app's caret sits in the same window.
                window
                    .set_ime_cursor_area(PhysicalPosition::new(369, 790), PhysicalSize::new(1, 18));
                self.window = Some(window);
            }
            Err(error) => {
                log(&format!("ERROR {error}"));
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::Ime(ime) => log(&format!("IME {ime:?}")),
            WindowEvent::KeyboardInput { event, .. } => log(&format!(
                "KEY {:?} {:?} text={:?}",
                event.state, event.logical_key, event.text
            )),
            WindowEvent::ModifiersChanged(modifiers) => {
                log(&format!("MODS {:?}", modifiers.state()));
            }
            WindowEvent::Focused(focused) => log(&format!("FOCUS {focused}")),
            WindowEvent::CloseRequested => event_loop.exit(),
            _ => {}
        }
    }
}

fn main() {
    match EventLoop::new() {
        Ok(event_loop) => {
            if let Err(error) = event_loop.run_app(&mut Probe::default()) {
                log(&format!("ERROR {error}"));
            }
        }
        Err(error) => log(&format!("ERROR {error}")),
    }
}
