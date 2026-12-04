use super::*;
use crate::paint::View;
use crate::raster;
use aura_ui::events::AgentSummary;
use aura_ui_terminal::{AnimationPace, Load};
use std::time::Duration;

#[path = "dock_tests.rs"]
mod dock_tests;
#[path = "stream_tests.rs"]
mod stream_tests;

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
    Stage {
        shell,
        events: events_rx,
        now,
    }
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
    /// The frame at `self.now`, as pixels.
    pub fn pixels(&mut self) -> Vec<u8> {
        let scene = self.shell.frame(self.now).clone();
        let mut pixels = Vec::new();
        text::with(|text| raster::paint(&scene, text.atlas(), &mut pixels));
        pixels
    }

    pub fn seed(&mut self, running: bool) {
        self.shell.commands([
            UiCommand::SetAgents(vec![agent("a1", "agent01", running)]),
            UiCommand::SetActiveAgent("a1".into()),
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

#[test]
fn the_first_frame_fills_the_window_with_the_ui() {
    let mut stage = stage();
    assert!(stage.shell.dirty(), "nothing is drawn yet");
    let scene = stage.shell.frame(stage.now).clone();
    assert!(!stage.shell.dirty());
    assert_eq!((scene.width, scene.height), (1320, 860));
    // Two rows fewer than the window alone holds: the tab bar is above.
    assert_eq!((stage.shell.cols, stage.shell.rows), (155, 45));
    assert!(scene.quads.len() > 500, "{} quads", scene.quads.len());
    let text = stage.shell.text();
    assert_eq!(text.lines().count(), 45);
    assert!(text.contains("No messages yet"), "{text}");
}

#[test]
fn commands_reach_the_tabs_and_ask_for_a_frame() {
    let mut stage = stage();
    stage.seed(false);
    let before = stage.pixels();
    assert!(!stage.shell.dirty());

    stage.shell.commands([
        UiCommand::StartStreaming,
        UiCommand::AppendText("a reply from the agent".into()),
    ]);
    assert!(stage.shell.dirty());
    let after = stage.pixels();
    assert!(stage.shell.shown_text().contains("a reply from the agent"));
    assert!(before != after, "the reply is on screen");
    assert!(stage.shell.take_effects().is_empty());
}

#[test]
fn commands_for_a_chat_off_screen_ask_for_no_frame() {
    let mut stage = stage();
    stage.shell.commands([
        UiCommand::SetAgents(vec![
            agent("a1", "agent01", false),
            agent("a2", "agent02", false),
        ]),
        UiCommand::SetActiveAgent("a1".into()),
    ]);
    stage.shell.frame(stage.now);
    let to = |agent: &str, command| UiCommand::ForAgent {
        agent_id: agent.into(),
        command: Box::new(command),
    };

    stage
        .shell
        .commands([to("a2", UiCommand::TurnStarted { prompt: None })]);
    assert!(stage.shell.dirty(), "the tab bar marks the tab at work");
    let before = stage.shell.frame(stage.now).clone();
    stage.shell.commands([
        to("a2", UiCommand::StartStreaming),
        to("a2", UiCommand::AppendText("off screen".into())),
    ]);
    assert!(!stage.shell.dirty(), "its chat is not on screen");
    assert!(before == *stage.shell.frame(stage.now));

    stage.shell.commands([
        to("a1", UiCommand::StartStreaming),
        to("a1", UiCommand::AppendText("on screen".into())),
    ]);
    assert!(stage.shell.dirty());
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
        canvas: super::refresh::canvas_of(shell.tabs.front(), &shell.tui_theme, shell.palette),
        workflow: None,
        context: shell.context.as_ref(),
        fold: None,
        chat: super::refresh::chat_of(
            shell.tabs.front(),
            shell.chat_inputs(shell.ime.preedit.is_some()),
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

#[test]
fn an_idle_window_wakes_once_a_second_and_looks_the_same() {
    let mut stage = stage();
    stage.seed(false);
    // No cursor blinks in a window without the keyboard.
    stage.shell.focused(false, stage.now);
    let before = stage.shell.frame(stage.now).clone();
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1)
    );

    stage.pass(Duration::from_millis(400));
    assert!(!stage.shell.dirty(), "nothing is due yet");
    stage.pass(Duration::from_millis(600));
    assert!(stage.shell.dirty(), "the second's ticks were made up");
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1)
    );
    let after = stage.shell.frame(stage.now).clone();
    assert!(before == after, "and nothing moved: nothing to show");
}

#[test]
fn a_working_agent_steps_its_animation_twice_a_tick() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + ANIMATION,
        "the loading animation steps halfway to the next tick"
    );
    stage.pass(ANIMATION - Duration::from_millis(1));
    assert!(!stage.shell.dirty());
    stage.pass(Duration::from_millis(1));
    assert!(stage.shell.dirty(), "a step turns the spinners");
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.stats.retouched, 1,
        "that step retouches the quads already on screen"
    );

    // Held up for a while, it makes the steps up and is on time again.
    stage.pass(Duration::from_millis(730));
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_millis(20)
    );
    // After a night asleep it does not spin through the night.
    stage.pass(Duration::from_secs(8 * 60 * 60));
    assert_eq!(stage.shell.deadline(stage.now), stage.now + ANIMATION);
}

#[test]
fn a_late_frame_still_turns_the_spinner() {
    use aura_ui_terminal::animation::braille_frame;
    let mut stage = stage();
    stage.shell.stats.load = Load::fixed(AnimationPace::Once);
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);

    // A whole lap of the spinner's ten glyphs, then a gap long enough
    // that the ticks made up are clamped.
    for gap in [TICK * 10, Duration::from_secs(3)] {
        let shown = stage.shell.animation_shown;
        let before = stage.shell.tabs.front().tui.animation_frame();
        stage.pass(gap);
        let stepped = stage
            .shell
            .tabs
            .front()
            .tui
            .animation_frame()
            .wrapping_sub(before);
        assert_eq!(
            stepped % 10,
            0,
            "the UI's own frame came round to its glyph"
        );
        stage.shell.frame(stage.now);
        assert_eq!(
            stage.shell.animation_shown,
            shown.wrapping_add(MAX_SHOWN_STEPS),
            "the frame drawn moves on a couple of steps"
        );
        assert_ne!(
            braille_frame(stage.shell.animation_shown),
            braille_frame(shown),
            "so the spinner on screen turns after {gap:?}"
        );
    }
}

#[test]
fn an_agent_at_work_in_a_tab_behind_leaves_the_tab_in_front_still() {
    let mut stage = stage();
    let (events, _asked) = mpsc::channel(64);
    let restore = vec![vec!["a1".to_owned()], vec!["a3".to_owned()]];
    stage.shell.tabs = Tabs::new(events, stage.shell.tabs.settings(), restore);
    stage.shell.commands([UiCommand::SetAgents(vec![
        agent("a1", "agent01", true),
        agent("a3", "agent03", false),
    ])]);
    stage.shell.tabs.focus(1);
    assert!(!stage.shell.tabs.front().busy(), "a3 in front is idle");
    assert!(stage.shell.tabs.iter().any(Tab::busy), "a1 behind works");
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "the agent behind keeps the ticks coming, with no steps between"
    );

    stage.pass(TICK);
    stage.shell.frame(stage.now);
    stage.pass(ANIMATION);
    assert!(!stage.shell.dirty(), "nothing in front moved halfway");
}

#[test]
fn a_busy_window_steps_its_animation_only_with_the_tick() {
    let mut stage = stage();
    stage.shell.stats.load = Load::fixed(AnimationPace::Once);
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.pass(TICK);
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "no steps between ticks while the window has no time for them"
    );
}

#[test]
fn a_notification_steps_the_animation_twice_with_the_tick() {
    let mut stage = stage();
    stage.seed(true);
    stage.shell.focused(false, stage.now);
    stage.shell.copied(3, Ok(()));
    stage.shell.frame(stage.now);
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + TICK,
        "a step under a notification draws everything, so none between ticks"
    );
    let frame = stage.shell.tabs.front().tui.animation_frame();
    stage.pass(TICK);
    assert_eq!(
        stage.shell.tabs.front().tui.animation_frame(),
        frame.wrapping_add(2),
        "the tick takes both steps, so the animation keeps its speed"
    );
}

#[test]
fn a_notice_draws_every_frame_while_it_moves_and_wakes_the_window_to_go() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.focused(false, stage.now);
    stage.shell.frame(stage.now);
    stage.shell.copied(3, Ok(()));
    stage.shell.frame(stage.now);
    assert!(
        stage.shell.dirty(),
        "the border is on its way up: the next frame draws it further"
    );

    stage.shell.tabs.front_mut().tui.settle_notification();
    stage.shell.frame(stage.now);
    assert!(!stage.shell.dirty(), "held still, it draws no frames");
    // The terminal UI keeps the real time, which stands still here.
    let due = stage.shell.tabs.front().tui.notice_due().expect("held");
    let early = due.saturating_duration_since(stage.now) - Duration::from_millis(500);
    stage.pass(early);
    assert_eq!(
        stage.shell.deadline(stage.now),
        due,
        "the window wakes as the notice is due to go, before the next tick"
    );
    stage.shell.frame(stage.now);
    stage.pass(Duration::from_millis(501));
    assert!(stage.shell.dirty(), "and draws it going");
}

#[test]
fn the_cursor_blinks_only_while_the_window_has_the_keyboard() {
    let mut stage = stage();
    stage.seed(false);
    let on = stage.pixels();
    assert!(stage.shell.cursor.is_some(), "the input line has a cursor");
    assert_eq!(stage.shell.deadline(stage.now), stage.now + BLINK);

    stage.pass(BLINK - Duration::from_millis(1));
    assert!(!stage.shell.dirty());
    stage.pass(Duration::from_millis(1));
    assert!(stage.shell.dirty(), "half a blink on, the cursor goes");
    let off = stage.pixels();
    assert!(on != off);
    // The second's ticks come due before the cursor is back.
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1) - BLINK
    );

    stage.shell.focused(false, stage.now);
    assert!(on == stage.pixels(), "solid without the keyboard");
    // Nothing left to wake for but the second's ticks.
    assert_eq!(
        stage.shell.deadline(stage.now),
        stage.now + Duration::from_secs(1) - BLINK
    );
    stage.pass(Duration::from_millis(400));
    assert!(!stage.shell.dirty());
}

#[test]
fn a_denser_display_draws_the_same_grid_with_more_pixels() {
    let mut stage = stage();
    stage.shell.frame(stage.now);
    let grid = (stage.shell.cols, stage.shell.rows);
    let cell = stage.shell.metrics.cell;

    stage.shell.resized(Size::new(2640.0, 1720.0), 2.0);
    assert!(stage.shell.dirty());
    let scene = stage.shell.frame(stage.now).clone();
    assert_eq!((scene.width, scene.height), (2640, 1720));
    assert_eq!(stage.shell.metrics.cell.height, cell.height * 2.0);
    assert_eq!(stage.shell.metrics.pad, 12.0, "and the space around it");
    let (cols, rows) = (stage.shell.cols, stage.shell.rows);
    assert!(cols.abs_diff(grid.0) <= 1 && rows.abs_diff(grid.1) <= 1);
}

#[test]
fn a_bell_asks_for_attention() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    assert!(stage.shell.take_effects().is_empty());
    let alerts = stage.shell.tabs.settings().alerts;
    if alerts.desktop {
        // Not from a test: it would pop up a notification.
        return;
    }
    stage.shell.commands([UiCommand::ForAgent {
        agent_id: "a1".into(),
        command: Box::new(UiCommand::RequestApproval {
            id: "r1".into(),
            tool: "run_command".into(),
            description: "rm -rf target/".into(),
            always: "`rm` commands in this project".into(),
        }),
    }]);
    let effects = stage.shell.take_effects();
    assert_eq!(
        effects.contains(&Effect::Attention),
        alerts.bell,
        "{effects:?}"
    );
}

#[test]
fn the_attach_button_opens_the_file_picker_and_picked_files_attach() {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.frame(stage.now);
    stage.shell.take_effects();
    let tab = stage.shell.tabs.front().id;
    stage.shell.tabs.front_mut().tui.request_attach();
    stage.shell.frame(stage.now);
    assert!(stage
        .shell
        .take_effects()
        .contains(&Effect::PickFiles { tab }));
    let dir = std::env::temp_dir().join(format!("aura-picker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.txt");
    std::fs::write(&file, "hello").unwrap();
    stage.shell.files_picked(tab, &[file]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(stage.shell.tabs.front().tui.input().contains("[file 1]"));
}
