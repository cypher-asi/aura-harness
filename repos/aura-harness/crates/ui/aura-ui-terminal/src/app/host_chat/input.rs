//! The input box's text and the ATTACHED strip's thumbnails, handed to
//! a front end that draws them itself while it hosts the chat (phase 9
//! of `docs/desktop-native-chat.md`). The App keeps laying them out in
//! cells, so wrapping, the box's height, the buttons, hover and every
//! attachment rule stay its own.

use super::super::App;
use crate::view::chat::{HostedInput, PendingThumb};
use ratatui::layout::Rect;

impl App {
    /// The input's text as last drawn, while the front end hosts the
    /// chat and the input box showed.
    #[must_use]
    pub fn hosted_input(&self) -> Option<&HostedInput> {
        self.host.chat.input.as_ref()
    }

    /// The ATTACHED strip's thumbnails as last drawn, while the front end
    /// hosts the chat.
    #[must_use]
    pub fn pending_thumbs(&self) -> &[PendingThumb] {
        &self.host.chat.thumbs
    }

    /// The cells of [`Self::hosted_input`]'s text and of
    /// [`Self::pending_thumbs`] to draw in: those no menu or modal was
    /// drawn over.
    #[must_use]
    pub fn input_clip(&self) -> &[Rect] {
        &self.host.chat.input_clip
    }

    pub(crate) fn set_hosted_input(&mut self, input: Option<HostedInput>) {
        self.host.chat.input = input;
    }

    pub(crate) fn set_pending_thumbs(&mut self, thumbs: Vec<PendingThumb>) {
        self.host.chat.thumbs = thumbs;
    }

    /// Put the input's cursor before character `chars` of what is typed,
    /// as a click on the text the front end drew asks.
    pub fn set_input_cursor(&mut self, chars: usize) {
        let text = &self.input.text;
        let byte = text
            .char_indices()
            .nth(chars)
            .map_or(text.len(), |(at, _)| at);
        if self.input.cursor_pos != byte {
            self.input.cursor_pos = byte;
            self.ticks.redraw = true;
        }
    }
}
