//! Head/tail truncation of older content blocks and image stubbing.

use aura_model::{ContentBlock, Message, ToolResultContent};

use super::config::CompactionConfig;

const MARKER_OPEN: &str = "\n\n[...content truncated (";
const MARKER_CLOSE: &str = " chars omitted)...]\n\n";

/// Truncate `content` to at most `max_chars` bytes, keeping its head and
/// tail around a marker that says how many characters were left out.
///
/// `head_chars` and `tail_chars` are the bytes to keep from the start and
/// the end (`None`: a third of `max_chars` each), shrunk so the marker
/// fits within `max_chars` too. The result is never longer than
/// `max_chars`, so truncating it again returns it unchanged: a later
/// compaction pass leaves what an earlier one cut byte for byte the same,
/// and the provider's cache of the history with it.
#[must_use]
pub fn truncate_content(
    content: &str,
    max_chars: usize,
    head_chars: Option<usize>,
    tail_chars: Option<usize>,
) -> String {
    // Already cut once: a second pass would recount the omitted
    // characters (and a byte budget used as a char count drifts on
    // non-ASCII), so the same text would never settle.
    if content.contains("[...content truncated (") || content.len() <= max_chars {
        return content.to_string();
    }
    let marker = MARKER_OPEN.len() + MARKER_CLOSE.len() + content.len().to_string().len();
    let Some(budget) = max_chars.checked_sub(marker) else {
        return content[..floor_char_boundary(content, max_chars)].to_string();
    };
    let (head, tail) = fit(
        budget,
        head_chars.unwrap_or(max_chars / 3),
        tail_chars.unwrap_or(max_chars / 3),
    );
    let head_end = floor_char_boundary(content, head);
    let tail_start = ceil_char_boundary(content, content.len().saturating_sub(tail)).max(head_end);
    let omitted = content[head_end..tail_start].chars().count();
    format!(
        "{}{MARKER_OPEN}{omitted}{MARKER_CLOSE}{}",
        &content[..head_end],
        &content[tail_start..]
    )
}

/// `head` and `tail` scaled down in proportion to fit `budget` together.
fn fit(budget: usize, head: usize, tail: usize) -> (usize, usize) {
    let requested = head.saturating_add(tail);
    if requested <= budget {
        return (head, tail);
    }
    let head = budget.saturating_mul(head) / requested;
    (head, budget - head)
}

/// The largest char boundary of `text` at or below `index`.
fn floor_char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The smallest char boundary of `text` at or above `index`.
fn ceil_char_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

/// Tool-result content rendered as text; JSON is serialized compactly.
pub(super) fn tool_result_text(content: &ToolResultContent) -> String {
    match content {
        ToolResultContent::Text(t) => t.clone(),
        ToolResultContent::Json(v) => serde_json::to_string(v).unwrap_or_default(),
    }
}

struct CompactionParams {
    compact_end: usize,
    head_chars: Option<usize>,
    tail_chars: Option<usize>,
}

const fn select_compaction_candidates(
    messages: &[Message],
    config: &CompactionConfig,
) -> Option<CompactionParams> {
    if messages.len() <= config.preserve_recent + 1 {
        return None;
    }
    let compact_end = messages.len().saturating_sub(config.preserve_recent);
    let is_emergency = config.preserve_recent == CompactionConfig::emergency().preserve_recent
        && config.tool_result_max_chars == CompactionConfig::emergency().tool_result_max_chars;
    let (head_chars, tail_chars) = if is_emergency {
        (Some(6000_usize), Some(3000_usize))
    } else {
        (None, None)
    };
    Some(CompactionParams {
        compact_end,
        head_chars,
        tail_chars,
    })
}

fn compact_content_block(
    block: &mut ContentBlock,
    config: &CompactionConfig,
    head_chars: Option<usize>,
    tail_chars: Option<usize>,
) {
    match block {
        ContentBlock::ToolResult { content, .. } => {
            let text = tool_result_text(content);
            if text.len() > config.tool_result_max_chars {
                *content = ToolResultContent::Text(truncate_content(
                    &text,
                    config.tool_result_max_chars,
                    head_chars,
                    tail_chars,
                ));
            }
        }
        ContentBlock::Text { text } if text.len() > config.text_max_chars => {
            *text = truncate_content(text, config.text_max_chars, head_chars, tail_chars);
        }
        _ => {}
    }
}

/// Replace an image block with a small text stub. Base64 image
/// payloads are by far the largest blocks in a transcript (hundreds of
/// KB each) and the model has already consumed them on the turn they
/// were attached; keeping them in older history permanently inflates
/// every subsequent request, to the point of tripping the wire-level
/// emergency body cap on each call.
fn stub_image_block(block: &mut ContentBlock) {
    if let ContentBlock::Image { source } = block {
        let kb = source.data.len() / 1024;
        let media_type = source.media_type.clone();
        *block = ContentBlock::Text {
            text: format!(
                "[image removed during context compaction: {media_type}, ~{kb} KB base64]"
            ),
        };
    }
}

/// Compact older messages using the given tier configuration.
pub fn compact_older_messages(messages: &mut [Message], config: &CompactionConfig) {
    let Some(params) = select_compaction_candidates(messages, config) else {
        return;
    };
    // Image stubbing covers messages[0] too: the first user turn is
    // exempt from text truncation (its task statement must survive
    // verbatim) but attached images there are the dominant payload and
    // must not be exempt with it.
    for msg in &mut messages[..params.compact_end] {
        for block in &mut msg.content {
            stub_image_block(block);
        }
    }
    for msg in &mut messages[1..params.compact_end] {
        for block in &mut msg.content {
            compact_content_block(block, config, params.head_chars, params.tail_chars);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::truncate_content;

    #[test]
    fn truncating_twice_is_the_same_text() {
        let ascii = "a".repeat(2_000);
        let once = truncate_content(&ascii, 200, None, None);
        assert_eq!(once, truncate_content(&once, 200, None, None));
        let utf = "é".repeat(2_000);
        let once = truncate_content(&utf, 80, None, None);
        assert_eq!(once, truncate_content(&once, 80, None, None));
    }
}
