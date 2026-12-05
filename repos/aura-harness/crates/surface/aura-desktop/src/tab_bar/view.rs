//! The title bar's node tree: every box placed where [`Layout`] put it,
//! so a click lands on what is drawn, each glyph on the whole pixels the
//! bar always drew it on.

use super::{unit, Hit, Layout, Model, Row, BRAND, CONTROLS};
use crate::geom::Rectangle;
use crate::shapes::icon::{boxed_size, line_width};
use crate::zui_paint::{glyphs, icon_square, within};
use unicode_width::UnicodeWidthStr;
use zui::component::{CrossAlign, Cursor, Justify};
use zui::{Key, Node, Rect, State};

/// The names of the bar's icons ([`aura_ui::zui_look::icon_name`]).
pub const ADD: &str = "add";
pub const MENU: &str = "menu";
pub const POWER: &str = "power";

/// The key of the box `hit` names.
pub fn key(hit: Hit) -> Key {
    match hit {
        Hit::Tab(index) => Key::new("bar/tab").child(index),
        Hit::Overview => Key::new("bar/overview"),
        Hit::New => Key::new("bar/new"),
        Hit::SideToggle => Key::new("bar/side-toggle"),
        Hit::Minimize => Key::new("bar/minimize"),
        Hit::Maximize => Key::new("bar/maximize"),
        Hit::Power => Key::new("bar/power"),
    }
}

fn rect(rect: Rectangle) -> Rect {
    Rect::new(rect.x, rect.y, rect.width, rect.height)
}

/// The square of the minimize and maximize glyphs: `arm` from the box's
/// middle each way and a stroke more.
fn control_square(rect: Rectangle, (arm, line): (f32, f32)) -> Rect {
    let (cx, cy) = (rect.center_x().round(), rect.center_y().round());
    within(rect, (cx - arm, cy - arm, 2.0 * arm + line))
}

/// The overview glyph's square: about three quarters of an icon across.
fn grid_square(rect: Rectangle, line: f32) -> Rect {
    let size = boxed_size(rect, line);
    let gap = glyphs::grid_gap(line);
    let side = ((size * 0.75 - gap) / 2.0).round().max(2.0 * line + 1.0);
    let whole = 2.0 * side + gap;
    let left = (rect.center_x() - whole / 2.0).round();
    let top = (rect.center_y() - whole / 2.0).round();
    within(rect, (left, top, whole))
}

/// What a bar is drawn from.
pub struct Look<'a> {
    pub model: &'a Model,
    pub layout: &'a Layout,
    pub hover: Option<Hit>,
}

impl Look<'_> {
    /// An icon box for `hit` at `rect`, holding `glyph` in `square`.
    fn icon_box(&self, hit: Hit, at: Rectangle, (glyph, square): (&'static str, Rect)) -> Node {
        Node::stack()
            .key(key(hit))
            .class("title-box")
            .state(State::Hover, self.hover == Some(hit))
            .place(rect(at))
            .hit(Cursor::Pointer)
            .child(Node::icon(glyph).place(square))
    }

    /// The numbered tab `index` at `at`.
    fn tab(&self, index: usize, at: Rectangle) -> Node {
        let front = index == self.model.front;
        let item = &self.model.items[index];
        let mut tab = Node::stack()
            .key(key(Hit::Tab(index)))
            .class("title-tab")
            .variant_if("front", front)
            .state(State::Hover, !front && self.hover == Some(Hit::Tab(index)))
            .place(rect(at))
            .hit(Cursor::Pointer)
            .child(
                Node::text(item.label.clone())
                    .class("title-label")
                    .fill_width()
                    .fill_height(),
            );
        if front {
            tab = tab.child(
                Node::column()
                    .fill_width()
                    .fill_height()
                    .child(Node::spacer())
                    .child(Node::column().class("title-underline").fill_width()),
            );
        }
        if item.busy {
            tab = tab.child(
                Node::stack()
                    .class("title-dot-corner")
                    .fill_width()
                    .fill_height()
                    .justify(Justify::End)
                    .align(CrossAlign::Start)
                    .child(Node::stack().class("title-dot")),
            );
        }
        tab
    }

    /// The title, its middle where the layout put it.
    fn title(&self) -> Option<Node> {
        let title = self.layout.title.as_ref()?;
        let half = (title.rect.width / 2.0).floor();
        let at = Rect::new(
            title.center - half,
            title.rect.y,
            2.0 * half,
            title.rect.height,
        );
        Some(Node::text(title.text.clone()).class("title-text").place(at))
    }

    /// The whole bar.
    #[allow(clippy::cast_precision_loss)]
    pub fn view(&self) -> Node {
        let metrics = &self.model.metrics;
        let (line, unit) = (line_width(metrics), unit(metrics));
        let arm = (unit * 0.55).round();
        let row = Row::of(metrics);
        let layout = self.layout;
        let brand = Rect::new(
            layout.brand.x,
            row.top,
            BRAND.width() as f32 * unit,
            row.height,
        );
        let mut bar = Node::stack()
            .class("title-bar")
            .child(Node::text(BRAND).class("title-brand").place(brand));
        for (index, at) in layout.tabs.iter().enumerate() {
            bar = bar.child(self.tab(index, *at));
        }
        let overview = (glyphs::OVERVIEW, grid_square(layout.overview, line));
        let open = self.model.overview;
        bar = bar
            .child(
                self.icon_box(Hit::Overview, layout.overview, overview)
                    .state(State::Open, open),
            )
            .child(self.icon_box(Hit::New, layout.plus, add(layout.plus, line)))
            .children(self.title());
        let menu = (MENU, icon_square(layout.side_toggle, line));
        bar = bar.child(self.icon_box(Hit::SideToggle, layout.side_toggle, menu));
        for (at, control) in layout.controls.iter().zip(CONTROLS) {
            let glyph = match control {
                Hit::Minimize => (glyphs::MINIMIZE, control_square(*at, (arm, line))),
                Hit::Maximize => (glyphs::MAXIMIZE, control_square(*at, (arm, line))),
                _ => (POWER, icon_square(*at, line)),
            };
            bar = bar.child(self.icon_box(control, *at, glyph));
        }
        bar
    }
}

/// The `+` box's glyph: Carbon's plus.
fn add(at: Rectangle, line: f32) -> (&'static str, Rect) {
    (ADD, icon_square(at, line))
}
