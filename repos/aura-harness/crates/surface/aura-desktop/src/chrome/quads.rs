//! The title bars painted through zui: each bar's node tree
//! ([`super::view`]) in the window theme, an agent's header bar on its
//! accent fill in the theme of the palette on the accent
//! ([`accent_palette`]). The quads are kept and painted again only when
//! the bars, the pointer, the grid's top or the atlas changed.

use super::{Chrome, Hit, Model};
use crate::geom::Size;
use crate::grid::Palette;
use crate::scene::Layers;
use crate::shapes::icon::line_width;
use crate::shapes::light_stroke;
use crate::tab_bar::unit;
use crate::text::TextSystem;
use zui::{Node, Rect};

/// How far toward the ink a label at rest on the accent goes: dark, a
/// step back from the shown tab's.
const MUTED_ON_ACCENT: f32 = 0.75;

/// How far toward the ink an outline at rest on the accent goes.
const FAINT_ON_ACCENT: f32 = 0.4;

/// How far toward the page a box under the pointer on the accent goes:
/// darker on a dark theme, lighter on a light one, the ink still clear on
/// it.
const HOVER_ON_ACCENT: f32 = 0.25;

/// What every section of the bars is laid out with.
pub(super) struct Pen {
    pub palette: Palette,
    /// Stroke thickness, and the tabs' accent border's
    /// ([`line_width`], shared with the title bar's numbered tabs)
    pub line: f32,
    /// Size of the glyphs in the window boxes
    pub unit: f32,
    /// How far down the window the grid starts
    pub top: f32,
    /// A grid cell's size, where the panels' borders are drawn
    pub cell: Size,
    /// The panels' border strokes' width
    pub border: f32,
}

impl Pen {
    /// This pen for drawing on an accent fill: everything in the
    /// palette's `on_accent` ([`accent_palette`]).
    fn on_accent(&self) -> Self {
        Self {
            palette: accent_palette(&self.palette),
            ..*self
        }
    }
}

/// `palette` for drawing on its accent: the text, the shown tab's edge
/// and anything lit in its `on_accent`; labels and outlines at rest that
/// ink a step lighter; and a box under the pointer the accent moved
/// toward the page.
pub(super) fn accent_palette(palette: &Palette) -> Palette {
    let (accent, ink) = (palette.accent, palette.on_accent);
    Palette {
        fg: ink,
        text: ink,
        accent: ink,
        muted: accent.mix(ink, MUTED_ON_ACCENT),
        faint: accent.mix(ink, FAINT_ON_ACCENT),
        hover: accent.mix(palette.bg, HOVER_ON_ACCENT),
        ..*palette
    }
}

/// A painting of the bars.
pub(super) struct Painted {
    model: Model,
    hover: Option<Hit>,
    top: f32,
    /// The atlas's generation its glyphs are in
    generation: u64,
    layers: Layers,
}

/// What a bar's nodes are laid out in: the whole window.
const AREA: Rect = Rect::new(0.0, 0.0, 1.0e6, 1.0e6);

/// Paint `node` into `out` in the theme of `pen`'s palette.
fn draw(node: &Node, pen: &Pen, model: &Model, text: &mut TextSystem, out: &mut Layers) {
    let look = (&pen.palette, &model.metrics);
    crate::zui_paint::draw(node, AREA, look, text, out);
}

impl Chrome {
    /// What the bars are laid out with, the grid starting `top` pixels
    /// down the window; `None` before there is a model.
    pub(super) fn pen(&self, top: f32) -> Option<Pen> {
        let model = self.model.as_ref()?;
        Some(Pen {
            cell: model.metrics.cell,
            border: light_stroke(model.metrics.cell.width),
            palette: model.palette,
            line: line_width(&model.metrics),
            unit: unit(&model.metrics),
            top,
        })
    }

    /// The bars' quads, the grid starting `top` pixels down the window,
    /// added to `out`.
    pub fn quads(&self, text: &mut TextSystem, out: &mut Layers, top: f32) {
        let (Some(model), Some(base)) = (&self.model, self.pen(top)) else {
            return;
        };
        let generation = text.atlas().generation();
        let mut painted = self.painted.borrow_mut();
        let fresh = painted.as_ref().is_some_and(|painted| {
            painted.generation == generation
                && painted.hover == self.hover
                && painted.top.to_bits() == top.to_bits()
                && painted.model == *model
        });
        if !fresh {
            let mut layers = Layers::default();
            let on_accent = base.on_accent();
            for bar in &self.layout.bars {
                let pen = if bar.header {
                    draw(
                        &super::view::header_fill(bar, &base),
                        &base,
                        model,
                        text,
                        &mut layers,
                    );
                    &on_accent
                } else {
                    &base
                };
                let node = super::view::bar(bar, pen, self.hover);
                draw(&node, pen, model, text, &mut layers);
            }
            *painted = Some(Painted {
                model: model.clone(),
                hover: self.hover,
                top,
                generation: text.atlas().generation(),
                layers,
            });
        }
        if let Some(painted) = painted.as_ref() {
            out.under.extend_from_slice(&painted.layers.under);
            out.over.extend_from_slice(&painted.layers.over);
        }
    }
}

#[cfg(test)]
pub(super) use adapters::*;

/// Pieces of the bars painted alone, for tests that look at one.
#[cfg(test)]
mod adapters {
    use super::*;
    use crate::geom::Rectangle;
    use crate::scene::Quad;
    use aura_ui_terminal::{PaneTab, TitleStyle};
    use zui::paint::Item;

    /// The colour of the first text `node` paints with `pen`, and its
    /// quads under the text.
    fn painted(node: &Node, pen: &Pen, metrics: &crate::grid::Metrics) -> (Vec<Quad>, [u8; 4]) {
        crate::text::with(|text| {
            let mut layers = Layers::default();
            let frame =
                crate::zui_paint::draw(node, AREA, (&pen.palette, metrics), text, &mut layers);
            let ink = frame.list.items.iter().find_map(|item| match item {
                Item::Text { color, .. } | Item::Icon { color, .. } => Some(color.to_array()),
                _ => None,
            });
            (layers.under, ink.unwrap_or_default())
        })
    }

    impl super::super::tabs::TabStrip {
        /// `tab`'s box at `rect` as drawn, `hover` under the pointer,
        /// added to `out`; the ink of its label.
        pub(in crate::chrome) fn tab_box(
            &self,
            out: &mut Vec<Quad>,
            rect: Rectangle,
            (tab, hover): (PaneTab, Option<PaneTab>),
            pen: &Pen,
        ) -> [u8; 4] {
            let label = super::super::tabs::Labelled {
                rect: Rectangle {
                    y: rect.y - pen.top,
                    ..rect
                },
                text: "TAB".to_string(),
                tab,
            };
            let nodes = super::super::view::tab_nodes(self, &label, hover, pen);
            let metrics = crate::grid::Metrics::new(14.0);
            let (quads, ink) = painted(&Node::stack().children(nodes), pen, &metrics);
            out.extend(quads);
            ink
        }
    }

    /// An icon button's box at `rect`, `(on, over)`, as drawn with an
    /// icon in it, added to `out`; the ink of the icon.
    pub fn icon_box(
        out: &mut Vec<Quad>,
        rect: Rectangle,
        lit: (bool, bool),
        palette: &Palette,
    ) -> [u8; 4] {
        let pen = pen_of(palette, 1.0);
        let nodes = super::super::view::icon_box(rect, lit, ("add", Rect::default()), &pen);
        let metrics = crate::grid::Metrics::new(14.0);
        let (quads, ink) = painted(&Node::stack().children(nodes), &pen, &metrics);
        out.extend(quads);
        ink
    }

    fn pen_of(palette: &Palette, line: f32) -> Pen {
        Pen {
            palette: *palette,
            line,
            unit: 8.0,
            top: 0.0,
            cell: Size::new(8.0, 17.0),
            border: 1.0,
        }
    }

    /// A title's box at `rect` in `style` as drawn, added to `out`; the
    /// ink of the title.
    pub fn title_box_quads(
        out: &mut Vec<Quad>,
        rect: Rectangle,
        style: TitleStyle,
        (palette, line): (&Palette, f32),
    ) -> [u8; 4] {
        let pen = pen_of(palette, line);
        let title = super::super::Boxed {
            rect,
            text: "TITLE".to_string(),
            style,
        };
        let bar = super::super::BarLayout {
            pane: aura_ui_terminal::Pane::Chat,
            rect,
            header: false,
            title: Some(title),
            tabs: super::super::tabs::TabStrip::default(),
            info: None,
            close: None,
            expand: None,
            scope: None,
            plan: None,
            end: aura_ui_terminal::BarEnd::Shown,
        };
        let metrics = crate::grid::Metrics::new(14.0);
        let (quads, ink) = painted(&super::super::view::bar(&bar, &pen, None), &pen, &metrics);
        out.extend(quads);
        ink
    }
}
