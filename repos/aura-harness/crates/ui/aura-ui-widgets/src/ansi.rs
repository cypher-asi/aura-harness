//! ANSI escape sequences in captured terminal output: turn SGR color and
//! style codes into styled spans, or strip every escape sequence.

pub use aura_ui::ansi::strip_ansi;
use aura_ui::ansi::{walk, Piece};
use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

/// Columns between tab stops.
const TAB_WIDTH: usize = 8;

/// Styled spans for one line of terminal output. SGR codes are applied on
/// top of `base`, and tabs are expanded to spaces.
#[must_use]
pub fn line_spans(line: &str, base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut style = base;
    let mut run = String::new();
    let mut column = 0;
    walk(line, |piece| match piece {
        Piece::Char('\n') => {}
        Piece::Char('\t') => {
            let pad = TAB_WIDTH - column % TAB_WIDTH;
            run.push_str(&" ".repeat(pad));
            column += pad;
        }
        Piece::Char(c) => {
            run.push(c);
            column += unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        }
        Piece::Sgr(params) => {
            let next = apply_sgr(style, base, params);
            if next != style && !run.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut run), style));
            }
            style = next;
        }
    });
    if !run.is_empty() {
        spans.push(Span::styled(run, style));
    }
    spans
}

fn apply_sgr(mut style: Style, base: Style, params: &str) -> Style {
    let mut codes = params
        .split([';', ':'])
        .map(|code| code.parse::<u16>().unwrap_or(0));
    if params.is_empty() {
        return base;
    }
    while let Some(code) = codes.next() {
        style = match code {
            0 => base,
            // Bold is not used. The code is accepted so a reset still
            // matches, and the text stays at its weight.
            1 => style,
            2 => style.add_modifier(Modifier::DIM),
            3 => style.add_modifier(Modifier::ITALIC),
            4 => style.add_modifier(Modifier::UNDERLINED),
            5 => style.add_modifier(Modifier::SLOW_BLINK),
            6 => style.add_modifier(Modifier::RAPID_BLINK),
            7 => style.add_modifier(Modifier::REVERSED),
            8 => style.add_modifier(Modifier::HIDDEN),
            9 => style.add_modifier(Modifier::CROSSED_OUT),
            21 | 22 => style.remove_modifier(Modifier::BOLD | Modifier::DIM),
            23 => style.remove_modifier(Modifier::ITALIC),
            24 => style.remove_modifier(Modifier::UNDERLINED),
            25 => style.remove_modifier(Modifier::SLOW_BLINK | Modifier::RAPID_BLINK),
            27 => style.remove_modifier(Modifier::REVERSED),
            28 => style.remove_modifier(Modifier::HIDDEN),
            29 => style.remove_modifier(Modifier::CROSSED_OUT),
            30..=37 => style.fg(indexed(code - 30)),
            38 => match extended_color(&mut codes) {
                Some(color) => style.fg(color),
                None => style,
            },
            39 => Style {
                fg: base.fg,
                ..style
            },
            40..=47 => style.bg(indexed(code - 40)),
            48 => match extended_color(&mut codes) {
                Some(color) => style.bg(color),
                None => style,
            },
            49 => Style {
                bg: base.bg,
                ..style
            },
            90..=97 => style.fg(indexed(code - 90 + 8)),
            100..=107 => style.bg(indexed(code - 100 + 8)),
            _ => style,
        };
    }
    style
}

fn indexed(code: u16) -> Color {
    match code {
        // Blue and bright blue become the accent. No other blue.
        4 | 12 => crate::themes::CYAN,
        _ => Color::Indexed(u8::try_from(code).unwrap_or(u8::MAX)),
    }
}

/// The color after a `38` / `48`: `5;n` (256-color) or `2;r;g;b` (24-bit).
fn extended_color(codes: &mut impl Iterator<Item = u16>) -> Option<Color> {
    let mut component = || codes.next().and_then(|c| u8::try_from(c).ok());
    match component()? {
        5 => component().map(Color::Indexed),
        2 => Some(Color::Rgb(component()?, component()?, component()?)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spans: &[Span<'_>]) -> Vec<String> {
        spans.iter().map(|s| s.content.to_string()).collect()
    }

    #[test]
    fn colors_become_styles() {
        let base = Style::default().fg(Color::White);
        let spans = line_spans("\x1b[01;34msrc\x1b[0m  Cargo.toml", base);
        assert_eq!(texts(&spans), ["src", "  Cargo.toml"]);
        assert_eq!(spans[0].style, base.fg(crate::themes::CYAN));
        assert_eq!(spans[1].style, base);
    }

    #[test]
    fn extended_colors_and_resets() {
        let base = Style::default();
        let spans = line_spans("\x1b[38;5;208ma\x1b[48;2;1;2;3mb\x1b[39;49mc", base);
        assert_eq!(texts(&spans), ["a", "b", "c"]);
        assert_eq!(spans[0].style.fg, Some(Color::Indexed(208)));
        assert_eq!(spans[1].style.bg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(spans[2].style, base);
    }

    #[test]
    fn bright_colors_and_tabs() {
        let spans = line_spans("ab\t\x1b[91mc", Style::default());
        assert_eq!(texts(&spans), ["ab      ", "c"]);
        assert_eq!(spans[1].style.fg, Some(Color::Indexed(9)));
    }

    #[test]
    fn truncated_sequence_is_dropped() {
        assert_eq!(texts(&line_spans("ok\x1b[01;3", Style::default())), ["ok"]);
    }
}
