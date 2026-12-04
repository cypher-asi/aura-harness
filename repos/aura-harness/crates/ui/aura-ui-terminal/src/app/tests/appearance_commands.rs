use super::*;
use aura_ui::{Appearance, PanelBorders, ThemeMode};

// ========================================================================
// /theme and /borders
// ========================================================================

fn notice(app: &App) -> (String, NotificationType) {
    app.notification().cloned().expect("a notice")
}

#[test]
fn a_bare_theme_switches_between_day_and_night() {
    let mut app = App::new();
    submit(&mut app, "/theme");
    assert_eq!(app.appearance().mode, ThemeMode::Day);
    assert_eq!(notice(&app).0, "Theme: day");
    assert_eq!(
        app.take_appearance_change().map(|a| a.mode),
        Some(ThemeMode::Day)
    );

    submit(&mut app, "/theme");
    assert_eq!(app.appearance().mode, ThemeMode::Night);
    assert!(app.take_appearance_change().is_some());
}

#[test]
fn theme_sets_a_named_mode() {
    for (typed, mode) in [
        ("/theme day", ThemeMode::Day),
        ("/theme NIGHT", ThemeMode::Night),
        ("/theme light", ThemeMode::Day),
        ("/theme dark", ThemeMode::Night),
    ] {
        let mut app = App::new();
        app.restore_appearance(Appearance {
            mode: mode.toggled(),
            ..Appearance::default()
        });
        submit(&mut app, typed);
        assert_eq!(app.appearance().mode, mode, "{typed}");
    }
}

#[test]
fn borders_toggle_or_set_and_keep_the_mode() {
    let mut app = App::new();
    app.restore_appearance(Appearance {
        mode: ThemeMode::Day,
        borders: PanelBorders::all(true),
        tab_style: aura_ui::TabStyle::Full,
        icon_font: false,
    });
    submit(&mut app, "/borders");
    assert_eq!(app.appearance().borders, PanelBorders::all(false));
    assert_eq!(app.appearance().mode, ThemeMode::Day);
    assert_eq!(notice(&app).0, "Panel borders: off");

    submit(&mut app, "/borders on");
    assert!(app.appearance().borders.all_on());
    submit(&mut app, "/borders off");
    assert_eq!(app.appearance().borders, PanelBorders::all(false));
    assert_eq!(
        app.take_appearance_change(),
        Some(Appearance {
            mode: ThemeMode::Day,
            borders: PanelBorders::all(false),
            tab_style: aura_ui::TabStyle::Full,
            icon_font: false,
        })
    );
}

#[test]
fn a_bare_borders_turns_every_panel_on_when_some_are_off() {
    let mut app = App::new();
    app.set_panel_border(aura_ui::BorderPanel::Side, false);
    submit(&mut app, "/borders");
    assert!(app.appearance().borders.all_on());
}

#[test]
fn a_bad_argument_warns_and_changes_nothing() {
    for typed in ["/theme sepia", "/borders maybe"] {
        let mut app = App::new();
        submit(&mut app, typed);
        assert_eq!(app.appearance(), Appearance::default(), "{typed}");
        assert_eq!(app.take_appearance_change(), None, "{typed}");
        assert_eq!(notice(&app).1, NotificationType::Warning, "{typed}");
    }
}

#[test]
fn the_menu_offers_both_commands() {
    let names: Vec<&str> = crate::app::slash_menu::SLASH_COMMANDS
        .iter()
        .map(|c| c.name)
        .collect();
    assert!(names.contains(&"theme"));
    assert!(names.contains(&"borders"));
}
