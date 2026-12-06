//! Project the running harness into account state. Views never replay TUI keys.
use aura_client::{Account, Approval, Conversation, Message};
use aura_ui::events::{ActivityData, MessageData, MessageRole, UiCommand};

fn message(row: MessageData) -> Option<Message> {
    // System notices can contain loopback API credentials or local paths.
    let author = match row.role {
        MessageRole::User => "You",
        MessageRole::Assistant => "AURA",
        MessageRole::System => return None,
    };
    if let Some(ActivityData::Tool { name, result, .. }) = row.activity {
        return Some(Message {
            author: name,
            text: result.unwrap_or_default(),
        });
    }
    if row.content.is_empty() {
        return None;
    }
    Some(Message {
        author: author.into(),
        text: row.content,
    })
}

pub fn apply(state: &mut Account, focus: &mut String, command: UiCommand) -> bool {
    match command {
        UiCommand::ForAgent { agent_id, command } => {
            chat(state.agents.entry(agent_id).or_default(), *command)
        }
        UiCommand::SetActiveAgent(id) => {
            if state.coordinator.is_empty() {
                state.coordinator.clone_from(&id);
            }
            state.agents.entry(id.clone()).or_default();
            *focus = id;
            true
        }
        UiCommand::SetProjects(projects) => {
            state.projects = projects;
            true
        }
        UiCommand::SetChannels(channels) => {
            state.channels = channels;
            true
        }
        UiCommand::SetAgents(agents) => {
            let listed: std::collections::BTreeSet<_> =
                agents.iter().map(|a| a.id.as_str()).collect();
            state.agents.retain(|id, _| listed.contains(id.as_str()));
            for agent in agents {
                let conversation = state.agents.entry(agent.id).or_default();
                conversation.name = agent.name;
                conversation.busy = agent.running;
            }
            true
        }
        cmd if !focus.is_empty() => chat(state.agents.entry(focus.clone()).or_default(), cmd),
        _ => false,
    }
}

fn chat(state: &mut Conversation, command: UiCommand) -> bool {
    match command {
        UiCommand::SetTasks(tasks) => state.tasks = tasks,
        UiCommand::SetPlans(plans) => state.plans = plans,
        UiCommand::UpsertTask(task) => {
            state.tasks.retain(|t| t.id != task.id);
            state.tasks.push(task);
        }
        UiCommand::UpsertPlan(plan) => {
            state.plans.retain(|p| p.path != plan.path);
            state.plans.push(plan);
        }
        UiCommand::LoadConversation(rows) => {
            state.messages = rows.into_iter().filter_map(message).collect();
        }
        UiCommand::ShowMessage(row) => {
            let Some(row) = message(row) else {
                return false;
            };
            state.messages.push(row);
        }
        UiCommand::AppendText(delta) => state.streaming.push_str(&delta),
        UiCommand::StartStreaming => {
            state.busy = true;
            state.streaming.clear();
        }
        UiCommand::FinishStreaming => {
            if !state.streaming.is_empty() {
                state.messages.push(Message {
                    author: "AURA".into(),
                    text: std::mem::take(&mut state.streaming),
                });
            }
        }
        other => return activity(state, other),
    }
    true
}

fn activity(state: &mut Conversation, command: UiCommand) -> bool {
    match command {
        UiCommand::RequestApproval {
            id,
            tool,
            description,
            ..
        } => {
            state.approvals.insert(id, Approval { tool, description });
        }
        UiCommand::CloseApproval(id) => {
            state.approvals.remove(&id);
        }
        UiCommand::TurnStarted { prompt } => {
            state.busy = true;
            if let Some(prompt) = prompt {
                state.messages.push(Message {
                    author: "You".into(),
                    text: prompt.text,
                });
            }
        }
        UiCommand::ShowTool(tool) => state.messages.push(Message {
            author: tool.name,
            text: tool.args,
        }),
        UiCommand::CompleteTool { result, .. } => state.messages.push(Message {
            author: "Tool result".into(),
            text: result,
        }),
        UiCommand::ShowError(error) => state.messages.push(Message {
            author: "Error".into(),
            text: error,
        }),
        UiCommand::Complete => {
            state.busy = false;
            state.approvals.clear();
        }
        UiCommand::ClearConversation => {
            state.messages.clear();
            state.streaming.clear();
        }
        _ => return false,
    }
    true
}
