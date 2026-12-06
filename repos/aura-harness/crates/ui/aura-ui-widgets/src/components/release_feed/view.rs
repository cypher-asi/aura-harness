//! The release feed's node tree.

use super::{
    entry_key, feed_key, summary_lines, text_columns, FeedBody, FeedEntry, FeedList, FeedMore,
    ReleaseFeedProps, EMPTY, LOADING, LOADING_MORE,
};
use crate::components::truncate_line;
use unicode_width::UnicodeWidthStr;
use zui::component::{Cursor, Marks, Run};
use zui::{Key, Node, State};

/// The page: under the `release-feed` class, one note, or the entries
/// with a blank row between each and the line under them, as tall as
/// they are at the top of the room it is given.
pub(super) fn view(props: &ReleaseFeedProps) -> Node {
    let feed = Node::column().key(feed_key()).class("release-feed");
    let feed = match &props.body {
        FeedBody::Loading => feed.child(note(LOADING, false)),
        FeedBody::Empty => feed.child(note(EMPTY, false)),
        FeedBody::Failed(why) => feed.child(note(why, true)),
        FeedBody::Entries(list) => feed.children(entries(list, props.width)),
    };
    Node::column().fill_width().child(feed)
}

/// A line of the page's own, muted, or in the failure colour.
fn note(text: &str, failed: bool) -> Node {
    Node::text(text)
        .class("release-note")
        .variant_if("error", failed)
}

fn entries(list: &FeedList, width: usize) -> Vec<Node> {
    let mut nodes: Vec<Node> = list
        .entries
        .iter()
        .enumerate()
        .map(|(index, item)| {
            entry(item, width, &entry_key(index))
                .key(entry_key(index))
                .state(State::Selected, list.picked == Some(index))
                .state(State::Hover, list.hovered == Some(index))
        })
        .collect();
    match &list.more {
        FeedMore::Nothing => {}
        FeedMore::Loading => nodes.push(note(LOADING_MORE, false)),
        FeedMore::Failed(why) => nodes.push(note(why, true)),
    }
    nodes
}

/// One entry: the tag, title and date, the summary under the title, and
/// the meta line.
fn entry(item: &FeedEntry, width: usize, key: &Key) -> Node {
    let columns = text_columns(width);
    let date_room = item.date.width() + 1;
    let title = truncate_line(&item.title, columns.saturating_sub(date_room).max(1));
    let head = Node::row()
        .class("release-line")
        .child(
            Node::text(item.tag.label)
                .key(key.child("tag"))
                .class("release-tag")
                .variant(item.tag.tone.variant()),
        )
        .child(
            Node::rich(vec![Run {
                text: title,
                marks: Marks {
                    bold: true,
                    ..Marks::NONE
                },
                ..Run::default()
            }])
            .key(key.child("title"))
            .class("release-title")
            .fill_width(),
        )
        .child(Node::text(item.date.clone()).class("release-date"));
    let summary = summary_lines(&item.summary, width)
        .into_iter()
        .map(|line| under_title(Node::text(line).class("release-summary")));
    let meta = truncate_line(&item.meta, columns);
    Node::column()
        .class("release-entry")
        .hit(Cursor::Pointer)
        .child(head)
        .children(summary)
        .child(under_title(Node::text(meta).class("release-meta")))
}

/// `text` on a line of its own, in the title's column.
fn under_title(text: Node) -> Node {
    Node::row()
        .class("release-line")
        .child(Node::column().class("release-indent"))
        .child(text.fill_width())
}
