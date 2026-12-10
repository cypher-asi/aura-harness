//! Commands about one channel's chat and queue, sent to the UI as
//! [`UiCommand::Channel`](super::UiCommand::Channel).

use super::{
    ChannelPostView, ChannelSetupView, LiveUpdate, MergeQueueView, MovedTo, PlanReviewView,
    RunOutput,
};

/// Something for one channel's tabs: its posts, their summaries, or the
/// merge queue of its repo.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum ChannelCommand {
    /// Result of a New Channel folder probe.
    CheckoutProbed {
        /// Echo of the selection generation.
        generation: u64,
        /// Echo of the selected folder, not necessarily the root.
        folder: std::path::PathBuf,
        /// Worktree root if Git recognized the folder.
        root: Option<std::path::PathBuf>,
    },
    /// A new post in a channel
    Post {
        /// Channel id
        channel_id: String,
        post: ChannelPostView,
    },
    /// Every post of a channel, oldest first
    SetPosts {
        /// Channel id
        channel_id: String,
        posts: Vec<ChannelPostView>,
    },
    /// Summaries of a channel's long posts by `seq`, for its HISTORY tab
    SetPostSummaries {
        channel_id: String,
        summaries: Vec<(u64, String)>,
    },
    /// Result of a user-requested lookup by immutable GitHub object ID.
    QueuePage {
        request: String,
        url: Option<String>,
    },
    /// The merge queue of a channel's repo, for its QUEUE tab
    SetMergeQueue {
        channel_id: String,
        queue: MergeQueueView,
    },
    /// What one running merge of the queue just did, between whole
    /// queues: a feed line, its status or its test count
    MergeLive {
        channel_id: String,
        /// The entry (`q17`)
        entry_id: String,
        update: LiveUpdate,
    },
    /// More of a run's whole output, for the merge runner's panel while
    /// it is open
    MergeRunnerOutput {
        channel_id: String,
        /// The entry (`q17`)
        entry_id: String,
        output: RunOutput,
    },
    /// Every plan waiting for the user's review in a channel, newest
    /// first; empty when none waits
    PlanReviews {
        channel_id: String,
        reviews: Vec<PlanReviewView>,
    },
    /// A message of the chat it is sent to (inside
    /// [`UiCommand::ForAgent`](super::UiCommand::ForAgent)) moved to
    /// another channel: the user row sent at `at_ms` with `text` is
    /// marked moved, or, without `at_ms` (a queued message the chat never
    /// showed), a greyed user row with `text` is added
    Moved {
        text: String,
        at_ms: Option<u64>,
        to: MovedTo,
    },
    /// The session refused the slug of an edit of the channel
    /// ([`UiEvent::UpdateChannel`](crate::UiEvent::UpdateChannel)), and
    /// changed nothing of it
    SlugRefused {
        /// Channel id
        channel_id: String,
        /// The slug refused
        slug: String,
        /// Why, in a sentence the edit form shows under the slug
        reason: String,
    },
    /// Repo setup or target feedback for the user, not a chat message.
    /// A recoverable setup problem is shown as a warning.
    RepoNotice(Result<String, String>),
    /// Every new channel whose repo is being set up, oldest first; empty
    /// when none is. Each is made once its repo is (or not at all).
    RepoSetups(Vec<ChannelSetupView>),
}
