//! The chat's text laid out once for what it says.
//!
//! Each text of a block (a paragraph, a heading, a list item's words, a
//! line of code) is laid out on its own, and kept by the block's id, the
//! text's place in the block, a hash and the length of its spans (text,
//! face, color, link), the size and width it was laid out at and the
//! theme. A block whose revision moved lays out only the texts that
//! changed: while a reply streams, the paragraphs and code lines before
//! its open end are laid out once (phase 8 of
//! `docs/desktop-native-chat.md`). One that scrolled lays out nothing.
//! Laying out needs only a [`Measurer`], so a [`ChatLayouts`] can live
//! on any thread.

use crate::text::{hash_of, Lru, Measurer, RichLayout, RichMetrics, RichSpan};
use std::sync::Arc;

/// Element layouts kept.
const MAX_LAYOUTS: usize = 8192;

/// Which element of which block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ElementId {
    pub block: u64,
    /// A hash of what is laid out ([`content_of`])
    pub content: u64,
    /// The bytes of text laid out, which keeps texts whose hashes meet
    /// apart unless their lengths meet too
    pub bytes: usize,
    /// Its place in the block
    pub element: usize,
    /// Which of the element's texts: a list item's mark or its words, a
    /// line of code, a row of a table (`chat::select::text`)
    pub part: usize,
}

/// What an element's layout depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayoutKey {
    pub element: ElementId,
    /// [`RichMetrics`] as bits: size, line height, width
    metrics: [u32; 3],
    /// A hash of the theme the spans were colored by
    pub theme: u64,
}

impl LayoutKey {
    pub const fn new(element: ElementId, metrics: RichMetrics, theme: u64) -> Self {
        Self {
            element,
            metrics: [
                metrics.size.to_bits(),
                metrics.line_height.to_bits(),
                metrics.width.to_bits(),
            ],
            theme,
        }
    }

    pub const fn metrics(&self) -> RichMetrics {
        RichMetrics {
            size: f32::from_bits(self.metrics[0]),
            line_height: f32::from_bits(self.metrics[1]),
            width: f32::from_bits(self.metrics[2]),
        }
    }
}

/// Laid out elements of the chat, the most recently used kept.
pub struct ChatLayouts {
    measurer: Measurer,
    layouts: Lru<LayoutKey, Arc<RichLayout>>,
    /// Layouts made, not taken from those kept, which tests count
    #[cfg(test)]
    made: usize,
}

/// A hash of `spans` as they are laid out: their text, faces, colors
/// and links.
pub fn content_of(spans: &[RichSpan<'_>]) -> u64 {
    hash_of(&spans)
}

impl ChatLayouts {
    pub fn new() -> Self {
        Self {
            measurer: Measurer::new(),
            layouts: Lru::new(MAX_LAYOUTS),
            #[cfg(test)]
            made: 0,
        }
    }

    /// How many layouts were made since this was, not taken from those
    /// kept.
    #[cfg(test)]
    pub const fn made(&self) -> usize {
        self.made
    }

    /// The layout of the element `key` names, kept if it was laid out
    /// before, else laid out from the spans `spans` makes.
    pub fn layout<'s>(
        &mut self,
        key: LayoutKey,
        spans: impl FnOnce() -> Vec<RichSpan<'s>>,
    ) -> Arc<RichLayout> {
        let hash = hash_of(&key);
        if let Some(layout) = self.layouts.get(hash, |kept| *kept == key) {
            return Arc::clone(layout);
        }
        #[cfg(test)]
        {
            self.made += 1;
        }
        let layout = Arc::new(self.measurer.rich(&spans(), key.metrics()));
        self.layouts.put(hash, key, Arc::clone(&layout));
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Face, Family};

    fn key(revision: u64, width: f32) -> LayoutKey {
        let element = ElementId {
            block: 7,
            content: revision,
            bytes: 0,
            element: 0,
            part: 0,
        };
        let metrics = RichMetrics {
            size: 15.0,
            line_height: 20.0,
            width,
        };
        LayoutKey::new(element, metrics, 1)
    }

    fn spans(text: &str) -> Vec<RichSpan<'_>> {
        let face = Face {
            family: Family::Sans,
            bold: false,
            italic: false,
        };
        vec![RichSpan {
            text,
            face,
            color: [200, 200, 200, 255],
            link: None,
            boxed: false,
        }]
    }

    #[test]
    fn the_same_element_at_the_same_width_is_laid_out_once() {
        let mut layouts = ChatLayouts::new();
        let first = layouts.layout(key(1, 300.0), || spans("a paragraph of prose"));
        let again = layouts.layout(key(1, 300.0), || panic!("laid out again"));
        assert!(Arc::ptr_eq(&first, &again));
        let wider = layouts.layout(key(1, 600.0), || spans("a paragraph of prose"));
        assert!(!Arc::ptr_eq(&first, &wider), "another width");
        let edited = layouts.layout(key(2, 300.0), || spans("an edited paragraph"));
        assert_eq!(edited.text, "an edited paragraph", "another revision");
        assert_eq!(key(1, 300.0).metrics().width, 300.0);
    }

    #[test]
    fn text_is_laid_out_off_the_window_thread() {
        let laid = std::thread::spawn(|| {
            let mut layouts = ChatLayouts::new();
            layouts.layout(key(1, 120.0), || spans("laid out on a thread of its own"))
        })
        .join()
        .expect("the layout thread");
        assert!(laid.lines.len() > 1);
        assert!(laid.width <= 120.5);
    }
}
