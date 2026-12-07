//! Project the running harness into account state. Views never replay TUI keys.
use aura_client::{Account, Approval, Conversation, Message};
use aura_ui::events::{ActivityData, MessageData, MessageRole, UiCommand};

mod tools;

fn message(row: MessageData) -> Option<Message> {
    // System notices can contain loopback API credentials or local paths.
    let origin = row
        .origin
        .clone()
        .unwrap_or_else(|| aura_ui::provenance::legacy_origin(&row.content));
    let author = match row.role {
        MessageRole::User => match &origin {
            aura_ui::provenance::PromptOrigin::User => "You",
            aura_ui::provenance::PromptOrigin::Harness => "Harness",
            aura_ui::provenance::PromptOrigin::Agent { code, name, .. } => {
                if name.is_empty() {
                    code
                } else {
                    name
                }
            }
        },
        MessageRole::Assistant => "AURA",
        MessageRole::System => return None,
    };
    let (author, mut body) = match &row.activity {
        Some(ActivityData::Tool {
            name, args, result, ..
        }) => (name.as_str(), result.as_ref().unwrap_or(args).clone()),
        Some(ActivityData::Thinking { text, .. }) => ("Thinking", text.clone()),
        None => (author, row.content.clone()),
    };
    for file in &row.attachments {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(&file.name);
    }
    if body.is_empty() && row.activity.is_none() {
        return None;
    }
    Some(Message {
        author: author.into(),
        text: body,
        at_ms: row.timestamp_ms,
        detail: Some(Box::new(row)),
    })
}

pub fn apply(state: &mut Account, focus: &mut String, command: UiCommand) -> bool {
    match command {
        UiCommand::ForAgent { command, .. } if matches!(*command, UiCommand::Channel(_)) => {
            apply(state, focus, *command)
        }
        UiCommand::ForAgent { agent_id, command } => {
            scoped(state.agents.entry(agent_id).or_default(), *command)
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
        UiCommand::SetDbSync(line) => {
            state.database_status = line;
            true
        }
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

// Only explicitly agent-addressed reports belong to a conversation.
fn scoped(state: &mut Conversation, command: UiCommand) -> bool {
    let (text, at_ms) = match command {
        UiCommand::ShowMessage(row) if row.role == MessageRole::System => {
            (row.content, row.timestamp_ms)
        }
        UiCommand::ShowWarning(text) | UiCommand::ShowSuccess(text) => (text, None),
        other => return chat(state, other),
    };
    state.messages.push(Message {
        author: "AURA system".into(),
        text,
        at_ms,
        detail: None,
    });
    true
}

fn chat(state: &mut Conversation, command: UiCommand) -> bool {
    match command {
        UiCommand::Uploads(outcome) => upload_outcome(state, outcome),
        UiCommand::SetContext(context) => state.context = context,
        UiCommand::SetTodos(todos) => state.todos = todos,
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
        UiCommand::SetModels {
            options,
            current,
            thinking,
            ..
        } => {
            state.model_options = options;
            state.selected_model = current;
            state.thinking_level = thinking;
        }
        UiCommand::SetSessionTotals(totals) => state.totals = totals,
        UiCommand::SetReplyModel {
            model,
            usage,
            sources,
        } => reply_model(state, &model, usage, &sources),
        other => return stream(state, other),
    }
    true
}

fn activity(state: &mut Conversation, command: UiCommand) -> bool {
    match command {
        UiCommand::RequestApproval {
            id,
            tool,
            description,
            always,
        } => {
            state.approvals.insert(
                id,
                Approval {
                    tool,
                    description,
                    always,
                },
            );
        }
        UiCommand::CloseApproval(id) => {
            state.approvals.remove(&id);
        }
        UiCommand::TurnStarted { prompt } => {
            state.busy = true;
            if let Some(prompt) = prompt {
                if let Some(user) = message(MessageData::prompt(prompt.text, prompt.origin)) {
                    state.messages.push(user);
                }
            }
        }
        UiCommand::ShowError(error) => state.messages.push(Message {
            detail: None,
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
            state.thinking.clear();
        }
        other => return tools::apply(state, other),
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
    state
        .reviews
        .retain(|id, _| channels.iter().any(|c| &c.id == id));
    state.channels = channels;
}
fn channel_update(state: &mut Account, update: aura_ui::events::ChannelCommand) -> bool {
    use aura_ui::events::ChannelCommand;
    match update {
        ChannelCommand::PlanReviews {
            channel_id,
            reviews,
        } => {
            state.reviews.insert(channel_id, reviews);
            true
        }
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

fn reply_model(
    state: &mut Conversation,
    model: &str,
    usage: Option<aura_ui::events::CallUsage>,
    sources: &[aura_ui::events::SourceUsage],
) {
    for m in state.messages.iter_mut().rev().take_while(|m| {
        m.detail
            .as_ref()
            .map_or(m.author != "You", |r| r.role != MessageRole::User)
    }) {
        if m.detail.as_ref().map_or(m.author == "AURA", |r| {
            r.role == MessageRole::Assistant && r.activity.is_none()
        }) {
            let row = m.detail.get_or_insert_with(|| {
                Box::new(MessageData::new(MessageRole::Assistant, m.text.clone()))
            });
            row.model = Some(model.into());
            row.usage = usage;
            row.sources = sources.to_vec();
        }
    }
}

fn stream(state: &mut Conversation, command: UiCommand) -> bool {
    match command {
        UiCommand::AppendText(delta) => state.streaming.push_str(&delta),
        UiCommand::StartStreaming => {
            state.busy = true;
            state.streaming.clear();
        }
        UiCommand::FinishStreaming => {
            if !state.streaming.is_empty() {
                state.messages.push(Message {
                    detail: None,
                    at_ms: None,
                    author: "AURA".into(),
                    text: std::mem::take(&mut state.streaming),
                });
            }
        }
        UiCommand::ShowDiff { title, files } => {
            let mut text = title;
            for file in files {
                text.push_str(&format!("\n{}\n{}", file.path, file.diff));
            }
            state.messages.push(Message {
                author: "Diff".into(),
                text,
                at_ms: None,
                detail: None,
            });
        }
        UiCommand::StartThinking => state.thinking.clear(),
        UiCommand::AppendThinking(text) => state.thinking.push_str(&text),
        UiCommand::FinishThinking => {
            if !state.thinking.is_empty() {
                state.messages.push(Message {
                    detail: None,
                    at_ms: None,
                    author: "Thinking".into(),
                    text: std::mem::take(&mut state.thinking),
                });
            }
        }
        other => return activity(state, other),
    }
    true
}

fn upload_outcome(chat: &mut Conversation, outcome: aura_ui::events::UploadOutcome) {
    use aura_ui::events::UploadOutcome;
    let (attachments, reason) = match outcome {
        UploadOutcome::Stored(files) => (files, None),
        UploadOutcome::Failed {
            attachments,
            reason,
        } => (attachments, Some(reason)),
    };
    let mut row = MessageData::new(MessageRole::System, reason.as_deref().unwrap_or_default());
    let mut text = attachments
        .iter()
        .map(|file| file.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    row.attachments = attachments;
    let author = if let Some(reason) = reason {
        text.push('\n');
        text.push_str(&reason);
        "Upload failed"
    } else {
        "Uploaded"
    };
    chat.messages.push(Message {
        author: author.into(),
        text,
        at_ms: None,
        detail: Some(Box::new(row)),
    });
}
