use super::*;
use crate::chat::hits::{Spot, SpotKind};
use crate::chat::tests::{hosted, paint};
use crate::chat::ChatPainter;
use crate::grid::Metrics;
use crate::scene::Quad;
use aura_ui::events::{
    AgentSummary, ChannelCommand, ChannelPostAuthor, ChannelPostView, ChannelSummary, MessageData,
    MessageRole, UiCommand,
};
use aura_ui_terminal::App;
use chrono::TimeZone;

/// 14:05 on Dec 4 2026, an hour east of UTC.
fn now() -> DateTime<FixedOffset> {
    let zone = FixedOffset::east_opt(3600).unwrap();
    zone.with_ymd_and_hms(2026, 12, 4, 14, 5, 0).unwrap()
}

fn ms(at: DateTime<FixedOffset>) -> u64 {
    u64::try_from(at.timestamp_millis()).unwrap()
}

#[test]
fn a_time_reads_as_a_clock_today_and_with_its_date_before() {
    let zone = now().timezone();
    let cases = [
        (zone.with_ymd_and_hms(2026, 12, 4, 12, 58, 0), "12:58 PM"),
        (
            zone.with_ymd_and_hms(2026, 11, 26, 9, 30, 0),
            "Nov 26, 9:30 AM",
        ),
        (
            zone.with_ymd_and_hms(2023, 11, 26, 21, 15, 0),
            "Nov 26 2023, 9:15 PM",
        ),
    ];
    for (at, want) in cases {
        assert_eq!(time_label(ms(at.unwrap()), &now()).as_deref(), Some(want));
    }
}

/// Unix milliseconds `secs` seconds ago.
fn ago(secs: u64) -> u64 {
    u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap() - secs * 1000
}

/// `#zode` open on its coordinator `CO1`'s chat: the user's question,
/// the coordinator's answer, then a post of the member `WK1`.
fn channel_chat() -> App {
    let member = |id: &str, code: &str| AgentSummary {
        id: id.to_string(),
        name: code.to_string(),
        code: Some(code.to_string()),
        ..AgentSummary::default()
    };
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![member("co", "CO1"), member("wk", "WK1")],
        ..ChannelSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    let said = |role, text: &str, secs| MessageData {
        timestamp_ms: Some(ago(secs)),
        ..MessageData::new(role, text)
    };
    app.process_command(UiCommand::LoadConversation(vec![
        said(MessageRole::User, "where are we?", 240),
        said(MessageRole::Assistant, "halfway through the release", 210),
    ]));
    let post = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::Agent {
            id: "wk".to_string(),
            code: Some("WK1".to_string()),
            name: "Worker".to_string(),
        },
        text: "the parser is fixed".to_string(),
        at_ms: ago(120),
        ..ChannelPostView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![post],
    }));
    app
}

/// The spot of text `part` of element `element`.
fn text_spot(spots: &[Spot], element: usize, part: usize) -> &Spot {
    spots
        .iter()
        .find(|spot| {
            matches!(spot.kind, SpotKind::Text { element: e, part: p, .. } if e == element && p == part)
        })
        .unwrap_or_else(|| panic!("no text {element}.{part}"))
}

/// Where the first line of the text of `spot` sits on its baseline.
fn baseline_of(spot: &Spot) -> f32 {
    match &spot.kind {
        SpotKind::Text { layout, .. } => spot.rect[1] + baseline(layout),
        _ => panic!("not text"),
    }
}

#[test]
fn every_author_gets_an_avatar_a_name_and_time_and_the_text_under_the_name() {
    let mut app = channel_chat();
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    let (out, _) = paint(&app, &mut painter);
    let view = app.chat_view().unwrap();
    let cell = Metrics::new(14.0).cell.width;
    let column = f32::from(view.text.x) * cell;
    let gutter = f32::from(view.gutter) * cell;
    assert_eq!(view.gutter, aura_ui_terminal::view::chat::AVATAR_GUTTER);
    // Each block's top, as painted, from the frame's placed blocks.
    let spots = painter.painted_spots();
    let senders: Vec<&str> = (view.doc.blocks.iter())
        .filter_map(|block| match block.elements.first() {
            Some(aura_ui_terminal::view::chat::Element::Header { sender, .. }) => {
                Some(sender.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(senders, ["You", "CO1", "WK1"]);
    let avatars: Vec<&Quad> = (out.under.iter())
        .filter(|quad| quad.radius > 0 && quad.w == 36)
        .collect();
    assert_eq!(avatars.len(), 3, "one avatar an author: {avatars:?}");
    for ((_, spots), avatar) in spots.iter().zip(&avatars) {
        let name = text_spot(spots, 0, 0);
        let time = text_spot(spots, 0, 1);
        let body = text_spot(spots, 1, 0);
        // The avatar: a 36 px square at the gutter's left.
        let left = f32::from(i16::try_from(avatar.x).unwrap());
        assert!((left - (column - gutter)).abs() < 1.0, "{left}");
        assert_eq!(avatar.h, 36);
        // The name on the column, the time right of it on its line, the
        // text under the name at the same left edge.
        assert!((name.rect[0] - column).abs() < 1.0);
        assert!(time.rect[0] > name.rect[2], "the time after the name");
        assert!(
            (baseline_of(time) - baseline_of(name)).abs() < 1.0,
            "the time on the name's baseline"
        );
        assert!(
            (body.rect[0] - name.rect[0]).abs() < 1.0,
            "text under the name"
        );
        assert!(body.rect[1] >= name.rect[3] - 0.5, "text below the name");
    }
}

#[test]
fn each_avatar_is_its_authors_rule_trace_as_the_docs_vectors_draw_it() {
    use super::avatar::tests::{colors_of, drawn_grid};
    use aura_ui::avatar::{vectors::Vector, Avatar};
    let mut app = channel_chat();
    hosted(&mut app);
    let (out, _) = paint(&app, &mut ChatPainter::default());
    let colors = colors_of("cyber");
    let borders: Vec<usize> = (out.under.iter().enumerate())
        .filter(|(_, quad)| quad.radius > 0 && quad.w == 36)
        .map(|(at, _)| at)
        .collect();
    let authors = [("You", true), ("CO1", false), ("WK1", false)];
    assert_eq!(borders.len(), authors.len(), "one avatar an author");
    for (&at, (sender, user)) in borders.iter().zip(authors) {
        let border = &out.under[at];
        let avatar = Avatar::of(sender, user);
        #[allow(clippy::cast_precision_loss)]
        let origin = (border.x as f32, border.y as f32);
        let want = avatar::quads(&avatar, origin, 36, &colors);
        let drawn = &out.under[at..at + want.len()];
        assert_eq!(drawn, want.as_slice(), "{sender}'s trace");
        assert_eq!(border.color, colors.faint, "{sender}: a faint border");
        let ground = if user { colors.text } else { colors.surface };
        assert_eq!(drawn[1].color, ground, "{sender}: the ground");
    }
    // The user's tile, read back from the quads, is the doc's vector.
    let you = Vector::of("You").unwrap();
    let border = &out.under[borders[0]];
    let drawn = &out.under[borders[0]..];
    let grid = drawn_grid(
        &drawn[..avatar::quads(&you.avatar(), (0.0, 0.0), 36, &colors).len()],
        (&you.avatar(), 36),
        (border.x, border.y),
        &colors,
    );
    assert_eq!(grid, you.grid.map(String::from).to_vec());
}

/// The middle of `spot`, from its block's top.
fn middle(spot: &Spot) -> crate::geom::Point {
    let [x0, y0, x1, y1] = spot.rect;
    crate::geom::Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0)
}

#[test]
fn an_agents_name_and_avatar_link_to_its_chat_and_the_users_do_not() {
    use crate::chat::hits::{hit_in, ChatHit};
    use aura_ui_terminal::view::chat::Element;
    let mut app = channel_chat();
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let view = app.chat_view().unwrap();
    let mut headers = Vec::new();
    for (id, spots) in painter.painted_spots() {
        let block = view.doc.blocks.iter().find(|b| b.id == id).unwrap();
        let Some(Element::Header { sender, link, .. }) = block.elements.first() else {
            continue;
        };
        let url = link
            .and_then(|link| block.links.get(link))
            .map(ToString::to_string);
        let name = hit_in(id, spots, 0.0, middle(text_spot(spots, 0, 0)));
        let avatar = (spots.iter())
            .find(|spot| matches!(spot.kind, SpotKind::Avatar { .. }))
            .and_then(|spot| hit_in(id, spots, 0.0, middle(spot)));
        let to = link.map(|link| ChatHit::Link { block: id, link });
        match to {
            Some(to) => {
                assert_eq!(name, Some(to), "{sender}'s name");
                assert_eq!(avatar, Some(to), "{sender}'s avatar");
            }
            None => {
                assert!(matches!(name, Some(ChatHit::Text { .. })), "{sender}");
                assert_eq!(avatar, None, "{sender}'s avatar is no link");
            }
        }
        headers.push((sender.clone(), url));
    }
    let url = |id: &str| Some(format!("aura-agent:{id}"));
    assert_eq!(
        headers,
        [
            ("You".to_string(), None),
            ("CO1".to_string(), url("co")),
            ("WK1".to_string(), url("wk")),
        ]
    );
}

/// The first spot in `spots` that opens or closes a block's steps.
fn first_toggle(spots: &[Spot]) -> Option<&Spot> {
    spots
        .iter()
        .find(|spot| matches!(spot.kind, SpotKind::RowToggle { .. }))
}

#[test]
fn tool_rows_under_a_name_sit_a_message_gap_lower_than_text_at_its_left_edge() {
    use aura_ui_terminal::{Activity, Message};
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "what is in a.rs?"));
    let call = Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}");
    let mut step = Message::activity(call, false);
    step.update_activity(|activity| activity.finish("read"));
    app.add_message(step);
    app.add_message(Message::new(MessageRole::Assistant, "It holds main."));
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let line = Metrics::new(14.0).cell.height;
    let spots = painter.painted_spots();
    // The user's block: text right under the name.
    let (_, user) = spots.first().expect("the user's block");
    let name = text_spot(user, 0, 0);
    let text = text_spot(user, 1, 0);
    assert!(
        (text.rect[1] - name.rect[1] - line).abs() < 0.5,
        "text a line under"
    );
    // The agent's block opens on its step: one more line down, the gap
    // between two blocks, at the name's left edge.
    let (_, agent) = spots.get(1).expect("the agent's block");
    let name = text_spot(agent, 0, 0);
    let rows = first_toggle(agent).expect("the step's row");
    let gap = rows.rect[1] - (name.rect[1] + line);
    let space = super::super::look::Spacing::of(&Metrics::new(14.0));
    assert!(
        (gap - space.gap).abs() < 0.5,
        "a gap of {gap} px, not {}",
        space.gap
    );
    assert!(
        (rows.rect[0] - name.rect[0]).abs() < 1.0,
        "at the name's edge"
    );
    let first = agent.iter().find_map(|spot| match &spot.kind {
        SpotKind::Cells { part: 0, text, .. } => Some(text.clone()),
        _ => None,
    });
    let first = first.expect("the step's cells");
    assert!(!first.starts_with(' '), "the chevron first: {first:?}");
}
