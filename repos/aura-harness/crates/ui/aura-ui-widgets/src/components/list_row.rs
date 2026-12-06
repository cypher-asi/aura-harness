//! One row of a list panel: an icon column, a name cut to fit with an
//! optional badge and detail, and a time or code at the right end, on
//! the row's selected, hovered or plain colors.

use super::row_badge::{RowBadge, RowCloud, MIN_NAME_BESIDE_BADGE};
use super::{AgentButton, AgentRowEnd};
use crate::animation::AURA_WIDTH;
use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub use cells::{
    as_content, cell_style, centred_icon, chat_content, content_face, content_text, fill_style,
    is_centred_icon, is_content, list_primary, list_secondary, CellState, CellStyle,
};
pub(crate) use cells::{CONTENT_MARK, ICON_MARK, TERMINAL_MARK};

fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// The blank a list row starts with, inside the panel's border.
const INSET: &str = " ";

/// Columns of [`INSET`]: where a row's icon column starts, and the blank
/// a row's time or code leaves before the right border. The design
/// system's token ([`crate::design::ROW_INSET`]).
pub const ROW_INSET: usize = crate::design::ROW_INSET;

// The icon column is as wide as the aura ring, which the design system
// names its icon column.
const _: () = assert!(AURA_WIDTH == crate::design::ICON_COLUMNS && INSET.len() == ROW_INSET);

/// What sits in the icon column of a projects-list row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusIcon {
    glyph: String,
    color: Color,
    /// Centred across the icon column by a front end that draws icons
    /// ([`Self::hosted`])
    centred: bool,
}

impl StatusIcon {
    pub fn new(glyph: &str, color: Color) -> Self {
        Self {
            glyph: glyph.to_string(),
            color,
            centred: false,
        }
    }

    /// The same icon, marked to be centred across the icon column
    /// ([`ICON_MARK`]) when the front end draws icons itself (`icons`)
    /// and the glyph is one column wide and not an icon's private-use
    /// character: an icon is drawn across both cells already, so a dot or
    /// a mark lines up with the chevron above or below it.
    #[must_use]
    pub fn hosted(mut self, icons: bool) -> Self {
        let mut chars = self.glyph.chars();
        let one = match (chars.next(), chars.next()) {
            (Some(c), None) => c.width() == Some(1) && aura_ui::icon::Icon::from_char(c).is_none(),
            _ => false,
        };
        self.centred = icons && one;
        self
    }

    /// Whether the glyph is marked to be centred ([`Self::hosted`]).
    #[must_use]
    pub const fn is_centred(&self) -> bool {
        self.centred
    }

    /// What the icon column shows.
    #[must_use]
    pub fn glyph(&self) -> &str {
        &self.glyph
    }

    /// The glyph's color.
    #[must_use]
    pub const fn color(&self) -> Color {
        self.color
    }

    /// `style` for the glyph, carrying [`ICON_MARK`] when it is centred,
    /// for a front end that draws icons to centre it across the column.
    #[must_use]
    pub fn mark(&self, style: Style) -> Style {
        if self.centred {
            style.underline_color(ICON_MARK)
        } else {
            style
        }
    }

    /// The glyph's span in `style`, carrying [`ICON_MARK`] when centred.
    fn span(self, style: Style) -> Span<'static> {
        let style = self.mark(style);
        Span::styled(self.glyph, style)
    }
}

/// The icon column of a [`list_row`]: the inset, the glyph, and the pad
/// that brings the column to [`AURA_WIDTH`] plus the space before the
/// name. `fill` is the row's background, when it has one. The glyph keeps
/// its own color and stays off the content face, so a chevron can turn.
pub fn icon_lead(icon: StatusIcon, fill: Style) -> Vec<Span<'static>> {
    let icon_width = display_width(&icon.glyph);
    let icon_pad = AURA_WIDTH.saturating_sub(icon_width) + crate::design::ICON_GAP;
    let color = icon.color;
    vec![
        Span::styled(INSET, fill),
        icon.span(fill.fg(color)),
        Span::styled(" ".repeat(icon_pad), fill),
    ]
}

/// ` icon name      time `, filled with the row's background (if it has
/// one) from one panel border to the other. The icon column is wide enough
/// for the aura ring, so names line up whatever icon a row shows. `depth`
/// indents the row two columns per level.
pub fn list_row<'a>(
    width: usize,
    depth: usize,
    icon: StatusIcon,
    name: &str,
    cell: CellStyle,
    time: Option<&str>,
) -> Line<'a> {
    list_row_with_detail(width, depth, icon, (name, None), cell, time)
}

/// Most rows a wrapped name takes ([`wrap_name`]): a longer one is cut on
/// the last with `…`, so one long title never takes over a list.
pub const MAX_NAME_ROWS: usize = 4;

/// Columns a time at a row's right end takes as [`format_ago`] writes it
/// (`now`, `59m`, `23h`), with its blanks. A wrapped name keeps clear of
/// them on every row, so it wraps the same whatever the time says.
pub const TIME_COLUMNS: usize = 5;

/// `name`, its line breaks as spaces, wrapped at word boundaries to the
/// columns a [`list_row`] `width` wide gives a name `depth` levels in,
/// with `end` columns kept clear at the right ([`TIME_COLUMNS`] beside a
/// time): at least one row, at most [`MAX_NAME_ROWS`]. With no columns
/// to wrap in it is one row, which the row cuts.
#[must_use]
pub fn wrap_name(width: usize, depth: usize, name: &str, end: usize) -> Vec<String> {
    let columns = width.saturating_sub(ROW_INSET + 2 * depth + AURA_WIDTH + 1 + end);
    wrap_title(name, columns, MAX_NAME_ROWS)
}

/// `text`, its line breaks as spaces, wrapped at word boundaries into
/// rows at most `columns` wide: at least one row, at most `max_rows`,
/// the last cut with `…` when more is left. With no columns it is one
/// row, uncut.
#[must_use]
pub fn wrap_title(text: &str, columns: usize, max_rows: usize) -> Vec<String> {
    let mut rows = if columns == 0 {
        Vec::new()
    } else {
        super::info::wrap(text, columns)
    };
    if columns == 0 || rows.is_empty() {
        return vec![truncate_record_info(text, usize::MAX)];
    }
    if rows.len() > max_rows.max(1) {
        let rest = rows.split_off(max_rows.max(1) - 1).join(" ");
        rows.push(truncate_record_info(&rest, columns));
    }
    rows
}

/// The rows of a [`list_row`] whose name wraps onto `names`
/// ([`wrap_name`]): the first with its icon and `time`, then each further
/// one under where the name starts, on the same fill and in its style.
pub fn wrapped_list_row<'a>(
    width: usize,
    depth: usize,
    icon: StatusIcon,
    names: &[String],
    cell: CellStyle,
    time: Option<&str>,
) -> Vec<Line<'a>> {
    let first = names.first().map_or("", String::as_str);
    let mut lines = vec![list_row(width, depth, icon, first, cell, time)];
    let fill = cell
        .bg
        .map_or_else(Style::default, |bg| Style::default().bg(bg));
    let lead = format!(
        "{INSET}{}{}",
        "  ".repeat(depth),
        " ".repeat(AURA_WIDTH + 1)
    );
    let lead_width = display_width(&lead);
    // The same columns the first row gives its name, time included. A
    // right inset the first row does not have cuts a full line with `…`
    // while the next line still carries the rest of the name.
    let end_width = display_width(&AgentRowEnd::time(time).text(false));
    for name in names.iter().skip(1) {
        let name = truncate_record_info(name, width.saturating_sub(lead_width + end_width));
        let padding = width.saturating_sub(lead_width + display_width(&name));
        lines.push(Line::from(vec![
            Span::styled(lead.clone(), fill),
            Span::styled(name, fill.patch(cell.text)),
            Span::styled(" ".repeat(padding), fill),
        ]));
    }
    lines
}

/// [`list_row`] with an optional `detail` drawn muted after the name. The
/// detail is cut first when the row is too narrow, and dropped when fewer
/// than four columns are left for it.
pub fn list_row_with_detail<'a>(
    width: usize,
    depth: usize,
    icon: StatusIcon,
    (name, detail): (&str, Option<&str>),
    cell: CellStyle,
    time: Option<&str>,
) -> Line<'a> {
    list_row_ending(
        width,
        depth,
        icon,
        (name, detail),
        cell,
        &AgentRowEnd::time(time),
    )
}

/// [`list_row_with_detail`] ending in `end` instead of a time, as roster
/// rows end in their abbreviation.
pub fn list_row_ending<'a>(
    width: usize,
    depth: usize,
    icon: StatusIcon,
    (name, detail): (&str, Option<&str>),
    cell: CellStyle,
    end: &AgentRowEnd<'_>,
) -> Line<'a> {
    let fill = cell
        .bg
        .map_or_else(Style::default, |bg| Style::default().bg(bg));
    let indent = Span::styled(format!("{INSET}{}", "  ".repeat(depth)), fill);
    let label = RowLabel {
        name,
        badge: None,
        detail,
    };
    indented_row(width, indent, icon, label, cell, (end, None), (&[], false))
}

/// [`list_row`] for an agent in a project's tree: indented by `guides`,
/// the lines from the agent that spawned it, drawn in their color. A
/// spawn with no icon has its elbow run on through the icon column. The
/// `badge`, if any, is drawn right after the name (see [`RowBadge`]). The
/// `buttons`, each with its color, are drawn left of `end`, the time,
/// where `agent_button_offset` says they are, as their icons when `icons`
/// ([`AgentButton::drawn`]). `cloud`, if any, is drawn into `end`'s cloud
/// column ([`AgentRowEnd::with_cloud`]).
pub fn tree_row<'a>(
    width: usize,
    (guides, color): (&str, Color),
    icon: StatusIcon,
    (name, badge): (&str, Option<RowBadge<'_>>),
    mut cell: CellStyle,
    end: (&AgentRowEnd<'_>, Option<RowCloud<'_>>),
    buttons: (&[(AgentButton, Style)], bool),
) -> Line<'a> {
    let fill = cell
        .bg
        .map_or_else(Style::default, |bg| Style::default().bg(bg));
    let icon = if icon.glyph.is_empty() && !guides.is_empty() {
        cell.icon = None;
        StatusIcon::new(&"─".repeat(AURA_WIDTH), color)
    } else {
        icon
    };
    let indent = Span::styled(format!("{INSET}{guides}"), fill.fg(color));
    let label = RowLabel {
        name,
        badge,
        detail: None,
    };
    indented_row(width, indent, icon, label, cell, end, buttons)
}

/// The text of a projects-list row: its name, then an optional badge and
/// an optional muted detail.
#[derive(Debug, Clone, Copy)]
struct RowLabel<'a> {
    name: &'a str,
    badge: Option<RowBadge<'a>>,
    detail: Option<&'a str>,
}

fn indented_row<'a>(
    width: usize,
    indent: Span<'a>,
    icon: StatusIcon,
    label: RowLabel<'_>,
    cell: CellStyle,
    end: (&AgentRowEnd<'_>, Option<RowCloud<'_>>),
    buttons: (&[(AgentButton, Style)], bool),
) -> Line<'a> {
    let fill = cell
        .bg
        .map_or_else(Style::default, |bg| Style::default().bg(bg));
    let icon_width = display_width(&icon.glyph);
    let icon_pad = AURA_WIDTH.saturating_sub(icon_width) + 1;
    let end = end_spans(end, buttons, cell, fill);
    let end_width: usize = end.iter().map(Span::width).sum();
    let text_width = width.saturating_sub(indent.width() + icon_width + icon_pad + end_width);
    let icon_color = cell.icon.unwrap_or(icon.color);
    let mut spans = vec![
        indent,
        icon.span(fill.fg(icon_color)),
        Span::styled(" ".repeat(icon_pad), fill),
    ];
    spans.extend(label_spans(label, text_width, cell, fill));
    spans.extend(end);
    Line::from(spans)
}

/// What a row draws right of its label: its buttons, as their icons when
/// `icons`, then `end`'s cloud column with `cloud` in it, its time and its
/// code.
fn end_spans<'a>(
    (end, cloud): (&AgentRowEnd<'_>, Option<RowCloud<'_>>),
    (buttons, icons): (&[(AgentButton, Style)], bool),
    cell: CellStyle,
    fill: Style,
) -> Vec<Span<'a>> {
    // Buttons sit just left of the cloud, time and code, laid out from the
    // same pieces as `agent_button_offset`. Rows without buttons keep the
    // same cloud, time and code, so none moves when the pointer comes.
    // Each is the design system's button in the style it was given, on
    // the row's fill unless that style lights it.
    let mut spans: Vec<Span<'a>> = buttons
        .iter()
        .map(|&(button, style)| Span::styled(button.button().text(icons), fill.patch(style)))
        .collect();
    // A short code is right-aligned in its column: the blanks go before
    // the cloud, which stays beside the code.
    let pad = end.code_pad();
    if !pad.is_empty() {
        spans.push(Span::styled(pad, fill));
    }
    let column = end.cloud_cell();
    if !column.is_empty() {
        let (text, color) = cloud.map_or(("", cell.time), |cloud| (cloud.text, cloud.color));
        let text = truncate_record_info(text, display_width(&column) - 1);
        let pad = display_width(&column).saturating_sub(1 + display_width(&text));
        spans.push(Span::styled(
            format!(" {text}{}", " ".repeat(pad)),
            fill.fg(color),
        ));
    }
    spans.push(Span::styled(
        end.time_cell(!buttons.is_empty()),
        fill.fg(cell.time),
    ));
    // The code keeps the time's color on the row's fill, so it stays on
    // selected and hovered rows. No span at all without a code column.
    spans.extend(end.code_spans(fill.fg(cell.time)));
    spans
}

/// A row's name, badge, detail and padding, filling the `text_width`
/// columns between its icon and its buttons.
fn label_spans<'a>(
    label: RowLabel<'_>,
    text_width: usize,
    cell: CellStyle,
    fill: Style,
) -> Vec<Span<'a>> {
    // The badge's columns come out of the name's, so a long name is cut
    // and the badge still shows; a row too narrow for both drops it. A row
    // narrower than its fixed parts has no name columns at all.
    let badge = label
        .badge
        .filter(|badge| text_width >= badge.width() + MIN_NAME_BESIDE_BADGE);
    let badge_width = badge.map_or(0, |badge| badge.width());
    let name_width = text_width.saturating_sub(badge_width);
    let name = truncate_agent_name(label.name, name_width);
    let rest = name_width.saturating_sub(display_width(&name));
    let detail = label
        .detail
        .filter(|detail| !detail.is_empty() && rest >= 4)
        .map(|detail| format!("  {}", truncate_record_info(detail, rest - 2)))
        .unwrap_or_default();
    let padding = rest.saturating_sub(display_width(&detail));
    let mut spans = vec![Span::styled(name, fill.patch(cell.text))];
    if let Some(badge) = badge {
        let content = cell.text.underline_color == Some(CONTENT_MARK);
        spans.extend(badge.spans(fill, content));
    }
    spans.extend([
        Span::styled(detail, fill.fg(cell.time)),
        Span::styled(" ".repeat(padding), fill),
    ]);
    spans
}

/// `now`, `5m`, `3h`, `2d`, `6w`: how long before `now_ms` `then_ms` was.
pub fn format_ago(then_ms: u64, now_ms: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    const WEEK: u64 = 7 * DAY;
    let secs = now_ms.saturating_sub(then_ms) / 1000;
    match secs {
        s if s < MINUTE => "now".to_string(),
        s if s < HOUR => format!("{}m", s / MINUTE),
        s if s < DAY => format!("{}h", s / HOUR),
        s if s < WEEK => format!("{}d", s / DAY),
        s => format!("{}w", s / WEEK),
    }
}

/// The agent's name cut to `max_width` columns, ending in `…` when cut.
/// No room at all means no name, not even the ellipsis, so a row narrower
/// than its fixed parts is never wider than the row.
fn truncate_agent_name(name: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if display_width(name) <= max_width {
        return name.to_string();
    }
    let mut truncated = String::new();
    let mut width = 0;
    for c in name.chars() {
        let char_width = c.width().unwrap_or(1);
        if width + char_width >= max_width {
            break;
        }
        truncated.push(c);
        width += char_width;
    }
    format!("{truncated}…")
}

/// Fit `info` into `max_width` display columns on a single line.
///
/// Control characters (including newlines) are folded into spaces so a
/// row can never spill onto a second line, and truncation is measured in
/// display width so wide (CJK/emoji) characters never split mid-glyph.
pub fn truncate_record_info(info: &str, max_width: usize) -> String {
    let mut single_line = String::with_capacity(info.len());
    let mut last_was_space = true;
    for c in info.chars() {
        if c.is_whitespace() || c.is_control() {
            if !last_was_space {
                single_line.push(' ');
                last_was_space = true;
            }
        } else {
            single_line.push(c);
            last_was_space = false;
        }
    }
    let single_line = single_line.trim_end();

    if max_width == 0 || single_line.is_empty() {
        return String::new();
    }
    if display_width(single_line) <= max_width {
        return single_line.to_string();
    }

    let budget = max_width - 1;
    let mut truncated = String::new();
    let mut width = 0;
    for c in single_line.chars() {
        let char_width = c.width().unwrap_or(0);
        if width + char_width > budget {
            break;
        }
        truncated.push(c);
        width += char_width;
    }
    format!("{}…", truncated.trim_end())
}

mod cells;
#[cfg(test)]
mod tests;
