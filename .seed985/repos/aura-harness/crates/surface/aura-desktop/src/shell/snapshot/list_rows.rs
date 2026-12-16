//! Headings, items and the pinned "+ New …" row share one leading
//! column, one row height and one font size, measured on the window's
//! pixels: CHANNELS with a group, a channel's MEMBERS under ACTIVE, and
//! a channel's INFO, whose headings and lines are CHANNELS' rows.

use super::fixtures::{agent, seed};
use super::panels::{band_of, list_of, on_row, same_both_ways, view_of};
use crate::shell::tests::{stage, Stage};
use crate::{raster, tab_bar, text};
use aura_ui::events::{ChannelSummary, UiCommand};
use aura_ui_terminal::design::{ICON_COLUMNS, NAME_COLUMN, ROW_INSET};
use aura_ui_terminal::{AgentsTab, PaneTab, SidePanelTab};
use std::collections::HashMap;
use std::ops::Range;
use winit::event::MouseButton;

const CHANNELS: PaneTab = PaneTab::Agents(AgentsTab::Channels);
const MEMBERS: PaneTab = PaneTab::Side(SidePanelTab::ChannelMembers);
const INFO: PaneTab = PaneTab::Side(SidePanelTab::ChannelInfo);

/// The window as the CPU rasterizer paints it.
struct Shot {
    pixels: Vec<u8>,
    width: usize,
}

impl Shot {
    fn of(h: &mut Stage) -> Self {
        let scene = h.shell.frame(h.now).clone();
        let mut pixels = Vec::new();
        text::with(|text| raster::paint(&scene, text.atlas(), &mut pixels));
        Self {
            pixels,
            width: scene.width as usize,
        }
    }

    fn at(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    /// The most common colour of pixel row `y` across `xs`: the row's
    /// background, or its highlight.
    fn ground(&self, xs: &Range<usize>, y: usize) -> [u8; 3] {
        let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
        for x in xs.clone() {
            *counts.entry(self.at(x, y)).or_default() += 1;
        }
        counts
            .into_iter()
            .max_by_key(|&(_, n)| n)
            .map_or([0; 3], |(c, _)| c)
    }

    /// The inked blobs in `xs` of pixel rows `ys`, each a run of pixel
    /// rows with ink, as (its rows, its leftmost and rightmost ink + 1).
    /// The ground is read across `wide`, the panel's inside.
    fn blobs(&self, xs: &Range<usize>, ys: Range<usize>, wide: &Range<usize>) -> Vec<Blob> {
        let mut blobs: Vec<Blob> = Vec::new();
        let mut open = false;
        for y in ys {
            let ground = self.ground(wide, y);
            let ink: Vec<usize> = xs
                .clone()
                .filter(|&x| {
                    let off: u32 = (self.at(x, y).iter().zip(&ground))
                        .map(|(a, b)| u32::from(a.abs_diff(*b)))
                        .sum();
                    off > 90
                })
                .collect();
            match (ink.first(), ink.last(), open) {
                (Some(&l), Some(&r), true) => {
                    if let Some(blob) = blobs.last_mut() {
                        blob.rows.end = y + 1;
                        blob.left = blob.left.min(l);
                        blob.right = blob.right.max(r + 1);
                    }
                }
                (Some(&l), Some(&r), false) => blobs.push(Blob {
                    rows: y..y + 1,
                    left: l,
                    right: r + 1,
                }),
                _ => {}
            }
            open = !ink.is_empty();
        }
        blobs
    }

    /// How many pixel rows around `y` at column `x` share its colour.
    fn run_at(&self, x: usize, y: usize) -> usize {
        let colour = self.at(x, y);
        let up = (0..y)
            .rev()
            .take_while(|&yy| self.at(x, yy) == colour)
            .count();
        let down = (y..self.pixels.len() / 4 / self.width)
            .take_while(|&yy| self.at(x, yy) == colour)
            .count();
        up + down
    }
}

#[derive(Debug, Clone)]
struct Blob {
    rows: Range<usize>,
    left: usize,
    right: usize,
}

impl Blob {
    #[allow(clippy::cast_precision_loss)]
    fn centre(&self) -> f32 {
        (self.left + self.right) as f32 / 2.0
    }

    fn height(&self) -> usize {
        self.rows.len()
    }
}

/// Where the columns and rows of the list `tab` shows are on the window:
/// a column's left edge, and the band's pixel rows down to the pinned
/// row's foot.
struct Place {
    left: f32,
    cell: f32,
    top: usize,
    bottom: usize,
    inside: Range<usize>,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn place(h: &Stage, tab: PaneTab) -> Place {
    let view = view_of(h, tab);
    let (cell, area) = (h.shell.metrics.cell, h.shell.grid_area());
    let origin = h.shell.metrics.origin(area, h.shell.cols);
    let top = origin.y + tab_bar::height(&h.shell.metrics) + f32::from(view.rows.y) * cell.height;
    let bottom = top + f32::from(view.panel.bottom() - view.rows.y) * cell.height;
    let left = origin.x + f32::from(view.rows.x) * cell.width;
    let inside = left.ceil() as usize..(left + f32::from(view.rows.width) * cell.width) as usize;
    Place {
        left,
        cell: cell.width,
        top: top as usize,
        bottom: bottom as usize,
        inside,
    }
}

impl Place {
    /// The pixel columns of grid columns `columns` of the rows.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn xs(&self, columns: Range<usize>) -> Range<usize> {
        #[allow(clippy::cast_precision_loss)]
        let x = |c: usize| self.left + c as f32 * self.cell;
        x(columns.start).round() as usize..x(columns.end).round() as usize
    }

    fn icons(&self) -> Range<usize> {
        self.xs(ROW_INSET..ROW_INSET + ICON_COLUMNS)
    }

    fn names(&self) -> Range<usize> {
        self.xs(NAME_COLUMN..NAME_COLUMN + 10)
    }
}

fn channel(n: usize) -> ChannelSummary {
    ChannelSummary {
        id: format!("c{n}"),
        slug: format!("channel-{n:02}"),
        coordinator_id: format!("k{n}"),
        ..ChannelSummary::default()
    }
}

/// Each of `blobs` is centred within a pixel and a half of the icon
/// column's middle: an icon snaps to whole pixels and its sharpest
/// half-pixel nudge, a glyph's ink is not quite symmetric. A mark in the
/// column's first cell, as they were drawn, is four pixels off.
fn assert_lined_up(at: &Place, blobs: &[Blob], what: &str) {
    let column = at.icons();
    #[allow(clippy::cast_precision_loss)]
    let middle = (column.start + column.end) as f32 / 2.0;
    for blob in blobs {
        assert!(
            (blob.centre() - middle).abs() <= 1.5,
            "{what}: {blob:?} is not centred on {middle}: {blobs:?}"
        );
    }
}

#[test]
fn channels_search_heading_and_items_share_one_column_height_and_size() {
    let mut h = stage();
    seed(&mut h);
    h.apply([UiCommand::SetChannels((0..30).map(channel).collect())]);
    let tui = &mut h.shell.tabs.front_mut().tui;
    let group = tui.add_channel_group().expect("a group");
    for n in 3..30 {
        tui.move_channel_to_group(&format!("c{n}"), Some(&group));
    }
    tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    same_both_ways("rows-channels-grouped", &mut h);
    let heading = list_of(&h, CHANNELS)
        .rows
        .iter()
        .position(|row| row.item().is_none());
    assert_eq!(heading, Some(3), "the group's heading after three channels");

    let at = place(&h, CHANNELS);
    let shot = Shot::of(&mut h);
    let ys = at.top..at.bottom;
    let icons = shot.blobs(&at.icons(), ys.clone(), &at.inside);
    assert!(icons.len() > 10, "a mark on every row: {icons:?}");
    assert_lined_up(&at, &icons, "the search icon, the chevron and the #s");

    // Every row's name sits on its baseline the same way, so equal rows
    // put equal steps between baselines. The search row leads the band
    // a single-line row tall, unscaled (`ListBand::lead`), so the steps
    // are counted from the first channel.
    let names = shot.blobs(&at.names(), ys, &at.inside);
    assert_eq!(names.len(), icons.len(), "{names:?}");
    let steps: Vec<usize> = names[1..]
        .windows(2)
        .map(|pair| pair[1].rows.end - pair[0].rows.end)
        .collect();
    let (low, high) = (steps.iter().min(), steps.iter().max());
    assert!(
        high.zip(low).is_some_and(|(high, low)| high - low <= 1),
        "one row height: {steps:?}"
    );
    // NEW GROUP (after the search row and three channels) and the
    // channels: one size of capitals.
    let heights: Vec<usize> = [4, 5, names.len() - 1]
        .iter()
        .map(|&k| names[k].height())
        .collect();
    let (low, high) = (heights.iter().min(), heights.iter().max());
    assert!(
        high.zip(low).is_some_and(|(high, low)| high - low <= 1),
        "one font size: {heights:?}"
    );
}

fn open_channel(h: &mut Stage) {
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![agent("a1", "Agent01", 0, None)],
        ..ChannelSummary::default()
    };
    h.apply([UiCommand::SetChannels(vec![channel])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    h.shell.pointer_moved(on_row(h, CHANNELS, 0));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
}

/// The height of the highlight of the row under the pointer at `point`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn lit_height(h: &mut Stage, point: crate::geom::Point, x: usize) -> usize {
    h.shell.pointer_moved(point);
    let shot = Shot::of(h);
    shot.run_at(x, point.y as usize)
}

#[test]
fn members_active_lines_up_with_its_members_and_is_a_single_line_tall() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.shell.tabs.front_mut().tui.select_pane_tab(MEMBERS);
    h.shell.frame(h.now);
    same_both_ways("rows-members", &mut h);
    let at = place(&h, MEMBERS);
    let shot = Shot::of(&mut h);
    let icons = shot.blobs(&at.icons(), at.top..at.bottom, &at.inside);
    assert!(icons.len() >= 2, "ACTIVE's chevron and a member: {icons:?}");
    assert_lined_up(&at, &icons[..2], "ACTIVE's chevron and the member's dot");

    // ACTIVE leads its band: a single-line row tall, unscaled, as every
    // panel's first heading is, and the members' lines share the rest,
    // each at least a two-line item's 23 px at the 14 px grid.
    let right = at.inside.end - 4;
    let point = on_row(&h, MEMBERS, 0);
    let heading = lit_height(&mut h, point, right);
    let point = on_row(&h, MEMBERS, 1);
    let member = lit_height(&mut h, point, right);
    assert_eq!(heading, 27, "ACTIVE is a single-line row");
    assert!(member >= 46, "a member's two lines are {member} px");
}

/// Where row `k` of the band the list `tab` shows is painted: its height
/// in whole pixels.
fn painted_height(h: &Stage, tab: PaneTab, k: u16) -> f32 {
    let view = view_of(h, tab);
    let band = band_of(h.shell.tabs.front().tui.list_bands(), &view);
    let band = band.unwrap_or_else(|| panic!("{tab:?} is drawn as a band"));
    let grid = (h.shell.cells.as_slice(), usize::from(h.shell.cols));
    let (top, next) = crate::paint::band_row_span(band, h.shell.metrics, grid, k);
    next.round() - top.round()
}

#[test]
fn a_channels_info_has_the_lists_row_height_and_icon_column() {
    let mut h = stage();
    seed(&mut h);
    open_channel(&mut h);
    h.shell.tabs.front_mut().tui.select_pane_tab(INFO);
    h.shell.frame(h.now);
    same_both_ways("rows-channel-info", &mut h);

    // INFO's headings and lines are CHANNELS' rows: one nominal height,
    // and painted within the few pixels each list stretches by.
    let bands = h.shell.tabs.front().tui.list_bands();
    let info = band_of(bands, &view_of(&h, INFO)).expect("INFO's band");
    let channels = band_of(bands, &view_of(&h, CHANNELS)).expect("CHANNELS' band");
    assert_eq!((info.tall, info.single), (channels.tall, channels.tall));
    let cell = h.shell.metrics.cell.height;
    for k in 0..3 {
        let (row, list) = (painted_height(&h, INFO, k), painted_height(&h, CHANNELS, 0));
        assert!(
            (row - list).abs() <= 3.0,
            "INFO row {k}: {row} px, CHANNELS' {list}"
        );
        assert!(
            row > cell * 1.25,
            "INFO row {k}: {row} px, a grid row {cell}"
        );
    }

    // Its chevrons and the agent's dot sit where every list's icons do.
    let at = place(&h, INFO);
    let shot = Shot::of(&mut h);
    let icons = shot.blobs(&at.icons(), at.top..at.bottom, &at.inside);
    assert!(icons.len() >= 4, "chevrons and a dot: {icons:?}");
    assert_lined_up(&at, &icons, "INFO's chevrons and the agent's dot");
}

/// MEMBERS of a channel whose members are coded `COO2`, `RUS376` and `MQ`.
fn open_coded_channel(h: &mut Stage) {
    let coded = |id: &str, code: &str| aura_ui::events::AgentSummary {
        code: Some(code.into()),
        ..agent(id, code, 0, None)
    };
    let channel = ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "a1".into(),
        members: vec![
            coded("a1", "COO2"),
            coded("a2", "RUS376"),
            coded("a3", "MQ"),
        ],
        ..ChannelSummary::default()
    };
    h.apply([UiCommand::SetChannels(vec![channel])]);
    h.shell.tabs.front_mut().tui.select_pane_tab(CHANNELS);
    h.shell.frame(h.now);
    h.shell.pointer_moved(on_row(h, CHANNELS, 0));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.tabs.front_mut().tui.select_pane_tab(MEMBERS);
    h.shell.frame(h.now);
}

#[test]
fn members_codes_of_any_length_end_at_one_x() {
    let mut h = stage();
    seed(&mut h);
    open_coded_channel(&mut h);
    let at = place(&h, MEMBERS);
    let width = usize::from(view_of(&h, MEMBERS).rows.width);
    let shot = Shot::of(&mut h);
    // The code column, `RUS376` wide, and the blank after it.
    let codes = shot.blobs(&at.xs(width - 8..width), at.top..at.bottom, &at.inside);
    assert!(codes.len() >= 3, "a code on every member: {codes:?}");
    let members = &codes[codes.len() - 3..];
    let (low, high) = members.iter().fold((usize::MAX, 0), |(low, high), code| {
        (low.min(code.right), high.max(code.right))
    });
    // A glyph's ink is not flush with its cell's edge; left-aligned codes
    // ended whole cells apart.
    assert!(high - low <= 3, "codes end at one x: {members:?}");
}
