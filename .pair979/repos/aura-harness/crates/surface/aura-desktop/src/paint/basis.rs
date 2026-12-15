//! What the kept rows were painted for, and dropping them when it
//! changes.

use super::Painter;
use crate::grid::{Metrics, Palette};
use crate::text::TextSystem;

/// What the kept rows were painted for, besides their cells.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Basis {
    pub(super) metrics: Metrics,
    pub(super) palette: Palette,
    /// Left edge of the grid
    pub(super) origin: f32,
    pub(super) atlas: u64,
}

impl Painter {
    /// Drop the kept rows unless they were painted for the same metrics,
    /// palette, origin and atlas; clear the atlas when zoomed.
    pub(super) fn rebase(
        &mut self,
        metrics: Metrics,
        palette: Palette,
        origin: f32,
        text: &mut TextSystem,
    ) {
        if self.basis.is_some_and(|basis| basis.metrics != metrics) {
            // Zoomed: nothing in the atlas is the size of anything drawn
            // from here on.
            text.atlas_mut().clear();
        }
        let basis = Basis {
            metrics,
            palette,
            origin,
            atlas: text.atlas().generation(),
        };
        if self.basis != Some(basis) {
            self.rows.clear();
            self.tall_rows.clear();
            self.chat.clear();
            self.basis = Some(basis);
        }
    }
}
