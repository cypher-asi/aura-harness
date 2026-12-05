//! Rendering the tab in front into the grid, bringing the panels' title
//! bars and the tab bar up to date with it, and painting the frame.

use super::{editor, Effect, Shell};
use crate::canvas::swarm::SwarmCanvas;
use crate::canvas::workflow::WorkflowCanvas;
use crate::canvas::{self, Canvas, TabCanvas};
use crate::chrome;
use crate::geom::{Point, Size};
use crate::grid::Palette;
use crate::paint::{self, View};
use crate::router;
use crate::tab::Tab;
use crate::tab_bar;
use std::time::{Duration, Instant};

impl Shell {
    /// Render the UI of the tab in front into the grid, then act on what
    /// the tabs asked for.
    pub(super) fn refresh(&mut self, now: Instant) {
        // Before anything is drawn: `/theme` repaints the whole window.
        self.follow_appearance();
        let area = self.grid_area();
        let (cols, rows) = self.metrics.grid(area);
        // Before the draw replaces the grid: a chevron this press flips
        // opens or closes against the rows that were here.
        let prior = self.fold_prior();
        // The tab bars' accents swipe on the window's frame clock.
        self.tabs.front_mut().tui.set_frame_time(Some(now));
        self.render_front(area, cols, rows);
        self.turn_chevrons(now, prior.as_ref());
        self.open_editors(now);
        self.update_bar(area, cols);
        self.save_tabs();
        self.tabs.share_channel_layout();
        self.tabs.share_side_column();
        self.selection.keep(self.tabs.last_selection());
    }

    /// Draw the terminal UI of the tab in front into its grid, `cols` by
    /// `rows` cells filling `area`, and keep what the frame shows.
    fn render_front(&mut self, area: Size, cols: u16, rows: u16) {
        let cell = self.metrics.cell;
        let tab = self.tabs.front_mut();
        if tab.tui.take_paste_request() {
            tab.tui.paste_from_clipboard();
        }
        // The `+`, Alt+A or `/attach`: the system's file picker, on a
        // thread of its own. The terminal asks for a path instead.
        if tab.tui.take_attach_request() {
            self.effects.push(Effect::PickFiles { tab: tab.id });
        }
        let drawn = tab.terminal.backend().buffer().area;
        if (drawn.width, drawn.height) != (cols, rows) {
            let pixels = Size::new(f32::from(cols) * cell.width, f32::from(rows) * cell.height);
            tab.terminal.backend_mut().resize(cols, rows, pixels);
        }
        let (tui, tui_theme) = (&mut tab.tui, &self.tui_theme);
        tui.set_list_pitch(self.metrics.list_pitch());
        // What the input method composes wraps with the typed text.
        let preedit = self.ime.preedit.as_ref();
        tui.set_input_composing(preedit.map(|it| (it.text.as_str(), it.cursor)));
        // This frame shows whatever changed so far.
        tui.take_redraw();
        // Spinners, the working line and aura rings stay put in the cells
        // while nothing else is moving, so this render can be reused.
        let _hold = aura_ui_terminal::animation::hold_glyphs(tui.animates_in_place());
        // The grid backend's error type is `Infallible`.
        let Ok(frame) = tab
            .terminal
            .draw(|frame| aura_ui_terminal::render(frame, tui, tui_theme));
        if let Some(text) = tui.take_copy_text(frame.buffer) {
            self.effects.push(Effect::Copy(text));
        }
        // The grid is painted as with no popup open, the popups over it.
        let overlay = tui.overlay();
        let layer = paint::OverlayLayer::new(overlay, &frame.buffer.content, cols);
        self.painter.set_overlay(layer);
        let base = paint::without_overlay(frame.buffer, overlay);
        self.cells.clone_from(&base.content);
        (self.cols, self.rows) = (cols, rows);
        tui.prose_rows().clone_into(&mut self.prose);
        tui.content_runs().clone_into(&mut self.content);
        self.panes.clear();
        self.panes
            .extend(tui.pane_chrome().iter().map(|chrome| chrome.area));
        self.lists = paint::panels::lists(tui.pane_views(), cols, tui_theme);
        if let Some(selection) = tui.selection() {
            paint::panels::highlight(&mut self.lists, selection, tui_theme);
        }
        self.context = tui
            .host_rings()
            .then(|| tui.context_indicator().cloned())
            .flatten();
        let at = (self.metrics.origin(area, cols), self.metrics, self.palette);
        let model = chrome::Model::new(tui.pane_chrome(), &base, at);
        self.chrome.update(model, self.pointer.on_grid);
        self.cursor = tab.terminal.backend().cursor();
    }

    /// Paint the grid as last drawn, the tab bar and the panels' title
    /// bars as quads at `now`, with the loading animation at its step
    /// `animation`. The frame `started` then, and rendering the UI took
    /// `rendered` of it.
    pub(super) fn paint_frame(
        &mut self,
        now: Instant,
        animation: usize,
        (started, rendered): (Instant, Duration),
    ) {
        self.cursor_shown = self.cursor_on(now);
        self.drawn = now;
        self.show_lightbox(now);
        let front = self.tabs.front();
        let chat = self.chat_inputs(self.ime.preedit.is_some());
        let view = View {
            size: self.window,
            cells: &self.cells,
            cols: self.cols,
            rows: self.rows,
            prose: &self.prose,
            content: &self.content,
            panes: &self.panes,
            bands: front.tui.list_bands(),
            lists: &self.lists,
            cursor: self.grid_cursor(),
            metrics: self.metrics,
            palette: self.palette,
            bar: &self.bar,
            chrome: &self.chrome,
            slide: self.glide.slide(&front.tui),
            slides: front.tui.text_slides(),
            canvas: canvas_of(front, (&self.tui_theme, self.palette), now),
            workflow: workflow_of(
                front,
                (&self.tui_theme, self.palette),
                self.pointer.on_grid,
                &self.metrics,
            ),
            context: self.context.as_ref(),
            fold: self.pointer.turning.list(now),
            chat: chat_of(
                front,
                chat,
                crate::chat::GridCells {
                    cells: &self.cells,
                    cols: self.cols,
                },
            ),
        };
        // After the UI is rendered: it measures prose with these fonts.
        (self.strip_slides).before_paint(&view, front, &self.painter, now);
        self.input_slides
            .paint(&mut self.painter, &view, front, now);
        self.strip_slides.after_paint(&mut self.painter, now);
        self.painter.paint_over(&view, front.tui.notice_lift());
        self.painter.apply_motion(animation);
        let painted = started.elapsed().saturating_sub(rendered);
        self.stats.frame(rendered, painted, self.painter.built());
    }

    /// Hand the image viewer's image, if the App shows one, to the
    /// painter's lightbox for the frame at `now`.
    fn show_lightbox(&mut self, now: Instant) {
        let image = self.tabs.front().tui.hosted_image().cloned();
        self.painter.show_image(image, now);
    }

    /// What the native chat of the frame last drawn is painted with
    /// besides the App's view of it, `composing` saying whether an input
    /// method composes (the App wraps its text into the input's rows).
    pub(super) fn chat_inputs(&self, composing: bool) -> ChatInputs {
        ChatInputs {
            selection: self.chat_selection(),
            hovered_link: self.chat_link_hover(),
            hovered_plan: self.chat_plan_hover(),
            hovered_image: self.chat_image_hover(),
            composing,
            colors: crate::chat::ChatColors::of(&self.tui_theme, self.palette),
            slide: self.glide.by(),
            caret_on: self.cursor_shown,
            now: self.drawn,
        }
    }

    /// The grid as last drawn, for what the chat reads of it.
    #[cfg(test)]
    pub(super) fn grid_cells(&self) -> crate::chat::GridCells<'_> {
        crate::chat::GridCells {
            cells: &self.cells,
            cols: self.cols,
        }
    }

    /// The grid's cursor while it shows: a list's search row being typed
    /// into puts it at its caret, painted as the native input's caret is;
    /// else a block, unless the native input draws its own caret.
    pub(super) fn grid_cursor(&self) -> Option<crate::paint::Cursor> {
        use crate::paint::Cursor;
        let at = self.cursor.filter(|_| self.cursor_shown)?;
        let tui = &self.tabs.front().tui;
        if tui.typing_in_search() {
            return Some(Cursor::Caret(at));
        }
        tui.hosted_input().is_none().then_some(Cursor::Block(at))
    }

    /// Open the editors the tabs asked for.
    fn open_editors(&mut self, now: Instant) {
        for tab in self.tabs.iter_mut() {
            if let Some(path) = tab.tui.take_editor_request() {
                self.effects.extend(editor::open(tab, path, now));
            }
        }
    }

    /// Bring the tab bar up to date, its boxes lined up with the panels
    /// of the grid of `cols` columns in `area`.
    fn update_bar(&mut self, area: Size, cols: u16) {
        let cell = self.metrics.cell;
        let origin = self.metrics.origin(area, cols);
        // The panels' outer borders, which the UI keeps a column in from
        // the grid's edges, run through the middle of their cells; the
        // bar's boxes line up with them.
        let left = self.panes.iter().map(|pane| pane.x).min().unwrap_or(1);
        let right = self
            .panes
            .iter()
            .map(|pane| pane.right())
            .max()
            .unwrap_or_else(|| cols.saturating_sub(1))
            .max(left + 1);
        let model = tab_bar::Model {
            items: self
                .tabs
                .iter()
                .enumerate()
                .map(|(index, tab)| tab_bar::Item {
                    label: (index + 1).to_string(),
                    busy: tab.busy(),
                })
                .collect(),
            front: self.tabs.front_index(),
            title: self.tabs.front().title(),
            x: (origin.x + (f32::from(left) + 0.5) * cell.width).round(),
            width: f32::from(right - left - 1) * cell.width,
            metrics: self.metrics,
            palette: self.palette,
            overview: self.overview.is_open(),
        };
        self.bar.update(model, self.pointer.on_bar);
    }

    /// Write the split of projects over tabs when it changed, once the
    /// session has listed its projects.
    fn save_tabs(&mut self) {
        let Some(path) = &self.tabs_file else {
            return;
        };
        let arrangement = self.tabs.arrangement();
        if arrangement == self.saved || arrangement.iter().any(Vec::is_empty) {
            return;
        }
        if let Err(e) = router::save_arrangement(path, &arrangement) {
            tracing::warn!(error = %e, path = %path.display(), "could not save the tabs");
        }
        self.saved = arrangement;
    }
}

impl Shell {
    /// The cursor shows while typing and then blinks; it stays solid when
    /// the window isn't focused so it's easy to find.
    pub(super) fn cursor_on(&self, now: Instant) -> bool {
        if !self.focused {
            return true;
        }
        let since = now.saturating_duration_since(self.blink_from).as_millis();
        (since / super::BLINK.as_millis()).is_multiple_of(2)
    }
}

/// The open workflow's canvas, when `tab` shows it and the window draws
/// it; a node being dragged follows the pointer, at `on_grid`.
pub(super) fn workflow_of<'a>(
    tab: &'a Tab,
    (theme, palette): (&aura_ui_terminal::Theme, Palette),
    on_grid: Option<Point>,
    metrics: &crate::grid::Metrics,
) -> Option<WorkflowCanvas<'a>> {
    let bar = tab_bar::height(metrics);
    let hosted = tab.tui.hosted_workflow()?;
    Some(WorkflowCanvas {
        hosted,
        colors: canvas::Colors::new(theme, palette),
        // In window pixels, as the canvas is drawn.
        pointer: on_grid.map(|at| Point::new(at.x, at.y + bar)),
    })
}

/// The GRAPH or SWARM tab's canvas, when `tab` shows one.
pub(super) fn canvas_of<'a>(
    tab: &'a Tab,
    (theme, palette): (&aura_ui_terminal::Theme, Palette),
    now: Instant,
) -> Option<TabCanvas<'a>> {
    let tui = &tab.tui;
    let colors = canvas::Colors::new(theme, palette);
    if let Some(area) = tui.flow_canvas() {
        return Some(TabCanvas::Flow(Canvas {
            flow: tui.flow(),
            area,
            clip: tui.flow_canvas_clip(),
            colors,
        }));
    }
    let swarm = tui.swarm();
    tui.swarm_canvas().map(|area| {
        TabCanvas::Swarm(SwarmCanvas {
            swarm,
            area,
            clip: swarm.viewport().clip(),
            colors,
            now,
        })
    })
}

/// What the native chat is painted with besides the App's view of it.
#[derive(Clone, Copy)]
pub(super) struct ChatInputs {
    selection: Option<(crate::chat::select::Mark, crate::chat::select::Mark)>,
    hovered_link: Option<(u64, usize)>,
    hovered_plan: Option<u64>,
    hovered_image: Option<(u64, usize)>,
    composing: bool,
    colors: crate::chat::ChatColors,
    slide: f32,
    caret_on: bool,
    now: Instant,
}

impl ChatInputs {
    /// A chat no pointer is over, nothing selected or composed in it and
    /// its caret hidden: a desktop drawn offscreen for the overview.
    pub(super) const fn still(colors: crate::chat::ChatColors, now: Instant) -> Self {
        Self {
            selection: None,
            hovered_link: None,
            hovered_plan: None,
            hovered_image: None,
            composing: false,
            colors,
            slide: 0.0,
            caret_on: false,
            now,
        }
    }
}

/// The chat the window draws in `front`, its input included, if any: a
/// conversation, an input handed over with no conversation on screen
/// (an empty, loading or welcome chat, the terminal), or both. `grid` is
/// the grid as drawn, whose border rows the conversation runs on into.
pub(super) fn chat_of<'a>(
    front: &'a Tab,
    with: ChatInputs,
    grid: crate::chat::GridCells<'a>,
) -> Option<crate::chat::ChatCanvas<'a>> {
    let tui = &front.tui;
    let input = tui
        .hosted_input()
        .map(|input| crate::chat::input::InputCanvas {
            input,
            thumbs: tui.pending_thumbs(),
            clip: tui.input_clip(),
            caret_on: with.caret_on,
            composing: with.composing,
        });
    let view = tui.chat_view();
    (view.is_some() || input.is_some()).then(|| crate::chat::ChatCanvas {
        view,
        clip: tui.chat_clip(),
        grid,
        colors: with.colors,
        slide: with.slide,
        selection: with.selection,
        hovered_link: with.hovered_link,
        hovered_plan: with.hovered_plan,
        hovered_image: with.hovered_image,
        input,
        now: with.now,
        // The painter sets it from the fold it paints with.
        edge: None,
    })
}
