use super::*;
use crate::paint::View;
use crate::raster;
use crate::text;
use aura_ui::events::AgentSummary;
use aura_ui_terminal::{AnimationPace, Load};
use std::time::Duration;

mod dock;
mod effects;
mod frames;
pub(super) mod notes;
mod notes_sidekick;
mod pacing;
mod scroll_motion;
mod stream;

impl Shell {
    /// The grid as text, a line per row, as the window shows it.
    pub fn text(&self) -> String {
        let mut out = String::new();
        let drawn = self.cells.len() / usize::from(self.cols.max(1));
        for y in (0..self.rows).take(drawn) {
            for cell in self.shown_row(y).iter() {
                out.push_str(cell.symbol());
            }
            out.push('\n');
        }
        out
    }

    /// The window's text as it reads: the grid's rows, then what the
    /// chat painted of the conversation on screen, a line per text, then
    /// each row of the input as painted.
    pub fn shown_text(&self) -> String {
        let mut out = self.text();
        if let Some(view) = self.tabs.front().tui.chat_view() {
            out.push_str(&self.painter.chat().shown_text(&view.doc));
        }
        let input = self.painter.chat().input();
        for row in (0..input.rows()).filter_map(|index| input.row_text(index)) {
            out.push_str(row);
            out.push('\n');
        }
        out
    }
}

pub(super) struct Stage {
    pub shell: Shell,
    pub events: mpsc::Receiver<UiEvent>,
    pub now: Instant,
}

pub(super) fn stage() -> Stage {
    let (events, events_rx) = mpsc::channel(64);
    let options = Options {
        theme: None,
        appearance_file: None,
        verbose: false,
        tabs_file: None,
        selection_file: None,
    };
    let now = Instant::now();
    let mut shell = Shell::new(events, &options, now);
    shell.ticked = now;
    shell.animated = now;
    shell.blink_from = now;
    // Frames take real time and the clock here is made up.
    shell.stats.load = Load::fixed(AnimationPace::Twice);
    let mut stage = Stage {
        shell,
        events: events_rx,
        now,
    };
    stage.hold_real_time();
    stage
}

fn agent(id: &str, name: &str, running: bool) -> AgentSummary {
    AgentSummary {
        id: id.into(),
        name: name.into(),
        zns_id: format!("0://{name}"),
        running,
        ..AgentSummary::default()
    }
}

impl Stage {
    /// Keep what the terminal UIs time on the real clock still, so frames
    /// drawn on the made-up clock show the same however long the test
    /// really takes: on a loaded machine a FILES tab or a chat waiting
    /// for what it shows would otherwise say it is loading between two
    /// frames. Tabs opened later are held when [`Self::pixels`] draws.
    pub fn hold_real_time(&mut self) {
        for tab in self.shell.tabs.iter_mut() {
            tab.tui.hold_loading_waits();
        }
    }

    /// The frame at `self.now`, as pixels.
    pub fn pixels(&mut self) -> Vec<u8> {
        self.hold_real_time();
        let scene = self.shell.frame(self.now).clone();
        let mut pixels = Vec::new();
        text::with(|text| raster::paint(&scene, text.atlas(), &mut pixels));
        pixels
    }

    pub fn seed(&mut self, running: bool) {
        self.shell.commands([
            UiCommand::SetAgents(vec![agent("a1", "agent01", running)]),
            UiCommand::SetActiveAgent("a1".into()),
            // As a session says once it read the agent's plans, which
            // shows the chat bar's end.
            UiCommand::SetPlan(None),
        ]);
    }

    /// What the window asked of the session since the last call.
    pub fn asked(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            out.push(format!("{event:?}"));
        }
        out
    }

    /// The session's answer to creating the agent `id`, beside the
    /// one [`Self::seed`] lists.
    pub fn created(&mut self, id: &str, name: &str) {
        self.shell.commands([
            UiCommand::SetActiveAgent(id.into()),
            UiCommand::SetAgents(vec![agent("a1", "agent01", false), agent(id, name, false)]),
            UiCommand::SetActiveAgent(id.into()),
        ]);
    }

    /// Move the clock on and let the shell catch up.
    pub fn pass(&mut self, time: Duration) {
        self.now += time;
        self.shell.advance(self.now);
    }

    /// Block until the thumbnails asked for are decoded and draw the
    /// frame that takes them, so a test sees them painted without sleeping.
    pub fn land_thumbnails(&mut self) {
        self.shell.painter.chat_mut().wait_for_thumbnails();
        self.shell.dirty = true;
        self.shell.frame(self.now);
        assert!(!self.shell.painter.chat().waiting(), "none asked again");
    }
}

/// What `shell` last drew, painted again with nothing kept.
pub(super) fn afresh(shell: &Shell) -> Vec<u8> {
    afresh_from(shell, (&shell.cells, &shell.lists))
}

/// [`afresh`], from `cells` for the grid's and with the side panels'
/// `lists` drawn from their views.
pub(super) fn afresh_from(shell: &Shell, (cells, lists): (&[Cell], &[PanelList])) -> Vec<u8> {
    let view = View {
        size: shell.window,
        cells,
        cols: shell.cols,
        rows: shell.rows,
        prose: &shell.prose,
        content: &shell.content,
        panes: &shell.panes,
        bands: shell.tabs.front().tui.list_bands(),
        lists,
        cursor: shell.grid_cursor(),
        metrics: shell.metrics,
        palette: shell.palette,
        bar: &shell.bar,
        chrome: &shell.chrome,
        slide: shell.glide.slide(&shell.tabs.front().tui),
        slides: shell.tabs.front().tui.text_slides(),
        canvas: super::refresh::canvas_of(shell.tabs.front(), (&shell.tui_theme, shell.palette)),
        workflow: None,
        context: shell.context.as_ref(),
        fold: None,
        chat: super::refresh::chat_of(
            shell.tabs.front(),
            shell.chat_inputs(shell.ime.preedit.is_some()),
            shell.grid_cells(),
        ),
    };
    let mut pixels = Vec::new();
    text::with(|text| {
        let mut painter = Painter::default();
        painter.paint_with(&view, text);
        painter.apply_motion_with(shell.animation_shown, text);
        raster::paint(painter.scene(), text.atlas(), &mut pixels);
    });
    pixels
}
