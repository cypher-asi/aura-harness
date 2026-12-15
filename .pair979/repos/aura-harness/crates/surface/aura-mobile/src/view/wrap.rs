//! Text broken into lines that fit a width, and cut to fit one: zui
//! lays out single lines, so the timeline's paragraphs are broken here.

use zui::layout::TextMeasure;
use zui::style::TextStyle;

/// `text` in lines no wider than `width` in `style`: its own line breaks
/// kept, words moved to the next line, and a word too long for a line
/// broken inside.
pub(crate) fn wrap(
    text: &str,
    width: f32,
    style: &TextStyle,
    measure: &dyn TextMeasure,
) -> Vec<String> {
    let fits = |line: &str| measure.text(line, style).w <= width;
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if fits(&candidate) {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            line = break_word(word, &fits, &mut lines);
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// `word` split into lines that fit, the full ones pushed to `lines`; the
/// last piece is returned to start the next line.
fn break_word(word: &str, fits: &dyn Fn(&str) -> bool, lines: &mut Vec<String>) -> String {
    let mut piece = String::new();
    for c in word.chars() {
        piece.push(c);
        if !fits(&piece) && piece.chars().count() > 1 {
            piece.pop();
            lines.push(std::mem::take(&mut piece));
            piece.push(c);
        }
    }
    piece
}

/// `text` on one line no wider than `width`, cut with `…` when it is
/// wider.
pub(crate) fn clip(text: &str, width: f32, style: &TextStyle, measure: &dyn TextMeasure) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if measure.text(&flat, style).w <= width {
        return flat;
    }
    let mut cut = flat;
    while !cut.is_empty() {
        cut.pop();
        let candidate = format!("{}…", cut.trim_end());
        if measure.text(&candidate, style).w <= width {
            return candidate;
        }
    }
    "…".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zui::layout::MonoMeasure;

    fn style() -> TextStyle {
        TextStyle {
            size: 1.0,
            ..TextStyle::default()
        }
    }

    #[test]
    fn words_move_to_the_next_line_and_long_words_break() {
        let measure = MonoMeasure::CELLS;
        let cases = [
            ("one two three", 7.0, vec!["one two", "three"]),
            ("first\nsecond", 20.0, vec!["first", "second"]),
            ("abcdefghij", 4.0, vec!["abcd", "efgh", "ij"]),
            ("", 4.0, vec![""]),
        ];
        for (text, width, expected) in cases {
            assert_eq!(wrap(text, width, &style(), &measure), expected, "{text:?}");
        }
    }

    #[test]
    fn a_long_line_is_cut_with_an_ellipsis() {
        let measure = MonoMeasure::CELLS;
        assert_eq!(clip("short", 10.0, &style(), &measure), "short");
        assert_eq!(
            clip("a much longer line", 8.0, &style(), &measure),
            "a much…"
        );
        assert_eq!(clip("two\nlines", 20.0, &style(), &measure), "two lines");
    }
}
