use super::*;
use crate::components::{Activity, Message, MessageRole};
use crate::events::{AgentSummary, AttachmentKind, AttachmentView};
use crate::renderer::chat_lines::{ChatLineCache, GroupState};
use crate::renderer::text::Measure;
use crate::view::chat::{BlockRole, ChatBlock, ColumnAlign, Element, Span};
use aura_core_types::attachments::UploadId;
use std::collections::{HashMap, VecDeque};

fn source<'a>(members: &'a [&'a Message], revision: u64) -> BlockSource<'a> {
    BlockSource {
        id: members[0].version().0,
        revision,
        members,
        header: None,
        meta: None,
        rows: &[],
        copies: &[],
    }
}

fn built(message: &Message) -> Arc<ChatBlock> {
    let members = [message];
    let mut builder = DocBuilder::default();
    let doc = builder.build(
        [source(&members, 1)],
        &Theme::default(),
        &AgentCodes::default(),
    );
    Arc::clone(&doc.blocks[0])
}

fn text(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// Each element as a short line, to compare whole blocks at a glance.
fn outline(block: &ChatBlock) -> Vec<String> {
    block
        .elements
        .iter()
        .map(|element| match element {
            Element::Header { sender, at_ms } => format!("header {sender} {}", at_ms.is_some()),
            Element::Paragraph(spans) => format!("p {}", text(spans)),
            Element::Heading { level, spans } => format!("h{level} {}", text(spans)),
            Element::List {
                marker,
                depth,
                task,
                spans,
            } => format!("li{depth} {marker} {task:?} {}", text(spans)),
            Element::Quote { depth, spans } => format!("quote{depth} {}", text(spans)),
            Element::Rule => "rule".to_string(),
            Element::Space => "space".to_string(),
            Element::Code(code) => format!("code {} {}", code.language, code.copy),
            Element::Table(table) => format!("table {}x{}", table.header.len(), table.rows.len()),
            Element::Attachments(items) => format!("attachments {}", items.len()),
            Element::Notice(spans) => format!("notice {}", text(spans)),
            Element::Error(spans) => format!("error {}", text(spans)),
            Element::Meta(meta) => format!("meta {meta}"),
            Element::Mono(lines) => format!("mono {}", lines.len()),
            Element::PlanCard(card) => format!("plan {} {}", card.label(), card.title),
        })
        .collect()
}

const REPLY: &str = "# Plan\n\nIt holds **two** things:\n\n- one\n- [x] done\n  1. nested\n\n> quoted *text*\n\n---\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n```rust\nfn f() {}\n```\nafter the code";

#[test]
fn a_reply_becomes_headings_paragraphs_lists_quotes_tables_and_code() {
    let block = built(&Message::new(MessageRole::Assistant, REPLY));
    assert_eq!(block.role, BlockRole::Agent);
    assert_eq!(
        outline(&block),
        [
            "h1 Plan",
            "space",
            "p It holds two things:",
            "space",
            "li0 • None one",
            "li0 • Some(true) done",
            "li1 1. None nested",
            "space",
            "quote1 quoted text",
            "space",
            "rule",
            "space",
            "table 2x1",
            "code rust fn f() {}",
            "p after the code",
        ]
    );
    let Element::Quote { spans, .. } = &block.elements[8] else {
        panic!("a quote");
    };
    assert!(spans.iter().all(|span| span.style.italic));
    let Element::Table(table) = &block.elements[12] else {
        panic!("a table");
    };
    assert_eq!(table.alignments, [ColumnAlign::Left, ColumnAlign::Right]);
    assert_eq!(text(&table.rows[0][1]), "2");
}

#[test]
fn links_and_inline_code_keep_what_they_are() {
    let block = built(&Message::new(
        MessageRole::Assistant,
        "see [docs](https://docs.dev) and `cargo test` or https://x.dev.",
    ));
    let Element::Paragraph(spans) = &block.elements[0] else {
        panic!("a paragraph");
    };
    let linked: Vec<(&str, Option<usize>)> = spans
        .iter()
        .filter(|span| span.link.is_some())
        .map(|span| (span.text.as_str(), span.link))
        .collect();
    assert!(linked
        .iter()
        .any(|(text, link)| *text == "docs" && *link == Some(0)));
    assert_eq!(block.links[0].as_ref(), "https://docs.dev");
    assert_eq!(block.links[1].as_ref(), "https://x.dev");
    let code = spans.iter().find(|span| span.text == "cargo test").unwrap();
    assert!(code.style.code);
    assert!(code.link.is_none());
}

#[test]
fn agent_codes_in_prose_link_to_their_agent_but_not_in_code() {
    let agent = AgentSummary {
        id: "a1".to_string(),
        code: Some("RUS207".to_string()),
        ..AgentSummary::default()
    };
    let codes = AgentCodes::of(&[agent]);
    let message = Message::new(MessageRole::Assistant, "ask RUS207 now\n\n`RUS207`");
    let members = [&message];
    let mut builder = DocBuilder::default();
    let theme = Theme::default();
    let doc = builder.build([source(&members, 1)], &theme, &codes);
    let block = &doc.blocks[0];
    let Element::Paragraph(spans) = &block.elements[0] else {
        panic!("a paragraph");
    };
    let code = spans.iter().find(|span| span.text == "RUS207").unwrap();
    assert_eq!(code.style.fg, Some(theme.colors.success));
    assert_eq!(block.links[code.link.unwrap()].as_ref(), "aura-agent:a1");
    let Element::Paragraph(spans) = &block.elements[2] else {
        panic!("a paragraph");
    };
    assert!(spans.iter().all(|span| span.link.is_none()), "inline code");
}

#[test]
fn a_headed_reply_starts_with_its_sender_and_ends_with_the_turns_meta() {
    let message = Message::new(MessageRole::Assistant, "done");
    let members = [&message];
    let mut header = source(&members, 1);
    header.header = Some(("CO1".to_string(), Some(5)));
    header.meta = Some("claude \u{b7} 2k tok".to_string());
    let doc = DocBuilder::default().build([header], &Theme::default(), &AgentCodes::default());
    assert_eq!(
        outline(&doc.blocks[0]),
        ["header CO1 true", "p done", "meta claude \u{b7} 2k tok"]
    );
}

fn view(kind: AttachmentKind, name: &str, label: usize, upload: Option<&str>) -> AttachmentView {
    AttachmentView {
        upload_id: upload.map(|id| UploadId::parse(id).unwrap()),
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 2048,
        label,
        workspace_path: String::new(),
        local_path: None,
        preview: (kind == AttachmentKind::Image).then(|| Arc::from(vec![1_u8, 2, 3])),
        state: aura_ui::events::UploadState::Stored,
    }
}

#[test]
fn a_message_with_images_and_files_keeps_their_labels_and_keys() {
    let views = vec![
        view(AttachmentKind::Image, "a.png", 1, Some("1-abcdef")),
        view(AttachmentKind::File, "notes.txt", 1, Some("1-abcdef")),
        view(AttachmentKind::File, "b.pdf", 0, None),
    ];
    let message =
        Message::new(MessageRole::User, "look at [image 1] and [file 1]").with_attachments(views);
    let block = built(&message);
    assert_eq!(block.role, BlockRole::User);
    let Element::Paragraph(spans) = &block.elements[0] else {
        panic!("the text first");
    };
    assert!(text(spans).contains("[image 1]"), "chips stay in the text");
    let items = block.attachments();
    assert_eq!(items.len(), 3);
    assert_eq!(block.count_of(AttachmentKind::Image), 1);
    assert_eq!(items[0].chip().as_deref(), Some("[image 1]"));
    assert_eq!(items[1].chip().as_deref(), Some("[file 1]"));
    assert_eq!(items[2].chip(), None);
    assert!(items[0].has_thumbnail());
    assert!(!items[1].has_thumbnail());
    assert_eq!(
        items[1].key.upload_id.as_ref().map(UploadId::as_str),
        Some("1-abcdef")
    );
    assert_eq!(items[1].key.name, "notes.txt");
    assert_eq!(items[2].key.upload_id, None);
    assert_eq!(items[2].index, 2);
    assert_eq!(items[2].size(), "2 KB");
}

#[test]
fn a_streamed_reply_built_chunk_by_chunk_equals_one_built_whole() {
    let reply = format!("{REPLY}\n\nMore text, then a list:\n\n- a\n\n- b\n\n```\nopen code");
    let theme = Theme::default();
    let codes = AgentCodes::default();
    let mut streamed = Message::new(MessageRole::Assistant, "");
    streamed.set_streaming(true);
    let mut builder = DocBuilder::default();
    let mut revision = 0;
    let mut at = 0;
    while at < reply.len() {
        let mut end = (at + 7).min(reply.len());
        while !reply.is_char_boundary(end) {
            end += 1;
        }
        streamed.append(&reply[at..end]);
        at = end;
        revision += 1;
        let members = [&streamed];
        let doc = builder.build([source(&members, revision)], &theme, &codes);
        let whole = Message::new(MessageRole::Assistant, streamed.content());
        let one = built(&whole);
        assert_eq!(
            doc.blocks[0].elements,
            one.elements,
            "after {:?}",
            &reply[..at]
        );
        assert_eq!(doc.blocks[0].links, one.links);
    }
}

#[test]
fn steps_and_notices_and_errors() {
    let theme = Theme::default();
    let mut step = Message::activity(Activity::tool("c1", "read_file", "{}"), false);
    step.update_activity(|activity| activity.finish("read"));
    let rows = vec![ratatui::text::Line::from("✓ read_file")];
    let members = [&step];
    let mut steps = source(&members, 1);
    steps.rows = &rows;
    let notice = Message::new(
        MessageRole::System,
        "policy: read allowed, see https://a.dev",
    );
    let error = Message::new(
        MessageRole::System,
        &format!("{}it broke", crate::events::ERROR_PREFIX),
    );
    let (notices, errors) = ([&notice], [&error]);
    let doc = DocBuilder::default().build(
        [steps, source(&notices, 1), source(&errors, 1)],
        &theme,
        &AgentCodes::default(),
    );
    assert_eq!(doc.blocks[0].role, BlockRole::Rows);
    assert_eq!(doc.blocks[0].elements, [Element::Mono(rows.clone())]);
    assert_eq!(doc.blocks[1].role, BlockRole::System);
    assert_eq!(
        outline(&doc.blocks[1]),
        ["notice policy: read allowed, see https://a.dev"]
    );
    assert_eq!(doc.blocks[1].links[0].as_ref(), "https://a.dev");
    assert_eq!(outline(&doc.blocks[2]), ["error it broke"]);
}

/// The doc of `chat` as the line cache lays it out, 60 cells wide.
fn laid_out(chat: &VecDeque<Message>) -> ChatDoc {
    let theme = Theme::default();
    let open = HashMap::new();
    let groups = GroupState {
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut cache = ChatLineCache::default();
    cache.update((chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    cache.chat_doc((chat, &[]), &mut DocBuilder::default(), &theme)
}

#[test]
fn a_run_of_notices_is_one_block_of_notices_with_their_links() {
    use crate::events::{ERROR_PREFIX, SUCCESS_PREFIX, WARNING_PREFIX};
    let chat: VecDeque<Message> = [
        format!("{SUCCESS_PREFIX}saved"),
        format!("{WARNING_PREFIX}rate limited, see https://example.com/limits."),
        format!("{ERROR_PREFIX}failed: details at https://example.com/e"),
    ]
    .iter()
    .map(|line| Message::new(MessageRole::System, line))
    .collect();
    let doc = laid_out(&chat);
    let [block] = doc.blocks.as_slice() else {
        panic!("one block: {:?}", doc.blocks.len());
    };
    assert_eq!(block.role, BlockRole::System);
    let shown: Vec<String> = outline(block)
        .into_iter()
        .filter(|line| !line.starts_with("header"))
        .collect();
    assert_eq!(
        shown,
        [
            format!("notice {SUCCESS_PREFIX}saved"),
            format!("notice {WARNING_PREFIX}rate limited, see https://example.com/limits."),
            "error failed: details at https://example.com/e".to_string(),
        ]
    );
    let links: Vec<&str> = block.links.iter().map(AsRef::as_ref).collect();
    assert_eq!(
        links,
        ["https://example.com/limits", "https://example.com/e"]
    );
    let linked: Vec<(usize, &str)> = block
        .elements
        .iter()
        .filter_map(|element| match element {
            Element::Notice(spans) | Element::Error(spans) => Some(spans),
            _ => None,
        })
        .flatten()
        .filter_map(|span| Some((span.link?, span.text.as_str())))
        .collect();
    assert_eq!(
        linked,
        [
            (0, "https://example.com/limits"),
            (1, "https://example.com/e")
        ]
    );
}

#[test]
fn a_harness_notice_that_started_a_turn_is_a_block_of_notices() {
    let landed = "q1 landed: #4 RUS1 aura/a-rus1 (merge 1a2b3c4d)";
    let failed = "q2 failed: RUS2 aura/b-rus2: test `cargo test` failed";
    let notice = |changes: &[&str]| {
        let mut text = format!(
            "{}{}\n",
            aura_ui::inbox::HARNESS_LABEL,
            aura_ui::notice::QUEUE_CHANGES
        );
        for change in changes {
            text.push_str(&format!(
                "- {change}\n<queue_landed branch=\"b\" merge=\"m\"/>\n"
            ));
        }
        text + "\nUpdate your status from these. Nothing here needs an answer."
    };
    for (changes, want) in [
        (vec![landed], vec![landed]),
        (vec![failed], vec![failed]),
        (vec![landed, failed], vec![landed, failed]),
    ] {
        let chat = VecDeque::from([Message::new(MessageRole::User, &notice(&changes))]);
        let doc = laid_out(&chat);
        let [block] = doc.blocks.as_slice() else {
            panic!("one block: {:?}", doc.blocks.len());
        };
        assert_eq!(
            block.role,
            BlockRole::System,
            "the harness's, not the user's"
        );
        let want: Vec<String> = want
            .iter()
            .map(|change| format!("notice Merge queue: {change}"))
            .collect();
        assert_eq!(outline(block), want);
    }
}

#[test]
fn a_block_is_built_again_only_when_its_revision_or_the_theme_moves() {
    let message = Message::new(MessageRole::Assistant, "kept");
    let members = [&message];
    let codes = AgentCodes::default();
    let mut builder = DocBuilder::default();
    let first = builder.build([source(&members, 1)], &Theme::default(), &codes);
    let again = builder.build([source(&members, 1)], &Theme::default(), &codes);
    assert!(Arc::ptr_eq(&first.blocks[0], &again.blocks[0]));
    let moved = builder.build([source(&members, 2)], &Theme::default(), &codes);
    assert!(!Arc::ptr_eq(&first.blocks[0], &moved.blocks[0]));
    let themed = builder.build([source(&members, 2)], &Theme::matrix(), &codes);
    assert!(!Arc::ptr_eq(&moved.blocks[0], &themed.blocks[0]));
}

#[test]
fn the_doc_follows_the_blocks_the_line_cache_laid_out() {
    let theme = Theme::default();
    let open = HashMap::new();
    let groups = GroupState {
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut chat = VecDeque::new();
    chat.push_back(Message::new(MessageRole::User, "hello"));
    let mut step = Message::activity(Activity::tool("c1", "read_file", "{}"), false);
    step.update_activity(|activity| activity.finish("read"));
    chat.push_back(step);
    let mut reply = Message::new(MessageRole::Assistant, "hi **there**");
    reply.set_model("claude-sonnet");
    chat.push_back(reply);
    let mut cache = ChatLineCache::default();
    cache.update((&chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    let doc = cache.chat_doc((&chat, &[]), &mut DocBuilder::default(), &theme);
    let roles: Vec<BlockRole> = doc.blocks.iter().map(|block| block.role).collect();
    assert_eq!(roles, [BlockRole::User, BlockRole::Rows, BlockRole::Agent]);
    let Element::Mono(rows) = &doc.blocks[1].elements[0] else {
        panic!("the step's rows");
    };
    assert!(!rows.is_empty());
    let last = outline(&doc.blocks[2]);
    assert_eq!(last.first().map(String::as_str), Some("p hi there"));
    assert!(last
        .last()
        .is_some_and(|meta| meta.starts_with("meta claude-sonnet")));
}

/// The rows of the first block of `doc`, one that keeps them.
fn rows(doc: &ChatDoc) -> &[Line<'static>] {
    match doc.blocks[0].elements.as_slice() {
        [Element::Mono(rows)] => rows,
        other => panic!("one element of rows: {other:?}"),
    }
}

#[test]
fn a_running_console_is_built_again_as_its_clock_moves() {
    use crate::components::BootConsole;
    use crate::events::BootUpdate;
    let theme = Theme::default();
    let open = HashMap::new();
    let groups = GroupState {
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let console = BootConsole::new("boot-1", "Moving to the cloud");
    let mut chat = VecDeque::from([Message::boot(console)]);
    let mut cache = ChatLineCache::default();
    let mut builder = DocBuilder::default();
    let mut frame = |chat: &VecDeque<Message>| {
        cache.update((chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
        cache.chat_doc((chat, &[]), &mut builder, &theme)
    };

    let first = frame(&chat);
    let mut later = frame(&chat);
    for _ in 0..1000 {
        if rows(&later) != rows(&first) {
            break;
        }
        assert!(
            Arc::ptr_eq(&first.blocks[0], &later.blocks[0]),
            "kept while it shows the same"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
        later = frame(&chat);
    }
    assert_ne!(rows(&later), rows(&first), "its clock moved");
    assert!(
        !Arc::ptr_eq(&first.blocks[0], &later.blocks[0]),
        "built again with the clock as it reads now"
    );

    chat[0].update_boot(|console| {
        console.apply(BootUpdate::End {
            ok: true,
            summary: "Now running in the cloud.".into(),
        });
    });
    let ended = frame(&chat);
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert!(
        Arc::ptr_eq(&ended.blocks[0], &frame(&chat).blocks[0]),
        "an ended console is kept"
    );
}
