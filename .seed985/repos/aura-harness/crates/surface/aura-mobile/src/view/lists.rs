//! The lists: the desktops sharing with this account, and one desktop's
//! channels.

use super::style::{BODY, EMPTY, LIST, PAD, SUBTITLE};
use super::{button, header, paragraph, wrap, Room};
use crate::app::App;
use crate::keys;
use aura_ui_relay::{Author, Channel, Device};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;
use zui::kit::{ListRow, ListRowProps};
use zui::style::{Family, TextStyle, Weight};
use zui::{Component, Node, ViewCx};

/// A desktop that published nothing for this long is shown as away: it
/// publishes at least every minute while it runs.
const AWAY_AFTER_MS: u64 = 3 * 60 * 1000;

/// Room around a row's words: the screen's sides, the row's sides and
/// the gaps between name, detail and meta.
const ROW_CHROME: f32 = 4.0 * PAD + 2.0 * 8.0;

/// A row's meta, as the kit's `type.label` sets it here.
const LABEL: TextStyle = TextStyle {
    size: 15.0,
    line: 1.25,
    family: Family::Sans,
    weight: Weight::Medium,
    caps: false,
};

pub(super) fn desktops(app: &App, cx: &ViewCx<'_>, room: &Room<'_>) -> Vec<Node> {
    let sign_out = button(cx, keys::SIGN_OUT, "Sign out", false);
    let mut nodes = vec![header(cx, false, "Desktops", Some(sign_out))];
    if let Some(user) = &app.user {
        nodes.push(Node::text(format!("Signed in as {user}")).class(SUBTITLE));
    }
    if app.desktops.is_empty() {
        let words = if app.loaded {
            "No desktop is sharing yet. In AURA on your computer, signed in to this account, open Settings › Account and turn on Share with my phone."
        } else {
            "Looking for your desktops…"
        };
        nodes.push(paragraph(words, EMPTY, &BODY, room));
        return nodes;
    }
    let now = now_ms();
    let rows = app
        .desktops
        .iter()
        .map(|device| desktop_row(device, now, cx));
    nodes.push(Node::column().class(LIST).children(rows));
    nodes
}

fn desktop_row(device: &Device, now: u64, cx: &ViewCx<'_>) -> Node {
    let state = &device.state;
    let mut props = ListRowProps::new(keys::desktop(device.device_id), state.name.clone());
    let count = state.channels.len();
    props.detail = Some(if count == 1 {
        "1 channel".to_string()
    } else {
        format!("{count} channels")
    });
    let away = now.saturating_sub(state.published_ms) > AWAY_AFTER_MS;
    props.meta = Some(if away { "away" } else { "on" }.to_string());
    ListRow::view(&props, &zui::behavior::Interaction::default(), cx)
}

pub(super) fn channels(app: &App, desktop: Uuid, cx: &ViewCx<'_>, room: &Room<'_>) -> Vec<Node> {
    let Some(device) = app.desktop(desktop) else {
        return vec![
            header(cx, true, "Desktop", None),
            paragraph("This desktop stopped sharing.", EMPTY, &BODY, room),
        ];
    };
    let mut nodes = vec![header(cx, !app.is_local(), &device.state.name, None)];
    if device.state.channels.is_empty() {
        nodes.push(paragraph(
            "This desktop has no channels.",
            EMPTY,
            &BODY,
            room,
        ));
        return nodes;
    }
    let rows = device
        .state
        .channels
        .iter()
        .map(|channel| channel_row(channel, cx, room));
    nodes.push(Node::column().class(LIST).children(rows));
    nodes
}

fn channel_row(channel: &Channel, cx: &ViewCx<'_>, room: &Room<'_>) -> Node {
    let mut props = ListRowProps::new(keys::channel(&channel.id), channel.title.clone());
    props.meta = match (channel.approvals.len(), channel.busy) {
        (0, true) => Some("working".to_string()),
        (0, false) => None,
        (waiting, _) => Some(format!("{waiting} waiting")),
    };
    let taken = room.measure.text(&channel.title, &BODY).w
        + props
            .meta
            .as_ref()
            .map_or(0.0, |meta| room.measure.text(meta, &LABEL).w);
    let width = room.width - ROW_CHROME - taken;
    let last = channel.messages.last().map(|m| match &m.author {
        Author::Tool { name } => format!("ran {name}"),
        _ => m.text.clone(),
    });
    props.detail = last
        .filter(|_| width > 40.0)
        .map(|text| wrap::clip(&text, width, &BODY, room.measure));
    ListRow::view(&props, &zui::behavior::Interaction::default(), cx)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
