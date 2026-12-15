//! A band of light that sweeps across a line of text, frame by frame, to
//! show the agent is still at work.

use ratatui::style::{Color, Style};
use ratatui::text::Span;
use std::cell::Cell;

thread_local! {
    static HELD: Cell<bool> = const { Cell::new(false) };
}

/// Marks a cell as part of a held shimmer, whose background is the band's
/// highlight rather than a fill. Not a drawn underline, and the ANSI
/// parser never sets an underline color, so tool output can't hold it.
/// The terminal UI takes the run and its highlight out of the cells
/// (`zui_look::regions::collect`), so a front end reads neither here.
pub(crate) const SHIMMER_MARK: Color = Color::Rgb(0, 1, 3);

/// While this is held, [`shimmer_spans`] draws the text in `base` and marks
/// it so a host can move the band by recoloring those glyphs, instead of
/// building new spans every frame. Dropping it restores the previous mode.
#[must_use = "Hold restores the previous mode on drop; binding to `_` would end the hold immediately"]
pub struct Hold(bool);

impl Drop for Hold {
    fn drop(&mut self) {
        HELD.set(self.0);
    }
}

/// Hold glyph motion on this thread for as long as the returned value
/// lives. The desktop paints a working line once and retouches it.
pub fn hold_glyphs(on: bool) -> Hold {
    Hold(HELD.replace(on))
}

fn glyphs_held() -> bool {
    HELD.get()
}

/// Characters on each side of the band's center that it lights.
const BAND_RADIUS: usize = 3;
/// How far the band's center moves each frame. One character a frame made
/// a long working line crawl.
const CHARS_PER_FRAME: usize = 2;
/// Frames the text rests unlit after the band leaves it.
const REST_FRAMES: usize = 4;

/// `text` split into spans whose color runs from `base` to `highlight` and
/// back where the band falls on frame `frame`. Every span takes `style`
/// with only its foreground changed.
///
/// When either color is not one RGB can stand for, the band is drawn as
/// characters in `highlight` over the rest in `base`.
#[must_use]
pub fn shimmer_spans(
    text: &str,
    frame: usize,
    style: Style,
    (base, highlight): (Color, Color),
) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    // The desktop keeps these cells still and retouches the band itself.
    // Text with an underline color of its own, as content-face text has,
    // keeps it and moves cell by cell.
    if glyphs_held() && style.underline_color.is_none() {
        return vec![Span::styled(
            text.to_string(),
            style.fg(base).bg(highlight).underline_color(SHIMMER_MARK),
        )];
    }
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut run = String::new();
    let mut run_color = None;
    for (i, ch) in chars.iter().enumerate() {
        let color = band_color(frame, i, chars.len(), base, highlight);
        if run_color.is_some_and(|c| c != color) {
            spans.push(Span::styled(
                std::mem::take(&mut run),
                style.fg(run_color.unwrap_or(base)),
            ));
        }
        run_color = Some(color);
        run.push(*ch);
    }
    spans.push(Span::styled(run, style.fg(run_color.unwrap_or(base))));
    spans
}

/// The color of character `index` of a label `len` long on frame `frame`,
/// from `base` toward `highlight` where the band falls.
pub fn shimmer_color(
    frame: usize,
    index: usize,
    len: usize,
    base: (u8, u8, u8),
    highlight: (u8, u8, u8),
) -> (u8, u8, u8) {
    let Color::Rgb(r, g, b) = band_color(
        frame,
        index,
        len,
        Color::Rgb(base.0, base.1, base.2),
        Color::Rgb(highlight.0, highlight.1, highlight.2),
    ) else {
        return base;
    };
    (r, g, b)
}

/// The color of character `index` on frame `frame`, as the quad stores it.
#[must_use]
pub fn shimmer_rgba(
    frame: usize,
    index: usize,
    len: usize,
    base: [u8; 4],
    highlight: [u8; 4],
) -> [u8; 4] {
    let (r, g, b) = shimmer_color(
        frame,
        index,
        len,
        (base[0], base[1], base[2]),
        (highlight[0], highlight[1], highlight[2]),
    );
    [r, g, b, base[3]]
}

/// Where the band sits on `frame` over `len` characters: its center,
/// counted from `BAND_RADIUS` before the first character, and how far it
/// travels before the rest.
fn band_at(frame: usize, len: usize) -> (usize, usize) {
    let travel = len + 2 * BAND_RADIUS;
    let cycle = travel + REST_FRAMES * CHARS_PER_FRAME;
    ((frame * CHARS_PER_FRAME) % cycle, travel)
}

/// The color of one character. Named colors that RGB cannot stand for
/// light fully or not at all.
fn band_color(frame: usize, index: usize, len: usize, base: Color, highlight: Color) -> Color {
    let (step, travel) = band_at(frame, len);
    let distance = (index + BAND_RADIUS).abs_diff(step);
    let levels = BAND_RADIUS + 1;
    if step >= travel || distance > BAND_RADIUS {
        return base;
    }
    let lit = levels - distance;
    match rgb(base).zip(rgb(highlight)) {
        Some((from, to)) => mix(from, to, (lit, levels)),
        None if 2 * lit >= levels => highlight,
        None => base,
    }
}

/// Frames one pass of the band over `text` takes, from entering on its
/// left to leaving on its right, for a sweep shown once: frames `0` to
/// this, not included.
#[must_use]
pub fn shimmer_pass_frames(text: &str) -> usize {
    (text.chars().count() + 2 * BAND_RADIUS).div_ceil(CHARS_PER_FRAME)
}

/// `color` as red, green and blue, when it has a fixed value.
pub(crate) const fn rgb(color: Color) -> Option<(u8, u8, u8)> {
    match color {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        Color::White => Some((255, 255, 255)),
        Color::Gray => Some((192, 192, 192)),
        Color::DarkGray => Some((128, 128, 128)),
        Color::Black => Some((0, 0, 0)),
        _ => None,
    }
}

/// The color `part / whole` of the way from `from` to `to`, `part` at most
/// `whole`.
pub(crate) fn mix(from: (u8, u8, u8), to: (u8, u8, u8), (part, whole): (usize, usize)) -> Color {
    let channel = |a: u8, b: u8| {
        let (a, b) = (usize::from(a), usize::from(b));
        let value = if b >= a {
            a + (b - a) * part / whole
        } else {
            a - (a - b) * part / whole
        };
        // Between `a` and `b`, so always a valid channel.
        u8::try_from(value).unwrap_or(u8::MAX)
    };
    Color::Rgb(
        channel(from.0, to.0),
        channel(from.1, to.1),
        channel(from.2, to.2),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Color = Color::Rgb(100, 100, 100);
    const LIGHT: Color = Color::Rgb(250, 250, 250);

    fn text(spans: &[Span<'_>]) -> String {
        spans.iter().map(|s| s.content.as_ref()).collect()
    }

    fn colors(spans: &[Span<'_>]) -> Vec<Color> {
        spans
            .iter()
            .flat_map(|s| {
                let fg = s.style.fg.unwrap_or(Color::Reset);
                std::iter::repeat_n(fg, s.content.chars().count())
            })
            .collect()
    }

    #[test]
    fn keeps_the_text_on_every_frame() {
        for frame in 0..40 {
            let spans = shimmer_spans("Thinking…", frame, Style::default(), (BASE, LIGHT));
            assert_eq!(text(&spans), "Thinking…");
        }
    }

    #[test]
    fn band_peaks_at_its_center_and_moves() {
        let at = |frame| {
            colors(&shimmer_spans(
                "abcdefgh",
                frame,
                Style::default(),
                (BASE, LIGHT),
            ))
        };
        // The center lands on a character when `frame * CHARS_PER_FRAME`
        // is that character's index plus the radius. It then moves on by
        // `CHARS_PER_FRAME`.
        let on = |index: usize| (index + BAND_RADIUS) / CHARS_PER_FRAME;
        let first = at(on(1));
        assert_eq!(first[1], LIGHT);
        assert_eq!(first[1 + BAND_RADIUS + 1], BASE);
        let next = at(on(1) + 1);
        assert_eq!(next[1 + CHARS_PER_FRAME], LIGHT);
        assert_ne!(next[1], LIGHT);
    }

    #[test]
    fn rests_unlit_between_passes() {
        let travel = "abc".chars().count() + 2 * BAND_RADIUS;
        let resting = travel.div_ceil(CHARS_PER_FRAME);
        let spans = shimmer_spans("abc", resting, Style::default(), (BASE, LIGHT));
        assert!(colors(&spans).iter().all(|c| *c == BASE));
        assert_eq!(spans.len(), 1);
    }

    #[test]
    fn one_pass_lights_the_text_until_its_last_frame() {
        let pass = shimmer_pass_frames("abc");
        let lit = |frame| {
            colors(&shimmer_spans(
                "abc",
                frame,
                Style::default(),
                (BASE, LIGHT),
            ))
            .iter()
            .any(|c| *c != BASE)
        };
        assert!(lit(0), "the band enters at once");
        assert!(lit(pass - 1));
        assert!(!lit(pass), "and has left after the pass");
    }

    #[test]
    fn named_colors_without_rgb_still_light_the_band() {
        // Center on the character at index 1.
        let frame = (1 + BAND_RADIUS) / CHARS_PER_FRAME;
        let spans = shimmer_spans(
            "abcdef",
            frame,
            Style::default(),
            (Color::Blue, Color::Cyan),
        );
        let colors = colors(&spans);
        assert_eq!(colors[1], Color::Cyan);
        assert_eq!(colors[1 + BAND_RADIUS + 1], Color::Blue);
    }

    #[test]
    fn empty_text_has_no_spans() {
        assert!(shimmer_spans("", 3, Style::default(), (BASE, LIGHT)).is_empty());
    }

    /// Every frame of a pass and its rest, held or not, is as wide as the
    /// plain text and takes `style` with only its colors changed, so the
    /// band never adds weight, cells or spacing that would move the text.
    #[test]
    fn only_the_colors_change_on_every_frame() {
        use ratatui::style::Modifier;
        let label = "Working on it…";
        let bold = Style::default().add_modifier(Modifier::BOLD | Modifier::ITALIC);
        let styles = [bold, bold.underline_color(Color::Red)];
        let plain = Span::styled(label, bold).width();
        let frames = shimmer_pass_frames(label) + REST_FRAMES + 1;
        for held in [false, true] {
            let _hold = hold_glyphs(held);
            for style in styles {
                for frame in 0..frames {
                    let spans = shimmer_spans(label, frame, style, (BASE, LIGHT));
                    let width: usize = spans.iter().map(Span::width).sum();
                    assert_eq!(width, plain, "frame {frame}, held {held}");
                    for span in &spans {
                        let colorless = Style {
                            fg: style.fg,
                            bg: style.bg,
                            underline_color: style.underline_color,
                            ..span.style
                        };
                        assert_eq!(colorless, style, "frame {frame}, held {held}");
                    }
                }
            }
        }
    }
}
