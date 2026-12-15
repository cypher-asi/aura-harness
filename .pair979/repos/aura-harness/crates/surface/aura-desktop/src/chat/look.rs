//! How the native chat looks: its colors, sizes and spacing, and a doc
//! span as a span of rich text.

use crate::geom::rgba;
use crate::grid::{color, Metrics, Palette};
use crate::text::{Face, Family, RichMetrics, RichSpan};
use crate::theme;
use aura_ui_terminal::components::TaskMark;
use aura_ui_terminal::view::chat::{InputFace, Span, SpanStyle};
use aura_ui_terminal::Theme;
use ratatui::style::Color as TermColor;

/// The theme's colors the chat draws with, as pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatColors {
    /// The agent's text
    pub text: [u8; 4],
    /// The user's text
    pub fg: [u8; 4],
    /// Headers, markers, links, meta
    pub muted: [u8; 4],
    /// Rules, quote bars and the avatars' borders
    pub faint: [u8; 4],
    /// The chat's background, inside an avatar's border
    pub background: [u8; 4],
    /// Code boxes, inline code
    pub surface: [u8; 4],
    /// File cards and image placeholders
    pub card: [u8; 4],
    pub accent: [u8; 4],
    /// Ink on selected text, over the accent
    pub selected_text: [u8; 4],
    pub error: [u8; 4],
    /// A list item's words, its first tier, as TASKS sets them
    pub list_primary: [u8; 4],
    /// What a list says about an item, its second tier: its status, who
    /// and when, as TASKS and the plan row set them
    pub list_secondary: [u8; 4],
    /// The color of each to-do mark, in [`TaskMark::ALL`]'s order
    pub marks: [[u8; 4]; 7],
}

impl ChatColors {
    pub fn of(theme: &Theme, palette: Palette) -> Self {
        let term = |c: TermColor, default| rgba(color(c, default));
        Self {
            text: rgba(palette.text),
            fg: rgba(palette.fg),
            muted: rgba(palette.muted),
            faint: rgba(palette.faint),
            background: rgba(palette.bg),
            surface: term(theme.colors.surface, palette.hover),
            card: rgba(palette.hover),
            accent: rgba(palette.accent),
            selected_text: rgba(palette.on_text_selection),
            error: term(theme.colors.error, palette.accent),
            list_primary: term(theme.colors.list_primary, palette.text),
            list_secondary: term(theme.colors.list_secondary, palette.muted),
            marks: TaskMark::ALL.map(|mark| term(mark.icon(theme).color(), palette.muted)),
        }
    }

    /// The color `mark` is drawn in, as TASKS draws it.
    pub fn mark(&self, mark: TaskMark) -> [u8; 4] {
        (TaskMark::ALL.iter())
            .position(|each| *each == mark)
            .and_then(|at| self.marks.get(at))
            .copied()
            .unwrap_or(self.muted)
    }

    /// A doc color as pixels; `None` is `default`.
    pub fn term(fg: Option<TermColor>, default: [u8; 4]) -> [u8; 4] {
        fg.map_or(default, |fg| {
            rgba(color(fg, crate::geom::Color::from_rgb8(255, 255, 255)))
        })
    }
}

/// Sizes and spacing, in pixels, from the grid's metrics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// The grid's cell
    pub cell_w: f32,
    pub cell_h: f32,
    /// Monospace text
    pub mono: f32,
    /// Prose
    pub prose: f32,
    /// A line of prose
    pub line: f32,
    /// A line of a message's prose: taller than [`Self::line`] when it
    /// must be to keep inline code boxes on adjacent lines apart
    pub message_line: f32,
    /// Between two blocks
    pub gap: f32,
}

impl Spacing {
    pub fn of(metrics: &Metrics) -> Self {
        let (cell_w, cell_h) = (metrics.cell.width, metrics.cell.height);
        Self {
            cell_w,
            cell_h,
            mono: metrics.font_size,
            prose: theme::prose_size(metrics.font_size),
            line: cell_h,
            message_line: theme::chat_line(metrics.font_size).max(cell_h),
            gap: cell_h,
        }
    }

    /// Prose wrapped to `width`.
    pub const fn prose(&self, width: f32) -> RichMetrics {
        RichMetrics {
            size: self.prose,
            line_height: self.line,
            width,
        }
    }

    /// A message's prose wrapped to `width`, on [`Self::message_line`].
    pub const fn message(&self, width: f32) -> RichMetrics {
        RichMetrics {
            line_height: self.message_line,
            ..self.prose(width)
        }
    }

    /// Monospace lines kept whole.
    pub const fn mono(&self) -> RichMetrics {
        RichMetrics {
            size: self.mono,
            line_height: self.cell_h,
            width: f32::INFINITY,
        }
    }
}

/// The face a span is set in: inline code monospace, the rest prose.
pub const fn face_of(style: &SpanStyle) -> Face {
    Face {
        family: if style.code {
            Family::Mono
        } else {
            Family::Sans
        },
        bold: style.bold,
        italic: style.italic,
    }
}

/// `spans` as rich text, `default` the color of spans with none. Inline
/// code with a shade (`design::inline_code`) is boxed; identifiers, which
/// are code with none, are not.
pub fn rich_spans(spans: &[Span], default: [u8; 4]) -> Vec<RichSpan<'_>> {
    spans
        .iter()
        .map(|span| RichSpan {
            text: &span.text,
            face: face_of(&span.style),
            color: ChatColors::term(span.style.fg, default),
            link: span.link,
            boxed: span.style.code && span.style.bg.is_some(),
        })
        .collect()
}

/// One span of `text` in `face` and `color`.
pub const fn plain(text: &str, face: Face, color: [u8; 4]) -> RichSpan<'_> {
    RichSpan {
        text,
        face,
        color,
        link: None,
        boxed: false,
    }
}

/// The prose face.
pub const SANS: Face = Face {
    family: Family::Sans,
    bold: false,
    italic: false,
};

/// How the input's typed text is set: its family, its size and line
/// height, and the ink of a span with no color of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypedLook {
    pub family: Family,
    pub metrics: RichMetrics,
    pub ink: [u8; 4],
}

impl TypedLook {
    /// The look of text typed in `face`. Terminal text takes the grid
    /// brush's own: the monospace face at the grid's size and row, and
    /// the palette's foreground as the default ink, as the prompt, the
    /// commands and their output around it are painted
    /// (`paint::paint_cells`), so what is typed looks like what the
    /// terminal prints. Prose is the chat's, on one unwrapped line.
    pub const fn of(face: InputFace, space: &Spacing, colors: &ChatColors) -> Self {
        match face {
            InputFace::Prose => Self {
                family: Family::Sans,
                metrics: space.prose(f32::INFINITY),
                ink: colors.text,
            },
            InputFace::Terminal => Self {
                family: Family::Mono,
                metrics: space.mono(),
                ink: colors.fg,
            },
        }
    }

    /// `span` as rich text in this look. Terminal text keeps a span's
    /// bold and italic, as the brush does a cell's; prose stays regular.
    pub fn span<'s>(&self, span: &'s Span) -> RichSpan<'s> {
        let face = match self.family {
            Family::Mono => Face {
                family: Family::Mono,
                bold: span.style.bold,
                italic: span.style.italic,
            },
            Family::Sans => SANS,
        };
        plain(&span.text, face, ChatColors::term(span.style.fg, self.ink))
    }

    /// The regular face of this look's family, for the placeholder.
    pub const fn regular(&self) -> Face {
        Face {
            family: self.family,
            bold: false,
            italic: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Metrics;

    fn look(face: InputFace) -> (TypedLook, Metrics, Palette) {
        let theme = Theme::by_name("cyber");
        let palette = Palette::from_theme(&theme);
        let metrics = Metrics::new(14.0);
        let colors = ChatColors::of(&theme, palette);
        (
            TypedLook::of(face, &Spacing::of(&metrics), &colors),
            metrics,
            palette,
        )
    }

    #[test]
    fn terminal_text_is_set_as_the_grid_brush_sets_the_terminals_output() {
        let (look, metrics, palette) = look(InputFace::Terminal);
        assert_eq!(look.family, Family::Mono);
        assert_eq!(look.metrics.size, metrics.font_size);
        assert_eq!(look.metrics.line_height, metrics.cell.height);
        assert_eq!(look.ink, rgba(palette.fg), "the brush's default ink");
        let span = Span {
            text: "ls".to_string(),
            style: SpanStyle {
                bold: true,
                ..SpanStyle::default()
            },
            link: None,
        };
        let rich = look.span(&span);
        assert_eq!(rich.face, Face::mono(true));
        assert_eq!(rich.color, look.ink);
    }

    #[test]
    fn prose_text_keeps_the_chats_face() {
        let (look, metrics, palette) = look(InputFace::Prose);
        assert_eq!(look.family, Family::Sans);
        assert_eq!(look.metrics.size, theme::prose_size(metrics.font_size));
        assert_eq!(look.ink, rgba(palette.text));
        assert_eq!(look.regular(), SANS);
    }

    #[test]
    fn only_inline_code_with_a_shade_is_boxed() {
        let gray = Some(TermColor::Rgb(36, 36, 36));
        let code = SpanStyle {
            code: true,
            bg: gray,
            ..SpanStyle::default()
        };
        let identifier = SpanStyle {
            code: true,
            ..SpanStyle::default()
        };
        let shaded_prose = SpanStyle {
            bg: gray,
            ..SpanStyle::default()
        };
        let spans = [
            Span::plain("gh auth login", code),
            Span::plain("src/lib.rs", identifier),
            Span::plain("words", shaded_prose),
            Span::plain("plain", SpanStyle::default()),
        ];
        let boxed: Vec<bool> = rich_spans(&spans, [0; 4])
            .iter()
            .map(|span| span.boxed)
            .collect();
        assert_eq!(boxed, [true, false, false, false]);
        assert!(!plain("x", SANS, [0; 4]).boxed);
    }

    #[test]
    fn a_messages_line_is_never_shorter_than_the_grids() {
        for size in [8.0, 14.0, 21.0, 40.0] {
            let space = Spacing::of(&Metrics::new(size));
            assert!(space.message_line >= space.line, "{size}");
            assert_eq!(space.message(100.0).line_height, space.message_line);
            assert_eq!(space.message(100.0).size, space.prose);
        }
    }
}
