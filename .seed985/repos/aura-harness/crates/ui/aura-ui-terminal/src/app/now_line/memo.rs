//! Each drawn member's status line as last read from its chat, so a
//! frame reads a chat again only when something that can change the line
//! happened.
//!
//! Reading the line walks the chat back to its latest running step, all
//! of it while the agent thinks or writes: up to `MAX_MESSAGES` messages
//! per member per frame, 20 to 40 frames a second while anyone works. A
//! kept line goes when:
//!
//! - a command for that member arrives ([`changes_line`]), on screen or
//!   off: commands for the chat on screen also forget the agent on screen;
//! - its stamp no longer matches: the chat has another number of
//!   messages, or started or stopped streaming a reply, as a reply's
//!   first chunk does, or a chat let go of off screen does;
//! - a running tool's line can be shortened from now on, after
//!   `ASK_AFTER`;
//! - a frame doesn't draw the member.
//!
//! Streamed text, the bulk of what members send, changes none of these
//! after its first chunk, so it costs no read at all, and many commands
//! between two frames cost at most one read per member drawn.

use super::MemberLine;
use crate::events::UiCommand;
use std::collections::HashMap;
use std::time::Instant;

/// What a chat looked like when its line was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    /// How many messages it held
    pub messages: usize,
    /// Whether a reply was streaming into it
    pub writing: bool,
}

/// One member's line, kept.
struct Kept {
    stamp: Stamp,
    /// When the line goes stale with no command: a running tool's line
    /// that the title model may shorten from then on
    until: Option<Instant>,
    line: MemberLine,
}

/// The lines kept, by agent.
#[derive(Default)]
pub(super) struct Memo {
    kept: HashMap<String, Kept>,
}

impl Memo {
    /// `agent`'s line, when it was read from a chat stamped `stamp` and is
    /// still good at `now`.
    pub(super) fn get(&self, agent: &str, stamp: Stamp, now: Instant) -> Option<&MemberLine> {
        self.kept
            .get(agent)
            .filter(|kept| kept.stamp == stamp && kept.until.is_none_or(|until| now < until))
            .map(|kept| &kept.line)
    }

    /// Keep `line` as `agent`'s, read from a chat stamped `stamp`, until
    /// `until` at the latest.
    pub(super) fn keep(
        &mut self,
        agent: &str,
        stamp: Stamp,
        until: Option<Instant>,
        line: MemberLine,
    ) {
        let kept = Kept { stamp, until, line };
        match self.kept.get_mut(agent) {
            Some(slot) => *slot = kept,
            None => {
                self.kept.insert(agent.to_string(), kept);
            }
        }
    }

    /// Forget `agent`'s line.
    pub(super) fn forget(&mut self, agent: &str) {
        self.kept.remove(agent);
    }

    /// Keep only the lines of the agents `drawn` says.
    pub(super) fn retain(&mut self, drawn: impl Fn(&str) -> bool) {
        self.kept.retain(|agent, _| drawn(agent));
    }
}

/// Whether `command` for an agent's chat can change its status line by
/// itself. Text streaming into a reply or into the model's thinking
/// can't: the first chunk of a reply turns the row to `Writing`, which
/// the stamp notices, and thinking's first chunk adds a message.
pub(crate) const fn changes_line(command: &UiCommand) -> bool {
    !matches!(
        command,
        UiCommand::AppendText(_) | UiCommand::AppendThinking(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAMP: Stamp = Stamp {
        messages: 3,
        writing: false,
    };

    fn line(text: &str) -> MemberLine {
        MemberLine::fixed(text.to_string())
    }

    #[test]
    fn a_line_is_kept_while_its_stamp_matches() {
        let mut memo = Memo::default();
        let now = Instant::now();
        assert!(memo.get("a", STAMP, now).is_none());
        memo.keep("a", STAMP, None, line("Read a.rs"));
        assert_eq!(memo.get("a", STAMP, now), Some(&line("Read a.rs")));
        let cases = [
            Stamp {
                messages: 4,
                ..STAMP
            },
            Stamp {
                writing: true,
                ..STAMP
            },
        ];
        for stamp in cases {
            assert!(memo.get("a", stamp, now).is_none(), "{stamp:?}");
        }
        assert!(memo.get("b", STAMP, now).is_none(), "another agent's");
    }

    #[test]
    fn a_line_goes_when_forgotten_when_due_or_when_not_drawn() {
        let mut memo = Memo::default();
        let now = Instant::now();
        memo.keep("a", STAMP, Some(now), line("Ran tests"));
        assert!(memo.get("a", STAMP, now).is_none(), "due");

        memo.keep("a", STAMP, None, line("Ran tests"));
        memo.keep("b", STAMP, None, line("Thinking"));
        memo.forget("a");
        assert!(memo.get("a", STAMP, now).is_none());
        memo.retain(|agent| agent != "b");
        assert!(memo.get("b", STAMP, now).is_none());
    }

    #[test]
    fn streamed_text_leaves_a_line_alone() {
        let text = UiCommand::AppendText("more".into());
        let thinking = UiCommand::AppendThinking("more".into());
        assert!(!changes_line(&text));
        assert!(!changes_line(&thinking));
        assert!(changes_line(&UiCommand::StartStreaming));
        assert!(changes_line(&UiCommand::Complete));
    }
}
