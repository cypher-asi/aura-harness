//! The image viewer: a modal over the whole screen showing one image of
//! the chat at a time, as large as the modal allows, with the chat's
//! other images a Left or Right away.
//!
//! ## Gallery
//!
//! The gallery is the images of the conversation on screen, in message
//! order then attachment order, followed by the images waiting in the
//! input in chip order. It is taken when the viewer opens, at the image
//! clicked; one that arrives while it is open joins the next time.
//!
//! ## Ends
//!
//! The arrows stop at the first and the last image rather than wrapping:
//! a wrap would jump from the newest image to the oldest without a cue.
//! The arrow of an end shows disabled.
//!
//! ## Quality
//!
//! Each image is read from its best copy ([`ImageSource`]): the app's
//! original, then the bytes in memory. The terminal decodes it into cells
//! (or Kitty pixels); with the chat hosted the App decodes nothing and
//! hands the image over ([`App::hosted_image`]).

use super::super::image_preview::{ImagePreview, ImageView, VIEW_SIDE};
use super::super::{contains, App, Dialog, NotificationType};
use crate::events::{AttachmentKind, AttachmentView, UploadState};
use crate::view::chat::{GalleryImage, HostedImage, ImageSource};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use std::hash::{Hash, Hasher};

/// Where an image of the gallery comes from, to open the viewer at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum GalleryOrigin {
    /// Attachment `attachment` of the sent message whose id is `message`
    Sent { message: u64, attachment: usize },
    /// The image under chip `label` in the input
    Pending { label: usize },
}

/// A button of the viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewerButton {
    Close,
    Previous,
    Next,
}

/// Where the viewer's buttons were drawn last frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ViewerButtons {
    pub(crate) close: Option<Rect>,
    pub(crate) previous: Option<Rect>,
    pub(crate) next: Option<Rect>,
}

impl ViewerButtons {
    /// The button at a screen cell.
    fn at(&self, column: u16, row: u16) -> Option<ViewerButton> {
        [
            (self.close, ViewerButton::Close),
            (self.previous, ViewerButton::Previous),
            (self.next, ViewerButton::Next),
        ]
        .into_iter()
        .find(|(area, _)| contains(*area, column, row))
        .map(|(_, button)| button)
    }
}

/// The viewer's gallery and where it is in it.
#[derive(Debug, Default)]
pub(crate) struct Gallery {
    images: Vec<(GalleryOrigin, GalleryImage)>,
    at: usize,
    /// The image shown, decoded for the terminal, by its place
    decoded: Option<(usize, ImageView)>,
    /// The button under the pointer
    pub(crate) hover: Option<ViewerButton>,
    pub(crate) buttons: ViewerButtons,
    /// Where the terminal drew the image last frame, for Kitty
    pub(crate) drawn: Option<Rect>,
    /// What the last frame handed to a front end that draws the image
    pub(crate) hosted: Option<HostedImage>,
}

impl Gallery {
    /// The image shown.
    pub(crate) fn current(&self) -> Option<&GalleryImage> {
        self.images.get(self.at).map(|(_, image)| image)
    }

    /// Where it is: the image shown, from 0, and how many there are.
    pub(crate) const fn position(&self) -> (usize, usize) {
        (self.at, self.images.len())
    }

    /// Whether there is an image before the one shown.
    pub(crate) const fn has_previous(&self) -> bool {
        self.at > 0
    }

    /// Whether there is an image after the one shown.
    pub(crate) const fn has_next(&self) -> bool {
        self.at + 1 < self.images.len()
    }

    /// Show image `at`, kept inside the gallery. Whether it moved.
    fn show(&mut self, at: usize) -> bool {
        let at = at.min(self.images.len().saturating_sub(1));
        let moved = at != self.at;
        self.at = at;
        moved
    }

    /// The image shown, decoded for the terminal, read the first time it
    /// is drawn.
    pub(crate) fn decoded(&mut self) -> Option<&mut ImageView> {
        let at = self.at;
        if self.decoded.as_ref().is_none_or(|(of, _)| *of != at) {
            let image = self.current()?;
            let bytes = image.source.read()?;
            let preview = ImagePreview::with_side(bytes.to_vec(), &image.media_type, VIEW_SIDE);
            self.decoded = Some((at, ImageView::new(preview, image.name.clone())));
        }
        self.decoded.as_mut().map(|(_, view)| view)
    }

    /// The decoded image shown, as last drawn, for Kitty.
    pub(crate) fn decoded_preview(&self) -> Option<&std::sync::Arc<ImagePreview>> {
        match &self.decoded {
            Some((of, view)) if *of == self.at => Some(&view.preview),
            _ => None,
        }
    }
}

/// An id for the image from `origin` named `name`, the same each time
/// the gallery is taken.
fn image_id(origin: GalleryOrigin, name: &str, view: Option<&AttachmentView>) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    origin.hash(&mut hasher);
    name.hash(&mut hasher);
    view.and_then(|view| view.upload_id.as_ref())
        .map(aura_core_types::attachments::UploadId::as_str)
        .hash(&mut hasher);
    hasher.finish()
}

/// Whether `view`, a sent attachment, is an image the viewer can show:
/// one with a copy to read that did not fail to store.
fn viewable(view: &AttachmentView) -> bool {
    view.kind == AttachmentKind::Image
        && (view.local_path.is_some() || view.preview.is_some())
        && !matches!(view.state, UploadState::Failed(_))
}

impl App {
    /// The images the viewer goes through, in order: the conversation's,
    /// then the input's.
    fn gallery_images(&self) -> Vec<(GalleryOrigin, GalleryImage)> {
        let mut images = Vec::new();
        for message in &self.messages {
            let id = message.version().0;
            for (attachment, view) in message.attachments().iter().enumerate() {
                if !viewable(view) {
                    continue;
                }
                let origin = GalleryOrigin::Sent {
                    message: id,
                    attachment,
                };
                images.push((
                    origin,
                    GalleryImage {
                        id: image_id(origin, &view.name, Some(view)),
                        name: view.name.clone(),
                        media_type: view.media_type.clone(),
                        bytes: view.bytes,
                        source: ImageSource {
                            path: view.local_path.clone(),
                            bytes: view.preview.clone(),
                        },
                    },
                ));
            }
        }
        images.extend(self.pending_gallery_images());
        images
    }

    /// The images waiting in the input whose chip is still there, in
    /// chip order.
    fn pending_gallery_images(&self) -> Vec<(GalleryOrigin, GalleryImage)> {
        let mut pending: Vec<_> = (self.input.images.iter())
            .filter(|p| p.is_image() && self.input.text.contains(&p.chip()))
            .collect();
        pending.sort_by_key(|p| p.label);
        pending
            .into_iter()
            .map(|p| {
                let origin = GalleryOrigin::Pending { label: p.label };
                let attachment = &p.attachment;
                let image = GalleryImage {
                    id: image_id(origin, &attachment.name, None),
                    name: attachment.name.clone(),
                    media_type: attachment.media_type.clone(),
                    bytes: attachment.bytes() as u64,
                    source: ImageSource {
                        path: None,
                        bytes: Some(std::sync::Arc::clone(&attachment.data)),
                    },
                };
                (origin, image)
            })
            .collect()
    }

    /// Open the viewer at the image from `origin`. Whether it is one the
    /// viewer can show.
    pub(crate) fn open_gallery_at(&mut self, origin: GalleryOrigin) -> bool {
        let images = self.gallery_images();
        let Some(at) = images.iter().position(|(from, _)| *from == origin) else {
            return false;
        };
        self.open_dialog(Dialog::Image);
        self.modals.gallery = Some(Gallery {
            images,
            at,
            ..Gallery::default()
        });
        self.ticks.redraw = true;
        true
    }

    /// The attachment of the sent message `message` that is its image
    /// number `image` among those it shows as thumbnails.
    pub(crate) fn sent_image_origin(&self, message: u64, image: usize) -> Option<GalleryOrigin> {
        let sent = self.messages.iter().find(|m| m.version().0 == message)?;
        let attachment = (sent.attachments().iter().enumerate())
            .filter(|(_, view)| view.kind == AttachmentKind::Image && view.preview.is_some())
            .nth(image)?
            .0;
        Some(GalleryOrigin::Sent {
            message,
            attachment,
        })
    }

    /// The viewer's gallery, while it is open.
    pub(crate) const fn gallery(&self) -> Option<&Gallery> {
        self.modals.gallery.as_ref()
    }

    /// The viewer's gallery, to draw it.
    pub(crate) const fn gallery_mut(&mut self) -> Option<&mut Gallery> {
        self.modals.gallery.as_mut()
    }

    /// Where the viewer is, while it is open: the image shown, from 0,
    /// and how many images the gallery has.
    #[must_use]
    pub fn image_viewer_position(&self) -> Option<(usize, usize)> {
        self.gallery().map(Gallery::position)
    }

    /// The image the viewer shows, while it is open.
    #[must_use]
    pub fn image_viewer_image(&self) -> Option<&GalleryImage> {
        self.gallery().and_then(Gallery::current)
    }

    /// The image for a front end that draws it: set each frame the viewer
    /// is drawn on top with the chat hosted, `None` otherwise.
    #[must_use]
    pub fn hosted_image(&self) -> Option<&HostedImage> {
        self.gallery().and_then(|gallery| gallery.hosted.as_ref())
    }

    /// Show image `at` of the gallery. Whether it moved.
    fn show_image(&mut self, at: usize) -> bool {
        let moved = self.gallery_mut().is_some_and(|gallery| gallery.show(at));
        self.ticks.redraw |= moved;
        moved
    }

    /// Show the image before the one shown; none before the first.
    pub fn previous_image(&mut self) -> bool {
        let at = self.image_viewer_position().map_or(0, |(at, _)| at);
        at > 0 && self.show_image(at - 1)
    }

    /// Show the image after the one shown; none after the last.
    pub fn next_image(&mut self) -> bool {
        let at = self.image_viewer_position().map_or(0, |(at, _)| at);
        self.show_image(at + 1)
    }

    /// Close the viewer, as Esc does, for a front end that draws it and
    /// takes the pointer over it: a press off the image. Whether it was
    /// open; any other dialog is left as it is.
    pub fn close_image_viewer(&mut self) -> bool {
        if self.dialog() != Some(Dialog::Image) {
            return false;
        }
        self.close_dialog();
        self.ticks.redraw = true;
        true
    }

    /// A key while the viewer is on top: Left and Right step, Home and
    /// End jump, Esc, `q` and Enter close, `o` opens the image in the
    /// system's viewer.
    pub(crate) fn image_viewer_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.previous_image();
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.next_image();
            }
            KeyCode::Home => {
                self.show_image(0);
            }
            KeyCode::End => {
                self.show_image(usize::MAX);
            }
            KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => self.close_dialog(),
            KeyCode::Char('o') => self.open_viewed_externally(),
            _ => {}
        }
    }

    /// A pointer event inside the viewer's box: its buttons light under
    /// the pointer, and a press on one closes the viewer or steps.
    pub(crate) fn image_viewer_mouse(&mut self, mouse: MouseEvent) {
        let Some(gallery) = self.gallery_mut() else {
            return;
        };
        let button = gallery.buttons.at(mouse.column, mouse.row);
        if gallery.hover != button {
            gallery.hover = button;
            self.ticks.redraw = true;
        }
        if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
            return;
        }
        match button {
            Some(ViewerButton::Close) => self.close_dialog(),
            Some(ViewerButton::Previous) => {
                self.previous_image();
            }
            Some(ViewerButton::Next) => {
                self.next_image();
            }
            None => {}
        }
    }

    /// Open the image shown in the system's viewer, from a copy.
    fn open_viewed_externally(&mut self) {
        let Some(image) = self.image_viewer_image() else {
            return;
        };
        let media_type = image.media_type.clone();
        let Some(bytes) = image.source.read() else {
            self.notifications.show(Some((
                format!("{} is not kept on this computer", image.name),
                NotificationType::Warning,
            )));
            return;
        };
        #[cfg(test)]
        {
            let path = super::super::image_preview::image_copy_path(&bytes, &media_type);
            self.chat
                .opened_links
                .push(format!("image:{}", path.display()));
        }
        #[cfg(not(test))]
        self.notifications.show(Some(
            match super::super::image_preview::open_image_copy(&bytes, &media_type) {
                Ok(path) => (
                    format!("Opened {}", path.display()),
                    NotificationType::Success,
                ),
                Err(e) => (
                    format!("Cannot open the image: {e}"),
                    NotificationType::Error,
                ),
            },
        ));
    }
}
