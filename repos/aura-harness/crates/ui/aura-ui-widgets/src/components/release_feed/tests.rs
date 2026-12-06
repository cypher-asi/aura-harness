//! The release feed's tree and layout, with no renderer: the tags, their
//! width, the bodies and the picking.

use super::*;
use crate::themes::Theme;
use std::time::Instant;
use zui::layout::MonoMeasure;
use zui::style::Tokens;
use zui::{Point, Rect};

const WIDTH: usize = 60;

fn look() -> zui::Theme {
    crate::zui_look::theme(&Theme::default()).extend("feed", &Tokens::new(), &rules())
}

fn entry(label: &'static str, tone: TagTone, title: &str) -> FeedEntry {
    FeedEntry {
        tag: Tag { label, tone },
        title: title.to_string(),
        summary: "The chat no longer jumps to the bottom while you read older messages."
            .to_string(),
        date: "Jun 15, 2025".to_string(),
        meta: "PR #312 · a1b2c3d · chat".to_string(),
    }
}

fn mixed() -> Vec<FeedEntry> {
    vec![
        entry("feature", TagTone::Accent, "Dev app"),
        entry("bug fix", TagTone::Error, "Scroll keeps its place"),
        entry("refactor", TagTone::Muted, "Shell areas"),
        entry("perf", TagTone::Warning, "Faster lists"),
    ]
}

fn props(body: FeedBody) -> ReleaseFeedProps {
    ReleaseFeedProps { body, width: WIDTH }
}

fn listed(entries: Vec<FeedEntry>) -> ReleaseFeedProps {
    props(FeedBody::Entries(FeedList {
        entries,
        ..FeedList::default()
    }))
}

fn tree(props: &ReleaseFeedProps) -> Node {
    let look = look();
    ReleaseFeed::view(props, &(), &ViewCx::new(Instant::now(), &look))
}

fn laid(props: &ReleaseFeedProps) -> zui::Frame {
    let look = look();
    let width = f32::from(u16::try_from(props.width).unwrap_or(u16::MAX));
    zui::render(
        &tree(props),
        &look,
        Rect::new(0.0, 0.0, width, 200.0),
        &MonoMeasure::CELLS,
    )
}

fn texts(node: &Node) -> Vec<String> {
    node.walk()
        .filter_map(|n| match &n.content {
            zui::component::Content::Text(text) => Some(text.clone()),
            zui::component::Content::Rich(runs) => {
                Some(runs.iter().map(|run| run.text.as_str()).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn each_tone_gives_its_tags_variant() {
    for (tone, variant) in [
        (TagTone::Accent, "accent"),
        (TagTone::Error, "error"),
        (TagTone::Warning, "warning"),
        (TagTone::Muted, "muted"),
    ] {
        assert_eq!(tone.variant(), variant);
        let node = tree(&listed(vec![entry("x", tone, "t")]));
        let tag = node.find(&entry_key(0).child("tag")).expect("the tag");
        assert!(tag.has_class("release-tag"));
        assert_eq!(tag.variants, vec![variant], "{tone:?}");
    }
}

#[test]
fn every_tag_is_as_wide_and_every_title_starts_in_one_column() {
    let props = listed(mixed());
    let frame = laid(&props);
    let tags: Vec<Rect> = (0..4)
        .map(|i| frame.bounds(&entry_key(i).child("tag")))
        .collect();
    let titles: Vec<f32> = (0..4)
        .map(|i| frame.bounds(&entry_key(i).child("title")).x)
        .collect();
    for tag in &tags {
        assert_eq!(tag.w, tags[0].w, "{tags:?}");
        assert!((tag.w - 9.0).abs() < f32::EPSILON, "{tag:?}");
    }
    assert!(titles.iter().all(|x| (x - titles[0]).abs() < f32::EPSILON));
    // The entry's inset, the tag and the gap after it.
    assert!((titles[0] - 11.0).abs() < f32::EPSILON, "{titles:?}");
}

#[test]
fn entries_run_down_newest_first_a_blank_row_apart() {
    let frame = laid(&listed(mixed()));
    let tops: Vec<f32> = (0..4).map(|i| frame.bounds(&entry_key(i)).y).collect();
    for pair in tops.windows(2) {
        assert!(pair[0] < pair[1], "{tops:?}");
    }
    // A head, two summary lines and the meta line, then a blank row.
    let first = frame.bounds(&entry_key(0));
    assert!((first.h - 4.0).abs() < f32::EPSILON, "{first:?}");
    assert!((tops[1] - 5.0).abs() < f32::EPSILON, "{tops:?}");
    // The feed is as tall as its entries, whatever room it is given.
    let feed = frame.bounds(&feed_key());
    let last = frame.bounds(&entry_key(3));
    assert!(
        (feed.bottom() - last.bottom()).abs() < f32::EPSILON,
        "{feed:?}"
    );
}

#[test]
fn the_title_is_cut_to_leave_the_date_room_and_the_summary_wraps() {
    let long = "A title far too long to sit beside the date on one line of the page";
    let node = tree(&listed(vec![entry("feature", TagTone::Accent, long)]));
    let shown = texts(&node);
    let title = shown
        .iter()
        .find(|t| t.starts_with("A title"))
        .expect("title");
    assert!(title.ends_with('…'), "{title}");
    assert!(title.chars().count() < text_columns(WIDTH) - "Jun 15, 2025".len());
    let summary = summary_lines(&mixed()[0].summary, WIDTH);
    assert!(summary.len() > 1, "{summary:?}");
    for line in &summary {
        assert!(line.chars().count() <= text_columns(WIDTH), "{line}");
        assert!(shown.contains(line), "{line} missing from {shown:?}");
    }
    assert!(shown.contains(&"PR #312 · a1b2c3d · chat".to_string()));
    assert!(shown.contains(&"Jun 15, 2025".to_string()));
}

#[test]
fn the_loading_empty_and_failed_bodies_say_so() {
    for (body, said, error) in [
        (FeedBody::Loading, LOADING, false),
        (FeedBody::Empty, EMPTY, false),
        (
            FeedBody::Failed("Could not read it".into()),
            "Could not read it",
            true,
        ),
    ] {
        let node = tree(&props(body));
        assert_eq!(texts(&node), vec![said.to_string()]);
        let line = node
            .walk()
            .find(|n| n.has_class("release-note"))
            .expect("note");
        assert_eq!(line.variants.contains(&"error"), error, "{said}");
    }
}

#[test]
fn the_line_under_the_entries_says_an_older_page_is_loading_or_failed() {
    for (more, said) in [
        (FeedMore::Loading, Some(LOADING_MORE)),
        (
            FeedMore::Failed("store closed".into()),
            Some("store closed"),
        ),
        (FeedMore::Nothing, None),
    ] {
        let node = tree(&props(FeedBody::Entries(FeedList {
            entries: mixed(),
            more,
            ..FeedList::default()
        })));
        let notes: Vec<&Node> = node
            .walk()
            .filter(|n| n.has_class("release-note"))
            .collect();
        assert_eq!(notes.len(), usize::from(said.is_some()));
        if let Some(said) = said {
            assert!(texts(&node).contains(&said.to_string()));
        }
    }
}

#[test]
fn the_picked_and_hovered_entries_carry_their_states() {
    let node = tree(&props(FeedBody::Entries(FeedList {
        entries: mixed(),
        picked: Some(1),
        hovered: Some(2),
        more: FeedMore::Nothing,
    })));
    let state = |i: usize| node.find(&entry_key(i)).expect("entry").states;
    assert!(state(1).contains(zui::State::Selected));
    assert!(!state(0).contains(zui::State::Selected));
    assert!(state(2).contains(zui::State::Hover));
    assert!(!state(1).contains(zui::State::Hover));
}

#[test]
fn a_press_on_an_entry_picks_it() {
    let props = listed(mixed());
    let frame = laid(&props);
    let look = look();
    let cx = Cx::new(Instant::now(), Rect::default(), &look).with_frame(&frame);
    let third = frame.bounds(&entry_key(2));
    let press = |at: Point| Event::PointerDown {
        at,
        button: zui::event::Button::Primary,
    };
    let at = Point::new(third.x + 2.0, third.y + 1.0);
    assert_eq!(
        ReleaseFeed::update(&props, &mut (), &press(at), &cx),
        Some(ReleaseFeedMessage::Picked(2))
    );
    // The blank row between two entries picks none.
    let gap = Point::new(1.0, third.y - 0.5);
    assert_eq!(ReleaseFeed::update(&props, &mut (), &press(gap), &cx), None);
}
