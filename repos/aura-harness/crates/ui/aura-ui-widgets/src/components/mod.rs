//! UI components for the terminal interface.
//!
//! Each component is a self-contained rendering unit that can be composed
//! to build the full terminal UI.

mod activity;
mod agent_row;
pub mod billing;
mod boot;
mod button;
mod code_block;
mod copy_button;
mod detail_row;
mod diff;
mod drop_mark;
mod header;
mod icon_view;
pub mod image_preview;
mod info;
pub mod line_view;
mod list_heading;
mod list_row;
mod live_output;
pub mod menu;
mod message;
mod modal;
mod notice;
mod plan_card;
mod popup;
mod progress;
mod relative_time;
pub mod release_feed;
mod row_badge;
pub mod scrollbar;
mod search_field;
mod status;
mod status_dot;
pub mod syntax;
mod task_mark;
mod text_selection;
mod tool_status;
mod workspace_block;

pub use activity::elapsed_ms;
pub use activity::{Activity, ThinkingStep, ToolStep};
pub use agent_row::{
    agent_button_at, agent_button_offset, AgentButton, AgentRowEnd, CLOUD_COLUMNS,
};
pub use aura_ui::events::MessageRole;
pub use boot::{
    boot_duration, wait_clock, BootConsole, BootOutcome, BootStep, BootWait, LIVE_BOOT_LOG_LINES,
    MAX_BOOT_LOG_LINES,
};
pub use button::{clear_button_marks, icon_button_mark, text_button_mark, Button, ButtonContent};
pub use code_block::{copy_button, unframe_code, CODE_COPY};
pub use code_block::{highlight_code_line, CodeBlock, GrowingCodeBlock};
pub use copy_button::{CopyButton, CopyVariant, COPIED_MARK};
pub use detail_row::detail_row;
pub use diff::{DiffLine, DiffLineType, DiffView};
pub use drop_mark::{mark_drop, DropLine, DROP_RAIL};
pub use header::HeaderBar;
pub use icon_view::IconView;
pub use info::{truncate_line, ButtonSpot, Info, InfoBlock, InfoDoc, Value};
pub use list_heading::{fold_chevron, fold_state, HeadingEdit, HeadingGap, ListHeading};
pub use list_row::{
    as_content, cell_style, centred_icon, chat_content, content_face, content_text, fill_style,
    format_ago, icon_lead, is_centred_icon, is_content, list_primary, list_row, list_row_ending,
    list_row_with_detail, list_secondary, tree_row, truncate_record_info, wrap_name, wrap_title,
    wrapped_list_row, CellState, CellStyle, StatusIcon, MAX_NAME_ROWS, ROW_INSET, TIME_COLUMNS,
};
pub(crate) use list_row::{CONTENT_MARK, ICON_MARK, TERMINAL_MARK};
pub use live_output::{quiet_for, LiveOutput, QUIET_AFTER};
pub use menu::{Dropdown, MenuRow, MenuStep};
pub use message::{DiffBlock, Message, MoreSection, ShellRun, MORE_PAGE_LINES};
pub use modal::{
    backdrop, caret_line, choice_line, draw_popup_menu, list_item, ListScroll, Modal, ModalArea,
    Tone, STANDARD_WIDTH, WIDE_WIDTH,
};
pub use notice::{
    fits as notice_fits, layout as notice_layout, render_notice_box, NoticeBox, NoticeLayout,
};
pub use plan_card::{
    saved_plan_path, with_phases, PlanCard, PlanCardState, PlanCardTodo, TodoGroup, CREATED_LABEL,
    CREATING_LABEL, FOLD_COLUMNS, PLAN_CARD_ROWS, PLAN_TOOL,
};
pub use popup::{render_popup, render_popup_scrolled, POPUP_FRAME_COLUMNS, POPUP_FRAME_ROWS};
pub use progress::ProgressBar;
pub use relative_time::{
    clock_time, clock_time_changes, exact_time, parse_time, relative_time, relative_time_changes,
    short_relative_time, short_relative_time_changes,
};
pub use row_badge::{RowBadge, RowCloud, PLAN_BADGE};
pub use search_field::{add_button, SearchField};
pub use status::StatusBar;
pub use status_dot::StatusDot;
pub use task_mark::{TaskMark, CANCELLED_MARK, NOT_STARTED_MARK};
pub use text_selection::{selected_cell_style, selected_spans, selected_style, selection_line};
pub use tool_status::ToolStatus;
pub use workspace_block::{workspace_block_lines, WORKSPACE_TEXT_COLUMN};
