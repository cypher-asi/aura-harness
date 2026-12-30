//! Pair the member and coordinator copies before the harness reader caps
//! long lines. Only the view changes; posts and turn prompts stay intact.
use super::{
    interleave_posts, is_notice, post_message, ChannelPostAuthor, ChannelPostView, Message,
};
use aura_ui::inbox::HARNESS_LABEL;
use std::collections::HashMap;

pub(in crate::renderer::chat_lines) struct ChannelView<'a> {
    posts: &'a [ChannelPostView],
    rendered: Vec<Message>,
    expanded: bool,
    history: Vec<&'a Message>,
    replacements: HashMap<u64, Message>,
}

impl<'a> ChannelView<'a> {
    pub(in crate::renderer::chat_lines) fn new(
        mut history: Vec<&'a Message>,
        posts: &'a [ChannelPostView],
        expanded: bool,
    ) -> Self {
        let mut echoes = Echoes::default();
        let rendered = posts
            .iter()
            .map(|post| {
                let notice = echoes.register(post);
                let text = if notice && !expanded {
                    summary(&post.text).unwrap_or(&post.text)
                } else {
                    &post.text
                };
                post_message(post, text)
            })
            .collect();
        let mut replacements = HashMap::new();
        if !echoes.0.is_empty() {
            history.retain(|message| echoes.keep(message, &mut replacements));
        }
        Self {
            posts,
            rendered,
            expanded,
            history,
            replacements,
        }
    }

    pub(in crate::renderer::chat_lines) fn messages(&mut self) -> Vec<&Message> {
        let mut history = std::mem::take(&mut self.history);
        if !self.replacements.is_empty() {
            for message in &mut history {
                if let Some(replacement) = self.replacements.get(&message.version().0) {
                    *message = replacement;
                }
            }
        }
        interleave_posts(history, self.posts, &mut self.rendered, self.expanded)
    }
}

/// One slot per event, including repeated identical failures. Posts are
/// written before delivery; don't consume later or stale occurrences.
#[derive(Default)]
struct Echoes(HashMap<String, Vec<u64>>);

impl Echoes {
    fn register(&mut self, post: &ChannelPostView) -> bool {
        let ChannelPostAuthor::Agent { name, .. } = &post.author else {
            return false;
        };
        if post.reply_to.is_some()
            || !post.text.starts_with("Archived, but ")
                && !post.text.starts_with("Archived with work not saved: ")
        {
            return false;
        }
        self.0
            .entry(format!("{name}, archived: {}", post.text))
            .or_default()
            .push(post.at_ms);
        true
    }

    fn take(&mut self, line: &str, at: u64) -> bool {
        let Some(times) = self.0.get_mut(line) else {
            return false;
        };
        let Some(index) = times
            .iter()
            .position(|time| at.checked_sub(*time).is_some_and(|age| age <= 60_000))
        else {
            return false;
        };
        times.remove(index);
        true
    }

    fn keep(&mut self, message: &Message, replacements: &mut HashMap<u64, Message>) -> bool {
        let text = message.content();
        let at = message.timestamp_ms();
        if is_notice(message) {
            return !self.take(text, at);
        }
        if !text.contains(", archived: ") || message.harness_notice().is_none() {
            return true;
        }
        let mut removed = false;
        let kept: Vec<_> = text
            .split("\n\n")
            .filter(|part| {
                let matched = part
                    .strip_prefix(HARNESS_LABEL)
                    .is_some_and(|line| self.take(line, at));
                removed |= matched;
                !matched
            })
            .collect();
        if !removed {
            return true;
        }
        if kept.is_empty() {
            return false;
        }
        let rest = kept.join("\n\n");
        replacements.insert(message.version().0, message.projected_notice(&rest));
        true
    }
}

fn summary(text: &str) -> Option<&'static str> {
    if incomplete(text) {
        return Some(INCOMPLETE);
    }
    if text.starts_with("Archived with work not saved: ") {
        if text.ends_with("unarchiving it or `recover_work` brings it back.") {
            return Some("Archived with unsaved work in the local worktree. Unarchive or use `recover_work` to restore it. Ctrl+O: details.");
        }
        if text.ends_with("is copied home next; its chat and the channel say so if that fails too.")
        {
            return Some("Archived with unsaved work on the machine. Copy home is pending. Check this channel for failures. Ctrl+O: details.");
        }
        return None;
    }
    if text.starts_with("Archived, but managed machine ") && text.contains(" couldn't be copied home: ") && text.ends_with("The cloud placement was retained for recovery. Check the machine and save its work before retrying.") {
        return Some("Archived. Copy failed; machine retained for recovery. Unsaved changes, unpushed commits and recent history are at risk. Check the machine and save work before retrying. Ctrl+O: details.");
    }
    if !text.starts_with("Archived, but machine ") || !text.contains(" couldn't be copied home (") {
        return None;
    }
    if text.ends_with("for the recovery window: `recover_work` can save its work.") {
        Some("Archived. Copy failed; machine hibernated. Use `recover_work` before the recovery window closes to save outstanding work. Ctrl+O: details.")
    } else if text.contains(". The machine is gone, and with it ") {
        Some("Archived. Copy failed and the machine is gone. Check what was lost and restore from available backups. Ctrl+O: details.")
    } else {
        None
    }
}

const INCOMPLETE: &str = "Archived. Recovery incomplete. Unsaved changes, unpushed commits and recent history are at risk. Temporary failures retry automatically. Sign in if prompted. Ctrl+O: details.";

fn incomplete(text: &str) -> bool {
    text.starts_with("Archived, but recovery of managed machine ")
        && text.contains(" is incomplete: ")
        && text.ends_with("The cloud placement was retained for recovery. Temporary failures retry automatically. Sign in again if requested.")
}

/// Group only after interleaving: a coordinator message between two
/// warnings is a boundary even when their channel sequences are adjacent.
pub(super) fn same_burst(a: &super::TimelineItem<'_>, b: &super::TimelineItem<'_>) -> bool {
    let (super::TimelineItem::Post(a), super::TimelineItem::Post(b)) = (a, b) else {
        return false;
    };
    if !b
        .at_ms
        .checked_sub(a.at_ms)
        .is_some_and(|gap| gap <= 60_000)
    {
        return false;
    }
    if a.author == b.author {
        return false;
    }
    let Some(kind) = recovery(a) else {
        return false;
    };
    recovery(b) == Some(kind)
}

fn recovery(post: &ChannelPostView) -> Option<&'static str> {
    if post.reply_to.is_some()
        || !matches!(post.author, ChannelPostAuthor::Agent { .. })
        || !post.text.starts_with("Archived, but ")
    {
        return None;
    }
    summary(&post.text)
}

/// Use the first post's stable key; the label and text change its revision
/// as members arrive. Expansion always uses the untouched member posts.
pub(super) fn burst(first: &ChannelPostView, run: &[super::TimelineItem<'_>]) -> Message {
    let members = run
        .iter()
        .filter_map(|item| {
            let super::TimelineItem::Post(post) = item else {
                return None;
            };
            let ChannelPostAuthor::Agent { code, name, .. } = &post.author else {
                return None;
            };
            Some(code.as_deref().filter(|s| !s.is_empty()).unwrap_or(name))
        })
        .take(3)
        .collect::<Vec<_>>();
    let mut names = members.join(", ");
    if run.len() > members.len() {
        names.push_str(&format!(" and {} more", run.len() - members.len()));
    }
    let text = format!("{names}: {}", summary(&first.text).unwrap_or(&first.text));
    super::labeled_post(
        first,
        super::MessageRole::Assistant,
        "Recovery".into(),
        &text,
    )
}
