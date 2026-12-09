//! The phone view painted: its frame laid out in points, scaled to the
//! display's pixels and painted through the window's zui painter, under
//! the tab bar on the window's own page.

use super::super::Shell;
use crate::geom::rgba;
use crate::grid::Palette;
use crate::scene::Scene;
use crate::text;
use crate::zui_paint::{paint, solid, Canvas, NoImages, PixelMeasure};
use zui::paint::{DisplayList, Item};
use zui::{Edges, Point, Rect, Size};

impl Shell {
    /// Draw the phone view into its scene.
    pub(super) fn compose_phone(&mut self) {
        let scale = self.scale;
        let window = self.window;
        let bar_height = crate::tab_bar::height(&self.metrics);
        let line = crate::shapes::icon::line_width(&self.metrics);
        let palette = self.palette;
        let (phone, bar) = (&mut self.phone, &self.bar);
        text::with(|text| {
            let size = Size::new(window.width / scale, window.height / scale);
            let insets = Edges {
                top: bar_height / scale,
                ..Edges::default()
            };
            let frame = phone.app.render(size, insets, &PixelMeasure::new(text));
            let list = scaled(&frame.list, scale);
            phone.layers.clear();
            let mut canvas = Canvas {
                text,
                images: &mut NoImages,
                line,
            };
            paint(&list, &mut canvas, &mut phone.layers);
            phone.bar.clear();
            bar_page(&palette, (window.width, bar_height), &mut phone.bar.under);
            bar.quads(text, &mut phone.bar);
        });
        let page = self.phone.app.background();
        let background = rgba(crate::geom::Color::from_rgb8(page.r, page.g, page.b));
        let phone = &mut self.phone;
        let scene: &mut Scene = &mut phone.scene;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        scene.begin(window.width as u32, window.height as u32, background);
        for layers in [&phone.layers, &phone.bar] {
            scene.quads.extend_from_slice(&layers.under);
            scene.quads.extend_from_slice(&layers.over);
        }
    }
}

/// The tab bar's strip in the window's own page colour, which the phone
/// app's darker page would otherwise show through.
fn bar_page(palette: &Palette, (width, height): (f32, f32), out: &mut Vec<crate::scene::Quad>) {
    solid(out, (0.0, 0.0, width, height), palette.bg, 0.0);
}

/// `list`, laid out in points, in pixels at `scale` of them a point.
pub(super) fn scaled(list: &DisplayList, scale: f32) -> DisplayList {
    DisplayList {
        items: list
            .items
            .iter()
            .map(|item| scale_item(item, scale))
            .collect(),
    }
}

fn scale_item(item: &Item, s: f32) -> Item {
    let mut item = item.clone();
    match &mut item {
        Item::Rect {
            rect,
            border,
            radius,
            shadow,
            ..
        } => {
            *rect = scale_rect(*rect, s);
            *radius *= s;
            if let Some(border) = border {
                border.width *= s;
            }
            if let Some(shadow) = shadow {
                shadow.offset = scale_point(shadow.offset, s);
                shadow.blur *= s;
            }
        }
        Item::Text { rect, style, .. } | Item::Runs { rect, style, .. } => {
            *rect = scale_rect(*rect, s);
            style.size *= s;
        }
        Item::Icon { rect, .. }
        | Item::Image { rect, .. }
        | Item::Hit { rect, .. }
        | Item::PushClip(rect) => *rect = scale_rect(*rect, s),
        Item::PushLayer(layer) => {
            layer.offset = scale_point(layer.offset, s);
            layer.origin = scale_point(layer.origin, s);
        }
        Item::PopClip | Item::PopLayer => {}
    }
    item
}

fn scale_rect(r: Rect, s: f32) -> Rect {
    Rect::new(r.x * s, r.y * s, r.w * s, r.h * s)
}

fn scale_point(p: Point, s: f32) -> Point {
    Point::new(p.x * s, p.y * s)
}
