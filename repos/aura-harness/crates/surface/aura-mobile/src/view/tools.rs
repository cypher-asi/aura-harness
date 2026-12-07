use super::*;
use crate::Screen;

impl View {
    pub(super) fn message_tools(&mut self, app: &App, r: Rect) {
        self.label(
            "Message tools",
            Rect::new(r.x + 16., 16., r.w - 105., 40.),
            24.,
            true,
        );
        self.button(
            Rect::new(r.x + r.w - 80., 10., 68., 44.),
            "Done",
            Tap::Screen(Screen::Chat),
        );
        let mut rows = vec![
            ("Add photo or file".to_owned(), Tap::Attach),
            ("Save draft".into(), Tap::Save),
        ];
        {
            let files = app.files();
            rows.extend(
                files
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (format!("Remove {}", f.name), Tap::RemoveUpload(i))),
            );
        }
        rows.extend(
            aura_client::composer::COMMANDS
                .iter()
                .map(|c| (c.to_string(), Tap::Insert(format!("{c} ")))),
        );
        if let Some(chat) = app.account.agents.get(&app.agent) {
            for (i, item) in chat.queue.iter().enumerate() {
                use aura_client::QueueChange;
                if item.editable {
                    rows.push((
                        format!("Edit · {}", item.text),
                        Tap::EditQueued(item.id, item.text.clone()),
                    ));
                }
                rows.push((
                    format!("Send now · {}", item.text),
                    Tap::Queue(item.id, QueueChange::Send),
                ));
                if i > 0 {
                    rows.push((
                        format!("Move up · {}", item.text),
                        Tap::Queue(item.id, QueueChange::Move { index: i - 1 }),
                    ));
                }
                rows.push((
                    format!("Remove from queue · {}", item.text),
                    Tap::Queue(item.id, QueueChange::Remove),
                ));
            }
            rows.extend(
                chat.messages
                    .iter()
                    .rev()
                    .filter(|m| m.author == "You")
                    .map(|m| (format!("Recall · {}", m.text), Tap::Insert(m.text.clone()))),
            );
        }
        let top = 74.;
        let bottom = r.h - if app.notice.is_empty() { 12. } else { 50. };
        self.scroll_sign = -1.;
        self.scroll_limit = (rows.len() as f32 * 50. - (bottom - top)).max(0.);
        for (i, (title, action)) in rows.into_iter().enumerate() {
            let y = top + i as f32 * 50. - app.scroll.min(self.scroll_limit);
            if y < top || y + 44. > bottom {
                continue;
            }
            self.button(Rect::new(r.x + 14., y, r.w - 28., 44.), &title, action);
        }
    }
}

impl View {
    pub(super) fn queue_editor(&mut self, app: &App, r: Rect) {
        self.label(
            "Edit queued message",
            Rect::new(r.x + 16., 14., r.w - 32., 42.),
            21.,
            true,
        );
        self.field(
            app,
            Field::QueueEdit,
            Rect::new(r.x + 16., 72., r.w - 32., (r.h - 170.).clamp(50., 200.)),
            "Queued message",
        );
        self.button(
            Rect::new(r.x + 16., r.h - 64., 80., 48.),
            "Back",
            Tap::Screen(Screen::Tools),
        );
        self.button(
            Rect::new(r.x + r.w - 132., r.h - 64., 116., 48.),
            "Save change",
            Tap::Queue(
                app.queue_edit.0,
                aura_client::QueueChange::Edit {
                    text: app.queue_edit.1.clone(),
                },
            ),
        );
    }
}
