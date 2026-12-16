//! The user's channel groups as they are kept in the file: each group's
//! id, name, channels and whether it is folded, in the order they were
//! made. See `apps::channels::groups` for what can be done with them.

use serde::{Deserialize, Serialize};

/// Most groups kept; later ones in a file are dropped.
pub(crate) const MAX_GROUPS: usize = 64;

/// Most characters of a group's name; a longer name is cut.
const MAX_GROUP_NAME: usize = 48;

/// Most channels kept in all groups together, as many as the channel
/// order keeps.
const MAX_GROUPED: usize = super::MAX_CHANNEL_ORDER;

/// A group of channels in CHANNELS, such as "companies" or "personal".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelGroup {
    /// Its id, `g1`, `g2`, …: stays the same through renames
    pub id: String,
    /// What it is called, as the user typed it; headings show it in
    /// capitals
    pub name: String,
    /// Its channels, by id. A channel is in one group at most.
    pub channels: Vec<String>,
    /// Whether its heading is folded over its channels
    pub folded: bool,
}

/// `name` trimmed and cut to [`MAX_GROUP_NAME`] characters.
pub(crate) fn clean_name(name: &str) -> String {
    name.trim().chars().take(MAX_GROUP_NAME).collect::<String>()
}

/// `groups` with every group a usable one: those with an empty id or
/// name, or an id already seen, dropped; each name cleaned; a channel
/// kept in its first group only; at most [`MAX_GROUPS`] groups and
/// [`MAX_GROUPED`] channels in all.
pub(crate) fn normalized_groups(groups: Vec<ChannelGroup>) -> Vec<ChannelGroup> {
    let mut kept: Vec<ChannelGroup> = Vec::with_capacity(groups.len().min(MAX_GROUPS));
    let mut grouped = 0usize;
    for mut group in groups {
        group.name = clean_name(&group.name);
        let fresh = !kept.iter().any(|known| known.id == group.id);
        if group.id.is_empty() || group.name.is_empty() || !fresh {
            continue;
        }
        let mut channels: Vec<String> = Vec::with_capacity(group.channels.len());
        for id in group.channels {
            let elsewhere = kept.iter().any(|known| known.channels.contains(&id));
            if id.is_empty() || elsewhere || channels.contains(&id) || grouped >= MAX_GROUPED {
                continue;
            }
            grouped += 1;
            channels.push(id);
        }
        group.channels = channels;
        kept.push(group);
        if kept.len() == MAX_GROUPS {
            break;
        }
    }
    kept
}
