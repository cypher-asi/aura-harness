use super::*;

impl View {
    pub(super) fn work(&mut self, app: &App, area: Rect) {
        let mut rows = vec![];
        rows.extend(
            app.account
                .projects
                .iter()
                .map(|p| format!("Project · {}", p.name)),
        );
        rows.extend(
            app.account
                .channels
                .iter()
                .map(|c| format!("Channel · {}", c.title)),
        );
        if let Some(chat) = app.account.agents.get(&app.agent) {
            rows.extend(chat.plans.iter().map(|p| format!("Plan · {}", p.name)));
            rows.extend(
                chat.tasks
                    .iter()
                    .map(|t| format!("{:?} · {}", t.state, t.title)),
            );
        }
        if rows.is_empty() {
            rows.push("No projects, channels, plans or tasks yet.".into());
        }
        let top = 60.;
        let bottom = area.h - 12.;
        self.scroll_limit = (rows.len() as f32 * 44. - (bottom - top)).max(0.);
        for (i, row) in rows.iter().enumerate() {
            let y = top + i as f32 * 44. - app.scroll.min(self.scroll_limit);
            if y >= top && y < bottom {
                let r = Rect::new(area.x + 16., y, area.w - 32., 40.);
                self.label(row, r, 16., false);
                self.reading.push(ReaderItem {
                    rect: r,
                    text: row.clone(),
                });
            }
        }
    }
    pub(super) fn clip_rows(&mut self, start: usize, area: Rect) {
        let clipped = self
            .scene
            .quads
            .drain(start..)
            .filter_map(|q| {
                q.clipped(
                    (area.y * self.scale) as i32,
                    ((area.y + area.h) * self.scale) as i32,
                )
            })
            .collect::<Vec<_>>();
        self.scene.quads.extend(clipped);
    }
    #[allow(clippy::too_many_lines)] // The bubble, hit targets and clipping share one measured rectangle.
    pub(super) fn transcript(&mut self, app: &App, area: Rect) {
        let mut bottom = area.y + area.h + app.scroll;
        let mut height = 0.;
        let rows = timeline(app);
        for (_, author, text, footer) in rows.into_iter().rev() {
            let w = (area.w * 0.87).max(1.);
            let x = if author == "You" {
                area.x + area.w - w
            } else {
                area.x
            };
            let plain = aura_client::composer::channel_mention::plain(text);
            let body = self.layout(&plain, (w - 24.).max(1.), 16., false);
            let url = text.split_whitespace().find_map(super::phone::web_url);
            let channels: Vec<_> = aura_client::composer::channel_mention::links(text)
                .filter(|(_, id)| app.account.channels.iter().any(|c| c.id == *id))
                .collect();
            let extra = (if url.is_some() { 60. } else { 0. }) + channels.len() as f32 * 48.;
            let footer_height = if footer.is_some() { 24. } else { 0. };
            let h = body.height / self.scale + 50. + extra + footer_height;
            height += h;
            let top = bottom - h;
            if bottom > area.y && top < area.y + area.h {
                let start = self.scene.quads.len();
                self.block(
                    Rect::new(x, top + 3., w, h - 10.),
                    if author == "You" {
                        [56, 51, 71]
                    } else {
                        [35, 36, 40]
                    },
                    14,
                );
                self.label(
                    author,
                    Rect::new(x + 12., top + 9., w - 24., 20.),
                    13.,
                    true,
                );
                self.text.write_rich(
                    &mut self.scene.quads,
                    &body,
                    Point::new((x + 12.) * self.scale, (top + 30.) * self.scale),
                );
                if let Some(footer) = &footer {
                    self.label(
                        footer,
                        Rect::new(x + 12., top + 32. + body.height / self.scale, w - 24., 21.),
                        12.,
                        false,
                    );
                }
                let mut y = bottom - extra - 8.;
                for (label, id) in channels {
                    if y >= area.y && y + 44. <= area.y + area.h {
                        self.button(
                            Rect::new(x + 10., y, w - 20., 44.),
                            label,
                            Tap::Channel(id.to_owned()),
                        );
                    }
                    y += 48.;
                }
                if let Some(url) = url {
                    let y = bottom - 68.;
                    if y >= area.y && y + 54. <= area.y + area.h {
                        self.link_card(x + 10., y, w - 20., &url);
                    }
                }
                self.reply_button(app, area, Rect::new(x, top, w, h), author, text);
                self.clip_rows(start, area);
                self.reading.push(ReaderItem {
                    rect: Rect::new(
                        area.x,
                        top.max(area.y),
                        area.w,
                        (bottom.min(area.y + area.h) - top.max(area.y)).max(0.),
                    ),
                    text: format!("{author}: {plain}"),
                });
            }
            bottom = top;
        }
        self.scroll_limit = (height - area.h).max(0.);
        self.reading.reverse();
    }
    fn reply_button(&mut self, app: &App, area: Rect, bubble: Rect, author: &str, text: &str) {
        let (x, top, w) = (bubble.x, bubble.y, bubble.w);
        if top + 8. >= area.y && top + 44. <= area.y + area.h {
            let rect = Rect::new(x + w - 62., top + 4., 60., 40.);
            self.label(
                "Reply",
                Rect::new(rect.x + 6., rect.y + 6., 52., 24.),
                12.,
                false,
            );
            let reply = aura_client::composer::ReplyTo::new(author, None, text);
            self.controls.push(Control {
                rect,
                label: format!("Reply to {author}"),
                action: Tap::Insert(reply.wrap(app.value(Field::Composer))),
            });
        }
    }
}
fn timeline(app: &App) -> Vec<(u64, &str, &str, Option<String>)> {
    let Some(chat) = app.account.agents.get(&app.agent) else {
        return vec![];
    };
    let channel = app
        .account
        .channels
        .iter()
        .find(|c| c.id == app.channel && c.coordinator_id == app.agent);
    let mut rows: Vec<_> = chat
        .messages
        .iter()
        .map(|m| {
            (
                m.at_ms.unwrap_or(u64::MAX),
                m.author.as_str(),
                m.text.as_str(),
                m.detail.as_ref().and_then(|detail| {
                    detail.model.as_ref().map(|model| match detail.usage {
                        Some(usage) => format!("{model} · {} tokens", usage.tokens),
                        None => model.clone(),
                    })
                }),
            )
        })
        .collect();
    if let Some(posts) = channel.and_then(|c| app.account.posts.get(&c.id)) {
        rows.extend(posts.iter().filter(|p| p.planner.is_none()).map(|p| {
            (
                p.at_ms,
                match &p.author {
                    aura_client::ChannelPostAuthor::User => "You",
                    aura_client::ChannelPostAuthor::Agent { name, .. } => name.as_str(),
                },
                p.text.as_str(),
                None,
            )
        }));
        rows.sort_by_key(|r| r.0);
    }
    if !chat.thinking.is_empty() {
        rows.push((u64::MAX, "Thinking", &chat.thinking, None));
    }
    if !chat.streaming.is_empty() {
        rows.push((u64::MAX, "AURA", &chat.streaming, None));
    }
    rows
}
