//! Tool rows in a message are set off like its paragraphs: one gap from
//! the author's name, from text before and after them and from the
//! turn's footer, their chevron at the text's left edge, whether they
//! open the message, sit in its middle, close it or are all of it, folded
//! or open. Each case is the whole chat as its rows read, gaps included.

use super::*;
use crate::components::MessageRole;
use crate::design::MESSAGE_GAP_ROWS;
use chrono::{DateTime, Duration as Span, FixedOffset, TimeZone};

/// The clock the tests read: 27 Nov 2024, 20:31:00, one hour east.
fn now() -> DateTime<FixedOffset> {
    FixedOffset::east_opt(3600)
        .and_then(|zone| zone.with_ymd_and_hms(2024, 11, 27, 20, 31, 0).single())
        .expect("a valid time")
}

/// `message` sent a minute before [`now`].
fn sent(message: Message) -> Message {
    message.with_timestamp((now() - Span::seconds(60)).to_utc())
}

fn said(role: MessageRole, text: &str) -> Message {
    sent(Message::new(role, text))
}

/// A `read_file` of `path` that succeeded.
fn read(path: &str) -> Message {
    let args = format!("{{\"path\":\"{path}\"}}");
    let call = Activity::tool(&format!("call-{path}"), "read_file", &args);
    let mut step = sent(Message::activity(call, false));
    step.update_activity(|activity| {
        if let Activity::Tool(tool) = activity {
            tool.status = crate::components::ToolStatus::Success;
            tool.result = Some("fn main() {}".to_string());
        }
    });
    step
}

/// The chat's rows as text, every block's gap above it, laid out on a
/// coordinator's chat with every group folded or, `open`, every group
/// open (`Ctrl+O`).
fn rows(chat: &VecDeque<Message>, open: bool) -> (Vec<String>, ChatLineCache) {
    let mut cache = ChatLineCache::default();
    cache.set_names(senders::Names::agent("CO1"));
    cache.set_clock(now());
    let chosen = HashMap::new();
    let groups = GroupState {
        plans: &HashMap::new(),
        records: None,
        open: &chosen,
        expand_all: open,
        turn_live: false,
    };
    let theme = Theme::cyber();
    cache.update((chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    let gap = cache.block_gap();
    let mut rows = Vec::new();
    for block in cache.blocks() {
        rows.extend(std::iter::repeat_n(String::new(), gap));
        rows.extend((block.lines.iter()).map(|line| line.to_string().trim_end().to_string()));
    }
    (rows, cache)
}

/// Whether `row` is a tool row: a group's summary or a step's header.
fn is_tool_row(row: &str) -> bool {
    row.starts_with(['▸', '▾'])
}

#[test]
fn the_gap_under_a_name_over_tool_rows_is_the_chats_message_gap() {
    assert_eq!(MESSAGE_GAP_ROWS, 1);
    assert_eq!(ChatLineCache::default().block_gap(), MESSAGE_GAP_ROWS);
}

#[test]
fn tool_rows_that_open_a_message_sit_a_gap_under_the_name() {
    let chat = VecDeque::from([
        said(MessageRole::User, "what is in a.rs?"),
        read("a.rs"),
        read("b.rs"),
        said(MessageRole::Assistant, "Two files."),
    ]);
    let (folded, cache) = rows(&chat, false);
    assert_eq!(
        folded,
        [
            "",
            "You 8:30 PM",
            "what is in a.rs?",
            "",
            "CO1 8:30 PM",
            "",
            "▸  Explored 2 files",
            "   2 steps",
            "",
            "Two files.",
        ]
    );
    // The group's toggles are on its summary and its count, under the
    // header and its gap.
    let group = cache.blocks().nth(1).expect("the group");
    let lines: Vec<usize> = group.toggles.iter().map(|toggle| toggle.line).collect();
    assert_eq!(lines, [2, 3]);

    let (open, _) = rows(&chat, true);
    assert_eq!(
        open[4..9],
        [
            "CO1 8:30 PM",
            "",
            "▾  Explored 2 files",
            "   1 ▸  Read a.rs",
            "   2 ▸  Read b.rs",
        ]
    );
}

#[test]
fn text_and_tool_rows_alternate_a_gap_apart() {
    let chat = VecDeque::from([
        said(MessageRole::User, "check both"),
        said(MessageRole::Assistant, "Looking."),
        read("a.rs"),
        said(MessageRole::Assistant, "Now the other."),
        read("b.rs"),
        read("c.rs"),
        said(MessageRole::Assistant, "Done."),
    ]);
    let (folded, _) = rows(&chat, false);
    assert_eq!(
        folded[3..],
        [
            "",
            "CO1 8:30 PM",
            "Looking.",
            "",
            "▸  Read a.rs",
            "",
            "Now the other.",
            "",
            "▸  Explored 2 files",
            "   2 steps",
            "",
            "Done.",
        ]
    );
    let (open, _) = rows(&chat, true);
    assert_eq!(
        open[11..],
        [
            "▾  Explored 2 files",
            "   2 ▸  Read b.rs",
            "   3 ▸  Read c.rs",
            "",
            "Done.",
        ]
    );
}

#[test]
fn tool_rows_that_close_a_turn_sit_a_gap_over_its_footer() {
    let mut reply = said(MessageRole::Assistant, "Checking.");
    reply.set_model("claude-sonnet");
    let chat = VecDeque::from([said(MessageRole::User, "check"), reply, read("a.rs")]);
    let (folded, _) = rows(&chat, false);
    assert_eq!(
        folded[3..8],
        ["", "CO1 8:30 PM", "Checking.", "", "▸  Read a.rs"]
    );
    assert_eq!(folded[8], "", "a gap over the footer");
    assert!(folded[9].contains("claude-sonnet"), "{folded:?}");
}

#[test]
fn a_message_of_tool_rows_alone_starts_a_gap_under_the_name() {
    let chat = VecDeque::from([said(MessageRole::User, "look"), read("a.rs")]);
    for open in [false, true] {
        let (rows, _) = rows(&chat, open);
        assert_eq!(rows[3..6], ["", "CO1 8:30 PM", ""], "open: {open}");
        assert!(rows[6].starts_with(['▸', '▾']), "{rows:?}");
    }
}

#[test]
fn every_tool_row_starts_at_the_texts_left_edge() {
    let chat = VecDeque::from([
        said(MessageRole::User, "go"),
        read("a.rs"),
        said(MessageRole::Assistant, "Then:"),
        read("b.rs"),
        read("c.rs"),
    ]);
    for open in [false, true] {
        let (rows, _) = rows(&chat, open);
        let marked: Vec<&String> = rows.iter().filter(|row| row.contains(['▸', '▾'])).collect();
        let (tools, steps): (Vec<&String>, Vec<&String>) =
            marked.into_iter().partition(|row| is_tool_row(row));
        assert_eq!(tools.len(), 2, "a lone step and a group: {rows:?}");
        // A group's steps sit under its summary's label, past its chevron.
        let label = crate::design::ICON_COLUMNS + crate::design::ICON_GAP;
        for step in &steps {
            assert_eq!(step.find(|c: char| c != ' '), Some(label), "{step:?}");
        }
        assert_eq!(steps.len(), if open { 2 } else { 0 }, "{rows:?}");
        let text = rows
            .iter()
            .find(|row| row.starts_with("Then"))
            .expect("text");
        assert_eq!(text.find('T'), Some(0), "text at the same edge");
    }
}

/// The doc of `chat`, laid out as [`rows`] lays it out folded.
fn doc_of(chat: &VecDeque<Message>) -> crate::view::chat::ChatDoc {
    let (_, cache) = rows(chat, false);
    cache.chat_doc(
        (chat, &[]),
        &mut doc::DocBuilder::default(),
        &Theme::cyber(),
    )
}

#[test]
fn the_doc_puts_the_gap_between_a_name_and_tool_rows_and_none_over_text() {
    use crate::view::chat::Element;
    let chat = VecDeque::from([
        said(MessageRole::User, "go"),
        read("a.rs"),
        said(MessageRole::Assistant, "Done."),
    ]);
    let doc = doc_of(&chat);
    assert!(matches!(
        doc.blocks[0].elements.as_slice(),
        [Element::Header { .. }, Element::Paragraph(_)]
    ));
    let [Element::Header { sender, .. }, Element::Space, Element::Mono(rows)] =
        doc.blocks[1].elements.as_slice()
    else {
        panic!("a header, a gap, rows: {:?}", doc.blocks[1].elements);
    };
    assert_eq!(sender, "CO1");
    let first = rows.first().map(ToString::to_string).unwrap_or_default();
    assert!(first.starts_with('▸'), "the step's row first: {first:?}");
}

#[test]
fn a_copy_button_on_rows_under_a_name_keeps_its_row() {
    use crate::components::BootConsole;
    use crate::events::BootUpdate;
    let mut console = BootConsole::new("boot-1", "Moving to the cloud");
    console.apply(BootUpdate::End {
        ok: true,
        summary: "Now running in the cloud.".into(),
    });
    let chat = VecDeque::from([said(MessageRole::User, "go"), sent(Message::boot(console))]);
    let doc = doc_of(&chat);
    let block = &doc.blocks[1];
    assert_eq!(block.copies.len(), 1, "{block:?}");
    assert_eq!(block.copies[0].row, 0, "on the console's first row");
}
