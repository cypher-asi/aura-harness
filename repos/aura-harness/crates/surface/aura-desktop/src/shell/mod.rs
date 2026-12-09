//! The window without a toolkit: the tabs of terminal UI, what the
//! window is told (commands from the session, time passing, its size and
//! focus), and the frame they add up to, as a [`Scene`] of quads.
//!
//! [`Shell`] knows nothing of the window it is in. It is told things,
//! says whether it now looks different ([`Shell::dirty`]) and when it
//! next needs waking ([`Shell::deadline`]), draws a frame when asked
//! ([`Shell::frame`]), and leaves what only a window can do as
//! [`Effect`]s. [`window`] is the window: it sleeps until something
//! happens, tells the shell, and draws at most one frame per frame of
//! the display.
//!
//! Time is the terminal UI's. Housekeeping ticks every 50 ms. While an
//! agent works, the loading animation also steps halfway between ticks.
//! That step retouches the spinner, shimmer and aura quads already on
//! screen, one instanced draw, instead of rendering the interface again.
//! As the window's thread gets busier the animation slows, to a step a
//! tick and then every other tick ([`Stats::pace`]).
//! The shell redraws when the tab in front changes; otherwise it wakes
//! once a second to catch the ticks up, and at the edges of the cursor's
//! blink. A notice under the right panel draws every frame of the display
//! while its border moves or its box fades, and the shell wakes when one
//! is due to go. Commands from the session redraw only when they change
//! the tab in front or the tab bar's marks: thirty agents streaming
//! behind the chat on screen cost no frames.

mod appearance;
#[cfg(test)]
mod bench;
mod editor;
mod glide;
mod ime;
mod input_slide;
mod keys;
mod overview;
pub(crate) use overview::style as overview_style;
mod pacing;
mod paste;
mod pointer;
mod power;
mod present;
mod pty;
mod refresh;
mod replies;
mod screen;
mod selection;
mod signals;
#[cfg(test)]
mod snapshot;
mod startup;
mod stats;
mod strip_slide;
mod window;

pub use window::run;

use crate::chrome::Chrome;
use crate::geom::Size;
use crate::grid::{Metrics, Palette};
use crate::paint::{Painter, PanelList};
use crate::router::{Arrangement, Tabs};
use crate::scene::Scene;
use crate::tab::Tab;
use crate::tab_bar::{self, Bar};
use crate::theme;
use aura_ui::events::{UiCommand, UiEvent};
use aura_ui_terminal::{PowerExit, ProseRow};
use pointer::Pointer;
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Rect};
use selection::SelectionFile;
use startup::{open_tabs, tab_settings};
use stats::Stats;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use winit::keyboard::ModifiersState;
use winit::window::ResizeDirection;

/// The terminal UI's tick. Housekeeping runs on this cadence.
const TICK: Duration = Duration::from_millis(50);
/// Halfway between ticks. While an agent works, the loading animation
/// steps on this cadence as well as on the tick, so it is not stuck at
/// 20 frames a second.
const ANIMATION: Duration = Duration::from_millis(25);
/// While no agent works, ticks redraw only this often, for the few things
/// that change with time alone (notices expiring).
const IDLE_REDRAW_TICKS: u32 = 20;
/// Half a cursor blink.
const BLINK: Duration = Duration::from_millis(530);
/// The window's size when it opens, before the display's scale.
const WINDOW: Size = Size::new(1320.0, 860.0);
/// Most ticks made up for at once: after the machine slept, the UI's
/// animations pick up where they were instead of spinning through the
/// night.
const MAX_OWED: u128 = 40;
/// Most loading animation steps a frame moves on from the one before,
/// however many steps passed: well under the spinner's ten glyphs, so a
/// frame drawn late on a busy machine never lands on the glyph already
/// on screen.
const MAX_SHOWN_STEPS: usize = 2;

/// The channel pair connecting the UI to an agent session.
pub struct Handles {
    pub events: mpsc::Sender<UiEvent>,
    pub commands: mpsc::Receiver<UiCommand>,
}

/// Startup choices from the command line.
pub struct Options {
    /// The theme this run asked for (`--theme`); `None` shows the user's
    pub theme: Option<String>,
    /// Where the user's day or night and borders are kept between runs
    pub appearance_file: Option<PathBuf>,
    pub verbose: bool,
    /// Where the split of projects over tabs is kept between runs.
    pub tabs_file: Option<PathBuf>,
    /// Where what the tabs had selected is kept between runs.
    pub selection_file: Option<PathBuf>,
}

/// What the shell asks of the window it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Close the window.
    Exit,
    /// Put text on the clipboard, and say how it went
    /// ([`Shell::copied`]).
    Copy(String),
    /// Run `editor` on `path` for the tab with this id, and say when it
    /// exits ([`Shell::editor_closed`]).
    Edit {
        tab: u64,
        editor: String,
        path: PathBuf,
    },
    /// Open the system's file picker for the tab with this id, and hand
    /// the files picked to its input ([`Shell::files_picked`]).
    PickFiles {
        tab: u64,
    },
    /// Ask for the user's attention, as a terminal's bell does.
    Attention,
    /// Move the window with the pointer until its button comes up.
    Drag,
    /// Resize the window by this side or corner the same way.
    Resize(ResizeDirection),
    Minimize,
    /// Fill the screen, or go back to the size before.
    ToggleMaximize,
}

pub struct Shell {
    tabs: Tabs,
    tabs_file: Option<PathBuf>,
    /// The split of projects over tabs as last written to `tabs_file`.
    saved: Arrangement,
    selection: SelectionFile,
    tui_theme: aura_ui_terminal::Theme,
    palette: Palette,
    /// What `tui_theme` follows, and where the user's choice is kept
    looks: appearance::Looks,
    /// The font size chosen, before the display's scale
    font_size: f32,
    /// Pixels of the display per pixel of a plain one
    scale: f32,
    /// Cell size at `font_size` on this display
    metrics: Metrics,
    /// The window, in the display's pixels
    window: Size,
    /// The grid of the tab in front, as last drawn with no popup open
    cells: Vec<Cell>,
    cols: u16,
    rows: u16,
    /// Its rows of chat prose, set in the proportional face
    prose: Vec<ProseRow>,
    /// The context ring the desktop draws over the footer, when the tab
    /// asked for it
    context: Option<aura_ui_terminal::ContextIndicator>,
    /// Panel item lines set in the proportional face
    content: Vec<aura_ui_terminal::CellRun>,
    /// Where its panels are, in cells
    panes: Vec<Rect>,
    /// Its side panels' lists, drawn from what they show
    lists: Vec<PanelList>,
    cursor: Option<Position>,
    chrome: Chrome,
    bar: Bar,
    painter: Painter,
    /// The modifier keys held
    modifiers: ModifiersState,
    pointer: Pointer,
    ime: ime::Ime,
    /// What every paste reads the clipboard with
    paste_reader: paste::Reader,
    glide: glide::Glide,
    /// The input box sliding out and back as the chat switches tabs
    input_slides: input_slide::InputSlides,
    /// The ATTACHED strip sliding up and down as attachments come and go
    strip_slides: strip_slide::StripSlides,
    /// The row of every desktop, zoomed out, while it is open
    overview: overview::Overview,
    focused: bool,
    blink_from: Instant,
    /// Whether the last frame painted showed the cursor
    cursor_shown: bool,
    /// The time the terminal UIs have been ticked up to
    ticked: Instant,
    /// The time the loading animation has been stepped up to
    animated: Instant,
    /// The loading animation's frame as last drawn
    animation_shown: usize,
    /// Whether the window looks different from the last frame
    dirty: bool,
    /// The loading animation in front stepped and only its quads need
    /// retouching
    motion: bool,
    /// When the last frame was painted, as the time passed to it
    drawn: Instant,
    effects: Vec<Effect>,
    /// How a tab's power menu said the window ends, once one did
    power_exit: Option<PowerExit>,
    stats: Stats,
}

impl Shell {
    /// The window's contents at its opening size, talking to the session
    /// through `events`.
    // One line per field of the struct literal; splitting it would only
    // scatter the defaults.
    #[allow(clippy::too_many_lines)]
    pub fn new(events: mpsc::Sender<UiEvent>, options: &Options, launched: Instant) -> Self {
        let looks = appearance::Looks::open(options);
        let settings = tab_settings(options, looks.appearance());
        let tui_theme = looks.theme();
        let now = Instant::now();
        let font_size = theme::initial_font_size();
        let (tabs, saved, selection) = open_tabs(events, options, settings);
        Self {
            tabs,
            tabs_file: options.tabs_file.clone(),
            saved,
            selection,
            palette: Palette::from_theme(&tui_theme),
            tui_theme,
            looks,
            font_size,
            scale: 1.0,
            metrics: Metrics::new(font_size),
            window: WINDOW,
            cells: Vec::new(),
            cols: 0,
            rows: 0,
            prose: Vec::new(),
            context: None,
            content: Vec::new(),
            panes: Vec::new(),
            lists: Vec::new(),
            cursor: None,
            chrome: Chrome::default(),
            bar: Bar::default(),
            painter: Painter::default(),
            modifiers: ModifiersState::empty(),
            pointer: Pointer::default(),
            ime: ime::Ime::default(),
            paste_reader: paste::system_read,
            glide: glide::Glide::default(),
            input_slides: input_slide::InputSlides::default(),
            strip_slides: strip_slide::StripSlides::default(),
            overview: overview::Overview::default(),
            focused: true,
            blink_from: now,
            cursor_shown: true,
            ticked: now,
            animated: now,
            animation_shown: 0,
            dirty: true,
            motion: false,
            drawn: now,
            effects: Vec::new(),
            power_exit: None,
            stats: Stats::new(launched),
        }
    }

    /// Whether the window looks different from the last frame drawn, the
    /// loading animation in front stepped, or the chat is sliding.
    pub const fn dirty(&self) -> bool {
        self.dirty || self.motion || self.glide.moved || self.overview.moving
    }

    /// What the window is asked to do since this was last called.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        self.note_power_exit();
        std::mem::take(&mut self.effects)
    }

    /// The window's timings, for it to add what showing a frame took.
    pub const fn stats(&mut self) -> &mut Stats {
        &mut self.stats
    }

    /// Commands from the session, for the tabs they concern. Only the tab
    /// in front and the tab bar's marks are on screen, so commands for
    /// chats off screen ask for no frame.
    pub fn commands(&mut self, batch: impl IntoIterator<Item = UiCommand>) {
        let started = Instant::now();
        let marks = self.bar_marks();
        for command in batch {
            self.tabs.apply(command);
        }
        self.raise_alerts();
        self.handled(started, &marks);
    }

    /// The window is `size` of the display's pixels, `scale` of them to
    /// a pixel of a plain display.
    pub fn resized(&mut self, size: Size, scale: f32) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            self.metrics = Metrics::on_display(self.font_size, scale);
        }
        if size != self.window {
            self.window = size;
            // Selections are in cells, which move when the grid changes
            // size.
            self.clear_selections();
            self.glide.stop();
        }
        self.dirty = true;
    }

    /// The window gained or lost the keyboard.
    pub fn focused(&mut self, focused: bool, now: Instant) {
        self.focused = focused;
        if !focused {
            // The release may go to another window.
            self.pointer.tab_drag = None;
            // Not every system ends a composing it took elsewhere.
            self.ime_reset();
        }
        self.blink_from = now;
        self.dirty = true;
    }

    /// The window as it is at `now`: the terminal UI of the tab in front
    /// rendered into the grid, and the grid, the tab bar and the panels'
    /// title bars painted as quads. A frame that only slides the chat is
    /// painted from the grid as it was, and one that only steps the
    /// loading animation retouches the quads already painted.
    pub fn frame(&mut self, now: Instant) -> &Scene {
        if self.overview.shown() {
            return self.overview_frame(now);
        }
        self.frame_front(now);
        self.painter.scene()
    }

    /// [`Self::frame`] of the desktop in front, into the painter's scene.
    fn frame_front(&mut self, now: Instant) {
        let started = Instant::now();
        // Easing may scroll whole rows, which marks the window dirty.
        self.ease(now);
        let (slid_only, retouch) = self.kept();
        if !slid_only && !retouch {
            self.refresh(now);
            self.tabs.forward_events();
            self.fit_glide();
        }
        let rendered = started.elapsed();

        let front = &self.tabs.front().tui;
        // A notice, a tab's accent, a fold or the right column on the move
        // is drawn every frame.
        self.dirty = self.pointer.turning.active()
            || self.painter.chat().folding(now)
            || front.notice_animating()
            || front.tabs_swiping()
            || front.side_sliding();
        self.motion = false;
        self.glide.moved = self.easing();
        let animation = self.shown_animation();
        if retouch {
            self.painter.apply_motion(animation);
            self.stats.retouched(started.elapsed());
        } else {
            self.paint_frame(now, animation, (started, rendered));
        }
        // The input box or the ATTACHED strip on the move is drawn every
        // frame too, and the image viewer's lightbox fading in or out,
        // which the frame just painted may have started.
        self.dirty |= self.input_slides.sliding(now)
            || self.strip_slides.sliding(now)
            || self.painter.lightbox_moving(now);
    }

    /// The loading animation's frame to draw: the tab in front's, but at
    /// most [`MAX_SHOWN_STEPS`] on from the frame last drawn. Steps made
    /// up after a late wake would otherwise come round to the glyph on
    /// screen, and the spinner would look stuck while the machine is busy.
    fn shown_animation(&mut self) -> usize {
        let frame = self.tabs.front().tui.animation_frame();
        let behind = frame.wrapping_sub(self.animation_shown);
        self.animation_shown = self
            .animation_shown
            .wrapping_add(behind.min(MAX_SHOWN_STEPS));
        self.animation_shown
    }

    /// After input was handled: pass on what the UIs asked of the
    /// session, ask for a frame, and count the time it took.
    fn settle(&mut self, started: Instant) {
        self.tabs.forward_events();
        self.dirty = true;
        self.stats.update(started.elapsed());
    }

    /// After what the session sent or a tick was handled: pass on what
    /// the UIs asked of the session, ask for a frame when the tab in front
    /// changed or the tab bar's `marks` did, and count the time it took.
    fn handled(&mut self, started: Instant, marks: &(u64, Vec<bool>)) {
        self.tabs.forward_events();
        let front = self.tabs.front_mut().tui.take_redraw();
        if front || self.bar_marks() != *marks {
            self.dirty = true;
        }
        if self.tabs.front_mut().tui.take_motion() {
            self.motion = true;
        }
        self.stats.update(started.elapsed());
    }

    /// What the tab bar shows that a tab's agents change: the tab in
    /// front, by id, and which tabs have an agent at work.
    fn bar_marks(&self) -> (u64, Vec<bool>) {
        let busy = self.tabs.iter().map(Tab::busy).collect();
        (self.tabs.front().id, busy)
    }

    fn clear_selections(&mut self) {
        for tab in self.tabs.iter_mut() {
            tab.tui.clear_selection();
        }
    }

    /// The part of the window below the tab bar, which the grid fills.
    fn grid_area(&self) -> Size {
        let bar = tab_bar::height(&self.metrics);
        Size::new(self.window.width, (self.window.height - bar).max(0.0))
    }

    /// Ring for what the UIs want noticed: a desktop notification when
    /// those are on, and the window asks for attention in place of the
    /// terminal bell.
    fn raise_alerts(&mut self) {
        // An agent is in one tab, so each tab rings for its own.
        let mut alerts = Vec::new();
        for tab in self.tabs.iter_mut() {
            alerts.extend(tab.tui.take_alerts());
        }
        if alerts.is_empty() {
            return;
        }
        let settings = self.tabs.settings().alerts;
        if settings.desktop {
            for alert in &alerts {
                aura_ui_terminal::alerts::desktop_notify(alert);
            }
        }
        if settings.bell {
            self.effects.push(Effect::Attention);
        }
    }

    /// Grid row `y` as the window shows it: a hosted panel's rows, which
    /// the grid leaves blank, from the panel's view, and the popups over
    /// it.
    fn shown_row(&self, y: u16) -> std::borrow::Cow<'_, [ratatui::buffer::Cell]> {
        let cols = usize::from(self.cols);
        let start = usize::from(y) * cols;
        let cells = self.cells.get(start..start + cols).unwrap_or_default();
        let row = crate::paint::panels::shown_row(&self.lists, y, cells);
        self.painter.overlay().over(y, row)
    }
}

#[cfg(test)]
mod tests;
