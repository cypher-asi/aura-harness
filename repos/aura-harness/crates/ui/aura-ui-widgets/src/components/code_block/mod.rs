//! Code block component with syntax highlighting.
//!
//! Renders fenced code blocks with language labels, borders, and syntax
//! highlighting. Highlighting and its palette live in
//! [`super::syntax`]; a block is highlighted top to bottom so multi-line
//! constructs (block comments, strings, embedded CSS) keep their colors,
//! and what it was highlighted as is kept for the next layout (see
//! [`super::syntax::highlight_later`]).

use super::copy_button::{CopyButton, CopyVariant};
use super::syntax::{self, highlight_line, plain_spans, role_spans, syntax_for_token};
use crate::design::{self, ButtonSize};
use crate::themes::Theme;
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use std::ops::Range;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

mod growing;

pub use growing::GrowingCodeBlock;

/// Get a human-readable label for a language.
fn get_language_label(lang: &str) -> &'static str {
    match lang.to_lowercase().as_str() {
        "rust" | "rs" => "Rust",
        "python" | "py" => "Python",
        "javascript" | "js" => "JavaScript",
        "typescript" | "ts" => "TypeScript",
        "jsx" => "JSX",
        "tsx" => "TSX",
        "go" | "golang" => "Go",
        "bash" | "sh" | "shell" | "zsh" => "Shell",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "html" => "HTML",
        "css" => "CSS",
        "sql" => "SQL",
        "markdown" | "md" => "Markdown",
        "c" => "C",
        "cpp" | "c++" | "cxx" => "C++",
        "java" => "Java",
        "ruby" | "rb" => "Ruby",
        "php" => "PHP",
        "swift" => "Swift",
        "kotlin" | "kt" => "Kotlin",
        "scala" => "Scala",
        "haskell" | "hs" => "Haskell",
        "elixir" | "ex" => "Elixir",
        "erlang" | "erl" => "Erlang",
        "clojure" | "clj" => "Clojure",
        "lua" => "Lua",
        "r" => "R",
        "powershell" | "ps1" => "PowerShell",
        "dockerfile" => "Dockerfile",
        "makefile" | "make" => "Makefile",
        "xml" => "XML",
        "graphql" | "gql" => "GraphQL",
        // Other known syntaxes use their own name; unknown ones are "Code".
        _ => syntax_for_token(lang).map_or("Code", |syntax| syntax.name.as_str()),
    }
}

/// Parsed code block ready for rendering.
#[derive(Debug, Clone)]
pub struct CodeBlock {
    /// Language identifier (e.g., "rust", "python")
    pub language: String,
    /// Code content lines
    pub lines: Vec<String>,
}

impl CodeBlock {
    /// Create a new code block.
    #[must_use]
    pub fn new(language: impl Into<String>, content: impl Into<String>) -> Self {
        let content = content.into();
        let lines: Vec<String> = content.lines().map(untabbed).collect();
        Self {
            language: language.into(),
            lines,
        }
    }

    /// Render the code block as styled lines, at most `max_width` display
    /// columns wide. A line too long for the box wraps onto the rows
    /// below it, so text never runs into or past the right border.
    #[must_use]
    pub fn render(&self, theme: &Theme, max_width: usize) -> Vec<Line<'static>> {
        self.layout(theme, max_width, None).0
    }

    /// [`Self::render`] with a [`copy_button`] at the right end of the top
    /// border, for a caller that acts on a click there. A short block is
    /// widened to make room for it, as far as `max_width` allows; when the
    /// button still does not fit it is left out.
    ///
    /// Returns the lines and the columns the button takes on the first of
    /// them, counted from the box's left edge, when it was drawn. `hosted`
    /// draws the button's icon as the front end's own.
    #[must_use]
    pub fn render_copyable(
        &self,
        theme: &Theme,
        max_width: usize,
        hosted: bool,
    ) -> (Vec<Line<'static>>, Option<Range<usize>>) {
        self.layout(theme, max_width, Some(hosted))
    }

    fn layout(
        &self,
        theme: &Theme,
        max_width: usize,
        copyable: Option<bool>,
    ) -> (Vec<Line<'static>>, Option<Range<usize>>) {
        let roles =
            syntax_for_token(&self.language).and_then(|syntax| syntax::roles(syntax, &self.lines));
        let widest = self.lines.iter().map(|line| display_width(line)).max();
        let frame = CodeBox::new(&self.language, widest.unwrap_or(0), max_width, copyable);
        let (top, button) = frame.top(theme);
        let mut result: Vec<Line<'static>> = vec![top];
        for (i, line) in self.lines.iter().enumerate() {
            let spans = match roles.as_deref().and_then(|roles| roles.get(i)) {
                Some(roles) => role_spans(line, roles, theme),
                None => plain_spans(line, theme),
            };
            frame.push_rows(&mut result, &spans, theme);
        }
        result.push(frame.bottom(theme));
        (result, button)
    }
}

/// `line` as a code block lays it out: tabs take a column each in width
/// counts but several on screen, so they are laid out as spaces.
fn untabbed(line: &str) -> String {
    line.replace('\t', "    ")
}

/// The box a code block is drawn in: the label of its language, whether
/// its top border carries the [`copy_button`] (`Some(hosted)`), and the
/// columns of text between its borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CodeBox {
    label: &'static str,
    copyable: Option<bool>,
    inner: usize,
}

impl CodeBox {
    /// The box of `language` lines whose widest takes `widest` columns:
    /// its text plus a border and a space on each side, wide enough for
    /// what its top border carries, and at most `max_width`.
    fn new(language: &str, widest: usize, max_width: usize, copyable: Option<bool>) -> Self {
        let label = get_language_label(language);
        let label_width = display_width(label) + 2;
        let top_width = if copyable.is_some() {
            label_width + display_width(&copy_button(false)) + 1
        } else {
            label_width + 2
        };
        let inner = widest
            .max(top_width)
            .min(max_width.saturating_sub(4))
            .max(1);
        Self {
            label,
            copyable,
            inner,
        }
    }

    /// The top border, and the columns the button takes when it is drawn.
    fn top(self, theme: &Theme) -> (Line<'static>, Option<Range<usize>>) {
        top_border(self.label, self.inner + 4, self.copyable, theme)
    }

    /// Add the rows of a line highlighted as `spans`, each padded to the
    /// box.
    fn push_rows(self, out: &mut Vec<Line<'static>>, spans: &[Span<'static>], theme: &Theme) {
        let border = Style::default().fg(theme.colors.faint);
        let rows = split_columns(spans, self.inner);
        let last = rows.len().saturating_sub(1);
        for (i, (row, used)) in rows.into_iter().enumerate() {
            // A row whose line goes on below pads with the wrap mark,
            // so a copy can tell it from a line that ends there.
            let pad = if i < last { WRAP_PAD } else { ' ' };
            let mut line = vec![Span::styled("│ ", border)];
            line.extend(row);
            line.push(Span::raw(
                pad.to_string().repeat(self.inner.saturating_sub(used)),
            ));
            line.push(Span::styled(format!("{pad}│"), border));
            out.push(Line::from(line));
        }
    }

    fn bottom(self, theme: &Theme) -> Line<'static> {
        let border = Style::default().fg(theme.colors.faint);
        Line::from(vec![
            Span::styled("╰", border),
            Span::styled("─".repeat(self.inner + 2), border),
            Span::styled("╯", border),
        ])
    }
}

/// The copy button a copyable code block, or a boot console's header,
/// carries: the design system's labelled [`CopyButton`], small.
pub const CODE_COPY: CopyButton = CopyButton::new(CopyVariant::Labeled, ButtonSize::Small);

/// What [`CODE_COPY`] writes at rest: the copy icon, [`aura_ui::icon::Icon::hosted`]
/// when the front end draws icons itself, and `Copy`, centred in the
/// room `✓  Copied` takes. It takes the same columns either way, and in
/// either state.
#[must_use]
pub fn copy_button(hosted: bool) -> String {
    CODE_COPY.text(hosted)
}

/// A `box_width` wide top border: `╭─ Label ───╮`, with the
/// [`copy_button`] before its right corner when `copyable` and there is
/// room (`╭─ Label ── ⧉  Copy ─╮`), and plain when even the label does not
/// fit. Returns the columns the button takes, when drawn.
fn top_border(
    label: &str,
    box_width: usize,
    copyable: Option<bool>,
    theme: &Theme,
) -> (Line<'static>, Option<Range<usize>>) {
    let border = Style::default().fg(theme.colors.faint);
    let muted = Style::default().fg(theme.colors.muted);
    let label_str = format!(" {label} ");
    let label_width = display_width(&label_str);
    // `╭─`, the label, at least one `─`, the button, then `─╮`
    let button = copyable.map(copy_button);
    let button_width = button.as_deref().map_or(0, display_width);
    if let Some(button) = button.filter(|_| label_width + button_width + 5 <= box_width) {
        let fill = box_width - label_width - button_width - 4;
        let start = 2 + label_width + fill;
        let line = Line::from(vec![
            Span::styled("╭─", border),
            Span::styled(label_str, muted),
            Span::styled("─".repeat(fill), border),
            Span::styled(button, design::button_text(theme)),
            Span::styled("─╮", border),
        ]);
        return (line, Some(start..start + button_width));
    }
    let line = if label_width + 3 <= box_width {
        Line::from(vec![
            Span::styled("╭─", border),
            Span::styled(label_str, muted),
            Span::styled("─".repeat(box_width - label_width - 3), border),
            Span::styled("╮", border),
        ])
    } else {
        Line::from(Span::styled(
            format!("╭{}╮", "─".repeat(box_width.saturating_sub(2))),
            border,
        ))
    };
    (line, None)
}

/// Pads the right edge of a code row whose line wraps onto the row below.
/// It shows as a blank, but marks the row on screen so copied text can
/// join the line back up.
const WRAP_PAD: char = '\u{a0}';

/// Where a code block's frame sits in selected rows.
#[derive(Debug, Clone, Copy)]
enum Frame<'a> {
    /// Its rows start with this (an indent, or the gutter it is drawn in)
    /// before the left border
    At(&'a str),
    /// The selection holds no corner to place it by: the left border is
    /// a row's first non-blank
    Loose,
}

/// A code block's top or bottom border, and the frame it places.
#[derive(Debug, Clone, Copy)]
enum Edge<'a> {
    Top(Frame<'a>),
    Bottom(Frame<'a>),
}

/// Selected screen rows with code block frames taken off: border rows
/// dropped, the `│ ` and ` │` around each code row cut, and a code line
/// wrapped over several rows joined back into one.
///
/// Only rows inside a frame are cut: below a top border `╭─`, above a
/// bottom border `╰─`, or, when the selection holds neither, rows that
/// show a frame's right side `│`. Each is cut where its frame's corner
/// sits, so a gutter the block is drawn in goes too. Tables (`┌`, `├`)
/// and quote bars are left as they are.
///
/// The first and last rows may be cut short by where the selection starts
/// and ends, so either may miss one side of its frame.
#[must_use]
pub fn unframe_code(rows: &[String]) -> Vec<String> {
    let last = rows.len().saturating_sub(1);
    let edges: Vec<Option<Edge<'_>>> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| frame_edge(row, i == 0, i == last))
        .collect();
    let frames = frames_of(rows, &edges);
    let mut lines: Vec<String> = Vec::with_capacity(rows.len());
    let mut joining = false;
    for (i, (row, edge)) in rows.iter().zip(&edges).enumerate() {
        if edge.is_some() {
            joining = false;
            continue;
        }
        let code = frames[i].and_then(|frame| code_row(row, frame, i == 0, i == last));
        match code {
            Some((text, wraps)) => {
                match lines.last_mut().filter(|_| joining) {
                    Some(open) => open.push_str(text),
                    None => lines.push(text.to_owned()),
                }
                joining = wraps;
            }
            None => {
                lines.push(row.clone());
                joining = false;
            }
        }
    }
    lines
}

/// The frame each of `rows` is inside, given the borders among them.
fn frames_of<'a>(rows: &[String], edges: &[Option<Edge<'a>>]) -> Vec<Option<Frame<'a>>> {
    let mut frames = vec![None; edges.len()];
    if edges.iter().all(Option::is_none) {
        // Selected inside one block, as its right border shows; a table's
        // rows end in `│` too, but cross its junctions.
        let framed = rows.iter().any(|row| row.ends_with('│'))
            && !rows
                .iter()
                .any(|row| row.contains(['┼', '├', '┤', '┬', '┴', '┌', '└']));
        if framed {
            frames.fill(Some(Frame::Loose));
        }
        return frames;
    }
    // Below a top border until its bottom one.
    let mut open = None;
    for (frame, edge) in frames.iter_mut().zip(edges) {
        match edge {
            Some(Edge::Top(at)) => open = Some(*at),
            Some(Edge::Bottom(_)) => open = None,
            None => *frame = open,
        }
    }
    // Above a bottom border whose top is not selected.
    let mut closing = None;
    for (frame, edge) in frames.iter_mut().zip(edges).rev() {
        match edge {
            Some(Edge::Bottom(at)) => closing = Some(*at),
            Some(Edge::Top(_)) => closing = None,
            None => *frame = frame.or(closing),
        }
    }
    frames
}

/// `row` as a code block's top or bottom border, whole or cut short by
/// the selection when it is the `first` or `last` row.
fn frame_edge(row: &str, first: bool, last: bool) -> Option<Edge<'_>> {
    if let Some(at) = row.find('╭') {
        let rest = &row[at..];
        if rest.starts_with("╭─") && (rest.ends_with('╮') || last) {
            return Some(Edge::Top(Frame::At(&row[..at])));
        }
    }
    if let Some(at) = row.find('╰') {
        let rest = &row[at..];
        if rest.chars().all(|c| matches!(c, '╰' | '─' | '╯')) && (rest.ends_with('╯') || last)
        {
            return Some(Edge::Bottom(Frame::At(&row[..at])));
        }
    }
    // Selected from inside a border, past its left corner.
    let text = row.trim_start();
    if first && text.contains('─') {
        if text.ends_with('╮') {
            return Some(Edge::Top(Frame::Loose));
        }
        if text.ends_with('╯') && text.chars().all(|c| matches!(c, '─' | '╯')) {
            return Some(Edge::Bottom(Frame::Loose));
        }
    }
    None
}

/// The code in `row` of `frame`, and whether its line wraps onto the next
/// row. A `first` row may miss its left side and a `last` its right.
fn code_row<'a>(
    row: &'a str,
    frame: Frame<'_>,
    first: bool,
    last: bool,
) -> Option<(&'a str, bool)> {
    let after_indent = match frame {
        Frame::At(indent) => row.strip_prefix(indent),
        Frame::Loose => Some(row.trim_start()),
    };
    let left = after_indent.and_then(|text| text.strip_prefix("│ "));
    let inner = left.unwrap_or(row);
    let right = inner.strip_suffix('│').and_then(|rest| {
        let text = rest.trim_end_matches(WRAP_PAD);
        if text.len() < rest.len() {
            Some((text, true))
        } else {
            rest.strip_suffix(' ').map(|text| (text.trim_end(), false))
        }
    });
    match (left.is_some(), right) {
        (true, Some(code)) => Some(code),
        (false, Some(code)) if first => Some(code),
        (true, None) if last => Some((inner.trim_end_matches(WRAP_PAD), false)),
        _ => None,
    }
}

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// `spans` cut into rows of at most `width` display columns (at least
/// one), each with the columns it takes. A character never straddles two
/// rows: a wide one that does not fit starts the next. An empty line is
/// one empty row.
fn split_columns(spans: &[Span<'_>], width: usize) -> Vec<(Vec<Span<'static>>, usize)> {
    let width = width.max(1);
    let mut rows = Vec::new();
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for span in spans {
        let mut piece = String::new();
        for c in span.content.chars() {
            let w = UnicodeWidthChar::width(c).unwrap_or(0);
            if used + w > width && used > 0 {
                if !piece.is_empty() {
                    row.push(Span::styled(std::mem::take(&mut piece), span.style));
                }
                rows.push((std::mem::take(&mut row), used));
                used = 0;
            }
            piece.push(c);
            used += w;
        }
        if !piece.is_empty() {
            row.push(Span::styled(piece, span.style));
        }
    }
    rows.push((row, used.min(width)));
    rows
}

/// Syntax-highlight one line of `language` source (a name such as
/// `rust` or an extension such as `rs`), without the code block frame or
/// any earlier lines for context. Unknown languages come back in plain
/// foreground.
#[must_use]
pub fn highlight_code_line(language: &str, line: &str, theme: &Theme) -> Vec<Span<'static>> {
    match syntax_for_token(language) {
        Some(syntax) => highlight_line(syntax, line, theme),
        None => vec![Span::styled(
            line.to_string(),
            Style::default().fg(theme.colors.foreground),
        )],
    }
}

#[cfg(test)]
mod tests;
