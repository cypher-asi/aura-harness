//! The strip above the grid, which is also the window's title bar: AURA,
//! a small box per tab holding its number, the one in front filled with
//! the accent border along its bottom, as thick as the one under the
//! panel bars' shown channel tab, and a dot in the corner of a tab whose
//! agent works, a `+` box after the last, the name of what the tab in
//! front shows in the middle, and at the right end the hamburger box that
//! hides or shows the right column, the minimize and maximize boxes, and
//! right of those the power box, which opens the power menu (Shut down,
//! Restart, Force quit). The model, its thinking level and the account's
//! slug are not here: the status line under the chat input shows them.
//! The bar has no close box: the system's close command and
//! the power menu quit. No box is outlined: the pointer fills the one it
//! is over, an icon box with its corners rounded
//! (`aura_ui::design::ICON_BUTTON_RADIUS`), a numbered tab square.
//!
//! The bar is a zui component of the app (`repos/zui/docs/design.md`):
//! this module is its logic, one [`Layout`] placing the boxes for both
//! the pointer and the view ([`view`]), so a click lands on what is
//! drawn; [`style`] is its look. [`Bar`] keeps the bar shown and paints
//! it through `zui_paint`, again only when it changed.
//!
//! Between the last numbered tab and `+` is the overview box, a grid of
//! four squares, which zooms out to a row of every desktop
//! (`shell::overview`, `docs/desktop-overview.md`); it is filled as the
//! front tab is while the overview is open.

// Label lengths become pixel widths.
#![allow(clippy::cast_precision_loss)]

pub mod style;
mod view;

use crate::geom::{Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::text::TextSystem;
use crate::theme;
use std::cell::RefCell;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Label characters of padding on each side of a label.
const SIDE: f32 = 1.0;
/// Narrowest title or status worth drawing, in label characters.
const MIN_TITLE: f32 = 8.0;
/// The name at the bar's left end.
const BRAND: &str = "AURA";

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    /// The box that opens and closes the overview of every desktop.
    Overview,
    /// The `+` box.
    New,
    /// The hamburger box, which hides or shows the right column.
    SideToggle,
    Minimize,
    Maximize,
    /// The power box, which opens the power menu.
    Power,
}

/// The window boxes, left to right.
const CONTROLS: [Hit; 3] = [Hit::Minimize, Hit::Maximize, Hit::Power];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The tab's number.
    pub label: String,
    /// Whether an agent of the tab is working, shown as a dot in the
    /// tab's corner, never as the front tab's border.
    pub busy: bool,
}

/// Everything the bar's look depends on, besides the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub items: Vec<Item>,
    pub front: usize,
    /// What the tab in front shows, for the middle of the bar.
    pub title: String,
    /// Left edge and width of the grid below, which the bar lines up with.
    pub x: f32,
    pub width: f32,
    pub metrics: Metrics,
    pub palette: Palette,
    /// Whether the overview of every desktop is open.
    pub overview: bool,
}

/// Height of the bar at this font size, in whole pixels.
pub fn height(metrics: &Metrics) -> f32 {
    // The same space above the boxes as beside the grid.
    metrics.pad + box_height(metrics)
}

/// Side of a window box, and of the hamburger box: the design system's
/// icon-button square.
pub(crate) fn box_height(metrics: &Metrics) -> f32 {
    aura_ui::design::icon_button_side(metrics.cell.height)
}

pub(crate) fn label_size(metrics: &Metrics) -> f32 {
    (metrics.font_size * 0.85).round()
}

/// Advance of one label character.
pub(crate) fn unit(metrics: &Metrics) -> f32 {
    theme::cell_size(label_size(metrics)).width
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    /// Where AURA starts, on the middle of the boxes
    brand: Point,
    tabs: Vec<Rectangle>,
    overview: Rectangle,
    plus: Rectangle,
    /// The name of what the tab in front shows, when there is room for it.
    title: Option<Title>,
    side_toggle: Rectangle,
    /// The window boxes, in the order of [`CONTROLS`].
    controls: [Rectangle; CONTROLS.len()],
}

#[derive(Debug, Clone, PartialEq)]
struct Title {
    /// The room between the `+` box and the hamburger
    rect: Rectangle,
    /// What the tab in front shows, cut to fit
    text: String,
    /// Middle of the text: the middle of the bar, unless the text would
    /// then cross the room's left edge
    center: f32,
}

/// The sizes the bar's boxes are laid out with.
struct Row {
    unit: f32,
    height: f32,
    gap: f32,
    top: f32,
}

impl Row {
    fn of(metrics: &Metrics) -> Self {
        let unit = unit(metrics);
        Self {
            unit,
            height: box_height(metrics),
            gap: (unit * 0.4).round().max(2.0),
            top: metrics.pad,
        }
    }

    /// A box from `x` to `x + width`, on whole pixels.
    fn boxed(&self, x: f32, width: f32) -> Rectangle {
        let (left, right) = (x.round(), (x + width).round());
        Rectangle::new(
            Point::new(left, self.top),
            Size::new(right - left, self.height),
        )
    }

    /// The middle of the boxes, down.
    fn middle(&self) -> f32 {
        self.top + self.height / 2.0
    }
}

impl Layout {
    /// Boxes for `model`, left to right: AURA, the tabs and `+`; the
    /// window boxes at the right end with the hamburger before them; the
    /// title in the room left between.
    pub fn of(model: &Model) -> Self {
        let row = Row::of(&model.metrics);
        let (unit, height, gap) = (row.unit, row.height, row.gap);

        let brand = Point::new(model.x.round(), row.middle());
        let mut x = model.x + (BRAND.width() as f32 + SIDE) * unit + gap;
        let mut tabs = Vec::with_capacity(model.items.len());
        for item in &model.items {
            let width = (item.label.width() as f32 + 2.0 * SIDE) * unit;
            tabs.push(row.boxed(x, width.max(height)));
            x = tabs.last().map_or(x, |tab| tab.x + tab.width) + gap;
        }
        let overview = row.boxed(x, height);
        x = overview.x + overview.width + gap;
        let plus = row.boxed(x, height);
        x = plus.x + plus.width + gap;

        let mut controls = [Rectangle::default(); CONTROLS.len()];
        let mut right = model.x + model.width;
        for control in controls.iter_mut().rev() {
            *control = row.boxed(right - height, height);
            right = control.x - gap;
        }
        let side_toggle = row.boxed(right - height, height);
        right = side_toggle.x - gap;

        Self {
            brand,
            tabs,
            overview,
            plus,
            title: title(model, &row, (x, right)),
            side_toggle,
            controls,
        }
    }

    /// The window boxes win over tabs that run under them.
    pub fn hit(&self, at: Point) -> Option<Hit> {
        let control = self.controls.iter().position(|rect| rect.contains(at));
        let tab = || self.tabs.iter().position(|tab| tab.contains(at));
        control
            .map(|index| CONTROLS[index])
            .or_else(|| self.side_toggle.contains(at).then_some(Hit::SideToggle))
            .or_else(|| tab().map(Hit::Tab))
            .or_else(|| self.overview.contains(at).then_some(Hit::Overview))
            .or_else(|| self.plus.contains(at).then_some(Hit::New))
    }

    /// The tab whose place a tab dragged to `x` takes: the box `x` is
    /// over, or the one at that end of the row past either end. A gap
    /// counts with the box before it.
    pub fn slot(&self, x: f32) -> Option<usize> {
        if self.tabs.is_empty() {
            return None;
        }
        let after = self.tabs.iter().take_while(|tab| tab.x <= x).count();
        Some(after.saturating_sub(1))
    }

    #[cfg(test)]
    fn rect(&self, hit: Hit) -> Option<Rectangle> {
        match hit {
            Hit::Tab(index) => self.tabs.get(index).copied(),
            Hit::Overview => Some(self.overview),
            Hit::New => Some(self.plus),
            Hit::SideToggle => Some(self.side_toggle),
            Hit::Minimize => Some(self.controls[0]),
            Hit::Maximize => Some(self.controls[1]),
            Hit::Power => Some(self.controls[2]),
        }
    }
}

/// The title in the room from `span.0` to `span.1`, in the middle of the
/// bar when it fits there.
fn title(model: &Model, row: &Row, span: (f32, f32)) -> Option<Title> {
    let (x, right) = span;
    let (room, unit) = (right - x, row.unit);
    (room >= MIN_TITLE * unit).then(|| {
        let rect = row.boxed(x, room);
        let text = fit(&model.title, cells_in(room - 2.0 * SIDE * unit, unit));
        let half = text.width() as f32 * unit / 2.0;
        let lowest = rect.x + SIDE * unit + half;
        let highest = (rect.x + rect.width - SIDE * unit - half).max(lowest);
        let center = (model.x + model.width / 2.0).clamp(lowest, highest).round();
        Title { rect, text, center }
    })
}

/// Whole label characters that fit in `space` pixels.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn cells_in(space: f32, unit: f32) -> usize {
    (space / unit + 0.01).floor().max(0.0) as usize
}

/// The start of `label` that fits in `cells` columns.
fn prefix(label: &str, cells: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in label.chars() {
        let width = c.width().unwrap_or(0);
        if used + width > cells {
            break;
        }
        used += width;
        out.push(c);
    }
    out
}

/// `label` cut to `cells` columns, ending in `..` when cut.
pub(crate) fn fit(label: &str, cells: usize) -> String {
    if label.width() <= cells {
        return label.to_string();
    }
    let mut out = prefix(label, cells.saturating_sub(2));
    if cells >= 3 {
        out.push_str("..");
    }
    out
}

/// What the bar is laid out in: the window's top, as wide as the grid
/// with its margins.
fn area(model: &Model) -> zui::Rect {
    zui::Rect::new(
        0.0,
        0.0,
        2.0 * model.x + model.width,
        height(&model.metrics),
    )
}

/// The bar as it is shown, and what the pointer is over.
#[derive(Default)]
pub struct Bar {
    model: Option<Model>,
    layout: Layout,
    hover: Option<Hit>,
    /// The quads last painted, and what they were painted for
    painted: RefCell<Option<Painted>>,
}

/// A painting of the bar.
struct Painted {
    model: Model,
    hover: Option<Hit>,
    /// The atlas's generation its glyphs are in
    generation: u64,
    layers: Layers,
}

impl Bar {
    /// Show `model`, with the pointer at `pointer` when it is over the bar.
    pub fn update(&mut self, model: Model, pointer: Option<Point>) {
        if self.model.as_ref() != Some(&model) {
            self.layout = Layout::of(&model);
            self.model = Some(model);
        }
        self.point(pointer);
    }

    /// The pointer is at `pointer`, when it is over the bar.
    pub fn point(&mut self, pointer: Option<Point>) {
        self.hover = pointer.and_then(|at| self.layout.hit(at));
    }

    /// What the pointer was over at the last [`Self::update`].
    pub const fn hover(&self) -> Option<Hit> {
        self.hover
    }

    /// The bar's quads, from the top of the window, added to `out`.
    pub fn quads(&self, text: &mut TextSystem, out: &mut Layers) {
        let Some(model) = &self.model else {
            return;
        };
        let generation = text.atlas().generation();
        let mut painted = self.painted.borrow_mut();
        let fresh = painted.as_ref().is_some_and(|painted| {
            painted.generation == generation
                && painted.hover == self.hover
                && painted.model == *model
        });
        if !fresh {
            let look = view::Look {
                model,
                layout: &self.layout,
                hover: self.hover,
            };
            let mut layers = Layers::default();
            let look_of = (&model.palette, &model.metrics);
            crate::zui_paint::draw(&look.view(), area(model), look_of, text, &mut layers);
            *painted = Some(Painted {
                model: model.clone(),
                hover: self.hover,
                generation: text.atlas().generation(),
                layers,
            });
        }
        if let Some(painted) = painted.as_ref() {
            out.under.extend_from_slice(&painted.layers.under);
            out.over.extend_from_slice(&painted.layers.over);
        }
    }

    /// See [`Layout::slot`].
    pub fn slot(&self, x: f32) -> Option<usize> {
        self.layout.slot(x)
    }

    /// The middle of the box `hit` names, if it is drawn.
    #[cfg(test)]
    pub fn spot(&self, hit: Hit) -> Option<Point> {
        let rect = self.layout.rect(hit)?;
        Some(Point::new(rect.center_x(), rect.center_y()))
    }

    /// The title, as drawn.
    #[cfg(test)]
    pub fn title(&self) -> Option<&str> {
        self.layout.title.as_ref().map(|title| title.text.as_str())
    }

    /// Every text the bar writes, left to right: AURA, the tabs' numbers
    /// and the title.
    #[cfg(test)]
    pub fn labels(&self) -> Vec<String> {
        let mut labels = vec![BRAND.to_string()];
        if let Some(model) = &self.model {
            labels.extend(model.items.iter().map(|item| item.label.clone()));
        }
        labels.extend(self.title().map(str::to_string));
        labels
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod border_tests;

#[cfg(test)]
mod overview_tests;

#[cfg(test)]
mod golden_tests;
