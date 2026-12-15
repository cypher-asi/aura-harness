use super::*;

/// Shows a cloud chat as its copied record has it now: when the record
/// grew past the chat last shown, or, forced, whatever was shown since.
pub(super) type ChatReload = Box<dyn Fn(bool) -> BoxFuture<'static, ()> + Send + Sync>;

/// Shows `agent`'s chat in `ui` as its record has it: when the record
/// grew past the chat last shown, or always when `force` is passed.
pub(super) fn chat_reload(agents: Arc<AgentHub>, ui: AgentUi, agent: AgentId) -> ChatReload {
    Box::new(move |force| {
        let agents = Arc::clone(&agents);
        let ui = ui.clone();
        Box::pin(async move {
            let read = move || {
                if force {
                    crate::event_loop::agents::current_chat(&agents, agent)
                } else {
                    crate::event_loop::agents::newer_chat(&agents, agent)
                }
            };
            if let Some(chat) = tokio::task::spawn_blocking(read).await.ok().flatten() {
                ui.send(UiCommand::LoadConversation(chat)).await;
            }
        })
    })
}
