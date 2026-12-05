//! The lightbox's node tree: the backdrop over the whole window, the
//! picture (or the image icon) and the caption under it, all faded as
//! far as the lightbox is open.

use super::super::picture_quad;
use super::{caption_text, CAPTION_ROWS};
use crate::geom::{Point, Rectangle, Size};
use crate::grid::Metrics;
use crate::scene::{Picture, Quad};
use crate::zui_paint::Images;
use aura_ui_terminal::view::chat::HostedImage;
use std::sync::Arc;
use zui::{Node, Rect};

/// The name of the image icon ([`aura_ui::zui_look::icon_name`]).
pub const IMAGE: &str = "image";

/// What a frame shows in the image's place.
pub enum Shown {
    /// A picture of `image`, its id `id`, fitted at `drawn`
    Picture {
        image: HostedImage,
        id: u64,
        drawn: Rectangle,
    },
    /// The image icon for `image`, faint when it `failed` to read
    Icon { image: HostedImage, failed: bool },
    /// The backdrop alone
    Nothing,
}

/// What a frame of the lightbox is drawn from.
pub struct Look<'a> {
    pub shown: &'a Shown,
    /// The room the image may take
    pub room: Rectangle,
    /// How far open, 0 to 1
    pub open: f32,
    pub window: Size,
    pub metrics: Metrics,
}

fn rect(rect: Rectangle) -> Rect {
    Rect::new(rect.x, rect.y, rect.width, rect.height)
}

impl Look<'_> {
    /// The whole lightbox.
    pub fn view(&self) -> Node {
        let window = Rect::new(0.0, 0.0, self.window.width, self.window.height);
        let root = Node::stack()
            .class("lightbox")
            .opacity(self.open)
            .child(Node::stack().class("lightbox-backdrop").place(window));
        match self.shown {
            Shown::Picture { image, id, drawn } => root
                .child(Node::image(*id).place(rect(self.room)))
                .child(self.caption(image, *drawn)),
            Shown::Icon { image, failed } => {
                let at = self.icon_square();
                let icon = Node::icon(IMAGE)
                    .class("lightbox-icon")
                    .variant_if("failed", *failed)
                    .place(rect(at));
                root.child(icon).child(self.caption(image, at))
            }
            Shown::Nothing => root,
        }
    }

    /// The image icon's square, three rows across in the room's middle.
    fn icon_square(&self) -> Rectangle {
        let side = (self.metrics.cell.height * 3.0).round();
        let room = self.room;
        Rectangle::new(
            Point::new(room.center_x() - side / 2.0, room.center_y() - side / 2.0),
            Size::new(side, side),
        )
    }

    /// `image`'s caption, centred under `shown` half a caption line down.
    fn caption(&self, image: &HostedImage, shown: Rectangle) -> Node {
        let cell = self.metrics.cell.height;
        let below = shown.y + shown.height + (cell * CAPTION_ROWS / 2.0).round();
        let half = (cell / 2.0).round();
        let at = Rect::new(shown.x, below - half, shown.width, 2.0 * half);
        Node::text(caption_text(image))
            .class("lightbox-caption")
            .place(at)
    }
}

/// The picture a frame draws, by its id: drawn whole, texel for pixel,
/// in the middle of the room it is laid out in.
pub struct PictureImage(pub Option<Arc<Picture>>);

impl Images for PictureImage {
    fn quad(&mut self, id: u64, at: Rect) -> Option<Quad> {
        let picture = self.0.as_ref().filter(|picture| picture.id == id)?;
        let body = Rectangle::new(Point::new(at.x, at.y), Size::new(at.w, at.h));
        Some(picture_quad(picture, body))
    }
}
