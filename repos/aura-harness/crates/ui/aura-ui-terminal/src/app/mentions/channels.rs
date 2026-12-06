//! `#` channel mentions in the composer: the channels the picker offers
//! for what is typed, and the ones picked for the draft, which become
//! tokens holding the channel's id when it is sent
//! (`aura_ui::channel_mention`).

use super::{MentionCandidate, MentionChannel, MAX_MATCHES};
use crate::app::{slash, App};
use crate::events::ChannelSummary;
use aura_ui::channel_mention::{link_picked, ChannelPick};

/// Whether `query`, typed after a `#`, could be the start of a slug: only
/// letters, digits and `-`, and not a number alone, so `#123` (an issue)
/// and `##` (a heading) never open the picker.
pub(super) fn is_channel_query(query: &str) -> bool {
    let slug_like = query.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let number = !query.is_empty() && query.chars().all(|c| c.is_ascii_digit());
    slug_like && !number
}

/// How well a channel matches; lower sorts first.
fn tier(channel: &ChannelSummary, query: &str) -> Option<u8> {
    let slug = channel.slug.to_lowercase();
    let title = channel.title.to_lowercase();
    if slug.starts_with(query) {
        Some(0)
    } else if title.split_whitespace().any(|word| word.starts_with(query)) {
        Some(1)
    } else if slug.contains(query) {
        Some(2)
    } else if title.contains(query) {
        Some(3)
    } else {
        None
    }
}

/// The channels of `channels` matching `query`, ignoring case: slug
/// prefixes, then a word of the title starting with it, then the slug or
/// the title holding it, each in the list's order.
pub(super) fn channel_matches(channels: &[ChannelSummary], query: &str) -> Vec<MentionCandidate> {
    let query = query.to_lowercase();
    let mut found: Vec<(u8, &ChannelSummary)> = (channels.iter())
        .filter(|channel| !channel.slug.is_empty())
        .filter_map(|channel| Some((tier(channel, &query)?, channel)))
        .collect();
    found.sort_by_key(|(tier, _)| *tier);
    (found.into_iter().take(MAX_MATCHES))
        .map(|(_, channel)| MentionCandidate {
            path: channel.slug.clone(),
            is_dir: false,
            member: None,
            channel: Some(MentionChannel {
                id: channel.id.clone(),
                title: channel.title.clone(),
            }),
        })
        .collect()
}

impl App {
    /// Remember `candidate` as picked for the draft when it is a channel.
    pub(super) fn note_channel_pick(&mut self, candidate: &MentionCandidate) {
        let Some(channel) = &candidate.channel else {
            return;
        };
        let picks = &mut self.input.mentions.channel_picks;
        picks.retain(|pick| pick.slug != candidate.path);
        picks.push(ChannelPick {
            slug: candidate.path.clone(),
            id: channel.id.clone(),
            title: channel.title.clone(),
        });
    }

    /// `text`, about to be sent, with the channels picked for its draft
    /// made tokens; the picks are forgotten. A `/command` other than
    /// `/plan` stays as typed.
    pub(in crate::app) fn link_channel_picks(&mut self, text: String) -> String {
        let picks = std::mem::take(&mut self.input.mentions.channel_picks);
        if picks.is_empty() || (text.starts_with('/') && slash::strip_plan(&text).is_none()) {
            return text;
        }
        link_picked(&text, &picks)
    }

    /// Put the picks of the draft set aside for `previous` with it, and
    /// bring back the ones of `incoming`'s draft.
    pub(in crate::app) fn swap_channel_picks(&mut self, previous: &str, incoming: &str) {
        let menu = &mut self.input.mentions;
        let back = menu.parked_picks.remove(incoming).unwrap_or_default();
        let outgoing = std::mem::replace(&mut menu.channel_picks, back);
        if !outgoing.is_empty() {
            menu.parked_picks.insert(previous.to_string(), outgoing);
        }
    }

    /// The input's chips: the live attachment tokens, then `#slug` for
    /// each channel picked for the draft.
    #[must_use]
    pub(crate) fn input_chips(&self) -> Vec<String> {
        let mut chips = self.live_chips();
        let picks = &self.input.mentions.channel_picks;
        chips.extend(picks.iter().map(|pick| format!("#{}", pick.slug)));
        chips
    }

    /// The channels picked for the draft, for tests.
    #[cfg(test)]
    pub(crate) fn channel_picks(&self) -> &[ChannelPick] {
        &self.input.mentions.channel_picks
    }
}
