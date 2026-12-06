//! The session's side of the release feed (`UiEvent::ReleaseFeed`): the
//! Dev app's Features page asks for pages of landed changes, newest
//! first, and is told of each record stored or changed
//! (`docs/release-feed.md`).
//!
//! # Invariants
//!
//! * The store is read on `spawn_blocking`, in a task of its own: a page
//!   request never holds up the event loop.
//! * Every request is answered, with its page or with `Failed`.
//!
//! [`hook`] starts each repo queue's feed, which writes the records, and
//! [`classifier`] is the model it asks.

pub(crate) mod classifier;
pub(crate) mod hook;

use super::LoopState;
use aura_store_db::release_feed::{ReleaseFeedQuery, ReleaseFeedStore};
use aura_ui::events::{ReleaseFeedRequest, ReleaseFeedUpdate};
use aura_ui::UiCommand;
use tokio::sync::mpsc;
use tracing::warn;

/// What a page request is told in a session without the agent database.
const NO_DATABASE: &str = "The release feed needs the agent database, which this session has not";

/// Answer `request` in the background.
pub(super) fn handle(state: &LoopState<'_>, request: ReleaseFeedRequest) {
    let store = state.hub.release_feed.clone();
    let commands = state.commands.clone();
    tokio::spawn(answer(store, commands, request));
}

/// Answer `request` from `store` over `commands`.
pub(crate) async fn answer(
    store: Option<ReleaseFeedStore>,
    commands: mpsc::Sender<UiCommand>,
    request: ReleaseFeedRequest,
) {
    let update = match request {
        ReleaseFeedRequest::Page(query) => page(store, query).await,
    };
    // A closed channel means the UI is gone; nobody is left to show it.
    let _ = commands.send(UiCommand::ReleaseFeed(update)).await;
}

async fn page(store: Option<ReleaseFeedStore>, query: ReleaseFeedQuery) -> ReleaseFeedUpdate {
    let Some(store) = store else {
        return ReleaseFeedUpdate::Failed {
            query,
            message: NO_DATABASE.to_string(),
        };
    };
    let asked = query.clone();
    let read = tokio::task::spawn_blocking(move || store.page(&asked)).await;
    let message = match read {
        Ok(Ok(page)) => return ReleaseFeedUpdate::Page { query, page },
        Ok(Err(error)) => format!("Could not read the release feed: {error}"),
        Err(error) => format!("The release feed read stopped: {error}"),
    };
    warn!(%message, "Release feed page failed");
    ReleaseFeedUpdate::Failed { query, message }
}
