//! A note put into a sidekick's prompt by one-click attach, as textcat
//! does: in a `<file>` block, cut at [`ATTACH_LIMIT_BYTES`] on a `char`
//! boundary, with a line saying it was cut and how much is left out.

use crate::limits::ATTACH_LIMIT_BYTES;

/// The block for note `name` holding `text`.
#[must_use]
pub fn attach_block(name: &str, text: &str) -> String {
    let mut cut = text.len().min(ATTACH_LIMIT_BYTES);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let name = name.replace('"', "'");
    let mut block = format!("<file name=\"{name}\">\n{}", &text[..cut]);
    if !block.ends_with('\n') {
        block.push('\n');
    }
    block.push_str("</file>");
    if cut < text.len() {
        let left = text.len() - cut;
        block.push_str(&format!(
            "\n(The note was cut at {ATTACH_LIMIT_BYTES} bytes; {left} more bytes are not shown. read_note reads the rest.)"
        ));
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_notes_go_in_whole() {
        assert_eq!(
            attach_block("Plan.md", "# Plan\n"),
            "<file name=\"Plan.md\">\n# Plan\n</file>"
        );
    }

    #[test]
    fn long_notes_are_cut_on_a_char_boundary_and_say_so() {
        let text = "é".repeat(ATTACH_LIMIT_BYTES);
        let block = attach_block("a\".md", &text);
        assert!(block.starts_with("<file name=\"a'.md\">"));
        assert!(block.contains("more bytes are not shown"));
        assert!(block.len() < ATTACH_LIMIT_BYTES + 300);
    }
}
