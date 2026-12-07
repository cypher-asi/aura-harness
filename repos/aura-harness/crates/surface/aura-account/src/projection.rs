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
            at_ms: row.timestamp_ms,
            author: name,
            text: result.unwrap_or_default(),
        });
    }
    let mut body = row.content;
    for file in row.attachments {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(&file.name);
    }
    if body.is_empty() {
        return None;
    }
    Some(Message {
        at_ms: row.timestamp_ms,
        author: author.into(),
        text: body,
    })
}

pub fn apply(state: &mut Account, focus: &mut String, command: UiCommand) -> bool {
    match command {
        UiCommand::ForAgent { command, .. } if matches!(*command, UiCommand::Channel(_)) => {
            apply(state, focus, *command)
        }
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
        UiCommand::Channel(update) => channel_update(state, update),
        UiCommand::SetProjects(projects) => {
            state.projects = projects;
            true
        }
        UiCommand::SetChannels(channels) => {
            set_channels(state, channels);
            true
        }
        UiCommand::SetAgents(agents) => {
            let listed: std::collections::BTreeSet<_> =
                agents.iter().map(|a| a.id.as_str()).collect();
            state.agents.retain(|id, _| {
                listed.contains(id.as_str())
                    || state
                        .channels
                        .iter()
                        .any(|c| &c.coordinator_id == id || c.members.iter().any(|m| &m.id == id))
            });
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
        UiCommand::SetQueue(queue) => state.queue = queue,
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
                    at_ms: None,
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
                    at_ms: None,
                    author: "You".into(),
                    text: prompt.text,
                });
            }
        }
        UiCommand::ShowTool(tool) => state.messages.push(Message {
            at_ms: None,
            author: tool.name,
            text: tool.args,
        }),
        UiCommand::CompleteTool { result, .. } => state.messages.push(Message {
            at_ms: None,
            author: "Tool result".into(),
            text: result,
        }),
        UiCommand::ShowError(error) => state.messages.push(Message {
            at_ms: None,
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

fn set_channels(state: &mut Account, channels: Vec<aura_client::ChannelSummary>) {
    for c in &channels {
        state.agents.entry(c.coordinator_id.clone()).or_default();
        for m in &c.members {
            let agent = state.agents.entry(m.id.clone()).or_default();
            agent.name.clone_from(&m.name);
        }
    }
    state
        .posts
        .retain(|id, _| channels.iter().any(|c| &c.id == id));
    state
        .queues
        .retain(|id, _| channels.iter().any(|c| &c.id == id));
    state.channels = channels;
}
fn channel_update(state: &mut Account, update: aura_ui::events::ChannelCommand) -> bool {
    use aura_ui::events::ChannelCommand;
    match update {
        ChannelCommand::SetPosts { channel_id, posts } => {
            state.posts.insert(channel_id, posts);
            true
        }
        ChannelCommand::Post { channel_id, post } => {
            let posts = state.posts.entry(channel_id).or_default();
            match posts.binary_search_by_key(&post.seq, |p| p.seq) {
                Ok(i) => posts[i] = post,
                Err(i) => posts.insert(i, post),
            }
            true
        }
        ChannelCommand::SetMergeQueue { channel_id, queue } => {
            state.queues.insert(
                channel_id,
                queue
                    .entries
                    .iter()
                    .map(|e| format!("{} · {:?}", e.branch, e.state))
                    .collect(),
            );
            true
        }
        _ => false,
    }
}
