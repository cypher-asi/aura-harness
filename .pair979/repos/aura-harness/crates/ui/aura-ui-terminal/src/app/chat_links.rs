//! Links in the chat's text: where they were drawn, which one the
//! pointer is on, and opening the one clicked.
//!
//! Only web pages and mail addresses go to the system's opener. A link's
//! target is whatever the agent or another user wrote, and the opener
//! would as readily open a file, run a program or hand an odd scheme to
//! whatever handles it, so any other link is drawn as one but is not
//! clickable. Agent codes, `#` channel mentions and file paths are the
//! app's own links: they open an agent's chat, a channel (by the id its
//! mention holds; `aura_ui::channel_mention`), or a file of the workspace
//! over the chat (see `agent_links` and `file_links`), and never reach
//! the opener. A GitHub
//! repo's `owner/repo` link reaches it only as the repo's `https` page,
//! when the workspace holds nothing of it (`file_links::repo`).

use super::{contains, App, HoverTarget, LinkHit, NotificationType};
use aura_ui::channel_mention;
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;

/// Schemes a link may open with, matched without regard to case.
const OPENABLE_SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// Whether a click may hand `url` to the system's opener: a web page or
/// a mail address, with something after the scheme, and nothing a URL
/// has to escape. On Windows the opener goes through `cmd /C start`,
/// which reads `&` and `%` itself, so a URL with either does not open.
pub(crate) fn is_openable_url(url: &str) -> bool {
    is_openable(url, cfg!(windows))
}

/// [`is_openable_url`], `through_cmd` when the opener is `cmd.exe`.
fn is_openable(url: &str, through_cmd: bool) -> bool {
    let Some(rest) = OPENABLE_SCHEMES
        .iter()
        .find_map(|scheme| strip_prefix_ignore_case(url, scheme))
    else {
        return false;
    };
    !rest.is_empty()
        && url
            .chars()
            .all(|c| is_url_char(c) && !(through_cmd && matches!(c, '&' | '%')))
}

/// Whether `c` may stand unescaped in a URL written in text: not
/// whitespace or a control character, nor one of the characters a URL
/// has to escape, which also end a URL written in prose.
pub(crate) fn is_url_char(c: char) -> bool {
    !c.is_whitespace()
        && !c.is_control()
        && !matches!(c, '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^')
}

/// `text` after `prefix`, when it starts with it in any case.
pub(crate) fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// A row of a link as drawn in the last frame, with what its cells held
/// then, so a link drawn over is forgotten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownLink {
    hit: LinkHit,
    symbols: String,
}

impl App {
    /// Record where the chat drew its links this frame: `hits`, their
    /// columns as drawn into `buffer`. Rows off screen are left out.
    pub(crate) fn set_chat_links(&mut self, hits: Vec<LinkHit>, buffer: &Buffer) {
        let Some(area) = self.areas.chat_text else {
            self.chat.link_hits.clear();
            return;
        };
        let first = self.chat.first_line;
        self.chat.link_hits = hits
            .into_iter()
            .filter_map(|hit| {
                let symbols = drawn(buffer, (area, first), &hit)?;
                Some(ShownLink { hit, symbols })
            })
            .collect();
    }

    /// Forget the chat's links, as nothing drawn this frame has any.
    pub(crate) fn clear_chat_links(&mut self) {
        self.chat.link_hits.clear();
        self.chat.avatar_links.clear();
    }

    /// Forget the links a menu or overlay was drawn over, so a click on
    /// what covers one does not open it.
    pub(crate) fn drop_covered_links(&mut self, buffer: &Buffer) {
        self.drop_covered_avatars(buffer);
        let Some(area) = self.areas.chat_text else {
            self.chat.link_hits.clear();
            return;
        };
        let first = self.chat.first_line;
        self.chat.link_hits.retain(|shown| {
            drawn(buffer, (area, first), &shown.hit).as_ref() == Some(&shown.symbols)
        });
    }

    /// The link at a screen cell, using the last frame. A view over the
    /// chat hides the links.
    pub(in crate::app) fn link_at(&self, column: u16, row: u16) -> Option<&LinkHit> {
        if self.detail.view.is_some() {
            return None;
        }
        if let Some(hit) = self.avatar_link_at(column, row) {
            return Some(hit);
        }
        let area = self
            .areas
            .chat_text
            .filter(|area| contains(Some(*area), column, row))?;
        let line = self.chat.first_line + usize::from(row - area.y);
        let x = column - area.x;
        self.chat
            .link_hits
            .iter()
            .map(|shown| &shown.hit)
            .find(|hit| hit.line == line && (hit.x..hit.x + hit.width).contains(&x))
    }

    /// The link at a screen cell as a hover target: the chat's, or a link
    /// or time of the merge over it.
    pub(super) fn hovered_link(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if let Some(target) = self.hovered_merge_entry(column, row) {
            return Some(target);
        }
        self.link_at(column, row)
            .map(|hit| HoverTarget::Link(hit.link))
    }

    /// Whether the pointer is on a link: in the chat, the merge over it,
    /// a channel's QUEUE (its agents, branches, PRs and actions), its
    /// INFO's repo link, the HOST tab or an open workflow's panel. A
    /// front end with a pointer of its own shows it as a
    /// hand, so every link drawn through these targets gets one.
    #[must_use]
    pub fn hovers_link(&self) -> bool {
        matches!(
            self.hover,
            Some(
                HoverTarget::Link(_)
                    | HoverTarget::MergeEntryLink(_)
                    | HoverTarget::ChannelQueueLink(_)
                    | HoverTarget::HostLink(_)
                    | HoverTarget::WorkflowLink(_)
                    | HoverTarget::ChannelInfoRepoLink
                    | HoverTarget::ChannelInfoRepoEdit
                    | HoverTarget::ChannelInfoRepoArrow
                    | HoverTarget::ChannelMemberCode(_)
            )
        )
    }

    /// The links clicks opened, in order, while they are held; tests read
    /// them instead of a browser starting.
    #[doc(hidden)]
    #[must_use]
    pub fn opened_links(&self) -> &[String] {
        &self.chat.opened_links
    }

    /// Keep the links clicks open from now on instead of handing them to
    /// the system's opener, for a front end's tests ([`Self::opened_links`]).
    #[doc(hidden)]
    pub fn hold_opened_links(&mut self) {
        self.chat.hold_links = true;
    }

    /// Open the link at a screen cell: an agent code opens its agent's
    /// chat, a file path its file, any other link goes to the system's
    /// opener. Returns whether there was one.
    pub(super) fn open_link_at(&mut self, column: u16, row: u16) -> bool {
        let Some(url) = self.link_at(column, row).map(|hit| hit.url.clone()) else {
            return false;
        };
        // A path that means several files opens their menu here.
        self.pending.file_link.anchor = Some(ratatui::layout::Position::new(column, row));
        self.follow_link(&url);
        self.pending.file_link.anchor = None;
        true
    }

    /// Follow a link of the chat: an agent code opens its agent, a `#`
    /// mention its channel, a file
    /// path its file over the chat, a GitHub repo its file or folder of
    /// the workspace or else its page, videos the player, other stored media its card,
    /// a web or mail link the system's opener.
    pub(in crate::app) fn follow_link(&mut self, url: &str) {
        if let Some(agent_id) = super::agent_links::agent_link_id(url) {
            self.open_agent_link(agent_id);
        } else if let Some(channel_id) = channel_mention::channel_id(url) {
            self.open_channel_link(channel_id);
        } else if let Some(target) = super::file_links::file_link_target(url) {
            self.open_file_link(&target);
        } else if let Some(slug) = super::file_links::repo_link_target(url) {
            self.open_repo_link(slug);
        } else if let Some(media) = aura_core_types::media::MediaLink::parse(url) {
            self.open_media_link(&media);
        } else {
            self.open_link(url);
        }
    }

    /// What a right click at a screen cell does before the input box's
    /// paste: on a web link in the chat it copies its address, on a
    /// panel's row it opens the row's menu. Returns whether it did one.
    pub(super) fn right_click_takes(&mut self, column: u16, row: u16) -> bool {
        if self.copy_link_at(column, row) {
            return true;
        }
        self.panel_menu(column, row)
    }

    /// Copy the full address of the web link at a screen cell, as it is
    /// opened: from the link, not the screen, so one that wraps comes out
    /// whole with no line breaks; a file's path as written. An agent code
    /// or a channel's mention is not copied. Returns
    /// whether there was a link to copy.
    fn copy_link_at(&mut self, column: u16, row: u16) -> bool {
        let Some(url) = self.link_at(column, row).map(|hit| hit.url.clone()) else {
            return false;
        };
        if super::agent_links::agent_link_id(&url).is_some()
            || channel_mention::channel_id(&url).is_some()
        {
            return false;
        }
        // A file's link copies its path as written, not the link.
        let is_file = super::file_links::file_link_target(&url).is_some();
        let label = if is_file { "the path" } else { "the link" };
        self.select.copy_pending_text = Some(super::file_links::link_copy_text(&url));
        self.select.copy_label = Some(label.to_string());
        self.ticks.redraw = true;
        true
    }

    /// Open channel `id`, whose `#` mention was clicked in the chat. The
    /// link goes by id, never by the slug it shows, so a renamed channel
    /// still opens and a slug another channel took since never opens the
    /// wrong one; one no longer listed (deleted or archived) says so.
    fn open_channel_link(&mut self, id: &str) {
        if !self.channels().iter().any(|channel| channel.id == id) {
            self.notifications.show(Some((
                "That channel is no longer here".to_string(),
                NotificationType::Warning,
            )));
            return;
        }
        self.open_channel_by_id(id);
    }

    /// Hand `url` to the system's opener, saying so when it fails.
    pub(in crate::app) fn open_link(&mut self, url: &str) {
        // Links that may not open get no hit when drawn; this keeps the
        // rule where the URL leaves the app, whatever drew the hit.
        if !is_openable_url(url) {
            self.notifications.show(Some((
                format!("Only web and mail links open, not {url}"),
                NotificationType::Warning,
            )));
            return;
        }
        if self.chat.hold_links {
            self.chat.opened_links.push(url.to_owned());
            return;
        }
        if let Err(error) = super::image_preview::open_with_system(url) {
            self.notifications.show(Some((
                format!("Could not open {url}: {error}"),
                NotificationType::Error,
            )));
        }
    }
}

/// What the cells of `hit` hold in `buffer`, the chat's text drawn in
/// `area` from chat line `first`; `None` when the row is not on screen.
fn drawn(buffer: &Buffer, (area, first): (Rect, usize), hit: &LinkHit) -> Option<String> {
    let offset = hit
        .line
        .checked_sub(first)
        .and_then(|offset| u16::try_from(offset).ok())
        .filter(|offset| *offset < area.height)?;
    let (x, y) = (area.x.saturating_add(hit.x), area.y + offset);
    Some(
        (x..x.saturating_add(hit.width))
            .filter_map(|x| buffer.cell((x, y)).map(Cell::symbol))
            .collect(),
    )
}

mod avatars;
#[cfg(test)]
mod tests;

pub(crate) use avatars::ShownAvatar;
