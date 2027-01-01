//! UI command processing for the App: what the session sends.

mod agents;
mod approvals;
mod channels;
mod hud;
mod mid_turn_load;
mod records;
mod stream;
mod tools;
mod turn;
mod workspace;

use super::{App, AppState};
use crate::events::UiCommand;
use tracing::debug;

impl App {
    fn cmd_set_models(
        &mut self,
        options: Vec<crate::events::ModelOptionView>,
        current: String,
        route: Option<String>,
        user: Option<String>,
        plans: Vec<String>,
        thinking: Option<String>,
    ) {
        self.account.models = options;
        self.account.current_model = current;
        self.account.model_route = route;
        self.account.thinking = thinking;
        self.account.user = user;
        self.account.plans = plans;
        self.account.model_picker.clamp(&self.account.models);
        let pending_ready = self.pending.model.as_deref().is_some_and(|id| {
            self.account
                .models
                .iter()
                .any(|m| m.id == id && m.available)
        });
        if pending_ready {
            if let Some(id) = self.pending.model.take() {
                self.choose_model(&id);
            }
        }
    }

    fn cmd_prompt_link_code(&mut self, provider: &str) {
        if provider.eq_ignore_ascii_case("grok") {
            self.begin_grok_sign_in();
            return;
        }
        self.chat_state = AppState::LinkCode;
        self.input.text.clear();
        self.input.cursor_pos = 0;
        self.status = format!("{provider} — paste the code from the sign-in page");
    }

    fn cmd_end_link(&mut self) {
        self.pending.model = None;
        if self.chat_state == AppState::LinkCode {
            self.chat_state = AppState::Idle;
            self.input.text.clear();
            self.input.cursor_pos = 0;
        }
    }

    /// Whether `cmd` lists the agents, projects or processes, or places an
    /// agent, just as the app has them. The session sends its lists again
    /// whenever any agent's state moves, mostly unchanged.
    fn lists_nothing_new(&self, cmd: &UiCommand) -> bool {
        match cmd {
            UiCommand::SetAgents(agents) => *agents == self.agents,
            UiCommand::SetProjects(projects) => *projects == self.project_list.projects,
            UiCommand::SetProcesses(processes) => *processes == self.side.all_processes,
            // Sent every few seconds for each cloud agent, mostly as it was.
            UiCommand::SetPlacement { agent_id, state } => {
                self.placement_unchanged(agent_id, state)
            }
            _ => false,
        }
    }

    /// Process a UI command from the kernel.
    pub fn process_command(&mut self, cmd: UiCommand) {
        debug!(?cmd, "Processing UI command");
        if self.lists_nothing_new(&cmd) {
            return;
        }
        // Before the redraw below: a shell's screen off screen draws nothing.
        if let UiCommand::Terminal(update) = cmd {
            self.terminal_update(update);
            return;
        }
        self.clear_wait_on_progress(&cmd);
        if !matches!(cmd, UiCommand::ForAgent { .. }) {
            self.ticks.redraw = true;
            // The chat on screen is the active agent's, or a held one
            // swapped in for the time being, whose own command did this.
            self.now.heard(&self.active_agent_id, &cmd);
        }
        let unhandled = self
            .turn_ui_command(cmd)
            .and_then(|cmd| self.stream_ui_command(cmd))
            .and_then(|cmd| self.tool_ui_command(cmd))
            .and_then(|cmd| self.approval_ui_command(cmd))
            .and_then(|cmd| self.hud_ui_command(cmd))
            .and_then(|cmd| self.agent_ui_command(cmd))
            .and_then(|cmd| self.channel_ui_command(cmd))
            .and_then(|cmd| self.record_ui_command(cmd))
            .and_then(|cmd| self.workspace_ui_command(cmd))
            .and_then(|cmd| self.trace_ui_command(cmd));
        if let Some(cmd) = unhandled {
            self.account_ui_command(cmd);
        }
    }

    /// Apply a command about run graphs, flows, benches or the log; any
    /// other comes back.
    fn trace_ui_command(&mut self, cmd: UiCommand) -> Option<UiCommand> {
        match cmd {
            UiCommand::GraphLoad { run_id, nodes } => self.load_graph(run_id, nodes),
            UiCommand::GraphUpsert { run_id, nodes } => {
                self.trace_feed.push(&self.active_agent_id, &run_id, &nodes);
                self.upsert_graph(&run_id, nodes);
                self.log.mark_stale();
            }
            UiCommand::FlowLoad {
                agent_id,
                lanes,
                nodes,
            } => self.load_flow(&agent_id, lanes, nodes),
            UiCommand::FlowUpsert {
                agent_id,
                lanes,
                nodes,
            } => self.upsert_flow(&agent_id, lanes, nodes),
            UiCommand::BenchList { benches } => self.cmd_bench_list(benches),
            UiCommand::SetIntegrations(integrations) => self.set_integrations(integrations),
            UiCommand::SetVault(view) => self.set_vault(*view),
            UiCommand::CopySecret { name, value } => self.copy_secret(&name, &value),
            UiCommand::WorkflowUpdate(update) => self.workflow_update(update),
            UiCommand::ReleaseFeed(update) => self.release_feed_update(update),
            UiCommand::Notes(update) => self.notes_update(update),
            UiCommand::Billing(update) => self.billing_update(update),
            UiCommand::BenchUpsert(view) => self.cmd_bench_upsert(*view),
            UiCommand::BenchSessions {
                agent_id,
                sessions,
                examples,
            } => {
                self.cmd_bench_sessions(&agent_id, sessions, examples);
            }
            UiCommand::BenchEstimate { agent_id, estimate } => {
                self.cmd_bench_estimate(&agent_id, estimate);
            }
            UiCommand::BenchNotice(notice) => self.cmd_bench_notice(notice),
            UiCommand::LogView(view) => self.cmd_log_view(*view),
            UiCommand::LogNotice { agent_id, notice } => self.cmd_log_notice(&agent_id, notice),
            other => return Some(other),
        }
        None
    }

    /// Apply a command about the API, models or sign-in. Every other
    /// command is applied by the handlers before this one.
    fn account_ui_command(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::SetApiStatus { active, .. } => {
                self.account.api_active = Some(active);
            }
            UiCommand::SetDbSync(line) => self.account.db_sync = line,
            UiCommand::SetPhoneLink(on) => self.account.phone_link = Some(on),
            UiCommand::SetPlanUsage(usage) => self.account.usage = usage,
            UiCommand::PlanUsageChecked { link_id, ok } => self.checked_plan(&link_id, ok),
            UiCommand::PowerProgress(progress) => self.power_progress(progress),
            UiCommand::SetModels {
                options,
                current,
                route,
                user,
                account,
                linked,
                plans,
                thinking,
            } => {
                self.note_sign_in(user.as_deref(), account.as_ref());
                self.account.zid = account;
                if self.account.linked != linked {
                    self.account.pending_unlink = None;
                    self.account
                        .checks
                        .retain(|id, _| linked.iter().any(|link| link.id == *id));
                }
                self.account.linked = linked;
                self.cmd_set_models(options, current, route, user, plans, thinking);
            }
            UiCommand::PromptLinkCode { provider } => self.cmd_prompt_link_code(&provider),
            UiCommand::GrokLinkResult(result) => self.finish_grok_sign_in(result),
            UiCommand::EndLink => self.cmd_end_link(),
            _ => {}
        }
    }
}
