use super::*;
use crate::agent_definitions::AgentDefinitions;
use crate::agent_registry::{AgentRegistry, RegisteredAgent};
use crate::record_loader::json_payload;
use crate::session_helpers::{build_executor_router_with_config, default_agent_config_with_auth};
use async_trait::async_trait;
use aura_agent::AgentLoopConfig;
use aura_agent_kernel::KernelConfig;
use aura_auth::{Vault, ZidIdentity};
use aura_context_skills::{SkillLoader, SkillManager};
use aura_core_types::{
    Assessment, Difficulty, Exploration, Hash, OutcomePayload, OutcomeSignal, PromptCategory,
    PromptPayload, Route, RouteLevel, Scope, Spec,
};
use aura_exec_tools::ToolConfig;
use aura_gate::live::GateLive;
use aura_model::{
    MockProvider, MockResponse, ModelProvider, ModelRequest, ModelResponse, ReasonerError,
};
use aura_store_db::RocksStore;
use aura_ui::events::{PolicyView, RewindScope, ToolPolicyState};
use aura_ui::{ApprovalLevel, PermissionMode};
use tempfile::TempDir;
use tokio::sync::{Barrier, Semaphore};

mod agent_lists;
mod agent_selection;
mod always_on_coordinators;
mod approval_modes;
mod archive_unsaved;
mod blocked_starts;
mod boot_records;
mod cancelled_starts;
mod channel_chat;
mod channel_moves;
mod channel_plan;
mod channel_queue_clone;
mod channel_queue_open;
mod channel_rename;
mod channel_repo_setup;
mod channel_repo_setup_loop;
mod channels_projects;
mod channels_projects_zode;
mod cloud_hub_mode;
mod cloud_members;
mod cloud_plan_tasks;
mod cloud_reconnect;
mod cloud_steer;
mod cloud_turn_model;
mod cloud_waiting;
mod commands_and_cancel;
mod compare_runs;
mod delegation;
mod escalation;
mod factory_restart;
mod factory_restart_together;
mod finished_members;
mod finished_subagents;
mod fixture;
mod flow;
mod follow_on;
mod follow_ups;
mod fresh_task;
mod gate_learning;
mod gate_records;
mod gate_review;
mod gate_routing;
mod gathered_messages;
mod held_members;
mod helpers;
mod hub_switch_flips;
mod idle_sessions;
mod inbox;
mod inbox_mid_turn;
mod inbox_restart;
mod inbox_restart_resume;
mod keep_going;
mod leave_plan_mode;
mod live_member_state;
mod load;
mod lost_reports;
mod machine_plan_progress;
mod managed_members;
mod member_backlog;
// The terminals run POSIX shell lines, a cloud machine's played by `sh`.
mod local_fallback;
#[cfg(unix)]
mod member_terminal;
mod memories;
mod messages;
mod model_picker;
mod notes;
mod notice_lines;
mod offline_cloud;
mod open_plan;
mod placement_overrides;
mod plan_fallback;
mod plan_limit_alerts;
mod plan_review;
mod plan_row;
mod power_stop;
mod private_preview;
mod provider;
mod provider_factory;
mod queue_edits;
mod recovery;
mod refused_turns;
mod release_feed;
mod renewed_sign_in;
mod restart;
mod restart_pacing;
mod rewinding;
mod selected_model_dispatch;
mod self_plan_mode;
mod sent;
mod stall_fixes;
mod stalls;
mod startup_cloud;
mod startup_steps;
mod subtasks;
pub(in crate::event_loop) mod support;
mod todo_edits;
mod typed_tasks;
mod user_interrupts;
mod wind_down;
mod withdrawn_work;
mod workflows;
mod xyolo_levels;

use fixture::{
    borrowed, completed, drain, fixture, fixture_with_gate, lock_registry_agent, loop_state,
    message, message_with_image, next_done, settle, steady_gate, steady_gate_without_delegation,
    user_images, Fixture,
};
use helpers::{
    checkpointed_turn, gate_on_zos, learn_questions, open_again, outcomes_of, prompts_of,
    record_of, route_lines, system_texts, todo, tool_results, turn, unrestricted, user_texts, yolo,
};
use provider::{mock_assessment, GatedProvider, REFUSING_MODEL};
use sent::{Sent, SentLog};
