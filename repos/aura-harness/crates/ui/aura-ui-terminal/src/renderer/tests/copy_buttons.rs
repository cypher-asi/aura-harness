use super::*;

#[test]
fn clicking_copy_log_copies_the_log_and_says_so() {
    use crate::events::{LogRunView, LogView, UiCommand};
    use crossterm::event::{MouseButton, MouseEventKind};

    let mut app = crate::App::new();
    app.select_pane_tab(crate::PaneTab::Chat(crate::ChatTab::Log));
    app.process_command(UiCommand::LogView(Box::new(LogView {
        path: "/runs/r/log.json".into(),
        json: "{\"whole\":true}".into(),
        runs: vec![LogRunView {
            run_id: "r".into(),
            title: "fix it".into(),
            ..LogRunView::default()
        }],
        ..LogView::default()
    })));
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, "⧉  Copy");
    let (column, _) = find_cell(&buffer, row, "⧉  Copy").unwrap();
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (column, row),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (column, row),
    );
    assert!(app.copy_pending(), "the click asked for a copy");
    let buffer = render_buffer(&mut app, 120);
    assert!(
        find_cell(&buffer, row, "✓  Copied").is_some(),
        "the button says so at once"
    );
    assert_eq!(
        app.take_copy_text(&buffer).as_deref(),
        Some("{\"whole\":true}")
    );
    app.notify_copied(14, &Ok(()));
    assert!(app
        .notification()
        .is_some_and(|(message, _)| message.contains("Copied the log")));
    app.age_copied(crate::design::COPIED_FLASH);
    app.tick();
    let buffer = render_buffer(&mut app, 120);
    assert!(
        find_cell(&buffer, row, "⧉  Copy").is_some(),
        "the button reverts once the flash is over"
    );
}

#[test]
fn clicking_a_code_blocks_copy_button_copies_its_code() {
    use crate::components::{Message, MessageRole};
    use crossterm::event::{MouseButton, MouseEventKind};

    let code = "cargo test -p aura-ui-terminal\necho done";
    let mut app = crate::App::new();
    app.add_message(Message::new(MessageRole::User, "how do I test it?"));
    app.add_message(Message::new(
        MessageRole::Assistant,
        &format!("Run this:\n\n```bash\n{code}\n```\n\nThen check the output."),
    ));
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, "⧉  Copy");
    let (column, _) = find_cell(&buffer, row, "⧉  Copy").unwrap();

    // Hovering lights the button as every button lights.
    mouse_at(&mut app, MouseEventKind::Moved, (column, row));
    let buffer = render_buffer(&mut app, 120);
    let (_, style) = find_cell(&buffer, row, "⧉  Copy").unwrap();
    assert_eq!(style.fg, Some(test_theme().colors.list_primary));
    assert_eq!(style.bg, Some(test_theme().colors.surface_hover));

    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (column, row),
    );
    mouse_at(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (column, row),
    );
    assert!(app.copy_pending(), "the click asked for a copy");
    assert!(app.selection().is_none(), "the click started no selection");
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some(code));
    app.notify_copied(code.chars().count(), &Ok(()));
    assert!(app
        .notification()
        .is_some_and(|(message, _)| message.contains("Copied the code")));
}

#[test]
fn a_code_blocks_copy_button_shows_copied_at_once_and_reverts_in_place() {
    use crate::components::{Message, MessageRole, CODE_COPY};

    let mut app = crate::App::new();
    app.add_message(Message::new(
        MessageRole::Assistant,
        "Run this:\n\n```bash\nls\n```",
    ));
    let buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, "⧉  Copy");
    let (icon, _) = find_cell(&buffer, row, "⧉  Copy").unwrap();
    // The icon sits after the button's padding and centring.
    let start = icon - 2;
    let width = u16::try_from(CODE_COPY.width()).unwrap();
    let area = ratatui::layout::Rect::new(start, row, width, 1);
    assert_eq!(shown(&buffer, area), CODE_COPY.text(false));
    click(&mut app, (icon, row));
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(shown(&buffer, area), " ✓  Copied ", "the check, at once");
    let (_, style) = find_cell(&buffer, row, "✓  Copied").unwrap();
    assert_eq!(style.fg, Some(test_theme().colors.success));
    assert_eq!(
        buffer[(start + width, row)].symbol(),
        "─",
        "the border did not move"
    );
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("ls"));
    // Still showing it copied, the button takes another click.
    app.drop_covered_code_copies(&buffer);
    click(&mut app, (icon, row));
    assert!(app.copy_pending(), "the copied button still copies");
    app.age_copied(crate::design::COPIED_FLASH);
    app.tick();
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(shown(&buffer, area), CODE_COPY.text(false), "reverted");
}

#[test]
fn a_copy_button_drawn_over_does_not_copy() {
    use crate::components::{Message, MessageRole};
    use crossterm::event::{MouseButton, MouseEventKind};

    let mut app = crate::App::new();
    app.add_message(Message::new(
        MessageRole::Assistant,
        "Run this:\n\n```bash\nls\n```",
    ));
    let mut buffer = render_buffer(&mut app, 120);
    let row = row_of(&buffer, "⧉  Copy");
    let (column, _) = find_cell(&buffer, row, "⧉  Copy").unwrap();
    // A menu drawn over the button, as the slash menu is after the chat.
    buffer.set_string(column, row, "/clear  ", ratatui::style::Style::default());
    app.drop_covered_code_copies(&buffer);
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (column, row),
    );
    assert!(!app.copy_pending(), "nothing to copy under the menu");
}

/// INFO of a channel whose project has a folder, drawn once.
fn info_with_project() -> crate::App {
    let mut app = super::channels::channel_info_app(Some(crate::events::ChannelProjectView {
        id: "p1".to_string(),
        name: "zodeproj".to_string(),
        folder: "/src/zodeproj".to_string(),
        github: None,
    }));
    render_buffer(&mut app, 140);
    app
}

/// Where the copy button on INFO's `section` heading was drawn.
pub(super) fn info_button(
    app: &crate::App,
    section: crate::app::InfoSection,
) -> ratatui::layout::Rect {
    let key = crate::app::CopyKey::ChannelInfo(section);
    let spot = app.copy_spots().iter().find(|spot| spot.key == key);
    spot.expect("the heading has a copy button").area
}

/// What the cells of `area` on `buffer` say.
fn shown(buffer: &ratatui::buffer::Buffer, area: ratatui::layout::Rect) -> String {
    (area.x..area.right())
        .map(|x| buffer[(x, area.y)].symbol())
        .collect()
}

/// A left click at `at`.
pub(super) fn click(app: &mut crate::App, at: (u16, u16)) {
    use crossterm::event::{MouseButton, MouseEventKind};
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn a_copy_button_on_a_heading_copies_without_folding_the_heading() {
    use crate::app::InfoSection;
    let mut app = info_with_project();
    let button = info_button(&app, InfoSection::Channel);
    assert!(app.channel_info_open(InfoSection::Channel));
    click(&mut app, (button.x + 1, button.y));
    assert!(
        app.channel_info_open(InfoSection::Channel),
        "the click stays on the button: the heading under it does not fold"
    );
    assert!(app.copy_pending(), "the click asked for a copy");
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("#zode"));
    let project = info_button(&app, InfoSection::Project);
    click(&mut app, (project.x + 1, project.y));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(
        app.take_copy_text(&buffer).as_deref(),
        Some("/src/zodeproj")
    );
    assert!(app.channel_info_open(InfoSection::Project));
}

#[test]
fn a_click_on_the_headings_label_still_folds_it() {
    use crate::app::InfoSection;
    let mut app = info_with_project();
    let button = info_button(&app, InfoSection::Channel);
    let buffer = render_buffer(&mut app, 140);
    // INFO's own heading, right of the left panel's CHANNELS.
    let (label, _) = find_cell(&buffer, button.y, "CHANNEL ").expect("its label");
    click(&mut app, (label, button.y));
    assert!(!app.channel_info_open(InfoSection::Channel));
    assert!(!app.copy_pending());
}

#[test]
fn the_copy_button_shows_a_check_at_once_and_reverts() {
    use crate::app::InfoSection;
    let mut app = info_with_project();
    let button = info_button(&app, InfoSection::Channel);
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(shown(&buffer, button).trim(), "⧉");
    click(&mut app, (button.x + 1, button.y));
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(shown(&buffer, button).trim(), "✓", "the check, at once");
    let check = buffer[(button.x + 1, button.y)].fg;
    assert_eq!(check, test_theme().colors.success);
    app.age_copied(crate::design::COPIED_FLASH);
    app.tick();
    let buffer = render_buffer(&mut app, 140);
    assert_eq!(shown(&buffer, button).trim(), "⧉", "reverted");
    assert_eq!(
        info_button(&app, InfoSection::Channel),
        button,
        "it did not move"
    );
}

#[test]
fn the_pointer_on_a_copy_button_lights_the_button_not_the_heading() {
    use crate::app::{CopyKey, HoverTarget, InfoSection};
    use crossterm::event::MouseEventKind;
    let mut app = info_with_project();
    let button = info_button(&app, InfoSection::Channel);
    mouse_at(&mut app, MouseEventKind::Moved, (button.x + 1, button.y));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::CopyButton(CopyKey::ChannelInfo(
            InfoSection::Channel
        )))
    );
    let buffer = render_buffer(&mut app, 140);
    let colors = test_theme().colors;
    assert_eq!(buffer[(button.x + 1, button.y)].bg, colors.surface_hover);
    assert_ne!(buffer[(button.x - 2, button.y)].bg, colors.surface_hover);
}

#[test]
fn a_copy_button_drawn_over_gives_the_click_to_what_covers_it() {
    use crate::app::InfoSection;
    let mut app = info_with_project();
    let button = info_button(&app, InfoSection::Channel);
    let mut buffer = render_buffer(&mut app, 140);
    buffer.set_string(button.x, button.y, "menu", ratatui::style::Style::default());
    app.drop_covered_copy_buttons(&buffer);
    assert!(app.copy_spots().is_empty() || app.copy_spots().iter().all(|s| s.area != button));
    click(&mut app, (button.x + 1, button.y));
    assert!(!app.copy_pending(), "nothing copied under the menu");
}

#[test]
fn a_project_without_a_folder_has_no_copy_button() {
    use crate::app::{CopyKey, InfoSection};
    let mut app = super::channels::channel_info_app(None);
    render_buffer(&mut app, 140);
    let keys: Vec<CopyKey> = app.copy_spots().iter().map(|spot| spot.key).collect();
    assert_eq!(keys, [CopyKey::ChannelInfo(InfoSection::Channel)]);
}
