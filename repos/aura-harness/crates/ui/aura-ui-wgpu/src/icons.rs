//! Icons by name, as text glyphs: the phone app has no icon font, and the
//! few icons it shows have characters every font here carries.

/// The character drawn for the icon `name`.
#[must_use]
pub fn glyph(name: &str) -> &'static str {
    match name {
        "back" => "‹",
        "forward" | "chevron-right" => "›",
        "send" => "↑",
        "check" => "✓",
        "close" => "✕",
        "stop" => "■",
        "plus" => "+",
        _ => "•",
    }
}

#[cfg(test)]
mod tests {
    use super::glyph;

    #[test]
    fn known_icons_have_their_glyph_and_others_a_dot() {
        let cases = [
            ("back", "‹"),
            ("chevron-right", "›"),
            ("forward", "›"),
            ("send", "↑"),
            ("check", "✓"),
            ("close", "✕"),
            ("stop", "■"),
            ("plus", "+"),
            ("no-such-icon", "•"),
        ];
        for (name, expected) in cases {
            assert_eq!(glyph(name), expected, "{name}");
        }
    }
}
