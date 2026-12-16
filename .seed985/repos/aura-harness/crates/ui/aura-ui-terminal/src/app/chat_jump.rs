//! Jumping the chat to one of its blocks and flashing it, as the HISTORY
//! tab of a channel does for a message the user sent.
//!
//! A jump is asked for by the block's key ([`App::request_chat_jump`]).
//! The next frame that has the block laid out scrolls the chat so it
//! starts a row below the top, as far back as it is, and flashes it in
//! the accent for [`JUMP_FLASH`] ([`App::land_chat_jump`]). Asking for a
//! jump again drops a flash still running, so a repeat click flashes the
//! block afresh. A jump whose block isn't in the chat (still loading)
//! waits up to [`JUMP_WAIT`], then is dropped.
//!
//! A message the user typed to a channel's coordinator is asked for by
//! its text's key and when it was sent ([`App::request_chat_jump_to_typed`]):
//! its block's key is its message's id, known only once the channel's
//! chat is on screen with it, which going back from a member's chat may
//! take a moment to load.
//!
//! Its times are the frame clock's: a jump is asked at the input's time
//! ([`App::input_now`]), lands and starts its flash at the time of the
//! frame that drew it ([`App::frame_now`]), and frames draw the flash as
//! of their own time. Without a held clock these are the system clock at
//! those moments; a test that holds it sees no time pass but what it
//! moves the clock by.

use super::{App, ChatTab};
use crate::design::JUMP_FLASH;
use crate::view::chat::ChatFlash;
use std::time::{Duration, Instant};

/// How long a jump waits for its block to be in the chat.
pub(crate) const JUMP_WAIT: Duration = Duration::from_secs(3);

/// A jump to a message the user typed, waiting for its block: its text's
/// key, when it was sent, the chat it is in, and when it was asked.
#[derive(Debug, Clone)]
struct TypedJump {
    key: u64,
    at_ms: u64,
    /// The member whose own chat holds it; `None` for the channel's chat
    member: Option<String>,
    asked: Instant,
}

/// Where a jump is.
#[derive(Debug, Default, Clone)]
pub(crate) struct ChatJump {
    /// The block to jump to, and when that was asked
    pending: Option<(u64, Instant)>,
    /// The block jumped to, and when it was reached
    flash: Option<ChatFlash>,
    /// A typed message to jump to once its block is known
    typed: Option<TypedJump>,
}

impl App {
    /// Jump the chat to the block keyed `key` on the next frame that has
    /// it, putting the chat tab on screen.
    pub(crate) fn request_chat_jump(&mut self, key: u64) {
        if self.chat_tab() != ChatTab::Chat {
            self.show_chat_tab(ChatTab::Chat);
        }
        self.chat.jump.typed = None;
        self.chat.jump.flash = None;
        self.chat.jump.pending = Some((key, self.input_now()));
        self.request_redraw();
    }

    /// Jump the chat to the message the user typed to the channel's
    /// coordinator keyed `key`, sent at `at_ms`, once the channel's chat
    /// shows it, putting the chat tab on screen.
    pub(crate) fn request_chat_jump_to_typed(&mut self, key: u64, at_ms: u64) {
        self.request_typed_jump(key, at_ms, None);
    }

    /// Jump the chat to the message keyed `key`, sent at `at_ms`, in the
    /// own chat of channel member `member`, once that chat is on screen
    /// and shows it: a `/plan` request in its planner's chat.
    pub(crate) fn request_chat_jump_in_member(&mut self, member: &str, key: u64, at_ms: u64) {
        self.request_typed_jump(key, at_ms, Some(member.to_string()));
    }

    fn request_typed_jump(&mut self, key: u64, at_ms: u64, member: Option<String>) {
        if self.chat_tab() != ChatTab::Chat {
            self.show_chat_tab(ChatTab::Chat);
        }
        self.chat.jump.pending = None;
        self.chat.jump.flash = None;
        self.chat.jump.typed = Some(TypedJump {
            key,
            at_ms,
            member,
            asked: self.input_now(),
        });
        self.request_redraw();
    }

    /// Turn a jump to a typed message into one to its block once the
    /// chat holds it, dropping one that waited too long.
    fn resolve_typed_jump(&mut self) {
        let Some(jump) = self.chat.jump.typed.as_ref() else {
            return;
        };
        let asked = jump.asked;
        let found = self.typed_message_block(jump.key, jump.at_ms, jump.member.as_deref());
        if self.next_frame_time().saturating_duration_since(asked) > JUMP_WAIT {
            self.chat.jump.typed = None;
        } else if let Some(block) = found {
            self.chat.jump.typed = None;
            self.chat.jump.pending = Some((block, asked));
        }
    }

    /// The block a jump waits for, dropping one that waited too long.
    pub(crate) fn pending_chat_jump(&mut self) -> Option<u64> {
        self.resolve_typed_jump();
        let (key, asked) = self.chat.jump.pending?;
        if self.next_frame_time().saturating_duration_since(asked) > JUMP_WAIT {
            self.chat.jump.pending = None;
            return None;
        }
        Some(key)
    }

    /// The jump to block `key` found it at `row` of a chat `total` rows
    /// long shown `visible` at a time: scroll it to a row below the top
    /// and light it.
    pub(crate) fn land_chat_jump(
        &mut self,
        key: u64,
        row: usize,
        (total, visible): (usize, usize),
    ) {
        let bottom_start = total.saturating_sub(visible);
        self.scroll_offset = bottom_start.saturating_sub(row.saturating_sub(1));
        // The chat's length as of this offset, so the next fit keeps it.
        self.chat.line_count = total;
        self.chat.jump.pending = None;
        self.chat.jump.flash = Some(ChatFlash {
            block: key,
            started: self.frame_now(),
        });
    }

    /// The block flashing after a jump, while it is, as of the next
    /// frame's time ([`Self::next_frame_time`]); a frame being drawn
    /// asks [`Self::chat_flash_at`] its own time ([`Self::frame_now`]).
    #[must_use]
    pub(crate) fn chat_flash(&self) -> Option<ChatFlash> {
        self.chat_flash_at(self.next_frame_time())
    }

    /// The block flashing after a jump at `now`, while it is.
    #[must_use]
    pub(crate) fn chat_flash_at(&self, now: Instant) -> Option<ChatFlash> {
        self.chat
            .jump
            .flash
            .filter(|flash| now.saturating_duration_since(flash.started) < JUMP_FLASH)
    }

    /// Start the flash of a landed jump `ago` earlier, for tests that
    /// age it.
    #[doc(hidden)]
    pub fn age_chat_flash(&mut self, ago: Duration) {
        if let Some(flash) = self.chat.jump.flash.as_mut() {
            flash.started = flash.started.checked_sub(ago).unwrap_or(flash.started);
        }
    }

    /// Whether a jump waits or a block is lit: the chat redraws each tick.
    #[must_use]
    pub(crate) fn chat_jumping(&self) -> bool {
        self.chat.jump.pending.is_some()
            || self.chat.jump.typed.is_some()
            || self.chat_flash().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ago(by: Duration) -> Instant {
        Instant::now().checked_sub(by).unwrap()
    }

    #[test]
    fn a_landed_jump_flashes_its_block_until_jump_flash_ends() {
        let mut app = App::new();
        app.request_chat_jump(7);
        assert_eq!(app.pending_chat_jump(), Some(7));
        app.land_chat_jump(7, 40, (100, 20));
        // 40 rows down a 100-row chat: 59 rows up from the end, one row
        // above the block.
        assert_eq!(app.scroll_offset, 41);
        assert_eq!(app.pending_chat_jump(), None);
        let flash = app.chat_flash().expect("lit");
        assert_eq!(flash.block, 7);
        let start = flash.started;
        assert!((flash.strength(start) - 1.0).abs() < f32::EPSILON);
        assert!(app.chat_jumping(), "the chat redraws while lit");
        assert!(app.chat_flash_at(start + JUMP_FLASH / 2).is_some());
        assert_eq!(app.chat_flash_at(start + JUMP_FLASH), None);
        app.age_chat_flash(JUMP_FLASH);
        assert_eq!(app.chat_flash(), None);
        assert!(!app.chat_jumping(), "it clears on its own");
    }

    #[test]
    fn a_repeat_jump_to_the_same_block_flashes_it_afresh() {
        let mut app = App::new();
        app.request_chat_jump(7);
        app.land_chat_jump(7, 40, (100, 20));
        app.age_chat_flash(JUMP_FLASH * 3 / 4);
        let now = Instant::now();
        let fading = app.chat_flash_at(now).expect("still lit");
        assert!(fading.strength(now) < 1.0, "fading part way");

        app.request_chat_jump(7);
        assert_eq!(app.chat_flash(), None, "the old flash is dropped");
        app.land_chat_jump(7, 40, (100, 20));
        let again = app.chat_flash().expect("lit again");
        assert_eq!(again.block, 7);
        assert!((again.strength(again.started) - 1.0).abs() < f32::EPSILON);
        assert!(again.started > fading.started);
    }

    #[test]
    fn a_jump_whose_block_never_shows_is_dropped() {
        let mut app = App::new();
        app.request_chat_jump(9);
        app.chat.jump.pending = Some((9, ago(JUMP_WAIT + Duration::from_millis(1))));
        assert_eq!(app.pending_chat_jump(), None);
        assert!(!app.chat_jumping());
    }

    #[test]
    fn a_block_at_the_top_lands_at_the_top() {
        let mut app = App::new();
        app.land_chat_jump(1, 0, (100, 20));
        assert_eq!(app.scroll_offset, 80);
    }
}
