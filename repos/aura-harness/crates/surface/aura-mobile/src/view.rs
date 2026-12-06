//! The same layout and hit targets in desktop, compact preview and UIKit.
//! Coordinates exposed to either host are logical points.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // Convert layout points to raster pixels.
use crate::{App, Field, Tap};
mod content;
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
        self.header(app, left, pane, preview_control);
        if app.work && app.signed_in {
            self.work(app, area);
        } else if !app.signed_in {
            self.login(app, area);
        } else {
            self.account(app, area);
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

    fn header(&mut self, app: &App, left: f32, pane: f32, preview_control: bool) {
        self.label("AURA", Rect::new(left + 16., 12., 100., 32.), 20., true);
        if preview_control && app.local_key.is_some() && app.signed_in {
            let (label, target) = if app.account.location == Some(aura_client::Location::Local) {
                ("Run in cloud", aura_client::Location::Cloud)
            } else {
                ("Run locally", aura_client::Location::Local)
            };
            self.button(
                Rect::new(left + pane - 227., 6., 108., 42.),
                label,
                Tap::Place(target),
            );
        }
        if preview_control {
            self.button(
                Rect::new(left + pane - 112., 6., 100., 42.),
                if app.compact {
                    "Desktop view"
                } else {
                    "Phone view"
                },
                Tap::Preview,
            );
        }
        if app.signed_in {
            self.button(
                Rect::new(left + 101., 6., 65., 42.),
                if app.work { "Chat" } else { "Work" },
                Tap::Work,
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

    fn account(&mut self, app: &App, area: Rect) {
        let compact = area.w < 670.;
        if !compact || app.list {
            let w = if compact { area.w } else { 220. };
            self.agent_list(app, Rect::new(area.x, 54., w, area.h - 54.));
            if compact {
                return;
            }
        }
        let x = area.x + if compact { 0. } else { 220. };
        let w = area.x + area.w - x;
        if compact {
            self.button(Rect::new(x + 8., 52., 100., 44.), "Agents", Tap::List);
        }
        self.chat_title(app, x, w, compact);
        let bottom = area.h - if app.notice.is_empty() { 12. } else { 48. };
        let Some(chat) = app.account.agents.get(&app.agent) else {
            return;
        };
        let controls_y = bottom - 44.;
        self.composer(app, x, w, controls_y, chat.busy);
        let mut floor = controls_y - 68.;
        if app.conflicts.contains(&app.agent) {
            floor -= 56.;
            let shared = format!("Shared draft: {}", chat.draft.text);
            let rect = Rect::new(x + 16., floor, w - 32., 54.);
            self.label(&shared, rect, 14., false);
            self.reading.push(ReaderItem { rect, text: shared });
        }
        floor = self.approval(chat, x, w, floor);
        self.transcript(
            app,
            Rect::new(x + 16., 106., w - 32., (floor - 106.).max(0.)),
        );
    }

    fn chat_title(&mut self, app: &App, x: f32, w: f32, compact: bool) {
        let title = app
            .account
            .agents
            .get(&app.agent)
            .map_or("Coordinator", |a| &a.name);
        let inset = if compact { 118. } else { 16. };
        self.label(
            title,
            Rect::new(x + inset, 54., w - inset - 12., 26.),
            18.,
            true,
        );

        if app.agent == app.account.coordinator && !app.agent.is_empty() {
            use aura_client::Location::{Cloud, Local};
            let place = match (app.account.location, app.account.requested_location) {
                (Some(Cloud), Cloud) => "Cloud",
                (Some(Local), Local) => "Workstation",
                (_, Cloud) => "Waiting for cloud",
                (_, Local) => "Waiting for workstation",
            };
            let rect = Rect::new(x + inset, 80., w - inset - 12., 22.);
            self.label(place, rect, 13., false);
            self.reading.push(ReaderItem {
                rect,
                text: place.to_owned(),
            });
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
        }
        floor
    }
    fn composer(&mut self, app: &App, x: f32, w: f32, controls_y: f32, busy: bool) {
        if app.conflicts.contains(&app.agent) {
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
        } else {
            self.button(Rect::new(x + 12., controls_y, 65., 44.), "Save", Tap::Save);
            if busy {
                self.button(
                    Rect::new(x + 84., controls_y, 64., 44.),
                    "Stop",
                    Tap::Cancel,
                );
            }
            self.button(
                Rect::new(x + w - 87., controls_y, 75., 44.),
                "Send",
                Tap::Send,
            );
        }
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
            if y + 50. > area.y + area.h - 56. {
                break;
            }
            self.button(
                Rect::new(area.x + 10., y, area.w - 20., 45.),
                &chat.name,
                Tap::Select(id.clone()),
            );
        }
        self.button(
            Rect::new(area.x + 10., area.y + area.h - 54., 96., 44.),
            "Sign out",
            Tap::Logout,
        );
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
        let layout = self.layout(text, r.w, size, bold);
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
        self.block(r, [45, 47, 51], 6);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_and_phone_use_identical_controls_and_hit_regions() {
        let mut app = App::preview();
        let mut view = View::default();
        view.arrange(&app, 393, 852, 1., false);
        let phone: Vec<_> = view
            .controls
            .iter()
            .map(|c| (c.label.clone(), c.rect))
            .collect();
        view.arrange(&app, 393, 852, 1., true);
        let desktop: Vec<_> = view
            .controls
            .iter()
            .filter(|c| c.label != "Desktop view")
            .map(|c| (c.label.clone(), c.rect))
            .collect();
        assert_eq!(phone, desktop);
        assert!(phone
            .iter()
            .all(|(_, r)| r.x >= 0. && r.y >= 0. && r.x + r.w <= 393. && r.y + r.h <= 852.));
        let (_, r) = phone.iter().find(|(label, _)| label == "Allow").unwrap();
        app.activate(view.hit(r.x + r.w / 2., r.y + r.h / 2.).unwrap());
        assert!(app.account.agents["coordinator"].approvals.is_empty());
    }

    /// Explicit GPU smoke test on a developer workstation or a graphics-enabled runner.
    #[test]
    #[ignore = "requires a graphics adapter"]
    fn render_phone_frame() {
        let app = App::preview();
        let mut view = View::default();
        view.arrange(&app, 393, 852, 1., false);
        let mut gpu = aura_ui_wgpu::gpu::Offscreen::new().unwrap();
        let pixels = gpu.read(&view.scene, view.text.atlas_mut());
        assert_eq!(pixels.len(), 393 * 852 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[0] > 170));
        if let Some(path) = std::env::var_os("AURA_PREVIEW_IMAGE") {
            image::save_buffer(path, &pixels, 393, 852, image::ColorType::Rgba8).unwrap();
        }
    }
}
