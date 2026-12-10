//! The app's views: one node tree per screen, from `zui::kit`'s
//! components and the app's classes (`style`). Views read the app and
//! return nodes; they change nothing.

mod channel;
mod lists;
mod style;
mod wrap;

pub use style::{theme, BACKGROUND};

use crate::app::{App, Screen};
use crate::keys::{self, Field};
use style::{FORM, HEADER, NOTICE, PRIMARY, SCREEN, SUBTITLE, TITLE};
use zui::component::{CrossAlign, Justify};
use zui::kit::{Button, ButtonProps, ButtonSize, TextInput, TextInputProps, TextInputState};
use zui::layout::TextMeasure;
use zui::style::TextStyle;
use zui::{Component, Node, ViewCx};

/// What a view needs to know about the room it has.
pub(crate) struct Room<'a> {
    /// The screen's width, in points
    pub(crate) width: f32,
    /// How far the timeline is moved up
    pub(crate) timeline_offset: f32,
    pub(crate) measure: &'a dyn TextMeasure,
}

/// The whole screen.
pub(crate) fn root(app: &App, cx: &ViewCx<'_>, room: &Room<'_>) -> Node {
    let body = match &app.screen {
        Screen::SignIn => sign_in(app, cx, room),
        Screen::Desktops => lists::desktops(app, cx, room),
        Screen::Channels(desktop) => lists::channels(app, *desktop, cx, room),
        Screen::Channel(desktop, id) => channel::channel(app, (*desktop, id), cx, room),
    };
    Node::column()
        .class(SCREEN)
        .fill_width()
        .fill_height()
        .children(body)
        .children(
            app.notice
                .as_ref()
                .map(|why| paragraph(why, NOTICE, &style::META, room)),
        )
}

/// `text` broken into lines of class `class`, set in `style`, that fit
/// the screen.
pub(crate) fn paragraph(
    text: &str,
    class: &'static str,
    style: &TextStyle,
    room: &Room<'_>,
) -> Node {
    let width = (room.width - 2.0 * style::PAD).max(1.0);
    let lines = wrap::wrap(text, width, style, room.measure);
    Node::column().children(lines.into_iter().map(|line| Node::text(line).class(class)))
}

/// A header: Back when there is somewhere to go back to, the title, and
/// `end` at the far side.
pub(crate) fn header(cx: &ViewCx<'_>, back: bool, title: &str, end: Option<Node>) -> Node {
    let back = back.then(|| button(cx, keys::BACK, "‹ Back", false));
    Node::row()
        .class(HEADER)
        .align(CrossAlign::Center)
        .children(back)
        .child(Node::text(title.to_string()).class(TITLE).fill_width())
        .children(end)
}

/// A kit button keyed `key`; `primary` fills it with the accent.
pub(crate) fn button(cx: &ViewCx<'_>, key: &str, label: &str, primary: bool) -> Node {
    let mut props = ButtonProps::label(key, label);
    props.size = ButtonSize::Large;
    if primary {
        props.variants.push(PRIMARY);
    }
    Button::view(&props, &zui::behavior::Interaction::default(), cx)
}

/// A kit text input for `field`; empty when the host draws its own over
/// it, dots for a password.
pub(crate) fn input(app: &App, cx: &ViewCx<'_>, field: Field, placeholder: &str) -> Node {
    let props = TextInputProps::new(
        field.key(),
        if app.native_fields { "" } else { placeholder },
    );
    let state = app.input(field);
    let shown = if app.native_fields {
        TextInputState::default()
    } else if field == Field::Password {
        masked(state)
    } else {
        state.clone()
    };
    TextInput::view(&props, &shown, cx)
}

/// `state` with each character a dot, the caret where it was.
fn masked(state: &TextInputState) -> TextInputState {
    let mut shown = state.clone();
    shown.text = "•".repeat(state.text.chars().count());
    shown.anchor = None;
    shown
}

fn sign_in(app: &App, cx: &ViewCx<'_>, room: &Room<'_>) -> Vec<Node> {
    let label = if app.signing_in {
        "Signing in…"
    } else {
        "Sign in"
    };
    let form = Node::column()
        .class(FORM)
        .justify(Justify::Center)
        .fill_height()
        .child(Node::text("AURA").class(TITLE))
        .child(paragraph(
            "Sign in with your zID account to reach your desktop's channels.",
            SUBTITLE,
            &style::META,
            room,
        ))
        .child(input(app, cx, Field::Email, "Email"))
        .child(input(app, cx, Field::Password, "Password"))
        .child(button(cx, keys::SIGN_IN, label, true));
    vec![form]
}
