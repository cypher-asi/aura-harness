//! [`Atlas`]: the glyphs drawn so far, in one alpha texture, packed in
//! shelves. When it is full it is emptied and the frame built again.

use crate::fonts::Fonts;
use cosmic_text::CacheKey;
use std::collections::HashMap;
use std::ops::Range;

/// Width and height of the atlas texture, in texels.
pub(crate) const ATLAS_SIDE: u32 = 2048;

/// Texels left between glyphs, so none bleeds into the next.
const GAP: u32 = 1;

/// Where a glyph is in the atlas, and where it sits from the pen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) left: i32,
    pub(crate) top: i32,
}

/// The atlas's texels on the CPU, and the rows changed since the GPU last
/// took them.
pub(crate) struct Atlas {
    pub(crate) texels: Vec<u8>,
    slots: HashMap<CacheKey, Option<Slot>>,
    /// The shelf being filled: its top, height, and how far along it is
    shelf: (u32, u32, u32),
    dirty: Option<Range<u32>>,
    /// Set when a glyph didn't fit: the frame is built again after
    /// [`Self::clear`]
    pub(crate) full: bool,
}

impl Default for Atlas {
    fn default() -> Self {
        Self {
            texels: vec![0; (ATLAS_SIDE * ATLAS_SIDE) as usize],
            slots: HashMap::new(),
            shelf: (0, 0, 0),
            dirty: None,
            full: false,
        }
    }
}

impl Atlas {
    /// The slot of glyph `key`, rasterized and packed the first time;
    /// `None` for a glyph with no pixels, or when the atlas is full.
    pub(crate) fn glyph(&mut self, fonts: &Fonts, key: CacheKey) -> Option<Slot> {
        if let Some(slot) = self.slots.get(&key) {
            return *slot;
        }
        let Some(image) = fonts.raster(key) else {
            self.slots.insert(key, None);
            return None;
        };
        let Some((x, y)) = self.place(image.width, image.height) else {
            self.full = true;
            return None;
        };
        for row in 0..image.height {
            let from = (row * image.width) as usize;
            let to = ((y + row) * ATLAS_SIDE + x) as usize;
            let source = image.alpha.get(from..from + image.width as usize);
            if let (Some(source), Some(target)) =
                (source, self.texels.get_mut(to..to + image.width as usize))
            {
                target.copy_from_slice(source);
            }
        }
        self.mark(y..y + image.height);
        let slot = Slot {
            x,
            y,
            width: image.width,
            height: image.height,
            left: image.left,
            top: image.top,
        };
        self.slots.insert(key, Some(slot));
        Some(slot)
    }

    /// Room for a `width` by `height` glyph: on this shelf, else on a new
    /// one below it.
    fn place(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        if width + GAP > ATLAS_SIDE {
            return None;
        }
        let (mut top, mut tall, mut along) = self.shelf;
        if along + width + GAP > ATLAS_SIDE {
            top += tall + GAP;
            tall = 0;
            along = 0;
        }
        if top + height > ATLAS_SIDE {
            return None;
        }
        self.shelf = (top, tall.max(height), along + width + GAP);
        Some((along, top))
    }

    fn mark(&mut self, rows: Range<u32>) {
        self.dirty = Some(match self.dirty.take() {
            Some(dirty) => dirty.start.min(rows.start)..dirty.end.max(rows.end),
            None => rows,
        });
    }

    /// Empty it: every glyph is packed again as the frame needs it.
    pub(crate) fn clear(&mut self) {
        self.texels.fill(0);
        self.slots.clear();
        self.shelf = (0, 0, 0);
        self.full = false;
        self.dirty = Some(0..ATLAS_SIDE);
    }

    /// The rows changed since the last call, for the GPU to copy.
    pub(crate) fn take_dirty(&mut self) -> Option<Range<u32>> {
        self.dirty.take()
    }
}
