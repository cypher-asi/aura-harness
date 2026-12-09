//! [`build`]: a display list as the GPU's instances, in pixels, split
//! into batches that share a clip.
//!
//! Layers (opacity, offset, scale) are applied here on the CPU, and
//! clips become scissor rectangles, so the shader only draws boxes and
//! glyphs.

mod text;

use crate::atlas::Atlas;
use crate::fonts::Fonts;
use std::ops::Range;
use zui::paint::{Item, Layer};
use zui::style::{Border, Shadow, Sides};
use zui::{Color, DisplayList, Rect};

/// What an instance draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A rounded box: fill and border
    Box = 0,
    /// A glyph from the atlas, in its colour
    Glyph = 1,
}

/// One box or glyph, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Instance {
    /// x, y, width, height
    pub(crate) rect: [f32; 4],
    /// For a glyph: its texels in the atlas, x, y, width, height
    pub(crate) uv: [f32; 4],
    /// Straight RGBA, sRGB bytes
    pub(crate) color: [u8; 4],
    pub(crate) border_color: [u8; 4],
    pub(crate) radius: f32,
    pub(crate) border: f32,
    pub(crate) kind: Kind,
}

/// Instances drawn under one scissor rectangle (x, y, width, height).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Batch {
    pub(crate) scissor: [u32; 4],
    pub(crate) instances: Range<u32>,
}

/// A frame for the GPU.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub(crate) instances: Vec<Instance>,
    pub(crate) batches: Vec<Batch>,
}

/// Where a layer puts a point: `p * scale + (dx, dy)`, and its opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Transform {
    scale: f32,
    dx: f32,
    dy: f32,
    opacity: f32,
}

impl Transform {
    const IDENTITY: Self = Self {
        scale: 1.0,
        dx: 0.0,
        dy: 0.0,
        opacity: 1.0,
    };

    /// `layer` inside `self`.
    fn then(self, layer: &Layer) -> Self {
        let (k, o) = (layer.scale, layer.origin);
        let (lx, ly) = (
            o.x - o.x * k + layer.offset.x,
            o.y - o.y * k + layer.offset.y,
        );
        Self {
            scale: self.scale * k,
            dx: lx * self.scale + self.dx,
            dy: ly * self.scale + self.dy,
            opacity: self.opacity * layer.opacity.clamp(0.0, 1.0),
        }
    }
}

/// Builds a [`Scene`] item by item.
pub(crate) struct Builder<'a> {
    fonts: &'a Fonts,
    atlas: &'a mut Atlas,
    /// Pixels per point
    scale: f32,
    screen: Rect,
    clips: Vec<Rect>,
    layers: Vec<Transform>,
    scene: Scene,
}

/// `list`, laid out in points, as instances on a `size` pixel target at
/// `scale` pixels a point. Glyphs are packed into `atlas` as they come;
/// when it fills, it is emptied and the frame built once more.
pub(crate) fn build(
    list: &DisplayList,
    fonts: &Fonts,
    atlas: &mut Atlas,
    size: (u32, u32),
    scale: f32,
) -> Scene {
    let scene = build_once(list, fonts, atlas, size, scale);
    if !atlas.full {
        return scene;
    }
    atlas.clear();
    build_once(list, fonts, atlas, size, scale)
}

fn build_once(
    list: &DisplayList,
    fonts: &Fonts,
    atlas: &mut Atlas,
    (width, height): (u32, u32),
    scale: f32,
) -> Scene {
    let screen = Rect::new(0.0, 0.0, pixels(width), pixels(height));
    let mut builder = Builder {
        fonts,
        atlas,
        scale,
        screen,
        clips: Vec::new(),
        layers: Vec::new(),
        scene: Scene::default(),
    };
    for item in &list.items {
        builder.item(item);
    }
    builder.scene
}

/// A pixel count as a length; targets are far below f32's exact range.
#[allow(clippy::cast_precision_loss)]
pub(crate) const fn pixels(count: u32) -> f32 {
    count as f32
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
            } => {
                if let Some(shadow) = shadow {
                    self.shadow(*rect, *radius, shadow);
                }
                self.rect(*rect, *fill, border.as_ref(), *radius);
            }
            Item::Text {
                rect,
                text,
                style,
                align,
                color,
            } => self.runs(*rect, &[text::Piece::plain(text, *color)], style, *align),
            Item::Runs {
                rect,
                runs,
                style,
                align,
                color,
            } => {
                let pieces: Vec<text::Piece<'_>> = runs
                    .iter()
                    .map(|run| text::Piece::of(run, *color))
                    .collect();
                self.runs(*rect, &pieces, style, *align);
            }
            Item::Icon { rect, name, color } => self.icon(*rect, name, *color),
            // The phone app shows no images yet.
            Item::Image { .. } | Item::Hit { .. } => {}
            Item::PushClip(rect) => self.push_clip(*rect),
            Item::PopClip => {
                self.clips.pop();
            }
            Item::PushLayer(layer) => self.layers.push(self.transform().then(layer)),
            Item::PopLayer => {
                self.layers.pop();
            }
        }
    }

    fn transform(&self) -> Transform {
        self.layers.last().copied().unwrap_or(Transform::IDENTITY)
    }

    /// `rect` in points as pixels on the target.
    fn to_pixels(&self, rect: Rect) -> Rect {
        let t = self.transform();
        let k = t.scale * self.scale;
        Rect::new(
            (rect.x * t.scale + t.dx) * self.scale,
            (rect.y * t.scale + t.dy) * self.scale,
            rect.w * k,
            rect.h * k,
        )
    }

    /// `color` faded by the layers it is under.
    fn faded(&self, color: Color) -> [u8; 4] {
        let faded = color.faded(self.transform().opacity);
        [faded.r, faded.g, faded.b, faded.a]
    }

    fn push_clip(&mut self, rect: Rect) {
        let rect = self.to_pixels(rect);
        let inside = self.clips.last().copied().unwrap_or(self.screen);
        let cut = inside
            .intersect(rect)
            .unwrap_or_else(|| Rect::new(rect.x, rect.y, 0.0, 0.0));
        self.clips.push(cut);
    }

    fn rect(&mut self, rect: Rect, fill: Option<Color>, border: Option<&Border>, radius: f32) {
        let px = self.to_pixels(rect);
        let radius = radius * self.scale * self.transform().scale;
        let whole = border.filter(|b| b.sides == Sides::ALL && b.width > 0.0);
        let fill_color = fill.map_or([0; 4], |c| self.faded(c));
        if fill.is_some() || whole.is_some() {
            let (border_color, width) = whole.map_or(([0; 4], 0.0), |b| {
                (
                    self.faded(b.color),
                    b.width * self.scale * self.transform().scale,
                )
            });
            self.push_box(px, fill_color, (border_color, width), radius);
        }
        if let Some(border) = border.filter(|b| b.sides != Sides::ALL && b.width > 0.0) {
            self.sides(px, border);
        }
    }

    /// A border on some sides only: a thin straight box for each.
    fn sides(&mut self, px: Rect, border: &Border) {
        let w = border.width * self.scale * self.transform().scale;
        let color = self.faded(border.color);
        let s = border.sides;
        let lines = [
            (s.top, Rect::new(px.x, px.y, px.w, w)),
            (s.bottom, Rect::new(px.x, px.bottom() - w, px.w, w)),
            (s.left, Rect::new(px.x, px.y, w, px.h)),
            (s.right, Rect::new(px.right() - w, px.y, w, px.h)),
        ];
        for (_, line) in lines.into_iter().filter(|(on, _)| *on) {
            self.push_box(line, color, ([0; 4], 0.0), 0.0);
        }
    }

    /// A soft shadow, approximated: the box moved by the offset, grown by
    /// half the blur, at half the shadow's alpha.
    fn shadow(&mut self, rect: Rect, radius: f32, shadow: &Shadow) {
        let grow = shadow.blur / 2.0;
        let moved = Rect::new(
            rect.x + shadow.offset.x - grow,
            rect.y + shadow.offset.y - grow,
            rect.w + 2.0 * grow,
            rect.h + 2.0 * grow,
        );
        let color = shadow.color.faded(0.5);
        self.rect(moved, Some(color), None, radius + grow);
    }

    fn push_box(&mut self, px: Rect, color: [u8; 4], border: ([u8; 4], f32), radius: f32) {
        self.push(Instance {
            rect: [px.x, px.y, px.w, px.h],
            uv: [0.0; 4],
            color,
            border_color: border.0,
            radius,
            border: border.1,
            kind: Kind::Box,
        });
    }

    /// Add `instance` to the batch of the clip it is under.
    fn push(&mut self, instance: Instance) {
        let scissor = scissor(self.clips.last().copied().unwrap_or(self.screen));
        let index = u32::try_from(self.scene.instances.len()).unwrap_or(u32::MAX);
        self.scene.instances.push(instance);
        match self.scene.batches.last_mut() {
            Some(batch) if batch.scissor == scissor => batch.instances.end = index + 1,
            _ => self.scene.batches.push(Batch {
                scissor,
                instances: index..index + 1,
            }),
        }
    }
}

/// `clip` as whole pixels: x, y, width, height, none negative.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scissor(clip: Rect) -> [u32; 4] {
    let x = clip.x.max(0.0).floor();
    let y = clip.y.max(0.0).floor();
    let right = clip.right().max(x).ceil();
    let bottom = clip.bottom().max(y).ceil();
    [x as u32, y as u32, (right - x) as u32, (bottom - y) as u32]
}

#[cfg(test)]
mod tests;
