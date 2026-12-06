//! The Chat panel: the conversation, the terminal, and the other chat
//! tabs under its header bar.

mod avatar_links;
pub(super) mod avatars;
mod below;
mod copies;
mod jump_light;
mod links;
mod live_tail;
mod prose;
mod rows;
mod terminal;
mod text_area;
mod visible;
mod waiting;

use super::chrome::{render_body_block, render_scrollbar, scrollbar_track, ScrollView};
use super::detail::detail_header;
use super::header::{self, HeaderInfo, PanelHeader};
use super::side_list::render_empty;
use super::tabs::Tabs;
use super::text::Measure;
use crate::{
    app::{
        scrollbar::{ScrollTarget, ScrollbarArea},
        ChatTab, HoverTarget, Pane, TitleStyle,
    },
    App, Theme,
};
use aura_ui_widgets::zui_look::cell_lines;
use live_tail::{live_tail, LiveTail};
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};
use rows::{render_chat_lines, ChatRows};

pub(crate) use live_tail::format_elapsed;
pub(super) use prose::{pack_prose, prose_columns};
pub(super) use text_area::{chat_text_column, terminal_text_area, TextInset};

/// Render the Chat panel: a CHAT | TERMINAL | GRAPH header bar over the
/// conversation, the terminal (its commands and output, then its prompt),
/// or the flow between the agent and the agents it spawned. While a record, file, process or
/// the run graph covers the body, the bar names it. BENCH shows a
/// benchmark, or the form that sets one up, under a bar with no tabs.
pub(super) fn render_chat_panel(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) {
    let hosted = app.host_chrome();
    let panel = area;
    let (bar, area) = header::split(area, hosted);
    if let Some((title, info)) = detail_header(app, theme) {
        render_detail_bar(frame, app, (panel, bar), (&title, info), theme);
    } else if let Some((title, info)) = member_chat_header(app, theme) {
        render_member_bar(frame, app, (panel, bar), (&title, info), theme);
    } else {
        render_tab_bar(frame, app, (panel, bar), theme);
    }

    // An app showing nothing shows none of the agent's tabs either.
    let empty = app.app_empty();
    if !empty && render_other_tab(frame, area, app, theme) {
        return;
    }

    let Some(body) = render_body_block(frame, area, hosted, theme) else {
        return;
    };

    let terminal = app.terminal_pane() && !empty;
    let padded = terminal_text_area(body, text_inset(app, terminal));
    app.set_chat_width(padded.width);
    if app.terminal_inline() {
        terminal::render_terminal(frame, (area, body, padded), app, theme);
        return;
    }
    let (column, gutter) = chat_column(padded, terminal);
    app.set_chat_text_area(column);

    if empty {
        clear_chat_rows(app, padded);
        render_empty(frame, padded, &app.app_empty_message(), theme);
    } else {
        let tail = if terminal {
            LiveTail::default()
        } else {
            live_tail(app, column.width, theme)
        };
        if !render_waiting(frame, app, padded, (terminal, &tail), theme) {
            let place = ChatPlace {
                area,
                body,
                padded,
                column,
                gutter,
            };
            render_conversation(frame, app, place, (terminal, &tail), theme);
        }
    }
}

/// Whose text the body shows: the `terminal`'s, a channel's chat while
/// the open channel's coordinator is on screen, else an agent's chat.
fn text_inset(app: &App, terminal: bool) -> TextInset {
    if terminal {
        TextInset::Terminal
    } else if app.coordinated_channel().is_some() {
        TextInset::Channel
    } else {
        TextInset::Agent
    }
}

/// Where the chat panel's conversation goes: the panel `area`, its
/// `body`, the text area `padded` in it, and the `column` the rows are
/// laid out in with the `gutter` of avatars left of it.
#[derive(Clone, Copy)]
struct ChatPlace {
    area: Rect,
    body: Rect,
    padded: Rect,
    column: Rect,
    gutter: u16,
}

/// Draw the conversation and its `tail` into `place`, hand it to the
/// front end when it draws the chat (not the `terminal`), and draw the
/// scrollbar beside it.
fn render_conversation(
    frame: &mut Frame,
    app: &mut App,
    place: ChatPlace,
    (terminal, tail): (bool, &LiveTail),
    theme: &Theme,
) {
    let ChatPlace {
        area,
        body,
        padded,
        column,
        gutter,
    } = place;
    // The rows run down to the line under the body: the gap under the
    // chat's end is its runway, part of what scrolls (`app/runway.rs`).
    let rows = render_chat_lines(frame, (body, column, gutter), app, theme, tail);
    if app.host_chat() && !terminal {
        let place = crate::app::HandOver {
            body,
            text: column,
            gutter,
            first: rows.first,
        };
        let handed = crate::app::HandedTail {
            lines: &tail.lines,
            thought: (tail.thought_row).map(|toggle| crate::view::chat::ThoughtRow {
                row: toggle.row,
                block: toggle.block,
            }),
            tool: (tail.tool_row).map(|toggle| crate::view::chat::ToolRow {
                row: toggle.row,
                block: toggle.block,
            }),
        };
        app.hand_over_chat(frame.buffer_mut(), place, handed, theme);
    }
    render_chat_scroll(frame, app, (area, padded), &rows, theme);
}

/// The column the conversation's rows are laid out in, inside `padded`,
/// and the gutter left of it for the avatars beside each group's header;
/// the terminal pane keeps none.
const fn chat_column(padded: Rect, terminal: bool) -> (Rect, u16) {
    if terminal {
        (padded, 0)
    } else {
        text_area::chat_column(padded)
    }
}

/// The chat bar's expand button in `cell`, drawn as the header's small
/// [`crate::components::Button`] ([`header::ExpandButton::button`]).
fn expand_button(app: &App, cell: Option<Rect>) -> header::ExpandButton {
    header::ExpandButton {
        expanded: app.chat_expanded(),
        hovered: app.hover() == Some(HoverTarget::ExpandChat),
        cell,
    }
}

/// The chat panel's header over a channel member's own chat: the
/// member's name, its code, role and the channel's `#slug`, and the close
/// button that goes back to the channel's chat. `None` elsewhere.
///
/// ```text
/// │ CHAT │ TERMINAL │ REVIEWER    RE36 · agent · #zode │ ⤢  ✕ │
/// ```
fn member_chat_header(app: &App, theme: &Theme) -> Option<(String, Option<HeaderInfo>)> {
    // The front end's bar leaves out the channel's `#slug`.
    let (name, about) = app.member_chat_heading(!app.host_chrome())?;
    let short = app
        .member_chat()
        .and_then(|member| member.code.clone())
        .unwrap_or_default();
    let info = HeaderInfo {
        text: about,
        short,
        color: theme.colors.muted,
    };
    Some((name, Some(info)))
}

/// The bar naming the record, file, process or graph covering the body.
fn render_detail_bar(
    frame: &mut Frame,
    app: &mut App,
    (panel, bar): (Rect, Rect),
    (title, info): (&str, Option<HeaderInfo>),
    theme: &Theme,
) {
    let hosted = app.host_chrome();
    let expand = Some(expand_button(app, header::expand_cell(bar, true)));
    if !hosted {
        app.set_detail_close_area(header::close_cell(bar));
        app.set_chat_expand_area(header::expand_cell(bar, true));
    }
    let header = PanelHeader::<()> {
        tabs: Tabs::untabbed(bar.width),
        title: Some(super::detail::bar_title(app, title)),
        info,
        close: Some(app.hover() == Some(HoverTarget::CloseDetail)),
        expand,
        scope: None,
        hosted,
    };
    header::show(frame, app, (Pane::Chat, panel, bar), &header, theme);
}

/// CHAT | TERMINAL beside a channel member's name, with the close button
/// that goes back to the channel's chat. The tabs stop before the close
/// button and the expand button beside it, so a click lands on a tab.
fn render_member_bar(
    frame: &mut Frame,
    app: &mut App,
    (panel, bar): (Rect, Rect),
    (title, info): (&str, Option<HeaderInfo>),
    theme: &Theme,
) {
    let hosted = app.host_chrome();
    let tabs = member_tabs_width(bar);
    let expand = Some(expand_button(app, header::expand_cell(bar, true)));
    if !hosted {
        app.set_chat_tabs_area(Rect { width: tabs, ..bar });
        app.set_detail_close_area(header::close_cell(bar));
        app.set_chat_expand_area(header::expand_cell(bar, true));
    }
    let hovered = match app.hover() {
        Some(HoverTarget::ChatTab(tab)) => Some(tab),
        _ => None,
    };
    let header = PanelHeader {
        tabs: Tabs::new(app.chat_tab_layout(tabs), Some(app.chat_tab()), hovered),
        title: Some(super::detail::bar_title(app, title)),
        info,
        close: Some(app.hover() == Some(HoverTarget::CloseDetail)),
        expand,
        scope: None,
        hosted,
    };
    let agent = header::AgentBar {
        plan: app.header_plan().is_some(),
        title: TitleStyle::AgentHeader,
        end: app.bar_end(),
    };
    header::show_agent(
        frame,
        app,
        (Pane::Chat, panel, bar),
        (&header, agent),
        theme,
    );
}

/// Columns the member chat's tabs take. The close button and the expand
/// button beside it, with the divider before them, sit at the bar's end:
/// the tabs end on that divider, the column before the first button.
fn member_tabs_width(bar: Rect) -> u16 {
    [header::expand_cell(bar, true), header::close_cell(bar)]
        .into_iter()
        .flatten()
        .map(|cell| cell.x.saturating_sub(bar.x))
        .min()
        .unwrap_or(bar.width)
}

/// The CHAT | TERMINAL | GRAPH tab bar, titled with the name of what the
/// app shows when it has one.
fn render_tab_bar(frame: &mut Frame, app: &mut App, (panel, bar): (Rect, Rect), theme: &Theme) {
    let hosted = app.host_chrome();
    let tabs = header::tabs_beside_expand(bar);
    let expand = Some(expand_button(app, header::expand_cell(bar, false)));
    if !hosted {
        app.set_chat_tabs_area(Rect { width: tabs, ..bar });
        app.set_chat_expand_area(header::expand_cell(bar, false));
    }
    let hovered = match app.hover() {
        Some(HoverTarget::ChatTab(tab)) => Some(tab),
        _ => None,
    };
    let app_title = app.app_chat_title();
    // The front end's bar ends in the PLAN button rather than the
    // channel's name.
    let channel_name = hosted && app.channel_app();
    let (title, info) = match &app_title {
        Some((name, about)) => (
            name.as_deref().map(header::Title::Name),
            Some(about)
                .filter(|about| !about.trim().is_empty() && !channel_name)
                .map(|about| HeaderInfo {
                    text: about.clone(),
                    short: String::new(),
                    color: theme.colors.muted,
                }),
        ),
        None => (None, None),
    };
    let header = PanelHeader {
        tabs: Tabs::new(app.chat_tab_layout(tabs), Some(app.chat_tab()), hovered),
        title,
        info,
        close: None,
        expand,
        scope: None,
        hosted,
    };
    let agent = header::AgentBar {
        plan: app.header_plan().is_some(),
        title: TitleStyle::Boxed,
        end: app.bar_end(),
    };
    header::show_agent(
        frame,
        app,
        (Pane::Chat, panel, bar),
        (&header, agent),
        theme,
    );
}

/// Draw the benchmark, the flow or the run log when one of them takes the
/// body; returns whether one did.
fn render_other_tab(frame: &mut Frame, area: Rect, app: &mut App, theme: &Theme) -> bool {
    if app.bench_draws_center() {
        super::benchmarks::render_benchmarks(frame, area, app, theme);
        return true;
    }
    if app.workflow_draws_center() {
        super::workflow_canvas::render_workflow(frame, area, app, theme);
        return true;
    }
    if matches!(app.chat_tab(), ChatTab::Graph | ChatTab::Time) {
        super::flow::render_flow(frame, area, app, theme);
        return true;
    }
    if app.chat_tab() == ChatTab::Log {
        super::run_log::render_run_log(frame, area, app, theme);
        return true;
    }
    if app.chat_tab() == ChatTab::Swarm {
        super::swarm::render_swarm(frame, area, app, theme);
        return true;
    }
    false
}

/// Forget the conversation's images, copy buttons and rows while `padded`
/// shows none.
fn clear_chat_rows(app: &mut App, padded: Rect) {
    app.set_chat_images(Vec::new());
    app.set_chat_code_copies(Vec::new());
    app.clear_chat_links();
    app.set_chat_rows(Some((padded, 0)));
}

/// Draw the loading line while the agent's history is on its way (after a
/// moment, then saying what for), an empty channel's welcome, or that the
/// chat is empty, while there is no conversation to show; returns whether
/// there was none.
fn render_waiting(
    frame: &mut Frame,
    app: &mut App,
    padded: Rect,
    (terminal, tail): (bool, &LiveTail),
    theme: &Theme,
) -> bool {
    if !terminal && app.chat_loading() {
        // The agent's history is on its way: neither the welcome text nor
        // a partial chat, which would flash before the real one.
        clear_chat_rows(app, padded);
        waiting::render_waiting_line(frame, app, padded, false, theme);
        return true;
    }
    if app.pane_is_empty() && tail.lines.is_empty() {
        clear_chat_rows(app, padded);
        match app.channel_welcome() {
            Some(welcome) => {
                let measure = Measure::prose(app.prose_measure()).with_icons(app.host_icons());
                let prose = super::channel_welcome::render_channel_welcome(
                    frame,
                    padded,
                    (&welcome, measure),
                    theme,
                );
                app.set_prose_rows(prose);
            }
            None => {
                waiting::render_waiting_line(frame, app, padded, terminal, theme);
            }
        }
        return true;
    }
    false
}

/// Draw the chat's scrollbar and the count of lines below, and hand the
/// pointer the scrollbar to drag.
fn render_chat_scroll(
    frame: &mut Frame,
    app: &mut App,
    (area, padded): (Rect, Rect),
    rows: &ChatRows,
    theme: &Theme,
) {
    let view = ScrollView {
        total: rows.total,
        visible: rows.visible,
        first: rows.first,
    };
    render_scrollbar(frame, area, padded, view, theme);
    let last = view.total.saturating_sub(view.visible);
    let scrollbar = chat_scrollbar(ScrollTarget::Chat, (area, padded), view, last);
    app.set_chat_scrollbar(scrollbar, frame.buffer_mut());
    // Blank rows under the end are no lines to scroll down to.
    let below = app.scroll_offset().saturating_sub(rows.blank);
    render_lines_below_hint(frame, area, below, theme);
}

/// The scrollbar [`render_scrollbar`] draws on the chat panel `panel`
/// beside the text in `rows` for `view`, as the pointer drags it to
/// scroll `target` as far as its first row `last`.
pub(super) fn chat_scrollbar(
    target: ScrollTarget,
    (panel, rows): (Rect, Rect),
    view: ScrollView,
    last: usize,
) -> Option<ScrollbarArea> {
    scrollbar_track(panel, rows, view).map(|track| ScrollbarArea {
        target,
        track,
        total: view.total,
        visible: view.visible,
        first: view.first,
        last,
        open: track.height,
        margin: track.x.saturating_sub(rows.right()),
    })
}

/// `↓ 42 lines below` on the chat panel's bottom border while scrolled up.
fn render_lines_below_hint(frame: &mut Frame, panel: Rect, below: usize, theme: &Theme) {
    if below == 0 || panel.width < 4 || panel.height < 2 {
        return;
    }
    let label = format!(
        " ↓ {below} line{} below ",
        if below == 1 { "" } else { "s" }
    );
    let border_row = Rect {
        x: panel.x + 1,
        y: panel.y + panel.height - 1,
        width: panel.width - 2,
        height: 1,
    };
    let hint =
        Line::from(Span::styled(label, Style::default().fg(theme.colors.muted))).right_aligned();
    cell_lines::paragraph(frame.buffer_mut(), border_row, hint, (0, false));
}
