//! The title bars as quads.

use super::{BarLayout, Boxed, Chrome, Hit, Info, PLAN};
use crate::geom::{rgba, Color, Point, Rectangle, Size};
use crate::grid::Palette;
use crate::scene::{fill, fill_round, Layers, Quad};
use crate::shapes::icon::{boxed_size, icon_in, line_width};
use crate::shapes::light_stroke;
use crate::tab_bar::{label_size, unit};
use crate::text::{Align, Face, Label, Shaping, TextSystem, LABEL_LINE_EM};
use crate::zui_paint::glyphs::{cross, outline};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::{Icon, SideScope, TitleStyle};

/// How far toward the ink a label at rest on the accent goes: dark, a
/// step back from the shown tab's.
const MUTED_ON_ACCENT: f32 = 0.75;

/// How far toward the ink an outline at rest on the accent goes.
const FAINT_ON_ACCENT: f32 = 0.4;

/// How far toward the page a box under the pointer on the accent goes:
/// darker on a dark theme, lighter on a light one, the ink still clear on
/// it.
const HOVER_ON_ACCENT: f32 = 0.25;

/// What every section of the bars is drawn with.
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
    pub plain: Label<'static>,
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

impl Chrome {
    /// What the bars are drawn with, the grid starting `top` pixels down
    /// the window; `None` before there is a model.
    pub(super) fn pen(&self, top: f32) -> Option<Pen> {
        let model = self.model.as_ref()?;
        let size = label_size(&model.metrics);
        Some(Pen {
            cell: model.metrics.cell,
            border: light_stroke(model.metrics.cell.width),
            palette: model.palette,
            line: line_width(&model.metrics),
            unit: unit(&model.metrics),
            top,
            plain: Label {
                text: "",
                face: Face::mono(false),
                size,
                line_height: size * LABEL_LINE_EM,
                shaping: Shaping::Advanced,
                align: Align::Center,
                middle: true,
                color: [0; 4],
                on_row: false,
            },
        })
    }

    /// The bars' quads, the grid starting `top` pixels down the
    /// window.
    pub fn quads(&self, text: &mut TextSystem, out: &mut Layers, top: f32) {
        let Some(base) = self.pen(top) else {
            return;
        };
        let on_accent = base.on_accent();
        for bar in &self.layout.bars {
            let pen = if bar.header {
                header_fill(&base, bar.rect, &mut out.under);
                &on_accent
            } else {
                &base
            };
            if let Some(title) = &bar.title {
                title_quads(pen, title, text, out);
            }
            let hover = match self.hover {
                Some(Hit::Tab(tab)) => Some(tab),
                _ => None,
            };
            bar.tabs.quads(pen, hover, text, out);
            if let Some(info) = &bar.info {
                let color = if bar.header {
                    pen.palette.on_accent
                } else {
                    info.color
                };
                info_quads(pen, (info, color), text, out);
            }
            if let Some(rect) = bar.close {
                self.close_quads(pen, bar, rect, text, out);
            }
            if let Some(scope) = bar.scope {
                self.scope_quads(pen, bar, scope, text, out);
            }
            if let Some(expand) = bar.expand {
                self.expand_quads(pen, bar, expand, (text, out));
            }
            if let Some(plan) = bar.plan {
                self.plan_quads(pen, bar, plan, (text, out));
            }
        }
    }

    /// The close box and its cross.
    fn close_quads(
        &self,
        pen: &Pen,
        bar: &BarLayout,
        mut rect: Rectangle,
        text: &mut TextSystem,
        out: &mut Layers,
    ) {
        rect.y += pen.top;
        let over = self.hover == Some(Hit::Close(bar.pane));
        let ink = icon_box(&mut out.under, rect, (false, over), &pen.palette);
        let arm = (pen.unit * 0.55).round();
        let middle = Point::new(rect.center_x(), rect.center_y());
        cross(text, out, middle, (arm, pen.line), ink);
    }

    /// The `*` box and its label.
    fn scope_quads(
        &self,
        pen: &Pen,
        bar: &BarLayout,
        scope: (Rectangle, bool),
        text: &mut TextSystem,
        out: &mut Layers,
    ) {
        let (mut rect, on) = scope;
        rect.y += pen.top;
        let lit = (on, self.hover == Some(Hit::Scope(bar.pane)));
        let ink = icon_box(&mut out.under, rect, lit, &pen.palette);
        let label = Label {
            text: SideScope::BUTTON,
            color: rgba(ink),
            ..pen.plain
        };
        text.write(
            &mut out.over,
            &label,
            Point::new(rect.center_x(), rect.center_y()),
        );
    }

    /// The PLAN box and its label, lit like the `*` box under the
    /// pointer.
    fn plan_quads(
        &self,
        pen: &Pen,
        bar: &BarLayout,
        mut rect: Rectangle,
        (text, out): (&mut TextSystem, &mut Layers),
    ) {
        rect.y += pen.top;
        let over = self.hover == Some(Hit::Plan(bar.pane));
        let ink = tab_box(&mut out.under, rect, (false, over), &pen.palette, pen.line);
        let label = Label {
            text: PLAN,
            color: rgba(ink),
            ..pen.plain
        };
        text.write(
            &mut out.over,
            &label,
            Point::new(rect.center_x(), rect.center_y()),
        );
    }

    /// The expand box and its icon: Maximize, or Restore while expanded.
    fn expand_quads(
        &self,
        pen: &Pen,
        bar: &BarLayout,
        expand: (Rectangle, bool),
        (text, out): (&mut TextSystem, &mut Layers),
    ) {
        let (mut rect, expanded) = expand;
        rect.y += pen.top;
        let over = self.hover == Some(Hit::Expand(bar.pane));
        let ink = icon_box(&mut out.under, rect, (false, over), &pen.palette);
        let icon = if expanded {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let size = boxed_size(rect, pen.line);
        icon_in(
            &mut out.under,
            text.atlas_mut(),
            icon,
            rect,
            size,
            rgba(ink),
        );
    }
}

/// An agent's header bar, `rect` inside its frame, filled with the
/// accent out to the outer edges of the frame's top and side strokes and
/// down to the body's top rule, which stays as the line under it. The
/// edges are worked out as the grid places a border's stroke
/// (`shapes::center`), so the fill meets them to the pixel.
fn header_fill(pen: &Pen, rect: Rectangle, out: &mut Vec<Quad>) {
    let (cell, t) = (pen.cell, pen.border);
    let left = stroke_edge(rect.x, cell.width, t);
    let right = stroke_edge(rect.x + rect.width, cell.width, t) + t;
    let top = stroke_edge(rect.y + pen.top, cell.height, t);
    let bottom = stroke_edge(rect.y + rect.height + pen.top, cell.height, t);
    fill(
        out,
        left,
        top,
        right - left,
        bottom - top,
        pen.palette.accent,
    );
}

/// The first pixel of a stroke `t` wide drawn across the middle of the
/// cell `size` long whose middle is at `middle`: the cell starts on a
/// whole pixel, the stroke on the whole pixel nearest its middle.
fn stroke_edge(middle: f32, size: f32, t: f32) -> f32 {
    let start = (middle - size / 2.0).round();
    (start + size / 2.0 - t / 2.0).round()
}

/// A title, in its faint box or as an agent's header.
fn title_quads(pen: &Pen, title: &Boxed, text: &mut TextSystem, out: &mut Layers) {
    let mut rect = title.rect;
    rect.y += pen.top;
    let ink = title_box_quads(&mut out.under, rect, title.style, (&pen.palette, pen.line));
    let label = Label {
        text: &title.text,
        color: rgba(ink),
        ..pen.plain
    };
    let middle = Point::new(rect.center_x(), rect.center_y());
    text.write(&mut out.over, &label, middle);
}

/// A title's box at `rect`: outlined faintly, the title in the content
/// gray; or, for an agent's header, no box at all, as the whole bar is
/// on the accent ([`header_fill`]), the name in the palette's
/// `on_accent`. Gives the ink of the title.
pub(super) fn title_box_quads(
    out: &mut Vec<Quad>,
    rect: Rectangle,
    style: TitleStyle,
    (palette, line): (&Palette, f32),
) -> Color {
    match style {
        TitleStyle::Boxed => {
            outline(out, rect, palette.faint, line);
            palette.text
        }
        TitleStyle::AgentHeader => palette.on_accent,
    }
}

/// The panel's info in `color`, right-aligned at the bar's end.
fn info_quads(pen: &Pen, (info, color): (&Info, Color), text: &mut TextSystem, out: &mut Layers) {
    let end = Point::new(info.end.x, info.end.y + pen.top);
    let label = Label {
        text: &info.text,
        align: Align::Right,
        color: rgba(color),
        ..pen.plain
    };
    text.write(&mut out.over, &label, end);
}

/// An icon button's box in a bar, the design system's square with no
/// border and corners rounded to [`ICON_BUTTON_RADIUS`], as the window's
/// title bar draws its boxes: the close, expand
/// and `*` boxes and the icon tabs. Filled while the pointer is over it
/// unless it is `on` (the tab shown, the `*` box switched on). Gives the
/// ink of what is drawn in it: the accent while on, the content gray
/// under the pointer, muted at rest. The labelled tabs are drawn by
/// `tabs::TabStrip`.
pub(super) fn icon_box(
    out: &mut Vec<Quad>,
    rect: Rectangle,
    (on, over): (bool, bool),
    palette: &Palette,
) -> Color {
    if on {
        return palette.accent;
    }
    if over {
        let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
        fill_round(out, x, y, w, h, palette.hover, ICON_BUTTON_RADIUS);
        return palette.fg;
    }
    palette.muted
}

/// A labelled box lit like a tab, the PLAN box: outlined in the accent
/// while `shown`, with the label in the content gray; shaded under the
/// pointer; otherwise outlined faintly with a muted label. Gives the ink
/// of what is drawn in it. The tabs themselves are drawn by
/// `tabs::TabStrip`, the icon boxes by [`icon_box`].
pub(super) fn tab_box(
    out: &mut Vec<Quad>,
    rect: Rectangle,
    (shown, over): (bool, bool),
    palette: &Palette,
    line: f32,
) -> Color {
    if shown {
        outline(out, rect, palette.accent, line);
        return palette.text;
    }
    if over {
        fill(out, rect.x, rect.y, rect.width, rect.height, palette.hover);
    }
    outline(out, rect, palette.faint, line);
    palette.muted
}
