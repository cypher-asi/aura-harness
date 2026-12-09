//! A display list as the GPU draws it: instances of boxes and glyphs, in
//! pixels, in paint order, split into batches that share a scissor
//! rectangle. Pure but for the glyph atlas, which is on the CPU, so it
//! is tested without a GPU.
//!
//! Layers are applied here: a layer's opacity multiplies the alpha of
//! everything under it, and its offset and scale move and size it, so
//! the GPU sees only finished rectangles. Text under a scaled layer is
//! shaped at the scaled size, so its glyphs stay one texel a pixel.

mod text;
#[cfg(test)]
mod tests;

use crate::atlas::Atlas;
use crate::fonts::Fonts;
use std::ops::Range;
use zui::paint::{Item, Layer};
use zui::style::{Border, Shadow, Sides};
use zui::{Color, DisplayList, Point, Rect};

/// What an instance draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A rounded box: `extra` is its radius, border width and edge
    /// softness, in pixels
    Box = 0,
    /// A glyph's coverage in `color`: `extra` is its rectangle in the
    /// atlas, in texels
    Glyph = 1,
}

/// One quad of the frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Instance {
    /// Left, top, width and height, in pixels
    pub rect: [f32; 4],
    pub extra: [f32; 4],
    /// sRGB bytes, alpha not premultiplied
    pub color: [u8; 4],
    /// A box's border colour
    pub border: [u8; 4],
    pub kind: Kind,
}

/// A rectangle of whole pixels the GPU cuts drawing to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scissor {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Scissor {
    pub(crate) const fn is_empty(self) -> bool {
        self.w == 0 || self.h == 0
    }
}

/// Instances drawn under one scissor rectangle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Batch {
    pub scissor: Scissor,
    pub range: Range<u32>,
}

/// A frame's instances and how they are cut.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub instances: Vec<Instance>,
    pub batches: Vec<Batch>,
}

/// Where a point lands in pixels: `p * scale + offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transform {
    scale: f32,
    offset: Point,
}

impl Transform {
    fn point(self, p: Point) -> Point {
        Point::new(
            p.x * self.scale + self.offset.x,
            p.y * self.scale + self.offset.y,
        )
    }

    fn rect(self, r: Rect) -> Rect {
        let at = self.point(r.origin());
        Rect::new(at.x, at.y, r.w * self.scale, r.h * self.scale)
    }

    /// `self` after `layer`, which scales about its origin and then
    /// moves by its offset: `p` goes to `(p - origin) * scale + origin +
    /// offset` and then where `self` takes it.
    fn then(self, layer: &Layer) -> Self {
        let s = layer.scale;
        let moved = Point::new(
            layer.origin.x * (1.0 - s) + layer.offset.x,
            layer.origin.y * (1.0 - s) + layer.offset.y,
        );
        Self {
            scale: self.scale * s,
            offset: self.point(moved),
        }
    }
}

/// What a push saved, for its pop to restore.
enum Open {
    Clip(Scissor),
    Layer(Transform, f32),
}

/// Builds a [`Scene`] item by item.
struct Builder<'a> {
    fonts: &'a Fonts,
    atlas: &'a mut Atlas,
    scene: Scene,
    size: (u32, u32),
    transform: Transform,
    opacity: f32,
    scissor: Scissor,
    open: Vec<Open>,
}

/// `list`, laid out in points, as instances for a target of `size`
/// pixels at `scale` pixels a point.
///
/// When the atlas fills up and starts over partway through, glyphs
/// placed before then point at pixels that are gone, so the frame is
/// built once more with the atlas holding only its own glyphs.
pub(crate) fn build(
    list: &DisplayList,
    fonts: &Fonts,
    atlas: &mut Atlas,
    size: (u32, u32),
    scale: f32,
) -> Scene {
    let generation = atlas.generation();
    let scene = build_once(list, fonts, atlas, size, scale);
    if atlas.generation() == generation {
        return scene;
    }
    build_once(list, fonts, atlas, size, scale)
}

fn build_once(
    list: &DisplayList,
    fonts: &Fonts,
    atlas: &mut Atlas,
    size: (u32, u32),
    scale: f32,
) -> Scene {
    let mut builder = Builder {
        fonts,
        atlas,
        scene: Scene::default(),
        size,
        transform: Transform {
            scale,
            offset: Point::default(),
        },
        opacity: 1.0,
        scissor: Scissor {
            x: 0,
            y: 0,
            w: size.0,
            h: size.1,
        },
        open: Vec::new(),
    };
    for item in &list.items {
        builder.item(item);
    }
    builder.scene
}

impl Builder<'_> {
    fn item(&mut self, item: &Item) {
        match item {
            Item::Rect {
                rect,
                fill,
                border,
                radius,
                shadow,
            } => self.rect(*rect, (*fill, *border), *radius, shadow.as_ref()),
            Item::Text {
                rect,
                text,
                style,
                align,
                color,
            } => self.text(*rect, &[text::Piece::plain(text, *color)], style, *align),
            Item::Runs {
                rect,
                runs,
                style,
                align,
                color,
            } => self.runs(*rect, runs, style, *align, *color),
            Item::Icon { rect, name, color } => self.icon(*rect, name, *color),
            Item::PushClip(rect) => self.push_clip(*rect),
            Item::PushLayer(layer) => self.push_layer(layer),
            Item::PopClip | Item::PopLayer => self.pop(),
            // Images: the phone shows none yet, so they are not drawn.
            // Hit regions draw nothing.
            Item::Image { .. } | Item::Hit { .. } => {}
        }
    }

    fn push_clip(&mut self, rect: Rect) {
        self.open.push(Open::Clip(self.scissor));
        let r = self.transform.rect(rect);
        let (width, height) = self.size;
        let (left, right) = (pixel(r.x, width), pixel(r.right(), width));
        let (top, bottom) = (pixel(r.y, height), pixel(r.bottom(), height));
        let old = self.scissor;
        let x = left.max(old.x);
        let y = top.max(old.y);
        let right = right.min(old.x + old.w);
        let bottom = bottom.min(old.y + old.h);
        self.scissor = Scissor {
            x,
            y,
            w: right.saturating_sub(x),
            h: bottom.saturating_sub(y),
        };
    }

    fn push_layer(&mut self, layer: &Layer) {
        self.open.push(Open::Layer(self.transform, self.opacity));
        self.transform = self.transform.then(layer);
        self.opacity *= layer.opacity.clamp(0.0, 1.0);
    }

    fn pop(&mut self) {
        match self.open.pop() {
            Some(Open::Clip(scissor)) => self.scissor = scissor,
            Some(Open::Layer(transform, opacity)) => {
                self.transform = transform;
                self.opacity = opacity;
            }
            None => {}
        }
    }

    /// Add `instance` to the frame, in the batch of the scissor now on;
    /// nothing when a clip cuts everything away.
    fn push(&mut self, instance: Instance) {
        if self.scissor.is_empty() {
            return;
        }
        let at = u32::try_from(self.scene.instances.len()).unwrap_or(u32::MAX);
        self.scene.instances.push(instance);
        match self.scene.batches.last_mut() {
            Some(batch) if batch.scissor == self.scissor && batch.range.end == at => {
                batch.range.end = at + 1;
            }
            _ => self.scene.batches.push(Batch {
                scissor: self.scissor,
                range: at..at + 1,
            }),
        }
    }

    /// A rounded box of `rect` in pixels, its fill, its border all round
    /// (`width` 0 for none) and its edge softness.
    fn rounded(&mut self, rect: Rect, colors: (Color, Color), (radius, width, soft): (f32, f32, f32)) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let (fill, border) = (colors.0.faded(self.opacity), colors.1.faded(self.opacity));
        if fill.a == 0 && (border.a == 0 || width <= 0.0) {
            return;
        }
        self.push(Instance {
            rect: [rect.x, rect.y, rect.w, rect.h],
            extra: [radius, width, soft, 0.0],
            color: fill.to_array(),
            border: border.to_array(),
            kind: Kind::Box,
        });
    }

    /// A box: its shadow, then its fill and border.
    fn rect(&mut self, rect: Rect, (fill, border): (Option<Color>, Option<Border>), radius: f32, shadow: Option<&Shadow>) {
        let r = self.transform.rect(rect);
        let scale = self.transform.scale;
        let radius = radius * scale;
        if let Some(shadow) = shadow {
            self.shadow(r, radius, shadow);
        }
        let fill = fill.unwrap_or(Color::TRANSPARENT);
        match border {
            Some(border) if border.sides == Sides::ALL => {
                let width = border.width * scale;
                self.rounded(r, (fill, border.color), (radius, width, 0.0));
            }
            Some(border) => {
                self.rounded(r, (fill, Color::TRANSPARENT), (radius, 0.0, 0.0));
                self.sides(r, &border);
            }
            None => self.rounded(r, (fill, Color::TRANSPARENT), (radius, 0.0, 0.0)),
        }
    }

    /// A soft shadow: the box moved by the offset, grown by half the blur
    /// and with an edge that fades over the blur, in the shadow's colour.
    /// Not a Gaussian, but close enough at UI sizes.
    fn shadow(&mut self, r: Rect, radius: f32, shadow: &Shadow) {
        let scale = self.transform.scale;
        let blur = (shadow.blur * scale).max(0.0);
        let grow = blur / 2.0;
        let moved = Rect::new(
            r.x + shadow.offset.x * scale - grow,
            r.y + shadow.offset.y * scale - grow,
            r.w + blur,
            r.h + blur,
        );
        let none = Color::TRANSPARENT;
        self.rounded(moved, (shadow.color, none), (radius + grow, 0.0, blur));
    }

    /// The sides of a border that doesn't go all round, each a straight
    /// strip along its side, without rounding.
    fn sides(&mut self, r: Rect, border: &Border) {
        let width = (border.width * self.transform.scale).min(r.w).min(r.h);
        let sides = border.sides;
        let strips = [
            (sides.top, Rect::new(r.x, r.y, r.w, width)),
            (sides.bottom, Rect::new(r.x, r.bottom() - width, r.w, width)),
            (sides.left, Rect::new(r.x, r.y, width, r.h)),
            (sides.right, Rect::new(r.right() - width, r.y, width, r.h)),
        ];
        for (on, strip) in strips {
            if on {
                self.rounded(strip, (border.color, Color::TRANSPARENT), (0.0, 0.0, 0.0));
            }
        }
    }
}

/// `value` rounded to a whole pixel in `0..=limit`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pixel(value: f32, limit: u32) -> u32 {
    // Clamped to 0 first, and `as` saturates past u32's range, so the
    // cast keeps the value; then cut to the target.
    (value.round().max(0.0) as u32).min(limit)
}
