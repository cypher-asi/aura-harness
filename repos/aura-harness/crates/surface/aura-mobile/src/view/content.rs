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
    fn clip_rows(&mut self, start: usize, area: Rect) {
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
    pub(super) fn transcript(&mut self, app: &App, area: Rect) {
        use aura_client::Message;
        let Some(chat) = app.account.agents.get(&app.agent) else {
            return;
        };
        let live = Message {
            author: "AURA".into(),
            text: chat.streaming.clone(),
        };
        let mut bottom = area.y + area.h + app.scroll;
        let mut height = 0.;
        for row in chat
            .messages
            .iter()
            .chain((!live.text.is_empty()).then_some(&live))
            .rev()
        {
            let body = self.layout(&row.text, area.w, 16., false);
            let h = body.height / self.scale + 38.;
            height += h;
            let top = bottom - h;
            if bottom > area.y && top < area.y + area.h {
                let start = self.scene.quads.len();
                self.label(&row.author, Rect::new(area.x, top, area.w, 20.), 13., true);
                self.text.write_rich(
                    &mut self.scene.quads,
                    &body,
                    Point::new(area.x * self.scale, (top + 21.) * self.scale),
                );
                self.clip_rows(start, area);
                self.reading.push(ReaderItem {
                    rect: Rect::new(
                        area.x,
                        top.max(area.y),
                        area.w,
                        (bottom.min(area.y + area.h) - top.max(area.y)).max(0.),
                    ),
                    text: format!("{}: {}", row.author, row.text),
                });
            }
            bottom = top;
        }
        self.scroll_limit = (height - area.h).max(0.);
        self.reading.reverse();
    }
}
