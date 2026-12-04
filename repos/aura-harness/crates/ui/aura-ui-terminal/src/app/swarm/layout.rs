//! Where the SWARM tab's objects are on its canvas, in canvas cells: the
//! levels stacked from the bottom up (archived agents lowest, main on
//! top), each level's objects side by side and centred across the widest
//! level, with room between levels for the edges that join each object
//! to its parent one level up.
//!
//! ```text
//!  MAIN                 ┌ main ──────┐
//!                       └─────┬──────┘
//!  RUNNER               ┌ merge-runner ┐
//!                       └──────┬───────┘
//!                    ┌─────────┴────────┐
//!  ACTIVE      ┌ RUS1 ┐           ┌ RUS2 ┐
//! ```
//!
//! # Invariants
//!
//! - `objects[i]` is `model.objects[i]`, placed.
//! - A level lower in the swarm is lower on the canvas: its `y` is
//!   greater than every level above it.
//! - Objects never overlap, and every edge joins two objects of adjacent
//!   levels.

use super::model::{Level, ObjectKey, SwarmModel, SwarmObject};
use super::slots::{SlotKey, SLOTS_SHOWN};
use crate::canvas::CanvasRect;

/// An object's width, in canvas cells.
pub const OBJECT_W: u16 = 28;
/// Rows of an object's head: its top border, title, subtitle and bottom
/// border.
pub const HEAD_ROWS: u16 = 4;
/// Rows of an object above its first slot: its top border, title and
/// subtitle.
pub const SLOT_TOP: u16 = 3;
/// Columns between two objects of a level.
const GAP_X: u16 = 4;
/// Rows between two levels, where the edges run.
pub const GAP_Y: u16 = 4;
/// Blank cells around the whole swarm.
const MARGIN: u16 = 2;
/// Columns of the level labels at the swarm's left.
pub const LABEL_W: u16 = 10;

/// An object of the model, placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedObject {
    pub key: ObjectKey,
    pub level: Level,
    pub rect: CanvasRect,
    /// Index of its parent among the layout's objects
    pub parent: Option<usize>,
}

/// A slot of an object, placed: one row inside its object's frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSlot {
    pub key: SlotKey,
    /// Index of its object among the layout's objects, and its own among
    /// the object's slots
    pub object: usize,
    pub index: usize,
    pub rect: CanvasRect,
}

/// A level's band of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedLevel {
    pub level: Level,
    /// Its top row, and how many rows its tallest object takes
    pub y: u16,
    pub height: u16,
}

/// The swarm on its canvas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmLayout {
    pub objects: Vec<PlacedObject>,
    /// The levels that have objects, from the top down
    pub levels: Vec<PlacedLevel>,
    /// The slots each object shows, object by object
    pub slots: Vec<PlacedSlot>,
    /// The canvas's size, in cells
    pub width: u16,
    pub height: u16,
}

impl SwarmLayout {
    /// Place `model`'s objects, each `rows(object)` rows tall.
    #[must_use]
    pub fn build(model: &SwarmModel, rows: &dyn Fn(&SwarmObject) -> u16) -> Self {
        let top_down: Vec<Level> = Level::BOTTOM_UP
            .into_iter()
            .rev()
            .filter(|level| model.level(*level).next().is_some())
            .collect();
        let span = |count: usize| {
            let count = u16::try_from(count).unwrap_or(u16::MAX);
            count
                .saturating_mul(OBJECT_W)
                .saturating_add(count.saturating_sub(1).saturating_mul(GAP_X))
        };
        let widest = top_down
            .iter()
            .map(|level| span(model.level(*level).count()))
            .max()
            .unwrap_or(0);
        let left = MARGIN + LABEL_W;
        let mut rects = vec![CanvasRect::default(); model.objects.len()];
        let mut levels = Vec::with_capacity(top_down.len());
        let mut y = MARGIN;
        for level in top_down {
            let row = Row {
                level,
                y,
                left: left + (widest - span(model.level(level).count())) / 2,
            };
            let placed = place_level(model, row, rows, &mut rects);
            y = y.saturating_add(placed.height).saturating_add(GAP_Y);
            levels.push(placed);
        }
        let slots = place_slots(model, &rects);
        let objects = place(model, rects);
        Self {
            objects,
            levels,
            slots,
            width: left.saturating_add(widest).saturating_add(MARGIN),
            height: y.saturating_sub(GAP_Y).saturating_add(MARGIN),
        }
    }

    /// Each edge, as the indexes of the object below and its parent.
    pub fn edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.objects
            .iter()
            .enumerate()
            .filter_map(|(at, object)| Some((at, object.parent?)))
    }

    /// The object at canvas point `(x, y)`, if any.
    #[must_use]
    pub fn object_at(&self, x: f32, y: f32) -> Option<usize> {
        let cell = |at: f32| (0.0..65_536.0).contains(&at).then(|| whole(at));
        let at = (cell(x)?, cell(y)?);
        self.objects
            .iter()
            .position(|object| object.rect.contains(at))
    }

    /// The slot at canvas point `(x, y)`, if any.
    #[must_use]
    pub fn slot_at(&self, x: f32, y: f32) -> Option<&PlacedSlot> {
        let cell = |at: f32| (0.0..65_536.0).contains(&at).then(|| whole(at));
        let at = (cell(x)?, cell(y)?);
        self.slots.iter().find(|slot| slot.rect.contains(at))
    }

    /// Where slot `key` is, if it is shown.
    #[must_use]
    pub fn slot(&self, key: &SlotKey) -> Option<&PlacedSlot> {
        self.slots.iter().find(|slot| slot.key == *key)
    }

    /// Where object `key` is, if it is placed.
    #[must_use]
    pub fn rect_of(&self, key: &ObjectKey) -> Option<CanvasRect> {
        self.objects
            .iter()
            .find(|object| object.key == *key)
            .map(|object| object.rect)
    }
}

/// Where a level's row of objects goes: its top and its first column.
#[derive(Clone, Copy)]
struct Row {
    level: Level,
    y: u16,
    left: u16,
}

/// Place the objects of `row.level` side by side from `row.left`, each
/// `rows(object)` rows tall, into `rects`.
fn place_level(
    model: &SwarmModel,
    row: Row,
    rows: &dyn Fn(&SwarmObject) -> u16,
    rects: &mut [CanvasRect],
) -> PlacedLevel {
    let mut x = row.left;
    let mut height = HEAD_ROWS;
    for (at, object) in model.objects.iter().enumerate() {
        if object.level != row.level {
            continue;
        }
        let tall = rows(object).max(HEAD_ROWS);
        height = height.max(tall);
        rects[at] = CanvasRect {
            x,
            y: row.y,
            width: OBJECT_W,
            height: tall,
        };
        x = x.saturating_add(OBJECT_W + GAP_X);
    }
    PlacedLevel {
        level: row.level,
        y: row.y,
        height,
    }
}

/// Rows `object` takes: its head, the slots it shows, and a row counting
/// the rest when it has more.
#[must_use]
pub fn object_rows(object: &SwarmObject) -> u16 {
    let shown = object.slots.len().min(SLOTS_SHOWN);
    let more = usize::from(object.slots.len() > SLOTS_SHOWN);
    HEAD_ROWS + u16::try_from(shown + more).unwrap_or(0)
}

/// Each object's shown slots, a row each under its subtitle.
fn place_slots(model: &SwarmModel, rects: &[CanvasRect]) -> Vec<PlacedSlot> {
    let mut placed = Vec::new();
    for (object, (at, rect)) in model.objects.iter().zip(rects.iter().enumerate()) {
        for (index, slot) in object.slots.iter().take(SLOTS_SHOWN).enumerate() {
            placed.push(PlacedSlot {
                key: slot.key.clone(),
                object: at,
                index,
                rect: CanvasRect {
                    x: rect.x + 1,
                    y: rect.y + SLOT_TOP + u16::try_from(index).unwrap_or(0),
                    width: rect.width.saturating_sub(2),
                    height: 1,
                },
            });
        }
    }
    placed
}

/// The objects with their rectangles, each joined to its parent when the
/// parent is placed one level up.
fn place(model: &SwarmModel, rects: Vec<CanvasRect>) -> Vec<PlacedObject> {
    let parent_of = |object: &SwarmObject| {
        let key = object.parent.as_ref()?;
        let at = model.objects.iter().position(|other| other.key == *key)?;
        (Some(model.objects[at].level) == object.level.above()).then_some(at)
    };
    model
        .objects
        .iter()
        .zip(rects)
        .map(|(object, rect)| PlacedObject {
            key: object.key.clone(),
            level: object.level,
            rect,
            parent: parent_of(object),
        })
        .collect()
}

/// The cell a canvas point in range is in.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn whole(at: f32) -> u16 {
    at.floor() as u16
}

#[cfg(test)]
mod tests;
