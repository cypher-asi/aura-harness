//! [`Host`]: the phone app as its iPhone host drives it, in safe Rust:
//! the app, the fonts, the display it draws into once there is one, and
//! when a frame is due. The C ABI (`lib.rs`) only turns pointers into
//! calls of this.

use aura_mobile::{
    App, Control, ControlKind, Field, Options, SessionStore, DEFAULT_API, ZAUTH_URL,
};
use aura_ui_wgpu::{Display, Fonts};
use serde_json::{json, Value};
use zui::{Edges, Point, Size};

/// Where the app goes: aura-api's origin and zauth's, each empty for the
/// production one.
#[derive(Debug, Clone, Copy, Default)]
pub struct Origins<'a> {
    pub api: &'a str,
    pub zauth: &'a str,
}

/// The phone app and what it is drawn into.
pub struct Host {
    app: App,
    fonts: Fonts,
    display: Option<Display>,
    /// A frame is due whatever the app says: input came, or the size did
    dirty: bool,
    /// The last frame's size in points, scale and insets
    shape: (Size, f32, Edges),
}

impl Host {
    /// The app against `origins`, signed in with ZID, or the demo,
    /// keeping its sign-in in `store`.
    #[must_use]
    pub fn new(origins: &Origins<'_>, demo: bool, store: Box<dyn SessionStore>) -> Self {
        Self {
            app: App::new(&options(origins, demo), store),
            fonts: Fonts::new(),
            display: None,
            dirty: true,
            shape: (Size::default(), 0.0, Edges::default()),
        }
    }

    /// Draw into `display` from now on.
    pub fn attach(&mut self, display: Display) {
        self.display = Some(display);
        self.dirty = true;
    }

    /// A frame of `size` points at `scale`, clear of `insets`, when one
    /// is due; whether one was laid out (so the controls may have moved).
    pub fn frame(&mut self, size: Size, scale: f32, insets: Edges) -> bool {
        let changed = self.app.poll();
        let shape = (size, scale, insets);
        if !(changed || self.dirty || shape != self.shape) || size.w <= 0.0 || size.h <= 0.0 {
            return false;
        }
        self.dirty = false;
        self.shape = shape;
        let background = self.app.background();
        let frame = self.app.render(size, insets, &self.fonts);
        if let Some(display) = &mut self.display {
            display.resize(pixels(size, scale));
            if !matches!(
                display.draw(&self.fonts, &frame.list, scale, background),
                Ok(true)
            ) {
                // The surface gave no frame; try again on the next tick.
                self.dirty = true;
            }
        }
        true
    }

    /// The controls of the last frame, as JSON for the host's widgets:
    /// `[{key, label, x, y, w, h, kind: "button"|"field", field, secure}]`.
    #[must_use]
    pub fn controls(&self) -> String {
        let controls: Vec<Value> = self.app.controls().iter().map(control).collect();
        Value::Array(controls).to_string()
    }

    pub fn tap(&mut self, at: Point) {
        self.app.tap(at);
        self.dirty = true;
    }

    pub fn activate(&mut self, key: &str) -> bool {
        self.dirty = true;
        self.app.activate(key)
    }

    pub fn set_field(&mut self, field: Field, text: &str) {
        self.app.set_field(field, text);
        self.dirty = true;
    }

    pub fn focus(&mut self, field: Option<Field>) {
        self.app.focus_on(field);
        self.dirty = true;
    }

    pub fn scroll(&mut self, dy: f32) {
        self.app.scroll(dy);
        self.dirty = true;
    }

    pub fn set_foreground(&mut self, foreground: bool) {
        self.app.set_foreground(foreground);
        self.dirty = true;
    }
}

/// A field by the number the host knows it by.
#[must_use]
pub const fn field(number: i32) -> Option<Field> {
    match number {
        0 => Some(Field::Email),
        1 => Some(Field::Password),
        2 => Some(Field::Composer),
        _ => None,
    }
}

const fn field_number(field: Field) -> i32 {
    match field {
        Field::Email => 0,
        Field::Password => 1,
        Field::Composer => 2,
    }
}

fn control(control: &Control) -> Value {
    let r = control.rect;
    let (kind, field, secure) = match control.kind {
        ControlKind::Button => ("button", -1, false),
        ControlKind::Field { field, secure } => ("field", field_number(field), secure),
    };
    json!({
        "key": control.key,
        "label": control.label,
        "x": r.x, "y": r.y, "w": r.w, "h": r.h,
        "kind": kind,
        "field": field,
        "secure": secure,
    })
}

/// `size` points at `scale` in whole pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pixels(size: Size, scale: f32) -> (u32, u32) {
    (
        (size.w * scale).round().max(1.0) as u32,
        (size.h * scale).round().max(1.0) as u32,
    )
}

/// How the iPhone starts the app: against `origins`, each else its
/// production one.
fn options(origins: &Origins<'_>, demo: bool) -> Options {
    let or = |origin: &str, production: &str| match origin.trim() {
        "" => production.to_string(),
        origin => origin.to_string(),
    };
    Options {
        api: or(origins.api, DEFAULT_API),
        zauth: or(origins.zauth, ZAUTH_URL),
        demo,
        native_fields: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_mobile::MemoryStore;

    fn demo() -> Host {
        Host::new(&Origins::default(), true, Box::new(MemoryStore::default()))
    }

    #[test]
    fn a_frame_is_laid_out_only_when_due() {
        let mut host = demo();
        let size = Size::new(393.0, 852.0);
        assert!(host.frame(size, 3.0, Edges::default()));
        assert!(!host.frame(size, 3.0, Edges::default()), "nothing changed");
        host.scroll(10.0);
        assert!(
            host.frame(size, 3.0, Edges::default()),
            "input makes one due"
        );
        assert!(
            host.frame(Size::new(852.0, 393.0), 3.0, Edges::default()),
            "rotated"
        );
    }

    #[test]
    fn controls_are_json_the_host_reads() {
        let mut host = demo();
        host.frame(Size::new(393.0, 852.0), 3.0, Edges::default());
        let controls: Value = serde_json::from_str(&host.controls()).unwrap();
        let labels: Vec<&str> = controls
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["label"].as_str())
            .collect();
        assert_eq!(labels, vec!["Back", "Engineering", "Design"]);
        assert!(host.activate("channel:engineering"));
        host.frame(Size::new(393.0, 852.0), 3.0, Edges::default());
        let controls: Value = serde_json::from_str(&host.controls()).unwrap();
        let composer = controls
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["label"] == "Message")
            .unwrap();
        assert_eq!(
            (composer["kind"].as_str(), composer["field"].as_i64()),
            (Some("field"), Some(2))
        );
    }

    #[test]
    fn the_iphone_signs_in_with_zid_against_the_named_or_production_origins() {
        let api_only = Origins {
            api: " https://api.example ",
            zauth: "",
        };
        let named = options(&api_only, false);
        assert_eq!(named.api, "https://api.example");
        assert_eq!(named.zauth, "https://zauth.zero.tech");
        assert!(named.native_fields);
        let production = options(&Origins::default(), false);
        assert_eq!(
            (production.api.as_str(), production.zauth.as_str()),
            ("https://api.aura.ai", "https://zauth.zero.tech")
        );
        let stubs = Origins {
            api: "http://127.0.0.1:1",
            zauth: "http://127.0.0.1:2",
        };
        assert_eq!(options(&stubs, false).zauth, "http://127.0.0.1:2");
    }

    #[test]
    fn fields_by_number() {
        assert_eq!(field(0), Some(Field::Email));
        assert_eq!(field(2), Some(Field::Composer));
        assert_eq!(field(-1), None);
        assert_eq!(pixels(Size::new(393.0, 852.0), 3.0), (1179, 2556));
    }
}
