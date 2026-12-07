use super::*;
use crate::Screen;
use aura_client::ChannelSummary;
impl View {
    #[allow(clippy::too_many_lines)] // Controls reserve height in the order they appear above the transcript.
    pub(super) fn conversation_screen(
        &mut self,
        app: &App,
        r: Rect,
        channel: Option<&ChannelSummary>,
    ) {
        let title = channel.map_or("Coordinator", |c| c.title.as_str());
        let end = r.x + r.w;
        self.button(
            Rect::new(r.x + 12., 10., 48., 44.),
            "☰",
            Tap::Screen(Screen::Chats),
        );
        if let Some(control) = self.controls.last_mut() {
            control.label = "Chats".into();
        }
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
        let mut floor = self.phone_composer(app, r, member.is_some_and(|a| a.busy));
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
            if channel.is_some_and(|c| c.coordinator_id == app.agent) {
                if let Some(reviews) = app.account.reviews.get(&app.channel) {
                    if let Some(p) = reviews.first() {
                        floor -= 48.;
                        self.button(
                            Rect::new(r.x + 12., floor, r.w - 24., 44.),
                            &format!("Review plan · {}", p.name),
                            Tap::ReadPlan(p.member.clone()),
                        );
                    }
                }
            }
            floor = self.completions(app, r, channel, floor);
            let url = app
                .value(Field::Composer)
                .split_whitespace()
                .find_map(super::phone::web_url);
            if let Some(url) = url {
                floor -= 58.;
                self.link_card(r.x + 12., floor, r.w - 24., &url);
            }
            self.transcript(
                app,
                Rect::new(r.x + 14., 65., r.w - 28., (floor - 65.).max(0.)),
            );
        }
    }
    fn phone_composer(&mut self, app: &App, r: Rect, busy: bool) -> f32 {
        let end = r.x + r.w;
        let bottom = r.h - if app.notice.is_empty() { 12. } else { 48. };
        let mut floor = bottom - 62.;
        if app.conflicts.contains(&app.agent) {
            self.draft_conflict(app, r.x, r.w, bottom - 44.);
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
            if let Some(control) = self.controls.last_mut() {
                control.label = "Message tools".into();
            }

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
        floor
    }
    fn completions(
        &mut self,
        app: &App,
        r: Rect,
        channel: Option<&ChannelSummary>,
        mut floor: f32,
    ) -> f32 {
        let draft = app.value(Field::Composer);
        let last = draft.split_whitespace().last().unwrap_or("");
        let suggestions = suggestions(draft, last, channel, &app.account.channels);
        for (label, value) in suggestions.into_iter().take(3).rev() {
            if floor < 120. {
                break;
            }
            floor -= 44.;
            self.button(
                Rect::new(r.x + 12., floor, r.w - 24., 42.),
                &label,
                Tap::Insert(value),
            );
        }
        floor
    }
}

fn suggestions(
    draft: &str,
    last: &str,
    channel: Option<&ChannelSummary>,
    channels: &[ChannelSummary],
) -> Vec<(String, String)> {
    if draft.starts_with('/') && !draft.contains(char::is_whitespace) {
        return aura_client::composer::COMMANDS
            .iter()
            .filter(|s| s.starts_with(draft))
            .map(|s| (s.to_string(), format!("{s} ")))
            .collect();
    }
    if draft.ends_with(char::is_whitespace) {
        return Vec::new();
    }
    let before = &draft[..draft.len() - last.len()];
    if let Some(query) = last.strip_prefix('#') {
        let query = query.to_lowercase();
        return channels
            .iter()
            .filter(|c| c.slug.starts_with(&query) || c.title.to_lowercase().starts_with(&query))
            .filter_map(|c| {
                let token =
                    aura_client::composer::channel_mention::token(&c.slug, &c.id, &c.title)?;
                Some((format!("#{}", c.slug), format!("{before}{token} ")))
            })
            .collect();
    }
    let Some(query) = last.strip_prefix('@') else {
        return Vec::new();
    };
    let query = query.to_lowercase();
    channel
        .into_iter()
        .flat_map(|c| &c.members)
        .filter_map(|m| {
            let code = m.code.as_deref().unwrap_or(&m.name);
            (code.to_lowercase().starts_with(&query) || m.name.to_lowercase().starts_with(&query))
                .then(|| (format!("@{code}"), format!("{before}@{code} ")))
        })
        .collect()
}
