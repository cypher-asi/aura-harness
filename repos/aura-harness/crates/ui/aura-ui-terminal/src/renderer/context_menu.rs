//! The app's right-click menu on screen, through the standard menu
//! component (`components::menu`), which places, draws and hit-tests
//! every menu alike. Here the open menu's items and its submenu's entries
//! become the component's rows: an item's label, the submenu mark
//! (`Icon::Submenu`, `›` in a terminal) on an item with a submenu, what
//! an item says beside its label (the placement menu's `current`), a
//! dropdown's choices (`components::Dropdown`, the current one marked), and a
//! submenu entry's label with what it says beside it (a
//! workspace's title, a setting's value).
//!
//! Every right-click menu goes through this component; a new menu adds
//! its items to the app's `ContextMenu` rather than drawing a box of its
//! own.

use super::hud::truncate;
use crate::app::{ContextMenu, MenuTarget, SubmenuEntry, WorkspaceTarget};
use crate::components::menu::{
    place_hosted_menu, place_menu, place_submenu, render_menu, row_y, MenuHosting,
};
use crate::components::MenuRow;
use crate::{App, Theme};
use ratatui::{layout::Rect, Frame};

/// Widest a workspace's title or a setting's value gets in the submenu,
/// in cells.
const MAX_TITLE: usize = 28;

/// Render the context menu, if one is open, and record where it went.
/// Returns where it and its submenu were drawn.
pub(super) fn render_context_menu(frame: &mut Frame, app: &mut App, theme: &Theme) -> Vec<Rect> {
    if !app.context_menu_allowed() {
        return Vec::new();
    }
    let Some(menu) = app.context_menu() else {
        return Vec::new();
    };
    let rows = menu_rows(app, menu);
    let (anchor, selected) = (menu.anchor, menu.selected);
    // A submenu is only open beside the highlighted item.
    let parent = menu.submenu.is_some().then_some(menu.selected);
    let hosting = menu_hosting(app);
    // A card painted by the pixel is taller than its cells.
    let area = if hosting.frame {
        place_hosted_menu(anchor, frame.area(), &rows)
    } else {
        place_menu(anchor, frame.area(), &rows)
    };
    render_menu(frame, area, &rows, (selected, hosting), theme);
    app.set_context_menu_area(area);
    let submenu =
        parent.and_then(|parent| render_submenu(frame, app, theme, area, row_y(area, parent)));
    std::iter::once(area).chain(submenu).collect()
}

/// The rows of `menu`: a dropdown's choices, the current one marked, or
/// each item's label, its submenu mark or what it says beside it.
fn menu_rows(app: &App, menu: &ContextMenu) -> Vec<MenuRow> {
    if let Some(dropdown) = &menu.dropdown {
        return dropdown.rows();
    }
    menu.items
        .iter()
        .map(|&item| {
            let label = app.menu_label(menu, item);
            let row = if item.has_submenu() && !menu.is_disabled(item) {
                MenuRow::submenu(label)
            } else {
                MenuRow::with_detail(label, app.menu_detail(menu, item))
            };
            row.disabled(menu.is_disabled(item))
        })
        .collect()
}

/// Draw the open submenu beside `menu`, its first entry on `row`, and
/// record where it went. Returns where that is.
fn render_submenu(
    frame: &mut Frame,
    app: &mut App,
    theme: &Theme,
    menu: Rect,
    row: u16,
) -> Option<Rect> {
    let (target, submenu) = app
        .context_menu()
        .and_then(|menu| Some((&menu.target, menu.submenu.as_ref()?)))?;
    let entries: Vec<MenuRow> = submenu
        .entries
        .iter()
        .map(|entry| {
            let (label, value) = entry_label(app, target, entry);
            MenuRow::with_detail(label, value)
        })
        .collect();
    let selected = submenu.selected;
    let area = place_submenu(menu, row, frame.area(), &entries);
    render_menu(frame, area, &entries, (selected, menu_hosting(app)), theme);
    app.set_context_submenu_area(area);
    Some(area)
}

/// What a submenu entry of the menu opened on `target` reads: its label,
/// and what it says beside it after a gap, or nothing.
fn entry_label(app: &App, target: &MenuTarget, entry: &SubmenuEntry) -> (String, String) {
    match entry {
        SubmenuEntry::Workspace(to) => workspace_label(app.workspace_labels(), *to),
        SubmenuEntry::Setting(key) => setting_label(app, target, key),
        SubmenuEntry::Group(id) => (
            app.channel_group(id)
                .map_or_else(String::new, |group| truncate(&group.name, MAX_TITLE)),
            String::new(),
        ),
        SubmenuEntry::NewGroup => ("New group".to_string(), String::new()),
        SubmenuEntry::Vault(pick) => app.vault_pick_label(pick, target),
        SubmenuEntry::Definition(name) => (truncate(name, MAX_TITLE), String::new()),
        SubmenuEntry::Channel(id) => (channel_label(app, id), String::new()),
    }
}

/// `Workspace 2` and its title, `  NOTES / CC`, or `New workspace`.
/// Workspaces are numbered from 1, as the tab bar shows them.
fn workspace_label(titles: &[String], target: WorkspaceTarget) -> (String, String) {
    match target {
        WorkspaceTarget::New => ("New workspace".to_string(), String::new()),
        WorkspaceTarget::Existing(index) => {
            let title = titles
                .get(index)
                .map(|title| title.trim())
                .filter(|title| !title.is_empty())
                .map(|title| format!("  {}", truncate(title, MAX_TITLE)));
            (
                format!("Workspace {}", index + 1),
                title.unwrap_or_default(),
            )
        }
    }
}

/// What setting `key` of the integration the menu is on reads: its
/// label, then its value when it has one (`Console URL`,
/// `  https://app.boxd.sh`).
fn setting_label(app: &App, target: &MenuTarget, key: &str) -> (String, String) {
    let MenuTarget::Integration(id) = target else {
        return (key.to_string(), String::new());
    };
    let Some(field) = app.integration_settings(id).iter().find(|f| f.key == key) else {
        return (key.to_string(), String::new());
    };
    let value = field
        .value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|value| format!("  {}", truncate(value, MAX_TITLE)));
    (field.label.clone(), value.unwrap_or_default())
}

/// What of a menu the front end draws: the submenu mark wherever icons
/// are the front end's or the font's, the frame only where the front end
/// paints shapes itself.
pub(super) const fn menu_hosting(app: &App) -> MenuHosting {
    MenuHosting {
        icons: app.host_icons(),
        frame: app.front_end_draws_icons(),
    }
}

/// `#release`: what a channel "Send to channel" offers reads.
fn channel_label(app: &App, id: &str) -> String {
    let slug = (app.channels().iter())
        .find(|channel| channel.id == id)
        .map_or(id, |channel| channel.slug.as_str());
    truncate(&format!("#{slug}"), MAX_TITLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_entry_reads_its_number_then_its_title() {
        let titles = ["notes / cc".to_string(), "  ".to_string()];
        assert_eq!(
            workspace_label(&titles, WorkspaceTarget::Existing(0)),
            ("Workspace 1".to_string(), "  notes / cc".to_string())
        );
        assert_eq!(
            workspace_label(&titles, WorkspaceTarget::Existing(1)),
            ("Workspace 2".to_string(), String::new())
        );
        assert_eq!(
            workspace_label(&titles, WorkspaceTarget::New),
            ("New workspace".to_string(), String::new())
        );
    }
}
