use super::*;
use crate::{Screen, Tab};
use aura_client::{ChannelPostAuthor, ChannelSummary};

impl View {
    pub(super) fn phone(&mut self, app: &App, r: Rect, desktop: bool) {
        let channel = app.account.channels.iter().find(|c| c.id == app.channel);
        let title = channel.map_or("Coordinator", |c| c.title.as_str());
        let end = r.x + r.w;
        match app.screen {
            Screen::Channels | Screen::Chats => {
                let channels = app.screen == Screen::Channels;
                self.label(
                    if channels { "Channels" } else { "Chats" },
                    Rect::new(r.x + 20., 19., r.w - 145., 44.),
                    30.,
                    true,
                );
                if channels && desktop {
                    self.button(
                        Rect::new(end - 116., 14., 104., 44.),
                        "Desktop view",
                        Tap::Preview,
                    );
                }
                if !channels {
                    self.button(
                        Rect::new(end - 116., 14., 104., 44.),
                        "All channels",
                        Tap::Screen(Screen::Channels),
                    );
                }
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
                        name.to_lowercase().contains(&query)
                            || detail.to_lowercase().contains(&query)
                    });
                }
                let bottom = r.h - if app.notice.is_empty() { 68. } else { 108. };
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
            Screen::Chat => {
                self.button(
                    Rect::new(r.x + 12., 10., 48., 44.),
                    "☰",
                    Tap::Screen(Screen::Chats),
                );
                self.controls.last_mut().unwrap().label = "Chats".into();
                let member = app.account.agents.get(&app.agent);
                let name = if channel.is_some_and(|c| c.coordinator_id == app.agent) {
                    title
                } else {
                    member.map_or(title, |a| &a.name)
                };
                self.label(name, Rect::new(r.x + 72., 17., r.w - 178., 30.), 19., true);
                self.button(
                    Rect::new(end - 91., 10., 80., 44.),
                    "Settings",
                    Tap::Screen(Screen::Settings),
                );
                let bottom = r.h - if app.notice.is_empty() { 12. } else { 48. };
                let mut floor = bottom - 62.;
                if app.conflicts.contains(&app.agent) {
                    self.composer(app, r.x, r.w, bottom - 44., false);
                    floor = bottom - 114.;
                } else {
                    let count = app.files().len();
                    let tool = if count == 0 {
                        "+".into()
                    } else {
                        format!("+{count}")
                    };
                    self.button(
                        Rect::new(r.x + 10., bottom - 48., 48., 48.),
                        &tool,
                        Tap::Screen(Screen::Tools),
                    );
                    self.controls.last_mut().unwrap().label = "Message tools".into();
                    let busy = member.is_some_and(|a| a.busy);
                    let stop = if busy { 56. } else { 0. };
                    self.field(
                        app,
                        Field::Composer,
                        Rect::new(r.x + 64., bottom - 48., (r.w - 148. - stop).max(1.), 48.),
                        "Message",
                    );
                    if busy {
                        self.button(
                            Rect::new(end - 132., bottom - 48., 52., 48.),
                            "Stop",
                            Tap::Cancel,
                        );
                    }
                    self.button(
                        Rect::new(end - 76., bottom - 48., 66., 48.),
                        "Send",
                        Tap::Send,
                    );
                }
                if let Some(chat) = member {
                    if app.conflicts.contains(&app.agent) {
                        floor -= 44.;
                        self.label(
                            &format!("Shared draft: {}", chat.draft.text),
                            Rect::new(r.x + 12., floor, r.w - 24., 44.),
                            14.,
                            false,
                        );
                    }
                    floor = self.approval(chat, r.x, r.w, floor);
                    let draft = app.value(Field::Composer);
                    let last = draft.split_whitespace().last().unwrap_or("");
                    let suggestions: Vec<String> =
                        if draft.starts_with('/') && !draft.contains(char::is_whitespace) {
                            aura_client::composer::COMMANDS
                                .iter()
                                .filter(|s| s.starts_with(draft))
                                .map(|s| format!("{s} "))
                                .collect()
                        } else if !draft.ends_with(char::is_whitespace) && last.starts_with('@') {
                            let query = last[1..].to_lowercase();
                            channel
                                .into_iter()
                                .flat_map(|c| &c.members)
                                .filter_map(|m| {
                                    let code = m.code.as_deref().unwrap_or(&m.name);
                                    (code.to_lowercase().starts_with(&query)
                                        || m.name.to_lowercase().starts_with(&query))
                                    .then(|| {
                                        format!("{}@{} ", &draft[..draft.len() - last.len()], code)
                                    })
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                    for value in suggestions.into_iter().take(3).rev() {
                        if floor < 120. {
                            break;
                        }
                        floor -= 44.;
                        self.button(
                            Rect::new(r.x + 12., floor, r.w - 24., 42.),
                            value.trim_end().split_whitespace().last().unwrap_or(""),
                            Tap::Insert(value.clone()),
                        );
                    }
                    let url = app
                        .value(Field::Composer)
                        .split_whitespace()
                        .find_map(web_url);
                    if let Some(url) = url {
                        floor -= 58.;
                        self.link_card(r.x + 12., floor, r.w - 24., url);
                    }
                    self.transcript(
                        app,
                        Rect::new(r.x + 14., 65., r.w - 28., (floor - 65.).max(0.)),
                    );
                }
            }
            Screen::EditQueue => self.queue_editor(app, r),
            Screen::Tools => self.message_tools(app, r),
            Screen::Settings => self.channel_settings(app, r, channel),
        }
    }
    fn channel_settings(&mut self, app: &App, r: Rect, c: Option<&ChannelSummary>) {
        self.button(
            Rect::new(r.x + 12., 10., 66., 44.),
            "Back",
            Tap::Screen(Screen::Chat),
        );
        self.label(
            "Channel settings",
            Rect::new(r.x + 94., 17., r.w - 102., 33.),
            21.,
            true,
        );
        let rail = 100.;
        let body = r.w - rail - 40.;
        let tabs = [
            Tab::Members,
            Tab::Queue,
            Tab::Tasks,
            Tab::Info,
            Tab::History,
        ];
        for (i, t) in tabs.into_iter().enumerate() {
            let rect = Rect::new(r.x + r.w - rail - 8., 76. + i as f32 * 48., rail, 44.);
            if t == app.tab {
                self.block(rect, [74, 64, 104], 12);
            }
            let label = format!("{t:?}");
            self.label(
                &label,
                Rect::new(rect.x + 12., rect.y + 10., rail - 16., 24.),
                15.,
                t == app.tab,
            );
            self.controls.push(Control {
                rect,
                label,
                action: Tap::Tab(t),
            });
        }
        let mut rows = Vec::new();
        let coordinator = c.map_or(&app.account.coordinator, |c| &c.coordinator_id);
        match app.tab {
            Tab::Members => {
                if let Some(c) = c {
                    rows.extend(c.members.iter().map(|m| m.name.clone()));
                }
                if rows.is_empty() {
                    if let Some(chat) = app.account.agents.get(coordinator) {
                        rows.push(chat.name.clone());
                    }
                }
            }
            Tab::Queue => rows.extend(
                app.account
                    .queues
                    .get(&app.channel)
                    .into_iter()
                    .flatten()
                    .cloned(),
            ),
            Tab::Tasks => {
                if let Some(chat) = app.account.agents.get(coordinator) {
                    rows.extend(
                        chat.tasks
                            .iter()
                            .map(|t| format!("{:?} · {}", t.state, t.title)),
                    );
                }
            }
            Tab::Info => {
                if let Some(c) = c {
                    rows.extend([format!("#{}", c.slug), c.description.clone()]);
                    if let Some(p) = &c.project {
                        rows.push(p.name.clone());
                    }
                    if let Some(b) = &c.target_branch {
                        rows.push(b.clone());
                    }
                }
            }
            Tab::History => rows.extend(
                app.account
                    .posts
                    .get(&app.channel)
                    .into_iter()
                    .flatten()
                    .rev()
                    .map(|p| {
                        format!(
                            "{} · {}",
                            match &p.author {
                                ChannelPostAuthor::User => "You",
                                ChannelPostAuthor::Agent { name, .. } => name,
                            },
                            p.text
                        )
                    }),
            ),
        }
        self.label(
            &format!("{:?}", app.tab),
            Rect::new(r.x + 16., 80., body, 32.),
            21.,
            true,
        );
        if rows.is_empty() {
            rows.push(format!(
                "No {} yet",
                format!("{:?}", app.tab).to_lowercase()
            ));
        }
        let area = Rect::new(r.x + 16., 122., body, (r.h - 138.).max(0.));
        let mut y = area.y - app.scroll;
        let start = self.scene.quads.len();
        for row in rows {
            let h = self.layout(&row, body, 15., false).height / self.scale;
            if y + h >= area.y && y < area.y + area.h {
                self.label(&row, Rect::new(area.x, y, body, h), 15., false);
                self.reading.push(ReaderItem {
                    rect: Rect::new(area.x, y.max(area.y), body, h.min(area.h)),
                    text: row,
                });
            }
            y += h + 18.;
        }
        self.scroll_sign = -1.;
        self.scroll_limit = (y + app.scroll - area.y - area.h).max(0.);
        self.clip_rows(start, area);
    }
    pub(super) fn link_card(&mut self, x: f32, y: f32, w: f32, url: reqwest::Url) {
        self.button(
            Rect::new(x, y, w, 54.),
            url.host_str().unwrap_or("Link"),
            Tap::Link(url.to_string()),
        );
        self.label(
            url.path(),
            Rect::new(x + 10., y + 31., w - 20., 17.),
            12.,
            false,
        );
    }
}
pub(super) fn web_url(word: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(word.trim_matches(['(', ')', '<', '>', ','])).ok()?;
    (matches!(url.scheme(), "https" | "http") && url.host_str().is_some()).then_some(url)
}
