use super::*;
use crate::Screen;

impl View {
    pub(super) fn phone(&mut self, app: &App, r: Rect, desktop: bool) {
        let channel = app.account.channels.iter().find(|c| c.id == app.channel);
        match app.screen {
            Screen::Channels | Screen::Chats => self.picker_screen(app, r, desktop, channel),
            Screen::Chat => self.conversation_screen(app, r, channel),
            Screen::History => self.history(app, r),
            Screen::NewChannel => self.new_channel(app, r),
            Screen::Review => self.review_plan(app, r),
            Screen::EditQueue => self.queue_editor(app, r),
            Screen::Models | Screen::Thinking => self.session_options(app, r),
            Screen::Tools => self.message_tools(app, r),
            Screen::Settings => self.channel_settings(app, r, channel),
        }
    }
    pub(super) fn link_card(&mut self, x: f32, y: f32, w: f32, url: &reqwest::Url) {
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
