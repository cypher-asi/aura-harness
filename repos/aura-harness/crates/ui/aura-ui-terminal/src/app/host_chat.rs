//! The chat's conversation drawn by the front end.
//!
//! With [`App::set_host_chat`] on, the chat panel still lays the
//! conversation out in the grid, so the wheel, jumps and the scrollbar
//! keep working on its rows, then leaves the body's cells blank and
//! skipped and publishes the conversation as a [`ChatDoc`] in a
//! [`HostedChat`] ([`App::chat_view`]). Menus, modals and notices are
//! still drawn over the body from the grid; [`App::chat_clip`] says which
//! of its cells none covers. The front end sends back what the pointer
//! and keys ask of the chat as [`ChatAction`]s, which go through the same
//! rules as the grid's clicks: only web and mail links open, and an
//! attached file is shown in its folder, never run.
//!
//! The input's text is handed over whenever the chat is hosted, with or
//! without a conversation on screen ([`App::hosted_input`]): an empty,
//! loading or welcome chat and the TERMINAL tab's prompt are typed in,
//! and composed by an input method, as a conversation's input is.

use super::flow::take_marks;
use super::{App, CopyKey, NotificationType, ToggleRow, ToggleTarget};
use crate::renderer::DocBuilder;
use crate::view::chat::{
    ChatAction, ChatAnchor, ChatDoc, ChatScrollRequest, Element, HostedChat, ThoughtRow, ToolRow,
};
use crate::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;

/// The chat as handed to the front end.
#[derive(Debug, Default)]
pub(crate) struct HostChat {
    /// Whether the front end draws the conversation
    pub(crate) on: bool,
    /// The blocks as built, kept from frame to frame
    builder: DocBuilder,
    /// What the last frame handed over, while the conversation showed
    view: Option<HostedChat>,
    /// The cells of the body nothing was drawn over
    clip: Vec<Rect>,
    /// The input's text, left for the front end to draw
    input: Option<crate::view::chat::HostedInput>,
    /// The ATTACHED strip's thumbnails, left for the front end to draw
    thumbs: Vec<crate::view::chat::PendingThumb>,
    /// The cells of the input's text and the strip's thumbnails nothing
    /// was drawn over
    input_clip: Vec<Rect>,
    /// Text an input method is composing at the cursor, wrapped with the
    /// input's text while it is handed over
    composing: Option<Composing>,
}

/// Where the grid laid the conversation out this frame, for
/// [`App::hand_over_chat`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandOver {
    /// The body's cells
    pub(crate) body: Rect,
    /// The text column inside it, right of the gutter
    pub(crate) text: Rect,
    /// Columns left of `text` kept for the senders' avatars
    pub(crate) gutter: u16,
    /// The chat row at the top of the body
    pub(crate) first: usize,
}

/// The rows under the conversation's last block, for
/// [`App::hand_over_chat`]: the working line and what follows it, and
/// those of them that open or fold something.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HandedTail<'a> {
    pub(crate) lines: &'a [Line<'static>],
    /// The row that opens or folds the running thought
    pub(crate) thought: Option<ThoughtRow>,
    /// The row that opens or folds the running tool call
    pub(crate) tool: Option<ToolRow>,
}

impl App {
    /// Leave the chat's conversation to the front end (see the module
    /// docs). Off by default.
    pub fn set_host_chat(&mut self, on: bool) {
        self.host.chat.on = on;
        if !on {
            self.host.chat.view = None;
            self.host.chat.clip.clear();
        }
    }

    /// Whether the front end draws the chat's conversation.
    #[must_use]
    pub const fn host_chat(&self) -> bool {
        self.host.chat.on
    }

    /// The conversation of the last frame, when the front end draws it
    /// and it was on screen.
    #[must_use]
    pub fn chat_view(&self) -> Option<&HostedChat> {
        self.host.chat.view.as_ref()
    }

    /// The cells of [`HostedChat::body`] to draw the conversation in:
    /// those no menu, modal or notice was drawn over.
    #[must_use]
    pub fn chat_clip(&self) -> &[Rect] {
        &self.host.chat.clip
    }

    /// Hand the conversation drawn at `place` to the front end: build
    /// its doc, note where it is scrolled to and leave its cells blank.
    /// `tail` is the rows under the last block.
    pub(crate) fn hand_over_chat(
        &mut self,
        buffer: &mut Buffer,
        place: HandOver,
        tail: HandedTail<'_>,
        theme: &Theme,
    ) {
        let doc = self.build_chat_doc(theme);
        let anchor = self
            .chat
            .chat_lines
            .block_at_row(place.first)
            .map(|(block, rows, of)| ChatAnchor { block, rows, of });
        blank(buffer, place.body);
        self.reprint_chat_scroll(buffer);
        self.set_prose_rows(Vec::new());
        self.host.chat.view = Some(HostedChat {
            doc,
            body: place.body,
            text: place.text,
            gutter: place.gutter,
            input: None,
            anchor,
            following: self.scroll_offset == 0,
            tail: tail.lines.to_vec(),
            thought: tail.thought,
            tool: tail.tool,
            flash: self.chat_flash_at(self.frame_now()),
            copied: self.copied_native_code(),
            copied_row: self.copied_native_row(theme),
        });
    }

    /// Forget the conversation handed over, before a frame draws it again.
    pub(crate) fn clear_hosted_chat(&mut self) {
        self.host.chat.view = None;
        self.host.chat.clip.clear();
        self.host.chat.input = None;
        self.host.chat.thumbs.clear();
        self.host.chat.input_clip.clear();
    }

    /// Once the frame is drawn: which cells of the hosted body and of the
    /// input nothing covers, and where the input box went. The input's
    /// are taken with no conversation on screen too: an empty, loading or
    /// welcome chat and the terminal hand their input over all the same.
    pub(crate) fn take_chat_marks(&mut self, buffer: &mut Buffer) {
        // The strip's thumbnails lie over the body: their cells go to the
        // input first, so the chat is not painted over them.
        let handed = (self.host.chat.input.iter().map(|input| input.text))
            .chain(self.host.chat.thumbs.iter().map(|thumb| thumb.cells));
        let clip = handed.flat_map(|area| take_marks(buffer, area)).collect();
        self.host.chat.input_clip = clip;
        let input = self.areas.input;
        let Some(view) = self.host.chat.view.as_mut() else {
            return;
        };
        view.input = input;
        let body = view.body;
        self.host.chat.clip = take_marks(buffer, body);
    }

    /// The chat as a doc, from the blocks the line cache laid out.
    fn build_chat_doc(&mut self, theme: &Theme) -> ChatDoc {
        let posts = self.channels.coordinator_posts(&self.active_agent_id);
        self.chat
            .chat_lines
            .chat_doc((&self.messages, posts), &mut self.host.chat.builder, theme)
    }

    /// Do what the front end asks of the chat. Returns whether anything
    /// happened.
    pub fn chat_action(&mut self, action: ChatAction) -> bool {
        let done = match action {
            ChatAction::OpenLink { block, link } => self.open_chat_link(block, link),
            ChatAction::CopyCode { block, element } => self.copy_chat_code(block, element),
            ChatAction::CopyRow { block, index } => self.copy_chat_row(block, index),
            ChatAction::ToggleGroup { block } => self.toggle_chat_block(block),
            ChatAction::ToggleRow { block, row } => self.toggle_chat_row(block, row),
            ChatAction::OpenAttachment { block, index } => self.open_attachment(block, index),
            ChatAction::OpenPlan { block } => self.open_plan_card(block),
            ChatAction::TogglePlan { block } => self.toggle_plan_card(block),
            ChatAction::ToggleThought { block } => self.toggle_running_thought(block),
            ChatAction::ToggleRunningTool { block } => self.toggle_running_tool(block),
            ChatAction::Scroll(request) => {
                self.scroll_chat(request);
                true
            }
        };
        if done {
            self.ticks.redraw = true;
        }
        done
    }

    /// The block `id` of the conversation handed over.
    fn hosted_block(&self, id: u64) -> Option<&crate::view::chat::ChatBlock> {
        let view = self.host.chat.view.as_ref()?;
        view.doc
            .blocks
            .iter()
            .find(|block| block.id == id)
            .map(AsRef::as_ref)
    }

    /// Copy `text`, selected in the chat the front end draws, after the
    /// next frame, as a selection of the grid's cells is copied: the
    /// clipboard gets it from [`App::take_copy_text`] and a notice says
    /// how many characters went.
    pub fn copy_chat_text(&mut self, text: String) {
        self.select.copy_pending_text = Some(text);
        self.select.copy_label = None;
        self.ticks.redraw = true;
    }

    fn open_chat_link(&mut self, block: u64, link: usize) -> bool {
        let Some(url) = self
            .hosted_block(block)
            .and_then(|b| b.links.get(link))
            .cloned()
        else {
            return false;
        };
        self.follow_link(&url);
        true
    }

    fn copy_chat_code(&mut self, block: u64, element: usize) -> bool {
        let code = self
            .hosted_block(block)
            .and_then(|b| match b.elements.get(element) {
                Some(Element::Code(code)) => Some(code.copy.to_string()),
                _ => None,
            });
        let Some(code) = code else {
            return false;
        };
        self.select.copy_pending_text = Some(code);
        self.select.copy_label = Some("the code".to_string());
        self.stamp_copied(CopyKey::NativeCode(block, element));
        true
    }

    /// Copy what copy button `index` in block `block`'s rows copies, as
    /// the grid's button there does, and show at once that it did. The
    /// row it is on never folds for it.
    fn copy_chat_row(&mut self, block: u64, index: usize) -> bool {
        let handed = self
            .hosted_block(block)
            .is_some_and(|b| index < b.copies.len());
        let hit = (self.chat.chat_lines.copies_of(block).get(index)).filter(|_| handed);
        let Some((text, what)) = hit.and_then(|hit| self.copy_text_of(&hit.text)) else {
            return false;
        };
        self.select.copy_pending_text = Some(text);
        self.select.copy_label = Some(what.to_string());
        self.stamp_copied(CopyKey::NativeRow(block, index));
        true
    }

    /// Open or close a group of steps, or one step, as its row does.
    fn toggle_chat_block(&mut self, id: u64) -> bool {
        let group = self
            .chat
            .toggle_rows
            .iter()
            .find_map(|row| match row.target {
                ToggleTarget::Group(group) if group == id => Some(row.open),
                _ => None,
            });
        if let Some(open) = group {
            self.chat.group_open.insert(id, !open);
            return true;
        }
        self.toggle_message(id)
    }

    /// Do what row `row` of block `block`'s rows does when clicked, as
    /// the terminal's row does, when the doc handed it over as one. A
    /// step opens or closes in place, as its block's first row always
    /// has in a hosted chat.
    fn toggle_chat_row(&mut self, block: u64, row: usize) -> bool {
        let handed = self
            .hosted_block(block)
            .is_some_and(|b| b.toggles.contains(&row));
        let toggle = (self.chat.chat_lines.toggle_in(block, row)).filter(|_| handed);
        match toggle {
            Some(ToggleRow {
                target: ToggleTarget::Step(id),
                ..
            }) => self.toggle_message(id),
            Some(toggle) => self.apply_toggle(toggle, false),
            None => false,
        }
    }

    /// Open message `id` when it is closed, else close it. Returns
    /// whether it changed.
    fn toggle_message(&mut self, id: u64) -> bool {
        let Some(message) = self.messages.iter_mut().find(|m| m.version().0 == id) else {
            return false;
        };
        let expanded = !message.is_expanded();
        message.set_expanded(expanded);
        message.is_expanded() == expanded
    }

    /// Open a sent attachment: an image in the viewer, a file shown in
    /// its folder by the system's file manager. A file is never opened
    /// itself, as it could run.
    fn open_attachment(&mut self, block: u64, index: usize) -> bool {
        let item = self
            .hosted_block(block)
            .and_then(|b| b.attachments().get(index))
            .cloned();
        let Some(item) = item else {
            return false;
        };
        if item.kind == crate::events::AttachmentKind::Image {
            let origin = super::images::GalleryOrigin::Sent {
                message: block,
                attachment: index,
            };
            if self.open_gallery_at(origin) {
                return true;
            }
        }
        let Some(folder) = item.local_path.as_deref().and_then(std::path::Path::parent) else {
            self.notifications.show(Some((
                format!("{} is not kept on this computer", item.name),
                NotificationType::Warning,
            )));
            return true;
        };
        self.reveal_folder(folder);
        true
    }

    /// Show `folder` in the system's file manager.
    fn reveal_folder(&mut self, folder: &std::path::Path) {
        if self.chat.hold_links {
            let shown = format!("folder:{}", folder.display());
            self.chat.opened_links.push(shown);
            return;
        }
        if let Err(error) = super::image_preview::open_with_system(folder) {
            self.notifications.show(Some((
                format!("Could not open {}: {error}", folder.display()),
                NotificationType::Error,
            )));
        }
    }

    fn scroll_chat(&mut self, request: ChatScrollRequest) {
        match request {
            ChatScrollRequest::Rows(rows) if rows >= 0 => self.scroll_up(rows.unsigned_abs()),
            ChatScrollRequest::Rows(rows) => self.scroll_down(rows.unsigned_abs()),
            ChatScrollRequest::PageUp => self.scroll_up(self.chat_page_rows()),
            ChatScrollRequest::PageDown => self.scroll_down(self.chat_page_rows()),
            ChatScrollRequest::Top => self.scroll_chat_to_top(),
            ChatScrollRequest::Bottom => self.scroll_chat_to_bottom(),
        }
    }
}

/// Leave `area`'s cells blank and marked skipped, so what is drawn over
/// them later is told apart ([`take_marks`]).
fn blank(buffer: &mut Buffer, area: Rect) {
    aura_ui_widgets::zui_look::cell_lines::host(buffer, area);
}

mod input;
pub(crate) use input::Composing;
#[cfg(test)]
mod composing_tests;
#[cfg(test)]
mod copy_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod states_tests;
#[cfg(test)]
mod tests;
