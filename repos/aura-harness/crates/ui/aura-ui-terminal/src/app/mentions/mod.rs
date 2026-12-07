//! `@` and `#` mentions: a picker shown above the input while a mention
//! word is typed.
//!
//! An `@path` word offers the workspace's files and folders, ranked by
//! fuzzy match ([`index`]); in the chat of a channel's coordinator the
//! channel's members come first, to be mentioned by code. The picker
//! only completes text: the surface reads the mentioned files when the
//! message is sent, so the chat keeps the short `@path`, and a `@CODE`
//! names a member, matched without regard to case.
//!
//! A `#slug` word offers the channels ([`channels`]). A channel picked
//! there is remembered for the draft and sent as a token holding its id
//! (`aura_ui::channel_mention`); a `#` typed without a pick stays text.

use super::{App, AppState};
use crate::events::AgentSummary;
use crate::terminal::KeyResult;
use aura_ui::channel_mention::ChannelPick;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use index::MentionIndex;
use std::collections::HashMap;
use std::path::Path;

/// Most matches offered at once.
pub const MAX_MATCHES: usize = 50;

/// A file, folder, channel member or channel the picker can insert.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionCandidate {
    /// What goes after the `@` or `#`: a path relative to the workspace
    /// root with `/` separators, folders ending in `/`, a member's code,
    /// or a channel's slug
    pub path: String,
    /// Whether it is a folder
    pub is_dir: bool,
    /// Set when it is a member of the channel
    pub member: Option<MentionMember>,
    /// Set when it is a channel
    pub channel: Option<MentionChannel>,
}

/// A member of a channel as the picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionMember {
    /// Display name
    pub name: String,
    /// `coordinator`, `agent` or `subagent`
    pub role: &'static str,
}

/// A channel as the picker lists it; its slug is the candidate's `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionChannel {
    /// Channel id, which a sent mention holds
    pub id: String,
    /// What it is called
    pub title: String,
}

impl MentionCandidate {
    /// What the picker writes into the input: `@path` or `#slug`.
    #[must_use]
    pub fn token(&self) -> String {
        let mark = if self.channel.is_some() { '#' } else { '@' };
        format!("{mark}{}", self.path)
    }
}

/// The members of a channel coordinated by `coordinator_id` whose code or
/// name starts with `query`, ignoring case, in the channel's order. A
/// member without a code cannot be mentioned, nor can a system member,
/// which reads no messages, so both are left out.
fn member_matches(
    members: &[AgentSummary],
    coordinator_id: &str,
    query: &str,
) -> Vec<MentionCandidate> {
    let query = query.to_lowercase();
    members
        .iter()
        .filter(|member| member.system.is_none())
        .filter_map(|member| {
            let code = member.code.as_deref().filter(|code| !code.is_empty())?;
            let matches = code.to_lowercase().starts_with(&query)
                || member.name.to_lowercase().starts_with(&query);
            matches.then(|| MentionCandidate {
                path: code.to_string(),
                is_dir: false,
                member: Some(MentionMember {
                    name: member.name.clone(),
                    role: member_role(member, coordinator_id),
                }),
                channel: None,
            })
        })
        .collect()
}

/// What `member` is in a channel coordinated by `coordinator_id`: its
/// agents sit beside the coordinator at depth 0, subagents below them.
pub(in crate::app) fn member_role(member: &AgentSummary, coordinator_id: &str) -> &'static str {
    if member.id == coordinator_id {
        "coordinator"
    } else if member.depth == 0 {
        "agent"
    } else {
        "subagent"
    }
}

/// Which picker a mention word opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MentionKind {
    /// `@`: files, folders and channel members
    Path,
    /// `#`: channels
    Channel,
}

/// The mention word around the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MentionWord<'a> {
    /// Where its `@` or `#` is
    start: usize,
    /// Where it ends
    end: usize,
    /// What is typed between the mark and the cursor
    query: &'a str,
    kind: MentionKind,
}

/// The mention word around `cursor`. Only a word that starts at the
/// beginning of the input or after a blank counts, so an email address
/// never opens the picker; a `#` word only while what follows could be
/// a slug ([`channels::is_channel_query`]), so `#123` and `##` don't.
fn mention_at(input: &str, cursor: usize) -> Option<MentionWord<'_>> {
    let cursor = cursor.min(input.len());
    let before = input.get(..cursor)?;
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let word = &before[start..];
    let (query, kind) = if let Some(query) = word.strip_prefix('@') {
        (query, MentionKind::Path)
    } else {
        let query = word.strip_prefix('#')?;
        (channels::is_channel_query(query)).then_some((query, MentionKind::Channel))?
    };
    let end = input[cursor..]
        .find(char::is_whitespace)
        .map_or(input.len(), |i| cursor + i);
    Some(MentionWord {
        start,
        end,
        query,
        kind,
    })
}

/// State of the mention picker, kept between keys.
#[derive(Debug, Default)]
pub(crate) struct MentionMenu {
    /// Walk of the workspace the matches come from
    index: Option<MentionIndex>,
    /// Mark offset, kind and query the matches were computed for
    query: Option<(usize, MentionKind, String)>,
    /// Matches for `query`, best first
    matches: Vec<MentionCandidate>,
    /// Highlighted row
    cursor: usize,
    /// Mark offset of the word whose picker Esc closed
    dismissed: Option<usize>,
    /// Channels picked for the draft, made tokens when it is sent
    channel_picks: Vec<ChannelPick>,
    /// The picks of other agents' drafts, put aside with them
    parked_picks: HashMap<String, Vec<ChannelPick>>,
    /// Where the picker was drawn last frame, for the pointer
    area: Option<ratatui::layout::Rect>,
}

impl MentionMenu {
    /// Whether the matches are already ranked for `word`.
    fn is_ranked(&self, word: &(usize, MentionKind, String)) -> bool {
        self.query.as_ref() == Some(word)
    }

    /// Files and folders under `root` matching `query`, best first.
    fn file_matches(&mut self, root: &Path, query: &str) -> Vec<MentionCandidate> {
        // A new `@` word walks the tree again so files created since
        // show up; typing within one word reuses the walk.
        let opening = self.query.is_none();
        let stale = self
            .index
            .as_ref()
            .is_none_or(|index| opening || !index.is_fresh_for(root));
        if stale {
            self.index = Some(MentionIndex::build(root));
        }
        self.index
            .as_ref()
            .map(|index| index.rank(query))
            .unwrap_or_default()
    }
}

impl App {
    /// Half-open UTF-8 byte ranges in `text`, including the `@`, in input
    /// order. Only complete member codes, the coordinator alias, and exact
    /// paths in the current workspace's picker index resolve. No I/O.
    #[must_use]
    pub fn resolved_input_mentions(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        let root = self.sandbox.root().filter(|_| !self.sandbox.is_remote());
        let is_path = |path: &str| {
            root.zip(self.input.mentions.index.as_ref())
                .is_some_and(|(root, index)| index.contains(root, path))
        };
        let channel = self.coordinated_channel();
        let mut ranges = Vec::new();
        let mut offset = 0;
        for part in text.split_inclusive(char::is_whitespace) {
            let start = offset;
            offset += part.len();
            let Some(name) = part.trim_end().strip_prefix('@').filter(|s| !s.is_empty()) else {
                continue;
            };
            // Prefer a literal filename (its punctuation may be significant).
            let name = if is_path(name) {
                name
            } else {
                let trimmed =
                    name.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'']);
                let member = channel.is_some_and(|ch| {
                    trimmed.eq_ignore_ascii_case("coordinator")
                        || ch.members.iter().any(|m| {
                            m.system.is_none()
                                && m.code
                                    .as_deref()
                                    .is_some_and(|code| code.eq_ignore_ascii_case(trimmed))
                        })
                });
                if trimmed.is_empty() || !(member || (trimmed != name && is_path(trimmed))) {
                    continue;
                }
                trimmed
            };
            ranges.push(start..start + 1 + name.len());
        }
        ranges
    }

    /// Close the picker, as when another agent's draft comes into the
    /// input; the next key opens it again on a mention word there.
    pub(in crate::app) fn close_mentions(&mut self) {
        self.input.mentions.query = None;
        self.input.mentions.matches.clear();
        self.input.mentions.cursor = 0;
        self.input.mentions.dismissed = None;
    }

    /// What matches the mention word at the cursor. Empty while the
    /// picker is closed, and while an approval prompt or another modal
    /// state has the keyboard: those can start without a key press (a tool
    /// call asking), so the picker is not re-synced before they show.
    #[must_use]
    pub fn mention_matches(&self) -> &[MentionCandidate] {
        let typing = matches!(self.state(), AppState::Idle | AppState::Processing);
        if typing && self.input.mentions.query.is_some() {
            &self.input.mentions.matches
        } else {
            &[]
        }
    }

    /// Highlighted row in the picker.
    #[must_use]
    pub fn mention_cursor(&self) -> usize {
        self.input
            .mentions
            .cursor
            .min(self.input.mentions.matches.len().saturating_sub(1))
    }

    /// The first of the picker's matches shown when `rows` fit, so the
    /// highlighted one is on screen; the renderer and the pointer agree.
    #[must_use]
    pub(crate) fn mention_scroll(&self, rows: usize) -> usize {
        (self.mention_cursor() + 1).saturating_sub(rows)
    }

    /// A paste may contain complete mentions while its last word never
    /// opens the picker. Refresh its path source at edit time, not draw time.
    pub(super) fn index_pasted_mentions(&mut self, pasted: &str) {
        if matches!(self.input.mentions.query, Some((_, MentionKind::Path, _)))
            || !pasted.split_whitespace().any(|word| word.starts_with('@'))
        {
            return;
        }
        if let Some(root) = self.sandbox.root().filter(|_| !self.sandbox.is_remote()) {
            self.input.mentions.index = Some(MentionIndex::build(root));
        }
    }

    /// Bring the picker in line with the input: open it on a mention word
    /// at the cursor, re-rank when the word changed, close it otherwise.
    pub(super) fn sync_mentions(&mut self) {
        let active = matches!(self.state(), AppState::Idle | AppState::Processing)
            && self.detail.view.is_none()
            && !self.input_hidden();
        let word = active
            .then(|| mention_at(&self.input.text, self.input.cursor_pos))
            .flatten()
            // The terminal prompt runs commands: no channel to mention.
            .filter(|word| !(self.terminal_mode && word.kind == MentionKind::Channel))
            .map(|word| (word.start, word.kind, word.query.to_string()));
        // Esc closes the picker for one word; leaving that word forgets it.
        if word.as_ref().map(|(start, _, _)| *start) != self.input.mentions.dismissed {
            self.input.mentions.dismissed = None;
        }
        let dismissed = self.input.mentions.dismissed;
        let Some(word) = word.filter(|(start, _, _)| dismissed != Some(*start)) else {
            self.input.mentions.query = None;
            self.input.mentions.matches.clear();
            return;
        };
        if self.input.mentions.is_ranked(&word) {
            return;
        }
        let matches = match word.1 {
            MentionKind::Channel => channels::channel_matches(self.channels(), &word.2),
            MentionKind::Path => self.path_matches(&word.2),
        };
        let menu = &mut self.input.mentions;
        menu.matches = matches;
        menu.query = Some(word);
        menu.cursor = 0;
    }

    /// The members of the coordinator's channel on screen, then the
    /// workspace's files and folders, matching `query`.
    fn path_matches(&mut self, query: &str) -> Vec<MentionCandidate> {
        let (coordinator_id, members) = self
            .channels
            .coordinated_by(&self.active_agent_id)
            .map_or(("", &[][..]), |channel| {
                (channel.coordinator_id.as_str(), channel.members.as_slice())
            });
        let mut matches = member_matches(members, coordinator_id, query);
        // A cloud agent's files are on its machine, not here.
        if let Some(root) = self.sandbox.root().filter(|_| !self.sandbox.is_remote()) {
            matches.extend(self.input.mentions.file_matches(root, query));
        }
        matches
    }

    /// Handle a key while the picker is open. `None` when it is closed
    /// or the key is not one it uses.
    pub(super) fn handle_mention_menu_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return None;
        }
        let selected = self.mention_matches().get(self.mention_cursor())?.clone();
        match key.code {
            KeyCode::Up => self.move_mention_cursor(-1),
            KeyCode::Down => self.move_mention_cursor(1),
            // Tab on a folder stays in the picker to go into it.
            KeyCode::Tab => self.insert_mention(&selected, !selected.is_dir),
            KeyCode::Enter => self.insert_mention(&selected, true),
            KeyCode::Esc => {
                self.input.mentions.dismissed = self
                    .input
                    .mentions
                    .query
                    .as_ref()
                    .map(|(start, _, _)| *start);
                self.input.mentions.query = None;
            }
            _ => return None,
        }
        Some(KeyResult::continue_running())
    }

    /// Move the picker's highlight `by` rows, from the last to the first
    /// and back round.
    fn move_mention_cursor(&mut self, by: isize) {
        let count = self.mention_matches().len();
        if count == 0 {
            return;
        }
        let at = self.mention_cursor();
        self.input.mentions.cursor = if by < 0 {
            at.checked_sub(by.unsigned_abs()).unwrap_or(count - 1)
        } else if at + by.unsigned_abs() >= count {
            0
        } else {
            at + by.unsigned_abs()
        };
    }

    /// Replace the mention word at the cursor with `candidate`'s token,
    /// followed by a blank when `finish` is set. A channel is remembered
    /// as picked for the draft.
    fn insert_mention(&mut self, candidate: &MentionCandidate, finish: bool) {
        let Some(word) = mention_at(&self.input.text, self.input.cursor_pos) else {
            return;
        };
        let (start, end) = (word.start, word.end);
        let mut text = candidate.token();
        let next_is_blank = self.input.text[end..].starts_with(char::is_whitespace);
        if finish && !next_is_blank {
            text.push(' ');
        }
        self.input.text.replace_range(start..end, &text);
        self.input.cursor_pos = start + text.len() + usize::from(finish && next_is_blank);
        if finish {
            self.input.mentions.query = None;
        }
        self.note_channel_pick(candidate);
    }
}

mod channels;
mod gitignore;
mod index;
mod pointer;
#[cfg(test)]
mod tests;
