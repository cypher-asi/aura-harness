//! The strip above the grid, which is also the window's title bar: AURA,
//! a small box per tab holding its number, the one in front filled, a
//! `+` box after the last, the name of what the tab in front shows in the
//! middle, and at the right end the tab's sign-in status, the hamburger
//! box that hides or shows the right column, and the minimize, maximize
//! and close boxes. No box is outlined: the pointer fills the one it is
//! over.
//!
//! One [`Layout`] places the boxes for both the painter ([`quads`]) and
//! the pointer, so a click lands on what is drawn.

// Label lengths become pixel widths.
#![allow(clippy::cast_precision_loss)]

pub(crate) mod quads;

use crate::geom::{Color, Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::theme;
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
    /// The `+` box.
    New,
    /// The hamburger box, which hides or shows the right column.
    SideToggle,
    Minimize,
    Maximize,
    Close,
}

/// The window boxes, left to right.
const CONTROLS: [Hit; 3] = [Hit::Minimize, Hit::Maximize, Hit::Close];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The tab's number.
    pub label: String,
    /// Whether an agent of the tab is working.
    pub busy: bool,
}

/// Everything the bar's look depends on, besides the pointer.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub items: Vec<Item>,
    pub front: usize,
    /// What the tab in front shows, for the middle of the bar.
    pub title: String,
    /// The tab in front's sign-in status, as runs of text in their
    /// colors, for the right end.
    pub status: Vec<(String, Color)>,
    /// Left edge and width of the grid below, which the bar lines up with.
    pub x: f32,
    pub width: f32,
    pub metrics: Metrics,
    pub palette: Palette,
}

/// Height of the bar at this font size, in whole pixels.
pub fn height(metrics: &Metrics) -> f32 {
    // The same space above the boxes as beside the grid.
    metrics.pad + box_height(metrics)
}

/// Side of a window box, and of the hamburger box.
pub(crate) fn box_height(metrics: &Metrics) -> f32 {
    (metrics.cell.height * 1.25).round()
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
    plus: Rectangle,
    /// The name of what the tab in front shows, when there is room for it.
    title: Option<Title>,
    /// The sign-in status, when there is room for it.
    status: Option<Status>,
    side_toggle: Rectangle,
    /// The window boxes, in the order of [`CONTROLS`].
    controls: [Rectangle; 3],
}

#[derive(Debug, Clone, PartialEq)]
struct Title {
    /// The room between the `+` box and the status
    rect: Rectangle,
    /// What the tab in front shows, cut to fit
    text: String,
    /// Middle of the text: the middle of the bar, unless the text would
    /// then cross the room's left edge
    center: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Status {
    /// The runs, cut to fit
    runs: Vec<(String, Color)>,
    /// Where the first run starts, on the middle of the boxes
    at: Point,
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
    /// window boxes at the right end with the hamburger and the status
    /// before them; the title in the room left between.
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
        let plus = row.boxed(x, height);
        x = plus.x + plus.width + gap;

        let mut controls = [Rectangle::default(); 3];
        let mut right = model.x + model.width;
        for control in controls.iter_mut().rev() {
            *control = row.boxed(right - height, height);
            right = control.x - gap;
        }
        let side_toggle = row.boxed(right - height, height);
        right = side_toggle.x - gap;

        let status = status(model, &row, (x + SIDE * unit, right));
        if let Some(status) = &status {
            right = status.at.x - SIDE * unit;
        }
        Self {
            brand,
            tabs,
            plus,
            title: title(model, &row, (x, right)),
            status,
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
            Hit::New => Some(self.plus),
            Hit::SideToggle => Some(self.side_toggle),
            Hit::Minimize => Some(self.controls[0]),
            Hit::Maximize => Some(self.controls[1]),
            Hit::Close => Some(self.controls[2]),
        }
    }
}

/// The status, ending at the end of `span` and cut to it.
fn status(model: &Model, row: &Row, span: (f32, f32)) -> Option<Status> {
    let (start, end) = span;
    if end - start < MIN_TITLE * row.unit {
        return None;
    }
    let runs = fit_runs(&model.status, cells_in(end - start, row.unit));
    let width: usize = runs.iter().map(|(text, _)| text.width()).sum();
    (width > 0).then(|| Status {
        runs,
        at: Point::new((end - width as f32 * row.unit).round(), row.middle()),
    })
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
fn fit(label: &str, cells: usize) -> String {
    if label.width() <= cells {
        return label.to_string();
    }
    let mut out = prefix(label, cells.saturating_sub(2));
    if cells >= 3 {
        out.push_str("..");
    }
    out
}

/// `runs` cut to `cells` columns in all, the run cut ending in `..`.
fn fit_runs(runs: &[(String, Color)], cells: usize) -> Vec<(String, Color)> {
    let mut rest: usize = runs.iter().map(|(text, _)| text.width()).sum();
    let mut left = cells;
    let mut out = Vec::new();
    for (text, color) in runs {
        let width = text.width();
        if rest <= left || width + 2 <= left {
            out.push((text.clone(), *color));
            left -= width;
            rest -= width;
        } else {
            if left >= 2 {
                out.push((prefix(text, left - 2) + "..", *color));
            }
            break;
        }
    }
    out
}

/// The bar as it is shown, and what the pointer is over.
#[derive(Default)]
pub struct Bar {
    model: Option<Model>,
    layout: Layout,
    hover: Option<Hit>,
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

    /// The status's text, as drawn.
    #[cfg(test)]
    pub fn status(&self) -> Option<String> {
        let status = self.layout.status.as_ref()?;
        Some(status.runs.iter().map(|(text, _)| text.as_str()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(tabs: usize, title: &str, width: f32) -> Model {
        let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
        Model {
            items: (1..=tabs)
                .map(|number| Item {
                    label: number.to_string(),
                    busy: false,
                })
                .collect(),
            front: 0,
            title: title.to_string(),
            status: vec![
                ("● ".to_string(), palette.accent),
                ("CHATGPT PRO".to_string(), palette.muted),
            ],
            x: 9.0,
            width,
            metrics: Metrics::new(14.0),
            palette,
        }
    }

    fn middle(rect: Rectangle) -> Point {
        Point::new(rect.center_x(), rect.center_y())
    }

    fn end(rect: Rectangle) -> f32 {
        rect.x + rect.width
    }

    #[test]
    fn boxes_follow_each_other_and_the_title_takes_the_rest() {
        let model = model(3, "AURA-HARNESS", 1300.0);
        let layout = Layout::of(&model);
        assert_eq!(layout.tabs.len(), 3);
        for pair in layout.tabs.windows(2) {
            assert!(pair[1].x > end(pair[0]));
            assert!((pair[1].width - pair[0].width).abs() < f32::EPSILON);
        }
        let last = layout.tabs[2];
        assert!(layout.plus.x > end(last));
        let title = layout.title.clone().expect("room for a title");
        assert!(title.rect.x > end(layout.plus));
        let status = layout.status.clone().expect("room for the status");
        assert!(end(title.rect) < status.at.x);
        assert!(status.at.x < layout.side_toggle.x);
        assert!(end(layout.side_toggle) < layout.controls[0].x);
        for pair in layout.controls.windows(2) {
            assert!(pair[1].x > end(pair[0]));
        }
        let close = layout.controls[2];
        assert!((end(close) - (model.x + model.width)).abs() <= 1.0);
        assert_eq!(title.text, "AURA-HARNESS");
        let bottom = layout.plus.y + layout.plus.height;
        assert!((bottom - height(&model.metrics)).abs() < f32::EPSILON);
    }

    #[test]
    fn aura_comes_first_on_the_grids_left_edge_and_the_tabs_after_it() {
        let model = model(3, "AURA-HARNESS", 1300.0);
        let layout = Layout::of(&model);
        assert!((layout.brand.x - model.x).abs() <= 0.5);
        assert!((layout.brand.y - layout.plus.center_y()).abs() < f32::EPSILON);
        let brand_end = layout.brand.x + BRAND.width() as f32 * unit(&model.metrics);
        assert!(layout.tabs[0].x > brand_end, "{layout:?}");
    }

    #[test]
    fn the_status_ends_just_before_the_hamburger_and_reads_as_given() {
        let model = model(3, "AURA-HARNESS", 1300.0);
        let layout = Layout::of(&model);
        let status = layout.status.expect("room for the status");
        assert_eq!(status.runs, model.status);
        let width = "● CHATGPT PRO".width() as f32 * unit(&model.metrics);
        let gap = layout.side_toggle.x - (status.at.x + width);
        assert!((0.0..=8.0).contains(&gap), "{gap}");
        assert!((status.at.y - layout.side_toggle.center_y()).abs() < f32::EPSILON);
    }

    #[test]
    fn the_pointer_hits_what_is_drawn() {
        let layout = Layout::of(&model(2, "AURA-HARNESS", 1300.0));
        assert_eq!(layout.hit(middle(layout.tabs[0])), Some(Hit::Tab(0)));
        assert_eq!(layout.hit(middle(layout.tabs[1])), Some(Hit::Tab(1)));
        assert_eq!(layout.hit(middle(layout.plus)), Some(Hit::New));
        let between = Point::new(end(layout.tabs[0]) + 1.0, layout.plus.center_y());
        assert_eq!(layout.hit(between), None);
        assert_eq!(layout.hit(Point::new(10.0, 2.0)), None, "above the boxes");
        assert_eq!(layout.hit(layout.brand), None, "AURA is no button");
        let title = layout.title.clone().expect("room for a title").rect;
        assert_eq!(layout.hit(middle(title)), None, "the title is no button");
        let status = layout.status.clone().expect("room for the status").at;
        assert_eq!(layout.hit(status), None, "the status is no button");
        let toggle = middle(layout.side_toggle);
        assert_eq!(layout.hit(toggle), Some(Hit::SideToggle));
        assert_eq!(layout.hit(middle(layout.controls[0])), Some(Hit::Minimize));
        assert_eq!(layout.hit(middle(layout.controls[1])), Some(Hit::Maximize));
        assert_eq!(layout.hit(middle(layout.controls[2])), Some(Hit::Close));
    }

    #[test]
    fn a_dragged_tab_takes_the_place_of_the_box_under_it() {
        let layout = Layout::of(&model(3, "AURA-HARNESS", 1300.0));
        for (index, tab) in layout.tabs.iter().enumerate() {
            assert_eq!(layout.slot(tab.center_x()), Some(index));
        }
        assert_eq!(layout.slot(0.0), Some(0), "left of the row");
        assert_eq!(layout.slot(1200.0), Some(2), "right of the row");
        let gap = end(layout.tabs[0]) + 0.5;
        assert_eq!(layout.slot(gap), Some(0));
        assert_eq!(Layout::default().slot(10.0), None);
    }

    #[test]
    fn the_window_boxes_stay_reachable_when_tabs_crowd_the_bar() {
        let layout = Layout::of(&model(20, "AURA-HARNESS", 300.0));
        assert_eq!(layout.title, None);
        assert_eq!(layout.status, None);
        assert_eq!(layout.hit(middle(layout.controls[2])), Some(Hit::Close));
        let toggle = middle(layout.side_toggle);
        assert_eq!(layout.hit(toggle), Some(Hit::SideToggle));
    }

    #[test]
    fn the_title_gives_way_to_the_status_and_both_are_cut_to_their_room() {
        let model_ = model(2, "A RATHER LONG PROJECT NAME / AGENT", 480.0);
        let layout = Layout::of(&model_);
        let text = layout.title.expect("room for a short title").text;
        assert!(text.ends_with(".."), "{text:?}");
        assert!(text.starts_with("A RATHER"), "{text:?}");
        let status = layout.status.expect("room for the status");
        assert_eq!(status.runs, model_.status, "the status stays whole");

        let mut crowded = model(9, "AURA-HARNESS", 520.0);
        let offline = "Database offline, 3 changes waiting to sync · ".to_string();
        crowded.status.insert(0, (offline, crowded.palette.muted));
        let layout = Layout::of(&crowded);
        assert_eq!(layout.title, None);
        let status = layout.status.expect("room for a cut status");
        let text: String = status.runs.iter().map(|(text, _)| text.as_str()).collect();
        assert!(
            text.starts_with("Database") && text.ends_with(".."),
            "{text:?}"
        );
        assert_eq!(layout.tabs.len(), 9);
    }

    #[test]
    fn the_title_sits_in_the_middle_of_the_bar_when_it_fits() {
        let wide = model(3, "ZODE-WEBSITE / AGENT", 1300.0);
        let title = Layout::of(&wide).title.expect("room for a title");
        let middle = wide.x + wide.width / 2.0;
        assert!((title.center - middle).abs() <= 0.5, "{title:?}");

        let narrow = model(3, "A RATHER LONG PROJECT NAME / AGENT", 480.0);
        let title = Layout::of(&narrow).title.expect("room for a title");
        let half = title.text.width() as f32 * unit(&narrow.metrics) / 2.0;
        assert!(
            title.center - half >= title.rect.x,
            "kept inside its room: {title:?}"
        );
    }

    #[test]
    fn wider_numbers_get_wider_boxes() {
        let layout = Layout::of(&model(100, "", 4000.0));
        assert!(layout.tabs[99].width > layout.tabs[0].width);
    }

    #[test]
    fn labels_are_cut_by_columns() {
        assert_eq!(fit("AGENT", 5), "AGENT");
        assert_eq!(fit("AGENTS", 5), "AGE..");
        assert_eq!(fit("日本語の名前", 6), "日本..");
        assert_eq!(fit("AGENT", 2), "");
    }

    #[test]
    fn runs_are_cut_by_columns_in_all() {
        let ink = Color::from_rgb8(1, 2, 3);
        let runs = |texts: &[&str]| -> Vec<(String, Color)> {
            texts
                .iter()
                .map(|text| ((*text).to_string(), ink))
                .collect()
        };
        let status = runs(&["● ", "CHATGPT PRO"]);
        assert_eq!(fit_runs(&status, 13), status);
        assert_eq!(fit_runs(&status, 9), runs(&["● ", "CHATG.."]));
        assert_eq!(fit_runs(&status, 4), runs(&["● ", ".."]));
        assert_eq!(fit_runs(&status, 1), runs(&[]));
    }

    #[test]
    fn the_bar_notices_what_the_pointer_is_over() {
        let mut bar = Bar::default();
        let model = model(2, "AURA-HARNESS", 1300.0);
        bar.update(model.clone(), None);
        assert_eq!(bar.hover(), None);
        assert_eq!(bar.title(), Some("AURA-HARNESS"));
        assert_eq!(bar.status().as_deref(), Some("● CHATGPT PRO"));
        let at = bar.spot(Hit::Tab(1)).expect("drawn");
        bar.update(model.clone(), Some(at));
        assert_eq!(bar.hover(), Some(Hit::Tab(1)));
        let at = bar.spot(Hit::SideToggle).expect("drawn");
        bar.update(model, Some(at));
        assert_eq!(bar.hover(), Some(Hit::SideToggle));
    }
}
