//! The conversation's rows: where everything falls in the whole chat,
//! which rows are on screen, and what is drawn over them.

use super::avatar_links::avatar_links;
use super::avatars::paint_avatars;
use super::below::{hand_over_scroll, BelowRow};
use super::links;
use super::live_tail::LiveTail;
use super::prose::{pack_prose_mapped, prose_columns, ColumnMap};
use super::visible::{NextRow, VisibleRows};
use crate::renderer::chat_lines::ChatLineCache;
use crate::renderer::text::Measure;
use crate::{
    app::{CodeCopyHit, HoverTarget, ImageHit, LinkHit, ProseRow, ToggleRow, ToggleTarget},
    App, Theme,
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Line, widgets::Paragraph, Frame};

/// The prose rows packed into a proportional face, by their row on
/// screen, with where each one's columns went.
type PackedRows = Vec<(usize, ColumnMap)>;

/// How the chat's rows fell in the last frame.
pub(super) struct ChatRows {
    /// Rows in the whole conversation, the gap after its end and any
    /// blank rows kept for a message just sent included
    pub(super) total: usize,
    /// First row on screen
    pub(super) first: usize,
    /// Blank rows after the conversation's last line, which the count of
    /// lines below leaves out
    pub(super) blank: usize,
}

/// Draw the rows of the conversation that fall in `padded` at the current
/// scroll position, cloning only those rows out of the line cache, then
/// `tail` a blank row below them. With smooth scrolling on, the row below
/// `padded` is drawn on its own too, and `body` is what the front end
/// slides. The `gutter` columns left of `padded` hold the avatars.
pub(super) fn render_chat_lines(
    frame: &mut Frame,
    (body, padded, gutter): (Rect, Rect, u16),
    app: &mut App,
    theme: &Theme,
    tail: &LiveTail,
) -> ChatRows {
    let spinner = app.spinner_char();
    let hovered_activity = hovered_activity(app);
    let measure = Measure::prose(app.prose_measure()).with_icons(app.host_icons());
    let layout = layout_rows(app, padded, (measure, spinner), theme, tail);
    let height = padded.height as usize;
    let smooth = app.smooth_scroll();
    let rows = height + usize::from(smooth);
    let (visible, next) = visible_rows(
        app,
        &layout,
        (rows, padded),
        (tail, hovered_activity),
        theme,
    );
    let (fade, packed) = draw_visible(
        frame,
        app,
        (body, padded, gutter),
        (visible, &layout),
        (measure, theme),
    );
    mark_rows(
        frame.buffer_mut(),
        (app, theme),
        (&layout, &packed),
        (body, padded),
    );
    let chat_rows = layout.chat_rows();
    app.set_chat_images(layout.image_hits);
    app.set_chat_code_copies(layout.code_hits);
    if smooth {
        let below = BelowRow {
            next,
            measure,
            gutter,
            fade,
        };
        let start = chat_rows.first;
        hand_over_scroll(frame, app, (body, padded, start), below, theme);
    }
    chat_rows
}

/// The step or group header under the pointer, if any.
fn hovered_activity(app: &App) -> Option<ToggleTarget> {
    match app.hover() {
        Some(HoverTarget::Activity(target)) => Some(target),
        _ => None,
    }
}

/// Gather the `rows` of the cached blocks and of `tail` that fall on
/// screen, and take out the one below `padded`.
fn visible_rows(
    app: &mut App,
    layout: &RowLayout,
    (rows, padded): (usize, Rect),
    (tail, hovered_activity): (&LiveTail, Option<ToggleTarget>),
    theme: &Theme,
) -> (VisibleRows, NextRow) {
    let (_, cache, _) = app.chat_line_cache();
    let mut visible = VisibleRows::new(layout.start, rows);
    visible.push_blocks(cache, layout.gap, hovered_activity, theme);
    let tail_hover = (layout.tail_gap, layout.tail_toggle, hovered_activity);
    visible.push_tail(tail, tail_hover, theme);
    let next = visible.take_next(padded.height as usize, padded.width);
    (visible, next)
}

/// Draw the `visible` rows into `padded` with their prose packed and the
/// avatars beside the headers in the `gutter`, those that link handed to
/// `app` with their sender's link from `layout`, then fade the chat in
/// while it waits; returns how far it has faded in, and where each packed
/// row's columns went.
fn draw_visible(
    frame: &mut Frame,
    app: &mut App,
    (body, padded, gutter): (Rect, Rect, u16),
    (visible, layout): (VisibleRows, &RowLayout),
    (measure, theme): (Measure, &Theme),
) -> (Option<(usize, usize)>, PackedRows) {
    let VisibleRows {
        lines,
        prose,
        avatar_rows,
        ..
    } = visible;
    let (prose, packed) = draw_rows(frame, padded, (lines, prose), measure);
    app.set_prose_rows(prose);
    paint_avatars(frame.buffer_mut(), (padded, gutter), &avatar_rows, theme);
    let column = (padded, gutter);
    let edges = avatar_rows.iter().map(|&(row, (edge, _))| (row, edge));
    let avatars = avatar_links(&layout.senders, edges, column, layout.start);
    app.set_avatar_links(avatars, frame.buffer_mut());
    // A chat that waited for its history fades in from the background.
    // Only colours change, so the prose rows read above stay valid, and
    // it comes before the smooth scroll takes its print of the body.
    let fade = app.chat_fading().filter(|_| !app.terminal_pane());
    if let Some(progress) = fade {
        crate::animation::fade_area(frame.buffer_mut(), body, progress, theme);
    }
    (fade, packed)
}

/// Light the rows of the block a jump went to, those on screen, across
/// the chat's `body`, in the selection's colours.
fn light_jumped(
    buffer: &mut Buffer,
    layout: &RowLayout,
    (body, height): (Rect, usize),
    theme: &Theme,
) {
    let Some((first, rows)) = layout.flash else {
        return;
    };
    let start = layout.start;
    let lit = first.max(start)..(first + rows).min(start + height);
    let style = Style::default()
        .bg(theme.colors.selection)
        .fg(theme.colors.on_selection);
    for row in lit {
        let Ok(y) = u16::try_from(row - start) else {
            continue;
        };
        let area = Rect {
            y: body.y.saturating_add(y),
            height: 1,
            ..body
        }
        .intersection(body);
        buffer.set_style(area, style);
    }
}

/// Light the row under the pointer and the block a jump went to, then
/// place the links on the rows on screen.
fn mark_rows(
    buffer: &mut Buffer,
    (app, theme): (&mut App, &Theme),
    (layout, packed): (&RowLayout, &[(usize, ColumnMap)]),
    (body, padded): (Rect, Rect),
) {
    let height = padded.height as usize;
    highlight_hovered(buffer, app.hover(), layout, (padded, height), theme);
    let start = layout.start;
    super::copies::paint_code_copies(buffer, app, &layout.code_hits, (padded, start), theme);
    light_jumped(buffer, layout, (body, height), theme);
    place_links(buffer, app, (layout, packed), (padded, height));
}

/// Put the links of the rows on screen where they were drawn, underline
/// the one the pointer is on, and hand them to `app` for the pointer.
fn place_links(
    buffer: &mut Buffer,
    app: &mut App,
    (layout, packed): (&RowLayout, &[(usize, ColumnMap)]),
    (padded, height): (Rect, usize),
) {
    let shown = links::place(&layout.link_hits, packed, (layout.start, height));
    links::underline_hovered(buffer, &shown, app.hover(), (padded, layout.start));
    app.set_chat_links(shown, buffer);
}

/// Where the chat's blocks and its live tail fall in the whole
/// conversation, and where it is scrolled to.
struct RowLayout {
    /// Image thumbnails, `line` counted from the conversation's first row
    image_hits: Vec<ImageHit>,
    /// Code blocks' copy buttons, `line` counted from the first row
    code_hits: Vec<CodeCopyHit>,
    /// Rows of links, `line` counted from the first row, on the grid
    link_hits: Vec<LinkHit>,
    /// The links of the senders' names on the headers, among `link_hits`
    senders: Vec<LinkHit>,
    /// The working line's row, which opens the turn's records
    tail_toggle: Option<ToggleRow>,
    /// Blank rows between the conversation and the live tail
    tail_gap: usize,
    /// Blank rows between two blocks
    gap: usize,
    /// Rows in the whole conversation, up to its end and the blank rows
    /// after it: its gap, and any kept for a message just sent
    total: usize,
    /// First row on screen
    start: usize,
    /// Blank rows after the conversation's last line
    blank: usize,
    /// The rows of the block a jump lit, while it is: its first row and
    /// how many
    flash: Option<(usize, usize)>,
}

/// Bring the line cache up to date with the chat as wide as `padded`;
/// returns whether every row moved and the blank rows above each block.
fn update_cache(
    app: &mut App,
    padded: Rect,
    (measure, spinner): (Measure, &str),
    theme: &Theme,
) -> (bool, usize) {
    let codes = std::sync::Arc::clone(app.agent_codes());
    let frame = app.animation_frame();
    let (shown, cache, groups) = app.chat_line_cache();
    cache.set_agent_codes(&codes);
    cache.set_frame(frame);
    let width = padded.width as usize;
    let reflowed = cache.update(shown, (width, measure), theme, spinner, &groups);
    (reflowed, cache.block_gap())
}

/// Bring the line cache up to date, lay out where its blocks and `tail`
/// fall, and scroll the chat to fit.
fn layout_rows(
    app: &mut App,
    padded: Rect,
    (measure, spinner): (Measure, &str),
    theme: &Theme,
    tail: &LiveTail,
) -> RowLayout {
    let jump = app.pending_chat_jump();
    let lit = app.chat_flash();
    let (reflowed, gap) = update_cache(app, padded, (measure, spinner), theme);
    let (_, cache, _) = app.chat_line_cache();
    let jump = jump.and_then(|key| cache.row_of(key, gap).map(|(row, _)| (key, row)));
    let flash = jump
        .map(|(key, _)| key)
        .or(lit)
        .and_then(|key| cache.row_of(key, gap));
    let mut hits = BlockHits::collect(cache, gap);
    // The working line has its gap above it as a block does, at the
    // chat's top too when no block is shown.
    let tail_gap = if tail.lines.is_empty() { 0 } else { gap };
    let tail_start = hits.message_rows + tail_gap;
    let tail_toggle = push_tail_toggles(&mut hits.toggle_rows, app, tail, tail_start);
    // The conversation ends a gap under its last row: scrolled to the
    // bottom, that row is a gap over the body's last, and scrolled up,
    // the gap scrolls away as any row does (`app/sent_top.rs` adds blank
    // rows under it for a message just sent).
    let last = tail_start + tail.lines.len();
    let content = if last > 0 { last + gap } else { 0 };
    let height = padded.height as usize;
    if let Some((key, row)) = jump {
        app.land_chat_jump(key, row, (content, height));
    }
    let (total, start) = app.fit_chat_scroll(crate::app::ChatFit {
        content,
        height,
        reflowed,
        gap,
    });
    app.note_chat_times(&(start..start + height));
    let blank = total.saturating_sub(last);
    app.set_chat_layout(hits.toggle_rows, start);
    app.set_chat_rows(Some((padded, start)));
    RowLayout {
        image_hits: hits.image_hits,
        code_hits: hits.code_hits,
        link_hits: hits.link_hits,
        senders: hits.senders,
        tail_toggle,
        tail_gap,
        gap,
        total,
        start,
        blank,
        flash,
    }
}

impl RowLayout {
    /// How the chat's rows fell, for the scrollbar and the count of lines
    /// below.
    const fn chat_rows(&self) -> ChatRows {
        ChatRows {
            total: self.total,
            first: self.start,
            blank: self.blank,
        }
    }
}

/// What the cached blocks hold that the pointer acts on, counted from
/// the conversation's first row.
struct BlockHits {
    toggle_rows: Vec<ToggleRow>,
    image_hits: Vec<ImageHit>,
    code_hits: Vec<CodeCopyHit>,
    link_hits: Vec<LinkHit>,
    senders: Vec<LinkHit>,
    /// Rows the blocks take, the gap above each included
    message_rows: usize,
}

impl BlockHits {
    fn collect(cache: &ChatLineCache, gap: usize) -> Self {
        let mut toggle_rows = Vec::new();
        let mut image_hits = Vec::new();
        let mut code_hits = Vec::new();
        let mut link_hits: Vec<LinkHit> = Vec::new();
        let mut senders = Vec::new();
        let mut message_rows = 0;
        for block in cache.blocks() {
            message_rows += gap;
            toggle_rows.extend(block.toggles.iter().map(|toggle| ToggleRow {
                line: message_rows + toggle.line,
                ..*toggle
            }));
            image_hits.extend(block.images.iter().map(|hit| ImageHit {
                line: message_rows + hit.line,
                ..*hit
            }));
            code_hits.extend(block.codes.iter().map(|hit| CodeCopyHit {
                line: message_rows + hit.line,
                ..hit.clone()
            }));
            // Numbered across the chat, so hovering one link lights up
            // its rows and not another block's link of the same number.
            let shift = (message_rows, 0, LinkHit::numbers(&link_hits));
            senders.extend(block.sender_link().map(|hit| hit.clone().moved(shift)));
            link_hits.extend(block.links.iter().map(|hit| hit.clone().moved(shift)));
            message_rows += block.lines.len();
        }
        Self {
            toggle_rows,
            image_hits,
            code_hits,
            link_hits,
            senders,
            message_rows,
        }
    }
}

/// Add the row of `tail` starting at `tail_start` that toggles something,
/// the working line's, and return it.
fn push_tail_toggles(
    toggle_rows: &mut Vec<ToggleRow>,
    app: &App,
    tail: &LiveTail,
    tail_start: usize,
) -> Option<ToggleRow> {
    let tail_toggle = app
        .turn_started_ms()
        .zip(tail.status_row)
        .map(|(started, row)| ToggleRow {
            line: tail_start + row,
            target: ToggleTarget::TurnRecords(started),
            open: false,
        });
    toggle_rows.extend(tail_toggle);
    tail_toggle
}

/// Draw `lines` into `padded`, then pack its `prose` rows; returns what
/// the front end needs of each prose row, and for each packed one, by its
/// row in `lines`, where its columns went.
fn draw_rows(
    frame: &mut Frame,
    padded: Rect,
    (lines, prose): (Vec<Line<'static>>, Vec<(usize, u16)>),
    measure: Measure,
) -> (Vec<ProseRow>, PackedRows) {
    let mut packed = Vec::new();
    let prose_lines: Vec<(usize, u16, Line<'static>)> = prose
        .into_iter()
        .map(|(row, indent)| (row, indent.min(padded.width), lines[row].clone()))
        .collect();
    frame.render_widget(Paragraph::new(lines), padded);
    let buffer = frame.buffer_mut();
    let rows = prose_lines
        .into_iter()
        .map(|(index, indent, line)| {
            #[allow(clippy::cast_possible_truncation)]
            let row = Rect {
                y: padded.y + index as u16,
                height: 1,
                ..padded
            };
            let (width, code) = if measure.is_grid() {
                prose_columns(&line, row)
            } else {
                let (columns, map) = pack_prose_mapped(buffer, &line, (row, indent), measure);
                packed.push((index, map));
                columns
            };
            ProseRow::new(buffer, (row.x, row.y), (width, indent), code)
        })
        .collect();
    (rows, packed)
}

/// Light up the image caption the pointer (`hover`) is on, when it falls
/// in the `height` rows of `padded`.
fn highlight_hovered(
    buffer: &mut Buffer,
    hover: Option<HoverTarget>,
    layout: &RowLayout,
    (padded, height): (Rect, usize),
    theme: &Theme,
) {
    let start = layout.start;
    let hovered_image = match hover {
        Some(HoverTarget::ChatImage(message, index)) => Some((message, index)),
        _ => None,
    };
    if let Some(hit) = layout
        .image_hits
        .iter()
        .find(|hit| hovered_image == Some((hit.message, hit.index)))
    {
        let caption = hit.line + hit.rows - 1;
        if (start..start + height).contains(&caption) {
            let row = Rect {
                x: padded.x + hit.x,
                y: padded.y + u16::try_from(caption - start).unwrap_or(u16::MAX),
                width: hit.width,
                height: 1,
            }
            .intersection(padded);
            crate::renderer::images::highlight_caption(buffer, row, theme);
        }
    }
}
