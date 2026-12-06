//! Who a message typed in the channel app goes to, and what the chat
//! panel's title and the empty input say there.

use crate::app::App;

impl App {
    /// Codes of the members `text`, typed in the coordinator's chat, goes
    /// to instead of the coordinator: `None` when it mentions no member
    /// or addresses the coordinator too (`@coordinator` or its code), so
    /// the coordinator takes it. Matches the app's routing: `@CODE`,
    /// case-insensitive, trailing punctuation ignored.
    #[must_use]
    pub(crate) fn routed_members(&self, text: &str) -> Option<Vec<String>> {
        const TRAILING: &[char] = &[',', '.', ':', ';', '!', '?', ')', '"', '\''];
        let channel = self.coordinated_channel()?;
        let mut codes: Vec<String> = Vec::new();
        for word in aura_ui::reply::body(text).split_whitespace() {
            let Some(name) = word.strip_prefix('@') else {
                continue;
            };
            let name = name.trim_end_matches(TRAILING);
            if name.is_empty() {
                continue;
            }
            if name.eq_ignore_ascii_case("coordinator") {
                return None;
            }
            let Some(member) = channel.members.iter().find(|member| {
                member
                    .code
                    .as_deref()
                    .is_some_and(|code| code.eq_ignore_ascii_case(name))
            }) else {
                continue;
            };
            if member.id == channel.coordinator_id {
                return None;
            }
            let code = member.code.clone().unwrap_or_default();
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
        (!codes.is_empty()).then_some(codes)
    }

    /// What the chat panel's bar says in the channel app: the open
    /// channel's title, as its info beside CHAT and TERMINAL. The bar has
    /// no title of its own; the channel list already names the channel.
    /// `None` with no channel open. Over a member's chat the panel draws
    /// [`Self::member_chat_heading`] instead, with its close button.
    #[must_use]
    pub(crate) fn channel_chat_info(&self) -> Option<String> {
        self.open_channel().map(|channel| channel.title.clone())
    }

    /// What the empty input says in the channel app: who a message goes
    /// to, a member by its code, or that a channel has to be picked first.
    /// `None` outside it.
    #[must_use]
    pub(crate) fn channel_placeholder(&self) -> Option<String> {
        if !self.channel_app() {
            return None;
        }
        if let Some(member) = self.member_chat() {
            let name = member.code.as_deref().unwrap_or(&member.name);
            return Some(format!("Message {name}"));
        }
        Some(self.open_channel().map_or_else(
            || "Pick a channel".to_string(),
            |channel| format!("Message #{}", channel.slug),
        ))
    }
}
