//! A desktop behind the front one, rendered and painted offscreen for
//! its thumbnail, with a painter and panel chrome of the overview's own
//! so the window's caches for the desktop in front stay as they are.
//!
//! It is drawn as the front one would be at the window's size, with no
//! pointer, selection, cursor or slide, and with no tab bar: the
//! thumbnail shows only the part under it.

use super::super::refresh::{canvas_of, chat_of, workflow_of, ChatInputs};
use super::super::Shell;
use crate::chrome::{self, Chrome};
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::paint::{self, Painter, View};
use crate::scene::Scene;
use crate::tab::Tab;
use crate::tab_bar::Bar;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use std::time::Instant;

/// What drawing desktops offscreen keeps between them.
#[derive(Default)]
pub struct Shot {
    painter: Painter,
    chrome: Chrome,
    /// Never shown anything: draws no quads
    bar: Bar,
    cells: Vec<Cell>,
    panes: Vec<Rect>,
}

/// What every desktop drawn offscreen is drawn with.
#[derive(Clone, Copy)]
struct Look<'a> {
    theme: &'a aura_ui_terminal::Theme,
    metrics: Metrics,
    palette: Palette,
    /// The window, in pixels
    window: Size,
    now: Instant,
}

impl Shell {
    /// Render the desktop at `index` offscreen and make its thumbnail.
    pub(super) fn shoot(&mut self, index: usize, now: Instant) {
        let area = self.grid_area();
        let grid = self.metrics.grid(area);
        let size = self.overview.row.thumb;
        let crop = self.overview_crop();
        let look = Look {
            theme: &self.tui_theme,
            metrics: self.metrics,
            palette: self.palette,
            window: self.window,
            now,
        };
        let Some(tab) = self.tabs.iter_mut().nth(index) else {
            return;
        };
        let shot = &mut self.overview.shot;
        render(tab, look, (area, grid), shot);
        let scene = paint_shot(shot, tab, look, grid);
        self.overview
            .thumbs
            .shrink(tab.id, scene, (crop, size), now);
    }
}

/// Paint `tab`, rendered into `shot` as a grid of `cols` by `rows`, with
/// the painter of `shot`.
fn paint_shot<'a>(
    shot: &'a mut Shot,
    tab: &Tab,
    look: Look<'_>,
    (cols, rows): (u16, u16),
) -> &'a Scene {
    let tui = &tab.tui;
    let (theme, palette, now) = (look.theme, look.palette, look.now);
    let colors = crate::chat::ChatColors::of(theme, palette);
    let lists = paint::panels::lists(tui.pane_views(), cols, theme);
    let context = tui
        .host_rings()
        .then(|| tui.context_indicator().cloned())
        .flatten();
    let grid = crate::chat::GridCells {
        cells: &shot.cells,
        cols,
    };
    let view = View {
        size: look.window,
        cells: &shot.cells,
        cols,
        rows,
        prose: tui.prose_rows(),
        content: tui.content_runs(),
        panes: &shot.panes,
        bands: tui.list_bands(),
        lists: &lists,
        cursor: None,
        metrics: look.metrics,
        palette,
        bar: &shot.bar,
        chrome: &shot.chrome,
        slide: None,
        slides: tui.text_slides(),
        canvas: canvas_of(tab, (theme, palette), now),
        workflow: workflow_of(tab, (theme, palette), None, &look.metrics),
        context: context.as_ref(),
        fold: None,
        chat: chat_of(tab, ChatInputs::still(colors, now), grid),
    };
    shot.painter.paint(&view)
}

/// Draw `tab`'s terminal UI into its grid, `cols` by `rows` cells
/// filling `area`, keeping its cells, panels and title bars in `shot`.
fn render(
    tab: &mut Tab,
    look: Look<'_>,
    (area, (cols, rows)): (Size, (u16, u16)),
    shot: &mut Shot,
) {
    let (theme, metrics, palette) = (look.theme, look.metrics, look.palette);
    let drawn = tab.terminal.backend().buffer().area;
    if (drawn.width, drawn.height) != (cols, rows) {
        let cell = metrics.cell;
        let pixels = Size::new(f32::from(cols) * cell.width, f32::from(rows) * cell.height);
        tab.terminal.backend_mut().resize(cols, rows, pixels);
    }
    let tui = &mut tab.tui;
    tui.set_list_pitch(metrics.list_pitch());
    tui.take_redraw();
    // The grid backend's error type is `Infallible`.
    let Ok(frame) = tab
        .terminal
        .draw(|frame| aura_ui_terminal::render(frame, tui, theme));
    // A thumbnail shows no popup: the grid as with none open.
    let base = paint::without_overlay(frame.buffer, tui.overlay());
    shot.cells.clone_from(&base.content);
    shot.panes.clear();
    shot.panes
        .extend(tui.pane_chrome().iter().map(|chrome| chrome.area));
    let at = (metrics.origin(area, cols), metrics, palette);
    let model = chrome::Model::new(tui.pane_chrome(), &base, at);
    shot.chrome.update(model, None);
}
