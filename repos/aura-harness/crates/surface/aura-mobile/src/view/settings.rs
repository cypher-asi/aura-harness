use super::*;
use crate::{Screen, Tab};
use aura_client::{ChannelPostAuthor, ChannelSummary};
impl View {
    pub(super) fn channel_settings(&mut self, app: &App, r: Rect, c: Option<&ChannelSummary>) {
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
        self.tab_rail(app, r, rail);
        let mut rows = settings_rows(app, c);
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
    fn tab_rail(&mut self, app: &App, r: Rect, rail: f32) {
        let tabs = [
            Tab::Members,
            Tab::Queue,
            Tab::Tasks,
            Tab::Info,
            Tab::Usage,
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
    }
}
#[allow(clippy::too_many_lines)] // Each channel tab projects one section of the account snapshot.
fn settings_rows(app: &App, c: Option<&ChannelSummary>) -> Vec<String> {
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
        Tab::Usage => {
            if let Some(chat) = app.account.agents.get(&app.agent) {
                let usage = &chat.totals;
                let context = &chat.context;
                if context.total_tokens > 0 {
                    rows.push(format!("Context · {} tokens", context.total_tokens));
                    if let Some(limit) = context.limit_tokens {
                        rows.push(format!("Context window · {limit} tokens"));
                    }
                }
                if !chat.selected_model.is_empty() {
                    rows.push(chat.selected_model.clone());
                }
                rows.extend([
                    format!("{} model calls", usage.calls),
                    format!("{} input tokens", usage.input_tokens),
                    format!(
                        "{} cache read · {} cache write",
                        usage.cache_read_tokens, usage.cache_write_tokens
                    ),
                    format!("{} output tokens", usage.output_tokens),
                ]);
                if let Some(cost) = usage.cost_usd {
                    rows.push(format!("Estimated cost · ${cost:.4}"));
                }
                if usage.unpriced_calls > 0 {
                    rows.push(format!("{} unpriced calls", usage.unpriced_calls));
                }
            }
        }
        Tab::Tasks => {
            if let Some(chat) = app.account.agents.get(&app.agent) {
                rows.extend(
                    chat.todos
                        .iter()
                        .map(|t| format!("{:?} · {}", t.state, t.content)),
                );
                rows.extend(
                    chat.tasks
                        .iter()
                        .map(|t| format!("{:?} · {}", t.state, t.title)),
                );
            }
        }
        Tab::Info => {
            if let Some(line) = &app.account.database_status {
                rows.push(line.clone());
            }
            rows.push(
                if app.account.agents.get(&app.agent).is_some_and(|c| c.busy) {
                    "Agent working".into()
                } else {
                    "Agent idle".into()
                },
            );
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
    rows
}
