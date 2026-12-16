//! The code blocks on screen that scroll sideways, for the pointer: the
//! one under it, and scrolling one to a place. A block scrolled is
//! painted again in the next frame, its kept quads dropped.

use super::ChatPainter;
use crate::chat::code::scroll::dragged;
use crate::chat::hits::SpotKind;
use crate::geom::Point;

/// A code block on screen whose lines are longer than its box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeTarget {
    /// Its block's id and its element's index there
    pub block: u64,
    pub element: usize,
    /// How much wider its longest line is than its text area
    pub overflow: f32,
    /// Pixels its thumb moves from one end to the other
    pub travel: f32,
    /// How far it is scrolled now
    pub scroll: f32,
}

impl CodeTarget {
    /// Where its lines go when its thumb, pressed while they were
    /// scrolled `from` pixels, is dragged `moved` pixels sideways.
    pub fn dragged(&self, from: f32, moved: f32) -> f32 {
        dragged(from, moved, (self.overflow, self.travel))
    }
}

impl ChatPainter {
    /// The code block that scrolls sideways under `at`, in the window, as
    /// last painted.
    pub fn code_at(&self, at: Point) -> Option<CodeTarget> {
        if !self.covers(at) {
            return None;
        }
        let (id, top) = self.shown.iter().rev().find(|(_, top)| *top <= at.y)?;
        let kept = self.blocks.get(id)?;
        let y = at.y - top.round();
        kept.painted.spots.iter().find_map(|spot| {
            let [x0, y0, x1, y1] = spot.rect;
            let inside = (x0..x1).contains(&at.x) && (y0..y1).contains(&y);
            match spot.kind {
                SpotKind::CodeArea {
                    element,
                    overflow,
                    travel,
                } if inside => Some(self.target(*id, element, (overflow, travel))),
                _ => None,
            }
        })
    }

    /// Code block element `element` of block `block`, as last painted,
    /// when its lines are longer than its box.
    pub fn code_of(&self, block: u64, element: usize) -> Option<CodeTarget> {
        let kept = self.blocks.get(&block)?;
        kept.painted.spots.iter().find_map(|spot| match spot.kind {
            SpotKind::CodeArea {
                element: at,
                overflow,
                travel,
            } if at == element => Some(self.target(block, element, (overflow, travel))),
            _ => None,
        })
    }

    fn target(&self, block: u64, element: usize, (overflow, travel): (f32, f32)) -> CodeTarget {
        CodeTarget {
            block,
            element,
            overflow,
            travel,
            scroll: self.scrolls.get(block, element).clamp(0.0, overflow),
        }
    }

    /// Scroll the code block `target` to `to` pixels, kept between its
    /// start and end. Returns whether it moved; its block is then painted
    /// anew in the next frame.
    pub fn scroll_code(&mut self, target: &CodeTarget, to: f32) -> bool {
        let at = (target.block, target.element);
        let moved = self.scrolls.set(at, to, target.overflow);
        if moved {
            self.blocks.remove(&target.block);
        }
        moved
    }
}
