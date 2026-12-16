//! ANSI escape sequences in captured terminal output: turn SGR color and
//! style codes into styled spans, or strip every escape sequence.

use crate::themes::Theme;
pub use aura_ui::ansi::strip_ansi;
use aura_ui::ansi::{walk, Piece};
use ratatui::{
    style::{Color, Modifier, Style},
    text::Span,
};

/// Columns between tab stops.
const TAB_WIDTH: usize = 8;

/// Styled spans for one line of terminal output. SGR codes are applied on
/// top of `base`, and tabs are expanded to spaces. Blue, in any of its
/// codes, is drawn in `theme`'s accent; a blue background is its hover
/// fill instead, dark in every theme, as text on the accent does not read.
#[must_use]
pub fn line_spans(line: &str, base: Style, theme: &Theme) -> Vec<Span<'static>> {
    let blue = Blue {
        text: theme.colors.success,
        fill: theme.colors.surface_hover,
    };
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
            let next = apply_sgr(style, base, params, blue);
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

fn apply_sgr(mut style: Style, base: Style, params: &str, blue: Blue) -> Style {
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
            30..=37 => style.fg(blue.text(indexed(code - 30))),
            38 => match extended_color(&mut codes) {
                Some(color) => style.fg(blue.text(color)),
                None => style,
            },
            39 => Style {
                fg: base.fg,
                ..style
            },
            40..=47 => style.bg(blue.fill(indexed(code - 40))),
            48 => match extended_color(&mut codes) {
                Some(color) => style.bg(blue.fill(color)),
                None => style,
            },
            49 => Style {
                bg: base.bg,
                ..style
            },
            90..=97 => style.fg(blue.text(indexed(code - 90 + 8))),
            100..=107 => style.bg(blue.fill(indexed(code - 100 + 8))),
            _ => style,
        };
    }
    style
}

fn indexed(code: u16) -> Color {
    Color::Indexed(u8::try_from(code).unwrap_or(u8::MAX))
}

/// What blue in the output is drawn as: `text` as a foreground, `fill` as
/// a background.
#[derive(Debug, Clone, Copy)]
struct Blue {
    text: Color,
    fill: Color,
}

impl Blue {
    fn text(self, color: Color) -> Color {
        if is_blue(color) {
            self.text
        } else {
            color
        }
    }

    fn fill(self, color: Color) -> Color {
        if is_blue(color) {
            self.fill
        } else {
            color
        }
    }
}

/// Whether `color` reads as blue: xterm's blue and bright blue, and any
/// 256-color or 24-bit color with a hue from azure to indigo.
fn is_blue(color: Color) -> bool {
    match color {
        Color::Blue | Color::LightBlue | Color::Indexed(4 | 12) => true,
        Color::Indexed(index @ 16..=231) => {
            let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
            let cube = index - 16;
            blue_hue(level(cube / 36), level(cube / 6 % 6), level(cube % 6))
        }
        Color::Rgb(r, g, b) => blue_hue(r, g, b),
        _ => false,
    }
}

/// Whether `(r, g, b)` has a hue from azure to indigo (195° to 265°) and
/// enough color in it not to pass for a gray. Cyan is left as it is.
fn blue_hue(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let chroma = b - r.min(g);
    if b < r.max(g) || chroma < 48 {
        return false;
    }
    let hue = 240 * chroma + 60 * (r - g);
    (195 * chroma..=265 * chroma).contains(&hue)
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

    fn styled(line: &str, base: Style) -> Vec<Span<'static>> {
        line_spans(line, base, &Theme::cyber())
    }

    #[test]
    fn colors_become_styles() {
        let base = Style::default().fg(Color::White);
        let spans = styled("\x1b[01;34msrc\x1b[0m  Cargo.toml", base);
        assert_eq!(texts(&spans), ["src", "  Cargo.toml"]);
        assert_eq!(spans[0].style, base.fg(Theme::cyber().colors.success));
        assert_eq!(spans[1].style, base);
    }

    #[test]
    fn extended_colors_and_resets() {
        let base = Style::default();
        let spans = styled("\x1b[38;5;208ma\x1b[48;2;1;2;3mb\x1b[39;49mc", base);
        assert_eq!(texts(&spans), ["a", "b", "c"]);
        assert_eq!(spans[0].style.fg, Some(Color::Indexed(208)));
        assert_eq!(spans[1].style.bg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(spans[2].style, base);
    }

    #[test]
    fn bright_colors_and_tabs() {
        let spans = styled("ab\t\x1b[91mc", Style::default());
        assert_eq!(texts(&spans), ["ab      ", "c"]);
        assert_eq!(spans[1].style.fg, Some(Color::Indexed(9)));
    }

    #[test]
    fn truncated_sequence_is_dropped() {
        assert_eq!(texts(&styled("ok\x1b[01;3", Style::default())), ["ok"]);
    }

    #[test]
    fn blue_in_any_code_is_the_accent_and_behind_text_the_hover_fill() {
        for theme in [Theme::cyber(), Theme::by_name("matrix")] {
            let (accent, fill) = (theme.colors.success, theme.colors.surface_hover);
            for code in [
                "34",
                "94",
                "38;5;4",
                "38;5;12",
                "38;5;33",
                "38;2;30;100;220",
            ] {
                let spans = line_spans(&format!("\x1b[{code}mx"), Style::default(), &theme);
                assert_eq!(spans[0].style.fg, Some(accent), "{} {code}", theme.name);
            }
            for code in ["44", "104", "48;5;4", "48;5;12", "48;2;30;100;220"] {
                let spans = line_spans(&format!("\x1b[{code}mx"), Style::default(), &theme);
                assert_eq!(spans[0].style.bg, Some(fill), "{} {code}", theme.name);
            }
        }
    }

    #[test]
    fn cyan_purple_and_grays_are_not_blue() {
        for (code, color) in [
            ("36", Color::Indexed(6)),
            ("96", Color::Indexed(14)),
            ("38;5;129", Color::Indexed(129)),
            ("38;5;244", Color::Indexed(244)),
            ("38;2;1;244;203", Color::Rgb(1, 244, 203)),
            ("38;2;120;120;140", Color::Rgb(120, 120, 140)),
        ] {
            let spans = styled(&format!("\x1b[{code}mx"), Style::default());
            assert_eq!(spans[0].style.fg, Some(color), "{code}");
        }
    }
}
