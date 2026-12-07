use super::*;
use crate::Screen;
use aura_client::ChannelSummary;
type Row<'a> = (&'a str, &'a str, Tap);
impl View {
    #[allow(clippy::too_many_lines)] // Header and footer controls share the picker viewport.
    pub(super) fn picker_screen(
        &mut self,
        app: &App,
        r: Rect,
        desktop: bool,
        channel: Option<&ChannelSummary>,
    ) {
        let end = r.x + r.w;
        let channels = app.screen == Screen::Channels;
        self.label(
            if channels { "Channels" } else { "Chats" },
            Rect::new(r.x + 20., 19., r.w - 145., 44.),
            30.,
            true,
        );
        if channels && desktop {
            self.button(
                Rect::new(end - 176., 14., 104., 44.),
                "Desktop view",
                Tap::Preview,
            );
        }
        if channels && !app.account.coordinator.is_empty() {
            self.button(
                Rect::new(end - 64., 14., 48., 44.),
                "+",
                Tap::Screen(Screen::NewChannel),
            );
            if let Some(add) = self.controls.last_mut() {
                add.label = "Create channel".into();
            }
        }
        if !channels {
            self.button(
                Rect::new(end - 116., 14., 104., 44.),
                "All channels",
                Tap::Screen(Screen::Channels),
            );
        }
        let rows = rows(app, channels, channel);
        let bottom = r.h - if app.notice.is_empty() { 68. } else { 108. };
        self.picker_rows(app, r, bottom, rows);
        if channels {
            self.field(
                app,
                Field::Search,
                Rect::new(r.x + 119., bottom + 4., r.w - 135., 44.),
                "Search channels",
            );
        }
        self.button(
            Rect::new(r.x + 16., bottom + 4., 96., 44.),
            if channels { "Sign out" } else { "Back" },
            if channels {
                Tap::Logout
            } else {
                Tap::Screen(Screen::Chat)
            },
        );
    }
    fn picker_rows(&mut self, app: &App, r: Rect, bottom: f32, rows: Vec<Row<'_>>) {
        if rows.is_empty() {
            self.label(
                if app.search.is_empty() {
                    "No channels yet"
                } else {
                    "No matching channels"
                },
                Rect::new(r.x + 20., 94., r.w - 40., 32.),
                17.,
                false,
            );
        }
        self.scroll_sign = -1.;
        self.scroll_limit = (82. * rows.len() as f32 - (bottom - 80.)).max(0.);
        for (i, (name, detail, action)) in rows.into_iter().enumerate() {
            let y = 80. + 82. * i as f32 - app.scroll.min(self.scroll_limit);
            if y + 82. <= 80. || y >= bottom {
                continue;
            }
            self.picker_row(r, y, bottom, (name, detail, action));
        }
    }
    fn picker_row(&mut self, r: Rect, y: f32, bottom: f32, (name, detail, action): Row<'_>) {
        let start = self.scene.quads.len();
        let palette = [[77, 65, 115], [42, 87, 85], [101, 67, 65], [59, 75, 109]];
        let color = palette[name.bytes().fold(0usize, |n, b| n + usize::from(b)) % 4];
        self.block(Rect::new(r.x + 18., y + 14., 48., 48.), color, 24);
        let initial = name
            .chars()
            .next()
            .unwrap_or('#')
            .to_uppercase()
            .to_string();
        self.label(&initial, Rect::new(r.x + 33., y + 23., 30., 30.), 20., true);
        self.label(
            name,
            Rect::new(r.x + 81., y + 13., r.w - 101., 25.),
            18.,
            true,
        );
        self.muted(
            detail.lines().next().unwrap_or(""),
            Rect::new(r.x + 81., y + 42., r.w - 101., 19.),
            14.,
            false,
        );
        self.block(
            Rect::new(r.x + 81., y + 79., r.w - 99., 1.),
            [44, 44, 48],
            0,
        );
        self.clip_rows(start, Rect::new(r.x, 80., r.w, bottom - 80.));
        self.controls.push(Control {
            rect: Rect::new(
                r.x,
                y.max(80.),
                r.w,
                ((y + 82.).min(bottom) - y.max(80.)).max(0.),
            ),
            label: name.into(),
            action,
        });
    }
}
fn rows<'a>(app: &'a App, channels: bool, channel: Option<&'a ChannelSummary>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    if channels {
        for c in &app.account.channels {
            let subtitle = app
                .account
                .posts
                .get(&c.id)
                .and_then(|p| p.last())
                .map(|p| p.text.as_str())
                .or_else(|| {
                    app.account
                        .agents
                        .get(&c.coordinator_id)?
                        .messages
                        .last()
                        .map(|m| m.text.as_str())
                })
                .unwrap_or(&c.description);
            rows.push((c.title.as_str(), subtitle, Tap::Channel(c.id.clone())));
        }
        if rows.is_empty() && !app.account.coordinator.is_empty() {
            rows.push((
                "Coordinator",
                "Main conversation",
                Tap::Select(app.account.coordinator.clone()),
            ));
        }
    } else if let Some(c) = channel {
        rows.push((
            c.title.as_str(),
            "Channel conversation",
            Tap::Channel(c.id.clone()),
        ));
        for m in &c.members {
            if m.id != c.coordinator_id {
                rows.push((&m.name, "Member conversation", Tap::Select(m.id.clone())));
            }
        }
    } else {
        for (id, a) in &app.account.agents {
            rows.push((&a.name, "Conversation", Tap::Select(id.clone())));
        }
    }
    if channels {
        let query = app.search.trim().to_lowercase();
        rows.retain(|(name, detail, _)| {
            name.to_lowercase().contains(&query) || detail.to_lowercase().contains(&query)
        });
    }
    rows
}

impl View {
    pub(super) fn new_channel(&mut self, app: &App, r: Rect) {
        self.label(
            "New channel",
            Rect::new(r.x + 16., 16., r.w - 108., 40.),
            24.,
            true,
        );
        self.button(
            Rect::new(r.x + r.w - 82., 10., 70., 44.),
            "Back",
            Tap::Screen(Screen::Channels),
        );
        self.field(
            app,
            Field::ChannelTitle,
            Rect::new(r.x + 16., 82., r.w - 32., 48.),
            "Channel title",
        );
        self.field(
            app,
            Field::ChannelSlug,
            Rect::new(r.x + 16., 146., r.w - 32., 48.),
            "Channel name (a-z, 0-9, -)",
        );
        self.button(
            Rect::new(r.x + 16., 210., 140., 48.),
            "Create channel",
            Tap::CreateChannel,
        );
    }
}
