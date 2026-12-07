//! The same layout and hit targets in desktop, compact preview and UIKit.
//! Coordinates exposed to either host are logical points.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // Convert layout points to raster pixels.
use crate::{App, Field, Tap};
mod channel_picker;
mod content;
mod conversation;
mod phone;
mod settings;
mod tools;
use aura_ui_wgpu::{
    geom::{Color, Point},
    gpu::Gpu,
    scene::{fill_round, Scene},
    text::{Face, Family, Measurer, RichMetrics, RichSpan, TextSystem},
};
use zui::Rect;

pub struct Control {
    pub rect: Rect,
    pub label: String,
    pub action: Tap,
}
pub struct ReaderItem {
    pub rect: Rect,
    pub text: String,
}
pub struct View {
    text: TextSystem,
    measure: Measurer,
    scene: Scene,
    atlas_size: Option<(u32, u32)>,
    scale: f32,
    pub controls: Vec<Control>,
    pub reading: Vec<ReaderItem>,
    pub scroll_limit: f32,
    pub scroll_sign: f32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            text: TextSystem::new(),
            measure: Measurer::new(),
            scene: Scene::default(),
            scale: 1.,
            atlas_size: None,
            controls: vec![],
            reading: vec![],
            scroll_limit: 0.,
            scroll_sign: 1.,
        }
    }
}

impl View {
    pub fn reset_surface(&mut self) {
        self.atlas_size = None;
    }
    pub fn paint(
        &mut self,
        app: &App,
        gpu: &mut Gpu,
        w: u32,
        h: u32,
        scale: f32,
        preview_control: bool,
    ) -> anyhow::Result<()> {
        self.text.atlas_mut().set_limit(gpu.atlas_limit());
        self.arrange(app, w, h, scale, preview_control);
        let rows = self.text.atlas_mut().take_rows(self.atlas_size);
        self.atlas_size = Some(self.text.atlas().size());
        gpu.render(&self.scene, &rows, || {})?;
        Ok(())
    }

    fn arrange(&mut self, app: &App, w: u32, h: u32, scale: f32, preview_control: bool) {
        self.scale = scale.max(0.5);
        self.scene.begin(w, h, [17, 18, 20, 255]);
        self.controls.clear();
        self.reading.clear();
        let (width, height) = (w as f32 / self.scale, h as f32 / self.scale);
        let pane = if app.compact { width.min(393.) } else { width };
        let left = (width - pane) / 2.;
        let area = Rect::new(left, 0., pane, height);
        self.block(area, [19, 20, 22], 0);
        self.scroll_limit = 0.;
        self.scroll_sign = 1.;
        if !app.signed_in {
            self.label("AURA", Rect::new(left + 16., 12., 100., 32.), 20., true);
            self.login(app, area);
        } else if app.compact || !preview_control || width < 670. {
            self.phone(app, area, preview_control);
        } else {
            self.desktop_account(app, area);
        }
        if !app.notice.is_empty() {
            self.label(
                &app.notice,
                Rect::new(left + 16., height - 45., pane - 32., 42.),
                13.,
                false,
            );
        }
    }

    fn login(&mut self, app: &App, area: Rect) {
        let w = (area.w - 32.).min(400.);
        let x = area.x + (area.w - w) / 2.;
        let y = (area.h * 0.18).clamp(58., 160.);
        self.label("Connect to AURA", Rect::new(x, y, w, 40.), 26., true);
        if app.connected {
            self.field(
                app,
                Field::Email,
                Rect::new(x, y + 60., w, 50.),
                "ZOS email",
            );
            self.field(
                app,
                Field::Password,
                Rect::new(x, y + 120., w, 50.),
                "ZOS password",
            );
            self.button(
                Rect::new(x, y + 188., w, 48.),
                "Sign in with ZOS",
                Tap::Login,
            );
            self.button(
                Rect::new(x, y + 249., w, 44.),
                "Change account service",
                Tap::ChangeService,
            );
            self.label(&app.origin, Rect::new(x, y + 302., w, 32.), 13., false);
        } else {
            self.field(
                app,
                Field::Origin,
                Rect::new(x, y + 60., w, 50.),
                "Account service URL",
            );
            self.button(Rect::new(x, y + 125., w, 48.), "Connect", Tap::Connect);
        }
    }

    fn desktop_account(&mut self, app: &App, area: Rect) {
        let rail = 220.;
        let x = area.x + 10.;
        self.block(Rect::new(area.x, 0., rail, area.h), [25, 26, 29], 0);
        self.label("AURA", Rect::new(x + 6., 16., rail - 32., 30.), 20., true);
        self.button(
            Rect::new(x, 62., rail - 20., 44.),
            "All channels",
            Tap::Screen(crate::Screen::Channels),
        );
        self.button(
            Rect::new(x, 112., rail - 20., 44.),
            if app.work { "Chat" } else { "Work" },
            Tap::Work,
        );
        let mut bottom = area.h - 62.;
        self.button(
            Rect::new(x, bottom, rail - 20., 44.),
            "Phone view",
            Tap::Preview,
        );
        if app.local_key.is_some() {
            bottom -= 50.;
            let (label, target) = if app.account.location == Some(aura_client::Location::Local) {
                ("Run in cloud", aura_client::Location::Cloud)
            } else {
                ("Run locally", aura_client::Location::Local)
            };
            self.button(
                Rect::new(x, bottom, rail - 20., 44.),
                label,
                Tap::Place(target),
            );
        }
        self.muted(
            coordinator_location(app),
            Rect::new(x + 6., bottom - 32., rail - 32., 24.),
            13.,
            false,
        );
        self.agent_list(app, Rect::new(area.x, 166., rail, (bottom - 204.).max(0.)));
        let content = Rect::new(area.x + rail, 0., area.w - rail, area.h);
        if app.work {
            self.work(app, content);
        } else {
            self.phone(app, content, false);
        }
    }

    fn approval(
        &mut self,
        chat: &aura_client::Conversation,
        x: f32,
        w: f32,
        mut floor: f32,
    ) -> f32 {
        if let Some((id, approval)) = chat.approvals.first_key_value() {
            floor -= 102.;
            self.label(
                &format!("{} · {}", approval.tool, approval.description),
                Rect::new(x + 16., floor, w - 32., 46.),
                15.,
                true,
            );
            self.button(
                Rect::new(x + 12., floor + 48., 80., 44.),
                "Allow",
                Tap::Respond(id.clone(), true),
            );
            self.button(
                Rect::new(x + 100., floor + 48., 80., 44.),
                "Deny",
                Tap::Respond(id.clone(), false),
            );
            if !approval.always.is_empty() {
                self.button(
                    Rect::new(x + 188., floor + 48., (w - 201.).min(118.), 44.),
                    "Always allow",
                    Tap::AllowAlways(id.clone()),
                );
            }
        }
        floor
    }
    fn draft_conflict(&mut self, app: &App, x: f32, w: f32, controls_y: f32) {
        self.button(
            Rect::new(x + 12., controls_y, 130., 44.),
            "Use shared",
            Tap::UseShared,
        );
        self.button(
            Rect::new(x + 150., controls_y, 130., 44.),
            "Keep mine",
            Tap::KeepEdit,
        );
        self.field(
            app,
            Field::Composer,
            Rect::new(x + 12., controls_y - 58., w - 24., 50.),
            "Message",
        );
    }

    fn agent_list(&mut self, app: &App, area: Rect) {
        self.label(
            "Agents",
            Rect::new(area.x + 16., area.y + 8., area.w - 32., 28.),
            17.,
            true,
        );
        for (i, (id, chat)) in app.account.agents.iter().enumerate() {
            let y = area.y + 48. + i as f32 * 50.;
            if y + 50. > area.y + area.h {
                break;
            }
            self.button(
                Rect::new(area.x + 10., y, area.w - 20., 45.),
                &chat.name,
                Tap::Select(id.clone()),
            );
        }
    }

    fn layout(
        &mut self,
        text: &str,
        w: f32,
        size: f32,
        bold: bool,
    ) -> aura_ui_wgpu::text::RichLayout {
        self.measure.rich(
            &[RichSpan {
                text,
                face: Face {
                    family: Family::Sans,
                    bold,
                    italic: false,
                },
                color: [233, 234, 237, 255],
                link: None,
                boxed: false,
            }],
            RichMetrics {
                size: size * self.scale,
                line_height: size * 1.35 * self.scale,
                width: (w * self.scale).max(1.),
            },
        )
    }
    fn label(&mut self, text: &str, r: Rect, size: f32, bold: bool) {
        self.paint_label(text, r, size, bold, false);
    }
    fn muted(&mut self, text: &str, r: Rect, size: f32, bold: bool) {
        self.paint_label(text, r, size, bold, true);
    }
    fn paint_label(&mut self, text: &str, r: Rect, size: f32, bold: bool, muted: bool) {
        let mut layout = self.layout(text, r.w, size, bold);
        if muted {
            for span in &mut layout.spans {
                span.color = [166, 167, 176, 255];
            }
        }
        let start = self.scene.quads.len();
        self.text.write_rich(
            &mut self.scene.quads,
            &layout,
            Point::new(r.x * self.scale, r.y * self.scale),
        );
        let bottom = ((r.y + r.h) * self.scale) as i32;
        let clipped: Vec<_> = self
            .scene
            .quads
            .drain(start..)
            .filter_map(|q| q.clipped((r.y * self.scale) as i32, bottom))
            .collect();
        self.scene.quads.extend(clipped);
    }
    fn block(&mut self, r: Rect, c: [u8; 3], radius: u8) {
        fill_round(
            &mut self.scene.quads,
            r.x * self.scale,
            r.y * self.scale,
            r.w * self.scale,
            r.h * self.scale,
            Color::from_rgb8(c[0], c[1], c[2]),
            radius,
        );
    }
    fn button(&mut self, r: Rect, title: &str, action: Tap) {
        self.block(r, [45, 47, 51], 18);
        self.label(
            title,
            Rect::new(r.x + 10., r.y + 11., r.w - 16., r.h - 13.),
            14.,
            true,
        );
        self.controls.push(Control {
            rect: r,
            label: title.into(),
            action,
        });
    }
    fn field(&mut self, app: &App, field: Field, r: Rect, hint: &str) {
        self.block(
            r,
            if app.field == Some(field) {
                [51, 53, 59]
            } else {
                [35, 37, 41]
            },
            5,
        );
        let masked;
        let value = app.value(field);
        let text = if value.is_empty() {
            hint
        } else if field == Field::Password {
            masked = "•".repeat(value.chars().count());
            &masked
        } else {
            value
        };
        self.label(
            text,
            Rect::new(r.x + 10., r.y + 11., r.w - 20., r.h - 12.),
            16.,
            false,
        );
        self.controls.push(Control {
            rect: r,
            label: hint.into(),
            action: Tap::Field(field),
        });
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<Tap> {
        self.controls
            .iter()
            .rev()
            .find(|c| c.rect.contains(zui::Point::new(x, y)))
            .map(|c| c.action.clone())
    }
}

fn coordinator_location(app: &App) -> &'static str {
    use aura_client::Location::{Cloud, Local};
    match (app.account.location, app.account.requested_location) {
        (Some(Cloud), Cloud) => "Cloud",
        (Some(Local), Local) => "Workstation",
        (_, Cloud) => "Waiting for cloud",
        (_, Local) => "Waiting for workstation",
    }
}

#[cfg(test)]
mod tests;
