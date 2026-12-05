//! Where images were drawn this frame, and the placements the Kitty
//! graphics layer puts over them.

use super::super::{App, Dialog, ImageHit, ModalKind};
use super::ImagePreview;
use crate::graphics::PlacementSlot;
use ratatui::layout::Rect;
use std::sync::Arc;

/// One image placement: its slot, where it goes, and what it shows.
type Placement = (PlacementSlot, Rect, Arc<ImagePreview>);

impl App {
    /// Record where the chat drew image thumbnails this frame.
    pub(crate) fn set_chat_images(&mut self, hits: Vec<ImageHit>) {
        self.chat.image_hits = hits;
    }

    /// Record where the thumbnails above the input were drawn this frame.
    pub(crate) fn set_pending_image_areas(&mut self, areas: Vec<(Rect, usize)>) {
        self.chat.pending_image_areas = areas;
    }

    /// The ATTACHED strip's box over the bottom of the chat, borders
    /// included, as the last frame drew it; `None` when it was not drawn.
    /// Its bottom row is the border under the chat it sits on, the input
    /// box's rule. A front end slides it up as it comes and down as it
    /// goes.
    #[must_use]
    pub const fn attached_strip(&self) -> Option<Rect> {
        self.chat.attached_strip
    }

    /// Record where the ATTACHED strip was drawn this frame.
    pub(crate) fn set_attached_strip(&mut self, strip: Option<Rect>) {
        self.chat.attached_strip = strip;
    }

    /// All image placements visible this frame, for the Kitty graphics
    /// protocol layer.
    ///
    /// Returns `(slot, rect, preview)` for:
    /// - chat thumbnails whose tile row is currently scrolled into view,
    /// - pending-input thumbnails,
    /// - or, while the image viewer is on top, its image alone.
    ///
    /// Images whose `graphics_png` is `None` (decode failed) are excluded;
    /// the caller should skip them or they would produce a no-op.
    ///
    /// A thumbnail's rect covers its picture only: not the caption under
    /// it, nor the extra width a long caption gives its tile, since the
    /// terminal stretches the image over the whole rect.
    ///
    /// Only the viewer's image while it is on top, and none while another
    /// modal is: the terminal draws images over the text, so they would
    /// show through the backdrop.
    pub(crate) fn visible_image_placements(&self) -> Vec<Placement> {
        match self.modal() {
            Some(ModalKind::Dialog(Dialog::Image)) => {
                return self.viewer_placement().into_iter().collect();
            }
            Some(_) => return Vec::new(),
            None => {}
        }
        let mut out = self.chat_thumbnail_placements();
        out.extend(self.pending_thumbnail_placements());
        out
    }

    /// Chat thumbnails, clipped to the visible scroll window.
    fn chat_thumbnail_placements(&self) -> Vec<Placement> {
        let mut out = Vec::new();
        let Some(area) = self.areas.chat_text else {
            return out;
        };
        let first = self.chat.first_line;
        let last = first + usize::from(area.height);
        for hit in &self.chat.image_hits {
            let Some(preview) = self
                .messages
                .iter()
                .find(|m| m.version().0 == hit.message)
                .and_then(|m| m.images().get(hit.index))
                .filter(|p| p.graphics_png().is_some())
                .map(Arc::clone)
            else {
                continue;
            };
            // Clip the picture's rows to the visible scroll window.
            let top = hit.line.max(first);
            let bottom = (hit.line + preview.thumbnail().len()).min(last);
            if bottom <= top {
                continue;
            }
            let rect = Rect {
                x: area.x.saturating_add(hit.x),
                y: area
                    .y
                    .saturating_add(u16::try_from(top - first).unwrap_or(u16::MAX)),
                width: preview.thumbnail_width().min(hit.width),
                height: u16::try_from(bottom - top).unwrap_or(u16::MAX),
            };
            out.push((PlacementSlot::ChatThumbnail, rect, preview));
        }
        out
    }

    /// Thumbnails of the images waiting in the input.
    fn pending_thumbnail_placements(&self) -> Vec<Placement> {
        let mut out = Vec::new();
        for &(tile, label) in &self.chat.pending_image_areas {
            let Some(preview) = self
                .input
                .images
                .iter()
                .find(|p| p.is_image() && p.label == label)
                .and_then(|p| p.preview.clone())
                .filter(|p| p.graphics_png().is_some())
            else {
                continue;
            };
            let rect = Rect {
                width: tile.width.min(preview.thumbnail_width()),
                height: tile
                    .height
                    .min(u16::try_from(preview.thumbnail().len()).unwrap_or(u16::MAX)),
                ..tile
            };
            if !rect.is_empty() {
                out.push((PlacementSlot::PendingThumbnail, rect, preview));
            }
        }
        out
    }

    /// The image of the viewer, where the terminal drew it last frame.
    fn viewer_placement(&self) -> Option<Placement> {
        let gallery = self.gallery()?;
        let rect = gallery.drawn.filter(|rect| !rect.is_empty())?;
        let preview = gallery
            .decoded_preview()
            .filter(|p| p.graphics_png().is_some())?;
        Some((PlacementSlot::Detail, rect, Arc::clone(preview)))
    }
}
