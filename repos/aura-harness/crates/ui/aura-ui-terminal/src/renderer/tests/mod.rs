use super::markdown::{parse_content_segments, ContentSegment};
use super::text::{display_width, wrap_words};
use crate::components::truncate_record_info;
use crate::events::CallUsage;
use crate::Theme;
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
};

fn test_theme() -> Theme {
    Theme::cyber()
}

mod agent_code_links;
mod integrations_panel;
mod list_primary;
mod support;
use support::*;

mod agent_codes;
mod agent_commands;
mod agent_error_red;
mod agent_failures;
mod agents_header;
mod agents_tabs_only;
mod archive_icon;
mod bench_icon;
mod bench_rows;
mod big_paste;
mod channel_archive;
mod channel_history;
mod channel_history_typed;
mod channel_info;
mod channel_member_chat;
mod channel_member_folds;
mod channel_members;
mod channel_queue;
mod channel_queue_actions;
mod channel_queue_agents;
mod channel_queue_clear;
mod channel_queue_days;
mod channel_queue_links;
mod channel_queue_live;
mod channel_queue_paging;
mod channel_queue_rows;
mod channel_side_toggle;
mod channel_tasks;
mod channel_welcome;
mod channels;
mod chat_headers;
mod chat_links;
mod chat_messages;
mod chat_view;
mod cloud_badges;
mod code_colors;
mod context_panel;
mod copy_buttons;
mod day_colors;
mod dock_lane;
mod drag_scroll;
mod edge_gaps;
mod hosted_icons;
mod input_box;
mod input_overlays;
mod list_padding;
mod list_rows;
mod low_disk;
mod member_live_state;
mod modals;
mod model_selector;
mod notice_links;
mod notifications;
mod panel_borders;
mod panel_buttons;
mod placement_switch;
mod plan_badge;
mod plan_fallback;
mod record_info;
mod reply_footer;
mod roster;
mod running_group_fold;
mod sent_to_top;
mod side_panel;
mod side_panel_tabs;
mod side_slide;
mod sign_ins;
mod spawn_folding;
mod status_and_columns;
mod status_line;
mod system_members;
mod tab_swipe;
mod terminal_inline;
mod terminal_pane;
mod text_layout;
mod todos;
mod turn_activity;
mod update_failed;
mod workflows_panel;
