//! QUEUE's external links go by recorded GitHub object, resolved when
//! clicked: the arrow asks the session for the object's page now, and only
//! the answer to the newest such click opens the browser, and only when it
//! is a github.com page. A missing object says the link is unavailable.

use super::channel_queue::{queue_app_with_events, send_queue, sent, zode_queue, TALL};
use super::*;
use crate::events::{ChannelCommand, UiCommand, UiEvent};
use crossterm::event::{MouseButton, MouseEventKind};

/// The external-link arrow as a terminal draws it.
const ARROW: &str = crate::Icon::Launch.fallback();

/// `#zode`'s queue with `docs/readme` (q1) landed through a PR whose
/// identity was recorded before its repo was renamed.
fn app() -> (crate::App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    let mut queue = zode_queue();
    queue.web = Some("https://github.com/o/renamed".to_string());
    queue.entries[2].pr = Some("https://github.com/o/old/pull/12".to_string());
    queue.entries[2].pr_node = Some("PR_kwq12".to_string());
    send_queue(&mut app, queue);
    (app, rx)
}

/// Click the arrow on the row of `branch`.
fn click_arrow(app: &mut crate::App, branch: &str) {
    let rows = render_rows_sized(app, 140, TALL);
    let row = line_with(&rows, branch);
    let at = (
        u16::try_from(char_column(&rows[row], ARROW)).unwrap(),
        u16::try_from(row).unwrap(),
    );
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

fn answer(app: &mut crate::App, request: &str, url: Option<&str>) {
    app.process_command(UiCommand::Channel(ChannelCommand::QueuePage {
        request: request.to_string(),
        url: url.map(str::to_string),
    }));
}

#[test]
fn test_the_arrow_resolves_the_recorded_pr_and_opens_its_page_now() {
    let (mut app, mut rx) = app();
    click_arrow(&mut app, "docs/readme");
    let asked: Vec<_> = sent(&mut rx)
        .into_iter()
        .filter_map(|event| match event {
            UiEvent::ResolveQueuePage(request) => Some(request),
            _ => None,
        })
        .collect();
    assert_eq!(asked, ["aura-github:pr:PR_kwq12"], "never the old address");
    answer(
        &mut app,
        "aura-github:pr:PR_kwq12",
        Some("https://github.com/o/renamed/pull/12"),
    );
    assert_eq!(
        app.opened_links().last().map(String::as_str),
        Some("https://github.com/o/renamed/pull/12"),
        "the same PR, under the repo's name now"
    );
}

#[test]
fn test_an_answer_nobody_asked_for_opens_nothing() {
    let (mut app, _rx) = app();
    answer(
        &mut app,
        "aura-github:pr:PR_kwq12",
        Some("https://github.com/o/renamed/pull/12"),
    );
    assert!(app.opened_links().is_empty());
    click_arrow(&mut app, "docs/readme");
    answer(
        &mut app,
        "aura-github:pr:PR_other",
        Some("https://github.com/x/y/pull/1"),
    );
    assert_eq!(app.opened_links(), ["aura-github:pr:PR_kwq12"], "stale");
}

#[test]
fn test_a_missing_or_foreign_destination_says_unavailable() {
    for url in [None, Some("https://evil.example/o/r/pull/12")] {
        let (mut app, _rx) = app();
        click_arrow(&mut app, "docs/readme");
        answer(&mut app, "aura-github:pr:PR_kwq12", url);
        assert_eq!(app.opened_links(), ["aura-github:pr:PR_kwq12"], "{url:?}");
        let notice = app.notification().map(|(text, _)| text.as_str());
        assert!(
            notice.is_some_and(|text| text.starts_with("Queue link unavailable")),
            "{url:?}: {notice:?}"
        );
    }
}
