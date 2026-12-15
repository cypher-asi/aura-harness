//! Panel commands: which panels and tabs show.

use crate::{
    app::{side_column::ColumnPanel, AgentsTab, App, BenchMode, ChatTab, ShellApp},
    events::UiEvent,
};

impl App {
    /// Run `cmd` when it is a panel command; whether it was one.
    pub(super) fn panel_command(&mut self, cmd: &str, arg: &str) -> bool {
        match cmd {
            "kernel" | "record" | "k" | "r" if self.agent_panels_hidden() => {
                self.notify_no_agent_panels();
            }
            "kernel" | "record" | "k" | "r" => self.toggle_record_panel(),
            "cloud" | "local" | "host" | "links" => self.handle_cloud_command(cmd, arg),
            "runner" => self.runner_command(arg),
            "github" => self.github_command(arg),
            "repo" => self.show_repo(arg),
            "members" | "team" => self.show_members(),
            "policies" | "policy" | "perms" | "permissions" => self.show_policies(),
            "inbox" | "mail" => self.show_inbox(),
            "agents" | "swarm" | "sw" => self.toggle_swarm_panel(),
            "files" | "sandbox" | "f" if self.agent_panels_hidden() => {
                self.notify_no_agent_panels();
            }
            "files" | "sandbox" | "f" => self.toggle_sandbox_panel(),
            "expand" | "zoom" | "fullscreen" => self.toggle_chat_expanded(),
            "project" => self.show_active_project_info(),
            "graph" | "g" => self.request_graph(arg),
            "log" | "logs" => self.show_chat_tab(ChatTab::Log),
            "bench" | "benchmarks" => self.bench_command(arg),
            "home" => self.switch_shell_app(ShellApp::Home),
            "profile" | "account" => self.switch_shell_app(ShellApp::Profile),
            "dev" | "features" => self.switch_shell_app(ShellApp::Dev),
            "notes" => self.switch_shell_app(ShellApp::Notes),
            "settings" | "prefs" | "preferences" => self.open_settings(arg),
            _ => return false,
        }
        true
    }

    /// `/runner [status|local|cloud]` controls the channel's merge queue, not its agents.
    fn runner_command(&mut self, arg: &str) {
        let asked = match (self.open_channel(), arg) {
            (None, _) => Err("Open a channel to use /runner."),
            (Some(channel), "" | "status" | "local" | "cloud") => Ok((
                channel.id.clone(),
                match arg {
                    "local" => Some(false),
                    "cloud" => Some(true),
                    _ => None,
                },
            )),
            _ => Err("Usage: /runner [status|local|cloud]"),
        };
        match asked {
            Ok((channel_id, requested)) => self.request_merge_runner(channel_id, requested),
            Err(why) => self
                .notifications
                .show(Some((why.to_string(), super::NotificationType::Warning))),
        }
    }

    /// `/record`: show or hide the Record panel. With the right column
    /// closed it opens with the Record panel alone.
    fn toggle_record_panel(&mut self) {
        if !self.panels.side_open {
            self.reveal_column_panel(ColumnPanel::Records);
        } else if self.side_maximized() {
            // Hidden under the side panel, it comes back.
            self.panels.side_expanded = false;
            self.panels.record_visible = true;
        } else {
            self.panels.record_visible = !self.panels.record_visible;
        }
    }

    /// `/swarm`: show or hide the agents panel.
    fn toggle_swarm_panel(&mut self) {
        self.panels.swarm_visible = !self.panels.swarm_visible;
        if self.panels.swarm_visible {
            self.send_command_event(UiEvent::RefreshAgents);
        }
    }

    /// `/files`: show or hide the sandbox panel. With the right column
    /// closed it opens with the sandbox panel alone.
    fn toggle_sandbox_panel(&mut self) {
        if self.panels.side_open {
            self.panels.sandbox_visible = !self.panels.sandbox_visible;
        } else {
            self.reveal_column_panel(ColumnPanel::Side);
        }
        if self.panels.sandbox_visible {
            self.sandbox.refresh();
        } else {
            // The Record panel gets the column back, and the
            // panel comes back to its own slot next time.
            self.panels.side_expanded = false;
        }
    }

    /// `/bench [new]`: the Bench tab, or its form for a new bench.
    fn bench_command(&mut self, arg: &str) {
        self.show_agents_tab(AgentsTab::Bench);
        if arg.trim() == "new" {
            self.show_bench(BenchMode::Form);
        }
    }
}
