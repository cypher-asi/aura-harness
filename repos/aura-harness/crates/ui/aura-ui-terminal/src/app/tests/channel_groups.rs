//! Channel groups in CHANNELS: the menus that add, rename and remove
//! them and move channels in and out, and naming a group in place.

use super::*;
use crate::app::context_menu::{MenuItem, MenuTarget, SubmenuEntry};

/// Right-click the empty part of CHANNELS, two rows under `#zode`.
fn right_click_on_empty_list(app: &mut App) {
    use crossterm::event::{MouseButton, MouseEventKind};
    let drawn = drawn_text(app);
    let rows: Vec<&str> = drawn.lines().collect();
    let row = rows
        .iter()
        .position(|row| row.contains("#  zode"))
        .unwrap_or_else(|| panic!("no #zode:\n{drawn}"));
    let column = rows[row]
        .find("#  zode")
        .map_or(0, |at| rows[row][..at].chars().count());
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Right),
        u16::try_from(column).unwrap(),
        u16::try_from(row + 2).unwrap(),
    ));
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// `#zode` open in CHANNELS with a group made from the list's menu,
/// named `name` in place.
fn app_with_group(name: &str) -> (App, String) {
    let (mut app, _rx) = app_with_channel();
    right_click_on_empty_list(&mut app);
    assert_eq!(menu_items(&app), [MenuItem::NewGroup]);
    app.handle_key(key(KeyCode::Enter));
    let id = app.group_rename().map(|r| r.id.clone()).expect("renaming");
    app.handle_key(ctrl('u'));
    type_keys(&mut app, name);
    app.handle_key(key(KeyCode::Enter));
    assert!(app.group_rename().is_none(), "Enter keeps the name");
    (app, id)
}

fn group_names(app: &App) -> Vec<&str> {
    app.channel_groups()
        .iter()
        .map(|g| g.name.as_str())
        .collect()
}

#[test]
fn test_new_group_from_the_list_menu_is_named_in_place() {
    let (mut app, _rx) = app_with_channel();
    right_click_on_empty_list(&mut app);
    app.handle_key(key(KeyCode::Enter));
    let rename = app.group_rename().expect("a new group opens in rename");
    assert_eq!(rename.edit.text, "New group");
    assert!(app.modal().is_none(), "no dialog");
    app.handle_key(ctrl('u'));
    type_keys(&mut app, "Companies");
    assert_eq!(app.input(), "", "the keys went to the heading");
    assert!(drawn_text(&mut app).contains("Companies"));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(group_names(&app), ["Companies"]);
    let text = drawn_text(&mut app);
    assert!(text.contains("COMPANIES"), "{text}");
}

#[test]
fn test_esc_and_an_empty_name_keep_the_old_name() {
    let (mut app, id) = app_with_group("work");
    app.start_group_rename(&id);
    type_keys(&mut app, "ing");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(group_names(&app), ["work"]);
    app.start_group_rename(&id);
    app.handle_key(ctrl('u'));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(group_names(&app), ["work"]);
    assert!(app.group_rename().is_none());
}

#[test]
fn test_a_taken_name_is_refused_and_editing_goes_on() {
    let (mut app, _) = app_with_group("work");
    right_click_on_where(&mut app, "WORK", |_| true);
    app.pick_menu_item(MenuItem::NewGroup);
    app.handle_key(ctrl('u'));
    type_keys(&mut app, "WORK");
    app.handle_key(key(KeyCode::Enter));
    assert!(app.group_rename().is_some(), "still editing");
    let notice = app.notification().map(|(text, _)| text.clone());
    assert!(notice.is_some_and(|text| text.contains("already")));
    app.handle_key(ctrl('u'));
    type_keys(&mut app, "home");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(group_names(&app), ["work", "home"]);
}

#[test]
fn test_a_press_elsewhere_keeps_the_typed_name() {
    let (mut app, id) = app_with_group("work");
    app.start_group_rename(&id);
    type_keys(&mut app, "s");
    click_at(&mut app, (60, 10));
    assert!(app.group_rename().is_none());
    assert_eq!(group_names(&app), ["works"]);
}

#[test]
fn test_a_channel_moves_into_and_out_of_a_group_through_its_menu() {
    let (mut app, id) = app_with_group("work");
    right_click_on_where(&mut app, "#  zode", |row| !row.contains("Zode release"));
    assert_eq!(
        menu_items(&app),
        [
            MenuItem::EditChannel,
            MenuItem::MoveToGroup,
            MenuItem::ArchiveChannel
        ]
    );
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Right));
    let entries = app
        .context_menu()
        .and_then(|menu| menu.submenu.as_ref())
        .map(|submenu| submenu.entries.clone());
    assert_eq!(
        entries,
        Some(vec![
            SubmenuEntry::Group(id.clone()),
            SubmenuEntry::NewGroup
        ])
    );
    let text = drawn_text(&mut app);
    assert!(
        text.contains("Move to group") && text.contains("work"),
        "{text}"
    );
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.channel_groups()[0].channels, ["c1"]);

    right_click_on_where(&mut app, "#  zode", |row| !row.contains("Zode release"));
    assert!(menu_items(&app).contains(&MenuItem::RemoveFromGroup));
    app.pick_menu_item(MenuItem::RemoveFromGroup);
    assert!(app.channel_groups()[0].channels.is_empty());
}

#[test]
fn test_move_to_a_new_group_makes_it_with_the_channel_and_names_it() {
    let (mut app, _rx) = app_with_channel();
    right_click_on_where(&mut app, "#  zode", |row| !row.contains("Zode release"));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Enter));
    assert!(app.group_rename().is_some(), "named in place");
    type_keys(&mut app, " 1");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(group_names(&app), ["New group 1"]);
    assert_eq!(app.channel_groups()[0].channels, ["c1"]);
}

#[test]
fn test_a_group_heading_menu_renames_adds_and_removes() {
    let (mut app, id) = app_with_group("work");
    assert!(app.move_channel_to_group("c1", Some(&id)));
    right_click_on_where(&mut app, "WORK", |_| true);
    assert_eq!(
        menu_items(&app),
        [MenuItem::Rename, MenuItem::NewGroup, MenuItem::RemoveGroup]
    );
    assert_eq!(
        app.context_menu().map(|menu| menu.target.clone()),
        Some(MenuTarget::ChannelGroup(id.clone()))
    );
    app.pick_menu_item(MenuItem::Rename);
    assert_eq!(app.group_rename().map(|r| r.id.as_str()), Some(id.as_str()));
    app.handle_key(key(KeyCode::Esc));

    right_click_on_where(&mut app, "WORK", |_| true);
    app.pick_menu_item(MenuItem::RemoveGroup);
    assert!(app.channel_groups().is_empty());
    assert_eq!(app.channels().len(), 1, "its channel stays");
    let text = drawn_text(&mut app);
    // The WORKFLOWS tab on the bar is not the group.
    let groups = text.replace("WORKFLOWS", "");
    assert!(
        text.contains("#  zode") && !groups.contains("WORK"),
        "{text}"
    );
}

#[test]
fn test_leaving_channels_keeps_the_typed_name() {
    let (mut app, id) = app_with_group("work");
    app.start_group_rename(&id);
    type_keys(&mut app, "!");
    app.show_agents_tab(AgentsTab::Projects);
    assert!(app.group_rename().is_none());
    assert_eq!(group_names(&app), ["work!"]);
}

#[test]
fn test_ctrl_a_selects_the_name_so_typing_replaces_it() {
    let (mut app, id) = app_with_group("work");
    app.start_group_rename(&id);
    app.handle_key(ctrl('a'));
    let edit = app.group_rename().map(|rename| rename.heading_edit());
    assert_eq!(edit.and_then(|edit| edit.selection), Some(0..4));
    type_keys(&mut app, "home");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(group_names(&app), ["home"]);
}
