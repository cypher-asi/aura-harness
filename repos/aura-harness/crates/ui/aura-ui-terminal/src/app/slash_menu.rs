//! Slash-command menu shown above the input while a `/command` is typed.
//! After `/agent ` it lists permanent agents to add to the project instead.

use super::{App, AppState};
use crate::{events::AgentDefinitionSummary, terminal::KeyResult};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// A command offered by the slash menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommand {
    /// Name without the leading `/`
    pub name: &'static str,
    /// Argument hint shown after the name (empty when it takes none)
    pub args: &'static str,
    /// One-line description
    pub description: &'static str,
    /// Whether picking the command leaves the input open for its arguments
    /// instead of running it
    pub needs_args: bool,
}

const fn command(name: &'static str, description: &'static str) -> SlashCommand {
    SlashCommand {
        name,
        args: "",
        description,
        needs_args: false,
    }
}

/// Commands offered by the menu, in display order.
pub const SLASH_COMMANDS: &[SlashCommand] = &[
    command("help", "Show help"),
    command("home", "Bring the Home app to the front"),
    command("profile", "Show your profile: account, plans and activity"),
    command("dev", "Show the Dev app: the release feed of what shipped"),
    SlashCommand {
        name: "settings",
        args: "[area]",
        description: "Open Settings: appearance, models, permissions, notifications…",
        needs_args: false,
    },
    command("new", "New session (reset context)"),
    SlashCommand {
        name: "resume",
        args: "[n]",
        description: "List earlier sessions, or resume one",
        needs_args: false,
    },
    SlashCommand {
        name: "rewind",
        args: "[n] [code|chat|both]",
        description: "List turns, or undo back to before one",
        needs_args: false,
    },
    SlashCommand {
        name: "diff",
        args: "[session]",
        description: "Show file changes of the last turn or session",
        needs_args: false,
    },
    command("gate", "What Gate learned and how it routed lately"),
    SlashCommand {
        name: "compare",
        args: "[prompt | --plan f | --session current|ms] [--a m] [--b m] [--repeats n] [--check cmd] [--budget $]",
        description: "Run a task on two arms (Gate or a model) side by side",
        needs_args: false,
    },
    SlashCommand {
        name: "bench",
        args: "[new]",
        description: "Benchmark two models, or Gate and a model, on the same work",
        needs_args: false,
    },
    command("log", "Show this agent's run log and where log.json is stored"),
    command("project", "Show the current project's folder and agents"),
    command("archive", "Move the current agent to the Archive"),
    command("unarchive", "Move the current agent back from the Archive"),
    command("remove-project", "Remove the current project from the list"),
    command("clear", "Clear messages"),
    command("context", "Show what fills the context window"),
    SlashCommand {
        name: "compact",
        args: "[focus]",
        description: "Summarize older history now",
        needs_args: false,
    },
    command("init", "Have the agent write or improve AGENTS.md"),
    command("todos", "Fold or open the to-do drawer; `/todos history` shows the finished ones"),
    command("cost", "Show tokens and cost of the session"),
    SlashCommand {
        name: "agent",
        args: "new [name] | <n|name>",
        description: "Add an agent to the project, create or switch",
        needs_args: true,
    },
    SlashCommand {
        name: "spawn",
        args: "<permanent agent>",
        description: "Start an instance of a permanent agent",
        needs_args: true,
    },
    command("agents", "Toggle Agents panel"),
    command("kernel", "Toggle Kernel panel"),
    command("members", "Show the agents this run brought in"),
    command("policies", "Show the policies and permissions of this agent"),
    command("inbox", "Show the messages this run's agents sent each other"),
    command("files", "Toggle Files panel"),
    SlashCommand {
        name: "repo",
        args: "[commits|pushes|pulls|prs|…]",
        description: "Show the repo's changes, commits, pushes, pulls and PRs",
        needs_args: false,
    },
    SlashCommand {
        name: "cloud",
        args: "[setup|pull|sleep|wake|destroy|replace|renew-hub|machines|destroy-machine]",
        description: "Run this agent on its own cloud machine, or manage it",
        needs_args: false,
    },
    SlashCommand {
        name: "local",
        args: "[force]",
        description: "Bring this agent back to run on this machine",
        needs_args: false,
    },
    SlashCommand {
        name: "runner",
        args: "[status|cloud|local]",
        description: "In a channel: where its merges land, or move them to the cloud or here",
        needs_args: false,
    },
    SlashCommand {
        name: "github",
        args: "[status|connect|protect [branch]|disconnect]",
        description: "Connect GitHub to Aura, or protect the repo so it lands only through the queue",
        needs_args: false,
    },
    command("host", "Show the host this agent runs on, with its resources and cost"),
    command("links", "Show the preview links this agent's host serves, to open them"),
    command(
        "expand",
        "Expand the chat panel to fill the screen, or restore it",
    ),
    SlashCommand {
        name: "model",
        args: "[id]",
        description: "Choose model (local or cloud)",
        needs_args: false,
    },
    SlashCommand {
        name: "thinking",
        args: "[auto|off|minimal|low|medium|high|xhigh|max]",
        description: "Show or set how much the model thinks",
        needs_args: false,
    },
    SlashCommand {
        name: "plan",
        args: "[message]",
        description: "Plan mode; in a channel's chat, a plan you review before it is built",
        needs_args: false,
    },
    SlashCommand {
        name: "build",
        args: "[plan path]",
        description: "Leave plan mode and implement the latest plan",
        needs_args: false,
    },
    SlashCommand {
        name: "mode",
        args: "[agent|plan|read-only|debug]",
        description: "Show or set the kind of work the agent does",
        needs_args: false,
    },
    SlashCommand {
        name: "approval",
        args: "[yolo|xyolo|ask|strict]",
        description: "Show or set which tool calls ask first",
        needs_args: false,
    },
    SlashCommand {
        name: "graph",
        args: "[run id]",
        description: "Run graph: turns, steps, decisions and links",
        needs_args: false,
    },
    command("runs", "List recorded runs"),
    command("status", "Scorecard of this conversation's run"),
    command("login", "Login for cloud models"),
    command("logout", "Clear credentials"),
    command("whoami", "Show auth status"),
    command("unlock-keyring", "Unlock keyring: show the OS keyring's unlock prompt"),
    SlashCommand {
        name: "theme",
        args: "[day|night]",
        description: "Switch between the day and night themes, or set one",
        needs_args: false,
    },
    SlashCommand {
        name: "borders",
        args: "[on|off]",
        description: "Show or hide the border lines around the main panels",
        needs_args: false,
    },
    command("where", "Show where the app writes its own log"),
    command("shutdown", "Stop all work, check the build, then quit"),
    command("restart", "Stop all work, check the build, then restart"),
    command("forcequit", "Quit at once, without stopping work"),
    command("quit", "Exit"),
];

/// Items whose name contains `query`, ignoring case: prefix matches first,
/// then the rest, each in their original order.
fn prefix_first<'a, T>(
    items: impl IntoIterator<Item = &'a T>,
    query: &str,
    name: impl Fn(&T) -> &str,
) -> Vec<&'a T> {
    let query = query.to_lowercase();
    let (mut prefix, rest): (Vec<_>, Vec<_>) = items
        .into_iter()
        .filter(|item| name(item).to_lowercase().contains(&query))
        .partition(|item| name(item).to_lowercase().starts_with(&query));
    prefix.extend(rest);
    prefix
}

impl App {
    /// The menu was not dismissed with Esc, the line is not at the terminal
    /// prompt (where `/` starts a path), the input is not minimized on
    /// SWARM, and no modal state owns the keyboard.
    fn slash_menu_allowed(&self) -> bool {
        !self.input.slash_dismissed
            && !self.terminal_mode
            && !self.input_hidden()
            && matches!(self.state(), AppState::Idle | AppState::Processing)
    }

    /// Commands matching the `/word` being typed. Empty while the menu is
    /// closed: the input is not a lone `/word`, the menu was dismissed with
    /// Esc, or a modal state owns the keyboard.
    #[must_use]
    pub fn slash_matches(&self) -> Vec<&'static SlashCommand> {
        if !self.slash_menu_allowed() {
            return Vec::new();
        }
        match self.input.text.strip_prefix('/') {
            Some(query) if !query.contains(char::is_whitespace) => {
                prefix_first(SLASH_COMMANDS, query, |c| c.name)
            }
            _ => Vec::new(),
        }
    }

    /// Permanent agents matching the name typed after `/agent `, offered
    /// for adding to the active agent's project. Empty while the menu is
    /// closed, and for `/agent new`, which creates a blank agent instead.
    #[must_use]
    pub fn agent_picks(&self) -> Vec<&AgentDefinitionSummary> {
        if !self.slash_menu_allowed() {
            return Vec::new();
        }
        let Some((command, query)) = self
            .input
            .text
            .strip_prefix('/')
            .and_then(|rest| rest.split_once(' '))
        else {
            return Vec::new();
        };
        let query = query.trim();
        let creating = query
            .split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("new"));
        if !(command.eq_ignore_ascii_case("agent") || command.eq_ignore_ascii_case("a")) || creating
        {
            return Vec::new();
        }
        let startable = self
            .definitions
            .items
            .iter()
            .filter(|d| d.programmed.is_none());
        prefix_first(startable, query, |d| d.name.as_str())
    }

    /// Rows in the open menu: matching commands, or else agents to add.
    fn slash_menu_len(&self) -> usize {
        match self.slash_matches().len() {
            0 => self.agent_picks().len(),
            commands => commands,
        }
    }

    /// Highlighted row in the slash menu.
    #[must_use]
    pub fn slash_cursor(&self) -> usize {
        self.input
            .slash_cursor
            .min(self.slash_menu_len().saturating_sub(1))
    }

    /// Handle a key while the slash menu is open. `None` when the menu is
    /// closed or the key is not one it uses.
    pub(super) fn handle_slash_menu_key(&mut self, key: KeyEvent) -> Option<KeyResult> {
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return None;
        }
        let last = self.slash_menu_len().checked_sub(1)?;
        let cursor = self.slash_cursor();
        match key.code {
            KeyCode::Up => self.input.slash_cursor = cursor.checked_sub(1).unwrap_or(last),
            KeyCode::Down => self.input.slash_cursor = if cursor >= last { 0 } else { cursor + 1 },
            KeyCode::Tab | KeyCode::Enter => {
                if let Some(&command) = self.slash_matches().get(cursor) {
                    self.complete_slash_command(command);
                    if key.code == KeyCode::Enter && !command.needs_args {
                        return Some(self.handle_chat_key(key));
                    }
                } else if let Some(name) = self.agent_picks().get(cursor).map(|d| d.name.clone()) {
                    if key.code == KeyCode::Tab {
                        self.set_slash_input(format!("/agent {name}"));
                    } else {
                        self.add_definition_to_project(&name);
                        self.set_slash_input(String::new());
                    }
                }
            }
            KeyCode::Esc => self.input.slash_dismissed = true,
            _ => return None,
        }
        Some(KeyResult::continue_running())
    }

    /// Replace the input with `/name`, plus a space when arguments follow.
    fn complete_slash_command(&mut self, command: &SlashCommand) {
        let space = if command.needs_args { " " } else { "" };
        self.set_slash_input(format!("/{}{space}", command.name));
    }

    /// Replace the input with `text`, cursor at its end, menu at its top.
    fn set_slash_input(&mut self, text: String) {
        self.input.text = text;
        self.input.cursor_pos = self.input.text.len();
        self.input.slash_cursor = 0;
    }
}
