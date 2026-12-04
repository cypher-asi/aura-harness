//! The title bars as quads.

use super::{BarLayout, Boxed, Chrome, Hit, Info, PLAN};
use crate::geom::{rgba, Color, Point, Rectangle};
use crate::grid::Palette;
use crate::scene::{fill, fill_round, Layers, Quad};
use crate::shapes::icon::{boxed_size, icon_in};
use crate::tab_bar::{
    label_size,
    quads::{cross, outline},
    unit,
};
use crate::text::{Align, Face, Label, Shaping, TextSystem, LABEL_LINE_EM};
use aura_ui::design::ICON_BUTTON_RADIUS;
use aura_ui_terminal::{Icon, SideScope, TitleStyle};

/// What every section of the bars is drawn with.
pub(super) struct Pen {
    pub palette: Palette,
    /// Stroke thickness
    pub line: f32,
    /// Size of the glyphs in the window boxes
    pub unit: f32,
    /// How far down the window the grid starts
    pub top: f32,
    pub plain: Label<'static>,
}

impl Chrome {
    /// What the bars are drawn with, the grid starting `top` pixels down
    /// the window; `None` before there is a model.
    pub(super) fn pen(&self, top: f32) -> Option<Pen> {
        let model = self.model.as_ref()?;
        let size = label_size(&model.metrics);
        Some(Pen {
            palette: model.palette,
            line: (model.metrics.font_size / 14.0).round().max(1.0),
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
        let Some(pen) = self.pen(top) else {
            return;
        };
        for bar in &self.layout.bars {
            if let Some(title) = &bar.title {
                title_quads(&pen, title, text, out);
            }
            let hover = match self.hover {
                Some(Hit::Tab(tab)) => Some(tab),
                _ => None,
            };
            bar.tabs.quads(&pen, hover, text, out);
            if let Some(info) = &bar.info {
                info_quads(&pen, info, text, out);
            }
            if let Some(rect) = bar.close {
                self.close_quads(&pen, bar, rect, text, out);
            }
            if let Some(scope) = bar.scope {
                self.scope_quads(&pen, bar, scope, text, out);
            }
            if let Some(expand) = bar.expand {
                self.expand_quads(&pen, bar, expand, (text, out));
            }
            if let Some(plan) = bar.plan {
                self.plan_quads(&pen, bar, plan, (text, out));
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

/// The ink of an agent's header, on the accent: near black, whatever the
/// theme, as the accents are all bright.
pub(super) fn header_ink() -> Color {
    Color::from_rgb8(0x1a, 0x1a, 0x1a)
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
/// gray; or, for an agent's header, filled with the accent and no edge,
/// the name in [`header_ink`]. Gives the ink of the title.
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
        TitleStyle::AgentHeader => {
            fill(out, rect.x, rect.y, rect.width, rect.height, palette.accent);
            header_ink()
        }
    }
}

/// The panel's info, right-aligned at the bar's end.
fn info_quads(pen: &Pen, info: &Info, text: &mut TextSystem, out: &mut Layers) {
    let end = Point::new(info.end.x, info.end.y + pen.top);
    let label = Label {
        text: &info.text,
        align: Align::Right,
        color: rgba(info.color),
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
