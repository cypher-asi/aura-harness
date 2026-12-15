//! [`Fonts`]: the bundled faces, shaping one line of text, and how wide
//! it is ([`zui::layout::TextMeasure`]).

use cosmic_text::{
    fontdb, Attrs, Buffer, CacheKey, Family as FontFamily, FontSystem, LayoutGlyph, Metrics,
    Shaping, SwashCache, SwashContent, Weight as FontWeight,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use zui::style::{Family, TextStyle, Weight};
use zui::Size;

/// The faces the phone app sets text in: Inter for prose, Geist Mono for
/// code. They are the desktop's files, read from its folder so the repo
/// keeps one copy of each.
const BUNDLED: [&[u8]; 5] = [
    include_bytes!("../../../surface/aura-desktop/assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../surface/aura-desktop/assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../surface/aura-desktop/assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../../../surface/aura-desktop/assets/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../../../surface/aura-desktop/assets/fonts/GeistMono-Bold.ttf"),
];

/// Most widths remembered before the memory is cleared.
const MOST_WIDTHS: usize = 4096;

/// One shaped line: its glyphs, how wide it is and where its baseline is
/// below its top, at the size it was shaped at.
pub(crate) struct Line {
    pub(crate) glyphs: Vec<LayoutGlyph>,
    pub(crate) width: f32,
    pub(crate) baseline: f32,
}

/// A glyph's pixels: an alpha mask and where it sits from the pen.
pub(crate) struct GlyphImage {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) alpha: Vec<u8>,
}

/// The fonts, shaping and rasterizing with them. Used from one thread:
/// it is the one the frame is laid out and drawn on.
pub struct Fonts {
    system: RefCell<FontSystem>,
    swash: RefCell<SwashCache>,
    widths: RefCell<HashMap<(String, u32, u8), f32>>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}

impl Fonts {
    /// The bundled faces (and the system's, as a fallback for characters
    /// they lack).
    #[must_use]
    pub fn new() -> Self {
        let bundled = BUNDLED
            .iter()
            .map(|font| fontdb::Source::Binary(Arc::new(font.to_vec())));
        Self {
            system: RefCell::new(FontSystem::new_with_fonts(bundled)),
            swash: RefCell::new(SwashCache::new()),
            widths: RefCell::new(HashMap::new()),
        }
    }

    /// `text` in `style`, shaped at `px` pixels a size unit.
    pub(crate) fn shape(&self, text: &str, style: &TextStyle, px: f32) -> Line {
        let size = (style.size * px).max(1.0);
        let metrics = Metrics::new(size, (size * style.line).max(1.0));
        let system = &mut *self.system.borrow_mut();
        let mut buffer = Buffer::new(system, metrics);
        buffer.set_size(system, Some(f32::INFINITY), Some(f32::INFINITY));
        let text = if style.caps {
            text.to_uppercase()
        } else {
            text.to_string()
        };
        buffer.set_text(system, &text, &attrs(style), Shaping::Advanced, None);
        buffer.shape_until_scroll(system, false);
        let mut line = Line {
            glyphs: Vec::new(),
            width: 0.0,
            baseline: 0.0,
        };
        for (index, run) in buffer.layout_runs().enumerate() {
            if index == 0 {
                line.baseline = run.line_y;
            }
            line.glyphs.extend_from_slice(run.glyphs);
            line.width = line.width.max(run.line_w);
        }
        line
    }

    /// The pixels of the glyph `key`; `None` for one with none, like a
    /// space.
    pub(crate) fn raster(&self, key: CacheKey) -> Option<GlyphImage> {
        let system = &mut *self.system.borrow_mut();
        let image = self.swash.borrow_mut().get_image_uncached(system, key)?;
        let (width, height) = (image.placement.width, image.placement.height);
        if width == 0 || height == 0 {
            return None;
        }
        let alpha = match image.content {
            SwashContent::Mask => image.data,
            // A colour glyph (an emoji) is drawn as its shape.
            SwashContent::Color => image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            SwashContent::SubpixelMask => image
                .data
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| p[0].max(p[1]).max(p[2]))
                .collect(),
        };
        Some(GlyphImage {
            left: image.placement.left,
            top: image.placement.top,
            width,
            height,
            alpha,
        })
    }

    fn width(&self, text: &str, style: &TextStyle) -> f32 {
        let key = (text.to_string(), style.size.to_bits(), face_code(style));
        if let Some(width) = self.widths.borrow().get(&key) {
            return *width;
        }
        let width = self.shape(text, style, 1.0).width;
        let mut widths = self.widths.borrow_mut();
        if widths.len() >= MOST_WIDTHS {
            widths.clear();
        }
        widths.insert(key, width);
        width
    }
}

impl zui::layout::TextMeasure for Fonts {
    fn text(&self, text: &str, style: &TextStyle) -> Size {
        Size::new(self.width(text, style), style.size * style.line)
    }

    fn icon(&self, style: &TextStyle) -> Size {
        let side = style.size * style.line;
        Size::new(side, side)
    }
}

/// The face of `style` as cosmic-text finds it.
fn attrs(style: &TextStyle) -> Attrs<'static> {
    let family = match style.family {
        Family::Sans => "Inter",
        Family::Mono => "Geist Mono",
    };
    let weight = match style.weight {
        Weight::Regular => FontWeight::NORMAL,
        Weight::Medium => FontWeight::MEDIUM,
        Weight::Bold => FontWeight::BOLD,
    };
    Attrs::new().family(FontFamily::Name(family)).weight(weight)
}

/// Family, weight and caps in one byte, for the widths' key.
fn face_code(style: &TextStyle) -> u8 {
    let family = match style.family {
        Family::Sans => 0,
        Family::Mono => 1,
    };
    let weight = match style.weight {
        Weight::Regular => 0,
        Weight::Medium => 2,
        Weight::Bold => 4,
    };
    family | weight | (u8::from(style.caps) << 3)
}
