//! The icons with the front end drawing them itself
//! ([`crate::App::set_host_icons`]), in the chat column, the lists'
//! headings and buttons and the menus: each takes the cell its plain glyph
//! takes, holding the icon's private-use character instead, and nothing
//! else on screen moves. A menu's frame edges are hosted in place the
//! same way.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{QueuedItemView, TodoState, UiCommand};
use crate::Icon;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// The screen `setup` makes, drawn 120 columns wide with the plain glyphs
/// and with hosted icons.
fn twin(setup: impl Fn(&mut crate::App)) -> (Buffer, Buffer) {
    // Both on one held clock: the screens differ only in their icons,
    // however long the machine takes between drawing them.
    let mut plain = crate::App::new();
    plain.hold_frame_time();
    setup(&mut plain);
    let mut hosted = crate::App::new();
    hosted.set_frame_time(Some(plain.frame_now()));
    hosted.hold_frame_time();
    hosted.set_host_icons(true);
    setup(&mut hosted);
    (
        render_buffer(&mut plain, 120),
        render_buffer(&mut hosted, 120),
    )
}

/// The icons the hosted screen draws where the plain one has their
/// glyphs, failing on any other cell that differs.
fn icons_in_place(plain: &Buffer, hosted: &Buffer) -> Vec<Icon> {
    assert_eq!(plain.area, hosted.area);
    let mut found = Vec::new();
    for y in 0..plain.area.height {
        for x in 0..plain.area.width {
            let (was, is) = (plain[(x, y)].symbol(), hosted[(x, y)].symbol());
            if was == is {
                continue;
            }
            // A menu's frame is the popup card's, hosted in place too.
            let edge = is
                .chars()
                .next()
                .and_then(aura_ui::popup::PopupEdge::from_char);
            if edge.is_some_and(|edge| edge.fallback() == was) {
                continue;
            }
            let icon = is.chars().next().and_then(Icon::from_char);
            let icon = icon.unwrap_or_else(|| panic!("({x}, {y}): {was:?} became {is:?}"));
            assert!(
                stands_for(icon).contains(&was),
                "({x}, {y}): {icon:?} for {was:?}"
            );
            found.push(icon);
        }
    }
    found
}

/// The plain glyphs `icon` is drawn in place of: its own. The agent
/// row's archive button is the archive icon in a terminal too.
fn stands_for(icon: Icon) -> Vec<&'static str> {
    vec![icon.fallback()]
}

fn assert_has(found: &[Icon], wanted: &[Icon]) {
    for icon in wanted {
        assert!(found.contains(icon), "{icon:?} missing from {found:?}");
    }
}

#[test]
fn the_queue_panels_actions_and_toggle_are_hosted_in_place() {
    let (plain, hosted) = twin(|app| {
        app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
            id: 1,
            text: "message".into(),
            editable: true,
            urgent: false,
        }]));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    });
    let found = icons_in_place(&plain, &hosted);
    assert_has(
        &found,
        &[Icon::Send, Icon::Edit, Icon::Close, Icon::Subtract],
    );
}

#[test]
fn the_todo_drawers_maximize_button_is_hosted_in_place() {
    let (plain, hosted) = twin(|app| {
        app.process_command(UiCommand::SetTodos(vec![
            todo("Write the parser", TodoState::InProgress),
            todo("Test it", TodoState::Pending),
        ]));
    });
    assert_has(&icons_in_place(&plain, &hosted), &[Icon::Maximize]);
}

#[test]
fn an_inbox_message_and_a_code_blocks_copy_button_are_hosted_in_place() {
    let header = crate::inbox::header(
        crate::inbox::InboxKind::Assignment,
        "3f9a",
        "PRC1",
        "#site coordinator",
        "Fix the tokenizer",
    );
    let (plain, hosted) = twin(|app| {
        app.add_message(Message::new(
            MessageRole::User,
            &format!("{header}\n\nThe last token is dropped."),
        ));
        app.add_message(Message::new(
            MessageRole::Assistant,
            "Run this:\n\n```bash\nls\n```",
        ));
    });
    assert_has(
        &icons_in_place(&plain, &hosted),
        &[Icon::FoldClosed, Icon::Copy],
    );
}

#[test]
fn a_hosted_copy_button_still_copies_its_code() {
    let mut app = crate::App::new();
    app.set_host_icons(true);
    app.add_message(Message::new(
        MessageRole::Assistant,
        "Run this:\n\n```bash\nls -la\n```",
    ));
    let buffer = render_buffer(&mut app, 120);
    let button = format!("{}  Copy", Icon::Copy.hosted());
    let row = row_of(&buffer, &button);
    let (column, _) = find_cell(&buffer, row, &button).expect("the button");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        mouse_at(&mut app, kind, (column, row));
    }
    assert!(app.copy_pending(), "the click asked for a copy");
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("ls -la"));
}

#[test]
fn a_lists_fold_headings_chevrons_are_hosted_in_place() {
    // Two channel groups, the second folded: an open and a folded
    // heading, the shared foldable list heading.
    let grouped = |hosted: bool| {
        let mut app = super::channels::channels_app();
        app.set_host_icons(hosted);
        let open = app.add_channel_group().expect("room for a group");
        assert!(app.move_channel_to_group("c1", Some(&open)));
        let folded = app.add_channel_group().expect("room for a group");
        app.toggle_channel_group(&folded);
        app
    };
    let (mut plain, mut hosted) = (grouped(false), grouped(true));
    let (plain, hosted) = (
        render_buffer(&mut plain, 120),
        render_buffer(&mut hosted, 120),
    );
    assert_has(
        &icons_in_place(&plain, &hosted),
        &[Icon::FoldOpen, Icon::FoldClosed],
    );
}

#[test]
fn the_footers_local_mark_is_the_laptop_and_the_docks_home_the_house() {
    let (plain, hosted) = twin(|_| {});
    let found = icons_in_place(&plain, &hosted);
    assert_has(&found, &[Icon::Laptop, Icon::Home]);
    let footer = hosted.area.height - 1;
    let on_footer = |c: char| {
        (0..hosted.area.width)
            .filter(|&x| hosted[(x, footer)].symbol().starts_with(c))
            .count()
    };
    assert_eq!(
        on_footer(Icon::Laptop.codepoint()),
        1,
        "local is the laptop"
    );
    // The footer row's one house is the dock's, under the left panel.
    assert_eq!(on_footer(Icon::Home.codepoint()), 1, "not Home's house");
}

#[test]
fn a_channels_info_headings_are_hosted_in_place() {
    let plain_app = || super::channels::channel_info_app(None);
    let mut plain = plain_app();
    let mut hosted = plain_app();
    hosted.set_host_icons(true);
    let (plain, hosted) = (
        render_buffer(&mut plain, 140),
        render_buffer(&mut hosted, 140),
    );
    let found = icons_in_place(&plain, &hosted);
    assert!(
        found.iter().filter(|&&icon| icon == Icon::FoldOpen).count() > 1,
        "the info sections: {found:?}"
    );
    // The hosted panel's view draws the same cells as the grid.
    let mut app = plain_app();
    app.set_host_icons(true);
    app.set_host_panels(true);
    render_buffer(&mut app, 140);
    let headings: Vec<bool> = app
        .pane_views()
        .iter()
        .filter_map(crate::view::PaneView::list)
        .flat_map(|list| &list.rows)
        .filter_map(|row| match row {
            crate::view::ListRow::Heading(heading) => Some(heading.icons),
            _ => None,
        })
        .collect();
    assert!(!headings.is_empty(), "a list with headings is handed over");
    assert!(headings.iter().all(|&icons| icons), "with the icons");
}

#[test]
fn a_hovered_agents_archive_button_is_hosted_in_place() {
    use crate::events::{AgentSummary, UiCommand};
    let (plain, hosted) = twin(|app| {
        app.process_command(UiCommand::SetAgents(vec![AgentSummary {
            id: "aa".to_string(),
            name: "Terminal Agent".to_string(),
            last_active_ms: Some(aura_core_types::time::now_ms() - 3 * 60 * 1000),
            ..Default::default()
        }]));
        let buffer = render_buffer(app, 120);
        let row = row_of(&buffer, "Terminal Ag");
        let (column, _) = find_cell(&buffer, row, "Terminal Ag").expect("the agent");
        mouse_at(app, MouseEventKind::Moved, (column, row));
    });
    let found = icons_in_place(&plain, &hosted);
    assert_has(&found, &[Icon::Archive]);
    let archive = Icon::Archive.fallback();
    let row = row_of(&plain, &format!(" {archive}   3m "));
    let (column, _) = find_cell(&plain, row, archive).expect("the button");
    assert_eq!(
        hosted[(column, row)].symbol(),
        Icon::Archive.hosted().trim_end()
    );
    assert_eq!(
        hosted[(column + 1, row)].symbol(),
        " ",
        "blank under the icon's right half"
    );
}

#[test]
fn a_menus_submenu_mark_is_hosted_in_place() {
    let open_menu = |app: &mut crate::App| {
        let buffer = render_buffer(app, 120);
        let row = row_of(&buffer, "#  zode");
        let (column, _) = find_cell(&buffer, row, "#  zode").expect("the channel");
        mouse_at(app, MouseEventKind::Down(MouseButton::Right), (column, row));
    };
    let mut plain = super::channels::channels_app();
    let mut hosted = super::channels::channels_app();
    hosted.set_host_icons(true);
    open_menu(&mut plain);
    open_menu(&mut hosted);
    let (plain, hosted) = (
        render_buffer(&mut plain, 120),
        render_buffer(&mut hosted, 120),
    );
    let row = row_of(&plain, "Move to group");
    assert!(find_cell(&plain, row, "›").is_some(), "the plain mark");
    assert_has(&icons_in_place(&plain, &hosted), &[Icon::Submenu]);
}
