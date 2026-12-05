//! Simple IRC-style renderer for the terminal UI.

mod activity;
mod agents;
mod app_header;
mod bench_panel;
mod benchmarks;
mod boot;
mod channel_active_card;
mod channel_archive;
mod channel_history;
mod channel_info;
mod channel_info_repo;
mod channel_queue;
mod channel_side;
mod channel_welcome;
mod chat_lines;
mod chat_panel;
mod chrome;
mod columns;
mod command;
mod context_indicator;
mod context_menu;
mod context_popup;
mod day_heading;
mod detail;
mod diff;
mod flow;
mod flow_minimap;
mod flow_timeline;
mod graph;
mod header;
mod held_status;
mod host_links;
mod host_tab;
mod hover_card;
mod hud;
mod images;
mod inbox;
mod input;
mod input_slot;
mod list_drawer;
mod markdown;
mod member_card;
mod member_tooltip;
mod members;
mod memory;
mod mention_menu;
mod merge_runner;
mod modals;
mod overlays;
mod panel_themes;
mod plan_bar;
mod plan_doc;
mod plans;
mod policies;
mod popups;
mod processes;
mod programmed;
mod queue_panel;
mod record_panel;
mod repo_tab;
mod review_bar;
mod run_log;
mod run_output;
mod sandbox;
mod segments;
mod shell;
mod side_list;
mod slash_menu;
mod swarm;
mod tabs;
mod tasks;
mod text;
pub(crate) use text::display_width;
mod todo_drawer;
mod trace_feed;
mod workflow;
mod workflow_canvas;
mod workflow_panel;
mod workflow_run_bar;

#[cfg(test)]
mod bench;
#[cfg(test)]
mod members_bench;
#[cfg(test)]
mod tests;

pub(crate) use crate::components::format_ago;
pub(crate) use chat_lines::doc::DocBuilder;
pub(crate) use chat_lines::senders::{Names, YOU};
pub(crate) use chat_lines::{post_block_key, ChatLineCache, GroupState};
pub(crate) use chat_panel::format_elapsed;
pub(crate) use chrome::pad_sides;
pub(crate) use inbox::thread_body_line_count;
pub(crate) use record_panel::record_line;
pub(crate) use side_list::empty_line;

use columns::{columns, split_right_column};
use panel_themes::PanelThemes;

use crate::components::syntax;
use crate::{app::PanelAreas, App, Theme};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// Columns that text outside the panels keeps from the screen edges.
/// Border glyphs are drawn through the middle of their cell, so text in the
/// outermost column would overhang the panel borders.
pub(super) const EDGE_INSET: u16 = 1;

/// Rows under the panels' bottom borders: the footer's. Every panel ends
/// this many rows above the screen's last, so a front end that frames
/// the grid can keep the space above the panels equal to the space below.
pub const ROWS_UNDER_PANELS: u16 = hud::FOOTER_ROWS;

/// Rows of a block that show more of a part cut short when clicked, each
/// counted from the block's first line.
type MoreRows = Vec<(usize, crate::components::MoreSection)>;

/// `… 340 more lines`, for `hidden` lines cut.
fn more_label(hidden: usize) -> String {
    format!("… {hidden} more lines")
}

fn inset_edges(area: Rect) -> Rect {
    Rect {
        x: area.x.saturating_add(EDGE_INSET),
        width: area.width.saturating_sub(EDGE_INSET * 2),
        ..area
    }
}

/// Where this frame's parts go.
struct FrameLayout {
    header: Rect,
    swarm: Option<Rect>,
    /// The footer lane under the left panel, where the dock's icons sit
    /// level with the model selector under the Chat column
    dock: Option<Rect>,
    right: Option<Rect>,
    /// The Chat column's rows: chat, plan bar, to-do drawer, benchmarks,
    /// queue, input and footer
    chat_column: [Rect; 7],
    /// The footer row under the right column, when it is shown
    under_right: Option<Rect>,
}

/// The red of an agent that errored out, the Stop button's: its row and
/// icon on PROJECTS, its row on a channel's MEMBERS and the errors in its
/// chat all take it, so a failure reads as the button that stops work.
pub(crate) const fn failure_color(theme: &Theme) -> ratatui::style::Color {
    theme.colors.error
}

/// Render the full application UI: the header row, then the panels, with
/// the input at the bottom of the Chat panel and the footer under it. The
/// side columns end level with the input. Each panel draws with its own
/// border choice ([`PanelThemes`]); everything in the Chat column draws
/// as the main panel.
pub fn render(frame: &mut Frame, app: &mut App, theme: &Theme) {
    app.note_theme(theme);
    app.stage_notification();
    app.begin_tab_frame();
    app.begin_side_frame();
    app.begin_copy_frame();
    app.begin_text_fields();
    let colored = syntax::colored();
    let ((), plain) = syntax::noting_plain(|| {
        let layout = frame_layout(frame.area(), app);
        let themes = PanelThemes::new(theme, &layout.chat_column[1..=4]);
        let main = &themes.main;
        app.set_prose_rows(Vec::new());
        app.start_status_frame();
        app.clear_chat_scroll();
        app.clear_list_bands();
        app.clear_panel_scrollbars();
        app.clear_fold_controls();
        app.set_context_ring_area(None);
        app.set_context_indicator(None);
        app.clear_shell_areas();
        let panels = (layout.swarm, layout.chat_column[0], layout.right);
        let chat = render_content_panels(frame, panels, app, &themes);
        app.set_input_slot(input_slot::input_slot(app, &layout.chat_column, chat));
        if let Some(dock) = layout.dock {
            shell::dock::render(frame, dock, app, theme);
        }
        app.capture_list_bands(frame.buffer_mut());
        // After the panels, which start this frame's clickable areas afresh.
        app_header::render_header(frame, layout.header, app, theme);
        render_chat_overlays(frame, chat, app, main);
        render_below_chat(frame, &layout, app, main);
        popups::render(frame, chat, app, main);
        modals::render_modal_layer(frame, app, main);
        popups::render_over_modal(frame, app, main);
        drop_covered(frame, app);
        agents::place_search_cursor(frame, app);
    });
    app.drew_plain_code(plain.then_some(colored));
    // The right column slides on: draw the next frame too.
    if app.side_sliding() {
        app.request_redraw();
    }
}

/// Lay out the header row, the side columns and the Chat column's rows. A
/// front end that draws the chrome shows the header's contents in its own
/// top bar, so the header gets no row then. The side columns end level
/// with the Chat panel, so the footer sits under the Chat column alone.
fn frame_layout(area: Rect, app: &App) -> FrameLayout {
    let hosted = app.host_chrome();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(u16::from(!hosted)), Constraint::Min(3)])
        .split(area);
    let content = inset_edges(rows[1]);

    let above_footer = |side: Rect| Rect {
        height: side.height.saturating_sub(hud::FOOTER_ROWS),
        ..side
    };
    // The input grows upward as it wraps inside the Chat column, so its
    // height comes from where the columns fall.
    let (swarm, column, right) = columns(content, app);
    let (swarm, dock) = match swarm.map(|side| shell::dock::split(side, hud::FOOTER_ROWS)) {
        Some((panel, dock)) => (Some(panel), dock),
        None => (None, None),
    };
    let chat_column = chat_column_rows(content, column, app);
    let under_right = right.map(|side| Rect {
        y: side.bottom().saturating_sub(hud::FOOTER_ROWS),
        height: hud::FOOTER_ROWS.min(side.height),
        ..side
    });

    // The panels' outer borders run through the middle of `content`'s
    // edge columns, so the header keeps a column in from those to stay
    // inside them.
    let header = inset_edges(Rect {
        x: content.x,
        width: content.width,
        ..rows[0]
    });
    FrameLayout {
        header,
        swarm,
        dock,
        right: right.map(above_footer),
        chat_column,
        under_right,
    }
}

/// Split the Chat `column` into the chat, plan bar, to-do drawer,
/// benchmarks, queue, input and footer rows.
fn chat_column_rows(content: Rect, column: Rect, app: &App) -> [Rect; 7] {
    if !app.shell_app().is_home() {
        return shell_column_rows(column);
    }
    // The panels under the chat give up rows before the chat does: the
    // chat keeps three and the input one. The queue takes its rows first,
    // then the benchmark panel, then the plan bar, then the input as many
    // as what is typed wants, then the to-do drawer, so the drawer is
    // the first to go short and the input grows as it would without it.
    let mut left = content
        .height
        .saturating_sub(hud::FOOTER_ROWS + input::BOX_ROWS + 1 + 3);
    let mut take = |wanted: u16| {
        let rows = wanted.min(left);
        left -= rows;
        rows
    };
    let queue_rows = take(queue_panel::height(app));
    let bench_rows = take(bench_panel::height(app));
    // The plans waiting for review share the plan bar's rows, above it.
    let plan_rows = take(plan_bar::height(app, column.width) + review_bar::height(app));
    // The terminal's prompt follows its output inside the chat, and SWARM
    // keeps the box away as the terminal does, so neither takes rows of
    // its own under it.
    let input_rows = if app.input_minimized() {
        0
    } else {
        // The input's first row was kept for it above; `take` holds the
        // rest to what is left.
        let typed = input::input_rows(column, app, u16::MAX);
        take(typed - 1) + 1 + input::BOX_ROWS
    };
    let drawer_rows = take(todo_drawer::height(app, column.width));
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),
            Constraint::Length(plan_rows),
            Constraint::Length(drawer_rows),
            Constraint::Length(bench_rows),
            Constraint::Length(queue_rows),
            Constraint::Length(input_rows),
            Constraint::Length(hud::FOOTER_ROWS),
        ])
        .split(column);
    [
        rows[0], rows[1], rows[2], rows[3], rows[4], rows[5], rows[6],
    ]
}

/// The Chat column of Profile or Settings: one main panel down to the
/// footer, every row between them empty.
fn shell_column_rows(column: Rect) -> [Rect; 7] {
    let footer_rows = hud::FOOTER_ROWS.min(column.height);
    let main = Rect {
        height: column.height - footer_rows,
        ..column
    };
    let none = Rect {
        y: main.bottom(),
        height: 0,
        ..column
    };
    let footer = Rect {
        height: footer_rows,
        ..none
    };
    [main, none, none, none, none, none, footer]
}

/// Images, the detail view and the selection over the Chat panel's body.
fn render_chat_overlays(frame: &mut Frame, chat: Rect, app: &mut App, theme: &Theme) {
    if !app.shell_app().is_home() {
        app.set_attached_strip(None);
        return;
    }
    images::render_pending_images(frame, chat, app, theme);
    detail::render_detail_view(frame, chat, app, theme);
    app.track_selection(frame.buffer_mut());
    // The rows docked under the chat draw their own selection.
    if let Some(selection) = app.selection().filter(|_| !app.selection_docked()) {
        selection.highlight(frame.buffer_mut(), theme);
    }
}

/// The plan bar, the to-do drawer, the benchmark and queue panels, the
/// input, the footer with the context ring at its right end, and the
/// notice. Under a modal the notice is the modal's status instead.
fn render_below_chat(frame: &mut Frame, layout: &FrameLayout, app: &mut App, theme: &Theme) {
    let chat_column = &layout.chat_column;
    if app.shell_app().is_home() {
        render_input_stack(frame, chat_column, app, theme);
    }
    let footer = context_indicator::place(frame, app, theme, inset_edges(chat_column[6]));
    let footer_gap = hud::render_footer(frame, footer, app, theme);
    app.set_footer_area(footer);
    let status_line = (footer.height > 0).then_some(Rect {
        height: 1,
        ..footer
    });
    app.set_status_line(status_line);
    if let Some(line) = status_line {
        app.highlight_docked_selection(frame.buffer_mut(), line, theme);
    }
    if app.modal().is_some() {
        return;
    }
    let band = hud::notice_band(layout.right, app);
    let footer = layout.under_right.unwrap_or(footer_gap);
    if let Some(read) = hud::render_notice(frame, (footer, band), app, theme) {
        app.hold_notification_for(read);
    }
}

/// `area` cut in two: its first `rows` rows, and the rest.
fn split_rows(area: Rect, rows: u16) -> (Rect, Rect) {
    let top = Rect {
        height: rows,
        ..area
    };
    let rest = Rect {
        y: area.y + rows,
        height: area.height - rows,
        ..area
    };
    (top, rest)
}

/// The review and plan bars, the to-do drawer, the benchmark and queue
/// panels and the input, Home's rows under the chat.
fn render_input_stack(frame: &mut Frame, chat_column: &[Rect; 7], app: &mut App, theme: &Theme) {
    let review = review_bar::height(app).min(chat_column[1].height);
    let (review, plan) = split_rows(chat_column[1], review);
    review_bar::render(frame, review, app, theme);
    plan_bar::render(frame, plan, app, theme);
    todo_drawer::render(frame, chat_column[2], app, theme);
    bench_panel::render(frame, chat_column[3], app, theme);
    queue_panel::render(frame, chat_column[4], app, theme);
    // The terminal's prompt was drawn in the chat panel's body. A box
    // minimized on SWARM gets no rows, so it is drawn nowhere and leaves
    // no area, cursor or button behind.
    if !app.terminal_inline() {
        input::show_input(frame, chat_column[5], app, theme, false);
    }
}

/// Drop what was drawn over from this frame's clickable areas and from
/// the notice's border between two rows, popups included. Then, with the
/// popups lifted off, record the frame for a front end as it is with no
/// popup (`app::Overlay`): what a dialog covers, and the canvases',
/// chat's and content face's marks.
fn drop_covered(frame: &mut Frame, app: &mut App) {
    app.drop_covered_code_copies(frame.buffer_mut());
    app.drop_covered_copy_buttons(frame.buffer_mut());
    app.drop_covered_links(frame.buffer_mut());
    app.trim_covered_scrollbar(frame.buffer_mut());
    hud::drop_covered_lift(frame.buffer_mut(), app);
    app.lift_overlay(frame.buffer_mut());
    app.drop_covered_prose(frame.buffer_mut());
    app.cover_list_bands(frame.buffer_mut());
    app.drop_covered_chat(frame.buffer_mut());
    app.flow_mut().take_canvas_marks(frame.buffer_mut());
    app.take_chat_marks(frame.buffer_mut());
    app.take_workflow_canvas_marks(frame.buffer_mut());
    app.collect_content_runs(frame.buffer_mut());
    app.lower_overlay(frame.buffer_mut());
    // Only a front end that draws buttons' hover fills as its own shapes
    // reads their marks; a terminal, icon font or not, shows the plain
    // cells.
    if !app.front_end_draws_icons() {
        crate::components::clear_button_marks(frame.buffer_mut());
    }
}

/// Render the content panels (Swarm, Chat, Record, Sandbox) in the columns
/// [`columns`] gave them, each with its own theme, returning where the
/// Chat panel's body was drawn, below its header bar.
fn render_content_panels(
    frame: &mut Frame,
    (swarm, chat, right): (Option<Rect>, Rect, Option<Rect>),
    app: &mut App,
    themes: &PanelThemes,
) -> Rect {
    app.clear_pane_chrome();
    app.clear_pane_views();
    app.flow_mut().set_view(None, false);
    app.clear_hosted_chat();
    if !app.shell_app().is_home() {
        return shell::render_shell_screen(frame, (swarm, chat), app, themes);
    }
    if app.workflow_on_screen() {
        return workflow::render_workflow_screen(frame, (swarm, chat, right), app, themes);
    }
    let (records, sandbox) = split_right_column(right, app);
    let areas = PanelAreas {
        swarm,
        chat: Some(chat),
        records,
        sandbox,
        ..PanelAreas::default()
    };
    app.set_panel_areas(areas);

    if let Some(swarm) = areas.swarm {
        agents::render_agents_panel(frame, swarm, app, &themes.left);
    }
    if let Some(chat) = areas.chat {
        chat_panel::render_chat_panel(frame, chat, app, &themes.main);
    }
    if let Some(records) = areas.records {
        record_panel::render_record_panel(frame, records, app, &themes.kernel);
    }
    if let Some(sandbox) = areas.sandbox {
        sandbox::render_sandbox_panel(frame, sandbox, app, &themes.side);
    }
    header::split(chat, app.host_chrome()).1
}
