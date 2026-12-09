use super::*;
use crate::store::MemoryStore;
use aura_ui_wgpu::Fonts;
use zui::event::KeyCode;
use zui::{Edges, Size};

const PHONE: Size = Size { w: 393.0, h: 852.0 };

fn demo() -> App {
    let options = Options {
        api: String::new(),
        demo: true,
        native_fields: false,
    };
    App::new(&options, Box::new(MemoryStore::default()))
}

/// The texts of the app's next frame.
fn texts(app: &mut App, fonts: &Fonts) -> Vec<String> {
    let frame = app.render(PHONE, Edges::default(), fonts);
    frame.list.texts().into_iter().map(str::to_string).collect()
}

fn labels(app: &App) -> Vec<String> {
    app.controls().into_iter().map(|c| c.label).collect()
}

/// Tap the middle of the control labelled `label`.
fn tap(app: &mut App, label: &str) {
    let control = app
        .controls()
        .into_iter()
        .find(|c| c.label == label)
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels(app)));
    app.tap(control.rect.center());
}

#[test]
fn the_demo_opens_on_its_desktops_channels() {
    let fonts = Fonts::new();
    let mut app = demo();
    let shown = texts(&mut app, &fonts);
    assert!(shown.contains(&"AURA on studio".to_string()), "{shown:?}");
    assert_eq!(labels(&app), vec!["Back", "Engineering", "Design"]);
    assert!(shown.iter().any(|t| t == "1 waiting"), "{shown:?}");
}

#[test]
fn a_channel_shows_its_timeline_approvals_and_composer() {
    let fonts = Fonts::new();
    let mut app = demo();
    texts(&mut app, &fonts);
    tap(&mut app, "Engineering");
    let shown = texts(&mut app, &fonts);
    for expected in [
        "Engineering",
        "Coordinator",
        "RUS773",
        "ran run_command",
        "Writing…",
    ] {
        assert!(
            shown.iter().any(|t| t == expected),
            "{expected} in {shown:?}"
        );
    }
    assert_eq!(
        labels(&app),
        vec!["Back", "Stop", "Allow", "Deny", "Message", "Send"]
    );
}

#[test]
fn typing_and_enter_send_to_the_coordinator() {
    let fonts = Fonts::new();
    let mut app = demo();
    texts(&mut app, &fonts);
    tap(&mut app, "Engineering");
    texts(&mut app, &fonts);
    tap(&mut app, "Message");
    assert_eq!(app.focused(), Some(Field::Composer));
    app.type_text("Ship it");
    app.press(KeyCode::Enter);
    assert_eq!(app.field_text(Field::Composer), "");
    let shown = texts(&mut app, &fonts);
    assert!(shown.iter().any(|t| t == "Ship it"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "You"), "{shown:?}");
}

#[test]
fn allow_and_stop_act_on_the_channel() {
    let fonts = Fonts::new();
    let mut app = demo();
    texts(&mut app, &fonts);
    tap(&mut app, "Engineering");
    texts(&mut app, &fonts);
    tap(&mut app, "Allow");
    texts(&mut app, &fonts);
    assert!(!labels(&app).contains(&"Allow".to_string()));
    tap(&mut app, "Stop");
    texts(&mut app, &fonts);
    assert_eq!(labels(&app), vec!["Back", "Message", "Send"]);
}

#[test]
fn back_walks_up_to_the_desktops() {
    let fonts = Fonts::new();
    let mut app = demo();
    texts(&mut app, &fonts);
    tap(&mut app, "Design");
    texts(&mut app, &fonts);
    tap(&mut app, "Back");
    assert_eq!(app.screen(), &Screen::Channels(crate::demo::DESKTOP));
    texts(&mut app, &fonts);
    tap(&mut app, "Back");
    assert_eq!(app.screen(), &Screen::Desktops);
    texts(&mut app, &fonts);
    assert_eq!(labels(&app), vec!["Sign out", "AURA on studio"]);
}

#[test]
fn the_timeline_keeps_its_newest_entry_in_view_and_scrolls_within_it() {
    let fonts = Fonts::new();
    let mut app = demo();
    texts(&mut app, &fonts);
    tap(&mut app, "Engineering");
    for n in 0..30 {
        app.activate("field-composer");
        app.type_text(&format!("message {n}"));
        app.press(KeyCode::Enter);
    }
    let shown = texts(&mut app, &fonts);
    assert!(shown.iter().any(|t| t == "message 29"));
    assert!(
        labels(&app).contains(&"Allow".to_string()),
        "the newest is in view"
    );
    app.scroll(1.0e6);
    texts(&mut app, &fonts);
    let most = app.scroll;
    assert!(most > 0.0 && most < 1.0e6, "scrolled to the top, {most}");
    assert!(
        !labels(&app).contains(&"Allow".to_string()),
        "scrolled out of view"
    );
    app.scroll(-2.0e6);
    assert_eq!(app.scroll, 0.0);
}

fn signed_out() -> App {
    let options = Options {
        api: "http://127.0.0.1:9".to_string(),
        demo: false,
        native_fields: false,
    };
    App::new(&options, Box::new(MemoryStore::default()))
}

#[test]
fn signing_in_asks_for_both_fields_and_hides_the_password() {
    let fonts = Fonts::new();
    let mut app = signed_out();
    texts(&mut app, &fonts);
    assert_eq!(labels(&app), vec!["Email", "Password", "Sign in"]);
    tap(&mut app, "Sign in");
    let shown = texts(&mut app, &fonts);
    assert!(
        shown.iter().any(|t| t.starts_with("Enter your email")),
        "{shown:?}"
    );
    tap(&mut app, "Password");
    app.type_text("secret");
    let shown = texts(&mut app, &fonts);
    assert!(!shown.iter().any(|t| t.contains("secret")), "{shown:?}");
    assert!(shown.iter().any(|t| t.contains("••••••")), "{shown:?}");
    let secure = app.controls().into_iter().find(|c| c.label == "Password");
    assert!(matches!(
        secure.map(|c| c.kind),
        Some(ControlKind::Field { secure: true, .. })
    ));
}

#[test]
fn native_fields_draw_their_box_but_not_their_words() {
    let fonts = Fonts::new();
    let options = Options {
        api: String::new(),
        demo: true,
        native_fields: true,
    };
    let mut app = App::new(&options, Box::new(MemoryStore::default()));
    texts(&mut app, &fonts);
    tap(&mut app, "Design");
    app.set_field(Field::Composer, "typed on the iPhone");
    let shown = texts(&mut app, &fonts);
    assert!(!shown.iter().any(|t| t.contains("typed")), "{shown:?}");
    assert_eq!(app.field_text(Field::Composer), "typed on the iPhone");
    tap(&mut app, "Send");
    let shown = texts(&mut app, &fonts);
    assert!(
        shown.iter().any(|t| t == "typed on the iPhone"),
        "{shown:?}"
    );
}

#[test]
fn a_build_without_aura_api_says_it_cannot_sign_in() {
    let fonts = Fonts::new();
    let options = Options {
        api: "  ".to_string(),
        demo: false,
        native_fields: false,
    };
    let mut app = App::new(&options, Box::new(MemoryStore::default()));
    let shown = texts(&mut app, &fonts).join(" ");
    assert!(shown.contains("names no aura-api"), "{shown}");
    app.set_field(Field::Email, "ada@example.com");
    app.set_field(Field::Password, "secret");
    tap(&mut app, "Sign in");
    assert!(!app.signing_in);
    assert_eq!(app.notice.as_deref(), Some(NO_API));
}
