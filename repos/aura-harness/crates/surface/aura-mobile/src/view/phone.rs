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
    let start = word.find("https://").or_else(|| word.find("http://"))?;
    // Accept plain links, angle autolinks and Markdown destinations.
    if start > 0 && !word[..start].ends_with(['(', '<', '[', '"', '\'']) {
        return None;
    }
    let mut target =
        word[start..].trim_end_matches(['.', ',', ';', ':', '!', '?', '>', '"', '\'', ']']);
    let mut opens = target.bytes().filter(|&b| b == b'(').count();
    for _ in 0..target.bytes().filter(|&b| b == b')').count() {
        if opens > 0 {
            opens -= 1;
        } else if let Some(trimmed) = target.strip_suffix(')') {
            target = trimmed;
        }
    }
    let url = reqwest::Url::parse(target).ok()?;
    url.host_str()?;
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::web_url;
    #[test]
    fn links_in_messages_keep_balanced_paths_and_drop_markdown_delimiters() {
        assert_eq!(
            web_url("[guide](https://docs.example/a_(b)).")
                .unwrap()
                .as_str(),
            "https://docs.example/a_(b)"
        );
        assert_eq!(
            web_url("<http://example.org>").unwrap().as_str(),
            "http://example.org/"
        );
        assert!(web_url("file:///private/data").is_none());
        assert!(web_url("prefixhttps://example.org").is_none());
    }
}
