//! The right-click menu is a layer over the frame: opening it changes no
//! cell outside its boxes and nothing the frame records for a front end
//! (the content runs, prose rows and list bands), putting back what it
//! hid gives the frame with no menu, and closing it gives that frame
//! again.

use super::*;
use crate::app::ListPitch;
use crate::events::{ChannelSummary, MessageData, MessageRole};
use ratatui::buffer::Buffer;

const HEIGHT: u16 = 30;
/// The desktop's pitch: list rows half a row taller than their cells.
const TALL: ListPitch = ListPitch { cell: 18, gap: 9 };

/// What a frame records for a front end besides its cells.
#[derive(Debug, PartialEq)]
struct Record {
    content: Vec<crate::app::ContentRun>,
    prose: Vec<crate::app::ProseRow>,
    bands: Vec<crate::app::ListBand>,
}

fn record(app: &App) -> Record {
    Record {
        content: app.content_runs().to_vec(),
        prose: app.prose_rows().to_vec(),
        bands: app.list_bands().to_vec(),
    }
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

/// Draw `app` with the pointer resting on `at`, right-click there and
/// draw again, then close the menu with Esc and draw a third time; check
/// the menu moved nothing under it at any point.
fn assert_menu_is_an_overlay(app: &mut App, at: (u16, u16)) {
    mouse(app, MouseEventKind::Moved, at);
    let before = frame(app);
    let recorded = record(app);
    assert!(app.overlay().is_empty(), "no menu yet");

    mouse(app, MouseEventKind::Down(MouseButton::Right), at);
    mouse(app, MouseEventKind::Up(MouseButton::Right), at);
    assert!(
        app.context_menu().is_some(),
        "the right click opened a menu"
    );
    // The row the menu was opened on is lit by it as the pointer lit it.
    mouse(app, MouseEventKind::Moved, at);
    let open = frame(app);
    let overlay = app.overlay().clone();
    assert!(!overlay.is_empty(), "the menu was drawn");
    assert_ne!(open, before, "the menu shows");
    assert_same_outside(&before, &open, &overlay);
    assert_eq!(record(app), recorded, "the frame records the same layout");
    let mut restored = open.clone();
    overlay.restore(&mut restored.content, restored.area.width);
    assert_eq!(restored, before, "under the menu, the frame without it");

    app.handle_key(key(KeyCode::Esc));
    assert!(app.context_menu().is_none());
    mouse(app, MouseEventKind::Moved, at);
    assert_eq!(frame(app), before, "closed, the frame as before");
    assert_eq!(record(app), recorded);
}

/// The frame `app` draws, as the front end gets it: its own cells, not
/// what a terminal shows after the frame's changes (which leaves the
/// cells after a packed prose row's two-column symbols as they were).
fn frame(app: &mut App) -> Buffer {
    use ratatui::{backend::TestBackend, Terminal};
    // On a held clock: frames compared whole show the same FILES tab
    // wait, however long the machine takes between them.
    app.hold_frame_time();
    let mut terminal = Terminal::new(TestBackend::new(120, HEIGHT)).unwrap();
    let theme = crate::Theme::cyber();
    let drawn = terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
    drawn.buffer.clone()
}

/// Every cell of `open` outside the menu's boxes is the one in `before`.
fn assert_same_outside(before: &Buffer, open: &Buffer, overlay: &crate::app::Overlay) {
    let area = before.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if overlay.covers(x, y) {
                continue;
            }
            assert_eq!(open[(x, y)], before[(x, y)], "cell {x}, {y} moved");
        }
    }
}

/// The app with a reply in its chat, measured as a proportional face.
fn chatting() -> App {
    let (mut app, _rx) = app();
    app.set_prose_measure(|text, _| {
        f32::from(u16::try_from(text.chars().count()).unwrap_or(u16::MAX)) * 0.6
    });
    let reply = "Here is a reply long enough to run under the menu, word after word, \
                 so the menu opens over prose that a front end sets in its own face.";
    app.process_command(UiCommand::ShowMessage(MessageData::new(
        MessageRole::Assistant,
        reply,
    )));
    app
}

#[test]
fn the_input_paste_menu_moves_nothing_under_it() {
    let mut app = chatting();
    // Enough replies that the chat's prose runs down to the input, where
    // the menu opens over it.
    for _ in 0..6 {
        app.process_command(UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            "Another reply, so the chat fills to the input box and on under the menu.",
        )));
    }
    for c in "some typed words".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    draw(&mut app, HEIGHT);
    let input = app.areas.input.expect("the input is drawn");
    assert_menu_is_an_overlay(&mut app, (input.x + 2, input.y));
}

#[test]
fn the_chat_text_menu_moves_nothing_under_it() {
    let mut app = chatting();
    let rows = screen(&mut app, HEIGHT);
    let (x, y) = cell_of(&rows, "Her");
    assert!(!app.prose_rows().is_empty(), "the reply is prose");
    assert_menu_is_an_overlay(&mut app, (x + 4, y));
}

#[test]
fn a_project_menu_moves_nothing_under_it() {
    let (mut app, _rx) = app();
    let rows = screen(&mut app, HEIGHT);
    assert_menu_is_an_overlay(&mut app, cell_of(&rows, "CC"));
}

#[test]
fn a_project_menu_over_a_taller_list_moves_nothing_under_it() {
    let (mut app, _rx) = app();
    app.set_list_pitch(TALL);
    let rows = screen(&mut app, HEIGHT);
    assert!(!app.list_bands().is_empty(), "the list is a band");
    assert_menu_is_an_overlay(&mut app, cell_of(&rows, "AA"));
}

#[test]
fn a_channel_menu_moves_nothing_under_it() {
    let (mut app, _rx) = app();
    app.set_list_pitch(TALL);
    let channels = (0..6)
        .map(|n| ChannelSummary {
            id: format!("c{n}"),
            slug: format!("channel{n}"),
            ..ChannelSummary::default()
        })
        .collect();
    app.process_command(UiCommand::SetChannels(channels));
    app.set_agents_tab(AgentsTab::Channels);
    let rows = screen(&mut app, HEIGHT);
    assert_menu_is_an_overlay(&mut app, cell_of(&rows, "channel1"));
    assert!(
        rows.iter().all(|row| !row.contains("Edit channel")),
        "the first frame had no menu"
    );
}

/// `#zode` with two of its members at work, on CHANNELS, the chat
/// beside it holding a reply.
fn channel_at_work() -> App {
    let mut app = chatting();
    let member = |id: &str, code: &str| AgentSummary {
        id: id.into(),
        name: format!("{code}: a long task title"),
        code: Some(code.into()),
        title: Some("A long task title".into()),
        running: true,
        workspace: Some(crate::workspace::WorkspaceView {
            repo: Some("cypher-asi/aura-harness".into()),
            branch: Some(format!("aura/{id}-branch")),
            folder: Some("/srv/code/aura-harness".into()),
        }),
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".into(),
        slug: "zode".into(),
        coordinator_id: "co".into(),
        members: vec![member("m1", "RUS431"), member("m2", "RUS429")],
        ..ChannelSummary::default()
    }]));
    app.set_agents_tab(AgentsTab::Channels);
    app.open_channel_by_id("c1");
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    for _ in 0..3 {
        app.process_command(UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            "A reply in the channel, long enough to wrap under the card of agents at work.",
        )));
    }
    app
}

/// The card of a channel's agents at work, open while the pointer is on
/// the count its row ends in, is drawn over the chat and moves nothing
/// there: the chat's cells and prose are those of the frame without it.
#[test]
fn the_channels_card_of_agents_at_work_moves_nothing_under_it() {
    let mut app = channel_at_work();
    let rows = screen(&mut app, HEIGHT);
    let (slug, y) = cell_of(&rows, "zode");
    let line: Vec<char> = rows[usize::from(y)].chars().collect();
    let count = (usize::from(slug)..line.len())
        .find(|&x| line[x] == '2')
        .expect("the row ends in its count");
    let count = u16::try_from(count).unwrap();
    // The list's row is lit one way on its slug and another on its
    // count; the chat right of the list is what must not move.
    let chat_from = count + 2;

    mouse(&mut app, MouseEventKind::Moved, (slug, y));
    let before = frame(&mut app);
    let prose = app.prose_rows().to_vec();
    assert!(
        !prose.is_empty(),
        "the chat holds prose:\n{}",
        rows.join("\n")
    );
    mouse(&mut app, MouseEventKind::Moved, (count, y));
    let open = frame(&mut app);
    let overlay = app.overlay().clone();
    assert!(!overlay.is_empty(), "the card is drawn");
    assert_ne!(open, before, "the card shows");
    let mut restored = open.clone();
    overlay.restore(&mut restored.content, restored.area.width);
    for y in 0..HEIGHT {
        for x in chat_from..120 {
            assert_eq!(restored[(x, y)], before[(x, y)], "cell {x}, {y} moved");
        }
    }
    assert_eq!(app.prose_rows(), prose, "the chat's prose is as before");

    mouse(&mut app, MouseEventKind::Moved, (slug, y));
    assert_eq!(frame(&mut app), before, "closed, the frame as before");
}
