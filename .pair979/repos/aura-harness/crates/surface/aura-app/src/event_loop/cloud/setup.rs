//! `/cloud setup`: boxd's key for cloud agents.

use super::*;

/// `/cloud setup`: sign in to boxd and store a key in `AURA_HOME/.env`,
/// unless the Integrations panel holds one already.
pub(in crate::event_loop) async fn handle_setup(state: &mut LoopState<'_>) {
    let agent = state.active;
    // A key stored in the Integrations panel wins over `.env`; minting
    // another into `.env` would change nothing.
    if crate::integrations::get().is_some_and(|i| i.has_stored_boxd_key()) {
        let note = "boxd's key is stored in the Integrations panel and cloud mode uses it; \
                    nothing to set up. Disconnect boxd there to set up a new one.";
        system(state, agent, note.to_string()).await;
        return;
    }
    system(
        state,
        agent,
        format!(
            "Setting up cloud agents: this signs in to boxd in your browser and stores an API key in {}.",
            env_file().display()
        ),
    )
    .await;
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let home = dirs::home_dir();
        let note = match crate::cloud::setup::run(home.as_deref(), &env_file()).await {
            Ok(key) => {
                format!("boxd key {key} saved. `/cloud` moves this agent to its own machine.")
            }
            Err(err) => format!("Cloud setup did not finish: {err}"),
        };
        ui.send(UiCommand::ShowMessage(MessageData::new(
            MessageRole::System,
            note,
        )))
        .await;
    });
}

fn env_file() -> PathBuf {
    aura_config::AuraHome::resolve()
        .map_or_else(|_| PathBuf::from("aura_data"), |home| home.path)
        .join(".env")
}
