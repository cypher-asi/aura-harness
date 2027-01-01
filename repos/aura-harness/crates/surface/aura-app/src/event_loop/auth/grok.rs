//! The browser and the private Plans form share one Grok sign-in attempt.
use super::{
    handle_link_outcome, send, LinkInput, LinkMode, LinkOutcome, LoopState, ProviderKind, UiCommand,
};
use tokio::sync::{mpsc, oneshot};

pub(super) async fn begin(state: &mut LoopState<'_>, outcomes: &mpsc::Sender<LinkOutcome>) {
    let kind = ProviderKind::Grok;
    let (tx, rx) = oneshot::channel();
    state.pending_link = Some(LinkInput::Grok(Some(tx)));
    send(
        state,
        UiCommand::PromptLinkCode {
            provider: kind.label().to_string(),
        },
    )
    .await;
    let pending = match state.auth.begin_link(kind, LinkMode::Browser).await {
        Ok(pending) => pending,
        Err(e) => {
            handle_link_outcome(state, (kind, Err(e))).await;
            return;
        }
    };
    // Never put the sign-in URL, code or callback parameters in the conversation.
    if !aura_auth::open_browser(pending.url()) {
        state.pending_link = None;
        send(
            state,
            UiCommand::GrokLinkResult(Err(
                "Could not open the browser. Check your default browser and retry.".into(),
            )),
        )
        .await;
        send(state, UiCommand::EndLink).await;
        return;
    }
    let auth = state.auth.clone();
    let outcomes = outcomes.clone();
    tokio::spawn(async move {
        if let Some(result) = auth
            .finish_browser_with_paste(pending, rx)
            .await
            .transpose()
        {
            let _ = outcomes.send((kind, result)).await;
        }
    });
}
