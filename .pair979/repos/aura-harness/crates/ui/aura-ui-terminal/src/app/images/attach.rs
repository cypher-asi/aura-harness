//! Attaching to the message being typed: images pasted, files named by
//! path, and taking one off again.
//!
//! The `+` at the left of the input, Alt+A and a bare `/attach` ask the
//! frontend for files ([`App::take_attach_request`]): the desktop opens
//! the system's file picker, the terminal asks for a path on the input
//! line ([`App::ask_attach_path`]). `/attach <path>` attaches at once.

use super::paths::{media_type_of, read_picked, typed_path, PickedFile};
use super::{chip_caption, PendingAttachment, MAX_IMAGE_BYTES};
use crate::app::image_preview::ImagePreview;
use crate::app::{App, AppState, NotificationType};
use crate::events::{Attachment, AttachmentKind};
use crate::terminal::KeyResult;
use aura_core_types::attachments::{check_limits, format_size, AttachmentSize};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use std::path::{Path, PathBuf};

/// What the input says while it asks for a path.
pub const ATTACH_PROMPT: &str = "Attach file: ";

/// The draft the attach prompt set aside, to put back when it ends.
#[derive(Debug, Clone)]
pub(crate) struct AttachDraft {
    text: String,
    cursor: usize,
    state: AppState,
}

impl App {
    /// Attach image `bytes` to the message being typed and put its chip
    /// at the cursor.
    ///
    /// # Errors
    /// Returns why the image was refused: not a PNG, JPEG, GIF or WebP,
    /// too large, or one too many.
    pub fn attach_image(&mut self, bytes: &[u8]) -> Result<(), String> {
        let media_type =
            media_type_of(bytes).ok_or("Only PNG, JPEG, GIF and WebP images can be attached")?;
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "Image is {}; the limit is {}",
                format_size(bytes.len() as u64),
                format_size(MAX_IMAGE_BYTES as u64)
            ));
        }
        let extension = media_type.trim_start_matches("image/");
        let label = self.next_label(AttachmentKind::Image);
        self.attach_picked(PickedFile {
            name: format!("image-{label}.{extension}"),
            kind: AttachmentKind::Image,
            media_type: media_type.to_string(),
            data: bytes.to_vec(),
        })
    }

    /// Attach the file at `path`: an image when it is one the model takes,
    /// else a file.
    ///
    /// # Errors
    /// Why it was refused: unreadable, not a file, or over a limit.
    pub fn attach_path(&mut self, path: &Path) -> Result<(), String> {
        self.attach_picked(read_picked(path)?)
    }

    /// Attach each of `paths`, saying how it went. Returns how many were
    /// attached.
    pub fn attach_paths(&mut self, paths: &[PathBuf]) -> usize {
        let mut attached = 0;
        let mut problems = Vec::new();
        for path in paths {
            match self.attach_path(path) {
                Ok(()) => attached += 1,
                Err(problem) => problems.push(problem),
            }
        }
        self.ticks.redraw = true;
        let notice = match problems.first() {
            Some(problem) => (problem.clone(), NotificationType::Warning),
            None if attached == 1 => ("Attached 1 file".to_string(), NotificationType::Success),
            None => (
                format!("Attached {attached} files"),
                NotificationType::Success,
            ),
        };
        self.notifications.show(Some(notice));
        attached
    }

    /// Put `picked` in the input under its chip, if the message's
    /// attachments stay within the limits with it.
    fn attach_picked(&mut self, picked: PickedFile) -> Result<(), String> {
        self.prune_images();
        self.check_limits_with(&picked)?;
        let label = self.next_label(picked.kind);
        let preview = (picked.kind == AttachmentKind::Image)
            .then(|| ImagePreview::new(picked.data.clone(), &picked.media_type));
        let attachment = Attachment {
            kind: picked.kind,
            name: picked.name,
            media_type: picked.media_type,
            data: picked.data.into(),
            label,
        };
        let chip = attachment.chip();
        self.input.images.push(PendingAttachment {
            label,
            attachment,
            preview,
        });
        self.insert_chip(&chip);
        Ok(())
    }

    /// Whether the attachments in the input and `picked` pass the limits.
    fn check_limits_with(&self, picked: &PickedFile) -> Result<(), String> {
        let mut sizes: Vec<AttachmentSize<'_>> = self
            .input
            .images
            .iter()
            .map(|p| AttachmentSize {
                kind: p.attachment.kind,
                name: &p.attachment.name,
                bytes: p.attachment.bytes() as u64,
            })
            .collect();
        sizes.push(AttachmentSize {
            kind: picked.kind,
            name: &picked.name,
            bytes: picked.data.len() as u64,
        });
        check_limits(&sizes).map_err(|e| e.to_string())
    }

    /// The next free chip number for `kind`: after the attachments in
    /// the input and those a queued message being edited carries.
    fn next_label(&self, kind: AttachmentKind) -> usize {
        let waiting = (self.input.images.iter())
            .filter(|p| p.attachment.kind == kind)
            .map(|p| p.label);
        let kept = (self.kept_attachments().iter())
            .filter(|kept| kept.kind == kind)
            .map(|kept| kept.label);
        waiting.chain(kept).max().unwrap_or(0) + 1
    }

    /// Take attachment `label` of `kind` off the message: every token of
    /// it leaves the input, each with the blank after it. Returns whether
    /// there was one.
    pub fn remove_attachment(&mut self, kind: AttachmentKind, label: usize) -> bool {
        let chip = kind.chip(label);
        let mut removed = false;
        while let Some(at) = self.input.text.find(&chip) {
            let mut end = at + chip.len();
            if self.input.text[end..].starts_with(' ') {
                end += 1;
            }
            self.input.text.replace_range(at..end, "");
            if self.input.cursor_pos > at {
                self.input.cursor_pos = self.input.cursor_pos.saturating_sub(end - at).max(at);
            }
            removed = true;
        }
        if !removed {
            return false;
        }
        self.input.cursor_pos = self.input.cursor_pos.min(self.input.text.len());
        self.input.selection = None;
        self.prune_images();
        self.ticks.redraw = true;
        true
    }

    /// The captions of the attachments waiting in the input that have no
    /// thumbnail, with their kind and number, for the ATTACHED strip:
    /// those a queued message being edited carries first.
    #[must_use]
    pub(crate) fn pending_file_chips(&self) -> Vec<(AttachmentKind, usize, String)> {
        let kept = (self.kept_attachments().iter())
            .filter(|kept| kept.preview.is_none())
            .map(|kept| (kept.kind, kept.label, kept.caption.clone()));
        let waiting = (self.input.images.iter())
            .filter(|p| p.preview.is_none() && self.input.text.contains(&p.chip()))
            .map(|p| (p.attachment.kind, p.label, chip_caption(&p.attachment)));
        kept.chain(waiting).collect()
    }

    /// Record where the ATTACHED strip drew its remove buttons this frame.
    pub(crate) fn set_pending_remove_areas(
        &mut self,
        areas: Vec<(ratatui::layout::Rect, AttachmentKind, usize)>,
    ) {
        self.chat.pending_remove_areas = areas;
    }

    /// Take off the attachment whose remove button is at a screen cell.
    /// Returns whether there was one.
    pub(in crate::app) fn remove_attachment_at(&mut self, column: u16, row: u16) -> bool {
        let hit = self
            .chat
            .pending_remove_areas
            .iter()
            .find(|(area, _, _)| crate::app::contains(Some(*area), column, row))
            .map(|&(_, kind, label)| (kind, label));
        hit.is_some_and(|(kind, label)| self.remove_attachment(kind, label))
    }

    /// A left press on the input's `+` asks for files to attach. Returns
    /// whether the press was on it.
    pub(in crate::app) fn click_attach_button(&mut self, mouse: MouseEvent) -> bool {
        let pressed = mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && crate::app::contains(self.areas.input_attach, mouse.column, mouse.row);
        if !pressed {
            return false;
        }
        self.request_attach();
        self.clear_selection();
        self.hover = None;
        true
    }

    /// Ask the frontend for files to attach (the `+`, Alt+A, `/attach`).
    pub fn request_attach(&mut self) {
        self.input.attach_requested = true;
        self.ticks.redraw = true;
    }

    /// Whether files to attach were asked for, once. The desktop answers
    /// with its file picker, the terminal with [`Self::ask_attach_path`].
    pub fn take_attach_request(&mut self) -> bool {
        std::mem::take(&mut self.input.attach_requested)
    }

    /// The frontend's file picker failed, for `why`: say so, and ask for
    /// a path on the input line instead, as the terminal does.
    pub fn attach_picker_failed(&mut self, why: &str) {
        let notice = format!("The file picker didn't open ({why}); type the file's path");
        self.notifications
            .show(Some((notice, NotificationType::Warning)));
        self.ask_attach_path();
    }

    /// Ask for a path on the input line, setting the draft aside until
    /// it is answered.
    pub fn ask_attach_path(&mut self) {
        if !matches!(self.chat_state, AppState::Idle | AppState::Processing) {
            return;
        }
        self.input.attach_draft = Some(AttachDraft {
            text: std::mem::take(&mut self.input.text),
            cursor: self.input.cursor_pos,
            state: self.chat_state,
        });
        self.input.cursor_pos = 0;
        self.chat_state = AppState::AttachPath;
        self.ticks.redraw = true;
    }

    /// A key while the input asks for a path: Enter attaches the file,
    /// Esc gives up.
    pub(in crate::app) fn handle_attach_path_key(&mut self, key: KeyEvent) -> KeyResult {
        match key.code {
            KeyCode::Esc => self.end_attach_path(),
            KeyCode::Enter => {
                let answer = std::mem::take(&mut self.input.text);
                self.end_attach_path();
                if let Some(path) = typed_path(&answer) {
                    self.attach_paths(&[path]);
                }
            }
            _ => {
                self.edit_input(key);
            }
        }
        KeyResult::continue_running()
    }

    /// Put the draft back as it was before the attach prompt.
    fn end_attach_path(&mut self) {
        let draft = self.input.attach_draft.take();
        let draft = draft.unwrap_or(AttachDraft {
            text: String::new(),
            cursor: 0,
            state: AppState::Idle,
        });
        self.input.text = draft.text;
        self.input.cursor_pos = draft.cursor.min(self.input.text.len());
        self.chat_state = draft.state;
    }

    /// `/attach [path]`: attach `path`, or ask for files.
    pub(in crate::app) fn attach_command(&mut self, cmd: &str, arg: &str) -> bool {
        if cmd != "attach" {
            return false;
        }
        match typed_path(arg) {
            Some(path) => {
                self.attach_paths(&[path]);
            }
            None => self.request_attach(),
        }
        true
    }
}
